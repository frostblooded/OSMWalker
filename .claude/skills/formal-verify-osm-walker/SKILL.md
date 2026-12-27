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

The doc comments in `tests/formal.rs` and `src/kani_proofs.rs` say what is checked, over which space and against which oracle.

Not covered: diagonal near-miss links (cells meeting only at a corner never near-miss-link; consistent, maybe a gap); the walker's second and later goals (branches end at the 2nd pick); the product step of `node_cells` (Kani runs out of memory on its Vec code; unit tests cover it); f64 geometry in `snap` beyond the vocabulary points; `build_cell` (cells are hand-built here); threading in `fetch.rs` (modelled as arbitrary arrival order).

## When a check fails

1. Read the failing assertion's message: each prints the config, arrival order or branch (choice vector) that broke it. Re-run that one test with `-- --nocapture`.
2. **Real bug** if the product code broke a promise its doc comment or CLAUDE.md states (the oracles above encode only those). Fix product code; the failing case is the regression test.
3. **Modeling error** if the test world no longer matches the product: a changed constant (`EDGE_MATCH`, `SNAP`, `TILE_LIMIT`, `SPEED_MPS`, `MAX_SEARCH_NODES`, `CELL_ZOOM`), a promise deliberately changed (update the oracle and its doc comment together), or a world that no longer exercises its case (the outcome counters assert each kind of result is reached: a counter at 0 means the vocabulary went stale, not that the code is right).
4. **Kani**: `VERIFICATION:- FAILED` with `Failed Checks:` lines is a counterexample; the log above it shows the failing line. "CBMC appears to have run out of memory" is not a counterexample: shrink the harness or extract an allocation-free helper, as `cells_around` was.

## Proving a check can fail

After changing a check, break the code it covers and confirm a failure, then restore. Known catches: old last-writer `link`; second `link_near_misses` call deleted; `is_complete` stop deleted in `search`; filter `continue` deleted; A* `Entry::cmp` flipped; tile-limit or failed-twice branch returning `Step::Wait`; walker walking non-Arrived paths; `self.at = self.goal...` deleted; Rail allowed in `walker::filter`; `rank` without class; `rank` without Rail-first (only the unit test `a_walkable_copy_beats_a_named_rail_copy_in_either_order` catches it: the merge check proves order independence, not which copy wins); tile limit `>` as `>=`; a resumed walker standing on the nearest node; the tile limit applied to the resumed goal; `cells_around` without the `- 1` on an edge (Kani).
