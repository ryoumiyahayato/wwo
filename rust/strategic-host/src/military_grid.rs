use crate::battlefield_terrain::REGION_BOUNDS;
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

// The original Paris seed's shifted Lambert-93 origin is stored implicitly
// in older saves. Keep that frame so saved metre positions retain their meaning.
const LEGACY_ORIGIN: [f64; 2] = [648_000.0, 6_862_000.0];
const FALSE_ORIGIN: [f64; 2] = [700_000.0, 6_600_000.0];
const MERIDIAN_DEG: f64 = 3.0;
// RGF93 / GRS80: a=6378137, 1/f=298.257222101, lat0=46.5, parallels 49 and 44.
const ECCENTRICITY: f64 = 0.081_819_191_042_815_79;
const CONE: f64 = 0.725_607_765_053_268_8;
const PROJECTION_SCALE: f64 = 11_754_255.426_096_005;
const RADIUS_AT_ORIGIN: f64 = 6_055_612.049_875_990_5;
const ROUNDOFF_METRES: f64 = 1e-7;

pub const GRID_EARTH_RADIUS_M: f64 = 6_371_008.8;
pub const BAND_LONGITUDE_DEGREES: f64 = 6.0;
pub const BAND_COUNT: u8 = 60;
pub const MAX_GRID_LATITUDE_DEGREES: f64 = 80.0;

/// Military grid identity is part of a saved address, not a rendering option.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GridTopology {
    #[default]
    Legacy,
    EdgeV2,
}

impl GridTopology {
    fn is_legacy(&self) -> bool {
        *self == Self::Legacy
    }
}

// Keep these constants and the EdgeRow formula in sync with the shaders.
// The cap is spherical transverse northing at 80° lat and 3° longitude offset.
pub const EDGE_V2_CAP_M: f64 = 8_897_099.611_388_745;
pub const EDGE_V2_POLAR_START_M: f64 = 8_600_000.0;
pub const EDGE_V2_POLAR_END_M: f64 = 8_800_000.0;
const MOTHER_STEP_M: f64 = 50_000.0;

#[derive(Clone, Copy)]
struct EdgeRow {
    fixed: f64,
    outer: f64,
}

impl EdgeRow {
    fn for_index(index: i32) -> Option<Self> {
        let south = (f64::from(index) * MOTHER_STEP_M).max(-EDGE_V2_CAP_M);
        let north = ((f64::from(index) + 1.0) * MOTHER_STEP_M).min(EDGE_V2_CAP_M);
        if south >= north {
            return None;
        }
        let minimum = Self::limit(south).min(Self::limit(north));
        let fixed = ((minimum / MOTHER_STEP_M).floor() - 1.0).max(0.0) * MOTHER_STEP_M;
        let midpoint = Self::limit((south + north) * 0.5);
        let slots = (((midpoint - fixed) / MOTHER_STEP_M + 0.5).floor()).clamp(1.0, 2.0);
        Some(Self {
            fixed,
            outer: fixed + slots * MOTHER_STEP_M,
        })
    }

    fn at_north(north: f64) -> Option<Self> {
        let index = ((north + ROUNDOFF_METRES) / MOTHER_STEP_M).floor() as i32;
        Self::for_index(index)
    }

    fn limit(north: f64) -> f64 {
        let half = (BAND_LONGITUDE_DEGREES * 0.5).to_radians();
        GRID_EARTH_RADIUS_M * (half.tan() * (north / GRID_EARTH_RADIUS_M).cos()).atan()
    }

    fn to_grid(self, east: f64, north: f64) -> f64 {
        let limit = Self::limit(north);
        if east.abs() <= self.fixed {
            east
        } else {
            east.signum() * (self.fixed
                + (east.abs() - self.fixed) * (self.outer - self.fixed) / (limit - self.fixed))
        }
    }

    fn from_grid(self, east: f64, north: f64) -> f64 {
        let limit = Self::limit(north);
        if east.abs() <= self.fixed {
            east
        } else {
            east.signum() * (self.fixed
                + (east.abs() - self.fixed) * (limit - self.fixed) / (self.outer - self.fixed))
        }
    }

    fn east_indices(self, step: f64) -> std::ops::RangeInclusive<i32> {
        let half_count = (self.outer / step) as i32;
        -half_count..=half_count - 1
    }
}

fn edge_v2_north(raw_north: f64, latitude_rad: f64) -> f64 {
    let t = ((raw_north.abs() - EDGE_V2_POLAR_START_M)
        / (EDGE_V2_POLAR_END_M - EDGE_V2_POLAR_START_M)).clamp(0.0, 1.0);
    if t == 0.0 {
        return raw_north;
    }
    let half = (BAND_LONGITUDE_DEGREES * 0.5).to_radians();
    let seam_north = GRID_EARTH_RADIUS_M
        * latitude_rad.sin().atan2(latitude_rad.cos() * half.cos());
    raw_north + t * t * (3.0 - 2.0 * t) * (seam_north - raw_north)
}

fn edge_v2_raw_north(east: f64, north: f64) -> f64 {
    if north.abs() <= EDGE_V2_POLAR_START_M {
        return north;
    }
    // East measures an arc perpendicular to the central meridian. With east
    // fixed, geographic latitude and the corrected northing both increase
    // monotonically with raw northing in the cap strip.
    let cross_cos = (east / GRID_EARTH_RADIUS_M).cos();
    let mut lo = north - 10_000.0;
    let mut hi = north + 10_000.0;
    for _ in 0..45 {
        let mid = (lo + hi) * 0.5;
        let latitude = (cross_cos * (mid / GRID_EARTH_RADIUS_M).sin()).asin();
        if edge_v2_north(mid, latitude) < north {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) * 0.5
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MilitaryBand {
    longitude: u8,
    #[serde(default, skip_serializing_if = "GridTopology::is_legacy")]
    topology: GridTopology,
}

impl MilitaryBand {
    pub fn at(lon_lat: [f64; 2]) -> Option<Self> {
        Self::at_with_topology(lon_lat, GridTopology::Legacy)
    }

    pub fn at_with_topology([lon, lat]: [f64; 2], topology: GridTopology) -> Option<Self> {
        if !(-180.0..=180.0).contains(&lon)
            || !(-MAX_GRID_LATITUDE_DEGREES..=MAX_GRID_LATITUDE_DEGREES).contains(&lat)
        {
            return None;
        }
        let lon = if lon == 180.0 { -180.0 } else { lon };
        let longitude =
            (((lon + 180.0) / BAND_LONGITUDE_DEGREES).floor() as u8).min(BAND_COUNT - 1);
        // Adding 180 can round a point west of a seam onto the seam itself.
        let longitude = if longitude > 0 && lon < band_edge(longitude) {
            longitude - 1
        } else {
            longitude
        };
        Some(Self { longitude, topology })
    }

    pub fn topology(self) -> GridTopology {
        self.topology
    }

    pub fn index(self) -> u8 {
        self.longitude
    }

    /// The west edge is inclusive. The east edge belongs to the next band.
    pub fn geographic_bounds(self) -> Option<[f64; 4]> {
        (self.longitude < BAND_COUNT).then(|| {
            [
                band_edge(self.longitude),
                -MAX_GRID_LATITUDE_DEGREES,
                band_edge(self.longitude + 1),
                MAX_GRID_LATITUDE_DEGREES,
            ]
        })
    }

    fn central_meridian(self) -> Option<f64> {
        let [west, _, east, _] = self.geographic_bounds()?;
        Some((west + east) * 0.5)
    }

    // Spherical transverse equidistant coordinates. X measures the normal
    // arc to the central meridian, Y the arc along it. The northing scale
    // differs from ground distance by at most sec(3 degrees) within a band.
    pub fn project(self, [lon, lat]: [f64; 2]) -> Option<[f64; 2]> {
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            return None;
        }
        let (sin_lat, cos_lat) = lat.to_radians().sin_cos();
        let delta = wrap_longitude(lon - self.central_meridian()?).to_radians();
        Some([
            GRID_EARTH_RADIUS_M * (cos_lat * delta.sin()).asin(),
            GRID_EARTH_RADIUS_M * sin_lat.atan2(cos_lat * delta.cos()),
        ])
    }

    /// Coordinates used for grid indices and cell-local coordinates. The
    /// unwarped physical projection remains available via `project`.
    pub fn project_grid(self, lon_lat: [f64; 2]) -> Option<[f64; 2]> {
        let [east, north] = self.project(lon_lat)?;
        if self.topology == GridTopology::Legacy {
            return Some([east, north]);
        }
        let north = edge_v2_north(north, lon_lat[1].to_radians());
        Some([EdgeRow::at_north(north)?.to_grid(east, north), north])
    }

    fn unproject_edge(self, [east, north]: [f64; 2], row: EdgeRow) -> Option<[f64; 2]> {
        let raw_east = row.from_grid(east, north);
        self.unproject([raw_east, edge_v2_raw_north(raw_east, north)])
    }

    fn unproject(self, [east, north]: [f64; 2]) -> Option<[f64; 2]> {
        let (sin_cross, cos_cross) = (east / GRID_EARTH_RADIUS_M).sin_cos();
        let (sin_along, cos_along) = (north / GRID_EARTH_RADIUS_M).sin_cos();
        Some([
            wrap_longitude(
                self.central_meridian()? + sin_cross.atan2(cos_cross * cos_along).to_degrees(),
            ),
            (cos_cross * sin_along).asin().to_degrees(),
        ])
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct MilitaryCell {
    pub size_km: u8,
    pub east: i32,
    pub north: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<MilitaryBand>,
}

impl MilitaryCell {
    pub fn at(lon_lat: [f64; 2], size_km: u8) -> Option<Self> {
        Self::at_with_topology(lon_lat, size_km, GridTopology::Legacy)
    }

    pub fn at_with_topology(
        lon_lat: [f64; 2],
        size_km: u8,
        topology: GridTopology,
    ) -> Option<Self> {
        if !matches!(size_km, 1 | 5 | 25 | 50) {
            return None;
        }
        let band = MilitaryBand::at_with_topology(lon_lat, topology)?;
        let [east, north] = band.project_grid(lon_lat)?;
        let mut cell = Self::projected_cell([east, north], size_km, Some(band));
        if topology == GridTopology::EdgeV2 {
            // The band owns its west meridian and never its east meridian.
            // Do not let the sub-micrometre flooring tolerance step out of
            // the assigned band even when roundoff puts X exactly on the seam.
            let limits = cell.edge_row()?.east_indices(cell.step_m());
            cell.east = cell.east.clamp(*limits.start(), *limits.end());
        }
        Some(cell)
    }

    pub fn topology(self) -> GridTopology {
        self.band.map_or(GridTopology::Legacy, MilitaryBand::topology)
    }

    fn edge_row(self) -> Option<EdgeRow> {
        if !matches!(self.size_km, 1 | 5 | 25 | 50) {
            return None;
        }
        EdgeRow::for_index(self.north.div_euclid(i32::from(50 / self.size_km)))
    }

    pub fn legacy_at(lon_lat: [f64; 2], size_km: u8) -> Option<Self> {
        if !matches!(size_km, 25 | 50) {
            return None;
        }
        let [east, north] = legacy_project(lon_lat)?;
        let cell = Self::projected_cell(
            [east - LEGACY_ORIGIN[0], north - LEGACY_ORIGIN[1]],
            size_km,
            None,
        );
        cell.is_valid().then_some(cell)
    }

    fn projected_cell([east, north]: [f64; 2], size_km: u8, band: Option<MilitaryBand>) -> Self {
        let step = f64::from(size_km) * 1_000.0;
        Self {
            size_km,
            east: ((east + ROUNDOFF_METRES) / step).floor() as i32,
            north: ((north + ROUNDOFF_METRES) / step).floor() as i32,
            band,
        }
    }

    pub fn id(self) -> String {
        let chart = if let Some(band) = self.band {
            match band.topology() {
                GridTopology::Legacy => format!("teqd_z{}", band.index()),
                GridTopology::EdgeV2 => format!("teqd_edge_v2_z{}", band.index()),
            }
        } else {
            String::from("l93")
        };
        format!(
            "military:{chart}_s{}_x{}_y{}",
            self.size_km, self.east, self.north
        )
    }

    pub fn is_valid(self) -> bool {
        let Some(band) = self.band else {
            if !matches!(self.size_km, 25 | 50) {
                return false;
            }
            let [lon, lat] = self.center_lon_lat();
            return (-8.0..=12.0).contains(&lon) && (40.0..=53.0).contains(&lat);
        };
        if band.index() >= BAND_COUNT || !matches!(self.size_km, 1 | 5 | 25 | 50) {
            return false;
        }
        if band.topology() == GridTopology::EdgeV2 {
            let [_, south, _, north] = self.bounds_m();
            return south < EDGE_V2_CAP_M && north > -EDGE_V2_CAP_M
                && self.edge_row().is_some_and(|row| row.east_indices(self.step_m()).contains(&self.east));
        }
        // At the nearest northing to the equator, the band is widest and the
        // latitude limit cuts the least. More distant rows cannot intersect
        // if this row misses the cell. Test the clipped cell, not its center.
        let [min_x, min_y, max_x, max_y] = self.bounds_m();
        let near_y = 0.0_f64.clamp(min_y, max_y);
        horizontal_span([min_x, max_x], near_y) >= -ROUNDOFF_METRES
    }

    /// One compatibility neighbor to the north, east, south, and west.
    /// EdgeV2 picks the greatest shared edge (lower easting breaks ties);
    /// callers that need all neighbors at a T-junction must use
    /// `same_band_edge_neighbors` or `edge_neighbors` instead.
    pub fn same_band_neighbors(self) -> [Option<Self>; 4] {
        if self.topology() == GridTopology::EdgeV2 {
            return self.edge_v2_same_band().map(|list| {
                list.into_iter().max_by(|(a, a_span), (b, b_span)| {
                    a_span.total_cmp(b_span).then_with(|| b.east.cmp(&a.east))
                }).map(|(cell, _)| cell)
            });
        }
        if self.band.is_none() || !self.is_valid() {
            return [None; 4];
        }
        let [west, south, east, north] = self.bounds_m();
        [
            (horizontal_span([west, east], north), 0, 1),
            (vertical_span([south, north], east), 1, 0),
            (horizontal_span([west, east], south), 0, -1),
            (vertical_span([south, north], west), -1, 0),
        ]
        .map(|(span, dx, dy)| {
            (span > ROUNDOFF_METRES).then_some(Self {
                east: self.east + dx,
                north: self.north + dy,
                ..self
            })
        })
    }

    /// All north/east/south/west neighbors that share positive edge length
    /// within this band. An EdgeV2 row boundary can have a T-junction.
    pub fn same_band_edge_neighbors(self) -> [Vec<Self>; 4] {
        if self.topology() == GridTopology::Legacy {
            return self.same_band_neighbors().map(|cell| cell.into_iter().collect());
        }
        self.edge_v2_same_band().map(|side| side.into_iter().map(|(cell, _)| cell).collect())
    }

    /// Unique neighbor across the west or east meridian, if this EdgeV2 cell
    /// actually reaches it. The two charts share the entire meridian segment.
    pub fn edge_v2_seam_neighbor(self) -> Option<Self> {
        let band = self.band?;
        if band.topology() != GridTopology::EdgeV2 || !self.is_valid() {
            return None;
        }
        let limits = self.edge_row()?.east_indices(self.step_m());
        let longitude = if self.east == *limits.start() {
            (band.longitude + BAND_COUNT - 1) % BAND_COUNT
        } else if self.east == *limits.end() {
            (band.longitude + 1) % BAND_COUNT
        } else {
            return None;
        };
        let cell = Self {
            band: Some(MilitaryBand { longitude, ..band }),
            east: -self.east - 1,
            ..self
        };
        cell.is_valid().then_some(cell)
    }

    /// The positive-length edge graph; legacy addresses keep their original
    /// same-band definition, while EdgeV2 additionally joins the meridians.
    pub fn edge_neighbors(self) -> [Vec<Self>; 4] {
        let mut result = self.same_band_edge_neighbors();
        if let Some(seam) = self.edge_v2_seam_neighbor() {
            result[if self.east < 0 { 3 } else { 1 }].push(seam);
        }
        result
    }

    fn edge_v2_same_band(self) -> [Vec<(Self, f64)>; 4] {
        let mut result: [Vec<(Self, f64)>; 4] = std::array::from_fn(|_| Vec::new());
        if !self.is_valid() {
            return result;
        }
        let Some(row) = self.edge_row() else { return result; };
        let step = self.step_m();
        let [west, south, east, north] = self.bounds_m();
        let north = north.min(EDGE_V2_CAP_M);
        let south = south.max(-EDGE_V2_CAP_M);
        for (side, dx) in [(1, 1), (3, -1)] {
            let next = Self { east: self.east + dx, ..self };
            if next.is_valid() {
                result[side].push((next, north - south));
            }
        }
        for (side, dy, boundary) in [(0, 1, north), (2, -1, south)] {
            let across = Self { north: self.north + dy, ..self };
            let Some(next_row) = across.edge_row() else { continue; };
            if boundary.abs() >= EDGE_V2_CAP_M { continue; }
            let left = row.from_grid(west, boundary);
            let right = row.from_grid(east, boundary);
            let limits = next_row.east_indices(step);
            let first = (next_row.to_grid(left, boundary) / step).floor() as i32;
            let last = (next_row.to_grid(right, boundary) / step).ceil() as i32 - 1;
            for next_east in first.max(*limits.start())..=last.min(*limits.end()) {
                let next = Self { east: next_east, ..across };
                let low = next_row.from_grid(f64::from(next_east) * step, boundary);
                let high = next_row.from_grid((f64::from(next_east) + 1.0) * step, boundary);
                let overlap = right.min(high) - left.max(low);
                if overlap > ROUNDOFF_METRES && next.is_valid() {
                    result[side].push((next, overlap));
                }
            }
        }
        result
    }

    pub fn parent(self) -> Option<Self> {
        let size_km = match self.size_km {
            1 if self.band.is_some() => 5,
            5 if self.band.is_some() => 25,
            25 => 50,
            _ => return None,
        };
        Some(self.containing_cell(size_km))
    }

    pub fn region(self) -> Self {
        if matches!((self.band, self.size_km), (_, 25) | (Some(_), 1 | 5)) {
            self.containing_cell(50)
        } else {
            self
        }
    }

    fn containing_cell(self, size_km: u8) -> Self {
        let ratio = i32::from(size_km / self.size_km);
        Self {
            size_km,
            east: self.east.div_euclid(ratio),
            north: self.north.div_euclid(ratio),
            band: self.band,
        }
    }

    /// Nominal bounds in the address chart, not the physical TEQD bounds
    /// of an EdgeV2 edge cell. Use `local_to_lon_lat` for true ground vertices.
    pub fn bounds_m(self) -> [f64; 4] {
        let step = self.step_m();
        let [origin_x, origin_y] = if self.band.is_some() {
            [0.0; 2]
        } else {
            LEGACY_ORIGIN
        };
        let west = origin_x + f64::from(self.east) * step;
        let south = origin_y + f64::from(self.north) * step;
        [west, south, west + step, south + step]
    }

    pub fn center_lon_lat(self) -> [f64; 2] {
        let [west, south, east, north] = self.bounds_m();
        let middle = if self.topology() == GridTopology::EdgeV2 {
            (south.max(-EDGE_V2_CAP_M) + north.min(EDGE_V2_CAP_M)) * 0.5
        } else {
            (south + north) * 0.5
        };
        self.unproject([(west + east) * 0.5, middle])
    }

    /// Label anchor inside the actual cell, not the projected centre of a rectangle
    /// that can lie in the next band. Does not change the cell ID or its metric frame.
    pub fn label_anchor(self) -> Option<[f64; 2]> {
        if self.band.is_some() { self.interior_point() }
        else { self.is_valid().then(|| self.center_lon_lat()) }
    }

    /// A point inside the actual clipped cell, including at band and latitude edges.
    pub(crate) fn interior_point(self) -> Option<[f64; 2]> {
        let center = self.center_lon_lat();
        if Self::at_with_topology(center, self.size_km, self.topology()) == Some(self) {
            return Some(center);
        }
        // A valid EdgeV2 cell is a quadrilateral in its actual row; its
        // inverse interior center always suffices without legacy clipping.
        if self.topology() == GridTopology::EdgeV2 { return None; }
        let band = self.band?;
        if !self.is_valid() { return None; }
        let [west, south, east, north] = self.bounds_m();
        let mut near = 0.0_f64.clamp(south, north);
        let mut far = if near == south { north } else { south };
        let start = near;
        for _ in 0..48 {
            let y = (near + far) * 0.5;
            if horizontal_span([west, east], y) > ROUNDOFF_METRES { near = y; } else { far = y; }
        }
        let y = (start + near) * 0.5;
        let along = y.abs() / GRID_EARTH_RADIUS_M;
        let outer = (along.cos() * (BAND_LONGITUDE_DEGREES * 0.5).to_radians().tan()).atan() * GRID_EARTH_RADIUS_M;
        let inner = (MAX_GRID_LATITUDE_DEGREES.to_radians().sin() / along.sin()).min(1.).acos() * GRID_EARTH_RADIUS_M;
        for (lo, hi) in [(-outer, -inner), (inner, outer)] {
            let (lo, hi) = (lo.max(west), hi.min(east));
            if lo < hi {
                let point = band.unproject([(lo + hi) * 0.5, y])?;
                if Self::at(point, self.size_km) == Some(self) { return Some(point); }
            }
        }
        None
    }

    /// Local X increases east and local Z increases south. The 50 km grid
    /// shares Ridgevale's existing metre frame, with its center at [2500, 2500].
    pub fn local_to_lon_lat(self, [x, z]: [f64; 2]) -> [f64; 2] {
        let [west, _, _, north] = self.bounds_m();
        let minimum = self.local_minimum();
        self.unproject([west + (x - minimum), north - (z - minimum)])
    }

    pub fn local_at(self, lon_lat: [f64; 2]) -> Option<[f32; 2]> {
        let [easting, northing] = if let Some(band) = self.band {
            if MilitaryBand::at_with_topology(lon_lat, band.topology()) != Some(band) {
                return None;
            }
            let [east, north] = band.project(lon_lat)?;
            if band.topology() == GridTopology::EdgeV2 {
                // Use this cell's mother row at its north/south boundary, not
                // the possibly different row to which a new click belongs.
                let north = edge_v2_north(north, lon_lat[1].to_radians());
                [self.edge_row()?.to_grid(east, north), north]
            } else {
                [east, north]
            }
        } else {
            legacy_project(lon_lat)?
        };
        let [west, _, _, north] = self.bounds_m();
        let minimum = self.local_minimum();
        let maximum = minimum + self.step_m();
        let local = [minimum + (easting - west), minimum + (north - northing)];
        let bounds = (minimum - ROUNDOFF_METRES)..=(maximum + ROUNDOFF_METRES);
        (self.is_valid() && local.iter().all(|coordinate| bounds.contains(coordinate)))
            .then(|| local.map(|coordinate| coordinate.clamp(minimum, maximum) as f32))
    }

    pub fn highlight(self) -> [f32; 4] {
        [
            self.east as f32,
            self.north as f32,
            self.step_m() as f32,
            1.0,
        ]
    }

    fn local_minimum(self) -> f64 {
        if self.size_km == 50 {
            REGION_BOUNDS[0]
        } else {
            -self.step_m() * 0.5
        }
    }

    pub fn step_m(self) -> f64 {
        f64::from(self.size_km) * 1_000.0
    }

    fn unproject(self, xy: [f64; 2]) -> [f64; 2] {
        if let Some(band) = self.band {
            if band.topology() == GridTopology::EdgeV2 {
                self.edge_row().and_then(|row| band.unproject_edge(xy, row)).unwrap_or([f64::NAN; 2])
            } else {
                band.unproject(xy).unwrap_or([f64::NAN; 2])
            }
        } else {
            legacy_unproject(xy)
        }
    }
}

// At fixed northing the clip is symmetric in easting. The longitude limit
// sets the outer edge, and the latitude limit can remove the innermost part.
fn horizontal_span([west, east]: [f64; 2], northing: f64) -> f64 {
    let along = northing.abs() / GRID_EARTH_RADIUS_M;
    if along >= FRAC_PI_2 {
        return f64::NEG_INFINITY;
    }
    let outer = (along.cos() * (BAND_LONGITUDE_DEGREES * 0.5).to_radians().tan()).atan();
    let inner = (MAX_GRID_LATITUDE_DEGREES.to_radians().sin() / along.sin())
        .min(1.0)
        .acos();
    let near = 0.0_f64.clamp(west, east).abs();
    let far = west.abs().max(east.abs());
    far.min(outer * GRID_EARTH_RADIUS_M) - near.max(inner * GRID_EARTH_RADIUS_M)
}

// At fixed easting both clip limits bound the absolute northing.
fn vertical_span([south, north]: [f64; 2], easting: f64) -> f64 {
    let cross = easting.abs() / GRID_EARTH_RADIUS_M;
    let half_band = (BAND_LONGITUDE_DEGREES * 0.5).to_radians();
    if cross > half_band {
        return f64::NEG_INFINITY;
    }
    let longitude_limit = (cross.tan() / half_band.tan()).acos();
    let latitude_limit = (MAX_GRID_LATITUDE_DEGREES.to_radians().sin() / cross.cos())
        .min(1.0)
        .asin();
    let limit = longitude_limit.min(latitude_limit) * GRID_EARTH_RADIUS_M;
    north.min(limit) - south.max(-limit)
}

fn band_edge(index: u8) -> f64 {
    f64::from(index) * BAND_LONGITUDE_DEGREES - 180.0
}

fn wrap_longitude(lon: f64) -> f64 {
    (lon + 180.0).rem_euclid(360.0) - 180.0
}

fn latitude_factor(phi: f64) -> f64 {
    let e_sin = ECCENTRICITY * phi.sin();
    ((1.0 - e_sin) / (1.0 + e_sin)).powf(ECCENTRICITY * 0.5)
}

fn legacy_project([lon, lat]: [f64; 2]) -> Option<[f64; 2]> {
    if !(-180.0..=180.0).contains(&lon) || !(lat.abs() < 90.0) {
        return None;
    }
    let phi = lat.to_radians();
    let t = (FRAC_PI_4 - phi * 0.5).tan() / latitude_factor(phi);
    let rho = PROJECTION_SCALE * t.powf(CONE);
    let theta = CONE * (lon - MERIDIAN_DEG).to_radians();
    Some([
        FALSE_ORIGIN[0] + rho * theta.sin(),
        FALSE_ORIGIN[1] + RADIUS_AT_ORIGIN - rho * theta.cos(),
    ])
}

fn legacy_unproject([easting, northing]: [f64; 2]) -> [f64; 2] {
    let x = easting - FALSE_ORIGIN[0];
    let y = RADIUS_AT_ORIGIN - (northing - FALSE_ORIGIN[1]);
    let t = (x.hypot(y) / PROJECTION_SCALE).powf(CONE.recip());
    let mut phi = FRAC_PI_2 - 2.0 * t.atan();
    for _ in 0..10 {
        phi = FRAC_PI_2 - 2.0 * (t * latitude_factor(phi)).atan();
    }
    [
        MERIDIAN_DEG + (x.atan2(y) / CONE).to_degrees(),
        phi.to_degrees(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_grid_has_exact_metric_parents() {
        for coordinates in [
            [106.83, -6.15],
            [-58.42, -34.61],
            [179.999, -17.0],
            [-180.0, 80.0],
            [0.0, -80.0],
            [180.0, 79.99],
        ] {
            let mut cell = MilitaryCell::at(coordinates, 1).unwrap();
            let region = cell.region();
            for size in [1, 5, 25, 50] {
                assert!(cell.is_valid());
                assert_eq!(cell, MilitaryCell::at(coordinates, size).unwrap());
                assert_eq!(cell.region(), region);
                let [west, south, east, north] = cell.bounds_m();
                let step = 1000.0 * f64::from(size);
                assert_eq!([east - west, north - south], [step; 2]);

                let grid = cell.band.unwrap();
                let [x, y] = grid.project(coordinates).unwrap();
                assert!((west - ROUNDOFF_METRES..=east + ROUNDOFF_METRES).contains(&x));
                assert!((south - ROUNDOFF_METRES..=north + ROUNDOFF_METRES).contains(&y));

                if let Some(parent) = cell.parent() {
                    let [x0, y0, x1, y1] = parent.bounds_m();
                    assert!(x0 <= west && y0 <= south && x1 >= east && y1 >= north);
                    cell = parent;
                }
            }
            let local = region.local_at(coordinates).unwrap().map(f64::from);
            let recovered = region.local_to_lon_lat(local);
            let grid = region.band.unwrap();
            let [x0, y0] = grid.project(coordinates).unwrap();
            let [x1, y1] = grid.project(recovered).unwrap();
            assert!((x1 - x0).hypot(y1 - y0) < 0.003);
        }
    }

    #[test]
    fn geographic_edges_have_one_band() {
        for longitude in 0..BAND_COUNT {
            let band = MilitaryBand { longitude, topology: GridTopology::Legacy };
            let [west, south, east, north] = band.geographic_bounds().unwrap();
            for lat in [south, -34.61, 0.0, 49.0, north] {
                assert_eq!(MilitaryBand::at([west, lat]), Some(band));
                assert_eq!(MilitaryBand::at([east - 1e-12, lat]), Some(band));
                assert_eq!(
                    MilitaryBand::at([east, lat]).unwrap().index(),
                    (longitude + 1) % BAND_COUNT
                );
            }
        }
        assert_eq!(
            MilitaryCell::at([-180.0, 55.0], 1),
            MilitaryCell::at([180.0, 55.0], 1)
        );
        let left = MilitaryCell::at([-1e-9, 78.5], 50).unwrap();
        let right = MilitaryCell::at([0.0, 78.5], 50).unwrap();
        assert_ne!(left.id(), right.id());
        assert!(left.is_valid() && right.is_valid());
        assert!(left.local_at([0.0, 78.5]).is_none());
        assert!(right.local_at([-1e-9, 78.5]).is_none());
        assert!(left.same_band_neighbors()[1].is_none());
        assert!(right.same_band_neighbors()[3].is_none());
        let dateline = MilitaryCell::at([-180.0, 0.0], 1).unwrap();
        let [_, east, _, west] = dateline.same_band_neighbors();
        assert!(west.is_none());
        assert_eq!(east.unwrap().same_band_neighbors()[3], Some(dateline));
        let polar = MilitaryCell::at([3.0, 80.0], 1).unwrap();
        let [north, _, south, _] = polar.same_band_neighbors();
        assert!(north.is_none());
        assert_eq!(south.unwrap().same_band_neighbors()[0], Some(polar));
        assert!(!MilitaryCell { east: 2, ..right }.is_valid());
        assert!(MilitaryCell::at([-99.0, 80.001], 1).is_none());
        assert!(MilitaryCell::at([65.0, -80.001], 1).is_none());
        assert!(MilitaryCell::at([0.0, f64::NAN], 1).is_none());
        assert!(MilitaryCell::at([0.0, 0.0], 2).is_none());
    }

    #[test]
    fn legacy_json_retains_lambert_93_identity_and_local_metres() {
        let old: MilitaryCell =
            serde_json::from_str(r#"{"size_km":50,"east":1,"north":0}"#).unwrap();
        assert!(old.is_valid());
        assert_eq!(old.id(), "military:l93_s50_x1_y0");
        assert!(old.band.is_none());
        let center = old.local_to_lon_lat([2500.0, 2500.0]);
        assert_eq!(MilitaryCell::legacy_at(center, 50), Some(old));
        assert_eq!(old.local_at(center), Some([2500.0, 2500.0]));
        assert_eq!(
            serde_json::to_string(&old).unwrap(),
            r#"{"size_km":50,"east":1,"north":0}"#
        );
    }

    #[test]
    fn edge_v2_keeps_old_wire_identity_and_squares_off_the_known_wedge() {
        let legacy_south = MilitaryCell::at([5.9954, 47.41], 25).unwrap();
        let legacy_north = MilitaryCell::at([5.997, 47.59], 25).unwrap();
        assert_eq!(legacy_south.id(), "military:teqd_z30_s25_x9_y211");
        assert_eq!(legacy_north.id(), "military:teqd_z30_s25_x8_y211");
        let wire = r#"{"size_km":25,"east":9,"north":211,"band":{"longitude":30}}"#;
        assert_eq!(serde_json::to_string(&legacy_south).unwrap(), wire);
        assert_eq!(serde_json::from_str::<MilitaryCell>(wire).unwrap(), legacy_south);

        for (south, north, x, name) in [
            ([5.9954, 47.41], [5.997, 47.59], 9, "military:teqd_edge_v2_z30_s25_x9_y211"),
            ([6.0046, 47.41], [6.003, 47.59], -10, "military:teqd_edge_v2_z31_s25_x-10_y211"),
        ] {
            let a = MilitaryCell::at_with_topology(south, 25, GridTopology::EdgeV2).unwrap();
            let b = MilitaryCell::at_with_topology(north, 25, GridTopology::EdgeV2).unwrap();
            assert_eq!(a, b);
            assert_eq!(a.east, x);
            assert_eq!(a.id(), name);
            let bytes = serde_json::to_string(&a).unwrap();
            assert!(bytes.contains(r#""topology":"edge_v2""#));
            assert_eq!(serde_json::from_str::<MilitaryCell>(&bytes).unwrap(), a);
        }
    }

    #[test]
    fn edge_v2_hierarchy_caps_and_dateline_are_real_and_reciprocal() {
        for p in [[0., 80.], [0., -80.], [179.999, 79.99], [180., -80.], [6.01, 47.44], [-37., 23.]] {
            let mut cell = MilitaryCell::at_with_topology(p, 1, GridTopology::EdgeV2).unwrap();
            for size in [1, 5, 25, 50] {
                assert_eq!(cell, MilitaryCell::at_with_topology(p, size, GridTopology::EdgeV2).unwrap());
                assert!(cell.is_valid());
                let anchor = cell.label_anchor().unwrap();
                assert_eq!(MilitaryCell::at_with_topology(anchor, size, GridTopology::EdgeV2), Some(cell));
                assert!(cell.local_at(anchor).is_some());
                cell = cell.parent().unwrap_or(cell);
            }
        }
        for lon in [0., 180., -180.] {
            for latitude in [-80., -47.41, 0., 47.59, 80.] {
                let cell = MilitaryCell::at_with_topology([lon, latitude], 25, GridTopology::EdgeV2).unwrap();
                let west = cell.edge_v2_seam_neighbor().unwrap();
                assert_eq!(west.edge_v2_seam_neighbor(), Some(cell));
                assert_eq!(west.band.unwrap().index(), (cell.band.unwrap().index() + BAND_COUNT - 1) % BAND_COUNT);
                assert_eq!(cell.edge_neighbors()[3], vec![west]);
                assert_eq!(west.edge_neighbors()[1], vec![cell]);
            }
        }
        assert_eq!(
            MilitaryCell::at_with_topology([180., 79.0], 1, GridTopology::EdgeV2),
            MilitaryCell::at_with_topology([-180., 79.0], 1, GridTopology::EdgeV2),
        );
        assert!(MilitaryCell::at_with_topology([0., 80.01], 1, GridTopology::EdgeV2).is_none());
    }

    #[test]
    fn edge_v2_t_junction_returns_both_actual_same_band_neighbors() {
        let band = Some(MilitaryBand::at_with_topology([5., 47.7], GridTopology::EdgeV2).unwrap());
        let north = MilitaryCell { size_km: 50, east: 3, north: 106, band };
        let south = north.same_band_edge_neighbors()[2].clone();
        assert_eq!(south.iter().map(|x| (x.east, x.north)).collect::<Vec<_>>(), vec![(3, 105), (4, 105)]);
        assert!(south.into_iter().all(|x| x.same_band_edge_neighbors()[0].contains(&north)));
    }

}
