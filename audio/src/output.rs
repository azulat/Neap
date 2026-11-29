//! Cross-platform audio output device enumeration, selection, and resilient stream management.
//!
//! Wraps `cpal` output devices and `rodio::dynamic_mixer` directly so output stream errors
//! (device unplugs, WASAPI invalidation, ALSA errors, CoreAudio device removal) are surfaced
//! immediately instead of being swallowed, and broken streams are torn down without blocking
//! the audio coordinator thread.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample as CpalSample, SampleFormat, SupportedStreamConfig};
use rodio::dynamic_mixer::{self, DynamicMixerController};
use rodio::Sink;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tracing::{error, info, warn};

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

/// Active output stream controller whose underlying `!Send` `cpal::Stream` lives on a dedicated
/// owner thread so teardown never blocks the audio runtime even on stalled drivers.
pub struct ManagedOutputStream {
    pub info: ActiveOutputInfo,
    mixer: Arc<DynamicMixerController<f32>>,
    callback_ticks: Arc<AtomicU64>,
    _shutdown_tx: std_mpsc::Sender<()>,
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
}

struct OwnerThreadInit {
    info: ActiveOutputInfo,
    mixer: Arc<DynamicMixerController<f32>>,
    callback_ticks: Arc<AtomicU64>,
}

struct OpenedCpalDevice {
    info: ActiveOutputInfo,
    mixer: Arc<DynamicMixerController<f32>>,
    callback_ticks: Arc<AtomicU64>,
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
    let mixer_rx = Arc::new(Mutex::new(mixer_rx));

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
            let rx = mixer_rx.clone();
            device.build_output_stream::<$sample_ty, _, _>(
                &stream_config,
                move |data, _| {
                    ticks.fetch_add(1, Ordering::Relaxed);
                    let mut guard = match rx.lock() {
                        Ok(g) => g,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    for slot in data.iter_mut() {
                        *slot = guard
                            .next()
                            .map(CpalSample::from_sample)
                            .unwrap_or($silence);
                    }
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
}
