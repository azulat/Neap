//! Reusable modal overlay component and click-absorption container.

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::widget::{Tree, Widget};
use iced::{Element, Length, Rectangle, Size};

use crate::message::Message;

/// A wrapper widget that consumes unhandled mouse clicks over its bounds,
/// preventing click-through to underlying layers or dismissal of backdrop.
pub struct SolidModal<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    content: Element<'a, Message, Theme, Renderer>,
}

impl<'a, Message: 'a, Theme: 'a, Renderer: 'a + iced::advanced::Renderer>
    SolidModal<'a, Message, Theme, Renderer>
{
    pub fn new(content: impl Into<Element<'a, Message, Theme, Renderer>>) -> Self {
        Self {
            content: content.into(),
        }
    }
}

impl<'a, Message, Theme, Renderer: iced::advanced::Renderer> Widget<Message, Theme, Renderer>
    for SolidModal<'a, Message, Theme, Renderer>
{
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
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
        renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .as_widget()
            .operate(&mut state.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        state: &mut Tree,
        event: iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> iced::advanced::graphics::core::event::Status {
        let status = self.content.as_widget_mut().on_event(
            &mut state.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if status == iced::advanced::graphics::core::event::Status::Captured {
            iced::advanced::graphics::core::event::Status::Captured
        } else if cursor.is_over(layout.bounds()) {
            // Unhandled events (e.g. mouse clicks on padding, text, empty dialog space)
            // within the modal card bounds are captured here so they do NOT bubble
            // to the backdrop dismiss button or background widgets.
            iced::advanced::graphics::core::event::Status::Captured
        } else {
            iced::advanced::graphics::core::event::Status::Ignored
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.content.as_widget().state()
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, renderer, translation)
    }
}

impl<'a, Message: 'a, Theme: 'a, Renderer: 'a + iced::advanced::Renderer>
    From<SolidModal<'a, Message, Theme, Renderer>> for Element<'a, Message, Theme, Renderer>
{
    fn from(widget: SolidModal<'a, Message, Theme, Renderer>) -> Self {
        Element::new(widget)
    }
}

/// Wraps any element to make it solid against mouse click-through.
pub fn solid_modal<'a, Message: 'a, Theme: 'a, Renderer: 'a + iced::advanced::Renderer>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Element<'a, Message, Theme, Renderer> {
    SolidModal::new(content).into()
}

/// Constructs a full-screen modal layer with a dimmed backdrop that dismisses on outside clicks,
/// and a centered modal card that absorbs all internal clicks.
pub fn view_modal_overlay<'a>(
    base: impl Into<Element<'a, Message>>,
    modal_box: Element<'a, Message>,
    on_close: Message,
) -> Element<'a, Message> {
    crate::views::overlay::overlay_modal(base, modal_box, on_close)
}
