use crate::error::ApiError;
use base64::prelude::*;
use serde::{Deserialize, Serialize};

use super::playlist::Playlist;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AudioQuality {
    Low,
    High,
    #[default]
    Lossless,
    HiResLossless,
}

impl AudioQuality {
    pub fn api_str(&self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::High => "HIGH",
            Self::Lossless => "LOSSLESS",
            Self::HiResLossless => "HI_RES_LOSSLESS",
        }
    }
}

impl std::fmt::Display for AudioQuality {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Low => write!(f, "Low"),
            Self::High => write!(f, "High"),
            Self::Lossless => write!(f, "Lossless"),
            Self::HiResLossless => write!(f, "Hi-Res"),
        }
    }
}

/// Tidal's official user-facing quality tiers (Low, High, Max).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TidalQualityTier {
    Low,
    #[default]
    High,
    Max,
}

impl TidalQualityTier {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::High => "High",
            Self::Max => "Max",
        }
    }

    pub fn to_api_quality(&self) -> AudioQuality {
        match self {
            Self::Low => AudioQuality::High,
            Self::High => AudioQuality::Lossless,
            Self::Max => AudioQuality::HiResLossless,
        }
    }

    pub fn from_api_quality(q: AudioQuality) -> Self {
        match q {
            AudioQuality::Low | AudioQuality::High => Self::Low,
            AudioQuality::Lossless => Self::High,
            AudioQuality::HiResLossless => Self::Max,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub picture: Option<String>,
}

impl Artist {
    pub fn picture_url(&self, size: u32) -> Option<String> {
        self.picture.as_ref().map(|p| {
            format!(
                "https://resources.tidal.com/images/{}/{size}x{size}.jpg",
                p.replace('-', "/")
            )
        })
    }
}

fn join_artists_display(primary: Option<&Artist>, list: &[Artist]) -> String {
    let names: Vec<&str> = list
        .iter()
        .map(|a| a.name.as_str())
        .filter(|n| !n.is_empty())
        .collect();
    if !names.is_empty() {
        names.join(", ")
    } else if let Some(a) = primary {
        if !a.name.is_empty() {
            a.name.clone()
        } else {
            "Unknown Artist".to_string()
        }
    } else {
        "Unknown Artist".to_string()
    }
}

fn collect_all_artists(primary: Option<&Artist>, list: &[Artist]) -> Vec<Artist> {
    if !list.is_empty() {
        list.to_vec()
    } else {
        primary.cloned().into_iter().collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub artist: Option<Artist>,
    #[serde(default)]
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub number_of_tracks: Option<u32>,
    #[serde(default)]
    pub duration: Option<u64>,
    #[serde(default)]
    pub audio_quality: Option<AudioQuality>,
    #[serde(default)]
    pub media_metadata: Option<MediaMetadata>,
    #[serde(default)]
    pub explicit: bool,
    #[serde(rename = "type", default)]
    pub album_type: Option<String>,
}

impl Album {
    pub fn release_type(&self) -> &str {
        self.album_type.as_deref().unwrap_or("ALBUM")
    }

    pub fn cover_url(&self, size: u32) -> Option<String> {
        self.cover.as_ref().map(|c| {
            format!(
                "https://resources.tidal.com/images/{}/{size}x{size}.jpg",
                c.replace('-', "/")
            )
        })
    }

    pub fn artist_name(&self) -> &str {
        if let Some(ref a) = self.artist {
            &a.name
        } else if let Some(first) = self.artists.first() {
            &first.name
        } else {
            "Unknown Artist"
        }
    }

    /// Formats all credited artists joined by `, `, falling back to [`Self::artist_name`].
    pub fn artists_display(&self) -> String {
        join_artists_display(self.artist.as_ref(), &self.artists)
    }

    /// Returns all credited artists in order, falling back to `self.artist` when `artists` is empty.
    pub fn all_artists(&self) -> Vec<Artist> {
        collect_all_artists(self.artist.as_ref(), &self.artists)
    }

    /// Extracts the 4-digit release year ("YYYY") from ISO date "YYYY-MM-DD".
    pub fn release_year(&self) -> &str {
        self.release_date
            .as_deref()
            .and_then(|d| d.get(0..4))
            .unwrap_or("—")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MediaMetadata {
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: u64,
    pub title: String,
    pub duration: u64,
    #[serde(default)]
    pub artist: Option<Artist>,
    #[serde(default)]
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub album: Option<Album>,
    #[serde(default)]
    pub track_number: Option<u32>,
    #[serde(default)]
    pub volume_number: Option<u32>,
    #[serde(default)]
    pub audio_quality: Option<AudioQuality>,
    #[serde(default)]
    pub media_metadata: Option<MediaMetadata>,
    #[serde(default)]
    pub audio_modes: Vec<String>,
    #[serde(default)]
    pub explicit: bool,
    #[serde(default)]
    pub replay_gain: Option<f32>,
    #[serde(default)]
    pub date_added: Option<String>,
}

impl Track {
    pub fn artist_name(&self) -> &str {
        if let Some(ref a) = self.artist {
            &a.name
        } else if let Some(first) = self.artists.first() {
            &first.name
        } else {
            "Unknown Artist"
        }
    }

    /// Formats all credited artists joined by `, `, falling back to [`Self::artist_name`].
    pub fn artists_display(&self) -> String {
        join_artists_display(self.artist.as_ref(), &self.artists)
    }

    /// Returns all credited artists in order, falling back to `self.artist` when `artists` is empty.
    pub fn all_artists(&self) -> Vec<Artist> {
        collect_all_artists(self.artist.as_ref(), &self.artists)
    }

    pub fn album_title(&self) -> &str {
        self.album
            .as_ref()
            .map(|a| a.title.as_str())
            .unwrap_or("Unknown Album")
    }

    pub fn cover_url(&self, size: u32) -> Option<String> {
        self.album.as_ref().and_then(|a| a.cover_url(size))
    }

    /// Check if the track supports Hi-Res Lossless (24-bit FLAC).
    pub fn supports_hi_res(&self) -> bool {
        self.audio_quality == Some(AudioQuality::HiResLossless)
            || self.media_metadata.as_ref().is_some_and(|m| {
                m.tags
                    .iter()
                    .any(|t| t == "HIRES_LOSSLESS" || t == "HI_RES_LOSSLESS")
            })
    }

    /// Check if the track supports Lossless (16-bit FLAC).
    pub fn supports_lossless(&self) -> bool {
        self.supports_hi_res()
            || self.audio_quality == Some(AudioQuality::Lossless)
            || self
                .media_metadata
                .as_ref()
                .is_some_and(|m| m.tags.iter().any(|t| t == "LOSSLESS"))
    }

    /// Returns the audio qualities supported by this track.
    /// Every Tidal track supports Low (96k AAC) and High (320k AAC).
    /// Lossless (16-bit FLAC) is available if audio_quality >= Lossless or tags contain "LOSSLESS".
    /// HiResLossless (24-bit FLAC) is available if audio_quality == HiResLossless or tags contain "HIRES_LOSSLESS".
    pub fn available_qualities(&self) -> Vec<AudioQuality> {
        let mut qualities = vec![AudioQuality::Low, AudioQuality::High];
        if self.supports_lossless() {
            qualities.push(AudioQuality::Lossless);
        }
        if self.supports_hi_res() {
            qualities.push(AudioQuality::HiResLossless);
        }
        qualities
    }

    /// Returns the maximum available quality for this track.
    pub fn max_quality(&self) -> AudioQuality {
        self.available_qualities()
            .last()
            .copied()
            .unwrap_or(AudioQuality::Lossless)
    }

    /// Returns the Tidal user quality tiers (Low, High, Max) supported by this track.
    pub fn available_quality_tiers(&self) -> Vec<TidalQualityTier> {
        let mut tiers = vec![TidalQualityTier::Low];
        if self.supports_lossless()
            || (self.audio_quality.is_none() && self.media_metadata.is_none())
        {
            tiers.push(TidalQualityTier::High);
        }
        if self.supports_hi_res() {
            tiers.push(TidalQualityTier::Max);
        }
        tiers
    }

    /// Returns the highest available Tidal quality tier for this track.
    pub fn max_quality_tier(&self) -> TidalQualityTier {
        self.available_quality_tiers()
            .last()
            .copied()
            .unwrap_or(TidalQualityTier::High)
    }

    /// Returns the track duration formatted as "MM:SS".
    pub fn formatted_duration(&self) -> String {
        format_duration_secs(self.duration)
    }

    /// Returns the date added formatted as "Mmm D, YYYY" (e.g. "Oct 15, 2024") or "—".
    pub fn formatted_date_added(&self) -> String {
        self.date_added
            .as_deref()
            .map(format_date_added)
            .unwrap_or_else(|| "—".to_string())
    }
}

/// Helper to format a duration in seconds into "MM:SS".
pub fn format_duration_secs(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Helper to format an ISO-8601 timestamp (e.g. "2024-10-15T14:32:00.000+0000") into "{Month} {Day}, {Year}".
pub fn format_date_added(iso_str: &str) -> String {
    if iso_str.len() >= 10 {
        let year = &iso_str[0..4];
        let month_str = &iso_str[5..7];
        let day_str = &iso_str[8..10];

        let month_name = match month_str {
            "01" => "Jan",
            "02" => "Feb",
            "03" => "Mar",
            "04" => "Apr",
            "05" => "May",
            "06" => "Jun",
            "07" => "Jul",
            "08" => "Aug",
            "09" => "Sep",
            "10" => "Oct",
            "11" => "Nov",
            "12" => "Dec",
            _ => "",
        };

        if !month_name.is_empty() {
            let day: u32 = day_str.parse().unwrap_or(0);
            if (1..=31).contains(&day) {
                return format!("{month_name} {day}, {year}");
            }
        }
    }
    "—".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PaginatedPage<T> {
    pub items: Vec<T>,
    pub offset: u32,
    pub limit: u32,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult<T> {
    #[serde(default)]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub total_number_of_items: u64,
    #[serde(default = "Vec::new")]
    pub items: Vec<T>,
}

impl<T> Default for SearchResult<T> {
    fn default() -> Self {
        Self {
            limit: 0,
            offset: 0,
            total_number_of_items: 0,
            items: Vec::new(),
        }
    }
}

pub type TrackSearchResult = SearchResult<Track>;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSearchResult {
    pub artists: Option<SearchResult<Artist>>,
    pub albums: Option<SearchResult<Album>>,
    pub playlists: Option<SearchResult<Playlist>>,
    pub tracks: Option<SearchResult<Track>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteTrackItem {
    pub created: String,
    pub item: Track,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteTracksResponse {
    pub limit: u32,
    pub offset: u32,
    pub total_number_of_items: u64,
    #[serde(default)]
    pub items: Vec<FavoriteTrackItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteAlbumItem {
    pub created: String,
    pub item: Album,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteAlbumsResponse {
    pub limit: u32,
    pub offset: u32,
    pub total_number_of_items: u64,
    #[serde(default)]
    pub items: Vec<FavoriteAlbumItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteArtistItem {
    pub created: String,
    pub item: Artist,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteArtistsResponse {
    pub limit: u32,
    pub offset: u32,
    pub total_number_of_items: u64,
    #[serde(default)]
    pub items: Vec<FavoriteArtistItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistBio {
    pub source: Option<String>,
    pub last_updated: Option<String>,
    pub text: Option<String>,
    pub summary: Option<String>,
}

/// Helper to sanitize Tidal biography text markup by stripping `[wimpLink...]...[/wimpLink]` tags.
pub fn sanitize_bio_markup(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        if c == '[' {
            in_tag = true;
        } else if c == ']' {
            in_tag = false;
        } else if !in_tag {
            clean.push(c);
        }
    }
    clean
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistTracksResponse {
    pub limit: u32,
    pub offset: u32,
    pub total_number_of_items: u64,
    #[serde(default)]
    pub items: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistAlbumsResponse {
    pub limit: u32,
    pub offset: u32,
    pub total_number_of_items: u64,
    #[serde(default)]
    pub items: Vec<Album>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AlbumTrackEntry {
    Wrapped { item: Track },
    Direct(Track),
}

impl AlbumTrackEntry {
    pub fn into_track(self) -> Track {
        match self {
            Self::Wrapped { item } => item,
            Self::Direct(track) => track,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumTracksResponse {
    pub limit: u32,
    pub offset: u32,
    pub total_number_of_items: u64,
    #[serde(default)]
    pub items: Vec<AlbumTrackEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackInfo {
    pub track_id: u64,
    #[serde(default)]
    pub asset_presentation: Option<String>,
    #[serde(default)]
    pub audio_mode: Option<String>,
    #[serde(default)]
    pub audio_quality: Option<AudioQuality>,
    pub manifest_mime_type: String,
    pub manifest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BtsManifest {
    pub mime_type: String,
    #[serde(default)]
    pub codecs: String,
    #[serde(default)]
    pub encryption_type: Option<String>,
    #[serde(default)]
    pub urls: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum PlaybackStream {
    Direct { url: String, codec: String },
    Dash { manifest_xml: String },
}

impl PlaybackInfo {
    /// Decode the base64 manifest and extract stream information.
    pub fn decode_stream(&self) -> Result<PlaybackStream, ApiError> {
        let decoded_bytes =
            BASE64_STANDARD
                .decode(&self.manifest)
                .map_err(|e| ApiError::UnexpectedResponse {
                    status: 200,
                    body: format!("Invalid base64 manifest: {e}"),
                })?;

        let manifest_str =
            String::from_utf8(decoded_bytes).map_err(|e| ApiError::UnexpectedResponse {
                status: 200,
                body: format!("Invalid UTF-8 manifest string: {e}"),
            })?;

        if self.manifest_mime_type == "application/vnd.tidal.bts" {
            let bts: BtsManifest = serde_json::from_str(&manifest_str)?;
            let url = bts
                .urls
                .into_iter()
                .next()
                .ok_or_else(|| ApiError::UnexpectedResponse {
                    status: 200,
                    body: "BTS manifest contained no URLs".into(),
                })?;
            Ok(PlaybackStream::Direct {
                url,
                codec: bts.codecs,
            })
        } else if self.manifest_mime_type == "application/dash+xml" {
            Ok(PlaybackStream::Dash {
                manifest_xml: manifest_str,
            })
        } else {
            if let Ok(bts) = serde_json::from_str::<BtsManifest>(&manifest_str) {
                if let Some(url) = bts.urls.into_iter().next() {
                    return Ok(PlaybackStream::Direct {
                        url,
                        codec: bts.codecs,
                    });
                }
            }
            Err(ApiError::UnexpectedResponse {
                status: 200,
                body: format!(
                    "Unsupported manifest MIME type: {}",
                    self.manifest_mime_type
                ),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_album_deserialization_and_helpers() {
        let json = r#"{
            "id": 12345,
            "title": "Dirty",
            "cover": "abc-123-def",
            "releaseDate": "1992-07-21",
            "numberOfTracks": 16,
            "type": "ALBUM",
            "artist": {
                "id": 999,
                "name": "Sonic Youth"
            }
        }"#;

        let album: Album = serde_json::from_str(json).expect("Album deserialization failed");
        assert_eq!(album.id, 12345);
        assert_eq!(album.title, "Dirty");
        assert_eq!(album.artist_name(), "Sonic Youth");
        assert_eq!(album.release_year(), "1992");
        assert_eq!(album.album_type.as_deref(), Some("ALBUM"));
        assert_eq!(album.release_type(), "ALBUM");
        assert_eq!(
            album.cover_url(320).unwrap(),
            "https://resources.tidal.com/images/abc/123/def/320x320.jpg"
        );
    }

    #[test]
    fn test_favorite_albums_response_deserialization() {
        let json = r#"{
            "limit": 10,
            "offset": 0,
            "totalNumberOfItems": 1,
            "items": [
                {
                    "created": "2024-01-01T00:00:00Z",
                    "item": {
                        "id": 12345,
                        "title": "Dirty",
                        "cover": "abc-123-def",
                        "releaseDate": "1992-07-21"
                    }
                }
            ]
        }"#;

        let res: FavoriteAlbumsResponse =
            serde_json::from_str(json).expect("FavoriteAlbumsResponse deserialization failed");
        assert_eq!(res.items.len(), 1);
        assert_eq!(res.items[0].item.title, "Dirty");
    }

    #[test]
    fn test_favorite_artists_response_and_picture_url() {
        let json = r#"{
            "limit": 10,
            "offset": 0,
            "totalNumberOfItems": 1,
            "items": [
                {
                    "created": "2024-01-01T00:00:00Z",
                    "item": {
                        "id": 14785,
                        "name": "Radiohead",
                        "picture": "0491c8eb-c16f-409c-915d-36a79d9e6384"
                    }
                }
            ]
        }"#;

        let res: FavoriteArtistsResponse =
            serde_json::from_str(json).expect("FavoriteArtistsResponse deserialization failed");
        assert_eq!(res.items.len(), 1);
        assert_eq!(res.items[0].item.name, "Radiohead");
        assert_eq!(
            res.items[0].item.picture_url(320).unwrap(),
            "https://resources.tidal.com/images/0491c8eb/c16f/409c/915d/36a79d9e6384/320x320.jpg"
        );
    }

    #[test]
    fn test_sanitize_bio_markup() {
        let raw =
            "Formed in Oxford, [wimpLink artistId=\"14785\"]Radiohead[/wimpLink] became famous.";
        assert_eq!(
            sanitize_bio_markup(raw),
            "Formed in Oxford, Radiohead became famous."
        );
    }

    #[test]
    fn test_format_date_added() {
        assert_eq!(
            format_date_added("2024-10-15T14:32:00.000+0000"),
            "Oct 15, 2024"
        );
        assert_eq!(format_date_added("2024-10-15T14:32:00Z"), "Oct 15, 2024");
        assert_eq!(format_date_added("2023-01-05T08:00:00Z"), "Jan 5, 2023");
        assert_eq!(format_date_added("2022-12-31"), "Dec 31, 2022");
        assert_eq!(format_date_added(""), "—");
        assert_eq!(format_date_added("invalid"), "—");
    }

    #[test]
    fn test_track_date_added_methods() {
        let mut track = Track {
            id: 1,
            title: "Test".into(),
            duration: 180,
            artist: None,
            artists: vec![],
            album: None,
            track_number: None,
            volume_number: None,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            explicit: false,
            replay_gain: None,
            date_added: None,
        };

        assert_eq!(track.formatted_date_added(), "—");

        track.date_added = Some("2024-10-15T14:32:00.000+0000".into());
        assert_eq!(track.formatted_date_added(), "Oct 15, 2024");
    }

    #[test]
    fn test_track_volume_and_track_number_deserialization() {
        let json = r#"{
            "id": 98765,
            "title": "Daydream Nation",
            "duration": 420,
            "trackNumber": 3,
            "volumeNumber": 2
        }"#;

        let track: Track = serde_json::from_str(json).expect("Track deserialization failed");
        assert_eq!(track.id, 98765);
        assert_eq!(track.title, "Daydream Nation");
        assert_eq!(track.track_number, Some(3));
        assert_eq!(track.volume_number, Some(2));
    }

    #[test]
    fn test_artist_discography_foreign_artist_exclusion() {
        let tool_artist_id = 999;
        let silby_artist_id = 888;

        let tool_album = Album {
            id: 1,
            title: "Lateralus".into(),
            cover: None,
            artist: Some(Artist {
                id: tool_artist_id,
                name: "TOOL".into(),
                picture: None,
            }),
            artists: vec![],
            release_date: Some("2001-05-15".into()),
            number_of_tracks: Some(13),
            duration: Some(4700),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: Some("ALBUM".into()),
        };

        let foreign_silby_single = Album {
            id: 2,
            title: "slowdivefromthe35thfloor".into(),
            cover: None,
            artist: Some(Artist {
                id: silby_artist_id,
                name: "Silby".into(),
                picture: None,
            }),
            artists: vec![],
            release_date: Some("2024-07-10".into()),
            number_of_tracks: Some(1),
            duration: Some(210),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: Some("SINGLE".into()),
        };

        let collab_album = Album {
            id: 3,
            title: "Collab Project".into(),
            cover: None,
            artist: None,
            artists: vec![
                Artist {
                    id: tool_artist_id,
                    name: "TOOL".into(),
                    picture: None,
                },
                Artist {
                    id: 777,
                    name: "Other Band".into(),
                    picture: None,
                },
            ],
            release_date: Some("2020-01-01".into()),
            number_of_tracks: Some(5),
            duration: Some(1500),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: Some("EP".into()),
        };

        let mut albums = vec![tool_album, foreign_silby_single, collab_album];

        // Apply same retention filter as get_artist_albums
        albums.retain(|album| {
            if album.artist.is_some() || !album.artists.is_empty() {
                album.artist.as_ref().map(|a| a.id) == Some(tool_artist_id)
                    || album.artists.iter().any(|a| a.id == tool_artist_id)
            } else {
                true
            }
        });

        // Verify foreign Silby album is excluded, but TOOL and Collab are retained
        assert_eq!(albums.len(), 2);
        assert_eq!(albums[0].title, "Lateralus");
        assert_eq!(albums[1].title, "Collab Project");
    }

    #[test]
    fn test_search_results_deserialization() {
        let json = r#"{
            "artists": {
                "limit": 10,
                "offset": 0,
                "totalNumberOfItems": 1,
                "items": [{ "id": 1, "name": "Radiohead" }]
            },
            "albums": {
                "limit": 10,
                "offset": 0,
                "totalNumberOfItems": 1,
                "items": [{ "id": 101, "title": "OK Computer" }]
            },
            "tracks": {
                "limit": 10,
                "offset": 0,
                "totalNumberOfItems": 1,
                "items": [{ "id": 1001, "title": "Karma Police", "duration": 261 }]
            },
            "playlists": {
                "limit": 10,
                "offset": 0,
                "totalNumberOfItems": 1,
                "items": [{ "uuid": "pl-1", "title": "Best of Radiohead" }]
            }
        }"#;

        let global: GlobalSearchResult =
            serde_json::from_str(json).expect("GlobalSearchResult should deserialize");
        assert_eq!(global.artists.unwrap().items[0].name, "Radiohead");
        assert_eq!(global.albums.unwrap().items[0].title, "OK Computer");
        assert_eq!(global.tracks.unwrap().items[0].title, "Karma Police");
        assert_eq!(
            global.playlists.unwrap().items[0].title,
            "Best of Radiohead"
        );
    }

    #[test]
    fn test_artists_display_joins_multiple_artists() {
        let a1 = Artist {
            id: 1,
            name: "Daft Punk".into(),
            picture: None,
        };
        let a2 = Artist {
            id: 2,
            name: "Pharrell Williams".into(),
            picture: None,
        };
        let track = Track {
            id: 10,
            title: "Get Lucky".into(),
            duration: 248,
            artist: Some(a1.clone()),
            artists: vec![a1.clone(), a2.clone()],
            ..Default::default()
        };
        assert_eq!(track.artists_display(), "Daft Punk, Pharrell Williams");

        let single_album = Album {
            id: 20,
            title: "Discovery".into(),
            cover: None,
            artist: Some(a1),
            artists: vec![],
            release_date: Some("2001-03-12".into()),
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };
        assert_eq!(single_album.artists_display(), "Daft Punk");
    }

    #[test]
    fn test_quality_labels_avoid_all_caps() {
        assert_eq!(TidalQualityTier::Low.label(), "Low");
        assert_eq!(TidalQualityTier::High.label(), "High");
        assert_eq!(TidalQualityTier::Max.label(), "Max");

        assert_eq!(AudioQuality::Low.to_string(), "Low");
        assert_eq!(AudioQuality::High.to_string(), "High");
        assert_eq!(AudioQuality::Lossless.to_string(), "Lossless");
        assert_eq!(AudioQuality::HiResLossless.to_string(), "Hi-Res");
    }
}
