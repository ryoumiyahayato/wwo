use std::{cell::RefCell, collections::HashMap, path::PathBuf};
use tiny_skia::{FillRule, Mask, PathBuilder, Transform};
use ttf_parser::{Face, OutlineBuilder};

pub(crate) const SIZE: [u32; 2] = [2048, 4096];
const STANDARD_ROWS: u32 = 1024;
const STANDARD_EM: u16 = 48;
const LARGE_EM: u16 = 96;
const TITLE_EM: u16 = 320;
const LABEL_EM: f32 = 15.;
pub(super) const STANDARD_MAX_SCALE: f32 = STANDARD_EM as f32 / LABEL_EM;

const KAI: &[&str] = &["STKAITI.TTF", "simkai.ttf", "kaiti.ttf", "FZSTK.TTF"];
const SERIF: &[&str] = &["palab.ttf", "pala.ttf", "georgiab.ttf", "georgia.ttf", "GARA.TTF", "timesbd.ttf", "times.ttf"];

struct Font {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Font {
    fn first(names: &[&str], sample: char) -> Option<Self> {
        if !cfg!(windows) {
            return None;
        }
        let root = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot"))?;
        let directory = PathBuf::from(root).join("Fonts");
        names.iter().find_map(|name| {
            let path = directory.join(name);
            let bytes = std::fs::read(&path).ok()?;
            let face = Face::parse(&bytes, 0).ok()?;
            face.glyph_bounding_box(face.glyph_index(sample)?)?;
            Some(Self { path, bytes })
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Glyph {
    pub advance: f32,
    pub bounds: [f32; 4],
    pub uv: [f32; 4],
}

struct Tile {
    origin: [u32; 2],
    size: [u32; 2],
    pixels: Vec<u8>,
}

struct Shelf {
    pen: [u32; 2],
    row_height: u32,
    end_row: u32,
}

impl Shelf {
    fn new(start_row: u32, end_row: u32) -> Self {
        Self { pen: [0, start_row], row_height: 0, end_row }
    }

    fn place(&mut self, [width, height]: [u32; 2]) -> Option<[u32; 2]> {
        if width > SIZE[0] {
            return None;
        }
        let (origin, row_height) = if self.pen[0] + width > SIZE[0] {
            ([0, self.pen[1] + self.row_height], 0)
        } else {
            (self.pen, self.row_height)
        };
        let [x, y] = origin;
        if y + height > self.end_row {
            return None;
        }
        self.pen = [x + width, y];
        self.row_height = row_height.max(height);
        Some(origin)
    }
}

struct Cache {
    kai: Option<Font>,
    serif: Option<Font>,
    glyphs: HashMap<(char, bool, u16), Option<Glyph>>,
    tiles: Vec<Tile>,
    standard: Shelf,
    large: Shelf,
    uploaded: usize,
}

impl Cache {
    fn new() -> Self {
        Self {
            kai: Font::first(KAI, '中'),
            serif: Font::first(SERIF, 'A'),
            glyphs: HashMap::new(),
            tiles: Vec::new(),
            standard: Shelf::new(0, STANDARD_ROWS),
            large: Shelf::new(STANDARD_ROWS, SIZE[1]),
            uploaded: 0,
        }
    }

    fn rasterize(&mut self, character: char, cjk: bool, em: u16) -> Option<Glyph> {
        let font = if cjk { &self.kai } else { &self.serif };
        let face = Face::parse(&font.as_ref()?.bytes, 0).ok()?;
        let id = face.glyph_index(character)?;
        let units = face.units_per_em() as f32;
        let advance = f32::from(face.glyph_hor_advance(id)?) * LABEL_EM / units;
        if character.is_whitespace() {
            return Some(Glyph { advance, bounds: [0.; 4], uv: [0.; 4] });
        }

        let mut outline = Outline(PathBuilder::new());
        let rect = face.outline_glyph(id, &mut outline)?;
        let path = outline.0.finish()?;
        let scale = em as f32 / units;
        let left = (f32::from(rect.x_min) * scale).floor() - 1.;
        let right = (f32::from(rect.x_max) * scale).ceil() + 1.;
        let top = (-f32::from(rect.y_max) * scale).floor() - 1.;
        let bottom = (-f32::from(rect.y_min) * scale).ceil() + 1.;
        let size = [(right - left) as u32, (bottom - top) as u32];
        let [width, height] = size;
        let shelf = if em > STANDARD_EM { &mut self.large } else { &mut self.standard };
        let [x, y] = shelf.place(size)?;
        let mut mask = Mask::new(width, height)?;
        let transform = Transform::from_row(scale, 0., 0., -scale, -left, -top);
        mask.fill_path(&path, FillRule::Winding, true, transform);
        let pixels = mask.data().iter().flat_map(|&alpha| [255, 255, 255, alpha]).collect();
        self.tiles.push(Tile { origin: [x, y], size, pixels });

        let [atlas_w, atlas_h] = SIZE.map(|value| value as f32);
        let uv = [x as f32 / atlas_w, y as f32 / atlas_h,
            (x + width) as f32 / atlas_w, (y + height) as f32 / atlas_h];
        let metric_scale = LABEL_EM / em as f32;
        let bounds = [left * metric_scale, LABEL_EM + 2. + top * metric_scale,
            width as f32 * metric_scale, height as f32 * metric_scale];
        Some(Glyph { advance, bounds, uv })
    }
}

struct Outline(PathBuilder);

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) { self.0.move_to(x, y); }
    fn line_to(&mut self, x: f32, y: f32) { self.0.line_to(x, y); }
    fn quad_to(&mut self, x: f32, y: f32, to_x: f32, to_y: f32) {
        self.0.quad_to(x, y, to_x, to_y);
    }
    fn curve_to(&mut self, x: f32, y: f32, x2: f32, y2: f32, to_x: f32, to_y: f32) {
        self.0.cubic_to(x, y, x2, y2, to_x, to_y);
    }
    fn close(&mut self) { self.0.close(); }
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::new());
}

pub(super) fn glyph(character: char, cjk: bool, large: bool) -> Option<Glyph> {
    cached_glyph(character, cjk, if large { LARGE_EM } else { STANDARD_EM })
}

pub(crate) fn title_digit(character: char) -> Option<Glyph> {
    cached_glyph(character, false, TITLE_EM)
}

fn cached_glyph(character: char, cjk: bool, em: u16) -> Option<Glyph> {
    CACHE.with_borrow_mut(|cache| {
        let key = (character, cjk, em);
        if let Some(&glyph) = cache.glyphs.get(&key) {
            return glyph;
        }
        let glyph = cache.rasterize(character, cjk, em);
        cache.glyphs.insert(key, glyph);
        glyph
    })
}

pub(crate) fn resident_rows() -> u32 {
    CACHE.with_borrow(|cache| {
        let mut rows = cache.standard.pen[1] + cache.standard.row_height;
        if cache.large.row_height != 0 {
            rows = cache.large.pen[1] + cache.large.row_height;
        }
        rows.max(256).next_power_of_two().min(SIZE[1])
    })
}

pub(crate) fn reset_uploads() {
    CACHE.with_borrow_mut(|cache| cache.uploaded = 0);
}

pub(crate) fn upload(mut write: impl FnMut([u32; 2], [u32; 2], &[u8])) {
    CACHE.with_borrow_mut(|cache| {
        for tile in &cache.tiles[cache.uploaded..] {
            write(tile.origin, tile.size, &tile.pixels);
        }
        cache.uploaded = cache.tiles.len();
    });
}

#[cfg(windows)]
pub(crate) fn selection_log() -> String {
    CACHE.with_borrow(|cache| {
        let path = |font: &Option<Font>| font.as_ref()
            .map_or_else(|| "HUD fallback".into(), |font| font.path.display().to_string());
        format!("Map country label CJK: {}\nMap country label Latin: {}",
            path(&cache.kai), path(&cache.serif))
    })
}
