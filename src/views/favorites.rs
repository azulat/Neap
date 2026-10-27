//! Favorite tracks list view component.

use api::format_duration_secs;
use iced::widget::{
    button, column, container, horizontal_space, row, scrollable, svg, text, text_input,
    vertical_space,
};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{CatalogState, SortDirection, TrackSortColumn};
use crate::theme;

pub const TRACK_ROW_STRIDE: f32 = 38.0;
pub const TRACKS_SCROLLABLE_ID: &str = "tracks_scrollable";

fn sort_header_cell<'a>(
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
            .on_press(Message::SortTracks(col))
            .style(theme::table_header_button(is_active)),
    )
}

fn view_tracks_toolbar<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let mut search_row = row![].spacing(6).align_y(Alignment::Center);

    let search_input = text_input("Search tracks...", &catalog.track_search_query)
        .on_input(Message::TrackSearchInputChanged)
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

    if !catalog.track_search_query.is_empty() {
        let clear_btn = with_pointer(
            button(text("✕").size(10).font(theme::FONT_MONO))
                .padding(Padding {
                    top: 4.0,
                    right: 6.0,
                    bottom: 4.0,
                    left: 6.0,
                })
                .on_press(Message::ClearTrackSearch)
                .style(theme::clear_search_button),
        );
        search_row = search_row.push(clear_btn);
    }

    row![search_row]
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

pub fn view_tracks_table<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let toolbar = view_tracks_toolbar(catalog);
    let filtered_tracks = catalog.display_favorite_tracks();

    // Technical table header with interactive sort buttons
    let table_header = container(
        row![
            text("#")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
                .width(Length::Fixed(40.0)),
            sort_header_cell(
                "Title",
                TrackSortColumn::Title,
                catalog.tracks_sort,
                Length::FillPortion(4),
                false,
            ),
            sort_header_cell(
                "Artist",
                TrackSortColumn::Artist,
                catalog.tracks_sort,
                Length::FillPortion(3),
                false,
            ),
            sort_header_cell(
                "Album",
                TrackSortColumn::Album,
                catalog.tracks_sort,
                Length::FillPortion(3),
                false,
            ),
            sort_header_cell(
                "Date added",
                TrackSortColumn::DateAdded,
                catalog.tracks_sort,
                Length::Fixed(120.0),
                false,
            ),
            sort_header_cell(
                "Duration",
                TrackSortColumn::Duration,
                catalog.tracks_sort,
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
        right: 12.0 + theme::SCROLLBAR_GUTTER,
        bottom: 8.0,
        left: 12.0,
    })
    .width(Length::Fill)
    .style(theme::table_header_container);

    // Track rows with true viewport virtualization
    let mut tracks_col = column![].spacing(2);

    if catalog.is_loading_favorites && catalog.favorite_tracks.is_empty() {
        tracks_col = tracks_col.push(
            text("Loading favorite tracks...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else if filtered_tracks.is_empty() {
        tracks_col = tracks_col.push(
            text(if catalog.track_search_query.is_empty() {
                "No favorite tracks loaded."
            } else {
                "No tracks match your search."
            })
            .size(12)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        );
    } else {
        let total_tracks = filtered_tracks.len();
        let viewport_h = if catalog.tracks_viewport_height > 0.0 {
            catalog.tracks_viewport_height
        } else {
            800.0
        };

        let first_visible = (catalog.tracks_scroll_y / TRACK_ROW_STRIDE).floor() as usize;
        let visible_count = ((viewport_h / TRACK_ROW_STRIDE).ceil() as usize).max(1);

        // Virtualized slice with 3 buffer rows above and 5 buffer rows below
        let start_idx = first_visible.saturating_sub(3).min(total_tracks);
        let end_idx = (first_visible + visible_count + 5).min(total_tracks);

        let top_spacer = start_idx as f32 * TRACK_ROW_STRIDE;
        if top_spacer > 0.0 {
            tracks_col = tracks_col.push(vertical_space().height(Length::Fixed(top_spacer)));
        }

        let (title_w, artist_w, album_w) = catalog.calculate_track_column_widths();
        let is_dimmed = catalog.is_loading_favorites;
        let maybe_dim = |c: iced::Color| {
            if is_dimmed {
                theme::dim_color(c, 0.35)
            } else {
                c
            }
        };

        for (offset, track) in filtered_tracks[start_idx..end_idx].iter().enumerate() {
            let actual_idx = start_idx + offset;
            let track_id = track.id();
            let is_current = current_track_id == Some(track_id);
            let dur_str = format_duration_secs(track.duration());
            let display_title = theme::truncate_text(track.title(), title_w, 12.0);
            let display_artist = theme::truncate_text(track.artist_name(), artist_w, 11.0);
            let display_album = theme::truncate_text(track.album_title(), album_w, 11.0);
            let display_date = track.formatted_date_added();
            let track_obj = track.to_track();

            let artist_cell: Element<'a, Message> = if let Some(artist) = track.to_artist() {
                with_pointer(
                    button(
                        text(display_artist)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding(0)
                    .on_press_maybe((!is_dimmed).then_some(Message::SelectArtist(artist)))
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

            let album_cell: Element<'a, Message> = if let Some(ref album) = track_obj.album {
                let mut album_obj = album.clone();
                if album_obj.artist.is_none() {
                    album_obj.artist = track_obj.artist.clone();
                }
                if album_obj.artists.is_empty() {
                    album_obj.artists = track_obj.artists.clone();
                }
                with_pointer(
                    button(
                        text(display_album)
                            .size(11)
                            .font(theme::FONT_MONO)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding(0)
                    .on_press_maybe((!is_dimmed).then_some(Message::SelectAlbum(album_obj)))
                    .style(theme::table_link_button(maybe_dim(theme::COLOR_TEXT_MUTED))),
                )
            } else {
                text(display_album)
                    .size(11)
                    .font(theme::FONT_MONO)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .color(maybe_dim(theme::COLOR_TEXT_MUTED))
                    .into()
            };

            let is_liked = catalog.is_track_favorite(track_id);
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
                .on_press_maybe((!is_dimmed).then_some(Message::ToggleFavoriteTrack(track_id)))
                .style(theme::heart_button(is_liked)),
            );

            let is_saved = catalog.is_track_saved_for_later(track_id);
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
                    (!is_dimmed).then_some(Message::ToggleSaveTrackForLater(track_obj.clone())),
                )
                .style(theme::heart_button(is_saved)),
            );

            let actions_btn = row![tag_btn, heart_btn]
                .spacing(6)
                .align_y(Alignment::Center);

            let track_content = row![
                text(format!("{:02}", actual_idx + 1))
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
                .width(Length::FillPortion(4)),
                container(artist_cell)
                    .center_y(Length::Fixed(20.0))
                    .clip(true)
                    .width(Length::FillPortion(3)),
                container(album_cell)
                    .center_y(Length::Fixed(20.0))
                    .clip(true)
                    .width(Length::FillPortion(3)),
                container(
                    text(display_date)
                        .size(11)
                        .font(theme::FONT_MONO)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(maybe_dim(theme::COLOR_TEXT_MUTED)),
                )
                .center_y(Length::Fixed(20.0))
                .clip(true)
                .width(Length::Fixed(120.0)),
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
            .height(Length::Fixed(TRACK_ROW_STRIDE))
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 0.0,
                left: 12.0,
            })
            .on_press_maybe((!is_dimmed).then(|| Message::PlayTrack(track_obj)))
            .style(theme::track_row_button(is_current));

            tracks_col = tracks_col.push(row_btn);
        }

        let bottom_spacer = (total_tracks.saturating_sub(end_idx)) as f32 * TRACK_ROW_STRIDE;
        if bottom_spacer > 0.0 {
            tracks_col = tracks_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
        }

        if catalog.is_loading_more_tracks && catalog.has_more_tracks() {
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
    }

    let scroll_tracks = scrollable(tracks_col)
        .id(scrollable::Id::new(TRACKS_SCROLLABLE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::TracksScrolled);

    let mut main_content = column![toolbar, table_header, scroll_tracks]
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

pub use view_tracks_table as view_favorites;
