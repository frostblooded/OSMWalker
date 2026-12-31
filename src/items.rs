//! The items, and what they change for the player who owns them. An item is an entity with a `Name`, a
//! `Price` and `Modifiers`; a shop's `Sells` says that it is for sale there.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::data_file;
use crate::entity::{Entity, EntityId, Handle, Modifiers, Name, Price, World};

/// Every item, in the order they were made.
pub fn all(world: &World) -> impl Iterator<Item = (EntityId, &Entity)> + Clone {
    world.having::<Modifiers>()
}

/// The item a handle points at; None while it is not loaded.
pub fn find(world: &World, item: Handle) -> Option<&Entity> {
    item.get(world)
        .filter(|item| item.get::<Modifiers>().is_some())
}

pub fn item(name: &str, price: u64, modifiers: Vec<Modifier>) -> Entity {
    let item = Entity::default().with(Name(name.to_string()));
    item.with(Price(price)).with(Modifiers(modifiers))
}

/// What an item does for its owner. A new type is a variant here, plus its arms below and its place
/// in `TYPES`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modifier {
    /// This many more euros for each order.
    EarnMore(u64),
    /// The euros for each order times this: finite and above 0.
    EarnTimes(f64),
    /// His walking speed times this: finite and above 0.
    WalkTimes(f64),
}

/// The slowest and fastest his items make him, times his usual speed. With no upper end a frame of
/// wandering could last forever.
const SPEEDS: (f64, f64) = (0.01, 100.0);

impl Modifier {
    /// One of each type, as a new one starts: without any effect.
    pub const TYPES: [Modifier; 3] = [
        Modifier::EarnMore(0),
        Modifier::EarnTimes(1.0),
        Modifier::WalkTimes(1.0),
    ];

    /// The same type of modifier with a typed value; None when it can't have it.
    pub fn with_value(self, text: &str) -> Option<Self> {
        match self {
            Modifier::EarnMore(_) => text.parse().ok().map(Modifier::EarnMore),
            Modifier::EarnTimes(_) => parse_multiplier(text).map(Modifier::EarnTimes),
            Modifier::WalkTimes(_) => parse_multiplier(text).map(Modifier::WalkTimes),
        }
    }

    /// What it changes, short enough for the editor's dropdown.
    pub fn name(self) -> &'static str {
        match self {
            Modifier::EarnMore(_) => "+ pay",
            Modifier::EarnTimes(_) => "× pay",
            Modifier::WalkTimes(_) => "× speed",
        }
    }

    pub fn value(self) -> String {
        match self {
            Modifier::EarnMore(euros) => euros.to_string(),
            Modifier::EarnTimes(by) | Modifier::WalkTimes(by) => by.to_string(),
        }
    }

    fn to_json(self) -> Value {
        match self {
            Modifier::EarnMore(euros) => json!({ "type": "earn_more", "euros": euros }),
            Modifier::EarnTimes(by) => json!({ "type": "earn_times", "by": by }),
            Modifier::WalkTimes(by) => json!({ "type": "walk_times", "by": by }),
        }
    }

    fn from_json(json: &Value) -> Option<Self> {
        match json["type"].as_str()? {
            "earn_more" => Some(Modifier::EarnMore(json["euros"].as_u64()?)),
            "earn_times" => multiplier(json["by"].as_f64()?).map(Modifier::EarnTimes),
            "walk_times" => multiplier(json["by"].as_f64()?).map(Modifier::WalkTimes),
            _ => None,
        }
    }
}

/// `by` if it can multiply what an order pays or his speed: finite and above 0.
pub(crate) fn multiplier(by: f64) -> Option<f64> {
    (by.is_finite() && by > 0.0).then_some(by)
}

/// A typed multiplier, of an item or an area; None when it can't be one.
pub fn parse_multiplier(text: &str) -> Option<f64> {
    text.parse().ok().and_then(multiplier)
}

/// What an order pays: `base` euros and every addition, then times every multiplier, to the nearest euro.
/// Each modifier comes with how many of it there are; their order changes nothing.
pub fn earnings(base: f64, modifiers: impl IntoIterator<Item = (Modifier, u64)>) -> u64 {
    let mut sum = base;
    let mut factors = Vec::new();
    for (modifier, count) in modifiers {
        match modifier {
            Modifier::EarnMore(euros) => sum += euros as f64 * count as f64,
            Modifier::EarnTimes(by) => factors.push(by.powf(count as f64)),
            Modifier::WalkTimes(_) => {}
        }
    }
    // The last bits of a product depend on the order of its factors.
    factors.sort_by(f64::total_cmp);
    (sum * factors.iter().product::<f64>()).round() as u64
}

/// How many times his usual speed he walks, within `SPEEDS`. Each modifier comes with how many of it
/// there are.
pub fn speed(modifiers: impl IntoIterator<Item = (Modifier, u64)>) -> f64 {
    // Logarithms, as the powers themselves can overflow to infinity and to 0, which have no product.
    let logs = modifiers
        .into_iter()
        .map(|(modifier, count)| match modifier {
            Modifier::WalkTimes(by) => by.ln() * count as f64,
            Modifier::EarnMore(_) | Modifier::EarnTimes(_) => 0.0,
        });
    logs.sum::<f64>().exp().clamp(SPEEDS.0, SPEEDS.1)
}

/// `OSM_WALKER_ITEMS` names another file, for tests and screenshots.
pub fn path() -> PathBuf {
    data_file::path("OSM_WALKER_ITEMS", "items/properties.json")
}

/// Adds the items of the file to `world`, or none when it is broken.
pub fn load(path: &Path, world: &mut World) -> Result<(), String> {
    let file = data_file::load(path)?;
    let read = |(key, json): (&String, &Value)| {
        read(key, json).ok_or_else(|| format!("bad item {key}: {json}"))
    };
    world.load(file.iter().map(read).collect::<Result<_, _>>()?)
}

/// None for anything this version does not know, which the next save would drop.
fn read(key: &str, json: &Value) -> Option<(EntityId, Entity)> {
    let modifiers = json["modifiers"].as_array()?.iter();
    let modifiers = modifiers.map(Modifier::from_json).collect::<Option<_>>()?;
    let item = item(json["name"].as_str()?, json["price"].as_u64()?, modifiers);
    // The three above and no other.
    (json.as_object()?.len() == 3).then_some((EntityId(data_file::parse_id(key)?), item))
}

pub fn save(path: &Path, world: &World) -> io::Result<()> {
    let json = all(world).map(|(id, item)| {
        let modifiers: Vec<Value> = item.modifiers().iter().map(|m| m.to_json()).collect();
        let json = json!({ "name": item.name(), "price": item.price(), "modifiers": modifiers });
        (id.0.to_string(), json)
    });
    data_file::save(path, &json.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Modifier::{EarnMore, EarnTimes, WalkTimes};

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()))
    }

    fn loaded(path: &Path) -> Result<World, String> {
        let mut world = World::default();
        load(path, &mut world).map(|()| world)
    }

    #[test]
    fn items_survive_a_save_and_load_with_the_same_bytes() {
        let path = temp("items");
        assert_eq!(loaded(&path), Ok(World::default()));
        let mut world = World::default();
        let modifiers = vec![
            EarnMore(5),
            EarnTimes(1.15),
            EarnTimes(0.1 + 0.2),
            WalkTimes(1.1),
        ];
        world.spawn(item("Обувки", 50, modifiers));
        world.spawn(item("New item", 0, Vec::new()));
        save(&path, &world).unwrap();
        assert_eq!(loaded(&path).as_ref(), Ok(&world));
        let text = std::fs::read_to_string(&path).unwrap();
        save(&path, &loaded(&path).unwrap()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert!(load(&path, &mut world).is_err(), "their IDs are taken");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let path = temp("broken-items");
        let text = |modifiers: &str, more: &str| {
            format!(r#"{{"7": {{"name": "A", "price": 5, "modifiers": [{modifiers}]{more}}}}}"#)
        };
        let write = |json: &str| {
            std::fs::write(&path, json).unwrap();
            loaded(&path)
        };
        assert!(write(&text(r#"{"type": "earn_times", "by": 2}"#, "")).is_ok());
        for broken in [
            "{",
            "[]",
            r#"{"7": {}}"#,
            r#"{"7": {"name": "A", "price": -5, "modifiers": []}}"#,
            &text("", "").replace("\"7\"", "\"07\""),
            &text("", r#", "colour": 3"#),
            &text("", r#", "sold": true"#),
            &text(r#"{"type": "faster", "by": 2}"#, ""),
            &text(r#"{"type": "earn_more", "euros": 1.5}"#, ""),
            &text(r#"{"type": "earn_times", "by": 0}"#, ""),
            &text(r#"{"type": "walk_times", "by": 0}"#, ""),
        ] {
            assert!(write(broken).is_err(), "{broken}");
        }
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_modifier_takes_only_values_it_can_have() {
        assert_eq!(EarnMore(0).with_value("7"), Some(EarnMore(7)));
        assert_eq!(EarnTimes(1.0).with_value("1.5"), Some(EarnTimes(1.5)));
        for (kind, bad) in [
            (EarnMore(0), "-1"),
            (EarnMore(0), "1.5"),
            (EarnMore(0), ""),
            (EarnTimes(1.0), "0"),
            (EarnTimes(1.0), "-2"),
            (EarnTimes(1.0), "inf"),
            (EarnTimes(1.0), "NaN"),
            (EarnTimes(1.0), "x"),
            (WalkTimes(1.0), "0"),
        ] {
            assert_eq!(kind.with_value(bad), None, "{bad}");
        }
        for kind in Modifier::TYPES {
            assert_eq!(kind.with_value(&kind.value()), Some(kind));
            assert_eq!(earnings(10.0, [(kind, 3)]), 10, "a new one has an effect");
            assert_eq!(speed([(kind, 3)]), 1.0, "a new one has an effect");
        }
    }

    #[test]
    fn speed_multiplies_with_every_copy_and_stays_in_bounds() {
        assert_eq!(speed([]), 1.0);
        assert_eq!(speed([(EarnMore(5), 1), (EarnTimes(3.0), 2)]), 1.0);
        let faster = speed([(WalkTimes(1.1), 2), (EarnMore(5), 1), (WalkTimes(0.5), 1)]);
        assert!((faster - 1.1 * 1.1 * 0.5).abs() < 1e-9, "{faster}");
        assert_eq!(earnings(10.0, [(WalkTimes(2.0), 3)]), 10);

        let (huge, tiny) = ((WalkTimes(1e300), u64::MAX), (WalkTimes(1e-300), u64::MAX));
        assert_eq!(speed([huge]), SPEEDS.1);
        assert_eq!(speed([tiny]), SPEEDS.0);
        assert_eq!(speed([huge, tiny]), 1.0);
    }

    #[test]
    fn earnings_add_first_then_multiply_in_any_order() {
        assert_eq!(earnings(10.0, []), 10);
        assert_eq!(earnings(10.0, [(EarnMore(5), 1), (EarnTimes(1.5), 1)]), 23);
        assert_eq!(earnings(10.0, [(EarnTimes(1.5), 1), (EarnMore(5), 1)]), 23);
        assert_eq!(earnings(10.0, [(EarnMore(5), 2), (EarnTimes(2.0), 3)]), 160);
        assert_eq!(earnings(10.0, [(EarnTimes(0.01), 1)]), 0);

        let mut list = [1.1, 0.7, 1.3, 2.9, 0.3].map(|by| (EarnTimes(by), 1));
        let want = earnings(u64::MAX as f64 / 4.0, list);
        for _ in 0..list.len() {
            list.rotate_left(1);
            assert_eq!(earnings(u64::MAX as f64 / 4.0, list), want);
        }

        for huge in [(EarnMore(u64::MAX), 2), (EarnTimes(1e300), u64::MAX)] {
            assert_eq!(earnings(10.0, [huge]), u64::MAX);
        }
    }
}
