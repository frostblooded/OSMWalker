//! The player walking on his own: he gets a goal (from `orders`), finds a route there (loading the
//! z14 tiles the search stops at, like the debug Pathfind), walks it at `speed_mps`, and on arrival
//! gets the next goal, or goes to the nearest shop when a trip there is queued and he has no order.
//! While he waits for orders he wanders: he takes a random street at every crossing, at half speed.
//! Rail edges are never walked.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use crate::cell::{NodeId, RoadClass};
use crate::conditions::Locks;
use crate::entity::{EntityId, World};
use crate::graph::{StreetGraph, closest_point, distance_m, node_world};
use crate::mesh::GraphFilter;
use crate::pathfind::{CellState, Loader, PathSettings, Run, Step, TILE_LIMIT};
use crate::places::PlaceKind;
use crate::route::{Path, Stop, snap, snap_cells};
use crate::{TileId, world_lat_lon};

/// Walking pace in real life (1.4 m/s) times 5: the game runs about five times faster.
pub const SPEED_MPS: f64 = 1.4 * 5.0;
/// He starts on a node or a saved point of an edge and ends on a node, so the snaps only need to
/// find the edges right there.
pub const SNAP_M: f64 = 1.0;
/// How far from a shop or restaurant the node he walks to for it may be.
pub const SHOP_RADIUS_M: f64 = 300.0;

/// Every road but rail.
pub fn filter() -> GraphFilter {
    let mut filter = GraphFilter::default();
    filter.classes[RoadClass::Rail as usize] = false;
    filter
}

/// Whether `n` has a link he may walk.
pub fn walkable(graph: &StreetGraph, n: NodeId) -> bool {
    graph.links(n).any(|(_, _, class)| class != RoadClass::Rail)
}

/// The links of `n` he may walk, with their street names.
fn walkable_links(graph: &StreetGraph, n: NodeId) -> impl Iterator<Item = (NodeId, &str)> {
    graph
        .neighbors(n)
        .filter(move |&(m, _)| graph.edge(n, m).is_some_and(|e| e.2 != RoadClass::Rail))
}

/// The nearer end of the walkable edge within `SNAP_M` of `position`.
fn nearest_end(graph: &StreetGraph, position: (f64, f64)) -> Option<NodeId> {
    let (a, b) = snap(graph, position, &filter(), SNAP_M)?.edge;
    let away = |n| distance_m(position, node_world(n));
    Some(if away(b) < away(a) { b } else { a })
}

/// An unfinished `open_nodes`.
pub struct Search {
    seen: HashSet<NodeId>,
    /// Those seen, `from` first; the ones before `next` have had their links followed.
    nodes: Vec<NodeId>,
    next: usize,
    open: Vec<NodeId>,
}

/// The nodes he can walk to from `from` over loaded streets without entering a closed area, those
/// inside one left out: picking among them never gives a goal behind a closed area. Follows the
/// links of at most `max` nodes; None when there are more, and then the next call goes on from
/// `search`.
pub fn open_nodes(
    graph: &StreetGraph,
    from: NodeId,
    locks: &Locks,
    search: &mut Option<Search>,
    max: usize,
) -> Option<Vec<NodeId>> {
    let mut at = search
        .take()
        .filter(|search| search.nodes[0] == from)
        .unwrap_or_else(|| Search {
            seen: HashSet::from([from]),
            nodes: vec![from],
            next: 0,
            open: Vec::new(),
        });
    for _ in 0..max {
        let Some(&id) = at.nodes.get(at.next) else {
            return Some(at.open);
        };
        at.next += 1;
        if !locks.is_closed(id) {
            at.open.push(id);
        }
        for (n, _, class) in graph.links(id) {
            let enters = locks.is_closed(n) && !locks.is_closed(id);
            if class != RoadClass::Rail && !enters && at.seen.insert(n) {
                at.nodes.push(n);
            }
        }
    }
    *search = Some(at);
    None
}

/// The largest set of nodes outside closed areas, joined by walkable links, that has one of `near`
/// in it. He spawns in it: on a small fragment cut off from the other streets he would never find a
/// route.
pub fn largest_part(graph: &StreetGraph, near: &[NodeId], locks: &Locks) -> HashSet<NodeId> {
    let is_open = |n| !locks.is_closed(n);
    let mut seen = HashSet::new();
    let mut largest = Vec::new();
    for &start in near.iter().filter(|&&n| walkable(graph, n) && is_open(n)) {
        if !seen.insert(start) {
            continue;
        }
        let mut part = vec![start];
        let mut next = 0;
        while next < part.len() {
            for (n, _, class) in graph.links(part[next]) {
                if class != RoadClass::Rail && is_open(n) && seen.insert(n) {
                    part.push(n);
                }
            }
            next += 1;
        }
        if part.len() > largest.len() {
            largest = part;
        }
    }
    largest.into_iter().collect()
}

/// Whether a cell within `radius_m` of `world` is still loading. Those not requested, or failed before,
/// are added to `fetch`, each once per `asked`.
pub fn cells_load(
    world: (f64, f64),
    radius_m: f64,
    state: impl Fn(TileId) -> CellState,
    asked: &mut HashSet<TileId>,
    fetch: &mut Vec<TileId>,
) -> bool {
    let mut waiting = false;
    for tile in snap_cells(world, radius_m) {
        waiting |= match state(tile) {
            CellState::InGraph => false,
            CellState::Loading => true,
            CellState::NotRequested | CellState::Failed => {
                let asks = asked.insert(tile);
                fetch.extend(asks.then_some(tile));
                asks
            }
        };
    }
    waiting
}

/// The node he walks to for a shop or restaurant at `world`: the nearest within `SHOP_RADIUS_M`, but
/// not on a fragment cut off from the other streets there.
pub fn node_at(graph: &StreetGraph, world: (f64, f64), locks: &Locks) -> Option<NodeId> {
    let mut near = graph.nodes_within(world, SHOP_RADIUS_M);
    // Nearest first, which also decides between parts of the same size.
    let off = |&n: &NodeId| distance_m(node_world(n), world);
    near.sort_by(|a, b| off(a).total_cmp(&off(b)));
    let part = largest_part(graph, &near, locks);
    near.into_iter().find(|n| part.contains(n))
}

#[derive(Debug)]
pub enum State {
    /// No goal he can reach yet.
    Idle,
    /// No goal, on the edge from `at` to `to`; `stands` moves along it.
    Wandering { to: NodeId },
    /// Standing still while the route to the goal is searched and its tiles load.
    Searching {
        goal: Goal,
        loader: Box<Loader>,
        run: Run,
    },
    /// On `path`, `walked_m` metres along it.
    Walking {
        goal: Goal,
        path: Path,
        walked_m: f64,
    },
}

#[derive(Debug)]
pub struct Goal {
    pub node: NodeId,
    /// `goal_text` of `node`, worked out when it is picked and again once he walks and
    /// `name_cells` have loaded or failed.
    pub name: GoalName,
    /// The z14 cells within `NAME_RADIUS_M` of `node` that were not loaded at the pick; cleared
    /// once all have loaded or failed.
    pub name_cells: Vec<TileId>,
    /// The share of the way he had walked before this route: 0, or after `resume` the saved one.
    progress_from: f64,
    /// The shop whose node it is; reaching it ends his trip there.
    shop: Option<EntityId>,
}

/// His trip to a shop, which he starts once he has no other goal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Trip {
    #[default]
    None,
    Queued,
    /// This shop is his goal.
    Going(EntityId),
}

/// What an `update` reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrival {
    /// A goal he was given.
    Goal,
    Shop(EntityId),
}

/// What he has tried for his queued trip since the last goal he reached.
#[derive(Debug, Default)]
struct Tries {
    /// The shops with no street near them or no route there.
    shops: Vec<EntityId>,
    /// The tiles requested to find the streets near a shop: each once, also one that failed before.
    tiles: HashSet<TileId>,
}

/// How `GoalName::name` relates to the goal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GoalKind {
    /// Its street, or its latitude and longitude.
    At,
    /// The nearest street.
    Near,
    /// The nearest place.
    In,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GoalName {
    pub kind: GoalKind,
    pub name: String,
}

#[derive(Debug)]
pub struct Walker {
    /// The node he last stood on; after `resume` the one nearest to him.
    pub at: NodeId,
    /// Where he is when not walking to a goal, as a world fraction: on `at`, or after `resume` or
    /// wandering anywhere on an edge of it.
    stands: (f64, f64),
    pub state: State,
    /// Most tiles one goal's search may request.
    pub tile_limit: usize,
    /// Set on exactly the `update` that reached the goal.
    pub arrived: Option<Arrival>,
    /// The placed shops, as world fractions.
    shops: Vec<(EntityId, (f64, f64))>,
    /// The shops his trip may go to.
    wanted: BTreeSet<EntityId>,
    /// Set from when a trip to a shop is queued until he gets there.
    tries: Option<Tries>,
    /// He has an order or some to pick from, which come before a queued trip.
    pub has_order: bool,
    /// The random numbers he wanders by while he has no goal; None while he stands still then.
    pub wanders: Option<fn() -> u32>,
    /// How fast he walks to a goal: `SPEED_MPS`, changed by his items. He wanders at half of it.
    pub speed_mps: f64,
    /// The areas still closed to his goals and routes, the goals he has reached and what he bought.
    pub locks: Rc<Locks>,
}

impl State {
    fn goal(&self) -> Option<&Goal> {
        match self {
            State::Idle | State::Wandering { .. } => None,
            State::Searching { goal, .. } | State::Walking { goal, .. } => Some(goal),
        }
    }
}

/// What a save keeps of a `Walker`; `resume`, `set_locks` and `set_shops` take it back.
pub struct Kept {
    pub position: (f64, f64),
    /// While he wanders the node he is walking to, for `wander_on`.
    pub goal: Option<NodeId>,
    pub progress: f64,
    pub goals: u64,
    pub bought_areas: BTreeSet<usize>,
    pub trip: Trip,
}

impl Walker {
    /// What a save has to keep. Every field is listed, with no `..`, so a new one doesn't compile
    /// until it is either kept or named here as something a reload gets back without the save.
    pub fn kept(&self) -> Kept {
        let Walker {
            // `resume` finds the nearest node again.
            at: _,
            locks,
            // In `position`, `goal` and `progress`.
            stands: _,
            state: _,
            // Set at the start, or for one frame only.
            tile_limit: _,
            arrived: _,
            // From the shops' own file.
            shops: _,
            // From the saved cart.
            wanted: _,
            // In `trip`; the shops may be tried again.
            tries: _,
            // From the saved order.
            has_order: _,
            wanders: _,
            // From the items he has.
            speed_mps: _,
        } = self;
        let node = |goal: &Goal| {
            let Goal {
                node,
                // In `progress`.
                progress_from: _,
                // Worked out again from the node.
                name: _,
                name_cells: _,
                // In `trip`.
                shop: _,
            } = goal;
            *node
        };
        Kept {
            position: self.position(),
            goal: match self.state {
                State::Wandering { to } => Some(to),
                _ => self.state.goal().map(node),
            },
            progress: self.progress(),
            goals: locks.goals(),
            bought_areas: locks.bought().clone(),
            trip: self.trip(),
        }
    }

    pub fn new(at: NodeId) -> Self {
        Walker {
            at,
            stands: node_world(at),
            state: State::Idle,
            tile_limit: TILE_LIMIT,
            arrived: None,
            shops: Vec::new(),
            wanted: BTreeSet::new(),
            tries: None,
            has_order: false,
            wanders: None,
            speed_mps: SPEED_MPS,
            locks: Rc::default(),
        }
    }

    /// Takes `locks`, right after `new` or `resume`; a goal in a closed area is dropped,
    /// another named again: `locks` has the areas' shown names.
    pub fn set_locks(&mut self, graph: &StreetGraph, locks: Rc<Locks>) {
        if let State::Searching { goal, .. } | State::Walking { goal, .. } = &mut self.state {
            if locks.is_closed(goal.node) {
                self.state = State::Idle;
            } else if goal.shop.is_none() {
                goal.name = goal_text(graph, goal.node, &locks);
            }
        }
        self.locks = locks;
    }

    /// Takes the shops and, after `resume`, the saved `trip`: his goal is the shop it was, and a trip
    /// that lost its goal or its shop is queued again. It may go to any shop until `set_shopping` says
    /// which.
    pub fn set_shops(&mut self, world: &World, trip: Trip) {
        self.shops = PlaceKind::Shop.placed(world).collect();
        self.wanted = self.shops.iter().map(|&(id, _)| id).collect();
        self.tries = (trip != Trip::None).then(Tries::default);
        if let Trip::Going(shop) = trip {
            if self.wanted.contains(&shop) {
                self.head_for_shop(shop);
            } else {
                self.state = State::Idle;
            }
        }
    }

    /// Makes his goal, if he has one, that of his trip to `shop`.
    fn head_for_shop(&mut self, shop: EntityId) {
        if let State::Searching { goal, .. } | State::Walking { goal, .. } = &mut self.state {
            goal.shop = Some(shop);
            goal.name = GoalName {
                kind: GoalKind::At,
                name: "Shop".to_string(),
            };
            goal.name_cells.clear();
        }
    }

    pub fn trip(&self) -> Trip {
        match (self.state.goal(), &self.tries) {
            (
                Some(Goal {
                    shop: Some(shop), ..
                }),
                _,
            ) => Trip::Going(*shop),
            (_, Some(_)) => Trip::Queued,
            (_, None) => Trip::None,
        }
    }

    /// Queues a trip to the nearest of the `wanted` shops, if he has none yet; None when he wants
    /// nothing. One that is running to any other shop ends, and leaves him where he stands.
    pub fn set_shopping(&mut self, graph: &StreetGraph, wanted: Option<BTreeSet<EntityId>>) {
        if wanted.is_some() {
            self.tries.get_or_insert_default();
        } else {
            self.tries = None;
        }
        self.wanted = wanted.unwrap_or_default();
        if matches!(self.trip(), Trip::Going(shop) if !self.wanted.contains(&shop)) {
            self.stands = self.position();
            self.at = nearest_end(graph, self.stands).unwrap_or(self.at);
            self.state = State::Idle;
        }
    }

    /// His trip to a shop comes before any order: he is on the way, or a shop is left to try.
    pub fn shops_first(&self) -> bool {
        let untried = |tries: &Tries| {
            let mut shops = self.open_shops();
            shops.any(|(id, _)| self.wanted.contains(&id) && !tries.shops.contains(&id))
        };
        matches!(self.trip(), Trip::Going(_))
            || (!self.has_order && self.tries.as_ref().is_some_and(untried))
    }

    /// The placed shops outside closed areas, as world fractions.
    pub fn open_shops(&self) -> impl Iterator<Item = (EntityId, (f64, f64))> {
        let shops = self.shops.iter().copied();
        shops.filter(|&(_, world)| !self.locks.is_closed_at(world))
    }

    pub fn goal(&self) -> Option<NodeId> {
        self.state.goal().map(|goal| goal.node)
    }

    pub fn goal_name(&self) -> Option<&GoalName> {
        self.state.goal().map(|goal| &goal.name)
    }

    /// Goes on from a save: standing at `position`, on his way to `goal` with `progress` of it
    /// behind him. None when no walkable edge is within `SNAP_M` of `position`.
    /// The route he had to `goal` may cross any number of tiles loaded before, so its search has no
    /// tile limit.
    pub fn resume(
        graph: &StreetGraph,
        position: (f64, f64),
        goal: Option<NodeId>,
        progress: f64,
    ) -> Option<Self> {
        let mut walker = Walker::new(nearest_end(graph, position)?);
        walker.stands = position;
        if let Some(goal) = goal {
            walker.set_goal(graph, goal, progress, usize::MAX);
        }
        Some(walker)
    }

    /// After `resume`, goes on wandering to `to` when that is an end of the edge he stands on.
    pub fn wander_on(&mut self, graph: &StreetGraph, to: NodeId) {
        if let Some((a, b)) = snap(graph, self.stands, &filter(), SNAP_M).map(|snap| snap.edge)
            && (a == to || b == to)
        {
            self.at = if a == to { b } else { a };
            self.state = State::Wandering { to };
        }
    }

    /// Wanders `m` metres on, first to `to` when he was on the way there.
    fn wander(&mut self, graph: &StreetGraph, random: fn() -> u32, mut m: f64, to: Option<NodeId>) {
        let mut next = to.or_else(|| {
            if self.stands == node_world(self.at) {
                self.turn(graph, random, None)
            } else {
                Some(self.at)
            }
        });
        while let Some(to) = next {
            let (from, end) = (self.stands, node_world(to));
            let left = distance_m(from, end);
            if m < left {
                self.stands = point_along(&[from, end], m).0;
                self.state = State::Wandering { to };
                return;
            }
            m -= left;
            self.stands = end;
            let came_from = std::mem::replace(&mut self.at, to);
            next = self.turn(graph, random, Some(came_from));
        }
    }

    /// A random neighbour of `at` he may walk to; he turns back only at a dead end.
    fn turn(
        &self,
        graph: &StreetGraph,
        random: fn() -> u32,
        came_from: Option<NodeId>,
    ) -> Option<NodeId> {
        let closed = |n| self.locks.is_closed(n) && !self.locks.is_closed(self.at);
        let mut ways: Vec<NodeId> = walkable_links(graph, self.at)
            .map(|(n, _)| n)
            .filter(|&n| !closed(n))
            .collect();
        if ways.len() > 1 {
            ways.retain(|&n| Some(n) != came_from);
        }
        let i = (random() as usize).checked_rem(ways.len())?;
        Some(ways[i])
    }

    /// Takes `node` as his goal, names it and starts the search for a route there from where he
    /// stands, which may request `tile_limit` tiles.
    fn set_goal(
        &mut self,
        graph: &StreetGraph,
        node: NodeId,
        progress_from: f64,
        tile_limit: usize,
    ) {
        let settings = PathSettings {
            snap_m: SNAP_M,
            filter: filter(),
            tile_limit,
        };
        let ends = [self.stands, node_world(node)];
        self.state = State::Searching {
            goal: Goal {
                node,
                name: goal_text(graph, node, &self.locks),
                name_cells: snap_cells(node_world(node), NAME_RADIUS_M)
                    .into_iter()
                    .filter(|&t| !graph.has_cell(t))
                    .collect(),
                progress_from,
                shop: None,
            },
            loader: Box::new(Loader::new(settings, ends)),
            run: Run::default(),
        };
    }

    /// For a queued trip, takes the nearest open one of the wanted shops not tried yet as his goal
    /// (`node_at`). The cells around the shop must load or fail first: true while he waits for them,
    /// with the ones to request added to `fetch`. When no shop is left he stays idle, to try them all
    /// again after his next goal.
    fn take_shop(
        &mut self,
        graph: &StreetGraph,
        state: impl Fn(TileId) -> CellState,
        fetch: &mut Vec<TileId>,
    ) -> bool {
        let Some(mut tries) = self.tries.take() else {
            return false;
        };
        let mut shops: Vec<_> = self.open_shops().collect();
        shops.retain(|(id, _)| self.wanted.contains(id) && !tries.shops.contains(id));
        let away = |world| distance_m(self.stands, world);
        shops.sort_by(|a, b| away(a.1).total_cmp(&away(b.1)));

        let mut waiting = false;
        let mut found = None;
        for (id, world) in shops {
            waiting = cells_load(world, SHOP_RADIUS_M, &state, &mut tries.tiles, fetch);
            if waiting {
                break;
            }
            // Whether or not he gets there: reaching a goal clears it.
            tries.shops.push(id);
            found = node_at(graph, world, &self.locks).map(|node| (id, node));
            if found.is_some() {
                break;
            }
        }
        self.tries = Some(tries);
        if let Some((shop, node)) = found {
            self.set_goal(graph, node, 0.0, self.tile_limit);
            self.head_for_shop(shop);
        }
        waiting
    }

    /// One frame `dt` seconds long: steps the search or walks on. Once idle (at the start, on
    /// arrival, or when a goal could not be reached) it takes a shop if a trip is queued and he has no order, else asks
    /// `pick` for the next goal, and with none he may wander. `state` gives any z14 tile's state;
    /// returns the tiles to request now.
    pub fn update(
        &mut self,
        graph: &StreetGraph,
        state: impl Fn(TileId) -> CellState,
        dt: f64,
        pick: impl FnOnce(&StreetGraph, NodeId) -> Option<NodeId>,
    ) -> Vec<TileId> {
        let mut fetch = Vec::new();
        self.arrived = None;
        let mut wandered_to = None;
        // Idle, unless an arm puts a state back.
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => {}
            State::Wandering { to } => wandered_to = Some(to),
            State::Searching {
                goal,
                mut loader,
                mut run,
            } => {
                let closed = |n| self.locks.is_closed(n);
                let step = loader.step_avoiding(graph, &state, &mut run, &closed);
                if step == Step::Done {
                    // Idle with no route, budget, tile limit or a tile that failed twice.
                    if let Some(path) = run.path.take().filter(|p| p.stop == Stop::Arrived) {
                        self.state = State::Walking {
                            goal,
                            path,
                            walked_m: 0.0,
                        };
                    }
                } else {
                    if let Step::Fetch(tiles) = step {
                        fetch = tiles;
                    }
                    self.state = State::Searching { goal, loader, run };
                }
            }
            State::Walking {
                goal,
                path,
                walked_m,
            } => {
                let walked_m = walked_m + self.speed_mps * dt;
                if walked_m >= path.length_m {
                    self.at = goal.node;
                    self.stands = node_world(goal.node);
                    if let Some(shop) = goal.shop {
                        self.arrived = Some(Arrival::Shop(shop));
                        self.tries = None;
                    } else {
                        self.arrived = Some(Arrival::Goal);
                        self.tries = self.tries.take().map(|_| Tries::default());
                    }
                } else {
                    self.state = State::Walking {
                        goal,
                        path,
                        walked_m,
                    };
                }
            }
        }
        let waiting = matches!(self.state, State::Idle) && !self.has_order && {
            self.take_shop(graph, &state, &mut fetch)
        };
        if matches!(self.state, State::Idle)
            && !waiting
            && let Some(goal) = pick(graph, self.at)
        {
            self.set_goal(graph, goal, 0.0, self.tile_limit);
        }
        if matches!(self.state, State::Idle)
            && let Some(random) = self.wanders
        {
            self.wander(graph, random, self.speed_mps / 2.0 * dt, wandered_to);
        }
        // Once the route search is over, the name cells load and the goal is named again.
        if let State::Walking { goal, .. } = &mut self.state
            && !goal.name_cells.is_empty()
        {
            let mut waiting = false;
            for &tile in &goal.name_cells {
                match state(tile) {
                    CellState::NotRequested => {
                        fetch.push(tile);
                        waiting = true;
                    }
                    CellState::Loading => waiting = true,
                    CellState::InGraph | CellState::Failed => {}
                }
            }
            if !waiting {
                goal.name = goal_text(graph, goal.node, &self.locks);
                goal.name_cells.clear();
            }
        }
        fetch
    }

    /// Where he is now, as a world fraction.
    pub fn position(&self) -> (f64, f64) {
        match &self.state {
            State::Walking { path, walked_m, .. } => point_along(&path.points, *walked_m).0,
            _ => self.stands,
        }
    }

    /// The rest of the route, from where he is to the goal; empty when not walking.
    pub fn remaining(&self) -> Vec<(f64, f64)> {
        match &self.state {
            State::Walking { path, walked_m, .. } => {
                let (at, i) = point_along(&path.points, *walked_m);
                std::iter::once(at)
                    .chain(path.points.iter().skip(i + 1).copied())
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Metres of route left; None when not walking.
    pub fn remaining_m(&self) -> Option<f64> {
        match &self.state {
            State::Walking { path, walked_m, .. } => Some((path.length_m - walked_m).max(0.0)),
            _ => None,
        }
    }

    /// The share of the way to the goal behind him, 0 to 1; a reload goes on from it.
    pub fn progress(&self) -> f64 {
        let from = self.state.goal().map_or(0.0, |goal| goal.progress_from);
        match &self.state {
            State::Walking { path, walked_m, .. } if path.length_m > 0.0 => {
                from + (1.0 - from) * (walked_m / path.length_m).min(1.0)
            }
            _ => from,
        }
    }
}

/// The point `m` metres along `points`, and the index of the segment it is on (past the end:
/// the last point and index).
pub fn point_along(points: &[(f64, f64)], m: f64) -> ((f64, f64), usize) {
    let mut left = m.max(0.0);
    for (i, w) in points.windows(2).enumerate() {
        let d = distance_m(w[0], w[1]);
        if left < d {
            let t = left / d;
            let at = (
                w[0].0 + t * (w[1].0 - w[0].0),
                w[0].1 + t * (w[1].1 - w[0].1),
            );
            return (at, i);
        }
        left -= d;
    }
    (
        points.last().copied().unwrap_or_default(),
        points.len().saturating_sub(1),
    )
}

/// How far `goal_text` looks for a street name: walked along unnamed paths, then straight out.
pub const NAME_RADIUS_M: f64 = 100.0;
/// How far `goal_text` looks for a place point (neighbourhood, suburb…); a loaded cell knows
/// those up to about a cell (1.8 km in Sofia) past its edges.
pub const PLACE_RADIUS_M: f64 = 2000.0;

/// A walkable street name at `goal`, else the first one its unnamed paths reach within
/// `NAME_RADIUS_M` (both `At`), else the nearest named street that close (`Near`), else the
/// area that contains it as `locks` shows it, or outside Sofia municipality the nearest place within
/// `PLACE_RADIUS_M` (both `In`), else its latitude and longitude (`At`).
pub fn goal_text(graph: &StreetGraph, goal: NodeId, locks: &Locks) -> GoalName {
    let named = |kind, name: &str| GoalName {
        kind,
        name: name.to_string(),
    };
    if let Some(name) = name_along_paths(graph, goal) {
        return named(GoalKind::At, name);
    }
    if let Some(name) = name_nearby(graph, node_world(goal)) {
        return named(GoalKind::Near, name);
    }
    let world = node_world(goal);
    let area = locks.area_name(world);
    if let Some(place) = area.or_else(|| graph.nearest_place(world, PLACE_RADIUS_M)) {
        return named(GoalKind::In, place);
    }
    let (lat, lon) = world_lat_lon(world);
    named(GoalKind::At, &format!("{lat:.5}, {lon:.5}"))
}

/// Breadth-first out of `goal` over unnamed walkable edges, at most `NAME_RADIUS_M` walked: the
/// first ring of nodes with a named walkable edge gives its smallest name.
fn name_along_paths(graph: &StreetGraph, goal: NodeId) -> Option<&str> {
    let mut walked = HashMap::from([(goal, 0.0)]);
    let mut ring = vec![goal];
    while !ring.is_empty() {
        let mut best: Option<&str> = None;
        let mut next = Vec::new();
        for &n in &ring {
            for (m, name) in walkable_links(graph, n) {
                if !name.is_empty() {
                    best = Some(best.map_or(name, |b| b.min(name)));
                    continue;
                }
                let d = walked[&n] + distance_m(node_world(n), node_world(m));
                if d <= NAME_RADIUS_M && !walked.contains_key(&m) {
                    walked.insert(m, d);
                    next.push(m);
                }
            }
        }
        if best.is_some() {
            return best;
        }
        ring = next;
    }
    None
}

/// The name of the closest named walkable edge within `NAME_RADIUS_M` of `world`.
fn name_nearby(graph: &StreetGraph, world: (f64, f64)) -> Option<&str> {
    let mut best: Option<(f64, &str)> = None;
    for tile in snap_cells(world, NAME_RADIUS_M) {
        for &n in graph.cell_nodes(tile) {
            for (m, name) in walkable_links(graph, n) {
                if name.is_empty() {
                    continue;
                }
                let d = distance_m(world, closest_point(world, node_world(n), node_world(m)));
                if d <= NAME_RADIUS_M && best.is_none_or(|b| (d, name) < b) {
                    best = Some((d, name));
                }
            }
        }
    }
    best.map(|(_, name)| name)
}

/// Whole metres under a kilometre, else kilometres with 2 decimals.
pub fn distance_text(m: f64) -> String {
    if m.round() < 1000.0 {
        format!("{m:.0} m")
    } else {
        format!("{:.2} km", m / 1000.0)
    }
}

/// How long `m` metres take at `speed_mps`.
pub fn time_text(m: f64, speed_mps: f64) -> String {
    duration_text(m / speed_mps)
}

/// To the nearest minute.
pub fn duration_text(seconds: f64) -> String {
    if seconds < 60.0 {
        "<1 min".to_string()
    } else {
        format!("{} min", (seconds / 60.0).round())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Cell, Place, Way, node_id};
    use crate::conditions::{self, Condition};
    use crate::entity::Position;
    use crate::player::{self, PLAYER};

    const CELL: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };

    /// The node `x`, `y` z18 pixels from `CELL`'s corner.
    fn at(x: i64, y: i64) -> NodeId {
        node_id(CELL.x as i64 * 4096 + x, CELL.y as i64 * 4096 + y)
    }

    fn way(class: RoadClass, name: &str, nodes: Vec<NodeId>) -> Way {
        Way {
            name: name.to_string(),
            level: 0,
            class,
            nodes,
        }
    }

    fn graph_of(cells: Vec<(TileId, Vec<Way>)>) -> StreetGraph {
        let mut graph = StreetGraph::default();
        for (tile, ways) in cells {
            graph.add_cell(Cell {
                places: Vec::new(),
                tile,
                ways,
            });
        }
        graph
    }

    fn name_cells(walker: &Walker) -> &[TileId] {
        &walker.state.goal().expect("a goal").name_cells
    }

    fn goal_name(kind: GoalKind, name: &str) -> GoalName {
        GoalName {
            kind,
            name: name.to_string(),
        }
    }

    /// Only `CELL` loaded; every other tile not requested.
    fn only_cell(t: TileId) -> CellState {
        if t == CELL {
            CellState::InGraph
        } else {
            CellState::NotRequested
        }
    }

    #[test]
    fn point_along_walks_segments() {
        let (a, b, c) = (
            node_world(at(0, 0)),
            node_world(at(100, 0)),
            node_world(at(100, 100)),
        );
        let points = [a, b, c];
        let ab = distance_m(a, b);
        let bc = distance_m(b, c);
        assert_eq!(point_along(&points, 0.0), (a, 0));
        let (mid, i) = point_along(&points, ab / 2.0);
        assert_eq!(i, 0);
        assert!((distance_m(a, mid) - ab / 2.0).abs() < 1e-6);
        // At the joint it is on the next segment.
        let (joint, i) = point_along(&points, ab);
        assert_eq!(i, 1);
        assert!(distance_m(joint, b) < 1e-6);
        assert_eq!(point_along(&points, ab + bc + 5.0), (c, 2));
        assert_eq!(point_along(&[], 3.0), ((0.0, 0.0), 0));
    }

    fn all_open(graph: &StreetGraph, from: NodeId, locks: &Locks) -> Vec<NodeId> {
        open_nodes(graph, from, locks, &mut None, usize::MAX).unwrap()
    }

    #[test]
    fn a_search_over_several_frames_finds_the_same_and_starts_again_elsewhere() {
        let street: Vec<NodeId> = (1..40).map(|i| at(100 * i, 3000)).collect();
        let graph = graph_of(vec![(
            CELL,
            vec![way(RoadClass::Minor, "", street.clone())],
        )]);
        let (locks, mut search) = (Locks::default(), None);
        let mut step = |from| open_nodes(&graph, from, &locks, &mut search, 10);
        assert_eq!(step(street[20]), None);
        for _ in 0..3 {
            assert_eq!(step(street[0]), None);
        }
        assert_eq!(step(street[0]), Some(street.clone()));
        assert!(search.is_none());
    }

    #[test]
    fn a_closed_area_is_no_goal_until_enough_goals_open_it() {
        // One street through several of Sofia's areas; the one at its end is closed at first.
        let street: Vec<NodeId> = (1..40).map(|i| at(100 * i, 3000)).collect();
        let graph = graph_of(vec![(
            CELL,
            vec![way(RoadClass::Minor, "", street.clone())],
        )]);
        let (first, last) = (street[0], street[street.len() - 1]);
        let mut world = conditions::areas();
        let end = world.area_at(node_world(last)).unwrap();
        world.set_conditions(end, vec![Condition::GoalsCompleted(1)]);
        world.set_area_name(world.area_at(node_world(street[1])).unwrap(), "Нов");
        let locks = Rc::new(Locks::new(&world, 0, BTreeSet::new()));
        let closed = street.iter().position(|&n| locks.is_closed(n)).unwrap();
        assert!(closed > 1 && locks.is_closed(last) && locks.any_closed());
        assert_eq!(all_open(&graph, first, &locks), street[..closed]);
        // He spawns on the open part, and nowhere when only closed streets are near.
        let open_part = street[..closed].iter().copied().collect();
        assert_eq!(largest_part(&graph, &street, &locks), open_part);
        assert!(largest_part(&graph, &[last], &locks).is_empty());
        // From inside he may walk out.
        assert!(all_open(&graph, last, &locks).contains(&first));

        // A saved goal in a closed area is dropped, an open one kept.
        let resumed = |goal| {
            let mut walker = Walker::resume(&graph, node_world(first), Some(goal), 0.0).unwrap();
            walker.set_locks(&graph, locks.clone());
            walker
        };
        let mut walker = resumed(last);
        assert_eq!(walker.goal(), None);
        assert!(matches!(walker.state, State::Idle));
        let kept = resumed(street[1]);
        assert_eq!(kept.goal(), Some(street[1]));
        // Under the name the area was given.
        assert_eq!(kept.goal_name(), Some(&goal_name(GoalKind::In, "Нов")));

        // Picked anyway, it has no route.
        walker.update(&graph, only_cell, 0.0, |_, _| Some(last));
        walker.update(&graph, only_cell, 0.0, |_, _| None);
        assert!(!matches!(walker.state, State::Walking { .. }));

        // The first goal he reaches opens it, in time for the next pick.
        let mut walker = resumed(street[1]);
        let mut picks = Vec::new();
        for _ in 0..3 {
            walker.update(&graph, only_cell, 1000.0, |graph, from| {
                locks.goal_reached();
                picks = all_open(graph, from, &locks);
                Some(last)
            });
        }
        assert_eq!((locks.goals(), locks.any_closed()), (1, false));
        assert_eq!(picks.len(), street.len());
        assert_eq!(walker.goal(), Some(last));
    }

    #[test]
    fn he_picks_goals_in_an_area_once_he_bought_it() {
        let street: Vec<NodeId> = (1..40).map(|i| at(100 * i, 3000)).collect();
        let (first, last) = (street[0], street[38]);
        let graph = graph_of(vec![(
            CELL,
            vec![way(RoadClass::Minor, "", street.clone())],
        )]);
        let mut world = conditions::areas();
        let end = world.area_at(node_world(last)).unwrap();
        world.set_price(end, 30);
        world.set_multiplier(end, 2.0);
        let locks = Rc::new(Locks::new(&world, 0, BTreeSet::new()));
        let mut walker = Walker::new(first);
        walker.set_locks(&graph, locks.clone());
        assert!(!all_open(&graph, first, &locks).contains(&last));
        let player = player::new(30, Vec::new(), Default::default());
        world.load(vec![(PLAYER, player)]).unwrap();
        assert!(world.buy_area(&locks, end));
        assert_eq!(all_open(&graph, first, &locks), street);
        walker.update(&graph, all_loaded, 0.0, |_, _| Some(last));
        // With the next goal picked already, `at` is still in the area that pays for this one.
        assert_eq!(arrive(&mut walker, &graph, first), (Arrival::Goal, last));
        assert_eq!(walker.goal(), Some(first));
        assert_eq!(locks.multiplier_at(node_world(walker.at)), 2.0);
        assert_eq!(walker.kept().bought_areas, BTreeSet::from([end]));
    }

    #[test]
    fn largest_part_leaves_out_fragments_and_rail_joins() {
        let [a, b, c, d, e, f] = [0, 100, 200, 300, 400, 500].map(|x| at(x, 0));
        // a-b-c is the largest part; rail joins it to d-e, and f hangs on rail alone.
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Minor, "", vec![a, b, c]),
                way(RoadClass::Rail, "", vec![c, d]),
                way(RoadClass::Footway, "", vec![d, e]),
                way(RoadClass::Rail, "", vec![e, f]),
            ],
        )]);
        let all = [a, b, c, d, e, f];
        let open = Locks::default();
        assert_eq!(largest_part(&graph, &all, &open), HashSet::from([a, b, c]));
        // A larger part that is nowhere near does not count.
        assert_eq!(largest_part(&graph, &[d, f], &open), HashSet::from([d, e]));
        assert!(largest_part(&graph_of(vec![]), &all, &open).is_empty());
    }

    #[test]
    fn he_searches_then_walks_at_his_speed_and_arrives() {
        let (a, b, c) = (at(100, 100), at(600, 100), at(600, 600));
        let graph = graph_of(vec![(CELL, vec![way(RoadClass::Minor, "", vec![a, b, c])])]);
        let mut walker = Walker::new(a);

        // Idle: picks the goal and stands still.
        assert!(
            walker
                .update(&graph, only_cell, 1.0, |_, _| Some(c))
                .is_empty()
        );
        assert!(matches!(walker.state, State::Searching { .. }));
        assert_eq!((walker.goal(), walker.position()), (Some(c), node_world(a)));
        assert_eq!(walker.remaining_m(), None);
        assert_eq!(walker.arrived, None);

        // The search arrives: walking, not yet moved.
        walker.update(&graph, only_cell, 1.0, |_, _| None);
        let length = walker.remaining_m().expect("walking");
        let want =
            distance_m(node_world(a), node_world(b)) + distance_m(node_world(b), node_world(c));
        assert!((length - want).abs() < 1e-6, "{length} vs {want}");
        assert_eq!(walker.position(), node_world(a));
        assert_eq!(walker.arrived, None);

        walker.update(&graph, only_cell, 0.5, |_, _| None);
        assert_eq!(walker.arrived, None);
        assert!((distance_m(node_world(a), walker.position()) - SPEED_MPS / 2.0).abs() < 1e-6);
        assert!((walker.remaining_m().unwrap() - (length - SPEED_MPS / 2.0)).abs() < 1e-6);
        let rest = walker.remaining();
        assert_eq!(rest[0], walker.position());
        assert_eq!(rest.last(), Some(&node_world(c)));

        // Arrives exactly on the goal, and picks the next one.
        let mut picked = None;
        walker.update(&graph, only_cell, length, |_, from| {
            picked = Some(from);
            Some(a)
        });
        assert_eq!(picked, Some(c));
        assert_eq!(walker.at, c);
        assert_eq!(walker.goal(), Some(a));
        assert_eq!(walker.position(), node_world(c));
        assert!(matches!(walker.state, State::Searching { .. }));
        assert_eq!(walker.arrived, Some(Arrival::Goal));
        // Only on that update.
        walker.update(&graph, only_cell, 1.0, |_, _| None);
        assert_eq!(walker.arrived, None);
    }

    #[test]
    fn he_waits_for_the_cells_an_incomplete_search_stops_at() {
        let east = |dx| TileId {
            x: CELL.x + dx,
            ..CELL
        };
        let (a, b, cut) = (at(3000, 1000), at(3500, 1000), at(4096, 1000));
        let (cut2, e) = (at(8192, 1000), at(8500, 1000));
        let graph = graph_of(vec![
            (CELL, vec![way(RoadClass::Minor, "", vec![a, b, cut])]),
            (east(2), vec![way(RoadClass::Minor, "", vec![cut2, e])]),
        ]);
        let state = |t| {
            if graph.has_cell(t) {
                CellState::InGraph
            } else {
                CellState::NotRequested
            }
        };
        let mut walker = Walker::new(a);
        walker.update(&graph, state, 1.0, |_, _| Some(e));
        assert_eq!(
            walker.update(&graph, state, 1.0, |_, _| None),
            vec![east(1)]
        );
        assert!(matches!(walker.state, State::Searching { .. }));
        assert_eq!(walker.position(), node_world(a));

        // Over the tile limit he gives up and picks again.
        let mut walker = Walker::new(a);
        walker.tile_limit = 0;
        walker.update(&graph, state, 1.0, |_, _| Some(e));
        let fetch = walker.update(&graph, state, 1.0, |_, _| None);
        assert!(fetch.is_empty());
        assert!(matches!(walker.state, State::Idle) && walker.goal().is_none());
        assert_eq!(walker.at, a);
    }

    /// The point `t` of the way from `a` to `b`.
    fn between(a: NodeId, b: NodeId, t: f64) -> (f64, f64) {
        let (a, b) = (node_world(a), node_world(b));
        (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
    }

    #[test]
    fn a_resumed_walk_goes_on_from_the_same_point() {
        let (a, b, c) = (at(100, 100), at(600, 100), at(600, 600));
        let graph = graph_of(vec![(
            CELL,
            vec![way(RoadClass::Minor, "ул. Шипка", vec![a, b, c])],
        )]);
        let mut saved = Walker::new(a);
        saved.update(&graph, only_cell, 1.0, |_, _| Some(c));
        saved.update(&graph, only_cell, 1.0, |_, _| None);
        // Past the middle of a-b, so `b` is the nearer end.
        saved.update(&graph, only_cell, 140.0 / SPEED_MPS, |_, _| None);
        assert!(saved.position().0 > between(a, b, 0.5).0);

        let mut walker = Walker::resume(&graph, saved.position(), saved.goal(), saved.progress())
            .expect("on a street");
        assert_eq!(walker.position(), saved.position());
        assert_eq!((walker.at, walker.goal()), (b, Some(c)));
        assert_eq!(walker.goal_name(), saved.goal_name());
        assert_eq!(name_cells(&walker), name_cells(&saved));
        assert!(matches!(walker.state, State::Searching { .. }));
        // The same share of the way while searching and just after, then on to the goal.
        let share = saved.progress();
        assert!(share > 0.0 && share < 1.0, "{share}");
        assert_eq!(walker.progress(), share);

        walker.update(&graph, only_cell, 1.0, |_, _| None);
        assert_eq!(walker.progress(), share);
        let (left, want) = (walker.remaining_m(), saved.remaining_m());
        assert!((left.unwrap() - want.unwrap()).abs() < 1e-6);
        assert_eq!(walker.remaining().len(), 3);
        for (p, q) in walker.remaining().into_iter().zip(saved.remaining()) {
            assert!(distance_m(p, q) < 1e-6, "{p:?} vs {q:?}");
        }

        walker.update(
            &graph,
            only_cell,
            want.unwrap() / SPEED_MPS / 2.0,
            |_, _| None,
        );
        assert!((walker.progress() - (1.0 + share) / 2.0).abs() < 1e-6);
        walker.update(&graph, only_cell, want.unwrap(), |_, _| Some(a));
        assert_eq!(walker.arrived, Some(Arrival::Goal));
        assert_eq!((walker.at, walker.position()), (c, node_world(c)));
        assert_eq!(walker.progress(), 0.0, "a new goal");
    }

    #[test]
    fn resumed_with_no_goal_he_can_reach_he_stays_where_he_stood_and_picks_one() {
        let (a, b, c, d) = (at(100, 100), at(600, 100), at(1100, 100), at(1600, 100));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Minor, "", vec![a, b]),
                way(RoadClass::Rail, "", vec![b, c]),
                way(RoadClass::Minor, "", vec![c, d]),
            ],
        )]);
        let here = between(a, b, 0.3);
        for unreachable in [None, Some(d), Some(at(9, 9))] {
            let mut walker = Walker::resume(&graph, here, unreachable, 0.4).expect("on a street");
            let mut picked = None;
            for _ in 0..3 {
                assert_eq!(walker.position(), here, "{unreachable:?}");
                walker.update(
                    &graph,
                    |t| match only_cell(t) {
                        CellState::InGraph => CellState::InGraph,
                        _ => CellState::Failed,
                    },
                    0.0,
                    |_, from| {
                        picked = Some(from);
                        Some(b)
                    },
                );
                if picked.is_some() {
                    break;
                }
            }
            assert_eq!(picked, Some(a), "from the nearer end: {unreachable:?}");
            assert_eq!(walker.arrived, None);
            assert_eq!(walker.progress(), 0.0, "another goal: {unreachable:?}");
            walker.update(&graph, only_cell, 0.0, |_, _| None);
            let want = distance_m(here, node_world(b));
            assert!((walker.remaining_m().unwrap() - want).abs() < 1e-6);
            assert!(distance_m(walker.position(), here) < 1e-6);
        }
    }

    fn random() -> u32 {
        use std::cell::Cell;
        thread_local!(static SEED: Cell<u32> = const { Cell::new(1) });
        SEED.with(|seed| {
            seed.set(
                seed.get()
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223),
            );
            seed.get() >> 16
        })
    }

    /// A crossing `b` with a street to each of `a`, `c` and `d`, and rails to `e`.
    fn crossing() -> ([NodeId; 5], StreetGraph) {
        let nodes = [(500, 100), (500, 500), (900, 500), (500, 900), (100, 500)];
        let nodes = nodes.map(|(x, y)| at(x, y));
        let [a, b, c, d, e] = nodes;
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Minor, "", vec![a, b, d]),
                way(RoadClass::Minor, "", vec![b, c]),
                way(RoadClass::Rail, "", vec![b, e]),
            ],
        )]);
        (nodes, graph)
    }

    #[test]
    fn he_wanders_all_streets_but_rail_at_half_speed_until_he_gets_a_goal() {
        let ([a, b, c, d, e], graph) = crossing();
        let mut walker = Walker::new(a);
        walker.update(&graph, only_cell, 1.0, |_, _| None);
        assert_eq!(walker.position(), node_world(a), "not until he is told to");

        walker.wanders = Some(random);
        let mut ends = HashSet::new();
        for _ in 0..4000 {
            let (before, was_at) = (walker.position(), walker.at);
            walker.update(&graph, only_cell, 1.0, |_, _| None);
            let moved = distance_m(before, walker.position());
            assert!(moved <= SPEED_MPS / 2.0 + 0.001, "{moved} m");
            if walker.at == was_at {
                assert!(moved > SPEED_MPS / 2.0 - 0.001, "{moved} m");
            }
            assert!(snap(&graph, walker.position(), &filter(), 0.01).is_some());
            assert_eq!((walker.goal(), walker.arrived), (None, None));
            ends.insert(walker.at);
        }
        assert_eq!(ends, HashSet::from([a, b, c, d]));

        // He stops where he is, and sets off from there.
        walker.wanders = None;
        let here = walker.position();
        walker.update(&graph, only_cell, 1.0, |_, _| None);
        assert_eq!(walker.position(), here);
        walker.update(&graph, only_cell, 0.0, |_, _| Some(e));
        assert_eq!((walker.goal(), walker.position()), (Some(e), here));
    }

    #[test]
    fn his_speed_counts_on_the_way_and_while_he_wanders() {
        let ([a, b, ..], graph) = crossing();
        let moved = |walker: &mut Walker, dt: f64| {
            let before = walker.position();
            walker.update(&graph, only_cell, dt, |_, _| None);
            distance_m(before, walker.position())
        };
        let mut walker = Walker::new(a);
        walker.speed_mps = SPEED_MPS * 3.0;
        walker.wanders = Some(random);
        assert!((moved(&mut walker, 0.1) - SPEED_MPS * 0.15).abs() < 0.001);
        walker.update(&graph, only_cell, 0.0, |_, _| Some(b));
        walker.update(&graph, only_cell, 0.0, |_, _| None);
        assert!(matches!(walker.state, State::Walking { .. }));
        assert!((moved(&mut walker, 0.1) - SPEED_MPS * 0.3).abs() < 0.001);
        // New shoes on the way change only the rest of it.
        walker.speed_mps = SPEED_MPS;
        assert!((moved(&mut walker, 0.1) - SPEED_MPS * 0.1).abs() < 0.001);
    }

    #[test]
    fn he_never_wanders_into_a_closed_area() {
        let (nodes, graph) = crossing();
        let mut world = conditions::areas();
        let area = world.area_at(node_world(nodes[0])).unwrap();
        world.set_conditions(area, vec![Condition::GoalsCompleted(1)]);
        let locks = Rc::new(Locks::new(&world, 0, BTreeSet::new()));
        // Whichever of them it closes, an open one never leads to it.
        for start in nodes.into_iter().filter(|&n| !locks.is_closed(n)) {
            let mut walker = Walker::new(start);
            walker.set_locks(&graph, locks.clone());
            walker.wanders = Some(random);
            for _ in 0..1000 {
                walker.update(&graph, only_cell, 1.0, |_, _| None);
                assert!(!locks.is_closed(walker.at));
            }
        }
    }

    #[test]
    fn he_wanders_on_after_a_reload() {
        let ([a, b, ..], graph) = crossing();
        let mut walker = Walker::new(a);
        walker.wanders = Some(random);
        walker.update(&graph, only_cell, 1.0, |_, _| None);
        let Kept { position, goal, .. } = walker.kept();
        assert_eq!(goal, Some(b));

        let mut resumed = Walker::resume(&graph, position, None, 0.0).expect("on a street");
        resumed.wander_on(&graph, b);
        resumed.wanders = Some(random);
        for walker in [&mut walker, &mut resumed] {
            walker.update(&graph, only_cell, 1.0, |_, _| None);
            assert_eq!(walker.kept().goal, Some(b));
        }
        assert!(distance_m(walker.position(), resumed.position()) < 1e-6);
    }

    #[test]
    fn he_resumes_only_on_a_walkable_edge() {
        let (a, b, c) = (at(100, 100), at(600, 100), at(1100, 100));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Minor, "", vec![a, b]),
                way(RoadClass::Rail, "", vec![b, c]),
            ],
        )]);
        assert!(Walker::resume(&graph, node_world(a), None, 0.0).is_some());
        assert!(Walker::resume(&graph, between(b, c, 0.5), None, 0.0).is_none());
        assert!(Walker::resume(&graph, node_world(at(300, 110)), None, 0.0).is_none());
        assert!(Walker::resume(&StreetGraph::default(), node_world(a), None, 0.0).is_none());
    }

    #[test]
    fn only_a_resumed_goal_may_load_past_the_tile_limit() {
        let east = |dx| TileId {
            x: CELL.x + dx,
            ..CELL
        };
        let (a, cut) = (at(3000, 1000), at(4096, 1000));
        let (cut2, e) = (at(8192, 1000), at(8500, 1000));
        let graph = graph_of(vec![
            (CELL, vec![way(RoadClass::Minor, "", vec![a, cut])]),
            (east(2), vec![way(RoadClass::Minor, "", vec![cut2, e])]),
        ]);
        let state = |t| {
            if graph.has_cell(t) {
                CellState::InGraph
            } else {
                CellState::NotRequested
            }
        };
        let mut walker = Walker::resume(&graph, between(a, cut, 0.5), Some(e), 0.0).unwrap();
        walker.tile_limit = 0;
        let fetch = walker.update(&graph, state, 0.0, |_, _| None);
        assert_eq!(fetch, vec![east(1)]);
        assert_eq!(walker.goal(), Some(e));

        // The tile fails twice: the goal is dropped, and the next one has the usual limit.
        let failed = |t| match state(t) {
            CellState::InGraph => CellState::InGraph,
            _ => CellState::Failed,
        };
        assert_eq!(
            walker.update(&graph, failed, 0.0, |_, _| None),
            vec![east(1)]
        );
        assert!(
            walker
                .update(&graph, failed, 0.0, |_, _| Some(e))
                .is_empty()
        );
        assert!(matches!(walker.state, State::Searching { .. }));
        assert!(walker.update(&graph, state, 0.0, |_, _| None).is_empty());
        assert_eq!(walker.goal(), None);
    }

    #[test]
    fn he_never_walks_rail() {
        let (a, b, c, d) = (at(100, 100), at(300, 100), at(500, 100), at(700, 100));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Footway, "", vec![a, b]),
                way(RoadClass::Rail, "", vec![b, c]),
                way(RoadClass::Footway, "", vec![c, d]),
            ],
        )]);
        let mut walker = Walker::new(a);
        walker.update(&graph, only_cell, 1.0, |_, _| Some(d));
        let mut again = false;
        walker.update(&graph, only_cell, 1.0, |_, _| {
            again = true;
            None
        });
        assert!(again, "a goal with no route is dropped");
        assert_eq!(walker.arrived, None, "a dropped goal is no arrival");
        assert!(matches!(walker.state, State::Idle));
        assert_eq!(walker.at, a);
    }

    #[test]
    fn goal_text_prefers_a_walkable_name() {
        let (a, b, c, d) = (at(100, 100), at(300, 100), at(500, 100), at(700, 100));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Rail, "Tram 5", vec![a, b]),
                way(RoadClass::Footway, "ул. Граф Игнатиев", vec![b, c]),
                way(RoadClass::Minor, "", vec![c, d]),
            ],
        )]);
        let want = goal_name(GoalKind::At, "ул. Граф Игнатиев");
        assert_eq!(goal_text(&graph, b, &Locks::default()), want);
        // Unnamed, but its path reaches the named footway.
        assert_eq!(goal_text(&graph, d, &Locks::default()), want);
    }

    #[test]
    fn goal_text_walks_unnamed_paths_up_to_the_radius() {
        let m = |a: NodeId, b: NodeId| distance_m(node_world(a), node_world(b));
        // Two unnamed footway hops, then a named street.
        let (p0, p1, p2, p3) = (at(1000, 0), at(1000, 100), at(1000, 200), at(1100, 200));
        // Too far along the path; a disconnected named street is near in a straight line, a
        // named tram line nearer still, and the tram links to a named street it must not cross.
        let (q0, q1, q2) = (at(2000, 0), at(2000, 400), at(2000, 410));
        let (r0, r1) = (at(2150, 0), at(2150, 100));
        let (t0, t1) = (at(2050, 0), at(2050, 100));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Footway, "", vec![p0, p1, p2]),
                way(RoadClass::Minor, "ул. Шипка", vec![p2, p3]),
                way(RoadClass::Footway, "", vec![q0, q1]),
                way(RoadClass::Minor, "ул. Далечна", vec![q1, q2]),
                way(RoadClass::Minor, "ул. Близка", vec![r0, r1]),
                way(RoadClass::Rail, "Tram 5", vec![t0, t1]),
                way(RoadClass::Rail, "", vec![q0, t0]),
            ],
        )]);
        assert!(m(p0, p2) < NAME_RADIUS_M && m(q0, q1) > NAME_RADIUS_M);
        assert!(m(q0, r0) < NAME_RADIUS_M && m(q0, t0) < m(q0, r0));
        assert_eq!(
            goal_text(&graph, p0, &Locks::default()),
            goal_name(GoalKind::At, "ул. Шипка")
        );
        assert_eq!(
            goal_text(&graph, q0, &Locks::default()),
            goal_name(GoalKind::Near, "ул. Близка")
        );
    }

    #[test]
    fn goal_text_names_the_area_in_sofia_with_no_street_near() {
        let goal = at(100, 3000);
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            tile: CELL,
            ways: vec![way(RoadClass::Footway, "", vec![goal, at(100, 3100)])],
            // Right at the goal, but the area that contains it wins.
            places: vec![Place {
                name: "Near".to_string(),
                at: goal,
            }],
        });
        assert_eq!(
            goal_text(
                &graph,
                goal,
                &Locks::new(&conditions::areas(), 0, BTreeSet::new())
            ),
            goal_name(GoalKind::In, "Център")
        );
    }

    #[test]
    fn goal_text_falls_back_to_lat_lon_with_no_name_near() {
        // Outside Sofia municipality, where no area contains the goal.
        let at = |x: i64, y| at(100 * 4096 + x, y);
        let cell = TileId {
            x: CELL.x + 100,
            ..CELL
        };
        let (a, b, c) = (at(100, 3000), at(100, 3100), at(400, 3000));
        let graph = graph_of(vec![(
            cell,
            vec![
                way(RoadClass::Footway, "", vec![a, b]),
                way(RoadClass::Minor, "ул. Далечна", vec![c, at(400, 3100)]),
            ],
        )]);
        assert!(distance_m(node_world(a), node_world(c)) > NAME_RADIUS_M);
        let (lat, lon) = world_lat_lon(node_world(a));
        let GoalName { kind, name: text } = goal_text(&graph, a, &Locks::default());
        assert_eq!(kind, GoalKind::At);
        assert_eq!(text, format!("{lat:.5}, {lon:.5}"));
        assert!(text.starts_with("42.") && text.contains(", 25."), "{text}");
        assert_eq!(text.split(", ").next().unwrap().len(), "42.12345".len());
    }

    #[test]
    fn goal_text_names_the_nearest_place_outside_sofia_with_no_street_near() {
        // Outside Sofia municipality, where no area contains the goal.
        let at = |x: i64, y| at(100 * 4096 + x, y);
        let cell = TileId {
            x: CELL.x + 100,
            ..CELL
        };
        let (a, b) = (at(100, 3000), at(100, 3100));
        let place = |name: &str, at: NodeId| Place {
            name: name.to_string(),
            at,
        };
        let (near, nearer, far) = (at(3000, 3000), at(2500, 3000), at(100, 9000));
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            tile: cell,
            ways: vec![way(RoadClass::Footway, "", vec![a, b])],
            places: vec![place("ж.к. Лозенец", near), place("Far", far)],
        });
        let m = |p| distance_m(node_world(a), node_world(p));
        assert!(m(near) < PLACE_RADIUS_M && m(far) > PLACE_RADIUS_M);
        assert_eq!(
            goal_text(&graph, a, &Locks::default()),
            goal_name(GoalKind::In, "ж.к. Лозенец")
        );
        graph.add_cell(Cell {
            tile: TileId {
                x: cell.x + 1,
                ..cell
            },
            ways: Vec::new(),
            places: vec![place("кв. Иван Вазов", nearer)],
        });
        assert_eq!(
            goal_text(&graph, a, &Locks::default()),
            goal_name(GoalKind::In, "кв. Иван Вазов")
        );
    }

    #[test]
    fn walking_he_loads_the_cells_near_the_goal_and_renames_it() {
        let east = TileId {
            x: CELL.x + 1,
            ..CELL
        };
        let (a, goal) = (at(3000, 2000), at(4090, 2000));
        let mut graph = graph_of(vec![(
            CELL,
            vec![way(RoadClass::Footway, "", vec![a, goal])],
        )]);
        let mut east_state = CellState::NotRequested;
        let mut walker = Walker::new(a);
        let state = |east_state| {
            move |t: TileId| match t {
                CELL => CellState::InGraph,
                t if t == east => east_state,
                _ => CellState::NotRequested,
            }
        };

        let fetch = walker.update(&graph, state(east_state), 0.0, |_, _| Some(goal));
        assert!(
            fetch.is_empty(),
            "searching asks for no name tile: {fetch:?}"
        );
        let first = walker.goal_name().cloned();
        assert!(
            first.as_ref().is_some_and(|g| g.kind == GoalKind::In),
            "{first:?}"
        );
        assert_eq!(name_cells(&walker), vec![east]);

        let fetch = walker.update(&graph, state(east_state), 0.0, |_, _| None);
        assert!(matches!(walker.state, State::Walking { .. }));
        assert_eq!(fetch, vec![east]);
        east_state = CellState::Loading;
        assert!(
            walker
                .update(&graph, state(east_state), 0.0, |_, _| None)
                .is_empty()
        );
        assert_eq!(walker.goal_name(), first.as_ref());

        graph.add_cell(Cell {
            tile: east,
            ways: vec![way(
                RoadClass::Minor,
                "ул. Оборище",
                vec![at(4150, 1900), at(4150, 2100)],
            )],
            places: Vec::new(),
        });
        east_state = CellState::InGraph;
        walker.update(&graph, state(east_state), 0.0, |_, _| None);
        assert_eq!(
            walker.goal_name(),
            Some(&goal_name(GoalKind::Near, "ул. Оборище"))
        );
        assert!(name_cells(&walker).is_empty());
    }

    #[test]
    fn distances_switch_to_km_at_1000_m() {
        assert_eq!(distance_text(830.0), "830 m");
        assert_eq!(distance_text(999.0), "999 m");
        assert_eq!(distance_text(1000.0), "1.00 km");
        assert_eq!(distance_text(1234.0), "1.23 km");
    }

    #[test]
    fn times_round_to_the_nearest_minute() {
        for (m, want) in [
            (0.0, "<1 min"),
            (419.0, "<1 min"),
            (420.0, "1 min"),
            (629.0, "1 min"),
            (631.0, "2 min"),
            (1330.0, "3 min"),
            (8680.0, "21 min"),
        ] {
            assert_eq!(time_text(m, SPEED_MPS), want, "{m} m");
        }
        assert_eq!(time_text(1330.0, SPEED_MPS * 3.0), "1 min");
    }

    fn shops(nodes: &[(u64, NodeId)]) -> World {
        let shop = |&(id, node): &(u64, NodeId)| {
            let shop = PlaceKind::Shop.new_entity();
            (EntityId(id), shop.with(Position::at(node_world(node))))
        };
        let mut world = World::default();
        world.load(nodes.iter().map(shop).collect()).unwrap();
        world
    }

    /// What `set_shopping` takes for these shops.
    fn wants<const N: usize>(shops: [u64; N]) -> Option<BTreeSet<EntityId>> {
        Some(shops.map(EntityId).into())
    }

    fn going(shop: u64) -> Trip {
        Trip::Going(EntityId(shop))
    }

    fn at_shop(shop: u64) -> Arrival {
        Arrival::Shop(EntityId(shop))
    }

    /// Every cell loaded.
    fn all_loaded(_: TileId) -> CellState {
        CellState::InGraph
    }

    /// Updates until he arrives somewhere, always picking `pick`.
    fn arrive(walker: &mut Walker, graph: &StreetGraph, pick: NodeId) -> (Arrival, NodeId) {
        for _ in 0..20 {
            walker.update(graph, all_loaded, 1000.0, |_, _| Some(pick));
            if let Some(arrival) = walker.arrived {
                return (arrival, walker.at);
            }
        }
        panic!("never arrived");
    }

    #[test]
    fn a_queued_trip_starts_after_his_goal_and_goes_to_the_nearest_shop() {
        let street: Vec<NodeId> = (0..5).map(|i| at(800 * i, 2000)).collect();
        let [a, b, c, d, e] = street[..] else {
            unreachable!()
        };
        let graph = graph_of(vec![(CELL, vec![way(RoadClass::Minor, "ул. А", street)])]);
        let mut walker = Walker::new(a);
        walker.set_shops(&shops(&[(1, e), (2, at(2390, 2050))]), Trip::None);
        walker.update(&graph, all_loaded, 0.0, |_, _| Some(b));
        walker.update(&graph, all_loaded, 0.0, |_, _| None);
        walker.set_shopping(&graph, wants([1, 2]));
        walker.set_shopping(&graph, wants([1, 2]));
        // He finishes his walk first.
        assert_eq!((walker.trip(), walker.goal()), (Trip::Queued, Some(b)));
        assert_eq!(walker.kept().trip, Trip::Queued);
        walker.update(&graph, all_loaded, 1000.0, |_, _| panic!("a pick"));
        assert_eq!(walker.arrived, Some(Arrival::Goal));
        // The shop at `d` is nearer than the one at `e`.
        assert_eq!((walker.trip(), walker.goal()), (going(2), Some(d)));
        assert_eq!(walker.goal_name(), Some(&goal_name(GoalKind::At, "Shop")));
        assert_eq!(walker.kept().trip, going(2));
        assert_eq!(arrive(&mut walker, &graph, c), (at_shop(2), d));
        assert_eq!((walker.trip(), walker.goal()), (Trip::None, Some(c)));

        // With nothing to get there any more, he only takes the goals he picks.
        walker.set_shopping(&graph, wants([1]));
        walker.set_shopping(&graph, None);
        assert_eq!(walker.trip(), Trip::None);
        assert_eq!(arrive(&mut walker, &graph, a), (Arrival::Goal, c));
        assert_eq!(walker.goal(), Some(a));

        // A queued trip from where the shop is ends at once.
        let mut there = Walker::new(d);
        there.set_shops(&shops(&[(1, d)]), Trip::Queued);
        for _ in 0..3 {
            there.update(&graph, all_loaded, 0.0, |_, _| None);
        }
        assert_eq!((there.arrived, there.at), (Some(at_shop(1)), d));
    }

    #[test]
    fn he_goes_only_to_the_shops_he_wants_one_after_another() {
        let street: Vec<NodeId> = (0..4).map(|i| at(800 * i, 2000)).collect();
        let [a, b, c, d] = street[..] else {
            unreachable!()
        };
        let graph = graph_of(vec![(CELL, vec![way(RoadClass::Minor, "", street)])]);
        let mut walker = Walker::new(a);
        walker.set_shops(&shops(&[(1, b), (2, c), (3, d)]), Trip::None);
        walker.set_shopping(&graph, wants([2, 3]));
        assert_eq!(arrive(&mut walker, &graph, a), (at_shop(2), c));
        walker.set_shopping(&graph, wants([3]));
        // Back at the goal he picked on arrival, he sets off again.
        for _ in 0..2 {
            walker.update(&graph, all_loaded, 1000.0, |_, _| None);
        }
        assert_eq!(walker.trip(), going(3));
        walker.update(&graph, all_loaded, 0.0, |_, _| None);
        walker.update(&graph, all_loaded, 5.0, |_, _| None);
        // What he wants now is at another shop.
        let stood = walker.position();
        walker.set_shopping(&graph, wants([1]));
        assert_eq!((walker.trip(), walker.position()), (Trip::Queued, stood));
        assert_eq!(arrive(&mut walker, &graph, a), (at_shop(1), b));
        // No shop sells it.
        walker.set_shopping(&graph, wants([]));
        assert_eq!(walker.trip(), Trip::Queued);
        assert_eq!(arrive(&mut walker, &graph, a).0, Arrival::Goal);
    }

    #[test]
    fn a_running_trip_that_ends_leaves_him_where_he_stands() {
        let (a, b, c) = (at(1000, 1000), at(1100, 1000), at(3000, 1000));
        let graph = graph_of(vec![(CELL, vec![way(RoadClass::Minor, "", vec![a, b, c])])]);
        let mut walker = Walker::new(a);
        walker.set_shops(&shops(&[(1, c)]), Trip::Queued);
        for dt in [0.0, 0.0, 10.0] {
            walker.update(&graph, all_loaded, dt, |_, _| None);
        }
        let stood = walker.position();
        assert!(stood != node_world(a) && walker.trip() == going(1));
        walker.set_shopping(&graph, None);
        assert_eq!((walker.trip(), walker.goal()), (Trip::None, None));
        assert_eq!((walker.position(), walker.at), (stood, b));
        // An order's goal is not his trip's, so it stays.
        walker.update(&graph, all_loaded, 0.0, |_, _| Some(a));
        walker.set_shopping(&graph, None);
        assert_eq!(walker.goal(), Some(a));
        assert_eq!(arrive(&mut walker, &graph, a), (Arrival::Goal, a));
    }

    #[test]
    fn a_shop_he_cannot_reach_falls_through_and_is_tried_again_after_a_goal() {
        // The main street; a fragment near shop 2, which also has the street in reach; and shop 1
        // with only a long street of its own.
        let (a, b, c) = (at(100, 700), at(900, 700), at(1700, 700));
        let main = way(RoadClass::Minor, "", vec![a, b, c]);
        let fragment = way(RoadClass::Minor, "", vec![at(1700, 1000), at(1710, 1000)]);
        let island = way(RoadClass::Minor, "", vec![at(100, 2500), at(100, 2600)]);
        let graph = graph_of(vec![(CELL, vec![main, fragment, island])]);
        let mut walker = Walker::new(a);
        let nowhere = at(100, 3300);
        let all = [(1, at(100, 2500)), (2, at(1700, 990)), (3, nowhere)];
        walker.set_shops(&shops(&all), Trip::Queued);
        assert_eq!(arrive(&mut walker, &graph, b), (at_shop(2), c));

        // With the others only: a normal goal, then the shops again, then a normal goal.
        let mut walker = Walker::new(a);
        walker.set_shops(&shops(&[all[0], all[2]]), Trip::Queued);
        walker.update(&graph, all_loaded, 0.0, |_, _| panic!("shops come first"));
        for goal in [b, a] {
            assert_eq!(
                (walker.trip(), walker.goal()),
                (going(1), Some(at(100, 2500)))
            );
            // No route: the rest of the shops, then the pick.
            walker.update(&graph, all_loaded, 0.0, |_, _| Some(goal));
            assert_eq!((walker.trip(), walker.goal()), (Trip::Queued, Some(goal)));
            walker.update(&graph, all_loaded, 0.0, |_, _| None);
            // Arrives, and tries the shops in the same frame.
            walker.update(&graph, all_loaded, 1000.0, |_, _| {
                panic!("shops come first")
            });
            assert_eq!((walker.arrived, walker.at), (Some(Arrival::Goal), goal));
        }

        // Without a shop he goes on as always.
        let mut walker = Walker::new(a);
        let mut world = World::default();
        world.spawn(PlaceKind::Shop.new_entity());
        walker.set_shops(&world, Trip::Queued);
        assert_eq!(walker.open_shops().count(), 0);
        walker.update(&graph, all_loaded, 0.0, |_, _| Some(b));
        assert_eq!((walker.trip(), walker.goal()), (Trip::Queued, Some(b)));
    }

    #[test]
    fn a_shop_in_a_closed_area_waits_until_it_opens() {
        let street: Vec<NodeId> = (1..40).map(|i| at(100 * i, 3000)).collect();
        let (first, last) = (street[0], street[38]);
        let graph = graph_of(vec![(
            CELL,
            vec![way(RoadClass::Minor, "", street.clone())],
        )]);
        let mut world = conditions::areas();
        let end = world.area_at(node_world(last)).unwrap();
        world.set_conditions(end, vec![Condition::GoalsCompleted(1)]);
        let mut walker = Walker::new(first);
        walker.set_locks(&graph, Rc::new(Locks::new(&world, 0, BTreeSet::new())));
        walker.set_shops(&shops(&[(1, last)]), Trip::Queued);
        assert_eq!(walker.open_shops().count(), 0);
        assert_eq!(
            arrive(&mut walker, &graph, street[1]),
            (Arrival::Goal, street[1])
        );
        walker.locks.goal_reached();
        assert_eq!(walker.open_shops().count(), 1);
        walker.has_order = true;
        walker.update(&graph, all_loaded, 1000.0, |_, _| None);
        assert_eq!(walker.trip(), Trip::Queued, "the order comes first");
        walker.has_order = false;
        walker.update(&graph, all_loaded, 0.0, |_, _| panic!("a pick"));
        assert_eq!((walker.trip(), walker.goal()), (going(1), Some(last)));
    }

    #[test]
    fn he_waits_for_the_cells_around_a_shop_to_load_or_fail() {
        let east = |dx| TileId {
            x: CELL.x + dx,
            ..CELL
        };
        let (a, cut, b) = (at(2000, 2000), at(4096, 2000), at(4300, 2000));
        let near = vec![way(RoadClass::Minor, "", vec![a, cut])];
        let far = vec![way(RoadClass::Minor, "", vec![cut, b])];
        // The shop is in the next cell, near enough to its border to need both.
        let shop = shops(&[(1, b)]);
        let state = |graph: &StreetGraph, other| {
            let loaded = graph.has_cell(east(1));
            move |t| match t {
                CELL => CellState::InGraph,
                t if t == east(1) && loaded => CellState::InGraph,
                _ => other,
            }
        };
        for (before, after, reached) in [
            (CellState::NotRequested, CellState::Loading, true),
            (CellState::Failed, CellState::Loading, true),
            (CellState::NotRequested, CellState::Failed, false),
            (CellState::Failed, CellState::Failed, false),
        ] {
            let mut graph = graph_of(vec![(CELL, near.clone())]);
            let mut walker = Walker::new(a);
            walker.set_shops(&shop, Trip::Queued);
            let pick = |_: &StreetGraph, _| -> Option<NodeId> { panic!("he waits") };
            let fetch = walker.update(&graph, state(&graph, before), 0.0, pick);
            assert_eq!(fetch, [east(1)], "{before:?}");
            for _ in 0..3 {
                let fetch = walker.update(&graph, state(&graph, CellState::Loading), 0.0, pick);
                assert!(fetch.is_empty() && matches!(walker.state, State::Idle));
                assert_eq!(walker.trip(), Trip::Queued);
            }
            if reached {
                graph.add_cell(Cell {
                    places: Vec::new(),
                    tile: east(1),
                    ways: far.clone(),
                });
            }
            let fetch = walker.update(&graph, state(&graph, after), 0.0, |_, _| None);
            assert!(fetch.is_empty(), "{fetch:?}");
            // With the cell failed, the street up to its border is still in reach of the shop.
            let goal = if reached { b } else { cut };
            assert_eq!((walker.trip(), walker.goal()), (going(1), Some(goal)));
        }
    }

    #[test]
    fn a_trip_goes_on_after_a_reload() {
        let (a, b, c) = (at(1000, 1000), at(1800, 1000), at(1000, 3000));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Minor, "ул. А", vec![a, b]),
                way(RoadClass::Minor, "", vec![c, at(1100, 3000)]),
            ],
        )]);
        let mut walker = Walker::new(a);
        walker.set_shops(&shops(&[(1, b)]), Trip::Queued);
        walker.update(&graph, all_loaded, 0.0, |_, _| None);
        walker.update(&graph, all_loaded, 0.0, |_, _| None);
        walker.update(&graph, all_loaded, 5.0, |_, _| None);
        let reload = |kept: Kept, goal| {
            let mut walker = Walker::resume(&graph, kept.position, goal, kept.progress).unwrap();
            walker.set_locks(&graph, Rc::default());
            // The shop has moved meanwhile, but he goes where he was going.
            walker.set_shops(&shops(&[(1, a)]), kept.trip);
            walker
        };
        let kept = walker.kept();
        assert_eq!((kept.trip, kept.goal), (going(1), Some(b)));
        let mut resumed = reload(kept, Some(b));
        assert_eq!((resumed.trip(), resumed.goal()), (going(1), Some(b)));
        assert_eq!(resumed.goal_name(), Some(&goal_name(GoalKind::At, "Shop")));
        assert_eq!(resumed.progress(), walker.progress());
        assert_eq!(arrive(&mut resumed, &graph, a), (at_shop(1), b));

        // The shop is gone.
        let mut gone = Walker::resume(&graph, walker.position(), Some(b), 0.5).unwrap();
        gone.set_shops(&World::default(), walker.trip());
        assert_eq!((gone.trip(), gone.goal()), (Trip::Queued, None));

        // His goal is gone, or has no route any more: the trip is queued again.
        assert_eq!(reload(walker.kept(), None).trip(), Trip::Queued);
        let mut resumed = reload(walker.kept(), Some(c));
        resumed.update(&graph, all_loaded, 0.0, |_, _| {
            panic!("the shop comes first")
        });
        assert_eq!((resumed.trip(), resumed.goal()), (going(1), Some(a)));
    }
}
