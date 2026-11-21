//! Dedicated Playback Queue view component with Tidal-faithful sections
//! ("Playing now", "Next in queue", and "Next from <context>"), compact horizontal cards,
//! and vertical drag-and-drop reordering.

use api::{format_duration_secs, Track};
use audio::PlaybackStatus;
use iced::advanced::graphics::core::event::Status;
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::Clipboard;
use iced::advanced::Renderer as _;
use iced::border::Border;
use iced::widget::{button, column, container, horizontal_space, image, row, scrollable, text};
use iced::{
    window, Alignment, Background, Color, Element, Event, Length, Padding, Point, Rectangle,
    Shadow, Size, Vector,
};
use std::collections::HashMap;
use std::time::Instant;

use crate::icons;
use crate::message::Message;
use crate::pointer::with_pointer;
use crate::state::{CatalogState, PlaybackState, QueueDragSettle, QueueDragState, QueueSection};
use crate::theme;
use crate::views::context_menu::track_context_menu_area;

pub const QUEUE_SCROLLABLE_ID: &str = "queue_scrollable";
pub const QUEUE_CARD_HEIGHT: f32 = 58.0;
pub const QUEUE_CARD_GAP: f32 = 6.0;
pub const QUEUE_CARD_STRIDE: f32 = QUEUE_CARD_HEIGHT + QUEUE_CARD_GAP;

const NOW_PLAYING_CARD_HEIGHT: f32 = 66.0;
const NOW_PLAYING_COVER_SIZE: f32 = 48.0;
const UPCOMING_COVER_SIZE: f32 = 42.0;

const DRAG_ANIM_SPEED: f32 = 22.0;
const DRAG_SNAP_THRESHOLD_PX: f32 = 0.25;
const CARD_DRAG_THRESHOLD_PX: f32 = 5.0;
const AUTO_SCROLL_ZONE_PX: f32 = 48.0;
const AUTO_SCROLL_MAX_SPEED_PX_PER_SEC: f32 = 420.0;
const MIN_DT_SECS: f32 = 0.001;
const MAX_DT_SECS: f32 = 0.05;

#[derive(Debug, Default, Clone, Copy)]
struct CardPressOrDragState {
    pressed_pos: Option<Point>,
}

/// Interactive wrapper for an entire queue card:
/// - Inner icon buttons (`heart_btn`, `remove_btn`) still handle their own clicks first.
/// - A simple click+release anywhere else on the card plays the track.
/// - Holding left-click and dragging beyond `CARD_DRAG_THRESHOLD_PX` anywhere on the card
///   starts vertical drag reordering.
struct CardPressOrDrag<'a> {
    content: Element<'a, Message>,
    section: QueueSection,
    index: usize,
    is_dragging_this: bool,
    can_drag: bool,
    scroll_y: f32,
}

impl<'a> CardPressOrDrag<'a> {
    fn new(
        content: impl Into<Element<'a, Message>>,
        section: QueueSection,
        index: usize,
        is_dragging_this: bool,
        can_drag: bool,
        scroll_y: f32,
    ) -> Self {
        Self {
            content: content.into(),
            section,
            index,
            is_dragging_this,
            can_drag,
            scroll_y,
        }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for CardPressOrDrag<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<CardPressOrDragState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(CardPressOrDragState::default())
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
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> Status {
        let child_status = self.content.as_widget_mut().on_event(
            &mut tree.children[0],
            event.clone(),
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        let state = tree.state.downcast_mut::<CardPressOrDragState>();
        if child_status == Status::Captured {
            state.pressed_pos = None;
            return Status::Captured;
        }

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_over(layout.bounds()) {
                    state.pressed_pos = Some(pos);
                    return Status::Captured;
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(start_pos) = state.pressed_pos {
                    match cursor.position() {
                        Some(pos) => {
                            if self.can_drag
                                && (pos.x - start_pos.x).hypot(pos.y - start_pos.y)
                                    >= CARD_DRAG_THRESHOLD_PX
                            {
                                state.pressed_pos = None;
                                shell.publish(Message::QueueDragStart {
                                    section: self.section,
                                    index: self.index,
                                    start_y: start_pos.y - self.scroll_y,
                                    current_y: pos.y - self.scroll_y,
                                });
                                return Status::Captured;
                            }
                        }
                        None => {
                            state.pressed_pos = None;
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.pressed_pos.take().is_some() =>
            {
                if cursor.is_over(layout.bounds()) {
                    shell.publish(Message::QueuePlayItem {
                        section: self.section,
                        index: self.index,
                    });
                }
                return Status::Captured;
            }
            _ => {}
        }

        Status::Ignored
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.is_dragging_this {
            return mouse::Interaction::Grabbing;
        }
        let child_interaction = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        if child_interaction != mouse::Interaction::default() {
            return child_interaction;
        }
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

impl<'a> From<CardPressOrDrag<'a>> for Element<'a, Message> {
    fn from(card: CardPressOrDrag<'a>) -> Self {
        Element::new(card)
    }
}

/// Lightweight hover chrome for upcoming queue cards: highlights the full
/// card border and draws a crisp 2px Studio Teal left accent bar without filling
/// half the card behind the track info.
struct QueueCardHover<'a> {
    content: Element<'a, Message>,
    allow_hover: bool,
}

impl<'a> QueueCardHover<'a> {
    fn new(content: impl Into<Element<'a, Message>>, allow_hover: bool) -> Self {
        Self {
            content: content.into(),
            allow_hover,
        }
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for QueueCardHover<'a> {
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

        if self.allow_hover && cursor.is_over(layout.bounds()) {
            let bounds = layout.bounds();
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border {
                        color: Color::from_rgba(0.0, 0.749, 0.647, 0.42),
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    shadow: Shadow::default(),
                },
                Background::Color(Color::TRANSPARENT),
            );
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x,
                        y: bounds.y,
                        width: 2.0,
                        height: bounds.height,
                    },
                    border: Border::default(),
                    shadow: Shadow::default(),
                },
                Background::Color(theme::COLOR_ACCENT_TEAL),
            );
        }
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
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> Status {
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

    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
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

impl<'a> From<QueueCardHover<'a>> for Element<'a, Message> {
    fn from(hover: QueueCardHover<'a>) -> Self {
        Element::new(hover)
    }
}

/// Target vertical displacement for a non-dragged sibling at logical index `idx`.
pub fn target_sibling_offset(
    idx: usize,
    from_index: usize,
    target_index: usize,
    stride: f32,
) -> f32 {
    if from_index < target_index && idx > from_index && idx <= target_index {
        -stride
    } else if target_index < from_index && idx >= target_index && idx < from_index {
        stride
    } else {
        0.0
    }
}

/// Exponentially eases `current` toward `target` for frame delta `dt_secs`,
/// snapping cleanly when within `DRAG_SNAP_THRESHOLD_PX`.
pub fn step_drag_offset(current: f32, target: f32, dt_secs: f32) -> f32 {
    let diff = target - current;
    if diff.abs() <= DRAG_SNAP_THRESHOLD_PX {
        target
    } else {
        let factor = 1.0 - (-DRAG_ANIM_SPEED * dt_secs).exp();
        let next = current + diff * factor;
        if (target - next).abs() <= DRAG_SNAP_THRESHOLD_PX {
            target
        } else {
            next
        }
    }
}

/// Computes the per-frame auto-scroll delta (px) when `cursor_y` enters the
/// top or bottom `AUTO_SCROLL_ZONE_PX` edge zones of the scrollable viewport.
pub fn compute_auto_scroll_delta(
    cursor_y: f32,
    win_top: f32,
    win_bottom: f32,
    dt_secs: f32,
) -> f32 {
    if win_bottom <= win_top {
        return 0.0;
    }
    if cursor_y < win_top + AUTO_SCROLL_ZONE_PX {
        let ratio =
            ((win_top + AUTO_SCROLL_ZONE_PX - cursor_y) / AUTO_SCROLL_ZONE_PX).clamp(0.0, 1.0);
        -(AUTO_SCROLL_MAX_SPEED_PX_PER_SEC * ratio * dt_secs)
    } else if cursor_y > win_bottom - AUTO_SCROLL_ZONE_PX {
        let ratio =
            ((cursor_y - (win_bottom - AUTO_SCROLL_ZONE_PX)) / AUTO_SCROLL_ZONE_PX).clamp(0.0, 1.0);
        AUTO_SCROLL_MAX_SPEED_PX_PER_SEC * ratio * dt_secs
    } else {
        0.0
    }
}

/// Estimates total scrollable Y range of the Queue view before the first scroll event fires.
pub fn estimate_queue_max_scroll_y(
    has_current: bool,
    manual_len: usize,
    context_len: usize,
    viewport_h: f32,
) -> f32 {
    let mut sections = 0usize;
    let mut content_h = 26.0; // top: 2.0 + bottom: 24.0 padding
    if has_current {
        sections += 1;
        content_h += 16.0 + 8.0 + NOW_PLAYING_CARD_HEIGHT;
    }
    if manual_len > 0 {
        sections += 1;
        let list_h =
            manual_len as f32 * QUEUE_CARD_HEIGHT + (manual_len - 1) as f32 * QUEUE_CARD_GAP;
        content_h += 22.0 + 8.0 + list_h;
    }
    if context_len > 0 {
        sections += 1;
        let list_h =
            context_len as f32 * QUEUE_CARD_HEIGHT + (context_len - 1) as f32 * QUEUE_CARD_GAP;
        content_h += 16.0 + 8.0 + list_h;
    }
    if sections > 1 {
        content_h += (sections - 1) as f32 * 18.0;
    }
    let effective_vh = if viewport_h > 0.0 { viewport_h } else { 800.0 };
    (content_h - effective_vh).max(0.0)
}

#[derive(Debug, Default)]
struct QueueDragListState {
    offsets: HashMap<usize, f32>,
    last_frame: Option<Instant>,
    consumed_settle_gen: u64,
}

/// Virtualization-aware section container that animates sibling card reordering,
/// renders the dragged card floating on an elevated layer, and drives edge auto-scroll.
struct QueueDragList<'a> {
    section: QueueSection,
    total_rows: usize,
    indices: Vec<usize>,
    children: Vec<Element<'a, Message>>,
    drag_state: Option<QueueDragState>,
    settle: Option<QueueDragSettle>,
    current_scroll_y: f32,
    max_scroll_y: f32,
}

impl<'a> QueueDragList<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        section: QueueSection,
        total_rows: usize,
        items: Vec<(usize, Element<'a, Message>)>,
        drag_state: Option<QueueDragState>,
        settle: Option<QueueDragSettle>,
        current_scroll_y: f32,
        max_scroll_y: f32,
    ) -> Self {
        let mut indices = Vec::with_capacity(items.len());
        let mut children = Vec::with_capacity(items.len());
        for (idx, child) in items {
            indices.push(idx);
            children.push(child);
        }
        Self {
            section,
            total_rows,
            indices,
            children,
            drag_state,
            settle: settle.filter(|s| s.section == section),
            current_scroll_y,
            max_scroll_y,
        }
    }

    fn consume_settle(&self, state: &mut QueueDragListState) -> bool {
        if let Some(s) = self.settle {
            if s.generation != state.consumed_settle_gen {
                state.consumed_settle_gen = s.generation;
                if s.reset_sibling_offsets {
                    state.offsets.clear();
                }
                if s.initial_offset_y.abs() > DRAG_SNAP_THRESHOLD_PX {
                    state.offsets.insert(s.landed_index, s.initial_offset_y);
                }
                state.last_frame = None;
                return true;
            }
        }
        false
    }
}

impl<'a> Widget<Message, iced::Theme, iced::Renderer> for QueueDragList<'a> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<QueueDragListState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(QueueDragListState::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let total_height = if self.total_rows == 0 {
            0.0
        } else {
            self.total_rows as f32 * QUEUE_CARD_HEIGHT
                + self.total_rows.saturating_sub(1) as f32 * QUEUE_CARD_GAP
        };
        let child_limits = layout::Limits::new(
            Size::new(width, QUEUE_CARD_HEIGHT),
            Size::new(width, QUEUE_CARD_HEIGHT),
        );

        let mut nodes = Vec::with_capacity(self.children.len());
        for ((child, child_tree), &idx) in self
            .children
            .iter()
            .zip(tree.children.iter_mut())
            .zip(self.indices.iter())
        {
            let mut node = child
                .as_widget()
                .layout(child_tree, renderer, &child_limits);
            node.move_to_mut(Point::new(0.0, idx as f32 * QUEUE_CARD_STRIDE));
            nodes.push(node);
        }

        layout::Node::with_children(Size::new(width, total_height), nodes)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        for ((child, child_tree), child_layout) in self
            .children
            .iter()
            .zip(tree.children.iter_mut())
            .zip(layout.children())
        {
            child
                .as_widget()
                .operate(child_tree, child_layout, renderer, operation);
        }
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> Status {
        let state = tree.state.downcast_mut::<QueueDragListState>();
        if self.consume_settle(state) {
            shell.request_redraw(window::RedrawRequest::NextFrame);
        }

        let active_drag = self.drag_state.filter(|d| d.section == self.section);

        if let Event::Window(window::Event::RedrawRequested(now)) = &event {
            let dt = state
                .last_frame
                .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
                .unwrap_or(1.0 / 60.0)
                .clamp(MIN_DT_SECS, MAX_DT_SECS);

            let mut still_moving = false;
            state.offsets.retain(|&idx, _| idx < self.total_rows);

            if let Some(drag) = active_drag {
                state.offsets.remove(&drag.from_index);
                for &idx in &self.indices {
                    if idx == drag.from_index {
                        continue;
                    }
                    let target = target_sibling_offset(
                        idx,
                        drag.from_index,
                        drag.target_index,
                        QUEUE_CARD_STRIDE,
                    );
                    let current = state.offsets.get(&idx).copied().unwrap_or(0.0);
                    let next = step_drag_offset(current, target, dt);
                    if (next - target).abs() > f32::EPSILON {
                        still_moving = true;
                    }
                    if next.abs() > f32::EPSILON || target.abs() > f32::EPSILON {
                        state.offsets.insert(idx, next);
                    } else {
                        state.offsets.remove(&idx);
                    }
                }

                let win_top = viewport.y - self.current_scroll_y;
                let win_bottom = win_top + viewport.height;
                let auto_delta = compute_auto_scroll_delta(drag.current_y, win_top, win_bottom, dt);
                let can_auto_scroll = (auto_delta < -0.05 && self.current_scroll_y > 0.5)
                    || (auto_delta > 0.05
                        && (self.max_scroll_y <= 0.0
                            || self.current_scroll_y < self.max_scroll_y - 0.5));
                if can_auto_scroll {
                    shell.publish(Message::QueueDragAutoScroll(auto_delta));
                    still_moving = true;
                }
            } else {
                let keys: Vec<usize> = state.offsets.keys().copied().collect();
                for idx in keys {
                    let current = state.offsets.get(&idx).copied().unwrap_or(0.0);
                    let next = step_drag_offset(current, 0.0, dt);
                    if next.abs() > f32::EPSILON {
                        state.offsets.insert(idx, next);
                        still_moving = true;
                    } else {
                        state.offsets.remove(&idx);
                    }
                }
            }

            if still_moving {
                state.last_frame = Some(*now);
                shell.request_redraw(window::RedrawRequest::NextFrame);
            } else {
                state.last_frame = None;
            }
        }

        // Prevent accidental clicks or hover triggers on sibling cards while a drag is active.
        if self.drag_state.is_some() && matches!(event, Event::Mouse(_)) {
            return Status::Ignored;
        }

        let mut status = Status::Ignored;
        for ((child, child_tree), child_layout) in self
            .children
            .iter_mut()
            .zip(tree.children.iter_mut())
            .zip(layout.children())
        {
            let child_status = child.as_widget_mut().on_event(
                child_tree,
                event.clone(),
                child_layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if child_status == Status::Captured {
                status = Status::Captured;
            }
        }
        status
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.drag_state.is_some() {
            return mouse::Interaction::Grabbing;
        }

        for ((child, child_tree), child_layout) in self
            .children
            .iter()
            .zip(tree.children.iter())
            .zip(layout.children())
        {
            let interaction = child.as_widget().mouse_interaction(
                child_tree,
                child_layout,
                cursor,
                viewport,
                renderer,
            );
            if interaction != mouse::Interaction::default() {
                return interaction;
            }
        }
        mouse::Interaction::default()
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
        let state = tree.state.downcast_ref::<QueueDragListState>();
        let bounds = layout.bounds();
        let active_drag = self.drag_state.filter(|d| d.section == self.section);

        // 1. Draw recessed drop-slot placeholder at target_index.
        if let Some(drag) = active_drag {
            let slot_y = bounds.y + drag.target_index as f32 * QUEUE_CARD_STRIDE;
            let slot_bounds = Rectangle {
                x: bounds.x,
                y: slot_y,
                width: bounds.width,
                height: QUEUE_CARD_HEIGHT,
            };
            if slot_bounds.intersects(viewport) {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: slot_bounds,
                        border: Border {
                            color: Color::from_rgba(0.0, 0.749, 0.647, 0.35),
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                        shadow: Shadow::default(),
                    },
                    Background::Color(theme::COLOR_SURFACE_PANEL),
                );
            }
        }

        let sibling_cursor = if self.drag_state.is_some() {
            mouse::Cursor::Unavailable
        } else {
            cursor
        };

        // 2. Draw all non-dragged cards with smooth vertical translation.
        let mut dragged_entry: Option<(&Element<'a, Message>, &Tree, Layout<'_>)> = None;
        for (((child, child_tree), child_layout), &idx) in self
            .children
            .iter()
            .zip(tree.children.iter())
            .zip(layout.children())
            .zip(self.indices.iter())
        {
            if active_drag.is_some_and(|d| d.from_index == idx) {
                dragged_entry = Some((child, child_tree, child_layout));
                continue;
            }

            let dy = state.offsets.get(&idx).copied().unwrap_or(0.0);
            if dy.abs() > 0.05 {
                let shifted_viewport = Rectangle {
                    y: viewport.y - dy,
                    ..*viewport
                };
                if child_layout.bounds().intersects(&shifted_viewport) {
                    renderer.with_translation(Vector::new(0.0, dy), |renderer| {
                        child.as_widget().draw(
                            child_tree,
                            renderer,
                            theme,
                            style,
                            child_layout,
                            sibling_cursor,
                            &shifted_viewport,
                        );
                    });
                }
            } else if child_layout.bounds().intersects(viewport) {
                child.as_widget().draw(
                    child_tree,
                    renderer,
                    theme,
                    style,
                    child_layout,
                    sibling_cursor,
                    viewport,
                );
            }
        }

        // 3. Draw the dragged card last in an elevated layer so it floats above all siblings.
        if let (Some(drag), Some((child, child_tree, child_layout))) = (active_drag, dragged_entry)
        {
            let drag_y = drag.clamped_offset_y(self.current_scroll_y, QUEUE_CARD_STRIDE);
            let shifted_viewport = Rectangle {
                y: viewport.y - drag_y,
                ..*viewport
            };
            renderer.with_layer(*viewport, |renderer| {
                renderer.with_translation(Vector::new(0.0, drag_y), |renderer| {
                    child.as_widget().draw(
                        child_tree,
                        renderer,
                        theme,
                        style,
                        child_layout,
                        mouse::Cursor::Unavailable,
                        &shifted_viewport,
                    );
                });
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        let children: Vec<_> = self
            .children
            .iter_mut()
            .zip(tree.children.iter_mut())
            .zip(layout.children())
            .filter_map(|((child, child_tree), child_layout)| {
                child
                    .as_widget_mut()
                    .overlay(child_tree, child_layout, renderer, translation)
            })
            .collect();

        if children.is_empty() {
            None
        } else {
            Some(iced::advanced::overlay::Group::with_children(children).overlay())
        }
    }
}

impl<'a> From<QueueDragList<'a>> for Element<'a, Message> {
    fn from(list: QueueDragList<'a>) -> Self {
        Element::new(list)
    }
}

fn cover_thumbnail<'a>(
    catalog: &'a CatalogState,
    track: &'a Track,
    size: f32,
) -> Element<'a, Message> {
    let handle = track
        .album
        .as_ref()
        .and_then(|a| catalog.album_covers.get(&a.id));

    if let Some(h) = handle {
        container(
            image(h.clone())
                .width(Length::Fixed(size))
                .height(Length::Fixed(size))
                .content_fit(iced::ContentFit::Cover),
        )
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(theme::cover_placeholder)
        .into()
    } else {
        container(icons::icon(
            icons::ICON_ALBUM,
            size * 0.45,
            theme::COLOR_TEXT_MUTED,
        ))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .center_x(Length::Fixed(size))
        .center_y(Length::Fixed(size))
        .style(theme::cover_placeholder)
        .into()
    }
}

fn format_total_duration_summary(total_secs: u64) -> String {
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        format!("{secs}s")
    }
}

fn view_now_playing_card<'a>(
    catalog: &'a CatalogState,
    track: &'a Track,
    status: PlaybackStatus,
    text_max_w: f32,
) -> Element<'a, Message> {
    let is_liked = catalog.is_track_favorite(track.id);
    let cover = cover_thumbnail(catalog, track, NOW_PLAYING_COVER_SIZE);

    let title_str = theme::truncate_text(&track.title, text_max_w, 13.0);
    let subtitle_raw = if let Some(ref album) = track.album {
        format!("{} • {}", track.artists_display(), album.title)
    } else {
        track.artists_display()
    };
    let subtitle_str = theme::truncate_text(&subtitle_raw, text_max_w, 11.0);

    let info_col = column![
        container(
            text(title_str)
                .size(13)
                .font(theme::FONT_MONO)
                .shaping(theme::text_shaping(&track.title))
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_ACCENT_TEAL),
        )
        .height(Length::Fixed(18.0))
        .center_y(Length::Fixed(18.0))
        .clip(true),
        container(
            text(subtitle_str)
                .size(11)
                .font(theme::FONT_MONO)
                .shaping(theme::text_shaping(&subtitle_raw))
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_SECONDARY),
        )
        .height(Length::Fixed(16.0))
        .center_y(Length::Fixed(16.0))
        .clip(true),
    ]
    .spacing(3)
    .width(Length::Fill);

    let status_label = match status {
        PlaybackStatus::Playing => "Playing",
        PlaybackStatus::Paused => "Paused",
        PlaybackStatus::Buffering => "Buffering",
        PlaybackStatus::Stopped => "Stopped",
    };

    let status_badge = container(
        text(status_label)
            .size(10)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_ACCENT_TEAL),
    )
    .padding(Padding {
        top: 2.0,
        right: 6.0,
        bottom: 2.0,
        left: 6.0,
    })
    .style(theme::quality_badge_container);

    let heart_icon = if is_liked {
        icons::icon_hoverable(
            icons::ICON_HEART_FILLED,
            14.0,
            theme::COLOR_ACCENT_TEAL,
            theme::COLOR_ACCENT_TEAL_HOVER,
        )
    } else {
        icons::icon_hoverable(
            icons::ICON_HEART,
            14.0,
            theme::COLOR_TEXT_MUTED,
            theme::COLOR_TEXT_PRIMARY,
        )
    };
    let heart_btn = with_pointer(
        button(
            container(heart_icon)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .padding(0)
        .on_press(Message::ToggleFavoriteTrack(track.id))
        .style(theme::queue_icon_button),
    );

    let duration_text = container(
        text(format_duration_secs(track.duration))
            .size(11)
            .font(theme::FONT_MONO)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(theme::COLOR_TEXT_SECONDARY),
    )
    .width(Length::Fixed(46.0))
    .align_x(Alignment::End)
    .center_y(Length::Fixed(18.0));

    let teal_accent_bar = container(horizontal_space())
        .width(Length::Fixed(3.0))
        .height(Length::Fill)
        .style(theme::queue_drop_indicator);

    let body = row![
        teal_accent_bar,
        container(
            row![
                cover,
                info_col,
                row![status_badge, heart_btn, duration_text]
                    .spacing(12)
                    .align_y(Alignment::Center),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .width(Length::Fill),
        )
        .padding(Padding {
            top: 8.0,
            right: 14.0,
            bottom: 8.0,
            left: 11.0,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .center_y(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    let card = container(body)
        .width(Length::Fill)
        .height(Length::Fixed(NOW_PLAYING_CARD_HEIGHT))
        .style(theme::queue_now_playing_card);

    track_context_menu_area(card, track.clone())
}

#[allow(clippy::too_many_arguments)]
fn view_upcoming_queue_card<'a>(
    catalog: &'a CatalogState,
    track: &'a Track,
    section: QueueSection,
    index: usize,
    display_pos: usize,
    text_max_w: f32,
    is_dragging_this: bool,
    is_any_drag_active: bool,
    can_drag: bool,
) -> Element<'a, Message> {
    let is_manual = section == QueueSection::Manual;
    let is_liked = catalog.is_track_favorite(track.id);
    let cover = cover_thumbnail(catalog, track, UPCOMING_COVER_SIZE);

    let pos_label = container(
        text(format!("{display_pos:02}"))
            .size(10)
            .font(theme::FONT_MONO)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(theme::COLOR_TEXT_DISABLED),
    )
    .width(Length::Fixed(22.0))
    .center_y(Length::Fixed(16.0));

    let title_str = theme::truncate_text(&track.title, text_max_w, 12.0);
    let subtitle_raw = if let Some(ref album) = track.album {
        format!("{} • {}", track.artists_display(), album.title)
    } else {
        track.artists_display()
    };
    let subtitle_str = theme::truncate_text(&subtitle_raw, text_max_w, 11.0);

    let info_col = column![
        container(
            text(title_str)
                .size(12)
                .font(theme::FONT_MONO)
                .shaping(theme::text_shaping(&track.title))
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_PRIMARY),
        )
        .height(Length::Fixed(17.0))
        .center_y(Length::Fixed(17.0))
        .clip(true),
        container(
            text(subtitle_str)
                .size(11)
                .font(theme::FONT_MONO)
                .shaping(theme::text_shaping(&subtitle_raw))
                .wrapping(iced::widget::text::Wrapping::None)
                .color(theme::COLOR_TEXT_SECONDARY),
        )
        .height(Length::Fixed(15.0))
        .center_y(Length::Fixed(15.0))
        .clip(true),
    ]
    .spacing(2)
    .width(Length::Fill);

    let left_info = container(
        row![pos_label, cover, info_col]
            .spacing(10)
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(Padding {
        top: 8.0,
        right: 8.0,
        bottom: 8.0,
        left: 12.0,
    })
    .center_y(Length::Fill);

    let heart_icon = if is_liked {
        icons::icon_hoverable(
            icons::ICON_HEART_FILLED,
            14.0,
            theme::COLOR_ACCENT_TEAL,
            theme::COLOR_ACCENT_TEAL_HOVER,
        )
    } else {
        icons::icon_hoverable(
            icons::ICON_HEART,
            14.0,
            theme::COLOR_TEXT_MUTED,
            theme::COLOR_TEXT_PRIMARY,
        )
    };
    let heart_btn = with_pointer(
        button(
            container(heart_icon)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .padding(0)
        .on_press(Message::ToggleFavoriteTrack(track.id))
        .style(theme::queue_icon_button),
    );

    let duration_text = container(
        text(format_duration_secs(track.duration))
            .size(11)
            .font(theme::FONT_MONO)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(theme::COLOR_TEXT_MUTED),
    )
    .width(Length::Fixed(46.0))
    .align_x(Alignment::End)
    .center_y(Length::Fixed(18.0));

    let remove_btn = with_pointer(
        button(
            container(icons::icon_hoverable(
                icons::ICON_CLOSE,
                12.0,
                theme::COLOR_TEXT_MUTED,
                theme::COLOR_DANGER,
            ))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(24.0))
        .height(Length::Fixed(24.0))
        .padding(0)
        .on_press(Message::QueueRemoveItem { section, index })
        .style(theme::queue_icon_button),
    );

    let utility_actions = container(
        row![heart_btn, duration_text, remove_btn]
            .spacing(10)
            .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 0.0,
        left: 4.0,
    })
    .center_y(Length::Fill);

    let card = container(
        row![left_info, utility_actions]
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fixed(QUEUE_CARD_HEIGHT))
    .style(theme::queue_card_container(is_manual, is_dragging_this));

    let interactive_card = CardPressOrDrag::new(
        card,
        section,
        index,
        is_dragging_this,
        can_drag,
        catalog.queue_scroll_y,
    );
    let hoverable_card =
        QueueCardHover::new(interactive_card, !is_dragging_this && !is_any_drag_active);
    track_context_menu_area(hoverable_card, track.clone())
}

fn visible_context_window(
    scroll_y: f32,
    viewport_h: f32,
    offset_above_context: f32,
    total_rows: usize,
) -> (usize, usize) {
    if total_rows == 0 {
        return (0, 0);
    }
    let effective_h = if viewport_h > 0.0 { viewport_h } else { 800.0 };
    let relative_scroll = (scroll_y - offset_above_context).max(0.0);
    let first_visible = (relative_scroll / QUEUE_CARD_STRIDE).floor() as usize;
    let visible_rows = ((effective_h / QUEUE_CARD_STRIDE).ceil() as usize).max(1);
    let start_row = first_visible.saturating_sub(3).min(total_rows);
    let end_row = (first_visible + visible_rows + 5).min(total_rows);
    (start_row, end_row)
}

/// Renders the dedicated Playback Queue view.
pub fn view_queue<'a>(
    catalog: &'a CatalogState,
    playback: &'a PlaybackState,
) -> Element<'a, Message> {
    let available_width =
        (catalog.window_width - 220.0 - 48.0 - theme::SCROLLBAR_GUTTER).max(360.0);
    let text_max_w = (available_width - 230.0).max(120.0);

    let current_track = playback.current_track();
    let manual_upcoming = playback.queue.manual_upcoming();
    let context_upcoming = playback.queue.context_upcoming();
    let upcoming_count = manual_upcoming.len() + context_upcoming.len();
    let total_secs = playback.queue.total_upcoming_duration_secs();

    let summary_text = if upcoming_count == 0 {
        "No upcoming tracks".to_string()
    } else if upcoming_count == 1 {
        format!(
            "1 track up next • {}",
            format_total_duration_summary(total_secs)
        )
    } else {
        format!(
            "{upcoming_count} tracks up next • {}",
            format_total_duration_summary(total_secs)
        )
    };

    let mut header_row = row![
        column![
            text("Queue")
                .size(22)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_PRIMARY),
            text(summary_text)
                .size(11)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_MUTED),
        ]
        .spacing(4),
        horizontal_space(),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    if upcoming_count > 0 {
        let clear_all_btn = with_pointer(
            button(text("Clear queue").size(11).font(theme::FONT_MONO))
                .padding([6, 12])
                .on_press(Message::QueueClearUpcoming)
                .style(theme::queue_clear_button),
        );
        header_row = header_row.push(clear_all_btn);
    }

    if current_track.is_none() && upcoming_count == 0 {
        let empty_body = container(
            column![
                icons::icon(icons::ICON_QUEUE, 28.0, theme::COLOR_TEXT_DISABLED),
                text("Your queue is empty")
                    .size(13)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_SECONDARY),
                text("Play a track, album, or playlist, or choose \"Play next\" from any track menu.")
                    .size(11)
                    .font(theme::FONT_MONO)
                    .color(theme::COLOR_TEXT_MUTED),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);

        return container(
            column![header_row, empty_body]
                .spacing(16)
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
        .into();
    }

    let drag_state: Option<QueueDragState> = catalog.queue_drag;
    let is_any_drag_active = drag_state.is_some();
    let mut content_col = column![].spacing(18);
    let mut offset_above_context = 0.0_f32;

    // --- 1. Playing now ---
    if let Some(track) = current_track {
        let section_label = text("Playing now")
            .size(12)
            .font(theme::FONT_MONO)
            .color(theme::COLOR_TEXT_SECONDARY);
        let now_card = view_now_playing_card(catalog, track, playback.status, text_max_w);
        content_col = content_col.push(column![section_label, now_card].spacing(8));
        offset_above_context += 16.0 + 8.0 + NOW_PLAYING_CARD_HEIGHT + 18.0;
    }

    // --- 2. Next in queue (Manual priority queue) ---
    if !manual_upcoming.is_empty() {
        let manual_header = row![
            text(format!("Next in queue ({})", manual_upcoming.len()))
                .size(12)
                .font(theme::FONT_MONO)
                .color(theme::COLOR_TEXT_SECONDARY),
            horizontal_space(),
            with_pointer(
                button(text("Clear").size(10).font(theme::FONT_MONO))
                    .padding([3, 8])
                    .on_press(Message::QueueClearManual)
                    .style(theme::queue_clear_button),
            ),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let manual_can_drag = manual_upcoming.len() > 1;
        let manual_items: Vec<(usize, Element<'a, Message>)> = manual_upcoming
            .iter()
            .enumerate()
            .map(|(idx, track)| {
                let is_dragging_this = drag_state
                    .is_some_and(|d| d.section == QueueSection::Manual && d.from_index == idx);
                (
                    idx,
                    view_upcoming_queue_card(
                        catalog,
                        track,
                        QueueSection::Manual,
                        idx,
                        idx + 1,
                        text_max_w,
                        is_dragging_this,
                        is_any_drag_active,
                        manual_can_drag,
                    ),
                )
            })
            .collect();

        let manual_list = QueueDragList::new(
            QueueSection::Manual,
            manual_upcoming.len(),
            manual_items,
            drag_state,
            catalog.queue_drag_settle,
            catalog.queue_scroll_y,
            catalog.queue_max_scroll_y,
        );

        let manual_section_h = 22.0
            + 8.0
            + (manual_upcoming.len() as f32 * QUEUE_CARD_HEIGHT)
            + (manual_upcoming.len().saturating_sub(1) as f32 * QUEUE_CARD_GAP);
        offset_above_context += manual_section_h + 18.0;

        content_col = content_col.push(column![manual_header, manual_list].spacing(8));
    }

    // --- 3. Next from <context> (Virtualized) ---
    if !context_upcoming.is_empty() {
        let context_title = if let Some(label) = playback.queue.context_label() {
            format!("Next from {label}")
        } else {
            "Up next".to_string()
        };

        let context_header = text(context_title)
            .size(12)
            .font(theme::FONT_MONO)
            .shaping(theme::text_shaping(
                playback.queue.context_label().unwrap_or("Up next"),
            ))
            .color(theme::COLOR_TEXT_SECONDARY);

        let total_rows = context_upcoming.len();
        let (start_row, end_row) = visible_context_window(
            catalog.queue_scroll_y,
            catalog.queue_viewport_height,
            offset_above_context + 24.0,
            total_rows,
        );

        let pos_offset = manual_upcoming.len();
        let context_can_drag = total_rows > 1;
        let mut context_items: Vec<(usize, Element<'a, Message>)> = context_upcoming
            .iter()
            .enumerate()
            .skip(start_row)
            .take(end_row.saturating_sub(start_row))
            .map(|(idx, track)| {
                let is_dragging_this = drag_state
                    .is_some_and(|d| d.section == QueueSection::Context && d.from_index == idx);
                (
                    idx,
                    view_upcoming_queue_card(
                        catalog,
                        track,
                        QueueSection::Context,
                        idx,
                        pos_offset + idx + 1,
                        text_max_w,
                        is_dragging_this,
                        is_any_drag_active,
                        context_can_drag,
                    ),
                )
            })
            .collect();

        // Keep the dragged card mounted even if auto-scroll moves past its origin window.
        if let Some(drag) = drag_state.filter(|d| d.section == QueueSection::Context) {
            if (drag.from_index < start_row || drag.from_index >= end_row)
                && drag.from_index < context_upcoming.len()
            {
                let track = context_upcoming[drag.from_index];
                context_items.push((
                    drag.from_index,
                    view_upcoming_queue_card(
                        catalog,
                        track,
                        QueueSection::Context,
                        drag.from_index,
                        pos_offset + drag.from_index + 1,
                        text_max_w,
                        true,
                        is_any_drag_active,
                        context_can_drag,
                    ),
                ));
            }
        }

        let context_list = QueueDragList::new(
            QueueSection::Context,
            total_rows,
            context_items,
            drag_state,
            catalog.queue_drag_settle,
            catalog.queue_scroll_y,
            catalog.queue_max_scroll_y,
        );

        content_col = content_col.push(column![context_header, context_list].spacing(8));
    }

    let scroll_body = crate::views::smooth_scroll(
        scrollable(container(content_col).width(Length::Fill).padding(Padding {
            top: 2.0,
            right: theme::SCROLLBAR_GUTTER,
            bottom: 24.0,
            left: 0.0,
        }))
        .id(iced::widget::scrollable::Id::new(QUEUE_SCROLLABLE_ID))
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(theme::slick_scrollable_direction())
        .style(theme::slick_scrollable)
        .on_scroll(Message::QueueScrolled),
    );

    container(
        column![header_row, scroll_body]
            .spacing(14)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_target_sibling_offset_downward_and_upward() {
        let stride = QUEUE_CARD_STRIDE;
        // Dragging index 1 down to index 3: indices 2 and 3 shift up by -stride.
        assert_eq!(target_sibling_offset(0, 1, 3, stride), 0.0);
        assert_eq!(target_sibling_offset(1, 1, 3, stride), 0.0);
        assert_eq!(target_sibling_offset(2, 1, 3, stride), -stride);
        assert_eq!(target_sibling_offset(3, 1, 3, stride), -stride);
        assert_eq!(target_sibling_offset(4, 1, 3, stride), 0.0);

        // Dragging index 3 up to index 1: indices 1 and 2 shift down by +stride.
        assert_eq!(target_sibling_offset(0, 3, 1, stride), 0.0);
        assert_eq!(target_sibling_offset(1, 3, 1, stride), stride);
        assert_eq!(target_sibling_offset(2, 3, 1, stride), stride);
        assert_eq!(target_sibling_offset(3, 3, 1, stride), 0.0);
    }

    #[test]
    fn test_drag_offset_interpolation_converges_and_snaps() {
        let mut pos = 0.0_f32;
        let target = 64.0_f32;
        for _ in 0..30 {
            pos = step_drag_offset(pos, target, 1.0 / 60.0);
        }
        assert!((pos - target).abs() <= DRAG_SNAP_THRESHOLD_PX);
        assert_eq!(pos, target);
    }

    #[test]
    fn test_compute_auto_scroll_delta_edge_zones() {
        let top = 100.0;
        let bottom = 600.0;
        let dt = 1.0 / 60.0;

        assert_eq!(compute_auto_scroll_delta(300.0, top, bottom, dt), 0.0);
        assert!(compute_auto_scroll_delta(110.0, top, bottom, dt) < 0.0);
        assert!(compute_auto_scroll_delta(590.0, top, bottom, dt) > 0.0);
    }
}
