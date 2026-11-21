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
pub mod queue;
pub mod search;
pub mod settings;
pub mod sidebar;
pub mod smooth_scroll;
pub mod tab_nav;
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
pub use queue::view_queue;
pub use search::view_search;
pub use settings::view_settings;
pub use sidebar::view_sidebar;
pub use smooth_scroll::smooth_scroll;
pub use top_bar::view_top_bar;

/// Computes `(top_spacer, bottom_spacer)` heights for a virtualized `column![].spacing(spacing)`
/// so that total column height remains `total_rows * (item_height + spacing) - spacing`
/// and every rendered row stays pinned to its exact unvirtualized Y coordinate.
#[inline]
pub fn virtual_spacers(
    start_row: usize,
    end_row: usize,
    total_rows: usize,
    item_height: f32,
    spacing: f32,
) -> (f32, f32) {
    if total_rows == 0 {
        return (0.0, 0.0);
    }
    let stride = item_height + spacing;
    let top_spacer = if start_row > 0 {
        (start_row as f32 * stride - spacing).max(0.0)
    } else {
        0.0
    };
    let bottom_spacer = if end_row < total_rows && end_row > start_row {
        ((total_rows - end_row) as f32 * stride - spacing).max(0.0)
    } else {
        0.0
    };
    (top_spacer, bottom_spacer)
}

#[cfg(test)]
mod tests {
    use super::virtual_spacers;

    #[test]
    fn test_virtual_spacers_preserve_exact_total_height_and_row_alignment() {
        let total = 100;
        let item_h = 38.0;
        let gap = 2.0;
        let stride = item_h + gap;
        let expected_total = total as f32 * stride - gap;

        for (start, end) in [(0, 20), (1, 21), (25, 45), (80, 100), (0, 100)] {
            let (top, bottom) = virtual_spacers(start, end, total, item_h, gap);
            let rendered = (end - start) as f32;
            let first_row_y = if start > 0 { top + gap } else { 0.0 };
            assert!(
                (first_row_y - start as f32 * stride).abs() < 1e-4,
                "start={start}: first_row_y={first_row_y}"
            );

            let rendered_h = rendered * item_h + (rendered - 1.0) * gap;
            let total_h = (if top > 0.0 { top + gap } else { 0.0 })
                + rendered_h
                + (if bottom > 0.0 { gap + bottom } else { 0.0 });
            assert!(
                (total_h - expected_total).abs() < 1e-4,
                "start={start}, end={end}: total_h={total_h}, expected={expected_total}"
            );
        }
    }
}
