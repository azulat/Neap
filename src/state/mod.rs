//! Application state machines and models.

pub mod auth;
pub mod catalog;
pub mod playback;
pub mod queue;

pub use auth::AuthState;
pub use catalog::{
    AlbumSortColumn, CatalogState, CollectionTab, DiscographyFilter, DisplayAlbum, DisplayArtist,
    DisplayTrack, NavTab, NavigationHistory, PlaylistSortColumn, SearchItem, SearchState,
    SearchTab, SettingsTab, SortDirection, TrackSortColumn, ViewRoute, MAX_CACHED_COVERS,
    PAGE_SIZE,
};
pub use playback::PlaybackState;
pub use queue::{PlaybackQueue, RepeatMode};
