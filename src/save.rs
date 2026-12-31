//! The player's save file, `save.json` in the working directory: what outlives a run, so starting
//! the app again goes on as if it was never closed. Each missing or bad key falls back to its
//! default; it is written only on change, and always whole.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::areas::{AREAS, index_of};
use crate::cell::NodeId;
use crate::conditions::Locks;
use crate::data_file;
use crate::gameplay::PayRates;
use crate::items::{self, ItemId, Items, Modifier};
use crate::orders::{self, Stage};
use crate::walker::{Kept, Trip, Walker};
use crate::{world_fraction, world_lat_lon};

pub const SAVE_PATH: &str = "save.json";
/// What every goal paid before there were orders.
const OLD_EARN: u64 = 10;

/// One item he has paid for and gets at the shop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CartEntry {
    pub item: ItemId,
    /// What he paid, and gets back if he removes it.
    pub paid: u64,
}

/// One field per key. A new one doesn't compile until `parse_save` and `save_json` have it too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Save {
    pub money: u64,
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
    /// In the order he added them; two of an item are two entries.
    pub cart: Vec<CartEntry>,
    /// How many he has of each item. One that no longer exists stays, without any effect.
    pub owned: BTreeMap<ItemId, u64>,
    /// As it was at the last `store`; the walker has the current one.
    pub trip: Trip,
    /// As it was at the last `store`; `Orders` has the current one. None before the first.
    pub stage: Option<Stage>,
}

impl Save {
    /// What an order of 1 km would earn him with one more of each of `extra`, before the multiplier
    /// of its area.
    pub fn earnings_with(
        &self,
        items: &Items,
        rates: PayRates,
        extra: impl IntoIterator<Item = ItemId>,
    ) -> u64 {
        self.earnings_in(items, rates, extra, 1000.0, 1.0)
    }

    /// What an order of `metres` pays him now, to a client in an area with this multiplier.
    pub fn earnings(
        &self,
        items: &Items,
        rates: PayRates,
        metres: f64,
        area_multiplier: f64,
    ) -> u64 {
        self.earnings_in(items, rates, [], metres, area_multiplier)
    }

    fn earnings_in(
        &self,
        items: &Items,
        rates: PayRates,
        extra: impl IntoIterator<Item = ItemId>,
        metres: f64,
        area_multiplier: f64,
    ) -> u64 {
        let modifiers = self.modifiers(items, extra);
        // One more factor, so the euros are rounded only once.
        let area = (Modifier::EarnTimes(area_multiplier), 1);
        let base = rates.base as f64 + rates.per_km as f64 * metres / 1000.0;
        items::earnings(base, modifiers.chain([area])).max(rates.min)
    }

    /// How many times his usual speed he walks with what he has.
    pub fn speed(&self, items: &Items) -> f64 {
        items::speed(self.modifiers(items, []))
    }

    /// Those of all he has and of one more of each of `extra`, with how many of each there are.
    fn modifiers(
        &self,
        items: &Items,
        extra: impl IntoIterator<Item = ItemId>,
    ) -> impl Iterator<Item = (Modifier, u64)> {
        let owned = self.owned.iter().map(|(&id, &count)| (id, count));
        let owned = owned.chain(extra.into_iter().map(|id| (id, 1)));
        let owned = owned.filter_map(|(id, count)| Some((items.get(&id)?, count)));
        owned.flat_map(|(item, count)| item.modifiers.iter().map(move |&m| (m, count)))
    }

    /// Pays him for an order (`earnings`); returns how much.
    pub fn earn(
        &mut self,
        items: &Items,
        rates: PayRates,
        metres: f64,
        area_multiplier: f64,
    ) -> u64 {
        let earned = self.earnings(items, rates, metres, area_multiplier);
        self.money = self.money.saturating_add(earned);
        earned
    }

    fn can_buy(&self, item: &items::Item) -> bool {
        item.sold && item.price <= self.money
    }

    /// Pays for one of `item` and puts it in the cart. False, with nothing changed, when it is not
    /// sold or too expensive.
    pub fn add_to_cart(&mut self, items: &Items, item: ItemId) -> bool {
        let Some(found) = items.get(&item).filter(|found| self.can_buy(found)) else {
            return false;
        };
        let paid = found.price;
        self.money -= paid;
        self.cart.push(CartEntry { item, paid });
        true
    }

    /// Pays for top area `area`, which opens it. False, with nothing changed, when it is not for
    /// sale, already his or too expensive, when not all its conditions are met, or when it borders no
    /// open area.
    pub fn buy_area(&mut self, locks: &Locks, area: usize) -> bool {
        let price = locks.price(area).filter(|&price| price <= self.money);
        let Some(price) = price.filter(|_| locks.conditions_met(area) && locks.borders_open(area))
        else {
            return false;
        };
        self.money -= price;
        locks.buy(area);
        true
    }

    /// Takes entry `index` out of the cart and gives back what he paid for it.
    pub fn remove_from_cart(&mut self, index: usize) {
        let entry = self.cart.remove(index);
        self.money = self.money.saturating_add(entry.paid);
    }

    /// At the shop: everything in the cart is his.
    pub fn receive_cart(&mut self) {
        for entry in self.cart.drain(..) {
            let count = self.owned.entry(entry.item).or_default();
            *count = count.saturating_add(1);
        }
    }

    /// Right after `load`: gives back what he paid for items in the cart that no longer exist.
    pub fn refund_missing(&mut self, items: &Items) {
        self.cart.retain(|entry| {
            let exists = items.contains_key(&entry.item);
            if !exists {
                self.money = self.money.saturating_add(entry.paid);
            }
            exists
        });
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
        trip: match json["trip"].as_str() {
            Some("queued") => Trip::Queued,
            Some("going") => Trip::Going,
            _ => Trip::None,
        },
        stage: orders::parse_stage(&json["order"]),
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
            item: ItemId(json["item"].as_u64()?),
            paid: json["paid"].as_u64()?,
        })
    };
    json.as_array()?.iter().map(entry).collect()
}

fn parse_owned(json: &Value) -> Option<BTreeMap<ItemId, u64>> {
    let owned = json.as_object()?.iter();
    owned
        .map(|(id, count)| Some((ItemId(data_file::parse_id(id)?), count.as_u64()?)))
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
        stage,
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
        .map(|CartEntry { item, paid }| json!({ "item": item.0, "paid": paid }))
        .collect();
    let owned: Value = owned
        .iter()
        .map(|(id, &count)| (id.0.to_string(), count))
        .collect();
    let trip = match trip {
        Trip::None => None,
        Trip::Queued => Some("queued"),
        Trip::Going => Some("going"),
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
        "order": stage.as_ref().map(orders::stage_json),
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

    /// The only way to write the file: takes in where `walker` is, is going and how far he got, and the
    /// `stage` of his orders, and writes the whole save if it changed since it was last read or written. The file is replaced
    /// in one step, so a crash never leaves half of it; after a failed write the next call tries
    /// again. False only when the write failed.
    pub fn store(&mut self, walker: &Walker, stage: &Stage) -> bool {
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
            stage: Some(stage.clone()),
            // What only the save has.
            money: self.save.money,
            cart: std::mem::take(&mut self.save.cart),
            owned: std::mem::take(&mut self.save.owned),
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
    use crate::areas::NEIGHBOURS;
    use crate::cell::node_id;
    use crate::conditions::{AreaProperties, Condition};
    use crate::graph::{StreetGraph, node_world};
    use crate::items::Item;
    use crate::pathfind::CellState;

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

    const SHOES: ItemId = ItemId(1);
    const MAP: ItemId = ItemId(2);
    const OLD: ItemId = ItemId(3);

    /// Shoes for 50 and a map for 20 on sale; the old item for 5 no longer is.
    fn stock() -> Items {
        let item = |price, sold, modifier| Item {
            name: "x".to_string(),
            price,
            sold,
            modifiers: vec![modifier],
        };
        Items::from([
            (SHOES, item(50, true, Modifier::EarnMore(5))),
            (MAP, item(20, true, Modifier::EarnTimes(1.5))),
            (OLD, item(5, false, Modifier::EarnMore(1))),
        ])
    }

    /// Latitude and longitude lose the last bits of a world fraction (well under a millimetre).
    fn assert_same(got: &Save, want: &Save) {
        assert_eq!(
            (got.money, got.goal, got.goals),
            (want.money, want.goal, want.goals)
        );
        assert_eq!(got.progress, want.progress);
        assert_eq!((&got.cart, &got.owned), (&want.cart, &want.owned));
        assert_eq!(
            (&got.bought_areas, got.trip, &got.stage),
            (&want.bought_areas, want.trip, &want.stage)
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

        for trip in [Trip::None, Trip::Queued, Trip::Going] {
            let entry = |item, paid| CartEntry { item, paid };
            let full = Save {
                cart: vec![entry(MAP, 20), entry(SHOES, 45), entry(MAP, 25)],
                owned: BTreeMap::from([(OLD, 2), (ItemId(1_735_689_600_000), 1)]),
                bought_areas: BTreeSet::from([0, 7]),
                trip,
                stage: Some(Stage::Waiting { left: 7.25 }),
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
        for bad in [
            r#""cart":[{"item":1}]"#,
            r#""cart":{"item":1,"paid":5}"#,
            r#""owned":{"x":1}"#,
            r#""owned":{"1":-1}"#,
            r#""trip":"flying""#,
            r#""order":{"stage":"waiting"}"#,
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
    fn an_order_earns_the_base_the_distance_and_what_his_items_add() {
        let items = stock();
        let mut save = money(120);
        for (metres, euros) in [
            (1000.0, 15),
            (2000.0, 25),
            (549.0, 10),
            (551.0, 11),
            (3.0, 5),
        ] {
            assert_eq!(
                save.earnings(&items, RATES, metres, 1.0),
                euros,
                "{metres} m"
            );
        }
        let rates = PayRates {
            base: 0,
            per_km: 3,
            min: 4,
        };
        for (metres, euros) in [(3000.0, 9), (3.0, 4)] {
            assert_eq!(save.earnings(&items, rates, metres, 1.0), euros);
        }
        assert_eq!(
            (save.earn(&items, RATES, 1000.0, 1.0), save.money),
            (15, 135)
        );
        // An owned item works after it is no longer sold, and one that is gone does nothing.
        save.owned = BTreeMap::from([(SHOES, 2), (MAP, 1), (OLD, 1), (ItemId(99), 7)]);
        assert_eq!(save.earnings_with(&items, RATES, []), 39); // (5 + 10 + 2 * 5 + 1) * 1.5
        assert_eq!(
            (save.earn(&items, RATES, 1000.0, 1.0), save.money),
            (39, 174)
        );
        save.money = u64::MAX - 3;
        save.earn(&items, RATES, 1000.0, 1.0);
        assert_eq!(save.money, u64::MAX);
    }

    #[test]
    fn only_what_he_has_changes_his_speed() {
        let mut items = stock();
        items.get_mut(&SHOES).unwrap().modifiers = vec![Modifier::WalkTimes(2.0)];
        let mut save = money(120);
        assert!(save.add_to_cart(&items, SHOES));
        assert_eq!(save.speed(&items), 1.0, "still in the cart");
        save.receive_cart();
        assert!((save.speed(&items) - 2.0).abs() < 1e-9);
        save.owned = BTreeMap::from([(SHOES, 2), (MAP, 1), (ItemId(99), 7)]);
        assert!((save.speed(&items) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn an_areas_multiplier_comes_after_his_items_and_is_rounded_once() {
        let items = stock();
        let mut save = money(120);
        assert_eq!(
            (save.earn(&items, RATES, 1000.0, 2.5), save.money),
            (38, 158)
        );
        assert_eq!(save.earn(&items, RATES, 1000.0, 0.01), 1);
        save.owned = BTreeMap::from([(SHOES, 1), (MAP, 1)]);
        // (5 + 9 + 5) * 1.5 = 28.5; rounded before the area's 3 it would be 87.
        assert_eq!(save.earn(&items, RATES, 900.0, 3.0), 86);
        assert_eq!(save.earnings_with(&items, RATES, []), 30);
    }

    #[test]
    fn an_area_is_bought_once_when_its_conditions_are_met_and_he_can_pay() {
        let mut properties = AreaProperties::default();
        properties.set_conditions(0, vec![Condition::GoalsCompleted(1)]);
        properties.set_price(0, 50);
        let locks = Locks::new(&properties, 0, BTreeSet::new());
        let mut save = money(99);
        let refused = |save: &mut Save, area| {
            let (before, bought) = (save.clone(), locks.bought().clone());
            assert!(!save.buy_area(&locks, area));
            assert_eq!((&*save, &*locks.bought()), (&before, &bought));
        };
        refused(&mut save, 0);
        locks.goal_reached();
        save.money = 49;
        refused(&mut save, 0);
        refused(&mut save, 1);
        save.money = 99;
        assert!(locks.any_closed() && save.buy_area(&locks, 0));
        assert_eq!((save.money, locks.any_closed()), (49, false));
        save.money = 99;
        refused(&mut save, 0);

        // Nor when every area around it is closed.
        for &near in &NEIGHBOURS[0] {
            properties.set_price(near, 999);
        }
        let locks = Locks::new(&properties, 1, BTreeSet::new());
        assert!(!save.buy_area(&locks, 0) && save.money == 99);
    }

    #[test]
    fn the_cart_takes_the_money_and_gives_back_what_was_paid() {
        let mut items = stock();
        let mut save = money(75);
        assert!(save.add_to_cart(&items, SHOES) && save.add_to_cart(&items, MAP));
        assert_eq!(save.money, 5);
        for refused in [MAP, OLD, ItemId(99)] {
            assert!(!save.add_to_cart(&items, refused), "{refused:?}");
        }
        assert_eq!((save.money, save.cart.len()), (5, 2));

        // The price changed since.
        items.get_mut(&SHOES).unwrap().price = 500;
        save.remove_from_cart(0);
        assert_eq!(save.money, 55);
        save.remove_from_cart(0);
        assert_eq!((save.money, save.cart.len()), (75, 0));

        items = stock();
        for _ in 0..3 {
            assert!(save.add_to_cart(&items, MAP));
        }
        save.receive_cart();
        assert!(save.cart.is_empty());
        assert_eq!((save.money, &save.owned), (15, &BTreeMap::from([(MAP, 3)])));
    }

    #[test]
    fn items_that_no_longer_exist_are_refunded_on_load() {
        let mut items = stock();
        let mut save = money(70);
        assert!(save.add_to_cart(&items, SHOES) && save.add_to_cart(&items, MAP));
        save.owned.insert(SHOES, 1);
        items.remove(&SHOES);
        save.refund_missing(&items);
        assert_eq!((save.money, save.cart.len()), (50, 1));
        items.clear();
        save.refund_missing(&items);
        assert_eq!((save.money, save.cart.len()), (70, 0));
        assert_eq!(save.owned, BTreeMap::from([(SHOES, 1)]));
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
            stage: Some(WAITS),
            ..Save::default()
        };

        let mut file = SaveFile::load(&path, true);
        file.save.earn(&Items::new(), RATES, 1000.0, 1.0);
        assert!(file.store(&walker, &WAITS), "written");
        assert_eq!(read(), Some(save_text(&at(15, None))));
        // The goal alone changed: money and position are written with it.
        let state = |_| CellState::NotRequested;
        walker.update(&StreetGraph::default(), state, 0.0, |_, _| Some(GOAL));
        file.store(&walker, &WAITS);
        assert_eq!(read(), Some(save_text(&at(15, Some(GOAL)))));
        assert_same(&SaveFile::load(&path, true).save, &at(15, Some(GOAL)));
        std::fs::remove_file(&path).unwrap();
        assert!(file.store(&walker, &WAITS), "unchanged");
        assert_eq!(read(), None, "an unchanged save was written again");
        // The cart and the queued trip are written too, and the cart stays in the save.
        let (items, mut shopper) = (stock(), Walker::new(node));
        file.save.money = 50;
        assert!(file.save.add_to_cart(&items, SHOES));
        file.save.owned.insert(MAP, 1);
        shopper.set_shopping(&StreetGraph::default(), true);
        for _ in 0..2 {
            assert!(file.store(&shopper, &WAITS));
            let loaded = SaveFile::load(&path, true).save;
            assert_eq!((loaded.cart.len(), loaded.owned.len()), (1, 1));
            assert_eq!((loaded.money, loaded.trip), (0, Trip::Queued));
        }
        // So is an area he buys.
        let mut properties = AreaProperties::default();
        properties.set_price(7, 30);
        let locks = Rc::new(Locks::new(&properties, 0, BTreeSet::new()));
        shopper.set_locks(&StreetGraph::default(), locks.clone());
        file.save.money = 50;
        assert!(file.save.buy_area(&locks, 7) && file.store(&shopper, &WAITS));
        let loaded = SaveFile::load(&path, true).save;
        assert_eq!(
            (loaded.money, &loaded.bought_areas),
            (20, &BTreeSet::from([7]))
        );
        assert!(!Locks::new(&properties, loaded.goals, loaded.bought_areas).any_closed());
        std::fs::remove_file(&path).unwrap();
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(left.is_empty(), "files left behind: {left:?}");

        let mut file = SaveFile::load(&path, false);
        file.save.earn(&Items::new(), RATES, 1000.0, 1.0);
        assert!(file.store(&walker, &WAITS), "read-only");
        assert_eq!(read(), None, "a read-only save was written");

        // A write that fails (a folder is in the way) is tried again.
        let mut file = SaveFile::load(&path, true);
        std::fs::create_dir(&path).unwrap();
        assert!(!file.store(&walker, &WAITS), "failed");
        std::fs::remove_dir(&path).unwrap();
        assert!(file.store(&walker, &WAITS), "tried again");
        assert_eq!(read(), Some(save_text(&at(0, Some(GOAL)))));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_that_cannot_be_read_is_set_aside() {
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
                SaveFile::load(&path, false).store(&walker, &WAITS),
                "read-only"
            );
            assert_eq!(std::fs::read(&path).unwrap(), broken);

            let mut file = SaveFile::load(&path, true);
            assert_eq!(file.save, Save::default());
            assert!(file.store(&walker, &WAITS));
            file.save.money = 10;
            assert!(file.store(&walker, &WAITS));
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
