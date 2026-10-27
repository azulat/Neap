//! Technical brutalist dropdown components for sorting and actions.

use iced::widget::{button, column, container, horizontal_space, row, stack, text, vertical_space};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::catalog::SortDirection;
use crate::theme;

pub struct SortOption<T> {
    pub value: T,
    pub label: &'static str,
}

/// Render the "Sort by: [ Trigger ▼ ]" toolbar row element.
pub fn view_sort_dropdown_trigger<'a, T: Copy + PartialEq + 'static>(
    current_col: T,
    current_dir: SortDirection,
    options: &'static [SortOption<T>],
    is_open: bool,
    on_toggle: Message,
) -> Element<'a, Message> {
    let sort_svg = match current_dir {
        SortDirection::Ascending => icons::ICON_SORT_ASC,
        SortDirection::Descending => icons::ICON_SORT_DESC,
    };

    let current_label = options
        .iter()
        .find(|opt| opt.value == current_col)
        .map(|opt| opt.label)
        .unwrap_or("");

    let trigger_content = row![
        text(current_label)
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
        horizontal_space(),
        icons::icon(sort_svg, 10.0, theme::COLOR_ACCENT_TEAL),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let trigger_btn = with_pointer(
        button(
            container(trigger_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(144.0))
        .height(Length::Fixed(28.0))
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        })
        .on_press(on_toggle)
        .style(theme::sort_trigger_button(is_open)),
    );

    row![
        text("Sort by:")
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        trigger_btn,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// Render the popup menu layer for sorting with full outside-click dismissal.
pub fn view_sort_menu_layer<'a, T: Copy + PartialEq + 'static>(
    current_col: T,
    current_dir: SortDirection,
    options: &'static [SortOption<T>],
    left_offset: f32,
    top_offset: f32,
    on_close: Message,
    on_select: impl Fn(T) -> Message + 'static,
) -> Element<'a, Message> {
    let mut menu_col = column![].spacing(2);

    for opt in options {
        let is_active = current_col == opt.value;
        let sort_svg = match current_dir {
            SortDirection::Ascending => icons::ICON_SORT_ASC,
            SortDirection::Descending => icons::ICON_SORT_DESC,
        };

        let mut row_content = row![
            text(opt.label).size(11).font(theme::FONT_MONO),
            horizontal_space(),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        if is_active {
            row_content = row_content.push(icons::icon(sort_svg, 10.0, theme::COLOR_ACCENT_TEAL));
        }

        let item_btn = with_pointer(
            button(
                container(row_content)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fixed(28.0))
            .padding(Padding {
                top: 0.0,
                right: 10.0,
                bottom: 0.0,
                left: 10.0,
            })
            .on_press(on_select(opt.value))
            .style(theme::sort_menu_item_button(is_active)),
        );

        menu_col = menu_col.push(item_btn);
    }

    let menu_container = container(menu_col)
        .width(Length::Fixed(144.0))
        .padding(4)
        .style(theme::sort_menu_container);

    let backdrop = button(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(0)
    .on_press(on_close)
    .style(theme::transparent_backdrop_button);

    let menu_row = row![
        horizontal_space().width(Length::Fixed(left_offset)),
        menu_container,
        horizontal_space(),
    ]
    .width(Length::Fill)
    .align_y(Alignment::Start);

    let menu_layer = container(
        column![vertical_space().height(Length::Fixed(top_offset)), menu_row,]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill);

    stack![backdrop, menu_layer].into()
}

/// Render the "+ New" trigger button.
pub fn view_new_button<'a>(is_open: bool, on_toggle: Message) -> Element<'a, Message> {
    let btn_content = row![
        icons::icon(icons::ICON_PLUS, 11.0, theme::COLOR_ACCENT_TEAL),
        text("New")
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    with_pointer(
        button(
            container(btn_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(84.0))
        .height(Length::Fixed(28.0))
        .padding(Padding {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        })
        .on_press(on_toggle)
        .style(theme::sort_trigger_button(is_open)),
    )
}

/// Render the popup menu layer for "+ New" with Playlist and Folder options.
pub fn view_new_menu_layer<'a>(
    top_offset: f32,
    on_close: Message,
    on_select_playlist: Message,
    on_select_folder: Message,
) -> Element<'a, Message> {
    let playlist_btn = with_pointer(
        button(
            container(
                row![
                    icons::icon(icons::ICON_PLAYLIST_ADD, 13.0, theme::COLOR_ACCENT_TEAL),
                    text("Playlist").size(11).font(theme::FONT_MONO),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(28.0))
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        })
        .on_press(on_select_playlist)
        .style(theme::sort_menu_item_button(false)),
    );

    let folder_btn = with_pointer(
        button(
            container(
                row![
                    icons::icon(icons::ICON_FOLDER_ADD, 13.0, theme::COLOR_ACCENT_TEAL),
                    text("Folder").size(11).font(theme::FONT_MONO),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(28.0))
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        })
        .on_press(on_select_folder)
        .style(theme::sort_menu_item_button(false)),
    );

    let menu_col = column![playlist_btn, folder_btn].spacing(2);

    let menu_container = container(menu_col)
        .width(Length::Fixed(130.0))
        .padding(4)
        .style(theme::sort_menu_container);

    let backdrop = button(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(0)
    .on_press(on_close)
    .style(theme::transparent_backdrop_button);

    let menu_row = row![
        horizontal_space(),
        menu_container,
        horizontal_space().width(Length::Fixed(theme::SCROLLBAR_GUTTER)),
    ]
    .width(Length::Fill)
    .align_y(Alignment::Start);

    let menu_layer = container(
        column![vertical_space().height(Length::Fixed(top_offset)), menu_row,]
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill);

    stack![backdrop, menu_layer].into()
}
