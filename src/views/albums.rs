//! Favorite albums collection view component.

use api::{format_duration_secs, Album};
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, stack, svg, text,
    text_input, vertical_space,
};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{AlbumSortColumn, CatalogState, SortDirection, TrackSortColumn};
use crate::theme;
use crate::views::cards;

fn sort_album_header_cell<'a>(
    label: &'static str,
    col: TrackSortColumn,
    current_sort: Option<(TrackSortColumn, SortDirection)>,
    width: Length,
    align_end: bool,
) -> Element<'a, Message> {
    let is_active = match current_sort {
        Some((c, _)) => c == col,
        None => false,
    };

    let sort_dir = match current_sort {
        Some((c, dir)) if c == col => Some(dir),
        _ => None,
    };

    let label_text = text(label)
        .size(11)
        .font(theme::FONT_MONO)
        .color(if is_active {
            theme::COLOR_ACCENT_TEAL
        } else {
            theme::COLOR_TEXT_MUTED
        });

    let mut row_content = row![].spacing(4).align_y(Alignment::Center);

    if align_end {
        row_content = row_content.push(horizontal_space());
    }

    row_content = row_content.push(label_text);

    if let Some(dir) = sort_dir {
        let icon_svg = match dir {
            SortDirection::Ascending => icons::ICON_SORT_ASC,
            SortDirection::Descending => icons::ICON_SORT_DESC,
        };
        row_content = row_content.push(
            svg(icons::cached_handle(icon_svg))
                .width(Length::Fixed(10.0))
                .height(Length::Fixed(10.0))
                .style(|_, _| svg::Style {
                    color: Some(theme::COLOR_ACCENT_TEAL),
                }),
        );
    }

    with_pointer(
        button(row_content)
            .width(width)
            .padding(0)
            .on_press(Message::SortAlbumTracks(col))
            .style(theme::table_header_button(is_active)),
    )
}

pub fn view_albums<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    if let Some(ref album) = catalog.selected_album {
        view_album_detail(catalog, album, current_track_id)
    } else {
        view_album_grid(catalog)
    }
}

pub const ALBUMS_SCROLLABLE_ID: &str = "albums_scrollable";

fn view_album_toolbar<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let mut search_row = row![].spacing(6).align_y(Alignment::Center);

    let search_input = text_input("Search albums...", &catalog.album_search_query)
        .on_input(Message::AlbumSearchInputChanged)
        .padding(Padding {
            top: 5.0,
            right: 8.0,
            bottom: 5.0,
            left: 8.0,
        })
        .size(11)
        .font(theme::FONT_MONO)
        .width(Length::Fixed(280.0))
        .style(theme::technical_text_input);

    search_row = search_row.push(search_input);

    if !catalog.album_search_query.is_empty() {
        let clear_btn = with_pointer(
            button(text("✕").size(10).font(theme::FONT_MONO))
                .padding(Padding {
                    top: 4.0,
                    right: 6.0,
                    bottom: 4.0,
                    left: 6.0,
                })
                .on_press(Message::ClearAlbumSearch)
                .style(theme::clear_search_button),
        );
        search_row = search_row.push(clear_btn);
    }

    let (col, dir) = catalog.albums_sort;
    let sort_svg = match dir {
        SortDirection::Ascending => icons::ICON_SORT_ASC,
        SortDirection::Descending => icons::ICON_SORT_DESC,
    };

    let trigger_content = row![
        text(col.label())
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
        .on_press(Message::ToggleAlbumSortMenu)
        .style(theme::sort_trigger_button(catalog.is_album_sort_menu_open)),
    );

    let sort_section = row![
        text("Sort by:")
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        trigger_btn,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    row![search_row, horizontal_space(), sort_section]
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

pub fn view_album_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let card_height = cover_size + cards::COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;
    let row_stride = card_height + 16.0;

    let filtered_albums = catalog.display_favorite_albums();
    let is_search_active = !catalog.album_search_query.trim().is_empty();

    let mut content_col = column![].spacing(16);

    if catalog.is_loading_albums && catalog.favorite_albums.is_empty() {
        content_col = content_col.push(
            text("Loading albums...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else if filtered_albums.is_empty() {
        let empty_msg = if is_search_active {
            format!(
                "No albums matching \"{}\" found.",
                catalog.album_search_query.trim()
            )
        } else {
            "No albums found in your collection.".to_string()
        };
        content_col = content_col.push(
            text(empty_msg)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else {
        let total_albums = filtered_albums.len();
        let total_rows = total_albums.div_ceil(cols);
        let viewport_h = if catalog.albums_viewport_height > 0.0 {
            catalog.albums_viewport_height
        } else {
            800.0
        };

        let first_visible_row = (catalog.albums_scroll_y / row_stride).floor() as usize;
        let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);

        // Virtualized slice with 1 buffer row above and 2 buffer rows below
        let start_row = first_visible_row.saturating_sub(1).min(total_rows);
        let end_row = (first_visible_row + visible_rows + 2).min(total_rows);

        let top_spacer = start_row as f32 * row_stride;
        if top_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(top_spacer)));
        }

        let is_dimmed = catalog.is_loading_albums;

        for row_idx in start_row..end_row {
            let chunk_start = row_idx * cols;
            let chunk_end = ((row_idx + 1) * cols).min(total_albums);
            let chunk = &filtered_albums[chunk_start..chunk_end];

            let mut album_row = row![].spacing(16).align_y(Alignment::Start);

            for album in chunk {
                let cover_handle = catalog.album_covers.get(&album.id());
                let is_liked = catalog.is_album_favorite(album.id());
                let card_btn = cards::view_collection_album_card(
                    *album,
                    cover_handle,
                    is_liked,
                    card_width,
                    cover_size,
                    is_dimmed,
                );
                album_row = album_row.push(card_btn);
            }

            content_col = content_col.push(album_row);
        }

        let bottom_spacer = (total_rows.saturating_sub(end_row)) as f32 * row_stride;
        if bottom_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
        }

        if catalog.is_loading_more_albums && catalog.has_more_albums() {
            content_col = content_col.push(
                container(
                    text("Loading more albums...")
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
    }

    let toolbar = view_album_toolbar(catalog);

    let scroll_view = scrollable(content_col)
        .id(iced::widget::scrollable::Id::new(ALBUMS_SCROLLABLE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::AlbumsScrolled);

    let grid_with_error = if let Some(ref err) = catalog.error_message {
        column![
            scroll_view,
            text(err)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_DANGER),
        ]
        .spacing(8)
        .width(Length::Fill)
        .height(Length::Fill)
    } else {
        column![scroll_view]
            .width(Length::Fill)
            .height(Length::Fill)
    };

    let main_view = column![toolbar, grid_with_error]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill);

    if catalog.is_album_sort_menu_open {
        let mut menu_col = column![].spacing(2);
        for sort_col in AlbumSortColumn::ALL {
            let is_active = catalog.albums_sort.0 == sort_col;
            let dir = catalog.albums_sort.1;
            let sort_svg = match dir {
                SortDirection::Ascending => icons::ICON_SORT_ASC,
                SortDirection::Descending => icons::ICON_SORT_DESC,
            };

            let mut row_content = row![
                text(sort_col.label()).size(11).font(theme::FONT_MONO),
                horizontal_space(),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill);

            if is_active {
                row_content =
                    row_content.push(icons::icon(sort_svg, 10.0, theme::COLOR_ACCENT_TEAL));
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
                .on_press(Message::SelectAlbumSort(sort_col))
                .style(theme::sort_menu_item_button(is_active)),
            );

            menu_col = menu_col.push(item_btn);
        }

        let menu_container = container(menu_col)
            .width(Length::Fixed(144.0))
            .padding(4)
            .style(theme::sort_menu_container);

        // Full-view backdrop button that catches any clicks on toolbar, grid, etc.
        let full_backdrop = button(
            container(horizontal_space())
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(0)
        .on_press(Message::CloseAlbumSortMenu)
        .style(theme::transparent_backdrop_button);

        // Backdrop on the remaining row space to the left of the menu container
        let left_backdrop = button(
            container(horizontal_space())
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(0)
        .on_press(Message::CloseAlbumSortMenu)
        .style(theme::transparent_backdrop_button);

        let menu_row = row![left_backdrop, menu_container]
            .width(Length::Fill)
            .align_y(Alignment::Start);

        let menu_layer = container(
            column![
                // Offset vertically below the toolbar (toolbar ~28px + 12px spacing = 40px)
                vertical_space().height(Length::Fixed(38.0)),
                menu_row,
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill);

        let stacked = stack![main_view, full_backdrop, menu_layer]
            .width(Length::Fill)
            .height(Length::Fill);

        container(stacked)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        container(main_view)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

pub fn view_album_detail<'a>(
    catalog: &'a CatalogState,
    album: &'a Album,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let cover_element: Element<'a, Message> =
        if let Some(handle) = catalog.album_covers.get(&album.id) {
            container(
                image(handle.clone())
                    .width(Length::Fixed(240.0))
                    .height(Length::Fixed(240.0))
                    .content_fit(iced::ContentFit::Cover),
            )
            .width(Length::Fixed(240.0))
            .height(Length::Fixed(240.0))
            .style(theme::cover_placeholder)
            .into()
        } else {
            container(icons::icon(
                icons::ICON_ALBUM,
                96.0,
                theme::COLOR_TEXT_MUTED,
            ))
            .width(Length::Fixed(240.0))
            .height(Length::Fixed(240.0))
            .center_x(Length::Fixed(240.0))
            .center_y(Length::Fixed(240.0))
            .style(theme::cover_placeholder)
            .into()
        };

    let is_album_liked = catalog.is_album_favorite(album.id);
    let album_heart_icon_str = if is_album_liked {
        icons::ICON_HEART_FILLED
    } else {
        icons::ICON_HEART
    };
    let album_heart_icon_color = if is_album_liked {
        theme::COLOR_ACCENT_TEAL
    } else {
        theme::COLOR_TEXT_MUTED
    };

    let is_tracks_loading = catalog.is_loading_album_tracks;
    let maybe_dim = |c: iced::Color| {
        if is_tracks_loading {
            theme::dim_color(c, 0.35)
        } else {
            c
        }
    };

    let play_album_btn: Element<'a, Message> = if is_tracks_loading {
        button(
            row![
                icons::icon(
                    icons::ICON_PLAY,
                    11.0,
                    theme::dim_color(theme::COLOR_BG_BASE, 0.35)
                ),
                text("Play")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::dim_color(theme::COLOR_BG_BASE, 0.35)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fixed(96.0))
        .height(Length::Fixed(32.0))
        .padding([8, 10])
        .style(theme::primary_button)
        .into()
    } else {
        with_pointer(
            button(
                row![
                    icons::icon(icons::ICON_PLAY, 11.0, theme::COLOR_BG_BASE),
                    text("Play").size(11).font(theme::FONT_MONO),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .width(Length::Fixed(96.0))
            .height(Length::Fixed(32.0))
            .padding([8, 10])
            .on_press(Message::PlayAlbum(album.clone()))
            .style(theme::primary_button),
        )
    };

    let shuffle_album_btn: Element<'a, Message> = if is_tracks_loading {
        button(
            row![
                icons::icon(
                    icons::ICON_SHUFFLE,
                    11.0,
                    theme::dim_color(theme::COLOR_TEXT_PRIMARY, 0.35)
                ),
                text("Shuffle")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::dim_color(theme::COLOR_TEXT_PRIMARY, 0.35)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fixed(96.0))
        .height(Length::Fixed(32.0))
        .padding([8, 10])
        .style(theme::secondary_button)
        .into()
    } else {
        with_pointer(
            button(
                row![
                    icons::icon(icons::ICON_SHUFFLE, 11.0, theme::COLOR_TEXT_PRIMARY),
                    text("Shuffle").size(11).font(theme::FONT_MONO),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .width(Length::Fixed(96.0))
            .height(Length::Fixed(32.0))
            .padding([8, 10])
            .on_press(Message::ShuffleAlbum(album.clone()))
            .style(theme::secondary_button),
        )
    };

    let heart_album_btn: Element<'a, Message> = if is_tracks_loading {
        button(
            container(icons::icon(
                album_heart_icon_str,
                16.0,
                maybe_dim(album_heart_icon_color),
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .padding(0)
        .style(theme::heart_button(is_album_liked))
        .into()
    } else {
        with_pointer(
            button(
                container(icons::icon(
                    album_heart_icon_str,
                    16.0,
                    album_heart_icon_color,
                ))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            )
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .padding(0)
            .on_press(Message::ToggleFavoriteAlbum(album.id))
            .style(theme::heart_button(is_album_liked)),
        )
    };

    let is_album_saved = catalog.is_album_saved_for_later(album.id);
    let tag_album_btn: Element<'a, Message> = if is_tracks_loading {
        button(
            container(icons::icon(
                if is_album_saved {
                    icons::ICON_TAG_FILLED
                } else {
                    icons::ICON_TAG
                },
                16.0,
                maybe_dim(if is_album_saved {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_MUTED
                }),
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(32.0))
        .height(Length::Fixed(32.0))
        .padding(0)
        .style(theme::heart_button(is_album_saved))
        .into()
    } else {
        with_pointer(
            button(
                container(icons::icon(
                    if is_album_saved {
                        icons::ICON_TAG_FILLED
                    } else {
                        icons::ICON_TAG
                    },
                    16.0,
                    if is_album_saved {
                        theme::COLOR_ACCENT_TEAL
                    } else {
                        theme::COLOR_TEXT_MUTED
                    },
                ))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            )
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .padding(0)
            .on_press(Message::ToggleSaveAlbumForLater(album.clone()))
            .style(theme::heart_button(is_album_saved)),
        )
    };

    let action_buttons = row![
        play_album_btn,
        shuffle_album_btn,
        heart_album_btn,
        tag_album_btn
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let cover_col = column![cover_element, action_buttons]
        .spacing(10)
        .align_x(Alignment::Start);

    let artist_header_btn: Element<'a, Message> = if let Some(ref artist) = album
        .artist
        .clone()
        .or_else(|| album.artists.first().cloned())
        .or_else(|| catalog.album_tracks.first().and_then(|t| t.artist.clone()))
        .or_else(|| {
            catalog
                .album_tracks
                .first()
                .and_then(|t| t.artists.first().cloned())
        }) {
        with_pointer(
            button(text(album.artist_name()).size(13).font(theme::FONT_MONO))
                .padding(0)
                .on_press(Message::SelectArtist(artist.clone()))
                .style(theme::table_link_button(theme::COLOR_ACCENT_TEAL)),
        )
    } else {
        text(album.artist_name())
            .size(13)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_ACCENT_TEAL)
            .into()
    };

    let album_info = column![
        text(&album.title)
            .size(22)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
        artist_header_btn,
        row![
            text(album.release_year())
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
            text(format!("• {} tracks", catalog.album_tracks.len()))
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        ]
        .spacing(6),
    ]
    .spacing(6);

    let header_banner = row![cover_col, album_info]
        .spacing(24)
        .align_y(Alignment::Start);

    // Track table header with interactive sort buttons
    let table_header = container(
        row![
            text("#")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::Fixed(40.0)),
            sort_album_header_cell(
                "Title",
                TrackSortColumn::Title,
                catalog.album_tracks_sort,
                Length::FillPortion(5),
                false,
            ),
            sort_album_header_cell(
                "Artist",
                TrackSortColumn::Artist,
                catalog.album_tracks_sort,
                Length::FillPortion(4),
                false,
            ),
            sort_album_header_cell(
                "Duration",
                TrackSortColumn::Duration,
                catalog.album_tracks_sort,
                Length::Fixed(76.0),
                true,
            ),
            container(horizontal_space()).width(Length::Fixed(60.0)),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 8.0,
        right: 12.0,
        bottom: 8.0,
        left: 12.0,
    })
    .width(Length::Fill)
    .style(theme::table_header_container);

    let mut tracks_col = column![].spacing(2);

    if catalog.is_loading_album_tracks && catalog.album_tracks.is_empty() {
        tracks_col = tracks_col.push(
            text("Loading album tracks...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else if catalog.album_tracks.is_empty() {
        tracks_col = tracks_col.push(
            text("No tracks available for this album.")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else {
        let (title_w, artist_w) = catalog.calculate_album_track_column_widths();

        let has_multiple_discs = {
            let mut discs = std::collections::HashSet::new();
            for t in &catalog.album_tracks {
                if let Some(vol) = t.volume_number {
                    discs.insert(vol);
                }
            }
            discs.len() >= 2
        };

        let mut current_disc: Option<u32> = None;

        for (idx, track) in catalog.album_tracks.iter().enumerate() {
            let is_current = current_track_id == Some(track.id);
            let dur_str = format_duration_secs(track.duration);
            let display_title = theme::truncate_text(&track.title, title_w, 12.0);
            let display_artist = theme::truncate_text(track.artist_name(), artist_w, 11.0);

            if has_multiple_discs && catalog.album_tracks_sort.is_none() {
                if let Some(vol) = track.volume_number {
                    if current_disc != Some(vol) {
                        current_disc = Some(vol);
                        let is_first = idx == 0;
                        let disc_header = container(
                            text(format!("Disc {vol}"))
                                .size(11)
                                .font(theme::FONT_MONO)
                                .color(maybe_dim(theme::COLOR_TEXT_MUTED)),
                        )
                        .padding(Padding {
                            top: if is_first { 4.0 } else { 18.0 },
                            right: 12.0,
                            bottom: 6.0,
                            left: 12.0,
                        })
                        .width(Length::Fill);

                        tracks_col = tracks_col.push(disc_header);
                    }
                }
            }

            let artist_cell: Element<'a, Message> = if let Some(ref artist) = track
                .artist
                .clone()
                .or_else(|| track.artists.first().cloned())
            {
                with_pointer(
                    button(
                        text(display_artist)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding(0)
                    .on_press_maybe(
                        (!is_tracks_loading).then_some(Message::SelectArtist(artist.clone())),
                    )
                    .style(theme::table_link_button(maybe_dim(
                        theme::COLOR_TEXT_SECONDARY,
                    ))),
                )
            } else {
                text(display_artist)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(maybe_dim(theme::COLOR_TEXT_SECONDARY))
                    .into()
            };

            let track_num = track.track_number.unwrap_or((idx + 1) as u32);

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
                    container(icons::icon(
                        heart_icon_str,
                        15.0,
                        maybe_dim(heart_icon_color),
                    ))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
                )
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .padding(0)
                .on_press_maybe(
                    (!is_tracks_loading).then_some(Message::ToggleFavoriteTrack(track.id)),
                )
                .style(theme::heart_button(is_liked)),
            );

            let is_saved = catalog.is_track_saved_for_later(track.id);
            let tag_icon_str = if is_saved {
                icons::ICON_TAG_FILLED
            } else {
                icons::ICON_TAG
            };
            let tag_icon_color = if is_saved {
                theme::COLOR_ACCENT_TEAL
            } else {
                theme::COLOR_TEXT_MUTED
            };
            let tag_btn: Element<'a, Message> = with_pointer(
                button(
                    container(icons::icon(tag_icon_str, 14.0, maybe_dim(tag_icon_color)))
                        .center_x(Length::Fill)
                        .center_y(Length::Fill),
                )
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .padding(0)
                .on_press_maybe(
                    (!is_tracks_loading).then_some(Message::ToggleSaveTrackForLater(track.clone())),
                )
                .style(theme::heart_button(is_saved)),
            );

            let actions_btn = row![tag_btn, heart_btn]
                .spacing(6)
                .align_y(Alignment::Center);

            let track_content = row![
                text(format!("{:02}", track_num))
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(maybe_dim(if is_current {
                        theme::COLOR_ACCENT_TEAL
                    } else {
                        theme::COLOR_TEXT_MUTED
                    }))
                    .width(Length::Fixed(40.0)),
                container(
                    text(display_title)
                        .size(12)
                        .font(theme::FONT_MONO)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(maybe_dim(if is_current {
                            theme::COLOR_ACCENT_TEAL
                        } else {
                            theme::COLOR_TEXT_PRIMARY
                        })),
                )
                .center_y(Length::Fixed(20.0))
                .clip(true)
                .width(Length::FillPortion(5)),
                container(artist_cell)
                    .center_y(Length::Fixed(20.0))
                    .clip(true)
                    .width(Length::FillPortion(4)),
                text(dur_str)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(maybe_dim(if is_current {
                        theme::COLOR_ACCENT_TEAL
                    } else {
                        theme::COLOR_TEXT_MUTED
                    }))
                    .align_x(Alignment::End)
                    .width(Length::Fixed(76.0)),
                container(actions_btn)
                    .center_y(Length::Fixed(20.0))
                    .center_x(Length::Fixed(60.0))
                    .width(Length::Fixed(60.0)),
            ]
            .spacing(12)
            .align_y(Alignment::Center);

            let row_btn = button(
                container(track_content)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fixed(crate::views::favorites::TRACK_ROW_STRIDE))
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 0.0,
                left: 12.0,
            })
            .on_press_maybe((!is_tracks_loading).then(|| Message::PlayTrack(track.clone())))
            .style(theme::track_row_button(is_current));

            tracks_col = tracks_col.push(row_btn);
        }
    }

    let body_col = column![header_banner, table_header, tracks_col]
        .spacing(14)
        .width(Length::Fill);

    let scroll_body = scrollable(body_col)
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable);

    let main_content = column![scroll_body]
        .spacing(14)
        .width(Length::Fill)
        .height(Length::Fill);

    container(main_content)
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
