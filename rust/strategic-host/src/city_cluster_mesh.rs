//! Small, reusable 1900 city silhouettes, independent of the live page renderer.
//! Coordinates are metres in the same east/up/south frame as ModelPose.
//! These are representative blocks, not reconstructed parcels or a population ledger.

use crate::landmarks::{FootprintModel, ModelMesh, ModelVertex};
use bytemuck::NoUninit;

mod geometry;
pub use geometry::mesh;

pub const SHADER: &str = include_str!("city_cluster_mesh.wgsl");
const MAX_HOMES: usize = 192;
const MAX_WORKS: usize = 24;
const MAX_WHARVES: usize = 8;
pub const MAX_INSTANCES: usize = MAX_HOMES + MAX_WORKS + MAX_WHARVES + 1;

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, NoUninit)]
pub enum Kind {
    Civic,
    House,
    Works,
    Wharf,
}

/// Plain bytes, including the mesh selector. Group consecutive records by
/// kind for instancing; keep the f64 anchor outside the GPU buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, NoUninit)]
pub struct Instance {
    pub kind: Kind,
    pub east_south_m: [f32; 2],
    pub heading_deg: f32,
    pub scale: [f32; 3],
}

#[derive(Clone, Copy)]
pub struct City {
    pub lon_lat: [f64; 2],
    pub population: u64,
    pub factories: u32,
    pub port: bool,
}

// Stateless, fixed-width lot hashes. Adding industry cannot reroll a street.
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

impl City {
    /// Optional heading rotates local +Z towards the measured waterfront
    /// (0 = south, 90 = east). A port flag alone gives a schematic harbour;
    /// only the caller with shoreline data can orient and fit it to land.
    pub fn layout(self, waterfront_deg: Option<f32>) -> Option<Vec<Instance>> {
        let [lon, lat] = self.lon_lat;
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
            return None;
        }
        let lon = if lat.abs() == 90. {
            0.
        } else if lon == 180. {
            -180.
        } else {
            lon
        };
        let key = |deg: f64| ((deg + 180.) * 1_000_000.).round() as u64;
        let seed = mix((key(lon) << 32) | key(lat));
        let heading = waterfront_deg
            .unwrap_or((seed % 360) as f32)
            .rem_euclid(360.);
        if !heading.is_finite() {
            return None;
        }
        let (sin, cos) = heading.to_radians().sin_cos();

        // Sublinear visual budgets. A hamlet still has one roof; a million
        // residents never produce a million transforms. No invented factories.
        let homes = self.population.div_ceil(50).isqrt().min(MAX_HOMES as u64) as usize;
        let civic = self.population >= 25_000;
        let works = self.factories.isqrt().min(MAX_WORKS as u32) as usize;
        let wharves = if self.port {
            (1 + self.population / 150_000).min(MAX_WHARVES as u64) as usize
        } else {
            0
        };
        let mut rows = Vec::with_capacity(homes + civic as usize + works + wharves);
        let mut place = |kind: Kind, lot: usize, x: f32, z: f32| {
            let hash = mix(seed ^ ((kind as u64) << 48) ^ lot as u64);
            let jitter = |shift: u32| ((hash >> shift) & 31) as f32 / 15.5 - 1.;
            let (x, z, angle, scale) = match kind {
                Kind::Civic => (x, z, 0., [1.; 3]),
                Kind::Wharf => (x, z, 0., [1., 1. + jitter(8) * 0.10, 1.]),
                Kind::House | Kind::Works => (
                    x + jitter(0) * 1.5,
                    z + jitter(5) * 1.5,
                    if hash & 1024 == 0 { 0. } else { 180. },
                    [
                        1. + jitter(11) * 0.08,
                        1. + jitter(16) * 0.23,
                        1. + jitter(21) * 0.08,
                    ],
                ),
            };
            rows.push(Instance {
                kind,
                east_south_m: [x * cos + z * sin, z * cos - x * sin],
                heading_deg: (heading + angle).rem_euclid(360.),
                scale,
            });
        };

        // Populate concentric blocks in alternating quadrants. Leave a
        // broader avenue every third parcel, and a civic square at the core.
        if civic {
            place(Kind::Civic, 0, 0., 0.);
        }
        let street = |i: i32, pitch: i32| (i * pitch + (i / 3) * 9) as f32;
        let mut ring = 0;
        let mut count = 0;
        if homes > 0 && !civic {
            place(Kind::House, 0, 0., 0.);
            count += 1;
        }
        'core: while count < homes {
            ring += 1;
            for t in -ring..ring {
                for (x, z) in [(ring, t), (-ring, -t), (-t, ring), (t, -ring)] {
                    place(Kind::House, count, street(x, 36), street(z, 26));
                    count += 1;
                    if count == homes {
                        break 'core;
                    }
                }
            }
        }

        // Parallel mill streets flank the residential core. Quays line the
        // outer edge beyond both districts, with their piers facing outward.
        let columns = works.div_ceil(6).max(1);
        let depth = works.div_ceil(columns);
        let half_depth = depth.saturating_sub(1) as f32 * 21.;
        for i in 0..works {
            let x = street(ring, 36) + 53. + (i % columns) as f32 * 60.;
            let z = (i / columns) as f32 * 42. - half_depth;
            place(Kind::Works, i, x, z);
        }
        for i in 0..wharves {
            let x = (i as f32 - (wharves - 1) as f32 * 0.5) * 54.;
            place(Kind::Wharf, i, x, street(ring, 26).max(half_depth) + 47.);
        }
        Some(rows)
    }
}

/// Use the existing 40-byte city instance ABI, with the kind supplied by the
/// indexed mesh of each draw. Site fitting may reject a lot (water, protected
/// places) or return its foundation elevation; no terrain queries here.
pub fn instance_bytes(
    batch: &[Instance],
    mut foundation: impl FnMut(&Instance) -> Option<f32>,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(batch.len() * size_of::<FootprintModel>());
    for row in batch {
        if let Some(y) = foundation(row).filter(|height| height.is_finite()) {
            let model = FootprintModel::new(
                row.east_south_m.map(f64::from),
                row.heading_deg.into(),
                row.scale.map(f64::from),
                y,
            );
            bytes.extend_from_slice(bytemuck::bytes_of(&model));
        }
    }
    bytes
}

/// Slot 0: ModelMesh, Uint32 indices. Slot 1: one instance_bytes batch.
/// The only uniform is the column-major clip_from_city matrix at (0,0).
pub fn buffer_layouts() -> [wgpu::VertexBufferLayout<'static>; 2] {
    const VERTEX: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x4];
    const INSTANCE: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x3,5=>Float32x3];
    [
        wgpu::VertexBufferLayout {
            array_stride: size_of::<ModelVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX,
        },
        wgpu::VertexBufferLayout {
            array_stride: size_of::<FootprintModel>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &INSTANCE,
        },
    ]
}

#[cfg(test)]
mod tests;
