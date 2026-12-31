//! The game: the window loop, its input, and the order in which a frame is drawn. The modes that
//! environment variables start (smoke, bench) are at the constants that name them.

mod area_edits;
mod area_map;
mod art;
mod bench;
mod budget;
#[cfg(debug_assertions)]
mod debug_ui;
mod editor;
mod editor_panel;
mod face;
mod game_panel;
#[cfg(debug_assertions)]
mod graph_overlay;
mod label_draw;
mod loading;
mod locked;
mod menu;
mod order_card;
mod pixel;
mod render;
mod shop_card;
mod shop_review;
mod side_panel;
mod sign;
mod spawn;
mod text_field;
#[cfg(debug_assertions)]
mod tile_overlay;
mod ui;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

use art::Picture;
use face::{Emotion, Mood, Pose};
use game_panel::Arrived;
use loading::Loading;
use locked::Locked;
use macroquad::prelude::*;
use menu::Menu;
use order_card::OrderCard;
use osm_walker::areas;
use osm_walker::conditions::{self, Locks};
use osm_walker::fetch::TileFetcher;
use osm_walker::gameplay;
use osm_walker::graph::{StreetGraph, distance_m, node_world};
#[cfg(debug_assertions)]
use osm_walker::hover::hit_test;
use osm_walker::items::{self, Items};
use osm_walker::labels::{self, Placed};
use osm_walker::orders::{self, Order, Orders, Stage};
use osm_walker::pathfind::CellState;
use osm_walker::places::{self, PlaceKind, Places};
use osm_walker::pois;
use osm_walker::route;
use osm_walker::save;
use osm_walker::style;
use osm_walker::walker::{self, Arrival, Trip, Walker};
use osm_walker::{MAX_TILE_ZOOM, TileId, View, world_fraction};
use render::{ReadyTile, TileTransform};
use shop_card::{Shop, ShopCard};
use side_panel::{Page, SidePanel};
use sign::Signs;
use spawn::Spawn;

/// Sofia centre.
const START_LAT: f64 = 42.6977;
const START_LON: f64 = 23.3219;
const START_ZOOM: f64 = 15.0;
/// The game is about Sofia, and further out than this it shows mostly what is around the city.
const MIN_ZOOM: f64 = 12.0;
const MAX_ZOOM: f64 = 19.0;
const ZOOM_STEP: f64 = 0.25;
const CACHE_DIR: &str = "cache/tiles";

/// Smoke mode: set to a PNG path, the app saves a screenshot there once every
/// tile in or near the window (`labels::TILE_MARGIN`) has loaded, then exits (code 1 on a failed tile or timeout).
const SMOKE_ENV: &str = "OSM_WALKER_SMOKE_SCREENSHOT";
/// With smoke mode, the window's logical size, as `480x360`, for the game and the editor.
const SMOKE_SIZE_ENV: &str = "OSM_WALKER_SMOKE_SIZE";
const SMOKE_TIMEOUT: Duration = Duration::from_secs(60);
/// With smoke mode, also draw the UI (the bar, FPS, Debug pill) and wait for a route,
/// for design screenshots. `panel` is only that; a debug page name also opens the debug window on it,
/// and `menu`, `menu_settings`, `menu_confirm` (the reset question) and `menu_tip` (the mouse on its
/// gear) a page of the Esc menu. The `shop`, `order` and `sign` pages (`shop_review::PAGES`) show the
/// side panel, his trip, his orders and the signs in closed areas with a sample player, items,
/// shops, restaurants and areas, and none of the user's. `loading` and `load_failed`
/// save only the loading screen, at once. Any other value exits 1 and lists the pages.
const SMOKE_UI_ENV: &str = "OSM_WALKER_SMOKE_UI";
/// With a smoke UI shot, `1` freezes the arrival feedback (the open, tinted bar) at `REVIEW_AGE`
/// seconds, for design review. It never credits money.
const SMOKE_EARN_ENV: &str = "OSM_WALKER_SMOKE_EARN";
/// With a smoke UI shot, `1` shows the bar and the Esc menu as after a failed save, and
/// `menu_confirm` as after a failed reset.
const SMOKE_SAVE_FAILED_ENV: &str = "OSM_WALKER_SMOKE_SAVE_FAILED";
const REVIEW_AGE: f64 = 0.6;
/// Seconds since the last save that the Esc menu shows in a smoke UI shot.
const REVIEW_SAVE_AGE: f64 = 23.0;
/// Seconds (`get_time`) between two saves at most.
const AUTOSAVE_S: f64 = 60.0;

/// Seconds the camera takes back to the player when Follow is pressed.
const GLIDE_S: f64 = 0.3;

/// A mouse position that hovers nothing.
const OFF_WINDOW: Vec2 = vec2(-1.0, -1.0);

enum TileState {
    Loading,
    Ready(Box<ReadyTile>),
    Failed,
}

/// Makes the app DPI aware, so Windows never stretches its picture, and gives the window size in
/// real pixels: `logical` ones scaled.
// miniquad reads the scale once at startup, so on a second monitor with another scale the app
// stays sharp but keeps its UI size.
#[cfg(windows)]
fn window_size(logical: (f32, f32)) -> (i32, i32) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetProcessDpiAwarenessContext(context: isize) -> i32;
        fn GetDpiForSystem() -> u32;
    }
    const PER_MONITOR_AWARE_V2: isize = -4;

    // SAFETY: both take and return plain numbers, and no window exists yet.
    let dpi = unsafe {
        SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2);
        GetDpiForSystem()
    };
    let real = |logical: f32| (logical * dpi as f32 / 96.0).round() as i32;

    (real(logical.0), real(logical.1))
}

#[cfg(not(windows))]
fn window_size(logical: (f32, f32)) -> (i32, i32) {
    (logical.0 as i32, logical.1 as i32)
}

fn window_conf() -> Conf {
    let (title, size) = if editor::is_wanted() {
        ("OSM Walker Editor", editor::WINDOW)
    } else {
        ("OSM Walker", (800.0, 600.0))
    };
    let small = std::env::var(SMOKE_SIZE_ENV)
        .ok()
        .filter(|_| std::env::var_os(SMOKE_ENV).is_some());
    let size = small.map_or(size, |small| {
        let (w, h) = small.split_once('x').expect("<width>x<height>");
        let number = |s: &str| s.parse().expect("a number");
        (number(w), number(h))
    });
    let (window_width, window_height) = window_size(size);

    Conf {
        window_title: title.to_string(),
        window_width,
        window_height,
        high_dpi: true,
        sample_count: 4,
        platform: miniquad::conf::Platform {
            // Bench mode times the drawing, not the display's refresh rate.
            swap_interval: std::env::var_os(bench::BENCH_ENV).map(|_| 0),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    // The loop saves first, then exits.
    prevent_quit();
    // Parsed here, so it never costs a frame while playing.
    LazyLock::force(&areas::AREAS);
    if editor::is_wanted() {
        editor::run().await;
        return;
    }
    loop {
        play().await;
    }
}

/// The game's own data, set in the editor: the areas still closed to him, the shops and restaurants,
/// and the items, for which the `save` gives back what no longer exists. A file that can't be read
/// counts as empty.
fn load_data(
    save: Option<&mut save::SaveFile>,
) -> (conditions::AreaProperties, [Places; 2], Items) {
    let properties = conditions::load(&conditions::path()).unwrap_or_else(|error| {
        eprintln!("area properties ignored: {error}");
        Default::default()
    });
    let places = PlaceKind::ALL.map(|kind| {
        let path = kind.path();
        places::load(&path).unwrap_or_else(|error| {
            eprintln!("{} ignored: {error}", path.display());
            Default::default()
        })
    });
    let items = match items::load(&items::path()) {
        Ok(items) => {
            if let Some(file) = save {
                file.save.refund_missing(&items);
            }
            items
        }
        // Its items still exist, so he keeps his cart.
        Err(error) => {
            eprintln!("items ignored: {error}");
            Default::default()
        }
    };
    (properties, places, items)
}

/// One run of the game, from the loading screen on. It returns only after the player reset his
/// progress; nothing of the run is left then, so the next call is a first start.
async fn play() {
    let fetcher = TileFetcher::start(PathBuf::from(CACHE_DIR));
    let smoke_screenshot = std::env::var(SMOKE_ENV).ok();
    let started = Instant::now();

    // shortcut: tiles are kept forever once loaded; evict far-away ones if memory grows on long sessions.
    let mut tiles: HashMap<TileId, TileState> = HashMap::new();
    // The walkable streets of every loaded z14 tile, and cells waiting to be merged in.
    let mut graph = StreetGraph::default();
    let mut pending_cells = VecDeque::new();
    // Decoded tiles not yet taken in.
    let mut arrived = VecDeque::new();

    // Bench mode flies around the player's spawn, so it starts once he has spawned.
    // Smoke mode wins over it.
    let bench_out = std::env::var_os(bench::BENCH_ENV).filter(|_| smoke_screenshot.is_none());
    let mut bench: Option<bench::Bench> = None;
    // Screenshots stay comparable without the FPS counter.
    let smoke_ui = std::env::var(SMOKE_UI_ENV)
        .ok()
        .filter(|_| smoke_screenshot.is_some());
    if let (Some(path), Some(page @ ("loading" | "load_failed"))) =
        (&smoke_screenshot, smoke_ui.as_deref())
    {
        let marks = ui::LoadingMarks {
            share: 17.0 / 41.0,
            failed: page == "load_failed",
        };
        let font = label_draw::LabelFont::load();
        let screen = vec2(screen_width(), screen_height());
        ui::draw_loading(&font, screen, "17 / 41 tiles", marks, 1.0, OFF_WINDOW);
        get_screen_data().export_png(path);
        std::process::exit(0);
    }
    if let Some(page) = smoke_ui.as_deref() {
        #[cfg(debug_assertions)]
        let is_debug_page = debug_ui::Page::parse(page).is_some();
        #[cfg(not(debug_assertions))]
        let is_debug_page = false;
        let is_menu_page = matches!(page, "menu" | "menu_settings" | "menu_confirm" | "menu_tip");
        let is_shop_page = shop_review::PAGES.contains(&page);
        if !is_debug_page && !is_menu_page && !is_shop_page && page != "panel" {
            eprintln!(
                "{SMOKE_UI_ENV}: no page `{page}`; there are panel, menu, menu_settings, \
                 menu_confirm, menu_tip, {}, loading, load_failed and in debug builds graph, \
                 pathfind, tiles, areas, shops",
                shop_review::PAGES.join(", ")
            );
            std::process::exit(1);
        }
    }
    let show_fps = (smoke_screenshot.is_none() || smoke_ui.is_some()) && bench_out.is_none();
    let mut panel = show_fps.then(game_panel::GamePanel::load);
    let review = smoke_ui.as_deref().and_then(shop_review::Review::page);
    // The player's save, with the panel; smoke UI shots read it but never write it.
    let mut save = show_fps.then(|| match &review {
        Some(review) => save::SaveFile::unwritten(review.save.clone()),
        None => save::SaveFile::load(save::SAVE_PATH, smoke_screenshot.is_none()),
    });
    // The last try to save (`get_time`), which paces the autosave, and the last one that worked.
    let mut last_save = 0.0;
    let mut saved_at: Option<f64> = None;
    let failed_review =
        smoke_ui.is_some() && std::env::var(SMOKE_SAVE_FAILED_ENV).is_ok_and(|v| v == "1");
    let mut menu = match smoke_ui.as_deref() {
        Some("menu" | "menu_tip" | "shop_menu") => Menu::Open,
        Some("menu_settings") => Menu::Settings,
        Some("menu_confirm") => Menu::Confirm {
            failed: failed_review,
        },
        _ => Menu::Closed,
    };
    let zoom = review.as_ref().map_or(START_ZOOM, |review| review.zoom);
    let (properties, places, items, mut side_panel, mut shop_card, review) = match review {
        Some(review) => {
            let mouse = (review.mouse, review.held);
            let shot = (review.trip, review.received, review.sign, mouse);
            let (properties, places, items) = (review.areas, review.places, review.items);
            let (panel, card) = (review.panel, review.card);
            (
                properties,
                places,
                items,
                panel,
                card,
                Some((shot, review.job)),
            )
        }
        None => {
            let (properties, places, items) = load_data(save.as_mut());
            let (panel, card) = (SidePanel::default(), ShopCard::default());
            (properties, places, items, panel, card, None)
        }
    };
    let (review, job) = review.unzip();
    let [shops, restaurants] = &places;
    let mut order_card = OrderCard::default();
    let pois = pois::load(&pois::path()).unwrap_or_else(|error| {
        eprintln!("POI parts ignored: {error}");
        Default::default()
    });
    let rates = gameplay::load(&gameplay::path()).unwrap_or_else(|error| {
        eprintln!("gameplay values ignored: {error}");
        Default::default()
    });
    let mut mood = Mood::default();
    let locks = Rc::new(Locks::new(
        &properties,
        save.as_ref().map_or(0, |file| file.save.goals),
        save.as_ref()
            .map_or_else(Default::default, |file| file.save.bought_areas.clone()),
    ));
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    // macroquad's default seed is fixed. The review pages always show the same orders.
    rand::srand(if review.is_some() { 1 } else { nanos as u64 });
    let mut orders = Orders::new(
        save.as_ref().and_then(|file| file.save.stage.clone()),
        rand::rand,
    );
    if !orders.offers().is_empty() {
        side_panel.show_orders(true, OFF_WINDOW, f64::NEG_INFINITY);
    }
    // Where a saved player stood, was going, and how far he had got. A goal that is neither a shop
    // nor from his order is where he wandered to, or from before there were orders.
    let resume = save.as_ref().and_then(|file| {
        let save = &file.save;
        let known = save.trip == Trip::Going || save.goal == orders.target();
        Some((save.position?, save.goal.filter(|_| known), save.progress))
    });

    // A new player spawns on a random open node within this distance of the start, once every z14
    // cell in reach has loaded (or failed); a saved one where he stood. The distance doubles while no
    // open street is in reach, up to one that covers all of Sofia municipality.
    let mut spawn_radius_m = 1000.0;
    let start = resume.map_or_else(
        || {
            let centre = world_fraction(START_LAT, START_LON);
            locks.nearest_open(centre).unwrap_or(centre)
        },
        |(at, ..)| at,
    );
    // The cells to wait for before spawning.
    let mut spawn_cells = route::snap_cells(start, spawn_radius_m);
    // So what is saved gets its street names at once.
    let named = resume.and_then(|(_, goal, _)| goal);
    for node in named.into_iter().chain(orders::nodes(&orders.stage)) {
        spawn_cells.extend(route::snap_cells(node_world(node), walker::NAME_RADIUS_M));
    }
    let mut walker: Option<Walker> = None;
    for &tile in &spawn_cells {
        request_tile(&mut tiles, &fetcher, tile);
    }

    let mut drift = pixel::Drift::default();
    let mut view = View {
        center: start,
        zoom,
    };

    let mut last_mouse = mouse_position();
    // Kept for the next run: deleting a font's texture while miniquad still has it bound can break
    // the next one made.
    static FONT: LazyLock<label_draw::LabelFont> = LazyLock::new(label_draw::LabelFont::load);
    let font = &*FONT;
    let icons = label_draw::Icons::load();
    let map_pipeline = render::pipeline(false);
    let mut locked = Locked::new();
    let earn_review = smoke_ui.is_some() && std::env::var(SMOKE_EARN_ENV).is_ok_and(|v| v == "1");
    if smoke_ui.is_some()
        && let Some(panel) = &mut panel
    {
        panel.save_failed = failed_review;
    }
    // When (`get_time`) and how far from him (world) the camera last set off back to him.
    let mut glide: Option<(f64, (f64, f64))> = None;
    let mut tip_fade = ui::TipFade::default();
    let mut fps = FpsCounter::default();
    #[cfg(debug_assertions)]
    let mut debug_ui = show_fps.then(|| {
        let mut ui = debug_ui::DebugUi::load();
        if let Some(page) = smoke_ui.as_deref().and_then(debug_ui::Page::parse) {
            ui.open_on(page);
        } else if smoke_ui.as_deref() == Some("shop_debug") {
            ui.open_on(debug_ui::Page::Shops);
        }
        ui.closed_areas = area_map::closed_count(&properties);
        ui.areas = properties.tops().len();
        ui.count_places([shops, restaurants]);
        ui
    });
    #[cfg(debug_assertions)]
    let force_overlay = bench_out.is_some() && std::env::var_os(bench::BENCH_OVERLAY_ENV).is_some();
    #[cfg(debug_assertions)]
    let mut overlay = (show_fps || force_overlay).then(graph_overlay::GraphOverlay::new);
    // Made when they first show.
    #[cfg(debug_assertions)]
    let mut area_map: Option<area_map::AreaMap> = None;
    // The areas as the debug window shows them to him: what he bought costs nothing more.
    #[cfg(debug_assertions)]
    let mut his_areas = properties.clone();
    #[cfg(debug_assertions)]
    for &area in locks.bought().iter() {
        his_areas.set_price(area, 0);
    }
    // Not in a plain smoke shot, which is only the map.
    let mut signs = (save.is_some() || bench_out.is_some())
        .then(|| Signs::new(&properties, &locks, &font.measurer()));
    // When he last bought an area (`get_time`).
    let mut area_bought = f64::NEG_INFINITY;
    // Where the left button went down on the map, while it is held: it may pan, and a release close
    // by is a click (debug pathfind picking).
    let mut press: Option<Vec2> = None;
    // Label collision for the zoom it was worked out at.
    let mut placement = None;
    // Normal mode only; None once it has faded out.
    let playing = smoke_screenshot.is_none() && bench_out.is_none();
    let mut loading = playing.then(|| Loading::new(get_time()));

    loop {
        if is_quit_requested() {
            if let (Some(save), Some(walker)) = (&mut save, &walker) {
                save.store(walker, &orders.stage);
            }
            std::process::exit(0);
        }
        // At the loop top, so the bench's first frame is a whole one.
        if bench.is_none()
            && let (Some(out), Some(walker)) = (&bench_out, &walker)
        {
            bench = Some(bench::Bench::new(out.into(), node_world(walker.at)));
        }
        if bench_out.is_some() && walker.is_none() && started.elapsed() > bench::WARM_TIMEOUT {
            let limit = bench::WARM_TIMEOUT;
            fail(&format!("bench: the player did not spawn within {limit:?}"));
        }

        if let Some(bench) = &mut bench {
            view = bench.frame_started();
        }

        let screen = (screen_width() as f64, screen_height() as f64);
        let screen_size = vec2(screen.0 as f32, screen.1 as f32);
        let now = get_time();
        let side = side_panel::layout(screen_size, side_panel.p(now));
        // The view's centre shows in the middle of what the panel leaves free of the map.
        let shift = side.shift(screen_size) as f64;
        // As drawn: in whole-pixel steps, so panning never changes how lines and text rasterise.
        let as_drawn =
            |view: &View| shifted(*view, shift).snapped(screen, screen_dpi_scale() as f64);
        // macroquad says (0, 0) until the mouse first moves.
        let mouse = match mouse_position() {
            (0.0, 0.0) => OFF_WINDOW.into(),
            at => at,
        };
        let mouse_pixel = (mouse.0 as f64, mouse.1 as f64);
        let mouse_moved = mouse != last_mouse;
        let centre = (screen.0 / 2.0, screen.1 / 2.0);
        let measure = font.measurer();
        if loading.as_mut().is_some_and(|l| l.frame_started(now)) {
            // The window tests wait for this line before they click or press a key.
            eprintln!("map opened");
        }
        if loading.as_ref().is_some_and(|l| l.is_over(now)) {
            loading = None;
        }
        // While it hides the map he stands still and only Retry and closing work.
        let opaque = loading.as_ref().is_some_and(Loading::is_opaque);
        let fps_text = show_fps.then(|| format!("{} fps · z{:.2}", fps.tick(now), view.zoom));
        let corners = ui::corners(screen_size, &measure, fps_text.as_deref());
        let bar =
            game_panel::bar_rect(screen_size, cfg!(debug_assertions).then_some(corners.debug));
        let mut open_restaurants = orders::open_restaurants(restaurants, &locks);
        let has_restaurant = open_restaurants.next().is_some();
        // Lays out the bar, once the player has spawned; returns the money and text it shows.
        let lay_out_player = |panel: &mut Option<game_panel::GamePanel>,
                              save: &Option<save::SaveFile>,
                              walker: &Option<Walker>,
                              orders: &Orders| {
            let player = save.as_ref().zip(walker.as_ref()).map(|(save, walker)| {
                let text = game_panel::text(walker, orders, has_restaurant);
                (save.save.money, text)
            });
            if let Some(panel) = panel {
                let shown = player.as_ref().map(|(money, text)| (*money, text));
                panel.layout(bar, shown, now, &measure);
            }
            player
        };
        // The text from before this frame's update: the bar holds it if he arrives.
        let before = lay_out_player(&mut panel, &save, &walker, &orders);

        // The Esc menu's save line and rects.
        let menu_view = |panel: &Option<game_panel::GamePanel>, saved_at: Option<f64>| {
            let age = if smoke_screenshot.is_some() {
                Some(REVIEW_SAVE_AGE)
            } else {
                saved_at.map(|at| now - at)
            };
            let line = menu::save_line(age, panel.as_ref().is_some_and(|p| p.save_failed));
            (ui::menu_layout(screen_size, &line, &measure), line)
        };
        let pressed = is_mouse_button_pressed(MouseButton::Left);
        if pressed
            && let Some(loading) = &mut loading
            && loading.marks(now).failed
            && ui::loading_layout(screen_size, "", &measure)
                .retry
                .contains(mouse.into())
        {
            loading.retry();
            let failed = tiles
                .iter()
                .filter(|(_, state)| matches!(state, TileState::Failed));
            let failed = failed.map(|(&tile, _)| tile).collect();
            load(&mut tiles, &fetcher, failed);
        }
        #[cfg(debug_assertions)]
        let esc_taken = debug_ui.as_ref().is_some_and(|ui| ui.wants_esc());
        #[cfg(not(debug_assertions))]
        let esc_taken = false;
        // The page list of the debug window takes every press while it is open.
        #[cfg(debug_assertions)]
        let debug_covers = debug_ui.as_ref().is_some_and(|ui| ui.covers());
        #[cfg(not(debug_assertions))]
        let debug_covers = false;
        // The open sign may lie over chrome, which then doesn't see the mouse.
        let on_board = !debug_covers
            && signs
                .as_ref()
                .and_then(|s| s.board(&locks, &as_drawn(&view), screen, pixel::round_on_map))
                .is_some_and(|board| board.takes(mouse.into()));
        let chrome_mouse = if on_board { OFF_WINDOW } else { mouse.into() };
        let was_open = menu.is_open();
        let mut action = None;
        if playing && !opaque {
            let esc = is_key_pressed(KeyCode::Escape) && !esc_taken;
            let on_button = panel
                .as_ref()
                .is_some_and(|p| p.is_on_menu_button(chrome_mouse));
            let button = pressed && on_button && !debug_covers;
            let input = menu::Input {
                esc: esc && (menu.is_open() || !side_panel.take_esc(now)),
                button,
                enter: is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter),
                press: pressed.then_some(mouse.into()),
            };
            let (layout, _) = menu_view(&panel, saved_at);
            action = menu.step(input, &layout);
            #[cfg(debug_assertions)]
            if button && let Some(ui) = &mut debug_ui {
                ui.menu_opened();
            }
        }
        if action == Some(menu::Action::Quit) {
            // As the window's X does: the loop top saves and exits.
            miniquad::window::request_quit();
        }
        if action == Some(menu::Action::Reset) {
            if save.as_ref().is_none_or(save::SaveFile::reset) {
                // At once, before anything can save the old progress again.
                return;
            }
            menu = Menu::Confirm { failed: true };
        }
        // With the menu open, or in the frame that closes it, nothing else gets any input.
        let masked = opaque || was_open || menu.is_open();
        let (pressed, wheel) = if masked {
            (false, 0.0)
        } else {
            (pressed, mouse_wheel().1)
        };
        // Where the chrome sees the mouse.
        let pointer = if masked {
            OFF_WINDOW
        } else {
            review.map_or(chrome_mouse, |(.., (mouse, _))| mouse)
        };

        let shop_layout = shop_card::layout(side.panel, side.wide);
        // The tabs show once he has spawned.
        let has_tabs = panel.is_some() && walker.is_some();
        let opened = has_tabs && !debug_covers && {
            let input = ui::Input {
                mouse: chrome_mouse,
                pressed,
            };
            side_panel.input(&side, input, now)
        };
        if opened {
            shop_card = ShopCard::default();
        }
        #[cfg(debug_assertions)]
        if let Some(ui) = &mut debug_ui
            && side_panel.yields(&side, ui.is_open(), opened, now)
        {
            ui.close();
        }

        // Every chrome rect (the debug window's from last frame): the map ignores the mouse over them.
        let chrome = [
            Some(corners.attribution),
            #[cfg(debug_assertions)]
            debug_ui.as_ref().map(|ui| ui.rect),
        ];
        let mut chrome: Vec<_> = chrome.into_iter().flatten().collect();
        if has_tabs {
            chrome.extend(side.covered());
        }
        let over_panel = panel
            .as_ref()
            .is_some_and(|p| p.is_mouse_over(chrome_mouse));
        // So does the open list of debug pages, wherever the mouse is.
        let over_ui = debug_covers || over_panel || chrome.iter().any(|r| r.contains(chrome_mouse));

        if masked {
            press = None;
        }
        if pressed {
            press = (!over_ui).then_some(mouse.into());
            if let Some(panel) = panel.as_mut().filter(|_| !debug_covers) {
                let camera = panel.settings.camera;
                panel.input(chrome_mouse);
                if panel.settings.camera != camera && smoke_screenshot.is_none() {
                    glide = walker
                        .as_ref()
                        .and_then(|w| glide_start(&view, w.position(), screen))
                        .map(|offset| (now, offset));
                }
            }
        }
        let was = std::mem::discriminant(&orders.stage);
        let was_choosing = !orders.offers().is_empty();
        // The page that came by itself takes nothing until the mouse moves.
        let guarded = side_panel.is_guarded(mouse.into());
        let page = side_panel.page(now).filter(|_| !guarded);
        // What an order would bring him now.
        let pay = |save: &save::Save, order: &Order| {
            let multiplier = locks.multiplier_at(node_world(order.client));
            save.earnings(&items, rates, order.paid_m, multiplier)
        };
        let order_view = |orders: &Orders, save: &save::Save, walker: &Walker| {
            order_card::View::new(orders, walker, has_restaurant, |order| pay(save, order))
        };
        // Before the walker moves on, so what he adds now he gets at the shop he reaches now.
        let done = match (&mut save, &mut walker) {
            (Some(file), Some(walker)) if page == Some(Page::Shop) && !masked && !debug_covers => {
                let input = ui::Input {
                    mouse: chrome_mouse,
                    pressed,
                };
                let his = (&mut file.save, &items, rates, &*walker);
                shop_card.input(&shop_layout, his, input, wheel, now, &measure)
            }
            _ => None,
        };
        let order_layout = order_card::layout(side.panel, side.wide);
        let mut untimed = false;
        if let (Some(file), Some(walker)) = (&save, &walker)
            && page == Some(Page::Orders)
            && !masked
            && !debug_covers
        {
            let view = order_view(&orders, &file.save, walker);
            let input = ui::Input {
                mouse: pointer,
                pressed,
            };
            if let Some(offer) = order_card.input(&order_layout, &view, input, &measure) {
                untimed = orders.untime();
                if pressed {
                    orders.take(offer);
                }
            }
        }
        match done {
            Some(shop_card::Action::Add(_)) => mood.feel(Emotion::Wink, now),
            Some(shop_card::Action::TooDear) => mood.feel(Emotion::Worried, now),
            _ => {}
        }
        #[cfg(debug_assertions)]
        let show_areas = debug_ui.as_ref().is_some_and(|ui| ui.settings.show_areas);
        #[cfg(not(debug_assertions))]
        let show_areas = false;
        // The click is taken before this frame pans, so it lands where the user saw it. It is one
        // only on release: until then the press may still become a pan.
        let click = press
            .filter(|_| is_mouse_button_released(MouseButton::Left))
            .filter(|&press| is_click(press, mouse.into()));
        let on_sign = click.zip(signs.as_ref()).and_then(|(click, signs)| {
            let view = as_drawn(&view);
            let board = signs.board(&locks, &view, screen, pixel::round_on_map)?;
            board.button_at(click)
        });
        let mut bought = false;
        if let (Some(area), Some(file)) = (on_sign, &mut save) {
            bought = file.save.buy_area(&locks, area);
            if bought {
                area_bought = now;
                mood.feel(Emotion::Wow, now);
                #[cfg(debug_assertions)]
                his_areas.set_price(area, 0);
            } else if locks.conditions_met(area) && locks.borders_open(area) {
                mood.feel(Emotion::Worried, now);
            }
        }
        let changed = bought || done.is_some_and(|done| done != shop_card::Action::TooDear);
        if changed && let Some(panel) = &mut panel {
            panel.end_roll();
        }
        #[cfg(debug_assertions)]
        let map_click = click
            .filter(|_| on_sign.is_none())
            .map(|_| as_drawn(&view).screen_to_world(mouse_pixel, screen));
        if !is_mouse_button_down(MouseButton::Left) {
            press = None;
        }

        // Smoke and bench mode always follow, whatever settings.json says.
        let follow = smoke_screenshot.is_some()
            || panel
                .as_ref()
                .is_none_or(|p| p.settings.camera == game_panel::Camera::Follow);
        // A following camera stays on the player, so a drag does not pan.
        if !follow && press.is_some() {
            let scale = view.world_pixels();
            view.center.0 -= (mouse.0 - last_mouse.0) as f64 / scale;
            view.center.1 -= (mouse.1 - last_mouse.1) as f64 / scale;
        }

        last_mouse = mouse;
        let key_steps = key_zoom_steps(is_key_down, is_key_pressed);

        if key_steps != 0.0 && !masked {
            let new_zoom = (view.zoom + ZOOM_STEP * key_steps).clamp(MIN_ZOOM, MAX_ZOOM);
            view.zoom_at(new_zoom, centre, screen);
        }
        if wheel != 0.0 && !over_ui {
            let new_zoom = view.zoom + ZOOM_STEP * wheel.signum() as f64;
            // Around the player the camera follows, else around the cursor.
            let anchor = if follow {
                centre
            } else {
                (mouse_pixel.0 + shift, mouse_pixel.1)
            };
            view.zoom_at(new_zoom.clamp(MIN_ZOOM, MAX_ZOOM), anchor, screen);
        }
        // Drags and zooming around the cursor move a free camera; one that follows stays on him.
        if !follow {
            view.center = areas::clamp_to_sofia(view.center);
        }

        // Building and uploading a tile's areas costs up to a few ms in debug builds, and merging a
        // cell more: a burst of tiles spreads over frames, arrived tiles first.
        arrived.extend(fetcher.finished());
        let mut budget = budget::Budget::start(budget::FRAME_BUDGET);
        budget::drain(&mut arrived, &mut budget, |(tile, decoded)| {
            let state = match decoded {
                Ok((data, cell)) => {
                    pending_cells.extend(cell);
                    TileState::Ready(Box::new(ReadyTile::new(data)))
                }
                Err(error) => {
                    eprintln!("tile {tile:?} failed: {error}");
                    TileState::Failed
                }
            };

            tiles.insert(tile, state);
        });
        budget::drain(&mut pending_cells, &mut budget, |cell| {
            #[cfg(debug_assertions)]
            if let Some(overlay) = &mut overlay {
                overlay.cell_added(cell.tile);
            }
            graph.add_cell(cell);
        });

        let mut save_now = action == Some(menu::Action::Save) || changed || untimed;
        let failed = |tile: &TileId| matches!(tiles.get(tile), Some(TileState::Failed));
        // Once: after a failed try only Retry gives another.
        if walker.is_none()
            && loading.as_ref().is_none_or(|l| !l.has_failed())
            && spawn_cells
                .iter()
                .all(|tile| graph.has_cell(*tile) || failed(tile))
        {
            let place = (start, spawn_radius_m);
            match spawn::spawn(&graph, &locks, resume, place, &spawn_cells, failed) {
                Spawn::At(mut found) => {
                    found.set_locks(&graph, locks.clone());
                    let trip = save
                        .as_ref()
                        .map_or_else(Default::default, |file| file.save.trip);
                    found.set_shops(shops, trip);
                    if let Some(to) = save.as_ref().and_then(|file| file.save.goal)
                        && found.goal().is_none()
                        && orders.wanders().is_some()
                    {
                        found.wander_on(&graph, to);
                    }
                    view.center = found.position();
                    save_now = true;
                    walker = Some(*found);
                    // The window tests wait for this line.
                    eprintln!("player spawned");
                }
                Spawn::Widen => {
                    spawn_radius_m *= 2.0;
                    spawn_cells = route::snap_cells(start, spawn_radius_m);
                    for &tile in &spawn_cells {
                        request_tile(&mut tiles, &fetcher, tile);
                    }
                }
                none @ (Spawn::Lost | Spawn::Nowhere) => {
                    if matches!(none, Spawn::Lost) {
                        eprintln!(
                            "the map tiles at the saved position failed to load, so the player \
                             did not spawn; his save is kept"
                        );
                    } else {
                        eprintln!(
                            "no street node to spawn on within {spawn_radius_m} m of the start"
                        );
                    }
                    if smoke_screenshot.is_some() || bench_out.is_some() {
                        std::process::exit(1);
                    }
                    if let Some(loading) = &mut loading {
                        loading.spawn_failed();
                    }
                }
            }
        }

        // He gets orders, waits for the tiles his route needs, and walks; the camera follows him
        // unless the bench flies it or it is free. The Esc menu pauses him, but not in a smoke shot,
        // which waits for his route.
        if let Some(walker) = &mut walker {
            if let Some(file) = &save {
                walker.speed_mps = walker::SPEED_MPS * file.save.speed(&items);
            }
            if !menu.is_open() || smoke_screenshot.is_some() {
                let goals = locks.goals();
                let dt = if opaque { 0.0 } else { get_frame_time() as f64 };
                // On a review page with a queued trip, also before its order has come.
                walker.has_order =
                    orders.has_any() || review.is_some_and(|(trip, ..)| trip == Trip::Queued);
                if let Some(file) = &save {
                    walker.set_shopping(&graph, !file.save.cart.is_empty());
                    let fetch = orders.step(
                        (&graph, walker, restaurants),
                        |t| cell_state(&tiles, &graph, t),
                        if review.is_some() { 0.0 } else { dt },
                        |order| pay(&file.save, order),
                    );
                    load(&mut tiles, &fetcher, fetch);
                }
                if let Some(job) = job {
                    job.pose(&mut orders, walker, (&graph, shops));
                }
                // In a shot of a review page he stays where it needs him.
                walker.wanders = orders
                    .wanders()
                    .filter(|_| save.is_some() && review.is_none());
                let goal = walker.goal();
                let mut delivered = None;
                let fetch = walker.update(
                    &graph,
                    |t| cell_state(&tiles, &graph, t),
                    dt,
                    |_, at| {
                        save.as_ref()?;
                        let (next, order) = orders.next_goal(at, goal);
                        delivered = order;
                        next
                    },
                );
                load(&mut tiles, &fetcher, fetch);
                if delivered.is_some() {
                    locks.goal_reached();
                }
                let received = walker.arrived == Some(Arrival::Shop);
                if let Some(save) = save.as_mut().filter(|_| received || delivered.is_some()) {
                    let save = &mut save.save;
                    let arrived = if let Some(order) = delivered {
                        let multiplier = locks.multiplier_at(node_world(order.client));
                        Arrived::Client {
                            earned: save.earn(&items, rates, order.paid_m, multiplier),
                            multiplier,
                        }
                    } else {
                        let received = save.cart.len();
                        save.receive_cart();
                        Arrived::Shop {
                            received,
                            per_km: save.earnings_with(&items, rates, []),
                        }
                    };
                    match arrived {
                        Arrived::Client { earned, .. } => mood.earn(earned, now),
                        Arrived::Shop { .. } => mood.feel(Emotion::Proud, now),
                    }
                    if let (Some(panel), Some((_, text))) = (&mut panel, before) {
                        panel.arrive(now, text, arrived);
                    }
                }
                if locks.opened_since(goals) {
                    mood.feel(Emotion::Wow, now);
                }
                let choosing = !orders.offers().is_empty();
                if review.is_some() {
                    // Its page stays as it is.
                } else if choosing && !was_choosing {
                    #[cfg(debug_assertions)]
                    let may_open = side.wide || debug_ui.as_ref().is_none_or(|ui| !ui.is_open());
                    #[cfg(not(debug_assertions))]
                    let may_open = true;
                    side_panel.show_orders(may_open, mouse.into(), now);
                    order_card = OrderCard::default();
                } else if was_choosing && !choosing {
                    side_panel.orders_over(mouse.into(), now);
                }
                save_now |= was != std::mem::discriminant(&orders.stage)
                    || walker.arrived.is_some()
                    || now - last_save >= AUTOSAVE_S;
            }
            if save_now && let Some(save) = &mut save {
                let stored = save.store(walker, &orders.stage);
                last_save = now;
                if stored {
                    saved_at = Some(now);
                }
                if smoke_screenshot.is_none()
                    && let Some(panel) = &mut panel
                {
                    panel.save_failed = !stored;
                }
            }
            if bench.is_none() && follow {
                let (x, y) = walker.position();
                let (dx, dy) = glide.map_or((0.0, 0.0), |(at, from)| glide_offset(from, now - at));
                view.center = (x + dx, y + dy);
            }
        }
        let received = review.is_some_and(|(_, received, ..)| received);
        if (earn_review || received)
            && let (Some(panel), Some(walker), Some(save)) = (&mut panel, &walker, &save)
        {
            let since = now - REVIEW_AGE;
            let mut text = game_panel::text(walker, &orders, has_restaurant);
            let arrived = if received {
                // With an empty cart his trip is over, so the text of its last frame is made up.
                text.goal = Ok("Shop".to_string());
                text.way = game_panel::Way::Shop(1.0);
                mood.feel(Emotion::Proud, since);
                Arrived::Shop {
                    received: 2,
                    per_km: save.save.earnings_with(&items, rates, []),
                }
            } else {
                let multiplier = locks.multiplier_at(walker.position());
                // A copy earns it, so nothing is credited.
                let earned = save.save.clone().earn(&items, rates, 1240.0, multiplier);
                mood.earn(earned, since);
                Arrived::Client { earned, multiplier }
            };
            panel.arrive(since, text, arrived);
        }
        let draw_view = as_drawn(&view);
        let true_view = shifted(view, shift);
        let layer = drift.step(
            (&true_view, &draw_view),
            follow && bench.is_none(),
            get_frame_time(),
            screen_dpi_scale(),
        );
        // The layer moves by up to a pixel, which must not uncover the background.
        let visible = draw_view.visible_tiles((screen.0 + 2.0, screen.1 + 2.0));
        // A larger window on the same centre: labels need their tiles before those are on screen.
        let margin = 2.0 * labels::TILE_MARGIN;
        let wide = (screen.0 + margin, screen.1 + margin);
        let nearby = draw_view.visible_tiles(wide);
        let mut all_ready = pending_cells.is_empty();
        let mut any_failed = false;

        // A pathfind run searches once the tiles it waits for are merged, then asks for more.
        #[cfg(debug_assertions)]
        if let Some(ui) = &mut debug_ui {
            let fetch = ui.step_pathfind(&graph, |t| cell_state(&tiles, &graph, t));
            load(&mut tiles, &fetcher, fetch);

            if ui.take_load_visible() {
                let missing = tile_overlay::not_requested(&tiles, &draw_view, screen);
                load(&mut tiles, &fetcher, missing.unwrap_or_default());
            }
        }

        for &tile in &nearby {
            match request_tile(&mut tiles, &fetcher, tile) {
                TileState::Ready(_) => {}
                TileState::Loading => all_ready = false,
                TileState::Failed => any_failed = true,
            }
        }

        // The tiles one and two wheel steps out need, so nothing is missing after zooming out.
        if playing {
            let ahead = [1.0, 2.0].map(|steps| View {
                zoom: (draw_view.zoom - steps * ZOOM_STEP).max(MIN_ZOOM),
                ..draw_view
            });
            let ahead: Vec<TileId> = ahead.iter().flat_map(|v| v.visible_tiles(wide)).collect();
            for &tile in &ahead {
                request_tile(&mut tiles, &fetcher, tile);
            }

            if opaque && let Some(loading) = &mut loading {
                let wanted: HashSet<_> = spawn_cells.iter().chain(&nearby).chain(&ahead).collect();
                let states = wanted.into_iter().map(|&tile| {
                    let state = tiles.get(&tile);
                    // Only z14 tiles have a cell to wait for.
                    let drawn_only =
                        tile.z < MAX_TILE_ZOOM && matches!(state, Some(TileState::Ready(_)));
                    classify(drawn_only || graph.has_cell(tile), state)
                });
                let (done, total) = loading::count(states, walker.is_some());
                loading.progress(now, (done, total));
                if walker.is_some() && done == total && pending_cells.is_empty() {
                    // This frame draws it all, under the still opaque screen.
                    loading.map_drawn();
                }
            }
        }

        render::prepare(&mut tiles, &nearby, draw_view.zoom, pois, font);
        let placement = render::place_labels(
            &mut placement,
            &tiles,
            (visible[0], &nearby),
            draw_view.zoom,
            pois,
        );
        let transform = |tile: TileId| TileTransform::new(tile, &draw_view, screen);
        let ready = render::ready_tiles(&tiles, &visible, &draw_view, screen);
        let offset = transform(placement.reference()).origin;
        // He may have spawned, earned or got a new goal since the input layout: lay his bar out
        // again.
        let player = lay_out_player(&mut panel, &save, &walker, &orders);
        let mut blocked = chrome.clone();
        // Open, so an arrival never moves the goal's marker.
        blocked.extend(player.as_ref().map(|_| bar));
        // The closed area at the mouse, whose sign it opens; a review shot has it on its own area.
        let window = Rect::new(0.0, 0.0, screen_width(), screen_height());
        let on_map = window.contains(mouse.into()) && !over_ui && !masked;
        let held = is_mouse_button_down(MouseButton::Left);
        let player_at = walker.as_ref();
        let player_at = player_at.map(|walker| draw_view.pixel(walker.position(), screen));
        let pointing = match review {
            // Once he has spawned, or the sign couldn't keep clear of him.
            Some((_, _, area, (mouse, _))) if walker.is_some() => sign::Pointer {
                // On the area's mark, unless the page says where.
                at: area.map(|top| {
                    let foot = signs.as_ref().and_then(|signs| signs.foot_of(top));
                    let foot = foot.filter(|_| mouse == OFF_WINDOW);
                    foot.map_or(mouse, |foot| draw_view.pixel(foot, screen))
                }),
                area,
                held: false,
                moved: true,
                blocked: &blocked,
                player: player_at,
            },
            _ => sign::Pointer {
                at: on_map.then(|| mouse.into()),
                area: on_map
                    .then(|| draw_view.screen_to_world(mouse_pixel, screen))
                    .and_then(|at| properties.area_at(at)),
                held,
                moved: mouse_moved,
                blocked: &blocked,
                player: player_at,
            },
        };
        if let Some(signs) = &mut signs {
            if show_areas || masked {
                signs.close();
            } else {
                signs.point(&locks, &draw_view, screen, pointing);
            }
        }
        let lit = signs.as_ref().and_then(Signs::open_area);
        let money = save.as_ref().map_or(0, |file| file.save.money);
        let marks = match &mut signs {
            Some(signs) if !show_areas => {
                let round = pixel::round_on_map;
                signs.marks(&locks, money, &draw_view, screen, &measure, round)
            }
            _ => Vec::new(),
        };
        let covered = marks.iter().flat_map(|mark| mark.covers).flatten();
        let covered: Vec<Rect> = covered.collect();
        // The map leaves out its own name of an area with a named mark.
        let named = signs
            .as_ref()
            .map_or_else(HashSet::new, |signs| signs.mark_names().collect());
        let (line_labels, mut point_labels): (Vec<_>, Vec<_>) =
            render::shown_labels(placement, &tiles, offset, screen_size, &covered)
                .into_iter()
                .partition(|(_, placed)| matches!(placed, Placed::Line { .. }));
        point_labels.retain(|(label, _)| !named.contains(area_map::bare(&label.text)));
        // The walker whose route and goal show: always in smoke and bench mode.
        let guide = walker
            .as_ref()
            .filter(|_| panel.as_ref().is_none_or(|panel| panel.settings.show_path));

        clear_background(style::hex(style::BACKGROUND));
        // All that is on the map, so nothing of it moves against the rest.
        pixel::begin_layer(layer);
        render::draw_tiles(&map_pipeline, &ready, draw_view.zoom);
        // The areas, which take the place of the map's labels, and the one at the mouse.
        #[cfg(debug_assertions)]
        let mut hovered_area = None;
        #[cfg(debug_assertions)]
        if show_areas {
            let areas = area_map.get_or_insert_with(|| area_map::AreaMap::new(&his_areas));
            areas.update(&his_areas);
            areas.draw_fills(locks.goals(), &draw_view, screen);
            let picking = debug_ui
                .as_ref()
                .is_some_and(|ui| ui.pathfind.picking.is_some());
            if !over_ui && !masked && !picking && !is_mouse_button_down(MouseButton::Left) {
                hovered_area = properties.area_at(draw_view.screen_to_world(mouse_pixel, screen));
            }
        }
        if !show_areas {
            label_draw::draw_labels(&line_labels, offset, font, &icons, |_| false);
            locked.draw(&locks, &draw_view, screen);
            if let Some(top) = lit {
                locked.highlight(properties.members(top), &draw_view, screen);
            }
        }
        if let Some(walker) = guide {
            draw_route(&draw_view, screen, &walker.remaining());
        }
        // The offer whose way is on the map, while he picks one.
        let preview = save.as_ref().and_then(|file| {
            let shows = side_panel.page(now) == Some(Page::Orders) && !orders.offers().is_empty();
            let speed_mps = walker.as_ref()?.speed_mps;
            let best = || orders.best(speed_mps, |order| pay(&file.save, order));
            shows.then(|| order_card.shown(best()))
        });
        if let Some(routes) = preview.and_then(|i| orders.routes.get(i)) {
            draw_preview(&draw_view, screen, routes);
        }
        // Over the route, so it never cuts through a place name.
        if !show_areas {
            label_draw::draw_labels(&point_labels, offset, font, &icons, |at| {
                let at = (at.x as f64, at.y as f64);
                locks.is_closed_at(draw_view.screen_to_world(at, screen))
            });
        }

        // Under the graph overlay, which flushes macroquad's batch before drawing its own meshes.
        #[cfg(debug_assertions)]
        if debug_ui.as_ref().is_some_and(|ui| ui.settings.show_tiles) {
            tile_overlay::draw(&tiles, &graph, &draw_view, screen);
        }

        // The hover card to draw on top of the pathfind, with the filter it was picked with.
        #[cfg(debug_assertions)]
        let mut hover_card = None;
        #[cfg(debug_assertions)]
        if let Some(overlay) = &mut overlay {
            let settings = debug_ui.as_ref().map(|ui| &ui.settings);
            let wanted = force_overlay || settings.is_some_and(|s| s.show_graph);
            // Bench mode has no debug window, so it always draws every edge.
            let filter = settings.map(|s| s.filter).unwrap_or_default();
            overlay.set_filter(filter);

            // Below z14 the visible tiles are not cells, and the graph would be a blur.
            if wanted && draw_view.zoom >= 14.0 {
                let cells: Vec<(TileId, TileTransform)> = visible
                    .iter()
                    .filter(|tile| render::ready_tile(&tiles, **tile).is_some())
                    .map(|&tile| (tile, transform(tile)))
                    .collect();
                all_ready &= overlay.draw(&graph, &cells, &mut budget);

                // Only with the debug window (so not in smoke or bench mode), off it and not panning.
                if let Some(ui) = debug_ui
                    .as_ref()
                    .filter(|_| !over_ui && press.is_none() && !masked)
                {
                    let hover = hit_test(&graph, &filter, &draw_view, screen, mouse_pixel);
                    hover_card = hover.map(|hover| (hover, filter, ui.rect));
                }
            }
        }

        #[cfg(debug_assertions)]
        if let Some(areas) = area_map.as_mut().filter(|_| show_areas) {
            areas.draw_labels(locks.goals(), &draw_view, screen, font);
        }

        if let Some(signs) = &signs {
            signs.draw_marks(&marks, font);
        }

        #[cfg(debug_assertions)]
        let show_places = debug_ui
            .as_ref()
            .map_or([false; 2], |ui| ui.settings.show_places);
        #[cfg(not(debug_assertions))]
        let show_places = [false; 2];
        let to_screen = |world| draw_view.pixel(world, screen);
        // At the restaurant he would hide its mark, so that one goes over him.
        let cooks_at = match &orders.stage {
            Stage::Cooking { order, .. } => Some(order.restaurant),
            _ => None,
        };
        let restaurant_at = |id, world| {
            let at = to_screen(world);
            let hidden = cooks_at == Some(id) && player_at.is_some_and(|p| p.distance(at) < 36.0);
            if hidden { at - vec2(0.0, 38.0) } else { at }
        };
        let restaurant = |order: &Order| {
            let place = restaurants.get(&order.restaurant);
            let world = place.and_then(places::Place::world);
            world.unwrap_or_else(|| node_world(order.pickup))
        };
        let previewed = preview.map(|i| &orders.offers()[i]);
        if show_places[0] {
            #[cfg(debug_assertions)]
            ui::draw_all_places(PlaceKind::Shop, shops, |_| false, to_screen);
        } else if let Some(walker) = walker.as_ref().filter(|_| show_fps) {
            for (_, world) in walker.open_shops() {
                ui::draw_place(Picture::Shop, to_screen(world), false);
            }
        }
        if show_places[1] {
            #[cfg(debug_assertions)]
            ui::draw_all_places(PlaceKind::Restaurant, restaurants, |_| false, to_screen);
        } else if show_fps {
            for (id, world) in orders::open_restaurants(restaurants, &locks) {
                let lit = previewed.is_some_and(|order| order.restaurant == id);
                ui::draw_place(Picture::Restaurant, restaurant_at(id, world), lit);
            }
        }
        let client = match &orders.stage {
            Stage::Delivering(order) => Some(order.client),
            _ => previewed.map(|order| order.client),
        };
        if let Some(client) = client {
            ui::draw_place(Picture::Client, to_screen(node_world(client)), false);
        }
        if let Some(file) = &save {
            let offers = orders.offers().iter().enumerate();
            let tags = offers.map(|(i, order)| {
                let pays = pay(&file.save, order);
                (
                    order.restaurant,
                    to_screen(restaurant(order)),
                    pays,
                    preview == Some(i),
                )
            });
            draw_tags(font, tags.collect(), &blocked);
        }
        pixel::end_layer();

        // Over the overlays, so a node dot never lands on it; under the debug pathfind and the player.
        if let Some((walker, goal)) = guide.and_then(|w| Some((w, w.goal()?))) {
            let node = node_world(goal);
            // A shop's or restaurant's own mark may stand off the street.
            let (at, picture) = match &orders.stage {
                _ if walker.trip() == Trip::Going => {
                    let away = |at: &(f64, f64)| distance_m(node, *at);
                    let shops = walker.open_shops().map(|(_, at)| at);
                    let shop = shops.min_by(|a, b| away(a).total_cmp(&away(b)));
                    (shop.unwrap_or(node), Picture::ShopTab)
                }
                Stage::Fetching(order) => (restaurant(order), Picture::RestaurantMini),
                _ => (node, Picture::ClientMini),
            };
            let from = vec2(centre.0 as f32 - shift as f32, centre.1 as f32);
            if let Some(marker) = goal_marker(screen_size, from, to_screen(at) + layer, &blocked) {
                draw_marker(marker, picture);
            }
        }

        pixel::begin_layer(layer);
        // At every zoom, whatever page the debug window shows.
        #[cfg(debug_assertions)]
        if let Some(ui) = &mut debug_ui {
            if !masked {
                ui.pick(map_click);
            }
            let run = ui.pathfind.run();
            let snaps = run.map_or(&[None, None], |run| &run.snaps);
            let path = run.and_then(|run| run.path.as_ref());
            graph_overlay::draw_pathfind(&draw_view, &ui.pathfind.points, snaps, path, screen);
        }

        #[cfg(debug_assertions)]
        if let Some((hover, filter, rect)) = hover_card {
            let at = mouse.into();
            graph_overlay::draw_hover(&graph, &filter, &hover, &draw_view, screen, at, font, rect);
        } else if let Some((area, ui)) = hovered_area.zip(debug_ui.as_ref()) {
            area_map::draw_card(area, &his_areas, mouse.into(), screen_size, ui.rect, font);
        }
        pixel::end_layer();

        let mut pose = mood.pose(menu.is_open(), now);
        // A smoke shot must not catch it half way.
        if smoke_screenshot.is_some() {
            pose = Pose::still(pose.emotion);
        }
        // Above the whole map, under the chrome.
        if let Some(walker) = &walker {
            // His own layer, on no whole pixel: with Follow he stands still, else he glides.
            let at = true_view.pixel(walker.position(), screen);
            pixel::begin_layer(at);
            if let Stage::Cooking { left, of, .. } = orders.stage {
                draw_waiting(1.0 - (left / of) as f32);
            }
            face::draw_mark(Vec2::ZERO, pose, 1.0);
            if matches!(orders.stage, Stage::Delivering(_)) {
                art::draw_picture(Picture::Bag, Rect::new(4.0, 3.0, 20.0, 20.0));
            }
            pixel::end_layer();
            if let Some((earned, rise, alpha)) = mood.gain(now) {
                pixel::begin_layer(at - vec2(0.0, rise));
                face::draw_gain(font, earned, alpha);
                pixel::end_layer();
            }
        }
        if smoke_ui.as_deref() == Some("shop_faces") {
            shop_review::draw_faces();
        }
        ui::draw_attribution(font, corners.attribution, fps_text.as_deref());
        let bar_pointer = if debug_covers { OFF_WINDOW } else { pointer };
        let bar_tip = panel
            .as_mut()
            .zip(player.as_ref())
            .and_then(|(panel, (money, text))| {
                let pulse = shop_card.pulse(now).max(shop_card::pulse(area_bought, now));
                let his = (pose, pulse);
                panel.draw(*money, text, his, now, font, bar_pointer)
            });
        #[cfg(debug_assertions)]
        if let Some(debug_ui) = &mut debug_ui {
            let counts = if debug_ui.wants_tile_counts() {
                tile_overlay::counts(&tiles, &graph, &draw_view, screen)
            } else {
                tile_overlay::TileCounts::default()
            };
            let chrome = debug_ui::Chrome {
                right: side.tabs[0].x - 8.0,
                pill: corners.debug,
                bar,
                attribution: corners.attribution,
            };
            // An open wide panel covers the pill.
            let covered = side.covered().any(|r| r.contains(pointer));
            let input = if has_tabs && covered && !debug_covers {
                ui::NO_INPUT
            } else {
                ui::Input {
                    mouse: pointer,
                    pressed,
                }
            };
            debug_ui.draw(
                &graph,
                draw_view.zoom,
                &counts,
                font,
                chrome,
                screen_size,
                input,
                wheel,
            );
        }
        let side_tip = save
            .as_ref()
            .zip(walker.as_ref())
            .and_then(|(file, walker)| {
                let in_cart = file.save.cart.len();
                let offered = orders.offers().len();
                let labels = [
                    shop_card::tab_label(in_cart),
                    order_card::tab_label(offered),
                ];
                let held = review.map_or(is_mouse_button_down(MouseButton::Left), |(.., m)| m.1);
                let tabs = [(in_cart, labels[0].as_str()), (offered, labels[1].as_str())];
                let tip = side_panel.draw(&side, tabs, font, bar_pointer, held);
                let mouse = if side_panel.is_guarded(mouse.into()) {
                    OFF_WINDOW
                } else {
                    bar_pointer
                };
                let Some(page) = side_panel.page(now) else {
                    return tip;
                };
                tip.or(match page {
                    Page::Shop => {
                        let shop = Shop::new(&file.save, &items, rates, walker, pose.awake());
                        shop_card.draw(&shop_layout, &shop, now, font, mouse)
                    }
                    Page::Orders => {
                        let view = order_view(&orders, &file.save, walker);
                        order_card.draw(&order_layout, &view, font, mouse)
                    }
                })
            });
        // Over everything, so that he can always read and press it.
        let sign_tip = signs.as_ref().and_then(|signs| {
            let board = signs.board(&locks, &draw_view, screen, pixel::round_on_map)?;
            let at: Vec2 = mouse.into();
            // A drag of the map across a button never lights it.
            let on_same =
                |press: Vec2| is_click(press, at) && board.button_at(press) == board.button_at(at);
            let free = !over_ui && !masked && (!held || press.is_some_and(on_same));
            let (at, held) = match review {
                Some((.., (_, held))) => (board.button().map_or(OFF_WINDOW, |r| r.center()), held),
                None => (if free { at } else { OFF_WINDOW }, held),
            };
            pixel::begin_layer(layer);
            let tip = signs.draw(&board, (locks.goals(), money), (at, held), font);
            pixel::end_layer();
            tip
        });
        let tip = bar_tip.or(side_tip);
        #[cfg(debug_assertions)]
        let tip = tip.or_else(|| debug_ui.as_ref()?.tip.clone());
        let tip = tip.or(sign_tip);
        let mut draw_tip = |tip: Option<ui::Tip>| {
            let shown = tip_fade.step(tip.as_ref().map(|tip| tip.label.as_str()), now);
            if let Some(tip) = &tip {
                // A smoke shot must not catch it half way.
                let alpha = if smoke_screenshot.is_some() {
                    1.0
                } else {
                    shown
                };
                ui::tooltip(font, tip, alpha);
            }
        };
        if !menu.is_open() {
            draw_tip(tip);
        }

        if let Some(loading) = &loading {
            let (caption, marks) = (loading.caption(), loading.marks(now));
            let alpha = loading.alpha(now);
            ui::draw_loading(font, screen_size, &caption, marks, alpha, mouse.into());
        }

        if menu.is_open() {
            let (layout, line) = menu_view(&panel, saved_at);
            let mouse = match smoke_ui.as_deref() {
                Some("menu_tip") => layout.gear.center(),
                Some(_) => OFF_WINDOW,
                None => mouse.into(),
            };
            draw_tip(ui::draw_menu(
                font,
                screen_size,
                menu,
                &layout,
                &line,
                mouse,
            ));
        }

        if let Some(path) = &smoke_screenshot {
            if any_failed {
                fail("smoke: a visible tile failed to load");
            }

            if started.elapsed() > SMOKE_TIMEOUT {
                fail(&format!(
                    "smoke: tiles did not load within {SMOKE_TIMEOUT:?}"
                ));
            }

            // The screenshot shows the player and the view centred on him.
            let routed = smoke_ui.is_none()
                || walker.as_ref().is_some_and(|w| {
                    let trip = review.is_none_or(|(trip, ..)| w.trip() == trip);
                    // A frame after the orders came, so that what the mouse is on shows.
                    let still = was == std::mem::discriminant(&orders.stage);
                    let posed = still && job.is_none_or(|job| job.is_posed(&orders));
                    let stands = w.goal().is_none() && orders.target().is_none();
                    trip && posed && (stands || w.remaining_m().is_some())
                });
            if all_ready && walker.is_some() && routed {
                get_screen_data().export_png(path);
                std::process::exit(0);
            }
        }

        if let Some(bench) = &mut bench {
            bench.frame_drawn(all_ready, any_failed, ready.len(), started);
        }

        next_frame().await;
    }
}

/// A press and release this close (pixels) is a click, not a drag.
const CLICK_SLOP: f32 = 4.0;

fn is_click(press: Vec2, release: Vec2) -> bool {
    press.distance(release) <= CLICK_SLOP
}

/// Prints `message` to stderr and exits with code 1.
fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

/// A ready tile whose cell is still waiting to be merged counts as loading.
fn classify(in_graph: bool, state: Option<&TileState>) -> CellState {
    match (in_graph, state) {
        (true, _) => CellState::InGraph,
        (_, None) => CellState::NotRequested,
        (_, Some(TileState::Failed)) => CellState::Failed,
        (_, Some(TileState::Loading | TileState::Ready(_))) => CellState::Loading,
    }
}

/// Any z14 tile's state, requested or not.
fn cell_state(tiles: &HashMap<TileId, TileState>, graph: &StreetGraph, tile: TileId) -> CellState {
    classify(graph.has_cell(tile), tiles.get(&tile))
}

/// Requests `wanted` as Loading, the ones that failed before too.
fn load(tiles: &mut HashMap<TileId, TileState>, fetcher: &TileFetcher, wanted: Vec<TileId>) {
    for tile in wanted {
        tiles.insert(tile, TileState::Loading);
        fetcher.request(tile);
    }
}

/// `tile`'s state, requesting it first if it was never seen.
fn request_tile<'a>(
    tiles: &'a mut HashMap<TileId, TileState>,
    fetcher: &TileFetcher,
    tile: TileId,
) -> &'a mut TileState {
    tiles.entry(tile).or_insert_with(|| {
        fetcher.request(tile);
        TileState::Loading
    })
}

/// The rest of the player's route: an `ACCENT` line on a white casing, round joins.
fn draw_route(view: &View, screen: (f64, f64), remaining: &[(f64, f64)]) {
    let size = vec2(screen.0 as f32, screen.1 as f32);
    let pixels: Vec<Vec2> = remaining.iter().map(|&p| view.pixel(p, screen)).collect();
    route_line(&pixels, size, 9.0, 5.0, style::hex(style::ACCENT));
}

/// The way an offer would send him: to the restaurant, and over that from there to the client.
fn draw_preview(view: &View, screen: (f64, f64), routes: &orders::Routes) {
    let size = vec2(screen.0 as f32, screen.1 as f32);
    for (points, casing, width, color, dashes) in [
        (&routes[0], 7.0, 3.0, style::TEXT_SUBTLE, (6.0, 7.0)),
        (&routes[1], 8.0, 4.0, style::ACCENT, (9.0, 8.0)),
    ] {
        let pixels: Vec<Vec2> = points.iter().map(|&p| view.pixel(p, screen)).collect();
        ui::round_line(&pixels, size, casing, style::hex(style::SURFACE));
        ui::dashed_line(&pixels, size, width, style::hex(color), dashes);
    }
}

/// Over each restaurant what its order pays, or how many it has; the previewed offer's own first.
/// One that would lie on another or on chrome is left out.
fn draw_tags(
    font: &label_draw::LabelFont,
    mut offers: Vec<(places::PlaceId, Vec2, u64, bool)>,
    chrome: &[Rect],
) {
    offers.sort_by_key(|&(.., shown)| !shown);
    let mut taken = chrome.to_vec();
    let mut done = HashSet::new();
    for &(restaurant, at, pays, shown) in &offers {
        if !done.insert(restaurant) {
            continue;
        }
        let count = offers.iter().filter(|offer| offer.0 == restaurant).count();
        let (label, up, rgb) = match (shown, count) {
            (true, _) => (shop_card::price(pays), 38.0, style::ACCENT),
            (false, 1) => (shop_card::price(pays), 34.0, style::TEXT),
            _ => (format!("{count} orders"), 34.0, style::TEXT),
        };
        let w = font.measure(&label, ui::CAPTION, label_draw::Weight::SemiBold);
        let w = (w + 14.0).ceil();
        let x = pixel::round(at.x - w / 2.0);
        let r = Rect::new(x, pixel::round(at.y - up), w, ui::BADGE_H);
        if taken.iter().all(|other| !other.overlaps(&r)) {
            ui::draw_badge(font, r, &label, rgb);
            taken.push(r);
        }
    }
}

/// The ring around him while his order is made, `done` of it full.
fn draw_waiting(done: f32) {
    const R: f32 = 19.0;
    // `draw_arc` starts at the right and goes clockwise.
    let ring = |width: f32, share: f32, color: u32| {
        let inner = R - width / 2.0;
        draw_arc(
            0.0,
            0.0,
            60,
            inner,
            -90.0,
            width,
            360.0 * share,
            style::hex(color),
        );
    };
    ring(8.0, 1.0, style::SURFACE);
    ring(5.0, 1.0, style::BAR_TRACK_TINT);
    if done > 0.0 {
        ring(5.0, done, style::ACCENT);
    }
}

/// How far (world) the camera is from the `player` it now goes back to; None when he is more than
/// a window away, too far to glide.
fn glide_start(view: &View, player: (f64, f64), screen: (f64, f64)) -> Option<(f64, f64)> {
    let offset = (view.center.0 - player.0, view.center.1 - player.1);
    let scale = view.world_pixels();
    let near = offset.0.abs() * scale <= screen.0 && offset.1.abs() * scale <= screen.1;
    near.then_some(offset)
}

/// What is left of a glide's first offset after `age` seconds.
fn glide_offset(from: (f64, f64), age: f64) -> (f64, f64) {
    let left = 1.0 - ui::ease_in_out((age / GLIDE_S) as f32) as f64;
    (from.0 * left, from.1 * left)
}

/// `view` with its centre drawn `by` pixels further left.
fn shifted(mut view: View, by: f64) -> View {
    view.center.0 += by / view.world_pixels();
    view
}

/// The edge goal marker's box, which includes its clearance from the window edges and chrome.
const MARKER_BOX: f32 = 56.0;
/// The nearest it comes to where its line starts, in whole pixels: clear of the player in Follow.
const MARKER_MIN: u32 = 48;

/// Where the edge marker for a goal at screen point `goal` goes, and the unit direction it points
/// in: on the line from `from`, the middle of the map's free part, to the goal, as far out as its box
/// stays in the window and off `chrome`, never past the goal. None when the goal's whole mark shows
/// or no place is free.
fn goal_marker(screen: Vec2, from: Vec2, goal: Vec2, chrome: &[Rect]) -> Option<(Vec2, Vec2)> {
    let r = ui::PLACE_MARK;
    let window = Rect::new(0.0, 0.0, screen.x, screen.y);
    if ui::inset(window, r).contains(goal)
        && !chrome.iter().any(|&c| ui::inset(c, -r).contains(goal))
    {
        return None;
    }
    let distance = from.distance(goal);
    let direction = (goal - from) / distance;
    let farthest = distance.min(screen.length());
    let is_free = |t: f32| {
        let (at, half) = (from + direction * t, MARKER_BOX / 2.0);
        let r = Rect::new(at.x - half, at.y - half, MARKER_BOX, MARKER_BOX);
        let inside = r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.x && r.bottom() <= screen.y;
        inside && !chrome.iter().any(|c| c.overlaps(&r))
    };
    let whole = (MARKER_MIN..=farthest as u32).rev().map(|t| t as f32);
    // Then to a fraction of a pixel, so that it slides while he walks.
    let (mut t, mut taken) = whole
        .map(|t| (t, (t + 1.0).min(farthest)))
        .find(|&(t, _)| is_free(t))?;
    for _ in 0..8 {
        let middle = (t + taken) / 2.0;
        if is_free(middle) {
            t = middle;
        } else {
            taken = middle;
        }
    }
    Some((from + direction * t, direction))
}

/// The edge goal marker at `at` with the goal's `picture`, pointing in direction `d`.
fn draw_marker((at, d): (Vec2, Vec2), picture: Picture) {
    pixel::begin_layer(at);
    let surface = style::hex(style::SURFACE);
    let base = 6.0 * d;
    let wedge = [21.0 * d, base + 10.0 * d.perp(), base - 10.0 * d.perp()];
    let [tip, left, right] = wedge;
    draw_triangle(tip, left, right, surface);
    draw_triangle_lines(tip, left, right, 3.0, surface);
    for p in wedge {
        draw_circle(p.x, p.y, 1.5, surface);
    }
    draw_triangle(tip, left, right, style::hex(style::ACCENT));
    draw_circle(0.0, 0.0, 12.0, surface);
    art::draw_picture(picture, Rect::new(-9.0, -9.0, 18.0, 18.0));
    pixel::end_layer();
}

/// A polyline in screen pixels: a white casing `casing` wide under a `width` line in `color`,
/// round joins and caps.
pub fn route_line(pixels: &[Vec2], screen: Vec2, casing: f32, width: f32, color: Color) {
    ui::round_line(pixels, screen, casing, style::hex(style::SURFACE));
    ui::round_line(pixels, screen, width, color);
}

/// Frames per second, averaged over half a second so the number stays readable.
#[derive(Default)]
struct FpsCounter {
    frames: u32,
    since: f64,
    shown: u32,
}

impl FpsCounter {
    fn tick(&mut self, now: f64) -> u32 {
        self.frames += 1;
        let elapsed = now - self.since;

        if elapsed >= 0.5 {
            self.shown = (self.frames as f64 / elapsed).round() as u32;
            self.frames = 0;
            self.since = now;
        }

        self.shown
    }
}

/// Zoom steps asked for by this frame's keys: 1 for Ctrl and plus, -1 for Ctrl and minus, on the
/// main keys or the number pad.
fn key_zoom_steps(down: impl Fn(KeyCode) -> bool, pressed: impl Fn(KeyCode) -> bool) -> f64 {
    if !down(KeyCode::LeftControl) && !down(KeyCode::RightControl) {
        return 0.0;
    }
    let zoom_in = pressed(KeyCode::Equal) || pressed(KeyCode::KpAdd);
    let zoom_out = pressed(KeyCode::Minus) || pressed(KeyCode::KpSubtract);
    f64::from(zoom_in) - f64::from(zoom_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_click_allows_small_jitter() {
        let at = vec2(100.0, 100.0);
        assert!(is_click(at, at));
        assert!(is_click(at, at + vec2(4.0, 0.0)));
        assert!(!is_click(at, at + vec2(0.0, 5.0)));
        assert!(!is_click(at, at + vec2(80.0, 60.0)));
    }

    #[test]
    fn ctrl_plus_and_minus_zoom_one_step() {
        let steps = |held: Option<KeyCode>, key| key_zoom_steps(|k| Some(k) == held, |k| k == key);
        for ctrl in [KeyCode::LeftControl, KeyCode::RightControl] {
            for (key, expected) in [
                (KeyCode::Equal, 1.0),
                (KeyCode::KpAdd, 1.0),
                (KeyCode::Minus, -1.0),
                (KeyCode::KpSubtract, -1.0),
                (KeyCode::A, 0.0),
            ] {
                assert_eq!(steps(Some(ctrl), key), expected, "{ctrl:?} {key:?}");
                assert_eq!(steps(None, key), 0.0, "{key:?} without Ctrl");
            }
        }
    }

    #[test]
    fn classify_covers_every_state() {
        let data = osm_walker::DecodedTile {
            layers: HashMap::new(),
        };
        let ready = TileState::Ready(Box::new(ReadyTile::new(data)));
        assert_eq!(classify(true, Some(&ready)), CellState::InGraph);
        // A cell can only be merged after its tile arrived, but the graph wins regardless.
        assert_eq!(classify(true, None), CellState::InGraph);
        assert_eq!(classify(false, Some(&ready)), CellState::Loading);
        let state = |state| classify(false, Some(&state));
        assert_eq!(state(TileState::Loading), CellState::Loading);
        assert_eq!(state(TileState::Failed), CellState::Failed);
        assert_eq!(classify(false, None), CellState::NotRequested);
    }

    const WIDE: Vec2 = vec2(800.0, 600.0);
    const SMALL: Vec2 = vec2(480.0, 360.0);

    #[test]
    fn the_camera_glides_back_to_a_walking_player() {
        let screen = (800.0, 600.0);
        let view = View {
            center: world_fraction(START_LAT, START_LON),
            zoom: START_ZOOM,
        };
        let px = 1.0 / view.world_pixels();
        let player = (view.center.0 + 300.0 * px, view.center.1 - 200.0 * px);
        let from = glide_start(&view, player, screen).expect("near enough");
        // The camera, with him `walked` px further on.
        let camera = |age, walked: f64| {
            let (dx, dy) = glide_offset(from, age);
            ((player.0 + walked * px + dx) / px, (player.1 + dy) / px)
        };
        let is_at = |(x, y): (f64, f64), want: (f64, f64)| {
            (x - want.0 / px).abs() < 1e-3 && (y - want.1 / px).abs() < 1e-3
        };
        assert!(is_at(camera(0.0, 0.0), view.center));
        assert!(is_at(
            camera(0.15, 0.0),
            (player.0 - 150.0 * px, player.1 + 100.0 * px)
        ));
        for age in [0.3, 5.0] {
            assert!(is_at(camera(age, 7.0), (player.0 + 7.0 * px, player.1)));
        }
        // More than a window away it snaps.
        for (x, y) in [(801.0, 0.0), (0.0, -601.0)] {
            let far = (view.center.0 + x * px, view.center.1 + y * px);
            assert_eq!(glide_start(&view, far, screen), None);
        }
    }

    /// The real app's chrome at `screen` (`WIDE` or `SMALL`) with the Debug pill or the open debug
    /// window, and the side panel out (`p` 1) or away (0).
    fn chrome(screen: Vec2, debug_open: bool, p: f32) -> Vec<Rect> {
        let side = side_panel::layout(screen, p);
        let (bar_w, debug) = match (screen == WIDE, debug_open) {
            (true, false) => (500.0, Rect::new(705.0, 12.0, 83.0, 32.0)),
            (false, false) => (365.0, Rect::new(385.0, 12.0, 83.0, 32.0)),
            (wide, true) => {
                let (w, h) = (300.0, if wide { 348.0 } else { 242.0 });
                (
                    if wide { 500.0 } else { 365.0 },
                    Rect::new(side.tabs[0].x - 8.0 - w, 92.0, w, h),
                )
            }
        };
        let mut chrome = vec![
            Rect::new(12.0, 12.0, bar_w, 72.0),
            Rect::new(0.0, screen.y - 18.0, 408.0, 18.0),
            debug,
        ];
        chrome.extend(side.covered());
        chrome
    }

    /// The middle of what the side panel leaves free of the map.
    fn middle(screen: Vec2, p: f32) -> Vec2 {
        screen / 2.0 - vec2(side_panel::layout(screen, p).shift(screen), 0.0)
    }

    #[test]
    fn goal_marker_places_are_pinned() {
        for (screen, debug_open, p, goal, want) in [
            (WIDE, false, 0.0, (2000.0, 300.0), Some((772.0, 300.0))),
            (WIDE, false, 0.0, (400.0, 2000.0), Some((400.0, 554.0))),
            (WIDE, false, 0.0, (400.0, -1000.0), Some((400.0, 113.0))),
            (WIDE, true, 0.0, (2000.0, 300.0), None),
            (WIDE, false, 0.0, (500.0, 200.0), None),
            // Out from the middle of the free part, up to the panel.
            (WIDE, false, 1.0, (2000.0, 300.0), Some((496.0, 300.0))),
            (WIDE, false, 1.0, (262.0, 2000.0), Some((262.0, 554.0))),
            // Under the panel.
            (WIDE, false, 1.0, (700.0, 300.0), Some((496.0, 300.0))),
            (SMALL, false, 0.0, (2000.0, 180.0), Some((400.0, 180.0))),
            (SMALL, false, 1.0, (116.0, 1000.0), Some((116.0, 314.0))),
        ] {
            let chrome = chrome(screen, debug_open, p);
            let got = goal_marker(screen, middle(screen, p), goal.into(), &chrome);
            let case = format!("{goal:?} at {screen}, {p}: {got:?}, want {want:?}");
            assert_eq!(got.is_some(), want.is_some(), "{case}");
            if let (Some((at, _)), Some(want)) = (got, want) {
                let off = (at - Vec2::from(want)).abs();
                assert!(off.max_element() <= 1.01, "{case}");
            }
        }
        // The goal's centre shows, but the bar or the window edge would cut its mark.
        let chrome = chrome(WIDE, false, 0.0);
        for goal in [vec2(300.0, 90.0), vec2(2.0, 286.0)] {
            let marker = goal_marker(WIDE, WIDE / 2.0, goal, &chrome);
            assert!(marker.is_some(), "a cut mark at {goal:?}");
        }
        // A goal right at the centre has no direction to point in.
        let over = [Rect::new(0.0, 0.0, 800.0, 600.0)];
        let centre = WIDE / 2.0;
        assert_eq!(goal_marker(WIDE, centre, centre, &over), None);
    }

    #[test]
    fn the_goal_marker_slides_without_steps() {
        let chrome = chrome(WIDE, false, 0.0);
        let at = |i: u32| {
            let goal = vec2(1500.0 - 0.2 * i as f32, 1100.0);
            goal_marker(WIDE, WIDE / 2.0, goal, &chrome).unwrap().0
        };
        for i in 0..500 {
            let moved = at(i).distance(at(i + 1));
            assert!(moved < 0.2, "{i}: {moved}");
        }
    }

    #[test]
    fn the_point_under_the_mouse_stays_while_zooming_with_the_panel_open() {
        let screen = (WIDE.x as f64, WIDE.y as f64);
        let shift = side_panel::layout(WIDE, 1.0).shift(WIDE) as f64;
        let mut view = View {
            center: (0.57, 0.37),
            zoom: 15.0,
        };
        let mouse = (120.0, 450.0);
        let under = shifted(view, shift).screen_to_world(mouse, screen);
        view.zoom_at(16.5, (mouse.0 + shift, mouse.1), screen);
        let (x, y) = shifted(view, shift).world_to_screen(under, screen);
        assert!((x - mouse.0).abs() < 1e-3 && (y - mouse.1).abs() < 1e-3);
        // The centre shows in the middle of the free part.
        let (x, _) = shifted(view, shift).world_to_screen(view.center, screen);
        assert!((x as f32 - middle(WIDE, 1.0).x).abs() < 1e-2);
    }

    #[test]
    fn goal_marker_is_always_clear_and_points_at_the_goal() {
        for (screen, debug_open, p) in [
            (WIDE, false, 0.0),
            (WIDE, true, 0.0),
            (WIDE, false, 1.0),
            (SMALL, false, 0.0),
            (SMALL, true, 0.0),
            (SMALL, false, 1.0),
        ] {
            let chrome = chrome(screen, debug_open, p);
            let centre = middle(screen, p);
            for angle in (0..360).step_by(5) {
                for distance in [100.0, 200.0, 300.0, 600.0, 3000.0] {
                    let goal = centre + distance * Vec2::from_angle((angle as f32).to_radians());
                    let case = format!("{angle}° {distance} at {screen}, open {debug_open}, {p}");
                    let shows = goal.cmpge(Vec2::splat(14.0)).all()
                        && goal.cmplt(screen - 14.0).all()
                        && !chrome.iter().any(|r| {
                            let (x, y) =
                                (r.x - 14.0..r.right() + 14.0, r.y - 14.0..r.bottom() + 14.0);
                            x.contains(&goal.x) && y.contains(&goal.y)
                        });
                    let Some((at, direction)) = goal_marker(screen, centre, goal, &chrome) else {
                        let far = screen == WIDE && !debug_open && distance == 3000.0;
                        assert!(!far, "{case}: a far goal has a marker at 800x600");
                        continue;
                    };
                    assert!(!shows, "{case}: marked twice");
                    let r = Rect::new(at.x - 28.0, at.y - 28.0, 56.0, 56.0);
                    assert!(r.x >= 0.0 && r.y >= 0.0, "{case}: {at}");
                    assert!(
                        r.right() <= screen.x && r.bottom() <= screen.y,
                        "{case}: {at}"
                    );
                    assert!(!chrome.iter().any(|c| c.overlaps(&r)), "{case}: {at}");
                    let out = at.distance(centre);
                    assert!(
                        out >= 47.99 && out <= distance + 0.01,
                        "{case}: {out} px out"
                    );
                    assert!(
                        (goal - at).dot(direction) >= -0.01,
                        "{case}: points away from the goal"
                    );
                    let aim = (goal - centre).normalize();
                    assert!(direction.distance(aim) < 1e-3, "{case}: {direction}");
                }
            }
        }
    }

    #[test]
    fn fps_counter_averages_over_half_a_second() {
        let mut fps = FpsCounter::default();
        let shown: Vec<u32> = (1..=30)
            .map(|frame| fps.tick(frame as f64 / 60.0))
            .collect();

        assert_eq!(shown[28], 0);
        assert_eq!(shown[29], 60);
    }
}
