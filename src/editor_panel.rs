//! The editor's property panel: the Mode, and the name, unlock price, multiplier, conditions and
//! merges of the selected areas, the shops, the restaurants, the items, the pay of orders, or what
//! the map shows of POIs. What a press or a key does is tested without a window; `area_edits` has the edits themselves.
//! Every edit is saved at once.

use std::path::PathBuf;

use macroquad::prelude::*;
use osm_walker::areas::AREAS;
use osm_walker::conditions::{self, AreaProperties};
use osm_walker::gameplay::{self, PayRates, Rate};
use osm_walker::items::{self, Item, ItemId, Items, Modifier};
use osm_walker::places::{self, Place, PlaceId, PlaceKind, Places};
use osm_walker::pois::{self, Pois};
use osm_walker::style::{self, hex};

use crate::area_edits::{AreaEdits, Kind, Line, Number, objects};
use crate::label_draw::{self, LabelFont, Weight};
use crate::text_field::{TextField, caret_at, is_decimal};
use crate::ui::{
    self, ButtonKind, Caret, Column, Control, Icon, Input, List as OpenList, Look, Measure,
    NO_INPUT, Tip,
};

const MAX_NAME: usize = 40;
const MAX_DIGITS: usize = 4;
const MAX_PRICE_DIGITS: usize = 5;
/// Of a multiplier, with its decimal point.
const MAX_TIMES: usize = 5;
/// The properties scroll from `Panel::top` to this far above the window's bottom.
const SCROLL_END: f32 = 36.0;
const SCROLL_STEP: f32 = 32.0;
/// Between the border of an array and what is in it.
const PAD: f32 = 8.0;
const LINE_H: f32 = 20.0;
/// From the left of an array to the names, after the index.
const INDENT: f32 = 24.0;
/// From one element of an array to the next.
const PITCH: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    None,
    Areas,
    Places(PlaceKind),
    Items,
    /// What every order pays.
    Gameplay,
    /// What the map shows of OpenStreetMap's POIs.
    Osm,
}

impl Mode {
    const ALL: [Mode; 7] = [
        Mode::None,
        Mode::Areas,
        Mode::Places(PlaceKind::Shop),
        Mode::Places(PlaceKind::Restaurant),
        Mode::Items,
        Mode::Gameplay,
        Mode::Osm,
    ];

    fn name(self) -> &'static str {
        match self {
            Mode::None => "None",
            Mode::Areas => "Areas",
            Mode::Places(kind) => places_name(kind),
            Mode::Items => "Items",
            Mode::Gameplay => "Gameplay",
            Mode::Osm => "OSM",
        }
    }

    /// Whether the map shows the shops and the restaurants, in the order of `PlaceKind::ALL`.
    pub fn shown_places(self) -> [bool; 2] {
        PlaceKind::ALL.map(|kind| self == Mode::Places(kind))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Name,
    /// Of all selected areas.
    Number(Number),
    /// The value of this row of the conditions.
    Row(usize),
    ItemName(ItemId),
    Price(ItemId),
    /// The value of this modifier of the item.
    Modifier(ItemId, usize),
    Rate(Rate),
}

/// What folds. An item starts folded, the rest open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fold {
    Conditions,
    Children,
    Item(ItemId),
    Modifiers(ItemId),
}

/// A property whose different values have lines under it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Values {
    Number(Number),
    Row(Kind),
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
    /// The type of this modifier of the item.
    Type(ItemId, usize),
}

/// What a press on the panel does.
#[derive(Debug, PartialEq)]
enum Action {
    Fold(Fold),
    ListModes,
    ListInto,
    ListTypes(ItemId, usize),
    /// With the place of the caret.
    Focus(Field, usize),
    Reset,
    ResetNumber(Number),
    ResetRate(Rate),
    Deselect,
    Add,
    Remove(usize),
    /// Shows all values.
    Unfold(Values),
    Narrow(Vec<usize>),
    Merge,
    SplitAll,
    SplitOff(usize),
    AddPlace(PlaceKind),
    RemovePlace(PlaceKind, PlaceId),
    /// Starts or stops waiting for the click that places the shop or restaurant.
    Place(PlaceKind, PlaceId),
    AddItem,
    RemoveItem(ItemId),
    /// Whether shops sell it.
    Sell(ItemId, bool),
    AddModifier(ItemId),
    RemoveModifier(ItemId, usize),
    ShowPois(Pois),
    Retry,
}

/// What laying out the panel came to.
#[derive(Default)]
struct Shown {
    action: Option<Action>,
    /// The areas that what is under the mouse stands for.
    hovered: Vec<usize>,
    /// The shop or restaurant whose pin is under the mouse.
    pinned: Option<(PlaceKind, PlaceId)>,
    /// What a new element scrolls to: the row being typed in or the place that waits.
    active: Option<Rect>,
    /// The value that the open list is for.
    anchor: Option<Rect>,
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
    /// A shop or restaurant that waits for the click that places it.
    Placing,
    /// A mode in which the map selects no areas.
    NoAreas,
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
    StopPlacing,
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
        (Owner::Placing, Key::Esc) => KeyAction::StopPlacing,
        (Owner::Map, Key::Esc) => KeyAction::Deselect,
        (Owner::Map, Key::CtrlA) => KeyAction::SelectAll,
        (Owner::Placing | Owner::NoAreas | Owner::Map, Key::CtrlZ) => KeyAction::Undo,
        _ => KeyAction::Nothing,
    }
}

/// What all of them are called.
fn places_name(kind: PlaceKind) -> &'static str {
    match kind {
        PlaceKind::Shop => "Shops",
        PlaceKind::Restaurant => "Restaurants",
    }
}

/// The files that hold what the panel edits.
pub struct Paths {
    pub areas: PathBuf,
    /// In the order of `PlaceKind::ALL`.
    pub places: [PathBuf; 2],
    pub items: PathBuf,
    pub pois: PathBuf,
    pub gameplay: PathBuf,
}

pub struct Panel {
    pub edits: AreaEdits,
    pub mode: Mode,
    /// The mode picked in this frame.
    pub picked: Option<Mode>,
    /// The areas that what is under the mouse stands for, to outline on the map.
    pub hovered: Vec<usize>,
    /// The shop or restaurant that the next click on the map places.
    pub placing: Option<(PlaceKind, PlaceId)>,
    pub scroll: f32,
    pinned: Option<(PlaceKind, PlaceId)>,
    /// What is not as it started.
    turned: Vec<Fold>,
    list: Option<List>,
    typing: Option<(Field, TextField)>,
    /// What shows all its values.
    unfolded: Vec<Values>,
    /// Scrolls to the row being typed in.
    reveal: bool,
    /// The selection that `scroll` and `unfolded` are for.
    shown: Vec<usize>,
    paths: Paths,
    /// What the files hold.
    written: (AreaProperties, [Places; 2], Items, Pois, PayRates),
    /// Whether the last save worked; None before the first edit.
    saved: Option<bool>,
}

impl Panel {
    /// `paths` hold the data already; edits are saved there.
    pub fn new(
        properties: AreaProperties,
        places: [Places; 2],
        items: Items,
        pois: Pois,
        rates: PayRates,
        paths: Paths,
    ) -> Self {
        Panel {
            written: (
                properties.clone(),
                places.clone(),
                items.clone(),
                pois,
                rates,
            ),
            edits: AreaEdits::new(properties, places, items, pois, rates),
            mode: Mode::None,
            picked: None,
            hovered: Vec::new(),
            placing: None,
            scroll: 0.0,
            pinned: None,
            turned: Vec::new(),
            list: None,
            typing: None,
            unfolded: Vec::new(),
            reveal: false,
            shown: Vec::new(),
            paths,
            saved: None,
        }
    }

    /// Whether an open list keeps the mouse from everything else.
    pub fn covers(&self) -> bool {
        self.list.is_some()
    }

    /// Writes the files whose data changed.
    fn save(&mut self) {
        let (edits, written, mut saved) = (&self.edits, &mut self.written, true);
        let mut wrote = |what: &str, result: std::io::Result<()>| {
            if let Err(error) = &result {
                eprintln!("could not save the {what}: {error}");
                saved = false;
            }
            result.is_ok()
        };
        let areas = edits.properties();
        if written.0 != *areas && wrote("areas", conditions::save(&self.paths.areas, areas)) {
            written.0 = areas.clone();
        }
        for kind in PlaceKind::ALL {
            let (places, i) = (edits.places(kind), kind as usize);
            let path = &self.paths.places[i];
            if written.1[i] != *places && wrote(places_name(kind), places::save(path, places)) {
                written.1[i] = places.clone();
            }
        }
        let items = edits.items();
        if written.2 != *items && wrote("items", items::save(&self.paths.items, items)) {
            written.2 = items.clone();
        }
        let pois = edits.pois();
        if written.3 != pois && wrote("POIs", pois::save(&self.paths.pois, &pois)) {
            written.3 = pois;
        }
        let (rates, path) = (edits.rates(), &self.paths.gameplay);
        if written.4 != rates && wrote("gameplay values", gameplay::save(path, &rates)) {
            written.4 = rates;
        }
        self.saved = Some(saved);
    }

    /// Follows an edit: saves when it `changed` something.
    fn edited(&mut self, changed: bool) {
        if changed {
            let edits = &self.edits;
            let exists = |&(kind, id): &(PlaceKind, PlaceId)| edits.places(kind).contains_key(&id);
            self.placing = self.placing.filter(exists);
            self.save();
        }
    }

    /// Whether the map points this shop or restaurant out.
    pub fn lights(&self, kind: PlaceKind, id: PlaceId) -> bool {
        [self.placing, self.pinned].contains(&Some((kind, id)))
    }

    /// Puts the shop or restaurant that waits for a click there.
    pub fn place(&mut self, world: (f64, f64)) {
        if let Some((kind, id)) = self.placing.take() {
            let changed = self.edits.edit_places(kind, |places| {
                if let Some(place) = places.get_mut(&id) {
                    place.place(world);
                }
            });
            self.edited(changed);
        }
    }

    pub fn fold(&mut self, fold: Fold) {
        match self.turned.iter().position(|turned| *turned == fold) {
            Some(at) => drop(self.turned.remove(at)),
            None => self.turned.push(fold),
        }
    }

    /// Where what scrolls begins.
    fn top(&self) -> f32 {
        if self.mode == Mode::Areas {
            100.0
        } else {
            64.0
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

    fn pick(&mut self, mode: Mode) {
        self.mode = mode;
        self.picked = Some(mode);
        if mode != Mode::Areas {
            self.select(|edits| edits.select(None));
        }
        self.placing = None;
        self.scroll = 0.0;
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

    pub fn list_types(&mut self, item: ItemId, row: usize) {
        self.list = Some(List::Type(item, row));
    }

    pub fn unfold_all(&mut self) {
        let rows = self.edits.rows().iter().map(|row| Values::Row(row.kind));
        self.unfolded = Number::ALL.map(Values::Number).into();
        self.unfolded.extend(rows);
    }

    /// Starts typing in `field`, with the caret at the end.
    pub fn focus(&mut self, field: Field, now: f64) -> &mut TextField {
        let text = match field {
            Field::Name => {
                let area = self.edits.one().expect("one area has a name");
                let name = self.edits.properties().name(area);
                TextField::new(name, MAX_NAME, |_, c| label_draw::is_common(c), now)
            }
            Field::Number(number) => {
                let value = self.edits.number(number).unwrap_or_default();
                let (limit, accepts): (_, fn(&[char], char) -> bool) = match number {
                    Number::Price => (MAX_PRICE_DIGITS, |_, c| c.is_ascii_digit()),
                    Number::Multiplier => (MAX_TIMES, is_decimal),
                };
                TextField::new(value, limit, accepts, now)
            }
            Field::Row(row) => {
                let value = self.edits.rows()[row].value();
                let value = value.map_or(String::new(), |value| value.value());
                TextField::new(&value, MAX_DIGITS, |_, c| c.is_ascii_digit(), now)
            }
            Field::ItemName(id) => {
                let name = &self.edits.items()[&id].name;
                TextField::new(name, MAX_NAME, |_, c| label_draw::is_common(c), now)
            }
            Field::Price(id) => {
                let price = self.edits.items()[&id].price.to_string();
                TextField::new(&price, MAX_PRICE_DIGITS, |_, c| c.is_ascii_digit(), now)
            }
            Field::Modifier(id, row) => {
                let modifier = self.edits.items()[&id].modifiers[row];
                let (limit, accepts): (_, fn(&[char], char) -> bool) = match modifier {
                    Modifier::EarnMore(_) => (MAX_DIGITS, |_, c| c.is_ascii_digit()),
                    Modifier::EarnTimes(_) | Modifier::WalkTimes(_) => (MAX_TIMES, is_decimal),
                };
                TextField::new(&modifier.value(), limit, accepts, now)
            }
            Field::Rate(rate) => {
                let euros = self.edits.rates().get(rate).to_string();
                TextField::new(&euros, MAX_PRICE_DIGITS, |_, c| c.is_ascii_digit(), now)
            }
        };
        &mut self.typing.insert((field, text)).1
    }

    /// Ends typing. What can't be a value changes nothing, nor does an item's empty name; an area's
    /// empty name is the built-in one.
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
            Field::Number(number) => self.edits.set_number(number, &text),
            Field::Row(row) => {
                let value = self.edits.rows()[row].values[0].0.with_value(&text);
                value.is_some_and(|value| self.edits.set_value(row, value))
            }
            Field::ItemName(id) => {
                let name = text.trim();
                !name.is_empty()
                    && self
                        .edits
                        .edit_item(id, |item| item.name = name.to_string())
            }
            Field::Price(id) => {
                let price = text.parse();
                price.is_ok_and(|price| self.edits.edit_item(id, |item| item.price = price))
            }
            Field::Modifier(id, row) => {
                let value = self.edits.items()[&id].modifiers[row].with_value(&text);
                let edits = &mut self.edits;
                value.is_some_and(|new| edits.edit_item(id, |item| item.modifiers[row] = new))
            }
            Field::Rate(rate) => {
                let euros = text.parse();
                euros.is_ok_and(|euros| self.edits.set_rate(rate, euros))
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
            } else if self.placing.is_some() {
                Owner::Placing
            } else if self.mode != Mode::Areas {
                Owner::NoAreas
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
                KeyAction::StopPlacing => self.placing = None,
                KeyAction::Deselect => self.select(|edits| edits.select(None)),
                KeyAction::SelectAll => self.select(AreaEdits::select_all),
                KeyAction::Undo => {
                    let (areas, pois) = (self.edits.properties().clone(), self.edits.pois());
                    let rates = self.edits.rates();
                    let places = PlaceKind::ALL.map(|kind| self.edits.places(kind).clone());
                    if self.edits.undo() {
                        // Shows what came back, also when it was edited in another mode.
                        let moved =
                            |kind: &PlaceKind| places[*kind as usize] != *self.edits.places(*kind);
                        let mode = if pois != self.edits.pois() {
                            Mode::Osm
                        } else if rates != self.edits.rates() {
                            Mode::Gameplay
                        } else if areas != *self.edits.properties() {
                            Mode::Areas
                        } else if let Some(kind) = PlaceKind::ALL.into_iter().find(moved) {
                            Mode::Places(kind)
                        } else {
                            Mode::Items
                        };
                        if mode != self.mode {
                            self.pick(mode);
                        } else if mode != Mode::Areas {
                            self.edits.select(None);
                        }
                        self.edited(true);
                        self.selection_changed();
                    }
                }
            }
        }
        dropped
    }

    fn act(&mut self, action: Action, now: f64) {
        match action {
            Action::Fold(fold) => self.fold(fold),
            Action::ListModes => self.list_modes(),
            Action::ListInto => self.list_into(),
            Action::ListTypes(id, row) => self.list_types(id, row),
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
            Action::ResetNumber(number) => {
                let changed = self.edits.set_number(number, number.default());
                self.edited(changed);
            }
            Action::ResetRate(rate) => {
                let changed = self.edits.set_rate(rate, rate.default_euros());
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
            Action::AddPlace(kind) => {
                let add = |places: &mut Places| self.placing = Some((kind, places::add(places)));
                self.edits.edit_places(kind, add);
                self.save();
                self.reveal = true;
            }
            Action::RemovePlace(kind, id) => {
                let changed = self.edits.edit_places(kind, |places| {
                    places.remove(&id);
                });
                self.edited(changed);
            }
            Action::Place(kind, id) => {
                self.placing = (self.placing != Some((kind, id))).then_some((kind, id));
            }
            Action::AddItem => {
                let mut added = None;
                let add = |items: &mut Items| added = Some(items::add(items, Item::default()));
                self.edits.edit_items(add);
                self.save();
                let id = added.expect("the item was added");
                self.fold(Fold::Item(id));
                self.focus(Field::ItemName(id), now).select_all();
                self.reveal = true;
            }
            Action::RemoveItem(id) => {
                let changed = self.edits.edit_items(|items| {
                    items.remove(&id);
                });
                self.edited(changed);
            }
            Action::Sell(id, sold) => {
                let changed = self.edits.edit_item(id, |item| item.sold = sold);
                self.edited(changed);
            }
            Action::AddModifier(id) => {
                let new = Modifier::TYPES[0];
                self.edits.edit_item(id, |item| item.modifiers.push(new));
                self.save();
                let last = self.edits.items()[&id].modifiers.len() - 1;
                self.focus(Field::Modifier(id, last), now).select_all();
                self.reveal = true;
            }
            Action::RemoveModifier(id, row) => {
                let changed = self.edits.edit_item(id, |item| {
                    item.modifiers.remove(row);
                });
                self.edited(changed);
            }
            Action::ShowPois(pois) => {
                let changed = self.edits.set_pois(pois);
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
        if column.value_button(modes, name, Icon::ChevronDown, open) {
            shown.action = Some(Action::ListModes);
        }
        if self.mode != Mode::None {
            if font.is_some() {
                ui::divider(content.x, 52.0, content.w);
            }
            column.y = 64.0;
            if self.mode == Mode::Areas {
                self.header(&mut column, &mut shown, now);
            }
            if self.mode != Mode::Areas || !self.edits.selected().is_empty() {
                let wheel = if r.contains(under.mouse) { wheel } else { 0.0 };
                self.scrolled(&mut column, &mut shown, r, wheel, now);
            }
            self.save_line(&mut column, &mut shown, r.h - 40.0);
        }
        let mut tip = column.tooltip;

        self.hovered = std::mem::take(&mut shown.hovered);
        self.pinned = shown.pinned;
        if under.pressed {
            // What was pressed is known by now, so the commit can't move it.
            let typed = self.typing.as_ref().map(|(field, _)| *field);
            let reset = match shown.action {
                Some(Action::Reset) => Some(Field::Name),
                Some(Action::ResetNumber(number)) => Some(Field::Number(number)),
                Some(Action::ResetRate(rate)) => Some(Field::Rate(rate)),
                _ => None,
            };
            if reset.is_some() && reset == typed {
                self.typing = None;
            }
            let keeps =
                matches!(shown.action, Some(Action::Focus(field, _)) if typed == Some(field));
            if !keeps {
                self.commit();
            }
        }
        if let Some(action) = shown.action {
            self.act(action, now);
        }
        if covered {
            let anchor = if open { Some(modes) } else { shown.anchor };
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
        self.text_box(
            column,
            shown,
            field,
            Field::Name,
            properties.name(area),
            now,
        );
    }

    /// The text field at `r` that edits `field`, whose value is `value`.
    fn text_box(
        &self,
        column: &mut Column,
        shown: &mut Shown,
        r: Rect,
        field: Field,
        value: &str,
        now: f64,
    ) {
        let typed = self.typed(field);
        let text = typed.map_or(value.to_string(), TextField::text);
        let caret = typed.map(|typed| caret(typed, now));
        if column.text_field(r, &text, caret) {
            let before: String = text.chars().take(caret.map_or(0, |c| c.at)).collect();
            let start = ui::text_start(r, column.width(&before));
            let place = |bytes: usize| start + column.width(&text[..bytes]);
            let at = caret_at(&text, column.input.mouse.x, &place);
            shown.action = Some(Action::Focus(field, at));
        }
        if typed.is_none() && column.hovered(r) && column.width(value) > r.w - 20.0 {
            column.tooltip = Some(Tip::under(r, value));
        }
    }

    /// The number field at `r` that edits `field`, whose value is `value`.
    fn number_box(
        &self,
        column: &mut Column,
        shown: &mut Shown,
        r: Rect,
        field: Field,
        value: String,
        now: f64,
    ) {
        let typed = self.typed(field);
        let value = typed.map_or(value, TextField::text);
        let caret = typed.map(|typed| caret(typed, now));
        if column.field(r, &value, caret) {
            let place = |bytes: usize| r.right() - 8.0 - column.width(&value[bytes..]);
            let at = caret_at(&value, column.input.mouse.x, &place);
            shown.action = Some(Action::Focus(field, at));
        }
    }

    fn typed(&self, field: Field) -> Option<&TextField> {
        let typing = self.typing.as_ref().filter(|(f, _)| *f == field);
        typing.map(|(_, text)| text)
    }

    /// The properties, which scroll as one from `top` to the save line.
    fn scrolled(&mut self, column: &mut Column, shown: &mut Shown, r: Rect, wheel: f32, now: f64) {
        let top = self.top();
        let room = (r.h - SCROLL_END - top).max(0.0);
        let at = |y| Rect::new(column.x, y, column.w, 0.0);
        // Laid out once out of sight, for its height.
        let mut unseen = Column::new(at(0.0), Rect::default(), NO_INPUT, None, column.measure);
        let laid = self.properties(&mut unseen, now);
        let full = unseen.y;
        self.scroll -= wheel.clamp(-1.0, 1.0) * SCROLL_STEP;
        if std::mem::take(&mut self.reveal)
            && let Some(row) = laid.active
        {
            self.scroll = self.scroll.max(row.bottom() - room).min(row.y);
        }
        self.scroll = self.scroll.clamp(0.0, (full - room).max(0.0));

        let clip = Rect::new(r.x + 8.0, top - 4.0, r.w - 8.0, room + 4.0);
        column.y = top - self.scroll;
        let whole = std::mem::replace(&mut column.clip, clip);
        column.cut = Some(clip);
        if column.font.is_some() {
            ui::scissor(Some(clip));
        }
        let properties = self.properties(column, now);
        if column.font.is_some() {
            ui::scissor(None);
            if full > room {
                let y = top + room * self.scroll / full;
                let thumb = Rect::new(r.right() - 8.0, y, 4.0, room * room / full);
                ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
            }
        }
        column.clip = whole;
        column.cut = None;
        let action = shown.action.take();
        *shown = properties;
        shown.action = shown.action.take().or(action);
    }

    /// Everything that scrolls.
    fn properties(&self, column: &mut Column, now: f64) -> Shown {
        let mut shown = Shown::default();
        match self.mode {
            Mode::None => {}
            Mode::Areas => self.areas(column, &mut shown, now),
            Mode::Places(kind) => self.places(column, &mut shown, kind),
            Mode::Items => self.items(column, &mut shown, now),
            Mode::Gameplay => self.rates(column, &mut shown, now),
            Mode::Osm => self.pois(column, &mut shown),
        }
        shown
    }

    fn pois(&self, column: &mut Column, shown: &mut Shown) {
        let (mut pois, mut pressed) = (self.edits.pois(), false);
        for (i, (label, on)) in [
            ("POI Icons", &mut pois.icons),
            ("POI Names", &mut pois.names),
            ("POI Dots", &mut pois.dots),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                column.gap(4.0);
            }
            let row = column.take(ui::CONTROL_H);
            pressed |= column.switch_in_look(row, label, ui::body(style::TEXT_MUTED), on);
        }
        if pressed {
            shown.action = Some(Action::ShowPois(pois));
        }
    }

    fn rates(&self, column: &mut Column, shown: &mut Shown, now: f64) {
        for rate in Rate::ALL {
            if rate != Rate::ALL[0] {
                column.gap(8.0);
            }
            let name = match rate {
                Rate::Base => "Base pay",
                Rate::PerKm => "Pay per km",
                // "Minimum pay" would touch the field.
                Rate::Min => "Min. pay",
            };
            let mut r = property_row(column, name);
            let reset = Rect::new(r.right() - 28.0, r.y, 28.0, r.h);
            r.w = 72.0;
            let (field, euros) = (Field::Rate(rate), self.edits.rates().get(rate));
            if self.typed(field).is_some() {
                shown.active = Some(r);
            }
            self.number_box(column, shown, r, field, euros.to_string(), now);
            let look = ui::body(style::TEXT_SUBTLE);
            column.text("€", r.right() + 6.0, r.center().y, look);
            let default = rate.default_euros();
            let tip = format!("Reset to {default} €");
            if euros != default && column.icon_button(reset, Icon::Reset, &tip) {
                shown.action = Some(Action::ResetRate(rate));
            }
        }
    }

    /// The value of a property that is a list: its size, which folds it. False when it is folded.
    fn folding_button(
        &self,
        column: &mut Column,
        shown: &mut Shown,
        r: Rect,
        size: &str,
        fold: Fold,
    ) -> bool {
        let folded = self.turned.contains(&fold);
        let icon = if folded {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        if column.value_button(r, size, icon, false) {
            shown.action = Some(Action::Fold(fold));
        }
        !folded
    }

    fn places(&self, column: &mut Column, shown: &mut Shown, kind: PlaceKind) {
        let places = self.edits.places(kind);
        let r = column.take(array_h(places.len()));
        for (i, (&id, place)) in places.iter().enumerate() {
            let line = Rect::new(r.x, r.y + i as f32 * PITCH, r.w, ui::CONTROL_H);
            let placing = self.placing == Some((kind, id));
            if placing {
                shown.active = Some(line);
            }
            if !sees(column, line) {
                continue;
            }
            index(column, line, i);
            let pin = Rect::new(line.right() - 60.0, line.y, 28.0, line.h);
            let (text, rgb) = if placing {
                ("Click on the map", style::TEXT)
            } else {
                self.whereabouts(place)
            };
            let x = line.x + INDENT;
            cut_text(column, text, x, line, pin.x - 8.0 - x, ui::body(rgb));
            let tip = if placing { "Cancel" } else { "Set position" };
            if column.hovered(pin) {
                shown.pinned = Some((kind, id));
            }
            if column.armed_icon_button(pin, Icon::Pin, tip, placing) {
                shown.action = Some(Action::Place(kind, id));
            }
            if remove_button(column, line) {
                shown.action = Some(Action::RemovePlace(kind, id));
            }
        }
        if add_button(column, r) {
            shown.action = Some(Action::AddPlace(kind));
        }
    }

    /// Where a shop or restaurant stands, and the colour of that text.
    fn whereabouts(&self, place: &Place) -> (&str, u32) {
        let Some(world) = place.world() else {
            return ("No position", style::TEXT_SUBTLE);
        };
        let properties = self.edits.properties();
        let area = properties.area_at(world).map(|area| properties.name(area));
        (area.unwrap_or("Outside the areas"), style::TEXT)
    }

    /// How high the modifiers of an item are with their frame.
    fn modifiers_h(&self, id: ItemId, item: &Item) -> f32 {
        if self.turned.contains(&Fold::Modifiers(id)) {
            0.0
        } else {
            4.0 + 2.0 * PAD + array_h(item.modifiers.len())
        }
    }

    fn items(&self, column: &mut Column, shown: &mut Shown, now: f64) {
        let items = self.edits.items();
        let open_h = |id, item| {
            let open = self.turned.contains(&Fold::Item(id));
            // Four rows, and 12 before the next item.
            open.then(|| 4.0 * PITCH - 4.0 + self.modifiers_h(id, item) + 12.0)
        };
        let open: f32 = items
            .iter()
            .filter_map(|(&id, item)| open_h(id, item))
            .sum();
        let r = column.take(array_h(items.len()) + open);
        let mut y = r.y;
        for (i, (&id, item)) in items.iter().enumerate() {
            let line = Rect::new(r.x, y, r.w, ui::CONTROL_H);
            y += PITCH;
            let open = open_h(id, item);
            if sees(column, line) {
                self.item(column, shown, line, i, id, open.is_some());
            }
            if let Some(h) = open {
                if self.typed(Field::ItemName(id)).is_some() {
                    shown.active = Some(Rect::new(line.x, line.y, line.w, PITCH + h - 12.0));
                }
                let (x, w, after) = (column.x, column.w, column.y);
                (column.x, column.w, column.y) = (r.x, r.w, y);
                self.item_properties(column, shown, id, item, now);
                (column.x, column.w, column.y) = (x, w, after);
                y += h;
            }
        }
        if add_button(column, r) {
            shown.action = Some(Action::AddItem);
        }
    }

    /// The row of an item, which folds it.
    fn item(
        &self,
        column: &mut Column,
        shown: &mut Shown,
        r: Rect,
        i: usize,
        id: ItemId,
        open: bool,
    ) {
        let item = &self.edits.items()[&id];
        let hit = Rect::new(r.x - 4.0, r.y, r.w - 28.0, r.h);
        column.controls.push((hit, Control::Row));
        let cy = r.center().y;
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        if column.font.is_some() {
            if column.hovered(hit) {
                ui::rounded_rect(hit, 6.0, hex(style::TRACK));
            }
            ui::icon(icon, vec2(r.x + 30.0, cy), hex(style::TEXT_MUTED));
        }
        index(column, r, i);
        let (price, name_rgb, price_rgb) = if item.sold {
            (format!("{} €", item.price), style::TEXT, style::TEXT_MUTED)
        } else {
            (
                "Not sold".to_string(),
                style::TEXT_SUBTLE,
                style::TEXT_SUBTLE,
            )
        };
        column.text_right(&price, r.right() - 36.0, cy, ui::body(price_rgb));
        let x = r.x + 42.0;
        let w = r.right() - 44.0 - column.width(&price) - x;
        cut_text(column, &item.name, x, r, w, ui::body(name_rgb));
        if column.pressed(hit) {
            shown.action = Some(Action::Fold(Fold::Item(id)));
        }
        if remove_button(column, r) {
            shown.action = Some(Action::RemoveItem(id));
        }
    }

    /// What stands under the row of an open item.
    fn item_properties(
        &self,
        column: &mut Column,
        shown: &mut Shown,
        id: ItemId,
        item: &Item,
        now: f64,
    ) {
        let name = property_row(column, "Name");
        self.text_box(column, shown, name, Field::ItemName(id), &item.name, now);
        column.gap(4.0);

        let mut price = property_row(column, "Price");
        price.w = 72.0;
        if self.typed(Field::Price(id)).is_some() {
            shown.active = Some(price);
        }
        self.number_box(
            column,
            shown,
            price,
            Field::Price(id),
            item.price.to_string(),
            now,
        );
        let look = ui::body(style::TEXT_SUBTLE);
        column.text("€", price.right() + 6.0, price.center().y, look);
        column.gap(4.0);

        let mut sold = item.sold;
        let row = column.take(ui::CONTROL_H);
        if column.switch_in_look(row, "Sold in shops", ui::body(style::TEXT_MUTED), &mut sold) {
            shown.action = Some(Action::Sell(id, sold));
        }
        column.gap(4.0);

        let modifiers = &item.modifiers;
        let value = property_row(column, "Modifiers");
        let (size, fold) = (format!("Size {}", modifiers.len()), Fold::Modifiers(id));
        if !self.folding_button(column, shown, value, &size, fold) {
            return;
        }
        let r = frame(column, array_h(modifiers.len()));
        for (i, modifier) in modifiers.iter().enumerate() {
            let line = Rect::new(r.x, r.y + i as f32 * PITCH, r.w, ui::CONTROL_H);
            let field = Field::Modifier(id, i);
            if self.typed(field).is_some() {
                shown.active = Some(line);
            }
            index(column, line, i);
            let number = Rect::new(line.right() - 84.0, line.y, 52.0, line.h);
            let x = line.x + 16.0;
            let types = Rect::new(x, line.y, number.x - 4.0 - x, line.h);
            let open = matches!(self.list, Some(List::Type(item, row)) if (item, row) == (id, i));
            if open {
                shown.anchor = Some(types);
            }
            if column.value_button(types, modifier.name(), Icon::ChevronDown, open) {
                shown.action = Some(Action::ListTypes(id, i));
            }
            self.number_box(column, shown, number, field, modifier.value(), now);
            if remove_button(column, line) {
                shown.action = Some(Action::RemoveModifier(id, i));
            }
        }
        if add_button(column, r) {
            shown.action = Some(Action::AddModifier(id));
        }
    }

    /// The row of a number of the selected areas, with the lines of its different values.
    fn number(&self, column: &mut Column, shown: &mut Shown, number: Number, now: f64) {
        let (name, unit, tip) = match number {
            Number::Price => ("Unlock price", "€", "Reset to 0 €"),
            Number::Multiplier => ("Multiplier", "× per order", "Reset to 1"),
        };
        let mut r = property_row(column, name);
        let reset = Rect::new(r.right() - 28.0, r.y, 28.0, r.h);
        r.w = 72.0;
        let field = Field::Number(number);
        let value = self.edits.number(number);
        self.number_box(
            column,
            shown,
            r,
            field,
            value.unwrap_or_default().into(),
            now,
        );
        let look = ui::body(style::TEXT_SUBTLE);
        let cy = r.center().y;
        if self.typed(field).is_some() {
            shown.active = Some(r);
        } else if value.is_none() {
            column.text_right("Mixed", r.right() - 8.0, cy, look);
        }
        let x = r.right() + 6.0;
        // The narrowest panel has no room for the longer one.
        if x + column.width(unit) <= reset.x {
            column.text(unit, x, cy, look);
        }
        if self.edits.is_set(number) && column.icon_button(reset, Icon::Reset, tip) {
            shown.action = Some(Action::ResetNumber(number));
        }
        let values = Values::Number(number);
        for text in self
            .edits
            .number_lines(number, self.unfolded.contains(&values))
        {
            column.gap(4.0);
            let line = column.take(LINE_H);
            // Under those of the conditions, which are in a frame.
            let line = Rect::new(line.x + PAD, line.y, line.w - 2.0 * PAD, line.h);
            value_line(column, shown, line, &text, values);
        }
    }

    /// The properties of the selected areas and what is under them.
    fn areas(&self, column: &mut Column, shown: &mut Shown, now: f64) {
        for number in Number::ALL {
            self.number(column, shown, number, now);
            column.gap(8.0);
        }
        let edits = &self.edits;
        let size = match edits.sizes() {
            (min, max) if min == max => format!("Size {max}"),
            (min, max) => format!("Size {min} to {max}"),
        };
        let value = property_row(column, "Conditions");
        if self.folding_button(column, shown, value, &size, Fold::Conditions) {
            self.conditions(column, shown, now);
        }
        column.gap(12.0);

        match edits.one() {
            None => self.merging(column, shown),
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
                    let open = self.folding_button(column, shown, value, &size, Fold::Children);
                    let split = Rect::new(value.right() + 4.0, value.y, 28.0, 28.0);
                    let tip = format!("Split into {} areas", children.len() + 1);
                    if column.icon_button(split, Icon::Split, &tip) {
                        shown.action = Some(Action::SplitAll);
                    }
                    if open {
                        self.children(column, shown, children);
                    }
                }
            }
        }
    }

    fn conditions(&self, column: &mut Column, shown: &mut Shown, now: f64) {
        let rows = self.edits.rows().iter();
        let rows: Vec<_> = rows
            .map(|row| {
                (
                    row,
                    row.lines(self.unfolded.contains(&Values::Row(row.kind))),
                )
            })
            .collect();
        let height = |lines: &Vec<Line>| 32.0 + lines.len() as f32 * (LINE_H + 4.0);
        let mut h: f32 = rows.iter().map(|(_, lines)| height(lines)).sum();
        if !rows.is_empty() {
            // The button is 8 under the rows, not 4.
            h += 4.0;
        }
        let r = frame(column, h + ui::CONTROL_H);
        let mut y = r.y;
        for (i, (row, lines)) in rows.iter().enumerate() {
            let line = Rect::new(r.x, y, r.w, ui::CONTROL_H);
            y += 32.0;
            let typed = self.typed(Field::Row(i));
            if typed.is_some() {
                shown.active = Some(line);
            }
            if sees(column, line) {
                self.condition(column, shown, line, i, now);
            }
            for text in lines {
                let line = Rect::new(r.x, y, r.w, LINE_H);
                y += LINE_H + 4.0;
                value_line(column, shown, line, text, Values::Row(row.kind));
            }
        }
        if add_button(column, r) {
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

        let value = row.value().map_or(String::new(), |value| value.value());
        self.number_box(column, shown, field, Field::Row(i), value, now);
        if self.typed(Field::Row(i)).is_none() && row.value().is_none() {
            let look = ui::body(style::TEXT_SUBTLE);
            column.text_right("Mixed", field.right() - 8.0, cy, look);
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

    /// Under the properties of several areas.
    fn merging(&self, column: &mut Column, shown: &mut Shown) {
        let into = property_row(column, "Merge into");
        shown.anchor = Some(into);
        let name = self.edits.target().map(|a| self.edits.properties().name(a));
        let open = matches!(self.list, Some(List::Into { .. }));
        let name = name.unwrap_or_default();
        if column.value_button(into, name, Icon::ChevronDown, open) {
            shown.action = Some(Action::ListInto);
        }
        column.gap(4.0);
        column.line("Its name and properties stay", style::TEXT_SUBTLE, None);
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
        let w = ui::button_width("Retry", column.measure);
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
            Some(List::Type(id, row)) => {
                let name = self.edits.items()[id].modifiers[*row].name();
                let names = Modifier::TYPES.map(Modifier::name);
                let chosen = names.iter().position(|other| *other == name);
                (names.into(), chosen.unwrap_or(0))
            }
        };
        let first = match self.list {
            Some(List::Into { first, .. }) => first,
            _ => None,
        };
        let list = OpenList {
            anchor,
            names: &names,
            chosen,
            first,
        };
        let listed = list.show(window_h, font, measure, input.mouse, wheel);
        let hit = listed.hovered;
        match &mut self.list {
            Some(List::Into { areas, first: at }) => {
                *at = Some(listed.first);
                if let Some(i) = hit {
                    self.hovered = vec![areas[i]];
                    if input.pressed {
                        self.edits.merge_into(areas[i]);
                    }
                }
            }
            Some(List::Type(id, row)) => {
                if let Some(i) = hit.filter(|&i| input.pressed && i != chosen) {
                    let (id, row) = (*id, *row);
                    let change = |item: &mut Item| item.modifiers[row] = Modifier::TYPES[i];
                    let changed = self.edits.edit_item(id, change);
                    self.edited(changed);
                }
            }
            _ => {
                if let Some(i) = hit.filter(|_| input.pressed) {
                    self.pick(Mode::ALL[i]);
                }
            }
        }
        if input.pressed {
            self.list = None;
        }
        listed.tip
    }
}

/// A line under the property that `values` names.
fn value_line(column: &mut Column, shown: &mut Shown, line: Rect, text: &Line, values: Values) {
    if !sees(column, line) {
        return;
    }
    let hit = Rect::new(line.x + 20.0, line.y - 1.0, line.w - 48.0, 22.0);
    column.controls.push((hit, Control::Row));
    let look = ui::body(style::TEXT_SUBTLE);
    let (x, cy) = (line.x + INDENT, line.center().y);
    match text {
        Line::Areas(text, areas) => {
            if column.hovered(hit) {
                if column.font.is_some() {
                    ui::rounded_rect(hit, 6.0, hex(style::TRACK));
                }
                shown.hovered = areas.to_vec();
            }
            cut_text(column, text, x, line, line.w - INDENT, look);
            if column.pressed(hit) {
                shown.action = Some(Action::Narrow(areas.to_vec()));
            }
        }
        Line::More(more) => {
            let text = format!("{more} more values");
            column.text(&text, x, cy, look);
            if column.font.is_some() {
                let at = vec2(x + column.width(&text) + 12.0, cy);
                ui::icon(Icon::ChevronDown, at, hex(style::TEXT_SUBTLE));
            }
            if column.pressed(hit) {
                shown.action = Some(Action::Unfold(values));
            }
        }
    }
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

/// The box around the elements of a list, 4 under its row; returns the room of `h` in it.
fn frame(column: &mut Column, h: f32) -> Rect {
    column.gap(4.0);
    let r = column.take(h + 2.0 * PAD);
    if column.font.is_some() {
        ui::bordered(r, 8.0, hex(style::SURFACE), style::HAIRLINE);
    }
    ui::inset(r, PAD)
}

/// How high `n` elements and the button that adds one are, without the frame.
fn array_h(n: usize) -> f32 {
    // The button is 8 under the elements, not 4.
    let gap = if n > 0 { 4.0 } else { 0.0 };
    n as f32 * PITCH + gap + ui::CONTROL_H
}

/// The button at the bottom of an array that fills `r`; true when pressed.
fn add_button(column: &mut Column, r: Rect) -> bool {
    let add = Rect::new(r.x, r.bottom() - ui::CONTROL_H, r.w, ui::CONTROL_H);
    column.button(add, "Add element", ButtonKind::Secondary)
}

/// The button at the end of an element's row that takes it out; true when pressed.
fn remove_button(column: &mut Column, r: Rect) -> bool {
    let remove = Rect::new(r.right() - 28.0, r.y, 28.0, r.h);
    column.icon_button(remove, Icon::Close, "Remove element")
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
        column.tooltip = Some(Tip::under(place, s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OFF_WINDOW;
    use crate::area_edits::tests::selected;
    use crate::ui::tests::noto_measure;
    use crate::ui::{MAX_ROWS, list_rect};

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
            let paths = Paths {
                areas: dir.join("areas.json"),
                places: [dir.join("shops.json"), dir.join("restaurants.json")],
                items: dir.join("items.json"),
                pois: dir.join("pois.json"),
                gameplay: dir.join("gameplay.json"),
            };
            let edits = selected(goals);
            let areas = edits.properties().clone();
            let mut panel = Panel::new(
                areas,
                Default::default(),
                Items::new(),
                Pois::default(),
                PayRates::default(),
                paths,
            );
            panel.mode = Mode::Areas;
            panel.edits = edits;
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

        /// Mode Shops with nothing in it: "Add element" is at y 64.
        fn shops(name: &str) -> Self {
            let mut test = Test::new(name, &[]);
            test.panel.mode = Mode::Places(PlaceKind::Shop);
            test
        }

        /// The ids of the shops and which of them are placed.
        fn placed(&self) -> Vec<(PlaceId, bool)> {
            let shops = self.panel.edits.places(PlaceKind::Shop).iter();
            shops
                .map(|(&id, shop)| (id, shop.position.is_some()))
                .collect()
        }

        fn item(&self) -> &Item {
            self.panel.edits.items().values().next_back().unwrap()
        }

        /// Puts `text` in the field there.
        fn fill(&mut self, x: f32, y: f32, text: &str) {
            self.press(x, y);
            self.key(KeyCode::A, true);
            self.key(KeyCode::Backspace, false);
            self.type_in(text);
            self.key(KeyCode::Enter, false);
        }

        fn saved_shops(&self) -> Places {
            places::load(&self.panel.paths.places[0]).unwrap()
        }

        fn saved_items(&self) -> Items {
            items::load(&self.panel.paths.items).unwrap()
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
            conditions::load(&self.panel.paths.areas).unwrap()
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.panel.paths.areas.parent().unwrap());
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
            (Owner::Placing, [StopPlacing, Nothing, Undo, Nothing]),
            (Owner::NoAreas, [Nothing, Nothing, Undo, Nothing]),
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
        test.press(300.0 - 12.0 - 8.0 - 40.0, 226.0);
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
        test.press(240.0, 226.0);
        test.type_in("5");
        test.key(KeyCode::Escape, false);
        assert_eq!((test.typed(), test.goals(0)), (None, vec!["10".into()]));
        test.press(240.0, 226.0);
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
        test.press(150.0, 226.0);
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
    fn numbers_are_typed_mixed_and_reset() {
        let mut test = Test::new("numbers", &[&[], &[]]);
        let numbers = |test: &Test| {
            let areas = [0, 1].map(|area| test.panel.edits.properties().get(area).clone());
            areas.map(|area| (area.price, area.multiplier))
        };
        // Unlock price is at y 100, Multiplier at 136.
        assert_eq!(test.tip(274.0, 114.0), "");
        test.fill(130.0, 114.0, "1x234567");
        test.fill(130.0, 150.0, "1.2.5x9999");
        assert_eq!(numbers(&test), [(12345, 1.259); 2]);
        for bad in ["0", ".", ""] {
            test.fill(130.0, 150.0, bad);
        }
        test.fill(130.0, 114.0, "");
        assert_eq!(numbers(&test), [(12345, 1.259); 2]);
        assert!(test.saved() == *test.panel.edits.properties());

        // Its button drops what is being typed there, another one keeps it.
        test.press(130.0, 114.0);
        test.type_in("9");
        assert_eq!(test.tip(274.0, 114.0), "Reset to 0 €");
        test.press(274.0, 114.0);
        assert_eq!((numbers(&test), test.typed()), ([(0, 1.259); 2], None));
        test.fill(130.0, 114.0, "");
        test.press(130.0, 114.0);
        test.key(KeyCode::A, true);
        test.type_in("60");
        assert_eq!(test.tip(274.0, 150.0), "Reset to 1");
        test.press(274.0, 150.0);
        assert_eq!(numbers(&test), [(60, 1.0); 2]);

        // Two different prices have a line each, at y 132 and 156.
        test.panel.select(|edits| edits.select(Some(1)));
        test.fill(130.0, 114.0, "75");
        test.panel.select(|edits| edits.add(&[0]));
        assert_eq!(numbers(&test), [(60, 1.0), (75, 1.0)]);
        test.press(130.0, 114.0);
        assert_eq!(test.typed().as_deref(), Some(""));
        test.key(KeyCode::Escape, false);
        test.show(vec2(test.r.x + 100.0, 142.0), false, 0.0);
        assert_eq!(test.panel.hovered, [0]);
        test.press(130.0, 198.0);
        test.key(KeyCode::A, true);
        test.type_in("2");
        test.key(KeyCode::Enter, false);
        assert_eq!(numbers(&test), [(60, 2.0), (75, 2.0)]);
        test.press(274.0, 114.0);
        assert_eq!(numbers(&test), [(0, 2.0); 2]);
        test.key(KeyCode::Z, true);
        test.press(100.0, 166.0);
        assert_eq!(test.panel.edits.selected(), [1]);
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
        assert_eq!(test.tip(274.0, 226.0), "Remove from 3 objects");
        // The lines are at y 244, 268 and 292.
        test.show(vec2(test.r.x + 100.0, 254.0), false, 0.0);
        assert_eq!(test.panel.hovered, [0, 2]);
        test.show(vec2(test.r.x + 100.0, 302.0), false, 0.0);
        assert_eq!(test.panel.hovered, [3]);
        test.press(100.0, 254.0);
        assert_eq!(test.panel.edits.selected(), [0, 2]);
        assert_eq!(test.tip(274.0, 226.0), "Remove from all 2");
        test.press(100.0, 278.0);
        assert_eq!(test.panel.edits.selected(), [0, 2]);
    }

    #[test]
    fn areas_merge_into_the_picked_one_and_split() {
        let mut test = Test::new("merge", &[&[10], &[10]]);
        // Conditions end at y 292; Merge into is at 304, its line at 336, the button at 364.
        test.press(200.0, 318.0);
        assert!(test.panel.covers());
        let Some(List::Into { areas, .. }) = &test.panel.list else {
            panic!("no list");
        };
        let (into, other) = (areas[1], areas[0]);
        // Under the value: the second of the rows from y 340 on.
        test.show(vec2(test.r.x + 200.0, 382.0), false, 0.0);
        assert_eq!(test.panel.hovered, [into]);
        test.press(200.0, 382.0);
        assert!(!test.panel.covers());
        assert_eq!(test.panel.edits.target(), Some(into));
        test.press(150.0, 378.0);
        assert_eq!(test.panel.edits.selected(), [into]);
        assert_eq!(test.saved().get(into).children, [other]);
        // Its child is at y 348, in the frame from 336 on.
        assert_eq!(test.tip(266.0, 358.0), "Split off");
        assert_eq!(test.panel.hovered, [other]);
        test.press(266.0, 358.0);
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
            if folded {
                test.panel.fold(Fold::Children);
            }
            // With no conditions, Children is at y 260.
            assert_eq!(test.tip(274.0, 274.0), "Split into 3 areas");
            test.press(274.0, 274.0);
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
        let dir = test.panel.paths.areas.parent().unwrap().to_path_buf();
        // A file is in the way of the folder.
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&dir, "").unwrap();
        test.press(266.0, 226.0);
        assert!(test.goals(0).is_empty());
        assert_eq!(test.panel.saved, Some(false));
        std::fs::remove_file(&dir).unwrap();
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
                let content = Rect::new(test.r.x + 12.0, 0.0, w - 24.0, 0.0);
                let clip = Rect::new(test.r.x, 0.0, w, 10_000.0);
                let mut column = Column::new(content, clip, NO_INPUT, None, &noto_measure);
                let mut shown = Shown::default();
                column.y = 64.0;
                test.panel.header(&mut column, &mut shown, 0.0);
                column.y = 100.0;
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
        // The bottom of the ninth row is 72 + 40 + 9 * 32 - 4 down.
        assert_eq!(test.panel.scroll, 396.0 - 224.0);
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
        test.press(150.0, 226.0);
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
        test.press(200.0, 26.0);
        test.press(200.0, 118.0);
        assert_eq!(test.panel.picked, Some(Mode::Places(PlaceKind::Shop)));
    }

    #[test]
    fn a_new_shop_waits_for_the_click_that_places_it() {
        let mut test = Test::shops("place");
        test.press(150.0, 78.0);
        let (id, _) = test.placed()[0];
        assert_eq!(
            (test.placed(), test.panel.placing),
            (vec![(id, false)], Some((PlaceKind::Shop, id)))
        );
        assert!(test.panel.lights(PlaceKind::Shop, id));
        assert_eq!(test.tip(234.0, 78.0), "Cancel");
        test.panel.place((0.5, 0.4));
        assert_eq!(
            (test.placed(), test.panel.placing),
            (vec![(id, true)], None)
        );
        assert!(test.saved_shops() == *test.panel.edits.places(PlaceKind::Shop));
        // Nothing waits now, so a click changes nothing.
        test.panel.place((0.6, 0.4));
        assert!(test.saved_shops() == *test.panel.edits.places(PlaceKind::Shop));
        assert_eq!(test.tip(234.0, 78.0), "Set position");
        assert!(test.panel.lights(PlaceKind::Shop, id));
        // Only what changed is written.
        assert!(!test.panel.paths.areas.exists() && !test.panel.paths.items.exists());

        // Undone: placing it, then adding it.
        test.key(KeyCode::Z, true);
        assert_eq!(test.placed(), [(id, false)]);
        test.key(KeyCode::Z, true);
        assert!(test.placed().is_empty() && test.saved_shops().is_empty());
    }

    #[test]
    fn placing_is_cancelled_moved_and_ended() {
        let mut test = Test::shops("cancel");
        test.press(150.0, 78.0);
        test.key(KeyCode::Escape, false);
        assert_eq!((test.placed().len(), test.panel.placing), (1, None));
        test.press(150.0, 114.0);
        let ids: Vec<_> = test.placed().iter().map(|(id, _)| *id).collect();
        assert_eq!(test.panel.placing, Some((PlaceKind::Shop, ids[1])));
        // The pins of the rows at y 64 and 96.
        test.press(234.0, 78.0);
        assert_eq!(test.panel.placing, Some((PlaceKind::Shop, ids[0])));
        test.press(234.0, 78.0);
        assert_eq!(test.panel.placing, None);
        // Removing another shop goes on, removing this one ends it.
        test.press(234.0, 78.0);
        test.press(266.0, 110.0);
        assert_eq!(test.panel.placing, Some((PlaceKind::Shop, ids[0])));
        test.press(266.0, 78.0);
        assert!(test.panel.placing.is_none() && test.placed().is_empty());
        // A removed shop comes back with its id.
        test.key(KeyCode::Z, true);
        test.key(KeyCode::Z, true);
        assert_eq!(test.placed(), [(ids[0], false), (ids[1], false)]);
        // Undoing the adding of the shop that waits ends it.
        test.press(234.0, 110.0);
        test.key(KeyCode::Z, true);
        assert_eq!((test.placed().len(), test.panel.placing), (1, None));
        // So does another mode.
        test.press(234.0, 78.0);
        test.press(200.0, 26.0);
        test.press(200.0, 90.0);
        assert_eq!((test.panel.mode, test.panel.placing), (Mode::Areas, None));
    }

    #[test]
    fn one_undo_order_covers_all_modes() {
        let mut test = Test::new("one-undo", &[&[10]]);
        test.press(266.0, 226.0);
        assert!(test.goals(0).is_empty());
        test.press(200.0, 26.0);
        test.press(200.0, 118.0);
        assert_eq!(test.panel.mode, Mode::Places(PlaceKind::Shop));
        test.press(150.0, 78.0);
        test.key(KeyCode::Z, true);
        assert!(test.placed().is_empty() && test.goals(0).is_empty());
        assert_eq!(test.panel.mode, Mode::Places(PlaceKind::Shop));
        // An edit of areas shows in their mode, with its selection.
        test.panel.picked = None;
        test.key(KeyCode::Z, true);
        assert_eq!(test.goals(0), ["10"]);
        assert!(test.saved() == *test.panel.edits.properties());
        assert_eq!(test.panel.mode, Mode::Areas);
        assert_eq!(test.panel.picked, Some(Mode::Areas));
        assert_eq!(test.panel.edits.selected(), [0]);
        test.press(200.0, 26.0);
        test.press(200.0, 118.0);
        // Ctrl+A selects no areas here.
        test.key(KeyCode::A, true);
        assert!(test.panel.edits.selected().is_empty());
    }

    #[test]
    fn shops_restaurants_and_items_each_have_a_mode() {
        let mut test = Test::new("split", &[]);
        let sizes = |test: &Test| {
            let places = PlaceKind::ALL.map(|kind| test.panel.edits.places(kind).len());
            (places, test.panel.edits.items().len())
        };
        let [shops, restaurants] = PlaceKind::ALL.map(Mode::Places);
        // Each one's row in the list of modes, what it adds and what the map shows.
        for (y, mode, added, shown) in [
            (118.0, shops, ([1, 0], 0), [true, false]),
            (146.0, restaurants, ([1, 1], 0), [false, true]),
            (174.0, Mode::Items, ([1, 1], 1), [false, false]),
        ] {
            test.press(200.0, 26.0);
            test.press(200.0, y);
            assert_eq!((test.panel.mode, mode.shown_places()), (mode, shown));
            test.press(150.0, 78.0);
            assert_eq!(sizes(&test), added);
            test.key(KeyCode::Escape, false);
        }
        // An undo opens the mode of what it takes back.
        test.panel.pick(Mode::Areas);
        for (mode, left) in [
            (Mode::Items, ([1, 1], 0)),
            (restaurants, ([1, 0], 0)),
            (shops, ([0, 0], 0)),
        ] {
            test.key(KeyCode::Z, true);
            assert_eq!((test.panel.mode, sizes(&test)), (mode, left));
        }
    }

    #[test]
    fn the_osm_mode_switches_the_parts_of_pois() {
        let mut test = Test::new("osm", &[&[10]]);
        test.press(200.0, 26.0);
        test.press(200.0, 230.0);
        assert_eq!(test.panel.picked, Some(Mode::Osm));
        assert!(test.panel.edits.selected().is_empty());
        // The rows are at y 64, 96 and 128.
        let mut expected = Pois::default();
        for (y, part) in [
            (78.0, (|pois| &mut pois.icons) as fn(&mut Pois) -> &mut bool),
            (110.0, |pois| &mut pois.names),
            (142.0, |pois| &mut pois.dots),
        ] {
            test.press(150.0, y);
            *part(&mut expected) = true;
            assert_eq!(test.panel.edits.pois(), expected);
            assert_eq!(pois::load(&test.panel.paths.pois), Ok(expected));
        }
        test.press(150.0, 78.0);
        expected.icons = false;
        assert_eq!(pois::load(&test.panel.paths.pois), Ok(expected));
        assert!(!test.panel.paths.areas.exists() && !test.panel.paths.places[0].exists());

        // Neither selects an area here.
        test.key(KeyCode::A, true);
        test.key(KeyCode::Escape, false);
        assert!(test.panel.edits.selected().is_empty());

        // An undo from another mode opens this one.
        test.press(200.0, 26.0);
        test.press(200.0, 90.0);
        assert_eq!(test.panel.mode, Mode::Areas);
        test.key(KeyCode::Z, true);
        assert_eq!(
            (test.panel.mode, test.panel.picked),
            (Mode::Osm, Some(Mode::Osm))
        );
        assert_eq!(test.panel.edits.pois(), Pois::ALL);
        assert_eq!(pois::load(&test.panel.paths.pois), Ok(Pois::ALL));
        test.key(KeyCode::Z, true);
        assert!(!test.panel.edits.pois().dots);
    }

    #[test]
    fn the_gameplay_mode_sets_what_every_order_pays() {
        let mut test = Test::new("gameplay", &[&[10]]);
        test.press(200.0, 26.0);
        test.press(200.0, 202.0);
        assert_eq!(test.panel.picked, Some(Mode::Gameplay));
        let saved = |test: &Test| gameplay::load(&test.panel.paths.gameplay).unwrap();
        // The rows are at y 64, 100 and 136.
        let mut expected = PayRates::default();
        for (y, rate, typed) in [
            (78.0, Rate::Base, 8),
            (114.0, Rate::PerKm, 0),
            (150.0, Rate::Min, 99999),
        ] {
            assert_eq!(test.tip(274.0, y), "", "nothing to reset");
            test.fill(120.0, y, &typed.to_string());
            *expected.get_mut(rate) = typed;
            assert_eq!(saved(&test), expected);
            let tip = format!("Reset to {} €", rate.default_euros());
            assert_eq!(test.tip(274.0, y), tip);
        }
        test.fill(120.0, 78.0, "");
        assert_eq!(saved(&test), expected, "an empty field changes nothing");
        assert!(!test.panel.paths.areas.exists() && !test.panel.paths.pois.exists());

        // A reset drops what is being typed there.
        test.press(120.0, 78.0);
        test.type_in("7");
        test.press(274.0, 78.0);
        expected.base = 5;
        assert_eq!(saved(&test), expected);

        // An undo from another mode opens this one.
        test.press(200.0, 26.0);
        test.press(200.0, 90.0);
        assert_eq!(test.panel.mode, Mode::Areas);
        test.key(KeyCode::Z, true);
        assert_eq!(test.panel.mode, Mode::Gameplay);
        expected.base = 8;
        assert_eq!(saved(&test), expected);
    }

    #[test]
    fn a_failed_save_of_a_switch_offers_retry() {
        let mut test = Test::new("osm-retry", &[]);
        test.panel.mode = Mode::Osm;
        // A folder in the file's place.
        let file = test.panel.paths.pois.clone();
        std::fs::create_dir(&file).unwrap();
        test.press(150.0, 78.0);
        assert_eq!(test.panel.saved, Some(false));
        std::fs::remove_dir(&file).unwrap();
        test.press(270.0, 694.0);
        assert_eq!(test.panel.saved, Some(true));
        assert!(pois::load(&file).unwrap().icons);
    }

    /// Mode Items with one new item, open: its rows are at y 64, 96, 128, 160 and 192, the frame of
    /// its modifiers starts at 224.
    fn with_item(name: &str) -> Test {
        let mut test = Test::new(name, &[]);
        test.panel.mode = Mode::Items;
        test.press(150.0, 78.0);
        test
    }

    #[test]
    fn a_new_item_is_named_and_edited() {
        let mut test = with_item("item");
        assert_eq!(*test.item(), Item::default());
        assert_eq!(test.typed().as_deref(), Some("New item"));
        test.type_in("Обувки");
        test.press(20.0, 600.0);
        assert_eq!(test.item().name, "Обувки");
        // At most 40 characters, and an empty name keeps the old one.
        test.fill(200.0, 110.0, &"a".repeat(50));
        assert_eq!(test.item().name.len(), 40);
        test.fill(200.0, 110.0, " ");
        assert_eq!(test.item().name.len(), 40);

        test.fill(130.0, 142.0, "1.234567");
        assert_eq!(test.item().price, 12345);
        test.fill(130.0, 142.0, "");
        assert_eq!(test.item().price, 12345);
        test.press(260.0, 174.0);
        assert!(test.item().sold);
        assert!(test.saved_items() == *test.panel.edits.items());
        test.key(KeyCode::Z, true);
        assert!(!test.item().sold);

        // Its row folds it, and the cross removes it.
        test.press(100.0, 78.0);
        test.press(130.0, 142.0);
        assert_eq!(test.typed(), None);
        let id = *test.panel.edits.items().keys().next().unwrap();
        test.press(266.0, 78.0);
        assert!(test.saved_items().is_empty());
        test.key(KeyCode::Z, true);
        assert!(test.saved_items().contains_key(&id));
    }

    #[test]
    fn modifiers_are_added_switched_and_removed() {
        let mut test = with_item("modifiers");
        let modifiers = |test: &Test| test.item().modifiers.clone();
        test.press(150.0, 246.0);
        assert_eq!(modifiers(&test), [Modifier::EarnMore(0)]);
        assert_eq!(test.typed().as_deref(), Some("0"));
        test.type_in("1.23456");
        test.key(KeyCode::Enter, false);
        assert_eq!(modifiers(&test), [Modifier::EarnMore(1234)]);

        // The second type is at y 296 in the list, from y 264 on.
        test.press(100.0, 246.0);
        assert!(test.panel.covers());
        test.press(100.0, 310.0);
        assert_eq!(modifiers(&test), [Modifier::EarnTimes(1.0)]);
        // The same type again keeps the value.
        test.fill(220.0, 246.0, "2.5.5x");
        assert_eq!(modifiers(&test), [Modifier::EarnTimes(2.55)]);
        test.press(100.0, 246.0);
        test.press(100.0, 310.0);
        for bad in ["0", ".", ""] {
            test.fill(220.0, 246.0, bad);
            assert_eq!(modifiers(&test), [Modifier::EarnTimes(2.55)], "{bad:?}");
        }
        assert!(test.saved_items() == *test.panel.edits.items());

        test.press(258.0, 246.0);
        assert!(modifiers(&test).is_empty());
        test.key(KeyCode::Z, true);
        assert_eq!(modifiers(&test), [Modifier::EarnTimes(2.55)]);
    }

    #[test]
    fn shops_and_items_fit_at_every_size() {
        for (window, w) in [
            (WINDOW, 300.0),
            (vec2(800.0, 600.0), 300.0),
            (WINDOW, 260.0),
            (vec2(480.0, 360.0), 260.0),
        ] {
            let mut test = Test::sized("shop-sizes", &[], window, w);
            let edits = &mut test.panel.edits;
            for _ in 0..11 {
                edits.edit_places(PlaceKind::Shop, |shops| {
                    let id = places::add(shops);
                    shops.get_mut(&id).unwrap().place((0.5, 0.4));
                });
                let item = Item {
                    name: "Waterproof hiking boots with warm lining".to_string(),
                    price: 99999,
                    sold: true,
                    modifiers: vec![Modifier::EarnMore(9999), Modifier::EarnTimes(99.99)],
                };
                edits.edit_items(|items| {
                    items::add(items, item);
                });
            }
            let ids: Vec<_> = test.panel.edits.items().keys().copied().collect();
            // One in the middle and the last.
            test.panel.fold(Fold::Item(ids[4]));
            test.panel.fold(Fold::Item(ids[10]));

            let content = Rect::new(test.r.x + 12.0, 0.0, w - 24.0, 0.0);
            let clip = Rect::new(test.r.x, 0.0, w, 10_000.0);
            let shop = Mode::Places(PlaceKind::Shop);
            // Shops, items with what is in them, and the buttons that add one.
            for (mode, controls) in [(shop, 11 * 2 + 1), (Mode::Items, 11 * 2 + 2 * 11 + 1)] {
                test.panel.mode = mode;
                let mut column = Column::new(content, clip, NO_INPUT, None, &noto_measure);
                test.panel.properties(&mut column, 0.0);
                assert_eq!(column.controls.len(), controls);
                for (i, (a, _)) in column.controls.iter().enumerate() {
                    // The hit area of an item's row starts 4 before it.
                    assert!(a.x >= content.x - 4.0 && a.right() <= content.right() + 0.01);
                    assert!(a.bottom() <= column.y);
                    for (b, _) in &column.controls[i + 1..] {
                        // The hit area of an item's row reaches up to its cross.
                        let near = Rect::new(a.x - 1.0, a.y - 3.9, a.w + 2.0, a.h + 7.8);
                        assert!(!a.overlaps(b), "{a:?} {b:?}");
                        assert!(a.y == b.y || !near.overlaps(b), "{a:?} {b:?}");
                    }
                }
            }
            // The types fit in their dropdown: 16 for the index, 88 after it, 33 in the button.
            let types = content.w - 16.0 - 16.0 - 88.0 - 33.0;
            for modifier in Modifier::TYPES {
                let width = noto_measure(modifier.name(), ui::BODY, Weight::Regular);
                assert!(width <= types, "{width} in {types} at {w}");
            }
            // A new item comes into view.
            test.panel.act(Action::AddItem, 0.0);
            test.show(OFF_WINDOW, false, 0.0);
            assert!(test.panel.scroll > 0.0);
        }
    }
}
