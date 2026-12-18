pub mod cell;
pub mod fetch;
pub mod graph;
pub mod hover;
pub mod labels;
pub mod mesh;
pub mod route;
pub mod style;
pub mod tile;

use std::f64::consts::PI;

pub use tile::{DecodedTile, Feature, Shape, decode_tile};

/// Side of one map tile in screen pixels at its own zoom.
pub const TILE_SIZE: f64 = 256.0;

/// Highest zoom OpenFreeMap serves vector tiles for; closer views scale these up.
pub const MAX_TILE_ZOOM: u8 = 14;

/// A slippy-map tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

/// Position as a fraction of the Web Mercator world: (0, 0) north-west, (1, 1) south-east.
pub fn world_fraction(lat: f64, lon: f64) -> (f64, f64) {
    let x = (lon + 180.0) / 360.0;
    let lat_rad = lat.to_radians();
    let mercator_y = (lat_rad.tan() + 1.0 / lat_rad.cos()).ln();
    let y = (1.0 - mercator_y / PI) / 2.0;

    (x, y)
}

/// Latitude and longitude of a world fraction; the inverse of `world_fraction`.
pub fn world_lat_lon(world: (f64, f64)) -> (f64, f64) {
    let lon = world.0 * 360.0 - 180.0;
    let lat = (PI * (1.0 - 2.0 * world.1)).sinh().atan().to_degrees();

    (lat, lon)
}

/// What part of the world the window shows.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// World fraction at the window's centre.
    pub center: (f64, f64),

    /// Fractional zoom: the world is `TILE_SIZE * 2^zoom` pixels wide.
    pub zoom: f64,
}

impl View {
    pub fn world_pixels(&self) -> f64 {
        TILE_SIZE * 2f64.powf(self.zoom)
    }

    pub fn world_to_screen(&self, world: (f64, f64), screen: (f64, f64)) -> (f64, f64) {
        let scale = self.world_pixels();
        let x = (world.0 - self.center.0) * scale + screen.0 / 2.0;
        let y = (world.1 - self.center.1) * scale + screen.1 / 2.0;

        (x, y)
    }

    pub fn screen_to_world(&self, pixel: (f64, f64), screen: (f64, f64)) -> (f64, f64) {
        let scale = self.world_pixels();
        let x = self.center.0 + (pixel.0 - screen.0 / 2.0) / scale;
        let y = self.center.1 + (pixel.1 - screen.1 / 2.0) / scale;

        (x, y)
    }

    /// Changes the zoom while keeping the world point under `pixel` in place.
    pub fn zoom_at(&mut self, new_zoom: f64, pixel: (f64, f64), screen: (f64, f64)) {
        let anchor = self.screen_to_world(pixel, screen);
        self.zoom = new_zoom;
        let scale = self.world_pixels();
        self.center.0 = anchor.0 - (pixel.0 - screen.0 / 2.0) / scale;
        self.center.1 = anchor.1 - (pixel.1 - screen.1 / 2.0) / scale;
    }

    /// The zoom whose tiles are drawn at or above their own size.
    pub fn tile_zoom(&self) -> u8 {
        self.zoom.floor().clamp(0.0, MAX_TILE_ZOOM as f64) as u8
    }

    /// This view nudged by under half a pixel so the world origin lands on a whole pixel.
    /// Panning then moves everything in whole pixels and lines and text rasterise the same.
    pub fn snapped(&self, screen: (f64, f64)) -> View {
        let origin = self.world_to_screen((0.0, 0.0), screen);
        let scale = self.world_pixels();
        let mut view = *self;
        view.center.0 += (origin.0 - origin.0.round()) / scale;
        view.center.1 += (origin.1 - origin.1.round()) / scale;

        view
    }

    /// Tiles that cover the window, at `tile_zoom`.
    pub fn visible_tiles(&self, screen: (f64, f64)) -> Vec<TileId> {
        let tile_zoom = self.tile_zoom();
        let tiles_per_side = 2u32.pow(tile_zoom as u32);
        let top_left = self.screen_to_world((0.0, 0.0), screen);
        let bottom_right = self.screen_to_world(screen, screen);
        let min_x = tile_index(top_left.0, tiles_per_side);
        let max_x = tile_index(bottom_right.0, tiles_per_side);
        let min_y = tile_index(top_left.1, tiles_per_side);
        let max_y = tile_index(bottom_right.1, tiles_per_side);
        let mut tiles = Vec::new();

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                tiles.push(TileId { z: tile_zoom, x, y });
            }
        }

        tiles
    }
}

fn tile_index(world: f64, tiles_per_side: u32) -> u32 {
    let index = (world * tiles_per_side as f64).floor();

    index.clamp(0.0, (tiles_per_side - 1) as f64) as u32
}

/// World fraction of a point given in fractions of `tile`.
pub fn tile_point_to_world(tile: TileId, point: (f32, f32)) -> (f64, f64) {
    let tiles_per_side = 2f64.powi(tile.z as i32);
    let x = (tile.x as f64 + point.0 as f64) / tiles_per_side;
    let y = (tile.y as f64 + point.1 as f64) / tiles_per_side;

    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (f64, f64) = (800.0, 600.0);

    fn sofia(zoom: f64) -> View {
        View {
            center: world_fraction(42.6977, 23.3219),
            zoom,
        }
    }

    /// Screen position of the first visible tile's corner.
    fn corner(view: &View) -> (f64, f64) {
        let tile = view.visible_tiles(SCREEN)[0];
        view.world_to_screen(tile_point_to_world(tile, (0.0, 0.0)), SCREEN)
    }

    #[test]
    fn world_lat_lon_inverts_world_fraction() {
        for (lat, lon) in [
            (42.6977, 23.3219),
            (0.0, 0.0),
            (-33.9, -70.6),
            (70.0, 179.0),
        ] {
            let (back_lat, back_lon) = world_lat_lon(world_fraction(lat, lon));
            assert!((back_lat - lat).abs() < 1e-9 && (back_lon - lon).abs() < 1e-9);
        }
    }

    #[test]
    fn snapped_puts_tile_corners_on_whole_pixels_at_whole_zooms() {
        let view = sofia(16.0);
        let snapped = view.snapped(SCREEN);
        let (before, after) = (corner(&view), corner(&snapped));

        assert!((after.0 - after.0.round()).abs() < 1e-6);
        assert!((after.1 - after.1.round()).abs() < 1e-6);
        assert!((after.0 - before.0).abs() <= 0.5 + 1e-9);
        assert!((after.1 - before.1).abs() <= 0.5 + 1e-9);
        assert_eq!(
            view.visible_tiles(SCREEN)[0],
            snapped.visible_tiles(SCREEN)[0]
        );
    }

    #[test]
    fn snapped_keeps_the_sub_pixel_phase_while_panning() {
        let view = sofia(15.25);
        let phase = |view: &View| {
            let tile = TileId {
                z: 15,
                x: 18506,
                y: 12078,
            };
            let at = view
                .snapped(SCREEN)
                .world_to_screen(tile_point_to_world(tile, (0.0, 0.0)), SCREEN);
            (at.0.rem_euclid(1.0), at.1.rem_euclid(1.0))
        };
        let start = phase(&view);
        // Wraps near 0 and 1 count as equal.
        let same = |a: f64, b: f64| {
            let d = (a - b).abs();
            d.min(1.0 - d) < 1e-3
        };

        for pan in [0.3, 1.7, 123.45] {
            let mut moved = view;
            moved.center.0 += pan / view.world_pixels();
            moved.center.1 -= pan / view.world_pixels();
            let now = phase(&moved);

            assert!(
                same(now.0, start.0) && same(now.1, start.1),
                "{now:?} vs {start:?}"
            );
        }
    }
}
