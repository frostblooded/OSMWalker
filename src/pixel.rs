//! Rounding to the screen's real pixels, so edges and text stay sharp at any display scale.
//! macroquad already scales everything, so the rest of the app works in logical pixels; only the
//! drawing helpers round, and they do it here without having to know the scale.

use std::cell::Cell;

use macroquad::prelude::*;
use osm_walker::View;

thread_local! {
    static LAYER: Cell<Option<Vec2>> = const { Cell::new(None) };
}

/// Draws everything until `end_layer` moved by `by`. Rounding inside it is relative to the layer, so a
/// layer that moves in parts of a pixel never shakes what is on it. Layers don't nest.
pub fn begin_layer(by: Vec2) {
    LAYER.set(Some(by));
    let gl = unsafe { get_internal_gl() }.quad_gl;
    gl.push_model_matrix(Mat4::from_translation(by.extend(0.0)));
}

pub fn end_layer() {
    LAYER.set(None);
    unsafe { get_internal_gl() }.quad_gl.pop_model_matrix();
}

/// How far the current layer is moved; None outside one.
pub fn layer() -> Option<Vec2> {
    LAYER.get()
}

/// Real pixels a second at which a map that stopped settles on whole pixels.
const SETTLE_SPEED: f32 = 3.0;

/// How far the map layer is moved from the whole pixels it is laid out on (`View::snapped`): while the
/// camera moves by itself to where it really is, else to 0, so that text is sharp.
#[derive(Default)]
pub struct Drift {
    /// The view last frame.
    last: Option<View>,
    /// In real pixels, the last shift, and how far that left the map from its true place.
    shift: Vec2,
    off: Vec2,
}

impl Drift {
    /// This frame's shift in logical pixels, for `view` drawn as `snapped`; `moves` when the camera
    /// follows him.
    pub fn step(
        &mut self,
        (view, snapped): (&View, &View),
        moves: bool,
        dt: f32,
        dpi: f32,
    ) -> Vec2 {
        let scale = view.world_pixels() * dpi as f64;
        let rest = vec2(
            ((view.center.0 - snapped.center.0) * scale) as f32,
            ((view.center.1 - snapped.center.1) * scale) as f32,
        );
        let last = self.last.replace(*view);
        let zoomed = last.is_none_or(|last| last.zoom != view.zoom);
        let settle = |v: Vec2| {
            if zoomed {
                Vec2::ZERO
            } else {
                v.move_towards(Vec2::ZERO, SETTLE_SPEED * dt)
            }
        };
        if moves && last.is_some_and(|last| last.center != view.center) {
            self.off = settle(self.off);
            self.shift = self.off - rest;
        } else {
            self.shift = settle(self.shift);
            self.off = rest + self.shift;
        }
        self.shift / dpi
    }
}

/// `v` moved to the nearest real pixel.
pub fn round(v: f32) -> f32 {
    round_at(v, screen_dpi_scale())
}

/// Where to draw a point `at` pixels from a map corner that is at `offset` on screen, on real
/// pixels; left alone at 100%.
pub fn round_on_map(at: Vec2, offset: Vec2) -> Vec2 {
    round_on_map_at(at, offset, screen_dpi_scale())
}

/// `r` with its four edges on real pixels; left alone at 100%.
pub fn round_rect(r: Rect) -> Rect {
    round_rect_at(r, screen_dpi_scale())
}

/// The thickness of a "1 px" line: the scale rounded to whole real pixels, at least 1.
pub fn hairline() -> f32 {
    hairline_at(screen_dpi_scale())
}

/// The real pixel size macroquad rasterises text of `size` at.
pub fn glyph_size(size: u16) -> u16 {
    (size as f32 * screen_dpi_scale()).ceil() as u16
}

fn round_at(v: f32, dpi: f32) -> f32 {
    (v * dpi).round() / dpi
}

/// Rounds the two apart: many labels sit exactly between two real pixels, where the `f32` noise of
/// `at + offset` would flip the rounding from frame to frame of a pan.
fn round_on_map_at(at: Vec2, offset: Vec2, dpi: f32) -> Vec2 {
    let round = |p: Vec2| round_rect_at(Rect::new(p.x, p.y, 0.0, 0.0), dpi).point();
    round(at) + round(offset)
}

fn round_rect_at(r: Rect, dpi: f32) -> Rect {
    if dpi == 1.0 {
        return r;
    }
    let (x, y) = (round_at(r.x, dpi), round_at(r.y, dpi));
    let (right, bottom) = (round_at(r.right(), dpi), round_at(r.bottom(), dpi));
    Rect::new(x, y, right - x, bottom - y)
}

fn hairline_at(dpi: f32) -> f32 {
    dpi.round().max(1.0) / dpi
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_followed_map_moves_evenly_and_settles_on_whole_pixels() {
        const DT: f32 = 1.0 / 60.0;
        let screen = (800.0, 600.0);
        for dpi in [1.0, 1.25] {
            let mut view = View {
                center: osm_walker::world_fraction(42.6977, 23.3219),
                zoom: 18.0,
            };
            let point = view.center;
            let mut drift = Drift::default();
            let mut frame = |view: &View, moves| {
                let snapped = view.snapped(screen, dpi);
                let shift = drift.step((view, &snapped), moves, DT, dpi as f32);
                let (x, y) = snapped.world_to_screen(point, screen);
                ((x + shift.x as f64, y + shift.y as f64), shift)
            };
            let mut at = frame(&view, true).0;
            // A diagonal walk that stops and goes on.
            for i in 0..240 {
                let step = if (100..160).contains(&i) { 0.0 } else { 0.24 };
                view.center.0 += step / view.world_pixels();
                view.center.1 -= step / view.world_pixels();
                let (now, shift) = frame(&view, true);
                let most = (SETTLE_SPEED * DT) as f64 / dpi + 1e-3;
                for (moved, want) in [(now.0 - at.0, -step), (now.1 - at.1, step)] {
                    assert!((moved - want).abs() <= most, "frame {i}: {moved}, {want}");
                    let settled = (30..100).contains(&i) || i > 190;
                    assert!(
                        !settled || (moved - want).abs() < 1e-3,
                        "frame {i}: {moved}"
                    );
                }
                assert!(shift.abs().max_element() <= 1.0, "frame {i}: {shift}");
                assert!(i != 159 || shift == Vec2::ZERO, "at rest: {shift}");
                at = now;
            }
            // A dragged map stays on whole pixels, once settled.
            for i in 0..60 {
                view.center.0 += 3.3 / view.world_pixels();
                let (_, shift) = frame(&view, false);
                assert!(i < 30 || shift == Vec2::ZERO, "drag {i}: {shift}");
            }
        }
    }

    #[test]
    fn rounding_changes_nothing_at_100_percent() {
        let r = Rect::new(10.3, 20.7, 30.2, 41.9);
        assert_eq!(round_rect_at(r, 1.0), r);
        assert_eq!(round_at(10.3, 1.0), 10.0);
        assert_eq!(hairline_at(1.0), 1.0);
    }

    #[test]
    fn panning_never_shifts_a_rounded_label_against_the_map() {
        use osm_walker::{View, world_fraction};

        let screen = (800.0, 600.0);
        for (dpi, zoom) in [(1.25, 18.0), (1.5, 18.0), (1.75, 18.0), (1.25, 17.3)] {
            let mut view = View {
                center: world_fraction(42.6977, 23.3219),
                zoom,
            };
            // The map corner, as `TileTransform` puts it on screen.
            let corner = osm_walker::tile_point_to_world(view.visible_tiles(screen)[0], (0.0, 0.0));
            let mut first = None;

            for _ in 0..200 {
                let at = view.snapped(screen, dpi).world_to_screen(corner, screen);
                let offset = vec2(at.0 as f32, at.1 as f32);
                // Quarter pixels hit every tie between two real pixels.
                let drawn: Vec<Vec2> = (0..4000)
                    .map(|i| {
                        let at = Vec2::splat(i as f32 * 0.25);
                        round_on_map_at(at, offset, dpi as f32)
                    })
                    .collect();
                let on_map: Vec<IVec2> = drawn
                    .iter()
                    .map(|p| ((*p - drawn[0]) * dpi as f32).round().as_ivec2())
                    .collect();

                for p in &drawn {
                    let real = *p * dpi as f32;
                    assert!(real.distance(real.round()) < 0.01, "{p} at {dpi}");
                }
                assert!(
                    *first.get_or_insert_with(|| on_map.clone()) == on_map,
                    "a label moved on the map at {dpi}, z{zoom}"
                );
                view.center.0 += 13.3 / view.world_pixels();
                view.center.1 -= 7.7 / view.world_pixels();
            }
        }
    }

    #[test]
    fn rounded_edges_and_hairlines_are_whole_real_pixels() {
        for (dpi, line) in [(1.25, 1.0), (1.5, 2.0), (1.75, 2.0), (2.0, 2.0), (3.0, 3.0)] {
            assert!((hairline_at(dpi) * dpi - line).abs() < 1e-4, "{dpi}");

            for r in [
                Rect::new(12.0, 484.0, 248.0, 108.0),
                Rect::new(13.4, 7.7, 1.0, 15.3),
            ] {
                let s = round_rect_at(r, dpi);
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
}
