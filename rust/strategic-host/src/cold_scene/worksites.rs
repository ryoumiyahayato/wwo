//! Read-only activity and fittings for already placed models. The catalogue
//! anchor is recorded before the dry-ground correction used by placement.
use super::{Catalog, Geo, GpuMeshId, PackVertex};
use glam::{Vec3, vec3};
use std::{collections::BTreeMap, ops::Range};
use wgpu::util::DeviceExt;
use wwo_map_lab::{
    formal_bootstrap::InitialWorld,
    resource_geography::{Resource, ResourceType},
    resource_layers::contract::{MineralSiteStatus, ViewerScope},
};

pub(super) const HALITE: f32 = 16.;

pub(super) fn working_year(r: &Resource, year: i32) -> bool {
    (r.valid_from..r.valid_to).contains(&year)
        && r.discovered_on.is_none_or(|y| y <= year)
        && r.first_production_year.is_none_or(|y| y <= year)
        && r.last_production_year.is_none_or(|y| y >= year)
}

pub(super) enum Site {
    Mill(&'static str),
    Mine { id: String, anchor: Geo },
    Halite(&'static Resource),
}

// The original world-kit stays resident. Reinforce its subpixel members
// once per installed type, never per plot, without altering asset bounds
// or the chimney cap selected at catalogue intake.
pub(super) struct Details {
    buffer: wgpu::Buffer,
    ranges: BTreeMap<GpuMeshId, Range<u32>>,
    pub(super) jib_tips: BTreeMap<GpuMeshId, [f32; 3]>,
    pub(super) sheaves: Option<(GpuMeshId, [[f32; 3]; 2])>,
}

impl Details {
    pub(super) fn upload(
        device: &wgpu::Device, catalog: &Catalog, installed: &BTreeMap<&str, usize>,
        landings: &[super::placement::Landing],
    ) -> Option<Self> {
        let mut vertices = Vec::new();
        let mut ranges = BTreeMap::new();
        let mut jib_tips = BTreeMap::new();
        let mut sheaves = None;
        for (&name, &count) in installed {
            if count == 0 { continue; }
            let (asset, _) = &catalog.0[name];
            // world_kit_v1/source/models.py centres each kit in XZ after
            // assembly. Register to one known outer edge on each axis.
            let [left, _, back] = asset.bounds.min;
            let front = asset.bounds.max[2];
            let start = vertices.len() as u32;
            let mut kit = Fittings { vertices: &mut vertices, shift: Vec3::ZERO };
            match name {
                "site_coal_mine" => {
                    kit.shift = vec3(left + 3.955, 0., back + 2.55);
                    sheaves = Some((asset.id, kit.headframe()));
                }
                "site_oil_derrick" => {
                    kit.shift = vec3(left + 2.88, 0., front - 2.70);
                    kit.derrick();
                }
                "site_heavy_mill" => {
                    kit.shift = vec3(left + 3.432, 0., front - 3.025);
                    kit.mill();
                }
                "site_sea_port" => {
                    kit.shift = vec3(left + 3.665, 0., front - 3.91);
                    jib_tips.insert(asset.id, kit.seaport().to_array());
                }
                "site_river_wharf" => {
                    kit.shift = vec3(left + 2.91, 0., front - 3.28);
                    jib_tips.insert(asset.id, kit.wharf().to_array());
                }
                _ => continue,
            }
            ranges.insert(asset.id, start..vertices.len() as u32);
        }
        // Both ends of a bridge are emitted together, in its own mesh space.
        for landing in landings {
            let start = vertices.len() as u32;
            let mut kit = Fittings { vertices: &mut vertices, shift: Vec3::ZERO };
            let [x, end] = landing.x;
            let [bottom, top] = landing.y;
            let [mut left, mut right] = landing.z;
            if end < x { std::mem::swap(&mut left, &mut right); }
            let a = vec3(x,top,left);
            let b = vec3(x,top,right);
            let c = vec3(end,0.,right);
            let d = vec3(end,0.,left);
            let t = Vec3::Y * (top-bottom);
            kit.face(a,b,c,d,landing.color);
            kit.face(d-t,c-t,b-t,a-t,landing.color);
            kit.face(a,d,d-t,a-t,landing.color);
            kit.face(c,b,b-t,c-t,landing.color);
            let stop = vertices.len() as u32;
            ranges.entry(landing.id).or_insert(start..stop).end = stop;
        }
        if vertices.is_empty() { return None; }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Opening worksite fittings"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Some(Self { buffer, ranges, jib_tips, sheaves })
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, id: GpuMeshId, rows: Range<u32>) {
        if let Some(vertices) = self.ranges.get(&id) {
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(vertices.clone(), rows);
        }
    }
}

// Linear COLOR_0 values for the existing facility_surface materials.
type Paint = [u8; 4];
const IRON: Paint = [7, 10, 13, 255];
const STEEL: Paint = [34, 44, 51, 255];
const ZINC: Paint = [91, 111, 122, 255];
const OCHRE: Paint = [88, 47, 14, 255];
const LIGHT_OCHRE: Paint = [144, 84, 24, 255];
const WOOD: Paint = [41, 21, 10, 255];
const BRICK: Paint = [57, 19, 12, 255];
const COAL: Paint = [2, 3, 4, 255];

struct Fittings<'a> {
    vertices: &'a mut Vec<PackVertex>,
    shift: Vec3,
}

impl Fittings<'_> {
    fn face(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: Paint) {
        let normal = (b - a).cross(c - a).normalize().to_array();
        let shift = self.shift;
        self.vertices.extend([a, b, c, a, c, d].map(|p| PackVertex {
            position: (p + shift).to_array(), normal, color,
        }));
    }

    fn beam(&mut self, a: Vec3, b: Vec3, width: f32, color: Paint) {
        let axis = (b - a).normalize();
        let side = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
        let u = axis.cross(side).normalize() * (0.5 * width);
        let v = axis.cross(u);
        let corners = [-u - v, u - v, u + v, v - u];
        for i in 0..4 {
            let (p, q) = (corners[i], corners[(i + 1) % 4]);
            self.face(a + p, a + q, b + q, b + p, color);
        }
        let [p, q, r, s] = corners;
        self.face(a + s, a + r, a + q, a + p, color);
        self.face(b + p, b + q, b + r, b + s, color);
    }

    // Two exposed rings of a faceted pile, mantle or collar. Let the
    // original foot and cap close the profile where it meets the mesh.
    fn mantle(&mut self, at: Vec3, base: (f32, f32, f32), top: (f32, f32, f32), color: Paint) {
        let point = |j: usize, (y, rx, rz): (f32, f32, f32)| {
            let (s, c) = (j as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
            at + vec3(rx * c, y, rz * s)
        };
        for j in 0..6 {
            self.face(point(j, base), point(j, top), point(j + 1, top), point(j + 1, base), color);
        }
    }

    fn headframe(&mut self) -> [[f32; 3]; 2] {
        // Keep the sight line through both YZ sheaves. The old spokes
        // and axle stay visible through the open centre.
        for x in [-0.37, 1.27] {
            for s in [-1., 1.] {
                self.beam(vec3(x, 1.06, -1. + 0.88 * s), vec3(x, 4.49, -1. + 0.23 * s), 0.54, IRON);
            }
        }
        let mut tops = [[0.; 3]; 2];
        for (i, x) in [-0.35, 1.25].into_iter().enumerate() {
            let rim = |j: usize, dx: f32, r: f32| {
                let (s, c) = (j as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                vec3(x + dx, 5.045 + c * r, -1. + s * r)
            };
            for j in 0..8 {
                let edge = |dx, r| [rim(j, dx, r), rim(j + 1, dx, r)];
                let [a, b] = edge(-0.34, 0.85);
                let [c, d] = edge(0.34, 0.85);
                // Top of the outer rim of each wheel, in the same
                // centred coordinates as the emitted steel faces.
                if j == 0 {
                    tops[i] = (self.shift + if i == 0 { a } else { c }).to_array();
                }
                let [e, f] = edge(-0.34, 0.50);
                let [g, h] = edge(0.34, 0.50);
                // In three-quarter view the outer disc reads as a ring.
                // Keep the edge of the groove steel and the throat dark.
                self.face(a, b, d, c, ZINC);
                self.face(a, e, f, b, LIGHT_OCHRE);
                self.face(c, d, h, g, LIGHT_OCHRE);
                self.face(e, g, h, f, IRON);
            }
        }
        for (x, z, r, h) in [(-0.76, 2.46, 1.33, 1.37), (1.94, 1.48, 1.21, 1.11)] {
            let at = vec3(x, 0., z);
            let ring = |y: f32, k: f32| (y * h, k * r, k * r);
            self.mantle(at, ring(0.2, 0.84), ring(0.73, 0.69), COAL);
            self.mantle(at, ring(0.73, 0.69), ring(0.97, 0.03), IRON);
        }
        tops
    }

    fn derrick(&mut self) {
        let tower = vec3(-1.25, 0., -0.45);
        for s in [-1., 1.] {
            for t in [-1., 1.] {
                self.beam(tower + vec3(1.38 * s, 0.25, 1.38 * t),
                    tower + vec3(0.33 * s, 6.68, 0.33 * t), 0.35, WOOD);
            }
        }
        for (y, r) in [(2.46, 1.02), (4.58, 0.68)] {
            for s in [-1., 1.] {
                self.beam(tower + vec3(-r, y, r * s), tower + vec3(r, y, r * s), 0.28, OCHRE);
                self.beam(tower + vec3(r * s, y, -r), tower + vec3(r * s, y, r), 0.28, OCHRE);
            }
        }
    }

    fn mill(&mut self) {
        // Two pitches and a narrow ridge on each existing roof monitor.
        // The underside is buried in the shed.
        let run = vec3(0., 0., 3.73);
        for x in [-2.49, -0.60, 1.29] {
            let a = vec3(x - 0.78, 2.80, -1.18);
            let b = vec3(x - 0.23, 3.59, -1.18);
            let c = vec3(x + 0.23, 3.59, -1.18);
            let d = vec3(x + 0.78, 2.80, -1.18);
            self.face(a, a + run, b + run, b, STEEL);
            self.face(b, b + run, c + run, c, ZINC);
            self.face(c, c + run, d + run, d, IRON);
            self.face(a, b, c, d, BRICK);
            self.face(d + run, c + run, b + run, a + run, BRICK);
        }
        // Leave daylight between the two collars. Retain each cap's
        // centre, the original rear course and the full brick shaft.
        for (x, h) in [(-1.85, 5.86), (0.1, 6.67)] {
            let at = vec3(x, 0., -2.73);
            let shoulder = (h - 1.05, 0.59, 0.59);
            let collar = (h - 0.48, 0.65, 0.61);
            self.mantle(at, (1.4, 0.57, 0.44), shoulder, BRICK);
            self.mantle(at, shoulder, collar, OCHRE);
            self.mantle(at, collar, (h - 0.12, 0.37, 0.37), IRON);
        }
    }

    fn seaport(&mut self) -> Vec3 {
        // A paired jib on the existing 76 degree slewing platform.
        // Keep its tip inside the outboard limit of the original hook.
        let boom = |x: f32, y: f32, z: f32| vec3(1.05 + 0.24192 * x + 0.97030 * z, 2.71 + y,
            0.83 - 0.97030 * x + 0.24192 * z);
        let end = |s: f32| boom(s * 0.13, 2.58, 3.19);
        for s in [-1., 1.] {
            let tip = end(s);
            self.beam(boom(s * 0.54, 0.44, 0.29), tip, 0.49, LIGHT_OCHRE);
            self.beam(boom(s * 0.54, 1.45, -0.92), tip, 0.29, IRON);
            for t in [-1., 1.] {
                self.beam(vec3(1.05 + s * 0.94, 1., 0.83 + t * 0.86),
                    vec3(1.05 + s * 0.59, 2.56, 0.83 + t * 0.6), 0.50, STEEL);
            }
        }
        self.shift + end(1.)
    }

    fn wharf(&mut self) -> Vec3 {
        let tip = vec3(3.42, 3.40, 0.39);
        self.beam(vec3(1.08, 0.71, -0.41), vec3(1.08, 3.59, -0.41), 0.56, WOOD);
        self.beam(vec3(1.08, 2.55, -0.4), tip, 0.46, LIGHT_OCHRE);
        self.beam(vec3(1.08, 3.51, -0.4), tip, 0.20, IRON);
        self.beam(vec3(3.42, 1.44, 0.39), tip, 0.24, IRON);
        self.shift + tip
    }
}

// Static material choices share the existing instance stream. Keep the
// explicitly located mill separate from industrial district architecture.
pub(super) fn materials(catalog: &Catalog) -> BTreeMap<GpuMeshId, f32> {
    catalog.0.iter().filter_map(|(&name, (asset, _))| {
        let finish = match name {
            "site_heavy_mill" => 1.,
            "site_coal_mine" => 2.,
            "site_oil_derrick" => 3.,
            "site_iron_quarry" => 4.,
            // Only 1..=4 participate in activity. These static finishes
            // are keyed by the actual mesh already chosen by placement.
            "site_sea_port" => 5.,
            "grain_elevator_1900" => 6.,
            "railhead_1900" => 7.,
            _ if name.ends_with("_railway_station") => 7.,
            "site_river_wharf" => 8.,
            "plantation_estate_1900" => 9.,
            "timber_sawmill_1900" => 10.,
            "village_east_asia" => 11.,
            "village_med_ottoman" => 12.,
            "village_west_europe" => 13.,
            "village_industrial_farm" => 14.,
            // Non-metropolitan landmarks carry no district swatch.
            // This static finish has no worksite activity or site label.
            "kyoto" => 15.,
            _ if super::placement::LANDMARKS.iter().any(|&(_, key)| key == name) => 15.,
            _ => return None,
        };
        Some((asset.id, finish))
    }).collect()
}

#[derive(Default)]
pub(super) struct Worksites {
    pub(super) plots: BTreeMap<usize, Site>,
    // Only publicly discovered mineral sites are cached. Mill permissions
    // may change without advancing the clock and are checked on every draw.
    minute: Option<(usize, i64)>,
    working: BTreeMap<String, Vec<(Geo, f32)>>,
    active_salt: Vec<(String, Geo)>,
}

impl Worksites {
    // None suppresses a conditional model. Some(0) draws it without heat
    // or a plume, including a publicly active shaft on the opening day.
    pub(super) fn activity(&mut self, index: usize, world: &InitialWorld, observer: bool) -> Option<f32> {
        let Some(site) = self.plots.get(&index) else { return Some(0.); };
        let clock = world.clock();
        let day = clock.current_day();
        if let Site::Halite(r) = site {
            let year = i32::try_from(clock.current_date().year).ok()?;
            if !working_year(r, year) { return None; }
        } else if day <= 0 || world.macro_economy().last_settlement_hour() != day * 24 {
            return Some(0.);
        }
        let key = (std::ptr::from_ref(world) as usize, clock.snapshot().total_minutes);
        if !matches!(site, Site::Mill(_)) && self.minute != Some(key) {
            self.working.clear();
            self.active_salt.clear();
            for row in world.mineral_site_live_states(&ViewerScope::Public) {
                if !row.discovered || !matches!(row.status, MineralSiteStatus::Active) { continue; }
                if Some(row.commodity_id.as_str()) == ResourceType::Salt.commodity_id() {
                    if row.working_capacity_milli > 0 && row.daily_limit_milli > 0 {
                        self.active_salt.push((row.resource_id, row.anchor));
                    }
                } else if row.last_extraction_day == Some(day)
                    && row.extraction_today_milli.is_some_and(|amount| amount > 0)
                {
                    self.working.entry(row.resource_id).or_default().push((
                        row.anchor, (row.extraction_rate_bp as f32 / 10_000.).min(1.),
                    ));
                }
            }
            self.minute = Some(key);
        }
        // Calibrated district centres sometimes retain the directory
        // id but have a different anchor. They cannot light this plot.
        match site {
            Site::Halite(r) => self.active_salt.iter()
                .any(|(id, p)| id == &r.resource_id && *p == r.geometry.anchor()).then_some(0.),
            Site::Mine { id, anchor } => Some(self.working.get(id).and_then(|sites| sites.iter()
                .find(|(p, _)| p == anchor).map(|(_, load)| *load)).unwrap_or(0.)),
            Site::Mill(firm) => Some(world.visible_mill_workload(firm, observer).unwrap_or(0.)),
        }
    }
}
