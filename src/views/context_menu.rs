//! Right-click context menu components for tabular track rows.
//!
//! Provides a dedicated `TrackContextMenuArea` wrapper widget to capture right-clicks,
//! and `view_track_context_menu` to display brutalist actions:
//! 1. Play next
//! 2. Remove from / Add to My Collection
//! 3. Go to Album
//! 4. Go to Artist

use api::Track;
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element, Event, Length, Padding, Rectangle, Size, Vector};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::catalog::TrackContextMenuState;
use crate::state::CatalogState;
use crate::theme;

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

/// Constructs the floating context menu container for a track.
pub fn view_track_context_menu<'a>(
    catalog: &'a CatalogState,
    menu_state: &'a TrackContextMenuState,
) -> Element<'a, Message> {
    let track = &menu_state.track;
    let is_liked = catalog.is_track_favorite(track.id);

    // 1. Play next button
    let play_next_btn = with_pointer(
        button(
            container(
                row![
                    icons::icon(icons::ICON_NEXT, 12.0, theme::COLOR_ACCENT_TEAL),
                    text("Play next").size(11).font(theme::FONT_MONO),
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
        .height(Length::Fixed(28.0))
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        })
        .on_press(Message::TrackContextMenuPlayNext(track.clone()))
        .style(theme::context_menu_item_button(true)),
    );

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

    let collection_btn = with_pointer(
        button(
            container(
                row![
                    icons::icon(heart_icon, 12.0, heart_color),
                    text(collection_label).size(11).font(theme::FONT_MONO),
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
        .height(Length::Fixed(28.0))
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        })
        .on_press(Message::TrackContextMenuToggleCollection(track.clone()))
        .style(theme::context_menu_item_button(true)),
    );

    // 3. Go to Album button
    let has_album = track.album.is_some();
    let album_btn_inner = container(
        row![
            icons::icon(
                icons::ICON_ALBUM,
                12.0,
                if has_album {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_DISABLED
                },
            ),
            text("Go to Album").size(11).font(theme::FONT_MONO),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_y(Length::Fill);

    let album_btn: Element<'a, Message> = if has_album {
        with_pointer(
            button(album_btn_inner)
                .width(Length::Fill)
                .height(Length::Fixed(28.0))
                .padding(Padding {
                    top: 0.0,
                    right: 10.0,
                    bottom: 0.0,
                    left: 10.0,
                })
                .on_press(Message::TrackContextMenuGoToAlbum(track.clone()))
                .style(theme::context_menu_item_button(true)),
        )
    } else {
        button(album_btn_inner)
            .width(Length::Fill)
            .height(Length::Fixed(28.0))
            .padding(Padding {
                top: 0.0,
                right: 10.0,
                bottom: 0.0,
                left: 10.0,
            })
            .style(theme::context_menu_item_button(false))
            .into()
    };

    // 4. Go to Artist button
    let has_artist = track.artist.is_some() || !track.artists.is_empty();
    let artist_btn_inner = container(
        row![
            icons::icon(
                icons::ICON_PROFILE,
                12.0,
                if has_artist {
                    theme::COLOR_ACCENT_TEAL
                } else {
                    theme::COLOR_TEXT_DISABLED
                },
            ),
            text("Go to Artist").size(11).font(theme::FONT_MONO),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_y(Length::Fill);

    let artist_btn: Element<'a, Message> = if has_artist {
        with_pointer(
            button(artist_btn_inner)
                .width(Length::Fill)
                .height(Length::Fixed(28.0))
                .padding(Padding {
                    top: 0.0,
                    right: 10.0,
                    bottom: 0.0,
                    left: 10.0,
                })
                .on_press(Message::TrackContextMenuGoToArtist(track.clone()))
                .style(theme::context_menu_item_button(true)),
        )
    } else {
        button(artist_btn_inner)
            .width(Length::Fill)
            .height(Length::Fixed(28.0))
            .padding(Padding {
                top: 0.0,
                right: 10.0,
                bottom: 0.0,
                left: 10.0,
            })
            .style(theme::context_menu_item_button(false))
            .into()
    };

    let menu_col = column![play_next_btn, collection_btn, album_btn, artist_btn].spacing(2);

    container(menu_col)
        .width(Length::Fixed(220.0))
        .padding(4)
        .style(theme::sort_menu_container)
        .into()
}
