//! The shops and the restaurants: entities with a `Position` once they are placed on the map. A shop
//! `Sells` items; what is ordered at a restaurant, which `GivesOrders`, is made up in `orders`.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::data_file;
use crate::entity::{Entity, EntityId, GivesOrders, Handle, Position, Sells, World};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Shop,
    Restaurant,
}

impl PlaceKind {
    pub const ALL: [PlaceKind; 2] = [PlaceKind::Shop, PlaceKind::Restaurant];

    /// All of them, placed or not, in the order they were made.
    pub fn all(self, world: &World) -> impl Iterator<Item = (EntityId, &Entity)> + Clone {
        let (shops, restaurants) = (world.having::<Sells>(), world.having::<GivesOrders>());
        let shops = shops.filter(move |_| self == PlaceKind::Shop);
        shops.chain(restaurants.filter(move |_| self == PlaceKind::Restaurant))
    }

    /// Those that are placed, as world fractions.
    pub fn placed(self, world: &World) -> impl Iterator<Item = (EntityId, (f64, f64))> {
        let all = self.all(world);
        all.filter_map(|(id, place)| Some((id, place.world()?)))
    }

    /// One that is not placed yet; a shop that sells nothing.
    pub fn new_entity(self) -> Entity {
        match self {
            PlaceKind::Shop => Entity::default().with(Sells::default()),
            PlaceKind::Restaurant => Entity::default().with(GivesOrders),
        }
    }

    /// `OSM_WALKER_SHOPS` and `OSM_WALKER_RESTAURANTS` name other files, for tests and screenshots.
    pub fn path(self) -> PathBuf {
        match self {
            PlaceKind::Shop => data_file::path("OSM_WALKER_SHOPS", "shops/properties.json"),
            PlaceKind::Restaurant => {
                data_file::path("OSM_WALKER_RESTAURANTS", "restaurants/properties.json")
            }
        }
    }
}

/// The placed shops that sell any of `items`.
pub fn sellers(world: &World, items: &[Handle]) -> BTreeSet<EntityId> {
    let shops = PlaceKind::Shop.all(world);
    let shops = shops.filter(|(_, shop)| shop.world().is_some());
    let sells = |shop: &Entity| shop.sells().iter().any(|item| items.contains(item));
    shops
        .filter(|(_, shop)| sells(shop))
        .map(|(id, _)| id)
        .collect()
}

/// Adds those of the file to `world`, or none when it is broken.
pub fn load(kind: PlaceKind, path: &Path, world: &mut World) -> Result<(), String> {
    let file = data_file::load(path)?;
    let read = |(key, json): (&String, &Value)| {
        read(kind, key, json).ok_or_else(|| format!("bad place {key}: {json}"))
    };
    world.load(file.iter().map(read).collect::<Result<_, _>>()?)
}

/// None for anything this version does not know, which the next save would drop. An item that does
/// not exist is fine: its handle is only not loaded.
fn read(kind: PlaceKind, key: &str, json: &Value) -> Option<(EntityId, Entity)> {
    let mut place = kind.new_entity();
    for (property, value) in json.as_object()? {
        match property.as_str() {
            "position" => {
                let (lat, lon) = data_file::parse_lat_lon(value)?;
                place.set(Position(lat, lon));
            }
            "sells" if kind == PlaceKind::Shop => {
                let ids = value.as_array()?.iter();
                let ids: Vec<u64> = ids
                    .map(|id| data_file::parse_id(&id.as_u64()?.to_string()))
                    .collect::<Option<_>>()?;
                if ids.iter().collect::<BTreeSet<_>>().len() < ids.len() {
                    return None;
                }
                let items = ids.into_iter().map(|id| Handle::to(EntityId(id)));
                place.set(Sells(items.collect()));
            }
            _ => return None,
        }
    }
    Some((EntityId(data_file::parse_id(key)?), place))
}

pub fn save(kind: PlaceKind, path: &Path, world: &World) -> io::Result<()> {
    let json = kind.all(world).map(|(id, place)| {
        let mut json = json!({});
        if let Some(Position(lat, lon)) = place.get() {
            json["position"] = json!([lat, lon]);
        }
        if !place.sells().is_empty() {
            json["sells"] = place.sells().iter().map(|item| item.id().0).collect();
        }
        (id.0.to_string(), json)
    });
    data_file::save(path, &json.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_fraction;
    use PlaceKind::{Restaurant, Shop};

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()))
    }

    fn loaded(kind: PlaceKind, path: &Path) -> Result<World, String> {
        let mut world = World::default();
        load(kind, path, &mut world).map(|()| world)
    }

    #[test]
    fn shops_survive_a_save_and_load_with_the_same_bytes() {
        let folder = temp("shops-folder");
        let path = folder.join("properties.json");
        assert_eq!(loaded(Shop, &path), Ok(World::default()));
        let mut world = World::default();
        let at = world_fraction(42.6977, 23.3219);
        // Neither item is loaded; the order is kept.
        let sells = [7, 3].map(|id| Handle::to(EntityId(id)));
        let placed = Shop.new_entity().with(Position::at(at));
        let placed = world.spawn(placed.with(Sells(sells.into())));
        let new = world.spawn(Shop.new_entity());
        // Digits that a reader without exact rounding gets wrong.
        for i in 0..200 {
            let at = (at.0 + i as f64 * 1.234_567e-7, at.1);
            world.spawn(Shop.new_entity().with(Position::at(at)));
        }
        save(Shop, &path, &world).unwrap();
        let back = loaded(Shop, &path).unwrap();
        assert_eq!(back, world);
        assert_eq!(back.get(new).unwrap().world(), None);
        let got = back.get(placed).unwrap().world().unwrap();
        assert!((got.0 - at.0).hypot(got.1 - at.1) < 1e-12);
        // Each kind has its own file.
        world.spawn(Restaurant.new_entity());
        save(Shop, &path, &world).unwrap();
        assert_eq!(loaded(Shop, &path), Ok(back));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_shop_placed_at_the_edge_of_the_map_loads_again() {
        let path = temp("edge-shops");
        let mut world = World::default();
        for at in [(0.0, 0.0), (1.0, 1.0)] {
            world.spawn(Shop.new_entity().with(Position::at(at)));
        }
        save(Shop, &path, &world).unwrap();
        assert_eq!(loaded(Shop, &path), Ok(world));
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
            r#"{"7": {"sells": ["1"]}}"#,
            r#"{"7": {"sells": [9007199254740992]}}"#,
            r#"{"7": {"sells": [1, 1]}}"#,
        ] {
            std::fs::write(&path, broken).unwrap();
            assert!(loaded(Shop, &path).is_err(), "{broken}");
        }
        std::fs::write(&path, r#"{"7": {"sells": [1]}}"#).unwrap();
        assert!(loaded(Shop, &path).is_ok() && loaded(Restaurant, &path).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn only_a_placed_shop_with_one_of_the_items_is_a_seller() {
        let mut world = World::default();
        let [a, b, c] = [1, 2, 3].map(|id| Handle::to(EntityId(id)));
        let mut shop = |sells: &[Handle], placed: bool| {
            let shop = Shop.new_entity().with(Sells(sells.into()));
            world.spawn(if placed {
                shop.with(Position(42.7, 23.3))
            } else {
                shop
            })
        };
        let (first, second, _) = (shop(&[a, b], true), shop(&[c], true), shop(&[a], false));
        assert_eq!(sellers(&world, &[b]), [first].into());
        assert_eq!(sellers(&world, &[a, c]), [first, second].into());
        assert_eq!(sellers(&world, &[]), BTreeSet::new());
    }
}
