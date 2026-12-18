//! Tests against the real OpenFreeMap servers and the real window app. They need network access.
//! The window tests are skipped unless `OSM_WALKER_WINDOW_TESTS=1`, so a plain `cargo test` opens no window.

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

/// Whether tests that open the app window should run; prints a note when they are skipped.
fn window_tests_enabled() -> bool {
    let on = std::env::var("OSM_WALKER_WINDOW_TESTS").is_ok_and(|v| v == "1");
    if !on {
        eprintln!("skipped: opens a window; set OSM_WALKER_WINDOW_TESTS=1 to run");
    }
    on
}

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
    let (mut data, cell) = decoded.unwrap();
    let roads = data.layers.remove("transportation").unwrap();

    assert_eq!(tile, SOFIA_TILE);
    assert!(roads.len() > 100, "only {} roads", roads.len());
    assert!(cache_path(&cache_dir, SOFIA_TILE).exists());
    let ways = cell.expect("a z14 tile builds a cell").ways.len();
    assert!(ways > 100, "only {ways} ways");

    // Lower zooms are only drawn, not walked.
    let parent = TileId {
        z: 13,
        x: SOFIA_TILE.x / 2,
        y: SOFIA_TILE.y / 2,
    };
    fetcher.request(parent);
    let (tile, decoded) = fetcher
        .wait(Duration::from_secs(30))
        .expect("no answer in 30 s");
    assert_eq!(tile, parent);
    assert!(decoded.unwrap().1.is_none());
}

#[test]
fn app_renders_streets_in_a_window() {
    if !window_tests_enabled() {
        return;
    }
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
    // The debug graph overlay never shows in smoke mode.
    let graph = graph_pixels(&image);
    assert!(graph < 50, "{graph} graph overlay pixels");
}

/// Normal mode (FPS counter, debug UI in debug builds) has no exit of its own; it must keep running.
#[test]
fn app_keeps_running_in_normal_mode() {
    if !window_tests_enabled() {
        return;
    }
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

/// Debug builds only: the debug window's `debug_config.json` (in the working directory) is read at
/// start, a corrupt one falls back to defaults without a crash, and nothing is written while
/// the settings stay unchanged.
#[cfg(debug_assertions)]
#[test]
fn debug_config_is_written_only_on_change() {
    if !window_tests_enabled() {
        return;
    }
    let run_in = |dir: &std::path::Path| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
            .current_dir(dir)
            .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
            .env_remove("OSM_WALKER_BENCH")
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_secs(5));
        let exited = child.try_wait().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(exited.is_none(), "app exited early with {exited:?}");
    };

    let missing = fresh_dir("debug_config_missing");
    run_in(&missing);
    assert!(!missing.join("debug_config.json").exists());

    let corrupt = fresh_dir("debug_config_corrupt");
    let text = "{\"show_graph\": true, \"levels\": {\"Bridge\": ";
    std::fs::write(corrupt.join("debug_config.json"), text).unwrap();
    run_in(&corrupt);
    assert_eq!(
        std::fs::read_to_string(corrupt.join("debug_config.json")).unwrap(),
        text
    );

    // The Pathfind page's saved settings load without counting as a change.
    let pathfind = fresh_dir("debug_config_pathfind");
    let text = "{\"page\": \"Pathfind\", \"pathfind\": {\"snap_m\": 12.5, \"classes\": {\"Steps\": false}}}";
    std::fs::write(pathfind.join("debug_config.json"), text).unwrap();
    run_in(&pathfind);
    assert_eq!(
        std::fs::read_to_string(pathfind.join("debug_config.json")).unwrap(),
        text
    );

    // Same for the Tiles page with its overlay on (drawn every frame, so it must not panic).
    let tiles = fresh_dir("debug_config_tiles");
    let text = "{\"page\":\"Tiles\",\"show_tiles\":true}";
    std::fs::write(tiles.join("debug_config.json"), text).unwrap();
    run_in(&tiles);
    assert_eq!(
        std::fs::read_to_string(tiles.join("debug_config.json")).unwrap(),
        text
    );
}

#[test]
fn bench_mode_writes_stats_and_screenshots() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("bench");
    let stats_path = dir.join("bench.txt");

    let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .env("OSM_WALKER_BENCH", &stats_path)
        .env_remove("OSM_WALKER_BENCH_OVERLAY")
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

    // "loading max L at zZ": the worst tile-loading frame, at a zoom on the bench path.
    let loading = stats
        .lines()
        .find_map(|line| line.strip_prefix("loading max "))
        .unwrap_or_else(|| panic!("no loading line in {stats}"));
    let (ms, zoom) = loading.split_once(" at z").unwrap();
    let (ms, zoom): (f64, f64) = (ms.parse().unwrap(), zoom.parse().unwrap());
    assert!(ms > 0.0, "loading max is {ms}");
    assert!((2.0..=19.0).contains(&zoom), "loading max at z{zoom}");

    for zoom in ["13", "14.5", "16", "18"] {
        let screenshot = dir.join(format!("bench_z{zoom}.png"));
        assert!(screenshot.exists(), "{} missing", screenshot.display());
    }

    // The debug graph overlay stays off in the normal bench, even where it would be drawn.
    // Only its ground magenta is counted: parking icons are close to its bridge blue.
    for zoom in ["14.5", "16"] {
        let bytes = std::fs::read(dir.join(format!("bench_z{zoom}.png"))).unwrap();
        let graph = ground_pixels(&Image::from_file_with_format(&bytes, None).unwrap());
        assert!(graph < 50, "{graph} graph overlay pixels at z{zoom}");
    }
}

/// Pixels within a small distance of any debug graph overlay colour.
fn graph_pixels(image: &Image) -> usize {
    use osm_walker::style::{GRAPH_BRIDGE, GRAPH_GROUND, GRAPH_INCOMPLETE, GRAPH_TUNNEL};

    let colors = [GRAPH_GROUND, GRAPH_BRIDGE, GRAPH_TUNNEL, GRAPH_INCOMPLETE];
    image
        .get_image_data()
        .iter()
        .filter(|pixel| colors.iter().any(|&rgb| near(pixel, rgb)))
        .count()
}

fn ground_pixels(image: &Image) -> usize {
    let rgb = osm_walker::style::GRAPH_GROUND;
    image
        .get_image_data()
        .iter()
        .filter(|pixel| near(pixel, rgb))
        .count()
}

fn near(pixel: &[u8; 4], rgb: u32) -> bool {
    let want = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    (0..3).all(|i| pixel[i].abs_diff(want[i]) <= 40)
}

/// Debug builds only: the bench with the overlay forced on draws the graph from z14, and writes per-zoom lines.
#[cfg(debug_assertions)]
#[test]
fn bench_overlay_draws_the_graph() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("bench_overlay");
    let stats_path = dir.join("bench.txt");

    let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .env("OSM_WALKER_BENCH", &stats_path)
        .env("OSM_WALKER_BENCH_OVERLAY", "1")
        .status()
        .unwrap();

    assert!(status.success(), "app exited with {status}");

    let stats = std::fs::read_to_string(&stats_path).unwrap();
    for zoom in ["z13 ", "z14.5 ", "z18 "] {
        assert!(
            stats
                .lines()
                .any(|line| line.starts_with(zoom) && line.contains(" max ")),
            "no {zoom}line in {stats}"
        );
    }

    let image = |zoom: &str| {
        let bytes = std::fs::read(dir.join(format!("bench_z{zoom}.png"))).unwrap();
        Image::from_file_with_format(&bytes, None).unwrap()
    };
    let shown = ground_pixels(&image("16"));
    assert!(shown > 500, "only {shown} graph pixels at z16");
    let hidden = graph_pixels(&image("13"));
    assert!(hidden < 50, "{hidden} graph pixels at z13");
}

#[test]
fn a_downloaded_tile_builds_a_routable_cell() {
    use osm_walker::graph::StreetGraph;
    use osm_walker::route::{MAX_SEARCH_NODES, plan_route};
    use osm_walker::tile_point_to_world;

    let fetcher = TileFetcher::start(fresh_dir("cell"));
    fetcher.request(SOFIA_TILE);

    let (_, decoded) = fetcher
        .wait(Duration::from_secs(30))
        .expect("no answer in 30 s");
    let cell = decoded.unwrap().1.unwrap();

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

    // The debug pathfind between the same spots, snapped from clicks off the nodes.
    use osm_walker::mesh::GraphFilter;
    use osm_walker::route::{Stop, find_path, snap};
    let all = GraphFilter::default();
    let near = |at| {
        let p = osm_walker::graph::node_world(node(at));
        snap(&graph, (p.0 + 1e-7, p.1), &all, 25.0).expect("a road within 25 m")
    };
    let (from, to) = (near((0.4, 0.4)), near((0.6, 0.6)));
    let path = find_path(&graph, &from, &to, &all, MAX_SEARCH_NODES);
    assert_eq!(path.stop, Stop::Arrived, "{} nodes", path.nodes);
    assert_eq!(path.points.first(), Some(&from.at));
    assert_eq!(path.points.last(), Some(&to.at));
}

/// The debug pathfind's tile loading, without the window: start and end ~1.5 km apart in
/// different z14 tiles, and the graph grows by the cells each search stops at.
#[test]
fn pathfind_grows_over_real_tiles() {
    use osm_walker::graph::{StreetGraph, distance_m, node_cells};
    use osm_walker::mesh::GraphFilter;
    use osm_walker::route::{MAX_SEARCH_NODES, Stop, find_path, snap, snap_cells};
    use osm_walker::world_fraction;
    use std::collections::HashSet;

    let fetcher = TileFetcher::start(fresh_dir("pathfind_grows"));
    let (start, end) = (
        world_fraction(42.6977, 23.3219),
        world_fraction(42.6977, 23.3399),
    );
    let d = distance_m(start, end);
    assert!((1300.0..1700.0).contains(&d), "{d} m apart");

    let all = GraphFilter::default();
    let mut graph = StreetGraph::default();
    let mut requested = HashSet::new();
    let mut load = |graph: &mut StreetGraph, tiles: Vec<TileId>| {
        let new: Vec<TileId> = tiles
            .into_iter()
            .filter(|t| !graph.has_cell(*t) && requested.insert(*t))
            .collect();
        assert!(!new.is_empty(), "needs tiles it already loaded");
        for &tile in &new {
            fetcher.request(tile);
        }
        for _ in &new {
            let (tile, decoded) = fetcher
                .wait(Duration::from_secs(30))
                .expect("no answer in 30 s");
            let cell = decoded.unwrap_or_else(|e| panic!("{tile:?}: {e}")).1;
            graph.add_cell(cell.expect("a z14 tile builds a cell"));
        }
        assert!(requested.len() <= 30, "over 30 tiles");
    };

    let stop = loop {
        let snaps = [start, end].map(|p| snap(&graph, p, &all, 25.0));
        let [Some(from), Some(to)] = snaps else {
            let missing = [start, end]
                .iter()
                .zip(&snaps)
                .filter(|(_, s)| s.is_none())
                .flat_map(|(&p, _)| snap_cells(p, 25.0))
                .collect();
            load(&mut graph, missing);
            continue;
        };
        let path = find_path(&graph, &from, &to, &all, MAX_SEARCH_NODES);
        if path.stop != Stop::Incomplete {
            break path.stop;
        }
        load(
            &mut graph,
            node_cells(path.last.expect("an incomplete node")),
        );
    };

    assert_eq!(stop, Stop::Arrived, "after {} tiles", requested.len());
    assert!(requested.len() >= 2);
}
