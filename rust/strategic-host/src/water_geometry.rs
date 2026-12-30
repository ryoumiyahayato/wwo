//! CPU queries against the same QWG shoreline geometry used by the renderer.
//! Pages are read on demand; political pixels are never treated as land evidence.
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::Mutex,
};

pub const WATER_COLUMNS: usize = 256;
pub const WATER_ROWS: usize = 128;
pub const WATER_PAGES: usize = WATER_COLUMNS * WATER_ROWS;
pub const MAX_PAGE_BYTES: u64 = 3 * 1024 * 1024;
const PAGE_DEGREES: f64 = 360. / WATER_COLUMNS as f64;
const QUANTIZATION: f64 = 65_472.;
const CACHED_PAGES: usize = 8;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn valid_water_page(words: &[u32]) -> bool {
    let Some(cells) = words.get(..64) else { return false };
    cells.iter().all(|&entry| {
        if entry <= 3 { return entry != 0; }
        let start = entry as usize - 4;
        let Some(header) = words.get(start..start + 10) else { return false };
        start >= 64 && header[1] == 10
            && start.checked_add(header[9] as usize).is_some_and(|end| end <= words.len())
            && header[1..].windows(2).all(|offsets| {
                offsets[1].checked_sub(offsets[0]).is_some_and(|size| size % 3 == 0)
            })
    })
}

/// QWG page coordinates run east and north from zero to one.
pub fn page_point_is_water(words: &[u32], [qx, qy]: [f64; 2]) -> Option<bool> {
    page_point_class(words, [qx, qy]).map(|class| class > 1)
}

/// Same area classes as the QWG directory and globe shader (dry, sea, inland).
pub fn page_point_class(words: &[u32], [qx, qy]: [f64; 2]) -> Option<u32> {
    if !(0. ..=1.).contains(&qx) || !(0. ..=1.).contains(&qy) { return None; }
    let cell = ((qy * 8.) as usize).min(7) * 8 + ((qx * 8.) as usize).min(7);
    let start = *words.get(cell)? as usize;
    if start <= 3 { return (start != 0).then_some(start as u32); }
    let at = start - 4;
    let band = ((qy * 64.) as usize).min(63) % 8;
    let mut bits = *words.get(at)?;
    let first = at + *words.get(at + band + 1)? as usize;
    let end = at + *words.get(at + band + 2)? as usize;
    let [px, py] = [qx * QUANTIZATION, qy * QUANTIZATION];
    for edge in words.get(first..end)?.chunks_exact(3) {
        let (ay, by) = ((edge[0] >> 16) as f64, (edge[1] >> 16) as f64);
        if ay <= py && py < by {
            let (ax, bx) = ((edge[0] & 65535) as f64, (edge[1] & 65535) as f64);
            if px < ax + (bx - ax) * (py - ay) / (by - ay) { bits ^= edge[2]; }
        }
    }
    Some(if bits >> 4 != 0 { 2 + (bits & 1) }
        else if bits & 8 != 0 { 3 }
        else if bits & 4 != 0 { 1 }
        else if bits & 2 != 0 { 3 }
        else { 2 - (bits & 1) })
}

struct Source {
    file: File,
    pages: VecDeque<(usize, Vec<u32>)>,
}

pub struct WaterGeometry {
    classes: Vec<u8>,
    offsets: Vec<u64>,
    source: Mutex<Source>,
}

impl WaterGeometry {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let mut header = vec![0; 8 + (WATER_PAGES + 1) * 8];
        file.read_exact(&mut header)?;
        let mut classes = vec![0; WATER_PAGES];
        file.read_exact(&mut classes)?;
        let offsets: Vec<_> = header[8..].chunks_exact(8)
            .map(|bytes| u64::from_le_bytes(bytes.try_into().unwrap())).collect();
        if &header[..8] != b"WWOWAT01"
            || offsets[0] != (header.len() + classes.len()) as u64
            || offsets[WATER_PAGES] != length
            || classes.iter().enumerate().any(|(index, &class)| {
                let size = offsets[index + 1].checked_sub(offsets[index]);
                !matches!((class, size), (1..=3, Some(0)))
                    && !(class == 0 && size.is_some_and(|n| (256..=MAX_PAGE_BYTES).contains(&n) && n % 4 == 0))
            })
        {
            return Err(invalid("invalid QWG water geometry index"));
        }
        Ok(Self { classes, offsets, source: Mutex::new(Source { file, pages: VecDeque::new() }) })
    }

    fn with_page<T>(&self, index: usize, query: impl FnOnce(&[u32]) -> io::Result<T>) -> io::Result<T> {
        let mut source = self.source.lock().map_err(|_| io::Error::other("QWG page reader unavailable"))?;
        if let Some(position) = source.pages.iter().position(|(key, _)| *key == index) {
            let cached = source.pages.remove(position).unwrap();
            source.pages.push_back(cached);
        } else {
            let range = self.offsets[index]..self.offsets[index + 1];
            let mut bytes = vec![0; (range.end - range.start) as usize];
            source.file.seek(SeekFrom::Start(range.start))?;
            source.file.read_exact(&mut bytes)?;
            let words: Vec<_> = bytes.chunks_exact(4)
                .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap())).collect();
            if !valid_water_page(&words) { return Err(invalid("invalid QWG water geometry page")); }
            if source.pages.len() == CACHED_PAGES { source.pages.pop_front(); }
            source.pages.push_back((index, words));
        }
        query(&source.pages.back().unwrap().1)
    }

    pub fn point_is_land(&self, [lon, lat]: [f64; 2]) -> io::Result<bool> {
        if !(-180. ..=180.).contains(&lon) || !(-90. ..=90.).contains(&lat) {
            return Err(invalid("invalid water geometry query position"));
        }
        let x = (lon + 180.).rem_euclid(360.) / PAGE_DEGREES;
        let y = ((90. - lat) / PAGE_DEGREES).min(WATER_ROWS as f64 - f64::EPSILON * 128.);
        let index = y as usize * WATER_COLUMNS + x as usize;
        if self.classes[index] != 0 { return Ok(self.classes[index] == 1); }
        self.with_page(index, |words| page_point_is_water(words, [x.fract(), (1. - y.fract()).min(1. - f64::EPSILON)])
            .map(|wet| !wet).ok_or_else(|| invalid("invalid QWG point query")))
    }

    // Enclose a manoeuvre in a spherical cap. In every touched QWG cell,
    // require open sea and no coastline in the latitude strip. The latter
    // also excludes islands inside the cap and omitted horizontal edges.
    pub fn open_sea_cap(&self, [lon, lat]: [f64; 2], radians: f64) -> io::Result<bool> {
        let dy = radians.to_degrees();
        if !(dy > 0. && lat.abs() + dy < 90.) { return Ok(false); }
        let dx = dy / (lat.abs() + dy).to_radians().cos();
        let cell = PAGE_DEGREES / 8.;
        let south = (90. + lat - dy) / cell;
        let north = (90. + lat + dy) / cell;
        let west = (180. + lon - dx) / cell;
        let east = (180. + lon + dx) / cell;
        if !(east - west < 8. && south > 0. && north < (8 * WATER_ROWS) as f64) {
            return Ok(false);
        }
        for y in south.floor() as usize..=north.floor() as usize {
            let row = WATER_ROWS - 1 - y / 8;
            for col in west.floor() as i32..=east.floor() as i32 {
                let x = col.rem_euclid((8 * WATER_COLUMNS) as i32) as usize;
                let index = row * WATER_COLUMNS + x / 8;
                match self.classes[index] {
                    2 => continue,
                    0 => {}
                    _ => return Ok(false),
                }
                let clear = self.with_page(index, |words| {
                    let entry = words[(y % 8) * 8 + x % 8] as usize;
                    if entry <= 3 { return Ok(entry == 2); }
                    let at = entry - 4;
                    let low = south.max(y as f64) / 8. - (y / 8) as f64;
                    let high = north.min(y as f64 + 1.) / 8. - (y / 8) as f64;
                    let middle = [(x % 8) as f64 / 8. + 1. / 16., (low + high) * 0.5];
                    if page_point_class(words, middle) != Some(2) { return Ok(false); }
                    Ok(words[at + 10..at + words[at + 9] as usize].chunks_exact(3).all(|edge| {
                        let a = (edge[0] >> 16) as f64;
                        let b = (edge[1] >> 16) as f64;
                        a.max(b) < low * QUANTIZATION || a.min(b) > high * QUANTIZATION
                    }))
                })?;
                if !clear { return Ok(false); }
            }
        }
        Ok(true)
    }

    /// Check the entire geographic segment, including every intersected QWG
    /// cell and shoreline edge. Endpoints or spaced samples alone miss straits.
    pub fn land_segment(&self, start: [f64; 2], end: [f64; 2]) -> io::Result<bool> {
        self.segment_matches(start, end, false)
    }

    /// Complementary shoreline test for the *whole* ship track, not just its endpoints.
    pub fn water_segment(&self, start: [f64; 2], end: [f64; 2]) -> io::Result<bool> {
        self.segment_matches(start, end, true)
    }

    fn segment_matches(&self, start: [f64; 2], end: [f64; 2], water: bool) -> io::Result<bool> {
        if self.point_is_land(start)? == water || self.point_is_land(end)? == water { return Ok(false); }
        let dlon = (end[0] - start[0] + 180.).rem_euclid(360.) - 180.;
        let from = [(start[0] + 180.) / PAGE_DEGREES, (90. - start[1]) / PAGE_DEGREES];
        let delta = [dlon / PAGE_DEGREES, (start[1] - end[1]) / PAGE_DEGREES];
        let mut cuts = vec![0., 1.];
        for axis in 0..2 {
            if delta[axis] == 0. { continue; }
            let low = (from[axis].min(from[axis] + delta[axis]) * 8.).floor() as i32 + 1;
            let high = (from[axis].max(from[axis] + delta[axis]) * 8.).ceil() as i32;
            for boundary in low..high {
                let t = (f64::from(boundary) / 8. - from[axis]) / delta[axis];
                if t > 0. && t < 1. { cuts.push(t); }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        for interval in cuts.windows(2) {
            let mid = (interval[0] + interval[1]) * 0.5;
            let x = from[0] + delta[0] * mid;
            let y = from[1] + delta[1] * mid;
            let page_x = x.floor();
            let page_y = y.floor().clamp(0., WATER_ROWS as f64 - 1.);
            let index = page_y as usize * WATER_COLUMNS + (page_x as i32).rem_euclid(WATER_COLUMNS as i32) as usize;
            match self.classes[index] {
                1 if !water => continue,
                2 | 3 if water => continue,
                1..=3 => return Ok(false),
                _ => {}
            }
            let point = |t| [from[0] + delta[0] * t - page_x, 1. - (from[1] + delta[1] * t - page_y)];
            if !self.with_page(index, |words| cell_segment_matches(words, point(interval[0]), point(interval[1]), water))? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn cell_segment_matches(words: &[u32], a: [f64; 2], b: [f64; 2], water: bool) -> io::Result<bool> {
    let midpoint = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let cell = ((midpoint[1] * 8.) as usize).min(7) * 8 + ((midpoint[0] * 8.) as usize).min(7);
    let entry = words[cell] as usize;
    if entry <= 3 { return Ok(entry != 0 && (entry != 1) == water); }
    let at = entry - 4;
    let from = a.map(|v| v * QUANTIZATION);
    let delta = [(b[0] - a[0]) * QUANTIZATION, (b[1] - a[1]) * QUANTIZATION];
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let mut cuts = vec![0., 1.];
    for edge in words[at + words[at + 1] as usize..at + words[at + 9] as usize].chunks_exact(3) {
        let p = [(edge[0] & 65535) as f64, (edge[0] >> 16) as f64];
        let q = [(edge[1] & 65535) as f64, (edge[1] >> 16) as f64];
        // QWG omits horizontal edges from its parity rays. Their endpoints
        // survive on the adjacent edges, so split at those latitudes too.
        // Otherwise a narrow east-west channel could lie between all samples.
        if delta[1] != 0. {
            for y in [p[1], q[1]] {
                let t = (y - from[1]) / delta[1];
                if t > 0. && t < 1. { cuts.push(t); }
            }
        }
        let line = [q[0] - p[0], q[1] - p[1]];
        let offset = [p[0] - from[0], p[1] - from[1]];
        let divisor = cross(delta, line);
        if divisor == 0. { continue; }
        let t = cross(offset, line) / divisor;
        let u = cross(offset, delta) / divisor;
        if (0. ..=1.).contains(&t) && (0. ..=1.).contains(&u) { cuts.push(t); }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    for interval in cuts.windows(2) {
        let t = (interval[0] + interval[1]) * 0.5;
        let point = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        if page_point_is_water(words, point) != Some(water) { return Ok(false); }
    }
    Ok(true)
}
