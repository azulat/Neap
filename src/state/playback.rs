//! Playback state management.

use api::{TidalQualityTier, Track};
use audio::PlaybackStatus;
use iced::widget::image;
use std::time::Duration;

use super::queue::PlaybackQueue;

#[derive(Debug, Clone)]
pub struct PreloadedTrackState {
    pub track: Track,
    pub generation: u64,
    pub quality: TidalQualityTier,
    pub is_repeat_once: bool,
    pub resolved_url: Option<String>,
    pub audio_ready: bool,
    pub cover_handle: Option<image::Handle>,
}

#[derive(Debug)]
pub struct PlaybackState {
    pub status: PlaybackStatus,
    pub current_position: Duration,
    pub volume: f32,
    pub is_muted: bool,
    pub quality_tier: TidalQualityTier,
    pub cover_handle: Option<image::Handle>,
    pub queue: PlaybackQueue,
    pub is_seeking: bool,
    pub active_generation: u64,
    generation_counter: u64,
    pub preload_window_open: bool,
    pub preload: Option<PreloadedTrackState>,
    pub available_output_devices: Vec<audio::AudioOutputDevice>,
    pub default_output_device_name: Option<String>,
    pub active_output_device: Option<audio::ActiveOutputInfo>,
    last_position_update: Option<std::time::Instant>,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackState {
    pub fn new() -> Self {
        Self {
            status: PlaybackStatus::Stopped,
            current_position: Duration::ZERO,
            volume: 1.0,
            is_muted: false,
            quality_tier: TidalQualityTier::High,
            cover_handle: None,
            queue: PlaybackQueue::new(),
            is_seeking: false,
            active_generation: 0,
            generation_counter: 0,
            preload_window_open: false,
            preload: None,
            available_output_devices: Vec::new(),
            default_output_device_name: None,
            active_output_device: None,
            last_position_update: None,
        }
    }

    /// Allocate a monotonically increasing generation ID shared across active plays and preloads.
    pub fn allocate_generation(&mut self) -> u64 {
        self.generation_counter += 1;
        self.generation_counter
    }

    pub fn reset_position_throttle(&mut self) {
        self.last_position_update = None;
    }

    pub fn current_track(&self) -> Option<&Track> {
        self.queue.current_track()
    }

    pub fn is_playing(&self) -> bool {
        self.status == PlaybackStatus::Playing
    }

    pub fn is_buffering(&self) -> bool {
        self.status == PlaybackStatus::Buffering
    }

    pub fn set_volume(&mut self, vol: f32) {
        let stepped = (vol * 100.0).round() / 100.0;
        self.volume = stepped.clamp(0.0, 1.0);
    }

    /// Return the volume rounded as an integer percentage (0..=100) in steps of 1%.
    pub fn volume_percent(&self) -> u32 {
        (self.volume * 100.0).round() as u32
    }

    /// Toggle mute state while retaining the prior volume setting.
    /// If unmuting when stored volume is 0.0, resets to 0.20 (20%).
    /// Returns 0.0 if muted, or the unmuted volume level to send to the audio engine.
    pub fn toggle_mute(&mut self) -> f32 {
        self.is_muted = !self.is_muted;
        if !self.is_muted && self.volume == 0.0 {
            self.set_volume(0.20);
        }
        if self.is_muted {
            0.0
        } else {
            self.volume
        }
    }

    /// Update playback position with 1 Hz throttling to prevent excessive UI redraw cycles.
    /// Returns `true` if the UI should redraw.
    pub fn update_position(&mut self, pos: Duration) -> bool {
        let old_secs = self.current_position.as_secs();
        self.current_position = pos;

        let now = std::time::Instant::now();
        let should_redraw = old_secs != pos.as_secs()
            || self
                .last_position_update
                .map(|t| now.duration_since(t) >= Duration::from_millis(500))
                .unwrap_or(true);

        if should_redraw {
            self.last_position_update = Some(now);
        }

        should_redraw
    }

    /// Cycle to next available quality tier for current track.
    pub fn cycle_quality_tier(&mut self) -> TidalQualityTier {
        let available = self
            .current_track()
            .map(|t| t.available_quality_tiers())
            .unwrap_or_else(|| {
                vec![
                    TidalQualityTier::Low,
                    TidalQualityTier::High,
                    TidalQualityTier::Max,
                ]
            });

        let current_idx = available
            .iter()
            .position(|&q| q == self.quality_tier)
            .unwrap_or(0);

        let next_tier = available[(current_idx + 1) % available.len()];
        self.quality_tier = next_tier;
        next_tier
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_volume_sensitivity_1_percent_stepping() {
        let mut playback = PlaybackState::new();

        // Default volume is 1.0 (100%)
        assert_eq!(playback.volume, 1.0);
        assert_eq!(playback.volume_percent(), 100);

        // Step by 1% increments
        playback.set_volume(0.99);
        assert!((playback.volume - 0.99).abs() < 1e-5);
        assert_eq!(playback.volume_percent(), 99);

        playback.set_volume(0.98);
        assert!((playback.volume - 0.98).abs() < 1e-5);
        assert_eq!(playback.volume_percent(), 98);

        playback.set_volume(0.50);
        assert!((playback.volume - 0.50).abs() < 1e-5);
        assert_eq!(playback.volume_percent(), 50);

        // Fractional float rounding to nearest 1% (multiples of 0.01)
        playback.set_volume(0.504);
        assert!((playback.volume - 0.50).abs() < 1e-5);
        assert_eq!(playback.volume_percent(), 50);

        playback.set_volume(0.506);
        assert!((playback.volume - 0.51).abs() < 1e-5);
        assert_eq!(playback.volume_percent(), 51);

        // Boundary clamping
        playback.set_volume(1.05);
        assert_eq!(playback.volume, 1.0);
        assert_eq!(playback.volume_percent(), 100);

        playback.set_volume(-0.05);
        assert_eq!(playback.volume, 0.0);
        assert_eq!(playback.volume_percent(), 0);
    }

    #[test]
    fn test_toggle_mute_retention() {
        let mut playback = PlaybackState::new();
        assert!(!playback.is_muted);
        assert_eq!(playback.volume, 1.0);

        // Set volume to 74%
        playback.set_volume(0.74);
        assert_eq!(playback.volume_percent(), 74);

        // Mute: volume level is preserved, returns 0.0 for audio sink
        let audio_target = playback.toggle_mute();
        assert!(playback.is_muted);
        assert!((playback.volume - 0.74).abs() < 1e-5);
        assert_eq!(audio_target, 0.0);

        // Unmute: returns previous volume level
        let audio_target = playback.toggle_mute();
        assert!(!playback.is_muted);
        assert!((playback.volume - 0.74).abs() < 1e-5);
        assert_eq!(audio_target, playback.volume);

        // Mute when volume is zero, unmuting restores sensible default (20%)
        playback.set_volume(0.0);
        playback.toggle_mute(); // Muted
        assert!(playback.is_muted);
        let audio_target = playback.toggle_mute(); // Unmuted
        assert!(!playback.is_muted);
        assert_eq!(audio_target, 0.20);
        assert_eq!(playback.volume, 0.20);
    }

    #[test]
    fn test_playback_position_update() {
        let mut playback = PlaybackState::new();
        assert_eq!(playback.current_position, Duration::ZERO);

        // Update position to 45 seconds
        let redraw = playback.update_position(Duration::from_secs(45));
        assert!(redraw);
        assert_eq!(playback.current_position, Duration::from_secs(45));

        // Setting seeking flag
        playback.is_seeking = true;
        playback.current_position = Duration::from_secs(90);
        assert_eq!(playback.current_position, Duration::from_secs(90));
    }
}
