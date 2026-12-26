//! The editor, `cargo run editor`: the game's map with a property panel on its right. In
//! Neighbourhoods mode every area has a colour of its own, a click on one selects it, and the panel
//! edits the conditions that open it for the player. Every edit is saved at once to
//! `conditions::path()`, which the game reads.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use macroquad::prelude::*;
use osm_walker::conditions::{self, Condition, Conditions};
use osm_walker::fetch::TileFetcher;
#[cfg(debug_assertions)]
use osm_walker::graph::StreetGraph;
#[cfg(debug_assertions)]
use osm_walker::hover::hit_test;
use osm_walker::labels::{self, Placement};
use osm_walker::neighbourhoods::AREAS;
use osm_walker::style::{self, hex};
use osm_walker::{TILE_SIZE, TileId, View, world_fraction};

use crate::areas::{self, AreaMap};
use crate::label_draw::{self, LabelFont, Weight};
use crate::render::{self, ReadyTile, TileTransform};
use crate::ui::{self, ButtonKind, Column, Icon, Look, Tip};
use crate::{
    CACHE_DIR, FpsCounter, MAX_ZOOM, MIN_ZOOM, OFF_WINDOW, SMOKE_ENV, SMOKE_TIMEOUT, START_LAT,
    START_LON, TileState, ZOOM_STEP, budget, fail, key_zoom_steps, request_tile,
};
#[cfg(debug_assertions)]
use crate::{cell_state, debug_ui, graph_overlay, load, tile_overlay};

pub const WINDOW: (f32, f32) = (1280.0, 720.0);
/// With `SMOKE_ENV`, what the shot shows: `neighbourhoods`, `dropdown` (open) or the key of the
/// area to select, then any of `;folded`, `;w=<panel width>`, `;scroll=<px>`, `;mouse=<x>,<y>`,
/// `;z=<zoom>`, `;at=<lat>,<lon>`, `;type=<element>`, `;debug=<debug page>`; `none` or nothing for
/// mode None.
const SHOT_ENV: &str = "OSM_WALKER_EDITOR_SHOT";
const START_ZOOM: f64 = 12.0;
const PANEL_W: f32 = 300.0;
const MIN_PANEL_W: f32 = 260.0;
/// The credits and the debug window fit in it.
const MIN_MAP_W: f32 = 324.0;
/// A press that moves less than this is a click, not a drag.
const CLICK_PX: f32 = 4.0;
const MAX_DIGITS: usize = 4;

/// Whether the app was started as `osm_walker editor`.
pub fn is_wanted() -> bool {
    std::env::args().nth(1).is_some_and(|arg| arg == "editor")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    None,
    Neighbourhoods,
}

impl Mode {
    const ALL: [Mode; 2] = [Mode::None, Mode::Neighbourhoods];

    fn name(self) -> &'static str {
        match self {
            Mode::None => "None",
            Mode::Neighbourhoods => "Neighbourhoods",
        }
    }
}

/// The list element being typed in.
struct Typing {
    index: usize,
    /// Digits only.
    text: String,
    /// How many digits are left of the text cursor.
    caret: usize,
    /// When the cursor last moved: it blinks from there, so it shows while typing.
    moved: f64,
}

impl Typing {
    fn insert(&mut self, digit: char) {
        if self.text.len() < MAX_DIGITS {
            self.text.insert(self.caret, digit);
            self.caret += 1;
        }
    }

    fn key(&mut self, key: KeyCode) {
        match key {
            KeyCode::Left => self.caret = self.caret.saturating_sub(1),
            KeyCode::Right => self.caret = (self.caret + 1).min(self.text.len()),
            KeyCode::Home => self.caret = 0,
            KeyCode::End => self.caret = self.text.len(),
            KeyCode::Backspace if self.caret > 0 => {
                self.caret -= 1;
                self.text.remove(self.caret);
            }
            KeyCode::Delete if self.caret < self.text.len() => {
                self.text.remove(self.caret);
            }
            _ => {}
        }
    }
}

/// The place between the characters of `text`, right-aligned at `right`, nearest to `x`.
fn caret_at(text: &str, right: f32, x: f32, width: &dyn Fn(&str) -> f32) -> usize {
    let distance = |&at: &usize| (right - width(&text[at..]) - x).abs();
    (0..=text.len())
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(0)
}

struct Editor {
    conditions: Conditions,
    mode: Mode,
    /// The mode picked in this frame.
    picked: Option<Mode>,
    dropdown: bool,
    /// Index into `AREAS`.
    selected: Option<usize>,
    typing: Option<Typing>,
    /// How the panel shows the conditions of any area.
    list: ArrayProperty,
    /// Whether the last save worked; None before the first edit.
    saved: Option<bool>,
}

impl Editor {
    fn save(&mut self) {
        let result = conditions::save(&conditions::path(), &self.conditions);
        if let Err(error) = &result {
            eprintln!("could not save the conditions: {error}");
        }
        self.saved = Some(result.is_ok());
    }

    /// Changes the selected area's conditions with `change` and saves them if they differ.
    fn edit(&mut self, change: impl FnOnce(&mut Vec<Condition>)) {
        let Some(i) = self.selected else { return };
        let key = &AREAS[i].key;
        let old = self.conditions.get(key).cloned().unwrap_or_default();
        let mut new = old.clone();
        change(&mut new);
        if new == old {
            return;
        }
        if new.is_empty() {
            self.conditions.remove(key);
        } else {
            self.conditions.insert(key.clone(), new);
        }
        self.save();
    }

    /// Ends typing; an empty field keeps the old count.
    fn commit(&mut self) {
        let Some(Typing { index, text, .. }) = self.typing.take() else {
            return;
        };
        if let Ok(goals) = text.parse() {
            self.edit(|list| list[index] = Condition::GoalsCompleted(goals));
        }
    }

    fn select(&mut self, area: Option<usize>) {
        self.typing = None;
        self.list.scroll = 0.0;
        self.selected = area;
    }

    fn keys(&mut self) {
        // Drained every frame, so keys typed while the field is not focused never arrive later.
        let typed: Vec<char> = std::iter::from_fn(get_char_pressed)
            .filter(char::is_ascii_digit)
            .collect();
        if let Some(typing) = &mut self.typing {
            let keys = get_keys_pressed();
            if !typed.is_empty() || !keys.is_empty() {
                typing.moved = get_time();
            }
            typed.into_iter().for_each(|digit| typing.insert(digit));
            keys.into_iter().for_each(|key| typing.key(key));
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            self.commit();
        }
        if is_key_pressed(KeyCode::Escape) {
            if self.dropdown {
                self.dropdown = false;
            } else if self.typing.take().is_none() {
                self.selected = None;
            }
        }
    }

    /// Draws the panel and takes its clicks; returns the tooltip it wants.
    fn panel(
        &mut self,
        panel: Rect,
        font: &LabelFont,
        mouse: Vec2,
        pressed: bool,
        wheel: f32,
    ) -> Option<Tip> {
        draw_rectangle(panel.x, panel.y, panel.w, panel.h, hex(style::SURFACE));

        let measure = font.measurer();
        let content = Rect::new(panel.x + 12.0, 12.0, panel.w - 24.0, panel.h - 24.0);
        // The open list covers the panel under it.
        let covered = self.dropdown;
        let input = ui::Input {
            mouse: if covered { OFF_WINDOW } else { mouse },
            pressed: pressed && !covered,
        };
        let mut column = Column::new(content, panel, input, Some(font), &measure);
        let select = property_row(&mut column, "Mode");

        let mut tip = None;
        if self.mode == Mode::Neighbourhoods {
            ui::divider(content.x, 52.0, content.w);
            column.gap(24.0);
            let wheel = if panel.contains(input.mouse) {
                wheel
            } else {
                0.0
            };
            tip = self.properties(&mut column, font, panel.h - 48.0, wheel);
            if let Some(saved) = self.saved {
                let row = Rect::new(content.x, panel.h - 40.0, content.w, ui::CONTROL_H);
                let cy = row.center().y;
                if saved {
                    column.text("Saved", row.x, cy, ui::caption(style::TEXT_SUBTLE));
                } else {
                    column.text("Could not save", row.x, cy, ui::strong(style::TEXT));
                    let w = ui::button_width("Retry", ButtonKind::Secondary, &measure);
                    let retry = Rect::new(row.right() - w, row.y, w, row.h);
                    if column.button(retry, "Retry", ButtonKind::Secondary) {
                        self.save();
                    }
                }
            }
        }

        let tip = tip.or(column.tooltip);
        self.draw_dropdown(select, font, mouse, pressed);
        tip
    }

    /// The selected area's name and properties, down to `bottom` at most.
    fn properties(
        &mut self,
        column: &mut Column,
        font: &LabelFont,
        bottom: f32,
        wheel: f32,
    ) -> Option<Tip> {
        let Some(area) = self.selected.map(|i| &AREAS[i]) else {
            let row = column.take(20.0);
            let look = ui::body(style::TEXT_SUBTLE);
            column.text("Click a neighbourhood", row.x, row.center().y, look);
            return None;
        };
        let look = Look(ui::TITLE, Weight::SemiBold, hex(style::TEXT));
        let row = column.take(24.0);
        let width = |s: &str| font.measure(s, look.0, look.1);
        let name = ui::ellipsize(&area.name, row.w, &width);
        column.text(&name, row.x, row.center().y, look);
        let hovered = row.contains(column.input.mouse);
        let tip = (name != area.name && hovered).then(|| Tip {
            at: row.center(),
            label: area.name.clone(),
        });

        column.gap(12.0);
        let list = self.conditions.get(&area.key).cloned().unwrap_or_default();
        let typing = &mut self.typing;
        let element = |column: &mut Column, i: usize, r: Rect| {
            let Condition::GoalsCompleted(goals) = list[i];
            let field = Rect::new(r.right() - 52.0, r.y, 52.0, r.h);
            let label = ui::ellipsize(list[i].name(), field.x - 8.0 - r.x, &|s| column.width(s));
            column.text(&label, r.x, r.center().y, ui::body(style::TEXT));
            let typed = typing.as_ref().filter(|t| t.index == i);
            let shown = typed.map_or(goals.to_string(), |t| t.text.clone());
            let caret = typed.map(|t| ui::Caret {
                at: t.caret,
                shown: (get_time() - t.moved) % 1.0 < 0.5,
            });
            if column.field(field, &shown, caret) {
                let (right, x) = (field.right() - 8.0, column.input.mouse.x);
                *typing = Some(Typing {
                    index: i,
                    caret: caret_at(&shown, right, x, &|s| column.width(s)),
                    text: shown,
                    moved: get_time(),
                });
            }
        };
        let edit = self
            .list
            .show(column, "Conditions", list.len(), bottom, wheel, element);
        match edit {
            Some(ArrayEdit::Add) => self.edit(|list| list.push(Condition::default())),
            Some(ArrayEdit::Remove(i)) => self.edit(|list| {
                list.remove(i);
            }),
            None => {}
        }
        tip
    }

    /// The mode dropdown, drawn last: open, its list covers what is under it.
    fn draw_dropdown(&mut self, r: Rect, font: &LabelFont, mouse: Vec2, pressed: bool) {
        let hovered = r.contains(mouse);
        let plain = ui::body(style::TEXT);
        let name = self.mode.name();
        value_button(font, r, name, Icon::ChevronDown, self.dropdown, hovered);
        if !self.dropdown {
            self.dropdown = pressed && hovered;
            return;
        }

        let h = Mode::ALL.len() as f32 * ui::CONTROL_H + 8.0;
        let list = Rect::new(r.x, r.bottom() + 4.0, r.w, h);
        ui::shadow(list, 8.0, 2, 0.06);
        ui::rounded_rect(list, 8.0, hex(style::SURFACE));
        for (i, mode) in Mode::ALL.into_iter().enumerate() {
            let y = list.y + 4.0 + i as f32 * ui::CONTROL_H;
            let row = Rect::new(list.x + 4.0, y, list.w - 8.0, ui::CONTROL_H);
            let cy = row.center().y;
            if row.contains(mouse) {
                ui::rounded_rect(row, 6.0, hex(style::TRACK));
            }
            if mode == self.mode {
                ui::text(font, mode.name(), row.x + 10.0, cy, ui::strong(style::TEXT));
                let at = vec2(row.right() - 14.0, cy);
                ui::icon(Icon::Check, at, hex(style::ACCENT));
            } else {
                ui::text(font, mode.name(), row.x + 10.0, cy, plain);
            }
            if pressed && row.contains(mouse) {
                self.mode = mode;
                self.picked = Some(mode);
                if mode == Mode::None {
                    self.select(None);
                }
            }
        }
        // A press off the list only closes it.
        self.dropdown = !pressed;
    }
}

/// A property's name; returns the place of its value.
fn property_row(column: &mut Column, name: &str) -> Rect {
    let row = column.take(ui::CONTROL_H);
    column.text(name, row.x, row.center().y, ui::body(style::TEXT_MUTED));
    let label_w = (row.w * 0.3).max(84.0);
    Rect::new(row.x + label_w, row.y, row.w - label_w, row.h)
}

/// A property's value as a button that opens something.
fn value_button(font: &LabelFont, r: Rect, label: &str, icon: Icon, active: bool, hovered: bool) {
    let (fill, border) = match (active, hovered) {
        (true, _) => (style::SURFACE, style::ACCENT),
        (_, true) => (style::TRACK, style::CONTROL_BORDER),
        _ => (style::SURFACE, style::CONTROL_BORDER),
    };
    ui::bordered(r, ui::CONTROL_RADIUS, hex(fill), border);
    let cy = r.center().y;
    ui::text(font, label, r.x + 10.0, cy, ui::body(style::TEXT));
    ui::icon(icon, vec2(r.right() - 14.0, cy), hex(style::TEXT_MUTED));
}

enum ArrayEdit {
    Add,
    Remove(usize),
}

/// A property that is a list of anything: its size, which folds the elements in a box under it.
struct ArrayProperty {
    open: bool,
    scroll: f32,
}

impl ArrayProperty {
    /// `element` draws element `i` in the rect it gets. The box ends at `bottom` at most; more
    /// elements than fit scroll.
    fn show(
        &mut self,
        column: &mut Column,
        name: &str,
        size: usize,
        bottom: f32,
        wheel: f32,
        mut element: impl FnMut(&mut Column, usize, Rect),
    ) -> Option<ArrayEdit> {
        const PAD: f32 = 8.0;
        const STEP: f32 = ui::CONTROL_H + 4.0;

        let value = property_row(column, name);
        let hovered = column.hovered(value);
        let icon = if self.open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        if let Some(font) = column.font {
            value_button(font, value, &format!("Size {size}"), icon, false, hovered);
        }
        if column.input.pressed && hovered {
            self.open = !self.open;
        }
        if !self.open {
            return None;
        }

        column.gap(4.0);
        let top = column.y + PAD;
        let full = (size as f32 * STEP - 4.0).max(0.0);
        let below = PAD + ui::CONTROL_H + PAD;
        let rows_h = full.min((bottom - below - top).max(0.0));
        self.scroll = (self.scroll - wheel.clamp(-1.0, 1.0) * STEP).clamp(0.0, full - rows_h);
        let add_y = if size == 0 { top } else { top + rows_h + PAD };
        let frame = column.take(add_y + ui::CONTROL_H + PAD - column.y);
        ui::bordered(frame, 8.0, hex(style::SURFACE), style::HAIRLINE);
        let inner = Rect::new(frame.x + PAD, top, frame.w - 2.0 * PAD, rows_h);

        let mut edit = None;
        if size > 0 {
            let clip = std::mem::replace(&mut column.clip, inner);
            ui::scissor(Some(inner));
            for i in 0..size {
                let y = top - self.scroll + i as f32 * STEP;
                if y + ui::CONTROL_H <= inner.y || y >= inner.bottom() {
                    continue;
                }
                let r = Rect::new(inner.x, y, inner.w, ui::CONTROL_H);
                let index = ui::caption(style::TEXT_SUBTLE);
                column.text(&i.to_string(), r.x, r.center().y, index);
                element(column, i, Rect::new(r.x + 24.0, y, r.w - 56.0, r.h));
                let remove = Rect::new(r.right() - 28.0, y, 28.0, r.h);
                if column.icon_button(remove, Icon::Close, "Remove element") {
                    edit = Some(ArrayEdit::Remove(i));
                }
            }
            ui::scissor(None);
            column.clip = clip;
        }
        if full > rows_h {
            let y = top + rows_h * self.scroll / full;
            let thumb = Rect::new(frame.right() - 6.0, y, 4.0, rows_h * rows_h / full);
            ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
        }
        let add = Rect::new(inner.x, add_y, inner.w, ui::CONTROL_H);
        if column.button(add, "Add element", ButtonKind::Secondary) {
            // To the new element: clamped to the end next frame.
            self.scroll = f32::MAX;
            edit = Some(ArrayEdit::Add);
        }
        edit
    }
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
    let path = conditions::path();
    // Going on with a broken file would overwrite it with the next edit.
    let conditions = conditions::load(&path)
        .unwrap_or_else(|error| fail(&format!("{}: {error}", path.display())));
    let mut editor = Editor {
        conditions,
        mode: Mode::None,
        picked: None,
        dropdown: false,
        selected: None,
        typing: None,
        list: ArrayProperty {
            open: true,
            scroll: 0.0,
        },
        saved: None,
    };
    let mut splitter = Splitter {
        panel_w: PANEL_W,
        grab: None,
        active: false,
    };
    let mut shot_mouse = OFF_WINDOW;
    let mut start_zoom = START_ZOOM;
    let mut start = (START_LAT, START_LON);
    #[cfg(debug_assertions)]
    let mut page = None;
    let smoke = std::env::var(SMOKE_ENV).ok();
    if let Some(shot) = std::env::var(SHOT_ENV).ok().filter(|_| smoke.is_some()) {
        editor.mode = Mode::Neighbourhoods;
        for (i, part) in shot.split(';').enumerate() {
            let number = |s: &str| s.parse::<f32>().expect("a number");
            match part.split_once('=') {
                Some(("w", w)) => splitter.panel_w = number(w),
                Some(("scroll", px)) => editor.list.scroll = number(px),
                Some(("mouse", at)) => {
                    let (x, y) = at.split_once(',').expect("x,y");
                    shot_mouse = vec2(number(x), number(y));
                }
                #[cfg(debug_assertions)]
                Some(("debug", name)) => page = debug_ui::Page::parse(name),
                Some(("at", at)) => {
                    let (lat, lon) = at.split_once(',').expect("lat,lon");
                    start = (number(lat) as f64, number(lon) as f64);
                }
                Some(("z", zoom)) => start_zoom = number(zoom) as f64,
                Some(("type", index)) => {
                    let index = number(index) as usize;
                    let i = editor.selected.expect("an area");
                    let Condition::GoalsCompleted(goals) = editor.conditions[&AREAS[i].key][index];
                    let text = goals.to_string();
                    editor.typing = Some(Typing {
                        index,
                        caret: text.len(),
                        text,
                        // Never blinks off in the shot.
                        moved: 1e9,
                    });
                }
                _ if part == "none" => editor.mode = Mode::None,
                _ if part == "folded" => editor.list.open = false,
                _ if part == "dropdown" => editor.dropdown = true,
                _ if i == 0 => editor.selected = AREAS.iter().position(|a| a.key == part),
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
    let mut area_map = AreaMap::new();
    let mut fps = FpsCounter::default();
    // As in the game, but with no player and with settings of its own.
    #[cfg(debug_assertions)]
    let (mut graph, mut overlay, mut debug_ui) = {
        let mut ui = debug_ui::DebugUi::for_editor();
        ui.settings.show_areas = editor.mode == Mode::Neighbourhoods;
        if let Some(page) = page {
            ui.open_on(page);
            ui.settings.show_graph = page == debug_ui::Page::Graph;
        }
        (
            StreetGraph::default(),
            graph_overlay::GraphOverlay::new(),
            ui,
        )
    };
    #[cfg(debug_assertions)]
    let mut pending_cells = VecDeque::new();
    let mut placement: Option<(f64, Placement)> = None;
    let mut tip_fade = ui::TipFade::default();
    let mut view = View {
        center: world_fraction(start.0, start.1),
        zoom: start_zoom,
    };
    let mut last_mouse = Vec2::ZERO;
    let mut last_map_w: Option<f32> = None;
    // Where the left press on the map was, while it is down.
    let mut press_at: Option<Vec2> = None;
    let mut panning = false;
    let mut opened = false;

    loop {
        if is_quit_requested() {
            editor.commit();
            std::process::exit(0);
        }
        let mouse: Vec2 = if smoke.is_some() {
            shot_mouse
        } else {
            mouse_position().into()
        };
        let pressed = is_mouse_button_pressed(MouseButton::Left);
        #[cfg(debug_assertions)]
        let debug_keys = debug_ui.wants_esc();
        #[cfg(not(debug_assertions))]
        let debug_keys = false;
        // A number field of the debug window or a pick there takes the keys itself.
        if !debug_keys {
            editor.keys();
        }
        if pressed {
            // Before the press does anything, so it can't move the element being typed in.
            editor.commit();
        }
        let free = press_at.is_none() && !editor.dropdown;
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
        let on_map = window.contains(mouse) && !editor.dropdown && !over_ui;
        #[cfg(debug_assertions)]
        let mut map_click = None;

        if pressed && on_map {
            (press_at, panning) = (Some(mouse), false);
        }
        if let Some(from) = press_at {
            panning |= from.distance(mouse) >= CLICK_PX;
            if panning {
                let scale = view.world_pixels();
                view.center.0 -= (mouse.x - last_mouse.x) as f64 / scale;
                view.center.1 -= (mouse.y - last_mouse.y) as f64 / scale;
            }
            if !is_mouse_button_down(MouseButton::Left) {
                press_at = None;
                let world = view.screen_to_world(pixel, screen);
                // A click that sets a pathfind point does nothing else.
                #[cfg(debug_assertions)]
                let picks = debug_ui.pathfind.picking.is_some();
                #[cfg(not(debug_assertions))]
                let picks = false;
                #[cfg(debug_assertions)]
                if !panning {
                    map_click = Some(world);
                }
                if !panning && !picks && editor.mode == Mode::Neighbourhoods {
                    editor.select(areas::area_at(world));
                }
                panning = false;
            }
        }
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
        let unprepared = tiles.iter_mut().filter_map(|(tile, state)| match state {
            TileState::Ready(ready) if nearby.contains(tile) && !ready.is_prepared(drawn.zoom) => {
                Some((tile.z, ready.as_mut()))
            }
            _ => None,
        });
        render::prepare(unprepared, drawn.zoom, &font);

        if !matches!(&placement, Some((zoom, _)) if *zoom == drawn.zoom) {
            let reference = visible[0];
            let scale = TILE_SIZE * 2f64.powf(drawn.zoom - reference.z as f64);
            placement = Some((drawn.zoom, Placement::new(reference, scale as f32)));
        }
        let (_, placement) = placement.as_mut().expect("set above");
        let ready_tile = |tile: &TileId| match tiles.get(tile) {
            Some(TileState::Ready(ready)) => Some(ready.as_ref()),
            _ => None,
        };
        placement.add(
            nearby
                .iter()
                .filter_map(|&tile| Some((tile, ready_tile(&tile)?.labels.as_slice()))),
        );
        let transform = |tile: TileId| TileTransform::new(tile, &drawn, screen);
        let ready: Vec<(&ReadyTile, TileTransform)> = visible
            .iter()
            .filter_map(|&tile| Some((ready_tile(&tile)?, transform(tile))))
            .collect();
        let offset = transform(placement.reference()).origin;
        let label_area = Rect::new(-4.0, -4.0, map.x + 8.0, map.y + 8.0);
        let placed: Vec<_> = placement
            .visible(offset, label_area)
            .into_iter()
            .filter_map(|placed| {
                let (tile, index) = placed.source();
                Some((ready_tile(&tile)?.labels.get(index)?, placed))
            })
            .collect();

        clear_background(hex(style::BACKGROUND));
        render::draw_tiles(&map_pipeline, &ready, drawn.zoom);
        #[cfg(debug_assertions)]
        let show_areas = debug_ui.settings.show_areas;
        #[cfg(not(debug_assertions))]
        let show_areas = editor.mode == Mode::Neighbourhoods;
        let hovered = (on_map && !panning)
            .then(|| areas::area_at(drawn.screen_to_world(pixel, screen)))
            .flatten();
        if show_areas {
            area_map.draw_fills(&editor.conditions, 0, &drawn, screen);
        }
        let selects = editor.mode == Mode::Neighbourhoods;
        if let Some(area) = hovered.filter(|_| selects && hovered != editor.selected) {
            area_map.draw_hovered(area, &drawn, screen);
        }
        if let Some(area) = editor.selected {
            area_map.draw_selected(area, &drawn, screen);
        }
        if !show_areas {
            label_draw::draw_labels(&placed, offset, &font, &icons);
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
                    .filter(|tile| ready_tile(tile).is_some())
                    .map(|&tile| (tile, transform(tile)))
                    .collect();
                loaded &= overlay.draw(&graph, &cells, &mut budget);
                if on_map && !panning {
                    hover_card = hit_test(&graph, &filter, &drawn, screen, pixel);
                }
            }
        }
        // Over the graph, whose dots would cut through the names.
        if show_areas {
            area_map.draw_labels(&editor.conditions, 0, &drawn, screen, &font);
        }
        #[cfg(debug_assertions)]
        {
            debug_ui.pick(map_click);
            let run = debug_ui.pathfind.run.as_ref();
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
            hover_card.is_some() || debug_ui.pathfind.picking.is_some(),
            debug_ui.rect,
        );
        #[cfg(not(debug_assertions))]
        let (busy, avoid) = (false, Rect::default());
        if let Some(area) = hovered.filter(|_| show_areas && !busy && press_at.is_none()) {
            areas::draw_card(area, &editor.conditions, mouse, map, avoid, &font);
        }

        ui::draw_attribution(&font, corners.attribution, Some(&fps_text));
        #[cfg(debug_assertions)]
        {
            debug_ui.closed_areas = areas::closed_count(&editor.conditions);
            let counts = if debug_ui.wants_tile_counts() {
                tile_overlay::counts(&tiles, &graph, &drawn, screen)
            } else {
                tile_overlay::TileCounts::default()
            };
            let chrome = debug_ui::Chrome {
                pill: corners.debug,
                bar: Rect::default(),
                attribution: corners.attribution,
            };
            let input = ui::Input {
                mouse: if editor.dropdown { OFF_WINDOW } else { mouse },
                pressed,
            };
            let wheel = wheel as f32;
            debug_ui.draw(
                &graph, drawn.zoom, &counts, &font, chrome, map, input, wheel,
            );
        }
        let panel = Rect::new(map.x, 0.0, panel_w, map.y);
        let tip = editor.panel(panel, &font, mouse, pressed, wheel as f32);
        #[cfg(debug_assertions)]
        let tip = tip.or_else(|| debug_ui.tip.clone());
        #[cfg(debug_assertions)]
        match editor.picked.take() {
            Some(Mode::None) => debug_ui.hide_all(),
            Some(Mode::Neighbourhoods) => debug_ui.settings.show_areas = true,
            None => {}
        }
        splitter.draw(map.x);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_goes_in_at_the_cursor() {
        let mut typing = Typing {
            index: 0,
            text: "0".into(),
            caret: 0,
            moved: 0.0,
        };
        let mut step = |keys: &[KeyCode], digits: &str| {
            keys.iter().for_each(|&key| typing.key(key));
            digits.chars().for_each(|digit| typing.insert(digit));
            (typing.text.clone(), typing.caret)
        };
        assert_eq!(step(&[], "1"), ("10".into(), 1));
        assert_eq!(step(&[KeyCode::Right], "25"), ("1025".into(), 4));
        assert_eq!(step(&[], "9"), ("1025".into(), 4));
        assert_eq!(step(&[KeyCode::Right, KeyCode::Delete], "").1, 4);
        assert_eq!(
            step(&[KeyCode::Left, KeyCode::Backspace], ""),
            ("105".into(), 2)
        );
        assert_eq!(step(&[KeyCode::Home, KeyCode::Backspace], "").1, 0);
        assert_eq!(step(&[KeyCode::Delete, KeyCode::End], ""), ("05".into(), 2));

        // Digits 7 wide, right edge at 100.
        let at = |x| caret_at("10", 100.0, x, &|s| s.len() as f32 * 7.0);
        assert_eq!([at(50.0), at(92.0), at(99.0)], [0, 1, 2]);
    }
}
