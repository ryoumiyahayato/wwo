use super::{PoliticalVisuals, Raster};
use crate::diagnostics::{Diagnostic, DiagnosticReport};
use crate::world::{World, POLITICAL_OPENING_DATE as OPENING};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const UNITS: &str = include_str!("../../../../data/world_map/historical/political_units_1900.json");
const FLAGS: &str = include_str!("../../../../data/world_map/historical/flags_1900.json");
const VISUALS: &str =
    include_str!("../../../../data/world_map/historical/political_visuals_1900.json");
const ASSETS: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/historical_flags.rs"));

#[derive(Deserialize)]
struct Units {
    units: Vec<Unit>,
}
#[derive(Deserialize)]
struct Unit {
    id: String,
    flag_id: String,
    flag_mode: String,
    controller_id: String,
    valid_from: String,
    valid_to: String,
}
#[derive(Deserialize)]
struct Registry {
    records: BTreeMap<String, Flag>,
}
#[derive(Deserialize)]
struct Flag {
    asset_path: String,
    render_mode: String,
    valid_from: String,
    valid_to: String,
}
#[derive(Deserialize)]
struct Liveries {
    records: BTreeMap<String, Livery>,
    territories: BTreeMap<String, Territory>,
}
#[derive(Deserialize)]
struct Livery {
    asset_path: Option<String>,
    #[serde(default)]
    components: Vec<String>,
    valid_from: String,
    valid_to: String,
}
#[derive(Deserialize)]
struct Territory {
    #[serde(default)]
    visual_ids: Vec<String>,
}
#[derive(Default, Deserialize)]
pub(super) struct Source {
    #[serde(default)]
    asset: String,
}

pub(crate) fn restore_opening_politics(world: &mut World) -> io::Result<()> {
    let units: Units = serde_json::from_str(UNITS)?;
    let by_id: BTreeMap<_, _> = units
        .units
        .into_iter()
        .map(|u| (u.id.clone(), u))
        .collect();
    for polity in &mut world.polities {
        if let Some(unit) = by_id.get(&polity.id) {
            polity.controller_id.clone_from(&unit.controller_id);
            polity.opening_active = Some(crate::ui::active(OPENING, &unit.valid_from, &unit.valid_to));
        }
    }
    Ok(())
}

fn sample_bilinear_rgba(
    pixels: &[u8],
    stride: usize,
    left: usize,
    top: usize,
    sw: usize,
    sh: usize,
    fx: f64,
    fy: f64,
) -> [u8; 4] {
    let fx = fx.clamp(0., (sw.saturating_sub(1)) as f64);
    let fy = fy.clamp(0., (sh.saturating_sub(1)) as f64);
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(sw - 1);
    let y1 = (y0 + 1).min(sh - 1);
    let tx = fx - x0 as f64;
    let ty = fy - y0 as f64;
    let weights = [
        (1. - tx) * (1. - ty),
        tx * (1. - ty),
        (1. - tx) * ty,
        tx * ty,
    ];
    let coords = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
    let mut rgb = [0.0f64; 3];
    let mut alpha_w = 0.0f64;
    let mut alpha_sum = 0.0f64;
    for ((cx, cy), w) in coords.into_iter().zip(weights) {
        let at = 4 * ((top + cy) * stride + left + cx);
        let a = f64::from(pixels[at + 3]);
        alpha_sum += a * w;
        if a > 0. {
            let wa = w * a;
            alpha_w += wa;
            rgb[0] += f64::from(pixels[at]) * wa;
            rgb[1] += f64::from(pixels[at + 1]) * wa;
            rgb[2] += f64::from(pixels[at + 2]) * wa;
        }
    }
    if alpha_w <= 0. {
        return [0, 0, 0, 0];
    }
    [
        (rgb[0] / alpha_w).round().clamp(0., 255.) as u8,
        (rgb[1] / alpha_w).round().clamp(0., 255.) as u8,
        (rgb[2] / alpha_w).round().clamp(0., 255.) as u8,
        alpha_sum.round().clamp(0., 255.) as u8,
    ]
}

// Only artwork constant along an entire axis can be extended past that
// edge without cropping a motif. Determine this once per distinct SVG.
fn stripe_axis(tree: &resvg::usvg::Tree) -> f32 {
    use resvg::tiny_skia::{Pixmap, Transform};
    const W: usize = 96;
    const H: usize = 64;
    let mut sample = Pixmap::new(W as u32, H as u32).unwrap();
    let size = tree.size();
    let tr = Transform::from_scale(W as f32 / size.width(), H as f32 / size.height());
    resvg::render(tree, tr, &mut sample.as_mut());
    let pixels = sample.pixels();
    let (mut vertical, mut horizontal) = (true, true);
    for y in 1..H - 1 {
        for x in 1..W - 1 {
            let p = pixels[y * W + x];
            if p.alpha() != 255 { return 0.; }
            vertical &= p == pixels[W + x];
            horizontal &= p == pixels[y * W + 1];
            if !vertical && !horizontal { return 0.; }
        }
    }
    f32::from(vertical) - f32::from(horizontal)
}

impl PoliticalVisuals {
    pub(super) fn bind_historical_flags(&mut self, world: &World) -> io::Result<()> {
        let registry: Registry = serde_json::from_str(FLAGS)?;
        let liveries: Liveries = serde_json::from_str(VISUALS)?;
        let units: Units = serde_json::from_str(UNITS)?;
        let units: BTreeMap<_, _> = units.units.iter().map(|u| (u.id.as_str(), u)).collect();
        let mut report = DiagnosticReport::new("world.political_visuals");
        let mut slots = BTreeMap::new();
        // Keep the released cells of explicitly registered local liveries (including composite
        // liveries baked into the atlas without a separate standalone PNG asset). Every other row
        // is rebound below, so its old cell is available even if the release used slot 255.
        let reserved: BTreeSet<u8> = self
            .polities
            .iter()
            .filter(|r| r.flag != 0 && liveries.records.contains_key(&r.visual))
            .map(|r| r.flag)
            .collect();
        let mut free = (1..=u8::MAX).filter(|slot| !reserved.contains(slot));
        for (id, record) in &registry.records {
            let Some(slot) = free.next() else {
                report.push(Diagnostic::error("FLAG_ATLAS_FULL", "politics.historical", "world.political_visuals",
                    "国旗无法分配可用图集槽位", "历史国旗数量超过图集容量")
                    .with_record(id).with_field("flag").with_expected("空闲的 1..=255 图集槽位")
                    .embedded("data/world_map/historical/flags_1900.json"));
                continue;
            };
            let art = if record.render_mode == "neutral_hatch" && id == "no_single_standard_flag" {
                None
            } else {
                let png_path = format!("res://assets/historical_flags/1900/{id}.png");
                let svg_path = format!("res://assets/historical_flags/1900/{id}.svg");
                let asset = ASSETS.iter().find(|(key, _)| *key == id);
                if record.render_mode != "source_asset"
                    || (record.asset_path != svg_path && record.asset_path != png_path)
                    || asset.is_none()
                {
                    report.push(Diagnostic::error("FLAG_SOURCE_MISSING", "politics.historical", "world.political_visuals",
                        "国旗纹理无法加载", "国旗渲染模式、资源路径或内嵌纹理缺失/不一致")
                        .with_record(id).with_field("asset_path").with_dependency(&svg_path)
                        .with_expected("source_asset 与对应内嵌矢量/图像资源")
                        .with_actual(format!("{} / {} / embedded={}", record.render_mode, record.asset_path, asset.is_some()))
                        .embedded("data/world_map/historical/flags_1900.json"));
                    continue;
                }
                asset.map(|(_, bytes)| *bytes)
            };
            self.historical_cells.push((slot, art));
            slots.insert(id.as_str(), slot);
        }
        // Cross-period identification only. No change to the 1900 registry, dates or control.
        // Reconstruction of the 1949-56 flag, CC BY-SA 3.0, original SVG and author history:
        // https://commons.wikimedia.org/wiki/File:Flag_of_Bhutan_(1949%E2%80%931956).svg
        // https://creativecommons.org/licenses/by-sa/3.0/
        let bhutan = "bhutan_1949";
        let slot = free.next().ok_or_else(|| io::Error::other("no identification flag slot"))?;
        let art = ASSETS.iter().find(|(id, _)| *id == bhutan)
            .ok_or_else(|| io::Error::other("missing Bhutan identification flag"))?;
        self.historical_cells.push((slot, Some(art.1)));
        for (row, polity) in self.polities.iter_mut().zip(&world.polities) {
            if !polity.active(OPENING) {
                row.flag = 0;
                continue;
            }
            let unit = units
                .get(row.id.as_str())
                .or_else(|| units.get(polity.authority_id.as_str()));
            let territory = liveries
                .territories
                .get(&row.id)
                .or_else(|| liveries.territories.get(&polity.authority_id));
            let allowed_livery = row.flag != 0
                && liveries.records.get(&row.visual).is_some_and(|l| {
                    crate::ui::active(OPENING, &l.valid_from, &l.valid_to)
                        && match l.asset_path.as_deref() {
                            Some(asset) if !asset.is_empty() => {
                                territory.is_some_and(|t| t.visual_ids.contains(&row.visual))
                                    && self.sources.get(&row.visual).is_some_and(|s| s.asset == asset)
                            }
                            _ => {
                                territory.is_some_and(|t| t.visual_ids.contains(&row.visual))
                                    || unit.is_some_and(|u| u.flag_id == "no_single_standard_flag")
                            }
                        }
                });
            if allowed_livery
                && unit.is_none_or(|u| {
                    u.flag_mode == "controller_identification_flag"
                        || u.flag_id == "no_single_standard_flag"
                })
            {
                continue;
            }
            let Some(unit) = unit else {
                report.push(Diagnostic::error("POLITICAL_UNIT_MISSING", "politics.historical", "world.political_visuals",
                    "活动地图政体缺少政治身份与国旗归属", "政体及其 authority_id 均无内嵌政治单位，也无合法地方纹章覆盖")
                    .with_record(&row.id).with_field("political_unit")
                    .with_dependency(if polity.authority_id.is_empty() { &row.id } else { &polity.authority_id })
                    .with_expected("已登记的政治单位，或明确登记且有资源的地方纹章")
                    .with_actual("缺失")
                    .embedded("data/world_map/historical/political_units_1900.json"));
                continue;
            };
            if row.id == "kingdom_of_bhutan" && unit.flag_id == "no_single_standard_flag" {
                row.flag = slot;
                row.visual = bhutan.into();
                row.scale = [1., 1.];
                continue;
            }
            let resolved_flag_id = if unit.flag_id == "no_single_standard_flag" {
                match row.id.as_str() {
                    "austria_hungary" => "austria_hungary_civil_1869",
                    "sweden_norway_union" => "sweden_norway_union_1844",
                    "cuba_occupation_1900" => "us_1896_45_star",
                    "cshapes_gw_625" => "egypt_1882",
                    "trucial_states" | "cshapes_gw_781" => "uk_union_1801",
                    _ => unit.flag_id.as_str(),
                }
            } else {
                unit.flag_id.as_str()
            };
            let Some(flag) = registry.records.get(resolved_flag_id) else {
                report.push(Diagnostic::error("POLITICAL_FLAG_MISSING", "politics.historical", "world.political_visuals",
                    "活动地图政体的国旗无法显示", "政治单位 flag_id 未在内嵌国旗表登记")
                    .with_record(&row.id).with_field("flag_id").with_dependency(resolved_flag_id)
                    .with_expected("已登记的国旗，或明确登记的 no_single_standard_flag")
                    .with_actual("缺失")
                    .embedded("data/world_map/historical/political_units_1900.json"));
                continue;
            };
            let Some(&slot) = slots.get(resolved_flag_id) else {
                report.push(Diagnostic::error("POLITICAL_FLAG_UNAVAILABLE", "politics.historical", "world.political_visuals",
                    "活动地图政体的国旗无法显示", "国旗来源或图集槽位无效，详见对应国旗诊断")
                    .with_record(&row.id).with_field("flag_id").with_dependency(resolved_flag_id)
                    .embedded("data/world_map/historical/political_units_1900.json"));
                continue;
            };
            row.flag = slot;
            row.visual = resolved_flag_id.to_owned();
            // The source records attest these three flags at opening but do not give an exact start day.
            row.valid_from = if flag.valid_from.starts_with("before-") {
                OPENING.into()
            } else {
                flag.valid_from.clone()
            };
            row.valid_to.clone_from(&flag.valid_to);
            if row.scale == [0., 0.] {
                row.scale = [1., 1.];
            }
        }
        if report.has_errors() { return Err(report.into_io()); }
        // A local display ID can alias a differently named historical SVG.
        let mut sizes = BTreeMap::new();
        for row in &mut self.polities {
            let livery = liveries.records.get(&row.visual);
            let key = match livery.map(|l| l.components.as_slice()) {
                Some([single]) => single.as_str(),
                _ => livery.and_then(|l| l.asset_path.as_deref())
                    .and_then(|p| std::path::Path::new(p).file_stem()?.to_str())
                    .unwrap_or(&row.visual),
            };
            if let Some((i, (_, bytes))) = super::FLAG_VECTORS.iter().enumerate().find(|(_, (id, _))| *id == key) {
                if let std::collections::btree_map::Entry::Vacant(entry) = sizes.entry(i) {
                    let tree = resvg::usvg::Tree::from_data(bytes, &Default::default())
                        .map_err(|e| io::Error::other(format!("{}: {e}", row.visual)))?;
                    let size = tree.size();
                    // The transparent notch between the pennants must not
                    // occupy the entire centre of a narrow land component.
                    let pennant = key == "nepal_historical_pennants";
                    entry.insert([(i + 1) as f32, size.width() / size.height(), f32::from(pennant), stripe_axis(&tree)]);
                }
                row.vector = sizes[&i];
            }
        }
        Ok(())
    }

    pub(crate) fn resize_atlas(atlas: &Raster, target_size: [u32; 2]) -> Raster {
        if atlas.size == target_size {
            return Raster { size: atlas.size, pixels: atlas.pixels.clone() };
        }
        let [old_aw, old_ah] = atlas.size.map(|n| n as usize);
        let [new_aw, new_ah] = target_size.map(|n| n as usize);
        let (old_cw, old_ch) = (old_aw / 16, old_ah / 16);
        let (new_cw, new_ch) = (new_aw / 16, new_ah / 16);
        let mut scaled = vec![0u8; new_aw * new_ah * 4];
        for slot in 0..256usize {
            let ox = (slot % 16) * old_cw;
            let oy = (slot / 16) * old_ch;
            let nx = (slot % 16) * new_cw;
            let ny = (slot / 16) * new_ch;
            let any_ink = (0..old_ch).any(|y| {
                let start = 4 * ((oy + y) * old_aw + ox);
                atlas.pixels[start..start + old_cw * 4].chunks_exact(4).any(|px| px[3] != 0)
            });
            if !any_ink {
                continue;
            }
            for y in 0..new_ch {
                let fy = (y as f64 + 0.5) * old_ch as f64 / new_ch as f64 - 0.5;
                for x in 0..new_cw {
                    let fx = (x as f64 + 0.5) * old_cw as f64 / new_cw as f64 - 0.5;
                    let px = sample_bilinear_rgba(&atlas.pixels, old_aw, ox, oy, old_cw, old_ch, fx, fy);
                    let dst = 4 * ((ny + y) * new_aw + nx + x);
                    scaled[dst..dst + 4].copy_from_slice(&px);
                }
            }
        }
        Raster { size: target_size, pixels: scaled }
    }

    pub(crate) fn install_flag_cells(&self, atlas: &mut Raster) -> io::Result<()> {
        const TARGET_ATLAS_SIZE: [u32; 2] = [8192, 4096];
        if atlas.size[0] < TARGET_ATLAS_SIZE[0] || atlas.size[1] < TARGET_ATLAS_SIZE[1] {
            let new_size = [atlas.size[0].max(TARGET_ATLAS_SIZE[0]), atlas.size[1].max(TARGET_ATLAS_SIZE[1])];
            *atlas = Self::resize_atlas(atlas, new_size);
        }
        let [aw, ah] = atlas.size.map(|n| n as usize);
        let (w, h) = (aw / 16, ah / 16);
        for &(slot, source) in &self.historical_cells {
            let origin = ((usize::from(slot) % 16) * w, (usize::from(slot) / 16) * h);
            let image = if let Some(bytes) = source {
                let mut reader = png::Decoder::new(bytes).read_info()?;
                let mut data = vec![0; reader.output_buffer_size()];
                let info = reader.next_frame(&mut data)?;
                if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight
                {
                    return Err(io::Error::other("historical flag must be RGBA8"));
                }
                let (iw, ih) = (info.width as usize, info.height as usize);
                let (mut left, mut top, mut right, mut bottom) = (iw, ih, 0, 0);
                for (i, rgba) in data[..info.buffer_size()].chunks_exact(4).enumerate() {
                    if rgba[3] != 0 {
                        let (x, y) = (i % iw, i / iw);
                        left = left.min(x);
                        right = right.max(x + 1);
                        top = top.min(y);
                        bottom = bottom.max(y + 1);
                    }
                }
                if right <= left || bottom <= top {
                    return Err(io::Error::other("empty historical flag source"));
                }
                let (sw, sh) = (right - left, bottom - top);
                let scale = (w as f64 / sw as f64).min(h as f64 / sh as f64);
                let dw = (sw as f64 * scale).round().clamp(1., w as f64) as usize;
                let dh = (sh as f64 * scale).round().clamp(1., h as f64) as usize;
                Some((data, iw, left, top, sw, sh, dw, dh))
            } else {
                None
            };
            for y in 0..h {
                for x in 0..w {
                    let at = 4 * ((origin.1 + y) * aw + origin.0 + x);
                    let texel: [u8; 4] = match &image {
                        Some((pixels, iw, left, top, sw, sh, dw, dh)) => {
                            let (ox, oy) = ((w - dw) / 2, (h - dh) / 2);
                            if x >= ox && x < ox + dw && y >= oy && y < oy + dh {
                                if *sw == *dw && *sh == *dh {
                                    let src = 4 * ((top + (y - oy)) * iw + left + (x - ox));
                                    pixels[src..src + 4].try_into().unwrap()
                                } else {
                                    let fx = ((x - ox) as f64 + 0.5) * (*sw as f64 / *dw as f64) - 0.5;
                                    let fy = ((y - oy) as f64 + 0.5) * (*sh as f64 / *dh as f64) - 0.5;
                                    sample_bilinear_rgba(pixels, *iw, *left, *top, *sw, *sh, fx, fy)
                                }
                            } else {
                                [0, 0, 0, 0]
                            }
                        }
                        None if (x + y) % 24 < 4 => [120, 124, 124, 255],
                        None => [194, 197, 195, 255],
                    };
                    atlas.pixels[at..at + 4].copy_from_slice(&texel);
                }
            }
        }
        Ok(())
    }

    /// Returns a map-rendering copy of the flag atlas where every rectangular flag cell's
    /// opaque edges are extended to fill its entire cell. This lets `globe.wgsl` clamp UVs
    /// without slicing non-2:1 territories to bare terrain, while leaving the original atlas
    /// untouched for HUD flag icons.
    pub(crate) fn extend_flag_cells(atlas: &Raster) -> Raster {
        let [aw, ah] = atlas.size.map(|n| n as usize);
        let (w, h) = (aw / 16, ah / 16);
        let mut out = Raster { size: atlas.size, pixels: atlas.pixels.clone() };
        if w == 0 || h == 0 {
            return out;
        }
        for slot in 1..=u8::MAX {
            let origin = ((usize::from(slot) % 16) * w, (usize::from(slot) / 16) * h);
            let bounds = |threshold: u8| {
                let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
                for y in 0..h {
                    for x in 0..w {
                        let at = 4 * ((origin.1 + y) * aw + origin.0 + x);
                        if atlas.pixels[at + 3] >= threshold {
                            left = left.min(x);
                            right = right.max(x + 1);
                            top = top.min(y);
                            bottom = bottom.max(y + 1);
                        }
                    }
                }
                (left < right && top < bottom).then_some((left, top, right, bottom))
            };
            let Some((left, top, right, bottom)) = bounds(240).or_else(|| bounds(128)) else {
                continue;
            };
            let mut opaque = 0usize;
            for y in top..bottom {
                for x in left..right {
                    let at = 4 * ((origin.1 + y) * aw + origin.0 + x);
                    if atlas.pixels[at + 3] >= 128 {
                        opaque += 1;
                    }
                }
            }
            if opaque * 10 < (right - left) * (bottom - top) * 9 {
                continue;
            }
            for y in 0..h {
                let sy = y.clamp(top, bottom - 1);
                for x in 0..w {
                    let dst = 4 * ((origin.1 + y) * aw + origin.0 + x);
                    if x >= left && x < right && y >= top && y < bottom && atlas.pixels[dst + 3] >= 240 {
                        out.pixels[dst + 3] = 255;
                        continue;
                    }
                    let sx = x.clamp(left, right - 1);
                    let src = 4 * ((origin.1 + sy) * aw + origin.0 + sx);
                    out.pixels[dst..dst + 3].copy_from_slice(&atlas.pixels[src..src + 3]);
                    out.pixels[dst + 3] = 255;
                }
            }
        }
        out
    }
}
