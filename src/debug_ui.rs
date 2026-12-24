//! Debug builds only: a "Debug" pill in the top right that opens the debug window, a hand-drawn
//! card (`ui`) whose body scrolls when taller than the window. A segmented control at its top
//! picks the page; the Graph page has the street graph overlay switch, the graph's node and edge
//! counts, a colour legend and level and road class filters (in a collapsible Filters row). The
//! page, the switches, the filters and whether Filters is open are saved to `debug_config.json` in
//! the working directory whenever they change.
//! The Pathfind page picks a start and end on the map and draws the shortest path between them
//! over the road types it allows, loading the z14 tiles the search reaches (up to a tile limit
//! per press); its snap distance, tile limit and filter are saved too.
//! The Tiles page switches the z14 tile state overlay (`tile_overlay`), shows a colour legend
//! with a count per state, and loads every z14 tile on screen; its switch is saved too.

use macroquad::prelude::*;
use osm_walker::TileId;
use osm_walker::cell::RoadClass;
use osm_walker::graph::StreetGraph;
use osm_walker::mesh::{BRIDGE, GROUND, GraphFilter, JUNCTION_RADIUS, NODE_RADIUS, TUNNEL};
use osm_walker::pathfind::{
    CellState, LOADING, Loader, PathSettings, Run, Step, partial, run_pathfind,
};
use osm_walker::route::Stop;
use osm_walker::style::{self, hex};
use serde_json::{Map, Value};
use std::collections::HashSet;

use crate::label_draw::{LabelFont, Weight};
use crate::pixel;
use crate::tile_overlay::{MAX_ON_SCREEN, TileCounts};
use crate::ui::{
    self, BODY, ButtonKind, CONTROL_H, Column, Icon, Input, MARGIN, Measure, PAD, button_width,
};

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
}

impl Page {
    const ALL: [Page; 3] = [Page::Graph, Page::Pathfind, Page::Tiles];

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
        ("filters_open".to_string(), settings.filters_open.into()),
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

    if let Some(page) = Page::ALL
        .into_iter()
        .find(|page| json["page"].as_str() == Some(page.label()))
    {
        settings.page = page;
    }
    settings.show_graph = flag(&json["show_graph"], settings.show_graph);
    settings.show_tiles = flag(&json["show_tiles"], settings.show_tiles);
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

/// A press and release this close (pixels) is a click, not a drag.
const CLICK_SLOP: f32 = 4.0;

pub fn is_click(press: Vec2, release: Vec2) -> bool {
    press.distance(release) <= CLICK_SLOP
}

/// Which pathfind point: index into `Pathfind::points`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Start,
    End,
}

/// The Pathfind page's state that is not saved.
#[derive(Default)]
pub struct Pathfind {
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
        self.progress = Some((loader.fetched(), loader.settings().tile_limit));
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

/// A Pathfind setting typed into a number field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Snap,
    Limit,
}

/// Takes a typed character into a number field's text: digits, one '.' when `decimal`, at most
/// `FIELD_MAX` characters; anything else is ignored.
pub fn edit(text: &mut String, ch: char, decimal: bool) {
    let ok = ch.is_ascii_digit() || (decimal && ch == '.' && !text.contains('.'));
    if ok && text.chars().count() < FIELD_MAX {
        text.push(ch);
    }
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

/// A field's saved value as text.
fn field_text(field: Field, settings: &PathSettings) -> String {
    match field {
        Field::Snap => settings.snap_m.to_string(),
        Field::Limit => settings.tile_limit.to_string(),
    }
}

/// What the window keeps clear of: the Debug pill's place, the game panel and the attribution.
#[derive(Clone, Copy, Debug)]
pub struct Chrome {
    pub pill: Rect,
    pub panel: Option<Rect>,
    pub attribution: Rect,
}

/// The open window: top right 12 in, 300 wide, as tall as its content up to the space there is;
/// its bottom stays 8 above the game panel or the attribution when they share columns with it.
pub fn window_rect(screen: Vec2, content_h: f32, chrome: &Chrome) -> Rect {
    let x = screen.x - MARGIN - WIDTH;
    let mut bottom = screen.y - MARGIN;
    for other in chrome.panel.iter().chain([&chrome.attribution]) {
        if other.x < x + WIDTH && other.right() > x {
            bottom = bottom.min(other.y - 8.0);
        }
    }
    Rect::new(x, MARGIN, WIDTH, content_h.min(bottom - MARGIN).max(0.0))
}

pub struct DebugUi {
    open: bool,
    settings: Settings,
    /// The settings last read from or written to the config file.
    saved: Settings,
    pathfind: Pathfind,
    /// "Load visible z14" was pressed and not yet taken.
    load_visible: bool,
    /// How far the body is scrolled, in pixels.
    scroll: f32,
    /// Last frame's content height (header, body and padding), which sizes the card.
    content_h: f32,
    /// The number field being typed in, and its text.
    focus: Option<(Field, String)>,
    /// Last frame's Debug pill or open window.
    rect: Rect,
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
            pathfind: Pathfind::default(),
            load_visible: false,
            scroll: 0.0,
            // Full height until the first draw measures it.
            content_h: f32::MAX,
            focus: None,
            rect: Rect::default(),
        }
    }

    /// Opens the window on `page` without saving it, for smoke UI screenshots.
    pub fn open_on(&mut self, page: Page) {
        self.open = true;
        self.settings.page = page;
        self.saved.page = page;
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

    /// The Debug pill or, when open, the window, as last drawn: the map ignores the mouse over it,
    /// labels and the hover card keep clear of it.
    pub fn rect(&self) -> Rect {
        self.rect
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

    /// Typed characters, Backspace, Enter (commit) and Esc (cancel) for the focused field.
    fn type_into_field(&mut self) {
        // Drained every frame, so keys typed while no field is focused never arrive later.
        let typed: Vec<char> = std::iter::from_fn(get_char_pressed).collect();
        let Some((field, text)) = &mut self.focus else {
            return;
        };
        for ch in typed {
            edit(text, ch, *field == Field::Snap);
        }
        if is_key_pressed(KeyCode::Backspace) {
            text.pop();
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            commit(*field, text, &mut self.settings.pathfind);
            self.focus = None;
        } else if is_key_pressed(KeyCode::Escape) {
            self.focus = None;
        }
    }

    /// Draws the Debug pill, or the window when open, and takes their clicks; saves the settings
    /// when they changed.
    pub fn draw(
        &mut self,
        graph: &StreetGraph,
        zoom: f64,
        tiles: &TileCounts,
        font: &LabelFont,
        chrome: Chrome,
    ) {
        self.type_into_field();
        let screen = vec2(screen_width(), screen_height());
        let input = Input {
            mouse: mouse_position().into(),
            pressed: is_mouse_button_pressed(MouseButton::Left),
        };

        if !self.open {
            self.rect = chrome.pill;
            let hovered = chrome.pill.contains(input.mouse);
            ui::draw_debug_pill(font, chrome.pill, hovered);
            if hovered && input.pressed {
                self.open = true;
            }
        } else {
            let measure = |s: &str, size, weight| font.measure(s, size, weight);
            let wheel = mouse_wheel().1;
            let font = Some(font);
            self.window(
                graph, zoom, tiles, font, &measure, chrome, screen, input, wheel,
            );
        }

        if self.settings != self.saved {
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
    ) -> Vec<Rect> {
        let rect = window_rect(screen, self.content_h, &chrome);
        self.rect = rect;
        if font.is_some() {
            ui::card(rect);
        }
        let inner = Rect::new(rect.x + PAD, rect.y + PAD, rect.w - 2.0 * PAD, 0.0);

        let mut head = Column::new(inner, rect, input, font, measure);
        let title = head.take(CONTROL_H);
        let line = ui::baseline(title.y + title.h / 2.0, BODY);
        head.text("Debug", title.x, line, BODY, Weight::SemiBold, style::TEXT);
        let close = Rect::new(title.right() - CONTROL_H, title.y, CONTROL_H, CONTROL_H);
        if head.icon_button(close, Icon::Close, "Close") {
            self.open = false;
            self.focus = None;
        }
        head.gap(8.0);
        let mut page = Page::ALL
            .iter()
            .position(|&p| p == self.settings.page)
            .unwrap_or(0);
        if head.segmented(&Page::ALL.map(Page::label), &mut page) {
            self.settings.page = Page::ALL[page];
            self.scroll = 0.0;
        }
        head.gap(12.0);

        // The body scrolls inside the card under the header.
        let body_top = head.y;
        let clip = Rect::new(
            rect.x,
            body_top,
            rect.w,
            (rect.bottom() - PAD - body_top).max(0.0),
        );
        let body_h = self.content_h - (body_top - rect.y) - PAD;
        if wheel != 0.0 && rect.contains(input.mouse) {
            self.scroll -= wheel.signum() * SCROLL_STEP;
        }
        self.scroll = self.scroll.clamp(0.0, (body_h - clip.h).max(0.0));

        if font.is_some() {
            let dpi = miniquad::window::dpi_scale();
            let gl = unsafe { get_internal_gl() };
            gl.quad_gl.scissor(Some((
                (clip.x * dpi) as i32,
                (clip.y * dpi) as i32,
                (clip.w * dpi) as i32,
                (clip.h * dpi) as i32,
            )));
        }
        let start = Rect::new(inner.x, body_top - self.scroll, inner.w, 0.0);
        let mut col = Column::new(start, clip, input, font, measure);
        // A press anywhere commits the field being typed in; a press on a field focuses it.
        if input.pressed
            && let Some((field, text)) = self.focus.take()
        {
            commit(field, &text, &mut self.settings.pathfind);
        }
        self.load_visible |= page_body(
            &mut col,
            &mut self.settings,
            &mut self.pathfind,
            &mut self.focus,
            graph,
            zoom,
            tiles,
        );
        self.content_h = col.y - start.y + (body_top - rect.y) + PAD;

        if let Some(font) = font {
            unsafe { get_internal_gl() }.quad_gl.scissor(None);
            if let Some((at, name)) = head.tooltip.or(col.tooltip) {
                ui::tooltip(font, at, name);
            }
        }
        head.controls
            .iter()
            .chain(&col.controls)
            .map(|(r, _)| *r)
            .collect()
    }
}

/// Draws (or, with no font, only lays out) `settings.page`'s body; returns whether
/// "Load visible z14" was pressed.
fn page_body(
    col: &mut Column,
    settings: &mut Settings,
    pathfind: &mut Pathfind,
    focus: &mut Option<(Field, String)>,
    graph: &StreetGraph,
    zoom: f64,
    tiles: &TileCounts,
) -> bool {
    match settings.page {
        Page::Graph => {
            graph_page(col, settings, graph, zoom);
            false
        }
        Page::Pathfind => {
            pathfind_page(col, settings, pathfind, focus, graph);
            false
        }
        Page::Tiles => tiles_page(col, settings, tiles, pathfind.requested.len()),
    }
}

/// A row with a status dot (or a hollow ring when `hollow`) before `label` and `count` right.
fn dot_line(col: &mut Column, rgb: u32, hollow: bool, label: &str, count: &str) {
    let r = col.take(20.0);
    let line = ui::baseline(r.y + r.h / 2.0, BODY);
    if col.font.is_some() {
        let c = vec2(r.x + 4.0, r.y + r.h / 2.0);
        if hollow {
            draw_circle_lines(c.x, c.y, 3.5, 1.0, hex(rgb));
        } else {
            ui::status_dot(c, rgb);
        }
    }
    col.text(label, r.x + 16.0, line, BODY, Weight::Regular, style::TEXT);
    col.text_right(
        count,
        r.right(),
        line,
        BODY,
        Weight::Regular,
        style::TEXT_MUTED,
    );
}

/// A filter section: `title` with All and None buttons, then a two-column grid of switches for
/// `items` (label, index into `values`).
fn filter_section(col: &mut Column, title: &str, values: &mut [bool], items: &[(&str, usize)]) {
    let row = col.take(CONTROL_H);
    if let Some(font) = col.font {
        ui::heading(
            font,
            title,
            row.x,
            ui::baseline(row.y + row.h / 2.0, ui::CAPTION),
        );
    }
    let labels = [
        ("All", ButtonKind::Secondary),
        ("None", ButtonKind::Secondary),
    ];
    let width: f32 = labels
        .iter()
        .map(|&(l, k)| button_width(l, k, col.measure) + 8.0)
        .sum::<f32>()
        - 8.0;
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
    let class_items: Vec<(&str, usize)> = RoadClass::ALL
        .iter()
        .map(|&class| (class.label(), class as usize))
        .collect();
    col.gap(8.0);
    filter_section(col, "Levels", &mut filter.levels, &LEVELS);
    col.gap(12.0);
    filter_section(
        col,
        "Classes",
        &mut filter.classes,
        &class_items[..FIRST_PATH],
    );
    col.gap(12.0);
    filter_section(
        col,
        "Paths",
        &mut filter.classes,
        &class_items[FIRST_PATH..],
    );
    true
}

/// Below z14 the page says to zoom in, as the overlay is hidden there.
fn graph_page(col: &mut Column, settings: &mut Settings, graph: &StreetGraph, zoom: f64) {
    col.switch_row("Show roads and nodes", &mut settings.show_graph);
    col.gap(4.0);
    let (nodes, edges) = (graph.node_count(), graph.edge_count());
    col.line(
        &format!("{nodes} nodes · {edges} edges"),
        style::TEXT_MUTED,
        None,
    );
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
        let (cy, line) = (r.y + r.h / 2.0, ui::baseline(r.y + r.h / 2.0, BODY));
        if col.font.is_some() {
            let edge = pixel::round_rect(Rect::new(r.x, cy - 1.5, 16.0, 3.0));
            draw_rectangle(edge.x, edge.y, edge.w, edge.h, hex(edge_rgb));
            draw_circle(r.x + half + 8.0, cy, radius, hex(node_rgb));
        }
        col.text(edge, r.x + 24.0, line, BODY, Weight::Regular, style::TEXT);
        col.text(
            node,
            r.x + half + 24.0,
            line,
            BODY,
            Weight::Regular,
            style::TEXT,
        );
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
    focus: &mut Option<(Field, String)>,
    graph: &StreetGraph,
) {
    col.heading("1 · Points");
    col.gap(4.0);
    let button_w = ["Set start", "Set end", "Cancel"]
        .map(|l| button_width(l, ButtonKind::Secondary, col.measure))
        .into_iter()
        .fold(0.0, f32::max);
    for (i, (end, label)) in [(End::Start, "Set start"), (End::End, "Set end")]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            col.gap(8.0);
        }
        let row = col.take(CONTROL_H);
        let picking = state.picking == Some(end);
        let (label, kind) = if picking {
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
        let status = state.status(end);
        col.text(
            status,
            x + 16.0,
            ui::baseline(cy, BODY),
            BODY,
            Weight::Regular,
            style::TEXT_MUTED,
        );
    }

    col.gap(12.0);
    col.heading("2 · Settings");
    col.gap(4.0);
    let row = col.take(CONTROL_H);
    let line = ui::baseline(row.y + row.h / 2.0, BODY);
    let mut x = row.x;
    for (field, label, unit) in [(Field::Snap, "Snap", "m"), (Field::Limit, "Tile limit", "")] {
        col.text(label, x, line, BODY, Weight::Regular, style::TEXT);
        x += col.width(label, BODY, Weight::Regular) + 8.0;
        let r = Rect::new(x, row.y, FIELD_W, CONTROL_H);
        let shown = match focus {
            Some((f, text)) if *f == field => text.clone(),
            _ => field_text(field, &settings.pathfind),
        };
        let focused = matches!(focus, Some((f, _)) if *f == field);
        if col.field(r, &shown, focused) {
            *focus = Some((field, field_text(field, &settings.pathfind)));
        }
        x += FIELD_W + 4.0;
        col.text(unit, x, line, BODY, Weight::Regular, style::TEXT_SUBTLE);
        x += col.width(unit, BODY, Weight::Regular) + 16.0;
    }

    col.gap(12.0);
    col.heading("3 · Run");
    col.gap(4.0);
    let mut labels = vec![("Start pathfind", ButtonKind::Primary)];
    if state.loading() {
        labels.push(("Cancel", ButtonKind::Secondary));
    }
    match col.buttons(&labels) {
        Some(0) => state.start(graph, &settings.pathfind),
        Some(_) => state.cancel(),
        None => {}
    }
    let tiles = state.progress.map(|(n, limit)| {
        col.gap(8.0);
        let done = n.min(limit) as f32;
        col.progress(&[
            (done, style::ACCENT),
            (limit as f32 - done, style::HAIRLINE),
        ]);
        col.gap(4.0);
        format!("{n} / {limit} tiles")
    });
    if let Some(run) = &state.run {
        let right_w = tiles
            .as_ref()
            .map_or(0.0, |t| col.width(t, BODY, Weight::Regular) + 8.0);
        let measure = |s: &str| col.width(s, BODY, Weight::Regular);
        let lines = ui::wrap(&run.message, col.w - right_w, &measure);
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
            col.line(
                &format!("{length:.0} m · {nodes} nodes{partial}"),
                style::TEXT,
                None,
            );
        }
    }

    // "Clear all" first: "Clear path" comes and goes, and a second click on its place must not
    // wipe the points.
    let mut labels = Vec::new();
    if state.run.is_some() || state.points.iter().any(Option::is_some) {
        labels.push(("Clear all", ButtonKind::Secondary));
    }
    if state.run.is_some() {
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
    if filters(
        col,
        &mut settings.filters_open,
        &mut settings.pathfind.filter,
    ) {
        col.gap(12.0);
        if col
            .buttons(&[("Copy from Graph", ButtonKind::Secondary)])
            .is_some()
        {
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
    dot_line(
        col,
        style::TEXT_SUBTLE,
        true,
        "Requested by pathfind",
        &by_pathfind.to_string(),
    );

    match tiles.not_requested {
        Some(0) => false,
        Some(n) => {
            col.gap(12.0);
            let label = format!("Load visible z14 ({n})");
            col.buttons(&[(label.as_str(), ButtonKind::Secondary)])
                .is_some()
        }
        None => {
            col.gap(12.0);
            let on_screen = tiles.on_screen;
            col.wrapped(
                &format!("Zoom in to load: {on_screen} tiles on screen, at most {MAX_ON_SCREEN}"),
                style::TEXT_MUTED,
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osm_walker::pathfind::DEFAULT_TILE_LIMIT;
    use std::collections::HashMap;

    use crate::ui::tests::fake_measure;

    /// The chrome around the window at `screen`, with the game panel.
    fn chrome_at(screen: Vec2) -> (Chrome, Rect) {
        let corners = crate::ui::corners(screen, &fake_measure);
        let panel = crate::game_panel::layout(screen, corners.attribution).card;
        let chrome = Chrome {
            pill: corners.debug,
            panel: Some(panel),
            attribution: corners.attribution,
        };
        (chrome, corners.fps)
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
        let (chrome, _) = chrome_at(screen);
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
            )
        };
        lay();
        let controls = lay();
        let rect = ui.rect;
        let body_top = rect.y + PAD + CONTROL_H + 8.0 + crate::ui::SEGMENTED_H + 12.0;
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
            // After the close button and the tabs.
            let ys: Vec<f32> = controls[2..].iter().map(|r| r.y).collect();
            (rect, ys)
        };
        // Set start, Set end, Snap, Tile limit, Start pathfind, (Clear all,) Filters.
        assert_eq!(
            rows(0),
            (
                Rect::new(488.0, 12.0, 300.0, 348.0),
                vec![124.0, 160.0, 220.0, 220.0, 280.0, 320.0]
            )
        );
        for points in [1, 2] {
            assert_eq!(
                rows(points),
                (
                    Rect::new(488.0, 12.0, 300.0, 388.0),
                    vec![124.0, 160.0, 220.0, 220.0, 280.0, 320.0, 360.0]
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
        assert_eq!((clear_all.x, clear_all.y), (500.0, clear_path.y));
        assert!(clear_path.x > clear_all.right());

        frame(&mut ui, clear_path.center(), true, 0.0);
        assert!(ui.pathfind.run.is_none());
        let after = frame(&mut ui, away, false, 0.0);
        assert_eq!(after.len(), bare + 1);
        // Only the run's lines above it are gone.
        assert_eq!(
            after[7],
            Rect {
                y: 320.0,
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
        // Close, tabs and "Show tiles".
        assert_eq!(tiles(Some(0)), (286.0, 3));
        assert_eq!(tiles(Some(1)), (326.0, 4));
        let (bottom, controls) = tiles(None);
        assert!(bottom > 286.0 && controls == 3, "{bottom}");
    }

    #[test]
    fn window_stays_clear_of_the_panel_and_fps() {
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0), vec2(1200.0, 900.0)] {
            let (chrome, fps) = chrome_at(screen);
            for content_h in [100.0, 400.0, f32::MAX] {
                let r = window_rect(screen, content_h, &chrome);
                assert_eq!((r.y, r.right()), (MARGIN, screen.x - MARGIN), "{screen}");
                assert!(
                    r.h <= content_h && r.bottom() <= screen.y - MARGIN,
                    "{screen}"
                );
                for other in [chrome.panel.unwrap(), chrome.attribution, fps] {
                    assert!(apart(r, other), "{screen}: {r:?} {other:?}");
                }
            }
        }
        // At 480x360 the panel shares columns with the window, which ends 8 above it.
        let screen = vec2(480.0, 360.0);
        let (chrome, _) = chrome_at(screen);
        let r = window_rect(screen, f32::MAX, &chrome);
        assert_eq!(r.bottom(), chrome.panel.unwrap().y - 8.0);
    }

    #[test]
    fn number_fields_take_digits_and_commit_or_keep() {
        let mut text = String::new();
        for ch in "1a2.5.x".chars() {
            edit(&mut text, ch, true);
        }
        assert_eq!(text, "12.5");
        let mut whole = String::new();
        for ch in "3.14159265".chars() {
            edit(&mut whole, ch, false);
        }
        assert_eq!(whole, "314159");

        let mut settings = PathSettings::default();
        commit(Field::Snap, "12.5", &mut settings);
        commit(Field::Limit, "40", &mut settings);
        assert_eq!((settings.snap_m, settings.tile_limit), (12.5, 40));
        for bad in ["", ".", "1.2.3"] {
            commit(Field::Snap, bad, &mut settings);
            commit(Field::Limit, bad, &mut settings);
        }
        assert_eq!((settings.snap_m, settings.tile_limit), (12.5, 40));
        assert_eq!(field_text(Field::Snap, &settings), "12.5");
        assert_eq!(field_text(Field::Limit, &settings), "40");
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
        assert!(state.loading());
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
        assert_eq!(state.loader.as_ref().unwrap().settings().snap_m, 25.0);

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

    /// One frame of the open window with the mouse at `mouse`; returns the controls' rects. The
    /// Pathfind page with open filters is at 480x360, so it has to scroll; the rest at 800x600.
    fn frame(ui: &mut DebugUi, mouse: Vec2, pressed: bool, wheel: f32) -> Vec<Rect> {
        let screen = if ui.settings.page == Page::Pathfind && ui.settings.filters_open {
            vec2(480.0, 360.0)
        } else {
            vec2(800.0, 600.0)
        };
        let (chrome, _) = chrome_at(screen);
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
        // Close, the page tabs, then Set start and Set end.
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
        assert_eq!(ui.focus, Some((Field::Snap, "25".to_string())));

        ui.focus = Some((Field::Snap, "12.5".to_string()));
        // A press on the map, away from the window.
        frame(&mut ui, vec2(20.0, 200.0), true, 0.0);
        assert_eq!(ui.focus, None);
        assert_eq!(ui.settings.pathfind.snap_m, 12.5);

        // Text that does not parse keeps the saved value.
        ui.focus = Some((Field::Limit, String::new()));
        frame(&mut ui, vec2(20.0, 200.0), true, 0.0);
        assert_eq!(ui.settings.pathfind.tile_limit, DEFAULT_TILE_LIMIT);
    }

    #[test]
    fn presses_on_tabs_filters_and_close_change_the_window() {
        let mut ui = open_on(Page::Graph, false);
        let controls = frame(&mut ui, vec2(-1.0, -1.0), false, 0.0);
        // Close, tabs, "Show roads and nodes", Filters.
        let (close, tabs, show, filters) = (controls[0], controls[1], controls[2], controls[3]);
        frame(&mut ui, show.center(), true, 0.0);
        assert!(ui.settings.show_graph);
        frame(&mut ui, filters.center(), true, 0.0);
        assert!(ui.settings.filters_open);

        // The right third of the tabs is Tiles.
        let tiles = vec2(tabs.right() - tabs.w / 6.0, tabs.center().y);
        frame(&mut ui, tiles, true, 0.0);
        assert_eq!(ui.settings.page, Page::Tiles);

        frame(&mut ui, close.center(), true, 0.0);
        assert!(!ui.open);
    }

    #[test]
    fn filter_sections_cover_every_class_once() {
        assert_eq!(RoadClass::ALL[FIRST_PATH - 1], RoadClass::Other);
        assert_eq!(RoadClass::ALL[FIRST_PATH], RoadClass::Footway);
        let levels: std::collections::HashSet<_> = LEVELS.iter().map(|l| l.1).collect();
        assert_eq!(levels.len(), 3);
    }
}
