//! Places, street, water/park and POI label candidates, and which of them fit on screen without overlapping.
//!
//! Pure CPU work: text widths come from the caller, drawing is left to the app.

use std::f32::consts::PI;

use macroquad::prelude::*;

use crate::mesh::layer;
use crate::style::{self, hex};
use crate::{DecodedTile, Feature, Shape};

const MAX_LABELS: usize = 400;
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

/// A label one tile offers at one zoom; where it lands on screen is worked out per frame.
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

/// A label that fits, in screen pixels, in drawing order.
pub enum Placed<'a> {
    Point {
        candidate: &'a LabelCandidate,
        at: Vec2,
        icon: Option<&'static str>,
        dot: bool,
        marker_box: Rect,
        /// Where the text is centred, `None` when only the marker fits.
        text_centre: Option<Vec2>,
    },
    Line {
        candidate: &'a LabelCandidate,
        centre: Vec2,
        angle: f32,
    },
}

/// The labels of `tiles` (candidates and tile corner on screen) that fit on `screen`
/// without overlapping each other or any `blocked` rect.
pub fn place<'a>(
    tiles: impl IntoIterator<Item = (&'a [LabelCandidate], Vec2)>,
    screen: Rect,
    blocked: &[Rect],
) -> Vec<Placed<'a>> {
    let mut candidates: Vec<(&LabelCandidate, Vec2)> = tiles
        .into_iter()
        .flat_map(|(labels, origin)| labels.iter().map(move |candidate| (candidate, origin)))
        .filter(|(candidate, origin)| match candidate.anchor {
            Anchor::Point { at, .. } => screen.contains(*origin + at),
            Anchor::Line { .. } => true,
        })
        .collect();

    candidates.sort_by(|(a, _), (b, _)| a.key.cmp(&b.key).then_with(|| a.text.cmp(&b.text)));
    let mut placer = Placer {
        screen,
        blocked,
        boxes: Vec::new(),
        lines: Vec::new(),
        placed: Vec::new(),
        scratch: Vec::new(),
    };

    for (candidate, origin) in candidates {
        if placer.placed.len() >= MAX_LABELS {
            break;
        }

        placer.place(candidate, origin);
    }

    placer.placed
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
            Shape::Points(points) => points.iter().map(|&(x, y)| vec2(x, y) * scale).collect(),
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

struct Placer<'a, 'b> {
    screen: Rect,
    blocked: &'b [Rect],
    boxes: Vec<Rect>,
    /// Accepted line labels, to drop repeats of the same street nearby.
    lines: Vec<(&'a str, Vec2)>,
    placed: Vec<Placed<'a>>,
    /// Reused for the boxes of the label being placed.
    scratch: Vec<Rect>,
}

impl<'a> Placer<'a, '_> {
    fn place(&mut self, candidate: &'a LabelCandidate, origin: Vec2) {
        match &candidate.anchor {
            Anchor::Point {
                at,
                icon,
                dot,
                text,
            } => self.place_point(candidate, origin + *at, *icon, *dot, *text),
            Anchor::Line {
                centre,
                angle,
                boxes,
            } => self.place_line(candidate, origin, *centre, *angle, boxes),
        }
    }

    fn fits(&self, boxes: &[Rect]) -> bool {
        fits(boxes, &self.boxes, self.screen, self.blocked)
    }

    fn place_point(
        &mut self,
        candidate: &'a LabelCandidate,
        at: Vec2,
        icon: Option<&'static str>,
        dot: bool,
        text: bool,
    ) {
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

        let mut boxes = Vec::new();

        if marker > 0.0 {
            boxes.push(marker_box);
        }

        if text {
            boxes.push(text_box);
        }

        let show_text = if self.fits(&boxes) {
            text
        } else if text && marker > 0.0 && self.fits(&boxes[..1]) {
            boxes.truncate(1);
            false
        } else {
            return;
        };

        if boxes.is_empty() {
            return;
        }

        self.boxes.extend(boxes);
        self.placed.push(Placed::Point {
            candidate,
            at,
            icon,
            dot,
            marker_box,
            text_centre: show_text.then(|| vec2(at.x, text_top + size / 2.0)),
        });
    }

    fn place_line(
        &mut self,
        candidate: &'a LabelCandidate,
        origin: Vec2,
        centre: Vec2,
        angle: f32,
        boxes: &[Rect],
    ) {
        let centre = origin + centre;
        let nearby = self
            .lines
            .iter()
            .any(|(name, at)| *name == candidate.text && at.distance(centre) < SAME_NAME_DISTANCE);

        if nearby {
            return;
        }

        let mut moved = std::mem::take(&mut self.scratch);
        moved.clear();
        moved.extend(
            boxes
                .iter()
                .map(|rect| Rect::new(rect.x + origin.x, rect.y + origin.y, rect.w, rect.h)),
        );
        let fits = self.fits(&moved);

        if fits {
            self.boxes.extend_from_slice(&moved);
            self.lines.push((&candidate.text, centre));
            self.placed.push(Placed::Line {
                candidate,
                centre,
                angle,
            });
        }

        self.scratch = moved;
    }
}

/// Whether every box lies on `screen` and clear of the `placed` and `blocked` boxes.
fn fits(boxes: &[Rect], placed: &[Rect], screen: Rect, blocked: &[Rect]) -> bool {
    boxes.iter().all(|candidate| {
        screen.contains(candidate.point())
            && screen.contains(candidate.point() + candidate.size())
            && !blocked.iter().any(|rect| rect.overlaps(candidate))
            && !placed.iter().any(|placed| placed.overlaps(candidate))
    })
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

    #[test]
    fn fits_keeps_clear_of_placed_boxes_the_blocked_rect_and_screen_edges() {
        let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
        let blocked = Rect::new(0.0, 580.0, 400.0, 20.0);
        let placed = [Rect::new(100.0, 100.0, 50.0, 20.0)];
        let fits = |rect: Rect| fits(&[rect], &placed, screen, &[blocked]);

        assert!(fits(Rect::new(300.0, 300.0, 40.0, 12.0)));
        assert!(fits(Rect::new(500.0, 585.0, 40.0, 12.0)));
        assert!(!fits(Rect::new(120.0, 110.0, 40.0, 12.0)));
        assert!(!fits(Rect::new(10.0, 575.0, 40.0, 12.0)));
        assert!(!fits(Rect::new(790.0, 300.0, 40.0, 12.0)));
        assert!(!fits(Rect::new(-5.0, 300.0, 40.0, 12.0)));
    }
}
