//! Deterministic non-economic steam freighters and separate translucent wakes.
#![allow(dead_code)]

use crate::{
    camera,
    transport_ribbons::{Chart, HeightSample, Path},
};
use bytemuck::{Pod, Zeroable};

pub const MAX_SHIPS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MotionClock {
    millis: u64,
}

impl MotionClock {
    pub const fn at(millis: u64) -> Self {
        Self { millis }
    }

    /// Supply elapsed simulated *visual* time, not a wall-clock timestamp.
    /// Save this clock with a replay checkpoint if exact visual replay is needed.
    pub fn advance(&mut self, elapsed_ms: u64, paused: bool) {
        if !paused {
            self.millis = self.millis.saturating_add(elapsed_ms);
        }
    }
}

pub fn opacity(mpp: f64) -> f64 {
    if !mpp.is_finite() || mpp <= 0. {
        return 0.;
    }
    1. - camera::smooth(94., 245., mpp)
}

fn hash(id: &str) -> u64 {
    id.bytes().fold(0xcbf29ce484222325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

/// ECEF directions plus chart-local position. Each axis carries its own
/// model dimension, as the mesh's X/Y/Z basis is across/up/forward.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Instance {
    pub position_alpha: [f32; 4],
    pub right_width: [f32; 4],
    pub up_height: [f32; 4],
    pub forward_length: [f32; 4],
}

pub(crate) fn place(
    id: &str,
    path: &Path,
    chart: Chart,
    clock: MotionClock,
    water_height: &impl Fn([f64; 2]) -> HeightSample,
) -> Option<Instance> {
    let seed = hash(id);
    let fraction = ((seed >> 32) as f64) / 4294967296.;
    let speed = 5.5 + (seed as u16) as f64 / 65535. * 2.;
    let phase = (path.metres * 2. * fraction + clock.millis as f64 * 0.001 * speed)
        .rem_euclid(path.metres * 2.);
    let outgoing = phase < path.metres;
    let distance = if outgoing {
        phase
    } else {
        2. * path.metres - phase
    };
    let (point, arc_heading) = path.sample(distance);
    let size = (chart.mpp * 2.25).clamp(63., 230.);
    if !chart.intersects(point, size * 2.) {
        return None;
    }
    let z = water_height(camera::geographic(point.to_array())).filter(|v| v.is_finite())?;
    let edge = distance.min(path.metres - distance);
    let alpha = opacity(chart.mpp) * camera::smooth(0., 2. * size, edge);
    if alpha <= 0. {
        return None;
    }

    // A route waypoint need not be straight. Smooth heading over a short
    // nautical distance without moving the ship off its exact route sample.
    let d = path.sample(distance + size * 0.25).0 - path.sample(distance - size * 0.25).0;
    let mut forward = (d - point * d.dot(point))
        .try_normalize()
        .unwrap_or(arc_heading);
    if !outgoing {
        forward = -forward;
    }
    let right = point.cross(forward).normalize();
    let [x, y, pz] = chart.local(point, z + 0.48);
    let [rx, ry, rz] = right.as_vec3().to_array();
    let [ux, uy, uz] = point.as_vec3().to_array();
    let [fx, fy, fz] = forward.as_vec3().to_array();
    Some(Instance {
        position_alpha: [x, y, pz, alpha as f32],
        right_width: [rx, ry, rz, (size * 0.23) as f32],
        up_height: [ux, uy, uz, (size * 0.20) as f32],
        forward_length: [fx, fy, fz, size as f32],
    })
}

impl Instance {
    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTR: [wgpu::VertexAttribute; 4] =
            wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x4,5=>Float32x4,6=>Float32x4];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &ATTR,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub rgba: [f32; 4],
}

impl Vertex {
    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTR: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x4];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTR,
        }
    }
}

#[derive(Default)]
pub struct Geometry {
    pub hull: Vec<Vertex>,
    /// Draw separately after hull: depth tested, no depth writes, alpha blended.
    pub wake: Vec<Vertex>,
}

pub fn steamer() -> Geometry {
    let mut mesh = Geometry::default();
    let black = [0.09, 0.11, 0.12, 1.];
    let red = [0.25, 0.10, 0.072, 1.];
    let deck = [0.44, 0.35, 0.24, 1.];
    let cream = [0.69, 0.66, 0.54, 1.];
    let outline = [
        [-0.44, -0.44],
        [-0.50, -0.25],
        [-0.46, 0.21],
        [-0.31, 0.37],
        [0., 0.52],
        [0.31, 0.37],
        [0.46, 0.21],
        [0.50, -0.25],
        [0.44, -0.44],
    ];
    for i in 0..outline.len() {
        let [x, z] = outline[i];
        let [nx, nz] = outline[(i + 1) % outline.len()];
        let (a, b) = ([x, 0.28, z], [nx, 0.28, nz]);
        let (c, d) = ([x * 0.92, 0.012, z], [nx * 0.92, 0.012, nz]);
        let (e, f) = ([x * 0.74, -0.12, z], [nx * 0.74, -0.12, nz]);
        quad(&mut mesh.hull, [a, c, d, b], black);
        quad(&mut mesh.hull, [c, e, f, d], red);
        triangle(&mut mesh.hull, [[0., 0.28, 0.], a, b], [deck; 3]);
    }
    // Cargo hatches fore and aft, near-white bridge, black funnel and brass lip.
    box_mesh(
        &mut mesh.hull,
        [-0.29, 0.28, 0.12],
        [0.29, 0.35, 0.29],
        deck,
    );
    box_mesh(
        &mut mesh.hull,
        [-0.31, 0.28, -0.37],
        [0.31, 0.35, -0.19],
        deck,
    );
    box_mesh(
        &mut mesh.hull,
        [-0.30, 0.28, -0.13],
        [0.30, 0.57, 0.08],
        cream,
    );
    box_mesh(
        &mut mesh.hull,
        [-0.12, 0.54, -0.11],
        [0.12, 0.98, -0.015],
        red,
    );
    box_mesh(
        &mut mesh.hull,
        [-0.14, 0.94, -0.12],
        [0.14, 1.02, -0.005],
        black,
    );
    for sign in [-1., 1.] {
        let a = [sign * 0.14, 0.014, -0.42];
        let b = [sign * 0.36, 0.014, -0.54];
        let c = [sign * 2.35, 0.014, -1.89];
        let d = [sign * 1.71, 0.014, -1.84];
        let foam = [0.92, 0.97, 0.98, 0.48];
        let fade = [0.92, 0.97, 0.98, 0.];
        if sign > 0. {
            triangle(&mut mesh.wake, [a, b, c], [foam, foam, fade]);
            triangle(&mut mesh.wake, [a, c, d], [foam, fade, fade]);
        } else {
            triangle(&mut mesh.wake, [a, c, b], [foam, fade, foam]);
            triangle(&mut mesh.wake, [a, d, c], [foam, fade, fade]);
        }
    }
    mesh
}

fn triangle(target: &mut Vec<Vertex>, pts: [[f32; 3]; 3], rgba: [[f32; 4]; 3]) {
    let [a, b, c] = pts.map(glam::Vec3::from_array);
    let normal = (b - a).cross(c - a).normalize().to_array();
    target.extend(pts.into_iter().zip(rgba).map(|(position, rgba)| Vertex {
        position,
        normal,
        rgba,
    }));
}

fn quad(dst: &mut Vec<Vertex>, [a, b, c, d]: [[f32; 3]; 4], rgba: [f32; 4]) {
    triangle(dst, [a, b, c], [rgba; 3]);
    triangle(dst, [a, c, d], [rgba; 3]);
}

fn box_mesh(dst: &mut Vec<Vertex>, [x, y, z]: [f32; 3], [hi_x, hi_y, hi_z]: [f32; 3], c: [f32; 4]) {
    let (a, b, e, f) = ([x, y, z], [hi_x, y, z], [x, hi_y, z], [hi_x, hi_y, z]);
    let (d, g, h, i) = (
        [x, y, hi_z],
        [hi_x, y, hi_z],
        [x, hi_y, hi_z],
        [hi_x, hi_y, hi_z],
    );
    for face in [
        [a, e, f, b],
        [d, g, i, h],
        [a, d, h, e],
        [b, f, i, g],
        [e, h, i, f],
        [a, b, g, d],
    ] {
        quad(dst, face, c);
    }
}
