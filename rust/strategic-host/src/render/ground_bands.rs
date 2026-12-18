//! Slice immutable corridor and HYDE data once at cold load.
//! Keep every longitude, including cells across the antimeridian.
use super::Camera;
const CELLS: usize = 360 * 180;
const HEIGHT: usize = 10;
const PAD: usize = 4;

pub(super) fn select(camera: &Camera, size: [u32; 2], current: Option<usize>) -> Option<usize> {
    if camera.blend() != 1. {
        return None;
    }
    let [w, h] = size.map(f64::from);
    let p = camera.vector([w / 2., h / 2.], size)?;
    let y = crate::camera::geographic(p)[1] + 90.;
    // The local projection is azimuthal equidistant. The diagonal bounds
    // distance from screen centre even with a shifted projection origin.
    // Include near-map reuse, f32 rounding and a HYDE neighbour.
    let r = camera.extent(size, 192.).to_degrees() + 0.15;
    let fits = |i: usize| {
        y - r >= (i * HEIGHT) as f64 - PAD as f64 && y + r <= ((i + 1) * HEIGHT + PAD) as f64
    };
    current.filter(|&i| fits(i)).or_else(|| {
        let i = (y as usize).min(179) / HEIGHT;
        fits(i).then_some(i)
    })
}

pub(super) fn build(words: &[u32]) -> Vec<Vec<u32>> {
    let roads = words[CELLS] as usize;
    let fields = words[CELLS + 1] as usize;
    if roads == 0 || fields == 0 {
        return Vec::new();
    }
    (0usize..180)
        .step_by(HEIGHT)
        .map(|y| {
            let low = y.saturating_sub(PAD);
            let high = (y + HEIGHT + PAD).min(180);
            // Town links are absolute. Keep the entire town prefix.
            let mut out = words[..roads].to_vec();
            out.resize(roads + CELLS, 0);
            let mut runs = Vec::new();
            for cell in low * 360..high * 360 {
                let page = words[roads + cell] as usize;
                if page == 0 {
                    continue;
                }
                let base = out.len();
                out[roads + cell] = base as u32;
                out.extend_from_slice(&words[page..page + 16]);
                for j in 0..16 {
                    let mask = words[page + j];
                    let n = (mask & 65535).count_ones() as usize;
                    if n == 0 {
                        continue;
                    }
                    let row = out.len();
                    out[base + j] = ((row - base) as u32) << 16 | (mask & 65535);
                    out.resize(row + n, 0);
                    for k in 0..n {
                        let list = words[page + (mask >> 16) as usize + k] as usize;
                        let count = words[list] as usize;
                        out[row + k] = out.len() as u32;
                        out.push(count as u32);
                        for &run in &words[list + 1..list + 1 + count] {
                            runs.push(((run & 0x3fffff) as usize, out.len()));
                            out.push(run & !0x3fffff);
                        }
                    }
                }
            }
            // Copy the union of overlapping runs in source order, including
            // the final vertex required by the last segment.
            runs.sort_unstable();
            let mut end = 0;
            for (start, index) in runs {
                let next = start + 3 * ((out[index] >> 22) as usize + 1);
                end = end.max(start);
                let at = out.len() - (end - start);
                out[index] |= at as u32;
                if next > end {
                    out.extend_from_slice(&words[end..next]);
                    end = next;
                }
            }
            // HYDE is north-first, opposite to the road directory.
            let dir = out.len();
            out[CELLS + 1] = dir as u32;
            out.resize(dir + CELLS, 0);
            for cell in (180 - high) * 360..(180 - low) * 360 {
                let page = words[fields + cell] as usize;
                if page == 0 {
                    continue;
                }
                out[dir + cell] = out.len() as u32;
                out.extend_from_slice(&words[page..page + 36]);
            }
            out.shrink_to_fit();
            out
        })
        .collect()
}
