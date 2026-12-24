//! Loads the label font and POI icons, and draws the labels `osm_walker::labels::Placement` shows.

use std::collections::HashMap;

use macroquad::prelude::*;
use osm_walker::labels::{self, ICON_SIZE, LabelCandidate, Placed};
use osm_walker::style::{self, hex};

use crate::pixel;

pub struct Icons {
    /// White glyphs tinted at draw time, with their category colour.
    pub textures: HashMap<&'static str, (Texture2D, Color)>,
}

impl Icons {
    pub fn load() -> Self {
        let mut textures = HashMap::new();

        for &(name, tint, png) in style::ICONS {
            let mut image = Image::from_file_with_format(png, Some(ImageFormat::Png)).unwrap();

            for pixel in image.get_image_data_mut() {
                *pixel = [255, 255, 255, pixel[3]];
            }

            let texture = Texture2D::from_image(&image);
            texture.set_filter(FilterMode::Linear);
            textures.insert(name, (texture, hex(tint)));
        }

        Icons { textures }
    }
}

/// Every font size labels and chrome use in Regular (chrome: 11 and 13).
const SIZES: [u16; 5] = [11, 12, 13, 15, 18];
/// The chrome's SemiBold sizes (Caption headings, Body, Title) and its Bold one (Title).
const SEMIBOLD_SIZES: [u16; 3] = [11, 13, 17];
const BOLD_SIZES: [u16; 1] = [17];

/// Font weights; chrome uses all three, map labels only Regular.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Weight {
    Regular,
    SemiBold,
    Bold,
}

/// The label font, loaded twice. `common` has Latin and Cyrillic glyphs rasterised and uploaded
/// before the first frame and never changes; texts with any other character use `rare`, which
/// caches glyphs as they come. macroquad re-uploads a font's whole atlas texture when it caches a
/// new glyph, which stalls that frame for 10 ms or more with the big atlas but costs little with the
/// small one. Same font file and sizes, so both draw alike. `semibold` and `bold` are the chrome's
/// weights, pre-rasterised the same way at the sizes chrome uses.
pub struct LabelFont {
    common: Font,
    rare: Font,
    semibold: Font,
    bold: Font,
}

impl LabelFont {
    /// Up front because macroquad drops text whose glyphs it first caches mid-frame, which would
    /// blank new labels for a frame (and in smoke screenshots).
    pub fn load() -> Self {
        let regular = || {
            load_ttf_font_from_bytes(include_bytes!("../assets/fonts/NotoSans-Regular.ttf"))
                .expect("bundled font")
        };
        let characters: Vec<char> = (' '..='\u{45f}')
            .chain(COMMON_EXTRA.chars())
            .filter(|&c| is_common(c))
            .collect();
        let prepared = |font: Font, sizes: &[u16]| {
            for &size in sizes {
                let pixels = pixel::glyph_size(size);
                font.populate_font_cache(&characters, pixels);
            }
            // Off screen: only makes macroquad upload the atlas now, not in the first frame.
            draw_text_ex(
                " ",
                -100.0,
                -100.0,
                TextParams {
                    font: Some(&font),
                    ..Default::default()
                },
            );
            font
        };
        let bytes = |b: &[u8]| load_ttf_font_from_bytes(b).expect("bundled font");

        LabelFont {
            common: prepared(regular(), &SIZES),
            rare: regular(),
            semibold: prepared(
                bytes(include_bytes!("../assets/fonts/NotoSans-SemiBold.ttf")),
                &SEMIBOLD_SIZES,
            ),
            bold: prepared(
                bytes(include_bytes!("../assets/fonts/NotoSans-Bold.ttf")),
                &BOLD_SIZES,
            ),
        }
    }

    /// The font that measures and draws `text`.
    pub fn for_text(&self, text: &str) -> &Font {
        self.font(text, Weight::Regular)
    }

    /// The font that measures and draws `text` in `weight`.
    /// shortcut: no rare atlas per weight, so text with a rare character draws Regular; add one if it shows.
    pub fn font(&self, text: &str, weight: Weight) -> &Font {
        if !text.chars().all(is_common) {
            return &self.rare;
        }
        match weight {
            Weight::Regular => &self.common,
            Weight::SemiBold => &self.semibold,
            Weight::Bold => &self.bold,
        }
    }

    /// `text`'s width in pixels at `size` in `weight`.
    pub fn measure(&self, text: &str, size: u16, weight: Weight) -> f32 {
        measure_text(text, Some(self.font(text, weight)), size, 1.0).width
    }
}

const COMMON_EXTRA: &str = "„“”«»–—№·…©€";

pub fn is_common(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{400}'..='\u{45f}') || COMMON_EXTRA.contains(c)
}

/// Draws placed labels, their positions in pixels from a map corner that is at `offset` on screen.
pub fn draw_labels(
    labels: &[(&LabelCandidate, Placed)],
    offset: Vec2,
    font: &LabelFont,
    icons: &Icons,
) {
    for &(candidate, placed) in labels {
        match placed {
            Placed::Point {
                at,
                icon,
                dot,
                marker_box,
                text_centre,
                ..
            } => {
                match icon {
                    Some(name) => {
                        let (texture, tint) = &icons.textures[name];
                        let at = pixel::round_on_map(marker_box.point(), offset);
                        let size = pixel::round(ICON_SIZE);
                        draw_texture_ex(
                            texture,
                            at.x,
                            at.y,
                            *tint,
                            DrawTextureParams {
                                dest_size: Some(vec2(size, size)),
                                ..Default::default()
                            },
                        );
                    }
                    None if dot => {
                        let at = at + offset;
                        draw_circle(at.x, at.y, labels::DOT_SIZE / 2.0, candidate.color)
                    }
                    None => {}
                }

                if let Some(centre) = text_centre {
                    draw_halo_text(candidate, font, centre, offset, 0.0);
                }
            }
            Placed::Line { centre, angle, .. } => {
                draw_halo_text(candidate, font, centre, offset, angle)
            }
        }
    }
}

pub fn text_width(text: &str, font: &LabelFont, size: u16) -> f32 {
    measure_text(text, Some(font.for_text(text)), size, 1.0).width
}

/// Draws text centred on `centre` (from the map corner at `offset`) at `angle`, with a white halo.
fn draw_halo_text(
    candidate: &LabelCandidate,
    font: &LabelFont,
    centre: Vec2,
    offset: Vec2,
    angle: f32,
) {
    let font = font.for_text(&candidate.text);
    let direction = vec2(angle.cos(), angle.sin());
    let normal = vec2(-direction.y, direction.x);
    // macroquad rotates around the start of the baseline.
    let from_corner =
        centre - direction * (candidate.width / 2.0) + normal * (candidate.size as f32 / 3.0);
    let (origin, halo) = if angle == 0.0 {
        (pixel::round_on_map(from_corner, offset), pixel::round(1.0))
    } else {
        (from_corner + offset, 1.0)
    };
    let params = |color| TextParams {
        font: Some(font),
        font_size: candidate.size,
        rotation: angle,
        color,
        ..Default::default()
    };

    for offset in [
        vec2(-1.0, -1.0),
        vec2(1.0, -1.0),
        vec2(-1.0, 1.0),
        vec2(1.0, 1.0),
    ] {
        let at = origin + offset * halo;
        draw_text_ex(&candidate.text, at.x, at.y, params(WHITE));
    }

    draw_text_ex(&candidate.text, origin.x, origin.y, params(candidate.color));
}

#[cfg(test)]
mod tests {
    use super::is_common;

    #[test]
    fn latin_and_cyrillic_are_common_other_scripts_are_not() {
        assert!("Sofia София „ул. №1“ – 2 · Node…".chars().all(is_common));
        // The score pill's unit.
        assert!(is_common('€'));
        assert!(!"Café".chars().all(is_common));
        assert!(!"Σ".chars().all(is_common));
        assert!(!"🖐".chars().all(is_common));
    }
}
