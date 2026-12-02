//! Neap Audio Subsystem
//!
//! Provides the dedicated audio playback thread, Symphonia decoding (FLAC/AAC),
//! Rodio/CPAL output stream handling, sample-accurate gapless transitions,
//! and MPSC channel message passing.

use reqwest::Client;
use rodio::{Sink, Source};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use thiserror::Error;
use tokio::sync::mpsc;
use tracing::{error, info, warn};

pub mod gapless;
pub mod output;
pub mod source;
pub mod stream;

pub use gapless::{GaplessClock, GaplessInternalEvent, GaplessSource, PreparedTrack};
pub use output::{
    enumerate_output_snapshot, ActiveOutputInfo, AudioOutputDevice, ManagedOutputStream,
    MonitorAction, OutputDeviceSelection, OutputPlaybackControl, OutputSnapshot,
    OutputStreamFailure,
};
pub use source::SymphoniaSource;
pub use stream::{StreamBufferWriter, StreamReader};

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("Audio device initialization failed: {0}")]
    DeviceInitialization(String),

    #[error("Decoding error: {0}")]
    Decoder(String),

    #[error("Playback pipeline error: {0}")]
    Playback(String),

    #[error("Network streaming error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioBufferQuality {
    Low,
    #[default]
    Lossless,
    HiRes,
}

impl AudioBufferQuality {
    /// Target read-ahead window duration in seconds assigned to each quality tier.
    pub const READ_AHEAD_SECS: u64 = 30;

    /// Return the read-ahead window duration in seconds for this quality tier.
    pub fn read_ahead_secs(&self) -> u64 {
        Self::READ_AHEAD_SECS
    }

    /// Return the 30-second read-ahead buffer target in bytes.
    /// If content_length and duration_secs are known, computes (content_length / duration_secs) * 30,
    /// clamped within the safe limits for this quality tier.
    pub fn read_ahead_bytes(
        &self,
        content_length: Option<u64>,
        duration_secs: Option<u64>,
    ) -> usize {
        if let (Some(bytes), Some(dur)) = (content_length, duration_secs) {
            if dur > 0 && bytes > 0 {
                let bytes_per_sec = bytes / dur;
                let target_30s = (bytes_per_sec * Self::READ_AHEAD_SECS) as usize;
                return match self {
                    Self::Low => target_30s.clamp(1024 * 1024, 2 * 1024 * 1024),
                    Self::Lossless => target_30s.clamp(3 * 1024 * 1024, 7 * 1024 * 1024),
                    Self::HiRes => target_30s.clamp(10 * 1024 * 1024, 22 * 1024 * 1024),
                };
            }
        }
        match self {
            Self::Low => 1_536 * 1024,       // 1.5 MB (~320 kbps * 30s)
            Self::Lossless => 5_632 * 1024,  // 5.5 MB (~1,411 kbps * 30s)
            Self::HiRes => 16 * 1024 * 1024, // 16 MB (~4,200 kbps * 30s)
        }
    }

    /// Return the read-ahead buffer budget in bytes scaled proportionally for `target_secs`
    /// out of the tier's full `read_ahead_secs()` window.
    pub fn read_ahead_bytes_for_secs(
        &self,
        content_length: Option<u64>,
        duration_secs: Option<u64>,
        target_secs: u64,
    ) -> usize {
        if target_secs == 0 {
            return 0;
        }
        let full = self.read_ahead_bytes(content_length, duration_secs);
        let window_secs = self.read_ahead_secs();
        if target_secs >= window_secs {
            return full;
        }
        ((full as u64 * target_secs) / window_secs) as usize
    }

    /// Return initial pre-buffer threshold before starting playback.
    pub fn initial_threshold(&self, total_len: Option<u64>) -> usize {
        let base = match self {
            Self::Low => 256 * 1024,
            Self::Lossless => 512 * 1024,
            Self::HiRes => 1536 * 1024,
        };
        total_len
            .map(|len| (len as usize).min(base))
            .unwrap_or(base)
    }

    /// Return bytes to keep behind the reader position for small seeks and transitions.
    pub fn keep_behind_bytes(&self) -> usize {
        match self {
            Self::Low => 512 * 1024,
            Self::Lossless => 1536 * 1024,
            Self::HiRes => 3 * 1024 * 1024,
        }
    }
}

/// Commands sent from UI to the dedicated audio thread.
#[derive(Debug, Clone)]
pub enum AudioCommand {
    Play {
        track_id: u64,
        generation: u64,
        url: String,
        start_position: Option<Duration>,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    },
    PreloadNext {
        track_id: u64,
        generation: u64,
        url: String,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    },
    PreloadRepeatCurrent {
        track_id: u64,
        generation: u64,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    },
    CancelPreload,
    PromotePreloaded {
        track_id: u64,
        expected_generation: u64,
        fallback_url: String,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    },
    Pause,
    Resume,
    Stop,
    Seek(Duration),
    SetVolume(f32),
    SetOutputDevice(OutputDeviceSelection),
    RefreshOutputDevices,
}

/// Events sent from the audio thread back to the UI.
#[derive(Debug, Clone)]
pub enum AudioEvent {
    Position {
        generation: u64,
        position: Duration,
    },
    StateChanged(PlaybackStatus),
    ReadyForPreload {
        for_generation: u64,
    },
    PreloadReady {
        track_id: u64,
        generation: u64,
    },
    PreloadFailed {
        track_id: u64,
        generation: u64,
        reason: String,
    },
    GaplessTransition {
        from_generation: u64,
        to_generation: u64,
        track_id: u64,
    },
    TrackEnded {
        generation: u64,
    },
    OutputDevicesUpdated {
        devices: Vec<AudioOutputDevice>,
        default_device_name: Option<String>,
        active: Option<ActiveOutputInfo>,
    },
    OutputDeviceDisconnected {
        paused: bool,
    },
    ResumeNeedsUrlReload {
        track_id: u64,
        position: Duration,
    },
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
    Buffering,
}

/// Controller handle for sending commands to the dedicated audio playback thread.
#[derive(Debug, Clone)]
pub struct AudioPlayer {
    command_tx: mpsc::Sender<AudioCommand>,
}

impl AudioPlayer {
    /// Spawn the dedicated audio playback thread using the OS default output device.
    pub fn spawn() -> Result<(Self, mpsc::Receiver<AudioEvent>), AudioError> {
        Self::spawn_with_output(OutputDeviceSelection::SystemDefault)
    }

    /// Spawn the dedicated audio playback thread with an initial preferred output device.
    pub fn spawn_with_output(
        initial_selection: OutputDeviceSelection,
    ) -> Result<(Self, mpsc::Receiver<AudioEvent>), AudioError> {
        let (command_tx, command_rx) = mpsc::channel(32);
        let (event_tx, event_rx) = mpsc::channel(64);

        std::thread::Builder::new()
            .name("neap-audio".into())
            .spawn(move || {
                run_audio_thread(command_rx, event_tx, initial_selection);
            })
            .map_err(|e| AudioError::Playback(format!("Failed to spawn audio thread: {e}")))?;

        Ok((Self { command_tx }, event_rx))
    }

    pub async fn send(&self, command: AudioCommand) -> Result<(), AudioError> {
        self.command_tx
            .send(command)
            .await
            .map_err(|e| AudioError::Playback(format!("Failed to send audio command: {e}")))
    }

    pub fn try_send(&self, command: AudioCommand) -> Result<(), AudioError> {
        self.command_tx
            .try_send(command)
            .map_err(|e| AudioError::Playback(format!("Failed to try_send audio command: {e}")))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn play_stream(
        &self,
        track_id: u64,
        generation: u64,
        url: impl Into<String>,
        start_position: Option<Duration>,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::Play {
            track_id,
            generation,
            url: url.into(),
            start_position,
            quality,
            duration_secs,
        })
        .await
    }

    pub async fn preload_next(
        &self,
        track_id: u64,
        generation: u64,
        url: impl Into<String>,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::PreloadNext {
            track_id,
            generation,
            url: url.into(),
            quality,
            duration_secs,
        })
        .await
    }

    pub async fn preload_repeat_current(
        &self,
        track_id: u64,
        generation: u64,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::PreloadRepeatCurrent {
            track_id,
            generation,
            quality,
            duration_secs,
        })
        .await
    }

    pub async fn cancel_preload(&self) -> Result<(), AudioError> {
        self.send(AudioCommand::CancelPreload).await
    }

    pub async fn promote_preloaded(
        &self,
        track_id: u64,
        expected_generation: u64,
        fallback_url: impl Into<String>,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::PromotePreloaded {
            track_id,
            expected_generation,
            fallback_url: fallback_url.into(),
            quality,
            duration_secs,
        })
        .await
    }

    pub async fn pause(&self) -> Result<(), AudioError> {
        self.send(AudioCommand::Pause).await
    }

    pub async fn resume(&self) -> Result<(), AudioError> {
        self.send(AudioCommand::Resume).await
    }

    pub async fn stop(&self) -> Result<(), AudioError> {
        self.send(AudioCommand::Stop).await
    }

    pub async fn seek(&self, position: Duration) -> Result<(), AudioError> {
        self.send(AudioCommand::Seek(position)).await
    }

    pub async fn set_volume(&self, volume: f32) -> Result<(), AudioError> {
        self.send(AudioCommand::SetVolume(volume)).await
    }

    pub async fn set_output_device(
        &self,
        selection: OutputDeviceSelection,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::SetOutputDevice(selection)).await
    }

    pub async fn refresh_output_devices(&self) -> Result<(), AudioError> {
        self.send(AudioCommand::RefreshOutputDevices).await
    }
}

/// Download budget mode for progressive streaming.
#[derive(Clone)]
enum DownloadBudget {
    /// Active playback: buffer full 30s read-ahead for this quality tier.
    Active { full_bytes: usize },
    /// Preloading next track: share the active track's read-ahead window dynamically
    /// until promoted, then smoothly expand to the full 30s read-ahead without reconnecting.
    Preload {
        full_bytes: usize,
        initial_threshold: usize,
        next_quality: AudioBufferQuality,
        total_len: Option<u64>,
        duration_secs: Option<u64>,
        active_remaining_ms: Arc<AtomicU64>,
        active_window_secs: u64,
        is_promoted: Arc<AtomicBool>,
        promote_notify: Arc<tokio::sync::Notify>,
    },
}

impl DownloadBudget {
    fn is_cancelled(&self, token_counter: &AtomicU64, expected_token: u64) -> bool {
        match self {
            Self::Active { .. } => token_counter.load(Ordering::SeqCst) != expected_token,
            // Once a preloaded track is promoted to active playback, preload_token changes
            // for subsequent tracks must never cancel this active stream.
            Self::Preload { is_promoted, .. } => {
                !is_promoted.load(Ordering::Acquire)
                    && token_counter.load(Ordering::SeqCst) != expected_token
            }
        }
    }

    fn current_cap_bytes(&self) -> usize {
        match self {
            Self::Active { full_bytes } => *full_bytes,
            Self::Preload {
                full_bytes,
                initial_threshold,
                next_quality,
                total_len,
                duration_secs,
                active_remaining_ms,
                active_window_secs,
                is_promoted,
                ..
            } => {
                if is_promoted.load(Ordering::Acquire) {
                    return *full_bytes;
                }
                let rem_ms = active_remaining_ms.load(Ordering::Relaxed);
                let budget_secs = if rem_ms == u64::MAX {
                    0
                } else {
                    let rem_secs = rem_ms / 1000;
                    active_window_secs.saturating_sub(rem_secs)
                };
                let scaled =
                    next_quality.read_ahead_bytes_for_secs(*total_len, *duration_secs, budget_secs);
                (*initial_threshold).max(scaled).min(*full_bytes)
            }
        }
    }

    fn promote_notify(&self) -> Option<&Arc<tokio::sync::Notify>> {
        match self {
            Self::Active { .. } => None,
            Self::Preload { promote_notify, .. } => Some(promote_notify),
        }
    }
}

enum StreamOpenError {
    Cancelled,
    UrlExpired,
    Failed(String),
}

/// Fetch initial HTTP response and download at least `initial_threshold` bytes into `StreamReader`.
async fn open_and_prebuffer_stream(
    url: &str,
    quality: AudioBufferQuality,
    http: &Client,
    token_counter: &AtomicU64,
    expected_token: u64,
) -> Result<(reqwest::Response, StreamBufferWriter, StreamReader, usize), StreamOpenError> {
    let resp_result = tokio::time::timeout(Duration::from_secs(10), http.get(url).send()).await;
    let mut response = match resp_result {
        Ok(Ok(resp)) => resp,
        Ok(Err(e)) => {
            return Err(StreamOpenError::Failed(format!(
                "HTTP stream request failed: {e}"
            )))
        }
        Err(_) => {
            return Err(StreamOpenError::Failed(
                "HTTP stream request timed out".into(),
            ))
        }
    };

    if token_counter.load(Ordering::SeqCst) != expected_token {
        return Err(StreamOpenError::Cancelled);
    }

    if !response.status().is_success() {
        let status = response.status();
        if matches!(
            status,
            reqwest::StatusCode::UNAUTHORIZED
                | reqwest::StatusCode::FORBIDDEN
                | reqwest::StatusCode::GONE
        ) {
            return Err(StreamOpenError::UrlExpired);
        }
        return Err(StreamOpenError::Failed(format!(
            "HTTP stream request returned status {status}"
        )));
    }

    let total_len = response.content_length();
    let (writer, reader) = StreamReader::new(total_len, quality.keep_behind_bytes());
    let initial_threshold = quality.initial_threshold(total_len);

    while writer.current_len() < initial_threshold && !writer.is_aborted() {
        if token_counter.load(Ordering::SeqCst) != expected_token {
            writer.abort();
            return Err(StreamOpenError::Cancelled);
        }
        let chunk_res = tokio::time::timeout(Duration::from_secs(10), response.chunk()).await;
        match chunk_res {
            Ok(Ok(Some(chunk))) => writer.append(&chunk),
            Ok(Ok(None)) => {
                writer.finish();
                break;
            }
            Ok(Err(e)) => {
                writer.fail(e.to_string());
                return Err(StreamOpenError::Failed(format!(
                    "Network stream error: {e}"
                )));
            }
            Err(_) => {
                writer.fail("Initial audio chunk download timed out".into());
                return Err(StreamOpenError::Failed("Initial download timed out".into()));
            }
        }
    }

    Ok((response, writer, reader, initial_threshold))
}

/// RAII guard ensuring a `StreamReader` never deadlocks waiting for chunks if
/// `spawn_download_loop` exits unexpectedly while another writer clone is still alive.
struct DownloadDropGuard {
    writer: StreamBufferWriter,
}

impl Drop for DownloadDropGuard {
    fn drop(&mut self) {
        if !self.writer.is_finished()
            && !self.writer.is_aborted()
            && self.writer.has_active_readers()
        {
            self.writer
                .fail("Audio download task exited unexpectedly".into());
        }
    }
}

/// Shared background download loop handling read-ahead backpressure and HTTP Range seeks.
#[allow(clippy::too_many_arguments)]
fn spawn_download_loop(
    mut current_response: reqwest::Response,
    writer_download: StreamBufferWriter,
    http_clone: Client,
    url_clone: String,
    token_counter: Arc<AtomicU64>,
    expected_token: u64,
    budget: DownloadBudget,
) -> tokio::task::JoinHandle<()> {
    let seek_notify = writer_download.seek_notify();
    tokio::spawn(async move {
        let _guard = DownloadDropGuard {
            writer: writer_download.clone(),
        };
        loop {
            if writer_download.is_aborted()
                || !writer_download.has_active_readers()
                || writer_download.has_complete_file()
            {
                break;
            }
            if budget.is_cancelled(&token_counter, expected_token) {
                writer_download.abort();
                break;
            }

            if let Some(target_offset) = writer_download.take_seek_request() {
                info!(
                    "Stream seek requested to byte offset {target_offset}; requesting HTTP Range"
                );
                let range_header = format!("bytes={target_offset}-");
                let range_res = tokio::time::timeout(
                    Duration::from_secs(10),
                    http_clone
                        .get(&url_clone)
                        .header(reqwest::header::RANGE, range_header)
                        .send(),
                )
                .await;

                match range_res {
                    Ok(Ok(resp)) => {
                        if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                            writer_download.reset_window(target_offset);
                            current_response = resp;
                        } else if resp.status() == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
                            warn!("HTTP Range {target_offset}- returned 416 Range Not Satisfiable");
                            writer_download.clear_in_flight_seek();
                            writer_download.finish();
                        } else if resp.status().is_success() {
                            warn!(
                                "HTTP Range not supported (status {}); falling back to sequential stream",
                                resp.status()
                            );
                            writer_download.mark_range_unsupported();
                            writer_download.reset_window(0);
                            current_response = resp;
                        } else {
                            let status = resp.status();
                            error!("HTTP Range request failed with status: {status}");
                            writer_download.fail(format!("HTTP Range request failed: {status}"));
                            break;
                        }
                    }
                    Ok(Err(e)) => {
                        error!("HTTP Range request network error: {e}");
                        writer_download.fail(format!("HTTP Range request error: {e}"));
                        break;
                    }
                    Err(_) => {
                        error!("HTTP Range request timed out after 10s");
                        writer_download.fail("HTTP Range request timed out".into());
                        break;
                    }
                }
                continue;
            }

            if writer_download.is_finished() {
                tokio::select! {
                    _ = seek_notify.notified() => continue,
                    _ = tokio::time::sleep(Duration::from_millis(500)) => continue,
                }
            }

            while writer_download.buffered_ahead() >= budget.current_cap_bytes()
                && !writer_download.is_finished()
                && !writer_download.is_aborted()
                && writer_download.has_active_readers()
                && !budget.is_cancelled(&token_counter, expected_token)
            {
                if let Some(promote_notify) = budget.promote_notify() {
                    tokio::select! {
                        _ = seek_notify.notified() => break,
                        _ = promote_notify.notified() => {},
                        _ = tokio::time::sleep(Duration::from_millis(100)) => {},
                    }
                } else {
                    tokio::select! {
                        _ = seek_notify.notified() => break,
                        _ = tokio::time::sleep(Duration::from_millis(50)) => {},
                    }
                }
            }

            if writer_download.is_aborted() || !writer_download.has_active_readers() {
                break;
            }
            if budget.is_cancelled(&token_counter, expected_token) {
                writer_download.abort();
                break;
            }

            if writer_download.is_finished() || writer_download.has_seek_request() {
                continue;
            }

            tokio::select! {
                _ = seek_notify.notified() => continue,
                chunk_res = tokio::time::timeout(Duration::from_secs(10), current_response.chunk()) => {
                    match chunk_res {
                        Ok(Ok(Some(chunk))) => {
                            writer_download.append(&chunk);
                        }
                        Ok(Ok(None)) => {
                            writer_download.finish();
                            continue;
                        }
                        Ok(Err(e)) => {
                            error!("Error in progressive audio stream download: {e}");
                            writer_download.fail(e.to_string());
                            break;
                        }
                        Err(_) => {
                            error!("Progressive stream chunk timed out after 10s");
                            writer_download.fail("Stream chunk timed out".into());
                            break;
                        }
                    }
                }
            }
        }
    })
}

/// Shared bundle for the audio engine's gapless pipeline.
#[derive(Clone)]
struct GaplessHandles {
    next_slot: Arc<Mutex<Option<PreparedTrack>>>,
    clock: Arc<GaplessClock>,
    retire_tx: mpsc::UnboundedSender<SymphoniaSource>,
    gapless_event_tx: mpsc::UnboundedSender<GaplessInternalEvent>,
}

/// Helper to spawn progressive chunk streaming and active playback pipeline.
#[allow(clippy::too_many_arguments)]
fn spawn_progressive_playback(
    track_id: u64,
    track_generation: u64,
    url: String,
    start_position: Option<Duration>,
    quality: AudioBufferQuality,
    duration_secs: Option<u64>,
    http: Client,
    sink: Arc<Mutex<Option<Sink>>>,
    playback_control: Option<OutputPlaybackControl>,
    event_tx: mpsc::Sender<AudioEvent>,
    is_playing: Arc<AtomicBool>,
    writer_slot: Arc<Mutex<Option<StreamBufferWriter>>>,
    stream_token: Arc<AtomicU64>,
    my_token: u64,
    base_position_ms: Arc<AtomicU64>,
    gapless: GaplessHandles,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let (response, writer, reader, _) =
            match open_and_prebuffer_stream(&url, quality, &http, &stream_token, my_token).await {
                Ok(res) => res,
                Err(StreamOpenError::Cancelled) => return,
                Err(StreamOpenError::UrlExpired) => {
                    if stream_token.load(Ordering::SeqCst) == my_token {
                        is_playing.store(false, Ordering::SeqCst);
                        let _ = event_tx
                            .send(AudioEvent::ResumeNeedsUrlReload {
                                track_id,
                                position: start_position.unwrap_or(Duration::ZERO),
                            })
                            .await;
                    }
                    return;
                }
                Err(StreamOpenError::Failed(err_msg)) => {
                    if stream_token.load(Ordering::SeqCst) == my_token {
                        error!("Stream initialization failed: {err_msg}");
                        let _ = event_tx.send(AudioEvent::Error(err_msg)).await;
                        is_playing.store(false, Ordering::SeqCst);
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                            .await;
                    }
                    return;
                }
            };

        if stream_token.load(Ordering::SeqCst) != my_token || writer.is_aborted() {
            return;
        }

        let total_len = response.content_length();
        *writer_slot.lock().unwrap() = Some(writer.clone());

        let download_task = spawn_download_loop(
            response,
            writer.clone(),
            http,
            url,
            stream_token.clone(),
            my_token,
            DownloadBudget::Active {
                full_bytes: quality.read_ahead_bytes(total_len, duration_secs),
            },
        );

        let symphonia_res = tokio::task::spawn_blocking(move || {
            let mut symphonia_src = SymphoniaSource::new(reader, None)?;
            let actual_pos = if let Some(pos) = start_position {
                if let Err(e) = symphonia_src.try_seek(pos) {
                    warn!("Initial seek to {:?} failed: {:?}", pos, e);
                    Duration::ZERO
                } else {
                    pos
                }
            } else {
                Duration::ZERO
            };
            Ok::<_, AudioError>((symphonia_src, actual_pos))
        })
        .await;

        if stream_token.load(Ordering::SeqCst) != my_token || writer.is_aborted() {
            download_task.abort();
            return;
        }

        match symphonia_res {
            Ok(Ok((symphonia_src, actual_pos))) => {
                base_position_ms.store(actual_pos.as_millis() as u64, Ordering::SeqCst);
                let gapless_src = GaplessSource::new(
                    PreparedTrack::new(track_id, track_generation, symphonia_src),
                    gapless.next_slot,
                    gapless.clock,
                    gapless.retire_tx,
                    gapless.gapless_event_tx,
                );
                let appended = {
                    let s_guard = sink.lock().unwrap();
                    if let Some(ref s) = *s_guard {
                        s.append(gapless_src);
                        s.play();
                        if let Some(ref ctrl) = playback_control {
                            ctrl.set_playback_active(true);
                            ctrl.set_paused(false);
                        }
                        true
                    } else {
                        false
                    }
                };
                if !appended {
                    download_task.abort();
                    is_playing.store(false, Ordering::SeqCst);
                    return;
                }
                is_playing.store(true, Ordering::SeqCst);
                let _ = event_tx
                    .send(AudioEvent::StateChanged(PlaybackStatus::Playing))
                    .await;
                let _ = event_tx
                    .send(AudioEvent::Position {
                        generation: track_generation,
                        position: actual_pos,
                    })
                    .await;

                let _ = download_task.await;
            }
            Ok(Err(e)) => {
                download_task.abort();
                let err_str = e.to_string();
                error!("Symphonia source initialization failed: {err_str}");
                if stream_token.load(Ordering::SeqCst) == my_token {
                    let _ = event_tx
                        .send(AudioEvent::Error(format!("Decoding failed: {err_str}")))
                        .await;
                    is_playing.store(false, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                        .await;
                }
            }
            Err(e) => {
                download_task.abort();
                let err_str = e.to_string();
                error!("Symphonia spawn_blocking join error: {err_str}");
                if stream_token.load(Ordering::SeqCst) == my_token {
                    let _ = event_tx
                        .send(AudioEvent::Error(format!("Decoding task error: {err_str}")))
                        .await;
                    is_playing.store(false, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                        .await;
                }
            }
        }
    })
}

/// Spawn progressive preloading for the next queued track sharing the active buffer window.
#[allow(clippy::too_many_arguments)]
fn spawn_preload_playback(
    track_id: u64,
    preload_generation: u64,
    url: String,
    quality: AudioBufferQuality,
    duration_secs: Option<u64>,
    http: Client,
    event_tx: mpsc::Sender<AudioEvent>,
    writer_slot: Arc<Mutex<Option<StreamBufferWriter>>>,
    preload_token: Arc<AtomicU64>,
    my_preload_token: u64,
    active_remaining_ms: Arc<AtomicU64>,
    active_window_secs: u64,
    is_promoted: Arc<AtomicBool>,
    promote_notify: Arc<tokio::sync::Notify>,
    next_slot: Arc<Mutex<Option<PreparedTrack>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let (response, writer, reader, initial_threshold) =
            match open_and_prebuffer_stream(&url, quality, &http, &preload_token, my_preload_token)
                .await
            {
                Ok(res) => res,
                Err(err) => {
                    let reason = match err {
                        StreamOpenError::Cancelled => return,
                        StreamOpenError::UrlExpired => "Stream URL expired".to_string(),
                        StreamOpenError::Failed(r) => r,
                    };
                    if preload_token.load(Ordering::SeqCst) == my_preload_token {
                        warn!("Preload failed for track {track_id}: {reason}");
                        let _ = event_tx
                            .send(AudioEvent::PreloadFailed {
                                track_id,
                                generation: preload_generation,
                                reason,
                            })
                            .await;
                    }
                    return;
                }
            };

        if preload_token.load(Ordering::SeqCst) != my_preload_token || writer.is_aborted() {
            return;
        }

        let total_len = response.content_length();
        *writer_slot.lock().unwrap() = Some(writer.clone());

        let is_promoted_for_track = is_promoted.clone();
        let promote_notify_for_track = promote_notify.clone();
        let download_task = spawn_download_loop(
            response,
            writer.clone(),
            http,
            url,
            preload_token.clone(),
            my_preload_token,
            DownloadBudget::Preload {
                full_bytes: quality.read_ahead_bytes(total_len, duration_secs),
                initial_threshold,
                next_quality: quality,
                total_len,
                duration_secs,
                active_remaining_ms,
                active_window_secs,
                is_promoted,
                promote_notify,
            },
        );

        let symphonia_res =
            tokio::task::spawn_blocking(move || SymphoniaSource::new(reader, None)).await;

        if preload_token.load(Ordering::SeqCst) != my_preload_token || writer.is_aborted() {
            download_task.abort();
            return;
        }

        match symphonia_res {
            Ok(Ok(symphonia_src)) => {
                {
                    let mut slot = next_slot.lock().unwrap();
                    if preload_token.load(Ordering::SeqCst) != my_preload_token
                        || writer.is_aborted()
                    {
                        download_task.abort();
                        return;
                    }
                    *slot = Some(PreparedTrack {
                        track_id,
                        generation: preload_generation,
                        source: symphonia_src,
                        is_promoted: Some(is_promoted_for_track),
                        promote_notify: Some(promote_notify_for_track),
                    });
                }
                let _ = event_tx
                    .send(AudioEvent::PreloadReady {
                        track_id,
                        generation: preload_generation,
                    })
                    .await;

                let _ = download_task.await;
            }
            Ok(Err(e)) => {
                download_task.abort();
                if preload_token.load(Ordering::SeqCst) == my_preload_token {
                    let _ = event_tx
                        .send(AudioEvent::PreloadFailed {
                            track_id,
                            generation: preload_generation,
                            reason: format!("Preload decoding failed: {e}"),
                        })
                        .await;
                }
            }
            Err(e) => {
                download_task.abort();
                if preload_token.load(Ordering::SeqCst) == my_preload_token {
                    let _ = event_tx
                        .send(AudioEvent::PreloadFailed {
                            track_id,
                            generation: preload_generation,
                            reason: format!("Preload task error: {e}"),
                        })
                        .await;
                }
            }
        }
    })
}

/// Preload a fresh decoder for `RepeatMode::Once` directly from the in-memory completed stream.
fn spawn_repeat_preload_from_memory(
    track_id: u64,
    preload_generation: u64,
    reader: StreamReader,
    event_tx: mpsc::Sender<AudioEvent>,
    preload_token: Arc<AtomicU64>,
    my_preload_token: u64,
    next_slot: Arc<Mutex<Option<PreparedTrack>>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let symphonia_res =
            tokio::task::spawn_blocking(move || SymphoniaSource::new(reader, None)).await;

        if preload_token.load(Ordering::SeqCst) != my_preload_token {
            return;
        }

        match symphonia_res {
            Ok(Ok(symphonia_src)) => {
                {
                    let mut slot = next_slot.lock().unwrap();
                    if preload_token.load(Ordering::SeqCst) != my_preload_token {
                        return;
                    }
                    *slot = Some(PreparedTrack::new(
                        track_id,
                        preload_generation,
                        symphonia_src,
                    ));
                }
                let _ = event_tx
                    .send(AudioEvent::PreloadReady {
                        track_id,
                        generation: preload_generation,
                    })
                    .await;
            }
            Ok(Err(e)) => {
                if preload_token.load(Ordering::SeqCst) == my_preload_token {
                    let _ = event_tx
                        .send(AudioEvent::PreloadFailed {
                            track_id,
                            generation: preload_generation,
                            reason: format!("Repeat preload decode failed: {e}"),
                        })
                        .await;
                }
            }
            Err(e) => {
                if preload_token.load(Ordering::SeqCst) == my_preload_token {
                    let _ = event_tx
                        .send(AudioEvent::PreloadFailed {
                            track_id,
                            generation: preload_generation,
                            reason: format!("Repeat preload task error: {e}"),
                        })
                        .await;
                }
            }
        }
    })
}

#[derive(Clone)]
struct ActiveStreamMeta {
    track_id: u64,
    url: String,
    quality: AudioBufferQuality,
    duration_secs: Option<u64>,
}

type EmittedOutputUi = (
    Vec<AudioOutputDevice>,
    Option<String>,
    Option<ActiveOutputInfo>,
);

struct EngineOutput {
    preferred: OutputDeviceSelection,
    active_output: Option<ManagedOutputStream>,
    active_stream_id: u64,
    next_stream_id: u64,
    sink: Arc<Mutex<Option<Sink>>>,
    volume: f32,
    pending_resume_position: Option<Duration>,
    desired_playing: bool,
    last_callback_ticks: u64,
    stalled_ticks: u32,
    last_emitted_ui: Option<EmittedOutputUi>,
}

impl EngineOutput {
    fn new(
        initial_selection: OutputDeviceSelection,
        error_tx: &mpsc::UnboundedSender<OutputStreamFailure>,
    ) -> Self {
        let mut out = Self {
            preferred: initial_selection,
            active_output: None,
            active_stream_id: 0,
            next_stream_id: 0,
            sink: Arc::new(Mutex::new(None)),
            volume: 1.0,
            pending_resume_position: None,
            desired_playing: false,
            last_callback_ticks: 0,
            stalled_ticks: 0,
            last_emitted_ui: None,
        };
        out.open_stream(error_tx);
        out
    }

    fn open_stream(&mut self, error_tx: &mpsc::UnboundedSender<OutputStreamFailure>) {
        self.next_stream_id += 1;
        let sid = self.next_stream_id;
        match ManagedOutputStream::open(&self.preferred, sid, error_tx.clone()) {
            Ok(stream) => {
                let new_sink = stream.create_sink();
                new_sink.set_volume(1.0);
                stream.set_volume(self.volume);
                stream.set_paused(true);
                stream.set_playback_active(false);
                *self.sink.lock().unwrap() = Some(new_sink);
                self.last_callback_ticks = stream.callback_ticks();
                self.stalled_ticks = 0;
                self.active_stream_id = sid;
                self.active_output = Some(stream);
            }
            Err(err) => {
                warn!("No audio output device available ({err}); waiting for device");
                *self.sink.lock().unwrap() = None;
                self.active_output = None;
                self.active_stream_id = 0;
                self.last_callback_ticks = 0;
                self.stalled_ticks = 0;
            }
        }
    }

    fn drop_stream(&mut self) {
        if let Some(ref stream) = self.active_output {
            stream.set_playback_active(false);
            stream.set_paused(true);
            stream.flush();
        }
        if let Some(old_sink) = self.sink.lock().unwrap().take() {
            old_sink.stop();
        }
        self.active_output = None;
        self.active_stream_id = 0;
        self.last_callback_ticks = 0;
        self.stalled_ticks = 0;
    }

    fn reset_sink_for_playback(
        &mut self,
        error_tx: &mpsc::UnboundedSender<OutputStreamFailure>,
    ) -> bool {
        if self.active_output.is_none() {
            self.open_stream(error_tx);
        }
        let Some(ref stream) = self.active_output else {
            return false;
        };
        stream.set_playback_active(false);
        stream.set_paused(true);
        let new_sink = stream.create_sink();
        new_sink.set_volume(1.0);
        {
            let mut guard = self.sink.lock().unwrap();
            if let Some(old) = guard.take() {
                old.stop();
            }
            *guard = Some(new_sink);
        }
        stream.flush();
        self.last_callback_ticks = stream.callback_ticks();
        self.stalled_ticks = 0;
        true
    }

    fn set_volume(&mut self, vol: f32) {
        self.volume = vol.clamp(0.0, 1.5);
        if let Some(ref stream) = self.active_output {
            stream.set_volume(self.volume);
        }
    }

    fn set_playing_state(&self, playing: bool) {
        if let Some(ref stream) = self.active_output {
            if playing {
                stream.set_paused(false);
                stream.set_playback_active(true);
            } else {
                stream.set_paused(true);
                stream.set_playback_active(false);
            }
        }
    }

    fn flush_output(&self) {
        if let Some(ref stream) = self.active_output {
            stream.set_playback_active(false);
            stream.set_paused(true);
            stream.flush();
        }
    }

    fn buffered_samples(&self) -> usize {
        self.active_output
            .as_ref()
            .map_or(0, |s| s.buffered_samples())
    }

    fn buffered_duration(&self) -> Duration {
        self.active_output
            .as_ref()
            .map_or(Duration::ZERO, |s| s.buffered_duration())
    }

    fn take_underrun_count(&self) -> u64 {
        self.active_output
            .as_ref()
            .map_or(0, |s| s.take_underrun_count())
    }

    fn check_watchdog(&mut self, is_playing: bool, sink_empty: bool) -> Option<String> {
        if !is_playing || sink_empty {
            self.stalled_ticks = 0;
            return None;
        }
        let Some(ref stream) = self.active_output else {
            self.stalled_ticks = 0;
            return None;
        };
        let sink_paused = self
            .sink
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(|s| s.is_paused());
        if sink_paused {
            self.stalled_ticks = 0;
            return None;
        }

        let ticks = stream.callback_ticks();
        if ticks != self.last_callback_ticks {
            self.last_callback_ticks = ticks;
            self.stalled_ticks = 0;
            None
        } else {
            self.stalled_ticks += 1;
            if self.stalled_ticks >= 8 {
                self.stalled_ticks = 0;
                Some("Audio output callback stalled for 2s".to_string())
            } else {
                None
            }
        }
    }

    async fn emit_devices_if_changed(
        &mut self,
        snapshot: &OutputSnapshot,
        event_tx: &mpsc::Sender<AudioEvent>,
    ) {
        let active_info = self.active_output.as_ref().map(|o| o.info.clone());
        let state = (
            snapshot.devices.clone(),
            snapshot.default_device_name.clone(),
            active_info,
        );
        if self.last_emitted_ui.as_ref() != Some(&state) {
            self.last_emitted_ui = Some(state.clone());
            let _ = event_tx
                .send(AudioEvent::OutputDevicesUpdated {
                    devices: state.0,
                    default_device_name: state.1,
                    active: state.2,
                })
                .await;
        }
    }
}

fn current_playback_position(
    base_position_ms: &AtomicU64,
    clock: &GaplessClock,
    current_generation: u64,
    current_stream: Option<&ActiveStreamMeta>,
    buffered_duration: Duration,
) -> Duration {
    let base = Duration::from_millis(base_position_ms.load(Ordering::SeqCst));
    let elapsed = clock
        .position_for_generation(current_generation)
        .unwrap_or(Duration::ZERO)
        .saturating_sub(buffered_duration);
    let mut pos = base + elapsed;
    if let Some(meta) = current_stream {
        if let Some(dur) = meta.duration_secs {
            pos = pos.min(Duration::from_secs(dur));
        }
    }
    pos
}

fn spawn_output_snapshot_refresh(
    monitor_inflight: &mut bool,
    snapshot_tx: &mpsc::UnboundedSender<OutputSnapshot>,
) {
    if *monitor_inflight {
        return;
    }
    *monitor_inflight = true;
    let tx = snapshot_tx.clone();
    tokio::task::spawn_blocking(move || {
        let snap = enumerate_output_snapshot();
        let _ = tx.send(snap);
    });
}

#[allow(clippy::too_many_arguments)]
fn start_progressive_on_current_output(
    meta: &ActiveStreamMeta,
    generation: u64,
    start_position: Option<Duration>,
    http: &Client,
    output: &mut EngineOutput,
    event_tx: &mpsc::Sender<AudioEvent>,
    is_playing: &Arc<AtomicBool>,
    active_writer: &Arc<Mutex<Option<StreamBufferWriter>>>,
    active_playback: &mut Option<tokio::task::JoinHandle<()>>,
    preload_token: &AtomicU64,
    preload_handle: &mut Option<PreloadHandle>,
    next_slot: &Mutex<Option<PreparedTrack>>,
    stream_token: &Arc<AtomicU64>,
    base_position_ms: &Arc<AtomicU64>,
    active_remaining_ms: &Arc<AtomicU64>,
    ready_for_preload_sent_for_gen: &mut Option<u64>,
    gapless: &GaplessHandles,
    stream_error_tx: &mpsc::UnboundedSender<OutputStreamFailure>,
) -> bool {
    cancel_active_preload(preload_token, preload_handle, next_slot);
    let my_token = stream_token.fetch_add(1, Ordering::SeqCst) + 1;
    *ready_for_preload_sent_for_gen = None;

    let start_pos = start_position.unwrap_or(Duration::ZERO);
    base_position_ms.store(start_pos.as_millis() as u64, Ordering::SeqCst);
    active_remaining_ms.store(
        compute_remaining_ms(meta.duration_secs, start_pos),
        Ordering::Release,
    );

    if let Some(w) = active_writer.lock().unwrap().take() {
        w.abort();
    }
    if let Some(task) = active_playback.take() {
        task.abort();
    }
    is_playing.store(false, Ordering::SeqCst);

    if !output.reset_sink_for_playback(stream_error_tx) {
        output.desired_playing = false;
        return false;
    }

    output.desired_playing = true;
    output.pending_resume_position = None;
    let playback_control = output
        .active_output
        .as_ref()
        .and_then(|s| s.playback_control());
    *active_playback = Some(spawn_progressive_playback(
        meta.track_id,
        generation,
        meta.url.clone(),
        start_position,
        meta.quality,
        meta.duration_secs,
        http.clone(),
        output.sink.clone(),
        playback_control,
        event_tx.clone(),
        is_playing.clone(),
        active_writer.clone(),
        stream_token.clone(),
        my_token,
        base_position_ms.clone(),
        gapless.clone(),
    ));
    true
}

#[allow(clippy::too_many_arguments)]
async fn handle_output_disconnect(
    reason: &str,
    output: &mut EngineOutput,
    current_stream: &Option<ActiveStreamMeta>,
    current_generation: u64,
    is_playing: &Arc<AtomicBool>,
    active_writer: &Arc<Mutex<Option<StreamBufferWriter>>>,
    active_playback: &mut Option<tokio::task::JoinHandle<()>>,
    preload_token: &AtomicU64,
    preload_handle: &mut Option<PreloadHandle>,
    next_slot: &Mutex<Option<PreparedTrack>>,
    stream_token: &Arc<AtomicU64>,
    base_position_ms: &Arc<AtomicU64>,
    ready_for_preload_sent_for_gen: &mut Option<u64>,
    clock: &GaplessClock,
    stream_error_tx: &mpsc::UnboundedSender<OutputStreamFailure>,
    event_tx: &mpsc::Sender<AudioEvent>,
) {
    warn!("Audio output disconnected ({reason}); pausing and switching to fallback");
    let was_playing = is_playing.load(Ordering::SeqCst) || output.desired_playing;
    let resume_pos = output.pending_resume_position.unwrap_or_else(|| {
        current_playback_position(
            base_position_ms,
            clock,
            current_generation,
            current_stream.as_ref(),
            output.buffered_duration(),
        )
    });

    cancel_active_preload(preload_token, preload_handle, next_slot);
    let _ = stream_token.fetch_add(1, Ordering::SeqCst);
    *ready_for_preload_sent_for_gen = None;
    if let Some(w) = active_writer.lock().unwrap().take() {
        w.abort();
    }
    if let Some(task) = active_playback.take() {
        task.abort();
    }

    output.drop_stream();
    is_playing.store(false, Ordering::SeqCst);
    output.desired_playing = false;

    if current_stream.is_some() {
        output.pending_resume_position = Some(resume_pos);
        base_position_ms.store(resume_pos.as_millis() as u64, Ordering::SeqCst);
    } else {
        output.pending_resume_position = None;
    }

    output.open_stream(stream_error_tx);

    if was_playing {
        let _ = event_tx
            .send(AudioEvent::StateChanged(PlaybackStatus::Paused))
            .await;
        let _ = event_tx
            .send(AudioEvent::Position {
                generation: current_generation,
                position: resume_pos,
            })
            .await;
    }
    let _ = event_tx
        .send(AudioEvent::OutputDeviceDisconnected {
            paused: was_playing,
        })
        .await;
}

#[allow(clippy::too_many_arguments)]
async fn switch_output_stream(
    output: &mut EngineOutput,
    current_stream: &Option<ActiveStreamMeta>,
    current_generation: u64,
    http: &Client,
    is_playing: &Arc<AtomicBool>,
    active_writer: &Arc<Mutex<Option<StreamBufferWriter>>>,
    active_playback: &mut Option<tokio::task::JoinHandle<()>>,
    preload_token: &AtomicU64,
    preload_handle: &mut Option<PreloadHandle>,
    next_slot: &Mutex<Option<PreparedTrack>>,
    stream_token: &Arc<AtomicU64>,
    base_position_ms: &Arc<AtomicU64>,
    active_remaining_ms: &Arc<AtomicU64>,
    ready_for_preload_sent_for_gen: &mut Option<u64>,
    clock: &GaplessClock,
    gapless: &GaplessHandles,
    stream_error_tx: &mpsc::UnboundedSender<OutputStreamFailure>,
    event_tx: &mpsc::Sender<AudioEvent>,
) {
    let was_playing = is_playing.load(Ordering::SeqCst) || output.desired_playing;
    let resume_pos = output.pending_resume_position.unwrap_or_else(|| {
        current_playback_position(
            base_position_ms,
            clock,
            current_generation,
            current_stream.as_ref(),
            output.buffered_duration(),
        )
    });

    if let Some(meta) = current_stream.as_ref() {
        if was_playing {
            let _ = event_tx
                .send(AudioEvent::StateChanged(PlaybackStatus::Buffering))
                .await;
            output.drop_stream();
            output.open_stream(stream_error_tx);
            if !start_progressive_on_current_output(
                meta,
                current_generation,
                Some(resume_pos),
                http,
                output,
                event_tx,
                is_playing,
                active_writer,
                active_playback,
                preload_token,
                preload_handle,
                next_slot,
                stream_token,
                base_position_ms,
                active_remaining_ms,
                ready_for_preload_sent_for_gen,
                gapless,
                stream_error_tx,
            ) {
                output.pending_resume_position = Some(resume_pos);
                let _ = event_tx
                    .send(AudioEvent::StateChanged(PlaybackStatus::Paused))
                    .await;
                let _ = event_tx
                    .send(AudioEvent::OutputDeviceDisconnected { paused: true })
                    .await;
            }
            return;
        }

        // Paused: migrate stream silently while keeping resume position intact.
        cancel_active_preload(preload_token, preload_handle, next_slot);
        let _ = stream_token.fetch_add(1, Ordering::SeqCst);
        *ready_for_preload_sent_for_gen = None;
        if let Some(w) = active_writer.lock().unwrap().take() {
            w.abort();
        }
        if let Some(task) = active_playback.take() {
            task.abort();
        }
        is_playing.store(false, Ordering::SeqCst);
        output.desired_playing = false;
        output.pending_resume_position = Some(resume_pos);
        base_position_ms.store(resume_pos.as_millis() as u64, Ordering::SeqCst);
        output.drop_stream();
        output.open_stream(stream_error_tx);
        return;
    }

    output.drop_stream();
    output.open_stream(stream_error_tx);
}

/// Dedicated audio thread runtime loop.
fn run_audio_thread(
    mut command_rx: mpsc::Receiver<AudioCommand>,
    event_tx: mpsc::Sender<AudioEvent>,
    initial_selection: OutputDeviceSelection,
) {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = event_tx.blocking_send(AudioEvent::Error(format!(
                "Failed to initialize audio runtime: {e}"
            )));
            return;
        }
    };

    rt.block_on(async move {
        let (stream_error_tx, mut stream_error_rx) =
            mpsc::unbounded_channel::<OutputStreamFailure>();
        let (snapshot_tx, mut snapshot_rx) = mpsc::unbounded_channel::<OutputSnapshot>();

        let mut output = EngineOutput::new(initial_selection, &stream_error_tx);
        let mut monitor_inflight = false;
        spawn_output_snapshot_refresh(&mut monitor_inflight, &snapshot_tx);

        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .pool_max_idle_per_host(4)
            .build()
            .unwrap_or_default();

        let (retire_tx, mut retire_rx) = mpsc::unbounded_channel::<SymphoniaSource>();
        tokio::spawn(async move {
            while let Some(retired) = retire_rx.recv().await {
                drop(retired);
            }
        });

        let (gapless_event_tx, mut gapless_event_rx) =
            mpsc::unbounded_channel::<GaplessInternalEvent>();
        let next_slot: Arc<Mutex<Option<PreparedTrack>>> = Arc::new(Mutex::new(None));
        let clock = Arc::new(GaplessClock::new());
        let gapless = GaplessHandles {
            next_slot: next_slot.clone(),
            clock: clock.clone(),
            retire_tx,
            gapless_event_tx,
        };

        let mut progress_interval = tokio::time::interval(Duration::from_millis(250));
        progress_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut monitor_interval = tokio::time::interval(Duration::from_secs(2));
        monitor_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let is_playing = Arc::new(AtomicBool::new(false));
        let stream_token = Arc::new(AtomicU64::new(0));
        let preload_token = Arc::new(AtomicU64::new(0));
        let base_position_ms = Arc::new(AtomicU64::new(0));
        let active_remaining_ms = Arc::new(AtomicU64::new(u64::MAX));
        let mut current_generation: u64 = 0;
        let mut ready_for_preload_sent_for_gen: Option<u64> = None;

        let mut active_playback: Option<tokio::task::JoinHandle<()>> = None;
        let active_writer: Arc<Mutex<Option<StreamBufferWriter>>> = Arc::new(Mutex::new(None));
        let mut current_stream: Option<ActiveStreamMeta> = None;
        let mut preload_handle: Option<PreloadHandle> = None;
        let mut pending_commands: std::collections::VecDeque<AudioCommand> =
            std::collections::VecDeque::new();

        loop {
            let cmd = if let Some(queued) = pending_commands.pop_front() {
                queued
            } else {
                tokio::select! {
                    cmd_opt = command_rx.recv() => {
                        match cmd_opt {
                            Some(c) => c,
                            None => {
                                info!("Audio command channel closed; stopping audio thread");
                                break;
                            }
                        }
                    }

                    Some(failure) = stream_error_rx.recv() => {
                        if failure.stream_id == output.active_stream_id {
                            handle_output_disconnect(
                                &failure.reason,
                                &mut output,
                                &current_stream,
                                current_generation,
                                &is_playing,
                                &active_writer,
                                &mut active_playback,
                                &preload_token,
                                &mut preload_handle,
                                &next_slot,
                                &stream_token,
                                &base_position_ms,
                                &mut ready_for_preload_sent_for_gen,
                                &clock,
                                &stream_error_tx,
                                &event_tx,
                            )
                            .await;
                            spawn_output_snapshot_refresh(&mut monitor_inflight, &snapshot_tx);
                        }
                        continue;
                    }

                    Some(snapshot) = snapshot_rx.recv() => {
                        monitor_inflight = false;
                        let action = output::evaluate_monitor_action(
                            &output.preferred,
                            output.active_output.as_ref().map(|o| &o.info),
                            &snapshot,
                        );
                        match action {
                            MonitorAction::ActiveDisconnected => {
                                handle_output_disconnect(
                                    "Active output device removed",
                                    &mut output,
                                    &current_stream,
                                    current_generation,
                                    &is_playing,
                                    &active_writer,
                                    &mut active_playback,
                                    &preload_token,
                                    &mut preload_handle,
                                    &next_slot,
                                    &stream_token,
                                    &base_position_ms,
                                    &mut ready_for_preload_sent_for_gen,
                                    &clock,
                                    &stream_error_tx,
                                    &event_tx,
                                )
                                .await;
                            }
                            MonitorAction::DefaultChanged => {
                                info!("OS default audio output changed; migrating stream");
                                switch_output_stream(
                                    &mut output,
                                    &current_stream,
                                    current_generation,
                                    &http,
                                    &is_playing,
                                    &active_writer,
                                    &mut active_playback,
                                    &preload_token,
                                    &mut preload_handle,
                                    &next_slot,
                                    &stream_token,
                                    &base_position_ms,
                                    &active_remaining_ms,
                                    &mut ready_for_preload_sent_for_gen,
                                    &clock,
                                    &gapless,
                                    &stream_error_tx,
                                    &event_tx,
                                )
                                .await;
                            }
                            MonitorAction::PreferredReconnected => {
                                info!("Preferred audio output reconnected; switching back");
                                switch_output_stream(
                                    &mut output,
                                    &current_stream,
                                    current_generation,
                                    &http,
                                    &is_playing,
                                    &active_writer,
                                    &mut active_playback,
                                    &preload_token,
                                    &mut preload_handle,
                                    &next_slot,
                                    &stream_token,
                                    &base_position_ms,
                                    &active_remaining_ms,
                                    &mut ready_for_preload_sent_for_gen,
                                    &clock,
                                    &gapless,
                                    &stream_error_tx,
                                    &event_tx,
                                )
                                .await;
                            }
                            MonitorAction::FallbackAvailable => {
                                output.open_stream(&stream_error_tx);
                            }
                            MonitorAction::None => {}
                        }
                        output.emit_devices_if_changed(&snapshot, &event_tx).await;
                        continue;
                    }

                    _ = monitor_interval.tick() => {
                        spawn_output_snapshot_refresh(&mut monitor_inflight, &snapshot_tx);
                        continue;
                    }

                    Some(internal_evt) = gapless_event_rx.recv() => {
                        match internal_evt {
                            GaplessInternalEvent::Transitioned {
                                from_generation,
                                to_generation,
                                track_id,
                            } => {
                                output.desired_playing = true;
                                handle_gapless_transition(
                                    from_generation,
                                    to_generation,
                                    track_id,
                                    &active_writer,
                                    &mut active_playback,
                                    &mut preload_handle,
                                    &mut current_stream,
                                    &active_remaining_ms,
                                    &mut current_generation,
                                    &base_position_ms,
                                    &mut ready_for_preload_sent_for_gen,
                                    &is_playing,
                                    &event_tx,
                                    true,
                                )
                                .await;
                            }
                        }
                        continue;
                    }

                    _ = progress_interval.tick() => {
                        // Drain any gapless transition emitted right before this tick
                        let mut transitioned_now = false;
                        while let Ok(GaplessInternalEvent::Transitioned {
                            from_generation,
                            to_generation,
                            track_id,
                        }) = gapless_event_rx.try_recv()
                        {
                            transitioned_now = true;
                            output.desired_playing = true;
                            handle_gapless_transition(
                                from_generation,
                                to_generation,
                                track_id,
                                &active_writer,
                                &mut active_playback,
                                &mut preload_handle,
                                &mut current_stream,
                                &active_remaining_ms,
                                &mut current_generation,
                                &base_position_ms,
                                &mut ready_for_preload_sent_for_gen,
                                &is_playing,
                                &event_tx,
                                false,
                            )
                            .await;
                        }

                        if is_playing.load(Ordering::SeqCst) {
                            let underruns = output.take_underrun_count();
                            if underruns > 0 {
                                warn!("Audio output ring buffer experienced {underruns} underrun(s)");
                            }

                            let sink_empty = {
                                let guard = output.sink.lock().unwrap();
                                guard.as_ref().is_none_or(|s| s.empty())
                            };
                            if sink_empty {
                                // Stop pumping DynamicMixer silence into the ring buffer so the
                                // remaining decoded tail drains cleanly to 0 before TrackEnded.
                                if let Some(ref stream) = output.active_output {
                                    stream.set_playback_active(false);
                                }
                            }
                            let is_empty = sink_empty && output.buffered_samples() == 0;

                            if !transitioned_now {
                                if let Some(stall_reason) = output.check_watchdog(true, is_empty) {
                                    handle_output_disconnect(
                                        &stall_reason,
                                        &mut output,
                                        &current_stream,
                                        current_generation,
                                        &is_playing,
                                        &active_writer,
                                        &mut active_playback,
                                        &preload_token,
                                        &mut preload_handle,
                                        &next_slot,
                                        &stream_token,
                                        &base_position_ms,
                                        &mut ready_for_preload_sent_for_gen,
                                        &clock,
                                        &stream_error_tx,
                                        &event_tx,
                                    )
                                    .await;
                                    spawn_output_snapshot_refresh(
                                        &mut monitor_inflight,
                                        &snapshot_tx,
                                    );
                                    continue;
                                }
                            }

                            let total_pos = current_playback_position(
                                &base_position_ms,
                                &clock,
                                current_generation,
                                current_stream.as_ref(),
                                output.buffered_duration(),
                            );
                            if let Some(ref meta) = current_stream {
                                let rem_ms = compute_remaining_ms(meta.duration_secs, total_pos);
                                active_remaining_ms.store(rem_ms, Ordering::Release);

                                let window_ms = meta.quality.read_ahead_secs() * 1000;
                                let writer_done = meta.duration_secs.is_none()
                                    && active_writer
                                        .lock()
                                        .unwrap()
                                        .as_ref()
                                        .is_some_and(|w| w.is_finished());

                                if ready_for_preload_sent_for_gen != Some(current_generation)
                                    && (rem_ms <= window_ms || writer_done)
                                {
                                    ready_for_preload_sent_for_gen = Some(current_generation);
                                    let _ = event_tx
                                        .send(AudioEvent::ReadyForPreload {
                                            for_generation: current_generation,
                                        })
                                        .await;
                                }
                            }

                            let _ = event_tx
                                .send(AudioEvent::Position {
                                    generation: current_generation,
                                    position: total_pos,
                                })
                                .await;

                            if is_empty && !transitioned_now {
                                output.set_playing_state(false);
                                is_playing.store(false, Ordering::SeqCst);
                                output.desired_playing = false;
                                output.pending_resume_position = None;
                                current_stream = None;
                                base_position_ms.store(0, Ordering::SeqCst);
                                active_remaining_ms.store(0, Ordering::Release);
                                let _ = event_tx
                                    .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                                    .await;
                                let _ = event_tx
                                    .send(AudioEvent::TrackEnded {
                                        generation: current_generation,
                                    })
                                    .await;
                            }
                        } else {
                            output.stalled_ticks = 0;
                        }
                        continue;
                    }
                }
            };

            match cmd {
                AudioCommand::Play {
                    track_id,
                    generation,
                    url,
                    start_position,
                    quality,
                    duration_secs,
                } => {
                    info!(
                        "Progressive streaming audio: {} (gen: {}, quality: {:?})",
                        url, generation, quality
                    );
                    current_generation = generation;
                    let meta = ActiveStreamMeta {
                        track_id,
                        url,
                        quality,
                        duration_secs,
                    };
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Buffering))
                        .await;
                    current_stream = Some(meta.clone());
                    if !start_progressive_on_current_output(
                        &meta,
                        generation,
                        start_position,
                        &http,
                        &mut output,
                        &event_tx,
                        &is_playing,
                        &active_writer,
                        &mut active_playback,
                        &preload_token,
                        &mut preload_handle,
                        &next_slot,
                        &stream_token,
                        &base_position_ms,
                        &active_remaining_ms,
                        &mut ready_for_preload_sent_for_gen,
                        &gapless,
                        &stream_error_tx,
                    ) {
                        current_stream = None;
                        let _ = event_tx
                            .send(AudioEvent::Error("No audio output device available".into()))
                            .await;
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                            .await;
                    }
                }

                AudioCommand::PreloadNext {
                    track_id,
                    generation,
                    url,
                    quality,
                    duration_secs,
                } => {
                    while let Ok(GaplessInternalEvent::Transitioned {
                        from_generation,
                        to_generation,
                        track_id: t_id,
                    }) = gapless_event_rx.try_recv()
                    {
                        handle_gapless_transition(
                            from_generation,
                            to_generation,
                            t_id,
                            &active_writer,
                            &mut active_playback,
                            &mut preload_handle,
                            &mut current_stream,
                            &active_remaining_ms,
                            &mut current_generation,
                            &base_position_ms,
                            &mut ready_for_preload_sent_for_gen,
                            &is_playing,
                            &event_tx,
                            true,
                        )
                        .await;
                    }
                    cancel_active_preload(&preload_token, &mut preload_handle, &next_slot);
                    let my_preload_token = preload_token.load(Ordering::SeqCst);
                    let active_window_secs = current_stream
                        .as_ref()
                        .map(|m| m.quality.read_ahead_secs())
                        .unwrap_or(AudioBufferQuality::READ_AHEAD_SECS);
                    let writer_slot = Arc::new(Mutex::new(None));
                    let is_promoted = Arc::new(AtomicBool::new(false));
                    let promote_notify = Arc::new(tokio::sync::Notify::new());

                    let task = spawn_preload_playback(
                        track_id,
                        generation,
                        url.clone(),
                        quality,
                        duration_secs,
                        http.clone(),
                        event_tx.clone(),
                        writer_slot.clone(),
                        preload_token.clone(),
                        my_preload_token,
                        active_remaining_ms.clone(),
                        active_window_secs,
                        is_promoted.clone(),
                        promote_notify.clone(),
                        next_slot.clone(),
                    );

                    preload_handle = Some(PreloadHandle {
                        track_id,
                        generation,
                        url,
                        quality,
                        duration_secs,
                        task,
                        writer_slot,
                        is_promoted,
                        promote_notify,
                        is_repeat_from_memory: false,
                    });
                }

                AudioCommand::PreloadRepeatCurrent {
                    track_id,
                    generation,
                    quality,
                    duration_secs,
                } => {
                    while let Ok(GaplessInternalEvent::Transitioned {
                        from_generation,
                        to_generation,
                        track_id: t_id,
                    }) = gapless_event_rx.try_recv()
                    {
                        handle_gapless_transition(
                            from_generation,
                            to_generation,
                            t_id,
                            &active_writer,
                            &mut active_playback,
                            &mut preload_handle,
                            &mut current_stream,
                            &active_remaining_ms,
                            &mut current_generation,
                            &base_position_ms,
                            &mut ready_for_preload_sent_for_gen,
                            &is_playing,
                            &event_tx,
                            true,
                        )
                        .await;
                    }
                    cancel_active_preload(&preload_token, &mut preload_handle, &next_slot);
                    let my_preload_token = preload_token.load(Ordering::SeqCst);

                    let cloned_reader = active_writer
                        .lock()
                        .unwrap()
                        .as_ref()
                        .and_then(|w| w.try_clone_reader_from_start());

                    let writer_slot = Arc::new(Mutex::new(None));
                    let is_promoted = Arc::new(AtomicBool::new(false));
                    let promote_notify = Arc::new(tokio::sync::Notify::new());

                    if let Some(reader) = cloned_reader {
                        let fallback_url = current_stream
                            .as_ref()
                            .map(|m| m.url.clone())
                            .unwrap_or_default();
                        let task = spawn_repeat_preload_from_memory(
                            track_id,
                            generation,
                            reader,
                            event_tx.clone(),
                            preload_token.clone(),
                            my_preload_token,
                            next_slot.clone(),
                        );
                        preload_handle = Some(PreloadHandle {
                            track_id,
                            generation,
                            url: fallback_url,
                            quality,
                            duration_secs,
                            task,
                            writer_slot,
                            is_promoted,
                            promote_notify,
                            is_repeat_from_memory: true,
                        });
                    } else if let Some(ref meta) = current_stream {
                        let url = meta.url.clone();
                        let active_window_secs = meta.quality.read_ahead_secs();
                        let task = spawn_preload_playback(
                            track_id,
                            generation,
                            url.clone(),
                            quality,
                            duration_secs,
                            http.clone(),
                            event_tx.clone(),
                            writer_slot.clone(),
                            preload_token.clone(),
                            my_preload_token,
                            active_remaining_ms.clone(),
                            active_window_secs,
                            is_promoted.clone(),
                            promote_notify.clone(),
                            next_slot.clone(),
                        );
                        preload_handle = Some(PreloadHandle {
                            track_id,
                            generation,
                            url,
                            quality,
                            duration_secs,
                            task,
                            writer_slot,
                            is_promoted,
                            promote_notify,
                            is_repeat_from_memory: false,
                        });
                    } else {
                        let _ = event_tx
                            .send(AudioEvent::PreloadFailed {
                                track_id,
                                generation,
                                reason: "No active stream URL for repeat preload".into(),
                            })
                            .await;
                    }
                }

                AudioCommand::CancelPreload => {
                    while let Ok(GaplessInternalEvent::Transitioned {
                        from_generation,
                        to_generation,
                        track_id: t_id,
                    }) = gapless_event_rx.try_recv()
                    {
                        handle_gapless_transition(
                            from_generation,
                            to_generation,
                            t_id,
                            &active_writer,
                            &mut active_playback,
                            &mut preload_handle,
                            &mut current_stream,
                            &active_remaining_ms,
                            &mut current_generation,
                            &base_position_ms,
                            &mut ready_for_preload_sent_for_gen,
                            &is_playing,
                            &event_tx,
                            true,
                        )
                        .await;
                    }
                    cancel_active_preload(&preload_token, &mut preload_handle, &next_slot);
                }

                AudioCommand::PromotePreloaded {
                    track_id,
                    expected_generation,
                    fallback_url,
                    quality,
                    duration_secs,
                } => {
                    while let Ok(GaplessInternalEvent::Transitioned {
                        from_generation,
                        to_generation,
                        track_id: t_id,
                    }) = gapless_event_rx.try_recv()
                    {
                        handle_gapless_transition(
                            from_generation,
                            to_generation,
                            t_id,
                            &active_writer,
                            &mut active_playback,
                            &mut preload_handle,
                            &mut current_stream,
                            &active_remaining_ms,
                            &mut current_generation,
                            &base_position_ms,
                            &mut ready_for_preload_sent_for_gen,
                            &is_playing,
                            &event_tx,
                            true,
                        )
                        .await;
                    }
                    if current_generation == expected_generation {
                        // Gapless transition already promoted this track moments ago.
                        continue;
                    }

                    let prepared_opt = {
                        let mut slot = next_slot.lock().unwrap();
                        if slot
                            .as_ref()
                            .is_some_and(|p| p.generation == expected_generation)
                        {
                            slot.take()
                        } else {
                            None
                        }
                    };

                    if let Some(prepared) = prepared_opt {
                        let _ = stream_token.fetch_add(1, Ordering::SeqCst);
                        if let Some(w) = active_writer.lock().unwrap().take() {
                            w.abort();
                        }
                        if let Some(task) = active_playback.take() {
                            task.abort();
                        }

                        if let Some(p) = preload_handle.take() {
                            if p.generation == expected_generation {
                                let promoted_writer = p.writer_slot.lock().unwrap().take();
                                if let Some(pw) = promoted_writer {
                                    *active_writer.lock().unwrap() = Some(pw);
                                    p.is_promoted.store(true, Ordering::Release);
                                    p.promote_notify.notify_one();
                                    active_playback = Some(p.task);
                                } else {
                                    p.task.abort();
                                }
                                current_stream = Some(ActiveStreamMeta {
                                    track_id: p.track_id,
                                    url: p.url,
                                    quality: p.quality,
                                    duration_secs: p.duration_secs,
                                });
                            } else {
                                if let Some(w) = p.writer_slot.lock().unwrap().take() {
                                    w.abort();
                                }
                                p.task.abort();
                                current_stream = Some(ActiveStreamMeta {
                                    track_id,
                                    url: fallback_url.clone(),
                                    quality,
                                    duration_secs,
                                });
                            }
                        } else {
                            current_stream = Some(ActiveStreamMeta {
                                track_id,
                                url: fallback_url.clone(),
                                quality,
                                duration_secs,
                            });
                        }

                        current_generation = expected_generation;
                        base_position_ms.store(0, Ordering::SeqCst);
                        ready_for_preload_sent_for_gen = None;
                        active_remaining_ms.store(
                            compute_remaining_ms(duration_secs, Duration::ZERO),
                            Ordering::Release,
                        );

                        if output.reset_sink_for_playback(&stream_error_tx) {
                            let gapless_src = GaplessSource::new(
                                prepared,
                                gapless.next_slot.clone(),
                                gapless.clock.clone(),
                                gapless.retire_tx.clone(),
                                gapless.gapless_event_tx.clone(),
                            );
                            if let Some(ref s) = *output.sink.lock().unwrap() {
                                s.append(gapless_src);
                                s.play();
                            }
                            output.set_playing_state(true);
                            output.desired_playing = true;
                            output.pending_resume_position = None;
                            is_playing.store(true, Ordering::SeqCst);
                            let _ = event_tx
                                .send(AudioEvent::StateChanged(PlaybackStatus::Playing))
                                .await;
                            let _ = event_tx
                                .send(AudioEvent::Position {
                                    generation: expected_generation,
                                    position: Duration::ZERO,
                                })
                                .await;
                        } else {
                            output.desired_playing = false;
                            is_playing.store(false, Ordering::SeqCst);
                            current_stream = None;
                            let _ = event_tx
                                .send(AudioEvent::Error("No audio output device available".into()))
                                .await;
                            let _ = event_tx
                                .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                                .await;
                        }
                    } else {
                        // Fallback to standard progressive playback if preload wasn't ready
                        pending_commands.push_front(AudioCommand::Play {
                            track_id,
                            generation: expected_generation,
                            url: fallback_url,
                            start_position: None,
                            quality,
                            duration_secs,
                        });
                    }
                }

                AudioCommand::Pause => {
                    output.set_playing_state(false);
                    if let Some(ref s) = *output.sink.lock().unwrap() {
                        s.pause();
                    }
                    output.desired_playing = false;
                    output.stalled_ticks = 0;
                    is_playing.store(false, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Paused))
                        .await;
                }

                AudioCommand::Resume => {
                    if output.active_output.is_none() {
                        output.open_stream(&stream_error_tx);
                    }
                    if output.active_output.is_none() {
                        output.desired_playing = false;
                        is_playing.store(false, Ordering::SeqCst);
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Paused))
                            .await;
                        continue;
                    }

                    if let Some(resume_pos) = output.pending_resume_position.take() {
                        if let Some(meta) = current_stream.clone() {
                            let _ = event_tx
                                .send(AudioEvent::StateChanged(PlaybackStatus::Buffering))
                                .await;
                            if !start_progressive_on_current_output(
                                &meta,
                                current_generation,
                                Some(resume_pos),
                                &http,
                                &mut output,
                                &event_tx,
                                &is_playing,
                                &active_writer,
                                &mut active_playback,
                                &preload_token,
                                &mut preload_handle,
                                &next_slot,
                                &stream_token,
                                &base_position_ms,
                                &active_remaining_ms,
                                &mut ready_for_preload_sent_for_gen,
                                &gapless,
                                &stream_error_tx,
                            ) {
                                output.pending_resume_position = Some(resume_pos);
                                let _ = event_tx
                                    .send(AudioEvent::StateChanged(PlaybackStatus::Paused))
                                    .await;
                            }
                            continue;
                        }
                    }

                    let has_sink_audio = {
                        let guard = output.sink.lock().unwrap();
                        if let Some(ref s) = *guard {
                            if !s.empty() {
                                s.play();
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    };
                    if has_sink_audio {
                        output.set_playing_state(true);
                        output.desired_playing = true;
                        output.stalled_ticks = 0;
                        if let Some(ref stream) = output.active_output {
                            output.last_callback_ticks = stream.callback_ticks();
                        }
                        is_playing.store(true, Ordering::SeqCst);
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Playing))
                            .await;
                    } else if let Some(meta) = current_stream.clone() {
                        let pos = current_playback_position(
                            &base_position_ms,
                            &clock,
                            current_generation,
                            Some(&meta),
                            output.buffered_duration(),
                        );
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Buffering))
                            .await;
                        let _ = start_progressive_on_current_output(
                            &meta,
                            current_generation,
                            Some(pos),
                            &http,
                            &mut output,
                            &event_tx,
                            &is_playing,
                            &active_writer,
                            &mut active_playback,
                            &preload_token,
                            &mut preload_handle,
                            &next_slot,
                            &stream_token,
                            &base_position_ms,
                            &active_remaining_ms,
                            &mut ready_for_preload_sent_for_gen,
                            &gapless,
                            &stream_error_tx,
                        );
                    } else {
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                            .await;
                    }
                }

                AudioCommand::Stop => {
                    cancel_active_preload(&preload_token, &mut preload_handle, &next_slot);
                    let _ = stream_token.fetch_add(1, Ordering::SeqCst);
                    base_position_ms.store(0, Ordering::SeqCst);
                    active_remaining_ms.store(u64::MAX, Ordering::Release);
                    ready_for_preload_sent_for_gen = None;
                    current_stream = None;
                    output.pending_resume_position = None;
                    output.desired_playing = false;
                    output.stalled_ticks = 0;
                    if let Some(w) = active_writer.lock().unwrap().take() {
                        w.abort();
                    }
                    if let Some(task) = active_playback.take() {
                        task.abort();
                    }
                    if let Some(ref s) = *output.sink.lock().unwrap() {
                        s.stop();
                    }
                    output.flush_output();
                    is_playing.store(false, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::Position {
                            generation: current_generation,
                            position: Duration::ZERO,
                        })
                        .await;
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                        .await;
                }

                AudioCommand::Seek(pos) => {
                    let mut target_pos = pos;
                    while let Ok(next_cmd) = command_rx.try_recv() {
                        match next_cmd {
                            AudioCommand::Seek(new_pos) => target_pos = new_pos,
                            other => pending_commands.push_back(other),
                        }
                    }

                    if let Some(meta) = current_stream.clone() {
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Buffering))
                            .await;
                        if !start_progressive_on_current_output(
                            &meta,
                            current_generation,
                            Some(target_pos),
                            &http,
                            &mut output,
                            &event_tx,
                            &is_playing,
                            &active_writer,
                            &mut active_playback,
                            &preload_token,
                            &mut preload_handle,
                            &next_slot,
                            &stream_token,
                            &base_position_ms,
                            &active_remaining_ms,
                            &mut ready_for_preload_sent_for_gen,
                            &gapless,
                            &stream_error_tx,
                        ) {
                            output.pending_resume_position = Some(target_pos);
                            let _ = event_tx
                                .send(AudioEvent::StateChanged(PlaybackStatus::Paused))
                                .await;
                        }
                    }
                }

                AudioCommand::SetVolume(vol) => {
                    output.set_volume(vol);
                }

                AudioCommand::SetOutputDevice(selection) => {
                    if output.preferred != selection || output.active_output.is_none() {
                        output.preferred = selection;
                        switch_output_stream(
                            &mut output,
                            &current_stream,
                            current_generation,
                            &http,
                            &is_playing,
                            &active_writer,
                            &mut active_playback,
                            &preload_token,
                            &mut preload_handle,
                            &next_slot,
                            &stream_token,
                            &base_position_ms,
                            &active_remaining_ms,
                            &mut ready_for_preload_sent_for_gen,
                            &clock,
                            &gapless,
                            &stream_error_tx,
                            &event_tx,
                        )
                        .await;
                        spawn_output_snapshot_refresh(&mut monitor_inflight, &snapshot_tx);
                    }
                }

                AudioCommand::RefreshOutputDevices => {
                    spawn_output_snapshot_refresh(&mut monitor_inflight, &snapshot_tx);
                }
            }
        }
    });
}

struct PreloadHandle {
    track_id: u64,
    generation: u64,
    url: String,
    quality: AudioBufferQuality,
    duration_secs: Option<u64>,
    task: tokio::task::JoinHandle<()>,
    writer_slot: Arc<Mutex<Option<StreamBufferWriter>>>,
    is_promoted: Arc<AtomicBool>,
    promote_notify: Arc<tokio::sync::Notify>,
    is_repeat_from_memory: bool,
}

fn compute_remaining_ms(duration_secs: Option<u64>, position: Duration) -> u64 {
    match duration_secs {
        Some(dur) if dur > 0 => {
            let total = Duration::from_secs(dur);
            total.saturating_sub(position).as_millis() as u64
        }
        _ => u64::MAX,
    }
}

fn cancel_active_preload(
    preload_token: &AtomicU64,
    preload_handle: &mut Option<PreloadHandle>,
    next_slot: &Mutex<Option<PreparedTrack>>,
) {
    preload_token.fetch_add(1, Ordering::SeqCst);
    *next_slot.lock().unwrap() = None;
    if let Some(p) = preload_handle.take() {
        if p.is_promoted.load(Ordering::Acquire) {
            // Track was already taken and promoted by GaplessSource on the real-time thread;
            // keep its stream alive for the pending GaplessInternalEvent::Transitioned.
            *preload_handle = Some(p);
            return;
        }
        if let Some(w) = p.writer_slot.lock().unwrap().take() {
            w.abort();
        }
        p.task.abort();
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_gapless_transition(
    from_generation: u64,
    to_generation: u64,
    track_id: u64,
    active_writer: &Arc<Mutex<Option<StreamBufferWriter>>>,
    active_playback: &mut Option<tokio::task::JoinHandle<()>>,
    preload_handle: &mut Option<PreloadHandle>,
    current_stream: &mut Option<ActiveStreamMeta>,
    active_remaining_ms: &Arc<AtomicU64>,
    current_generation: &mut u64,
    base_position_ms: &Arc<AtomicU64>,
    ready_for_preload_sent_for_gen: &mut Option<u64>,
    is_playing: &Arc<AtomicBool>,
    event_tx: &mpsc::Sender<AudioEvent>,
    emit_zero_position: bool,
) {
    let mut is_repeat_memory = false;
    let mut matched_preload = None;
    if let Some(p) = preload_handle.take() {
        if p.generation == to_generation {
            is_repeat_memory = p.is_repeat_from_memory;
            matched_preload = Some(p);
        } else {
            if let Some(w) = p.writer_slot.lock().unwrap().take() {
                w.abort();
            }
            p.task.abort();
        }
    }

    if is_repeat_memory {
        // Repeat-from-memory shares the underlying BufferInner with active_writer;
        // aborting active_writer here would kill the newly started repeated track.
        if let Some(task) = active_playback.take() {
            task.abort();
        }
    } else {
        if let Some(w) = active_writer.lock().unwrap().take() {
            w.abort();
        }
        if let Some(task) = active_playback.take() {
            task.abort();
        }
    }

    if let Some(p) = matched_preload {
        let promoted_writer = p.writer_slot.lock().unwrap().take();
        if let Some(pw) = promoted_writer {
            *active_writer.lock().unwrap() = Some(pw);
            p.is_promoted.store(true, Ordering::Release);
            p.promote_notify.notify_one();
            *active_playback = Some(p.task);
        } else {
            p.task.abort();
        }
        *current_stream = Some(ActiveStreamMeta {
            track_id: p.track_id,
            url: p.url,
            quality: p.quality,
            duration_secs: p.duration_secs,
        });
        active_remaining_ms.store(
            compute_remaining_ms(p.duration_secs, Duration::ZERO),
            Ordering::Release,
        );
    }

    *current_generation = to_generation;
    base_position_ms.store(0, Ordering::SeqCst);
    *ready_for_preload_sent_for_gen = None;
    is_playing.store(true, Ordering::SeqCst);

    let _ = event_tx
        .send(AudioEvent::GaplessTransition {
            from_generation,
            to_generation,
            track_id,
        })
        .await;
    if emit_zero_position {
        let _ = event_tx
            .send(AudioEvent::Position {
                generation: to_generation,
                position: Duration::ZERO,
            })
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generate_test_wav(seconds: u32, sample_rate: u32) -> Vec<u8> {
        let num_samples = (seconds * sample_rate) as usize;
        let num_channels = 1u16;
        let bits_per_sample = 16u16;
        let byte_rate = sample_rate * num_channels as u32 * (bits_per_sample as u32 / 8);
        let block_align = num_channels * (bits_per_sample / 8);
        let data_size = (num_samples * 2) as u32;

        let mut buf = Vec::with_capacity(44 + data_size as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data_size).to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&num_channels.to_le_bytes());
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&byte_rate.to_le_bytes());
        buf.extend_from_slice(&block_align.to_le_bytes());
        buf.extend_from_slice(&bits_per_sample.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_size.to_le_bytes());

        for i in 0..num_samples {
            let sample = ((i as f32 * 440.0 * 2.0 * std::f32::consts::PI / sample_rate as f32)
                .sin()
                * 10000.0) as i16;
            buf.extend_from_slice(&sample.to_le_bytes());
        }

        buf
    }

    #[test]
    fn test_symphonia_source_wav() {
        let wav_data = generate_test_wav(5, 44100);
        let cursor = std::io::Cursor::new(wav_data);
        let source = SymphoniaSource::new(cursor, Some("wav")).unwrap();

        assert_eq!(source.channels(), 1);
        assert_eq!(source.sample_rate(), 44100);

        let samples: Vec<f32> = source.collect();
        assert_eq!(samples.len(), 5 * 44100);
        assert!(samples.iter().any(|&s| s.abs() > 0.03));
    }

    #[test]
    fn test_progressive_streaming_symphonia() {
        let wav_data = generate_test_wav(5, 44100);
        let total_len = wav_data.len() as u64;
        let (writer, reader) = StreamReader::new(Some(total_len), 512 * 1024);

        writer.append(&wav_data[..10 * 1024]);

        let wav_clone = wav_data.clone();
        let writer_clone = writer.clone();
        let dl_handle = std::thread::spawn(move || {
            let mut offset = 10 * 1024;
            while offset < wav_clone.len() {
                std::thread::sleep(Duration::from_millis(2));
                let next = (offset + 16 * 1024).min(wav_clone.len());
                writer_clone.append(&wav_clone[offset..next]);
                offset = next;
            }
            writer_clone.finish();
        });

        let source = SymphoniaSource::new(reader, Some("wav")).unwrap();
        let samples: Vec<f32> = source.collect();
        dl_handle.join().unwrap();

        assert_eq!(samples.len(), 5 * 44100);
        assert!(samples.iter().any(|&s| s.abs() > 0.03));
    }

    #[test]
    fn test_symphonia_source_seek_and_base_position() {
        let wav_data = generate_test_wav(6, 44100);
        let cursor = std::io::Cursor::new(wav_data);
        let mut source = SymphoniaSource::new(cursor, Some("wav")).unwrap();

        let seek_target = Duration::from_secs(3);
        assert!(source.try_seek(seek_target).is_ok());

        let remaining_samples: Vec<f32> = source.collect();
        let remaining_secs = remaining_samples.len() as f64 / 44100.0;
        assert!(
            (2.8..=3.2).contains(&remaining_secs),
            "expected ~3.0s remaining after seeking to 3s of a 6s WAV, got {remaining_secs:.3}s"
        );
    }

    #[test]
    fn test_shared_read_ahead_budget_scaling() {
        // Without known content_length, scales linearly off quality defaults
        assert_eq!(
            AudioBufferQuality::Lossless.read_ahead_bytes_for_secs(None, None, 0),
            0
        );
        assert_eq!(
            AudioBufferQuality::Lossless.read_ahead_bytes_for_secs(None, None, 15),
            5_632 * 1024 / 2
        );
        assert_eq!(
            AudioBufferQuality::Lossless.read_ahead_bytes_for_secs(None, None, 30),
            5_632 * 1024
        );
        assert_eq!(
            AudioBufferQuality::HiRes.read_ahead_bytes_for_secs(None, None, 15),
            16 * 1024 * 1024 / 2
        );
        assert_eq!(
            AudioBufferQuality::Low.read_ahead_bytes_for_secs(None, None, 10),
            1_536 * 1024 / 3
        );
    }

    #[test]
    fn test_gapless_source_sample_accurate_transition_and_rate_change() {
        let wav_a = generate_test_wav(1, 44100);
        let wav_b = generate_test_wav(1, 48000);

        let src_a = SymphoniaSource::new(std::io::Cursor::new(wav_a), Some("wav")).unwrap();
        let src_b = SymphoniaSource::new(std::io::Cursor::new(wav_b), Some("wav")).unwrap();

        let next_slot = Arc::new(Mutex::new(Some(PreparedTrack::new(200, 2, src_b))));
        let clock = Arc::new(GaplessClock::new());
        let (retire_tx, mut retire_rx) = mpsc::unbounded_channel();
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel();

        let gapless = GaplessSource::new(
            PreparedTrack::new(100, 1, src_a),
            next_slot,
            clock.clone(),
            retire_tx,
            evt_tx,
        );

        // Pass through Rodio's UniformSourceIterator (what Sink uses internally) to verify
        // sample-rate change (44100 -> 48000) works cleanly with 0 dropped samples.
        let uniform = rodio::source::UniformSourceIterator::<_, f32>::new(gapless, 2, 48000);
        let collected: Vec<f32> = uniform.collect();

        // 1s @ 48kHz stereo (from 44.1kHz resampled) + 1s @ 48kHz stereo = ~192,000 samples
        assert!(
            collected.len() > 185_000,
            "unexpected sample count: {}",
            collected.len()
        );

        let evt = evt_rx
            .try_recv()
            .expect("expected gapless transition event");
        assert_eq!(
            evt,
            GaplessInternalEvent::Transitioned {
                from_generation: 1,
                to_generation: 2,
                track_id: 200,
            }
        );
        assert!(retire_rx.try_recv().is_ok());
        assert!(clock.position_for_generation(2).is_some());
    }

    #[test]
    fn test_gapless_source_cancel_preload_ends_cleanly() {
        let wav_a = generate_test_wav(1, 44100);
        let wav_b = generate_test_wav(1, 44100);

        let src_a = SymphoniaSource::new(std::io::Cursor::new(wav_a), Some("wav")).unwrap();
        let src_b = SymphoniaSource::new(std::io::Cursor::new(wav_b), Some("wav")).unwrap();

        let next_slot = Arc::new(Mutex::new(Some(PreparedTrack::new(200, 2, src_b))));
        let clock = Arc::new(GaplessClock::new());
        let (retire_tx, _retire_rx) = mpsc::unbounded_channel();
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel();

        let gapless = GaplessSource::new(
            PreparedTrack::new(100, 1, src_a),
            next_slot.clone(),
            clock,
            retire_tx,
            evt_tx,
        );

        // Cancel preload before track A finishes
        *next_slot.lock().unwrap() = None;

        let samples: Vec<f32> = gapless.collect();
        assert_eq!(samples.len(), 44100);
        assert!(evt_rx.try_recv().is_err());
    }

    #[test]
    fn test_promoted_preload_budget_ignores_subsequent_preload_token_changes() {
        let preload_token = AtomicU64::new(5);
        let is_promoted = Arc::new(AtomicBool::new(false));
        let promote_notify = Arc::new(tokio::sync::Notify::new());

        let budget = DownloadBudget::Preload {
            full_bytes: 5_632 * 1024,
            initial_threshold: 512 * 1024,
            next_quality: AudioBufferQuality::Lossless,
            total_len: Some(30_000_000),
            duration_secs: Some(180),
            active_remaining_ms: Arc::new(AtomicU64::new(20_000)),
            active_window_secs: 30,
            is_promoted: is_promoted.clone(),
            promote_notify,
        };

        // Before promotion, matching token is not cancelled, incremented token cancels it.
        assert!(!budget.is_cancelled(&preload_token, 5));
        preload_token.fetch_add(1, Ordering::SeqCst);
        assert!(budget.is_cancelled(&preload_token, 5));

        // Once promoted, subsequent preload_token increments (from preloading track N+1)
        // must never cancel the promoted active stream.
        is_promoted.store(true, Ordering::Release);
        assert!(!budget.is_cancelled(&preload_token, 5));
        preload_token.fetch_add(1, Ordering::SeqCst);
        assert!(!budget.is_cancelled(&preload_token, 5));
        assert_eq!(budget.current_cap_bytes(), 5_632 * 1024);
    }

    #[test]
    fn test_gapless_source_marks_promoted_on_transition() {
        let wav_a = generate_test_wav(1, 44100);
        let wav_b = generate_test_wav(1, 44100);

        let src_a = SymphoniaSource::new(std::io::Cursor::new(wav_a), Some("wav")).unwrap();
        let src_b = SymphoniaSource::new(std::io::Cursor::new(wav_b), Some("wav")).unwrap();

        let is_promoted = Arc::new(AtomicBool::new(false));
        let promote_notify = Arc::new(tokio::sync::Notify::new());

        let next_slot = Arc::new(Mutex::new(Some(PreparedTrack {
            track_id: 200,
            generation: 2,
            source: src_b,
            is_promoted: Some(is_promoted.clone()),
            promote_notify: Some(promote_notify),
        })));
        let clock = Arc::new(GaplessClock::new());
        let (retire_tx, _retire_rx) = mpsc::unbounded_channel();
        let (evt_tx, _evt_rx) = mpsc::unbounded_channel();

        let gapless = GaplessSource::new(
            PreparedTrack::new(100, 1, src_a),
            next_slot,
            clock,
            retire_tx,
            evt_tx,
        );

        assert!(!is_promoted.load(Ordering::Acquire));
        let samples: Vec<f32> = gapless.collect();
        assert_eq!(samples.len(), 2 * 44100);
        assert!(is_promoted.load(Ordering::Acquire));
    }

    #[test]
    fn test_download_drop_guard_unblocks_reader_even_with_cloned_writer() {
        use std::io::Read;

        let (writer_active_slot, mut reader) = StreamReader::new(Some(1024), 512 * 1024);
        writer_active_slot.append(&[0x11u8; 64]);

        // Simulate a task holding a writer clone exiting unexpectedly without finish()/abort(),
        // while another clone remains stored in active_writer.
        {
            let _guard = DownloadDropGuard {
                writer: writer_active_slot.clone(),
            };
        }

        let mut buf = [0u8; 128];
        let first_read = reader.read(&mut buf).expect("buffered header should read");
        assert_eq!(first_read, 64);

        // Next read past buffered bytes must return an error immediately instead of deadlocking.
        let err = reader
            .read(&mut buf)
            .expect_err("drop guard should fail stream instead of hanging");
        assert_eq!(err.kind(), std::io::ErrorKind::Other);
    }

    #[test]
    fn test_repeat_once_stream_reader_clone_from_start() {
        let wav_data = generate_test_wav(1, 44100);
        let total_len = wav_data.len() as u64;
        let (writer, reader_a) = StreamReader::new(Some(total_len), 512 * 1024);
        writer.append(&wav_data);
        writer.finish();

        assert!(writer.has_complete_file());
        let reader_b = writer
            .try_clone_reader_from_start()
            .expect("complete stream should clone cleanly");

        let src_a = SymphoniaSource::new(reader_a, Some("wav")).unwrap();
        let src_b = SymphoniaSource::new(reader_b, Some("wav")).unwrap();

        let samples_a: Vec<f32> = src_a.collect();
        let samples_b: Vec<f32> = src_b.collect();
        assert_eq!(samples_a.len(), 44100);
        assert_eq!(samples_a, samples_b);
    }
}
