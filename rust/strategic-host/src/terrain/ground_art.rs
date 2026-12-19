//! The first two Z0 layers remain the global hemispheres. Each biome
//! owns three consecutive BC7 pages, including four wrapped texels per edge.
use super::{write_texture_layer, PAGE_SIZE};

pub(super) const LAYERS: u32 = 4 * 3;
const PAGE_BYTES: usize = (PAGE_SIZE * PAGE_SIZE) as usize;
static PAGES: &[u8; PAGE_BYTES * LAYERS as usize] = include_bytes!("ground.bc7");

pub(super) fn upload(queue: &wgpu::Queue, base: &wgpu::Texture) {
    for (layer, bytes) in PAGES.chunks_exact(PAGE_BYTES).enumerate() {
        write_texture_layer(queue, base, 0, 2 + layer as u32, PAGE_SIZE, bytes);
    }
}
