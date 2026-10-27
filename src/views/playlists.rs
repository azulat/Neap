//! Playlists and Folders collection view component.

use api::{format_duration_secs, Folder, Playlist, PlaylistItem, Track};
use iced::widget::{
    button, column, container, horizontal_space, image, row, scrollable, stack, text, text_input,
    vertical_space,
};
use iced::{Alignment, Element, Length, Padding};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{CatalogState, PlaylistSortColumn, SortDirection, TrackSortColumn};
use crate::theme;
use crate::views::cards;
use crate::views::dropdown;

pub const PLAYLISTS_SCROLLABLE_ID: &str = "playlists_scrollable";

/// Root view dispatcher for the Playlists collection tab.
pub fn view_playlists<'a>(
    catalog: &'a CatalogState,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    if let Some(ref playlist) = catalog.selected_playlist {
        view_playlist_detail(catalog, playlist, current_track_id)
    } else if let Some(ref folder) = catalog.selected_folder {
        view_folder_detail(catalog, folder)
    } else {
        view_playlist_grid(catalog)
    }
}

/// Render the toolbar with Search, Sort by dropdown, and + New button.
fn view_playlist_toolbar<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let mut search_row = row![].spacing(6).align_y(Alignment::Center);

    let search_input = text_input(
        "Search playlists and folders...",
        &catalog.playlist_search_query,
    )
    .on_input(Message::PlaylistSearchInputChanged)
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

    if !catalog.playlist_search_query.is_empty() {
        let clear_btn = with_pointer(
            button(text("✕").size(10).font(theme::FONT_MONO))
                .padding(Padding {
                    top: 4.0,
                    right: 6.0,
                    bottom: 4.0,
                    left: 6.0,
                })
                .on_press(Message::ClearPlaylistSearch)
                .style(theme::clear_search_button),
        );
        search_row = search_row.push(clear_btn);
    }

    let search_container = container(search_row).width(Length::Fixed(310.0));

    let (col, dir) = catalog.playlists_sort;
    let sort_section = dropdown::view_sort_dropdown_trigger(
        col,
        dir,
        &PlaylistSortColumn::OPTIONS,
        catalog.is_playlist_sort_menu_open,
        Message::TogglePlaylistSortMenu,
    );

    let new_btn = dropdown::view_new_button(catalog.is_new_menu_open, Message::ToggleNewMenu);

    row![search_container, sort_section, horizontal_space(), new_btn]
        .spacing(24)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into()
}

/// Render the responsive grid of playlists and folders.
pub fn view_playlist_grid<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let card_height = cover_size + cards::COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;
    let row_stride = card_height + 16.0;

    let items = catalog.display_playlists();
    let is_search_active = !catalog.playlist_search_query.trim().is_empty();

    let mut content_col = column![].spacing(16);

    if catalog.is_loading_playlists && catalog.collection_playlists.is_empty() {
        content_col = content_col.push(
            text("Loading playlists...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else if items.is_empty() {
        let empty_msg = if is_search_active {
            format!(
                "No playlists or folders matching \"{}\" found.",
                catalog.playlist_search_query.trim()
            )
        } else {
            "No playlists found in your collection.".to_string()
        };
        content_col = content_col.push(
            text(empty_msg)
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else {
        let total_items = items.len();
        let total_rows = total_items.div_ceil(cols);
        let viewport_h = if catalog.playlists_viewport_height > 0.0 {
            catalog.playlists_viewport_height
        } else {
            800.0
        };

        let first_visible_row = (catalog.playlists_scroll_y / row_stride).floor() as usize;
        let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);

        let start_row = first_visible_row.saturating_sub(1).min(total_rows);
        let end_row = (first_visible_row + visible_rows + 2).min(total_rows);

        let top_spacer = start_row as f32 * row_stride;
        if top_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(top_spacer)));
        }

        for row_idx in start_row..end_row {
            let chunk_start = row_idx * cols;
            let chunk_end = ((row_idx + 1) * cols).min(total_items);
            let chunk = &items[chunk_start..chunk_end];

            let mut item_row = row![].spacing(16).align_y(Alignment::Start);

            for item in chunk {
                match item {
                    PlaylistItem::Folder(folder) => {
                        let card_btn = cards::view_folder_card(folder, card_width, cover_size);
                        item_row = item_row.push(card_btn);
                    }
                    PlaylistItem::Playlist(playlist) => {
                        let cover_handle = catalog.playlist_covers.get(&playlist.uuid);
                        let is_hovered =
                            catalog.hovered_playlist_id.as_deref() == Some(playlist.uuid.as_str());
                        let card_btn = cards::view_playlist_card(
                            playlist,
                            cover_handle,
                            is_hovered,
                            card_width,
                            cover_size,
                        );
                        item_row = item_row.push(card_btn);
                    }
                }
            }

            let rendered_count = chunk.len();
            if rendered_count < cols {
                for _ in rendered_count..cols {
                    item_row = item_row.push(
                        container(horizontal_space())
                            .width(Length::Fixed(card_width))
                            .height(Length::Fixed(card_height)),
                    );
                }
            }

            content_col = content_col.push(item_row);
        }

        let bottom_spacer = (total_rows.saturating_sub(end_row)) as f32 * row_stride;
        if bottom_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
        }
    }

    let toolbar = view_playlist_toolbar(catalog);

    let scroll_view = scrollable(content_col)
        .id(iced::widget::scrollable::Id::new(PLAYLISTS_SCROLLABLE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::PlaylistsScrolled);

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

    let mut layers: Vec<Element<'a, Message>> = vec![main_view.into()];

    if catalog.is_playlist_sort_menu_open {
        let (col, dir) = catalog.playlists_sort;
        let sort_layer = dropdown::view_sort_menu_layer(
            col,
            dir,
            &PlaylistSortColumn::OPTIONS,
            398.0,
            38.0,
            Message::ClosePlaylistSortMenu,
            Message::SelectPlaylistSort,
        );
        layers.push(sort_layer);
    }

    if catalog.is_new_menu_open {
        let new_layer = dropdown::view_new_menu_layer(
            38.0,
            Message::CloseNewMenu,
            Message::PromptCreatePlaylist,
            Message::PromptCreateFolder,
        );
        layers.push(new_layer);
    }

    if catalog.is_create_playlist_modal_open {
        layers.push(view_create_playlist_modal(catalog));
    }

    if catalog.is_create_folder_modal_open {
        layers.push(view_create_folder_modal(catalog));
    }

    if layers.len() == 1 {
        layers.pop().unwrap()
    } else {
        stack(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

/// Dedicated view for a selected folder, showing contained playlists in card format.
pub fn view_folder_detail<'a>(
    catalog: &'a CatalogState,
    folder: &'a Folder,
) -> Element<'a, Message> {
    let (cols, card_width, cover_size) = catalog.calculate_album_grid_layout();
    let card_height = cover_size + cards::COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;
    let row_stride = card_height + 16.0;

    let items = catalog.display_folder_playlists();

    let header_row = row![
        icons::icon(icons::ICON_FOLDER, 24.0, theme::COLOR_ACCENT_TEAL),
        column![
            text(&folder.name)
                .size(22)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_PRIMARY),
            text(format!("{} playlists", folder.total_number_of_items))
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        ]
        .spacing(2),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let mut content_col = column![].spacing(16);

    if catalog.is_loading_folder_items && catalog.folder_items.is_empty() {
        content_col = content_col.push(
            text("Loading folder items...")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else if items.is_empty() {
        content_col = content_col.push(
            text("This folder is empty.")
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        );
    } else {
        let total_items = items.len();
        let total_rows = total_items.div_ceil(cols);
        let viewport_h = if catalog.playlists_viewport_height > 0.0 {
            catalog.playlists_viewport_height
        } else {
            800.0
        };

        let first_visible_row = (catalog.playlists_scroll_y / row_stride).floor() as usize;
        let visible_rows = ((viewport_h / row_stride).ceil() as usize).max(1);

        let start_row = first_visible_row.saturating_sub(1).min(total_rows);
        let end_row = (first_visible_row + visible_rows + 2).min(total_rows);

        let top_spacer = start_row as f32 * row_stride;
        if top_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(top_spacer)));
        }

        for row_idx in start_row..end_row {
            let chunk_start = row_idx * cols;
            let chunk_end = ((row_idx + 1) * cols).min(total_items);
            let chunk = &items[chunk_start..chunk_end];

            let mut item_row = row![].spacing(16).align_y(Alignment::Start);

            for item in chunk {
                match item {
                    PlaylistItem::Folder(f) => {
                        let card_btn = cards::view_folder_card(f, card_width, cover_size);
                        item_row = item_row.push(card_btn);
                    }
                    PlaylistItem::Playlist(playlist) => {
                        let cover_handle = catalog.playlist_covers.get(&playlist.uuid);
                        let is_hovered =
                            catalog.hovered_playlist_id.as_deref() == Some(playlist.uuid.as_str());
                        let card_btn = cards::view_playlist_card(
                            playlist,
                            cover_handle,
                            is_hovered,
                            card_width,
                            cover_size,
                        );
                        item_row = item_row.push(card_btn);
                    }
                }
            }

            let rendered_count = chunk.len();
            if rendered_count < cols {
                for _ in rendered_count..cols {
                    item_row = item_row.push(
                        container(horizontal_space())
                            .width(Length::Fixed(card_width))
                            .height(Length::Fixed(card_height)),
                    );
                }
            }

            content_col = content_col.push(item_row);
        }

        let bottom_spacer = (total_rows.saturating_sub(end_row)) as f32 * row_stride;
        if bottom_spacer > 0.0 {
            content_col = content_col.push(vertical_space().height(Length::Fixed(bottom_spacer)));
        }
    }

    let scroll_view = scrollable(content_col)
        .id(iced::widget::scrollable::Id::new(PLAYLISTS_SCROLLABLE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::PlaylistsScrolled);

    let main_view = column![header_row, scroll_view]
        .spacing(16)
        .width(Length::Fill)
        .height(Length::Fill);

    container(main_view)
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

/// Render the playlist detail view (cover art, metadata, Play/Shuffle actions, and tracks table).
pub fn view_playlist_detail<'a>(
    catalog: &'a CatalogState,
    playlist: &'a Playlist,
    current_track_id: Option<u64>,
) -> Element<'a, Message> {
    let (title_w, artist_w, album_w) = catalog.calculate_track_column_widths();

    let cover_element: Element<'a, Message> =
        if let Some(handle) = catalog.playlist_covers.get(&playlist.uuid) {
            image(handle.clone())
                .width(Length::Fixed(240.0))
                .height(Length::Fixed(240.0))
                .into()
        } else {
            container(icons::icon(
                icons::ICON_PLAYLIST,
                64.0,
                theme::COLOR_TEXT_DISABLED,
            ))
            .width(Length::Fixed(240.0))
            .height(Length::Fixed(240.0))
            .center_x(Length::Fixed(240.0))
            .center_y(Length::Fixed(240.0))
            .style(theme::cover_placeholder)
            .into()
        };

    let play_all_btn = with_pointer(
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
        .on_press(Message::PlayPlaylist(playlist.clone()))
        .style(theme::primary_button),
    );

    let shuffle_btn = with_pointer(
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
        .on_press(Message::ShufflePlaylist(playlist.clone()))
        .style(theme::secondary_button),
    );

    let action_row = row![play_all_btn, shuffle_btn]
        .spacing(8)
        .align_y(Alignment::Center);

    let mut metadata_col = column![].spacing(6);

    metadata_col = metadata_col.push(
        text("PLAYLIST")
            .size(10)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_ACCENT_TEAL),
    );

    metadata_col = metadata_col.push(
        text(&playlist.title)
            .size(24)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
    );

    metadata_col = metadata_col.push(
        text(format!("Created by {}", playlist.creator_name()))
            .size(12)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
    );

    let track_count = playlist
        .number_of_tracks
        .unwrap_or(catalog.playlist_tracks.len() as u32);
    let duration_str = playlist
        .duration
        .map(format_duration_secs)
        .unwrap_or_else(|| {
            let total_dur: u64 = catalog.playlist_tracks.iter().map(|t| t.duration).sum();
            format_duration_secs(total_dur)
        });

    metadata_col = metadata_col.push(
        text(format!("{track_count} tracks • {duration_str}"))
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
    );

    if let Some(ref desc) = playlist.description {
        if !desc.trim().is_empty() {
            metadata_col = metadata_col.push(
                text(desc.trim())
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            );
        }
    }

    metadata_col = metadata_col.push(vertical_space().height(Length::Fixed(8.0)));
    metadata_col = metadata_col.push(action_row);

    let hero_row = row![
        cover_element,
        container(metadata_col).padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 20.0,
        })
    ]
    .spacing(8)
    .align_y(Alignment::Start);

    let tracks = catalog.display_playlist_tracks();

    let tracks_table_header = row![
        container(
            text("#")
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED)
        )
        .width(Length::Fixed(32.0)),
        container(sort_table_header_cell(
            "Title",
            TrackSortColumn::Title,
            catalog.playlist_tracks_sort,
            false,
        ))
        .width(Length::FillPortion(4)),
        container(sort_table_header_cell(
            "Artist",
            TrackSortColumn::Artist,
            catalog.playlist_tracks_sort,
            false,
        ))
        .width(Length::FillPortion(3)),
        container(sort_table_header_cell(
            "Album",
            TrackSortColumn::Album,
            catalog.playlist_tracks_sort,
            false,
        ))
        .width(Length::FillPortion(3)),
        container(sort_table_header_cell(
            "Duration",
            TrackSortColumn::Duration,
            catalog.playlist_tracks_sort,
            true,
        ))
        .width(Length::Fixed(50.0)),
    ]
    .padding(Padding {
        top: 6.0,
        right: 16.0,
        bottom: 6.0,
        left: 16.0,
    })
    .spacing(12)
    .align_y(Alignment::Center);

    let mut tracks_col = column![tracks_table_header].spacing(2);

    if catalog.is_loading_playlist_tracks && catalog.playlist_tracks.is_empty() {
        tracks_col = tracks_col.push(
            container(
                text("Loading playlist tracks...")
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(16),
        );
    } else if tracks.is_empty() {
        tracks_col = tracks_col.push(
            container(
                text("No tracks found in this playlist.")
                    .size(12)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .padding(16),
        );
    } else {
        for (idx, track) in tracks.iter().enumerate() {
            let is_current = current_track_id == Some(track.id);
            let row_btn =
                view_playlist_track_row(idx + 1, track, is_current, title_w, artist_w, album_w);
            tracks_col = tracks_col.push(row_btn);
        }
    }

    let detail_scroll = scrollable(
        column![
            hero_row,
            vertical_space().height(Length::Fixed(16.0)),
            tracks_col
        ]
        .spacing(8),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .direction(theme::slick_scrollable_direction())
    .style(theme::slick_scrollable);

    container(
        column![detail_scroll]
            .width(Length::Fill)
            .height(Length::Fill),
    )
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

fn sort_table_header_cell<'a>(
    label: &'static str,
    col: TrackSortColumn,
    current_sort: Option<(TrackSortColumn, SortDirection)>,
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

    let mut row_content = row![label_text].spacing(4).align_y(Alignment::Center);

    if let Some(dir) = sort_dir {
        let arrow = match dir {
            SortDirection::Ascending => "▲",
            SortDirection::Descending => "▼",
        };
        row_content = row_content.push(
            text(arrow)
                .size(9)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_ACCENT_TEAL),
        );
    }

    let cell_content = container(row_content)
        .width(Length::Fill)
        .align_x(if align_end {
            Alignment::End
        } else {
            Alignment::Start
        });

    with_pointer(
        button(cell_content)
            .padding(0)
            .on_press(Message::SortPlaylistTracks(col))
            .style(theme::table_header_button(is_active)),
    )
}

fn view_playlist_track_row<'a>(
    track_num: usize,
    track: &'a Track,
    is_current: bool,
    title_w: f32,
    artist_w: f32,
    album_w: f32,
) -> Element<'a, Message> {
    let num_text = text(format!("{track_num:02}"))
        .size(11)
        .font(theme::FONT_MONO)
        .color(if is_current {
            theme::COLOR_ACCENT_TEAL
        } else {
            theme::COLOR_TEXT_MUTED
        });

    let title_text = text(theme::truncate_text(&track.title, title_w, 12.0))
        .size(12)
        .font(theme::FONT_MONO)
        .color(if is_current {
            theme::COLOR_ACCENT_TEAL
        } else {
            theme::COLOR_TEXT_PRIMARY
        });

    let artist_text = text(theme::truncate_text(track.artist_name(), artist_w, 11.0))
        .size(11)
        .font(theme::FONT_MONO)
        .color(theme::COLOR_TEXT_MUTED);

    let album_text = text(theme::truncate_text(track.album_title(), album_w, 11.0))
        .size(11)
        .font(theme::FONT_MONO)
        .color(theme::COLOR_TEXT_MUTED);

    let duration_text = text(format_duration_secs(track.duration))
        .size(11)
        .font(theme::FONT_MONO)
        .color(theme::COLOR_TEXT_MUTED);

    let row_content = row![
        container(num_text)
            .width(Length::Fixed(32.0))
            .center_y(Length::Fixed(20.0)),
        container(title_text)
            .width(Length::FillPortion(4))
            .center_y(Length::Fixed(20.0))
            .clip(true),
        container(artist_text)
            .width(Length::FillPortion(3))
            .center_y(Length::Fixed(20.0))
            .clip(true),
        container(album_text)
            .width(Length::FillPortion(3))
            .center_y(Length::Fixed(20.0))
            .clip(true),
        container(duration_text)
            .width(Length::Fixed(50.0))
            .align_x(Alignment::End)
            .center_y(Length::Fixed(20.0)),
    ]
    .padding(Padding {
        top: 0.0,
        right: 16.0,
        bottom: 0.0,
        left: 16.0,
    })
    .spacing(12)
    .align_y(Alignment::Center);

    let track_clone = track.clone();
    with_pointer(
        button(
            container(row_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(38.0))
        .padding(0)
        .on_press(Message::PlayTrack(track_clone))
        .style(theme::track_row_button(is_current)),
    )
}

/// Helper to construct a transparent dismiss button covering available space.
fn view_dismiss_area<'a>(on_close: Message) -> Element<'a, Message> {
    button(
        container(horizontal_space())
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(0)
    .on_press(on_close)
    .style(theme::transparent_backdrop_button)
    .into()
}

/// Wrap a modal dialog box with dismiss-on-outside-click geometry and dimmed backdrop.
///
/// Clicking anywhere outside `modal_box` triggers `on_close`, while clicking inside
/// `modal_box` (inputs, labels, padding, or empty space) will never dismiss the modal.
fn view_modal_overlay<'a>(
    modal_box: Element<'a, Message>,
    modal_width: f32,
    on_close: Message,
) -> Element<'a, Message> {
    let dim_backdrop = container(horizontal_space())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::modal_dim_backdrop);

    let top_dismiss = view_dismiss_area(on_close.clone());
    let bottom_dismiss = view_dismiss_area(on_close.clone());
    let left_dismiss = view_dismiss_area(on_close.clone());
    let right_dismiss = view_dismiss_area(on_close);

    let center_col = column![top_dismiss, modal_box, bottom_dismiss]
        .width(Length::Fixed(modal_width))
        .height(Length::Fill)
        .spacing(0);

    let modal_interactive_layer = row![left_dismiss, center_col, right_dismiss]
        .width(Length::Fill)
        .height(Length::Fill)
        .spacing(0);

    stack![dim_backdrop, modal_interactive_layer].into()
}

/// Modal dialog for creating a new playlist.
fn view_create_playlist_modal<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let modal_header = row![
        icons::icon(icons::ICON_PLAYLIST_ADD, 16.0, theme::COLOR_ACCENT_TEAL),
        text("NEW PLAYLIST")
            .size(13)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let title_input = column![
        text("TITLE")
            .size(10)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        text_input("Enter playlist title...", &catalog.new_playlist_title)
            .on_input(Message::NewPlaylistTitleChanged)
            .padding(8)
            .size(11)
            .font(theme::FONT_MONO)
            .style(theme::technical_text_input),
    ]
    .spacing(4);

    let desc_input = column![
        text("DESCRIPTION (OPTIONAL)")
            .size(10)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        text_input(
            "Enter playlist description...",
            &catalog.new_playlist_description,
        )
        .on_input(Message::NewPlaylistDescriptionChanged)
        .padding(8)
        .size(11)
        .font(theme::FONT_MONO)
        .style(theme::technical_text_input),
    ]
    .spacing(4);

    let cancel_btn = with_pointer(
        button(text("Cancel").size(11).font(theme::FONT_MONO))
            .padding(Padding {
                top: 6.0,
                right: 14.0,
                bottom: 6.0,
                left: 14.0,
            })
            .on_press(Message::CloseCreateModal)
            .style(theme::secondary_button),
    );

    let is_title_valid = !catalog.new_playlist_title.trim().is_empty();
    let mut create_btn = button(
        text("Create")
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_BG_BASE),
    )
    .padding(Padding {
        top: 6.0,
        right: 14.0,
        bottom: 6.0,
        left: 14.0,
    })
    .style(theme::primary_button);

    if is_title_valid {
        create_btn = create_btn.on_press(Message::CreatePlaylistSubmitted);
    }

    let actions = row![cancel_btn, horizontal_space(), with_pointer(create_btn)]
        .spacing(12)
        .align_y(Alignment::Center);

    let modal_box = container(
        column![
            modal_header,
            vertical_space().height(Length::Fixed(8.0)),
            title_input,
            desc_input,
            vertical_space().height(Length::Fixed(12.0)),
            actions,
        ]
        .spacing(12)
        .width(Length::Fixed(400.0)),
    )
    .padding(20)
    .style(theme::sort_menu_container);

    view_modal_overlay(modal_box.into(), 400.0, Message::CloseCreateModal)
}

/// Modal dialog for creating a new folder.
fn view_create_folder_modal<'a>(catalog: &'a CatalogState) -> Element<'a, Message> {
    let modal_header = row![
        icons::icon(icons::ICON_FOLDER_ADD, 16.0, theme::COLOR_ACCENT_TEAL),
        text("NEW FOLDER")
            .size(13)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_PRIMARY),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let name_input = column![
        text("FOLDER NAME")
            .size(10)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_MUTED),
        text_input("Enter folder name...", &catalog.new_folder_name)
            .on_input(Message::NewFolderNameChanged)
            .padding(8)
            .size(11)
            .font(theme::FONT_MONO)
            .style(theme::technical_text_input),
    ]
    .spacing(4);

    let cancel_btn = with_pointer(
        button(text("Cancel").size(11).font(theme::FONT_MONO))
            .padding(Padding {
                top: 6.0,
                right: 14.0,
                bottom: 6.0,
                left: 14.0,
            })
            .on_press(Message::CloseCreateModal)
            .style(theme::secondary_button),
    );

    let is_name_valid = !catalog.new_folder_name.trim().is_empty();
    let mut create_btn = button(
        text("Create")
            .size(11)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_BG_BASE),
    )
    .padding(Padding {
        top: 6.0,
        right: 14.0,
        bottom: 6.0,
        left: 14.0,
    })
    .style(theme::primary_button);

    if is_name_valid {
        create_btn = create_btn.on_press(Message::CreateFolderSubmitted);
    }

    let actions = row![cancel_btn, horizontal_space(), with_pointer(create_btn)]
        .spacing(12)
        .align_y(Alignment::Center);

    let modal_box = container(
        column![
            modal_header,
            vertical_space().height(Length::Fixed(8.0)),
            name_input,
            vertical_space().height(Length::Fixed(12.0)),
            actions,
        ]
        .spacing(12)
        .width(Length::Fixed(360.0)),
    )
    .padding(20)
    .style(theme::sort_menu_container);

    view_modal_overlay(modal_box.into(), 360.0, Message::CloseCreateModal)
}
