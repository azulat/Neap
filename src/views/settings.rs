//! Multi-tab Settings page view component.
//!
//! Organizes settings into Tidal-aligned sections ordered by importance:
//! `Streaming`, `General`, `Account`, and `About`.

use api::TidalQualityTier;
use iced::widget::{
    button, column, container, horizontal_space, pick_list, row, scrollable, text, vertical_space,
};
use iced::{Alignment, Color, Element, Length, Padding};

use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{AuthState, PlaybackState, SettingsTab};
use crate::storage::{StoragePaths, UserSettings};
use crate::theme;
use crate::views::collection::view_section_container;

#[derive(Debug, Clone, PartialEq, Eq)]
struct AudioOutputOption {
    id: Option<String>,
    label: String,
}

impl std::fmt::Display for AudioOutputOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

fn settings_tab_item<'a>(tab: SettingsTab, current_tab: SettingsTab) -> Element<'a, Message> {
    let is_active = tab == current_tab;

    let label_text = text(tab.label()).size(12).font(theme::FONT_MONO);
    let underline = container(horizontal_space())
        .height(Length::Fixed(2.0))
        .width(Length::Fill)
        .style(theme::collection_tab_underline(is_active));

    let tab_col = column![
        label_text,
        vertical_space().height(Length::Fixed(8.0)),
        underline,
    ]
    .align_x(Alignment::Center);

    let tab_btn = button(tab_col)
        .padding(Padding {
            top: 4.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .style(theme::collection_tab_button(is_active, true));

    with_pointer(tab_btn.on_press(Message::SelectSettingsTab(tab)))
}

fn view_settings_nav<'a>(active_tab: SettingsTab) -> Element<'a, Message> {
    let mut tabs_row = row![].spacing(24).align_y(Alignment::End);
    for tab in SettingsTab::ALL {
        tabs_row = tabs_row.push(settings_tab_item(tab, active_tab));
    }

    let baseline = container(horizontal_space())
        .height(Length::Fixed(1.0))
        .width(Length::Fill)
        .style(theme::horizontal_divider);

    column![tabs_row, baseline].spacing(0).into()
}

fn section_heading<'a>(title: &'a str, subtitle: &'a str) -> Element<'a, Message> {
    column![
        text(title)
            .size(14)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
        text(subtitle)
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_SECONDARY),
    ]
    .spacing(4)
    .into()
}

fn key_value_row<'a>(label: &'a str, value: String) -> Element<'a, Message> {
    let shaping = theme::text_shaping(&value);
    row![
        text(label)
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_SECONDARY)
            .width(Length::Fixed(180.0)),
        text(value)
            .size(11)
            .font(theme::FONT_MONO)
            .shaping(shaping)
            .color(theme::COLOR_TEXT_PRIMARY),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn toggle_setting_row<'a>(
    title: &'a str,
    description: &'a str,
    is_enabled: bool,
    on_toggle: Message,
) -> Element<'a, Message> {
    let state_label = if is_enabled { "On" } else { "Off" };

    let toggle_btn = with_pointer(
        button(
            container(text(state_label).size(11).font(theme::FONT_MONO))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(64.0))
        .height(Length::Fixed(28.0))
        .padding(0)
        .on_press(on_toggle)
        .style(theme::settings_toggle_button(is_enabled)),
    );

    row![
        column![
            text(title)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_PRIMARY),
            text(description)
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_SECONDARY),
        ]
        .spacing(4)
        .width(Length::Fill),
        toggle_btn,
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .into()
}

fn quality_tier_specs(tier: TidalQualityTier) -> (&'static str, &'static str, Color) {
    match tier {
        TidalQualityTier::Low => (
            "AAC · Up to 320 kbps",
            "Lower bandwidth usage for constrained connections.",
            theme::COLOR_QUALITY_LOW,
        ),
        TidalQualityTier::High => (
            "FLAC · 16-bit / 44.1 kHz",
            "Uncompressed CD-quality lossless stereo audio.",
            theme::COLOR_ACCENT_TEAL,
        ),
        TidalQualityTier::Max => (
            "Hi-Res FLAC · Up to 24-bit / 192 kHz",
            "Studio master fidelity when available for the track.",
            theme::COLOR_QUALITY_GOLD,
        ),
    }
}

fn quality_option_card<'a>(
    tier: TidalQualityTier,
    active_tier: TidalQualityTier,
) -> Element<'a, Message> {
    let is_selected = tier == active_tier;
    let (format_spec, description, accent) = quality_tier_specs(tier);

    let card_content = column![
        row![
            text(tier.label())
                .size(13)
                .font(theme::FONT_MONO)
                .color(if is_selected {
                    accent
                } else {
                    theme::COLOR_TEXT_PRIMARY
                }),
            text(format_spec)
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_SECONDARY),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
        text(description)
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
    ]
    .spacing(4)
    .width(Length::Fill);

    with_pointer(
        button(card_content)
            .width(Length::Fill)
            .padding(Padding {
                top: 12.0,
                right: 16.0,
                bottom: 12.0,
                left: 16.0,
            })
            .on_press(Message::SetQualityTier(tier))
            .style(theme::settings_option_card(is_selected, accent)),
    )
}

fn view_streaming_tab<'a>(
    active_quality: TidalQualityTier,
    settings: &'a UserSettings,
    playback: &'a PlaybackState,
) -> Element<'a, Message> {
    let quality_list = column![
        quality_option_card(TidalQualityTier::Max, active_quality),
        quality_option_card(TidalQualityTier::High, active_quality),
        quality_option_card(TidalQualityTier::Low, active_quality),
    ]
    .spacing(8)
    .width(Length::Fill);

    let quality_section = container(
        column![
            section_heading(
                "Default audio quality",
                "Preferred Tidal streaming tier. Syncs with the playback bar and hot-swaps active streams.",
            ),
            quality_list,
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    let default_label = match playback.default_output_device_name.as_deref() {
        Some(name) if !name.is_empty() => format!("System default ({name})"),
        _ => "System default".to_string(),
    };

    let mut output_options = Vec::with_capacity(playback.available_output_devices.len() + 1);
    output_options.push(AudioOutputOption {
        id: None,
        label: default_label,
    });
    for dev in &playback.available_output_devices {
        output_options.push(AudioOutputOption {
            id: Some(dev.id.clone()),
            label: dev.display_name.clone(),
        });
    }

    let selected_output = match settings.audio_output_device.as_deref() {
        None => Some(output_options[0].clone()),
        Some(pref_id) => {
            if let Some(found) = output_options
                .iter()
                .find(|opt| opt.id.as_deref() == Some(pref_id))
            {
                Some(found.clone())
            } else if let Some(ref active) = playback.active_output_device {
                // Preferred device is disconnected; reflect the currently active fallback output.
                output_options
                    .iter()
                    .find(|opt| opt.id.as_deref() == Some(active.device_id.as_str()))
                    .cloned()
                    .or_else(|| {
                        if active.device_id == "default" {
                            Some(output_options[0].clone())
                        } else {
                            Some(AudioOutputOption {
                                id: Some(active.device_id.clone()),
                                label: active.display_name.clone(),
                            })
                        }
                    })
            } else {
                None
            }
        }
    };

    let output_picker = with_pointer(
        pick_list(output_options, selected_output, |opt| {
            Message::SelectAudioOutputDevice(opt.id)
        })
        .placeholder("No output devices available")
        .width(Length::Fill)
        .padding([7, 12])
        .text_size(11)
        .font(theme::FONT_MONO)
        .text_shaping(iced::widget::text::Shaping::Advanced)
        .style(theme::settings_pick_list)
        .menu_style(theme::settings_pick_list_menu),
    );

    let output_section = container(
        column![
            section_heading("Audio output", "Select the playback output device."),
            output_picker,
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    let playback_section = container(
        column![
            section_heading(
                "Playback",
                "Configure seamless transitions between queued tracks.",
            ),
            toggle_setting_row(
                "Gapless playback",
                "Preload the next track within the active buffer window for uninterrupted transitions.",
                settings.gapless_playback,
                Message::ToggleGaplessPlayback,
            ),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    column![quality_section, output_section, playback_section]
        .spacing(16)
        .max_width(760.0)
        .width(Length::Fill)
        .into()
}

fn view_general_tab<'a>(settings: &'a UserSettings) -> Element<'a, Message> {
    let playback_card = container(
        column![
            section_heading(
                "Startup and playback",
                "Control how Neap restores your listening session when launched.",
            ),
            toggle_setting_row(
                "Restore last track and position on launch",
                "Load the last played track and timestamp in Stopped state at startup.",
                settings.restore_playback_on_launch,
                Message::ToggleRestorePlaybackOnLaunch,
            ),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    let interface_card = container(
        column![
            section_heading(
                "Interface and input",
                "Customize scrolling interpolation across library grids and track tables.",
            ),
            toggle_setting_row(
                "Smooth mouse-wheel scrolling",
                "Interpolate discrete wheel ticks; precision touchpads always pass through 1:1.",
                settings.smooth_scrolling,
                Message::ToggleSmoothScrolling,
            ),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    let mode_label = if StoragePaths::is_portable() {
        "Portable (executable data directory)".to_string()
    } else {
        "Standard (OS user directory)".to_string()
    };

    let clear_cache_btn = with_pointer(
        button(text("Clear cover cache").size(11).font(theme::FONT_MONO))
            .padding([7, 14])
            .on_press(Message::ClearImageCache)
            .style(theme::secondary_button),
    );

    let reset_window_btn = with_pointer(
        button(text("Reset window layout").size(11).font(theme::FONT_MONO))
            .padding([7, 14])
            .on_press(Message::ResetWindowGeometry)
            .style(theme::secondary_button),
    );

    let storage_card = container(
        column![
            section_heading(
                "Storage and data",
                "Resolved local paths for settings, session tokens, and image caches.",
            ),
            column![
                key_value_row("Mode", mode_label),
                key_value_row(
                    "Config directory",
                    StoragePaths::config_dir().display().to_string(),
                ),
                key_value_row(
                    "Cache directory",
                    StoragePaths::cache_dir().display().to_string(),
                ),
            ]
            .spacing(8)
            .width(Length::Fill),
            row![clear_cache_btn, reset_window_btn]
                .spacing(10)
                .align_y(Alignment::Center),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    column![playback_card, interface_card, storage_card]
        .spacing(16)
        .max_width(760.0)
        .width(Length::Fill)
        .into()
}

fn view_account_tab<'a>(auth_state: &'a AuthState) -> Element<'a, Message> {
    let (user_id, email, username, full_name, country_code) = match auth_state {
        AuthState::Authenticated {
            user_id,
            email,
            username,
            full_name,
            country_code,
        } => (
            user_id.to_string(),
            email.clone().unwrap_or_else(|| "Not provided".into()),
            username
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| "Not set".into()),
            full_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string),
            country_code.clone().unwrap_or_else(|| "Unknown".into()),
        ),
        _ => (
            "0".into(),
            "Not signed in".into(),
            "Not signed in".into(),
            None,
            "Unknown".into(),
        ),
    };

    let mut details_col = column![
        key_value_row("Email", email),
        key_value_row("Username", username),
    ]
    .spacing(8)
    .width(Length::Fill);

    if let Some(name) = full_name {
        details_col = details_col.push(key_value_row("Name", name));
    }

    details_col = details_col
        .push(key_value_row("User ID", user_id))
        .push(key_value_row("Country", country_code))
        .push(key_value_row(
            "Session",
            "OAuth 2.0 Device Flow · Active".into(),
        ));

    let manage_btn = with_pointer(
        button(text("Manage Tidal account").size(11).font(theme::FONT_MONO))
            .padding([7, 14])
            .on_press(Message::OpenBrowser("https://account.tidal.com".into()))
            .style(theme::secondary_button),
    );

    let logout_btn = with_pointer(
        button(
            text("Log out")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_DANGER),
        )
        .padding([7, 14])
        .on_press(Message::Logout)
        .style(theme::secondary_button),
    );

    let profile_card = container(
        column![
            section_heading(
                "Tidal profile",
                "Authenticated account details and session management.",
            ),
            details_col,
            row![manage_btn, logout_btn]
                .spacing(10)
                .align_y(Alignment::Center),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    column![profile_card]
        .spacing(16)
        .max_width(760.0)
        .width(Length::Fill)
        .into()
}

fn view_about_tab<'a>() -> Element<'a, Message> {
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));

    let about_card = container(
        column![
            section_heading(
                "Neap",
                "Native, ultra-lightweight desktop client for Tidal.",
            ),
            column![
                key_value_row("Version", version),
                key_value_row("UI framework", "Iced (wgpu)".into()),
                key_value_row("Audio engine", "Symphonia · Rodio / CPAL".into()),
                key_value_row("Networking", "reqwest · rustls (pure Rust TLS)".into()),
                key_value_row("Typography", "WenQuanYi Micro Hei Mono".into()),
                key_value_row("License", "GPL-3.0-or-later".into()),
            ]
            .spacing(8)
            .width(Length::Fill),
        ]
        .spacing(14)
        .width(Length::Fill),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::settings_card_container);

    column![about_card]
        .spacing(16)
        .max_width(760.0)
        .width(Length::Fill)
        .into()
}

/// Render the full Settings page with horizontal Tidal-aligned tabs.
pub fn view_settings<'a>(
    active_tab: SettingsTab,
    settings: &'a UserSettings,
    playback: &'a PlaybackState,
    auth_state: &'a AuthState,
) -> Element<'a, Message> {
    let nav_bar = view_settings_nav(active_tab);

    let body: Element<'a, Message> = match active_tab {
        SettingsTab::Streaming => view_streaming_tab(playback.quality_tier, settings, playback),
        SettingsTab::General => view_general_tab(settings),
        SettingsTab::Account => view_account_tab(auth_state),
        SettingsTab::About => view_about_tab(),
    };

    let scroll_body = crate::views::smooth_scroll(
        scrollable(container(body).width(Length::Fill).padding(Padding {
            top: 4.0,
            right: theme::SCROLLBAR_GUTTER,
            bottom: 24.0,
            left: 0.0,
        }))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable),
    );

    view_section_container("Settings", nav_bar, scroll_body)
}
