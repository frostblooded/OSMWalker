//! Kani proofs for the street graph's integer node maths: they hold for every world coordinate,
//! not just the ones tests try. Run with the formal-verify-osm-walker skill (`cargo kani` in Docker).

use crate::cell::{UNITS, node_id, node_units};
use crate::graph::cells_around;

/// The graph's cell zoom (private `graph::CELL_ZOOM`); `tests/graph.rs` and the unit tests pin it.
const CELL_ZOOM: u8 = 14;

/// World size in grid units: 2^14 cells of 4096 units. Node coordinates lie in `0..=WORLD`.
const WORLD: i64 = (1 << CELL_ZOOM) * UNITS as i64;

fn any_coord() -> i64 {
    let g: i64 = kani::any();
    kani::assume((0..=WORLD).contains(&g));
    g
}

/// `node_units` undoes `node_id`, so two different positions never share an id.
#[kani::proof]
fn node_id_round_trips() {
    let (gx, gy) = (any_coord(), any_coord());
    assert_eq!(node_units(node_id(gx, gy)), (gx, gy));
}

/// `cells_around` (one axis of `node_cells`, which takes the product of both axes) yields exactly
/// the in-world cells whose closed span holds the coordinate, in increasing order, once each.
/// The whole `node_cells` is too big for CBMC (out of memory on its Vec code); its product step
/// is covered by the unit tests.
#[kani::proof]
#[kani::unwind(4)]
fn cells_around_are_exactly_the_touching_cells() {
    let g = any_coord();
    let units = UNITS as i64;
    let in_world = |c: i64| (0..1i64 << CELL_ZOOM).contains(&c);
    let touches = |c: i64| c * units <= g && g <= (c + 1) * units;
    let mut seen = 0;
    let mut last = i64::MIN;
    for c in cells_around(g) {
        assert!(in_world(c) && touches(c));
        assert!(c > last);
        last = c;
        seen += 1;
    }
    assert!(seen == 1 || seen == 2);
    // Completeness: every in-world touching cell is yielded.
    let c: i64 = kani::any();
    kani::assume(in_world(c) && touches(c));
    assert!(cells_around(g).any(|d| d == c));
}
