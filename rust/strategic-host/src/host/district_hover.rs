//! Read-only district card over the existing administrative pick.
use crate::{
    administrative::{AdminId, AdminState},
    formal_ui::{Command, Display},
    overlay::Mesh,
    skin1900,
    ui::{floating::Kind, Action, Hit, Ink},
    world::{Admin, World},
};
use std::{collections::BTreeMap, sync::OnceLock};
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
    last_side: Option<[bool; 2]>,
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
        owner: Option<usize>, sheet: Option<&crate::thematic_map::atlas::Sheet>,
        observer: bool, reference: Option<[f32; 4]>, stations:&[[f32;4]], hits: &[Hit], layers: &mut Vec<(Mesh, Ink)>) {
        let freight=sheet.is_none() && (!stations.is_empty() || hits.iter().any(|hit|
            matches!(hit.action,Action::Floating(Kind::Logistics | Kind::LogisticsLegend))));
        let Some(rect) = position(ui, reference, stations, hits, &mut self.last_side, sheet.is_some(), freight) else { return };
        let skin = ui.skin;
        let missing = skin.choose("暂无资料", "Unavailable");
        let region = district_display_name(skin, area);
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
        if let Some(sheet) = sheet {
            use crate::thematic_map::atlas::Topic;
            let [x,y,w,h] = rect;
            let p = skin1900::palette();
            let (mut fill, mut text) = (Mesh::default(), Mesh::default());
            // A short pointer on the nearest edge, never a line across the map.
            let [px,py]=ui.cursor.map(|v| v as f32);
            let (dx,dy)=(px-px.clamp(x,x+w),py-py.clamp(y,y+h));
            let vertical=dy.abs()>dx.abs();
            let base=if vertical {
                [px.clamp(x+13.,x+w-13.),py.clamp(y,y+h)]
            } else {
                [px.clamp(x,x+w),py.clamp(y+13.,y+h-13.)]
            };
            let delta=[px-base[0],py-base[1]];
            let distance=delta[0].hypot(delta[1]);
            if (18.0..=60.0).contains(&distance) && dx.abs().max(dy.abs())>=16. {
                let tip=[base[0]+delta[0]*11./distance,base[1]+delta[1]*11./distance];
                let [a,b]=if vertical {[5.,0.]} else {[0.,5.]};
                fill.shape(&[[base[0]-a,base[1]-b],tip,[base[0]+a,base[1]+b]],p.gold);
            }
            skin1900::panel(&mut fill, rect);
            let reading = id.and_then(|id| sheet.read(id));
            let color = reading.map_or(crate::thematic_map::atlas::UNKNOWN, |r| sheet.reading_color(r));
            let value = reading.map_or(missing, |r| &r.value);
            let larger = if reading.is_none() && sheet.topic==crate::thematic_map::atlas::Topic::Residents {
                id.and_then(|id|ui.written_world?.atlas_parent_population(id))
                    .map(|(name,n)| if skin.english() {format!("Parent account · {name}  {n} people")}
                        else {format!("上级统计范围 · {name}  {n} 人")})
            } else {None};
            // Numeric market notes start with the market label and may also
            // carry a modelling qualifier. Markets itself uses a capacity note.
            let market = reading.filter(|_| sheet.topic.market_snapshot() && sheet.topic!=Topic::Markets)
                .map(|r| r.note.as_str()).filter(|s| {
                    let name=s.split(" · ").next().unwrap_or("").trim();
                    !name.is_empty() && !name.contains("译名待补")
                        && !(name.ends_with('°') && name.starts_with(skin.choose("市场 ", "Market ")))
                }).map(|name| format!("{} · {name}",skin.choose("所属市场","Local market")));
            let source = if market.is_some() && sheet.topic!=Topic::Reach {
                skin.choose("经济汇总","Economic accounts")
            } else { sheet.topic.source(skin.english()) };
            let note = market.as_deref().or_else(||reading.map(|r| r.note.as_str()).filter(|s| !s.is_empty()))
                .or(larger.as_deref()).or_else(||reading.is_none().then_some(sheet.unavailable))
                .or(sheet.reference.as_deref()).unwrap_or("");
            skin.tab_label(&mut text, &format!("{country} · {region}"), [x+8., y+5., w-16., 25.], p.gold);
            skin1900::rule(&mut fill, x+12., y+33., w-24.);
            fill.rect(x+13., y+46., 15., 15., color);
            let title = format!("{}    {value}", sheet.topic.title(skin.english()));
            skin.tab_label(&mut text, &title, [x+31., y+40., w-41., 26.], p.ivory);
            skin.tab_label(&mut text, note, [x+8., y+71., w-16., 25.], p.ivory);
            skin1900::rule(&mut fill, x+12., y+102., w-24.);
            skin.tab_label(&mut text, source, [x+8., y+108., w-16., 25.], p.muted);
            skin.tab_label(&mut text, &sheet.date, [x+8., y+h-37., w-16., 25.], p.gold);
            layers.extend([(fill, Ink::Solid), (text, Ink::HudText)]);
            return;
        }
        if let (Some(world), Some(id)) = (ui.written_world, id) { self.update(world, id, observer); }
        let residents = id.and_then(|id| self.residents.get(&id).copied().flatten())
            .map(|n| format!("{}{}", grouped(n), skin.choose(" 人", " people"))).unwrap_or_else(|| missing.into());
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
            let scope = if Some(reading.source.as_str()) == market { skin.choose("所属市场", "Local market") }
                else { skin.choose("主市场通报", "Main market report") };
            let freight_scope=freight.then(||format!("{scope} · {}",skin.choose("已报各品种","Reported goods")));
            let scope=freight_scope.as_deref().unwrap_or(scope);
            let item = if reading.gap > 0. {
                let name = display_names::entity_or("commodities", &reading.good, &reading.name, skin.english());
                let pct = reading.gap * 100.;
                let rate = if pct < 0.01 { "<0.01%".to_owned() } else { format!("{pct:.2}%") };
                if freight && skin.english() { format!("{scope} · {name} gap {rate}") }
                else if skin.english() { format!("{scope} · {name} shortfall {rate}") }
                else { format!("{scope} · {name}缺口率 {rate}") }
            } else { format!("{scope} · {}", skin.choose("无需求缺口", "No unmet demand")) };
            let age = (self.minute - reading.minute) / MINUTES_PER_DAY;
            let mut note = if freight {
                skin.choose("需求>0 · 未满足量/需求量最高","Max unmet/demand (demand > 0)")
            } else {
                skin.choose("有需求品种中最高 · 未满足量 / 需求量", "Highest unmet / demand (demand > 0)")
            }.to_owned();
            if age > 0 {
                note.push_str(&if skin.english() { format!(" · {age}d ago") } else { format!(" · {age} 日前") });
            }
            (item, note)
        } else {
            let reason = if market.is_none() { skin.choose("暂无所属市场资料", "Market unavailable") }
                else { skin.choose("暂无有效需求记录", "No reported positive demand") };
            (format!("{} · {missing}", skin.choose("市场行情", "Market report")), reason.to_owned())
        };
        let note = if ui.written_world.is_none() {
            format!("{} · {note}", skin.choose("更新中", "Refreshing"))
        } else { note };
        let labels = [
            (skin.choose("所属国", "Country"), country),
            (skin.choose("本区常住人口", "District residents"), residents.as_str()),
            (skin.choose("日结工厂", "Factories"), plants.as_str()),
        ];
        let [x, y, w, h] = rect;
        let theme = skin1900::palette();
        let (mut fill, mut text) = (Mesh::default(), Mesh::default());
        let region=if region.is_empty() {missing} else {region};
        let title=freight.then(||format!("{} · {region}",skin.choose("指针下政区","District under cursor")));
        let heading=title.as_deref().unwrap_or(region);
        if h == FREIGHT_STRIP {
            // Keep the district results distinct from the market-wide comparison.
            let population=format!("{}  {residents}",skin.choose("本区常住人口","Residents"));
            let factories=format!("{}  {plants}",labels[2].0);
            fill.rect(x,y,w,h,theme.shade);
            fill.rect(x,y,3.,h,theme.line);
            fill.rect(x+8.,y+40.,w-16.,1.,theme.line);
            let mut row=|top:f32,left:&str,right:&str,ink,second| {
                let a=skin.width(left,0)+2.;
                let b=skin.width(right,0)+2.;
                let gap=if right.is_empty() {0.} else {12.};
                let scale=((w-20.-gap)/(a+b)).min(1.);
                let baseline=(y+top+9.*(1.-scale)).round();
                skin.text_scaled(&mut text,left,0,[x+10.,baseline,a*scale],ink,scale,false);
                if !right.is_empty() {
                    skin.text_scaled(&mut text,right,0,[x+w-10.,baseline,b*scale],second,scale,true);
                }
            };
            row(1.,heading,country,theme.ivory,theme.muted);
            row(20.,&factories,&population,theme.muted,theme.muted);
            row(41.,&item,&note,theme.ivory,theme.muted);
            layers.extend([(fill,Ink::Solid),(text,Ink::HudText)]);
            return;
        }
        skin1900::panel(&mut fill, rect);
        skin1900::rule(&mut fill, x + 12., y + 34., w - 24.);
        skin1900::rule(&mut fill, x + 12., y + 112., w - 24.);
        let mut line = |value: &str, left: f32, top: f32, width: f32, ink| {
            let scale = ((width - 1.) / skin.width(value, 0).max(1.)).min(1.);
            skin.text_scaled(&mut text, value, 0, [left, top + 8. * (1. - scale), width], ink, scale, false);
        };
        line(heading, x + 12., y + 8., w - 24., if freight {theme.ivory} else {theme.gold});
        let tag = if skin.english() { 111. } else { 81. };
        for (index, (label, value)) in labels.into_iter().enumerate() {
            let top = y + 41. + index as f32 * 24.;
            let tag = if index == 1 { (skin.width(label, 0) + 9.).min((w - 24.) * 0.49) } else { tag };
            line(label, x + 12., top, tag - 6., theme.muted);
            line(value, x + 12. + tag, top, w - 24. - tag, theme.ivory);
        }
        line(&item, x + 12., y + 119., w - 24., if freight {theme.ivory} else {theme.gold});
        line(&note, x + 12., y + h - 33., w - 24., theme.muted);
        layers.extend([(fill, Ink::Solid), (text, Ink::HudText)]);
    }
}

// Modern reference districts can be split by the historical political boundaries.
// Only retain the source IDs and Chinese labels. Serde skips the geometry.
pub(crate) fn district_display_name<'a>(skin: &'a crate::formal_ui::Skin, area: &'a Admin) -> &'a str {
    let region = skin.division_name(area);
    if !skin.english() && display_names::safe_label(region, false, "").is_empty() {
        return reference_name(&area.id).unwrap_or(region);
    }
    region
}

fn reference_name(id: &str) -> Option<&'static str> {
    let source = id.strip_prefix("modern_admin1_fallback:")?.split(':').next()?;
    #[derive(serde::Deserialize)]
    struct Region { id: Option<String>, name_zh: Option<String> }
    #[derive(serde::Deserialize)]
    struct Catalogue { regions: Vec<Region> }
    static NAMES: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let Ok(catalogue) = serde_json::from_str::<Catalogue>(include_str!("../../../../data/world_map/world_admin1.json"))
            else { return BTreeMap::new() };
        catalogue.regions.into_iter().filter_map(|row| {
            let name = row.name_zh?;
            (!display_names::safe_label(&name, false, "").is_empty()).then_some((row.id?, name))
        }).collect()
    });
    names.get(source).map(String::as_str)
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
        if !demand.is_finite() || demand <= 0. || !unmet.is_finite() || unmet < 0. { continue; }
        let gap = unmet / demand;
        if !gap.is_finite() { continue; }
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

const FREIGHT_STRIP:f32=63.;

fn position(ui: &Display<'_>, reference: Option<[f32; 4]>, stations:&[[f32;4]], hits: &[Hit], last_side: &mut Option<[bool; 2]>, thematic: bool, freight:bool)
    -> Option<[f32; 4]>
{
    let [width, height] = ui.size.map(|n| n as f32);
    let [px, py] = ui.cursor.map(|n| n as f32);
    let w = (width - 16.).min(if ui.skin.english() { 370. } else { 324. });
    let h = 177.;
    if w < 222. || height < h + 16. { return None; }
    // Reserve the actual HUD controls as well as the floating window frames.
    let commerce = hits.iter().find_map(|hit| matches!(hit.action,
        Action::Floating(Kind::Desk(crate::formal_ui::gameplay::Drawer::Commerce))).then_some(hit.area));
    let atlas = hits.iter().find_map(|hit| matches!(hit.action,
        Action::Thematic(crate::thematic_map::Command::Atlas(crate::thematic_map::atlas::Choice::Toggle)))
        .then_some(hit.area));
    let windows = hits.iter().filter_map(|hit| match hit.action {
        Action::Floating(kind) => Some((hit.area, kind == Kind::Country)),
        Action::Hud(Command::Messages | Command::PortraitAction(_) | Command::Market("open", _)
            | Command::PlayerCountry) | Action::Search => Some((hit.area, true)),
        _ => None,
    });
    let mut obstacles: Vec<_> = reference.into_iter().map(|r| (r, true)).chain(windows).collect();
    if let Some(area) = atlas { obstacles.push((area, true)); }
    obstacles.extend([([0.,height-214.,145.,214.],true),([width-125.,0.,125.,117.],true)]);
    if obstacles.iter().any(|&(area,_)|crate::lobby::contains(area,ui.cursor)) {return None;}
    // These padding zones affect card placement only, not the map pointer.
    let mut reserved = Vec::new();
    ui.reserve_character_card(&mut reserved);
    ui.reserve_compass_seals(&mut reserved);
    obstacles.extend(reserved.into_iter().map(|[x,y,w,h]| ([x-4.,y-4.,w+8.,h+8.],true)));
    obstacles.push(([0.,height-54.,width,54.],true));
    let window_count=obstacles.len();
    if freight {
        obstacles.push((crate::formal_ui::status_plaque(ui.size),true));
        for hit in hits {
            match hit.action {
                Action::Hud(Command::Page(crate::formal_ui::Page::Technology)) => {
                    // The visible research badge is inset within a taller hit target.
                    let [x,y,w,_]=hit.area;
                    obstacles.push(([x,y+12.,w,29.],true));
                }
                Action::Hud(Command::PlayerMarker) => obstacles.push((hit.area,true)),
                _=>{}
            }
        }
    }
    let right = width - w - 8.;
    let bottom = height - h - 8.;
    let (gx,gy)=if thematic {(30.,26.)} else {(18.,17.)};
    let mut xs = vec![px + gx, px - w - gx, px - w * 0.5, 8., right];
    let mut ys = vec![py + gy, py - h - gy, py - h * 0.5, 8., bottom];
    for &([x, y, width, height], _) in &obstacles[..window_count] {
        xs.extend([x - w, x + width]);
        ys.extend([y - h, y + height]);
    }
    // Score nearby city captions without adding new placement candidates.
    if thematic {
        obstacles.extend(hits.iter().filter_map(|hit| {
            let [x,y,w,h]=hit.area;
            (matches!(hit.action,Action::Select(crate::ui::Object::Place(_)))
                && px>=x-48. && px<=x+w+48. && py>=y-30. && py<=y+h+30.)
                .then_some(([x-4.,y-4.,w+8.,h+8.],false))
        }).take(6));
    }
    let mut best = None;
    let mut best_score = (true, f32::INFINITY, f32::INFINITY, f32::INFINITY);
    for left in xs {
        let x = left.clamp(8., right);
        for &top in &ys {
            let y = top.clamp(8., bottom);
            let overlap = |[a,b,c,d]: [f32;4]| {
                ((a+c).min(x+w) - a.max(x)).max(0.) * ((b+d).min(y+h) - b.max(y)).max(0.)
            };
            // The drawer is drawn above this card. Never leave a partial district
            // name or market quotation peeking out behind a shipment.
            if commerce.is_some_and(|area| overlap(area) > 0.)
                || atlas.is_some_and(|area| overlap(area) > 0.) { continue; }
            let covers_cursor = x <= px && px <= x+w && y <= py && py <= y+h;
            if freight && (covers_cursor || obstacles.iter().any(|&(area,_)|overlap(area)>0.)) {continue;}
            let mut priority = overlap([px - gx, py - gy, 2.*gx, 2.*gy]);
            let mut other = 0.;
            if !freight {
                for &(area, important) in &obstacles {
                    if important { priority += overlap(area); } else { other += overlap(area); }
                }
            }
            if !stations.is_empty() {
                other += overlap([width*0.33,height*0.3,width*0.34,height*0.4])*0.5;
                let mut blocked=false;
                for &[a,b,c,d] in stations {
                    if freight && overlap([a,b,c,d])>0. {blocked=true;break;}
                    other += overlap([a-7.,b-7.,c+14.,d+14.])*1.75;
                }
                if blocked {continue;}
            }
            other += overlap([0.,0.,width,75.])+overlap([0.,height-87.,width,87.]);
            // Prefer a nearby corner. Retain its direction across small pointer movements.
            let side = [x + w * 0.5 < px, y + h * 0.5 < py];
            let dx = if side[0] { x + w + gx - px } else { x - gx - px };
            let dy = if side[1] { y + h + gy - py } else { y - gy - py };
            let switch = if last_side.is_some_and(|old| old != side) { 24. } else { 0. };
            let score = (covers_cursor, priority, other, dx.abs() + dy.abs() + switch);
            if score < best_score {
                best_score = score;
                best = Some(([x, y, w, h], side));
            }
        }
    }
    if freight && best.is_none() {
        let [fx,_,fw,_]=crate::formal_ui::status_plaque(ui.size);
        let left=fx+fw+3.;
        let fits=|x:f32,y:f32,span:f32| {
            let intersects=|[a,b,c,d]:[f32;4]| x<a+c && x+span>a && y<b+d && y+FREIGHT_STRIP>b;
            y>=4. && y+FREIGHT_STRIP<=height-4. && !intersects([px-3.,py-3.,6.,6.])
                && !obstacles.iter().any(|&(area,_)|intersects(area))
                && !stations.iter().any(|&area|intersects(area))
        };
        for y in [51.,height-154.,height-192.,height-232.] {
            let right=if y<117. {width-128.} else {width-8.};
            let span=(right-left).min(750.);
            if span<420. {continue;}
            let x=((width-span)*0.5).round().max(left);
            if fits(x,y,span) {return Some([x,y,span,FREIGHT_STRIP]);}
            if span>470. {
                for edge in [left,right-470.] {
                    if fits(edge,y,470.) {return Some([edge,y,470.,FREIGHT_STRIP]);}
                }
            }
        }
    }
    let (rect, side) = best?;
    *last_side = Some(side);
    Some(rect)
}
