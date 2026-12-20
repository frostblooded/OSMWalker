//! Places, street, water/park and POI label candidates, and which of them fit without overlapping at one zoom.
//!
//! Pure CPU work: text widths come from the caller, drawing is left to the app.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::ops::Range;

use macroquad::prelude::*;

use crate::mesh::layer;
use crate::style::{self, hex};
use crate::{DecodedTile, Feature, Shape, TileId};

pub const ICON_SIZE: f32 = 14.0;
pub const DOT_SIZE: f32 = 3.0;
/// The most a line may bend at one vertex and still carry a straight label.
const MAX_TURN: f32 = 20.0 * PI / 180.0;
const SAME_NAME_DISTANCE: f32 = 250.0;

pub enum Anchor {
    Point {
        /// Pixels from the tile corner.
        at: Vec2,
        icon: Option<&'static str>,
        dot: bool,
        text: bool,
    },
    Line {
        /// Text centre in pixels from the tile corner.
        centre: Vec2,
        angle: f32,
        /// Squares along the label, in pixels from the tile corner.
        boxes: Vec<Rect>,
    },
}

/// A label one tile offers at one zoom; `Placement` decides whether it shows.
pub struct LabelCandidate {
    /// Sort order: group, priority inside the group, then `text` so equal labels keep their order.
    key: (u8, i64),
    pub text: String,
    pub size: u16,
    pub color: Color,
    /// Measured text width in pixels; 0 when the text is not shown.
    pub width: f32,
    pub anchor: Anchor,
}

/// A label that fits, in drawing order. `tile` and `index` name its candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placed {
    Point {
        tile: TileId,
        index: usize,
        at: Vec2,
        icon: Option<&'static str>,
        dot: bool,
        marker_box: Rect,
        /// Where the text is centred, `None` when only the marker fits.
        text_centre: Option<Vec2>,
    },
    Line {
        tile: TileId,
        index: usize,
        centre: Vec2,
        angle: f32,
    },
}

impl Placed {
    /// The tile and candidate index this label came from.
    pub fn source(&self) -> (TileId, usize) {
        match *self {
            Placed::Point { tile, index, .. } | Placed::Line { tile, index, .. } => (tile, index),
        }
    }

    fn moved(self, by: Vec2) -> Placed {
        match self {
            Placed::Point {
                tile,
                index,
                at,
                icon,
                dot,
                marker_box,
                text_centre,
            } => Placed::Point {
                tile,
                index,
                at: at + by,
                icon,
                dot,
                marker_box: marker_box.offset(by),
                text_centre: text_centre.map(|centre| centre + by),
            },
            Placed::Line {
                tile,
                index,
                centre,
                angle,
            } => Placed::Line {
                tile,
                index,
                centre: centre + by,
                angle,
            },
        }
    }
}

/// Which labels fit without overlapping, for one zoom. Positions are pixels from the
/// `reference` tile's corner, so panning never changes them; tiles are added as they load
/// and only ever add labels in free space.
pub struct Placement {
    reference: TileId,
    /// Pixels per tile.
    scale: f32,
    added: HashSet<TileId>,
    boxes: Vec<Rect>,
    /// `boxes` by the `GRID_CELL` squares they touch, so a new label checks only its neighbours.
    grid: HashMap<(i32, i32), Vec<Rect>>,
    /// Accepted line labels, to drop repeats of the same street nearby.
    lines: Vec<(String, Vec2)>,
    /// Each label with the range of `boxes` it covers.
    placed: Vec<(Placed, Range<usize>)>,
}

impl Placement {
    pub fn new(reference: TileId, scale: f32) -> Self {
        Placement {
            reference,
            scale,
            added: HashSet::new(),
            boxes: Vec::new(),
            grid: HashMap::new(),
            lines: Vec::new(),
            placed: Vec::new(),
        }
    }

    /// The tile whose corner positions are measured from.
    pub fn reference(&self) -> TileId {
        self.reference
    }

    pub fn contains(&self, tile: TileId) -> bool {
        self.added.contains(&tile)
    }

    /// Places the candidates of tiles not added yet. Candidates go in key then text order and
    /// tiles in (y, x) order, so a batch gives the same result in any order. Never moves or
    /// removes earlier labels.
    pub fn add<'a>(&mut self, tiles: impl IntoIterator<Item = (TileId, &'a [LabelCandidate])>) {
        let mut tiles: Vec<(TileId, &[LabelCandidate])> = tiles
            .into_iter()
            .filter(|(tile, _)| !self.added.contains(tile))
            .collect();
        tiles.sort_by_key(|(tile, _)| (tile.y, tile.x));
        tiles.dedup_by_key(|(tile, _)| *tile);

        let mut candidates = Vec::new();

        for &(tile, labels) in &tiles {
            debug_assert_eq!(tile.z, self.reference.z);
            self.added.insert(tile);
            let origin = vec2(
                (tile.x as i64 - self.reference.x as i64) as f32,
                (tile.y as i64 - self.reference.y as i64) as f32,
            ) * self.scale;
            candidates.extend(
                labels
                    .iter()
                    .enumerate()
                    .map(|(index, candidate)| (tile, index, candidate, origin)),
            );
        }

        // Stable, so equal labels keep the (y, x) tile order.
        candidates.sort_by(|(_, _, a, _), (_, _, b, _)| {
            a.key.cmp(&b.key).then_with(|| a.text.cmp(&b.text))
        });
        let mut placer = Placer {
            placement: self,
            scratch: Vec::new(),
        };

        for (tile, index, candidate, origin) in candidates {
            placer.place(tile, index, candidate, origin);
        }
    }

    /// Labels with any box on `screen` and none on `blocked`, moved by `offset`: the screen
    /// position of the reference tile's corner.
    // shortcut: linear in the labels placed at this zoom; bucket them by tile if long sessions make it slow.
    pub fn visible(&self, offset: Vec2, screen: Rect, blocked: &[Rect]) -> Vec<Placed> {
        self.placed
            .iter()
            .filter(|(_, range)| {
                let boxes = || {
                    self.boxes[range.clone()]
                        .iter()
                        .map(|rect| rect.offset(offset))
                };
                boxes().any(|rect| rect.overlaps(&screen))
                    && !boxes().any(|rect| blocked.iter().any(|block| block.overlaps(&rect)))
            })
            .map(|(placed, _)| placed.moved(offset))
            .collect()
    }
}

/// Text widths by (text, font size), measured once: they do not change with the zoom.
#[derive(Default)]
pub struct WidthCache(RefCell<HashMap<(String, u16), f32>>);

impl WidthCache {
    /// The cached width of `text` at `size`, from `measure` the first time.
    pub fn width(&self, text: &str, size: u16, measure: impl Fn(&str, u16) -> f32) -> f32 {
        if let Some(&width) = self.0.borrow().get(&(text.to_string(), size)) {
            return width;
        }

        let width = measure(text, size);
        self.0.borrow_mut().insert((text.to_string(), size), width);
        width
    }
}

/// Every label a tile offers at `zoom`, with pixel positions for tile fractions times `scale`.
/// `text_width` measures text at a font size in pixels.
pub fn collect(
    data: &DecodedTile,
    scale: f32,
    zoom: f64,
    text_width: &dyn Fn(&str, u16) -> f32,
) -> Vec<LabelCandidate> {
    let mut out = Vec::new();
    let points = |feature: &Feature| -> Vec<Vec2> {
        match &feature.shape {
            // Tiles repeat points that sit in the buffer past their edges; label only their own.
            Shape::Points(points) => points
                .iter()
                .filter(|&&(x, y)| (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y))
                .map(|&(x, y)| vec2(x, y) * scale)
                .collect(),
            _ => Vec::new(),
        }
    };
    let push_points = |out: &mut Vec<LabelCandidate>,
                       feature: &Feature,
                       key: (u8, i64),
                       size: u16,
                       color: Color| {
        let width = text_width(&feature.name, size);

        for at in points(feature) {
            out.push(LabelCandidate {
                key,
                text: feature.name.clone(),
                size,
                color,
                width,
                anchor: Anchor::Point {
                    at,
                    icon: None,
                    dot: false,
                    text: true,
                },
            });
        }
    };

    for feature in layer(data, "place") {
        let (order, min_zoom, size, color) = match feature.class.as_str() {
            "city" => (0, 0.0, 18, BLACK),
            "town" => (1, 10.0, 15, BLACK),
            "suburb" => (2, 12.0, 13, BLACK),
            "village" => (3, 12.0, 12, BLACK),
            "quarter" => (4, 14.0, 12, BLACK),
            "neighbourhood" => (5, 15.0, 11, hex(0x555555)),
            "hamlet" => (5, 15.0, 11, BLACK),
            _ => continue,
        };

        if zoom < min_zoom || feature.name.is_empty() {
            continue;
        }

        push_points(
            &mut out,
            feature,
            (0, order * 1000 + feature.rank),
            size,
            color,
        );
    }

    let push_lines = |out: &mut Vec<LabelCandidate>,
                      feature: &Feature,
                      lines: &[Vec<(f32, f32)>],
                      key: (u8, i64),
                      color: Color| {
        let size = 11;
        let width = text_width(&feature.name, size);

        for line in lines {
            let points: Vec<Vec2> = line.iter().map(|&(x, y)| vec2(x, y) * scale).collect();

            if let Some(anchor) = line_anchor(&points, width, size as f32) {
                out.push(LabelCandidate {
                    key,
                    text: feature.name.clone(),
                    size,
                    color,
                    width,
                    anchor,
                });
            }
        }
    };

    for feature in layer(data, "transportation_name") {
        let (Some(class), Shape::Lines(lines)) = (style::road_class(feature), &feature.shape)
        else {
            continue;
        };

        let min_zoom = match class {
            5.. => 13.0,
            4 => 14.0,
            3 => 15.0,
            _ => 16.0,
        };

        if zoom < min_zoom || feature.name.is_empty() || class == style::RAIL {
            continue;
        }

        push_lines(
            &mut out,
            feature,
            lines,
            (1, -(class as i64)),
            hex(0x222222),
        );
    }

    let water = hex(0x4d80b3);
    let green = hex(0x297e29);

    for feature in layer(data, "water_name") {
        push_points(&mut out, feature, (2, feature.rank), 11, water);
    }

    if zoom >= 13.0 {
        for feature in layer(data, "waterway") {
            let Shape::Lines(lines) = &feature.shape else {
                continue;
            };

            if feature.name.is_empty() {
                continue;
            }

            push_lines(&mut out, feature, lines, (2, feature.rank), water);
        }
    }

    if zoom >= 15.0 {
        for feature in layer(data, "park") {
            push_points(&mut out, feature, (2, feature.rank), 11, green);
        }
    }

    for feature in layer(data, "poi") {
        if feature.class == "park" {
            if zoom >= 15.0 {
                push_points(&mut out, feature, (2, feature.rank), 11, green);
            }

            continue;
        }

        let important = matches!(
            feature.subclass.as_str(),
            "hospital" | "museum" | "place_of_worship" | "station"
        );
        let early = if important { 1.0 } else { 0.0 };
        let icon = style::poi_icon(feature);

        let (shape_zoom, text_zoom) = match icon {
            Some(_) => (16.0 - early, 17.0 - early),
            None => (17.0, 18.0),
        };

        if zoom < shape_zoom {
            continue;
        }

        let text = zoom >= text_zoom && !feature.name.is_empty();
        let size = 11;
        let width = if text {
            text_width(&feature.name, size)
        } else {
            0.0
        };

        for at in points(feature) {
            out.push(LabelCandidate {
                key: (3, feature.rank),
                text: feature.name.clone(),
                size,
                color: icon.map_or(hex(0x734a08), style::icon_tint),
                width,
                anchor: Anchor::Point {
                    at,
                    icon,
                    dot: icon.is_none(),
                    text,
                },
            });
        }
    }

    out
}

/// Where a line label goes: the middle of the line's longest straight enough stretch, if it is long enough.
fn line_anchor(points: &[Vec2], width: f32, size: f32) -> Option<Anchor> {
    let (start, end) = longest_run(points, width + 8.0)?;
    let run = &points[start..=end];
    let centre = point_at_half_length(run);
    let mut direction = (run[run.len() - 1] - run[0]).normalize_or_zero();

    if direction.x < 0.0 {
        direction = -direction;
    }

    // A chain of squares along the label approximates its rotated box.
    let steps = (width / size).ceil().max(1.0) as usize;
    let boxes = (0..=steps)
        .map(|step| {
            let along = -width / 2.0 + width * step as f32 / steps as f32;
            let at = centre + direction * along;
            Rect::new(at.x - size / 2.0, at.y - size / 2.0, size, size)
        })
        .collect();

    Some(Anchor::Line {
        centre,
        angle: direction.y.atan2(direction.x),
        boxes,
    })
}

struct Placer<'p> {
    placement: &'p mut Placement,
    /// Reused for the boxes of the label being placed.
    scratch: Vec<Rect>,
}

impl Placer<'_> {
    fn place(&mut self, tile: TileId, index: usize, candidate: &LabelCandidate, origin: Vec2) {
        let placed = match &candidate.anchor {
            Anchor::Point {
                at,
                icon,
                dot,
                text,
            } => self.place_point((tile, index), candidate, origin + *at, *icon, *dot, *text),
            Anchor::Line {
                centre,
                angle,
                boxes,
            } => self.place_line((tile, index), candidate, origin, *centre, *angle, boxes),
        };

        if let Some(placed) = placed {
            let boxes = &mut self.placement.boxes;
            let range = boxes.len()..boxes.len() + self.scratch.len();
            boxes.extend_from_slice(&self.scratch);

            for rect in &self.scratch {
                for cell in cells(rect) {
                    self.placement.grid.entry(cell).or_default().push(*rect);
                }
            }
            self.placement.placed.push((placed, range));
        }
    }

    /// A placed point label with its boxes left in `scratch`.
    fn place_point(
        &mut self,
        (tile, index): (TileId, usize),
        candidate: &LabelCandidate,
        at: Vec2,
        icon: Option<&'static str>,
        dot: bool,
        text: bool,
    ) -> Option<Placed> {
        let marker = if icon.is_some() {
            ICON_SIZE
        } else if dot {
            DOT_SIZE
        } else {
            0.0
        };
        let marker_box = Rect::new(at.x - marker / 2.0, at.y - marker / 2.0, marker, marker);
        let size = candidate.size as f32;
        let width = candidate.width;
        // Text under a marker, or centred on the point without one.
        let text_top = if marker > 0.0 {
            at.y + marker / 2.0 + 1.0
        } else {
            at.y - size / 2.0
        };
        let text_box = Rect::new(at.x - width / 2.0, text_top, width, size);

        let boxes = &mut self.scratch;
        boxes.clear();

        if marker > 0.0 {
            boxes.push(marker_box);
        }

        if text {
            boxes.push(text_box);
        }

        let show_text = if fits(boxes, &self.placement.grid) {
            text
        } else if text && marker > 0.0 && fits(&boxes[..1], &self.placement.grid) {
            boxes.truncate(1);
            false
        } else {
            return None;
        };

        if boxes.is_empty() {
            return None;
        }

        Some(Placed::Point {
            tile,
            index,
            at,
            icon,
            dot,
            marker_box,
            text_centre: show_text.then(|| vec2(at.x, text_top + size / 2.0)),
        })
    }

    /// A placed line label with its boxes left in `scratch`.
    fn place_line(
        &mut self,
        (tile, index): (TileId, usize),
        candidate: &LabelCandidate,
        origin: Vec2,
        centre: Vec2,
        angle: f32,
        boxes: &[Rect],
    ) -> Option<Placed> {
        let centre = origin + centre;
        let nearby =
            self.placement.lines.iter().any(|(name, at)| {
                at.distance(centre) < SAME_NAME_DISTANCE && *name == candidate.text
            });

        if nearby {
            return None;
        }

        self.scratch.clear();
        self.scratch
            .extend(boxes.iter().map(|rect| rect.offset(origin)));

        if !fits(&self.scratch, &self.placement.grid) {
            return None;
        }

        self.placement.lines.push((candidate.text.clone(), centre));

        Some(Placed::Line {
            tile,
            index,
            centre,
            angle,
        })
    }
}

/// Whether every box keeps clear of the boxes in `grid`.
fn fits(boxes: &[Rect], grid: &HashMap<(i32, i32), Vec<Rect>>) -> bool {
    boxes.iter().all(|candidate| {
        cells(candidate).all(|cell| {
            grid.get(&cell)
                .is_none_or(|placed| !placed.iter().any(|placed| placed.overlaps(candidate)))
        })
    })
}

const GRID_CELL: f32 = 64.0;

/// The grid cells `rect` touches, edges included, so touching boxes share a cell.
fn cells(rect: &Rect) -> impl Iterator<Item = (i32, i32)> {
    let cell = |at: f32| (at / GRID_CELL).floor() as i32;
    let (left, right) = (cell(rect.left()), cell(rect.right()));
    let (top, bottom) = (cell(rect.top()), cell(rect.bottom()));

    (top..=bottom).flat_map(move |y| (left..=right).map(move |x| (x, y)))
}

/// The longest stretch of `points` that bends little enough to carry straight text, if at least `min_length` long.
fn longest_run(points: &[Vec2], min_length: f32) -> Option<(usize, usize)> {
    let mut best = None;
    let mut best_length = min_length;
    let mut start = 0;
    let mut length = 0.0;

    for index in 1..points.len() {
        let segment = points[index] - points[index - 1];

        if index >= 2 {
            let previous = points[index - 1] - points[index - 2];

            if previous.angle_between(segment) > MAX_TURN {
                start = index - 1;
                length = 0.0;
            }
        }

        length += segment.length();

        if length >= best_length {
            best_length = length;
            best = Some((start, index));
        }
    }

    best
}

fn point_at_half_length(points: &[Vec2]) -> Vec2 {
    let total: f32 = points
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .sum();
    let mut left = total / 2.0;

    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);

        if left <= length {
            return pair[0].lerp(pair[1], left / length.max(f32::EPSILON));
        }

        left -= length;
    }

    points[points.len() - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
    const TILE: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };
    /// The fixture tile's corner when its middle is on the middle of an 800x600 window at z17.
    const CENTRED: Vec2 = vec2(-624.0, -724.0);

    #[test]
    fn width_cache_measures_each_text_and_size_once() {
        let cache = WidthCache::default();
        let calls = std::cell::Cell::new(0);
        let measure = |text: &str, size: u16| {
            calls.set(calls.get() + 1);
            text.len() as f32 * size as f32
        };

        assert_eq!(cache.width("ab", 10, measure), 20.0);
        assert_eq!(cache.width("ab", 10, measure), 20.0);
        assert_eq!(cache.width("ab", 11, measure), 22.0);
        assert_eq!(calls.get(), 2);
    }

    fn fixture() -> Vec<LabelCandidate> {
        let bytes = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
        let tile = crate::decode_tile(bytes).unwrap();
        let width = |text: &str, size: u16| text.chars().count() as f32 * size as f32 * 0.55;

        collect(&tile, 2048.0, 17.0, &width)
    }

    fn tile(dx: u32, dy: u32) -> TileId {
        TileId {
            x: TILE.x + dx,
            y: TILE.y + dy,
            ..TILE
        }
    }

    fn position(placed: &Placed) -> Vec2 {
        match placed {
            Placed::Point { at, .. } => *at,
            Placed::Line { centre, .. } => *centre,
        }
    }

    /// Labels whose every box is on `screen` at `offset`.
    fn fully_on_screen(placement: &Placement, offset: Vec2) -> Vec<(TileId, usize)> {
        placement
            .placed
            .iter()
            .filter(|(_, range)| {
                placement.boxes[range.clone()].iter().all(|rect| {
                    let rect = rect.offset(offset);
                    SCREEN.contains(rect.point()) && SCREEN.contains(rect.point() + rect.size())
                })
            })
            .map(|(placed, _)| placed.source())
            .collect()
    }

    fn line(text: &str, centre: Vec2) -> LabelCandidate {
        LabelCandidate {
            key: (1, -5),
            text: text.to_string(),
            size: 11,
            color: BLACK,
            width: 40.0,
            anchor: Anchor::Line {
                centre,
                angle: 0.0,
                boxes: vec![Rect::new(centre.x - 20.0, centre.y - 5.5, 40.0, 11.0)],
            },
        }
    }

    #[test]
    fn fits_keeps_clear_of_placed_boxes_across_grid_cells_but_not_screen_edges() {
        // Spans four cells; touching counts as overlapping.
        let placed = Rect::new(50.0, 50.0, 50.0, 20.0);
        let mut grid: HashMap<(i32, i32), Vec<Rect>> = HashMap::new();

        for cell in cells(&placed) {
            grid.entry(cell).or_default().push(placed);
        }

        assert_eq!(grid.len(), 4);
        let fits = |rect: Rect| fits(&[rect], &grid);

        assert!(fits(Rect::new(300.0, 300.0, 40.0, 12.0)));
        assert!(fits(Rect::new(-5.0, -300.0, 40.0, 12.0)));
        assert!(fits(Rect::new(101.0, 50.0, 40.0, 12.0)));
        assert!(!fits(Rect::new(100.0, 50.0, 40.0, 12.0)));
        assert!(!fits(Rect::new(10.0, 60.0, 45.0, 4.0)));
        assert!(!fits(Rect::new(-500.0, 69.0, 1000.0, 2.0)));
    }

    #[test]
    fn placement_is_independent_of_reference_and_pan() {
        let candidates = fixture();
        let mut here = Placement::new(TILE, 2048.0);
        let mut left = Placement::new(tile(1, 0), 2048.0);
        here.add([(TILE, candidates.as_slice())]);
        left.add([(TILE, candidates.as_slice())]);

        assert!(here.placed.len() > 100, "only {}", here.placed.len());
        assert_eq!(here.placed.len(), left.placed.len());

        for ((a, _), (b, _)) in here.placed.iter().zip(&left.placed) {
            assert_eq!(a.source(), b.source());
            assert!(position(a).distance(position(b) + vec2(2048.0, 0.0)) < 1e-3);
        }

        for d in [vec2(0.37, 0.0), vec2(1.0, 1.0), vec2(500.0, -200.0)] {
            let before = here.visible(CENTRED, SCREEN, &[]);
            let after = here.visible(CENTRED + d, SCREEN, &[]);
            let on_both: Vec<_> = fully_on_screen(&here, CENTRED)
                .into_iter()
                .filter(|source| fully_on_screen(&here, CENTRED + d).contains(source))
                .collect();
            assert!(
                on_both.len() > 5,
                "only {} on screen in both",
                on_both.len()
            );

            for source in on_both {
                let find = |labels: &[Placed]| {
                    *labels
                        .iter()
                        .find(|label| label.source() == source)
                        .expect("fully on screen label is visible")
                };
                let (a, b) = (find(&before), find(&after));
                assert!(
                    position(&b).distance(position(&a) + d) < 1e-3,
                    "{a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn adding_a_tile_never_moves_or_removes_placed_labels() {
        let candidates = fixture();
        let mut placement = Placement::new(TILE, 2048.0);
        placement.add([(TILE, candidates.as_slice())]);
        let before = placement.placed.clone();
        let old_boxes = placement.boxes.len();

        // The same tile again next door: its labels meet the first tile's at the shared edge.
        placement.add([(tile(1, 0), candidates.as_slice())]);
        // Adding a tile twice does nothing.
        let after = placement.placed.len();
        placement.add([(TILE, candidates.as_slice())]);

        assert_eq!(placement.placed.len(), after);
        assert!(after > before.len());
        assert_eq!(placement.placed[..before.len()], before[..]);

        for new in &placement.boxes[old_boxes..] {
            assert!(
                !placement.boxes[..old_boxes]
                    .iter()
                    .any(|old| old.overlaps(new))
            );
        }
    }

    #[test]
    fn batch_order_does_not_matter() {
        let candidates = fixture();
        let tiles = [tile(0, 0), tile(1, 0), tile(0, 1), tile(1, 1)];
        let mut forward = Placement::new(TILE, 2048.0);
        let mut backward = Placement::new(TILE, 2048.0);
        forward.add(tiles.iter().map(|&tile| (tile, candidates.as_slice())));
        backward.add(
            tiles
                .iter()
                .rev()
                .map(|&tile| (tile, candidates.as_slice())),
        );

        assert!(tiles.iter().all(|&tile| forward.contains(tile)));
        assert_eq!(forward.placed, backward.placed);
    }

    #[test]
    fn visible_keeps_labels_partly_on_screen_and_skips_blocked() {
        let candidates = [line("Main", vec2(10.0, 100.0))];
        let mut placement = Placement::new(TILE, 2048.0);
        placement.add([(TILE, candidates.as_slice())]);

        // Its box spans x -10..30 from the tile corner.
        assert_eq!(placement.visible(Vec2::ZERO, SCREEN, &[]).len(), 1);
        assert_eq!(placement.visible(vec2(-29.0, 0.0), SCREEN, &[]).len(), 1);
        assert!(placement.visible(vec2(-31.0, 0.0), SCREEN, &[]).is_empty());
        assert!(placement.visible(vec2(0.0, 600.0), SCREEN, &[]).is_empty());

        let corner = Rect::new(0.0, 0.0, 20.0, 100.0);
        assert!(placement.visible(Vec2::ZERO, SCREEN, &[corner]).is_empty());
        assert_eq!(
            placement.visible(vec2(0.0, 20.0), SCREEN, &[corner]).len(),
            1
        );
    }

    #[test]
    fn same_street_is_labelled_once_across_a_tile_edge() {
        // 2048 + 10 - 2000 = 58 px apart across the edge, boxes clear of each other.
        let west = [line("Vitosha", vec2(2000.0, 100.0))];
        let east = [
            line("Vitosha", vec2(10.0, 160.0)),
            line("Rakovski", vec2(10.0, 220.0)),
        ];
        let mut placement = Placement::new(TILE, 2048.0);
        placement.add([(tile(0, 0), west.as_slice()), (tile(1, 0), east.as_slice())]);

        let sources: Vec<_> = placement
            .placed
            .iter()
            .map(|(placed, _)| placed.source())
            .collect();
        // Text order puts Rakovski first; the east Vitosha repeats the west one.
        assert_eq!(sources, [(tile(1, 0), 1), (tile(0, 0), 0)]);
    }
}
