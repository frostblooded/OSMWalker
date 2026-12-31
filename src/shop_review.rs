//! The shop, order and sign pages of a smoke UI shot: a fixed player, items, shops, restaurants and
//! areas, so a shot never depends on or touches the user's own.

use macroquad::prelude::*;
use osm_walker::areas;
use osm_walker::conditions::{self, Condition};
use osm_walker::entity::{Entity, EntityId, Handle, Position, Sells, World};
use osm_walker::graph::StreetGraph;
use osm_walker::items::{self, Modifier};
use osm_walker::orders::{self, Orders, Stage};
use osm_walker::places::PlaceKind;
use osm_walker::player::{CartEntry, PLAYER};
use osm_walker::save::Save;
use osm_walker::walker::{Trip, Walker};
use osm_walker::world_fraction;

use crate::art;
use crate::face::Emotion;
use crate::shop_card::ShopCard;
use crate::side_panel::{Page, SidePanel};

/// Where he stands (latitude, longitude), in Strelbishte. It must be exactly on a street, or he spawns
/// anywhere near it.
const START: (f64, f64) = (42.6724338669399, 23.296380043029785);
const SHOPS: [(f64, f64); 2] = [(42.6694, 23.2923), (42.6700, 23.3034)];
/// In areas that are closed.
const CLOSED_SHOPS: [(f64, f64); 2] = [(42.67482, 23.32209), (42.66857, 23.28871)];
/// The first shop, which he goes to; the other and the restaurants have the next IDs.
const SHOP: EntityId = EntityId(100);
const RESTAURANTS: [(f64, f64); 2] = [(42.67196, 23.2994), (42.6763, 23.3007)];

pub const PAGES: [&str; 48] = [
    "shop",
    "shop_tip",
    "shop_minus_tip",
    "shop_empty",
    "shop_queued",
    "shop_walking",
    "shop_received",
    "shop_none",
    "shop_menu",
    "shop_bar",
    "shop_bar_poor",
    "shop_bar_tip",
    "shop_full",
    "shop_debug",
    "shop_slide",
    "shop_tab_tip",
    "shop_tab_down",
    "shop_faces",
    "shop_locked",
    "orders",
    "orders_hover",
    "orders_closed",
    "orders_shop",
    "orders_none",
    "orders_no_restaurant",
    "orders_tab_tip",
    "order_pickup",
    "order_waiting",
    "order_deliver",
    "order_card",
    "sign",
    "sign_hover",
    "sign_down",
    "sign_dear",
    "sign_shut",
    "sign_far",
    "sign_bought",
    "sign_z12",
    "sign_far_z12",
    "sign_far_z13",
    "sign_z12_buy",
    "sign_far_goals",
    "sign_dear_z13",
    "sign_z13",
    "sign_z14",
    "sign_z16",
    "sign_z17",
    "sign_on_bar",
];

/// What he does with an order, once the first ones have come.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    /// None have come.
    Waits,
    Chooses,
    Fetches,
    Cooks,
    Delivers,
}

impl Job {
    pub fn is_posed(self, orders: &Orders) -> bool {
        match orders.stage {
            Stage::Waiting { left } => self == Job::Waits && left > 0.0,
            Stage::Choosing { .. } => self == Job::Chooses,
            Stage::Fetching(_) => self == Job::Fetches,
            Stage::Cooking { .. } => self == Job::Cooks,
            Stage::Delivering(_) => self == Job::Delivers,
        }
    }

    /// Once the first orders are there, goes on to the page's own moment.
    pub fn pose(
        self,
        orders: &mut Orders,
        walker: &mut Walker,
        (graph, world): (&StreetGraph, &mut World),
    ) {
        let Stage::Choosing { offers, left } = &mut orders.stage else {
            return;
        };
        if let Some(left) = left {
            *left = 8.0;
        }
        let order = offers[0];
        if matches!(self, Job::Waits | Job::Chooses) {
            return;
        }
        orders.take(world, 0);
        let mut at_pickup = || {
            let mut there = Walker::new(orders::get(world, order).pickup);
            there.set_locks(graph, walker.locks.clone());
            there.set_shops(world, Trip::None);
            *walker = there;
        };
        match self {
            Job::Waits | Job::Chooses | Job::Fetches => {}
            Job::Cooks => {
                at_pickup();
                orders.stage = Stage::Cooking {
                    order,
                    left: 12.0,
                    of: 20.0,
                };
            }
            Job::Delivers => {
                at_pickup();
                orders.stage = Stage::Delivering(order);
            }
        }
    }
}

/// What a page shows.
pub struct Review {
    pub save: Save,
    /// The areas, the items, the shops, the restaurants and the player.
    pub world: World,
    pub zoom: f64,
    pub panel: SidePanel,
    pub card: ShopCard,
    /// The trip the shot waits for.
    pub trip: Trip,
    pub job: Job,
    /// He has just reached the shop.
    pub received: bool,
    pub mouse: Vec2,
    /// The area (an `AREAS` index) that the mouse is on instead, on the price if its sign opens.
    pub sign: Option<usize>,
    /// Its button is held down.
    pub held: bool,
}

impl Review {
    pub fn page(name: &str) -> Option<Review> {
        if !PAGES.contains(&name) {
            return None;
        }
        let mut goods = goods();
        let full = name == "shop_full";
        if full {
            let modifiers = vec![
                Modifier::EarnMore(1000),
                Modifier::EarnTimes(1.1),
                Modifier::WalkTimes(1.2),
            ];
            let name = "Waterproof jacket with a detachable hood";
            goods[0].1 = items::item(name, 12500, modifiers);
        }
        let mut save = Save {
            money: 175,
            position: Some(world_fraction(START.0, START.1)),
            cart: cart(
                &goods,
                if full {
                    [12, 1, 1, 0, 1, 1]
                } else {
                    [2, 0, 1, 0, 0, 1]
                },
            ),
            owned: [
                (EntityId(0), 1),
                (EntityId(1), if full { 1000 } else { 0 }),
                (EntityId(3), 1),
            ]
            .into(),
            ..Save::default()
        };
        let signs = name.starts_with("sign");
        let orders = name.starts_with("order");
        let received = name == "shop_received";
        if name == "shop_empty" || signs || (orders && name != "orders_shop") {
            save.cart.clear();
        }
        if full {
            save.money = 12345;
        }
        if name == "shop_bar_poor" {
            save.money = 0;
        }
        if signs {
            save.goals = 12;
            save.money = 240;
        }
        if name == "sign_bought" {
            save.bought_areas = [area(FOR_SALE)].into();
            save.money = 60;
        }
        let areas = if signs {
            signed_areas()
        } else {
            closed_areas(1)
        };
        let mut world = world(areas, goods, name);
        let player = vec![(PLAYER, save.player())];
        world.load(player).expect("nothing has his ID");
        if received {
            world.receive_cart(SHOP);
        }
        let job = match name {
            "orders" | "orders_hover" | "orders_closed" | "orders_shop" | "orders_tab_tip" => {
                Job::Chooses
            }
            "shop_queued" | "order_pickup" => Job::Fetches,
            "order_waiting" => Job::Cooks,
            "order_deliver" | "order_card" => Job::Delivers,
            _ => Job::Waits,
        };
        let left = if job == Job::Waits { 30.0 } else { 0.0 };
        save.order = orders::stage_json(&world, &Stage::Waiting { left });
        // With no order he sets off at once.
        let trip = match name {
            _ if world.cart().is_empty() => Trip::None,
            "shop_queued" | "shop_none" | "orders_shop" => Trip::Queued,
            _ => Trip::Going(SHOP),
        };
        let p = match name {
            _ if signs => 0.0,
            "shop_bar" | "shop_bar_poor" | "shop_bar_tip" | "shop_received" | "shop_tab_tip"
            | "shop_tab_down" | "shop_faces" | "shop_locked" | "orders_closed"
            | "orders_tab_tip" | "order_pickup" | "order_waiting" | "order_deliver" => 0.0,
            "shop_slide" => 0.5,
            _ => 1.0,
        };
        Some(Review {
            save,
            world,
            zoom: match name {
                "sign_z12" | "sign_far_z12" | "sign_z12_buy" => 12.0,
                "sign_z13" | "sign_far_z13" | "sign_far_goals" | "sign_dear_z13" => 13.0,
                "sign_z14" => 14.0,
                "sign_z16" => 16.0,
                "sign_z17" | "sign_on_bar" => 17.0,
                _ => crate::START_ZOOM,
            },
            panel: SidePanel::held_at(
                p,
                if orders && name != "orders_shop" {
                    Page::Orders
                } else {
                    Page::Shop
                },
            ),
            card: ShopCard::default(),
            trip,
            job,
            received,
            mouse: match name {
                // On the third order, at 800x600.
                "orders_hover" => vec2(600.0, 320.0),
                "orders_tab_tip" => vec2(778.0, 182.0),
                // On the first price he can't afford, at 800x600.
                "shop_tip" => vec2(750.0, 215.0),
                // On the first minus, at 800x600.
                "shop_minus_tip" => vec2(690.0, 88.0),
                // On the bar's menu button, at 800x600.
                "shop_bar_tip" => vec2(488.0, 36.0),
                "shop_tab_tip" | "shop_tab_down" => vec2(778.0, 126.0),
                // On their areas, whose own places for a sign are off the window.
                "sign_dear" => vec2(650.0, 400.0),
                "sign_z17" => vec2(240.0, 500.0),
                // Between the window's edge and the bar.
                "sign_on_bar" => vec2(250.0, 5.0),
                _ => crate::OFF_WINDOW,
            },
            sign: match name {
                "sign_hover" | "sign_down" | "sign_z13" | "sign_z12_buy" | "sign_z17"
                | "sign_on_bar" => Some(area(FOR_SALE)),
                "sign_dear" | "sign_dear_z13" => Some(area("Южен парк")),
                "sign_far" | "sign_far_z12" | "sign_far_z13" => Some(area(FAR)),
                "sign_far_goals" => Some(area("ж.к. Лозенец")),
                "sign_shut" => Some(area("ж.к. Иван Вазов")),
                _ => None,
            },
            held: matches!(name, "shop_tab_down" | "sign_down"),
        })
    }
}

/// He stands in this one.
const HIS: &str = "ж.к. Стрелбище";
/// The one that he can buy on the sign pages.
const FOR_SALE: &str = "ж.к. Гоце Делчев";
/// One that borders no open area until he has bought `FOR_SALE`.
const FAR: &str = "ж.к. Борово";

fn area(key: &str) -> usize {
    areas::index_of(key).expect("an area's key")
}

/// Closes every area but the one he stands in until he has reached `goals`.
fn closed_areas(goals: u64) -> World {
    let mut world = conditions::areas();
    for area in (0..areas::AREAS.len()).filter(|&at| at != area(HIS)) {
        world.set_conditions(area, vec![Condition::GoalsCompleted(goals)]);
    }
    world
}

/// Areas in every state a sign shows, to one with 12 goals and 240 €.
fn signed_areas() -> World {
    let mut world = closed_areas(25);
    for area in (0..areas::AREAS.len()).filter(|&at| at != area(HIS)) {
        world.set_price(area, 100);
    }
    // Goals (0 for no condition), price, multiplier.
    for (key, goals, price, multiplier) in [
        (HIS, 0, 0, 1.5),
        (FOR_SALE, 0, 180, 1.5),
        ("Южен парк", 0, 500, 1.0),
        ("ж.к. Белите брези", 15, 0, 1.0),
        ("ж.к. Иван Вазов", 40, 1200, 1.0),
        (FAR, 10, 100, 1.1),
        ("кв. Манастирски ливади", 30, 0, 1.0),
        ("кв. Кръстова вада", 20, 700, 1.0),
        ("ж.к. Лозенец", 40, 1200, 1.0),
        ("кв. Витоша", 100, 99999, 1.25),
        ("кв. Хладилника", 0, 120, 1.0),
    ] {
        let area = area(key);
        let condition = (goals > 0).then_some(Condition::GoalsCompleted(goals));
        world.set_conditions(area, condition.into_iter().collect());
        world.set_price(area, price);
        world.set_multiplier(area, multiplier);
    }
    world
}

/// Every face at every size the app draws it in, a size to a row.
pub fn draw_faces() {
    for (size, y) in [
        (18.0, 100.0),
        (24.0, 140.0),
        (26.0, 190.0),
        (35.0, 410.0),
        (52.0, 480.0),
    ] {
        for (emotion, x) in Emotion::ALL
            .into_iter()
            .zip((0..).map(|i| 60.0 + 90.0 * i as f32))
        {
            art::draw_face(emotion, Rect::new(x, y, size, size), 1.0);
        }
    }
}

/// So many of each of `goods`, for what they cost now.
fn cart(goods: &[(EntityId, Entity)], counts: [usize; 6]) -> Vec<CartEntry> {
    let entries = goods.iter().zip(counts).map(|((id, item), n)| {
        let entry = CartEntry {
            item: Handle::to(*id),
            paid: item.price(),
        };
        std::iter::repeat_n(entry, n)
    });
    entries.flatten().collect()
}

/// The areas in `world`, `goods`, two shops that sell all of them, and two restaurants, as page `name`
/// needs them.
fn world(mut world: World, goods: Vec<(EntityId, Entity)>, name: &str) -> World {
    let sells = Sells(goods.iter().map(|&(id, _)| Handle::to(id)).collect());
    let shops = if name == "shop_none" {
        CLOSED_SHOPS
    } else {
        SHOPS
    };
    let shops = shops.map(|(lat, lon)| {
        let shop = PlaceKind::Shop.new_entity().with(sells.clone());
        shop.with(Position(lat, lon))
    });
    let restaurants = RESTAURANTS.map(|(lat, lon)| {
        let restaurant = PlaceKind::Restaurant.new_entity();
        if name == "orders_no_restaurant" {
            restaurant
        } else {
            restaurant.with(Position(lat, lon))
        }
    });
    let ids = (SHOP.0..).map(EntityId);
    let places = ids.zip(shops.into_iter().chain(restaurants));
    let loaded = world.load(goods.into_iter().chain(places).collect());
    loaded.expect("no area has a low ID");
    world
}

fn goods() -> Vec<(EntityId, Entity)> {
    use Modifier::{EarnMore, EarnTimes, WalkTimes};
    [
        ("Walking shoes", 50, vec![WalkTimes(1.1)]),
        ("Thermos", 120, vec![EarnMore(10)]),
        ("Backpack", 300, vec![EarnTimes(1.2)]),
        ("Rain jacket", 480, vec![EarnMore(25), WalkTimes(1.15)]),
        ("Silver compass", 750, vec![EarnMore(50), EarnTimes(2.0)]),
        ("Umbrella", 40, vec![EarnMore(3)]),
    ]
    .into_iter()
    .zip(0..)
    .map(|((name, price, modifiers), id)| (EntityId(id), items::item(name, price, modifiers)))
    .collect()
}
