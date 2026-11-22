//! Cross-platform OS media controls integration via `souvlaki`.
//!
//! Connects Neap to Windows SMTC, Linux MPRIS (pure-Rust `zbus`), and macOS Now Playing,
//! syncing metadata, cover art URLs, playback state, timeline progress, and forwarding
//! hardware/OS media commands back into the Iced MVU loop.

use api::Track;
use audio::PlaybackStatus;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::time::Duration;
use tokio::sync::mpsc;
use tracing::warn;

/// Normalized OS media control command sent from the `souvlaki` callback to the UI loop.
#[derive(Debug, Clone)]
pub enum OsMediaCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SeekForward,
    SeekBackward,
    SetPosition(Duration),
    SetVolume(f64),
    Raise,
}

/// Manages the OS-level media transport controller and deduplicates redundant updates.
pub struct OsMediaController {
    controls: MediaControls,
    last_track_id: Option<u64>,
    last_status: Option<PlaybackStatus>,
    last_position_secs: Option<u64>,
}

impl OsMediaController {
    /// Initialize OS media controls and attach the event bridge to `command_tx`.
    ///
    /// On Windows, `hwnd` is required and extracted from the active `winit` window handle.
    /// Returns `None` gracefully if the platform media service is unavailable.
    pub fn new(
        hwnd: Option<isize>,
        command_tx: mpsc::UnboundedSender<OsMediaCommand>,
    ) -> Option<Self> {
        #[cfg(target_os = "windows")]
        let hwnd_ptr = hwnd.map(|h| h as *mut std::ffi::c_void);
        #[cfg(not(target_os = "windows"))]
        let hwnd_ptr: Option<*mut std::ffi::c_void> = {
            let _ = hwnd;
            None
        };

        #[cfg(target_os = "windows")]
        if hwnd_ptr.is_none() {
            warn!("Cannot initialize Windows SMTC without a valid HWND");
            return None;
        }

        let config = PlatformConfig {
            display_name: "Neap",
            dbus_name: "neap",
            hwnd: hwnd_ptr,
        };

        let mut controls = match MediaControls::new(config) {
            Ok(c) => c,
            Err(err) => {
                warn!("Failed to initialize OS media controls: {err}");
                return None;
            }
        };

        if let Err(err) = controls.attach(move |event| {
            let mapped = match event {
                MediaControlEvent::Play => Some(OsMediaCommand::Play),
                MediaControlEvent::Pause => Some(OsMediaCommand::Pause),
                MediaControlEvent::Toggle => Some(OsMediaCommand::Toggle),
                MediaControlEvent::Next => Some(OsMediaCommand::Next),
                MediaControlEvent::Previous => Some(OsMediaCommand::Previous),
                MediaControlEvent::Stop => Some(OsMediaCommand::Stop),
                MediaControlEvent::Seek(SeekDirection::Forward) => {
                    Some(OsMediaCommand::SeekForward)
                }
                MediaControlEvent::Seek(SeekDirection::Backward) => {
                    Some(OsMediaCommand::SeekBackward)
                }
                MediaControlEvent::SeekBy(SeekDirection::Forward, d) => {
                    (!d.is_zero()).then_some(OsMediaCommand::SeekForward)
                }
                MediaControlEvent::SeekBy(SeekDirection::Backward, d) => {
                    (!d.is_zero()).then_some(OsMediaCommand::SeekBackward)
                }
                MediaControlEvent::SetPosition(MediaPosition(pos)) => {
                    Some(OsMediaCommand::SetPosition(pos))
                }
                MediaControlEvent::SetVolume(vol) => Some(OsMediaCommand::SetVolume(vol)),
                MediaControlEvent::Raise => Some(OsMediaCommand::Raise),
                _ => None,
            };
            if let Some(cmd) = mapped {
                let _ = command_tx.send(cmd);
            }
        }) {
            warn!("Failed to attach OS media control handler: {err}");
            return None;
        }

        Some(Self {
            controls,
            last_track_id: None,
            last_status: None,
            last_position_secs: None,
        })
    }

    /// Publish active track metadata and cover art to the OS media widget.
    pub fn set_metadata(&mut self, track: &Track, force: bool) {
        if !force && self.last_track_id == Some(track.id) {
            return;
        }
        self.last_track_id = Some(track.id);

        let artist = track.artists_display();
        let album = track.album_title();
        let cover_url = track.cover_url(320);

        if let Err(err) = self.controls.set_metadata(MediaMetadata {
            title: Some(&track.title),
            artist: Some(&artist),
            album: Some(album),
            cover_url: cover_url.as_deref(),
            duration: Some(Duration::from_secs(track.duration)),
        }) {
            warn!("Failed to update OS media metadata: {err}");
        }
    }

    /// Clear metadata when no track is loaded or on logout.
    pub fn clear_metadata(&mut self) {
        self.last_track_id = None;
        self.last_status = Some(PlaybackStatus::Stopped);
        self.last_position_secs = None;
        let _ = self.controls.set_metadata(MediaMetadata::default());
        let _ = self.controls.set_playback(MediaPlayback::Stopped);
    }

    /// Publish playback state and timeline position (throttled to 1 Hz during steady playback).
    pub fn set_playback(&mut self, status: PlaybackStatus, position: Duration, force: bool) {
        let pos_secs = position.as_secs();
        let status_changed = self.last_status != Some(status);
        let second_changed = self.last_position_secs != Some(pos_secs);

        if !force && !status_changed && !second_changed {
            return;
        }

        self.last_status = Some(status);
        self.last_position_secs = Some(pos_secs);

        let playback = match status {
            PlaybackStatus::Playing | PlaybackStatus::Buffering => MediaPlayback::Playing {
                progress: Some(MediaPosition(position)),
            },
            PlaybackStatus::Paused => MediaPlayback::Paused {
                progress: Some(MediaPosition(position)),
            },
            PlaybackStatus::Stopped => {
                if self.last_track_id.is_some() && !position.is_zero() {
                    MediaPlayback::Paused {
                        progress: Some(MediaPosition(position)),
                    }
                } else {
                    MediaPlayback::Stopped
                }
            }
        };

        if let Err(err) = self.controls.set_playback(playback) {
            warn!("Failed to update OS media playback state: {err}");
        }
    }

    /// Publish current volume level to MPRIS on Linux.
    pub fn set_volume(&mut self, volume: f32) {
        #[cfg(target_os = "linux")]
        {
            let _ = self.controls.set_volume(f64::from(volume));
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = volume;
        }
    }
}
