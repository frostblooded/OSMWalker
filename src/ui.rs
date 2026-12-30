//! Hand-drawn chrome in the "Clean cards" look (`docs/design-system.md`): rounded rects, faked
//! shadows, cards, pills, text, switches, buttons, and `Column`, the debug window's immediate-mode
//! layout. Every layout is a pure function of a `Measure`, so tests check the rects without a window.
#![cfg_attr(not(debug_assertions), allow(dead_code))]

use macroquad::models::{Mesh, Vertex, draw_mesh};
use macroquad::prelude::*;
use osm_walker::places::{PlaceId, PlaceKind, Places};
use osm_walker::style::{self, hex, rgba};

use crate::area_map::HALO;
use crate::art::{self, Picture};
use crate::face::{self, Emotion, Pose};
use crate::label_draw::{LabelFont, Weight};
use crate::menu::Menu;
use crate::{OFF_WINDOW, pixel};

/// The chrome's type sizes. `FIGURE` and `LEAD` are only for Bold on the shop page.
pub const FIGURE: u16 = 20;
pub const TITLE: u16 = 17;
pub const LEAD: u16 = 15;
pub const BODY: u16 = 13;
pub const CAPTION: u16 = 11;
/// Card padding, and the margin from every window edge to cards and pills.
pub const PAD: f32 = 12.0;
pub const MARGIN: f32 = 12.0;
pub const CARD_RADIUS: f32 = 12.0;
/// Buttons and the Debug pill.
pub const BUTTON_RADIUS: f32 = 8.0;
/// How far the lower edge of a card, button or pill hangs below its rect.
pub const EDGE_H: f32 = 3.0;
pub const CONTROL_RADIUS: f32 = 6.0;
/// Buttons, fields and switch rows.
pub const CONTROL_H: f32 = 28.0;
pub const SWITCH_W: f32 = 36.0;
pub const SWITCH_H: f32 = 20.0;
/// How far the segmented control's cells sit inside its track.
const SEGMENTED_INSET: f32 = 3.0;
const CORNER_SEGMENTS: usize = 6;
/// Sideways padding inside buttons.
const BUTTON_PAD: f32 = 10.0;

/// A text measure: width in pixels of a text at a size and weight.
pub type Measure<'a> = &'a dyn Fn(&str, u16, Weight) -> f32;

/// The baseline that centres `size` text (its capitals) on `centre_y`.
pub fn baseline(centre_y: f32, size: u16) -> f32 {
    (centre_y + size as f32 * 0.36).round()
}

/// `r` shrunk by `by` on every side.
pub fn inset(r: Rect, by: f32) -> Rect {
    Rect::new(r.x + by, r.y + by, r.w - 2.0 * by, r.h - 2.0 * by)
}

/// The outline of a rounded rect, `CORNER_SEGMENTS` steps per corner, clockwise from the top left.
pub fn rounded_points(r: Rect, radius: f32) -> Vec<Vec2> {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let centres = [
        vec2(r.x + radius, r.y + radius),
        vec2(r.right() - radius, r.y + radius),
        vec2(r.right() - radius, r.bottom() - radius),
        vec2(r.x + radius, r.bottom() - radius),
    ];
    let mut points = Vec::with_capacity(4 * (CORNER_SEGMENTS + 1));
    for (corner, centre) in centres.into_iter().enumerate() {
        let start = std::f32::consts::PI * (1.0 + corner as f32 / 2.0);
        for step in 0..=CORNER_SEGMENTS {
            let angle = start + std::f32::consts::FRAC_PI_2 * step as f32 / CORNER_SEGMENTS as f32;
            points.push(centre + radius * vec2(angle.cos(), angle.sin()));
        }
    }
    points
}

/// One triangle fan from the centre, so a translucent colour never overlaps itself.
pub fn rounded_rect(r: Rect, radius: f32, color: Color) {
    let r = pixel::round_rect(r);
    let outline = rounded_points(r, radius);
    let vertex = |p: &Vec2| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, color);
    let n = outline.len() as u16;
    draw_mesh(&Mesh {
        vertices: [r.center()].iter().chain(&outline).map(vertex).collect(),
        indices: (0..n).flat_map(|i| [0, i + 1, (i + 1) % n + 1]).collect(),
        texture: None,
    });
}

/// Faked soft shadow: `layers` rounded rects, layer i offset down by i and grown by i.
pub fn shadow(r: Rect, radius: f32, layers: u32, alpha: f32) {
    for i in 1..=layers {
        let g = i as f32;
        let layer = Rect::new(r.x - g, r.y, r.w + 2.0 * g, r.h + 2.0 * g);
        rounded_rect(layer, radius + g, rgba(style::SHADOW, alpha));
    }
}

/// `r` moved down by `by`.
pub fn lower(r: Rect, by: f32) -> Rect {
    r.offset(vec2(0.0, by))
}

/// A card: the debug window, the hover card, the Esc menu, the side panel in a small window.
pub fn card(r: Rect) {
    filled_card(r, hex(style::SURFACE), hex(style::EDGE));
}

/// A card in `fill` with its lower edge in `edge`: the bar, which an arrival tints.
pub fn filled_card(r: Rect, fill: Color, edge: Color) {
    for (grown, down, alpha) in [(4.0, 7.0, 0.04), (3.0, 6.0, 0.04), (2.0, 5.0, 0.05)] {
        let layer = lower(inset(r, -grown), down);
        rounded_rect(layer, CARD_RADIUS + grown, rgba(style::SHADOW, alpha));
    }
    rounded_rect(lower(r, EDGE_H), CARD_RADIUS, edge);
    rounded_rect(r, CARD_RADIUS, fill);
}

/// A corner pill: the Debug button.
fn pill(r: Rect) {
    shadow(r, BUTTON_RADIUS, 2, 0.06);
    rounded_rect(lower(r, EDGE_H), BUTTON_RADIUS, hex(style::EDGE));
    rounded_rect(r, BUTTON_RADIUS, hex(style::SURFACE));
}

/// How a text looks: size, weight and colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look(pub u16, pub Weight, pub Color);

/// Body text in `rgb`.
pub fn body(rgb: u32) -> Look {
    Look(BODY, Weight::Regular, hex(rgb))
}

/// SemiBold Body text in `rgb`.
pub fn strong(rgb: u32) -> Look {
    Look(BODY, Weight::SemiBold, hex(rgb))
}

/// Caption text in `rgb`.
pub fn caption(rgb: u32) -> Look {
    Look(CAPTION, Weight::Regular, hex(rgb))
}

/// `s` from `x`, its capitals centred on `centre_y`.
pub fn text(font: &LabelFont, s: &str, x: f32, centre_y: f32, look: Look) {
    text_on(font, s, x, baseline(centre_y, look.0), look);
}

/// `s` from `x` on `baseline`, so texts of different sizes line up.
pub fn text_on(font: &LabelFont, s: &str, x: f32, baseline: f32, look: Look) {
    let Look(size, weight, color) = look;
    let params = TextParams {
        font: Some(font.font(s, weight)),
        font_size: size,
        color,
        ..Default::default()
    };
    draw_text_ex(s, pixel::round(x), pixel::round(baseline), params);
}

/// Text whose right edge sits at `right`, so changing numbers keep it still.
pub fn text_right(font: &LabelFont, s: &str, right: f32, centre_y: f32, look: Look) {
    let x = right - font.measure(s, look.0, look.1);
    text(font, s, x, centre_y, look);
}

pub fn text_centred(font: &LabelFont, s: &str, r: Rect, look: Look) {
    let x = r.x + (r.w - font.measure(s, look.0, look.1)) / 2.0;
    text(font, s, x, r.y + r.h / 2.0, look);
}

/// Runs `draw` with everything it draws `scale` times as large around `at`.
pub fn grown(at: Vec2, scale: f32, draw: impl FnOnce()) {
    let (to, from) = (at.extend(0.0), (-at).extend(0.0));
    let scale = Mat4::from_scale(vec3(scale, scale, 1.0));
    let matrix = Mat4::from_translation(to) * scale * Mat4::from_translation(from);
    unsafe { get_internal_gl() }
        .quad_gl
        .push_model_matrix(matrix);
    draw();
    unsafe { get_internal_gl() }.quad_gl.pop_model_matrix();
}

/// Tracking of section headings, in ems.
const HEADING_TRACKING: f32 = 0.06;

/// A section heading's characters and their x offsets: uppercase, Caption SemiBold, tracked.
pub fn heading_glyphs(s: &str, measure: Measure) -> (Vec<(String, f32)>, f32) {
    let mut x = 0.0;
    let mut glyphs = Vec::new();
    for c in s.to_uppercase().chars() {
        let c = c.to_string();
        let advance = measure(&c, CAPTION, Weight::SemiBold) + HEADING_TRACKING * CAPTION as f32;
        glyphs.push((c, x));
        x += advance;
    }
    (glyphs, x)
}

pub fn heading(font: &LabelFont, s: &str, x: f32, baseline: f32) {
    let look = Look(CAPTION, Weight::SemiBold, hex(style::TEXT_SUBTLE));
    for (c, dx) in heading_glyphs(s, &font.measurer()).0 {
        text_on(font, &c, x + dx, baseline, look);
    }
}

/// `s`, cut with "…" to fit `max` pixels.
pub fn ellipsize(s: &str, max: f32, measure: &dyn Fn(&str) -> f32) -> String {
    if measure(s) <= max {
        return s.to_string();
    }
    let mut chars: Vec<char> = s.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let cut: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
        if measure(&cut) <= max {
            return cut;
        }
    }
    "…".to_string()
}

pub fn divider(x: f32, y: f32, w: f32) {
    let r = pixel::round_rect(Rect::new(x, y, w, 1.0));
    draw_rectangle(r.x, r.y, r.w, pixel::hairline(), hex(style::HAIRLINE));
}

/// An 8 px dot before a value.
pub fn status_dot(centre: Vec2, rgb: u32) {
    draw_circle(centre.x, centre.y, 4.0, hex(rgb));
}

/// Centre of a switch's knob: 2 px in from the left when off, from the right when on.
pub fn switch_knob(track: Rect, on: bool) -> Vec2 {
    let r = track.h / 2.0 - 2.0;
    let (off_x, on_x) = (track.x + 2.0 + r, track.right() - 2.0 - r);
    vec2(if on { on_x } else { off_x }, track.y + track.h / 2.0)
}

/// The switch track at the right end of `r`.
pub fn switch_track(r: Rect) -> Rect {
    let y = r.y + (r.h - SWITCH_H) / 2.0;
    Rect::new(r.right() - SWITCH_W, y, SWITCH_W, SWITCH_H)
}

pub fn switch(track: Rect, on: bool) {
    let track = pixel::round_rect(track);
    let rgb = if on { style::ACCENT } else { style::SWITCH_OFF };
    rounded_rect(track, track.h / 2.0, hex(rgb));
    let knob = switch_knob(track, on);
    draw_circle(knob.x, knob.y, track.h / 2.0 - 2.0, hex(style::SURFACE));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ButtonKind {
    Secondary,
    /// At most one per view.
    Primary,
    /// Waiting for a map click.
    Armed,
    /// Never hovers, and a press on it does nothing.
    Disabled,
}

/// The colours of a raised control: a button, an icon toggle.
#[derive(Clone, Copy)]
pub struct Face {
    pub fill: u32,
    pub border: Option<u32>,
    pub edge: Option<u32>,
    pub ink: u32,
}

impl ButtonKind {
    pub fn face(self) -> Face {
        use style::*;
        let (fill, border, edge, ink) = match self {
            ButtonKind::Secondary => (SURFACE, Some(CONTROL_EDGE), Some(CONTROL_EDGE), TEXT),
            ButtonKind::Primary => (ACCENT, None, Some(ACCENT_EDGE), SURFACE),
            ButtonKind::Armed => (ACCENT_TINT, Some(ACCENT), Some(ACCENT), ACCENT_STRONG),
            ButtonKind::Disabled => (DISABLED, None, None, TEXT_SUBTLE),
        };
        Face {
            fill,
            border,
            edge,
            ink,
        }
    }
}

/// How much of its light a pointed at control keeps.
const HOVER_DIM: f32 = 0.93;

/// Draws a raised control at `r`, darker when `hovered`, pressed in while the mouse is held on it.
/// Gives where its face is now and the colour of what goes on it.
pub fn raised(r: Rect, face: Face, hovered: bool) -> (Rect, Color) {
    let held = hovered && is_mouse_button_down(MouseButton::Left);
    raised_held(r, face, hovered, held)
}

/// `raised` for a control that knows itself whether it is `held`.
pub fn raised_held(r: Rect, face: Face, hovered: bool, held: bool) -> (Rect, Color) {
    let color = |rgb| {
        let c = hex(rgb);
        let light = if hovered { HOVER_DIM } else { 1.0 };
        Color {
            r: c.r * light,
            g: c.g * light,
            b: c.b * light,
            a: c.a,
        }
    };
    let mut at = r;
    if let Some(edge) = face.edge {
        rounded_rect(lower(r, EDGE_H), BUTTON_RADIUS, color(edge));
        at = lower(r, if held { EDGE_H - 1.0 } else { 0.0 });
    }
    match face.border {
        Some(border) => bordered_in(at, BUTTON_RADIUS, color(face.fill), color(border)),
        None => rounded_rect(at, BUTTON_RADIUS, color(face.fill)),
    }
    (at, color(face.ink))
}

/// A button's width for `label`.
pub fn button_width(label: &str, measure: Measure) -> f32 {
    (measure(label, BODY, Weight::SemiBold) + 2.0 * BUTTON_PAD).ceil()
}

/// What a badge says for `n`, and how wide it is; none for 0.
pub fn badge(n: usize, measure: Measure) -> Option<(String, f32)> {
    let label = match n {
        0 => return None,
        1..=99 => n.to_string(),
        _ => "99+".to_string(),
    };
    let w = (measure(&label, CAPTION, Weight::SemiBold) + 8.0).ceil();
    Some((label, w.max(BADGE_H)))
}

pub const BADGE_H: f32 = 18.0;
/// The white ring around a badge's dark fill.
const BADGE_RING: f32 = 1.5;

/// `rgb` fills it.
pub fn draw_badge(font: &LabelFont, r: Rect, label: &str, rgb: u32) {
    let radius = r.h / 2.0;
    rounded_rect(r, radius, hex(style::SURFACE));
    let fill = inset(r, BADGE_RING);
    rounded_rect(fill, radius - BADGE_RING, hex(rgb));
    let look = Look(CAPTION, Weight::SemiBold, hex(style::SURFACE));
    text_centred(font, label, r, look);
}

/// A rounded rect with a 1 px border.
pub fn bordered(r: Rect, radius: f32, fill: Color, border: u32) {
    bordered_in(r, radius, fill, hex(border));
}

pub fn bordered_in(r: Rect, radius: f32, fill: Color, border: Color) {
    let (r, line) = (pixel::round_rect(r), pixel::hairline());
    rounded_rect(r, radius, border);
    rounded_rect(inset(r, line), radius - line, fill);
}

pub fn button(font: &LabelFont, r: Rect, label: &str, kind: ButtonKind, hovered: bool) {
    let hovered = hovered && kind != ButtonKind::Disabled;
    let (face, ink) = raised(r, kind.face(), hovered);
    text_centred(font, label, face, Look(BODY, Weight::SemiBold, ink));
}

/// The cells of a segmented control: equal, inset 3 in the track.
pub fn segment_rects(track: Rect, n: usize) -> Vec<Rect> {
    let w = (track.w - 2.0 * SEGMENTED_INSET) / n as f32;
    let h = track.h - 2.0 * SEGMENTED_INSET;
    let (x, y) = (track.x + SEGMENTED_INSET, track.y + SEGMENTED_INSET);
    let cell = |i| Rect::new(x + i as f32 * w, y, w, h);
    (0..n).map(cell).collect()
}

/// A segment's label weight and ink: SemiBold `TEXT` when selected, else Regular, in `TEXT` when
/// hovered and `TEXT_MUTED` otherwise.
pub fn segment_ink(i: usize, selected: usize, hovered: Option<usize>) -> (Weight, u32) {
    if i == selected {
        (Weight::SemiBold, style::TEXT)
    } else if hovered == Some(i) {
        (Weight::Regular, style::TEXT)
    } else {
        (Weight::Regular, style::TEXT_MUTED)
    }
}

pub fn segmented(
    font: &LabelFont,
    track: Rect,
    labels: &[&str],
    selected: usize,
    hovered: Option<usize>,
) {
    rounded_rect(track, CONTROL_RADIUS + SEGMENTED_INSET, hex(style::TRACK));
    let cells = segment_rects(track, labels.len());
    for (i, (cell, label)) in cells.into_iter().zip(labels).enumerate() {
        if i == selected {
            let face = Rect::new(cell.x, cell.y, cell.w, cell.h - 2.0);
            rounded_rect(lower(face, 2.0), CONTROL_RADIUS, hex(style::EDGE));
            rounded_rect(face, CONTROL_RADIUS, hex(style::SURFACE));
        }
        let (weight, ink) = segment_ink(i, selected, hovered);
        text_centred(font, label, cell, Look(BODY, weight, hex(ink)));
    }
}

/// The focused field's text cursor.
#[derive(Clone, Copy)]
pub struct Caret {
    /// How many characters are left of it.
    pub at: usize,
    /// False in the off half of a blink.
    pub shown: bool,
    /// The whole text is selected.
    pub all: bool,
}

/// The tint behind a field's selected text, which starts at `x`.
fn selected_text(r: Rect, x: f32, w: f32) {
    let behind = Rect::new(x - 1.0, r.y + 5.0, w + 2.0, 18.0);
    rounded_rect(behind, 2.0, hex(style::ACCENT_TINT));
}

/// Where the text of `text_field` starts, for a caret `caret_x` into it: text longer than the field
/// moves left until the caret shows.
pub fn text_start(r: Rect, caret_x: f32) -> f32 {
    r.x + 10.0 - (caret_x - (r.w - 20.0)).max(0.0)
}

/// A field for text: left-aligned, cut with "…" at rest. `cut` is the scissor that is on.
pub fn text_field(font: &LabelFont, r: Rect, value: &str, caret: Option<Caret>, cut: Option<Rect>) {
    let width = |s: &str| font.measure(s, BODY, Weight::Regular);
    let (look, cy) = (body(style::TEXT), r.y + r.h / 2.0);
    let Some(Caret { at, shown, all }) = caret else {
        bordered(
            r,
            CONTROL_RADIUS,
            hex(style::SURFACE),
            style::CONTROL_BORDER,
        );
        let cut = ellipsize(value, r.w - 20.0, &width);
        text(font, &cut, r.x + 10.0, cy, look);
        return;
    };
    bordered(r, CONTROL_RADIUS, hex(style::SURFACE), style::ACCENT);
    let before: String = value.chars().take(at).collect();
    let caret_x = width(&before);
    let x = text_start(r, caret_x);
    let clip = Rect::new(r.x + 9.0, r.y + 1.0, r.w - 18.0, r.h - 2.0);
    let clip = cut.map_or(Some(clip), |cut| cut.intersect(clip));
    scissor(Some(clip.unwrap_or_default()));
    if all {
        selected_text(r, x, width(value));
    }
    text(font, value, x, cy, look);
    if shown {
        let c = pixel::round_rect(Rect::new(x + caret_x, r.y + 7.0, 1.0, 14.0));
        draw_rectangle(c.x, c.y, c.w, c.h, hex(style::TEXT));
    }
    scissor(cut);
}

/// A number field: right-aligned value, a caret when focused.
pub fn number_field(font: &LabelFont, r: Rect, value: &str, caret: Option<Caret>) {
    let border = if caret.is_some() {
        style::ACCENT
    } else {
        style::CONTROL_BORDER
    };
    bordered(r, CONTROL_RADIUS, hex(style::SURFACE), border);
    let right = r.right() - 8.0;
    if caret.is_some_and(|caret| caret.all) {
        let w = font.measure(value, BODY, Weight::Regular);
        selected_text(r, right - w, w);
    }
    text_right(font, value, right, r.y + r.h / 2.0, body(style::TEXT));
    if let Some(Caret { at, .. }) = caret.filter(|caret| caret.shown) {
        let x = right - font.measure(&value[at..], BODY, Weight::Regular);
        let c = pixel::round_rect(Rect::new(x + 0.5, r.y + 6.0, 1.5, r.h - 12.0));
        draw_rectangle(c.x, c.y, c.w, c.h, hex(style::TEXT));
    }
}

/// A bar split into `parts` (share, colour) over a `HAIRLINE` track.
pub fn progress(r: Rect, parts: &[(f32, u32)]) {
    rounded_rect(r, r.h / 2.0, hex(style::HAIRLINE));
    let total: f32 = parts.iter().map(|p| p.0).sum();
    if total <= 0.0 {
        return;
    }
    let mut x = r.x;
    for &(share, rgb) in parts {
        let w = r.w * share / total;
        if w > 0.0 {
            let radius = (r.h / 2.0).min(w / 2.0);
            rounded_rect(Rect::new(x, r.y, w, r.h), radius, hex(rgb));
        }
        x += w;
    }
}

/// Hand-drawn icons, centred on a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Close,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Sliders,
    /// Settings: a ring with eight teeth, 14 wide.
    Gear,
    Follow,
    Path,
    Check,
    /// One line that parts in two.
    Split,
    /// A turning arrow.
    Reset,
    /// A map pin, 10x14.
    Pin,
    /// From one amount to the next, 16 wide.
    Arrow,
    /// A filled triangle with an exclamation mark, 16 wide.
    Warning,
    /// Two upright bars, 10x12.
    Pause,
}

pub fn icon(icon: Icon, c: Vec2, color: Color) {
    let line = |ax, ay, bx, by| draw_line(c.x + ax, c.y + ay, c.x + bx, c.y + by, 1.5, color);
    let dot = |x, y, r| draw_circle(c.x + x, c.y + y, r, color);
    match icon {
        Icon::Close => {
            line(-5.0, -5.0, 5.0, 5.0);
            line(-5.0, 5.0, 5.0, -5.0);
        }
        Icon::ChevronLeft => {
            line(2.0, -4.0, -2.0, 0.0);
            line(-2.0, 0.0, 2.0, 4.0);
        }
        Icon::ChevronRight => {
            line(-2.0, -4.0, 2.0, 0.0);
            line(2.0, 0.0, -2.0, 4.0);
        }
        Icon::ChevronDown => {
            line(-4.0, -2.0, 0.0, 2.0);
            line(0.0, 2.0, 4.0, -2.0);
        }
        Icon::Sliders => {
            for (dy, knob) in [(-4.0, 3.0), (0.0, -3.0), (4.0, 1.0)] {
                line(-7.0, dy, 7.0, dy);
                dot(knob, dy, 2.0);
            }
        }
        Icon::Gear => {
            // The stroke grows outwards: a ring from radius 2.4 to 5.4.
            draw_poly_lines(c.x, c.y, 32, 2.4, 0.0, 3.0, color);
            for i in 0..8 {
                let out = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4);
                let (a, b) = (c + 4.8 * out, c + 7.0 * out);
                draw_line(a.x, a.y, b.x, b.y, 2.6, color);
            }
        }
        Icon::Follow => {
            // The stroke grows outwards, so this ring's centre line is at radius 5.
            draw_poly_lines(c.x, c.y, 32, 4.25, 0.0, 1.5, color);
            dot(0.0, 0.0, 2.0);
            for (x, y) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                line(5.0 * x, 5.0 * y, 8.0 * x, 8.0 * y);
            }
        }
        Icon::Path => {
            line(-5.0, 5.0, -1.0, 1.0);
            line(-1.0, 1.0, -2.0, -3.0);
            line(-2.0, -3.0, 5.0, -5.0);
            dot(-5.0, 5.0, 2.5);
            dot(5.0, -5.0, 2.5);
        }
        Icon::Check => {
            line(-3.5, 0.0, -1.0, 2.5);
            line(-1.0, 2.5, 3.5, -2.5);
        }
        Icon::Split => {
            line(0.0, 6.0, 0.0, 1.0);
            for side in [-1.0, 1.0] {
                line(-0.5 * side, 1.5, 5.0 * side, -4.0);
                line(5.75 * side, -4.5, 1.5 * side, -4.5);
                line(5.0 * side, -4.5, 5.0 * side, -0.5);
            }
        }
        Icon::Reset => {
            // The stroke grows outwards, so this arc's centre line is at radius 4.95.
            draw_arc(c.x, c.y, 32, 4.2, -135.0, 1.5, 295.0, color);
            line(-6.0, -5.0, -6.0, -1.0);
            line(-6.5, -1.0, -2.5, -1.0);
            line(-6.0, -1.0, -3.5, -3.5);
        }
        Icon::Pin => {
            // The stroke grows outwards, so this ring's centre line is at radius 4.4.
            draw_arc(c.x, c.y - 2.0, 32, 3.65, 155.0, 1.5, 230.0, color);
            line(-4.2, -0.3, 0.0, 6.6);
            line(4.2, -0.3, 0.0, 6.6);
            dot(0.0, -2.0, 1.5);
        }
        Icon::Arrow => {
            let head = vec2(5.0, 0.0);
            for from in [vec2(-5.0, 0.0), vec2(1.0, -4.0), vec2(1.0, 4.0)] {
                let (a, b) = (c + from, c + head);
                draw_line(a.x, a.y, b.x, b.y, 2.0, color);
            }
        }
        Icon::Warning => {
            let corners = [vec2(0.0, -5.0), vec2(6.5, 5.5), vec2(-6.5, 5.5)].map(|p| c + p);
            draw_triangle(corners[0], corners[1], corners[2], color);
            for (i, a) in corners.into_iter().enumerate() {
                let b = corners[(i + 1) % 3];
                draw_line(a.x, a.y, b.x, b.y, 3.0, color);
                draw_circle(a.x, a.y, 1.5, color);
            }
            let mark = hex(style::SURFACE);
            draw_line(c.x, c.y - 2.0, c.x, c.y + 2.0, 1.5, mark);
            draw_circle(c.x, c.y + 4.25, 1.0, mark);
        }
        Icon::Pause => {
            for x in [-5.0, 2.0] {
                let bar = Rect::new(c.x.round() + x, (c.y - 6.0).floor(), 3.0, 12.0);
                rounded_rect(bar, 1.0, color);
            }
        }
    }
}

/// How far a movement is after the share `t` of its time: for things that appear or slide.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(5)
}

/// As `ease_out`, for the camera.
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        8.0 * t.powi(4)
    } else {
        1.0 - 8.0 * (1.0 - t).powi(4)
    }
}

pub fn lerp(a: Color, b: Color, t: f32) -> Color {
    Color::from_vec(a.to_vec().lerp(b.to_vec(), t))
}

/// A tooltip a control wants shown: its text, under `at`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub at: Vec2,
    pub label: String,
    /// It ends at `at` instead, centred on its height.
    pub left: bool,
}

impl Tip {
    /// 4 under the control `r`.
    pub fn under(r: Rect, name: &str) -> Tip {
        Tip {
            at: vec2(r.center().x, r.bottom() - 16.0),
            label: name.to_string(),
            left: false,
        }
    }

    /// 4 left of the control `r`.
    pub fn left_of(r: Rect, name: &str) -> Tip {
        Tip {
            at: vec2(r.x - 4.0, r.center().y),
            label: name.to_string(),
            left: true,
        }
    }
}

pub fn icon_button(r: Rect, which: Icon, armed: bool, hovered: bool) {
    let mut ink = style::TEXT_MUTED;
    if armed {
        bordered(r, CONTROL_RADIUS, hex(style::ACCENT_TINT), style::ACCENT);
        ink = style::ACCENT_STRONG;
    } else if hovered {
        rounded_rect(r, CONTROL_RADIUS, hex(style::TRACK));
    }
    icon(which, r.center(), hex(ink));
}

/// An open list shows at most this many rows and scrolls the rest.
pub const MAX_ROWS: usize = 8;

/// The open list of a `value_button`, over everything else.
pub struct List<'a> {
    /// The value it opens for.
    pub anchor: Rect,
    pub names: &'a [&'a str],
    pub chosen: usize,
    /// The first row that shows; None brings the chosen one in view.
    pub first: Option<usize>,
}

/// What drawing a `List` came to.
pub struct Listed {
    pub first: usize,
    /// The row under the mouse.
    pub hovered: Option<usize>,
    /// The whole of a cut name under the mouse.
    pub tip: Option<Tip>,
}

impl List<'_> {
    /// Draws it in a window `window_h` high; with no `font` it only lays out, for tests.
    pub fn show(
        &self,
        window_h: f32,
        font: Option<&LabelFont>,
        measure: Measure,
        mouse: Vec2,
        wheel: f32,
    ) -> Listed {
        let (names, chosen) = (self.names, self.chosen);
        let (r, rows) = list_rect(self.anchor, names.len(), window_h);
        let last = names.len() - rows;
        let mut first = self.first.unwrap_or(chosen.saturating_sub(rows / 2));
        if wheel < 0.0 {
            first += 1;
        } else if wheel > 0.0 {
            first = first.saturating_sub(1);
        }
        let first = first.min(last);

        if font.is_some() {
            shadow(r, 8.0, 2, 0.06);
            rounded_rect(r, 8.0, hex(style::SURFACE));
        }
        let (mut hovered, mut tip) = (None, None);
        for (i, name) in names.iter().enumerate().skip(first).take(rows) {
            let y = r.y + 4.0 + (i - first) as f32 * CONTROL_H;
            let row = Rect::new(r.x + 4.0, y, r.w - 8.0, CONTROL_H);
            let weight = if i == chosen {
                Weight::SemiBold
            } else {
                Weight::Regular
            };
            let cut = ellipsize(name, r.w - 46.0, &|s| measure(s, BODY, weight));
            if row.contains(mouse) {
                hovered = Some(i);
                tip = (cut != *name).then(|| Tip::under(row, name));
            }
            let Some(font) = font else { continue };
            if hovered == Some(i) {
                rounded_rect(row, 6.0, hex(style::TRACK));
            }
            if i == chosen {
                let at = vec2(r.right() - 20.0, row.center().y);
                icon(Icon::Check, at, hex(style::ACCENT));
            }
            let look = Look(BODY, weight, hex(style::TEXT));
            text(font, &cut, r.x + 14.0, row.center().y, look);
        }
        if font.is_some() && last > 0 {
            let track = r.h - 12.0;
            let h = (track * rows as f32 / names.len() as f32).max(16.0);
            let y = r.y + 6.0 + (track - h) * first as f32 / last as f32;
            let thumb = Rect::new(r.right() - 7.0, y, 4.0, h);
            rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
        }
        Listed {
            first,
            hovered,
            tip,
        }
    }
}

/// Where a list of `rows` rows opens for the value at `anchor`, and how many of them show: under
/// it, over it when there is no room, or with fewer rows on the side that has more.
pub fn list_rect(anchor: Rect, rows: usize, window_h: f32) -> (Rect, usize) {
    let height = |rows: usize| rows as f32 * CONTROL_H + 8.0;
    // 4 from the value and 8 from the window's edge.
    let under = window_h - anchor.bottom() - 12.0;
    let over = anchor.y - 12.0;
    let mut rows = rows.min(MAX_ROWS);
    if height(rows) > under.max(over) {
        rows = (((under.max(over) - 8.0) / CONTROL_H) as usize).max(1);
    }
    let h = height(rows);
    let y = if h <= under || under >= over {
        anchor.bottom() + 4.0
    } else {
        anchor.y - 4.0 - h
    };
    (Rect::new(anchor.x, y, anchor.w, h), rows)
}

/// The label of the tooltip on screen and when (`get_time`) it first showed.
#[derive(Default)]
pub struct TipFade(Option<(String, f64)>);

impl TipFade {
    const FADE_S: f64 = 0.15;

    /// This frame's opacity of a tooltip that says `label`, or that none is wanted.
    pub fn step(&mut self, label: Option<&str>, now: f64) -> f32 {
        let same = self
            .0
            .take()
            .filter(|(shown, _)| Some(shown.as_str()) == label);
        self.0 = same.or_else(|| Some((label?.to_string(), now)));
        let age = self.0.as_ref().map_or(0.0, |(_, since)| now - since);
        ease_out((age / Self::FADE_S) as f32)
    }
}

/// A dark box with the tip's label at its anchor, kept on screen, at opacity `alpha`.
pub fn tooltip(font: &LabelFont, Tip { at, label, left }: &Tip, alpha: f32) {
    let w = font.measure(label, BODY, Weight::Regular) + 16.0;
    let h = 24.0;
    let x = at.x - if *left { w } else { w / 2.0 };
    let x = x.clamp(4.0, (screen_width() - w - 4.0).max(4.0));
    // Below `at`, else above: clamping would cover the control it names.
    let below = at.y + 20.0;
    let y = if *left {
        at.y - h / 2.0
    } else if below + h <= screen_height() - 4.0 {
        below
    } else {
        at.y - 20.0 - h
    };
    let fill = rgba(style::TEXT, alpha);
    rounded_rect(Rect::new(x, y, w, h), CONTROL_RADIUS, fill);
    let look = Look(BODY, Weight::Regular, rgba(style::SURFACE, alpha));
    text(font, label, x + 8.0, y + h / 2.0, look);
}

/// The FPS text keeps this width: two digits, and always two zoom decimals.
const FPS_SAMPLE: &str = "00 fps · z00.00";
pub const DEBUG_LABEL: &str = "Debug";
pub const ATTRIBUTION: &str = "© OpenFreeMap © OpenMapTiles · Data © OpenStreetMap";
/// The Debug button.
pub const PILL_H: f32 = 32.0;
const PILL_PAD: f32 = 10.0;
const ICON_W: f32 = 14.0;
/// In a window under `ICON_PILL_BELOW` wide the pill is this wide, only its icon, so the bar has room.
pub const ICON_PILL_W: f32 = 36.0;
const ICON_PILL_BELOW: f32 = 616.0;
/// Caption text plus 2 px above and below.
pub const ATTRIBUTION_H: f32 = 18.0;
/// Between the FPS text and the credits.
const FPS_GAP: f32 = 12.0;

/// The fixed corner chrome: Debug pill top right, attribution strip bottom left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    pub debug: Rect,
    pub attribution: Rect,
}

/// The strip grows right for the `fps` text, unless the window is too narrow for both.
pub fn corners(screen: Vec2, measure: Measure, fps: Option<&str>) -> Corners {
    let width = |s, size| measure(s, size, Weight::Regular);
    let debug_w = if screen.x < ICON_PILL_BELOW {
        ICON_PILL_W
    } else {
        (PILL_PAD + ICON_W + 6.0 + width(DEBUG_LABEL, BODY) + 12.0).ceil()
    };
    let (credits_w, h) = (credits_width(measure), ATTRIBUTION_H);
    let w = fps
        .map(|fps| width(FPS_SAMPLE, CAPTION).max(width(fps, CAPTION)).ceil())
        .map(|fps_w| credits_w + FPS_GAP + fps_w)
        .filter(|&w| w <= screen.x)
        .unwrap_or(credits_w);
    Corners {
        debug: Rect::new(screen.x - MARGIN - debug_w, MARGIN, debug_w, PILL_H),
        attribution: Rect::new(0.0, screen.y - h, w, h),
    }
}

/// The strip's width with only the credits, padding included.
fn credits_width(measure: Measure) -> f32 {
    (measure(ATTRIBUTION, CAPTION, Weight::Regular) + 16.0).ceil()
}

/// The Debug pill: a sliders icon and, unless it is `ICON_PILL_W` wide, "Debug".
pub fn draw_debug_pill(font: &LabelFont, r: Rect, hovered: bool) {
    pill(r);
    if hovered {
        rounded_rect(inset(r, 2.0), BUTTON_RADIUS - 2.0, hex(style::TRACK));
    }
    if r.w == ICON_PILL_W {
        icon(Icon::Sliders, r.center(), hex(style::TEXT_MUTED));
        return;
    }
    let cy = r.y + r.h / 2.0;
    let at = vec2(r.x + PILL_PAD + ICON_W / 2.0, cy);
    icon(Icon::Sliders, at, hex(style::TEXT_MUTED));
    let x = r.x + PILL_PAD + ICON_W + 6.0;
    text(font, DEBUG_LABEL, x, cy, body(style::TEXT));
}

/// The attribution strip, flush bottom left with a rounded top-right corner: the credits, and the
/// `fps` text right of them when `corners` made room for it.
pub fn draw_attribution(font: &LabelFont, r: Rect, fps: Option<&str>) {
    // Rounded top right only: the other rounded corners fall past the window edges.
    let by = CONTROL_RADIUS;
    let past = Rect::new(r.x - by, r.y, r.w + by, r.h + by);
    rounded_rect(past, by, hex(style::SURFACE));
    let look = caption(style::TEXT_MUTED);
    let credits_w = credits_width(&font.measurer());
    let cy = r.y + r.h / 2.0;
    text(font, ATTRIBUTION, r.x + 8.0, cy, look);
    if let Some(fps) = fps.filter(|_| r.w > credits_w) {
        text(font, fps, r.x + credits_w - 8.0 + FPS_GAP, cy, look);
    }
}

/// The bar's money keeps this text's width from 0 € to 999 € (Noto Sans digits are tabular).
pub const SCORE_SAMPLE: &str = "000 €";

/// How dark the Esc menu's scrim is.
const SCRIM_ALPHA: f32 = 0.35;
const SAVE_LABEL: &str = "Save";
const QUIT_LABEL: &str = "Quit";
/// The Esc menu keeps this line's width up to 999 seconds.
const SAVED_SAMPLE: &str = "Saved 000 seconds ago";
const SETTINGS_LABEL: &str = "Settings";
const BACK_LABEL: &str = "Back";
const RESET_ALL_LABEL: &str = "Reset all progress";
const RESET_QUESTION: &str = "Reset and restart?";
const RESET_WARNING: [&str; 2] = ["Money, place and opened", "areas are lost for good."];
const RESET_FAILED: [&str; 2] = ["Could not reset.", "Nothing was lost."];
pub const CANCEL_LABEL: &str = "Cancel";
const RESET_LABEL: &str = "Reset";
const PAUSED: &str = "Paused";
const MENU_GAP: f32 = 8.0;
/// The first page's height, and how far above the window's middle its top is.
const MENU_H: f32 = 112.0;
const MENU_RISE: f32 = 62.0;
const SAVE_LINE_H: f32 = 12.0;
const TEXT_ROW_H: f32 = 16.0;

/// The Esc menu's first page: its card in the middle of the window under his sleeping face, two
/// buttons, the gear that opens the settings and the save line. The other pages are laid out from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuLayout {
    pub card: Rect,
    pub save: Rect,
    pub quit: Rect,
    pub gear: Rect,
    pub line: Rect,
}

/// The Esc menu's settings page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsLayout {
    pub card: Rect,
    pub back: Rect,
    pub title: Rect,
    pub reset_all: Rect,
}

/// The question before a reset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConfirmLayout {
    pub card: Rect,
    pub question: Rect,
    pub lines: [Rect; 2],
    pub cancel: Rect,
    pub reset: Rect,
}

/// Save and Quit are equally wide, and together at least as wide as the save line.
pub fn menu_layout(screen: Vec2, line: &(String, Look), measure: Measure) -> MenuLayout {
    let &(ref text, Look(size, weight, _)) = line;
    let line_w = measure(SAVED_SAMPLE, CAPTION, Weight::Regular).max(measure(text, size, weight));
    let w = button_width(SAVE_LABEL, measure)
        .max(button_width(QUIT_LABEL, measure))
        .max(((line_w - MENU_GAP) / 2.0).ceil());
    let card_w = 2.0 * w + 2.0 * MENU_GAP + CONTROL_H + 2.0 * PAD;
    let x = ((screen.x - card_w) / 2.0).round();
    let y = (screen.y / 2.0 - MENU_RISE).round();
    let card = Rect::new(x, y, card_w, MENU_H);
    let inner = inset(card, PAD);
    let save = Rect::new(inner.x, card.y + 54.0, w, CONTROL_H);
    let quit = Rect::new(save.right() + MENU_GAP, save.y, w, CONTROL_H);
    MenuLayout {
        card,
        save,
        quit,
        gear: Rect::new(quit.right() + MENU_GAP, save.y, CONTROL_H, CONTROL_H),
        line: Rect::new(inner.x, save.bottom() + 10.0, inner.w, SAVE_LINE_H),
    }
}

/// The settings page: as wide as `menu` and with the same top edge.
pub fn settings_layout(menu: &MenuLayout) -> SettingsLayout {
    let inner = inset(menu.card, PAD);
    let back = Rect::new(inner.x, menu.card.y + 24.0, CONTROL_H, CONTROL_H);
    let title_x = back.right() + 4.0;
    let reset_all = Rect::new(inner.x, back.bottom() + MENU_GAP, inner.w, CONTROL_H);
    SettingsLayout {
        card: Rect {
            h: reset_all.bottom() + PAD - menu.card.y,
            ..menu.card
        },
        back,
        title: Rect::new(title_x, back.y, inner.right() - title_x, CONTROL_H),
        reset_all,
    }
}

/// The reset question: as wide as `menu` and with the same top edge.
pub fn confirm_layout(menu: &MenuLayout) -> ConfirmLayout {
    let inner = inset(menu.card, PAD);
    let question = Rect::new(inner.x, menu.card.y + 32.0, inner.w, TEXT_ROW_H);
    let line = Rect {
        y: question.bottom() + 4.0,
        ..question
    };
    let second = Rect {
        y: line.bottom(),
        ..line
    };
    let w = (inner.w - MENU_GAP) / 2.0;
    // Lower than the gear and "Reset all progress", so quick clicks on those never land on Reset.
    let cancel = Rect::new(inner.x, second.bottom() + PAD, w, CONTROL_H);
    ConfirmLayout {
        card: Rect {
            h: cancel.bottom() + PAD - menu.card.y,
            ..menu.card
        },
        question,
        lines: [line, second],
        cancel,
        reset: Rect {
            x: cancel.right() + MENU_GAP,
            ..cancel
        },
    }
}

/// The open Esc menu's `page`, over a scrim that dims the whole window. Returns the tooltip to
/// draw on top.
pub fn draw_menu(
    font: &LabelFont,
    screen: Vec2,
    page: Menu,
    menu: &MenuLayout,
    line: &(String, Look),
    mouse: Vec2,
) -> Option<Tip> {
    let scrim = rgba(style::SCRIM, SCRIM_ALPHA);
    draw_rectangle(0.0, 0.0, screen.x, screen.y, scrim);
    let labelled = |r: Rect, label, kind| button(font, r, label, kind, r.contains(mouse));
    let icon_only = |r: Rect, which, name| {
        let hovered = r.contains(mouse);
        icon_button(r, which, false, hovered);
        hovered.then(|| Tip::under(r, name))
    };
    let row = |s, r: Rect, look| text(font, s, r.x, r.center().y, look);
    let tip = match page {
        Menu::Closed => return None,
        Menu::Open => {
            card(menu.card);
            let x = menu.card.center().x - font.measure(PAUSED, TITLE, Weight::Bold) / 2.0;
            let look = Look(TITLE, Weight::Bold, hex(style::TEXT));
            text_on(font, PAUSED, x, menu.card.y + 43.0, look);
            labelled(menu.save, SAVE_LABEL, ButtonKind::Primary);
            labelled(menu.quit, QUIT_LABEL, ButtonKind::Secondary);
            text_centred(font, &line.0, menu.line, line.1);
            icon_only(menu.gear, Icon::Gear, SETTINGS_LABEL)
        }
        Menu::Settings => {
            let page = settings_layout(menu);
            card(page.card);
            row(SETTINGS_LABEL, page.title, strong(style::TEXT));
            labelled(page.reset_all, RESET_ALL_LABEL, ButtonKind::Secondary);
            icon_only(page.back, Icon::ChevronLeft, BACK_LABEL)
        }
        Menu::Confirm { failed } => {
            let page = confirm_layout(menu);
            card(page.card);
            row(RESET_QUESTION, page.question, strong(style::TEXT));
            let (lines, look) = if failed {
                (RESET_FAILED, strong(style::TEXT))
            } else {
                (RESET_WARNING, body(style::TEXT_MUTED))
            };
            for (s, r) in lines.into_iter().zip(page.lines) {
                row(s, r, look);
            }
            labelled(page.cancel, CANCEL_LABEL, ButtonKind::Primary);
            labelled(page.reset, RESET_LABEL, ButtonKind::Secondary);
            None
        }
    };
    let c = vec2(menu.card.center().x, menu.card.y - 3.0);
    draw_circle(c.x, c.y, 30.0, hex(style::SURFACE));
    face::draw(Pose::still(Emotion::Sleep), c, 52.0, 1.0);
    face::draw_zz(c, 52.0);
    tip
}

const LOAD_FAILED: &str = "Could not load the map";
const RETRY_LABEL: &str = "Retry";

/// The loading screen's route, start to goal, and what is under it: the caption, or when loading
/// failed the message and Retry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingLayout {
    pub route: [Vec2; 4],
    pub caption: Rect,
    pub message: Rect,
    pub retry: Rect,
}

pub fn loading_layout(screen: Vec2, caption: &str, measure: Measure) -> LoadingLayout {
    let c = (screen / 2.0).round();
    let route = [(-120.0, 20.0), (-40.0, 20.0), (0.0, -20.0), (120.0, -20.0)];
    let y = c.y + 44.0;
    let caption_w = measure(caption, CAPTION, Weight::Regular);
    let message_w = measure(LOAD_FAILED, BODY, Weight::Regular);
    let retry_w = button_width(RETRY_LABEL, measure);
    let x = (c.x - (message_w + PAD + retry_w) / 2.0).round();
    LoadingLayout {
        route: route.map(|(x, y)| c + vec2(x, y)),
        caption: Rect::new(c.x - caption_w / 2.0, y, caption_w, 16.0),
        message: Rect::new(x, y, message_w, CONTROL_H),
        retry: Rect::new(x + message_w + PAD, y, retry_w, CONTROL_H),
    }
}

/// `route` from its start to the point `share` of its length along it.
pub fn walked(route: &[Vec2], share: f32) -> Vec<Vec2> {
    let length: f32 = route.windows(2).map(|s| s[0].distance(s[1])).sum();
    let mut left = share * length;
    let mut points = vec![route[0]];
    for s in route.windows(2) {
        let step = s[0].distance(s[1]);
        points.push(s[0].lerp(s[1], (left / step).min(1.0)));
        if left <= step {
            break;
        }
        left -= step;
    }
    points
}

/// What the loading screen shows on its surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingMarks {
    /// How much of the route the player has walked.
    pub share: f32,
    pub failed: bool,
}

/// The loading screen over the whole window.
pub fn draw_loading(
    font: &LabelFont,
    screen: Vec2,
    tiles: &str,
    LoadingMarks { share, failed }: LoadingMarks,
    alpha: f32,
    mouse: Vec2,
) {
    let surface = rgba(style::SURFACE, alpha);
    draw_rectangle(0.0, 0.0, screen.x, screen.y, surface);
    let layout = loading_layout(screen, tiles, &font.measurer());
    let walked = walked(&layout.route, share);
    round_line(&layout.route, screen, 5.0, rgba(style::HAIRLINE, alpha));
    round_line(&walked, screen, 5.0, rgba(style::ACCENT, alpha));
    goal_rings(layout.route[3], GOAL_RADII, alpha);
    face::draw_mark(walked[walked.len() - 1], Pose::CALM, alpha);
    if failed {
        let r = layout.message;
        text(font, LOAD_FAILED, r.x, r.center().y, body(style::TEXT));
        let hovered = layout.retry.contains(mouse);
        button(
            font,
            layout.retry,
            RETRY_LABEL,
            ButtonKind::Primary,
            hovered,
        );
    } else {
        let ink = rgba(style::TEXT_SUBTLE, alpha);
        let look = Look(CAPTION, Weight::Regular, ink);
        text_centred(font, tiles, layout.caption, look);
    }
}

/// A polyline in screen pixels with round joins and caps. Segments wholly off screen are skipped,
/// so long routes stay cheap.
pub fn round_line(pixels: &[Vec2], screen: Vec2, width: f32, color: Color) {
    let visible = |a: Vec2, b: Vec2| {
        a.max(b).cmpge(Vec2::splat(-width)).all() && a.min(b).cmple(screen + width).all()
    };
    for s in pixels.windows(2).filter(|s| visible(s[0], s[1])) {
        draw_line(s[0].x, s[0].y, s[1].x, s[1].y, width, color);
    }
    for p in pixels.iter().filter(|&&p| visible(p, p)) {
        draw_circle(p.x, p.y, width / 2.0, color);
    }
}

/// As `round_line`, in dashes `dash` long with `gap` between them, which run on through the corners.
pub fn dashed_line(
    pixels: &[Vec2],
    screen: Vec2,
    width: f32,
    color: Color,
    (dash, gap): (f32, f32),
) {
    let window = inset(Rect::new(0.0, 0.0, screen.x, screen.y), -width - dash);
    let mut at = 0.0;
    for s in pixels.windows(2) {
        let (a, b) = (s[0], s[1]);
        let length = a.distance(b);
        let bounds = Rect::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        );
        if length > 0.0 && inset(bounds, -1.0).overlaps(&window) {
            let mut from = -(at % (dash + gap));
            while from < length {
                let ends = [from.max(0.0), (from + dash).min(length)];
                if ends[0] < ends[1] {
                    let [p, q] = ends.map(|t| a.lerp(b, t / length));
                    if window.contains(p) || window.contains(q) {
                        round_line(&[p, q], screen, width, color);
                    }
                }
                from += dash + gap;
            }
        }
        at += length;
    }
}

/// The goal ring's circles, outside in.
pub const GOAL_RADII: [f32; 3] = [9.0, 6.0, 2.5];

/// The goal mark: white, ink and white circles, outside in.
pub fn goal_rings(c: Vec2, radii: [f32; 3], alpha: f32) {
    let colors = [style::SURFACE, style::TEXT, style::SURFACE];
    for (r, rgb) in radii.into_iter().zip(colors) {
        draw_circle(c.x, c.y, r, rgba(rgb, alpha));
    }
}

/// Half a shop mark's side.
pub const PLACE_MARK: f32 = 14.0;

/// The mark of a shop, restaurant or client at a screen pixel, the same size at every zoom; `lit`
/// while the editor or an order points it out.
pub fn draw_place(picture: Picture, Vec2 { x, y }: Vec2, lit: bool) {
    if lit {
        draw_circle(x, y, 18.0, hex(style::SURFACE));
        draw_circle(x, y, 16.5, hex(style::ACCENT));
    }
    let side = 2.0 * PLACE_MARK;
    let r = Rect::new(x - PLACE_MARK, y - PLACE_MARK, side, side);
    art::draw_picture(picture, r);
}

pub fn place_picture(kind: PlaceKind) -> Picture {
    match kind {
        PlaceKind::Shop => Picture::Shop,
        PlaceKind::Restaurant => Picture::Restaurant,
    }
}

/// Every placed shop or restaurant with its number; `to_screen` gives the pixel of a world fraction.
pub fn draw_all_places(
    kind: PlaceKind,
    places: &Places,
    lit: impl Fn(PlaceId) -> bool,
    to_screen: impl Fn((f64, f64)) -> Vec2,
    font: &LabelFont,
) {
    for (i, (&id, place)) in places.iter().enumerate() {
        let Some(c) = place.world().map(&to_screen) else {
            continue;
        };
        draw_place(place_picture(kind), c, lit(id));
        let look = |rgb| Look(CAPTION, Weight::SemiBold, hex(rgb));
        let (x, y) = (c.x + 19.0, baseline(c.y, CAPTION));
        for by in HALO {
            text_on(
                font,
                &i.to_string(),
                x + by.x,
                y + by.y,
                look(style::SURFACE),
            );
        }
        text_on(font, &i.to_string(), x, y, look(style::TEXT));
    }
}

/// This frame's mouse, for `Column`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub mouse: Vec2,
    /// A left press this frame.
    pub pressed: bool,
}

/// The mouse of what is under an open list.
pub const NO_INPUT: Input = Input {
    mouse: OFF_WINDOW,
    pressed: false,
};

/// What a `Column` control is, for layout tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Button,
    Field,
    /// A whole-row hit target: switch rows and the collapsible row.
    Row,
    Segmented,
}

/// Draws only inside `clip` until called with `None`.
pub fn scissor(clip: Option<Rect>) {
    let dpi = miniquad::window::dpi_scale();
    let clip = clip.map(|r| {
        let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(|v| (v * dpi) as i32);
        (x, y, w, h)
    });
    unsafe { get_internal_gl() }.quad_gl.scissor(clip);
}

/// Immediate-mode vertical layout: each call takes the next rect down, draws it (when `font` is
/// set) and says whether it was pressed. With `font` `None` it only lays out, for tests.
pub struct Column<'a> {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// Presses outside it (the scrolled-away part of the window) do nothing.
    pub clip: Rect,
    /// The scissor that is on.
    pub cut: Option<Rect>,
    pub input: Input,
    pub font: Option<&'a LabelFont>,
    pub measure: Measure<'a>,
    pub controls: Vec<(Rect, Control)>,
    /// An icon button's name and where to show it, when hovered.
    pub tooltip: Option<Tip>,
}

impl<'a> Column<'a> {
    pub fn new(
        r: Rect,
        clip: Rect,
        input: Input,
        font: Option<&'a LabelFont>,
        measure: Measure<'a>,
    ) -> Self {
        Column {
            x: r.x,
            y: r.y,
            w: r.w,
            clip,
            cut: None,
            input,
            font,
            measure,
            controls: Vec::new(),
            tooltip: None,
        }
    }

    pub fn hovered(&self, r: Rect) -> bool {
        self.clip.contains(self.input.mouse) && r.contains(self.input.mouse)
    }

    pub fn pressed(&self, r: Rect) -> bool {
        self.input.pressed && self.hovered(r)
    }

    /// The next `h` pixels of the column.
    pub fn take(&mut self, h: f32) -> Rect {
        let r = Rect::new(self.x, self.y, self.w, h);
        self.y += h;
        r
    }

    pub fn gap(&mut self, h: f32) {
        self.y += h;
    }

    /// The width of `s` as Body text.
    pub fn width(&self, s: &str) -> f32 {
        (self.measure)(s, BODY, Weight::Regular)
    }

    pub fn text(&self, s: &str, x: f32, centre_y: f32, look: Look) {
        if let Some(font) = self.font {
            text(font, s, x, centre_y, look);
        }
    }

    pub fn text_right(&self, s: &str, right: f32, centre_y: f32, look: Look) {
        if let Some(font) = self.font {
            text_right(font, s, right, centre_y, look);
        }
    }

    /// A section heading.
    pub fn heading(&mut self, s: &str) {
        let r = self.take(16.0);
        if let Some(font) = self.font {
            heading(font, s, r.x, baseline(r.y + r.h / 2.0, CAPTION));
        }
    }

    /// A Body text row: `left` in `rgb`, `right` right-aligned in `TEXT_MUTED`.
    pub fn line(&mut self, left: &str, rgb: u32, right: Option<&str>) {
        let r = self.take(20.0);
        let cy = r.y + r.h / 2.0;
        self.text(left, r.x, cy, body(rgb));
        if let Some(right) = right {
            self.text_right(right, r.right(), cy, body(style::TEXT_MUTED));
        }
    }

    /// `s` in `rgb`, wrapped at spaces to the column width.
    pub fn wrapped(&mut self, s: &str, rgb: u32) {
        for line in wrap(s, self.w, &|line| self.width(line)) {
            self.line(&line, rgb, None);
        }
    }

    /// A switch cell in `r`: label left, switch right; the whole cell toggles `on`.
    pub fn switch_in(&mut self, r: Rect, label: &str, on: &mut bool) -> bool {
        self.switch_in_look(r, label, body(style::TEXT), on)
    }

    /// As `switch_in`, with the label in `look`.
    pub fn switch_in_look(&mut self, r: Rect, label: &str, look: Look, on: &mut bool) -> bool {
        self.controls.push((r, Control::Row));
        let pressed = self.pressed(r);
        if pressed {
            *on = !*on;
        }
        if let Some(font) = self.font {
            text(font, label, r.x, r.y + r.h / 2.0, look);
            switch(switch_track(r), *on);
        }
        pressed
    }

    pub fn switch_row(&mut self, label: &str, on: &mut bool) -> bool {
        let r = self.take(CONTROL_H);
        self.switch_in(r, label, on)
    }

    /// A button at `r`; true when pressed.
    pub fn button(&mut self, r: Rect, label: &str, kind: ButtonKind) -> bool {
        self.controls.push((r, Control::Button));
        if let Some(font) = self.font {
            button(font, r, label, kind, self.hovered(r));
        }
        kind != ButtonKind::Disabled && self.pressed(r)
    }

    /// Buttons left to right, 8 apart, in one row; the index of the one pressed.
    pub fn buttons(&mut self, labels: &[(&str, ButtonKind)]) -> Option<usize> {
        let row = self.take(CONTROL_H);
        self.buttons_at(row.x, row.y, labels)
    }

    /// Buttons left to right from (`x`, `y`), 8 apart; the index of the one pressed.
    pub fn buttons_at(
        &mut self,
        mut x: f32,
        y: f32,
        labels: &[(&str, ButtonKind)],
    ) -> Option<usize> {
        let mut hit = None;
        for (i, &(label, kind)) in labels.iter().enumerate() {
            let w = button_width(label, self.measure);
            if self.button(Rect::new(x, y, w, CONTROL_H), label, kind) {
                hit = Some(i);
            }
            x += w + 8.0;
        }
        hit
    }

    /// A 28x28 icon button named `name` (shown as a tooltip on hover).
    pub fn icon_button(&mut self, r: Rect, which: Icon, name: &str) -> bool {
        self.armed_icon_button(r, which, name, false)
    }

    /// As `icon_button`; `armed` while it waits for a map click.
    pub fn armed_icon_button(&mut self, r: Rect, which: Icon, name: &str, armed: bool) -> bool {
        self.controls.push((r, Control::Button));
        let hovered = self.hovered(r);
        if hovered {
            self.tooltip = Some(Tip::under(r, name));
        }
        if self.font.is_some() {
            icon_button(r, which, armed, hovered);
        }
        self.pressed(r)
    }

    /// A value as a button that opens something; true when pressed. Hovering a cut value shows all
    /// of it.
    pub fn value_button(&mut self, r: Rect, label: &str, which: Icon, open: bool) -> bool {
        self.controls.push((r, Control::Button));
        let cut = ellipsize(label, r.w - 33.0, &|s| self.width(s));
        if let Some(font) = self.font {
            let (fill, border) = match (open, self.hovered(r)) {
                (true, _) => (style::SURFACE, style::ACCENT),
                (_, true) => (style::TRACK, style::CONTROL_BORDER),
                _ => (style::SURFACE, style::CONTROL_BORDER),
            };
            bordered(r, CONTROL_RADIUS, hex(fill), border);
            let cy = r.center().y;
            text(font, &cut, r.x + 10.0, cy, body(style::TEXT));
            icon(which, vec2(r.right() - 14.0, cy), hex(style::TEXT_MUTED));
        }
        if cut != label && self.hovered(r) {
            self.tooltip = Some(Tip::under(r, label));
        }
        self.pressed(r)
    }

    /// A segmented control over `labels`; a press on a cell selects it.
    pub fn segmented(&mut self, track: Rect, labels: &[&str], selected: &mut usize) -> bool {
        self.controls.push((track, Control::Segmented));
        let mut changed = false;
        let mut hovered = None;
        for (i, cell) in segment_rects(track, labels.len()).into_iter().enumerate() {
            if self.hovered(cell) {
                hovered = Some(i);
            }
            if self.pressed(cell) && *selected != i {
                *selected = i;
                changed = true;
            }
        }
        if let Some(font) = self.font {
            segmented(font, track, labels, *selected, hovered);
        }
        changed
    }

    /// A row that opens in place: `label` left, `summary` and a chevron right.
    pub fn collapsible(&mut self, label: &str, summary: &str, open: &mut bool) {
        let r = self.take(CONTROL_H);
        self.controls.push((r, Control::Row));
        if self.pressed(r) {
            *open = !*open;
        }
        let (right, cy) = (r.right(), r.y + r.h / 2.0);
        self.text(label, r.x, cy, body(style::TEXT));
        self.text_right(summary, right - 16.0, cy, body(style::TEXT_SUBTLE));
        if self.font.is_some() {
            let which = if *open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            icon(which, vec2(right - 5.0, cy), hex(style::TEXT_SUBTLE));
        }
    }

    /// A number field at `r`; true when pressed.
    pub fn field(&mut self, r: Rect, value: &str, caret: Option<Caret>) -> bool {
        self.controls.push((r, Control::Field));
        if let Some(font) = self.font {
            number_field(font, r, value, caret);
        }
        self.pressed(r)
    }

    /// A text field at `r`; true when pressed.
    pub fn text_field(&mut self, r: Rect, value: &str, caret: Option<Caret>) -> bool {
        self.controls.push((r, Control::Field));
        if let Some(font) = self.font {
            text_field(font, r, value, caret, self.cut);
        }
        self.pressed(r)
    }

    /// A progress bar over the column width.
    pub fn progress(&mut self, parts: &[(f32, u32)]) {
        let r = self.take(6.0);
        if self.font.is_some() {
            progress(r, parts);
        }
    }
}

/// `text` broken at spaces into lines at most `width` pixels wide (longer words stay whole).
pub fn wrap(text: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if measure(&format!("{line} {word}")) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::label_draw::is_common;

    /// A stand-in for the font: 0.55 em per character, wider for heavier weights.
    pub fn fake_measure(s: &str, size: u16, weight: Weight) -> f32 {
        let em = match weight {
            Weight::Regular => 0.55,
            Weight::SemiBold => 0.58,
            Weight::Bold => 0.6,
        };
        s.chars().count() as f32 * size as f32 * em
    }

    fn area(points: &[Vec2], centre: Vec2) -> f32 {
        (0..points.len())
            .map(|i| {
                let (a, b) = (points[i] - centre, points[(i + 1) % points.len()] - centre);
                (a.x * b.y - a.y * b.x).abs() / 2.0
            })
            .sum()
    }

    #[test]
    fn rounded_rect_fan_covers_the_rounded_area() {
        let r = Rect::new(10.0, 20.0, 248.0, 150.0);
        let points = rounded_points(r, 12.0);
        assert_eq!(points.len(), 4 * (CORNER_SEGMENTS + 1));
        let want = r.w * r.h - (4.0 - std::f32::consts::PI) * 144.0;
        let got = area(&points, r.center());
        assert!((got - want).abs() / want < 0.001, "{got} vs {want}");
        assert!(points.iter().all(|p| r.contains(*p)
            || (p.x - r.right()).abs() < 1e-3
            || (p.y - r.bottom()).abs() < 1e-3));
        // A radius too big for the rect is clamped to a full round end.
        let switch = rounded_points(Rect::new(0.0, 0.0, 36.0, 20.0), 50.0);
        assert!(switch.iter().all(|p| p.y >= -1e-3 && p.y <= 20.001));
    }

    #[test]
    fn switch_knob_sits_left_off_and_right_on() {
        let track = Rect::new(100.0, 10.0, SWITCH_W, SWITCH_H);
        assert_eq!(switch_knob(track, false), vec2(110.0, 20.0));
        assert_eq!(switch_knob(track, true), vec2(126.0, 20.0));
        // The 16 px knob is inset 2 px.
        assert_eq!(switch_knob(track, false).x - 8.0, track.x + 2.0);
        assert_eq!(switch_knob(track, true).x + 8.0, track.right() - 2.0);
    }

    #[test]
    fn segments_are_equal_and_inside_the_track() {
        let track = Rect::new(0.0, 0.0, 276.0, 32.0);
        let cells = segment_rects(track, 3);
        assert_eq!(cells.len(), 3);
        for c in &cells {
            assert_eq!((c.w, c.h), (90.0, 26.0));
            assert!(c.x >= track.x && c.right() <= track.right() + 1e-3);
            assert!(c.y >= track.y && c.bottom() <= track.bottom());
        }
    }

    #[test]
    fn a_hovered_unselected_segment_is_inked_in_text() {
        let regular = |rgb| (Weight::Regular, rgb);
        assert_eq!(segment_ink(0, 1, None), regular(style::TEXT_MUTED));
        assert_eq!(segment_ink(0, 1, Some(0)), regular(style::TEXT));
        // Hovering another cell leaves this one muted.
        assert_eq!(segment_ink(0, 1, Some(1)), regular(style::TEXT_MUTED));
        // The selected cell looks the same hovered or not.
        for hovered in [None, Some(0), Some(1)] {
            assert_eq!(segment_ink(1, 1, hovered), (Weight::SemiBold, style::TEXT));
        }
    }

    #[test]
    fn ellipsize_cuts_to_fit() {
        let m = |s: &str| s.chars().count() as f32 * 10.0;
        assert_eq!(ellipsize("бул. Витоша", 200.0, &m), "бул. Витоша");
        let cut = ellipsize("бул. Витоша", 60.0, &m);
        assert_eq!(cut, "бул.…");
        assert!(m(&cut) <= 60.0);
        assert_eq!(ellipsize("abc", 5.0, &m), "…");
    }

    #[test]
    fn headings_are_uppercase_and_tracked() {
        let (glyphs, w) = heading_glyphs("1 · Points", &fake_measure);
        let text: String = glyphs.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(text, "1 · POINTS");
        assert!(w > fake_measure("1 · POINTS", CAPTION, Weight::SemiBold));
    }

    #[test]
    fn wrap_breaks_by_pixel_width() {
        let m = |s: &str| s.chars().count() as f32 * 7.0;
        let text = "No route between these points with the selected road types";
        let lines = wrap(text, 200.0, &m);
        assert_eq!(lines.join(" "), text);
        assert!(lines.len() >= 2 && lines.iter().all(|l| m(l) <= 200.0));
        assert!(wrap("", 200.0, &m).is_empty());
    }

    /// Text the chrome draws in SemiBold or Bold must hit the pre-rasterised atlases.
    #[test]
    fn fixed_chrome_strings_are_common() {
        let fixed = [
            ATTRIBUTION,
            FPS_SAMPLE,
            DEBUG_LABEL,
            "Finding route…",
            "near",
            "in",
            "No orders yet",
            "Waiting for orders…",
            "Waiting…",
            "No restaurants here yet",
            "Pick an order",
            "Auto-pick in",
            "Take your time",
            "Making the order",
            "Ready in",
            "Picking up",
            "After the shop",
            "Delivering",
            "Best",
            "Take",
            "No restaurant in the open areas yet",
            "With the way to the restaurant and the wait",
            "Orders · 0123456789 to pick from",
            "0123456789 orders",
            "Go to shop now",
            "Delivered!",
            "0123456789 <· min km",
            "Levels · Classes · Paths",
            "1 · Points",
            "0123456789.,- m km",
            SCORE_SAMPLE,
            "+0123456789 €",
            "0123456789 €",
            PAUSED,
            SAVE_LABEL,
            QUIT_LABEL,
            SAVED_SAMPLE,
            SETTINGS_LABEL,
            BACK_LABEL,
            RESET_ALL_LABEL,
            RESET_QUESTION,
            CANCEL_LABEL,
            RESET_LABEL,
            LOAD_FAILED,
            RETRY_LABEL,
            "0123456789 / tiles",
            "On the map",
            "Without a position",
            "Unknown item",
            "No position",
            "Outside the areas",
            "Click on the map",
            "Set position",
            "Sold in shops",
            "Not sold",
            "New item",
            "+ pay",
            "× pay",
            "× per order",
            "Shop · 0123456789 in the cart",
            "Items",
            "Cart · 0123456789",
            "Close",
            "Add to cart",
            "0123456789 € more needed",
            "an order",
            "1 km would pay",
            "Still to save",
            "1 km order pays",
            "1 km pays",
            "Buy this area",
            "0123456789 more orders needed",
            "1 more order needed",
            "Orders pay ×1.5",
            "Unlock price",
            "Multiplier",
            "No effect",
            "Nothing for sale",
            "Remove, get 0123456789 € back",
            "Your cart is empty",
            "Go to shop after this order",
            "Add items first",
            "Shop is next",
            "On the way to the shop",
            "No shop in the open areas yet",
            "0123456789 items received",
            "1 item received",
            "Nothing to pick up",
        ];
        let fixed = fixed.into_iter().chain(RESET_WARNING).chain(RESET_FAILED);
        for s in fixed {
            assert!(s.chars().all(is_common), "{s}");
        }
    }

    /// Noto Sans Bold's widths, near enough: 0.572 em per character, 0.26 em per space.
    pub fn noto_measure(s: &str, size: u16, _: Weight) -> f32 {
        let ems: f32 = s.chars().map(|c| if c == ' ' { 0.26 } else { 0.572 }).sum();
        ems * size as f32
    }

    #[test]
    fn menu_at_two_window_sizes_is_pinned() {
        let line = |s: &str| (s.to_string(), caption(style::TEXT_SUBTLE));
        let at = |screen: Vec2, s: &str| menu_layout(screen, &line(s), &noto_measure);
        let (w800, w480) = (vec2(800.0, 600.0), vec2(480.0, 360.0));
        let menu = at(w800, "Saved 23 seconds ago");
        assert_eq!(
            menu,
            MenuLayout {
                card: Rect::new(309.0, 238.0, 182.0, 112.0),
                save: Rect::new(321.0, 292.0, 57.0, 28.0),
                quit: Rect::new(386.0, 292.0, 57.0, 28.0),
                gear: Rect::new(451.0, 292.0, 28.0, 28.0),
                line: Rect::new(321.0, 330.0, 158.0, 12.0),
            }
        );
        assert_eq!(
            settings_layout(&menu),
            SettingsLayout {
                card: Rect::new(309.0, 238.0, 182.0, 100.0),
                back: Rect::new(321.0, 262.0, 28.0, 28.0),
                title: Rect::new(353.0, 262.0, 126.0, 28.0),
                reset_all: Rect::new(321.0, 298.0, 158.0, 28.0),
            }
        );
        assert_eq!(
            confirm_layout(&menu),
            ConfirmLayout {
                card: Rect::new(309.0, 238.0, 182.0, 136.0),
                question: Rect::new(321.0, 270.0, 158.0, 16.0),
                lines: [
                    Rect::new(321.0, 290.0, 158.0, 16.0),
                    Rect::new(321.0, 306.0, 158.0, 16.0),
                ],
                cancel: Rect::new(321.0, 334.0, 75.0, 28.0),
                reset: Rect::new(404.0, 334.0, 75.0, 28.0),
            }
        );
        // No line up to 999 seconds changes it.
        for s in ["Saved just now", "Saved 999 seconds ago"] {
            assert_eq!(at(w800, s), menu, "{s}");
        }
        let small = at(w480, "Not saved yet");
        assert_eq!(
            small,
            MenuLayout {
                card: Rect::new(149.0, 118.0, 182.0, 112.0),
                save: Rect::new(161.0, 172.0, 57.0, 28.0),
                quit: Rect::new(226.0, 172.0, 57.0, 28.0),
                gear: Rect::new(291.0, 172.0, 28.0, 28.0),
                line: Rect::new(161.0, 210.0, 158.0, 12.0),
            }
        );
        assert_eq!(
            settings_layout(&small),
            SettingsLayout {
                card: Rect::new(149.0, 118.0, 182.0, 100.0),
                back: Rect::new(161.0, 142.0, 28.0, 28.0),
                title: Rect::new(193.0, 142.0, 126.0, 28.0),
                reset_all: Rect::new(161.0, 178.0, 158.0, 28.0),
            }
        );
        assert_eq!(
            confirm_layout(&small),
            ConfirmLayout {
                card: Rect::new(149.0, 118.0, 182.0, 136.0),
                question: Rect::new(161.0, 150.0, 158.0, 16.0),
                lines: [
                    Rect::new(161.0, 170.0, 158.0, 16.0),
                    Rect::new(161.0, 186.0, 158.0, 16.0),
                ],
                cancel: Rect::new(161.0, 214.0, 75.0, 28.0),
                reset: Rect::new(244.0, 214.0, 75.0, 28.0),
            }
        );
        // A longer line widens both buttons, and the card stays centred.
        let long = at(w800, "Saved 123456 seconds ago");
        assert!(long.card.w > menu.card.w && long.save.w == long.quit.w);
        assert!((long.card.center().x - w800.x / 2.0).abs() <= 0.5);
        assert_eq!(long.quit.x, long.save.right() + 8.0);
        let text_w = noto_measure("Saved 123456 seconds ago", CAPTION, Weight::Regular);
        assert!(long.line.w >= text_w && long.line.right() + PAD == long.card.right());

        for menu in [menu, small, long] {
            let (settings, confirm) = (settings_layout(&menu), confirm_layout(&menu));
            for (card, controls) in [
                (menu.card, vec![menu.save, menu.quit, menu.gear]),
                (settings.card, vec![settings.back, settings.reset_all]),
                (confirm.card, vec![confirm.cancel, confirm.reset]),
            ] {
                for (i, r) in controls.iter().enumerate() {
                    assert_eq!(inset(card, PAD).combine_with(*r), inset(card, PAD));
                    let near = |other: &Rect| inset(*other, -3.9).overlaps(r);
                    assert!(!controls[..i].iter().any(near), "{controls:?}");
                }
            }
        }
    }

    #[test]
    fn loading_fits_two_window_sizes() {
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0)] {
            let c = screen / 2.0;
            for tiles in ["17 / 41 tiles", "998 / 999 tiles"] {
                let l = loading_layout(screen, tiles, &noto_measure);
                assert_eq!(l.route[0], c + vec2(-120.0, 20.0));
                assert_eq!(l.route[3], c + vec2(120.0, -20.0));
                assert_eq!(l.caption.center(), c + vec2(0.0, 52.0));
                let row = l.message.combine_with(l.retry);
                assert_eq!((row.y, row.h), (c.y + 44.0, 28.0));
                assert_eq!(l.retry.x, l.message.right() + 12.0);
                assert!((row.center().x - c.x).abs() <= 0.5);
                // Everywhere the player's halo (r 21) can be along the route.
                let halo = Rect::new(c.x - 141.0, c.y - 41.0, 282.0, 82.0);
                for r in [l.caption, row, halo] {
                    assert!(r.x >= 0.0 && r.right() <= screen.x, "{r:?} at {screen}");
                    assert!(r.y >= 0.0 && r.bottom() <= screen.y, "{r:?} at {screen}");
                }
                assert!(!halo.overlaps(&l.caption) && !halo.overlaps(&row));
            }
        }
    }

    #[test]
    fn he_stands_at_his_share_of_the_loading_route() {
        let l = loading_layout(vec2(800.0, 600.0), "", &noto_measure);
        for (share, at) in [
            (0.0, (280.0, 320.0)),
            (17.0 / 41.0, (378.7, 301.3)),
            (1.0, (520.0, 280.0)),
        ] {
            let walked = walked(&l.route, share);
            assert!(
                walked[walked.len() - 1].distance(at.into()) < 0.1,
                "{walked:?}"
            );
        }
    }

    #[test]
    fn easings_run_from_0_to_1() {
        for ease in [ease_out, ease_in_out] {
            assert_eq!([-1.0, 0.0, 1.0, 2.0].map(ease), [0.0, 0.0, 1.0, 1.0]);
            assert!((0..100).all(|i| ease(i as f32 / 100.0) <= ease((i + 1) as f32 / 100.0)));
        }
        assert_eq!(ease_in_out(0.5), 0.5);
        assert!(ease_out(0.5) > 0.9);
    }

    #[test]
    fn a_tooltip_fades_in_and_goes_at_once() {
        let mut fade = TipFade::default();
        assert_eq!(fade.step(Some("Follow"), 5.0), 0.0);
        let half = fade.step(Some("Follow"), 5.05);
        assert!(half > 0.0 && half < 1.0, "{half}");
        assert_eq!(fade.step(Some("Follow"), 5.15), 1.0);
        assert_eq!(fade.step(Some("Follow"), 9.0), 1.0);
        // Another control's starts again.
        assert_eq!(fade.step(Some("Path"), 9.0), 0.0);
        assert_eq!(fade.step(Some("Path"), 9.2), 1.0);
        // So does the same one after the pointer left.
        assert_eq!(fade.step(None, 9.3), 0.0);
        assert_eq!(fade.step(Some("Path"), 9.4), 0.0);
    }

    #[test]
    fn corners_stay_on_screen_and_apart() {
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0), vec2(330.0, 360.0)] {
            for fps in [None, Some("60 fps · z15.00"), Some("144 fps · z15.00")] {
                let c = corners(screen, &fake_measure, fps);
                for r in [c.debug, c.attribution] {
                    assert!(
                        r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.x && r.bottom() <= screen.y,
                        "{r:?}"
                    );
                }
                assert!(!c.debug.overlaps(&c.attribution));
                assert_eq!(c.attribution.x, 0.0);
                assert_eq!(c.attribution.bottom(), screen.y);
            }
        }
        // Room for the word from 616 on, only the icon under it.
        let pill = |w: f32| corners(vec2(w, 600.0), &fake_measure, None).debug;
        let full = pill(800.0).w;
        assert!(full > ICON_PILL_W);
        for (w, want) in [(480.0, 36.0), (615.0, 36.0), (616.0, full)] {
            assert_eq!(pill(w), Rect::new(w - 12.0 - want, 12.0, want, 32.0));
        }
        // The old Debug button click still lands on the pill.
        assert!(
            corners(vec2(800.0, 600.0), &fake_measure, None)
                .debug
                .contains(vec2(766.0, 16.0))
        );
    }

    /// The credits hang off the window's left edge, so the strip may only ever grow right.
    #[test]
    fn the_attribution_strip_grows_right_for_the_fps() {
        let strip = |w: f32, fps| corners(vec2(w, 600.0), &fake_measure, fps).attribution;
        let credits = strip(800.0, None);
        let two = strip(800.0, Some("9 fps · z2.00"));
        assert_eq!(two, strip(800.0, Some("60 fps · z15.00")));
        let three = strip(800.0, Some("144 fps · z15.00"));
        for (r, fps) in [(two, "60 fps · z15.00"), (three, "144 fps · z15.00")] {
            assert_eq!((r.x, r.y, r.h), (0.0, credits.y, credits.h));
            // 8 px of padding, the text, then 12 to the credits' own 8 px padding.
            let fps_w = fake_measure(fps, CAPTION, Weight::Regular).ceil();
            assert_eq!(r.w, credits.w + 12.0 + fps_w);
        }
        // Too narrow for both: only the credits.
        assert_eq!(strip(two.w, Some("60 fps · z15.00")).w, two.w);
        assert_eq!(strip(two.w - 1.0, Some("60 fps · z15.00")).w, credits.w);
    }

    #[test]
    fn column_ignores_presses_outside_its_clip() {
        let measure = fake_measure;
        let input = Input {
            mouse: vec2(20.0, 15.0),
            pressed: true,
        };
        let r = Rect::new(10.0, 10.0, 200.0, 400.0);
        let mut on = false;
        let mut inside = Column::new(r, r, input, None, &measure);
        assert!(inside.switch_row("Show", &mut on) && on);
        let clip = Rect::new(10.0, 100.0, 200.0, 300.0);
        let mut outside = Column::new(r, clip, input, None, &measure);
        assert!(!outside.switch_row("Show", &mut on) && on);
    }
}
