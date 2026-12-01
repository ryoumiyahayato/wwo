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

impl PoliticalVisuals {
    pub(super) fn bind_historical_flags(&mut self, world: &World) -> io::Result<()> {
        let registry: Registry = serde_json::from_str(FLAGS)?;
        let liveries: Liveries = serde_json::from_str(VISUALS)?;
        let units: Units = serde_json::from_str(UNITS)?;
        let units: BTreeMap<_, _> = units.units.iter().map(|u| (u.id.as_str(), u)).collect();
        let mut report = DiagnosticReport::new("world.political_visuals");
        let mut slots = BTreeMap::new();
        // Keep the released cells of explicitly registered local liveries. Every other row
        // is rebound below, so its old cell is available even if the release used slot 255.
        let reserved: BTreeSet<u8> = self
            .polities
            .iter()
            .filter(|r| liveries.records.contains_key(&r.visual))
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
                let path = format!("res://assets/historical_flags/1900/{id}.png");
                let asset = ASSETS.iter().find(|(key, _)| *key == id);
                if record.render_mode != "source_asset"
                    || record.asset_path != path
                    || asset.is_none()
                {
                    report.push(Diagnostic::error("FLAG_SOURCE_MISSING", "politics.historical", "world.political_visuals",
                        "国旗纹理无法加载", "国旗渲染模式、资源路径或内嵌纹理缺失/不一致")
                        .with_record(id).with_field("asset_path").with_dependency(&path)
                        .with_expected("source_asset 与对应内嵌 PNG")
                        .with_actual(format!("{} / {} / embedded={}", record.render_mode, record.asset_path, asset.is_some()))
                        .embedded("data/world_map/historical/flags_1900.json"));
                    continue;
                }
                asset.map(|(_, bytes)| *bytes)
            };
            self.historical_cells.push((slot, art));
            slots.insert(id.as_str(), slot);
        }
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
            let allowed_livery = row.flag != 0 && territory.is_some_and(|t| t.visual_ids.contains(&row.visual))
                && liveries.records.get(&row.visual).is_some_and(|l| {
                    crate::ui::active(OPENING, &l.valid_from, &l.valid_to)
                        && l.asset_path.as_deref().is_some_and(|asset| {
                            !asset.is_empty()
                                && self.sources.get(&row.visual).is_some_and(|s| s.asset == asset)
                        })
                });
            if allowed_livery
                && unit.is_none_or(|u| u.flag_mode == "controller_identification_flag")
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
            let Some(flag) = registry.records.get(&unit.flag_id) else {
                report.push(Diagnostic::error("POLITICAL_FLAG_MISSING", "politics.historical", "world.political_visuals",
                    "活动地图政体的国旗无法显示", "政治单位 flag_id 未在内嵌国旗表登记")
                    .with_record(&row.id).with_field("flag_id").with_dependency(&unit.flag_id)
                    .with_expected("已登记的国旗，或明确登记的 no_single_standard_flag")
                    .with_actual("缺失")
                    .embedded("data/world_map/historical/political_units_1900.json"));
                continue;
            };
            let Some(&slot) = slots.get(unit.flag_id.as_str()) else {
                report.push(Diagnostic::error("POLITICAL_FLAG_UNAVAILABLE", "politics.historical", "world.political_visuals",
                    "活动地图政体的国旗无法显示", "国旗来源或图集槽位无效，详见对应国旗诊断")
                    .with_record(&row.id).with_field("flag_id").with_dependency(&unit.flag_id)
                    .embedded("data/world_map/historical/political_units_1900.json"));
                continue;
            };
            row.flag = slot;
            row.visual.clone_from(&unit.flag_id);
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
        Ok(())
    }

    pub(crate) fn install_flag_cells(&self, atlas: &mut Raster) -> io::Result<()> {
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
                    let texel = match &image {
                        Some((pixels, iw, left, top, sw, sh, dw, dh)) => {
                            let (ox, oy) = ((w - dw) / 2, (h - dh) / 2);
                            if x >= ox && x < ox + dw && y >= oy && y < oy + dh {
                                let at = 4
                                    * ((top + (y - oy) * sh / dh) * iw + left + (x - ox) * sw / dw);
                                &pixels[at..at + 4]
                            } else {
                                &[0, 0, 0, 0]
                            }
                        }
                        None if (x + y) % 16 < 3 => &[120, 124, 124, 255],
                        None => &[194, 197, 195, 255],
                    };
                    atlas.pixels[at..at + 4].copy_from_slice(texel);
                }
            }
        }
        Ok(())
    }
}
