//! Technical brutalist dropdown components for sorting and actions.

use iced::widget::{button, column, container, horizontal_space, row, text};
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

/// Render the pure menu content container for sorting.
pub fn view_sort_menu_content<'a, T: Copy + PartialEq + 'static>(
    current_col: T,
    current_dir: SortDirection,
    options: &'static [SortOption<T>],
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

    container(menu_col)
        .width(Length::Fixed(144.0))
        .padding(4)
        .style(theme::sort_menu_container)
        .into()
}

/// Render the popup menu layer for sorting wrapped with OverlayHost.
pub fn view_sort_menu_layer<'a, T: Copy + PartialEq + 'static>(
    base: impl Into<Element<'a, Message>>,
    current_sort: (T, SortDirection),
    options: &'static [SortOption<T>],
    left_offset: f32,
    top_offset: f32,
    on_close: Message,
    on_select: impl Fn(T) -> Message + 'static,
) -> Element<'a, Message> {
    let (col, dir) = current_sort;
    let menu = view_sort_menu_content(col, dir, options, on_select);
    crate::views::overlay::overlay_dropdown(
        base,
        menu,
        crate::views::overlay::OverlayPlacement::TopLeft {
            left: left_offset,
            top: top_offset,
        },
        on_close,
    )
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

/// Render the pure menu content container for "+ New" (Playlist and Folder options).
pub fn view_new_menu_content<'a>(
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

    container(menu_col)
        .width(Length::Fixed(130.0))
        .padding(4)
        .style(theme::sort_menu_container)
        .into()
}

/// Render the popup menu layer for "+ New" wrapped with OverlayHost.
pub fn view_new_menu_layer<'a>(
    base: impl Into<Element<'a, Message>>,
    top_offset: f32,
    on_close: Message,
    on_select_playlist: Message,
    on_select_folder: Message,
) -> Element<'a, Message> {
    let menu = view_new_menu_content(on_select_playlist, on_select_folder);
    crate::views::overlay::overlay_dropdown(
        base,
        menu,
        crate::views::overlay::OverlayPlacement::TopRight {
            top: top_offset,
            right: theme::SCROLLBAR_GUTTER,
        },
        on_close,
    )
}
