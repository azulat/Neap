//! Bottom playback dock bar view component.

use api::{format_duration_secs, TidalQualityTier};
use audio::PlaybackStatus;
use iced::widget::{button, column, container, horizontal_space, image, row, slider, stack, text};
use iced::{Alignment, Element, Length};
use std::time::Duration;

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{PlaybackState, RepeatMode, SettingsTab};
use crate::theme;
use crate::views::context_menu::playback_menu_button_area;

pub const PLAYBACK_BAR_HEIGHT: f32 = 94.0;
pub const COVER_SIZE: f32 = 57.0;

pub fn view_playback_bar<'a>(
    playback: &'a PlaybackState,
    is_current_liked: bool,
    is_menu_open: bool,
    is_queue_open: bool,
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

    let cover_element: Element<'a, Message> = if let Some(ref handle) = playback.cover_handle {
        container(
            image(handle.clone())
                .width(Length::Fixed(COVER_SIZE))
                .height(Length::Fixed(COVER_SIZE))
                .content_fit(iced::ContentFit::Cover),
        )
        .width(Length::Fixed(COVER_SIZE))
        .height(Length::Fixed(COVER_SIZE))
        .style(theme::cover_placeholder)
        .into()
    } else {
        container(icons::icon(
            icons::ICON_MUSIC,
            23.0,
            theme::COLOR_ACCENT_TEAL,
        ))
        .width(Length::Fixed(COVER_SIZE))
        .height(Length::Fixed(COVER_SIZE))
        .center_x(Length::Fixed(COVER_SIZE))
        .center_y(Length::Fixed(COVER_SIZE))
        .style(theme::cover_placeholder)
        .into()
    };

    // Left section (Now playing track info + Heart & More options actions)
    let title_budget = if playback.current_track().is_some() {
        190.0
    } else {
        260.0
    };
    let display_title = theme::truncate_text(&title, title_budget, 12.0);
    let display_artist = theme::truncate_text(&artist, 250.0, 11.0);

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
                container(icons::icon(heart_svg, 12.0, heart_color))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(22.0))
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
                container(icons::icon(icons::ICON_MORE, 13.0, more_color))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(22.0))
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

        row![title_text, heart_btn, more_btn]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
    } else {
        title_text.into()
    };

    let left_section = row![
        cover_element,
        column![
            title_row,
            container(
                text(display_artist)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .shaping(artist_shaping)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(theme::COLOR_TEXT_SECONDARY)
            )
            .clip(true),
        ]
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
