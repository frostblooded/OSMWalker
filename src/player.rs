//! The player is an entity too: his money, his cart and what he owns are its components, and here is
//! what he does with them. `walker` moves him and knows where he is; `Locks` has the areas he opened.

use std::collections::{BTreeMap, BTreeSet};

use crate::conditions::Locks;
use crate::entity::{Cart, Component, Entity, EntityId, Handle, Money, Owned, World};
use crate::gameplay::PayRates;
use crate::items::{self, Modifier};
use crate::places;

/// Always the same, below the times that other entities have as IDs.
pub const PLAYER: EntityId = EntityId(1000);

/// One item he has paid for and gets at the shop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CartEntry {
    pub item: Handle,
    /// What he paid, and gets back if he removes it.
    pub paid: u64,
}

pub fn new(money: u64, cart: Vec<CartEntry>, owned: BTreeMap<EntityId, u64>) -> Entity {
    let player = Entity::default().with(Money(money)).with(Cart(cart));
    player.with(Owned(owned))
}

/// All that concerns the player. Before he is loaded he has nothing.
impl World {
    fn his<C: Component>(&self) -> Option<&C> {
        Handle::<C>::to(PLAYER).get(self)
    }

    fn his_mut<C: Component>(&mut self) -> &mut C {
        let player = self.get_mut(PLAYER).expect("the player is loaded");
        C::slot(player).as_mut().expect("he has it from the start")
    }

    pub fn money(&self) -> u64 {
        self.his::<Money>().map_or(0, |money| money.0)
    }

    /// In the order he added them; two of an item are two entries.
    pub fn cart(&self) -> &[CartEntry] {
        self.his::<Cart>().map_or(&[], |cart| &cart.0)
    }

    /// How many he has of each item.
    pub fn owned(&self) -> impl Iterator<Item = (EntityId, u64)> {
        let owned = self.his::<Owned>().into_iter().flat_map(|owned| &owned.0);
        owned.map(|(&id, &count)| (id, count))
    }

    fn add_money(&mut self, euros: u64) {
        let money: &mut Money = self.his_mut();
        money.0 = money.0.saturating_add(euros);
    }

    /// False, with nothing changed, when he has too little.
    fn spend(&mut self, euros: u64) -> bool {
        let left = self.money().checked_sub(euros);
        if let Some(left) = left {
            *self.his_mut() = Money(left);
        }
        left.is_some()
    }

    /// What an order of 1 km would earn him with one more of each of `extra`, before the multiplier
    /// of its area.
    pub fn earnings_with(&self, rates: PayRates, extra: impl IntoIterator<Item = EntityId>) -> u64 {
        self.earnings_in(rates, extra, 1000.0, 1.0)
    }

    /// What an order of `metres` pays him now, to a client in an area with this multiplier.
    pub fn earnings(&self, rates: PayRates, metres: f64, area_multiplier: f64) -> u64 {
        self.earnings_in(rates, [], metres, area_multiplier)
    }

    fn earnings_in(
        &self,
        rates: PayRates,
        extra: impl IntoIterator<Item = EntityId>,
        metres: f64,
        area_multiplier: f64,
    ) -> u64 {
        let modifiers = self.his_modifiers(extra);
        // One more factor, so the euros are rounded only once.
        let area = (Modifier::EarnTimes(area_multiplier), 1);
        let base = rates.base as f64 + rates.per_km as f64 * metres / 1000.0;
        items::earnings(base, modifiers.chain([area])).max(rates.min)
    }

    /// How many times his usual speed he walks with what he has.
    pub fn speed(&self) -> f64 {
        items::speed(self.his_modifiers([]))
    }

    /// Those of all he has and of one more of each of `extra`, with how many of each there are.
    fn his_modifiers(
        &self,
        extra: impl IntoIterator<Item = EntityId>,
    ) -> impl Iterator<Item = (Modifier, u64)> {
        let owned = self.owned().chain(extra.into_iter().map(|id| (id, 1)));
        let owned = owned.filter_map(|(id, count)| Some((self.get(id)?, count)));
        owned.flat_map(|(item, count)| item.modifiers().iter().map(move |&m| (m, count)))
    }

    /// Pays him for an order (`earnings`); returns how much.
    pub fn earn(&mut self, rates: PayRates, metres: f64, area_multiplier: f64) -> u64 {
        let earned = self.earnings(rates, metres, area_multiplier);
        self.add_money(earned);
        earned
    }

    /// Pays for one of `item` and puts it in the cart. False, with nothing changed, when no shop on
    /// the map sells it or it is too expensive.
    pub fn add_to_cart(&mut self, item: EntityId) -> bool {
        let item = Handle::to(item);
        let Some(paid) = items::find(self, item).map(|item| item.price()) else {
            return false;
        };
        if places::sellers(self, &[item]).is_empty() || !self.spend(paid) {
            return false;
        }
        self.his_mut::<Cart>().0.push(CartEntry { item, paid });
        true
    }

    /// The shops that sell something in the cart; None when it is empty.
    pub fn wanted_shops(&self) -> Option<BTreeSet<EntityId>> {
        let items: Vec<Handle> = self.cart().iter().map(|entry| entry.item).collect();
        (!items.is_empty()).then(|| places::sellers(self, &items))
    }

    /// Pays for top area `area`, which opens it. False, with nothing changed, when it is not for
    /// sale, already his or too expensive, when not all its conditions are met, or when it borders no
    /// open area.
    pub fn buy_area(&mut self, locks: &Locks, area: usize) -> bool {
        let Some(price) = locks.price(area) else {
            return false;
        };
        if !locks.conditions_met(area) || !locks.borders_open(area) || !self.spend(price) {
            return false;
        }
        locks.buy(area);
        true
    }

    /// Takes entry `index` out of the cart and gives back what he paid for it.
    pub fn remove_from_cart(&mut self, index: usize) {
        let entry = self.his_mut::<Cart>().0.remove(index);
        self.add_money(entry.paid);
    }

    /// At `shop`: what it sells of the cart is his. Returns how many he got.
    pub fn receive_cart(&mut self, shop: EntityId) -> usize {
        let sells = self.get(shop).map_or(&[][..], |shop| shop.sells());
        let (gets, rest): (Vec<_>, Vec<_>) = self
            .cart()
            .iter()
            .partition(|entry| sells.contains(&entry.item));
        *self.his_mut() = Cart(rest);
        let owned: &mut Owned = self.his_mut();
        for entry in &gets {
            let count = owned.0.entry(entry.item.id()).or_default();
            *count = count.saturating_add(1);
        }
        gets.len()
    }

    /// Once all is loaded: gives back what he paid for items in the cart that no shop sells any more.
    pub fn refund_unsold(&mut self) {
        let is_sold = |entry: &CartEntry| {
            items::find(self, entry.item).is_some()
                && !places::sellers(self, &[entry.item]).is_empty()
        };
        let (sold, unsold): (Vec<_>, Vec<_>) = self.cart().iter().partition(|e| is_sold(e));
        *self.his_mut() = Cart(sold);
        for entry in unsold {
            self.add_money(entry.paid);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::areas::NEIGHBOURS;
    use crate::conditions::{self, Condition};
    use crate::entity::{Modifiers, Position, Price, Sells};
    use crate::places::PlaceKind;

    const RATES: PayRates = PayRates {
        base: 5,
        per_km: 10,
        min: 1,
    };

    const SHOES: EntityId = EntityId(1);
    const MAP: EntityId = EntityId(2);
    const OLD: EntityId = EntityId(3);

    const SHOP: EntityId = EntityId(10);
    const FAR_SHOP: EntityId = EntityId(11);

    /// Shoes for 50 and a map for 20 at one shop, the shoes at another too; nobody sells the old item
    /// for 5. He has this much money.
    fn stock(money: u64) -> World {
        let item = |id, price, modifier| (id, items::item("x", price, vec![modifier]));
        let shop = |id, sells: &[EntityId]| {
            let sells = sells.iter().map(|&id| Handle::to(id)).collect();
            let shop = PlaceKind::Shop.new_entity().with(Position(42.7, 23.3));
            (id, shop.with(Sells(sells)))
        };
        let mut world = World::default();
        let all = vec![
            item(SHOES, 50, Modifier::EarnMore(5)),
            item(MAP, 20, Modifier::EarnTimes(1.5)),
            item(OLD, 5, Modifier::EarnMore(1)),
            shop(SHOP, &[SHOES, MAP]),
            shop(FAR_SHOP, &[SHOES]),
            (PLAYER, new(money, Vec::new(), BTreeMap::new())),
        ];
        world.load(all).unwrap();
        world
    }

    fn set_owned(world: &mut World, owned: &[(EntityId, u64)]) {
        *world.his_mut() = Owned(owned.iter().copied().collect());
    }

    fn owned(world: &World) -> Vec<(EntityId, u64)> {
        world.owned().collect()
    }

    #[test]
    fn an_order_earns_the_base_the_distance_and_what_his_items_add() {
        let mut world = stock(120);
        for (metres, euros) in [
            (1000.0, 15),
            (2000.0, 25),
            (549.0, 10),
            (551.0, 11),
            (3.0, 5),
        ] {
            assert_eq!(world.earnings(RATES, metres, 1.0), euros, "{metres} m");
        }
        let rates = PayRates {
            base: 0,
            per_km: 3,
            min: 4,
        };
        for (metres, euros) in [(3000.0, 9), (3.0, 4)] {
            assert_eq!(world.earnings(rates, metres, 1.0), euros);
        }
        assert_eq!((world.earn(RATES, 1000.0, 1.0), world.money()), (15, 135));
        // An owned item works after it is no longer sold, and one that is gone does nothing.
        set_owned(
            &mut world,
            &[(SHOES, 2), (MAP, 1), (OLD, 1), (EntityId(99), 7)],
        );
        assert_eq!(world.earnings_with(RATES, []), 39); // (5 + 10 + 2 * 5 + 1) * 1.5
        assert_eq!((world.earn(RATES, 1000.0, 1.0), world.money()), (39, 174));
        *world.his_mut() = Money(u64::MAX - 3);
        world.earn(RATES, 1000.0, 1.0);
        assert_eq!(world.money(), u64::MAX);
    }

    #[test]
    fn only_what_he_has_changes_his_speed() {
        let mut world = stock(120);
        let faster = Modifiers(vec![Modifier::WalkTimes(2.0)]);
        world.get_mut(SHOES).unwrap().set(faster);
        assert!(world.add_to_cart(SHOES));
        assert_eq!(world.speed(), 1.0, "still in the cart");
        world.receive_cart(SHOP);
        assert!((world.speed() - 2.0).abs() < 1e-9);
        set_owned(&mut world, &[(SHOES, 2), (MAP, 1), (EntityId(99), 7)]);
        assert!((world.speed() - 4.0).abs() < 1e-9);
    }

    #[test]
    fn an_areas_multiplier_comes_after_his_items_and_is_rounded_once() {
        let mut world = stock(120);
        assert_eq!((world.earn(RATES, 1000.0, 2.5), world.money()), (38, 158));
        assert_eq!(world.earn(RATES, 1000.0, 0.01), 1);
        set_owned(&mut world, &[(SHOES, 1), (MAP, 1)]);
        // (5 + 9 + 5) * 1.5 = 28.5; rounded before the area's 3 it would be 87.
        assert_eq!(world.earn(RATES, 900.0, 3.0), 86);
        assert_eq!(world.earnings_with(RATES, []), 30);
    }

    #[test]
    fn an_area_is_bought_once_when_its_conditions_are_met_and_he_can_pay() {
        let mut world = conditions::areas();
        world.set_conditions(0, vec![Condition::GoalsCompleted(1)]);
        world.set_price(0, 50);
        let mut locks = Locks::new(&world, 0, BTreeSet::new());
        let player = new(99, Vec::new(), BTreeMap::new());
        world.load(vec![(PLAYER, player)]).unwrap();
        let refused = |world: &mut World, area| {
            let (before, bought) = (world.clone(), locks.bought().clone());
            assert!(!world.buy_area(&locks, area));
            assert_eq!((&*world, &*locks.bought()), (&before, &bought));
        };
        refused(&mut world, 0);
        locks.goal_reached();
        *world.his_mut() = Money(49);
        refused(&mut world, 0);
        refused(&mut world, 1);
        *world.his_mut() = Money(99);
        assert!(locks.any_closed() && world.buy_area(&locks, 0));
        assert_eq!((world.money(), locks.any_closed()), (49, false));
        *world.his_mut() = Money(99);
        refused(&mut world, 0);

        // Nor when every area around it is closed.
        for &near in &NEIGHBOURS[0] {
            world.set_price(near, 999);
        }
        locks = Locks::new(&world, 1, BTreeSet::new());
        assert!(!world.buy_area(&locks, 0) && world.money() == 99);
    }

    #[test]
    fn the_cart_takes_the_money_and_gives_back_what_was_paid() {
        let mut world = stock(75);
        assert!(world.add_to_cart(SHOES) && world.add_to_cart(MAP));
        assert_eq!(world.money(), 5);
        for refused in [MAP, OLD, EntityId(99)] {
            assert!(!world.add_to_cart(refused), "{refused:?}");
        }
        assert_eq!((world.money(), world.cart().len()), (5, 2));

        // The price changed since.
        world.get_mut(SHOES).unwrap().set(Price(500));
        world.remove_from_cart(0);
        assert_eq!(world.money(), 55);
        world.remove_from_cart(0);
        assert_eq!((world.money(), world.cart().len()), (75, 0));

        world = stock(75);
        for _ in 0..3 {
            assert!(world.add_to_cart(MAP));
        }
        world.receive_cart(SHOP);
        assert!(world.cart().is_empty());
        assert_eq!((world.money(), owned(&world)), (15, vec![(MAP, 3)]));
    }

    #[test]
    fn a_shop_gives_him_only_what_it_sells() {
        let mut world = stock(200);
        assert_eq!(world.wanted_shops(), None);
        for item in [MAP, SHOES, SHOES] {
            assert!(world.add_to_cart(item));
        }
        assert_eq!(world.wanted_shops(), Some([SHOP, FAR_SHOP].into()));
        assert_eq!(world.receive_cart(EntityId(99)), 0, "a shop that is gone");
        assert_eq!(world.receive_cart(FAR_SHOP), 2);
        assert_eq!(owned(&world), [(SHOES, 2)]);
        assert_eq!(world.wanted_shops(), Some([SHOP].into()));
        assert_eq!(world.receive_cart(SHOP), 1);
        assert_eq!(world.wanted_shops(), None);
    }

    #[test]
    fn items_that_no_shop_sells_any_more_are_refunded_on_load() {
        let mut world = stock(120);
        for item in [SHOES, MAP, SHOES] {
            assert!(world.add_to_cart(item));
        }
        set_owned(&mut world, &[(SHOES, 1)]);
        world.remove(SHOP);
        world.refund_unsold();
        assert_eq!((world.money(), world.cart().len()), (20, 2), "the map");
        world.remove(SHOES);
        world.refund_unsold();
        assert_eq!((world.money(), world.cart().len()), (120, 0));
        assert_eq!(owned(&world), [(SHOES, 1)]);
    }
}
