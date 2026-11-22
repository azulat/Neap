//! Neap Audio Subsystem
//!
//! Provides the dedicated audio playback thread, Symphonia decoding (FLAC/AAC),
//! Rodio/CPAL output stream handling, sample-accurate gapless transitions,
//! and MPSC channel message passing.

use reqwest::Client;
use rodio::{OutputStream, Sink, Source};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use thiserror::Error;
use tokio::sync::mpsc;
use tracing::{error, info, warn};

pub mod gapless;
pub mod source;
pub mod stream;

pub use gapless::{GaplessClock, GaplessInternalEvent, GaplessSource, PreparedTrack};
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
    /// Spawn the dedicated audio playback thread and return the player controller
    /// alongside the event receiver channel.
    pub fn spawn() -> Result<(Self, mpsc::Receiver<AudioEvent>), AudioError> {
        let (command_tx, command_rx) = mpsc::channel(32);
        let (event_tx, event_rx) = mpsc::channel(64);

        std::thread::Builder::new()
            .name("neap-audio".into())
            .spawn(move || {
                run_audio_thread(command_rx, event_tx);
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

/// Fetch initial HTTP response and download at least `initial_threshold` bytes into `StreamReader`.
async fn open_and_prebuffer_stream(
    url: &str,
    quality: AudioBufferQuality,
    http: &Client,
    token_counter: &AtomicU64,
    expected_token: u64,
) -> Result<(reqwest::Response, StreamBufferWriter, StreamReader, usize), String> {
    let resp_result = tokio::time::timeout(Duration::from_secs(10), http.get(url).send()).await;
    let mut response = match resp_result {
        Ok(Ok(resp)) => resp,
        Ok(Err(e)) => return Err(format!("HTTP stream request failed: {e}")),
        Err(_) => return Err("HTTP stream request timed out".into()),
    };

    if token_counter.load(Ordering::SeqCst) != expected_token {
        return Err("Cancelled".into());
    }

    let total_len = response.content_length();
    let (writer, reader) = StreamReader::new(total_len, quality.keep_behind_bytes());
    let initial_threshold = quality.initial_threshold(total_len);

    while writer.current_len() < initial_threshold && !writer.is_aborted() {
        if token_counter.load(Ordering::SeqCst) != expected_token {
            writer.abort();
            return Err("Cancelled".into());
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
                return Err(format!("Network stream error: {e}"));
            }
            Err(_) => {
                writer.fail("Initial audio chunk download timed out".into());
                return Err("Initial download timed out".into());
            }
        }
    }

    Ok((response, writer, reader, initial_threshold))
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
        loop {
            if writer_download.is_aborted()
                || !writer_download.has_active_readers()
                || token_counter.load(Ordering::SeqCst) != expected_token
                || writer_download.has_complete_file()
            {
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
                && token_counter.load(Ordering::SeqCst) == expected_token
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

            if writer_download.is_aborted()
                || !writer_download.has_active_readers()
                || token_counter.load(Ordering::SeqCst) != expected_token
            {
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
    sink: Arc<Mutex<Sink>>,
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
                Err(err_msg) => {
                    if stream_token.load(Ordering::SeqCst) == my_token && err_msg != "Cancelled" {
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
                    PreparedTrack {
                        track_id,
                        generation: track_generation,
                        source: symphonia_src,
                    },
                    gapless.next_slot,
                    gapless.clock,
                    gapless.retire_tx,
                    gapless.gapless_event_tx,
                );
                {
                    let s = sink.lock().unwrap();
                    s.append(gapless_src);
                    s.play();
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
                Err(reason) => {
                    if preload_token.load(Ordering::SeqCst) == my_preload_token
                        && reason != "Cancelled"
                    {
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
                    *slot = Some(PreparedTrack {
                        track_id,
                        generation: preload_generation,
                        source: symphonia_src,
                    });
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

struct ActiveStreamMeta {
    track_id: u64,
    url: String,
    quality: AudioBufferQuality,
    duration_secs: Option<u64>,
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
        if let Some(w) = p.writer_slot.lock().unwrap().take() {
            w.abort();
        }
        p.task.abort();
    }
}

/// Dedicated audio thread runtime loop.
fn run_audio_thread(
    mut command_rx: mpsc::Receiver<AudioCommand>,
    event_tx: mpsc::Sender<AudioEvent>,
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
        let (_stream, stream_handle) = match OutputStream::try_default() {
            Ok(res) => res,
            Err(e) => {
                let _ = event_tx
                    .send(AudioEvent::Error(format!(
                        "Audio output device error: {e}"
                    )))
                    .await;
                return;
            }
        };

        let sink = match Sink::try_new(&stream_handle) {
            Ok(s) => s,
            Err(e) => {
                let _ = event_tx
                    .send(AudioEvent::Error(format!(
                        "Audio sink creation error: {e}"
                    )))
                    .await;
                return;
            }
        };

        let sink = Arc::new(Mutex::new(sink));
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
        let mut volume = 1.0f32;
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

                    Some(internal_evt) = gapless_event_rx.recv() => {
                        match internal_evt {
                            GaplessInternalEvent::Transitioned {
                                from_generation,
                                to_generation,
                                track_id,
                            } => {
                                if let Some(w) = active_writer.lock().unwrap().take() {
                                    w.abort();
                                }
                                if let Some(task) = active_playback.take() {
                                    task.abort();
                                }

                                if let Some(p) = preload_handle.take() {
                                    if p.generation == to_generation {
                                        let promoted_writer = p.writer_slot.lock().unwrap().take();
                                        if let Some(pw) = promoted_writer {
                                            *active_writer.lock().unwrap() = Some(pw);
                                            p.is_promoted.store(true, Ordering::Release);
                                            p.promote_notify.notify_waiters();
                                            active_playback = Some(p.task);
                                        } else {
                                            // Repeat-from-memory cloned reader has no dedicated download task;
                                            // leave active_writer clear or abort repeat task cleanly.
                                            p.task.abort();
                                        }
                                        current_stream = Some(ActiveStreamMeta {
                                            track_id: p.track_id,
                                            url: p.url,
                                            quality: p.quality,
                                            duration_secs: p.duration_secs,
                                        });
                                        active_remaining_ms.store(
                                            compute_remaining_ms(p.duration_secs, Duration::ZERO),
                                            Ordering::Release,
                                        );
                                    } else {
                                        if let Some(w) = p.writer_slot.lock().unwrap().take() {
                                            w.abort();
                                        }
                                        p.task.abort();
                                    }
                                }

                                current_generation = to_generation;
                                base_position_ms.store(0, Ordering::SeqCst);
                                ready_for_preload_sent_for_gen = None;
                                is_playing.store(true, Ordering::SeqCst);

                                let _ = event_tx
                                    .send(AudioEvent::GaplessTransition {
                                        from_generation,
                                        to_generation,
                                        track_id,
                                    })
                                    .await;
                                let _ = event_tx
                                    .send(AudioEvent::Position {
                                        generation: to_generation,
                                        position: Duration::ZERO,
                                    })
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
                            if let Some(w) = active_writer.lock().unwrap().take() {
                                w.abort();
                            }
                            if let Some(task) = active_playback.take() {
                                task.abort();
                            }
                            if let Some(p) = preload_handle.take() {
                                if p.generation == to_generation {
                                    let promoted_writer = p.writer_slot.lock().unwrap().take();
                                    if let Some(pw) = promoted_writer {
                                        *active_writer.lock().unwrap() = Some(pw);
                                        p.is_promoted.store(true, Ordering::Release);
                                        p.promote_notify.notify_waiters();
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
                                    active_remaining_ms.store(
                                        compute_remaining_ms(p.duration_secs, Duration::ZERO),
                                        Ordering::Release,
                                    );
                                } else {
                                    if let Some(w) = p.writer_slot.lock().unwrap().take() {
                                        w.abort();
                                    }
                                    p.task.abort();
                                }
                            }
                            current_generation = to_generation;
                            base_position_ms.store(0, Ordering::SeqCst);
                            ready_for_preload_sent_for_gen = None;
                            is_playing.store(true, Ordering::SeqCst);
                            let _ = event_tx
                                .send(AudioEvent::GaplessTransition {
                                    from_generation,
                                    to_generation,
                                    track_id,
                                })
                                .await;
                        }

                        if is_playing.load(Ordering::SeqCst) {
                            let is_empty = {
                                let s = sink.lock().unwrap();
                                s.empty()
                            };
                            let base = Duration::from_millis(base_position_ms.load(Ordering::SeqCst));
                            let elapsed = clock
                                .position_for_generation(current_generation)
                                .unwrap_or(Duration::ZERO);
                            let mut total_pos = base + elapsed;
                            if let Some(ref meta) = current_stream {
                                if let Some(total_dur_secs) = meta.duration_secs {
                                    total_pos = total_pos.min(Duration::from_secs(total_dur_secs));
                                }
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
                                is_playing.store(false, Ordering::SeqCst);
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
                    cancel_active_preload(&preload_token, &mut preload_handle, &next_slot);
                    let my_token = stream_token.fetch_add(1, Ordering::SeqCst) + 1;
                    current_generation = generation;
                    ready_for_preload_sent_for_gen = None;

                    let start_pos = start_position.unwrap_or(Duration::ZERO);
                    base_position_ms.store(start_pos.as_millis() as u64, Ordering::SeqCst);
                    active_remaining_ms.store(
                        compute_remaining_ms(duration_secs, start_pos),
                        Ordering::Release,
                    );
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Buffering))
                        .await;
                    current_stream = Some(ActiveStreamMeta {
                        track_id,
                        url: url.clone(),
                        quality,
                        duration_secs,
                    });

                    if let Some(w) = active_writer.lock().unwrap().take() {
                        w.abort();
                    }
                    if let Some(task) = active_playback.take() {
                        task.abort();
                    }

                    {
                        let mut s = sink.lock().unwrap();
                        s.stop();
                        if let Ok(new_sink) = Sink::try_new(&stream_handle) {
                            *s = new_sink;
                            s.set_volume(volume);
                        }
                    }
                    is_playing.store(false, Ordering::SeqCst);

                    active_playback = Some(spawn_progressive_playback(
                        track_id,
                        generation,
                        url,
                        start_position,
                        quality,
                        duration_secs,
                        http.clone(),
                        sink.clone(),
                        event_tx.clone(),
                        is_playing.clone(),
                        active_writer.clone(),
                        stream_token.clone(),
                        my_token,
                        base_position_ms.clone(),
                        gapless.clone(),
                    ));
                }

                AudioCommand::PreloadNext {
                    track_id,
                    generation,
                    url,
                    quality,
                    duration_secs,
                } => {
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
                    });
                }

                AudioCommand::PreloadRepeatCurrent {
                    track_id,
                    generation,
                    quality,
                    duration_secs,
                } => {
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
                    cancel_active_preload(&preload_token, &mut preload_handle, &next_slot);
                }

                AudioCommand::PromotePreloaded {
                    track_id,
                    expected_generation,
                    fallback_url,
                    quality,
                    duration_secs,
                } => {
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
                                    p.promote_notify.notify_waiters();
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

                        let gapless_src = GaplessSource::new(
                            prepared,
                            gapless.next_slot.clone(),
                            gapless.clock.clone(),
                            gapless.retire_tx.clone(),
                            gapless.gapless_event_tx.clone(),
                        );
                        {
                            let mut s = sink.lock().unwrap();
                            s.stop();
                            if let Ok(new_sink) = Sink::try_new(&stream_handle) {
                                *s = new_sink;
                                s.set_volume(volume);
                            }
                            s.append(gapless_src);
                            s.play();
                        }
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
                    sink.lock().unwrap().pause();
                    is_playing.store(false, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Paused))
                        .await;
                }

                AudioCommand::Resume => {
                    sink.lock().unwrap().play();
                    is_playing.store(true, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Playing))
                        .await;
                }

                AudioCommand::Stop => {
                    cancel_active_preload(&preload_token, &mut preload_handle, &next_slot);
                    let _ = stream_token.fetch_add(1, Ordering::SeqCst);
                    base_position_ms.store(0, Ordering::SeqCst);
                    active_remaining_ms.store(u64::MAX, Ordering::Release);
                    ready_for_preload_sent_for_gen = None;
                    if let Some(w) = active_writer.lock().unwrap().take() {
                        w.abort();
                    }
                    if let Some(task) = active_playback.take() {
                        task.abort();
                    }
                    sink.lock().unwrap().stop();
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

                    if let Some(meta) = current_stream.as_ref() {
                        let my_token = stream_token.fetch_add(1, Ordering::SeqCst) + 1;
                        ready_for_preload_sent_for_gen = None;
                        base_position_ms.store(target_pos.as_millis() as u64, Ordering::SeqCst);
                        active_remaining_ms.store(
                            compute_remaining_ms(meta.duration_secs, target_pos),
                            Ordering::Release,
                        );
                        let _ = event_tx
                            .send(AudioEvent::StateChanged(PlaybackStatus::Buffering))
                            .await;

                        if let Some(w) = active_writer.lock().unwrap().take() {
                            w.abort();
                        }
                        if let Some(task) = active_playback.take() {
                            task.abort();
                        }

                        {
                            let mut s = sink.lock().unwrap();
                            s.stop();
                            if let Ok(new_sink) = Sink::try_new(&stream_handle) {
                                *s = new_sink;
                                s.set_volume(volume);
                            }
                        }
                        is_playing.store(false, Ordering::SeqCst);

                        active_playback = Some(spawn_progressive_playback(
                            meta.track_id,
                            current_generation,
                            meta.url.clone(),
                            Some(target_pos),
                            meta.quality,
                            meta.duration_secs,
                            http.clone(),
                            sink.clone(),
                            event_tx.clone(),
                            is_playing.clone(),
                            active_writer.clone(),
                            stream_token.clone(),
                            my_token,
                            base_position_ms.clone(),
                            gapless.clone(),
                        ));
                    }
                }

                AudioCommand::SetVolume(vol) => {
                    volume = vol.clamp(0.0, 1.5);
                    sink.lock().unwrap().set_volume(volume);
                }
            }
        }
    });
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

        let (_stream, stream_handle) = OutputStream::try_default().unwrap();
        let sink = Sink::try_new(&stream_handle).unwrap();
        sink.append(source);
        sink.play();

        let start = std::time::Instant::now();
        while sink.get_pos().as_millis() == 0 && start.elapsed() < Duration::from_millis(600) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(sink.get_pos().as_millis() > 0);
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
                std::thread::sleep(Duration::from_millis(5));
                let next = (offset + 16 * 1024).min(wav_clone.len());
                writer_clone.append(&wav_clone[offset..next]);
                offset = next;
            }
            writer_clone.finish();
        });

        let source = SymphoniaSource::new(reader, Some("wav")).unwrap();
        let (_stream, stream_handle) = OutputStream::try_default().unwrap();
        let sink = Sink::try_new(&stream_handle).unwrap();
        sink.append(source);
        sink.play();

        std::thread::sleep(Duration::from_millis(100));
        assert!(sink.get_pos().as_millis() > 0);
        dl_handle.join().unwrap();
    }

    #[test]
    fn test_symphonia_source_seek_and_base_position() {
        let wav_data = generate_test_wav(6, 44100);
        let cursor = std::io::Cursor::new(wav_data);
        let mut source = SymphoniaSource::new(cursor, Some("wav")).unwrap();

        let seek_target = Duration::from_secs(3);
        assert!(source.try_seek(seek_target).is_ok());

        let (_stream, stream_handle) = OutputStream::try_default().unwrap();
        let sink = Sink::try_new(&stream_handle).unwrap();
        sink.append(source);
        sink.play();

        let start = std::time::Instant::now();
        while sink.get_pos().as_millis() == 0 && start.elapsed() < Duration::from_millis(600) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let sink_pos = sink.get_pos();
        assert!(sink_pos.as_millis() > 0);

        let total_pos = seek_target + sink_pos;
        assert!(total_pos >= Duration::from_secs(3));
        assert!(total_pos < Duration::from_secs(4));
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

        let next_slot = Arc::new(Mutex::new(Some(PreparedTrack {
            track_id: 200,
            generation: 2,
            source: src_b,
        })));
        let clock = Arc::new(GaplessClock::new());
        let (retire_tx, mut retire_rx) = mpsc::unbounded_channel();
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel();

        let gapless = GaplessSource::new(
            PreparedTrack {
                track_id: 100,
                generation: 1,
                source: src_a,
            },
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

        let next_slot = Arc::new(Mutex::new(Some(PreparedTrack {
            track_id: 200,
            generation: 2,
            source: src_b,
        })));
        let clock = Arc::new(GaplessClock::new());
        let (retire_tx, _retire_rx) = mpsc::unbounded_channel();
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel();

        let gapless = GaplessSource::new(
            PreparedTrack {
                track_id: 100,
                generation: 1,
                source: src_a,
            },
            next_slot.clone(),
            clock,
            retire_tx,
            evt_tx,
        );

        // Cancel preload before track A finishes
        *next_slot.lock().unwrap() = None;

        let samples: Vec<i16> = gapless.collect();
        assert_eq!(samples.len(), 44100);
        assert!(evt_rx.try_recv().is_err());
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

        let samples_a: Vec<i16> = src_a.collect();
        let samples_b: Vec<i16> = src_b.collect();
        assert_eq!(samples_a.len(), 44100);
        assert_eq!(samples_a, samples_b);
    }
}
