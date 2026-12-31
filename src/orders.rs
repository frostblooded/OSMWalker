//! The orders he delivers. When he is free, `OFFERS` of them come at once after a random wait; he
//! picks one within `CHOOSE_S`, or the best one is taken for him; once he points at one he has all
//! the time he wants. Then he walks to its restaurant,
//! waits there for it, and carries it to the client. `Scout` makes the next offers up during the
//! wait: a random restaurant and client each, and the real route between them, which is what he is
//! paid for. He wanders during the wait and stops when it is over, so that the ways to the
//! restaurants are measured from where he stands. A trip to a shop starts the wait
//! over once he gets there. `walker` does the walking.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::TileId;
use crate::cell::NodeId;
use crate::conditions::Locks;
use crate::entity::{Client, Entity, EntityId, Handle, World};
use crate::graph::{StreetGraph, distance_m, node_world};
use crate::pathfind::{CellState, Loader, PathSettings, Run, Step, TILE_LIMIT};
use crate::places::PlaceKind;
use crate::route::{Path, Stop, snap_cells};
use crate::walker::{
    GoalName, NAME_RADIUS_M, SNAP_M, Search, Walker, cells_load, filter, goal_text, node_at,
    open_nodes,
};

/// How many orders come at once.
pub const OFFERS: usize = 3;
/// Seconds he has to pick one of them.
pub const CHOOSE_S: f64 = 10.0;
/// Seconds without orders, from the least to the most.
const WAIT_S: (f64, f64) = (10.0, 60.0);
/// Seconds an order takes at the restaurant.
const COOK_S: (f64, f64) = (0.0, 30.0);
/// How far from its restaurant a client may be, in a straight line.
const CLIENT_M: std::ops::RangeInclusive<f64> = 200.0..=3000.0;
/// Orders come from this many of the restaurants nearest to him.
const NEAREST: usize = 5;
/// How many nodes the search for a client follows in a frame, about 5 ms in debug builds.
const SEARCH_NODES: usize = 2000;
/// Clients with no route from a restaurant before it is given up.
const MAX_MISSES: usize = 5;

/// What there is to deliver, which makes its entity an order.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub restaurant: Handle,
    /// The node he picks it up at.
    pub pickup: NodeId,
    pub client: Handle<Client>,
    /// The way from the restaurant to the client, which he is paid for.
    pub paid_m: f64,
    /// The way to the restaurant from where he was when it was offered.
    pub to_pickup_m: f64,
}

impl Order {
    /// How long all of it takes him at `speed_mps`, with the usual wait at the restaurant.
    pub fn seconds(&self, speed_mps: f64) -> f64 {
        (self.to_pickup_m + self.paid_m) / speed_mps + (COOK_S.0 + COOK_S.1) / 2.0
    }

    /// The client's node.
    pub fn to(&self, world: &World) -> NodeId {
        self.client.get(world).expect(LOADED).0
    }
}

/// An order and its client are loaded from the offer to the delivery.
const LOADED: &str = "only `remove` unloads them";

/// The order's component.
pub fn get(world: &World, order: Handle<Order>) -> &Order {
    order.get(world).expect(LOADED)
}

/// An order that has no entity yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draft {
    pub restaurant: EntityId,
    pub pickup: NodeId,
    pub client: NodeId,
    pub paid_m: f64,
    pub to_pickup_m: f64,
}

impl Draft {
    /// Makes the entities of the order and its client.
    pub fn spawn(self, world: &mut World) -> Handle<Order> {
        let client = world.spawn(Entity::default().with(Client(self.client)));
        Handle::to(world.spawn(Entity::default().with(Order {
            restaurant: Handle::to(self.restaurant),
            pickup: self.pickup,
            client: Handle::to(client),
            paid_m: self.paid_m,
            to_pickup_m: self.to_pickup_m,
        })))
    }
}

/// An order that is over, and its client, are gone.
fn remove(world: &mut World, order: Handle<Order>) {
    world.remove(get(world, order).client.id());
    world.remove(order.id());
}

/// What he has just delivered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delivered {
    pub client: NodeId,
    pub paid_m: f64,
}

/// What a save keeps. The times left are in seconds.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// No orders yet.
    Waiting {
        left: f64,
    },
    Choosing {
        offers: Vec<Handle<Order>>,
        /// None once he has pointed at one: then none is taken for him.
        left: Option<f64>,
    },
    /// On the way to the restaurant.
    Fetching(Handle<Order>),
    /// At the restaurant, where it takes `of` seconds in all.
    Cooking {
        order: Handle<Order>,
        left: f64,
        of: f64,
    },
    Delivering(Handle<Order>),
}

/// The routes of an offer: him to the restaurant, and from there to the client.
pub type Routes = [Vec<(f64, f64)>; 2];

pub struct Orders {
    pub stage: Stage,
    /// The routes of the offers. None after a reload, which only leaves them off the map.
    /// shortcut: not saved, for at most `CHOOSE_S`; search them again if that time grows.
    pub routes: Vec<Routes>,
    scout: Scout,
    /// The nodes of the orders in `stage`, and whether every cell that could name them was loaded.
    names: HashMap<NodeId, (GoalName, bool)>,
    /// Random numbers.
    random: fn() -> u32,
}

/// Something between `least` and `most`.
fn between(random: fn() -> u32, (least, most): (f64, f64)) -> f64 {
    least + (most - least) * f64::from(random()) / f64::from(u32::MAX)
}

impl Orders {
    /// Goes on from a saved `stage`; without one the first orders are still to come.
    pub fn new(stage: Option<Stage>, random: fn() -> u32) -> Self {
        let left = between(random, WAIT_S);
        Orders {
            stage: stage.unwrap_or(Stage::Waiting { left }),
            routes: Vec::new(),
            scout: Scout::default(),
            names: HashMap::new(),
            random,
        }
    }

    /// He has an order or some to pick from.
    pub fn has_any(&self) -> bool {
        !matches!(self.stage, Stage::Waiting { .. })
    }

    /// The order he has taken.
    pub fn taken(&self) -> Option<Handle<Order>> {
        match &self.stage {
            Stage::Waiting { .. } | Stage::Choosing { .. } => None,
            Stage::Fetching(order) | Stage::Delivering(order) => Some(*order),
            Stage::Cooking { order, .. } => Some(*order),
        }
    }

    pub fn offers(&self) -> &[Handle<Order>] {
        match &self.stage {
            Stage::Choosing { offers, .. } => offers,
            _ => &[],
        }
    }

    /// Where the order he has taken sends him now.
    pub fn target(&self, world: &World) -> Option<NodeId> {
        target(world, &self.stage)
    }

    /// The offer that brings the most euros for its time at `speed_mps`, which is the one taken for
    /// him.
    pub fn best(
        &self,
        world: &World,
        speed_mps: f64,
        pay: impl Fn(&World, &Order) -> u64,
    ) -> usize {
        let rate = |&order: &Handle<Order>| {
            let order = get(world, order);
            pay(world, order) as f64 / order.seconds(speed_mps)
        };
        let rates: Vec<f64> = self.offers().iter().map(rate).collect();
        // The first of equal ones.
        (0..rates.len())
            .rev()
            .fold(0, |best, i| if rates[i] >= rates[best] { i } else { best })
    }

    /// He points at an offer, so he is there to pick one himself. True when that ends the countdown.
    pub fn untime(&mut self) -> bool {
        match &mut self.stage {
            Stage::Choosing { left, .. } => left.take().is_some(),
            _ => false,
        }
    }

    /// He takes offer `index`; the others are gone.
    pub fn take(&mut self, world: &mut World, index: usize) {
        if let Stage::Choosing { offers, .. } = &mut self.stage {
            let taken = offers.swap_remove(index);
            offers.drain(..).for_each(|order| remove(world, order));
            self.stage = Stage::Fetching(taken);
            self.routes.clear();
        }
    }

    /// The random numbers he wanders by, while there is nothing else to do: None once orders are
    /// about to come.
    pub fn wanders(&self) -> Option<fn() -> u32> {
        let waits = match self.stage {
            Stage::Waiting { left } => left > 0.0 || self.scout.found.len() < OFFERS,
            _ => false,
        };
        waits.then_some(self.random)
    }

    /// How `walker` calls a node of the orders in `stage`.
    pub fn name(&self, node: NodeId) -> Option<&GoalName> {
        self.names.get(&node).map(|(name, _)| name)
    }

    /// One frame `dt` seconds long, before the walker's. `pay` is what an order would bring him now;
    /// `state` gives any z14 tile's state. Returns the tiles to request now.
    pub fn step(
        &mut self,
        (graph, walker, world): (&StreetGraph, &Walker, &mut World),
        state: impl Fn(TileId) -> CellState,
        dt: f64,
        pay: impl Fn(&World, &Order) -> u64,
    ) -> Vec<TileId> {
        let mut fetch = Vec::new();
        match &mut self.stage {
            Stage::Waiting { left } => {
                if walker.shops_first() {
                    self.scout = Scout::default();
                    *left = between(self.random, WAIT_S);
                    return fetch;
                }
                *left = (*left - dt).max(0.0);
                let ready =
                    self.scout
                        .step((graph, walker, world), &state, self.random, &mut fetch);
                if *left == 0.0 && self.scout.stuck {
                    // Tiles that failed may load now.
                    self.scout = Scout::default();
                    *left = between(self.random, WAIT_S);
                } else if *left == 0.0
                    && ready
                    && self.scout.measure((graph, walker), &state, &mut fetch)
                {
                    let found = std::mem::take(&mut self.scout).found.into_iter();
                    let found = found.map(|found| (found.order.spawn(world), found.routes));
                    let (offers, routes) = found.unzip();
                    self.routes = routes;
                    let left = Some(CHOOSE_S);
                    self.stage = Stage::Choosing { offers, left };
                }
            }
            Stage::Choosing {
                left: Some(left), ..
            } => {
                *left -= dt;
                if *left <= 0.0 {
                    let best = self.best(world, walker.speed_mps, pay);
                    self.take(world, best);
                }
            }
            Stage::Cooking { order, left, .. } => {
                *left -= dt;
                if *left <= 0.0 {
                    self.stage = Stage::Delivering(*order);
                }
            }
            Stage::Choosing { left: None, .. } | Stage::Fetching(_) | Stage::Delivering(_) => {}
        }
        self.name_nodes(graph, world, &walker.locks);
        fetch
    }

    fn name_nodes(&mut self, graph: &StreetGraph, world: &World, locks: &Locks) {
        let nodes = nodes(world, &self.stage);
        self.names.retain(|node, _| nodes.contains(node));
        for node in nodes {
            let old = self.names.get(&node);
            if old.is_some_and(|(_, whole)| *whole) {
                continue;
            }
            let mut cells = snap_cells(node_world(node), NAME_RADIUS_M).into_iter();
            let whole = cells.all(|tile| graph.has_cell(tile));
            if whole || old.is_none() {
                self.names
                    .insert(node, (goal_text(graph, node, locks), whole));
            }
        }
    }

    /// The walker asks for his next goal, standing at node `at`; `goal` is the one he had. Moves on
    /// to the next stage when he reached the one of his order, and returns what he has delivered, if
    /// any. One with no route any more is dropped.
    pub fn next_goal(
        &mut self,
        world: &mut World,
        at: NodeId,
        goal: Option<NodeId>,
    ) -> (Option<NodeId>, Option<Delivered>) {
        let target = self.target(world);
        if target.is_none() || goal != target {
            return (target, None);
        }
        let free = Stage::Waiting {
            left: between(self.random, WAIT_S),
        };
        if goal != Some(at) {
            if let Some(order) = self.taken() {
                remove(world, order);
            }
            self.stage = free;
            return (None, None);
        }
        let delivered = match std::mem::replace(&mut self.stage, free) {
            Stage::Fetching(order) => {
                let of = between(self.random, COOK_S);
                self.stage = Stage::Cooking {
                    order,
                    left: of,
                    of,
                };
                None
            }
            Stage::Delivering(order) => {
                let Order { paid_m, .. } = *get(world, order);
                remove(world, order);
                Some(Delivered { client: at, paid_m })
            }
            _ => unreachable!("only these have a target"),
        };
        (None, delivered)
    }
}

/// Where `stage` sends him.
fn target(world: &World, stage: &Stage) -> Option<NodeId> {
    match *stage {
        Stage::Fetching(order) => Some(get(world, order).pickup),
        Stage::Delivering(order) => Some(get(world, order).to(world)),
        _ => None,
    }
}

/// The nodes of every order in `stage`.
pub fn nodes(world: &World, stage: &Stage) -> Vec<NodeId> {
    let orders = match stage {
        Stage::Waiting { .. } => &[],
        Stage::Choosing { offers, .. } => offers.as_slice(),
        Stage::Fetching(order) | Stage::Delivering(order) => std::slice::from_ref(order),
        Stage::Cooking { order, .. } => std::slice::from_ref(order),
    };
    let orders = orders.iter().map(|&order| get(world, order));
    let ends = orders.flat_map(|order| [order.pickup, order.to(world)]);
    ends.collect()
}

/// The restaurants outside closed areas, as world fractions.
pub fn open_restaurants<'a>(
    world: &'a World,
    locks: &'a Locks,
) -> impl Iterator<Item = (EntityId, (f64, f64))> + 'a {
    let placed = PlaceKind::Restaurant.placed(world);
    placed.filter(|&(_, at)| !locks.is_closed_at(at))
}

/// Makes up the next offers over many frames, as it may have to load tiles.
#[derive(Default)]
struct Scout {
    /// Where he was when it started.
    from: Option<(f64, f64)>,
    found: Vec<Found>,
    /// The search of `measure`, and where it starts.
    way: Option<((f64, f64), Loader, Run)>,
    task: Option<Task>,
    /// The tiles requested to find the streets near a restaurant.
    asked: HashSet<TileId>,
    /// The restaurants with no way there, or with no client to go to.
    useless: HashSet<EntityId>,
    /// No open restaurant is left to try.
    stuck: bool,
}

struct Found {
    order: Draft,
    routes: Routes,
    /// Where the first of `routes` starts.
    from: (f64, f64),
}

/// One offer in the making.
struct Task {
    restaurant: (EntityId, (f64, f64)),
    /// Its node and the route there, once found.
    pickup: Option<(NodeId, Path)>,
    /// The nodes a client may live at, once found.
    clients: Vec<NodeId>,
    search: Option<Search>,
    /// The client being tried.
    client: NodeId,
    leg: Option<(Loader, Run)>,
    misses: usize,
}

/// What a step of a `Task` came to.
enum Tried {
    Busy,
    Found(Draft, Routes),
    Useless,
}

/// The search for the way from `from` to `to`, exactly as the walker does it.
fn leg(from: (f64, f64), to: NodeId) -> (Loader, Run) {
    let settings = PathSettings {
        snap_m: SNAP_M,
        filter: filter(),
        tile_limit: TILE_LIMIT,
    };
    (
        Loader::new(settings, [from, node_world(to)]),
        Run::default(),
    )
}

impl Scout {
    /// True once all offers are found.
    fn step(
        &mut self,
        (graph, walker, world): (&StreetGraph, &Walker, &World),
        state: &impl Fn(TileId) -> CellState,
        random: fn() -> u32,
        fetch: &mut Vec<TileId>,
    ) -> bool {
        let from = *self.from.get_or_insert_with(|| walker.position());
        if self.found.len() == OFFERS {
            return true;
        }
        let Some(task) = &mut self.task else {
            let mut near: Vec<_> = open_restaurants(world, &walker.locks).collect();
            if near.iter().all(|(id, _)| self.useless.contains(id)) {
                self.stuck = true;
                return false;
            }
            self.stuck = false;
            near.retain(|(id, _)| !self.useless.contains(id));
            let away = |world| distance_m(from, world);
            near.sort_by(|a, b| away(a.1).total_cmp(&away(b.1)));
            near.truncate(NEAREST);
            self.task = Some(Task {
                restaurant: near[random() as usize % near.len()],
                pickup: None,
                clients: Vec::new(),
                search: None,
                client: 0,
                leg: None,
                misses: 0,
            });
            return false;
        };
        let place = (graph, &*walker.locks, from);
        match task.step(place, state, random, (&mut self.asked, fetch)) {
            Tried::Busy => return false,
            Tried::Found(order, routes) => self.found.push(Found {
                order,
                routes,
                from,
            }),
            Tried::Useless => drop(self.useless.insert(task.restaurant.0)),
        }
        self.task = None;
        self.found.len() == OFFERS
    }

    /// Searches the ways to the restaurants again from where he stands now that he has stopped
    /// wandering. True once they all start there; with no way it is stuck.
    fn measure(
        &mut self,
        (graph, walker): (&StreetGraph, &Walker),
        state: &impl Fn(TileId) -> CellState,
        fetch: &mut Vec<TileId>,
    ) -> bool {
        let here = walker.position();
        let Some(found) = self.found.iter_mut().find(|found| found.from != here) else {
            return true;
        };
        let way = self.way.take().filter(|(from, ..)| *from == here);
        let (_, mut loader, mut run) = way.unwrap_or_else(|| {
            let (loader, run) = leg(here, found.order.pickup);
            (here, loader, run)
        });
        let closed = |n| walker.locks.is_closed(n);
        let step = loader.step_avoiding(graph, state, &mut run, &closed);
        if step != Step::Done {
            if let Step::Fetch(tiles) = step {
                fetch.extend(tiles);
            }
            self.way = Some((here, loader, run));
            return false;
        }
        match run.path.take().filter(|path| path.stop == Stop::Arrived) {
            Some(path) => {
                found.order.to_pickup_m = path.length_m;
                found.routes[0] = path.points;
                found.from = here;
            }
            None => self.stuck = true,
        }
        false
    }
}

impl Task {
    fn step(
        &mut self,
        (graph, locks, from): (&StreetGraph, &Locks, (f64, f64)),
        state: &impl Fn(TileId) -> CellState,
        random: fn() -> u32,
        (asked, fetch): (&mut HashSet<TileId>, &mut Vec<TileId>),
    ) -> Tried {
        // A route being searched, to the restaurant or from there to the client.
        if let Some((loader, run)) = &mut self.leg {
            let closed = |n| locks.is_closed(n);
            match loader.step_avoiding(graph, state, run, &closed) {
                Step::Wait => return Tried::Busy,
                Step::Fetch(tiles) => {
                    fetch.extend(tiles);
                    return Tried::Busy;
                }
                Step::Done => {}
            }
            let path = run.path.take().filter(|path| path.stop == Stop::Arrived);
            self.leg = None;
            match (&mut self.pickup, path) {
                (Some((pickup, way)), Some(path)) => {
                    let order = Draft {
                        restaurant: self.restaurant.0,
                        pickup: *pickup,
                        client: self.client,
                        paid_m: path.length_m,
                        to_pickup_m: way.length_m,
                    };
                    return Tried::Found(order, [std::mem::take(&mut way.points), path.points]);
                }
                (Some(_), None) => {
                    self.misses += 1;
                    if self.misses == MAX_MISSES {
                        return Tried::Useless;
                    }
                }
                (none, Some(path)) => *none = Some((self.client, path)),
                (None, None) => return Tried::Useless,
            }
        }
        let world = self.restaurant.1;
        let Some((pickup, _)) = self.pickup else {
            if cells_load(world, *CLIENT_M.end(), state, asked, fetch) {
                return Tried::Busy;
            }
            let Some(node) = node_at(graph, world, locks) else {
                return Tried::Useless;
            };
            self.client = node;
            self.leg = Some(leg(from, node));
            return Tried::Busy;
        };
        if self.clients.is_empty() {
            let Some(mut nodes) = open_nodes(graph, pickup, locks, &mut self.search, SEARCH_NODES)
            else {
                return Tried::Busy;
            };
            let away = |n| distance_m(node_world(n), world);
            nodes.retain(|&n| n != pickup && CLIENT_M.contains(&away(n)));
            if nodes.is_empty() {
                return Tried::Useless;
            }
            self.clients = nodes;
        }
        self.client = self.clients[random() as usize % self.clients.len()];
        self.leg = Some(leg(node_world(pickup), self.client));
        Tried::Busy
    }
}

pub fn stage_json(world: &World, stage: &Stage) -> Value {
    let order = |&order: &Handle<Order>| {
        let Order {
            restaurant,
            pickup,
            client: _,
            paid_m,
            to_pickup_m,
        } = get(world, order);
        json!({
            "restaurant": restaurant.id().0,
            "pickup": pickup,
            "client": get(world, order).to(world),
            "paid_m": paid_m,
            "to_pickup_m": to_pickup_m,
        })
    };
    match stage {
        Stage::Waiting { left } => json!({ "stage": "waiting", "left": left }),
        Stage::Choosing { offers, left } => {
            let offers: Vec<Value> = offers.iter().map(order).collect();
            json!({ "stage": "choosing", "offers": offers, "left": left })
        }
        Stage::Fetching(taken) => json!({ "stage": "fetching", "order": order(taken) }),
        Stage::Cooking {
            order: taken,
            left,
            of,
        } => json!({ "stage": "cooking", "order": order(taken), "left": left, "of": of }),
        Stage::Delivering(taken) => json!({ "stage": "delivering", "order": order(taken) }),
    }
}

/// Makes the entities of its orders in `world`. None, with none made, when anything in it is missing or
/// can't be.
pub fn parse_stage(json: &Value, world: &mut World) -> Option<Stage> {
    let number = |json: &Value| json.as_f64().filter(|n| (0.0..1e7).contains(n));
    let seconds = |key: &str, most| number(&json[key]).filter(|&s| s <= most);
    let order = |json: &Value| {
        Some(Draft {
            restaurant: EntityId(json["restaurant"].as_u64()?),
            pickup: parse_node(&json["pickup"])?,
            client: parse_node(&json["client"])?,
            paid_m: number(&json["paid_m"])?,
            to_pickup_m: number(&json["to_pickup_m"])?,
        })
    };
    Some(match json["stage"].as_str()? {
        "waiting" => Stage::Waiting {
            left: seconds("left", WAIT_S.1)?,
        },
        "choosing" => {
            let offers = json["offers"].as_array()?.iter().map(order);
            let offers: Vec<Draft> = offers.collect::<Option<_>>()?;
            let left = match json.get("left")? {
                Value::Null => None,
                _ => Some(seconds("left", CHOOSE_S)?),
            };
            if offers.len() != OFFERS {
                return None;
            }
            let offers = offers.into_iter().map(|offer| offer.spawn(world));
            Stage::Choosing {
                offers: offers.collect(),
                left,
            }
        }
        "fetching" => Stage::Fetching(order(&json["order"])?.spawn(world)),
        "cooking" => {
            let of = seconds("of", COOK_S.1)?;
            let (order, left) = (order(&json["order"])?, seconds("left", of)?);
            Stage::Cooking {
                order: order.spawn(world),
                left,
                of,
            }
        }
        "delivering" => Stage::Delivering(order(&json["order"])?.spawn(world)),
        _ => return None,
    })
}

/// A node on the map: off it, the cells around it would be the whole world.
pub fn parse_node(json: &Value) -> Option<NodeId> {
    json.as_u64().filter(|&node| {
        let (x, y) = node_world(node);
        x < 1.0 && y < 1.0
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell as StdCell;
    use std::collections::BTreeSet;
    use std::rc::Rc;

    use super::*;
    use crate::cell::{Cell, RoadClass, Way, node_id};
    use crate::conditions::{self, Condition};
    use crate::entity::Position;
    use crate::walker::{Arrival, SPEED_MPS, State};

    const CELL: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };

    fn random() -> u32 {
        thread_local!(static SEED: StdCell<u32> = const { StdCell::new(1) });
        SEED.with(|seed| {
            seed.set(
                seed.get()
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223),
            );
            seed.get()
        })
    }

    fn at(i: i64) -> NodeId {
        node_id(9253 * 4096 + 100 * i, 6039 * 4096 + 3000)
    }

    /// A street of nodes `at(1)` to `at(39)`, some 45 m apart, and one cut off from it.
    fn street() -> StreetGraph {
        let way = |nodes: Vec<NodeId>| Way {
            class: RoadClass::Minor,
            name: "ул. А".into(),
            level: 0,
            nodes,
        };
        let island = [3000, 3010].map(|y| node_id(9253 * 4096 + 2000, 6039 * 4096 + y + 750));
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            places: Vec::new(),
            tile: CELL,
            ways: vec![way((1..40).map(at).collect()), way(island.into())],
        });
        graph
    }

    fn restaurants(nodes: &[NodeId]) -> World {
        let mut world = World::default();
        for &node in nodes {
            let at = Position::at(node_world(node));
            world.spawn(PlaceKind::Restaurant.new_entity().with(at));
        }
        world
    }

    /// Every cell loaded.
    fn loaded(_: TileId) -> CellState {
        CellState::InGraph
    }

    fn pay(_: &World, order: &Order) -> u64 {
        order.paid_m as u64
    }

    struct Game {
        graph: StreetGraph,
        walker: Walker,
        orders: Orders,
        world: World,
        delivered: Vec<Delivered>,
    }

    impl Game {
        fn new(world: World) -> Self {
            Game {
                graph: street(),
                walker: Walker::new(at(5)),
                orders: Orders::new(None, random),
                world,
                delivered: Vec::new(),
            }
        }

        fn frame(&mut self, dt: f64) {
            self.walker.has_order = self.orders.has_any();
            let world = (&self.graph, &self.walker, &mut self.world);
            self.orders.step(world, loaded, dt, pay);
            self.walker.wanders = self.orders.wanders();
            let goal = self.walker.goal();
            self.walker.update(&self.graph, loaded, dt, |_, at| {
                let (next, delivered) = self.orders.next_goal(&mut self.world, at, goal);
                self.delivered.extend(delivered);
                next
            });
        }

        /// Frames of `dt` until `done`; returns the seconds.
        fn until(&mut self, dt: f64, done: impl Fn(&Game) -> bool) -> f64 {
            for i in 0..5000 {
                if done(self) {
                    return f64::from(i) * dt;
                }
                self.frame(dt);
            }
            panic!("still {:?}", self.orders.stage);
        }

        fn offers(&self) -> Vec<Order> {
            let offers = self.orders.offers().iter();
            offers
                .map(|&order| get(&self.world, order).clone())
                .collect()
        }
    }

    #[test]
    fn the_best_order_counts_how_fast_he_walks() {
        let order = |m, client| Draft {
            restaurant: EntityId(0),
            pickup: at(10),
            client: at(client),
            paid_m: m,
            to_pickup_m: 0.0,
        };
        let mut world = World::default();
        let offers = [order(200.0, 12), order(3000.0, 20)];
        let offers = offers.map(|order| order.spawn(&mut world)).into();
        let stage = Stage::Choosing { offers, left: None };
        let orders = Orders::new(Some(stage), random);
        let pay = |_: &World, order: &Order| if order.paid_m > 1000.0 { 40 } else { 5 };
        // 40 in 444 s against 5 in 44 s, then 40 in 58 s against 5 in 18 s.
        assert_eq!(orders.best(&world, SPEED_MPS, pay), 0);
        assert_eq!(orders.best(&world, SPEED_MPS * 10.0, pay), 1);
    }

    #[test]
    fn three_orders_come_at_once_and_the_best_is_taken_after_ten_seconds() {
        let mut game = Game::new(restaurants(&[at(10), at(30)]));
        for _ in 0..10 {
            let from = game.walker.position();
            let waited = game.until(0.1, |game| !game.orders.offers().is_empty());
            assert_ne!(game.walker.position(), from, "he wandered");
            let stands = game.walker.position();
            assert!((9.9..61.0).contains(&waited), "{waited} s");
            let offers = game.offers();
            assert_eq!((offers.len(), game.orders.routes.len()), (OFFERS, OFFERS));
            for (order, [to, on]) in offers.iter().zip(&game.orders.routes) {
                let client = order.to(&game.world);
                // Along this street the way is the distance.
                let far = |a, b| distance_m(node_world(a), node_world(b));
                assert!((order.paid_m - far(order.pickup, client)).abs() < 0.1);
                let to_pickup = distance_m(game.walker.position(), node_world(order.pickup));
                assert!((order.to_pickup_m - to_pickup).abs() < 0.1);
                assert!(CLIENT_M.contains(&far(order.pickup, client)));
                assert_eq!(on.first(), Some(&node_world(order.pickup)));
                assert_eq!(on.last(), Some(&node_world(client)));
                assert_eq!(to.last(), Some(&node_world(order.pickup)));
                assert_eq!(game.orders.name(client).unwrap().name, "ул. А");
            }
            let rate = |game: &Game, order: &Order| {
                pay(&game.world, order) as f64 / order.seconds(SPEED_MPS)
            };
            let best = offers
                .iter()
                .map(|order| rate(&game, order))
                .fold(0.0, f64::max);
            let chose = game.until(0.1, |game| game.orders.taken().is_some());
            assert!((chose - CHOOSE_S).abs() < 0.2, "{chose} s");
            let taken = get(&game.world, game.orders.taken().unwrap()).clone();
            let client = taken.to(&game.world);
            assert_eq!(
                game.world.having::<Order>().count(),
                1,
                "the others are gone"
            );
            assert_eq!(game.walker.position(), stands, "he waits for the pick");
            assert_eq!(rate(&game, &taken), best);

            let is_cooking = |game: &Game| matches!(game.orders.stage, Stage::Cooking { .. });
            game.until(0.1, is_cooking);
            assert_eq!(game.walker.position(), node_world(taken.pickup));
            let Stage::Cooking { of, .. } = game.orders.stage else {
                unreachable!()
            };
            let cooked = game.until(0.1, |game| !is_cooking(game));
            assert!(
                (cooked - of).abs() < 0.2 && of <= 30.0,
                "{cooked} of {of} s"
            );
            assert_eq!(game.orders.target(&game.world), Some(client));
            game.until(0.1, |game| !game.delivered.is_empty());
            assert_eq!(game.walker.position(), node_world(client));
            let Order { paid_m, .. } = taken;
            assert_eq!(
                std::mem::take(&mut game.delivered),
                [Delivered { client, paid_m }]
            );
            let left = game.world.having::<Order>().count() + game.world.having::<Client>().count();
            assert_eq!(left, 0);
            assert!(matches!(game.orders.stage, Stage::Waiting { .. }));
            assert!(matches!(game.walker.state, State::Idle));
        }
    }

    #[test]
    fn once_he_points_at_an_order_none_is_taken_for_him() {
        let mut game = Game::new(restaurants(&[at(10)]));
        for _ in 0..2 {
            // The next orders have their time again.
            game.until(1.0, |game| !game.orders.offers().is_empty());
            assert!(matches!(
                game.orders.stage,
                Stage::Choosing { left: Some(_), .. }
            ));
            assert!(game.orders.untime() && !game.orders.untime());
            for _ in 0..100 {
                game.frame(1.0);
            }
            assert_eq!(game.orders.offers().len(), OFFERS);
            game.orders.take(&mut game.world, 1);
            game.until(1.0, |game| game.orders.taken().is_none());
        }
    }

    /// Shops at the nodes, and their IDs, as the walker takes them.
    fn shops(nodes: &[NodeId]) -> (World, BTreeSet<EntityId>) {
        let mut world = World::default();
        let ids = nodes.iter().map(|&node| {
            let at = Position::at(node_world(node));
            world.spawn(PlaceKind::Shop.new_entity().with(at))
        });
        let ids = ids.collect();
        (world, ids)
    }

    #[test]
    fn no_orders_come_on_a_trip_to_a_shop() {
        let mut game = Game::new(restaurants(&[at(10)]));
        let (shops, wanted) = shops(&[at(39)]);
        game.walker.set_shops(&shops, Default::default());
        game.walker.speed_mps = 1.0;
        for _ in 0..5 {
            game.frame(1.0);
        }
        // The way there takes far longer than any wait.
        game.walker.set_shopping(&game.graph, Some(wanted.clone()));
        let walked = game.until(1.0, |game| {
            assert!(matches!(game.orders.stage, Stage::Waiting { .. }));
            matches!(game.walker.arrived, Some(Arrival::Shop(_)))
        });
        assert!(walked > WAIT_S.1 + CHOOSE_S, "{walked} s");
        // The wait starts there, with the cart empty.
        game.walker.set_shopping(&game.graph, None);
        let waited = game.until(0.1, |game| !game.orders.offers().is_empty());
        assert!((9.8..61.0).contains(&waited), "{waited} s");

        // Emptying the cart on the way there lets them come again.
        game.orders = Orders::new(None, random);
        game.walker = Walker::new(at(5));
        game.walker.set_shops(&shops, Default::default());
        game.walker.set_shopping(&game.graph, Some(wanted.clone()));
        game.frame(0.1);
        assert_eq!(game.walker.goal(), Some(at(39)));
        game.walker.set_shopping(&game.graph, None);
        game.until(1.0, |game| !game.orders.offers().is_empty());
    }

    #[test]
    fn orders_come_while_no_shop_can_be_reached() {
        let cut_off = node_id(9253 * 4096 + 2000, 6039 * 4096 + 3750);
        for nodes in [&[][..], &[cut_off]] {
            let (shops, wanted) = shops(nodes);
            let mut game = Game::new(restaurants(&[at(10)]));
            game.walker.set_shops(&shops, Default::default());
            game.walker.set_shopping(&game.graph, Some(wanted.clone()));
            game.until(1.0, |game| !game.orders.offers().is_empty());
        }
    }

    #[test]
    fn a_trip_to_a_shop_waits_for_the_orders_that_have_come() {
        let mut game = Game::new(restaurants(&[at(10)]));
        let (shops, wanted) = shops(&[at(39)]);
        game.walker.set_shops(&shops, Default::default());
        game.until(1.0, |game| !game.orders.offers().is_empty());
        let picked = game.orders.offers()[2];
        game.walker.set_shopping(&game.graph, Some(wanted));
        game.frame(0.1);
        assert_eq!(game.walker.goal(), None);
        game.orders.take(&mut game.world, 2);
        assert_eq!(game.orders.taken(), Some(picked));
        game.until(1.0, |game| {
            assert_ne!(game.walker.goal(), Some(at(39)));
            !game.delivered.is_empty()
        });
        game.frame(0.1);
        assert_eq!(game.walker.goal(), Some(at(39)));
    }

    #[test]
    fn only_restaurants_he_can_get_to_have_orders() {
        let cut_off = node_id(9253 * 4096 + 2000, 6039 * 4096 + 3750);
        let mut game = Game::new(restaurants(&[cut_off, at(20)]));
        game.until(1.0, |game| !game.orders.offers().is_empty());
        assert!(game.offers().iter().all(|order| order.pickup == at(20)));

        // The end of the street is closed: no client lives there and its restaurant has no orders.
        let mut world = conditions::areas();
        let end = world.area_at(node_world(at(39))).unwrap();
        world.set_conditions(end, vec![Condition::GoalsCompleted(1)]);
        let locks = Rc::new(Locks::new(&world, 0, BTreeSet::new()));
        let mut game = Game::new(restaurants(&[at(2), at(39)]));
        game.walker.set_locks(&game.graph, locks.clone());
        for _ in 0..10 {
            game.until(1.0, |game| !game.orders.offers().is_empty());
            for order in game.offers() {
                let client = order.to(&game.world);
                assert!(order.pickup == at(2) && !locks.is_closed(client));
            }
            game.orders = Orders::new(None, random);
        }

        // With none in reach he waits, and tries again.
        let mut game = Game::new(restaurants(&[cut_off]));
        for _ in 0..500 {
            game.frame(1.0);
            assert!(matches!(game.orders.stage, Stage::Waiting { .. }));
        }
        game.world = restaurants(&[at(20)]);
        game.until(1.0, |game| !game.orders.offers().is_empty());
    }

    #[test]
    fn an_order_with_no_route_any_more_is_dropped() {
        let mut game = Game::new(restaurants(&[at(20)]));
        game.until(1.0, |game| !game.orders.offers().is_empty());
        game.orders.take(&mut game.world, 0);
        let id = game.orders.taken().unwrap().id();
        let mut order = game.world.get(id).unwrap().get::<Order>().unwrap().clone();
        order.pickup = node_id(9253 * 4096 + 2000, 6039 * 4096 + 3750);
        game.world.get_mut(id).unwrap().set(order);
        game.until(0.0, |game| game.orders.taken().is_none());
        assert!(game.delivered.is_empty() && game.world.get(id).is_none());
    }

    #[test]
    fn every_stage_survives_a_save() {
        let mut world = World::default();
        let mut order = |i: u64| {
            let draft = Draft {
                restaurant: EntityId(7 + i),
                pickup: at(3),
                client: at(9),
                paid_m: 321.5,
                to_pickup_m: 0.0,
            };
            draft.spawn(&mut world)
        };
        let stages = [
            Stage::Waiting { left: 12.5 },
            Stage::Choosing {
                offers: vec![order(0), order(1), order(2)],
                left: Some(0.0),
            },
            Stage::Choosing {
                offers: vec![order(0), order(1), order(2)],
                left: None,
            },
            Stage::Fetching(order(0)),
            Stage::Cooking {
                order: order(0),
                left: 3.0,
                of: 9.0,
            },
            Stage::Delivering(order(0)),
        ];
        for stage in stages {
            let json = stage_json(&world, &stage);
            let mut loaded = World::default();
            let again = parse_stage(&json, &mut loaded).unwrap();
            assert_eq!(stage_json(&loaded, &again), json);
            assert_eq!(nodes(&loaded, &again), nodes(&world, &stage));
        }
        for bad in [
            "null",
            r#"{"stage": "waiting"}"#,
            r#"{"stage": "waiting", "left": -1}"#,
            r#"{"stage": "waiting", "left": 61}"#,
            r#"{"stage": "choosing", "left": 5, "offers": []}"#,
            r#"{"stage": "delivering", "order": {"restaurant": 1, "pickup": 5}}"#,
            r#"{"stage": "sleeping"}"#,
        ] {
            let (json, mut world) = (serde_json::from_str(bad).unwrap(), World::default());
            assert_eq!(parse_stage(&json, &mut world), None, "{bad}");
            assert_eq!(world, World::default(), "{bad}");
        }
    }
}
