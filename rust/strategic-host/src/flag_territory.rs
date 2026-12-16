//! Land contacts come from the same water-masked political pixels that the globe draws.
use crate::world::{AdministrativeIdDomain as Domain, PoliticalIds, Tile};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

type Bounds = [f32; 4];

#[derive(Clone, Copy)]
struct Span {
    left: u32,
    end: u32,
    piece: u32,
}

struct Mask {
    rows: Vec<Vec<Span>>,
    size: [u32; 2],
    bounds: [f64; 4],
    core: [f64; 4],
}

impl Mask {
    fn latitude(&self, y: u32) -> f64 {
        self.bounds[3] - f64::from(y) / f64::from(self.size[1]) * (self.bounds[3] - self.bounds[1])
    }

    fn longitude(&self, x: u32) -> f64 {
        self.bounds[0] + f64::from(x) / f64::from(self.size[0]) * (self.bounds[2] - self.bounds[0])
    }
    fn piece_at(&self, lon: f64, lat: f64) -> Option<u32> {
        let [w, s, e, n] = self.bounds;
        if lon < w || lon >= e || lat <= s || lat > n {
            return None;
        }
        let x = (((lon - w) / (e - w)) * f64::from(self.size[0])) as u32;
        let y = (((n - lat) / (n - s)) * f64::from(self.size[1])) as usize;
        let row = self.rows.get(y)?;
        row.get(row.partition_point(|span| span.end <= x))
            .filter(|span| span.left <= x)
            .map(|span| span.piece)
    }

    fn spacing(&self) -> [f64; 2] {
        [
            (self.bounds[2] - self.bounds[0]) / f64::from(self.size[0]),
            (self.bounds[3] - self.bounds[1]) / f64::from(self.size[1]),
        ]
    }
}

fn root(parents: &mut [u32], mut i: u32) -> u32 {
    while parents[i as usize] != i {
        parents[i as usize] = parents[parents[i as usize] as usize];
        i = parents[i as usize];
    }
    i
}

fn contacts(a: &[Span], b: &[Span], mut contact: impl FnMut(Span, Span)) {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (p, q) = (a[i], b[j]);
        if p.left < q.end && q.left < p.end {
            contact(p, q);
        }
        if p.end <= q.end {
            i += 1;
        }
        if q.end <= p.end {
            j += 1;
        }
    }
}

struct Raster<'a> {
    ids: &'a PoliticalIds,
    width: usize,
    height: usize,
    scale: usize,
    stride: usize,
    channel: usize,
}

impl<'a> Raster<'a> {
    fn new(tile: &Tile, ids: &'a PoliticalIds) -> Option<Self> {
        if ids.bytes.is_empty() || ids.admin_domain == Domain::HistoricalDisplay {
            return None;
        }
        let [width, height] = tile.size.map(|v| v as usize);
        Some(Self {
            ids,
            width,
            height,
            scale: if ids.admin_domain == Domain::Refined {
                4
            } else {
                1
            },
            stride: ids.pixel_bytes() / 2,
            channel: if ids.admin_domain == Domain::HistoricalAndFixed {
                2
            } else {
                1
            },
        })
    }

    fn word(&self, index: usize) -> u16 {
        let pos = index * 2;
        u16::from_le_bytes([self.ids.bytes[pos], self.ids.bytes[pos + 1]])
    }

    fn subcells(&self, cell: usize) -> Option<usize> {
        if self.scale == 1 {
            return None;
        }
        let ptr = usize::from(self.word(cell + 2)) | (usize::from(self.word(cell + 3)) << 16);
        let start = self.width * self.height * self.stride + ptr.checked_sub(1)? * 16;
        (start + 16 <= self.ids.bytes.len() / 2).then_some(start)
    }

    fn scan(&self, y: usize, mut emit: impl FnMut(u32, u32, u16)) {
        let mut start = 0;
        let mut last = 0;
        let mut change = |x, id| {
            if id != last {
                if last != 0 {
                    emit(start, x, last);
                }
                start = x;
                last = id;
            }
        };
        let row = (y / self.scale) * self.width;
        for x in 0..self.width {
            let cell = (row + x) * self.stride;
            let left = (x * self.scale) as u32;
            if let Some(start) = self.subcells(cell) {
                for dx in 0..4 {
                    change(left + dx as u32, self.word(start + y % 4 * 4 + dx));
                }
            } else {
                change(left, self.word(cell + self.channel));
            }
        }
        change((self.width * self.scale) as u32, 0);
    }

    fn mask(&self, tile: &Tile) -> (Mask, Vec<u16>, Vec<(u32, u32)>) {
        let size = tile.size.map(|side| side * self.scale as u32);
        let mut mask = Mask {
            rows: Vec::with_capacity(size[1] as usize),
            size,
            bounds: tile.bounds,
            core: tile.core,
        };
        let mut parents = vec![0];
        let mut admins = vec![0u16];
        let mut borders = Vec::new();
        for y in 0..size[1] {
            let mut row = Vec::new();
            self.scan(y as usize, |left, end, admin| {
                let piece = parents.len() as u32;
                parents.push(piece);
                admins.push(admin);
                row.push(Span { left, end, piece });
            });
            let mut join = |p: Span, q: Span| {
                if admins[p.piece as usize] == admins[q.piece as usize] {
                    let a = root(&mut parents, p.piece);
                    let b = root(&mut parents, q.piece);
                    parents[b as usize] = a;
                } else {
                    borders.push((p.piece, q.piece));
                }
            };
            if let Some(previous) = mask.rows.last() {
                contacts(&row, previous, &mut join);
            }
            for pair in row.windows(2) {
                if pair[0].end == pair[1].left {
                    join(pair[0], pair[1]);
                }
            }
            if tile.level == 0 {
                if let (Some(&first), Some(&last)) = (row.first(), row.last()) {
                    if first.left == 0 && last.end == size[0] {
                        join(first, last);
                    }
                }
            }
            mask.rows.push(row);
        }
        let mut parts = vec![0];
        let mut roots = HashMap::new();
        let mut ids = vec![0u32; parents.len()];
        for (i, id) in ids.iter_mut().enumerate().skip(1) {
            let key = root(&mut parents, i as u32);
            *id = *roots.entry(key).or_insert_with(|| {
                parts.push(admins[i]);
                (parts.len() - 1) as u32
            });
        }
        for span in mask.rows.iter_mut().flatten() {
            span.piece = ids[span.piece as usize];
        }
        let edges = borders
            .into_iter()
            .map(|(a, b)| ordered(ids[a as usize], ids[b as usize]))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        (mask, parts, edges)
    }

    fn texture(&self, mask: &Mask, largest: u32) -> PieceTexture {
        // Preserve legacy channels and the overview's sparse 4x4 page pointers.
        let wide = largest > u32::from(u16::MAX);
        let mut bytes = if wide {
            self.ids
                .bytes
                .chunks_exact(2)
                .flat_map(|v| u32::from(u16::from_le_bytes([v[0], v[1]])).to_le_bytes())
                .collect()
        } else {
            self.ids.bytes.clone()
        };
        let mut put = |index: usize, piece: u32| {
            if wide {
                bytes[index * 4..index * 4 + 4].copy_from_slice(&piece.to_le_bytes());
            } else {
                bytes[index * 2..index * 2 + 2].copy_from_slice(&(piece as u16).to_le_bytes());
            }
        };
        let mut coarse_fallback = (self.scale == 4).then(|| vec![0u32; self.width * self.height]);
        for (y, row) in mask.rows.iter().enumerate() {
            for &span in row {
                let mut x = span.left as usize;
                while x < span.end as usize {
                    let cell_index = y / self.scale * self.width + x / self.scale;
                    let cell = cell_index * self.stride;
                    let next = ((x / self.scale + 1) * self.scale).min(span.end as usize);
                    if let Some(fallback) = &mut coarse_fallback {
                        if span.piece != 0 && fallback[cell_index] == 0 {
                            fallback[cell_index] = span.piece;
                        }
                    } else if y % self.scale == 0 && x % self.scale == 0 {
                        put(cell + self.channel, span.piece);
                    }
                    if let Some(base) = self.subcells(cell) {
                        for dx in x..next {
                            put(base + y % 4 * 4 + dx % 4, span.piece);
                        }
                    }
                    x = next;
                }
            }
        }
        if let Some(fallback) = coarse_fallback {
            for (cell_index, piece) in fallback.into_iter().enumerate() {
                put(cell_index * self.stride + self.channel, piece);
            }
        }
        let mut image = PieceTexture { bytes, wide };
        if wide && self.stride == 4 {
            image.compact(self.width);
        }
        image
    }
}

pub struct PieceTexture {
    pub bytes: Vec<u8>,
    pub wide: bool,
}

fn ordered(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

#[derive(Default)]
pub struct Additions {
    pieces: Vec<(u16, Bounds)>,
    edges: Vec<(u32, u32)>,
    expanded: Vec<(u32, Bounds)>,
}

#[derive(Default)]
pub struct MapPieces {
    pages: HashMap<usize, Arc<Mask>>,
    admins: Vec<u16>,
    bounds: Vec<Bounds>,
    edges: HashSet<(u32, u32)>,
}

impl MapPieces {
    pub fn read(
        &mut self,
        index: usize,
        tile: &Tile,
        ids: &PoliticalIds,
    ) -> (Option<PieceTexture>, Additions) {
        let mut changes = Additions::default();
        let Some(raster) = Raster::new(tile, ids) else {
            return (None, changes);
        };
        if self.admins.is_empty() {
            self.admins.push(0);
            self.bounds.push([0.; 4]);
        }
        if !self.pages.contains_key(&index) {
            let (mut mask, parts, local_edges) = raster.mask(tile);

            let mut extents = vec![Extent::default(); parts.len()];
            for (y, row) in mask.rows.iter().enumerate() {
                let south = mask.latitude(y as u32 + 1) as f32;
                let north = mask.latitude(y as u32) as f32;
                for span in row {
                    extents[span.piece as usize].add([
                        mask.longitude(span.left) as f32,
                        south,
                        mask.longitude(span.end) as f32,
                        north,
                    ]);
                }
            }
            // Prefer an already indexed footprint. Most regional pages only refine
            // the coastline or district boundary and need no new GPU rows or graph edges.
            let mut overlaps = HashSet::new();
            let mut touches = HashSet::new();
            for other in self.pages.values() {
                for shift in [-360., 0., 360.] {
                    match_pages(
                        &mask,
                        other,
                        shift,
                        &parts,
                        &self.admins,
                        &mut overlaps,
                        &mut touches,
                    );
                }
            }
            let mut keys = vec![0; parts.len()];
            for &(local, existing) in &overlaps {
                let key = &mut keys[local as usize];
                if *key == 0 || existing < *key {
                    *key = existing;
                }
            }
            for (i, extent) in extents.into_iter().enumerate().skip(1) {
                let bounds = extent.finish();
                if keys[i] == 0 {
                    keys[i] = self.admins.len() as u32;
                    self.admins.push(parts[i]);
                    self.bounds.push(bounds);
                    changes.pieces.push((parts[i], bounds));
                } else {
                    let key = keys[i] as usize;
                    let mut union = Extent::default();
                    union.add(self.bounds[key]);
                    union.add(bounds);
                    let union = union.finish();
                    if self.bounds[key] != union {
                        self.bounds[key] = union;
                        changes.expanded.push((keys[i], union));
                    }
                }
            }
            let edges = local_edges
                .into_iter()
                .map(|(a, b)| (keys[a as usize], keys[b as usize]))
                .chain(
                    overlaps
                        .into_iter()
                        .chain(touches)
                        .map(|(a, b)| (keys[a as usize], b)),
                );
            for (a, b) in edges {
                if a != b && self.edges.insert(ordered(a, b)) {
                    changes.edges.push((a, b));
                }
            }
            for span in mask.rows.iter_mut().flatten() {
                span.piece = keys[span.piece as usize];
            }
            self.pages.insert(index, Arc::new(mask));
        }
        (
            Some(raster.texture(&self.pages[&index], self.admins.len() as u32 - 1)),
            changes,
        )
    }
}

impl PieceTexture {
    // Repeated political IDs dominate the overview. Store one RGBA32Uint
    // literal per constant 4x4 block. Mixed blocks use up to four local
    // colors with 2-bit selectors or 16 verbatim texels.
    // The source channels were widened from u16 and piece IDs fit in 31 bits.
    // The original refined-cell pointers still address logical texels.
    fn compact(&mut self, width: usize) {
        let height = self.bytes.len() / (16 * width);
        if width < 4 || height < 4 { return; }
        let cols = width.div_ceil(4);
        let rows = height.div_ceil(4);
        let mut packed = vec![0u8; cols * rows * 16];
        let texel = |x: usize, y: usize| {
            let i = 16 * (y.min(height - 1) * width + x.min(width - 1));
            &self.bytes[i..i + 16]
        };
        for by in 0..rows {
            for bx in 0..cols {
                let (x, y) = (bx * 4, by * 4);
                let header = 16 * (by * cols + bx);
                let first = texel(x, y);
                if (0..4).all(|j| (0..4).all(|i| texel(x+i, y+j) == first)) {
                    packed[header..header+16].copy_from_slice(first);
                } else {
                    let mut offset = (packed.len() / 16) as u32 | 0x8000_0000;
                    let mut colors = [first; 4];
                    let mut n = 1;
                    let mut selectors = 0u32;
                    for i in 0..16 {
                        let value = texel(x + i % 4, y + i / 4);
                        let index = colors[..n].iter().position(|&v| v == value).unwrap_or(n);
                        if index == n {
                            n += 1;
                            if n > 4 { break; }
                            colors[index] = value;
                        }
                        selectors |= (index as u32) << (2*i);
                    }
                    if n <= 4 {
                        offset |= 0x4000_0000;
                        packed[header+4..header+8].copy_from_slice(&selectors.to_le_bytes());
                        for color in &colors[..n] { packed.extend_from_slice(color); }
                    } else {
                        for i in 0..16 { packed.extend_from_slice(texel(x + i % 4, y + i / 4)); }
                    }
                    packed[header..header+4].copy_from_slice(&offset.to_le_bytes());
                    if packed.len() >= self.bytes.len() { return; }
                }
            }
        }
        let stride = width * 16;
        packed.resize(packed.len().div_ceil(stride) * stride, 0);
        if packed.len() < self.bytes.len() { self.bytes = packed; }
    }
}

// Stitch actual shared land between overlapping levels. A corner contact has no width.
fn match_pages(
    a: &Mask,
    b: &Mask,
    shift: f64,
    local: &[u16],
    existing: &[u16],
    overlaps: &mut HashSet<(u32, u32)>,
    touches: &mut HashSet<(u32, u32)>,
) {
    let west = a.bounds[0].max(b.bounds[0] + shift);
    let east = a.bounds[2].min(b.bounds[2] + shift);
    let south = a.bounds[1].max(b.bounds[1]);
    let north = a.bounds[3].min(b.bounds[3]);
    if east < west || north < south || (east == west && north == south) {
        return;
    }
    // At the core boundary the renderer hands coverage back to its parent.
    // Connect land on opposite sides even when the finer district is subpixel in the overview.
    if a.spacing()[0] <= b.spacing()[0] {
        seam_contacts(a, b, shift, |p, q| {
            touches.insert((p, q));
        });
    } else {
        seam_contacts(b, a, -shift, |q, p| {
            touches.insert((p, q));
        });
    }
    let row_at = |m: &Mask, lat: f64| {
        (((m.bounds[3] - lat) / (m.bounds[3] - m.bounds[1]) * f64::from(m.size[1])).floor() as u32)
            .min(m.size[1] - 1)
    };
    let mut ay = row_at(a, north);
    let mut by = row_at(b, north);
    let edge_only = east == west || south == north;
    loop {
        let ar = &a.rows[ay as usize];
        let br = &b.rows[by as usize];
        let mut i = ar.partition_point(|p| a.longitude(p.end) < west);
        let mut j = br.partition_point(|p| b.longitude(p.end) + shift < west);
        while i < ar.len() && j < br.len() {
            let (p, q) = (ar[i], br[j]);
            let left = a.longitude(p.left).max(b.longitude(q.left) + shift);
            if left > east {
                break;
            }
            let pe = a.longitude(p.end);
            let qe = b.longitude(q.end) + shift;
            if left < pe.min(qe) || east == west && left == pe.min(qe) {
                if local[p.piece as usize] == existing[q.piece as usize] {
                    overlaps.insert((p.piece, q.piece));
                } else if edge_only {
                    touches.insert((p.piece, q.piece));
                }
            }
            if pe <= qe {
                i += 1;
            }
            if qe <= pe {
                j += 1;
            }
        }
        let an = a.latitude(ay + 1);
        let bn = b.latitude(by + 1);
        if an.max(bn) <= south || edge_only && north == south {
            break;
        }
        if an >= bn {
            ay += 1;
        }
        if bn >= an {
            by += 1;
        }
        if ay >= a.size[1] || by >= b.size[1] {
            break;
        }
    }
}

fn seam_contacts(inner: &Mask, outer: &Mask, shift: f64, mut join: impl FnMut(u32, u32)) {
    let [west, south, east, north] = inner.core;
    let [dx, dy] = inner.spacing();
    let mut contact = |lon: f64, lat: f64, x: f64, y: f64| {
        if let (Some(p), Some(q)) = (
            inner.piece_at(lon - x, lat - y),
            outer.piece_at(lon + x - shift, lat + y),
        ) {
            join(p, q);
        }
    };
    let nx = ((east - west) / dx).ceil().max(1.) as u32;
    for i in 0..nx {
        let lon = west + (f64::from(i) + 0.5) * (east - west) / f64::from(nx);
        contact(lon, south, 0., -dy * 1e-5);
        contact(lon, north, 0., dy * 1e-5);
    }
    let ny = ((north - south) / dy).ceil().max(1.) as u32;
    for j in 0..ny {
        let lat = south + (f64::from(j) + 0.5) * (north - south) / f64::from(ny);
        contact(west, lat, -dx * 1e-5, 0.);
        contact(east, lat, dx * 1e-5, 0.);
    }
}

#[derive(Default, Clone)]
struct Extent {
    arcs: Vec<(f32, f32)>,
    latitude: Option<(f32, f32)>,
}

impl Extent {
    fn add(&mut self, [w, s, e, n]: Bounds) {
        let (min, max) = self.latitude.unwrap_or((s, n));
        self.latitude = Some((min.min(s), max.max(n)));
        let width = if e < w { e + 360. - w } else { e - w };
        let west = if (-180. ..180.).contains(&w) {
            w
        } else {
            (w + 180.).rem_euclid(360.) - 180.
        };
        let east = west + width;
        if east > 180. {
            self.arcs.extend([(west, 180.), (-180., east - 360.)]);
        } else {
            self.arcs.push((west, east));
        }
    }
    fn finish(mut self) -> Bounds {
        let Some((s, n)) = self.latitude else {
            return [0.; 4];
        };
        self.arcs.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let (first, mut end) = self.arcs[0];
        let (mut west, mut east, mut gap) = (first, end, 0.);
        for &(w, e) in &self.arcs[1..] {
            if w - end > gap {
                (west, east, gap) = (w, end, w - end);
            }
            end = end.max(e);
        }
        if first + 360. - end >= gap {
            [first, s, end, n]
        } else {
            [west, s, east, n]
        }
    }
}

// Keep the emblem centred inside the core landmass when long, sparse island tails
// (e.g. the Aleutians or Shetland) skew the raw connected bounding box.
fn core_frame_and_center(
    bounds: Bounds,
    overview: Option<&Mask>,
    visits: &[u64],
    component: u64,
) -> (Bounds, [f32; 2]) {
    let [west, south, east, north] = bounds;
    let width = if east < west { east + 360. - west } else { east - west };
    let height = north - south;
    let Some(map) = overview else {
        return (bounds, flag_center(bounds, None, visits, component));
    };
    let [dx, dy] = map.spacing();
    if f64::from(width) < dx * 10. || f64::from(height) < dy * 10. {
        return (bounds, flag_center(bounds, overview, visits, component));
    }
    let nx = (f64::from(width) / dx).ceil().clamp(16., 96.) as usize;
    let ny = (f64::from(height) / dy).ceil().clamp(16., 96.) as usize;
    let mut lons: Vec<(f32, f32)> = Vec::new();
    let mut lats: Vec<(f32, f32)> = Vec::new();
    for j in 0..ny {
        let lat = south + (j as f32 + 0.5) * height / ny as f32;
        let area_w = lat.to_radians().cos().abs().max(0.05);
        for i in 0..nx {
            let lon_u = west + (i as f32 + 0.5) * width / nx as f32;
            let lon_w = (f64::from(lon_u) + 180.).rem_euclid(360.) - 180.;
            if map.piece_at(lon_w, f64::from(lat))
                .and_then(|p| visits.get(p as usize))
                == Some(&component)
            {
                lons.push((lon_u, area_w));
                lats.push((lat, area_w));
            }
        }
    }
    let weighted_quantile = |items: &mut Vec<(f32, f32)>, q: f32| -> f32 {
        items.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let total: f32 = items.iter().map(|x| x.1).sum();
        let target = total * q;
        let mut acc = 0.;
        for &(val, w) in items.iter() {
            acc += w;
            if acc >= target {
                return val;
            }
        }
        items.last().map_or(0., |x| x.0)
    };
    if lons.len() >= 20 {
        let w_core = weighted_quantile(&mut lons, 0.03);
        let e_core = weighted_quantile(&mut lons, 0.97);
        let s_core = weighted_quantile(&mut lats, 0.03);
        let n_core = weighted_quantile(&mut lats, 0.97);
        let span_x = (e_core - w_core).max(dx as f32 * 2.);
        let span_y = (n_core - s_core).max(dy as f32 * 2.);
        let pad_x = span_x * 0.04;
        let pad_y = span_y * 0.04;
        let cw = (w_core - pad_x).max(west);
        let ce = (e_core + pad_x).min(west + width);
        let cs = (s_core - pad_y).max(south);
        let cn = (n_core + pad_y).min(north);
        let cw = if cw - west > width * 0.07 { cw } else { west };
        let ce = if (west + width) - ce > width * 0.07 { ce } else { west + width };
        let cs = if cs - south > height * 0.07 { cs } else { south };
        let cn = if north - cn > height * 0.07 { cn } else { north };
        if ce - cw >= width * 0.15 && cn - cs >= height * 0.15 && ce - cw < 359.9 {
            let wrap = |x: f32| {
                let r = (x + 180.).rem_euclid(360.) - 180.;
                if r >= 180. { -180. } else { r }
            };
            let core_bounds = [wrap(cw), cs, wrap(ce), cn];
            let center = flag_center(core_bounds, overview, visits, component);
            return (core_bounds, center);
        }
    }
    (bounds, flag_center(bounds, overview, visits, component))
}

// Keep the emblem visible when the geometric middle of a crescent-shaped country
// falls in the sea. The scale still comes from the full connected footprint.
fn flag_center(
    bounds: Bounds,
    overview: Option<&Mask>,
    visits: &[u64],
    component: u64,
) -> [f32; 2] {
    let [west, south, east, north] = bounds;
    let width = if east < west {
        east + 360. - west
    } else {
        east - west
    };
    let height = north - south;
    let center = [west + 0.5 * width, south + 0.5 * height];
    let Some(map) = overview else { return center };
    let [dx, dy] = map.spacing();
    if f64::from(width) < dx * 10. || f64::from(height) < dy * 10. {
        return center;
    }
    let land = |x: f32, y: f32| {
        let lon = (f64::from(x) + 180.).rem_euclid(360.) - 180.;
        map.piece_at(lon, f64::from(y))
            .and_then(|p| visits.get(p as usize))
            == Some(&component)
    };
    let coverage = |x: f32, y: f32| {
        if !land(x, y) {
            return 0;
        }
        let rx = width * 0.073;
        let ry = height * 0.073;
        1 + [(x - rx, y), (x + rx, y), (x, y - ry), (x, y + ry)]
            .into_iter()
            .filter(|&(a, b)| land(a, b))
            .count()
    };
    let start = coverage(center[0], center[1]);
    if start == 5 {
        return center;
    }
    let mut best = center;
    let mut score = (start, 0);
    for i in -4i32..=4 {
        for j in -4i32..=4 {
            let x = center[0] + (i as f32) * 0.055 * width;
            let y = center[1] + (j as f32) * 0.055 * height;
            let rank = (coverage(x, y), -(i * i + j * j));
            if rank > score {
                score = rank;
                best = [x, y];
            }
        }
    }
    best
}

#[derive(Default)]
pub struct TerritoryFrames {
    overview: Option<Arc<Mask>>,
    pieces: Vec<(u16, Bounds)>,
    neighbors: Vec<Vec<u32>>,
    by_admin: HashMap<u16, Vec<u32>>,
    by_owner: HashMap<u64, HashSet<u16>>,
    visited: Vec<u64>,
    generation: u32,
    changed: bool,
    owners: Vec<u64>,
    organizations: HashMap<String, u32>,
    dirty: HashSet<u64>,
    pub rows: Vec<[[u32; 4]; 2]>,
}

fn strait_gap_and_midpoint(a: Bounds, b: Bounds) -> (f32, f32, [f32; 2]) {
    let (dlat, mid_lat) = if a[3] < b[1] {
        (b[1] - a[3], 0.5 * (a[3] + b[1]))
    } else if b[3] < a[1] {
        (a[1] - b[3], 0.5 * (b[3] + a[1]))
    } else {
        (0., 0.5 * (a[1].max(b[1]) + a[3].min(b[3])))
    };
    let ae = if a[2] < a[0] { a[2] + 360. } else { a[2] };
    let be0 = if b[2] < b[0] { b[2] + 360. } else { b[2] };
    let mut best_dlon = f32::INFINITY;
    let mut best_mid_lon = a[0];
    for shift in [-360., 0., 360.] {
        let bw = b[0] + shift;
        let be = be0 + shift;
        let (dlon, mid_lon) = if ae < bw {
            (bw - ae, 0.5 * (ae + bw))
        } else if be < a[0] {
            (a[0] - be, 0.5 * (be + a[0]))
        } else {
            (0., 0.5 * (a[0].max(bw) + ae.min(be)))
        };
        if dlon < best_dlon {
            best_dlon = dlon;
            best_mid_lon = mid_lon;
        }
    }
    let mid_lon = (best_mid_lon + 180.).rem_euclid(360.) - 180.;
    (dlat, best_dlon, [mid_lon, mid_lat])
}

fn gap_km(dlat: f32, dlon: f32, mid_lat: f32) -> f32 {
    let dlat_km = dlat * 111.2;
    let dlon_km = dlon * 111.2 * mid_lat.to_radians().cos().abs().max(0.05);
    dlat_km.hypot(dlon_km)
}

fn bounds_physical_km(b: Bounds) -> (f32, f32) {
    let w = if b[2] < b[0] { b[2] + 360. - b[0] } else { b[2] - b[0] };
    let mid_lat = 0.5 * (b[1] + b[3]);
    let w_km = w * 111.2 * mid_lat.to_radians().cos().abs().max(0.05);
    let h_km = (b[3] - b[1]) * 111.2;
    (w_km, h_km)
}

fn within_narrow_strait(dlat: f32, dlon: f32, mid_lat: f32) -> bool {
    gap_km(dlat, dlon, mid_lat) <= 50.0
}

fn allow_strait_merge(
    a: Bounds,
    b: Bounds,
    gap: f32,
    overview: Option<&Mask>,
    seen: &[u64],
    generation: u32,
    parent: &mut [u32],
    ra: u32,
    rb: u32,
) -> bool {
    let (wa, ha) = bounds_physical_km(a);
    let (wb, hb) = bounds_physical_km(b);
    let min_a = wa.min(ha);
    let min_b = wb.min(hb);
    if min_a < 240.0 || min_b < 240.0 {
        return true;
    }
    let area_a = wa * ha;
    let area_b = wb * hb;
    let ratio = area_a.min(area_b) / area_a.max(area_b).max(1.0);
    if ratio < 0.12 {
        return true;
    }
    let lat_ov = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let lat_ov_ratio = lat_ov / (a[3] - a[1]).min(b[3] - b[1]).max(0.01);
    let ae = if a[2] < a[0] { a[2] + 360. } else { a[2] };
    let be0 = if b[2] < b[0] { b[2] + 360. } else { b[2] };
    let mut best_lon_ov = 0.0f32;
    for shift in [-360., 0., 360.] {
        let ov = (ae.min(be0 + shift) - a[0].max(b[0] + shift)).max(0.0);
        best_lon_ov = best_lon_ov.max(ov);
    }
    let lon_ov_ratio = best_lon_ov / (ae - a[0]).min(be0 - b[0]).max(0.01);
    if lat_ov_ratio < 0.50 && lon_ov_ratio < 0.50 {
        return gap <= 35.0;
    }
    if gap > 25.0 {
        return false;
    }
    let Some(map) = overview else {
        return false;
    };
    let mut union = Extent::default();
    union.add(a);
    union.add(b);
    let [w, s, e, n] = union.finish();
    let width = if e < w { e + 360. - w } else { e - w };
    let mid_lon = ((w + 0.5 * width) + 180.).rem_euclid(360.) - 180.;
    let mid_lat = 0.5 * (s + n);
    let Some(p) = map.piece_at(f64::from(mid_lon), f64::from(mid_lat)) else {
        return false;
    };
    let tag = seen.get(p as usize).copied().unwrap_or(0);
    if tag >> 32 != u64::from(generation) {
        return false;
    }
    let comp = root(parent, tag as u32);
    comp == ra || comp == rb
}

impl TerritoryFrames {
    /// Street-scale ground drops the owner textures. Walk only the visible
    /// run-length spans of the same land mask, using current control groups.
    pub fn local_borders(&self, camera: &crate::camera::Camera, size: [u32; 2], ink: &mut crate::overlay::Mesh) {
        use crate::camera::{frame, smooth, EARTH};
        let Some(mask) = &self.overview else { return };
        let m = camera.mpp;
        let handoff = 1. - smooth(312.5, 375., m);
        if handoff <= 0. || self.owners.is_empty() { return; }
        let [lon, lat] = camera.coordinates();
        let reach = (size[0] as f64).hypot(size[1] as f64) * m
            / (EARTH * camera.pitch().cos()) * 0.61;
        let [dx,dy] = mask.spacing();
        let spread = reach.to_degrees() + 2. * dy;
        let width = (spread / (lat.abs()+spread).min(90.).to_radians().cos().max(0.001)).min(180.);
        let projection = camera.point_projection(size);
        let row = |latitude:f64| (((mask.bounds[3] - latitude) / dy) as usize).min(mask.rows.len());
        let town = smooth(51.25, 62.5, m);
        let region = smooth(205., 250., m);
        let draw = |a:Span,b:Span,from:[f64;2],to:[f64;2],ink:&mut crate::overlay::Mesh| {
            if a.piece==b.piece {return;}
            let [a,b]=[a,b].map(|s| self.pieces[s.piece as usize].0 as usize);
            if a==b {return;}
            let [oa,ob]=[a,b].map(|i| self.owners.get(i).copied().unwrap_or(0));
            if oa==0 || ob==0 {return;}
            let international=oa!=ob;
            let alpha=handoff * if international {38.+54.*town+80.*region} else {41.*town};
            if alpha<1. {return;}
            let [Some(p),Some(q)]=[from,to].map(|ll|projection.project(frame(ll)[2])) else {return};
            let length=(q[0]-p[0]).hypot(q[1]-p[1]);
            if length<0.1 {return;}
            let n=(length/10.).ceil() as usize;
            let point=|t:f64| [(p[0]+(q[0]-p[0])*t) as f32,(p[1]+(q[1]-p[1])*t) as f32];
            let gap=if international {0.39*town*(1.-region)} else {0.};
            let line=if international {0.78+0.44*region} else {0.73};
            for i in 0..n {
                ink.line(point(i as f64/n as f64),point((i as f64+1.-gap)/n as f64),
                    line as f32,[60,45,35,alpha as u8]);
            }
        };
        let mut previous:&[Span]=&[];
        for shift in [-360.,0.,360.] {
            let west=lon+shift-width;
            let east=lon+shift+width;
            if east<=mask.bounds[0] || west>=mask.bounds[2] {continue;}
            let x0=((west-mask.bounds[0])/dx) as u32;
            let x1=((east-mask.bounds[0])/dx).ceil() as u32;
            for y in row(lat+spread)..row(lat-spread) {
                let spans=&mask.rows[y];
                let current=&spans[spans.partition_point(|s|s.end<=x0)..spans.partition_point(|s|s.left<x1)];
                let top=mask.latitude(y as u32);
                for pair in current.windows(2) {
                    if pair[0].end==pair[1].left {
                        let x=mask.longitude(pair[0].end);
                        draw(pair[0],pair[1],[x,top],[x,top-dy],ink);
                    }
                }
                contacts(previous,current,|a,b| {
                    draw(a,b,[mask.longitude(a.left.max(b.left).max(x0)),top],
                        [mask.longitude(a.end.min(b.end).min(x1)),top],ink);
                });
                previous=current;
            }
            previous=&[];
        }
    }

    pub fn use_overview(&mut self, map: &MapPieces) {
        self.overview = map.pages.get(&0).cloned();
    }

    pub fn organization_key(&mut self, org: &str) -> u32 {
        if let Some(&key) = self.organizations.get(org) {
            return key;
        }
        let key = self.organizations.len() as u32 + 1;
        self.organizations.insert(org.to_owned(), key);
        key
    }

    pub fn extend(&mut self, delta: Additions) {
        if delta.pieces.is_empty() && delta.expanded.is_empty() && delta.edges.is_empty() {
            return;
        }
        self.changed = true;
        if self.pieces.is_empty() {
            self.pieces.push((0, [0.; 4]));
            self.neighbors.push(Vec::new());
            self.rows.push([[0; 4]; 2]);
        }
        for (admin, bounds) in delta.pieces {
            let id = self.pieces.len() as u32;
            self.by_admin.entry(admin).or_default().push(id);
            self.pieces.push((admin, bounds));
            self.neighbors.push(Vec::new());
            self.rows.push([[u32::from(admin), 0, 0, 0], [0; 4]]);
            if let Some(&owner) = self.owners.get(usize::from(admin)) {
                self.dirty.insert(owner);
            }
        }
        for (id, bounds) in delta.expanded {
            let (admin, previous) = &mut self.pieces[id as usize];
            *previous = bounds;
            if let Some(&owner) = self.owners.get(usize::from(*admin)) {
                self.dirty.insert(owner);
            }
        }
        for (a, b) in delta.edges {
            self.neighbors[a as usize].push(b);
            self.neighbors[b as usize].push(a);
            let owner = |i: u32| self.owners.get(usize::from(self.pieces[i as usize].0));
            if let (Some(x), Some(y)) = (owner(a), owner(b)) {
                if x == y {
                    self.dirty.insert(*x);
                }
            }
        }
    }

    pub fn update(&mut self, owners: Vec<u64>) {
        for (id, &now) in owners.iter().enumerate() {
            let old = self.owners.get(id).copied().unwrap_or(0);
            if old != now {
                if let Some(districts) = self.by_owner.get_mut(&old) {
                    districts.remove(&(id as u16));
                }
                if now != 0 {
                    self.by_owner.entry(now).or_default().insert(id as u16);
                }
                self.dirty.extend([old, now]);
            }
        }
        self.owners = owners;
    }

    pub fn refresh(&mut self) -> bool {
        if !self.dirty.is_empty() {
            self.changed = true;
        }
        let changed = std::mem::take(&mut self.changed);
        self.dirty.remove(&0);
        if self.dirty.is_empty() {
            return changed;
        }
        self.visited.resize(self.pieces.len(), 0);
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.visited.fill(0);
            self.generation = 1;
        }
        let seen = &mut self.visited;
        let generation = self.generation;
        let mut stack = Vec::new();
        struct Component {
            pieces: Vec<u32>,
            bounds: Bounds,
            has_foreign: bool,
        }
        let mut comps: Vec<Component> = Vec::new();
        for owner in self.dirty.drain() {
            comps.clear();
            let seeds = self
                .by_owner
                .get(&owner)
                .into_iter()
                .flatten()
                .filter_map(|admin| self.by_admin.get(admin))
                .flatten();
            for &seed in seeds {
                if seen[seed as usize] >> 32 == u64::from(generation) {
                    continue;
                }
                let component = (u64::from(generation) << 32) | (comps.len() as u64);
                let mut extent = Extent::default();
                let mut pieces = Vec::new();
                let mut has_foreign = false;
                stack.push(seed);
                seen[seed as usize] = component;
                while let Some(id) = stack.pop() {
                    pieces.push(id);
                    extent.add(self.pieces[id as usize].1);
                    for &next in &self.neighbors[id as usize] {
                        let next_admin = self.pieces[next as usize].0;
                        let next_owner = self.owners.get(usize::from(next_admin)).copied().unwrap_or(0);
                        if next_owner == owner {
                            if seen[next as usize] >> 32 != u64::from(generation) {
                                seen[next as usize] = component;
                                stack.push(next);
                            }
                        } else if next_owner != 0 {
                            has_foreign = true;
                        }
                    }
                }
                comps.push(Component { pieces, bounds: extent.finish(), has_foreign });
            }
            // Merge pure water-bounded islands (river islands, Sakhalin, Japanese main islands,
            // coastal Arctic islands) with their adjacent same-owner mainland/sister islands across
            // narrow straits, without bridging across enemy-occupied or foreign land corridors.
            let n = comps.len();
            let mut parent: Vec<u32> = (0..n as u32).collect();
            if n > 1 {
                let midpoint_blocked = |mid: [f32; 2]| -> bool {
                    let Some(map) = self.overview.as_deref() else { return false; };
                    let Some(p) = map.piece_at(f64::from(mid[0]), f64::from(mid[1])) else { return false; };
                    let Some(&(admin, _)) = self.pieces.get(p as usize) else { return false; };
                    let mid_owner = self.owners.get(usize::from(admin)).copied().unwrap_or(0);
                    mid_owner != 0 && mid_owner != owner
                };
                let is_tiny_sliver = |b: Bounds| -> bool {
                    let w = if b[2] < b[0] { b[2] + 360. - b[0] } else { b[2] - b[0] };
                    let h = b[3] - b[1];
                    w <= 0.15 && h <= 0.15
                };
                let mut root_bounds: Vec<Bounds> = comps.iter().map(|c| c.bounds).collect();
                for i in 0..n {
                    for j in i + 1..n {
                        if comps[i].has_foreign && comps[j].has_foreign
                            && !is_tiny_sliver(comps[i].bounds)
                            && !is_tiny_sliver(comps[j].bounds)
                        {
                            continue;
                        }
                        let ra = root(&mut parent, i as u32);
                        let rb = root(&mut parent, j as u32);
                        if ra == rb {
                            continue;
                        }
                        let (dlat, dlon, mid) = strait_gap_and_midpoint(comps[i].bounds, comps[j].bounds);
                        if !within_narrow_strait(dlat, dlon, mid[1]) {
                            continue;
                        }
                        let ba_root = root_bounds[ra as usize];
                        let bb_root = root_bounds[rb as usize];
                        let mut best_gap = f32::INFINITY;
                        let close = comps[i].pieces.iter().any(|&pa| {
                            let ba = self.pieces[pa as usize].1;
                            comps[j].pieces.iter().any(|&pb| {
                                let (pl, pn, pm) = strait_gap_and_midpoint(ba, self.pieces[pb as usize].1);
                                if !within_narrow_strait(pl, pn, pm[1]) || midpoint_blocked(pm) {
                                    return false;
                                }
                                best_gap = best_gap.min(gap_km(pl, pn, pm[1]));
                                true
                            })
                        });
                        if close && allow_strait_merge(
                            ba_root, bb_root, best_gap,
                            self.overview.as_deref(), seen, generation, &mut parent, ra, rb,
                        ) {
                            parent[rb as usize] = ra;
                            let mut union = Extent::default();
                            union.add(ba_root);
                            union.add(bb_root);
                            root_bounds[ra as usize] = union.finish();
                        }
                    }
                }
            }
            let mut merged: HashMap<u32, Vec<usize>> = HashMap::new();
            for i in 0..n {
                merged.entry(root(&mut parent, i as u32)).or_default().push(i);
            }
            for members in merged.into_values() {
                let seed = comps[members[0]].pieces[0];
                let component = (u64::from(generation) << 32) | u64::from(seed);
                let mut extent = Extent::default();
                for &idx in &members {
                    for &id in &comps[idx].pieces {
                        seen[id as usize] = component;
                        extent.add(self.pieces[id as usize].1);
                    }
                }
                let (core_bounds, center_raw) =
                    core_frame_and_center(extent.finish(), self.overview.as_deref(), seen, component);
                let center = center_raw.map(f32::to_bits);
                let frame = core_bounds.map(f32::to_bits);
                for &idx in &members {
                    for &id in &comps[idx].pieces {
                        self.rows[id as usize][0][1..3].copy_from_slice(&center);
                        self.rows[id as usize][1] = frame;
                    }
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_political_blocks_round_trip_ids_and_refined_cells() {
        // Partial blocks at the east and south edges plus an interior seam.
        let (width, height) = (23, 17);
        let mut raw = vec![0u8; width * height * 16];
        for (i, texel) in raw.chunks_exact_mut(16).enumerate() {
            let piece: u32 = if i % width < 9 { 100_004 } else { 2 };
            texel[..4].copy_from_slice(&piece.to_le_bytes());
            if i < 4 || i == width { texel[8] = (i+1) as u8; }
            if i == width * height - 1 {
                texel[4..].copy_from_slice(bytemuck::cast_slice(&[111u32, 222, 333]));
            }
        }
        let mut image = PieceTexture { wide: true, bytes: raw.clone() };
        image.compact(width);
        assert!(image.bytes.len() < raw.len());
        assert_eq!(image.bytes.len() % (width * 16), 0);
        for (i, expected) in raw.chunks_exact(16).enumerate() {
            let (x, y) = (i % width, i / width);
            let head = y / 4 * width.div_ceil(4) + x / 4;
            let tag = u32::from_le_bytes(image.bytes[head*16..head*16+4].try_into().unwrap());
            let index = if tag >> 31 == 0 { head }
                else {
                    let bits = u32::from_le_bytes(image.bytes[head*16+4..head*16+8].try_into().unwrap());
                    let local = y % 4 * 4 + x % 4;
                    (tag & 0x3fff_ffff) as usize + if tag & 0x4000_0000 == 0 { local }
                        else { ((bits >> (2 * local)) & 3) as usize }
                };
            assert_eq!(&image.bytes[index*16..index*16+16], expected);
        }
    }

    #[test]
    fn occupied_bridge_splits_the_defender_and_joins_the_neighboring_attacker() {
        let tile: Tile = serde_json::from_value(serde_json::json!({
            "path":"world.wcm", "level":0, "core":[-180,-90,180,90], "bounds":[-180,-90,180,90],
            "group":[-180,-90,180,90], "source":"test", "size":[10,2], "cover":false,"city":false,"ids":true
        })).unwrap();
        let districts = [
            4u16, 0, 1, 2, 1, 0, 1, 0, 0, 4, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0,
        ];
        let ids = PoliticalIds {
            admin_domain: Domain::FixedLevel2,
            bytes: districts
                .iter()
                .flat_map(|&id| [0u16, id])
                .flat_map(u16::to_le_bytes)
                .collect(),
        };
        let mut map = MapPieces::default();
        let (texture, delta) = map.read(0, &tile, &ids);
        let bytes = texture.unwrap().bytes;
        let piece = |cell: usize| {
            usize::from(u16::from_le_bytes(
                bytes[cell * 4 + 2..cell * 4 + 4].try_into().unwrap(),
            ))
        };
        let mut frames = TerritoryFrames::default();
        frames.extend(delta);
        frames.update(vec![0, 10, 10, 20, 30]);
        frames.refresh();
        let bounds =
            |frames: &TerritoryFrames, cell| frames.rows[piece(cell)][1].map(f32::from_bits);
        let island = bounds(&frames, 6);
        assert_eq!(bounds(&frames, 2), [-108., 0., 0., 90.]);
        assert_eq!(bounds(&frames, 2), bounds(&frames, 4));
        assert_ne!(island, bounds(&frames, 2));
        assert_eq!(bounds(&frames, 0), [144., 0., -144., 90.]);
        assert_eq!(piece(0), piece(9));

        frames.update(vec![0, 10, 20, 20, 30]);
        frames.refresh();
        assert_eq!(bounds(&frames, 3), bounds(&frames, 13));
        assert_eq!(bounds(&frames, 3), [-72., -90., -36., 90.]);
        assert_ne!(bounds(&frames, 2), bounds(&frames, 4));
        assert_eq!(bounds(&frames, 6), island);
        frames.update(vec![0, 10, 20, 20, 30]);
        assert!(!frames.refresh());
    }
}

#[cfg(test)]
mod historical_audit {
    use super::*;
    use crate::administrative::AdminId;
    use crate::politics::PoliticalVisuals;
    use crate::state::{EmploymentReference, State, ADMIN_PALETTE_ROW_BYTES, LEGACY_PALETTE_BYTES};
    use crate::world::World;
    use std::{io::Write, path::PathBuf};

    fn release() -> PathBuf {
        std::env::var_os("WWO_DATA_DIR").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data"))
            .join("maps/regional-2026-11-14")
    }

    #[test]
    fn opening_flags_cover_every_sovereign_and_respect_occupations() {
        let root = release();
        let world = World::open(&root.join("world.json")).unwrap();
        let art = PoliticalVisuals::open(&root, &world).unwrap();
        let mut atlas = crate::compact::Raster { size: [2048, 1024], pixels: vec![0; 2048 * 1024 * 4] };
        art.install_flag_cells(&mut atlas).unwrap();
        assert_eq!(atlas.size, [8192, 4096]);
        let [aw, ah] = atlas.size.map(|n| n as usize);
        let (cw, ch) = (aw / 16, ah / 16);
        let units: serde_json::Value = serde_json::from_str(include_str!("../../../data/world_map/historical/political_units_1900.json")).unwrap();
        let uk = world.polities.iter().position(|p| p.id == "british_isles_1900").unwrap();
        let uk_slot = usize::from(art.record(uk).flag);
        let mut count = 0;
        for u in units["units"].as_array().unwrap().iter().filter(|u| u["status"] == "sovereign") {
            let i = world.polities.iter().position(|p| u["id"] == p.id.as_str()).unwrap();
            let r = art.record(i);
            assert!(r.active("1900-01-01") && r.flag != 0, "{}", r.id);
            let expected_visual = match r.id.as_str() {
                "austria_hungary" => "austria_hungary_civil_1869",
                "sweden_norway_union" => "sweden_norway_union_1844",
                _ => u["flag_id"].as_str().unwrap(),
            };
            assert_eq!(r.visual, expected_visual);
            assert_eq!(r.visual == "uk_union_1801", r.id == "british_isles_1900");
            let slot = usize::from(r.flag);
            let mut colors = std::collections::BTreeSet::new();
            let mut same_art_as_uk = true;
            for y in slot / 16 * ch..(slot / 16 + 1) * ch {
                let start = 4 * (y * aw + slot % 16 * cw);
                let uk_y = uk_slot / 16 * ch + y % ch;
                let uk_start = 4 * (uk_y * aw + uk_slot % 16 * cw);
                same_art_as_uk &= atlas.pixels[start..start + cw * 4] == atlas.pixels[uk_start..uk_start + cw * 4];
                for rgba in atlas.pixels[start..start + cw * 4].chunks_exact(4) {
                    if rgba[3] == 255 { colors.insert([rgba[0], rgba[1], rgba[2]]); }
                }
            }
            assert!(!colors.is_empty(), "{}", r.id);
            assert_eq!(same_art_as_uk, i == uk, "{}", r.id);
            if r.visual == "no_single_standard_flag" { assert_eq!(colors.len(), 2); }
            count += 1;
        }
        assert_eq!(count, 53);
        let swz = world.polities.iter().position(|p| p.id == "cshapes_gw_572").unwrap();
        assert_eq!(art.record(swz).visual, "swaziland_zar_authority_1894");
        assert_ne!(art.record(swz).flag, 0);
        let extended = PoliticalVisuals::extend_flag_cells(&atlas);
        for id in ["russian_empire", "france_third_republic", "qajar_persia", "brazil_1900", "austria_hungary", "sweden_norway_union"] {
            if let Some(i) = world.polities.iter().position(|p| p.id == id) {
                let slot = usize::from(art.record(i).flag);
                assert_ne!(slot, 0, "{id}");
                for y in slot / 16 * ch..(slot / 16 + 1) * ch {
                    let start = 4 * (y * aw + slot % 16 * cw);
                    for rgba in extended.pixels[start..start + cw * 4].chunks_exact(4) {
                        assert_eq!(rgba[3], 255, "extended map flag {id} must have opaque border");
                    }
                }
            }
        }
        let resolve = crate::state::flag_polity;
        assert_eq!(resolve(21, 8, 8, 1, 1, 21), 21); // opening controller and local flag
        assert_eq!(resolve(21, 8, 17, 3, 2, 21), 17); // occupied by another government
        assert_eq!(resolve(21, 8, 0, 3, 1, 21), 0); // unmapped live government
        assert_eq!(resolve(0, 0, 0, 0, 0, 0), 0);
    }

    #[test]
    fn opening_territory_frames_unify_baden_sakhalin_kamchatka_and_amazon() {
        let root = release();
        let world = World::open(&root.join("world.json")).unwrap();
        let art = PoliticalVisuals::open(&root, &world).unwrap();
        let tile = &world.tiles[0];
        let pack = crate::compact::Pack::open_version(&root.join(&tile.path), Some(crate::map_release::TILE_SIGNATURE)).unwrap();
        let ids = crate::world::PoliticalIds::read(&pack, tile, tile.size[0] as usize * tile.size[1] as usize).unwrap();
        let mut pieces = MapPieces::default();
        let (_, changes) = pieces.read(0, tile, &ids);
        let mut frames = TerritoryFrames::default();
        frames.use_overview(&pieces);
        frames.extend(changes);
        let state = State::new(&world);
        let _ = state.palette(&world, "1900-01-01", &art, &EmploymentReference::default(), &mut frames);
        frames.refresh();

        let admin_frames = |admin: u16| -> Vec<[f32; 4]> {
            frames.by_admin.get(&admin).into_iter().flatten()
                .map(|&p| frames.rows[p as usize][1].map(f32::from_bits))
                .collect()
        };
        let first_frame = |admin: u16| -> [f32; 4] {
            *admin_frames(admin).first().unwrap_or_else(|| panic!("no piece for admin {admin}"))
        };

        // 1. Germany: Baden (544, 546, 550) must share the exact same frame as Bavaria (2873) and Württemberg (600).
        let germany = first_frame(2873);
        for adm in [544u16, 546, 550, 600] {
            for f in admin_frames(adm) {
                assert_eq!(f, germany, "German district {adm} split from Germany frame: {f:?} vs {germany:?}");
            }
        }

        // 2. Russia: Sakhalin (1249, 7421), Kamchatka (1244, 7426), mainland Chukotka (7311), Yakutia (1250),
        // and Novaya Zemlya / Arkhangel'sk (7329) must share Russia's frame (Moscow 1204).
        let russia = first_frame(1204);
        for adm in [1249u16, 7421, 1244, 7426, 7311, 1250, 7329] {
            for f in admin_frames(adm) {
                if adm == 7311 && f[1] > 70.5 { continue; } // Wrangel Island (140 km offshore in the Arctic Ocean)
                if adm == 7329 && f[1] > 79.5 { continue; } // Franz Josef Land (remote high Arctic archipelago)
                assert_eq!(f, russia, "Russian district {adm} split from Russia frame: {f:?} vs {russia:?}");
            }
        }

        // 3. Brazil: every Amazonas (9586) & Pará (9595) river-island piece must share Brazil's frame.
        let brazil = first_frame(9586);
        for adm in [9586u16, 9595] {
            for f in admin_frames(adm) {
                assert_eq!(f, brazil, "Brazil district {adm} river island split from Brazil frame: {f:?} vs {brazil:?}");
            }
        }

        // 4. Japan: Hokkaido (9532), mainland Honshu (9544), Shikoku (9570), and Kyushu (9574) must share 1 frame.
        let japan = first_frame(9574);
        for adm in [9532u16, 9544, 9570, 9574] {
            for f in admin_frames(adm) {
                if adm == 9544 && f[1] < 34.5 { continue; } // Izu / Ogasawara remote Pacific islands of Tokyo-fu
                assert_eq!(f, japan, "Japan island {adm} split from Japan frame: {f:?} vs {japan:?}");
            }
        }

        // 5. UK: Great Britain (Yorkshire 540) must stay separate from Ireland (Cork 4527) so the Union Jack stays centered.
        let gb = first_frame(540);
        let ireland = first_frame(4527);
        assert_ne!(gb, ireland, "Great Britain and Ireland should not merge across the Irish Sea: {gb:?}");

        // 6. Alaska (9636): core-area trimming removes the Aleutian tail so west boundary shifts east of -168 deg.
        let ak = first_frame(9636);
        assert!(ak[0] > -168.0 && ak[0] < -150.0 && ak[2] > -145.0, "Alaska frame skewed by Aleutian tail: {ak:?}");

        // 7. Canada: Nunavut arctic islands (2307) within 50 km strait unify with Ontario (9701).
        let canada = first_frame(9701);
        assert!(admin_frames(2307).into_iter().any(|f| f == canada), "Canada Arctic islands should unify with mainland");
    }

    #[test]
    #[ignore = "requires the published global administrative delta; writes the reconciled GPU piece table"]
    fn export_fixed_opening_flag_pieces() {
        let dir = PathBuf::from(std::env::var_os("WWO_FLAG_AUDIT_MAP").expect("WWO_FLAG_AUDIT_MAP"));
        let world = World::open(&dir.join("world.json")).unwrap();
        let art = PoliticalVisuals::open(&release(), &world).unwrap();
        let originals: serde_json::Value = serde_json::from_reader(
            std::fs::File::open(release().join("political-flags.json")).unwrap()).unwrap();
        let baseline: serde_json::Value = serde_json::from_reader(
            std::fs::File::open(release().join("world.json")).unwrap()).unwrap();
        let old_controller: std::collections::BTreeMap<_, _> = baseline["polities"].as_array().unwrap().iter()
            .map(|p| (p["id"].as_str().unwrap(), p["controller_id"].as_str().unwrap_or(""))).collect();
        let old_art: std::collections::BTreeMap<_, _> = originals["polities"].as_array().unwrap().iter()
            .map(|p| (p["id"].as_str().unwrap(), p["visual"].as_str().unwrap_or(""))).collect();
        let state = State::new(&world);
        let palette = state.palette(&world, "1900-01-01", &art, &EmploymentReference::default(), &mut TerritoryFrames::default());
        let mut pieces = MapPieces::default();
        let mut pages = 0;
        for (index, tile) in world.tiles.iter().enumerate().filter(|(_, t)| t.ids) {
            let pack = crate::compact::Pack::open_version(&dir.join(&tile.path), Some(crate::map_release::TILE_SIGNATURE)).unwrap();
            let ids = crate::world::PoliticalIds::read(&pack, tile, tile.size[0] as usize * tile.size[1] as usize).unwrap();
            pieces.read(index, tile, &ids);
            pages += 1;
        }
        assert!(pages > 0 && pieces.admins.len() > 1);
        let file = std::fs::File::create(std::env::var_os("WWO_FLAG_AUDIT_OUTPUT").expect("WWO_FLAG_AUDIT_OUTPUT")).unwrap();
        let mut out = std::io::BufWriter::new(file);
        writeln!(out, "piece,admin_id,region,registered_polity,opening_controller_visual,display_polity,final_visual,west,south,east,north").unwrap();
        for (piece, (&admin, bounds)) in pieces.admins.iter().zip(&pieces.bounds).enumerate().skip(1) {
            let area = &world.admin[world.fixed_admin_index(AdminId::from_pixel(admin).unwrap()).unwrap()];
            let i = LEGACY_PALETTE_BYTES + usize::from(admin) * ADMIN_PALETTE_ROW_BYTES;
            let slot = usize::from(palette[i + 3]);
            let (polity, key) = slot.checked_sub(1).map(|index| {
                let r = art.record(index);
                (r.id.as_str(), if r.active("1900-01-01") { r.visual.as_str() } else { "" })
            }).unwrap_or(("", ""));
            let registered = area.registered_polity_id().unwrap_or("");
            let controller = u32::from_le_bytes(palette[i + 4..i + 8].try_into().unwrap()) as usize;
            let live = controller.checked_sub(1).map(|n| world.polities[n].id.as_str()).unwrap_or("");
            let prior = if old_controller.get(registered) != Some(&"") && live.is_empty() {
                old_controller.get(registered).copied().unwrap_or("")
            } else { live };
            let previous = old_art.get(prior).copied().unwrap_or("");
            if let Some(index) = world.polities.iter().position(|p| p.id == registered && p.status == "sovereign"
                && p.id != "british_isles_1900" && p.active("1900-01-01")) {
                assert_ne!(key, "uk_union_1801", "piece {piece}, {}", area.id);
                if live.is_empty() || live == registered {
                    assert_eq!(key, art.record(index).visual, "piece {piece}, {}", area.id);
                }
            }
            let [west, south, east, north] = bounds;
            writeln!(out, "{piece},{admin},{},{registered},{previous},{polity},{key},{west},{south},{east},{north}", area.id).unwrap();
        }
        out.flush().unwrap();
        println!("Audited {pages} published pages, {} fixed pieces", pieces.admins.len() - 1);
    }
}
