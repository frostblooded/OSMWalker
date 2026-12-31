//! Tests against the real OpenFreeMap servers and the real window app. They need network access.
//! The window tests are skipped unless `OSM_WALKER_WINDOW_TESTS=1`, so a plain `cargo test` opens no window.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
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

/// The pause between two looks for a signal.
#[allow(
    clippy::disallowed_methods,
    reason = "the loop around it waits for a signal"
)]
fn poll_again() {
    std::thread::sleep(Duration::from_millis(10));
}

/// Lets the app play on for `seconds`, when that time is what the test is about (he walks on, it
/// doesn't crash, nothing is written). To wait for something to happen, wait for its signal.
#[allow(clippy::disallowed_methods, reason = "the time is what is tested")]
fn let_it_run(seconds: u64) {
    std::thread::sleep(Duration::from_secs(seconds));
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("osm_walker_tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `fresh_dir` with the start area's z14 tiles copied from this repo's own cache, when it has
/// them, so the app needn't download them again.
fn seeded_dir(name: &str) -> PathBuf {
    let dir = fresh_dir(name);
    for x in 9249..=9257 {
        for y in 6035..=6042 {
            let tile = TileId { z: 14, x, y };
            let to = cache_path(&dir.join("cache/tiles"), tile);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            let _ = std::fs::copy(cache_path(Path::new("cache/tiles"), tile), to);
        }
    }
    dir
}

/// The app in normal mode, killed when dropped.
struct App {
    child: Child,
    /// Its stderr.
    lines: Receiver<String>,
}

impl App {
    fn start(dir: &Path, env: &[(&str, &str)]) -> App {
        Self::start_with(&[], dir, env)
    }

    fn start_with(args: &[&str], dir: &Path, env: &[(&str, &str)]) -> App {
        let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
            .args(args)
            .current_dir(dir)
            .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
            .env_remove("OSM_WALKER_BENCH")
            .env_remove("NO_PROXY")
            // No such files, so every area is open and there are no shops and restaurants, whatever
            // the game's own data says.
            .env("OSM_WALKER_CONDITIONS", dir.join("conditions.json"))
            .env("OSM_WALKER_SHOPS", dir.join("shops.json"))
            .env("OSM_WALKER_RESTAURANTS", dir.join("restaurants.json"))
            .env("OSM_WALKER_ITEMS", dir.join("items.json"))
            .env("OSM_WALKER_POIS", dir.join("pois.json"))
            .env("OSM_WALKER_GAMEPLAY", dir.join("gameplay.json"))
            .envs(env.iter().copied())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stderr.take().unwrap()).lines();
        let (sender, printed) = channel();
        std::thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                eprintln!("{line}");
                let _ = sender.send(line);
            }
        });
        App {
            child,
            lines: printed,
        }
    }

    /// Waits until the app prints a line starting with `start`; returns those before it.
    fn wait_for(&self, start: &str) -> Vec<String> {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        let mut before = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) if line.starts_with(start) => return before,
                Ok(line) => before.push(line),
                Err(_) => panic!("the app did not print {start:?}, only {before:?}"),
            }
        }
    }

    /// Waits until the loading screen has gone, so the app takes clicks and keys.
    fn wait_opened(&self) {
        self.wait_for("map opened");
    }

    fn assert_running(&mut self) {
        let exited = self.child.try_wait().unwrap();
        assert!(exited.is_none(), "app exited early with {exited:?}");
    }

    /// Closes the window as its X does and waits until the app has exited by itself.
    fn close(self) -> std::process::ExitStatus {
        post_to_window(self.child.id(), &[Input::Close]);
        self.wait_exit()
    }

    /// Presses Quit in the open Esc menu and waits until the app has exited by itself. The press
    /// alone quits, so there may be no window left to take a release.
    fn quit(self) -> std::process::ExitStatus {
        let press = [Input::Move(MENU_QUIT), Input::Press(MENU_QUIT)];
        post_to_window(self.child.id(), &press);
        self.wait_exit()
    }

    fn wait_exit(mut self) -> std::process::ExitStatus {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            let waiting = std::time::Instant::now() < deadline;
            assert!(waiting, "still running 10 s after it was closed");
            poll_again();
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs the app in `dir` until the map has opened and 2 s more, then stops it.
fn run_in(dir: &Path) {
    let mut app = App::start(dir, &[]);
    app.wait_opened();
    let_it_run(2);
    app.assert_running();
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

/// Real pixels per logical one in an app screenshot: the window is 800 logical pixels wide.
fn scale(image: &Image) -> f32 {
    image.width() as f32 / 800.0
}

/// How many pixels of `image` pass `keep`, as an area in logical pixels.
fn area(image: &Image, keep: impl Fn(&[u8; 4]) -> bool) -> f32 {
    let count = image.get_image_data().iter().filter(|p| keep(p)).count();
    count as f32 / scale(image).powi(2)
}

/// Windows' display scale. This process is DPI unaware, so it would be told 1 without asking as
/// an aware thread.
#[cfg(windows)]
fn display_scale() -> f32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetThreadDpiAwarenessContext(context: isize) -> isize;
        fn GetDpiForSystem() -> u32;
    }
    const PER_MONITOR_AWARE_V2: isize = -4;

    // SAFETY: plain numbers and an opaque context, put back as it was.
    let dpi = unsafe {
        let before = SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem();
        SetThreadDpiAwarenessContext(before);
        dpi
    };
    dpi as f32 / 96.0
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

    // Drawn at the screen's real resolution, so Windows has nothing to stretch.
    #[cfg(windows)]
    {
        let real = |logical: f32| (logical * display_scale()).round() as usize;
        assert_eq!(
            (image.width(), image.height()),
            (real(800.0), real(600.0)),
            "the framebuffer is not 800x600 times the display scale"
        );
    }

    // A blank window has only the attribution text, a few hundred dark pixels at most.
    let dark_pixels = area(&image, |pixel| pixel[0] < 200);
    assert!(dark_pixels > 5000.0, "only {dark_pixels} dark pixels");
    // The debug graph overlay never shows in smoke mode.
    let graph = graph_pixels(&image);
    assert!(graph < 50.0, "{graph} graph overlay pixels");

    // The view is centred on the player, whose face wears an accent blue cap.
    let player = player_pixels(&image);
    assert!(player >= 60.0, "only {player} player pixels at the centre");
}

/// Debug builds only: with `OSM_WALKER_SMOKE_UI` naming a page, the hand-drawn debug window is in
/// the smoke screenshot (macroquad's root_ui never was): its card is top right, under the bar.
#[cfg(debug_assertions)]
#[test]
fn smoke_ui_shows_the_debug_window() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("smoke_ui");
    let screenshot = dir.join("screen.png");
    let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .current_dir(&dir)
        .env("OSM_WALKER_SMOKE_SCREENSHOT", &screenshot)
        .env("OSM_WALKER_SMOKE_UI", "graph")
        .env_remove("OSM_WALKER_BENCH")
        .status()
        .unwrap();
    assert!(status.success(), "app exited with {status}");

    let bytes = std::fs::read(&screenshot).unwrap();
    let image = Image::from_file_with_format(&bytes, None).unwrap();
    // The card's top padding, above its title row: the window spans x 448..748 from y 92.
    let card = share_close(&image, 460..730, 94..102, osm_walker::style::SURFACE, 6);
    assert!(card >= 0.8, "only {card} of the card's top is white");
}

/// Area of the player's cap, looked for in his face's circle at the image centre; logical pixels.
fn player_pixels(image: &Image) -> f32 {
    let scale = scale(image);
    let radius = (12.0 * scale).round() as i32;
    let (w, h) = (image.width() as i32, image.height() as i32);
    let (cx, cy) = (w / 2, h / 2);
    let data = image.get_image_data();
    let mut count = 0;
    for y in (cy - radius).max(0)..=(cy + radius).min(h - 1) {
        for x in (cx - radius).max(0)..=(cx + radius).min(w - 1) {
            let pixel = &data[(y * w + x) as usize];
            if (x - cx).pow(2) + (y - cy).pow(2) <= radius * radius
                && close(pixel, osm_walker::style::ACCENT, 20)
            {
                count += 1;
            }
        }
    }
    count as f32 / scale.powi(2)
}

/// Two smoke runs spawn the player on different random nodes, so their screenshots differ.
#[test]
fn smoke_spawns_the_player_at_a_random_node() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("app_random");
    let shoot = |name: &str| {
        let path = dir.join(name);
        let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
            .env("OSM_WALKER_SMOKE_SCREENSHOT", &path)
            .env_remove("OSM_WALKER_BENCH")
            .status()
            .unwrap();
        assert!(status.success(), "app exited with {status}");
        let bytes = std::fs::read(&path).unwrap();
        Image::from_file_with_format(&bytes, None).unwrap()
    };

    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| shoot("a.png"));
        let b = shoot("b.png");
        (a.join().unwrap(), b)
    });
    assert!(player_pixels(&a) >= 60.0 && player_pixels(&b) >= 60.0);
    assert!(
        a.get_image_data() != b.get_image_data(),
        "two runs spawned at the same spot"
    );
}

/// Locks every area but `open` for the app started in `dir`.
fn lock_all_but(dir: &Path, open: &[&str]) -> osm_walker::entity::World {
    use osm_walker::areas::{AREAS, index_of};
    use osm_walker::conditions::{self, Condition};

    let open: Vec<usize> = open.iter().map(|name| index_of(name).unwrap()).collect();
    let mut properties = conditions::areas();
    for area in (0..AREAS.len()).filter(|area| !open.contains(area)) {
        properties.set_conditions(area, vec![Condition::GoalsCompleted(1)]);
    }
    conditions::save(&dir.join("conditions.json"), &properties).unwrap();
    properties
}

/// The save in `dir` has him in an open area.
fn assert_in_open_area(dir: &Path, properties: &osm_walker::entity::World) {
    let text = std::fs::read_to_string(dir.join("save.json")).unwrap();
    let (_, (lat, lon), _) = whole_save(&text).expect(&text);
    // A street between two open nodes may cut a corner of the border.
    let at = osm_walker::world_fraction(lat, lon);
    let locks = osm_walker::conditions::Locks::new(properties, 0, Default::default());
    let nearest = locks.nearest_open(at).unwrap();
    assert!(osm_walker::graph::distance_m(at, nearest) < 100.0, "{text}");
}

/// With no open street near the start, a new player starts on one farther away.
#[test]
fn a_new_player_starts_in_an_open_area_however_far() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("far_open");
    let properties = lock_all_but(&dir, &["Център", "ж.к. Стрелбище"]);
    // The start is in the open centre, but no street is near it.
    let centre = osm_walker::world_fraction(42.6977, 23.3219);
    for tile in osm_walker::route::snap_cells(centre, 1000.0) {
        std::fs::write(cache_path(&dir.join("cache/tiles"), tile), []).unwrap();
    }
    let app = App::start(&dir, &[]);
    app.wait_opened();
    assert_eq!(app.close().code(), Some(0));
    assert_in_open_area(&dir, &properties);
}

/// With every area closed and no street node within the spawn radius, smoke and bench mode exit 1 and say why.
/// The tiles around the start are served from the cache as empty tiles.
#[test]
fn no_street_node_near_the_start_fails_smoke_and_bench() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("no_node");
    lock_all_but(&dir, &[]);
    // Every z14 tile within 1 km of the start, and the rest of the start view.
    for x in 9251..=9255 {
        for y in 6037..=6040 {
            let tile = TileId { z: 14, x, y };
            let path = cache_path(&dir.join("cache/tiles"), tile);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            // One layer "x" with nothing in it: an empty file would be downloaded again.
            std::fs::write(path, [0x1a, 5, 0x0a, 1, b'x', 0x78, 2]).unwrap();
        }
    }

    for (env, value) in [
        ("OSM_WALKER_SMOKE_SCREENSHOT", dir.join("screen.png")),
        ("OSM_WALKER_BENCH", dir.join("bench.txt")),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
            .current_dir(&dir)
            .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
            .env_remove("OSM_WALKER_BENCH")
            .env("OSM_WALKER_CONDITIONS", dir.join("conditions.json"))
            .env("OSM_WALKER_SHOPS", dir.join("shops.json"))
            .env("OSM_WALKER_RESTAURANTS", dir.join("restaurants.json"))
            .env("OSM_WALKER_ITEMS", dir.join("items.json"))
            .env("OSM_WALKER_POIS", dir.join("pois.json"))
            .env("OSM_WALKER_GAMEPLAY", dir.join("gameplay.json"))
            .env(env, &value)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{env}: {stderr}");
        assert!(stderr.contains("no street node"), "{env}: {stderr}");
        assert!(!value.exists(), "{env} wrote {}", value.display());
    }
}

/// Normal mode (FPS counter, debug UI in debug builds) has no exit of its own; it must keep running.
/// The loading screen opens the map after the player has spawned.
#[test]
fn app_keeps_running_in_normal_mode() {
    if !window_tests_enabled() {
        return;
    }
    let mut app = App::start(&seeded_dir("normal"), &[]);
    let before = app.wait_for("map opened");
    assert!(before.iter().any(|l| l == "player spawned"), "{before:?}");
    let_it_run(5);
    app.assert_running();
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
    // The seeded config (None: no file); each must be unchanged after a run.
    let cases = [
        ("debug_config_missing", None),
        (
            "debug_config_corrupt",
            Some(r#"{"show_graph": true, "levels": {"Bridge": "#),
        ),
        // The Pathfind page's saved settings load without counting as a change.
        (
            "debug_config_pathfind",
            Some(
                r#"{"page": "Pathfind", "pathfind": {"snap_m": 12.5, "classes": {"Steps": false}}}"#,
            ),
        ),
        // Same for the Tiles page with its overlay on (drawn every frame, so it must not panic).
        (
            "debug_config_tiles",
            Some(r#"{"page":"Tiles","show_tiles":true}"#),
        ),
    ];
    std::thread::scope(|s| {
        for (name, text) in cases {
            s.spawn(move || {
                let config = seeded_dir(name).join("debug_config.json");
                if let Some(text) = text {
                    std::fs::write(&config, text).unwrap();
                }
                run_in(config.parent().unwrap());
                let after = std::fs::read_to_string(&config).ok();
                assert_eq!(after.as_deref(), text, "{name}");
            });
        }
    });
}

/// The game panel's `settings.json` and the player's `save.json` (in the working directory, all
/// builds) are read at start, a corrupt one falls back to defaults without a crash, an old settings
/// file with only `show_path` loads, and the settings are not written while they stay unchanged. The
/// spawn writes the whole save with the money it had, and with no restaurants no order adds to it.
#[test]
fn settings_and_save_are_written_only_on_change() {
    if !window_tests_enabled() {
        return;
    }
    // Each run's seeded settings and save (None: no file), and the money the save starts with.
    let cases = [
        ("settings_missing", None, None, 0),
        (
            "settings_corrupt",
            Some("{\"show_path\": "),
            Some("{\"money\": "),
            0,
        ),
        (
            "settings_old",
            Some("{\"show_path\":false}"),
            Some("{\"money\":120}"),
            120,
        ),
        (
            "settings_free",
            Some("{\"camera\":\"free\",\"show_path\":false}"),
            None,
            0,
        ),
    ];
    std::thread::scope(|s| {
        for (name, settings, save, money) in cases {
            s.spawn(move || {
                let dir = seeded_dir(name);
                for (file, text) in [("settings.json", settings), ("save.json", save)] {
                    if let Some(text) = text {
                        std::fs::write(dir.join(file), text).unwrap();
                    }
                }
                run_in(&dir);
                let read = |file| std::fs::read_to_string(dir.join(file)).ok();
                assert_eq!(read("settings.json").as_deref(), settings, "{name}");
                let after = read("save.json");
                assert!(
                    after.as_deref().is_some_and(|t| holds(t, money)),
                    "{name}: save.json is {after:?}"
                );
            });
        }
    });
}

/// Whether `text` is a whole save of `euros` €.
fn holds(text: &str, euros: u64) -> bool {
    whole_save(text).is_some_and(|(money, _, _)| money == euros)
}

/// The money, position (latitude, longitude) and goal in `text`, if it is a save as the app writes
/// it: pretty, with exactly these keys, a goal that is a node or null, and a progress of 0 to 1.
fn whole_save(text: &str) -> Option<(u64, (f64, f64), Option<u64>)> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let keys: Vec<_> = json.as_object()?.keys().collect();
    let [lat, lon] = json["position"].as_array()?.as_slice() else {
        return None;
    };
    let goal = json["goal"].as_u64();
    let whole =
        keys == [
            "bought_areas",
            "cart",
            "goal",
            "goals",
            "money",
            "order",
            "owned",
            "position",
            "progress",
            "trip",
        ] && (goal.is_some() || json["goal"].is_null())
            && (0.0..=1.0).contains(&json["progress"].as_f64()?)
            && text.starts_with("{\n  \"bought_areas\": ")
            && text.ends_with("\n}\n");
    let position = (lat.as_f64()?, lon.as_f64()?);
    whole.then_some((json["money"].as_u64()?, position, goal))
}

/// The share of the pixels in `xs` by `ys` (logical; only real pixels wholly inside count) within
/// `tolerance` of `rgb`.
fn share_close(
    image: &Image,
    xs: std::ops::Range<usize>,
    ys: std::ops::Range<usize>,
    rgb: u32,
    tolerance: u8,
) -> f32 {
    let (w, data) = (image.width(), image.get_image_data());
    let scale = scale(image);
    let real = |range: std::ops::Range<usize>| {
        (range.start as f32 * scale).ceil() as usize..(range.end as f32 * scale).floor() as usize
    };
    let (xs, ys) = (real(xs), real(ys));
    let band: Vec<_> = ys
        .flat_map(|y| xs.clone().map(move |x| y * w + x))
        .collect();
    let near = band
        .iter()
        .filter(|&&i| close(&data[i], rgb, tolerance))
        .count();
    near as f32 / band.len() as f32
}

/// Smoke UI shots show the bar with the money in `save.json`, and never write it;
/// `OSM_WALKER_SMOKE_EARN=1` opens and tints the bar, and the `menu` page draws the Esc menu over
/// the dimmed window. Plain smoke mode neither reads nor writes the save.
#[test]
fn smoke_ui_shows_the_bar_and_never_writes_the_save() {
    if !window_tests_enabled() {
        return;
    }
    // Each run has its own dir, so they can run at once; `seeded` is its save, if any.
    let shot = |name: &str, seeded: Option<&str>, env: &[(&str, &str)]| {
        let dir = seeded_dir(&format!("bar_{name}"));
        let save = dir.join("save.json");
        if let Some(text) = seeded {
            std::fs::write(&save, text).unwrap();
        }
        let path = dir.join("screen.png");
        let mut app = Command::new(env!("CARGO_BIN_EXE_osm_walker"));
        app.current_dir(&dir)
            .env("OSM_WALKER_SMOKE_SCREENSHOT", &path)
            .env_remove("OSM_WALKER_SMOKE_UI")
            .env_remove("OSM_WALKER_SMOKE_EARN")
            .env_remove("OSM_WALKER_SMOKE_SAVE_FAILED")
            .env_remove("OSM_WALKER_BENCH");
        for (key, value) in env {
            app.env(key, value);
        }
        let status = app.status().unwrap();
        assert!(status.success(), "{name}: app exited with {status}");
        let after = std::fs::read_to_string(&save).ok();
        assert_eq!(
            after.as_deref(),
            seeded,
            "{name}: a smoke run wrote the save"
        );
        let bytes = std::fs::read(&path).unwrap();
        Image::from_file_with_format(&bytes, None).unwrap()
    };
    use osm_walker::style::{ACCENT, ACCENT_STRONG, ACCENT_TINT, SURFACE};

    let seeded = Some("{\"money\":12345}");
    let panel = ("OSM_WALKER_SMOKE_UI", "panel");
    let (a, b, menu) = std::thread::scope(|s| {
        let menu = s.spawn(|| shot("menu", seeded, &[("OSM_WALKER_SMOKE_UI", "menu")]));
        let a = s.spawn(|| shot("a", None, &[panel]));
        let b = s.spawn(|| shot("b", seeded, &[panel, ("OSM_WALKER_SMOKE_EARN", "1")]));
        // Plain smoke: only the save matters.
        shot("c", seeded, &[]);
        (a.join().unwrap(), b.join().unwrap(), menu.join().unwrap())
    });

    // (A) The bar at rest, x 12..512 and y 12..60: its top padding is white. The row an arrival
    // opens under it is map.
    let white = share_close(&a, 30..494, 14..18, SURFACE, 4);
    assert!(white >= 0.95, "only {white} of the bar's top is white");
    let under = share_close(&a, 30..494, 76..82, ACCENT_TINT, 12);
    assert!(under < 0.2, "{under} of the map under the bar is tinted");

    // (B) The arrival frozen at 0.6 s: the bar is open to y 84 and tinted, the money strong blue.
    let tint = share_close(&b, 30..494, 76..82, ACCENT_TINT, 12);
    assert!(tint >= 0.95, "only {tint} of the open bar is tinted");
    let strong = share_close(&b, 48..123, 26..46, ACCENT_STRONG, 40) * (75.0 * 20.0);
    assert!(
        strong >= 30.0,
        "only {strong} ACCENT_STRONG pixels of money"
    );

    // The Esc menu: the card's white left of its title, Save's fill left of its label, and white dimmed
    // to 65% in the bar's top padding.
    let card = share_close(&menu, 325..360, 266..286, SURFACE, 4);
    assert!(
        card >= 0.95,
        "only {card} of the menu beside its title is white"
    );
    let save = share_close(&menu, 323..332, 296..314, ACCENT, 4);
    assert!(save >= 0.95, "only {save} of Save's left end is its fill");
    let dimmed = share_close(&menu, 30..494, 14..18, 0xa6a6a6, 4);
    assert!(dimmed >= 0.95, "only {dimmed} of the bar's top is dimmed");
}

/// Normal mode reads the money in `save.json` and, when the player delivers his order of 1 km, writes
/// the whole save with what the gameplay values pay for it.
#[test]
fn normal_mode_saves_what_an_order_of_a_kilometre_pays() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("save_earn");
    let save = dir.join("save.json");
    seed_order(&dir, 30.0);
    std::fs::write(dir.join("gameplay.json"), r#"{"pay": {"base": 8}}"#).unwrap();
    let mut app = App::start(&dir, &[]);
    // Spawn plus a walk of some seconds.
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let money = |text: &str| whole_save(text).map(|(money, _, _)| money);
    let mut text = String::new();
    // The spawn already writes the whole save, with the 120 € it had.
    while money(&text).is_none_or(|m| m == 120) && std::time::Instant::now() < deadline {
        poll_again();
        app.assert_running();
        // The app may be replacing the file right now.
        text = std::fs::read_to_string(&save).unwrap_or(text);
    }
    drop(app);
    assert_eq!(money(&text), Some(138), "no delivery saved in time? {text}");
}

/// Writes a save of 120 € to `dir` that starts him in central Sofia with an order to deliver 500 m or
/// more away: 70 s of walking at least, so no arrival in a short test. Returns his place and the goal.
fn seed_far_goal(dir: &Path) -> ((f64, f64), u64) {
    seed_order(dir, 500.0)
}

/// The same with the client `least_m` or more away. The order pays for 1 km.
fn seed_order(dir: &Path, least_m: f64) -> ((f64, f64), u64) {
    use osm_walker::conditions::Locks;
    use osm_walker::graph::{StreetGraph, distance_m, node_world};
    use osm_walker::{route::snap_cells, walker, world_fraction, world_lat_lon};

    let centre = world_fraction(42.6977, 23.3219);
    let fetcher = TileFetcher::start(dir.join("cache/tiles"));
    let cells = snap_cells(centre, 1000.0);
    for &tile in &cells {
        fetcher.request(tile);
    }
    let mut graph = StreetGraph::default();
    for _ in &cells {
        let (tile, decoded) = fetcher
            .wait(Duration::from_secs(30))
            .expect("no answer in 30 s");
        let cell = decoded.unwrap_or_else(|e| panic!("{tile:?}: {e}")).1;
        graph.add_cell(cell.expect("a z14 tile builds a cell"));
    }
    let near = graph.nodes_within(centre, 1000.0);
    let mut part: Vec<_> = walker::largest_part(&graph, &near, &Locks::default())
        .into_iter()
        .collect();
    let from = |n: &u64| distance_m(centre, node_world(*n));
    part.sort_by(|a, b| from(a).total_cmp(&from(b)));
    let at = node_world(part[0]);
    let goal = *part
        .iter()
        .find(|&&n| distance_m(at, node_world(n)) >= least_m)
        .expect("a goal that far");

    let at = world_lat_lon(at);
    let order = serde_json::json!({
        "stage": "delivering",
        "order": order_json(part[0], goal),
    });
    let seed = serde_json::json!({
        "money": 120, "position": [at.0, at.1], "goal": goal, "order": order,
    });
    std::fs::write(dir.join("save.json"), seed.to_string()).unwrap();
    (at, goal)
}

/// An order as a save has it.
fn order_json(pickup: u64, client: u64) -> serde_json::Value {
    serde_json::json!({
        "restaurant": 1, "pickup": pickup, "client": client,
        "paid_m": 1000.0, "to_pickup_m": 0.0,
    })
}

/// Metres between two saved positions.
fn metres((a, b): (f64, f64), (c, d): (f64, f64)) -> f64 {
    use osm_walker::world_fraction;
    osm_walker::graph::distance_m(world_fraction(a, b), world_fraction(c, d))
}

/// Closing the window saves the money, the player's place and his goal, and the next start goes on
/// from there: twice in a row he keeps the goal and only walks on from where he was.
#[test]
fn closing_saves_and_the_next_start_resumes() {
    if !window_tests_enabled() {
        return;
    }
    use osm_walker::walker::SPEED_MPS;

    let dir = seeded_dir("save_close");
    let save = dir.join("save.json");
    let (mut last, goal) = seed_far_goal(&dir);
    for run in 1..=2 {
        let started = std::time::Instant::now();
        let app = App::start(&dir, &[]);
        app.wait_opened();
        let_it_run(2);
        let status = app.close();
        let walked_at_most = started.elapsed().as_secs_f64() * SPEED_MPS;
        assert_eq!(status.code(), Some(0), "run {run}");

        let text = std::fs::read_to_string(&save).unwrap();
        let (money, position, saved_goal) = whole_save(&text).expect(&text);
        assert_eq!((money, saved_goal), (120, Some(goal)), "run {run}");
        let walked = metres(last, position);
        assert!(
            (1.0..=walked_at_most).contains(&walked),
            "run {run}: {walked} m from the saved place, at most {walked_at_most} m to walk"
        );
        last = position;
    }
}

/// The two loading pages need no network, exit at once and write nothing but the screenshot.
#[test]
fn smoke_shows_the_loading_screen() {
    if !window_tests_enabled() {
        return;
    }
    use osm_walker::style::{ACCENT, HAIRLINE, SURFACE};

    for page in ["loading", "load_failed"] {
        let dir = fresh_dir(&format!("smoke_{page}"));
        let path = dir.join("screen.png");
        let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
            .current_dir(&dir)
            .env("OSM_WALKER_SMOKE_SCREENSHOT", &path)
            .env("OSM_WALKER_SMOKE_UI", page)
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .env_remove("OSM_WALKER_BENCH")
            .env_remove("NO_PROXY")
            .status()
            .unwrap();
        assert!(status.success(), "{page}: app exited with {status}");
        let written = std::fs::read_dir(&dir).unwrap();
        let written: Vec<_> = written.map(|e| e.unwrap().file_name()).collect();
        assert_eq!(written, ["screen.png"], "{page}");

        let bytes = std::fs::read(&path).unwrap();
        let image = Image::from_file_with_format(&bytes, None).unwrap();
        // Nothing of the game above it, the route behind and before him, and Retry's left end.
        let white = share_close(&image, 0..800, 0..260, SURFACE, 2);
        assert_eq!(white, 1.0, "{page}: something is drawn above the route");
        let walked = share_close(&image, 285..355, 319..321, ACCENT, 4);
        assert_eq!(walked, 1.0, "{page}: no walked route");
        let ahead = share_close(&image, 405..505, 279..281, HAIRLINE, 4);
        assert_eq!(ahead, 1.0, "{page}: no route ahead");
        let retry = share_close(&image, 455..459, 352..362, ACCENT, 4);
        assert_eq!(retry, f32::from(page == "load_failed"), "{page}: Retry");
    }
}

/// When no tile can load, the loading screen says so and keeps the save; Retry then loads the map
/// and he stands where he was saved. A drag before the map opens never pans it, though the camera
/// is Free: the far tiles it would show are not even asked for again.
#[test]
fn retry_loads_the_map_after_a_failed_start() {
    if !window_tests_enabled() {
        return;
    }
    let seeded = fresh_dir("load_retry_seed");
    let (start, goal) = seed_far_goal(&seeded);
    let dir = fresh_dir("load_retry");
    let save = dir.join("save.json");
    std::fs::copy(seeded.join("save.json"), &save).unwrap();
    let before = std::fs::read_to_string(&save).unwrap();
    std::fs::write(dir.join("settings.json"), r#"{"camera":"free"}"#).unwrap();

    // A port nothing listens on, until the network is back.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = port.local_addr().unwrap();
    drop(port);
    let app = App::start(&dir, &[("HTTPS_PROXY", &format!("http://{address}"))]);
    let failed = "the map tiles at the saved position failed to load";
    app.wait_for(failed);
    let stroke = drag((700, 500), (100, 500));
    post_to_window(app.child.id(), &stroke.repeat(6));
    click_window(app.child.id(), RETRY);
    app.wait_for(failed);
    assert_eq!(std::fs::read_to_string(&save).unwrap(), before);

    serve_proxy(std::net::TcpListener::bind(address).unwrap());
    click_window(app.child.id(), RETRY);
    let lines = app.wait_for("map opened");
    assert!(lines.iter().any(|l| l == "player spawned"), "{lines:?}");
    assert_eq!(app.close().code(), Some(0));

    let text = std::fs::read_to_string(&save).unwrap();
    let (money, position, saved_goal) = whole_save(&text).expect(&text);
    assert_eq!((money, saved_goal), (120, Some(goal)));
    let walked = metres(start, position);
    assert!(walked < 100.0, "he spawned {walked} m from his place");
    let columns = std::fs::read_dir(dir.join("cache/tiles/14")).unwrap();
    let farthest = columns
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .max();
    assert!(farthest < Some(9258), "the drag panned: {farthest:?}");
}

/// While the map loads the app takes no input, so Esc and a click where the menu has Quit do
/// nothing; closing the window works and keeps the save as it was, byte for byte.
#[test]
fn closing_before_the_spawn_keeps_the_save() {
    if !window_tests_enabled() {
        return;
    }
    // Takes connections and never answers, so no tile arrives and he can't spawn.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = &format!("http://{}", silent.local_addr().unwrap());
    let dir = fresh_dir("save_close_early");
    let save = dir.join("save.json");
    let seeded = "{\"money\":120,\"position\":[42.6977,23.3219],\"goal\":null}";
    std::fs::write(&save, seeded).unwrap();
    let mut app = App::start(&dir, &[("HTTPS_PROXY", proxy)]);
    // Time for the first frames.
    let_it_run(2);
    press_key(app.child.id(), Key::Esc);
    click_window(app.child.id(), MENU_QUIT);
    app.assert_running();
    let printed: Vec<_> = app.lines.try_iter().collect();
    assert!(printed.is_empty(), "with no tiles: {printed:?}");
    assert_eq!(app.close().code(), Some(0));
    assert_eq!(std::fs::read_to_string(&save).unwrap(), seeded);
}

/// The bar's button that opens the Esc menu, then the menu's own: its card is centred in the window.
const MENU_BUTTON: (i32, i32) = (488, 36);
const MENU_SAVE: (i32, i32) = (349, 306);
const MENU_QUIT: (i32, i32) = (414, 306);
const MENU_GEAR: (i32, i32) = (465, 306);
/// "Reset all progress" on its settings page, then the buttons of the question that opens.
const RESET_ALL: (i32, i32) = (400, 312);
const RESET_CANCEL: (i32, i32) = (358, 348);
const RESET: (i32, i32) = (441, 348);
/// The loading screen's Retry button.
const RETRY: (i32, i32) = (478, 358);

/// The Esc menu: Save writes the whole save and the app goes on, with the player standing still
/// until Esc closes the menu; Enter saves too; Quit exits with a whole save.
#[test]
fn esc_menu_saves_pauses_and_quits() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_save_quit");
    let (start, goal) = seed_far_goal(&dir);
    let read = || std::fs::read_to_string(dir.join("save.json")).unwrap();
    let place = |text: &str| {
        let (money, position, saved_goal) = whole_save(text).expect(text);
        assert_eq!((money, saved_goal), (120, Some(goal)));
        position
    };
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    let_it_run(1);

    press_key(pid, Key::Esc);
    click_window(pid, MENU_SAVE);
    let first = read();
    let walked = metres(start, place(&first));
    assert!(walked >= 1.0, "Save kept his place of {walked} m ago");
    let_it_run(1);
    click_window(pid, MENU_SAVE);
    assert_eq!(read(), first, "he walked with the menu open");

    press_key(pid, Key::Esc);
    let_it_run(1);
    press_key(pid, Key::Esc);
    press_key(pid, Key::Enter);
    let second = read();
    let walked = metres(place(&first), place(&second));
    assert!(walked >= 1.0, "{walked} m walked with the menu closed");
    app.assert_running();
    assert_eq!(app.quit().code(), Some(0));
    assert_eq!(read(), second, "he walked with the menu open");
}

/// The bar's menu button opens the Esc menu on its first page, and with the menu open a press there
/// only closes it.
#[test]
fn the_menu_button_opens_the_esc_menu() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_button");
    seed_far_goal(&dir);
    let read = || std::fs::read_to_string(dir.join("save.json")).unwrap();
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    // He walks meanwhile, so a save is a new one.
    let_it_run(1);
    let before = read();
    click_window(pid, MENU_BUTTON);
    click_window(pid, MENU_BUTTON);
    press_key(pid, Key::Enter);
    assert_eq!(read(), before, "the second press left the menu open");

    click_window(pid, MENU_BUTTON);
    press_key(pid, Key::Enter);
    assert_ne!(read(), before, "Enter saved nothing: no menu");
    app.assert_running();
    assert_eq!(app.quit().code(), Some(0));
}

/// With the debug window open, the menu button keeps what was typed in a number field and cancels a
/// pick, so Enter and Esc are the menu's; the open list of pages takes the press itself.
#[cfg(debug_assertions)]
#[test]
fn the_menu_button_takes_the_keys_from_the_debug_window() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_button_debug");
    seed_far_goal(&dir);
    let read = |file| std::fs::read_to_string(dir.join(file)).unwrap();
    let app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    let (pages, pathfind, field) = ((622, 120), (580, 184), (546, 274));
    click_window(pid, (766, 16));
    click_window(pid, pages);
    // It only closes the list, so the next press opens the list again.
    click_window(pid, MENU_BUTTON);
    click_window(pid, pages);
    click_window(pid, pathfind);
    let config = read("debug_config.json");
    assert!(config.contains("\"page\": \"Pathfind\""), "{config}");

    click_window(pid, field);
    type_chars(pid, "7");
    let_it_run(1);
    let before = read("save.json");
    click_window(pid, MENU_BUTTON);
    let config = read("debug_config.json");
    assert!(config.contains("\"snap_m\": 257"), "{config}");
    press_key(pid, Key::Enter);
    assert_ne!(read("save.json"), before, "Enter was not the menu's");
    press_key(pid, Key::Esc);

    // Set start. One Esc then closes the menu, so the next press opens it.
    click_window(pid, (490, 178));
    click_window(pid, MENU_BUTTON);
    press_key(pid, Key::Esc);
    click_window(pid, MENU_BUTTON);
    assert_eq!(app.quit().code(), Some(0));
}

/// Save that fails (a folder is in the temporary file's place) leaves the app running and the
/// file alone, and Quit exits all the same.
#[test]
fn esc_menu_quits_even_when_saving_fails() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_save_fails");
    let seeded = "{\"money\":120}";
    std::fs::write(dir.join("save.json"), seeded).unwrap();
    std::fs::create_dir(dir.join("save.json.tmp")).unwrap();
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    press_key(app.child.id(), Key::Esc);
    click_window(app.child.id(), MENU_SAVE);
    app.assert_running();
    assert_eq!(app.quit().code(), Some(0));
    let after = std::fs::read_to_string(dir.join("save.json")).unwrap();
    assert_eq!(after, seeded);
}

/// Reset deletes his progress but not his settings, and starts the game again in the same process,
/// in the only area that is open to a new player.
#[test]
fn esc_menu_reset_starts_a_new_game() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_reset");
    seed_far_goal(&dir);
    let settings = "{\"show_path\":false}";
    std::fs::write(dir.join("settings.json"), settings).unwrap();
    // Far from the centre, where he would start with every area open.
    let properties = lock_all_but(&dir, &["ж.к. Стрелбище"]);
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    press_key(pid, Key::Esc);
    for at in [MENU_GEAR, RESET_ALL, RESET] {
        click_window(pid, at);
    }
    app.wait_for("player spawned");
    app.wait_opened();
    app.assert_running();
    assert_eq!(app.close().code(), Some(0));

    let text = std::fs::read_to_string(dir.join("save.json")).unwrap();
    assert_eq!(whole_save(&text).expect(&text).0, 0);
    assert_in_open_area(&dir, &properties);
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["goals"], 0);
    let after = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert_eq!(after, settings);
}

/// Cancel, Enter, a double click on "Reset all progress" and a press outside keep his progress, and
/// so does a reset that can't delete the save; the game goes on.
#[test]
fn esc_menu_keeps_progress_without_a_reset_that_works() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_no_reset");
    let (_, goal) = seed_far_goal(&dir);
    let save = dir.join("save.json");
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    // Its money and goal; the seeded file lacks the other fields until the game first saves.
    let kept = || {
        let text = std::fs::read_to_string(&save).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!((&json["money"], &json["goal"]), (&120.into(), &goal.into()));
        text
    };

    press_key(pid, Key::Esc);
    for at in [MENU_GEAR, RESET_ALL, RESET_CANCEL, RESET_ALL] {
        click_window(pid, at);
    }
    press_key(pid, Key::Enter);
    for at in [RESET_ALL, RESET_ALL, (100, 500)] {
        click_window(pid, at);
    }
    kept();

    press_key(pid, Key::Esc);
    for at in [MENU_GEAR, RESET_ALL] {
        click_window(pid, at);
    }
    // A folder in the save's place can't be deleted as a file.
    let aside = dir.join("aside.json");
    std::fs::rename(&save, &aside).unwrap();
    std::fs::create_dir(&save).unwrap();
    click_window(pid, RESET);
    app.wait_for("could not delete");
    std::fs::remove_dir(&save).unwrap();
    std::fs::rename(&aside, &save).unwrap();
    app.assert_running();
    let before = kept();
    // Back to the first page, where Save writes what the game still holds: he walked while the menu
    // was closed.
    for _ in 0..2 {
        press_key(pid, Key::Esc);
    }
    click_window(pid, MENU_SAVE);
    assert_ne!(kept(), before, "Save wrote nothing");
    assert_eq!(app.quit().code(), Some(0));
}

/// While the Esc menu is open he earns nothing and nothing is saved, though his client is only
/// seconds away; closing it lets him go on.
#[test]
fn esc_menu_pauses_earning_and_saving() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_pause");
    seed_order(&dir, 90.0);
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let read = || std::fs::read_to_string(dir.join("save.json")).ok();
    let money = |text: Option<String>| {
        let json: serde_json::Value = serde_json::from_str(&text?).ok()?;
        json["money"].as_u64()
    };
    press_key(app.child.id(), Key::Esc);
    let paused = read();
    let before = money(paused.clone()).expect("a save");
    let_it_run(20);
    assert_eq!(read(), paused, "saved with the menu open");

    press_key(app.child.id(), Key::Esc);
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    // None: the app may be replacing the file right now.
    while money(read()).is_none_or(|m| m == before) {
        app.assert_running();
        let waiting = std::time::Instant::now() < deadline;
        assert!(waiting, "no arrival after the menu closed");
        poll_again();
    }
}

/// A place in the app window, in logical client pixels.
type At = (i32, i32);

#[derive(Clone, Copy)]
enum Key {
    Esc,
    Enter,
    Backspace,
    Ctrl,
    A,
    Z,
    Minus,
}

/// What a hand does to the app window.
#[derive(Clone, Copy)]
enum Input {
    Move(At),
    Press(At),
    /// A move with the left button held.
    Drag(At),
    Release(At),
    KeyDown(Key),
    KeyUp(Key),
    /// A typed character.
    Char(char),
    /// The window's X.
    Close,
}

fn click(at: At) -> [Input; 3] {
    [Input::Move(at), Input::Press(at), Input::Release(at)]
}

fn click_window(pid: u32, at: At) {
    post_to_window(pid, &click(at));
}

fn press_key(pid: u32, key: Key) {
    post_to_window(pid, &[Input::KeyDown(key), Input::KeyUp(key)]);
}

fn type_chars(pid: u32, text: &str) {
    let inputs: Vec<_> = text.chars().map(Input::Char).collect();
    post_to_window(pid, &inputs);
}

/// Between two inputs. On Linux `wait_taken` already waits for the end of the frame that took one.
const PACE: Duration = Duration::from_millis(if cfg!(windows) { 200 } else { 20 });

/// Posts `inputs` to the app window of process `pid`, `PACE` apart and 300 ms more after the last. They
/// go to the window itself, so it never needs focus and may be on a hidden desktop.
#[allow(
    clippy::disallowed_methods,
    reason = "a pace for the strokes, as a hand has"
)]
fn post_to_window(pid: u32, inputs: &[Input]) {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let window = loop {
        if let Some(window) = AppWindow::find(pid) {
            break window;
        }
        let waiting = std::time::Instant::now() < deadline;
        assert!(waiting, "the app opened no window");
        poll_again();
    };
    for &input in inputs {
        window.post(input);
        // A slow start or frame must not put this one and the next in the same frame, where one
        // press can hide another.
        window.wait_taken();
        std::thread::sleep(PACE);
    }
    std::thread::sleep(Duration::from_millis(300));
}

/// The app window on this test's desktop, driven with window messages. Mouse positions are logical
/// pixels: this process is DPI unaware, so Windows scales them to the app's real ones.
#[cfg(windows)]
mod app_window {
    use std::ptr::{null, null_mut};

    use super::{Input, Key};

    type Handle = *mut std::ffi::c_void;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowExW(
            parent: Handle,
            after: Handle,
            class: *const u16,
            title: *const u16,
        ) -> Handle;
        fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
        fn PostMessageW(window: Handle, message: u32, w: usize, l: isize) -> i32;
        fn SendMessageTimeoutW(
            window: Handle,
            message: u32,
            w: usize,
            l: isize,
            flags: u32,
            timeout_ms: u32,
            result: *mut usize,
        ) -> isize;
    }

    pub struct AppWindow(Handle);

    impl AppWindow {
        pub fn find(pid: u32) -> Option<Self> {
            // The game and the editor have titles of their own.
            let class: Vec<u16> = "MINIQUADAPP\0".encode_utf16().collect();
            let mut window = null_mut();
            loop {
                // SAFETY: `class` is NUL-terminated and outlives the call; null means any.
                window = unsafe { FindWindowExW(null_mut(), window, class.as_ptr(), null()) };
                let mut owner = 0;
                // SAFETY: `owner` is a valid u32 to write to; a stale handle only fails the call.
                unsafe { GetWindowThreadProcessId(window, &mut owner) };
                if window.is_null() {
                    return None;
                }
                if owner == pid {
                    return Some(Self(window));
                }
            }
        }

        pub fn post(&self, input: Input) {
            let place = |(x, y): (i32, i32)| (y << 16) | x;
            // The virtual key, and the scan code, which miniquad reads.
            let key = |key: Key| {
                let (vk, scan) = match key {
                    Key::Esc => (0x1b, 0x01),
                    Key::Enter => (0x0d, 0x1c),
                    Key::Backspace => (0x08, 0x0e),
                    Key::Ctrl => (0x11, 0x1d),
                    Key::A => (0x41, 0x1e),
                    Key::Z => (0x5a, 0x2c),
                    Key::Minus => (0xbd, 0x0c),
                };
                (vk, 1 | (scan << 16))
            };
            let (message, (w, l)) = match input {
                Input::Move(at) => (0x200, (0, place(at))),
                Input::Press(at) => (0x201, (1, place(at))),
                Input::Drag(at) => (0x200, (1, place(at))),
                Input::Release(at) => (0x202, (0, place(at))),
                Input::KeyDown(k) => (0x100, key(k)),
                Input::KeyUp(k) => (0x101, key(k)),
                Input::Char(c) => (0x102, (c as usize, 1)),
                Input::Close => (0x10, (0, 0)),
            };
            // SAFETY: these mouse, key and close messages carry plain numbers, no pointers.
            let posted = unsafe { PostMessageW(self.0, message, w, l as isize) };
            assert!(posted != 0, "could not post to the app window");
        }

        /// Sends an empty message, which returns once the app takes its messages.
        pub fn wait_taken(&self) {
            // SAFETY: WM_NULL carries nothing, and a null result pointer is allowed.
            unsafe { SendMessageTimeoutW(self.0, 0, 0, 0, 0, 30_000, null_mut()) };
        }
    }
}

/// The app window on the X server of `DISPLAY`, driven with events sent straight to the app.
#[cfg(target_os = "linux")]
mod app_window {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use x11rb::connection::Connection;
    use x11rb::errors::ReplyError;
    use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
    use x11rb::protocol::xproto::*;
    use x11rb::protocol::{ErrorKind, Event};
    use x11rb::rust_connection::RustConnection;
    use x11rb::{CURRENT_TIME, NONE};

    use super::{At, Input, Key, poll_again};

    pub struct AppWindow {
        x: RustConnection,
        window: Window,
        /// This test's own window, never shown, which the app's answers go to.
        asker: Window,
    }

    fn keysym(c: char) -> Keysym {
        let code = u32::from(c);
        if code < 0x100 {
            code
        } else {
            0x0100_0000 | code
        }
    }

    impl AppWindow {
        pub fn find(pid: u32) -> Option<Self> {
            let (x, screen) = x11rb::connect(None).expect("an X server: use xvfb-run");
            let root = x.setup().roots[screen].root;
            let is_app = |window: Window| -> Result<bool, ReplyError> {
                let mask = ClientIdMask::LOCAL_CLIENT_PID;
                let spec = ClientIdSpec {
                    client: window,
                    mask,
                };
                let owner = x.res_query_client_ids(&[spec])?.reply()?;
                let shown = x.get_window_attributes(window)?.reply()?.map_state;
                Ok(shown == MapState::VIEWABLE && owner.ids.iter().any(|id| id.value == [pid]))
            };
            let windows = x.query_tree(root).unwrap().reply().unwrap().children;
            // A window that another app has just closed only fails the query.
            let window = windows.into_iter().find(|&w| is_app(w).unwrap_or(false))?;
            // So that its end is an event here.
            let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
            x.change_window_attributes(window, &watch).unwrap();
            let asker = x.generate_id().unwrap();
            let (class, look) = (WindowClass::INPUT_ONLY, CreateWindowAux::new());
            x.create_window(0, asker, root, 0, 0, 1, 1, 0, class, 0, &look)
                .unwrap();
            Some(Self { x, window, asker })
        }

        /// The key that types `symbol` without Shift; one that the layout lacks goes on a spare key.
        fn key_of(&self, symbol: Keysym) -> Keycode {
            // One test at a time, or two could take the same spare key.
            static LAYOUT: Mutex<()> = Mutex::new(());
            let _alone = LAYOUT.lock().unwrap();
            let (min, max) = (self.x.setup().min_keycode, self.x.setup().max_keycode);
            let layout = self.x.get_keyboard_mapping(min, max - min + 1).unwrap();
            let layout = layout.reply().unwrap();
            let symbols = layout.keysyms.chunks(layout.keysyms_per_keycode.into());
            let mut keys = (min..=max).zip(symbols);
            if let Some((key, _)) = keys.clone().find(|(_, symbols)| symbols[0] == symbol) {
                return key;
            }
            let spare = keys.find(|(_, symbols)| symbols.iter().all(|&s| s == NONE));
            let (key, _) = spare.expect("a spare key");
            // Without and with Shift: alone, a Latin capital would be typed as its small letter.
            let change = self.x.change_keyboard_mapping(1, key, 2, &[symbol; 2]);
            change.unwrap().check().unwrap();
            key
        }

        /// No event mask: it goes to the client that made the window.
        fn send(&self, event: impl Into<[u8; 32]>) {
            self.x
                .send_event(false, self.window, EventMask::NO_EVENT, event)
                .unwrap();
        }

        /// `detail` is the key or button.
        fn send_input(&self, response_type: u8, detail: u8, (x, y): At) {
            // Mouse events have the same layout.
            self.send(KeyPressEvent {
                response_type,
                detail,
                sequence: 0,
                time: CURRENT_TIME,
                root: NONE,
                event: self.window,
                child: NONE,
                root_x: 0,
                root_y: 0,
                event_x: x as i16,
                event_y: y as i16,
                state: KeyButMask::default(),
                same_screen: true,
            });
        }

        pub fn post(&self, input: Input) {
            let key = |response_type, symbol| {
                self.send_input(response_type, self.key_of(symbol), (0, 0));
            };
            let symbol = |key| match key {
                Key::Esc => 0xff1b,
                Key::Enter => 0xff0d,
                Key::Backspace => 0xff08,
                Key::Ctrl => 0xffe3,
                Key::A => keysym('a'),
                Key::Z => keysym('z'),
                Key::Minus => keysym('-'),
            };
            match input {
                Input::Move(at) | Input::Drag(at) => self.send_input(MOTION_NOTIFY_EVENT, 0, at),
                Input::Press(at) => self.send_input(BUTTON_PRESS_EVENT, 1, at),
                Input::Release(at) => self.send_input(BUTTON_RELEASE_EVENT, 1, at),
                Input::KeyDown(k) => key(KEY_PRESS_EVENT, symbol(k)),
                Input::KeyUp(k) => key(KEY_RELEASE_EVENT, symbol(k)),
                Input::Char(c) => {
                    key(KEY_PRESS_EVENT, keysym(c));
                    key(KEY_RELEASE_EVENT, keysym(c));
                }
                Input::Close => {
                    let atom = |name| {
                        let atom = self.x.intern_atom(false, name).unwrap();
                        atom.reply().unwrap().atom
                    };
                    let (kind, close) = (atom(b"WM_PROTOCOLS"), atom(b"WM_DELETE_WINDOW"));
                    let data = [close, CURRENT_TIME, 0, 0, 0];
                    self.send(ClientMessageEvent::new(32, self.window, kind, data));
                }
            }
        }

        /// Asks the app for the clipboard, which it always answers (here with a no), and waits for
        /// the answer. The first one can come from the middle of the frame that took the input, the
        /// second only after it.
        pub fn wait_taken(&self) {
            for _ in 0..2 {
                self.send(SelectionRequestEvent {
                    response_type: SELECTION_REQUEST_EVENT,
                    sequence: 0,
                    time: CURRENT_TIME,
                    owner: self.window,
                    requestor: self.asker,
                    selection: AtomEnum::PRIMARY.into(),
                    target: AtomEnum::STRING.into(),
                    property: NONE,
                });
                self.x.flush().unwrap();
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    match self.x.poll_for_event().unwrap() {
                        Some(Event::SelectionNotify(_)) => break,
                        // The input closed the app.
                        Some(Event::DestroyNotify(_)) => return,
                        Some(Event::Error(error)) => {
                            assert_eq!(error.error_kind, ErrorKind::Window, "{error:?}");
                            return;
                        }
                        Some(_) => {}
                        None => {
                            assert!(Instant::now() < deadline, "the app takes no input");
                            poll_again();
                        }
                    }
                }
            }
        }
    }
}

use app_window::AppWindow;

/// Lets the app's HTTPS downloads through `listener` (its `HTTPS_PROXY`), and on through this
/// process's own `HTTPS_PROXY` if it has one. Until this runs they wait in the backlog, so a smoke
/// run can't finish before the test has moved the mouse.
fn serve_proxy(listener: std::net::TcpListener) {
    use std::io::{Read, Write, copy};
    use std::net::TcpStream;

    let upstream = std::env::var("HTTPS_PROXY").ok();
    std::thread::spawn(move || {
        for app in listener.incoming() {
            let upstream = upstream.clone();
            std::thread::spawn(move || {
                let mut app = app.unwrap();
                // "CONNECT host:port HTTP/1.1" and headers, up to the blank line.
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    app.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                let head = String::from_utf8(head).unwrap();
                let mut server;
                if let Some(proxy) = &upstream {
                    let address = proxy.trim_start_matches("http://").trim_end_matches('/');
                    server = TcpStream::connect(address).unwrap();
                    server.write_all(head.as_bytes()).unwrap();
                } else {
                    server = TcpStream::connect(head.split(' ').nth(1).unwrap()).unwrap();
                    app.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                }
                let (mut from, mut to) = (app.try_clone().unwrap(), server.try_clone().unwrap());
                std::thread::spawn(move || copy(&mut from, &mut to));
                let _ = copy(&mut server, &mut app);
            });
        }
    });
}

/// With the mouse on the Follow icon, its tooltip is drawn just under the bar. The same shot has
/// Path off: no route to his client or edge marker.
#[test]
fn follow_tooltip_sits_under_the_bar_and_path_off_hides_the_guide() {
    if !window_tests_enabled() {
        return;
    }
    use osm_walker::style::{ACCENT, TEXT};

    // Only the save: the tiles come late, so that the mouse is there in time.
    let seeded = seeded_dir("follow_tooltip_order");
    seed_far_goal(&seeded);
    let dir = fresh_dir("follow_tooltip");
    std::fs::copy(seeded.join("save.json"), dir.join("save.json")).unwrap();
    std::fs::write(dir.join("settings.json"), "{\"show_path\":false}").unwrap();
    let screenshot = dir.join("screen.png");
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .current_dir(&dir)
        .env("OSM_WALKER_SMOKE_SCREENSHOT", &screenshot)
        .env("OSM_WALKER_SMOKE_UI", "panel")
        // No shops and no closed areas: their marks and signs have the colour of the route.
        .env("OSM_WALKER_SHOPS", dir.join("shops.json"))
        .env("OSM_WALKER_CONDITIONS", dir.join("conditions.json"))
        .env(
            "HTTPS_PROXY",
            format!("http://{}", proxy.local_addr().unwrap()),
        )
        .env_remove("NO_PROXY")
        .env_remove("OSM_WALKER_SMOKE_EARN")
        .env_remove("OSM_WALKER_SMOKE_SAVE_FAILED")
        .env_remove("OSM_WALKER_BENCH")
        .spawn()
        .unwrap();
    let moved = std::panic::catch_unwind(|| {
        post_to_window(child.id(), &[Input::Move((408, 36))]);
    });
    serve_proxy(proxy);
    let status = child.wait().unwrap();
    if let Err(panic) = moved {
        std::panic::resume_unwind(panic);
    }
    assert!(status.success(), "app exited with {status}");

    let bytes = std::fs::read(&screenshot).unwrap();
    let image = Image::from_file_with_format(&bytes, None).unwrap();
    // At least 56 wide around x 408, y 64..88; the bar ends at 60. Its rows above and below the word.
    for ys in [65..68, 84..87] {
        let dark = share_close(&image, 388..428, ys.clone(), TEXT, 8);
        assert!(dark >= 0.95, "only {dark} of y {ys:?} is the tooltip");
    }
    let gap = share_close(&image, 388..428, 61..63, TEXT, 8);
    assert!(gap < 0.1, "{gap} of the gap under the bar is tooltip");

    // The map clear of the chrome (bar and tooltip, shop tab, attribution) and of his face: the tab and
    // the face have the route's colour.
    let data = image.get_image_data();
    let scale = scale(&image);
    let logical = |real: usize| (real as f32 / scale) as i32;
    let route = {
        let real = (0..data.len())
            .filter(|&i| {
                let (x, y) = (logical(i % image.width()), logical(i / image.width()));
                (90..580).contains(&y)
                    && !(x >= 750 && (100..152).contains(&y))
                    && (x - 400).pow(2) + (y - 300).pow(2) >= 24 * 24
                    && close(&data[i], ACCENT, 8)
            })
            .count();
        real as f32 / scale.powi(2)
    };
    assert!(route < 20.0, "{route} route pixels with Path off");
}

/// The debug window in the real app: the Debug pill opens it, a page picked from the list is saved,
/// and Esc closes the list; a number field takes typed digits, Esc throws them away and Enter saves
/// them. Esc also cancels picking a point, and opens the menu only when the debug window has no use
/// for it.
#[cfg(debug_assertions)]
#[test]
fn debug_window_pages_and_number_field_keys() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("debug_window_keys");
    let config = dir.join("debug_config.json");
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let read = || std::fs::read_to_string(&config).ok();
    let snap = |text: &str| {
        let json: serde_json::Value = serde_json::from_str(text).unwrap();
        json["pathfind"]["snap_m"].as_f64()
    };
    let pid = app.child.id();

    // The Debug pill top right; opening is not a saved setting.
    click_window(pid, (766, 16));
    assert_eq!(read(), None, "opening the window wrote the config");
    // The pages, and the first and second of the list's rows.
    let (pages, graph, pathfind) = ((622, 120), (580, 156), (580, 184));
    click_window(pid, pages);
    assert_eq!(read(), None, "opening the list wrote the config");
    click_window(pid, pathfind);
    let text = read().expect("picking a page saves it");
    assert!(text.contains("\"page\": \"Pathfind\""), "{text}");
    assert_eq!(snap(&text), Some(25.0));

    // Right of the text in the Snap field: "Snap" then the 52 px field, on the "2 · Settings" row
    // (y 260..288).
    let field = (546, 274);
    click_window(pid, field);
    type_chars(pid, "7");
    press_key(pid, Key::Esc);
    assert_eq!(
        read().as_deref(),
        Some(text.as_str()),
        "Esc saved the field"
    );
    // Esc left the field: a stray digit now goes nowhere.
    type_chars(pid, "3");
    click_window(pid, (300, 300));
    assert_eq!(
        read().as_deref(),
        Some(text.as_str()),
        "typing with no focus saved"
    );

    click_window(pid, field);
    type_chars(pid, "7");
    press_key(pid, Key::Enter);
    assert_eq!(
        snap(&read().unwrap()),
        Some(257.0),
        "Enter did not save 25 + 7"
    );

    // Set start, then Esc: the pick is cancelled and no menu opens, so the pages work at once.
    let on_page = |page: &str| read().unwrap().contains(&format!("\"page\": \"{page}\""));
    click_window(pid, (490, 178));
    press_key(pid, Key::Esc);
    click_window(pid, pages);
    click_window(pid, graph);
    assert!(on_page("Graph"), "Esc opened the menu during a pick");
    // Esc closes the list and nothing else, so the next click opens it again.
    click_window(pid, pages);
    press_key(pid, Key::Esc);
    click_window(pid, pages);
    click_window(pid, pathfind);
    assert!(on_page("Pathfind"), "Esc did not only close the list");
    // With the pick gone Esc opens the menu: the next click only closes it.
    press_key(pid, Key::Esc);
    click_window(pid, pages);
    click_window(pid, graph);
    assert!(on_page("Pathfind"), "Esc did not cancel the pick");
    app.assert_running();
}

/// The shop from its tab to the backpack: he buys an item, takes it out and buys it again, which
/// sends him to the shop, and there gets it. The save has it at every step, and he pays once.
#[test]
fn he_buys_an_item_and_fetches_it_at_the_shop() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("shop_trip");
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    // On a street in Strelbishte, with the shop on a corner some 50 m on.
    write(
        "save.json",
        r#"{"money":120,"goals":0,"position":[42.6724338669399,23.296380043029785]}"#,
    );
    write(
        "shops.json",
        r#"{"1":{"position":[42.67201184264164,23.29649806022644],"sells":[0]}}"#,
    );
    write(
        "items.json",
        r#"{"0":{"name":"Map","price":50,"modifiers":[]}}"#,
    );
    let save = || read_json(&dir.join("save.json"));

    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    // The shop's tab, then the first price.
    click_window(pid, (778, 126));
    click_window(pid, (750, 88));
    let bought = save();
    assert_eq!(bought["cart"][0]["item"], 0, "{bought}");
    assert_eq!(bought["money"], 70, "{bought}");
    assert_eq!(bought["trip"], 1, "to the shop: {bought}");
    // The minus.
    click_window(pid, (690, 88));
    let refunded = save();
    assert_eq!(refunded["money"], 120, "{refunded}");
    assert!(refunded["trip"].is_null(), "{refunded}");

    click_window(pid, (750, 88));
    let sent = save();
    assert_eq!(sent["trip"], 1, "{sent}");

    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let mut now = sent;
    while now["owned"]["0"].is_null() && std::time::Instant::now() < deadline {
        poll_again();
        app.assert_running();
        now = save();
    }
    drop(app);
    let now = save();
    assert_eq!(now["owned"], serde_json::json!({"0": 1}), "{now}");
    assert_eq!(now["cart"], serde_json::json!([]), "{now}");
    assert!(now["trip"].is_null(), "{now}");
    assert_eq!(now["money"], 70, "{now}");
}

/// The orders page is open while he can pick one. A press on the second card, off its button, takes that order, and he goes
/// to its restaurant for it and on to the client.
#[test]
fn he_takes_an_order_and_fetches_it_at_the_restaurant() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("order_pick");
    let (_, client) = seed_order(&dir, 200.0);
    let path = dir.join("save.json");
    let mut seed = read_json(&path);
    let pickup = seed["order"]["order"]["pickup"].as_u64().unwrap();
    seed["goal"] = serde_json::Value::Null;
    seed["order"] = serde_json::json!({
        "stage": "choosing",
        "left": 10.0,
        "offers": [order_json(client, pickup), order_json(pickup, client), order_json(client, pickup)],
    });
    std::fs::write(&path, seed.to_string()).unwrap();

    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    // Pointing at a card ends the countdown.
    post_to_window(app.child.id(), &[Input::Move((600, 232))]);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !read_json(&path)["order"]["left"].is_null() {
        assert!(std::time::Instant::now() < deadline, "still timed");
        app.assert_running();
        poll_again();
    }
    assert_eq!(read_json(&path)["order"]["stage"], "choosing");
    click_window(app.child.id(), (600, 232));
    let taken = read_json(&path)["order"].clone();
    // The app may already have moved on, as the restaurant is where he stands.
    assert_ne!(taken["stage"], "choosing");
    assert_eq!(taken["order"]["client"], client, "{taken}");

    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let mut now = taken;
    while now["stage"] != "delivering" && std::time::Instant::now() < deadline {
        poll_again();
        app.assert_running();
        now = read_json(&path)["order"].clone();
    }
    assert_eq!(now["stage"], "delivering", "{now}");
    assert_eq!(now["order"]["client"], client, "{now}");
}

/// While he waits for orders he walks about on his own, at half speed.
#[test]
fn he_wanders_while_he_waits_for_orders() {
    if !window_tests_enabled() {
        return;
    }
    use osm_walker::walker::SPEED_MPS;

    let dir = seeded_dir("wander");
    let (start, _) = seed_order(&dir, 200.0);
    let path = dir.join("save.json");
    let mut seed = read_json(&path);
    seed["goal"] = serde_json::Value::Null;
    seed["order"] = serde_json::json!({ "stage": "waiting", "left": 60.0 });
    std::fs::write(&path, seed.to_string()).unwrap();

    let started = std::time::Instant::now();
    let app = App::start(&dir, &[]);
    app.wait_opened();
    let_it_run(2);
    assert_eq!(app.close().code(), Some(0));
    let walked_at_most = started.elapsed().as_secs_f64() * SPEED_MPS / 2.0;

    let now = read_json(&path);
    assert_eq!(now["order"]["stage"], "waiting", "{now}");
    let at = |i: usize| now["position"][i].as_f64().unwrap();
    let walked = metres(start, (at(0), at(1)));
    assert!(
        (0.1..=walked_at_most).contains(&walked),
        "{walked} m from where he started, at most {walked_at_most} m to walk"
    );
}

/// The middle of the price button of `sale_game`'s sign while the map stands where he starts.
const PRICE: (i32, i32) = (378, 546);
/// Half the width of the button.
const PRICE_HALF: i32 = 66;

/// A new game in Strelbishte with 60 €, a map that stays where it is, and ж.к. Гоце Делчев for sale
/// for 60 €; everything else is open. The save counts what he has bought.
fn sale_game(name: &str) -> PathBuf {
    use osm_walker::{areas::index_of, conditions};

    let dir = seeded_dir(name);
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write("settings.json", r#"{"camera":"free"}"#);
    write(
        "save.json",
        r#"{"money":60,"goals":0,"position":[42.6724338669399,23.296380043029785]}"#,
    );
    let mut properties = conditions::areas();
    let area = index_of("ж.к. Гоце Делчев").unwrap();
    properties.set_price(area, 60);
    properties.set_multiplier(area, 1.5);
    conditions::save(&dir.join("conditions.json"), &properties).unwrap();
    dir
}

/// The mouse pressed at `from`, moved to `to` and let go there.
fn drag(from: At, to: At) -> [Input; 4] {
    [
        Input::Move(from),
        Input::Press(from),
        Input::Drag(to),
        Input::Release(to),
    ]
}

fn drag_window(pid: u32, from: At, to: At) {
    post_to_window(pid, &drag(from, to));
}

/// The names of the areas he has bought, and his money.
fn bought_and_money(dir: &Path) -> (Vec<String>, u64) {
    let save = read_json(&dir.join("save.json"));
    let names = save["bought_areas"].as_array().cloned().unwrap_or_default();
    let names = names.iter().map(|name| name.as_str().unwrap().to_string());
    (names.collect(), save["money"].as_u64().unwrap())
}

/// A drag that begins on the price pans the map and buys nothing; a click buys the area, which is
/// saved at once, and it is still his after a restart.
#[test]
fn he_buys_an_area_on_its_sign_and_keeps_it() {
    if !window_tests_enabled() {
        return;
    }
    let dir = sale_game("area_buy");
    let app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    let edge = PRICE.0 + PRICE_HALF;
    drag_window(pid, (edge - 14, PRICE.1), (edge - 4, PRICE.1));
    assert_eq!(bought_and_money(&dir).0, [""; 0], "a drag bought it");

    // Only on the button if the drag has moved the map.
    click_window(pid, (edge + 5, PRICE.1));
    let (names, money) = bought_and_money(&dir);
    assert_eq!(names, ["ж.к. Гоце Делчев"]);
    assert_eq!(money, 0);
    assert_eq!(app.close().code(), Some(0));

    let app = App::start(&dir, &[]);
    app.wait_opened();
    let before = bought_and_money(&dir);
    click_window(app.child.id(), PRICE);
    assert_eq!(app.close().code(), Some(0));
    let after = bought_and_money(&dir);
    assert_eq!(after.0, ["ж.к. Гоце Делчев"]);
    assert_eq!(after.1, before.1, "paid twice");
}

/// Above the bar a sign has room only over it: the bar must not take the mouse on its way to the price.
#[test]
fn he_buys_an_area_on_a_sign_over_the_bar() {
    if !window_tests_enabled() {
        return;
    }
    let dir = sale_game("area_buy_bar");
    let app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    drag_window(pid, (700, 580), (572, 80));
    // The sign's top edge is at the mouse, which is in its middle.
    post_to_window(pid, &[Input::Move((250, 5)), Input::Move((250, 30))]);
    click_window(pid, (250, 73));
    assert_eq!(bought_and_money(&dir).0, ["ж.к. Гоце Делчев"]);
}

/// The open side panel takes the clicks on a price it covers.
#[test]
fn a_price_under_the_side_panel_cannot_be_pressed() {
    if !window_tests_enabled() {
        return;
    }
    let dir = sale_game("area_buy_covered");
    let app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    // The open panel, 276 wide, moves the map 138 to the left: this puts the price at x 690 then.
    let to = 690 + 138 - PRICE.0;
    drag_window(pid, (200, 400), (200 + to, 400));
    click_window(pid, (778, 126));
    click_window(pid, (690, PRICE.1));
    assert_eq!(
        bought_and_money(&dir).0,
        [""; 0],
        "bought through the panel"
    );

    // It was there: with the panel closed and the map moved back 200 the same price can be pressed.
    click_window(pid, (502, 126));
    drag_window(pid, (500, 400), (300, 400));
    click_window(pid, (690 + 138 - 200, PRICE.1));
    assert_eq!(bought_and_money(&dir).0, ["ж.к. Гоце Делчев"]);
}

/// The editor at work: Areas mode, a click on an area, a new condition, a number typed at
/// the text cursor, all saved at once to the conditions file and to no other.
#[test]
fn the_editor_saves_the_conditions_of_the_clicked_area() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("editor");
    let file = dir.join("conditions.json");
    let env = [("OSM_WALKER_CONDITIONS", file.to_str().unwrap())];
    let app = App::start_with(&["editor"], &dir, &env);
    app.wait_for("editor opened");
    let pid = app.child.id();
    let goals = || -> Vec<(String, Vec<u64>)> {
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Vec::new();
        };
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        let areas = json.as_object().unwrap().iter();
        let of = |area: &serde_json::Value| {
            let list = area["conditions"].as_array().unwrap().iter();
            list.map(|c| c["goals"].as_u64().unwrap()).collect()
        };
        areas.map(|(key, area)| (key.clone(), of(area))).collect()
    };
    let centre = |list: &[u64]| vec![("Център".to_string(), list.to_vec())];

    // The map's middle, then the panel's right part; the window is 1280x720, the panel 300 wide.
    let (map, add, field) = ((490, 360), (1130, 226), (1184, 226));
    click_window(pid, map);
    click_window(pid, add);
    assert!(goals().is_empty(), "edited in mode None");
    // The dropdown and its second row.
    click_window(pid, (1170, 26));
    click_window(pid, (1170, 90));
    click_window(pid, map);
    click_window(pid, add);
    assert_eq!(goals(), centre(&[0]), "a new condition starts at 0");

    // The new value is selected, so typing replaces it.
    type_chars(pid, "0");
    press_key(pid, Key::Enter);
    // Left of the 0, so typing 1 gives 10.
    click_window(pid, field);
    type_chars(pid, "1");
    press_key(pid, Key::Enter);
    assert_eq!(goals(), centre(&[10]));
    // Esc takes typing back; an area stays selected.
    click_window(pid, field);
    type_chars(pid, "7");
    press_key(pid, Key::Esc);
    assert_eq!(goals(), centre(&[10]));
    // "Add element" moved down by the first one; closing the window keeps what is typed.
    click_window(pid, (add.0, add.1 + 36));
    type_chars(pid, "20");
    assert!(app.close().success());
    assert_eq!(goals(), centre(&[10, 20]));

    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    files.sort();
    assert_eq!(files, ["cache", "conditions.json"]);

    // The remove button takes the only condition of an area away, and with it the area.
    std::fs::write(
        &file,
        r#"{"Център": {"conditions": [{"type": "goals_completed", "goals": 3}]}}"#,
    )
    .unwrap();
    let app = App::start_with(&["editor"], &dir, &env);
    app.wait_for("editor opened");
    let pid = app.child.id();
    click_window(pid, (1170, 26));
    click_window(pid, (1170, 90));
    click_window(pid, map);
    click_window(pid, (1246, 226));
    assert!(goals().is_empty());
    assert!(app.close().success());
}

/// The editor in Areas mode with a new conditions file, and that file.
fn editing_areas(name: &str) -> (App, PathBuf) {
    let dir = fresh_dir(name);
    let file = dir.join("conditions.json");
    let env = [("OSM_WALKER_CONDITIONS", file.to_str().unwrap())];
    let app = App::start_with(&["editor"], &dir, &env);
    app.wait_for("editor opened");
    click_window(app.child.id(), (1170, 26));
    click_window(app.child.id(), (1170, 90));
    (app, file)
}

fn read_json(file: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

/// Posts `inputs` with Ctrl held down.
fn with_ctrl(pid: u32, inputs: &[Input]) {
    let down = [Input::KeyDown(Key::Ctrl)];
    let up = [Input::KeyUp(Key::Ctrl)];
    post_to_window(pid, &[&down, inputs, &up].concat());
}

/// Ctrl+`key`.
fn press_ctrl(pid: u32, key: Key) {
    with_ctrl(pid, &[Input::KeyDown(key), Input::KeyUp(key)]);
}

/// The game's own file, which no test may change.
const PROPERTIES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/data/areas/properties.json"
);

/// Ctrl+A, a new condition and its value: every area in the file has it, and undo takes both back.
#[test]
fn the_editor_edits_all_areas_at_once() {
    if !window_tests_enabled() {
        return;
    }
    let ours = std::fs::read(PROPERTIES).unwrap();
    let (app, file) = editing_areas("editor_all");
    let pid = app.child.id();
    let assert_all = |goals: u64| {
        let json = read_json(&file);
        let areas = json.as_object().unwrap();
        assert_eq!(areas.len(), 312);
        let expected = serde_json::json!({
            "conditions": [{"type": "goals_completed", "goals": goals}]
        });
        assert!(areas.values().all(|area| *area == expected), "not {goals}");
    };
    press_ctrl(pid, Key::A);
    click_window(pid, (1130, 226));
    assert_all(0);
    type_chars(pid, "25");
    press_key(pid, Key::Enter);
    assert_all(25);
    press_ctrl(pid, Key::Z);
    assert_all(0);
    press_ctrl(pid, Key::Z);
    assert_eq!(read_json(&file), serde_json::json!({}));
    assert!(app.close().success());
    assert_eq!(std::fs::read(PROPERTIES).unwrap(), ours);
}

/// Ctrl+click on a second area, Merge, the split button of the child, and Ctrl+Z twice.
#[test]
fn the_editor_merges_splits_and_undoes() {
    if !window_tests_enabled() {
        return;
    }
    let ours = std::fs::read(PROPERTIES).unwrap();
    let (app, file) = editing_areas("editor_merge");
    let pid = app.child.id();
    let merged = serde_json::json!({"Център": {"children": ["кв. Бенковски"], "conditions": []}});
    let nothing = serde_json::json!({});
    click_window(pid, (490, 360));
    with_ctrl(pid, &click((598, 181)));
    click_window(pid, (1130, 342));
    assert_eq!(read_json(&file), merged);
    click_window(pid, (1246, 322));
    assert_eq!(read_json(&file), nothing);
    press_ctrl(pid, Key::Z);
    assert_eq!(read_json(&file), merged);
    press_ctrl(pid, Key::Z);
    assert_eq!(read_json(&file), nothing);
    assert!(app.close().success());
    assert_eq!(std::fs::read(PROPERTIES).unwrap(), ours);
}

/// Typing in the Name field renames the clicked area, and its reset button takes that back.
#[test]
fn the_editor_renames_an_area() {
    if !window_tests_enabled() {
        return;
    }
    let ours = std::fs::read(PROPERTIES).unwrap();
    let (app, file) = editing_areas("editor_rename");
    let pid = app.child.id();
    click_window(pid, (490, 360));
    click_window(pid, (1170, 78));
    press_ctrl(pid, Key::A);
    // Windows doesn't know Ctrl is down, so the A may be typed too.
    press_key(pid, Key::Backspace);
    type_chars(pid, "Сърцето");
    press_key(pid, Key::Enter);
    let renamed = |name| serde_json::json!({"Център": {"conditions": [], "name": name}});
    assert_eq!(read_json(&file), renamed("Сърцето"));
    // A drag out over the map selects the whole name.
    click_window(pid, (1170, 78));
    drag_window(pid, (1230, 78), (900, 300));
    type_chars(pid, "Ядро");
    press_key(pid, Key::Enter);
    assert_eq!(read_json(&file), renamed("Ядро"));
    click_window(pid, (1254, 78));
    assert_eq!(read_json(&file), serde_json::json!({}));
    assert!(app.close().success());
    assert_eq!(std::fs::read(PROPERTIES).unwrap(), ours);
}

/// The popup that adds an item to a shop: a search and Enter for one, a press for the other.
#[test]
fn the_editor_adds_items_to_a_shop_in_a_popup() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("editor_popup");
    let items = r#"{"1":{"name":"Map","price":5,"modifiers":[]},"2":{"name":"Bag","price":9,"modifiers":[]}}"#;
    std::fs::write(dir.join("items.json"), items).unwrap();
    let app = App::start_with(&["editor"], &dir, &[]);
    app.wait_for("editor opened");
    let pid = app.child.id();
    let sells = || {
        let shops = read_json(&dir.join("shops.json"));
        shops.as_object().unwrap().values().next().unwrap()["sells"].clone()
    };
    // Mode Shops, a new shop, and "Add element" in it.
    click_window(pid, (1170, 26));
    click_window(pid, (1170, 118));
    click_window(pid, (1130, 78));
    click_window(pid, (1130, 150));
    type_chars(pid, "ba");
    press_key(pid, Key::Enter);
    assert_eq!(sells(), serde_json::json!([2]));
    // The first row of what is left, in the middle of the 1280x720 window.
    click_window(pid, (1130, 186));
    click_window(pid, (640, 394));
    assert_eq!(sells(), serde_json::json!([2, 1]));
    assert!(app.close().success());
}

/// Mode Shops: a new shop is saved without a position, a drag of the map doesn't place it, and the
/// next click does.
#[test]
fn the_editor_places_a_new_shop_with_a_click() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("editor_shops");
    let app = App::start_with(&["editor"], &dir, &[]);
    app.wait_for("editor opened");
    let pid = app.child.id();
    let shop = || {
        let json = read_json(&dir.join("shops.json"));
        let shops = json.as_object().unwrap();
        assert_eq!(shops.len(), 1);
        shops.values().next().unwrap().clone()
    };
    click_window(pid, (1170, 26));
    click_window(pid, (1170, 118));
    click_window(pid, (1130, 78));
    assert_eq!(shop(), serde_json::json!({}));
    let [held @ .., release] = drag((490, 360), (590, 360));
    post_to_window(pid, &held);
    post_to_window(pid, &[release]);
    assert_eq!(shop(), serde_json::json!({}));
    // The place that was in the middle at the start.
    click_window(pid, (590, 360));
    let position = shop()["position"].clone();
    let is = |i: usize, degrees: f64| (position[i].as_f64().unwrap() - degrees).abs() < 0.001;
    assert!(is(0, 42.6977) && is(1, 23.3219), "{position}");
    // A second click changes nothing, and nothing else was written.
    click_window(pid, (400, 300));
    assert_eq!(shop()["position"], position);
    assert!(!dir.join("conditions.json").exists() && !dir.join("items.json").exists());
    assert!(app.close().success());
}

/// Clicks on the bar's icons save both settings: Follow toggles the camera, Path the route; clicks
/// on the rest of the bar, on the map or while the Esc menu is open save nothing.
#[test]
fn clicking_the_bar_icons_toggles_and_saves_them() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("settings_click");
    let settings = dir.join("settings.json");
    let mut app = App::start(&dir, &[]);
    app.wait_opened();
    let pid = app.child.id();
    let read = || std::fs::read_to_string(&settings).ok();

    let (follow, path) = ((408, 36), (448, 36));
    let saved = |camera: &str, show_path: bool| {
        format!("{{\n  \"camera\": \"{camera}\",\n  \"show_path\": {show_path}\n}}\n")
    };
    click_window(pid, (400, 300));
    assert_eq!(read(), None, "a map click wrote settings");
    click_window(pid, (300, 28));
    assert_eq!(read(), None, "a click on the goal wrote settings");
    click_window(pid, follow);
    assert_eq!(read(), Some(saved("free", true)));
    click_window(pid, path);
    assert_eq!(read(), Some(saved("free", false)));
    click_window(pid, follow);
    assert_eq!(read(), Some(saved("follow", false)));

    // With the Esc menu open a click outside it only closes it.
    press_key(pid, Key::Esc);
    click_window(pid, path);
    assert_eq!(read(), Some(saved("follow", false)), "clicked through");
    click_window(pid, path);
    assert_eq!(read(), Some(saved("follow", true)));
    app.assert_running();
}

/// After spawn a left drag on the map pans only with the camera Free, and no further than Sofia's
/// east end (z14 x 9269): the app runs on a fresh tile cache, strokes the map ~23 z14 tiles east,
/// and only a panned view requests tiles that far from the start (z14 x 9253; the walker, at 7 m/s
/// from within 1 km, can't reach them). Then more zoom steps out than there are end at zoom 12.
#[test]
fn a_drag_pans_within_sofia_only_with_the_camera_free() {
    if !window_tests_enabled() {
        return;
    }
    // The easternmost z14 column the app cached after the drags, and the furthest zoom out.
    let farthest_after_drags = |name: &str, settings: Option<&str>| {
        let dir = fresh_dir(name);
        if let Some(text) = settings {
            std::fs::write(dir.join("settings.json"), text).unwrap();
        }
        let mut app = App::start(&dir, &[]);
        app.wait_opened();
        // 600 px left per stroke at z15 (512 px per z14 tile), with the button held.
        let stroke = drag((700, 300), (100, 300));
        post_to_window(app.child.id(), &stroke.repeat(20));
        let_it_run(5);
        for _ in 0..20 {
            press_ctrl(app.child.id(), Key::Minus);
        }
        let_it_run(5);
        app.assert_running();
        drop(app);
        let numbers = |sub: &str| -> Vec<u32> {
            let entries = std::fs::read_dir(dir.join(sub)).unwrap();
            let number =
                |e: std::io::Result<std::fs::DirEntry>| e.ok()?.file_name().to_str()?.parse().ok();
            entries.filter_map(number).collect()
        };
        assert_eq!(numbers("cache/tiles").into_iter().min(), Some(12));
        numbers("cache/tiles/14").into_iter().max().unwrap()
    };
    let (free, follow) = std::thread::scope(|s| {
        let free = Some(r#"{"camera":"free"}"#);
        let free = s.spawn(move || farthest_after_drags("drag_free", free));
        let follow = farthest_after_drags("drag_follow", None);
        (free.join().unwrap(), follow)
    });
    assert!(
        free >= 9263,
        "a drag in Free did not pan: east-most z14 x {free}"
    );
    // The window reaches under 3 tiles past the camera at zoom 14, the preloaded margin included.
    assert!(
        free <= 9272,
        "a drag in Free left Sofia: east-most z14 x {free}"
    );
    assert!(
        follow < 9258,
        "a drag in Follow panned: east-most z14 x {follow}"
    );
}

#[test]
fn bench_mode_writes_stats_and_screenshots() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("bench");
    let stats_path = dir.join("bench.txt");
    // Bench runs in the working directory and never touches its save, though the player arrives.
    let save = || std::fs::read_to_string("save.json").ok();
    let save_before = save();

    let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .env("OSM_WALKER_BENCH", &stats_path)
        .env("OSM_WALKER_BENCH_FRAMES", "1")
        .env_remove("OSM_WALKER_BENCH_OVERLAY")
        .status()
        .unwrap();

    assert!(status.success(), "app exited with {status}");
    assert_eq!(save(), save_before, "bench mode wrote save.json");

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
        assert!(graph < 50.0, "{graph} graph overlay pixels at z{zoom}");
    }
    // The player walks off the spawn point the bench flies around, so his marker is not checked.
}

/// Pixels within a small distance of any debug graph overlay colour, the player marker left out.
/// Logical pixels, like `ground_pixels`.
fn graph_pixels(image: &Image) -> f32 {
    use osm_walker::style::{ACCENT, GRAPH_BRIDGE, GRAPH_GROUND, GRAPH_INCOMPLETE, GRAPH_TUNNEL};

    let colors = [GRAPH_GROUND, GRAPH_BRIDGE, GRAPH_TUNNEL, GRAPH_INCOMPLETE];
    area(image, |pixel| {
        // The player's ACCENT is near enough GRAPH_BRIDGE to count as it.
        !close(pixel, ACCENT, 20) && colors.iter().any(|&rgb| near(pixel, rgb))
    })
}

fn ground_pixels(image: &Image) -> f32 {
    area(image, |pixel| near(pixel, osm_walker::style::GRAPH_GROUND))
}

fn near(pixel: &[u8; 4], rgb: u32) -> bool {
    close(pixel, rgb, 40)
}

/// Every channel within `tolerance` of `rgb`.
fn close(pixel: &[u8; 4], rgb: u32, tolerance: u8) -> bool {
    let want = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    (0..3).all(|i| pixel[i].abs_diff(want[i]) <= tolerance)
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
        .env("OSM_WALKER_BENCH_FRAMES", "1")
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
    assert!(shown > 500.0, "only {shown} graph pixels at z16");
    let hidden = graph_pixels(&image("13"));
    assert!(hidden < 50.0, "{hidden} graph pixels at z13");
}

#[test]
fn a_downloaded_tile_builds_a_routable_cell() {
    use osm_walker::graph::StreetGraph;
    use osm_walker::route::MAX_SEARCH_NODES;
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
