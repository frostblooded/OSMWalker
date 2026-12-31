//! What is selected in the editor and every edit of the data, tested without a window: several areas
//! are edited at once, and each edit can be undone, those of shops, items and POIs in the same
//! order as those of areas. `editor.rs` draws it.

use std::mem::{Discriminant, discriminant};

use osm_walker::areas::AREAS;
use osm_walker::conditions::{AreaProperties, Condition};
use osm_walker::gameplay::{PayRates, Rate};
use osm_walker::items::{self, Item, ItemId, Items};
use osm_walker::places::{PlaceKind, Places};
use osm_walker::pois::Pois;

/// Up to this many different values of a row all show; of more, the first `MANY_VALUES - 1`.
const MANY_VALUES: usize = 5;

/// What an undo brings back.
#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    properties: AreaProperties,
    /// In the order of `PlaceKind::ALL`.
    places: [Places; 2],
    items: Items,
    pois: Pois,
    rates: PayRates,
    /// Top areas, in the order they were selected.
    selected: Vec<usize>,
    /// The selected area that a merge goes into.
    into: Option<usize>,
    /// Whether `into` starts at the largest area instead of the first.
    largest: bool,
}

/// The type of a condition and its turn among those of its type in the area's list. Conditions of
/// the same kind are one row.
pub type Kind = (Discriminant<Condition>, usize);

/// One condition of the selected areas, edited in all of them together.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: Kind,
    /// Every value and the areas that have it: the most frequent first, then the lowest.
    pub values: Vec<(Condition, Vec<usize>)>,
    /// The selected areas without it.
    pub missing: Vec<usize>,
}

/// A number that every area has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Number {
    Price,
    Multiplier,
}

impl Number {
    pub const ALL: [Number; 2] = [Number::Price, Number::Multiplier];

    /// What an area has when nothing is set.
    pub fn default(self) -> &'static str {
        match self {
            Number::Price => "0",
            Number::Multiplier => "1",
        }
    }
}

/// A line under a row.
#[derive(Debug, PartialEq)]
pub enum Line<'a> {
    /// The text and the areas it counts.
    Areas(String, &'a [usize]),
    /// This many values don't show.
    More(usize),
}

impl Row {
    /// Its value in every area that has it; None when they differ.
    pub fn value(&self) -> Option<Condition> {
        match self.values[..] {
            [(value, _)] => Some(value),
            _ => None,
        }
    }

    /// How many areas have it.
    pub fn count(&self) -> usize {
        self.values.iter().map(|(_, areas)| areas.len()).sum()
    }

    /// Whether the selected areas are not all the same in it.
    fn differs(&self) -> bool {
        self.values.len() > 1 || !self.missing.is_empty()
    }

    /// The lines that say which areas have what. They never name what is listed.
    pub fn lines(&self, unfolded: bool) -> Vec<Line<'_>> {
        if !self.differs() {
            return Vec::new();
        }
        let mut lines = value_lines(&self.values, unfolded, |value| value.value());
        if !self.missing.is_empty() {
            let one = self.missing.len() == 1;
            let lack = if one { "doesn't" } else { "don't" };
            let text = format!("{} {lack} have it", objects(self.missing.len()));
            lines.push(Line::Areas(text, &self.missing));
        }
        lines
    }
}

/// A line for each of `values`, or for the first ones; `text` is how a value shows.
fn value_lines<T>(
    values: &[(T, Vec<usize>)],
    unfolded: bool,
    text: impl Fn(&T) -> String,
) -> Vec<Line<'_>> {
    let shown = if unfolded || values.len() <= MANY_VALUES {
        values.len()
    } else {
        MANY_VALUES - 1
    };
    let mut lines = Vec::new();
    for (value, areas) in &values[..shown] {
        let has = if areas.len() == 1 { "has" } else { "have" };
        let text = format!("{} {has} value \"{}\"", objects(areas.len()), text(value));
        lines.push(Line::Areas(text, areas));
    }
    if shown < values.len() {
        lines.push(Line::More(values.len() - shown));
    }
    lines
}

/// "1 object" or "3 objects".
pub fn objects(count: usize) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} object{s}")
}

/// The data, the selection and what they were before every edit.
#[derive(Default)]
pub struct AreaEdits {
    state: State,
    undo: Vec<State>,
    /// Of the selection, like `all`: worked out again only when something changes.
    rows: Vec<Row>,
    /// In the order of `Number::ALL`, each like `Row::values`.
    numbers: [Vec<(String, Vec<usize>)>; 2],
    all: bool,
}

impl AreaEdits {
    pub fn new(
        properties: AreaProperties,
        places: [Places; 2],
        items: Items,
        pois: Pois,
        rates: PayRates,
    ) -> Self {
        let mut edits = AreaEdits::default();
        edits.state.properties = properties;
        edits.state.places = places;
        edits.state.items = items;
        edits.state.pois = pois;
        edits.state.rates = rates;
        edits
    }

    pub fn places(&self, kind: PlaceKind) -> &Places {
        &self.state.places[kind as usize]
    }

    pub fn items(&self) -> &Items {
        &self.state.items
    }

    pub fn pois(&self) -> Pois {
        self.state.pois
    }

    pub fn edit_places(&mut self, kind: PlaceKind, change: impl FnOnce(&mut Places)) -> bool {
        self.edit(|state| change(&mut state.places[kind as usize]))
    }

    pub fn edit_items(&mut self, change: impl FnOnce(&mut Items)) -> bool {
        self.edit(|state| change(&mut state.items))
    }

    pub fn edit_item(&mut self, id: ItemId, change: impl FnOnce(&mut Item)) -> bool {
        self.edit_items(|items| {
            items.get_mut(&id).map(change);
        })
    }

    pub fn set_pois(&mut self, pois: Pois) -> bool {
        self.edit(|state| state.pois = pois)
    }

    pub fn rates(&self) -> PayRates {
        self.state.rates
    }

    pub fn set_rate(&mut self, rate: Rate, euros: u64) -> bool {
        self.edit(|state| *state.rates.get_mut(rate) = euros)
    }

    pub fn properties(&self) -> &AreaProperties {
        &self.state.properties
    }

    pub fn selected(&self) -> &[usize] {
        &self.state.selected
    }

    /// The selected area when it is the only one.
    pub fn one(&self) -> Option<usize> {
        match self.state.selected[..] {
            [area] => Some(area),
            _ => None,
        }
    }

    /// The selected area that a merge goes into.
    pub fn target(&self) -> Option<usize> {
        self.state.into
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The number of every selected area; None when they differ.
    pub fn number(&self, number: Number) -> Option<&str> {
        match &self.numbers[number as usize][..] {
            [(value, _)] => Some(value),
            _ => None,
        }
    }

    /// The lines that say which areas have which number, when they differ.
    pub fn number_lines(&self, number: Number, unfolded: bool) -> Vec<Line<'_>> {
        match &self.numbers[number as usize][..] {
            [] | [_] => Vec::new(),
            values => value_lines(values, unfolded, String::clone),
        }
    }

    /// Whether the number of any selected area is set.
    pub fn is_set(&self, number: Number) -> bool {
        let mut values = self.numbers[number as usize].iter();
        values.any(|(value, _)| value != number.default())
    }

    /// Whether the selected areas don't all have the same properties, their names aside.
    pub fn differ(&self) -> bool {
        self.rows.iter().any(Row::differs) || self.numbers.iter().any(|values| values.len() > 1)
    }

    /// Whether every area is selected.
    pub fn is_all(&self) -> bool {
        self.all
    }

    /// The fewest and the most conditions a selected area has.
    pub fn sizes(&self) -> (usize, usize) {
        let selected = self.selected().iter();
        let sizes = selected.map(|&a| self.properties().get(a).conditions.len());
        let (min, max) = (sizes.clone().min(), sizes.max());
        (min.unwrap_or(0), max.unwrap_or(0))
    }

    /// How many of the selected areas have others merged into them.
    pub fn merged(&self) -> usize {
        let has_children = |&&area: &&usize| !self.properties().get(area).children.is_empty();
        self.selected().iter().filter(has_children).count()
    }

    /// The top areas that lie fully in the box between the corners `min` and `max`.
    pub fn inside(&self, min: (f64, f64), max: (f64, f64)) -> Vec<usize> {
        let fits = |&area: &usize| {
            let a = &AREAS[area];
            a.min.0 >= min.0 && a.min.1 >= min.1 && a.max.0 <= max.0 && a.max.1 <= max.1
        };
        let mut tops = self.properties().tops();
        tops.retain(|&top| self.properties().members(top).iter().all(fits));
        tops
    }

    /// Selects only this area, or nothing.
    pub fn select(&mut self, area: Option<usize>) {
        self.state.selected = area.into_iter().collect();
        self.state.into = None;
        self.state.largest = false;
        self.refresh();
    }

    /// Takes the area into the selection or out of it.
    pub fn toggle(&mut self, area: usize) {
        let selected = &mut self.state.selected;
        if selected.is_empty() {
            self.state.largest = false;
        }
        match selected.iter().position(|&a| a == area) {
            Some(at) => drop(selected.remove(at)),
            None => selected.push(area),
        }
        self.refresh();
    }

    /// Adds the areas to the selection.
    pub fn add(&mut self, areas: &[usize]) {
        let selected = &mut self.state.selected;
        if selected.is_empty() {
            self.state.largest = true;
        }
        for &area in areas {
            if !selected.contains(&area) {
                selected.push(area);
            }
        }
        self.refresh();
    }

    pub fn select_all(&mut self) {
        self.select(None);
        self.add(&self.properties().tops());
    }

    /// Selects only these of the selected areas.
    pub fn narrow(&mut self, areas: &[usize]) {
        self.state.selected.retain(|area| areas.contains(area));
        self.refresh();
    }

    pub fn merge_into(&mut self, area: usize) {
        self.state.into = Some(area);
        self.refresh();
    }

    /// Runs `change` as one step to undo. Returns false when it changed no data.
    fn edit(&mut self, change: impl FnOnce(&mut State)) -> bool {
        let before = self.state.clone();
        change(&mut self.state);
        let data = |state: &State| {
            (
                state.properties.clone(),
                state.places.clone(),
                state.items.clone(),
                state.pois,
                state.rates,
            )
        };
        if data(&self.state) == data(&before) {
            self.state = before;
            return false;
        }
        self.undo.push(before);
        self.refresh();
        true
    }

    /// Takes the last edit back, with the selection it had. Returns false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some(before) = self.undo.pop() else {
            return false;
        };
        self.state = before;
        self.refresh();
        true
    }

    pub fn rename(&mut self, area: usize, name: &str) -> bool {
        self.edit(|state| state.properties.set_name(area, name))
    }

    /// Gives every selected area the typed number, if it can be one.
    pub fn set_number(&mut self, number: Number, text: &str) -> bool {
        self.edit(|state| {
            for &area in &state.selected {
                match number {
                    Number::Price => {
                        let price = text.parse().ok();
                        price.map(|price| state.properties.set_price(area, price))
                    }
                    Number::Multiplier => items::parse_multiplier(text)
                        .map(|by| state.properties.set_multiplier(area, by)),
                };
            }
        })
    }

    /// Gives the row this value in every area that has it.
    pub fn set_value(&mut self, row: usize, value: Condition) -> bool {
        let row = self.rows[row].clone();
        self.edit(|state| state.change_row(&row, |conditions, at| conditions[at] = value))
    }

    /// Takes the row out of every area that has it.
    pub fn remove(&mut self, row: usize) -> bool {
        let row = self.rows[row].clone();
        self.edit(|state| {
            state.change_row(&row, |conditions, at| {
                conditions.remove(at);
            })
        })
    }

    /// Gives the areas that lack a row the first such row, or else every area a new one. Returns
    /// the row to type in. Something must be selected.
    pub fn add_element(&mut self) -> usize {
        let uneven = self.rows.iter().find(|row| !row.missing.is_empty());
        let (new, areas) = match uneven {
            Some(row) => (row.values[0].0.initial(), row.missing.clone()),
            None => (Condition::default(), self.selected().to_vec()),
        };
        self.edit(|state| {
            for &area in &areas {
                let mut conditions = state.properties.get(area).conditions.clone();
                conditions.push(new);
                state.properties.set_conditions(area, conditions);
            }
        });
        let conditions = &self.properties().get(areas[0]).conditions;
        let added = kind(conditions, conditions.len() - 1);
        let at = self.rows.iter().position(|row| row.kind == added);
        at.expect("the row was added")
    }

    /// Merges the selected areas into one and selects it.
    pub fn merge(&mut self) -> bool {
        self.edit(|state| {
            let Some(into) = state.into else { return };
            state.selected.retain(|&area| area != into);
            state.properties.merge(into, &state.selected);
            state.selected = vec![into];
        })
    }

    /// Takes every merged area in the selection apart and selects the parts.
    pub fn split_all(&mut self) -> bool {
        self.edit(|state| {
            let mut parts = Vec::new();
            for &area in &state.selected {
                parts.extend(state.properties.members(area));
            }
            for &part in &parts {
                state.properties.split(part);
            }
            state.selected = parts;
        })
    }

    /// Makes the child an area of its own; what is selected stays.
    pub fn split_off(&mut self, child: usize) -> bool {
        self.edit(|state| state.properties.split(child))
    }

    /// Works out again what follows from the state.
    fn refresh(&mut self) {
        let state = &mut self.state;
        let selected = &state.selected;
        if !state.into.is_some_and(|into| selected.contains(&into)) {
            let members = |area| state.properties.members(area).into_iter();
            let size = |area| members(area).map(|a| AREAS[a].size()).sum::<f64>();
            state.into = if state.largest {
                let sizes = selected.iter().map(|&area| (size(area), area));
                sizes.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, a)| a)
            } else {
                selected.first().copied()
            };
        }
        self.all = !selected.is_empty() && selected.len() == state.properties.tops().len();
        self.rows = rows(state);
        let area = |&area: &usize| (state.properties.get(area), area);
        let selected = state.selected.iter().map(area);
        self.numbers = [
            numbers(selected.clone().map(|(p, area)| (p.price, area))),
            numbers(selected.map(|(p, area)| (p.multiplier, area))),
        ];
    }
}

impl State {
    /// Runs `change` on the conditions of every area that has the row, with its place in them.
    fn change_row(&mut self, row: &Row, change: impl Fn(&mut Vec<Condition>, usize)) {
        for &area in row.values.iter().flat_map(|(_, areas)| areas) {
            let mut conditions = self.properties.get(area).conditions.clone();
            let at = (0..conditions.len()).find(|&at| kind(&conditions, at) == row.kind);
            change(&mut conditions, at.expect("the area has the row"));
            self.properties.set_conditions(area, conditions);
        }
    }
}

fn kind(conditions: &[Condition], at: usize) -> Kind {
    let kind = discriminant(&conditions[at]);
    let same = |c: &&Condition| discriminant(*c) == kind;
    (kind, conditions[..at].iter().filter(same).count())
}

/// The rows of the selected areas: those of the area merged into first, then those only others
/// have, in the order they were selected.
fn rows(state: &State) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let others = state.selected.iter().copied();
    let others = others.filter(|&area| Some(area) != state.into);
    for area in state.into.into_iter().chain(others) {
        let conditions = &state.properties.get(area).conditions;
        for (at, &value) in conditions.iter().enumerate() {
            let kind = kind(conditions, at);
            let row = rows.iter().position(|row| row.kind == kind);
            let row = row.unwrap_or_else(|| {
                let (values, missing) = (Vec::new(), Vec::new());
                rows.push(Row {
                    kind,
                    values,
                    missing,
                });
                rows.len() - 1
            });
            let values = &mut rows[row].values;
            match values.iter_mut().find(|(v, _)| *v == value) {
                Some((_, areas)) => areas.push(area),
                None => values.push((value, vec![area])),
            }
        }
    }
    for row in &mut rows {
        let has = |area: &usize| row.values.iter().any(|(_, areas)| areas.contains(area));
        let selected = state.selected.iter().copied();
        row.missing = selected.filter(|area| !has(area)).collect();
        let order = |(value, areas): &(Condition, Vec<usize>)| (usize::MAX - areas.len(), *value);
        row.values.sort_by_key(order);
    }
    rows
}

/// The different values and the areas that have them, ordered like `Row::values`.
fn numbers<T: PartialOrd + ToString>(
    all: impl Iterator<Item = (T, usize)>,
) -> Vec<(String, Vec<usize>)> {
    let mut values: Vec<(T, Vec<usize>)> = Vec::new();
    for (value, area) in all {
        match values.iter_mut().find(|(v, _)| *v == value) {
            Some((_, areas)) => areas.push(area),
            None => values.push((value, vec![area])),
        }
    }
    values.sort_by(|(a, with_a), (b, with_b)| {
        let most = with_b.len().cmp(&with_a.len());
        most.then(a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
    });
    let text = |(value, areas): (T, Vec<usize>)| (value.to_string(), areas);
    values.into_iter().map(text).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use Condition::GoalsCompleted;

    /// Areas `0..` with these goals as their conditions, all selected in that order.
    pub fn selected(goals: &[&[u64]]) -> AreaEdits {
        let mut properties = AreaProperties::default();
        for (area, goals) in goals.iter().enumerate() {
            let conditions = goals.iter().map(|&g| GoalsCompleted(g)).collect();
            properties.set_conditions(area, conditions);
        }
        let mut edits = AreaEdits::new(
            properties,
            Default::default(),
            Items::new(),
            Pois::default(),
            PayRates::default(),
        );
        (0..goals.len()).for_each(|area| edits.toggle(area));
        edits
    }

    fn goals(edits: &AreaEdits, area: usize) -> Vec<u64> {
        let conditions = edits.properties().get(area).conditions.iter();
        conditions.map(|&GoalsCompleted(goals)| goals).collect()
    }

    fn lines(row: &Row, unfolded: bool) -> Vec<String> {
        let lines = row.lines(unfolded).into_iter();
        let text = |line| match line {
            Line::Areas(text, _) => text,
            Line::More(more) => format!("+{more}"),
        };
        lines.map(text).collect()
    }

    #[test]
    fn a_row_is_the_same_turn_in_every_area() {
        let edits = selected(&[&[5, 7], &[5, 9]]);
        let rows = edits.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].value(), Some(GoalsCompleted(5)));
        assert_eq!(rows[0].lines(false), [], "equal everywhere");
        assert_eq!(rows[1].value(), None);
        assert_eq!(
            lines(&rows[1], false),
            [
                "1 object has value \"7\"".to_string(),
                "1 object has value \"9\"".to_string(),
            ]
        );
        assert!(edits.differ());
        assert_eq!(edits.sizes(), (2, 2));
        assert_eq!(selected(&[]).rows(), []);
        assert_eq!(selected(&[&[]]).rows(), []);
        assert!(!selected(&[&[5], &[5]]).differ());
    }

    #[test]
    fn areas_without_a_row_are_its_last_line() {
        let edits = selected(&[&[5], &[], &[5], &[]]);
        let row = &edits.rows()[0];
        assert_eq!(row.value(), Some(GoalsCompleted(5)));
        assert_eq!(row.count(), 2);
        assert_eq!(row.missing, [1, 3]);
        let expected = ["2 objects have value \"5\"", "2 objects don't have it"];
        assert_eq!(lines(row, false), expected);
        assert_eq!(edits.sizes(), (0, 1));

        let both = selected(&[&[20], &[10], &[], &[10]]);
        let expected = [
            "2 objects have value \"10\"",
            "1 object has value \"20\"",
            "1 object doesn't have it",
        ];
        assert_eq!(lines(&both.rows()[0], false), expected);
    }

    #[test]
    fn the_most_frequent_value_is_first_then_the_lowest() {
        let edits = selected(&[&[30], &[4], &[20], &[4], &[100]]);
        let values = edits.rows()[0].values.iter();
        let values: Vec<_> = values.map(|(v, areas)| (v.value(), areas.len())).collect();
        let expected = [("4", 2), ("20", 1), ("30", 1), ("100", 1)];
        assert_eq!(values, expected.map(|(v, n)| (v.to_string(), n)));
    }

    #[test]
    fn six_values_fold_and_the_missing_line_stays() {
        let five = selected(&[&[1], &[2], &[3], &[4], &[5]]);
        assert_eq!(lines(&five.rows()[0], false).len(), 5);

        let six = selected(&[&[1], &[2], &[3], &[4], &[5], &[6], &[]]);
        let folded = lines(&six.rows()[0], false);
        assert_eq!(folded.len(), 6);
        assert_eq!(folded[4..], ["+2", "1 object doesn't have it"]);
        let unfolded = lines(&six.rows()[0], true);
        assert_eq!(unfolded.len(), 7);
        assert_eq!(unfolded[5], "1 object has value \"6\"");
    }

    #[test]
    fn numbers_are_set_in_all_and_say_where_they_differ() {
        let mut edits = selected(&[&[] as &[u64]; 7]);
        for (area, price) in [100, 20, 100, 3, 4, 5, 6].into_iter().enumerate() {
            edits.state.properties.set_price(area, price);
        }
        edits.refresh();
        let texts = |edits: &AreaEdits, unfolded| -> Vec<String> {
            let lines = edits.number_lines(Number::Price, unfolded).into_iter();
            let text = |line| match line {
                Line::Areas(text, _) => text,
                Line::More(more) => format!("+{more}"),
            };
            lines.map(text).collect()
        };
        let folded = [
            "2 objects have value \"100\"",
            "1 object has value \"3\"",
            "1 object has value \"4\"",
            "1 object has value \"5\"",
            "+2",
        ];
        assert_eq!(texts(&edits, false), folded);
        assert_eq!(texts(&edits, true)[5], "1 object has value \"20\"");
        assert_eq!(edits.number(Number::Price), None);
        assert!(edits.is_set(Number::Price) && edits.differ());
        assert_eq!(edits.number(Number::Multiplier), Some("1"));
        assert!(!edits.is_set(Number::Multiplier));

        assert!(!edits.set_number(Number::Price, ""));
        assert!(!edits.set_number(Number::Multiplier, "0"));
        assert!(edits.set_number(Number::Price, "250"));
        assert!(edits.set_number(Number::Multiplier, "1.5"));
        assert_eq!(edits.number(Number::Price), Some("250"));
        assert_eq!(edits.number(Number::Multiplier), Some("1.5"));
        assert!(!edits.differ() && texts(&edits, true).is_empty());
        assert_eq!(edits.properties().get(6).price, 250);
        assert!(edits.undo() && edits.undo(), "one step for all areas");
        assert_eq!(texts(&edits, false), folded);
    }

    #[test]
    fn rows_follow_the_area_merged_into() {
        let mut edits = selected(&[&[1], &[1, 2, 3]]);
        assert_eq!(edits.rows()[2].missing, [0]);
        edits.merge_into(1);
        assert_eq!(edits.rows().len(), 3);
        assert_eq!(edits.rows()[0].values[0].1, [1, 0]);
    }

    #[test]
    fn a_value_goes_to_every_area_that_has_the_row() {
        let mut edits = selected(&[&[5], &[6, 7], &[]]);
        assert!(edits.set_value(0, GoalsCompleted(10)));
        assert_eq!(goals(&edits, 0), [10]);
        assert_eq!(goals(&edits, 1), [10, 7]);
        assert!(goals(&edits, 2).is_empty());
    }

    #[test]
    fn an_added_element_fills_the_gaps_first() {
        let mut edits = selected(&[&[5], &[], &[5, 8]]);
        assert_eq!(edits.add_element(), 0, "the row that area 1 lacks");
        assert_eq!(goals(&edits, 0), [5]);
        assert_eq!(goals(&edits, 1), [0]);
        assert_eq!(edits.add_element(), 1);
        assert_eq!(goals(&edits, 0), [5, 0]);
        assert_eq!(goals(&edits, 1), [0, 0]);
        assert_eq!(goals(&edits, 2), [5, 8]);
        assert_eq!(edits.add_element(), 2, "no gaps: a new one for all");
        assert_eq!(edits.sizes(), (3, 3));
        assert_eq!(edits.rows()[2].value(), Some(GoalsCompleted(0)));
    }

    #[test]
    fn a_removed_row_leaves_the_others() {
        let mut edits = selected(&[&[1, 2, 3], &[4], &[]]);
        assert!(edits.remove(0));
        assert_eq!(goals(&edits, 0), [2, 3]);
        assert!(goals(&edits, 1).is_empty());
        assert!(edits.remove(1));
        assert_eq!(goals(&edits, 0), [2]);
    }

    #[test]
    fn merging_goes_into_the_first_or_the_largest() {
        let largest = |areas: &[usize]| {
            let by_size = |&&a: &&usize, &&b: &&usize| AREAS[a].size().total_cmp(&AREAS[b].size());
            areas.iter().max_by(by_size).copied()
        };
        let mut edits = AreaEdits::default();
        for area in [7, 3, 5] {
            edits.toggle(area);
        }
        assert_eq!(edits.target(), Some(7));
        edits.merge_into(5);
        edits.toggle(7);
        assert_eq!(edits.target(), Some(5), "the choice stays");
        edits.toggle(5);
        assert_eq!(edits.target(), Some(3), "the first again");

        edits.select(None);
        assert_eq!(edits.target(), None);
        edits.add(&[1, 2, 3, 4]);
        let first = edits.target().unwrap();
        assert_eq!(Some(first), largest(&[1, 2, 3, 4]));
        edits.toggle(first);
        assert_eq!(
            edits.target(),
            largest(edits.selected()),
            "the next largest"
        );

        edits.select(Some(9));
        edits.add(&[1, 2, 3, 4]);
        assert_eq!(
            edits.target(),
            Some(9),
            "something was selected before the box"
        );
        edits.select_all();
        assert!(edits.is_all());
        assert_eq!(edits.target(), largest(edits.selected()));
        edits.narrow(&[4, 2]);
        assert_eq!(edits.selected(), [2, 4]);
        assert!(!edits.is_all());
    }

    #[test]
    fn a_merge_takes_children_along_and_a_split_brings_all_back() {
        let mut edits = selected(&[&[1], &[2], &[3], &[4]]);
        edits.select(None);
        for area in [0, 1, 2] {
            edits.toggle(area);
        }
        assert!(edits.merge());
        assert_eq!(edits.selected(), [0]);
        assert_eq!(edits.one(), Some(0));
        assert_eq!(edits.merged(), 1);
        edits.toggle(3);
        edits.merge_into(3);
        assert!(edits.merge());
        assert_eq!(edits.properties().get(3).children, [0, 1, 2]);
        assert_eq!(edits.selected(), [3]);

        assert!(edits.split_off(1));
        assert_eq!(edits.selected(), [3], "the parent stays selected");
        assert_eq!(edits.properties().get(3).children, [0, 2]);
        edits.toggle(1);
        assert_eq!((edits.selected().len(), edits.merged()), (2, 1));
        assert!(edits.split_all());
        assert_eq!(edits.selected(), [3, 0, 2, 1]);
        assert_eq!(edits.merged(), 0);
        for area in 0..4 {
            assert_eq!(goals(&edits, area), [area as u64 + 1]);
        }
    }

    #[test]
    fn a_box_takes_the_areas_fully_inside() {
        let area = &AREAS[4];
        let edits = AreaEdits::default();
        assert!(edits.inside(area.min, area.max).contains(&4));
        let less = (area.max.0 - 1e-9, area.max.1);
        assert!(!edits.inside(area.min, less).contains(&4));
        assert_eq!(edits.inside((0.0, 0.0), (1.0, 1.0)).len(), AREAS.len());

        let far = (0..AREAS.len()).find(|&a| AREAS[a].min.0 > area.max.0);
        let mut merged = AreaProperties::default();
        merged.merge(4, &[far.unwrap()]);
        let edits = AreaEdits::new(
            merged,
            Default::default(),
            Items::new(),
            Pois::default(),
            PayRates::default(),
        );
        assert!(!edits.inside(area.min, area.max).contains(&4));
    }

    #[test]
    fn undo_brings_back_the_data_and_the_selection() {
        let mut edits = selected(&[&[1], &[2], &[]]);
        edits.merge_into(1);
        let start = edits.state.clone();
        edits.add_element();
        let added = edits.state.clone();
        edits.set_value(0, GoalsCompleted(9));
        edits.merge();
        edits.rename(1, "Име");
        assert_eq!(edits.properties().name(1), "Име");
        edits.select(Some(8));

        assert!(edits.undo(), "the name");
        assert_eq!(edits.selected(), [1]);
        assert!(edits.undo(), "the merge");
        assert_eq!(edits.selected(), [0, 1, 2]);
        assert_eq!(edits.target(), Some(1));
        assert!(edits.undo(), "the value");
        assert_eq!(edits.state, added);
        assert!(edits.undo(), "the element");
        assert_eq!(edits.state, start);
        assert_eq!(edits.rows(), rows(&edits.state));
        assert!(!edits.undo());
        assert_eq!(edits.state, start);
    }

    #[test]
    fn an_edit_that_changes_nothing_is_no_step() {
        let mut edits = selected(&[&[5]]);
        assert!(!edits.set_value(0, GoalsCompleted(5)));
        assert!(!edits.rename(0, &AREAS[0].name));
        assert!(!edits.rename(0, "  "));
        assert!(!edits.merge(), "with itself alone");
        assert_eq!(edits.selected(), [0]);
        assert!(!edits.split_all());
        assert!(!edits.undo());
    }
}
