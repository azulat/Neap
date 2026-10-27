//! Search catalog view placeholder component.

use iced::widget::{column, container, text};
use iced::{Element, Length};

use crate::message::Message;
use crate::theme;

pub fn view_search<'a>() -> Element<'a, Message> {
    let col = column![
        text("Search")
            .size(18)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
        text("Search catalog functionality coming soon.")
            .size(12)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
    ]
    .spacing(12);

    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(24)
        .into()
}
