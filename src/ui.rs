//! Hand-drawn chrome in the "Clean cards" look (`docs/design-system.md`): rounded rects, faked
//! shadows, cards, pills, text, switches, buttons, and `Column`, the debug window's immediate-mode
//! layout. Every layout is a pure function of a `Measure`, so tests check the rects without a window.
#![cfg_attr(not(debug_assertions), allow(dead_code))]

use macroquad::models::{Mesh, Vertex, draw_mesh};
use macroquad::prelude::*;
use osm_walker::style::{self, hex, rgba};

use crate::label_draw::{LabelFont, Weight};
use crate::pixel;

/// The chrome's three type sizes.
pub const TITLE: u16 = 17;
pub const BODY: u16 = 13;
pub const CAPTION: u16 = 11;
/// Card padding, and the margin from every window edge to cards and pills.
pub const PAD: f32 = 12.0;
pub const MARGIN: f32 = 12.0;
pub const CARD_RADIUS: f32 = 12.0;
pub const PILL_RADIUS: f32 = 8.0;
pub const CONTROL_RADIUS: f32 = 6.0;
/// Buttons, fields and switch rows.
pub const CONTROL_H: f32 = 28.0;
pub const SWITCH_W: f32 = 36.0;
pub const SWITCH_H: f32 = 20.0;
/// The segmented control: track height and its inset around the cells.
pub const SEGMENTED_H: f32 = 32.0;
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
    let vertices = [&[r.center()], &outline[..]].concat();
    let n = outline.len() as u16;
    let indices = (0..n).flat_map(|i| [0, i + 1, (i + 1) % n + 1]).collect();
    fill(vertices, indices, color);
}

fn fill(points: Vec<Vec2>, indices: Vec<u16>, color: Color) {
    let vertex = |p: Vec2| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, color);
    draw_mesh(&Mesh {
        vertices: points.into_iter().map(vertex).collect(),
        indices,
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

/// A card: the game panel, the debug window, the hover card.
pub fn card(r: Rect) {
    shadow(r, CARD_RADIUS, 4, 0.05);
    rounded_rect(r, CARD_RADIUS, hex(style::SURFACE));
}

/// A corner pill: FPS and the Debug button.
pub fn pill(r: Rect) {
    shadow(r, PILL_RADIUS, 2, 0.06);
    rounded_rect(r, PILL_RADIUS, hex(style::SURFACE));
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

fn text_on(font: &LabelFont, s: &str, x: f32, baseline: f32, look: Look) {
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

fn text_centred(font: &LabelFont, s: &str, r: Rect, look: Look) {
    let x = r.x + (r.w - font.measure(s, look.0, look.1)) / 2.0;
    text(font, s, x, r.y + r.h / 2.0, look);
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
}

impl ButtonKind {
    fn weight(self) -> Weight {
        match self {
            ButtonKind::Primary => Weight::SemiBold,
            _ => Weight::Regular,
        }
    }
}

/// A button's width for `label`.
pub fn button_width(label: &str, kind: ButtonKind, measure: Measure) -> f32 {
    (measure(label, BODY, kind.weight()) + 2.0 * BUTTON_PAD).ceil()
}

/// A rounded rect with a 1 px border.
fn bordered(r: Rect, radius: f32, fill: u32, border: u32) {
    let (r, line) = (pixel::round_rect(r), pixel::hairline());
    rounded_rect(r, radius, hex(border));
    rounded_rect(inset(r, line), radius - line, hex(fill));
}

pub fn button(font: &LabelFont, r: Rect, label: &str, kind: ButtonKind, hovered: bool) {
    use style::*;
    let (fill, border, ink) = match (kind, hovered) {
        (ButtonKind::Secondary, false) => (SURFACE, CONTROL_BORDER, TEXT),
        (ButtonKind::Secondary, true) => (TRACK, CONTROL_BORDER, TEXT),
        (ButtonKind::Primary, false) => (ACCENT, ACCENT, SURFACE),
        (ButtonKind::Primary, true) => (ACCENT_STRONG, ACCENT_STRONG, SURFACE),
        (ButtonKind::Armed, _) => (ACCENT_TINT, ACCENT, ACCENT_STRONG),
    };
    bordered(r, CONTROL_RADIUS, fill, border);
    text_centred(font, label, r, Look(BODY, kind.weight(), hex(ink)));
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
    rounded_rect(track, PILL_RADIUS, hex(style::TRACK));
    let cells = segment_rects(track, labels.len());
    for (i, (cell, label)) in cells.into_iter().zip(labels).enumerate() {
        if i == selected {
            shadow(cell, CONTROL_RADIUS, 1, 0.06);
            rounded_rect(cell, CONTROL_RADIUS, hex(style::SURFACE));
        }
        let (weight, ink) = segment_ink(i, selected, hovered);
        text_centred(font, label, cell, Look(BODY, weight, hex(ink)));
    }
}

/// A number field: right-aligned value, a caret when focused.
pub fn number_field(font: &LabelFont, r: Rect, value: &str, focused: bool) {
    let border = if focused {
        style::ACCENT
    } else {
        style::CONTROL_BORDER
    };
    bordered(r, CONTROL_RADIUS, style::SURFACE, border);
    let right = r.right() - 8.0;
    text_right(font, value, right, r.y + r.h / 2.0, body(style::TEXT));
    if focused {
        let c = pixel::round_rect(Rect::new(right + 1.0, r.y + 7.0, 1.0, r.h - 14.0));
        draw_rectangle(c.x, c.y, pixel::hairline(), c.h, hex(style::TEXT));
    }
}

/// A 6 px bar split into `parts` (share, colour) over a `HAIRLINE` track.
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
    ChevronRight,
    ChevronDown,
    Sliders,
}

pub fn icon(icon: Icon, c: Vec2, color: Color) {
    let line = |ax, ay, bx, by| draw_line(c.x + ax, c.y + ay, c.x + bx, c.y + by, 1.5, color);
    match icon {
        Icon::Close => {
            line(-5.0, -5.0, 5.0, 5.0);
            line(-5.0, 5.0, 5.0, -5.0);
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
                draw_circle(c.x + knob, c.y + dy, 2.0, color);
            }
        }
    }
}

/// A dark tip with `label` under `at`, kept on screen.
pub fn tooltip(font: &LabelFont, at: Vec2, label: &str) {
    let w = font.measure(label, BODY, Weight::Regular) + 16.0;
    let h = 24.0;
    let x = (at.x - w / 2.0).clamp(4.0, (screen_width() - w - 4.0).max(4.0));
    // Below `at`, else above: clamping would cover the control it names.
    let below = at.y + 20.0;
    let fits = below + h <= screen_height() - 4.0;
    let y = if fits { below } else { at.y - 20.0 - h };
    rounded_rect(Rect::new(x, y, w, h), CONTROL_RADIUS, hex(style::TEXT));
    text(font, label, x + 8.0, y + h / 2.0, body(style::SURFACE));
}

pub const FPS_SAMPLE: &str = "00 fps · z00.00";
pub const DEBUG_LABEL: &str = "Debug";
pub const ATTRIBUTION: &str = "© OpenFreeMap © OpenMapTiles · Data © OpenStreetMap";
const FPS_H: f32 = 24.0;
const DEBUG_H: f32 = 32.0;
const PILL_PAD: f32 = 10.0;
const ICON_W: f32 = 14.0;
/// Caption text plus 2 px above and below.
pub const ATTRIBUTION_H: f32 = 18.0;

/// The fixed corner chrome: FPS pill top left, Debug pill top right, attribution bottom right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    pub fps: Rect,
    pub debug: Rect,
    pub attribution: Rect,
}

pub fn corners(screen: Vec2, measure: Measure) -> Corners {
    let width = |s, size| measure(s, size, Weight::Regular);
    let fps_w = (width(FPS_SAMPLE, BODY) + 2.0 * PILL_PAD).ceil();
    let debug_w = (PILL_PAD + ICON_W + 6.0 + width(DEBUG_LABEL, BODY) + 12.0).ceil();
    let (w, h) = ((width(ATTRIBUTION, CAPTION) + 16.0).ceil(), ATTRIBUTION_H);
    Corners {
        fps: Rect::new(MARGIN, MARGIN, fps_w, FPS_H),
        debug: Rect::new(screen.x - MARGIN - debug_w, MARGIN, debug_w, DEBUG_H),
        attribution: Rect::new(screen.x - w, screen.y - h, w, h),
    }
}

/// The FPS pill: "60 fps · z15.00", right-aligned. Two decimals always, so wheel steps don't shift it.
pub fn draw_fps(font: &LabelFont, r: Rect, fps: u32, zoom: f64) {
    pill(r);
    let (label, right) = (format!("{fps} fps · z{zoom:.2}"), r.right() - PILL_PAD);
    text_right(
        font,
        &label,
        right,
        r.y + r.h / 2.0,
        body(style::TEXT_MUTED),
    );
}

/// The Debug pill: a sliders icon and "Debug".
pub fn draw_debug_pill(font: &LabelFont, r: Rect, hovered: bool) {
    pill(r);
    if hovered {
        rounded_rect(inset(r, 2.0), PILL_RADIUS - 2.0, hex(style::TRACK));
    }
    let cy = r.y + r.h / 2.0;
    let at = vec2(r.x + PILL_PAD + ICON_W / 2.0, cy);
    icon(Icon::Sliders, at, hex(style::TEXT_MUTED));
    let x = r.x + PILL_PAD + ICON_W + 6.0;
    text(font, DEBUG_LABEL, x, cy, body(style::TEXT));
}

/// The attribution, flush bottom right with a rounded top-left corner.
pub fn draw_attribution(font: &LabelFont, r: Rect) {
    // Rounded top left only: the other rounded corners fall past the window edges.
    let past = Rect::new(r.x, r.y, r.w + CONTROL_RADIUS, r.h + CONTROL_RADIUS);
    rounded_rect(past, CONTROL_RADIUS, hex(style::SURFACE));
    let look = caption(style::TEXT_MUTED);
    text(font, ATTRIBUTION, r.x + 8.0, r.y + r.h / 2.0, look);
}

/// The score pill keeps this text's width from 0 € to 999 € (Noto Sans digits are tabular).
pub const SCORE_SAMPLE: &str = "000 €";
const SCORE_H: f32 = 32.0;

/// The score pill: top centre, level with the corner pills. It moves sideways only to keep 8 px
/// from the FPS pill and from `right_limit` (the x of the top-right chrome); with no room between
/// them it drops under the FPS pill.
pub fn score_pill(
    screen: Vec2,
    measure: Measure,
    fps: Rect,
    right_limit: f32,
    amount: u64,
) -> Rect {
    let width = |s: &str| measure(s, TITLE, Weight::Bold);
    let text_w = width(SCORE_SAMPLE).max(width(&format!("{amount} €")));
    let w = (text_w + 2.0 * PAD).ceil();
    let (lo, hi) = (fps.right() + 8.0, right_limit - 8.0 - w);
    if lo <= hi {
        let x = ((screen.x - w) / 2.0).round().clamp(lo, hi);
        Rect::new(x, MARGIN, w, SCORE_H)
    } else {
        Rect::new(MARGIN, fps.bottom() + 8.0, w, SCORE_H)
    }
}

fn lerp(a: Color, b: Color, t: f32) -> Color {
    Color::from_vec(a.to_vec().lerp(b.to_vec(), t))
}

/// The score pill: "{amount} €" centred, the amount in `TEXT` and "€" in `TEXT_SUBTLE`; `tint`
/// (0 to 1) blends the fill and both inks toward the arrival colours.
pub fn draw_score_pill(font: &LabelFont, r: Rect, amount: u64, tint: f32) {
    shadow(r, PILL_RADIUS, 2, 0.06);
    let fill = lerp(hex(style::SURFACE), hex(style::ACCENT_TINT), tint);
    rounded_rect(r, PILL_RADIUS, fill);
    let look = |rgb| {
        let ink = lerp(hex(rgb), hex(style::ACCENT_STRONG), tint);
        Look(TITLE, Weight::Bold, ink)
    };
    let amount = amount.to_string();
    let w = |s: &str| font.measure(s, TITLE, Weight::Bold);
    let (amount_w, space_w) = (w(&amount), w(" "));
    let x = (r.center().x - (amount_w + space_w + w("€")) / 2.0).round();
    let cy = r.y + r.h / 2.0;
    text(font, &amount, x, cy, look(style::TEXT));
    let euro_x = (x + amount_w + space_w).round();
    text(font, "€", euro_x, cy, look(style::TEXT_SUBTLE));
}

/// How dark the Esc menu's scrim is.
const SCRIM_ALPHA: f32 = 0.35;
const SAVE_LABEL: &str = "Save";
const QUIT_LABEL: &str = "Quit";
/// The Esc menu keeps this line's width up to 999 seconds.
const SAVED_SAMPLE: &str = "Saved 000 seconds ago";
const MENU_GAP: f32 = 8.0;
const SAVE_LINE_H: f32 = 12.0;

/// The Esc menu: its card in the middle of the window, the two buttons and the save line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuLayout {
    pub card: Rect,
    pub save: Rect,
    pub quit: Rect,
    pub line: Rect,
}

/// The buttons are equally wide, and together at least as wide as the save line.
pub fn menu_layout(screen: Vec2, line: &(String, Look), measure: Measure) -> MenuLayout {
    let &(ref text, Look(size, weight, _)) = line;
    let line_w = measure(SAVED_SAMPLE, CAPTION, Weight::Regular).max(measure(text, size, weight));
    let w = button_width(SAVE_LABEL, ButtonKind::Primary, measure)
        .max(button_width(QUIT_LABEL, ButtonKind::Secondary, measure))
        .max(((line_w - MENU_GAP) / 2.0).ceil());
    let size = vec2(
        2.0 * w + MENU_GAP + 2.0 * PAD,
        CONTROL_H + MENU_GAP + SAVE_LINE_H + 2.0 * PAD,
    );
    let at = ((screen - size) / 2.0).round();
    let card = Rect::new(at.x, at.y, size.x, size.y);
    let inner = inset(card, PAD);
    let save = Rect::new(inner.x, inner.y, w, CONTROL_H);
    MenuLayout {
        card,
        save,
        quit: Rect::new(save.right() + MENU_GAP, save.y, w, CONTROL_H),
        line: Rect::new(inner.x, save.bottom() + MENU_GAP, inner.w, SAVE_LINE_H),
    }
}

/// The Esc menu, over a scrim that dims the whole window. Save looks disabled unless `can_save`.
pub fn draw_menu(
    font: &LabelFont,
    screen: Vec2,
    menu: &MenuLayout,
    line: &(String, Look),
    mouse: Vec2,
    can_save: bool,
) {
    let scrim = rgba(style::SCRIM, SCRIM_ALPHA);
    draw_rectangle(0.0, 0.0, screen.x, screen.y, scrim);
    card(menu.card);
    let hovered = can_save && menu.save.contains(mouse);
    button(font, menu.save, SAVE_LABEL, ButtonKind::Primary, hovered);
    if !can_save {
        rounded_rect(menu.save, CONTROL_RADIUS, rgba(style::SURFACE, 0.6));
    }
    let hovered = menu.quit.contains(mouse);
    button(font, menu.quit, QUIT_LABEL, ButtonKind::Secondary, hovered);
    text_centred(font, &line.0, menu.line, line.1);
}

/// How long the arrival feedback (pill tint, earn chip) lasts, in seconds.
pub const EARN_S: f32 = 1.5;
pub const EARN_LABEL: &str = "+10 €";
const CHIP_H: f32 = 24.0;
/// From the player marker's centre to the chip's bottom: his halo's radius 18 and an 8 gap.
const CHIP_GAP: f32 = 26.0;

/// The pill's arrival tint `age` seconds after arriving: full for 1 s, then gone by `EARN_S`.
pub fn earn_tint(age: f32) -> f32 {
    (1.0 - (age - 1.0) / 0.5).clamp(0.0, 1.0)
}

/// The earn chip's opacity: in over 0.15 s, out with the tint.
pub fn earn_alpha(age: f32) -> f32 {
    (age / 0.15).min(1.0).min(earn_tint(age)).max(0.0)
}

/// How far the earn chip has risen: ease-out cubic to 16 px at `EARN_S`.
pub fn earn_rise(age: f32) -> f32 {
    16.0 * (1.0 - (1.0 - (age / EARN_S).min(1.0)).powi(3))
}

/// The earn chip, centred over `anchor` (the player's screen point), risen by `earn_rise(age)`.
pub fn earn_chip_rect(anchor: Vec2, age: f32, measure: Measure) -> Rect {
    let w = (measure(EARN_LABEL, BODY, Weight::SemiBold) + 2.0 * BUTTON_PAD).ceil();
    let y = anchor.y - CHIP_GAP - earn_rise(age) - CHIP_H;
    Rect::new((anchor.x - w / 2.0).round(), y.round(), w, CHIP_H)
}

/// The "+10 €" chip that pops over the player on arrival; nothing once it has faded.
pub fn draw_earn_chip(font: &LabelFont, anchor: Vec2, age: f32) {
    let a = earn_alpha(age);
    if a <= 0.0 {
        return;
    }
    let r = earn_chip_rect(anchor, age, &font.measurer());
    shadow(r, PILL_RADIUS, 2, 0.06 * a);
    let (edge, line) = (pixel::round_rect(r), pixel::hairline());
    rounded_ring(edge, PILL_RADIUS, line, rgba(style::ACCENT, a));
    let fill = rgba(style::ACCENT_TINT, a);
    rounded_rect(inset(edge, line), PILL_RADIUS - line, fill);
    let look = Look(BODY, Weight::SemiBold, rgba(style::ACCENT_STRONG, a));
    let w = font.measure(EARN_LABEL, BODY, Weight::SemiBold);
    let x = (r.x + (r.w - w) / 2.0).round();
    text(font, EARN_LABEL, x, r.y + r.h / 2.0, look);
}

/// A rounded rect's edge, `width` wide inside it, so a translucent edge never overlaps a fill
/// drawn within it.
pub fn rounded_ring(r: Rect, radius: f32, width: f32, color: Color) {
    let outer = rounded_points(r, radius);
    let inner = rounded_points(inset(r, width), radius - width);

    // Both outlines have the same points, one inside the other: a quad between each pair.
    let n = outer.len() as u16;
    let indices = (0..n)
        .flat_map(|i| {
            let j = (i + 1) % n;
            [i, j, n + i, j, n + j, n + i]
        })
        .collect();
    fill([outer, inner].concat(), indices, color);
}

/// This frame's mouse, for `Column`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub mouse: Vec2,
    /// A left press this frame.
    pub pressed: bool,
}

/// What a `Column` control is, for layout tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Button,
    Field,
    /// A whole-row hit target: switch rows and the collapsible row.
    Row,
    Segmented,
}

/// Immediate-mode vertical layout: each call takes the next rect down, draws it (when `font` is
/// set) and says whether it was pressed. With `font` `None` it only lays out, for tests.
pub struct Column<'a> {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// Presses outside it (the scrolled-away part of the window) do nothing.
    pub clip: Rect,
    pub input: Input,
    pub font: Option<&'a LabelFont>,
    pub measure: Measure<'a>,
    pub controls: Vec<(Rect, Control)>,
    /// An icon button's name and where to show it, when hovered.
    pub tooltip: Option<(Vec2, &'static str)>,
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

    fn pressed(&self, r: Rect) -> bool {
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
        self.controls.push((r, Control::Row));
        let pressed = self.pressed(r);
        if pressed {
            *on = !*on;
        }
        if let Some(font) = self.font {
            text(font, label, r.x, r.y + r.h / 2.0, body(style::TEXT));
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
        self.pressed(r)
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
            let w = button_width(label, kind, self.measure);
            if self.button(Rect::new(x, y, w, CONTROL_H), label, kind) {
                hit = Some(i);
            }
            x += w + 8.0;
        }
        hit
    }

    /// A 28x28 icon button named `name` (shown as a tooltip on hover).
    pub fn icon_button(&mut self, r: Rect, which: Icon, name: &'static str) -> bool {
        self.controls.push((r, Control::Button));
        let hovered = self.hovered(r);
        if hovered {
            self.tooltip = Some((vec2(r.center().x, r.bottom() - 16.0), name));
        }
        if self.font.is_some() {
            if hovered {
                rounded_rect(r, CONTROL_RADIUS, hex(style::TRACK));
            }
            icon(which, r.center(), hex(style::TEXT_MUTED));
        }
        self.pressed(r)
    }

    /// A segmented control over `labels`; a press on a cell selects it.
    pub fn segmented(&mut self, labels: &[&str], selected: &mut usize) -> bool {
        let track = self.take(SEGMENTED_H);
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
    pub fn field(&mut self, r: Rect, value: &str, focused: bool) -> bool {
        self.controls.push((r, Control::Field));
        if let Some(font) = self.font {
            number_field(font, r, value, focused);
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
        let track = Rect::new(0.0, 0.0, 276.0, SEGMENTED_H);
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
        let (glyphs, w) = heading_glyphs("Goal near", &fake_measure);
        let text: String = glyphs.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(text, "GOAL NEAR");
        assert!(w > fake_measure("GOAL NEAR", CAPTION, Weight::SemiBold));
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
            "GOAL",
            "GOAL NEAR",
            "GOAL IN",
            "No goal",
            "0123456789 <· min km",
            "Levels · Classes · Paths",
            "1 · Points",
            "0123456789.,- m km",
            SCORE_SAMPLE,
            EARN_LABEL,
            "0123456789 €",
            SAVE_LABEL,
            QUIT_LABEL,
            SAVED_SAMPLE,
        ];
        for s in fixed {
            assert!(s.chars().all(is_common), "{s}");
        }
        assert_eq!(EARN_LABEL, format!("+{} €", crate::save::EARN));
    }

    /// Noto Sans Bold's widths, near enough: 0.572 em per character, 0.26 em per space.
    pub fn noto_measure(s: &str, size: u16, _: Weight) -> f32 {
        let ems: f32 = s.chars().map(|c| if c == ' ' { 0.26 } else { 0.572 }).sum();
        ems * size as f32
    }

    /// The open debug window's left edge.
    #[cfg(debug_assertions)]
    fn window_x(screen: Vec2) -> Option<f32> {
        let c = corners(screen, &noto_measure);
        let chrome = crate::debug_ui::Chrome {
            pill: c.debug,
            panel: None,
            attribution: c.attribution,
        };
        Some(crate::debug_ui::window_rect(screen, 600.0, &chrome).x)
    }

    /// Release builds have no debug window.
    #[cfg(not(debug_assertions))]
    fn window_x(_: Vec2) -> Option<f32> {
        None
    }

    /// The release build has no top-right chrome: its limit keeps the pill `MARGIN` from the edge.
    fn release_limit(screen: Vec2) -> f32 {
        screen.x - MARGIN + 8.0
    }

    #[test]
    fn score_pill_at_800x600_is_pinned() {
        let screen = vec2(800.0, 600.0);
        let c = corners(screen, &noto_measure);
        let pill = |limit, amount| score_pill(screen, &noto_measure, c.fps, limit, amount);
        for limit in [Some(c.debug.x), window_x(screen)].into_iter().flatten() {
            for amount in [0, 10, 999] {
                assert_eq!(pill(limit, amount), Rect::new(366.0, 12.0, 68.0, 32.0));
            }
            assert_eq!(pill(limit, 1000), Rect::new(361.0, 12.0, 78.0, 32.0));
            assert_eq!(pill(limit, 12345), Rect::new(357.0, 12.0, 87.0, 32.0));
            for amount in [0, 1000, 12345] {
                let r = pill(limit, amount);
                assert!(
                    r.x >= c.fps.right() + 8.0 && r.right() + 8.0 <= limit,
                    "{r:?}"
                );
            }
        }
    }

    #[test]
    fn score_pill_clamps_and_falls_back() {
        let at = |screen: Vec2, limit| {
            let fps = corners(screen, &noto_measure).fps;
            score_pill(screen, &noto_measure, fps, limit, 0)
        };
        let (w800, w480) = (vec2(800.0, 600.0), vec2(480.0, 360.0));
        assert_eq!(
            at(w800, release_limit(w800)),
            Rect::new(366.0, 12.0, 68.0, 32.0)
        );
        let closed = corners(w480, &noto_measure).debug.x;
        assert_eq!(at(w480, closed), Rect::new(206.0, 12.0, 68.0, 32.0));
        let (w640, w380) = (vec2(640.0, 600.0), vec2(380.0, 600.0));
        if let (Some(x640), Some(x380)) = (window_x(w640), window_x(w380)) {
            assert_eq!(at(w640, x640), Rect::new(252.0, 12.0, 68.0, 32.0));
            // No room between the FPS pill and the window: under the FPS pill.
            assert_eq!(at(w380, x380), Rect::new(12.0, 44.0, 68.0, 32.0));
        }
        let limits = [Some(closed), Some(release_limit(w480)), window_x(w480)];
        for limit in limits.into_iter().flatten() {
            let r = at(w480, limit);
            assert!(
                r.x >= 0.0 && r.y >= 0.0 && r.right() <= w480.x && r.bottom() <= w480.y,
                "{r:?}"
            );
        }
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
                card: Rect::new(327.0, 264.0, 146.0, 72.0),
                save: Rect::new(339.0, 276.0, 57.0, 28.0),
                quit: Rect::new(404.0, 276.0, 57.0, 28.0),
                line: Rect::new(339.0, 312.0, 122.0, 12.0),
            }
        );
        // No line up to 999 seconds changes it.
        for s in ["Saved just now", "Saved 999 seconds ago"] {
            assert_eq!(at(w800, s), menu, "{s}");
        }
        assert_eq!(
            at(w480, "Not saved yet"),
            MenuLayout {
                card: Rect::new(167.0, 144.0, 146.0, 72.0),
                save: Rect::new(179.0, 156.0, 57.0, 28.0),
                quit: Rect::new(244.0, 156.0, 57.0, 28.0),
                line: Rect::new(179.0, 192.0, 122.0, 12.0),
            }
        );
        // A longer line widens both buttons, and the card stays centred.
        let long = at(w800, "Saved 123456 seconds ago");
        assert!(long.card.w > menu.card.w && long.save.w == long.quit.w);
        assert!((long.card.center() - w800 / 2.0).abs().max_element() <= 0.5);
        assert_eq!(long.quit.x, long.save.right() + 8.0);
        let text_w = noto_measure("Saved 123456 seconds ago", CAPTION, Weight::Regular);
        assert!(long.line.w >= text_w && long.line.right() + PAD == long.card.right());
    }

    #[test]
    fn earn_curves() {
        let ages = [0.0, 0.15, 0.6, 1.0, 1.25, 1.5, 2.0];
        let tint = [1.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0.0];
        let alpha = [0.0, 1.0, 1.0, 1.0, 0.5, 0.0, 0.0];
        for (i, age) in ages.into_iter().enumerate() {
            assert!((earn_tint(age) - tint[i]).abs() < 1e-6, "tint at {age}");
            assert!((earn_alpha(age) - alpha[i]).abs() < 1e-6, "alpha at {age}");
        }
        assert_eq!(earn_rise(0.0), 0.0);
        assert!((earn_rise(0.6) - 12.544).abs() < 1e-3, "{}", earn_rise(0.6));
        assert_eq!(earn_rise(EARN_S), 16.0);
        assert_eq!(earn_rise(2.0), 16.0);
    }

    #[test]
    fn earn_chip_rises_over_the_anchor() {
        let anchor = vec2(400.0, 300.0);
        assert_eq!(
            earn_chip_rect(anchor, 0.0, &noto_measure),
            Rect::new(373.0, 250.0, 54.0, 24.0)
        );
        assert_eq!(
            earn_chip_rect(anchor, EARN_S, &noto_measure),
            Rect::new(373.0, 234.0, 54.0, 24.0)
        );
    }

    #[test]
    fn corners_stay_on_screen_and_apart() {
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0)] {
            let c = corners(screen, &fake_measure);
            let all = [c.fps, c.debug, c.attribution];
            let bounds = Rect::new(0.0, 0.0, screen.x, screen.y);
            for r in all {
                assert!(
                    r.x >= 0.0 && r.y >= 0.0 && r.right() <= bounds.w && r.bottom() <= bounds.h,
                    "{r:?}"
                );
            }
            assert!(!c.fps.overlaps(&c.debug) && !c.debug.overlaps(&c.attribution));
            assert_eq!(c.attribution.right(), screen.x);
            assert_eq!(c.attribution.bottom(), screen.y);
        }
        // The old Debug button click still lands on the pill.
        assert!(
            corners(vec2(800.0, 600.0), &fake_measure)
                .debug
                .contains(vec2(766.0, 16.0))
        );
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
