//! Save for Later collection view component.

use api::format_duration_secs;
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, text, text_input,
    vertical_space,
};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{CatalogState, CollectionTab};
use crate::theme;
use crate::views::cards;
use crate::views::collection::{view_section_container, view_section_nav};

pub const SAVED_TRACKS_SCROLLABLE_ID: &str = "saved_tracks_scrollable";
pub const SAVED_ALBUMS_SCROLLABLE_ID: &str = "saved_albums_scrollable";
pub const SAVED_ARTISTS_SCROLLABLE_ID: &str = "saved_artists_scrollable";

/// Search toolbar for saved items.
fn view_saved_search_toolbar<'a>(
    placeholder: &'static str,
    query: &'a str,
    on_input: impl Fn(String) -> Message + Copy + 'static,
    on_clear: Message,
) -> Element<'a, Message> {
    let mut search_row = row![].spacing(6).align_y(Alignment::Center);

    let search_input = text_input(placeholder, query)
        .on_input(on_input)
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

    if !query.is_empty() {
        let clear_btn = with_pointer(
            button(text("✕").size(10).font(theme::FONT_MONO))
                .padding(Padding {
                    top: 4.0,
                    right: 6.0,
                    bottom: 4.0,
                    left: 6.0,
                })
                .on_press(on_clear)
                .style(theme::clear_search_button),
        );
        search_row = search_row.push(clear_btn);
    }

    row![search_row]
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

/// View the saved tracks list in the standardized brutalist track table.
fn view_saved_tracks<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let toolbar = view_saved_search_toolbar(
        "Search saved tracks...",
        &catalog.saved_track_search_query,
        Message::SavedTrackSearchInputChanged,
        Message::ClearSavedTrackSearch,
    );

    let filtered_tracks = catalog.filtered_saved_tracks();

    let table_header = container(
        row![
            text("#")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::Fixed(40.0)),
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

    let mut content_col = column![].spacing(2);

    if catalog.saved_tracks.is_empty() {
        content_col = content_col.push(
            column![
                text("No tracks saved for later.")
                    .size(13)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_PRIMARY),
                text("Click the tag icon on any track to save it here.")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            ]
            .spacing(6)
            .padding(Padding {
                top: 24.0,
                right: 0.0,
                bottom: 24.0,
                left: 0.0,
            }),
        );
    } else if filtered_tracks.is_empty() {
        content_col = content_col.push(
            container(
                text("No saved tracks match your search.")
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(Padding {
                top: 16.0,
                right: 0.0,
                bottom: 16.0,
                left: 0.0,
            }),
        );
    } else {
        let (title_w, artist_w, album_w) = catalog.calculate_track_column_widths();

        for (idx, track) in filtered_tracks.iter().enumerate() {
            let is_current = current_track_id == Some(track.id);
            let dur_str = format_duration_secs(track.duration);
            let display_title = theme::truncate_text(&track.title, title_w, 12.0);
            let display_artist = theme::truncate_text(track.artist_name(), artist_w, 11.0);
            let display_album = theme::truncate_text(track.album_title(), album_w, 11.0);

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
                    .on_press(Message::SelectArtist(artist.clone()))
                    .style(theme::table_link_button(theme::COLOR_TEXT_SECONDARY)),
                )
            } else {
                text(display_artist)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(theme::COLOR_TEXT_SECONDARY)
                    .into()
            };

            let album_cell: Element<'a, Message> = if let Some(ref album) = track.album {
                let mut album_obj = album.clone();
                if album_obj.artist.is_none() {
                    album_obj.artist = track.artist.clone();
                }
                if album_obj.artists.is_empty() {
                    album_obj.artists = track.artists.clone();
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
                    .style(theme::table_link_button(theme::COLOR_TEXT_MUTED)),
                )
            } else {
                text(display_album)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(theme::COLOR_TEXT_MUTED)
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
                .on_press(Message::ToggleSaveTrackForLater((*track).clone()))
                .style(theme::heart_button(is_saved)),
            );

            let actions_row = row![tag_btn, heart_btn]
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
                .width(Length::FillPortion(4)),
                container(artist_cell)
                    .center_y(Length::Fixed(20.0))
                    .clip(true)
                    .width(Length::FillPortion(3)),
                container(album_cell)
                    .center_y(Length::Fixed(20.0))
                    .clip(true)
                    .width(Length::FillPortion(3)),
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
                container(actions_row)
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
            .on_press(Message::PlayTrack((*track).clone()))
            .style(theme::track_row_button(is_current));

            content_col = content_col.push(row_btn);
        }
    }

    let scroll_view = scrollable(content_col)
        .id(iced::widget::scrollable::Id::new(
            SAVED_TRACKS_SCROLLABLE_ID,
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::SavedTracksScrolled);

    column![toolbar, table_header, scroll_view]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// View the saved albums grid.
fn view_saved_albums<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let toolbar = view_saved_search_toolbar(
        "Search saved albums...",
        &catalog.saved_album_search_query,
        Message::SavedAlbumSearchInputChanged,
        Message::ClearSavedAlbumSearch,
    );

    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let filtered_albums = catalog.filtered_saved_albums();

    let mut content_col = column![].spacing(16);

    if catalog.saved_albums.is_empty() {
        content_col = content_col.push(
            column![
                text("No albums saved for later.")
                    .size(13)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_PRIMARY),
                text("Click the tag icon on any album card to save it here.")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            ]
            .spacing(6)
            .padding(Padding {
                top: 24.0,
                right: 0.0,
                bottom: 24.0,
                left: 0.0,
            }),
        );
    } else if filtered_albums.is_empty() {
        content_col = content_col.push(
            container(
                text("No saved albums match your search.")
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(Padding {
                top: 16.0,
                right: 0.0,
                bottom: 16.0,
                left: 0.0,
            }),
        );
    } else {
        for chunk in filtered_albums.chunks(cols) {
            let mut album_row = row![].spacing(16).align_y(Alignment::Start);

            for album in chunk {
                let cover_handle = catalog.album_covers.get(&album.id);
                let is_liked = catalog.is_album_favorite(album.id);
                let card_btn = cards::view_collection_album_card(
                    crate::state::DisplayAlbum::Full(album),
                    cover_handle,
                    is_liked,
                    card_width,
                    cover_size,
                    false,
                );
                album_row = album_row.push(card_btn);
            }

            content_col = content_col.push(album_row);
        }
    }

    let scroll_view = scrollable(content_col)
        .id(iced::widget::scrollable::Id::new(
            SAVED_ALBUMS_SCROLLABLE_ID,
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::SavedAlbumsScrolled);

    column![toolbar, scroll_view]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// View the saved artists grid.
fn view_saved_artists<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let toolbar = view_saved_search_toolbar(
        "Search saved artists...",
        &catalog.saved_artist_search_query,
        Message::SavedArtistSearchInputChanged,
        Message::ClearSavedArtistSearch,
    );

    let (cols, card_width, avatar_size) = catalog.calculate_artist_grid_layout();
    let filtered_artists = catalog.filtered_saved_artists();

    let mut content_col = column![].spacing(16);

    if catalog.saved_artists.is_empty() {
        content_col = content_col.push(
            column![
                text("No artists saved for later.")
                    .size(13)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_PRIMARY),
                text("Save artists to easily access them here.")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            ]
            .spacing(6)
            .padding(Padding {
                top: 24.0,
                right: 0.0,
                bottom: 24.0,
                left: 0.0,
            }),
        );
    } else if filtered_artists.is_empty() {
        content_col = content_col.push(
            container(
                text("No saved artists match your search.")
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(Padding {
                top: 16.0,
                right: 0.0,
                bottom: 16.0,
                left: 0.0,
            }),
        );
    } else {
        for chunk in filtered_artists.chunks(cols) {
            let mut artist_row = row![].spacing(16).align_y(Alignment::Start);

            for artist in chunk {
                let cover_handle = catalog.artist_covers.get(&artist.id);
                let avatar_element: Element<'a, Message> = if let Some(handle) = cover_handle {
                    container(
                        image(handle.clone())
                            .width(Length::Fixed(avatar_size))
                            .height(Length::Fixed(avatar_size))
                            .content_fit(iced::ContentFit::Cover),
                    )
                    .width(Length::Fixed(avatar_size))
                    .height(Length::Fixed(avatar_size))
                    .style(theme::artist_avatar_placeholder(avatar_size / 2.0))
                    .into()
                } else {
                    container(icons::icon(
                        icons::ICON_PROFILE,
                        avatar_size * 0.4,
                        theme::COLOR_TEXT_MUTED,
                    ))
                    .width(Length::Fixed(avatar_size))
                    .height(Length::Fixed(avatar_size))
                    .center_x(Length::Fixed(avatar_size))
                    .center_y(Length::Fixed(avatar_size))
                    .style(theme::artist_avatar_placeholder(avatar_size / 2.0))
                    .into()
                };

                let card_content = column![
                    avatar_element,
                    vertical_space().height(8),
                    container(
                        text(&artist.name)
                            .size(12)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(theme::COLOR_TEXT_PRIMARY)
                    )
                    .center_x(Length::Fill)
                    .width(Length::Fill),
                ]
                .align_x(Alignment::Center)
                .spacing(4)
                .width(Length::Fixed(card_width));

                let card_btn = with_pointer(
                    button(card_content)
                        .width(Length::Fixed(card_width))
                        .padding(10)
                        .on_press(Message::SelectArtist((*artist).clone()))
                        .style(theme::artist_card_button),
                );

                artist_row = artist_row.push(card_btn);
            }

            content_col = content_col.push(artist_row);
        }
    }

    let scroll_view = scrollable(content_col)
        .id(iced::widget::scrollable::Id::new(
            SAVED_ARTISTS_SCROLLABLE_ID,
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::SavedArtistsScrolled);

    column![toolbar, scroll_view]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Primary view function for the "Save for Later" section.
pub fn view_save_for_later<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let nav_bar = view_section_nav(
        catalog.save_for_later_tab,
        |tab| catalog.save_for_later_count(tab),
        Message::SelectSaveForLaterTab,
    );

    let content_element: Element<'a, Message> = match catalog.save_for_later_tab {
        CollectionTab::Tracks => view_saved_tracks(catalog, current_track_id),
        CollectionTab::Albums => view_saved_albums(catalog),
        CollectionTab::Artists => view_saved_artists(catalog),
        _ => column![].into(),
    };

    view_section_container("Save for Later", nav_bar, content_element)
}
