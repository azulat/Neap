//! Neap Theme & Visual System
//!
//! Technical Brutalism / Cyber-Acoustic Minimalist aesthetic.
//! High-contrast OLED black background, sharp 0px geometry, monospaced typography,
//! and electric cyan accent highlights.

use iced::border::Border;
use iced::overlay::menu;
use iced::widget::{button, container, pick_list, scrollable, slider, text_input};
use iced::{Background, Color, Font, Shadow, Vector};

pub const FONT_MONO: Font = Font::with_name("WenQuanYi Micro Hei Mono");

/// Returns the optimal shaping mode for text.
/// Monospace CJK (Japanese, Chinese), Cyrillic (Russian), and Latin are rendered cleanly and ultra-fast with Basic shaping.
pub fn text_shaping(s: &str) -> iced::widget::text::Shaping {
    if s.chars()
        .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c) || ('\u{1F300}'..='\u{1F9FF}').contains(&c))
    {
        iced::widget::text::Shaping::Advanced
    } else {
        iced::widget::text::Shaping::Basic
    }
}

/// Truncates text with trailing ellipsis (`...`) so it fits within `max_width_px`.
/// Uses monospace character width metrics (ASCII/Cyrillic: ~0.65 * font_size, CJK: ~1.15 * font_size)
/// and substitutes non-breaking spaces (\u{00A0}) so text rendering engines never break words across lines.
/// Estimate rendered monospace pixel width using the same heuristic as [`truncate_text`].
pub fn estimate_text_width(text: &str, font_size: f32) -> f32 {
    let ascii_char_w = 0.65 * font_size;
    let cjk_char_w = 1.15 * font_size;
    text.chars()
        .map(|c| {
            if c as u32 > 0x2E80 {
                cjk_char_w
            } else {
                ascii_char_w
            }
        })
        .sum()
}

pub fn truncate_text(text: &str, max_width_px: f32, font_size: f32) -> String {
    let ascii_char_w = 0.65 * font_size;
    let cjk_char_w = 1.15 * font_size;
    let ellipsis_w = 3.0 * ascii_char_w;

    if estimate_text_width(text, font_size) <= max_width_px {
        return text.replace(' ', "\u{00A0}");
    }

    let budget = (max_width_px - ellipsis_w).max(0.0);
    let mut acc_w = 0.0;
    let mut result = String::with_capacity(text.len());

    for c in text.chars() {
        let w = if c as u32 > 0x2E80 {
            cjk_char_w
        } else {
            ascii_char_w
        };
        if acc_w + w > budget {
            break;
        }
        acc_w += w;
        result.push(c);
    }

    let trimmed = result.trim_end();
    let mut truncated = trimmed.replace(' ', "\u{00A0}");
    truncated.push_str("...");
    truncated
}

// --- Color Tokens ---
pub const COLOR_BG_BASE: Color = Color::from_rgb(0.0, 0.0, 0.0);
pub const COLOR_SURFACE_PANEL: Color = Color::from_rgb(0.031, 0.031, 0.031); // #080808
pub const COLOR_SURFACE_HOVER: Color = Color::from_rgb(0.086, 0.086, 0.086); // #161616
pub const COLOR_SURFACE_PRESSED: Color = Color::from_rgb(0.055, 0.055, 0.055); // #0E0E0E
pub const COLOR_SURFACE_ACTIVE: Color = Color::from_rgb(0.122, 0.122, 0.122); // #1F1F1F
pub const COLOR_SURFACE_CARD: Color = Color::from_rgb(0.059, 0.059, 0.059); // #0F0F0F

pub const COLOR_BORDER_SUBTLE: Color = Color::from_rgb(0.102, 0.102, 0.102); // #1A1A1A
pub const COLOR_BORDER_MEDIUM: Color = Color::from_rgb(0.176, 0.176, 0.176); // #2D2D2D

pub const COLOR_ACCENT_TEAL: Color = Color::from_rgb(0.0, 0.749, 0.647); // #00BFA5 (Studio Teal)
pub const COLOR_ACCENT_TEAL_HOVER: Color = Color::from_rgb(0.176, 0.831, 0.749); // #2DD4BF
pub const COLOR_ACCENT_TEAL_PRESSED: Color = Color::from_rgb(0.0, 0.62, 0.533); // #009E88
pub const COLOR_BADGE_BG: Color = Color::from_rgb(0.0, 0.141, 0.125); // #002420

/// Layout width reserved for the slick scrollbar gutter.
pub const SCROLLBAR_GUTTER: f32 = 18.0;

pub const COLOR_TEXT_PRIMARY: Color = Color::from_rgb(0.929, 0.929, 0.929); // #EDEDED
pub const COLOR_TEXT_SECONDARY: Color = Color::from_rgb(0.549, 0.549, 0.549); // #8C8C8C
pub const COLOR_TEXT_MUTED: Color = Color::from_rgb(0.31, 0.31, 0.31); // #4F4F4F
pub const COLOR_TEXT_DISABLED: Color = Color::from_rgb(0.22, 0.22, 0.22); // #383838
pub const COLOR_DANGER: Color = Color::from_rgb(1.0, 0.231, 0.188); // #FF3B30

/// Dims a color by scaling its alpha channel for loading/disabled visual states.
pub const fn dim_color(color: Color, factor: f32) -> Color {
    Color {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a * factor,
    }
}

// Quality Tier Color Tokens (Tidal Nomenclature: Low, High, Max)
pub const COLOR_QUALITY_LOW: Color = Color::from_rgb(0.55, 0.55, 0.55); // #8C8C8C (Neutral Gray)
pub const COLOR_QUALITY_LOW_HOVER: Color = Color::from_rgb(0.75, 0.75, 0.75); // #BFBFBF
pub const COLOR_QUALITY_LOW_BORDER: Color = Color::from_rgb(0.3, 0.3, 0.3); // #4D4D4D
pub const COLOR_QUALITY_LOW_BG: Color = Color::from_rgb(0.06, 0.06, 0.06); // #0F0F0F

pub const COLOR_QUALITY_GOLD: Color = Color::from_rgb(0.92, 0.69, 0.22); // #EBB038 (Tidal Gold / Max)
pub const COLOR_QUALITY_GOLD_HOVER: Color = Color::from_rgb(0.98, 0.77, 0.33); // #FAC554
pub const COLOR_QUALITY_GOLD_BG: Color = Color::from_rgb(0.16, 0.12, 0.03); // #291F08 (Warm Gold Tint)

// --- Container Styles ---

/// Main application background (OLED pitch black).
pub fn app_background(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_BG_BASE)),
        text_color: Some(COLOR_TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Top bar container style (seamless blend with pitch black OLED background).
pub fn top_bar_container(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_BG_BASE)),
        text_color: Some(COLOR_TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Sidebar panel container (fixed left).
pub fn sidebar_container(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_SURFACE_PANEL)),
        border: Border {
            color: COLOR_BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(COLOR_TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Bottom playback dock bar (fixed bottom).
pub fn playback_bar_container(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_SURFACE_PANEL)),
        border: Border {
            color: COLOR_BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(COLOR_TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Track table header row container.
pub fn table_header_container(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_BG_BASE)),
        border: Border {
            color: COLOR_BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(COLOR_TEXT_MUTED),
        ..Default::default()
    }
}

/// Audio quality format badge (FLAC / Hi-Res).
pub fn quality_badge_container(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_BADGE_BG)),
        border: Border {
            color: COLOR_ACCENT_TEAL,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(COLOR_ACCENT_TEAL),
        ..Default::default()
    }
}

/// Technical Brutalist toggle button style for Tidal quality tiers (Low, High, Max).
pub fn quality_tier_button(
    tier: api::TidalQualityTier,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let is_hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        match tier {
            api::TidalQualityTier::Low => {
                let text_color = if is_hovered {
                    COLOR_QUALITY_LOW_HOVER
                } else {
                    COLOR_QUALITY_LOW
                };
                let border_color = if is_hovered {
                    COLOR_QUALITY_LOW_HOVER
                } else {
                    COLOR_QUALITY_LOW_BORDER
                };
                button::Style {
                    background: Some(Background::Color(COLOR_QUALITY_LOW_BG)),
                    text_color,
                    border: Border {
                        color: border_color,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                }
            }
            api::TidalQualityTier::High => {
                let text_color = if is_hovered {
                    COLOR_ACCENT_TEAL_HOVER
                } else {
                    COLOR_ACCENT_TEAL
                };
                button::Style {
                    background: Some(Background::Color(COLOR_BADGE_BG)),
                    text_color,
                    border: Border {
                        color: text_color,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                }
            }
            api::TidalQualityTier::Max => {
                let text_color = if is_hovered {
                    COLOR_QUALITY_GOLD_HOVER
                } else {
                    COLOR_QUALITY_GOLD
                };
                button::Style {
                    background: Some(Background::Color(COLOR_QUALITY_GOLD_BG)),
                    text_color,
                    border: Border {
                        color: text_color,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                }
            }
        }
    }
}

/// Square album cover placeholder box.
pub fn cover_placeholder(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_SURFACE_CARD)),
        border: Border {
            color: COLOR_BORDER_MEDIUM,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(COLOR_TEXT_MUTED),
        ..Default::default()
    }
}

/// Square album cover placeholder box for dimmed / loading visual state.
pub fn cover_placeholder_dimmed(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(dim_color(COLOR_SURFACE_CARD, 0.35))),
        border: Border {
            color: dim_color(COLOR_BORDER_MEDIUM, 0.35),
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(dim_color(COLOR_TEXT_MUTED, 0.35)),
        ..Default::default()
    }
}

/// Circular artist avatar placeholder box.
pub fn artist_avatar_placeholder(radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(COLOR_SURFACE_CARD)),
        border: Border {
            color: COLOR_BORDER_MEDIUM,
            width: 1.0,
            radius: radius.into(),
        },
        text_color: Some(COLOR_TEXT_MUTED),
        ..Default::default()
    }
}

/// Subtle horizontal separator line.
pub fn horizontal_divider(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_BORDER_SUBTLE)),
        ..Default::default()
    }
}

// --- Button Styles ---

/// Primary action button (Cyber-brutalist technical button).
pub fn primary_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_ACCENT_TEAL_HOVER)),
            text_color: COLOR_BG_BASE,
            border: Border {
                color: COLOR_ACCENT_TEAL_HOVER,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_ACCENT_TEAL_PRESSED)),
            text_color: COLOR_BG_BASE,
            border: Border {
                color: COLOR_ACCENT_TEAL_PRESSED,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PANEL)),
            text_color: COLOR_TEXT_MUTED,
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: Some(Background::Color(COLOR_ACCENT_TEAL)),
            text_color: COLOR_BG_BASE,
            border: Border {
                color: COLOR_ACCENT_TEAL,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Outline / secondary technical button.
pub fn secondary_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_HOVER)),
            text_color: COLOR_ACCENT_TEAL,
            border: Border {
                color: COLOR_BORDER_MEDIUM,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
            text_color: COLOR_ACCENT_TEAL,
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Disabled => button::Style {
            background: None,
            text_color: COLOR_TEXT_MUTED,
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_CARD)),
            text_color: COLOR_TEXT_PRIMARY,
            border: Border {
                color: COLOR_BORDER_MEDIUM,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Transparent nav / row button.
pub fn ghost_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_HOVER)),
            text_color: COLOR_TEXT_PRIMARY,
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
            text_color: COLOR_TEXT_PRIMARY,
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: None,
            text_color: COLOR_TEXT_SECONDARY,
            border: Border {
                color: Color::TRANSPARENT,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Active state toggle ghost button (for enabled shuffle / repeat).
pub fn accent_ghost_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_ACTIVE)),
            text_color: COLOR_ACCENT_TEAL_HOVER,
            border: Border {
                color: COLOR_ACCENT_TEAL_HOVER,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
            text_color: COLOR_ACCENT_TEAL,
            border: Border {
                color: COLOR_ACCENT_TEAL,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: Some(Background::Color(COLOR_BADGE_BG)),
            text_color: COLOR_ACCENT_TEAL,
            border: Border {
                color: COLOR_ACCENT_TEAL,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Sidebar navigation item button style.
pub fn nav_button(is_active: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| match status {
        button::Status::Disabled => button::Style {
            background: None,
            text_color: COLOR_TEXT_DISABLED,
            border: Border {
                color: Color::TRANSPARENT,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_HOVER)),
            text_color: if is_active {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_PRIMARY
            },
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
            text_color: if is_active {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_PRIMARY
            },
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: if is_active {
                Some(Background::Color(COLOR_SURFACE_ACTIVE))
            } else {
                None
            },
            text_color: if is_active {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_SECONDARY
            },
            border: Border {
                color: if is_active {
                    COLOR_BORDER_SUBTLE
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Track row button style (sharp rectangle, full width, hover highlight, persistent context menu selection).
pub fn track_row_button(
    is_playing: bool,
    is_selected: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| match status {
        button::Status::Disabled => button::Style {
            background: if is_selected {
                Some(Background::Color(dim_color(COLOR_SURFACE_HOVER, 0.35)))
            } else if is_playing {
                Some(Background::Color(dim_color(COLOR_SURFACE_PANEL, 0.35)))
            } else {
                None
            },
            text_color: if is_playing {
                dim_color(COLOR_ACCENT_TEAL, 0.35)
            } else {
                dim_color(COLOR_TEXT_PRIMARY, 0.35)
            },
            border: Border {
                color: if is_selected {
                    dim_color(COLOR_BORDER_SUBTLE, 0.35)
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_HOVER)),
            text_color: if is_playing {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_PRIMARY
            },
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
            text_color: if is_playing {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_PRIMARY
            },
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: if is_selected {
                Some(Background::Color(COLOR_SURFACE_HOVER))
            } else if is_playing {
                Some(Background::Color(COLOR_SURFACE_PANEL))
            } else {
                None
            },
            text_color: if is_playing {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_PRIMARY
            },
            border: Border {
                color: if is_selected {
                    COLOR_BORDER_SUBTLE
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Clickable table column header button styling with hover brightness and active teal highlight.
pub fn table_header_button(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let text_color = if is_active {
            COLOR_ACCENT_TEAL
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => COLOR_TEXT_PRIMARY,
                _ => COLOR_TEXT_MUTED,
            }
        };

        button::Style {
            background: None,
            text_color,
            border: Border::default(),
            ..Default::default()
        }
    }
}

/// Clickable album cover art button (matches `cover_placeholder` with no hover highlight).
pub fn cover_link_button(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(COLOR_SURFACE_CARD)),
        border: Border {
            color: COLOR_BORDER_MEDIUM,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: COLOR_TEXT_MUTED,
        ..Default::default()
    }
}

/// Clickable link button inside a table row (no padding, transparent background, highlights to Studio Teal on hover).
pub fn table_link_button(
    base_color: Color,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let text_color = match status {
            button::Status::Hovered | button::Status::Pressed => COLOR_ACCENT_TEAL,
            button::Status::Disabled => COLOR_TEXT_DISABLED,
            _ => base_color,
        };
        button::Style {
            background: None,
            text_color,
            border: Border::default(),
            ..Default::default()
        }
    }
}

/// Clickable heart button inside a table row.
/// Features subtle hover tint, crisp 1px accent border, and brutalist geometric feedback.
pub fn heart_button(is_liked: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| match status {
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(Color::from_rgba(0.0, 0.749, 0.647, 0.12))),
            text_color: COLOR_ACCENT_TEAL_HOVER,
            border: Border {
                color: Color::from_rgba(0.0, 0.749, 0.647, 0.25),
                width: 1.0,
                radius: 2.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(Color::from_rgba(0.0, 0.749, 0.647, 0.20))),
            text_color: COLOR_ACCENT_TEAL_PRESSED,
            border: Border {
                color: COLOR_ACCENT_TEAL,
                width: 1.0,
                radius: 2.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: None,
            text_color: if is_liked {
                COLOR_ACCENT_TEAL
            } else {
                COLOR_TEXT_MUTED
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 1.0,
                radius: 2.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Horizontal collection tab button style (flat text with hover brightness, no physical button border/background).
pub fn collection_tab_button(
    is_active: bool,
    is_enabled: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let text_color = if !is_enabled {
            COLOR_TEXT_DISABLED
        } else if is_active {
            COLOR_TEXT_PRIMARY
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => COLOR_TEXT_PRIMARY,
                _ => COLOR_TEXT_SECONDARY,
            }
        };

        button::Style {
            background: None,
            text_color,
            border: Border::default(),
            ..Default::default()
        }
    }
}

/// Container style for horizontal collection tab indicator line (2px active teal line).
pub fn collection_tab_underline(is_active: bool) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: if is_active {
            Some(Background::Color(COLOR_ACCENT_TEAL))
        } else {
            None
        },
        ..Default::default()
    }
}

/// Album card button style (sharp 0px rectangle, subtle border, hover highlight, dimmed disabled).
pub fn album_card_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(dim_color(COLOR_SURFACE_CARD, 0.35))),
            border: Border {
                color: dim_color(COLOR_BORDER_SUBTLE, 0.35),
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_HOVER)),
            border: Border {
                color: COLOR_BORDER_MEDIUM,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_CARD)),
            border: Border {
                color: COLOR_BORDER_SUBTLE,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Artist card button style (sharp 0px rectangle, subtle border, hover highlight).
pub fn artist_card_button(theme: &iced::Theme, status: button::Status) -> button::Style {
    album_card_button(theme, status)
}

/// Highlighted container style for the currently playing card in Queue view.
pub fn queue_now_playing_card(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_BADGE_BG)),
        border: Border {
            color: COLOR_ACCENT_TEAL,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

/// Container style for upcoming queue cards (distinct border for priority manual queue vs context).
pub fn queue_card_container(
    is_manual: bool,
    is_dragging: bool,
) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| {
        let (background, border_color, shadow) = if is_dragging {
            (
                COLOR_SURFACE_ACTIVE,
                COLOR_ACCENT_TEAL,
                Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.65),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 14.0,
                },
            )
        } else if is_manual {
            (COLOR_SURFACE_CARD, COLOR_BORDER_MEDIUM, Shadow::default())
        } else {
            (COLOR_SURFACE_CARD, COLOR_BORDER_SUBTLE, Shadow::default())
        };

        container::Style {
            background: Some(Background::Color(background)),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 0.0.into(),
            },
            shadow,
            ..Default::default()
        }
    }
}

/// Borderless, background-free button style for inline queue card icon actions
/// (heart, remove); visual hover feedback is provided cleanly via `icons::icon_hoverable`.
pub fn queue_icon_button(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: None,
        text_color: COLOR_TEXT_MUTED,
        border: Border::default(),
        ..Default::default()
    }
}

/// Solid 2px Studio Teal drop target indicator shown during queue drag-and-drop.
pub fn queue_drop_indicator(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_ACCENT_TEAL)),
        ..Default::default()
    }
}

/// Compact secondary button style for "Clear" / "Clear queue" actions.
pub fn queue_clear_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_HOVER)),
            text_color: COLOR_TEXT_PRIMARY,
            border: Border {
                color: COLOR_ACCENT_TEAL,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
            text_color: COLOR_ACCENT_TEAL,
            border: Border {
                color: COLOR_ACCENT_TEAL,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
        _ => button::Style {
            background: Some(Background::Color(COLOR_SURFACE_PANEL)),
            text_color: COLOR_TEXT_SECONDARY,
            border: Border {
                color: COLOR_BORDER_MEDIUM,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        },
    }
}

/// Navigation control button style (< and > history buttons).
pub fn nav_control_button(
    is_enabled: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        if !is_enabled {
            button::Style {
                background: Some(Background::Color(COLOR_SURFACE_PANEL)),
                text_color: COLOR_TEXT_DISABLED,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            }
        } else {
            match status {
                button::Status::Hovered => button::Style {
                    background: Some(Background::Color(COLOR_SURFACE_HOVER)),
                    text_color: COLOR_ACCENT_TEAL,
                    border: Border {
                        color: COLOR_BORDER_SUBTLE,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                },
                button::Status::Pressed => button::Style {
                    background: Some(Background::Color(COLOR_SURFACE_PRESSED)),
                    text_color: COLOR_ACCENT_TEAL,
                    border: Border {
                        color: COLOR_BORDER_SUBTLE,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                },
                _ => button::Style {
                    background: Some(Background::Color(COLOR_SURFACE_PANEL)),
                    text_color: COLOR_TEXT_PRIMARY,
                    border: Border {
                        color: COLOR_BORDER_SUBTLE,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                },
            }
        }
    }
}

// --- Slider Styles ---

/// Precision technical progress and volume slider.
pub fn technical_slider(_theme: &iced::Theme, status: slider::Status) -> slider::Style {
    let handle_color = match status {
        slider::Status::Hovered | slider::Status::Dragged => COLOR_ACCENT_TEAL_HOVER,
        _ => COLOR_TEXT_PRIMARY,
    };

    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(COLOR_ACCENT_TEAL),
                Background::Color(COLOR_BORDER_MEDIUM),
            ),
            width: 4.0,
            border: Border {
                radius: 0.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Rectangle {
                width: 6,
                border_radius: 0.0.into(),
            },
            background: Background::Color(handle_color),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

/// Precision technical volume slider in muted state (neutral gray rail instead of Studio Teal).
pub fn technical_slider_muted(_theme: &iced::Theme, status: slider::Status) -> slider::Style {
    let handle_color = match status {
        slider::Status::Hovered | slider::Status::Dragged => COLOR_TEXT_PRIMARY,
        _ => COLOR_TEXT_SECONDARY,
    };

    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(COLOR_TEXT_SECONDARY),
                Background::Color(COLOR_BORDER_MEDIUM),
            ),
            width: 4.0,
            border: Border {
                radius: 0.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Rectangle {
                width: 6,
                border_radius: 0.0.into(),
            },
            background: Background::Color(handle_color),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
}

// --- Scrollbar Styles ---

/// Returns a slick, technical scrollbar configuration with a 2px hairline rail
/// and a 6px centered interactive scroller thumb with 12px content spacing.
pub fn slick_scrollable_direction() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(2.0)
            .scroller_width(6.0)
            .margin(2.0)
            .spacing(12.0),
    )
}

/// Returns a minimal 2px horizontal scrollbar configuration for tab bars.
///
/// When `embedded_spacing` is true, reserves 2px below the tab row so the
/// scrollbar rail clears the active tab underline; when false, no rail space is
/// reserved and the scrollbar remains invisible unless content overflows.
pub fn tab_nav_scrollable_direction(embedded_spacing: bool) -> scrollable::Direction {
    let mut scrollbar = scrollable::Scrollbar::new()
        .width(2.0)
        .scroller_width(2.0)
        .margin(0.0);
    if embedded_spacing {
        scrollbar = scrollbar.spacing(2.0);
    }
    scrollable::Direction::Horizontal(scrollbar)
}

/// Technical Brutalism scrollbar styling.
pub fn slick_scrollable(_theme: &iced::Theme, status: scrollable::Status) -> scrollable::Style {
    let scroller_color = match status {
        scrollable::Status::Dragged { .. } => COLOR_ACCENT_TEAL,
        scrollable::Status::Hovered { .. } => COLOR_ACCENT_TEAL_HOVER,
        _ => COLOR_TEXT_MUTED,
    };

    let rail = scrollable::Rail {
        background: Some(Background::Color(COLOR_BORDER_SUBTLE)),
        border: Border {
            radius: 0.0.into(),
            width: 0.0,
            color: Color::TRANSPARENT,
        },
        scroller: scrollable::Scroller {
            color: scroller_color,
            border: Border {
                radius: 0.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
        },
    };

    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
    }
}

pub fn technical_text_input(_theme: &iced::Theme, status: text_input::Status) -> text_input::Style {
    let active_border = match status {
        text_input::Status::Focused => Border {
            color: COLOR_ACCENT_TEAL,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_input::Status::Hovered => Border {
            color: COLOR_BORDER_MEDIUM,
            width: 1.0,
            radius: 0.0.into(),
        },
        _ => Border {
            color: COLOR_BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
    };

    text_input::Style {
        background: Background::Color(Color::from_rgb(0.04, 0.04, 0.04)),
        border: active_border,
        icon: COLOR_TEXT_MUTED,
        placeholder: COLOR_TEXT_MUTED,
        value: COLOR_TEXT_PRIMARY,
        selection: COLOR_ACCENT_TEAL,
    }
}

pub fn sort_trigger_button(
    is_open: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = if is_open {
            (Color::from_rgb(0.09, 0.09, 0.09), COLOR_ACCENT_TEAL)
        } else {
            match status {
                button::Status::Hovered => (
                    Color::from_rgb(0.10, 0.10, 0.10),
                    Color::from_rgb(0.24, 0.24, 0.24),
                ),
                button::Status::Pressed => (Color::from_rgb(0.06, 0.06, 0.06), COLOR_ACCENT_TEAL),
                _ => (Color::from_rgb(0.05, 0.05, 0.05), COLOR_BORDER_SUBTLE),
            }
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: COLOR_TEXT_PRIMARY,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 0.0.into(),
            },
            shadow: iced::Shadow::default(),
        }
    }
}

pub fn sort_menu_container(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb(0.07, 0.07, 0.07))),
        border: Border {
            color: Color::from_rgb(0.18, 0.18, 0.18),
            width: 1.0,
            radius: 0.0.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.7),
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
        text_color: Some(COLOR_TEXT_PRIMARY),
    }
}

pub fn sort_menu_item_button(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Hovered => Color::from_rgb(0.12, 0.12, 0.12),
            button::Status::Pressed => Color::from_rgb(0.09, 0.09, 0.09),
            _ => {
                if is_active {
                    Color::from_rgb(0.10, 0.10, 0.10)
                } else {
                    Color::TRANSPARENT
                }
            }
        };

        let text_color = if is_active {
            COLOR_ACCENT_TEAL
        } else {
            match status {
                button::Status::Hovered => Color::WHITE,
                _ => COLOR_TEXT_SECONDARY,
            }
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 0.0.into(),
            },
            shadow: iced::Shadow::default(),
        }
    }
}

pub fn context_menu_item_button(
    is_enabled: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        if !is_enabled {
            return button::Style {
                background: Some(Background::Color(Color::TRANSPARENT)),
                text_color: COLOR_TEXT_DISABLED,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 0.0.into(),
                },
                shadow: iced::Shadow::default(),
            };
        }

        let bg = match status {
            button::Status::Hovered => Color::from_rgb(0.12, 0.12, 0.12),
            button::Status::Pressed => Color::from_rgb(0.09, 0.09, 0.09),
            _ => Color::TRANSPARENT,
        };

        let text_color = match status {
            button::Status::Hovered => Color::WHITE,
            button::Status::Pressed => Color::WHITE,
            _ => COLOR_TEXT_PRIMARY,
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 0.0.into(),
            },
            shadow: iced::Shadow::default(),
        }
    }
}

pub fn transparent_backdrop_button(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(Color::TRANSPARENT)),
        text_color: Color::TRANSPARENT,
        border: Border::default(),
        shadow: iced::Shadow::default(),
    }
}

pub fn modal_dim_backdrop(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.6))),
        ..Default::default()
    }
}

pub fn modal_dim_backdrop_button(_theme: &iced::Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.6))),
        text_color: Color::TRANSPARENT,
        border: Border::default(),
        shadow: iced::Shadow::default(),
    }
}

pub fn clear_search_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let color = match status {
        button::Status::Hovered => COLOR_TEXT_PRIMARY,
        _ => COLOR_TEXT_MUTED,
    };
    button::Style {
        background: Some(Background::Color(Color::TRANSPARENT)),
        text_color: color,
        border: Border::default(),
        shadow: iced::Shadow::default(),
    }
}

pub fn card_quick_play_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.0, 0.85, 0.73),
        button::Status::Pressed => Color::from_rgb(0.0, 0.65, 0.55),
        _ => COLOR_ACCENT_TEAL,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: Color::BLACK,
        border: Border {
            color: Color::BLACK,
            width: 1.0,
            radius: 2.0.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.8),
            offset: iced::Vector::new(0.0, 2.0),
            blur_radius: 6.0,
        },
    }
}

/// Technical brutalist floating frame for hover image preview tooltips.
/// Pass `radius = 0.0` for sharp album squares or `size / 2.0` for circular artist portraits.
pub fn preview_tooltip_container(radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(COLOR_SURFACE_PANEL)),
        border: Border {
            color: COLOR_BORDER_MEDIUM,
            width: 1.0,
            radius: radius.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.85),
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
        text_color: Some(COLOR_TEXT_PRIMARY),
    }
}

/// Technical brutalist section card container used in Settings.
pub fn settings_card_container(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(COLOR_SURFACE_CARD)),
        border: Border {
            color: COLOR_BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(COLOR_TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Selectable Technical Brutalist option card for Settings choices (e.g. audio quality tiers).
pub fn settings_option_card(
    is_selected: bool,
    accent: Color,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = if is_selected {
            let bg = match status {
                button::Status::Hovered => COLOR_SURFACE_ACTIVE,
                button::Status::Pressed => COLOR_SURFACE_PRESSED,
                _ => Color {
                    r: accent.r * 0.10,
                    g: accent.g * 0.10,
                    b: accent.b * 0.10,
                    a: 1.0,
                },
            };
            (bg, accent)
        } else {
            let bg = match status {
                button::Status::Hovered => COLOR_SURFACE_HOVER,
                button::Status::Pressed => COLOR_SURFACE_PRESSED,
                _ => COLOR_SURFACE_CARD,
            };
            let border = match status {
                button::Status::Hovered => COLOR_BORDER_MEDIUM,
                _ => COLOR_BORDER_SUBTLE,
            };
            (bg, border)
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: COLOR_TEXT_PRIMARY,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Rectangular Technical Brutalist On/Off toggle button for Settings switches.
pub fn settings_toggle_button(
    is_enabled: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, text_color, border_color) = if is_enabled {
            let bg = match status {
                button::Status::Hovered => Color::from_rgb(0.0, 0.22, 0.19),
                button::Status::Pressed => COLOR_BADGE_BG,
                _ => COLOR_BADGE_BG,
            };
            (bg, COLOR_ACCENT_TEAL, COLOR_ACCENT_TEAL)
        } else {
            let bg = match status {
                button::Status::Hovered => COLOR_SURFACE_HOVER,
                button::Status::Pressed => COLOR_SURFACE_PRESSED,
                _ => COLOR_SURFACE_PANEL,
            };
            (bg, COLOR_TEXT_SECONDARY, COLOR_BORDER_MEDIUM)
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    }
}

/// Technical Brutalist dropdown selector trigger for Settings.
pub fn settings_pick_list(_theme: &iced::Theme, status: pick_list::Status) -> pick_list::Style {
    let (bg, border_color) = match status {
        pick_list::Status::Hovered => (COLOR_SURFACE_HOVER, Color::from_rgb(0.24, 0.24, 0.24)),
        pick_list::Status::Opened => (COLOR_SURFACE_HOVER, COLOR_ACCENT_TEAL),
        pick_list::Status::Active => (COLOR_SURFACE_PANEL, COLOR_BORDER_MEDIUM),
    };

    pick_list::Style {
        text_color: COLOR_TEXT_PRIMARY,
        placeholder_color: COLOR_TEXT_MUTED,
        handle_color: COLOR_ACCENT_TEAL,
        background: Background::Color(bg),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 0.0.into(),
        },
    }
}

/// Technical Brutalist dropdown popup menu for Settings `pick_list`.
pub fn settings_pick_list_menu(_theme: &iced::Theme) -> menu::Style {
    menu::Style {
        background: Background::Color(Color::from_rgb(0.07, 0.07, 0.07)),
        border: Border {
            color: Color::from_rgb(0.18, 0.18, 0.18),
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: COLOR_TEXT_SECONDARY,
        selected_text_color: COLOR_ACCENT_TEAL,
        selected_background: Background::Color(COLOR_BADGE_BG),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_text_short_string() {
        let text = "Hello World";
        assert_eq!(truncate_text(text, 100.0, 12.0), "Hello\u{00A0}World");
    }

    #[test]
    fn test_truncate_text_long_string() {
        let text = "This is a very long track title that will definitely exceed the boundary";
        let truncated = truncate_text(text, 100.0, 12.0);
        assert!(truncated.ends_with("..."));
        assert!(truncated.len() < text.len());
        // Verify non-breaking space substitution
        assert!(!truncated.contains(' '));
        assert!(truncated.contains('\u{00A0}'));
    }

    #[test]
    fn test_truncate_text_multilingual_cjk_cyrillic() {
        let cjk_title = "宇多田ヒカル - 初恋 (Hatukoi) 2018 Remaster";
        let truncated = truncate_text(cjk_title, 80.0, 12.0);
        assert!(truncated.ends_with("..."));

        let cyrillic_title = "Кино - Группа крови на рукаве, мой порядковый номер";
        let truncated_cyrillic = truncate_text(cyrillic_title, 80.0, 12.0);
        assert!(truncated_cyrillic.ends_with("..."));
    }
}
