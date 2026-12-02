//! Cross-platform audio output device enumeration, selection, and resilient stream management.
//!
//! Wraps `cpal` output devices and `rodio::dynamic_mixer` directly so output stream errors
//! (device unplugs, WASAPI invalidation, ALSA errors, CoreAudio device removal) are surfaced
//! immediately instead of being swallowed, and broken streams are torn down without blocking
//! the audio coordinator thread.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample as CpalSample, SampleFormat, SupportedStreamConfig};
use rodio::dynamic_mixer::{self, DynamicMixer, DynamicMixerController};
use rodio::Sink;
use rtrb::{Consumer, Producer, RingBuffer};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tracing::{error, info, warn};

const RING_BUFFER_DURATION_MS: usize = 300;
const UNDERRUN_REFILL_MS: usize = 25;
const FADE_FRAMES: usize = 64;

/// User preference for selecting an OS audio output device.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum OutputDeviceSelection {
    #[default]
    SystemDefault,
    Named(String),
}

impl OutputDeviceSelection {
    pub fn from_option(device_id: Option<String>) -> Self {
        match device_id.map(|s| s.trim().to_string()) {
            Some(id) if !id.is_empty() => Self::Named(id),
            _ => Self::SystemDefault,
        }
    }

    pub fn as_option(&self) -> Option<&str> {
        match self {
            Self::SystemDefault => None,
            Self::Named(id) => Some(id.as_str()),
        }
    }
}

/// Metadata describing an available OS audio output device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutputDevice {
    pub id: String,
    pub display_name: String,
    pub is_default: bool,
}

/// Metadata describing the currently opened output stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveOutputInfo {
    pub device_id: String,
    pub display_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub is_fallback: bool,
}

/// Snapshot of OS output devices returned by [`enumerate_output_snapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputSnapshot {
    pub devices: Vec<AudioOutputDevice>,
    pub raw_device_ids: Vec<String>,
    pub default_device_id: Option<String>,
    pub default_device_name: Option<String>,
}

/// Failure signal emitted when an active `cpal::Stream` errors or disconnects.
#[derive(Debug, Clone)]
pub struct OutputStreamFailure {
    pub stream_id: u64,
    pub reason: String,
}

/// Action decided by comparing the current active/preferred output against a new OS device snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorAction {
    None,
    ActiveDisconnected,
    DefaultChanged,
    PreferredReconnected,
    FallbackAvailable,
}

/// Determine whether a Linux ALSA PCM hint name should be exposed in the user-facing selector.
///
/// Filters out virtual/surround/resampler plugins (`surround51`, `lavrate`, `dmix`, `dsnoop`, etc.)
/// as well as `"default"` and `"null"` (since `"System default"` is always provided explicitly).
pub fn is_relevant_alsa_device(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "default" || trimmed == "null" {
        return false;
    }

    let prefix = trimmed.split(':').next().unwrap_or(trimmed);
    matches!(
        prefix,
        "pipewire"
            | "pulse"
            | "jack"
            | "sysdefault"
            | "front"
            | "hdmi"
            | "iec958"
            | "spdif"
            | "plughw"
            | "hw"
    )
}

/// Format an OS device ID into a clean human-readable label.
pub fn format_device_display_name(raw_id: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        format_linux_alsa_display_name(raw_id)
    }
    #[cfg(not(target_os = "linux"))]
    {
        raw_id.trim().to_string()
    }
}

#[cfg(any(target_os = "linux", test))]
fn format_linux_alsa_display_name(raw_id: &str) -> String {
    let trimmed = raw_id.trim();
    match trimmed {
        "pipewire" => return "PipeWire".to_string(),
        "pulse" => return "PulseAudio".to_string(),
        "jack" => return "JACK Audio".to_string(),
        "default" => return "System default".to_string(),
        _ => {}
    }

    if let Some((prefix, rest)) = trimmed.split_once(':') {
        let mut card = None;
        let mut dev = None;
        for part in rest.split(',') {
            if let Some(v) = part.strip_prefix("CARD=") {
                card = Some(v);
            } else if let Some(v) = part.strip_prefix("DEV=") {
                dev = Some(v);
            }
        }
        let kind = match prefix {
            "sysdefault" => "Analog",
            "front" => "Front",
            "hdmi" => "HDMI",
            "iec958" | "spdif" => "Digital (S/PDIF)",
            "plughw" => "Hardware (plug)",
            "hw" => "Hardware (direct)",
            other => other,
        };
        if let Some(card_name) = card {
            return match dev {
                Some(d) if d != "0" => format!("{card_name} · {kind} #{d}"),
                _ => format!("{card_name} · {kind}"),
            };
        }
        return format!("{kind} ({rest})");
    }

    trimmed.to_string()
}

fn should_include_device_in_list(raw_name: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        is_relevant_alsa_device(raw_name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        !raw_name.trim().is_empty()
    }
}

fn device_supports_output(device: &cpal::Device) -> bool {
    device.default_output_config().is_ok()
        || device
            .supported_output_configs()
            .is_ok_and(|mut it| it.next().is_some())
}

/// Enumerate currently available OS audio output devices and the current OS default device.
///
/// Must be called from a blocking/worker thread rather than the UI thread.
pub fn enumerate_output_snapshot() -> OutputSnapshot {
    let host = cpal::default_host();
    let default_device_id = host
        .default_output_device()
        .and_then(|d| d.name().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let default_device_name = default_device_id
        .as_deref()
        .filter(|id| !id.eq_ignore_ascii_case("default"))
        .map(format_device_display_name);

    let mut devices = Vec::new();
    let mut raw_device_ids = Vec::new();
    let mut seen_raw = HashSet::new();

    if let Ok(iter) = host.output_devices() {
        for device in iter {
            let Ok(raw_name) = device.name() else {
                continue;
            };
            let raw_trimmed = raw_name.trim().to_string();
            if raw_trimmed.is_empty() || !seen_raw.insert(raw_trimmed.clone()) {
                continue;
            }
            if !device_supports_output(&device) {
                continue;
            }

            raw_device_ids.push(raw_trimmed.clone());
            if !should_include_device_in_list(&raw_trimmed) {
                continue;
            }

            let is_default = default_device_id
                .as_deref()
                .is_some_and(|def| def == raw_trimmed);

            devices.push(AudioOutputDevice {
                display_name: format_device_display_name(&raw_trimmed),
                id: raw_trimmed,
                is_default,
            });
        }
    }

    // Keep default device near the top, then alphabetical by display_name.
    devices.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| {
                a.display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase())
            })
            .then_with(|| a.id.cmp(&b.id))
    });

    OutputSnapshot {
        devices,
        raw_device_ids,
        default_device_id,
        default_device_name,
    }
}

/// Evaluate whether a new OS snapshot requires disconnecting, migrating, or reconnecting the stream.
pub fn evaluate_monitor_action(
    preferred: &OutputDeviceSelection,
    active: Option<&ActiveOutputInfo>,
    snapshot: &OutputSnapshot,
) -> MonitorAction {
    let contains_id = |id: &str| -> bool {
        if id == "default" {
            snapshot.default_device_id.is_some()
        } else {
            snapshot.raw_device_ids.iter().any(|r| r == id)
        }
    };

    let Some(active_info) = active else {
        if !snapshot.raw_device_ids.is_empty() || snapshot.default_device_id.is_some() {
            return MonitorAction::FallbackAvailable;
        }
        return MonitorAction::None;
    };

    if !contains_id(&active_info.device_id) {
        return MonitorAction::ActiveDisconnected;
    }

    match preferred {
        OutputDeviceSelection::Named(pref_id) => {
            if active_info.device_id != *pref_id && contains_id(pref_id) {
                return MonitorAction::PreferredReconnected;
            }
            if active_info.is_fallback {
                if let Some(ref def_id) = snapshot.default_device_id {
                    if *def_id != active_info.device_id && contains_id(def_id) {
                        return MonitorAction::DefaultChanged;
                    }
                }
            }
        }
        OutputDeviceSelection::SystemDefault => {
            if let Some(ref def_id) = snapshot.default_device_id {
                if *def_id != active_info.device_id && contains_id(def_id) {
                    return MonitorAction::DefaultChanged;
                }
            }
        }
    }

    MonitorAction::None
}

/// Shared lock-free control block between `ManagedOutputStream`, the render producer thread,
/// and the real-time CPAL audio callback.
struct AudioRingControl {
    target_volume_bits: AtomicU32,
    paused_or_muted: AtomicBool,
    producer_active: AtomicBool,
    flush_epoch: AtomicU64,
    produced_samples: AtomicU64,
    consumed_samples: AtomicU64,
    underrun_count: AtomicU64,
    shutdown: AtomicBool,
}

impl AudioRingControl {
    fn new() -> Self {
        Self {
            target_volume_bits: AtomicU32::new(1.0f32.to_bits()),
            paused_or_muted: AtomicBool::new(true),
            producer_active: AtomicBool::new(false),
            flush_epoch: AtomicU64::new(0),
            produced_samples: AtomicU64::new(0),
            consumed_samples: AtomicU64::new(0),
            underrun_count: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
        }
    }
}

/// Lightweight cloneable handle for controlling ring buffer playback state from async tasks.
#[derive(Clone)]
pub struct OutputPlaybackControl {
    control: Arc<AudioRingControl>,
    render_thread: std::thread::Thread,
}

impl OutputPlaybackControl {
    /// Pause or resume consumption of decoded samples in the real-time callback.
    pub fn set_paused(&self, paused: bool) {
        self.control
            .paused_or_muted
            .store(paused, Ordering::Release);
    }

    /// Enable or disable the background render producer thread and wake it immediately.
    pub fn set_playback_active(&self, active: bool) {
        self.control
            .producer_active
            .store(active, Ordering::Release);
        if active {
            self.render_thread.unpark();
        }
    }
}

/// Active output stream controller whose underlying `!Send` `cpal::Stream` lives on a dedicated
/// owner thread so teardown never blocks the audio coordinator thread.
pub struct ManagedOutputStream {
    pub info: ActiveOutputInfo,
    mixer: Arc<DynamicMixerController<f32>>,
    callback_ticks: Arc<AtomicU64>,
    control: Arc<AudioRingControl>,
    render_thread: Option<std::thread::JoinHandle<()>>,
    _shutdown_tx: std_mpsc::Sender<()>,
}

impl Drop for ManagedOutputStream {
    fn drop(&mut self) {
        self.control.shutdown.store(true, Ordering::Release);
        if let Some(handle) = self.render_thread.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

impl ManagedOutputStream {
    /// Open an output stream matching `selection`, falling back to OS default or any available
    /// device when the preferred device is missing or fails to initialize.
    pub fn open(
        selection: &OutputDeviceSelection,
        stream_id: u64,
        error_tx: mpsc::UnboundedSender<OutputStreamFailure>,
    ) -> Result<Self, String> {
        let selection = selection.clone();
        let (ready_tx, ready_rx) = std_mpsc::sync_channel::<Result<OwnerThreadInit, String>>(1);
        let (shutdown_tx, shutdown_rx) = std_mpsc::channel::<()>();

        std::thread::Builder::new()
            .name("neap-audio-out".into())
            .spawn(move || {
                match open_cpal_stream_for_selection(&selection, stream_id, error_tx) {
                    Ok(opened) => {
                        let init = OwnerThreadInit {
                            info: opened.info,
                            mixer: opened.mixer,
                            callback_ticks: opened.callback_ticks,
                            control: opened.control,
                            render_thread: opened.render_thread,
                        };
                        if ready_tx.send(Ok(init)).is_ok() {
                            // Keep cpal::Stream alive until ManagedOutputStream is dropped.
                            let _ = shutdown_rx.recv();
                        }
                        drop(opened.stream);
                    }
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn audio output owner thread: {e}"))?;

        let init = ready_rx
            .recv()
            .map_err(|e| format!("Audio output owner thread exited early: {e}"))??;

        Ok(Self {
            info: init.info,
            mixer: init.mixer,
            callback_ticks: init.callback_ticks,
            control: init.control,
            render_thread: Some(init.render_thread),
            _shutdown_tx: shutdown_tx,
        })
    }

    /// Create a fresh `rodio::Sink` routed into this output stream's mixer.
    pub fn create_sink(&self) -> Sink {
        let (sink, queue_rx) = Sink::new_idle();
        self.mixer.add(queue_rx);
        sink
    }

    /// Current heartbeat tick count incremented inside the OS audio render callback.
    pub fn callback_ticks(&self) -> u64 {
        self.callback_ticks.load(Ordering::Relaxed)
    }

    /// Update the output gain applied smoothly in the real-time CPAL callback.
    pub fn set_volume(&self, volume: f32) {
        self.control
            .target_volume_bits
            .store(volume.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }

    /// Pause or resume consumption of decoded samples in the real-time callback.
    pub fn set_paused(&self, paused: bool) {
        self.control
            .paused_or_muted
            .store(paused, Ordering::Release);
    }

    /// Enable or disable the background render producer thread and wake it immediately.
    pub fn set_playback_active(&self, active: bool) {
        self.control
            .producer_active
            .store(active, Ordering::Release);
        if active {
            if let Some(ref handle) = self.render_thread {
                handle.thread().unpark();
            }
        }
    }

    /// Discard any buffered PCM samples in O(1) (used on stop, seek, or track switch).
    pub fn flush(&self) {
        self.control.flush_epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// Number of decoded PCM samples currently queued in the lock-free ring buffer.
    pub fn buffered_samples(&self) -> usize {
        let produced = self.control.produced_samples.load(Ordering::Acquire);
        let consumed = self.control.consumed_samples.load(Ordering::Acquire);
        produced.saturating_sub(consumed) as usize
    }

    /// Duration of decoded PCM audio currently buffered ahead of the OS output callback.
    pub fn buffered_duration(&self) -> Duration {
        let samples_per_sec =
            (self.info.sample_rate as u64).saturating_mul(self.info.channels as u64);
        if samples_per_sec == 0 {
            return Duration::ZERO;
        }
        let samples = self.buffered_samples() as u64;
        let secs = samples / samples_per_sec;
        let rem = samples % samples_per_sec;
        let nanos = (rem as u128 * 1_000_000_000) / samples_per_sec as u128;
        Duration::new(secs, nanos as u32)
    }

    /// Atomically take and reset the count of real-time callback underruns since last check.
    pub fn take_underrun_count(&self) -> u64 {
        self.control.underrun_count.swap(0, Ordering::AcqRel)
    }

    /// Return a cloneable handle for controlling ring buffer playback from spawned tasks.
    pub fn playback_control(&self) -> Option<OutputPlaybackControl> {
        self.render_thread.as_ref().map(|h| OutputPlaybackControl {
            control: self.control.clone(),
            render_thread: h.thread().clone(),
        })
    }
}

struct OwnerThreadInit {
    info: ActiveOutputInfo,
    mixer: Arc<DynamicMixerController<f32>>,
    callback_ticks: Arc<AtomicU64>,
    control: Arc<AudioRingControl>,
    render_thread: std::thread::JoinHandle<()>,
}

struct OpenedCpalDevice {
    info: ActiveOutputInfo,
    mixer: Arc<DynamicMixerController<f32>>,
    callback_ticks: Arc<AtomicU64>,
    control: Arc<AudioRingControl>,
    render_thread: std::thread::JoinHandle<()>,
    stream: cpal::Stream,
}

fn open_cpal_stream_for_selection(
    selection: &OutputDeviceSelection,
    stream_id: u64,
    error_tx: mpsc::UnboundedSender<OutputStreamFailure>,
) -> Result<OpenedCpalDevice, String> {
    let host = cpal::default_host();

    if let OutputDeviceSelection::Named(target_id) = selection {
        if let Ok(mut devices) = host.output_devices() {
            if let Some(device) =
                devices.find(|d| d.name().is_ok_and(|n| n.trim() == target_id.trim()))
            {
                match try_open_device(&device, target_id, false, stream_id, error_tx.clone()) {
                    Ok(opened) => {
                        info!(
                            "Opened preferred audio output '{}' ({} Hz, {} ch)",
                            opened.info.display_name, opened.info.sample_rate, opened.info.channels
                        );
                        return Ok(opened);
                    }
                    Err(e) => {
                        warn!("Failed to open preferred audio output '{target_id}': {e}; trying fallback");
                    }
                }
            } else {
                warn!(
                    "Preferred audio output '{target_id}' is not connected; trying system fallback"
                );
            }
        }
    }

    let is_fallback = matches!(selection, OutputDeviceSelection::Named(_));

    if let Some(default_dev) = host.default_output_device() {
        let def_id = default_dev
            .name()
            .unwrap_or_else(|_| "System default".to_string());
        match try_open_device(
            &default_dev,
            &def_id,
            is_fallback,
            stream_id,
            error_tx.clone(),
        ) {
            Ok(opened) => {
                info!(
                    "Opened {} audio output '{}' ({} Hz, {} ch)",
                    if is_fallback { "fallback" } else { "default" },
                    opened.info.display_name,
                    opened.info.sample_rate,
                    opened.info.channels
                );
                return Ok(opened);
            }
            Err(err) => {
                warn!("Default audio output failed to open: {err}; scanning other output devices");
            }
        }
    }

    let devices = host
        .output_devices()
        .map_err(|e| format!("Failed to enumerate audio output devices: {e}"))?;

    for device in devices {
        let Ok(dev_id) = device.name() else {
            continue;
        };
        if !device_supports_output(&device) {
            continue;
        }
        if let Ok(opened) = try_open_device(&device, &dev_id, true, stream_id, error_tx.clone()) {
            info!(
                "Opened fallback audio output '{}' ({} Hz, {} ch)",
                opened.info.display_name, opened.info.sample_rate, opened.info.channels
            );
            return Ok(opened);
        }
    }

    Err("No working audio output device found".to_string())
}

fn try_open_device(
    device: &cpal::Device,
    device_id: &str,
    is_fallback: bool,
    stream_id: u64,
    error_tx: mpsc::UnboundedSender<OutputStreamFailure>,
) -> Result<OpenedCpalDevice, String> {
    let default_cfg = device
        .default_output_config()
        .map_err(|e| format!("default_output_config failed: {e}"))?;

    match build_stream_with_config(
        device,
        device_id,
        default_cfg,
        is_fallback,
        stream_id,
        error_tx.clone(),
    ) {
        Ok(opened) => Ok(opened),
        Err(first_err) => {
            for alt_cfg in supported_fallback_configs(device) {
                if let Ok(opened) = build_stream_with_config(
                    device,
                    device_id,
                    alt_cfg,
                    is_fallback,
                    stream_id,
                    error_tx.clone(),
                ) {
                    return Ok(opened);
                }
            }
            Err(first_err)
        }
    }
}

fn supported_fallback_configs(device: &cpal::Device) -> Vec<SupportedStreamConfig> {
    const HZ_44100: cpal::SampleRate = cpal::SampleRate(44_100);
    let Ok(configs_iter) = device.supported_output_configs() else {
        return Vec::new();
    };
    let mut supported: Vec<_> = configs_iter.collect();
    supported.sort_by(|a, b| b.cmp_default_heuristics(a));

    let mut out = Vec::new();
    for sf in supported {
        let max_rate = sf.max_sample_rate();
        let min_rate = sf.min_sample_rate();
        out.push(sf.with_max_sample_rate());
        if HZ_44100 < max_rate && HZ_44100 > min_rate {
            out.push(sf.with_sample_rate(HZ_44100));
        }
        out.push(sf.with_sample_rate(min_rate));
    }
    out
}

struct CallbackState {
    consumer: Consumer<f32>,
    control: Arc<AudioRingControl>,
    channels: usize,
    last_epoch: u64,
    current_gain: f32,
    gain_step: f32,
    refill_threshold: usize,
    underrun_recovering: bool,
    starting_up: bool,
}

impl CallbackState {
    fn new(
        consumer: Consumer<f32>,
        control: Arc<AudioRingControl>,
        channels: u16,
        refill_threshold: usize,
    ) -> Self {
        let ch = (channels as usize).max(1);
        let fade_samples = (FADE_FRAMES * ch).max(64) as f32;
        Self {
            consumer,
            control,
            channels: ch,
            last_epoch: 0,
            current_gain: 0.0,
            gain_step: 1.0 / fade_samples,
            refill_threshold,
            underrun_recovering: false,
            starting_up: true,
        }
    }

    #[inline]
    fn step_gain_val(current_gain: &mut f32, gain_step: f32, target: f32) -> f32 {
        let diff = target - *current_gain;
        if diff.abs() <= gain_step {
            *current_gain = target;
        } else if diff > 0.0 {
            *current_gain += gain_step;
        } else {
            *current_gain -= gain_step;
        }
        *current_gain
    }

    fn drain_consumer_all(&mut self) {
        let avail = self.consumer.slots();
        if avail > 0 {
            if let Ok(chunk) = self.consumer.read_chunk(avail) {
                chunk.commit_all();
                self.control
                    .consumed_samples
                    .fetch_add(avail as u64, Ordering::Release);
            }
        }
    }

    fn fill_output<T: CpalSample + FromSample<f32>>(&mut self, data: &mut [T], silence: T) {
        let epoch = self.control.flush_epoch.load(Ordering::Acquire);
        if epoch != self.last_epoch {
            self.last_epoch = epoch;
            self.drain_consumer_all();
            self.underrun_recovering = false;
            self.starting_up = true;
            self.current_gain = 0.0;
        }

        let paused = self.control.paused_or_muted.load(Ordering::Acquire);
        if paused {
            let mut written = 0;
            if self.current_gain > 0.0 {
                let avail = self.consumer.slots();
                let to_fade = (data.len().min(avail) / self.channels) * self.channels;
                if to_fade > 0 {
                    if let Ok(chunk) = self.consumer.read_chunk(to_fade) {
                        let (s1, s2) = chunk.as_slices();
                        let mut consumed_now = 0usize;
                        let mut gain_val = self.current_gain;
                        let gain_step = self.gain_step;
                        for &sample in s1.iter().chain(s2.iter()) {
                            let gain = Self::step_gain_val(&mut gain_val, gain_step, 0.0);
                            data[written] = T::from_sample(sample * gain);
                            written += 1;
                            consumed_now += 1;
                            if gain <= 0.0 && consumed_now.is_multiple_of(self.channels) {
                                break;
                            }
                        }
                        chunk.commit(consumed_now);
                        self.control
                            .consumed_samples
                            .fetch_add(consumed_now as u64, Ordering::Release);
                    }
                }
                self.current_gain = 0.0;
            }
            data[written..].fill(silence);
            return;
        }

        if self.starting_up || self.underrun_recovering {
            let avail = self.consumer.slots();
            let active = self.control.producer_active.load(Ordering::Acquire);
            if avail >= self.refill_threshold || !active {
                self.starting_up = false;
                self.underrun_recovering = false;
                self.current_gain = 0.0;
            } else {
                data.fill(silence);
                return;
            }
        }

        let target_vol = f32::from_bits(self.control.target_volume_bits.load(Ordering::Relaxed));
        let avail = self.consumer.slots();
        let to_read = (data.len().min(avail) / self.channels) * self.channels;

        if to_read > 0 {
            if let Ok(chunk) = self.consumer.read_chunk(to_read) {
                let (s1, s2) = chunk.as_slices();
                let mut gain_val = self.current_gain;
                let gain_step = self.gain_step;
                for (idx, &sample) in s1.iter().chain(s2.iter()).enumerate() {
                    let gain = Self::step_gain_val(&mut gain_val, gain_step, target_vol);
                    data[idx] = T::from_sample(sample * gain);
                }
                self.current_gain = gain_val;
                chunk.commit_all();
                self.control
                    .consumed_samples
                    .fetch_add(to_read as u64, Ordering::Release);
            }
        }

        if to_read < data.len() {
            data[to_read..].fill(silence);
            if self.control.producer_active.load(Ordering::Acquire) {
                self.control.underrun_count.fetch_add(1, Ordering::Relaxed);
                self.underrun_recovering = true;
                self.current_gain = 0.0;
            }
        }
    }
}

fn run_render_producer(
    mut mixer_rx: DynamicMixer<f32>,
    mut producer: Producer<f32>,
    control: Arc<AudioRingControl>,
) {
    while !control.shutdown.load(Ordering::Acquire) {
        if !control.producer_active.load(Ordering::Acquire) {
            std::thread::park_timeout(Duration::from_millis(10));
            continue;
        }

        let avail = producer.slots();
        if avail < 512 {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }

        let to_write = avail.min(2048);
        if let Ok(mut chunk) = producer.write_chunk_uninit(to_write) {
            let (s1, s2) = chunk.as_mut_slices();
            for slot in s1.iter_mut() {
                slot.write(mixer_rx.next().unwrap_or(0.0));
            }
            for slot in s2.iter_mut() {
                slot.write(mixer_rx.next().unwrap_or(0.0));
            }
            // SAFETY: Every element in both `s1` and `s2` was initialized above.
            unsafe {
                chunk.commit_all();
            }
            control
                .produced_samples
                .fetch_add(to_write as u64, Ordering::Release);
        }
    }
}

fn build_stream_with_config(
    device: &cpal::Device,
    device_id: &str,
    config: SupportedStreamConfig,
    is_fallback: bool,
    stream_id: u64,
    error_tx: mpsc::UnboundedSender<OutputStreamFailure>,
) -> Result<OpenedCpalDevice, String> {
    let channels = config.channels();
    let sample_rate = config.sample_rate().0;
    let sample_format = config.sample_format();
    let stream_config = config.config();

    let (mixer_tx, mixer_rx) = dynamic_mixer::mixer::<f32>(channels, sample_rate);
    let callback_ticks = Arc::new(AtomicU64::new(0));
    let error_emitted = Arc::new(AtomicBool::new(false));
    let control = Arc::new(AudioRingControl::new());

    let ring_capacity =
        ((sample_rate as usize * channels as usize * RING_BUFFER_DURATION_MS) / 1000).max(4096);
    let refill_threshold = ((sample_rate as usize * channels as usize * UNDERRUN_REFILL_MS) / 1000)
        .min(ring_capacity / 2)
        .max(256);
    let (producer, consumer) = RingBuffer::<f32>::new(ring_capacity);
    let mut consumer_opt = Some(consumer);

    let error_callback = move |err: cpal::StreamError| {
        if !error_emitted.swap(true, Ordering::AcqRel) {
            error!("Audio output stream {stream_id} error: {err}");
            let _ = error_tx.send(OutputStreamFailure {
                stream_id,
                reason: err.to_string(),
            });
        }
    };

    macro_rules! build_typed_stream {
        ($sample_ty:ty, $silence:expr) => {{
            let ticks = callback_ticks.clone();
            let mut cb_state = CallbackState::new(
                consumer_opt
                    .take()
                    .expect("ring buffer consumer already moved"),
                control.clone(),
                channels,
                refill_threshold,
            );
            device.build_output_stream::<$sample_ty, _, _>(
                &stream_config,
                move |data, _| {
                    ticks.fetch_add(1, Ordering::Relaxed);
                    cb_state.fill_output(data, $silence);
                },
                error_callback,
                None,
            )
        }};
    }

    let stream = match sample_format {
        SampleFormat::F32 => build_typed_stream!(f32, 0.0f32),
        SampleFormat::F64 => build_typed_stream!(f64, 0.0f64),
        SampleFormat::I8 => build_typed_stream!(i8, 0i8),
        SampleFormat::I16 => build_typed_stream!(i16, 0i16),
        SampleFormat::I32 => build_typed_stream!(i32, 0i32),
        SampleFormat::I64 => build_typed_stream!(i64, 0i64),
        SampleFormat::U8 => build_typed_stream!(u8, u8::MAX / 2),
        SampleFormat::U16 => build_typed_stream!(u16, u16::MAX / 2),
        SampleFormat::U32 => build_typed_stream!(u32, u32::MAX / 2),
        SampleFormat::U64 => build_typed_stream!(u64, u64::MAX / 2),
        other => return Err(format!("Unsupported output sample format: {other:?}")),
    }
    .map_err(|e| format!("build_output_stream failed: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("stream.play failed: {e}"))?;

    let render_control = control.clone();
    let render_thread = std::thread::Builder::new()
        .name("neap-audio-render".into())
        .spawn(move || run_render_producer(mixer_rx, producer, render_control))
        .map_err(|e| format!("Failed to spawn audio render thread: {e}"))?;

    Ok(OpenedCpalDevice {
        info: ActiveOutputInfo {
            device_id: device_id.trim().to_string(),
            display_name: format_device_display_name(device_id),
            sample_rate,
            channels,
            is_fallback,
        },
        mixer: mixer_tx,
        callback_ticks,
        control,
        render_thread,
        stream,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_linux_alsa_device_filtering_and_formatting() {
        assert!(!is_relevant_alsa_device("default"));
        assert!(!is_relevant_alsa_device("null"));
        assert!(!is_relevant_alsa_device("surround51:CARD=PCH,DEV=0"));
        assert!(!is_relevant_alsa_device("lavrate"));
        assert!(!is_relevant_alsa_device("speexrate"));
        assert!(!is_relevant_alsa_device("upmix"));
        assert!(!is_relevant_alsa_device("vdownmix"));
        assert!(!is_relevant_alsa_device("dmix:CARD=PCH,DEV=0"));
        assert!(!is_relevant_alsa_device("dsnoop:CARD=PCH,DEV=0"));

        assert!(is_relevant_alsa_device("pipewire"));
        assert!(is_relevant_alsa_device("pulse"));
        assert!(is_relevant_alsa_device("jack"));
        assert!(is_relevant_alsa_device("sysdefault:CARD=PCH"));
        assert!(is_relevant_alsa_device("hdmi:CARD=NVidia,DEV=1"));
        assert!(is_relevant_alsa_device("iec958:CARD=DAC,DEV=0"));
        assert!(is_relevant_alsa_device("plughw:CARD=USB,DEV=0"));

        assert_eq!(format_linux_alsa_display_name("pipewire"), "PipeWire");
        assert_eq!(format_linux_alsa_display_name("pulse"), "PulseAudio");
        assert_eq!(
            format_linux_alsa_display_name("sysdefault:CARD=PCH"),
            "PCH · Analog"
        );
        assert_eq!(
            format_linux_alsa_display_name("hdmi:CARD=NVidia,DEV=1"),
            "NVidia · HDMI #1"
        );
    }

    #[test]
    fn test_evaluate_monitor_action_disconnect_default_change_and_reconnect() {
        let spk = AudioOutputDevice {
            id: "Speakers".into(),
            display_name: "Speakers".into(),
            is_default: true,
        };
        let dac = AudioOutputDevice {
            id: "USB DAC".into(),
            display_name: "USB DAC".into(),
            is_default: false,
        };

        // 1. Named preferred active, then unplugged -> ActiveDisconnected
        let snap_without_dac = OutputSnapshot {
            devices: vec![spk.clone()],
            raw_device_ids: vec!["Speakers".into()],
            default_device_id: Some("Speakers".into()),
            default_device_name: Some("Speakers".into()),
        };
        let active_dac = ActiveOutputInfo {
            device_id: "USB DAC".into(),
            display_name: "USB DAC".into(),
            sample_rate: 48_000,
            channels: 2,
            is_fallback: false,
        };
        assert_eq!(
            evaluate_monitor_action(
                &OutputDeviceSelection::Named("USB DAC".into()),
                Some(&active_dac),
                &snap_without_dac
            ),
            MonitorAction::ActiveDisconnected
        );

        // 2. Currently on fallback (Speakers) and preferred USB DAC is plugged back in -> PreferredReconnected
        let active_fallback = ActiveOutputInfo {
            device_id: "Speakers".into(),
            display_name: "Speakers".into(),
            sample_rate: 48_000,
            channels: 2,
            is_fallback: true,
        };
        let snap_with_dac = OutputSnapshot {
            devices: vec![spk.clone(), dac.clone()],
            raw_device_ids: vec!["Speakers".into(), "USB DAC".into()],
            default_device_id: Some("Speakers".into()),
            default_device_name: Some("Speakers".into()),
        };
        assert_eq!(
            evaluate_monitor_action(
                &OutputDeviceSelection::Named("USB DAC".into()),
                Some(&active_fallback),
                &snap_with_dac
            ),
            MonitorAction::PreferredReconnected
        );

        // 3. SystemDefault selected, user manually switches OS default to USB DAC while Speakers remains plugged in -> DefaultChanged
        let active_spk = ActiveOutputInfo {
            device_id: "Speakers".into(),
            display_name: "Speakers".into(),
            sample_rate: 48_000,
            channels: 2,
            is_fallback: false,
        };
        let snap_new_default = OutputSnapshot {
            devices: vec![spk, dac],
            raw_device_ids: vec!["Speakers".into(), "USB DAC".into()],
            default_device_id: Some("USB DAC".into()),
            default_device_name: Some("USB DAC".into()),
        };
        assert_eq!(
            evaluate_monitor_action(
                &OutputDeviceSelection::SystemDefault,
                Some(&active_spk),
                &snap_new_default
            ),
            MonitorAction::DefaultChanged
        );

        // 4. No active stream, then a device appears -> FallbackAvailable
        assert_eq!(
            evaluate_monitor_action(&OutputDeviceSelection::SystemDefault, None, &snap_with_dac),
            MonitorAction::FallbackAvailable
        );
    }

    #[test]
    fn test_output_device_selection_parsing() {
        assert_eq!(
            OutputDeviceSelection::from_option(None),
            OutputDeviceSelection::SystemDefault
        );
        assert_eq!(
            OutputDeviceSelection::from_option(Some("   ".into())),
            OutputDeviceSelection::SystemDefault
        );
        assert_eq!(
            OutputDeviceSelection::from_option(Some(" Headphones ".into())),
            OutputDeviceSelection::Named("Headphones".into())
        );
    }

    #[test]
    fn test_error_callback_deduplication_pattern() {
        let (tx, mut rx) = mpsc::unbounded_channel::<OutputStreamFailure>();
        let emitted = Arc::new(AtomicBool::new(false));
        for _ in 0..10 {
            if !emitted.swap(true, Ordering::AcqRel) {
                let _ = tx.send(OutputStreamFailure {
                    stream_id: 42,
                    reason: "Device disconnected".into(),
                });
            }
        }
        let first = rx.try_recv().expect("first error should be sent");
        assert_eq!(first.stream_id, 42);
        assert!(
            rx.try_recv().is_err(),
            "subsequent errors must be suppressed"
        );
    }

    #[test]
    fn test_managed_output_stream_lifecycle_smoke() {
        let (err_tx, _err_rx) = mpsc::unbounded_channel();
        // Even in headless CI without an audio device, open() must return cleanly without panicking.
        if let Ok(stream) =
            ManagedOutputStream::open(&OutputDeviceSelection::SystemDefault, 1, err_tx)
        {
            let sink = stream.create_sink();
            assert!(sink.empty());
            drop(sink);
            drop(stream);
        }
    }

    #[test]
    fn test_ring_callback_flush_pause_and_underrun_hysteresis() {
        let control = Arc::new(AudioRingControl::new());
        let (mut producer, consumer) = RingBuffer::<f32>::new(4096);
        let refill_threshold = 256;
        let mut cb = CallbackState::new(consumer, control.clone(), 2, refill_threshold);

        // Push 512 samples of 0.5 and activate playback
        for _ in 0..512 {
            producer.push(0.5).unwrap();
        }
        control.produced_samples.store(512, Ordering::Release);
        control.paused_or_muted.store(false, Ordering::Release);
        control.producer_active.store(true, Ordering::Release);

        let mut out = [0.0f32; 256];
        cb.fill_output(&mut out, 0.0f32);
        assert!(out[255] > 0.1, "expected ramped audio output");
        assert_eq!(control.underrun_count.load(Ordering::Relaxed), 0);

        // Pause must preserve remaining samples and output silence after fade-out
        control.paused_or_muted.store(true, Ordering::Release);
        cb.fill_output(&mut out, 0.0f32);
        cb.fill_output(&mut out, 0.0f32);
        assert!(out.iter().all(|&s| s == 0.0));

        // Flush epoch must discard all remaining samples in O(1) and enter silent startup pre-fill
        // without recording a spurious startup underrun.
        control.flush_epoch.fetch_add(1, Ordering::AcqRel);
        control.paused_or_muted.store(false, Ordering::Release);
        cb.fill_output(&mut out, 0.0f32);
        assert!(out.iter().all(|&s| s == 0.0));
        assert_eq!(control.underrun_count.load(Ordering::Relaxed), 0);

        // Push exactly refill_threshold samples so playback starts, then drain past the end to
        // trigger a real mid-stream underrun.
        for _ in 0..256 {
            producer.push(0.5).unwrap();
        }
        control.produced_samples.fetch_add(256, Ordering::Release);
        cb.fill_output(&mut out, 0.0f32);
        assert!(out[255] > 0.1, "expected audio to start after pre-fill");
        assert_eq!(control.underrun_count.load(Ordering::Relaxed), 0);

        // Next callback with empty ring while producer is active triggers a real underrun.
        cb.fill_output(&mut out, 0.0f32);
        assert!(out.iter().all(|&s| s == 0.0));
        assert_eq!(control.underrun_count.load(Ordering::Relaxed), 1);

        // During underrun_recovering, pushing fewer than refill_threshold samples stays silent
        for _ in 0..128 {
            producer.push(0.5).unwrap();
        }
        control.produced_samples.fetch_add(128, Ordering::Release);
        cb.fill_output(&mut out, 0.0f32);
        assert!(
            out.iter().all(|&s| s == 0.0),
            "must wait for refill_threshold before resuming"
        );

        // Once >= refill_threshold samples are available, playback resumes cleanly
        for _ in 0..256 {
            producer.push(0.5).unwrap();
        }
        control.produced_samples.fetch_add(256, Ordering::Release);
        cb.fill_output(&mut out, 0.0f32);
        assert!(out[255] > 0.1, "expected audio to resume after refill");

        // When producer_active becomes false (track end), remaining samples drain to 0 without underrun.
        control.producer_active.store(false, Ordering::Release);
        cb.fill_output(&mut out, 0.0f32);
        assert_eq!(
            control.produced_samples.load(Ordering::Acquire),
            control.consumed_samples.load(Ordering::Acquire)
        );
        assert_eq!(control.underrun_count.load(Ordering::Relaxed), 1);
    }
}
