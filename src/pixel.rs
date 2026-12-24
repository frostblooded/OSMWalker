//! Rounding to the screen's real pixels, so edges and text stay sharp at any display scale.
//! macroquad already scales everything, so the rest of the app works in logical pixels; only the
//! drawing helpers round, and they do it here without having to know the scale.

use macroquad::prelude::*;

/// `v` moved to the nearest real pixel.
pub fn round(v: f32) -> f32 {
    round_at(v, screen_dpi_scale())
}

/// `p` moved to the nearest real pixel; left alone at 100%.
pub fn round_point(p: Vec2) -> Vec2 {
    round_rect(Rect::new(p.x, p.y, 0.0, 0.0)).point()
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
    fn rounding_changes_nothing_at_100_percent() {
        let r = Rect::new(10.3, 20.7, 30.2, 41.9);
        assert_eq!(round_rect_at(r, 1.0), r);
        assert_eq!(round_at(10.3, 1.0), 10.0);
        assert_eq!(hairline_at(1.0), 1.0);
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
