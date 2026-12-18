//! Debug builds only: a button in the top right that toggles the debug window. A dropdown at its
//! top picks the page; the Graph page has the street graph overlay switch, the graph's node and
//! edge counts, a colour legend and level and road class filters. The page, the switch and the
//! filters are saved to `debug_config.json` in the working directory whenever they change.
//! The Pathfind page picks a start and end on the map and draws the shortest path between them
//! over the road types it allows, loading the z14 tiles the search reaches (up to a tile limit
//! per press); its snap distance, tile limit and filter are saved too.
//! The Tiles page switches the z14 tile state overlay (`tile_overlay`), shows a colour legend
//! with a count per state, and loads every z14 tile on screen; its switch is saved too.

use macroquad::prelude::*;
use macroquad::ui::{
    Skin, Ui, hash, root_ui,
    widgets::{Button, Checkbox, ComboBox, InputText, Window},
};
use osm_walker::cell::RoadClass;
use osm_walker::graph::StreetGraph;
use osm_walker::mesh::{BRIDGE, GROUND, GraphFilter, TUNNEL};
use osm_walker::route::{self, MAX_SEARCH_NODES, Path, Snap, Stop};
use osm_walker::style;
use osm_walker::{TileId, graph};
use serde_json::{Map, Value};
use std::collections::HashSet;

use crate::tile_overlay::{CellState, MAX_ON_SCREEN, TileCounts};

const BUTTON_SIZE: Vec2 = vec2(60.0, 24.0);
const MARGIN: f32 = 4.0;
/// Tall enough for the Graph page; still inside an 800x600 window under the button.
const WINDOW_SIZE: Vec2 = vec2(300.0, 560.0);
/// macroquad draws checkboxes 19x19.
const BOX: u16 = 19;
/// Where the second column of the legend and the filter grids starts.
const COLUMN: f32 = 150.0;
const CONFIG_PATH: &str = "debug_config.json";
/// Level filter boxes in UI order: label and `GraphFilter::levels` index.
const LEVELS: [(&str, usize); 3] = [("Ground", GROUND), ("Bridge", BRIDGE), ("Tunnel", TUNNEL)];
/// `RoadClass::ALL` up to here goes in the Classes section, the rest (path subclasses) in Paths.
const FIRST_PATH: usize = RoadClass::Footway as usize;

/// The debug window's pages; add a variant, its label and its draw function for a new one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Graph,
    Pathfind,
    Tiles,
}

impl Page {
    const ALL: [Page; 3] = [Page::Graph, Page::Pathfind, Page::Tiles];

    fn label(self) -> &'static str {
        match self {
            Page::Graph => "Graph",
            Page::Pathfind => "Pathfind",
            Page::Tiles => "Tiles",
        }
    }
}

/// The Pathfind page's saved settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathSettings {
    /// How far (metres) a clicked point may be from the road it snaps to.
    pub snap_m: f64,
    /// Which edges the search may use.
    pub filter: GraphFilter,
    /// Most z14 tiles one Start pathfind press may request.
    pub tile_limit: usize,
}

pub const DEFAULT_TILE_LIMIT: usize = 200;

impl Default for PathSettings {
    fn default() -> Self {
        PathSettings {
            snap_m: 25.0,
            filter: GraphFilter::default(),
            tile_limit: DEFAULT_TILE_LIMIT,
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
}

impl Settings {
    /// Copy from Graph: the Pathfind filter takes the Graph page's flags, once.
    fn copy_graph_filter(&mut self) {
        self.pathfind.filter = self.filter;
    }
}

/// A filter as `{"levels": {..}, "classes": {..}}`.
fn filter_json(filter: &GraphFilter) -> Map<String, Value> {
    let levels: Map<String, Value> = LEVELS
        .iter()
        .map(|&(label, i)| (label.to_string(), filter.levels[i].into()))
        .collect();
    let classes: Map<String, Value> = RoadClass::ALL
        .iter()
        .map(|&class| {
            let on = filter.classes[class as usize];
            (class.label().to_string(), on.into())
        })
        .collect();
    Map::from_iter([
        ("levels".to_string(), levels.into()),
        ("classes".to_string(), classes.into()),
    ])
}

/// Reads `json`'s "levels" and "classes" into `filter`; flags missing or mistyped stay as they are.
fn read_filter(json: &Value, filter: &mut GraphFilter) {
    let flag = |value: &Value, default: bool| value.as_bool().unwrap_or(default);
    for (label, i) in LEVELS {
        let on = &mut filter.levels[i];
        *on = flag(&json["levels"][label], *on);
    }
    for class in RoadClass::ALL {
        let on = &mut filter.classes[class as usize];
        *on = flag(&json["classes"][class.label()], *on);
    }
}

pub fn config_json(settings: &Settings) -> String {
    let mut pathfind = filter_json(&settings.pathfind.filter);
    pathfind.insert("snap_m".to_string(), settings.pathfind.snap_m.into());
    pathfind.insert(
        "tile_limit".to_string(),
        settings.pathfind.tile_limit.into(),
    );
    let mut json = Map::from_iter([
        ("page".to_string(), settings.page.label().into()),
        ("show_graph".to_string(), settings.show_graph.into()),
        ("show_tiles".to_string(), settings.show_tiles.into()),
    ]);
    json.extend(filter_json(&settings.filter));
    json.insert("pathfind".to_string(), pathfind.into());
    serde_json::to_string_pretty(&json).expect("plain JSON") + "\n"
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
    let flag = |value: &Value, default: bool| value.as_bool().unwrap_or(default);

    if let Some(page) = Page::ALL
        .into_iter()
        .find(|page| json["page"].as_str() == Some(page.label()))
    {
        settings.page = page;
    }
    settings.show_graph = flag(&json["show_graph"], settings.show_graph);
    settings.show_tiles = flag(&json["show_tiles"], settings.show_tiles);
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

pub struct DebugUi {
    open: bool,
    settings: Settings,
    /// The settings last read from or written to the config file.
    saved: Settings,
    /// Screen width the window was last anchored for; 0 forces a re-anchor.
    anchored_width: f32,
    /// The default skin with a check mark in ticked checkboxes; built on the first draw.
    skin: Option<Skin>,
    pathfind: Pathfind,
    /// "Load visible z14" was pressed and not yet taken.
    load_visible: bool,
}

/// A press and release this close (pixels) is a click, not a drag.
const CLICK_SLOP: f32 = 4.0;
/// Characters per line of the Pathfind page's message.
const MESSAGE_WIDTH: usize = 32;
/// Width of the progress and share bars, and where right-aligned counts end.
const BAR_WIDTH: f32 = 260.0;
const ROW_END: f32 = BAR_WIDTH;

pub fn is_click(press: Vec2, release: Vec2) -> bool {
    press.distance(release) <= CLICK_SLOP
}

/// Which pathfind point: index into `Pathfind::points`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Start,
    End,
}

/// The result of the last Start pathfind press.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// Start and end as clicked for this run, and where they snapped, when they did.
    pub snaps: [Option<((f64, f64), Snap)>; 2],
    pub path: Option<Path>,
    /// Why there is no (whole) path; empty when it arrived.
    pub message: String,
}

/// The Pathfind page's state that is not saved.
#[derive(Default)]
pub struct Pathfind {
    snap_text: String,
    limit_text: String,
    /// The point the next map click sets.
    picking: Option<End>,
    /// Start and end as clicked, in world fractions.
    pub points: [Option<(f64, f64)>; 2],
    pub run: Option<Run>,
    /// The run still loading tiles, if any.
    loader: Option<Loader>,
    /// Tiles the last run requested and its limit, for the progress bar.
    progress: Option<(usize, usize)>,
    /// Every tile pathfind requested this session, for the Tiles page.
    requested: HashSet<TileId>,
}

/// What the run needs next.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Tiles it waits for are still loading.
    Wait,
    /// Request these tiles, then wait for them.
    Fetch(Vec<TileId>),
    /// The run is over; its message says why.
    Done,
}

/// A Start pathfind press that keeps loading the z14 tiles its search stops at, with the
/// settings and points it was started with.
#[derive(Debug)]
pub struct Loader {
    settings: PathSettings,
    points: [(f64, f64); 2],
    /// Tiles this run requested or re-requested; counted against the tile limit.
    fetched: HashSet<TileId>,
    /// Failed tiles already re-requested once.
    retried: HashSet<TileId>,
    /// Tiles the next search needs; it runs once none of them is loading.
    waiting: Vec<TileId>,
}

/// " (partial path)" when `run` has a path to show, else "".
fn partial(run: &Run) -> &'static str {
    if run.path.as_ref().is_some_and(|p| !p.points.is_empty()) {
        " (partial path)"
    } else {
        ""
    }
}

const LOADING: &str = "Loading tiles";

impl Loader {
    pub fn new(settings: PathSettings, points: [(f64, f64); 2]) -> Self {
        Loader {
            settings,
            points,
            fetched: HashSet::new(),
            retried: HashSet::new(),
            waiting: Vec::new(),
        }
    }

    /// Searches again once nothing it waits for is loading, then works out which tiles the
    /// search lacks: those under the snap radius of a point that found no road, else the cells
    /// around the incomplete node it stopped at. A failed tile it waits for is re-requested once
    /// (on the next search that needs it). `run` gets the latest path and message.
    pub fn step(
        &mut self,
        graph: &StreetGraph,
        state: impl Fn(TileId) -> CellState,
        run: &mut Run,
    ) -> Step {
        if self.waiting.iter().any(|&t| state(t) == CellState::Loading) {
            return Step::Wait;
        }
        *run = run_pathfind(graph, &self.settings, self.points.map(Some));

        let mut missing: Vec<TileId> = match &run.path {
            None => {
                let unsnapped = self.points.iter().zip(&run.snaps);
                let mut cells: Vec<TileId> = unsnapped
                    .filter(|(_, snap)| snap.is_none())
                    .flat_map(|(&p, _)| route::snap_cells(p, self.settings.snap_m))
                    .collect();
                cells.sort_unstable_by_key(|t| (t.x, t.y));
                cells.dedup();
                cells
            }
            Some(path) if path.stop == Stop::Incomplete => {
                path.last.map(graph::node_cells).unwrap_or_default()
            }
            Some(_) => Vec::new(),
        };
        missing.retain(|&t| state(t) != CellState::InGraph);
        if missing.is_empty() {
            return Step::Done;
        }

        let failed_twice = missing
            .iter()
            .find(|&&t| state(t) == CellState::Failed && self.retried.contains(&t));
        if let Some(t) = failed_twice {
            run.message = format!(
                "Tile {}/{}/{} failed to load{}",
                t.z,
                t.x,
                t.y,
                partial(run)
            );
            return Step::Done;
        }

        let to_fetch: Vec<TileId> = missing
            .iter()
            .copied()
            .filter(|&t| matches!(state(t), CellState::NotRequested | CellState::Failed))
            .collect();
        let new = to_fetch
            .iter()
            .filter(|t| !self.fetched.contains(t))
            .count();
        let limit = self.settings.tile_limit;
        if self.fetched.len() + new > limit {
            run.message = format!("Tile limit of {limit} reached{}", partial(run));
            return Step::Done;
        }

        for &t in &to_fetch {
            if state(t) == CellState::Failed {
                self.retried.insert(t);
            }
            self.fetched.insert(t);
        }
        self.waiting = missing;
        run.message = LOADING.to_string();
        if to_fetch.is_empty() {
            Step::Wait
        } else {
            Step::Fetch(to_fetch)
        }
    }
}

impl Pathfind {
    /// Start pathfind: with both points set, a run that loads tiles as it goes, searching first
    /// on the next `step`; else the "set start and end" message.
    fn start(&mut self, graph: &StreetGraph, settings: &PathSettings) {
        self.loader = None;
        self.progress = None;
        let [Some(start), Some(end)] = self.points else {
            self.run = Some(run_pathfind(graph, settings, self.points));
            return;
        };
        self.loader = Some(Loader::new(*settings, [start, end]));
        self.progress = Some((0, settings.tile_limit));
        self.run = Some(Run {
            snaps: [None, None],
            path: None,
            message: LOADING.to_string(),
        });
    }

    /// One step of the loading run, if there is one; returns the tiles to request.
    fn step(&mut self, graph: &StreetGraph, state: impl Fn(TileId) -> CellState) -> Vec<TileId> {
        let (Some(loader), Some(run)) = (&mut self.loader, &mut self.run) else {
            return Vec::new();
        };
        let step = loader.step(graph, state, run);
        self.progress = Some((loader.fetched.len(), loader.settings.tile_limit));
        match step {
            Step::Wait => Vec::new(),
            Step::Fetch(tiles) => {
                self.requested.extend(&tiles);
                tiles
            }
            Step::Done => {
                self.loader = None;
                Vec::new()
            }
        }
    }

    /// Cancel: stops loading and keeps the path so far.
    fn cancel(&mut self) {
        if self.loader.take().is_some()
            && let Some(run) = &mut self.run
        {
            run.message = format!("Cancelled{}", partial(run));
        }
    }

    /// Clear path: stops the run and wipes its result; the points stay.
    fn clear_path(&mut self) {
        self.loader = None;
        self.run = None;
        self.progress = None;
    }

    /// Clear path, start, end.
    fn clear_all(&mut self) {
        self.clear_path();
        self.points = [None, None];
        self.picking = None;
    }

    pub fn loading(&self) -> bool {
        self.loader.is_some()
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

/// Snaps `points` onto roads `settings` allows and searches between them.
pub fn run_pathfind(
    graph: &StreetGraph,
    settings: &PathSettings,
    points: [Option<(f64, f64)>; 2],
) -> Run {
    let fail = |snaps, message: String| Run {
        snaps,
        path: None,
        message,
    };
    let [Some(start), Some(end)] = points else {
        return fail([None, None], "Set start and end first".to_string());
    };
    let snap = |p| route::snap(graph, p, &settings.filter, settings.snap_m).map(|s| (p, s));
    let snaps = [snap(start), snap(end)];
    let [Some((_, from)), Some((_, to))] = snaps else {
        let which = if snaps[0].is_none() { "start" } else { "end" };
        let message = format!("No road within {} m of {which}", settings.snap_m);
        return fail(snaps, message);
    };

    let path = route::find_path(graph, &from, &to, &settings.filter, MAX_SEARCH_NODES);
    let message = match path.stop {
        Stop::Arrived => String::new(),
        Stop::NoRoute => "No route between these points with the selected road types".to_string(),
        Stop::Incomplete => "Stopped at tiles not loaded yet (partial path)".to_string(),
        Stop::Budget => format!("Search budget of {MAX_SEARCH_NODES} nodes reached (partial path)"),
    };
    Run {
        snaps,
        path: Some(path),
        message,
    }
}

/// `text` broken at spaces into lines of at most `width` characters (longer words stay whole).
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.len() + 1 + word.len() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// A checkbox sprite: light box with a grey border, plus a dark check mark when `checked`.
fn checkbox_image(checked: bool) -> Image {
    let mut image = Image::gen_image_color(BOX, BOX, WHITE);
    let last = BOX as u32 - 1;
    for i in 0..BOX as u32 {
        for (x, y) in [(i, 0), (i, last), (0, i), (last, i)] {
            image.set_pixel(x, y, GRAY);
        }
    }
    if checked {
        // Two strokes, 2 px thick: down-right from (4, 9) to (8, 13), then up-right to (14, 7).
        for t in 0..=4 {
            for d in 0..2 {
                image.set_pixel(4 + t, 9 + t + d, BLACK);
            }
        }
        for t in 0..=6 {
            for d in 0..2 {
                image.set_pixel(8 + t, 13 - t + d, BLACK);
            }
        }
    }
    image
}

fn checkbox_skin() -> Skin {
    let ui = root_ui();
    let checkbox_style = ui
        .style_builder()
        .background(checkbox_image(false))
        .background_clicked(checkbox_image(true))
        .color(WHITE)
        .color_hovered(LIGHTGRAY)
        .color_clicked(LIGHTGRAY)
        .color_selected(WHITE)
        .color_selected_hovered(LIGHTGRAY)
        .build();
    Skin {
        checkbox_style,
        ..ui.default_skin()
    }
}

/// Where the toggle button sits for a screen `screen_width` pixels wide.
pub fn button_rect(screen_width: f32) -> Rect {
    Rect::new(
        screen_width - BUTTON_SIZE.x - MARGIN,
        MARGIN,
        BUTTON_SIZE.x,
        BUTTON_SIZE.y,
    )
}

/// Where the debug window opens: under the button, right edges aligned.
pub fn window_position(screen_width: f32) -> Vec2 {
    let button = button_rect(screen_width);
    vec2(button.right() - WINDOW_SIZE.x, button.bottom() + MARGIN)
}

/// A legend row: a swatch drawn by `swatch` (given its top-left corner), then `text`.
fn legend_item(ui: &mut Ui, text: &str, swatch: impl FnOnce(&mut Ui, Vec2)) {
    let at = ui.canvas().request_space(vec2(24.0, 18.0));
    swatch(ui, at);
    ui.same_line(0.0);
    ui.label(None, text);
}

fn edge_swatch(ui: &mut Ui, at: Vec2, rgb: u32) {
    let rect = Rect::new(at.x, at.y + 8.0, 22.0, 3.0);
    ui.canvas().rect(rect, None, style::hex(rgb));
}

/// Square, as the ui canvas has no circles; `radius` matches the overlay's dot.
fn dot_swatch(ui: &mut Ui, at: Vec2, rgb: u32, radius: f32) {
    let centre = at + vec2(11.0, 9.5);
    let rect = Rect::new(
        centre.x - radius,
        centre.y - radius,
        radius * 2.0,
        radius * 2.0,
    );
    ui.canvas().rect(rect, None, style::hex(rgb));
}

/// A filter section: `title` with All and None buttons, then a two-column grid of `items`
/// (label, index into `values`).
fn filter_section(ui: &mut Ui, title: &str, values: &mut [bool], items: &[(&str, usize)]) {
    ui.label(None, title);
    ui.same_line(COLUMN - 50.0);
    let all = ui.button(None, "All");
    ui.same_line(0.0);
    let none = ui.button(None, "None");

    if all || none {
        for &(_, i) in items {
            values[i] = all;
        }
    }

    for (n, &(label, i)) in items.iter().enumerate() {
        if n % 2 == 1 {
            ui.same_line(COLUMN);
        }
        Checkbox::new(hash!(title, n))
            .label(label)
            .size(vec2(130.0, 22.0))
            .ratio(0.27)
            .ui(ui, &mut values[i]);
    }
}

impl DebugUi {
    /// The settings in `debug_config.json`, or defaults when it is missing or unreadable.
    pub fn load() -> Self {
        let settings = std::fs::read_to_string(CONFIG_PATH)
            .map(|text| parse_config(&text))
            .unwrap_or_default();
        DebugUi {
            open: false,
            settings,
            saved: settings,
            anchored_width: 0.0,
            skin: None,
            pathfind: Pathfind {
                snap_text: settings.pathfind.snap_m.to_string(),
                limit_text: settings.pathfind.tile_limit.to_string(),
                ..Pathfind::default()
            },
            load_visible: false,
        }
    }

    pub fn show_tiles(&self) -> bool {
        self.settings.show_tiles
    }

    /// Whether the Tiles page, which shows `TileCounts`, is on screen.
    pub fn wants_tile_counts(&self) -> bool {
        self.open && self.settings.page == Page::Tiles
    }

    /// Whether "Load visible z14" was pressed since the last call.
    pub fn take_load_visible(&mut self) -> bool {
        std::mem::take(&mut self.load_visible)
    }

    pub fn show_graph(&self) -> bool {
        self.settings.show_graph
    }

    pub fn filter(&self) -> GraphFilter {
        self.settings.filter
    }

    /// Whether the mouse is over the button or the open window, so the map should ignore it.
    pub fn is_mouse_over(&self, mouse: Vec2) -> bool {
        // The button lives in the root window, which `Ui::is_mouse_over` does not count.
        button_rect(screen_width()).contains(mouse) || root_ui().is_mouse_over(mouse)
    }

    /// The button and, when open, the window: what the hover card keeps clear of.
    /// shortcut: assumes the window sits where it was anchored; track its real rect if it gets dragged elsewhere.
    pub fn rect(&self) -> Rect {
        let button = button_rect(screen_width());
        if self.open {
            let at = window_position(screen_width());
            button.combine_with(Rect::new(at.x, at.y, WINDOW_SIZE.x, WINDOW_SIZE.y))
        } else {
            button
        }
    }

    /// Start and end as clicked, and the last pathfind result, for drawing on the map.
    pub fn pathfind(&self) -> &Pathfind {
        &self.pathfind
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

    /// Takes this frame's input for picking: Esc or a right press cancels, `map_click` (a world
    /// point clicked on the map, if any) sets the point being picked. Call before drawing the
    /// pathfind, so a new marker shows the same frame.
    pub fn pick(&mut self, map_click: Option<(f64, f64)>) {
        let pathfind = &mut self.pathfind;
        if is_key_pressed(KeyCode::Escape) || is_mouse_button_pressed(MouseButton::Right) {
            pathfind.picking = None;
        }
        if let (Some(end), Some(world)) = (pathfind.picking, map_click) {
            pathfind.points[end as usize] = Some(world);
            pathfind.picking = None;
        }
    }

    pub fn draw(&mut self, graph: &StreetGraph, zoom: f64, tiles: &TileCounts) {
        let skin = self.skin.get_or_insert_with(checkbox_skin);
        let button = button_rect(screen_width());
        let mut ui = root_ui();

        let clicked = Button::new("Debug")
            .position(button.point())
            .size(button.size())
            .ui(&mut ui);

        if clicked {
            self.open = !self.open;
            self.anchored_width = 0.0;
        }

        if self.open {
            let id = hash!();
            let position = window_position(screen_width());
            // macroquad keeps a window where it first appeared: re-anchor on open and on resize.
            if self.anchored_width != screen_width() {
                ui.move_window(id, position);
                self.anchored_width = screen_width();
            }
            let settings = &mut self.settings;
            let pathfind = &mut self.pathfind;
            let load_visible = &mut self.load_visible;
            Window::new(id, position, WINDOW_SIZE)
                .label("Debug")
                .ui(&mut ui, |ui| {
                    let labels = Page::ALL.map(Page::label);
                    let mut page = Page::ALL.iter().position(|&p| p == settings.page);
                    let page = page.get_or_insert(0);
                    ComboBox::new(hash!(), &labels).label("Page").ui(ui, page);
                    settings.page = Page::ALL[*page];

                    ui.push_skin(skin);
                    match settings.page {
                        Page::Graph => graph_page(ui, settings, graph, zoom),
                        Page::Pathfind => pathfind_page(ui, settings, pathfind, graph),
                        Page::Tiles => {
                            let by_pathfind = pathfind.requested.len();
                            *load_visible |= tiles_page(ui, settings, tiles, by_pathfind)
                        }
                    }
                    ui.pop_skin();
                });
        }

        if self.settings != self.saved {
            self.saved = self.settings;
            if let Err(error) = std::fs::write(CONFIG_PATH, config_json(&self.settings)) {
                eprintln!("could not save {CONFIG_PATH}: {error}");
            }
        }
    }
}

/// Levels, Classes and Paths sections for `filter`.
fn filter_sections(ui: &mut Ui, filter: &mut GraphFilter) {
    let class_items: Vec<(&str, usize)> = RoadClass::ALL
        .iter()
        .map(|&class| (class.label(), class as usize))
        .collect();
    ui.separator();
    filter_section(ui, "Levels", &mut filter.levels, &LEVELS);
    ui.separator();
    filter_section(
        ui,
        "Classes",
        &mut filter.classes,
        &class_items[..FIRST_PATH],
    );
    ui.separator();
    filter_section(ui, "Paths", &mut filter.classes, &class_items[FIRST_PATH..]);
}

/// A text field for a saved setting: `parse` turns its text into the value, else "invalid".
fn setting_field<T>(
    ui: &mut Ui,
    id: u64,
    label: &str,
    text: &mut String,
    value: &mut T,
    parse: impl Fn(&str) -> Option<T>,
) {
    InputText::new(id)
        .label(label)
        .size(vec2(200.0, 19.0))
        .ratio(0.35)
        .ui(ui, text);
    match parse(text) {
        Some(parsed) => *value = parsed,
        None => {
            ui.same_line(220.0);
            ui.label(None, "invalid");
        }
    }
}

/// A thin bar `BAR_WIDTH` wide split into `parts` (share, colour); an empty bar is grey.
fn share_bar(ui: &mut Ui, parts: &[(f32, u32)]) {
    let at = ui.canvas().request_space(vec2(BAR_WIDTH, 8.0));
    let total: f32 = parts.iter().map(|p| p.0).sum();
    let back = Rect::new(at.x, at.y + 1.0, BAR_WIDTH, 6.0);
    ui.canvas().rect(back, None, LIGHTGRAY);
    let mut x = at.x;
    for &(share, rgb) in parts.iter().filter(|_| total > 0.0) {
        let w = BAR_WIDTH * share / total;
        ui.canvas()
            .rect(Rect::new(x, at.y + 1.0, w, 6.0), None, style::hex(rgb));
        x += w;
    }
}

/// `text` right-aligned at `ROW_END` on the current line.
fn right_label(ui: &mut Ui, text: &str) {
    let width = ui.calc_size(text).x;
    ui.same_line(ROW_END - width);
    ui.label(None, text);
}

/// Numbered steps: points, settings, run. Searches only on Start pathfind; then the run loads
/// tiles each frame (`DebugUi::step_pathfind`) until it ends, is cancelled or cleared.
fn pathfind_page(ui: &mut Ui, settings: &mut Settings, state: &mut Pathfind, graph: &StreetGraph) {
    ui.label(None, "1 Points");
    for (end, label) in [(End::Start, "Set start"), (End::End, "Set end")] {
        if ui.button(None, label) {
            state.toggle_pick(end);
        }
        ui.same_line(80.0);
        ui.label(None, state.status(end));
    }

    ui.separator();
    ui.label(None, "2 Settings");
    let path = &mut settings.pathfind;
    setting_field(
        ui,
        hash!(),
        "Snap (m)",
        &mut state.snap_text,
        &mut path.snap_m,
        |t| parse_snap(t.trim().parse().ok()),
    );
    let limit = &mut path.tile_limit;
    setting_field(
        ui,
        hash!(),
        "Tile limit",
        &mut state.limit_text,
        limit,
        parse_limit,
    );

    ui.separator();
    ui.label(None, "3 Run");
    if ui.button(None, "Start pathfind") {
        state.start(graph, &settings.pathfind);
    }
    if state.loading() {
        ui.same_line(0.0);
        if ui.button(None, "Cancel") {
            state.cancel();
        }
    }
    if let Some((n, limit)) = state.progress {
        let arrived = state
            .run
            .as_ref()
            .and_then(|run| run.path.as_ref())
            .is_some_and(|path| path.stop == Stop::Arrived);
        let rgb = if state.loading() {
            style::TILE_LOADING
        } else if arrived {
            style::TILE_IN_GRAPH
        } else {
            // Cancelled, limit, failed tile, no route or budget: macroquad's GRAY.
            0x828282
        };
        let done = n.min(limit) as f32;
        // The rest in macroquad's LIGHTGRAY, the bar's empty colour.
        share_bar(ui, &[(done, rgb), (limit as f32 - done, 0xc7c7c7)]);
        let loading = if state.loading() { "  loading" } else { "" };
        ui.label(None, &format!("{n} / {limit} tiles{loading}"));
    }
    if let Some(run) = &state.run {
        for line in wrap(&run.message, MESSAGE_WIDTH) {
            ui.label(None, &line);
        }
        if let Some(path) = run.path.as_ref().filter(|p| !p.points.is_empty()) {
            let partial = if path.stop == Stop::Arrived {
                ""
            } else {
                " (partial)"
            };
            let (length, nodes) = (path.length_m, path.nodes);
            ui.label(
                None,
                &format!("Length {length:.0} m, {nodes} nodes{partial}"),
            );
        }
    }

    ui.separator();
    if ui.button(None, "Clear path") {
        state.clear_path();
    }
    ui.same_line(0.0);
    if ui.button(None, "Clear path, start, end") {
        state.clear_all();
    }

    ui.separator();
    ui.label(None, "Road types");
    ui.same_line(COLUMN - 50.0);
    if ui.button(None, "Copy from Graph") {
        settings.copy_graph_filter();
    }
    filter_sections(ui, &mut settings.pathfind.filter);
}

/// Returns whether "Load visible z14" was pressed; over `MAX_ON_SCREEN` tiles it is hidden.
/// `by_pathfind` is how many tiles pathfind requested this session.
fn tiles_page(
    ui: &mut Ui,
    settings: &mut Settings,
    tiles: &TileCounts,
    by_pathfind: usize,
) -> bool {
    ui.checkbox(hash!(), "Show tiles", &mut settings.show_tiles);

    ui.separator();
    ui.label(None, "z14 tiles (graph cells)");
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
    let parts = rows.map(|(state, _, n)| (n.unwrap_or(0) as f32, state.rgb()));
    share_bar(ui, &parts);
    for (state, label, n) in rows {
        legend_item(ui, label, |ui, at| dot_swatch(ui, at, state.rgb(), 7.0));
        right_label(ui, &n.map_or("-".to_string(), |n| n.to_string()));
    }
    // Muted: a hollow swatch, as it overlaps the rows above rather than adding to them.
    legend_item(ui, "Requested by pathfind", |ui, at| {
        let rect = Rect::new(at.x + 4.0, at.y + 2.5, 14.0, 14.0);
        ui.canvas().rect(rect, GRAY, None);
    });
    right_label(ui, &by_pathfind.to_string());

    ui.separator();
    if let Some(n) = tiles.not_requested {
        ui.button(None, format!("Load visible z14 ({n})").as_str())
    } else {
        let on_screen = tiles.on_screen;
        ui.label(
            None,
            &format!("zoom in to load ({on_screen} tiles on screen)"),
        );
        ui.label(None, &format!("at most {MAX_ON_SCREEN}"));
        false
    }
}

/// Below z14 the page says to zoom in, as the overlay is hidden there.
fn graph_page(ui: &mut Ui, settings: &mut Settings, graph: &StreetGraph, zoom: f64) {
    ui.checkbox(hash!(), "Show roads and nodes", &mut settings.show_graph);
    let (nodes, edges) = (graph.node_count(), graph.edge_count());
    ui.label(None, &format!("Nodes {nodes}  Edges {edges}"));

    if zoom < 14.0 {
        ui.label(None, "zoom in to see graph");
    }

    ui.separator();
    ui.label(None, "Legend");
    let nodes = [
        (
            "Junction (3+)",
            style::GRAPH_GROUND,
            osm_walker::mesh::JUNCTION_RADIUS,
        ),
        ("Node", style::GRAPH_GROUND, osm_walker::mesh::NODE_RADIUS),
        (
            "Incomplete",
            style::GRAPH_INCOMPLETE,
            osm_walker::mesh::JUNCTION_RADIUS,
        ),
    ];
    let edges = [
        ("Ground", style::GRAPH_GROUND),
        ("Bridge", style::GRAPH_BRIDGE),
        ("Tunnel", style::GRAPH_TUNNEL),
    ];
    for ((edge, edge_rgb), (node, node_rgb, radius)) in edges.into_iter().zip(nodes) {
        legend_item(ui, edge, |ui, at| edge_swatch(ui, at, edge_rgb));
        ui.same_line(COLUMN);
        legend_item(ui, node, |ui, at| dot_swatch(ui, at, node_rgb, radius));
    }

    filter_sections(ui, &mut settings.filter);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn button_hugs_the_top_right_corner() {
        let rect = button_rect(800.0);
        assert_eq!(rect.right(), 800.0 - MARGIN);
        assert_eq!(rect.y, MARGIN);
        assert_eq!(button_rect(1200.0).x - rect.x, 400.0);
    }

    #[test]
    fn only_the_ticked_checkbox_has_a_check_mark() {
        let (ticked, empty) = (checkbox_image(true), checkbox_image(false));
        assert_eq!(ticked.get_pixel(8, 13), BLACK);
        assert_eq!(empty.get_pixel(8, 13), WHITE);
        assert_ne!(empty.get_pixel(0, 0), WHITE);
    }

    #[test]
    fn window_hangs_under_the_button_inside_800x600() {
        let pos = window_position(800.0);
        assert_eq!(pos.x + WINDOW_SIZE.x, button_rect(800.0).right());
        assert_eq!(window_position(1200.0).x - pos.x, 400.0);
        assert!(pos.x >= 0.0 && pos.y >= button_rect(800.0).bottom());
        assert!(pos.y + WINDOW_SIZE.y <= 600.0);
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
    fn is_click_allows_small_jitter() {
        let at = vec2(100.0, 100.0);
        assert!(is_click(at, at));
        assert!(is_click(at, at + vec2(4.0, 0.0)));
        assert!(!is_click(at, at + vec2(0.0, 5.0)));
        assert!(!is_click(at, at + vec2(80.0, 60.0)));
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

    #[test]
    fn pathfind_explains_missing_points_and_roads() {
        let graph = StreetGraph::default();
        let settings = PathSettings::default();
        let run = run_pathfind(&graph, &settings, [Some((0.5, 0.5)), None]);
        assert_eq!(run.message, "Set start and end first");
        assert_eq!(run.path, None);

        let run = run_pathfind(&graph, &settings, [Some((0.5, 0.5)), Some((0.6, 0.5))]);
        assert_eq!(run.message, "No road within 25 m of start");
        assert_eq!(run.snaps, [None, None]);
    }

    #[test]
    fn messages_wrap_at_spaces() {
        let text = "No route between these points with the selected road types";
        let lines = wrap(text, MESSAGE_WIDTH);
        assert_eq!(lines.join(" "), text);
        assert!(lines.len() == 2 && lines.iter().all(|l| l.len() <= MESSAGE_WIDTH));
        assert!(wrap("", MESSAGE_WIDTH).is_empty());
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
        osm_walker::cell::Cell { tile, ways }
    }

    /// A graph of one cell per entry (adding a tile twice would replace it).
    fn graph_of(cells: Vec<(osm_walker::TileId, Ways)>) -> StreetGraph {
        let mut graph = StreetGraph::default();
        for (tile, ways) in cells {
            graph.add_cell(cell_of(tile, ways));
        }
        graph
    }

    #[test]
    fn pathfind_messages_for_each_outcome() {
        let (a, pa) = at(100, 100);
        let (b, _) = at(300, 100);
        let (c, pc) = at(100, 300);
        let (d, _) = at(300, 300);
        let (_, far) = at(2000, 2000);
        let graph = graph_of(vec![(
            CELL,
            vec![
                (RoadClass::Minor, vec![a, b]),
                (RoadClass::Footway, vec![c, d]),
            ],
        )]);
        let mut settings = PathSettings {
            snap_m: 12.5,
            ..PathSettings::default()
        };

        let run = run_pathfind(&graph, &settings, [Some(pa), Some(far)]);
        assert_eq!(run.message, "No road within 12.5 m of end");
        assert!(run.snaps[0].is_some() && run.snaps[1].is_none() && run.path.is_none());

        let run = run_pathfind(&graph, &settings, [None, Some(pa)]);
        assert_eq!(run.message, "Set start and end first");

        let run = run_pathfind(&graph, &settings, [Some(pa), Some(pc)]);
        assert_eq!(
            run.message,
            "No route between these points with the selected road types"
        );
        assert_eq!(run.path.as_ref().map(|p| p.points.len()), Some(0));
        assert_eq!(run.snaps[0].map(|(clicked, _)| clicked), Some(pa));

        // Without footways the end has nothing to snap to.
        settings.filter.classes[RoadClass::Footway as usize] = false;
        let run = run_pathfind(&graph, &settings, [Some(pa), Some(pc)]);
        assert_eq!(run.message, "No road within 12.5 m of end");

        let run = run_pathfind(&graph, &settings, [Some(pa), Some(at(250, 102).1)]);
        assert_eq!(run.message, "");
        assert_eq!(run.path.map(|p| p.stop), Some(Stop::Arrived));
    }

    #[test]
    fn pathfind_messages_for_partial_paths() {
        // A road running off the east edge of CELL, with the next cell not loaded.
        let (a, pa) = at(3000, 1000);
        let (b, _) = at(3500, 1000);
        let (cut, _) = at(4096, 1000);
        // The end is two cells east; the cell between is not loaded, so `cut` stays incomplete.
        let (e, pe) = at(8500, 1000);
        let (e2, _) = at(8600, 1000);
        let further = osm_walker::TileId {
            x: CELL.x + 2,
            ..CELL
        };
        let graph = graph_of(vec![
            (CELL, vec![(RoadClass::Minor, vec![a, b, cut])]),
            (further, vec![(RoadClass::Minor, vec![e, e2])]),
        ]);
        let run = run_pathfind(&graph, &PathSettings::default(), [Some(pa), Some(pe)]);
        assert_eq!(
            run.message,
            "Stopped at tiles not loaded yet (partial path)"
        );
        let path = run.path.unwrap();
        assert_eq!(path.stop, Stop::Incomplete);
        assert_eq!(
            path.points.last(),
            Some(&osm_walker::graph::node_world(cut))
        );
        assert!(path.length_m > 0.0);

        // A snake over MAX_SEARCH_NODES nodes in one cell: the search runs out of budget.
        let snake = snake();
        let end = osm_walker::graph::node_world(*snake.last().unwrap());
        let start = osm_walker::graph::node_world(snake[0]);
        let graph = graph_of(vec![(CELL, vec![(RoadClass::Minor, snake)])]);
        let run = run_pathfind(&graph, &PathSettings::default(), [Some(start), Some(end)]);
        assert_eq!(
            run.message,
            "Search budget of 40000 nodes reached (partial path)"
        );
        let path = run.path.unwrap();
        assert_eq!(path.stop, Stop::Budget);
        assert!(path.length_m > 0.0);
    }

    /// A road zigzagging over more than MAX_SEARCH_NODES nodes inside `CELL`.
    fn snake() -> Vec<osm_walker::cell::NodeId> {
        let mut snake = Vec::new();
        for row in 0..200 {
            let xs: Vec<i64> = (0..202).map(|i| 10 + i * 20).collect();
            let y = 10 + row * 20;
            if row % 2 == 0 {
                snake.extend(xs.iter().map(|&x| at(x, y).0));
            } else {
                snake.extend(xs.iter().rev().map(|&x| at(x, y).0));
            }
        }
        assert!(snake.len() > MAX_SEARCH_NODES);
        snake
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

    fn empty_run() -> Run {
        Run {
            snaps: [None, None],
            path: None,
            message: String::new(),
        }
    }

    /// A road east along y = 1000 from `CELL` (3000) to its edge with `east(1)`, and on from the
    /// `east(1)`/`east(2)` edge to 8600 in `east(2)`; start and end on it.
    struct Road {
        west: Ways,
        middle: Ways,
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
            middle: vec![(RoadClass::Minor, vec![cut, cut2])],
            far: vec![(RoadClass::Minor, vec![cut2, e, e2])],
            start,
            end,
        }
    }

    #[test]
    fn loader_requests_incomplete_cells_and_waits_for_them() {
        let road = sample_road();
        let mut graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        let mut fetch = HashMap::new();
        let mut loader = Loader::new(PathSettings::default(), [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        assert_eq!(run.message, LOADING);
        let path = run.path.as_ref().unwrap();
        assert_eq!((path.stop, path.points.len()), (Stop::Incomplete, 3));
        assert_eq!(loader.fetched.len(), 1);

        // While it loads, no search: the run stays as it was left.
        fetch.insert(east(1), CellState::Loading);
        run.message = "untouched".to_string();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Wait, "untouched"));

        graph.add_cell(cell_of(east(1), road.middle));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Done, ""));
        assert_eq!(run.path.unwrap().stop, Stop::Arrived);
        assert_eq!(loader.fetched.len(), 1);
    }

    #[test]
    fn loader_loads_snap_tiles_and_counts_only_its_requests_against_the_limit() {
        // Limit 1: the end's tile uses it up, so the cell between cannot be requested.
        let road = sample_road();
        let settings = PathSettings {
            tile_limit: 1,
            ..PathSettings::default()
        };
        let mut graph = graph_of(vec![(CELL, road.west.clone())]);
        let fetch = HashMap::new();
        let mut loader = Loader::new(settings, [road.start, road.end]);
        let mut run = empty_run();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(2)]));
        assert_eq!(run.message, LOADING);
        assert!(run.snaps[0].is_some() && run.snaps[1].is_none());

        graph.add_cell(cell_of(east(2), road.far.clone()));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.message, "Tile limit of 1 reached (partial path)");

        // The same, but the map already requested the cell between: waiting for it is free.
        let mut graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        let mut fetch = HashMap::from([(east(1), CellState::Loading)]);
        let mut loader = Loader::new(settings, [road.start, road.end]);
        loader.fetched.insert(east(2));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Wait, LOADING));
        graph.add_cell(cell_of(east(1), road.middle));
        fetch.clear();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Done, ""));
        assert_eq!(loader.fetched.len(), 1);

        // Limit 0 stops before the first request, with nothing to show yet.
        let graph = graph_of(vec![(CELL, sample_road().west)]);
        let settings = PathSettings {
            tile_limit: 0,
            ..settings
        };
        let mut loader = Loader::new(settings, [road.start, road.end]);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.message, "Tile limit of 0 reached");
    }

    #[test]
    fn loader_retries_a_failed_tile_once() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        // Failed before the run, e.g. by Load visible z14.
        let mut fetch = HashMap::from([(east(1), CellState::Failed)]);
        let mut loader = Loader::new(PathSettings::default(), [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        fetch.insert(east(1), CellState::Loading);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Wait);

        fetch.insert(east(1), CellState::Failed);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(
            run.message,
            format!("Tile 14/{}/6039 failed to load (partial path)", CELL.x + 1)
        );
        assert_eq!(run.path.unwrap().stop, Stop::Incomplete);
        assert_eq!(loader.fetched.len(), 1);
    }

    #[test]
    fn loader_retries_a_tile_that_fails_during_the_run_once() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        let mut fetch = HashMap::new();
        let mut loader = Loader::new(PathSettings::default(), [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        // First attempt fails: requested again, still one tile against the limit.
        fetch.insert(east(1), CellState::Failed);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        assert_eq!(loader.fetched.len(), 1);
        // Second attempt fails: the run ends and keeps its partial path.
        fetch.insert(east(1), CellState::Failed);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(
            run.message,
            format!("Tile 14/{}/6039 failed to load (partial path)", CELL.x + 1)
        );
        assert!(!run.path.unwrap().points.is_empty());
    }

    #[test]
    fn loader_may_use_exactly_the_tile_limit() {
        let road = sample_road();
        let settings = PathSettings {
            tile_limit: 2,
            ..PathSettings::default()
        };
        let mut graph = graph_of(vec![(CELL, road.west)]);
        let fetch = HashMap::new();
        let mut loader = Loader::new(settings, [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(2)]));
        graph.add_cell(cell_of(east(2), road.far));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        graph.add_cell(cell_of(east(1), road.middle));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Done, ""));
        assert_eq!(run.path.unwrap().stop, Stop::Arrived);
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
        assert!(state.loading());
    }

    #[test]
    fn loader_says_no_road_only_once_the_snap_tiles_are_in() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west.clone())]);
        let mut loader = Loader::new(PathSettings::default(), [road.start, at(6000, 2000).1]);
        let mut run = empty_run();
        let fetch = HashMap::new();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(
            (step, run.message.as_str()),
            (Step::Fetch(vec![east(1)]), LOADING)
        );

        let mut graph = graph;
        graph.add_cell(cell_of(east(1), Vec::new()));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.message, "No road within 25 m of end");
    }

    #[test]
    fn loader_stops_at_no_route_and_budget_without_fetching() {
        let (a, pa) = at(100, 100);
        let (b, _) = at(300, 100);
        let (c, pc) = at(100, 300);
        let (d, _) = at(300, 300);
        let graph = graph_of(vec![(
            CELL,
            vec![
                (RoadClass::Minor, vec![a, b]),
                (RoadClass::Minor, vec![c, d]),
            ],
        )]);
        let fetch = HashMap::new();
        let mut run = empty_run();
        let mut loader = Loader::new(PathSettings::default(), [pa, pc]);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.path.as_ref().unwrap().stop, Stop::NoRoute);

        let snake = snake();
        let ends = [snake[0], *snake.last().unwrap()].map(osm_walker::graph::node_world);
        let graph = graph_of(vec![(CELL, vec![(RoadClass::Minor, snake)])]);
        let mut loader = Loader::new(PathSettings::default(), ends);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.path.unwrap().stop, Stop::Budget);
        assert!(loader.fetched.is_empty());
    }

    #[test]
    fn start_cancel_and_clears() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west)]);
        let fetch = HashMap::new();
        let mut settings = PathSettings::default();
        let mut state = Pathfind::default();

        state.start(&graph, &settings);
        assert!(!state.loading());
        assert_eq!(
            state.run.as_ref().unwrap().message,
            "Set start and end first"
        );

        state.points = [Some(road.start), Some(road.end)];
        state.start(&graph, &settings);
        assert!(state.loading());
        assert_eq!(state.progress, Some((0, DEFAULT_TILE_LIMIT)));
        assert_eq!(state.run.as_ref().unwrap().message, LOADING);
        // Settings changed mid-run do not reach it.
        settings.snap_m = 1.0;
        assert_eq!(state.loader.as_ref().unwrap().settings.snap_m, 25.0);

        let fetched = state.step(&graph, states(&graph, &fetch));
        assert_eq!(fetched, vec![east(2)]);
        assert_eq!(state.progress, Some((1, DEFAULT_TILE_LIMIT)));
        assert!(state.requested.contains(&east(2)));
        state.cancel();
        assert!(!state.loading());
        assert_eq!(state.run.as_ref().unwrap().message, "Cancelled");
        assert!(state.step(&graph, states(&graph, &fetch)).is_empty());

        // Start again counts from 0; after a search there is a partial path to keep.
        state.start(&graph, &settings);
        assert_eq!(state.progress, Some((0, DEFAULT_TILE_LIMIT)));
        let more = graph_of(vec![
            (CELL, sample_road().west),
            (east(2), sample_road().far),
        ]);
        assert_eq!(state.step(&more, states(&more, &fetch)), vec![east(1)]);
        state.cancel();
        let run = state.run.as_ref().unwrap();
        assert_eq!(run.message, "Cancelled (partial path)");
        assert!(!run.path.as_ref().unwrap().points.is_empty());

        state.picking = Some(End::End);
        state.start(&graph, &settings);
        state.clear_path();
        assert!(!state.loading() && state.run.is_none() && state.progress.is_none());
        assert!(state.points.iter().all(Option::is_some));
        assert_eq!(state.picking, Some(End::End));

        state.start(&graph, &settings);
        state.clear_all();
        assert!(!state.loading() && state.run.is_none());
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
            assert_eq!(parsed.pathfind.tile_limit, DEFAULT_TILE_LIMIT, "{bad}");
            assert_eq!(parsed.pathfind.snap_m, 12.0, "{bad}");
        }
    }

    #[test]
    fn filter_sections_cover_every_class_once() {
        assert_eq!(RoadClass::ALL[FIRST_PATH - 1], RoadClass::Other);
        assert_eq!(RoadClass::ALL[FIRST_PATH], RoadClass::Footway);
        let levels: std::collections::HashSet<_> = LEVELS.iter().map(|l| l.1).collect();
        assert_eq!(levels.len(), 3);
    }
}
