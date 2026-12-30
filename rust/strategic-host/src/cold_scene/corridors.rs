//! Cold P77 joins. No simulation writes and no per-frame file access.
use super::*;
use flate2::read::GzDecoder;
use serde::{de::DeserializeOwned, Deserialize};
use std::io::{BufRead, BufReader};

pub(super) const VILLAGE_MPP: f64 = 6250. / camera::SCALE_TARGET_PIXELS;

#[derive(Default)]
pub(super) struct Layout {
    pub(super) anchor: Geo,
    pub(super) villages: Vec<Geo>,
    pub(super) gates: Vec<(Geo, DVec2, bool)>,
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
    pub(super) edge_id: String,
    grade_1900: Option<u8>,
    pub(super) lon_lat: Vec<Geo>,
}

impl Leg {
    // Local streets share the ground index, without creating transport links.
    pub(super) fn avenue(city: &str, leg: usize, points: [Geo; 2]) -> Self {
        Self {
            corridor_from: city.into(),
            corridor_to: city.into(),
            leg,
            mode: "land".into(),
            edge_id: format!("avenue:{city}"),
            grade_1900: Some(1),
            lon_lat: points.into(),
        }
    }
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
    fn flow(&self, _edge: &str) -> super::live_traffic::Flow {
        Default::default()
    }
}
pub(crate) struct Opening;
impl CorridorState for Opening {}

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
// covers a whole empty degree. Store square-root area fractions to retain
// sparse cultivation, plus the share of cropland planted with rice.
fn field_byte(crop: f32, pasture: f32, rice: f32, area: f32) -> u32 {
    let fraction = |ha: f32| ((ha / area).clamp(0., 1.).sqrt() * 7.).round() as u32;
    let paddy = if crop > 0. {
        ((rice / crop).clamp(0., 1.) * 3.).round() as u32
    } else {
        0
    };
    fraction(crop) | (fraction(pasture) << 3) | (paddy << 6)
}

#[test]
fn field_byte_separates_cropland_pasture_and_rice() {
    assert_eq!(field_byte(0., 0., 8., 100.), 0);
    assert_eq!(field_byte(0., 100., 0., 100.), 7 << 3);
    assert_eq!(field_byte(100., 0., 0., 100.), 7);
    assert_eq!(field_byte(25., 1., 25., 100.), 4 | (1 << 3) | (3 << 6));
}

fn encode_fields(words: &mut Vec<u32>) {
    use wwo_map_lab::resource_geography::agriculture::{CellId, Field};
    let start = words.len();
    words[64801] = start as u32;
    words.resize(start + 64800, 0);
    for y in 0..180 {
        for x in 0..360 {
            let mut tile = [0u32; 36];
            for i in 0..144 {
                let ll = [
                    x as f64 - 180. + ((i % 12) as f64 + 0.5) / 12.,
                    90. - y as f64 - ((i / 12) as f64 + 0.5) / 12.,
                ];
                let id = CellId::at(ll).unwrap();
                let crop = id.hectares(Field::Cropland).unwrap_or(0.);
                let pasture = id.hectares(Field::Pasture).unwrap_or(0.);
                let rice = id.hectares(Field::Rice).unwrap_or(0.);
                let cell = field_byte(crop, pasture, rice, id.area_ha() as f32);
                tile[i / 4] |= cell << ((i % 4) * 8);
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

#[derive(Deserialize)]
struct Binding {
    edge_id: String,
    leg: usize,
}

#[derive(Deserialize)]
struct Bridge {
    #[serde(flatten)]
    main: Binding,
    #[serde(default)]
    shared_edges: Vec<Binding>,
    bridge_id: String,
    banks_lon_lat: [Geo; 2],
    lon: f64,
    lat: f64,
    bearing_deg: f64,
    span_meters: f64,
}

#[derive(Default)]
pub(super) struct Crossings {
    pub(super) models: Vec<Pose>,
    pub(super) avenues: Vec<Pose>,
    bindings: BTreeMap<String, BTreeMap<usize, ([Geo; 2], f64)>>,
}

impl Crossings {
    pub(super) fn read(catalog: &Catalog) -> io::Result<Self> {
        let mut out = Self::default();
        for row in rows::<Bridge>(include_bytes!(
            "../../../../data/world_map/corridors_1900/bridges_1900.jsonl.gz"
        )) {
            let b = row?;
            let asset = catalog.get(&b.bridge_id)?;
            let deck = catalog.0[b.bridge_id.as_str()].1["deck_y"]
                .as_f64()
                .ok_or_else(|| invalid("bridge deck"))?;
            let (east, north) = b.bearing_deg.to_radians().sin_cos();
            // Preserve the surveyed endpoints. Cap width and height separately
            // on long spans so a viaduct never becomes a wall across a valley.
            let scale = b.span_meters / 12.;
            let height = scale.min(19.);
            out.models.push(Pose {
                scale,
                roof: height / scale,
                pigment: BRIDGE,
                ..Pose::ground(asset, [b.lon, b.lat], DVec2::new(east, north), 145.)
            });
            for key in std::iter::once(b.main).chain(b.shared_edges) {
                out.bindings
                    .entry(key.edge_id)
                    .or_default()
                    .insert(key.leg, (b.banks_lon_lat, deck * height));
            }
        }
        eprintln!("P78 bridge placements={}", out.models.len());
        Ok(out)
    }

    // A ferry is traversable on the map only when this exact pair of dry
    // ends matches a bound bridge, either way.
    fn bridge_between(&self, a: &Leg, b: &Leg) -> Option<f64> {
        if b.leg != a.leg + 2 { return None; }
        let (banks, height) = self.bindings.get(&a.edge_id)?.get(&(a.leg + 1))?;
        let from = *a.lon_lat.last()?;
        let to = b.lon_lat[0];
        let same = |x, y| radial(x).distance(radial(y)) * EARTH < 2.;
        ((same(from, banks[0]) && same(to, banks[1]))
            || (same(from, banks[1]) && same(to, banks[0]))).then_some(*height)
    }

    // Use all dry pieces after both station trims, including the shorter
    // pieces that are unsuitable for a train's turn-around.
    pub(super) fn overview_rails(&self, legs: &[Leg], scene: &mut crate::transport_scene::TransportScene) {
        for group in legs.chunk_by(|a, b| a.edge_id == b.edge_id) {
            if group[0].grade_1900.unwrap_or(0) < 2 { continue; }
            // Preserve the exact bank-to-bank span, but expose both joins as
            // part boundaries so a freight heading never looks across a deck.
            let decks: Vec<_> = group.windows(2).map(|pair| {
                self.bridge_between(&pair[0], &pair[1])?;
                Some([*pair[0].lon_lat.last()?, pair[1].lon_lat[0]])
            }).collect();
            let parts = group.iter().enumerate().flat_map(|(i, leg)| {
                let deck = decks.get(i).and_then(Option::as_ref).map(|d| d.as_slice());
                std::iter::once(leg.lon_lat.as_slice()).chain(deck)
            }).map(|points| points.iter().copied());
            scene.install_rail(&group[0].edge_id, parts);
        }
    }

    pub(super) fn rail_paths<'a>(
        &self, legs: &'a [Leg], departures: &std::collections::BTreeSet<&str>,
    ) -> BTreeMap<&'a str, traffic::Track> {
        let mut result = BTreeMap::new();
        for group in legs.chunk_by(|a, b| a.edge_id == b.edge_id) {
            if group[0].grade_1900.unwrap_or(0) < 2 {
                continue;
            }
            let id = group[0].edge_id.as_str();
            let mut path = traffic::Track::new(&group[0].lon_lat);
            let mut best = traffic::Track::new(&[]);
            let departure = departures.contains(id);
            for pair in group.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let from = *a.lon_lat.last().unwrap();
                let to = b.lon_lat[0];
                if let Some(height) = self.bridge_between(a, b) {
                    path.extend(&[from, to], height);
                    path.extend(&b.lon_lat, 0.);
                } else {
                    // A departure should stay on the station side of the
                    // first unbridged gap. Never jump across it to reach town.
                    if departure && path.length >= 2200. {
                        break;
                    }
                    if path.length > best.length {
                        best = path;
                    }
                    path = traffic::Track::new(&b.lon_lat);
                }
            }
            if path.length > best.length {
                best = path;
            }
            if best.length >= 2200. {
                result.insert(id, best);
            }
        }
        result
    }
}
