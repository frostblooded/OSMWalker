//! Tests against the real OpenFreeMap servers and the real window app. They need network access.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use macroquad::texture::Image;
use osm_walker::TileId;
use osm_walker::fetch::{TileFetcher, cache_path};

const SOFIA_TILE: TileId = TileId {
    z: 14,
    x: 9253,
    y: 6039,
};

fn fresh_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("osm_walker_tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn fetcher_downloads_decodes_and_caches_a_tile() {
    let cache_dir = fresh_dir("fetch");
    let fetcher = TileFetcher::start(cache_dir.clone());
    fetcher.request(SOFIA_TILE);

    let (tile, decoded) = fetcher
        .wait(Duration::from_secs(30))
        .expect("no answer in 30 s");
    let roads = decoded.unwrap().layers.remove("transportation").unwrap();

    assert_eq!(tile, SOFIA_TILE);
    assert!(roads.len() > 100, "only {} roads", roads.len());
    assert!(cache_path(&cache_dir, SOFIA_TILE).exists());
}

#[test]
fn app_renders_streets_in_a_window() {
    let screenshot = fresh_dir("app").join("screen.png");

    let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .env("OSM_WALKER_SMOKE_SCREENSHOT", &screenshot)
        .status()
        .unwrap();

    assert!(status.success(), "app exited with {status}");

    let bytes = std::fs::read(&screenshot).unwrap();
    let image = Image::from_file_with_format(&bytes, None).unwrap();
    let mut dark_pixels = 0;

    for pixel in image.get_image_data() {
        if pixel[0] < 200 {
            dark_pixels += 1;
        }
    }

    // A blank window has only the attribution text, a few hundred dark pixels at most.
    assert!(dark_pixels > 5000, "only {dark_pixels} dark pixels");
}

/// Normal mode (FPS counter, debug UI in debug builds) has no exit of its own; it must keep running.
#[test]
fn app_keeps_running_in_normal_mode() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
        .env_remove("OSM_WALKER_BENCH")
        .spawn()
        .unwrap();

    std::thread::sleep(Duration::from_secs(5));
    let exited = child.try_wait().unwrap();
    let _ = child.kill();
    let _ = child.wait();

    assert!(exited.is_none(), "app exited early with {exited:?}");
}

#[test]
fn bench_mode_writes_stats_and_screenshots() {
    let dir = fresh_dir("bench");
    let stats_path = dir.join("bench.txt");

    let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .env("OSM_WALKER_BENCH", &stats_path)
        .status()
        .unwrap();

    assert!(status.success(), "app exited with {status}");

    // "frames N max_tiles T" then "avg A p95 P max M".
    let stats = std::fs::read_to_string(&stats_path).unwrap();
    let words: Vec<&str> = stats.split_whitespace().collect();

    for name in ["avg", "p95", "max"] {
        let at = words.iter().position(|word| *word == name).unwrap();
        let value: f64 = words[at + 1].parse().unwrap();
        assert!(value > 0.0, "{name} is {value}");
    }

    for zoom in ["13", "14.5", "16", "18"] {
        let screenshot = dir.join(format!("bench_z{zoom}.png"));
        assert!(screenshot.exists(), "{} missing", screenshot.display());
    }
}

#[test]
fn a_downloaded_tile_builds_a_routable_cell() {
    use osm_walker::cell::build_cell;
    use osm_walker::graph::StreetGraph;
    use osm_walker::route::{MAX_SEARCH_NODES, plan_route};
    use osm_walker::tile_point_to_world;

    let fetcher = TileFetcher::start(fresh_dir("cell"));
    fetcher.request(SOFIA_TILE);

    let (_, decoded) = fetcher
        .wait(Duration::from_secs(30))
        .expect("no answer in 30 s");
    let cell = build_cell(SOFIA_TILE, &decoded.unwrap());

    assert!(cell.ways.len() > 100, "only {} ways", cell.ways.len());

    let mut graph = StreetGraph::default();
    graph.add_cell(cell);
    let node = |at| {
        graph
            .nearest_node(tile_point_to_world(SOFIA_TILE, at))
            .unwrap()
    };
    let route = plan_route(&graph, node((0.4, 0.4)), node((0.6, 0.6)), MAX_SEARCH_NODES);

    assert!(route.arrives, "stopped after {} nodes", route.nodes.len());
}
