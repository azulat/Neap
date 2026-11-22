//! Bottom playback dock bar view component.

use api::{format_duration_secs, TidalQualityTier};
use audio::PlaybackStatus;
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::widget::{button, column, container, horizontal_space, image, row, slider, stack, text};
use iced::{Alignment, Element, Event, Length, Point, Rectangle, Size};
use std::time::Duration;

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{PlaybackState, RepeatMode, SettingsTab};
use crate::theme;
use crate::views::context_menu::playback_menu_button_area;

pub const PLAYBACK_BAR_HEIGHT: f32 = 94.0;
pub const COVER_SIZE: f32 = 57.0;
/// Matches the 24x24 button and 15px icon geometry used for inline track favorite hearts in track grids.
const TRACK_ACTION_BUTTON_SIZE: f32 = 24.0;
const TRACK_ACTION_ICON_SIZE: f32 = 15.0;
const TRACK_ACTIONS_SPACING: f32 = 4.0;
const TITLE_ACTIONS_GAP: f32 = 6.0;
const TRACK_ACTIONS_GROUP_WIDTH: f32 = TRACK_ACTION_BUTTON_SIZE * 2.0 + TRACK_ACTIONS_SPACING;

/// Compute `(title_budget, artist_budget)` inside the left section of the playback bar
/// for the current window width so text truncates cleanly with ellipsis without starving
/// the fixed-size heart and options buttons.
fn compute_left_info_budgets(window_width: f32, has_track: bool) -> (f32, f32) {
    // Bar padding: 20px left + 20px right = 40px; two 16px gaps between 3 sections = 32px.
    let bar_inner_w = (window_width - 40.0 - 32.0).max(0.0);
    // Left section occupies FillPortion(3) out of (3 + 5 + 4 = 12).
    let left_w = bar_inner_w * (3.0 / 12.0);
    // Subtract cover art (57px) + row spacing (12px).
    let info_w = (left_w - COVER_SIZE - 12.0).max(0.0);
    let artist_budget = info_w.max(20.0);
    let title_budget = if has_track {
        (info_w - TRACK_ACTIONS_GROUP_WIDTH - TITLE_ACTIONS_GAP).max(20.0)
    } else {
        artist_budget
    };
    (title_budget, artist_budget)
}

/// Custom single-row layout pairing a truncatable title with fixed-size trailing action buttons.
///
/// Always reserves the full intrinsic width of `actions` first so the heart and `...` buttons
/// never shrink or disappear on narrow viewports, while keeping them positioned snugly right
/// next to short titles on wide viewports.
struct TitleActionRow<'a> {
    children: [Element<'a, Message>; 2],
    spacing: f32,
}

impl<'a> TitleActionRow<'a> {
    fn new(
        title: impl Into<Element<'a, Message>>,
        actions: impl Into<Element<'a, Message>>,
        spacing: f32,
    ) -> Self {
        Self {
            children: [title.into(), actions.into()],
            spacing,
        }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for TitleActionRow<'a> {
    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max = limits.max();

        // 1. Lay out trailing action buttons first with unconstrained width (within row max)
        // so their fixed 24x24 dimensions are strictly preserved.
        let actions_limits = layout::Limits::new(Size::ZERO, max);
        let actions_node =
            self.children[1]
                .as_widget()
                .layout(&mut tree.children[1], renderer, &actions_limits);
        let actions_size = actions_node.size();

        // 2. Give the title only the remaining horizontal budget so it can never crowd actions.
        let gap = if actions_size.width > 0.0 {
            self.spacing
        } else {
            0.0
        };
        let max_title_w = (max.width - actions_size.width - gap).max(0.0);
        let title_limits = layout::Limits::new(Size::ZERO, Size::new(max_title_w, max.height));
        let title_node =
            self.children[0]
                .as_widget()
                .layout(&mut tree.children[0], renderer, &title_limits);
        let title_size = title_node.size();

        let row_height = title_size.height.max(actions_size.height);
        let title_y = ((row_height - title_size.height) / 2.0).max(0.0);
        let actions_y = ((row_height - actions_size.height) / 2.0).max(0.0);
        let actions_x = if title_size.width > 0.0 {
            (title_size.width + self.spacing).min((max.width - actions_size.width).max(0.0))
        } else {
            0.0
        };

        let placed_title = title_node.move_to(Point::new(0.0, title_y));
        let placed_actions = actions_node.move_to(Point::new(actions_x, actions_y));
        let content_width = (actions_x + actions_size.width).min(max.width);

        layout::Node::with_children(
            limits.resolve(
                Length::Fill,
                Length::Shrink,
                Size::new(content_width, row_height),
            ),
            vec![placed_title, placed_actions],
        )
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        operation.container(None, layout.bounds(), &mut |operation| {
            self.children
                .iter()
                .zip(&mut tree.children)
                .zip(layout.children())
                .for_each(|((child, state), child_layout)| {
                    child
                        .as_widget()
                        .operate(state, child_layout, renderer, operation);
                });
        });
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> iced::event::Status {
        self.children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .map(|((child, state), child_layout)| {
                child.as_widget_mut().on_event(
                    state,
                    event.clone(),
                    child_layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                )
            })
            .fold(iced::event::Status::Ignored, iced::event::Status::merge)
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), child_layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, child_layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((child, state), child_layout) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            child.as_widget().draw(
                state,
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        overlay::from_children(&mut self.children, tree, layout, renderer, translation)
    }
}

pub fn view_playback_bar<'a>(
    playback: &'a PlaybackState,
    is_current_liked: bool,
    is_menu_open: bool,
    is_queue_open: bool,
    window_width: f32,
) -> Element<'a, Message> {
    let (total_sec, current_sec, title, artist) = if let Some(track) = playback.current_track() {
        (
            track.duration,
            playback.current_position.as_secs().min(track.duration),
            track.title.clone(),
            track.artists_display(),
        )
    } else {
        (0, 0, "No track selected".to_string(), String::new())
    };

    let cover_inner: Element<'a, Message> = if let Some(ref handle) = playback.cover_handle {
        image(handle.clone())
            .width(Length::Fixed(COVER_SIZE))
            .height(Length::Fixed(COVER_SIZE))
            .content_fit(iced::ContentFit::Cover)
            .into()
    } else {
        container(icons::icon(
            icons::ICON_MUSIC,
            23.0,
            theme::COLOR_ACCENT_TEAL,
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    };

    let album_target = playback.current_track().and_then(|track| {
        track.album.clone().map(|mut album| {
            if album.artists.is_empty() {
                album.artists = track.artists.clone();
            }
            if album.artist.is_none() {
                album.artist = track.artist.clone();
            }
            album
        })
    });

    let cover_element: Element<'a, Message> = if let Some(album) = album_target {
        with_pointer(
            button(cover_inner)
                .width(Length::Fixed(COVER_SIZE))
                .height(Length::Fixed(COVER_SIZE))
                .padding(0)
                .on_press(Message::SelectAlbum(album))
                .style(theme::cover_link_button),
        )
    } else {
        container(cover_inner)
            .width(Length::Fixed(COVER_SIZE))
            .height(Length::Fixed(COVER_SIZE))
            .style(theme::cover_placeholder)
            .into()
    };

    // Left section (Now playing track info + Heart & More options actions)
    let (title_budget, artist_budget) =
        compute_left_info_budgets(window_width, playback.current_track().is_some());
    let display_title = theme::truncate_text(&title, title_budget, 12.0);
    let display_artist = theme::truncate_text(&artist, artist_budget, 11.0);

    let title_shaping = theme::text_shaping(&display_title);
    let artist_shaping = theme::text_shaping(&display_artist);

    let title_text = container(
        text(display_title)
            .size(12)
            .font(theme::FONT_MONO)
            .shaping(title_shaping)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(theme::COLOR_TEXT_PRIMARY),
    )
    .clip(true);

    let title_row: Element<'a, Message> = if let Some(track) = playback.current_track() {
        let (heart_svg, heart_color) = if is_current_liked {
            (icons::ICON_HEART_FILLED, theme::COLOR_ACCENT_TEAL)
        } else {
            (icons::ICON_HEART, theme::COLOR_TEXT_MUTED)
        };

        let heart_btn = with_pointer(
            button(
                container(icons::icon(heart_svg, TRACK_ACTION_ICON_SIZE, heart_color))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fixed(TRACK_ACTION_BUTTON_SIZE))
            .height(Length::Fixed(TRACK_ACTION_BUTTON_SIZE))
            .padding(0)
            .on_press(Message::ToggleFavoriteTrack(track.id))
            .style(theme::heart_button(is_current_liked)),
        );

        let (more_color, more_style): (
            iced::Color,
            fn(&iced::Theme, button::Status) -> button::Style,
        ) = if is_menu_open {
            (theme::COLOR_ACCENT_TEAL, theme::accent_ghost_button)
        } else {
            (theme::COLOR_TEXT_MUTED, theme::ghost_button)
        };

        let more_btn_inner = with_pointer(
            button(
                container(icons::icon(
                    icons::ICON_MORE,
                    TRACK_ACTION_ICON_SIZE,
                    more_color,
                ))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            )
            .width(Length::Fixed(TRACK_ACTION_BUTTON_SIZE))
            .height(Length::Fixed(TRACK_ACTION_BUTTON_SIZE))
            .padding(0)
            // Left click is intercepted by PlaybackMenuButtonArea with exact layout coords;
            // keeping `on_press` active enables normal hover styling on the button.
            .on_press(Message::OpenPlaybackTrackMenu {
                track: track.clone(),
                position: iced::Point::new(120.0, 700.0),
            })
            .style(more_style),
        );

        let more_btn = playback_menu_button_area(more_btn_inner, track.clone());

        let actions = row![heart_btn, more_btn]
            .spacing(TRACK_ACTIONS_SPACING)
            .align_y(Alignment::Center);

        Element::new(TitleActionRow::new(title_text, actions, TITLE_ACTIONS_GAP))
    } else {
        title_text.into()
    };

    let artist_row: Element<'a, Message> = if let Some(track) = playback.current_track() {
        let artists = track.all_artists();
        if artists.is_empty() {
            container(
                text(display_artist)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .shaping(artist_shaping)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(theme::COLOR_TEXT_SECONDARY),
            )
            .clip(true)
            .into()
        } else {
            let sep_w = theme::estimate_text_width(", ", 11.0);
            let mut remaining = artist_budget;
            let mut items = row![].align_y(Alignment::Center);

            for (idx, artist_obj) in artists.into_iter().enumerate() {
                if idx > 0 {
                    if remaining <= sep_w + 18.0 {
                        break;
                    }
                    items = items.push(
                        text(",\u{00A0}")
                            .size(11)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(theme::COLOR_TEXT_SECONDARY),
                    );
                    remaining -= sep_w;
                }

                let label = theme::truncate_text(&artist_obj.name, remaining, 11.0);
                let used_w = theme::estimate_text_width(&label, 11.0);
                let was_truncated = label.ends_with("...") && !artist_obj.name.ends_with("...");
                let shaping = theme::text_shaping(&label);

                items = items.push(with_pointer(
                    button(
                        text(label)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .shaping(shaping)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding(0)
                    .on_press(Message::SelectArtist(artist_obj))
                    .style(theme::table_link_button(theme::COLOR_TEXT_SECONDARY)),
                ));

                remaining = (remaining - used_w).max(0.0);
                if was_truncated {
                    break;
                }
            }

            container(items).clip(true).into()
        }
    } else {
        container(
            text(display_artist)
                .size(11)
                .font(theme::FONT_MONO)
                .shaping(artist_shaping)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_SECONDARY),
        )
        .clip(true)
        .into()
    };

    let left_section = row![
        cover_element,
        column![title_row, artist_row]
            .spacing(2)
            .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    // Center section (Transport controls & Progress slider)
    let play_icon_svg = match playback.status {
        PlaybackStatus::Playing => icons::ICON_PAUSE,
        _ => icons::ICON_PLAY,
    };

    let is_shuffled = playback.queue.is_shuffled();
    let shuffle_color = if is_shuffled {
        theme::COLOR_ACCENT_TEAL
    } else {
        theme::COLOR_TEXT_SECONDARY
    };
    let shuffle_style = if is_shuffled {
        theme::accent_ghost_button
    } else {
        theme::ghost_button
    };

    let repeat_mode = playback.queue.repeat_mode();
    let is_repeat_active = repeat_mode.is_active();
    let repeat_color = if is_repeat_active {
        theme::COLOR_ACCENT_TEAL
    } else {
        theme::COLOR_TEXT_SECONDARY
    };
    let repeat_style = if is_repeat_active {
        theme::accent_ghost_button
    } else {
        theme::ghost_button
    };

    let repeat_content: Element<'a, Message> = match repeat_mode {
        RepeatMode::Once => {
            let base_icon = container(icons::icon(icons::ICON_REPEAT, 13.0, repeat_color))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill);

            const BADGE_SIZE: f32 = 11.0;
            let badge = container(
                container(
                    text("1")
                        .size(7)
                        .font(theme::FONT_MONO)
                        .color(theme::COLOR_BG_BASE),
                )
                .width(Length::Fixed(BADGE_SIZE))
                .height(Length::Fixed(BADGE_SIZE))
                .center_x(Length::Fixed(BADGE_SIZE))
                .center_y(Length::Fixed(BADGE_SIZE))
                .style(|_| container::Style {
                    background: Some(iced::Background::Color(theme::COLOR_ACCENT_TEAL)),
                    border: iced::Border {
                        radius: (BADGE_SIZE / 2.0).into(),
                        width: 1.0,
                        color: theme::COLOR_BG_BASE,
                    },
                    ..Default::default()
                }),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Start)
            .padding(iced::Padding {
                top: 4.0,
                right: 4.0,
                bottom: 0.0,
                left: 0.0,
            });

            stack![base_icon, badge].into()
        }
        _ => container(icons::icon(icons::ICON_REPEAT, 13.0, repeat_color))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into(),
    };

    let transport_controls = row![
        button(
            container(icons::icon(icons::ICON_SHUFFLE, 13.0, shuffle_color))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .padding(0)
        .on_press(Message::ToggleShuffle)
        .style(shuffle_style),
        button(
            container(icons::icon(
                icons::ICON_PREV,
                13.0,
                theme::COLOR_TEXT_PRIMARY,
            ))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .padding(0)
        .on_press(Message::PreviousTrack)
        .style(theme::ghost_button),
        button(
            container(icons::icon(play_icon_svg, 14.0, theme::COLOR_BG_BASE))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(40.0))
        .height(Length::Fixed(32.0))
        .padding(0)
        .on_press(Message::TogglePlayPause)
        .style(theme::primary_button),
        button(
            container(icons::icon(
                icons::ICON_NEXT,
                13.0,
                theme::COLOR_TEXT_PRIMARY,
            ))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .padding(0)
        .on_press(Message::NextTrack)
        .style(theme::ghost_button),
        button(repeat_content)
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .padding(0)
            .on_press(Message::ToggleRepeat)
            .style(repeat_style),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let progress_slider = with_pointer(
        slider(
            0.0..=(total_sec as f32).max(1.0),
            current_sec as f32,
            |val| Message::SeekPreview(Duration::from_secs(val as u64)),
        )
        .on_release(Message::SeekRelease)
        .step(1.0_f32)
        .style(theme::technical_slider)
        .width(Length::Fill),
    );

    let progress_row = row![
        text(format_duration_secs(current_sec))
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED)
            .width(Length::Fixed(40.0)),
        progress_slider,
        text(format_duration_secs(total_sec))
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED)
            .width(Length::Fixed(40.0)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let center_section = container(
        column![transport_controls, progress_row]
            .spacing(4)
            .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .max_width(700.0);

    // Right section (Quality selector & Volume slider)
    let vol_pct = playback.volume_percent();

    let available_tiers = playback
        .current_track()
        .map(|t| t.available_quality_tiers())
        .unwrap_or_else(|| {
            vec![
                TidalQualityTier::Low,
                TidalQualityTier::High,
                TidalQualityTier::Max,
            ]
        });

    let effective_tier = if available_tiers.contains(&playback.quality_tier) {
        playback.quality_tier
    } else {
        available_tiers
            .last()
            .copied()
            .unwrap_or(TidalQualityTier::High)
    };

    let queue_icon_color = if is_queue_open {
        theme::COLOR_ACCENT_TEAL
    } else {
        theme::COLOR_TEXT_MUTED
    };

    let queue_button = with_pointer(
        button(
            container(icons::icon(icons::ICON_QUEUE, 14.0, queue_icon_color))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .padding(0)
        .on_press(Message::ToggleQueueView)
        .style(theme::ghost_button),
    );

    let quality_button = with_pointer(
        button(text(effective_tier.label()).size(10).font(theme::FONT_MONO))
            .padding([3, 8])
            .on_press(Message::SelectSettingsTab(SettingsTab::Streaming))
            .style(theme::quality_tier_button(effective_tier)),
    );

    let volume_slider_style = if playback.is_muted {
        theme::technical_slider_muted
    } else {
        theme::technical_slider
    };

    let volume_slider = with_pointer(
        slider(0.0..=1.0, playback.volume, Message::SetVolume)
            .step(0.01_f32)
            .style(volume_slider_style)
            .width(Length::Fixed(106.0)),
    );

    let (volume_icon_svg, volume_icon_color) = if playback.is_muted {
        (icons::ICON_VOLUME_MUTE, theme::COLOR_TEXT_SECONDARY)
    } else {
        (icons::ICON_VOLUME, theme::COLOR_TEXT_MUTED)
    };

    let volume_button = with_pointer(
        button(
            container(icons::icon(volume_icon_svg, 14.0, volume_icon_color))
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .padding(0)
        .on_press(Message::ToggleMute)
        .style(theme::ghost_button),
    );

    let pct_color = if playback.is_muted {
        theme::COLOR_TEXT_MUTED
    } else {
        theme::COLOR_TEXT_SECONDARY
    };

    let volume_pct_container = container(
        text(format!("{vol_pct}%"))
            .size(11)
            .font(theme::FONT_MONO)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(pct_color),
    )
    .width(Length::Fixed(38.0))
    .height(Length::Fixed(16.0))
    .align_x(Alignment::End)
    .center_y(Length::Fixed(16.0));

    let volume_group = row![volume_button, volume_slider, volume_pct_container]
        .spacing(6)
        .align_y(Alignment::Center);

    let right_section = row![
        queue_button,
        quality_button,
        horizontal_space().width(4),
        volume_group
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let left_container = container(left_section)
        .width(Length::FillPortion(3))
        .align_x(Alignment::Start)
        .align_y(Alignment::Center);

    let center_container = container(center_section)
        .width(Length::FillPortion(5))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center);

    let right_container = container(right_section)
        .width(Length::FillPortion(4))
        .align_x(Alignment::End)
        .align_y(Alignment::Center);

    let bar_content = row![left_container, center_container, right_container]
        .spacing(16)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .height(Length::Fill);

    container(bar_content)
        .width(Length::Fill)
        .height(Length::Fixed(PLAYBACK_BAR_HEIGHT))
        .padding([10, 20])
        .style(theme::playback_bar_container)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_left_info_budgets_reserve_action_buttons_at_min_and_wide_widths() {
        let (title_narrow, artist_narrow) = compute_left_info_budgets(900.0, true);
        // At 900px: bar_inner = 828, left = 207, info = 138, actions + gap = 58 -> title = 80
        assert!((artist_narrow - 138.0).abs() < 0.01);
        assert!(
            (title_narrow - (138.0 - TRACK_ACTIONS_GROUP_WIDTH - TITLE_ACTIONS_GAP)).abs() < 0.01
        );
        assert!(
            title_narrow + TRACK_ACTIONS_GROUP_WIDTH + TITLE_ACTIONS_GAP <= artist_narrow + 0.01
        );

        let (title_wide, artist_wide) = compute_left_info_budgets(1920.0, true);
        assert!(title_wide > title_narrow);
        assert!(artist_wide > artist_narrow);

        let (title_no_track, artist_no_track) = compute_left_info_budgets(900.0, false);
        assert!((title_no_track - artist_no_track).abs() < 0.01);
    }
}
