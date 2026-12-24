---
name: formal-verify-osm-walker
description: Prove OSM Walker's street-graph, route and walker properties hold in every case within a bound, not only the cases tests hit - exhaustive bounded checks in `tests/formal.rs` plus Kani proofs of the integer node maths in Docker. Use when a change touches src/graph.rs (merging, linking, node_cells), src/cell.rs node ids, src/route.rs, src/pathfind.rs or src/walker.rs, or when chasing an order-dependent, race-like or rarely-reached bug there.
---

# Formal verification for OSM Walker

Two layers, both on the real code (no model to keep in sync by hand):

| Layer | Command | Time | Proves |
|---|---|---|---|
| Exhaustive bounded checks | `cargo test --test formal -- --nocapture` | ~1 s | every case in a stated finite space (below) |
| Kani (model checker, symbolic) | `.claude\skills\formal-verify-osm-walker\scripts\kani.ps1` | ~1 min warm, ~5 min first | every `i64` coordinate in the world, no bound |

`cargo test` already runs the first layer. Run Kani after touching `src/cell.rs` `node_id`/`node_units` or `src/graph.rs` `node_cells`/`cells_around`. Kani needs Docker Desktop running; the script builds the `osm-walker-kani` image from `kani/Dockerfile` on first use (~2-3 GB), mounts the repo read-only and keeps its target and registry in Docker volumes, so it never touches `target\`. One harness: `kani.ps1 -Harness node_id_round_trips`.

## Coverage

Last in sync with commit `2541903` plus the uncommitted change that added this skill (the `StreetGraph::link` rank fix, `cells_around`). When code below changes after the recorded commit, re-check this table with `/pstack:maintain-formal-verification-skill`.

| Property | Code | Bound / vocabulary | Oracle |
|---|---|---|---|
| Merge order independence (`merge_is_order_independent`) | `graph.rs` `add_cell`, `link_near_misses`, `link`, `rank`; `is_complete`, `cell_nodes` | 2x2 z14 block around one corner; 496+ configs: two-sided cuts at d in {0,4,6,7} units, a segment along the shared edge, 3 near-miss candidates, corner nodes; attributes from 6 (name, level, class) values incl. Rail and Service; all 24 arrival orders, then re-adding all cells | every snapshot (directed edges with name/level/class, edge_count, nodes, is_complete, cell_nodes, has_cell) equals the first |
| Route soundness (`routes_are_sound_with_{west,east,both}_loaded`) | `route.rs` `snap`, `find_path`, `search`, `plan_route`; `mesh::GraphFilter::shows` | 2 cells, 6 nodes, 7 candidate edges each absent/Minor/Rail (2187 graphs) x loaded sets {W},{E},{W,E} x 8 points (nodes + 2 quarter points), all ordered pairs, snap 1 m, filter `walker::filter()`; plus `max_nodes = 2` for Budget | brute-force snap; BFS reach expanding only complete-or-seed nodes; Dijkstra shortest length; Arrived/Incomplete/NoRoute/Budget each asserted reached |
| Walker promises (`the_walker_keeps_his_promises`, `..._over_the_search_budget`) | `walker.rs` `Walker::update`, `pick_goal`, `filter`; `pathfind.rs` `Loader`, `run_pathfind` | 5 worlds on the 2x2 block (around, corner, rail gap, two ways with a 4-unit near miss, rail shortcut) x every InGraph/Failed/NotRequested start per tile x tile_limit {0,1,2,200} x every start node x every first goal; each Loading tile per frame becomes InGraph, Failed or stays (at most once in a row); dt 1.7 s; ends at the 2nd pick or 40 frames; plus one >40k-node snake for Budget | no stuck Searching; every drop is NoRoute, Budget, tile limit or a tile failed after its retry (checked with `run_pathfind`), never a reachable goal; position always on a non-Rail edge or node; arrives exactly on the goal node; never over the tile limit |
| Resumed walk (`a_resumed_walk_ends_as_the_saved_one_would`) | `walker.rs` `Walker::resume`, `position`, `set_goal`; `lib.rs` `world_lat_lon` | the same 5 worlds x every loaded subset x every start node and goal x every frame of the walk x every subset loaded at the resume; position through latitude and longitude, as in `save.json`; tile limit 0, which the saved goal ignores | he stands within 1 mm of the saved point (within the 1 m snap when his street is not loaded) and still reaches the same goal; refused only when no walkable street is there |
| Node id round trip (Kani `node_id_round_trips`) | `cell.rs` `node_id`, `node_units` | all gx, gy in 0..=2^26 | `node_units(node_id(x, y)) == (x, y)` |
| Touching cells (Kani `cells_around_are_exactly_the_touching_cells`) | `graph.rs` `cells_around` (each axis of `node_cells`) | all g in 0..=2^26 | yields exactly the in-world cells whose closed span holds g, increasing, 1 or 2 of them |

Not covered: diagonal near-miss links (cells meeting only at a corner never near-miss-link; consistent, maybe a gap); the walker's second and later goals (branches end at the 2nd pick); the product step of `node_cells` (Kani runs out of memory on its Vec code; unit tests cover it); f64 geometry in `snap` beyond the vocabulary points; `build_cell` (cells are hand-built here); threading in `fetch.rs` (modelled as arbitrary arrival order).

## When a check fails

1. Read the failing assertion's message: each prints the config, arrival order or branch (choice vector) that broke it. Re-run that one test with `-- --nocapture`.
2. **Real bug** if the product code broke a promise its doc comment or CLAUDE.md states (the oracles above encode only those). Fix product code; the failing case is the regression test.
3. **Modeling error** if the test world no longer matches the product: a changed constant (`EDGE_MATCH`, `SNAP`, `TILE_LIMIT`, `SPEED_MPS`, `MAX_SEARCH_NODES`, `CELL_ZOOM`), a promise deliberately changed (update the oracle and this table together), or a world that no longer exercises its case (the outcome counters assert each kind of result is reached: a counter at 0 means the vocabulary went stale, not that the code is right).
4. **Kani**: `VERIFICATION:- FAILED` with `Failed Checks:` lines is a counterexample; the log above it shows the failing line. "CBMC appears to have run out of memory" is not a counterexample: shrink the harness or extract an allocation-free helper, as `cells_around` was.

## Proving a check can fail

After changing a check, break the code it covers and confirm a failure, then restore. Known catches: old last-writer `link`; second `link_near_misses` call deleted; `is_complete` stop deleted in `search`; filter `continue` deleted; A* `Entry::cmp` flipped; tile-limit or failed-twice branch returning `Step::Wait`; walker walking non-Arrived paths; `self.at = self.goal...` deleted; Rail allowed in `walker::filter`; `rank` without class; `rank` without Rail-first (only the unit test `a_walkable_copy_beats_a_named_rail_copy_in_either_order` catches it: the merge check proves order independence, not which copy wins); tile limit `>` as `>=`; a resumed walker standing on the nearest node; the tile limit applied to the resumed goal; `cells_around` without the `- 1` on an edge (Kani).
