//! Context menu components for track rows and playback bar actions.
//!
//! Provides:
//! - [`TrackContextMenuArea`] (right-click trigger for table rows)
//! - [`PlaybackMenuButtonArea`] (left-click anchor trigger for the playback bar `...` button)
//! - [`view_track_context_menu`] (shared brutalist menu with optional `Play next`)
//! - [`view_add_to_playlist_submenu`] (`Create new playlist`, top 8 recent playlists, `Show all playlists`)

use api::{Album, Track};
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::widget::{button, column, container, mouse_area, row, text};
use iced::{Alignment, Element, Event, Length, Padding, Point, Rectangle, Size, Vector};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::catalog::{ContextMenuTarget, PlaylistAddTarget, TrackContextMenuState};
use crate::state::CatalogState;
use crate::theme;

pub const MAX_SUBMENU_PLAYLISTS: usize = 8;
const MENU_PADDING: f32 = 4.0;
const MENU_ITEM_HEIGHT: f32 = 28.0;
const MENU_ITEM_SPACING: f32 = 2.0;

/// Returns the vertical pixel offset from the top of `view_track_context_menu`
/// to the top of the `"Add to playlist"` row so the adjacent submenu aligns flush.
#[inline]
pub fn add_to_playlist_y_offset(target: &ContextMenuTarget) -> f32 {
    let rows_before = match target {
        ContextMenuTarget::Track {
            include_play_next: true,
            ..
        } => 3.0, // Play next, Add to queue, Collection
        ContextMenuTarget::Track {
            include_play_next: false,
            ..
        } => 1.0, // Collection
        ContextMenuTarget::Album { .. } => 3.0, // Play now, Play next, Add to queue
    };
    MENU_PADDING + rows_before * (MENU_ITEM_HEIGHT + MENU_ITEM_SPACING)
}

/// A wrapper widget that intercepts right-click button presses on its bounds,
/// capturing the exact cursor position and emitting [`Message::OpenTrackContextMenu`].
pub struct TrackContextMenuArea<'a> {
    content: Element<'a, Message>,
    track: Track,
}

impl<'a> TrackContextMenuArea<'a> {
    pub fn new(content: impl Into<Element<'a, Message>>, track: Track) -> Self {
        Self {
            content: content.into(),
            track,
        }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for TrackContextMenuArea<'a> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn operate(
        &self,
        state: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .as_widget()
            .operate(&mut state.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        state: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> iced::advanced::graphics::core::event::Status {
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) = event {
            if cursor.is_over(layout.bounds()) {
                let position = cursor
                    .position()
                    .unwrap_or_else(|| layout.bounds().center());
                shell.publish(Message::OpenTrackContextMenu {
                    track: self.track.clone(),
                    position,
                });
                return iced::advanced::graphics::core::event::Status::Captured;
            }
        }

        self.content.as_widget_mut().on_event(
            &mut state.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, renderer, translation)
    }
}

impl<'a> From<TrackContextMenuArea<'a>> for Element<'a, Message> {
    fn from(area: TrackContextMenuArea<'a>) -> Self {
        Element::new(area)
    }
}

/// Ergonomic constructor to wrap any track row button with right-click context menu interception.
pub fn track_context_menu_area<'a>(
    content: impl Into<Element<'a, Message>>,
    track: Track,
) -> Element<'a, Message> {
    TrackContextMenuArea::new(content, track).into()
}

#[derive(Clone)]
enum MenuAnchorTrigger {
    PlaybackTrack(Box<Track>),
    AlbumDetail(Box<Album>),
}

/// Wrapper widget that intercepts left-click presses on a `...` menu button,
/// capturing the button's exact layout bounds so the popup menu anchors cleanly to it.
pub struct AnchoredMenuButtonArea<'a> {
    content: Element<'a, Message>,
    trigger: MenuAnchorTrigger,
}

impl<'a> AnchoredMenuButtonArea<'a> {
    fn new(content: impl Into<Element<'a, Message>>, trigger: MenuAnchorTrigger) -> Self {
        Self {
            content: content.into(),
            trigger,
        }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for AnchoredMenuButtonArea<'a> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn operate(
        &self,
        state: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .as_widget()
            .operate(&mut state.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        state: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> iced::advanced::graphics::core::event::Status {
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            let bounds = layout.bounds();
            if cursor.is_over(bounds) {
                let msg = match &self.trigger {
                    MenuAnchorTrigger::PlaybackTrack(track) => Message::OpenPlaybackTrackMenu {
                        track: (**track).clone(),
                        position: bounds.position(),
                    },
                    MenuAnchorTrigger::AlbumDetail(album) => Message::OpenAlbumMoreMenu {
                        album: (**album).clone(),
                        position: Point::new(bounds.x, bounds.y + bounds.height + 4.0),
                    },
                };
                shell.publish(msg);
                return iced::advanced::graphics::core::event::Status::Captured;
            }
        }

        self.content.as_widget_mut().on_event(
            &mut state.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, renderer, translation)
    }
}

impl<'a> From<AnchoredMenuButtonArea<'a>> for Element<'a, Message> {
    fn from(area: AnchoredMenuButtonArea<'a>) -> Self {
        Element::new(area)
    }
}

/// Wraps the playback bar `...` button to capture its exact anchor coordinates on click.
pub fn playback_menu_button_area<'a>(
    content: impl Into<Element<'a, Message>>,
    track: Track,
) -> Element<'a, Message> {
    AnchoredMenuButtonArea::new(content, MenuAnchorTrigger::PlaybackTrack(Box::new(track))).into()
}

/// Wraps the album detail `...` button to capture its exact anchor coordinates on click.
pub fn album_menu_button_area<'a>(
    content: impl Into<Element<'a, Message>>,
    album: Album,
) -> Element<'a, Message> {
    AnchoredMenuButtonArea::new(content, MenuAnchorTrigger::AlbumDetail(Box::new(album))).into()
}

fn menu_item_padding() -> Padding {
    Padding {
        top: 0.0,
        right: 10.0,
        bottom: 0.0,
        left: 10.0,
    }
}

/// Shared builder for standard single-action context menu rows, closing the submenu on hover.
fn standard_menu_button<'a>(
    icon_svg: &'static str,
    icon_color: iced::Color,
    label: &'a str,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let is_enabled = on_press.is_some();
    let inner = container(
        row![
            icons::icon(icon_svg, 12.0, icon_color),
            text(label)
                .size(11)
                .font(theme::FONT_MONO)
                .shaping(theme::text_shaping(label)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_y(Length::Fill);

    let mut btn = button(inner)
        .width(Length::Fill)
        .height(Length::Fixed(MENU_ITEM_HEIGHT))
        .padding(menu_item_padding())
        .style(theme::context_menu_item_button(is_enabled));

    if let Some(msg) = on_press {
        btn = btn.on_press(msg);
    }

    let elem: Element<'a, Message> = if is_enabled {
        with_pointer(btn)
    } else {
        btn.into()
    };

    mouse_area(elem)
        .on_enter(Message::SetAddToPlaylistSubmenuOpen(false))
        .into()
}

fn add_to_playlist_trigger<'a>(is_open: bool) -> Element<'a, Message> {
    let chevron_color = if is_open {
        theme::COLOR_ACCENT_TEAL
    } else {
        theme::COLOR_TEXT_MUTED
    };
    let add_playlist_btn = with_pointer(
        button(
            container(
                row![
                    icons::icon(icons::ICON_PLAYLIST_ADD, 12.0, theme::COLOR_ACCENT_TEAL),
                    text("Add to playlist")
                        .size(11)
                        .font(theme::FONT_MONO)
                        .width(Length::Fill),
                    icons::icon(icons::ICON_CHEVRON_RIGHT, 11.0, chevron_color),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(MENU_ITEM_HEIGHT))
        .padding(menu_item_padding())
        .on_press(Message::ToggleAddToPlaylistSubmenu)
        .style(theme::sort_menu_item_button(is_open)),
    );
    mouse_area(add_playlist_btn)
        .on_enter(Message::SetAddToPlaylistSubmenuOpen(true))
        .into()
}

/// Constructs the floating context menu container for a track or album.
pub fn view_track_context_menu<'a>(
    catalog: &'a CatalogState,
    menu_state: &'a TrackContextMenuState,
) -> Element<'a, Message> {
    let mut items: Vec<Element<'a, Message>> = Vec::with_capacity(6);

    match &menu_state.target {
        ContextMenuTarget::Track {
            track,
            include_play_next,
        } => {
            let track = track.as_ref();
            let is_liked = catalog.is_track_favorite(track.id);

            // 1. Optional queue actions (shown in table rows, omitted in playback bar menu)
            if *include_play_next {
                items.push(standard_menu_button(
                    icons::ICON_NEXT,
                    theme::COLOR_ACCENT_TEAL,
                    "Play next",
                    Some(Message::TrackContextMenuPlayNext(track.clone())),
                ));
                items.push(standard_menu_button(
                    icons::ICON_QUEUE,
                    theme::COLOR_ACCENT_TEAL,
                    "Add to queue",
                    Some(Message::TrackContextMenuAddToQueue(track.clone())),
                ));
            }

            // 2. Collection Toggle button (Remove from / Add to My Collection)
            let (collection_label, heart_icon, heart_color) = if is_liked {
                (
                    "Remove from My Collection",
                    icons::ICON_HEART_FILLED,
                    theme::COLOR_ACCENT_TEAL,
                )
            } else {
                (
                    "Add to My Collection",
                    icons::ICON_HEART,
                    theme::COLOR_TEXT_MUTED,
                )
            };
            items.push(standard_menu_button(
                heart_icon,
                heart_color,
                collection_label,
                Some(Message::TrackContextMenuToggleCollection(track.clone())),
            ));

            // 3. Add to playlist submenu trigger
            items.push(add_to_playlist_trigger(menu_state.is_add_to_playlist_open));

            // 4. Go to Album button
            let has_album = track.album.is_some();
            items.push(standard_menu_button(
                icons::ICON_ALBUM,
                if has_album {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_DISABLED
                },
                "Go to Album",
                has_album.then(|| Message::TrackContextMenuGoToAlbum(track.clone())),
            ));

            // 5. Go to Artist button
            let has_artist = track.artist.is_some() || !track.artists.is_empty();
            items.push(standard_menu_button(
                icons::ICON_PROFILE,
                if has_artist {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_DISABLED
                },
                "Go to Artist",
                has_artist.then(|| Message::TrackContextMenuGoToArtist(track.clone())),
            ));
        }
        ContextMenuTarget::Album { album, tracks } => {
            let album = album.as_ref();
            let has_tracks = !tracks.is_empty();
            let is_liked = catalog.is_album_favorite(album.id);

            items.push(standard_menu_button(
                icons::ICON_PLAY,
                theme::COLOR_ACCENT_TEAL,
                "Play now",
                Some(Message::AlbumMoreMenuPlayNow(album.clone())),
            ));
            items.push(standard_menu_button(
                icons::ICON_NEXT,
                if has_tracks {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_DISABLED
                },
                "Play next",
                has_tracks.then(|| Message::AlbumMoreMenuPlayNext(album.clone())),
            ));
            items.push(standard_menu_button(
                icons::ICON_QUEUE,
                if has_tracks {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_DISABLED
                },
                "Add to queue",
                has_tracks.then(|| Message::AlbumMoreMenuAddToQueue(album.clone())),
            ));

            items.push(add_to_playlist_trigger(menu_state.is_add_to_playlist_open));

            let (collection_label, heart_icon, heart_color) = if is_liked {
                (
                    "Remove from My Collection",
                    icons::ICON_HEART_FILLED,
                    theme::COLOR_ACCENT_TEAL,
                )
            } else {
                (
                    "Add to My Collection",
                    icons::ICON_HEART,
                    theme::COLOR_TEXT_MUTED,
                )
            };
            items.push(standard_menu_button(
                heart_icon,
                heart_color,
                collection_label,
                Some(Message::AlbumMoreMenuToggleCollection(album.id)),
            ));

            let artist_opt = album
                .artist
                .clone()
                .or_else(|| album.artists.first().cloned())
                .or_else(|| {
                    tracks
                        .first()
                        .and_then(|t| t.artist.clone().or_else(|| t.artists.first().cloned()))
                });
            items.push(standard_menu_button(
                icons::ICON_PROFILE,
                if artist_opt.is_some() {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_DISABLED
                },
                "Go to Artist",
                artist_opt.map(Message::AlbumMoreMenuGoToArtist),
            ));
        }
    }

    let menu_col = column(items).spacing(MENU_ITEM_SPACING);

    container(menu_col)
        .width(Length::Fixed(230.0))
        .padding(MENU_PADDING)
        .style(theme::sort_menu_container)
        .into()
}

/// Constructs the adjacent "Add to playlist" submenu showing:
/// - `Create new playlist`
/// - `Show all playlists` button opening the searchable modal
/// - Up to 8 most recent user-owned playlists
pub fn view_add_to_playlist_submenu<'a>(
    catalog: &'a CatalogState,
    target: PlaylistAddTarget,
) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = Vec::with_capacity(MAX_SUBMENU_PLAYLISTS + 3);

    // 1. Create new playlist
    rows.push(with_pointer(
        button(
            container(
                row![
                    icons::icon(icons::ICON_PLUS, 12.0, theme::COLOR_ACCENT_TEAL),
                    text("Create new playlist").size(11).font(theme::FONT_MONO),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(MENU_ITEM_HEIGHT))
        .padding(menu_item_padding())
        .on_press(Message::PromptCreatePlaylistWithTarget(target.clone()))
        .style(theme::context_menu_item_button(true)),
    ));

    // 2. Show all playlists
    rows.push(with_pointer(
        button(
            container(
                row![
                    icons::icon(icons::ICON_SEARCH, 12.0, theme::COLOR_TEXT_SECONDARY),
                    text("Show all playlists").size(11).font(theme::FONT_MONO),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(MENU_ITEM_HEIGHT))
        .padding(menu_item_padding())
        .on_press(Message::OpenAllPlaylistsModal(target.clone()))
        .style(theme::context_menu_item_button(true)),
    ));

    // Divider
    rows.push(
        container(iced::widget::horizontal_space())
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(theme::horizontal_divider)
            .into(),
    );

    // 3. Recent playlists (top 8, ordered most recent -> least recent)
    if catalog.is_loading_user_playlists && catalog.user_playlists.is_empty() {
        rows.push(
            container(
                text("Loading playlists...")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .width(Length::Fill)
            .height(Length::Fixed(MENU_ITEM_HEIGHT))
            .padding(menu_item_padding())
            .center_y(Length::Fill)
            .into(),
        );
    } else if catalog.user_playlists.is_empty() {
        rows.push(
            container(
                text("No playlists yet")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            )
            .width(Length::Fill)
            .height(Length::Fixed(MENU_ITEM_HEIGHT))
            .padding(menu_item_padding())
            .center_y(Length::Fill)
            .into(),
        );
    } else {
        for playlist in catalog.user_playlists.iter().take(MAX_SUBMENU_PLAYLISTS) {
            let display_title = theme::truncate_text(&playlist.title, 185.0, 11.0);
            let shaping = theme::text_shaping(&display_title);

            rows.push(with_pointer(
                button(
                    container(
                        row![
                            icons::icon(icons::ICON_PLAYLIST, 12.0, theme::COLOR_TEXT_MUTED),
                            container(
                                text(display_title)
                                    .size(11)
                                    .font(theme::FONT_MONO)
                                    .shaping(shaping)
                                    .wrapping(iced::widget::text::Wrapping::None),
                            )
                            .width(Length::Fill)
                            .clip(true),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .width(Length::Fill),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_y(Length::Fill),
                )
                .width(Length::Fill)
                .height(Length::Fixed(MENU_ITEM_HEIGHT))
                .padding(menu_item_padding())
                .on_press(Message::AddTracksToPlaylist {
                    playlist_uuid: playlist.uuid.clone(),
                    playlist_title: playlist.title.clone(),
                    track_ids: target.track_ids.clone(),
                    allow_duplicates: false,
                })
                .style(theme::context_menu_item_button(true)),
            ));
        }
    }

    container(column(rows).spacing(MENU_ITEM_SPACING))
        .width(Length::Fixed(240.0))
        .padding(MENU_PADDING)
        .style(theme::sort_menu_container)
        .into()
}
