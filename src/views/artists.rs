//! Artists collection and artist detail profile view components.

use api::{format_duration_secs, Artist};
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, text, text_input,
    vertical_space,
};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{CatalogState, DiscographyFilter};
use crate::theme;
use crate::views::cards;

pub const ARTISTS_SCROLLABLE_ID: &str = "artists_scrollable";

pub fn view_artists<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    if let Some(ref artist) = catalog.selected_artist {
        view_artist_detail(catalog, artist, current_track_id)
    } else {
        view_artist_grid(catalog)
    }
}

fn view_artists_toolbar<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let mut search_row = row![].spacing(6).align_y(Alignment::Center);

    let search_input = text_input("Search artists...", &catalog.artist_search_query)
        .on_input(Message::ArtistSearchInputChanged)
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

    if !catalog.artist_search_query.is_empty() {
        let clear_btn = with_pointer(
            button(text("✕").size(10).font(theme::FONT_MONO))
                .padding(Padding {
                    top: 4.0,
                    right: 6.0,
                    bottom: 4.0,
                    left: 6.0,
                })
                .on_press(Message::ClearArtistSearch)
                .style(theme::clear_search_button),
        );
        search_row = search_row.push(clear_btn);
    }

    row![search_row]
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

pub fn view_artist_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let toolbar = view_artists_toolbar(catalog);
    let filtered_artists = catalog.display_favorite_artists();

    let (cols, card_width, avatar_size) = catalog.calculate_artist_grid_layout();
    let card_height = avatar_size + 56.0;
    let row_stride = card_height + 16.0;

    let mut content_col = column![].spacing(16);

    if catalog.is_loading_artists && catalog.favorite_artists.is_empty() {
        content_col = content_col.push(
            text("Loading artists...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else if filtered_artists.is_empty() {
        content_col = content_col.push(
            text(if catalog.artist_search_query.is_empty() {
                "No artists found in your collection."
            } else {
                "No artists match your search."
            })
            .size(12)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        );
    } else {
        let total_items = filtered_artists.len();
        let total_rows = total_items.div_ceil(cols);

        let first_visible_row = (catalog.artists_scroll_y / row_stride).floor() as usize;
        let viewport_h = if catalog.artists_viewport_height > 0.0 {
            catalog.artists_viewport_height
        } else {
            800.0
        };
        let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);

        let start_row = first_visible_row.saturating_sub(1);
        let end_row = (first_visible_row + visible_rows + 2).min(total_rows);

        let top_spacer = start_row as f32 * row_stride;
        if top_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(top_spacer)));
        }

        for row_idx in start_row..end_row {
            let row_start = row_idx * cols;
            let row_end = (row_start + cols).min(total_items);
            let chunk = &filtered_artists[row_start..row_end];

            let mut artist_row = row![].spacing(16).align_y(Alignment::Start);

            for artist in chunk {
                let artist_obj = artist.to_artist();
                let avatar_element: Element<'a, Message> =
                    if let Some(handle) = catalog.artist_covers.get(&artist.id()) {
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
                let display_name = theme::truncate_text(artist.name(), text_max_w, 13.0);

                let card_content = column![
                    container(avatar_element)
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                    vertical_space().height(10),
                    container(
                        text(display_name)
                            .size(13)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(theme::COLOR_TEXT_PRIMARY)
                    )
                    .height(Length::Fixed(20.0))
                    .center_x(Length::Fill)
                    .clip(true)
                    .width(Length::Fill),
                ]
                .align_x(Alignment::Center)
                .width(Length::Fill);

                let card_btn = with_pointer(
                    button(card_content)
                        .width(Length::Fixed(card_width))
                        .height(Length::Fixed(card_height))
                        .padding(10)
                        .on_press(Message::SelectArtist(artist_obj))
                        .style(theme::artist_card_button),
                );

                artist_row = artist_row.push(card_btn);
            }

            content_col = content_col.push(artist_row);
        }

        let bottom_spacer = (total_rows.saturating_sub(end_row)) as f32 * row_stride;
        if bottom_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
        }

        if catalog.is_loading_more_artists && catalog.has_more_artists() {
            content_col = content_col.push(
                container(
                    text("Loading more artists...")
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

    let scroll_view = scrollable(content_col)
        .id(scrollable::Id::new(ARTISTS_SCROLLABLE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::ArtistsScrolled);

    let mut main_content = column![toolbar, scroll_view]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill);

    if let Some(ref err) = catalog.error_message {
        main_content = main_content.push(
            text(err)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_DANGER),
        );
    }

    container(main_content)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn discography_tab_item<'a>(
    filter: DiscographyFilter,
    current_filter: DiscographyFilter,
    count: usize,
) -> Element<'a, Message> {
    let is_enabled = count > 0;
    let is_active = is_enabled && filter == current_filter;

    let label_text = text(filter.label()).size(12).font(theme::FONT_MONO);

    let count_color = if is_enabled {
        theme::COLOR_TEXT_MUTED
    } else {
        theme::COLOR_TEXT_DISABLED
    };

    let count_text = text(format!("[{count}]"))
        .size(11)
        .font(theme::FONT_MONO)
        .color(count_color);

    let tab_label_row = row![label_text, count_text]
        .spacing(6)
        .align_y(Alignment::Center);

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
        with_pointer(tab_btn.on_press(Message::SelectDiscographyFilter(filter)))
    } else {
        tab_btn.into()
    }
}

pub fn view_artist_detail<'a>(
    catalog: &'a CatalogState,
    artist: &'a Artist,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    const AVATAR_SIZE: f32 = 200.0;

    let avatar_element: Element<'a, Message> =
        if let Some(handle) = catalog.artist_covers.get(&artist.id) {
            container(
                image(handle.clone())
                    .width(Length::Fixed(AVATAR_SIZE))
                    .height(Length::Fixed(AVATAR_SIZE))
                    .content_fit(iced::ContentFit::Cover),
            )
            .width(Length::Fixed(AVATAR_SIZE))
            .height(Length::Fixed(AVATAR_SIZE))
            .center_x(Length::Fixed(AVATAR_SIZE))
            .center_y(Length::Fixed(AVATAR_SIZE))
            .into()
        } else {
            container(icons::icon(
                icons::ICON_PROFILE,
                AVATAR_SIZE * 0.45,
                theme::COLOR_TEXT_MUTED,
            ))
            .width(Length::Fixed(AVATAR_SIZE))
            .height(Length::Fixed(AVATAR_SIZE))
            .center_x(Length::Fixed(AVATAR_SIZE))
            .center_y(Length::Fixed(AVATAR_SIZE))
            .style(theme::artist_avatar_placeholder(AVATAR_SIZE / 2.0))
            .into()
        };

    let mut artist_info = column![
        text("ARTIST")
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_ACCENT_TEAL),
        text(&artist.name)
            .size(28)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
    ]
    .spacing(4);

    if let Some(ref bio) = catalog.artist_bio {
        artist_info = artist_info.push(
            container(
                text(bio)
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_SECONDARY),
            )
            .max_height(100.0)
            .clip(true),
        );
    }

    let header_banner = row![avatar_element, artist_info]
        .spacing(24)
        .align_y(Alignment::Center);

    let mut body_col = column![header_banner].spacing(28);

    if catalog.is_loading_artist_profile {
        body_col = body_col.push(
            text("Loading artist profile...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else {
        // --- 1. Popular Tracks Section ---
        let popular_header = text("Popular Tracks")
            .size(16)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY);

        let table_header = container(
            row![
                text("#")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED)
                    .width(Length::Fixed(40.0)),
                container(
                    text("Title")
                        .size(11)
                        .font(theme::FONT_MONO)
                        .color(theme::COLOR_TEXT_MUTED)
                )
                .width(Length::FillPortion(5)),
                container(
                    text("Album")
                        .size(11)
                        .font(theme::FONT_MONO)
                        .color(theme::COLOR_TEXT_MUTED)
                )
                .width(Length::FillPortion(4)),
                container(
                    row![
                        horizontal_space(),
                        text("Duration")
                            .size(11)
                            .font(theme::FONT_MONO)
                            .color(theme::COLOR_TEXT_MUTED)
                    ]
                    .align_y(Alignment::Center)
                )
                .width(Length::Fixed(76.0)),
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

        let mut tracks_col = column![popular_header, table_header].spacing(8);

        if catalog.artist_top_tracks.is_empty() {
            tracks_col = tracks_col.push(
                text("No popular tracks available.")
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            );
        } else {
            let (title_w, album_w) = catalog.calculate_artist_top_track_column_widths();
            let total_top_tracks = catalog.artist_top_tracks.len();
            let tracks_to_show = if catalog.artist_top_tracks_expanded || total_top_tracks <= 5 {
                &catalog.artist_top_tracks[..]
            } else {
                &catalog.artist_top_tracks[..5.min(total_top_tracks)]
            };

            for (idx, track) in tracks_to_show.iter().enumerate() {
                let is_current = current_track_id == Some(track.id);
                let dur_str = format_duration_secs(track.duration);
                let display_title = theme::truncate_text(&track.title, title_w, 12.0);
                let display_album = theme::truncate_text(track.album_title(), album_w, 11.0);

                let album_cell: Element<'a, Message> = if let Some(ref album) = track.album {
                    let mut album_obj = album.clone();
                    if album_obj.artist.is_none() {
                        album_obj.artist = catalog
                            .selected_artist
                            .clone()
                            .or_else(|| track.artist.clone());
                    }
                    if album_obj.artists.is_empty() {
                        if let Some(ref a) = catalog.selected_artist {
                            album_obj.artists = vec![a.clone()];
                        } else {
                            album_obj.artists = track.artists.clone();
                        }
                    }
                    with_pointer(
                        button(
                            text(display_album)
                                .size(11)
                                .font(theme::FONT_MONO)
                                .wrapping(iced::widget::text::Wrapping::None),
                        )
                        .padding(0)
                        .on_press(Message::SelectAlbum(album_obj))
                        .style(theme::table_link_button(theme::COLOR_TEXT_SECONDARY)),
                    )
                } else {
                    text(display_album)
                        .size(11)
                        .font(theme::FONT_MONO)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(theme::COLOR_TEXT_SECONDARY)
                        .into()
                };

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
                        container(icons::icon(tag_icon_str, 14.0, tag_icon_color))
                            .center_x(Length::Fill)
                            .center_y(Length::Fill),
                    )
                    .width(Length::Fixed(24.0))
                    .height(Length::Fixed(24.0))
                    .padding(0)
                    .on_press(Message::ToggleSaveTrackForLater(track.clone()))
                    .style(theme::heart_button(is_saved)),
                );

                let actions_btn = row![tag_btn, heart_btn]
                    .spacing(6)
                    .align_y(Alignment::Center);

                let track_content = row![
                    text(format!("{:02}", idx + 1))
                        .size(11)
                        .font(theme::FONT_MONO)
                        .color(if is_current {
                            theme::COLOR_ACCENT_TEAL
                        } else {
                            theme::COLOR_TEXT_MUTED
                        })
                        .width(Length::Fixed(40.0)),
                    container(
                        text(display_title)
                            .size(12)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(if is_current {
                                theme::COLOR_ACCENT_TEAL
                            } else {
                                theme::COLOR_TEXT_PRIMARY
                            }),
                    )
                    .center_y(Length::Fixed(20.0))
                    .clip(true)
                    .width(Length::FillPortion(5)),
                    container(album_cell)
                        .center_y(Length::Fixed(20.0))
                        .clip(true)
                        .width(Length::FillPortion(4)),
                    text(dur_str)
                        .size(11)
                        .font(theme::FONT_MONO)
                        .color(if is_current {
                            theme::COLOR_ACCENT_TEAL
                        } else {
                            theme::COLOR_TEXT_MUTED
                        })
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
                .on_press(Message::PlayTrack(track.clone()))
                .style(theme::track_row_button(is_current));

                tracks_col = tracks_col.push(with_pointer(row_btn));
            }

            if total_top_tracks > 5 {
                let toggle_label = if catalog.artist_top_tracks_expanded {
                    "Show less"
                } else {
                    "Show more"
                };

                let show_toggle_btn = with_pointer(
                    button(
                        text(toggle_label)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .color(theme::COLOR_ACCENT_TEAL),
                    )
                    .padding([6, 14])
                    .on_press(Message::ToggleArtistTopTracksExpanded)
                    .style(theme::ghost_button),
                );

                tracks_col = tracks_col.push(container(show_toggle_btn).padding(Padding {
                    top: 4.0,
                    right: 0.0,
                    bottom: 4.0,
                    left: 0.0,
                }));
            }
        }

        body_col = body_col.push(tracks_col);

        // --- 2. Discography Section ---
        let discography_header = text("Discography")
            .size(16)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY);

        let mut discography_tabs_row = row![].spacing(20).align_y(Alignment::End);
        for filter in DiscographyFilter::ALL {
            let count = catalog.artist_discography_count(filter);
            discography_tabs_row = discography_tabs_row.push(discography_tab_item(
                filter,
                catalog.artist_discography_filter,
                count,
            ));
        }

        let discography_baseline = container(horizontal_space())
            .height(Length::Fixed(1.0))
            .width(Length::Fill)
            .style(theme::horizontal_divider);

        let discography_nav = column![discography_tabs_row, discography_baseline]
            .spacing(0)
            .width(Length::Fill);

        let mut discography_col = column![discography_header, discography_nav].spacing(14);

        let filtered_albums = catalog.filtered_artist_albums();

        if filtered_albums.is_empty() {
            discography_col = discography_col.push(
                text(format!(
                    "No {} releases available.",
                    catalog.artist_discography_filter.label()
                ))
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
            );
        } else {
            let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();

            for chunk in filtered_albums.chunks(cols) {
                let mut album_row = row![].spacing(16).align_y(Alignment::Start);

                for album in chunk {
                    let cover_handle = catalog.album_covers.get(&album.id);
                    let is_liked = catalog.is_album_favorite(album.id);
                    let card_btn = cards::view_discography_album_card(
                        album,
                        cover_handle,
                        is_liked,
                        card_width,
                        cover_size,
                    );
                    album_row = album_row.push(card_btn);
                }

                discography_col = discography_col.push(album_row);
            }
        }

        body_col = body_col.push(discography_col);
    }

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
