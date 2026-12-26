//! Read-only daily projections of native simulation state for thematic maps.
//!
//! Weights and visual reach are display assumptions, never simulation modifiers.
//! Missing observations remain missing, rather than becoming reassuring zeroes.
use super::InitialWorld;
use crate::administrative::AdminId;
use serde::Serialize;
use std::{collections::BTreeMap, time::Instant};

#[path = "thematic_overlays/aggregate.rs"]
mod aggregate;
#[cfg(test)]
#[path = "thematic_overlays/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "thematic_overlays/preview_tests.rs"]
mod preview_tests;

pub const UNREST_WEIGHTS: [u16; 5] = [3000, 2500, 1500, 2000, 1000];
pub const MARKET_WEIGHTS: [u16; 6] = [2500, 1000, 2500, 1500, 1500, 1000];
/// Cold full-world projection, excluding world loading, source parsing and JSON export.
/// Debug CI gets a generous CPU-independent ceiling; the release budget is 250 ms.
pub const FULL_MAP_BUDGET_MS: u128 = if cfg!(debug_assertions) { 1500 } else { 250 };

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum ThematicLayer {
    Unrest,
    MarketCapacity,
}

#[derive(Clone, Debug, Serialize)]
pub struct LegendEntry {
    pub label_zh: &'static str,
    pub min_bps: u16,
    pub max_bps: u16,
    pub rgba: [f32; 4],
}

pub const NO_DATA_RGBA: [f32; 4] = [0.42, 0.46, 0.51, 0.18];
pub const NO_DATA_LEGEND: LegendEntry = LegendEntry {
    label_zh: "资料未覆盖",
    min_bps: 0,
    max_bps: 0,
    rgba: NO_DATA_RGBA,
};

const UNREST_LEGEND: [LegendEntry; 5] = [
    LegendEntry { label_zh: "平稳", min_bps: 0, max_bps: 1999, rgba: [0.45, 0.57, 0.48, 0.32] },
    LegendEntry { label_zh: "留意", min_bps: 2000, max_bps: 3999, rgba: [0.69, 0.65, 0.40, 0.48] },
    LegendEntry { label_zh: "紧张", min_bps: 4000, max_bps: 5999, rgba: [0.79, 0.57, 0.27, 0.62] },
    LegendEntry { label_zh: "高危", min_bps: 6000, max_bps: 7999, rgba: [0.77, 0.35, 0.22, 0.73] },
    LegendEntry { label_zh: "严重动荡", min_bps: 8000, max_bps: 10000, rgba: [0.55, 0.20, 0.22, 0.82] },
];
const MARKET_LEGEND: [LegendEntry; 5] = [
    LegendEntry { label_zh: "边缘供给", min_bps: 0, max_bps: 1999, rgba: [0.39, 0.48, 0.58, 0.43] },
    LegendEntry { label_zh: "本地流通", min_bps: 2000, max_bps: 3999, rgba: [0.40, 0.60, 0.62, 0.52] },
    LegendEntry { label_zh: "区域商贸", min_bps: 4000, max_bps: 5999, rgba: [0.64, 0.66, 0.43, 0.60] },
    LegendEntry { label_zh: "活跃市场", min_bps: 6000, max_bps: 7999, rgba: [0.79, 0.66, 0.32, 0.68] },
    LegendEntry { label_zh: "强势枢纽", min_bps: 8000, max_bps: 10000, rgba: [0.25, 0.63, 0.43, 0.77] },
];

pub fn normalize_bps(value: f64) -> u16 {
    if value.is_nan() { 0 } else { value.clamp(0., 10000.).round() as u16 }
}

/// Exactly the same five closed bands as the structured legend, including both endpoints.
pub fn color_for(layer: ThematicLayer, value: f64) -> [f32; 4] {
    let entries = legend_for(layer);
    entries[(usize::from(normalize_bps(value)) / 2000).min(4)].rgba
}

fn legend_for(layer: ThematicLayer) -> &'static [LegendEntry] {
    match layer {
        ThematicLayer::Unrest => &UNREST_LEGEND,
        ThematicLayer::MarketCapacity => &MARKET_LEGEND,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ComponentReadout {
    pub label_zh: &'static str,
    pub value_bps: Option<u16>,
    pub weight_bps: u16,
    pub contribution_bps: u16,
}

fn components<const N: usize>(
    labels: [&'static str; N], values: [Option<u16>; N], weights: [u16; N],
) -> (Vec<ComponentReadout>, Option<u16>, u16) {
    let observed: u16 = values.iter().zip(weights).filter(|(v, _)| v.is_some()).map(|(_, w)| w).sum();
    let sum: u64 = values.iter().zip(weights)
        .map(|(v, w)| u64::from(v.unwrap_or(0).min(10000)) * u64::from(w)).sum();
    let total = (observed > 0).then(|| ((sum + u64::from(observed) / 2) / u64::from(observed)).min(10000) as u16);
    let rows = labels.into_iter().zip(values).zip(weights).map(|((label, value), weight)| {
        let contribution = if observed == 0 { 0 } else {
            u32::from(value.unwrap_or(0).min(10000)) * u32::from(weight) / u32::from(observed)
        };
        ComponentReadout { label_zh: label, value_bps: value.map(|v| v.min(10000)),
            weight_bps: weight, contribution_bps: contribution.min(10000) as u16 }
    }).collect();
    (rows, total, observed)
}

#[derive(Clone, Debug, Serialize)]
pub struct CrisisReadout {
    pub name_zh: String,
    pub cause_zh: String,
    pub opened_day: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct DistrictThematic {
    pub admin_id: AdminId,
    pub name_zh: String,
    pub country_name_zh: String,
    pub coordinates: Option<[f64; 2]>,
    pub unrest_bps: u16,
    pub unrest_observed: bool,
    pub unrest_observed_weight_bps: u16,
    pub market_capacity_bps: Option<u16>,
    pub market_observed_weight_bps: u16,
    pub unrest_rgba: [f32; 4],
    pub market_rgba: [f32; 4],
    pub active_crises: Vec<CrisisReadout>,
    pub main_cause_zh: String,
    pub unrest_components: Vec<ComponentReadout>,
    pub market_components: Vec<ComponentReadout>,
    pub published_unrest_bps: Option<u16>,
    #[serde(skip)]
    pub market_id: Option<String>,
    pub market_name_zh: String,
    pub coverage_bps: Option<u16>,
    pub shortage_bps: Option<u16>,
    pub daily_turnover_centimes: Option<f64>,
    pub active_enterprises: u32,
    pub enterprise_daily_coverage_bps: Option<u16>,
    pub credit_outstanding_centimes: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MarketHub {
    /// Machine join only. Never used as a user-facing fallback.
    pub market_id: String,
    pub name_zh: String,
    pub coordinates: [f64; 2],
    pub admin_id: Option<AdminId>,
    pub capacity_bps: u16,
    pub shortage_bps: u16,
    pub observed_weight_bps: u16,
    pub daily_turnover_centimes: Option<f64>,
    pub active_enterprises: u32,
    pub enterprise_daily_coverage_bps: Option<u16>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SupplyLink {
    pub hub_index: usize,
    pub admin_id: AdminId,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub capacity_bps: u16,
    pub coverage_bps: u16,
}

#[derive(Clone, Debug, Serialize)]
pub struct ThematicSnapshot {
    pub day: i64,
    pub date_zh: String,
    pub districts: Vec<DistrictThematic>,
    pub hubs: Vec<MarketHub>,
    pub supply_links: Vec<SupplyLink>,
    pub notes_zh: Vec<String>,
    #[serde(skip)]
    district_index: BTreeMap<AdminId, usize>,
}

impl ThematicSnapshot {
    pub fn district(&self, id: AdminId) -> Option<&DistrictThematic> {
        self.district_index.get(&id).map(|&i| &self.districts[i])
    }

    pub fn legend(&self, layer: ThematicLayer) -> &'static [LegendEntry] { legend_for(layer) }
    pub fn no_data_legend(&self) -> &'static LegendEntry { &NO_DATA_LEGEND }

    /// Every human-facing label is Chinese. Source IDs remain available only in typed joins.
    pub fn hover(&self, id: AdminId, layer: ThematicLayer) -> Vec<String> {
        let Some(row) = self.district(id) else { return vec!["政区资料未覆盖".into()]; };
        let mut lines = vec![format!("{} · {}", row.country_name_zh, row.name_zh)];
        let (title, value, observed, fields) = match layer {
            ThematicLayer::Unrest => ("综合动荡度", row.unrest_observed.then_some(row.unrest_bps),
                row.unrest_observed_weight_bps, &row.unrest_components),
            ThematicLayer::MarketCapacity => ("政区市场能力", row.market_capacity_bps,
                row.market_observed_weight_bps, &row.market_components),
        };
        lines.push(format!("{title}：{}；已观测权重：{}", value.map(percentage).unwrap_or_else(|| "资料未覆盖".into()), percentage(observed)));
        if layer == ThematicLayer::Unrest {
            lines.push(format!("政区公布动荡度：{}", row.published_unrest_bps.map(percentage).unwrap_or_else(|| "资料未覆盖".into())));
            lines.push(format!("主要压力：{}", row.main_cause_zh));
            for crisis in &row.active_crises {
                lines.push(format!("警示：{}；{}", crisis.name_zh, crisis.cause_zh));
            }
        } else {
            lines.push(format!("所属市场：{}；辐射可达度：{}", row.market_name_zh,
                row.coverage_bps.map(percentage).unwrap_or_else(|| "辐射位置资料未覆盖".into())));
            let shortage_label = if self.day == 0 { "所属市场储粮不足风险" } else { "所属市场供应缺口" };
            lines.push(format!("{shortage_label}：{}", row.shortage_bps.map(percentage).unwrap_or_else(|| "资料未覆盖".into())));
            lines.push(match row.daily_turnover_centimes {
                Some(value) => format!("所属市场日销售收入：{:.0} 货币分", value),
                None if row.market_observed_weight_bps == 0 => "所属市场日销售收入：资料未覆盖".into(),
                None => "所属市场日销售收入：尚未日结".into(),
            });
            lines.push(if row.market_observed_weight_bps == 0 { "所属市场企业与信贷：资料未覆盖".into() } else {
                format!("所属市场活跃企业：{}；信贷本金余额：{} 货币分", row.active_enterprises, row.credit_outstanding_centimes)
            });
            let daily_coverage = match row.enterprise_daily_coverage_bps {
                Some(value) => percentage(value),
                None if row.market_observed_weight_bps == 0 => "资料未覆盖".into(),
                None if self.day == 0 => "尚未日结".into(),
                None => "无可计量产能".into(),
            };
            lines.push(format!("企业日利用率产能覆盖：{daily_coverage}"));
        }
        for field in fields {
            lines.push(format!("{}：{}；权重：{}", field.label_zh,
                field.value_bps.map(percentage).unwrap_or_else(|| "资料未覆盖".into()),
                percentage(field.weight_bps)));
        }
        lines
    }
}

fn percentage(value: u16) -> String { format!("{}.{:02}%", value / 100, value % 100) }

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct CacheStats {
    pub hits: u64,
    pub builds: u64,
    pub last_build_micros: u64,
    pub last_district_count: usize,
}
impl CacheStats {
    pub fn hit_rate(&self) -> f64 {
        let all = self.hits.saturating_add(self.builds);
        if all == 0 { 0. } else { self.hits as f64 / all as f64 }
    }
}

#[derive(Default)]
pub struct ThematicOverlayCache {
    snapshot: Option<ThematicSnapshot>,
    stamp: Option<(i64, usize, u64)>,
    generation: u64,
    stats: CacheStats,
}
impl ThematicOverlayCache {
    /// Call after loading/replacing a world or an explicit same-day state command.
    /// Camera movement, hover, view changes and rendering must not dirty this cache.
    pub fn invalidate(&mut self) { self.generation = self.generation.wrapping_add(1); }
    pub fn snapshot(&self) -> Option<&ThematicSnapshot> { self.snapshot.as_ref() }
    pub fn stats(&self) -> CacheStats { self.stats }
    /// A worker temporarily boxes the world. Stamp the returned projection
    /// with the stable host address after ownership has moved back.
    pub fn publish(&mut self, world: &InitialWorld, mut prepared: Self) {
        self.stats.builds = self.stats.builds.saturating_add(prepared.stats.builds);
        self.stats.last_build_micros = prepared.stats.last_build_micros;
        self.stats.last_district_count = prepared.stats.last_district_count;
        self.snapshot = prepared.snapshot.take();
        self.stamp = Some((world.clock().current_day(), world as *const InitialWorld as usize, self.generation));
    }

    pub fn update(&mut self, world: &InitialWorld) -> bool {
        let stamp = (world.clock().current_day(), world as *const InitialWorld as usize, self.generation);
        if self.stamp == Some(stamp) {
            self.stats.hits = self.stats.hits.saturating_add(1);
            return false;
        }
        let started = Instant::now();
        let snapshot = aggregate::build(world);
        self.stats.last_build_micros = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        self.stats.last_district_count = snapshot.districts.len();
        self.stats.builds = self.stats.builds.saturating_add(1);
        self.snapshot = Some(snapshot);
        self.stamp = Some(stamp);
        true
    }
}

/// Do not leak source IDs, untranslated Latin names or mixed identifier strings into Chinese UI.
fn chinese_name(value: &str, fallback: &str) -> String {
    if value.chars().any(|c| c.is_ascii_alphabetic() || c == '_' || c == ':')
        || !value.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
    { fallback.to_owned() } else { value.to_owned() }
}
