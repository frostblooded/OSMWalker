//! Closed areas on the map: everything drawn so far turns grayer and darker inside them, with a
//! line around them. Blending can't mix a pixel's own channels, so the pass draws from a copy of
//! the window.

use macroquad::miniquad::{self, Pipeline};
use macroquad::prelude::*;
use osm_walker::View;
use osm_walker::areas::{self, AREAS, Outline};
use osm_walker::conditions::Locks;
use osm_walker::style::{self, hex, rgba};

use crate::area_map;
use crate::render::{self, GpuMesh};
use crate::ui;

type Triangle = [(f64, f64); 3];

/// The line around the area at the mouse, the same way.
const LIT_LINES: [(f32, u32); 2] = [(9.0, style::TEXT), (5.0, style::SURFACE)];
/// How much `SURFACE` lights it up.
const LIT: f32 = 0.18;
/// The line around closed areas, the lower part first: its width and colour.
const LINES: [(f32, u32); 2] = [(5.0, style::TEXT), (3.0, style::SURFACE)];

pub struct Locked {
    pipeline: Pipeline,
    /// The window as drawn so far, in real pixels.
    copy: Option<Texture2D>,
    closed: Closed,
    /// All of `closed` as one, in world fractions from `corner`.
    mesh: Option<GpuMesh>,
    outline: Option<Outline>,
    /// The members, outline and triangles of the area last highlighted.
    lit: Option<(Vec<usize>, Outline, Vec<Triangle>)>,
}

impl Locked {
    pub fn new() -> Self {
        let [r, g, b] = style::LUMA;
        let gray = style::LOCKED_GRAY;
        let white = hex(style::LOCKED_WHITE);
        let (wr, wg, wb) = (white.r, white.g, white.b);
        // `style::muted`, for the map.
        let fragment = format!(
            r#"#version 100
precision highp float;
varying vec2 uv;
uniform sampler2D map;

void main() {{
    vec3 c = texture2D(map, uv).rgb;
    float l = dot(c, vec3({r:?}, {g:?}, {b:?}));
    gl_FragColor = vec4(mix(c, vec3(l), {gray:?}) * vec3({wr:?}, {wg:?}, {wb:?}), 1.0);
}}"#
        );
        Locked {
            pipeline: render::image_pipeline(&fragment),
            copy: None,
            closed: Closed::default(),
            mesh: None,
            outline: None,
            lit: None,
        }
    }

    /// Grays what is drawn so far in the closed areas and draws the line around them.
    pub fn draw(&mut self, locks: &Locks, view: &View, screen: (f64, f64)) {
        if self.closed.update(locks) {
            self.mesh = mesh(&self.closed.areas);
            self.outline = (self.mesh.is_some()).then(|| areas::outline(&self.closed.areas));
        }
        let (Some(mesh), Some(outline)) = (&mut self.mesh, &self.outline) else {
            return;
        };

        let (width, height) = miniquad::window::screen_size();
        let size = vec2(width, height);
        if self.copy.as_ref().is_none_or(|copy| copy.size() != size) {
            let texture =
                Texture2D::from_image(&Image::gen_image_color(width as u16, height as u16, BLACK));
            texture.set_filter(FilterMode::Nearest);
            self.copy = Some(texture);
        }
        let copy = self.copy.as_ref().expect("made above");
        unsafe { get_internal_gl() }.flush();
        copy.grab_screen();
        mesh.set_image(copy);
        let origin = view.pixel(corner(), screen);
        let scale = view.world_pixels() as f32;
        let mesh = &self.mesh;
        render::mesh_pass(&self.pipeline, |draw| draw(mesh, 0, origin, scale));

        draw_lines(outline, LINES, view, screen);
    }

    /// Lights up the area made of `members` and draws a thick line around it.
    pub fn highlight(&mut self, members: Vec<usize>, view: &View, screen: (f64, f64)) {
        if self.lit.as_ref().is_none_or(|(lit, ..)| *lit != members) {
            let triangles = members.iter().flat_map(|&a| areas::triangles(&AREAS[a]));
            let (outline, triangles) = (areas::outline(&members), triangles.collect());
            self.lit = Some((members, outline, triangles));
        }
        let (_, outline, triangles) = self.lit.as_ref().expect("set above");
        for triangle in triangles {
            let [a, b, c] = triangle.map(|p| view.pixel(p, screen));
            draw_triangle(a, b, c, rgba(style::SURFACE, LIT));
        }
        draw_lines(outline, LIT_LINES, view, screen);
    }
}

fn draw_lines(outline: &Outline, lines: [(f32, u32); 2], view: &View, screen: (f64, f64)) {
    let pixels = |ring| area_map::pixels(ring, view, screen);
    let rings: Vec<Vec<Vec2>> = outline.rings.iter().map(pixels).collect();
    let window = vec2(screen.0 as f32, screen.1 as f32);
    for (width, color) in lines {
        for ring in &rings {
            ui::round_line(ring, window, width, hex(color));
        }
    }
}

/// The closed areas, as of a goal count and a number of areas bought.
#[derive(Default)]
struct Closed {
    at: Option<(u64, usize)>,
    /// Indices into `AREAS`.
    areas: Vec<usize>,
}

impl Closed {
    /// Whether the areas changed since the last call.
    fn update(&mut self, locks: &Locks) -> bool {
        let at = Some((locks.goals(), locks.bought().len()));
        if self.at == at {
            return false;
        }
        self.at = at;
        let areas = locks.closed_areas();
        let changed = areas != self.areas;
        self.areas = areas;
        changed
    }
}

/// North-west of every area. World fractions are too fine for `f32`; what is left from here is not.
fn corner() -> (f64, f64) {
    AREAS.iter().fold((f64::MAX, f64::MAX), |corner, area| {
        (corner.0.min(area.min.0), corner.1.min(area.min.1))
    })
}

fn mesh(closed: &[usize]) -> Option<GpuMesh> {
    let corner = corner();
    let vertices: Vec<[f32; 2]> = closed
        .iter()
        .flat_map(|&area| areas::triangles(&AREAS[area]))
        .flatten()
        .map(|p| [(p.0 - corner.0) as f32, (p.1 - corner.1) as f32])
        .collect();
    let indices: Vec<u32> = (0..vertices.len() as u32).collect();
    let starts = vec![0, indices.len() as i32];
    GpuMesh::from_buffers(&vertices, &indices, starts)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use osm_walker::conditions::{AreaProperties, Condition};
    use osm_walker::save::Save;

    use super::*;

    #[test]
    fn the_mesh_changes_only_when_the_closed_areas_change() {
        let mut properties = AreaProperties::default();
        properties.set_conditions(0, vec![Condition::GoalsCompleted(2)]);
        properties.set_conditions(1, vec![Condition::GoalsCompleted(4)]);
        let locks = Locks::new(&properties, 0, BTreeSet::new());
        let mut closed = Closed::default();
        let mut seen = Vec::new();
        for _ in 0..6 {
            seen.push((closed.update(&locks), closed.areas.clone()));
            assert!(!closed.update(&locks));
            locks.goal_reached();
        }
        let expected = [
            (true, vec![0, 1]),
            (false, vec![0, 1]),
            (true, vec![1]),
            (false, vec![1]),
            (true, vec![]),
            (false, vec![]),
        ];
        assert_eq!(seen, expected);

        // A purchase changes them with no goal reached.
        properties.set_price(2, 5);
        let locks = Locks::new(&properties, 4, BTreeSet::new());
        assert!(closed.update(&locks) && closed.areas == [2]);
        let mut save = Save {
            money: 5,
            ..Save::default()
        };
        assert!(save.buy_area(&locks, 2));
        assert!(closed.update(&locks) && closed.areas.is_empty());
    }
}
