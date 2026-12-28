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

const MIN_SCALE: f32 = 0.78;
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
    compact: f32,
    inset_name: bool,
    quads: Vec<Quad>,
}

impl Layout {
    pub(super) fn move_to(&mut self, [x,y]: Point) {
        let [u,v,w,h]=self.area;
        for quad in &mut self.quads {
            for point in &mut quad.points {
                point[0]+=x-u;
                point[1]+=y-v;
            }
        }
        self.area=[x,y,w,h];
    }

    // Country names are placed before city markers. Keep the capital at its
    // projected location and move the name, including its hit box, as a unit.
    pub(super) fn clear_capital(&mut self, [cx, cy]: Point, radius: f32) {
        let [x, y, w, h] = self.area;
        if cx+radius <= x || cx-radius >= x+w || cy+radius <= y || cy-radius >= y+h { return; }
        let dy = if cy < y+h*0.5 { cy+radius-y } else { cy-radius-y-h };
        self.move_to([x,y+dy]);
    }

    // Do this after clearing the capital. Moving the baseline can put either
    // end on a narrower part of the country. Regional additions need a
    // confirmed fit, even for short runs that normally skip tightening.
    pub(super) fn fit_ends(&mut self, territory: &LabelTerritory, camera: &crate::camera::Camera,
                           size: [u32; 2], occupied: &[[f32;4]], required: bool) -> bool {
        let Some(room) = &territory.room else {return false;};
        let [x,y,w,h] = self.area;
        if self.compact > 0.5 && !self.inset_name {return false;}
        if w < 52. || self.quads.len() < 2 {
            return required && self.quads.iter().all(|q|q.points.iter().all(|&[u,v]| {
                camera.vector([u as f64,v as f64],size).is_some_and(|v|room.contains(v))
            }));
        }
        let mid = [x+w*0.5,y+h*0.5];
        let last = self.quads.len()-1;
        let height = self.quads.iter().map(|q|q.points[2][1]-q.points[0][1]).fold(0_f32,f32::max);
        // Tighten only spare tracking. Never squash glyphs or reverse their order.
        let gap = self.quads.windows(2).map(|pair|pair[1].points[0][0]-pair[0].points[1][0])
            .fold(f32::INFINITY,f32::min);
        let tighten = (gap-3.).max(0.).min(w*0.16/last as f32);
        let transform = |[u,v]:Point, i:usize, scale:f32, step:f32, dx:f32| {
            [mid[0]+dx+(u-mid[0]+(last as f32*0.5-i as f32)*step)*scale,
             mid[1]+(v-mid[1])*scale]
        };
        let fits = |scale:f32, step:f32, dx:f32| {
            [0,last].into_iter().all(|i| {
                let p = self.quads[i].points;
                let side = if i==0 {0} else {1};
                let outer = [p[side][0],(p[0][1]+p[2][1])*0.5];
                p.into_iter().chain([outer]).all(|point| {
                    let [u,v] = transform(point,i,scale,step,dx);
                    camera.vector([u as f64,v as f64],size).is_some_and(|v|room.contains(v))
                })
            })
        };
        if fits(1.,0.,0.) {return true;}
        let minimum = (14./height.max(1.)).clamp(0.35,1.);
        let mut chosen = None;
        'fit: for scale in [1_f32,0.92,0.84,0.76,0.68,0.6,0.52,0.44,0.35] {
            let scale = scale.max(minimum);
            let inset = (w-8.-(w-8.-tighten*last as f32)*scale)*0.5;
            // Stay within the original box to preserve capital clearance.
            for dx in [0.,inset*0.75,-inset*0.75] {
                let area=[x+inset+dx,mid[1]-(h-6.)*scale*0.5-3.,w-2.*inset,(h-6.)*scale+6.];
                if area[0]<4. || area[0]+area[2]>size[0] as f32-3.
                    || occupied.iter().any(|&old|super::intersects(area,old)) {continue;}
                if fits(scale,tighten,dx) {
                    chosen=Some((scale,dx));
                    break 'fit;
                }
            }
            if scale<=minimum {break;}
        }
        // Only the original names keep the fallback for very long runs.
        if required && chosen.is_none() {return false;}
        let (scale,dx)=chosen.unwrap_or((minimum.max(0.68),0.));
        for (i,q) in self.quads.iter_mut().enumerate() {
            q.points=q.points.map(|p|transform(p,i,scale,tighten,dx));
        }
        if let Some([lo,hi])=bounds(&self.quads) {
            self.area=[lo[0]-4.,lo[1]-3.,hi[0]-lo[0]+8.,hi[1]-lo[1]+6.];
        }
        chosen.is_some()
    }

    pub fn draw(&self, map_type: &mut Mesh, hud_type: &mut Mesh, selected: bool) {
        // Draw every outline before the fill so adjacent glyphs cannot darken one another.
        let compact = if self.inset_name {self.compact.min(0.64)} else {self.compact};
        let stroke = 1. - 0.39 * compact;
        let ink = [13, 16, 19, (255. - 116. * compact) as u8];
        for [dx, dy] in OUTLINE {
            for quad in &self.quads {
                let mesh = if quad.dedicated { &mut *map_type } else { &mut *hud_type };
                mesh.image_quad(quad.points.map(|[x, y]| [x + dx * stroke, y + dy * stroke]), quad.uv, ink);
            }
        }
        let color = if selected { [255, 222, 138, 255] } else { [255, 248, 227, (255. - 37. * self.compact) as u8] };
        for quad in &self.quads {
            let mesh = if quad.dedicated { &mut *map_type } else { &mut *hud_type };
            mesh.image_quad(quad.points, quad.uv, color);
        }
    }
}

pub(super) fn layout(
    skin: &Skin, name: &str, center: Point, territory: Option<&LabelTerritory>, projection: &PointProjection,
) -> Option<Layout> {
    let shape = match territory {
        Some(territory) => projected_territory(territory, projection)?,
        None => Projected { compact: 0., callout: 0., flag: 0., radius: 0., room: [f32::INFINITY; 2], size: 0., slope: 0., curvature: 0. },
    };
    layout_projected(skin,name,center,territory,shape)
}

pub(super) fn regional_layout(
    skin: &Skin, name: &str, center: Point, territory: &LabelTerritory, projection: &PointProjection, mpp: f64,
) -> Option<Layout> {
    let mut shape = projected_territory(territory, projection)?;
    if shape.size < 90. || shape.radius < 22. || shape.room[0] < 52. || shape.room[1] < 18. {return None;}
    // Keep the small type, but bring the exterior callout back inside the
    // territory before the original name fades. Retain a flag inset if it fits.
    let inset = crate::camera::smooth(1025.,1125.,mpp) as f32;
    shape.compact = shape.compact.max(inset);
    shape.callout *= 1.-inset;
    layout_projected(skin,name,center,Some(territory),shape)
}

fn layout_projected(
    skin: &Skin, name: &str, center: Point, territory: Option<&LabelTerritory>, shape: Projected,
) -> Option<Layout> {
    let size = shape.size;
    let name = skin.country_label_text(name);
    let name = name.trim().split('\n').next()?;
    let cjk_name = name.chars().any(cjk);

    let weight = (size / 380.).powf(0.75);
    let wide = ((size - 140.) / 300.).clamp(0., 1.);
    let large = wide * wide * (3. - 2. * wide);
    let font_scale = if territory.is_some() {
        (0.68 + 2.55 * weight + 2.15 * large).clamp(MIN_SCALE, MAX_SCALE)
    } else {
        0.86
    };
    let compact = shape.compact;
    let font_scale = font_scale.min(MAX_SCALE - (MAX_SCALE - 1.39) * compact);
    let measured = territory.is_some_and(|t|t.room.is_some());
    let font_scale = if measured {
        font_scale.min(MAX_SCALE - 1.8 * shape.flag)
    } else {font_scale};
    let tracking = (0.40 + 2.35 * weight).min(3.35) * (1. - 0.60 * compact);
    let extra_tracking = 1.45 * large * (1. - compact);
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
        let [w, h] = shape.room;
        (w / (hi[0] - lo[0])).min(h / (hi[1] - lo[1])).min(font_scale)
    };
    let fit_glyphs = |glyphs: &[LabelGlyph]| {
        let shape = |tracking| {
            let quads = typeset(glyphs, tracking);
            let bounds = bounds(&quads)?;
            Some((quads, bounds, fit(bounds)))
        };
        let mut fitted = shape(tracking + extra_tracking)?;
        if extra_tracking > 0. && fitted.2 < font_scale {
            let base = shape(tracking)?;
            // Keep the added tracking only if it leaves nearly the same room for the glyphs.
            if fitted.2 < base.2 * 0.97 { fitted = base; }
        }
        if fitted.2 < MIN_SCALE { shape(0.) } else { Some(fitted) }
    };
    let (mut quads, mut extent, mut scale) = fit_glyphs(&glyphs(false)?)?;
    if scale > fonts::STANDARD_MAX_SCALE {
        if let Some(sharp) = glyphs(true).and_then(|glyphs| fit_glyphs(&glyphs)) {
            (quads, extent, scale) = sharp;
        } else {
            // A missing outline or full atlas keeps the previous size limit.
            scale = scale.min(FALLBACK_MAX_SCALE);
        }
    }
    if scale < MIN_SCALE { return None; }
    let [lo, hi] = extent;
    let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let width = (hi[0] - lo[0]) * scale;
    // Limit the tangent even on the limb of the globe. Only the baseline
    // moves vertically. Glyphs remain upright in increasing screen x.
    let bend = (shape.curvature * width).clamp(-0.18, 0.18) / width;
    // Keep the centre of a small flag free, even on a sloping baseline.
    // Shift before computing both the collision box and the selection hit.
    let height = (hi[1] - lo[1]) * scale;
    // Only the original callout may sit outside the clearance circle.
    let offset = shape.radius + height * 0.55;
    let mut shift = shape.callout * offset;
    let mut inset_name = false;
    if measured && shape.flag > 0. && shape.radius > 2. * height {
        // Bound the complete curved run, not just the middle glyph. Keep
        // the old callout when the clearance circle cannot contain both
        // ends while leaving a clear band across the flag centre.
        let half = width * 0.5;
        let reach = half + 5.;
        let rise = height * 0.5 + half * (shape.slope.abs() + bend.abs() * half) + 4.;
        let radius = shape.radius * 0.90;
        let low = rise + (height * 0.35).max(6.);
        let high = (radius * radius - reach * reach).max(0.).sqrt() - rise;
        if high >= low {
            let inner = (shape.radius * 0.54).clamp(low, high);
            // Large flags previously used almost no offset. Do not send
            // their names hundreds of pixels away from the original anchor.
            let target = (shape.flag * low).max((compact * offset).min(shape.flag * inner));
            let blend = ((high-low)/height.max(1.)).min(1.);
            shift += (target-shift)*blend;
            inset_name = blend >= 0.99;
        }
    }
    for quad in &mut quads {
        let x = ((quad.points[0][0] + quad.points[1][0]) * 0.5 - mid[0]) * scale;
        let dy = x * (shape.slope + bend * x);
        quad.points = quad.points.map(|[u, v]| [
            center[0] + (u - mid[0]) * scale, center[1] + shift + (v - mid[1]) * scale + dy,
        ]);
    }
    let [lo, hi] = bounds(&quads)?;
    let area = [lo[0] - 4., lo[1] - 3., hi[0] - lo[0] + 8., hi[1] - lo[1] + 6.];
    Some(Layout { area, quads, compact: shape.callout, inset_name })
}

struct Projected {
    radius: f32,
    compact: f32,
    callout: f32,
    flag: f32,
    room: Point,
    size: f32,
    slope: f32,
    curvature: f32,
}

fn projected_territory(territory: &LabelTerritory, projection: &PointProjection) -> Option<Projected> {
    let measure = |[a, b]: [V3; 2]| -> Option<Point> {
        let (a, b) = (projection.project(a)?, projection.project(b)?);
        Some(std::array::from_fn(|i| ((b[i] - a[i]) / PROBE_KM) as f32))
    };
    let along = measure(territory.probes[0])?;
    let across = measure(territory.probes[1])?;
    // The local projection determinant converts equal-area km² to pixels².
    // Both axis signs cancel, including when the globe has been rotated.
    let det = (along[0] * across[1] - along[1] * across[0]).abs();
    let size = (territory.area_km2 as f32 * det).sqrt();
    let a = along.map(|v| v * territory.spans[0] as f32);
    let b = across.map(|v| v * territory.spans[1] as f32);
    let width = a[0].hypot(b[0]);
    let height = a[1].hypot(b[1]);
    if width < 1. || height < 1. || size < 1. { return None; }
    let diameter = 2. * territory.clearance as f32 * det.sqrt();
    let room = [
        (0.80 * width).min(1.35 * size + diameter),
        (0.65 * height).min(0.35 * size + 0.5 * diameter),
    ];
    let slope = ((a[0] * a[1] + b[0] * b[1]) / (width * width + height * height)).clamp(-0.14, 0.14);
    let [west, east] = territory.parallel.map(|p| projection.project(p));
    let curvature = match (west, east) {
        (Some(w), Some(e)) => {
            let center = projection.project(territory.anchor)?;
            let dx = (e[0] - w[0]) * 0.5;
            let dy = (e[1] - w[1]) * 0.5;
            (((e[1] + w[1]) * 0.5 - center[1]) / (dx * dx + dy * dy).max(1.)) as f32
        }
        _ => 0.,
    };
    // sqrt(det) is local pixels/km. Let exterior callouts return to the
    // anchor as before, independently of the type size and tracking.
    let mpp = 1000. / f64::from(det.sqrt());
    let near = crate::camera::smooth(480., 625., mpp);
    let fade_start = 1250.;
    let flag = near * (1. - crate::camera::smooth(fade_start, 1500., mpp));
    let narrow = |px| 1. - crate::camera::smooth(630., 880., px);
    let callout = flag * narrow(size.into());
    let (compact, flag) = if mpp > fade_start && projection.blend > 0. && territory.room.is_some() {
        // Retain the type ceiling at the start of the fade for territories
        // with room to inscribe a name. Measure at that same scale throughout:
        // retesting a shrinking circle would just postpone the jump in size.
        // Actual projected spans and glyph bounds still limit every label.
        let reference = mpp / fade_start;
        let extent = f64::from(size) * reference;
        let circle = f64::from(diameter) * reference;
        let keep = projection.blend * crate::camera::smooth(140., 380., extent)
            * crate::camera::smooth(96., 192., circle);
        (callout + keep * (near * narrow(extent) - callout), flag + keep * (near - flag))
    } else {
        (callout, flag)
    };
    Some(Projected { room, size, slope, curvature, compact: compact as f32, callout: callout as f32,
        flag: flag as f32, radius: diameter * 0.5 })
}

fn typeset(glyphs: &[LabelGlyph], tracking: f32) -> Vec<Quad> {
    let mut pen = 0.;
    let mut quads = Vec::with_capacity(glyphs.len());
    let mut previous = f32::NEG_INFINITY;
    for glyph in glyphs {
        if !glyph.character.is_whitespace() {
            let [x, y, w, h] = glyph.bounds;
            let center = (pen + x + w * 0.5).max(previous + 1.);
            previous = center;
            let left = center - w * 0.5;
            let points = [[left, y], [left + w, y], [left + w, y + h], [left, y + h]];
            quads.push(Quad { points, uv: glyph.uv, dedicated: glyph.dedicated });
        }
        pen += glyph.advance.max(0.) + tracking;
    }
    quads
}

fn bounds(quads: &[Quad]) -> Option<[Point; 2]> {
    if quads.is_empty() { return None; }
    Some(quads.iter().flat_map(|quad| quad.points)
        .fold([[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]], |[lo, hi], [u, v]| {
            [[lo[0].min(u), lo[1].min(v)], [hi[0].max(u), hi[1].max(v)]]
        }))
}

fn cjk(ch: char) -> bool {
    matches!(ch, '\u{2e80}'..='\u{2fff}' | '\u{3040}'..='\u{30ff}' | '\u{3100}'..='\u{31ff}'
        | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}'
        | '\u{20000}'..='\u{323af}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{camera::{Camera, geographic}, world::World};

    #[test]
    fn map_labels_axis_sign_cannot_reverse_the_baseline() {
        let size = [1280, 720];
        let camera = Camera::new(size);
        let projection = camera.point_projection(size);
        let [east, north, anchor] = camera.axes;
        let probes = [0.9_f64, 0.9 + std::f64::consts::FRAC_PI_2].map(|angle| {
            let (s, c) = angle.sin_cos();
            [-1., 1.].map(|sign| std::array::from_fn(|i| {
                anchor[i] + sign * (c * east[i] + s * north[i]) * PROBE_KM * 500. / crate::camera::EARTH
            }))
        });
        let mut territory = LabelTerritory {
            anchor, probes, spans: [5000., 1600.], clearance: 620., area_km2: 5_000_000.,
            parallel: [anchor; 2], room: None,
        };
        let a = projected_territory(&territory, &projection).unwrap();
        territory.probes[0].reverse();
        let b = projected_territory(&territory, &projection).unwrap();
        assert_eq!(a.room, b.room);
        assert_eq!(a.slope, b.slope);
        assert!(a.slope < 0. && a.slope >= -0.14);
        assert!(a.room[0] > 80.);
    }

    #[test]
    #[ignore = "requires WWO_DATA_DIR with the released map, water geometry and HUD"]
    fn map_labels_released_territories_read_left_to_right() {
        let data = std::path::PathBuf::from(std::env::var_os("WWO_DATA_DIR").unwrap());
        let mut world = World::open(&data.join("maps").join(crate::map_release::VERSION).join("world.json")).unwrap();
        let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
        world.init_country_labels(Some(&water));
        let skin = Skin::open(&data).unwrap();
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        let mut large = 0;
        let mut checked = 0;
        for (polity, shape) in world.polities.iter().zip(&world.country_labels) {
            let Some(shape) = shape else { continue; };
            let name = skin.country_name(polity);
            let [lon, lat] = geographic(shape.anchor);
            for delta in [0., -55., 55.] {
                camera.focus_at([lon + delta, lat], Camera::overview(size), [0.; 2], size);
                let projection = camera.point_projection(size);
                let center = projection.project(shape.anchor).unwrap().map(|x| x as f32);
                let result = layout(&skin, name, center, Some(shape), &projection);
                if matches!(polity.id.as_str(),
                    "russian_empire" | "dominion_of_canada" | "united_states_1900" | "qing_empire")
                {
                    let label = result.as_ref().unwrap_or_else(|| panic!("{name} at {delta}"));
                    let [_, _, w, h] = label.area;
                    let glyph_height = label.quads.iter().map(|q| q.points[2][1] - q.points[0][1])
                        .fold(0_f32, f32::max);
                    assert!(glyph_height >= 14. && w > h, "{name} at {delta}: {w} × {h}, {glyph_height}");
                    if delta == 0. {
                        let projected = projected_territory(shape, &projection).unwrap();
                        assert_ne!(projected.curvature, 0.);
                        println!("{name} {w:.1} × {h:.1} px, glyph height {glyph_height:.1} px");
                        large += 1;
                    }
                }
                if let Some(label) = result {
                    let x = |q: &Quad| (q.points[0][0] + q.points[1][0]) * 0.5;
                    assert!(label.quads.windows(2).all(|q| x(&q[0]) < x(&q[1])), "{name} at {delta}");
                    checked += 1;
                }
            }
        }
        assert_eq!(large, 4);
        println!("checked {checked} visible label layouts");
    }
}
