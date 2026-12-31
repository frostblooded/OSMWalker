//! Debug builds only: a "Debug" pill in the top right that opens the debug window, a hand-drawn
//! card (`ui`) whose body scrolls when taller than the window. A dropdown at its top
//! picks the page; the Graph page has the street graph overlay switch, the graph's node and edge
//! counts, a colour legend and level and road class filters (in a collapsible Filters row). The
//! page, the switches, the filters and whether Filters is open are saved to `debug_config.json` in
//! the working directory whenever they change.
//! The Pathfind page picks a start and end on the map and draws the shortest path between them
//! over the road types it allows, loading the z14 tiles the search reaches (up to a tile limit
//! per press); its snap distance, tile limit and filter are saved too.
//! The Tiles page switches the z14 tile state overlay (`tile_overlay`), shows a colour legend
//! with a count per state, and loads every z14 tile on screen; its switch is saved too.
//! The Areas and Shops pages switch what they show on the map and count it.

use macroquad::prelude::*;
use osm_walker::TileId;
use osm_walker::cell::RoadClass;
use osm_walker::entity::World;
use osm_walker::graph::StreetGraph;
use osm_walker::mesh::{BRIDGE, GROUND, GraphFilter, JUNCTION_RADIUS, NODE_RADIUS, TUNNEL};
use osm_walker::pathfind::{
    CellState, LOADING, Loader, PathSettings, Run, Step, partial, run_pathfind,
};
use osm_walker::places::PlaceKind;
use osm_walker::route::Stop;
use osm_walker::style::{self, hex};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

use crate::art::{self, Picture};
use crate::label_draw::LabelFont;
use crate::pixel;
use crate::text_field::{self, Keys, TextField};
use crate::tile_overlay::{MAX_ON_SCREEN, TileCounts};
use crate::ui::{
    self, ButtonKind, CONTROL_H, Column, Icon, Input, List, MARGIN, Measure, NO_INPUT, PAD, Tip,
};
use crate::ui::{body, button_width};

/// The debug window's width.
const WIDTH: f32 = 300.0;
const CONFIG_PATH: &str = "debug_config.json";
/// Level filter switches in UI order: label and `GraphFilter::levels` index.
const LEVELS: [(&str, usize); 3] = [("Ground", GROUND), ("Bridge", BRIDGE), ("Tunnel", TUNNEL)];
/// `RoadClass::ALL` up to here goes in the Classes section, the rest (path subclasses) in Paths.
const FIRST_PATH: usize = RoadClass::Footway as usize;
/// Pixels one wheel step scrolls the window body.
const SCROLL_STEP: f32 = 40.0;
/// Most characters a number field takes.
const FIELD_MAX: usize = 6;
const FIELD_W: f32 = 52.0;

/// The debug window's pages; add a variant, its label and its draw function for a new one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Graph,
    Pathfind,
    Tiles,
    Areas,
    Shops,
}

impl Page {
    const ALL: [Page; 5] = [
        Page::Graph,
        Page::Pathfind,
        Page::Tiles,
        Page::Areas,
        Page::Shops,
    ];

    /// A page from its label, any case.
    pub fn parse(name: &str) -> Option<Page> {
        Page::ALL
            .into_iter()
            .find(|page| page.label().eq_ignore_ascii_case(name))
    }

    fn label(self) -> &'static str {
        match self {
            Page::Graph => "Graph",
            Page::Pathfind => "Pathfind",
            Page::Tiles => "Tiles",
            Page::Areas => "Areas",
            Page::Shops => "Shops",
        }
    }
}

/// What `debug_config.json` holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Settings {
    pub page: Page,
    /// Whether the street graph overlay is on.
    pub show_graph: bool,
    pub filter: GraphFilter,
    pub pathfind: PathSettings,
    /// Whether the z14 tile state overlay is on.
    pub show_tiles: bool,
    /// Whether the areas are shown in place of the map's labels.
    pub show_areas: bool,
    /// Whether every shop and every restaurant (in the order of `PlaceKind::ALL`) is on the map with its
    /// number, not only those the player can walk to.
    pub show_places: [bool; 2],
    /// Whether the Filters row is open (on both pages).
    pub filters_open: bool,
}

impl Settings {
    /// Copy from Graph: the Pathfind filter takes the Graph page's flags, once.
    fn copy_graph_filter(&mut self) {
        self.pathfind.filter = self.filter;
    }
}

/// A filter as `{"levels": {..}, "classes": {..}}`.
fn filter_json(filter: &GraphFilter) -> Value {
    let levels = LEVELS.map(|(label, i)| (label.to_string(), filter.levels[i].into()));
    let classes = RoadClass::ALL.map(|class| {
        let on = filter.classes[class as usize];
        (class.label().to_string(), on.into())
    });
    json!({ "levels": Map::from_iter(levels), "classes": Map::from_iter(classes) })
}

/// `value` as a bool, or `default` when it is missing or mistyped.
fn flag(value: &Value, default: bool) -> bool {
    value.as_bool().unwrap_or(default)
}

/// Reads `json`'s "levels" and "classes" into `filter`; flags missing or mistyped stay as they are.
fn read_filter(json: &Value, filter: &mut GraphFilter) {
    for (label, i) in LEVELS {
        let on = &mut filter.levels[i];
        *on = flag(&json["levels"][label], *on);
    }
    for class in RoadClass::ALL {
        let on = &mut filter.classes[class as usize];
        *on = flag(&json["classes"][class.label()], *on);
    }
}

/// The keys of `Settings::show_places`.
const SHOW_PLACES: [&str; 2] = ["show_shops", "show_restaurants"];

pub fn config_json(settings: &Settings) -> String {
    let mut json = filter_json(&settings.filter);
    json["page"] = settings.page.label().into();
    json["show_graph"] = settings.show_graph.into();
    json["show_tiles"] = settings.show_tiles.into();
    json["show_areas"] = settings.show_areas.into();
    for (key, shown) in SHOW_PLACES.into_iter().zip(settings.show_places) {
        json[key] = shown.into();
    }
    json["filters_open"] = settings.filters_open.into();
    json["pathfind"] = filter_json(&settings.pathfind.filter);
    json["pathfind"]["snap_m"] = settings.pathfind.snap_m.into();
    json["pathfind"]["tile_limit"] = settings.pathfind.tile_limit.into();
    format!("{json:#}\n")
}

/// A snap distance from text: a finite number of metres, at least 0.
fn parse_snap(value: Option<f64>) -> Option<f64> {
    value.filter(|m| m.is_finite() && *m >= 0.0)
}

/// A tile limit from text: a whole number, at least 0.
fn parse_limit(text: &str) -> Option<usize> {
    text.trim().parse().ok()
}

/// Settings from a config file's text; anything missing, mistyped or unreadable keeps its default.
pub fn parse_config(text: &str) -> Settings {
    let json: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let mut settings = Settings::default();

    let page = |page: &Page| json["page"] == page.label();
    settings.page = Page::ALL.into_iter().find(page).unwrap_or_default();
    settings.show_graph = flag(&json["show_graph"], settings.show_graph);
    settings.show_tiles = flag(&json["show_tiles"], settings.show_tiles);
    settings.show_areas = flag(&json["show_areas"], settings.show_areas);
    for (key, shown) in SHOW_PLACES.into_iter().zip(&mut settings.show_places) {
        *shown = flag(&json[key], *shown);
    }
    settings.filters_open = flag(&json["filters_open"], settings.filters_open);
    read_filter(&json, &mut settings.filter);
    let pathfind = &json["pathfind"];
    if let Some(snap_m) = parse_snap(pathfind["snap_m"].as_f64()) {
        settings.pathfind.snap_m = snap_m;
    }
    if let Some(limit) = pathfind["tile_limit"].as_u64() {
        settings.pathfind.tile_limit = usize::try_from(limit).unwrap_or(usize::MAX);
    }
    read_filter(pathfind, &mut settings.pathfind.filter);

    settings
}

/// Which pathfind point: index into `Pathfind::points`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Start,
    End,
}

/// The last Start pathfind press.
struct Search {
    run: Run,
    /// While it still loads tiles.
    loader: Option<Loader>,
    /// Tiles it requested and its limit, for the progress bar; `None` when it had no points.
    progress: Option<(usize, usize)>,
}

/// The Pathfind page's state that is not saved.
#[derive(Default)]
pub struct Pathfind {
    /// The point the next map click sets.
    pub picking: Option<End>,
    /// Start and end as clicked, in world fractions.
    pub points: [Option<(f64, f64)>; 2],
    search: Option<Search>,
    /// Every tile pathfind requested this session, for the Tiles page.
    requested: HashSet<TileId>,
}

impl Pathfind {
    /// What the map shows.
    pub fn run(&self) -> Option<&Run> {
        self.search.as_ref().map(|search| &search.run)
    }

    fn is_loading(&self) -> bool {
        self.search.as_ref().is_some_and(|s| s.loader.is_some())
    }

    /// Start pathfind: with both points set, a run that loads tiles as it goes, searching first
    /// on the next `step`; else the "set start and end" message.
    fn start(&mut self, graph: &StreetGraph, settings: &PathSettings) {
        self.search = Some(match self.points {
            [Some(start), Some(end)] => Search {
                run: Run {
                    message: LOADING.to_string(),
                    ..Run::default()
                },
                loader: Some(Loader::new(*settings, [start, end])),
                progress: Some((0, settings.tile_limit)),
            },
            points => Search {
                run: run_pathfind(graph, settings, points),
                loader: None,
                progress: None,
            },
        });
    }

    /// One step of the loading run, if there is one; returns the tiles to request.
    fn step(&mut self, graph: &StreetGraph, state: impl Fn(TileId) -> CellState) -> Vec<TileId> {
        let Some(search) = &mut self.search else {
            return Vec::new();
        };
        let Some(loader) = &mut search.loader else {
            return Vec::new();
        };
        let step = loader.step(graph, state, &mut search.run);
        search.progress = Some((loader.fetched(), loader.settings().tile_limit));
        match step {
            Step::Wait => Vec::new(),
            Step::Fetch(tiles) => {
                self.requested.extend(&tiles);
                tiles
            }
            Step::Done => {
                search.loader = None;
                Vec::new()
            }
        }
    }

    /// Cancel: stops loading and keeps the path so far.
    fn cancel(&mut self) {
        if let Some(Search { run, loader, .. }) = &mut self.search
            && loader.take().is_some()
        {
            run.message = format!("Cancelled{}", partial(run));
        }
    }

    /// Clear path: stops the run and wipes its result; the points stay.
    fn clear_path(&mut self) {
        self.search = None;
    }

    /// Clear path, start, end.
    fn clear_all(&mut self) {
        self.clear_path();
        self.points = [None, None];
        self.picking = None;
    }

    /// The Set start / Set end button: picks `end`, or stops picking if it already was.
    fn toggle_pick(&mut self, end: End) {
        self.picking = (self.picking != Some(end)).then_some(end);
    }

    fn status(&self, end: End) -> &'static str {
        if self.picking == Some(end) {
            "picking"
        } else if self.points[end as usize].is_some() {
            "set"
        } else {
            "not set"
        }
    }
}

/// A Pathfind setting typed into a number field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Snap,
    Limit,
}

/// Saves a field's text into `settings`; text that does not parse keeps the old value.
fn commit(field: Field, text: &str, settings: &mut PathSettings) {
    match field {
        Field::Snap => {
            if let Some(m) = parse_snap(text.trim().parse().ok()) {
                settings.snap_m = m;
            }
        }
        Field::Limit => {
            if let Some(limit) = parse_limit(text) {
                settings.tile_limit = limit;
            }
        }
    }
}

fn commit_field(focus: &mut Option<(Field, TextField)>, settings: &mut PathSettings) {
    if let Some((field, text)) = focus.take() {
        commit(field, &text.text(), settings);
    }
}

/// Starts typing over a field's saved value.
fn field_text(field: Field, settings: &PathSettings) -> TextField {
    let (text, accepts): (_, fn(&[char], char) -> bool) = match field {
        Field::Snap => (settings.snap_m.to_string(), text_field::is_decimal),
        Field::Limit => (settings.tile_limit.to_string(), |_, c| c.is_ascii_digit()),
    };
    TextField::new(&text, FIELD_MAX, accepts, 0.0)
}

/// What the window keeps clear of: the Debug pill's place, the bar when open and the attribution.
#[derive(Clone, Copy, Debug)]
pub struct Chrome {
    /// Where the window's right side goes.
    pub right: f32,
    pub pill: Rect,
    pub bar: Rect,
    pub attribution: Rect,
}

/// The open window: at the top, 300 wide, as tall as its content up to the space there is;
/// 8 under the bar and 8 above the attribution when it shares columns with them.
pub fn window_rect(screen: Vec2, content_h: f32, chrome: &Chrome) -> Rect {
    let x = chrome.right - WIDTH;
    let top = if chrome.bar.right() + 8.0 > x {
        chrome.bar.bottom() + 8.0
    } else {
        MARGIN
    };
    let bottom = if chrome.attribution.right() > x {
        chrome.attribution.y - 8.0
    } else {
        screen.y - MARGIN
    };
    Rect::new(x, top, WIDTH, content_h.min(bottom - top).max(0.0))
}

pub struct DebugUi {
    open: bool,
    /// Whether the list of pages is open.
    listing: bool,
    pub settings: Settings,
    /// The settings last read from or written to the config file.
    saved: Settings,
    /// Whether changed settings go to the config file: not in the editor.
    saves: bool,
    /// How many areas a new player finds closed, for the Areas page.
    pub closed_areas: usize,
    /// How many areas there are, merged ones as one.
    pub areas: usize,
    /// How many shops, and how many restaurants, have a position and how many have none.
    pub places: [[usize; 2]; 2],
    /// Start and end as clicked, and the last pathfind result, for drawing on the map.
    pub pathfind: Pathfind,
    /// "Load visible z14" was pressed and not yet taken.
    load_visible: bool,
    /// How far the body is scrolled, in pixels.
    scroll: f32,
    /// Last frame's content height (header, body and padding), which sizes the card.
    content_h: f32,
    /// The number field being typed in, and its text.
    focus: Option<(Field, TextField)>,
    /// The Debug pill or, when open, the window, as last drawn: the map ignores the mouse over it
    /// and the hover card keeps clear of it.
    pub rect: Rect,
    /// The tooltip under the mouse at the last draw.
    pub tip: Option<Tip>,
}

impl DebugUi {
    /// The settings in `debug_config.json`, or defaults when it is missing or unreadable.
    pub fn load() -> Self {
        let settings = std::fs::read_to_string(CONFIG_PATH)
            .map(|text| parse_config(&text))
            .unwrap_or_default();
        DebugUi {
            open: false,
            listing: false,
            settings,
            saved: settings,
            saves: true,
            closed_areas: 0,
            areas: 0,
            places: [[0, 0]; 2],
            pathfind: Pathfind::default(),
            load_visible: false,
            scroll: 0.0,
            // Full height until the first draw measures it.
            content_h: f32::MAX,
            focus: None,
            rect: Rect::default(),
            tip: None,
        }
    }

    /// As `load`, but with every display on the map off and never saved, for the editor.
    pub fn for_editor() -> Self {
        let mut ui = DebugUi::load();
        ui.saves = false;
        ui.hide_all();
        ui
    }

    /// Opens the window on `page` without saving it, for smoke UI screenshots.
    pub fn open_on(&mut self, page: Page) {
        self.open = true;
        self.settings.page = page;
        self.settings.show_areas |= page == Page::Areas;
        if page == Page::Shops {
            self.settings.show_places = [true; 2];
        }
        self.saved = self.settings;
    }

    /// Opens the list of pages, for screenshots.
    pub fn list_pages(&mut self) {
        self.listing = true;
    }

    /// Counts the shops and the restaurants.
    pub fn count_places(&mut self, world: &World) {
        self.places = PlaceKind::ALL.map(|kind| {
            let placed = kind.placed(world).count();
            [placed, kind.all(world).count() - placed]
        });
    }

    /// Whether its open list keeps the mouse and the wheel from everything else.
    pub fn covers(&self) -> bool {
        self.listing
    }

    /// Turns every display on the map off and clears the pathfind.
    pub fn hide_all(&mut self) {
        self.settings.show_graph = false;
        self.settings.show_tiles = false;
        self.settings.show_areas = false;
        self.settings.show_places = [false; 2];
        self.pathfind.clear_all();
    }

    /// Whether the Tiles page, which shows `TileCounts`, is on screen.
    pub fn wants_tile_counts(&self) -> bool {
        self.open && self.settings.page == Page::Tiles
    }

    /// Whether "Load visible z14" was pressed since the last call.
    pub fn take_load_visible(&mut self) -> bool {
        std::mem::take(&mut self.load_visible)
    }

    /// Advances a loading pathfind run; returns the z14 tiles to request now. `state` gives
    /// any z14 tile's state. The search runs only once no tile it waits for is loading.
    pub fn step_pathfind(
        &mut self,
        graph: &StreetGraph,
        state: impl Fn(TileId) -> CellState,
    ) -> Vec<TileId> {
        self.pathfind.step(graph, state)
    }

    /// Whether Esc is this window's: it closes the list of pages, cancels a pick or leaves
    /// a number field.
    pub fn wants_esc(&self) -> bool {
        self.listing || self.pathfind.picking.is_some() || self.focus.is_some()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Back to the pill, as its X does.
    pub fn close(&mut self) {
        self.open = false;
        self.listing = false;
        self.pathfind.picking = None;
    }

    /// The bar's button opened the Esc menu: the field being typed in is committed, as by any press,
    /// and a pick cancelled, so the keys are the menu's.
    pub fn menu_opened(&mut self) {
        commit_field(&mut self.focus, &mut self.settings.pathfind);
        self.pathfind.picking = None;
    }

    /// Takes this frame's input for picking: Esc or a right press cancels, `map_click` (a world
    /// point clicked on the map, if any) sets the point being picked. Call before drawing the
    /// pathfind, so a new marker shows the same frame.
    pub fn pick(&mut self, map_click: Option<(f64, f64)>) {
        if self.listing {
            return;
        }
        let pathfind = &mut self.pathfind;
        if is_key_pressed(KeyCode::Escape) || is_mouse_button_pressed(MouseButton::Right) {
            pathfind.picking = None;
        }
        if let (Some(end), Some(world)) = (pathfind.picking, map_click) {
            pathfind.points[end as usize] = Some(world);
            pathfind.picking = None;
        }
    }

    /// Typed characters, Backspace, Enter (commit) and Esc (cancel) for the focused field.
    fn type_into_field(&mut self) {
        // Drained every frame, so keys typed while no field is focused never arrive later.
        let typed: Vec<char> = std::iter::from_fn(get_char_pressed).collect();
        let Some((field, text)) = &mut self.focus else {
            return;
        };
        if let Some(copied) = text.step(&Keys::read(typed), get_time()) {
            miniquad::window::clipboard_set(&copied);
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            commit(*field, &text.text(), &mut self.settings.pathfind);
            self.focus = None;
        } else if is_key_pressed(KeyCode::Escape) {
            self.focus = None;
        }
    }

    /// Draws the Debug pill, or the window when open, and takes their clicks; saves the settings
    /// when they changed.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        graph: &StreetGraph,
        zoom: f64,
        tiles: &TileCounts,
        font: &LabelFont,
        chrome: Chrome,
        screen: Vec2,
        input: Input,
        wheel: f32,
    ) {
        self.type_into_field();
        self.listing &= !is_key_pressed(KeyCode::Escape);
        self.tip = None;

        if !self.open {
            self.rect = chrome.pill;
            let hovered = chrome.pill.contains(input.mouse);
            ui::draw_debug_pill(font, chrome.pill, hovered);
            self.tip = (hovered && chrome.pill.w == ui::ICON_PILL_W)
                .then(|| Tip::under(chrome.pill, ui::DEBUG_LABEL));
            if hovered && input.pressed {
                self.open = true;
            }
        } else {
            let measure = font.measurer();
            let font = Some(font);
            self.window(
                graph,
                zoom,
                tiles,
                font,
                &measure,
                chrome,
                screen,
                input,
                wheel,
                get_time(),
            );
        }

        if self.saves && self.settings != self.saved {
            self.saved = self.settings;
            if let Err(error) = std::fs::write(CONFIG_PATH, config_json(&self.settings)) {
                eprintln!("could not save {CONFIG_PATH}: {error}");
            }
        }
    }

    /// Lays out the open window and takes its input; with a font it also draws it. Returns every
    /// control's rect (header first, body as scrolled) for layout tests.
    #[allow(clippy::too_many_arguments)]
    fn window(
        &mut self,
        graph: &StreetGraph,
        zoom: f64,
        tiles: &TileCounts,
        font: Option<&LabelFont>,
        measure: Measure,
        chrome: Chrome,
        screen: Vec2,
        input: Input,
        wheel: f32,
        now: f64,
    ) -> Vec<Rect> {
        let rect = window_rect(screen, self.content_h, &chrome);
        self.rect = rect;
        if font.is_some() {
            ui::card(rect);
        }
        let inner = Rect::new(rect.x + PAD, rect.y + PAD, rect.w - 2.0 * PAD, 0.0);
        let listing = self.listing;
        let (over, wheel) = if listing {
            (input, 0.0)
        } else {
            (NO_INPUT, wheel)
        };
        let input = if listing { NO_INPUT } else { input };

        let mut head = Column::new(inner, rect, input, font, measure);
        let title = head.take(CONTROL_H);
        let title_y = title.y + title.h / 2.0;
        head.text("Debug", title.x, title_y, ui::strong(style::TEXT));
        let close = Rect::new(title.right() - CONTROL_H, title.y, CONTROL_H, CONTROL_H);
        if head.icon_button(close, Icon::Close, "Close") {
            self.close();
        }
        let pages = Rect::new(title.x + 84.0, title.y, 156.0, CONTROL_H);
        let page = self.settings.page;
        self.listing |= head.value_button(pages, page.label(), Icon::ChevronDown, listing);
        head.gap(12.0);

        // The body scrolls inside the card under the header.
        let body_top = head.y;
        let clip_h = (rect.bottom() - PAD - body_top).max(0.0);
        let clip = Rect::new(rect.x, body_top, rect.w, clip_h);
        let body_h = self.content_h - (body_top - rect.y) - PAD;
        if wheel != 0.0 && rect.contains(input.mouse) {
            self.scroll -= wheel.signum() * SCROLL_STEP;
        }
        self.scroll = self.scroll.clamp(0.0, (body_h - clip.h).max(0.0));

        if font.is_some() {
            ui::scissor(Some(clip));
        }
        let start = Rect::new(inner.x, body_top - self.scroll, inner.w, 0.0);
        let mut col = Column::new(start, clip, input, font, measure);
        let (settings, pathfind) = (&mut self.settings, &mut self.pathfind);
        match settings.page {
            Page::Graph => graph_page(&mut col, settings, graph, zoom),
            Page::Pathfind => {
                pathfind_page(&mut col, settings, pathfind, &mut self.focus, graph, now)
            }
            Page::Tiles => {
                let by_pathfind = pathfind.requested.len();
                self.load_visible |= tiles_page(&mut col, settings, tiles, by_pathfind);
            }
            Page::Areas => areas_page(&mut col, settings, self.areas, self.closed_areas),
            Page::Shops => shops_page(&mut col, settings, self.places),
        }
        self.content_h = col.y - start.y + (body_top - rect.y) + PAD;

        if font.is_some() {
            ui::scissor(None);
        }
        self.tip = head.tooltip.or(col.tooltip);
        if listing {
            let list = List {
                anchor: pages,
                names: &Page::ALL.map(Page::label),
                chosen: page as usize,
                first: None,
            };
            let row = list.show(screen.y, font, measure, over.mouse, 0.0).hovered;
            if over.pressed {
                self.listing = false;
                if let Some(row) = row {
                    self.settings.page = Page::ALL[row];
                    self.scroll = 0.0;
                }
            }
        }
        let controls = head.controls.iter().chain(&col.controls);
        controls.map(|(r, _)| *r).collect()
    }
}

/// A row with a status dot (or a hollow ring when `hollow`) before `label` and `count` right.
fn dot_line(col: &mut Column, rgb: u32, hollow: bool, label: &str, count: &str) {
    let r = col.take(20.0);
    let cy = r.y + r.h / 2.0;
    if col.font.is_some() {
        let c = vec2(r.x + 4.0, cy);
        if hollow {
            draw_circle_lines(c.x, c.y, 3.5, 1.0, hex(rgb));
        } else {
            ui::status_dot(c, rgb);
        }
    }
    col.text(label, r.x + 16.0, cy, body(style::TEXT));
    col.text_right(count, r.right(), cy, body(style::TEXT_MUTED));
}

/// A filter section: `title` with All and None buttons, then a two-column grid of switches for
/// `items` (label, index into `values`).
fn filter_section(col: &mut Column, title: &str, values: &mut [bool], items: &[(&str, usize)]) {
    let row = col.take(CONTROL_H);
    if let Some(font) = col.font {
        let line = ui::baseline(row.y + row.h / 2.0, ui::CAPTION);
        ui::heading(font, title, row.x, line);
    }
    let labels = ["All", "None"].map(|label| (label, ButtonKind::Secondary));
    let widths = labels.map(|(l, _)| button_width(l, col.measure) + 8.0);
    let width = widths.iter().sum::<f32>() - 8.0;
    if let Some(i) = col.buttons_at(row.right() - width, row.y, &labels) {
        for &(_, n) in items {
            values[n] = i == 0;
        }
    }
    let cell_w = (col.w - 8.0) / 2.0;
    for pair in items.chunks(2) {
        col.gap(4.0);
        let row = col.take(CONTROL_H);
        for (k, &(label, n)) in pair.iter().enumerate() {
            let r = Rect::new(row.x + k as f32 * (cell_w + 8.0), row.y, cell_w, row.h);
            col.switch_in(r, label, &mut values[n]);
        }
    }
}

/// The Filters row and, when open, the Levels, Classes and Paths sections for `filter`.
fn filters(col: &mut Column, open: &mut bool, filter: &mut GraphFilter) -> bool {
    col.collapsible("Filters", "Levels · Classes · Paths", open);
    if !*open {
        return false;
    }
    let items = RoadClass::ALL.map(|class| (class.label(), class as usize));
    let (classes, paths) = items.split_at(FIRST_PATH);
    col.gap(8.0);
    filter_section(col, "Levels", &mut filter.levels, &LEVELS);
    col.gap(12.0);
    filter_section(col, "Classes", &mut filter.classes, classes);
    col.gap(12.0);
    filter_section(col, "Paths", &mut filter.classes, paths);
    true
}

/// Below z14 the page says to zoom in, as the overlay is hidden there.
fn graph_page(col: &mut Column, settings: &mut Settings, graph: &StreetGraph, zoom: f64) {
    col.switch_row("Show roads and nodes", &mut settings.show_graph);
    col.gap(4.0);
    let (nodes, edges) = (graph.node_count(), graph.edge_count());
    let counts = format!("{nodes} nodes · {edges} edges");
    col.line(&counts, style::TEXT_MUTED, None);
    if zoom < 14.0 {
        col.line("Zoom in to see the graph", style::TEXT_MUTED, None);
    }

    col.gap(12.0);
    col.heading("Legend");
    let nodes = [
        ("Junction (3+)", style::GRAPH_GROUND, JUNCTION_RADIUS),
        ("Node", style::GRAPH_GROUND, NODE_RADIUS),
        ("Incomplete", style::GRAPH_INCOMPLETE, JUNCTION_RADIUS),
    ];
    let edges = [
        ("Ground", style::GRAPH_GROUND),
        ("Bridge", style::GRAPH_BRIDGE),
        ("Tunnel", style::GRAPH_TUNNEL),
    ];
    let half = col.w / 2.0;
    for ((edge, edge_rgb), (node, node_rgb, radius)) in edges.into_iter().zip(nodes) {
        let r = col.take(20.0);
        let cy = r.y + r.h / 2.0;
        if col.font.is_some() {
            let edge = pixel::round_rect(Rect::new(r.x, cy - 1.5, 16.0, 3.0));
            draw_rectangle(edge.x, edge.y, edge.w, edge.h, hex(edge_rgb));
            draw_circle(r.x + half + 8.0, cy, radius, hex(node_rgb));
        }
        col.text(edge, r.x + 24.0, cy, body(style::TEXT));
        col.text(node, r.x + half + 24.0, cy, body(style::TEXT));
    }

    col.gap(12.0);
    filters(col, &mut settings.filters_open, &mut settings.filter);
}

/// Numbered steps: points, settings, run. Searches only on Start pathfind; then the run loads
/// tiles each frame (`DebugUi::step_pathfind`) until it ends, is cancelled or cleared.
fn pathfind_page(
    col: &mut Column,
    settings: &mut Settings,
    state: &mut Pathfind,
    focus: &mut Option<(Field, TextField)>,
    graph: &StreetGraph,
    now: f64,
) {
    col.heading("1 · Points");
    col.gap(4.0);
    let button_w = ["Set start", "Set end", "Cancel"]
        .map(|l| button_width(l, col.measure))
        .into_iter()
        .fold(0.0, f32::max);
    for (end, label) in [(End::Start, "Set start"), (End::End, "Set end")] {
        if end == End::End {
            col.gap(8.0);
        }
        let row = col.take(CONTROL_H);
        let (label, kind) = if state.picking == Some(end) {
            ("Cancel", ButtonKind::Armed)
        } else {
            (label, ButtonKind::Secondary)
        };
        if col.button(Rect::new(row.x, row.y, button_w, CONTROL_H), label, kind) {
            state.toggle_pick(end);
        }
        let x = row.x + button_w + 12.0;
        let cy = row.y + row.h / 2.0;
        if col.font.is_some() {
            let rgb = [style::PATH_START, style::PATH_END][end as usize];
            ui::status_dot(vec2(x + 4.0, cy), rgb);
        }
        col.text(state.status(end), x + 16.0, cy, body(style::TEXT_MUTED));
    }

    col.gap(12.0);
    col.heading("2 · Settings");
    col.gap(4.0);
    let row = col.take(CONTROL_H);
    let cy = row.y + row.h / 2.0;
    let mut x = row.x;
    let mut touched = None;
    for (field, label, unit) in [(Field::Snap, "Snap", "m"), (Field::Limit, "Tile limit", "")] {
        col.text(label, x, cy, body(style::TEXT));
        x += col.width(label) + 8.0;
        let r = Rect::new(x, row.y, FIELD_W, CONTROL_H);
        let saved = field_text(field, &settings.pathfind);
        let typed = focus.as_ref().filter(|(f, _)| *f == field);
        let typed = typed.map(|(_, text)| text);
        // The caret doesn't blink here.
        if let Some(touch) = col.field(r, &saved.text(), typed, 0.0) {
            let text = typed.is_none().then_some(saved);
            touched = Some((field, touch, text));
        }
        x += FIELD_W + 4.0;
        col.text(unit, x, cy, body(style::TEXT_SUBTLE));
        x += col.width(unit) + 16.0;
    }
    // A press anywhere else commits the field being typed in; a press on a field focuses it.
    let same = matches!(touched, Some((_, _, None)));
    if col.input.pressed && !same {
        commit_field(focus, &mut settings.pathfind);
    }
    if let Some((field, touch, text)) = touched {
        if let Some(text) = text {
            *focus = Some((field, text));
        }
        if let Some((_, text)) = focus {
            text.touch(touch, now);
        }
        state.picking = None;
    }

    col.gap(12.0);
    col.heading("3 · Run");
    col.gap(4.0);
    let mut labels = vec![("Start pathfind", ButtonKind::Primary)];
    if state.is_loading() {
        labels.push(("Cancel", ButtonKind::Secondary));
    }
    match col.buttons(&labels) {
        Some(0) => state.start(graph, &settings.pathfind),
        Some(_) => state.cancel(),
        None => {}
    }
    let tiles = state
        .search
        .as_ref()
        .and_then(|s| s.progress)
        .map(|(n, limit)| {
            col.gap(8.0);
            let done = n.min(limit) as f32;
            let left = limit as f32 - done;
            col.progress(&[(done, style::ACCENT), (left, style::HAIRLINE)]);
            col.gap(4.0);
            format!("{n} / {limit} tiles")
        });
    if let Some(run) = state.run() {
        let right_w = tiles.as_ref().map_or(0.0, |t| col.width(t) + 8.0);
        let lines = ui::wrap(&run.message, col.w - right_w, &|s| col.width(s));
        for (i, line) in lines.iter().enumerate() {
            let right = tiles.as_deref().filter(|_| i == 0);
            col.line(line, style::TEXT_MUTED, right);
        }
        if let Some(path) = run.path.as_ref().filter(|p| !p.points.is_empty()) {
            let partial = if path.stop == Stop::Arrived {
                ""
            } else {
                " (partial)"
            };
            let (length, nodes) = (path.length_m, path.nodes);
            let summary = format!("{length:.0} m · {nodes} nodes{partial}");
            col.line(&summary, style::TEXT, None);
        }
    }

    // "Clear all" first: "Clear path" comes and goes, and a second click on its place must not
    // wipe the points.
    let mut labels = Vec::new();
    if state.search.is_some() || state.points.iter().any(Option::is_some) {
        labels.push(("Clear all", ButtonKind::Secondary));
    }
    if state.search.is_some() {
        labels.push(("Clear path", ButtonKind::Secondary));
    }
    if !labels.is_empty() {
        col.gap(12.0);
        match col.buttons(&labels) {
            Some(0) => state.clear_all(),
            Some(_) => state.clear_path(),
            None => {}
        }
    }

    col.gap(12.0);
    let filter = &mut settings.pathfind.filter;
    if filters(col, &mut settings.filters_open, filter) {
        col.gap(12.0);
        let copy = [("Copy from Graph", ButtonKind::Secondary)];
        if col.buttons(&copy).is_some() {
            settings.copy_graph_filter();
        }
    }
}

/// Returns whether "Load visible z14" was pressed; with no tile to load or over `MAX_ON_SCREEN`
/// tiles it is hidden.
/// `by_pathfind` is how many tiles pathfind requested this session.
fn tiles_page(
    col: &mut Column,
    settings: &mut Settings,
    tiles: &TileCounts,
    by_pathfind: usize,
) -> bool {
    col.switch_row("Show tiles", &mut settings.show_tiles);

    col.gap(12.0);
    col.heading("z14 tiles (graph cells)");
    col.gap(4.0);
    let rows = [
        (CellState::InGraph, "In graph", Some(tiles.in_graph)),
        (CellState::Loading, "Loading", Some(tiles.loading)),
        (CellState::Failed, "Failed", Some(tiles.failed)),
        (
            CellState::NotRequested,
            "Not requested (on screen)",
            tiles.not_requested,
        ),
    ];
    col.progress(&rows.map(|(state, _, n)| (n.unwrap_or(0) as f32, state.rgb())));
    col.gap(4.0);
    for (state, label, n) in rows {
        let count = n.map_or("-".to_string(), |n| n.to_string());
        dot_line(col, state.rgb(), false, label, &count);
    }
    // Hollow: it overlaps the rows above rather than adding to them.
    let (label, count) = ("Requested by pathfind", by_pathfind.to_string());
    dot_line(col, style::TEXT_SUBTLE, true, label, &count);

    match tiles.not_requested {
        Some(0) => false,
        Some(n) => {
            col.gap(12.0);
            let load = &*format!("Load visible z14 ({n})");
            col.buttons(&[(load, ButtonKind::Secondary)]).is_some()
        }
        None => {
            col.gap(12.0);
            let on_screen = tiles.on_screen;
            let zoom_in =
                format!("Zoom in to load: {on_screen} tiles on screen, at most {MAX_ON_SCREEN}");
            col.wrapped(&zoom_in, style::TEXT_MUTED);
            false
        }
    }
}

/// The Shops page: for the shops and the restaurants the switch, and how many are on the map and not
/// (`counts`).
fn shops_page(col: &mut Column, settings: &mut Settings, counts: [[usize; 2]; 2]) {
    let labels = ["Show shops", "Show restaurants"];
    for (i, shown) in settings.show_places.iter_mut().enumerate() {
        if i > 0 {
            col.gap(12.0);
        }
        col.switch_row(labels[i], shown);
        col.gap(12.0);
        let [placed, unplaced] = counts[i].map(|n| n.to_string());
        dot_line(col, style::TEXT, false, "On the map", &placed);
        let none = "Without a position";
        dot_line(col, style::TEXT_SUBTLE, true, none, &unplaced);
    }
}

fn areas_page(col: &mut Column, settings: &mut Settings, areas: usize, closed: usize) {
    col.switch_row("Show areas", &mut settings.show_areas);
    col.gap(12.0);
    let open = (areas - closed).to_string();
    dot_line(col, style::TEXT_SUBTLE, true, "Open from the start", &open);
    let r = col.take(20.0);
    let cy = r.y + r.h / 2.0;
    if col.font.is_some() {
        art::draw_picture(Picture::LockSmall, Rect::new(r.x, cy - 6.0, 10.0, 12.0));
    }
    col.text("With unlock conditions", r.x + 16.0, cy, body(style::TEXT));
    col.text_right(&closed.to_string(), r.right(), cy, body(style::TEXT_MUTED));
}

#[cfg(test)]
mod tests {
    use super::*;
    use osm_walker::entity::Position;
    use osm_walker::pathfind::TILE_LIMIT;
    use std::collections::HashMap;

    use crate::ui::tests::fake_measure;

    /// The chrome around the window at `screen`.
    fn chrome_at(screen: Vec2) -> Chrome {
        let corners = crate::ui::corners(screen, &fake_measure, Some("60 fps · z15.00"));
        Chrome {
            pill: corners.debug,
            bar: crate::game_panel::bar_rect(screen, Some(corners.debug)),
            attribution: corners.attribution,
            right: crate::side_panel::layout(screen, 0.0).tabs[0].x - 8.0,
        }
    }

    /// The Pathfind state with the first `points` points set and, when `started`, after a press
    /// on Start pathfind: a message with a point missing, else a loading run.
    fn pathfind(points: usize, started: bool) -> Pathfind {
        let mut state = Pathfind::default();
        state.points[..points].fill(Some((0.5, 0.5)));
        if started {
            state.start(&StreetGraph::default(), &PathSettings::default());
        }
        state
    }

    /// The open window's rect and controls on `page`, laid out twice so the card has its height.
    fn laid_out(
        page: Page,
        filters_open: bool,
        screen: Vec2,
        pathfind: Pathfind,
        not_requested: Option<usize>,
    ) -> (Rect, Vec<Rect>, Rect) {
        let mut ui = DebugUi::load();
        ui.settings.page = page;
        ui.settings.filters_open = filters_open;
        ui.pathfind = pathfind;
        ui.open = true;
        let chrome = chrome_at(screen);
        let graph = StreetGraph::default();
        let tiles = TileCounts {
            not_requested,
            ..TileCounts::default()
        };
        let input = Input {
            mouse: vec2(-1.0, -1.0),
            pressed: false,
        };
        let mut lay = || {
            ui.window(
                &graph,
                15.0,
                &tiles,
                None,
                &fake_measure,
                chrome,
                screen,
                input,
                0.0,
                0.0,
            )
        };
        lay();
        let controls = lay();
        let rect = ui.rect;
        let body_top = rect.y + PAD + CONTROL_H + 12.0;
        let clip = Rect::new(rect.x, body_top, rect.w, rect.bottom() - PAD - body_top);
        (rect, controls, clip)
    }

    fn apart(a: Rect, b: Rect) -> bool {
        a.right() + 4.0 <= b.x
            || b.right() + 4.0 <= a.x
            || a.bottom() + 4.0 <= b.y
            || b.bottom() + 4.0 <= a.y
    }

    #[test]
    fn every_page_lays_out_inside_the_window() {
        let mut cases = vec![(Page::Graph, 0, false, Some(12))];
        cases.extend([Some(0), Some(1), None].map(|n| (Page::Tiles, 0, false, n)));
        cases.extend([Page::Areas, Page::Shops].map(|page| (page, 0, false, None)));
        for points in 0..=2 {
            cases.extend([false, true].map(|run| (Page::Pathfind, points, run, Some(12))));
        }
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0)] {
            let screen_rect = Rect::new(0.0, 0.0, screen.x, screen.y);
            for &(page, points, run, to_load) in &cases {
                for filters_open in [false, true] {
                    let case = format!(
                        "{page:?} filters {filters_open} at {screen}, {points} points, run {run}, \
                         to load {to_load:?}"
                    );
                    let state = pathfind(points, run);
                    let (rect, controls, clip) =
                        laid_out(page, filters_open, screen, state, to_load);
                    assert!(screen_rect.contains(rect.point()), "{case}");
                    assert!(
                        rect.right() <= screen.x && rect.bottom() <= screen.y,
                        "{case}"
                    );
                    assert!(rect.h > 120.0, "{case}: {rect:?}");
                    for (i, &a) in controls.iter().enumerate() {
                        assert!(a.h >= 24.0, "{case}: {a:?} too small to hit");
                        assert!(
                            a.x >= rect.x + PAD && a.right() <= rect.right() - PAD + 0.01,
                            "{case}: {a:?}"
                        );
                        if i < 2 {
                            assert!(
                                rect.contains(a.point()) && a.bottom() <= clip.y,
                                "{case}: header {a:?}"
                            );
                        }
                        for &b in &controls[i + 1..] {
                            assert!(apart(a, b), "{case}: {a:?} and {b:?} closer than 4 px");
                        }
                    }
                    // The body starts under the header.
                    assert!(controls.len() > 2, "{case}");
                    assert!(controls[2].y >= clip.y, "{case}");
                }
            }
        }
    }

    #[test]
    fn open_filters_add_switches() {
        let screen = vec2(800.0, 600.0);
        let count = |open| {
            let state = Pathfind::default();
            laid_out(Page::Graph, open, screen, state, Some(0)).1.len()
        };
        // Every level and class gets a switch, plus All and None per section.
        assert_eq!(count(true) - count(false), 3 + RoadClass::ALL.len() + 3 * 2);
    }

    #[test]
    fn pathfind_page_is_pinned() {
        let screen = vec2(800.0, 600.0);
        let rows = |points| {
            let (rect, controls, _) =
                laid_out(Page::Pathfind, false, screen, pathfind(points, false), None);
            // After the close button and the pages.
            let ys: Vec<f32> = controls[2..].iter().map(|r| r.y).collect();
            (rect, ys)
        };
        // Set start, Set end, Snap, Tile limit, Start pathfind, (Clear all,) Filters.
        assert_eq!(
            rows(0),
            (
                Rect::new(448.0, 92.0, 300.0, 308.0),
                vec![164.0, 200.0, 260.0, 260.0, 320.0, 360.0]
            )
        );
        for points in [1, 2] {
            assert_eq!(
                rows(points),
                (
                    Rect::new(448.0, 92.0, 300.0, 348.0),
                    vec![164.0, 200.0, 260.0, 260.0, 320.0, 360.0, 400.0]
                )
            );
        }
    }

    #[test]
    fn clear_buttons_show_only_with_something_to_clear() {
        let screen = vec2(800.0, 600.0);
        let away = vec2(-1.0, -1.0);
        let controls = |state| laid_out(Page::Pathfind, false, screen, state, None).1;
        let bare = controls(pathfind(0, false)).len();
        let mut picking = Pathfind::default();
        picking.toggle_pick(End::Start);
        assert_eq!(controls(picking).len(), bare, "picking alone");
        assert_eq!(controls(pathfind(1, false)).len(), bare + 1, "Clear all");
        // A message alone is a run.
        assert_eq!(controls(pathfind(0, true)).len(), bare + 2, "both");

        let mut ui = open_on(Page::Pathfind, false);
        ui.pathfind = pathfind(2, true);
        ui.pathfind.cancel();
        let before = frame(&mut ui, away, false, 0.0);
        let [clear_all, clear_path, _filters] = before[7..] else {
            panic!("{before:?}");
        };
        assert_eq!((clear_all.x, clear_all.y), (460.0, clear_path.y));
        assert!(clear_path.x > clear_all.right());

        frame(&mut ui, clear_path.center(), true, 0.0);
        assert!(ui.pathfind.run().is_none());
        let after = frame(&mut ui, away, false, 0.0);
        assert_eq!(after.len(), bare + 1);
        // Only the run's lines above it are gone.
        assert_eq!(
            after[7],
            Rect {
                y: 360.0,
                ..clear_all
            }
        );
        // A second click on the same place keeps the points.
        frame(&mut ui, clear_path.center(), true, 0.0);
        assert!(ui.pathfind.points.iter().all(Option::is_some));

        // It may have opened Filters, which `frame` lays out at another size.
        ui.settings.filters_open = false;
        frame(&mut ui, after[7].center(), true, 0.0);
        assert_eq!(ui.pathfind.points, [None, None]);
        assert_eq!(frame(&mut ui, away, false, 0.0).len(), bare);
    }

    #[test]
    fn load_visible_shows_only_with_tiles_to_load() {
        let screen = vec2(800.0, 600.0);
        let tiles = |to_load| {
            let state = Pathfind::default();
            let (rect, controls, _) = laid_out(Page::Tiles, false, screen, state, to_load);
            (rect.bottom(), controls.len())
        };
        // Close, pages and "Show tiles".
        assert_eq!(tiles(Some(0)), (326.0, 3));
        assert_eq!(tiles(Some(1)), (366.0, 4));
        let (bottom, controls) = tiles(None);
        assert!(bottom > 326.0 && controls == 3, "{bottom}");
    }

    #[test]
    fn window_stays_clear_of_the_bar_and_attribution() {
        for (screen, y) in [
            (vec2(800.0, 600.0), 92.0),
            (vec2(480.0, 360.0), 92.0),
            (vec2(1200.0, 900.0), 12.0),
        ] {
            let chrome = chrome_at(screen);
            for content_h in [100.0, 400.0, f32::MAX] {
                let r = window_rect(screen, content_h, &chrome);
                assert_eq!((r.y, r.right()), (y, chrome.right), "{screen}");
                assert!(
                    r.h <= content_h && r.bottom() <= screen.y - MARGIN,
                    "{screen}"
                );
                for other in [chrome.bar, chrome.attribution] {
                    assert!(apart(r, other), "{screen}: {r:?} {other:?}");
                }
            }
        }
    }

    #[test]
    fn beside_the_side_panel_the_window_covers_neither_it_nor_its_tab() {
        for (screen, p) in [
            (vec2(800.0, 600.0), 0.0),
            (vec2(800.0, 600.0), 0.5),
            (vec2(800.0, 600.0), 1.0),
            (vec2(480.0, 360.0), 0.0),
        ] {
            let side = crate::side_panel::layout(screen, p);
            let mut chrome = chrome_at(screen);
            chrome.right = side.tabs[0].x - 8.0;
            let r = window_rect(screen, f32::MAX, &chrome);
            assert!(r.x >= 0.0, "{screen}, {p}: {r:?}");
            assert!(
                !side.covered().any(|c| c.overlaps(&r)),
                "{screen}, {p}: {r:?}"
            );
        }
    }

    /// `field` with `text` typed over its value.
    fn typing(field: Field, text: &str) -> (Field, TextField) {
        let mut typed = field_text(field, &PathSettings::default());
        typed.select_all();
        let keys = Keys {
            typed: text.chars().collect(),
            ..Keys::default()
        };
        typed.step(&keys, 0.0);
        (field, typed)
    }

    #[test]
    fn number_fields_take_digits_and_commit_or_keep() {
        let mut settings = PathSettings::default();
        for (field, typed, text) in [
            (Field::Snap, "1a2.5.x", "12.5"),
            (Field::Limit, "3.14159265", "314159"),
        ] {
            assert_eq!(typing(field, typed).1.text(), text);
        }

        commit(Field::Snap, "12.5", &mut settings);
        commit(Field::Limit, "40", &mut settings);
        assert_eq!((settings.snap_m, settings.tile_limit), (12.5, 40));
        for bad in ["", ".", "1.2.3"] {
            commit(Field::Snap, bad, &mut settings);
            commit(Field::Limit, bad, &mut settings);
        }
        assert_eq!((settings.snap_m, settings.tile_limit), (12.5, 40));
        assert_eq!(field_text(Field::Snap, &settings).text(), "12.5");
        assert_eq!(field_text(Field::Limit, &settings).text(), "40");
    }

    #[test]
    fn filters_open_round_trips_and_falls_back() {
        let settings = Settings {
            filters_open: true,
            ..Settings::default()
        };
        let text = config_json(&settings);
        assert!(text.contains("\"filters_open\": true"), "{text}");
        assert_eq!(parse_config(&text), settings);
        assert!(!Settings::default().filters_open);
        assert!(!parse_config(r#"{"filters_open":"yes"}"#).filters_open);
    }

    #[test]
    fn config_round_trips() {
        let mut settings = Settings {
            show_graph: true,
            ..Settings::default()
        };
        settings.filter.levels[BRIDGE] = false;
        settings.filter.classes[RoadClass::Rail as usize] = false;
        settings.filter.classes[RoadClass::Steps as usize] = false;
        settings.pathfind.snap_m = 40.0;
        settings.pathfind.filter.levels[TUNNEL] = false;
        settings.pathfind.filter.classes[RoadClass::Major as usize] = false;

        let text = config_json(&settings);
        assert!(text.contains("\"Rail/transit\": false"), "{text}");
        assert!(text.contains("\"page\": \"Graph\""), "{text}");
        assert!(text.contains("\"pathfind\": {"), "{text}");
        assert!(text.contains("\"snap_m\": 40.0"), "{text}");
        assert_eq!(parse_config(&text), settings);

        settings.page = Page::Pathfind;
        let text = config_json(&settings);
        assert!(text.contains("\"page\": \"Pathfind\""), "{text}");
        assert_eq!(parse_config(&text), settings);

        settings.page = Page::Tiles;
        settings.show_tiles = true;
        settings.show_areas = true;
        settings.show_places = [true; 2];
        let text = config_json(&settings);
        assert!(text.contains("\"page\": \"Tiles\""), "{text}");
        assert!(text.contains("\"show_tiles\": true"), "{text}");
        assert_eq!(parse_config(&text), settings);
        assert_eq!(
            parse_config(&config_json(&Settings::default())),
            Settings::default()
        );
    }

    #[test]
    fn bad_config_falls_back_to_defaults_per_key() {
        for text in [
            "",
            "{",
            "[]",
            "null",
            r#"{"show_graph":1}"#,
            r#"{"show_tiles":"yes"}"#,
            r#"{"page":"Nope"}"#,
            r#"{"pathfind":[]}"#,
            r#"{"pathfind":{"snap_m":-3}}"#,
            r#"{"pathfind":{"snap_m":"x","levels":7}}"#,
        ] {
            assert_eq!(parse_config(text), Settings::default(), "{text}");
        }

        let partial = parse_config(
            r#"{"show_graph":true,"levels":{"Tunnel":false,"Bridge":"no"},"classes":[]}"#,
        );
        let mut want = Settings {
            show_graph: true,
            ..Settings::default()
        };
        want.filter.levels[TUNNEL] = false;
        assert_eq!(partial, want);

        let partial = parse_config(
            r#"{"pathfind":{"snap_m":12.5,"levels":{"Bridge":false},"classes":{"Steps":false,"Path":0}}}"#,
        );
        let mut want = Settings::default();
        want.pathfind.snap_m = 12.5;
        want.pathfind.filter.levels[BRIDGE] = false;
        want.pathfind.filter.classes[RoadClass::Steps as usize] = false;
        assert_eq!(partial, want);
        assert_eq!(Settings::default().pathfind.snap_m, 25.0);
    }

    #[test]
    fn copy_from_graph_is_a_saved_change() {
        let mut settings = Settings::default();
        settings.filter.classes[RoadClass::Rail as usize] = false;
        let saved = settings;

        settings.copy_graph_filter();
        assert_eq!(settings.pathfind.filter, settings.filter);
        assert_ne!(settings, saved);
        // A copy, not a link.
        settings.filter.levels[GROUND] = false;
        assert!(settings.pathfind.filter.levels[GROUND]);
        assert!(config_json(&settings).contains("\"pathfind\""));
    }

    #[test]
    fn take_load_visible_clears() {
        let mut ui = DebugUi::load();
        assert!(!ui.take_load_visible());
        ui.load_visible = true;
        assert!(ui.take_load_visible());
        assert!(!ui.take_load_visible());
    }

    #[test]
    fn picking_toggles_and_switches() {
        let mut state = Pathfind::default();
        assert_eq!(state.status(End::Start), "not set");
        state.toggle_pick(End::Start);
        assert_eq!(state.status(End::Start), "picking");
        state.toggle_pick(End::End);
        assert_eq!(state.picking, Some(End::End));
        state.toggle_pick(End::End);
        assert_eq!(state.picking, None);
        state.points[End::End as usize] = Some((0.5, 0.5));
        assert_eq!(state.status(End::End), "set");
    }

    const CELL: osm_walker::TileId = osm_walker::TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };

    /// A node `x`, `y` z18 pixels from `CELL`'s corner, and its world point.
    fn at(x: i64, y: i64) -> (osm_walker::cell::NodeId, (f64, f64)) {
        let id = osm_walker::cell::node_id(CELL.x as i64 * 4096 + x, CELL.y as i64 * 4096 + y);
        (id, osm_walker::graph::node_world(id))
    }

    type Ways = Vec<(RoadClass, Vec<osm_walker::cell::NodeId>)>;

    fn cell_of(tile: TileId, ways: Ways) -> osm_walker::cell::Cell {
        let ways = ways
            .into_iter()
            .map(|(class, nodes)| osm_walker::cell::Way {
                name: String::new(),
                level: 0,
                class,
                nodes,
            })
            .collect();
        osm_walker::cell::Cell {
            places: Vec::new(),
            tile,
            ways,
        }
    }

    /// A graph of one cell per entry (adding a tile twice would replace it).
    fn graph_of(cells: Vec<(osm_walker::TileId, Ways)>) -> StreetGraph {
        let mut graph = StreetGraph::default();
        for (tile, ways) in cells {
            graph.add_cell(cell_of(tile, ways));
        }
        graph
    }

    /// The cell `dx` cells east of `CELL`.
    fn east(dx: u32) -> TileId {
        TileId {
            x: CELL.x + dx,
            ..CELL
        }
    }

    /// Tile states as main.rs sees them: in the graph, else as `fetch` says, else not requested.
    fn states<'a>(
        graph: &'a StreetGraph,
        fetch: &'a HashMap<TileId, CellState>,
    ) -> impl Fn(TileId) -> CellState + 'a {
        |t| match fetch.get(&t) {
            _ if graph.has_cell(t) => CellState::InGraph,
            Some(&state) => state,
            None => CellState::NotRequested,
        }
    }

    /// A road east along y = 1000 from `CELL` (3000) to its edge with `east(1)`, and on from the
    /// `east(1)`/`east(2)` edge to 8600 in `east(2)`; start and end on it (the middle is left out).
    struct Road {
        west: Ways,
        far: Ways,
        start: (f64, f64),
        end: (f64, f64),
    }

    fn sample_road() -> Road {
        let (a, start) = at(3000, 1000);
        let (b, _) = at(3500, 1000);
        let (cut, _) = at(4096, 1000);
        let (cut2, _) = at(8192, 1000);
        let (e, end) = at(8500, 1000);
        let (e2, _) = at(8600, 1000);
        Road {
            west: vec![(RoadClass::Minor, vec![a, b, cut])],
            far: vec![(RoadClass::Minor, vec![cut2, e, e2])],
            start,
            end,
        }
    }

    #[test]
    fn a_run_keeps_the_points_of_its_press() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west)]);
        let fetch = HashMap::new();
        let mut state = Pathfind {
            points: [Some(road.start), Some(road.end)],
            ..Pathfind::default()
        };
        state.start(&graph, &PathSettings::default());
        // Moving the end onto the loaded road mid-run must not change what the run loads.
        state.points[1] = Some(at(3200, 1000).1);
        assert_eq!(state.step(&graph, states(&graph, &fetch)), vec![east(2)]);
        assert!(state.is_loading());
    }

    #[test]
    fn start_cancel_and_clears() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west)]);
        let fetch = HashMap::new();
        let mut settings = PathSettings::default();
        let mut state = Pathfind::default();

        state.start(&graph, &settings);
        assert!(!state.is_loading());
        assert_eq!(state.run().unwrap().message, "Set start and end first");

        state.points = [Some(road.start), Some(road.end)];
        state.start(&graph, &settings);
        assert!(state.is_loading());
        assert_eq!(
            state.search.as_ref().unwrap().progress,
            Some((0, TILE_LIMIT))
        );
        assert_eq!(state.run().unwrap().message, LOADING);
        // Settings changed mid-run do not reach it.
        settings.snap_m = 1.0;
        assert_eq!(
            state
                .search
                .as_ref()
                .unwrap()
                .loader
                .as_ref()
                .unwrap()
                .settings()
                .snap_m,
            25.0
        );

        let fetched = state.step(&graph, states(&graph, &fetch));
        assert_eq!(fetched, vec![east(2)]);
        assert_eq!(
            state.search.as_ref().unwrap().progress,
            Some((1, TILE_LIMIT))
        );
        assert!(state.requested.contains(&east(2)));
        state.cancel();
        assert!(!state.is_loading());
        assert_eq!(state.run().unwrap().message, "Cancelled");
        assert!(state.step(&graph, states(&graph, &fetch)).is_empty());

        // Start again counts from 0; after a search there is a partial path to keep.
        state.start(&graph, &settings);
        assert_eq!(
            state.search.as_ref().unwrap().progress,
            Some((0, TILE_LIMIT))
        );
        let more = graph_of(vec![
            (CELL, sample_road().west),
            (east(2), sample_road().far),
        ]);
        assert_eq!(state.step(&more, states(&more, &fetch)), vec![east(1)]);
        state.cancel();
        let run = state.run().unwrap();
        assert_eq!(run.message, "Cancelled (partial path)");
        assert!(!run.path.as_ref().unwrap().points.is_empty());

        state.picking = Some(End::End);
        state.start(&graph, &settings);
        state.clear_path();
        assert!(state.search.is_none());
        assert!(state.points.iter().all(Option::is_some));
        assert_eq!(state.picking, Some(End::End));

        state.start(&graph, &settings);
        state.clear_all();
        assert!(state.search.is_none());
        assert_eq!((state.points, state.picking), ([None, None], None));
        // Tiles requested this session stay counted for the Tiles page.
        assert_eq!(state.requested.len(), 2);
    }

    #[test]
    fn tile_limit_parses_whole_numbers_only() {
        assert_eq!(parse_limit("200"), Some(200));
        assert_eq!(parse_limit(" 0 "), Some(0));
        for bad in ["", "-1", "1.5", "abc", "2e3"] {
            assert_eq!(parse_limit(bad), None, "{bad}");
        }
    }

    #[test]
    fn tile_limit_round_trips_and_falls_back() {
        let mut settings = Settings::default();
        assert_eq!(settings.pathfind.tile_limit, 200);
        settings.pathfind.tile_limit = 7;
        let text = config_json(&settings);
        assert!(text.contains("\"tile_limit\": 7"), "{text}");
        assert_eq!(parse_config(&text), settings);

        for bad in ["-1", "1.5", "\"x\"", "null"] {
            let text = format!(r#"{{"pathfind":{{"tile_limit":{bad},"snap_m":12.0}}}}"#);
            let parsed = parse_config(&text);
            assert_eq!(parsed.pathfind.tile_limit, TILE_LIMIT, "{bad}");
            assert_eq!(parsed.pathfind.snap_m, 12.0, "{bad}");
        }
    }

    /// One frame of the open window with the mouse at `mouse`; returns the controls' rects. The
    /// Pathfind page with open filters is at 480x360, so it has to scroll; the rest at 800x600.
    fn frame(ui: &mut DebugUi, mouse: Vec2, pressed: bool, wheel: f32) -> Vec<Rect> {
        let screen = if ui.settings.page == Page::Pathfind && ui.settings.filters_open {
            vec2(480.0, 360.0)
        } else {
            vec2(800.0, 600.0)
        };
        let chrome = chrome_at(screen);
        let tiles = TileCounts {
            not_requested: Some(12),
            ..TileCounts::default()
        };
        let input = Input { mouse, pressed };
        ui.window(
            &StreetGraph::default(),
            15.0,
            &tiles,
            None,
            &fake_measure,
            chrome,
            screen,
            input,
            wheel,
            0.0,
        )
    }

    fn open_on(page: Page, filters_open: bool) -> DebugUi {
        let mut ui = DebugUi::load();
        // Defaults, whatever the working directory's debug_config.json says.
        ui.settings = Settings {
            page,
            filters_open,
            ..Settings::default()
        };
        ui.open = true;
        let away = vec2(-1.0, -1.0);
        // The second frame has the measured content height.
        frame(&mut ui, away, false, 0.0);
        frame(&mut ui, away, false, 0.0);
        ui
    }

    #[test]
    fn the_wheel_scrolls_the_body_and_it_stays_scrolled() {
        let mut ui = open_on(Page::Pathfind, true);
        let over = ui.rect.center();
        // Taller than the window at 480x360, so there is something to scroll.
        assert!(
            ui.content_h > ui.rect.h,
            "{} vs {:?}",
            ui.content_h,
            ui.rect
        );
        frame(&mut ui, over, false, 0.0);
        assert_eq!(ui.scroll, 0.0);
        frame(&mut ui, over, false, -1.0);
        assert_eq!(ui.scroll, SCROLL_STEP, "a wheel step down scrolls down");
        frame(&mut ui, over, false, 0.0);
        assert_eq!(
            ui.scroll, SCROLL_STEP,
            "a frame without wheel moved the body"
        );
        frame(&mut ui, over, false, 1.0);
        assert_eq!(ui.scroll, 0.0, "a wheel step up scrolls back");
        // The wheel away from the window does not scroll it.
        frame(&mut ui, vec2(20.0, 200.0), false, -1.0);
        assert_eq!(ui.scroll, 0.0);
    }

    #[test]
    fn set_start_arms_and_a_second_press_cancels() {
        let mut ui = open_on(Page::Pathfind, false);
        // Close, the pages, then Set start and Set end.
        let controls = frame(&mut ui, vec2(-1.0, -1.0), false, 0.0);
        let (start, end) = (controls[2].center(), controls[3].center());
        frame(&mut ui, start, true, 0.0);
        assert_eq!(ui.pathfind.picking, Some(End::Start));
        assert_eq!(ui.pathfind.status(End::Start), "picking");
        // The armed button is in the same place, so the same press cancels.
        frame(&mut ui, start, true, 0.0);
        assert_eq!(ui.pathfind.picking, None);
        frame(&mut ui, start, true, 0.0);
        frame(&mut ui, end, true, 0.0);
        assert_eq!(ui.pathfind.picking, Some(End::End));
        // Hovering without a press changes nothing.
        frame(&mut ui, end, false, 0.0);
        assert_eq!(ui.pathfind.picking, Some(End::End));
    }

    #[test]
    fn a_press_outside_a_focused_field_commits_it_and_a_field_press_focuses() {
        let mut ui = open_on(Page::Pathfind, false);
        let controls = frame(&mut ui, vec2(-1.0, -1.0), false, 0.0);
        // After Set start and Set end: the Snap and Tile limit fields.
        let snap = controls[4];
        assert_eq!((snap.w, snap.h), (FIELD_W, CONTROL_H));
        frame(&mut ui, snap.center(), true, 0.0);
        let (field, text) = ui.focus.as_ref().unwrap();
        assert_eq!((*field, text.text()), (Field::Snap, "25".to_string()));
        ui.focus = Some(typing(Field::Snap, "12.5"));
        for selected in [0, 4] {
            frame(&mut ui, snap.center(), true, 0.0);
            let (_, text) = ui.focus.as_ref().unwrap();
            assert_eq!(text.text(), "12.5", "a press there keeps it");
            assert_eq!(text.selected_bytes().len(), selected);
        }

        ui.focus = Some(typing(Field::Snap, "12.5"));
        // A press on the map, away from the window.
        frame(&mut ui, vec2(20.0, 200.0), true, 0.0);
        assert!(ui.focus.is_none());
        assert_eq!(ui.settings.pathfind.snap_m, 12.5);

        // Text that does not parse keeps the saved value.
        ui.focus = Some(typing(Field::Limit, ""));
        frame(&mut ui, vec2(20.0, 200.0), true, 0.0);
        assert_eq!(ui.settings.pathfind.tile_limit, TILE_LIMIT);
    }

    #[test]
    fn the_pages_open_in_a_list_that_keeps_the_mouse() {
        let away = vec2(-1.0, -1.0);
        let mut ui = open_on(Page::Pathfind, true);
        ui.scroll = 40.0;
        let controls = frame(&mut ui, away, false, 0.0);
        let (close, pages) = (controls[0], controls[1]);
        assert_eq!((close.x - pages.x, pages.w, pages.h), (164.0, 156.0, 28.0));
        // Its own press opens and closes it.
        for open in [true, false, true] {
            frame(&mut ui, pages.center(), true, 0.0);
            assert_eq!((ui.covers(), ui.wants_esc()), (open, open));
        }
        // Under it nothing scrolls or is pressed, and a press only closes it.
        frame(&mut ui, vec2(pages.x, 300.0), false, -1.0);
        assert_eq!(ui.scroll, 40.0);
        for under in [close.center(), vec2(20.0, 200.0)] {
            ui.listing = true;
            frame(&mut ui, under, true, 0.0);
            assert!(ui.open && !ui.covers(), "{under}");
            assert_eq!(ui.settings.page, Page::Pathfind);
        }
        // The last of its rows, 4 under the button.
        ui.listing = true;
        let shops = vec2(pages.x + 20.0, pages.bottom() + 8.0 + 4.5 * CONTROL_H);
        frame(&mut ui, shops, true, 0.0);
        assert_eq!((ui.settings.page, ui.scroll), (Page::Shops, 0.0));
        assert!(!ui.covers());

        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0)] {
            let pages = laid_out(Page::Shops, false, screen, Pathfind::default(), None).1[1];
            let (list, rows) = ui::list_rect(pages, Page::ALL.len(), screen.y);
            assert_eq!((list.w, list.h, rows), (156.0, 148.0, 5), "{screen}");
            assert!(list.y == pages.bottom() + 4.0 && list.bottom() < screen.y);
        }
    }

    #[test]
    fn shops_are_counted_and_shown() {
        let mut world = World::default();
        let placed = PlaceKind::Shop.new_entity().with(Position::at((0.5, 0.4)));
        world.spawn(placed);
        world.spawn(PlaceKind::Shop.new_entity());
        let mut ui = open_on(Page::Shops, false);
        ui.count_places(&world);
        assert_eq!(ui.places, [[1, 1], [0, 0]]);
        let controls = frame(&mut ui, vec2(-1.0, -1.0), false, 0.0);
        frame(&mut ui, controls[3].center(), true, 0.0);
        assert_eq!(ui.settings.show_places, [false, true]);
        ui.hide_all();
        assert_eq!(ui.settings.show_places, [false; 2]);
        ui.open_on(Page::Shops);
        assert_eq!(ui.settings.show_places, [true; 2]);
    }

    #[test]
    fn presses_on_pages_filters_and_close_change_the_window() {
        let mut ui = open_on(Page::Graph, false);
        let controls = frame(&mut ui, vec2(-1.0, -1.0), false, 0.0);
        // Close, pages, "Show roads and nodes", Filters.
        let (close, pages, show, filters) = (controls[0], controls[1], controls[2], controls[3]);
        frame(&mut ui, show.center(), true, 0.0);
        assert!(ui.settings.show_graph);
        frame(&mut ui, filters.center(), true, 0.0);
        assert!(ui.settings.filters_open);

        // The third page is Tiles.
        frame(&mut ui, pages.center(), true, 0.0);
        let tiles = vec2(pages.x + 20.0, pages.bottom() + 8.0 + 2.5 * CONTROL_H);
        frame(&mut ui, tiles, true, 0.0);
        assert_eq!(ui.settings.page, Page::Tiles);

        frame(&mut ui, close.center(), true, 0.0);
        assert!(!ui.open);
    }

    #[test]
    fn closing_the_window_cancels_a_pick_and_commits_a_field() {
        let mut ui = open_on(Page::Pathfind, false);
        let close = frame(&mut ui, vec2(-1.0, -1.0), false, 0.0)[0].center();
        ui.pathfind.points[0] = Some((0.5, 0.5));
        ui.pathfind.picking = Some(End::End);
        frame(&mut ui, close, true, 0.0);
        assert!(!ui.open && !ui.wants_esc());
        assert_eq!(ui.pathfind.points, [Some((0.5, 0.5)), None]);

        ui.open = true;
        ui.focus = Some(typing(Field::Snap, "12.5"));
        frame(&mut ui, close, true, 0.0);
        assert!(!ui.open && !ui.wants_esc());
        assert_eq!(ui.settings.pathfind.snap_m, 12.5);
    }

    #[test]
    fn the_menu_button_commits_a_field_and_cancels_a_pick() {
        let mut ui = open_on(Page::Pathfind, false);
        ui.focus = Some(typing(Field::Snap, "12.5"));
        ui.menu_opened();
        assert_eq!(ui.settings.pathfind.snap_m, 12.5);
        assert!(ui.open && !ui.wants_esc());
        ui.pathfind.picking = Some(End::End);
        ui.menu_opened();
        assert!(ui.open && !ui.wants_esc());
    }

    #[test]
    fn a_pick_and_a_focused_field_end_each_other() {
        let mut ui = open_on(Page::Pathfind, false);
        let controls = frame(&mut ui, vec2(-1.0, -1.0), false, 0.0);
        let (start, snap) = (controls[2].center(), controls[4].center());
        frame(&mut ui, start, true, 0.0);
        frame(&mut ui, snap, true, 0.0);
        assert!(ui.focus.is_some());
        assert_eq!(ui.pathfind.picking, None);
        frame(&mut ui, start, true, 0.0);
        assert!(ui.focus.is_none());
        assert_eq!(ui.pathfind.picking, Some(End::Start));
    }

    #[test]
    fn filter_sections_cover_every_class_once() {
        assert_eq!(RoadClass::ALL[FIRST_PATH - 1], RoadClass::Other);
        assert_eq!(RoadClass::ALL[FIRST_PATH], RoadClass::Footway);
        let levels: std::collections::HashSet<_> = LEVELS.iter().map(|l| l.1).collect();
        assert_eq!(levels.len(), 3);
    }
}
