//! Modular view components.

pub mod albums;
pub mod artists;
pub mod auth;
pub mod cards;
pub mod collection;
pub mod context_menu;
pub mod dropdown;
pub mod favorites;
pub mod hover_preview;
pub mod modal;
pub mod overlay;
pub mod playback_bar;
pub mod playlists;
pub mod search;
pub mod sidebar;
pub mod smooth_scroll;
pub mod top_bar;

pub use albums::{view_album_detail, view_albums};
pub use artists::{view_artist_detail, view_artist_grid, view_artists};
pub use auth::{view_authorizing, view_checking_session, view_logged_out};
pub use cards::{view_collection_album_card, view_discography_album_card};
pub use collection::view_collection;
pub use context_menu::{
    playback_menu_button_area, track_context_menu_area, view_add_to_playlist_submenu,
    view_track_context_menu,
};
pub use favorites::{view_favorites, view_tracks_table};
pub use modal::{solid_modal, view_modal_overlay};
pub use overlay::{
    overlay_context_menu, overlay_dropdown, overlay_modal, OverlayHost, OverlayPlacement,
};
pub use playback_bar::view_playback_bar;
pub use search::view_search;
pub use sidebar::view_sidebar;
pub use smooth_scroll::smooth_scroll;
pub use top_bar::view_top_bar;
