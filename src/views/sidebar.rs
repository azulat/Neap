//! Navigation sidebar view component.

use iced::widget::{button, column, container, horizontal_space, row, text, vertical_space};
use iced::{Alignment, Element, Length};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{AuthState, NavTab};
use crate::theme;

fn nav_item<'a>(
    icon_svg: &'static str,
    label: &'a str,
    tab: NavTab,
    current_tab: NavTab,
    enabled: bool,
) -> Element<'a, Message> {
    let is_active = enabled && current_tab == tab;
    let icon_color = if !enabled {
        theme::COLOR_TEXT_DISABLED
    } else if is_active {
        theme::COLOR_ACCENT_TEAL
    } else {
        theme::COLOR_TEXT_SECONDARY
    };

    let content = row![
        icons::icon(icon_svg, 13.0, icon_color),
        text(label).size(12).font(theme::FONT_MONO),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let btn = button(content)
        .width(Length::Fill)
        .padding([8, 12])
        .style(theme::nav_button(is_active));

    if enabled {
        with_pointer(btn.on_press(Message::SelectTab(tab)))
    } else {
        btn.into()
    }
}

pub fn view_sidebar<'a>(auth_state: &'a AuthState, current_tab: NavTab) -> Element<'a, Message> {
    let (user_id, email) = match auth_state {
        AuthState::Authenticated { user_id, email } => (*user_id, email.as_deref()),
        _ => (0, None),
    };

    let user_display = email.unwrap_or("Tidal User");

    let brand_header = row![
        text("Neap")
            .size(18)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
        icons::icon(icons::ICON_DOT, 8.0, theme::COLOR_ACCENT_TEAL),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let top_divider = container(horizontal_space())
        .height(1)
        .width(Length::Fill)
        .style(theme::horizontal_divider);

    let footer_divider = container(horizontal_space())
        .height(1)
        .width(Length::Fill)
        .style(theme::horizontal_divider);

    let primary_nav = column![nav_item(
        icons::ICON_SEARCH,
        "Search",
        NavTab::Search,
        current_tab,
        true,
    )]
    .spacing(4);

    let collection_nav = column![
        nav_item(
            icons::ICON_COLLECTION,
            "Collection",
            NavTab::Collection,
            current_tab,
            true,
        ),
        nav_item(
            icons::ICON_BOOKMARK,
            "Save for Later",
            NavTab::SaveForLater,
            current_tab,
            false,
        ),
    ]
    .spacing(4);

    let user_footer = column![
        footer_divider,
        vertical_space().height(6),
        text(user_display)
            .size(12)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
        text(format!("User: {user_id}"))
            .size(10)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        vertical_space().height(6),
        with_pointer(
            button(text("Log out").size(11).font(theme::FONT_MONO))
                .width(Length::Fill)
                .padding([6, 10])
                .on_press(Message::Logout)
                .style(theme::secondary_button),
        ),
    ]
    .spacing(4);

    let sidebar_col = column![
        brand_header,
        vertical_space().height(8),
        primary_nav,
        vertical_space().height(4),
        top_divider,
        vertical_space().height(4),
        collection_nav,
        vertical_space(),
        user_footer,
    ]
    .spacing(8)
    .width(Length::Fill)
    .height(Length::Fill);

    container(sidebar_col)
        .width(Length::Fixed(220.0))
        .height(Length::Fill)
        .padding(16)
        .style(theme::sidebar_container)
        .into()
}
