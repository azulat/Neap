//! Shared single-line horizontal tab navigation bar with compact count formatting
//! and progressive overflow degradation.

use iced::widget::{
    button, column, container, horizontal_space, row, scrollable, text, vertical_space,
};
use iced::{Alignment, Element, Length, Padding};

use crate::message::Message;
use crate::pointer::with_pointer;
use crate::theme;

const BASE_LABEL_SIZE: f32 = 12.0;
const BASE_COUNT_SIZE: f32 = 11.0;
const BASE_LABEL_COUNT_SPACING: f32 = 6.0;
const MIN_ADAPTIVE_TAB_SPACING: f32 = 12.0;

const COMPACT_LABEL_SIZE: f32 = 11.0;
const COMPACT_COUNT_SIZE: f32 = 10.0;
const COMPACT_LABEL_COUNT_SPACING: f32 = 4.0;
const COMPACT_TAB_SPACING: f32 = 10.0;

/// Conservative safety buffer subtracted from `available_width` so minor
/// font-metric or subpixel rounding differences trigger compaction/scroll
/// cleanly before tabs touch the viewport edge.
const WIDTH_SAFETY_MARGIN: f32 = 16.0;

/// Single item in a horizontal tab navigation bar.
pub struct TabNavItem<'a> {
    pub label: &'a str,
    pub count: Option<u64>,
    pub is_active: bool,
    pub is_enabled: bool,
    pub on_press: Option<Message>,
}

/// Resolved typography, spacing, and overflow mode for [`view_tab_nav`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabNavLayout {
    pub tab_spacing: f32,
    pub label_count_spacing: f32,
    pub label_size: f32,
    pub count_size: f32,
    pub needs_scroll: bool,
}

/// Formats a numeric tab count into a compact single-line representation:
/// - `< 1_000`: exact integer (e.g. `42`, `999`)
/// - `1_000..10_000`: floored to one decimal in `k` if non-zero (e.g. `1k`, `1.2k`, `9.9k`)
/// - `10_000..1_000_000`: floored integer in `k` (e.g. `15k`, `250k`)
/// - `>= 1_000_000`: floored to one decimal in `M` if non-zero (e.g. `1M`, `1.2M`)
pub fn format_compact_count(count: u64) -> String {
    if count < 1_000 {
        count.to_string()
    } else if count < 10_000 {
        let tenths = count / 100;
        let whole = tenths / 10;
        let frac = tenths % 10;
        if frac == 0 {
            format!("{whole}k")
        } else {
            format!("{whole}.{frac}k")
        }
    } else if count < 1_000_000 {
        format!("{}k", count / 1_000)
    } else {
        let tenths = count / 100_000;
        let whole = tenths / 10;
        let frac = tenths % 10;
        if frac == 0 {
            format!("{whole}M")
        } else {
            format!("{whole}.{frac}M")
        }
    }
}

fn estimate_items_width(
    items: &[TabNavItem<'_>],
    label_size: f32,
    count_size: f32,
    label_count_spacing: f32,
) -> f32 {
    items
        .iter()
        .map(|item| {
            let label_w = theme::estimate_text_width(item.label, label_size);
            if let Some(count) = item.count {
                let formatted = format!("[{}]", format_compact_count(count));
                let count_w = theme::estimate_text_width(&formatted, count_size);
                label_w + label_count_spacing + count_w
            } else {
                label_w
            }
        })
        .sum()
}

/// Computes the progressive layout parameters for a tab bar given `available_width`:
/// 1. Base typography (`12/11 pt`) with adaptive inter-tab spacing in `[12.0, base_spacing]`.
/// 2. Compact typography (`11/10 pt`, `4 px` label/count gap, `10 px` tab spacing) if tight.
/// 3. Horizontal scroll fallback (`needs_scroll = true`) if compact mode still overflows.
pub fn compute_tab_nav_layout(
    items: &[TabNavItem<'_>],
    available_width: f32,
    base_spacing: f32,
) -> TabNavLayout {
    let effective_width = (available_width - WIDTH_SAFETY_MARGIN).max(0.0);
    let gap_count = items.len().saturating_sub(1) as f32;
    let base_content_w = estimate_items_width(
        items,
        BASE_LABEL_SIZE,
        BASE_COUNT_SIZE,
        BASE_LABEL_COUNT_SPACING,
    );

    if gap_count == 0.0 {
        return TabNavLayout {
            tab_spacing: base_spacing,
            label_count_spacing: BASE_LABEL_COUNT_SPACING,
            label_size: BASE_LABEL_SIZE,
            count_size: BASE_COUNT_SIZE,
            needs_scroll: base_content_w > effective_width,
        };
    }

    let base_total_w = base_content_w + gap_count * base_spacing;
    if base_total_w <= effective_width {
        return TabNavLayout {
            tab_spacing: base_spacing,
            label_count_spacing: BASE_LABEL_COUNT_SPACING,
            label_size: BASE_LABEL_SIZE,
            count_size: BASE_COUNT_SIZE,
            needs_scroll: false,
        };
    }

    let min_adaptive_w = base_content_w + gap_count * MIN_ADAPTIVE_TAB_SPACING;
    if min_adaptive_w <= effective_width {
        let fitted_spacing = ((effective_width - base_content_w) / gap_count)
            .clamp(MIN_ADAPTIVE_TAB_SPACING, base_spacing);
        return TabNavLayout {
            tab_spacing: fitted_spacing,
            label_count_spacing: BASE_LABEL_COUNT_SPACING,
            label_size: BASE_LABEL_SIZE,
            count_size: BASE_COUNT_SIZE,
            needs_scroll: false,
        };
    }

    let compact_content_w = estimate_items_width(
        items,
        COMPACT_LABEL_SIZE,
        COMPACT_COUNT_SIZE,
        COMPACT_LABEL_COUNT_SPACING,
    );
    let compact_total_w = compact_content_w + gap_count * COMPACT_TAB_SPACING;

    TabNavLayout {
        tab_spacing: COMPACT_TAB_SPACING,
        label_count_spacing: COMPACT_LABEL_COUNT_SPACING,
        label_size: COMPACT_LABEL_SIZE,
        count_size: COMPACT_COUNT_SIZE,
        needs_scroll: compact_total_w > effective_width,
    }
}

fn render_tab_item<'a>(item: TabNavItem<'a>, layout: TabNavLayout) -> Element<'a, Message> {
    let safe_label = item.label.replace(' ', "\u{00A0}");
    let label_text = text(safe_label)
        .size(layout.label_size)
        .font(theme::FONT_MONO)
        .wrapping(iced::widget::text::Wrapping::None);

    let mut tab_label_row = row![label_text]
        .spacing(layout.label_count_spacing)
        .align_y(Alignment::Center);

    if let Some(count) = item.count {
        let count_color = if item.is_enabled {
            theme::COLOR_TEXT_MUTED
        } else {
            theme::COLOR_TEXT_DISABLED
        };
        let count_text = text(format!("[{}]", format_compact_count(count)))
            .size(layout.count_size)
            .font(theme::FONT_MONO)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(count_color);
        tab_label_row = tab_label_row.push(count_text);
    }

    let underline = container(horizontal_space())
        .height(Length::Fixed(2.0))
        .width(Length::Fill)
        .style(theme::collection_tab_underline(item.is_active));

    let tab_col = column![
        tab_label_row,
        vertical_space().height(Length::Fixed(8.0)),
        underline,
    ]
    .width(Length::Shrink)
    .align_x(Alignment::Center);

    let tab_btn = button(tab_col)
        .width(Length::Shrink)
        .padding(Padding {
            top: 4.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .style(theme::collection_tab_button(
            item.is_active,
            item.is_enabled,
        ));

    if item.is_enabled {
        if let Some(msg) = item.on_press {
            return with_pointer(tab_btn.on_press(msg));
        }
    }

    tab_btn.into()
}

/// Renders a single-line horizontal tab bar with a full-width 1px baseline divider underneath.
pub fn view_tab_nav<'a>(
    items: Vec<TabNavItem<'a>>,
    available_width: f32,
    base_spacing: f32,
) -> Element<'a, Message> {
    let layout = compute_tab_nav_layout(&items, available_width, base_spacing);

    let mut tabs_row = row![]
        .width(Length::Shrink)
        .spacing(layout.tab_spacing)
        .align_y(Alignment::End);
    for item in items {
        tabs_row = tabs_row.push(render_tab_item(item, layout));
    }

    // Always host the row in a horizontal scrollable so Iced passes
    // `f32::INFINITY` max width to each tab and `cosmic_text` never wraps
    // multi-word labels or `[count]` badges across lines (even if `needs_scroll`
    // is false due to font metric variance or transient window width changes).
    let tabs_bar: Element<'a, Message> = scrollable(tabs_row)
        .width(Length::Fill)
        .direction(theme::tab_nav_scrollable_direction(layout.needs_scroll))
        .style(theme::slick_scrollable)
        .into();

    let baseline = container(horizontal_space())
        .height(Length::Fixed(1.0))
        .width(Length::Fill)
        .style(theme::horizontal_divider);

    column![tabs_bar, baseline]
        .spacing(0)
        .width(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_collection_items() -> Vec<TabNavItem<'static>> {
        vec![
            TabNavItem {
                label: "Albums",
                count: Some(1_240),
                is_active: false,
                is_enabled: true,
                on_press: None,
            },
            TabNavItem {
                label: "Tracks",
                count: Some(15_420),
                is_active: true,
                is_enabled: true,
                on_press: None,
            },
            TabNavItem {
                label: "Artists",
                count: Some(850),
                is_active: false,
                is_enabled: true,
                on_press: None,
            },
            TabNavItem {
                label: "Playlists",
                count: Some(42),
                is_active: false,
                is_enabled: true,
                on_press: None,
            },
            TabNavItem {
                label: "Mixes & Radio",
                count: None,
                is_active: false,
                is_enabled: false,
                on_press: None,
            },
            TabNavItem {
                label: "Videos",
                count: None,
                is_active: false,
                is_enabled: false,
                on_press: None,
            },
        ]
    }

    #[test]
    fn test_format_compact_count() {
        assert_eq!(format_compact_count(0), "0");
        assert_eq!(format_compact_count(42), "42");
        assert_eq!(format_compact_count(999), "999");
        assert_eq!(format_compact_count(1_000), "1k");
        assert_eq!(format_compact_count(1_245), "1.2k");
        assert_eq!(format_compact_count(9_999), "9.9k");
        assert_eq!(format_compact_count(10_000), "10k");
        assert_eq!(format_compact_count(15_420), "15k");
        assert_eq!(format_compact_count(999_999), "999k");
        assert_eq!(format_compact_count(1_000_000), "1M");
        assert_eq!(format_compact_count(1_250_000), "1.2M");
    }

    #[test]
    fn test_compute_layout_desktop_wide_uses_base_spacing() {
        let items = sample_collection_items();
        // 1280 - 220 (sidebar) - 48 (padding) = 1012 px
        let layout = compute_tab_nav_layout(&items, 1012.0, 24.0);
        assert_eq!(layout.tab_spacing, 24.0);
        assert_eq!(layout.label_size, BASE_LABEL_SIZE);
        assert_eq!(layout.count_size, BASE_COUNT_SIZE);
        assert!(!layout.needs_scroll);
    }

    #[test]
    fn test_compute_layout_min_window_adapts_spacing_without_scroll() {
        let items = sample_collection_items();
        // 900 - 220 (sidebar) - 48 (padding) = 632 px
        let layout = compute_tab_nav_layout(&items, 632.0, 24.0);
        assert!(layout.tab_spacing >= MIN_ADAPTIVE_TAB_SPACING);
        assert!(layout.tab_spacing < 24.0);
        assert_eq!(layout.label_size, BASE_LABEL_SIZE);
        assert!(!layout.needs_scroll);
    }

    #[test]
    fn test_compute_layout_tight_width_compacts_typography() {
        let items = sample_collection_items();
        // Below base min-spacing width (~587 px) yet above compact total (~532 px).
        let layout = compute_tab_nav_layout(&items, 550.0, 24.0);
        assert_eq!(layout.label_size, COMPACT_LABEL_SIZE);
        assert_eq!(layout.count_size, COMPACT_COUNT_SIZE);
        assert_eq!(layout.tab_spacing, COMPACT_TAB_SPACING);
        assert!(!layout.needs_scroll);
    }

    #[test]
    fn test_compute_layout_extreme_narrow_enables_horizontal_scroll() {
        let items = sample_collection_items();
        let layout = compute_tab_nav_layout(&items, 320.0, 24.0);
        assert_eq!(layout.label_size, COMPACT_LABEL_SIZE);
        assert_eq!(layout.count_size, COMPACT_COUNT_SIZE);
        assert!(layout.needs_scroll);
    }

    #[test]
    fn test_compute_layout_near_compact_threshold_triggers_scroll_early() {
        let items = sample_collection_items();
        // Compact total is ~532 px; with WIDTH_SAFETY_MARGIN (16 px), 540 px
        // proactively enables scroll before text touches the viewport edge.
        let layout = compute_tab_nav_layout(&items, 540.0, 24.0);
        assert_eq!(layout.label_size, COMPACT_LABEL_SIZE);
        assert_eq!(layout.count_size, COMPACT_COUNT_SIZE);
        assert!(layout.needs_scroll);
    }

    #[test]
    fn test_view_tab_nav_does_not_panic_across_widths() {
        for width in [1012.0, 632.0, 550.0, 320.0, 120.0] {
            let items = sample_collection_items();
            let _element = view_tab_nav(items, width, 24.0);
        }
    }
}
