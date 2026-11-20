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
                text("✕")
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
            text("Searching Tidal catalog...")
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
            text("Search error")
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
        SearchTab::All => view_search_all_results(catalog, current_track_id),
        SearchTab::Albums => view_search_albums_grid(catalog),
        SearchTab::Tracks => {
            view_search_tracks_table(&catalog.search.tracks, current_track_id, catalog)
        }
        SearchTab::Artists => view_search_artists_grid(catalog),
        SearchTab::Playlists => view_search_playlists_grid(catalog),
    }
}

fn visible_row_window(
    scroll_y: f32,
    viewport_h: f32,
    row_stride: f32,
    total_rows: usize,
    buf_above: usize,
    buf_below: usize,
) -> (usize, usize) {
    let effective_h = if viewport_h > 0.0 { viewport_h } else { 800.0 };
    let first_visible = (scroll_y / row_stride).floor() as usize;
    let visible_rows = ((effective_h / row_stride).ceil() as usize).max(1);
    let start_row = first_visible.saturating_sub(buf_above).min(total_rows);
    let end_row = (first_visible + visible_rows + buf_below).min(total_rows);
    (start_row, end_row)
}

fn wrap_search_scrollable<'a>(
    mut content_col: iced::widget::Column<'a, Message>,
    is_loading_more: bool,
    loading_label: &'static str,
) -> Element<'a, Message> {
    if is_loading_more {
        content_col = content_col.push(
            container(
                text(loading_label)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(Padding {
                top: 10.0,
                right: 0.0,
                bottom: 10.0,
                left: 0.0,
            }),
        );
    }

    crate::views::smooth_scroll(
        scrollable(container(content_col).width(Length::Fill).padding(Padding {
            top: 4.0,
            right: theme::SCROLLBAR_GUTTER,
            bottom: 24.0,
            left: 0.0,
        }))
        .id(iced::widget::scrollable::Id::new(SEARCH_SCROLLABLE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::SearchScrolled),
    )
}

/// Horizontal card layout for the "Top results" search tab.
/// Each card places the item's image on the left (circular for artists, square for tracks/albums/playlists)
/// and the title plus structured metadata on the right.
fn view_search_all_results<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    const IMAGE_SIZE: f32 = 64.0;
    const CARD_HEIGHT: f32 = 84.0;
    const CARD_PADDING: f32 = 10.0;
    const CARD_GAP: f32 = 12.0;

    let content_width = (catalog.window_width - 210.0 - 48.0 - theme::SCROLLBAR_GUTTER).max(360.0);
    let cols = catalog.calculate_search_top_grid_cols();
    let card_width = (content_width - (cols.saturating_sub(1) as f32 * CARD_GAP)) / cols as f32;
    let text_max_w = (card_width - IMAGE_SIZE - CARD_PADDING * 2.0 - 16.0).max(80.0);

    let total_items = catalog.search.all_items.len();
    let total_rows = total_items.div_ceil(cols);
    let row_stride = CARD_HEIGHT + CARD_GAP;
    let (start_row, end_row) = visible_row_window(
        catalog.search.scroll_y,
        catalog.search.viewport_height,
        row_stride,
        total_rows,
        1,
        2,
    );

    let mut grid_col = column![].spacing(CARD_GAP);
    let (top_spacer, bottom_spacer) =
        crate::views::virtual_spacers(start_row, end_row, total_rows, CARD_HEIGHT, CARD_GAP);
    if top_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(top_spacer)));
    }

    for row_idx in start_row..end_row {
        let row_start = row_idx * cols;
        let row_end = ((row_idx + 1) * cols).min(total_items);
        let chunk = &catalog.search.all_items[row_start..row_end];
        let mut cards_row = row![].spacing(CARD_GAP).align_y(Alignment::Center);

        for item in chunk {
            let (is_playing, on_press_msg, maybe_track, left_image) = match item {
                SearchItem::Artist(ar) => {
                    let img: Element<'a, Message> =
                        if let Some(handle) = catalog.artist_covers.get(&ar.id) {
                            container(
                                image(handle.clone())
                                    .width(Length::Fixed(IMAGE_SIZE))
                                    .height(Length::Fixed(IMAGE_SIZE))
                                    .content_fit(iced::ContentFit::Cover),
                            )
                            .width(Length::Fixed(IMAGE_SIZE))
                            .height(Length::Fixed(IMAGE_SIZE))
                            .center_x(Length::Fixed(IMAGE_SIZE))
                            .center_y(Length::Fixed(IMAGE_SIZE))
                            .into()
                        } else {
                            container(icons::icon(
                                icons::ICON_PROFILE,
                                IMAGE_SIZE * 0.40,
                                theme::COLOR_TEXT_MUTED,
                            ))
                            .width(Length::Fixed(IMAGE_SIZE))
                            .height(Length::Fixed(IMAGE_SIZE))
                            .center_x(Length::Fixed(IMAGE_SIZE))
                            .center_y(Length::Fixed(IMAGE_SIZE))
                            .style(theme::artist_avatar_placeholder(IMAGE_SIZE / 2.0))
                            .into()
                        };
                    (false, Message::SelectArtist(ar.clone()), None, img)
                }
                SearchItem::Track(t) => {
                    let playing = current_track_id == Some(t.id);
                    let handle = t
                        .album
                        .as_ref()
                        .and_then(|a| catalog.album_covers.get(&a.id));
                    let img = square_card_thumbnail(handle, icons::ICON_ALBUM, IMAGE_SIZE);
                    (playing, Message::PlayTrack(t.clone()), Some(t.clone()), img)
                }
                SearchItem::Album(a) => {
                    let handle = catalog.album_covers.get(&a.id);
                    let img = square_card_thumbnail(handle, icons::ICON_ALBUM, IMAGE_SIZE);
                    (false, Message::SelectAlbum(a.clone()), None, img)
                }
                SearchItem::Playlist(p) => {
                    let handle = catalog.playlist_covers.get(&p.uuid);
                    let img = square_card_thumbnail(handle, icons::ICON_PLAYLIST, IMAGE_SIZE);
                    (false, Message::SelectPlaylist(p.clone()), None, img)
                }
            };

            let display_title = theme::truncate_text(item.title(), text_max_w, 13.0);
            let mut info_col = column![container(
                text(display_title)
                    .size(13)
                    .font(theme::FONT_MONO)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(if is_playing {
                        theme::COLOR_ACCENT_TEAL
                    } else {
                        theme::COLOR_TEXT_PRIMARY
                    }),
            )
            .height(Length::Fixed(18.0))
            .center_y(Length::Fixed(18.0))
            .clip(true)
            .width(Length::Fill)]
            .spacing(3)
            .width(Length::Fill);

            if let Some(line1) = item.card_subtitle_line1() {
                let truncated = theme::truncate_text(&line1, text_max_w, 11.0);
                info_col = info_col.push(
                    container(
                        text(truncated)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(theme::COLOR_TEXT_SECONDARY),
                    )
                    .height(Length::Fixed(16.0))
                    .center_y(Length::Fixed(16.0))
                    .clip(true)
                    .width(Length::Fill),
                );
            }

            if let Some(line2) = item.card_subtitle_line2() {
                let truncated = theme::truncate_text(&line2, text_max_w, 11.0);
                info_col = info_col.push(
                    container(
                        text(truncated)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(theme::COLOR_TEXT_MUTED),
                    )
                    .height(Length::Fixed(16.0))
                    .center_y(Length::Fixed(16.0))
                    .clip(true)
                    .width(Length::Fill),
                );
            }

            let card_body = row![
                left_image,
                container(info_col)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_y(Length::Fill),
            ]
            .spacing(12)
            .height(Length::Fill)
            .align_y(Alignment::Center);

            let card_btn = button(card_body)
                .width(Length::FillPortion(1))
                .height(Length::Fixed(CARD_HEIGHT))
                .padding(CARD_PADDING)
                .on_press(on_press_msg)
                .style(theme::album_card_button);

            let card_element: Element<'a, Message> = if let Some(tr) = maybe_track {
                track_context_menu_area(with_pointer(card_btn), tr)
            } else {
                with_pointer(card_btn)
            };

            cards_row = cards_row.push(card_element);
        }

        for _ in chunk.len()..cols {
            cards_row = cards_row.push(horizontal_space().width(Length::FillPortion(1)));
        }

        grid_col = grid_col.push(cards_row);
    }

    if bottom_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
    }

    wrap_search_scrollable(grid_col, false, "")
}

fn square_card_thumbnail<'a>(
    handle: Option<&'a iced::widget::image::Handle>,
    placeholder_icon: &'static str,
    size: f32,
) -> Element<'a, Message> {
    if let Some(h) = handle {
        container(
            image(h.clone())
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .content_fit(iced::ContentFit::Cover),
        )
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(theme::cover_placeholder)
        .into()
    } else {
        container(icons::icon(
            placeholder_icon,
            size * 0.38,
            theme::COLOR_TEXT_MUTED,
        ))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .center_x(Length::Fixed(size))
        .center_y(Length::Fixed(size))
        .style(theme::cover_placeholder)
        .into()
    }
}

/// Virtualized 5-column brutalist track table for Search > Tracks (Title, Artist, Album, Duration, Favorite).
fn view_search_tracks_table<'a>(
    tracks: &'a [api::Track],
    current_track_id: Option<u64>,
    catalog: &'a CatalogState,
) -> Element<'a, Message> {
    const ROW_HEIGHT: f32 = crate::views::favorites::TRACK_ROW_STRIDE;
    const ROW_SPACING: f32 = crate::views::favorites::TRACK_ROW_SPACING;
    const ROW_PITCH: f32 = crate::views::favorites::TRACK_ROW_PITCH;

    let header = container(
        row![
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
            container(horizontal_space()).width(Length::Fixed(60.0)),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 8.0,
        right: 12.0 + theme::SCROLLBAR_GUTTER,
        bottom: 8.0,
        left: 12.0,
    })
    .width(Length::Fill)
    .style(theme::table_header_container);

    let fixed_w = 220.0 + 48.0 + 24.0 + theme::SCROLLBAR_GUTTER + 76.0 + 60.0 + 48.0;
    let available_w = (catalog.window_width - fixed_w).max(300.0);
    let title_w = available_w * 0.40;
    let artist_w = available_w * 0.30;
    let album_w = available_w * 0.30;

    let total_tracks = tracks.len();
    let (start_idx, end_idx) = visible_row_window(
        catalog.search.scroll_y,
        catalog.search.viewport_height,
        ROW_PITCH,
        total_tracks,
        3,
        5,
    );

    let (top_spacer, bottom_spacer) =
        crate::views::virtual_spacers(start_idx, end_idx, total_tracks, ROW_HEIGHT, ROW_SPACING);
    let mut tracks_col = column![].spacing(ROW_SPACING);
    if top_spacer > 0.0 {
        tracks_col = tracks_col.push(vertical_space().height(Length::Fixed(top_spacer)));
    }

    for track in &tracks[start_idx..end_idx] {
        let is_current = current_track_id == Some(track.id);
        let track_obj = track.clone();

        let display_title = theme::truncate_text(&track.title, title_w, 12.0);
        let display_album = theme::truncate_text(track.album_title(), album_w, 11.0);

        let title_cell = container(
            text(display_title)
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

        let artist_link_cell = crate::views::hover_preview::artists_hover_cell(
            catalog,
            track.all_artists(),
            track.artist_name(),
            artist_w,
            theme::COLOR_TEXT_SECONDARY,
            true,
        );
        let artist_cell = container(artist_link_cell)
            .height(Length::Fill)
            .center_y(Length::Fill)
            .clip(true)
            .width(Length::FillPortion(3));

        let album_obj = track.album.clone().map(|mut album| {
            if album.artist.is_none() {
                album.artist = track.artist.clone();
            }
            if album.artists.is_empty() {
                album.artists = track.artists.clone();
            }
            album
        });
        let album_link_cell = crate::views::hover_preview::album_hover_cell(
            catalog,
            album_obj,
            display_album,
            theme::COLOR_TEXT_MUTED,
            true,
        );
        let album_cell = container(album_link_cell)
            .height(Length::Fill)
            .center_y(Length::Fill)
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

        let is_liked = catalog.is_track_favorite(track.id);
        let heart_icon_str = if is_liked {
            icons::ICON_HEART_FILLED
        } else {
            icons::ICON_HEART
        };
        let heart_icon_color = if is_liked {
            theme::COLOR_ACCENT_TEAL
        } else {
            theme::COLOR_TEXT_MUTED
        };
        let heart_btn: Element<'a, Message> = with_pointer(
            button(
                container(icons::icon(heart_icon_str, 15.0, heart_icon_color))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fixed(24.0))
            .height(Length::Fixed(24.0))
            .padding(0)
            .on_press(Message::ToggleFavoriteTrack(track.id))
            .style(theme::heart_button(is_liked)),
        );

        let track_content = row![
            title_cell,
            artist_cell,
            album_cell,
            dur_cell,
            container(heart_btn)
                .center_y(Length::Fixed(20.0))
                .center_x(Length::Fixed(60.0))
                .width(Length::Fixed(60.0)),
        ]
        .spacing(12)
        .height(Length::Fill)
        .align_y(Alignment::Center);

        let is_menu_open = catalog.is_track_context_menu_open(track.id);

        let row_btn = button(
            container(track_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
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

    if bottom_spacer > 0.0 {
        tracks_col = tracks_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
    }

    if catalog.search.tracks_paging.is_loading_more {
        tracks_col = tracks_col.push(
            container(
                text("Loading more tracks...")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(Padding {
                top: 10.0,
                right: 0.0,
                bottom: 10.0,
                left: 0.0,
            }),
        );
    }

    let scroll_tracks = crate::views::smooth_scroll(
        scrollable(tracks_col)
            .id(iced::widget::scrollable::Id::new(SEARCH_SCROLLABLE_ID))
            .width(Length::Fill)
            .height(Length::Fill)
            .direction(theme::slick_scrollable_direction())
            .style(theme::slick_scrollable)
            .on_scroll(Message::SearchScrolled),
    );

    column![header, scroll_tracks]
        .spacing(2)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Virtualized album card grid for Search > Albums (matches Collection > Albums layout).
fn view_search_albums_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let albums = &catalog.search.albums;
    let total = albums.len();
    let total_rows = total.div_ceil(cols);
    let card_height = cover_size + cards::COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;
    let row_stride = card_height + 16.0;
    let (start_row, end_row) = visible_row_window(
        catalog.search.scroll_y,
        catalog.search.viewport_height,
        row_stride,
        total_rows,
        1,
        2,
    );

    let (top_spacer, bottom_spacer) =
        crate::views::virtual_spacers(start_row, end_row, total_rows, card_height, 16.0);
    let mut grid_col = column![].spacing(16);
    if top_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(top_spacer)));
    }

    for row_idx in start_row..end_row {
        let start = row_idx * cols;
        let end = ((row_idx + 1) * cols).min(total);
        let mut album_row = row![].spacing(16).align_y(Alignment::Start);
        for album in &albums[start..end] {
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

    if bottom_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
    }

    wrap_search_scrollable(
        grid_col,
        catalog.search.albums_paging.is_loading_more,
        "Loading more albums...",
    )
}

/// Virtualized circular avatar grid for Search > Artists (matches Collection > Artists layout).
fn view_search_artists_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, avatar_size) = catalog.calculate_artist_grid_layout();
    let artists = &catalog.search.artists;
    let total = artists.len();
    let total_rows = total.div_ceil(cols);
    let card_height = avatar_size + 56.0;
    let row_stride = card_height + 16.0;
    let (start_row, end_row) = visible_row_window(
        catalog.search.scroll_y,
        catalog.search.viewport_height,
        row_stride,
        total_rows,
        1,
        2,
    );

    let (top_spacer, bottom_spacer) =
        crate::views::virtual_spacers(start_row, end_row, total_rows, card_height, 16.0);
    let mut grid_col = column![].spacing(16);
    if top_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(top_spacer)));
    }

    for row_idx in start_row..end_row {
        let start = row_idx * cols;
        let end = ((row_idx + 1) * cols).min(total);
        let mut artist_row = row![].spacing(16).align_y(Alignment::Start);
        for artist in &artists[start..end] {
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
                .height(Length::Fixed(card_height))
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

    if bottom_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
    }

    wrap_search_scrollable(
        grid_col,
        catalog.search.artists_paging.is_loading_more,
        "Loading more artists...",
    )
}

/// Virtualized playlist card grid for Search > Playlists (matches Collection > Playlists layout).
fn view_search_playlists_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let playlists = &catalog.search.playlists;
    let total = playlists.len();
    let total_rows = total.div_ceil(cols);
    let card_height = cover_size + cards::COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;
    let row_stride = card_height + 16.0;
    let (start_row, end_row) = visible_row_window(
        catalog.search.scroll_y,
        catalog.search.viewport_height,
        row_stride,
        total_rows,
        1,
        2,
    );

    let (top_spacer, bottom_spacer) =
        crate::views::virtual_spacers(start_row, end_row, total_rows, card_height, 16.0);
    let mut grid_col = column![].spacing(16);
    if top_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(top_spacer)));
    }

    for row_idx in start_row..end_row {
        let start = row_idx * cols;
        let end = ((row_idx + 1) * cols).min(total);
        let mut playlist_row = row![].spacing(16).align_y(Alignment::Start);
        for playlist in &playlists[start..end] {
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

    if bottom_spacer > 0.0 {
        grid_col = grid_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
    }

    wrap_search_scrollable(
        grid_col,
        catalog.search.playlists_paging.is_loading_more,
        "Loading more playlists...",
    )
}
