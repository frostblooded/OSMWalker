//! Hand-drawn chrome in the "Clean cards" look (`docs/design-system.md`): rounded rects, faked
//! shadows, cards, pills, text, switches, buttons, and `Column`, the debug window's immediate-mode
//! layout. Every layout is a pure function of a `Measure`, so tests check the rects without a window.
#![cfg_attr(not(debug_assertions), allow(dead_code))]

use macroquad::models::{Mesh, Vertex, draw_mesh};
use macroquad::prelude::*;
use osm_walker::style::{self, hex, rgba};

use crate::label_draw::{LabelFont, Weight};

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

/// `v` moved to the nearest real pixel at display scale `dpi`.
pub fn snap(v: f32, dpi: f32) -> f32 {
    (v * dpi).round() / dpi
}

/// `r` with its four edges on real pixels; unchanged at scale 1.
pub fn snap_rect(r: Rect, dpi: f32) -> Rect {
    if dpi == 1.0 {
        return r;
    }
    let (x, y) = (snap(r.x, dpi), snap(r.y, dpi));
    Rect::new(x, y, snap(r.right(), dpi) - x, snap(r.bottom(), dpi) - y)
}

/// The thickness of a "1 px" line: the scale rounded to whole real pixels, at least 1.
pub fn hairline(dpi: f32) -> f32 {
    dpi.round().max(1.0) / dpi
}

/// `r` shrunk by `by` on every side.
fn inset(r: Rect, by: f32) -> Rect {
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
    let r = snap_rect(r, screen_dpi_scale());
    let outline = rounded_points(r, radius);
    let vertex = |p: Vec2| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, color);
    let mut vertices = vec![vertex(r.center())];
    vertices.extend(outline.iter().map(|&p| vertex(p)));
    let n = outline.len() as u16;
    let indices = (0..n).flat_map(|i| [0, i + 1, (i + 1) % n + 1]).collect();
    draw_mesh(&Mesh {
        vertices,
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
    rounded_rect(r, PILL_RADIUS, style::SURFACE_PILL);
}

pub fn text(
    font: &LabelFont,
    s: &str,
    x: f32,
    baseline: f32,
    size: u16,
    weight: Weight,
    color: Color,
) {
    let params = TextParams {
        font: Some(font.font(s, weight)),
        font_size: size,
        color,
        ..Default::default()
    };
    let dpi = screen_dpi_scale();
    draw_text_ex(s, snap(x, dpi), snap(baseline, dpi), params);
}

/// Text whose right edge sits at `right`, so changing numbers keep it still.
pub fn text_right(
    font: &LabelFont,
    s: &str,
    right: f32,
    baseline: f32,
    size: u16,
    weight: Weight,
    color: Color,
) {
    text(
        font,
        s,
        right - font.measure(s, size, weight),
        baseline,
        size,
        weight,
        color,
    );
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
    let measure = |s: &str, size, weight| font.measure(s, size, weight);
    let color = hex(style::TEXT_SUBTLE);
    for (c, dx) in heading_glyphs(s, &measure).0 {
        text(font, &c, x + dx, baseline, CAPTION, Weight::SemiBold, color);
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
    let dpi = screen_dpi_scale();
    let r = snap_rect(Rect::new(x, y, w, 1.0), dpi);
    draw_rectangle(r.x, r.y, r.w, hairline(dpi), hex(style::HAIRLINE));
}

/// An 8 px dot before a value.
pub fn status_dot(centre: Vec2, rgb: u32) {
    draw_circle(centre.x, centre.y, 4.0, hex(rgb));
}

/// Centre of a switch's knob: 2 px in from the left when off, from the right when on.
pub fn switch_knob(track: Rect, on: bool) -> Vec2 {
    let r = track.h / 2.0 - 2.0;
    let x = if on {
        track.right() - 2.0 - r
    } else {
        track.x + 2.0 + r
    };
    vec2(x, track.y + track.h / 2.0)
}

pub fn switch(track: Rect, on: bool) {
    let track = snap_rect(track, screen_dpi_scale());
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
    let dpi = screen_dpi_scale();
    let (r, line) = (snap_rect(r, dpi), hairline(dpi));
    rounded_rect(r, radius, hex(border));
    rounded_rect(inset(r, line), radius - line, hex(fill));
}

pub fn button(font: &LabelFont, r: Rect, label: &str, kind: ButtonKind, hovered: bool) {
    let (fill, border, ink) = match kind {
        ButtonKind::Secondary => (
            if hovered {
                style::TRACK
            } else {
                style::SURFACE
            },
            style::CONTROL_BORDER,
            style::TEXT,
        ),
        ButtonKind::Primary => {
            let fill = if hovered {
                style::ACCENT_STRONG
            } else {
                style::ACCENT
            };
            (fill, fill, style::SURFACE)
        }
        ButtonKind::Armed => (style::ACCENT_TINT, style::ACCENT, style::ACCENT_STRONG),
    };
    bordered(r, CONTROL_RADIUS, fill, border);
    let w = font.measure(label, BODY, kind.weight());
    let at = r.x + (r.w - w) / 2.0;
    let line = baseline(r.y + r.h / 2.0, BODY);
    text(font, label, at, line, BODY, kind.weight(), hex(ink));
}

/// The cells of a segmented control: equal, inset 3 in the track.
pub fn segment_rects(track: Rect, n: usize) -> Vec<Rect> {
    let w = (track.w - 2.0 * SEGMENTED_INSET) / n as f32;
    let h = track.h - 2.0 * SEGMENTED_INSET;
    (0..n)
        .map(|i| {
            Rect::new(
                track.x + SEGMENTED_INSET + i as f32 * w,
                track.y + SEGMENTED_INSET,
                w,
                h,
            )
        })
        .collect()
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
    for (i, (cell, label)) in segment_rects(track, labels.len())
        .into_iter()
        .zip(labels)
        .enumerate()
    {
        if i == selected {
            shadow(cell, CONTROL_RADIUS, 1, 0.06);
            rounded_rect(cell, CONTROL_RADIUS, hex(style::SURFACE));
        }
        let (weight, ink) = segment_ink(i, selected, hovered);
        let w = font.measure(label, BODY, weight);
        let line = baseline(cell.y + cell.h / 2.0, BODY);
        text(
            font,
            label,
            cell.x + (cell.w - w) / 2.0,
            line,
            BODY,
            weight,
            hex(ink),
        );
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
    let line = baseline(r.y + r.h / 2.0, BODY);
    text_right(
        font,
        value,
        right,
        line,
        BODY,
        Weight::Regular,
        hex(style::TEXT),
    );
    if focused {
        let dpi = screen_dpi_scale();
        let caret = snap_rect(Rect::new(right + 1.0, r.y + 7.0, 1.0, r.h - 14.0), dpi);
        draw_rectangle(caret.x, caret.y, hairline(dpi), caret.h, hex(style::TEXT));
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
            rounded_rect(
                Rect::new(x, r.y, w, r.h),
                (r.h / 2.0).min(w / 2.0),
                hex(rgb),
            );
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
    let line = |a: Vec2, b: Vec2| draw_line(a.x, a.y, b.x, b.y, 1.5, color);
    match icon {
        Icon::Close => {
            line(c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0));
            line(c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0));
        }
        Icon::ChevronRight => {
            line(c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0));
            line(c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0));
        }
        Icon::ChevronDown => {
            line(c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0));
            line(c + vec2(0.0, 2.0), c + vec2(4.0, -2.0));
        }
        Icon::Sliders => {
            for (dy, knob) in [(-4.0, 3.0), (0.0, -3.0), (4.0, 1.0)] {
                line(c + vec2(-7.0, dy), c + vec2(7.0, dy));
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
    let y = if below + h <= screen_height() - 4.0 {
        below
    } else {
        at.y - 20.0 - h
    };
    let r = Rect::new(x, y, w, h);
    rounded_rect(r, CONTROL_RADIUS, hex(style::TEXT));
    let line = baseline(y + h / 2.0, BODY);
    text(
        font,
        label,
        x + 8.0,
        line,
        BODY,
        Weight::Regular,
        hex(style::SURFACE),
    );
}

pub const FPS_SAMPLE: &str = "00 fps";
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
    let fps_w = (measure(FPS_SAMPLE, BODY, Weight::Regular) + 2.0 * PILL_PAD).ceil();
    let debug_w =
        (PILL_PAD + ICON_W + 6.0 + measure(DEBUG_LABEL, BODY, Weight::Regular) + 12.0).ceil();
    let attribution_w = (measure(ATTRIBUTION, CAPTION, Weight::Regular) + 16.0).ceil();
    Corners {
        fps: Rect::new(MARGIN, MARGIN, fps_w, FPS_H),
        debug: Rect::new(screen.x - MARGIN - debug_w, MARGIN, debug_w, DEBUG_H),
        attribution: Rect::new(
            screen.x - attribution_w,
            screen.y - ATTRIBUTION_H,
            attribution_w,
            ATTRIBUTION_H,
        ),
    }
}

/// The FPS pill: "60 fps", right-aligned.
pub fn draw_fps(font: &LabelFont, r: Rect, fps: u32) {
    pill(r);
    let line = baseline(r.y + r.h / 2.0, BODY);
    let label = format!("{fps} fps");
    text_right(
        font,
        &label,
        r.right() - PILL_PAD,
        line,
        BODY,
        Weight::Regular,
        hex(style::TEXT_MUTED),
    );
}

/// The Debug pill: a sliders icon and "Debug".
pub fn draw_debug_pill(font: &LabelFont, r: Rect, hovered: bool) {
    pill(r);
    if hovered {
        let inner = Rect::new(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h - 4.0);
        rounded_rect(inner, PILL_RADIUS - 2.0, hex(style::TRACK));
    }
    let cy = r.y + r.h / 2.0;
    icon(
        Icon::Sliders,
        vec2(r.x + PILL_PAD + ICON_W / 2.0, cy),
        hex(style::TEXT_MUTED),
    );
    let x = r.x + PILL_PAD + ICON_W + 6.0;
    text(
        font,
        DEBUG_LABEL,
        x,
        baseline(cy, BODY),
        BODY,
        Weight::Regular,
        hex(style::TEXT),
    );
}

/// The attribution, flush bottom right with a rounded top-left corner.
pub fn draw_attribution(font: &LabelFont, r: Rect) {
    // Rounded top left only: the other rounded corners fall past the window edges.
    let past = Rect::new(r.x, r.y, r.w + CONTROL_RADIUS, r.h + CONTROL_RADIUS);
    rounded_rect(past, CONTROL_RADIUS, style::SURFACE_ATTRIBUTION);
    let line = baseline(r.y + r.h / 2.0, CAPTION);
    text(
        font,
        ATTRIBUTION,
        r.x + 8.0,
        line,
        CAPTION,
        Weight::Regular,
        hex(style::TEXT_MUTED),
    );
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
    let text = format!("{amount} €");
    let text_w =
        measure(SCORE_SAMPLE, TITLE, Weight::Bold).max(measure(&text, TITLE, Weight::Bold));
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
    let fill = lerp(style::SURFACE_PILL, rgba(style::ACCENT_TINT, 0.94), tint);
    rounded_rect(r, PILL_RADIUS, fill);
    let ink = |rgb| lerp(hex(rgb), hex(style::ACCENT_STRONG), tint);
    let amount = amount.to_string();
    let w = |s: &str| font.measure(s, TITLE, Weight::Bold);
    let (amount_w, space_w) = (w(&amount), w(" "));
    let x = (r.center().x - (amount_w + space_w + w("€")) / 2.0).round();
    let line = baseline(r.y + r.h / 2.0, TITLE);
    text(
        font,
        &amount,
        x,
        line,
        TITLE,
        Weight::Bold,
        ink(style::TEXT),
    );
    let euro_x = (x + amount_w + space_w).round();
    text(
        font,
        "€",
        euro_x,
        line,
        TITLE,
        Weight::Bold,
        ink(style::TEXT_SUBTLE),
    );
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
    let bottom = anchor.y - CHIP_GAP - earn_rise(age);
    Rect::new(
        (anchor.x - w / 2.0).round(),
        (bottom - CHIP_H).round(),
        w,
        CHIP_H,
    )
}

/// The "+10 €" chip that pops over the player on arrival; nothing once it has faded.
pub fn draw_earn_chip(font: &LabelFont, anchor: Vec2, age: f32) {
    let a = earn_alpha(age);
    if a <= 0.0 {
        return;
    }
    let measure = |s: &str, size, weight| font.measure(s, size, weight);
    let r = earn_chip_rect(anchor, age, &measure);
    shadow(r, PILL_RADIUS, 2, 0.06 * a);
    let dpi = screen_dpi_scale();
    let (edge, line) = (snap_rect(r, dpi), hairline(dpi));
    rounded_ring(edge, PILL_RADIUS, line, rgba(style::ACCENT, a));
    let fill = rgba(style::ACCENT_TINT, a);
    rounded_rect(inset(edge, line), PILL_RADIUS - line, fill);
    let w = font.measure(EARN_LABEL, BODY, Weight::SemiBold);
    let line = baseline(r.y + r.h / 2.0, BODY);
    let ink = rgba(style::ACCENT_STRONG, a);
    text(
        font,
        EARN_LABEL,
        (r.x + (r.w - w) / 2.0).round(),
        line,
        BODY,
        Weight::SemiBold,
        ink,
    );
}

/// A rounded rect's edge, `width` wide inside it, so a translucent edge never overlaps a fill
/// drawn within it.
pub fn rounded_ring(r: Rect, radius: f32, width: f32, color: Color) {
    let outer = rounded_points(r, radius);
    let inner = rounded_points(inset(r, width), radius - width);
    let vertex = |p: &Vec2| Vertex::new(p.x, p.y, 0.0, 0.0, 0.0, color);
    let vertices = outer.iter().chain(&inner).map(vertex).collect();
    // Both outlines have the same points, one inside the other: a quad between each pair.
    let n = outer.len() as u16;
    let indices = (0..n)
        .flat_map(|i| {
            let j = (i + 1) % n;
            [i, j, n + i, j, n + j, n + i]
        })
        .collect();
    draw_mesh(&Mesh {
        vertices,
        indices,
        texture: None,
    });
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

    pub fn width(&self, s: &str, size: u16, weight: Weight) -> f32 {
        (self.measure)(s, size, weight)
    }

    pub fn text(&self, s: &str, x: f32, baseline: f32, size: u16, weight: Weight, rgb: u32) {
        if let Some(font) = self.font {
            text(font, s, x, baseline, size, weight, hex(rgb));
        }
    }

    pub fn text_right(
        &self,
        s: &str,
        right: f32,
        baseline: f32,
        size: u16,
        weight: Weight,
        rgb: u32,
    ) {
        let x = right - self.width(s, size, weight);
        self.text(s, x, baseline, size, weight, rgb);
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
        let line = baseline(r.y + r.h / 2.0, BODY);
        self.text(left, r.x, line, BODY, Weight::Regular, rgb);
        if let Some(right) = right {
            self.text_right(
                right,
                r.right(),
                line,
                BODY,
                Weight::Regular,
                style::TEXT_MUTED,
            );
        }
    }

    /// `s` in `rgb`, wrapped at spaces to the column width.
    pub fn wrapped(&mut self, s: &str, rgb: u32) {
        let measure = |line: &str| self.width(line, BODY, Weight::Regular);
        for line in wrap(s, self.w, &measure) {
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
            let line = baseline(r.y + r.h / 2.0, BODY);
            text(
                font,
                label,
                r.x,
                line,
                BODY,
                Weight::Regular,
                hex(style::TEXT),
            );
            let track = Rect::new(
                r.right() - SWITCH_W,
                r.y + (r.h - SWITCH_H) / 2.0,
                SWITCH_W,
                SWITCH_H,
            );
            switch(track, *on);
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
        let line = baseline(r.y + r.h / 2.0, BODY);
        self.text(label, r.x, line, BODY, Weight::Regular, style::TEXT);
        self.text_right(
            summary,
            r.right() - 16.0,
            line,
            BODY,
            Weight::Regular,
            style::TEXT_SUBTLE,
        );
        if self.font.is_some() {
            let which = if *open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            icon(
                which,
                vec2(r.right() - 5.0, r.y + r.h / 2.0),
                hex(style::TEXT_SUBTLE),
            );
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
    fn snapping_changes_nothing_at_100_percent() {
        let r = Rect::new(10.3, 20.7, 30.2, 41.9);
        assert_eq!(snap_rect(r, 1.0), r);
        assert_eq!(snap(10.3, 1.0), 10.0);
        assert_eq!(hairline(1.0), 1.0);
    }

    #[test]
    fn snapped_edges_and_hairlines_are_whole_real_pixels() {
        for (dpi, line) in [(1.25, 1.0), (1.5, 2.0), (1.75, 2.0), (2.0, 2.0), (3.0, 3.0)] {
            assert!((hairline(dpi) * dpi - line).abs() < 1e-4, "{dpi}");

            for r in [
                Rect::new(12.0, 484.0, 248.0, 108.0),
                Rect::new(13.4, 7.7, 1.0, 15.3),
            ] {
                let s = snap_rect(r, dpi);
                let edges = [
                    (r.x, s.x),
                    (r.y, s.y),
                    (r.right(), s.right()),
                    (r.bottom(), s.bottom()),
                ];
                for (from, to) in edges {
                    let real = to * dpi;
                    assert!((real - real.round()).abs() < 1e-3, "{to} at {dpi}");
                    assert!((to - from).abs() * dpi <= 0.5 + 1e-3, "{from} to {to}");
                }
            }
        }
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
        ];
        for s in fixed {
            assert!(s.chars().all(is_common), "{s}");
        }
        assert_eq!(EARN_LABEL, format!("+{} €", crate::save::EARN));
    }

    /// Noto Sans Bold's widths, near enough: 0.572 em per character, 0.26 em per space.
    fn noto_measure(s: &str, size: u16, _: Weight) -> f32 {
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
