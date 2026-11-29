//! Application UI messages and events.

use api::{
    Album, Artist, AuthSession, CompactAlbum, CompactArtist, CompactTrack, DeviceAuthPollStatus,
    DeviceAuthResponse, Folder, PaginatedPage, Playlist, PlaylistItem, Track,
};
use audio::AudioEvent;
use std::collections::HashSet;
use std::time::Duration;

use crate::platform::OsMediaCommand;
use crate::state::catalog::PlaylistAddTarget;
use crate::state::{
    AlbumSortColumn, CollectionTab, DiscographyFilter, NavTab, PlaylistSortColumn, QueueSection,
    SearchTab, SettingsTab, TrackSortColumn,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    TogglePlayPause,
    ToggleMute,
    SeekBackward,
    SeekForward,
    PreviousTrack,
    NextTrack,
    Stop,
    VolumeUp,
    VolumeDown,
    FocusSearch,
    NavigateBack,
    NavigateForward,
}

pub type SearchIndexPayload = (Vec<CompactTrack>, Vec<CompactAlbum>, Vec<CompactArtist>);

#[derive(Debug, Clone)]
pub enum SearchResultsPayload {
    All(api::GlobalSearchResult),
    Tracks(api::SearchResult<api::Track>),
    Albums(api::SearchResult<api::Album>),
    Artists(api::SearchResult<api::Artist>),
    Playlists(api::SearchResult<api::Playlist>),
}

#[derive(Debug, Clone)]
pub enum CoverLoadOutcome {
    Loaded(u32, u32, Vec<u8>),
    Cancelled,
    Failed,
}

#[derive(Debug, Clone)]
pub enum AddToPlaylistOutcome {
    Added,
    Duplicate,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum Message {
    // Auth & Session
    CheckSavedSession,
    SessionLoaded(Result<Option<AuthSession>, String>),
    StartDeviceAuth,
    DeviceAuthReceived(Result<DeviceAuthResponse, String>),
    PollTick,
    PollResult(Result<DeviceAuthPollStatus, String>),
    OpenBrowser(String),
    CopyCode(String),
    Logout,

    // Navigation
    SelectTab(NavTab),
    SelectCollectionTab(CollectionTab),
    SelectSettingsTab(SettingsTab),
    OpenAccountSettings,
    NavigateBack,
    NavigateForward,

    // Settings
    SetQualityTier(api::TidalQualityTier),
    ToggleGaplessPlayback,
    ToggleRestorePlaybackOnLaunch,
    ToggleSmoothScrolling,
    SelectAudioOutputDevice(Option<String>),
    ClearImageCache,
    ResetWindowGeometry,

    // Catalog & Tracks
    LoadFavorites,
    FavoritesLoaded(Result<PaginatedPage<Track>, String>),
    AllTracksLoaded(Result<Vec<Track>, String>),
    LoadMoreFavorites,
    MoreFavoritesLoaded(Result<PaginatedPage<Track>, String>),
    TracksScrolled(iced::widget::scrollable::Viewport),
    TrackSearchInputChanged(String),
    ClearTrackSearch,
    PlayTrack(Track),
    SortTracks(TrackSortColumn),
    ToggleFavoriteTrack(u64),
    FavoriteTrackToggled {
        track_id: u64,
        is_liked: bool,
        result: Result<(), String>,
    },

    // Track & Album Context Menus & Playlist Additions
    OpenTrackContextMenu {
        track: Track,
        position: iced::Point,
    },
    OpenPlaybackTrackMenu {
        track: Track,
        position: iced::Point,
    },
    OpenAlbumMoreMenu {
        album: Album,
        position: iced::Point,
    },
    CloseTrackContextMenu,
    TrackContextMenuPlayNext(Track),
    TrackContextMenuAddToQueue(Track),
    TrackContextMenuToggleCollection(Track),
    TrackContextMenuGoToAlbum(Track),
    TrackContextMenuGoToArtist(Track),
    AlbumMoreMenuPlayNow(Album),
    AlbumMoreMenuPlayNext(Album),
    AlbumMoreMenuAddToQueue(Album),
    AlbumMoreMenuToggleCollection(u64),
    AlbumMoreMenuGoToArtist(Artist),
    LoadUserPlaylists,
    UserPlaylistsLoaded(Result<Vec<Playlist>, String>),
    SetAddToPlaylistSubmenuOpen(bool),
    ToggleAddToPlaylistSubmenu,
    OpenAllPlaylistsModal(PlaylistAddTarget),
    CloseAllPlaylistsModal,
    AllPlaylistsModalSearchChanged(String),
    PromptCreatePlaylistWithTarget(PlaylistAddTarget),
    AddTracksToPlaylist {
        playlist_uuid: String,
        playlist_title: String,
        track_ids: Vec<u64>,
        allow_duplicates: bool,
    },
    TracksAddedToPlaylist {
        playlist_uuid: String,
        playlist_title: String,
        track_ids: Vec<u64>,
        outcome: AddToPlaylistOutcome,
    },
    ConfirmAddDuplicateTrack,
    CloseDuplicateTrackModal,
    ClearPlaylistActionFeedback(u64),

    // Search Index
    BuildSearchIndex,
    SearchIndexBuilt(Result<SearchIndexPayload, String>),

    // Favorite IDs Synchronization
    SyncFavoriteTrackIds,
    FavoriteTrackIdsLoaded(Result<HashSet<u64>, String>),
    SyncFavoriteAlbumIds,
    FavoriteAlbumIdsLoaded(Result<HashSet<u64>, String>),

    // Albums
    LoadAlbums,
    AlbumsLoaded(Result<PaginatedPage<Album>, String>),
    AllAlbumsLoaded(Result<Vec<Album>, String>),
    LoadMoreAlbums,
    MoreAlbumsLoaded(Result<PaginatedPage<Album>, String>),
    AlbumsScrolled(iced::widget::scrollable::Viewport),
    AlbumsScrollDebounceTick(u64),
    AlbumSearchInputChanged(String),
    ClearAlbumSearch,
    ToggleAlbumSortMenu,
    CloseAlbumSortMenu,
    SelectAlbumSort(AlbumSortColumn),
    SelectAlbum(Album),
    CloseAlbumDetail,
    AlbumLoaded {
        album_id: u64,
        result: Result<Album, String>,
    },
    AlbumTracksLoaded {
        album_id: u64,
        result: Result<Vec<Track>, String>,
    },
    AlbumCoverLoaded {
        album_id: u64,
        requested_size: u32,
        outcome: CoverLoadOutcome,
    },
    PlayAlbum(Album),
    AlbumTracksLoadedForPlay {
        album_id: u64,
        result: Result<Vec<Track>, String>,
    },
    ShuffleAlbum(Album),
    AlbumTracksLoadedForShuffle {
        album_id: u64,
        result: Result<Vec<Track>, String>,
    },
    SortAlbumTracks(TrackSortColumn),
    ToggleFavoriteAlbum(u64),
    FavoriteAlbumToggled {
        album_id: u64,
        is_liked: bool,
        result: Result<(), String>,
    },

    // Artists
    LoadArtists,
    ArtistsLoaded(Result<PaginatedPage<Artist>, String>),
    AllArtistsLoaded(Result<Vec<Artist>, String>),
    LoadMoreArtists,
    MoreArtistsLoaded(Result<PaginatedPage<Artist>, String>),
    ArtistsScrolled(iced::widget::scrollable::Viewport),
    ArtistsScrollDebounceTick(u64),
    ArtistSearchInputChanged(String),
    ClearArtistSearch,
    SelectArtist(Artist),
    CloseArtistDetail,
    ToggleArtistTopTracksExpanded,
    SelectDiscographyFilter(DiscographyFilter),
    ArtistProfileLoaded {
        artist_id: u64,
        bio: Result<Option<String>, String>,
        top_tracks: Result<Vec<Track>, String>,
        albums: Result<Vec<Album>, String>,
    },
    ArtistCoverLoaded {
        artist_id: u64,
        outcome: CoverLoadOutcome,
    },

    // Playlists & Folders
    LoadPlaylists,
    PlaylistsLoaded(Result<Vec<PlaylistItem>, String>),
    SelectPlaylist(Playlist),
    ClosePlaylistDetail,
    SelectFolder(Folder),
    CloseFolderDetail,
    FolderItemsLoaded {
        folder_id: String,
        result: Result<Vec<PlaylistItem>, String>,
    },
    PlaylistTracksLoaded {
        playlist_uuid: String,
        result: Result<Vec<Track>, String>,
    },
    PlaylistTracksLoadedForPlay {
        playlist_uuid: String,
        result: Result<Vec<Track>, String>,
    },
    PlaylistTracksLoadedForShuffle {
        playlist_uuid: String,
        result: Result<Vec<Track>, String>,
    },
    PlaylistTracksLoadedForQueue {
        playlist_uuid: String,
        result: Result<Vec<Track>, String>,
    },
    PlayPlaylist(Playlist),
    ShufflePlaylist(Playlist),
    PlaylistAddToQueue(Playlist),
    PlayPlaylistTrack {
        playlist: Box<Playlist>,
        track: Track,
        index: usize,
    },
    PlaylistCardHovered(Option<String>),
    PlaylistsScrolled(iced::widget::scrollable::Viewport),
    PlaylistsScrollDebounceTick(u64),
    PlaylistSearchInputChanged(String),
    ClearPlaylistSearch,
    PlaylistTrackSearchInputChanged(String),
    ClearPlaylistTrackSearch,
    SortPlaylistTracks(TrackSortColumn),
    TogglePlaylistSortMenu,
    ClosePlaylistSortMenu,
    SelectPlaylistSort(PlaylistSortColumn),
    ToggleNewMenu,
    CloseNewMenu,
    PromptCreatePlaylist,
    PromptCreateFolder,
    CloseCreateModal,
    CreatePlaylistSubmitted,
    CreateFolderSubmitted,
    PlaylistCreated {
        pending_target: Option<PlaylistAddTarget>,
        result: Result<Playlist, String>,
    },
    FolderCreated(Result<(), String>),
    NewPlaylistTitleChanged(String),
    NewPlaylistDescriptionChanged(String),
    NewFolderNameChanged(String),
    PlaylistCoverLoaded {
        playlist_uuid: String,
        outcome: CoverLoadOutcome,
    },

    // Global Catalog Search
    SearchInputChanged(String),
    SearchSubmit,
    SearchClear,
    SearchSelectTab(SearchTab),
    SearchDebounceTick(u64),
    SearchResultsLoaded {
        request_id: u64,
        append: bool,
        result: Result<SearchResultsPayload, String>,
    },
    SearchScrolled(iced::widget::scrollable::Viewport),
    SearchScrollDebounceTick(u64),

    // Hover Preview Covers (Track Tables)
    HoverAlbumPreview {
        album_id: u64,
        cover_url: String,
    },
    HoverArtistPreview {
        artist_id: u64,
        picture_url: Option<String>,
    },
    HoverAlbumCoverLoaded {
        album_id: u64,
        outcome: CoverLoadOutcome,
    },
    HoverArtistCoverLoaded {
        artist_id: u64,
        outcome: CoverLoadOutcome,
    },

    // Window & Viewport
    WindowResized(f32, f32),
    WindowMoved(i32, i32),
    WindowCloseRequested,

    // Transport & Playback Controls
    TogglePlayPause,
    ToggleShuffle,
    ToggleRepeat,
    ToggleMute,
    Seek(Duration),
    SeekPreview(Duration),
    SeekRelease,
    SetVolume(f32),
    NextTrack,
    PreviousTrack,
    ToggleQuality,
    StreamSwapped(Result<(), String>),
    StreamUrlResolved {
        track: Track,
        generation: u64,
        start_position: Option<Duration>,
        result: Result<String, String>,
    },
    PreloadUrlResolved {
        track: Track,
        generation: u64,
        quality: api::TidalQualityTier,
        is_repeat_once: bool,
        result: Result<String, String>,
    },
    PreloadCoverLoaded {
        track_id: u64,
        generation: u64,
        decoded: Option<(u32, u32, Vec<u8>)>,
    },
    CoverImageLoaded {
        track_id: u64,
        decoded: Option<(u32, u32, Vec<u8>)>,
    },

    // Audio Engine Events
    AudioEventReceived(AudioEvent),

    // Playback Queue View & Reordering
    ToggleQueueView,
    QueueScrolled(iced::widget::scrollable::Viewport),
    QueuePlayItem {
        section: QueueSection,
        index: usize,
    },
    QueueRemoveItem {
        section: QueueSection,
        index: usize,
    },
    QueueClearManual,
    QueueClearUpcoming,
    QueueDragStart {
        section: QueueSection,
        index: usize,
        start_y: f32,
        current_y: f32,
    },
    QueueDragMoved(f32),
    QueueDragAutoScroll(f32),
    QueueDragEnd,
    QueueDragCancel,

    // Global Keyboard Shortcuts & OS Media Controls
    WindowHandleReady(Option<isize>),
    ShortcutTriggered(ShortcutAction),
    OsMediaCommand(OsMediaCommand),
}
