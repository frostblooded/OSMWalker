//! What the editor (`cargo run editor`) decides about the areas of `areas::AREAS`: their names,
//! which are merged into one, the conditions and the price that open them for the player, and how
//! much more orders to them pay. `Locks` tells his start, orders and routes what is still closed.
//! An area without a condition or a price is open from the start.
//!
//! Every area is an entity, named here by its index into `AREAS`, which a merge or a split never
//! changes; a merged area is the index of its parent. While an area is merged into another, all that is
//! set for it is only kept, for when it is split off.

use std::cell::{Cell, Ref, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::{Value, json};

use crate::areas::{AREAS, Area, NEIGHBOURS, id_of, index_of};
use crate::cell::NodeId;
use crate::data_file;
use crate::entity::{self, Children, Conditions, Entity, Handle, Multiplier, Name, Price, World};
use crate::graph::{closest_point, distance_m, node_world};
use crate::items;

/// What must be true for an area to open. A new type is a variant here plus its arms below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Condition {
    /// The player has delivered at least this many orders, called goals here and in the files.
    GoalsCompleted(u64),
}

/// Stands for an area that is not loaded.
static NOTHING: LazyLock<Entity> = LazyLock::new(Entity::default);

/// A world with every area and nothing set for any.
pub fn areas() -> World {
    let area = |area: usize| {
        let name = Name(AREAS[area].name.clone());
        let entity = Entity::default().with(entity::Area(area)).with(name);
        (id_of(area), entity)
    };
    let mut world = World::default();
    let loaded = world.load((0..AREAS.len()).map(area).collect());
    loaded.expect("an empty world has every ID free");
    world
}

/// All that concerns areas.
impl World {
    /// Whether every area is the same in both.
    pub fn same_areas(&self, other: &World) -> bool {
        self.having::<entity::Area>()
            .eq(other.having::<entity::Area>())
    }

    /// The entity of an area, also while it is a child; an empty one while it is not loaded.
    pub fn area(&self, area: usize) -> &Entity {
        self.get(id_of(area)).unwrap_or(&NOTHING)
    }

    fn area_mut(&mut self, area: usize) -> &mut Entity {
        self.get_mut(id_of(area)).expect("every area is loaded")
    }

    /// The area's own name as shown; a child is shown by its `top`'s.
    pub fn area_name(&self, area: usize) -> &str {
        self.area(area).name()
    }

    pub fn is_renamed(&self, area: usize) -> bool {
        self.area_name(area) != AREAS[area].name
    }

    /// Renames the area; an empty name gives it the built-in one back.
    pub fn set_area_name(&mut self, area: usize, name: &str) {
        let name = match name.trim() {
            "" => &AREAS[area].name,
            name => name,
        };
        self.area_mut(area).set(Name(name.to_string()));
    }

    pub fn set_conditions(&mut self, area: usize, conditions: Vec<Condition>) {
        let any = !conditions.is_empty();
        self.area_mut(area)
            .put(any.then_some(Conditions(conditions)));
    }

    /// 0 when it is not for sale.
    pub fn set_price(&mut self, area: usize, price: u64) {
        self.area_mut(area).put((price > 0).then_some(Price(price)));
    }

    /// `items::parse_multiplier` gives one it can have.
    pub fn set_multiplier(&mut self, area: usize, by: f64) {
        self.area_mut(area)
            .put((by != 1.0).then_some(Multiplier(by)));
    }

    fn set_children(&mut self, area: usize, children: &[usize]) {
        let handles = children.iter().map(|&child| Handle::to(id_of(child)));
        let any = !children.is_empty();
        self.area_mut(area)
            .put(any.then(|| Children(handles.collect())));
    }

    /// The areas merged into this one.
    pub fn children(&self, area: usize) -> Vec<usize> {
        let children = self.area(area).children().iter();
        children
            .filter_map(|child| Some(child.get(self)?.0))
            .collect()
    }

    /// The area that `area` is merged into.
    pub fn parent(&self, area: usize) -> Option<usize> {
        let child: Handle<entity::Area> = Handle::to(id_of(area));
        let mut parents = self.having::<Children>();
        let (_, parent) = parents.find(|(_, parent)| parent.children().contains(&child))?;
        Some(parent.get::<entity::Area>()?.0)
    }

    /// The area that stands for `area` on the map and in the game: its parent, or itself.
    pub fn top(&self, area: usize) -> usize {
        self.parent(area).unwrap_or(area)
    }

    /// Every area that is not merged into another, in the order of `AREAS`.
    pub fn tops(&self) -> Vec<usize> {
        let parents = self.having::<Children>();
        let children = parents.flat_map(|(_, parent)| parent.children());
        let children: HashSet<usize> = children
            .filter_map(|child| Some(child.get(self)?.0))
            .collect();
        let all = 0..AREAS.len();
        all.filter(|area| !children.contains(area)).collect()
    }

    /// The areas that `top` is made of: itself, then its children.
    pub fn members(&self, top: usize) -> Vec<usize> {
        let mut members = vec![top];
        members.extend(self.children(top));
        members
    }

    /// The top area at `world`; None outside Sofia municipality.
    pub fn area_at(&self, world: (f64, f64)) -> Option<usize> {
        let area = AREAS.iter().position(|area| area.contains(world))?;
        Some(self.top(area))
    }

    /// Whether top area `area` is closed to a player who has reached `goals` goals and bought nothing.
    pub fn is_area_closed(&self, area: usize, goals: u64) -> bool {
        self.area(area).price() > 0 || !self.conditions_met(area, goals)
    }

    fn conditions_met(&self, area: usize, goals: u64) -> bool {
        let conditions = self.area(area).conditions();
        conditions.iter().all(|c| c.is_met(goals))
    }

    /// Merges `others` and what was merged into them into `into`, after the children it has. All
    /// must be different top areas.
    pub fn merge(&mut self, into: usize, others: &[usize]) {
        assert_eq!(self.parent(into), None, "{into} is merged itself");
        for &other in others {
            let free = other != into && self.parent(other).is_none();
            assert!(free, "{other} is merged already");
            let members = self.members(other);
            self.set_children(other, &[]);
            let mut children = self.children(into);
            children.extend(members);
            self.set_children(into, &children);
        }
    }

    /// Takes `child` off the area it is merged into; the other children stay there.
    pub fn split(&mut self, child: usize) {
        if let Some(parent) = self.parent(child) {
            let mut children = self.children(parent);
            children.retain(|&c| c != child);
            self.set_children(parent, &children);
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
            Condition::GoalsCompleted(_) => "Orders delivered",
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

/// Every area, with what the file sets for them.
pub fn load(path: &Path) -> Result<World, String> {
    let file = data_file::load(path)?;
    let mut all = areas();
    for (key, json) in &file {
        read(&mut all, key, json).ok_or_else(|| format!("bad properties for {key}: {json}"))?;
    }
    let mut merged = HashSet::new();
    for area in 0..AREAS.len() {
        for child in all.children(area) {
            // An area that is its own child has children too.
            if !all.children(child).is_empty() || !merged.insert(child) {
                let [child, area] = [child, area].map(|i| &AREAS[i].key);
                return Err(format!("{child} can't be merged into {area}"));
            }
        }
    }
    Ok(all)
}

/// None for anything this version does not know, which the next save would drop.
fn read(all: &mut World, key: &str, json: &Value) -> Option<()> {
    let area = index_of(key)?;
    for (property, value) in json.as_object()? {
        match property.as_str() {
            "name" => all.set_area_name(area, value.as_str()?),
            "conditions" => {
                let list = value.as_array()?.iter().map(Condition::from_json);
                all.set_conditions(area, list.collect::<Option<_>>()?);
            }
            "price" => all.set_price(area, value.as_u64()?),
            "multiplier" => all.set_multiplier(area, items::multiplier(value.as_f64()?)?),
            "children" => {
                let keys = value.as_array()?.iter();
                let children = keys.map(|key| index_of(key.as_str()?));
                all.set_children(area, &children.collect::<Option<Vec<_>>>()?);
            }
            _ => return None,
        }
    }
    Some(())
}

/// Writes the areas with something set.
pub fn save(path: &Path, world: &World) -> std::io::Result<()> {
    let key = |area: usize| AREAS[area].key.as_str();
    let mut all = json!({});
    for area in 0..AREAS.len() {
        let entity = world.area(area);
        let list: Vec<Value> = entity.conditions().iter().map(|c| c.to_json()).collect();
        let mut json = json!({ "conditions": list });
        if world.is_renamed(area) {
            json["name"] = entity.name().into();
        }
        if entity.price() > 0 {
            json["price"] = entity.price().into();
        }
        if entity.multiplier() != 1.0 {
            json["multiplier"] = entity.multiplier().into();
        }
        let children = world.children(area);
        if !children.is_empty() {
            json["children"] = children.into_iter().map(key).collect();
        }
        if json != json!({ "conditions": [] }) {
            all[key(area)] = json;
        }
    }
    data_file::save(path, &all)
}

/// What is closed to the player, how many goals he has reached and which areas he has bought.
#[derive(Debug, Default)]
pub struct Locks {
    /// The areas as they were at the start.
    world: World,
    /// Every area of `AREAS` in a top area with a condition or a price, with the index of that top
    /// area.
    locked: Vec<(&'static Area, usize)>,
    goals: Cell<u64>,
    /// Top areas when he bought them. It stands for the price only: the conditions still count.
    bought: RefCell<BTreeSet<usize>>,
    /// Which locked top area a node is in; asked many times per route search.
    nodes: RefCell<HashMap<NodeId, Option<usize>>>,
}

impl Locks {
    pub fn new(world: &World, goals: u64, bought: BTreeSet<usize>) -> Self {
        let mut tops = world.tops();
        tops.retain(|&top| {
            let area = world.area(top);
            !area.conditions().is_empty() || area.price() > 0
        });
        let members = |&top: &usize| {
            let members = world.members(top).into_iter();
            members.map(move |area| (&AREAS[area], top))
        };
        Locks {
            locked: tops.iter().flat_map(members).collect(),
            world: world.clone(),
            goals: Cell::new(goals),
            bought: RefCell::new(bought),
            nodes: RefCell::default(),
        }
    }

    pub fn goals(&self) -> u64 {
        self.goals.get()
    }

    /// He has delivered an order.
    pub fn goal_reached(&self) {
        self.goals.set(self.goals.get() + 1);
    }

    /// The areas he has bought, as indices into `AREAS`.
    pub fn bought(&self) -> Ref<'_, BTreeSet<usize>> {
        self.bought.borrow()
    }

    /// `World::buy_area` takes the money.
    pub(crate) fn buy(&self, top: usize) {
        self.bought.borrow_mut().insert(top);
    }

    /// What he still has to pay for top area `top`; None when it is not for sale or he bought it.
    pub fn price(&self, top: usize) -> Option<u64> {
        let price = self.world.area(top).price();
        (price > 0 && !self.bought().contains(&top)).then_some(price)
    }

    /// Whether all conditions of top area `top` are met; until then he can't buy it.
    pub fn conditions_met(&self, top: usize) -> bool {
        self.world.conditions_met(top, self.goals())
    }

    /// Whether top area `top` borders an open one; until then he can't buy it.
    pub fn borders_open(&self, top: usize) -> bool {
        let members = self.world.members(top).into_iter();
        let mut near = members.flat_map(|area| &NEIGHBOURS[area]);
        near.any(|&area| {
            let near = self.world.top(area);
            near != top && !self.is_top_closed(near)
        })
    }

    /// Whether top area `top` is closed to him.
    pub fn is_top_closed(&self, top: usize) -> bool {
        self.price(top).is_some() || !self.conditions_met(top)
    }

    /// Whether the goals he has reached since he had `goals` opened an area.
    pub fn opened_since(&self, goals: u64) -> bool {
        let was_met = |top| self.world.conditions_met(top, goals);
        let mut locked = self.locked.iter();
        locked.any(|&(_, top)| !was_met(top) && !self.is_top_closed(top))
    }

    pub fn any_closed(&self) -> bool {
        let mut locked = self.locked.iter();
        locked.any(|&(_, top)| self.is_top_closed(top))
    }

    /// The closed areas, as indices into `AREAS`.
    pub fn closed_areas(&self) -> Vec<usize> {
        let mut tops = self.world.tops();
        tops.retain(|&top| self.is_top_closed(top));
        let members = |&top: &usize| self.world.members(top);
        tops.iter().flat_map(members).collect()
    }

    /// Whether `node` is in an area that has not opened yet.
    pub fn is_closed(&self, node: NodeId) -> bool {
        if self.locked.is_empty() {
            return false;
        }
        let find = || self.locked_at(node_world(node));
        let area = *self.nodes.borrow_mut().entry(node).or_insert_with(find);
        area.is_some_and(|top| self.is_top_closed(top))
    }

    /// `is_closed` for any point.
    pub fn is_closed_at(&self, world: (f64, f64)) -> bool {
        let area = self.locked_at(world);
        area.is_some_and(|top| self.is_top_closed(top))
    }

    /// The top area with a condition or a price at `world`.
    fn locked_at(&self, world: (f64, f64)) -> Option<usize> {
        let mut locked = self.locked.iter();
        let &(_, top) = locked.find(|(area, _)| area.contains(world))?;
        Some(top)
    }

    /// The point of the open areas nearest to `world`: `world` itself in an open one, else on the
    /// border of one. None when every area is closed.
    pub fn nearest_open(&self, world: (f64, f64)) -> Option<(f64, f64)> {
        let is_open = |&area: &usize| !self.is_top_closed(self.world.top(area));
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
        let area = self.world.area_at(world)?;
        Some(self.world.area_name(area))
    }

    /// How many times more an order to `world` pays: 1 outside Sofia municipality.
    pub fn multiplier_at(&self, world: (f64, f64)) -> f64 {
        let area = self.world.area_at(world);
        area.map_or(1.0, |area| self.world.area(area).multiplier())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::node_id;

    #[test]
    fn an_area_opens_at_the_goal_that_meets_its_condition() {
        let mut all = areas();
        all.set_conditions(0, vec![Condition::GoalsCompleted(2)]);
        let locks = Locks::new(&all, 0, BTreeSet::new());
        let opens: Vec<bool> = (0..3)
            .map(|before| {
                locks.goal_reached();
                locks.opened_since(before)
            })
            .collect();
        assert_eq!(opens, [false, true, false]);

        // The goals alone don't open one with a price, unless he has bought it.
        all.set_price(0, 5);
        for (bought, opens) in [(BTreeSet::new(), false), (BTreeSet::from([0]), true)] {
            let locks = Locks::new(&all, 1, bought);
            locks.goal_reached();
            assert_eq!(locks.opened_since(1), opens);
        }
    }

    #[test]
    fn an_area_is_open_once_its_conditions_are_met_and_its_price_is_paid() {
        let here = node_in(0);
        for (price, needed, bought, closed) in [
            (0, None, false, false),
            (0, Some(3), false, true),
            (0, Some(2), false, false),
            (5, None, false, true),
            (5, None, true, false),
            (5, Some(3), false, true),
            (5, Some(2), false, true),
            (5, Some(3), true, true),
            (5, Some(2), true, false),
            // It lost its price after he bought it.
            (0, Some(3), true, true),
            (0, Some(2), true, false),
        ] {
            let ctx = format!("{price} {needed:?} {bought}");
            let mut all = areas();
            all.set_price(0, price);
            all.set_conditions(
                0,
                needed.map(Condition::GoalsCompleted).into_iter().collect(),
            );
            let locks = Locks::new(&all, 2, bought.then_some(0).into_iter().collect());
            assert_eq!(locks.any_closed(), closed, "{ctx}");
            assert_eq!(locks.is_closed(here), closed, "{ctx}");
            assert_eq!(locks.is_closed_at(node_world(here)), closed, "{ctx}");
            assert_eq!(!locks.closed_areas().is_empty(), closed, "{ctx}");
            assert_eq!(locks.conditions_met(0), needed != Some(3), "{ctx}");
            assert_eq!(locks.price(0), (price > 0 && !bought).then_some(5), "{ctx}");
            let new_player = price > 0 || needed.is_some();
            assert_eq!(all.is_area_closed(0, 0), new_player, "{ctx}");
        }
    }

    /// A node inside `AREAS[area]`: the middle of its largest triangle.
    fn node_in(area: usize) -> NodeId {
        let size = |t: &[(f64, f64); 3]| {
            let [a, b, c] = *t;
            ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs()
        };
        let triangles = crate::areas::triangles(&AREAS[area]).into_iter();
        let [a, b, c] = triangles
            .max_by(|a, b| size(a).total_cmp(&size(b)))
            .unwrap();
        let units = 2f64.powi(26) / 3.0;
        let at = |a: f64, b: f64, c: f64| ((a + b + c) * units) as i64;
        node_id(at(a.0, b.0, c.0), at(a.1, b.1, c.1))
    }

    #[test]
    fn a_merged_area_has_its_tops_price_and_multiplier() {
        let (top, child) = (0, 1);
        let mut all = areas();
        all.set_price(child, 9);
        all.set_multiplier(child, 9.0);
        all.set_price(top, 5);
        all.set_multiplier(top, 1.5);
        let at = |area| node_world(node_in(area));
        let multipliers = |all: &World| {
            let locks = Locks::new(all, 0, BTreeSet::new());
            [top, child, 2].map(|area| locks.multiplier_at(at(area)))
        };
        assert_eq!(multipliers(&all), [1.5, 9.0, 1.0]);
        all.merge(top, &[child]);
        assert_eq!(multipliers(&all), [1.5, 1.5, 1.0]);
        let locks = Locks::new(&all, 0, BTreeSet::new());
        assert_eq!(locks.closed_areas(), [top, child]);
        locks.buy(top);
        assert!(!locks.any_closed() && !locks.is_closed_at(at(child)));
        let outside = crate::world_fraction(42.1438, 24.7496);
        assert_eq!(locks.multiplier_at(outside), 1.0);
    }

    #[test]
    fn an_area_borders_an_open_one_through_any_of_its_members() {
        let mut all = areas();
        for area in 0..AREAS.len() {
            all.set_price(area, 5);
        }
        let start = area("Център");
        let next = *NEIGHBOURS[start].iter().min().unwrap();
        let far = area("гр. Банкя");
        let borders = |all: &World, bought: &[usize]| {
            let locks = Locks::new(all, 0, bought.iter().copied().collect());
            [next, far].map(|area| locks.borders_open(area))
        };
        assert_eq!(borders(&all, &[]), [false, false]);
        assert_eq!(borders(&all, &[start]), [true, false]);
        // An area is no neighbour of itself, also when it is merged.
        assert_eq!(borders(&all, &[next]), [false, false]);
        all.merge(far, &[*NEIGHBOURS[start].iter().max().unwrap()]);
        assert_eq!(borders(&all, &[start]), [true, true]);
    }

    #[test]
    fn every_area_of_the_games_file_can_be_reached_from_the_open_ones() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/data/areas/properties.json");
        let locks = Locks::new(&load(&file).unwrap(), u64::MAX, BTreeSet::new());
        loop {
            let mut closed = locks.closed_areas();
            if closed.is_empty() {
                break;
            }
            closed.retain(|&area| locks.borders_open(area));
            assert!(
                !closed.is_empty(),
                "never for sale: {:?}",
                locks.closed_areas()
            );
            closed.into_iter().for_each(|area| locks.buy(area));
        }
    }

    fn area(key: &str) -> usize {
        index_of(key).unwrap()
    }

    /// `load` of a file with this text.
    fn load_text(name: &str, text: &str) -> Result<World, String> {
        let path = std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let properties = load(&path);
        std::fs::remove_file(&path).unwrap();
        properties
    }

    #[test]
    fn properties_survive_a_save_and_load() {
        let path = std::env::temp_dir().join(format!("conditions-{}.json", std::process::id()));
        assert_eq!(load(&path), Ok(areas()));
        let mut properties = areas();
        properties.set_conditions(area("Център"), vec![Condition::GoalsCompleted(3)]);
        properties.set_area_name(area("кв. Бояна"), "Σ Бояна 🖐");
        properties.set_price(area("Център"), 250);
        properties.set_multiplier(area("ж.к. Изток"), 0.1 + 0.2);
        properties.merge(area("ж.к. Изток"), &[area("кв. Бояна"), area("Център")]);
        save(&path, &properties).unwrap();
        assert_eq!(load(&path), Ok(properties));

        // Only what is set is written, and an area with nothing set not at all.
        let mut properties = areas();
        properties.set_conditions(area("Център"), vec![]);
        properties.set_area_name(area("ж.к. Изток"), "Изток");
        properties.set_price(area("Център"), 0);
        properties.set_multiplier(area("Център"), 1.0);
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
            r#"{"Център": {"price": -5}}"#,
            r#"{"Център": {"price": 1.5}}"#,
            r#"{"Център": {"multiplier": 0}}"#,
            r#"{"Център": {"multiplier": "2"}}"#,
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
        let mut all = areas();
        all.set_conditions(c, vec![Condition::GoalsCompleted(7)]);
        all.set_area_name(c, "Изток");
        let before = all.area(c).clone();
        all.merge(a, &[b]);
        all.merge(c, &[d]);
        assert_eq!((all.parent(d), all.top(d), all.top(c)), (Some(c), c, c));
        // What was merged into `c` goes along, after what `a` had.
        all.merge(a, &[c, e]);
        assert_eq!(all.members(a), [a, b, c, d, e]);
        assert_eq!(all.area(c), &before);
        assert_eq!([b, c, d, e].map(|i| all.top(i)), [a; 4]);
        let tops = all.tops();
        assert_eq!(tops.len(), AREAS.len() - 4);
        assert!(tops.contains(&a) && !tops.contains(&c));

        // It comes back alone, with the name and conditions it had.
        all.split(c);
        assert_eq!(all.members(a), [a, b, d, e]);
        assert_eq!((all.parent(c), all.members(c)), (None, vec![c]));
        assert_eq!((all.area(c), all.area_name(c)), (&before, "Изток"));
        [b, d, e].iter().for_each(|&i| all.split(i));
        all.split(c);
        let mut only_c = areas();
        only_c.set_conditions(c, vec![Condition::GoalsCompleted(7)]);
        only_c.set_area_name(c, "Изток");
        assert_eq!(all, only_c);
    }

    #[test]
    fn an_area_is_renamed_until_the_name_is_empty_or_built_in() {
        let iztok = area("ж.к. Изток");
        let mut all = areas();
        for (name, shown) in [
            ("  Източен Σ град ", "Източен Σ град"),
            ("  ", "ж.к. Изток"),
            ("Друг", "Друг"),
            (" ж.к. Изток ", "ж.к. Изток"),
        ] {
            all.set_area_name(iztok, name);
            assert_eq!(all.area_name(iztok), shown);
            assert_eq!(all == areas(), shown == "ж.к. Изток");
        }
        assert_eq!(AREAS[iztok].key, "ж.к. Изток");
        // The same rules for a file written by hand.
        let loaded = load_text("names", r#"{"ж.к. Изток": {"name": " Друг "}}"#).unwrap();
        assert_eq!(loaded.area_name(iztok), "Друг");
        let loaded = load_text("names", r#"{"ж.к. Изток": {"name": " "}}"#);
        assert_eq!(loaded, Ok(areas()));
    }

    #[test]
    fn the_nearest_open_point_is_here_or_on_an_open_areas_border() {
        let centre = crate::world_fraction(42.6977, 23.3219);
        let mut all = areas();
        assert_eq!(
            Locks::new(&all, 0, BTreeSet::new()).nearest_open(centre),
            Some(centre)
        );

        let [boyana, bankya] = ["кв. Бояна", "гр. Банкя"].map(area);
        for i in 0..AREAS.len() {
            all.set_conditions(i, vec![Condition::GoalsCompleted(1)]);
        }
        assert_eq!(
            Locks::new(&all, 0, BTreeSet::new()).nearest_open(centre),
            None
        );
        assert_eq!(
            Locks::new(&all, 1, BTreeSet::new()).nearest_open(centre),
            Some(centre)
        );
        // Boyana is nearer to the centre than Bankya.
        all.set_conditions(boyana, vec![]);
        all.set_conditions(bankya, vec![]);
        let at = Locks::new(&all, 0, BTreeSet::new())
            .nearest_open(centre)
            .unwrap();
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
        let nearest = Locks::new(&merged, 0, BTreeSet::new())
            .nearest_open(centre)
            .unwrap();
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
        let mut all = areas();
        let (top, child) = (area("Център"), area("кв. Бояна"));
        all.set_conditions(child, vec![Condition::GoalsCompleted(9)]);
        let closed = |all: &World, goals| {
            let locks = Locks::new(all, goals, BTreeSet::new());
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
        all.set_area_name(top, "Голям център");
        let renamed = ["Голям център", "Голям център"].map(String::from);
        assert_eq!(closed(&all, 1), ([true, true], renamed.clone()));
        assert_eq!(closed(&all, 2), ([false, false], renamed));
        // Split off, it has its own again.
        all.split(child);
        let split = ["Голям център", "кв. Бояна"].map(String::from);
        assert_eq!(closed(&all, 2), ([false, true], split));
        let outside = crate::world_fraction(42.1438, 24.7496);
        assert_eq!(
            Locks::new(&all, 0, BTreeSet::new()).area_name(outside),
            None
        );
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
    fn every_area_has_an_id_below_those_of_other_entities() {
        // Two with the same ID would not load.
        assert_eq!(areas().having::<entity::Area>().count(), AREAS.len());
        assert!((0..AREAS.len()).all(|area| id_of(area).0 < 1_700_000_000_000));
        // Data files and saves may name it.
        assert_eq!(id_of(area("Център")).0, 376_705_542_765);
    }

    #[test]
    fn a_new_condition_starts_met() {
        assert_eq!(Condition::default(), Condition::GoalsCompleted(0));
        assert!(Condition::default().is_met(0));
    }
}
