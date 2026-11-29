//! User settings and application state persistence.
//!
//! Stores master volume, audio quality tier, playback repeat/shuffle modes,
//! collection sort preferences, and window geometry across application restarts.

use api::{TidalQualityTier, Track};
use serde::{Deserialize, Serialize};

use crate::state::{
    AlbumSortColumn, PlaylistSortColumn, RepeatMode, SortDirection, TrackSortColumn,
};
use crate::storage::paths::StoragePaths;

fn default_volume() -> f32 {
    1.0
}

fn default_albums_sort() -> (AlbumSortColumn, SortDirection) {
    (AlbumSortColumn::DateAdded, SortDirection::Descending)
}

fn default_playlists_sort() -> (PlaylistSortColumn, SortDirection) {
    (PlaylistSortColumn::DateUpdated, SortDirection::Descending)
}

fn default_window_width() -> f32 {
    1280.0
}

fn default_window_height() -> f32 {
    800.0
}

fn default_true() -> bool {
    true
}

/// Persisted user preferences and UI layout configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserSettings {
    #[serde(default = "default_volume")]
    pub volume: f32,

    #[serde(default)]
    pub is_muted: bool,

    #[serde(default)]
    pub quality_tier: TidalQualityTier,

    #[serde(default)]
    pub repeat_mode: RepeatMode,

    #[serde(default)]
    pub is_shuffled: bool,

    #[serde(default)]
    pub tracks_sort: Option<(TrackSortColumn, SortDirection)>,

    #[serde(default = "default_albums_sort")]
    pub albums_sort: (AlbumSortColumn, SortDirection),

    #[serde(default = "default_playlists_sort")]
    pub playlists_sort: (PlaylistSortColumn, SortDirection),

    #[serde(default = "default_window_width")]
    pub window_width: f32,

    #[serde(default = "default_window_height")]
    pub window_height: f32,

    #[serde(default)]
    pub window_x: Option<i32>,

    #[serde(default)]
    pub window_y: Option<i32>,

    #[serde(default)]
    pub last_track: Option<Track>,

    #[serde(default)]
    pub last_position_ms: u64,

    #[serde(default = "default_true")]
    pub restore_playback_on_launch: bool,

    #[serde(default = "default_true")]
    pub smooth_scrolling: bool,

    #[serde(default = "default_true")]
    pub gapless_playback: bool,

    /// Preferred OS audio output device ID (`None` = follow System Default).
    #[serde(default)]
    pub audio_output_device: Option<String>,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            volume: default_volume(),
            is_muted: false,
            quality_tier: TidalQualityTier::High,
            repeat_mode: RepeatMode::Off,
            is_shuffled: false,
            tracks_sort: None,
            albums_sort: default_albums_sort(),
            playlists_sort: default_playlists_sort(),
            window_width: default_window_width(),
            window_height: default_window_height(),
            window_x: None,
            window_y: None,
            last_track: None,
            last_position_ms: 0,
            restore_playback_on_launch: true,
            smooth_scrolling: true,
            gapless_playback: true,
            audio_output_device: None,
        }
    }
}

impl UserSettings {
    /// Load user settings from the default settings file path.
    ///
    /// If the file does not exist, cannot be read, or contains invalid/corrupted JSON,
    /// a default configuration is returned gracefully.
    pub fn load_or_default() -> Self {
        let path = StoragePaths::settings_file();
        if !path.exists() {
            return Self::default();
        }

        match std::fs::read_to_string(&path) {
            Ok(content) => match serde_json::from_str::<UserSettings>(&content) {
                Ok(settings) => settings,
                Err(err) => {
                    tracing::warn!(
                        "Failed to parse user settings from {}: {}. Using defaults.",
                        path.display(),
                        err
                    );
                    Self::default()
                }
            },
            Err(err) => {
                tracing::warn!(
                    "Failed to read user settings from {}: {}. Using defaults.",
                    path.display(),
                    err
                );
                Self::default()
            }
        }
    }

    /// Persist current settings synchronously and atomically to disk.
    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = StoragePaths::settings_file();
        let json = serde_json::to_vec_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        StoragePaths::write_atomic(path, &json)
    }

    /// Spawn an asynchronous background task to atomically persist current settings.
    pub fn save_async(&self) -> tokio::task::JoinHandle<Result<(), std::io::Error>> {
        let settings = self.clone();
        tokio::spawn(async move {
            let path = StoragePaths::settings_file();
            let json = serde_json::to_vec_pretty(&settings)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            StoragePaths::write_atomic_async(path, json).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_settings_default_values() {
        let s = UserSettings::default();
        assert_eq!(s.volume, 1.0);
        assert!(!s.is_muted);
        assert_eq!(s.quality_tier, TidalQualityTier::High);
        assert_eq!(s.repeat_mode, RepeatMode::Off);
        assert!(!s.is_shuffled);
        assert_eq!(s.albums_sort.0, AlbumSortColumn::DateAdded);
        assert_eq!(s.albums_sort.1, SortDirection::Descending);
        assert_eq!(s.playlists_sort.0, PlaylistSortColumn::DateUpdated);
        assert_eq!(s.playlists_sort.1, SortDirection::Descending);
        assert_eq!(s.window_width, 1280.0);
        assert_eq!(s.window_height, 800.0);
        assert_eq!(s.window_x, None);
        assert_eq!(s.window_y, None);
        assert_eq!(s.last_track, None);
        assert_eq!(s.last_position_ms, 0);
        assert!(s.restore_playback_on_launch);
        assert!(s.smooth_scrolling);
        assert!(s.gapless_playback);
        assert_eq!(s.audio_output_device, None);
    }

    #[test]
    fn test_user_settings_serde_roundtrip() {
        let track = Track {
            id: 98765,
            title: "Persisted Song".into(),
            duration: 245,
            ..Default::default()
        };
        let s = UserSettings {
            volume: 0.65,
            is_muted: true,
            quality_tier: TidalQualityTier::Max,
            repeat_mode: RepeatMode::All,
            is_shuffled: true,
            tracks_sort: Some((TrackSortColumn::Artist, SortDirection::Ascending)),
            albums_sort: (AlbumSortColumn::Title, SortDirection::Ascending),
            window_width: 1600.0,
            window_height: 1000.0,
            window_x: Some(100),
            window_y: Some(200),
            last_track: Some(track),
            last_position_ms: 73_500,
            restore_playback_on_launch: false,
            smooth_scrolling: false,
            gapless_playback: false,
            audio_output_device: Some("USB Audio DAC".into()),
            ..Default::default()
        };

        let json = serde_json::to_string_pretty(&s).unwrap();
        let decoded: UserSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, decoded);
    }

    #[test]
    fn test_user_settings_partial_json_uses_defaults() {
        let partial_json = r#"{ "volume": 0.5, "quality_tier": "Low" }"#;
        let s: UserSettings = serde_json::from_str(partial_json).unwrap();

        assert_eq!(s.volume, 0.5);
        assert_eq!(s.quality_tier, TidalQualityTier::Low);
        assert_eq!(s.repeat_mode, RepeatMode::Off);
        assert_eq!(s.window_width, 1280.0);
        assert_eq!(s.window_height, 800.0);
        assert_eq!(s.albums_sort.0, AlbumSortColumn::DateAdded);
        assert_eq!(s.last_track, None);
        assert_eq!(s.last_position_ms, 0);
        assert!(s.restore_playback_on_launch);
        assert!(s.smooth_scrolling);
        assert!(s.gapless_playback);
    }
}
