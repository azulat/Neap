//! Search catalog view component.
//!
//! Provides a unified brutalist search interface: top technical search bar,
//! category filter navigation (All, Albums, Tracks, Artists, Playlists),
//! standardized uniform rows for "All" results, and native collection grid/table layouts
//! for specific categories.

use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, text, text_input,
    vertical_space,
};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{CatalogState, DisplayAlbum, SearchItem, SearchTab};
use crate::theme;
use crate::views::cards;
use crate::views::context_menu::track_context_menu_area;

pub const SEARCH_SCROLLABLE_ID: &str = "search_scrollable";

/// Main Search View component.
pub fn view_search<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let search_bar = view_search_bar(&catalog.search.query);
    let nav_bar = view_search_nav(catalog);
    let content = view_search_content(catalog, current_track_id);

    let main_col = column![search_bar, nav_bar, content]
        .spacing(14)
        .width(Length::Fill)
        .height(Length::Fill);

    container(main_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(Padding {
            top: 10.0,
            right: 24.0,
            bottom: 16.0,
            left: 24.0,
        })
        .into()
}

/// Render the technical search bar at the top of the view.
fn view_search_bar<'a>(query: &'a str) -> Element<'a, Message> {
    let search_icon = container(icons::icon(
        icons::ICON_SEARCH,
        14.0,
        theme::COLOR_TEXT_MUTED,
    ))
    .width(Length::Fixed(24.0))
    .center_y(Length::Fill);

    let input = text_input("Search tracks, albums, artists, playlists...", query)
        .on_input(Message::SearchInputChanged)
        .on_submit(Message::SearchSubmit)
        .padding(Padding {
            top: 8.0,
            right: 8.0,
            bottom: 8.0,
            left: 8.0,
        })
        .size(13)
        .font(theme::FONT_MONO)
        .style(theme::technical_text_input)
        .width(Length::Fill);

    let mut bar_row = row![search_icon, input]
        .spacing(6)
        .align_y(Alignment::Center);

    if !query.is_empty() {
        let clear_btn = with_pointer(
            button(
                text("[X]")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(Padding {
                top: 4.0,
                right: 8.0,
                bottom: 4.0,
                left: 8.0,
            })
            .style(theme::clear_search_button)
            .on_press(Message::SearchClear),
        );
        bar_row = bar_row.push(clear_btn);
    }

    container(bar_row)
        .width(Length::Fill)
        .max_width(800.0)
        .height(Length::Fixed(40.0))
        .into()
}

/// Render category filter navigation bar below the search input.
fn view_search_nav<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let mut tabs_row = row![].spacing(24).align_y(Alignment::End);
    for tab in SearchTab::ALL {
        let count = catalog.count_for_search_tab(tab);
        tabs_row = tabs_row.push(search_tab_item(tab, catalog.search.active_tab, count));
    }

    let baseline = container(horizontal_space())
        .height(Length::Fixed(1.0))
        .width(Length::Fill)
        .style(theme::horizontal_divider);

    column![tabs_row, baseline].spacing(0).into()
}

/// Render a single search category tab item.
fn search_tab_item<'a>(
    tab: SearchTab,
    current_tab: SearchTab,
    count: Option<u64>,
) -> Element<'a, Message> {
    let is_active = tab == current_tab;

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
        .style(theme::collection_tab_button(is_active, true));

    with_pointer(tab_btn.on_press(Message::SearchSelectTab(tab)))
}

/// Render results body depending on loading, empty, error, or results states.
fn view_search_content<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    if catalog.search.is_loading {
        return container(
            text("SEARCHING TIDAL CATALOG...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_ACCENT_TEAL),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(24)
        .into();
    }

    if let Some(ref err) = catalog.search.error {
        let err_box = column![
            text("SEARCH ERROR")
                .size(13)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_ACCENT_TEAL),
            text(err)
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        ]
        .spacing(6);

        return container(err_box)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(24)
            .into();
    }

    let q = catalog.search.query.trim();
    if q.is_empty() {
        return container(
            text("Type above to search Tidal's global catalog...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(24)
        .into();
    }

    let has_results = match catalog.search.active_tab {
        SearchTab::All => !catalog.search.all_items.is_empty(),
        SearchTab::Albums => !catalog.search.albums.is_empty(),
        SearchTab::Tracks => !catalog.search.tracks.is_empty(),
        SearchTab::Artists => !catalog.search.artists.is_empty(),
        SearchTab::Playlists => !catalog.search.playlists.is_empty(),
    };

    if !has_results {
        return container(
            text(format!(
                "No results found for \"{}\" in {}.",
                q,
                catalog.search.active_tab.label()
            ))
            .size(12)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(24)
        .into();
    }

    match catalog.search.active_tab {
        SearchTab::All => view_search_all_results(&catalog.search.all_items, current_track_id),
        SearchTab::Albums => view_search_albums_grid(catalog),
        SearchTab::Tracks => {
            view_search_tracks_table(&catalog.search.tracks, current_track_id, catalog)
        }
        SearchTab::Artists => view_search_artists_grid(catalog),
        SearchTab::Playlists => view_search_playlists_grid(catalog),
    }
}

/// Standardized uniform row layout for the "All" search tab.
fn view_search_all_results<'a>(
    items: &'a [SearchItem],
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let header = container(
        row![
            text("TYPE")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::Fixed(76.0)),
            text("TITLE")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::FillPortion(4)),
            text("CREATOR / ARTIST")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::FillPortion(3)),
            text("CONTEXT / ALBUM")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::FillPortion(3)),
            text("META")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .align_x(Alignment::End)
                .width(Length::Fixed(76.0)),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 8.0,
        left: 12.0,
    });

    let mut items_col = column![header].spacing(2);

    for item in items {
        let (badge_color, is_playing, on_press_msg, maybe_track) = match item {
            SearchItem::Track(t) => {
                let playing = current_track_id == Some(t.id);
                (
                    theme::COLOR_ACCENT_TEAL,
                    playing,
                    Message::PlayTrack(t.clone()),
                    Some(t.clone()),
                )
            }
            SearchItem::Album(a) => (
                theme::COLOR_TEXT_PRIMARY,
                false,
                Message::SelectAlbum(a.clone()),
                None,
            ),
            SearchItem::Artist(ar) => (
                iced::Color::from_rgb(0.35, 0.70, 1.0),
                false,
                Message::SelectArtist(ar.clone()),
                None,
            ),
            SearchItem::Playlist(p) => (
                iced::Color::from_rgb(1.0, 0.75, 0.2),
                false,
                Message::SelectPlaylist(p.clone()),
                None,
            ),
        };

        let badge = container(
            text(format!("[{}]", item.item_type_label()))
                .size(10)
                .font(theme::FONT_MONO)
                .color(badge_color),
        )
        .width(Length::Fixed(76.0))
        .center_y(Length::Fixed(20.0));

        let title_cell = container(
            text(item.title())
                .size(12)
                .font(theme::FONT_MONO)
                .color(if is_playing {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_PRIMARY
                })
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fixed(20.0))
        .clip(true)
        .width(Length::FillPortion(4));

        let creator_cell = container(
            text(item.creator())
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fixed(20.0))
        .clip(true)
        .width(Length::FillPortion(3));

        let context_cell = container(
            text(item.context_info())
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fixed(20.0))
        .clip(true)
        .width(Length::FillPortion(3));

        let meta_cell = container(
            text(item.meta_info())
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .align_x(Alignment::End)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fixed(20.0))
        .clip(true)
        .width(Length::Fixed(76.0));

        let row_content = row![badge, title_cell, creator_cell, context_cell, meta_cell]
            .spacing(12)
            .align_y(Alignment::Center);

        let row_btn = button(
            container(row_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(38.0))
        .padding(Padding {
            top: 0.0,
            right: 12.0,
            bottom: 0.0,
            left: 12.0,
        })
        .on_press(on_press_msg)
        .style(theme::track_row_button(is_playing, false));

        let row_element: Element<'a, Message> = if let Some(tr) = maybe_track {
            track_context_menu_area(with_pointer(row_btn), tr)
        } else {
            with_pointer(row_btn)
        };

        items_col = items_col.push(row_element);
    }

    scrollable(container(items_col).width(Length::Fill).padding(Padding {
        top: 4.0,
        right: 0.0,
        bottom: 24.0,
        left: 0.0,
    }))
    .id(iced::widget::scrollable::Id::new(SEARCH_SCROLLABLE_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::slick_scrollable)
    .into()
}

/// 6-Column brutalist track table for Search > Tracks (matches Collection > Tracks format).
fn view_search_tracks_table<'a>(
    tracks: &'a [api::Track],
    current_track_id: Option<u64>,
    catalog: &'a CatalogState,
) -> Element<'a, Message> {
    let header = container(
        row![
            text("#")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::Fixed(36.0)),
            text("Title")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::FillPortion(4)),
            text("Artist")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::FillPortion(3)),
            text("Album")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::FillPortion(3)),
            text("Duration")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .align_x(Alignment::End)
                .width(Length::Fixed(76.0)),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 8.0,
        left: 12.0,
    });

    let mut tracks_col = column![header].spacing(2);

    for (idx, track) in tracks.iter().enumerate() {
        let is_current = current_track_id == Some(track.id);
        let track_obj = track.clone();

        let track_num = text(format!("{:02}", idx + 1))
            .size(11)
            .font(theme::FONT_MONO)
            .color(if is_current {
                theme::COLOR_ACCENT_TEAL
            } else {
                theme::COLOR_TEXT_MUTED
            })
            .width(Length::Fixed(36.0));

        let title_cell = container(
            text(track.title.as_str())
                .size(12)
                .font(theme::FONT_MONO)
                .color(if is_current {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_PRIMARY
                })
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fixed(20.0))
        .clip(true)
        .width(Length::FillPortion(4));

        let artist_cell = container(
            text(track.artist_name())
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fixed(20.0))
        .clip(true)
        .width(Length::FillPortion(3));

        let album_cell = container(
            text(track.album_title())
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .center_y(Length::Fixed(20.0))
        .clip(true)
        .width(Length::FillPortion(3));

        let dur_cell = text(track.formatted_duration())
            .size(11)
            .font(theme::FONT_MONO)
            .color(if is_current {
                theme::COLOR_ACCENT_TEAL
            } else {
                theme::COLOR_TEXT_MUTED
            })
            .align_x(Alignment::End)
            .width(Length::Fixed(76.0));

        let track_content = row![track_num, title_cell, artist_cell, album_cell, dur_cell]
            .spacing(12)
            .align_y(Alignment::Center);

        let is_menu_open = catalog
            .track_context_menu
            .as_ref()
            .map(|m| m.track.id == track.id)
            .unwrap_or(false);

        let row_btn = button(
            container(track_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(38.0))
        .padding(Padding {
            top: 0.0,
            right: 12.0,
            bottom: 0.0,
            left: 12.0,
        })
        .on_press(Message::PlayTrack(track_obj.clone()))
        .style(theme::track_row_button(is_current, is_menu_open));

        let row_element = track_context_menu_area(with_pointer(row_btn), track_obj);
        tracks_col = tracks_col.push(row_element);
    }

    scrollable(container(tracks_col).width(Length::Fill).padding(Padding {
        top: 4.0,
        right: 0.0,
        bottom: 24.0,
        left: 0.0,
    }))
    .id(iced::widget::scrollable::Id::new(SEARCH_SCROLLABLE_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::slick_scrollable)
    .into()
}

/// Album card grid for Search > Albums (matches Collection > Albums layout).
fn view_search_albums_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let albums = &catalog.search.albums;

    let mut grid_col = column![].spacing(16);

    for chunk in albums.chunks(cols) {
        let mut album_row = row![].spacing(16).align_y(Alignment::Start);
        for album in chunk {
            let cover_handle = catalog.album_covers.get(&album.id);
            let is_liked = catalog.is_album_favorite(album.id);
            let card = cards::view_collection_album_card(
                DisplayAlbum::Full(album),
                cover_handle,
                is_liked,
                card_width,
                cover_size,
                false,
            );
            album_row = album_row.push(card);
        }
        grid_col = grid_col.push(album_row);
    }

    scrollable(container(grid_col).width(Length::Fill).padding(Padding {
        top: 4.0,
        right: 0.0,
        bottom: 24.0,
        left: 0.0,
    }))
    .id(iced::widget::scrollable::Id::new(SEARCH_SCROLLABLE_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::slick_scrollable)
    .into()
}

/// Circular avatar grid for Search > Artists (matches Collection > Artists layout).
fn view_search_artists_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, avatar_size) = catalog.calculate_artist_grid_layout();
    let artists = &catalog.search.artists;

    let mut grid_col = column![].spacing(16);

    for chunk in artists.chunks(cols) {
        let mut artist_row = row![].spacing(16).align_y(Alignment::Start);
        for artist in chunk {
            let avatar_element: Element<'a, Message> =
                if let Some(handle) = catalog.artist_covers.get(&artist.id) {
                    container(
                        image(handle.clone())
                            .width(Length::Fixed(avatar_size))
                            .height(Length::Fixed(avatar_size))
                            .content_fit(iced::ContentFit::Cover),
                    )
                    .width(Length::Fixed(avatar_size))
                    .height(Length::Fixed(avatar_size))
                    .center_x(Length::Fixed(avatar_size))
                    .center_y(Length::Fixed(avatar_size))
                    .into()
                } else {
                    container(icons::icon(
                        icons::ICON_PROFILE,
                        avatar_size * 0.40,
                        theme::COLOR_TEXT_MUTED,
                    ))
                    .width(Length::Fixed(avatar_size))
                    .height(Length::Fixed(avatar_size))
                    .center_x(Length::Fixed(avatar_size))
                    .center_y(Length::Fixed(avatar_size))
                    .style(theme::artist_avatar_placeholder(avatar_size / 2.0))
                    .into()
                };

            let text_max_w = card_width - 20.0;
            let display_name = theme::truncate_text(&artist.name, text_max_w, 13.0);

            let card_content = column![
                container(avatar_element)
                    .width(Length::Fill)
                    .center_x(Length::Fill),
                vertical_space().height(10),
                container(
                    text(display_name)
                        .size(13)
                        .font(theme::FONT_MONO)
                        .color(theme::COLOR_TEXT_PRIMARY)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .width(Length::Fill)
                .center_x(Length::Fill),
            ]
            .width(Length::Fixed(card_width))
            .align_x(Alignment::Center);

            let artist_obj = artist.clone();
            let card_btn = button(card_content)
                .width(Length::Fixed(card_width))
                .padding(Padding {
                    top: 12.0,
                    right: 8.0,
                    bottom: 12.0,
                    left: 8.0,
                })
                .style(theme::artist_card_button)
                .on_press(Message::SelectArtist(artist_obj));

            artist_row = artist_row.push(with_pointer(card_btn));
        }
        grid_col = grid_col.push(artist_row);
    }

    scrollable(container(grid_col).width(Length::Fill).padding(Padding {
        top: 4.0,
        right: 0.0,
        bottom: 24.0,
        left: 0.0,
    }))
    .id(iced::widget::scrollable::Id::new(SEARCH_SCROLLABLE_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::slick_scrollable)
    .into()
}

/// Playlist card grid for Search > Playlists (matches Collection > Playlists layout).
fn view_search_playlists_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let playlists = &catalog.search.playlists;

    let mut grid_col = column![].spacing(16);

    for chunk in playlists.chunks(cols) {
        let mut playlist_row = row![].spacing(16).align_y(Alignment::Start);
        for playlist in chunk {
            let cover_handle = catalog.playlist_covers.get(&playlist.uuid);
            let is_hovered = catalog.hovered_playlist_id.as_deref() == Some(&playlist.uuid);
            let card = cards::view_playlist_card(
                playlist,
                cover_handle,
                is_hovered,
                card_width,
                cover_size,
            );
            playlist_row = playlist_row.push(card);
        }
        grid_col = grid_col.push(playlist_row);
    }

    scrollable(container(grid_col).width(Length::Fill).padding(Padding {
        top: 4.0,
        right: 0.0,
        bottom: 24.0,
        left: 0.0,
    }))
    .id(iced::widget::scrollable::Id::new(SEARCH_SCROLLABLE_ID))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::slick_scrollable)
    .into()
}
