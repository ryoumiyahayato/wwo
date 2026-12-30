//! One resident catalog, one opening snapshot. Only matrices are streamed.
//! Geometry, shore tests and transport polylines never depend on camera LOD.
use crate::{
    camera::{self, Camera, EARTH},
    glb_cold_loader::{ColdMeshes, GpuMeshId, MeshBounds, PackVertex},
    landmarks::Landmarks,
    world::{AdministrativePixel, PoliticalIds, Tile},
};
use glam::{DVec2, DVec3};
use wgpu::util::DeviceExt;
use serde_json::Value;
use std::{collections::BTreeMap, io, ops::Range};
use wwo_map_lab::{
    transport::TransportNetwork, water_geometry::WaterGeometry,
};

mod city_walls;
pub(crate) mod consignments;
pub(crate) mod corridors;
mod forests;
mod frontages;
mod great_walls;
mod worksites;
pub(crate) mod live_traffic;
mod placement;
pub(crate) use placement::CityMask;
#[cfg(test)]
mod tests;
pub(crate) mod traffic;

type Geo = [f64; 2];
const SITE_PIGMENT: u32 = u32::MAX;
const BRIDGE: u32 = u32::MAX - 2;
// Static material in instances.wgsl, outside the worksite and landmark range.
const STONE_ARCH_FINISH: f32 = 17.;
const LOCOMOTIVE: u32 = u32::MAX - 3;
const GARDEN: u32 = u32::MAX - 1;
const ROW: u32 = 1 << 24;
const CORNER: u32 = 2 << 24;
const PAINT: u32 = (1 << 24) - 1;
const WESTMINSTER_CLOCK: &str = "landmark:westminster_clock_tower_1900";
const FORBIDDEN_CITY: &str = "landmark:forbidden_city_1900";
const WINTER_PALACE: &str = "landmark:winter_palace_south_front_1900";

pub(crate) fn registered_palace(id: &str) -> bool {
    matches!(id, FORBIDDEN_CITY | WINTER_PALACE)
}

// These legacy details used to replace a T1 kit at close range.
pub(crate) fn paired_city(landmark: &str) -> Option<&'static str> {
    match landmark {
        "landmark:statue_of_liberty_1900" => Some("reba:chandler:996"),
        WESTMINSTER_CLOCK => Some("reba:chandler:817"),
        "landmark:eiffel_tower_1900" => Some("reba:chandler:1081"),
        FORBIDDEN_CITY => Some("reba:chandler:143"),
        WINTER_PALACE => Some("reba:chandler:1219"),
        "landmark:hagia_sophia_1900" => Some("reba:chandler:623"),
        _ => None,
    }
}

fn radial(p: Geo) -> DVec3 {
    DVec3::from_array(camera::frame(p)[2])
}

fn shifted(p: Geo, meters: DVec2) -> Geo {
    let [east, north, up] = camera::frame(p).map(DVec3::from_array);
    camera::geographic(
        (up + (east * meters.x + north * meters.y) / EARTH)
            .normalize()
            .to_array(),
    )
}

fn seed(id: &str) -> u32 {
    id.bytes()
        .fold(2166136261, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619))
}

fn invalid(detail: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail.into())
}

trait Surface {
    fn land(&self, p: Geo) -> io::Result<bool>;
    fn clear(&self, a: Geo, b: Geo, sea: bool) -> io::Result<bool>;
}

impl Surface for WaterGeometry {
    fn land(&self, p: Geo) -> io::Result<bool> {
        self.point_is_land(p)
    }
    fn clear(&self, a: Geo, b: Geo, sea: bool) -> io::Result<bool> {
        if sea {
            self.water_segment(a, b)
        } else {
            self.land_segment(a, b)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Asset {
    id: GpuMeshId,
    bounds: MeshBounds,
    architecture: bool,
}

impl Asset {
    fn new(id: GpuMeshId, bounds: MeshBounds, key: &str) -> Self {
        let architecture = key.starts_with("block_")
            || key == "kyoto"
            || placement::LANDMARKS.iter().any(|&(_, name)| key == name)
            || ["t2_", "t3_", "t4_", "t5_"]
                .into_iter()
                .any(|prefix| key.starts_with(prefix));
        Self {
            id,
            bounds,
            architecture,
        }
    }

    fn extent(self) -> DVec3 {
        DVec3::from_array(std::array::from_fn(|i| {
            f64::from(self.bounds.min[i].abs().max(self.bounds.max[i].abs()))
        }))
    }
}

#[derive(Default)]
struct Catalog<'a>(BTreeMap<&'a str, (Asset, &'a Value)>);

impl<'a> Catalog<'a> {
    fn read(meshes: &'a ColdMeshes) -> io::Result<Self> {
        let mut catalog = Self::default();
        for pack in meshes.packs() {
            let assets = meshes
                .manifest(pack)
                .and_then(|m| m["assets"].as_array())
                .ok_or_else(|| invalid(pack))?;
            for entry in assets {
                let key = entry["id"].as_str().ok_or_else(|| invalid(pack))?;
                let id = meshes.id(pack, key).ok_or_else(|| invalid(key))?;
                let bounds = meshes.mesh(id).ok_or_else(|| invalid(key))?.bounds;
                if catalog
                    .0
                    .insert(key, (Asset::new(id, bounds, key), entry))
                    .is_some()
                {
                    return Err(invalid(format!("duplicate scene asset {key}")));
                }
            }
        }
        Ok(catalog)
    }
    fn get(&self, key: &str) -> io::Result<Asset> {
        self.0
            .get(key)
            .map(|v| v.0)
            .ok_or_else(|| invalid(format!("missing scene asset {key}")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    asset: Asset,
    up: DVec3,
    forward: DVec3,
    scale: f64,
    lift: f64,
    roof: f64,
    pigment: u32,
    limit_mpp: f64,
}

impl Pose {
    fn tint(self) -> f32 {
        match self.pigment {
            BRIDGE | LOCOMOTIVE => 1.,
            SITE_PIGMENT => 0.5,
            GARDEN => -0.76,
            0 => if self.asset.architecture { 0. } else { 1. },
            code => (code & PAINT) as f32,
        }
    }
    fn street_tint(self, width: f64) -> f32 {
        // Western roof swatches from placement::palette in TownColors' BGR444.
        // Vienna uses these finishes on the eastern kit.
        const SLATE: u32 = 0x444;
        const TILE: u32 = 0x13a;
        const STONE: u32 = 0x456;
        let roof = (self.pigment & PAINT) >> 12;
        if !matches!(roof, SLATE | TILE | STONE) || self.up.y <= 0. {
            return self.tint();
        }
        // Short runs of related shades in fixed world metres. Reversing a
        // frontage or turning a wing across its yard preserves the street axis.
        let x = EARTH * self.up.x;
        let y = EARTH * self.up.y;
        let north2 = self.forward.y.powi(2) / (1. - self.up.y.powi(2)).max(1e-8);
        let axis = (2. * north2 - 1.).powi(2);
        let run = 0.48 * (x / 174. + y / 251.).sin() + 0.30 * (y / 126. - x / 243.).cos();
        let lot = 0.23 * ((width - 254.) / 12.).sin() + 0.18 * (2. * axis - 1.);
        let blend = 0.58 * camera::smooth(-0.4, 0.65, run + lot);
        let other = match roof {
            TILE if axis > 0.5 => SLATE,
            TILE => STONE,
            _ => TILE,
        };
        // Preserve paving. Only the shared GPU finish changes, since the
        // CPU uses bits of the original roof for courtyard geometry.
        let mut paint = self.pigment & 0xfff;
        for shift in [0u32, 4, 8] {
            let channel = |rgb: u32| f64::from((rgb >> shift) & 15);
            let value = channel(roof) + blend * (channel(other) - channel(roof));
            paint |= (value.round() as u32) << (12 + shift);
        }
        paint as f32
    }
    fn longest(self) -> f64 {
        let b = self.asset.bounds;
        let span = |i: usize| f64::from(b.max[i]) - f64::from(b.min[i]);
        self.scale * span(0).max(span(1) * self.roof).max(span(2))
    }
    fn nearest_house(self, poses: &[Pose]) -> io::Result<&Pose> {
        poses
            .iter()
            .filter(|b| b.pigment != 0 && b.pigment < GARDEN)
            .min_by(|a, b| {
                self.up
                    .distance_squared(a.up)
                    .total_cmp(&self.up.distance_squared(b.up))
            })
            .ok_or_else(|| invalid("missing inner streets"))
    }

    fn ground(asset: Asset, p: Geo, axis: DVec2, limit_mpp: f64) -> Self {
        let [east, north, up] = camera::frame(p).map(DVec3::from_array);
        Self {
            asset,
            up,
            forward: east * axis.x + north * axis.y,
            scale: 1.,
            lift: 0.,
            roof: 1.,
            pigment: 0,
            limit_mpp,
        }
    }
}

#[repr(C)]
#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
struct Matrix([[f32; 4]; 4]);

impl Matrix {
    fn screen(&self, [u,v,t]: [f32; 3], [w,h]: [f32; 2]) -> [f32; 2] {
        let [x,y,z,o] = self.0;
        let axis = |i:usize| o[i]+u*x[i]+v*y[i]+t*z[i];
        [(1.+axis(0))*w*0.5,(1.-axis(1))*h*0.5]
    }
}

// The upright axis has zero screen X for buildings, vehicles, plumes and
// groves. Keep every other f32 bit. Frontier spans use all 16 components.
type Upright = [f32; 15];

// Same chart/depth convention as landmarks::ModelPose. Screen-space relief
// already shades the terrain; its chart has datum zero for ground and water.
struct View {
    projection: camera::PointProjection,
    reach: f64,
    size: [f64; 2],
    mpp: f64,
    sin: f64,
    cos: f64,
}

impl View {
    fn new(camera: &Camera, size: [u32; 2]) -> Self {
        let (sin, cos) = camera.pitch().sin_cos();
        let projection = camera.point_projection(size);
        let [x, y] = projection.center;
        let [w, h] = size.map(f64::from);
        let reach = x
            .abs()
            .max((w - x).abs())
            .hypot(y.abs().max((h - y).abs()) / cos)
            * camera.mpp
            / EARTH;
        Self {
            projection,
            reach,
            size: size.map(f64::from),
            mpp: camera.mpp,
            sin,
            cos,
        }
    }

    fn matrix(&self, pose: Pose) -> Option<Matrix> {
        let village = pose.limit_mpp == corridors::VILLAGE_MPP;
        if self.mpp > pose.limit_mpp || (!village && self.mpp == pose.limit_mpp) {
            return None;
        }
        let [w, h] = self.size;
        let margin = (pose.asset.extent().length() * pose.scale + pose.lift.abs()) / self.mpp;
        // The chart expands angular distances. Reject distant districts
        // before computing atan2 for every tile of every city.
        let reach = self.reach + 2. * margin * self.mpp / (self.cos * EARTH);
        if self.projection.blend == 1.
            && pose
                .up
                .distance_squared(DVec3::from_array(self.projection.axes[2]))
                > reach * reach
        {
            return None;
        }
        let [x, y] = self.projection.project(pose.up.to_array())?;
        if x < -margin || y < -margin || x > w + margin || y > h + margin {
            return None;
        }
        let depth = h * self.mpp;
        let axis = |v: DVec3| {
            let dx = camera::dot(self.projection.axes[0], v.to_array());
            let dy = camera::dot(self.projection.axes[1], v.to_array());
            [
                2. * dx / (w * self.mpp),
                2. * dy * self.cos / depth,
                dy * self.sin / (4. * depth),
                0.,
            ]
        };
        let vertical = [0., 2. * self.sin / depth, -self.cos / (4. * depth), 0.];
        let origin = [
            2. * x / w - 1.,
            1. - 2. * y / h + pose.lift * vertical[1],
            0.5 + (0.5 - y / h) * self.sin / (4. * self.cos) + pose.lift * vertical[2],
            f64::from(pose.tint()),
        ];
        let scaled = |a: [f64; 4]| a.map(|x| (x * pose.scale) as f32);
        let mut columns = [
            scaled(axis(pose.up.cross(pose.forward))),
            scaled(vertical.map(|c| c * pose.roof)),
            scaled(axis(pose.forward)),
            origin.map(|x| x as f32),
        ];
        // Affine transforms leave three spare components for base radii and opacity.
        let extent = pose.asset.extent();
        // Make the trusses and rolling stock legible at the 5 km ruler.
        // Never stretch a bridge past its banks or beyond its tested footprint.
        // Even the longest locomotive half remains within the 600 m turn margin.
        if matches!(pose.pigment, BRIDGE | LOCOMOTIVE) {
            let t = camera::smooth(28., 62.5, self.mpp);
            let factors = if pose.pigment == BRIDGE {
                [((48. + 90. * t) / pose.scale).min(1.), 1., 1.]
            } else {
                // Spread the coach roofs at close range. The longitudinal
                // envelope and the distance from the track stay unchanged.
                [1.72 + 1.18 * t, 1.23 + 1.37 * t, 1. + 0.28 * t]
            };
            for (column, factor) in columns.iter_mut().zip(factors) {
                for v in &mut column[..3] {
                    *v *= factor as f32;
                }
            }
        }
        columns[0][3] = extent.x as f32;
        columns[2][3] = extent.z as f32;
        columns[1][3] = (1. - camera::smooth(pose.limit_mpp * 0.82, pose.limit_mpp, self.mpp)) as f32;
        Some(Matrix(columns))
    }

    // Same projected corners, opacity and page suppression as the resident
    // landmark captions. Never use the centre of a resource cell as a proxy.
    fn caption_bounds(&self, pose: Pose, covered: &impl Fn(Geo) -> bool) -> Option<(Geo, [f32; 4], Matrix)> {
        let matrix = self.matrix(pose)?;
        let point = camera::geographic(pose.up.to_array());
        if covered(point) || matrix.0[1][3] < 0.5 { return None; }
        let [w,h] = self.size.map(|n| n as f32);
        let MeshBounds { min, max } = pose.asset.bounds;
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for u in [min[0],max[0]] {
            for v in [min[1],max[1]] {
                for t in [min[2],max[2]] {
                    let corner = matrix.screen([u,v,t], [w,h]);
                    for i in 0..2 {
                        lo[i] = lo[i].min(corner[i]);
                        hi[i] = hi[i].max(corner[i]);
                    }
                }
            }
        }
        if (hi[0]-lo[0]).max(hi[1]-lo[1]) < 4. { return None; }
        Some((point,[lo[0]-2.,lo[1]-2.,hi[0]-lo[0]+4.,hi[1]-lo[1]+4.],matrix))
    }
}

// Three quads per visible stack, pinned to the paused scene clock.
const MAX_PUFFS: usize = 192;
fn plume(
    rows: &mut Vec<Matrix>,
    source: &Matrix,
    cap: [f32; 3],
    clock: f64,
    view: &View,
    train: bool,
) {
    if rows.len() + 3 > MAX_PUFFS {
        return;
    }
    let [x, y, z, mut origin] = source.0;
    for i in 0..3 {
        origin[i] += x[i] * cap[0] + y[i] * cap[1] + z[i] * cap[2];
    }
    origin[3] = -2.;
    let [w, h] = view.size.map(|n| (n * view.mpp) as f32);
    let fade = 1. - camera::smooth(camera::MIN_MPP, 2500. / camera::SCALE_TARGET_PIXELS, view.mpp) as f32;
    if !train {
        // Carry the chimney foot for the same terrain offset as the mesh.
        // Rise projects onto depth alone in a plan view. The transverse
        // axis is common to all three strips so their ends meet exactly.
        let foot = [origin[0] - y[0]*cap[1], origin[1] - y[1]*cap[1]];
        let phase = (clock / 6. + f64::from(cap[2])).rem_euclid(1.) as f32;
        let drift = 240_f32;
        let rise = 396. * view.sin as f32;
        let depth = -396. * view.cos as f32 / (4. * h);
        let transverse = 2. * 152. / drift.hypot(rise);
        let across = [-rise*transverse/w, drift*transverse/h, 0., 2. + phase];
        let mut a = origin;
        for i in 0..3 {
            let t = (i+1) as f32 / 3.;
            let b = [
                origin[0] + 2.*drift*t*(0.35 + 0.65*t)/w,
                origin[1] + 2.*rise*t/h,
                origin[2] + depth*t,
                origin[3],
            ];
            let mut center = origin;
            let mut along = [0., 0., 0., i as f32];
            for k in 0..3 {
                center[k] = (a[k]+b[k])*0.5;
                along[k] = (b[k]-a[k])*0.5;
            }
            rows.push(Matrix([across, [0.,foot[0],foot[1],fade*y[3]], along, center]));
            a = b;
        }
        return;
    }
    for i in 0..3 {
        let t = (clock / 3.2 + i as f64 / 3. + cap[2] as f64).rem_euclid(1.) as f32;
        let radius = 42. + 90. * t;
        let mut p = origin;
        let rise = t * 150.;
        let trail = t * 200.
            / (view.mpp as f32
                * (z[0] * view.size[0] as f32 * 0.5)
                    .hypot(z[1] * view.size[1] as f32 * 0.5)
                    .max(0.01));
        p[0] += t * t * 170. / w - z[0] * trail;
        p[1] += 2. * rise / h - z[1] * trail;
        p[2] -= rise / (4. * h) + z[2] * trail;
        let alpha = 0.27 * (1. - t) * fade * y[3];
        rows.push(Matrix([
            [2. * radius / w, 0., 0., 1.],
            [0., 0., 0., alpha],
            [0., 2. * radius / h, 0., 1.],
            p,
        ]));
    }
}

const SHADER: &str = concat!(include_str!("ground_frame.wgsl"),"\n",include_str!("cold_scene/worksites.wgsl"),"\n",include_str!("cold_scene/instances.wgsl"),"\n",include_str!("cold_scene/great_walls.wgsl"));

fn pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    fragment: &str,
    grid: &wgpu::BindGroupLayout,
    profiles: Option<&wgpu::BindGroupLayout>,
) -> wgpu::RenderPipeline {
    instance_pipeline(device, format, fragment, &std::iter::once(grid).chain(profiles).collect::<Vec<_>>())
}

pub(crate) fn marked_forest_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layouts: [&wgpu::BindGroupLayout; 3],
) -> wgpu::RenderPipeline {
    instance_pipeline(device, format, "marked_forest", &layouts)
}

fn instance_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    fragment: &str,
    groups: &[&wgpu::BindGroupLayout],
) -> wgpu::RenderPipeline {
    let shadow = fragment == "shadow";
    let frontier = fragment == "frontier";
    let full = wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x4,5=>Float32x4,6=>Float32x4];
    let packed = wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x3,5=>Float32x4,6=>Float32x4];
    let layouts = [
        PackVertex::layout(),
        wgpu::VertexBufferLayout {
            array_stride: (if frontier {size_of::<Matrix>()} else {size_of::<Upright>()}) as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: if frontier { &full } else { &packed },
        },
    ];
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("WWO 1900 packed RGBA8 instancing"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("WWO cold instances"),
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Terrain anchored instances"),
            bind_group_layouts: groups,
            push_constant_ranges: &[],
        })),
        // COLOR_0 palm fronds are two-sided.
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: matches!(fragment, "solid" | "marked_forest" | "frontier"),
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        multiview: None,
        cache: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(match fragment { "shadow" => "base", "frontier" => "frontier_vertex", _ => "vs" }),
            compilation_options: Default::default(),
            buffers: &layouts[usize::from(shadow)..],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
    })
}

#[derive(Default)]
struct Clock {
    previous: Option<f64>,
    elapsed: f64,
}
impl Clock {
    // The host water phase is already speed-scaled, including its 100000s
    // wrapping period. Never sample wall time or integrate through a pause.
    fn update(&mut self, phase: f64, paused: bool) -> f64 {
        if let Some(last) = self.previous.replace(phase) {
            if !paused {
                self.elapsed += (phase - last).rem_euclid(100_000.);
            }
        }
        self.elapsed
    }
}

/// Immutable placement inputs. The worker needs neither a mutable world nor the page's GPU bindings.
pub(crate) struct OpeningSites {
    places: Vec<NamedPlace>,
    footprints: Vec<Footprint>,
}

struct NamedPlace {
    id: String,
    coordinates: Geo,
    population: Option<u64>,
    capital: bool,
    major: bool,
}

struct Footprint {
    place: Option<(usize, String)>,
    point: Geo,
    radius: f64,
}

impl OpeningSites {
    pub(crate) fn collect(places: &[crate::world::Place], legacy: Option<&Landmarks>) -> Self {
        let places = places.iter().filter(|place| {
            !place.reference && crate::ui::active(crate::world::POLITICAL_OPENING_DATE,
                &place.from_date, &place.to_date)
                && matches!(place.symbol.as_str(), "capital" | "city" | "town" | "settlement" | "admin_primary")
        }).map(|place| NamedPlace {
            id: place.id.clone(), coordinates: place.coordinates, population: place.city_population,
            capital: place.symbol == "capital",
            major: matches!(place.symbol.as_str(), "capital" | "city" | "admin_primary"),
        }).collect();
        let mut footprints = Vec::new();
        if let Some(old) = legacy {
            old.reserve_footprints(|place, point, radius| footprints.push(Footprint {
                place: place.map(|(i, name)| (i, name.to_owned())), point, radius,
            }));
        }
        Self { places, footprints }
    }
}

type Report<'a> = &'a dyn Fn(u32) -> io::Result<()>;

fn batch(report: Report<'_>, start: u32, end: u32, done: usize, total: usize) -> io::Result<()> {
    report(start + ((end - start) as usize * done / total.max(1)) as u32)
}

#[derive(Clone, Copy)]
pub(crate) enum SiteKind {
    Steel, Coal, Oil, Iron, Port, Grain, Wharf, Estate, Sawmill,
}

impl SiteKind {
    // Only the dedicated meshes in worksites::materials qualify.
    fn from_finish(finish: f32) -> Option<Self> {
        Some(match finish as u8 {
            1 => Self::Steel, 2 => Self::Coal, 3 => Self::Oil, 4 => Self::Iron,
            5 => Self::Port, 6 => Self::Grain, 8 => Self::Wharf,
            9 => Self::Estate, 10 => Self::Sawmill,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SiteBounds {
    pub kind: SiteKind,
    pub area: [f32; 4],
    pub tip: Option<[f32; 2]>,
    pub sheaves: Option<[[f32; 2]; 2]>,
}

pub(crate) struct Scene {
    pub(crate) forest: forests::Forest,
    pub(crate) rails: crate::transport_scene::GroundRails,
    city_walls: city_walls::Walls,
    great_walls: great_walls::Walls,
    fixed: Vec<Pose>,
    worksites: worksites::Worksites,
    site_details: Option<worksites::Details>,
    finishes: Vec<f32>,
    site_indices: Vec<usize>,
    landmarks: BTreeMap<String, usize>,
    landmark_outlines: BTreeMap<GpuMeshId, std::sync::Arc<[[f32;3]]>>,
    heritage: Vec<usize>,
    supercities: BTreeMap<GpuMeshId, String>,
    clock: Clock,
    traffic: traffic::Traffic,
    fleet: consignments::Fleet,
    opaque: wgpu::RenderPipeline,
    wake: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    stacks: BTreeMap<GpuMeshId, [f32; 3]>,
    smoke: Vec<Matrix>,
    smoke_range: Range<u32>,
    kit: BTreeMap<GpuMeshId, String>,
    city_counts: [usize; 5],
    startup_ms: f64,
    profiles: wgpu::BindGroup,
    residential_active: bool,
    uploaded: Vec<Upright>,
    buffer: wgpu::Buffer,
    rows: Vec<Matrix>,
    buckets: BTreeMap<GpuMeshId, Vec<Matrix>>,
    batches: Vec<(GpuMeshId, Range<u32>)>,
}

impl Scene {
    /// Called exactly once when the formal opening snapshot becomes available,
    /// independently of the camera. No page source survives this call.
    pub(crate) fn startup_cold_upload(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        meshes: &ColdMeshes,
        shader: &wgpu::ShaderModule,
        grid: &wgpu::BindGroupLayout,
        layouts: [&wgpu::BindGroupLayout; 3],
        water: &WaterGeometry,
        network: &TransportNetwork,
        districts: &BTreeMap<wwo_map_lab::administrative::AdminId, u32>,
        mut sites: OpeningSites,
        ids: &PoliticalIds,
        tile: &Tile,
        report: Report<'_>,
        elevation: Option<&crate::terrain::SharedElevation>,
        masks: &[CityMask],
        ground: &mut crate::terrain::CityGround,
        transport: &mut crate::transport_scene::TransportScene,
    ) -> io::Result<Self> {
        let start = std::time::Instant::now();
        let catalog = Catalog::read(meshes)?;
        let mut routes = traffic::Routes::opening(network)?;
        report(18)?;
        // As in Page::ids_at, fixed level-2 IDs survive the water overlay.
        let factories = |p| match (!ids.bytes.is_empty()).then(|| ids.point_at(tile, p).1) {
            Some(AdministrativePixel::FixedLevel2(id)) => districts.get(&id).copied().unwrap_or(0),
            _ => 0,
        };
        let mut plan = placement::Plan::new(&catalog, water);
        plan.masks = masks;
        plan.elevation = elevation.map(|source| source.sampler());
        for footprint in &sites.footprints {
            plan.legacy(footprint.place.as_ref().map(|(i, name)| (*i, name.as_str())),
                footprint.point, footprint.radius);
        }
        plan.sites(|name| meshes.canal_lock_at(name, [1900, 1, 1]).is_some())?;
        report(20)?;
        plan.build_cities(&routes.axes, &factories, report)?;
        // Fixed stations and the main streets already occupy their plots.
        // Give sourced sites priority over both rounds of extra housing.
        plan.facilities(&routes)?;
        plan.opening_places(&routes.axes, &factories, report)?;
        plan.named_places(&mut sites.places, &routes.axes, &factories, report)?;
        report(65)?;
        plan.crossings.models.append(&mut plan.crossings.avenues);
        plan.representative_sites()?;
        report(68)?;
        // Traffic consumes the paths. Keep the placement axes for the final shore check.
        let axes = std::mem::take(&mut routes.axes);
        let mut traffic = traffic::Traffic::build(&catalog, water, routes, &plan)?;
        plan.rock_salt()?;
        let landings = plan.finish_town_infill(&axes)?;
        drop(axes);
        traffic.prepare_liner_turns(water, &plan)?;
        report(70)?;
        let mut kit = BTreeMap::new();
        let mut totals = BTreeMap::new();
        for (&name, (asset, _)) in &catalog.0 {
            if meshes.id("world-kit", name) == Some(asset.id)
                || meshes.id("bridges-v1", name) == Some(asset.id)
            {
                kit.insert(asset.id, name.to_owned());
                totals.insert(name, 0usize);
            }
        }
        let count = |pose: Pose| {
            if let Some(name) = kit.get(&pose.asset.id) {
                *totals.get_mut(name.as_str()).unwrap() += 1;
            }
        };
        plan.instances.iter().copied().for_each(count);
        eprintln!("P77 opening world kit {totals:?}");
        let city_walls = city_walls::Walls::upload(device, &plan)?;
        plan.crossings.overview_rails(&plan.ground.1, transport);
        *ground = plan.ground;
        report(72)?;
        let mut supercities = BTreeMap::new();
        for (&name, &i) in &plan.landmarks {
            let pose = plan.instances[i];
            let meta = &catalog.0[name].1;
            if let Some(anchor) = meta.get("anchor") {
                let source: Geo = serde_json::from_value(anchor.clone())?;
                let shift = radial(source).distance(pose.up) * EARTH;
                let p = if shift == 0. {
                    source
                } else {
                    camera::geographic(pose.up.to_array())
                };
                let land = water.point_is_land(p)?;
                if (shift > 0. && (placement::bridge(name) || water.point_is_land(source)?))
                    || shift > f64::from(placement::shore_limit_m(name))
                    || (!land && !placement::bridge(name))
                {
                    return Err(invalid(format!(
                        "{name}: invalid shore correction {shift}m"
                    )));
                }
                let neighbour = pose.nearest_house(&plan.instances)?;
                eprintln!(
                    "supercity placed {name} lon={} lat={} mesh={} land={} nearest_m={:.1} longest_ratio={:.4} shift_m={:.3}{}",
                    p[0],p[1],pose.asset.id.0,land,pose.up.distance(neighbour.up)*EARTH,
                    pose.longest()/neighbour.longest(),shift,landings.notes.get(&i).map_or("", String::as_str)
                );
                supercities.insert(pose.asset.id, name.to_owned());
            }
        }
        eprintln!("supercity resident and placed {}/{}", supercities.len(), crate::glb_cold_loader::SUPERCITIES.len() * 4);
        let mut fixed = plan.instances;
        frontages::stations(&mut fixed, &catalog)?;
        let extra_rows = fixed.iter().map(frontages::extra_rows).sum::<usize>();
        let capacity = (fixed.len()
            + city_walls.count
            + plan.crossings.models.len()
            + extra_rows
            + MAX_PUFFS
            + consignments::MAX_ROWS
            + traffic.max_instances())
        .max(1);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("WWO resident instance matrices"),
            size: (capacity * size_of::<Upright>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let buckets = catalog
            .0
            .values()
            .map(|(asset, _)| (asset.id, Vec::new()))
            .collect();
        report(74)?;
        let forest = forests::Forest::new(
            device,
            shader,
            layouts,
            meshes,
            &catalog,
            network,
            &fixed,
            &sites.footprints,
        )?;
        report(76)?;
        fixed.extend(plan.crossings.models);
        let materials = worksites::materials(&catalog);
        let stone_arch = meshes.id("bridges-v1", "bridge_stone_arch");
        let mut site_indices = Vec::new();
        let finishes: Vec<_> = fixed.iter().enumerate().map(|(i,pose)| {
            if pose.pigment == BRIDGE && Some(pose.asset.id) == stone_arch {
                return STONE_ARCH_FINISH;
            }
            let finish = materials.get(&pose.asset.id).copied().unwrap_or(0.);
            // This shaft shares a mesh only. Leave the public resource
            // layer in charge of its label, never emit a static coal icon.
            if finish == 2. && matches!(plan.worksites.plots.get(&i), Some(worksites::Site::Halite(_))) {
                return worksites::HALITE;
            }
            if SiteKind::from_finish(finish).is_some() { site_indices.push(i); }
            finish
        }).collect();
        // The stationary footprint and finish are independent of camera,
        // simulation time and UI mode. Only the projected axes and centre
        // change. Preserve f32 precision and the 24-bit paint format.
        if fixed.len() > (1 << 24) - 16 { return Err(invalid("cold instance index overflow")); }
        let street_kits: Vec<_> = catalog.0.iter().filter_map(|(&name, (asset, _))| {
            matches!(name,
                "block_west_europe" | "block_east_europe" |
                "t5_western_europe_sparse_homes" | "t5_eastern_europe_sparse_homes" |
                "t2_western_europe_suburb" | "t2_eastern_europe_suburb" |
                "t4_western_europe_compact_block" | "t4_eastern_europe_compact_block" |
                "t2_western_europe_core_commercial" | "t2_eastern_europe_core_commercial"
            ).then_some(asset.id)
        }).collect();
        // Factories and workshops can carry the same district swatches.
        // Only the urban housing kits receive the close night treatment.
        let housing_kits: Vec<_> = catalog.0.iter().filter_map(|(&name, (asset, _))| {
            matches!(name,
                "block_west_europe" | "block_east_europe" | "block_americas" |
                "block_east_asia" | "block_south_se_asia" | "block_mena" |
                "t2_western_europe_suburb" | "t2_eastern_europe_suburb" |
                "t2_americas_frontier_suburb" | "t2_east_asia_suburb" |
                "t2_south_southeast_asia_suburb" | "t2_islamic_mena_suburb" |
                "t4_western_europe_compact_block" | "t4_eastern_europe_compact_block" |
                "t4_americas_frontier_compact_block" | "t4_east_asia_compact_block" |
                "t4_south_southeast_asia_compact_block" | "t4_islamic_mena_compact_block"
            ).then_some(asset.id)
        }).collect();
        // Only tint domestic roofs. District colours also encode wing
        // placement, so leave the original poses and their bits intact.
        let sandstone_kits: Vec<_> = catalog.0.iter().filter_map(|(&name, (asset, _))| {
            (name == "block_mena" || (name.contains("_islamic_mena_")
                && !name.ends_with("_factory") && !name.ends_with("_workshop")
                && !name.ends_with("_railway_station"))).then_some(asset.id)
        }).collect();
        let arid = |point| {
            use wwo_map_lab::resource_geography::{ClimateZone, district_natural_traits};
            if ids.bytes.is_empty() { return false; }
            let AdministrativePixel::FixedLevel2(id) = ids.point_at(tile, point).1 else { return false; };
            district_natural_traits(id).and_then(|row| row.climate_zone) == Some(ClimateZone::Arid)
        };
        let entries = fixed.iter().zip(&finishes).map(|(p,&finish)| {
            let r = p.asset.extent();
            let tint = if street_kits.contains(&p.asset.id) {
                p.street_tint(2. * r.x.max(r.z) * p.scale)
            } else { p.tint() };
            // Use the sign of the uploaded finish only. Positive magnitudes
            // >= 1 are exact, distinct from the garden's -0.76 and live rows.
            let regional = if finish == 11. {
                placement::kit(camera::geographic(p.up.to_array())) == "south_southeast_asia"
            } else if finish == 12. {
                let point = camera::geographic(p.up.to_array());
                placement::kit(point) == "islamic_mena" && arid(point)
            } else {
                finish == 0. && tint > 1. && sandstone_kits.contains(&p.asset.id)
                    && arid(camera::geographic(p.up.to_array()))
            };
            // instance_profile restores the half-width for both model and shadow.
            // Its sign is independent of the regional finish in the last lane.
            let housing = finish == 0. && tint > 1. && housing_kits.contains(&p.asset.id);
            let width = r.x as f32;
            [if housing { -width } else { width }, r.z as f32, if regional { -tint } else { tint }]
        }).collect::<Vec<_>>();
        let profile_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Opening city instance footprints and finishes"),
            contents: bytemuck::cast_slice(&entries),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Opening city instances"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::VERTEX, count: None,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false, min_binding_size: None,
                },
            }],
        });
        let profiles = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Opening city instances"), layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: profile_buffer.as_entire_binding() }],
        });
        // Bridges also carry traffic. Keep their physical spans when omitting
        // heritage models from the economic and military views.
        let mut heritage: Vec<_> = plan.landmarks.iter().filter_map(|(name, &index)|
            (!placement::bridge(name)).then_some(index)).collect();
        heritage.sort_unstable();
        report(77)?;
        Ok(Self {
            forest,
            rails: transport.ground_rails(),
            city_walls,
            great_walls: great_walls::Walls::new(device, format, grid, water, elevation)?,
            fixed,
            worksites: plan.worksites,
            site_details: worksites::Details::upload(device, &catalog, &totals, &landings.meshes),
            finishes,
            site_indices,
            heritage,
            traffic,
            fleet: consignments::Fleet::read(&catalog)?,
            landmark_outlines: meshes.landmark_outlines.clone(),
            landmarks: plan
                .landmarks
                .into_iter()
                .map(|(k, i)| (k.to_owned(), i))
                .collect(),
            supercities,
            clock: Clock::default(),
            opaque: pipeline(device, format, "solid", grid, Some(&layout)),
            wake: pipeline(device, format, "wake", grid, Some(&layout)),
            shadow: pipeline(device, format, "shadow", grid, Some(&layout)),
            profiles,
            residential_active: false,
            uploaded: Vec::new(),
            stacks: catalog
                .0
                .values()
                .filter_map(|(a, _)| Some((a.id, meshes.mesh(a.id)?.stack?)))
                .collect(),
            smoke: Vec::with_capacity(MAX_PUFFS),
            smoke_range: 0..0,
            kit,
            city_counts: plan.placed,
            startup_ms: start.elapsed().as_secs_f64() * 1000.,
            buffer,
            buckets,
            rows: Vec::with_capacity(capacity),
            batches: Vec::with_capacity(catalog.0.len()),
        })
    }

    pub(crate) fn status(&self) -> Value {
        let (ships, trains) = self.traffic.counts();
        let fixed = self.fixed.len() + self.city_walls.count;
        serde_json::json!({
            "matrix_bytes":self.buffer.size(),"forest_input_bytes":self.forest.input_bytes(),
            "fixed_instance_bytes":self.fixed.len()*size_of::<[f32;3]>(),
            "city_tiers":self.city_counts, "fixed":fixed, "city_wall_instances":self.city_walls.count,
            "visible_city_wall_instances":if self.rows.is_empty() {0} else {self.city_walls.visible()},
            "ships":ships,"trains":trains,"instance_capacity":fixed+self.traffic.max_instances(),
            "total_instances":fixed+self.traffic.instances(),
            "visible_instances":self.rows.len()-self.smoke_range.len(),
            "smoke_quads":self.smoke_range.len(),"traffic_seconds":self.traffic.seconds(),
            "visible_trains_ndc":self.batches.iter().filter(|(id,_)|self.kit.get(id).is_some_and(|name|name=="unit_steam_train"))
                .flat_map(|(_,range)|range.clone().map(|i|self.rows[i as usize].0[3][..2].to_vec())).collect::<Vec<_>>(),
            "visible_world_kit":self.batches.iter().filter_map(|(id, range)| {
                self.kit.get(id).map(|name|(name, range.len()))
            }).collect::<BTreeMap<_,_>>(),
            "scene_setup_ms":self.startup_ms, "landmarks":self.landmarks.len(),
            "visible_landmarks": self.landmarks.iter().filter_map(|(name, &index)| {
                self.batches.iter().any(|(id,_)| *id == self.fixed[index].asset.id).then_some(name)
            }).collect::<Vec<_>>(),
        })
    }

    pub(crate) fn outside_landmark_districts(&self, point: Geo) -> bool {
        // The supplied composites can include a building away from their named
        // centre. Use the widest street catchment in Plan::streets around
        // every placed anchor, including census composites and bridge groups.
        let up = radial(point);
        let reach = (3650. * 1.85 / EARTH).powi(2);
        self.landmarks.values().all(|&index| self.fixed[index].up.distance_squared(up) > reach)
    }

    // Match the opening scene's projection and page suppression. Records
    // without a resident model retain the regular marker.
    pub(crate) fn landmark_bounds(
        &self, camera: &Camera, size: [u32; 2], covered: impl Fn(Geo) -> bool,
        mut roofs: Option<&mut Vec<[f32; 4]>>,
    ) -> Vec<crate::ui::LandmarkBounds> {
        let view = View::new(camera, size);
        let mut result = Vec::new();
        for (name, &index) in &self.landmarks {
            let pose = self.fixed[index];
            if pose.pigment == SITE_PIGMENT && !placement::bridge(name) && camera.mpp<=65. {
                if let Some((point,area,matrix)) = view.caption_bounds(pose, &covered) {
                    // These composites and their catalogue entries use
                    // different origins. Keep both coordinates intact.
                    let id = match name.as_str() {
                        "london_westminster" => Some(WESTMINSTER_CLOCK),
                        "beijing_forbidden_city" => Some(FORBIDDEN_CITY),
                        "spb_winter_palace" => Some(WINTER_PALACE),
                        _ => None,
                    };
                    let tips = self.landmark_outlines.get(&pose.asset.id).and_then(|points| {
                        let viewport = size.map(|n| n as f32);
                        crate::ui::LandmarkTips::projected(
                            points.iter().map(|&p| matrix.screen(p,viewport)), area, view.sin as f32,
                        )
                    });
                    result.push(crate::ui::LandmarkBounds::Resident(point,area,id,tips));
                }
            } else if let Some(roofs) = roofs.as_mut() {
                // Visible bridge groups, census monuments and distant roofs
                // clear lettering without adding a caption or a hit target.
                if let Some((_, area, _)) = view.caption_bounds(pose, &covered) { roofs.push(area); }
            }
        }
        result
    }

    pub(crate) fn site_bounds(
        &self, camera: &Camera, size: [u32; 2], covered: impl Fn(Geo) -> bool,
    ) -> Vec<SiteBounds> {
        let view = View::new(camera, size);
        let [w,h] = size.map(|n| n as f32);
        self.site_indices.iter().filter_map(|&i| {
            let pose = self.fixed[i];
            let (_,area @ [x,y,a,b],matrix) = view.caption_bounds(pose, &covered)?;
            if x < 0. || y < 0. || x+a > w || y+b > h { return None; }
            let kind = SiteKind::from_finish(self.finishes[i])?;
            // Share the actual chimney cap or the installed jib endpoint.
            // Missing fittings retain the original corner leader.
            let tip = match kind {
                SiteKind::Steel => self.stacks.get(&pose.asset.id),
                SiteKind::Port | SiteKind::Wharf => self.site_details.as_ref()
                    .and_then(|details| details.jib_tips.get(&pose.asset.id)),
                _ => None,
            }.map(|&local| matrix.screen(local,[w,h]))
                .filter(|&[u,v]| u>=x && u<=x+a && v>=y && v<=y+b);
            // Only a public coal site owns this leader. The salt works
            // can share its mesh without acquiring a coal caption.
            let sheaves = if matches!(kind, SiteKind::Coal) {
                self.site_details.as_ref().and_then(|details| details.sheaves)
                    .filter(|(id,_)| *id==pose.asset.id)
                    .map(|(_,points)| points.map(|p| matrix.screen(p,[w,h])))
                    .filter(|points| points.iter().all(|&[u,v]| u>=x && u<=x+a && v>=y && v<=y+b))
            } else { None };
            Some(SiteBounds { kind, area, tip, sheaves })
        }).collect()
    }

    pub(crate) fn visible(&self) -> bool {
        !self.rows.is_empty() || self.forest.visible() || self.great_walls.visible()
    }

    // Keep the lighting handoff stable when the last house leaves the viewport.
    pub(crate) fn residential_active(&self) -> bool {
        self.residential_active
    }

    pub(crate) fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        camera: &Camera,
        size: [u32; 2],
        mode: crate::ui::Mode,
        resident: bool,
        active: Option<&TransportNetwork>,
        cargo: &mut [crate::freight_overlay::Marker],
        water: impl Fn(Geo) -> Option<bool>,
        phase: f64,
        paused: bool,
        motion: &mut traffic::Motion,
        activity: Option<(&wwo_map_lab::formal_bootstrap::InitialWorld, bool)>,
        covered: impl Fn(Geo) -> bool,
    ) {
        let clock = self.clock.update(phase, paused);
        // At normal speed a 15-minute game step is presented in 250 ms.
        // The water and plume phase must not determine service positions.
        let service_seconds = motion.minute / 60.;
        motion.visible = false;
        self.rows.clear();
        self.smoke_range = 0..0;
        self.batches.clear();
        let view = View::new(camera, size);
        self.great_walls.prepare(queue, &view, resident && mode.landmarks());
        if !resident || camera.mpp >= placement::MAX_MPP {
            self.residential_active = false;
            self.traffic.clear(service_seconds);
            return;
        }
        self.residential_active = true;
        let buckets = &mut self.buckets;
        let mut stage = |pose: Pose, fixed_id: Option<usize>, projected: Option<Matrix>| -> bool {
            let stationary = fixed_id.is_some();
            if let Some(mut matrix) = projected.or_else(|| view.matrix(pose)) {
                if !stationary && !traffic::liner_matrix(pose, &mut matrix, view.mpp, &water) {
                    return false;
                }
                if !stationary { motion.visible = true; }
                if stationary
                    && pose.pigment != BRIDGE
                    && covered(camera::geographic(pose.up.to_array()))
                {
                    return false;
                }
                let finish = fixed_id.map_or(0., |i| self.finishes[i]);
                let load = match (fixed_id, activity) {
                    (Some(i), Some((world, observer))) if (1. ..=4.).contains(&finish) || finish == worksites::HALITE => {
                        let Some(load) = self.worksites.activity(i, world, observer) else { return false };
                        load
                    }
                    _ if finish == worksites::HALITE => return false,
                    _ => 0.,
                };
                if camera.mpp < 2500. / camera::SCALE_TARGET_PIXELS && (!stationary || load > 0.) {
                    if let Some(&cap) = self.stacks.get(&pose.asset.id) {
                        let mut source = matrix;
                        if stationary { source.0[1][3] *= 0.38 + 0.62 * load; }
                        plume(&mut self.smoke, &source, cap, clock, &view, !stationary);
                    }
                }
                let batch = buckets.get_mut(&pose.asset.id).unwrap();
                let project = |mut row: Matrix, parcel: f32| {
                    if let Some(index) = fixed_id {
                        // The negative range -1..-4 belongs to forest variants.
                        row.0[0][3] = -16. - index as f32;
                        row.0[2][3] = finish;
                        // Ordinary street rows have no worksite finish or
                        // activity. Their swatch stays in the fixed profile.
                        row.0[3][3] = if finish == 0. { parcel } else { load };
                    } else if pose.pigment == LOCOMOTIVE {
                        // Cargo markers and single-kit services share unit_steam_train.
                        // Keep its transform flag until projection has finished.
                        row.0[3][3] = 3.;
                    }
                    batch.push(row);
                };
                frontages::draw(pose, matrix, project);
                return true;
            }
            false
        };
        let mut start = 0;
        if !mode.landmarks() {
            for &index in &self.heritage {
                for i in start..index { stage(self.fixed[i], Some(i), None); }
                start = index + 1;
            }
        }
        for i in start..self.fixed.len() { stage(self.fixed[i], Some(i), None); }
        let near_cargo = match mode {
            crate::ui::Mode::Economic => camera.mpp <= consignments::HANDOFF,
            crate::ui::Mode::Political => camera.mpp < consignments::POLITICAL_MAX,
            _ => false,
        };
        if near_cargo {
            self.fleet.project(cargo,&view,&water,|pose,matrix|stage(pose,None,matrix));
        }
        if let Some(network) = active.filter(|_| mode == crate::ui::Mode::Political && camera.mpp < traffic::MAX_MPP) {
            self.traffic.visit_services(
                service_seconds,
                &live_traffic::LiveTraffic::scheduled(network),
                true,
                |pose| { stage(pose, None, None); },
            );
        } else if mode == crate::ui::Mode::Political && camera.mpp < traffic::MAX_MPP {
            self.traffic.visit_published(service_seconds, |pose| { stage(pose, None, None); });
        } else {
            self.traffic.clear(service_seconds);
        }
        for (&id, part) in &mut self.buckets {
            if part.is_empty() {
                continue;
            }
            let start = self.rows.len() as u32;
            self.rows.append(part);
            self.batches.push((id, start..self.rows.len() as u32));
        }
        self.city_walls.stage(&view, &mut self.rows);
        let start = self.rows.len() as u32;
        self.rows.append(&mut self.smoke);
        self.smoke_range = start..self.rows.len() as u32;
        let mut first = self.rows.len();
        let mut end = 0;
        for (i, row) in self.rows.iter().enumerate() {
            let [x, y, z, origin] = row.0;
            debug_assert_eq!(y[0], 0.);
            let packed = [x[0],x[1],x[2],x[3],y[1],y[2],y[3],z[0],z[1],z[2],z[3],
                origin[0],origin[1],origin[2],origin[3]];
            if self.uploaded.get(i) == Some(&packed) { continue; }
            if self.uploaded.len() == i { self.uploaded.push(packed); }
            else { self.uploaded[i] = packed; }
            first = first.min(i);
            end = i+1;
        }
        if first < end {
            queue.write_buffer(&self.buffer, (first * size_of::<Upright>()) as u64,
                bytemuck::cast_slice(&self.uploaded[first..end]));
        }
    }

    pub(crate) fn warm_draw(&mut self, queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'_>,
                           grid: &wgpu::BindGroup, meshes: &ColdMeshes, scratch: &wgpu::Buffer) {
        pass.set_bind_group(0, grid, &[]);
        self.great_walls.warm_draw(pass, scratch);
        // Focus a real opening city instance in the small offscreen target.
        // Reuse the actual vertex/index arena, instance table and projection stream.
        let Some((i, pose)) = self.fixed.iter().enumerate().find(|(_,p)|p.asset.architecture) else { return; };
        let mesh = meshes.mesh(pose.asset.id).expect("resident city geometry");
        let scale = (0.65 / pose.asset.extent().max_element().max(1.)) as f32;
        let row: Upright = [scale,0.,0.,-16.-i as f32,scale*0.5,-scale*0.2,1.,
            0.,scale,scale*0.1,0.,0.,0.,0.5,0.];
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&row));
        self.uploaded.clear();
        pass.set_bind_group(1, &self.profiles, &[]);
        pass.set_pipeline(&self.shadow);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, 0..1);
        pass.set_vertex_buffer(0, mesh.vertices.slice(mesh.vertex_range.clone()));
        pass.set_vertex_buffer(1, self.buffer.slice(..));
        pass.set_index_buffer(mesh.indices.slice(mesh.index_range.clone()), ColdMeshes::INDEX_FORMAT);
        for pipeline in [&self.opaque, &self.wake] {
            pass.set_pipeline(pipeline);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    pub(crate) fn capture_names(&self) -> Vec<&str> {
        self.batches
            .iter()
            .filter_map(|(id, _)| self.supercities.get(id).map(String::as_str))
            .collect()
    }

    pub(crate) fn profile_layout(&self) -> wgpu::BindGroupLayout {
        self.opaque.get_bind_group_layout(1)
    }

    pub(crate) fn draw_visible_instances(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        grid: &wgpu::BindGroup,
        meshes: &ColdMeshes,
        query: bool,
        marked: Option<(&wgpu::RenderPipeline, &wgpu::BindGroup)>,
    ) {
        pass.set_bind_group(0,grid,&[]);
        pass.set_bind_group(1,&self.profiles,&[]);
        self.forest.draw(pass, meshes, &self.shadow, &self.opaque, marked);
        self.great_walls.draw(pass);
        if self.rows.is_empty() {
            return;
        }
        pass.set_pipeline(&self.shadow);
        pass.set_bind_group(1,&self.profiles,&[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        self.city_walls.shadows(pass);
        for (id, range) in &self.batches {
            if !meshes.is_vehicle(*id) {
                pass.draw(0..6, range.clone());
            }
        }
        pass.set_vertex_buffer(1, self.buffer.slice(..));
        let mut slot = 0;
        // Draw the exact sites last among opaque buildings, so capture
        // queries test the same depth buffer as the screenshot.
        for (blended, sites, pipeline) in [
            (false, false, &self.opaque),
            (false, true, &self.opaque),
            (true, false, &self.wake),
        ] {
            pass.set_pipeline(pipeline);
            if sites {
                self.city_walls.draw(pass);
            }
            for (id, range) in &self.batches {
                let mesh = meshes.mesh(*id).expect("resident opening asset");
                if mesh.alpha_blend != blended || self.supercities.contains_key(id) != sites {
                    continue;
                }
                pass.set_vertex_buffer(0, mesh.vertices.slice(mesh.vertex_range.clone()));
                pass.set_index_buffer(mesh.indices.slice(mesh.index_range.clone()), ColdMeshes::INDEX_FORMAT);
                if query && sites {
                    pass.begin_occlusion_query(slot);
                }
                pass.draw_indexed(0..mesh.index_count, 0, range.clone());
                if query && sites {
                    pass.end_occlusion_query();
                    slot += 1;
                }
                // Fittings share the parent's culling, depth and fade but
                // cannot make a hidden landmark pass its visibility query.
                if !blended {
                    if let Some(details) = &self.site_details {
                        details.draw(pass, *id, range.clone());
                    }
                }
            }
        }
        if !self.smoke_range.is_empty() {
            pass.set_pipeline(&self.shadow);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..6, self.smoke_range.clone());
        }
    }
}
