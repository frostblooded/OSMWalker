//! Where the shops are; what they sell is in `items`.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{data_file, world_fraction, world_lat_lon};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShopId(pub u64);

/// All shops, in the order they were made.
pub type Shops = BTreeMap<ShopId, Shop>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shop {
    /// Latitude and longitude, as in the file, so a save gives the same digits; None until it is
    /// placed on the map.
    pub position: Option<(f64, f64)>,
}

impl Shop {
    /// Places it at a world fraction, at most as far north or south as a file may have it.
    pub fn place(&mut self, world: (f64, f64)) {
        let (lat, lon) = world_lat_lon(world);
        self.position = Some((lat.clamp(-85.0, 85.0), lon.clamp(-180.0, 180.0)));
    }

    /// Its position as a world fraction.
    pub fn world(&self) -> Option<(f64, f64)> {
        self.position.map(|(lat, lon)| world_fraction(lat, lon))
    }
}

/// `OSM_WALKER_SHOPS` names another file, for tests and screenshots.
pub fn path() -> PathBuf {
    data_file::path("OSM_WALKER_SHOPS", "shops/properties.json")
}

/// Adds a shop that is not placed yet.
pub fn add(shops: &mut Shops) -> ShopId {
    let highest = shops.last_key_value().map(|(id, _)| id.0);
    let id = ShopId(data_file::new_id(highest));
    shops.insert(id, Shop::default());
    id
}

pub fn load(path: &Path) -> Result<Shops, String> {
    let file = data_file::load(path)?;
    let read = |(key, json): (&String, &Value)| {
        read(key, json).ok_or_else(|| format!("bad shop {key}: {json}"))
    };
    file.iter().map(read).collect()
}

/// None for anything this version does not know, which the next save would drop.
fn read(key: &str, json: &Value) -> Option<(ShopId, Shop)> {
    let mut shop = Shop::default();
    for (property, value) in json.as_object()? {
        match property.as_str() {
            "position" => shop.position = Some(data_file::parse_lat_lon(value)?),
            _ => return None,
        }
    }
    Some((ShopId(data_file::parse_id(key)?), shop))
}

pub fn save(path: &Path, shops: &Shops) -> io::Result<()> {
    let json = shops.iter().map(|(id, Shop { position })| {
        let json = position.map_or(json!({}), |(lat, lon)| json!({ "position": [lat, lon] }));
        (id.0.to_string(), json)
    });
    // The first one makes the folder.
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
    data_file::save(path, &json.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()))
    }

    #[test]
    fn shops_survive_a_save_and_load_with_the_same_bytes() {
        let folder = temp("shops-folder");
        let path = folder.join("properties.json");
        assert_eq!(load(&path), Ok(Shops::new()));
        let mut shops = Shops::new();
        let placed = add(&mut shops);
        let new = add(&mut shops);
        assert!(new > placed);
        let world = world_fraction(42.6977, 23.3219);
        shops.get_mut(&placed).unwrap().place(world);
        // Digits that a reader without exact rounding gets wrong.
        for i in 0..200 {
            let id = add(&mut shops);
            let at = (world.0 + i as f64 * 1.234_567e-7, world.1);
            shops.get_mut(&id).unwrap().place(at);
        }
        save(&path, &shops).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, shops);
        assert_eq!(loaded[&new].world(), None);
        let got = loaded[&placed].world().unwrap();
        assert!((got.0 - world.0).hypot(got.1 - world.1) < 1e-12);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_shop_placed_at_the_edge_of_the_map_loads_again() {
        let path = temp("edge-shops");
        let mut shops = Shops::new();
        for world in [(0.0, 0.0), (1.0, 1.0)] {
            let id = add(&mut shops);
            shops.get_mut(&id).unwrap().place(world);
        }
        save(&path, &shops).unwrap();
        assert_eq!(load(&path), Ok(shops));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let path = temp("broken-shops");
        for broken in [
            "{",
            r#"{"x": {}}"#,
            r#"{"7": []}"#,
            r#"{"7": {"name": "A"}}"#,
            r#"{"7": {"position": null}}"#,
            r#"{"7": {"position": [42.7]}}"#,
            r#"{"7": {"position": [95, 23.3]}}"#,
        ] {
            std::fs::write(&path, broken).unwrap();
            assert!(load(&path).is_err(), "{broken}");
        }
        std::fs::remove_file(&path).unwrap();
    }
}
