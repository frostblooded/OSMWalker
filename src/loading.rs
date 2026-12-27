//! The startup loading screen's state and timing (normal mode, all builds): how much has loaded,
//! where the player on its route stands, a failed spawn, and the fade that opens the map. `ui` lays
//! it out and draws it, and `main.rs` ignores all input but Retry while it is opaque.

use osm_walker::pathfind::CellState;

use crate::ui::{self, LoadingMarks};

/// Seconds the screen takes to fade out.
const FADE: f64 = 0.2;
/// Seconds the player takes to a new place.
const SLIDE: f64 = 0.15;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// Tiles are loading, before the spawn or after it.
    Waiting,
    /// The last try to spawn failed.
    Failed,
    /// The whole map has been drawn once under the opaque screen.
    MapDrawn,
    /// Fading out since then.
    Fading(f64),
}

/// All times are `get_time` seconds.
pub struct Loading {
    /// Tiles done and wanted.
    count: (usize, usize),
    /// The largest share loaded so far: he never walks back.
    share: f32,
    /// When he set off to `share`, and from where.
    slide: (f64, f32),
    phase: Phase,
}

impl Loading {
    pub fn new(now: f64) -> Self {
        Loading {
            count: (0, 0),
            share: 0.0,
            slide: (now, 0.0),
            phase: Phase::Waiting,
        }
    }

    /// Call at the start of a frame; true in the one that starts the fade.
    pub fn frame_started(&mut self, now: f64) -> bool {
        let opens = self.phase == Phase::MapDrawn;
        if opens {
            self.phase = Phase::Fading(now);
        }
        opens
    }

    /// Nothing under the screen shows yet, so the game takes no input and he stands still.
    pub fn is_opaque(&self) -> bool {
        self.fade().is_none()
    }

    /// When the fade started.
    fn fade(&self) -> Option<f64> {
        match self.phase {
            Phase::Fading(at) => Some(at),
            _ => None,
        }
    }

    pub fn is_over(&self, now: f64) -> bool {
        self.fade().is_some_and(|at| now - at >= FADE)
    }

    pub fn alpha(&self, now: f64) -> f32 {
        let age = self.fade().map_or(0.0, |at| now - at);
        1.0 - ui::ease_out((age / FADE) as f32)
    }

    /// Takes in this frame's tiles, done and wanted.
    pub fn progress(&mut self, now: f64, (done, total): (usize, usize)) {
        self.count = (done, total);
        let share = done as f32 / total as f32;
        if share > self.share {
            self.slide = (now, self.position(now));
            self.share = share;
        }
    }

    /// He has spawned, and every tile is ready or failed and drawn: the next frame starts the fade.
    pub fn map_drawn(&mut self) {
        if self.phase == Phase::Waiting {
            self.phase = Phase::MapDrawn;
        }
    }

    pub fn spawn_failed(&mut self) {
        self.phase = Phase::Failed;
    }

    pub fn has_failed(&self) -> bool {
        self.phase == Phase::Failed
    }

    pub fn retry(&mut self) {
        self.phase = Phase::Waiting;
    }

    pub fn caption(&self) -> String {
        format!("{} / {} tiles", self.count.0, self.count.1)
    }

    pub fn marks(&self, now: f64) -> LoadingMarks {
        LoadingMarks {
            share: self.position(now),
            failed: self.has_failed(),
        }
    }

    /// The share of the route behind him as drawn.
    fn position(&self, now: f64) -> f32 {
        let (since, from) = self.slide;
        from + (self.share - from) * ui::ease_out(((now - since) / SLIDE) as f32)
    }
}

/// Tiles done and wanted. A failed tile is done only once he has `spawned`: before that he stops
/// where loading did.
pub fn count(tiles: impl Iterator<Item = CellState>, spawned: bool) -> (usize, usize) {
    tiles.fold((0, 0), |(done, total), state| {
        let is_done = state == CellState::InGraph || spawned && state == CellState::Failed;
        (done + usize::from(is_done), total + 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(loading: &Loading, now: f64) -> f32 {
        loading.marks(now).share
    }

    #[test]
    fn a_failed_tile_is_done_only_after_the_spawn() {
        use CellState::*;
        let tiles = [InGraph, Failed, Loading, NotRequested];
        assert_eq!(count(tiles.into_iter(), false), (1, 4));
        assert_eq!(count(tiles.into_iter(), true), (2, 4));
    }

    #[test]
    fn he_slides_on_and_never_back() {
        let mut loading = Loading::new(0.0);
        loading.progress(1.0, (20, 40));
        assert_eq!(share(&loading, 1.0), 0.0);
        assert_eq!(share(&loading, 1.2), 0.5);
        // The random spawn adds tiles: the caption is true, and he waits.
        loading.progress(2.0, (24, 60));
        assert_eq!(loading.caption(), "24 / 60 tiles");
        assert_eq!(share(&loading, 2.05), 0.5);
        // A step in the middle of a slide goes on from where he is drawn.
        loading.progress(3.0, (45, 60));
        let half_way = share(&loading, 3.05);
        assert!(half_way > 0.5 && half_way < 0.75, "{half_way}");
        loading.progress(3.05, (60, 60));
        assert_eq!(share(&loading, 3.05), half_way);
        assert_eq!(share(&loading, 3.25), 1.0);
    }

    #[test]
    fn it_opens_the_frame_after_the_map_and_fades_in_200_ms() {
        let mut loading = Loading::new(0.0);
        assert!(!loading.frame_started(1.0) && loading.is_opaque());
        loading.map_drawn();
        assert!(loading.is_opaque() && loading.alpha(1.5) == 1.0);
        assert!(loading.frame_started(2.0) && !loading.is_opaque());
        assert!(!loading.frame_started(2.01), "it opens once");
        assert_eq!(loading.alpha(2.0), 1.0);
        assert!(loading.alpha(2.05) > 0.0 && loading.alpha(2.05) < 1.0);
        assert!(!loading.is_over(2.19));
        assert!(loading.is_over(2.21) && loading.alpha(2.21) == 0.0);
    }

    #[test]
    fn retry_looks_like_loading_until_it_fails_again() {
        let mut loading = Loading::new(0.0);
        assert!(!loading.marks(0.0).failed);
        loading.spawn_failed();
        assert!(loading.marks(0.0).failed);
        // A failed start never opens the map.
        loading.map_drawn();
        assert!(!loading.frame_started(1.0) && loading.is_opaque());
        loading.retry();
        assert!(!loading.marks(0.0).failed);
        loading.spawn_failed();
        assert!(loading.marks(0.0).failed);
    }
}
