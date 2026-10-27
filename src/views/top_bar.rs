//! Persistent top bar navigation component.

use iced::widget::{button, container, horizontal_space, row};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::NavigationHistory;
use crate::theme;

pub fn view_top_bar<'a>(history: &'a NavigationHistory) -> Element<'a, Message> {
    let can_back = history.can_go_back();
    let can_forward = history.can_go_forward();

    let back_icon = icons::icon(
        icons::ICON_CHEVRON_LEFT,
        14.0,
        if can_back {
            theme::COLOR_TEXT_PRIMARY
        } else {
            theme::COLOR_TEXT_DISABLED
        },
    );

    let mut back_btn = button(
        container(back_icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .width(Length::Fixed(28.0))
    .height(Length::Fixed(28.0))
    .padding(0)
    .style(theme::nav_control_button(can_back));

    if can_back {
        back_btn = back_btn.on_press(Message::NavigateBack);
    }

    let forward_icon = icons::icon(
        icons::ICON_CHEVRON_RIGHT,
        14.0,
        if can_forward {
            theme::COLOR_TEXT_PRIMARY
        } else {
            theme::COLOR_TEXT_DISABLED
        },
    );

    let mut forward_btn = button(
        container(forward_icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .width(Length::Fixed(28.0))
    .height(Length::Fixed(28.0))
    .padding(0)
    .style(theme::nav_control_button(can_forward));

    if can_forward {
        forward_btn = forward_btn.on_press(Message::NavigateForward);
    }

    let nav_cluster = row![
        if can_back {
            with_pointer(back_btn)
        } else {
            back_btn.into()
        },
        if can_forward {
            with_pointer(forward_btn)
        } else {
            forward_btn.into()
        },
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let bar = row![nav_cluster, horizontal_space()]
        .width(Length::Fill)
        .align_y(Alignment::Center);

    container(bar)
        .width(Length::Fill)
        .padding(Padding {
            top: 14.0,
            right: 24.0,
            bottom: 2.0,
            left: 24.0,
        })
        .style(theme::top_bar_container)
        .into()
}
