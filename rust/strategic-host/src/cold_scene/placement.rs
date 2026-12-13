use super::*;
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
};
use wwo_map_lab::resource_geography::{Bounds, Development, Directory, LandGrid, ResourceType};

pub(super) const MAX_MPP: f64 = 260.;
const CELL: f64 = 512.;
const LIMIT: usize = 24_000;

// Bind city identities, not translated names. The census locations describe
// agglomerations; put their bespoke composites at the represented quarter.
// The two imperial capitals deliberately share the one authored mesh.
const CORES: [(&str, &str, Geo); 9] = [
    ("reba:chandler:817", "london", [-0.1268, 51.4995]),
    ("reba:chandler:996", "new_york", [-74.0105, 40.7074]),
    ("reba:chandler:1081", "paris", [2.2945, 48.8584]),
    ("reba:chandler:162", "berlin", [13.3763, 52.5186]),
    ("reba:chandler:143", "beijing", [116.3972, 39.9163]),
    ("reba:chandler:1429", "tokyo", [139.7507, 35.6756]),
    (
        "reba:chandler:1508",
        "central_east_imperial",
        [16.3656, 48.2063],
    ),
    (
        "reba:chandler:1219",
        "central_east_imperial",
        [30.3158, 59.9386],
    ),
    ("reba:chandler:623", "constantinople", [28.9802, 41.0086]),
];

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
            !CORES.iter().any(|t| t.0 == c.city_key),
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

pub(super) fn tier(n: u64, factories: u32) -> u8 {
    // Factories are from the district, not a city headcount. A bounded
    // boost changes a borderline tier without inventing a new population.
    let score = n.saturating_add(n.saturating_mul(u64::from(factories.min(8))) / 16);
    match score {
        500_000.. => 2,
        150_000.. => 3,
        60_000.. => 4,
        _ => 5,
    }
}

pub(super) struct Plan<'a> {
    catalog: &'a Catalog<'a>,
    water: &'a dyn Surface,
    occupied: HashMap<[i32; 3], Vec<(DVec3, f64)>>,
    pub(super) instances: Vec<Pose>,
    pub(super) paired: BTreeMap<usize, usize>,
    pub(super) placed: [usize; 5],
    legacy_cores: BTreeMap<&'static str, (usize, Geo, f64)>,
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
            legacy_cores: BTreeMap::new(),
            paired: BTreeMap::new(),
            placed: [0; 5],
        }
    }
    pub(super) fn legacy(&mut self, place: Option<(usize, &str)>, p: Geo, r: f64) {
        if let Some((index, id)) = place {
            if let Some(key) = paired_city(id) {
                self.legacy_cores.insert(key, (index, p, r));
                return;
            }
        }
        self.reserve(p, r);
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
        let d = (r / CELL).floor() as i32 + 1;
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
        let size = asset.extent();
        let r = size.x.hypot(size.z) + 2.;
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
        self.reserve(p, r);
        self.instances.push(Pose::ground(asset, p, axis, mpp));
        Ok(true)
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
        if self.place(asset, p, axis, mpp)? {
            return Ok(Some(p));
        }
        // Only a bounded landward correction. Never snap across a district.
        for i in 1..=36 {
            let delta = DVec2::from_angle(i as f64 * 2.399963) * search * (i as f64 / 36.).sqrt();
            let q = shifted(p, delta);
            if self.place(asset, q, axis, mpp)? {
                return Ok(Some(q));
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
        for row in opening_cities()? {
            let bespoke = CORES.iter().find(|r| r.0 == row.city_key);
            let detail = self.legacy_cores.remove(row.city_key.as_str());
            let p = detail
                .map(|(_, anchor, _)| anchor)
                .or_else(|| bespoke.map(|t| t.2))
                .unwrap_or([row.longitude.unwrap(), row.latitude.unwrap()]);
            let count = factories(p);
            let tier = if bespoke.is_some() {
                1
            } else {
                tier(row.population_value.unwrap(), count)
            };
            let culture = kit(p);
            let core = match (bespoke, tier) {
                // A changed pack cannot inherit the original Liberty mask.
                (Some((_, "new_york", _)), _) if !self.catalog.0.contains_key(MANHATTAN) => {
                    "t2_americas_frontier_core_commercial".into()
                }
                (Some((_, name, _)), _) => format!("t1_{name}_landmark_core"),
                (_, 2) => format!("t2_{culture}_core_civic"),
                (_, 3) => format!("t3_{culture}_regional_core"),
                (_, 4) => format!("t4_{culture}_civic_square"),
                _ => format!("t5_{culture}_rural_hub"),
            };
            let h = seed(&row.city_key);
            let (rail, river) = axes.nearest(p);
            // Shore gradient points inland. At rivers and rail junctions
            // favor the local tangent rather than a national compass axis.
            let mut inward = DVec2::ZERO;
            for n in 0..12 {
                let unit = DVec2::from_angle(f64::from(n) * std::f64::consts::TAU / 12.);
                for (d, w) in [(350., 2.), (1350., 1.)] {
                    if !self.water.land(shifted(p, unit * d))? {
                        inward -= unit * w;
                    }
                }
            }
            let coast = inward.length() > 2.5;
            let axis = if coast {
                inward.normalize().perp()
            } else {
                river
                    .or(rail)
                    .unwrap_or_else(|| DVec2::from_angle(f64::from(h % 360).to_radians()))
            };
            let before = self.instances.len();
            let mpp = [0., MAX_MPP, 175., 120., 85., 63.][tier as usize];
            let located = self.nearby(&core, p, axis, mpp, if tier == 1 { 300. } else { 1550. })?;
            // Occupy both envelopes before laying out side streets. The
            // Forbidden City detail is far wider than its overview composite.
            if let Some((place, anchor, radius)) = detail {
                self.reserve(anchor, radius);
                if located.is_some() {
                    self.paired.insert(before, place);
                }
            }
            let Some(origin) = located else { continue };
            self.placed[usize::from(tier - 1)] += 1;
            let (middle, outer) = match tier {
                1 => (22, 28),
                2 => (12, 14),
                3 => (6, 7),
                4 => (4, 0),
                _ => (2, 0),
            };
            let width = if tier == 1 {
                detail.map_or(235., |(_, anchor, radius)| {
                    (radius + radial(anchor).distance(radial(origin)) * EARTH + 95.).max(235.)
                })
            } else {
                95.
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
            self.place(
                self.catalog.get(ground)?,
                shifted(origin, axis.perp() * (-width)),
                axis,
                60.,
            )?;
            if tier >= 4 && rail.is_some() {
                self.place(
                    self.catalog.get("global_standard_rail_station")?,
                    shifted(origin, axis * 185.),
                    axis,
                    72.,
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
                // Staggered spines plus side streets. Outer districts extend
                // both ends; ports arc along shore and bend inland.
                let side = if j % 2 == 0 { 1. } else { -1. };
                let run = f64::from(j / 2) + if inner { 0. } else { f64::from(middle / 2) };
                let lane = f64::from((h.wrapping_add(i * 7)) % 5) - 2.;
                for retry in 0..5 {
                    let along = side * (width + run * 64. + f64::from(retry) * 21.);
                    let cross = if coast {
                        -(lane + 2.) * 74. - along.powi(2) / 9500.
                    } else {
                        lane * 75.
                    };
                    let lateral = cross + f64::from(retry) * (if coast { -66. } else { 76. });
                    let facing = if !inner && !coast && i % 3 == 0 {
                        rail.unwrap_or(axis)
                    } else {
                        axis
                    };
                    let q = shifted(origin, facing * along + facing.perp() * lateral);
                    if self.place(asset, q, facing, mpp.min(if inner { 96. } else { 66. }))? {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn resources(&mut self, elevation: Option<&SharedElevation>) -> io::Result<()> {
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
                        shifted(center, DVec2::X * 120.),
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
                                shifted(center, DVec2::Y * 130.),
                                DVec2::Y,
                                70.,
                            )?;
                        }
                        break;
                    }
                }
            }
        }

        // Spatial thinning is deterministic, independent of camera and frame.
        // Query the fine cell even when choosing a coarse region; do not infer
        // forest on bare terrain by interpolating neighboring values.
        for region in forest
            .in_view(Bounds::WORLD, 2)
            .filter(|c| c.fraction_bp.unwrap_or(0) >= 2300)
        {
            let Some(cell) = forest
                .in_view(region.bounds(), 0)
                .max_by_key(|c| c.fraction_bp)
            else {
                continue;
            };
            if cell.fraction_bp.unwrap_or(0) < 4800 {
                continue;
            }
            let bounds = cell.bounds();
            let p = [
                (bounds.east + bounds.west) / 2.,
                (bounds.north + bounds.south) / 2.,
            ];
            let lat = p[1].abs();
            if lat > 69. || !self.water.land(p)? {
                continue;
            }
            // One short-lived sampler per cluster, not a global DEM tile cache.
            let height = elevation
                .map(|e| e.sampler().sample(p))
                .transpose()?
                .unwrap_or(0.);
            if height > (4200. - lat * 48.).max(850.) {
                continue;
            }
            let key = if lat > 48. || height > 1800. {
                "global_forest_conifer"
            } else if lat < 23.5 && height < 1200. {
                "global_forest_tropical"
            } else {
                "global_forest_broadleaf"
            };
            let asset = self.catalog.get(key)?;
            let phase = f64::from(cell.row) * 0.7 + f64::from(cell.col);
            for n in 0..5 {
                let axis = DVec2::from_angle(phase + f64::from(n) * 2.4);
                let q = shifted(p, axis * (f64::from(n).sqrt() * 57.));
                self.place(asset, q, axis, 62.)?;
            }
        }
        Ok(())
    }
}
