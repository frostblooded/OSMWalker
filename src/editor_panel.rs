//! The editor's property panel: the Mode, and the name, conditions and merges of the selected
//! areas. What a press or a key does is tested without a window; `area_edits` has the edits
//! themselves. Every edit is saved at once.

use std::path::PathBuf;

use macroquad::prelude::*;
use osm_walker::areas::AREAS;
use osm_walker::conditions::{self, AreaProperties};
use osm_walker::style::{self, hex};

use crate::OFF_WINDOW;
use crate::area_edits::{AreaEdits, Kind, Line, objects};
use crate::label_draw::{self, LabelFont, Weight};
use crate::text_field::{TextField, caret_at};
use crate::ui::{self, ButtonKind, Caret, Column, Control, Icon, Input, Look, Measure, Tip};

const MAX_NAME: usize = 40;
const MAX_DIGITS: usize = 4;
/// An open list shows at most this many rows and scrolls the rest.
const MAX_ROWS: usize = 8;
/// Where the properties begin; they scroll from there to `SCROLL_END` above the window's bottom.
const SCROLL_TOP: f32 = 100.0;
const SCROLL_END: f32 = 36.0;
const SCROLL_STEP: f32 = 32.0;
/// Between the border of an array and what is in it.
const PAD: f32 = 8.0;
const LINE_H: f32 = 20.0;
/// From the left of an array to the names, after the index.
const INDENT: f32 = 24.0;

const NO_INPUT: Input = Input {
    mouse: OFF_WINDOW,
    pressed: false,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    None,
    Areas,
}

impl Mode {
    const ALL: [Mode; 2] = [Mode::None, Mode::Areas];

    fn name(self) -> &'static str {
        match self {
            Mode::None => "None",
            Mode::Areas => "Areas",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Name,
    /// The value of this row of the conditions.
    Row(usize),
}

/// The open list, over everything else.
enum List {
    Mode,
    Into {
        /// Sorted by name.
        areas: Vec<usize>,
        /// The first row that shows; None until it is drawn, which brings the chosen one in view.
        first: Option<usize>,
    },
}

/// What a press on the panel does.
#[derive(Debug, PartialEq)]
enum Action {
    FoldConditions,
    FoldChildren,
    ListModes,
    ListInto,
    /// With the place of the caret.
    Focus(Field, usize),
    Reset,
    Deselect,
    Add,
    Remove(usize),
    /// Shows all values of a row.
    Unfold(Kind),
    Narrow(Vec<usize>),
    Merge,
    SplitAll,
    SplitOff(usize),
    Retry,
}

/// What laying out the panel came to.
#[derive(Default)]
struct Shown {
    action: Option<Action>,
    /// The areas that what is under the mouse stands for.
    hovered: Vec<usize>,
    /// The row being typed in.
    typed_row: Option<Rect>,
    /// The value of "Merge into".
    into: Option<Rect>,
}

/// A frame's keyboard input.
#[derive(Default)]
pub struct Keys {
    pub typed: Vec<char>,
    pub pressed: Vec<KeyCode>,
    /// Backspace or Delete while it is held.
    pub erasing: Option<KeyCode>,
    pub ctrl: bool,
}

/// What takes a key: the first of these that is there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Owner {
    /// A field or a pick of the debug window.
    Debug,
    List,
    Field,
    /// The selection box being dragged.
    Box,
    Map,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Esc,
    CtrlA,
    CtrlZ,
    Enter,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum KeyAction {
    Nothing,
    CloseList,
    /// Brings the old value of the field back.
    Restore,
    SelectText,
    Commit,
    DropBox,
    Deselect,
    SelectAll,
    Undo,
}

fn key_action(key: Key, owner: Owner) -> KeyAction {
    match (owner, key) {
        (Owner::List, Key::Esc | Key::CtrlZ) => KeyAction::CloseList,
        (Owner::Field, Key::Esc | Key::CtrlZ) => KeyAction::Restore,
        (Owner::Field, Key::CtrlA) => KeyAction::SelectText,
        (Owner::Field, Key::Enter) => KeyAction::Commit,
        (Owner::Box, Key::Esc) => KeyAction::DropBox,
        (Owner::Map, Key::Esc) => KeyAction::Deselect,
        (Owner::Map, Key::CtrlA) => KeyAction::SelectAll,
        (Owner::Map, Key::CtrlZ) => KeyAction::Undo,
        _ => KeyAction::Nothing,
    }
}

pub struct Panel {
    pub edits: AreaEdits,
    pub mode: Mode,
    /// The mode picked in this frame.
    pub picked: Option<Mode>,
    /// The areas that what is under the mouse stands for, to outline on the map.
    pub hovered: Vec<usize>,
    pub conditions_folded: bool,
    pub scroll: f32,
    children_folded: bool,
    list: Option<List>,
    typing: Option<(Field, TextField)>,
    /// The rows that show all their values.
    unfolded: Vec<Kind>,
    /// Scrolls to the row being typed in.
    reveal: bool,
    /// The selection that `scroll` and `unfolded` are for.
    shown: Vec<usize>,
    path: PathBuf,
    /// Whether the last save worked; None before the first edit.
    saved: Option<bool>,
}

impl Panel {
    /// Edits are saved to `path`.
    pub fn new(properties: AreaProperties, path: PathBuf) -> Self {
        Panel {
            edits: AreaEdits::new(properties),
            mode: Mode::None,
            picked: None,
            hovered: Vec::new(),
            conditions_folded: false,
            scroll: 0.0,
            children_folded: false,
            list: None,
            typing: None,
            unfolded: Vec::new(),
            reveal: false,
            shown: Vec::new(),
            path,
            saved: None,
        }
    }

    /// Whether an open list keeps the mouse from everything else.
    pub fn covers(&self) -> bool {
        self.list.is_some()
    }

    fn save(&mut self) {
        let result = conditions::save(&self.path, self.edits.properties());
        if let Err(error) = &result {
            eprintln!("could not save the areas: {error}");
        }
        self.saved = Some(result.is_ok());
    }

    /// Follows an edit: saves when it `changed` something.
    fn edited(&mut self, changed: bool) {
        if changed {
            self.save();
        }
    }

    /// Changes the selection, which ends typing first.
    pub fn select(&mut self, change: impl FnOnce(&mut AreaEdits)) {
        self.commit();
        change(&mut self.edits);
        self.selection_changed();
    }

    fn selection_changed(&mut self) {
        if self.shown != self.edits.selected() {
            self.shown = self.edits.selected().to_vec();
            self.scroll = 0.0;
            self.unfolded.clear();
        }
    }

    pub fn list_modes(&mut self) {
        self.list = Some(List::Mode);
    }

    pub fn list_into(&mut self) {
        let mut areas = self.edits.selected().to_vec();
        let name = |&area: &usize| self.edits.properties().name(area).to_string();
        areas.sort_by_cached_key(name);
        self.list = Some(List::Into { areas, first: None });
    }

    pub fn unfold_all(&mut self) {
        self.unfolded = self.edits.rows().iter().map(|row| row.kind).collect();
    }

    /// Starts typing in `field`, with the caret at the end.
    pub fn focus(&mut self, field: Field, now: f64) -> &mut TextField {
        let text = match field {
            Field::Name => {
                let area = self.edits.one().expect("one area has a name");
                let name = self.edits.properties().name(area);
                TextField::new(name, MAX_NAME, label_draw::is_common, now)
            }
            Field::Row(row) => {
                let value = self.edits.rows()[row].value();
                let value = value.map_or(String::new(), |value| value.value());
                TextField::new(&value, MAX_DIGITS, |c| c.is_ascii_digit(), now)
            }
        };
        &mut self.typing.insert((field, text)).1
    }

    /// Ends typing. An empty value changes nothing; an empty name is the built-in one.
    pub fn commit(&mut self) {
        let Some((field, text)) = self.typing.take() else {
            return;
        };
        let text = text.text();
        let changed = match field {
            Field::Name => {
                let area = self.edits.one();
                area.is_some_and(|area| self.edits.rename(area, &text))
            }
            Field::Row(row) => {
                let value = self.edits.rows()[row].values[0].0.with_value(&text);
                value.is_some_and(|value| self.edits.set_value(row, value))
            }
        };
        self.edited(changed);
    }

    /// Takes the keys; `debug` says that the debug window wants them and `boxing` that the
    /// selection box is dragged. Returns true when that box must go.
    pub fn keys(&mut self, keys: &Keys, debug: bool, boxing: bool, now: f64) -> bool {
        if let Some((_, text)) = self.typing.as_mut().filter(|_| !debug) {
            text.step(&keys.typed, &keys.pressed, keys.erasing, now);
        }
        let mut dropped = false;
        for &key in &keys.pressed {
            let key = match key {
                KeyCode::Escape => Key::Esc,
                KeyCode::Enter | KeyCode::KpEnter => Key::Enter,
                KeyCode::A if keys.ctrl => Key::CtrlA,
                KeyCode::Z if keys.ctrl => Key::CtrlZ,
                _ => continue,
            };
            let owner = if debug {
                Owner::Debug
            } else if self.list.is_some() {
                Owner::List
            } else if self.typing.is_some() {
                Owner::Field
            } else if self.mode == Mode::None {
                continue;
            } else if boxing {
                Owner::Box
            } else {
                Owner::Map
            };
            match key_action(key, owner) {
                KeyAction::Nothing => {}
                KeyAction::CloseList => self.list = None,
                KeyAction::Restore => self.typing = None,
                KeyAction::SelectText => {
                    if let Some((_, text)) = &mut self.typing {
                        text.select_all();
                    }
                }
                KeyAction::Commit => self.commit(),
                KeyAction::DropBox => dropped = true,
                KeyAction::Deselect => self.select(|edits| edits.select(None)),
                KeyAction::SelectAll => self.select(AreaEdits::select_all),
                KeyAction::Undo => {
                    let undone = self.edits.undo();
                    self.edited(undone);
                    self.selection_changed();
                }
            }
        }
        dropped
    }

    fn act(&mut self, action: Action, now: f64) {
        match action {
            Action::FoldConditions => self.conditions_folded = !self.conditions_folded,
            Action::FoldChildren => self.children_folded = !self.children_folded,
            Action::ListModes => self.list_modes(),
            Action::ListInto => self.list_into(),
            Action::Focus(field, caret) => {
                let focused = self.typing.as_ref().is_some_and(|(f, _)| *f == field);
                if !focused {
                    self.focus(field, now);
                }
                if let Some((_, text)) = &mut self.typing {
                    text.place(caret, now);
                }
            }
            Action::Reset => {
                let area = self.edits.one();
                let changed = area.is_some_and(|area| self.edits.rename(area, ""));
                self.edited(changed);
            }
            Action::Deselect => self.edits.select(None),
            Action::Add => {
                let row = self.edits.add_element();
                self.save();
                self.focus(Field::Row(row), now).select_all();
                self.reveal = true;
            }
            Action::Remove(row) => {
                let changed = self.edits.remove(row);
                self.edited(changed);
            }
            Action::Unfold(row) => self.unfolded.push(row),
            Action::Narrow(areas) => self.edits.narrow(&areas),
            Action::Merge => {
                let changed = self.edits.merge();
                self.edited(changed);
            }
            Action::SplitAll => {
                let changed = self.edits.split_all();
                self.edited(changed);
            }
            Action::SplitOff(child) => {
                let changed = self.edits.split_off(child);
                self.edited(changed);
            }
            Action::Retry => self.save(),
        }
        self.selection_changed();
    }

    /// Draws the panel at `r`, as high as the window, and takes its input; a press anywhere ends
    /// typing. Returns the tooltip it wants. With no `font` it only lays out, for tests.
    pub fn show(
        &mut self,
        r: Rect,
        font: Option<&LabelFont>,
        measure: Measure,
        input: Input,
        wheel: f32,
        now: f64,
    ) -> Option<Tip> {
        if font.is_some() {
            draw_rectangle(r.x, r.y, r.w, r.h, hex(style::SURFACE));
        }
        let covered = self.covers();
        let under = if covered { NO_INPUT } else { input };
        let content = Rect::new(r.x + 12.0, 12.0, r.w - 24.0, r.h - 24.0);
        let mut column = Column::new(content, r, under, font, measure);
        let modes = property_row(&mut column, "Mode");
        let open = matches!(self.list, Some(List::Mode));
        let mut shown = Shown::default();
        let name = self.mode.name();
        if value_button(&mut column, modes, name, Icon::ChevronDown, open) {
            shown.action = Some(Action::ListModes);
        }
        if self.mode == Mode::Areas {
            if font.is_some() {
                ui::divider(content.x, 52.0, content.w);
            }
            column.y = 64.0;
            self.header(&mut column, &mut shown, now);
            if !self.edits.selected().is_empty() {
                let wheel = if r.contains(under.mouse) { wheel } else { 0.0 };
                self.scrolled(&mut column, &mut shown, r, wheel, now);
            }
            self.save_line(&mut column, &mut shown, r.h - 40.0);
        }
        let mut tip = column.tooltip;

        self.hovered = std::mem::take(&mut shown.hovered);
        if under.pressed {
            // What was pressed is known by now, so the commit can't move it.
            let typed = self.typing.as_ref().map(|(field, _)| *field);
            let keeps = match shown.action {
                Some(Action::Focus(field, _)) => typed == Some(field),
                Some(Action::Reset) => {
                    self.typing = None;
                    true
                }
                _ => false,
            };
            if !keeps {
                self.commit();
            }
        }
        if let Some(action) = shown.action {
            self.act(action, now);
        }
        if covered {
            let anchor = if open { Some(modes) } else { shown.into };
            let anchor = anchor.unwrap_or_default();
            tip = self.show_list(anchor, r.h, font, measure, input, wheel);
        }
        tip
    }

    /// The Name row of one area, or the title of several.
    fn header(&self, column: &mut Column, shown: &mut Shown, now: f64) {
        let selected = self.edits.selected().len();
        if selected == 0 {
            let look = ui::body(style::TEXT_SUBTLE);
            return column.text("Click an area", column.x, column.y + 10.0, look);
        }
        let Some(area) = self.edits.one() else {
            let title = if self.edits.is_all() {
                format!("All {selected} areas")
            } else {
                format!("{selected} areas")
            };
            let look = Look(ui::TITLE, Weight::SemiBold, hex(style::TEXT));
            column.text(&title, column.x, column.y + 12.0, look);
            let clear = Rect::new(column.x + column.w - 36.0, column.y - 2.0, 28.0, 28.0);
            if column.icon_button(clear, Icon::Close, "Clear selection") {
                shown.action = Some(Action::Deselect);
            }
            return;
        };

        let mut field = property_row(column, "Name");
        let properties = self.edits.properties();
        if properties.get(area).name.is_some() {
            field.w -= 32.0;
            let reset = Rect::new(field.right() + 4.0, field.y, 28.0, 28.0);
            let tip = format!("Reset to {}", AREAS[area].name);
            if column.icon_button(reset, Icon::Reset, &tip) {
                shown.action = Some(Action::Reset);
            }
        }
        let name = properties.name(area);
        let typed = self.typed(Field::Name);
        let text = typed.map_or(name.to_string(), TextField::text);
        let caret = typed.map(|typed| caret(typed, now));
        if column.text_field(field, &text, caret) {
            let before: String = text.chars().take(caret.map_or(0, |c| c.at)).collect();
            let start = ui::text_start(field, column.width(&before));
            let place = |bytes: usize| start + column.width(&text[..bytes]);
            let at = caret_at(&text, column.input.mouse.x, &place);
            shown.action = Some(Action::Focus(Field::Name, at));
        }
        if typed.is_none() && column.hovered(field) && column.width(name) > field.w - 20.0 {
            column.tooltip = Some(tip_at(field, name));
        }
    }

    fn typed(&self, field: Field) -> Option<&TextField> {
        let typing = self.typing.as_ref().filter(|(f, _)| *f == field);
        typing.map(|(_, text)| text)
    }

    /// The properties, which scroll as one between the header and the save line.
    fn scrolled(&mut self, column: &mut Column, shown: &mut Shown, r: Rect, wheel: f32, now: f64) {
        let room = (r.h - SCROLL_END - SCROLL_TOP).max(0.0);
        let at = |y| Rect::new(column.x, y, column.w, 0.0);
        // Laid out once out of sight, for its height.
        let mut unseen = Column::new(at(0.0), Rect::default(), NO_INPUT, None, column.measure);
        let laid = self.properties(&mut unseen, now);
        let full = unseen.y;
        self.scroll -= wheel.clamp(-1.0, 1.0) * SCROLL_STEP;
        if std::mem::take(&mut self.reveal)
            && let Some(row) = laid.typed_row
        {
            self.scroll = self.scroll.max(row.bottom() - room).min(row.y);
        }
        self.scroll = self.scroll.clamp(0.0, (full - room).max(0.0));

        let clip = Rect::new(r.x + 8.0, SCROLL_TOP - 4.0, r.w - 8.0, room + 4.0);
        column.y = SCROLL_TOP - self.scroll;
        let whole = std::mem::replace(&mut column.clip, clip);
        if column.font.is_some() {
            ui::scissor(Some(clip));
        }
        let properties = self.properties(column, now);
        if column.font.is_some() {
            ui::scissor(None);
            if full > room {
                let y = SCROLL_TOP + room * self.scroll / full;
                let thumb = Rect::new(r.right() - 8.0, y, 4.0, room * room / full);
                ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
            }
        }
        column.clip = whole;
        let action = shown.action.take();
        *shown = properties;
        shown.action = shown.action.take().or(action);
    }

    /// Everything that scrolls: Conditions and what is under them.
    fn properties(&self, column: &mut Column, now: f64) -> Shown {
        let mut shown = Shown::default();
        let edits = &self.edits;
        let size = match edits.sizes() {
            (min, max) if min == max => format!("Size {max}"),
            (min, max) => format!("Size {min} to {max}"),
        };
        let value = property_row(column, "Conditions");
        if folding_button(column, value, &size, self.conditions_folded) {
            shown.action = Some(Action::FoldConditions);
        }
        if !self.conditions_folded {
            self.conditions(column, &mut shown, now);
        }
        column.gap(12.0);

        match edits.one() {
            None => self.merging(column, &mut shown),
            Some(area) => {
                let children = &edits.properties().get(area).children;
                if children.is_empty() {
                    column.line("Ctrl+click or Shift+drag", style::TEXT_SUBTLE, None);
                    let line = "selects more areas to edit or merge";
                    column.line(line, style::TEXT_SUBTLE, None);
                } else {
                    let size = format!("Size {}", children.len());
                    let mut value = property_row(column, "Children");
                    value.w -= 32.0;
                    if folding_button(column, value, &size, self.children_folded) {
                        shown.action = Some(Action::FoldChildren);
                    }
                    let split = Rect::new(value.right() + 4.0, value.y, 28.0, 28.0);
                    let tip = format!("Split into {} areas", children.len() + 1);
                    if column.icon_button(split, Icon::Split, &tip) {
                        shown.action = Some(Action::SplitAll);
                    }
                    if !self.children_folded {
                        self.children(column, &mut shown, children);
                    }
                }
            }
        }
        shown
    }

    fn conditions(&self, column: &mut Column, shown: &mut Shown, now: f64) {
        let rows = self.edits.rows().iter();
        let rows: Vec<_> = rows
            .map(|row| (row, row.lines(self.unfolded.contains(&row.kind))))
            .collect();
        let height = |lines: &Vec<Line>| 32.0 + lines.len() as f32 * (LINE_H + 4.0);
        let mut h: f32 = rows.iter().map(|(_, lines)| height(lines)).sum();
        if !rows.is_empty() {
            // The button is 8 under the rows, not 4.
            h += 4.0;
        }
        let r = frame(column, h + ui::CONTROL_H);
        let names = r.x + INDENT;
        let mut y = r.y;
        for (i, (row, lines)) in rows.iter().enumerate() {
            let line = Rect::new(r.x, y, r.w, ui::CONTROL_H);
            y += 32.0;
            let typed = self.typed(Field::Row(i));
            if typed.is_some() {
                shown.typed_row = Some(line);
            }
            if sees(column, line) {
                self.condition(column, shown, line, i, now);
            }
            for text in lines {
                let line = Rect::new(r.x, y, r.w, LINE_H);
                y += LINE_H + 4.0;
                if !sees(column, line) {
                    continue;
                }
                let hit = Rect::new(line.x + 20.0, line.y - 1.0, line.w - 48.0, 22.0);
                column.controls.push((hit, Control::Row));
                let look = ui::body(style::TEXT_SUBTLE);
                let cy = line.center().y;
                match text {
                    Line::Areas(text, areas) => {
                        if column.hovered(hit) {
                            if column.font.is_some() {
                                ui::rounded_rect(hit, 6.0, hex(style::TRACK));
                            }
                            shown.hovered = areas.to_vec();
                        }
                        cut_text(column, text, names, line, r.w - INDENT, look);
                        if column.pressed(hit) {
                            shown.action = Some(Action::Narrow(areas.to_vec()));
                        }
                    }
                    Line::More(more) => {
                        let text = format!("{more} more values");
                        column.text(&text, names, cy, look);
                        if column.font.is_some() {
                            let at = vec2(names + column.width(&text) + 12.0, cy);
                            ui::icon(Icon::ChevronDown, at, hex(style::TEXT_SUBTLE));
                        }
                        if column.pressed(hit) {
                            shown.action = Some(Action::Unfold(row.kind));
                        }
                    }
                }
            }
        }
        let add = Rect::new(r.x, r.bottom() - ui::CONTROL_H, r.w, ui::CONTROL_H);
        if column.button(add, "Add element", ButtonKind::Secondary) {
            shown.action = Some(Action::Add);
        }
    }

    /// Row `i` of the conditions: its index, type and value, and the button that removes it.
    fn condition(&self, column: &mut Column, shown: &mut Shown, r: Rect, i: usize, now: f64) {
        let row = &self.edits.rows()[i];
        let remove = Rect::new(r.right() - 28.0, r.y, 28.0, r.h);
        let field = Rect::new(remove.x - 56.0, r.y, 52.0, r.h);
        let cy = r.center().y;
        index(column, r, i);
        let name = row.values[0].0.name();
        let x = r.x + INDENT;
        cut_text(column, name, x, r, field.x - x - 6.0, ui::body(style::TEXT));

        let typed = self.typed(Field::Row(i));
        let value = match typed {
            Some(typed) => typed.text(),
            None => row.value().map_or(String::new(), |value| value.value()),
        };
        let caret = typed.map(|typed| caret(typed, now));
        let right = field.right() - 8.0;
        if column.field(field, &value, caret) {
            let place = |bytes: usize| right - column.width(&value[bytes..]);
            let at = caret_at(&value, column.input.mouse.x, &place);
            shown.action = Some(Action::Focus(Field::Row(i), at));
        }
        if typed.is_none() && row.value().is_none() {
            column.text_right("Mixed", right, cy, ui::body(style::TEXT_SUBTLE));
        }
        let tip = match (self.edits.selected().len(), row.count()) {
            (1, _) => "Remove element".to_string(),
            (all, count) if count == all => format!("Remove from all {all}"),
            (_, count) => format!("Remove from {}", objects(count)),
        };
        if column.icon_button(remove, Icon::Close, &tip) {
            shown.action = Some(Action::Remove(i));
        }
    }

    fn children(&self, column: &mut Column, shown: &mut Shown, children: &[usize]) {
        let r = frame(column, children.len() as f32 * 32.0 - 4.0);
        for (i, &child) in children.iter().enumerate() {
            let line = Rect::new(r.x, r.y + i as f32 * 32.0, r.w, ui::CONTROL_H);
            if !sees(column, line) {
                continue;
            }
            index(column, line, i);
            if column.hovered(line) {
                shown.hovered = vec![child];
            }
            let split = Rect::new(line.right() - 28.0, line.y, 28.0, line.h);
            let name = self.edits.properties().name(child);
            let x = line.x + INDENT;
            cut_text(
                column,
                name,
                x,
                line,
                split.x - 8.0 - x,
                ui::body(style::TEXT),
            );
            if column.icon_button(split, Icon::Split, "Split off") {
                shown.action = Some(Action::SplitOff(child));
            }
        }
    }

    /// Under the conditions of several areas.
    fn merging(&self, column: &mut Column, shown: &mut Shown) {
        let into = property_row(column, "Merge into");
        shown.into = Some(into);
        let name = self.edits.target().map(|a| self.edits.properties().name(a));
        let open = matches!(self.list, Some(List::Into { .. }));
        let name = name.unwrap_or_default();
        if value_button(column, into, name, Icon::ChevronDown, open) {
            shown.action = Some(Action::ListInto);
        }
        column.gap(4.0);
        column.line("Its name and conditions stay", style::TEXT_SUBTLE, None);
        if self.edits.differ() {
            let line = "Children get theirs back on a split";
            column.line(line, style::TEXT_SUBTLE, None);
        }
        column.gap(8.0);

        let row = column.take(ui::CONTROL_H);
        let merged = self.edits.merged();
        let w = if merged > 0 {
            (row.w - 8.0) / 2.0
        } else {
            row.w
        };
        let merge = format!("Merge {} areas", self.edits.selected().len());
        let left = Rect::new(row.x, row.y, w, row.h);
        if column.button(left, &merge, ButtonKind::Secondary) {
            shown.action = Some(Action::Merge);
        }
        let split = format!("Split {merged} merged");
        let right = Rect::new(left.right() + 8.0, row.y, w, row.h);
        if merged > 0 && column.button(right, &split, ButtonKind::Secondary) {
            shown.action = Some(Action::SplitAll);
        }
    }

    /// Whether the last edit is saved, with Retry when it is not.
    fn save_line(&self, column: &mut Column, shown: &mut Shown, y: f32) {
        let Some(saved) = self.saved else { return };
        let row = Rect::new(column.x, y, column.w, ui::CONTROL_H);
        let cy = row.center().y;
        if saved {
            return column.text("Saved", row.x, cy, ui::caption(style::TEXT_SUBTLE));
        }
        column.text("Could not save", row.x, cy, ui::strong(style::TEXT));
        let w = ui::button_width("Retry", ButtonKind::Secondary, column.measure);
        let retry = Rect::new(row.right() - w, row.y, w, row.h);
        if column.button(retry, "Retry", ButtonKind::Secondary) {
            shown.action = Some(Action::Retry);
        }
    }

    /// The open list of the value at `anchor`. A press on a row picks it; any press closes it.
    /// Returns the tooltip of a cut name under the mouse.
    fn show_list(
        &mut self,
        anchor: Rect,
        window_h: f32,
        font: Option<&LabelFont>,
        measure: Measure,
        input: Input,
        wheel: f32,
    ) -> Option<Tip> {
        let (names, chosen): (Vec<&str>, usize) = match &self.list {
            None => return None,
            Some(List::Mode) => {
                let chosen = Mode::ALL.iter().position(|mode| *mode == self.mode);
                (Mode::ALL.map(Mode::name).into(), chosen.unwrap_or(0))
            }
            Some(List::Into { areas, .. }) => {
                let chosen = areas.iter().position(|a| Some(*a) == self.edits.target());
                let names = areas.iter().map(|&a| self.edits.properties().name(a));
                (names.collect(), chosen.unwrap_or(0))
            }
        };
        let (r, rows) = list_rect(anchor, names.len(), window_h);
        let last = names.len() - rows;
        let mut first = match self.list {
            Some(List::Into {
                first: Some(at), ..
            }) => at,
            _ => chosen.saturating_sub(rows / 2),
        };
        if wheel < 0.0 {
            first += 1;
        } else if wheel > 0.0 {
            first = first.saturating_sub(1);
        }
        let first = first.min(last);

        if font.is_some() {
            ui::shadow(r, 8.0, 2, 0.06);
            ui::rounded_rect(r, 8.0, hex(style::SURFACE));
        }
        let (mut hit, mut tip) = (None, None);
        for (i, name) in names.iter().enumerate().skip(first).take(rows) {
            let y = r.y + 4.0 + (i - first) as f32 * ui::CONTROL_H;
            let row = Rect::new(r.x + 4.0, y, r.w - 8.0, ui::CONTROL_H);
            let weight = if i == chosen {
                Weight::SemiBold
            } else {
                Weight::Regular
            };
            let cut = ui::ellipsize(name, r.w - 46.0, &|s| measure(s, ui::BODY, weight));
            if row.contains(input.mouse) {
                hit = Some(i);
                tip = (cut != *name).then(|| tip_at(row, name));
            }
            let Some(font) = font else { continue };
            if hit == Some(i) {
                ui::rounded_rect(row, 6.0, hex(style::TRACK));
            }
            if i == chosen {
                let at = vec2(r.right() - 20.0, row.center().y);
                ui::icon(Icon::Check, at, hex(style::ACCENT));
            }
            let look = Look(ui::BODY, weight, hex(style::TEXT));
            ui::text(font, &cut, r.x + 14.0, row.center().y, look);
        }
        if font.is_some() && last > 0 {
            let track = r.h - 12.0;
            let h = (track * rows as f32 / names.len() as f32).max(16.0);
            let y = r.y + 6.0 + (track - h) * first as f32 / last as f32;
            let thumb = Rect::new(r.right() - 7.0, y, 4.0, h);
            ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
        }

        match &mut self.list {
            Some(List::Into { areas, first: at }) => {
                *at = Some(first);
                if let Some(i) = hit {
                    self.hovered = vec![areas[i]];
                    if input.pressed {
                        self.edits.merge_into(areas[i]);
                    }
                }
            }
            _ => {
                if let Some(i) = hit.filter(|_| input.pressed) {
                    self.mode = Mode::ALL[i];
                    self.picked = Some(self.mode);
                    if self.mode == Mode::None {
                        self.select(|edits| edits.select(None));
                    }
                }
            }
        }
        if input.pressed {
            self.list = None;
        }
        tip
    }
}

/// Where a list of `rows` rows opens for the value at `anchor`, and how many of them show: under
/// it, over it when there is no room, or with fewer rows on the side that has more.
fn list_rect(anchor: Rect, rows: usize, window_h: f32) -> (Rect, usize) {
    let height = |rows: usize| rows as f32 * ui::CONTROL_H + 8.0;
    // 4 from the value and 8 from the window's edge.
    let under = window_h - anchor.bottom() - 12.0;
    let over = anchor.y - 12.0;
    let mut rows = rows.min(MAX_ROWS);
    if height(rows) > under.max(over) {
        rows = (((under.max(over) - 8.0) / ui::CONTROL_H) as usize).max(1);
    }
    let h = height(rows);
    let y = if h <= under || under >= over {
        anchor.bottom() + 4.0
    } else {
        anchor.y - 4.0 - h
    };
    (Rect::new(anchor.x, y, anchor.w, h), rows)
}

/// Whether any of `r` shows, which saves drawing hundreds of rows that don't.
fn sees(column: &Column, r: Rect) -> bool {
    column.clip.overlaps(&r)
}

fn caret(typed: &TextField, now: f64) -> Caret {
    Caret {
        at: typed.caret,
        shown: typed.shows_caret(now),
        all: typed.all,
    }
}

/// A property's name; returns the place of its value.
fn property_row(column: &mut Column, name: &str) -> Rect {
    let row = column.take(ui::CONTROL_H);
    column.text(name, row.x, row.center().y, ui::body(style::TEXT_MUTED));
    let label_w = (row.w * 0.3).max(84.0);
    Rect::new(row.x + label_w, row.y, row.w - label_w, row.h)
}

/// The value of a property that is a list: its size, which folds it. True when pressed.
fn folding_button(column: &mut Column, r: Rect, size: &str, folded: bool) -> bool {
    let icon = if folded {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    value_button(column, r, size, icon, false)
}

/// A property's value as a button that opens something; true when pressed. Hovering a cut value
/// shows all of it.
fn value_button(column: &mut Column, r: Rect, label: &str, icon: Icon, open: bool) -> bool {
    column.controls.push((r, Control::Button));
    let cut = ui::ellipsize(label, r.w - 40.0, &|s| column.width(s));
    if let Some(font) = column.font {
        let (fill, border) = match (open, column.hovered(r)) {
            (true, _) => (style::SURFACE, style::ACCENT),
            (_, true) => (style::TRACK, style::CONTROL_BORDER),
            _ => (style::SURFACE, style::CONTROL_BORDER),
        };
        ui::bordered(r, ui::CONTROL_RADIUS, hex(fill), border);
        let cy = r.center().y;
        ui::text(font, &cut, r.x + 10.0, cy, ui::body(style::TEXT));
        ui::icon(icon, vec2(r.right() - 14.0, cy), hex(style::TEXT_MUTED));
    }
    if cut != label && column.hovered(r) {
        column.tooltip = Some(tip_at(r, label));
    }
    column.pressed(r)
}

/// The box around the elements of a list, 4 under its row; returns the room of `h` in it.
fn frame(column: &mut Column, h: f32) -> Rect {
    column.gap(4.0);
    let r = column.take(h + 2.0 * PAD);
    if column.font.is_some() {
        ui::bordered(r, 8.0, hex(style::SURFACE), style::HAIRLINE);
    }
    ui::inset(r, PAD)
}

/// The number of an element, before its name.
fn index(column: &Column, r: Rect, i: usize) {
    let look = ui::caption(style::TEXT_SUBTLE);
    column.text(&i.to_string(), r.x, r.center().y, look);
}

/// Text in the middle of `line`, cut to `w`; then hovering the line shows all of it.
fn cut_text(column: &mut Column, s: &str, x: f32, line: Rect, w: f32, look: Look) {
    let cut = ui::ellipsize(s, w, &|s| column.width(s));
    column.text(&cut, x, line.center().y, look);
    let place = Rect::new(x, line.y, w, line.h);
    if cut != s && column.hovered(place) {
        column.tooltip = Some(tip_at(place, s));
    }
}

fn tip_at(r: Rect, label: &str) -> Tip {
    Tip {
        at: vec2(r.center().x, r.bottom() - 16.0),
        label: label.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area_edits::tests::selected;
    use crate::ui::tests::noto_measure;

    const WINDOW: Vec2 = vec2(1280.0, 720.0);

    /// A panel that saves to a file of its own.
    struct Test {
        panel: Panel,
        r: Rect,
        controls: Option<Tip>,
    }

    impl Test {
        /// Areas 0.. with these goals, all selected.
        fn new(name: &str, goals: &[&[u64]]) -> Self {
            Test::sized(name, goals, WINDOW, 300.0)
        }

        fn sized(name: &str, goals: &[&[u64]], window: Vec2, w: f32) -> Self {
            let dir = std::env::temp_dir().join(format!("osm-panel-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut panel = Panel::new(AreaProperties::default(), dir.join("properties.json"));
            panel.mode = Mode::Areas;
            panel.edits = selected(goals);
            panel.selection_changed();
            Test {
                panel,
                r: Rect::new(window.x - w, 0.0, w, window.y),
                controls: None,
            }
        }

        fn show(&mut self, mouse: Vec2, pressed: bool, wheel: f32) {
            let input = Input { mouse, pressed };
            let panel = &mut self.panel;
            self.controls = panel.show(self.r, None, &noto_measure, input, wheel, 0.0);
        }

        /// Presses `x` from the panel's left, at `y`.
        fn press(&mut self, x: f32, y: f32) {
            self.show(vec2(self.r.x + x, y), true, 0.0);
        }

        /// The tooltip there.
        fn tip(&mut self, x: f32, y: f32) -> String {
            self.show(vec2(self.r.x + x, y), false, 0.0);
            self.controls.take().map_or(String::new(), |tip| tip.label)
        }

        fn key(&mut self, key: KeyCode, ctrl: bool) {
            let keys = Keys {
                pressed: vec![key],
                ctrl,
                ..Keys::default()
            };
            self.panel.keys(&keys, false, false, 0.0);
        }

        fn type_in(&mut self, text: &str) {
            let keys = Keys {
                typed: text.chars().collect(),
                ..Keys::default()
            };
            self.panel.keys(&keys, false, false, 0.0);
        }

        fn typed(&self) -> Option<String> {
            self.panel.typing.as_ref().map(|(_, text)| text.text())
        }

        fn goals(&self, area: usize) -> Vec<String> {
            let conditions = &self.panel.edits.properties().get(area).conditions;
            conditions.iter().map(|c| c.value()).collect()
        }

        /// What the last save wrote.
        fn saved(&self) -> AreaProperties {
            conditions::load(&self.panel.path).unwrap()
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.panel.path.parent().unwrap());
        }
    }

    #[test]
    fn the_first_owner_takes_a_key() {
        use KeyAction::*;
        let table = [
            (Owner::Debug, [Nothing, Nothing, Nothing, Nothing]),
            (Owner::List, [CloseList, Nothing, CloseList, Nothing]),
            (Owner::Field, [Restore, SelectText, Restore, Commit]),
            (Owner::Box, [DropBox, Nothing, Nothing, Nothing]),
            (Owner::Map, [Deselect, SelectAll, Undo, Nothing]),
        ];
        for (owner, actions) in table {
            let keys = [Key::Esc, Key::CtrlA, Key::CtrlZ, Key::Enter];
            assert_eq!(keys.map(|key| key_action(key, owner)), actions, "{owner:?}");
        }

        let mut test = Test::new("owners", &[&[1], &[1]]);
        test.panel.list_into();
        test.panel.focus(Field::Row(0), 0.0);
        let esc = Keys {
            pressed: vec![KeyCode::Escape],
            ..Keys::default()
        };
        assert!(!test.panel.keys(&esc, true, true, 0.0));
        assert!(test.panel.covers() && test.typed().is_some());
        assert!(!test.panel.keys(&esc, false, true, 0.0));
        assert!(!test.panel.covers() && test.typed().is_some());
        assert!(!test.panel.keys(&esc, false, true, 0.0));
        assert!(test.typed().is_none());
        assert!(test.panel.keys(&esc, false, true, 0.0));
        assert_eq!(test.panel.edits.selected().len(), 2);
        assert!(!test.panel.keys(&esc, false, false, 0.0));
        assert!(test.panel.edits.selected().is_empty());
    }

    #[test]
    fn a_value_is_typed_into_all_and_saved_when_pressed_elsewhere() {
        let mut test = Test::new("typing", &[&[10], &[20], &[]]);
        // Row 0's field is empty, for its values differ.
        test.press(300.0 - 12.0 - 8.0 - 40.0, 154.0);
        assert_eq!(test.typed().as_deref(), Some(""));
        test.type_in("7x5");
        test.press(20.0, 600.0);
        assert_eq!(test.typed(), None);
        let goals = [0, 1, 2].map(|area| test.goals(area));
        assert_eq!(goals, [vec!["75"], vec!["75"], vec![]]);
        assert!(test.saved() == *test.panel.edits.properties());

        test.key(KeyCode::Z, true);
        assert_eq!(test.goals(1), ["20"]);
        assert!(test.saved() == *test.panel.edits.properties());
    }

    #[test]
    fn esc_and_an_empty_value_change_nothing() {
        let mut test = Test::new("esc", &[&[10]]);
        test.press(240.0, 154.0);
        test.type_in("5");
        test.key(KeyCode::Escape, false);
        assert_eq!((test.typed(), test.goals(0)), (None, vec!["10".into()]));
        test.press(240.0, 154.0);
        test.key(KeyCode::A, true);
        test.key(KeyCode::Backspace, false);
        test.key(KeyCode::Enter, false);
        assert_eq!((test.typed(), test.goals(0)), (None, vec!["10".into()]));
        assert_eq!(test.panel.saved, None);
        assert_eq!(test.panel.edits.selected().len(), 1);
    }

    #[test]
    fn a_new_element_is_typed_in_at_once() {
        let mut test = Test::new("add", &[&[], &[]]);
        test.press(150.0, 154.0);
        assert_eq!(test.typed().as_deref(), Some("0"));
        test.type_in("12");
        test.key(KeyCode::Enter, false);
        assert_eq!([test.goals(0), test.goals(1)], [["12"], ["12"]]);
        // Adding it and typing are two steps.
        test.key(KeyCode::Z, true);
        assert_eq!(test.goals(0), ["0"]);
        test.key(KeyCode::Z, true);
        assert!(test.goals(0).is_empty());
    }

    #[test]
    fn an_area_is_renamed_and_reset() {
        let mut test = Test::new("name", &[&[]]);
        let built_in = AREAS[0].name.as_str();
        test.press(200.0, 78.0);
        assert_eq!(test.typed().as_deref(), Some(built_in));
        test.key(KeyCode::A, true);
        test.type_in("Нов\u{4e2d} name");
        test.key(KeyCode::Enter, false);
        let name = |test: &Test| test.panel.edits.properties().name(0).to_string();
        assert_eq!(name(&test), "Нов name");
        assert_eq!(test.saved().name(0), "Нов name");
        // The button drops what is being typed.
        test.press(150.0, 78.0);
        test.type_in("abc");
        assert_eq!(test.tip(274.0, 78.0), format!("Reset to {built_in}"));
        test.press(274.0, 78.0);
        assert_eq!((name(&test).as_str(), test.typed()), (built_in, None));
        test.key(KeyCode::Z, true);
        assert_eq!(name(&test), "Нов name");
    }

    #[test]
    fn a_line_shows_and_selects_its_areas() {
        let mut test = Test::new("line", &[&[10], &[20], &[10], &[]]);
        assert_eq!(test.tip(274.0, 154.0), "Remove from 3 objects");
        // The lines are at y 172, 196 and 220.
        test.show(vec2(test.r.x + 100.0, 182.0), false, 0.0);
        assert_eq!(test.panel.hovered, [0, 2]);
        test.show(vec2(test.r.x + 100.0, 230.0), false, 0.0);
        assert_eq!(test.panel.hovered, [3]);
        test.press(100.0, 182.0);
        assert_eq!(test.panel.edits.selected(), [0, 2]);
        assert_eq!(test.tip(274.0, 154.0), "Remove from all 2");
        test.press(100.0, 206.0);
        assert_eq!(test.panel.edits.selected(), [0, 2]);
    }

    #[test]
    fn areas_merge_into_the_picked_one_and_split() {
        let mut test = Test::new("merge", &[&[10], &[10]]);
        // Conditions end at y 220; Merge into is at 232, its line at 264, the button at 292.
        test.press(200.0, 246.0);
        assert!(test.panel.covers());
        let Some(List::Into { areas, .. }) = &test.panel.list else {
            panic!("no list");
        };
        let (into, other) = (areas[1], areas[0]);
        // Under the value: the second of the rows from y 268 on.
        test.show(vec2(test.r.x + 200.0, 310.0), false, 0.0);
        assert_eq!(test.panel.hovered, [into]);
        test.press(200.0, 310.0);
        assert!(!test.panel.covers());
        assert_eq!(test.panel.edits.target(), Some(into));
        test.press(150.0, 306.0);
        assert_eq!(test.panel.edits.selected(), [into]);
        assert_eq!(test.saved().get(into).children, [other]);
        // Its child is at y 276, in the frame from 264 on.
        assert_eq!(test.tip(266.0, 286.0), "Split off");
        assert_eq!(test.panel.hovered, [other]);
        test.press(266.0, 286.0);
        assert!(test.saved().get(into).children.is_empty());
        test.key(KeyCode::Z, true);
        test.key(KeyCode::Z, true);
        assert_eq!(test.panel.edits.selected(), [0, 1]);
        assert!(test.saved().get(into).children.is_empty());
    }

    #[test]
    fn a_merged_area_splits_into_all_its_parts() {
        for folded in [false, true] {
            let mut test = Test::new("split-all", &[&[], &[], &[]]);
            assert!(test.panel.edits.merge());
            test.panel.selection_changed();
            let into = test.panel.edits.one().unwrap();
            test.panel.children_folded = folded;
            // With no conditions, Children is at y 188.
            assert_eq!(test.tip(274.0, 202.0), "Split into 3 areas");
            test.press(274.0, 202.0);
            let mut parts = test.panel.edits.selected().to_vec();
            parts.sort();
            assert_eq!(parts, [0, 1, 2]);
            assert!(test.saved().get(into).children.is_empty());
            test.key(KeyCode::Z, true);
            assert_eq!(test.panel.edits.selected(), [into]);
            assert_eq!(test.saved().get(into).children.len(), 2);
        }
    }

    #[test]
    fn a_failed_save_keeps_the_edit_and_offers_retry() {
        let mut test = Test::new("retry", &[&[10]]);
        let dir = test.panel.path.parent().unwrap().to_path_buf();
        std::fs::remove_dir_all(&dir).unwrap();
        test.press(266.0, 154.0);
        assert!(test.goals(0).is_empty());
        assert_eq!(test.panel.saved, Some(false));
        std::fs::create_dir_all(&dir).unwrap();
        test.press(270.0, 694.0);
        assert_eq!(test.panel.saved, Some(true));
        assert!(test.saved().get(0).conditions.is_empty());
    }

    #[test]
    fn everything_fits_at_every_size() {
        let many: Vec<Vec<u64>> = (0..15).map(|i| vec![i, i % 3]).collect();
        let many: Vec<&[u64]> = many.iter().map(Vec::as_slice).collect();
        let cases: [&[&[u64]]; 3] = [&[&[10]], &[&[10], &[]], &many];
        for (window, w) in [
            (WINDOW, 300.0),
            (WINDOW, 260.0),
            (vec2(480.0, 360.0), 260.0),
        ] {
            for (goals, merged) in cases.iter().flat_map(|&g| [(g, false), (g, true)]) {
                let mut test = Test::sized("sizes", goals, window, w);
                if merged {
                    test.panel.edits.merge();
                    test.panel.selection_changed();
                }
                let content = Rect::new(test.r.x + 12.0, SCROLL_TOP, w - 24.0, 0.0);
                let clip = Rect::new(test.r.x, 0.0, w, 10_000.0);
                let mut column = Column::new(content, clip, NO_INPUT, None, &noto_measure);
                let mut shown = Shown::default();
                column.y = 64.0;
                test.panel.header(&mut column, &mut shown, 0.0);
                column.y = SCROLL_TOP;
                test.panel.properties(&mut column, 0.0);
                for (i, (a, _)) in column.controls.iter().enumerate() {
                    assert!(a.x >= content.x && a.right() <= content.right() + 0.01);
                    for (b, _) in &column.controls[i + 1..] {
                        // The hit areas of lines 24 apart are 22 high.
                        assert!(!a.overlaps(b), "{a:?} {b:?}");
                    }
                }
                for label in [
                    "Children get theirs back on a split",
                    "selects more areas to edit or merge",
                ] {
                    assert!(column.width(label) <= content.w, "{label} at {w}");
                }
                let half = (content.w - 8.0) / 2.0;
                for label in ["Merge 312 areas", "Split 99 merged"] {
                    assert!(column.width(label) <= half, "{label} at {w}");
                }
            }
        }
    }

    #[test]
    fn the_properties_scroll_in_a_small_window() {
        let goals: Vec<Vec<u64>> = (0..15).map(|i| vec![i]).collect();
        let goals: Vec<&[u64]> = goals.iter().map(Vec::as_slice).collect();
        let mut test = Test::sized("scroll", &goals, vec2(480.0, 360.0), 260.0);
        let over = vec2(test.r.x + 100.0, 200.0);
        test.show(over, false, -1.0);
        assert_eq!(test.panel.scroll, SCROLL_STEP);
        for _ in 0..50 {
            test.show(over, false, -1.0);
        }
        // Merge is the last thing, 8 above the save line's room.
        let end = test.panel.scroll;
        assert!(end > 0.0);
        test.press(130.0, 360.0 - SCROLL_END - 14.0);
        assert_eq!(test.panel.edits.selected().len(), 1);
        assert_eq!(test.panel.scroll, 0.0);

        // A new element comes into view.
        let mut test = Test::sized("reveal", &[&[1; 8]], vec2(480.0, 360.0), 260.0);
        test.show(over, false, -10.0);
        for _ in 0..50 {
            test.show(over, false, -1.0);
        }
        test.panel.act(Action::Add, 0.0);
        test.panel.scroll = 0.0;
        test.show(OFF_WINDOW, false, 0.0);
        // The bottom of the ninth row is 40 + 9 * 32 - 4 down.
        assert_eq!(test.panel.scroll, 324.0 - 224.0);
    }

    #[test]
    fn a_list_stays_in_the_window() {
        for (window_h, y) in [
            (720.0, 232.0),
            (720.0, 600.0),
            (360.0, 170.0),
            (360.0, 280.0),
        ] {
            for n in [2, 8, 312] {
                let anchor = Rect::new(1076.0, y, 192.0, 28.0);
                let (r, rows) = list_rect(anchor, n, window_h);
                assert!(r.y >= 8.0 && r.bottom() <= window_h - 8.0, "{r:?}");
                assert!(!r.overlaps(&anchor) && (1..=MAX_ROWS.min(n)).contains(&rows));
            }
        }
        let anchor = Rect::new(0.0, 232.0, 192.0, 28.0);
        assert_eq!(
            list_rect(anchor, 312, 720.0).0,
            Rect::new(0.0, 264.0, 192.0, 232.0)
        );
    }

    #[test]
    fn a_long_list_opens_on_the_chosen_area_and_scrolls() {
        let mut test = Test::new("list", &[&[] as &[u64]; 20]);
        test.panel.list_into();
        let Some(List::Into { areas, .. }) = &test.panel.list else {
            panic!("no list");
        };
        let last = areas[19];
        test.panel.edits.merge_into(last);
        let first = |test: &Test| match test.panel.list {
            Some(List::Into { first, .. }) => first,
            _ => None,
        };
        test.show(OFF_WINDOW, false, 0.0);
        assert_eq!(first(&test), Some(12));
        test.show(OFF_WINDOW, false, 1.0);
        assert_eq!(first(&test), Some(11));
        // A press off it only closes it.
        test.press(150.0, 154.0);
        assert!(!test.panel.covers());
        assert!(test.goals(0).is_empty());
        assert_eq!(test.panel.edits.target(), Some(last));
    }

    #[test]
    fn a_cut_name_to_merge_into_shows_in_full() {
        let long = "Бивши казарми до метростанцията";
        let mut test = Test::new("cut", &[&[], &[]]);
        test.panel.edits.rename(0, long);
        test.panel.edits.rename(1, "Парк");
        let mut shown = |x| (60..720).step_by(7).any(|y| test.tip(x, y as f32) == long);
        assert!(shown(150.0), "on the button");
        assert!(!shown(20.0));
        test.panel.list_into();
        test.show(OFF_WINDOW, false, 0.0);
        let mut tips = (60..720).step_by(7).map(|y| test.tip(150.0, y as f32));
        assert!(tips.any(|tip| tip == long), "in the list");
        assert!(tips.all(|tip| tip != "Парк"), "it is not cut");
    }

    #[test]
    fn no_mode_has_only_its_list() {
        let mut test = Test::new("mode", &[&[10]]);
        test.press(200.0, 26.0);
        test.press(200.0, 62.0);
        assert_eq!(
            (test.panel.mode, test.panel.picked),
            (Mode::None, Some(Mode::None))
        );
        assert!(test.panel.edits.selected().is_empty());
        test.key(KeyCode::A, true);
        assert!(test.panel.edits.selected().is_empty());
        test.press(200.0, 26.0);
        test.press(200.0, 90.0);
        assert_eq!(test.panel.mode, Mode::Areas);
    }
}
