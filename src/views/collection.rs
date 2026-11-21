//! Unified collection view component.

use iced::widget::{column, container, text};
use iced::{Element, Length, Padding};

use crate::message::Message;
use crate::state::{CatalogState, CollectionTab};
use crate::theme;
use crate::views::tab_nav::{self, TabNavItem};
use crate::views::{albums, artists, favorites, playlists};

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
    let available_width = (catalog.window_width - 220.0 - 48.0).max(0.0);
    let nav_items = CollectionTab::ALL
        .into_iter()
        .map(|tab| {
            let is_enabled = tab.is_enabled();
            TabNavItem {
                label: tab.label(),
                count: catalog.collection_count(tab),
                is_active: tab == catalog.collection_tab,
                is_enabled,
                on_press: is_enabled.then_some(Message::SelectCollectionTab(tab)),
            }
        })
        .collect();

    let nav_bar = tab_nav::view_tab_nav(nav_items, available_width, 24.0);

    let content_element: Element<'a, Message> = match catalog.collection_tab {
        CollectionTab::Tracks => favorites::view_tracks_table(catalog, current_track_id),
        CollectionTab::Albums => albums::view_album_grid(catalog),
        CollectionTab::Artists => artists::view_artist_grid(catalog),
        CollectionTab::Playlists => playlists::view_playlist_grid(catalog),
        _ => column![].into(),
    };

    view_section_container("Collection", nav_bar, content_element)
}
