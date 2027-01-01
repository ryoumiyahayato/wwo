//! Player-facing order sheets. IDs are retained in the rendered choices, never reconstructed
//! from a changing world-list index; every submission returns to the authoritative domain.
use super::{Desk, Display, Entry, InitialWorld, List, World};
use std::{cell::RefCell, io};
use wwo_map_lab::{
    administrative::AdminId,
    display_names as names,
    formal_bootstrap::{
        character_actions::{CharacterAction, CharacterTrait},
        finance::{private_credit::LoanOrder, PrivateFinanceOrder},
        ideology::Ideology,
        regime::{ConstitutionCommand, PoliticalChallenge}, market_party::OrgId,
    },
};

mod actions;
mod army;
mod government;
mod forces;
mod finance;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Panel { Actions, Government, Forces, Finance }
impl Panel { fn index(self) -> usize { self as usize } }

#[derive(Clone, Copy)]
pub(crate) enum Control {
    Tab(Panel, usize), Choose(usize), Confirm, Cancel,
    Amount(i64), Interest(i16), Term(i32), Ideology(usize), Picker(Picker), Leverage(Option<u64>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Picker {
    None, Organizations, Recipes, ArmyDestination, Patrol, Blockade, LandingArmy, LandingPort, Loan, Banks,
    Fields, Field(AdminId,i64),
}

pub(crate) struct State {
    tabs: [usize; 4],
    selected: [Option<String>; 4],
    audit_enterprise: Option<String>,
    picker: Picker,
    pub(crate) amount: i64,
    annual_rate_bp: u16,
    periods: u32,
    ideology: usize,
    bank: Option<String>,
    landing_army: Option<String>,
    offers: RefCell<Vec<Offer>>,
    pending: Option<Offer>,
    army_cash: i64,
    pub(crate) military: Option<Box<army::MilitaryMeeting>>,
}
impl Default for State {
    fn default() -> Self {
        Self { tabs: [0; 4], selected: Default::default(), audit_enterprise: None, picker: Picker::None, amount: 100,
            annual_rate_bp: 600, periods: 6, ideology: 1, bank: None, landing_army: None,
            offers: RefCell::new(Vec::new()), pending: None, army_cash: 0, military: None }
    }
}
impl State {
    // Only refresh read-only sheets. A signed or pending quote must keep its
    // original terms and timestamp for the domain's validation on submission.
    pub(crate) fn refresh_open_record(&mut self, w: &InitialWorld) {
        let Some(sheet) = self.pending.as_mut() else { return };
        let result = match &sheet.request {
            Request::FactoryRecord(firm, op) if w.player_factory_operator(firm).as_ref() == Some(op) => {
                finance::factory_statement(w, firm, op)
            }
            Request::KitRecord(firm, op, site) if w.player_retrofit_operator(firm).as_ref() == Some(op) => {
                sheet.title = equipment_heading(w);
                equipment_statement(w, firm, op, site)
            }
            Request::FactoryRecord(..) | Request::KitRecord(..) => {
                sheet.detail = "经营权限已变，请重新查询。".into();
                return;
            }
            _ => return,
        };
        sheet.detail = result.unwrap_or_else(|_| "本期记录读取失败，请返回后重新查询。".into());
    }

    #[cfg(windows)]
    pub(crate) fn select_org(&mut self, id: String) {
        self.tabs[Panel::Actions.index()] = 1;
        self.selected[Panel::Actions.index()] = Some(id);
        self.picker = Picker::None;
        self.pending = None;
    }

    pub(crate) fn selected_org(&self) -> Option<&str> {
        self.selected[Panel::Actions.index()].as_deref()
    }

    pub(crate) fn dismiss_detail(&mut self, drawer: super::Drawer) -> bool {
        let panel = match drawer {
            super::Drawer::Actions => Panel::Actions,
            super::Drawer::Government => Panel::Government,
            super::Drawer::Forces => Panel::Forces,
            super::Drawer::Finance => Panel::Finance,
            _ => return false,
        };
        if panel == Panel::Forces { self.army_cash = 0; }
        self.selected[panel.index()].take().is_some()
    }

    pub(crate) fn dismiss(&mut self) -> bool {
        if self.military.take().is_some() {
            self.army_cash = 0;
            return true;
        }
        if self.pending.take().is_some() { return true; }
        if self.picker != Picker::None {
            self.picker = match self.picker {
                Picker::Banks => Picker::Loan,
                Picker::Field(..) => Picker::Fields,
                Picker::LandingPort => Picker::LandingArmy,
                _ => Picker::None,
            };
            return true;
        }
        self.army_cash = 0;
        false
    }
}

#[derive(Clone)]
struct Offer { title: String, detail: String, request: Request, confirm: bool }
#[derive(Clone)]
enum Request {
    Select(Panel, String), Bank(String), LandingArmy(String),
    LeverInspect(String), LeverAmplify(String), LeverReduce(String),
    LeverCash(String), LeverReferral(String), LeverLeverage(String), LeverBroker(String),
    Character(CharacterAction), CancelCharacter(u64), Enroll(String),
    Constitution(OrgId, ConstitutionCommand), Heir(Option<String>),
    Challenge(PoliticalChallenge), Endorse(String), ResolveChallenge(String),
    Army(army::Action),
    Blockade(String, Option<String>), Patrol(String, String, String), ReturnFleet(String),
    Destroyer(String,i64), BunkerDestroyer(String),
    EscortSeries(String,i64), RetireEscort(String),
    Cruiser(String,i64),
    Dreadnought(String,i64), Magazine(String,i64),
    Carrier(String,i64),
    FastWing(String,String,String,i64),
    Convoy(String,u64,String),
    Submarine(String,i64), BunkerOil(String,i64), CoastalPatrol(String,String),
    Sonar(String,i64),
    OceanBoat(String,i64), OceanPatrol(String,String,i64,i64),
    Landing { army: String, fleet: String, origin: String, destination: String },
    Loan(LoanOrder), Invest(String), Acquire(String, String),
    FieldOrder(String,AdminId,u8,i64),
    QuoteKit(String, String),
    SignKit(std::sync::Arc<wwo_map_lab::formal_bootstrap::freight::RetrofitCashQuote>, String, i64),
    KitStatus(String, String),
    FactoryStatus(String),
    FactoryRecord(String, String),
    KitRecord(String, String, String),
}

fn equipment_heading(w: &InitialWorld) -> String {
    format!("设备进度 · {}", super::pages::instant(w.clock().snapshot().total_minutes))
}

fn equipment_statement(w: &InitialWorld, firm: &str, op: &str, site: &str) -> io::Result<String> {
    let key = if op == site { "equipment".to_owned() } else { format!("equipment:{site}") };
    let mut details = w.allocation_view(op)?.items.into_iter()
        .filter(|item| item.id == key).map(|item| item.detail).collect::<Vec<_>>();
    if details.is_empty() { details.push("未查到在办设备订单或改装工程。".into()); }
    finance::kit_payments(w, firm, op, &mut details)?;
    Ok(details.join("\n"))
}

fn button(list: &mut List, label: impl Into<String>, c: Control) {
    list.button(label, super::Control::Operations(c));
}
fn back(list: &mut List, c: Control) {
    list.back(super::Control::Operations(c));
}
fn offer(list: &mut List, state: &State, title: impl Into<String>, detail: impl Into<String>, request: Request, confirm: bool) {
    let title = title.into();
    let control = offer_control(state, title.clone(), detail, request, confirm);
    list.button(title, control);
}
fn offer_control(state: &State, title: impl Into<String>, detail: impl Into<String>, request: Request, confirm: bool) -> super::Control {
    let mut offers = state.offers.borrow_mut();
    let index = offers.len();
    offers.push(Offer { title: title.into(), detail: detail.into(), request, confirm });
    super::Control::Operations(Control::Choose(index))
}
fn tabs(list: &mut List, state: &State, panel: Panel, labels: &[&str]) {
    list.tabs(labels.iter().enumerate().map(|(i, label)| (label.to_string(),
        super::Control::Operations(Control::Tab(panel, i)), state.tabs[panel.index()] == i)).collect());
}
fn progress(list: &mut List, label: impl Into<String>, value: u16) {
    list.entries.push(Entry::Progress(label.into(), f32::from(value.min(10_000)) / 10_000.));
}
fn actor(w: &InitialWorld) -> &str { &w.character().id }
fn org_name(w: &InitialWorld, id: &str) -> String { w.organization_display_name(id, false) }
fn person_name(w: &InitialWorld, id: &str) -> String {
    let original = w.person_profile(id).ok().map(|p| p.name).unwrap_or_default();
    names::entity_or("people", id, &original, false)
}
fn place_name(w: &InitialWorld, id: &str) -> String {
    names::entity_or("places", id, w.sources().places().get(id).map_or("", |p| p.name.as_str()), false)
}
fn district_name(map: &World, id: AdminId) -> String {
    map.fixed_admin_index(id).map(|i| {
        let r = &map.admin[i];
        names::entity_or("admin1", &r.id, &r.name, false)
    }).unwrap_or_else(|| "已登记政区".into())
}
fn local_district(w: &InitialWorld) -> Option<AdminId> { w.character_location(actor(w))?.admin_id }
fn ideology(index: usize) -> Ideology {
    wwo_map_lab::formal_bootstrap::ideology::IDEOLOGIES[index.min(4)]
}
const IDEOLOGY_LABELS: [&str; 5] = ["保守", "自由", "民族", "社会主义", "军国主义"];

pub(super) fn draw(display: &Display<'_>, list: &mut List, map: &World, w: &InitialWorld, kind: Panel) {
    let state = &display.hud.desk.operations;
    state.offers.borrow_mut().clear();
    if let Some(pending) = &state.pending {
        if let Request::KitRecord(firm, operator, _) | Request::FactoryRecord(firm, operator) = &pending.request {
            let current = if matches!(&pending.request, Request::FactoryRecord(..)) {
                w.player_factory_operator(firm)
            } else { w.player_retrofit_operator(firm) };
            if current.as_ref() == Some(operator) {
                list.heading(&pending.title);
                for line in pending.detail.lines() { list.text(line); }
            } else {
                list.note("经营权限已变，请重新查询。");
            }
            back(list, Control::Cancel);
            return;
        }
        if let Request::SignKit(quote, operator, minute) = &pending.request {
            if w.player_retrofit_operator(&quote.firm).as_ref() == Some(operator) {
                list.heading(&pending.title);
                finance::show_quote(list, w, quote, operator, *minute);
            } else {
                list.note("经营权限已变，原询价失效。");
            }
            back(list, Control::Cancel);
            return;
        }
        list.heading(&pending.title);
        list.text(&pending.detail);
        list.note("提交时将重新校验当前身份、资源和目标状态。");
        button(list, "确认提交", Control::Confirm);
        back(list, Control::Cancel);
        return;
    }
    match kind {
        Panel::Actions => actions::draw(list, state, map, w),
        Panel::Government => government::draw(list, state, map, w, &display.hud.affairs),
        Panel::Forces => forces::draw(list, state, map, w, display.hud.military_grid, display.skin.english()),
        Panel::Finance => finance::draw(list, state, map, w, display.skin.english()),
    }
}

#[cfg(feature = "visual-audit")]
pub(crate) fn select_audit_detail(state: &mut State, world: &InitialWorld, panel: Panel) -> io::Result<()> {
    match panel {
        Panel::Forces => {
            let (id, _) = world.naval_fleets().iter()
                .find(|(_, fleet)| world.player_commands_government(&fleet.government))
                .ok_or_else(|| io::Error::other("no fleet under the opening officeholder's command"))?;
            state.tabs[panel.index()] = 1;
            state.selected[panel.index()] = Some(id.clone());
        }
        Panel::Finance => {
            let (plant, _) = world.industrial_plants()
                .filter(|(plant, _)| Some(plant.polity.as_str()) == world.domestic_market())
                .max_by_key(|(_, batches)| *batches)
                .ok_or_else(|| io::Error::other("no registered domestic industrial enterprise"))?;
            let id = plant.organization();
            state.selected[panel.index()] = Some(id.clone());
            // The audit can inspect an existing plant without taking ownership.
            state.audit_enterprise = Some(id);
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn apply(control: Control, desk: &mut Desk, w: &mut InitialWorld, reduced: bool) -> io::Result<()> {
    // Cross-drawer links target a specific tab, independent of the last visit.
    match (desk.drawer, control) {
        (super::Drawer::Finance, Control::Tab(Panel::Actions, 2)) => desk.open(super::Drawer::Actions),
        (super::Drawer::Actions, Control::Tab(Panel::Finance, 0)) => desk.open(super::Drawer::Finance),
        _ => {}
    }
    let state = &mut desk.operations;
    let request = match control {
        Control::Tab(panel, tab) => {
            state.army_cash = 0;
            state.tabs[panel.index()] = tab.min(3);
            state.selected[panel.index()] = None;
            state.picker = Picker::None;
            state.pending = None;
            None
        }
        Control::Picker(picker) => { state.picker = picker; None }
        Control::Cancel => { state.dismiss(); None }
        Control::Amount(change) => { state.amount = state.amount.saturating_add(change).clamp(100, 1_000_000_000); None }
        Control::Interest(change) => { state.annual_rate_bp = state.annual_rate_bp.saturating_add_signed(change).clamp(100, 3000); None }
        Control::Term(change) => { state.periods = state.periods.saturating_add_signed(change).clamp(1, 120); None }
        Control::Ideology(index) => { state.ideology = index.min(4); None }
        Control::Leverage(id) => {
            if id.is_some_and(|id| !w.character_leverage_available(actor(w),id)) {
                return Err(io::Error::other("这份情报筹码已失效"));
            }
            desk.leverage=id;desk.offset=0;
            desk.message=if id.is_some(){"已选作下一次外交谈判筹码，须与交涉政府对应"}else{"已取消情报筹码选择"}.into();
            return Ok(());
        }
        Control::Choose(index) => {
            let chosen = state.offers.borrow().get(index).cloned().ok_or_else(|| io::Error::other("选项已失效，请重新打开面板"))?;
            if chosen.confirm { state.pending = Some(chosen); None } else { Some(chosen.request) }
        }
        Control::Confirm => Some(state.pending.take().ok_or_else(|| io::Error::other("当前没有待提交的决定"))?.request),
    };
    desk.offset = 0;
    desk.message.clear();
    let Some(request) = request else { return Ok(()); };
    match request {
        Request::Select(panel, id) => {
            state.army_cash = 0;
            state.selected[panel.index()] = Some(id);
            state.picker = Picker::None;
            return Ok(());
        }
        Request::QuoteKit(firm, target) => {
            let operator = w.player_retrofit_operator(&firm).ok_or_else(|| io::Error::other("无权为该厂询价"))?;
            let quote = w.inquire_player_retrofit(&firm, &target)?;
            let name = &wwo_map_lab::tech_pm::catalog().method(&target)?.name_zh;
            state.pending = Some(Offer {
                title: format!("{name} · 询价未签购"), detail: String::new(), confirm: true,
                request: Request::SignKit(std::sync::Arc::new(quote), operator, w.clock().snapshot().total_minutes),
            });
        }
        Request::FactoryStatus(firm) => {
            let op = w.player_factory_operator(&firm).ok_or_else(|| io::Error::other("工厂经营权限已变"))?;
            let detail = finance::factory_statement(w, &firm, &op)?;
            state.pending = Some(Offer {
                title: "生产收付与应收账".into(), detail,
                request: Request::FactoryRecord(firm, op), confirm: false,
            });
        }
        Request::KitStatus(firm, site) => {
            let op = w.player_retrofit_operator(&firm).ok_or_else(|| io::Error::other("设备经营权限已变"))?;
            state.pending = Some(Offer {
                title: equipment_heading(w),
                detail: equipment_statement(w, &firm, &op, &site)?,
                request: Request::KitRecord(firm, op, site), confirm: false,
            });
        }
        Request::Army(action) => {
            desk.message = action.apply(state, w, reduced).map_err(|e| io::Error::other(reason(&e)))?;
        }
        Request::Bank(id) => { state.bank = Some(id); state.picker = Picker::Loan; return Ok(()); }
        Request::LandingArmy(id) => { state.landing_army = Some(id); state.picker = Picker::LandingPort; return Ok(()); }
        request => {
            let result = execute(request, w);
            match result {
                Ok(message) => { state.picker = Picker::None; desk.message = message; }
                Err(error) => return Err(io::Error::other(reason(&error))),
            }
        }
    }
    Ok(())
}

fn execute(request: Request, w: &mut InitialWorld) -> io::Result<String> {
    let player = actor(w).to_owned();
    match request {
        Request::Enroll(org) => {
            if w.organization_directory_access(&org) == 0 {
                return Err(io::Error::other("本组织现已停止公开登记"));
            }
            w.join_local_association(&org)?;
            Ok("已登记为普通会员。代表派系或经营本会须另获授权。".into())
        }
        Request::Character(CharacterAction::Join { ref organization, covert: false })
            if w.organization_directory_access(organization) == 0 =>
                Err(io::Error::other("本组织现已停止公开登记")),
        Request::Character(order) => { w.start_character_action(&player, order)?; Ok("行动已开始，费用与占用时间已登记".into()) }
        Request::CancelCharacter(id) => { w.cancel_character_action(&player, id)?; Ok("行动已取消；按既有规则释放预留资本".into()) }
        Request::LeverInspect(org_id) => w.apply_player_lever_inspect(&org_id),
        Request::LeverAmplify(org_id) => w.apply_player_lever_amplify(&org_id),
        Request::LeverReduce(org_id) => w.apply_player_lever_reduce(&org_id),
        Request::LeverCash(org_id) => w.apply_player_lever_cash_bribe(&org_id),
        Request::LeverReferral(org_id) => w.apply_player_starter_referral(&org_id),
        Request::LeverLeverage(org_id) => w.apply_player_starter_leverage(&org_id),
        Request::LeverBroker(org_id) => w.apply_player_cross_org_broker(&org_id),
        Request::Constitution(key, command) => {
            w.issue_constitution_command(&key, command)?;
            Ok("已登记宪制议程操作".into())
        }
        Request::Heir(id) => { w.designate_will_heir(id.as_deref())?; Ok("意志继承安排已更新".into()) }
        Request::Challenge(order) => {
            if order.leader != player { return Err(io::Error::other("只能以当前人物发起行动")); }
            w.trigger_regime_challenge(order)?; Ok("罢工倡议已登记，仍需其他合资格人物支持".into())
        }
        Request::Endorse(id) => { w.endorse_regime_challenge(&id, &player)?; Ok("本人支持已登记".into()) }
        Request::ResolveChallenge(id) => {
            if w.regime_challenge(&id).is_none_or(|r| r.order.leader != player) { return Err(io::Error::other("仅发起人可以提交此项行动")); }
            let result = w.resolve_regime_challenge(&id)?;
            Ok(match result {
                wwo_map_lab::formal_bootstrap::regime::ChallengeOutcome::Defeated => "参与条件未满足，行动未能成功",
                wwo_map_lab::formal_bootstrap::regime::ChallengeOutcome::Strike => "罢工已生效，结果写回当前地区",
                wwo_map_lab::formal_bootstrap::regime::ChallengeOutcome::RivalGovernment => "政治行动已结算",
            }.into())
        }
        Request::Army(_) => unreachable!("army orders require a bound formation"),
        Request::Blockade(id, target) => { w.set_player_naval_blockade(&id, target.as_deref())?; Ok("舰队封锁命令已更新".into()) }
        Request::Patrol(id, route, zone) => { w.deploy_player_naval_fleet(&id, &route, &zone)?; Ok("舰队已接到出航命令".into()) }
        Request::ReturnFleet(id) => { w.return_player_naval_fleet(&id)?; Ok("舰队已接到返港命令".into()) }
        Request::Destroyer(id,price) => {w.order_player_destroyer(&id,price)?; Ok("船坞已收款，驱逐舰开工".into())}
        Request::EscortSeries(id,price)=>{w.player_order_series(&id,price)?; Ok("同船台两艘护航舰已付工料开工".into())}
        Request::RetireEscort(id)=>{w.retire_serial_escort(&id)?; Ok("该舰已退役，同批其他舰保留".into())}
        Request::Cruiser(id,price) => {w.order_player_cruiser(&id,price)?; Ok("船坞已收款，远洋巡洋舰开工".into())}
        Request::Dreadnought(id,price) => {w.order_player_dreadnought(&id,price)?; Ok("船坞已收款，无畏舰开工".into())}
        Request::Carrier(id,price) => {w.order_player_carrier(&id,price)?; Ok("船坞已收款，航母开工，舰载机须另购".into())}
        Request::Magazine(id,price) => {w.load_player_magazine(&id,price)?; Ok("无畏舰已实装四次主炮齐射用弹".into())}
        Request::FastWing(id,partner,edge,cap) => {
            w.order_fast_wing(&id,&partner,&edge,cap)?;
            Ok(if cap==0 {"已撤回次日高速同航班单"}else{"次日按上限核准实额。缺班、缺料、离港或航道失效则取消。"}.into())
        }
        Request::BunkerDestroyer(id) => {w.bunker_player_destroyer(&id)?; Ok("已购买并装载舰用煤".into())}
        Request::Submarine(id,price) => {w.order_player_submarine(&id,price)?; Ok("船坞已收款，近海潜艇开工".into())}
        Request::Sonar(id,price) => {w.fit_player_sonar(&id,price)?; Ok("主动声呐已装舰，待驻港试机".into())}
        Request::OceanBoat(id,price) => {w.order_player_ocean_boat(&id,price)?; Ok("船坞已收款，远洋潜艇开工".into())}
        Request::OceanPatrol(key,edge,out,total) => {w.order_player_ocean(&key,&edge,out,total)?; Ok("潜艇已出海，按预定航程搜索后返航".into())}
        Request::BunkerOil(key,price) => {w.bunker_player_submarine(&key,price)?; Ok("潜艇油舱已加满".into())}
        Request::CoastalPatrol(key,edge) => {w.order_player_coastal_patrol(&key,&edge)?; Ok("潜艇已出港巡逻".into())}
        Request::Convoy(id,ticket,edge) => {w.order_player_convoy(&id,ticket,&edge)?; Ok(format!("已集结护航，商船订舱号 {ticket}"))}
        Request::Landing { army, fleet, origin, destination } => {
            let id = format!("player_landing_{}_{}", w.clock().snapshot().total_minutes, w.amphibious_landings().len());
            w.order_player_amphibious_landing(&id, &army, &fleet, &origin, wwo_map_lab::formal_bootstrap::navy::LandingTarget::Port(destination))?;
            Ok("跨海登陆已下达；运输、补给与敌海岸条件由海军系统核验".into())
        }
        Request::FieldOrder(owner,d,crop,cap) => {
            w.set_player_field_order(&owner,d,crop,cap)?;
            Ok(if cap == 0 { "已暂停本田后续开支" } else { "田务授权已签署，审查日按实际采购付款" }.into())
        }
        Request::QuoteKit(..) | Request::KitStatus(..) | Request::FactoryStatus(..) => unreachable!("handled by the inquiry sheet"),
        Request::FactoryRecord(..) => Err(io::Error::other("生产账仅供查看")),
        Request::KitRecord(..) => Err(io::Error::other("设备进度仅供查看")),
        Request::SignKit(quote, operator, _) => {
            let receipt = w.accept_retrofit_cash_quote(&quote)?;
            let amount = w.organization_currency(&operator).amount(receipt.paid_centimes);
            if let Some(batch) = quote.installment_milli {
                let left = quote.machinery_milli - quote.previously_paid_milli.unwrap_or_default() - batch;
                return Ok(format!("本批已购 {:.3} 组，实付 {amount}。本批预计 {} 到货。待购 {:.3} 组，到齐后另核安装。",
                    batch as f64 / 1000., super::pages::instant(receipt.arrival_minute), left as f64 / 1000.));
            }
            Ok(format!("已签购 {} 批，实付 {amount}。预计 {} 到齐，请查设备进度。",
                receipt.lots.len(), super::pages::instant(receipt.arrival_minute)))
        }
        Request::Loan(mut order) => {
            order.id = format!("player_credit_{}_{}", w.clock().snapshot().total_minutes, w.private_credit().loans().count());
            w.apply_player_private_finance_order(PrivateFinanceOrder::Loan { order })?;
            Ok("贷款已获批并入账；购买机器后才会增加产能".into())
        }
        Request::Invest(loan) => {
            let id = format!("player_machinery_{}_{}", w.clock().snapshot().total_minutes, w.private_credit().investment_count());
            w.apply_player_private_finance_order(PrivateFinanceOrder::Invest { id, loan, commodity: "machinery".into(), quantity_milli: 1000 })?;
            Ok("一单位机器已购入并安装，真实库存与产能已更新".into())
        }
        Request::Acquire(borrower, acquirer) => { w.apply_player_private_finance_order(PrivateFinanceOrder::Acquire { borrower, acquirer })?; Ok("收购已结算，资产与人员转移已登记".into()) }
        Request::Select(..) | Request::Bank(..) | Request::LandingArmy(..) => unreachable!("navigation handled before domain dispatch"),
    }
}

/// Brief Chinese feedback for domain diagnostics; internal IDs never become button text.
fn reason(error: &io::Error) -> String {
    let raw = error.to_string();
    if raw.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
        && !["organization:", "person:", "firm:", "account:", "site:", "place:", "market:", " ID", "station.", "voyage."].iter().any(|id| raw.contains(id)) {
        return raw;
    }
    let label = if raw.contains("voluntary enlistment") { "须在公开军团驻地，18 至 64 岁且无在途、服役或工作安排" }
    else if raw.contains("commander or unit") || raw.contains("military counterparty") { "指挥权限或军团状态已变化，暂不能执行" }
    else if raw.contains("permanent seat") { "已有常任主将，无法直接替任" }
    else if raw.contains("local recruiting site") || raw.contains("local pool") { "须先到达有登记兵源的聚落" }
    else if raw.contains("cannot desert") { "交战、候战、登船或本人任主将时不能脱队" }
    else if raw.contains("complete military alignment") { "同属多个军团，须先结算各军团站队" }
    else if raw.contains("land march crosses water") { "陆路不通，请改走海运" }
    else if raw.contains("timed commitment") { "已有进行中的行动、工作或行程" }
    else if raw.contains("insufficient funds") { "资金、人脉或隐蔽度不足" }
    else if raw.contains("already belongs") { "已经是该组织成员" }
    else if raw.contains("outside") || raw.contains("local") || raw.contains("location") { "人物须先到达对应地区" }
    else if raw.contains("standing") || raw.contains("influence") || raw.contains("support base") { "组织身份或影响力尚不足" }
    else if raw.contains("civilian") || raw.contains("adult") { "须为在世成年平民，且未服役或在途" }
    else if raw.contains("cash reserve") || raw.contains("collateral") { "银行可用现金、授信额度或抵押价值不足" }
    else if raw.contains("credit requires") || raw.contains("registered industrial") { "此企业尚无可办理信贷的登记工业场地" }
    else if raw.contains("loan terms") || raw.contains("banking panic") { "银行、贷款条款或借款企业当前不符合条件" }
    else if raw.contains("majority") || raw.contains("approval") { "尚未获得法定多数同意" }
    else if raw.contains("officer") || raw.contains("electorate") || raw.contains("voter") { "当前人物没有该项政务权限" }
    else if raw.contains("engaged") || raw.contains("embarked") || raw.contains("unavailable") { "部队正在交战、航行或承担其他任务" }
    else if raw.contains("declared") || raw.contains("war") { "须先具备有效宣战及敌方目标" }
    else if raw.contains("coal") || raw.contains("fuel") { "舰队燃煤不足，无法完成该航程" }
    else if raw.contains("march to embarkation") { "军团须先行军到舰队所在港口" }
    else if raw.contains("capacity") { "可用运力、产能或数量上限不满足要求" }
    else if raw.contains("route") || raw.contains("harbour") { "当前没有可通行的航路或港口权限" }
    else if raw.contains("ineligible initiator") { "发起人须为当地有劳动合同且尚未排班的工人" }
    else if raw.contains("command") || raw.contains("mandate") { "当前人物没有所需的指挥或经营权限" }
    else { "当前条件不满足：请核对身份、所在地、资金及进行中的任务" };
    label.into()
}
