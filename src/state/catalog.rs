//! Catalog navigation and content state.

use api::{
    Album, Artist, CompactAlbum, CompactArtist, CompactTrack, Folder, PaginatedPage, Playlist,
    PlaylistItem, Track,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, RwLock};

pub const PAGE_SIZE: u32 = 30;
pub const SEARCH_PAGE_SIZE: u32 = 50;
pub const MAX_CACHED_COVERS: usize = 30;
pub const MAX_HOVER_CACHED_COVERS: usize = 24;
pub const ALBUM_THUMB_COVER_SIZE: u32 = 160;
pub const ALBUM_GRID_COVER_SIZE: u32 = 640;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackSortColumn {
    Title,
    Artist,
    Album,
    DateAdded,
    Duration,
}

impl TrackSortColumn {
    pub fn api_order_param(self) -> &'static str {
        match self {
            Self::Title => "NAME",
            Self::Artist => "ARTIST",
            Self::Album => "ALBUM",
            Self::DateAdded => "DATE",
            Self::Duration => "LENGTH",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AlbumSortColumn {
    #[default]
    DateAdded,
    Title,
    Artist,
    ReleaseDate,
}

impl AlbumSortColumn {
    pub const ALL: [Self; 4] = [
        Self::DateAdded,
        Self::Title,
        Self::Artist,
        Self::ReleaseDate,
    ];

    pub const OPTIONS: [crate::views::dropdown::SortOption<Self>; 4] = [
        crate::views::dropdown::SortOption {
            value: Self::DateAdded,
            label: "Date added",
        },
        crate::views::dropdown::SortOption {
            value: Self::Title,
            label: "Title",
        },
        crate::views::dropdown::SortOption {
            value: Self::Artist,
            label: "Artist",
        },
        crate::views::dropdown::SortOption {
            value: Self::ReleaseDate,
            label: "Release date",
        },
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DateAdded => "Date added",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::ReleaseDate => "Release date",
        }
    }

    pub fn api_order_param(self) -> &'static str {
        match self {
            Self::DateAdded => "DATE",
            Self::Title => "NAME",
            Self::Artist => "ARTIST",
            Self::ReleaseDate => "RELEASE_DATE",
        }
    }

    pub fn default_direction(self) -> SortDirection {
        match self {
            Self::DateAdded | Self::ReleaseDate => SortDirection::Descending,
            Self::Title | Self::Artist => SortDirection::Ascending,
        }
    }
}

impl std::fmt::Display for AlbumSortColumn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlaylistSortColumn {
    #[default]
    DateUpdated,
    DateCreated,
    Title,
}

impl PlaylistSortColumn {
    pub const ALL: [Self; 3] = [Self::DateUpdated, Self::DateCreated, Self::Title];

    pub const OPTIONS: [crate::views::dropdown::SortOption<Self>; 3] = [
        crate::views::dropdown::SortOption {
            value: Self::DateUpdated,
            label: "Updated date",
        },
        crate::views::dropdown::SortOption {
            value: Self::DateCreated,
            label: "Created date",
        },
        crate::views::dropdown::SortOption {
            value: Self::Title,
            label: "Title",
        },
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DateUpdated => "Updated date",
            Self::DateCreated => "Created date",
            Self::Title => "Title",
        }
    }

    pub fn default_direction(self) -> SortDirection {
        match self {
            Self::DateUpdated | Self::DateCreated => SortDirection::Descending,
            Self::Title => SortDirection::Ascending,
        }
    }
}

impl std::fmt::Display for PlaylistSortColumn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistAddTarget {
    pub label: String,
    pub track_ids: Vec<u64>,
}

impl PlaylistAddTarget {
    pub fn from_track(track: &Track) -> Self {
        Self {
            label: format!("{} — {}", track.title, track.artists_display()),
            track_ids: vec![track.id],
        }
    }

    pub fn from_album(album: &Album, tracks: &[Track]) -> Self {
        let count_suffix = if tracks.len() == 1 {
            "1 track".to_string()
        } else {
            format!("{} tracks", tracks.len())
        };
        Self {
            label: format!(
                "{} — {} ({count_suffix})",
                album.title,
                album.artists_display()
            ),
            track_ids: tracks.iter().map(|t| t.id).collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum ContextMenuTarget {
    Track {
        track: Box<Track>,
        include_play_next: bool,
    },
    Album {
        album: Box<Album>,
        tracks: Vec<Track>,
    },
}

#[derive(Debug, Clone)]
pub struct TrackContextMenuState {
    pub target: ContextMenuTarget,
    pub position: iced::Point,
    pub anchor_above: bool,
    pub is_add_to_playlist_open: bool,
}

impl TrackContextMenuState {
    pub fn include_play_next(&self) -> bool {
        matches!(
            self.target,
            ContextMenuTarget::Track {
                include_play_next: true,
                ..
            }
        )
    }

    pub fn track(&self) -> Option<&Track> {
        match &self.target {
            ContextMenuTarget::Track { track, .. } => Some(track),
            ContextMenuTarget::Album { .. } => None,
        }
    }

    pub fn album(&self) -> Option<&Album> {
        match &self.target {
            ContextMenuTarget::Album { album, .. } => Some(album),
            ContextMenuTarget::Track { .. } => None,
        }
    }

    pub fn is_playback_bar_menu(&self) -> bool {
        matches!(
            self.target,
            ContextMenuTarget::Track {
                include_play_next: false,
                ..
            }
        )
    }

    pub fn playlist_add_target(&self) -> PlaylistAddTarget {
        match &self.target {
            ContextMenuTarget::Track { track, .. } => PlaylistAddTarget::from_track(track),
            ContextMenuTarget::Album { album, tracks } => {
                PlaylistAddTarget::from_album(album, tracks)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateTrackPrompt {
    pub playlist_uuid: String,
    pub playlist_title: String,
    pub track_ids: Vec<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortDirection {
    pub fn toggle(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }

    pub fn api_direction_param(self) -> &'static str {
        match self {
            Self::Ascending => "ASC",
            Self::Descending => "DESC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavTab {
    Search,
    #[default]
    Collection,
    SaveForLater,
    Settings,
}

/// Settings page horizontal navigation tabs, ordered by priority and coherence
/// matching the official Tidal desktop client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Streaming,
    General,
    Account,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [Self::Streaming, Self::General, Self::Account, Self::About];

    pub fn label(self) -> &'static str {
        match self {
            Self::Streaming => "Streaming",
            Self::General => "General",
            Self::Account => "Account",
            Self::About => "About",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollectionTab {
    Albums,
    #[default]
    Tracks,
    Artists,
    Playlists,
    MixesRadio,
    Videos,
}

impl CollectionTab {
    pub const ALL: [Self; 6] = [
        Self::Albums,
        Self::Tracks,
        Self::Artists,
        Self::Playlists,
        Self::MixesRadio,
        Self::Videos,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Albums => "Albums",
            Self::Tracks => "Tracks",
            Self::Artists => "Artists",
            Self::Playlists => "Playlists",
            Self::MixesRadio => "Mixes & Radio",
            Self::Videos => "Videos",
        }
    }

    pub fn is_enabled(self) -> bool {
        matches!(
            self,
            Self::Albums | Self::Tracks | Self::Artists | Self::Playlists
        )
    }
}

/// Search category navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchTab {
    #[default]
    All,
    Albums,
    Tracks,
    Artists,
    Playlists,
}

impl SearchTab {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Albums,
        Self::Tracks,
        Self::Artists,
        Self::Playlists,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Top results",
            Self::Albums => "Albums",
            Self::Tracks => "Tracks",
            Self::Artists => "Artists",
            Self::Playlists => "Playlists",
        }
    }
}

/// Standardized item wrapper for the "Top results" search tab.
#[derive(Debug, Clone)]
pub enum SearchItem {
    Track(Track),
    Album(Album),
    Artist(Artist),
    Playlist(Playlist),
}

impl SearchItem {
    pub fn item_type_label(&self) -> &'static str {
        match self {
            Self::Track(_) => "Track",
            Self::Album(_) => "Album",
            Self::Artist(_) => "Artist",
            Self::Playlist(_) => "Playlist",
        }
    }

    pub fn title(&self) -> &str {
        match self {
            Self::Track(t) => t.title.as_str(),
            Self::Album(a) => a.title.as_str(),
            Self::Artist(ar) => ar.name.as_str(),
            Self::Playlist(p) => p.title.as_str(),
        }
    }

    /// Primary metadata line shown beneath the card title in Top results.
    /// Artists intentionally omit extra metadata since the circular image conveys type.
    pub fn card_subtitle_line1(&self) -> Option<String> {
        match self {
            Self::Artist(_) => None,
            Self::Track(t) => Some(format!("Track - {}", t.artists_display())),
            Self::Album(a) => Some(format!("Album - {}", a.artists_display())),
            Self::Playlist(p) => Some(format!("Playlist - {}", p.creator_name())),
        }
    }

    /// Secondary metadata line shown beneath `card_subtitle_line1` for albums and playlists.
    pub fn card_subtitle_line2(&self) -> Option<String> {
        match self {
            Self::Artist(_) | Self::Track(_) => None,
            Self::Album(a) => Some(a.release_year().to_string()),
            Self::Playlist(p) => p.number_of_tracks.map(|n| format!("{n} tracks")),
        }
    }

    pub fn creator(&self) -> &str {
        match self {
            Self::Track(t) => t.artist_name(),
            Self::Album(a) => a.artist_name(),
            Self::Artist(_) => "Artist",
            Self::Playlist(p) => p.creator_name(),
        }
    }

    pub fn context_info(&self) -> String {
        match self {
            Self::Track(t) => t.album_title().to_string(),
            Self::Album(a) => a.release_year().to_string(),
            Self::Artist(_) => "—".to_string(),
            Self::Playlist(p) => match p.number_of_tracks {
                Some(n) => format!("{n} tracks"),
                None => "—".to_string(),
            },
        }
    }

    pub fn meta_info(&self) -> String {
        match self {
            Self::Track(t) => t.formatted_duration(),
            Self::Album(a) => match a.number_of_tracks {
                Some(n) => format!("{n} trk"),
                None => "—".to_string(),
            },
            Self::Artist(_) => "—".to_string(),
            Self::Playlist(p) => match p.duration {
                Some(d) => api::format_duration_secs(d),
                None => "—".to_string(),
            },
        }
    }
}

/// Pagination and load tracking for a single Search category tab.
#[derive(Debug, Clone, Default)]
pub struct SearchCategoryPaging {
    pub next_offset: u32,
    pub reached_end: bool,
    pub is_loading_more: bool,
    pub loaded: bool,
}

impl SearchCategoryPaging {
    pub fn reset(&mut self) {
        self.next_offset = 0;
        self.reached_end = false;
        self.is_loading_more = false;
        self.loaded = false;
    }

    pub fn has_more(&self, total: u64) -> bool {
        self.loaded && !self.reached_end && (self.next_offset as u64) < total
    }
}

/// Global Tidal catalog search state.
#[derive(Debug, Clone)]
pub struct SearchState {
    pub query: String,
    pub executed_query: String,
    pub request_id: u64,
    pub active_tab: SearchTab,
    pub is_loading: bool,
    pub error: Option<String>,
    pub all_loaded: bool,
    pub all_items: Vec<SearchItem>,
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    pub playlists: Vec<Playlist>,
    pub total_tracks: u64,
    pub total_albums: u64,
    pub total_artists: u64,
    pub total_playlists: u64,
    pub tracks_paging: SearchCategoryPaging,
    pub albums_paging: SearchCategoryPaging,
    pub artists_paging: SearchCategoryPaging,
    pub playlists_paging: SearchCategoryPaging,
    pub scroll_y: f32,
    pub viewport_height: f32,
    pub scroll_generation: u64,
    pub visible_album_ids: HashSet<u64>,
    pub visible_artist_ids: HashSet<u64>,
    pub visible_playlist_uuids: HashSet<String>,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            query: String::new(),
            executed_query: String::new(),
            request_id: 0,
            active_tab: SearchTab::default(),
            is_loading: false,
            error: None,
            all_loaded: false,
            all_items: Vec::new(),
            tracks: Vec::new(),
            albums: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
            total_tracks: 0,
            total_albums: 0,
            total_artists: 0,
            total_playlists: 0,
            tracks_paging: SearchCategoryPaging::default(),
            albums_paging: SearchCategoryPaging::default(),
            artists_paging: SearchCategoryPaging::default(),
            playlists_paging: SearchCategoryPaging::default(),
            scroll_y: 0.0,
            viewport_height: 800.0,
            scroll_generation: 0,
            visible_album_ids: HashSet::new(),
            visible_artist_ids: HashSet::new(),
            visible_playlist_uuids: HashSet::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiscographyFilter {
    All,
    #[default]
    Album,
    Ep,
    Single,
    Compilation,
}

impl DiscographyFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Album,
        Self::Ep,
        Self::Single,
        Self::Compilation,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Album => "Album",
            Self::Ep => "EPs",
            Self::Single => "Single",
            Self::Compilation => "Compilation",
        }
    }

    pub fn matches(self, album: &Album) -> bool {
        let release_type = album.release_type();
        match self {
            Self::All => true,
            Self::Album => release_type.eq_ignore_ascii_case("ALBUM"),
            Self::Ep => release_type.eq_ignore_ascii_case("EP"),
            Self::Single => release_type.eq_ignore_ascii_case("SINGLE"),
            Self::Compilation => release_type.eq_ignore_ascii_case("COMPILATION"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewRoute {
    Collection(CollectionTab),
    AlbumDetail(Box<Album>),
    ArtistDetail(Box<Artist>),
    PlaylistDetail(Box<Playlist>),
    FolderDetail(Box<Folder>),
    Search,
    Settings(SettingsTab),
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueueDragState {
    pub section: crate::state::QueueSection,
    pub from_index: usize,
    pub target_index: usize,
    pub start_y: f32,
    pub current_y: f32,
    pub start_scroll_y: f32,
    pub section_len: usize,
}

impl QueueDragState {
    /// Minimum pixel overshoot past a card midpoint required to switch slots,
    /// preventing jittery oscillation right on the boundary.
    pub const SLOT_HYSTERESIS_PX: f32 = 6.0;

    /// Continuous vertical displacement of the dragged card relative to its
    /// original slot, clamped within the bounds of its section.
    pub fn clamped_offset_y(&self, current_scroll_y: f32, stride: f32) -> f32 {
        let raw = (self.current_y - self.start_y) + (current_scroll_y - self.start_scroll_y);
        let min_y = -(self.from_index as f32) * stride;
        let max_y = (self.section_len.saturating_sub(1 + self.from_index) as f32) * stride;
        raw.clamp(min_y, max_y)
    }

    /// Recomputes `target_index` from the current pointer/scroll state using
    /// midpoint hysteresis so neighboring cards swap crisply without flicker.
    pub fn recompute_target_index(&mut self, current_scroll_y: f32, stride: f32) {
        if self.section_len <= 1 || stride <= 0.0 {
            self.target_index = self.from_index;
            return;
        }
        let offset = self.clamped_offset_y(current_scroll_y, stride);
        let max_idx = self.section_len - 1;
        let mut target = self.target_index.min(max_idx);

        while target < max_idx {
            let threshold = ((target as f32 - self.from_index as f32) + 0.5) * stride
                + Self::SLOT_HYSTERESIS_PX;
            if offset >= threshold {
                target += 1;
            } else {
                break;
            }
        }
        while target > 0 {
            let threshold = ((target as f32 - self.from_index as f32) - 0.5) * stride
                - Self::SLOT_HYSTERESIS_PX;
            if offset <= threshold {
                target -= 1;
            } else {
                break;
            }
        }
        self.target_index = target;
    }
}

/// One-shot residual offset consumed by `QueueDragList` after drop/cancel so
/// the released card glides smoothly into its final slot without deferring queue mutation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueueDragSettle {
    pub generation: u64,
    pub section: crate::state::QueueSection,
    pub landed_index: usize,
    pub initial_offset_y: f32,
    pub reset_sibling_offsets: bool,
}

impl Default for ViewRoute {
    fn default() -> Self {
        Self::Collection(CollectionTab::Tracks)
    }
}

#[derive(Debug, Clone, Default)]
pub struct NavigationHistory {
    current: ViewRoute,
    back_stack: Vec<ViewRoute>,
    forward_stack: Vec<ViewRoute>,
}

impl NavigationHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> &ViewRoute {
        &self.current
    }

    pub fn can_go_back(&self) -> bool {
        !self.back_stack.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward_stack.is_empty()
    }

    pub fn navigate_to(&mut self, route: ViewRoute) {
        if self.current == route {
            return;
        }
        self.back_stack.push(self.current.clone());
        self.current = route;
        self.forward_stack.clear();
    }

    /// Update the active route in-place without modifying the back/forward stacks
    /// (used for switching horizontal sub-tabs within Collection or Settings).
    pub fn replace_current(&mut self, route: ViewRoute) {
        self.current = route;
    }

    pub fn go_back(&mut self) -> Option<&ViewRoute> {
        if let Some(prev) = self.back_stack.pop() {
            self.forward_stack.push(self.current.clone());
            self.current = prev;
            Some(&self.current)
        } else {
            None
        }
    }

    pub fn go_forward(&mut self) -> Option<&ViewRoute> {
        if let Some(next) = self.forward_stack.pop() {
            self.back_stack.push(self.current.clone());
            self.current = next;
            Some(&self.current)
        } else {
            None
        }
    }
}

/// Unified display representation for a track in views, backed either by a full `Track`
/// (from standard paginated browsing) or an ultra-lightweight `CompactTrack` (from search).
#[derive(Debug, Clone, Copy)]
pub enum DisplayTrack<'a> {
    Full(&'a Track),
    Compact(&'a CompactTrack),
}

impl<'a> DisplayTrack<'a> {
    #[inline]
    pub fn id(&self) -> u64 {
        match self {
            Self::Full(t) => t.id,
            Self::Compact(t) => t.id,
        }
    }

    #[inline]
    pub fn title(&self) -> &str {
        match self {
            Self::Full(t) => &t.title,
            Self::Compact(t) => &t.title,
        }
    }

    #[inline]
    pub fn artist_name(&self) -> &str {
        match self {
            Self::Full(t) => t.artist_name(),
            Self::Compact(t) => t.artist_name(),
        }
    }

    #[inline]
    pub fn artists_display(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Full(t) => std::borrow::Cow::Owned(t.artists_display()),
            Self::Compact(t) => std::borrow::Cow::Borrowed(t.artists_display()),
        }
    }

    #[inline]
    pub fn all_artists(&self) -> Vec<Artist> {
        match self {
            Self::Full(t) => t.all_artists(),
            Self::Compact(t) => t.all_artists(),
        }
    }

    #[inline]
    pub fn album_title(&self) -> &str {
        match self {
            Self::Full(t) => t.album_title(),
            Self::Compact(t) => t.album_title(),
        }
    }

    #[inline]
    pub fn duration(&self) -> u64 {
        match self {
            Self::Full(t) => t.duration,
            Self::Compact(t) => t.duration,
        }
    }

    #[inline]
    pub fn formatted_date_added(&self) -> String {
        match self {
            Self::Full(t) => t.formatted_date_added(),
            Self::Compact(t) => t.formatted_date_added(),
        }
    }

    #[inline]
    pub fn to_track(&self) -> Track {
        match self {
            Self::Full(t) => (*t).clone(),
            Self::Compact(t) => t.to_track(),
        }
    }

    #[inline]
    pub fn to_artist(&self) -> Option<Artist> {
        match self {
            Self::Full(t) => t.artist.clone().or_else(|| t.artists.first().cloned()),
            Self::Compact(t) => t.to_artist(),
        }
    }
}

/// Unified display representation for an album in views.
#[derive(Debug, Clone, Copy)]
pub enum DisplayAlbum<'a> {
    Full(&'a Album),
    Compact(&'a CompactAlbum),
}

impl<'a> DisplayAlbum<'a> {
    #[inline]
    pub fn id(&self) -> u64 {
        match self {
            Self::Full(a) => a.id,
            Self::Compact(a) => a.id,
        }
    }

    #[inline]
    pub fn title(&self) -> &str {
        match self {
            Self::Full(a) => &a.title,
            Self::Compact(a) => &a.title,
        }
    }

    #[inline]
    pub fn artist_name(&self) -> &str {
        match self {
            Self::Full(a) => a.artist_name(),
            Self::Compact(a) => a.artist_name(),
        }
    }

    #[inline]
    pub fn artists_display(&self) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Full(a) => std::borrow::Cow::Owned(a.artists_display()),
            Self::Compact(a) => std::borrow::Cow::Borrowed(a.artists_display()),
        }
    }

    #[inline]
    pub fn release_year(&self) -> &str {
        match self {
            Self::Full(a) => a.release_year(),
            Self::Compact(a) => a.release_year(),
        }
    }

    #[inline]
    pub fn cover_url(&self, size: u32) -> Option<String> {
        match self {
            Self::Full(a) => a.cover_url(size),
            Self::Compact(a) => a.cover_url(size),
        }
    }

    #[inline]
    pub fn to_album(&self) -> Album {
        match self {
            Self::Full(a) => (*a).clone(),
            Self::Compact(a) => a.to_album(),
        }
    }
}

/// Unified display representation for an artist in views.
#[derive(Debug, Clone, Copy)]
pub enum DisplayArtist<'a> {
    Full(&'a Artist),
    Compact(&'a CompactArtist),
}

impl<'a> DisplayArtist<'a> {
    #[inline]
    pub fn id(&self) -> u64 {
        match self {
            Self::Full(a) => a.id,
            Self::Compact(a) => a.id,
        }
    }

    #[inline]
    pub fn name(&self) -> &str {
        match self {
            Self::Full(a) => &a.name,
            Self::Compact(a) => &a.name,
        }
    }

    #[inline]
    pub fn picture_url(&self, size: u32) -> Option<String> {
        match self {
            Self::Full(a) => a.picture_url(size),
            Self::Compact(a) => a.picture_url(size),
        }
    }

    #[inline]
    pub fn to_artist(&self) -> Artist {
        match self {
            Self::Full(a) => (*a).clone(),
            Self::Compact(a) => a.to_artist(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CatalogState {
    pub current_tab: NavTab,
    pub collection_tab: CollectionTab,
    pub favorite_tracks: Vec<Track>,
    pub favorite_track_ids: HashSet<u64>,
    pub total_favorite_tracks: u64,
    pub tracks_fetched_count: u32,
    pub tracks_next_offset: u32,
    pub tracks_reached_end: bool,
    pub is_loading_favorites: bool,
    pub is_loading_more_tracks: bool,
    pub tracks_scroll_y: f32,
    pub tracks_viewport_height: f32,
    pub favorite_albums: Vec<Album>,
    pub favorite_album_ids: HashSet<u64>,
    pub total_favorite_albums: u64,
    pub albums_fetched_count: u32,
    pub albums_next_offset: u32,
    pub albums_reached_end: bool,
    pub is_loading_albums: bool,
    pub is_loading_more_albums: bool,
    pub album_covers: HashMap<u64, iced::widget::image::Handle>,
    pub album_cover_sizes: HashMap<u64, u32>,
    pub in_flight_covers: HashSet<u64>,
    pub in_flight_cover_sizes: HashMap<u64, u32>,
    pub albums_scroll_y: f32,
    pub albums_viewport_height: f32,
    pub albums_scroll_generation: u64,
    pub shared_needed_album_ids: Arc<RwLock<HashSet<u64>>>,
    pub failed_album_covers: HashSet<u64>,
    pub visible_album_ids: HashSet<u64>,
    pub selected_album: Option<Album>,
    pub album_tracks: Vec<Track>,
    pub is_loading_album_tracks: bool,
    pub favorite_artists: Vec<Artist>,
    pub total_favorite_artists: u64,
    pub artists_fetched_count: u32,
    pub artists_next_offset: u32,
    pub artists_reached_end: bool,
    pub is_loading_artists: bool,
    pub is_loading_more_artists: bool,
    pub artist_covers: HashMap<u64, iced::widget::image::Handle>,
    pub in_flight_artist_covers: HashSet<u64>,
    pub failed_artist_covers: HashSet<u64>,
    pub artists_scroll_y: f32,
    pub artists_viewport_height: f32,
    pub artists_scroll_generation: u64,
    pub shared_needed_artist_ids: Arc<RwLock<HashSet<u64>>>,
    pub visible_artist_ids: HashSet<u64>,
    pub selected_artist: Option<Artist>,
    pub artist_bio: Option<String>,
    pub artist_top_tracks: Vec<Track>,
    pub artist_top_tracks_expanded: bool,
    pub artist_albums: Vec<Album>,
    pub artist_discography_filter: DiscographyFilter,
    pub is_loading_artist_profile: bool,
    pub tracks_sort: Option<(TrackSortColumn, SortDirection)>,
    pub album_tracks_sort: Option<(TrackSortColumn, SortDirection)>,
    pub albums_sort: (AlbumSortColumn, SortDirection),
    pub is_album_sort_menu_open: bool,
    pub track_search_query: String,
    pub album_search_query: String,
    pub artist_search_query: String,
    pub albums_fully_loaded: bool,
    pub favorite_track_ids_loaded: bool,
    pub is_syncing_favorite_track_ids: bool,
    pub favorite_album_ids_loaded: bool,
    pub is_syncing_favorite_album_ids: bool,
    pub compact_tracks: Vec<CompactTrack>,
    pub compact_albums: Vec<CompactAlbum>,
    pub compact_artists: Vec<CompactArtist>,
    pub is_indexing: bool,
    pub is_indexed: bool,
    // Playlists & Folders
    pub collection_playlists: Vec<PlaylistItem>,
    pub total_collection_playlists: u64,
    pub is_loading_playlists: bool,
    pub playlists_sort: (PlaylistSortColumn, SortDirection),
    pub is_playlist_sort_menu_open: bool,
    pub is_new_menu_open: bool,
    pub playlist_covers: HashMap<String, iced::widget::image::Handle>,
    pub in_flight_playlist_covers: HashSet<String>,
    pub failed_playlist_covers: HashSet<String>,
    pub playlists_scroll_y: f32,
    pub playlists_viewport_height: f32,
    pub playlists_scroll_generation: u64,
    pub shared_needed_playlist_uuids: Arc<RwLock<HashSet<String>>>,
    pub visible_playlist_uuids: HashSet<String>,
    pub hovered_playlist_id: Option<String>,
    pub playlist_search_query: String,
    pub selected_playlist: Option<Playlist>,
    pub playlist_tracks: Vec<Track>,
    pub is_loading_playlist_tracks: bool,
    pub playlist_tracks_sort: Option<(TrackSortColumn, SortDirection)>,
    pub playlist_track_search_query: String,
    pub selected_folder: Option<Folder>,
    pub folder_items: Vec<PlaylistItem>,
    pub is_loading_folder_items: bool,
    pub is_create_playlist_modal_open: bool,
    pub is_create_folder_modal_open: bool,
    pub new_playlist_title: String,
    pub new_playlist_description: String,
    pub new_folder_name: String,
    pub user_playlists: Vec<Playlist>,
    pub user_playlists_loaded: bool,
    pub is_loading_user_playlists: bool,
    pub add_to_playlist_modal_target: Option<PlaylistAddTarget>,
    pub add_to_playlist_search_query: String,
    pub pending_playlist_add_target: Option<PlaylistAddTarget>,
    pub duplicate_track_prompt: Option<DuplicateTrackPrompt>,
    pub playlist_action_feedback: Option<(String, bool)>,
    pub playlist_feedback_gen: u64,
    pub track_context_menu: Option<TrackContextMenuState>,
    pub settings_tab: SettingsTab,
    pub window_width: f32,
    pub error_message: Option<String>,
    pub history: NavigationHistory,
    pub is_queue_open: bool,
    pub queue_scroll_y: f32,
    pub queue_max_scroll_y: f32,
    pub queue_viewport_height: f32,
    pub queue_drag: Option<QueueDragState>,
    pub queue_drag_settle: Option<QueueDragSettle>,
    pub queue_drag_settle_gen: u64,
    pub queue_visible_album_ids: HashSet<u64>,
    pub search: SearchState,
    pub search_debounce_gen: u64,
    // Bounded on-demand hover preview caches for track tables
    pub hover_album_covers: HashMap<u64, iced::widget::image::Handle>,
    pub hover_album_order: VecDeque<u64>,
    pub in_flight_hover_albums: HashSet<u64>,
    pub failed_hover_albums: HashSet<u64>,
    pub hover_artist_covers: HashMap<u64, iced::widget::image::Handle>,
    pub hover_artist_order: VecDeque<u64>,
    pub in_flight_hover_artists: HashSet<u64>,
    pub failed_hover_artists: HashSet<u64>,
}

impl Default for CatalogState {
    fn default() -> Self {
        Self {
            current_tab: NavTab::Collection,
            collection_tab: CollectionTab::Tracks,
            favorite_tracks: Vec::new(),
            favorite_track_ids: HashSet::new(),
            total_favorite_tracks: 0,
            tracks_fetched_count: 0,
            tracks_next_offset: 0,
            tracks_reached_end: false,
            is_loading_favorites: false,
            is_loading_more_tracks: false,
            tracks_scroll_y: 0.0,
            tracks_viewport_height: 800.0,
            favorite_albums: Vec::new(),
            favorite_album_ids: HashSet::new(),
            total_favorite_albums: 0,
            albums_fetched_count: 0,
            albums_next_offset: 0,
            albums_reached_end: false,
            is_loading_albums: false,
            is_loading_more_albums: false,
            albums_sort: (AlbumSortColumn::DateAdded, SortDirection::Descending),
            is_album_sort_menu_open: false,
            track_search_query: String::new(),
            album_search_query: String::new(),
            artist_search_query: String::new(),
            albums_fully_loaded: false,
            favorite_track_ids_loaded: false,
            is_syncing_favorite_track_ids: false,
            favorite_album_ids_loaded: false,
            is_syncing_favorite_album_ids: false,
            compact_tracks: Vec::new(),
            compact_albums: Vec::new(),
            compact_artists: Vec::new(),
            is_indexing: false,
            is_indexed: false,
            collection_playlists: Vec::new(),
            total_collection_playlists: 0,
            is_loading_playlists: false,
            playlists_sort: (PlaylistSortColumn::DateUpdated, SortDirection::Descending),
            is_playlist_sort_menu_open: false,
            is_new_menu_open: false,
            playlist_covers: HashMap::new(),
            in_flight_playlist_covers: HashSet::new(),
            failed_playlist_covers: HashSet::new(),
            playlists_scroll_y: 0.0,
            playlists_viewport_height: 800.0,
            playlists_scroll_generation: 0,
            shared_needed_playlist_uuids: Arc::new(RwLock::new(HashSet::new())),
            visible_playlist_uuids: HashSet::new(),
            hovered_playlist_id: None,
            playlist_search_query: String::new(),
            selected_playlist: None,
            playlist_tracks: Vec::new(),
            is_loading_playlist_tracks: false,
            playlist_tracks_sort: None,
            playlist_track_search_query: String::new(),
            selected_folder: None,
            folder_items: Vec::new(),
            is_loading_folder_items: false,
            is_create_playlist_modal_open: false,
            is_create_folder_modal_open: false,
            new_playlist_title: String::new(),
            new_playlist_description: String::new(),
            new_folder_name: String::new(),
            user_playlists: Vec::new(),
            user_playlists_loaded: false,
            is_loading_user_playlists: false,
            add_to_playlist_modal_target: None,
            add_to_playlist_search_query: String::new(),
            pending_playlist_add_target: None,
            duplicate_track_prompt: None,
            playlist_action_feedback: None,
            playlist_feedback_gen: 0,
            album_covers: HashMap::new(),
            album_cover_sizes: HashMap::new(),
            in_flight_covers: HashSet::new(),
            in_flight_cover_sizes: HashMap::new(),
            failed_album_covers: HashSet::new(),
            albums_scroll_y: 0.0,
            albums_viewport_height: 800.0,
            albums_scroll_generation: 0,
            shared_needed_album_ids: Arc::new(RwLock::new(HashSet::new())),
            visible_album_ids: HashSet::new(),
            selected_album: None,
            album_tracks: Vec::new(),
            is_loading_album_tracks: false,
            favorite_artists: Vec::new(),
            total_favorite_artists: 0,
            artists_fetched_count: 0,
            artists_next_offset: 0,
            artists_reached_end: false,
            is_loading_artists: false,
            is_loading_more_artists: false,
            artist_covers: HashMap::new(),
            in_flight_artist_covers: HashSet::new(),
            failed_artist_covers: HashSet::new(),
            artists_scroll_y: 0.0,
            artists_viewport_height: 800.0,
            artists_scroll_generation: 0,
            shared_needed_artist_ids: Arc::new(RwLock::new(HashSet::new())),
            visible_artist_ids: HashSet::new(),
            selected_artist: None,
            artist_bio: None,
            artist_top_tracks: Vec::new(),
            artist_top_tracks_expanded: false,
            artist_albums: Vec::new(),
            artist_discography_filter: DiscographyFilter::Album,
            is_loading_artist_profile: false,
            tracks_sort: Some((TrackSortColumn::DateAdded, SortDirection::Descending)),
            album_tracks_sort: None,
            window_width: 1280.0,
            error_message: None,
            history: NavigationHistory::new(),
            is_queue_open: false,
            queue_scroll_y: 0.0,
            queue_max_scroll_y: 0.0,
            queue_viewport_height: 800.0,
            queue_drag: None,
            queue_drag_settle: None,
            queue_drag_settle_gen: 0,
            queue_visible_album_ids: HashSet::new(),
            track_context_menu: None,
            settings_tab: SettingsTab::default(),
            search: SearchState::default(),
            search_debounce_gen: 0,
            hover_album_covers: HashMap::new(),
            hover_album_order: VecDeque::new(),
            in_flight_hover_albums: HashSet::new(),
            failed_hover_albums: HashSet::new(),
            hover_artist_covers: HashMap::new(),
            hover_artist_order: VecDeque::new(),
            in_flight_hover_artists: HashSet::new(),
            failed_hover_artists: HashSet::new(),
        }
    }
}

impl CatalogState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_search_query(&mut self, query: impl Into<String>) {
        self.search.query = query.into();
    }

    pub fn clear_search(&mut self) {
        self.search.query.clear();
        self.search.executed_query.clear();
        self.search.request_id = self.search.request_id.wrapping_add(1);
        self.search.is_loading = false;
        self.search.all_loaded = false;
        self.search.all_items.clear();
        self.search.tracks.clear();
        self.search.albums.clear();
        self.search.artists.clear();
        self.search.playlists.clear();
        self.search.total_tracks = 0;
        self.search.total_albums = 0;
        self.search.total_artists = 0;
        self.search.total_playlists = 0;
        self.search.tracks_paging.reset();
        self.search.albums_paging.reset();
        self.search.artists_paging.reset();
        self.search.playlists_paging.reset();
        self.search.scroll_y = 0.0;
        self.search.visible_album_ids.clear();
        self.search.visible_artist_ids.clear();
        self.search.visible_playlist_uuids.clear();
        self.search.error = None;
        self.update_shared_needed_album_ids();
        self.update_shared_needed_artist_ids();
        self.update_shared_needed_playlist_uuids();
    }

    pub fn set_search_tab(&mut self, tab: SearchTab) {
        self.search.active_tab = tab;
        self.search.scroll_y = 0.0;
    }

    /// Prepare state for a new search request, resetting cached categories when the query changes.
    /// Returns the new `request_id` used to drop stale out-of-order responses.
    pub fn begin_search(&mut self, query: String) -> u64 {
        self.search.request_id = self.search.request_id.wrapping_add(1);
        self.search.is_loading = true;
        self.search.error = None;
        self.search.scroll_y = 0.0;

        if self.search.executed_query != query {
            self.search.executed_query = query;
            self.search.all_loaded = false;
            self.search.all_items.clear();
            self.search.tracks.clear();
            self.search.albums.clear();
            self.search.artists.clear();
            self.search.playlists.clear();
            self.search.total_tracks = 0;
            self.search.total_albums = 0;
            self.search.total_artists = 0;
            self.search.total_playlists = 0;
            self.search.tracks_paging.reset();
            self.search.albums_paging.reset();
            self.search.artists_paging.reset();
            self.search.playlists_paging.reset();
            self.search.visible_album_ids.clear();
            self.search.visible_artist_ids.clear();
            self.search.visible_playlist_uuids.clear();
        }

        self.search.request_id
    }

    pub fn is_active_search_tab_loaded(&self) -> bool {
        match self.search.active_tab {
            SearchTab::All => self.search.all_loaded,
            SearchTab::Tracks => self.search.tracks_paging.loaded,
            SearchTab::Albums => self.search.albums_paging.loaded,
            SearchTab::Artists => self.search.artists_paging.loaded,
            SearchTab::Playlists => self.search.playlists_paging.loaded,
        }
    }

    pub fn has_more_search_results(&self) -> bool {
        match self.search.active_tab {
            SearchTab::All => false,
            SearchTab::Tracks => self.search.tracks_paging.has_more(self.search.total_tracks),
            SearchTab::Albums => self.search.albums_paging.has_more(self.search.total_albums),
            SearchTab::Artists => self
                .search
                .artists_paging
                .has_more(self.search.total_artists),
            SearchTab::Playlists => self
                .search
                .playlists_paging
                .has_more(self.search.total_playlists),
        }
    }

    pub fn is_loading_more_search_results(&self) -> bool {
        match self.search.active_tab {
            SearchTab::All => false,
            SearchTab::Tracks => self.search.tracks_paging.is_loading_more,
            SearchTab::Albums => self.search.albums_paging.is_loading_more,
            SearchTab::Artists => self.search.artists_paging.is_loading_more,
            SearchTab::Playlists => self.search.playlists_paging.is_loading_more,
        }
    }

    /// Marks the active category tab as loading the next page and returns `(request_id, offset)`.
    pub fn start_loading_more_search(&mut self) -> Option<(u64, u32)> {
        if !self.has_more_search_results() || self.is_loading_more_search_results() {
            return None;
        }
        let paging = match self.search.active_tab {
            SearchTab::All => return None,
            SearchTab::Tracks => &mut self.search.tracks_paging,
            SearchTab::Albums => &mut self.search.albums_paging,
            SearchTab::Artists => &mut self.search.artists_paging,
            SearchTab::Playlists => &mut self.search.playlists_paging,
        };
        paging.is_loading_more = true;
        Some((self.search.request_id, paging.next_offset))
    }

    pub fn count_for_search_tab(&self, tab: SearchTab) -> Option<u64> {
        match tab {
            SearchTab::All => None,
            SearchTab::Albums => (self.search.total_albums > 0).then_some(self.search.total_albums),
            SearchTab::Tracks => (self.search.total_tracks > 0).then_some(self.search.total_tracks),
            SearchTab::Artists => {
                (self.search.total_artists > 0).then_some(self.search.total_artists)
            }
            SearchTab::Playlists => {
                (self.search.total_playlists > 0).then_some(self.search.total_playlists)
            }
        }
    }

    pub fn set_search_results_all(&mut self, global: api::GlobalSearchResult) {
        let top_artists = global
            .artists
            .as_ref()
            .map(|r| (r.total_number_of_items, r.items.clone()))
            .unwrap_or((0, Vec::new()));
        let top_tracks = global
            .tracks
            .as_ref()
            .map(|r| (r.total_number_of_items, r.items.clone()))
            .unwrap_or((0, Vec::new()));
        let top_albums = global
            .albums
            .as_ref()
            .map(|r| (r.total_number_of_items, r.items.clone()))
            .unwrap_or((0, Vec::new()));
        let top_playlists = global
            .playlists
            .as_ref()
            .map(|r| (r.total_number_of_items, r.items.clone()))
            .unwrap_or((0, Vec::new()));

        if !self.search.artists_paging.loaded {
            self.search.total_artists = top_artists.0;
            self.search.artists = top_artists.1.clone();
        }
        if !self.search.tracks_paging.loaded {
            self.search.total_tracks = top_tracks.0;
            self.search.tracks = top_tracks.1.clone();
        }
        if !self.search.albums_paging.loaded {
            self.search.total_albums = top_albums.0;
            self.search.albums = top_albums.1.clone();
        }
        if !self.search.playlists_paging.loaded {
            self.search.total_playlists = top_playlists.0;
            self.search.playlists = top_playlists.1.clone();
        }

        // Interleave results round-robin so top hits of every type appear first in Top results.
        let max_len = top_artists
            .1
            .len()
            .max(top_tracks.1.len())
            .max(top_albums.1.len())
            .max(top_playlists.1.len());
        let mut all_items = Vec::with_capacity(
            top_artists.1.len() + top_tracks.1.len() + top_albums.1.len() + top_playlists.1.len(),
        );
        for i in 0..max_len {
            if let Some(artist) = top_artists.1.get(i) {
                all_items.push(SearchItem::Artist(artist.clone()));
            }
            if let Some(track) = top_tracks.1.get(i) {
                all_items.push(SearchItem::Track(track.clone()));
            }
            if let Some(album) = top_albums.1.get(i) {
                all_items.push(SearchItem::Album(album.clone()));
            }
            if let Some(playlist) = top_playlists.1.get(i) {
                all_items.push(SearchItem::Playlist(playlist.clone()));
            }
        }

        self.search.all_items = all_items;
        self.search.all_loaded = true;
        self.search.is_loading = false;
        self.search.error = None;
    }

    fn apply_search_page<T, F>(
        items: &mut Vec<T>,
        total: &mut u64,
        paging: &mut SearchCategoryPaging,
        res: api::SearchResult<T>,
        append: bool,
        id_of: F,
    ) where
        F: Fn(&T) -> String,
    {
        let incoming_count = res.items.len() as u32;
        if !append {
            items.clear();
            paging.next_offset = 0;
        }

        let mut existing: HashSet<String> = items.iter().map(&id_of).collect();
        let mut added = 0u32;
        for item in res.items {
            let key = id_of(&item);
            if existing.insert(key) {
                items.push(item);
                added += 1;
            }
        }

        // Advance offset using requested limit (or incoming_count fallback if limit == 0)
        // to match Tidal's server-side pagination window even when items are filtered out.
        let step = if res.limit > 0 {
            res.limit
        } else {
            incoming_count
        };
        paging.next_offset = res.offset.saturating_add(step);
        paging.loaded = true;
        paging.is_loading_more = false;
        paging.reached_end = incoming_count == 0
            || (paging.next_offset as u64) >= res.total_number_of_items
            || (append && added == 0);

        *total = if paging.reached_end {
            items.len() as u64
        } else {
            res.total_number_of_items
        };
    }

    pub fn set_search_results_tracks(&mut self, res: api::SearchResult<Track>, append: bool) {
        Self::apply_search_page(
            &mut self.search.tracks,
            &mut self.search.total_tracks,
            &mut self.search.tracks_paging,
            res,
            append,
            |t| t.id.to_string(),
        );
        self.search.is_loading = false;
        self.search.error = None;
    }

    pub fn set_search_results_albums(&mut self, res: api::SearchResult<Album>, append: bool) {
        Self::apply_search_page(
            &mut self.search.albums,
            &mut self.search.total_albums,
            &mut self.search.albums_paging,
            res,
            append,
            |a| a.id.to_string(),
        );
        self.search.is_loading = false;
        self.search.error = None;
    }

    pub fn set_search_results_artists(&mut self, res: api::SearchResult<Artist>, append: bool) {
        Self::apply_search_page(
            &mut self.search.artists,
            &mut self.search.total_artists,
            &mut self.search.artists_paging,
            res,
            append,
            |a| a.id.to_string(),
        );
        self.search.is_loading = false;
        self.search.error = None;
    }

    pub fn set_search_results_playlists(&mut self, res: api::SearchResult<Playlist>, append: bool) {
        Self::apply_search_page(
            &mut self.search.playlists,
            &mut self.search.total_playlists,
            &mut self.search.playlists_paging,
            res,
            append,
            |p| p.uuid.clone(),
        );
        self.search.is_loading = false;
        self.search.error = None;
    }

    /// Number of responsive horizontal card columns for Search > Top results.
    pub fn calculate_search_top_grid_cols(&self) -> usize {
        let content_width =
            (self.window_width - 210.0 - 48.0 - crate::theme::SCROLLBAR_GUTTER).max(360.0);
        if content_width >= 1060.0 {
            3
        } else if content_width >= 660.0 {
            2
        } else {
            1
        }
    }

    /// Synchronize visible covers for the active Search tab and evict off-screen Search covers.
    #[allow(clippy::type_complexity)]
    pub fn sync_visible_search_covers(
        &mut self,
    ) -> (
        Vec<(u64, u32, String)>,
        Vec<(u64, String)>,
        Vec<(String, String)>,
    ) {
        self.search.visible_album_ids.clear();
        self.search.visible_artist_ids.clear();
        self.search.visible_playlist_uuids.clear();

        let viewport_h = if self.search.viewport_height > 0.0 {
            self.search.viewport_height
        } else {
            800.0
        };
        let scroll_y = self.search.scroll_y;

        let mut want_albums: Vec<(u64, u32, Option<String>)> = Vec::new();
        let mut want_artists: Vec<(u64, Option<String>)> = Vec::new();
        let mut want_playlists: Vec<(String, Option<String>)> = Vec::new();

        match self.search.active_tab {
            SearchTab::All => {
                let cols = self.calculate_search_top_grid_cols();
                let row_stride = 84.0 + 12.0;
                let first_row = (scroll_y / row_stride).floor() as usize;
                let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);
                let start_idx = first_row.saturating_sub(1) * cols;
                let end_idx =
                    ((first_row + visible_rows + 2) * cols).min(self.search.all_items.len());

                if start_idx < end_idx {
                    for item in &self.search.all_items[start_idx..end_idx] {
                        match item {
                            SearchItem::Artist(ar) => {
                                self.search.visible_artist_ids.insert(ar.id);
                                want_artists.push((ar.id, ar.picture_url(320)));
                            }
                            SearchItem::Track(t) => {
                                if let Some(ref album) = t.album {
                                    self.search.visible_album_ids.insert(album.id);
                                    want_albums.push((
                                        album.id,
                                        ALBUM_THUMB_COVER_SIZE,
                                        album.cover_url(ALBUM_THUMB_COVER_SIZE),
                                    ));
                                }
                            }
                            SearchItem::Album(a) => {
                                self.search.visible_album_ids.insert(a.id);
                                want_albums.push((
                                    a.id,
                                    ALBUM_THUMB_COVER_SIZE,
                                    a.cover_url(ALBUM_THUMB_COVER_SIZE),
                                ));
                            }
                            SearchItem::Playlist(p) => {
                                self.search.visible_playlist_uuids.insert(p.uuid.clone());
                                want_playlists.push((p.uuid.clone(), p.cover_url(160)));
                            }
                        }
                    }
                }
            }
            SearchTab::Tracks => {
                // Tracks table uses on-demand hover previews only; do not pre-fetch all track covers.
            }
            SearchTab::Albums => {
                let (cols, _, cover_size) = self.calculate_album_grid_layout();
                let row_stride = cover_size + 100.0;
                let first_row = (scroll_y / row_stride).floor() as usize;
                let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);
                let start_idx = first_row.saturating_sub(1) * cols;
                let end_idx = ((first_row + visible_rows + 2) * cols).min(self.search.albums.len());
                if start_idx < end_idx {
                    for album in &self.search.albums[start_idx..end_idx] {
                        self.search.visible_album_ids.insert(album.id);
                        want_albums.push((
                            album.id,
                            ALBUM_GRID_COVER_SIZE,
                            album.cover_url(ALBUM_GRID_COVER_SIZE),
                        ));
                    }
                }
            }
            SearchTab::Artists => {
                let (cols, _, avatar_size) = self.calculate_artist_grid_layout();
                let row_stride = avatar_size + 72.0;
                let first_row = (scroll_y / row_stride).floor() as usize;
                let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);
                let start_idx = first_row.saturating_sub(1) * cols;
                let end_idx =
                    ((first_row + visible_rows + 2) * cols).min(self.search.artists.len());
                if start_idx < end_idx {
                    for artist in &self.search.artists[start_idx..end_idx] {
                        self.search.visible_artist_ids.insert(artist.id);
                        want_artists.push((artist.id, artist.picture_url(320)));
                    }
                }
            }
            SearchTab::Playlists => {
                let (cols, _, cover_size) = self.calculate_album_grid_layout();
                let row_stride = cover_size + 100.0;
                let first_row = (scroll_y / row_stride).floor() as usize;
                let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);
                let start_idx = first_row.saturating_sub(1) * cols;
                let end_idx =
                    ((first_row + visible_rows + 2) * cols).min(self.search.playlists.len());
                if start_idx < end_idx {
                    for playlist in &self.search.playlists[start_idx..end_idx] {
                        self.search
                            .visible_playlist_uuids
                            .insert(playlist.uuid.clone());
                        want_playlists.push((playlist.uuid.clone(), playlist.cover_url(320)));
                    }
                }
            }
        }

        self.update_shared_needed_album_ids();
        self.update_shared_needed_artist_ids();
        self.update_shared_needed_playlist_uuids();

        self.retain_needed_album_covers();
        if let Ok(needed) = self.shared_needed_artist_ids.read() {
            self.artist_covers.retain(|id, _| needed.contains(id));
        }
        if let Ok(needed) = self.shared_needed_playlist_uuids.read() {
            self.playlist_covers.retain(|id, _| needed.contains(id));
        }

        let mut missing_albums = Vec::new();
        for (id, size, url) in want_albums {
            if self.needs_album_cover(id, size) {
                if let Some(u) = url {
                    self.mark_album_cover_in_flight(id, size);
                    missing_albums.push((id, size, u));
                }
            }
        }

        let mut missing_artists = Vec::new();
        for (id, url) in want_artists {
            if !self.artist_covers.contains_key(&id)
                && !self.in_flight_artist_covers.contains(&id)
                && !self.failed_artist_covers.contains(&id)
            {
                if let Some(u) = url {
                    self.in_flight_artist_covers.insert(id);
                    missing_artists.push((id, u));
                }
            }
        }

        let mut missing_playlists = Vec::new();
        for (uuid, url) in want_playlists {
            if !self.playlist_covers.contains_key(&uuid)
                && !self.in_flight_playlist_covers.contains(&uuid)
                && !self.failed_playlist_covers.contains(&uuid)
            {
                if let Some(u) = url {
                    self.in_flight_playlist_covers.insert(uuid.clone());
                    missing_playlists.push((uuid, u));
                }
            }
        }

        (missing_albums, missing_artists, missing_playlists)
    }

    pub fn set_tab(&mut self, tab: NavTab) {
        self.current_tab = tab;
    }

    pub fn collection_count(&self, tab: CollectionTab) -> Option<u64> {
        match tab {
            CollectionTab::Tracks => {
                let compact_total = self.compact_tracks.len() as u64;
                if self.total_favorite_tracks > 0
                    || compact_total > 0
                    || self.tracks_fetched_count > 0
                    || self.tracks_reached_end
                {
                    Some(self.total_favorite_tracks.max(compact_total))
                } else {
                    None
                }
            }
            CollectionTab::Albums => {
                let compact_total = self.compact_albums.len() as u64;
                if self.total_favorite_albums > 0
                    || compact_total > 0
                    || self.albums_fetched_count > 0
                    || self.albums_reached_end
                {
                    Some(self.total_favorite_albums.max(compact_total))
                } else {
                    None
                }
            }
            CollectionTab::Artists => {
                let compact_total = self.compact_artists.len() as u64;
                if self.total_favorite_artists > 0
                    || compact_total > 0
                    || self.artists_fetched_count > 0
                    || self.artists_reached_end
                {
                    Some(self.total_favorite_artists.max(compact_total))
                } else {
                    None
                }
            }
            CollectionTab::Playlists => {
                if self.total_collection_playlists > 0 || !self.collection_playlists.is_empty() {
                    Some(
                        self.total_collection_playlists
                            .max(self.collection_playlists.len() as u64),
                    )
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn set_favorites(&mut self, tracks: Vec<Track>) {
        self.total_favorite_tracks = tracks.len() as u64;
        self.tracks_fetched_count = tracks.len() as u32;
        self.tracks_next_offset = tracks.len() as u32;
        self.tracks_reached_end = true;
        self.favorite_tracks = tracks;
        for track in &self.favorite_tracks {
            self.favorite_track_ids.insert(track.id);
        }
        if let Some((col, dir)) = self.tracks_sort {
            Self::sort_track_list(&mut self.favorite_tracks, col, dir);
        }
        self.is_loading_favorites = false;
        self.is_loading_more_tracks = false;
        self.error_message = None;
    }

    pub fn set_favorites_page(&mut self, page: PaginatedPage<Track>) {
        self.tracks_fetched_count = page.items.len() as u32;
        self.tracks_next_offset = page.offset + page.limit;
        self.total_favorite_tracks = page.total;
        self.tracks_reached_end =
            page.items.is_empty() || (self.tracks_next_offset as u64) >= page.total;
        self.favorite_tracks = page.items;
        for track in &self.favorite_tracks {
            self.favorite_track_ids.insert(track.id);
        }
        if self.tracks_reached_end {
            self.total_favorite_tracks = self.favorite_tracks.len() as u64;
        }
        self.tracks_scroll_y = 0.0;
        self.is_loading_favorites = false;
        self.is_loading_more_tracks = false;
        self.error_message = None;
    }

    pub fn append_favorites(&mut self, page: PaginatedPage<Track>) {
        let incoming_count = page.items.len() as u32;
        self.tracks_fetched_count += incoming_count;
        self.tracks_next_offset = page.offset + page.limit;
        let mut added = 0;
        for track in page.items {
            if !self.favorite_tracks.iter().any(|t| t.id == track.id) {
                self.favorite_track_ids.insert(track.id);
                self.favorite_tracks.push(track);
                added += 1;
            }
        }
        self.total_favorite_tracks = page.total;
        self.tracks_reached_end = incoming_count == 0
            || (self.tracks_next_offset as u64) >= page.total
            || (added == 0 && incoming_count > 0);
        if self.tracks_reached_end {
            self.total_favorite_tracks = self.favorite_tracks.len() as u64;
        }
        self.is_loading_more_tracks = false;
        self.error_message = None;
    }

    pub fn set_favorite_track_ids(&mut self, ids: HashSet<u64>) {
        self.favorite_track_ids = ids;
        self.favorite_track_ids_loaded = true;
        self.is_syncing_favorite_track_ids = false;
    }

    pub fn set_favorite_album_ids(&mut self, ids: HashSet<u64>) {
        self.favorite_album_ids = ids;
        self.favorite_album_ids_loaded = true;
        self.is_syncing_favorite_album_ids = false;
    }

    /// Check if a track is in the user's favorites collection.
    pub fn is_track_favorite(&self, track_id: u64) -> bool {
        self.favorite_track_ids.contains(&track_id)
    }

    /// Optimistically toggle a track's favorite state.
    /// Returns true if newly favorited, false if newly unfavorited.
    /// Does not mutate `favorite_tracks` list directly so unliked songs remain visible in the grid.
    pub fn toggle_track_favorite(&mut self, track_id: u64) -> bool {
        if self.favorite_track_ids.contains(&track_id) {
            self.favorite_track_ids.remove(&track_id);
            false
        } else {
            self.favorite_track_ids.insert(track_id);
            true
        }
    }

    /// Explicitly set or rollback a track's favorite state.
    pub fn set_track_favorite(&mut self, track_id: u64, is_fav: bool) {
        if is_fav {
            self.favorite_track_ids.insert(track_id);
        } else {
            self.favorite_track_ids.remove(&track_id);
        }
    }

    pub fn has_more_tracks(&self) -> bool {
        !self.tracks_reached_end && (self.tracks_next_offset as u64) < self.total_favorite_tracks
    }

    pub fn set_albums(&mut self, albums: Vec<Album>) {
        self.total_favorite_albums = albums.len() as u64;
        self.albums_fetched_count = albums.len() as u32;
        self.albums_next_offset = albums.len() as u32;
        self.albums_reached_end = true;
        self.favorite_albums = albums;
        for album in &self.favorite_albums {
            self.favorite_album_ids.insert(album.id);
        }
        self.is_loading_albums = false;
        self.is_loading_more_albums = false;
        self.error_message = None;
    }

    pub fn set_albums_page(&mut self, page: PaginatedPage<Album>) {
        self.albums_fetched_count = page.items.len() as u32;
        self.albums_next_offset = page.offset + page.limit;
        self.total_favorite_albums = page.total;
        self.albums_reached_end =
            page.items.is_empty() || (self.albums_next_offset as u64) >= page.total;
        self.favorite_albums = page.items;
        for album in &self.favorite_albums {
            self.favorite_album_ids.insert(album.id);
        }
        if self.albums_reached_end {
            self.total_favorite_albums = self.favorite_albums.len() as u64;
        }
        self.albums_scroll_y = 0.0;
        self.failed_album_covers.clear();
        self.is_loading_albums = false;
        self.is_loading_more_albums = false;
        self.error_message = None;
    }

    pub fn set_all_albums(&mut self, albums: Vec<Album>, total: u64) {
        for album in &albums {
            self.favorite_album_ids.insert(album.id);
        }
        self.favorite_albums = albums;
        self.total_favorite_albums = total;
        self.albums_fetched_count = self.favorite_albums.len() as u32;
        self.albums_next_offset = self.favorite_albums.len() as u32;
        self.albums_reached_end = true;
        self.albums_fully_loaded = true;
        self.is_loading_albums = false;
        self.is_loading_more_albums = false;
        self.error_message = None;
    }

    pub fn set_track_search_query(&mut self, query: impl Into<String>) {
        self.track_search_query = query.into();
        self.tracks_scroll_y = 0.0;
    }

    pub fn clear_track_search(&mut self) {
        self.track_search_query.clear();
        self.tracks_scroll_y = 0.0;
    }

    pub fn filtered_favorite_tracks(&self) -> Vec<&Track> {
        let q = self.track_search_query.trim().to_lowercase();
        if q.is_empty() {
            return self.favorite_tracks.iter().collect();
        }
        self.favorite_tracks
            .iter()
            .filter(|track| {
                track.title.to_lowercase().contains(&q)
                    || track.artists_display().to_lowercase().contains(&q)
                    || track.album_title().to_lowercase().contains(&q)
                    || track.formatted_date_added().to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn set_all_tracks(&mut self, tracks: Vec<Track>, total: u64) {
        self.favorite_tracks = tracks;
        self.total_favorite_tracks = total;
        self.tracks_next_offset = self.favorite_tracks.len() as u32;
        self.tracks_fetched_count = self.favorite_tracks.len() as u32;
        self.tracks_reached_end = true;
        self.is_loading_favorites = false;
        self.is_loading_more_tracks = false;
        self.error_message = None;
    }

    pub fn set_album_search_query(&mut self, query: impl Into<String>) {
        self.album_search_query = query.into();
        self.albums_scroll_y = 0.0;
    }

    pub fn clear_album_search(&mut self) {
        self.album_search_query.clear();
        self.albums_scroll_y = 0.0;
    }

    pub fn filtered_favorite_albums(&self) -> Vec<&Album> {
        let q = self.album_search_query.trim().to_lowercase();
        if q.is_empty() {
            return self.favorite_albums.iter().collect();
        }
        self.favorite_albums
            .iter()
            .filter(|album| {
                album.title.to_lowercase().contains(&q)
                    || album.artists_display().to_lowercase().contains(&q)
                    || album.release_year().contains(&q)
            })
            .collect()
    }

    pub fn set_artist_search_query(&mut self, query: impl Into<String>) {
        self.artist_search_query = query.into();
        self.artists_scroll_y = 0.0;
    }

    pub fn clear_artist_search(&mut self) {
        self.artist_search_query.clear();
        self.artists_scroll_y = 0.0;
    }

    pub fn filtered_favorite_artists(&self) -> Vec<&Artist> {
        let q = self.artist_search_query.trim().to_lowercase();
        if q.is_empty() {
            return self.favorite_artists.iter().collect();
        }
        self.favorite_artists
            .iter()
            .filter(|artist| artist.name.to_lowercase().contains(&q))
            .collect()
    }

    pub fn search_compact_tracks(&self, query: &str) -> Vec<&CompactTrack> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        self.compact_tracks
            .iter()
            .filter(|track| words.iter().all(|w| track.search_key.contains(w)))
            .collect()
    }

    pub fn display_favorite_tracks(&self) -> Vec<DisplayTrack<'_>> {
        let q = self.track_search_query.trim();
        if q.is_empty() {
            self.favorite_tracks
                .iter()
                .map(DisplayTrack::Full)
                .collect()
        } else if !self.compact_tracks.is_empty() {
            self.search_compact_tracks(q)
                .into_iter()
                .map(DisplayTrack::Compact)
                .collect()
        } else {
            self.filtered_favorite_tracks()
                .into_iter()
                .map(DisplayTrack::Full)
                .collect()
        }
    }

    pub fn search_compact_albums(&self, query: &str) -> Vec<&CompactAlbum> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        self.compact_albums
            .iter()
            .filter(|album| words.iter().all(|w| album.search_key.contains(w)))
            .collect()
    }

    pub fn display_favorite_albums(&self) -> Vec<DisplayAlbum<'_>> {
        let q = self.album_search_query.trim();
        if q.is_empty() {
            self.favorite_albums
                .iter()
                .map(DisplayAlbum::Full)
                .collect()
        } else if !self.compact_albums.is_empty() {
            self.search_compact_albums(q)
                .into_iter()
                .map(DisplayAlbum::Compact)
                .collect()
        } else {
            self.filtered_favorite_albums()
                .into_iter()
                .map(DisplayAlbum::Full)
                .collect()
        }
    }

    pub fn search_compact_artists(&self, query: &str) -> Vec<&CompactArtist> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        self.compact_artists
            .iter()
            .filter(|artist| words.iter().all(|w| artist.search_key.contains(w)))
            .collect()
    }

    pub fn display_favorite_artists(&self) -> Vec<DisplayArtist<'_>> {
        let q = self.artist_search_query.trim();
        if q.is_empty() {
            self.favorite_artists
                .iter()
                .map(DisplayArtist::Full)
                .collect()
        } else if !self.compact_artists.is_empty() {
            self.search_compact_artists(q)
                .into_iter()
                .map(DisplayArtist::Compact)
                .collect()
        } else {
            self.filtered_favorite_artists()
                .into_iter()
                .map(DisplayArtist::Full)
                .collect()
        }
    }

    pub fn set_search_index(
        &mut self,
        tracks: Vec<CompactTrack>,
        albums: Vec<CompactAlbum>,
        artists: Vec<CompactArtist>,
    ) {
        for t in &tracks {
            self.favorite_track_ids.insert(t.id);
        }
        for a in &albums {
            self.favorite_album_ids.insert(a.id);
        }
        self.favorite_track_ids_loaded = true;
        self.favorite_album_ids_loaded = true;
        self.compact_tracks = tracks;
        self.compact_albums = albums;
        self.compact_artists = artists;
        self.is_indexing = false;
        self.is_indexed = true;
    }

    pub fn set_all_artists(&mut self, artists: Vec<Artist>, total: u64) {
        self.favorite_artists = artists;
        self.total_favorite_artists = total;
        self.artists_next_offset = self.favorite_artists.len() as u32;
        self.artists_fetched_count = self.favorite_artists.len() as u32;
        self.artists_reached_end = true;
        self.is_loading_artists = false;
        self.is_loading_more_artists = false;
        self.error_message = None;
    }

    pub fn select_album_sort(&mut self, col: AlbumSortColumn) {
        let (current_col, current_dir) = self.albums_sort;
        if current_col == col {
            self.albums_sort = (col, current_dir.toggle());
        } else {
            self.albums_sort = (col, col.default_direction());
        }
        self.albums_scroll_y = 0.0;
        self.is_loading_albums = true;
        self.is_loading_more_albums = false;
    }

    pub fn toggle_album_sort_menu(&mut self) {
        self.hovered_playlist_id = None;
        self.is_album_sort_menu_open = !self.is_album_sort_menu_open;
    }

    pub fn close_album_sort_menu(&mut self) {
        self.is_album_sort_menu_open = false;
    }

    pub fn has_active_overlay(&self) -> bool {
        self.is_create_playlist_modal_open
            || self.is_create_folder_modal_open
            || self.add_to_playlist_modal_target.is_some()
            || self.duplicate_track_prompt.is_some()
            || self.is_new_menu_open
            || self.is_playlist_sort_menu_open
            || self.is_album_sort_menu_open
            || self.track_context_menu.is_some()
    }

    pub fn open_track_context_menu(&mut self, track: Track, position: iced::Point) {
        self.close_album_sort_menu();
        self.close_playlist_sort_menu();
        self.close_new_menu();
        self.track_context_menu = Some(TrackContextMenuState {
            target: ContextMenuTarget::Track {
                track: Box::new(track),
                include_play_next: true,
            },
            position,
            anchor_above: false,
            is_add_to_playlist_open: false,
        });
    }

    pub fn open_playback_track_menu(&mut self, track: Track, position: iced::Point) {
        self.close_album_sort_menu();
        self.close_playlist_sort_menu();
        self.close_new_menu();
        self.track_context_menu = Some(TrackContextMenuState {
            target: ContextMenuTarget::Track {
                track: Box::new(track),
                include_play_next: false,
            },
            position,
            anchor_above: true,
            is_add_to_playlist_open: false,
        });
    }

    pub fn open_album_more_menu(
        &mut self,
        album: Album,
        tracks: Vec<Track>,
        position: iced::Point,
    ) {
        self.close_album_sort_menu();
        self.close_playlist_sort_menu();
        self.close_new_menu();
        self.track_context_menu = Some(TrackContextMenuState {
            target: ContextMenuTarget::Album {
                album: Box::new(album),
                tracks,
            },
            position,
            anchor_above: false,
            is_add_to_playlist_open: false,
        });
    }

    pub fn close_track_context_menu(&mut self) {
        self.track_context_menu = None;
    }

    /// Returns whether the grid right-click track context menu is currently open for `track_id`.
    #[inline]
    pub fn is_track_context_menu_open(&self, track_id: u64) -> bool {
        match self.track_context_menu {
            Some(ref menu) => matches!(
                menu.target,
                ContextMenuTarget::Track {
                    ref track,
                    include_play_next: true
                } if track.id == track_id
            ),
            None => false,
        }
    }

    /// Returns whether the bottom playback bar track options menu is currently open.
    #[inline]
    pub fn is_playback_track_menu_open(&self) -> bool {
        self.track_context_menu
            .as_ref()
            .is_some_and(TrackContextMenuState::is_playback_bar_menu)
    }

    /// Returns whether the album detail `...` menu is currently open for `album_id`.
    #[inline]
    pub fn is_album_more_menu_open(&self, album_id: u64) -> bool {
        self.track_context_menu
            .as_ref()
            .and_then(TrackContextMenuState::album)
            .is_some_and(|a| a.id == album_id)
    }

    pub fn set_add_to_playlist_submenu_open(&mut self, is_open: bool) {
        if let Some(ref mut menu) = self.track_context_menu {
            menu.is_add_to_playlist_open = is_open;
        }
    }

    pub fn toggle_add_to_playlist_submenu(&mut self) {
        if let Some(ref mut menu) = self.track_context_menu {
            menu.is_add_to_playlist_open = !menu.is_add_to_playlist_open;
        }
    }

    pub fn append_albums(&mut self, page: PaginatedPage<Album>) {
        let incoming_count = page.items.len() as u32;
        self.albums_fetched_count += incoming_count;
        self.albums_next_offset = page.offset + page.limit;
        let mut added = 0;
        for album in page.items {
            if !self.favorite_albums.iter().any(|a| a.id == album.id) {
                self.favorite_album_ids.insert(album.id);
                self.favorite_albums.push(album);
                added += 1;
            }
        }
        self.total_favorite_albums = page.total;
        self.albums_reached_end = incoming_count == 0
            || (self.albums_next_offset as u64) >= page.total
            || (added == 0 && incoming_count > 0);
        if self.albums_reached_end {
            self.total_favorite_albums = self.favorite_albums.len() as u64;
        }
        self.is_loading_more_albums = false;
        self.error_message = None;
    }

    /// Check if an album is in the user's favorites collection.
    pub fn is_album_favorite(&self, album_id: u64) -> bool {
        self.favorite_album_ids.contains(&album_id)
    }

    /// Optimistically toggle an album's favorite state.
    /// Returns true if newly favorited, false if newly unfavorited.
    /// Does not mutate `favorite_albums` list directly so unliked cards remain visible in the grid.
    pub fn toggle_album_favorite(&mut self, album_id: u64) -> bool {
        if self.favorite_album_ids.contains(&album_id) {
            self.favorite_album_ids.remove(&album_id);
            false
        } else {
            self.favorite_album_ids.insert(album_id);
            true
        }
    }

    /// Explicitly set or rollback an album's favorite state.
    pub fn set_album_favorite(&mut self, album_id: u64, is_fav: bool) {
        if is_fav {
            self.favorite_album_ids.insert(album_id);
        } else {
            self.favorite_album_ids.remove(&album_id);
        }
    }

    pub fn has_more_albums(&self) -> bool {
        !self.albums_reached_end && (self.albums_next_offset as u64) < self.total_favorite_albums
    }

    /// Retain only needed album covers and their tracked resolutions.
    pub fn retain_needed_album_covers(&mut self) {
        if let Ok(needed) = self.shared_needed_album_ids.read() {
            self.album_covers.retain(|id, _| needed.contains(id));
            self.album_cover_sizes.retain(|id, _| needed.contains(id));
        }
    }

    /// Clear all cached album covers, resolutions, and failure markers.
    pub fn clear_album_cover_cache(&mut self) {
        self.album_covers.clear();
        self.album_cover_sizes.clear();
        self.in_flight_covers.clear();
        self.in_flight_cover_sizes.clear();
        self.failed_album_covers.clear();
    }

    /// Returns `true` if `album_id` is missing or currently cached/in-flight below `min_size`.
    pub fn needs_album_cover(&self, album_id: u64, min_size: u32) -> bool {
        if self.failed_album_covers.contains(&album_id) {
            return false;
        }
        if self.album_covers.contains_key(&album_id) {
            let cached_size = self
                .album_cover_sizes
                .get(&album_id)
                .copied()
                .unwrap_or(u32::MAX);
            if cached_size >= min_size {
                return false;
            }
        }
        if self.in_flight_covers.contains(&album_id) {
            let inflight_size = self
                .in_flight_cover_sizes
                .get(&album_id)
                .copied()
                .unwrap_or(u32::MAX);
            if inflight_size >= min_size {
                return false;
            }
        }
        true
    }

    pub fn mark_album_cover_in_flight(&mut self, album_id: u64, size: u32) {
        self.in_flight_covers.insert(album_id);
        let entry = self.in_flight_cover_sizes.entry(album_id).or_insert(0);
        if size > *entry {
            *entry = size;
        }
    }

    pub fn finish_album_cover_in_flight(&mut self, album_id: u64, requested_size: u32) {
        let should_clear = self
            .in_flight_cover_sizes
            .get(&album_id)
            .copied()
            .is_none_or(|s| s <= requested_size);
        if should_clear {
            self.in_flight_covers.remove(&album_id);
            self.in_flight_cover_sizes.remove(&album_id);
        }
    }

    pub fn store_album_cover(
        &mut self,
        album_id: u64,
        requested_size: u32,
        handle: iced::widget::image::Handle,
    ) {
        let existing_size = if self.album_covers.contains_key(&album_id) {
            self.album_cover_sizes.get(&album_id).copied().unwrap_or(0)
        } else {
            0
        };
        if requested_size >= existing_size {
            self.album_covers.insert(album_id, handle);
            self.album_cover_sizes.insert(album_id, requested_size);
        }
    }

    /// Synchronize album covers with the visible viewport:
    /// 1. Evicts off-screen covers outside the visible window ± 2 buffer rows (keeping memory strictly bounded).
    /// 2. Returns a list of `(album_id, requested_size, cover_url)` for visible albums
    ///    that need fetching or upgrading to `ALBUM_GRID_COVER_SIZE`.
    pub fn sync_visible_album_covers(&mut self) -> Vec<(u64, u32, String)> {
        if self.favorite_albums.is_empty() && self.compact_albums.is_empty() {
            return Vec::new();
        }

        let filtered = self.display_favorite_albums();
        if filtered.is_empty() {
            self.visible_album_ids.clear();
            self.update_shared_needed_album_ids();
            self.retain_needed_album_covers();
            return Vec::new();
        }

        let (cols, _, cover_size) = self.calculate_album_grid_layout();
        let row_stride = cover_size + 100.0;

        let first_visible_row = (self.albums_scroll_y / row_stride).floor() as usize;
        let viewport_h = if self.albums_viewport_height > 0.0 {
            self.albums_viewport_height
        } else {
            800.0
        };
        let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);

        // Include 1 buffer row above and 2 buffer rows below
        let start_row = first_visible_row.saturating_sub(1);
        let end_row = first_visible_row + visible_rows + 2;

        let start_idx = start_row * cols;
        let end_idx = (end_row * cols).min(filtered.len());

        let visible_items: Vec<(u64, Option<String>)> = if start_idx < filtered.len() {
            filtered[start_idx..end_idx]
                .iter()
                .map(|a| (a.id(), a.cover_url(ALBUM_GRID_COVER_SIZE)))
                .collect()
        } else {
            Vec::new()
        };
        drop(filtered);

        let visible_ids: HashSet<u64> = visible_items.iter().map(|(id, _)| *id).collect();
        self.visible_album_ids = visible_ids;
        self.update_shared_needed_album_ids();

        // 1. Evict off-screen covers to keep memory bounded
        self.retain_needed_album_covers();

        // 2. Collect visible albums that need cover fetch or upgrade at crisp 640x640 resolution
        let mut missing_covers = Vec::new();
        for (album_id, cover_url) in visible_items {
            if self.needs_album_cover(album_id, ALBUM_GRID_COVER_SIZE) {
                if let Some(url) = cover_url {
                    self.mark_album_cover_in_flight(album_id, ALBUM_GRID_COVER_SIZE);
                    missing_covers.push((album_id, ALBUM_GRID_COVER_SIZE, url));
                }
            }
        }

        missing_covers
    }

    pub fn is_album_cover_needed(&self, album_id: u64) -> bool {
        if self.visible_album_ids.contains(&album_id) {
            return true;
        }
        if self.selected_album.as_ref().map(|a| a.id) == Some(album_id) {
            return true;
        }
        if self.selected_artist.is_some() && self.artist_albums.iter().any(|a| a.id == album_id) {
            return true;
        }
        if self.current_tab == NavTab::Search && self.search.visible_album_ids.contains(&album_id) {
            return true;
        }
        if self.is_queue_open && self.queue_visible_album_ids.contains(&album_id) {
            return true;
        }
        false
    }

    pub fn update_shared_needed_album_ids(&self) {
        if let Ok(mut lock) = self.shared_needed_album_ids.write() {
            lock.clear();
            lock.extend(&self.visible_album_ids);
            if let Some(ref selected) = self.selected_album {
                lock.insert(selected.id);
            }
            if self.selected_artist.is_some() {
                for a in &self.artist_albums {
                    lock.insert(a.id);
                }
            }
            if self.current_tab == NavTab::Search {
                lock.extend(&self.search.visible_album_ids);
            }
            if self.is_queue_open {
                lock.extend(&self.queue_visible_album_ids);
            }
        }
    }

    pub fn close_queue(&mut self) {
        self.is_queue_open = false;
        self.queue_drag = None;
        self.queue_drag_settle = None;
    }

    /// Synchronize album cover cache for tracks currently visible in the Queue view.
    pub fn sync_visible_queue_covers(&mut self, tracks: &[&Track]) -> Vec<(u64, u32, String)> {
        self.queue_visible_album_ids.clear();
        let mut missing = Vec::new();
        let mut seen = HashSet::new();

        for track in tracks {
            if let Some(ref album) = track.album {
                self.queue_visible_album_ids.insert(album.id);
                if !seen.insert(album.id) {
                    continue;
                }
                if self.needs_album_cover(album.id, ALBUM_THUMB_COVER_SIZE) {
                    if let Some(url) = album.cover_url(ALBUM_THUMB_COVER_SIZE) {
                        self.mark_album_cover_in_flight(album.id, ALBUM_THUMB_COVER_SIZE);
                        missing.push((album.id, ALBUM_THUMB_COVER_SIZE, url));
                    }
                }
            }
        }

        self.update_shared_needed_album_ids();
        missing
    }

    pub fn select_album(&mut self, album: Album) {
        self.close_artist_detail();
        self.selected_album = Some(album);
        self.albums_scroll_y = 0.0;
        self.update_shared_needed_album_ids();
        self.album_tracks.clear();
        self.album_tracks_sort = None;
        self.is_loading_album_tracks = true;
        self.error_message = None;
    }

    pub fn close_album_detail(&mut self) {
        self.selected_album = None;
        self.albums_scroll_y = 0.0;
        self.update_shared_needed_album_ids();
        self.album_tracks.clear();
        self.album_tracks_sort = None;
        self.is_loading_album_tracks = false;
    }

    pub fn set_album_tracks(&mut self, tracks: Vec<Track>) {
        self.album_tracks = tracks;
        self.album_tracks_sort = None;
        self.is_loading_album_tracks = false;
        self.error_message = None;
    }

    pub fn set_artists(&mut self, artists: Vec<Artist>) {
        self.total_favorite_artists = artists.len() as u64;
        self.artists_fetched_count = artists.len() as u32;
        self.artists_next_offset = artists.len() as u32;
        self.artists_reached_end = true;
        self.favorite_artists = artists;
        self.is_loading_artists = false;
        self.is_loading_more_artists = false;
        self.error_message = None;
    }

    pub fn set_artists_page(&mut self, page: PaginatedPage<Artist>) {
        self.artists_fetched_count = page.items.len() as u32;
        self.artists_next_offset = page.offset + page.limit;
        self.total_favorite_artists = page.total;
        self.artists_reached_end =
            page.items.is_empty() || (self.artists_next_offset as u64) >= page.total;
        self.favorite_artists = page.items;
        if self.artists_reached_end {
            self.total_favorite_artists = self.favorite_artists.len() as u64;
        }
        self.artists_scroll_y = 0.0;
        self.failed_artist_covers.clear();
        self.is_loading_artists = false;
        self.is_loading_more_artists = false;
        self.error_message = None;
    }

    pub fn append_artists(&mut self, page: PaginatedPage<Artist>) {
        let incoming_count = page.items.len() as u32;
        self.artists_fetched_count += incoming_count;
        self.artists_next_offset = page.offset + page.limit;
        let mut added = 0;
        for artist in page.items {
            if !self.favorite_artists.iter().any(|a| a.id == artist.id) {
                self.favorite_artists.push(artist);
                added += 1;
            }
        }
        self.total_favorite_artists = page.total;
        self.artists_reached_end = incoming_count == 0
            || (self.artists_next_offset as u64) >= page.total
            || (added == 0 && incoming_count > 0);
        if self.artists_reached_end {
            self.total_favorite_artists = self.favorite_artists.len() as u64;
        }
        self.is_loading_more_artists = false;
        self.error_message = None;
    }

    pub fn has_more_artists(&self) -> bool {
        !self.artists_reached_end && (self.artists_next_offset as u64) < self.total_favorite_artists
    }

    /// Synchronize artist avatar covers with the visible viewport:
    /// 1. Evicts off-screen covers outside the visible window ± 2 buffer rows.
    /// 2. Returns a list of `(artist_id, picture_url_320)` for visible artists that need cover loading.
    pub fn sync_visible_artist_covers(&mut self) -> Vec<(u64, String)> {
        if self.favorite_artists.is_empty() && self.compact_artists.is_empty() {
            return Vec::new();
        }

        let filtered = self.display_favorite_artists();
        if filtered.is_empty() {
            self.visible_artist_ids.clear();
            self.update_shared_needed_artist_ids();
            if let Ok(needed) = self.shared_needed_artist_ids.read() {
                self.artist_covers.retain(|id, _| needed.contains(id));
            }
            return Vec::new();
        }

        let (cols, _, avatar_size) = self.calculate_artist_grid_layout();
        let row_stride = avatar_size + 72.0;

        let first_visible_row = (self.artists_scroll_y / row_stride).floor() as usize;
        let viewport_h = if self.artists_viewport_height > 0.0 {
            self.artists_viewport_height
        } else {
            800.0
        };
        let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);

        let start_row = first_visible_row.saturating_sub(1);
        let end_row = first_visible_row + visible_rows + 2;

        let start_idx = start_row * cols;
        let end_idx = (end_row * cols).min(filtered.len());

        let visible_items: Vec<(u64, Option<String>)> = if start_idx < filtered.len() {
            filtered[start_idx..end_idx]
                .iter()
                .map(|a| (a.id(), a.picture_url(320)))
                .collect()
        } else {
            Vec::new()
        };
        drop(filtered);

        let visible_ids: HashSet<u64> = visible_items.iter().map(|(id, _)| *id).collect();
        self.visible_artist_ids = visible_ids;
        self.update_shared_needed_artist_ids();

        if let Ok(needed) = self.shared_needed_artist_ids.read() {
            self.artist_covers.retain(|id, _| needed.contains(id));
        }

        let mut missing_covers = Vec::new();
        for (artist_id, pic_url) in visible_items {
            if !self.artist_covers.contains_key(&artist_id)
                && !self.in_flight_artist_covers.contains(&artist_id)
                && !self.failed_artist_covers.contains(&artist_id)
            {
                if let Some(url) = pic_url {
                    self.in_flight_artist_covers.insert(artist_id);
                    missing_covers.push((artist_id, url));
                }
            }
        }

        missing_covers
    }

    pub fn is_artist_cover_needed(&self, artist_id: u64) -> bool {
        if self.visible_artist_ids.contains(&artist_id) {
            return true;
        }
        if self.selected_artist.as_ref().map(|a| a.id) == Some(artist_id) {
            return true;
        }
        if self.current_tab == NavTab::Search && self.search.visible_artist_ids.contains(&artist_id)
        {
            return true;
        }
        false
    }

    pub fn update_shared_needed_artist_ids(&self) {
        if let Ok(mut lock) = self.shared_needed_artist_ids.write() {
            lock.clear();
            lock.extend(&self.visible_artist_ids);
            if let Some(ref selected) = self.selected_artist {
                lock.insert(selected.id);
            }
            if self.current_tab == NavTab::Search {
                lock.extend(&self.search.visible_artist_ids);
            }
        }
    }

    pub fn select_artist(&mut self, artist: Artist) {
        self.close_album_detail();
        self.selected_artist = Some(artist);
        self.artists_scroll_y = 0.0;
        self.update_shared_needed_artist_ids();
        self.artist_bio = None;
        self.artist_top_tracks.clear();
        self.artist_top_tracks_expanded = false;
        self.artist_albums.clear();
        self.artist_discography_filter = DiscographyFilter::Album;
        self.is_loading_artist_profile = true;
        self.error_message = None;
    }

    pub fn close_artist_detail(&mut self) {
        self.selected_artist = None;
        self.artists_scroll_y = 0.0;
        self.update_shared_needed_artist_ids();
        self.update_shared_needed_album_ids();
        self.artist_bio = None;
        self.artist_top_tracks.clear();
        self.artist_top_tracks_expanded = false;
        self.artist_albums.clear();
        self.artist_discography_filter = DiscographyFilter::Album;
        self.is_loading_artist_profile = false;
    }

    pub fn toggle_artist_top_tracks_expanded(&mut self) {
        self.artist_top_tracks_expanded = !self.artist_top_tracks_expanded;
    }

    pub fn set_artist_profile(
        &mut self,
        bio: Option<String>,
        top_tracks: Vec<Track>,
        albums: Vec<Album>,
    ) {
        self.artist_bio = bio;
        self.artist_top_tracks = top_tracks;
        self.artist_albums = albums;
        self.is_loading_artist_profile = false;
        self.error_message = None;
        self.update_shared_needed_album_ids();

        // If the default/active filter has 0 items, gracefully switch to a category with items
        if !self.artist_albums.is_empty()
            && self.artist_discography_count(self.artist_discography_filter) == 0
        {
            if self.artist_discography_count(DiscographyFilter::Album) > 0 {
                self.artist_discography_filter = DiscographyFilter::Album;
            } else if self.artist_discography_count(DiscographyFilter::All) > 0 {
                self.artist_discography_filter = DiscographyFilter::All;
            } else if let Some(&filter) = DiscographyFilter::ALL
                .iter()
                .find(|&&f| self.artist_discography_count(f) > 0)
            {
                self.artist_discography_filter = filter;
            }
        }
    }

    /// Count how many artist albums match the given discography release type filter.
    pub fn artist_discography_count(&self, filter: DiscographyFilter) -> usize {
        self.artist_albums
            .iter()
            .filter(|a| filter.matches(a))
            .count()
    }

    /// Return references to the artist albums matching the active discography filter.
    pub fn filtered_artist_albums(&self) -> Vec<&Album> {
        self.artist_albums
            .iter()
            .filter(|a| self.artist_discography_filter.matches(a))
            .collect()
    }

    pub fn sort_favorite_tracks(&mut self, col: TrackSortColumn) {
        let direction = match self.tracks_sort {
            Some((current_col, current_dir)) if current_col == col => current_dir.toggle(),
            _ => SortDirection::Ascending,
        };
        self.tracks_sort = Some((col, direction));
        self.is_loading_favorites = true;
        self.is_loading_more_tracks = false;
    }

    pub fn sort_album_tracks(&mut self, col: TrackSortColumn) {
        let direction = match self.album_tracks_sort {
            Some((current_col, current_dir)) if current_col == col => current_dir.toggle(),
            _ => SortDirection::Ascending,
        };
        self.album_tracks_sort = Some((col, direction));
        Self::sort_track_list(&mut self.album_tracks, col, direction);
    }

    fn sort_track_list(tracks: &mut [Track], col: TrackSortColumn, direction: SortDirection) {
        tracks.sort_by(|a, b| {
            let cmp = match col {
                TrackSortColumn::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                TrackSortColumn::Artist => {
                    let a_artist = a.artists_display().to_lowercase();
                    let b_artist = b.artists_display().to_lowercase();
                    a_artist.cmp(&b_artist)
                }
                TrackSortColumn::Album => {
                    let a_album = a.album_title().to_lowercase();
                    let b_album = b.album_title().to_lowercase();
                    a_album.cmp(&b_album)
                }
                TrackSortColumn::DateAdded => {
                    let a_date = a.date_added.as_deref().unwrap_or("");
                    let b_date = b.date_added.as_deref().unwrap_or("");
                    a_date.cmp(b_date)
                }
                TrackSortColumn::Duration => a.duration.cmp(&b.duration),
            };
            match direction {
                SortDirection::Ascending => cmp,
                SortDirection::Descending => cmp.reverse(),
            }
        });
    }

    pub fn set_error(&mut self, error: impl Into<String>) {
        self.error_message = Some(error.into());
        self.is_loading_favorites = false;
        self.is_loading_more_tracks = false;
        self.is_loading_albums = false;
        self.is_loading_more_albums = false;
        self.is_loading_album_tracks = false;
        self.is_loading_artists = false;
        self.is_loading_more_artists = false;
        self.is_loading_artist_profile = false;
    }

    pub fn clear_error(&mut self) {
        self.error_message = None;
    }

    /// Calculate responsive column count, card width, and circular avatar size for artist grid.
    pub fn calculate_artist_grid_layout(&self) -> (usize, f32, f32) {
        self.calculate_album_grid_layout()
    }

    /// Calculate responsive column count, card width, and square cover size
    /// to maximize horizontal space utilization with a guaranteed minimum cover size.
    pub fn calculate_album_grid_layout(&self) -> (usize, f32, f32) {
        const MIN_COVER_SIZE: f32 = 160.0;
        const PADDING_INTERNAL: f32 = 20.0; // 10px on each side of card
        const MIN_CARD_WIDTH: f32 = MIN_COVER_SIZE + PADDING_INTERNAL; // 180.0
        const GRID_SPACING: f32 = 16.0;
        const SIDEBAR_WIDTH: f32 = 220.0;
        const VIEWPORT_PADDING: f32 = 48.0; // 24px padding on each side

        let available_width =
            (self.window_width - SIDEBAR_WIDTH - VIEWPORT_PADDING - crate::theme::SCROLLBAR_GUTTER)
                .max(MIN_CARD_WIDTH);
        let cols = (((available_width + GRID_SPACING) / (MIN_CARD_WIDTH + GRID_SPACING)).floor()
            as usize)
            .max(1);
        let card_width = ((available_width - (cols.saturating_sub(1) as f32) * GRID_SPACING)
            / (cols as f32))
            .clamp(180.0, 260.0);
        let cover_size = (card_width - PADDING_INTERNAL).max(MIN_COVER_SIZE);

        (cols, card_width, cover_size)
    }

    /// Calculate track column width budgets (title_width, artist_width, album_width)
    /// based on current viewport width, accounting for sidebar, gutters, padding, and fixed columns.
    pub fn calculate_track_column_widths(&self) -> (f32, f32, f32) {
        const SIDEBAR_WIDTH: f32 = 220.0;
        const VIEWPORT_PADDING: f32 = 48.0; // 24px left + 24px right
        const ROW_PADDING: f32 = 24.0; // 12px left + 12px right
        const FIXED_COLUMNS: f32 = 40.0 /* # */
            + 120.0 /* Date added */
            + 76.0 /* Duration */
            + 32.0 /* Heart icon */
            + (6.0 * 12.0) /* Spacing */;
        let total_fixed = SIDEBAR_WIDTH
            + VIEWPORT_PADDING
            + ROW_PADDING
            + crate::theme::SCROLLBAR_GUTTER
            + FIXED_COLUMNS;

        let available = (self.window_width - total_fixed).max(300.0);
        // Favorites table portions: Title (4/10), Artist (3/10), Album (3/10)
        let title_w = available * 0.40;
        let artist_w = available * 0.30;
        let album_w = available * 0.30;
        (title_w, artist_w, album_w)
    }

    /// Calculate album detail track column width budgets (title_width, artist_width)
    pub fn calculate_album_track_column_widths(&self) -> (f32, f32) {
        const SIDEBAR_WIDTH: f32 = 220.0;
        const VIEWPORT_PADDING: f32 = 48.0;
        const ROW_PADDING: f32 = 24.0;
        const FIXED_COLUMNS: f32 = 40.0 /* # */
            + 76.0 /* Duration */
            + 32.0 /* Heart icon */
            + (4.0 * 12.0) /* Spacing */;
        let total_fixed = SIDEBAR_WIDTH
            + VIEWPORT_PADDING
            + ROW_PADDING
            + crate::theme::SCROLLBAR_GUTTER
            + FIXED_COLUMNS;

        let available = (self.window_width - total_fixed).max(300.0);
        // Album detail table portions: Title (5/9), Artist (4/9)
        let title_w = available * (5.0 / 9.0);
        let artist_w = available * (4.0 / 9.0);
        (title_w, artist_w)
    }

    /// Calculate artist detail top track column width budgets (title_width, album_width)
    pub fn calculate_artist_top_track_column_widths(&self) -> (f32, f32) {
        const SIDEBAR_WIDTH: f32 = 220.0;
        const VIEWPORT_PADDING: f32 = 48.0;
        const ROW_PADDING: f32 = 24.0;
        const FIXED_COLUMNS: f32 = 40.0 /* # */
            + 76.0 /* Duration */
            + 32.0 /* Heart icon */
            + (4.0 * 12.0) /* Spacing */;
        let total_fixed = SIDEBAR_WIDTH
            + VIEWPORT_PADDING
            + ROW_PADDING
            + crate::theme::SCROLLBAR_GUTTER
            + FIXED_COLUMNS;

        let available = (self.window_width - total_fixed).max(300.0);
        // Artist top tracks table portions: Title (5/9), Album (4/9)
        let title_w = available * (5.0 / 9.0);
        let album_w = available * (4.0 / 9.0);
        (title_w, album_w)
    }

    pub fn select_playlist_sort(&mut self, col: PlaylistSortColumn) {
        let (current_col, current_dir) = self.playlists_sort;
        if current_col == col {
            self.playlists_sort = (col, current_dir.toggle());
        } else {
            self.playlists_sort = (col, col.default_direction());
        }
    }

    pub fn toggle_playlist_sort_menu(&mut self) {
        self.hovered_playlist_id = None;
        self.is_playlist_sort_menu_open = !self.is_playlist_sort_menu_open;
    }

    pub fn close_playlist_sort_menu(&mut self) {
        self.is_playlist_sort_menu_open = false;
    }

    pub fn toggle_new_menu(&mut self) {
        self.hovered_playlist_id = None;
        self.is_new_menu_open = !self.is_new_menu_open;
    }

    pub fn close_new_menu(&mut self) {
        self.is_new_menu_open = false;
    }

    pub fn display_playlists(&self) -> Vec<&PlaylistItem> {
        let mut items: Vec<&PlaylistItem> = self.collection_playlists.iter().collect();

        let query = self.playlist_search_query.trim().to_lowercase();
        if !query.is_empty() {
            items.retain(|item| {
                item.title().to_lowercase().contains(&query)
                    || match item {
                        PlaylistItem::Playlist(p) => {
                            p.creator_name().to_lowercase().contains(&query)
                        }
                        PlaylistItem::Folder(_) => false,
                    }
            });
        }

        let (col, dir) = self.playlists_sort;
        items.sort_by(|a, b| {
            let ordering = match col {
                PlaylistSortColumn::Title => {
                    a.title().to_lowercase().cmp(&b.title().to_lowercase())
                }
                PlaylistSortColumn::DateUpdated => {
                    let ts_a = a.updated_timestamp().unwrap_or("");
                    let ts_b = b.updated_timestamp().unwrap_or("");
                    ts_a.cmp(ts_b)
                }
                PlaylistSortColumn::DateCreated => {
                    let ts_a = a.created_timestamp().unwrap_or("");
                    let ts_b = b.created_timestamp().unwrap_or("");
                    ts_a.cmp(ts_b)
                }
            };
            if dir == SortDirection::Ascending {
                ordering
            } else {
                ordering.reverse()
            }
        });

        items
    }

    pub fn display_folder_playlists(&self) -> Vec<&PlaylistItem> {
        let mut items: Vec<&PlaylistItem> = self.folder_items.iter().collect();

        let query = self.playlist_search_query.trim().to_lowercase();
        if !query.is_empty() {
            items.retain(|item| {
                item.title().to_lowercase().contains(&query)
                    || match item {
                        PlaylistItem::Playlist(p) => {
                            p.creator_name().to_lowercase().contains(&query)
                        }
                        PlaylistItem::Folder(_) => false,
                    }
            });
        }

        let (col, dir) = self.playlists_sort;
        items.sort_by(|a, b| {
            let ordering = match col {
                PlaylistSortColumn::Title => {
                    a.title().to_lowercase().cmp(&b.title().to_lowercase())
                }
                PlaylistSortColumn::DateUpdated => {
                    let ts_a = a.updated_timestamp().unwrap_or("");
                    let ts_b = b.updated_timestamp().unwrap_or("");
                    ts_a.cmp(ts_b)
                }
                PlaylistSortColumn::DateCreated => {
                    let ts_a = a.created_timestamp().unwrap_or("");
                    let ts_b = b.created_timestamp().unwrap_or("");
                    ts_a.cmp(ts_b)
                }
            };
            if dir == SortDirection::Ascending {
                ordering
            } else {
                ordering.reverse()
            }
        });

        items
    }

    pub fn display_playlist_tracks(&self) -> Vec<&Track> {
        let mut tracks: Vec<&Track> = self.playlist_tracks.iter().collect();

        let query = self.playlist_track_search_query.trim().to_lowercase();
        if !query.is_empty() {
            tracks.retain(|t| {
                t.title.to_lowercase().contains(&query)
                    || t.artists_display().to_lowercase().contains(&query)
                    || t.album_title().to_lowercase().contains(&query)
            });
        }

        if let Some((col, dir)) = self.playlist_tracks_sort {
            tracks.sort_by(|a, b| {
                let ordering = match col {
                    TrackSortColumn::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                    TrackSortColumn::Artist => a
                        .artists_display()
                        .to_lowercase()
                        .cmp(&b.artists_display().to_lowercase()),
                    TrackSortColumn::Album => a
                        .album_title()
                        .to_lowercase()
                        .cmp(&b.album_title().to_lowercase()),
                    TrackSortColumn::Duration => a.duration.cmp(&b.duration),
                    TrackSortColumn::DateAdded => a.date_added.cmp(&b.date_added),
                };
                if dir == SortDirection::Ascending {
                    ordering
                } else {
                    ordering.reverse()
                }
            });
        }

        tracks
    }

    pub fn set_collection_playlists(&mut self, items: Vec<PlaylistItem>) {
        self.total_collection_playlists = items.len() as u64;
        self.collection_playlists = items;
        self.playlists_scroll_y = 0.0;
        self.failed_playlist_covers.clear();
        self.update_shared_needed_playlist_uuids();
        self.is_loading_playlists = false;
        self.error_message = None;
    }

    pub fn set_folder_items(&mut self, items: Vec<PlaylistItem>) {
        self.folder_items = items;
        self.playlists_scroll_y = 0.0;
        self.update_shared_needed_playlist_uuids();
        self.is_loading_folder_items = false;
        self.error_message = None;
    }

    pub fn set_playlist_tracks(&mut self, tracks: Vec<Track>) {
        self.playlist_tracks = tracks;
        self.is_loading_playlist_tracks = false;
        self.error_message = None;
    }

    pub fn select_playlist(&mut self, playlist: Playlist) {
        self.selected_playlist = Some(playlist);
        self.playlists_scroll_y = 0.0;
        self.update_shared_needed_playlist_uuids();
        self.playlist_tracks.clear();
        self.playlist_tracks_sort = None;
        self.playlist_track_search_query.clear();
        self.is_loading_playlist_tracks = true;
        self.error_message = None;
    }

    pub fn close_playlist_detail(&mut self) {
        self.selected_playlist = None;
        self.playlists_scroll_y = 0.0;
        self.update_shared_needed_playlist_uuids();
        self.playlist_tracks.clear();
        self.playlist_tracks_sort = None;
        self.playlist_track_search_query.clear();
        self.is_loading_playlist_tracks = false;
    }

    pub fn select_folder(&mut self, folder: Folder) {
        self.selected_folder = Some(folder);
        self.playlists_scroll_y = 0.0;
        self.update_shared_needed_playlist_uuids();
        self.folder_items.clear();
        self.is_loading_folder_items = true;
        self.error_message = None;
    }

    pub fn close_folder_detail(&mut self) {
        self.selected_folder = None;
        self.playlists_scroll_y = 0.0;
        self.update_shared_needed_playlist_uuids();
        self.folder_items.clear();
        self.is_loading_folder_items = false;
    }

    pub fn sort_playlist_tracks(&mut self, col: TrackSortColumn) {
        self.playlist_tracks_sort = match self.playlist_tracks_sort {
            Some((current_col, current_dir)) if current_col == col => {
                Some((col, current_dir.toggle()))
            }
            _ => Some((col, SortDirection::Ascending)),
        };
    }

    pub fn prompt_create_playlist(&mut self) {
        self.hovered_playlist_id = None;
        self.is_new_menu_open = false;
        self.is_create_playlist_modal_open = true;
        self.is_create_folder_modal_open = false;
        self.new_playlist_title.clear();
        self.new_playlist_description.clear();
    }

    pub fn prompt_create_playlist_with_target(&mut self, target: PlaylistAddTarget) {
        self.close_track_context_menu();
        self.close_all_playlists_modal();
        self.pending_playlist_add_target = Some(target);
        self.prompt_create_playlist();
    }

    pub fn prompt_create_folder(&mut self) {
        self.hovered_playlist_id = None;
        self.is_new_menu_open = false;
        self.is_create_folder_modal_open = true;
        self.is_create_playlist_modal_open = false;
        self.new_folder_name.clear();
    }

    pub fn close_create_modal(&mut self) {
        self.is_create_playlist_modal_open = false;
        self.is_create_folder_modal_open = false;
        self.new_playlist_title.clear();
        self.new_playlist_description.clear();
        self.new_folder_name.clear();
        self.pending_playlist_add_target = None;
    }

    pub fn set_user_playlists(&mut self, playlists: Vec<Playlist>) {
        self.user_playlists = playlists;
        self.sort_user_playlists_by_recency();
        self.user_playlists_loaded = true;
        self.is_loading_user_playlists = false;
    }

    /// Orders editable user playlists from most recent to least recent
    /// (`last_updated`, falling back to `created`, then title ascending).
    pub fn sort_user_playlists_by_recency(&mut self) {
        self.user_playlists.sort_by(|a, b| {
            let ts_a = a
                .last_updated
                .as_deref()
                .or(a.created.as_deref())
                .unwrap_or("");
            let ts_b = b
                .last_updated
                .as_deref()
                .or(b.created.as_deref())
                .unwrap_or("");
            ts_b.cmp(ts_a)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
    }

    pub fn open_all_playlists_modal(&mut self, target: PlaylistAddTarget) {
        self.close_track_context_menu();
        self.add_to_playlist_modal_target = Some(target);
        self.add_to_playlist_search_query.clear();
    }

    pub fn close_all_playlists_modal(&mut self) {
        self.add_to_playlist_modal_target = None;
        self.add_to_playlist_search_query.clear();
    }

    /// Returns user-owned playlists filtered case-insensitively by `add_to_playlist_search_query`.
    pub fn filtered_user_playlists(&self) -> Vec<&Playlist> {
        let query = self.add_to_playlist_search_query.trim().to_lowercase();
        self.user_playlists
            .iter()
            .filter(|p| query.is_empty() || p.title.to_lowercase().contains(&query))
            .collect()
    }

    /// Updates local playlist counts and recency timestamps when tracks are added.
    pub fn record_tracks_added_to_playlist(
        &mut self,
        playlist_uuid: &str,
        added_count: u32,
        updated_iso: &str,
    ) {
        if let Some(p) = self
            .user_playlists
            .iter_mut()
            .find(|p| p.uuid == playlist_uuid)
        {
            p.number_of_tracks = Some(p.number_of_tracks.unwrap_or(0).saturating_add(added_count));
            p.last_updated = Some(updated_iso.to_string());
        }
        self.sort_user_playlists_by_recency();

        for item in &mut self.collection_playlists {
            if let PlaylistItem::Playlist(p) = item {
                if p.uuid == playlist_uuid {
                    p.number_of_tracks =
                        Some(p.number_of_tracks.unwrap_or(0).saturating_add(added_count));
                    p.last_updated = Some(updated_iso.to_string());
                }
            }
        }
        if let Some(ref mut p) = self.selected_playlist {
            if p.uuid == playlist_uuid {
                p.number_of_tracks =
                    Some(p.number_of_tracks.unwrap_or(0).saturating_add(added_count));
                p.last_updated = Some(updated_iso.to_string());
            }
        }
    }

    pub fn set_playlist_action_feedback(
        &mut self,
        message: impl Into<String>,
        is_error: bool,
    ) -> u64 {
        self.playlist_feedback_gen = self.playlist_feedback_gen.wrapping_add(1);
        self.playlist_action_feedback = Some((message.into(), is_error));
        self.playlist_feedback_gen
    }

    pub fn clear_playlist_action_feedback(&mut self, gen_id: u64) {
        if self.playlist_feedback_gen == gen_id {
            self.playlist_action_feedback = None;
        }
    }

    pub fn sync_visible_playlist_covers(&mut self) -> Vec<(String, String)> {
        let items = if self.selected_folder.is_some() {
            self.display_folder_playlists()
        } else {
            self.display_playlists()
        };

        if items.is_empty() {
            self.visible_playlist_uuids.clear();
            self.update_shared_needed_playlist_uuids();
            if let Ok(needed) = self.shared_needed_playlist_uuids.read() {
                self.playlist_covers.retain(|uuid, _| needed.contains(uuid));
            }
            return Vec::new();
        }

        let (cols, _, cover_size) = self.calculate_album_grid_layout();
        let row_stride = cover_size + 100.0;

        let first_visible_row = (self.playlists_scroll_y / row_stride).floor() as usize;
        let viewport_h = if self.playlists_viewport_height > 0.0 {
            self.playlists_viewport_height
        } else {
            800.0
        };
        let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);

        let start_row = first_visible_row.saturating_sub(1);
        let end_row = first_visible_row + visible_rows + 2;

        let start_idx = start_row * cols;
        let end_idx = (end_row * cols).min(items.len());

        let visible_items: Vec<(String, Option<String>)> = if start_idx < items.len() {
            items[start_idx..end_idx]
                .iter()
                .filter_map(|item| match item {
                    PlaylistItem::Playlist(p) => Some((p.uuid.clone(), p.cover_url(320))),
                    PlaylistItem::Folder(_) => None,
                })
                .collect()
        } else {
            Vec::new()
        };

        let visible_ids: HashSet<String> = visible_items.iter().map(|(id, _)| id.clone()).collect();
        self.visible_playlist_uuids = visible_ids;
        self.update_shared_needed_playlist_uuids();

        if let Ok(needed) = self.shared_needed_playlist_uuids.read() {
            self.playlist_covers.retain(|id, _| needed.contains(id));
        }

        let mut missing_covers = Vec::new();
        for (uuid, cover_url) in visible_items {
            if !self.playlist_covers.contains_key(&uuid)
                && !self.in_flight_playlist_covers.contains(&uuid)
                && !self.failed_playlist_covers.contains(&uuid)
            {
                if let Some(url) = cover_url {
                    self.in_flight_playlist_covers.insert(uuid.clone());
                    missing_covers.push((uuid, url));
                }
            }
        }

        missing_covers
    }

    pub fn is_playlist_cover_needed(&self, uuid: &str) -> bool {
        if self.visible_playlist_uuids.contains(uuid) {
            return true;
        }
        if self.selected_playlist.as_ref().map(|p| p.uuid.as_str()) == Some(uuid) {
            return true;
        }
        if self.current_tab == NavTab::Search && self.search.visible_playlist_uuids.contains(uuid) {
            return true;
        }
        false
    }

    pub fn update_shared_needed_playlist_uuids(&self) {
        if let Ok(mut lock) = self.shared_needed_playlist_uuids.write() {
            lock.clear();
            lock.extend(self.visible_playlist_uuids.iter().cloned());
            if let Some(ref selected) = self.selected_playlist {
                lock.insert(selected.uuid.clone());
            }
            if self.current_tab == NavTab::Search {
                lock.extend(self.search.visible_playlist_uuids.iter().cloned());
            }
        }
    }

    /// Retrieve an album cover from primary cache or bounded hover-preview cache.
    pub fn get_album_preview_cover(&self, album_id: u64) -> Option<&iced::widget::image::Handle> {
        self.album_covers
            .get(&album_id)
            .or_else(|| self.hover_album_covers.get(&album_id))
    }

    /// Retrieve an artist portrait from primary cache or bounded hover-preview cache.
    pub fn get_artist_preview_cover(&self, artist_id: u64) -> Option<&iced::widget::image::Handle> {
        self.artist_covers
            .get(&artist_id)
            .or_else(|| self.hover_artist_covers.get(&artist_id))
    }

    /// Store an album cover in the bounded hover-preview cache, evicting oldest entries past `MAX_HOVER_CACHED_COVERS`.
    pub fn insert_hover_album_cover(&mut self, album_id: u64, handle: iced::widget::image::Handle) {
        Self::insert_bounded_hover_cover(
            &mut self.hover_album_covers,
            &mut self.hover_album_order,
            album_id,
            handle,
        );
    }

    /// Store an artist portrait in the bounded hover-preview cache, evicting oldest entries past `MAX_HOVER_CACHED_COVERS`.
    pub fn insert_hover_artist_cover(
        &mut self,
        artist_id: u64,
        handle: iced::widget::image::Handle,
    ) {
        Self::insert_bounded_hover_cover(
            &mut self.hover_artist_covers,
            &mut self.hover_artist_order,
            artist_id,
            handle,
        );
    }

    fn insert_bounded_hover_cover(
        map: &mut HashMap<u64, iced::widget::image::Handle>,
        order: &mut VecDeque<u64>,
        id: u64,
        handle: iced::widget::image::Handle,
    ) {
        if !map.contains_key(&id) {
            while map.len() >= MAX_HOVER_CACHED_COVERS {
                if let Some(oldest) = order.pop_front() {
                    map.remove(&oldest);
                } else {
                    break;
                }
            }
            order.push_back(id);
        }
        map.insert(id, handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_album_grid_layout_responsive_calculations() {
        let mut state = CatalogState::new();

        // Narrow window (800px)
        state.window_width = 800.0;
        let (cols, card_width, cover_size) = state.calculate_album_grid_layout();
        assert_eq!(cols, 2);
        assert!((180.0..=260.0).contains(&card_width));
        assert!(cover_size >= 160.0);

        // Standard window (1280px)
        state.window_width = 1280.0;
        let (cols, card_width, cover_size) = state.calculate_album_grid_layout();
        assert_eq!(cols, 5);
        assert!((180.0..=260.0).contains(&card_width));
        assert!(cover_size >= 160.0);

        // Ultrawide window (1920px)
        state.window_width = 1920.0;
        let (cols, card_width, cover_size) = state.calculate_album_grid_layout();
        assert_eq!(cols, 8);
        assert!((180.0..=260.0).contains(&card_width));
        assert!(cover_size >= 160.0);
    }

    #[test]
    fn test_track_column_widths_calculations() {
        let mut state = CatalogState::new();
        state.window_width = 1280.0;

        let (title_w, artist_w, album_w) = state.calculate_track_column_widths();
        assert!(title_w > 0.0);
        assert!(artist_w > 0.0);
        assert!(album_w > 0.0);
        assert!(title_w > artist_w);
        assert_eq!(artist_w, album_w);

        let (a_title_w, a_artist_w) = state.calculate_album_track_column_widths();
        assert!(a_title_w > 0.0);
        assert!(a_artist_w > 0.0);
        assert!(a_title_w > a_artist_w);
    }

    #[test]
    fn test_collection_tab_properties_and_counts() {
        assert_eq!(CollectionTab::ALL.len(), 6);
        assert!(CollectionTab::Albums.is_enabled());
        assert!(CollectionTab::Tracks.is_enabled());
        assert!(CollectionTab::Artists.is_enabled());
        assert!(CollectionTab::Playlists.is_enabled());
        assert!(!CollectionTab::MixesRadio.is_enabled());
        assert!(!CollectionTab::Videos.is_enabled());

        assert_eq!(CollectionTab::Albums.label(), "Albums");
        assert_eq!(CollectionTab::Tracks.label(), "Tracks");
        assert_eq!(CollectionTab::Artists.label(), "Artists");
        assert_eq!(CollectionTab::Playlists.label(), "Playlists");
        assert_eq!(CollectionTab::MixesRadio.label(), "Mixes & Radio");
        assert_eq!(CollectionTab::Videos.label(), "Videos");

        let mut state = CatalogState::new();
        // Initially no items loaded -> None
        assert_eq!(state.collection_count(CollectionTab::Tracks), None);
        assert_eq!(state.collection_count(CollectionTab::Albums), None);
        assert_eq!(state.collection_count(CollectionTab::Artists), None);

        let dummy_track = Track {
            id: 1,
            title: "Test".into(),
            duration: 180,
            track_number: Some(1),
            volume_number: None,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            artist: None,
            artists: vec![],
            album: None,
            explicit: false,
            replay_gain: None,
            date_added: None,
        };

        let dummy_album = Album {
            id: 1,
            title: "Test Album".into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        let dummy_artist = Artist {
            id: 1,
            name: "Test Artist".into(),
            picture: None,
        };

        // After tracks page loaded -> total count
        state.set_favorites_page(PaginatedPage {
            items: vec![dummy_track],
            offset: 0,
            limit: 30,
            total: 256,
        });
        assert_eq!(state.collection_count(CollectionTab::Tracks), Some(256));

        // After albums page loaded -> total count
        state.set_albums_page(PaginatedPage {
            items: vec![dummy_album],
            offset: 0,
            limit: 30,
            total: 42,
        });
        assert_eq!(state.collection_count(CollectionTab::Albums), Some(42));

        // After artists page loaded -> total count
        state.set_artists_page(PaginatedPage {
            items: vec![dummy_artist],
            offset: 0,
            limit: 30,
            total: 64,
        });
        assert_eq!(state.collection_count(CollectionTab::Artists), Some(64));
    }

    #[test]
    fn test_navigation_history_back_forward_stacks() {
        let mut history = NavigationHistory::new();
        assert_eq!(
            history.current(),
            &ViewRoute::Collection(CollectionTab::Tracks)
        );
        assert!(!history.can_go_back());
        assert!(!history.can_go_forward());

        history.navigate_to(ViewRoute::Collection(CollectionTab::Albums));
        assert_eq!(
            history.current(),
            &ViewRoute::Collection(CollectionTab::Albums)
        );
        assert!(history.can_go_back());
        assert!(!history.can_go_forward());

        let dummy_album = Album {
            id: 42,
            title: "Test Album".into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        history.navigate_to(ViewRoute::AlbumDetail(Box::new(dummy_album.clone())));
        assert_eq!(
            history.current(),
            &ViewRoute::AlbumDetail(Box::new(dummy_album.clone()))
        );
        assert!(history.can_go_back());

        // Back to Albums
        assert_eq!(
            history.go_back(),
            Some(&ViewRoute::Collection(CollectionTab::Albums))
        );
        assert!(history.can_go_forward());

        // Back to Tracks
        assert_eq!(
            history.go_back(),
            Some(&ViewRoute::Collection(CollectionTab::Tracks))
        );
        assert!(!history.can_go_back());
        assert!(history.can_go_forward());

        // Forward to Albums
        assert_eq!(
            history.go_forward(),
            Some(&ViewRoute::Collection(CollectionTab::Albums))
        );
        assert!(history.can_go_back());
        assert!(history.can_go_forward());

        // Forward to AlbumDetail
        assert_eq!(
            history.go_forward(),
            Some(&ViewRoute::AlbumDetail(Box::new(dummy_album)))
        );
        assert!(!history.can_go_forward());
    }

    #[test]
    fn test_navigation_history_no_duplicate_push() {
        let mut history = NavigationHistory::new();
        history.navigate_to(ViewRoute::Collection(CollectionTab::Tracks)); // Already on Tracks
        assert!(!history.can_go_back());
    }

    #[test]
    fn test_settings_tabs_and_history_navigation() {
        assert_eq!(
            SettingsTab::ALL,
            [
                SettingsTab::Streaming,
                SettingsTab::General,
                SettingsTab::Account,
                SettingsTab::About,
            ]
        );
        assert_eq!(SettingsTab::Streaming.label(), "Streaming");
        assert_eq!(SettingsTab::General.label(), "General");
        assert_eq!(SettingsTab::Account.label(), "Account");
        assert_eq!(SettingsTab::About.label(), "About");

        // Switching sub-tabs via replace_current must preserve back/forward stacks
        let mut history = NavigationHistory::new();
        history.navigate_to(ViewRoute::Search);
        history.navigate_to(ViewRoute::Settings(SettingsTab::Streaming));
        history.go_back(); // Current = Search, forward = [Settings(Streaming)]
        history.go_forward(); // Current = Settings(Streaming), back = [Collection(Tracks), Search]
        assert!(history.can_go_back());
        assert!(!history.can_go_forward());

        // Switching sub-tabs within Settings must not push onto back_stack
        history.replace_current(ViewRoute::Settings(SettingsTab::Account));
        assert_eq!(
            history.go_back(),
            Some(&ViewRoute::Search),
            "Back from Settings sub-tab must return to previous section"
        );
        assert_eq!(
            history.go_forward(),
            Some(&ViewRoute::Settings(SettingsTab::Account))
        );

        // Switching sub-tabs within Collection must preserve both back and forward stacks
        history.go_back(); // Search
        history.go_back(); // Collection(Tracks), forward = [Settings(Account), Search]
        history.replace_current(ViewRoute::Collection(CollectionTab::Albums));
        assert!(!history.can_go_back());
        assert!(history.can_go_forward());
        assert_eq!(history.go_forward(), Some(&ViewRoute::Search));

        // Entering a detail view after switching sub-tabs must push onto back_stack
        history.go_back(); // Collection(Albums)
        let folder = Folder {
            id: "f1".into(),
            name: "Folder".into(),
            total_number_of_items: 1,
            created_at: None,
            last_modified_at: None,
        };
        history.navigate_to(ViewRoute::FolderDetail(Box::new(folder.clone())));
        assert!(history.can_go_back());
        assert_eq!(
            history.go_back(),
            Some(&ViewRoute::Collection(CollectionTab::Albums))
        );
        assert_eq!(
            history.go_forward(),
            Some(&ViewRoute::FolderDetail(Box::new(folder)))
        );
    }

    #[test]
    fn test_navigation_history_forward_stack_cleared_on_new_route() {
        let mut history = NavigationHistory::new();
        history.navigate_to(ViewRoute::Collection(CollectionTab::Albums));
        history.go_back(); // Back to Tracks, forward has Albums
        assert!(history.can_go_forward());

        // New navigation clears forward
        history.navigate_to(ViewRoute::Search);
        assert!(!history.can_go_forward());
        assert_eq!(history.current(), &ViewRoute::Search);
    }

    #[test]
    fn test_pagination_has_more_and_append() {
        let mut state = CatalogState::new();

        let track1 = Track {
            id: 101,
            title: "Track 1".into(),
            duration: 180,
            track_number: Some(1),
            volume_number: None,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            artist: None,
            artists: vec![],
            album: None,
            explicit: false,
            replay_gain: None,
            date_added: None,
        };
        let track2 = Track {
            id: 102,
            title: "Track 2".into(),
            duration: 200,
            track_number: Some(2),
            volume_number: None,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            artist: None,
            artists: vec![],
            album: None,
            explicit: false,
            replay_gain: None,
            date_added: None,
        };

        let page1 = PaginatedPage {
            items: vec![track1.clone()],
            offset: 0,
            limit: 1,
            total: 2,
        };

        state.set_favorites_page(page1);
        assert_eq!(state.favorite_tracks.len(), 1);
        assert_eq!(state.total_favorite_tracks, 2);
        assert!(state.has_more_tracks());

        let page2 = PaginatedPage {
            items: vec![track2],
            offset: 1,
            limit: 1,
            total: 2,
        };

        state.append_favorites(page2);
        assert_eq!(state.favorite_tracks.len(), 2);
        assert_eq!(state.total_favorite_tracks, 2);
        assert!(!state.has_more_tracks());
    }

    #[test]
    fn test_pagination_with_delisted_tracks_does_not_halt_prematurely() {
        let mut state = CatalogState::new();

        let make_track = |id: u64| Track {
            id,
            title: format!("Track {id}"),
            duration: 180,
            track_number: Some(id as u32),
            volume_number: None,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            artist: None,
            artists: vec![],
            album: None,
            explicit: false,
            replay_gain: None,
            date_added: None,
        };

        // Page 1: items 1..=30, offset 0, limit 30, total 100
        let page1 = PaginatedPage {
            items: (1..=30).map(make_track).collect(),
            offset: 0,
            limit: 30,
            total: 100,
        };
        state.set_favorites_page(page1);
        assert_eq!(state.favorite_tracks.len(), 30);
        assert_eq!(state.tracks_next_offset, 30);
        assert!(state.has_more_tracks());
        assert!(!state.tracks_reached_end);

        // Page 2: Tidal filtered 2 delisted tracks in 30..60, returning only 28 items!
        // (This was the exact scenario where the app falsely stopped at 58 tracks)
        let page2 = PaginatedPage {
            items: (31..=58).map(make_track).collect(),
            offset: 30,
            limit: 30,
            total: 100,
        };
        state.append_favorites(page2);
        assert_eq!(state.favorite_tracks.len(), 58);
        assert_eq!(state.tracks_next_offset, 60);
        // Crucial: Must NOT halt pagination!
        assert!(!state.tracks_reached_end);
        assert!(state.has_more_tracks());

        // Page 3: items 59..=88, offset 60, limit 30, total 100
        let page3 = PaginatedPage {
            items: (59..=88).map(make_track).collect(),
            offset: 60,
            limit: 30,
            total: 100,
        };
        state.append_favorites(page3);
        assert_eq!(state.favorite_tracks.len(), 88);
        assert_eq!(state.tracks_next_offset, 90);
        assert!(!state.tracks_reached_end);
        assert!(state.has_more_tracks());

        // Page 4: final page, items 89..=98 (10 items), offset 90, limit 30, total 100
        let page4 = PaginatedPage {
            items: (89..=98).map(make_track).collect(),
            offset: 90,
            limit: 30,
            total: 100,
        };
        state.append_favorites(page4);
        assert_eq!(state.favorite_tracks.len(), 98);
        assert_eq!(state.tracks_next_offset, 120);
        // 120 >= 100 -> reached end!
        assert!(state.tracks_reached_end);
        assert!(!state.has_more_tracks());
        assert_eq!(state.total_favorite_tracks, 98);
    }

    #[test]
    fn test_sliding_window_cover_eviction_and_visible_range() {
        let mut state = CatalogState::new();
        state.window_width = 1280.0;
        state.albums_viewport_height = 800.0;

        let dummy_albums: Vec<Album> = (1..=100)
            .map(|i| Album {
                id: i,
                title: format!("Album {i}"),
                cover: Some(format!("hash_{i}")),
                artist: None,
                artists: vec![],
                release_date: None,
                number_of_tracks: None,
                duration: None,
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: None,
            })
            .collect();

        state.set_albums_page(PaginatedPage {
            items: dummy_albums,
            offset: 0,
            limit: 100,
            total: 100,
        });

        // 1. Initial position at scroll_y = 0.0
        state.albums_scroll_y = 0.0;
        let missing = state.sync_visible_album_covers();
        assert!(!missing.is_empty());
        // Should request top albums
        assert!(missing.iter().any(|(id, _, _)| *id == 1));
        assert!(state.shared_needed_album_ids.read().unwrap().contains(&1));
        assert!(state.visible_album_ids.contains(&1));

        // Simulate loaded handles for visible items
        for (id, _, _) in &missing {
            state.in_flight_covers.remove(id);
            // Using 1x1 dummy rgba handle
            let handle = iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255]);
            state.album_covers.insert(*id, handle);
        }
        let top_count = state.album_covers.len();
        assert!(top_count <= MAX_CACHED_COVERS);

        // 2. Scroll far down to row ~15 (scroll_y = 4000.0)
        state.albums_scroll_y = 4000.0;
        let missing_lower = state.sync_visible_album_covers();
        assert!(!missing_lower.is_empty());
        assert!(!state.shared_needed_album_ids.read().unwrap().contains(&1));
        assert!(!state.visible_album_ids.contains(&1));

        // Crucial test: album 1 (top of page) must have been evicted from album_covers!
        assert!(!state.album_covers.contains_key(&1));
        assert!(state.album_covers.len() <= MAX_CACHED_COVERS);

        // 3. Scroll back up to 0.0
        state.albums_scroll_y = 0.0;
        let missing_top_again = state.sync_visible_album_covers();
        // Album 1 must be requested again
        assert!(missing_top_again.iter().any(|(id, _, _)| *id == 1));
        assert!(state.shared_needed_album_ids.read().unwrap().contains(&1));
        assert!(state.visible_album_ids.contains(&1));
    }

    #[test]
    fn test_track_column_sorting() {
        let mut state = CatalogState::new();

        let track_a = Track {
            id: 1,
            title: "Bravo".into(),
            duration: 300,
            track_number: Some(1),
            volume_number: None,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            artist: Some(api::Artist {
                id: 10,
                name: "Charlie".into(),
                picture: None,
            }),
            artists: vec![],
            album: Some(api::Album {
                id: 100,
                title: "Delta".into(),
                cover: None,
                artist: None,
                artists: vec![],
                release_date: None,
                number_of_tracks: None,
                duration: None,
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: None,
            }),
            explicit: false,
            replay_gain: None,
            date_added: Some("2024-01-01T00:00:00Z".into()),
        };

        let track_b = Track {
            id: 2,
            title: "Alpha".into(),
            duration: 150,
            track_number: Some(2),
            volume_number: None,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            artist: Some(api::Artist {
                id: 20,
                name: "Zulu".into(),
                picture: None,
            }),
            artists: vec![],
            album: Some(api::Album {
                id: 200,
                title: "Echo".into(),
                cover: None,
                artist: None,
                artists: vec![],
                release_date: None,
                number_of_tracks: None,
                duration: None,
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: None,
            }),
            explicit: false,
            replay_gain: None,
            date_added: Some("2024-06-01T00:00:00Z".into()),
        };

        // Default sort is DateAdded Descending
        assert_eq!(
            state.tracks_sort,
            Some((TrackSortColumn::DateAdded, SortDirection::Descending))
        );

        state.set_favorites(vec![track_a.clone(), track_b.clone()]);
        // DateAdded Descending -> Track 2 (June), then Track 1 (January)
        assert_eq!(state.favorite_tracks[0].id, 2);
        assert_eq!(state.favorite_tracks[1].id, 1);

        // Favorite tracks sorting updates sort state and enters loading without mutating current rows locally
        state.sort_favorite_tracks(TrackSortColumn::DateAdded);
        assert_eq!(
            state.tracks_sort,
            Some((TrackSortColumn::DateAdded, SortDirection::Ascending))
        );
        assert!(state.is_loading_favorites);
        // Current tracks remain untouched until server fetch completes
        assert_eq!(state.favorite_tracks[0].id, 2);
        assert_eq!(state.favorite_tracks[1].id, 1);

        // Album tracks sort locally in-place
        state.set_album_tracks(vec![track_a, track_b]);

        // 1. Sort DateAdded Ascending -> Track 1 (Jan), then Track 2 (Jun)
        state.sort_album_tracks(TrackSortColumn::DateAdded);
        assert_eq!(
            state.album_tracks_sort,
            Some((TrackSortColumn::DateAdded, SortDirection::Ascending))
        );
        assert_eq!(state.album_tracks[0].id, 1);
        assert_eq!(state.album_tracks[1].id, 2);

        // 2. Sort Title Ascending -> Alpha (2), then Bravo (1)
        state.sort_album_tracks(TrackSortColumn::Title);
        assert_eq!(
            state.album_tracks_sort,
            Some((TrackSortColumn::Title, SortDirection::Ascending))
        );
        assert_eq!(state.album_tracks[0].id, 2);
        assert_eq!(state.album_tracks[1].id, 1);

        // 3. Toggle Title -> Descending -> Bravo (1), then Alpha (2)
        state.sort_album_tracks(TrackSortColumn::Title);
        assert_eq!(
            state.album_tracks_sort,
            Some((TrackSortColumn::Title, SortDirection::Descending))
        );
        assert_eq!(state.album_tracks[0].id, 1);
        assert_eq!(state.album_tracks[1].id, 2);

        // 4. Sort Artist Ascending -> Charlie (1), then Zulu (2)
        state.sort_album_tracks(TrackSortColumn::Artist);
        assert_eq!(
            state.album_tracks_sort,
            Some((TrackSortColumn::Artist, SortDirection::Ascending))
        );
        assert_eq!(state.album_tracks[0].id, 1);
        assert_eq!(state.album_tracks[1].id, 2);

        // 5. Sort Duration Ascending -> 150 (2), then 300 (1)
        state.sort_album_tracks(TrackSortColumn::Duration);
        assert_eq!(
            state.album_tracks_sort,
            Some((TrackSortColumn::Duration, SortDirection::Ascending))
        );
        assert_eq!(state.album_tracks[0].id, 2);
        assert_eq!(state.album_tracks[1].id, 1);
    }

    #[test]
    fn test_track_sort_column_and_direction_api_params() {
        assert_eq!(TrackSortColumn::Title.api_order_param(), "NAME");
        assert_eq!(TrackSortColumn::Artist.api_order_param(), "ARTIST");
        assert_eq!(TrackSortColumn::Album.api_order_param(), "ALBUM");
        assert_eq!(TrackSortColumn::DateAdded.api_order_param(), "DATE");
        assert_eq!(TrackSortColumn::Duration.api_order_param(), "LENGTH");

        assert_eq!(SortDirection::Ascending.api_direction_param(), "ASC");
        assert_eq!(SortDirection::Descending.api_direction_param(), "DESC");
    }

    #[test]
    fn test_artist_state_profile_and_sliding_window() {
        let mut state = CatalogState::new();
        state.window_width = 1280.0;
        state.artists_viewport_height = 800.0;

        let dummy_artists: Vec<Artist> = (1..=50)
            .map(|i| Artist {
                id: i,
                name: format!("Artist {i}"),
                picture: Some(format!("pic_hash_{i}")),
            })
            .collect();

        state.set_artists_page(PaginatedPage {
            items: dummy_artists,
            offset: 0,
            limit: 50,
            total: 50,
        });

        assert_eq!(state.favorite_artists.len(), 50);
        assert_eq!(state.total_favorite_artists, 50);
        assert!(!state.has_more_artists());

        // Initial sync at 0.0
        state.artists_scroll_y = 0.0;
        let missing = state.sync_visible_artist_covers();
        assert!(!missing.is_empty());
        assert!(missing.iter().any(|(id, _)| *id == 1));

        for (id, _) in &missing {
            let handle = iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255]);
            state.artist_covers.insert(*id, handle);
        }

        // Profile selection
        let selected = Artist {
            id: 99,
            name: "Main Artist".into(),
            picture: Some("main_pic".into()),
        };
        state.select_artist(selected.clone());
        assert_eq!(state.selected_artist.as_ref().map(|a| a.id), Some(99));
        assert!(state.is_loading_artist_profile);

        state.set_artist_profile(Some("Awesome biography".into()), vec![], vec![]);
        assert_eq!(state.artist_bio.as_deref(), Some("Awesome biography"));
        assert!(!state.is_loading_artist_profile);
        assert!(!state.artist_top_tracks_expanded);
        state.toggle_artist_top_tracks_expanded();
        assert!(state.artist_top_tracks_expanded);
        state.toggle_artist_top_tracks_expanded();
        assert!(!state.artist_top_tracks_expanded);

        state.close_artist_detail();
        assert!(state.selected_artist.is_none());
        assert!(!state.artist_top_tracks_expanded);
        assert_eq!(state.artist_discography_filter, DiscographyFilter::Album);
    }

    #[test]
    fn test_artist_discography_filters_and_counts() {
        let mut state = CatalogState::new();
        assert_eq!(state.artist_discography_filter, DiscographyFilter::Album);

        let make_album = |id: u64, title: &str, album_type: Option<&str>| Album {
            id,
            title: title.into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: Some("2024-01-01".into()),
            number_of_tracks: Some(10),
            duration: Some(1800),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: album_type.map(String::from),
        };

        let albums = vec![
            make_album(1, "Full Album 1", Some("ALBUM")),
            make_album(2, "Full Album 2", Some("ALBUM")),
            make_album(3, "Mini EP", Some("EP")),
            make_album(4, "Lead Single", Some("SINGLE")),
            make_album(5, "Second Single", Some("SINGLE")),
            make_album(6, "Greatest Hits", Some("COMPILATION")),
            make_album(7, "Default Untyped", None),
        ];

        state.artist_albums = albums;

        // Default untyped resolves to ALBUM via release_type()
        assert_eq!(state.artist_discography_count(DiscographyFilter::All), 7);
        assert_eq!(state.artist_discography_count(DiscographyFilter::Album), 3);
        assert_eq!(state.artist_discography_count(DiscographyFilter::Ep), 1);
        assert_eq!(state.artist_discography_count(DiscographyFilter::Single), 2);
        assert_eq!(
            state.artist_discography_count(DiscographyFilter::Compilation),
            1
        );

        // Filtered albums match active selection
        state.artist_discography_filter = DiscographyFilter::Album;
        assert_eq!(state.filtered_artist_albums().len(), 3);

        state.artist_discography_filter = DiscographyFilter::Ep;
        assert_eq!(state.filtered_artist_albums().len(), 1);
        assert_eq!(state.filtered_artist_albums()[0].title, "Mini EP");

        state.artist_discography_filter = DiscographyFilter::Single;
        assert_eq!(state.filtered_artist_albums().len(), 2);

        state.artist_discography_filter = DiscographyFilter::Compilation;
        assert_eq!(state.filtered_artist_albums().len(), 1);
        assert_eq!(state.filtered_artist_albums()[0].title, "Greatest Hits");

        state.artist_discography_filter = DiscographyFilter::All;
        assert_eq!(state.filtered_artist_albums().len(), 7);

        // Selecting a new artist resets discography filter back to Album
        state.artist_discography_filter = DiscographyFilter::Single;
        state.select_artist(Artist {
            id: 88,
            name: "New Artist".into(),
            picture: None,
        });
        assert_eq!(state.artist_discography_filter, DiscographyFilter::Album);
    }

    #[test]
    fn test_artist_profile_fallback_when_default_filter_empty() {
        let mut state = CatalogState::new();
        state.select_artist(Artist {
            id: 42,
            name: "Electronic Artist".into(),
            picture: None,
        });
        assert_eq!(state.artist_discography_filter, DiscographyFilter::Album);

        let make_single = |id: u64, title: &str| Album {
            id,
            title: title.into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: Some("2024-01-01".into()),
            number_of_tracks: Some(1),
            duration: Some(200),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: Some("SINGLE".into()),
        };

        // Artist only has singles, no full studio albums
        let singles = vec![make_single(1, "Single A"), make_single(2, "Single B")];
        state.set_artist_profile(None, vec![], singles);

        // Active discography filter automatically falls back to All because Album is empty
        assert_eq!(state.artist_discography_filter, DiscographyFilter::All);
        assert_eq!(state.filtered_artist_albums().len(), 2);
    }

    #[test]
    fn test_navigation_history_artist_detail() {
        let mut history = NavigationHistory::new();
        let artist = Artist {
            id: 123,
            name: "Daft Punk".into(),
            picture: None,
        };

        history.navigate_to(ViewRoute::Collection(CollectionTab::Artists));
        history.navigate_to(ViewRoute::ArtistDetail(Box::new(artist.clone())));
        assert_eq!(
            history.current(),
            &ViewRoute::ArtistDetail(Box::new(artist.clone()))
        );
        assert!(history.can_go_back());

        assert_eq!(
            history.go_back(),
            Some(&ViewRoute::Collection(CollectionTab::Artists))
        );
        assert_eq!(
            history.go_forward(),
            Some(&ViewRoute::ArtistDetail(Box::new(artist)))
        );
    }

    #[test]
    fn test_navigation_history_queue_route() {
        let mut history = NavigationHistory::new();
        assert_eq!(
            history.current(),
            &ViewRoute::Collection(CollectionTab::Tracks)
        );

        history.navigate_to(ViewRoute::Queue);
        assert_eq!(history.current(), &ViewRoute::Queue);
        assert!(history.can_go_back());

        assert_eq!(
            history.go_back(),
            Some(&ViewRoute::Collection(CollectionTab::Tracks))
        );
        assert!(history.can_go_forward());
        assert_eq!(history.go_forward(), Some(&ViewRoute::Queue));
    }

    #[test]
    fn test_select_artist_and_album_mutual_exclusivity() {
        let mut state = CatalogState::new();

        let album = Album {
            id: 10,
            title: "Album A".into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        let artist = Artist {
            id: 20,
            name: "Artist B".into(),
            picture: None,
        };

        // Select album
        state.select_album(album.clone());
        assert!(state.selected_album.is_some());
        assert!(state.selected_artist.is_none());

        // Selecting artist must clear selected album
        state.select_artist(artist.clone());
        assert!(state.selected_artist.is_some());
        assert!(state.selected_album.is_none());

        // Selecting album again must clear selected artist
        state.select_album(album);
        assert!(state.selected_album.is_some());
        assert!(state.selected_artist.is_none());
    }

    #[test]
    fn test_track_favorite_toggle_optimistic_and_retention() {
        let mut state = CatalogState::new();

        let track1 = Track {
            id: 101,
            title: "Track 1".into(),
            duration: 200,
            track_number: Some(1),
            volume_number: Some(1),
            explicit: false,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            replay_gain: None,
            artist: None,
            artists: vec![],
            album: None,
            date_added: None,
        };
        let track2 = Track {
            id: 102,
            title: "Track 2".into(),
            duration: 180,
            track_number: Some(2),
            volume_number: Some(1),
            explicit: false,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            replay_gain: None,
            artist: None,
            artists: vec![],
            album: None,
            date_added: None,
        };

        // Populate favorites
        state.set_favorites(vec![track1.clone(), track2.clone()]);
        assert_eq!(state.favorite_tracks.len(), 2);
        assert!(state.is_track_favorite(101));
        assert!(state.is_track_favorite(102));

        // Optimistically unlike track 101
        let is_now_fav = state.toggle_track_favorite(101);
        assert!(!is_now_fav);
        assert!(!state.is_track_favorite(101));

        // Track must NOT be removed from favorite_tracks list (retention invariant)
        assert_eq!(state.favorite_tracks.len(), 2);
        assert_eq!(state.favorite_tracks[0].id, 101);

        // Optimistically re-like track 101
        let is_now_fav = state.toggle_track_favorite(101);
        assert!(is_now_fav);
        assert!(state.is_track_favorite(101));
        assert_eq!(state.favorite_tracks.len(), 2);

        // Rollback / explicit set check
        state.set_track_favorite(101, false);
        assert!(!state.is_track_favorite(101));
        state.set_track_favorite(101, true);
        assert!(state.is_track_favorite(101));
    }

    #[test]
    fn test_album_favorite_toggle_optimistic_and_retention() {
        let mut state = CatalogState::new();

        let album1 = Album {
            id: 201,
            title: "Album 1".into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };
        let album2 = Album {
            id: 202,
            title: "Album 2".into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        // Populate favorites
        state.set_albums(vec![album1.clone(), album2.clone()]);
        assert_eq!(state.favorite_albums.len(), 2);
        assert!(state.is_album_favorite(201));
        assert!(state.is_album_favorite(202));

        // Optimistically unlike album 201
        let is_now_fav = state.toggle_album_favorite(201);
        assert!(!is_now_fav);
        assert!(!state.is_album_favorite(201));

        // Album must NOT be removed from favorite_albums list (retention invariant)
        assert_eq!(state.favorite_albums.len(), 2);
        assert_eq!(state.favorite_albums[0].id, 201);

        // Optimistically re-like album 201
        let is_now_fav = state.toggle_album_favorite(201);
        assert!(is_now_fav);
        assert!(state.is_album_favorite(201));
        assert_eq!(state.favorite_albums.len(), 2);

        // Rollback / explicit set check
        state.set_album_favorite(201, false);
        assert!(!state.is_album_favorite(201));
        state.set_album_favorite(201, true);
        assert!(state.is_album_favorite(201));
    }

    #[test]
    fn test_album_sort_column_properties_and_api_params() {
        assert_eq!(AlbumSortColumn::DateAdded.label(), "Date added");
        assert_eq!(AlbumSortColumn::DateAdded.api_order_param(), "DATE");
        assert_eq!(
            AlbumSortColumn::DateAdded.default_direction(),
            SortDirection::Descending
        );

        assert_eq!(AlbumSortColumn::Title.label(), "Title");
        assert_eq!(AlbumSortColumn::Title.api_order_param(), "NAME");
        assert_eq!(
            AlbumSortColumn::Title.default_direction(),
            SortDirection::Ascending
        );

        assert_eq!(AlbumSortColumn::Artist.label(), "Artist");
        assert_eq!(AlbumSortColumn::Artist.api_order_param(), "ARTIST");
        assert_eq!(
            AlbumSortColumn::Artist.default_direction(),
            SortDirection::Ascending
        );

        assert_eq!(AlbumSortColumn::ReleaseDate.label(), "Release date");
        assert_eq!(
            AlbumSortColumn::ReleaseDate.api_order_param(),
            "RELEASE_DATE"
        );
        assert_eq!(
            AlbumSortColumn::ReleaseDate.default_direction(),
            SortDirection::Descending
        );
    }

    #[test]
    fn test_album_sort_selection_and_direction_toggling() {
        let mut state = CatalogState::new();

        // Default is (DateAdded, Descending)
        assert_eq!(
            state.albums_sort,
            (AlbumSortColumn::DateAdded, SortDirection::Descending)
        );
        assert!(!state.is_album_sort_menu_open);

        // Open menu
        state.toggle_album_sort_menu();
        assert!(state.is_album_sort_menu_open);

        // Clicking the currently selected item toggles direction without closing menu
        state.select_album_sort(AlbumSortColumn::DateAdded);
        assert_eq!(
            state.albums_sort,
            (AlbumSortColumn::DateAdded, SortDirection::Ascending)
        );
        assert!(state.is_album_sort_menu_open);

        // Selecting a different column sets it to its default direction without closing menu
        state.select_album_sort(AlbumSortColumn::Title);
        assert_eq!(
            state.albums_sort,
            (AlbumSortColumn::Title, SortDirection::Ascending)
        );
        assert!(state.is_album_sort_menu_open);

        // Selecting Title again toggles direction to Descending
        state.select_album_sort(AlbumSortColumn::Title);
        assert_eq!(
            state.albums_sort,
            (AlbumSortColumn::Title, SortDirection::Descending)
        );
        assert!(state.is_album_sort_menu_open);

        // Explicit close
        state.close_album_sort_menu();
        assert!(!state.is_album_sort_menu_open);
    }

    #[test]
    fn test_collection_count_and_album_retention_during_sort() {
        let mut state = CatalogState::new();

        let album_a = Album {
            id: 1,
            title: "Album A".into(),
            cover: None,
            artist: None,
            artists: vec![],
            duration: Some(1800),
            number_of_tracks: Some(10),
            release_date: Some("2024-01-01".into()),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };
        let album_b = Album {
            id: 2,
            title: "Album B".into(),
            cover: None,
            artist: None,
            artists: vec![],
            duration: Some(2000),
            number_of_tracks: Some(12),
            release_date: Some("2024-02-01".into()),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        // Populate initial albums (e.g. 330 albums total)
        state.set_all_albums(vec![album_a.clone(), album_b.clone()], 330);
        assert_eq!(state.collection_count(CollectionTab::Albums), Some(330));
        assert_eq!(state.favorite_albums.len(), 2);

        // Change sort column: count must be retained optimistically, albums not cleared
        state.select_album_sort(AlbumSortColumn::Title);
        assert_eq!(state.collection_count(CollectionTab::Albums), Some(330));
        assert_eq!(state.favorite_albums.len(), 2);

        // When new data arrives with updated total (e.g. 332), update smoothly
        let album_c = Album {
            id: 3,
            title: "Album C".into(),
            cover: None,
            artist: None,
            artists: vec![],
            duration: Some(2200),
            number_of_tracks: Some(14),
            release_date: Some("2024-03-01".into()),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };
        state.set_all_albums(vec![album_a, album_b, album_c], 332);
        assert_eq!(state.collection_count(CollectionTab::Albums), Some(332));
        assert_eq!(state.favorite_albums.len(), 3);
    }

    #[test]
    fn test_album_search_filtering() {
        let mut state = CatalogState::new();

        let album_a = Album {
            id: 1,
            title: "Random Access Memories".into(),
            cover: None,
            artist: Some(api::models::track::Artist {
                id: 10,
                name: "Daft Punk".into(),
                picture: None,
            }),
            artists: vec![],
            release_date: Some("2013-05-17".into()),
            number_of_tracks: Some(13),
            duration: Some(4470),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        let album_b = Album {
            id: 2,
            title: "Discovery".into(),
            cover: None,
            artist: Some(api::models::track::Artist {
                id: 10,
                name: "Daft Punk".into(),
                picture: None,
            }),
            artists: vec![],
            release_date: Some("2001-03-12".into()),
            number_of_tracks: Some(14),
            duration: Some(3600),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        let album_c = Album {
            id: 3,
            title: "Currents".into(),
            cover: None,
            artist: Some(api::models::track::Artist {
                id: 20,
                name: "Tame Impala".into(),
                picture: None,
            }),
            artists: vec![],
            release_date: Some("2015-07-17".into()),
            number_of_tracks: Some(13),
            duration: Some(3060),
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        state.set_all_albums(vec![album_a, album_b, album_c], 3);
        assert_eq!(state.filtered_favorite_albums().len(), 3);

        // Filter by title substring (case-insensitive)
        state.set_album_search_query("memories");
        let results = state.filtered_favorite_albums();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Random Access Memories");

        // Filter by artist name
        state.set_album_search_query("daft punk");
        let results = state.filtered_favorite_albums();
        assert_eq!(results.len(), 2);

        // Filter by release year
        state.set_album_search_query("2015");
        let results = state.filtered_favorite_albums();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Currents");

        // Clear search
        state.clear_album_search();
        assert_eq!(state.filtered_favorite_albums().len(), 3);
    }

    #[test]
    fn test_sync_favorite_track_ids_preserves_album_view_likes() {
        let mut state = CatalogState::new();

        let mut ids = HashSet::new();
        ids.insert(999);
        ids.insert(888);

        state.set_favorite_track_ids(ids);
        assert!(state.favorite_track_ids_loaded);
        assert!(state.is_track_favorite(999));
        assert!(state.is_track_favorite(888));
        assert!(!state.is_track_favorite(777));
    }

    #[test]
    fn test_track_search_filtering() {
        let mut state = CatalogState::new();

        let track1 = Track {
            id: 1,
            title: "Bohemian Rhapsody".into(),
            duration: 354,
            artist: Some(api::models::track::Artist {
                id: 10,
                name: "Queen".into(),
                picture: None,
            }),
            artists: vec![],
            album: Some(Album {
                id: 100,
                title: "A Night at the Opera".into(),
                cover: None,
                artist: None,
                artists: vec![],
                release_date: Some("1975-11-21".into()),
                number_of_tracks: Some(12),
                duration: Some(2600),
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: None,
            }),
            date_added: Some("2024-05-10T12:00:00.000+0000".into()),
            track_number: Some(11),
            volume_number: Some(1),
            explicit: false,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            replay_gain: None,
        };

        let track2 = Track {
            id: 2,
            title: "Under Pressure".into(),
            duration: 248,
            artist: Some(api::models::track::Artist {
                id: 10,
                name: "Queen".into(),
                picture: None,
            }),
            artists: vec![],
            album: Some(Album {
                id: 101,
                title: "Hot Space".into(),
                cover: None,
                artist: None,
                artists: vec![],
                release_date: Some("1982-05-21".into()),
                number_of_tracks: Some(11),
                duration: Some(2500),
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: None,
            }),
            date_added: Some("2024-06-01T12:00:00.000+0000".into()),
            track_number: Some(11),
            volume_number: Some(1),
            explicit: false,
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            replay_gain: None,
        };

        state.set_all_tracks(vec![track1, track2], 2);
        assert_eq!(state.filtered_favorite_tracks().len(), 2);

        // Search by title substring
        state.set_track_search_query("bohemian");
        assert_eq!(state.filtered_favorite_tracks().len(), 1);
        assert_eq!(
            state.filtered_favorite_tracks()[0].title,
            "Bohemian Rhapsody"
        );

        // Search by album title
        state.set_track_search_query("hot space");
        assert_eq!(state.filtered_favorite_tracks().len(), 1);
        assert_eq!(state.filtered_favorite_tracks()[0].title, "Under Pressure");

        // Search by artist name (both match)
        state.set_track_search_query("queen");
        assert_eq!(state.filtered_favorite_tracks().len(), 2);

        // Clear search
        state.clear_track_search();
        assert_eq!(state.filtered_favorite_tracks().len(), 2);
    }

    #[test]
    fn test_artist_search_filtering() {
        let mut state = CatalogState::new();

        let artist1 = Artist {
            id: 1,
            name: "Radiohead".into(),
            picture: None,
        };
        let artist2 = Artist {
            id: 2,
            name: "Portishead".into(),
            picture: None,
        };
        let artist3 = Artist {
            id: 3,
            name: "Massive Attack".into(),
            picture: None,
        };

        state.set_all_artists(vec![artist1, artist2, artist3], 3);
        assert_eq!(state.filtered_favorite_artists().len(), 3);

        // Search matches substring in both Radiohead and Portishead
        state.set_artist_search_query("head");
        assert_eq!(state.filtered_favorite_artists().len(), 2);

        // Specific match
        state.set_artist_search_query("massive");
        assert_eq!(state.filtered_favorite_artists().len(), 1);
        assert_eq!(state.filtered_favorite_artists()[0].name, "Massive Attack");

        state.clear_artist_search();
        assert_eq!(state.filtered_favorite_artists().len(), 3);
    }

    #[test]
    fn test_navigation_history() {
        let mut history = NavigationHistory::new();
        assert_eq!(
            *history.current(),
            ViewRoute::Collection(CollectionTab::Tracks)
        );

        history.navigate_to(ViewRoute::Collection(CollectionTab::Albums));
        assert_eq!(
            *history.current(),
            ViewRoute::Collection(CollectionTab::Albums)
        );
        assert!(history.can_go_back());

        history.navigate_to(ViewRoute::Collection(CollectionTab::Artists));
        assert_eq!(
            *history.current(),
            ViewRoute::Collection(CollectionTab::Artists)
        );

        let prev = history.go_back();
        assert_eq!(prev, Some(&ViewRoute::Collection(CollectionTab::Albums)));
    }

    #[test]
    fn test_compact_search_indexing_and_multi_word_query() {
        let mut state = CatalogState::default();

        let track1 = CompactTrack {
            id: 101,
            title: Arc::from("Around The World"),
            duration: 429,
            artist_id: Some(10),
            artist_name: Arc::from("Daft Punk"),
            artists_display: Arc::from("Daft Punk"),
            artists: Vec::new(),
            album_id: Some(20),
            album_title: Arc::from("Homework"),
            album_cover: None,
            date_added: Some(Arc::from("2024-01-01T00:00:00Z")),
            audio_quality: Some(api::AudioQuality::Lossless),
            media_metadata: None,
            search_key: Arc::from("around the world daft punk homework"),
        };

        let track2 = CompactTrack {
            id: 102,
            title: Arc::from("Get Lucky"),
            duration: 369,
            artist_id: Some(10),
            artist_name: Arc::from("Daft Punk"),
            artists_display: Arc::from("Daft Punk"),
            artists: Vec::new(),
            album_id: Some(21),
            album_title: Arc::from("Random Access Memories"),
            album_cover: None,
            date_added: Some(Arc::from("2024-02-01T00:00:00Z")),
            audio_quality: Some(api::AudioQuality::Lossless),
            media_metadata: None,
            search_key: Arc::from("get lucky daft punk random access memories"),
        };

        let track3 = CompactTrack {
            id: 103,
            title: Arc::from("Let It Happen"),
            duration: 468,
            artist_id: Some(11),
            artist_name: Arc::from("Tame Impala"),
            artists_display: Arc::from("Tame Impala"),
            artists: Vec::new(),
            album_id: Some(22),
            album_title: Arc::from("Currents"),
            album_cover: None,
            date_added: Some(Arc::from("2024-03-01T00:00:00Z")),
            audio_quality: Some(api::AudioQuality::Lossless),
            media_metadata: None,
            search_key: Arc::from("let it happen tame impala currents"),
        };

        state.set_search_index(vec![track1, track2, track3], vec![], vec![]);
        assert!(state.is_indexed);
        assert!(!state.is_indexing);
        assert!(state.favorite_track_ids.contains(&101));
        assert!(state.favorite_track_ids.contains(&102));
        assert!(state.favorite_track_ids.contains(&103));

        // Single token search
        let results = state.search_compact_tracks("daft");
        assert_eq!(results.len(), 2);

        // Multi-word search in arbitrary word order
        let results = state.search_compact_tracks("punk world");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title.as_ref(), "Around The World");

        // Case-insensitive query
        let results = state.search_compact_tracks("TAME CURRENTS");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title.as_ref(), "Let It Happen");

        // Empty query returns empty
        assert!(state.search_compact_tracks("").is_empty());
    }

    #[test]
    fn test_display_tracks_paginated_to_compact_transition() {
        let mut state = CatalogState::default();

        let full_track = Track {
            id: 1,
            title: "Track One".into(),
            duration: 180,
            artist: Some(api::models::track::Artist {
                id: 1,
                name: "Artist A".into(),
                picture: None,
            }),
            artists: vec![],
            album: None,
            track_number: Some(1),
            volume_number: Some(1),
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            explicit: false,
            replay_gain: None,
            date_added: Some("2024-01-01".into()),
        };

        state.set_favorites_page(PaginatedPage {
            items: vec![full_track],
            offset: 0,
            limit: 50,
            total: 100,
        });

        // When search query is empty, displays paginated tracks
        let displayed = state.display_favorite_tracks();
        assert_eq!(displayed.len(), 1);
        assert_eq!(displayed[0].title(), "Track One");

        // Populate search index
        let compact_track = CompactTrack {
            id: 99,
            title: Arc::from("Secret Track"),
            duration: 200,
            artist_id: Some(2),
            artist_name: Arc::from("Artist B"),
            artists_display: Arc::from("Artist B"),
            artists: Vec::new(),
            album_id: None,
            album_title: Arc::from("Unknown Album"),
            album_cover: None,
            date_added: None,
            audio_quality: Some(api::AudioQuality::Lossless),
            media_metadata: None,
            search_key: Arc::from("secret track artist b unknown album"),
        };
        state.compact_tracks = vec![compact_track];

        // Search query active: transitions to compact search index results
        state.set_track_search_query("secret");
        let displayed_search = state.display_favorite_tracks();
        assert_eq!(displayed_search.len(), 1);
        assert_eq!(displayed_search[0].id(), 99);
        assert_eq!(displayed_search[0].title(), "Secret Track");

        // Clear search: reverts to paginated tracks
        state.clear_track_search();
        let displayed_cleared = state.display_favorite_tracks();
        assert_eq!(displayed_cleared.len(), 1);
        assert_eq!(displayed_cleared[0].id(), 1);
    }

    #[test]
    fn test_compact_album_and_artist_search() {
        let mut state = CatalogState::default();

        let album = CompactAlbum {
            id: 201,
            title: Arc::from("Discovery"),
            artist_id: Some(10),
            artist_name: Arc::from("Daft Punk"),
            artists_display: Arc::from("Daft Punk"),
            artists: Vec::new(),
            cover: Some(Arc::from("cover-hash")),
            release_year: Some(Arc::from("2001")),
            search_key: Arc::from("discovery daft punk 2001"),
        };

        let artist = CompactArtist {
            id: 10,
            name: Arc::from("Daft Punk"),
            picture: Some(Arc::from("pic-hash")),
            search_key: Arc::from("daft punk"),
        };

        state.set_search_index(vec![], vec![album], vec![artist]);

        assert_eq!(state.search_compact_albums("discovery").len(), 1);
        assert_eq!(state.search_compact_albums("2001").len(), 1);
        assert_eq!(state.search_compact_albums("nonexistent").len(), 0);

        assert_eq!(state.search_compact_artists("daft").len(), 1);
        assert_eq!(state.search_compact_artists("punk").len(), 1);
        assert_eq!(state.search_compact_artists("nonexistent").len(), 0);
    }

    #[test]
    fn test_compact_models_to_full_conversion() {
        let compact = CompactTrack {
            id: 777,
            title: Arc::from("Strobe"),
            duration: 637,
            artist_id: Some(88),
            artist_name: Arc::from("deadmau5"),
            artists_display: Arc::from("deadmau5, Rob Swire"),
            artists: vec![(88, Arc::from("deadmau5")), (89, Arc::from("Rob Swire"))],
            album_id: Some(99),
            album_title: Arc::from("For Lack of a Better Name"),
            album_cover: Some(Arc::from("cover-uuid")),
            date_added: Some(Arc::from("2024-05-10T12:00:00Z")),
            audio_quality: Some(api::AudioQuality::Lossless),
            media_metadata: Some(api::MediaMetadata {
                tags: vec!["LOSSLESS".into()],
            }),
            search_key: Arc::from("strobe deadmau5 rob swire for lack of a better name"),
        };

        let track = compact.to_track();
        assert_eq!(track.id, 777);
        assert_eq!(track.title, "Strobe");
        assert_eq!(track.duration, 637);
        assert_eq!(track.artist_name(), "deadmau5");
        assert_eq!(track.artists_display(), "deadmau5, Rob Swire");
        assert_eq!(track.all_artists().len(), 2);
        assert_eq!(track.album_title(), "For Lack of a Better Name");
        assert!(track.cover_url(160).is_some());
        assert!(track.supports_lossless());
        assert!(track
            .available_quality_tiers()
            .contains(&api::TidalQualityTier::High));
    }

    #[test]
    fn test_playlist_and_folder_state_management() {
        let mut state = CatalogState::new();

        assert_eq!(state.collection_count(CollectionTab::Playlists), None);

        let p1 = Playlist {
            uuid: "p1".into(),
            title: "Chill Vibes".into(),
            description: Some("relaxing".into()),
            creator: Some(api::PlaylistCreator {
                id: Some(10),
                name: Some("Azula".into()),
            }),
            duration: Some(1200),
            number_of_tracks: Some(10),
            number_of_videos: None,
            image: Some("img1".into()),
            square_image: None,
            custom_image_url: None,
            created: Some("2024-01-01T00:00:00Z".into()),
            last_updated: Some("2024-03-01T00:00:00Z".into()),
        };

        let f1 = Folder {
            id: "f1".into(),
            name: "Electronic".into(),
            total_number_of_items: 2,
            created_at: Some("2024-01-02T00:00:00Z".into()),
            last_modified_at: Some("2024-02-01T00:00:00Z".into()),
        };

        state.set_collection_playlists(vec![
            PlaylistItem::Playlist(p1.clone()),
            PlaylistItem::Folder(f1.clone()),
        ]);

        assert_eq!(state.collection_count(CollectionTab::Playlists), Some(2));
        assert_eq!(state.display_playlists().len(), 2);

        // Select playlist
        state.select_playlist(p1.clone());
        assert_eq!(
            state.selected_playlist.as_ref().map(|p| &p.uuid),
            Some(&"p1".to_string())
        );
        assert!(state.is_loading_playlist_tracks);

        state.close_playlist_detail();
        assert!(state.selected_playlist.is_none());
        assert!(!state.is_loading_playlist_tracks);

        // Select folder
        state.select_folder(f1.clone());
        assert_eq!(
            state.selected_folder.as_ref().map(|f| &f.id),
            Some(&"f1".to_string())
        );
        assert!(state.is_loading_folder_items);

        state.close_folder_detail();
        assert!(state.selected_folder.is_none());
        assert!(!state.is_loading_folder_items);

        // Modals
        state.prompt_create_playlist();
        assert!(state.is_create_playlist_modal_open);
        assert!(!state.is_create_folder_modal_open);
        state.close_create_modal();
        assert!(!state.is_create_playlist_modal_open);

        state.prompt_create_folder();
        assert!(state.is_create_folder_modal_open);
        state.close_create_modal();
        assert!(!state.is_create_folder_modal_open);
    }

    #[test]
    fn test_playlist_sorting_and_filtering() {
        let mut state = CatalogState::new();

        let p1 = Playlist {
            uuid: "p1".into(),
            title: "Alpha".into(),
            description: None,
            creator: Some(api::PlaylistCreator {
                id: Some(1),
                name: Some("Alice".into()),
            }),
            duration: Some(100),
            number_of_tracks: Some(5),
            number_of_videos: None,
            image: None,
            square_image: None,
            custom_image_url: None,
            created: Some("2023-01-01T00:00:00Z".into()),
            last_updated: Some("2024-05-01T00:00:00Z".into()),
        };

        let p2 = Playlist {
            uuid: "p2".into(),
            title: "Beta".into(),
            description: None,
            creator: Some(api::PlaylistCreator {
                id: Some(2),
                name: Some("Bob".into()),
            }),
            duration: Some(200),
            number_of_tracks: Some(8),
            number_of_videos: None,
            image: None,
            square_image: None,
            custom_image_url: None,
            created: Some("2024-01-01T00:00:00Z".into()),
            last_updated: Some("2024-01-01T00:00:00Z".into()),
        };

        state
            .set_collection_playlists(vec![PlaylistItem::Playlist(p1), PlaylistItem::Playlist(p2)]);

        // Default: DateUpdated Descending -> Alpha ("2024-05") before Beta ("2024-01")
        let displayed = state.display_playlists();
        assert_eq!(displayed[0].title(), "Alpha");
        assert_eq!(displayed[1].title(), "Beta");

        // Sort by Title
        state.select_playlist_sort(PlaylistSortColumn::Title);
        assert_eq!(
            state.playlists_sort,
            (PlaylistSortColumn::Title, SortDirection::Ascending)
        );
        let displayed = state.display_playlists();
        assert_eq!(displayed[0].title(), "Alpha");
        assert_eq!(displayed[1].title(), "Beta");

        // Toggle Title -> Descending
        state.select_playlist_sort(PlaylistSortColumn::Title);
        assert_eq!(
            state.playlists_sort,
            (PlaylistSortColumn::Title, SortDirection::Descending)
        );
        let displayed = state.display_playlists();
        assert_eq!(displayed[0].title(), "Beta");
        assert_eq!(displayed[1].title(), "Alpha");

        // Filter by search query
        state.playlist_search_query = "bob".into();
        let displayed = state.display_playlists();
        assert_eq!(displayed.len(), 1);
        assert_eq!(displayed[0].title(), "Beta");

        state.playlist_search_query = "alph".into();
        let displayed = state.display_playlists();
        assert_eq!(displayed.len(), 1);
        assert_eq!(displayed[0].title(), "Alpha");
    }

    #[test]
    fn test_has_active_overlay_and_hover_reset() {
        let mut state = CatalogState::new();
        assert!(!state.has_active_overlay());

        state.hovered_playlist_id = Some("test-uuid".into());
        state.toggle_new_menu();
        assert!(state.has_active_overlay());
        assert_eq!(state.hovered_playlist_id, None);

        state.close_new_menu();
        assert!(!state.has_active_overlay());

        state.hovered_playlist_id = Some("test-uuid".into());
        state.prompt_create_playlist();
        assert!(state.has_active_overlay());
        assert_eq!(state.hovered_playlist_id, None);

        state.close_create_modal();
        assert!(!state.has_active_overlay());

        state.hovered_playlist_id = Some("test-uuid".into());
        state.prompt_create_folder();
        assert!(state.has_active_overlay());
        assert_eq!(state.hovered_playlist_id, None);

        state.close_create_modal();
        assert!(!state.has_active_overlay());

        state.hovered_playlist_id = Some("test-uuid".into());
        state.toggle_playlist_sort_menu();
        assert!(state.has_active_overlay());
        assert_eq!(state.hovered_playlist_id, None);

        state.close_playlist_sort_menu();
        assert!(!state.has_active_overlay());

        state.hovered_playlist_id = Some("test-uuid".into());
        state.toggle_album_sort_menu();
        assert!(state.has_active_overlay());
        assert_eq!(state.hovered_playlist_id, None);

        state.close_album_sort_menu();
        assert!(!state.has_active_overlay());
    }

    #[test]
    fn test_track_context_menu_open_and_active_track() {
        let mut state = CatalogState::new();
        assert!(!state.is_track_context_menu_open(42));
        assert!(!state.has_active_overlay());

        let track = Track {
            id: 42,
            title: "Test Track".into(),
            duration: 180,
            artist: None,
            artists: vec![],
            album: None,
            track_number: Some(1),
            volume_number: Some(1),
            audio_quality: None,
            media_metadata: None,
            audio_modes: vec![],
            explicit: false,
            replay_gain: None,
            date_added: None,
        };

        state.open_track_context_menu(track, iced::Point::new(100.0, 200.0));
        assert!(state.has_active_overlay());
        assert!(state.is_track_context_menu_open(42));
        assert!(!state.is_track_context_menu_open(999));
        assert!(!state.is_playback_track_menu_open());

        state.close_track_context_menu();
        assert!(!state.has_active_overlay());
        assert!(!state.is_track_context_menu_open(42));

        // Playback bar menu opens without Play next and anchors above button without highlighting table rows
        let pb_track = Track {
            id: 77,
            title: "Playback Track".into(),
            duration: 210,
            ..Default::default()
        };
        state.open_playback_track_menu(pb_track, iced::Point::new(150.0, 680.0));
        assert!(state.has_active_overlay());
        assert!(state.is_playback_track_menu_open());
        assert!(!state.is_track_context_menu_open(77));
        let menu = state.track_context_menu.as_ref().unwrap();
        assert!(!menu.include_play_next());
        assert!(menu.anchor_above);
    }

    #[test]
    fn test_user_playlists_recency_sorting_and_modal_search() {
        let make_playlist =
            |uuid: &str, title: &str, created: Option<&str>, updated: Option<&str>, count: u32| {
                Playlist {
                    uuid: uuid.into(),
                    title: title.into(),
                    description: None,
                    creator: None,
                    duration: None,
                    number_of_tracks: Some(count),
                    number_of_videos: None,
                    image: None,
                    square_image: None,
                    custom_image_url: None,
                    created: created.map(ToString::to_string),
                    last_updated: updated.map(ToString::to_string),
                }
            };

        let mut state = CatalogState::new();
        state.set_user_playlists(vec![
            make_playlist(
                "p1",
                "Old Rock",
                Some("2024-01-01T00:00:00Z"),
                Some("2024-02-01T00:00:00Z"),
                5,
            ),
            make_playlist(
                "p2",
                "Recent Ambient",
                Some("2025-05-01T00:00:00Z"),
                None,
                10,
            ),
            make_playlist(
                "p3",
                "Newest Jazz",
                Some("2023-01-01T00:00:00Z"),
                Some("2026-01-15T12:00:00Z"),
                2,
            ),
        ]);

        // Recency order: p3 (2026-01-15) -> p2 (created 2025-05-01) -> p1 (2024-02-01)
        assert_eq!(state.user_playlists[0].uuid, "p3");
        assert_eq!(state.user_playlists[1].uuid, "p2");
        assert_eq!(state.user_playlists[2].uuid, "p1");

        // Adding a track to p1 increments count and bubbles p1 to index 0
        state.record_tracks_added_to_playlist("p1", 1, "2026-11-20T16:00:00Z");
        assert_eq!(state.user_playlists[0].uuid, "p1");
        assert_eq!(state.user_playlists[0].number_of_tracks, Some(6));

        // Search filtering is case-insensitive
        assert_eq!(state.filtered_user_playlists().len(), 3);
        state.add_to_playlist_search_query = "jazz".into();
        let matches = state.filtered_user_playlists();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].uuid, "p3");

        state.add_to_playlist_search_query = "nonexistent".into();
        assert!(state.filtered_user_playlists().is_empty());
    }

    #[test]
    fn test_create_playlist_with_pending_track_and_duplicate_prompt_lifecycle() {
        let mut state = CatalogState::new();
        let track = Track {
            id: 505,
            title: "Pending Track".into(),
            ..Default::default()
        };

        state.prompt_create_playlist_with_target(PlaylistAddTarget::from_track(&track));
        assert!(state.is_create_playlist_modal_open);
        assert_eq!(
            state
                .pending_playlist_add_target
                .as_ref()
                .map(|t| t.track_ids.as_slice()),
            Some(&[505][..])
        );

        state.close_create_modal();
        assert!(!state.is_create_playlist_modal_open);
        assert!(state.pending_playlist_add_target.is_none());

        state.duplicate_track_prompt = Some(DuplicateTrackPrompt {
            playlist_uuid: "uuid-1".into(),
            playlist_title: "Chill Mix".into(),
            track_ids: vec![505],
        });
        assert!(state.has_active_overlay());
        state.duplicate_track_prompt = None;
        assert!(!state.has_active_overlay());
    }

    #[test]
    fn test_overlapping_scroll_preserves_in_flight_and_needed_ids() {
        let mut state = CatalogState::new();
        state.window_width = 1280.0;
        state.albums_viewport_height = 800.0;

        let dummy_albums: Vec<Album> = (1..=50)
            .map(|i| Album {
                id: i,
                title: format!("Album {i}"),
                cover: Some(format!("hash_{i}")),
                artist: None,
                artists: vec![],
                release_date: None,
                number_of_tracks: None,
                duration: None,
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: None,
            })
            .collect();

        state.set_albums_page(PaginatedPage {
            items: dummy_albums,
            offset: 0,
            limit: 50,
            total: 50,
        });

        // 1. Initial viewport fetch
        let missing1 = state.sync_visible_album_covers();
        assert!(missing1.iter().any(|(id, _, _)| *id == 5));
        assert!(state.in_flight_covers.contains(&5));
        assert!(state.shared_needed_album_ids.read().unwrap().contains(&5));

        // 2. Minor scroll by 50px (album 5 is still visible)
        state.albums_scroll_y = 50.0;
        let missing2 = state.sync_visible_album_covers();
        // Album 5 is in-flight, so it shouldn't be duplicated in missing2
        assert!(!missing2.iter().any(|(id, _, _)| *id == 5));
        // Album 5 MUST remain in in_flight_covers AND in shared_needed_album_ids
        assert!(state.in_flight_covers.contains(&5));
        assert!(state.shared_needed_album_ids.read().unwrap().contains(&5));
    }

    #[test]
    fn test_artist_discography_albums_marked_as_needed() {
        let mut state = CatalogState::new();
        let artist = Artist {
            id: 100,
            name: "Test Artist".into(),
            picture: None,
        };
        state.select_artist(artist);

        let discog_album = Album {
            id: 999,
            title: "Discography Album".into(),
            cover: Some("cover_999".into()),
            artist: None,
            artists: vec![],
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };

        state.set_artist_profile(None, vec![], vec![discog_album]);

        assert!(state.is_album_cover_needed(999));
        assert!(state.shared_needed_album_ids.read().unwrap().contains(&999));
    }

    #[test]
    fn test_scroll_y_reset_on_detail_and_folder_transitions() {
        let mut state = CatalogState::new();
        state.albums_scroll_y = 500.0;
        state.select_album(Album {
            id: 1,
            title: "Album".into(),
            cover: None,
            artist: None,
            artists: vec![],
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        });
        assert_eq!(state.albums_scroll_y, 0.0);

        state.albums_scroll_y = 300.0;
        state.close_album_detail();
        assert_eq!(state.albums_scroll_y, 0.0);

        state.playlists_scroll_y = 400.0;
        state.select_folder(Folder {
            id: "folder_1".into(),
            name: "Folder".into(),
            total_number_of_items: 0,
            created_at: None,
            last_modified_at: None,
        });
        assert_eq!(state.playlists_scroll_y, 0.0);

        state.playlists_scroll_y = 200.0;
        state.close_folder_detail();
        assert_eq!(state.playlists_scroll_y, 0.0);
    }

    #[test]
    fn test_search_tab_order_and_labels() {
        assert_eq!(
            SearchTab::ALL,
            [
                SearchTab::All,
                SearchTab::Albums,
                SearchTab::Tracks,
                SearchTab::Artists,
                SearchTab::Playlists,
            ]
        );
        assert_eq!(SearchTab::All.label(), "Top results");
        assert_eq!(SearchTab::Albums.label(), "Albums");
        assert_eq!(SearchTab::Tracks.label(), "Tracks");
        assert_eq!(SearchTab::Artists.label(), "Artists");
        assert_eq!(SearchTab::Playlists.label(), "Playlists");
    }

    #[test]
    fn test_hover_preview_cache_fallback_and_bounded_eviction() {
        let mut state = CatalogState::new();
        let handle = iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255]);

        // Primary album_covers lookup takes precedence
        state.album_covers.insert(100, handle.clone());
        assert!(state.get_album_preview_cover(100).is_some());

        // Bounded hover album cache evicts oldest past MAX_HOVER_CACHED_COVERS
        for id in 1..=(MAX_HOVER_CACHED_COVERS as u64 + 5) {
            state.insert_hover_album_cover(id, handle.clone());
        }
        assert_eq!(state.hover_album_covers.len(), MAX_HOVER_CACHED_COVERS);
        assert!(state.get_album_preview_cover(1).is_none());
        assert!(state
            .get_album_preview_cover(MAX_HOVER_CACHED_COVERS as u64 + 5)
            .is_some());

        // Artist hover cache follows same bounded rule
        for id in 1..=(MAX_HOVER_CACHED_COVERS as u64 + 3) {
            state.insert_hover_artist_cover(id, handle.clone());
        }
        assert_eq!(state.hover_artist_covers.len(), MAX_HOVER_CACHED_COVERS);
        assert!(state.get_artist_preview_cover(1).is_none());
        assert!(state
            .get_artist_preview_cover(MAX_HOVER_CACHED_COVERS as u64 + 3)
            .is_some());
    }

    #[test]
    fn test_search_item_card_subtitles_and_track_cover_needed() {
        let mut state = CatalogState::new();
        state.current_tab = NavTab::Search;

        let a1 = Artist {
            id: 1,
            name: "Daft Punk".into(),
            picture: None,
        };
        let a2 = Artist {
            id: 2,
            name: "Julian Casablancas".into(),
            picture: None,
        };
        let album = Album {
            id: 555,
            title: "Random Access Memories".into(),
            cover: Some("abc-def".into()),
            artist: Some(a1.clone()),
            artists: vec![a1.clone()],
            release_date: Some("2013-05-17".into()),
            number_of_tracks: Some(13),
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        };
        let track = Track {
            id: 777,
            title: "Instant Crush".into(),
            duration: 337,
            artist: Some(a1.clone()),
            artists: vec![a1.clone(), a2],
            album: Some(album.clone()),
            ..Default::default()
        };
        let playlist = Playlist {
            uuid: "pl-xyz".into(),
            title: "Synth Classics".into(),
            description: None,
            creator: Some(api::PlaylistCreator {
                id: Some(1),
                name: Some("Tidal Editor".into()),
            }),
            duration: None,
            number_of_tracks: Some(42),
            number_of_videos: None,
            image: None,
            square_image: None,
            custom_image_url: None,
            created: None,
            last_updated: None,
        };

        let artist_item = SearchItem::Artist(a1);
        assert_eq!(artist_item.card_subtitle_line1(), None);
        assert_eq!(artist_item.card_subtitle_line2(), None);

        let track_item = SearchItem::Track(track.clone());
        assert_eq!(
            track_item.card_subtitle_line1().as_deref(),
            Some("Track - Daft Punk, Julian Casablancas")
        );
        assert_eq!(track_item.card_subtitle_line2(), None);

        let album_item = SearchItem::Album(album);
        assert_eq!(
            album_item.card_subtitle_line1().as_deref(),
            Some("Album - Daft Punk")
        );
        assert_eq!(album_item.card_subtitle_line2().as_deref(), Some("2013"));

        let playlist_item = SearchItem::Playlist(playlist);
        assert_eq!(
            playlist_item.card_subtitle_line1().as_deref(),
            Some("Playlist - Tidal Editor")
        );
        assert_eq!(
            playlist_item.card_subtitle_line2().as_deref(),
            Some("42 tracks")
        );

        state.search.all_items.push(track_item);
        let (alb, _, _) = state.sync_visible_search_covers();
        assert_eq!(alb.len(), 1);
        assert!(state.is_album_cover_needed(555));

        // Verify round-robin interleaving when multiple items exist per category
        let global_multi = api::GlobalSearchResult {
            artists: Some(api::SearchResult {
                limit: 10,
                offset: 0,
                total_number_of_items: 2,
                items: vec![
                    Artist {
                        id: 1,
                        name: "Artist 1".into(),
                        picture: None,
                    },
                    Artist {
                        id: 2,
                        name: "Artist 2".into(),
                        picture: None,
                    },
                ],
            }),
            tracks: Some(api::SearchResult {
                limit: 10,
                offset: 0,
                total_number_of_items: 2,
                items: vec![
                    Track {
                        id: 10,
                        title: "Track 1".into(),
                        ..Default::default()
                    },
                    Track {
                        id: 11,
                        title: "Track 2".into(),
                        ..Default::default()
                    },
                ],
            }),
            albums: None,
            playlists: None,
        };
        state.set_search_results_all(global_multi);
        assert_eq!(state.search.all_items.len(), 4);
        assert_eq!(state.search.all_items[0].title(), "Artist 1");
        assert_eq!(state.search.all_items[1].title(), "Track 1");
        assert_eq!(state.search.all_items[2].title(), "Artist 2");
        assert_eq!(state.search.all_items[3].title(), "Track 2");
    }

    #[test]
    fn test_search_state_and_all_results_population() {
        let mut state = CatalogState::new();
        state.set_search_query("test query");
        assert_eq!(state.search.query, "test query");

        let global = api::GlobalSearchResult {
            artists: Some(api::SearchResult {
                limit: 10,
                offset: 0,
                total_number_of_items: 1,
                items: vec![Artist {
                    id: 1,
                    name: "Pink Floyd".into(),
                    picture: None,
                }],
            }),
            albums: Some(api::SearchResult {
                limit: 10,
                offset: 0,
                total_number_of_items: 1,
                items: vec![Album {
                    id: 101,
                    title: "The Dark Side of the Moon".into(),
                    cover: None,
                    release_date: Some("1973-03-01".into()),
                    artist: None,
                    artists: vec![],
                    number_of_tracks: Some(10),
                    duration: Some(2580),
                    audio_quality: None,
                    media_metadata: None,
                    explicit: false,
                    album_type: None,
                }],
            }),
            tracks: Some(api::SearchResult {
                limit: 10,
                offset: 0,
                total_number_of_items: 1,
                items: vec![Track {
                    id: 1001,
                    title: "Time".into(),
                    duration: 425,
                    artist: None,
                    artists: vec![],
                    album: None,
                    track_number: Some(4),
                    volume_number: Some(1),
                    audio_quality: None,
                    media_metadata: None,
                    audio_modes: vec![],
                    explicit: false,
                    replay_gain: None,
                    date_added: None,
                }],
            }),
            playlists: Some(api::SearchResult {
                limit: 10,
                offset: 0,
                total_number_of_items: 1,
                items: vec![Playlist {
                    uuid: "pl-1".into(),
                    title: "Psychedelic Rock".into(),
                    description: None,
                    creator: None,
                    duration: Some(3600),
                    number_of_tracks: Some(20),
                    number_of_videos: None,
                    image: None,
                    square_image: None,
                    custom_image_url: None,
                    created: None,
                    last_updated: None,
                }],
            }),
        };

        state.set_search_results_all(global);

        assert_eq!(state.search.all_items.len(), 4);
        assert_eq!(state.count_for_search_tab(SearchTab::All), None);
        assert_eq!(state.count_for_search_tab(SearchTab::Albums), Some(1));
        assert_eq!(state.count_for_search_tab(SearchTab::Tracks), Some(1));
        assert_eq!(state.count_for_search_tab(SearchTab::Artists), Some(1));
        assert_eq!(state.count_for_search_tab(SearchTab::Playlists), Some(1));

        // Test item fields
        assert_eq!(state.search.all_items[0].item_type_label(), "Artist");
        assert_eq!(state.search.all_items[0].title(), "Pink Floyd");

        assert_eq!(state.search.all_items[1].item_type_label(), "Track");
        assert_eq!(state.search.all_items[1].title(), "Time");

        assert_eq!(state.search.all_items[2].item_type_label(), "Album");
        assert_eq!(
            state.search.all_items[2].title(),
            "The Dark Side of the Moon"
        );

        assert_eq!(state.search.all_items[3].item_type_label(), "Playlist");
        assert_eq!(state.search.all_items[3].title(), "Psychedelic Rock");

        // Test clear
        state.clear_search();
        assert_eq!(state.search.query, "");
        assert!(state.search.all_items.is_empty());
        assert_eq!(state.count_for_search_tab(SearchTab::All), None);
    }

    #[test]
    fn test_search_pagination_reconciles_total_and_deduplicates() {
        let mut state = CatalogState::new();
        let req_id = state.begin_search("daft".into());
        assert_eq!(req_id, 1);
        state.set_search_tab(SearchTab::Tracks);

        let page1 = api::SearchResult {
            limit: 2,
            offset: 0,
            total_number_of_items: 5,
            items: vec![
                Track {
                    id: 10,
                    title: "One More Time".into(),
                    ..Default::default()
                },
                Track {
                    id: 11,
                    title: "Aerodynamic".into(),
                    ..Default::default()
                },
            ],
        };
        state.set_search_results_tracks(page1, false);
        assert_eq!(state.search.tracks.len(), 2);
        assert_eq!(state.count_for_search_tab(SearchTab::Tracks), Some(5));
        assert!(state.has_more_search_results());

        // Start loading next page
        let next = state.start_loading_more_search();
        assert_eq!(next, Some((req_id, 2)));
        assert!(state.is_loading_more_search_results());

        // Second page returns fewer than expected + duplicate (server reported 5, only 3 actually reachable)
        let page2 = api::SearchResult {
            limit: 2,
            offset: 2,
            total_number_of_items: 5,
            items: vec![
                Track {
                    id: 11,
                    title: "Aerodynamic".into(),
                    ..Default::default()
                },
                Track {
                    id: 12,
                    title: "Harder, Better, Faster, Stronger".into(),
                    ..Default::default()
                },
            ],
        };
        state.set_search_results_tracks(page2, true);
        assert_eq!(state.search.tracks.len(), 3);
        assert!(!state.is_loading_more_search_results());
        assert!(state.has_more_search_results());

        // Final page returns empty -> reached_end reconciles total to exact 3
        let page3 = api::SearchResult {
            limit: 2,
            offset: 4,
            total_number_of_items: 5,
            items: vec![],
        };
        state.set_search_results_tracks(page3, true);
        assert!(state.search.tracks_paging.reached_end);
        assert!(!state.has_more_search_results());
        assert_eq!(state.count_for_search_tab(SearchTab::Tracks), Some(3));

        // New query resets prior totals & paging
        let req2 = state.begin_search("justice".into());
        assert_eq!(req2, 2);
        assert_eq!(state.count_for_search_tab(SearchTab::Tracks), None);
        assert!(state.search.tracks.is_empty());
    }

    #[test]
    fn test_sync_visible_search_covers_active_tab_and_tracks_skips_preloading() {
        let mut state = CatalogState::new();
        state.current_tab = NavTab::Search;
        state.search.tracks = vec![Track {
            id: 1,
            title: "T".into(),
            album: Some(Album {
                id: 500,
                title: "A".into(),
                cover: Some("c-1".into()),
                artist: None,
                artists: Vec::new(),
                release_date: None,
                number_of_tracks: None,
                duration: None,
                audio_quality: None,
                media_metadata: None,
                explicit: false,
                album_type: None,
            }),
            ..Default::default()
        }];
        state.search.albums = vec![Album {
            id: 600,
            title: "Visible Album".into(),
            cover: Some("c-2".into()),
            artist: None,
            artists: Vec::new(),
            release_date: None,
            number_of_tracks: None,
            duration: None,
            audio_quality: None,
            media_metadata: None,
            explicit: false,
            album_type: None,
        }];

        // On Tracks tab: no album covers should be pre-fetched
        state.set_search_tab(SearchTab::Tracks);
        let (alb, art, pl) = state.sync_visible_search_covers();
        assert!(alb.is_empty());
        assert!(art.is_empty());
        assert!(pl.is_empty());
        assert!(!state.is_album_cover_needed(500));

        // On Albums tab: visible albums are marked needed and queued
        state.set_search_tab(SearchTab::Albums);
        let (alb, _, _) = state.sync_visible_search_covers();
        assert_eq!(alb.len(), 1);
        assert_eq!(alb[0].0, 600);
        assert!(state.is_album_cover_needed(600));
    }

    #[test]
    fn test_queue_drag_clamped_offset_respects_section_bounds() {
        let drag = QueueDragState {
            section: crate::state::QueueSection::Manual,
            from_index: 1,
            target_index: 1,
            start_y: 200.0,
            current_y: 200.0,
            start_scroll_y: 0.0,
            section_len: 4,
        };
        let stride = 64.0;
        let mut moved_up = drag;
        moved_up.current_y = 0.0; // -200px, max upward for index 1 is -64px
        assert_eq!(moved_up.clamped_offset_y(0.0, stride), -64.0);

        let mut moved_down = drag;
        moved_down.current_y = 600.0; // +400px, max downward for index 1 in len 4 is +128px
        assert_eq!(moved_down.clamped_offset_y(0.0, stride), 128.0);
    }

    #[test]
    fn test_queue_drag_target_index_hysteresis_prevents_boundary_oscillation() {
        let mut drag = QueueDragState {
            section: crate::state::QueueSection::Context,
            from_index: 2,
            target_index: 2,
            start_y: 300.0,
            current_y: 300.0,
            start_scroll_y: 0.0,
            section_len: 6,
        };
        let stride = 64.0;
        // Midpoint is 32px; +6px hysteresis requires >= 38px to advance to slot 3.
        drag.current_y = 335.0;
        drag.recompute_target_index(0.0, stride);
        assert_eq!(drag.target_index, 2);

        drag.current_y = 339.0;
        drag.recompute_target_index(0.0, stride);
        assert_eq!(drag.target_index, 3);

        // Moving back slightly to 335px (offset +35px, above 32 - 6 = 26px) keeps slot 3.
        drag.current_y = 335.0;
        drag.recompute_target_index(0.0, stride);
        assert_eq!(drag.target_index, 3);

        // Crossing 26px downward returns cleanly to slot 2.
        drag.current_y = 325.0;
        drag.recompute_target_index(0.0, stride);
        assert_eq!(drag.target_index, 2);
    }

    #[test]
    fn test_album_cover_upgrades_low_res_without_downgrading_high_res() {
        let mut state = CatalogState::new();
        let low_handle = iced::widget::image::Handle::from_rgba(1, 1, vec![1, 1, 1, 255]);
        let high_handle = iced::widget::image::Handle::from_rgba(2, 2, vec![2; 16]);

        // 1. Store 160x160 thumbnail (e.g. from Queue or Search Top Results)
        state.store_album_cover(42, ALBUM_THUMB_COVER_SIZE, low_handle);
        assert_eq!(
            state.album_cover_sizes.get(&42).copied(),
            Some(ALBUM_THUMB_COVER_SIZE)
        );
        assert!(!state.needs_album_cover(42, ALBUM_THUMB_COVER_SIZE));

        // 2. Albums grid / Album detail requires 640x640 -> needs upgrade!
        assert!(state.needs_album_cover(42, ALBUM_GRID_COVER_SIZE));
        state.mark_album_cover_in_flight(42, ALBUM_GRID_COVER_SIZE);
        assert!(!state.needs_album_cover(42, ALBUM_GRID_COVER_SIZE));

        // 3. Upgrade arrives -> replaces cached cover & size
        state.finish_album_cover_in_flight(42, ALBUM_GRID_COVER_SIZE);
        state.store_album_cover(42, ALBUM_GRID_COVER_SIZE, high_handle);
        assert_eq!(
            state.album_cover_sizes.get(&42).copied(),
            Some(ALBUM_GRID_COVER_SIZE)
        );
        assert!(!state.needs_album_cover(42, ALBUM_GRID_COVER_SIZE));
        assert!(!state.needs_album_cover(42, ALBUM_THUMB_COVER_SIZE));

        // 4. Late 160x160 response cannot downgrade 640x640
        let stale_low = iced::widget::image::Handle::from_rgba(1, 1, vec![9, 9, 9, 255]);
        state.store_album_cover(42, ALBUM_THUMB_COVER_SIZE, stale_low);
        assert_eq!(
            state.album_cover_sizes.get(&42).copied(),
            Some(ALBUM_GRID_COVER_SIZE)
        );
    }
}
