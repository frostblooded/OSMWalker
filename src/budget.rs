//! A per-frame time budget for main-thread work that can wait a frame (merging street graph
//! cells, building overlay meshes), so tile-loading bursts never stall one frame.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Main-thread time one frame may spend on deferrable work.
pub const FRAME_BUDGET: Duration = Duration::from_millis(4);

pub struct Budget<C: Fn() -> Instant = fn() -> Instant> {
    clock: C,
    until: Instant,
    used: bool,
}

impl Budget {
    /// A budget of `limit` starting now.
    pub fn start(limit: Duration) -> Self {
        Budget::with_clock(limit, Instant::now)
    }
}

impl<C: Fn() -> Instant> Budget<C> {
    pub fn with_clock(limit: Duration, clock: C) -> Self {
        let until = clock() + limit;
        Budget {
            clock,
            until,
            used: false,
        }
    }

    /// Whether one more piece of work may start: always the first, then only while time is left.
    pub fn try_spend(&mut self) -> bool {
        let allowed = !self.used || (self.clock)() < self.until;
        self.used = true;
        allowed
    }
}

/// Pops and handles items from the front of `queue` while `budget` allows.
pub fn drain<T, C: Fn() -> Instant>(
    queue: &mut VecDeque<T>,
    budget: &mut Budget<C>,
    mut handle: impl FnMut(T),
) {
    while !queue.is_empty() && budget.try_spend() {
        handle(queue.pop_front().unwrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A clock that moves on 1 ms each time it is read.
    fn ticking() -> impl Fn() -> Instant {
        let start = Instant::now();
        let reads = Cell::new(0);
        move || {
            reads.set(reads.get() + 1);
            start + Duration::from_millis(reads.get())
        }
    }

    #[test]
    fn first_piece_always_runs_then_only_while_time_is_left() {
        let mut none = Budget::with_clock(Duration::ZERO, ticking());
        assert!(none.try_spend());
        assert!(!none.try_spend());

        // Created at 1 ms with 3 ms: reads at 2 and 3 ms are inside, 4 ms is not.
        let mut some = Budget::with_clock(Duration::from_millis(3), ticking());
        assert!(some.try_spend());
        assert!(some.try_spend());
        assert!(some.try_spend());
        assert!(!some.try_spend());
    }

    #[test]
    fn drain_stops_at_the_budget_and_keeps_the_rest_in_order() {
        let mut queue: VecDeque<u32> = (0..10).collect();
        let mut done = Vec::new();
        drain(
            &mut queue,
            &mut Budget::with_clock(Duration::from_millis(3), ticking()),
            |item| done.push(item),
        );

        assert_eq!(done, [0, 1, 2]);
        assert_eq!(queue.front(), Some(&3));

        // A frame with no time left still makes progress.
        drain(
            &mut queue,
            &mut Budget::with_clock(Duration::ZERO, ticking()),
            |item| done.push(item),
        );
        assert_eq!(done, [0, 1, 2, 3]);

        let mut empty: VecDeque<u32> = VecDeque::new();
        let mut budget = Budget::with_clock(Duration::ZERO, ticking());
        drain(&mut empty, &mut budget, |_| unreachable!());
        // An empty queue leaves the frame's free first piece for other work.
        assert!(budget.try_spend());
    }
}
