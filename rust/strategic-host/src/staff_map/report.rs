//! Inspection never selects a commandable unit or issues a battle order.
use super::*;
use wwo_map_lab::formal_bootstrap::army::ArmySupply;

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

fn force(rows: &mut Vec<(String, Color)>, v: &View<'_>, id: &str, team: Option<LandTeam>) {
    let Some(a) = v.world.armies().get(id).filter(|a| v.permitted(a)) else {
        return;
    };
    let l = |zh, en| v.skin.choose(zh, en);
    let country = v
        .world
        .government_scaffolds()
        .find(|g| g.organization == a.organization)
        .map_or(a.organization.as_str(), |g| {
            v.skin.choose(g.name.as_str(), g.polity.as_str())
        });
    let o = &a.ordnance;
    let c = a.effective_composition();
    let [fit, morale, supply] = status(a).map(percent);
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
    rows.push((
        format!("{side} · {country}   /   {id}"),
        [222, 185, 117, 255],
    ));
    let mut row = |s| rows.push((s, IVORY));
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
        l("装甲", "Arm"),
        c.armor
    ));
    let link = match a.supply {
        ArmySupply::Connected => l("联通", "Open"),
        ArmySupply::CutOff => l("中断", "Cut"),
        _ => "—",
    };
    row(format!(
        "{} {}   {} {}   {} {}",
        l("补给线", "Line"),
        link,
        l("军需最低满足", "Issue minimum"),
        supply,
        l("铁路支援", "Rail"),
        if o.rail_supported {
            l("有", "Yes")
        } else {
            "—"
        }
    ));
    row(format!(
        "{} {}   {} {}   {} —",
        l("余弹/日需", "Ammo/day"),
        percent(ammo),
        l("步枪配齐", "Rifles"),
        percent(arms),
        l("口粮", "Rations")
    ));
    let deaths = v
        .world
        .war_exhaustion(&a.organization)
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
    } else {
        row(l("地形下机动 / 火力系数  —", "Terrain mobility / power  —").into());
    }
    if let Some((team, b)) = team.zip(v.world.staff_contact()) {
        let units = b.battle.report(team);
        row(format!(
            "{} {}   {} {}   {} {}",
            l("战场单位", "Pieces"),
            units.operational,
            l("损失单位", "Lost"),
            units.destroyed,
            l("战场余弹", "Ammo"),
            units.ammunition
        ));
    }
}

pub(super) fn draw(v: &View<'_>, target: &Target, journal: &mut Vec<(Mesh, Ink)>) -> Option<Rect> {
    let l = |zh, en| v.skin.choose(zh, en);
    let mut rows = Vec::new();
    let title = match target {
        Target::Army(id) => {
            let side = SIDE
                .into_iter()
                .find(|t| v.world.staff_force(*t) == Some(id.as_str()));
            force(&mut rows, v, id, side);
            l("陆军兵牌  /  只读", "ARMY   /   INSPECT")
        }
        Target::Contact(id) => {
            v.world.staff_contact().filter(|b| b.id == *id)?;
            for team in SIDE {
                if let Some(army) = v.world.staff_force(team) {
                    force(&mut rows, v, army, Some(team));
                }
            }
            if rows.is_empty() && v.readable {
                let battle = &v.world.staff_contact()?.battle;
                for (i, t) in SIDE.into_iter().enumerate() {
                    let units = battle.report(t);
                    rows.push((
                        format!(
                            "{} · {} {}   {} {}   {} {}",
                            ["A", "B"][i],
                            l("战场单位", "Pieces"),
                            units.operational,
                            l("损失", "lost"),
                            units.destroyed,
                            l("余弹", "ammo"),
                            units.ammunition
                        ),
                        IVORY,
                    ));
                }
            }
            l("交战记录  /  只读", "CONTACT   /   INSPECT")
        }
    };
    if rows.is_empty() {
        return None;
    }
    rows.push((
        l(
            "要塞修正 —  ·  破折号表示无独立记录或未结算",
            "Fort —  ·  Dash: no separate reading / pending",
        )
        .into(),
        [182, 195, 206, 255],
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
    m.rect(x + 3., y + 4., width, height, [8, 16, 29, 135]);
    m.rect(x, y, width, height, GOLD);
    m.rect(x + 1., y + 1., width - 2., height - 2., NAVY);
    m.rect(x + 8., y + 32., width - 16., 1., GOLD);
    for s in [-1., 1.] {
        m.line(
            [x + width - 23., y + 16. - s * 5.],
            [x + width - 13., y + 16. + s * 5.],
            1.6,
            IVORY,
        );
    }
    v.skin
        .text(&mut text, title, 0, [x + 12., y + 7.], width - 48., IVORY);
    for (i, (line, c)) in rows.iter().enumerate() {
        let scale = ((width - 24.) / v.skin.width(line, 0).max(1.))
            .min(dy / 21.)
            .min(1.);
        v.skin.text_scaled(
            &mut text,
            line,
            0,
            [x + 12., y + 37. + i as f32 * dy, width - 24.],
            *c,
            scale,
            false,
        );
    }
    journal.extend([(m, Ink::Solid), (text, Ink::HudText)]);
    Some([x, y, width, height])
}
