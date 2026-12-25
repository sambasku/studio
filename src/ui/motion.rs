//! Small movements: a page or a new item fades in, a changed icon pops, and work in progress keeps moving.
use super::theme::*;
use super::widgets::icon;
use gpui::*;
use std::time::{Duration, Instant};

fn quick(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(|t| 1. - (1. - t).powi(3))
}

pub fn fade<E: Styled + IntoElement + 'static>(e: E, id: impl Into<ElementId>) -> AnimationElement<E> {
    e.with_animation(id, quick(160), |e, t| e.opacity(t))
}

/// Fade in while moving up into place. It plays again when `id` changes.
pub fn rise<E: Styled + IntoElement + 'static>(e: E, id: impl Into<ElementId>, by: f32) -> AnimationElement<E> {
    e.with_animation(id, quick(200), move |e, t| e.opacity(t).top(px(by * (1. - t))))
}

/// Grow from nothing to its height.
pub fn unfold(e: Div, id: &'static str, height: f32) -> AnimationElement<Div> {
    e.with_animation(id, quick(200), move |e, t| e.h(px(height * t)))
}

/// An icon that jumps in when it appears or changes.
pub fn pop(glyph: &'static str, size: f32, color: u32) -> Div {
    let jump = |t: f32| 0.5 + 0.5 * t + 0.25 * (t * std::f32::consts::PI).sin();
    div().size(px(size)).flex().flex_none().items_center().justify_center().child(
        icon(glyph, size, color).with_animation(glyph, quick(260), move |e, t| e.size(px(size * jump(t)))),
    )
}

/// Time between two positions of the spinner. A render takes minutes, and drawing at the full rate of the screen
/// all that time would cost the render a good part of a processor core.
pub const SPIN: Duration = Duration::from_millis(80);

/// Something is running since `started`; the caller draws again every SPIN.
pub fn spinner(size: f32, started: Instant) -> impl IntoElement {
    let turn = (started.elapsed().as_millis() / SPIN.as_millis() % 12) as f32 / 12.;
    icon("spin", size, YELLOW).with_transformation(Transformation::rotate(percentage(turn)))
}

/// Three bars that dance while a sound plays.
pub fn equalizer() -> impl IntoElement {
    div().h(px(12.)).flex().flex_none().items_center().gap(px(2.)).with_animation(
        "equalizer",
        Animation::new(Duration::from_millis(1100)).repeat(),
        |e, t| {
            e.children([(0., 2.), (0.35, 3.), (0.7, 2.)].map(|(shift, speed)| {
                let wave = ((t * speed + shift) * std::f32::consts::TAU).sin();
                div().w(px(2.)).h(px(7. + 4. * wave)).rounded_full().bg(rgb(YELLOW))
            }))
        },
    )
}
