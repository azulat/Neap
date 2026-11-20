//! Ultra-lightweight models for in-memory collection indexing and fast client-side searching.
//!
//! Designed to minimize heap allocations and memory footprint (< 1 MB for 5,000+ tracks)
//! by interning shared artist/album names via `Arc<str>` and pre-computing lowercase search keys.

use std::sync::Arc;

use super::track::{format_date_added, Album, Artist, AudioQuality, MediaMetadata, Track};

/// Ultra-compact track metadata representation for indexing and searching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactTrack {
    pub id: u64,
    pub title: Arc<str>,
    pub duration: u64,
    pub artist_id: Option<u64>,
    pub artist_name: Arc<str>,
    pub artists_display: Arc<str>,
    pub artists: Vec<(u64, Arc<str>)>,
    pub album_id: Option<u64>,
    pub album_title: Arc<str>,
    pub album_cover: Option<Arc<str>>,
    pub date_added: Option<Arc<str>>,
    pub audio_quality: Option<AudioQuality>,
    pub media_metadata: Option<MediaMetadata>,
    pub search_key: Arc<str>,
}

impl CompactTrack {
    #[inline]
    pub fn artist_name(&self) -> &str {
        &self.artist_name
    }

    #[inline]
    pub fn artists_display(&self) -> &str {
        &self.artists_display
    }

    #[inline]
    pub fn album_title(&self) -> &str {
        &self.album_title
    }

    pub fn formatted_date_added(&self) -> String {
        self.date_added
            .as_deref()
            .map(format_date_added)
            .unwrap_or_else(|| "-".to_string())
    }

    pub fn cover_url(&self, size: u32) -> Option<String> {
        self.album_cover.as_ref().map(|c| {
            format!(
                "https://resources.tidal.com/images/{}/{size}x{size}.jpg",
                c.replace('-', "/")
            )
        })
    }

    pub fn to_artist(&self) -> Option<Artist> {
        self.artist_id.map(|id| Artist {
            id,
            name: self.artist_name.to_string(),
            picture: None,
        })
    }

    pub fn all_artists(&self) -> Vec<Artist> {
        if !self.artists.is_empty() {
            self.artists
                .iter()
                .map(|(id, name)| Artist {
                    id: *id,
                    name: name.to_string(),
                    picture: None,
                })
                .collect()
        } else {
            self.to_artist().into_iter().collect()
        }
    }

    pub fn to_track(&self) -> Track {
        Track {
            id: self.id,
            title: self.title.to_string(),
            duration: self.duration,
            artist: self.to_artist(),
            artists: self.all_artists(),
            album: self.album_id.map(|id| Album {
                id,
                title: self.album_title.to_string(),
                cover: self.album_cover.as_ref().map(|c| c.to_string()),
                artist: None,
                artists: Vec::new(),
                release_date: None,
                number_of_tracks: None,
                duration: None,
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: Some("ALBUM".into()),
            }),
            track_number: None,
            volume_number: None,
            audio_quality: self.audio_quality,
            media_metadata: self.media_metadata.clone(),
            audio_modes: Vec::new(),
            explicit: false,
            replay_gain: None,
            date_added: self.date_added.as_ref().map(|d| d.to_string()),
        }
    }
}

/// Ultra-compact album metadata representation for indexing and searching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactAlbum {
    pub id: u64,
    pub title: Arc<str>,
    pub artist_id: Option<u64>,
    pub artist_name: Arc<str>,
    pub artists_display: Arc<str>,
    pub artists: Vec<(u64, Arc<str>)>,
    pub cover: Option<Arc<str>>,
    pub release_year: Option<Arc<str>>,
    pub search_key: Arc<str>,
}

impl CompactAlbum {
    #[inline]
    pub fn artist_name(&self) -> &str {
        &self.artist_name
    }

    #[inline]
    pub fn artists_display(&self) -> &str {
        &self.artists_display
    }

    #[inline]
    pub fn release_year(&self) -> &str {
        self.release_year.as_deref().unwrap_or("—")
    }

    pub fn cover_url(&self, size: u32) -> Option<String> {
        self.cover.as_ref().map(|c| {
            format!(
                "https://resources.tidal.com/images/{}/{size}x{size}.jpg",
                c.replace('-', "/")
            )
        })
    }

    pub fn to_artist(&self) -> Option<Artist> {
        self.artist_id.map(|id| Artist {
            id,
            name: self.artist_name.to_string(),
            picture: None,
        })
    }

    pub fn all_artists(&self) -> Vec<Artist> {
        if !self.artists.is_empty() {
            self.artists
                .iter()
                .map(|(id, name)| Artist {
                    id: *id,
                    name: name.to_string(),
                    picture: None,
                })
                .collect()
        } else {
            self.to_artist().into_iter().collect()
        }
    }

    pub fn to_album(&self) -> Album {
        Album {
            id: self.id,
            title: self.title.to_string(),
            cover: self.cover.as_ref().map(|c| c.to_string()),
            artist: self.to_artist(),
            artists: self.all_artists(),
            release_date: self.release_year.as_ref().map(|y| format!("{y}-01-01")),
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: Some("ALBUM".into()),
        }
    }
}

/// Ultra-compact artist metadata representation for indexing and searching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactArtist {
    pub id: u64,
    pub name: Arc<str>,
    pub picture: Option<Arc<str>>,
    pub search_key: Arc<str>,
}

impl CompactArtist {
    pub fn picture_url(&self, size: u32) -> Option<String> {
        self.picture.as_ref().map(|p| {
            format!(
                "https://resources.tidal.com/images/{}/{size}x{size}.jpg",
                p.replace('-', "/")
            )
        })
    }

    pub fn to_artist(&self) -> Artist {
        Artist {
            id: self.id,
            name: self.name.to_string(),
            picture: self.picture.as_ref().map(|p| p.to_string()),
        }
    }
}
