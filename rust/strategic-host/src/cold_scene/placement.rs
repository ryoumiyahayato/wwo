use super::*;
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
};
use wwo_map_lab::resource_geography::{Bounds, Development, Directory, LandGrid, ResourceType};

pub(super) const MAX_MPP: f64 = 25_000. / camera::SCALE_TARGET_PIXELS;
const CELL: f64 = 512.;
const LIMIT: usize = 65_536;

use crate::glb_cold_loader::SUPERCITIES;
const INNER_WIDTH: f64 = 272.;

pub(super) fn supercity(key: &str) -> bool {
    SUPERCITIES.iter().any(|row| row.0 == key)
}

pub(super) const LANDMARKS: [(&str, &str); 39] = [
    // americas-oceania-v1
    ("reba:chandler:202", "boston"),
    ("reba:chandler:231", "buenos_aires"),
    ("reba:chandler:561", "havana"),
    ("reba:chandler:804", "lima"),
    ("reba:chandler:910", "melbourne"),
    ("reba:chandler:921", "mexico_city"),
    ("reba:chandler:947", "montreal"),
    ("reba:chandler:1108", "philadelphia"),
    ("reba:chandler:1194", "rio_de_janeiro"),
    ("reba:chandler:1240", "san_francisco"),
    ("reba:chandler:1361", "sydney"),
    ("reba:chandler:1528", "washington"),
    // asia-v1
    ("reba:chandler:368", "delhi"),
    ("reba:chandler:249", "kolkata"),
    ("reba:chandler:958", "mumbai"),
    ("reba:chandler:984", "nanjing"),
    ("reba:chandler:1049", "osaka"),
    ("reba:chandler:1277", "seoul"),
    ("reba:chandler:1302", "singapore"),
    ("reba:chandler:1418", "tianjin"),
    ("reba:chandler:1545", "wuhan"),
    // east-europe-mena-v1
    ("reba:chandler:33", "alexandria"),
    ("reba:chandler:34", "algiers"),
    ("reba:chandler:91", "athens"),
    ("reba:chandler:111", "baghdad"),
    ("reba:chandler:229", "budapest"),
    ("reba:chandler:246", "cairo"),
    ("reba:chandler:257", "cape_town"),
    ("reba:chandler:647", "jerusalem"),
    ("reba:chandler:1139", "prague"),
    ("reba:chandler:1401", "tehran"),
    ("reba:chandler:1527", "warsaw"),
    // west-europe-v1
    ("reba:chandler:57", "amsterdam_landmark"),
    ("reba:chandler:227", "brussels_landmark"),
    ("reba:chandler:811", "lisbon_landmark"),
    ("reba:chandler:847", "madrid_landmark"),
    ("reba:chandler:886", "marseille_landmark"),
    ("reba:chandler:928", "milan_landmark"),
    ("reba:chandler:1501", "venice_landmark"),
];

fn landmark(key: &str) -> Option<&'static str> {
    LANDMARKS.iter().find(|row| row.0 == key).map(|row| row.1)
}

#[derive(Deserialize)]
pub(super) struct City {
    city_key: String,
    latitude: Option<f64>,
    longitude: Option<f64>,
    population_value: Option<u64>,
}

pub(super) fn opening_cities() -> io::Result<Vec<City>> {
    let bytes = include_bytes!("../../../../data/historical_population_1900/cities_1900.jsonl.gz");
    let mut cities = Vec::new();
    for line in BufReader::new(GzDecoder::new(&bytes[..])).lines() {
        let row: City = serde_json::from_str(&line?)?;
        // Missing geocodes are not evidence for a provincial capital location.
        if row.latitude.is_some() && row.longitude.is_some() && row.population_value.is_some() {
            cities.push(row);
        }
    }
    cities.sort_by_key(|c| {
        (
            !supercity(&c.city_key) && landmark(&c.city_key).is_none(),
            std::cmp::Reverse(c.population_value),
        )
    });
    Ok(cities)
}

// Broad visual kit regions, not an attribution of individual ethnicities.
fn kit([x, y]: Geo) -> &'static str {
    if (-170. ..-32.).contains(&x) || x > 110. && y < -12. {
        "americas_frontier"
    } else if x >= 97. && (20. ..55.).contains(&y) {
        "east_asia"
    } else if x >= 64. && (-12. ..35.).contains(&y) {
        "south_southeast_asia"
    } else if x < 67. && (9. ..=42.).contains(&y) && (x >= 27. || y < 36.) {
        "islamic_mena"
    } else if x >= 15. && y >= 40. {
        "eastern_europe"
    } else {
        "western_europe"
    }
}

// The four population bands follow cities_1900. T1 is reserved for bespoke cores.
pub(super) fn tier(n: u64) -> u8 {
    match n {
        500_000.. => 2,
        200_000.. => 3,
        100_000.. => 4,
        _ => 5,
    }
}

// Read the same mip chain as historic_surface_level in landscape.wgsl.
// Retain only roof + court + work-yard area at level 2 until opening placement.
pub(crate) struct CityMask {
    bounds: [f64; 4],
    side: usize,
    built: Vec<u8>,
}

impl CityMask {
    pub(crate) fn read(bytes: &[u8]) -> Vec<Self> {
        let word = |i: usize| u32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap());
        (0..word(0) as usize)
            .map(|site| {
                let header = 1 + site * 6;
                let bounds = std::array::from_fn(|i| f64::from(f32::from_bits(word(header + i))));
                let base = word(header + 4) as usize;
                let side = base >> 2;
                let first = word(header + 5) as usize + 4 * (base * base - side * side) / 3;
                let built = (first..first + side * side)
                    .map(|i| {
                        let v = word(i);
                        ((v & 31) + ((v >> 5) & 31) + ((v >> 10) & 31)) as u8
                    })
                    .collect();
                Self {
                    bounds,
                    side,
                    built,
                }
            })
            .collect()
    }

    fn contains(&self, [x, y]: Geo) -> bool {
        let [w, s, e, n] = self.bounds;
        (w..e).contains(&x) && (s..n).contains(&y)
    }

    fn built_at(&self, [x, y]: Geo, pitch: f64) -> bool {
        let [w, s, e, n] = self.bounds;
        let dx = pitch * 0.5 / (111195. * y.to_radians().cos());
        let dy = pitch * 0.5 / 111195.;
        let texel = |u: f64| (u * self.side as f64).round().clamp(0., self.side as f64) as usize;
        let x0 = texel((x - w - dx) / (e - w));
        let x1 = texel((x - w + dx) / (e - w));
        let y0 = texel((n - y - dy) / (n - s));
        let y1 = texel((n - y + dy) / (n - s));
        let coverage: usize = (y0..y1)
            .map(|row| {
                self.built[row * self.side + x0..row * self.side + x1]
                    .iter()
                    .map(|&v| v as usize)
                    .sum::<usize>()
            })
            .sum();
        // About 19% recorded construction; a road alone cannot seed a district.
        coverage > 6 * (x1 - x0) * (y1 - y0)
    }
}

pub(super) fn local_block(catalog: &Catalog, p: Geo) -> io::Result<Asset> {
    catalog.get(street_kit(kit(p)))
}

fn street_kit(culture: &str) -> &'static str {
    match culture {
        "americas_frontier" => "block_americas",
        "east_asia" => "block_east_asia",
        "south_southeast_asia" => "block_south_se_asia",
        "islamic_mena" => "block_mena",
        "eastern_europe" => "block_east_europe",
        _ => "block_west_europe",
    }
}

// Rejection sampling in continuous metric space. Occupancy cells are
// only a neighbour index. Neither positions nor headings snap to them.
struct Stream(u32);
impl Stream {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / 4294967296.
    }
}

fn corridor(up: DVec3, (start, delta): (DVec3, DVec3)) -> f64 {
    let t = ((up - start).dot(delta) / delta.length_squared()).clamp(0., 1.);
    (start + t * delta).normalize().distance(up) * EARTH
}

// Use the physical oriented footprint at close range, so a long facade
// does not reserve an empty circle around its ends. The centre separation
// still enforces a variable Poisson disk even for very narrow meshes.
pub(super) fn separated(a: Pose, b: Pose) -> bool {
    let delta = (b.up - a.up) * EARTH;
    let half = |p: Pose| p.asset.extent() * p.scale;
    let (u, v) = (half(a), half(b));
    if delta.length_squared() < (0.88 * (u.x.max(u.z) + v.x.max(v.z))).powi(2) {
        return false;
    }
    let x = a.up.cross(a.forward);
    let y = b.up.cross(b.forward);
    [x, a.forward, y, b.forward].into_iter().any(|n| {
        let ra = u.x * x.dot(n).abs() + u.z * a.forward.dot(n).abs();
        let rb = v.x * y.dot(n).abs() + v.z * b.forward.dot(n).abs();
        delta.dot(n).abs() >= ra + rb + 2.
    })
}

pub(super) struct Plan<'a> {
    pub(super) catalog: &'a Catalog<'a>,
    water: &'a dyn Surface,
    pub(super) masks: &'a [CityMask],
    occupied: HashMap<[i32; 3], Vec<(DVec3, f64, Option<usize>)>>,
    pub(super) instances: Vec<Pose>,
    pub(super) landmarks: BTreeMap<&'a str, usize>,
    pub(super) elevation: Option<crate::terrain::ElevationSampler<'a>>,
    pub(super) ground: crate::terrain::CityGround,
    pub(super) placed: [usize; 5],
}

// Store and visit precisely the cells touched by the broad-phase box.
fn cells(p: DVec3, r: f64) -> [[i32; 3]; 2] {
    [-r, r].map(|offset| {
        ((p * EARTH + DVec3::splat(offset)) / CELL)
            .floor()
            .to_array()
            .map(|x| x as i32)
    })
}

impl<'a> Plan<'a> {
    pub(super) fn new(catalog: &'a Catalog<'a>, water: &'a dyn Surface) -> Self {
        Self {
            catalog,
            water,
            masks: &[],
            occupied: HashMap::new(),
            instances: Vec::new(),
            elevation: None,
            landmarks: BTreeMap::new(),
            placed: [0; 5],
            ground: Default::default(),
        }
    }
    pub(super) fn legacy(&mut self, place: Option<(usize, &str)>, p: Geo, r: f64) {
        if !place.is_some_and(|(_, id)| paired_city(id).is_some()) {
            self.reserve(p, r, None);
        }
    }

    // Circumscribed radii are intentionally conservative: no corner can
    // escape after rotation, including across the longitude seam.
    fn reserve(&mut self, p: Geo, r: f64, slot: Option<usize>) {
        let up = radial(p);
        let [[x, y, z], [u, v, w]] = cells(up, r);
        for i in x..=u {
            for j in y..=v {
                for k in z..=w {
                    self.occupied
                        .entry([i, j, k])
                        .or_default()
                        .push((up, r, slot));
                }
            }
        }
    }

    pub(super) fn vacant(&self, up: DVec3, r: f64) -> bool {
        self.fits(up, r, None)
    }

    fn fits(&self, up: DVec3, r: f64, plot: Option<Pose>) -> bool {
        let [[x, y, z], [u, v, w]] = cells(up, r);
        for i in x..=u {
            for j in y..=v {
                for k in z..=w {
                    if self.occupied.get(&[i, j, k]).is_some_and(|rows| {
                        rows.iter().any(|&(q, t, slot)| {
                            up.distance_squared(q) < ((r + t) / EARTH).powi(2)
                                && !plot
                                    .zip(slot)
                                    .is_some_and(|(a, i)| separated(a, self.instances[i]))
                        })
                    }) {
                        return false;
                    }
                }
            }
        }
        true
    }

    pub(super) fn place(
        &mut self,
        asset: Asset,
        p: Geo,
        axis: DVec2,
        mpp: f64,
    ) -> io::Result<bool> {
        self.place_scaled(asset, p, axis, mpp, 1.)
    }

    fn place_scaled(
        &mut self,
        asset: Asset,
        p: Geo,
        axis: DVec2,
        mpp: f64,
        scale: f64,
    ) -> io::Result<bool> {
        self.place_plot(asset, p, axis, mpp, scale, false, false)
    }

    fn place_plot(
        &mut self,
        asset: Asset,
        p: Geo,
        axis: DVec2,
        mpp: f64,
        scale: f64,
        landmark: bool,
        street: bool,
    ) -> io::Result<bool> {
        let size = asset.extent() * scale;
        let radius = size.x.hypot(size.z);
        let r = if landmark { radius * 1.02 } else { radius + 2. };
        let pose = Pose {
            scale,
            ..Pose::ground(asset, p, axis, mpp)
        };
        if self.instances.len() >= LIMIT
            || !self.fits(pose.up, r, street.then_some(pose))
            || !self.water.land(p)?
        {
            return Ok(false);
        }
        let a = axis * size.z;
        let b = axis.perp() * size.x;
        let [nw, ne, se, sw] = [a + b, a - b, -a - b, b - a].map(|v| shifted(p, v));
        // Trace shore intersections around the full footprint and diagonals.
        for (u, v) in [(nw, ne), (ne, se), (se, sw), (sw, nw), (nw, se), (ne, sw)] {
            if !self.water.clear(u, v, false)? {
                return Ok(false);
            }
        }
        if landmark {
            if let Some(dem) = &mut self.elevation {
                // Like city foundations, the chart uses the sampled anchor as its
                // local zero. Reject sites where the skirt would hang above a corner.
                let ground = dem.sample(p)?;
                let bottom = ground + f64::from(asset.bounds.min[1]) * scale;
                for corner in [nw, ne, se, sw] {
                    if dem.sample(corner)? < bottom {
                        return Ok(false);
                    }
                }
            }
        }
        self.reserve(p, r, street.then_some(self.instances.len()));
        self.instances.push(pose);
        Ok(true)
    }

    fn place_landmark(&mut self, key: &'static str, anchor: Geo, tier: u8) -> io::Result<Geo> {
        let asset = self.catalog.get(key)?;
        let span = |i: usize| f64::from(asset.bounds.max[i] - asset.bounds.min[i]);
        // One scale for all axes preserves proportions and the authored Y=0.
        let diagonal = 1800. * [0., 1.12, 1.05, 1., 0.95, 0.9][tier as usize];
        let scale = diagonal / span(0).hypot(span(2));
        // +Z faces south. Search closest first and rotate on narrow banks.
        for ring in 0..=24 {
            let steps = (ring * 6).max(1);
            for j in 0..steps {
                let angle = std::f64::consts::TAU * f64::from(j) / f64::from(steps);
                let p = shifted(anchor, DVec2::from_angle(angle) * f64::from(ring * 200));
                for axis in [-DVec2::Y, DVec2::X] {
                    if self.place_plot(asset, p, axis, MAX_MPP, scale, true, false)? {
                        self.landmarks.insert(key, self.instances.len() - 1);
                        return Ok(p);
                    }
                }
            }
        }
        Err(invalid(format!(
            "no dry landmark plot for {key} near {anchor:?}"
        )))
    }

    fn nearby(
        &mut self,
        key: &str,
        p: Geo,
        axis: DVec2,
        mpp: f64,
        search: f64,
    ) -> io::Result<Option<Geo>> {
        let asset = self.catalog.get(key)?;
        // A 28 m mine would occupy one pixel at minimum camera scale.
        // Try a readable miniature first, shrinking it on confined sites.
        let scales: &[f64] = if key.ends_with("_1900") {
            &[9., 5., 1.]
        } else {
            &[1.]
        };
        for &scale in scales {
            if self.place_scaled(asset, p, axis, mpp, scale)? {
                return Ok(Some(p));
            }
        }
        if search <= 0. {
            return Ok(None);
        }
        // Only a bounded landward correction. Never snap across a district.
        for i in 1..=36 {
            let delta = DVec2::from_angle(i as f64 * 2.399963) * search * (i as f64 / 36.).sqrt();
            let q = shifted(p, delta);
            for &scale in scales {
                if self.place_scaled(asset, q, axis, mpp, scale)? {
                    return Ok(Some(q));
                }
            }
        }
        Ok(None)
    }

    pub(super) fn sites(&mut self, allow: impl Fn(&str) -> bool) -> io::Result<()> {
        // Approximate historical sites; no modern base footprint inferred.
        for p in [
            [-5.3469, 36.1361],
            [121.249, 38.806],
            [103.81, 1.259],
            [14.518, 35.902],
            [45.037, 12.779],
        ] {
            self.nearby("coastal_star_fortress_1900", p, DVec2::Y, 160., 650.)?;
        }
        for p in [[14.5135, 35.884], [-1.109, 50.803], [139.664, 35.285]] {
            self.nearby("naval_drydock_base_1900", p, DVec2::X, 155., 650.)?;
        }
        for (name, p) in [
            ("kiel", [10.1468, 54.3687]),
            ("panama", [-79.922, 9.267]),
            ("suez", [32.296, 31.25]),
        ] {
            if allow(name) {
                self.nearby("canal_lock_gate_1900", p, DVec2::X, 170., 650.)?;
            }
        }
        // Forth Bridge, south abutment (1890).
        self.nearby(
            "grand_railway_bridge_1900",
            [-3.387, 55.99],
            DVec2::Y,
            155.,
            700.,
        )?;
        Ok(())
    }

    fn shore_axis(&self, p: Geo, radius: f64) -> io::Result<Option<DVec2>> {
        let mut normal = DVec2::ZERO;
        for j in 0..12 {
            let v = DVec2::from_angle(j as f64 * std::f64::consts::TAU / 12.);
            if !self.water.land(shifted(p, v * radius))? {
                normal += v;
            }
        }
        Ok((normal.length_squared() > 0.2).then(|| normal.normalize().perp()))
    }

    fn cores(&mut self, city: &str) -> io::Result<Vec<Geo>> {
        let mut anchors = Vec::new();
        for (&name, &(mut asset, meta)) in &self.catalog.0 {
            if meta["city_key"] != city || meta.get("anchor").is_none() {
                continue;
            }
            let p: Geo = serde_json::from_value(meta["anchor"].clone())?;
            asset.architecture = true;
            let block = local_block(self.catalog, p)?;
            let e = asset.extent();
            // Align the shorter sides of close neighbours along their
            // connecting line without shifting either manifest coordinate.
            let [east, north, up] = camera::frame(p).map(DVec3::from_array);
            let mut facing = None;
            let mut distance = INNER_WIDTH * 2.1;
            for (&other, &(_, row)) in &self.catalog.0 {
                if other == name || row["city_key"] != city || row.get("anchor").is_none() {
                    continue;
                }
                let q: Geo = serde_json::from_value(row["anchor"].clone())?;
                let delta = (radial(q) - up) * EARTH;
                if delta.length() < distance {
                    distance = delta.length();
                    let toward = DVec2::new(delta.dot(east), delta.dot(north)).normalize();
                    facing = Some(if e.z < e.x { toward } else { toward.perp() });
                }
            }
            let ratio = if facing.is_some() { 1.38 } else { 1.48 };
            let scale = INNER_WIDTH * ratio / (2. * e.x.max(e.z));
            let height = f64::from(block.bounds.max[1]) * INNER_WIDTH / 10.;
            let axis = facing
                .or(self.shore_axis(p, 330.)?)
                .unwrap_or_else(|| DVec2::from_angle(p[0].to_radians() * 0.7 - 1.4));
            // The anchor is authoritative even for bridges, islands and docks.
            // Limit the projected roof independently of the horizontal span.
            let pose = Pose {
                scale,
                roof: 1.53 * height / (f64::from(asset.bounds.max[1]) * scale),
                ..Pose::ground(asset, p, axis, MAX_MPP)
            };
            self.reserve(p, e.x.hypot(e.z) * scale, Some(self.instances.len()));
            self.landmarks.insert(name, self.instances.len());
            self.instances.push(pose);
            anchors.push(p);
        }
        if anchors.len() != 4 {
            return Err(invalid(format!("{city}: expected four exact anchors")));
        }
        Ok(anchors)
    }

    fn streets(
        &mut self,
        anchors: &[Geo],
        tier: u8,
        h: u32,
        axes: &traffic::Axes,
        factories: u32,
    ) -> io::Result<()> {
        let mut rng = Stream(h.max(1));
        let origin = camera::geographic(
            anchors
                .iter()
                .map(|&p| radial(p))
                .sum::<DVec3>()
                .normalize()
                .to_array(),
        );
        let [east, north, up] = camera::frame(origin).map(DVec3::from_array);
        let project = |v: DVec3| DVec2::new(east.dot(v), north.dot(v));
        let nodes: Vec<_> = anchors
            .iter()
            .map(|&p| project(radial(p) - up) * EARTH)
            .collect();
        let culture = kit(origin);
        let block = self.catalog.get(street_kit(culture))?;
        let homes = self.catalog.get(&format!("t5_{culture}_sparse_homes"))?;
        let suburb = self.catalog.get(&format!("t2_{culture}_suburb"))?;
        let compact = self.catalog.get(&format!("t4_{culture}_compact_block"))?;
        let workshop = self.catalog.get(&format!("t2_{culture}_workshop"))?;
        let factory = self.catalog.get(&format!("t2_{culture}_factory"))?;
        let merchant = self.catalog.get(&format!("t2_{culture}_core_commercial"))?;
        let station = self.catalog.get(&format!("t2_{culture}_railway_station"))?;
        let mut needs_station = true;
        let mut plants = factories.min(5);
        let radius = [0., 3650., 2500., 1560., 995., 665.][tier as usize];
        let mask = self.masks.iter().find(|m| tier == 1 && m.contains(origin));
        let spread = nodes.iter().map(|p| p.length()).fold(0., f64::max);
        let reach = spread + radius * 1.85;
        let lines: Vec<_> = axes
            .lines()
            .filter(|(line, _)| corridor(up, *line) < reach + 500.)
            .collect();
        let phase = rng.next() * 6.28;
        let mut ground = crate::terrain::District::new(origin, reach, tier);
        let attempts = [0, 15400, 1700, 580, 200, 96][tier as usize];
        for i in 0..attempts {
            let node = nodes[i % nodes.len()];
            let angle = rng.next() * std::f64::consts::TAU;
            let r = radius
                * if i < attempts / 2 {
                    rng.next().sqrt()
                } else {
                    rng.next().sqrt() * 1.85
                };
            let d = node + DVec2::from_angle(angle) * r;
            let local = nodes
                .iter()
                .map(|&q| d - q)
                .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                .unwrap();
            let distance = local.length();
            let t = distance / radius;
            let p = shifted(origin, d);
            let here = radial(p);
            let mut nearest = (1e6, DVec2::ZERO, false);
            for &(line, rail) in &lines {
                let gap = corridor(here, line);
                if gap < nearest.0 {
                    nearest = (gap, project(line.1).normalize_or_zero(), rail);
                }
            }
            let (gap, tangent, rail) = nearest;
            let bend = (d.x / 880. + phase).sin() * 0.35 + (d.y / 1230. - phase).cos() * 0.46;
            let bearing = local.y.atan2(local.x);
            let spoke = ((bearing + phase) * 4. + distance * 0.00038 + bend)
                .sin()
                .abs();
            let along = (1. - spoke).powi(4).max(1. - (gap / 510.).min(1.));
            let fringe = t - 0.52 * along + bend * 0.23;
            let surveyed = mask.is_some_and(|m| m.built_at(p, INNER_WIDTH));
            let density = if t < 0.54 {
                1.
            } else if surveyed {
                0.89
            } else {
                1. - camera::smooth(0.58, 1.40, fringe)
            };
            if rng.next() > density * density || gap < 28. {
                continue;
            }
            let mid = t > 0.58 && t < 1.08;
            if mid && !surveyed && (spoke * distance < 130. || bend > 0.56) {
                continue;
            }
            let roll = rng.next();
            let outer = t > 1.02 && !surveyed;
            let asset = if rail && gap < 250. && needs_station {
                station
            } else if rail && gap < 340. && plants > 0 && roll < 0.4 {
                factory
            } else if outer {
                if roll < 0.62 {
                    homes
                } else {
                    suburb
                }
            } else if roll < 0.13 {
                merchant
            } else if roll < 0.28 {
                compact
            } else if roll < 0.36 {
                workshop
            } else {
                block
            };
            let width = INNER_WIDTH
                * if outer {
                    0.57 + 0.24 * rng.next()
                } else {
                    0.87 + 0.13 * rng.next()
                };
            let e = asset.extent();
            let scale = width / (2. * e.x.max(e.z));
            if !self.vacant(here, 1.) || !self.water.land(p)? {
                continue;
            }
            let bank = self.shore_axis(p, 460.)?;
            let flow = if gap < 460. {
                tangent
            } else if along > 0.48 {
                DVec2::from_angle(bearing - distance * 0.000095)
            } else {
                DVec2::from_angle(phase + bend + 0.23 * (d.dot(DVec2::new(0.0017, 0.0009))).sin())
            };
            let axis = DVec2::from_angle((rng.next() - 0.5) * 0.13).rotate(bank.unwrap_or(flow));
            if !self.place_plot(asset, p, axis, MAX_MPP, scale, false, true)? {
                continue;
            }
            if asset == station {
                needs_station = false;
            }
            if asset == factory {
                plants -= 1;
            }
            let pose = self.instances.last_mut().unwrap();
            let band = (t * 3.).floor().min(4.);
            let roof = f64::from(block.bounds.max[1]) * INNER_WIDTH / 10.;
            pose.roof = roof * (0.94 + 0.06 * rng.next() - band * 0.068)
                / (scale * f64::from(asset.bounds.max[1]));
            pose.pigment = ground.pigment(t);
            ground.lot(d, if outer { 0.50 } else { 1. });
        }
        for &node in &nodes {
            ground.lot(node, 1.);
        }
        self.ground.add(ground);
        Ok(())
    }

    pub(super) fn cities(
        &mut self,
        axes: &traffic::Axes,
        factories: impl Fn(Geo) -> u32,
    ) -> io::Result<()> {
        let kyoto = [135.7681, 35.0116];
        self.place_landmark("kyoto", kyoto, 3)?;
        let cities = opening_cities()?;
        let mut districts = vec![(vec![kyoto], 3, seed("kyoto"))];
        // Reserve every exact anchor before any generated core or street.
        for row in cities.iter().filter(|r| supercity(&r.city_key)) {
            let anchors = self.cores(&row.city_key)?;
            districts.push((anchors, 1, seed(&row.city_key)));
            self.placed[0] += 1;
        }
        for row in cities.into_iter().filter(|r| !supercity(&r.city_key)) {
            let anchor = [row.longitude.unwrap(), row.latitude.unwrap()];
            let tier = tier(row.population_value.unwrap());
            let key = landmark(&row.city_key);
            let slot = self.instances.len();
            if let Some(name) = key {
                self.place_landmark(name, anchor, tier)?;
            } else {
                let culture = kit(anchor);
                let core = match tier {
                    2 => format!("t2_{culture}_core_civic"),
                    3 => format!("t3_{culture}_regional_core"),
                    4 => format!("t4_{culture}_civic_square"),
                    _ => format!("t5_{culture}_rural_hub"),
                };
                let asset = self.catalog.get(&core)?;
                let scale = [0., 8., 7., 6., 5., 4.5][tier as usize];
                for factor in [scale, scale * 0.65, 1.] {
                    if self.place_scaled(asset, anchor, -DVec2::Y, MAX_MPP, factor)? {
                        break;
                    }
                }
                for search in [1550., 4500.] {
                    if self.instances.len() == slot {
                        self.nearby(&core, anchor, -DVec2::Y, MAX_MPP, search)?;
                    }
                }
                if self.instances.len() == slot {
                    continue;
                }
            }
            self.placed[usize::from(tier - 1)] += 1;
            districts.push((
                vec![camera::geographic(self.instances[slot].up.to_array())],
                tier,
                seed(&row.city_key),
            ));
        }
        if self.landmarks.len() != LANDMARKS.len() + 1 + 64 {
            return Err(invalid("missing or duplicate census landmark"));
        }
        for (anchors, tier, h) in districts {
            self.streets(&anchors, tier, h, axes, factories(anchors[0]))?;
        }
        Ok(())
    }

    pub(super) fn resources(&mut self) -> io::Result<()> {
        for kind in [ResourceType::Oil, ResourceType::Coal, ResourceType::Iron] {
            let asset = if kind == ResourceType::Oil {
                "oil_derrick_1900"
            } else {
                "coal_iron_mine_1900"
            };
            for site in Directory::opening()
                .in_view(kind, Bounds::WORLD, 1900)
                .filter(|r| r.development_status == Development::Working)
            {
                let p = site.geometry.anchor();
                let located = self.nearby(
                    asset,
                    p,
                    DVec2::X,
                    100.,
                    f64::from(site.spatial_accuracy_m.unwrap_or(0).min(600)),
                )?;
                if let Some(center) = located.filter(|_| kind == ResourceType::Coal) {
                    self.place(
                        self.catalog.get("global_coal_mine_headframe")?,
                        shifted(center, DVec2::X * 210.),
                        DVec2::X,
                        78.,
                    )?;
                }
            }
        }
        // Historical enterprise sites from industrial_enterprises_1900.json:
        // Krupp (Essen), Carnegie (Homestead), Yawata excluded before opening.
        for p in [[6.996, 51.462], [-79.916, 40.41]] {
            self.nearby("steel_blast_furnace_1900", p, DVec2::Y, 120., 400.)?;
        }
        // LUH2 v2h 1900 is an area fraction, not a parcel survey. Pick the
        // strongest local cell in each production belt, never the open water
        // inside a mixed cell. These are representative landmarks only.
        let fields =
            LandGrid::opening(ResourceType::AgriculturalLand).ok_or_else(|| invalid("cropland"))?;
        let forest = LandGrid::opening(ResourceType::Forest).ok_or_else(|| invalid("forest"))?;
        for (key, grid, centers) in [
            (
                "grain_elevator_1900",
                fields,
                &[
                    [-97.3, 37.7],
                    [-96.8, 46.9],
                    [-97.1, 49.9],
                    [-60.7, -32.9],
                    [33.4, 48.7],
                    [76.9, 30.8],
                    [116.9, 36.6],
                ][..],
            ),
            (
                "plantation_estate_1900",
                fields,
                &[
                    [-47.8, -21.2],
                    [80.6, 7.3],
                    [94.2, 26.8],
                    [110.4, -7.8],
                    [-81.6, 23.0],
                    [106.7, 10.8],
                ][..],
            ),
            (
                "timber_sawmill_1900",
                forest,
                &[
                    [-122.4, 47.3],
                    [-123.1, 49.3],
                    [17.3, 62.4],
                    [40.5, 64.5],
                    [30.3, 61.5],
                    [95.8, 21.9],
                ][..],
            ),
        ] {
            for &[lon, lat] in centers {
                let area = Bounds {
                    west: lon - 0.45,
                    east: lon + 0.45,
                    south: lat - 0.45,
                    north: lat + 0.45,
                };
                let mut cells: Vec<_> = grid
                    .in_view(area, 0)
                    .filter(|cell| cell.fraction_bp.unwrap_or(0) > 500)
                    .collect();
                cells.sort_by_key(|cell| std::cmp::Reverse(cell.fraction_bp));
                for cell in cells {
                    let b = cell.bounds();
                    let p = [(b.west + b.east) / 2., (b.south + b.north) / 2.];
                    if let Some(center) = self.nearby(key, p, DVec2::X, 95., 220.)? {
                        if key == "grain_elevator_1900" {
                            self.place(
                                self.catalog.get("global_farmstead_barn")?,
                                shifted(center, DVec2::Y * 210.),
                                DVec2::Y,
                                70.,
                            )?;
                        }
                        break;
                    }
                }
            }
        }

        Ok(())
    }
}
