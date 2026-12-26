//! The neighbourhoods on the map: a colour per area, dark with a padlock where conditions keep it
//! closed at the start, its name with every condition as large as fits inside it, and the card at
//! the mouse. The editor and the game's debug window (Areas page) show it.

use std::collections::{BTreeSet, HashMap, HashSet};

use macroquad::prelude::*;
use osm_walker::View;
use osm_walker::conditions::{Condition, Conditions};
use osm_walker::neighbourhoods::{AREAS, Area, Ring};
use osm_walker::style::{self, hex, rgba};

use crate::label_draw::{LabelFont, Weight};
use crate::pixel;
use crate::ui::{self, Icon, Measure};

/// An area ready to draw, in world fractions.
struct Shape {
    area: &'static Area,
    /// The name without "ж.к." and the like, unless another area would then share it.
    short: &'static str,
    color: u32,
    triangles: Vec<[(f64, f64); 3]>,
    /// Points inside it with their distance to its edge: the one furthest from the edge first,
    /// then the nearest to that one.
    spots: Vec<((f64, f64), f64)>,
}

/// How much of the conditions a label shows.
#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Name,
    /// A padlock and the values.
    Values,
    /// A heading and a row for each condition.
    Rows,
    /// A padlock alone.
    Lock,
}

#[derive(Clone)]
enum Line {
    Name(String, u16, Weight),
    Heading(&'static str),
    Row(&'static str, String),
    /// Values, after a padlock on the first line of them.
    Values(String, bool),
    Lock,
}

/// Lines centred on one axis, each with its size.
#[derive(Clone, Default)]
struct Block {
    lines: Vec<(Line, Vec2)>,
    size: Vec2,
}

struct Label {
    at: (f64, f64),
    block: Block,
    closed: bool,
}

pub struct AreaMap {
    shapes: Vec<Shape>,
    /// The labels and the zoom, conditions and goals they were placed for.
    labels: Option<(f64, Conditions, u64, Vec<Label>)>,
}

/// The conditions of `area`, in their order.
fn conditions_of<'a>(conditions: &'a Conditions, area: &Area) -> &'a [Condition] {
    conditions.get(&area.key).map_or(&[], Vec::as_slice)
}

/// Whether the area is closed to a player with `goals` goals behind him.
fn is_closed(list: &[Condition], goals: u64) -> bool {
    !list.iter().all(|c| c.is_met(goals))
}

/// How many areas a new player finds closed.
#[cfg(debug_assertions)]
pub fn closed_count(conditions: &Conditions) -> usize {
    conditions
        .values()
        .filter(|list| is_closed(list, 0))
        .count()
}

#[cfg(debug_assertions)]
pub fn count() -> usize {
    AREAS.len()
}

pub fn area_at(world: (f64, f64)) -> Option<usize> {
    AREAS.iter().position(|area| area.contains(world))
}

impl AreaMap {
    pub fn new() -> Self {
        let mut names: HashMap<&str, usize> = HashMap::new();
        for area in AREAS.iter() {
            *names.entry(bare(&area.name)).or_default() += 1;
        }
        let shape = |(area, color): (&'static Area, u32)| Shape {
            area,
            short: Some(bare(&area.name))
                .filter(|name| names[name] == 1)
                .unwrap_or(&area.name),
            color,
            triangles: triangles(area),
            spots: spots(area),
        };
        AreaMap {
            shapes: AREAS.iter().zip(area_colors()).map(shape).collect(),
            labels: None,
        }
    }

    /// Under the routes: the colours and the borders.
    pub fn draw_fills(&self, conditions: &Conditions, goals: u64, view: &View, screen: (f64, f64)) {
        let window = Rect::new(0.0, 0.0, screen.0 as f32, screen.1 as f32);
        let seen: Vec<&Shape> = self
            .shapes
            .iter()
            .filter(|shape| bounds(shape.area, view, screen).overlaps(&window))
            .collect();
        for shape in &seen {
            if is_closed(conditions_of(conditions, shape.area), goals) {
                fill(shape, view, screen, rgba(shape.color, 0.5));
                fill(shape, view, screen, rgba(style::TEXT, 0.35));
            } else {
                fill(shape, view, screen, rgba(shape.color, 0.3));
            }
        }
        for shape in &seen {
            for ring in shape.area.rings() {
                for w in pixels(ring, view, screen).windows(2) {
                    let color = rgba(style::TEXT_MUTED, 0.8);
                    draw_line(w[0].x, w[0].y, w[1].x, w[1].y, 1.5, color);
                }
            }
        }
    }

    pub fn draw_hovered(&self, area: usize, view: &View, screen: (f64, f64)) {
        let strokes = [(4.0, style::SURFACE), (2.0, style::ACCENT)];
        mark(&AREAS[area], view, screen, strokes);
    }

    pub fn draw_selected(&self, area: usize, view: &View, screen: (f64, f64)) {
        fill(&self.shapes[area], view, screen, rgba(style::ACCENT, 0.18));
        let strokes = [(6.0, style::SURFACE), (3.0, style::ACCENT)];
        mark(&AREAS[area], view, screen, strokes);
    }

    /// Places the labels again when the zoom or the conditions changed: panning never moves them.
    pub fn draw_labels(
        &mut self,
        conditions: &Conditions,
        goals: u64,
        view: &View,
        screen: (f64, f64),
        font: &LabelFont,
    ) {
        let stale = |(zoom, for_, at, _): &(f64, Conditions, u64, Vec<Label>)| {
            *zoom != view.zoom || for_ != conditions || *at != goals
        };
        if self.labels.as_ref().is_none_or(stale) {
            let labels = place(
                &self.shapes,
                conditions,
                goals,
                view.world_pixels(),
                &font.measurer(),
            );
            self.labels = Some((view.zoom, conditions.clone(), goals, labels));
        }
        let (_, _, _, labels) = self.labels.as_ref().expect("set above");
        let origin = AREAS[0].min;
        for label in labels {
            // From the map, so panning never makes the rounding flip.
            let x = ((label.at.0 - origin.0) * view.world_pixels()) as f32;
            let y = ((label.at.1 - origin.1) * view.world_pixels()) as f32;
            let at = pixel::round_on_map(vec2(x, y), view.pixel(origin, screen));
            let half = label.block.size / 2.0 + 2.0;
            let shown = at.x + half.x > 0.0
                && at.y + half.y > 0.0
                && at.x - half.x < screen.0 as f32
                && at.y - half.y < screen.1 as f32;
            if shown {
                // All halos first: one line's halo reaches the next line's letters.
                draw_block(&label.block, at, label.closed, true, font);
                draw_block(&label.block, at, label.closed, false, font);
            }
        }
    }
}

const HALO: [Vec2; 8] = [
    vec2(-2.0, 0.0),
    vec2(2.0, 0.0),
    vec2(0.0, -2.0),
    vec2(0.0, 2.0),
    vec2(-1.5, -1.5),
    vec2(1.5, -1.5),
    vec2(-1.5, 1.5),
    vec2(1.5, 1.5),
];

const PREFIXES: [&str; 7] = ["ж.к.", "кв.", "в.з.", "м.", "с.", "гр.", "яз."];

/// `name` without the kind of area before it.
fn bare(name: &str) -> &str {
    PREFIXES
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .map_or(name, str::trim_start)
}

/// `name` on two lines of the most even width; None when a line would be only a prefix or under
/// three characters.
fn wrap(name: &str, width: impl Fn(&str) -> f32) -> Option<Vec<&str>> {
    let widest = |lines: &Vec<&str>| lines.iter().map(|s| width(s)).fold(0.0, f32::max);
    name.match_indices(' ')
        .map(|(i, _)| vec![&name[..i], &name[i + 1..]])
        .filter(|lines| !PREFIXES.contains(&lines[0]) && lines[1].chars().count() > 2)
        .min_by(|a, b| widest(a).total_cmp(&widest(b)))
}

fn heading(rows: usize) -> &'static str {
    if rows == 1 {
        "Unlock condition"
    } else {
        "Unlock conditions"
    }
}

/// Between a row's name and value columns.
const ROW_GAP: f32 = 4.0;
/// More values than this go on another line.
const LINE_VALUES: usize = 6;
/// A padlock with no name this close to an open area's name would read as that area's.
const LOCK_GAP: f32 = 16.0;
/// From the padlock's left edge to the values.
const LOCK_W: f32 = 14.0;

fn block(names: &[&str], size: u16, list: &[Condition], detail: Detail, measure: Measure) -> Block {
    let (weight, name_h) = match size {
        ui::TITLE => (Weight::Bold, 22.0),
        ui::BODY => (Weight::SemiBold, 18.0),
        _ => (Weight::SemiBold, 14.0),
    };
    let mut block = Block::default();
    let mut push = |line, w: f32, h: f32| {
        block.lines.push((line, vec2(w, h)));
        block.size = vec2(block.size.x.max(w), block.size.y + h);
    };
    for name in names {
        let w = measure(name, size, weight);
        push(Line::Name(name.to_string(), size, weight), w, name_h);
    }
    if detail == Detail::Values {
        let values: Vec<String> = list.iter().map(|c| c.value()).collect();
        let lines: Vec<String> = values.chunks(LINE_VALUES).map(|v| v.join(" · ")).collect();
        let widths = lines
            .iter()
            .map(|s| measure(s, ui::CAPTION, Weight::SemiBold));
        // One width for all, so the lines start under each other.
        let w = LOCK_W + widths.fold(0.0, f32::max);
        for (i, line) in lines.into_iter().enumerate() {
            push(Line::Values(line, i == 0), w, 16.0);
        }
    }
    if detail == Detail::Rows {
        let title = heading(list.len());
        push(
            Line::Heading(title),
            ui::heading_glyphs(title, measure).1,
            18.0,
        );
        let widest = |widths: &mut dyn Iterator<Item = f32>| widths.fold(0.0, f32::max);
        // Two columns, so the values line up.
        let names = &mut list
            .iter()
            .map(|c| measure(c.name(), ui::BODY, Weight::Regular));
        let values = &mut list
            .iter()
            .map(|c| measure(&c.value(), ui::BODY, Weight::SemiBold));
        let w = widest(names) + ROW_GAP + widest(values);
        for condition in list {
            push(Line::Row(condition.name(), condition.value()), w, 18.0);
        }
    }
    if detail == Detail::Lock {
        push(Line::Lock, 10.0, 16.0);
    }
    block
}

/// Draws the halo or the ink of `block`.
fn draw_block(block: &Block, centre: Vec2, closed: bool, halo: bool, font: &LabelFont) {
    let (ink, muted, around) = if closed {
        (style::SURFACE, style::SURFACE, style::TEXT)
    } else {
        (style::TEXT, style::TEXT_MUTED, style::SURFACE)
    };
    let put = |s: &str, x: f32, cy: f32, size: u16, weight: Weight, rgb: u32| {
        // The halo is 2 px from the letters, whatever pixel those land on.
        let (x, y) = (pixel::round(x), pixel::round(ui::baseline(cy, size)));
        let offsets: &[Vec2] = if halo { &HALO } else { &[Vec2::ZERO] };
        for by in offsets {
            let params = TextParams {
                font: Some(font.font(s, weight)),
                font_size: size,
                color: hex(if halo { around } else { rgb }),
                ..Default::default()
            };
            draw_text_ex(s, x + by.x, y + by.y, params);
        }
    };
    let lock = |x: f32, cy: f32| {
        let c = vec2(x + 5.0, cy - 1.0);
        if halo {
            let color = hex(around);
            ui::rounded_rect(Rect::new(c.x - 7.0, c.y - 3.0, 14.0, 11.0), 3.5, color);
            draw_rectangle(c.x - 5.75, c.y - 3.0, 11.5, 3.0, color);
            draw_circle(c.x, c.y - 3.0, 5.75, color);
        } else {
            ui::icon(Icon::Lock, c, hex(ink));
        }
    };
    let mut y = centre.y - block.size.y / 2.0;
    for (line, size) in &block.lines {
        let (x, cy) = ((centre.x - size.x / 2.0).floor(), y + size.y / 2.0);
        match line {
            Line::Name(name, size, weight) => put(name, x, cy, *size, *weight, ink),
            Line::Heading(title) => {
                for (c, dx) in ui::heading_glyphs(title, &font.measurer()).0 {
                    put(&c, x + dx, cy + 1.0, ui::CAPTION, Weight::SemiBold, muted);
                }
            }
            Line::Row(name, value) => {
                put(name, x, cy, ui::BODY, Weight::Regular, ink);
                let at = x + size.x - font.measure(value, ui::BODY, Weight::SemiBold);
                put(value, at, cy, ui::BODY, Weight::SemiBold, ink);
            }
            Line::Values(values, first) => {
                if *first {
                    lock(x, cy);
                }
                put(values, x + LOCK_W, cy, ui::CAPTION, Weight::SemiBold, ink);
            }
            Line::Lock => lock(x, cy),
        }
        y += size.y;
    }
}

/// Every area's label at `scale` pixels per world: closed areas first, then the larger ones.
/// Off-screen areas count too, so the labels depend only on the zoom and the conditions.
fn place(
    shapes: &[Shape],
    conditions: &Conditions,
    goals: u64,
    scale: f64,
    measure: Measure,
) -> Vec<Label> {
    let mut order: Vec<(&Shape, &[Condition], bool)> = shapes
        .iter()
        .map(|shape| {
            let list = conditions_of(conditions, shape.area);
            (shape, list, is_closed(list, goals))
        })
        .collect();
    let size = |shape: &Shape| {
        let (min, max) = (shape.area.min, shape.area.max);
        (max.0 - min.0) * (max.1 - min.1)
    };
    order.sort_by(|a, b| b.2.cmp(&a.2).then(size(b.0).total_cmp(&size(a.0))));

    let origin = AREAS[0].min;
    let rect = |at: (f64, f64), size: Vec2| {
        let x = ((at.0 - origin.0) * scale) as f32 - size.x / 2.0;
        let y = ((at.1 - origin.1) * scale) as f32 - size.y / 2.0;
        Rect::new(x, y, size.x, size.y)
    };
    let mut taken: Vec<(Rect, bool)> = Vec::new();
    let mut labels = Vec::new();
    let mut small = Vec::new();
    for (shape, list, closed) in order {
        let found = blocks(shape, list, closed, measure)
            .into_iter()
            .find_map(|block| {
                let at = fit(shape, block.size + 6.0, scale)?;
                Some(Label { at, block, closed })
            });
        match found {
            Some(label) => {
                taken.push((rect(label.at, label.block.size), closed));
                labels.push(label);
            }
            None => small.push((shape, list, closed)),
        }
    }

    // Too small for its name: that may cross the border where no other label is.
    // `gap` is from closed areas' labels, `open_gap` from open ones.
    let free = |taken: &[(Rect, bool)], at, size, gap: f32, open_gap: f32| {
        let r = rect(at, size);
        taken.iter().all(|(other, closed)| {
            let gap = if *closed { gap } else { open_gap };
            !other.overlaps(&ui::inset(r, -gap))
        })
    };
    let mut nameless = Vec::new();
    for (shape, list, closed) in small {
        let (min, max) = (shape.area.min, shape.area.max);
        let (w, h) = (
            ((max.0 - min.0) * scale) as f32,
            ((max.1 - min.1) * scale) as f32,
        );
        let Some(&(middle, _)) = shape.spots.first().filter(|_| w.min(h) >= 9.0) else {
            continue;
        };
        let (wider, higher) = if closed { (1.7, 1.5) } else { (1.15, 1.1) };
        let details: &[Detail] = match (closed, list.len() > LINE_VALUES) {
            (true, false) => &[Detail::Values, Detail::Lock],
            // Lines of values would cover the neighbours.
            (true, true) => &[Detail::Lock],
            (false, _) => &[Detail::Name],
        };
        let names = names(shape.short, ui::CAPTION, measure);
        let named = details
            .iter()
            .flat_map(|&detail| names.iter().map(move |names| (names, detail)))
            .map(|(names, detail)| block(names, ui::CAPTION, list, detail, measure))
            .filter(|b| b.size.x <= w * wider && b.size.y <= h * higher)
            .find_map(|block| {
                let mut spots = shape.spots.iter().map(|&(at, _)| at);
                // The name stays over the area's middle.
                let centre = rect(middle, Vec2::ZERO).point();
                let at = spots.find(|&at| {
                    rect(at, block.size).contains(centre) && free(&taken, at, block.size, 6.0, 6.0)
                })?;
                Some((at, block))
            });
        if let Some((at, block)) = named {
            taken.push((rect(at, block.size), closed));
            labels.push(Label { at, block, closed });
        } else if closed {
            nameless.push((shape, list));
        }
    }
    // After every name, so none reads as a part of an open area's.
    for (shape, list) in nameless {
        let values = || {
            let block = block(&[], ui::CAPTION, list, Detail::Values, measure);
            let at = fit(shape, block.size, scale)?;
            free(&taken, at, block.size, 2.0, LOCK_GAP).then_some((at, block))
        };
        let lock = || {
            let size = vec2(10.0, 13.0);
            let lines = vec![(Line::Lock, size)];
            let deepest = shape.spots.first()?.1;
            let inside = deepest.min(size.x as f64 / 2.0 / scale);
            let mut spots = shape.spots.iter().filter(|spot| spot.1 >= inside);
            let &(at, _) = spots.find(|spot| free(&taken, spot.0, size, 2.0, LOCK_GAP))?;
            Some((at, Block { lines, size }))
        };
        if let Some((at, block)) = values().or_else(lock) {
            taken.push((rect(at, block.size), true));
            labels.push(Label {
                at,
                block,
                closed: true,
            });
        }
    }
    labels
}

/// `name` on one line, then on two.
fn names<'a>(name: &'a str, size: u16, measure: Measure) -> Vec<Vec<&'a str>> {
    let mut names = vec![vec![name]];
    names.extend(wrap(name, |s| measure(s, size, Weight::SemiBold)));
    names
}

/// What an area's label may say, the best first.
fn blocks(shape: &Shape, list: &[Condition], closed: bool, measure: Measure) -> Vec<Block> {
    let (full, short) = (shape.area.name.as_str(), shape.short);
    let rows = [
        (full, ui::TITLE, Detail::Rows),
        (full, ui::BODY, Detail::Rows),
    ];
    let forms = if closed {
        vec![
            (full, ui::BODY, Detail::Values),
            (short, ui::CAPTION, Detail::Values),
        ]
    } else {
        vec![
            (full, ui::TITLE, Detail::Name),
            (full, ui::BODY, Detail::Name),
            (short, ui::CAPTION, Detail::Name),
        ]
    };
    let rows = rows.into_iter().filter(|_| !list.is_empty());
    rows.chain(forms)
        .flat_map(|(name, size, detail)| {
            names(name, size, measure)
                .into_iter()
                .map(move |names| block(&names, size, list, detail, measure))
        })
        .collect()
}

/// The first of the area's spots where a box of `size` pixels lies wholly inside it.
fn fit(shape: &Shape, size: Vec2, scale: f64) -> Option<(f64, f64)> {
    let area = shape.area;
    let half = (size.x as f64 / 2.0 / scale, size.y as f64 / 2.0 / scale);
    if 2.0 * half.0 > area.max.0 - area.min.0 || 2.0 * half.1 > area.max.1 - area.min.1 {
        return None;
    }
    shape
        .spots
        .iter()
        .filter(|(_, to_edge)| *to_edge >= half.0.min(half.1))
        .map(|&(at, _)| at)
        .find(|&(x, y)| {
            let (min, max) = ((x - half.0, y - half.1), (x + half.0, y + half.1));
            // The middle is inside, so with no border in the box all of it is.
            !area
                .rings()
                .flat_map(|ring| ring.windows(2))
                .any(|w| crosses(w[0], w[1], min, max))
        })
}

/// Whether the line from `a` to `b` touches the box from `min` to `max`.
fn crosses(a: (f64, f64), b: (f64, f64), min: (f64, f64), max: (f64, f64)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (step, room) in [
        (-dx, a.0 - min.0),
        (dx, max.0 - a.0),
        (-dy, a.1 - min.1),
        (dy, max.1 - a.1),
    ] {
        if step == 0.0 {
            if room < 0.0 {
                return false;
            }
        } else if step < 0.0 {
            from = from.max(room / step);
        } else {
            to = to.min(room / step);
        }
    }
    from <= to
}

/// The card at the mouse: the area's name and its conditions, as many as fit in half the height
/// of `screen`, inside `screen` and off `avoid`.
pub fn draw_card(
    area: usize,
    conditions: &Conditions,
    mouse: Vec2,
    screen: Vec2,
    avoid: Rect,
    font: &LabelFont,
) {
    let name = AREAS[area].name.as_str();
    let list = conditions_of(conditions, &AREAS[area]);
    let max = ((screen.y / 2.0 - 68.0) / 20.0) as usize;
    let max = max.max(1);
    let shown = if list.len() > max {
        max - 1
    } else {
        list.len()
    };
    let mut rows: Vec<(String, String)> = list[..shown]
        .iter()
        .map(|c| (c.name().to_string(), c.value()))
        .collect();
    if shown < list.len() {
        rows.push((format!("and {} more", list.len() - shown), String::new()));
    }
    let mut w = font.measure(name, ui::BODY, Weight::SemiBold);
    let mut h = 2.0 * ui::PAD + 20.0;
    if !rows.is_empty() {
        w = w.max(ui::heading_glyphs(heading(list.len()), &font.measurer()).1);
        h += 24.0 + 20.0 * rows.len() as f32;
    }
    for (label, value) in &rows {
        let label = font.measure(label, ui::BODY, Weight::Regular);
        w = w.max(label + 24.0 + font.measure(value, ui::BODY, Weight::SemiBold));
    }
    let size = vec2((w + 2.0 * ui::PAD).ceil(), h);
    let (x, y) = osm_walker::hover::card_position(
        mouse.into(),
        size.into(),
        screen.into(),
        Some((avoid.x, avoid.y, avoid.w, avoid.h)),
    );
    let card = Rect::new(x, y, size.x, size.y);
    ui::card(card);
    let left = x + ui::PAD;
    ui::text(font, name, left, y + 22.0, ui::strong(style::TEXT));
    if !rows.is_empty() {
        let baseline = ui::baseline(y + 48.0, ui::CAPTION);
        ui::heading(font, heading(list.len()), left, baseline);
    }
    for (i, (label, value)) in rows.iter().enumerate() {
        let cy = y + 66.0 + 20.0 * i as f32;
        ui::text(font, label, left, cy, ui::body(style::TEXT_MUTED));
        ui::text_right(
            font,
            value,
            card.right() - ui::PAD,
            cy,
            ui::strong(style::TEXT),
        );
    }
}

fn mark(area: &Area, view: &View, screen: (f64, f64), strokes: [(f32, u32); 2]) {
    for (width, rgb) in strokes {
        for ring in area.rings() {
            for w in pixels(ring, view, screen).windows(2) {
                draw_line(w[0].x, w[0].y, w[1].x, w[1].y, width, hex(rgb));
                draw_circle(w[0].x, w[0].y, width / 2.0, hex(rgb));
            }
        }
    }
}

fn triangles(area: &Area) -> Vec<[(f64, f64); 3]> {
    let size = (area.max.0 - area.min.0, area.max.1 - area.min.1);
    let mut triangles = Vec::new();
    for part in &area.parts {
        let points: Vec<(f64, f64)> = part.iter().flatten().copied().collect();
        // As shares of the box: areas are tiny in world fractions.
        let flat: Vec<f64> = points
            .iter()
            .flat_map(|p| [(p.0 - area.min.0) / size.0, (p.1 - area.min.1) / size.1])
            .collect();
        let mut end = 0;
        let mut holes = Vec::new();
        for ring in part {
            if end > 0 {
                holes.push(end);
            }
            end += ring.len();
        }
        let corners = earcutr::earcut(&flat, &holes, 2).unwrap_or_default();
        triangles.extend(
            corners
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| [points[t[0]], points[t[1]], points[t[2]]]),
        );
    }
    triangles
}

/// The points of a grid over `area` that are inside it, as `Shape::spots` wants them.
fn spots(area: &Area) -> Vec<((f64, f64), f64)> {
    let size = (area.max.0 - area.min.0, area.max.1 - area.min.1);
    const STEPS: usize = 14;
    let share = |i: usize| (i as f64 + 0.5) / STEPS as f64;
    let to_edge = |p: (f64, f64)| {
        area.rings()
            .flat_map(|ring: &Ring| ring.windows(2))
            .map(|w| {
                let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
                let along = (p.0 - w[0].0) * dx + (p.1 - w[0].1) * dy;
                let t = (along / (dx * dx + dy * dy).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
                (w[0].0 + t * dx - p.0).hypot(w[0].1 + t * dy - p.1)
            })
            .fold(f64::MAX, f64::min)
    };
    let mut spots: Vec<((f64, f64), f64)> = (0..STEPS * STEPS)
        .map(|i| {
            let (x, y) = (share(i % STEPS), share(i / STEPS));
            (area.min.0 + size.0 * x, area.min.1 + size.1 * y)
        })
        .filter(|&p| area.contains(p))
        .map(|p| (p, to_edge(p)))
        .collect();
    let deepest = spots.iter().max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some(&((x, y), _)) = deepest {
        let from = |p: (f64, f64)| (p.0 - x).hypot(p.1 - y);
        spots.sort_by(|a, b| from(a.0).total_cmp(&from(b.0)));
    }
    spots
}

/// The area's box on screen.
fn bounds(area: &Area, view: &View, screen: (f64, f64)) -> Rect {
    let min = view.pixel(area.min, screen);
    let size = view.pixel(area.max, screen) - min;
    Rect::new(min.x, min.y, size.x, size.y)
}

/// `ring` in pixels, without points closer than a pixel to the last one.
fn pixels(ring: &Ring, view: &View, screen: (f64, f64)) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    for (i, &p) in ring.iter().enumerate() {
        let p = view.pixel(p, screen);
        let far = out.last().is_none_or(|last| last.distance(p) >= 1.0);
        if far || i + 1 == ring.len() {
            out.push(p);
        }
    }
    out
}

fn fill(shape: &Shape, view: &View, screen: (f64, f64), color: Color) {
    for t in &shape.triangles {
        let [a, b, c] = t.map(|p| view.pixel(p, screen));
        draw_triangle(a, b, c, color);
    }
}

/// For each of `AREAS`, the areas it shares a border line with.
fn neighbours() -> Vec<HashSet<usize>> {
    let mut lines: HashMap<[u64; 4], usize> = HashMap::new();
    let mut neighbours = vec![HashSet::new(); AREAS.len()];
    for (i, area) in AREAS.iter().enumerate() {
        for w in area.rings().flat_map(|ring| ring.windows(2)) {
            // Neighbours walk a shared line in opposite directions.
            let mut ends = [w[0], w[1]].map(|p| (p.0.to_bits(), p.1.to_bits()));
            ends.sort();
            let [a, b] = ends;
            if let Some(&other) = lines.get(&[a.0, a.1, b.0, b.1]) {
                if other != i {
                    neighbours[i].insert(other);
                    neighbours[other].insert(i);
                }
            } else {
                lines.insert([a.0, a.1, b.0, b.1], i);
            }
        }
    }
    neighbours
}

/// A colour for each of `AREAS`, never the same as a neighbour's: the areas with the fewest
/// neighbours go last, each to the least used colour still free there.
fn area_colors() -> Vec<u32> {
    let neighbours = neighbours();
    let mut left: BTreeSet<usize> = (0..AREAS.len()).collect();
    let mut order = Vec::new();
    while let Some(&i) = left
        .iter()
        .min_by_key(|&&i| neighbours[i].iter().filter(|n| left.contains(n)).count())
    {
        left.remove(&i);
        order.push(i);
    }
    let mut picked: Vec<Option<usize>> = vec![None; AREAS.len()];
    let mut used = [0; style::AREA_COLORS.len()];
    for i in order.into_iter().rev() {
        let taken = |color: usize| neighbours[i].iter().any(|&n| picked[n] == Some(color));
        let color = (0..used.len())
            .filter(|&color| !taken(color))
            .min_by_key(|&color| used[color])
            // More neighbours than colours: any will do.
            .unwrap_or(0);
        used[color] += 1;
        picked[i] = Some(color);
    }
    picked
        .into_iter()
        .map(|color| style::AREA_COLORS[color.expect("every area is in the order")])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::fake_measure;

    #[test]
    fn neighbours_never_share_a_colour() {
        let (colors, neighbours) = (area_colors(), neighbours());
        assert!(neighbours.iter().all(|n| !n.is_empty()));
        for (i, near) in neighbours.iter().enumerate() {
            assert!(near.iter().all(|&n| colors[n] != colors[i]), "{i}");
        }
    }

    #[test]
    fn a_name_breaks_evenly_and_never_after_its_prefix() {
        let wrap = |name| wrap(name, |s| s.chars().count() as f32);
        assert_eq!(wrap("ж.к. Изток"), None);
        assert_eq!(wrap("ж.к. Гео Милев"), Some(vec!["ж.к. Гео", "Милев"]));
        assert_eq!(wrap("ж.к. Люлин 4"), None);
        assert_eq!((bare("ж.к. Изток"), bare("Център")), ("Изток", "Център"));
    }

    #[test]
    fn labels_show_every_condition_and_never_overlap() {
        let map = AreaMap::new();
        for count in [3, LINE_VALUES + 2] {
            check_labels(&map, count);
        }
    }

    /// Every third area closed by `count` conditions, at zooms 10 to 19.
    fn check_labels(map: &AreaMap, count: usize) {
        let goals = (1..=count as u64).map(|i| 5 * i);
        let list: Vec<Condition> = goals.map(Condition::GoalsCompleted).collect();
        let conditions: Conditions = AREAS
            .iter()
            .step_by(3)
            .map(|area| (area.key.clone(), list.clone()))
            .collect();
        for zoom in (0..=36).map(|step| 10.0 + step as f64 * 0.25) {
            let scale = osm_walker::TILE_SIZE * 2f64.powf(zoom);
            let labels = place(&map.shapes, &conditions, 0, scale, &fake_measure);
            let boxes: Vec<Rect> = labels
                .iter()
                .map(|label| {
                    let at = [label.at.0 - AREAS[0].min.0, label.at.1 - AREAS[0].min.1];
                    let [x, y] = at.map(|v| (v * scale) as f32);
                    let size = label.block.size;
                    Rect::new(x - size.x / 2.0, y - size.y / 2.0, size.x, size.y)
                })
                .collect();
            for (i, a) in boxes.iter().enumerate() {
                assert!(boxes[i + 1..].iter().all(|b| !a.overlaps(b)), "z{zoom}");
            }
            for label in labels.iter().filter(|label| label.closed) {
                let rows = label.block.lines.iter();
                let rows = rows
                    .filter(|(line, _)| matches!(line, Line::Row(..)))
                    .count();
                assert!(rows == 0 || rows == count, "z{zoom}");
                let values: Vec<&str> = label
                    .block
                    .lines
                    .iter()
                    .filter_map(|(line, _)| match line {
                        Line::Values(values, _) => Some(values.split(" · ")),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                if values.is_empty() {
                    continue;
                }
                let all: Vec<String> = list.iter().map(|c| c.value()).collect();
                assert_eq!(values, all, "z{zoom}");
                if count > LINE_VALUES {
                    // Never over a neighbour.
                    let half = label.block.size.as_dvec2() / 2.0 / scale;
                    let (x, y) = label.at;
                    let min = (x - half.x, y - half.y);
                    let max = (x + half.x, y + half.y);
                    let area = AREAS.iter().find(|a| a.contains(label.at)).unwrap();
                    let mut lines = area.rings().flat_map(|ring| ring.windows(2));
                    assert!(!lines.any(|w| crosses(w[0], w[1], min, max)), "z{zoom}");
                }
            }
            if zoom == 19.0 {
                assert_eq!(labels.len(), AREAS.len());
            }
        }
    }
}
