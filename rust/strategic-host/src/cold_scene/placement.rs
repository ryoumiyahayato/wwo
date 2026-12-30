mod avenues;
use super::*;
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
};
use wwo_map_lab::resource_geography::{Bounds, Development, Directory, LandGrid, ResourceType};

pub(super) const MAX_MPP: f64 = 20_000. / camera::SCALE_TARGET_PIXELS;
const CELL: f64 = 512.;
const LIMIT: usize = 131_072;

use crate::glb_cold_loader::SUPERCITIES;
const INNER_WIDTH: f64 = 272.;

pub(super) fn bridge(name: &str) -> bool {
    // Hongkou includes the Waibaidu crossing.
    matches!(
        name,
        "london_tower_bridge" | "nyc_brooklyn_bridge" | "shanghai_hongkou_docks"
            | "rio_de_janeiro_lapa" | "warsaw_waw_kierbedz" | "budapest_bud_chain"
            | "howrah_pontoon" | "yodo_iron_bridge" | "eg_gezira_bridge"
    )
}

// Port anchors may denote the basin rather than a building on its bank.
pub(super) fn shore_limit_m(name: &str) -> u32 {
    match name {
        "chicago_lake_port" => 500,
        "sg_tanjong_pagar" => 550,
        _ => 250,
    }
}

pub(super) fn supercity(key: &str) -> bool {
    SUPERCITIES.iter().any(|row| row.0 == key)
}

pub(super) const LANDMARKS: [(&str, &str); 24] = [
    // americas-oceania-v1
    ("reba:chandler:561", "havana"),
    ("reba:chandler:804", "lima"),
    ("reba:chandler:910", "melbourne"),
    ("reba:chandler:947", "montreal"),
    ("reba:chandler:1108", "philadelphia"),
    ("reba:chandler:1528", "washington"),
    // asia-v1
    ("reba:chandler:368", "delhi"),
    ("reba:chandler:984", "nanjing"),
    ("reba:chandler:1277", "seoul"),
    ("reba:chandler:1418", "tianjin"),
    ("reba:chandler:1545", "wuhan"),
    // east-europe-mena-v1
    ("reba:chandler:33", "alexandria"),
    ("reba:chandler:34", "algiers"),
    ("reba:chandler:91", "athens"),
    ("reba:chandler:111", "baghdad"),
    ("reba:chandler:257", "cape_town"),
    ("reba:chandler:647", "jerusalem"),
    ("reba:chandler:1139", "prague"),
    ("reba:chandler:1401", "tehran"),
    // west-europe-v1
    ("reba:chandler:227", "brussels_landmark"),
    ("reba:chandler:811", "lisbon_landmark"),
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

fn urban_floor(population: Option<u64>, is_capital: bool, is_major_symbol: bool) -> (u8, f64, usize) {
    let raw_tier = population.map_or(if is_capital { 4 } else { 5 }, tier);
    let eff_tier = if is_capital { raw_tier.min(4) } else { raw_tier };
    if eff_tier == 2 {
        (eff_tier, 2200., 105)
    } else if eff_tier == 3 {
        (eff_tier, 1650., 64)
    } else if eff_tier == 4 && population.unwrap_or(0) >= 100_000 {
        (eff_tier, 1250., 42)
    } else if is_capital {
        (eff_tier, 1050., 30)
    } else if is_major_symbol {
        (eff_tier, 850., 18)
    } else {
        (eff_tier, 700., 12)
    }
}

pub(super) fn opening_cities() -> io::Result<Vec<City>> {
    let bytes =
        include_bytes!("../../../../data/historical_population_1900/gazetteer/cities.jsonl");
    let mut cities = Vec::new();
    for line in BufReader::new(&bytes[..]).lines() {
        let row: City = serde_json::from_str(&line?)?;
        // Missing geocodes are not evidence for a provincial capital location.
        if row.latitude.is_some() && row.longitude.is_some() && row.population_value.is_some() {
            cities.push(row);
        }
    }
    if cities.len() != 1662 {
        return Err(invalid("incomplete P76 gazetteer"));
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
pub(super) fn kit([x, y]: Geo) -> &'static str {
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

fn palette(city: &str, origin: Geo) -> crate::terrain::TownColors {
    use crate::terrain::TownColors;
    let [lon, lat] = origin;
    let group = SUPERCITIES
        .iter()
        .find(|row| row.0 == city)
        .map(|row| row.2);
    let western = [[80, 80, 80], [128, 72, 56], [96, 88, 80]];
    let eastern = [[48, 56, 64], [64, 72, 72], [72, 80, 80]];
    let clay = [[152, 80, 56], [168, 96, 64], [136, 64, 48]];
    let roofs = match group {
        Some("Beijing" | "Shanghai" | "Tokyo" | "Guangzhou") => eastern,
        Some("罗马" | "君士坦丁堡") => clay,
        Some("圣彼得堡" | "莫斯科") => [[73, 96, 122], [144, 112, 66], [66, 118, 103]],
        Some("New York" | "Chicago") => [[128, 66, 53], [136, 85, 57], [92, 73, 66]],
        Some("London" | "Paris" | "Berlin" | "Vienna" | "Hamburg" | "Liverpool") => western,
        _ if (-118.0..-32.).contains(&lon) && lat < 32. && (lat < 25. || lon < -97.) => clay,
        _ if (-10.0..40.).contains(&lon) && (30.0..44.).contains(&lat) => clay,
        _ if (-19. ..52.).contains(&lon) && (-35. ..14.).contains(&lat) =>
            [[155, 103, 60], [142, 80, 54], [130, 112, 75]],
        _ => match kit(origin) {
            "east_asia" => eastern,
            "islamic_mena" => clay,
            "south_southeast_asia" => [[129, 72, 50], [106, 100, 66], [155, 115, 78]],
            "eastern_europe" => [[145, 78, 62], [111, 91, 86], [72, 101, 106]],
            _ => western,
        },
    };
    TownColors { stone: [148, 135, 116], roofs }
}

#[test]
fn common_paving_and_regional_roofs() {
    let beijing = palette("reba:chandler:143", [116.4, 39.9]);
    let paris = palette("reba:chandler:1081", [2.35, 48.86]);
    let buenos_aires = palette("", [-58.4, -34.6]);
    let [r, g, b] = beijing.stone;
    assert!(r > g && g > b);
    assert_eq!(beijing.stone, paris.stone);
    assert_eq!(beijing.stone, buenos_aires.stone);
    assert!(beijing.roofs.iter().all(|&[r, g, b]| r < g && g <= b && b <= 80));
    assert!(paris.roofs.iter().any(|&[r, _, b]| r == b));
    assert!(paris.roofs.iter().any(|&[r, _, b]| r > b + 40));
    assert!(buenos_aires.roofs.iter().all(|&[r, g, _]| r > g + 50));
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

fn corridor_offset(up: DVec3, (start, delta): (DVec3, DVec3)) -> DVec3 {
    let t = ((up - start).dot(delta) / delta.length_squared()).clamp(0., 1.);
    up - (start + t * delta).normalize()
}

fn corridor(up: DVec3, line: (DVec3, DVec3)) -> f64 {
    corridor_offset(up, line).length() * EARTH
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

#[derive(Default)]
pub(super) struct Landings {
    pub meshes: Vec<Landing>,
    pub notes: BTreeMap<usize, String>,
}

pub(super) struct Landing {
    pub id: GpuMeshId,
    pub x: [f32; 2],
    pub z: [f32; 2],
    pub y: [f32; 2],
    pub color: [u8; 4],
}

pub(super) struct Plan<'a> {
    pub(super) catalog: &'a Catalog<'a>,
    pub(super) water: &'a dyn Surface,
    pub(super) walls: Vec<city_walls::Line>,
    pub(super) masks: &'a [CityMask],
    occupied: HashMap<[i32; 3], Vec<(DVec3, f64, Option<usize>)>>,
    facility_slots: std::ops::Range<usize>,
    industrial_plots: Vec<(usize, Geo)>,
    town_infill: Vec<(usize, f64)>,
    infill_ways: HashMap<i32, Vec<usize>>,
    infill_parks: Vec<(DVec3, DVec3)>,
    site_neighbours: Vec<(DVec3, f64)>,
    bridge_facings: Vec<(usize, DVec3)>,
    pub(super) instances: Vec<Pose>,
    pub(super) worksites: worksites::Worksites,
    pub(super) landmarks: BTreeMap<&'a str, usize>,
    pub(super) elevation: Option<crate::terrain::ElevationSampler<'a>>,
    pub(super) crossings: corridors::Crossings,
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
            walls: Vec::new(),
            masks: &[],
            occupied: HashMap::new(),
            facility_slots: 0..0,
            industrial_plots: Vec::new(),
            town_infill: Vec::new(),
            infill_ways: HashMap::new(),
            infill_parks: Vec::new(),
            site_neighbours: Vec::new(),
            bridge_facings: Vec::new(),
            instances: Vec::new(),
            worksites: Default::default(),
            elevation: None,
            landmarks: BTreeMap::new(),
            placed: [0; 5],
            crossings: Default::default(),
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
    pub(super) fn reserve(&mut self, p: Geo, r: f64, slot: Option<usize>) {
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
        self.fits_except(up, r, plot, None)
    }

    fn fits_except(&self, up: DVec3, r: f64, plot: Option<Pose>, own: Option<usize>) -> bool {
        let [[x, y, z], [u, v, w]] = cells(up, r);
        for i in x..=u {
            for j in y..=v {
                for k in z..=w {
                    if self.occupied.get(&[i, j, k]).is_some_and(|rows| {
                        rows.iter().any(|&(q, t, slot)| {
                            (own.is_none() || slot != own)
                                && up.distance_squared(q) < ((r + t) / EARTH).powi(2)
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

    #[cfg(test)]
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
        let diagonal = 1800. * [0., 1.12, 1.00, 0.72, 0.52, 0.42][tier as usize];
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

    // Only these five meshes carry a deck along local X. Opposite banks
    // cancel in shore_axis, so measure the wet chord through the anchor.
    fn bridge_facing(&self, name: &str, p: Geo, old: DVec2) -> io::Result<Option<DVec2>> {
        if !matches!(name, "london_tower_bridge" | "nyc_brooklyn_bridge"
            | "howrah_pontoon" | "yodo_iron_bridge" | "eg_gezira_bridge")
            || self.water.land(p)?
        {
            return Ok(None);
        }
        const N: usize = 18;
        let ray = |i: usize| DVec2::from_angle(i as f64 * std::f64::consts::PI / N as f64);
        let bank = |v: DVec2| -> io::Result<Option<f64>> {
            let mut wet = 0.;
            for step in 1..=40 {
                let d = step as f64 * 24.;
                if self.water.land(shifted(p, v * d))? {
                    if !self.water.land(shifted(p, v * (d + 24.)))? {
                        return Ok(None);
                    }
                    let mut dry = d;
                    for _ in 0..3 {
                        let mid = (wet + dry) * 0.5;
                        if self.water.land(shifted(p, v * mid))? {
                            dry = mid;
                        } else {
                            wet = mid;
                        }
                    }
                    // A narrow intervening island can fall between samples.
                    return Ok(self.water.clear(p, shifted(p, v * wet), true)?.then_some(dry));
                }
                wet = d;
            }
            Ok(None)
        };
        let mut widths = [f64::INFINITY; N];
        for (i, width) in widths.iter_mut().enumerate() {
            let v = ray(i);
            let Some(a) = bank(v)? else { continue };
            let Some(b) = bank(-v)? else { continue };
            *width = a + b;
        }
        // Require comparable crossings on both neighbouring bearings and
        // a distinct long direction. Reject isolated hits and round basins.
        let mut best = f64::INFINITY;
        let mut facing = None;
        for (i, &width) in widths.iter().enumerate() {
            let left = widths[(i + N - 1) % N];
            let right = widths[(i + 1) % N];
            let score = left + 2. * width + right;
            if score < best && left.max(right) <= width * 1.25
                && widths[(i + N / 2) % N] > width * 1.5
            {
                best = score;
                let axis = ray(i).perp();
                facing = Some(if axis.dot(old) < 0. { -axis } else { axis });
            }
        }
        Ok(facing)
    }

    // Search outward only for wet non-bridge anchors. At one degree per
    // direction the first dry ring is resolved to a metre, then refined.
    fn shore_site(&self, name: &str, source: Geo, inset: f64) -> io::Result<(Geo, Option<DVec2>)> {
        if bridge(name) || self.water.land(source)? {
            return Ok((source, None));
        }
        let limit = shore_limit_m(name);
        let rays: [DVec2; 360] =
            std::array::from_fn(|i| DVec2::from_angle((i as f64).to_radians()));
        for r in 1..=limit {
            let mut nearest = None;
            let mut best = f64::INFINITY;
            for &v in &rays {
                let mut hi = r as f64;
                if !self.water.land(shifted(source, v * hi))? {
                    continue;
                }
                let mut lo = hi - 1.;
                for _ in 0..8 {
                    let mid = (lo + hi) * 0.5;
                    if self.water.land(shifted(source, v * mid))? {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                if hi < best {
                    nearest = Some(v);
                    best = hi;
                }
            }
            if let Some(v) = nearest {
                // The extended port search stops at the first dry point.
                let end = if limit > 250 { best } else { (best + inset).min(f64::from(limit)) };
                let mut offset = best;
                while offset < end {
                    let next = (offset + 2.).min(end);
                    if !self.water.land(shifted(source, v * next))? {
                        break;
                    }
                    offset = next;
                }
                return Ok((shifted(source, v * offset), Some(v)));
            }
        }
        Err(invalid(format!("{name}: no QWG shore within {limit} m")))
    }

    fn bridge_fits(&self, pose: Pose, own: Option<usize>) -> bool {
        let e = pose.asset.extent() * pose.scale;
        self.fits_except(pose.up, e.x.hypot(e.z), Some(pose), own)
            && self.crossings.models.iter().all(|&span| {
                pose.up.distance_squared(span.up) >= (1600. / EARTH).powi(2)
                    || separated(pose, span)
            })
    }

    fn cores(&mut self, city: &str) -> io::Result<Vec<Geo>> {
        let mut sites = Vec::new();
        for (&name, &(asset, meta)) in &self.catalog.0 {
            if meta["city_key"] != city || meta.get("anchor").is_none() {
                continue;
            }
            let source: Geo = serde_json::from_value(meta["anchor"].clone())?;
            let e = asset.extent();
            let longest = Pose::ground(asset, source, DVec2::Y, MAX_MPP).longest();
            let inset = e.x.min(e.z) * INNER_WIDTH * 1.48 / longest;
            let (p, normal) = self.shore_site(name, source, inset)?;
            sites.push((name, asset, p, normal, longest));
        }
        let mut anchors = Vec::new();
        for &(name, mut asset, p, normal, longest) in &sites {
            asset.architecture = true;
            let e = asset.extent();
            // Align the shorter sides of close neighbours along their
            // connecting line, after any QWG correction.
            let [east, north, up] = camera::frame(p).map(DVec3::from_array);
            let mut facing = None;
            let mut distance = INNER_WIDTH * 2.1;
            for &(other, _, q, _, _) in &sites {
                if other == name {
                    continue;
                }
                let delta = (radial(q) - up) * EARTH;
                if delta.length() < distance {
                    distance = delta.length();
                    let toward = DVec2::new(delta.dot(east), delta.dot(north)).normalize();
                    facing = Some(if e.z < e.x { toward } else { toward.perp() });
                }
            }
            let ratio = if facing.is_some() { 1.40 } else { 1.48 };
            // Two surveyed sites can be closer than one standard block.
            // Leave half the gap to each facade without moving either anchor.
            if distance <= 2. {
                return Err(invalid(format!("{name}: coincident landmark anchors")));
            }
            let scale = (INNER_WIDTH * ratio).min(distance - 2.) / longest;
            let axis = facing
                .or(normal.map(|v| if e.z < e.x { v } else { v.perp() }))
                .or(self.shore_axis(p, 330.)?)
                .unwrap_or_else(|| DVec2::from_angle(p[0].to_radians() * 0.7 - 1.4));
            let mut pose = Pose {
                scale,
                pigment: SITE_PIGMENT,
                ..Pose::ground(asset, p, axis, MAX_MPP)
            };
            // Keep the surveyed rail span and its route bindings intact.
            for &span in &self.crossings.models {
                if up.distance_squared(span.up) >= (1600. / EARTH).powi(2) {
                    continue;
                }
                while !separated(pose, span) {
                    pose.scale *= 0.95;
                    if pose.scale < scale * 0.1 {
                        return Err(invalid(format!("{name}: anchor inside bridge")));
                    }
                }
            }
            if facing.is_none() && pose.scale == scale {
                if let Some(v) = self.bridge_facing(name, p, axis)? {
                    let forward = east * v.x + north * v.y;
                    // The White Tower and Tower Bridge share one wide plot.
                    // Let infill see its cross-river footprint from the start.
                    let candidate = Pose { forward, ..pose };
                    if name == "london_tower_bridge" && self.bridge_fits(candidate, None) {
                        pose = candidate;
                    } else {
                        self.bridge_facings.push((self.instances.len(), forward));
                    }
                }
            }
            self.reserve(p, e.x.hypot(e.z) * pose.scale, Some(self.instances.len()));
            self.landmarks.insert(name, self.instances.len());
            self.instances.push(pose);
            anchors.push(p);
        }
        if anchors.len() != 4 {
            return Err(invalid(format!("{city}: expected four anchors")));
        }
        Ok(anchors)
    }

    fn garden(&mut self, tree: Asset, p: Geo, axis: DVec2, width: f64) -> io::Result<()> {
        let e = tree.extent();
        if self.place_scaled(tree, p, axis, MAX_MPP, width / (2. * e.x.max(e.z)))? {
            let plot = self.instances.last_mut().unwrap();
            plot.pigment = GARDEN;
            plot.roof = 0.58;
        }
        Ok(())
    }

    fn parks(
        &mut self,
        roads: &[[DVec2; 2]],
        ground: &mut crate::terrain::District,
        origin: Geo,
        tree: Asset,
        tier: u8,
        rng: &mut Stream,
    ) -> io::Result<()> {
        let count = [0, 6, 4, 3, 2, 0][tier as usize];
        let size = [0., 475., 375., 270., 185., 0.][tier as usize];
        for i in 0..count * 60 {
            if ground.parks.len() >= count {
                break;
            }
            // If the shoreline leaves no viable street, parks still get
            // independent dry sites around the town centre.
            let (base, axis) = if roads.is_empty() {
                let axis = DVec2::from_angle(std::f64::consts::TAU * rng.next());
                (axis * ground.radius * rng.next(), axis)
            } else {
                let [a, b] = roads[i % roads.len()];
                (a.lerp(b, rng.next()), (b - a).normalize())
            };
            let r = size * (0.71 + 0.41 * rng.next()) * if i > count * 30 { 0.62 } else { 1. };
            let d = base + axis.perp() * (r * 0.76 + 54.) * if rng.next() < 0.5 { -1. } else { 1. };
            let p = shifted(origin, d);
            if !self.vacant(radial(p), r * 0.75)
                || !self.water.land(p)?
                || ground
                    .parks
                    .iter()
                    .any(|(c, v)| c.distance(d) < r + v.length() + 80.)
            {
                continue;
            }
            let major = DVec2::from_angle((rng.next() - 0.5) * 0.62).rotate(axis) * r;
            if !self.water.land(shifted(origin, d + major * 0.72))?
                || !self.water.land(shifted(origin, d - major * 0.72))?
            {
                continue;
            }
            ground.parks.push((d, major));
            ground.lot(d, 0.85);
            for k in 0..(r / 49.) as usize + 2 {
                let v = DVec2::from_angle(k as f64 * 2.4 + rng.next()) * (0.5 + 0.37 * rng.next());
                let location = d + major * v.x + major.perp() * v.y * 0.63;
                self.garden(
                    tree,
                    shifted(origin, location),
                    v.normalize(),
                    r.min(380.) * (0.24 + 0.10 * rng.next()),
                )?;
            }
        }
        Ok(())
    }

    fn hamlets(
        &mut self,
        city: &str,
        origin: Geo,
        layout: &corridors::Layout,
    ) -> io::Result<usize> {
        let name = match kit(origin) {
            "east_asia" | "south_southeast_asia" => "village_east_asia",
            "islamic_mena" => "village_med_ottoman",
            "western_europe" if origin[1] < 44. && origin[1] > 32. => "village_med_ottoman",
            "western_europe" => "village_west_europe",
            _ => "village_industrial_farm",
        };
        let asset = self.catalog.get(name)?;
        let mut placed = 0;
        for &p in &layout.villages {
            let [e, n, _] = camera::frame(p).map(DVec3::from_array);
            let v = radial(origin);
            let axis = DVec2::new(v.dot(e), v.dot(n)).normalize_or_zero();
            // Keep directory positions. Let the roof groups turn locally
            // rather than aiming the same gable at the urban centre.
            let bend = (p[0]*67. + p[1]*112.).sin();
            let variable = (p[0]*103. - p[1]*149.).cos();
            let bearing = DVec2::from_angle(bend*0.83).rotate(axis);
            // A village is a single multi-house mesh. Retain its surveyed
            // anchor whenever the footprint fits, including on narrow banks.
            let mut found = false;
            for i in 0..=120 {
                let q = if i == 0 {
                    p
                } else {
                    shifted(
                        p,
                        DVec2::from_angle(i as f64 * 2.399963) * 50. * (i as f64).sqrt(),
                    )
                };
                for scale in [29., 19., 11.] {
                    if self.place_scaled(asset, q, bearing, corridors::VILLAGE_MPP, scale)?
                        || self.place_scaled(asset, q, axis, corridors::VILLAGE_MPP, scale)?
                    {
                        // Keep the roof group legible at 48 m/px. Use 78–100%
                        // of the cleared parcel, including on narrow banks.
                        self.instances.last_mut().unwrap().scale *= 0.89 + 0.11*variable;
                        placed += 1;
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
            if !found {
                eprintln!("P77 village without free land: {city} {p:?}");
            }
        }
        Ok(placed)
    }

    // Both ends of a rail service use the same dry alignment as its ground
    // stroke. Dedicated landmarks and hamlets already own their footprints.
    fn approaches(
        &mut self,
        layouts: &mut BTreeMap<String, corridors::Layout>,
        owners: &BTreeMap<String, String>,
        districts: &BTreeMap<&str, (DVec3, f64)>,
        report: Report<'_>,
    ) -> io::Result<()> {
        let station = self.catalog.get("railhead_1900")?;
        let mut heads: Vec<Geo> = Vec::new();
        let mut ends = 0;
        // Market, census and station records can describe the same town.
        // Resolve both ends before trimming changes their geometry.
        let nearby = |origin: DVec3, reach: f64| {
            districts
                .iter()
                .filter_map(|(&key, &(center, radius))| {
                    let d = origin.distance(center) * EARTH;
                    (d < radius * reach).then_some((key, d))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|v| v.0)
        };
        let owner_at = |node: &str, origin: DVec3| {
            owners.get(node).map(String::as_str).or_else(|| nearby(origin, 1.))
        };
        let outside_landmarks = |plan: &Self, p: Geo| {
            plan.landmarks.values().all(|&index| {
                let pose = plan.instances[index];
                let size = pose.asset.extent() * pose.scale;
                pose.up.distance(radial(p)) * EARTH >= size.x.hypot(size.z) + 70.
            })
        };
        let routes = corridors::routes()?;
        let total = routes.len();
        for (index, mut route) in routes.into_iter().enumerate() {
            batch(report, 29, 35, index, total)?;
            let end = *route.legs.last().unwrap().lon_lat.last().unwrap();
            let cities = [
                owner_at(&route.ends[0], route.origin()),
                owner_at(&route.ends[1], radial(end)),
            ];
            // Do not draw clipped stubs between two internal records. Only
            // the street graph serves these trips. Preserve all through routes,
            // tracks and legs that leave the built district.
            if let [Some(a), Some(b)] = cities {
                let (center, radius) = districts[a];
                if !route.rail
                    && a == b
                    && route
                        .legs
                        .iter()
                        .flat_map(|leg| &leg.lon_lat)
                        .all(|&p| center.distance(radial(p)) * EARTH < radius)
                {
                    continue;
                }
            }
            for owner in cities {
                let origin = route.origin();
                // Unowned suburban nodes can sit just outside the core. Keep
                // the original endpoint there, including the full inbound leg.
                let district = owner.or_else(|| nearby(origin, 1.65));
                if route.rail || district.is_some() {
                    let local = if route.rail { 120. } else { 0. };
                    let (center, target) = owner.map_or((origin, local), |key| {
                        let (center, radius) = districts[key];
                        (center, radius * if route.rail { 0.91 } else { 0.82 })
                    });
                    let points = route.approaches(center, target);
                    let mut joined = None;
                    'sites: for scale in [3.1, 2.2, 1.35, 0.8] {
                        for &(i, j, p, next) in &points {
                            let [e, n, _] = camera::frame(p).map(DVec3::from_array);
                            let v = radial(next);
                            let axis = DVec2::new(v.dot(e), v.dot(n)).normalize_or_zero();
                            if axis == DVec2::ZERO {
                                continue;
                            }
                            if !route.rail {
                                if !self.water.land(p)? || !outside_landmarks(self, p) {
                                    continue;
                                }
                                joined = Some((i, j, p, axis));
                                break 'sites;
                            }
                            for &head in &heads {
                                if radial(head).distance(radial(p)) * EARTH < 280.
                                    && self.water.clear(head, next, false)?
                                {
                                    joined = Some((i, j, head, axis));
                                    break 'sites;
                                }
                            }
                            if self.place_scaled(station, p, axis, 145., scale)? {
                                heads.push(p);
                                joined = Some((i, j, p, axis));
                                break 'sites;
                            }
                        }
                    }
                    // Short branches can have their entire first chord inside
                    // a reserved core. Move the last approach chord to a
                    // nearby dry street corner or platform in that case.
                    if joined.is_none() {
                        'near: for &(i, j, p, next) in points.iter().take(10) {
                            for k in 1..=160 {
                                let q = shifted(
                                    p,
                                    DVec2::from_angle(k as f64 * 2.399963)
                                        * 100.
                                        * (k as f64).sqrt(),
                                );
                                let [e, n, _] = camera::frame(q).map(DVec3::from_array);
                                let v = radial(next);
                                let axis = DVec2::new(v.dot(e), v.dot(n)).normalize_or_zero();
                                if axis != DVec2::ZERO
                                    && outside_landmarks(self, q)
                                    && self.water.clear(q, next, false)?
                                    && (!route.rail || self.place_scaled(station, q, axis, 145., 1.5)?)
                                {
                                    joined = Some((i, j, q, axis));
                                    if route.rail {
                                        heads.push(q);
                                    }
                                    break 'near;
                                }
                            }
                        }
                    }
                    // A blocked end keeps its surveyed alignment. Still process
                    // the opposite end, without adding a fictitious local gate.
                    let Some((i, j, p, axis)) = joined else {
                        route.reverse();
                        continue;
                    };
                    route.trim(i, j, p);
                    if let Some(city) = district {
                        // Protect the approaching roadbed outside the gate too.
                        for q in route.frontage(target + 800.) {
                            self.reserve(q, 100., None);
                        }
                        let layout = layouts.get_mut(city).unwrap();
                        if !layout.gates.iter().any(|&(g, _, rail)| g == p && rail == route.rail) {
                            layout.gates.push((p, axis, route.rail));
                        }
                    }
                    if route.rail {
                        ends += 1;
                    }
                }
                route.reverse();
            }
            self.ground.1.extend(route.legs);
        }
        self.index_infill_ways(0);
        eprintln!(
            "P77 rail endpoints={ends} station instances={}",
            heads.len()
        );
        Ok(())
    }

    // Index final, trimmed legs once. Pad the latitude rows beyond the
    // largest urban_floor radius (2200 m) plus the 500 m approach margin.
    fn index_infill_ways(&mut self, start: usize) {
        for (i, leg) in self.ground.1.iter().enumerate().skip(start) {
            let Some(&[_, lat]) = leg.lon_lat.first() else { continue };
            let (lo, hi) = leg.lon_lat.iter().fold((lat, lat), |(lo, hi), p| {
                (lo.min(p[1]), hi.max(p[1]))
            });
            let row = |y: f64| (y * 8.).floor() as i32;
            for j in row(lo - 0.03)..=row(hi + 0.03) {
                self.infill_ways.entry(j).or_default().push(i);
            }
        }
    }

    fn streets(
        &mut self,
        anchors: &[Geo],
        tier: u8,
        city: &str,
        axes: &traffic::Axes,
        factories: u32,
        layout: &corridors::Layout,
        envelope: Option<&[Pose]>,
    ) -> io::Result<(usize, usize)> {
        let mut rng = Stream(seed(city).max(1));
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
        let mut plants = factories.min(5);
        let mut radius: f64 = [0., 3650., 2500., 1560., 995., 665.][tier as usize];
        if tier >= 2 {
            if let Some(name) = (city == "kyoto").then_some("kyoto").or_else(|| landmark(city)) {
                if let Some(&slot) = self.landmarks.get(name) {
                    let pose = self.instances[slot];
                    let e = pose.asset.extent() * pose.scale;
                    radius = radius.max(e.x.hypot(e.z) + 780.);
                }
            }
        }
        let mask = self.masks.iter().find(|m| tier == 1 && m.contains(origin));
        let spread = nodes.iter().map(|p| p.length()).fold(0., f64::max);
        let reach = spread + radius * 1.85;
        let lines: Vec<_> = axes
            .lines()
            .filter(|(line, _)| corridor(up, *line) < reach + 500.)
            .collect();
        let phase = rng.next() * 6.28;
        // Both preview and infill use the same local frame. Follow an
        // existing approach when possible, even in a single-core town.
        let entry = layout.gates.iter()
            .map(|&(p, _, _)| project(radial(p) - up) * EARTH)
            .filter(|p| p.length_squared() > 1.)
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .map(|v| v.normalize())
            .unwrap_or_else(|| DVec2::from_angle(phase));
        let rectilinear = matches!(culture, "east_asia" | "americas_frontier");
        let depth = [0., 0.93, 0.88, 0.85, 0.80, 0.76][tier as usize];
        let colors = palette(city, origin);
        let mut ground =
            crate::terrain::District::new(origin, reach, radius + spread * 0.62, tier, colors);
        let mut detail = Stream(seed(city).rotate_right(19).max(1));
        let tree = self.catalog.get(if origin[1].abs() < 24. {
            "global_forest_tropical"
        } else {
            "global_forest_broadleaf"
        })?;
        let roads = if let Some(lots) = envelope {
            let roads = self.roads(origin, &ground, tier, layout, lots, city)?;
            for &(gate, _, _) in &layout.gates {
                let terminal = project(radial(gate) - up) * EARTH;
                if roads.iter().any(|edge| edge.contains(&terminal)) {
                    ground.plaza(terminal);
                }
            }
            self.parks(&roads, &mut ground, origin, tree, tier, &mut detail)?;
            roads
        } else {
            Vec::new()
        };
        let start = self.instances.len();
        // Setbacks, facade directions and paving all follow the pruned graph.
        let mut frontage: Vec<(DVec2, DVec2, u8)> = Vec::new();
        let attempts = [0, 23500, 2600, 1400, 760, 420][tier as usize];
        for i in 0..attempts {
            let node = nodes[i % nodes.len()];
            let angle = rng.next() * std::f64::consts::TAU;
            let r = radius
                * if i < attempts / 2 {
                    rng.next().sqrt()
                } else {
                    rng.next().sqrt() * 1.85
                };
            let next = frontage.pop();
            let d = next.map_or_else(|| node + DVec2::from_angle(angle) * r, |v| v.0);
            if d.length() >= ground.interval * crate::terrain::ROAD_STEPS as f64 {
                continue;
            }
            let avenue = avenues::nearest(&roads, d);
            let boulevard = [0., 159., 145., 90., 76., 64.][tier as usize];
            if avenue.0 < boulevard
                || ground.parks.iter().any(|(center, v)| {
                    let local = d - *center;
                    (local.dot(*v).hypot(local.dot(v.perp()) / 0.62))
                        < v.length() * (v.length() + 107.)
                })
            {
                continue;
            }
            let local = nodes
                .iter()
                .map(|&q| d - q)
                .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
                .unwrap();
            let distance = local.length();
            let t = distance / radius;
            let p = shifted(origin, d);
            let here = radial(p);
            let mut nearest = (1e6, DVec2::ZERO, false, DVec3::ZERO);
            for &(line, rail) in &lines {
                let offset = corridor_offset(here, line);
                let gap = offset.length() * EARTH;
                if gap < nearest.0 {
                    nearest = (gap, project(line.1).normalize_or_zero(), rail, offset);
                }
            }
            let (gap, tangent, rail, offset) = nearest;
            let bend = (d.x / 880. + phase).sin() * 0.35 + (d.y / 1230. - phase).cos() * 0.46;
            // Independent rows follow the approach and the local block
            // orientation. Do not cut equal-angle gaps around the centre.
            let along = local.dot(entry) / radius;
            let across = local.perp_dot(entry) / (radius * depth);
            let block_depth = if rectilinear {
                along.abs().max(across.abs()) + 0.36 * along.abs().min(across.abs())
            } else {
                along.hypot(across)
            };
            let pocket = (along * 5.2 + phase + bend).cos() * 0.13
                + (across * 3.7 - phase).sin() * 0.11;
            let corridor = 1. - (gap / 510.).min(1.);
            let fringe = block_depth + bend * 0.24 + pocket - 0.41 * corridor;
            let surveyed = mask.is_some_and(|m| m.built_at(p, INNER_WIDTH));
            let density = if t < 0.54 {
                1.
            } else if surveyed {
                0.89
            } else {
                1. - camera::smooth(0.60, 1.39, fringe)
            };
            if rng.next() > density * density || gap < 28. {
                continue;
            }
            if t > 0.58 && !surveyed && bend + pocket > 0.62 + 0.22 * corridor {
                continue;
            }
            let roll = rng.next();
            let outer = t > 0.78 && fringe > 0.97 && !surveyed;
            let asset = if rail && gap < 340. && plants > 0 && roll < 0.4 {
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
            } else if roll < 0.43 {
                workshop
            } else {
                block
            };
            let width = INNER_WIDTH
                * if outer {
                    0.59 + 0.22 * rng.next()
                } else {
                    0.89 + 0.11 * rng.next()
                };
            let e = asset.extent();
            let scale = width / (2. * e.x.max(e.z));
            if !self.vacant(here, 1.) || !self.water.land(p)? {
                continue;
            }
            let bank = self.shore_axis(p, 460.)?;
            let flow = if avenue.0 < 380. {
                avenue.1.perp()
            } else if gap < 460. {
                tangent
            } else if let Some((_, previous, _)) = next {
                previous
            } else if rectilinear {
                DVec2::from_angle(0.31 * bend + 0.75 * pocket)
                    .rotate(if pocket > 0. { entry } else { entry.perp() })
            } else {
                DVec2::from_angle(bend + pocket).rotate(entry)
            };
            let axis = DVec2::from_angle((rng.next() - 0.5) * 0.13).rotate(bank.unwrap_or(flow));
            if outer && asset != factory && self.steep_drop(p, axis, e * scale)? {
                continue;
            }
            if !self.place_plot(asset, p, axis, MAX_MPP, scale, false, true)? {
                continue;
            }
            if asset == factory {
                plants -= 1;
            }
            let pose = self.instances.last_mut().unwrap();
            let band = (2.6 * t + 0.4 * fringe).clamp(0., 4.);
            let roof = f64::from(block.bounds.max[1]) * INNER_WIDTH / 10.;
            pose.roof = roof * (0.94 + 0.06 * rng.next() - band * 0.068)
                / (scale * f64::from(asset.bounds.max[1]));
            // Vary related finishes in clusters, independent of the placement stream.
            let finish = if !outer && asset != factory {
                // Keep roofs within one run close in colour. The street
                // kit and population band still determine form and height.
                (bend * 1.8 + pocket + 0.22 * roll + phase).rem_euclid(3.) as usize
            } else {
                (bend * 1.8 + roll + phase).rem_euclid(3.) as usize
            };
            let form = if outer || asset == factory {
                0
            } else if roll > 0.77 {
                CORNER
            } else if roll > 0.51
                || (roll > 0.28 && matches!(culture, "east_asia" | "islamic_mena"))
            {
                ROW
            } else {
                0
            };
            pose.pigment = colors.pigment(t, finish) | form;
            if asset != factory {
                frontages::finish(pose, origin, tier, outer, roll);
                if !outer && avenue.0 < 380. {
                    frontages::face_road(pose, axis, avenue.2, 0.48 * boulevard);
                } else if !outer && !rail && gap < 460. {
                    frontages::face_road(pose, axis, project(offset) * EARTH, 36.);
                }
            }
            ground.lot(d, if outer { 0.39 } else { 1. });
            if !outer && t < 0.93 {
                let mut extend = |f: DVec2, count: u8| {
                    let heading = DVec2::from_angle((rng.next() - 0.5) * 0.105).rotate(f);
                    let displacement =
                        heading.perp() * (width * 0.5 + INNER_WIDTH * (0.51 + 0.12 * rng.next()))
                        + heading * (pocket * INNER_WIDTH * 0.44);
                    frontage.push((d + displacement, heading, count));
                };
                match next {
                    None => {
                        extend(axis, if pocket > 0.11 { 1 } else { 2 });
                        extend(-axis, if tier >= 4 || pocket < -0.08 { 1 } else { 3 });
                    }
                    Some((_, prev, n)) if n > 1 => {
                        extend(if prev.dot(axis) < 0. { -axis } else { axis }, n - 1)
                    }
                    _ => {}
                }
            }
        }
        if envelope.is_none() {
            return Ok((0, 0));
        }
        if tier == 1 {
            let lots = &self.instances[start..];
            let served = lots
                .iter()
                .filter(|pose| avenues::nearest(&roads, project(pose.up - up) * EARTH).0 <= 900.)
                .count();
            eprintln!(
                "avenue frontage {city}: {served}/{} plots within 900 m",
                lots.len()
            );
        }
        for &node in &nodes {
            ground.lot(node, 1.);
            if tier == 1 {
                ground.plaza(node);
            }
        }
        // Tree groups punctuate the main boulevards without changing
        // the procedural woodland renderer or its instance budget.
        if tier <= 3 {
            for &[a, b] in &roads {
                let axis = (b - a).normalize();
                let side = if detail.next() < 0.5 { 1. } else { -1. };
                let mut along = 85. + 390. * detail.next();
                let length = a.distance(b);
                while along + 74. < length {
                    let d = a + axis * along;
                    let setback = 64. + 48. * detail.next();
                    self.garden(
                        tree,
                        shifted(origin, d + axis.perp() * side * setback),
                        axis,
                        49. + 44. * detail.next(),
                    )?;
                    let gap = if detail.next() < 0.38 { 130. } else { 481. };
                    along += gap * (0.85 + 0.57 * detail.next());
                }
            }
        }
        let totals = (roads.len(), ground.parks.len());
        let first = self.ground.1.len();
        self.ground.1.extend(
            roads
                .into_iter()
                .enumerate()
                .map(|(i, edge)| corridors::Leg::avenue(city, i, edge.map(|v| shifted(origin, v)))),
        );
        self.index_infill_ways(first);
        self.infill_parks.extend(ground.parks.iter().map(|&(p, axis)| {
            (radial(shifted(origin, p)), east * axis.x + north * axis.y)
        }));
        self.ground.add(ground);
        Ok(totals)
    }

    #[cfg(test)]
    pub(super) fn cities(
        &mut self,
        axes: &traffic::Axes,
        factories: impl Fn(Geo) -> u32,
    ) -> io::Result<()> {
        self.build_cities(axes, &factories, &|_| Ok(()))?;
        self.opening_places(axes, factories, &|_| Ok(()))
    }

    pub(super) fn build_cities(
        &mut self,
        axes: &traffic::Axes,
        factories: impl Fn(Geo) -> u32,
        report: Report<'_>,
    ) -> io::Result<()> {
        self.crossings = corridors::Crossings::read(self.catalog)?;
        let kyoto = [135.7681, 35.0116];
        self.place_landmark("kyoto", kyoto, 3)?;
        let cities = opening_cities()?;
        let (mut layouts, owners) = corridors::layouts()?;
        layouts.insert("kyoto".into(), Default::default());
        let mut districts = vec![(vec![kyoto], 3, "kyoto".to_owned())];
        // Reserve every corrected anchor before any generated core or street.
        for row in cities.iter().filter(|r| supercity(&r.city_key)) {
            let anchors = self.cores(&row.city_key)?;
            districts.push((anchors, 1, row.city_key.clone()));
            self.placed[0] += 1;
        }
        let total = cities.len();
        for (index, row) in cities.into_iter().filter(|r| !supercity(&r.city_key)).enumerate() {
            batch(report, 21, 25, index, total)?;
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
                    let node = layouts
                        .get(&row.city_key)
                        .ok_or_else(|| invalid(&row.city_key))?;
                    self.nearby(&core, node.anchor, -DVec2::Y, MAX_MPP, 1100.)?;
                }
                if self.instances.len() == slot {
                    return Err(invalid(format!(
                        "no dry city core at {} {anchor:?}",
                        row.city_key
                    )));
                }
                self.instances[slot].pigment = palette(&row.city_key, anchor).pigment(0., 0);
            }
            self.placed[usize::from(tier - 1)] += 1;
            districts.push((
                vec![camera::geographic(self.instances[slot].up.to_array())],
                tier,
                row.city_key,
            ));
        }
        if self.landmarks.len() != LANDMARKS.len() + 1 + SUPERCITIES.len() * 4 {
            return Err(invalid("missing or duplicate census landmark"));
        }
        let mut roads = 0;
        let mut parks = 0;
        let mut hamlets = 0;
        let mut with_villages = 0;
        let mut with_parks = 0;
        // Reserve table anchors before procedural infill, even where two
        // neighbouring city districts share the same rural fringe.
        for (index, (city, layout)) in layouts.iter().enumerate() {
            batch(report, 25, 29, index, layouts.len())?;
            let villages = self.hamlets(city, layout.anchor, layout)?;
            hamlets += villages;
            with_villages += usize::from(villages > 0);
        }
        let mut radii = BTreeMap::new();
        for (anchors, tier, city) in &districts {
            let center = anchors
                .iter()
                .map(|&p| radial(p))
                .sum::<DVec3>()
                .normalize();
            let spread = anchors
                .iter()
                .map(|&p| center.distance(radial(p)) * EARTH)
                .fold(0., f64::max);
            radii.insert(
                city.as_str(),
                (
                    center,
                    [0., 3650., 2500., 1560., 995., 665.][*tier as usize] + spread * 0.62,
                ),
            );
        }
        self.approaches(&mut layouts, &owners, &radii, report)?;
        report(35)?;
        self.walls = city_walls::reserve(self)?;
        for line in &self.walls {
            line.connect_gates(&mut layouts)?;
        }
        let total = districts.len();
        for (index, (anchors, tier, city)) in districts.into_iter().enumerate() {
            batch(report, 36, 54, index, total)?;
            let layout = layouts.remove(&city).ok_or_else(|| invalid(&city))?;
            let plants = factories(anchors[0]);
            // Sample buildable plots with the same masks, siting and seed as
            // infill. This pass has no street setbacks or permanent reservations.
            let mut preview = Plan::new(self.catalog, self.water);
            preview.masks = self.masks;
            preview.streets(&anchors, tier, &city, axes, plants, &layout, None)?;
            let (spokes, greens) = self.streets(
                &anchors, tier, &city, axes, plants, &layout, Some(&preview.instances),
            )?;
            roads += spokes;
            parks += greens;
            with_parks += usize::from((2..=6).contains(&greens));
        }
        eprintln!("city ground: {roads} avenue segments, {parks} parks ({with_parks} cities with 2-6), {hamlets} hamlets ({with_villages} cities)");
        if hamlets != 5895 || !layouts.is_empty() || self.instances.len() >= LIMIT {
            return Err(invalid("incomplete opening plan"));
        }
        Ok(())
    }

    pub(super) fn opening_places(
        &mut self,
        axes: &traffic::Axes,
        factories: impl Fn(Geo) -> u32,
        report: Report<'_>,
    ) -> io::Result<()> {
        let mut opening_rows = crate::world::opening_cities::named_rows()?;
        opening_rows.sort_by_key(|row| {
            (
                row.capital_of.is_none(),
                std::cmp::Reverse(row.population.unwrap_or(0)),
                row.id,
            )
        });
        let total = opening_rows.len();
        for (index, row) in opening_rows.into_iter().enumerate() {
            batch(report, 54, 60, index, total)?;
            self.ensure_urban_anchor(
                row.id,
                row.coordinates,
                row.population,
                row.capital_of.is_some(),
                true,
                axes,
                &factories,
            )?;
        }
        self.trim_site_landmarks()?;
        Ok(())
    }

    pub(super) fn named_places(
        &mut self,
        targets: &mut [NamedPlace],
        axes: &traffic::Axes,
        factories: impl Fn(Geo) -> u32,
        report: Report<'_>,
    ) -> io::Result<()> {
        targets.sort_by(|a, b| b.capital.cmp(&a.capital)
            .then_with(|| b.population.unwrap_or(0).cmp(&a.population.unwrap_or(0)))
            .then_with(|| a.id.cmp(&b.id)));
        for (index, place) in targets.iter().enumerate() {
            batch(report, 60, 65, index, targets.len())?;
            self.ensure_urban_anchor(
                &place.id, place.coordinates, place.population, place.capital, place.major,
                axes, &factories,
            )?;
        }
        self.infill_ways = HashMap::new();
        self.infill_parks = Vec::new();
        Ok(())
    }

    // Preserve the original plots through traffic and resource placement.
    // The deck ends and lateral offsets are authored in local X/Z, not
    // centred on the bounds of the towers, foundations or neighbouring quay.
    fn landings(&self, slot: usize, axes: &traffic::Axes, out: &mut Landings) -> io::Result<()> {
        let (ends, z, y, color): ([f64;2], [f64;2], [f32;2], [u8;4]) =
            if self.landmarks.get("eg_gezira_bridge") == Some(&slot) {
                ([-7.11, 7.68], [-0.6725, 1.7575], [1.73, 2.], [31,14,8,255])
            } else if self.landmarks.get("nyc_brooklyn_bridge") == Some(&slot) {
                ([-11.6, 11.6], [-1.375, 1.375], [1.28, 1.62], [19,12,7,255])
            } else { return Ok(()); };
        let pose = self.instances[slot];
        let s = pose.scale;
        let side = pose.up.cross(pose.forward);
        let point = |x: f64, offset: f64| camera::geographic(
            (pose.up + (side*x + pose.forward*offset)/EARTH).normalize().to_array());
        let width = (z[1]-z[0])*s;
        let middle = (z[0]+z[1])*s*0.5;
        let limit = (3.*width).min((ends[1]-ends[0])*s*0.5);
        let mut note = format!(" deck_width_m={width:.1} limit_m={limit:.1}");
        for x in ends {
            let sign = x.signum();
            let at = |distance: f64, offset| point(x*s + sign*distance, offset);
            let mut bank = [0_f64;5];
            let lane = |i: usize| z[0]*s + width*i as f64/4.;
            let mut reason = self.water.land(at(0., middle))?.then_some("already_dry");
            let mut measured = 0;
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            let mut reentry = false;
            for (i, dry) in bank.iter_mut().enumerate() {
                let offset = lane(i);
                let origin = point(0., offset);
                if self.water.land(origin)? {
                    reason.get_or_insert("dry_origin");
                    continue;
                }
                // Follow the first continuous wet interval from under the
                // existing deck. Never jump a spit to reach a second shore.
                let mut wet = -x.abs()*s;
                *dry = limit;
                // A wet far endpoint can lie beyond a dry landing. Only
                // continuous water all the way to the limit rules it out.
                if !self.water.land(at(limit, offset))? {
                    if self.water.clear(origin, at(limit, offset), true)? {
                        reason.get_or_insert("beyond_limit");
                        continue;
                    }
                    reentry = true;
                }
                while *dry - wet > 0.5 {
                    let mid = (wet + *dry)*0.5;
                    if self.water.clear(origin, at(mid, offset), true)? {
                        wet = mid;
                    } else {
                        *dry = mid;
                    }
                }
                if !self.water.land(at(*dry, offset))? {
                    reason.get_or_insert("ambiguous_bank");
                    continue;
                }
                measured += 1;
                lo = lo.min(*dry);
                hi = hi.max(*dry);
                if *dry < -width*0.5 { reason.get_or_insert("deep_inland"); }
            }
            let last = bank.into_iter().fold(0., f64::max);
            // End on a short dry seat. Reject a steep drop or a bank that
            // recedes sharply across the width of this particular deck.
            let run = (last + width*0.5).max(f64::from(y[1])*s);
            let status = 'check: {
                if let Some(rejection) = reason { break 'check rejection; }
                if run - last > width { break 'check "steep"; }
                if last - lo > width { break 'check "skew"; }
                for (i, dry) in bank.into_iter().enumerate() {
                    let offset = lane(i);
                    if !self.water.clear(at(dry,offset), at(run + 24.,offset), false)? {
                        break 'check "short_bank";
                    }
                }
                for d in [last, run] {
                    if !self.water.clear(at(d,lane(0)), at(d,lane(4)), false)? {
                        break 'check "split_bank";
                    }
                }
                let center = at(run*0.5, middle);
                let up = radial(center);
                let radius = 0.5*run.hypot(width);
                if !self.fits_except(up, radius, None, Some(slot)) { break 'check "plot"; }
                if self.crossings.models.iter().any(|span| {
                    let e = span.asset.extent();
                    up.distance(span.up)*EARTH < radius + span.scale*e.x.hypot(e.z) + 2.
                }) { break 'check "span"; }
                if let Some((_,rail)) = axes.lines().find(|&(line,_)| corridor(up,line) < radius + 2.) {
                    break 'check if rail { "rail" } else { "road" };
                }
                let row = (center[1]*8.).floor() as i32;
                if self.infill_ways.get(&row).into_iter().flatten().any(|&i| {
                    self.ground.1[i].lon_lat.windows(2).any(|edge| {
                        let a = radial(edge[0]);
                        edge[0] != edge[1] && corridor(up, (a,radial(edge[1])-a)) < radius + 2.
                    })
                }) { break 'check "ground_leg"; }
                out.meshes.push(Landing {
                    id: pose.asset.id, x: [x as f32, (x + sign*run/s) as f32],
                    z: z.map(|v|v as f32), y, color,
                });
                "joined"
            };
            let side = if x < 0. { "-X" } else { "+X" };
            let gap = if measured == 0 { "?".to_owned() } else { format!("{lo:.1}..{hi:.1}") };
            note.push_str(&format!(" {side}_gap_m={gap}({measured}/5):{status}"));
            if reentry { note.push_str(",wet_limit"); }
        }
        out.notes.insert(slot, note);
        Ok(())
    }

    // Protect the house used to size each landmark and any closer late infill.
    pub(super) fn finish_town_infill(&mut self, axes: &traffic::Axes) -> io::Result<Landings> {
        let mut landings = Landings::default();
        let mut sites = std::mem::take(&mut self.site_neighbours);
        sites.sort_unstable_by(|a, b| a.0.x.total_cmp(&b.0.x));
        let reach = sites.iter().map(|&(_, r)| r).fold(0., f64::max);
        for (i, factor) in std::mem::take(&mut self.town_infill) {
            let pose = &mut self.instances[i];
            let p = pose.up;
            let first = sites.partition_point(|&(q, _)| p.x - q.x > reach);
            if sites[first..].iter().take_while(|&&(q, _)| q.x - p.x <= reach)
                .any(|&(q, r)| p.distance(q) <= r)
            {
                continue;
            }
            pose.scale *= factor;
        }
        // Deferred rotations must fit the finished plots and route spans.
        for (slot, forward) in std::mem::take(&mut self.bridge_facings) {
            let pose = Pose { forward, ..self.instances[slot] };
            if self.bridge_fits(pose, Some(slot)) {
                self.instances[slot] = pose;
                self.landings(slot, axes, &mut landings)?;
            }
        }
        self.fit_industrial_plots()?;
        Ok(landings)
    }

    // Keep the original yards reserved through street and traffic placement.
    // Size the installed kit once, against the finished blocks on this bank.
    fn fit_industrial_plots(&mut self) -> io::Result<()> {
        for (slot, anchor) in std::mem::take(&mut self.industrial_plots) {
            let site = self.instances[slot];
            let center = camera::geographic(site.up.to_array());
            let extent = site.asset.extent();
            let radius = extent.x.hypot(extent.z) * site.scale;
            let reach = radius + 2. * INNER_WIDTH;
            let mut nearby = Vec::new();
            for house in &self.instances {
                if house.pigment == 0 || house.pigment >= GARDEN { continue; }
                let distance = site.up.distance_squared(house.up);
                if distance <= (reach / EARTH).powi(2) {
                    nearby.push((distance, house));
                }
            }
            nearby.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut widths = Vec::new();
            for (_, house) in nearby {
                if self.water.clear(center, camera::geographic(house.up.to_array()), false)? {
                    let e = house.asset.extent();
                    widths.push(2. * e.x.max(e.z) * house.scale);
                    if widths.len() == 3 { break; }
                }
            }
            // Use the median so a lone corner plot cannot set the scale.
            // Without a street use the standard town frontage before inset.
            widths.sort_by(f64::total_cmp);
            let frontage = match widths.as_slice() {
                [_, b, _] => *b,
                [a, b] => (*a + *b) * 0.5,
                [a] => *a,
                _ => INNER_WIDTH * 0.82,
            };
            // Use the low end of the landmark range for the full diagonal,
            // so even a three-quarter view stays close to one frontage.
            // Never shrink a surveyed point out of its original building.
            let side = site.up.cross(site.forward);
            let back = (radial(anchor) - site.up) * EARTH;
            let required = (back.dot(side).abs() / extent.x)
                .max(back.dot(site.forward).abs() / extent.z);
            let scale = (1.4 * frontage.min(INNER_WIDTH) / (2. * extent.x.hypot(extent.z)))
                .max(29.).max(required);
            if scale < site.scale {
                self.instances[slot].scale = scale;
            }
        }
        Ok(())
    }

    fn dry_town_anchor(&self, anchor: Geo) -> io::Result<Option<Geo>> {
        if self.water.land(anchor)? {
            return Ok(Some(anchor));
        }
        for ring in 1..=9 {
            let dist = f64::from(ring * 200);
            let steps = ring * 12;
            for j in 0..steps {
                let angle = std::f64::consts::TAU * f64::from(j) / f64::from(steps);
                let p = shifted(anchor, DVec2::from_angle(angle) * dist);
                if self.water.land(p)? {
                    return Ok(Some(p));
                }
            }
        }
        Ok(None)
    }

    fn count_architecture_within(&self, center_up: DVec3, radius_m: f64) -> usize {
        let chord_sq = (radius_m / EARTH).powi(2);
        self.instances
            .iter()
            .filter(|pose| {
                pose.asset.architecture && pose.up.distance_squared(center_up) <= chord_sq
            })
            .count()
    }

    fn steep_drop(&mut self, p: Geo, axis: DVec2, size: DVec3) -> io::Result<bool> {
        let Some(dem) = &mut self.elevation else {
            return Ok(false);
        };
        let a = axis * size.z;
        let b = axis.perp() * size.x;
        let mut lo = dem.sample(p)?;
        let mut hi = lo;
        for v in [a + b, a - b, -a - b, b - a] {
            let h = dem.sample(shifted(p, v))?;
            lo = lo.min(h);
            hi = hi.max(h);
        }
        Ok(hi - lo > 42.)
    }

    fn ensure_urban_anchor(
        &mut self,
        id: &str,
        anchor: Geo,
        population: Option<u64>,
        is_capital: bool,
        is_major_symbol: bool,
        axes: &traffic::Axes,
        factories: &impl Fn(Geo) -> u32,
    ) -> io::Result<()> {
        if self.instances.len() + 2048 >= LIMIT {
            return Ok(());
        }
        let Some(center) = self.dry_town_anchor(anchor)? else {
            return Ok(());
        };
        let center_up = radial(center);
        let (eff_tier, check_radius, min_buildings) =
            urban_floor(population, is_capital, is_major_symbol);
        let existing = self.count_architecture_within(center_up, check_radius);
        if existing >= min_buildings {
            return Ok(());
        }
        let mut ran_streets = false;
        if existing == 0 {
            let culture = kit(center);
            let core = match eff_tier {
                2 => format!("t2_{culture}_core_civic"),
                3 => format!("t3_{culture}_regional_core"),
                4 => format!("t4_{culture}_civic_square"),
                _ => format!("t5_{culture}_rural_hub"),
            };
            let asset = self.catalog.get(&core)?;
            let scale = [0., 8., 7., 6., 5., 4.5][eff_tier as usize];
            let slot = self.instances.len();
            for factor in [scale, scale * 0.65, 1.] {
                if self.place_scaled(asset, center, -DVec2::Y, MAX_MPP, factor)? {
                    break;
                }
            }
            if self.instances.len() == slot {
                self.nearby(&core, center, -DVec2::Y, MAX_MPP, 1200.)?;
            }
            if self.instances.len() > slot {
                self.instances[slot].pigment = palette(id, center).pigment(0., 0);
                self.placed[usize::from(eff_tier - 1)] += 1;
                let core_pos = camera::geographic(self.instances[slot].up.to_array());
                let layout = corridors::Layout {
                    anchor: core_pos,
                    ..Default::default()
                };
                let plants = factories(core_pos);
                let mut preview = Plan::new(self.catalog, self.water);
                preview.masks = self.masks;
                preview.streets(&[core_pos], eff_tier, id, axes, plants, &layout, None)?;
                self.streets(
                    &[core_pos],
                    eff_tier,
                    id,
                    axes,
                    plants,
                    &layout,
                    Some(&preview.instances),
                )?;
                ran_streets = true;
            }
        }
        let after_streets = self.count_architecture_within(center_up, check_radius);
        if after_streets < min_buildings {
            let placed = self.top_up_town(
                id,
                center,
                eff_tier,
                check_radius,
                min_buildings - after_streets,
                existing > 0,
                axes,
            )?;
            if !ran_streets && existing < 6 && !placed.is_empty() {
                let radius = [0., 3650., 2500., 1560., 995., 665.][eff_tier as usize];
                let mut ground = crate::terrain::District::new(
                    center,
                    check_radius,
                    radius,
                    eff_tier,
                    palette(id, center),
                );
                ground.lot(DVec2::ZERO, 1.);
                for offset in placed {
                    ground.lot(offset, 0.9);
                }
                self.ground.add(ground);
            }
        }
        Ok(())
    }

    fn top_up_town(
        &mut self,
        id: &str,
        center: Geo,
        tier: u8,
        check_radius: f64,
        need: usize,
        existing_district: bool,
        axes: &traffic::Axes,
    ) -> io::Result<Vec<DVec2>> {
        let culture = kit(center);
        let block = self.catalog.get(street_kit(culture))?;
        let homes = self.catalog.get(&format!("t5_{culture}_sparse_homes"))?;
        let suburb = self.catalog.get(&format!("t2_{culture}_suburb"))?;
        let compact = self.catalog.get(&format!("t4_{culture}_compact_block"))?;
        let workshop = self.catalog.get(&format!("t2_{culture}_workshop"))?;
        let merchant = self.catalog.get(&format!("t2_{culture}_core_commercial"))?;
        let colors = palette(id, center);
        let [east, north, up] = camera::frame(center).map(DVec3::from_array);
        let project = |v: DVec3| DVec2::new(east.dot(v), north.dot(v));
        let lines: Vec<_> = axes
            .lines()
            .filter(|(line, _)| corridor(up, *line) < check_radius + 500.)
            .collect();
        let mut rng = Stream(seed(id).rotate_left(7).max(1));
        let phase = rng.next() * std::f64::consts::TAU;
        let max_attempts = (need * 42).max(1);
        let max_r = check_radius * 0.96;
        // Only completed town streets supply frontages. Keep every other
        // ground leg (including the actual trimmed tracks) clear of plots.
        let mut streets = Vec::new();
        let mut through = Vec::new();
        let row = (center[1] * 8.).floor() as i32;
        for &i in self.infill_ways.get(&row).into_iter().flatten() {
            let leg = &self.ground.1[i];
            let edges = if leg.edge_id.starts_with("avenue:") { &mut streets } else { &mut through };
            for pair in leg.lon_lat.windows(2) {
                let a = radial(pair[0]);
                let b = radial(pair[1]);
                if a == b || corridor(up, (a, b - a)) > check_radius + 500. { continue; }
                let edge = [a, b].map(|v| project(v - up) * EARTH);
                if edge[0] != edge[1] { edges.push(edge); }
            }
        }
        let parks: Vec<_> = self.infill_parks.iter()
            .filter(|(p, _)| up.distance(*p) * EARTH <= check_radius + 700.)
            .map(|&(p, axis)| (project(p - up) * EARTH, project(axis)))
            .collect();
        let boulevard = [0., 159., 145., 90., 76., 64.][tier as usize];
        let fronts = if existing_district {
            avenues::frontage_plots(&streets, max_r, boulevard, need * 6)
        } else {
            Vec::new()
        };
        let mut front_rng = Stream(rng.0);
        let mut placed = Vec::with_capacity(need);
        let roof_ref = f64::from(block.bounds.max[1]) * INNER_WIDTH / 10.;
        for attempt in 0..fronts.len() + max_attempts {
            if placed.len() >= need || self.instances.len() + 2048 >= LIMIT {
                break;
            }
            // The frontage pass never advances the original spiral stream.
            let (d, r, rng) = if let Some(&d) = fronts.get(attempt) {
                (d, d.length(), &mut front_rng)
            } else {
                let step = attempt - fronts.len();
                let frac = (step as f64 / max_attempts as f64).sqrt();
                let r = 110. + (max_r - 110.).max(0.) * frac;
                let angle = phase + step as f64 * 2.399963229728653;
                (DVec2::from_angle(angle) * r, r, &mut rng)
            };
            let avenue = avenues::nearest(&streets, d);
            if avenue.0 < boulevard || parks.iter().any(|&(center, v)| {
                let local = d - center;
                local.dot(v).hypot(local.dot(v.perp()) / 0.62) < v.length() * (v.length() + 107.)
            }) {
                continue;
            }
            let p = shifted(center, d);
            let here = radial(p);
            if !self.water.land(p)? {
                continue;
            }
            let faces_street = avenue.0 < 380.
                && self.water.clear(p, shifted(center, d - avenue.2), false)?;
            if attempt < fronts.len() && !faces_street {
                continue;
            }
            let mut nearest = (1e6, DVec2::ZERO, false, DVec3::ZERO);
            for &(line, rail) in &lines {
                let offset = corridor_offset(here, line);
                let gap = offset.length() * EARTH;
                if gap < nearest.0 {
                    nearest = (gap, project(line.1).normalize_or_zero(), rail, offset);
                }
            }
            let (gap, tangent, rail, offset) = nearest;
            let corridor_gap = gap.min(avenues::nearest(&through, d).0);
            if corridor_gap < 26. {
                continue;
            }
            let t = r / check_radius.max(1.);
            let roll = rng.next();
            let outer = t > 0.72 && tier >= 4;
            let asset = if outer {
                if roll < 0.60 {
                    homes
                } else {
                    suburb
                }
            } else if roll < 0.14 {
                merchant
            } else if roll < 0.34 {
                compact
            } else if roll < 0.48 {
                workshop
            } else {
                block
            };
            let flow = if faces_street {
                avenue.1.perp()
            } else if let Some(bank) = self.shore_axis(p, 380.)? {
                bank
            } else if gap < 460. && tangent != DVec2::ZERO {
                tangent
            } else {
                DVec2::from_angle(phase + 0.35 * (d.dot(DVec2::new(0.0017, 0.0009))).sin())
            };
            let axis = DVec2::from_angle((rng.next() - 0.5) * 0.14).rotate(flow);
            let e = asset.extent();
            let mut succeeded = false;
            for width_factor in [0.82, 0.64, 0.48] {
                let width = INNER_WIDTH * width_factor;
                let scale = width / (2. * e.x.max(e.z));
                if corridor_gap < e.x.hypot(e.z) * scale + 26. || self.steep_drop(p, axis, e * scale)? {
                    continue;
                }
                if self.place_plot(asset, p, axis, MAX_MPP, scale, false, true)? {
                    let pose = self.instances.last_mut().unwrap();
                    let band = (t * 3.).floor().min(4.);
                    pose.roof = roof_ref * (0.94 + 0.06 * rng.next() - band * 0.068)
                        / (scale * f64::from(asset.bounds.max[1]));
                    let finish = (phase + d.dot(DVec2::new(0.0017, 0.0009))
                        + 0.35 * roll).rem_euclid(3.) as usize;
                    let form = if outer {
                        0
                    } else if roll > 0.77 {
                        CORNER
                    } else if roll > 0.51
                        || (roll > 0.28 && matches!(culture, "east_asia" | "islamic_mena"))
                    {
                        ROW
                    } else {
                        0
                    };
                    pose.pigment = colors.pigment(t, finish) | form;
                    frontages::finish(pose, center, tier, outer, roll);
                    if !outer && faces_street {
                        frontages::face_road(pose, axis, avenue.2, 0.48 * boulevard);
                    } else if !outer && !rail && gap < 460. {
                        frontages::face_road(pose, axis, project(offset) * EARTH, 36.);
                    }
                    // The common roof reference cancels the original width
                    // factor vertically. Scale all three axes together after
                    // siting (a 131 m outer plot becomes about 97 m).
                    let inset = 0.40 * (0.82 - width_factor) + 0.12 * camera::smooth(0.48, 0.96, t);
                    if inset > 0. {
                        self.town_infill.push((self.instances.len() - 1, 1. - inset));
                    }
                    placed.push(d);
                    succeeded = true;
                    break;
                }
            }
            if !succeeded {
                continue;
            }
        }
        Ok(placed)
    }

    fn trim_site_landmarks(&mut self) -> io::Result<()> {
        // Cap adjacent blocks where tightly spaced anchors forced smaller
        // landmarks. Only shrink existing footprints, keeping streets intact.
        for &slot in self.landmarks.values() {
            let site = self.instances[slot];
            if site.pigment != SITE_PIGMENT || site.longest() + 1e-6 >= INNER_WIDTH * 1.4 {
                continue;
            }
            let nearest = site.nearest_house(&self.instances)?;
            let reach = site.up.distance(nearest.up) + INNER_WIDTH / EARTH;
            for house in &mut self.instances {
                if house.pigment != 0 && house.pigment < GARDEN
                    && site.up.distance_squared(house.up) <= reach * reach
                {
                    house.scale *= (site.longest() / (1.41 * house.longest())).min(1.);
                }
            }
        }
        // Some street kits have off-centre bounds. Trim against the actual
        // nearest building after infill, never growing the reserved footprint.
        for &slot in self.landmarks.values() {
            let site = self.instances[slot];
            if site.pigment == SITE_PIGMENT {
                let neighbour = site.nearest_house(&self.instances)?;
                self.site_neighbours.push((site.up, site.up.distance(neighbour.up)));
                let ratio = 1.69 * neighbour.longest() / site.longest();
                self.instances[slot].scale *= ratio.min(1.);
            }
        }
        Ok(())
    }

    // A centre beside a river or an existing street can accept a miniature
    // before the full works has been tried on the same parcel. Only the
    // dated mills get this short search. Keep the nearest dry anchor inside
    // the oriented footprint and never cross a channel to find more room.
    fn mill_plot(&mut self, asset: Asset, p: Geo, axes: &traffic::Axes) -> io::Result<bool> {
        use wwo_map_lab::military_grid::MilitaryCell;
        let cell = MilitaryCell::at(p, 5);
        let mut anchor = None;
        for scale in [79., 53.] {
            let size = asset.extent() * scale;
            let radius = size.x.hypot(size.z);
            for i in 0..=(radius / 17.) as usize {
                let delta = DVec2::from_angle(i as f64 * 2.399963) * (i as f64 * 17.);
                let q = shifted(p, delta);
                if MilitaryCell::at(q, 5) != cell || !self.water.land(q)? {
                    continue;
                }
                // Read the bank once at the first dry position. The long
                // frontage follows the bank, with the stacks behind the roof.
                let (dry, origin, axis) = if let Some(previous) = anchor {
                    previous
                } else {
                    let mut axis = self.shore_axis(q, 350.)?
                        .map_or(DVec2::new(0.6, -0.8), |bank| bank.perp());
                    if axis.y > 0. { axis = -axis; }
                    *anchor.insert((q, delta, axis))
                };
                if !self.vacant(radial(q), radius + 2.)
                    || (q != dry && !self.water.clear(dry, q, false)?)
                {
                    continue;
                }
                let d = delta - origin;
                for facing in [axis, -DVec2::Y] {
                    if d.dot(facing).abs() <= size.z && d.dot(facing.perp()).abs() <= size.x
                        && self.place_scaled(asset, q, facing, 125., scale)?
                    {
                        return Ok(true);
                    }
                }
            }
        }
        // A spiral can miss the strip where the long shop fits parallel
        // to the bank. Only retry on the original dry anchor, never on a
        // substitute shore. Leave the old small-scale fallback untouched.
        if !self.water.land(p)? {
            return Ok(false);
        }
        'size: for scale in [79., 53., 29.] {
            let mut checked_routes = false;
            let size = asset.extent() * scale;
            let radius = size.x.hypot(size.z);
            let Some(bank) = self.shore_axis(p, size.z)? else { continue; };
            let inland = bank.perp();
            // Half the angular spacing of the bank estimate after
            // averaging its two boundary rays.
            let turn = std::f64::consts::PI / 24.;
            let medium = scale == 29.;
            // A bend can put water on both sides of a centred frontage.
            // Try either end of the shop at the surveyed point. Include the
            // two cardinal faces of a stepped bank, directed into dry land.
            let mut normals = vec![inland];
            if medium {
                for axis in [DVec2::Y, DVec2::X] {
                    let dot = axis.dot(inland);
                    if dot.abs() > 0.1 && dot.abs() < 0.9999 {
                        normals.push(axis * dot.signum());
                    }
                }
            } else {
                normals.extend([-turn, turn].map(|angle| DVec2::from_angle(angle).rotate(inland)));
            }
            let offsets: &[(f64, f64)] = if medium {
                &[(0.75, 0.95), (-0.75, 0.95), (0.95, 0.95), (-0.95, 0.95),
                  (0.999, 0.995), (-0.999, 0.995)]
            } else {
                &[(0., 0.78), (0., 0.95)]
            };
            for normal in normals {
                let facing = if normal.y > 0. { -normal } else { normal };
                for &(along, inset) in offsets {
                    let delta = normal * (size.z * inset) + normal.perp() * (size.x * along);
                    if delta.dot(inland) <= 0. { continue; }
                    let q = shifted(p, delta);
                    if medium {
                        // Test the actual local axes at the shifted centre.
                        let [east, north, up] = camera::frame(q).map(DVec3::from_array);
                        let back = (radial(p) - up) * EARTH;
                        let local = DVec2::new(back.dot(east), back.dot(north));
                        if local.dot(facing).abs() >= size.z || local.dot(facing.perp()).abs() >= size.x {
                            continue;
                        }
                    }
                    if MilitaryCell::at(q, 5) != cell || !self.vacant(radial(q), radius + 2.)
                        || !self.water.land(q)? || !self.water.clear(p, q, false)?
                    {
                        continue;
                    }
                    if !checked_routes {
                        // A corner placement can shift the centre by a full
                        // plot radius. Retain the widest boulevard setback.
                        let shift = if medium { radius } else { size.z };
                        let reach = shift + radius + 159.;
                        let margin = (reach / EARTH).to_degrees();
                        let up = radial(p);
                        if axes.lines().any(|(line, _)| corridor(up, line) < reach)
                            || self.ground.1.iter().any(|leg| leg.lon_lat.windows(2).any(|edge| {
                                let [a, b] = [edge[0], edge[1]];
                                // Bound arc length before projecting distant legs.
                                let span = (b[1] - a[1]).abs() + (b[0] - a[0]).abs();
                                if a == b || (a[1] - p[1]).abs() > span + margin {
                                    return false;
                                }
                                let start = radial(a);
                                corridor(up, (start, radial(b) - start)) < reach
                            }))
                        {
                            continue 'size;
                        }
                        checked_routes = true;
                    }
                    if self.place_scaled(asset, q, facing, 125., scale)? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    // Run after the other parcels and traffic windows have been fixed.
    // A traded salt balance or a calibrated district centre alone cannot
    // establish a shaft. Require the very same working in both catalogues.
    pub(super) fn rock_salt(&mut self) -> io::Result<()> {
        use wwo_map_lab::{military_grid::MilitaryCell, mineral_lifecycle,
            resource_geography::{EntityKind, Evidence, Geometry}};
        let directory = Directory::opening();
        let mut cells = std::collections::BTreeSet::new();
        for (_, good, mine) in mineral_lifecycle::opening().iter() {
            if Some(good) != ResourceType::Salt.commodity_id()
                || !mine.discovered() || mine.opening_capacity_milli() == 0
            {
                continue;
            }
            let Some(r) = directory.by_id(mine.id()) else { continue };
            let Geometry::Point(anchor) = &r.geometry else { continue };
            if r.resource_type != ResourceType::Salt || r.variant.as_deref() != Some("Halite")
                || r.kind != EntityKind::Working || r.development_status != Development::Working
                || r.evidence_status != Evidence::Confirmed || mine.anchor() != *anchor
                || !worksites::working_year(r, 1900)
            {
                continue;
            }
            let Some(cell) = MilitaryCell::at(*anchor, 5) else { continue };
            if cells.contains(&cell) { continue; }
            // Share the winding gear, not the coal label or activity.
            // Try only the recorded point, shrinking to fit the dry plot.
            let asset = self.catalog.get("site_coal_mine")?;
            for scale in [79., 53., 29., 16.] {
                if self.place_scaled(asset, *anchor, DVec2::new(0.6, -0.8), 125., scale)?
                    || self.place_scaled(asset, *anchor, DVec2::Y, 125., scale)?
                {
                    cells.insert(cell);
                    self.worksites.plots.insert(self.instances.len() - 1, worksites::Site::Halite(r));
                    break;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn resources(&mut self, routes: &traffic::Routes) -> io::Result<()> {
        self.facilities(routes)?;
        self.representative_sites()
    }

    pub(super) fn facilities(&mut self, routes: &traffic::Routes) -> io::Result<()> {
        use wwo_map_lab::military_grid::MilitaryCell;
        let start = self.instances.len();
        // Same physical grid as the resource/military overlay. Coalesce only
        // identical activities in one cell. Never move a site into a neighbour.
        let mut cells = std::collections::BTreeSet::new();
        let mut site = |key: &str, p: Geo, quay: bool, source: Option<worksites::Site>| -> io::Result<()> {
            let Some(cell) = MilitaryCell::at(p, 5) else {
                return Ok(());
            };
            let asset = self.catalog.get(key)?;
            if cells.contains(&(cell, asset.id)) {
                return Ok(());
            }
            let mill = matches!(&source, Some(worksites::Site::Mill(_)));
            let mut placed = mill && self.mill_plot(asset, p, &routes.axes)?;
            let scales = if quay { [67., 39., 29., 16.] } else { [79., 53., 29., 16.] };
            for i in 0..=160 {
                if placed { break; }
                let axis = DVec2::from_angle(i as f64 * 2.399963);
                let q = shifted(p, axis * (i as f64 * 17.));
                if MilitaryCell::at(q, 5) != Some(cell) || !self.water.land(q)? {
                    continue;
                }
                let direction = if quay {
                    let Some(bank) = self.shore_axis(q, 350.)? else {
                        continue;
                    };
                    bank
                } else if mill {
                    -DVec2::Y
                } else {
                    DVec2::Y
                };
                // A three-quarter view separates the sheaves, engine
                // house and low heaps. Retain the cardinal fallback on a
                // tight bank, at the same centre and before reducing size.
                for scale in scales {
                    if (key == "site_coal_mine"
                        && self.place_scaled(asset, q, DVec2::new(0.6, -0.8), 125., scale)?)
                        || self.place_scaled(asset, q, direction, 125., scale)?
                    {
                        placed = true;
                        break;
                    }
                }
            }
            if placed {
                cells.insert((cell, asset.id));
                if matches!(key, "site_heavy_mill" | "site_coal_mine")
                    && self.instances.last().unwrap().scale > 29.
                {
                    self.industrial_plots.push((self.instances.len() - 1, p));
                }
                // A confined lot can fall back to the two smallest scales.
                // Keep the ground axes, pivot and installation unchanged.
                // The shared vertical axis also carries fittings, a working
                // stack's cap and the projected bounds of the callout.
                if matches!(key, "site_heavy_mill" | "site_coal_mine" | "site_sea_port" | "site_river_wharf") {
                    let pose = self.instances.last_mut().unwrap();
                    if pose.scale <= 29. {
                        pose.roof = if pose.scale <= 16. { 1.30 } else { 1.15 };
                    }
                }
                if let Some(work) = source {
                    self.worksites.plots.insert(self.instances.len() - 1, work);
                }
            }
            Ok(())
        };
        for (kind, key) in [
            (ResourceType::Oil, "site_oil_derrick"),
            (ResourceType::Coal, "site_coal_mine"),
            (ResourceType::Iron, "site_iron_quarry"),
        ] {
            for r in Directory::opening()
                .in_view(kind, Bounds::WORLD, 1900)
                .filter(|r| {
                    r.development_status == Development::Working
                        && r.discovered_on.is_none_or(|y| y <= 1900)
                        && r.first_production_year.is_none_or(|y| y <= 1900)
                        && r.last_production_year.is_none_or(|y| y >= 1900)
                })
            {
                let anchor = r.geometry.anchor();
                site(key, anchor, false, Some(worksites::Site::Mine {
                    id: r.resource_id.clone(), anchor,
                }))?;
            }
        }
        // Dated steelworks in industrial_enterprises_1900.json. Yawata
        // has not opened yet. District totals cannot identify other parcels.
        for (p, firm) in [
            ([6.996, 51.462], "firm:fried_krupp"),
            ([-79.916, 40.41], "firm:carnegie_steel"),
        ] {
            site("site_heavy_mill", p, false, Some(worksites::Site::Mill(firm)))?;
        }
        for (kind, paths) in [
            ("site_river_wharf", &routes.rivers),
            ("site_sea_port", &routes.sea),
        ] {
            for path in paths.values() {
                for &p in path.first().into_iter().chain(path.last()) {
                    site(kind, p, true, None)?;
                }
            }
        }
        eprintln!("P77 occupied 5km site/type pairs={}", cells.len());
        self.facility_slots = start..self.instances.len();
        Ok(())
    }

    pub(super) fn representative_sites(&mut self) -> io::Result<()> {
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
                    if self.nearby(key, p, DVec2::X, 95., 220.)?.is_some() {
                        break;
                    }
                }
            }
        }

        Ok(())
    }
}
