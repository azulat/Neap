//! Reusable card components for albums and discography releases.

use iced::widget::{
    button, column, container, horizontal_space, image, row, stack, text, vertical_space,
};
use iced::{Alignment, Element, Length};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::DisplayAlbum;
use crate::theme;
use api::Album;

pub const COLLECTION_ALBUM_CARD_EXTRA_HEIGHT: f32 = 84.0;
pub const DISCOGRAPHY_ALBUM_CARD_EXTRA_HEIGHT: f32 = 64.0;

/// Reusable cover art container with fallback placeholder icon.
fn album_cover_element<'a>(
    cover_handle: Option<&'a iced::widget::image::Handle>,
    cover_size: f32,
    is_dimmed: bool,
) -> Element<'a, Message> {
    if let Some(handle) = cover_handle {
        let img = image(handle.clone())
            .width(Length::Fixed(cover_size))
            .height(Length::Fixed(cover_size))
            .content_fit(iced::ContentFit::Cover);

        if is_dimmed {
            let dim_overlay = container(horizontal_space())
                .width(Length::Fixed(cover_size))
                .height(Length::Fixed(cover_size))
                .style(|_theme| container::Style {
                    background: Some(iced::Background::Color(iced::Color::from_rgba(
                        0.0, 0.0, 0.0, 0.65,
                    ))),
                    ..Default::default()
                });

            container(stack![img, dim_overlay])
                .width(Length::Fixed(cover_size))
                .height(Length::Fixed(cover_size))
                .style(theme::cover_placeholder_dimmed)
                .into()
        } else {
            container(img)
                .width(Length::Fixed(cover_size))
                .height(Length::Fixed(cover_size))
                .style(theme::cover_placeholder)
                .into()
        }
    } else {
        container(icons::icon(
            icons::ICON_ALBUM,
            cover_size * 0.35,
            if is_dimmed {
                theme::dim_color(theme::COLOR_TEXT_MUTED, 0.35)
            } else {
                theme::COLOR_TEXT_MUTED
            },
        ))
        .width(Length::Fixed(cover_size))
        .height(Length::Fixed(cover_size))
        .center_x(Length::Fixed(cover_size))
        .center_y(Length::Fixed(cover_size))
        .style(if is_dimmed {
            theme::cover_placeholder_dimmed
        } else {
            theme::cover_placeholder
        })
        .into()
    }
}

/// Reusable heart like toggle button for album cards.
fn album_heart_button<'a>(album_id: u64, is_liked: bool, is_dimmed: bool) -> Element<'a, Message> {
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
    let icon_color = if is_dimmed {
        theme::dim_color(heart_icon_color, 0.35)
    } else {
        heart_icon_color
    };

    let btn = button(
        container(icons::icon(heart_icon_str, 13.0, icon_color))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .width(Length::Fixed(20.0))
    .height(Length::Fixed(18.0))
    .padding(0)
    .on_press_maybe((!is_dimmed).then_some(Message::ToggleFavoriteAlbum(album_id)))
    .style(theme::heart_button(is_liked));

    if is_dimmed {
        btn.into()
    } else {
        with_pointer(btn)
    }
}

/// Card component for the Collection > Albums grid view.
/// Displays: Cover Art, Title + Heart Like Button, Artist Name, and Release Year.
pub fn view_collection_album_card<'a>(
    album: DisplayAlbum<'a>,
    cover_handle: Option<&'a iced::widget::image::Handle>,
    is_liked: bool,
    card_width: f32,
    cover_size: f32,
    is_dimmed: bool,
) -> Element<'a, Message> {
    let cover_element = album_cover_element(cover_handle, cover_size, is_dimmed);
    let title_max_w = (card_width - 46.0).max(40.0);
    let text_max_w = card_width - 20.0;
    let display_title = theme::truncate_text(album.title(), title_max_w, 13.0);
    let display_artist = theme::truncate_text(&album.artists_display(), text_max_w, 11.0);

    let maybe_dim = |c: iced::Color| {
        if is_dimmed {
            theme::dim_color(c, 0.35)
        } else {
            c
        }
    };

    let heart_btn = album_heart_button(album.id(), is_liked, is_dimmed);

    let title_row = row![
        container(
            text(display_title)
                .size(13)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(maybe_dim(theme::COLOR_TEXT_PRIMARY))
        )
        .height(Length::Fixed(18.0))
        .center_y(Length::Fixed(18.0))
        .clip(true)
        .width(Length::Fill),
        container(heart_btn)
            .width(Length::Fixed(20.0))
            .height(Length::Fixed(18.0))
            .center_x(Length::Fixed(20.0))
            .center_y(Length::Fixed(18.0)),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let card_content = column![
        cover_element,
        vertical_space().height(8),
        title_row,
        container(
            text(display_artist)
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(maybe_dim(theme::COLOR_TEXT_SECONDARY))
        )
        .height(Length::Fixed(16.0))
        .clip(true)
        .width(Length::Fill),
        container(
            text(album.release_year().to_string())
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(maybe_dim(theme::COLOR_TEXT_MUTED))
        )
        .height(Length::Fixed(16.0))
        .clip(true)
        .width(Length::Fill),
    ]
    .spacing(2)
    .width(Length::Fill);

    let card_height = cover_size + COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;

    let card_btn = button(card_content)
        .width(Length::Fixed(card_width))
        .height(Length::Fixed(card_height))
        .padding(10)
        .on_press_maybe((!is_dimmed).then_some(Message::SelectAlbum(album.to_album())))
        .style(theme::album_card_button);

    if is_dimmed {
        card_btn.into()
    } else {
        with_pointer(card_btn)
    }
}

/// Card component for an artist's discography grid in ArtistDetail view.
/// Displays: Cover Art, Title + Heart Like Button, and Release Year (omits redundant artist name).
pub fn view_discography_album_card<'a>(
    album: &'a Album,
    cover_handle: Option<&'a iced::widget::image::Handle>,
    is_liked: bool,
    card_width: f32,
    cover_size: f32,
) -> Element<'a, Message> {
    let cover_element = album_cover_element(cover_handle, cover_size, false);
    let title_max_w = (card_width - 46.0).max(40.0);
    let display_title = theme::truncate_text(&album.title, title_max_w, 13.0);

    let heart_btn = album_heart_button(album.id, is_liked, false);

    let title_row = row![
        container(
            text(display_title)
                .size(13)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_PRIMARY)
        )
        .height(Length::Fixed(18.0))
        .center_y(Length::Fixed(18.0))
        .clip(true)
        .width(Length::Fill),
        container(heart_btn)
            .width(Length::Fixed(20.0))
            .height(Length::Fixed(18.0))
            .center_x(Length::Fixed(20.0))
            .center_y(Length::Fixed(18.0)),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .width(Length::Fill);

    let card_content = column![
        cover_element,
        vertical_space().height(8),
        title_row,
        container(
            text(album.release_year())
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_MUTED)
        )
        .height(Length::Fixed(16.0))
        .clip(true)
        .width(Length::Fill),
    ]
    .spacing(2)
    .width(Length::Fill);

    let card_height = cover_size + DISCOGRAPHY_ALBUM_CARD_EXTRA_HEIGHT;

    with_pointer(
        button(card_content)
            .width(Length::Fixed(card_width))
            .height(Length::Fixed(card_height))
            .padding(10)
            .on_press(Message::SelectAlbum(album.clone()))
            .style(theme::album_card_button),
    )
}

/// Card component for a Playlist.
/// Displays: Cover Art (or fallback), Hover Play Button, Title, Creator, and Track Count.
pub fn view_playlist_card<'a>(
    playlist: &'a api::Playlist,
    cover_handle: Option<&'a iced::widget::image::Handle>,
    is_hovered: bool,
    card_width: f32,
    cover_size: f32,
) -> Element<'a, Message> {
    let base_cover: Element<'a, Message> = if let Some(handle) = cover_handle {
        let img = image(handle.clone())
            .width(Length::Fixed(cover_size))
            .height(Length::Fixed(cover_size))
            .content_fit(iced::ContentFit::Cover);
        container(img)
            .width(Length::Fixed(cover_size))
            .height(Length::Fixed(cover_size))
            .style(theme::cover_placeholder)
            .into()
    } else {
        container(icons::icon(
            icons::ICON_PLAYLIST,
            cover_size * 0.35,
            theme::COLOR_TEXT_MUTED,
        ))
        .width(Length::Fixed(cover_size))
        .height(Length::Fixed(cover_size))
        .center_x(Length::Fixed(cover_size))
        .center_y(Length::Fixed(cover_size))
        .style(theme::cover_placeholder)
        .into()
    };

    let cover_element: Element<'a, Message> = if is_hovered {
        let play_btn = with_pointer(
            button(
                container(icons::icon(icons::ICON_PLAY, 16.0, iced::Color::BLACK))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(36.0))
            .padding(0)
            .on_press(Message::PlayPlaylist(playlist.clone()))
            .style(theme::card_quick_play_button),
        );

        let play_overlay = container(
            row![
                horizontal_space(),
                column![vertical_space(), play_btn].align_x(Alignment::End),
            ]
            .width(Length::Fixed(cover_size))
            .height(Length::Fixed(cover_size))
            .padding(8),
        )
        .width(Length::Fixed(cover_size))
        .height(Length::Fixed(cover_size));

        stack![base_cover, play_overlay].into()
    } else {
        base_cover
    };

    let title_max_w = (card_width - 20.0).max(40.0);
    let display_title = theme::truncate_text(&playlist.title, title_max_w, 13.0);
    let display_creator = theme::truncate_text(playlist.creator_name(), title_max_w, 11.0);
    let track_count_str = format!("{} tracks", playlist.number_of_tracks.unwrap_or(0));

    let card_content = column![
        cover_element,
        vertical_space().height(8),
        container(
            text(display_title)
                .size(13)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_PRIMARY)
        )
        .height(Length::Fixed(18.0))
        .center_y(Length::Fixed(18.0))
        .clip(true)
        .width(Length::Fill),
        container(
            text(display_creator)
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_SECONDARY)
        )
        .height(Length::Fixed(16.0))
        .clip(true)
        .width(Length::Fill),
        container(
            text(track_count_str)
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_MUTED)
        )
        .height(Length::Fixed(16.0))
        .clip(true)
        .width(Length::Fill),
    ]
    .spacing(2)
    .width(Length::Fill);

    let card_height = cover_size + COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;

    let card_btn = with_pointer(
        button(card_content)
            .width(Length::Fixed(card_width))
            .height(Length::Fixed(card_height))
            .padding(10)
            .on_press(Message::SelectPlaylist(playlist.clone()))
            .style(theme::album_card_button),
    );

    let uuid_clone = playlist.uuid.clone();
    iced::widget::mouse_area(card_btn)
        .on_enter(Message::PlaylistCardHovered(Some(uuid_clone)))
        .on_exit(Message::PlaylistCardHovered(None))
        .into()
}

/// Card component for a Folder.
/// Displays: Folder Icon, Folder Name, and Count of Included Playlists.
pub fn view_folder_card<'a>(
    folder: &'a api::Folder,
    card_width: f32,
    cover_size: f32,
) -> Element<'a, Message> {
    let folder_cover = container(icons::icon(
        icons::ICON_FOLDER,
        cover_size * 0.38,
        theme::COLOR_ACCENT_TEAL,
    ))
    .width(Length::Fixed(cover_size))
    .height(Length::Fixed(cover_size))
    .center_x(Length::Fixed(cover_size))
    .center_y(Length::Fixed(cover_size))
    .style(theme::cover_placeholder);

    let title_max_w = (card_width - 20.0).max(40.0);
    let display_title = theme::truncate_text(&folder.name, title_max_w, 13.0);
    let count = folder.total_number_of_items;
    let count_str = format!("{count} playlist{}", if count == 1 { "" } else { "s" });

    let card_content = column![
        folder_cover,
        vertical_space().height(8),
        container(
            text(display_title)
                .size(13)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_PRIMARY)
        )
        .height(Length::Fixed(18.0))
        .center_y(Length::Fixed(18.0))
        .clip(true)
        .width(Length::Fill),
        container(
            text(count_str)
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_MUTED)
        )
        .height(Length::Fixed(16.0))
        .clip(true)
        .width(Length::Fill),
        container(horizontal_space())
            .height(Length::Fixed(16.0))
            .width(Length::Fill),
    ]
    .spacing(2)
    .width(Length::Fill);

    let card_height = cover_size + COLLECTION_ALBUM_CARD_EXTRA_HEIGHT;

    with_pointer(
        button(card_content)
            .width(Length::Fixed(card_width))
            .height(Length::Fixed(card_height))
            .padding(10)
            .on_press(Message::SelectFolder(folder.clone()))
            .style(theme::album_card_button),
    )
}
