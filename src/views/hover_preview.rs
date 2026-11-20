//! Reusable hover image preview tooltip widget and track-cell helpers.
//!
//! Renders an image preview (square album cover or circular artist portrait)
//! whenever the cursor hovers anywhere within the full `38.0 px` row height
//! constrained horizontally to the width of the artist or album name.

use api::{Album, Artist};
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::widget::{button, container, image, row, text};
use iced::{Alignment, Color, Element, Event, Length, Point, Rectangle, Size, Vector};

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::CatalogState;
use crate::theme;

pub const PREVIEW_IMAGE_SIZE: f32 = 120.0;
const PREVIEW_GAP: f32 = 6.0;
const VIEWPORT_MARGIN: f32 = 8.0;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct HoverState {
    is_hovered: bool,
}

/// Wrapper widget that shows a floating preview overlay while hovered,
/// fires an `on_enter` message once per hover entry, and clears immediately
/// on exit, scroll, or background cursor masking.
pub struct HoverPreview<'a> {
    content: Element<'a, Message>,
    preview: Element<'a, Message>,
    on_enter: Option<Message>,
}

impl<'a> HoverPreview<'a> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        preview: impl Into<Element<'a, Message>>,
        on_enter: Option<Message>,
    ) -> Self {
        Self {
            content: content.into(),
            preview: preview.into(),
            on_enter,
        }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for HoverPreview<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<HoverState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(HoverState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content), Tree::new(&self.preview)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content, &self.preview]);
    }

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

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .as_widget()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> iced::advanced::graphics::core::event::Status {
        let state = tree.state.downcast_mut::<HoverState>();

        if matches!(event, Event::Mouse(mouse::Event::WheelScrolled { .. })) {
            if state.is_hovered {
                state.is_hovered = false;
                shell.invalidate_layout();
            }
        } else {
            let now_hovered = cursor.is_over(layout.bounds());
            if now_hovered != state.is_hovered {
                state.is_hovered = now_hovered;
                shell.invalidate_layout();
                if now_hovered {
                    if let Some(ref msg) = self.on_enter {
                        shell.publish(msg.clone());
                    }
                }
            }
        }

        self.content.as_widget_mut().on_event(
            &mut tree.children[0],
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

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let state = tree.state.downcast_ref::<HoverState>();
        let mut children = tree.children.iter_mut();
        let content_tree = children.next().unwrap();
        let preview_tree = children.next().unwrap();

        let content_overlay =
            self.content
                .as_widget_mut()
                .overlay(content_tree, layout, renderer, translation);

        let hover_overlay = if state.is_hovered {
            Some(overlay::Element::new(Box::new(HoverOverlay {
                position: layout.position() + translation,
                content_size: layout.bounds().size(),
                preview: &self.preview,
                state: preview_tree,
            })))
        } else {
            None
        };

        if content_overlay.is_some() || hover_overlay.is_some() {
            Some(
                overlay::Group::with_children(
                    content_overlay.into_iter().chain(hover_overlay).collect(),
                )
                .overlay(),
            )
        } else {
            None
        }
    }
}

impl<'a> From<HoverPreview<'a>> for Element<'a, Message> {
    fn from(widget: HoverPreview<'a>) -> Self {
        Element::new(widget)
    }
}

struct HoverOverlay<'a, 'b> {
    position: Point,
    content_size: Size,
    preview: &'b Element<'a, Message>,
    state: &'b mut Tree,
}

impl<'a, 'b> overlay::Overlay<Message, iced::Theme, iced::Renderer> for HoverOverlay<'a, 'b> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let preview_node = self.preview.as_widget().layout(
            self.state,
            renderer,
            &layout::Limits::new(Size::ZERO, bounds),
        );
        let preview_size = preview_node.size();

        let max_x = (bounds.width - preview_size.width - VIEWPORT_MARGIN).max(VIEWPORT_MARGIN);
        let x = (self.position.x + (self.content_size.width - preview_size.width) / 2.0)
            .clamp(VIEWPORT_MARGIN, max_x);

        let top_y = self.position.y - preview_size.height - PREVIEW_GAP;
        let max_y = (bounds.height - preview_size.height - VIEWPORT_MARGIN).max(VIEWPORT_MARGIN);
        let y = if top_y >= VIEWPORT_MARGIN {
            top_y
        } else {
            (self.position.y + self.content_size.height + PREVIEW_GAP).clamp(VIEWPORT_MARGIN, max_y)
        };

        layout::Node::with_children(preview_size, vec![preview_node]).translate(Vector::new(x, y))
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        inherited_style: &renderer::Style,
        layout: Layout<'_>,
        cursor_position: mouse::Cursor,
    ) {
        self.preview.as_widget().draw(
            self.state,
            renderer,
            theme,
            inherited_style,
            layout.children().next().unwrap(),
            cursor_position,
            &Rectangle::with_size(Size::INFINITY),
        );
    }

    fn is_over(
        &self,
        _layout: Layout<'_>,
        _renderer: &iced::Renderer,
        _cursor_position: Point,
    ) -> bool {
        false
    }
}

fn build_preview_card<'a>(
    handle: Option<&'a iced::widget::image::Handle>,
    placeholder_icon: &'static str,
    is_circular: bool,
) -> Element<'a, Message> {
    let radius = if is_circular {
        PREVIEW_IMAGE_SIZE / 2.0
    } else {
        0.0
    };

    let inner: Element<'a, Message> = if let Some(h) = handle {
        image(h.clone())
            .width(Length::Fixed(PREVIEW_IMAGE_SIZE))
            .height(Length::Fixed(PREVIEW_IMAGE_SIZE))
            .content_fit(iced::ContentFit::Cover)
            .into()
    } else {
        icons::icon(
            placeholder_icon,
            PREVIEW_IMAGE_SIZE * 0.36,
            theme::COLOR_TEXT_MUTED,
        )
        .into()
    };

    container(inner)
        .width(Length::Fixed(PREVIEW_IMAGE_SIZE))
        .height(Length::Fixed(PREVIEW_IMAGE_SIZE))
        .center_x(Length::Fixed(PREVIEW_IMAGE_SIZE))
        .center_y(Length::Fixed(PREVIEW_IMAGE_SIZE))
        .style(theme::preview_tooltip_container(radius))
        .into()
}

fn build_name_trigger<'a>(
    label: String,
    base_color: Color,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    let label_box = container(
        text(label)
            .size(11)
            .font(theme::FONT_MONO)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .height(Length::Fill)
    .center_y(Length::Fill);

    with_pointer(
        button(label_box)
            .height(Length::Fill)
            .padding(0)
            .on_press_maybe(on_press)
            .style(theme::table_link_button(base_color)),
    )
}

/// Builds a track-table Artist cell spanning the full `38.0 px` row height
/// and shrinking horizontally to the artist name width, showing a circular
/// artist portrait tooltip on hover.
pub fn artist_hover_cell<'a>(
    catalog: &'a CatalogState,
    artist: Option<Artist>,
    display_name: String,
    base_color: Color,
    is_enabled: bool,
) -> Element<'a, Message> {
    if let Some(artist_obj) = artist {
        let artist_id = artist_obj.id;
        let pic_url = artist_obj.picture_url(320);
        let handle = catalog.get_artist_preview_cover(artist_id);
        let preview = build_preview_card(handle, icons::ICON_PROFILE, true);

        let trigger = build_name_trigger(
            display_name,
            base_color,
            is_enabled.then(|| Message::SelectArtist(artist_obj)),
        );

        HoverPreview::new(
            trigger,
            preview,
            Some(Message::HoverArtistPreview {
                artist_id,
                picture_url: pic_url,
            }),
        )
        .into()
    } else {
        container(
            text(display_name)
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(base_color),
        )
        .height(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }
}

/// Renders all credited artists of a track row as comma-separated clickable links,
/// each with its own full-row-height hover area and circular portrait tooltip,
/// truncated cleanly within `max_width`.
pub fn artists_hover_cell<'a>(
    catalog: &'a CatalogState,
    artists: Vec<Artist>,
    fallback_name: &str,
    max_width: f32,
    base_color: Color,
    is_enabled: bool,
) -> Element<'a, Message> {
    if artists.is_empty() {
        return artist_hover_cell(
            catalog,
            None,
            theme::truncate_text(fallback_name, max_width, 11.0),
            base_color,
            is_enabled,
        );
    }

    if artists.len() == 1 {
        let artist = artists.into_iter().next().unwrap();
        let display = theme::truncate_text(&artist.name, max_width, 11.0);
        return artist_hover_cell(catalog, Some(artist), display, base_color, is_enabled);
    }

    let sep_w = theme::estimate_text_width(", ", 11.0);
    let mut remaining = max_width;
    let mut items = row![].height(Length::Fill).align_y(Alignment::Center);

    for (idx, artist) in artists.into_iter().enumerate() {
        if idx > 0 {
            if remaining <= sep_w + 18.0 {
                break;
            }
            items = items.push(
                container(
                    text(",\u{00A0}")
                        .size(11)
                        .font(theme::FONT_MONO)
                        .wrapping(iced::widget::text::Wrapping::None)
                        .color(base_color),
                )
                .height(Length::Fill)
                .center_y(Length::Fill),
            );
            remaining -= sep_w;
        }

        let display = theme::truncate_text(&artist.name, remaining, 11.0);
        let used_w = theme::estimate_text_width(&display, 11.0);
        let was_truncated = display.ends_with("...") && !artist.name.ends_with("...");
        items = items.push(artist_hover_cell(
            catalog,
            Some(artist),
            display,
            base_color,
            is_enabled,
        ));
        remaining = (remaining - used_w).max(0.0);

        if was_truncated {
            break;
        }
    }

    items.into()
}

/// Renders comma-separated clickable artist links for headers (such as Album Detail).
pub fn artists_inline_links<'a>(
    artists: Vec<Artist>,
    fallback_name: String,
    font_size: u16,
    base_color: Color,
) -> Element<'a, Message> {
    if artists.is_empty() {
        return text(fallback_name)
            .size(font_size)
            .font(theme::FONT_MONO)
            .color(base_color)
            .into();
    }

    let mut links = row![].align_y(Alignment::Center);
    for (idx, artist) in artists.into_iter().enumerate() {
        if idx > 0 {
            links = links.push(
                text(", ")
                    .size(font_size)
                    .font(theme::FONT_MONO)
                    .color(base_color),
            );
        }
        let label = artist.name.clone();
        links = links.push(with_pointer(
            button(text(label).size(font_size).font(theme::FONT_MONO))
                .padding(0)
                .on_press(Message::SelectArtist(artist))
                .style(theme::table_link_button(base_color)),
        ));
    }

    links.wrap().into()
}

/// Builds a track-table Album cell spanning the full `38.0 px` row height
/// and shrinking horizontally to the album title width, showing a square
/// album cover tooltip on hover.
pub fn album_hover_cell<'a>(
    catalog: &'a CatalogState,
    album: Option<Album>,
    display_title: String,
    base_color: Color,
    is_enabled: bool,
) -> Element<'a, Message> {
    if let Some(album_obj) = album {
        let album_id = album_obj.id;
        let cover_url = album_obj.cover_url(320);
        let handle = catalog.get_album_preview_cover(album_id);
        let preview = build_preview_card(handle, icons::ICON_ALBUM, false);

        let trigger = build_name_trigger(
            display_title,
            base_color,
            is_enabled.then(|| Message::SelectAlbum(album_obj)),
        );

        let on_enter = cover_url.map(|url| Message::HoverAlbumPreview {
            album_id,
            cover_url: url,
        });

        HoverPreview::new(trigger, preview, on_enter).into()
    } else {
        container(
            text(display_title)
                .size(11)
                .font(theme::FONT_MONO)
                .wrapping(iced::widget::text::Wrapping::None)
                .color(base_color),
        )
        .height(Length::Fill)
        .center_y(Length::Fill)
        .into()
    }
}
