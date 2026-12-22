//! Read-only command previews. Submission still uses the authoritative player command.
use super::{invalid, CrisisKind, Decision, InitialWorld, Occurrence, Scope};
use std::io;
use crate::formal_bootstrap::regime::{CentralDecision, LocalGovernance};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerCrisisOption {
    pub crisis_id: u64,
    pub government: Option<String>,
    pub share_bp: u16,
    pub label: &'static str,
    pub detail: String,
    pub decision: Option<Decision>,
    pub disabled_reason: Option<&'static str>,
}

impl InitialWorld {
    fn crisis_current_owner<'a>(&'a self, row: &'a Occurrence) -> Option<&'a str> {
        match row.signal.scope {
            Scope::District(id) => self.administration().get(id)?.controlling_government_org_id.as_deref(),
            _ => Some(&row.signal.government),
        }
    }

    /// Active records under the player's current government mandate. Completed
    /// choices remain visible until the crisis itself recovers.
    pub fn player_active_crises(&self) -> impl Iterator<Item = &Occurrence> {
        self.active_dynamic_crises().filter(|row| {
            row.signal.kind != CrisisKind::TechFirstBreakthrough || row.signal.leader.as_deref()
                .is_some_and(|owners| owners.split('|').all(|id| self.player_controls_research(id)))
        }).filter(|row| self.crisis_current_owner(row)
            .is_some_and(|owner| self.political_successor(owner).is_none() && self.player_directs(owner)))
    }

    pub fn has_external_public_crises(&self) -> bool {
        self.active_dynamic_crises().any(|row| row.signal.kind != CrisisKind::TechFirstBreakthrough
            && !self.crisis_current_owner(row).is_some_and(|id| self.player_directs(id)))
    }

    pub fn player_crisis_disabled_reason(&self, id: u64) -> Option<&'static str> {
        let Some(row) = self.dynamic_crisis_log().iter().find(|row| row.id == id) else {
            return Some("该危机记录已失效");
        };
        if !row.active() { return Some("危机已经解除"); }
        if row.choice.is_some() { return Some("已经提交决定，正在观察结果"); }
        let Some(owner) = self.crisis_current_owner(row) else { return Some("该地区暂时没有实控政府"); };
        if self.political_successor(owner).is_some() { return Some("原政府已经退出，等待辖区移交"); }
        if !self.player_directs(owner) { return Some("你没有当地政府的决策权限"); }
        None
    }

    /// The share is an explicit UI choice, applied to existing stock or free cash.
    /// This function neither reserves nor creates any funds, food, votes or troops.
    pub fn player_crisis_options(&self, id: u64, share_bp: u16) -> Vec<PlayerCrisisOption> {
        let Some(row) = self.dynamic_crisis_log().iter().find(|row| row.id == id) else { return Vec::new(); };
        let owner = self.crisis_current_owner(row).unwrap_or(&row.signal.government);
        let permission = self.player_crisis_disabled_reason(id)
            .or((!(1..=10_000).contains(&share_bp)).then_some("调拨份额必须大于零且不超过全部可用资源"));
        let share = i64::from(share_bp.clamp(1, 10_000));
        let fraction = |amount: i64| (i128::from(amount.max(0)) * i128::from(share) / 10_000) as i64;
        let money = self.organization_currency(owner);
        let treasury = self.ledger.default_account(owner)
            .filter(|a| a.account_id == format!("account:treasury:{owner}"))
            .map_or(0, |a| a.available);
        let mut options = Vec::new();
        let mut add = |label, detail, decision, reason| options.push(PlayerCrisisOption {
            crisis_id: id, government: self.crisis_current_owner(row).map(str::to_owned), share_bp,
            label, detail, decision, disabled_reason: permission.or(reason),
        });
        use CrisisKind::*;
        match row.signal.kind {
            Famine => {
                let food = row.signal.center.as_deref().and_then(|center| {
                    let node = self.macro_economy.local.get(center)?;
                    node.goods.iter().filter(|(good, stock)| self.macro_economy.is_staple(good)
                        && stock.inventory.is_finite() && stock.inventory >= 0.001)
                        .max_by(|a, b| a.1.inventory.total_cmp(&b.1.inventory))
                        .map(|(good, stock)| (center, node, good, stock))
                });
                let mut paid = None;
                let mut requisition = None;
                let mut food_detail = "当地没有可调拨的现粮".to_owned();
                let mut paid_reason = Some("当地没有可调拨的现粮");
                let mut requisition_reason = paid_reason;
                if let Some((center, node, good, stock)) = food {
                    let available_milli = (stock.inventory * 1000.).floor().min(1_000_000_000.) as i64;
                    let milli = fraction(available_milli);
                    if let Ok((_, amount)) = self.macro_economy.credit_spot_quote(&node.unit, center, good, milli) {
                        let (label, _, unit) = self.macro_economy.commodity_info(good).unwrap_or(("粮食", "", "单位"));
                        food_detail = format!("{label}现有 {:.3} {unit}；按单次可调拨现粮 {:.3} {unit} 的 {:.2}% 调拨 {:.3} {unit}，现价估值 {}。",
                            stock.inventory, available_milli as f64 / 1000., share as f64 / 100., milli as f64 / 1000., money.amount(amount));
                        let stored = node.relief_food.get(good).copied().unwrap_or(0.);
                        let capacity = stored + milli as f64 / 1000. <= crate::formal_ledger::MAX_AMOUNT as f64 / 1000.;
                        requisition_reason = (!capacity).then_some("公共配给储备已满");
                        paid_reason = requisition_reason.or((treasury < amount).then_some("国库可用余额不足，可调低份额"));
                        paid = Some(Decision::Relief { good: good.clone(), quantity_milli: milli });
                        requisition = Some(Decision::Requisition { good: good.clone(), quantity_milli: milli });
                    }
                }
                add("开仓赈灾", format!("{food_detail} 国库可用 {}，购得实粮转入公共配给储备。", money.amount(treasury)), paid, paid_reason);
                add("紧急免税进口", "持续30日免税；须有实际贸易供给，不能立即增加粮食。".into(), Some(Decision::DutyHoliday), None);
                add("强力征粮", format!("{food_detail} 无偿征入公共配给储备；将增加激进倾向。"), requisition, requisition_reason);
            }
            GeneralStrike => {
                add("劳资调解", "工资提高20%，缓解停工；企业承担增加的工资支出。".into(), Some(Decision::MediateWages), None);
                add("有限妥协", "工资提高10%，缓解停工；企业承担增加的工资支出。".into(), Some(Decision::LimitedConcession), None);
                let reason = self.crisis_enforcement_reason(row, owner, treasury);
                add("军警镇压", format!("国库可用 {}，支出{}；须有已部署且补给正常的驻军，将增加激进倾向。", money.amount(treasury), money.amount(500)), Some(Decision::Suppress), reason);
            }
            BankingPanic => {
                let bank = match &row.signal.scope { Scope::Bank(id) => self.private_credit().banks().find(|b| &b.organization == id), _ => None };
                let unavailable = bank.is_none_or(|b| matches!(b.status, crate::formal_bootstrap::finance::private_credit::BankStatus::Closed));
                let retiring = bank.is_some_and(|b| matches!(b.status, crate::formal_bootstrap::finance::private_credit::BankStatus::WindingDown));
                let amount = fraction(treasury);
                add("国库注资救助", format!("国库可用现金 {}，拨付其中的 {:.2}%，共 {}。", money.amount(treasury), share as f64 / 100., money.amount(amount)),
                    (amount > 0).then_some(Decision::Rescue { centimes: amount }),
                    unavailable.then_some("银行已经关闭或不再登记").or(retiring.then_some("银行已经进入清退，不再接收注资"))
                        .or((amount <= 0).then_some("国库没有足够可用现金"))
                        .or(bank.is_some_and(|b| b.capital_paid > crate::formal_ledger::MAX_AMOUNT - amount).then_some("本次注资将超出银行资金上限")));
                add("银行倒闭出清", "停止经营并进入清算，存款与债权按现有资产处理。".into(), Some(Decision::WindDown), unavailable.then_some("银行已经关闭或不再登记"));
            }
            IndustrialMonopoly => {
                add("反托拉斯限价", "商品价格上限为基准价的110%；不改变已有货物所有权。".into(), Some(Decision::PriceCap), None);
                let available = row.signal.leader.as_deref().and_then(|id| self.organization(id))
                    .and_then(|o| o.firm.as_deref().and_then(|firm| self.ledger.default_account(firm))
                        .filter(|a| o.account.as_deref() == Some(a.account_id)))
                    .map_or(0, |a| a.available);
                let amount = fraction(available);
                add("特许保护换税收", format!("经营者可用现金 {}，收取其中的 {:.2}%，共 {}，转入国库。", money.amount(available), share as f64 / 100., money.amount(amount)),
                    (amount > 0).then_some(Decision::Charter { centimes: amount }),
                    (amount <= 0).then_some("经营者没有足够可用现金"));
            }
            RevolutionaryUpheaval => {
                let reason = match self.regime_government(owner) {
                    None => Some("尚未登记政府章程"),
                    Some(g) if g.motion.is_some() => Some("已有待决提案，请先处理政务议程"),
                    Some(g) if g.cabinet().leader.is_none() => Some("当前政府首脑空缺"),
                    Some(g) if g.clauses().central == CentralDecision::ParliamentaryMajority
                        && g.clauses().local == LocalGovernance::ElectedCouncils => Some("议会与地方选举条款已经确立"),
                    _ => None,
                };
                add("立宪／议会改革", "进入已有修正案程序；须获法定通过后才产生改革效果。".into(), Some(Decision::ParliamentaryReform), reason);
                let reason = self.crisis_enforcement_reason(row, owner, treasury);
                add("军事戒严", format!("国库可用 {}，支出{}；须有管辖区内可用驻军，将增加激进倾向。", money.amount(treasury), money.amount(500)), Some(Decision::MartialLaw), reason);
            }
            TechFirstBreakthrough => (),
        }
        options
    }

    /// A confirmed quote is not a capability: validate its stable occurrence,
    /// government, amount and availability again, then use the existing command.
    pub fn submit_player_crisis_option(&mut self, id: u64, share_bp: u16, preview: &PlayerCrisisOption) -> io::Result<()> {
        if preview.crisis_id != id || preview.share_bp != share_bp {
            return Err(invalid("危机或调拨份额已经改变，请重新选择"));
        }
        self.refresh_crisis_response_governments();
        self.refresh_crisis_reform_choices();
        let current = self.player_crisis_options(id, share_bp).into_iter()
            .find(|option| option.label == preview.label)
            .ok_or_else(|| invalid("该危机选项已经失效"))?;
        if let Some(reason) = current.disabled_reason { return Err(invalid(reason)); }
        if current != *preview { return Err(invalid("权限、库存或费用已经变化，请重新确认")); }
        let decision = current.decision.ok_or_else(|| invalid("当前没有可提交的危机决策"))?;
        self.choose_player_dynamic_crisis(id, decision)
    }

    fn crisis_enforcement_reason(&self, row: &Occurrence, owner: &str, treasury: i64) -> Option<&'static str> {
        let deployed = self.armies().iter().any(|(id, army)| {
            let district = match row.signal.scope { Scope::District(d) => Some(d), Scope::Government(_) => self.deployed_district(army), _ => None };
            district.is_some_and(|d| self.can_garrison(owner, d, id))
        });
        let supplier = self.political_organization(owner).and_then(|o| o.opening_polity_id.as_deref())
            .and_then(|id| id.strip_prefix("state:"))
            .is_some_and(|unit| self.macro_economy.markets().contains_key(unit));
        (!deployed).then_some("管辖区内没有补给正常的可用驻军")
            .or((!supplier).then_some("尚无可支付的军警补给市场"))
            .or((treasury < 500).then_some("国库可用余额不足以支付本次军警开支"))
    }
}

