//! Neap Audio Subsystem
//!
//! Provides the dedicated audio playback thread, Symphonia decoding (FLAC/AAC),
//! Rodio/CPAL output stream handling, and MPSC channel message passing.

use reqwest::Client;
use rodio::{OutputStream, Sink, Source};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use thiserror::Error;
use tokio::sync::mpsc;
use tracing::{error, info, warn};

pub mod source;
pub mod stream;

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
                let target_30s = (bytes_per_sec * 30) as usize;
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
        url: String,
        start_position: Option<Duration>,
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
    Position(Duration),
    StateChanged(PlaybackStatus),
    TrackEnded,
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

    pub async fn play_url(&self, url: impl Into<String>) -> Result<(), AudioError> {
        self.play_stream(url, None, AudioBufferQuality::default(), None)
            .await
    }

    pub async fn play_url_at(
        &self,
        url: impl Into<String>,
        start_position: Option<Duration>,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    ) -> Result<(), AudioError> {
        self.play_stream(url, start_position, quality, duration_secs)
            .await
    }

    pub async fn play_stream(
        &self,
        url: impl Into<String>,
        start_position: Option<Duration>,
        quality: AudioBufferQuality,
        duration_secs: Option<u64>,
    ) -> Result<(), AudioError> {
        self.send(AudioCommand::Play {
            url: url.into(),
            start_position,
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

/// Helper to spawn progressive chunk streaming and playback pipeline.
#[allow(clippy::too_many_arguments)]
fn spawn_progressive_playback(
    url: String,
    start_position: Option<Duration>,
    quality: AudioBufferQuality,
    duration_secs: Option<u64>,
    http: Client,
    sink: Arc<Mutex<Sink>>,
    event_tx: mpsc::Sender<AudioEvent>,
    is_playing: Arc<AtomicBool>,
    writer_slot: Arc<Mutex<Option<StreamBufferWriter>>>,
    stream_generation: Arc<AtomicU64>,
    base_position_ms: Arc<AtomicU64>,
    my_gen: u64,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        // Fetch initial audio stream with 10s timeout
        let resp_result =
            tokio::time::timeout(Duration::from_secs(10), http.get(&url).send()).await;
        let mut response = match resp_result {
            Ok(Ok(resp)) => resp,
            Ok(Err(e)) => {
                error!("HTTP stream request failed: {e}");
                if stream_generation.load(Ordering::SeqCst) == my_gen {
                    let _ = event_tx
                        .send(AudioEvent::Error(format!(
                            "HTTP stream request failed: {e}"
                        )))
                        .await;
                    is_playing.store(false, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                        .await;
                }
                return;
            }
            Err(_) => {
                error!("HTTP stream request timed out after 10s");
                if stream_generation.load(Ordering::SeqCst) == my_gen {
                    let _ = event_tx
                        .send(AudioEvent::Error("HTTP stream request timed out".into()))
                        .await;
                    is_playing.store(false, Ordering::SeqCst);
                    let _ = event_tx
                        .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                        .await;
                }
                return;
            }
        };

        if stream_generation.load(Ordering::SeqCst) != my_gen {
            return;
        }

        let total_len = response.content_length();
        let (writer, reader) = StreamReader::new(total_len, quality.keep_behind_bytes());
        *writer_slot.lock().unwrap() = Some(writer.clone());

        let initial_threshold = quality.initial_threshold(total_len);
        let read_ahead_bytes = quality.read_ahead_bytes(total_len, duration_secs);
        let mut download_error = None;

        while writer.current_len() < initial_threshold && !writer.is_aborted() {
            if stream_generation.load(Ordering::SeqCst) != my_gen {
                writer.abort();
                return;
            }
            let chunk_res = tokio::time::timeout(Duration::from_secs(10), response.chunk()).await;
            match chunk_res {
                Ok(Ok(Some(chunk))) => {
                    writer.append(&chunk);
                }
                Ok(Ok(None)) => {
                    writer.finish();
                    break;
                }
                Ok(Err(e)) => {
                    error!("Error downloading initial audio chunk: {e}");
                    writer.fail(e.to_string());
                    download_error = Some(e.to_string());
                    break;
                }
                Err(_) => {
                    error!("Initial audio chunk download timed out after 10s");
                    writer.fail("Initial audio chunk download timed out".into());
                    download_error = Some("Initial download timed out".into());
                    break;
                }
            }
        }

        if let Some(err) = download_error {
            if stream_generation.load(Ordering::SeqCst) == my_gen {
                let _ = event_tx
                    .send(AudioEvent::Error(format!("Network stream error: {err}")))
                    .await;
                is_playing.store(false, Ordering::SeqCst);
                let _ = event_tx
                    .send(AudioEvent::StateChanged(PlaybackStatus::Stopped))
                    .await;
            }
            return;
        }

        if stream_generation.load(Ordering::SeqCst) != my_gen || writer.is_aborted() {
            return;
        }

        // Background progressive download task: runs concurrently with Symphonia decoding,
        // handles 30-second read-ahead backpressure, and responds immediately to HTTP Range seek requests.
        let writer_download = writer.clone();
        let seek_notify = writer_download.seek_notify();
        let http_clone = http.clone();
        let url_clone = url.clone();
        let gen_clone = stream_generation.clone();

        let download_task = tokio::spawn(async move {
            let mut current_response = response;

            loop {
                if writer_download.is_aborted()
                    || !writer_download.has_active_readers()
                    || gen_clone.load(Ordering::SeqCst) != my_gen
                    || writer_download.has_complete_file()
                {
                    break;
                }

                // Check if reader requested an HTTP Range seek to a new offset
                if let Some(target_offset) = writer_download.take_seek_request() {
                    info!("Stream seek requested to byte offset {target_offset}; requesting HTTP Range");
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
                                writer_download
                                    .fail(format!("HTTP Range request failed: {status}"));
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
                        _ = seek_notify.notified() => {
                            continue;
                        }
                        _ = tokio::time::sleep(Duration::from_millis(500)) => {
                            continue;
                        }
                    }
                }

                // Honor 30-second read-ahead backpressure
                while writer_download.buffered_ahead() >= read_ahead_bytes
                    && !writer_download.is_finished()
                    && !writer_download.is_aborted()
                    && writer_download.has_active_readers()
                    && gen_clone.load(Ordering::SeqCst) == my_gen
                {
                    tokio::select! {
                        _ = seek_notify.notified() => {
                            break;
                        }
                        _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                    }
                }

                if writer_download.is_aborted()
                    || !writer_download.has_active_readers()
                    || gen_clone.load(Ordering::SeqCst) != my_gen
                {
                    break;
                }

                if writer_download.is_finished() || writer_download.has_seek_request() {
                    continue;
                }

                tokio::select! {
                    _ = seek_notify.notified() => {
                        continue;
                    }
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
        });

        // Initialize Symphonia decoder in blocking pool so it never blocks Tokio workers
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

        if stream_generation.load(Ordering::SeqCst) != my_gen || writer.is_aborted() {
            download_task.abort();
            return;
        }

        match symphonia_res {
            Ok(Ok((symphonia_src, actual_pos))) => {
                base_position_ms.store(actual_pos.as_millis() as u64, Ordering::SeqCst);
                {
                    let s = sink.lock().unwrap();
                    s.append(symphonia_src);
                    s.play();
                }
                is_playing.store(true, Ordering::SeqCst);
                let _ = event_tx
                    .send(AudioEvent::StateChanged(PlaybackStatus::Playing))
                    .await;
                let _ = event_tx.send(AudioEvent::Position(actual_pos)).await;

                let _ = download_task.await;
            }
            Ok(Err(e)) => {
                download_task.abort();
                let err_str = e.to_string();
                error!("Symphonia source initialization failed: {err_str}");
                if stream_generation.load(Ordering::SeqCst) == my_gen {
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
                if stream_generation.load(Ordering::SeqCst) == my_gen {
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
        // Initialize Rodio OutputStream & Sink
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
            .pool_max_idle_per_host(2)
            .build()
            .unwrap_or_default();

        let mut progress_interval = tokio::time::interval(Duration::from_millis(250));
        progress_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut volume = 1.0f32;
        let is_playing = Arc::new(AtomicBool::new(false));
        let stream_generation = Arc::new(AtomicU64::new(0));
        let base_position_ms = Arc::new(AtomicU64::new(0));
        let mut active_playback: Option<tokio::task::JoinHandle<()>> = None;
        let active_writer: Arc<Mutex<Option<StreamBufferWriter>>> = Arc::new(Mutex::new(None));
        let mut current_stream: Option<(String, AudioBufferQuality, Option<u64>)> = None;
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

                    _ = progress_interval.tick() => {
                        if is_playing.load(Ordering::SeqCst) {
                            let (sink_pos, is_empty) = {
                                let s = sink.lock().unwrap();
                                (s.get_pos(), s.empty())
                            };
                            let base = Duration::from_millis(base_position_ms.load(Ordering::SeqCst));
                            let mut total_pos = base + sink_pos;
                            if let Some((_, _, Some(total_dur_secs))) = &current_stream {
                                total_pos = total_pos.min(Duration::from_secs(*total_dur_secs));
                            }
                            let _ = event_tx.send(AudioEvent::Position(total_pos)).await;

                            if is_empty {
                                is_playing.store(false, Ordering::SeqCst);
                                base_position_ms.store(0, Ordering::SeqCst);
                                let _ = event_tx.send(AudioEvent::StateChanged(PlaybackStatus::Stopped)).await;
                                let _ = event_tx.send(AudioEvent::TrackEnded).await;
                            }
                        }
                        continue;
                    }
                }
            };

            match cmd {
                        AudioCommand::Play { url, start_position, quality, duration_secs } => {
                            info!("Progressive streaming audio: {} (quality: {:?})", url, quality);
                            let my_gen = stream_generation.fetch_add(1, Ordering::SeqCst) + 1;
                            base_position_ms.store(
                                start_position.unwrap_or(Duration::ZERO).as_millis() as u64,
                                Ordering::SeqCst,
                            );
                            let _ = event_tx.send(AudioEvent::StateChanged(PlaybackStatus::Buffering)).await;
                            current_stream = Some((url.clone(), quality, duration_secs));

                            if let Some(w) = active_writer.lock().unwrap().take() {
                                w.abort();
                            }
                            if let Some(task) = active_playback.take() {
                                task.abort();
                            }

                            // Re-create sink cleanly to prevent old buffer overlaps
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
                                url,
                                start_position,
                                quality,
                                duration_secs,
                                http.clone(),
                                sink.clone(),
                                event_tx.clone(),
                                is_playing.clone(),
                                active_writer.clone(),
                                stream_generation.clone(),
                                base_position_ms.clone(),
                                my_gen,
                            ));
                        }
                        AudioCommand::Pause => {
                            sink.lock().unwrap().pause();
                            is_playing.store(false, Ordering::SeqCst);
                            let _ = event_tx.send(AudioEvent::StateChanged(PlaybackStatus::Paused)).await;
                        }
                        AudioCommand::Resume => {
                            sink.lock().unwrap().play();
                            is_playing.store(true, Ordering::SeqCst);
                            let _ = event_tx.send(AudioEvent::StateChanged(PlaybackStatus::Playing)).await;
                        }
                        AudioCommand::Stop => {
                            let _ = stream_generation.fetch_add(1, Ordering::SeqCst);
                            base_position_ms.store(0, Ordering::SeqCst);
                            if let Some(w) = active_writer.lock().unwrap().take() {
                                w.abort();
                            }
                            if let Some(task) = active_playback.take() {
                                task.abort();
                            }
                            sink.lock().unwrap().stop();
                            is_playing.store(false, Ordering::SeqCst);
                            let _ = event_tx.send(AudioEvent::Position(Duration::ZERO)).await;
                            let _ = event_tx.send(AudioEvent::StateChanged(PlaybackStatus::Stopped)).await;
                        }
                        AudioCommand::Seek(pos) => {
                            // Coalesce consecutive Seek commands in channel without dropping other commands
                            let mut target_pos = pos;
                            while let Ok(next_cmd) = command_rx.try_recv() {
                                match next_cmd {
                                    AudioCommand::Seek(new_pos) => target_pos = new_pos,
                                    other => pending_commands.push_back(other),
                                }
                            }

                            if let Some((url, quality, duration_secs)) = current_stream.clone() {
                                let my_gen = stream_generation.fetch_add(1, Ordering::SeqCst) + 1;
                                base_position_ms.store(target_pos.as_millis() as u64, Ordering::SeqCst);
                                let _ = event_tx.send(AudioEvent::StateChanged(PlaybackStatus::Buffering)).await;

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
                                    url,
                                    Some(target_pos),
                                    quality,
                                    duration_secs,
                                    http.clone(),
                                    sink.clone(),
                                    event_tx.clone(),
                                    is_playing.clone(),
                                    active_writer.clone(),
                                    stream_generation.clone(),
                                    base_position_ms.clone(),
                                    my_gen,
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

        std::thread::sleep(Duration::from_millis(50));
        assert!(sink.get_pos().as_millis() > 0);
    }

    #[test]
    fn test_progressive_streaming_symphonia() {
        let wav_data = generate_test_wav(5, 44100);
        let total_len = wav_data.len() as u64;
        let (writer, reader) = StreamReader::new(Some(total_len), 512 * 1024);

        // Append initial 10 KB
        writer.append(&wav_data[..10 * 1024]);

        // Background thread to append the rest gradually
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

        // Verification of base_position calculation: total position must be base + sink_pos
        let total_pos = seek_target + sink_pos;
        assert!(total_pos >= Duration::from_secs(3));
        assert!(total_pos < Duration::from_secs(4));
    }
}
