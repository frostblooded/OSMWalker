//! The player's save file, `save.json` in the working directory: what outlives a run, so starting
//! the app again goes on as if it was never closed. Each missing or bad key falls back to its
//! default; it is written only on change, and always whole.

use std::path::PathBuf;

use osm_walker::cell::NodeId;
use osm_walker::graph::node_world;
use osm_walker::walker::{Kept, Walker};
use osm_walker::{world_fraction, world_lat_lon};
use serde_json::Value;

pub const SAVE_PATH: &str = "save.json";
/// Euros earned for each goal reached.
pub const EARN: u64 = 10;

/// One field per key. A new one doesn't compile until `parse_save` and `save_json` have it too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Save {
    pub money: u64,
    /// Where he is, as a world fraction; latitude and longitude in the file.
    pub position: Option<(f64, f64)>,
    pub goal: Option<NodeId>,
    /// The share of the way to the goal behind him, 0 to 1.
    pub progress: f64,
    /// Goals reached so far; they open areas.
    pub goals: u64,
}

impl Save {
    pub fn earn(&mut self) {
        self.money = self.money.saturating_add(EARN);
    }
}

pub fn parse_save(text: &str) -> Save {
    let json: Value = serde_json::from_str(text).unwrap_or_default();
    let money = json["money"].as_u64().unwrap_or(0);
    Save {
        money,
        // Saves from before it was counted: every goal earned the same.
        goals: json["goals"].as_u64().unwrap_or(money / EARN),
        position: parse_position(&json["position"]),
        goal: json["goal"].as_u64().filter(|&goal| {
            // Off the map, the cells around it would be the whole world.
            let (x, y) = node_world(goal);
            x < 1.0 && y < 1.0
        }),
        progress: json["progress"]
            .as_f64()
            .filter(|share| (0.0..=1.0).contains(share))
            .unwrap_or(0.0),
    }
}

/// `[lat, lon]` on the map: Web Mercator ends at about 85 degrees.
fn parse_position(json: &Value) -> Option<(f64, f64)> {
    let [lat, lon] = json.as_array()?.as_slice() else {
        return None;
    };
    let (lat, lon) = (lat.as_f64()?, lon.as_f64()?);
    (lat.abs() <= 85.0 && lon.abs() <= 180.0).then(|| world_fraction(lat, lon))
}

pub fn save_json(save: &Save) -> String {
    // No `..`, so a new field can't be left out of the file.
    let Save {
        money,
        position,
        goal,
        progress,
        goals,
    } = save;
    let position = position.map(|at| {
        let (lat, lon) = world_lat_lon(at);
        [lat, lon]
    });
    let json = serde_json::json!({
        "money": money,
        "position": position,
        "goal": goal,
        "progress": progress,
        "goals": goals,
    });
    serde_json::to_string_pretty(&json).expect("plain JSON") + "\n"
}

pub struct SaveFile {
    pub save: Save,
    /// The save last read from or written to the file.
    saved: Save,
    path: PathBuf,
    /// Smoke UI shots read the file but never write it.
    writes: bool,
}

impl SaveFile {
    /// A missing or unreadable file gives the default save.
    pub fn load(path: impl Into<PathBuf>, writes: bool) -> Self {
        let path = path.into();
        let save = std::fs::read_to_string(&path)
            .map(|text| parse_save(&text))
            .unwrap_or_default();
        SaveFile {
            saved: save.clone(),
            save,
            path,
            writes,
        }
    }

    /// The only way to write the file: takes in where `walker` is, is going and how far he got, and
    /// writes the whole save if it changed since it was last read or written. The file is replaced
    /// in one step, so a crash never leaves half of it; after a failed write the next call tries
    /// again. False only when the write failed.
    pub fn store(&mut self, walker: &Walker) -> bool {
        let Kept {
            position,
            goal,
            progress,
            goals,
        } = walker.kept();
        self.save = Save {
            money: self.save.money,
            position: Some(position),
            goal,
            progress,
            goals,
        };
        if !self.writes || self.save == self.saved {
            return true;
        }
        let temporary = self.path.with_extension("json.tmp");
        let written = std::fs::write(&temporary, save_json(&self.save))
            .and_then(|()| std::fs::rename(&temporary, &self.path));
        match &written {
            Ok(()) => self.saved = self.save.clone(),
            Err(error) => eprintln!("could not save {}: {error}", self.path.display()),
        }
        written.is_ok()
    }

    /// Deletes the file, so the next `load` is a first run's; no file is fine too. False only when
    /// that failed, and then nothing is lost.
    pub fn reset(&self) -> bool {
        if !self.writes {
            return true;
        }
        match std::fs::remove_file(&self.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                eprintln!("could not delete {}: {error}", self.path.display());
                false
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osm_walker::cell::node_id;
    use osm_walker::graph::StreetGraph;
    use osm_walker::pathfind::CellState;

    /// 9253 * 4096 + 7, 6039 * 4096 + 9 on the node grid, in central Sofia.
    const GOAL: NodeId = 162_780_527_558_488_073;

    fn money(money: u64) -> Save {
        Save {
            money,
            goals: money / EARN,
            ..Save::default()
        }
    }

    fn sofia() -> Save {
        Save {
            money: 120,
            position: Some(world_fraction(42.6977, 23.3219)),
            goal: Some(GOAL),
            progress: 0.375,
            goals: 12,
        }
    }

    /// Latitude and longitude lose the last bits of a world fraction (well under a millimetre).
    fn assert_same(got: &Save, want: &Save) {
        assert_eq!(
            (got.money, got.goal, got.goals),
            (want.money, want.goal, want.goals)
        );
        assert_eq!(got.progress, want.progress);
        assert_eq!(got.position.is_some(), want.position.is_some());
        if let (Some(got), Some(want)) = (got.position, want.position) {
            let off = (got.0 - want.0).hypot(got.1 - want.1);
            assert!(off < 1e-12, "{got:?} vs {want:?}");
        }
    }

    #[test]
    fn save_round_trips_with_every_key() {
        let empty = "{\n  \"goal\": null,\n  \"goals\": 12,\n  \"money\": 120,\n  \"position\": null,\n  \
                     \"progress\": 0.0\n}\n";
        assert_eq!(save_json(&money(120)), empty);
        assert_eq!(parse_save(empty), money(120));

        let text = save_json(&sofia());
        let json: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["goal"], GOAL);
        assert_eq!(json["progress"], 0.375);
        let degrees = |i: usize| json["position"][i].as_f64().unwrap();
        assert!((degrees(0) - 42.6977).abs() < 1e-9 && (degrees(1) - 23.3219).abs() < 1e-9);
        assert_same(&parse_save(&text), &sofia());
    }

    #[test]
    fn each_save_key_falls_back() {
        for bad in [
            "",
            "{",
            "[]",
            "null",
            "{}",
            r#"{"money":-5}"#,
            r#"{"money":1.5}"#,
            r#"{"money":"10"}"#,
        ] {
            assert_eq!(parse_save(bad), Save::default(), "{bad}");
        }
        // A file from before the position and goal were saved.
        assert_eq!(parse_save("{\n  \"money\": 120\n}\n"), money(120));
        assert_eq!(parse_save(r#"{"money":120,"later":1}"#), money(120));

        let good = sofia();
        for bad in [
            "null",
            "5",
            "[]",
            "[42.7]",
            "[42.7,23.3,1]",
            r#"["42.7",23.3]"#,
            "[85.1,23.3]",
            "[42.7,-180.1]",
        ] {
            let text =
                format!(r#"{{"money":120,"goal":{GOAL},"position":{bad},"progress":0.375}}"#);
            let want = Save {
                position: None,
                ..good.clone()
            };
            assert_eq!(parse_save(&text), want, "{bad}");
        }
        for bad in ["null", "-1", "1.5", "\"7\"", "18446744073709551615"] {
            let text = format!(
                r#"{{"money":120,"goal":{bad},"position":[42.6977,23.3219],"progress":0.375}}"#
            );
            let want = Save {
                goal: None,
                ..good.clone()
            };
            assert_same(&parse_save(&text), &want);
        }
        for bad in ["null", "-0.1", "1.1", "\"0.5\""] {
            let text = format!(r#"{{"money":120,"progress":{bad}}}"#);
            assert_eq!(parse_save(&text), money(120), "{bad}");
        }
    }

    #[test]
    fn earn_adds_ten_and_saturates() {
        let mut save = money(120);
        save.earn();
        assert_eq!(save.money, 130);
        let mut rich = money(u64::MAX - 3);
        rich.earn();
        assert_eq!(rich.money, u64::MAX);
    }

    #[test]
    fn store_writes_the_whole_state_only_on_change() {
        let dir = std::env::temp_dir().join(format!("osm_walker_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SAVE_PATH);
        let read = || std::fs::read_to_string(&path).ok();
        let node = node_id(9253 * 4096 + 700, 6039 * 4096 + 900);
        let mut walker = Walker::new(node);
        let at = |money, goal| Save {
            money,
            position: Some(node_world(node)),
            goal,
            progress: 0.0,
            goals: 0,
        };

        let mut file = SaveFile::load(&path, true);
        file.save.earn();
        assert!(file.store(&walker), "written");
        assert_eq!(read(), Some(save_json(&at(10, None))));
        // The goal alone changed: money and position are written with it.
        let state = |_| CellState::NotRequested;
        walker.update(&StreetGraph::default(), state, 0.0, |_, _| Some(GOAL));
        file.store(&walker);
        assert_eq!(read(), Some(save_json(&at(10, Some(GOAL)))));
        assert_same(&SaveFile::load(&path, true).save, &at(10, Some(GOAL)));
        std::fs::remove_file(&path).unwrap();
        assert!(file.store(&walker), "unchanged");
        assert_eq!(read(), None, "an unchanged save was written again");
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(left.is_empty(), "files left behind: {left:?}");

        let mut file = SaveFile::load(&path, false);
        file.save.earn();
        assert!(file.store(&walker), "read-only");
        assert_eq!(read(), None, "a read-only save was written");

        // A write that fails (a folder is in the way) is tried again.
        std::fs::create_dir(&path).unwrap();
        let mut file = SaveFile::load(&path, true);
        assert!(!file.store(&walker), "failed");
        std::fs::remove_dir(&path).unwrap();
        assert!(file.store(&walker), "tried again");
        assert_eq!(read(), Some(save_json(&at(0, Some(GOAL)))));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_deletes_the_file() {
        let dir = std::env::temp_dir().join(format!("osm_walker_reset_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SAVE_PATH);
        std::fs::write(&path, save_json(&sofia())).unwrap();

        assert!(SaveFile::load(&path, false).reset(), "read-only");
        assert!(path.exists(), "a read-only save was deleted");
        let file = SaveFile::load(&path, true);
        assert!(file.reset(), "deleted");
        assert!(!path.exists());
        assert!(file.reset(), "no file");
        assert_eq!(SaveFile::load(&path, true).save, Save::default());

        std::fs::create_dir(&path).unwrap();
        assert!(!file.reset(), "a folder is in the way");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
