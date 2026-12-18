//! Debug builds only: a button in the top right that toggles the debug window. A dropdown at its
//! top picks the page; the Graph page has the street graph overlay switch, the graph's node and
//! edge counts, a colour legend and level and road class filters. The page, the switch and the
//! filters are saved to `debug_config.json` in the working directory whenever they change.

use macroquad::prelude::*;
use macroquad::ui::{
    Skin, Ui, hash, root_ui,
    widgets::{Button, Checkbox, ComboBox, Window},
};
use osm_walker::cell::RoadClass;
use osm_walker::graph::StreetGraph;
use osm_walker::mesh::{BRIDGE, GROUND, GraphFilter, TUNNEL};
use osm_walker::style;
use serde_json::{Map, Value, json};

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
}

impl Page {
    const ALL: [Page; 1] = [Page::Graph];

    fn label(self) -> &'static str {
        match self {
            Page::Graph => "Graph",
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
}

pub fn config_json(settings: &Settings) -> String {
    let levels: Map<String, Value> = LEVELS
        .iter()
        .map(|&(label, i)| (label.to_string(), settings.filter.levels[i].into()))
        .collect();
    let classes: Map<String, Value> = RoadClass::ALL
        .iter()
        .map(|&class| {
            let on = settings.filter.classes[class as usize];
            (class.label().to_string(), on.into())
        })
        .collect();
    let json = json!({
        "page": settings.page.label(),
        "show_graph": settings.show_graph,
        "levels": levels,
        "classes": classes,
    });
    serde_json::to_string_pretty(&json).expect("plain JSON") + "\n"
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
    for (label, i) in LEVELS {
        let on = &mut settings.filter.levels[i];
        *on = flag(&json["levels"][label], *on);
    }
    for class in RoadClass::ALL {
        let on = &mut settings.filter.classes[class as usize];
        *on = flag(&json["classes"][class.label()], *on);
    }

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
        }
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

    pub fn draw(&mut self, graph: &StreetGraph, zoom: f64) {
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

    let filter = &mut settings.filter;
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

#[cfg(test)]
mod tests {
    use super::*;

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

        let text = config_json(&settings);
        assert!(text.contains("\"Rail/transit\": false"), "{text}");
        assert!(text.contains("\"page\": \"Graph\""), "{text}");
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
            r#"{"page":"Nope"}"#,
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
    }

    #[test]
    fn filter_sections_cover_every_class_once() {
        assert_eq!(RoadClass::ALL[FIRST_PATH - 1], RoadClass::Other);
        assert_eq!(RoadClass::ALL[FIRST_PATH], RoadClass::Footway);
        let levels: std::collections::HashSet<_> = LEVELS.iter().map(|l| l.1).collect();
        assert_eq!(levels.len(), 3);
    }
}
