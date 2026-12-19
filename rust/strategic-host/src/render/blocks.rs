//! Cold texture uploads. BC4/5 fit each scalar independently. BC3 uses a
//! colour axis in addition to the independent alpha endpoints.
use super::*;
use rayon::prelude::*;

fn scalar(values: [u8; 16]) -> [u8; 8] {
    let lo = *values.iter().min().unwrap() as u64;
    let hi = *values.iter().max().unwrap() as u64;
    let mut bits = hi | lo << 8;
    if hi != lo {
        for (i, v) in values.into_iter().enumerate() {
            let t = ((hi - u64::from(v)) * 7 + (hi - lo) / 2) / (hi - lo);
            let code = [0, 2, 3, 4, 5, 6, 7, 1][t as usize];
            bits |= code << (16 + 3 * i);
        }
    }
    bits.to_le_bytes()
}

fn color(block: &[[u8; 4]; 16]) -> [u8; 8] {
    let rgb = |p: [u8; 4]| glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
    let mut lo = rgb(block[0]);
    let mut hi = lo;
    for &p in block {
        lo = lo.min(rgb(p));
        hi = hi.max(rgb(p));
    }
    let mid = (lo + hi) * 0.5;
    let mut cov = glam::Vec3::ZERO;
    for &p in block {
        let d = rgb(p) - mid;
        cov += d * d.y;
    }
    if cov.x < 0. {
        std::mem::swap(&mut lo.x, &mut hi.x);
    }
    if cov.z < 0. {
        std::mem::swap(&mut lo.z, &mut hi.z);
    }
    let pack = |v: glam::Vec3| {
        let q = (v * glam::Vec3::new(31., 63., 31.) / 255.)
            .round()
            .as_uvec3();
        q.x << 11 | q.y << 5 | q.z
    };
    let axis = hi - lo;
    let step = axis * (3. / axis.length_squared().max(1.));
    let mut bits = u64::from(pack(hi) | (pack(lo) << 16));
    for (i, &p) in block.iter().enumerate() {
        let t = (hi - rgb(p)).dot(step).round().clamp(0., 3.) as usize;
        bits |= [0, 2, 3, 1][t] << (32 + 2 * i);
    }
    bits.to_le_bytes()
}

pub(super) fn write(
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    [w, h, layers]: [u32; 3],
    data: &[u8],
    level: u32,
    layer: u32,
) {
    let bc4 = tex.format() == wgpu::TextureFormat::Bc4RUnorm;
    let rg = bc4 || tex.format() == wgpu::TextureFormat::Bc5RgUnorm;
    let mut bytes = encode([w, h, layers], data, rg);
    if bc4 {
        // BC5's first plane is byte-for-byte a BC4 block.
        retain_plane(&mut bytes,0);
    }
    upload(queue, tex, [w, h, layers], &bytes, level, layer);
}

pub(super) fn retain_plane(bytes:&mut Vec<u8>,plane:usize) {
    for i in 0..bytes.len()/16 {
        let start=i*16+plane*8;
        bytes.copy_within(start..start+8,i*8);
    }
    bytes.truncate(bytes.len()/2);
}

pub(super) fn encode([w, h, layers]: [u32; 3], data: &[u8], rg: bool) -> Vec<u8> {
    let channels = if rg { 2 } else { 4 };
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    let mut bytes = vec![0u8; (bw * bh * layers * 16) as usize];
    bytes
        .par_chunks_mut(16)
        .with_min_len(1024)
        .enumerate()
        .for_each(|(index, out)| {
            let i = index as u32;
            let x = 4 * (i % bw);
            let y = 4 * ((i / bw) % bh);
            let z = i / (bw * bh);
            let start = |j: u32| {
                (((z * h + (y + j / 4).min(h - 1)) * w + (x + j % 4).min(w - 1)) * channels)
                    as usize
            };
            let plane = |c: usize| scalar(std::array::from_fn(|j| data[start(j as u32) + c]));
            if rg {
                out[..8].copy_from_slice(&plane(0));
                out[8..].copy_from_slice(&plane(1));
            } else {
                out[..8].copy_from_slice(&plane(3));
                let block = std::array::from_fn(|j| {
                    let k = start(j as u32);
                    data[k..k + 4].try_into().unwrap()
                });
                out[8..].copy_from_slice(&color(&block));
            }
        });
    bytes
}

pub(super) fn upload(
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    [w, h, layers]: [u32; 3],
    bytes: &[u8],
    level: u32,
    layer: u32,
) {
    let bw = w.div_ceil(4);
    let bh = h.div_ceil(4);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: level,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bw * tex.format().block_copy_size(None).unwrap()),
            rows_per_image: Some(bh),
        },
        extent([bw * 4, bh * 4, layers]),
    );
}

pub(super) fn supported(device: &wgpu::Device) -> bool {
    device
        .features()
        .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
}

// BC7 one-subset modes. Mode 6 shares a 4-bit index across RGBA, while
// mode 5 gives alpha its own endpoints and index (important on HUD edges).
// Fit endpoints to source samples, then score the actual integer decoder.
pub(crate) fn encode_art_block(pixels: [[u8; 4]; 16]) -> [u8; 16] {
    const W4: [u32; 16] = [0,4,9,13,17,21,26,30,34,38,43,47,51,55,60,64];
    const W2: [u32; 4] = [0,21,43,64];
    let mut best = (u32::MAX, 0u128);
    for separate in [false, true] {
        let channels = if separate { 3 } else { 4 };
        let mut ends = [[0u32; 4]; 2];
        let mut span = 0u32;
        for (i, p) in pixels.iter().enumerate() {
            for q in &pixels[..i] {
                let d = (0..channels).map(|c| i32::from(p[c]).abs_diff(i32::from(q[c])).pow(2)).sum::<u32>();
                if d >= span {
                    span = d;
                    ends = [p.map(u32::from), q.map(u32::from)];
                }
            }
        }
        if separate {
            ends[0][3] = u32::from(pixels.iter().map(|p| p[3]).min().unwrap());
            ends[1][3] = u32::from(pixels.iter().map(|p| p[3]).max().unwrap());
        }
        let weights = if separate { &W2[..] } else { &W4[..] };
        for _ in 0..3 {
            let mut quantized = ends;
            for e in &mut quantized {
                if separate {
                    for v in &mut e[..3] { *v = (*v & 254) | (*v >> 7); }
                } else {
                    let parity = if matches!(e[3], 0 | 255) { e[3] & 1 }
                        else { u32::from(e.iter().filter(|&&v| v & 1 == 1).count() >= 2) };
                    for v in e { *v = (*v & 254) | parity; }
                }
            }
            let mut error = 0;
            let mut codes = [0u128; 2];
            for group in 0..=usize::from(separate) {
                let range = if group == 0 { 0..channels } else { 3..4 };
                let mut indices = [0usize; 16];
                for (i,p) in pixels.iter().enumerate() {
                    let (err,index) = weights.iter().enumerate().map(|(j,&w)| {
                        let err = range.clone().map(|c| {
                            let v = (quantized[0][c]*(64-w)+quantized[1][c]*w+32)>>6;
                            v.abs_diff(u32::from(p[c])).pow(2) * if c==3 { 3 } else { 1 }
                        }).sum::<u32>();
                        (err,j)
                    }).min().unwrap();
                    error += err;
                    indices[i] = index;
                }
                // The first texel omits the most significant index bit.
                if indices[0] >= weights.len()/2 {
                    for c in range.clone() {
                        let [a,b] = &mut quantized;
                        std::mem::swap(&mut a[c], &mut b[c]);
                    }
                    for j in &mut indices { *j = weights.len()-1-*j; }
                }
                let mut aa=0i64; let mut ab=0i64; let mut bb=0i64;
                let mut left=[0i64;4]; let mut right=[0i64;4];
                for (i,&j) in indices.iter().enumerate() {
                    let shift = if separate {2} else {4};
                    codes[group] |= (j as u128) << (i*shift).saturating_sub(1);
                    let b = i64::from(weights[j]);
                    let a = 64-b;
                    aa+=a*a; ab+=a*b; bb+=b*b;
                    for c in range.clone() {
                        let p=i64::from(pixels[i][c])*64;
                        left[c]+=a*p; right[c]+=b*p;
                    }
                }
                let det=aa*bb-ab*ab;
                if det>0 {
                    for c in range {
                        let fit=|v:i64| ((v+det/2)/det).clamp(0,255) as u32;
                        ends[0][c]=fit(bb*left[c]-ab*right[c]);
                        ends[1][c]=fit(aa*right[c]-ab*left[c]);
                    }
                }
            }
            if error < best.0 {
                let mut bits = if separate { 32u128 } else { 64u128 };
                let mut at = if separate { 8 } else { 7 };
                for c in 0..4 {
                    for e in quantized {
                        let full = separate && c == 3;
                        bits |= u128::from(if full {e[c]} else {e[c]>>1}) << at;
                        at += if full {8} else {7};
                    }
                }
                if separate {
                    bits |= (codes[0]<<66) | (codes[1]<<97);
                } else {
                    bits |= (u128::from(quantized[0][0]&1)<<63)
                        | (u128::from(quantized[1][0]&1)<<64) | (codes[0]<<65);
                }
                best=(error,bits);
                if error==0 {return bits.to_le_bytes();}
            }
        }
    }
    best.1.to_le_bytes()
}

pub(super) fn art(device:&wgpu::Device,queue:&wgpu::Queue,image:&Raster)->wgpu::Texture {
    let [w,h]=image.size;
    let mut data=vec![0u8;(w*h) as usize];
    data.par_chunks_exact_mut(16).enumerate().for_each(|(i,out)| {
        let x=i as u32%(w/4)*4;
        let y=i as u32/(w/4)*4;
        let pixels=std::array::from_fn(|j| {
            let off=(((y+j as u32/4)*w+x+j as u32%4)*4) as usize;
            image.pixels[off..off+4].try_into().unwrap()
        });
        out.copy_from_slice(&encode_art_block(pixels));
    });
    let size=[w,h,1];
    let tex=create_texture(device,size,wgpu::TextureFormat::Bc7RgbaUnorm);
    upload(queue,&tex,size,&data,0,0);
    tex
}

pub(super) fn rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: [u32; 3],
    data: &[u8],
) -> wgpu::Texture {
    if supported(device) && size[0] % 4 == 0 && size[1] % 4 == 0 {
        let tex = create_texture(device, size, wgpu::TextureFormat::Bc3RgbaUnorm);
        write(queue, &tex, size, data, 0, 0);
        tex
    } else {
        let tex = create_texture(device, size, wgpu::TextureFormat::Rgba8Unorm);
        write_texture(queue, &tex, size, 4, data);
        tex
    }
}

#[test]
fn scalar_channels_retain_extrema_and_uniform_masks() {
    let values = std::array::from_fn(|i| i as u8 * 17);
    let block = u64::from_le_bytes(scalar(values));
    assert_eq!(block & 65535, 255);
    assert_eq!((block >> 16) & 7, 1);
    assert_eq!(block >> 61, 0);
    assert_eq!(u64::from_le_bytes(scalar([87; 16])), 87 * 257);
}

pub(super) fn admin_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    w: u32,
    data: &[u8],
) -> wgpu::TextureView {
    let h = data.len() as u32 * 2 / w;
    let tex = create_texture(device, [w, h, 1], wgpu::TextureFormat::Bc4RUnorm);
    queue.write_texture(
        tex.as_image_copy(),
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 2),
            rows_per_image: Some(h / 4),
        },
        extent([w, h, 1]),
    );
    tex.create_view(&Default::default())
}

// Keep the 4x4 headers but store selectors only on mixed blocks. Each reference
// contains the upper two bits of all four IDs and a 22-bit offset to a shared
// pair of words. Larger IDs or tables retain the existing representation.
pub(super) fn packed_ids(image: &mut PieceTexture, width: usize, height: usize) -> Option<()> {
    if !image.wide || width % 4 != 0 || image.bytes.len() >= width * height * 16 {
        return None;
    }
    let count = width / 4 * height.div_ceil(4);
    let word = |i: usize| u32::from_le_bytes(image.bytes[i..i+4].try_into().unwrap());
    let mut data = vec![0u32; count];
    let mut literals = std::collections::HashMap::new();
    for i in 0..count {
        let tag = word(i * 16);
        let mixed = tag >> 31 != 0;
        let palette = mixed && tag & 0x4000_0000 != 0;
        let first = if mixed { (tag & 0x3fff_ffff) as usize } else { i };
        let start = data.len();
        let entries = if !mixed {
            1
        } else if palette {
            let selectors = word(i * 16 + 4);
            data.push(selectors);
            (0..16).map(|j| ((selectors >> (2*j)) & 3) as usize + 1).max()?
        } else {
            16
        };
        let refs = data.len();
        if mixed {
            data[i] = (tag & 0xc000_0000) | start as u32;
            data.resize(refs + entries, 0);
        }
        for j in 0..entries {
            let at = (first + j) * 16;
            let [x,y,z,w] = std::array::from_fn(|k| word(at + k * 4));
            if (x | y | z | w) >> 18 != 0 { return None; }
            let pair = [(x & 65535) | (y << 16), (z & 65535) | (w << 16)];
            let pos = *literals.entry(pair).or_insert_with(|| {
                let pos = data.len() as u32;
                data.extend(pair);
                pos
            });
            if pos >= 1 << 22 { return None; }
            data[if mixed { refs + j } else { i }] = pos | ((x >> 16) << 22)
                | ((y >> 16) << 24) | ((z >> 16) << 26) | ((w >> 16) << 28);
        }
    }
    data.resize(data.len().next_multiple_of(width), 0);
    if data.len() * 4 >= image.bytes.len() || data.len() / width > 8192 { return None; }
    image.bytes = bytemuck::cast_slice(&data).to_vec();
    Some(())
}

/// The normal map no longer needs the legacy elevation slot. Use it for
/// hardware-decoded selectors. IDs and refined pointers always stay integers.
pub(super) fn admin(image: &mut PieceTexture, width: usize, height: usize) -> Option<Vec<u8>> {
    if !image.wide || image.bytes.len() >= width * height * 16 || width % 4 != 0 {
        return None;
    }
    let count = width / 4 * height.div_ceil(4);
    let mut table = vec![0u8; count.div_ceil(4) * 16];
    let mut indices = Vec::with_capacity(count * 8);
    let mut literals = std::collections::HashMap::new();
    let word = |i: usize| u32::from_le_bytes(image.bytes[i..i + 4].try_into().unwrap());
    for i in 0..count {
        let tag = word(16 * i);
        let mut block = 255u64;
        let head = if tag >> 31 == 0 {
            let pixel = &image.bytes[16 * i..16 * i + 16];
            *literals.entry(pixel).or_insert_with(|| {
                let first = table.len() / 16;
                table.extend_from_slice(pixel);
                first as u32
            })
        } else {
            let first = (tag & 0x3fff_ffff) as usize * 16;
            // Dense boundary blocks and palettes repeat the same 128-bit
            // administrative records. Share them with the uniform blocks.
            let (kind, entries) = if tag & 0x4000_0000 == 0 {
                (0x8000_0000, 16)
            } else {
                let selectors = word(16 * i + 4);
                let mut last = 0;
                for j in 0..16 {
                    let value = (selectors >> (2 * j)) & 3;
                    last = last.max(value);
                    block |= [1u64, 7, 6, 5][value as usize] << (16 + 3 * j);
                }
                (0x4000_0000, last as usize + 1)
            };
            let offset = table.len();
            table.resize(offset + entries.next_multiple_of(4) * 4, 0);
            for j in 0..entries {
                let start = first + j * 16;
                let pixel = &image.bytes[start..start + 16];
                let index = *literals.entry(pixel).or_insert_with(|| {
                    let index = table.len() / 16;
                    table.extend_from_slice(pixel);
                    index as u32
                });
                let at = offset + j * 4;
                table[at..at + 4].copy_from_slice(&index.to_le_bytes());
            }
            (offset / 16) as u32 | kind
        };
        table[i * 4..i * 4 + 4].copy_from_slice(&head.to_le_bytes());
        indices.extend_from_slice(&block.to_le_bytes());
    }
    let stride = width / 2 * 16;
    table.resize(table.len().div_ceil(stride) * stride, 0);
    if table.len() + indices.len() >= image.bytes.len() || table.len() / stride > 8192 {
        return None;
    }
    image.bytes = table;
    Some(indices)
}

#[test]
fn bc4_admin_selectors_leave_u32_ids_and_dense_blocks_exact() {
    // 16x16, 16 block headers, a four-entry palette and a dense refined block.
    let mut bytes = vec![0u8; 16 * 16 * 3];
    let selectors = 0xe4e4_e4e4u32;
    bytes[..4].copy_from_slice(&0xc000_0010u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&selectors.to_le_bytes());
    bytes[16..20].copy_from_slice(&0x8000_0014u32.to_le_bytes());
    for i in 0..20 {
        bytes[256 + i * 16..272 + i * 16].copy_from_slice(bytemuck::cast_slice(&[
            100_000 + i as u32,
            888,
            333,
            222,
        ]));
    }
    let mut page = PieceTexture { bytes, wide: true };
    let mask = admin(&mut page, 16, 16).unwrap();
    let codes = u64::from_le_bytes(mask[..8].try_into().unwrap());
    assert_eq!(codes & 65535, 255);
    let word = |i| u32::from_le_bytes(page.bytes[i..i + 4].try_into().unwrap());
    for i in 0..16 {
        let slot = match (codes >> (16 + 3 * i)) & 7 {
            0 => 7,
            1 => 0,
            n => 8 - n,
        };
        assert_eq!(slot, i % 4);
        let index = word((word(0) & 0x3fff_ffff) as usize * 16 + slot as usize * 4) as usize;
        assert_eq!(word(index * 16), 100_000 + (i % 4) as u32);
        let dense = word((word(4) & 0x3fff_ffff) as usize * 16 + i as usize * 4) as usize;
        assert_eq!(word(dense * 16), 100_004 + i as u32);
    }
}
