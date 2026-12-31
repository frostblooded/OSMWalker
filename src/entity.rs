//! The object model: a thing in the game is an entity with components. The `World` owns the entities
//! that are loaded, each under an ID of its own; everything else names one by a `Handle`, which never
//! keeps it alive and can tell whether it is loaded.

use std::collections::BTreeMap;
use std::marker::PhantomData;

use crate::cell::NodeId;
use crate::conditions::Condition;
use crate::data_file;
use crate::items::Modifier;
use crate::orders::Order;
use crate::player::CartEntry;
use crate::{world_fraction, world_lat_lon};

/// Unique among all entities, whatever they are, and never used again for another one, because data
/// files and saves name entities by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(pub u64);

/// What a `Handle` can point at: an entity, or one of its components.
pub trait Target {
    fn of(entity: &Entity) -> Option<&Self>;
}

/// One part of an entity, which has at most one of each type. Its ID is that of its entity together
/// with its type, which is what a `Handle` to it holds.
pub trait Component: Target + Sized {
    fn slot(entity: &mut Entity) -> &mut Option<Self>;
}

/// Declares the components an entity can have.
macro_rules! components {
    ($($field:ident: $component:ident,)*) => {
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Entity {
            $($field: Option<$component>,)*
        }

        $(
            impl Target for $component {
                fn of(entity: &Entity) -> Option<&Self> {
                    entity.$field.as_ref()
                }
            }

            impl Component for $component {
                fn slot(entity: &mut Entity) -> &mut Option<Self> {
                    &mut entity.$field
                }
            }
        )*
    };
}

components! {
    name: Name,
    price: Price,
    modifiers: Modifiers,
    position: Position,
    sells: Sells,
    gives_orders: GivesOrders,
    area: Area,
    conditions: Conditions,
    multiplier: Multiplier,
    children: Children,
    order: Order,
    client: Client,
    money: Money,
    cart: Cart,
    owned: Owned,
}

/// As the player sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Name(pub String);

/// Whole euros.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price(pub u64);

/// What it does for its owner, which makes it an item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modifiers(pub Vec<Modifier>);

/// Where it is on the map: latitude and longitude, as in the file, so a save gives the same digits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position(pub f64, pub f64);

/// The items it sells, each once, which makes it a shop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sells(pub Vec<Handle>);

/// Orders come from it, which makes it a restaurant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GivesOrders;

/// The index into `AREAS` of the map area it is, which has its shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area(pub usize);

/// What must be true for an area to open, besides its `Price`.
#[derive(Clone, Debug, PartialEq)]
pub struct Conditions(pub Vec<Condition>);

/// The euros for each order to a client in an area times this: finite and above 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Multiplier(pub f64);

/// The areas merged into this one: with it they are one area everywhere, with all that is set for
/// it. They have no children themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct Children(pub Vec<Handle<Area>>);

/// The node where he gets his order, which makes him a client.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Client(pub NodeId);

/// The euros he can spend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Money(pub u64);

/// What he has paid for and still has to get at a shop, in the order he added it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cart(pub Vec<CartEntry>);

/// How many he has of each item. One that no longer exists stays, without any effect.
#[derive(Clone, Debug, PartialEq)]
pub struct Owned(pub BTreeMap<EntityId, u64>);

impl Position {
    /// At a world fraction, at most as far north or south as a file may have it.
    pub fn at(world: (f64, f64)) -> Self {
        let (lat, lon) = world_lat_lon(world);
        Position(lat.clamp(-85.0, 85.0), lon.clamp(-180.0, 180.0))
    }

    /// As a world fraction.
    pub fn world(self) -> (f64, f64) {
        world_fraction(self.0, self.1)
    }
}

impl Target for Entity {
    fn of(entity: &Entity) -> Option<&Self> {
        Some(entity)
    }
}

impl Entity {
    pub fn get<C: Component>(&self) -> Option<&C> {
        C::of(self)
    }

    /// Gives it the component, in place of the one of that type it had.
    pub fn set<C: Component>(&mut self, component: C) {
        *C::slot(self) = Some(component);
    }

    /// Sets the component, or takes it away when it is None.
    pub fn put<C: Component>(&mut self, component: Option<C>) {
        *C::slot(self) = component;
    }

    pub fn with<C: Component>(mut self, component: C) -> Self {
        self.set(component);
        self
    }

    /// Empty without one.
    pub fn name(&self) -> &str {
        self.name.as_ref().map_or("", |name| &name.0)
    }

    /// 0 without one.
    pub fn price(&self) -> u64 {
        self.price.map_or(0, |price| price.0)
    }

    pub fn modifiers(&self) -> &[Modifier] {
        self.modifiers.as_ref().map_or(&[], |all| &all.0)
    }

    pub fn sells(&self) -> &[Handle] {
        self.sells.as_ref().map_or(&[], |all| &all.0)
    }

    pub fn conditions(&self) -> &[Condition] {
        self.conditions.as_ref().map_or(&[], |all| &all.0)
    }

    /// 1 without one.
    pub fn multiplier(&self) -> f64 {
        self.multiplier.map_or(1.0, |by| by.0)
    }

    pub fn children(&self) -> &[Handle<Area>] {
        self.children.as_ref().map_or(&[], |all| &all.0)
    }

    /// Where it is, as a world fraction; None until it is placed on the map.
    pub fn world(&self) -> Option<(f64, f64)> {
        self.position.map(Position::world)
    }
}

/// A weak pointer to an entity or to a component of one: only its ID, so it can be copied, saved and
/// kept when what it points at is gone.
pub struct Handle<T = Entity> {
    id: EntityId,
    target: PhantomData<fn() -> T>,
}

impl<T> Handle<T> {
    pub fn to(id: EntityId) -> Self {
        Handle {
            id,
            target: PhantomData,
        }
    }

    /// Of the entity, also for a handle to a component.
    pub fn id(self) -> EntityId {
        self.id
    }

    /// To a component of the same entity.
    pub fn of<C: Component>(self) -> Handle<C> {
        Handle::to(self.id)
    }
}

impl<T: Target> Handle<T> {
    /// None while it is not loaded.
    pub fn get(self, world: &World) -> Option<&T> {
        T::of(world.0.get(&self.id)?)
    }

    pub fn is_loaded(self, world: &World) -> bool {
        self.get(world).is_some()
    }
}

// A derive would ask the same of `T`.
impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Handle<T> {}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T> std::fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Handle({})", self.id.0)
    }
}

/// The loaded entities, in the order they were made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct World(BTreeMap<EntityId, Entity>);

impl World {
    /// Adds an entity under an ID of its own.
    pub fn spawn(&mut self, entity: Entity) -> EntityId {
        let highest = self.0.last_key_value().map(|(id, _)| id.0);
        let id = EntityId(data_file::new_id(highest));
        self.0.insert(id, entity);
        id
    }

    /// Adds entities under the IDs they have. An error, with nothing added, when an ID is taken.
    pub fn load(&mut self, entities: Vec<(EntityId, Entity)>) -> Result<(), String> {
        if let Some((id, _)) = entities.iter().find(|(id, _)| self.0.contains_key(id)) {
            return Err(format!("the ID {} is taken by something else", id.0));
        }
        self.0.extend(entities);
        Ok(())
    }

    /// Handles to it stay, and are not loaded any more.
    pub fn remove(&mut self, id: EntityId) {
        self.0.remove(&id);
    }

    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        self.0.get(&id)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        self.0.get_mut(&id)
    }

    /// Every entity that has this component.
    pub fn having<C: Component>(&self) -> impl Iterator<Item = (EntityId, &Entity)> + Clone {
        let all = self.0.iter().map(|(&id, entity)| (id, entity));
        all.filter(|(_, entity)| entity.get::<C>().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_tells_whether_its_target_is_loaded() {
        let mut world = World::default();
        let id = world.spawn(Entity::default().with(Price(5)));
        let entity: Handle = Handle::to(id);
        let (price, name) = (entity.of::<Price>(), entity.of::<Name>());
        assert_eq!(price.get(&world), Some(&Price(5)));
        assert_eq!(price.id(), id);
        assert!(entity.is_loaded(&world) && !name.is_loaded(&world));
        world.get_mut(id).unwrap().set(Name("Map".to_string()));
        assert!(name.is_loaded(&world));

        let removed = world.get(id).unwrap().clone();
        world.remove(id);
        assert!(!entity.is_loaded(&world) && !price.is_loaded(&world));
        world.load(vec![(id, removed)]).unwrap();
        assert_eq!(price.get(&world), Some(&Price(5)), "it is back");
    }

    #[test]
    fn no_two_entities_share_an_id() {
        let mut world = World::default();
        let first = world.spawn(Entity::default().with(GivesOrders));
        // In the same millisecond too.
        let second = world.spawn(Entity::default().with(Sells::default()));
        assert!(second > first);
        let before = world.clone();
        let more = vec![
            (EntityId(1), Entity::default()),
            (first, Entity::default().with(Price(1))),
        ];
        assert!(world.load(more).is_err());
        assert_eq!(world, before);
        let shops: Vec<_> = world.having::<Sells>().map(|(id, _)| id).collect();
        assert_eq!(shops, [second]);
    }
}
