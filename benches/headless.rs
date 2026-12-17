//! Headless benches of the per-tile and per-frame CPU stages, on the `tests/fixtures/` Sofia tile.
//! Run with `cargo bench`, or one stage with `cargo bench -- road_mesh`.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use macroquad::math::{Rect, vec2};
use osm_walker::{TILE_SIZE, decode_tile, labels, mesh};

const FIXTURE: &str = "tests/fixtures/14_9253_6039.pbf";
const TILE_Z: f64 = 14.0;
/// Street, park and POI-icon labels show from here.
const PREP_ZOOM: f64 = 16.0;
/// POI names show too.
const PLACE_ZOOM: f64 = 17.0;

// shortcut: Noto Sans averages about 0.55 em per character; the app measures with the real font, which needs a GL context.
fn text_width(text: &str, size: u16) -> f32 {
    text.chars().count() as f32 * size as f32 * 0.55
}

fn scale(zoom: f64) -> f32 {
    (TILE_SIZE * 2f64.powf(zoom - TILE_Z)) as f32
}

fn benches(c: &mut Criterion) {
    let bytes = std::fs::read(FIXTURE).expect("fixture tile");
    let tile = decode_tile(bytes.clone()).unwrap();

    c.bench_function("decode_tile", |b| {
        b.iter(|| decode_tile(black_box(bytes.clone())).unwrap())
    });

    c.bench_function("road_mesh", |b| {
        b.iter(|| mesh::build_lines(black_box(&tile), PREP_ZOOM, scale(PREP_ZOOM)))
    });

    c.bench_function("label_prep", |b| {
        b.iter(|| labels::collect(black_box(&tile), scale(PREP_ZOOM), PREP_ZOOM, &text_width))
    });

    // An 800x600 window over the middle of the tile, with the attribution box blocked.
    let candidates = labels::collect(&tile, scale(PLACE_ZOOM), PLACE_ZOOM, &text_width);
    let half = scale(PLACE_ZOOM) / 2.0;
    let origin = vec2(400.0 - half, 300.0 - half);
    let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
    let blocked = [Rect::new(0.0, 580.0, 420.0, 20.0)];

    c.bench_function("label_place", |b| {
        b.iter(|| {
            labels::place(
                [(candidates.as_slice(), origin)],
                screen,
                black_box(&blocked),
            )
        })
    });
}

criterion_group!(headless, benches);
criterion_main!(headless);
