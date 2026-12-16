//! Cold P77 joins. No simulation writes and no per-frame file access.
use super::*;
use flate2::read::GzDecoder;
use serde::{de::DeserializeOwned, Deserialize};
use std::io::{BufRead, BufReader};

pub(super) const VILLAGE_MPP: f64 = 5000. / camera::SCALE_TARGET_PIXELS;

#[derive(Default)]
pub(super) struct Layout {
    pub(super) anchor: Geo,
    pub(super) villages: Vec<Geo>,
    pub(super) gates: Vec<(Geo, DVec2)>,
}
#[derive(Deserialize)]
struct Cluster {
    city_key: String,
    lon_lat: Vec<Geo>,
}
#[derive(Deserialize)]
struct Node {
    anchor_lon_lat: Geo,
    members: Vec<Member>,
    node_id: String,
}
#[derive(Deserialize)]
struct Member {
    kind: String,
    id: String,
}
#[derive(Deserialize)]
pub(crate) struct Leg {
    corridor_from: String,
    corridor_to: String,
    leg: usize,
    mode: String,
    edge_id: String,
    grade_1900: Option<u8>,
    lon_lat: Vec<Geo>,
}

fn rows<T: DeserializeOwned>(bytes: &[u8]) -> impl Iterator<Item = io::Result<T>> + '_ {
    BufReader::new(GzDecoder::new(bytes))
        .lines()
        .map(|line| Ok(serde_json::from_str(&line?)?))
}

pub(super) fn layouts() -> io::Result<(BTreeMap<String, Layout>, BTreeMap<String, String>)> {
    let mut owners = BTreeMap::new();
    let mut result = BTreeMap::new();
    for row in rows::<Node>(include_bytes!(
        "../../../../data/world_map/corridors_1900/nodes.jsonl.gz"
    )) {
        let node = row?;
        for member in node.members.into_iter().filter(|m| m.kind == "city") {
            owners
                .entry(node.node_id.clone())
                .or_insert_with(|| member.id.clone());
            if result
                .insert(
                    member.id,
                    Layout {
                        anchor: node.anchor_lon_lat,
                        ..Default::default()
                    },
                )
                .is_some()
            {
                return Err(invalid("duplicate P77 city"));
            }
        }
    }
    for row in rows::<Cluster>(include_bytes!(
        "../../../../data/world_map/corridors_1900/villages_deterministic.jsonl.gz"
    )) {
        let row = row?;
        let layout = result
            .get_mut(&row.city_key)
            .ok_or_else(|| invalid(&row.city_key))?;
        if !layout.villages.is_empty() {
            return Err(invalid("duplicate village group"));
        }
        layout.villages = row.lon_lat;
    }
    if result.len() != 1662 || result.values().map(|r| r.villages.len()).sum::<usize>() != 5895 {
        return Err(invalid("incomplete P77 settlement join"));
    }
    Ok((result, owners))
}

/// Keyed by the transport segment ID (or synthetic P77 edge ID).
/// Grade is read when rebuilding the cached ground. Live density/closures
/// can be projected from formal_freight and detention without owning them.
pub(crate) trait CorridorState {
    fn grade(&self, _edge: &str, opening: u8) -> u8 {
        opening
    }
    fn density(&self, _edge: &str) -> f64 {
        1.
    }
}
pub(crate) struct Opening;
impl CorridorState for Opening {}
impl CorridorState for TransportNetwork {
    fn density(&self, edge: &str) -> f64 {
        if self
            .availability(edge)
            .is_some_and(|a| a.open && a.capacity_units > 0)
        {
            1.
        } else {
            0.
        }
    }
}

// Adjacent chords share endpoints. A bucket stores runs into that vertex stream,
// not copies of the chords. High two bits hold the grade, low 30 the metre chainage.
pub(crate) fn encode(
    words: &mut Vec<u32>,
    state: &dyn CorridorState,
    legs: Vec<Leg>,
) -> io::Result<()> {
    let base = words.len();
    words[360 * 180] = base as u32;
    words.resize(base + 360 * 180, 0);
    let mut count = 0;
    let mut bins = std::collections::BTreeMap::<(usize, usize), Vec<(u32, u32)>>::new();
    for leg in legs {
        let grade = state.grade(
            &leg.edge_id,
            leg.grade_1900.ok_or_else(|| invalid(&leg.edge_id))?,
        );
        if grade > 3 {
            return Err(invalid("bad road grade"));
        }
        let mut distance = 0.;
        for (i, &[x, y]) in leg.lon_lat.iter().enumerate() {
            let segment = words.len() as u32;
            words.extend([
                (x as f32).to_bits(),
                (y as f32).to_bits(),
                (u32::from(grade) << 30) | (distance as u32),
            ]);
            let Some(&[u, v]) = leg.lon_lat.get(i + 1) else {
                break;
            };
            count += 1;
            let cos = y.abs().max(v.abs()).to_radians().cos().max(0.05);
            distance += ((u - x) * cos).hypot(v - y) * 111195.;
            // Include the outer shoulder of a parallel road at the largest active scale.
            let dx = 0.003 / cos;
            let cell = |f: f64| (f * 16.).floor() as i32;
            for j in cell(y.min(v) - 0.003)..=cell(y.max(v) + 0.003) {
                for i in cell(x.min(u) - dx)..=cell(x.max(u) + dx) {
                    let col = (i + 2880).rem_euclid(5760) as usize;
                    let row = (j + 1440).clamp(0, 2879) as usize;
                    let degree = base + (row / 16) * 360 + col / 16;
                    let runs = bins
                        .entry((degree, (row % 16) * 16 + col % 16))
                        .or_default();
                    if let Some((_, end)) = runs.last_mut().filter(|r| r.1 == segment) {
                        *end += 3;
                    } else {
                        runs.push((segment, segment + 3));
                    }
                }
            }
        }
    }
    // Sixteen row masks and a compact list replace 256 mostly empty offsets.
    let mut row_sizes = BTreeMap::new();
    for &(degree, cell) in bins.keys() {
        *row_sizes.entry((degree, cell / 16)).or_insert(0usize) += 1;
    }
    let mut row_at = 0;
    let mut previous = None;
    for ((degree, cell), runs) in bins {
        if words[degree] == 0 {
            words[degree] = words.len() as u32;
            words.resize(words.len() + 16, 0);
        }
        let row = words[degree] as usize + cell / 16;
        if previous != Some(row) {
            previous = Some(row);
            row_at = words.len();
            words[row] = ((row_at - words[degree] as usize) as u32) << 16;
            words.resize(row_at + row_sizes[&(degree, cell / 16)], 0);
        }
        if row_at - words[degree] as usize > 65535 {
            return Err(invalid("road row overflow"));
        }
        let head = row_at + (words[row] & 65535).count_ones() as usize;
        words[row] |= 1 << (cell % 16);
        words[head] = words.len() as u32;
        let at = words.len();
        words.push(0);
        for (mut start, end) in runs {
            while start < end {
                let n = ((end - start) / 3).min(1023);
                words.push(start | n << 22);
                start += n * 3;
            }
        }
        words[at] = (words.len() - at - 1) as u32;
    }
    if words.len() >= 1 << 22 {
        return Err(invalid("road address overflow"));
    }
    encode_fields(words);
    eprintln!(
        "P77 land segments={count} district+road words={}",
        words.len()
    );
    Ok(())
}

// HYDE 3.2.1, 1900. Keep native 5 arc-minute cells. A zero directory entry
// covers a whole empty degree. Each occupied cell has 3 intensity bits and
// one rice flag. No second map texture or per-frame resource queries.
fn encode_fields(words: &mut Vec<u32>) {
    use wwo_map_lab::resource_geography::agriculture::{CellId, Field};
    let start = words.len();
    words[64801] = start as u32;
    words.resize(start + 64800, 0);
    for y in 0..180 {
        for x in 0..360 {
            let mut tile = [0u32; 18];
            for i in 0..144 {
                let ll = [
                    x as f64 - 180. + ((i % 12) as f64 + 0.5) / 12.,
                    90. - y as f64 - ((i / 12) as f64 + 0.5) / 12.,
                ];
                let id = CellId::at(ll).unwrap();
                let crop = id.hectares(Field::Cropland).unwrap_or(0.);
                let pasture = id.hectares(Field::Pasture).unwrap_or(0.);
                let share = (crop + pasture * 0.60) / id.area_ha() as f32;
                if share < 0.008 {
                    continue;
                }
                let rice = crop > 0. && id.hectares(Field::Rice).unwrap_or(0.) > crop * 0.16;
                let intensity = (share.sqrt() * 8.).ceil().min(7.) as u32;
                tile[i / 8] |= (intensity | (rice as u32) << 3) << ((i % 8) * 4);
            }
            if tile.iter().any(|&w| w != 0) {
                words[start + y * 360 + x] = words.len() as u32;
                words.extend(tile);
            }
        }
    }
}

pub(super) struct Route {
    pub(super) ends: [String; 2],
    pub(super) rail: bool,
    pub(super) legs: Vec<Leg>,
}

pub(super) fn routes() -> io::Result<Vec<Route>> {
    let mut by_id = BTreeMap::<String, Vec<Leg>>::new();
    let mut count = 0;
    for row in rows::<Leg>(include_bytes!(
        "../../../../data/world_map/corridors_1900/corridors.jsonl.gz"
    )) {
        let leg = row?;
        if leg.mode == "land" {
            count += leg.lon_lat.len() - 1;
            by_id.entry(leg.edge_id.clone()).or_default().push(leg);
        }
    }
    // Validate source completeness before trimming urban approaches.
    let manifest: Value = serde_json::from_str(include_str!(
        "../../../../data/world_map/corridors_1900/manifest.json"
    ))?;
    if manifest["land_segments"] != count || manifest["wet_land_segments"] != 0 {
        return Err(invalid("incomplete land corridor data"));
    }
    let mut result = Vec::new();
    for mut legs in by_id.into_values() {
        legs.sort_by_key(|l| l.leg);
        let first = &legs[0];
        let ends = [first.corridor_from.clone(), first.corridor_to.clone()];
        let rail = first.grade_1900.ok_or_else(|| invalid(&first.edge_id))? >= 2;
        result.push(Route { legs, ends, rail });
    }
    result.sort_by_key(|r| !r.rail);
    Ok(result)
}

impl Route {
    pub(super) fn reverse(&mut self) {
        self.legs.reverse();
        for leg in &mut self.legs {
            leg.lon_lat.reverse();
        }
    }

    pub(super) fn origin(&self) -> DVec3 {
        radial(self.legs[0].lon_lat[0])
    }

    // Candidate points are on dry chords. Split legs at ferries stay separate.
    pub(super) fn approaches(&self, center: DVec3, target: f64) -> Vec<(usize, usize, Geo, Geo)> {
        let origin = radial(self.legs[0].lon_lat[0]);
        let last = radial(*self.legs.last().unwrap().lon_lat.last().unwrap());
        let limit = (origin.distance(last) * EARTH * 0.44).min(target * 1.8 + 1300.);
        let mut points = Vec::new();
        'legs: for (i, leg) in self.legs.iter().enumerate() {
            for (j, w) in leg.lon_lat.windows(2).enumerate() {
                let n = ((radial(w[0]).distance(radial(w[1])) * EARTH / 100.).ceil() as usize)
                    .clamp(1, 256);
                for k in 0..n {
                    let t = k as f64 / n as f64;
                    let p = std::array::from_fn(|a| w[0][a] + (w[1][a] - w[0][a]) * t);
                    let dist = origin.distance(radial(p)) * EARTH;
                    if dist > limit {
                        break 'legs;
                    }
                    points.push((i, j, p, w[1]));
                }
            }
        }
        let score = |p: Geo| (center.distance(radial(p)) * EARTH - target).abs();
        points.sort_by(|a, b| score(a.2).total_cmp(&score(b.2)));
        points
    }
    pub(super) fn frontage(&self, range: f64) -> Vec<Geo> {
        let mut points = Vec::new();
        let first = radial(self.legs[0].lon_lat[0]);
        for leg in &self.legs {
            for w in leg.lon_lat.windows(2) {
                let n =
                    ((radial(w[0]).distance(radial(w[1])) * EARTH / 125.).ceil() as usize).max(1);
                for k in 0..n {
                    let p = std::array::from_fn(|i| {
                        w[0][i] + (w[1][i] - w[0][i]) * k as f64 / n as f64
                    });
                    if first.distance(radial(p)) * EARTH > range {
                        return points;
                    }
                    points.push(p);
                }
            }
        }
        points
    }
    pub(super) fn trim(&mut self, i: usize, j: usize, p: Geo) {
        self.legs.drain(..i);
        let line = &mut self.legs[0].lon_lat;
        line.drain(..j);
        line[0] = p;
    }
}
