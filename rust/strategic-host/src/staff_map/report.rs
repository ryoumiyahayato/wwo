//! Inspection never selects a commandable unit or issues a battle order.
use super::*;
use std::sync::{Arc, Weak};
use wwo_map_lab::administrative::AdminStateTable;
use wwo_map_lab::formal_bootstrap::army::{ArmySupply, StaffReadings};

fn active_fort(p: &crate::world::Place, date: &str) -> bool {
    p.symbol == "fort"
        && p.military_facility_active
        && p.facility_active != Some(false)
        && crate::ui::active(date, &p.from_date, &p.to_date)
}

// At most two selected sides. Do not walk the supply graph at frame rate.
// Clicking again refreshes immediately, even within a paused minute.
#[derive(Default)]
pub(super) struct Cache {
    state: Weak<AdminStateTable>,
    stamp: (i64, (u64, u64, bool, bool), Option<u64>),
    rows: Vec<(String, u64, [f64; 2], ArmySupply, StaffReadings)>,
}

impl Cache {
    pub(super) fn clear(&mut self) {
        self.rows.clear();
    }
    fn read(&mut self, v: &View<'_>, id: &str, a: &StrategicArmy) -> Option<StaffReadings> {
        let state = Arc::downgrade(v.world.administration());
        let stamp = (
            v.world.clock().snapshot().total_minutes,
            v.world.staff_reading_revision(),
            v.world.staff_contact().map(|b| b.id),
        );
        if self.stamp != stamp || !self.state.ptr_eq(&state) {
            self.clear();
            self.state = state;
            self.stamp = stamp;
        }
        if let Some(row) = self.rows.iter().find(|(k, n, point, supply, _)| {
            k == id && *n == a.strength && *point == a.staff_position() && *supply == a.supply
        }) {
            return Some(row.4);
        }
        let forts = v
            .places
            .iter()
            .filter(|p| active_fort(p, v.date))
            .map(|p| (p.id.as_str(), p.coordinates));
        let facts = v.world.staff_readings(id, forts)?;
        self.rows.retain(|row| row.0 != id);
        self.rows.push((
            id.to_owned(),
            a.strength,
            a.staff_position(),
            a.supply,
            facts,
        ));
        Some(facts)
    }
}

fn bp(value: Option<u16>, absent: &str) -> String {
    value.map_or_else(
        || absent.to_owned(),
        |n| {
            if n % 100 == 0 {
                format!("{}%", n / 100)
            } else {
                format!("{}.{:02}%", n / 100, n % 100)
            }
        },
    )
}

pub(super) fn ratio(stock: i64, target: Option<&i64>) -> Option<f32> {
    target
        .copied()
        .filter(|n| *n > 0)
        .map(|n| (stock.max(0) as f32 / n as f32).min(1.))
}
fn percent(v: Option<f32>) -> String {
    v.map_or_else(|| "—".into(), |p| format!("{:.0}%", p * 100.))
}
fn range([a, b]: [u64; 2]) -> String {
    if a == b {
        format!("{:.1}%", a as f64 / 100.)
    } else {
        format!("{:.1}–{:.1}%", a as f64 / 100., b as f64 / 100.)
    }
}

fn force(
    rows: &mut Vec<(String, Color)>,
    v: &View<'_>,
    id: &str,
    team: Option<LandTeam>,
    cache: &mut Cache,
) {
    let Some(a) = v.world.armies().get(id).filter(|a| v.permitted(a)) else {
        return;
    };
    let l = |zh, en| v.skin.choose(zh, en);
    let country = v
        .world
        .government_scaffolds()
        .find(|g| g.organization == a.government)
        .map_or(a.government.as_str(), |g| {
            v.skin.choose(g.name.as_str(), g.polity.as_str())
        });
    let Some(facts) = cache.read(v, id, a) else {
        return;
    };
    let o = &a.ordnance;
    let c = a.effective_composition();
    let [fit, morale, supply] = status(a);
    let fit = percent(fit);
    let morale = percent(morale);
    let missing = if o.last_day.is_none() {
        l("待结算", "Pending")
    } else {
        l("无记录", "No record")
    };
    let ammo = ratio(
        o.field_stores_milli.get("ammunition").copied().unwrap_or(0),
        o.last_demand_milli.get("ammunition"),
    );
    let arms = ratio(
        o.equipment_milli.get("small_arms").copied().unwrap_or(0),
        a.equipment_targets().get("small_arms"),
    );
    let side = match team {
        Some(LandTeam::Friendly) => l("甲方", "A"),
        Some(LandTeam::Opposing) => l("乙方", "B"),
        None => l("军团", "Corps"),
    };
    let serial = id.strip_prefix("army:levy_").and_then(|s|s.parse::<u64>().ok())
        .map_or_else(||format!("   /   {id}"),|n|format!("   #{n}"));
    rows.push((
        format!("{side}{serial} · {country}"),
        crate::skin1900::palette().gold,
    ));
    let ink = crate::skin1900::palette().ivory;
    let mut row = |s| rows.push((s, ink));
    row(format!(
        "{} {}   {} {}   {} {}",
        l("现役", "Active"),
        a.strength,
        l("在册可用", "Fit"),
        fit,
        l("士气", "Morale"),
        morale
    ));
    row(format!(
        "{} {}   {} {}   {} {}   {} {}",
        l("步", "Inf"),
        c.infantry,
        l("骑", "Cav"),
        c.cavalry,
        l("炮", "Art"),
        c.artillery,
        l("装甲兵", "Arm. pers."),
        c.armor
    ));
    let link = match a.supply {
        ArmySupply::Connected => l("联通", "Open"),
        ArmySupply::CutOff => l("中断", "Cut"),
        _ => l("未判定", "Unknown"),
    };
    let theme=crate::skin1900::palette();
    let rail = if supply.is_none() {
        l("无记录", "No record")
    } else if o.rail_supported {
        l("有", "Yes")
    } else {
        l("无", "No")
    };
    let issue = supply.map_or_else(|| missing.to_owned(), |v| percent(Some(v)));
    // A cut line is a known fault. Keep missing issue and rail readings neutral.
    rows.push((format!("{} {}", l("补给线", "Supply line"), link),
        if matches!(a.supply,ArmySupply::CutOff) {theme.danger} else {ink}));
    rows.push((format!("{} {}   {} {}", l("军需最低满足", "Issue minimum"), issue,
        l("铁路支援", "Rail"), rail), ink));
    rows.push((format!(
        "{} {}   {} {}   {} {:.1}%",
        l("余弹/日需", "Ammo/day"),
        ammo.map_or_else(|| missing.to_owned(), |v| percent(Some(v))),
        l("步枪配齐", "Rifles"),
        percent(arms),
        l("装备", "Kit"),
        f32::from(o.equipment_bp) / 100.
    ),ink));
    rows.push((format!(
        "{} {}   {} {}",
        l("随军口粮满足率", "Field rations"),
        bp(facts.field_rations_bp, if facts.ration_path_missing {
            l("未接入粮源", "no supply route")
        } else {
            l("当日待发", "pending issue")
        }),
        l("一日粮源覆盖（未预留）", "1-day stores (unreserved)"),
        bp(facts.reachable_food_bp, l("待核", "pending"))
    ),if facts.field_rations_bp.is_none() && facts.ration_path_missing {theme.warning} else {ink}));
    let mut row = |s| rows.push((s, ink));
    // A map pick and an army's recorded cell can differ after marching.
    // Only the selected player's command may add a position to this report.
    let station = if facts.defending_objective {
        l("目标格", "Objective")
    } else {
        l("驻地格", "Station")
    };
    let location = if v.command_selected(id) {
        let [lon,lat] = a.cell.center_lon_lat();
        let east = if lon < 0. { "W" } else { "E" };
        let north = if lat < 0. { "S" } else { "N" };
        let label = if facts.defending_objective {
            l("军团驻格中心（目标格）", "Corps centre (objective)")
        } else {
            l("军团驻格中心", "Corps cell centre")
        };
        format!("{label} {}km {:.2}°{east} {:.2}°{north}",a.cell.size_km,lon.abs(),lat.abs())
    } else {
        station.to_owned()
    };
    row(format!(
        "{} · {}   {} {}",
        location,
        match facts.friendly_fort {
            Some(true) => l("己方要塞", "Friendly fort"),
            Some(false) if facts.fort_on_tile => l("非己方要塞", "No friendly fort"),
            Some(false) => l("无要塞", "No fort"),
            None => l("要塞归属待核", "Fort unverified"),
        },
        l("2D 地形掩护减损", "2D cover reduction"),
        bp(
            facts.cover_reduction_bp,
            if facts.blocked_tile {
                l("不可驻守", "blocked")
            } else {
                l("待核", "pending")
            }
        )
    ));
    let deaths = v
        .world
        .war_exhaustion(&a.government)
        .map_or_else(|| "—".to_owned(), |e| e.deaths.to_string());
    row(format!(
        "{} {}   {} {}   {} {}",
        l("在册伤员", "Wounded"),
        a.condition.wounded,
        l("被俘", "Captured"),
        a.condition.captured,
        l("全国累计死亡", "National deaths"),
        deaths
    ));
    if let Some((m, p)) = team.and_then(|t| v.world.staff_terrain(t)) {
        row(format!(
            "{} {}   {} {}",
            l("地形下机动系数", "Terrain mobility"),
            range(m),
            l("火力系数", "Power"),
            range(p)
        ));
    }
}

pub(super) fn draw(
    v: &View<'_>,
    target: &Target,
    journal: &mut Vec<(Mesh, Ink)>,
    cache: &mut Cache,
) -> Option<Rect> {
    let l = |zh, en| v.skin.choose(zh, en);
    let mut rows = Vec::new();
    let theme = crate::skin1900::palette();
    let title = match target {
        Target::Army(id) => {
            let side = SIDE
                .into_iter()
                .find(|t| v.world.staff_force(*t) == Some(id.as_str()));
            force(&mut rows, v, id, side, cache);
            if rows.is_empty() { return None; }
            let army = v.world.armies().get(id)?;
            let branch = match emblem(army.effective_composition()) {
                Emblem::Infantry => l("步兵", "Infantry"),
                Emblem::Cavalry => l("骑兵", "Cavalry"),
                Emblem::Artillery => l("炮兵", "Artillery"),
                Emblem::Armor => l("装甲兵", "Armour"),
                _ => "—",
            };
            rows.push((format!("{} {}   ·   {}", l("主力", "Main arm"), branch,
                l("金条 可用兵力 · 蓝条 士气 · 绿条 军需", "Gold: fit · Blue: morale · Green: supply")), theme.muted));
            if v.command_selected(id) {
                l("陆军兵牌 · 金角查阅 · 蓝标已选指挥", "Army · Inspect (gold) · Command (blue)")
            } else {
                l("陆军兵牌 · 金角查阅 · 只读", "Army · Gold inspection · Read only")
            }
        }
        Target::Contact(id) => {
            v.world.staff_contact().filter(|b| b.id == *id)?;
            for team in SIDE {
                if let Some(army) = v.world.staff_force(team) {
                    force(&mut rows, v, army, Some(team), cache);
                }
            }
            if rows.is_empty() {
                rows.push((
                    l("本次交战未关联军团编制", "No linked army roster").into(),
                    theme.ivory,
                ));
            }
            l("交战记录  /  只读", "CONTACT   /   INSPECT")
        }
    };
    if rows.is_empty() {
        return None;
    }
    rows.push((
        l(
            "编制按人计 · 要塞无独立加成 · 粮源非已发口粮",
            "Personnel · No separate fort bonus · Stores not issued",
        )
        .into(),
        theme.muted,
    ));
    let [sw, sh] = v.size.map(|n| n as f32);
    let width = (sw - 32.).min(425.);
    let dy = ((sh - 193.) / rows.len() as f32).min(22.);
    if width < 200. || dy < 10. {
        return None;
    }
    let height = 46. + dy * rows.len() as f32;
    let [x, y] = [16., 84.];
    let mut m = Mesh::default();
    let mut text = Mesh::default();
    crate::skin1900::panel(&mut m, [x, y, width, height]);
    crate::skin1900::rule(&mut m, x + 8., y + 33., width - 16.);
    crate::skin1900::close(&mut m, [x + width - 34., y + 5., 28., 26.], true);
    v.skin
        .text(&mut text, title, 0, [x + 12., y + 7.], width - 48., theme.gold);
    for (i, (line, c)) in rows.iter().enumerate() {
        let top = y + 37. + i as f32 * dy;
        let heading = *c == theme.gold;
        let inset = if heading { 18. } else { 12. };
        if heading {
            m.rect(x+8., top, width-16., dy-1., theme.raised);
            m.rect(x+8., top, 3., dy-1., theme.gold);
        } else if *c == theme.muted {
            m.rect(x+9., top, width-18., 1., theme.line);
        } else if i % 2 == 0 {
            m.rect(x+8., top, width-16., dy, crate::skin1900::alpha(theme.shade, 106));
        }
        let span = width - inset - 12.;
        let scale = (span / v.skin.width(line, 0).max(1.))
            .min(dy / 21.)
            .min(1.);
        v.skin.text_scaled(
            &mut text,
            line,
            0,
            [x + inset, top + (dy - 20. * scale) * 0.5, span],
            *c,
            scale,
            false,
        );
    }
    journal.extend([(m, Ink::Solid), (text, Ink::HudText)]);
    Some([x, y, width, height])
}

#[test]
fn staff_only_dated_active_military_forts_qualify() {
    let mut p: crate::world::Place = serde_json::from_value(serde_json::json!({
        "id":"site", "name":"fixture", "symbol":"fort", "coordinates":[2., 46.],
        "rank":1, "max_mpp":10., "military_facility_active":true,
        "from_date":"1900-01-01", "to_date":"1901-01-01"
    }))
    .unwrap();
    let date = "1900-01-01";
    assert!(active_fort(&p, date));
    assert!(!active_fort(&p, "1899-12-31"));
    assert!(!active_fort(&p, "1901-01-01"));
    p.facility_active = Some(false);
    assert!(!active_fort(&p, date));
    p.facility_active = Some(true);
    p.military_facility_active = false;
    assert!(!active_fort(&p, date));
    p.military_facility_active = true;
    p.symbol = "military_base".into();
    assert!(!active_fort(&p, date));
    assert_eq!(bp(None, "未记账"), "未记账");
    assert_eq!(bp(Some(0), "未记账"), "0%");
    assert_eq!(bp(Some(1234), "未记账"), "12.34%");
}
