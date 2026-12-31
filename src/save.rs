//! The player's save file, `save.json` in the working directory: what outlives a run, so starting
//! the app again goes on as if it was never closed. Each missing or bad key falls back to its
//! default; it is written only on change, and always whole.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::areas::{AREAS, index_of};
use crate::cell::NodeId;
use crate::data_file;
use crate::entity::{Entity, EntityId, Handle, World};
use crate::orders::{self, Stage};
use crate::player::{self, CartEntry};
use crate::walker::{Kept, Trip, Walker};
use crate::{world_fraction, world_lat_lon};

pub const SAVE_PATH: &str = "save.json";
/// What every goal paid before there were orders.
const OLD_EARN: u64 = 10;

/// One field per key. A new one doesn't compile until `parse_save` and `save_json` have it too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Save {
    /// Where he is, as a world fraction; latitude and longitude in the file.
    pub position: Option<(f64, f64)>,
    pub goal: Option<NodeId>,
    /// The share of the way to the goal behind him, 0 to 1.
    pub progress: f64,
    /// Orders delivered so far, called goals in the files; they open areas.
    pub goals: u64,
    /// As they were at the last `store`; the walker's locks have the current ones. Indices into
    /// `AREAS`, keys in the file.
    pub bought_areas: BTreeSet<usize>,
    /// As these three were at the last `store`; the player's entity has the current ones.
    pub money: u64,
    pub cart: Vec<CartEntry>,
    pub owned: BTreeMap<EntityId, u64>,
    /// As it was at the last `store`; the walker has the current one.
    pub trip: Trip,
    /// `orders::stage_json` at the last `store`, null before the first.
    pub order: Value,
}

impl Save {
    /// The player's entity, for `PLAYER`.
    pub fn player(&self) -> Entity {
        player::new(self.money, self.cart.clone(), self.owned.clone())
    }
}

pub fn parse_save(text: &str) -> Save {
    let json: Value = serde_json::from_str(text).unwrap_or_default();
    let money = json["money"].as_u64().unwrap_or(0);
    Save {
        money,
        // Saves from before it was counted: every goal earned the same.
        goals: json["goals"].as_u64().unwrap_or(money / OLD_EARN),
        bought_areas: parse_areas(&json["bought_areas"]),
        position: data_file::parse_lat_lon(&json["position"])
            .map(|(lat, lon)| world_fraction(lat, lon)),
        goal: orders::parse_node(&json["goal"]),
        progress: json["progress"]
            .as_f64()
            .filter(|share| (0.0..=1.0).contains(share))
            .unwrap_or(0.0),
        cart: parse_cart(&json["cart"]).unwrap_or_default(),
        owned: parse_owned(&json["owned"]).unwrap_or_default(),
        trip: match &json["trip"] {
            Value::Number(shop) => {
                let shop = shop.as_u64().map(EntityId);
                shop.map_or(Trip::None, Trip::Going)
            }
            // "going" is from before it was saved which shop he goes to.
            Value::String(trip) if ["queued", "going"].contains(&trip.as_str()) => Trip::Queued,
            _ => Trip::None,
        },
        order: json["order"].clone(),
    }
}

/// Skips an area that no longer exists, so he keeps the others he paid for.
fn parse_areas(json: &Value) -> BTreeSet<usize> {
    let keys = json.as_array().into_iter().flatten();
    keys.filter_map(|key| index_of(key.as_str()?)).collect()
}

fn parse_cart(json: &Value) -> Option<Vec<CartEntry>> {
    let entry = |json: &Value| {
        Some(CartEntry {
            item: Handle::to(EntityId(json["item"].as_u64()?)),
            paid: json["paid"].as_u64()?,
        })
    };
    json.as_array()?.iter().map(entry).collect()
}

fn parse_owned(json: &Value) -> Option<BTreeMap<EntityId, u64>> {
    let owned = json.as_object()?.iter();
    owned
        .map(|(id, count)| Some((EntityId(data_file::parse_id(id)?), count.as_u64()?)))
        .collect()
}

fn save_json(save: &Save) -> Value {
    // No `..`, so a new field can't be left out of the file.
    let Save {
        money,
        position,
        goal,
        progress,
        goals,
        bought_areas,
        cart,
        owned,
        trip,
        order,
    } = save;
    let position = position.map(|at| {
        let (lat, lon) = world_lat_lon(at);
        [lat, lon]
    });
    let bought_areas: Vec<&str> = bought_areas
        .iter()
        .map(|&area| AREAS[area].key.as_str())
        .collect();
    let cart: Vec<Value> = cart
        .iter()
        .map(|CartEntry { item, paid }| json!({ "item": item.id().0, "paid": paid }))
        .collect();
    let owned: Value = owned
        .iter()
        .map(|(id, &count)| (id.0.to_string(), count))
        .collect();
    let trip = match trip {
        Trip::None => Value::Null,
        Trip::Queued => "queued".into(),
        Trip::Going(shop) => shop.0.into(),
    };
    json!({
        "money": money,
        "position": position,
        "goal": goal,
        "progress": progress,
        "goals": goals,
        "bought_areas": bought_areas,
        "cart": cart,
        "owned": owned,
        "trip": trip,
        "order": order,
    })
}

pub struct SaveFile {
    pub save: Save,
    /// The save last read from or written to the file.
    saved: Save,
    path: PathBuf,
    /// Smoke UI shots read the file but never write it.
    writes: bool,
    /// The file is there but could not be read: the first `store` sets it aside.
    broken: bool,
}

impl SaveFile {
    /// A missing or unreadable file gives the default save; an unreadable one is kept.
    pub fn load(path: impl Into<PathBuf>, writes: bool) -> Self {
        let path = path.into();
        let read = std::fs::read_to_string(&path).and_then(|text| {
            serde_json::from_str::<serde_json::Map<String, Value>>(&text)?;
            Ok(parse_save(&text))
        });
        let broken = match &read {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                eprintln!("could not read {}: {error}", path.display());
                true
            }
            _ => false,
        };
        let save = read.unwrap_or_default();
        SaveFile {
            saved: save.clone(),
            save,
            path,
            writes,
            broken,
        }
    }

    /// A `save` for a design shot: no file is read or written.
    pub fn unwritten(save: Save) -> Self {
        SaveFile {
            saved: save.clone(),
            save,
            path: PathBuf::new(),
            writes: false,
            broken: false,
        }
    }

    /// The only way to write the file: takes in what the player in `world` has, where `walker` is, is
    /// going and how far he got, and the `stage` of his orders, and writes the whole save if it changed
    /// since it was last read or written. The file is replaced in one step, so a crash never leaves half
    /// of it; after a failed write the next call tries again. False only when the write failed.
    pub fn store(&mut self, world: &World, walker: &Walker, stage: &Stage) -> bool {
        let Kept {
            position,
            goal,
            progress,
            goals,
            bought_areas,
            trip,
        } = walker.kept();
        self.save = Save {
            position: Some(position),
            goal,
            progress,
            goals,
            bought_areas,
            trip,
            money: world.money(),
            cart: world.cart().to_vec(),
            owned: world.owned().collect(),
            order: orders::stage_json(world, stage),
        };
        if !self.writes || self.save == self.saved {
            return true;
        }
        let written = self
            .set_broken_aside()
            .and_then(|()| data_file::save(&self.path, &save_json(&self.save)));
        match &written {
            Ok(()) => self.saved = self.save.clone(),
            Err(error) => eprintln!("could not save {}: {error}", self.path.display()),
        }
        written.is_ok()
    }

    /// Renames a file that could not be read to `save.json.<time>.bad`, so the new save never costs
    /// him the old one.
    fn set_broken_aside(&mut self) -> std::io::Result<()> {
        if self.broken {
            let bad = format!("json.{}.bad", data_file::new_id(None));
            match std::fs::rename(&self.path, self.path.with_extension(bad)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => self.broken = false,
            }
        }
        Ok(())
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
    use std::rc::Rc;

    use super::*;
    use crate::cell::node_id;
    use crate::conditions::{self, Locks};
    use crate::entity::Money;
    use crate::gameplay::PayRates;
    use crate::graph::{StreetGraph, node_world};
    use crate::pathfind::CellState;
    use crate::player::PLAYER;

    /// 9253 * 4096 + 7, 6039 * 4096 + 9 on the node grid, in central Sofia.
    const GOAL: NodeId = 162_780_527_558_488_073;

    const RATES: PayRates = PayRates {
        base: 5,
        per_km: 10,
        min: 1,
    };

    const WAITS: Stage = Stage::Waiting { left: 20.0 };

    fn money(money: u64) -> Save {
        Save {
            money,
            goals: money / OLD_EARN,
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
            ..Save::default()
        }
    }

    fn save_text(save: &Save) -> String {
        serde_json::to_string_pretty(&save_json(save)).unwrap() + "\n"
    }

    const SHOES: EntityId = EntityId(1);
    const MAP: EntityId = EntityId(2);
    const OLD: EntityId = EntityId(3);

    const SHOP: EntityId = EntityId(10);

    /// Latitude and longitude lose the last bits of a world fraction (well under a millimetre).
    fn assert_same(got: &Save, want: &Save) {
        assert_eq!(
            (got.money, got.goal, got.goals),
            (want.money, want.goal, want.goals)
        );
        assert_eq!(got.progress, want.progress);
        assert_eq!((&got.cart, &got.owned), (&want.cart, &want.owned));
        assert_eq!(
            (&got.bought_areas, got.trip, &got.order),
            (&want.bought_areas, want.trip, &want.order)
        );
        assert_eq!(got.position.is_some(), want.position.is_some());
        if let (Some(got), Some(want)) = (got.position, want.position) {
            let off = (got.0 - want.0).hypot(got.1 - want.1);
            assert!(off < 1e-12, "{got:?} vs {want:?}");
        }
    }

    #[test]
    fn save_round_trips_with_every_key() {
        let empty = "{\n  \"bought_areas\": [],\n  \"cart\": [],\n  \"goal\": null,\n  \"goals\": 12,\n  \"money\": 120,\n  \
                     \"order\": null,\n  \"owned\": {},\n  \"position\": null,\n  \"progress\": 0.0,\n  \"trip\": null\n}\n";
        assert_eq!(save_text(&money(120)), empty);
        assert_eq!(parse_save(empty), money(120));

        let text = save_text(&sofia());
        let json: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["goal"], GOAL);
        assert_eq!(json["progress"], 0.375);
        let degrees = |i: usize| json["position"][i].as_f64().unwrap();
        assert!((degrees(0) - 42.6977).abs() < 1e-9 && (degrees(1) - 23.3219).abs() < 1e-9);
        assert_same(&parse_save(&text), &sofia());

        for trip in [Trip::None, Trip::Queued, Trip::Going(SHOP)] {
            let entry = |item, paid| CartEntry {
                item: Handle::to(item),
                paid,
            };
            let full = Save {
                cart: vec![entry(MAP, 20), entry(SHOES, 45), entry(MAP, 25)],
                owned: BTreeMap::from([(OLD, 2), (EntityId(1_735_689_600_000), 1)]),
                bought_areas: BTreeSet::from([0, 7]),
                trip,
                order: json!({ "stage": "waiting", "left": 7.25 }),
                ..sofia()
            };
            assert_same(&parse_save(&save_text(&full)), &full);
        }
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
        assert_eq!(parse_save(r#"{"trip":"going"}"#).trip, Trip::Queued);
        for bad in [
            r#""cart":[{"item":1}]"#,
            r#""trip":-7"#,
            r#""cart":{"item":1,"paid":5}"#,
            r#""owned":{"x":1}"#,
            r#""owned":{"1":-1}"#,
            r#""trip":"flying""#,
            r#""bought_areas":["Няма такъв"]"#,
            r#""bought_areas":[0]"#,
            r#""bought_areas":"Център""#,
        ] {
            let text = format!(r#"{{"money":120,{bad}}}"#);
            assert_eq!(parse_save(&text), money(120), "{bad}");
        }
        let kept = parse_save(r#"{"bought_areas":["Няма такъв","Център"]}"#).bought_areas;
        assert_eq!(kept, BTreeSet::from([index_of("Център").unwrap()]));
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
            order: orders::stage_json(&World::default(), &WAITS),
            ..Save::default()
        };

        let mut file = SaveFile::load(&path, true);
        let mut world = conditions::areas();
        world.set_price(7, 30);
        world.load(vec![(PLAYER, file.save.player())]).unwrap();
        world.earn(RATES, 1000.0, 1.0);
        assert!(file.store(&world, &walker, &WAITS), "written");
        assert_eq!(read(), Some(save_text(&at(15, None))));
        // The goal alone changed: money and position are written with it.
        let state = |_| CellState::NotRequested;
        walker.update(&StreetGraph::default(), state, 0.0, |_, _| Some(GOAL));
        file.store(&world, &walker, &WAITS);
        assert_eq!(read(), Some(save_text(&at(15, Some(GOAL)))));
        assert_same(&SaveFile::load(&path, true).save, &at(15, Some(GOAL)));
        std::fs::remove_file(&path).unwrap();
        assert!(file.store(&world, &walker, &WAITS), "unchanged");
        assert_eq!(read(), None, "an unchanged save was written again");
        // The cart and the queued trip are written too, and the cart stays in the save.
        let mut shopper = Walker::new(node);
        let entry = CartEntry {
            item: Handle::to(SHOP),
            paid: 50,
        };
        let player = player::new(0, vec![entry], [(OLD, 1)].into());
        *world.get_mut(PLAYER).unwrap() = player;
        shopper.set_shopping(&StreetGraph::default(), world.wanted_shops());
        for _ in 0..2 {
            assert!(file.store(&world, &shopper, &WAITS));
            let loaded = SaveFile::load(&path, true).save;
            assert_eq!((loaded.cart.len(), loaded.owned.len()), (1, 1));
            assert_eq!((loaded.money, loaded.trip), (0, Trip::Queued));
            assert_eq!(loaded.player(), *world.get(PLAYER).unwrap());
        }
        // So is an area he buys.
        let locks = Rc::new(Locks::new(&world, 0, BTreeSet::new()));
        shopper.set_locks(&StreetGraph::default(), locks.clone());
        world.get_mut(PLAYER).unwrap().set(Money(50));
        assert!(world.buy_area(&locks, 7) && file.store(&world, &shopper, &WAITS));
        let loaded = SaveFile::load(&path, true).save;
        assert_eq!(
            (loaded.money, &loaded.bought_areas),
            (20, &BTreeSet::from([7]))
        );
        assert!(!Locks::new(&world, loaded.goals, loaded.bought_areas).any_closed());
        std::fs::remove_file(&path).unwrap();
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(left.is_empty(), "files left behind: {left:?}");

        *world.get_mut(PLAYER).unwrap() = Save::default().player();
        world.earn(RATES, 1000.0, 1.0);
        let mut file = SaveFile::load(&path, false);
        assert!(file.store(&world, &walker, &WAITS), "read-only");
        assert_eq!(read(), None, "a read-only save was written");

        // A write that fails (a folder is in the way) is tried again.
        let mut file = SaveFile::load(&path, true);
        std::fs::create_dir(&path).unwrap();
        assert!(!file.store(&world, &walker, &WAITS), "failed");
        std::fs::remove_dir(&path).unwrap();
        assert!(file.store(&world, &walker, &WAITS), "tried again");
        assert_eq!(read(), Some(save_text(&at(15, Some(GOAL)))));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_that_cannot_be_read_is_set_aside() {
        let mut world = World::default();
        world
            .load(vec![(PLAYER, Save::default().player())])
            .unwrap();
        let dir = std::env::temp_dir().join(format!("osm_walker_broken_{}", std::process::id()));
        let walker = Walker::new(node_id(9253 * 4096 + 700, 6039 * 4096 + 900));
        for broken in [
            &b"{\"money\": 5000,"[..],
            b"{\"money\": 5000}\xff",
            b"[]",
            b"",
        ] {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(SAVE_PATH);
            std::fs::write(&path, broken).unwrap();
            assert!(
                SaveFile::load(&path, false).store(&world, &walker, &WAITS),
                "read-only"
            );
            assert_eq!(std::fs::read(&path).unwrap(), broken);

            world.get_mut(PLAYER).unwrap().set(Money(0));
            let mut file = SaveFile::load(&path, true);
            assert_eq!(file.save, Save::default());
            assert!(file.store(&world, &walker, &WAITS));
            world.get_mut(PLAYER).unwrap().set(Money(10));
            assert!(file.store(&world, &walker, &WAITS));
            assert_eq!(SaveFile::load(&path, true).save.money, 10);
            let files = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path());
            let kept: Vec<_> = files.filter(|file| *file != path).collect();
            assert_eq!(kept.len(), 1, "{kept:?}");
            assert_eq!(std::fs::read(&kept[0]).unwrap(), broken);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_deletes_the_file() {
        let dir = std::env::temp_dir().join(format!("osm_walker_reset_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SAVE_PATH);
        std::fs::write(&path, save_text(&sofia())).unwrap();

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
