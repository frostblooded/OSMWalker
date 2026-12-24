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
    spawned: Receiver<()>,
}

impl App {
    fn start(dir: &Path, env: &[(&str, &str)]) -> App {
        let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
            .current_dir(dir)
            .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
            .env_remove("OSM_WALKER_BENCH")
            .env_remove("NO_PROXY")
            .envs(env.iter().copied())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stderr.take().unwrap()).lines();
        let (sender, spawned) = channel();
        std::thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                eprintln!("{line}");
                if line == "player spawned" {
                    let _ = sender.send(());
                }
            }
        });
        App { child, spawned }
    }

    /// Waits until the player has spawned and the panel and first map frames are drawn.
    fn wait_spawned(&self) {
        let spawned = self.spawned.recv_timeout(Duration::from_secs(60));
        spawned.expect("the player did not spawn");
        std::thread::sleep(Duration::from_secs(1));
    }

    fn assert_running(&mut self) {
        let exited = self.child.try_wait().unwrap();
        assert!(exited.is_none(), "app exited early with {exited:?}");
    }

    /// Closes the window as its X does and waits until the app has exited by itself.
    #[cfg(windows)]
    fn close(self) -> std::process::ExitStatus {
        post_to_window(self.child.id(), &[(0x10, 0, 0)]);
        self.wait_exit()
    }

    /// Presses Quit in the open Esc menu and waits until the app has exited by itself. The press
    /// alone quits, so there may be no window left to take a release.
    #[cfg(windows)]
    fn quit(self) -> std::process::ExitStatus {
        let at = (290 << 16) | 432;
        post_to_window(self.child.id(), &[(0x200, 0, at), (0x201, 1, at)]);
        self.wait_exit()
    }

    #[cfg(windows)]
    fn wait_exit(mut self) -> std::process::ExitStatus {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            let waiting = std::time::Instant::now() < deadline;
            assert!(waiting, "still running 10 s after it was closed");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs the app in `dir` until the player has spawned and 2 s more, then stops it.
fn run_in(dir: &Path) {
    let mut app = App::start(dir, &[]);
    app.wait_spawned();
    std::thread::sleep(Duration::from_secs(2));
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

    // The view is centred on the player, whose marker is an accent blue dot (r7) in the middle.
    let player = player_pixels(&image, 6.0, 20);
    assert!(player >= 40.0, "only {player} player pixels at the centre");
    // The goal's ring or edge marker; nothing else in plain smoke has its
    // colour. About 100 pixels, but the window edge can cut off most of a ring.
    let goal = area(&image, |pixel| close(pixel, osm_walker::style::TEXT, 8));
    assert!(goal >= 15.0, "only {goal} goal mark pixels");
}

/// Debug builds only: with `OSM_WALKER_SMOKE_UI` naming a page, the hand-drawn debug window is in
/// the smoke screenshot (macroquad's root_ui never was): its card fills the top right.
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
    // The card's top padding, above its title row: the window spans x 488..788 from y 12.
    let card = share_close(&image, 500..770, 14..22, osm_walker::style::SURFACE, 6);
    assert!(card >= 0.8, "only {card} of the card's top is white");
}

/// Player marker area within `radius` of the image centre, every channel within `tolerance`;
/// logical pixels.
fn player_pixels(image: &Image, radius: f32, tolerance: u8) -> f32 {
    let scale = scale(image);
    let radius = (radius * scale).round() as i32;
    let (w, h) = (image.width() as i32, image.height() as i32);
    let (cx, cy) = (w / 2, h / 2);
    let data = image.get_image_data();
    let mut count = 0;
    for y in (cy - radius).max(0)..=(cy + radius).min(h - 1) {
        for x in (cx - radius).max(0)..=(cx + radius).min(w - 1) {
            let pixel = &data[(y * w + x) as usize];
            if (x - cx).pow(2) + (y - cy).pow(2) <= radius * radius
                && close(pixel, osm_walker::style::ACCENT, tolerance)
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
    assert!(player_pixels(&a, 6.0, 20) >= 40.0 && player_pixels(&b, 6.0, 20) >= 40.0);
    assert!(
        a.get_image_data() != b.get_image_data(),
        "two runs spawned at the same spot"
    );
}

/// With no street node within the spawn radius, smoke and bench mode exit 1 and say why.
/// The tiles around the start are served from the cache as empty tiles.
#[test]
fn no_street_node_near_the_start_fails_smoke_and_bench() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("no_node");
    // Every z14 tile within 1 km of the start, and the rest of the start view.
    for x in 9251..=9255 {
        for y in 6037..=6040 {
            let tile = TileId { z: 14, x, y };
            let path = cache_path(&dir.join("cache/tiles"), tile);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, []).unwrap();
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
#[test]
fn app_keeps_running_in_normal_mode() {
    if !window_tests_enabled() {
        return;
    }
    let mut app = App::start(&seeded_dir("normal"), &[]);
    app.wait_spawned();
    std::thread::sleep(Duration::from_secs(5));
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
/// spawn writes the whole save with the money it had, and he may reach a goal during a run, which
/// adds 10 € per arrival.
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
                    after.as_deref().is_some_and(|t| earned(t, money)),
                    "{name}: save.json is {after:?}"
                );
            });
        }
    });
}

/// Whether `text` is a whole save of `from` € plus 10 € for each arrival, if any.
fn earned(text: &str, from: u64) -> bool {
    whole_save(text).is_some_and(|(money, _, _)| money >= from && (money - from).is_multiple_of(10))
}

/// The money, position (latitude, longitude) and goal in `text`, if it is a save as the app writes
/// it: pretty, with exactly these keys, and a goal that is a node or null.
fn whole_save(text: &str) -> Option<(u64, (f64, f64), Option<u64>)> {
    let json: serde_json::Value = serde_json::from_str(text).ok()?;
    let keys: Vec<_> = json.as_object()?.keys().collect();
    let [lat, lon] = json["position"].as_array()?.as_slice() else {
        return None;
    };
    let goal = json["goal"].as_u64();
    let whole = keys == ["goal", "money", "position"]
        && (goal.is_some() || json["goal"].is_null())
        && text.starts_with("{\n  \"goal\": ")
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

/// Smoke UI shots show the score pill top left with the money in `save.json`, and never write
/// it; `OSM_WALKER_SMOKE_EARN=1` adds the arrival tint and the "+10 €" chip over the player, and the
/// `menu` page the Esc menu over the dimmed window. Plain smoke mode neither reads nor writes the save.
#[test]
fn smoke_ui_shows_the_score_pill_and_never_writes_the_save() {
    if !window_tests_enabled() {
        return;
    }
    // Each run has its own dir, so they can run at once; `seeded` is its save, if any.
    let shot = |name: &str, seeded: Option<&str>, env: &[(&str, &str)]| {
        let dir = seeded_dir(&format!("score_pill_{name}"));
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

    // (A) No save: "0 €" in the 68 wide pill at x 12..80, y 12..44; its top padding is white.
    let white = share_close(&a, 20..72, 14..17, SURFACE, 16);
    assert!(white >= 0.8, "only {white} of the pill's top is white");
    // The goal card, 8 right of it: at least 72 wide, its top padding is white too.
    let goal = share_close(&a, 96..152, 14..17, SURFACE, 16);
    assert!(goal >= 0.8, "only {goal} of the goal card's top is white");
    // The controls card is 56 high: its top padding is white, the map above it is not.
    let card = share_close(&a, 24..248, 534..542, SURFACE, 4);
    assert!(card >= 0.95, "only {card} of the controls' top is white");
    let above = share_close(&a, 24..248, 492..522, SURFACE, 4);
    assert!(
        above < 0.9,
        "{above} of the map above the controls is white"
    );

    // (B) 12345 € widens the pill to 87 (x 12..99); the arrival frozen at 0.6 s tints it, and
    // the chip over the player (centre 400, 300) is at y 237..261.
    for xs in [14..17, 94..97] {
        let tint = share_close(&b, xs.clone(), 20..36, ACCENT_TINT, 12);
        assert!(tint >= 0.8, "only {tint} of x {xs:?} is the arrival tint");
    }
    let outside = share_close(&b, 101..105, 20..36, ACCENT_TINT, 12);
    assert!(outside < 0.2, "{outside} of x 101..105 is tinted");
    let strong = share_close(&b, 12..99, 12..44, ACCENT_STRONG, 40) * (87.0 * 32.0);
    assert!(
        strong >= 30.0,
        "only {strong} ACCENT_STRONG pixels in the pill"
    );
    let chip = share_close(&b, 380..420, 239..242, ACCENT_TINT, 12);
    assert!(chip >= 0.8, "only {chip} of the chip's top is its fill");

    // The Esc menu: the card's white top padding, Save's fill left of its label, and white dimmed
    // to 65% in the controls card's top padding.
    let card = share_close(&menu, 340..460, 266..274, SURFACE, 4);
    assert!(card >= 0.95, "only {card} of the menu's top is white");
    let save = share_close(&menu, 341..350, 280..300, ACCENT, 4);
    assert!(save >= 0.95, "only {save} of Save's left end is its fill");
    let dimmed = share_close(&menu, 24..248, 534..542, 0xa6a6a6, 4);
    assert!(
        dimmed >= 0.95,
        "only {dimmed} of the controls' top is dimmed"
    );
}

/// Normal mode reads the money in `save.json` and, when the player first reaches a goal, writes the
/// whole save with exactly 10 € more.
#[test]
fn normal_mode_saves_ten_euros_per_goal_reached() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("save_earn");
    let save = dir.join("save.json");
    let seeded = "{\"money\":120}";
    std::fs::write(&save, seeded).unwrap();
    let mut app = App::start(&dir, &[("OSM_WALKER_NEAR_GOAL", "1")]);
    // Spawn plus a walk to a goal within 50 m (a few times that by road) at 10 m/s.
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let money = |text: &str| whole_save(text).map(|(money, _, _)| money);
    let mut text = seeded.to_string();
    // The spawn already writes the whole save, with the 120 € it had.
    while money(&text).is_none_or(|m| m == 120) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        app.assert_running();
        // The app may be replacing the file right now.
        text = std::fs::read_to_string(&save).unwrap_or(text);
    }
    drop(app);
    assert_eq!(money(&text), Some(130), "no arrival saved in time? {text}");
}

/// Writes a save of 120 € to `dir` that starts him in central Sofia with a goal 500 m or more away:
/// 50 s of walking at least, so no arrival in a short test. Returns his place and the goal.
#[cfg(windows)]
fn seed_far_goal(dir: &Path) -> ((f64, f64), u64) {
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
    let mut part: Vec<_> = walker::largest_part(&graph, &near).into_iter().collect();
    let from = |n: &u64| distance_m(centre, node_world(*n));
    part.sort_by(|a, b| from(a).total_cmp(&from(b)));
    let at = node_world(part[0]);
    let goal = *part
        .iter()
        .find(|&&n| distance_m(at, node_world(n)) >= 500.0)
        .expect("a goal 500 m away");

    let at = world_lat_lon(at);
    let seed = serde_json::json!({ "money": 120, "position": [at.0, at.1], "goal": goal });
    std::fs::write(dir.join("save.json"), seed.to_string()).unwrap();
    (at, goal)
}

/// Metres between two saved positions.
#[cfg(windows)]
fn metres((a, b): (f64, f64), (c, d): (f64, f64)) -> f64 {
    use osm_walker::world_fraction;
    osm_walker::graph::distance_m(world_fraction(a, b), world_fraction(c, d))
}

/// Closing the window saves the money, the player's place and his goal, and the next start goes on
/// from there: twice in a row he keeps the goal and only walks on from where he was.
#[cfg(windows)]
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
        app.wait_spawned();
        std::thread::sleep(Duration::from_secs(2));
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

/// Leaving before the player has spawned, by closing the window or with the Esc menu's Quit, keeps
/// the save as it was, byte for byte; so does the menu's Save.
#[cfg(windows)]
#[test]
fn closing_before_the_spawn_keeps_the_save() {
    if !window_tests_enabled() {
        return;
    }
    // Takes connections and never answers, so no tile arrives and he can't spawn.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = &format!("http://{}", silent.local_addr().unwrap());
    let leave = |name: &str, by_menu: bool| {
        let dir = fresh_dir(name);
        let save = dir.join("save.json");
        let seeded = "{\"money\":120,\"position\":[42.6977,23.3219],\"goal\":null}";
        std::fs::write(&save, seeded).unwrap();
        let mut app = App::start(&dir, &[("HTTPS_PROXY", proxy)]);
        // Time for the first frames.
        std::thread::sleep(Duration::from_secs(2));
        app.assert_running();
        assert!(app.spawned.try_recv().is_err(), "he spawned with no tiles");
        let status = if by_menu {
            press_key(app.child.id(), ESC.0, ESC.1);
            click_window(app.child.id(), MENU_SAVE);
            app.assert_running();
            app.quit()
        } else {
            app.close()
        };
        assert_eq!(status.code(), Some(0), "{name}");
        assert_eq!(std::fs::read_to_string(&save).unwrap(), seeded, "{name}");
    };
    std::thread::scope(|s| {
        s.spawn(|| leave("save_close_early", false));
        leave("save_quit_early", true);
    });
}

/// Esc's and Enter's virtual key and scan code.
#[cfg(windows)]
const ESC: (usize, i32) = (0x1b, 0x01);
#[cfg(windows)]
const ENTER: (usize, i32) = (0x0d, 0x1c);
/// The Esc menu's Save button (Quit is in `App::quit`): the card is centred in the window.
#[cfg(windows)]
const MENU_SAVE: (i32, i32) = (367, 290);

/// The Esc menu: Save writes the whole save and the app goes on, with the player standing still
/// until Esc closes the menu; Enter saves too; Quit exits with a whole save.
#[cfg(windows)]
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
    app.wait_spawned();
    let pid = app.child.id();
    std::thread::sleep(Duration::from_secs(1));

    press_key(pid, ESC.0, ESC.1);
    click_window(pid, MENU_SAVE);
    let first = read();
    let walked = metres(start, place(&first));
    assert!(walked >= 1.0, "Save kept his place of {walked} m ago");
    std::thread::sleep(Duration::from_secs(1));
    click_window(pid, MENU_SAVE);
    assert_eq!(read(), first, "he walked with the menu open");

    press_key(pid, ESC.0, ESC.1);
    std::thread::sleep(Duration::from_secs(1));
    press_key(pid, ESC.0, ESC.1);
    press_key(pid, ENTER.0, ENTER.1);
    let second = read();
    let walked = metres(place(&first), place(&second));
    assert!(walked >= 1.0, "{walked} m walked with the menu closed");
    app.assert_running();
    assert_eq!(app.quit().code(), Some(0));
    assert_eq!(read(), second, "he walked with the menu open");
}

/// Save that fails (a folder is in the temporary file's place) leaves the app running and the
/// file alone, and Quit exits all the same.
#[cfg(windows)]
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
    app.wait_spawned();
    press_key(app.child.id(), ESC.0, ESC.1);
    click_window(app.child.id(), MENU_SAVE);
    app.assert_running();
    assert_eq!(app.quit().code(), Some(0));
    let after = std::fs::read_to_string(dir.join("save.json")).unwrap();
    assert_eq!(after, seeded);
}

/// While the Esc menu is open he earns nothing and nothing is saved, though his goals are only
/// seconds away; closing it lets him go on.
#[cfg(windows)]
#[test]
fn esc_menu_pauses_earning_and_saving() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("menu_pause");
    let mut app = App::start(&dir, &[("OSM_WALKER_NEAR_GOAL", "1")]);
    app.wait_spawned();
    let read = || std::fs::read_to_string(dir.join("save.json")).ok();
    let money = |text: Option<String>| Some(whole_save(&text?)?.0);
    press_key(app.child.id(), ESC.0, ESC.1);
    let paused = read();
    let before = money(paused.clone()).expect("the spawn saves");
    std::thread::sleep(Duration::from_secs(20));
    assert_eq!(read(), paused, "saved with the menu open");

    press_key(app.child.id(), ESC.0, ESC.1);
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    // None: the app may be replacing the file right now.
    while money(read()).is_none_or(|m| m == before) {
        app.assert_running();
        let waiting = std::time::Instant::now() < deadline;
        assert!(waiting, "no arrival after the menu closed");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Posts a left click at client pixel `at` (logical) to the app window of process `pid` (on this
/// test's desktop, so it also works on a hidden one and never needs focus).
#[cfg(windows)]
fn click_window(pid: u32, at: (i32, i32)) {
    let l = (at.1 << 16) | at.0;
    post_to_window(pid, &[(0x200, 0, l), (0x201, 1, l), (0x202, 0, l)]);
}

/// Posts a key press (`vk` virtual key, `scan` scan code, which miniquad reads) to the app window.
#[cfg(windows)]
fn press_key(pid: u32, vk: usize, scan: i32) {
    let l = 1 | (scan << 16);
    post_to_window(pid, &[(0x100, vk, l), (0x101, vk, l)]);
}

/// Posts typed characters (WM_CHAR) to the app window.
#[cfg(windows)]
fn type_chars(pid: u32, text: &str) {
    let messages: Vec<_> = text.chars().map(|c| (0x102, c as usize, 1)).collect();
    post_to_window(pid, &messages);
}

/// Posts window messages `(msg, wparam, lparam)` to the app window of process `pid`, 200 ms apart
/// and 500 ms after the last (on this test's desktop, so it also works on a hidden one and never
/// needs focus). Mouse positions are logical pixels: this process is DPI unaware, so Windows
/// scales them to the app's real ones.
#[cfg(windows)]
fn post_to_window(pid: u32, messages: &[(u32, usize, i32)]) {
    use std::ptr::{null, null_mut};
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

    let title: Vec<u16> = "OSM Walker\0".encode_utf16().collect();
    let find = || {
        let mut window = null_mut();
        loop {
            // SAFETY: `title` is NUL-terminated and outlives the call; null means any.
            window = unsafe { FindWindowExW(null_mut(), window, null(), title.as_ptr()) };
            let mut owner = 0;
            // SAFETY: `owner` is a valid u32 to write to; a stale handle only fails the call.
            unsafe { GetWindowThreadProcessId(window, &mut owner) };
            if window.is_null() || owner == pid {
                return window;
            }
        }
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut window = find();
    while window.is_null() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        window = find();
    }
    assert!(!window.is_null(), "the app opened no window");
    for &(message, w, l) in messages {
        // SAFETY: these mouse, key and close messages carry plain numbers, no pointers.
        let posted = unsafe { PostMessageW(window, message, w, l as isize) };
        assert!(posted != 0, "could not post to the app window");
        // An empty message, which returns once the app takes its messages: a slow start or frame
        // must not put this one and the next in the same frame, where one press can hide another.
        // SAFETY: WM_NULL carries nothing, and a null result pointer is allowed.
        unsafe { SendMessageTimeoutW(window, 0, 0, 0, 0, 30_000, null_mut()) };
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_millis(300));
}

/// Lets the app's HTTPS downloads through `listener` (its `HTTPS_PROXY`). Until this runs they
/// wait in the backlog, so a smoke run can't finish before the test has moved the mouse.
#[cfg(windows)]
fn serve_proxy(listener: std::net::TcpListener) {
    use std::io::{Read, Write, copy};
    use std::net::TcpStream;

    std::thread::spawn(move || {
        for app in listener.incoming() {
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
                let mut server = TcpStream::connect(head.split(' ').nth(1).unwrap()).unwrap();
                app.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                let (mut from, mut to) = (app.try_clone().unwrap(), server.try_clone().unwrap());
                std::thread::spawn(move || copy(&mut from, &mut to));
                let _ = copy(&mut server, &mut app);
            });
        }
    });
}

/// With the mouse on the camera control, its "Camera" tooltip is drawn just above the controls
/// card. The same shot has Path off: no route, goal ring or edge marker.
#[cfg(windows)]
#[test]
fn camera_tooltip_sits_above_the_controls_and_path_off_hides_the_guide() {
    if !window_tests_enabled() {
        return;
    }
    use osm_walker::style::{ACCENT, TEXT};

    let dir = fresh_dir("camera_tooltip");
    std::fs::write(dir.join("settings.json"), "{\"show_path\":false}").unwrap();
    let screenshot = dir.join("screen.png");
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .current_dir(&dir)
        .env("OSM_WALKER_SMOKE_SCREENSHOT", &screenshot)
        .env("OSM_WALKER_SMOKE_UI", "panel")
        .env(
            "HTTPS_PROXY",
            format!("http://{}", proxy.local_addr().unwrap()),
        )
        .env_remove("NO_PROXY")
        .env_remove("OSM_WALKER_SMOKE_EARN")
        .env_remove("OSM_WALKER_BENCH")
        .spawn()
        .unwrap();
    let moved = std::panic::catch_unwind(|| {
        post_to_window(child.id(), &[(0x200, 0, (560 << 16) | 88)]);
    });
    serve_proxy(proxy);
    let status = child.wait().unwrap();
    if let Err(panic) = moved {
        std::panic::resume_unwind(panic);
    }
    assert!(status.success(), "app exited with {status}");

    let bytes = std::fs::read(&screenshot).unwrap();
    let image = Image::from_file_with_format(&bytes, None).unwrap();
    // 62 wide around x 88, y 504..528; the card starts at 532. Its rows above and below the word.
    for ys in [505..508, 524..527] {
        let dark = share_close(&image, 63..113, ys.clone(), TEXT, 8);
        assert!(dark >= 0.95, "only {dark} of y {ys:?} is the tooltip");
    }
    let gap = share_close(&image, 63..113, 529..531, TEXT, 8);
    assert!(gap < 0.1, "{gap} of the gap over the card is tooltip");

    // The map clear of the chrome (top row, controls and tooltip, attribution).
    let on_map = |x: i32, y: i32| (45..500).contains(&y) || x >= 270 && (45..580).contains(&y);
    let data = image.get_image_data();
    let scale = scale(&image);
    let logical = |real: usize| (real as f32 / scale) as i32;
    let count = |rgb, off_player: i32| {
        let real = (0..data.len())
            .filter(|&i| {
                let (x, y) = (logical(i % image.width()), logical(i / image.width()));
                on_map(x, y)
                    && (x - 400).pow(2) + (y - 300).pow(2) >= off_player.pow(2)
                    && close(&data[i], rgb, 8)
            })
            .count();
        real as f32 / scale.powi(2)
    };
    let (goal, route) = (count(TEXT, 0), count(ACCENT, 24));
    assert!(goal < 10.0, "{goal} goal mark pixels with Path off");
    assert!(route < 20.0, "{route} route pixels with Path off");
}

/// The debug window in the real app: the Debug pill opens it, a tab switches the page and saves
/// it; a number field takes typed digits, Esc throws them away and Enter saves them. Esc also
/// cancels picking a point, and opens the menu only when the debug window has no use for it.
#[cfg(all(windows, debug_assertions))]
#[test]
fn debug_window_tabs_and_number_field_keys() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("debug_window_keys");
    let config = dir.join("debug_config.json");
    let mut app = App::start(&dir, &[]);
    app.wait_spawned();
    let read = || std::fs::read_to_string(&config).ok();
    let snap = |text: &str| {
        let json: serde_json::Value = serde_json::from_str(text).unwrap();
        json["pathfind"]["snap_m"].as_f64()
    };
    let pid = app.child.id();

    // The Debug pill top right; opening is not a saved setting.
    click_window(pid, (766, 16));
    assert_eq!(read(), None, "opening the window wrote the config");
    // The Pathfind tab.
    click_window(pid, (638, 76));
    let text = read().expect("a tab click saves the page");
    assert!(text.contains("\"page\": \"Pathfind\""), "{text}");
    assert_eq!(snap(&text), Some(25.0));

    // The Snap field: "Snap" then the 52 px field, on the "2 · Settings" row (y 220..248).
    let field = (564, 234);
    click_window(pid, field);
    type_chars(pid, "7");
    press_key(pid, 0x1b, 0x01);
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
    press_key(pid, 0x0d, 0x1c);
    assert_eq!(
        snap(&read().unwrap()),
        Some(257.0),
        "Enter did not save 25 + 7"
    );

    // Set start, then Esc: the pick is cancelled and no menu opens, so the Graph tab works at once.
    let on_page = |page: &str| read().unwrap().contains(&format!("\"page\": \"{page}\""));
    let (graph_tab, pathfind_tab) = ((546, 76), (638, 76));
    click_window(pid, (530, 138));
    press_key(pid, ESC.0, ESC.1);
    click_window(pid, graph_tab);
    assert!(on_page("Graph"), "Esc opened the menu during a pick");
    click_window(pid, pathfind_tab);
    assert!(on_page("Pathfind"));
    // With the pick gone Esc opens the menu: the next click on a tab only closes it.
    press_key(pid, ESC.0, ESC.1);
    click_window(pid, graph_tab);
    assert!(on_page("Pathfind"), "Esc did not cancel the pick");
    app.assert_running();
}

/// Clicks on the controls card (bottom left) save both settings: Free and Follow pick the camera,
/// Path toggles the route; clicks on the goal card, on the map or while the Esc menu is open save
/// nothing.
#[cfg(windows)]
#[test]
fn clicking_panel_controls_toggles_and_saves_them() {
    if !window_tests_enabled() {
        return;
    }
    let dir = seeded_dir("settings_click");
    let settings = dir.join("settings.json");
    let mut app = App::start(&dir, &[]);
    app.wait_spawned();
    let pid = app.child.id();
    let read = || std::fs::read_to_string(&settings).ok();

    // The card is bottom-anchored, so its row is y 544..576 of 600 logical pixels.
    let (free, path, follow) = ((118, 560), (220, 560), (57, 560));
    let saved = |camera: &str, show_path: bool| {
        format!("{{\n  \"camera\": \"{camera}\",\n  \"show_path\": {show_path}\n}}\n")
    };
    click_window(pid, (400, 300));
    assert_eq!(read(), None, "a map click wrote settings");
    click_window(pid, (130, 28));
    assert_eq!(read(), None, "a click on the goal card wrote settings");
    click_window(pid, free);
    assert_eq!(read(), Some(saved("free", true)));
    click_window(pid, path);
    assert_eq!(read(), Some(saved("free", false)));
    click_window(pid, follow);
    assert_eq!(read(), Some(saved("follow", false)));

    // With the Esc menu open a click outside it only closes it.
    press_key(pid, ESC.0, ESC.1);
    click_window(pid, path);
    assert_eq!(read(), Some(saved("follow", false)), "clicked through");
    click_window(pid, path);
    assert_eq!(read(), Some(saved("follow", true)));
    app.assert_running();
}

/// After spawn a left drag on the map pans only with the camera Free: the app runs on a fresh tile
/// cache, strokes the map ~14 z14 tiles east, and only a panned view requests tiles that far from
/// the start (z14 x 9253; the walker, at 10 m/s from within 1 km, can't reach them).
#[cfg(windows)]
#[test]
fn a_drag_pans_after_spawn_only_with_the_camera_free() {
    if !window_tests_enabled() {
        return;
    }
    // The easternmost z14 column the app cached after the drags.
    let farthest_after_drags = |name: &str, settings: Option<&str>| {
        let dir = fresh_dir(name);
        if let Some(text) = settings {
            std::fs::write(dir.join("settings.json"), text).unwrap();
        }
        let mut app = App::start(&dir, &[]);
        // So the drag is the after-spawn kind.
        app.wait_spawned();
        let (from, to) = (700 | (300 << 16), 100 | (300 << 16));
        // 600 px left per stroke at z15 (512 px per z14 tile), with the button held (MK_LBUTTON).
        let strokes: Vec<_> = (0..12)
            .flat_map(|_| {
                [
                    (0x200, 0, from),
                    (0x201, 1, from),
                    (0x200, 1, to),
                    (0x202, 0, to),
                ]
            })
            .collect();
        post_to_window(app.child.id(), &strokes);
        std::thread::sleep(Duration::from_secs(5));
        app.assert_running();
        drop(app);
        std::fs::read_dir(dir.join("cache/tiles/14"))
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
            .max()
            .unwrap()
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
