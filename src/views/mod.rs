//! Modular view components.

pub mod albums;
pub mod artists;
pub mod auth;
pub mod cards;
pub mod collection;
pub mod favorites;
pub mod playback_bar;
pub mod save_for_later;
pub mod search;
pub mod sidebar;
pub mod top_bar;

pub use albums::{view_album_detail, view_albums};
pub use artists::{view_artist_detail, view_artist_grid, view_artists};
pub use auth::{view_authorizing, view_checking_session, view_logged_out};
pub use cards::{view_collection_album_card, view_discography_album_card};
pub use collection::view_collection;
pub use favorites::{view_favorites, view_tracks_table};
pub use playback_bar::view_playback_bar;
pub use save_for_later::view_save_for_later;
pub use search::view_search;
pub use sidebar::view_sidebar;
pub use top_bar::view_top_bar;
