#[path = "tools/game_version.rs"]
mod game_version;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const CELL_W: u32 = 512;
const CELL_H: u32 = 256;

fn modified_time(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn is_fresh(dst: &Path, src: &Path, build_rs: Option<SystemTime>) -> bool {
    let Some(dst_t) = modified_time(dst) else { return false; };
    let Some(src_t) = modified_time(src) else { return false; };
    if dst_t < src_t {
        return false;
    }
    if let Some(br_t) = build_rs {
        if dst_t < br_t {
            return false;
        }
    }
    true
}

fn render_svg_to_png(svg_path: &Path, png_path: &Path, opts: &resvg::usvg::Options) {
    let data = fs::read(svg_path).unwrap_or_else(|e| panic!("failed to read {}: {e}", svg_path.display()));
    let tree = resvg::usvg::Tree::from_data(&data, opts)
        .unwrap_or_else(|e| panic!("failed to parse SVG {}: {e}", svg_path.display()));
    let svg_size = tree.size();
    let sw = svg_size.width();
    let sh = svg_size.height();
    assert!(sw > 0. && sh > 0., "invalid SVG dimensions in {}", svg_path.display());

    let scale = (CELL_W as f32 / sw).min(CELL_H as f32 / sh);
    let ox = (CELL_W as f32 - sw * scale) * 0.5;
    let oy = (CELL_H as f32 - sh * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(ox, oy);

    let mut pixmap = resvg::tiny_skia::Pixmap::new(CELL_W, CELL_H)
        .expect("pixmap allocation failed");
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let raw = pixmap.data();
    let mut rgba = vec![0u8; raw.len()];
    let mut any_ink = false;
    for (dst, src) in rgba.chunks_exact_mut(4).zip(raw.chunks_exact(4)) {
        let a = src[3];
        if a == 0 {
            continue;
        }
        any_ink = true;
        if a == 255 {
            dst.copy_from_slice(src);
        } else {
            let a32 = u32::from(a);
            let half = a32 / 2;
            dst[0] = ((u32::from(src[0]) * 255 + half) / a32).min(255) as u8;
            dst[1] = ((u32::from(src[1]) * 255 + half) / a32).min(255) as u8;
            dst[2] = ((u32::from(src[2]) * 255 + half) / a32).min(255) as u8;
            dst[3] = a;
        }
    }
    assert!(any_ink, "rendered SVG produced empty transparent image: {}", svg_path.display());

    let tmp_path = png_path.with_extension("png.tmp");
    {
        let file = File::create(&tmp_path)
            .unwrap_or_else(|e| panic!("failed to create {}: {e}", tmp_path.display()));
        let mut encoder = png::Encoder::new(BufWriter::new(file), CELL_W, CELL_H);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Best);
        let mut writer = encoder.write_header()
            .unwrap_or_else(|e| panic!("failed to write PNG header {}: {e}", tmp_path.display()));
        writer.write_image_data(&rgba)
            .unwrap_or_else(|e| panic!("failed to encode PNG {}: {e}", tmp_path.display()));
    }
    fs::rename(&tmp_path, png_path)
        .unwrap_or_else(|e| panic!("failed to rename {}: {e}", png_path.display()));
}

/// Pack fixed portrait tiles at the scale used by the HUD. Source paintings
/// stay in the repository. The executable only needs one small GPU sheet.
fn compile_portraits(output: &Path) {
    const SIDE: usize = 576;
    let mut atlas = vec![0u8; SIDE * SIDE * 4 * 4];
    for (index, name) in ["europe", "east", "south", "atlantic"].iter().enumerate() {
        let path = format!("src/art1900/portraits/{name}.png");
        println!("cargo:rerun-if-changed={path}");
        let mut png = png::Decoder::new(File::open(&path).unwrap());
        png.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = png.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels).unwrap();
        let channels = info.color_type.samples();
        assert!(matches!(channels, 3 | 4) && info.width == info.height, "{path}");
        let size = info.width as usize;
        let origin = (index / 2 * SIDE * 2 * SIDE + index % 2 * SIDE) * 4;
        for y in 0..SIDE {
            for x in 0..SIDE {
                let mut color = [0u32; 3];
                // Four sub-pixels keep eyes and small clothing details legible.
                for dy in [1, 3] {
                    for dx in [1, 3] {
                        let row = (4 * y + dy) * size / (4 * SIDE);
                        let col = (4 * x + dx) * size / (4 * SIDE);
                        let src = (row * size + col) * channels;
                        for i in 0..3 { color[i] += u32::from(pixels[src + i]); }
                    }
                }
                let dst = origin + (y * SIDE * 2 + x) * 4;
                for i in 0..3 { atlas[dst + i] = ((color[i] + 2) / 4) as u8; }
                atlas[dst + 3] = 255;
            }
        }
    }
    let file = BufWriter::new(File::create(output.join("portrait-sheet.png")).unwrap());
    let mut encoder = png::Encoder::new(file, (2 * SIDE) as u32, (2 * SIDE) as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&atlas).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=tools/game_version.rs");
    println!("cargo:rerun-if-env-changed=WWO_RELEASE_NUMBER");
    println!("cargo:rerun-if-env-changed=WWO_BUILD_SOURCE");
    println!("cargo:rerun-if-env-changed=WWO_BUILD_ALLOCATION");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    compile_portraits(&output);
    let compiled_dir = output.join("compiled_flags");
    fs::create_dir_all(&compiled_dir).unwrap();

    let flags = Path::new("../../assets/historical_flags/1900").canonicalize().unwrap();
    println!("cargo:rerun-if-changed={}", flags.display());
    let build_rs_time = modified_time(Path::new("build.rs"));

    let mut chosen: BTreeMap<String, (bool, PathBuf)> = BTreeMap::new();
    for entry in fs::read_dir(&flags).unwrap() {
        let path = entry.unwrap().path();
        let ext = path.extension().and_then(|e| e.to_str());
        let is_svg = match ext {
            Some("svg") => true,
            Some("png") => false,
            _ => continue,
        };
        let key = path.file_stem().unwrap().to_str().unwrap().to_owned();
        println!("cargo:rerun-if-changed={}", path.display());
        match chosen.get(&key) {
            Some((true, _)) if !is_svg => (),
            _ => {
                chosen.insert(key, (is_svg, path));
            }
        }
    }

    let mut svg_opts: Option<resvg::usvg::Options<'static>> = None;
    let mut index = String::from("&[\n");
    let mut vectors = String::from("&[\n");
    for (key, (is_svg, src_path)) in chosen {
        let embed_path = if is_svg {
            vectors.push_str(&format!("    ({key:?}, include_bytes!({src_path:?})),\n"));
            let compiled_path = compiled_dir.join(format!("{key}.png"));
            if !is_fresh(&compiled_path, &src_path, build_rs_time) {
                let opts = svg_opts.get_or_insert_with(|| {
                    let mut opt = resvg::usvg::Options::default();
                    opt.fontdb_mut().load_system_fonts();
                    opt
                });
                render_svg_to_png(&src_path, &compiled_path, opts);
            }
            compiled_path
        } else {
            src_path
        };
        index.push_str(&format!("    ({key:?}, include_bytes!({embed_path:?})),\n"));
    }
    // Some opening flags (including India) are registered as local liveries.
    let liveries = Path::new("../../assets/historical_liveries/1900").canonicalize().unwrap();
    println!("cargo:rerun-if-changed={}", liveries.display());
    let mut files: Vec<_> = fs::read_dir(liveries).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    for path in files {
        if path.extension().and_then(|e| e.to_str()) == Some("svg") {
            let key = path.file_stem().unwrap().to_str().unwrap();
            vectors.push_str(&format!("    ({key:?}, include_bytes!({path:?})),\n"));
        }
    }
    vectors.push(']');
    fs::write(output.join("flag_vectors.rs"), vectors).unwrap();
    index.push(']');
    fs::write(output.join("historical_flags.rs"), index).unwrap();
    game_version::emit(&output);
}
