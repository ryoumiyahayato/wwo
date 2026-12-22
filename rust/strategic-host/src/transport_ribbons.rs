//! Transport visuals and the screen-space logistics ribbon handoff.
#![allow(dead_code)]

use crate::{camera, cargo_ship_instances};
use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use std::{collections::BTreeMap, io};
use wwo_map_lab::transport::{TransportMode, TransportNetwork};

pub const SHADER: &str = include_str!("transport_ribbons.wgsl");
const EARTH: f64 = camera::EARTH;
pub const MAX_RIBBON_QUADS: usize = 48_000;

/// Same 80 px scale as the HUD. Fade the abstract net into the resident
/// infrastructure without changing terrain, roadbed or camera settings.
pub(crate) fn logistics_opacity(mpp: f64) -> f64 {
    if !mpp.is_finite() || mpp <= camera::MIN_MPP { return 0.; }
    camera::smooth(2_000., 5_000., mpp * camera::SCALE_TARGET_PIXELS)
}

pub(crate) fn logistics_width(mode: TransportMode, load: u64, far: bool) -> f32 {
    let base = match mode {
        TransportMode::Rail | TransportMode::Shipping => 2.6,
        TransportMode::InlandWaterway => 2.0,
        _ => 1.65,
    };
    base + (load as f32).ln_1p().min(10.) * if far { 0.17 } else { 0.26 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    Rail = 0,
    Sea = 1,
    River = 2,
}

impl Kind {
    pub fn opacity(self, mpp: f64) -> f64 {
        let (near, far) = match self {
            Self::Rail => (420., 1900.),
            Self::Sea => (650., 4200.),
            Self::River => (280., 1250.),
        };
        if !mpp.is_finite() || mpp <= 0. {
            return 0.;
        }
        1. - camera::smooth(near, far, mpp)
    }

    fn half_width(self, mpp: f64) -> f64 {
        match self {
            Self::Rail => (mpp * 0.87).clamp(2.8, 105.),
            Self::Sea => (mpp * 0.70).clamp(9., 170.),
            Self::River => (mpp * 0.66).clamp(4., 72.),
        }
    }
}

/// Renderer supplies the active terrain/water source and never substitutes land
/// for a missing water page (or vice versa). Heights are metres above the sphere.
pub type HeightSample = Option<f64>;

#[derive(Clone, Copy)]
pub struct Chart {
    /// Unit sphere position of the current map's local origin.
    pub origin: DVec3,
    /// Conservative geographic extent including the viewport corners.
    pub range_m: f64,
    pub mpp: f64,
}

impl Chart {
    fn is_valid(self) -> bool {
        (self.origin.length_squared() - 1.).abs() < 1e-6
            && self.range_m.is_finite()
            && self.range_m > 0.
            && self.mpp.is_finite()
            && self.mpp > 0.
    }

    pub(crate) fn intersects(self, radial: DVec3, margin_m: f64) -> bool {
        let reach = (self.range_m + margin_m) / EARTH;
        reach >= std::f64::consts::PI || self.origin.dot(radial) >= reach.cos()
    }

    pub(crate) fn local(self, radial: DVec3, height: f64) -> [f32; 3] {
        (radial * (EARTH + height) - self.origin * EARTH)
            .as_vec3()
            .to_array()
    }
}

#[derive(Clone, Copy)]
struct Span {
    a: DVec3,
    axis: DVec3,
    start_m: f64,
    end_m: f64,
}

impl Span {
    fn sample(self, distance: f64) -> (DVec3, DVec3) {
        let (s, c) = ((distance - self.start_m) / EARTH).sin_cos();
        let point = self.a * c + self.axis.cross(self.a) * s;
        (point, self.axis.cross(point))
    }
}

pub(crate) struct Path {
    spans: Vec<Span>,
    pub(crate) metres: f64,
}

impl Path {
    pub(crate) fn new(points: impl IntoIterator<Item = [f64; 2]>) -> Option<Self> {
        let mut spans = Vec::new();
        let mut previous: Option<DVec3> = None;
        let mut metres = 0.;
        for point in points {
            if !(-180. ..=180.).contains(&point[0]) || !(-90. ..=90.).contains(&point[1]) {
                return None;
            }
            let b = DVec3::from_array(camera::frame(point)[2]);
            if let Some(a) = previous {
                let axis = a.cross(b);
                let sine = axis.length();
                if sine <= 1e-12 {
                    if a.dot(b) > 0. {
                        continue;
                    }
                    return None; // antipodal vertices have no unique navigation arc
                }
                let end_m = metres + sine.atan2(a.dot(b)) * EARTH;
                spans.push(Span {
                    a,
                    axis: axis / sine,
                    start_m: metres,
                    end_m,
                });
                metres = end_m;
            }
            previous = Some(b);
        }
        (metres > 0.).then_some(Self { spans, metres })
    }

    pub(crate) fn sample(&self, distance: f64) -> (DVec3, DVec3) {
        let distance = distance.clamp(0., self.metres);
        let i = self.spans.partition_point(|s| s.end_m < distance);
        self.spans[i.min(self.spans.len() - 1)].sample(distance)
    }

    fn right_at(&self, distance: f64) -> DVec3 {
        let a = self.sample(distance - 2.).0;
        let b = self.sample(distance + 2.).0;
        let p = self.sample(distance).0;
        let heading = if a.distance_squared(b) > 1e-20 {
            b - a
        } else {
            self.sample(distance).1
        };
        p.cross(heading).normalize()
    }

    fn relevant(&self, chart: Chart) -> bool {
        self.spans.iter().any(|s| {
            let middle = 0.5 * (s.start_m + s.end_m);
            chart.intersects(s.sample(middle).0, middle - s.start_m + 200.)
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct RibbonVertex {
    pub point: [f32; 3],
    pub distance_side: [f32; 2],
    pub kind: u32,
    pub opacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ViewUniform {
    /// Matrix consuming chart-relative metres. Upload column-major.
    pub clip_from_chart_metres: [[f32; 4]; 4],
    pub metres_per_pixel: f32,
    pub _pad: [f32; 3],
}

impl RibbonVertex {
    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTR: [wgpu::VertexAttribute; 4] =
            wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Uint32,3=>Float32];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTR,
        }
    }
}

#[derive(Default)]
pub struct Ribbons {
    pub vertices: Vec<RibbonVertex>,
    pub indices: Vec<u32>,
    pub truncated: bool,
}

impl Ribbons {
    fn strip(
        &mut self,
        path: &Path,
        kind: Kind,
        chart: Chart,
        height: &mut impl FnMut(Kind, [f64; 2]) -> HeightSample,
    ) {
        let opacity = kind.opacity(chart.mpp) as f32;
        if opacity <= 0. {
            return;
        }
        let half = kind.half_width(chart.mpp);
        let step = (chart.mpp * 3.).clamp(24., 1100.);
        for span in &path.spans {
            let middle = 0.5 * (span.start_m + span.end_m);
            if !chart.intersects(span.sample(middle).0, middle - span.start_m + half) {
                continue;
            }
            // Crop each great-circle arc around the nearest point on its underlying
            // great circle, before any height queries. This bounds near-view work
            // even on multi-thousand-km open-ocean services.
            let reach = chart.range_m + 2. * step + half;
            let tangent = span.axis.cross(span.a);
            let closest = chart.origin.dot(tangent).atan2(chart.origin.dot(span.a)) * EARTH;
            let length = span.end_m - span.start_m;
            let pad = if reach >= std::f64::consts::FRAC_PI_2 * EARTH {
                length
            } else {
                reach
            };
            let count = (length / step).ceil() as usize;
            let first = ((closest - pad).max(0.) / step).floor() as usize;
            let last = (((closest + pad).max(0.) / step).ceil() as usize).min(count);
            let (first, last) = if reach >= std::f64::consts::FRAC_PI_2 * EARTH {
                (0, count)
            } else {
                (first, last)
            };
            let mut previous = None;
            for i in first..=last {
                let m = span.start_m + (i as f64 * step).min(length);
                let p = span.sample(m).0;
                if !chart.intersects(p, step + half) {
                    previous = None;
                    continue;
                }
                let right = path.right_at(m);
                let rows = [-1_f32, 1.].map(|side| {
                    let q = (p + right * (f64::from(side) * half / EARTH)).normalize();
                    let h =
                        height(kind, camera::geographic(q.to_array())).filter(|v| v.is_finite())?;
                    Some(RibbonVertex {
                        point: chart.local(q, h + if kind == Kind::Rail { 0.9 } else { 0.38 }),
                        distance_side: [m as f32, side],
                        kind: kind as u32,
                        opacity,
                    })
                });
                let [Some(left), Some(right)] = rows else {
                    previous = None;
                    continue;
                };
                let current = [left, right];
                if let Some(before) = previous {
                    if self.indices.len() / 6 >= MAX_RIBBON_QUADS {
                        self.truncated = true;
                        return;
                    }
                    let n = self.vertices.len() as u32;
                    self.vertices.extend(before);
                    self.vertices.extend(current);
                    self.indices.extend([n, n + 2, n + 1, n + 1, n + 2, n + 3]);
                }
                previous = Some(current);
            }
        }
    }
}

pub struct TransportRibbons {
    paths: BTreeMap<String, (Kind, Path)>,
}

impl TransportRibbons {
    /// Only authoritative canonical map tracks. No service-relation shortcut,
    /// inferred freight routes or invented waterways are rendered.
    pub fn from_opening(network: &TransportNetwork) -> io::Result<Self> {
        let mut paths = BTreeMap::new();
        for (id, track) in &network.map_geometry()?.tracks {
            let kind = match network.segment(id).map(|s| s.mode) {
                Some(TransportMode::Rail) => Kind::Rail,
                Some(TransportMode::Shipping) => Kind::Sea,
                Some(TransportMode::InlandWaterway) => Kind::River,
                _ => continue,
            };
            let path = Path::new(track.globe_points()).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid visual path: {id}"),
                )
            })?;
            paths.insert(id.clone(), (kind, path));
        }
        Ok(Self { paths })
    }

    pub fn ribbons(
        &self,
        chart: Chart,
        mut height: impl FnMut(Kind, [f64; 2]) -> HeightSample,
    ) -> Ribbons {
        let mut mesh = Ribbons::default();
        if chart.is_valid() {
            // Detail priority when a caller supplies a very broad viewport cap.
            for pass in [Kind::Rail, Kind::River, Kind::Sea] {
                for (kind, path) in self.paths.values() {
                    if *kind == pass {
                        mesh.strip(path, *kind, chart, &mut height);
                        if mesh.truncated {
                            return mesh;
                        }
                    }
                }
            }
        }
        mesh
    }

    /// Adapter for the existing DEM and resident QWG pages. Inland navigation
    /// may use a separate river surface datum, supplied by the map caller.
    pub(crate) fn map_surface_ribbons(
        &self,
        chart: Chart,
        dem: &mut crate::terrain::ElevationSampler<'_>,
        water: &crate::hydrology::WaterPages,
        river_surface: impl Fn([f64; 2]) -> HeightSample,
    ) -> Ribbons {
        self.ribbons(chart, |kind, lon_lat| match kind {
            Kind::Rail if water.point_is_water(lon_lat) == Some(false) => dem.sample(lon_lat).ok(),
            Kind::Sea if water.point_is_water(lon_lat) == Some(true) => Some(0.),
            Kind::River => river_surface(lon_lat),
            _ => None,
        })
    }

    /// A caller may use active freight records or an explicit route selection for
    /// active_cargo. An open service alone is not evidence of active cargo.
    pub fn cargo_ships(
        &self,
        chart: Chart,
        clock: cargo_ship_instances::MotionClock,
        network: &TransportNetwork,
        active_cargo: impl Fn(&str) -> bool,
        water_height: impl Fn([f64; 2]) -> HeightSample,
    ) -> Vec<cargo_ship_instances::Instance> {
        let mut ships = Vec::new();
        if !chart.is_valid() || cargo_ship_instances::opacity(chart.mpp) <= 0. {
            return ships;
        }
        for (id, (kind, path)) in &self.paths {
            if *kind != Kind::Sea
                || !active_cargo(id)
                || !path.relevant(chart)
                || !network
                    .availability(id)
                    .is_some_and(|a| a.open && a.capacity_units > 0)
            {
                continue;
            }
            if let Some(ship) = cargo_ship_instances::place(id, path, chart, clock, &water_height) {
                ships.push(ship);
                if ships.len() == cargo_ship_instances::MAX_SHIPS {
                    break;
                }
            }
        }
        ships
    }
}

#[cfg(test)]
mod tests;
