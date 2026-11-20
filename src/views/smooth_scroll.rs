//! Framerate-independent smooth scrolling wrapper widget.
//!
//! Converts discrete `ScrollDelta::Lines` wheel ticks into smoothly interpolated
//! `ScrollDelta::Pixels` frame steps driven by `window::Event::RedrawRequested`,
//! while passing precision touchpad `ScrollDelta::Pixels` events through 1:1.

use iced::advanced::graphics::core::event::Status;
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::{window, Element, Event, Length, Rectangle, Size, Vector};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static SMOOTH_SCROLLING_ENABLED: AtomicBool = AtomicBool::new(true);

/// Enable or disable smooth mouse-wheel interpolation globally.
pub fn set_smooth_scrolling_enabled(enabled: bool) {
    SMOOTH_SCROLLING_ENABLED.store(enabled, Ordering::Relaxed);
}

/// Returns whether smooth mouse-wheel interpolation is currently enabled.
#[inline]
pub fn is_smooth_scrolling_enabled() -> bool {
    SMOOTH_SCROLLING_ENABLED.load(Ordering::Relaxed)
}

/// Target pixels scrolled per discrete mouse-wheel line tick (matches Iced's default).
pub const LINE_STEP_PX: f32 = 60.0;
/// Exponential decay rate (`1 - e^(-k * dt)`), giving ~160ms settle time with crisp response.
pub const SMOOTHING_SPEED: f32 = 16.0;
/// Residual momentum threshold below which scrolling snaps cleanly to `0.0`.
pub const STOP_THRESHOLD_PX: f32 = 0.25;
/// Maximum queued scroll momentum along an axis to keep rapid spins bounded.
pub const MAX_PENDING_PX: f32 = 2400.0;

const MIN_DT_SECS: f32 = 0.001;
const MAX_DT_SECS: f32 = 0.05;
const CONTINUOUS_GESTURE_WINDOW: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy)]
struct SmoothScrollState {
    pending_x: f32,
    pending_y: f32,
    last_frame: Option<Instant>,
    last_continuous_scroll: Option<Instant>,
    last_cursor: mouse::Cursor,
}

impl Default for SmoothScrollState {
    fn default() -> Self {
        Self {
            pending_x: 0.0,
            pending_y: 0.0,
            last_frame: None,
            last_continuous_scroll: None,
            last_cursor: mouse::Cursor::Unavailable,
        }
    }
}

impl SmoothScrollState {
    #[inline]
    fn has_momentum(&self) -> bool {
        self.pending_x.abs() > f32::EPSILON || self.pending_y.abs() > f32::EPSILON
    }

    #[inline]
    fn clear(&mut self) {
        self.pending_x = 0.0;
        self.pending_y = 0.0;
        self.last_frame = None;
    }
}

/// Returns `true` when a `ScrollDelta::Lines` delta contains fractional values
/// (characteristic of Windows Precision Touchpads and high-resolution smooth wheels).
#[inline]
pub fn is_fractional_line_delta(x: f32, y: f32) -> bool {
    x.fract().abs() > 1e-3 || y.fract().abs() > 1e-3
}

/// Computes the smoothed displacement step for a single axis and updates remaining momentum.
#[inline]
fn step_axis(pending: &mut f32, dt_secs: f32) -> f32 {
    if pending.abs() <= STOP_THRESHOLD_PX {
        let step = *pending;
        *pending = 0.0;
        step
    } else {
        let factor = 1.0 - (-SMOOTHING_SPEED * dt_secs).exp();
        let step = *pending * factor;
        *pending -= step;
        step
    }
}

/// Advances both axes of smooth-scroll momentum for a frame delta `dt_secs`.
#[inline]
pub fn step_smooth_scroll(pending_x: &mut f32, pending_y: &mut f32, dt_secs: f32) -> (f32, f32) {
    (step_axis(pending_x, dt_secs), step_axis(pending_y, dt_secs))
}

/// Accumulates a discrete wheel tick into an axis, cancelling residual opposite momentum.
#[inline]
fn accumulate_axis(pending: &mut f32, lines_delta: f32) {
    if lines_delta.abs() <= f32::EPSILON {
        return;
    }
    let impulse = lines_delta * LINE_STEP_PX;
    if pending.abs() > f32::EPSILON && pending.signum() != impulse.signum() {
        *pending = 0.0;
    }
    *pending = (*pending + impulse).clamp(-MAX_PENDING_PX, MAX_PENDING_PX);
}

/// Wrapper widget that smoothly interpolates discrete mouse-wheel scrolling
/// for any inner Iced [`iced::widget::Scrollable`].
pub struct SmoothScroll<'a, Message> {
    content: Element<'a, Message>,
}

impl<'a, Message> SmoothScroll<'a, Message> {
    pub fn new(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
        }
    }
}

impl<'a, Message: 'a> Widget<Message, iced::Theme, iced::Renderer> for SmoothScroll<'a, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SmoothScrollState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SmoothScrollState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        // Cancel any residual wheel momentum when programmatic scroll operations (like snap_to) run.
        let state = tree.state.downcast_mut::<SmoothScrollState>();
        state.clear();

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
    ) -> Status {
        let state = tree.state.downcast_mut::<SmoothScrollState>();

        match &event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if cursor == mouse::Cursor::Unavailable {
                    // Overlay opened or cursor left masked; stop momentum cleanly.
                    state.clear();
                    state.last_cursor = mouse::Cursor::Unavailable;
                } else if cursor.is_over(layout.bounds()) {
                    state.last_cursor = cursor;
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(layout.bounds()) =>
            {
                // Grabbing the scrollbar thumb cancels any active wheel momentum.
                state.clear();
            }
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x, y },
            }) if cursor.is_over(layout.bounds()) => {
                let now = Instant::now();
                let is_fractional = is_fractional_line_delta(*x, *y);
                let in_continuous_gesture = state
                    .last_continuous_scroll
                    .is_some_and(|t| now.saturating_duration_since(t) < CONTINUOUS_GESTURE_WINDOW);

                if !is_smooth_scrolling_enabled() || is_fractional || in_continuous_gesture {
                    // Precision touchpads, high-resolution wheels, or disabled smooth scrolling
                    // pass deltas through 1:1 without queueing decay momentum.
                    if is_fractional {
                        state.last_continuous_scroll = Some(now);
                    }
                    state.clear();
                } else {
                    state.last_continuous_scroll = None;
                    accumulate_axis(&mut state.pending_x, *x);
                    accumulate_axis(&mut state.pending_y, *y);
                    state.last_cursor = cursor;
                    if state.has_momentum() {
                        if state.last_frame.is_none() {
                            state.last_frame = Some(now);
                        }
                        shell.request_redraw(window::RedrawRequest::NextFrame);
                    }
                    return Status::Captured;
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { .. },
            }) => {
                // Precision touchpad gestures pass through 1:1 without queueing extra glide.
                state.last_continuous_scroll = Some(Instant::now());
                state.clear();
            }
            Event::Window(window::Event::RedrawRequested(now)) if state.has_momentum() => {
                let dt = state
                    .last_frame
                    .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
                    .unwrap_or(1.0 / 60.0)
                    .clamp(MIN_DT_SECS, MAX_DT_SECS);
                state.last_frame = Some(*now);

                let (step_x, step_y) =
                    step_smooth_scroll(&mut state.pending_x, &mut state.pending_y, dt);

                if step_x.abs() > f32::EPSILON || step_y.abs() > f32::EPSILON {
                    let synthetic_event = Event::Mouse(mouse::Event::WheelScrolled {
                        delta: mouse::ScrollDelta::Pixels {
                            x: step_x,
                            y: step_y,
                        },
                    });
                    let effective_cursor = if cursor.is_over(layout.bounds()) {
                        cursor
                    } else if state.last_cursor.is_over(layout.bounds()) {
                        state.last_cursor
                    } else {
                        mouse::Cursor::Available(layout.bounds().center())
                    };

                    let _ = self.content.as_widget_mut().on_event(
                        &mut tree.children[0],
                        synthetic_event,
                        layout,
                        effective_cursor,
                        renderer,
                        clipboard,
                        shell,
                        viewport,
                    );
                }

                if state.has_momentum() {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                } else {
                    state.last_frame = None;
                }
            }
            _ => {}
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
    ) -> Option<iced::advanced::overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, renderer, translation)
    }
}

impl<'a, Message: 'a> From<SmoothScroll<'a, Message>> for Element<'a, Message> {
    fn from(scroll: SmoothScroll<'a, Message>) -> Self {
        Element::new(scroll)
    }
}

/// Wraps any [`iced::widget::Scrollable`] with framerate-independent smooth wheel scrolling.
pub fn smooth_scroll<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    SmoothScroll::new(content).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_smooth_scroll_converges_to_exact_total_displacement() {
        let mut px = 0.0;
        let mut py = 0.0;
        accumulate_axis(&mut py, -3.0);
        assert!((py - (-180.0)).abs() < 1e-4);

        let mut total_y = 0.0;
        for _ in 0..120 {
            let (dx, dy) = step_smooth_scroll(&mut px, &mut py, 1.0 / 60.0);
            assert_eq!(dx, 0.0);
            total_y += dy;
            if py == 0.0 {
                break;
            }
        }

        assert_eq!(py, 0.0);
        assert!((total_y - (-180.0)).abs() < 1e-3);
    }

    #[test]
    fn test_smooth_scroll_framerate_independence() {
        // Two 120Hz half-steps should advance the exact same distance as one 60Hz step.
        let mut px_60 = 0.0;
        let mut py_60 = 180.0;
        let (_, step_60) = step_smooth_scroll(&mut px_60, &mut py_60, 1.0 / 60.0);

        let mut px_120 = 0.0;
        let mut py_120 = 180.0;
        let (_, s1) = step_smooth_scroll(&mut px_120, &mut py_120, 1.0 / 120.0);
        let (_, s2) = step_smooth_scroll(&mut px_120, &mut py_120, 1.0 / 120.0);

        assert!((step_60 - (s1 + s2)).abs() < 1e-3);
        assert!((py_60 - py_120).abs() < 1e-3);
    }

    #[test]
    fn test_smooth_scroll_reversal_cancels_opposing_momentum() {
        let mut pending = 0.0;
        accumulate_axis(&mut pending, 2.0);
        assert!((pending - 120.0).abs() < 1e-4);

        // Opposite tick must cancel residual positive momentum instead of fighting it.
        accumulate_axis(&mut pending, -1.0);
        assert!((pending - (-60.0)).abs() < 1e-4);
    }

    #[test]
    fn test_smooth_scroll_clamps_max_pending_momentum() {
        let mut pending = 0.0;
        accumulate_axis(&mut pending, -100.0);
        assert_eq!(pending, -MAX_PENDING_PX);

        accumulate_axis(&mut pending, 100.0);
        assert_eq!(pending, MAX_PENDING_PX);
    }

    #[test]
    fn test_fractional_line_delta_detection() {
        assert!(!is_fractional_line_delta(0.0, -1.0));
        assert!(!is_fractional_line_delta(0.0, 3.0));
        assert!(is_fractional_line_delta(0.0, -0.25));
        assert!(is_fractional_line_delta(0.125, 0.0));
    }
}
