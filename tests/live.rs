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

    // The view is centred on the player, whose marker is an accent blue dot (r7) in the middle.
    let player = player_pixels(&image, 6, 20);
    assert!(player >= 40, "only {player} player pixels at the centre");
}

/// Debug builds only: with `OSM_WALKER_SMOKE_UI` naming a page, the hand-drawn debug window is in
/// the smoke screenshot (macroquad's root_ui never was): its card fills the top right.
#[cfg(debug_assertions)]
#[test]
fn smoke_ui_shows_the_debug_window() {
    if !window_tests_enabled() {
        return;
    }
    let screenshot = fresh_dir("smoke_ui").join("screen.png");
    let status = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .env("OSM_WALKER_SMOKE_SCREENSHOT", &screenshot)
        .env("OSM_WALKER_SMOKE_UI", "graph")
        .env_remove("OSM_WALKER_BENCH")
        .status()
        .unwrap();
    assert!(status.success(), "app exited with {status}");

    let bytes = std::fs::read(&screenshot).unwrap();
    let image = Image::from_file_with_format(&bytes, None).unwrap();
    let w = image.width();
    let data = image.get_image_data();
    // The card's top padding, above its title row: the window spans x 488..788 from y 12.
    let band: Vec<_> = (14..22)
        .flat_map(|y| (500..770).map(move |x| y * w + x))
        .collect();
    let card = band
        .iter()
        .filter(|&&i| close(&data[i], osm_walker::style::SURFACE, 6))
        .count();
    assert!(
        card * 10 >= band.len() * 8,
        "only {card} of {} pixels are the card's white",
        band.len()
    );
}

/// Player marker pixels within `radius` px of the image centre, every channel within `tolerance`.
fn player_pixels(image: &Image, radius: i32, tolerance: u8) -> usize {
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
    count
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

    let (a, b) = (shoot("a.png"), shoot("b.png"));
    assert!(player_pixels(&a, 6, 20) >= 40 && player_pixels(&b, 6, 20) >= 40);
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

/// The game panel's `settings.json` and the player's `save.json` (in the working directory, all
/// builds) are read at start, a corrupt one falls back to defaults without a crash, an old settings
/// file with only `show_path` loads, and nothing is written while they stay unchanged. He may reach
/// a goal during a run, so the save may also be rewritten with 10 € more per arrival.
#[test]
fn settings_and_save_are_written_only_on_change() {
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
        // Long enough for the player to spawn and the panel to draw.
        std::thread::sleep(Duration::from_secs(15));
        let exited = child.try_wait().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(exited.is_none(), "app exited early with {exited:?}");
    };

    // Each run's seeded settings and save (None: no file), and the money the save starts with.
    for (name, settings, save, money) in [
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
    ] {
        let dir = fresh_dir(name);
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
            after.as_deref() == save || after.as_deref().is_some_and(|t| earned(t, money)),
            "{name}: save.json is {after:?}"
        );
    }
}

/// Whether `text` is the pretty save of `from` € plus 10 € for each of one or more arrivals.
fn earned(text: &str, from: u64) -> bool {
    let json: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    json["money"].as_u64().is_some_and(|m| {
        m > from && (m - from).is_multiple_of(10) && text == format!("{{\n  \"money\": {m}\n}}\n")
    })
}

/// The share of the pixels in `xs` by `ys` within `tolerance` of `rgb`.
fn share_close(
    image: &Image,
    xs: std::ops::Range<usize>,
    ys: std::ops::Range<usize>,
    rgb: u32,
    tolerance: u8,
) -> f32 {
    let (w, data) = (image.width(), image.get_image_data());
    let band: Vec<_> = ys
        .flat_map(|y| xs.clone().map(move |x| y * w + x))
        .collect();
    let near = band
        .iter()
        .filter(|&&i| close(&data[i], rgb, tolerance))
        .count();
    near as f32 / band.len() as f32
}

/// Smoke UI shots show the score pill top centre with the money in `save.json`, and never write
/// it; `OSM_WALKER_SMOKE_EARN=1` adds the arrival tint and the "+10 €" chip over the player. Plain
/// smoke mode neither reads nor writes the save.
#[test]
fn smoke_ui_shows_the_score_pill_and_never_writes_the_save() {
    if !window_tests_enabled() {
        return;
    }
    // One dir for every run, so they share its tile cache.
    let dir = fresh_dir("score_pill");
    let save = dir.join("save.json");
    let shot = |name: &str, env: &[(&str, &str)]| {
        let path = dir.join(name);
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
        let bytes = std::fs::read(&path).unwrap();
        Image::from_file_with_format(&bytes, None).unwrap()
    };
    use osm_walker::style::{ACCENT_STRONG, ACCENT_TINT, SURFACE};

    // (A) No save: "0 €" in the 68 wide pill at x 366..434, y 12..44; its top padding is white.
    let a = shot("a.png", &[("OSM_WALKER_SMOKE_UI", "panel")]);
    let white = share_close(&a, 374..426, 14..17, SURFACE, 16);
    assert!(white >= 0.8, "only {white} of the pill's top is white");
    assert!(!save.exists(), "a smoke UI shot wrote the save");

    // (B) 12345 € widens the pill to 87 (x 357..444); the arrival frozen at 0.6 s tints it, and
    // the chip over the player (centre 400, 300) is at y 237..261.
    let seeded = "{\"money\":12345}";
    std::fs::write(&save, seeded).unwrap();
    let b = shot(
        "b.png",
        &[
            ("OSM_WALKER_SMOKE_UI", "panel"),
            ("OSM_WALKER_SMOKE_EARN", "1"),
        ],
    );
    for xs in [359..362, 439..442] {
        let tint = share_close(&b, xs.clone(), 20..36, ACCENT_TINT, 12);
        assert!(tint >= 0.8, "only {tint} of x {xs:?} is the arrival tint");
    }
    let outside = share_close(&b, 350..354, 20..36, ACCENT_TINT, 12);
    assert!(outside < 0.2, "{outside} of x 350..354 is tinted");
    let strong = share_close(&b, 357..444, 12..44, ACCENT_STRONG, 40) * (87.0 * 32.0);
    assert!(
        strong >= 30.0,
        "only {strong} ACCENT_STRONG pixels in the pill"
    );
    let chip = share_close(&b, 380..420, 239..242, ACCENT_TINT, 12);
    assert!(chip >= 0.8, "only {chip} of the chip's top is its fill");
    assert_eq!(std::fs::read_to_string(&save).unwrap(), seeded);

    // (C) Plain smoke.
    shot("c.png", &[]);
    assert_eq!(std::fs::read_to_string(&save).unwrap(), seeded);
}

/// Normal mode reads the money in `save.json` and, when the player first reaches a goal, writes it
/// back pretty with exactly 10 € more.
#[test]
fn normal_mode_saves_ten_euros_per_goal_reached() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("save_earn");
    let save = dir.join("save.json");
    let seeded = "{\"money\":120}";
    std::fs::write(&save, seeded).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .current_dir(&dir)
        .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
        .env_remove("OSM_WALKER_BENCH")
        .spawn()
        .unwrap();
    // Spawn plus a walk to a random goal up to a few km away at 10 m/s.
    let deadline = std::time::Instant::now() + Duration::from_secs(600);
    let mut text = seeded.to_string();
    while text == seeded && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        if let Some(status) = child.try_wait().unwrap() {
            panic!("app exited early with {status}");
        }
        text = std::fs::read_to_string(&save).unwrap_or_default();
    }
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(
        text, "{\n  \"money\": 130\n}\n",
        "no arrival saved in time?"
    );
}

/// Posts a left click at client pixel `at` to the app window of process `pid` (on this test's
/// desktop, so it also works on a hidden one and never needs focus).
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
/// needs focus).
#[cfg(windows)]
fn post_to_window(pid: u32, messages: &[(u32, usize, i32)]) {
    let posts: String = messages
        .iter()
        .map(|(m, w, l)| {
            format!("[void][W]::PostMessage($h, {m}, [IntPtr]{w}, [IntPtr]{l})\nStart-Sleep -Milliseconds 200\n")
        })
        .collect();
    let script = format!(
        r#"Add-Type @'
using System; using System.Runtime.InteropServices;
public static class W {{
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static IntPtr Find(uint pid) {{
    IntPtr r = IntPtr.Zero;
    EnumWindows((h, l) => {{ uint p; GetWindowThreadProcessId(h, out p);
      var t = new System.Text.StringBuilder(64); GetWindowText(h, t, 64);
      if (p == pid && t.ToString() == "OSM Walker") {{ r = h; return false; }} return true; }}, IntPtr.Zero);
    return r;
  }}
}}
'@
$h = [W]::Find({pid})
if ($h -eq [IntPtr]::Zero) {{ exit 2 }}
{posts}Start-Sleep -Milliseconds 300
"#
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "could not post to the app window: {status}"
    );
}

/// The debug window in the real app: the Debug pill opens it, a tab switches the page and saves
/// it; a number field takes typed digits, Esc throws them away and Enter saves them.
#[cfg(all(windows, debug_assertions))]
#[test]
fn debug_window_tabs_and_number_field_keys() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("debug_window_keys");
    let config = dir.join("debug_config.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .current_dir(&dir)
        .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
        .env_remove("OSM_WALKER_BENCH")
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(8));
    let read = || std::fs::read_to_string(&config).ok();
    let snap = |text: &str| {
        let json: serde_json::Value = serde_json::from_str(text).unwrap();
        json["pathfind"]["snap_m"].as_f64()
    };
    let pid = child.id();

    let result = std::panic::catch_unwind(|| {
        // The Debug pill top right; opening is not a saved setting.
        click_window(pid, (766, 16));
        assert_eq!(read(), None, "opening the window wrote the config");
        // The Pathfind tab.
        click_window(pid, (638, 76));
        let text = read().expect("a tab click saves the page");
        assert!(text.contains("\"page\": \"Pathfind\""), "{text}");
        assert_eq!(snap(&text), Some(25.0));

        // The Snap field: "Snap" then the 52 px field, on the "2 · Settings" row (y 208..236).
        let field = (564, 222);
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
    });
    let exited = child.try_wait().unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(exited.is_none(), "app exited early with {exited:?}");
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

/// Clicks on the panel's last row (bottom left) save both settings: Free and Follow pick the
/// camera, Path toggles the route; clicks on the panel's text rows or on the map save nothing.
#[cfg(windows)]
#[test]
fn clicking_panel_controls_toggles_and_saves_them() {
    if !window_tests_enabled() {
        return;
    }
    let dir = fresh_dir("settings_click");
    let settings = dir.join("settings.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
        .current_dir(&dir)
        .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
        .env_remove("OSM_WALKER_BENCH")
        .spawn()
        .unwrap();
    // Long enough for the player to spawn and the panel to show.
    std::thread::sleep(Duration::from_secs(20));
    let read = || std::fs::read_to_string(&settings).ok();

    // The panel is bottom-anchored, so its last row (y 544..576 at 800x600) stays put whether it
    // shows a goal or not.
    let (free, path, follow) = ((118, 560), (220, 560), (57, 560));
    let saved = |camera: &str, show_path: bool| {
        format!("{{\n  \"camera\": \"{camera}\",\n  \"show_path\": {show_path}\n}}\n")
    };
    let result = std::panic::catch_unwind(|| {
        click_window(child.id(), (400, 300));
        assert_eq!(read(), None, "a map click wrote settings");
        click_window(child.id(), (40, 472));
        assert_eq!(read(), None, "a click on the goal text wrote settings");
        click_window(child.id(), free);
        assert_eq!(read(), Some(saved("free", true)));
        click_window(child.id(), path);
        assert_eq!(read(), Some(saved("free", false)));
        click_window(child.id(), follow);
        assert_eq!(read(), Some(saved("follow", false)));
    });
    let exited = child.try_wait().unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(exited.is_none(), "app exited early with {exited:?}");
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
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
        let mut child = Command::new(env!("CARGO_BIN_EXE_osm_walker"))
            .current_dir(&dir)
            .env_remove("OSM_WALKER_SMOKE_SCREENSHOT")
            .env_remove("OSM_WALKER_BENCH")
            .spawn()
            .unwrap();
        // Long enough for the player to spawn, so the drag is the after-spawn kind.
        std::thread::sleep(Duration::from_secs(20));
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
        let result = std::panic::catch_unwind(|| post_to_window(child.id(), &strokes));
        std::thread::sleep(Duration::from_secs(5));
        let exited = child.try_wait().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        assert!(exited.is_none(), "app exited early with {exited:?}");
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
        std::fs::read_dir(dir.join("cache/tiles/14"))
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u32>().ok())
            .max()
            .unwrap()
    };
    let free = farthest_after_drags("drag_free", Some(r#"{"camera":"free"}"#));
    assert!(
        free >= 9263,
        "a drag in Free did not pan: east-most z14 x {free}"
    );
    let follow = farthest_after_drags("drag_follow", None);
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
        assert!(graph < 50, "{graph} graph overlay pixels at z{zoom}");
    }
    // The player walks off the spawn point the bench flies around, so his marker is not checked.
}

/// Pixels within a small distance of any debug graph overlay colour, the player marker left out.
fn graph_pixels(image: &Image) -> usize {
    use osm_walker::style::{ACCENT, GRAPH_BRIDGE, GRAPH_GROUND, GRAPH_INCOMPLETE, GRAPH_TUNNEL};

    let colors = [GRAPH_GROUND, GRAPH_BRIDGE, GRAPH_TUNNEL, GRAPH_INCOMPLETE];
    image
        .get_image_data()
        .iter()
        // The player's ACCENT is near enough GRAPH_BRIDGE to count as it.
        .filter(|pixel| !close(pixel, ACCENT, 20))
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
