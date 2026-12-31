//! The editor, `cargo run editor`: the game's map with a property panel on its right. In
//! Areas mode every area has a colour of its own, clicks and a box select areas, and the panel
//! (`editor_panel`) edits them. Shops and Restaurants mode list those, and a click places one; Items
//! mode edits what shops sell. OSM mode switches the parts of POIs. Every edit is saved at once to the
//! files that the game reads.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

use macroquad::prelude::*;
use osm_walker::areas::AREAS;
use osm_walker::conditions;
use osm_walker::entity::{EntityId, Handle, Position, Sells, World};
use osm_walker::fetch::TileFetcher;
use osm_walker::gameplay;
#[cfg(debug_assertions)]
use osm_walker::graph::StreetGraph;
#[cfg(debug_assertions)]
use osm_walker::hover::hit_test;
use osm_walker::items::{self, Modifier};
use osm_walker::labels;
use osm_walker::places::{self, PlaceKind};
use osm_walker::pois;
use osm_walker::style::{self, hex};
use osm_walker::{TileId, View, world_fraction};

use crate::area_edits::AreaEdits;
use crate::area_map::{self, AreaMap};
use crate::editor_panel::{Field, Fold, Mode, Panel, Paths};
use crate::label_draw::{self, LabelFont};
use crate::render::{self, ReadyTile, TileTransform};
use crate::text_field::Keys;
use crate::ui;
use crate::{
    CACHE_DIR, FpsCounter, MAX_ZOOM, OFF_WINDOW, SMOKE_ENV, SMOKE_TIMEOUT, START_LAT, START_LON,
    TileState, ZOOM_STEP, budget, fail, is_click, key_zoom_steps, request_tile,
};
#[cfg(debug_assertions)]
use crate::{cell_state, debug_ui, graph_overlay, load, tile_overlay};

pub const WINDOW: (f32, f32) = (1280.0, 720.0);
/// With `SMOKE_ENV`, what the shot shows: `areas`, `shops`, `restaurants` or `items` (samples, not
/// the files' own), `gameplay`, `osm`,
/// `dropdown` (the open Mode list), `all` areas selected, or the keys of the areas to select with
/// `+` between them (a child's selects its parent), then any of `;into` (the open list of Merge into),
/// `;folded` (Conditions), `;unfolded` (every value of every row), `;type=<element>`, `;type=name`,
/// `;type=item` or `;type=price` (typing there; the item is the first), `;select=` the same (with
/// its text selected, or with `:<from>,<to>` after it only those characters), `;box=<x>,<y>` (a
/// selection box from there to the mouse), `;mouse=<x>,<y>`,
/// `;scroll=<px>`, `;w=<panel width>`, `;z=<zoom>`, `;at=<lat>,<lon>`, `;debug=<debug page>`,
/// `;pages` (the open list of debug pages). Counted from 0, after `items`: `;item=<item>`
/// (open), `;types=<item>` (the open list of its first modifier's types); after `shops`: `;shop=<shop>`
/// (open), `;add=<shop>` (the popup that adds an item to it), then `;search=<text>`; after `shops` or
/// `restaurants`: `;placing=<place>`. `none` or nothing is for mode None.
const SHOT_ENV: &str = "OSM_WALKER_EDITOR_SHOT";
const START_ZOOM: f64 = 12.0;
/// Further out than the game goes, to see and select every area at once.
const MIN_ZOOM: f64 = 2.0;
const PANEL_W: f32 = 300.0;
const MIN_PANEL_W: f32 = 260.0;
/// The credits and the debug window fit in it.
const MIN_MAP_W: f32 = 324.0;

/// Whether the app was started as `osm_walker editor`.
pub fn is_wanted() -> bool {
    std::env::args().nth(1).is_some_and(|arg| arg == "editor")
}

/// The first shop of `samples`; the others and then the restaurants have the next IDs. The items are
/// 0 and on.
const SAMPLE_PLACES: u64 = 100;

/// `areas` with the shops, restaurants and items of a shot; the last shop has no position and sells nothing, two
/// sell an item that is not loaded, and the last item has a name too long for its row.
fn samples(areas: World) -> World {
    let shops = [
        (Some((42.67482, 23.29933)), &[0, 99, 5, 7][..]),
        (Some((42.66857, 23.28871)), &[0, 1, 2, 3, 4, 5, 6, 7]),
        (Some((42.67482, 23.32209)), &[1, 98]),
        (None, &[]),
    ];
    let shops = shops.map(|(position, items)| {
        let items = items.iter().map(|&id| Handle::to(EntityId(id)));
        let shop = PlaceKind::Shop.new_entity();
        (position, shop.with(Sells(items.collect())))
    });
    let restaurants = [Some((42.6700, 23.3014)), None];
    let restaurants = restaurants.map(|at| (at, PlaceKind::Restaurant.new_entity()));
    let places = shops.into_iter().chain(restaurants);
    let places = places.map(|(position, place)| match position {
        Some((lat, lon)) => place.with(Position(lat, lon)),
        None => place,
    });
    let items = [
        ("Walking shoes", 50, vec![Modifier::WalkTimes(1.1)]),
        ("Thermos", 120, vec![Modifier::EarnMore(10)]),
        ("Backpack", 300, vec![Modifier::EarnMore(20)]),
        ("Rain jacket", 480, vec![Modifier::EarnMore(30)]),
        ("Silver compass", 900, vec![Modifier::EarnTimes(1.5)]),
        (
            "Bicycle",
            2500,
            vec![Modifier::EarnMore(50), Modifier::EarnTimes(2.0)],
        ),
        ("Old umbrella", 5, vec![]),
        (
            "Waterproof jacket with a detachable hood",
            12500,
            vec![Modifier::EarnMore(80)],
        ),
    ]
    .map(|(name, price, modifiers)| items::item(name, price, modifiers));
    let items = (0..).map(EntityId).zip(items);
    let places = (SAMPLE_PLACES..).map(EntityId).zip(places);
    let mut world = areas;
    let loaded = world.load(items.chain(places).collect());
    loaded.expect("no area has a low ID");
    world
}

/// A left press on the map that is still down.
struct Press {
    from: Vec2,
    /// The same place in the world.
    world: (f64, f64),
    /// Shift was down: it draws a selection box instead of panning.
    boxes: bool,
    /// Too far for a click.
    moved: bool,
}

/// Whether one of these keys is down.
fn is_down(keys: &[KeyCode]) -> bool {
    keys.iter().any(|&key| is_key_down(key))
}

/// The panel's left edge, which drags to resize it.
struct Splitter {
    /// The width the user wants; a small window shows less.
    panel_w: f32,
    /// While dragged, from the mouse to the edge.
    grab: Option<f32>,
    /// Under the mouse or dragged.
    active: bool,
}

impl Splitter {
    /// `free` is false while something else has the mouse. Returns the panel's width.
    fn step(&mut self, mouse: Vec2, pressed: bool, free: bool) -> f32 {
        let max = (screen_width() / 2.0)
            .min(screen_width() - MIN_MAP_W)
            .max(MIN_PANEL_W);
        let edge = screen_width() - self.panel_w.min(max);
        let over = free && (mouse.x - edge).abs() <= 4.0;
        if over && pressed {
            self.grab = Some(edge - mouse.x);
        }
        if let Some(grab) = self.grab {
            self.panel_w = (screen_width() - mouse.x - grab).clamp(MIN_PANEL_W, max);
            if !is_mouse_button_down(MouseButton::Left) {
                self.grab = None;
            }
        }
        let active = over || self.grab.is_some();
        if active != self.active {
            self.active = active;
            miniquad::window::set_mouse_cursor(if active {
                miniquad::CursorIcon::EWResize
            } else {
                miniquad::CursorIcon::Default
            });
        }
        self.panel_w.min(max)
    }

    fn draw(&self, x: f32) {
        let (width, line, grip) = if self.active {
            (2.0, style::ACCENT, style::ACCENT)
        } else {
            (1.0, style::HAIRLINE, style::SWITCH_OFF)
        };
        draw_rectangle(x, 0.0, width, screen_height(), hex(line));
        let y = screen_height() / 2.0 - 12.0;
        ui::rounded_rect(Rect::new(x + 4.0, y, 3.0, 24.0), 1.5, hex(grip));
    }
}

pub async fn run() {
    prevent_quit();
    /// Going on with a broken file would overwrite it with the next edit.
    fn read<T>(path: &Path, load: impl FnOnce(&Path) -> Result<T, String>) -> T {
        load(path).unwrap_or_else(|error| fail(&format!("{}: {error}", path.display())))
    }
    let paths = Paths {
        areas: conditions::path(),
        places: PlaceKind::ALL.map(PlaceKind::path),
        items: items::path(),
        pois: pois::path(),
        gameplay: gameplay::path(),
    };
    let areas = read(&paths.areas, conditions::load);
    let mut world = areas.clone();
    read(&paths.items, |path| items::load(path, &mut world));
    for kind in PlaceKind::ALL {
        let path = &paths.places[kind as usize];
        read(path, |path| places::load(kind, path, &mut world));
    }
    let pois = read(&paths.pois, pois::load);
    let rates = read(&paths.gameplay, gameplay::load);
    let smoke = std::env::var(SMOKE_ENV).ok();
    let shot = std::env::var(SHOT_ENV).ok().filter(|_| smoke.is_some());
    let sampled = |shot: &String| {
        let mode = shot.split(';').next();
        matches!(mode, Some("shops" | "restaurants" | "items"))
    };
    if shot.as_ref().is_some_and(sampled) {
        world = samples(areas);
    }
    let mut panel = Panel::new(world, pois, rates, paths);
    let mut splitter = Splitter {
        panel_w: PANEL_W,
        grab: None,
        active: false,
    };
    let mut shot_mouse = OFF_WINDOW;
    let mut shot_box = None;
    let mut start_zoom = START_ZOOM;
    let mut start = (START_LAT, START_LON);
    #[cfg(debug_assertions)]
    let (mut page, mut pages) = (None, false);
    if let Some(shot) = shot {
        panel.mode = Mode::Areas;
        for (i, part) in shot.split(';').enumerate() {
            let number = |s: &str| s.parse::<f32>().expect("a number");
            let point = |s: &str| {
                let (x, y) = s.split_once(',').expect("two numbers");
                vec2(number(x), number(y))
            };
            match part.split_once('=') {
                Some(("w", w)) => splitter.panel_w = number(w),
                Some(("scroll", px)) => panel.scroll = number(px),
                Some(("mouse", at)) => shot_mouse = point(at),
                Some(("box", from)) => shot_box = Some(point(from)),
                #[cfg(debug_assertions)]
                Some(("debug", name)) => page = debug_ui::Page::parse(name),
                Some(("at", at)) => {
                    let (lat, lon) = at.split_once(',').expect("lat,lon");
                    start = (number(lat) as f64, number(lon) as f64);
                }
                Some(("item", i)) => panel.fold(Fold::Item(EntityId(number(i) as u64))),
                Some(("shop", i)) => {
                    panel.fold(Fold::Shop(EntityId(SAMPLE_PLACES + number(i) as u64)));
                }
                Some(("add", i)) => {
                    panel.pick_item(EntityId(SAMPLE_PLACES + number(i) as u64), 1e9);
                }
                Some(("search", text)) => {
                    let keys = Keys {
                        typed: text.chars().collect(),
                        ..Default::default()
                    };
                    panel.keys(&keys, false, false, 1e9);
                }
                Some(("types", i)) => panel.list_types(EntityId(number(i) as u64), 0),
                Some(("placing", i)) => {
                    let Mode::Places(kind) = panel.mode else {
                        fail(&format!("{SHOT_ENV}: placing needs shops or restaurants"));
                    };
                    let places: Vec<_> = kind.all(panel.edits.world()).map(|(id, _)| id).collect();
                    panel.placing = Some((kind, places[number(i) as usize]));
                }
                Some(("z", zoom)) => start_zoom = number(zoom) as f64,
                Some((how @ ("type" | "select"), field)) => {
                    let (field, part) = field.split_once(':').unwrap_or((field, ""));
                    let field = match field {
                        "name" => Field::Name,
                        "item" => Field::ItemName(EntityId(0)),
                        "price" => Field::Price(EntityId(0)),
                        row => Field::Row(number(row) as usize),
                    };
                    // Never blinks off in the shot.
                    let text = panel.focus(field, 1e9);
                    if let Some((from, to)) = part.split_once(',') {
                        text.select(number(from) as usize, number(to) as usize);
                    } else if how == "select" {
                        text.select_all();
                    }
                }
                _ if part == "none" => panel.mode = Mode::None,
                _ if part == "areas" => {}
                _ if part == "shops" => panel.mode = Mode::Places(PlaceKind::Shop),
                _ if part == "restaurants" => panel.mode = Mode::Places(PlaceKind::Restaurant),
                _ if part == "items" => panel.mode = Mode::Items,
                _ if part == "gameplay" => panel.mode = Mode::Gameplay,
                _ if part == "osm" => panel.mode = Mode::Osm,
                #[cfg(debug_assertions)]
                _ if part == "pages" => pages = true,
                _ if part == "dropdown" => panel.list_modes(),
                _ if part == "into" => panel.list_into(),
                _ if part == "folded" => panel.fold(Fold::Conditions),
                _ if part == "unfolded" => panel.unfold_all(),
                _ if part == "all" => panel.select(AreaEdits::select_all),
                _ if i == 0 => panel.select(|edits| {
                    for key in part.split('+') {
                        let area = AREAS.iter().position(|area| area.key == key);
                        let area = area.unwrap_or_else(|| fail(&format!("no area {key}")));
                        edits.add(&[edits.world().top(area)]);
                    }
                }),
                _ => fail(&format!("{SHOT_ENV}: unknown {part}")),
            }
        }
    }

    let started = Instant::now();
    let fetcher = TileFetcher::start(PathBuf::from(CACHE_DIR));
    let mut tiles: HashMap<TileId, TileState> = HashMap::new();
    let mut arrived = VecDeque::new();
    let font = LabelFont::load();
    let icons = label_draw::Icons::load();
    let map_pipeline = render::pipeline(false);
    let mut area_map = AreaMap::new(panel.edits.world());
    let mut fps = FpsCounter::default();
    // As in the game, but with no player and with settings of its own.
    #[cfg(debug_assertions)]
    let (mut graph, mut overlay, mut debug_ui) = {
        let mut ui = debug_ui::DebugUi::for_editor();
        ui.settings.show_areas = panel.mode == Mode::Areas;
        if let Some(page) = page {
            ui.open_on(page);
            ui.settings.show_graph = page == debug_ui::Page::Graph;
        }
        ui.settings.show_places = panel.mode.shown_places();
        if pages {
            ui.list_pages();
        }
        (
            StreetGraph::default(),
            graph_overlay::GraphOverlay::new(),
            ui,
        )
    };
    #[cfg(debug_assertions)]
    let mut pending_cells = VecDeque::new();
    let mut placement = None;
    let mut tip_fade = ui::TipFade::default();
    let mut view = View {
        center: world_fraction(start.0, start.1),
        zoom: start_zoom,
    };
    let mut last_mouse = Vec2::ZERO;
    let mut last_map_w: Option<f32> = None;
    let mut press: Option<Press> = None;
    let mut opened = false;

    loop {
        if is_quit_requested() {
            panel.commit();
            std::process::exit(0);
        }
        let mouse: Vec2 = if smoke.is_some() {
            shot_mouse
        } else {
            mouse_position().into()
        };
        let pressed = is_mouse_button_pressed(MouseButton::Left);
        #[cfg(debug_assertions)]
        let debug_keys = debug_ui.wants_esc() && !panel.has_popup();
        #[cfg(not(debug_assertions))]
        let debug_keys = false;
        // The debug window reads the characters itself. Else they are taken every frame, so those
        // typed with no field focused never arrive later.
        let typed = if debug_keys {
            Vec::new()
        } else {
            std::iter::from_fn(get_char_pressed).collect()
        };
        let ctrl = is_down(&[KeyCode::LeftControl, KeyCode::RightControl]);
        let shift = is_down(&[KeyCode::LeftShift, KeyCode::RightShift]);
        let keys = Keys::read(typed);
        // The open list of debug pages keeps the mouse from everything else.
        #[cfg(debug_assertions)]
        let debug_covers = debug_ui.covers();
        #[cfg(not(debug_assertions))]
        let debug_covers = false;
        #[cfg(debug_assertions)]
        let placing_before = panel.placing;
        let boxing = press.as_ref().is_some_and(|press| press.boxes);
        if panel.keys(&keys, debug_keys, boxing, get_time()) {
            press = None;
        }
        let free = press.is_none() && !panel.covers() && !debug_covers;
        let panel_w = splitter.step(mouse, pressed, free);
        // The splitter keeps the mouse from everything else.
        let mouse = if splitter.active { OFF_WINDOW } else { mouse };
        let map = vec2((screen_width() - panel_w).max(1.0), screen_height());
        let screen = (map.x as f64, map.y as f64);
        // Resizing keeps the map's left edge where it is.
        view.center.0 += (map.x - last_map_w.unwrap_or(map.x)) as f64 / 2.0 / view.world_pixels();
        last_map_w = Some(map.x);
        let window = Rect::new(0.0, 0.0, map.x, map.y);
        let pixel = (mouse.x as f64, mouse.y as f64);
        let fps_text = format!("{} fps · z{:.2}", fps.tick(get_time()), view.zoom);
        let corners = ui::corners(map, &font.measurer(), Some(&fps_text));
        #[cfg(debug_assertions)]
        let over_debug = debug_ui.rect.contains(mouse);
        #[cfg(not(debug_assertions))]
        let over_debug = false;
        let over_ui = over_debug || corners.attribution.contains(mouse);
        let on_map = window.contains(mouse) && !panel.covers() && !debug_covers && !over_ui;
        #[cfg(debug_assertions)]
        let mut map_click = None;

        // A click that sets a pathfind point does nothing else.
        #[cfg(debug_assertions)]
        let picks = debug_ui.pathfind.picking.is_some();
        #[cfg(not(debug_assertions))]
        let picks = false;
        let selects = panel.mode == Mode::Areas && !picks;
        let press_from = if pressed && on_map {
            Some(mouse)
        } else {
            shot_box
        };
        if let Some(from) = press_from {
            press = Some(Press {
                from,
                world: view.screen_to_world((from.x as f64, from.y as f64), screen),
                boxes: selects && (shift || shot_box.is_some()),
                moved: false,
            });
        }
        // The box being dragged on screen, and the areas it takes.
        let mut boxed = None;
        if let Some(down) = &mut press {
            down.moved |= !is_click(down.from, mouse);
            let world = view.screen_to_world(pixel, screen);
            if down.moved && down.boxes {
                let (a, b) = (down.world, world);
                let (min, max) = ((a.0.min(b.0), a.1.min(b.1)), (a.0.max(b.0), a.1.max(b.1)));
                let (left, top) = view.world_to_screen(min, screen);
                let (right, bottom) = view.world_to_screen(max, screen);
                let [x, y, w, h] = [left, top, right - left, bottom - top].map(|v| v as f32);
                boxed = Some((Rect::new(x, y, w, h), panel.edits.inside(min, max)));
            } else if down.moved {
                let scale = view.world_pixels();
                view.center.0 -= (mouse.x - last_mouse.x) as f64 / scale;
                view.center.1 -= (mouse.y - last_mouse.y) as f64 / scale;
            }
            if !is_mouse_button_down(MouseButton::Left) && shot_box.is_none() {
                if !down.moved {
                    panel.place(world);
                    #[cfg(debug_assertions)]
                    {
                        map_click = Some(world);
                    }
                }
                if let Some((_, areas)) = boxed.take() {
                    panel.select(|edits| edits.add(&areas));
                } else if !down.moved && selects {
                    let area = panel.edits.world().area_at(world);
                    if !(ctrl || shift) {
                        panel.select(|edits| edits.select(area));
                    } else if let Some(area) = area {
                        panel.select(|edits| edits.toggle(area));
                    }
                }
                press = None;
            }
        }
        let dragging = press.as_ref().is_some_and(|press| press.moved);
        last_mouse = mouse;
        let zoomed = |by: f64| (view.zoom + ZOOM_STEP * by).clamp(MIN_ZOOM, MAX_ZOOM);
        let keys = key_zoom_steps(is_key_down, is_key_pressed);
        let wheel = mouse_wheel().1 as f64;
        if keys != 0.0 {
            view.zoom_at(zoomed(keys), (screen.0 / 2.0, screen.1 / 2.0), screen);
        } else if wheel != 0.0 && on_map {
            view.zoom_at(zoomed(wheel.signum()), pixel, screen);
        }

        arrived.extend(fetcher.finished());
        let mut budget = budget::Budget::start(budget::FRAME_BUDGET);
        budget::drain(&mut arrived, &mut budget, |(tile, decoded)| {
            let state = match decoded {
                Ok((data, _cell)) => {
                    #[cfg(debug_assertions)]
                    pending_cells.extend(_cell);
                    TileState::Ready(Box::new(ReadyTile::new(data)))
                }
                Err(error) => {
                    eprintln!("tile {tile:?} failed: {error}");
                    TileState::Failed
                }
            };
            tiles.insert(tile, state);
        });
        #[cfg(debug_assertions)]
        budget::drain(&mut pending_cells, &mut budget, |cell| {
            overlay.cell_added(cell.tile);
            graph.add_cell(cell);
        });

        let drawn = view.snapped(screen, screen_dpi_scale() as f64);
        let visible = drawn.visible_tiles(screen);
        let margin = 2.0 * labels::TILE_MARGIN;
        let nearby = drawn.visible_tiles((screen.0 + margin, screen.1 + margin));
        let mut loaded = true;
        #[cfg(debug_assertions)]
        {
            loaded &= pending_cells.is_empty();
            let fetch = debug_ui.step_pathfind(&graph, |t| cell_state(&tiles, &graph, t));
            load(&mut tiles, &fetcher, fetch);
            if debug_ui.take_load_visible() {
                let missing = tile_overlay::not_requested(&tiles, &drawn, screen);
                load(&mut tiles, &fetcher, missing.unwrap_or_default());
            }
        }
        for &tile in &nearby {
            let state = request_tile(&mut tiles, &fetcher, tile);
            loaded &= !matches!(state, TileState::Loading);
        }
        let pois = panel.edits.pois();
        render::prepare(&mut tiles, &nearby, drawn.zoom, pois, &font);
        let placement = render::place_labels(
            &mut placement,
            &tiles,
            (visible[0], &nearby),
            drawn.zoom,
            pois,
        );
        let transform = |tile: TileId| TileTransform::new(tile, &drawn, screen);
        let ready = render::ready_tiles(&tiles, &visible, &drawn, screen);
        let offset = transform(placement.reference()).origin;
        let placed = render::shown_labels(placement, &tiles, offset, map, &[]);

        clear_background(hex(style::BACKGROUND));
        render::draw_tiles(&map_pipeline, &ready, drawn.zoom);
        #[cfg(debug_assertions)]
        let show_areas = debug_ui.settings.show_areas;
        #[cfg(not(debug_assertions))]
        let show_areas = panel.mode == Mode::Areas;
        let properties = panel.edits.world();
        let hovered = (on_map && !dragging)
            .then(|| properties.area_at(drawn.screen_to_world(pixel, screen)))
            .flatten();
        area_map.update(properties);
        if show_areas {
            area_map.draw_fills(0, &drawn, screen);
        }
        let selected = panel.edits.selected();
        area_map.draw_selected(selected, &drawn, screen);
        match hovered.filter(|area| selects && !selected.contains(area)) {
            Some(area) => area_map.draw_hovered(&[area], &drawn, screen),
            // Of the last frame: the panel comes after the map.
            None => area_map.draw_hovered(&panel.hovered, &drawn, screen),
        }
        if let Some((rect, areas)) = &boxed {
            area_map.draw_box(*rect, areas, &drawn, screen);
        }
        if !show_areas {
            label_draw::draw_labels(&placed, offset, &font, &icons, |_| false);
        }

        #[cfg(debug_assertions)]
        let mut hover_card = None;
        #[cfg(debug_assertions)]
        {
            if debug_ui.settings.show_tiles {
                tile_overlay::draw(&tiles, &graph, &drawn, screen);
            }
            let filter = debug_ui.settings.filter;
            overlay.set_filter(filter);
            if debug_ui.settings.show_graph && drawn.zoom >= 14.0 {
                let cells: Vec<(TileId, TileTransform)> = visible
                    .iter()
                    .filter(|tile| render::ready_tile(&tiles, **tile).is_some())
                    .map(|&tile| (tile, transform(tile)))
                    .collect();
                loaded &= overlay.draw(&graph, &cells, &mut budget);
                if on_map && !dragging {
                    hover_card = hit_test(&graph, &filter, &drawn, screen, pixel);
                }
            }
        }
        // Over the graph, whose dots would cut through the names.
        if show_areas {
            area_map.draw_labels(0, &drawn, screen, &font);
        }
        #[cfg(debug_assertions)]
        let show_places = debug_ui.settings.show_places;
        #[cfg(not(debug_assertions))]
        let show_places = panel.mode.shown_places();
        for kind in PlaceKind::ALL
            .into_iter()
            .filter(|&kind| show_places[kind as usize])
        {
            let to_screen = |world| drawn.pixel(world, screen);
            let lit = |id| panel.lights(kind, id);
            ui::draw_all_places(kind, panel.edits.world(), lit, to_screen);
        }
        #[cfg(debug_assertions)]
        {
            debug_ui.pick(map_click);
            let run = debug_ui.pathfind.run();
            let snaps = run.map_or(&[None, None], |run| &run.snaps);
            let path = run.and_then(|run| run.path.as_ref());
            graph_overlay::draw_pathfind(&drawn, &debug_ui.pathfind.points, snaps, path, screen);
            if let Some(hover) = &hover_card {
                let ui = debug_ui.rect;
                let filter = &debug_ui.settings.filter;
                graph_overlay::draw_hover(&graph, filter, hover, &drawn, screen, mouse, &font, ui);
            }
        }
        #[cfg(debug_assertions)]
        let (busy, avoid) = (
            hover_card.is_some() || debug_ui.pathfind.picking.is_some() || panel.placing.is_some(),
            debug_ui.rect,
        );
        #[cfg(not(debug_assertions))]
        let (busy, avoid) = (panel.placing.is_some(), Rect::default());
        if let Some(area) = hovered.filter(|_| show_areas && !busy && press.is_none()) {
            area_map::draw_card(area, properties, mouse, map, avoid, &font);
        }

        ui::draw_attribution(&font, corners.attribution, Some(&fps_text));
        #[cfg(debug_assertions)]
        {
            debug_ui.closed_areas = area_map::closed_count(properties);
            debug_ui.areas = properties.tops().len();
            debug_ui.count_places(panel.edits.world());
            let counts = if debug_ui.wants_tile_counts() {
                tile_overlay::counts(&tiles, &graph, &drawn, screen)
            } else {
                tile_overlay::TileCounts::default()
            };
            let chrome = debug_ui::Chrome {
                right: map.x - ui::MARGIN,
                pill: corners.debug,
                bar: Rect::default(),
                attribution: corners.attribution,
            };
            let input = ui::Input {
                mouse: if panel.covers() { OFF_WINDOW } else { mouse },
                pressed,
            };
            let wheel = wheel as f32;
            debug_ui.draw(
                &graph, drawn.zoom, &counts, &font, chrome, map, input, wheel,
            );
        }
        let area = Rect::new(map.x, 0.0, panel_w, map.y);
        let (input, wheel) = if debug_covers {
            (ui::NO_INPUT, 0.0)
        } else {
            (ui::Input { mouse, pressed }, wheel as f32)
        };
        let measure = &font.measurer();
        let tip = panel.show(area, Some(&font), measure, input, wheel, get_time());
        #[cfg(debug_assertions)]
        let tip = tip.or_else(|| debug_ui.tip.clone());
        #[cfg(debug_assertions)]
        match panel.picked.take() {
            Some(Mode::None) => debug_ui.hide_all(),
            Some(mode) => {
                debug_ui.settings.show_areas = mode == Mode::Areas;
                debug_ui.settings.show_places = mode.shown_places();
            }
            None => {}
        }
        // One thing waits for a click on the map: the one that started last.
        #[cfg(debug_assertions)]
        if panel.placing.is_some() && debug_ui.pathfind.picking.is_some() {
            if panel.placing == placing_before {
                panel.placing = None;
            } else {
                debug_ui.pathfind.picking = None;
            }
        }
        splitter.draw(map.x);
        let tip = if panel.has_popup() {
            let window = vec2(screen_width(), screen_height());
            panel.show_popup(window, Some(&font), measure, input, wheel, get_time())
        } else {
            tip
        };
        let alpha = tip_fade.step(tip.as_ref().map(|tip| tip.label.as_str()), get_time());
        if let Some(tip) = &tip {
            ui::tooltip(&font, tip, alpha);
        }

        if let Some(path) = &smoke {
            if started.elapsed() > SMOKE_TIMEOUT {
                fail("smoke: tiles did not load in time");
            }
            if loaded {
                get_screen_data().export_png(path);
                std::process::exit(0);
            }
        }
        if loaded && !opened {
            opened = true;
            // The window tests wait for this line.
            eprintln!("editor opened");
        }
        next_frame().await;
    }
}
