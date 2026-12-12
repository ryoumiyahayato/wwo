use crate::{
    camera::{PointProjection, V3},
    formal_ui::Skin,
    overlay::Mesh,
    world::country_label::{LabelTerritory, PROBE_KM},
};

pub(crate) mod fonts;

type Point = [f32; 2];

const OUTLINE: [Point; 8] = [
    [-1.5, 0.], [1.5, 0.], [0., -1.5], [0., 1.5],
    [-1., -1.], [1., -1.], [-1., 1.], [1., 1.],
];
const INK: [u8; 4] = [13, 16, 19, 255];
const MIN_SCALE: f32 = 0.50;
const MAX_SCALE: f32 = 6.0;
const FALLBACK_MAX_SCALE: f32 = 3.55;

struct Quad {
    points: [Point; 4],
    uv: [f32; 4],
    dedicated: bool,
}

struct LabelGlyph {
    character: char,
    advance: f32,
    bounds: [f32; 4],
    uv: [f32; 4],
    dedicated: bool,
}

pub(super) struct Layout {
    pub area: [f32; 4],
    quads: Vec<Quad>,
}

impl Layout {
    pub fn draw(&self, map_type: &mut Mesh, hud_type: &mut Mesh, selected: bool) {
        // Draw every outline before the fill so adjacent glyphs cannot darken one another.
        for [dx, dy] in OUTLINE {
            for quad in &self.quads {
                let mesh = if quad.dedicated { &mut *map_type } else { &mut *hud_type };
                mesh.image_quad(quad.points.map(|[x, y]| [x + dx, y + dy]), quad.uv, INK);
            }
        }
        let color = if selected { [255, 222, 138, 255] } else { [255, 248, 227, 255] };
        for quad in &self.quads {
            let mesh = if quad.dedicated { &mut *map_type } else { &mut *hud_type };
            mesh.image_quad(quad.points, quad.uv, color);
        }
    }
}

pub(super) fn layout(
    skin: &Skin, name: &str, center: Point, territory: Option<&LabelTerritory>, projection: &PointProjection,
) -> Option<Layout> {
    let (mut axis, room, size) = match territory {
        Some(territory) => {
            let (axis, room, size) = projected_territory(territory, projection)?;
            (axis, Some(room), size)
        }
        None => ([1., 0.], None, 0.),
    };
    let name = skin.country_label_text(name);
    let name = name.trim().split('\n').next()?;
    let cjk_name = name.chars().any(cjk);
    let upright = axis[1].abs() >= 0.28 && cjk_name;
    if upright && axis[1] < 0. { axis = axis.map(|value| -value); }
    let normal = [-axis[1], axis[0]];

    // Use both projected axes so a long, narrow territory does not get the scale of a broad one.
    let weight = (size / 380.).powf(0.75);
    let wide = ((size - 140.) / 300.).clamp(0., 1.);
    let large = wide * wide * (3. - 2. * wide);
    let font_scale = if room.is_some() {
        (0.62 + 2.55 * weight + 2.15 * large).clamp(0.64, MAX_SCALE)
    } else {
        0.86
    };
    let min_tracking = if upright { 0.80 } else { 0. };
    let tracking = min_tracking + (0.40 + 2.35 * weight).min(3.35);
    let extra_tracking = 1.45 * large;
    let glyphs = |large_raster| name.chars().map(|character| {
        let use_kai = cjk(character) || cjk_name && (character.is_whitespace() || character.is_ascii_punctuation());
        if let Some(glyph) = fonts::glyph(character, use_kai, large_raster) {
            Some(LabelGlyph { character, advance: glyph.advance, bounds: glyph.bounds, uv: glyph.uv, dedicated: true })
        } else if large_raster && !character.is_whitespace() {
            None
        } else {
            let glyph = skin.country_label_fallback_glyph(character);
            let (bounds, uv) = glyph.map_quad();
            Some(LabelGlyph { character, advance: glyph.advance, bounds, uv, dedicated: false })
        }
    }).collect::<Option<Vec<_>>>();

    let fit = |[lo, hi]: [Point; 2]| {
        let Some(room) = room else { return font_scale; };
        let size = [hi[0] - lo[0], hi[1] - lo[1]];
        room.iter().map(|&[w, h]| ((w - 1.6) * 2. / size[0]).min((h - 1.6) * 2. / size[1]))
            .fold(0., f32::max).min(font_scale)
    };
    let fit_glyphs = |glyphs: &[LabelGlyph]| {
        let shape = |tracking| {
            let quads = typeset(glyphs, axis, normal, upright, tracking);
            let bounds = bounds_in(&quads, axis, normal)?;
            Some((quads, bounds, fit(bounds)))
        };
        let mut fitted = shape(tracking + extra_tracking)?;
        if extra_tracking > 0. && fitted.2 < font_scale {
            let base = shape(tracking)?;
            // Keep the added tracking only if it leaves nearly the same room for the glyphs.
            if fitted.2 < base.2 * 0.97 { fitted = base; }
        }
        if fitted.2 < 0.68 { shape(min_tracking) } else { Some(fitted) }
    };
    let (mut quads, mut bounds, mut scale) = fit_glyphs(&glyphs(false)?)?;
    if scale > fonts::STANDARD_MAX_SCALE {
        if let Some(sharp) = glyphs(true).and_then(|glyphs| fit_glyphs(&glyphs)) {
            (quads, bounds, scale) = sharp;
        } else {
            // A missing outline or full atlas keeps the previous size limit.
            scale = scale.min(FALLBACK_MAX_SCALE);
        }
    }
    if scale < MIN_SCALE { return None; }
    let [lo, hi] = bounds;
    let midpoint: Point = std::array::from_fn(|i| ((lo[0] + hi[0]) * axis[i] + (lo[1] + hi[1]) * normal[i]) * 0.5);
    for quad in &mut quads {
        quad.points = quad.points.map(|point| std::array::from_fn(|i| center[i] + (point[i] - midpoint[i]) * scale));
    }
    let [lo, hi] = bounds_in(&quads, [1., 0.], [0., 1.])?;
    let area = [lo[0] - 4., lo[1] - 3., hi[0] - lo[0] + 8., hi[1] - lo[1] + 6.];
    Some(Layout { area, quads })
}

fn projected_territory(territory: &LabelTerritory, projection: &PointProjection)
    -> Option<(Point, [Point; 3], f32)>
{
    let measure = |[a, b]: [V3; 2]| -> Option<Point> {
        let (a, b) = (projection.project(a)?, projection.project(b)?);
        Some(std::array::from_fn(|i| ((b[i] - a[i]) / PROBE_KM) as f32))
    };
    let along = measure(territory.probes[0])?;
    let across = measure(territory.probes[1])?;
    let along_scale = along[0].hypot(along[1]);
    if along_scale <= 1e-5 { return None; }
    let aligned = territory.aspect >= 1.45;
    let mut axis = if aligned { along.map(|value| value / along_scale) } else { [1., 0.] };
    // Choose the screen-readable half-turn. The sign of an eigenvector is arbitrary.
    if axis[0] < 0. { axis = axis.map(|value| -value); }
    let perpendicular = [along[1] / along_scale, -along[0] / along_scale];
    let across_scale = dot(across, perpendicular).abs();
    let shear = dot(across, along).abs() / along_scale;
    let room = if aligned {
        territory.strips.map(|[half_length, half_width]| {
            [(half_length as f32 * along_scale - half_width as f32 * shear) * 0.88,
             half_width as f32 * across_scale * 0.88]
        })
    } else {
        // The smallest singular value maps the interior disk to a conservative
        // screen-space radius. Wide names can use more of the disk's diameter.
        let trace = along_scale * along_scale + dot(across, across);
        let determinant = along_scale * across_scale;
        let max_scale = ((trace + (trace * trace - 4. * determinant * determinant).max(0.).sqrt()) * 0.5).sqrt();
        let radius = territory.clearance as f32 * determinant / max_scale;
        [[0.94, 0.31], [0.84, 0.50], [0.68, 0.68]].map(|[w, h]| [w * radius, h * radius])
    };
    let major = territory.spans[0] as f32 * along_scale;
    let minor = territory.spans[1] as f32 * across_scale;
    Some((axis, room, (major * minor).sqrt()))
}

fn typeset(glyphs: &[LabelGlyph], axis: Point, normal: Point, upright: bool, tracking: f32) -> Vec<Quad> {
    let mut pen = 0.;
    let mut quads = Vec::with_capacity(glyphs.len());
    for glyph in glyphs {
        let whitespace = glyph.character.is_whitespace();
        let [x, y, w, h] = glyph.bounds;
        let advance = if upright && !whitespace {
            glyph.advance.max(15.).max(w * axis[0].abs() + h * axis[1].abs())
        } else {
            glyph.advance
        };
        if !whitespace {
            let points = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|[u, v]| {
                if upright {
                    let position = pen + advance * 0.5;
                    [axis[0] * position + u - x - w * 0.5, axis[1] * position + v - y - h * 0.5]
                } else {
                    [axis[0] * (pen + u) + normal[0] * v, axis[1] * (pen + u) + normal[1] * v]
                }
            });
            quads.push(Quad { points, uv: glyph.uv, dedicated: glyph.dedicated });
        }
        pen += advance + tracking;
    }
    quads
}

fn bounds_in(quads: &[Quad], axis: Point, normal: Point) -> Option<[Point; 2]> {
    if quads.is_empty() { return None; }
    Some(quads.iter().flat_map(|quad| quad.points)
        .map(|point| [dot(point, axis), dot(point, normal)])
        .fold([[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]], |[lo, hi], [u, v]| {
            [[lo[0].min(u), lo[1].min(v)], [hi[0].max(u), hi[1].max(v)]]
        }))
}

fn dot([a, b]: Point, [x, y]: Point) -> f32 { a * x + b * y }

fn cjk(ch: char) -> bool {
    matches!(ch, '\u{2e80}'..='\u{2fff}' | '\u{3040}'..='\u{30ff}' | '\u{3100}'..='\u{31ff}'
        | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{323af}')
}
