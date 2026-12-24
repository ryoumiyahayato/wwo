//! Read-only district card over the existing administrative pick.
use crate::{
    administrative::{AdminId, AdminState},
    formal_ui::Display,
    overlay::Mesh,
    skin1900,
    ui::{Action, Hit, Ink},
    world::{Admin, World},
};
use std::collections::BTreeMap;
use wwo_map_lab::{display_names, formal_bootstrap::InitialWorld, formal_clock::MINUTES_PER_DAY};

#[derive(Default)]
struct Plants {
    operating: usize,
    stopped: usize,
    pending: usize,
}

struct Reading {
    minute: i64,
    source: String,
    good: String,
    name: String,
    gap: f64,
}

#[derive(Default)]
pub(super) struct Cache {
    day: Option<i64>,
    polities: BTreeMap<String, usize>,
    plants: BTreeMap<AdminId, Plants>,
    totals: BTreeMap<String, i64>,
    has_shift: bool,
    residents: BTreeMap<AdminId, Option<u64>>,
    reports: BTreeMap<String, Option<Reading>>,
    viewer: Option<(bool, String)>,
    minute: i64,
}

impl Cache {
    fn update(&mut self, world: &InitialWorld, id: AdminId, observer: bool) {
        let day = world.clock().current_day();
        if world.macro_economy().last_settlement_hour() != day * 24 { return; }
        if self.day != Some(day) {
            let consecutive = self.day == Some(day - 1);
            self.day = Some(day);
            self.plants.clear();
            self.residents.clear();
            self.reports.clear();
            // The shift ledger partitions the day's roster into production or
            // a dated stop. Legacy saves can lack that entire attribution book.
            // Prefer a one-day difference where both closes were observed.
            let stops = world.stopped_plant_attributions();
            let dated = !stops.is_empty() && stops.values().all(|stop| stop.day == day);
            self.has_shift = day > 0 && (dated || consecutive);
            let previous = std::mem::take(&mut self.totals);
            for (plant, total) in world.industrial_plants() {
                let firm = plant.firm();
                if self.has_shift {
                    let counts = self.plants.entry(plant.district_id).or_default();
                    let prior = previous.get(&firm).filter(|_| consecutive);
                    if stops.get(&firm).is_some_and(|stop| stop.day == day) {
                        counts.stopped += 1;
                    } else if prior.is_some_and(|&n| total > n) {
                        counts.operating += 1;
                    } else if prior.is_some_and(|&n| total == n) {
                        counts.stopped += 1;
                    } else if dated && prior.is_none() && total > 0 {
                        // Known closed roster and no stop. A new installation
                        // with no batches has not yet gone through settlement.
                        counts.operating += 1;
                    } else {
                        counts.pending += 1;
                    }
                }
                self.totals.insert(firm, total);
            }
            // A district may receive residents from several catchments. Use the
            // precomputed district breakdown, never the entire market's headcount.
            for unit in world.population_units().keys() {
                if let Some(counts) = world.resident_counts_by_district(unit) {
                    for (district, n) in counts {
                        if n > 0 { *self.residents.entry(district).or_default().get_or_insert(0) += n; }
                    }
                }
            }
        }
        self.residents.entry(id).or_insert_with(|| world.district_population_readout(id).residents);
        let minute = world.clock().snapshot().total_minutes;
        let station = if observer { "" } else { world.player_current_place().unwrap_or("") };
        if self.viewer.as_ref().is_none_or(|(old, place)| *old != observer || place != station) {
            self.viewer = Some((observer, station.to_owned()));
            self.reports.clear();
        } else if !observer && minute != self.minute {
            // A distant dispatch can arrive during the day. Current publications
            // cannot change until the next close.
            self.reports.retain(|_, report| report.as_ref().is_some_and(|r| r.minute / MINUTES_PER_DAY == day));
        }
        self.minute = minute;
        let Some(market) = world.administration().get(id).and_then(|a| a.market_id.as_deref()) else { return };
        if !self.reports.contains_key(market) {
            self.reports.insert(market.to_owned(), shortage(world, id, market, observer));
        }
    }

    pub(super) fn draw(&mut self, ui: &Display<'_>, map: &World, area: &Admin, state: Option<&AdminState>,
        owner: Option<usize>, observer: bool, hits: &[Hit], layers: &mut Vec<(Mesh, Ink)>) {
        let Some(rect) = position(ui, hits) else { return };
        let skin = ui.skin;
        let missing = skin.choose("暂无资料", "Unavailable");
        let region = skin.division_name(area);
        let id = area.admin_id;
        let state = id.and_then(|id| ui.written_world?.administration().get(id)).or(state);
        let legal = state.and_then(|row| row.legal_polity_id.as_deref());
        if self.polities.is_empty() {
            self.polities.extend(map.polities.iter().enumerate().map(|(i, p)| (p.id.clone(), i)));
        }
        let country = legal.map(|id| id.strip_prefix("state:").unwrap_or(id))
            .and_then(|id| map.polities.get(*self.polities.get(id)?))
            .or_else(|| owner.and_then(|i| map.polities.get(i)))
            .or_else(|| map.admin_parent(area))
            .map(|p| skin.country_name(p)).filter(|name| !name.is_empty()).unwrap_or(missing);
        if let (Some(world), Some(id)) = (ui.written_world, id) { self.update(world, id, observer); }
        let residents = id.and_then(|id| self.residents.get(&id).copied().flatten())
            .map(grouped).unwrap_or_else(|| missing.into());
        let plants = if id.is_none() || self.day.is_none() {
            missing.to_owned()
        } else if !self.has_shift {
            if self.day == Some(0) { skin.choose("尚未日结", "Before first close").into() }
            else { skin.choose("缺少班次记录", "Shift data unavailable").into() }
        } else {
            let empty = Plants::default();
            let row = id.and_then(|id| self.plants.get(&id)).unwrap_or(&empty);
            let mut text = format!("{} {}   /   {} {}", skin.choose("开工", "Active"), row.operating,
                skin.choose("停产", "Stopped"), row.stopped);
            if row.pending > 0 { text.push_str(&format!("  ·  {} {}", skin.choose("待结算", "Pending"), row.pending)); }
            text
        };
        let market = state.and_then(|row| row.market_id.as_deref());
        let report = market.and_then(|key| self.reports.get(key)?.as_ref());
        let (item, note) = if let Some(reading) = report {
            let item = if reading.gap > 0. {
                let name = display_names::entity_or("commodities", &reading.good, &reading.name, skin.english());
                let pct = reading.gap * 100.;
                if pct < 0.01 { format!("{name}  <0.01%") } else { format!("{name}  {pct:.2}%") }
            } else { skin.choose("无需求缺口", "No unmet demand").into() };
            let age = (self.minute - reading.minute) / MINUTES_PER_DAY;
            let scope = if Some(reading.source.as_str()) == market { skin.choose("所属市场", "Local market") }
                else { skin.choose("主市场通报", "Main market report") };
            let mut note = format!("{scope} · {}", skin.choose("未满足量 / 需求量", "Unmet / demand"));
            if age > 0 {
                note.push_str(&if skin.english() { format!(" · {age}d ago") } else { format!(" · {age} 日前") });
            }
            (item, note)
        } else {
            let reason = if !observer && market.is_some() { skin.choose("尚无已送达行情", "No reports received") }
                else { skin.choose("暂无市场行情", "No market report") };
            (missing.to_owned(), reason.to_owned())
        };
        let note = if ui.written_world.is_none() {
            format!("{} · {note}", skin.choose("更新中", "Refreshing"))
        } else { note };
        let labels = [
            (skin.choose("所属国", "Country"), country),
            (skin.choose("常住人口", "Residents"), residents.as_str()),
            (skin.choose("日结工厂", "Factories"), plants.as_str()),
            (skin.choose("最紧缺", "Top shortage"), item.as_str()),
        ];
        let [x, y, w, h] = rect;
        let theme = skin1900::palette();
        let (mut fill, mut text) = (Mesh::default(), Mesh::default());
        skin1900::panel(&mut fill, rect);
        skin1900::rule(&mut fill, x + 12., y + 34., w - 24.);
        let mut line = |value: &str, left: f32, top: f32, width: f32, ink| {
            let scale = ((width - 1.) / skin.width(value, 0).max(1.)).min(1.);
            skin.text_scaled(&mut text, value, 0, [left, top + 8. * (1. - scale), width], ink, scale, false);
        };
        line(if region.is_empty() { missing } else { region }, x + 12., y + 8., w - 24., theme.gold);
        let tag = if skin.english() { 111. } else { 81. };
        for (index, (label, value)) in labels.into_iter().enumerate() {
            let top = y + 41. + index as f32 * 24.;
            line(label, x + 12., top, tag - 6., theme.muted);
            line(value, x + 12. + tag, top, w - 24. - tag, if index == 3 { theme.gold } else { theme.ivory });
        }
        line(&note, x + 12., y + h - 27., w - 24., theme.muted);
        layers.extend([(fill, Ink::Solid), (text, Ink::HudText)]);
    }
}

fn shortage(world: &InitialWorld, id: AdminId, market: &str, observer: bool) -> Option<Reading> {
    // Domestic books share one catalogue. Only compare reported goods with
    // positive demand, since tonnes and manufactured units cannot be ranked directly.
    let goods = &world.macro_economy().markets().values().next()?.commodities;
    let mut best: Option<Reading> = None;
    for good in goods.keys() {
        let (source, minute, demand, unmet) = if observer {
            let Some(q) = world.market_quote_snapshot(market, market, good) else { continue };
            (market, q.observed_minute, q.demand, q.unmet)
        } else {
            let Some((source, q)) = world.administrative_market_report(id, good) else { continue };
            (source, q.observed_minute, q.demand_units_per_day, q.unmet_units_per_day)
        };
        if demand <= 0. { continue; }
        let gap = unmet / demand;
        if best.as_ref().is_none_or(|old| gap > old.gap) {
            let name = world.macro_economy().commodity_info(good).map_or(good.as_str(), |g| g.0);
            best = Some(Reading { minute, source: source.into(), good: good.clone(), name: name.into(), gap });
        }
    }
    best
}

fn grouped(n: u64) -> String {
    let raw = n.to_string();
    let mut out = String::new();
    for (index, ch) in raw.char_indices() {
        if index > 0 && (raw.len() - index) % 3 == 0 { out.push(','); }
        out.push(ch);
    }
    out
}

fn position(ui: &Display<'_>, hits: &[Hit]) -> Option<[f32; 4]> {
    let [width, height] = ui.size.map(|n| n as f32);
    let [px, py] = ui.cursor.map(|n| n as f32);
    let w = (width - 16.).min(if ui.skin.english() { 370. } else { 324. });
    let h = 165.;
    if w < 222. || height < h + 16. { return None; }
    let mut best = None;
    let mut score = f32::INFINITY;
    for left in [px + 18., px - w - 18., px - w * 0.5] {
        for top in [py + 17., py - h - 17., py - h * 0.5] {
            let x = left.clamp(8., width - w - 8.);
            let y = top.clamp(8., height - h - 8.);
            if x <= px && px <= x+w && y <= py && py <= y+h { continue; }
            let overlap: f32 = hits.iter().filter(|hit| matches!(hit.action, Action::Floating(_)))
                .map(|hit| {
                    let [a,b,c,d] = hit.area;
                    ((a+c).min(x+w) - a.max(x)).max(0.) * ((b+d).min(y+h) - b.max(y)).max(0.)
                }).sum();
            if overlap < score { score = overlap; best = Some([x, y, w, h]); }
            if overlap == 0. { return best; }
        }
    }
    best
}
