//! The areas on the map: a colour per area, dark with a padlock where conditions keep it
//! closed at the start, its name with every condition and its price as large as fits inside it, and
//! the card at the mouse. The editor and the game's debug window (Areas page) show it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use macroquad::prelude::*;
use osm_walker::View;
use osm_walker::areas::{self, AREAS, Outline, Ring};
use osm_walker::conditions::{AreaProperties, Properties};
use osm_walker::style::{self, hex, rgba};

use crate::label_draw::{LabelFont, Weight};
use crate::pixel;
use crate::shop_card;
use crate::ui::{self, Icon, Measure};

/// The form of one or more areas as one, in world fractions.
pub(crate) struct Geometry {
    outline: Outline,
    /// Points inside it with their distance to its edge: the one furthest from the edge first,
    /// then the nearest to that one.
    spots: Vec<((f64, f64), f64)>,
}

/// A top area ready to draw: with the areas merged into it, it is one shape.
struct Shape {
    /// `AREAS` indices: the top area itself, then its children.
    members: Vec<usize>,
    /// The name shown.
    name: String,
    /// `name` without "ж.к." and the like, unless another area on the map would then share it.
    short: String,
    color: u32,
    geometry: Rc<Geometry>,
}

impl Shape {
    /// Index into `AREAS`.
    fn top(&self) -> usize {
        self.members[0]
    }
}

/// How much of what opens the area a label shows.
#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Name,
    /// A padlock and the values.
    Values,
    /// A heading and all rows.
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
    /// What `shapes` was made for.
    properties: AreaProperties,
    /// One for each top area, in the order of `AREAS`.
    shapes: Vec<Shape>,
    /// The labels and the zoom and goals they were placed for.
    labels: Option<(f64, u64, Vec<Label>)>,
    /// For each of `AREAS`, on its own: what no edit changes.
    singles: Vec<Rc<Geometry>>,
    triangles: Vec<Vec<[(f64, f64); 3]>>,
    colors: Vec<u32>,
    neighbours: Vec<HashSet<usize>>,
    selected: Marked,
    hovered: Marked,
}

/// The outline of some areas as one, kept until other areas are marked.
#[derive(Default)]
struct Marked {
    /// Indices into `AREAS`, every member of a merged area too.
    members: Vec<usize>,
    outline: Option<Outline>,
}

impl Marked {
    /// The outline and the members it goes around.
    fn outline(&mut self, areas: &[usize], properties: &AreaProperties) -> (&Outline, &[usize]) {
        let members: Vec<usize> = areas.iter().flat_map(|&a| properties.members(a)).collect();
        if self.members != members {
            *self = Marked {
                members,
                outline: None,
            };
        }
        let members = &self.members;
        let outline = self.outline.get_or_insert_with(|| areas::outline(members));
        (outline, members)
    }
}

/// How many areas a new player finds closed; merged ones count as one.
#[cfg(debug_assertions)]
pub fn closed_count(properties: &AreaProperties) -> usize {
    let mut tops = properties.tops();
    tops.retain(|&top| properties.is_closed(top, 0));
    tops.len()
}

impl AreaMap {
    pub fn new(properties: &AreaProperties) -> Self {
        let neighbours = neighbours();
        let mut map = AreaMap {
            properties: AreaProperties::default(),
            shapes: Vec::new(),
            labels: None,
            singles: (0..AREAS.len())
                .map(|area| Rc::new(geometry(&[area])))
                .collect(),
            triangles: AREAS.iter().map(areas::triangles).collect(),
            colors: area_colors(&neighbours),
            neighbours,
            selected: Marked::default(),
            hovered: Marked::default(),
        };
        map.set(properties);
        map
    }

    /// Takes edited properties; call it every frame before drawing. Only a new merged area gets a
    /// new geometry: conditions and names change none.
    pub fn update(&mut self, properties: &AreaProperties) {
        if self.properties != *properties {
            self.set(properties);
        }
    }

    fn set(&mut self, properties: &AreaProperties) {
        let old = std::mem::take(&mut self.shapes);
        let mut merged: HashMap<Vec<usize>, Rc<Geometry>> = old
            .into_iter()
            .map(|shape| (shape.members, shape.geometry))
            .collect();
        let colors = shown_colors(&self.colors, &self.neighbours, properties);
        let tops = properties.tops();
        let mut names: HashMap<&str, usize> = HashMap::new();
        for &top in &tops {
            *names.entry(bare(properties.name(top))).or_default() += 1;
        }
        let shape = |&top: &usize| {
            let members = properties.members(top);
            let name = properties.name(top);
            let short = Some(bare(name)).filter(|short| names[short] == 1);
            let geometry = match members[..] {
                [single] => self.singles[single].clone(),
                _ => merged
                    .remove(&members)
                    .unwrap_or_else(|| Rc::new(geometry(&members))),
            };
            Shape {
                members,
                name: name.to_string(),
                short: short.unwrap_or(name).to_string(),
                color: colors[top],
                geometry,
            }
        };
        self.shapes = tops.iter().map(shape).collect();
        self.labels = None;
        self.properties = properties.clone();
    }

    /// Under the routes: the colours and the borders.
    pub fn draw_fills(&self, goals: u64, view: &View, screen: (f64, f64)) {
        let window = Rect::new(0.0, 0.0, screen.0 as f32, screen.1 as f32);
        let seen: Vec<&Shape> = self
            .shapes
            .iter()
            .filter(|shape| bounds(&shape.geometry.outline, view, screen).overlaps(&window))
            .collect();
        for shape in &seen {
            if self.properties.is_closed(shape.top(), goals) {
                self.fill(shape, view, screen, rgba(shape.color, 0.5));
                self.fill(shape, view, screen, rgba(style::TEXT, 0.35));
            } else {
                self.fill(shape, view, screen, rgba(shape.color, 0.3));
            }
        }
        for shape in &seen {
            for ring in &shape.geometry.outline.rings {
                for w in pixels(ring, view, screen).windows(2) {
                    let color = rgba(style::TEXT_MUTED, 0.8);
                    draw_line(w[0].x, w[0].y, w[1].x, w[1].y, 1.5, color);
                }
            }
        }
    }

    /// One outline around all of `areas`: top areas, or a child on its own.
    pub fn draw_hovered(&mut self, areas: &[usize], view: &View, screen: (f64, f64)) {
        if !areas.is_empty() {
            let (outline, _) = self.hovered.outline(areas, &self.properties);
            mark(outline, view, screen, HOVERED);
        }
    }

    /// One fill and one outline for all of `areas`, which are top areas.
    pub fn draw_selected(&mut self, areas: &[usize], view: &View, screen: (f64, f64)) {
        if !areas.is_empty() {
            let (outline, members) = self.selected.outline(areas, &self.properties);
            let color = rgba(style::ACCENT, 0.18);
            fill(&self.triangles, members, view, screen, color);
            mark(outline, view, screen, SELECTED);
        }
    }

    /// The selection box, and an outline around each of `areas`, those it takes.
    pub fn draw_box(&self, r: Rect, areas: &[usize], view: &View, screen: (f64, f64)) {
        let boxed = self.shapes.iter().filter(|s| areas.contains(&s.top()));
        for shape in boxed {
            mark(&shape.geometry.outline, view, screen, HOVERED);
        }
        let r = pixel::round_rect(r);
        draw_rectangle(r.x, r.y, r.w, r.h, rgba(style::ACCENT, 0.18));
        // Lines of this width around the edge, which macroquad draws inside the rect.
        for (width, rgb) in [(3.0, style::SURFACE), (1.0, style::ACCENT)] {
            let r = ui::inset(r, (1.0 - width) / 2.0);
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0 * width, hex(rgb));
        }
    }

    fn fill(&self, shape: &Shape, view: &View, screen: (f64, f64), color: Color) {
        fill(&self.triangles, &shape.members, view, screen, color);
    }

    /// Places the labels again when the zoom, the goals or the properties changed: panning never
    /// moves them.
    pub fn draw_labels(&mut self, goals: u64, view: &View, screen: (f64, f64), font: &LabelFont) {
        let stale = |(zoom, at, _): &(f64, u64, _)| *zoom != view.zoom || *at != goals;
        if self.labels.as_ref().is_none_or(stale) {
            let labels = place(
                &self.shapes,
                &self.properties,
                goals,
                view.world_pixels(),
                &font.measurer(),
            );
            self.labels = Some((view.zoom, goals, labels));
        }
        let (_, _, labels) = self.labels.as_ref().expect("set above");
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

pub const HALO: [Vec2; 8] = [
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

/// `name` without the kind of area before it; a name that is only that stays.
pub(crate) fn bare(name: &str) -> &str {
    let rest = PREFIXES.iter().find_map(|prefix| name.strip_prefix(prefix));
    rest.map(str::trim_start)
        .filter(|rest| !rest.is_empty())
        .unwrap_or(name)
}

/// `name` on two lines of the most even width; None when a line would be only a prefix or under
/// three characters.
pub(crate) fn wrap(name: &str, width: impl Fn(&str) -> f32) -> Option<Vec<&str>> {
    let widest = |lines: &Vec<&str>| lines.iter().map(|s| width(s)).fold(0.0, f32::max);
    name.match_indices(' ')
        .map(|(i, _)| vec![&name[..i], &name[i + 1..]])
        .filter(|lines| !PREFIXES.contains(&lines[0]) && lines[1].chars().count() > 2)
        .min_by(|a, b| widest(a).total_cmp(&widest(b)))
}

/// What opens an area, as a name and a value for each: its conditions, then its price.
type Row = (&'static str, String);

fn rows(properties: &Properties) -> Vec<Row> {
    let conditions = properties.conditions.iter();
    let mut rows: Vec<Row> = conditions.map(|c| (c.name(), c.value())).collect();
    if properties.price > 0 {
        rows.push(("Unlock price", shop_card::price(properties.price)));
    }
    rows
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

fn block(names: &[&str], size: u16, list: &[Row], detail: Detail, measure: Measure) -> Block {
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
        let values: Vec<&str> = list.iter().map(|(_, value)| value.as_str()).collect();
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
            .map(|(name, _)| measure(name, ui::BODY, Weight::Regular));
        let values = &mut list
            .iter()
            .map(|(_, value)| measure(value, ui::BODY, Weight::SemiBold));
        let w = widest(names) + ROW_GAP + widest(values);
        for (name, value) in list {
            push(Line::Row(name, value.clone()), w, 18.0);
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
/// Off-screen areas count too, so the labels depend only on the zoom and the properties.
fn place(
    shapes: &[Shape],
    properties: &AreaProperties,
    goals: u64,
    scale: f64,
    measure: Measure,
) -> Vec<Label> {
    let mut order: Vec<(&Shape, Vec<Row>, bool)> = shapes
        .iter()
        .map(|shape| {
            let list = rows(properties.get(shape.top()));
            (shape, list, properties.is_closed(shape.top(), goals))
        })
        .collect();
    let size = |shape: &Shape| size((shape.geometry.outline.min, shape.geometry.outline.max));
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
    for &(shape, ref list, closed) in &order {
        let found = blocks(shape, list, closed, measure)
            .into_iter()
            .find_map(|block| {
                let at = fit(&shape.geometry, block.size + 6.0, scale)?;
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
        let Outline { min, max, .. } = shape.geometry.outline;
        let (w, h) = (
            ((max.0 - min.0) * scale) as f32,
            ((max.1 - min.1) * scale) as f32,
        );
        let Some(&(middle, _)) = shape.geometry.spots.first().filter(|_| w.min(h) >= 9.0) else {
            continue;
        };
        let (wider, higher) = if closed { (1.7, 1.5) } else { (1.15, 1.1) };
        let details: &[Detail] = match (closed, list.len() > LINE_VALUES) {
            (true, false) => &[Detail::Values, Detail::Lock],
            // Lines of values would cover the neighbours.
            (true, true) => &[Detail::Lock],
            (false, _) => &[Detail::Name],
        };
        let names = names(&shape.short, ui::CAPTION, measure);
        let named = details
            .iter()
            .flat_map(|&detail| names.iter().map(move |names| (names, detail)))
            .map(|(names, detail)| block(names, ui::CAPTION, list, detail, measure))
            .filter(|b| b.size.x <= w * wider && b.size.y <= h * higher)
            .find_map(|block| {
                let mut spots = shape.geometry.spots.iter().map(|&(at, _)| at);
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
            let at = fit(&shape.geometry, block.size, scale)?;
            free(&taken, at, block.size, 2.0, LOCK_GAP).then_some((at, block))
        };
        let lock = || {
            let size = vec2(10.0, 13.0);
            let lines = vec![(Line::Lock, size)];
            let deepest = shape.geometry.spots.first()?.1;
            let inside = deepest.min(size.x as f64 / 2.0 / scale);
            let mut spots = shape.geometry.spots.iter().filter(|spot| spot.1 >= inside);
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
fn blocks(shape: &Shape, list: &[Row], closed: bool, measure: Measure) -> Vec<Block> {
    let (full, short) = (shape.name.as_str(), shape.short.as_str());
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
pub(crate) fn fit(geometry: &Geometry, size: Vec2, scale: f64) -> Option<(f64, f64)> {
    let Geometry { outline, spots } = geometry;
    let half = (size.x as f64 / 2.0 / scale, size.y as f64 / 2.0 / scale);
    if 2.0 * half.0 > outline.max.0 - outline.min.0 || 2.0 * half.1 > outline.max.1 - outline.min.1
    {
        return None;
    }
    spots
        .iter()
        .filter(|(_, to_edge)| *to_edge >= half.0.min(half.1))
        .map(|&(at, _)| at)
        .find(|&(x, y)| {
            let (min, max) = ((x - half.0, y - half.1), (x + half.0, y + half.1));
            // The middle is inside, so with no border in the box all of it is.
            !outline.lines().any(|w| crosses(w[0], w[1], min, max))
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

/// The card at the mouse: the area's name, what its goals pay when that is not the usual, and what
/// opens it, as much as fits in half the height of `screen`, inside `screen` and off `avoid`.
/// `area` is the `AREAS` index of a top area.
pub fn draw_card(
    area: usize,
    properties: &AreaProperties,
    mouse: Vec2,
    screen: Vec2,
    avoid: Rect,
    font: &LabelFont,
) {
    let name = properties.name(area);
    let list = rows(properties.get(area));
    let multiplier = properties.get(area).multiplier;
    let pays = (multiplier != 1.0).then(|| format!("Goals pay ×{multiplier}"));
    let below = if pays.is_some() { 20.0 } else { 0.0 };
    let max = ((screen.y / 2.0 - 68.0 - below) / 20.0) as usize;
    let max = max.max(1);
    let shown = if list.len() > max {
        max - 1
    } else {
        list.len()
    };
    let mut rows: Vec<(String, String)> = list[..shown]
        .iter()
        .map(|(name, value)| (name.to_string(), value.clone()))
        .collect();
    if shown < list.len() {
        rows.push((format!("and {} more", list.len() - shown), String::new()));
    }
    let mut w = font.measure(name, ui::BODY, Weight::SemiBold);
    let mut h = 2.0 * ui::PAD + 20.0 + below;
    if let Some(pays) = &pays {
        w = w.max(font.measure(pays, ui::BODY, Weight::SemiBold));
    }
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
    if let Some(pays) = &pays {
        let look = ui::strong(style::ACCENT_STRONG);
        ui::text(font, pays, left, y + 42.0, look);
    }
    let y = y + below;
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

/// Fills `areas` with the triangles of all of `AREAS`.
fn fill(
    triangles: &[Vec<[(f64, f64); 3]>],
    areas: &[usize],
    view: &View,
    screen: (f64, f64),
    color: Color,
) {
    for t in areas.iter().flat_map(|&i| &triangles[i]) {
        let [a, b, c] = t.map(|p| view.pixel(p, screen));
        draw_triangle(a, b, c, color);
    }
}

/// The strokes of an outline, the lower one first.
const HOVERED: [(f32, u32); 2] = [(4.0, style::SURFACE), (2.0, style::ACCENT)];
const SELECTED: [(f32, u32); 2] = [(6.0, style::SURFACE), (3.0, style::ACCENT)];

fn mark(outline: &Outline, view: &View, screen: (f64, f64), strokes: [(f32, u32); 2]) {
    for (width, rgb) in strokes {
        for ring in &outline.rings {
            for w in pixels(ring, view, screen).windows(2) {
                draw_line(w[0].x, w[0].y, w[1].x, w[1].y, width, hex(rgb));
                draw_circle(w[0].x, w[0].y, width / 2.0, hex(rgb));
            }
        }
    }
}

/// The form of `areas` (indices into `AREAS`) as one.
pub(crate) fn geometry(areas: &[usize]) -> Geometry {
    let outline = areas::outline(areas);
    let mut boxes = vec![(outline.min, outline.max)];
    if areas.len() > 1 {
        // Parts far from each other may slip through the grid over all of them.
        let sizes = areas.iter().map(|&i| (AREAS[i].min, AREAS[i].max));
        boxes.extend(sizes.max_by(|a, b| size(*a).total_cmp(&size(*b))));
    }
    let spots = spots(&outline, &boxes);
    Geometry { outline, spots }
}

/// Corners of a box, north-west and south-east, in world fractions.
type Bounds = ((f64, f64), (f64, f64));

fn size((min, max): Bounds) -> f64 {
    (max.0 - min.0) * (max.1 - min.1)
}

/// The points of a grid over each of `boxes` that are inside `outline`, as `Geometry::spots` wants
/// them.
fn spots(outline: &Outline, boxes: &[Bounds]) -> Vec<((f64, f64), f64)> {
    const STEPS: usize = 14;
    let share = |i: usize| (i as f64 + 0.5) / STEPS as f64;
    let to_edge = |p: (f64, f64)| {
        let nearest = outline
            .lines()
            .map(|w| {
                let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
                let along = (p.0 - w[0].0) * dx + (p.1 - w[0].1) * dy;
                let t = (along / (dx * dx + dy * dy).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
                let (x, y) = (w[0].0 + t * dx - p.0, w[0].1 + t * dy - p.1);
                x * x + y * y
            })
            .fold(f64::MAX, f64::min);
        nearest.sqrt()
    };
    let mut spots: Vec<((f64, f64), f64)> = boxes
        .iter()
        .flat_map(|&(min, max)| {
            (0..STEPS * STEPS).map(move |i| {
                let (x, y) = (share(i % STEPS), share(i / STEPS));
                (min.0 + (max.0 - min.0) * x, min.1 + (max.1 - min.1) * y)
            })
        })
        .filter(|&p| outline.contains(p))
        .map(|p| (p, to_edge(p)))
        .collect();
    let deepest = spots.iter().max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some(&((x, y), _)) = deepest {
        let from = |p: (f64, f64)| (p.0 - x).hypot(p.1 - y);
        spots.sort_by(|a, b| from(a.0).total_cmp(&from(b.0)));
    }
    spots
}

/// The outline's box on screen.
fn bounds(outline: &Outline, view: &View, screen: (f64, f64)) -> Rect {
    let min = view.pixel(outline.min, screen);
    let size = view.pixel(outline.max, screen) - min;
    Rect::new(min.x, min.y, size.x, size.y)
}

/// `ring` in pixels, without points closer than a pixel to the last one.
pub fn pixels(ring: &Ring, view: &View, screen: (f64, f64)) -> Vec<Vec2> {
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

/// A colour for each of `AREAS` on the map with these merges; only the top areas' count. Each has
/// its own of `base`, but a merged one takes one that no neighbour has, or the fewest when they
/// have them all.
fn shown_colors(
    base: &[u32],
    neighbours: &[HashSet<usize>],
    properties: &AreaProperties,
) -> Vec<u32> {
    let mut colors = base.to_vec();
    for top in properties.tops() {
        let members = properties.members(top);
        if members.len() == 1 {
            continue;
        }
        let near = members.iter().flat_map(|&i| &neighbours[i]);
        let mut near: HashSet<usize> = near.map(|&i| properties.top(i)).collect();
        near.remove(&top);
        let same = |color: &u32| near.iter().filter(|&&i| colors[i] == *color).count();
        // The first of the best, so its own when it can.
        let own_first = std::iter::once(base[top]).chain(style::AREA_COLORS);
        colors[top] = own_first.min_by_key(same).expect("its own at least");
    }
    colors
}

/// For each of `AREAS`, the areas it shares a border line with.
fn neighbours() -> Vec<HashSet<usize>> {
    let mut lines: HashMap<_, usize> = HashMap::new();
    let mut neighbours = vec![HashSet::new(); AREAS.len()];
    for (i, area) in AREAS.iter().enumerate() {
        for w in area.rings().flat_map(|ring| ring.windows(2)) {
            let line = areas::line(w[0], w[1]);
            if let Some(&other) = lines.get(&line) {
                if other != i {
                    neighbours[i].insert(other);
                    neighbours[other].insert(i);
                }
            } else {
                lines.insert(line, i);
            }
        }
    }
    neighbours
}

/// A colour for each of `AREAS`, never the same as a neighbour's: the areas with the fewest
/// neighbours go last, each to the least used colour still free there.
fn area_colors(neighbours: &[HashSet<usize>]) -> Vec<u32> {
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
    use osm_walker::conditions::Condition;

    #[test]
    fn neighbours_never_share_a_colour() {
        let neighbours = neighbours();
        let colors = area_colors(&neighbours);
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
        // A new name may be anything.
        assert_eq!((bare("кв. "), bare("м. Σ🖐")), ("кв. ", "Σ🖐"));
        assert_eq!(wrap("Σίγμα 🖐🖐🖐"), Some(vec!["Σίγμα", "🖐🖐🖐"]));
    }

    #[test]
    fn labels_show_every_condition_and_the_price_and_never_overlap() {
        let closed = |count: usize| {
            let goals = (1..=count as u64).map(|i| 5 * i);
            let list: Vec<Condition> = goals.map(Condition::GoalsCompleted).collect();
            let mut properties = AreaProperties::default();
            for area in (0..AREAS.len()).step_by(3) {
                properties.set_conditions(area, list.clone());
                properties.set_price(area, 300);
            }
            let rows = rows(properties.get(0));
            assert_eq!(rows.last(), Some(&("Unlock price", "300 €".to_string())));
            (properties, rows)
        };
        for count in [3, LINE_VALUES + 2] {
            let (properties, list) = closed(count);
            check_labels(&properties, &list);
        }
        // One closed and one open merged area, far apart parts in each.
        let (mut properties, list) = closed(3);
        let others = |from: usize| -> Vec<usize> { (from + 6..200).step_by(6).collect() };
        properties.merge(0, &others(0));
        properties.merge(1, &others(1));
        check_labels(&properties, &list);
    }

    /// At zooms 10 to 19; every closed area has the rows `list`.
    fn check_labels(properties: &AreaProperties, list: &[Row]) {
        let (map, count) = (AreaMap::new(properties), list.len());
        for zoom in (0..=36).map(|step| 10.0 + step as f64 * 0.25) {
            let scale = osm_walker::TILE_SIZE * 2f64.powf(zoom);
            let labels = place(&map.shapes, properties, 0, scale, &fake_measure);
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
                let all: Vec<&str> = list.iter().map(|(_, value)| value.as_str()).collect();
                assert_eq!(values, all, "z{zoom}");
                if count > LINE_VALUES {
                    // Never over a neighbour.
                    let half = label.block.size.as_dvec2() / 2.0 / scale;
                    let (x, y) = label.at;
                    let min = (x - half.x, y - half.y);
                    let max = (x + half.x, y + half.y);
                    let mut shapes = map.shapes.iter().map(|shape| &shape.geometry.outline);
                    let outline = shapes.find(|outline| outline.contains(label.at)).unwrap();
                    let crossed = outline.lines().any(|w| crosses(w[0], w[1], min, max));
                    assert!(!crossed, "z{zoom}");
                }
            }
            if zoom == 19.0 {
                assert_eq!(labels.len(), map.shapes.len());
            }
        }
    }

    /// The indices of areas by key.
    fn of<const N: usize>(keys: [&str; N]) -> [usize; N] {
        keys.map(|key| areas::index_of(key).unwrap())
    }

    fn shape(map: &AreaMap, top: usize) -> &Shape {
        map.shapes.iter().find(|shape| shape.top() == top).unwrap()
    }

    #[test]
    fn merged_areas_are_one_shape_and_edits_rebuild_only_what_changed() {
        let [a, b, c] = of(["Център", "кв. Бояна", "ж.к. Изток"]);
        let mut properties = AreaProperties::default();
        let mut map = AreaMap::new(&properties);
        assert_eq!(map.shapes.len(), AREAS.len());
        let before: Vec<Rc<Geometry>> = map.shapes.iter().map(|s| s.geometry.clone()).collect();

        properties.merge(a, &[b, c]);
        map.update(&properties);
        assert_eq!(map.shapes.len(), AREAS.len() - 2);
        assert_eq!(shape(&map, a).members, [a, b, c]);
        let merged = shape(&map, a).geometry.clone();
        assert_eq!(merged.outline, areas::outline(&[a, b, c]));
        for shape in map.shapes.iter().filter(|shape| shape.top() != a) {
            assert!(Rc::ptr_eq(&shape.geometry, &before[shape.top()]));
        }

        // A condition or a name makes new labels, not new shapes.
        map.labels = Some((12.0, 0, Vec::new()));
        properties.set_conditions(a, vec![Condition::GoalsCompleted(4)]);
        properties.set_name(a, "ж.к. Σ нов");
        map.update(&properties);
        assert!(map.labels.is_none());
        let renamed = shape(&map, a);
        assert!(Rc::ptr_eq(&renamed.geometry, &merged));
        assert_eq!((&*renamed.name, &*renamed.short), ("ж.к. Σ нов", "Σ нов"));
        // Nothing changed: the labels stay.
        map.labels = Some((12.0, 0, Vec::new()));
        map.update(&properties);
        assert!(map.labels.is_some());

        properties.split(b);
        properties.split(c);
        map.update(&properties);
        for (shape, before) in map.shapes.iter().zip(&before) {
            assert!(Rc::ptr_eq(&shape.geometry, before));
        }
    }

    #[test]
    fn short_names_follow_the_names_on_the_map() {
        let [a, b, c] = of(["ж.к. Изток", "кв. Бояна", "Център"]);
        let mut properties = AreaProperties::default();
        let mut map = AreaMap::new(&properties);
        assert_eq!(shape(&map, a).short, "Изток");
        // Two areas would be "Изток".
        properties.set_name(b, "кв. Изток");
        map.update(&properties);
        assert_eq!(shape(&map, a).short, "ж.к. Изток");
        assert_eq!(shape(&map, b).short, "кв. Изток");
        // Merged away, one of them is not on the map.
        properties.merge(c, &[b]);
        map.update(&properties);
        assert_eq!(shape(&map, a).short, "Изток");
        assert_eq!(shape(&map, c).name, "Център");
    }

    #[test]
    fn a_merge_changes_no_other_colour_and_avoids_its_neighbours() {
        let neighbours = neighbours();
        let base = area_colors(&neighbours);
        let mut changed = 0;
        for a in 0..AREAS.len() {
            for &b in &neighbours[a] {
                let mut properties = AreaProperties::default();
                properties.merge(a, &[b]);
                let colors = shown_colors(&base, &neighbours, &properties);
                let mut near = &neighbours[a] | &neighbours[b];
                near.retain(|&i| i != a && i != b);
                for i in (0..AREAS.len()).filter(|&i| i != a) {
                    assert_eq!(colors[i], base[i]);
                }
                let taken = |color: u32| near.iter().any(|&i| base[i] == color);
                if !taken(base[a]) {
                    assert_eq!(colors[a], base[a]);
                } else if !style::AREA_COLORS.iter().all(|&color| taken(color)) {
                    assert!(!taken(colors[a]));
                    changed += 1;
                }
            }
        }
        assert!(changed > 0);
    }
}
