//! Authentication view components (login, device auth code, polling status).

use iced::widget::{button, column, container, row, text, vertical_space};
use iced::{Alignment, Element, Length};

use crate::icons;
use crate::message::Message;
use crate::state::AuthState;
use crate::theme;

pub fn view_checking_session<'a>() -> Element<'a, Message> {
    container(
        column![
            text("Neap")
                .size(24)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_PRIMARY),
            row![
                icons::icon(icons::ICON_DOT, 8.0, theme::COLOR_ACCENT_TEAL),
                text("Checking saved session...")
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_SECONDARY),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(12)
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .style(theme::app_background)
    .into()
}

pub fn view_logged_out<'a>(error: Option<&'a str>) -> Element<'a, Message> {
    let mut col = column![
        row![
            text("Neap")
                .size(28)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_PRIMARY),
            icons::icon(icons::ICON_DOT, 10.0, theme::COLOR_ACCENT_TEAL),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        vertical_space().height(16),
        button(text("Log in with Tidal").size(12).font(theme::FONT_MONO))
            .on_press(Message::StartDeviceAuth)
            .style(theme::primary_button)
            .padding([10, 24]),
    ]
    .spacing(8)
    .align_x(Alignment::Center);

    if let Some(err) = error {
        col = col.push(vertical_space().height(8));
        col = col.push(
            text(err)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_DANGER),
        );
    }

    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::app_background)
        .into()
}

pub fn view_authorizing<'a>(auth_state: &'a AuthState) -> Element<'a, Message> {
    let (auth_data, status_msg, error) = match auth_state {
        AuthState::Authorizing {
            auth_data,
            status_msg,
            error,
            ..
        } => (auth_data, status_msg.as_deref(), error.as_deref()),
        _ => {
            return container(text(""))
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        }
    };

    let auth_url = auth_data.auth_url();

    let code_box = container(
        text(&auth_data.user_code)
            .size(32)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_ACCENT_TEAL),
    )
    .padding([8, 20])
    .style(theme::quality_badge_container);

    let mut col = column![
        text("Device Authorization")
            .size(14)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_SECONDARY),
        vertical_space().height(8),
        code_box,
        vertical_space().height(8),
        row![
            button(text("Copy Code").size(11).font(theme::FONT_MONO))
                .on_press(Message::CopyCode(auth_data.user_code.clone()))
                .style(theme::secondary_button)
                .padding([8, 16]),
            button(text("Open Tidal Login").size(11).font(theme::FONT_MONO))
                .on_press(Message::OpenBrowser(auth_url.clone()))
                .style(theme::primary_button)
                .padding([8, 16]),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
        text(auth_url)
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        vertical_space().height(8),
        button(text("Cancel").size(11).font(theme::FONT_MONO))
            .on_press(Message::Logout)
            .style(theme::ghost_button)
            .padding([6, 12]),
    ]
    .spacing(8)
    .align_x(Alignment::Center);

    if let Some(msg) = status_msg {
        col = col.push(
            text(msg)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_ACCENT_TEAL),
        );
    }

    if let Some(err) = error {
        col = col.push(
            text(err)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_DANGER),
        );
    }

    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::app_background)
        .into()
}
