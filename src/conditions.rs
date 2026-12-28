//! What the editor (`cargo run editor`) decides about the areas of `areas::AREAS`: their names,
//! which are merged into one, and the conditions that open them for the player. `Locks` tells his
//! start, goal picks and routes what is still closed. An area without a condition is open from the start.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::areas::{AREAS, Area, index_of};
use crate::cell::NodeId;
use crate::data_file;
use crate::graph::{closest_point, distance_m, node_world};

/// What must be true for an area to open. A new type is a variant here plus its arms below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Condition {
    /// The player has reached at least this many goals.
    GoalsCompleted(u64),
}

/// What is set for one area. While it is merged into another, its name and conditions are only
/// kept, for when it is split off.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    /// Shown in place of the built-in name.
    pub name: Option<String>,
    /// The area opens when all of them are met.
    pub conditions: Vec<Condition>,
    /// The areas merged into this one (indices into `AREAS`): with it they are one area everywhere,
    /// with its name and conditions. They have no children themselves.
    pub children: Vec<usize>,
}

/// The properties of all areas. Every area is an index into `AREAS`, which a merge or a split never
/// changes; a merged area is the index of its parent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaProperties(
    /// Only the areas with something set.
    BTreeMap<usize, Properties>,
);

impl AreaProperties {
    /// The area's own properties, also while it is a child.
    pub fn get(&self, area: usize) -> &Properties {
        static NOTHING: Properties = Properties {
            name: None,
            conditions: Vec::new(),
            children: Vec::new(),
        };
        self.0.get(&area).unwrap_or(&NOTHING)
    }

    fn change(&mut self, area: usize, change: impl FnOnce(&mut Properties)) {
        let properties = self.0.entry(area).or_default();
        change(properties);
        if *properties == Properties::default() {
            self.0.remove(&area);
        }
    }

    /// The area's own name as shown; a child is shown by its `top`'s.
    pub fn name(&self, area: usize) -> &str {
        let name = self.get(area).name.as_ref();
        name.unwrap_or(&AREAS[area].name)
    }

    /// Renames the area; an empty name gives it the built-in one back.
    pub fn set_name(&mut self, area: usize, name: &str) {
        let name = name.trim();
        let new = !name.is_empty() && name != AREAS[area].name;
        self.change(area, |p| p.name = new.then(|| name.to_string()));
    }

    pub fn set_conditions(&mut self, area: usize, conditions: Vec<Condition>) {
        self.change(area, |p| p.conditions = conditions);
    }

    /// The area that `area` is merged into.
    pub fn parent(&self, area: usize) -> Option<usize> {
        let mut merged = self.0.iter();
        let (&parent, _) = merged.find(|(_, p)| p.children.contains(&area))?;
        Some(parent)
    }

    /// The area that stands for `area` on the map and in the game: its parent, or itself.
    pub fn top(&self, area: usize) -> usize {
        self.parent(area).unwrap_or(area)
    }

    /// Every area that is not merged into another, in the order of `AREAS`.
    pub fn tops(&self) -> Vec<usize> {
        let children: HashSet<&usize> = self.0.values().flat_map(|p| &p.children).collect();
        let all = 0..AREAS.len();
        all.filter(|area| !children.contains(area)).collect()
    }

    /// The areas that `top` is made of: itself, then its children.
    pub fn members(&self, top: usize) -> Vec<usize> {
        let mut members = vec![top];
        members.extend(&self.get(top).children);
        members
    }

    /// The top area at `world`; None outside Sofia municipality.
    pub fn area_at(&self, world: (f64, f64)) -> Option<usize> {
        let area = AREAS.iter().position(|area| area.contains(world))?;
        Some(self.top(area))
    }

    /// Whether top area `area` is closed to a player who has reached `goals` goals.
    pub fn is_closed(&self, area: usize, goals: u64) -> bool {
        !self.get(area).conditions.iter().all(|c| c.is_met(goals))
    }

    /// Merges `others` and what was merged into them into `into`, after the children it has. All
    /// must be different top areas.
    pub fn merge(&mut self, into: usize, others: &[usize]) {
        assert_eq!(self.parent(into), None, "{into} is merged itself");
        for &other in others {
            let free = other != into && self.parent(other).is_none();
            assert!(free, "{other} is merged already");
            let members = self.members(other);
            self.change(other, |p| p.children.clear());
            self.change(into, |p| p.children.extend(members));
        }
    }

    /// Takes `child` off the area it is merged into; the other children stay there.
    pub fn split(&mut self, child: usize) {
        if let Some(parent) = self.parent(child) {
            self.change(parent, |p| p.children.retain(|&c| c != child));
        }
    }
}

/// `OSM_WALKER_CONDITIONS` names another file, for tests and screenshots.
pub fn path() -> PathBuf {
    data_file::path("OSM_WALKER_CONDITIONS", "areas/properties.json")
}

/// What a new condition starts as.
impl Default for Condition {
    fn default() -> Self {
        Condition::GoalsCompleted(0)
    }
}

impl Condition {
    /// A new condition of the same type.
    pub fn initial(self) -> Self {
        match self {
            Condition::GoalsCompleted(_) => Condition::GoalsCompleted(0),
        }
    }

    /// The same type of condition with a typed value; None when it can't have it.
    pub fn with_value(self, text: &str) -> Option<Self> {
        match self {
            Condition::GoalsCompleted(_) => text.parse().ok().map(Condition::GoalsCompleted),
        }
    }

    /// What it is about, as the player reads it.
    pub fn name(self) -> &'static str {
        match self {
            Condition::GoalsCompleted(_) => "Goals completed",
        }
    }

    pub fn value(self) -> String {
        match self {
            Condition::GoalsCompleted(goals) => goals.to_string(),
        }
    }

    pub fn is_met(self, goals: u64) -> bool {
        match self {
            Condition::GoalsCompleted(needed) => goals >= needed,
        }
    }

    fn to_json(self) -> Value {
        match self {
            Condition::GoalsCompleted(goals) => {
                json!({ "type": "goals_completed", "goals": goals })
            }
        }
    }

    fn from_json(json: &Value) -> Option<Self> {
        match json["type"].as_str()? {
            "goals_completed" => Some(Condition::GoalsCompleted(json["goals"].as_u64()?)),
            _ => None,
        }
    }
}

pub fn load(path: &Path) -> Result<AreaProperties, String> {
    let file = data_file::load(path)?;
    let mut all = AreaProperties::default();
    for (key, json) in &file {
        read(&mut all, key, json).ok_or_else(|| format!("bad properties for {key}: {json}"))?;
    }
    let mut merged = HashSet::new();
    for (&area, properties) in &all.0 {
        for &child in &properties.children {
            // An area that is its own child has children too.
            if !all.get(child).children.is_empty() || !merged.insert(child) {
                let [child, area] = [child, area].map(|i| &AREAS[i].key);
                return Err(format!("{child} can't be merged into {area}"));
            }
        }
    }
    Ok(all)
}

/// None for anything this version does not know, which the next save would drop.
fn read(all: &mut AreaProperties, key: &str, json: &Value) -> Option<()> {
    let area = index_of(key)?;
    for (property, value) in json.as_object()? {
        match property.as_str() {
            "name" => all.set_name(area, value.as_str()?),
            "conditions" => {
                let list = value.as_array()?.iter().map(Condition::from_json);
                all.set_conditions(area, list.collect::<Option<_>>()?);
            }
            "children" => {
                let keys = value.as_array()?.iter();
                let children = keys.map(|key| index_of(key.as_str()?));
                let children = children.collect::<Option<_>>()?;
                all.change(area, |p| p.children = children);
            }
            _ => return None,
        }
    }
    Some(())
}

pub fn save(path: &Path, properties: &AreaProperties) -> std::io::Result<()> {
    let key = |&area: &usize| AREAS[area].key.as_str();
    let json = properties
        .0
        .iter()
        .map(|(area, properties)| {
            let list: Vec<Value> = properties.conditions.iter().map(|c| c.to_json()).collect();
            let mut json = json!({ "conditions": list });
            if let Some(name) = &properties.name {
                json["name"] = name.as_str().into();
            }
            if !properties.children.is_empty() {
                json["children"] = properties.children.iter().map(key).collect();
            }
            (key(area), json)
        })
        .collect();
    data_file::save(path, &json)
}

/// What is closed to the player, and how many goals he has reached.
#[derive(Debug, Default)]
pub struct Locks {
    properties: AreaProperties,
    /// Every area of `AREAS` in a top area with a condition, with the index of that top area.
    locked: Vec<(&'static Area, usize)>,
    goals: Cell<u64>,
    /// Which locked top area a node is in; asked many times per route search.
    nodes: RefCell<HashMap<NodeId, Option<usize>>>,
}

impl Locks {
    pub fn new(properties: &AreaProperties, goals: u64) -> Self {
        let mut tops = properties.tops();
        tops.retain(|&top| !properties.get(top).conditions.is_empty());
        let members = |&top: &usize| {
            let members = properties.members(top).into_iter();
            members.map(move |area| (&AREAS[area], top))
        };
        Locks {
            locked: tops.iter().flat_map(members).collect(),
            properties: properties.clone(),
            goals: Cell::new(goals),
            nodes: RefCell::default(),
        }
    }

    pub fn goals(&self) -> u64 {
        self.goals.get()
    }

    pub fn goal_reached(&self) {
        self.goals.set(self.goals.get() + 1);
    }

    /// Whether an area has opened since he had reached `goals` goals.
    pub fn opened_since(&self, goals: u64) -> bool {
        let closed = |top, goals| self.properties.is_closed(top, goals);
        let mut locked = self.locked.iter();
        locked.any(|&(_, top)| closed(top, goals) && !closed(top, self.goals()))
    }

    pub fn any_closed(&self) -> bool {
        let closed = |&(_, top): &(_, usize)| self.properties.is_closed(top, self.goals());
        self.locked.iter().any(closed)
    }

    /// The closed areas, as indices into `AREAS`.
    pub fn closed_areas(&self) -> Vec<usize> {
        let mut tops = self.properties.tops();
        tops.retain(|&top| self.properties.is_closed(top, self.goals()));
        let members = |&top: &usize| self.properties.members(top);
        tops.iter().flat_map(members).collect()
    }

    /// Whether `node` is in an area that has not opened yet.
    pub fn is_closed(&self, node: NodeId) -> bool {
        if self.locked.is_empty() {
            return false;
        }
        let find = || self.locked_at(node_world(node));
        let area = *self.nodes.borrow_mut().entry(node).or_insert_with(find);
        area.is_some_and(|top| self.properties.is_closed(top, self.goals()))
    }

    /// `is_closed` for any point.
    pub fn is_closed_at(&self, world: (f64, f64)) -> bool {
        let area = self.locked_at(world);
        area.is_some_and(|top| self.properties.is_closed(top, self.goals()))
    }

    /// The top area with a condition at `world`.
    fn locked_at(&self, world: (f64, f64)) -> Option<usize> {
        let mut locked = self.locked.iter();
        let &(_, top) = locked.find(|(area, _)| area.contains(world))?;
        Some(top)
    }

    /// The point of the open areas nearest to `world`: `world` itself in an open one, else on the
    /// border of one. None when every area is closed.
    pub fn nearest_open(&self, world: (f64, f64)) -> Option<(f64, f64)> {
        let is_open = |&area: &usize| {
            let top = self.properties.top(area);
            !self.properties.is_closed(top, self.goals())
        };
        let nearest = |area: usize| {
            let area = &AREAS[area];
            if area.contains(world) {
                return vec![world];
            }
            let lines = area.rings().flat_map(|ring| ring.windows(2));
            lines.map(|w| closest_point(world, w[0], w[1])).collect()
        };
        let away = |p: &(f64, f64)| distance_m(world, *p);
        (0..AREAS.len())
            .filter(is_open)
            .flat_map(nearest)
            .min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// The shown name of the area at `world`; None outside Sofia municipality.
    pub fn area_name(&self, world: (f64, f64)) -> Option<&str> {
        let area = self.properties.area_at(world)?;
        Some(self.properties.name(area))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::node_id;

    #[test]
    fn an_area_opens_at_the_goal_that_meets_its_condition() {
        let mut all = AreaProperties::default();
        all.set_conditions(0, vec![Condition::GoalsCompleted(2)]);
        let locks = Locks::new(&all, 0);
        let opens: Vec<bool> = (0..3)
            .map(|before| {
                locks.goal_reached();
                locks.opened_since(before)
            })
            .collect();
        assert_eq!(opens, [false, true, false]);
    }

    fn area(key: &str) -> usize {
        index_of(key).unwrap()
    }

    /// `load` of a file with this text.
    fn load_text(name: &str, text: &str) -> Result<AreaProperties, String> {
        let path = std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let properties = load(&path);
        std::fs::remove_file(&path).unwrap();
        properties
    }

    #[test]
    fn properties_survive_a_save_and_load() {
        let path = std::env::temp_dir().join(format!("conditions-{}.json", std::process::id()));
        assert_eq!(load(&path), Ok(AreaProperties::default()));
        let mut properties = AreaProperties::default();
        properties.set_conditions(area("Център"), vec![Condition::GoalsCompleted(3)]);
        properties.set_name(area("кв. Бояна"), "Σ Бояна 🖐");
        properties.merge(area("ж.к. Изток"), &[area("кв. Бояна"), area("Център")]);
        save(&path, &properties).unwrap();
        assert_eq!(load(&path), Ok(properties));

        // Only what is set is written, and an area with nothing set not at all.
        let mut properties = AreaProperties::default();
        properties.set_conditions(area("Център"), vec![]);
        properties.set_name(area("ж.к. Изток"), "Изток");
        save(&path, &properties).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let json: Value = serde_json::from_str(&text).unwrap();
        let want = json!({ "ж.к. Изток": { "conditions": [], "name": "Изток" } });
        assert_eq!(json, want);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_broken_file_is_an_error() {
        // The next save would drop what this version does not know.
        for broken in [
            "{",
            r#"{"Център": {"conditions": [{"type": "money", "euros": 5}]}}"#,
            r#"{"Център": {"conditions": [], "colour": 3}}"#,
            r#"{"Няма такъв": {"conditions": []}}"#,
            r#"{"Център": {"name": 5}}"#,
            r#"{"Център": {"children": "кв. Бояна"}}"#,
            r#"{"Център": {"children": ["Няма такъв"]}}"#,
            r#"{"Център": {"children": ["Център"]}}"#,
            r#"{"Център": {"children": ["кв. Бояна", "кв. Бояна"]}}"#,
            r#"{"Център": {"children": ["кв. Бояна"]}, "ж.к. Изток": {"children": ["кв. Бояна"]}}"#,
            r#"{"Център": {"children": ["кв. Бояна"]}, "кв. Бояна": {"children": ["ж.к. Изток"]}}"#,
        ] {
            assert!(load_text("broken", broken).is_err(), "{broken}");
        }
    }

    #[test]
    fn merging_and_splitting_keep_one_level() {
        let [a, b, c, d, e] = [
            "Център",
            "кв. Бояна",
            "ж.к. Изток",
            "гр. Банкя",
            "ж.к. Лозенец",
        ]
        .map(area);
        let mut all = AreaProperties::default();
        all.set_conditions(c, vec![Condition::GoalsCompleted(7)]);
        all.set_name(c, "Изток");
        let before = all.get(c).clone();
        all.merge(a, &[b]);
        all.merge(c, &[d]);
        assert_eq!((all.parent(d), all.top(d), all.top(c)), (Some(c), c, c));
        // What was merged into `c` goes along, after what `a` had.
        all.merge(a, &[c, e]);
        assert_eq!(all.members(a), [a, b, c, d, e]);
        assert_eq!(all.get(c), &before);
        assert_eq!([b, c, d, e].map(|i| all.top(i)), [a; 4]);
        let tops = all.tops();
        assert_eq!(tops.len(), AREAS.len() - 4);
        assert!(tops.contains(&a) && !tops.contains(&c));

        // It comes back alone, with the name and conditions it had.
        all.split(c);
        assert_eq!(all.members(a), [a, b, d, e]);
        assert_eq!((all.parent(c), all.members(c)), (None, vec![c]));
        assert_eq!((all.get(c), all.name(c)), (&before, "Изток"));
        [b, d, e].iter().for_each(|&i| all.split(i));
        all.split(c);
        assert_eq!(all.0.keys().collect::<Vec<_>>(), [&c]);
    }

    #[test]
    fn an_area_is_renamed_until_the_name_is_empty_or_built_in() {
        let iztok = area("ж.к. Изток");
        let mut all = AreaProperties::default();
        for (name, shown) in [
            ("  Източен Σ град ", "Източен Σ град"),
            ("  ", "ж.к. Изток"),
            ("Друг", "Друг"),
            (" ж.к. Изток ", "ж.к. Изток"),
        ] {
            all.set_name(iztok, name);
            assert_eq!(all.name(iztok), shown);
            assert_eq!(all.0.is_empty(), shown == "ж.к. Изток");
        }
        assert_eq!(AREAS[iztok].key, "ж.к. Изток");
        // The same rules for a file written by hand.
        let loaded = load_text("names", r#"{"ж.к. Изток": {"name": " Друг "}}"#).unwrap();
        assert_eq!(loaded.name(iztok), "Друг");
        let loaded = load_text("names", r#"{"ж.к. Изток": {"name": " "}}"#);
        assert_eq!(loaded, Ok(AreaProperties::default()));
    }

    #[test]
    fn the_nearest_open_point_is_here_or_on_an_open_areas_border() {
        let centre = crate::world_fraction(42.6977, 23.3219);
        let mut all = AreaProperties::default();
        assert_eq!(Locks::new(&all, 0).nearest_open(centre), Some(centre));

        let [boyana, bankya] = ["кв. Бояна", "гр. Банкя"].map(area);
        for i in 0..AREAS.len() {
            all.set_conditions(i, vec![Condition::GoalsCompleted(1)]);
        }
        assert_eq!(Locks::new(&all, 0).nearest_open(centre), None);
        assert_eq!(Locks::new(&all, 1).nearest_open(centre), Some(centre));
        // Boyana is nearer to the centre than Bankya.
        all.set_conditions(boyana, vec![]);
        all.set_conditions(bankya, vec![]);
        let at = Locks::new(&all, 0).nearest_open(centre).unwrap();
        let corners = AREAS[boyana].rings().flatten();
        let nearest = corners
            .map(|&p| distance_m(centre, p))
            .fold(f64::MAX, f64::min);
        assert!(distance_m(centre, at) <= nearest);
        let (min, max) = (AREAS[boyana].min, AREAS[boyana].max);
        assert!((min.0..=max.0).contains(&at.0) && (min.1..=max.1).contains(&at.1));
        // A merged area opens with the one it is part of.
        let mut merged = all.clone();
        merged.merge(boyana, &[area("Център")]);
        let nearest = Locks::new(&merged, 0).nearest_open(centre).unwrap();
        assert!(distance_m(centre, nearest) < distance_m(centre, at));
    }

    #[test]
    fn a_merged_area_locks_and_names_all_its_members() {
        // Alexander Nevsky, and Boyana church on the other side of the city.
        let [centre, boyana] = [(42.6958, 23.3329), (42.6446, 23.2662)].map(|(lat, lon)| {
            let (x, y) = crate::world_fraction(lat, lon);
            let units = 2f64.powi(26);
            node_id((x * units) as i64, (y * units) as i64)
        });
        let mut all = AreaProperties::default();
        let (top, child) = (area("Център"), area("кв. Бояна"));
        all.set_conditions(child, vec![Condition::GoalsCompleted(9)]);
        let closed = |all: &AreaProperties, goals| {
            let locks = Locks::new(all, goals);
            let name = |node| locks.area_name(node_world(node)).unwrap().to_string();
            assert_eq!(
                locks.any_closed(),
                locks.is_closed(centre) || locks.is_closed(boyana)
            );
            (
                [locks.is_closed(centre), locks.is_closed(boyana)],
                [name(centre), name(boyana)],
            )
        };
        let own = ["Център".to_string(), "кв. Бояна".to_string()];
        assert_eq!(closed(&all, 0), ([false, true], own.clone()));
        // The child's condition no longer counts, the parent's holds for both.
        all.merge(top, &[child]);
        let merged = ["Център", "Център"].map(String::from);
        assert_eq!(closed(&all, 0), ([false, false], merged));
        all.set_conditions(top, vec![Condition::GoalsCompleted(2)]);
        all.set_name(top, "Голям център");
        let renamed = ["Голям център", "Голям център"].map(String::from);
        assert_eq!(closed(&all, 1), ([true, true], renamed.clone()));
        assert_eq!(closed(&all, 2), ([false, false], renamed));
        // Split off, it has its own again.
        all.split(child);
        let split = ["Голям център", "кв. Бояна"].map(String::from);
        assert_eq!(closed(&all, 2), ([false, true], split));
        let outside = crate::world_fraction(42.1438, 24.7496);
        assert_eq!(Locks::new(&all, 0).area_name(outside), None);
    }

    #[test]
    fn the_games_file_loads_and_saves_back_the_same() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/data/areas/properties.json");
        let properties = load(&file).unwrap();
        let copy = std::env::temp_dir().join(format!("properties-{}.json", std::process::id()));
        save(&copy, &properties).unwrap();
        let read = |path| {
            let text = std::fs::read_to_string(path).unwrap();
            text.replace("\r\n", "\n")
        };
        assert_eq!(read(&copy), read(&file));
        std::fs::remove_file(&copy).unwrap();
    }

    #[test]
    fn a_new_condition_starts_met() {
        assert_eq!(Condition::default(), Condition::GoalsCompleted(0));
        assert!(Condition::default().is_met(0));
    }
}
