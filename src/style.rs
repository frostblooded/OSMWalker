//! OSM Carto colours and widths (landcover.mss, roads.mss, amenity-points.mss) for OpenMapTiles features.

use crate::Feature;
use macroquad::prelude::Color;

pub fn hex(rgb: u32) -> Color {
    Color::from_rgba((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
}

pub const BACKGROUND: u32 = 0xf2efe9;
pub const WATER: u32 = 0xaad3df;

/// Debug street graph overlay: saturated colours Carto never uses, per edge level and for incomplete nodes.
pub const GRAPH_GROUND: u32 = 0xff00ff;
pub const GRAPH_BRIDGE: u32 = 0x00b0ff;
pub const GRAPH_TUNNEL: u32 = 0x00d000;
pub const GRAPH_INCOMPLETE: u32 = 0xff0000;
/// Debug tile overlay, per z14 cell state: merged into the graph, loading, failed, not requested.
pub const TILE_IN_GRAPH: u32 = 0x00c040;
pub const TILE_LOADING: u32 = 0xffb000;
pub const TILE_FAILED: u32 = 0xff0000;
pub const TILE_NOT_REQUESTED: u32 = 0x6080a0;
/// The graph overlay's colour for an edge or node at `level`.
pub fn level_rgb(level: i64) -> u32 {
    match level {
        ..=-1 => GRAPH_TUNNEL,
        0 => GRAPH_GROUND,
        1.. => GRAPH_BRIDGE,
    }
}

/// Closed areas: how far their colours go towards their own gray, then what white becomes. Any
/// darker, and the small labels there drop under 3:1.
pub const LOCKED_GRAY: f32 = 0.85;
pub const LOCKED_WHITE: u32 = 0x8f98a4;
/// How much red, green and blue count in a colour's gray.
pub const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// `color` as it looks in a closed area. `locked.rs` does the same to the map.
pub fn muted(color: Color) -> Color {
    let gray = LUMA[0] * color.r + LUMA[1] * color.g + LUMA[2] * color.b;
    let white = hex(LOCKED_WHITE);
    let mix = |c: f32, white: f32| (c + (gray - c) * LOCKED_GRAY) * white;
    Color::new(
        mix(color.r, white.r),
        mix(color.g, white.g),
        mix(color.b, white.b),
        color.a,
    )
}

/// Hex colour with `alpha` (0..1).
pub const fn rgba(rgb: u32, alpha: f32) -> Color {
    Color::new(
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
        alpha,
    )
}

// Chrome tokens from docs/design-system.md; chrome writes no other colour.
pub const SURFACE: u32 = 0xffffff;
pub const TEXT: u32 = 0x1f2933;
pub const TEXT_MUTED: u32 = 0x44505c;
/// Captions, section headings, units (4.5:1 on white).
pub const TEXT_SUBTLE: u32 = 0x5f6b77;
pub const HAIRLINE: u32 = 0xe4e7eb;
pub const CONTROL_BORDER: u32 = 0xcfd5dc;
/// Switch track when off (3:1 on white).
pub const SWITCH_OFF: u32 = 0x8a96a3;
pub const TRACK: u32 = 0xeef1f4;
/// Walk route, edge goal marker wedge, the player's halo, switch on, primary button, progress fill,
/// the shop's awning.
pub const ACCENT: u32 = 0x1a73e8;
pub const ACCENT_STRONG: u32 = 0x0b57d0;
/// Armed button fill (waiting for a map click), icon toggles that are on, the bar on arrival.
pub const ACCENT_TINT: u32 = 0xe8f0fe;
/// Lower edge of cards and of the selected segment, the side panel's left edge.
pub const EDGE: u32 = 0xb6c2cf;
/// Border and lower edge of white buttons (3:1 on white).
pub const CONTROL_EDGE: u32 = 0x7f8b98;
/// Lower edge of blue buttons.
pub const ACCENT_EDGE: u32 = 0x0b47a8;
/// The awning of the orders page, and its lower edge.
pub const FOOD: u32 = 0xe2503c;
pub const FOOD_EDGE: u32 = 0xb93625;
/// Border and lower edge of an icon toggle that is on, lower edge of the bar on arrival.
pub const TINT_EDGE: u32 = 0x9dbdf0;
/// Fill of a button that does nothing.
pub const DISABLED: u32 = 0xe6ebf0;
/// The way to the goal in the bar: its track at rest and on arrival.
pub const BAR_TRACK: u32 = 0xdde3ea;
pub const BAR_TRACK_TINT: u32 = 0xc4d8f7;
/// Behind item pictures; behind the picture of one he can't pay for; the shadow of the showcase's
/// stand.
pub const WALL: u32 = 0xdfeafb;
pub const WALL_GRAY: u32 = 0xe1e6ec;
pub const WALL_SHADE: u32 = 0xa8bfdf;
/// A shop row and its lower edge.
pub const ROW: u32 = 0xf3f6fa;
pub const ROW_EDGE: u32 = 0xd5dde6;
/// How much of a price he has, filled with `TEXT_SUBTLE`.
pub const SAVINGS_TRACK: u32 = 0xcdd5de;
/// Faked shadow layers, drawn at low alpha.
pub const SHADOW: u32 = 0x000000;
/// Dims the window behind the Esc menu, at `ui::SCRIM_ALPHA`.
pub const SCRIM: u32 = 0x000000;
/// Debug pathfind: the start and end markers, a complete route and a partial one.
pub const PATH_START: u32 = 0x2e7d32;
pub const PATH_END: u32 = 0xc62828;
pub const PATH_ROUTE: u32 = 0x00796b;
pub const PATH_PARTIAL: u32 = 0xef6c00;

/// The editor's area fills, so that no two neighbours match. No blue: that is selected.
pub const AREA_COLORS: [u32; 6] = [0xe8590c, 0xf2b705, 0x2b9a3e, 0x00a3a3, 0x7048e8, 0xd6246e];

/// Fill colour of an area feature, `None` when Carto leaves it unfilled.
pub fn area_color(layer: &str, feature: &Feature) -> Option<Color> {
    match layer {
        "water" => return Some(hex(WATER)),
        "building" => return Some(hex(0xd9d0c9)),
        _ => {}
    }

    let by_kind = |kind: &str| -> Option<u32> {
        Some(match kind {
            "water" => WATER,
            "residential" => 0xe0dfdf,
            "commercial" => 0xf2dad9,
            "retail" => 0xffd6d1,
            "industrial" | "railway" => 0xebdbe8,
            "garages" => 0xdfddce,
            "park" => 0xc8facc,
            "grass" | "garden" | "meadow" | "village_green" => 0xcdebb0,
            "recreation_ground" | "playground" | "sports_centre" | "stadium" => 0xdffce2,
            "pitch" => 0xaae0cb,
            "cemetery" => 0xaacbaf,
            "wood" | "forest" => 0xadd19e,
            "scrub" => 0xc8d7ab,
            "heath" => 0xd6d99f,
            "farmland" => 0xeef0d5,
            "farmyard" => 0xf5dcba,
            "orchard" => 0xaedfa3,
            "allotments" => 0xc9e1bf,
            "construction" | "brownfield" => 0xc7c7b4,
            "quarry" => 0xc5c3c3,
            "sand" | "beach" => 0xfff1ba,
            "rock" => 0xeee5dc,
            "ice" => 0xddecec,
            "school" | "university" | "college" | "kindergarten" | "hospital" => 0xffffe5,
            "parking" => 0xeeeeee,
            _ => return None,
        })
    };

    by_kind(&feature.subclass)
        .or_else(|| by_kind(&feature.class))
        .map(hex)
}

/// Road classes 0..RAIL in drawing order; `RAIL` lines are drawn after the road fills of their layer.
pub const RAIL: usize = 9;

/// Index into `N_CLASSES` of a `transportation` line, `None` for what the map does not draw.
pub fn road_class(feature: &Feature) -> Option<usize> {
    // shortcut: roads under construction are skipped; draw them dashed if they are missed.
    Some(match feature.class.as_str() {
        "path" if feature.subclass == "pedestrian" => 3,
        "path" => 0,
        "track" => 1,
        "service" | "busway" => 2,
        "minor" => 3,
        "tertiary" => 4,
        "secondary" => 5,
        "primary" => 6,
        "trunk" => 7,
        "motorway" => 8,
        "rail" | "transit" => RAIL,
        _ => return None,
    })
}

pub struct RoadStyle {
    pub fill: Color,
    pub casing: Option<Color>,
    /// Dash and gap lengths as multiples of the line width.
    pub dash: Option<(f32, f32)>,
    pub width: f32,
    pub casing_width: f32,
}

/// Fill widths in pixels at zooms 12..=19; 0 hides the line.
const MOTORWAY_WIDTHS: [f32; 8] = [3.0, 6.0, 7.5, 10.0, 11.0, 18.0, 21.0, 27.0];
const PRIMARY_WIDTHS: [f32; 8] = [2.5, 6.0, 7.5, 10.0, 11.0, 18.0, 21.0, 27.0];
const SECONDARY_WIDTHS: [f32; 8] = [2.0, 5.0, 7.0, 9.0, 11.0, 18.0, 21.0, 27.0];
const TERTIARY_WIDTHS: [f32; 8] = [1.5, 4.0, 6.0, 8.0, 10.0, 16.0, 20.0, 26.0];
const MINOR_WIDTHS: [f32; 8] = [1.0, 2.5, 4.0, 6.0, 9.0, 14.0, 18.0, 24.0];
const SERVICE_WIDTHS: [f32; 8] = [0.0, 0.0, 2.0, 3.0, 5.0, 7.0, 9.0, 12.0];
const TRACK_WIDTHS: [f32; 8] = [0.0, 1.0, 1.2, 1.5, 2.0, 2.0, 2.5, 3.0];
const PATH_WIDTHS: [f32; 8] = [0.0, 0.0, 1.0, 1.0, 1.2, 1.5, 1.8, 2.0];
pub const RAIL_WIDTHS: [f32; 8] = [1.5, 2.0, 2.5, 3.0, 3.0, 4.0, 4.0, 4.0];

/// Width at a fractional zoom, interpolated between whole zooms and clamped to 12..=19.
pub fn width_at(widths: &[f32; 8], zoom: f64) -> f32 {
    let z = zoom.clamp(12.0, 19.0) - 12.0;
    let low = z.floor() as usize;
    let high = (low + 1).min(7);

    if widths[low] == 0.0 {
        return 0.0;
    }

    let t = (z - low as f64) as f32;

    widths[low] + (widths[high] - widths[low]) * t
}

/// How a road class draws at `zoom`; `None` when it is hidden there.
pub fn road_style(class: usize, feature: &Feature, zoom: f64) -> Option<RoadStyle> {
    let (min_zoom, widths, fill, casing) = match class {
        0 => (14.0, &PATH_WIDTHS, 0xfa8072, None),
        1 => (13.0, &TRACK_WIDTHS, 0x996600, None),
        2 => (14.0, &SERVICE_WIDTHS, 0xffffff, Some(0xbbbbbb)),
        3 if feature.subclass == "pedestrian" => (14.0, &MINOR_WIDTHS, 0xdddde8, Some(0x999999)),
        3 => (12.0, &MINOR_WIDTHS, 0xffffff, Some(0xbbbbbb)),
        4 => (10.0, &TERTIARY_WIDTHS, 0xffffff, Some(0x8f8f8f)),
        5 => (9.0, &SECONDARY_WIDTHS, 0xf7fabf, Some(0x707d05)),
        6 => (8.0, &PRIMARY_WIDTHS, 0xfcd6a4, Some(0xa06b00)),
        7 => (5.0, &MOTORWAY_WIDTHS, 0xf9b29c, Some(0xc84e2f)),
        8 => (5.0, &MOTORWAY_WIDTHS, 0xe892a2, Some(0xdc2a67)),
        _ => return None,
    };

    let width = width_at(widths, zoom);

    if zoom < min_zoom || width == 0.0 {
        return None;
    }

    let fill = match (class, feature.subclass.as_str()) {
        (0, "cycleway") => 0x0000ff,
        (0, "bridleway") => 0x008000,
        _ => fill,
    };

    let dash = match class {
        0 => Some((2.0, 2.0)),
        1 => Some((3.0, 2.0)),
        _ => None,
    };

    let casing_extra = match zoom {
        z if z < 14.0 => 0.5,
        z if z < 17.0 => 1.0,
        _ => 1.5,
    };

    Some(RoadStyle {
        fill: hex(fill),
        casing: casing.map(hex),
        dash,
        width,
        casing_width: width + 2.0 * casing_extra,
    })
}

/// POI icon file stem for a `poi` feature; OpenMapTiles subclasses mostly match Carto's tags.
pub fn poi_icon(feature: &Feature) -> Option<&'static str> {
    if feature.class == "place_of_worship" && feature.religion == "christian" {
        return Some("christian");
    }

    let known = |kind: &str| -> Option<&'static str> {
        let kind = match kind {
            "townhall" => "town_hall",
            "fitness_centre" => "fitness",
            other => other,
        };

        ICONS
            .iter()
            .map(|(name, _, _)| *name)
            .find(|name| *name == kind)
    };

    known(&feature.subclass).or_else(|| known(&feature.class))
}

/// Category colour of an icon from `ICONS`.
pub fn icon_tint(name: &str) -> Color {
    ICONS
        .iter()
        .find(|(icon, _, _)| *icon == name)
        .map_or(hex(AMENITY), |(_, tint, _)| hex(*tint))
}

macro_rules! icons {
    ($($name:ident: $tint:expr,)*) => {
        /// Icon file stem, Carto category colour and the bundled PNG (black glyph on transparent).
        pub const ICONS: &[(&str, u32, &[u8])] = &[$((
            stringify!($name),
            $tint,
            include_bytes!(concat!("../assets/icons/", stringify!($name), ".png")),
        ),)*];
    };
}

icons! {
    cafe: GASTRONOMY,
    restaurant: GASTRONOMY,
    fast_food: GASTRONOMY,
    bar: GASTRONOMY,
    pub: GASTRONOMY,
    ice_cream: GASTRONOMY,
    bank: AMENITY,
    atm: AMENITY,
    pharmacy: HEALTH,
    hospital: HEALTH,
    doctors: HEALTH,
    dentist: HEALTH,
    veterinary: HEALTH,
    parking: TRANSPORT,
    fuel: TRANSPORT,
    bicycle_parking: TRANSPORT,
    taxi: TRANSPORT,
    theatre: AMENITY,
    cinema: AMENITY,
    library: AMENITY,
    post_office: AMENITY,
    post_box: AMENITY,
    police: AMENITY,
    toilets: AMENITY,
    fountain: AMENITY,
    town_hall: AMENITY,
    place_of_worship: RELIGIOUS,
    charging_station: TRANSPORT,
    supermarket: SHOP,
    convenience: SHOP,
    bakery: SHOP,
    clothes: SHOP,
    hairdresser: SHOP,
    bus_stop: TRANSPORT,
    museum: AMENITY,
    hotel: TRANSPORT,
    hostel: TRANSPORT,
    artwork: AMENITY,
    viewpoint: AMENITY,
    playground: LEISURE,
    fitness: LEISURE,
    monument: AMENITY,
    memorial: AMENITY,
    christian: RELIGIOUS,
}

const GASTRONOMY: u32 = 0xc77400;
const SHOP: u32 = 0xac39ac;
const HEALTH: u32 = 0xbf0000;
const TRANSPORT: u32 = 0x0092da;
const AMENITY: u32 = 0x734a08;
const RELIGIOUS: u32 = 0x000000;
const LEISURE: u32 = 0x0e8517;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muted_colours_are_grayer_and_darker() {
        for (rgb, expected) in [
            (0xffffff, LOCKED_WHITE),
            (WATER, 0x6f7a85),
            (HEALTH, 0x231516),
        ] {
            let (muted, expected) = (muted(hex(rgb)), hex(expected));
            let off = (muted.to_vec() - expected.to_vec()).abs().max_element();
            assert!(off <= 0.5 / 255.0 + 1e-6, "{rgb:06x}: {muted:?}");
        }
    }
}
