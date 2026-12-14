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

// The nine original T1 districts retain their anchor and street density.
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

pub(super) struct Plan<'a> {
    catalog: &'a Catalog<'a>,
    water: &'a dyn Surface,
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
        let [x, y, z] = cell(up);
        // The reserved radius is rounded down to whole cells. Include
        // the partial reach of both plots across the next cell boundary.
        let d = (r / CELL).ceil() as i32 + 1;
        for i in x - d..=x + d {
            for j in y - d..=y + d {
                for k in z - d..=z + d {
                    if self.occupied.get(&[i, j, k]).is_some_and(|rows| {
                        rows.iter()
                            .any(|&(q, t)| up.distance_squared(q) < ((r + t) / EARTH).powi(2))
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
        let r = if landmark { radius * 1.15 } else { radius } + 2.;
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

    pub(super) fn cities(
        &mut self,
        axes: &traffic::Axes,
        factories: impl Fn(Geo) -> u32,
    ) -> io::Result<()> {
        // Kyoto has no census record. It is a visual plot only.
        self.place_landmark("kyoto", [135.7681, 35.0116], 3)?;
        let cities = opening_cities()?;
        let mut districts = Vec::with_capacity(cities.len());
        // Reserve all bespoke footprints before laying out any street.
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
            let site = key
                .map(|name| self.place_landmark(name, anchor, tier))
                .transpose()?;
            districts.push((row, site.unwrap_or(anchor), tier, key));
        }
        if self.landmarks.len() != LANDMARKS.len() + 1 {
            return Err(invalid("missing or duplicate census landmark"));
        }
        for (row, p, tier, key) in districts {
            let count = factories(p);
            let culture = kit(p);
            let h = seed(&row.city_key);
            let (rail, river) = axes.nearest(p);
            // Shore gradient points inland. At rivers and rail junctions
            // favor the local tangent rather than a national compass axis.
            let mut inward = DVec2::ZERO;
            for n in 0..24 {
                let unit = DVec2::from_angle(f64::from(n) * std::f64::consts::TAU / 24.);
                for (d, w) in [
                    (300., 3.),
                    (700., 2.),
                    (1350., 1.),
                    (2250., 0.65),
                    (3100., 0.5),
                ] {
                    if !self.water.land(shifted(p, unit * d))? {
                        inward -= unit * w;
                    }
                }
            }
            let coast = inward.length() > 4.;
            let axis = if coast {
                inward.normalize().perp()
            } else {
                river
                    .or(rail)
                    .unwrap_or_else(|| DVec2::from_angle(f64::from(h % 360).to_radians()))
            };
            let mpp = MAX_MPP;
            let scale = [0., 8., 7., 6., 5., 4.5][tier as usize];
            let mut located = key.map(|_| p);
            if key.is_none() {
                let core = match tier {
                    2 => format!("t2_{culture}_core_civic"),
                    3 => format!("t3_{culture}_regional_core"),
                    4 => format!("t4_{culture}_civic_square"),
                    _ => format!("t5_{culture}_rural_hub"),
                };
                let core_asset = self.catalog.get(&core)?;
                for factor in [scale, scale * 0.65, 1.] {
                    if self.place_scaled(core_asset, p, axis, mpp, factor)? {
                        located = Some(p);
                        break;
                    }
                }
                for search in [1550., 4500.] {
                    if located.is_none() {
                        located = self.nearby(&core, p, axis, mpp, search)?;
                    }
                }
            }
            let Some(origin) = located else {
                #[cfg(test)]
                eprintln!("Unplaced city {} at {p:?}", row.city_key);
                continue;
            };
            self.placed[usize::from(tier - 1)] += 1;
            let (middle, outer) = match tier {
                1 => (110, 104),
                2 => (66, 64),
                3 => (32, 28),
                4 => (24, 0),
                _ => (10, 0),
            };
            let width = if let Some(name) = key {
                let slot = self.landmarks[name];
                let pose = self.instances[slot];
                let size = pose.asset.extent() * pose.scale;
                size.x.hypot(size.z) * 1.15 + 34. * scale
            } else {
                76. * scale
            };
            // Explicit empty plots at the edge of built-up areas. Like every
            // model they need a free footprint, never a coplanar stack.
            let ground = match tier {
                1 | 2 if coast => "global_ground_quay_paving",
                1 | 2 => "global_ground_cobblestone",
                3 => "global_ground_packed_earth",
                4 => "global_ground_meadow",
                _ => "global_ground_farmland",
            };
            self.place_scaled(
                self.catalog.get(ground)?,
                shifted(origin, axis.perp() * (-width)),
                axis,
                175.,
                scale,
            )?;
            if tier >= 4 && rail.is_some() {
                self.place_scaled(
                    self.catalog.get("global_standard_rail_station")?,
                    shifted(origin, axis * width),
                    axis,
                    245.,
                    scale,
                )?;
            }
            for i in 0..middle + outer {
                let inner = i < middle;
                let j = if inner { i } else { i - middle };
                let role = match tier {
                    5 => format!("t5_{culture}_sparse_homes"),
                    4 => format!("t4_{culture}_compact_block"),
                    _ if !inner && j == 0 && coast => "global_stone_quay_crane".to_string(),
                    _ if inner && j == 0 && rail.is_some() => {
                        format!("t2_{culture}_railway_station")
                    }
                    _ if inner && j == 1 && tier <= 2 => format!("t2_{culture}_core_commercial"),
                    _ if !inner && j < 1 + count.min(5) => format!("t2_{culture}_factory"),
                    _ if !inner => format!("t2_{culture}_suburb"),
                    _ if j % 4 == 2 => format!("t2_{culture}_workshop"),
                    _ => format!("t2_{culture}_neighborhood"),
                };
                let asset = self.catalog.get(&role)?;
                // Unequal blocks follow the dominant water/rail tangent. Side
                // streets branch off on separate bearings, never concentric rings.
                let salt = h.wrapping_add(i * 7919).rotate_left(i % 23);
                let width_scale = scale * (0.79 + f64::from(salt % 39) * 0.01);
                let side = if i % 2 == 0 { 1. } else { -1. };
                let lanes = [0, 8, 6, 4, 3, 2][tier as usize];
                let block = i / 2;
                let row = (block + h % lanes) % lanes;
                let station = block / lanes;
                let lane = if coast {
                    -f64::from(row)
                } else {
                    f64::from(row) - f64::from(lanes - 1) * 0.5
                };
                let spine = if !inner && i % 3 == 0 {
                    rail.unwrap_or(axis)
                } else {
                    axis
                };
                let step = scale * 64.;
                let drift = (f64::from((salt >> 7) % 25) - 12.) * 0.028;
                let offset = (f64::from((salt >> 15) % 19) - 9.) * 0.041;
                // Move streets towards the centre off the main axis. Leave the
                // reserved landmark plot open, without a gap across the city.
                let gap = width * (1. - lane.abs() * 0.38).max(0.24);
                let distance = gap + step * (f64::from(station) + drift);
                let bend = (distance / 1900. + f64::from(h % 9)).sin() * 0.22;
                let bearing = DVec2::from_angle(bend + drift * 0.32).rotate(spine);
                for retry in 0..6 {
                    let along = side * (distance + f64::from(retry) * step * 0.39);
                    let cross = step
                        * (lane + offset + bend * f64::from(station)
                            - if coast {
                                f64::from(retry) * 0.68
                            } else {
                                side * f64::from(retry) * 0.43
                            });
                    let q = shifted(origin, spine * along + spine.perp() * cross);
                    let limit = if inner { 280. } else { 250. };
                    if self.place_scaled(asset, q, bearing, limit, width_scale)? {
                        break;
                    }
                }
            }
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
