//! Unified collection view component.

use iced::widget::{button, column, container, horizontal_space, row, text, vertical_space};
use iced::{Alignment, Element, Length, Padding};

use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{CatalogState, CollectionTab};
use crate::theme;
use crate::views::{albums, artists, favorites, playlists};

pub fn collection_tab_item<'a>(
    tab: CollectionTab,
    current_tab: CollectionTab,
    count: Option<u64>,
    on_select: impl Fn(CollectionTab) -> Message + Copy + 'static,
) -> Element<'a, Message> {
    let is_active = tab == current_tab;
    let is_enabled = tab.is_enabled();

    let label_text = text(tab.label()).size(12).font(theme::FONT_MONO);

    let mut tab_label_row = row![label_text].spacing(6).align_y(Alignment::Center);

    if let Some(c) = count {
        let count_text = text(format!("[{c}]"))
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED);
        tab_label_row = tab_label_row.push(count_text);
    }

    let underline = container(horizontal_space())
        .height(Length::Fixed(2.0))
        .width(Length::Fill)
        .style(theme::collection_tab_underline(is_active));

    let tab_col = column![
        tab_label_row,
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
        .style(theme::collection_tab_button(is_active, is_enabled));

    if is_enabled {
        with_pointer(tab_btn.on_press(on_select(tab)))
    } else {
        tab_btn.into()
    }
}

pub fn view_section_nav<'a>(
    active_tab: CollectionTab,
    count_fn: impl Fn(CollectionTab) -> Option<u64>,
    on_select: impl Fn(CollectionTab) -> Message + Copy + 'static,
) -> Element<'a, Message> {
    let mut tabs_row = row![].spacing(24).align_y(Alignment::End);
    for tab in CollectionTab::ALL {
        let count = count_fn(tab);
        tabs_row = tabs_row.push(collection_tab_item(tab, active_tab, count, on_select));
    }

    let baseline = container(horizontal_space())
        .height(Length::Fixed(1.0))
        .width(Length::Fill)
        .style(theme::horizontal_divider);

    column![tabs_row, baseline].spacing(0).into()
}

pub fn view_section_container<'a>(
    title: &'static str,
    nav_bar: Element<'a, Message>,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    let title_header = text(title)
        .size(22)
        .font(theme::FONT_MONO)
        .color(theme::COLOR_TEXT_PRIMARY);

    let main_col = column![title_header, nav_bar, content]
        .spacing(14)
        .width(Length::Fill)
        .height(Length::Fill);

    container(main_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top: 10.0,
            right: 24.0,
            bottom: 20.0,
            left: 24.0,
        })
        .into()
}

pub fn view_collection<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let nav_bar = view_section_nav(
        catalog.collection_tab,
        |tab| catalog.collection_count(tab),
        Message::SelectCollectionTab,
    );

    let content_element: Element<'a, Message> = match catalog.collection_tab {
        CollectionTab::Tracks => favorites::view_tracks_table(catalog, current_track_id),
        CollectionTab::Albums => albums::view_album_grid(catalog),
        CollectionTab::Artists => artists::view_artist_grid(catalog),
        CollectionTab::Playlists => playlists::view_playlist_grid(catalog),
        _ => column![].into(),
    };

    view_section_container("Collection", nav_bar, content_element)
}
