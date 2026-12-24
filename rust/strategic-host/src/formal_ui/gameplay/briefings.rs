//! Newspaper and crisis commands rendered only through the original desk list.
use super::{Desk, Display, Drawer, InitialWorld, List, World};
use std::{cell::RefCell, io};
use wwo_map_lab::{
    administrative::AdminId,
    display_names as names,
    formal_bootstrap::{
        dynamic_crises::{CrisisKind, Decision, Occurrence, PlayerCrisisOption, Scope},
        telegraph::{subsea_cable::CivilCircuit, DispatchQuery, Importance, Section, TelegraphDispatch},
    },
};

pub(crate) struct State {
    section: Option<Section>,
    dispatch: Option<u64>,
    crisis: Option<u64>,
    share_bp: u16,
    offers: RefCell<Vec<PlayerCrisisOption>>,
    pending: Option<PlayerCrisisOption>,
}
impl Default for State {
    fn default() -> Self {
        Self { section: None, dispatch: None, crisis: None, share_bp: 2500,
            offers: RefCell::new(Vec::new()), pending: None }
    }
}
impl State {
    pub(crate) fn dismiss(&mut self) -> bool {
        if self.pending.take().is_some() { return true; }
        let newspaper = self.dispatch.take().is_some();
        let crisis = self.crisis.take().is_some();
        self.offers.get_mut().clear();
        newspaper || crisis
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Control {
    Section(Option<Section>), Read(u64), Crisis(u64), Back,
    LocateNews(u64), LocateCrisis(u64), Share(u16), Prepare(u64, usize), Confirm,
}

fn button(list: &mut List, label: impl Into<String>, control: Control) {
    list.button(label, super::Control::Briefings(control));
}
fn section_name(section: Option<Section>) -> &'static str {
    match section {
        None => "全部", Some(Section::Diplomacy) => "外交", Some(Section::Economy) => "商情",
        Some(Section::Military) => "军情", Some(Section::Science) => "科工", Some(Section::Society) => "社会",
    }
}
pub(crate) fn circuit_name(circuit: CivilCircuit) -> &'static str {
    match circuit {
        CivilCircuit::Atlantic => "大西洋",
        CivilCircuit::Channel => "英吉利海峡",
        CivilCircuit::Mediterranean => "地中海",
        CivilCircuit::Indian => "印度洋",
        CivilCircuit::Eastern => "东亚",
    }
}

fn civil_wires(list: &mut List, world: &InitialWorld) {
    list.heading("民用海底电报");
    let mut open = Vec::new();
    for (circuit, _, since) in world.civil_wire_status() {
        let name = circuit_name(circuit);
        if let Some(minute) = since {
            list.text(format!("{name}线自 {} 起停报", super::pages::instant(minute)));
        } else {
            open.push(name);
        }
    }
    if !open.is_empty() { list.text(format!("畅通 · {}", open.join("、"))); }
}

fn dispatch_heading(row: &TelegraphDispatch) -> String {
    let priority = match row.importance { Importance::Headline => "要闻", Importance::Brief => "简讯" };
    format!("{} · {} · {priority}", row.date, section_name(Some(row.section)))
}

fn dispatch_summary(world: &InitialWorld, row: &TelegraphDispatch) -> String {
    // Only translate amounts that the delivered story already discloses.
    if let Some(definition) = world.historical_event_definition(&row.source_id) {
        for option in &definition.options {
            if row.summary.contains(&option.label) {
                if let Some(copy) = super::decisions::reserve_copy(&row.summary, &option.effect, None) {
                    return copy;
                }
            }
        }
    }
    if row.section == Section::Diplomacy && row.summary.contains("约定赔款分") {
        if let Some(event) = world.diplomatic_events().iter().rev().find(|e| e.order.id == row.source_id) {
            if let super::DiplomaticAction::MakePeaceWithReparations { terms, .. } = &event.order.decision {
                let amount = super::organization_amount(world, &event.order.issuer, terms.installment);
                return row.summary.replacen(&format!("每期{}分", terms.installment), &format!("每期 {amount}"), 1);
            }
        }
    }
    row.summary.clone()
}
fn crisis_name(kind: CrisisKind) -> &'static str {
    match kind {
        CrisisKind::Famine => "饥荒", CrisisKind::GeneralStrike => "总罢工",
        CrisisKind::BankingPanic => "金融挤兑", CrisisKind::IndustrialMonopoly => "工业垄断",
        CrisisKind::TechFirstBreakthrough => "科技首报", CrisisKind::RevolutionaryUpheaval => "革命动荡",
    }
}
fn decision_name(decision: &Decision) -> &'static str {
    match decision {
        Decision::Relief { .. } => "开仓赈灾", Decision::DutyHoliday => "紧急免税进口",
        Decision::Requisition { .. } => "强力征粮", Decision::MediateWages => "劳资调解",
        Decision::LimitedConcession => "有限妥协", Decision::Suppress => "军警镇压",
        Decision::Rescue { .. } => "国库注资救助", Decision::WindDown => "银行倒闭出清",
        Decision::PriceCap => "反托拉斯限价", Decision::Charter { .. } => "特许保护换税收",
        Decision::ParliamentaryReform => "立宪／议会改革", Decision::MartialLaw => "军事戒严",
    }
}
fn dispatch(world: &InitialWorld, id: u64) -> Option<&TelegraphDispatch> {
    world.player_telegraph(DispatchQuery::default()).find(|row| row.dispatch_id == id)
}
fn district_point(map: &World, id: AdminId) -> Option<[f64; 2]> {
    let [west, south, east, north] = map.admin.get(map.fixed_admin_index(id)?)?.bounds;
    Some([(west + (east - west).rem_euclid(360.) * 0.5 + 180.).rem_euclid(360.) - 180., (south + north) * 0.5])
}
fn place_point(world: &InitialWorld, map: &World, id: &str) -> Option<[f64; 2]> {
    let id = id.strip_prefix("market:center:").unwrap_or(id);
    map.places.iter().find(|p| p.id == id).map(|p| p.coordinates)
        .or_else(|| world.transport().node_coordinates(id))
}
fn news_point(world: &InitialWorld, map: &World, row: &TelegraphDispatch) -> Option<[f64; 2]> {
    row.locations.iter().find_map(|id| place_point(world, map, id))
        .or_else(|| row.districts.iter().find_map(|&id| district_point(map, id)))
        .or_else(|| row.polity.as_deref().and_then(|id| map.polities.iter().find(|p| p.id == id))
            .map(|p| p.capital_coordinates))
}
fn crisis_point(world: &InitialWorld, map: &World, row: &Occurrence) -> Option<[f64; 2]> {
    row.signal.center.as_deref().and_then(|id| place_point(world, map, id))
        .or_else(|| match &row.signal.scope {
            Scope::District(id) => district_point(map, *id),
            Scope::Bank(id) | Scope::Government(id) => world.organization(id).and_then(|o| place_point(world, map, &o.place)),
            _ => None,
        })
        .or_else(|| world.organization(&row.signal.government).and_then(|o| place_point(world, map, &o.place)))
        .or_else(|| {
            let polity = if let Scope::Commodity { unit, .. } = &row.signal.scope {
                unit
            } else {
                world.political_organization(&row.signal.government)?.opening_polity_id.as_ref()?
            };
            let id = polity.strip_prefix("state:").unwrap_or(polity);
            map.polities.iter().find(|p| p.id == id).map(|p| p.capital_coordinates)
        })
}

pub(crate) fn focus_active(desk: &mut Desk, world: &InitialWorld, map: &World) -> Option<[f64; 2]> {
    let row = world.player_active_crises().last()?;
    desk.open(Drawer::Crises);
    while desk.briefings.dismiss() {}
    desk.briefings.crisis = Some(row.id);
    crisis_point(world, map, row)
}

fn scope_name(world: &InitialWorld, map: &World, row: &Occurrence) -> String {
    let label = match &row.signal.scope {
        Scope::District(id) => map.fixed_admin_index(*id).and_then(|i| map.admin.get(i))
            .map(|r| names::entity_or("admin1", &r.id, &r.name, false)).unwrap_or_else(|| "受影响政区".into()),
        Scope::Bank(id) | Scope::Government(id) => world.organization_display_name(id, false),
        Scope::Technology(id) => world.player_technology_name(&row.signal.government, id)
            .map(|name| names::entity_or("technologies", id, name, false))
            .unwrap_or_else(|| "内部研究".into()),
        Scope::Commodity { good, .. } => names::entity_or("commodities", good,
            world.macro_economy().commodity_info(good).map_or("", |c| c.0), false),
    };
    if label.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) { label }
    else { "受影响地区".into() }
}
fn crisis_summary(row: &Occurrence) -> String {
    let i = &row.signal.indicators;
    match row.signal.kind {
        CrisisKind::Famine => format!("登记时：粮食可支撑 {:.1} 日，食价指数 {:.0}%，营养满足 {:.0}%。",
            i.stock_days, i.price_bp as f64 / 100., i.nutrition_bp as f64 / 100.),
        CrisisKind::GeneralStrike => format!("登记时：动荡 {:.0}%，实际工资 {:.0}%，近14日劳工行动 {} 次。",
            i.unrest_bp as f64 / 100., i.real_wage_bp as f64 / 100., i.labor_actions_14d),
        CrisisKind::BankingPanic => format!("登记时：不良贷款 {:.0}%，准备金覆盖 {:.0}%，企业破产 {} 家。",
            i.npl_bp as f64 / 100., i.reserve_cover_bp as f64 / 100., i.bankruptcies),
        CrisisKind::IndustrialMonopoly => format!("登记时：市场集中度 {:.0}%，食价指数 {:.0}%。",
            i.concentration_bp as f64 / 100., i.price_bp as f64 / 100.),
        CrisisKind::TechFirstBreakthrough => "科研首报由世界规则结算，无需提交政府决策。".into(),
        CrisisKind::RevolutionaryUpheaval => format!("登记时：动荡 {:.0}%，战争疲惫 {:.0}%，激进思潮 {:.0}%。",
            i.unrest_bp as f64 / 100., i.war_exhaustion_bp as f64 / 100., i.radical_bp as f64 / 100.),
    }
}

pub(super) fn draw(display: &Display<'_>, list: &mut List, map: &World, world: &InitialWorld, crises: bool) {
    let state = &display.hud.desk.briefings;
    if !crises {
        draw_telegraph(state, list, map, world);
        return;
    }
    let Some(id) = state.crisis else {
        let mut count = 0;
        for row in world.player_active_crises() {
            count += 1;
            button(list, format!("{} · {}", crisis_name(row.signal.kind), scope_name(world, map, row)), Control::Crisis(row.id));
            list.note(if row.choice.is_some() { "已提交决定，等待危机恢复" } else { "等待处理" });
        }
        if count == 0 { list.note("当前没有由你处置的活跃危机。"); }
        if world.has_external_public_crises() {
            list.note("其他地区的活跃危机由当地政府处置，你没有决策权限。");
        }
        return;
    };
    let Some(row) = world.player_active_crises().find(|row| row.id == id) else {
        list.back(super::Control::Briefings(Control::Back));
        list.note("该危机记录已失效，请重新选择。");
        return;
    };
    if let Some(preview) = state.pending.as_ref().filter(|p| p.crisis_id == id) {
        list.back(super::Control::Briefings(Control::Back));
        list.heading(format!("确认：{}", preview.label));
        list.text(preview.detail.clone());
        list.note("提交时将再次核对权限、库存和国库余额；条件变化后须重新选择。");
        if let Some(reason) = world.player_crisis_disabled_reason(id) {
            list.disabled("确认执行", reason);
        } else {
            button(list, "确认执行", Control::Confirm);
        }
        return;
    }
    list.back(super::Control::Briefings(Control::Back));
    list.heading(format!("{} · {}", crisis_name(row.signal.kind), scope_name(world, map, row)));
    let age = row.resolved_day.unwrap_or_else(|| world.clock().current_day()).saturating_sub(row.opened_day).max(0);
    list.note(if row.active() { format!("持续 {age} 日") } else { format!("已经解除，历时 {age} 日") });
    list.text(crisis_summary(row));
    if crisis_point(world, map, row).is_some() { button(list, "定位受影响地区", Control::LocateCrisis(id)); }
    if let Some(choice) = &row.choice {
        list.heading(format!("已提交：{}", decision_name(&choice.decision)));
        list.text(format!("实际记账金额：{}", world.organization_currency(&row.signal.government).amount(choice.paid_centimes)));
        list.note(if choice.decision == Decision::ParliamentaryReform && choice.reform_enacted_day.is_none() {
            "改革仍在法定表决程序中，尚未生效。"
        } else { "决定已经执行；危机是否解除由后续世界指标判定。" });
        return;
    }
    if let Some(reason) = world.player_crisis_disabled_reason(id) { list.note(reason); return; }
    if matches!(row.signal.kind, CrisisKind::Famine | CrisisKind::BankingPanic | CrisisKind::IndustrialMonopoly) {
        list.heading(format!("当前资源份额：{}%", state.share_bp / 100));
        list.note("份额只取自现有库存或可用现金；下列选项显示实际数量和金额。");
        for share in [1000, 2500, 5000, 10_000] {
            if share != state.share_bp { button(list, format!("调整为 {}%", share / 100), Control::Share(share)); }
        }
    }
    let options = world.player_crisis_options(id, state.share_bp);
    if options.is_empty() { list.note("此项为科技首报，无需提交政府决策。"); }
    for (index, option) in options.iter().enumerate() {
        if let Some(reason) = option.disabled_reason {
            list.disabled(option.label, reason);
        } else if option.decision.is_some() {
            button(list, option.label, Control::Prepare(id, index));
        } else { list.disabled(option.label, "当前没有可提交的命令"); }
        list.text(option.detail.clone());
    }
    *state.offers.borrow_mut() = options;
}

fn draw_telegraph(state: &State, list: &mut List, map: &World, world: &InitialWorld) {
    if let Some(id) = state.dispatch {
        list.back(super::Control::Briefings(Control::Back));
        let Some(row) = dispatch(world, id) else { list.note("这则电讯已移出近期记录。"); return; };
        list.heading(row.title.clone());
        list.note(dispatch_heading(row));
        list.note(format!("{} · {}", row.dateline, row.polity_name.as_deref().unwrap_or(&row.place)));
        list.text(dispatch_summary(world, row));
        if news_point(world, map, row).is_some() { button(list, "定位报道地区", Control::LocateNews(id)); }
        return;
    }
    civil_wires(list, world);
    for section in [None, Some(Section::Diplomacy), Some(Section::Economy), Some(Section::Military), Some(Section::Science), Some(Section::Society)] {
        if state.section == section { list.heading(format!("当前分栏 · {}", section_name(section))); }
        else { button(list, section_name(section), Control::Section(section)); }
    }
    let mut any = false;
    for row in world.player_telegraph(DispatchQuery { section: state.section, ..Default::default() }) {
        any = true;
        list.entries.push(super::Entry::Headline(row.title.clone(),
            super::act(super::Control::Briefings(Control::Read(row.dispatch_id)))));
        list.note(dispatch_heading(row));
    }
    if !any { list.note("本栏暂无电讯。"); }
}

pub(crate) fn apply(control: Control, desk: &mut Desk, world: &mut InitialWorld, map: &World) -> io::Result<Option<[f64; 2]>> {
    let invalid = || io::Error::other("电讯或危机已经变化，请重新选择");
    desk.offset = 0;
    desk.message.clear();
    let state = &mut desk.briefings;
    let mut location = None;
    match control {
        Control::Section(section) => { state.section = section; state.dispatch = None; },
        Control::Read(id) => {
            dispatch(world, id).ok_or_else(invalid)?;
            state.dispatch = Some(id); state.crisis = None; state.pending = None;
        },
        Control::Crisis(id) => {
            world.player_active_crises().find(|row| row.id == id).ok_or_else(invalid)?;
            state.crisis = Some(id); state.dispatch = None; state.pending = None; state.offers.get_mut().clear();
        },
        Control::Back => { state.dismiss(); },
        Control::LocateNews(id) => { location = news_point(world, map, dispatch(world, id).ok_or_else(invalid)?); },
        Control::LocateCrisis(id) => {
            let row = world.player_active_crises().find(|row| row.id == id).ok_or_else(invalid)?;
            location = crisis_point(world, map, row);
        },
        Control::Share(share) => {
            if ![1000, 2500, 5000, 10_000].contains(&share) { return Err(invalid()); }
            state.share_bp = share; state.pending = None; state.offers.get_mut().clear();
        },
        Control::Prepare(id, index) => {
            if state.crisis != Some(id) { return Err(invalid()); }
            let share = state.share_bp;
            let preview = state.offers.get_mut().get(index).filter(|p| p.crisis_id == id && p.share_bp == share)
                .cloned().ok_or_else(invalid)?;
            if let Some(reason) = preview.disabled_reason { return Err(io::Error::other(reason)); }
            if preview.decision.is_none() { return Err(invalid()); }
            state.pending = Some(preview);
        },
        Control::Confirm => {
            let preview = state.pending.take().ok_or_else(invalid)?;
            if state.crisis != Some(preview.crisis_id) { return Err(invalid()); }
            world.submit_player_crisis_option(preview.crisis_id, state.share_bp, &preview)
                .map_err(|_| io::Error::other("决定未执行：权限、库存、费用或政务议程已变化，请重新选择"))?;
            state.offers.get_mut().clear();
            desk.message = "决定已提交，实际支出和后续效果已交由世界结算。".into();
        },
    }
    Ok(location)
}
