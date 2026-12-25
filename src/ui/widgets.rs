//! The few controls every page shares, shaped after Togok's.
use super::motion::pop;
use super::theme::*;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{Enter, Input, InputState};
use gpui_component::scroll::ScrollbarHandle;
use gpui_component::text::TextViewStyle;
use gpui_component::tooltip::Tooltip;

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    /// the one thing to do next
    Main,
    Plain,
    /// only text until the pointer is on it
    Quiet,
}

/// The most lines a field for writing shows before it scrolls.
pub const LINES: usize = 8;

/// A field that grows with what is written. Enter calls `done`, and Shift+Enter begins a new line.
pub fn writing(input: &Entity<InputState>, done: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    div().w_full().capture_action(move |enter: &Enter, window, cx| {
        // see `new_line_key`
        if !enter.secondary {
            cx.stop_propagation();
            done(window, cx);
        }
    })
    .child(Input::new(input).w_full().text_size(px(12.5)))
}

/// Told apart from Enter alone by `secondary`.
pub fn new_line_key() -> KeyBinding {
    KeyBinding::new("shift-enter", Enter { secondary: true }, Some("Input"))
}

pub fn icon(name: &'static str, size: f32, color: u32) -> Svg {
    svg().path(name).size(px(size)).flex_none().text_color(rgb(color))
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, glyph: Option<&'static str>, look: Look) -> Stateful<Div> {
    let ink = match look {
        Look::Main => INK,
        Look::Plain => TEXT,
        Look::Quiet => DIM,
    };
    let id = id.into();
    let base = div()
        .id(id.clone())
        .debug_selector(|| id.to_string())
        .h(px(24.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .rounded(px(6.))
        .text_size(px(12.))
        .whitespace_nowrap()
        .text_color(rgb(ink))
        .children(glyph.map(|g| pop(g, 12., ink)))
        .child(label.into());
    match look {
        Look::Main => base.px(px(12.)).font_weight(FontWeight::SEMIBOLD).bg(rgb(YELLOW)),
        Look::Plain => base.bg(rgb(RAISED)).hover(|s| s.bg(rgb(LINE))),
        Look::Quiet => base.hover(|s| s.bg(rgb(RAISED)).text_color(rgb(TEXT))),
    }
}

/// A tab; the open one has a box and a yellow icon.
pub fn pill(id: &'static str, glyph: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(|| id.into())
        .h(px(22.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(px(6.))
        .text_size(px(12.))
        .text_color(rgb(if on { TEXT } else { DIM }))
        .map(|d| if on { d.bg(rgb(ACTIVE)) } else { d.hover(|s| s.text_color(rgb(TEXT))) })
        .children((!glyph.is_empty()).then(|| {
            if on { pop(glyph, 13., YELLOW).into_any_element() } else { icon(glyph, 13., DIM).into_any_element() }
        }))
        .child(label)
}

pub fn icon_button(id: impl Into<ElementId>, glyph: &'static str, tip: impl Into<SharedString>) -> Stateful<Div> {
    lit_button(id, glyph, tip, DIM)
}

/// An icon button in a color of its own, for the controls of a player.
pub fn lit_button(id: impl Into<ElementId>, glyph: &'static str, tip: impl Into<SharedString>, color: u32) -> Stateful<Div> {
    let id = id.into();
    div()
        .id(id.clone())
        .debug_selector(|| id.to_string())
        .size(px(22.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .hover(|s| s.bg(rgb(LINE)))
        .child(pop(glyph, 13., color))
        .tip(tip)
}

/// The full text of something that is shown shortened.
pub trait Tip: StatefulInteractiveElement + Sized {
    fn tip(self, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        self.tooltip(move |window, cx| {
            let text = text.clone();
            Tooltip::element(move |_, _| div().max_w(px(300.)).text_size(px(11.5)).line_height(px(15.)).child(text.clone()))
                .build(window, cx)
        })
    }
}
impl Tip for Stateful<Div> {}

/// A click handler, or a dimmed control when it cannot be used now.
pub trait Clickable: StatefulInteractiveElement + Styled + Sized {
    fn click_if(self, on: bool, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        if on { self.cursor_pointer().active(|s| s.opacity(0.7).top(px(1.))).on_click(f) } else { self.opacity(0.4) }
    }
    fn click(self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click_if(true, f)
    }
}
impl Clickable for Stateful<Div> {}

/// `tip` explains what the short title cannot; it may be empty.
pub fn heading(glyph: &'static str, text: &'static str, tip: &'static str) -> Stateful<Div> {
    div()
        .id(text)
        .when(!tip.is_empty(), |d| d.tip(tip))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icon(glyph, 13., YELLOW))
        .child(text)
}

pub fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.5)).line_height(px(15.)).text_color(rgb(DIM)).child(text.into())
}

pub fn checkbox(done: bool) -> Div {
    div()
        .size(px(15.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(rgb(if done { YELLOW } else { DIM }))
        .when(done, |d| d.bg(rgb(YELLOW)).child(pop("check", 11., INK)))
}

/// A short fact on a soft background: a version, a commit hash, a count.
pub fn chip(text: impl Into<SharedString>) -> Div {
    div().flex_none().px(px(5.)).rounded(px(4.)).bg(rgb(ACTIVE)).text_size(px(10.5)).line_height(px(16.)).text_color(rgb(DIM)).child(text.into())
}

/// The arrow of something that opens; it points down when it is open.
pub fn arrow(open: bool) -> Div {
    pop(if open { "down" } else { "right" }, 11., DIM)
}

/// A block of code or output; `scrolls` finishes it.
pub fn code_block(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .max_h(px(260.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(6.))
        .bg(rgb(SIDE))
        .font_family(code())
        .text_size(px(11.))
        .line_height(px(16.))
        .text_color(rgb(DIM))
}

/// The bar under a page: what is going on at the left, what to do at the right.
pub fn footer(text: impl Into<SharedString>, tip: impl Into<SharedString>) -> Div {
    let tip = tip.into();
    div()
        .h(px(FOOTER))
        .px(px(20.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .border_t_1()
        .border_color(rgb(LINE))
        .child(
            div().id("status").flex_1().min_w_0().when(!tip.is_empty(), |d| d.tip(tip)).child(note(text).one_line()),
        )
}
pub const FOOTER: f32 = 44.;

/// One line that ends in "..." when it does not fit. gpui 0.2 keeps the first, unlimited measurement of text that
/// never wraps, so `truncate()` only cuts it off; a clamp to one line is measured again at the real width.
pub trait OneLine: Styled + Sized {
    fn one_line(self) -> Self {
        self.lines(1)
    }
    fn lines(self, n: usize) -> Self {
        self.overflow_hidden().text_ellipsis().line_clamp(n)
    }
}
impl OneLine for Div {}

/// How Markdown looks. Its headings do not wrap, so they stay small enough for one line.
pub fn reading(gap: f32) -> TextViewStyle {
    TextViewStyle { is_dark: true, paragraph_gap: rems(gap), ..Default::default() }.heading_font_size(|level, _| {
        px(match level {
            1 => 16.,
            2 => 14.5,
            _ => 13.,
        })
    })
}

/// A box whose content scrolls up and down, with a mark at its right edge that shows how much there is and where this
/// is. The mark is only to look at, so it never takes a click from what is under it.
pub trait Scrolls {
    fn scrolls(self) -> Div;
}

impl Scrolls for Stateful<Div> {
    fn scrolls(mut self) -> Div {
        let mut outer = div();
        let (own, out) = (self.style(), outer.style());
        // the place and the look of the box belong to what stays, the inside to what moves
        macro_rules! give {
            ($($name:ident),+) => { $(std::mem::swap(&mut out.$name, &mut own.$name);)+ };
        }
        give!(size, min_size, max_size, margin, flex_grow, flex_shrink, flex_basis, align_self);
        give!(background, border_widths, border_color, border_style, corner_radii);
        outer.relative().flex().flex_col().overflow_hidden().child(Moving(self))
    }
}

#[derive(IntoElement)]
struct Moving(Stateful<Div>);

impl RenderOnce for Moving {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.0.interactivity().element_id.clone().unwrap_or("moving".into());
        let handle = window.use_keyed_state(id, cx, |_, _| ScrollHandle::default()).read(cx).clone();
        let fit = |d: Div| d.flex_grow().flex_shrink().min_h_0();
        fit(div().relative().flex().flex_col())
            .child(self.0.flex_grow().flex_shrink().min_h_0().overflow_y_scroll().track_scroll(&handle))
            .child(scroll_mark(&handle))
    }
}

/// For a list, which brings its own handle. It goes over the list, into a box that is `relative`.
pub fn scroll_mark<H: ScrollbarHandle + Clone>(handle: &H) -> impl IntoElement + use<H> {
    let handle = handle.clone();
    canvas(
        |_, _, _| (),
        move |place, _, window, _| {
            let (view, all) = (place.size.height, handle.content_size().height);
            let more = all - view;
            if more < px(2.) || view < px(30.) {
                return;
            }
            let place = place.inset(px(3.));
            let view = place.size.height;
            let long = (view * (view / all)).max(px(24.)).min(view);
            let far = (-handle.offset().y / more).clamp(0., 1.);
            let at = point(place.origin.x, place.origin.y + (view - long) * far);
            window.paint_quad(fill(Bounds::new(at, size(place.size.width, long)), rgb(MARK)).corner_radii(px(2.)));
        },
    )
    .absolute()
    .top_0()
    .bottom_0()
    .right_0()
    .w(px(10.))
}
