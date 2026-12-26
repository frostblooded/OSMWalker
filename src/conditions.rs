//! Which neighbourhoods the player may use: conditions set in the editor (`cargo run editor`) per
//! area of `neighbourhoods::AREAS`, and `Locks`, which tells his goal picks and routes what is
//! still closed. An area without a condition is open from the start.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::cell::NodeId;
use crate::graph::node_world;
use crate::neighbourhoods::{AREAS, Area};

/// What must be true for an area to open. A new type is a variant here plus its arms below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Condition {
    /// The player has reached at least this many goals.
    GoalsCompleted(u64),
}

/// By `Area::key`. An area opens when all of its conditions are met; one with none is not here.
pub type Conditions = BTreeMap<String, Vec<Condition>>;

/// `OSM_WALKER_CONDITIONS` names another file, for tests and screenshots.
/// shortcut: read from the source tree, so the game only finds it on this PC; embed it or ship it
/// next to the exe when the game is distributed.
pub fn path() -> PathBuf {
    if let Some(path) = std::env::var_os("OSM_WALKER_CONDITIONS") {
        return path.into();
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/data/neighbourhoods/properties.json")
}

/// What a new condition starts as.
impl Default for Condition {
    fn default() -> Self {
        Condition::GoalsCompleted(0)
    }
}

impl Condition {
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

/// No file means no conditions; a broken one is an error, so the editor never overwrites it.
pub fn load(path: &Path) -> Result<Conditions, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Conditions::new()),
        Err(error) => return Err(error.to_string()),
    };
    let file: BTreeMap<String, Value> =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    file.into_iter()
        .map(|(key, json)| {
            // A property this version does not know is an error too: the next save would drop it.
            let known = json
                .as_object()
                .filter(|p| p.keys().all(|k| k == "conditions"));
            let list = known.and_then(|properties| {
                let conditions = properties.get("conditions")?.as_array()?.iter();
                conditions
                    .map(Condition::from_json)
                    .collect::<Option<Vec<_>>>()
            });
            list.map(|list| (key.clone(), list))
                .ok_or_else(|| format!("bad properties for {key}: {json}"))
        })
        .collect()
}

/// Replaces the file in one step, so a crash never leaves half of it.
pub fn save(path: &Path, conditions: &Conditions) -> std::io::Result<()> {
    let json: BTreeMap<&String, Value> = conditions
        .iter()
        .map(|(key, list)| {
            let list: Vec<Value> = list.iter().map(|c| c.to_json()).collect();
            (key, json!({ "conditions": list }))
        })
        .collect();
    let text = serde_json::to_string_pretty(&json).expect("plain JSON") + "\n";
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

/// The areas with a condition, and how many goals the player has reached.
#[derive(Debug, Default)]
pub struct Locks {
    areas: Vec<(&'static Area, Vec<Condition>)>,
    goals: Cell<u64>,
    /// Which of `areas` a node is in; asked many times per route search.
    nodes: RefCell<HashMap<NodeId, Option<usize>>>,
}

impl Locks {
    pub fn new(conditions: &Conditions, goals: u64) -> Self {
        let areas = AREAS
            .iter()
            .filter_map(|area| Some((area, conditions.get(&area.key)?.clone())))
            .collect();
        Locks {
            areas,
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

    pub fn any_closed(&self) -> bool {
        (0..self.areas.len()).any(|i| !self.is_open(i))
    }

    /// Whether `node` is in an area that has not opened yet.
    pub fn is_closed(&self, node: NodeId) -> bool {
        if self.areas.is_empty() {
            return false;
        }
        let find = || {
            let world = node_world(node);
            self.areas.iter().position(|(area, _)| area.contains(world))
        };
        let area = *self.nodes.borrow_mut().entry(node).or_insert_with(find);
        area.is_some_and(|i| !self.is_open(i))
    }

    fn is_open(&self, area: usize) -> bool {
        self.areas[area].1.iter().all(|c| c.is_met(self.goals()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions_survive_a_save_and_load() {
        let path = std::env::temp_dir().join(format!("conditions-{}.json", std::process::id()));
        assert_eq!(load(&path), Ok(Conditions::new()));
        let conditions = Conditions::from([("Център".into(), vec![Condition::GoalsCompleted(3)])]);
        save(&path, &conditions).unwrap();
        assert_eq!(load(&path), Ok(conditions));
        std::fs::write(&path, "{").unwrap();
        assert!(load(&path).is_err());
        // The next save would drop what this version does not know.
        for unknown in [
            r#"{"Център": {"conditions": [{"type": "money", "euros": 5}]}}"#,
            r#"{"Център": {"conditions": [], "colour": 3}}"#,
        ] {
            std::fs::write(&path, unknown).unwrap();
            assert!(load(&path).is_err(), "{unknown}");
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_games_file_names_real_areas_and_saves_back_the_same() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/data/neighbourhoods/properties.json");
        let conditions = load(&file).unwrap();
        for key in conditions.keys() {
            assert!(AREAS.iter().any(|area| area.key == *key), "{key}");
        }
        let copy = std::env::temp_dir().join(format!("properties-{}.json", std::process::id()));
        save(&copy, &conditions).unwrap();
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
