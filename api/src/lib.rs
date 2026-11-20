//! Neap API Crate
//!
//! Handles Tidal OAuth 2.0 authentication (Device Code Flow),
//! HTTP requests using pure Rustls, and data models.

pub mod auth;
pub mod client;
pub mod error;
pub mod models;

pub use auth::{
    AuthConfig, AuthSession, DeviceAuthPollStatus, DeviceAuthResponse, TokenResponse, UserInfo,
    ANDROID_AUTO_CLIENT_ID, ANDROID_AUTO_CLIENT_SECRET, ANDROID_TV_CLIENT_ID,
    ANDROID_TV_CLIENT_SECRET, FIRE_TV_CLIENT_ID, FIRE_TV_CLIENT_SECRET,
};
pub use client::TidalClient;
pub use error::ApiError;
pub use models::{
    format_date_added, format_duration_secs, sanitize_bio_markup, Album, AlbumTrackEntry,
    AlbumTracksResponse, Artist, ArtistAlbumsResponse, ArtistBio, ArtistTracksResponse,
    AudioQuality, BtsManifest, CompactAlbum, CompactArtist, CompactTrack, FavoriteAlbumItem,
    FavoriteAlbumsResponse, FavoriteArtistItem, FavoriteArtistsResponse, FavoriteTrackItem,
    FavoriteTracksResponse, Folder, FolderCollectionResponse, GlobalSearchResult, MediaMetadata,
    PaginatedPage, PlaybackInfo, PlaybackStream, Playlist, PlaylistCreator, PlaylistItem,
    RawFolderOrPlaylistItem, SearchResult, TidalQualityTier, Track, TrackSearchResult,
};
