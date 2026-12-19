//! Run tools/bake-ground.ps1 to rebuild the raw BC7 array in layer order.
#[path = "../src/render/bc7.rs"]
mod bc7;
use std::io;

const TILE_SIZE: u32 = 256;
const GUTTER: u32 = 4;
const PAGE_SIZE: u32 = TILE_SIZE + 2 * GUTTER;
const LAYERS: u32 = 4 * 3;

// Periodic lattice values. Vary the correlation length separately along
// each axis, so the three variants differ in structure as well as colour.
fn field(x: f32, y: f32, nx: u32, ny: u32, seed: u32) -> f32 {
    let value = |i: u32, j: u32| {
        let k = seed ^ ((i % nx) * 116831 + (j % ny) * 24571);
        let s = k.wrapping_mul(747796405).wrapping_add(2891336453);
        let v = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(277803737);
        ((v >> 22) ^ v) as f32 / 2147483648.0 - 1.0
    };
    let (x, y) = (x * nx as f32, y * ny as f32);
    let (i, j) = (x as u32, y as u32);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * (t * t * (3.0 - 2.0 * t));
    mix(
        mix(value(i, j), value(i + 1, j), x.fract()),
        mix(value(i, j + 1), value(i + 1, j + 1), x.fract()),
        y.fract(),
    )
}

fn texel(x: u32, y: u32, layer: u32) -> [u8; 4] {
    let uv = |n: u32| (((n + TILE_SIZE - GUTTER) % TILE_SIZE) as f32 + 0.5) / TILE_SIZE as f32;
    let (u, v) = (uv(x), uv(y));
    let seed = (layer + 1) * 194729;
    let variant = (layer % 3) as usize;
    let (a, b) = [(13, 22), (31, 16), (21, 29)][variant];
    let bend = field(u, v, 9, 11, seed);
    let x = u + 1.0 + bend * 0.027;
    let y = v + 1.0 + field(u, v, 17, 13, seed + 1) * 0.018;
    let patch = field(x, y, a, b, seed + 2);
    let tuft = field(x, y, a * 4, b * 5, seed + 3);
    let speck = field(u - 0.5 / 256., v - 0.5 / 256., 256, 256, seed + 4);
    let moisture = (0.5 + 0.76 * patch + 0.35 * tuft + 0.18 * bend).clamp(0.0, 1.0);
    let earth = ((field(x, y, b * 2, a * 2, seed + 5) + 0.38 * tuft - 0.31) * 2.5)
        .clamp(0.0, 1.0);
    // Straw, living cover and exposed soil, then heath, litter and frost.
    let (dry, green, soil, gain) = match layer / 3 {
        0 => ([216., 182., 91.], [91., 155., 66.], [184., 142., 102.], 1.0),
        1 => ([201., 163., 99.], [134., 143., 78.], [167., 119., 84.], 1.1),
        2 => ([127., 122., 66.], [60., 101., 54.], [137., 104., 72.], 0.85),
        _ => ([192., 183., 160.], [161., 173., 175.], [226., 231., 236.], 0.72),
    };
    let light = gain * (32.0 * tuft + 46.0 * speck + [-7., 1., 8.][variant]);
    let channel = |i: usize| {
        let herbs = dry[i] + (green[i] - dry[i]) * moisture;
        (herbs + (soil[i] - herbs) * earth + light).round().clamp(0., 255.) as u8
    };
    [channel(0), channel(1), channel(2), 255]
}

fn main() -> io::Result<()> {
    let mut bytes = Vec::with_capacity((PAGE_SIZE * PAGE_SIZE * LAYERS) as usize);
    for layer in 0..LAYERS {
        for y in (0..PAGE_SIZE).step_by(4) {
            for x in (0..PAGE_SIZE).step_by(4) {
                let pixels = std::array::from_fn(|j| texel(x + j as u32 % 4, y + j as u32 / 4, layer));
                bytes.extend_from_slice(&bc7::encode_art_block(pixels));
            }
        }
    }
    let path = std::env::args_os().nth(1).expect("output file");
    std::fs::write(path, bytes)
}
