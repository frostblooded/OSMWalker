//! Headless benches of the per-tile and per-frame CPU stages (and the debug graph overlay mesh), on the `tests/fixtures/` Sofia tile.
//! Run with `cargo bench`, or one stage with `cargo bench -- road_mesh`.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use macroquad::math::{Rect, vec2};
use osm_walker::pois::Pois;
use osm_walker::{TILE_SIZE, TileId, cell, decode_tile, labels, mesh};

const FIXTURE: &str = "tests/fixtures/14_9253_6039.pbf";
const FIXTURE_TILE: TileId = TileId {
    z: 14,
    x: 9253,
    y: 6039,
};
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

    c.bench_function("build_cell", |b| {
        b.iter(|| cell::build_cell(FIXTURE_TILE, black_box(&tile)))
    });

    let mut graph = osm_walker::graph::StreetGraph::default();
    graph.add_cell(cell::build_cell(FIXTURE_TILE, &tile));

    c.bench_function("graph_overlay", |b| {
        b.iter(|| mesh::build_graph_overlay(black_box(&graph), FIXTURE_TILE, &Default::default()))
    });

    c.bench_function("road_mesh", |b| {
        b.iter(|| mesh::build_lines(black_box(&tile), PREP_ZOOM, scale(PREP_ZOOM)))
    });

    c.bench_function("label_prep", |b| {
        b.iter(|| {
            labels::collect(
                black_box(&tile),
                scale(PREP_ZOOM),
                PREP_ZOOM,
                Pois::ALL,
                &text_width,
            )
        })
    });

    // 2x2 copies of the tile, as tiles arrive in an 800x600 window at z17.
    let candidates = labels::collect(&tile, scale(PLACE_ZOOM), PLACE_ZOOM, Pois::ALL, &text_width);
    let reference = FIXTURE_TILE;
    let tiles: Vec<TileId> = [(0, 0), (1, 0), (0, 1), (1, 1)]
        .into_iter()
        .map(|(dx, dy)| TileId {
            x: reference.x + dx,
            y: reference.y + dy,
            ..reference
        })
        .collect();
    let place = || {
        let mut placement = labels::Placement::new(reference, scale(PLACE_ZOOM));
        placement.add(tiles.iter().map(|&tile| (tile, candidates.as_slice())));
        placement
    };

    c.bench_function("label_place", |b| b.iter(|| black_box(place())));

    // The window over the middle of the 2x2 block.
    let placement = place();
    let offset = vec2(400.0 - scale(PLACE_ZOOM), 300.0 - scale(PLACE_ZOOM));
    let screen = Rect::new(0.0, 0.0, 800.0, 600.0);

    c.bench_function("label_visible", |b| {
        b.iter(|| placement.visible(black_box(offset), screen, &[]))
    });
}

criterion_group!(headless, benches);
criterion_main!(headless);
