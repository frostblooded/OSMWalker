//! The items that shops sell, the same in every shop: what they cost and how they change the player
//! who owns them.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::data_file;

/// Never used again for another item, because saves name the items a player has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(pub u64);

/// All items, in the order they were made.
pub type Items = BTreeMap<ItemId, Item>;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    /// Whole euros.
    pub price: u64,
    /// Shops offer it. One that is no longer sold still works for who has it.
    pub sold: bool,
    pub modifiers: Vec<Modifier>,
}

impl Default for Item {
    fn default() -> Self {
        Item {
            name: "New item".to_string(),
            price: 0,
            sold: false,
            modifiers: Vec::new(),
        }
    }
}

/// What an item does for its owner. A new type is a variant here, plus its arms below and its place
/// in `TYPES`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modifier {
    /// This many more euros for each goal.
    EarnMore(u64),
    /// The euros for each goal times this: finite and above 0.
    EarnTimes(f64),
}

impl Modifier {
    /// One of each type, as a new one starts: without any effect.
    pub const TYPES: [Modifier; 2] = [Modifier::EarnMore(0), Modifier::EarnTimes(1.0)];

    /// A new modifier of the same type.
    pub fn initial(self) -> Self {
        match self {
            Modifier::EarnMore(_) => Modifier::EarnMore(0),
            Modifier::EarnTimes(_) => Modifier::EarnTimes(1.0),
        }
    }

    /// The same type of modifier with a typed value; None when it can't have it.
    pub fn with_value(self, text: &str) -> Option<Self> {
        match self {
            Modifier::EarnMore(_) => text.parse().ok().map(Modifier::EarnMore),
            Modifier::EarnTimes(_) => parse_multiplier(text).map(Modifier::EarnTimes),
        }
    }

    /// What it changes, short enough for the editor's dropdown.
    pub fn name(self) -> &'static str {
        match self {
            Modifier::EarnMore(_) => "+ per goal",
            Modifier::EarnTimes(_) => "× per goal",
        }
    }

    pub fn value(self) -> String {
        match self {
            Modifier::EarnMore(euros) => euros.to_string(),
            Modifier::EarnTimes(by) => by.to_string(),
        }
    }

    fn to_json(self) -> Value {
        match self {
            Modifier::EarnMore(euros) => json!({ "type": "earn_more", "euros": euros }),
            Modifier::EarnTimes(by) => json!({ "type": "earn_times", "by": by }),
        }
    }

    fn from_json(json: &Value) -> Option<Self> {
        match json["type"].as_str()? {
            "earn_more" => Some(Modifier::EarnMore(json["euros"].as_u64()?)),
            "earn_times" => multiplier(json["by"].as_f64()?).map(Modifier::EarnTimes),
            _ => None,
        }
    }
}

/// `by` if it can multiply what a goal pays: finite and above 0.
pub(crate) fn multiplier(by: f64) -> Option<f64> {
    (by.is_finite() && by > 0.0).then_some(by)
}

/// A typed multiplier, of an item or an area; None when it can't be one.
pub fn parse_multiplier(text: &str) -> Option<f64> {
    text.parse().ok().and_then(multiplier)
}

/// What a goal pays: `base` and every addition, then times every multiplier, to the nearest euro.
/// Each modifier comes with how many of it there are; their order changes nothing.
pub fn earnings(base: u64, modifiers: impl IntoIterator<Item = (Modifier, u64)>) -> u64 {
    let mut sum = base;
    let mut factors = Vec::new();
    for (modifier, count) in modifiers {
        match modifier {
            Modifier::EarnMore(euros) => sum = sum.saturating_add(euros.saturating_mul(count)),
            Modifier::EarnTimes(by) => factors.push(by.powf(count as f64)),
        }
    }
    // The last bits of a product depend on the order of its factors.
    factors.sort_by(f64::total_cmp);
    (sum as f64 * factors.iter().product::<f64>()).round() as u64
}

/// `OSM_WALKER_ITEMS` names another file, for tests and screenshots.
pub fn path() -> PathBuf {
    data_file::path("OSM_WALKER_ITEMS", "items/properties.json")
}

/// Adds `item` under an id of its own.
pub fn add(items: &mut Items, item: Item) -> ItemId {
    let highest = items.last_key_value().map(|(id, _)| id.0);
    let id = ItemId(data_file::new_id(highest));
    items.insert(id, item);
    id
}

pub fn load(path: &Path) -> Result<Items, String> {
    let file = data_file::load(path)?;
    let read = |(key, json): (&String, &Value)| {
        read(key, json).ok_or_else(|| format!("bad item {key}: {json}"))
    };
    file.iter().map(read).collect()
}

/// None for anything this version does not know, which the next save would drop.
fn read(key: &str, json: &Value) -> Option<(ItemId, Item)> {
    let modifiers = json["modifiers"].as_array()?.iter();
    let item = Item {
        name: json["name"].as_str()?.to_string(),
        price: json["price"].as_u64()?,
        sold: json["sold"].as_bool()?,
        modifiers: modifiers.map(Modifier::from_json).collect::<Option<_>>()?,
    };
    // The four above and no other.
    (json.as_object()?.len() == 4).then_some((ItemId(data_file::parse_id(key)?), item))
}

pub fn save(path: &Path, items: &Items) -> io::Result<()> {
    let json = items.iter().map(|(id, item)| {
        let Item {
            name,
            price,
            sold,
            modifiers,
        } = item;
        let modifiers: Vec<Value> = modifiers.iter().map(|m| m.to_json()).collect();
        let json = json!({ "name": name, "price": price, "sold": sold, "modifiers": modifiers });
        (id.0.to_string(), json)
    });
    // The first one makes the folder.
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
    data_file::save(path, &json.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Modifier::{EarnMore, EarnTimes};

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()))
    }

    #[test]
    fn items_survive_a_save_and_load_with_the_same_bytes() {
        let path = temp("items");
        assert_eq!(load(&path), Ok(Items::new()));
        let mut items = Items::new();
        let shoes = Item {
            name: "Обувки".to_string(),
            price: 50,
            sold: true,
            modifiers: vec![EarnMore(5), EarnTimes(1.15), EarnTimes(0.1 + 0.2)],
        };
        let first = add(&mut items, shoes.clone());
        // In the same millisecond too.
        let second = add(&mut items, Item::default());
        assert!(second > first);
        save(&path, &items).unwrap();
        assert_eq!(load(&path).as_ref(), Ok(&items));
        let text = std::fs::read_to_string(&path).unwrap();
        save(&path, &load(&path).unwrap()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let path = temp("broken-items");
        let item = |modifiers: &str, more: &str| {
            format!(
                r#"{{"7": {{"name": "A", "price": 5, "sold": true, "modifiers": [{modifiers}]{more}}}}}"#
            )
        };
        let write = |text: &str| {
            std::fs::write(&path, text).unwrap();
            load(&path)
        };
        assert!(write(&item(r#"{"type": "earn_times", "by": 2}"#, "")).is_ok());
        for broken in [
            "{",
            "[]",
            r#"{"7": {}}"#,
            r#"{"7": {"name": "A", "price": -5, "sold": true, "modifiers": []}}"#,
            &item("", "").replace("\"7\"", "\"07\""),
            &item("", r#", "colour": 3"#),
            &item(r#"{"type": "faster", "by": 2}"#, ""),
            &item(r#"{"type": "earn_more", "euros": 1.5}"#, ""),
            &item(r#"{"type": "earn_times", "by": 0}"#, ""),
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
        ] {
            assert_eq!(kind.with_value(bad), None, "{bad}");
        }
        for kind in Modifier::TYPES {
            assert_eq!(kind.initial(), kind);
            assert_eq!(kind.with_value(&kind.value()), Some(kind));
            assert_eq!(earnings(10, [(kind, 3)]), 10, "a new one has an effect");
        }
    }

    #[test]
    fn earnings_add_first_then_multiply_in_any_order() {
        assert_eq!(earnings(10, []), 10);
        assert_eq!(earnings(10, [(EarnMore(5), 1), (EarnTimes(1.5), 1)]), 23);
        assert_eq!(earnings(10, [(EarnTimes(1.5), 1), (EarnMore(5), 1)]), 23);
        assert_eq!(earnings(10, [(EarnMore(5), 2), (EarnTimes(2.0), 3)]), 160);
        assert_eq!(earnings(10, [(EarnTimes(0.01), 1)]), 0);

        let mut list = [1.1, 0.7, 1.3, 2.9, 0.3].map(|by| (EarnTimes(by), 1));
        let want = earnings(u64::MAX / 4, list);
        for _ in 0..list.len() {
            list.rotate_left(1);
            assert_eq!(earnings(u64::MAX / 4, list), want);
        }

        for huge in [(EarnMore(u64::MAX), 2), (EarnTimes(1e300), u64::MAX)] {
            assert_eq!(earnings(10, [huge]), u64::MAX);
        }
    }
}
