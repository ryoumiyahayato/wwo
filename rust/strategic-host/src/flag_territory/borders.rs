//! Trace shared land contacts once for a padded view. Keep the polylines in
//! globe coordinates so a drag only reprojects the curves. No GPU ID filtering.
use super::{Arc, HashMap, Mask, TerritoryFrames};
use crate::{
    camera::{frame, smooth, Camera, V3},
    compact::Vertex,
    overlay::Mesh,
};
use glam::Vec2;

#[derive(Default)]
pub(super) struct Borders {
    pub(super) pages: HashMap<usize, Arc<Mask>>,
    frame: BorderFrame,
    pending: Option<std::sync::mpsc::Receiver<BorderFrame>>,
}

#[derive(Default)]
struct BorderFrame {
    visible: Vec<usize>,
    bounds: [f64; 4],
    step: [f64; 2],
    blocks: HashMap<(i32, i32), Arc<Block>>,
    runs: PoliticalRuns,
    national: Vec<Vec<V3>>,
}

// Use the same padded footprint when publishing a job and when binding
// cached runs in a thematic view that does not request new line work.
fn border_view(camera: &Camera, size: [u32; 2]) -> [f64; 4] {
    let [lon, lat] = camera.coordinates();
    let reach = camera.extent(size, 8.);
    let dy = reach.to_degrees();
    let dx = if lat.abs() + dy >= 90. {
        180.
    } else {
        (reach.sin() / lat.to_radians().cos())
            .clamp(0., 1.)
            .asin()
            .to_degrees()
    };
    [lon, lat, dx, dy]
}

impl BorderFrame {
    fn covers_view(&self, [lon, lat, dx, dy]: [f64; 4]) -> bool {
        let [w, s, e, n] = self.bounds;
        !self.visible.is_empty()
            && lon - dx >= w && lon + dx <= e && lat - dy >= s && lat + dy <= n
    }
}

struct Block {
    pages: Vec<usize>,
    districts: Vec<Vec<V3>>,
    contacts: Vec<Contact>,
}

const SIDE: i32 = 384;
// The search for a registered land neighbour and the eight smoothing
// passes must see the same samples from either side of a block seam.
const SEARCH: i32 = 32;
const HALO: i32 = SEARCH + 10;

// One integer texel per row header or nonempty land run. Retain exact
// subcell coordinates, including gaps over water and the 32-bit piece ID.
#[derive(Default)]
pub(crate) struct PoliticalRuns {
    pub version: u64,
    pub texels: Vec<[u32; 4]>,
    pub layers: Vec<usize>,
}

impl PoliticalRuns {
    // Index the exact stroke segments in small map-space bins. A cell on
    // either side supplies the piece, never an interpolated country ID.
    fn pack_curves(
        &mut self,
        paths: &[Vec<V3>],
        [sx, sy]: [f64; 2],
        [west, south, east, north]: [f64; 4],
        masks: &[&Mask],
        pieces: &[(u16, super::Bounds)],
        owners: &[u64],
    ) -> u32 {
        if paths.is_empty() {
            return 0;
        }
        let cols = ((east - west) / (sx * 12.)).ceil() as usize;
        let rows = ((north - south) / (sy * 12.)).ceil() as usize;
        let mut bins = vec![Vec::new(); cols * rows];
        let start = self.texels.len() as u32;
        self.texels
            .push([west, north, sx, sy].map(|x| (x as f32).to_bits()));
        self.texels.push([cols as u32, rows as u32, 0, 0]);
        self.texels.resize(start as usize + 2 + bins.len(), [0; 4]);
        // A 50 km view can have many small regional surveys. Reuse the
        // latitude bins of the stroke index to skip unrelated masks. Keep
        // the original painter order and exact core test within each bin.
        let mut strips = vec![Vec::new(); rows];
        let strip = |lat: f64| (((north - lat) / (sy * 12.)) as usize).min(rows - 1);
        for &mask in masks {
            for band in &mut strips[strip(mask.core[3])..=strip(mask.core[1])] {
                band.push(mask);
            }
        }
        let sample = |p: Vec2| {
            let lon = (west + sx * p.x as f64 + 180.).rem_euclid(360.) - 180.;
            let lat = north - sy * p.y as f64;
            strips[strip(lat)].iter().rev().find_map(|m| {
                if lon < m.core[0] || lon >= m.core[2] || lat < m.core[1] || lat >= m.core[3] {
                    return None;
                }
                let piece = m.piece_at(lon, lat)?;
                let owner = *owners.get(pieces[piece as usize].0 as usize)? as u32;
                (owner != 0).then_some((owner, piece))
            })
        };
        let point = |v| {
            let [lon, lat] = crate::camera::geographic(v);
            let lon = lon + 360. * (((west + east) * 0.5 - lon) / 360.).round();
            Vec2::new(((lon - west) / sx) as f32, ((north - lat) / sy) as f32)
        };
        for path in paths {
            let mut projected = path.iter().copied().map(point);
            let Some(mut previous) = projected.next() else { continue; };
            for b in projected {
                let a = previous;
                previous = b;
                let mid = (a + b) * 0.5;
                let normal = (b - a).normalize_or_zero().perp();
                let Some(((o, p), (u, q))) = [0.6, 1.2, 2., 3.].into_iter().find_map(|r| {
                    let pair = (sample(mid + normal * r)?, sample(mid - normal * r)?);
                    (pair.0 .0 != pair.1 .0).then_some(pair)
                }) else {
                    continue;
                };
                let lo = (a.min(b) - 3.) / 12.;
                let hi = (a.max(b) + 3.) / 12.;
                for y in lo.y as usize..=(hi.y as usize).min(rows - 1) {
                    for x in lo.x as usize..=(hi.x as usize).min(cols - 1) {
                        bins[y * cols + x]
                            .push(([a.x, a.y, b.x, b.y].map(f32::to_bits), [o, p, u, q]));
                    }
                }
            }
        }
        for (i, bin) in bins.into_iter().enumerate() {
            self.texels[start as usize + 2 + i] =
                [self.texels.len() as u32, bin.len() as u32, 0, 0];
            for (line, sides) in bin {
                self.texels.extend([line, sides]);
            }
        }
        start
    }

    fn pack(
        &mut self,
        ids: &[usize],
        masks: &[&Mask],
        [w, s, e, n]: [f64; 4],
        pieces: &[(u16, super::Bounds)],
        owners: &[u64],
        paths: &[Vec<V3>],
        step: [f64; 2],
    ) {
        self.version += 1;
        self.layers.clear();
        self.texels.clear();
        self.texels.resize(3 * ids.len(), [0; 4]);
        let curves = self.pack_curves(paths, step, [w, s, e, n], masks, pieces, owners);
        for (&id, &mask) in ids.iter().zip(masks) {
            if mask.core[1] >= n || mask.core[3] <= s {
                continue;
            }
            let [dx, dy] = mask.spacing();
            // The global layer is the only fallback. Keep a halo wider than
            // the nearest-neighbour search so dragging cannot change its seeds.
            let halo = if id == 0 {
                super::COAST_REACH_KM / 111.2 + dy
            } else {
                0.
            };
            let pad = halo
                / (n.abs().max(s.abs()) + halo)
                    .min(90.)
                    .to_radians()
                    .cos()
                    .max(0.001);
            let (w, s, e, n) = (w - pad, s - halo, e + pad, n + halo);
            let y0 = ((mask.bounds[3] - n) / dy).floor() as usize;
            let y1 = (((mask.bounds[3] - s) / dy).ceil() as usize).min(mask.rows.len());
            if y0 >= y1 {
                continue;
            }
            let wrap = w < -180. || e > 180.;
            let x0 = if wrap {
                0
            } else {
                ((w - mask.bounds[0]) / dx).floor() as u32
            };
            let x1 = if wrap {
                mask.size[0]
            } else {
                ((e - mask.bounds[0]) / dx).ceil() as u32
            };
            if x0 >= x1 {
                continue;
            }
            let at = self.layers.len() * 3;
            self.layers.push(id);
            self.texels[at] = mask.bounds.map(|v| (v as f32).to_bits());
            self.texels[at + 1] = mask.core.map(|v| (v as f32).to_bits());
            // The grid retains the full mask height for projection. Only
            // [y0, y1) has row headers in this packed window.
            self.texels.push([curves, y1 as u32, 0, 0]);
            let start = self.texels.len();
            self.texels[at + 2] = [mask.size[0], mask.size[1], start as u32, y0 as u32];
            self.texels.resize(start + y1 - y0, [0; 4]);
            for (i, row) in mask.rows[y0..y1].iter().enumerate() {
                let a = row.partition_point(|span| span.end <= x0);
                let b = row.partition_point(|span| span.left < x1);
                // Two exact 16-bit endpoints and a full piece ID per half texel.
                // Wide masks retain the original u32 representation.
                let narrow = mask.size[0] <= 65535;
                let mut emit = |live_only: bool| {
                    let start = self.texels.len() as u32;
                    let mut count = 0u32;
                    for p in &row[a..b] {
                        if live_only {
                            let admin = pieces[p.piece as usize].0;
                            if owners.get(admin as usize).copied().unwrap_or(0) as u32 == 0 {continue;}
                        }
                        if !narrow {
                            self.texels.push([p.left, p.end, p.piece, 0]);
                        } else if count % 2 == 0 {
                            self.texels.push([p.left | (p.end << 16), p.piece, 0, 0]);
                        } else {
                            self.texels.last_mut().unwrap()[2..].copy_from_slice(&[p.left | (p.end << 16), p.piece]);
                        }
                        count += 1;
                    }
                    [if narrow {start * 2} else {start}, count]
                };
                let [offset, count] = emit(false);
                let [live, n] = if id == 0 {emit(true)} else {[0,0]};
                self.texels[start + i] = [offset,count,live,n];
            }
        }
        self.texels
            .resize(self.texels.len().div_ceil(1024) * 1024, [0; 4]);
    }
}

impl Borders {
    pub(super) fn invalidate(&mut self) {
        self.pending = None;
        self.frame.visible.clear();
        self.frame.blocks.clear();
    }
}

// Immutable inputs to SVG page selection. Land masks stay shared with the
// renderer. Ownership and component rows belong to one palette revision.
pub(crate) struct FlagSpans {
    layers: Vec<(usize, Arc<Mask>)>,
    rows: Vec<[[u32; 4]; 2]>,
    owners: Vec<u64>,
}

impl TerritoryFrames {
    pub fn political_runs(&self) -> &PoliticalRuns {
        &self.borders.frame.runs
    }

    pub fn political_runs_cover(&self, camera: &Camera, size: [u32; 2]) -> bool {
        let frame = &self.borders.frame;
        !frame.runs.layers.is_empty() && frame.covers_view(border_view(camera, size))
    }

    pub fn borders_pending(&self) -> bool {
        self.borders.pending.is_some()
    }

    pub fn cancel_border_refresh(&mut self) {
        self.borders.pending = None;
    }

    pub(crate) fn flag_snapshot(&self, resolved: bool) -> FlagSpans {
        let ids = if resolved { self.borders.frame.runs.layers.as_slice() } else { &[0][..] };
        FlagSpans {
            layers: ids.iter().filter_map(|&id| self.borders.pages.get(&id).map(|m| (id, m.clone()))).collect(),
            rows: self.rows.clone(),
            owners: self.owners.clone(),
        }
    }
}

impl FlagSpans {
    // Only request SVG texels intersecting actual land runs. Keep the frame
    // on the component, even when just a thin peninsula enters the view.
    pub(crate) fn flag_spans(
        &self,
        [west, south, east, north]: [f64; 4],
        mut emit: impl FnMut(usize, [f32; 4], [f32; 4]) -> bool,
    ) {
        // The orthographic globe has no screen-space ownership resolve.
        // Walk the overview mask too, using the same component frames.
        for (id, mask) in &self.layers {
            let [dx, dy] = mask.spacing();
            // The overview also supplies uncovered QWG land. A visible island
            // may use a seed outside the viewport or a different SVG page.
            let halo = if *id == 0 { super::COAST_REACH_KM / 111.2 } else { 0. };
            let pad = halo / (north.abs().max(south.abs()) + halo)
                .min(90.).to_radians().cos().max(0.001);
            let start = ((mask.bounds[3] - (north + halo).min(mask.core[3])) / dy) as usize;
            let end = (((mask.bounds[3] - (south - halo).max(mask.core[1])) / dy).ceil() as usize)
                .min(mask.rows.len());
            if start >= end {
                continue;
            }
            for shift in [-360., 0., 360.] {
                let left = (west - shift - pad).max(mask.core[0]);
                let right = (east - shift + pad).min(mask.core[2]);
                if left >= right {
                    continue;
                }
                let first = ((left - mask.bounds[0]) / dx) as u32;
                for (i, row) in mask.rows[start..end].iter().enumerate() {
                    let top = mask.latitude((start + i) as u32);
                    // A view containing a pole must not expand every equatorial
                    // run by the longitude radius at the pole.
                    let pad = halo / ((top.abs().max((top-dy).abs()) + halo)
                        .min(90.).to_radians().cos().max(0.001));
                    for r in &row[row.partition_point(|r| r.end <= first)..] {
                        let a = mask.longitude(r.left).max(left);
                        if a >= right {
                            break;
                        }
                        let b = mask.longitude(r.end).min(right);
                        if b + pad < west - shift || a - pad > east - shift { continue; }
                        let [info, frame] = self.rows[r.piece as usize];
                        let admin = if info[3] != 0 { info[3] } else { info[0] };
                        let owner = self.owners.get(admin as usize).copied().unwrap_or(0) as u32;
                        if owner != 0 {
                            if !emit(
                                owner as usize,
                                frame.map(f32::from_bits),
                                [(a - pad).max(west - shift), (top - dy - halo).max(south),
                                 (b + pad).min(east - shift), (top + halo).min(north)]
                                    .map(|v| v as f32),
                            ) { return; }
                        }
                    }
                }
            }
        }
    }

}

impl TerritoryFrames {
    pub fn local_borders(
        &mut self,
        camera: &Camera,
        size: [u32; 2],
        pages: impl Iterator<Item = usize>,
        ink: &mut Mesh,
    ) {
        let m = camera.mpp;
        let flags = super::vector_flags(m);
        // Flags already carry ink at the 50 km tick. The national stroke
        // starts with them, then hands off to the raster rule at 650–800.
        // Districts retain the original gradual fade.
        let opacity = if flags { 1. - smooth(650., 800., m) } else { 0. };
        if (!flags && opacity <= 0.) || self.owners.is_empty() {
            self.cancel_border_refresh();
            return;
        }
        let cache = &mut self.borders;
        let visible: Vec<_> = std::iter::once(0)
            .chain(pages.filter(|&i| i != 0))
            .filter(|i| cache.pages.contains_key(i))
            .collect();
        if visible.is_empty() {
            cache.pending = None;
            return;
        }
        let view = border_view(camera, size);
        let [lon, lat, dx, dy] = view;
        // Align to the map lattice, not the camera pixel origin. Bound the
        // number of scanlines and columns even for a view over a pole.
        let finest = visible.iter().map(|id| cache.pages[id].spacing()[1]).fold(1., f64::min);
        let nominal =
            (1. / 512. * (m / 160.).max(1.).log2().ceil().exp2()).max(finest.min(1. / 128.));
        let sy = nominal * (dy / (1600. * nominal)).max(1.).log2().ceil().exp2();
        // Quantize the polar safeguard as well. Latitude changes continuously
        // during a pan and must not change the tracing grid each frame.
        let sx = sy * (dx / (2200. * sy)).max(1.).log2().ceil().exp2();
        let covers = |frame: &BorderFrame| {
            frame.step == [sx, sy] && flags == !frame.runs.layers.is_empty()
                && frame.covers_view(view)
        };
        if let Some(job) = &cache.pending {
            match job.try_recv() {
                Ok(next) => {
                    cache.pending = None;
                    // Never publish a result for a projection we have left.
                    if covers(&next) { cache.frame = next; }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => cache.pending = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let covered = covers(&cache.frame);
        if !covered {
            // Use the overview ownership until a complete local result covers
            // this view. Never bind the previous view's incomplete ID runs.
            cache.frame.visible.clear();
            cache.frame.runs.layers.clear();
        }
        if cache.pending.is_none() && (!covered || visible != cache.frame.visible) {
            let sources: Vec<_> = visible.iter().map(|id| Arc::clone(&cache.pages[id])).collect();
            let build = move |cache: &mut BorderFrame, pieces: &[(u16, super::Bounds)], owners: &[u64]| {
                let masks: Vec<_> = sources.iter().map(Arc::as_ref).collect();
                let radius = |d: f64, step: f64| (1.12 * d / step).ceil() + 8.;
                let x = radius(dx, sx);
                let y = radius(dy, sy);
                let start = [((lon / sx).floor() - x) * sx, ((lat / sy).ceil() + y) * sy];
                let width = (2. * x + 1.) as usize;
                let height = (2. * y + 1.) as usize;
                // A new survey or a pan across the cached margin only affects
                // part of the view. Trace those blocks in map coordinates.
                if cache.step != [sx, sy] {
                    cache.blocks.clear();
                }
                let column = (start[0] / sx).round() as i32;
                let row = (-start[1] / sy).round() as i32;
                let columns = column.div_euclid(SIDE)..=(column + width as i32).div_euclid(SIDE);
                let rows = row.div_euclid(SIDE)..=(row + height as i32).div_euclid(SIDE);
                cache
                    .blocks
                    .retain(|(i, j), _| columns.contains(i) && rows.contains(j));
                let mut missing = Vec::new();
                for j in rows {
                    for i in columns.clone() {
                        let west = (i * SIDE - HALO) as f64 * sx;
                        let north = -(j * SIDE - HALO) as f64 * sy;
                        let side = (SIDE + 2 * HALO) as usize;
                        let east = west + side as f64 * sx;
                        let south = north - side as f64 * sy;
                        let mut layers = Vec::new();
                        let mut pages = Vec::new();
                        for (&id, &mask) in visible.iter().zip(&masks) {
                            let [w, s, e, n] = mask.core;
                            if s < north
                                && n > south
                                && [-360., 0., 360.]
                                    .iter()
                                    .any(|d| w + d < east && e + d > west)
                            {
                                layers.push(mask);
                                pages.push(id);
                            }
                        }
                        if cache
                            .blocks
                            .get(&(i, j))
                            .is_some_and(|block| block.pages == pages)
                        {
                            continue;
                        }
                        missing.push(((i, j), layers, pages, [west, north], side));
                    }
                }
                // Each block includes the same halo as before. Trace independent
                // blocks concurrently, then stitch once in sorted lattice order.
                use rayon::prelude::*;
                let blocks: Vec<_> = missing.into_par_iter()
                    .map(|(key, layers, pages, origin, side)| {
                        let (districts, contacts) =
                            trace(&layers, origin, [sx, sy], [side, side], pieces, owners);
                        (key, Arc::new(Block { pages, districts, contacts }))
                    })
                    .collect();
                cache.blocks.extend(blocks);
                cache.national = national_paths(&cache.blocks, [sx, sy]);
                cache.bounds = [
                    start[0],
                    start[1] - height as f64 * sy,
                    start[0] + width as f64 * sx,
                    start[1],
                ];
                cache.step = [sx, sy];
                if flags {
                    cache.runs.pack(
                        &visible,
                        &masks,
                        cache.bounds,
                        pieces,
                        owners,
                        &cache.national,
                        cache.step,
                    );
                } else {
                    cache.runs.layers.clear();
                    cache.runs.texels.clear();
                }
                cache.visible = visible;
            };
            let mut next = BorderFrame {
                blocks: cache.frame.blocks.clone(),
                step: cache.frame.step,
                ..Default::default()
            };
            next.runs.version = cache.frame.runs.version;
            let pieces = self.pieces.clone();
            let owners = self.owners.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            cache.pending = Some(rx);
            rayon::spawn(move || {
                build(&mut next, &pieces, &owners);
                let _ = tx.send(next);
            });
        }
        if !covered { return; }
        // The resolved land layer still supplies SVG ownership above 800 m/px.
        // Only the separate line mesh is invisible there.
        if opacity <= 0. { return; }
        let cache = &cache.frame;

        let town = smooth(45., 75., m);
        let region = smooth(115., 250., m);
        let projection = camera.point_projection(size);
        let limit = Vec2::new(size[0] as f32, size[1] as f32);
        let mut points = Vec::new();
        for i in 0..2 {
            let alpha = opacity
                * if i == 0 {
                    61. * town * smooth(super::FLAG_START_MPP, super::FLAG_END_MPP, m)
                } else {
                    50. + 61. * town + 106. * region
                };
            if alpha < 1. {
                continue;
            }
            let mut districts = cache.blocks.values().flat_map(|block| &block.districts);
            let mut national = cache.national.iter();
            let paths: &mut dyn Iterator<Item = &Vec<V3>> = if i == 0 {
                &mut districts
            } else {
                &mut national
            };
            for path in paths {
                points.clear();
                let mut lo = limit + 4.;
                let mut hi = Vec2::splat(-4.);
                for &v in path {
                    let Some([x, y]) = projection.project(v) else {
                        continue;
                    };
                    let p = Vec2::new(x as f32, y as f32);
                    if points
                        .last()
                        .is_some_and(|q: &Vec2| q.distance_squared(p) < 0.01)
                    {
                        continue;
                    }
                    lo = lo.min(p);
                    hi = hi.max(p);
                    points.push(p);
                }
                if hi.cmplt(Vec2::splat(-2.)).any() || lo.cmpgt(limit + 2.).any() {
                    continue;
                }
                let half = if i == 0 {
                    0.12
                } else {
                    0.20 + 1.05 * region as f32
                };
                stroke(&points, half, alpha as u8, i == 1, ink);
            }
        }
    }
}

// Composite land spans in draw order. Empty parts of a regional survey
// retain the underlying page, just like the political ground shader.
fn trace(
    masks: &[&Mask],
    [west, north]: [f64; 2],
    [sx, sy]: [f64; 2],
    [w, h]: [usize; 2],
    pieces: &[(u16, super::Bounds)],
    owners: &[u64],
) -> (Vec<Vec<V3>>, Vec<Contact>) {
    let mut graph = Graph::default();
    let mut contacts = Vec::new();
    let mut land = vec![0u16; w * h];
    let east = west + w as f64 * sx;
    let mut layers = Vec::new();
    for &mask in masks {
        for shift in [-360., 0., 360.] {
            let left = west.max(mask.core[0] + shift);
            let right = east.min(mask.core[2] + shift);
            if left < right {
                let [dx, dy] = mask.spacing();
                let offset = mask.bounds[0] + shift;
                layers.push((
                    mask,
                    offset,
                    dx,
                    dy,
                    left,
                    right,
                    ((left - offset) / dx) as u32,
                ));
            }
        }
    }
    let mut contact = |a: u16, b: u16, p: u32, q: u32| {
        let [x, y] = [a, b].map(|id| owners.get(id as usize).copied().unwrap_or(0));
        if x == 0 || y == 0 {
            return;
        }
        if x == y {
            graph.link(p, q);
            return;
        }
        // Own the north and west edges of every core cell exactly once.
        let col = (p as usize % (w + 1)) as i32 - HALO;
        let row = (p as usize / (w + 1)) as i32 - HALO;
        if (0..SIDE).contains(&col) && (0..SIDE).contains(&row) {
            // Orient all contacts with the lower owner on the same side.
            let ends = if (x < y) == (q == p + 1) {
                [p, q]
            } else {
                [q, p]
            };
            contacts.push(Contact {
                ends,
                owners: [x.min(y), x.max(y)],
            });
        }
    };
    let mut has_unknown = false;
    let mut occupied = vec![false; h];
    for y in 0..h {
        let row = &mut land[y * w..(y + 1) * w];
        let lat = north - (y as f64 + 0.5) * sy;
        for &(mask, offset, dx, dy, left, right, x0) in &layers {
            if lat <= mask.core[1] || lat > mask.core[3] {
                continue;
            }
            let Some(spans) = mask.rows.get(((mask.bounds[3] - lat) / dy) as usize) else {
                continue;
            };
            let column = |x: f64| (((x - west) / sx - 0.5).ceil() as usize).min(w);
            for span in &spans[spans.partition_point(|s| s.end <= x0)..] {
                let a = offset + span.left as f64 * dx;
                if a >= right {
                    break;
                }
                let b = offset + span.end as f64 * dx;
                let id = pieces[span.piece as usize].0;
                let target = &mut row[column(a.max(left))..column(b.min(right))];
                if target.is_empty() { continue; }
                occupied[y] |= id != 0;
                if owners.get(id as usize).copied().unwrap_or(0) != 0 {
                    target.fill(id);
                } else {
                    has_unknown |= id != 0;
                    // A finer unregistered district must not erase an existing contact.
                    for cell in target.iter_mut().filter(|v| **v == 0) {
                        *cell = id;
                    }
                }
            }
        }
    }
    let radius = (0.12 / sx.max(sy)).ceil().min(SEARCH as f64) as usize;
    // Gap resolution never propagates through water or changes a known cell.
    if has_unknown { resolve_land_gaps(&mut land, w, owners, radius); }
    for (y, row) in land.chunks_exact(w).enumerate() {
        if !occupied[y] { continue; }
        for x in 0..w {
            let id = row[x];
            if id == 0 {
                continue;
            }
            let p = (y * (w + 1) + x) as u32;
            if y > 0 {
                let above = land[(y - 1) * w + x];
                if above != id && above != 0 {
                    contact(id, above, p, p + 1);
                }
            }
            if x > 0 && row[x - 1] != id && row[x - 1] != 0 {
                contact(id, row[x - 1], p, p + w as u32 + 1);
            }
        }
    }
    let mut paths = Vec::new();
    graph.chains(|ids| {
        let mut points: Vec<_> = ids
            .iter()
            .map(|&id| {
                Vec2::new(
                    (id as usize % (w + 1)) as f32,
                    (id as usize / (w + 1)) as f32,
                )
            })
            .collect();
        smooth_path(&mut points);
        // Assign each original edge to exactly one half-open block.
        // Its smoothed endpoints agree with adjacent blocks via the halo.
        let mut first = None;
        for i in 0..ids.len() {
            let inside = if i + 1 == ids.len() {
                false
            } else {
                let x = (ids[i] as usize % (w + 1)) + (ids[i + 1] as usize % (w + 1));
                let y = (ids[i] as usize / (w + 1)) + (ids[i + 1] as usize / (w + 1));
                let range = 2 * HALO as usize..2 * (SIDE + HALO) as usize;
                range.contains(&x) && range.contains(&y)
            };
            if inside {
                first.get_or_insert(i);
            } else if let Some(begin) = first.take() {
                let mut path = Vec::new();
                simplify(&points[begin..=i], &mut path);
                path.push(points[i]);
                paths.push(
                    path.into_iter()
                        .map(|p| frame([west + p.x as f64 * sx, north - p.y as f64 * sy])[2])
                        .collect(),
                );
            }
        }
    });
    (paths, contacts)
}

// Unregistered survey slivers can be many kilometres long. Propagate
// perpendicular to the gap from both banks, never through a water cell.
// Only this temporary line grid changes. The ownership palette stays exact.
fn resolve_land_gaps(land: &mut [u16], width: usize, owners: &[u64], radius: usize) {
    let known = |id: u16| owners.get(id as usize).copied().unwrap_or(0) != 0;
    let mut front = Vec::new();
    let neighbors = |i: usize| {
        [
            i.wrapping_sub(width),
            i + width,
            if i % width != 0 { i - 1 } else { usize::MAX },
            if i % width != width - 1 {
                i + 1
            } else {
                usize::MAX
            },
        ]
    };
    for (i, &id) in land.iter().enumerate() {
        if id == 0 || known(id) {
            continue;
        }
        if let Some(seed) = neighbors(i)
            .into_iter()
            .filter_map(|n| land.get(n).copied())
            .find(|&v| known(v))
        {
            front.push((i, seed));
        }
    }
    let mut next = Vec::new();
    for _ in 0..radius {
        if front.is_empty() {
            break;
        }
        for (i, seed) in front.drain(..) {
            if known(land[i]) {
                continue;
            }
            land[i] = seed;
            for n in neighbors(i) {
                if land.get(n).is_some_and(|&v| v != 0 && !known(v)) {
                    next.push((n, seed));
                }
            }
        }
        std::mem::swap(&mut front, &mut next);
    }
}

struct Contact {
    ends: [u32; 2],
    owners: [u64; 2],
}

// Join on lattice vertices before smoothing. Shared vertices across blocks
// then have one join normal and a single running dash phase even on bends.
fn national_paths(blocks: &HashMap<(i32, i32), Arc<Block>>, [sx, sy]: [f64; 2]) -> Vec<Vec<V3>> {
    let mut keys: Vec<_> = blocks.keys().copied().collect();
    keys.sort_unstable();
    let left = keys.iter().map(|k| k.0).min().unwrap_or(0) * SIDE;
    let top = keys.iter().map(|k| k.1).min().unwrap_or(0) * SIDE;
    let stride = keys.iter().map(|k| k.0).max().unwrap_or(0) * SIDE - left + SIDE + 1;
    let mut graph = Graph::default();
    let mut pairs = Vec::new();
    for (i, j) in keys {
        let width = SIDE + 2 * HALO + 1;
        for edge in &blocks[&(i, j)].contacts {
            let [a, b] = edge.ends.map(|id| {
                let x = i * SIDE + id as i32 % width - HALO - left;
                let y = j * SIDE + id as i32 / width - HALO - top;
                (y * stride + x) as u32
            });
            graph.link(a, b);
            pairs.push(edge.owners);
        }
    }
    let point = |p: u32| Vec2::new((p % stride as u32) as f32, (p / stride as u32) as f32);
    // Repair short gaps only between facing ends of the same directed
    // land contact. Keep triple points and unmatched coastal ends pinned.
    let mut ends: Vec<_> = graph
        .nodes
        .iter()
        .filter_map(|(&v, e)| (e.len() == 1).then(|| (v, e[0])))
        .collect();
    ends.sort_unstable();
    let radius = (0.02 / sx.max(sy)).min(6.) as f32;
    let mut links = Vec::new();
    for (index, &(a, i)) in ends.iter().enumerate() {
        for &(b, j) in &ends[index + 1..] {
            let delta = point(b) - point(a);
            if delta.y > radius {
                break;
            }
            if i == j || pairs[i] != pairs[j] || delta.length_squared() > radius * radius {
                continue;
            }
            let [p, q] = graph.edges[i];
            let [r, s] = graph.edges[j];
            if (a == p) == (b == r) {
                continue;
            }
            let incoming = point(a) - point(if a == p { q } else { p });
            let outgoing = point(if b == r { s } else { r }) - point(b);
            if incoming.dot(delta) >= 0.
                && outgoing.dot(delta) >= 0.
                && (incoming + outgoing).dot(delta) > 0.
            {
                links.push((delta.length_squared() as u32, a, b));
            }
        }
    }
    links.sort_unstable();
    for (_, a, b) in links {
        if graph.nodes[&a].len() == 1 && graph.nodes[&b].len() == 1 {
            graph.link(a, b);
        }
    }
    let mut paths = Vec::new();
    graph.chains(|ids| {
        let mut points: Vec<_> = ids.iter().copied().map(point).collect();
        // A coarse regional cell spans several tracing steps. Smooth on
        // both sides of each turn while preserving junctions and short rings.
        let original = points.clone();
        for _ in 0..5 {
            smooth_path(&mut points);
        }
        for (p, base) in points.iter_mut().zip(original) {
            *p = base + (*p - base).clamp_length_max(if ids.len() <= 9 { 0.32 } else { 2. });
        }
        let mut path = Vec::new();
        simplify(&points, &mut path);
        path.push(*points.last().unwrap());
        paths.push(
            path.into_iter()
                .map(|p| {
                    frame([
                        (left as f64 + p.x as f64) * sx,
                        -(top as f64 + p.y as f64) * sy,
                    ])[2]
                })
                .collect(),
        );
    });
    paths
}

// At a junction stop rather than arbitrarily pairing unrelated branches.
// Visit open chains before rings, using each undirected edge exactly once.
#[derive(Default)]
struct Graph {
    nodes: HashMap<u32, Vec<usize>>,
    edges: Vec<[u32; 2]>,
}
impl Graph {
    fn link(&mut self, p: u32, q: u32) {
        for v in [p, q] {
            self.nodes.entry(v).or_default().push(self.edges.len());
        }
        self.edges.push([p, q]);
    }
    fn chains(self, mut emit: impl FnMut(&[u32])) {
        let mut used = vec![false; self.edges.len()];
        let mut path = Vec::new();
        for rings in [false, true] {
            for (i, edge) in self.edges.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let start = edge.iter().find(|&v| self.nodes[v].len() != 2);
                if start.is_none() && !rings {
                    continue;
                }
                let mut point = start.copied().unwrap_or(edge[0]);
                let mut current = i;
                path.clear();
                path.push(point);
                loop {
                    used[current] = true;
                    let [a, b] = self.edges[current];
                    point = if point == a { b } else { a };
                    path.push(point);
                    let next = &self.nodes[&point];
                    if next.len() != 2 {
                        break;
                    }
                    current = if next[0] == current { next[1] } else { next[0] };
                    if used[current] {
                        break;
                    }
                }
                emit(&path);
            }
        }
    }
}

// Binomial smoothing pins junctions and wraps closed loops. Limit the
// displacement so a thin enclave cannot be smoothed out of existence.
fn smooth_path(points: &mut [Vec2]) {
    let end = points.len() - 1;
    if end < 2 {
        return;
    }
    let ring = points[0] == points[end];
    let original = points.to_vec();
    for _ in 0..8 {
        let mut before = if ring { points[end - 1] } else { points[0] };
        for i in usize::from(!ring)..end {
            let p = points[i];
            let target = (before + 2. * p + points[i + 1]) * 0.25;
            points[i] = original[i]
                + (target - original[i]).clamp_length_max(if ring && end <= 8 {
                    0.32
                } else {
                    1.2
                });
            before = p;
        }
        if ring {
            points[end] = points[0];
        }
    }
}

// Keep bends and periodically sample straight spans for globe projection.
fn simplify(points: &[Vec2], out: &mut Vec<Vec2>) {
    let n = points.len() - 1;
    let a = points[0];
    let d = points[n] - a;
    let mut limit = 0.055f32.powi(2);
    let mut split = 0;
    if n > 64 {
        split = n / 2;
    } else {
        let scale = 1. / d.length_squared().max(1e-9);
        for (i, &p) in points.iter().enumerate().take(n).skip(1) {
            let t = ((p - a).dot(d) * scale).clamp(0., 1.);
            let error = p.distance_squared(a + d * t);
            if error > limit {
                limit = error;
                split = i;
            }
        }
    }
    if split == 0 {
        out.push(a);
    } else {
        simplify(&points[..=split], out);
        simplify(&points[split..], out);
    }
}

// Continuous triangle strip with bounded miter joins and a pixel of
// interpolated coverage on either side. No opaque overlapping line caps.
fn stroke(points: &[Vec2], half: f32, alpha: u8, national: bool, ink: &mut Mesh) {
    if points.len() < 2 {
        return;
    }
    let n = points.len() - 1;
    let ring = points[0] == points[n];
    let normal = |i: usize| (points[i + 1] - points[i]).normalize_or_zero().perp();
    let mut length = 0.;
    let mut prev = normal(if ring { n - 1 } else { 0 });
    for (i, &p) in points.iter().enumerate() {
        if i > 0 {
            length += p.distance(points[i - 1]);
        }
        let next = if i < n {
            normal(i)
        } else if ring {
            normal(0)
        } else {
            prev
        };
        let bisector = (prev + next).normalize_or_zero();
        let miter = bisector / bisector.dot(next).max(0.62);
        prev = next;
        let base = ink.vertices.len() as u32;
        for (offset, a) in [
            (-half - 1., 0),
            (-half, alpha),
            (half, alpha),
            (half + 1., 0),
        ] {
            ink.vertices.push(Vertex {
                position: (p + offset * miter).to_array(),
                color: if national {
                    [107, 40, 42, a]
                } else {
                    [58, 43, 34, a]
                },
                uv: if national {
                    [length, -8. + offset]
                } else {
                    [0.; 2]
                },
            });
        }
        if i > 0 {
            for j in base..base + 3 {
                ink.indices.extend([j - 4, j - 3, j, j, j - 3, j + 1]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_runs_keep_gaps_and_full_piece_ids() {
        use super::super::Span;
        let mask = Mask {
            size: [10, 2],
            bounds: [0., 0., 10., 2.],
            core: [0., 0., 10., 2.],
            rows: vec![
                vec![],
                vec![
                    Span {
                        left: 0,
                        end: 1,
                        piece: 1,
                    },
                    Span {
                        left: 2,
                        end: 4,
                        piece: 70000,
                    },
                    Span {
                        left: 6,
                        end: 9,
                        piece: 99,
                    },
                ],
            ],
        };
        let mut runs = PoliticalRuns::default();
        runs.pack(&[8], &[&mask], [3., 0., 7., 1.], &[], &[], &[], [1., 1.]);
        assert_eq!(runs.layers, [8]);
        assert_eq!(runs.texels[2], [10, 2, 4, 1]);
        assert_eq!(runs.texels[4], [10, 2, 0, 0]);
        assert_eq!(runs.texels[5], [2 | (4 << 16), 70000, 6 | (9 << 16), 99]);
    }

    #[test]
    fn border_chains_preserve_junctions_and_rings() {
        let mut g = Graph::default();
        for [a, b] in [
            [1, 2],
            [2, 3],
            [0, 1],
            [2, 4],
            [5, 6],
            [6, 7],
            [7, 8],
            [8, 5],
        ] {
            g.link(a, b);
        }
        let mut paths = vec![];
        g.chains(|p| paths.push(p.to_vec()));
        assert_eq!(paths.len(), 4);
        assert_eq!(paths.iter().map(|p| p.len() - 1).sum::<usize>(), 8);
        assert!(paths.iter().any(|p| p.len() == 5 && p.first() == p.last()));
        assert!(paths.iter().all(|p| !p[1..p.len() - 1].contains(&2)));
    }

    #[test]
    fn border_curve_removes_steps_without_moving_endpoints() {
        let mut p: Vec<_> = (0..17)
            .map(|i| Vec2::new(((i + 1) / 2) as f32, (i / 2) as f32))
            .collect();
        smooth_path(&mut p);
        assert_eq!([p[0], p[16]], [Vec2::ZERO, Vec2::splat(8.)]);
        assert!(p.windows(2).all(|w| (w[1] - w[0]).min_element() > 0.));
    }
}
