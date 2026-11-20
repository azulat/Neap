//! Unified overlay layer host for modals, dropdowns, and context menus.
//!
//! Provides strict Z-layer isolation, masking `mouse::Cursor::Unavailable` to background layers
//! during render and event passes to eliminate hover bleed, while ensuring precise cursor
//! ergonomics (`Pointer` exclusively on buttons, `Text` on inputs, `Idle` on backdrops/padding).

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::{Color, Element, Event, Length, Point, Rectangle, Size, Vector};

/// Placement strategy for floating overlay content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OverlayPlacement {
    /// Centers the overlay content within the base layer viewport (used for modals).
    Center,
    /// Positions the overlay content at an absolute cursor point, clamped within viewport bounds
    /// (used for right-click context menus).
    AtPoint(Point),
    /// Positions the overlay content immediately above an anchor point (used for bottom-bar popups).
    AbovePoint(Point),
    /// Positions the overlay content at fixed offsets from the top-left (used for anchored dropdowns).
    TopLeft { left: f32, top: f32 },
    /// Positions the overlay content at fixed offsets from the top-right (used for toolbar dropdowns).
    TopRight { top: f32, right: f32 },
}

/// A layer host widget that displays a floating overlay (and an optional anchored submenu)
/// on top of a base element.
///
/// Ensures complete isolation between the layers:
/// - Base layer is drawn with `mouse::Cursor::Unavailable`, preventing any background hover state.
/// - Background `MouseArea` widgets receive `Cursor::Unavailable` on mouse move, clearing hover states.
/// - Unhandled clicks and mouse movements outside the overlay content are captured, with clicks/Esc emitting `on_close`.
/// - Backdrop and dialog padding always display `mouse::Interaction::Idle` (standard arrow cursor).
pub struct OverlayHost<'a, Message, Theme = iced::Theme, Renderer = iced::Renderer> {
    base: Element<'a, Message, Theme, Renderer>,
    overlay: Element<'a, Message, Theme, Renderer>,
    submenu: Option<Element<'a, Message, Theme, Renderer>>,
    submenu_y_offset: f32,
    placement: OverlayPlacement,
    backdrop_color: Option<Color>,
    on_close: Option<Message>,
}

impl<'a, Message, Theme, Renderer> OverlayHost<'a, Message, Theme, Renderer> {
    /// Creates a new [`OverlayHost`].
    pub fn new(
        base: impl Into<Element<'a, Message, Theme, Renderer>>,
        overlay: impl Into<Element<'a, Message, Theme, Renderer>>,
        placement: OverlayPlacement,
        backdrop_color: Option<Color>,
        on_close: Option<Message>,
    ) -> Self {
        Self {
            base: base.into(),
            overlay: overlay.into(),
            submenu: None,
            submenu_y_offset: 0.0,
            placement,
            backdrop_color,
            on_close,
        }
    }

    /// Attaches an optional floating submenu anchored next to `overlay`.
    pub fn with_submenu(
        mut self,
        submenu: Option<Element<'a, Message, Theme, Renderer>>,
        y_offset: f32,
    ) -> Self {
        self.submenu = submenu;
        self.submenu_y_offset = y_offset;
        self
    }
}

impl<'a, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for OverlayHost<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Renderer: iced::advanced::Renderer,
    Theme: 'a,
{
    fn children(&self) -> Vec<Tree> {
        let mut children = vec![Tree::new(&self.base), Tree::new(&self.overlay)];
        if let Some(ref submenu) = self.submenu {
            children.push(Tree::new(submenu));
        }
        children
    }

    fn diff(&self, tree: &mut Tree) {
        if let Some(ref submenu) = self.submenu {
            tree.diff_children(&[&self.base, &self.overlay, submenu]);
        } else {
            tree.diff_children(&[&self.base, &self.overlay]);
        }
    }

    fn size(&self) -> Size<Length> {
        self.base.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let base_node = self
            .base
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits);
        let base_size = base_node.size();

        let overlay_limits = layout::Limits::new(Size::ZERO, base_size);
        let overlay_node =
            self.overlay
                .as_widget()
                .layout(&mut tree.children[1], renderer, &overlay_limits);
        let overlay_size = overlay_node.size();

        let (x, y) = match self.placement {
            OverlayPlacement::Center => {
                let x = (base_size.width - overlay_size.width).max(0.0) / 2.0;
                let y = (base_size.height - overlay_size.height).max(0.0) / 2.0;
                (x, y)
            }
            OverlayPlacement::AtPoint(pt) => {
                let max_x = (base_size.width - overlay_size.width - 8.0).max(8.0);
                let max_y = (base_size.height - overlay_size.height - 8.0).max(8.0);
                let x = pt.x.clamp(8.0, max_x);
                let y = pt.y.clamp(8.0, max_y);
                (x, y)
            }
            OverlayPlacement::AbovePoint(pt) => {
                let max_x = (base_size.width - overlay_size.width - 8.0).max(8.0);
                let max_y = (base_size.height - overlay_size.height - 8.0).max(8.0);
                let x = pt.x.clamp(8.0, max_x);
                let y = (pt.y - overlay_size.height - 6.0).clamp(8.0, max_y);
                (x, y)
            }
            OverlayPlacement::TopLeft { left, top } => {
                let max_x = (base_size.width - overlay_size.width - 8.0).max(8.0);
                let max_y = (base_size.height - overlay_size.height - 8.0).max(8.0);
                let x = left.clamp(8.0, max_x);
                let y = top.clamp(8.0, max_y);
                (x, y)
            }
            OverlayPlacement::TopRight { top, right } => {
                let x = (base_size.width - overlay_size.width - right).max(8.0);
                let max_y = (base_size.height - overlay_size.height - 8.0).max(8.0);
                let y = top.clamp(8.0, max_y);
                (x, y)
            }
        };

        let overlay_node = overlay_node.move_to(Point::new(x, y));
        let mut nodes = vec![base_node, overlay_node];

        if let Some(ref submenu) = self.submenu {
            let sub_node =
                submenu
                    .as_widget()
                    .layout(&mut tree.children[2], renderer, &overlay_limits);
            let sub_size = sub_node.size();

            // Place flush on the right edge (1px overlap removes any dead hover gap),
            // flipping cleanly to the left side when near the right viewport margin.
            let right_candidate = x + overlay_size.width - 1.0;
            let sub_x = if right_candidate + sub_size.width <= base_size.width - 8.0 {
                right_candidate
            } else {
                let left_candidate = x - sub_size.width + 1.0;
                if left_candidate >= 8.0 {
                    left_candidate
                } else {
                    (base_size.width - sub_size.width - 8.0).max(8.0)
                }
            };

            let max_sub_y = (base_size.height - sub_size.height - 8.0).max(8.0);
            let sub_y = (y + self.submenu_y_offset).clamp(8.0, max_sub_y);

            nodes.push(sub_node.move_to(Point::new(sub_x, sub_y)));
        }

        layout::Node::with_children(base_size, nodes)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        let mut layouts = layout.children();
        let base_layout = layouts.next().unwrap();
        let overlay_layout = layouts.next().unwrap();

        self.base
            .as_widget()
            .operate(&mut tree.children[0], base_layout, renderer, operation);
        self.overlay.as_widget().operate(
            &mut tree.children[1],
            overlay_layout,
            renderer,
            operation,
        );
        if let (Some(ref submenu), Some(sub_layout)) = (&self.submenu, layouts.next()) {
            submenu
                .as_widget()
                .operate(&mut tree.children[2], sub_layout, renderer, operation);
        }
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> iced::advanced::graphics::core::event::Status {
        let mut layouts = layout.children();
        let base_layout = layouts.next().unwrap();
        let overlay_layout = layouts.next().unwrap();
        let sub_layout = layouts.next();

        // 1. Let base layer process CursorMoved with Cursor::Unavailable.
        // This ensures any MouseArea in the base layer that had is_hovered = true
        // transitions cleanly to is_hovered = false and emits on_exit!
        if matches!(event, Event::Mouse(mouse::Event::CursorMoved { .. })) {
            let _ = self.base.as_widget_mut().on_event(
                &mut tree.children[0],
                event.clone(),
                base_layout,
                mouse::Cursor::Unavailable,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }

        // 2. Escape key dismissal
        if let Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            ..
        }) = event
        {
            if let Some(ref on_close) = self.on_close {
                shell.publish(on_close.clone());
                return iced::advanced::graphics::core::event::Status::Captured;
            }
        }

        // 3. Delegate to submenu first when present, then main overlay
        if let (Some(ref mut submenu), Some(sub_layout)) = (&mut self.submenu, sub_layout) {
            let sub_status = submenu.as_widget_mut().on_event(
                &mut tree.children[2],
                event.clone(),
                sub_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if sub_status == iced::advanced::graphics::core::event::Status::Captured {
                return iced::advanced::graphics::core::event::Status::Captured;
            }
        }

        let status = self.overlay.as_widget_mut().on_event(
            &mut tree.children[1],
            event.clone(),
            overlay_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if status == iced::advanced::graphics::core::event::Status::Captured {
            return iced::advanced::graphics::core::event::Status::Captured;
        }

        // 4. If event occurred inside either floating overlay content bounds,
        // capture it (e.g., clicks on padding, labels, modal background)
        // so it does NOT dismiss the overlay or fall through to base layer!
        let over_submenu = sub_layout.is_some_and(|l| cursor.is_over(l.bounds()));
        if cursor.is_over(overlay_layout.bounds()) || over_submenu {
            return iced::advanced::graphics::core::event::Status::Captured;
        }

        // 5. Cursor is outside floating overlay content bounds (over the backdrop):
        match event {
            // Left click or Right click outside dismisses the overlay
            Event::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Left | mouse::Button::Right,
            )) => {
                if let Some(ref on_close) = self.on_close {
                    shell.publish(on_close.clone());
                }
                iced::advanced::graphics::core::event::Status::Captured
            }
            // Capture all other mouse events (CursorMoved, ButtonReleased, WheelScrolled)
            // so they NEVER leak through to the background base layer!
            Event::Mouse(_) => iced::advanced::graphics::core::event::Status::Captured,
            // Allow window resize and non-handled system events to proceed
            _ => iced::advanced::graphics::core::event::Status::Ignored,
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
        let mut layouts = layout.children();
        let _base_layout = layouts.next().unwrap();
        let overlay_layout = layouts.next().unwrap();
        let sub_layout = layouts.next();

        if let (Some(ref submenu), Some(sub_layout)) = (&self.submenu, sub_layout) {
            if cursor.is_over(sub_layout.bounds()) {
                let interaction = submenu.as_widget().mouse_interaction(
                    &tree.children[2],
                    sub_layout,
                    cursor,
                    viewport,
                    renderer,
                );
                return if interaction == mouse::Interaction::None {
                    mouse::Interaction::Idle
                } else {
                    interaction
                };
            }
        }

        if cursor.is_over(overlay_layout.bounds()) {
            let interaction = self.overlay.as_widget().mouse_interaction(
                &tree.children[1],
                overlay_layout,
                cursor,
                viewport,
                renderer,
            );
            // If the child element reported a specific interaction (e.g. Pointer on button,
            // Text on input), return it.
            // If it returned None (padding, labels, dialog background), map to Idle (standard arrow).
            if interaction == mouse::Interaction::None {
                mouse::Interaction::Idle
            } else {
                interaction
            }
        } else {
            // Outside the overlay content bounds (over the backdrop):
            // Return Idle (standard arrow cursor), NOT Pointer!
            mouse::Interaction::Idle
        }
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
        let mut layouts = layout.children();
        let base_layout = layouts.next().unwrap();
        let overlay_layout = layouts.next().unwrap();
        let sub_layout = layouts.next();

        // 1. Draw base layer with UNAVAILABLE cursor!
        // This guarantees that zero background buttons, track rows, sidebar items,
        // or cards can render hover styles while the overlay is open.
        self.base.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            base_layout,
            mouse::Cursor::Unavailable,
            viewport,
        );

        // 2. Draw overlay layer inside an elevated renderer layer
        if let Some(clipped_viewport) = layout.bounds().intersection(viewport) {
            renderer.with_layer(clipped_viewport, |renderer| {
                // Draw backdrop quad if color specified
                if let Some(backdrop_color) = self.backdrop_color {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: layout.bounds(),
                            border: iced::border::Border::default(),
                            shadow: iced::Shadow::default(),
                        },
                        backdrop_color,
                    );
                }

                // Draw overlay content with the real cursor
                self.overlay.as_widget().draw(
                    &tree.children[1],
                    renderer,
                    theme,
                    style,
                    overlay_layout,
                    cursor,
                    &clipped_viewport,
                );

                if let (Some(ref submenu), Some(sub_layout)) = (&self.submenu, sub_layout) {
                    submenu.as_widget().draw(
                        &tree.children[2],
                        renderer,
                        theme,
                        style,
                        sub_layout,
                        cursor,
                        &clipped_viewport,
                    );
                }
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, Theme, Renderer>> {
        let mut layouts = layout.children();
        let _base_layout = layouts.next()?;
        let overlay_layout = layouts.next()?;
        let sub_layout = layouts.next();

        let (left, right) = tree.children.split_at_mut(2);
        let overlay_tree = &mut left[1];
        let mut group = Vec::new();

        if let Some(main_overlay) = self.overlay.as_widget_mut().overlay(
            overlay_tree,
            overlay_layout,
            renderer,
            translation,
        ) {
            group.push(main_overlay);
        }

        if let (Some(ref mut submenu), Some(sub_layout), Some(sub_tree)) =
            (&mut self.submenu, sub_layout, right.first_mut())
        {
            if let Some(sub_overlay) =
                submenu
                    .as_widget_mut()
                    .overlay(sub_tree, sub_layout, renderer, translation)
            {
                group.push(sub_overlay);
            }
        }

        (!group.is_empty()).then(|| iced::advanced::overlay::Group::with_children(group).overlay())
    }
}

impl<'a, Message, Theme, Renderer> From<OverlayHost<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(host: OverlayHost<'a, Message, Theme, Renderer>) -> Self {
        Element::new(host)
    }
}

/// Helper to wrap a base view with a centered modal dialog and a dimmed backdrop.
pub fn overlay_modal<
    'a,
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
>(
    base: impl Into<Element<'a, Message, Theme, Renderer>>,
    modal: impl Into<Element<'a, Message, Theme, Renderer>>,
    on_close: Message,
) -> Element<'a, Message, Theme, Renderer> {
    OverlayHost::new(
        base,
        modal,
        OverlayPlacement::Center,
        Some(Color::from_rgba(0.0, 0.0, 0.0, 0.6)),
        Some(on_close),
    )
    .into()
}

/// Helper to wrap a base view with a floating dropdown/popover and a transparent click-intercepting backdrop.
pub fn overlay_dropdown<
    'a,
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
>(
    base: impl Into<Element<'a, Message, Theme, Renderer>>,
    menu: impl Into<Element<'a, Message, Theme, Renderer>>,
    placement: OverlayPlacement,
    on_close: Message,
) -> Element<'a, Message, Theme, Renderer> {
    OverlayHost::new(base, menu, placement, None, Some(on_close)).into()
}

/// Helper to wrap a base view with a floating context menu and an optional adjacent submenu.
pub fn overlay_context_menu<
    'a,
    Message: Clone + 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
>(
    base: impl Into<Element<'a, Message, Theme, Renderer>>,
    menu: impl Into<Element<'a, Message, Theme, Renderer>>,
    submenu: Option<Element<'a, Message, Theme, Renderer>>,
    placement: OverlayPlacement,
    submenu_y_offset: f32,
    on_close: Message,
) -> Element<'a, Message, Theme, Renderer> {
    OverlayHost::new(base, menu, placement, None, Some(on_close))
        .with_submenu(submenu, submenu_y_offset)
        .into()
}
