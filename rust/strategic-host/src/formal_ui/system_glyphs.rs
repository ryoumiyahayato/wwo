//! Missing HUD characters are rasterized into unused atlas cells as they are encountered.
use super::{HUD_TYPE_HEIGHT, HUD_TYPE_WIDTH, PACKED_TYPE_HEIGHT};
use std::{cell::RefCell, collections::HashMap};

pub(crate) const EM: i32 = 24;
pub(crate) const CELL: u32 = 32;
pub(crate) const ROWS: u32 = 44;
struct Tile {
    origin: [u32; 2],
    pixels: Vec<u8>,
}
#[derive(Default)]
struct Cache {
    metrics: HashMap<char, Option<[f32; 5]>>,
    tiles: Vec<Tile>,
    uploaded: usize,
}
thread_local! { static CACHE: RefCell<Cache> = RefCell::new(Cache::with_small_glyphs()); }

impl Cache {
    fn with_small_glyphs() -> Self {
        // Reserve a tile before system fallback can exhaust the atlas. The
        // packed 15px 日 has a single low-alpha middle row which disappears
        // when the event paragraph is scaled down. Keep the same advance.
        let mut pixels = vec![0; (CELL * CELL * 4) as usize];
        for y in 5..=26 {
            for x in 6..=21 {
                if x < 9 || x >= 19 || matches!(y, 5..=7 | 14..=16 | 23..=25) {
                    let i = ((y * CELL + x) * 4) as usize;
                    pixels[i..i + 4].fill(255);
                }
            }
        }
        let mut cache = Self::default();
        cache.tiles.push(Tile { origin: [0, PACKED_TYPE_HEIGHT], pixels });
        cache.metrics.insert('日', Some([
            0., PACKED_TYPE_HEIGHT as f32, CELL as f32, (EM + 7) as f32, EM as f32,
        ]));
        cache
    }
}

pub(super) fn lookup(ch: char) -> Option<[f32; 5]> {
    CACHE.with_borrow_mut(|cache| {
        if let Some(value) = cache.metrics.get(&ch) {
            return *value;
        }
        let columns = HUD_TYPE_WIDTH / CELL;
        let slot = cache.tiles.len() as u32;
        let x = slot % columns * CELL;
        let y = PACKED_TYPE_HEIGHT + slot / columns * CELL;
        let value = (y + CELL <= HUD_TYPE_HEIGHT)
            .then(|| rasterize(ch))
            .flatten()
            .map(|(pixels, advance)| {
                cache.tiles.push(Tile {
                    origin: [x, y],
                    pixels,
                });
                [x as f32, y as f32, CELL as f32, (EM + 7) as f32, advance]
            });
        cache.metrics.insert(ch, value);
        value
    })
}
pub(crate) fn resident_rows() -> u32 {
    CACHE.with_borrow(|cache| cache.tiles.last().map_or(PACKED_TYPE_HEIGHT, |tile| tile.origin[1]+CELL))
}
pub(crate) fn reset_uploads() {
    CACHE.with_borrow_mut(|cache| cache.uploaded = 0);
}
pub(crate) fn upload(mut send: impl FnMut([u32; 2], &[u8])) {
    CACHE.with_borrow_mut(|cache| {
        for tile in &cache.tiles[cache.uploaded..] {
            send(tile.origin, &tile.pixels);
        }
        cache.uploaded = cache.tiles.len();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_glyph_has_three_solid_horizontal_strokes() {
        let [x, y, _, _, advance] = lookup('日').unwrap();
        assert_eq!(advance, EM as f32);
        reset_uploads();
        let mut sampled = false;
        upload(|origin, pixels| {
            if origin != [x as u32, y as u32] { return; }
            let alpha = |row: u32| pixels[((row * CELL + 14) * 4 + 3) as usize];
            for row in [6, 15, 24] {
                assert!((row - 1..=row + 1).all(|y| alpha(y) == 255));
            }
            assert_eq!([alpha(11), alpha(20)], [0, 0]);
            sampled = true;
        });
        assert!(sampled);
    }

    #[test]
    #[ignore = "requires WWO_DATA_DIR with the released HUD atlas"]
    fn event_glyph_history_log_uses_six_renderable_characters() {
        use crate::{formal_ui::Skin, overlay::Mesh};
        let root = std::path::PathBuf::from(std::env::var_os("WWO_DATA_DIR").unwrap());
        let skin = Skin::open(&root).unwrap();
        let label = "记入历史日志";
        for ch in label.chars() {
            assert_ne!(skin.glyph(0, ch).rect, skin.glyph(0, '?').rect);
        }
        let day = skin.glyph(0, '日');
        assert_eq!(day.rect[1], PACKED_TYPE_HEIGHT as f32);
        assert_eq!(day.advance, 15.);
        for scale in [1., 0.52] {
            let mut mesh = Mesh::default();
            skin.paragraph(&mut mesh, label, 0, [0., 0., 604., 60.], [255; 4], scale);
            assert_eq!(mesh.vertices.len(), 6 * 4);
            assert_eq!(mesh.vertices[4 * 4].uv[1], day.map_quad().1[1]);
        }
    }
}

#[cfg(not(windows))]
fn rasterize(_: char) -> Option<(Vec<u8>, f32)> {
    None
}

#[cfg(windows)]
fn rasterize(ch: char) -> Option<(Vec<u8>, f32)> {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    #[repr(C)]
    #[derive(Default)]
    struct Metrics {
        width: u32,
        height: u32,
        x: i32,
        y: i32,
        advance: i16,
        advance_y: i16,
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
        fn DeleteDC(dc: *mut c_void) -> i32;
        fn CreateFontW(
            height: i32,
            width: i32,
            angle: i32,
            orientation: i32,
            weight: i32,
            italic: u32,
            underline: u32,
            strike: u32,
            charset: u32,
            output: u32,
            clip: u32,
            quality: u32,
            pitch: u32,
            face: *const u16,
        ) -> *mut c_void;
        fn SelectObject(dc: *mut c_void, object: *mut c_void) -> *mut c_void;
        fn DeleteObject(object: *mut c_void) -> i32;
        fn GetGlyphOutlineW(
            dc: *mut c_void,
            ch: u32,
            format: u32,
            metrics: *mut Metrics,
            length: u32,
            bitmap: *mut c_void,
            matrix: *const u32,
        ) -> u32;
    }
    if ch.len_utf16() != 1 || ch.is_control() {
        return None;
    }
    let mut metrics = Metrics::default();
    let mut bitmap = [0_u8; 1024];
    let face: Vec<u16> = "SimSun".encode_utf16().chain(Some(0)).collect();
    // MAT2 uses four little-endian signed 16.16 values; GGO_GRAY8_BITMAP gives 0..64 coverage.
    let identity = [1u32 << 16, 0, 0, 1 << 16];
    let length = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let font = CreateFontW(-EM, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr());
        if font.is_null() {
            DeleteDC(dc);
            return None;
        }
        let previous = SelectObject(dc, font);
        let size = GetGlyphOutlineW(
            dc,
            ch as u32,
            6,
            &mut metrics,
            bitmap.len() as u32,
            bitmap.as_mut_ptr().cast(),
            identity.as_ptr(),
        );
        SelectObject(dc, previous);
        DeleteObject(font);
        DeleteDC(dc);
        size as usize
    };
    let stride = metrics.width.next_multiple_of(4) as usize;
    if length > bitmap.len() || stride.checked_mul(metrics.height as usize)? > length {
        return None;
    }
    let mut pixels = vec![0; (CELL * CELL * 4) as usize];
    for y in 0..metrics.height {
        for x in 0..metrics.width {
            let tx = 2 + metrics.x + x as i32;
            let ty = EM + 2 - metrics.y + y as i32;
            if !(0..CELL as i32).contains(&tx) || !(0..EM + 7).contains(&ty) {
                continue;
            }
            let alpha = bitmap[stride * y as usize + x as usize] as u32;
            let i = ((ty as u32 * CELL + tx as u32) * 4) as usize;
            pixels[i..i + 4].copy_from_slice(&[255, 255, 255, (alpha.min(64) * 255 / 64) as u8]);
        }
    }
    Some((pixels, f32::from(metrics.advance).clamp(0., (CELL - 2) as f32)))
}
