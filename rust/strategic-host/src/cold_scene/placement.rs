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

// Only the landmark uses this anchor. Survey cells remain in geographic space.
// Bind every other landmark by stable census identity, never by proximity.
const T1: [(&str, Geo); 9] = [
    ("reba:chandler:817", [-0.1268, 51.4995]),
    ("reba:chandler:996", [-74.0105, 40.7074]),
    ("reba:chandler:1081", [2.2945, 48.8584]),
    ("reba:chandler:162", [13.3763, 52.5186]),
    ("reba:chandler:143", [116.3972, 39.9163]),
    ("reba:chandler:1429", [139.7507, 35.6756]),
    ("reba:chandler:1508", [16.3656, 48.2063]),
    ("reba:chandler:1219", [30.3158, 59.9386]),
    ("reba:chandler:623", [28.9802, 41.0086]),
];

pub(super) const LANDMARKS: [(&str, &str); 55] = [
    // americas-oceania-v1
    ("reba:chandler:202", "boston"),
    ("reba:chandler:231", "buenos_aires"),
    ("reba:chandler:297", "chicago"),
    ("reba:chandler:561", "havana"),
    ("reba:chandler:804", "lima"),
    ("reba:chandler:910", "melbourne"),
    ("reba:chandler:921", "mexico_city"),
    ("reba:chandler:947", "montreal"),
    ("reba:chandler:996", "new_york"),
    ("reba:chandler:1108", "philadelphia"),
    ("reba:chandler:1194", "rio_de_janeiro"),
    ("reba:chandler:1240", "san_francisco"),
    ("reba:chandler:1361", "sydney"),
    ("reba:chandler:1528", "washington"),
    // asia-v1
    ("reba:chandler:143", "beijing"),
    ("reba:chandler:368", "delhi"),
    ("reba:chandler:516", "guangzhou_hong_kong"),
    ("reba:chandler:249", "kolkata"),
    ("reba:chandler:958", "mumbai"),
    ("reba:chandler:984", "nanjing"),
    ("reba:chandler:1049", "osaka"),
    ("reba:chandler:1277", "seoul"),
    ("reba:chandler:1282", "shanghai"),
    ("reba:chandler:1302", "singapore"),
    ("reba:chandler:1418", "tianjin"),
    ("reba:chandler:1429", "tokyo"),
    ("reba:chandler:1545", "wuhan"),
    // east-europe-mena-v1
    ("reba:chandler:33", "alexandria"),
    ("reba:chandler:34", "algiers"),
    ("reba:chandler:91", "athens"),
    ("reba:chandler:111", "baghdad"),
    ("reba:chandler:229", "budapest"),
    ("reba:chandler:246", "cairo"),
    ("reba:chandler:257", "cape_town"),
    ("reba:chandler:623", "istanbul"),
    ("reba:chandler:647", "jerusalem"),
    ("reba:chandler:952", "moscow"),
    ("reba:chandler:1139", "prague"),
    ("reba:chandler:1219", "saint_petersburg"),
    ("reba:chandler:1401", "tehran"),
    ("reba:chandler:1527", "warsaw"),
    // west-europe-v1
    ("reba:chandler:57", "amsterdam_landmark"),
    ("reba:chandler:162", "berlin_landmark"),
    ("reba:chandler:227", "brussels_landmark"),
    ("reba:chandler:544", "hamburg_landmark"),
    ("reba:chandler:811", "lisbon_landmark"),
    ("reba:chandler:813", "liverpool_landmark"),
    ("reba:chandler:817", "london_landmark"),
    ("reba:chandler:847", "madrid_landmark"),
    ("reba:chandler:886", "marseille_landmark"),
    ("reba:chandler:928", "milan_landmark"),
    ("reba:chandler:1081", "paris_landmark"),
    ("reba:chandler:1202", "rome_landmark"),
    ("reba:chandler:1501", "venice_landmark"),
    ("reba:chandler:1508", "vienna_landmark"),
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
            landmark(&c.city_key).is_none(),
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

pub(super) struct Plan<'a> {
    catalog: &'a Catalog<'a>,
    water: &'a dyn Surface,
    pub(super) masks: &'a [CityMask],
    occupied: HashMap<[i32; 3], Vec<(DVec3, f64)>>,
    pub(super) instances: Vec<Pose>,
    pub(super) landmarks: BTreeMap<&'static str, usize>,
    pub(super) elevation: Option<crate::terrain::ElevationSampler<'a>>,
    pub(super) placed: [usize; 5],
}

fn cell(p: DVec3) -> [i32; 3] {
    (p * (EARTH / CELL)).floor().to_array().map(|x| x as i32)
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
        }
    }
    pub(super) fn legacy(&mut self, place: Option<(usize, &str)>, p: Geo, r: f64) {
        if !place.is_some_and(|(_, id)| paired_city(id).is_some()) {
            self.reserve(p, r);
        }
    }

    // Circumscribed radii are intentionally conservative: no corner can
    // escape after rotation, including across the longitude seam.
    pub(super) fn reserve(&mut self, p: Geo, r: f64) {
        let up = radial(p);
        let [x, y, z] = cell(up);
        let d = (r / CELL).floor() as i32;
        for i in x - d..=x + d {
            for j in y - d..=y + d {
                for k in z - d..=z + d {
                    self.occupied.entry([i, j, k]).or_default().push((up, r));
                }
            }
        }
    }

    pub(super) fn vacant(&self, up: DVec3, r: f64) -> bool {
        self.vacant_except(up, r, None)
    }

    fn vacant_except(&self, up: DVec3, r: f64, core: Option<DVec3>) -> bool {
        let [x, y, z] = cell(up);
        // The reserved radius is rounded down to whole cells. Include
        // the partial reach of both plots across the next cell boundary.
        let d = (r / CELL).ceil() as i32 + 1;
        for i in x - d..=x + d {
            for j in y - d..=y + d {
                for k in z - d..=z + d {
                    if self.occupied.get(&[i, j, k]).is_some_and(|rows| {
                        rows.iter().any(|&(q, t)| {
                            Some(q) != core && up.distance_squared(q) < ((r + t) / EARTH).powi(2)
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
        self.place_plot(asset, p, axis, mpp, scale, false)
    }

    fn place_plot(
        &mut self,
        asset: Asset,
        p: Geo,
        axis: DVec2,
        mpp: f64,
        scale: f64,
        landmark: bool,
    ) -> io::Result<bool> {
        let size = asset.extent() * scale;
        let radius = size.x.hypot(size.z);
        let r = if landmark { radius * 1.02 } else { radius + 2. };
        if self.instances.len() >= LIMIT || !self.vacant(radial(p), r) || !self.water.land(p)? {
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
        self.reserve(p, r);
        self.instances.push(Pose {
            scale,
            ..Pose::ground(asset, p, axis, mpp)
        });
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
                    if self.place_plot(asset, p, axis, MAX_MPP, scale, true)? {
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

    // Align the landmark's rectangular reservation to a whole number of
    // cells. Every street in this district uses the same 10-unit square.
    fn streets(
        &mut self,
        core: Pose,
        anchor: Geo,
        tier: u8,
        name: Option<&str>,
        h: u32,
        rail: bool,
        factories: u32,
    ) -> io::Result<()> {
        let origin = camera::geographic(core.up.to_array());
        let culture = kit(origin);
        let block = self.catalog.get(street_kit(culture))?;
        let size = core.asset.extent() * core.scale;
        let east = DVec3::from_array(camera::frame(origin)[0]);
        let rotated = core.forward.dot(east).abs() > 0.5;
        let mut half = DVec2::new(size.x, size.z) * 1.02;
        if rotated {
            half = DVec2::new(half.y, half.x);
        }
        // The supplied landmark aspect ratios fall into 5:4 and 4:3 families.
        let slots = if name.is_none() {
            DVec2::ONE
        } else {
            let wide = if half.max_element() / half.min_element() > 1.29 {
                DVec2::new(4., 3.)
            } else {
                DVec2::new(5., 4.)
            };
            if rotated {
                DVec2::new(wide.y, wide.x)
            } else {
                wide
            }
        };
        let pitch = (2. * half / slots)
            .max_element()
            .max(if name.is_some() { 0. } else { 320. });
        let mask = self.masks.iter().find(|m| tier == 1 && m.contains(anchor));
        let (rx, ry) = match tier {
            1 => (5200., 4350.),
            2 => (2850., 2320.),
            3 => (1920., 1620.),
            4 => (1200., 990.),
            _ => (815., 690.),
        };
        let axes = camera::frame(origin).map(DVec3::from_array);
        let delta = (radial(anchor) - core.up) * EARTH;
        let center = DVec2::new(delta.dot(axes[0]), delta.dot(axes[1]));
        let radius = if mask.is_some() {
            21000.
        } else {
            rx + center.length()
                + if name == Some("new_york") {
                    3000.
                } else {
                    pitch
                }
        };
        let end = (radius / pitch).ceil() as i32;
        let offset = (DVec2::ONE - slots % 2.) * 0.5;
        let mut plots = std::collections::BTreeMap::new();
        let mut services = Vec::new();
        for iy in -end..=end {
            for ix in -end..=end {
                let cell = DVec2::new(ix as f64, iy as f64) + offset;
                let edge = cell.abs() - slots * 0.5;
                if edge.max_element() < 0. {
                    continue;
                }
                let d = cell * pitch;
                let p = shifted(origin, d);
                let v = d - center;
                let in_city = if let Some(survey) = mask {
                    survey.built_at(p, pitch)
                } else {
                    // World axes stay cardinal, even along the Hudson. The
                    // envelope follows the peninsula, not the individual tiles.
                    (match name {
                        Some("new_york") => {
                            let along = DVec2::new(0.47, 0.883);
                            ((v.dot(along) - 2100.) / 5600.).powi(2)
                                + (v.dot(along.perp()) / 2950.).powi(2)
                                <= 1.
                        }
                        Some("beijing") => {
                            (v.x / 4450.).powi(4) + ((v.y + 800.) / 4270.).powi(4) <= 1.
                        }
                        Some("istanbul") => {
                            ((v.x + 950.) / 4200.).powi(2) + ((v.y - 750.) / 3200.).powi(2) <= 1.
                        }
                        _ => (v.x / rx).powi(2) + (v.y / ry).powi(2) <= 1.,
                    }) || edge.max_element() < 2.
                };
                if !in_city {
                    continue;
                }
                // Neighbours share the same four grid intersections, including
                // on a curved coast. No jitter and no circular inter-tile gap.
                if !self.vacant_except(
                    radial(p),
                    pitch * std::f64::consts::FRAC_1_SQRT_2,
                    Some(core.up),
                ) || !self.water.land(p)?
                {
                    continue;
                }
                let [a, b, c, d] = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
                    .map(|xy| shifted(origin, d + DVec2::from_array(xy) * (0.5 * pitch)));
                let mut dry = true;
                for (u, v) in [(a, b), (b, c), (c, d), (d, a), (a, c), (b, d)] {
                    if !self.water.clear(u, v, false)? {
                        dry = false;
                        break;
                    }
                }
                if !dry {
                    continue;
                }
                let salt =
                    h ^ (ix as u32).wrapping_mul(0x9e3779b9) ^ (iy as u32).wrapping_mul(0x85ebca6b);
                let axis = [-DVec2::Y, DVec2::X, DVec2::Y, -DVec2::X]
                    [(salt.wrapping_mul(salt | 1) >> 30) as usize];
                plots.insert((ix, iy), (p, axis, edge.max_element()));
            }
        }
        // Drop isolated dry cells. Retain both banks of a river.
        let mut accepted = Vec::new();
        let mut visited = std::collections::BTreeSet::new();
        let neighbours = |(x, y): (i32, i32)| [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)];
        for &start in plots.keys() {
            if !visited.insert(start) {
                continue;
            }
            let mut group = vec![start];
            let mut i = 0;
            while i < group.len() {
                for next in neighbours(group[i]) {
                    if plots.contains_key(&next) && visited.insert(next) {
                        group.push(next);
                    }
                }
                i += 1;
            }
            if group.len() < 4 && !group.iter().any(|cell| plots[cell].2 <= 0.5) {
                continue;
            }
            for (x, y) in group {
                let (p, axis, edge) = plots[&(x, y)];
                let neighbours = neighbours((x, y));
                let degree = neighbours.iter().filter(|&k| plots.contains_key(k)).count();
                if degree < 4 && edge > 1.5 && (rail || factories > 0) {
                    services.push((p, axis));
                }
                accepted.push((p, axis));
            }
        }
        // Reserve only after testing the whole grid. Later districts,
        // resources and transport still see every occupied cell.
        if self.instances.len() + accepted.len() > LIMIT {
            return Err(invalid("city instance budget exceeded"));
        }
        for (p, axis) in accepted {
            self.reserve(p, pitch * std::f64::consts::FRAC_1_SQRT_2);
            self.instances.push(Pose {
                // All four rotations share the district tangent frame.
                forward: axes[0] * axis.x + axes[1] * axis.y,
                scale: pitch / 10.,
                ..Pose::ground(block, p, axis, MAX_MPP)
            });
        }
        // Keep the opening rail and industrial markers on adjoining land.
        let station = if tier >= 4 {
            "global_standard_rail_station".to_owned()
        } else {
            format!("t2_{culture}_railway_station")
        };
        let factory = format!("t2_{culture}_factory");
        let mut candidates = services.into_iter();
        for role in std::iter::once(station)
            .filter(|_| rail)
            .chain(std::iter::repeat_n(
                factory,
                if tier <= 3 {
                    factories.min(5) as usize
                } else {
                    0
                },
            ))
        {
            let asset = self.catalog.get(&role)?;
            let extent = asset.extent();
            let scale = pitch * 0.38 / extent.x.hypot(extent.z);
            for (p, axis) in candidates.by_ref() {
                if self.place_scaled(asset, shifted(p, axis * pitch * 1.1), axis, MAX_MPP, scale)? {
                    break;
                }
            }
        }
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
        let mut districts = vec![(
            self.landmarks["kyoto"],
            kyoto,
            3,
            Some("kyoto"),
            seed("kyoto"),
        )];
        // All bespoke and census cores precede any street reservations.
        for row in cities {
            let bespoke = T1.iter().find(|t| t.0 == row.city_key);
            let anchor = bespoke
                .map(|t| t.1)
                .unwrap_or([row.longitude.unwrap(), row.latitude.unwrap()]);
            let tier = if bespoke.is_some() {
                1
            } else {
                tier(row.population_value.unwrap())
            };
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
            districts.push((slot, anchor, tier, key, seed(&row.city_key)));
        }
        if self.landmarks.len() != LANDMARKS.len() + 1 {
            return Err(invalid("missing or duplicate census landmark"));
        }
        for (slot, anchor, tier, key, h) in districts {
            let core = self.instances[slot];
            let p = camera::geographic(core.up.to_array());
            self.streets(
                core,
                anchor,
                tier,
                key,
                h,
                axes.nearest(p).0.is_some(),
                factories(p),
            )?;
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
