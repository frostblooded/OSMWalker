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
/// The chrome's SemiBold sizes (Caption headings, Body, Title) and its Bold ones (Body, 15, Title, 20).
const SEMIBOLD_SIZES: [u16; 3] = [11, 13, 17];
const BOLD_SIZES: [u16; 4] = [13, 15, 17, 20];

/// Font weights; chrome uses all three, map labels only Regular.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    smooth: Smooth,
}

impl LabelFont {
    /// Up front because macroquad drops text whose glyphs it first caches mid-frame, which would
    /// blank new labels for a frame (and in smoke screenshots).
    pub fn load() -> Self {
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
            let params = TextParams {
                font: Some(&font),
                ..Default::default()
            };
            draw_text_ex(" ", -100.0, -100.0, params);
            font
        };
        let load = |bytes: &[u8]| load_ttf_font_from_bytes(bytes).expect("bundled font");
        let regular = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");
        let semibold = include_bytes!("../assets/fonts/NotoSans-SemiBold.ttf");
        let bold = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");

        LabelFont {
            common: prepared(load(regular), &SIZES),
            rare: load(regular),
            semibold: prepared(load(semibold), &SEMIBOLD_SIZES),
            bold: prepared(load(bold), &BOLD_SIZES),
            smooth: Smooth::new(
                &characters,
                [
                    (Weight::Regular, regular, &SIZES),
                    (Weight::SemiBold, semibold, &SEMIBOLD_SIZES),
                    (Weight::Bold, bold, &BOLD_SIZES),
                ],
            ),
        }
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

    /// Draws `text` from `at` on its baseline; on a layer (`pixel::begin_layer`) with `Smooth`.
    // shortcut: text with a rare character pulses a little while it moves; add it to `Smooth` if it shows.
    pub fn draw(
        &self,
        text: &str,
        at: Vec2,
        angle: f32,
        (size, weight): (u16, Weight),
        color: Color,
    ) {
        if pixel::layer().is_some() && self.smooth.draw(text, at, angle, (size, weight), color) {
            return;
        }
        let params = TextParams {
            font: Some(self.font(text, weight)),
            font_size: size,
            rotation: angle,
            color,
            ..Default::default()
        };
        draw_text_ex(text, at.x, at.y, params);
    }

    /// `measure` as a function, for the `ui` layouts.
    pub fn measurer(&self) -> impl Fn(&str, u16, Weight) -> f32 {
        |text, size, weight| self.measure(text, size, weight)
    }
}

/// A glyph in `Smooth`'s atlas.
struct Glyph {
    source: Rect,
    /// Its top left corner from where it starts on the baseline, and its advance, in atlas pixels.
    corner: Vec2,
    advance: f32,
}

/// The common characters for text that moves by parts of a pixel: `FINER` times as large and blurred
/// over one screen pixel, so they look the same wherever they lie between two pixels.
/// Its own atlas because macroquad's, once full, grows by a random number of doublings.
struct Smooth {
    atlas: Texture2D,
    glyphs: HashMap<(Weight, u16, char), Glyph>,
}

/// Odd, so that the blur stays centred.
const FINER: usize = 3;
const ATLAS_WIDTH: usize = 2048;

impl Smooth {
    fn new(characters: &[char], fonts: [(Weight, &[u8], &[u16]); 3]) -> Self {
        let mut glyphs = HashMap::new();
        // Coverage, row by row.
        let mut atlas: Vec<u8> = Vec::new();
        let (mut x, mut y, mut row_h) = (0, 0, 0);
        for (weight, bytes, sizes) in fonts {
            let font = fontdue::Font::from_bytes(bytes, Default::default()).expect("bundled font");
            for (&size, &c) in sizes
                .iter()
                .flat_map(|s| characters.iter().map(move |c| (s, c)))
            {
                let px = pixel::glyph_size(size) as usize * FINER;
                let (metrics, coverage) = font.rasterize(c, px as f32);
                let (w, h, coverage) = blurred(metrics.width, metrics.height, &coverage);
                if x + w > ATLAS_WIDTH {
                    (x, y, row_h) = (0, y + row_h, 0);
                }
                row_h = row_h.max(h);
                atlas.resize(atlas.len().max((y + h) * ATLAS_WIDTH), 0);
                for (i, row) in coverage.chunks(w).enumerate() {
                    let at = (y + i) * ATLAS_WIDTH + x;
                    atlas[at..at + w].copy_from_slice(row);
                }
                let border = (FINER - 1) as f32;
                let top = metrics.ymin as f32 + metrics.height as f32 + border;
                let glyph = Glyph {
                    source: Rect::new(x as f32, y as f32, w as f32, h as f32),
                    corner: vec2(metrics.xmin as f32 - border, -top),
                    advance: metrics.advance_width,
                };
                glyphs.insert((weight, size, c), glyph);
                x += w;
            }
        }
        let image = Image {
            width: ATLAS_WIDTH as u16,
            height: (atlas.len() / ATLAS_WIDTH) as u16,
            bytes: atlas.iter().flat_map(|&a| [255, 255, 255, a]).collect(),
        };
        let atlas = Texture2D::from_image(&image);
        atlas.set_filter(FilterMode::Linear);
        Smooth { atlas, glyphs }
    }

    /// False, with nothing drawn, when a character or the size is missing.
    fn draw(
        &self,
        text: &str,
        at: Vec2,
        angle: f32,
        (size, weight): (u16, Weight),
        color: Color,
    ) -> bool {
        let glyphs = text.chars().map(|c| self.glyphs.get(&(weight, size, c)));
        let Some(glyphs) = glyphs.collect::<Option<Vec<_>>>() else {
            return false;
        };
        let scale = 1.0 / (FINER as f32 * screen_dpi_scale());
        let mut x = 0.0;
        for glyph in glyphs {
            let corner = at + (glyph.corner + vec2(x, 0.0)) * scale;
            let params = DrawTextureParams {
                dest_size: Some(glyph.source.size() * scale),
                source: Some(glyph.source),
                rotation: angle,
                pivot: Some(at),
                ..Default::default()
            };
            draw_texture_ex(&self.atlas, corner.x, corner.y, color, params);
            x += glyph.advance;
        }
        true
    }
}

/// A glyph's `w` x `h` coverage averaged over `FINER` x `FINER` pixels, with the border that needs and an
/// empty pixel around it; its new width and height come first.
fn blurred(w: usize, h: usize, coverage: &[u8]) -> (usize, usize, Vec<u8>) {
    let border = FINER - 1;
    let (wide, high) = (w + 2 * border, h + 2 * border);
    let mut sums = vec![0u32; wide * high];
    for (i, &a) in coverage.iter().enumerate() {
        let (x, y) = (i % w + border - FINER / 2, i / w + border - FINER / 2);
        for row in y..y + FINER {
            for sum in &mut sums[row * wide + x..][..FINER] {
                *sum += a as u32;
            }
        }
    }
    let area = (FINER * FINER) as u32;
    let mean = sums.into_iter().map(|sum| (sum / area) as u8);
    (wide, high, mean.collect())
}

const COMMON_EXTRA: &str = "„“”«»–—№·…©€×";

pub fn is_common(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{400}'..='\u{45f}') || COMMON_EXTRA.contains(c)
}

/// Draws placed labels, their positions in pixels from a map corner that is at `offset` on screen.
/// A point label whose anchor on screen `is_closed` is muted as a whole, like the map under it.
pub fn draw_labels(
    labels: &[(&LabelCandidate, Placed)],
    offset: Vec2,
    font: &LabelFont,
    icons: &Icons,
    is_closed: impl Fn(Vec2) -> bool,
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
                let shade = if is_closed(at + offset) {
                    style::muted
                } else {
                    |color| color
                };
                match icon {
                    Some(name) => {
                        let (texture, tint) = &icons.textures[name];
                        let at = pixel::round_on_map(marker_box.point(), offset);
                        let params = DrawTextureParams {
                            dest_size: Some(Vec2::splat(pixel::round(ICON_SIZE))),
                            ..Default::default()
                        };
                        draw_texture_ex(texture, at.x, at.y, shade(*tint), params);
                    }
                    None if dot => {
                        let at = at + offset;
                        draw_circle(at.x, at.y, labels::DOT_SIZE / 2.0, shade(candidate.color))
                    }
                    None => {}
                }

                if let Some(centre) = text_centre {
                    draw_halo_text(candidate, font, centre, offset, 0.0, shade);
                }
            }
            Placed::Line { centre, angle, .. } => {
                draw_halo_text(candidate, font, centre, offset, angle, |color| color)
            }
        }
    }
}

/// Draws text centred on `centre` (from the map corner at `offset`) at `angle`, with a white halo, both
/// in their `shade`.
fn draw_halo_text(
    candidate: &LabelCandidate,
    font: &LabelFont,
    centre: Vec2,
    offset: Vec2,
    angle: f32,
    shade: fn(Color) -> Color,
) {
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
    let look = (candidate.size, Weight::Regular);
    let draw = |at, color| font.draw(&candidate.text, at, angle, look, shade(color));

    for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        draw(origin + vec2(dx, dy) * halo, WHITE);
    }
    draw(origin, candidate.color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blurred_glyph_keeps_its_ink_inside_an_empty_edge() {
        let (w, h, blurred) = blurred(2, 1, &[90, 180]);
        assert_eq!((w, h), (6, 5));
        assert_eq!(blurred[w..2 * w], [0, 10, 30, 30, 20, 0]);
        assert!(
            blurred[..w]
                .iter()
                .chain(&blurred[4 * w..])
                .all(|&a| a == 0)
        );
        assert_eq!(blurred.iter().map(|&a| a as u32).sum::<u32>(), 270);
    }

    #[test]
    fn latin_and_cyrillic_are_common_other_scripts_are_not() {
        assert!("Sofia София „ул. №1“ – 2 · Node…".chars().all(is_common));
        // The money's unit.
        assert!(is_common('€'));
        assert!(!"Café".chars().all(is_common));
        assert!(!"Σ".chars().all(is_common));
        assert!(!"🖐".chars().all(is_common));
    }
}
