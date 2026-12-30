//! Personal intelligence uses recorded world facts, never invented offences.
//! Thirty-day validity, twelve negotiation points and garrison brokerage prices
//! are explicit gameplay assumptions, not historical estimates.
use super::*;
use crate::{formal_bootstrap::{army::ArmySupply, dynamic_crises::{CrisisKind, Scope},
    organization_diplomacy::{Conflict, DiplomaticOrder, ProposalAssessment}},
    formal_ledger::{MAX_AMOUNT, PaymentLeg}, negotiation_balance::{meeting::Choices, ChipKind, Pan}};

pub(in crate::formal_bootstrap) const LEVERAGE_LIFETIME: i64 = 30 * MINUTES_PER_DAY;
const LEVERAGE_WEIGHT: f64 = 12.;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum LeverageSource {
    DynamicCrisis { crisis: u64, kind: CrisisKind },
    /// A named service transfer, not misconduct by the original government.
    ArmyDesertion { person: String, from: String, to: String },
}
impl LeverageSource {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ArmyDesertion { .. } => "脱队记录（仅针对本人）",
            Self::DynamicCrisis { kind, .. } => match kind {
                CrisisKind::Famine => "饥荒与赈济压力资料",
                CrisisKind::GeneralStrike => "罢工与劳资争议资料",
                CrisisKind::BankingPanic => "银行挤兑与偿付压力资料",
                CrisisKind::IndustrialMonopoly => "市场垄断与管制压力资料",
                CrisisKind::RevolutionaryUpheaval => "政局动荡资料",
                CrisisKind::TechFirstBreakthrough => "科技首报资料",
            },
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LeverageUse {
    pub minute: i64,
    pub order: DiplomaticOrder,
    /// True is the offered (left) pan, false the requested (right) pan.
    pub choices: [Option<bool>; 4],
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed_sequence: Option<u64>,
    pub office_history: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LeverageDossier {
    pub id: u64,
    pub owner: String,
    pub government: String,
    pub source: LeverageSource,
    pub collected_minute: i64,
    pub expires_minute: i64,
    #[serde(default)] pub used: Option<LeverageUse>,
}

impl LeverageDossier {
    pub(crate) fn targets(&self, person: &str, organization: &str) -> bool {
        match &self.source {
            LeverageSource::DynamicCrisis { .. } => self.government == organization,
            LeverageSource::ArmyDesertion { person: subject, .. } => subject == person,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SubversionTarget { pub army: String, pub government: String, pub funds: i64 }

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "context", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum IntrigueContext {
    Evidence { source: LeverageSource },
    Garrison { from: String, pool: String, strength: u64, wounded: u64, district: AdminId,
        office_history: usize, #[serde(default)] completed_office_history: Option<usize> },
}

fn subversion_cost(strength: u64, wounded: u64) -> Option<i64> {
    let members = strength.checked_add(wounded)?;
    i64::try_from(members.div_ceil(10)).ok()?.checked_add(100).filter(|n| *n <= MAX_AMOUNT / 2)
}
fn saved_choices(choices: Choices) -> [Option<bool>; 4] { choices.map(|pan| pan.map(|pan| pan == Pan::Left)) }

impl InitialWorld {
    pub fn character_leverage<'a>(&'a self, actor: &'a str) -> impl Iterator<Item = &'a LeverageDossier> {
        self.character_actions.leverage.values().filter(move |dossier| dossier.owner == actor)
    }

    /// The named holder may present this service record only against its subject.
    /// An old cabinet colleague, successor, or government cannot inherit it.
    pub fn personal_leverage_available(&self, actor: &str, subject: &str, id: u64) -> bool {
        let Some(d) = self.character_actions.leverage.get(&id) else { return false };
        matches!(&d.source, LeverageSource::ArmyDesertion { person, .. } if person == subject)
            && d.id == id && d.owner == actor && d.used.is_none()
            && self.population.unit_for_person(actor).is_some()
            && self.population.unit_for_person(subject).is_some()
            && (d.collected_minute..d.expires_minute).contains(&self.clock.snapshot().total_minutes)
    }

    /// Government diplomacy requires a current crisis, never a private offence.
    pub fn character_leverage_available(&self, actor: &str, id: u64) -> bool {
        self.character_actions.leverage.get(&id).is_some_and(|dossier| dossier.owner == actor && dossier.used.is_none()
            && (dossier.collected_minute..dossier.expires_minute).contains(&self.clock.snapshot().total_minutes)
            && self.current_crisis_source(&dossier.source, &dossier.government))
    }

    pub fn leverage_targets(&self, actor: &str) -> Vec<String> {
        self.government_roster().filter_map(|row| self.gatherable_leverage(actor, &row.identity.id)
            .ok().map(|_| row.identity.id.clone())).collect()
    }

    pub(in crate::formal_bootstrap) fn referenced_crises(&self) -> BTreeSet<u64> {
        self.character_actions.records.values().filter_map(|r| match &r.intrigue {
            Some(IntrigueContext::Evidence { source: LeverageSource::DynamicCrisis { crisis, .. } }) => Some(*crisis),
            _ => None,
        }).collect()
    }

    fn crisis_source_exists(&self, source: &LeverageSource, government: &str, minute: i64) -> bool {
        let LeverageSource::DynamicCrisis { crisis, kind } = source else { return false };
        *kind != CrisisKind::TechFirstBreakthrough && self.dynamic_crisis_log().iter().any(|row|
            row.id == *crisis && row.signal.kind == *kind && row.signal.government == government
                && row.opened_day <= minute / MINUTES_PER_DAY
                && row.resolved_day.is_none_or(|day| day >= minute / MINUTES_PER_DAY))
    }

    fn current_crisis_source(&self, source: &LeverageSource, government: &str) -> bool {
        let LeverageSource::DynamicCrisis { crisis, kind } = source else { return false };
        self.diplomatic_actor(government) && self.active_dynamic_crises().any(|row|
            row.id == *crisis && row.signal.kind == *kind && row.signal.government == government
                && row.response_government.as_deref().unwrap_or(&row.signal.government) == government)
    }

    pub(super) fn gatherable_leverage(&self, actor: &str, government: &str) -> io::Result<LeverageSource> {
        let district = self.character_location(actor).and_then(|location| location.admin_id)
            .ok_or_else(|| invalid("搜集资料须身处已登记的政区"))?;
        if !self.diplomatic_actor(government) || self.administration().get(district)
            .and_then(|row| row.controlling_government_org_id.as_deref()) != Some(government) {
            return Err(invalid("只能调查当前所在政区的实控政府"));
        }
        self.active_dynamic_crises().filter(|row| row.signal.government == government
            && row.signal.kind != CrisisKind::TechFirstBreakthrough
            && row.response_government.as_deref().unwrap_or(&row.signal.government) == government
            && (row.signal.scope == Scope::District(district) || row.signal.scope == Scope::Government(government.into())
                || row.signal.center.as_deref().is_some_and(|place| self.character_location_at(place).admin_id == Some(district))))
            .map(|row| LeverageSource::DynamicCrisis { crisis: row.id, kind: row.signal.kind })
            .find(|source| !self.character_leverage(actor).any(|dossier| dossier.government == government && dossier.source == *source))
            .ok_or_else(|| invalid("当地暂无尚未搜集的真实危机资料；同一事实不能重复生成筹码"))
    }

    pub fn subversion_targets(&self, actor: &str) -> Vec<SubversionTarget> {
        let Some(government) = self.regime_office_for(actor) else { return Vec::new() };
        self.armies().iter().filter_map(|(id, army)| {
            let funds = subversion_cost(army.strength, army.condition.wounded)?;
            self.validate_subversion(actor, id, government, funds).ok()?;
            Some(SubversionTarget { army: id.clone(), government: government.into(), funds })
        }).collect()
    }

    pub(super) fn validate_subversion(&self, actor: &str, id: &str, government: &str, funds: i64) -> io::Result<()> {
        if !self.government_signatory(government, actor) {
            return Err(invalid("策反须由有权接收部队的政府首长或代理人发起"));
        }
        let army = self.armies().get(id).filter(|a| self.military_counter_public(a))
            .ok_or_else(|| invalid("目标军团不存在"))?;
        // An army may retain its former government for service history after
        // it leaves. A nominally affiliated mutinous garrison is still eligible.
        if !self.military_organization(&army.organization).and_then(|unit| unit.parent())
            .is_some_and(|parent| parent.as_str() == army.government) {
            return Err(invalid("目标军团已脱离原政府建制"));
        }
        let district = self.character_location(actor).and_then(|location| location.admin_id)
            .ok_or_else(|| invalid("策反须身处目标驻军政区"))?;
        if army.strength == 0 || self.deployed_district(army) != Some(district)
            || !self.bilateral_relation(government, &army.government).is_some_and(|pair| pair.conflict == Conflict::War)
            || army.destination.is_some() || self.armies.engaged(id) || self.armies.pending.iter().any(|pending| pending == id)
            || self.amphibious_landings().values().any(|landing| landing.army == id) {
            return Err(invalid("须为本地敌对驻军，且未行军、交战、候战或参与海军运输"));
        }
        if army.morale > 40 || army.supply != ArmySupply::CutOff {
            return Err(invalid("目标须已断供且士气不高于四成，不能凭空制造倒戈"));
        }
        if army.effective_composition().armor > 0 && !self.armor_available(government) {
            return Err(invalid("接收政府尚不能维持目标装甲编制"));
        }
        let minimum = subversion_cost(army.strength, army.condition.wounded)
            .ok_or_else(|| invalid("目标编制超出联络资金支持范围"))?;
        if !(minimum..=MAX_AMOUNT / 2).contains(&funds) { return Err(invalid("策反资金不足或超出账本上限")); }
        Ok(())
    }

    pub(super) fn character_intrigue_context(&self, actor: &str, order: &CharacterAction) -> io::Result<Option<IntrigueContext>> {
        Ok(match order {
            CharacterAction::GatherLeverage { government } => Some(IntrigueContext::Evidence { source: self.gatherable_leverage(actor, government)? }),
            CharacterAction::SubvertTroops { army, government, .. } => {
                let target = &self.armies()[army];
                Some(IntrigueContext::Garrison { from: target.government.clone(), pool: target.pool.clone(),
                    strength: target.strength, wounded: target.condition.wounded,
                    district: self.deployed_district(target).ok_or_else(|| invalid("目标驻军位置不明"))?,
                    office_history: self.office_history_count(government).ok_or_else(|| invalid("接收政府任职记录不明"))?,
                    completed_office_history: None })
            }
            _ => None,
        })
    }

    pub(super) fn complete_character_intrigue(&mut self, record: &CharacterActionRecord) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        match (&record.order, &record.intrigue) {
            (CharacterAction::GatherLeverage { government }, Some(IntrigueContext::Evidence { source })) => {
                if !self.current_crisis_source(source, government)
                    || self.character_leverage(&record.actor).any(|dossier| dossier.government == *government && dossier.source == *source) {
                    return Err(invalid("原调查事实已消退、变更管辖或已入库，未生成新筹码"));
                }
                let expires = now.checked_add(LEVERAGE_LIFETIME).filter(|minute| *minute <= MAX_AMOUNT)
                    .ok_or_else(|| invalid("资料有效期超出支持时钟"))?;
                self.character_actions.leverage.insert(record.id, LeverageDossier { id: record.id, owner: record.actor.clone(),
                    government: government.clone(), source: source.clone(), collected_minute: now, expires_minute: expires, used: None });
            }
            (CharacterAction::SubvertTroops { army, government, .. }, Some(IntrigueContext::Garrison {
                from, pool, strength, wounded, district, .. })) => {
                let target = &self.armies()[army];
                if target.government != *from || target.pool != *pool || target.strength != *strength
                    || target.condition.wounded != *wounded || self.deployed_district(target) != Some(*district) {
                    return Err(invalid("原目标效忠、位置或编制已经变化，策反终止"));
                }
                let prepared = self.prepare_subverted_army(army, government)?;
                let office_history = self.office_history_count(government).ok_or_else(|| invalid("接收政府任职记录不明"))?;
                let from_account = self.ledger.default_account(&record.actor).ok_or_else(|| invalid("行动人账户不存在"))?.account_id.to_owned();
                let reference = format!("character-subversion:{}", record.id);
                let hold = record.hold();
                let military_parent = self.military_parent_id(government)?;
                self.ledger.batch_payment(&reference, &[PaymentLeg { id: &reference, from: &from_account,
                    to: SERVICE_ACCOUNT, amount: record.quote.capital, kind: "service_fee", reference: army }], now,
                    &BTreeMap::from([(hold.as_str(), record.quote.capital)]))?;
                // Service reservations and carried equipment stay with the same
                // army ID. No residents, soldiers, supplies or treasury cash are minted.
                self.change_military_parent(&prepared.organization, &military_parent)?;
                self.armies.units.insert(army.clone(), prepared);
                self.release_departed_garrison_leases(from);
                self.armies.pending.retain(|id| id != army);
                self.administrative_market_book = None;
                if let Some(IntrigueContext::Garrison { completed_office_history, .. }) =
                    &mut self.character_actions.records.get_mut(&record.id).unwrap().intrigue {
                    *completed_office_history = Some(office_history);
                }
            }
            _ => return Err(invalid("秘密行动缺少原始目标记录")),
        }
        Ok(())
    }

    pub fn assess_proposal_with_leverage(&self, actor: &str, order: &DiplomaticOrder, id: u64) -> io::Result<ProposalAssessment> {
        let dossier = self.character_actions.leverage.get(&id).ok_or_else(|| invalid("未持有这份资料"))?;
        if dossier.government != order.counterparty || !self.character_leverage_available(actor, id) {
            return Err(invalid("资料归属、交涉对象或有效期不符，或相关危机已经消退"));
        }
        if !self.government_signatory(&order.issuer, actor) { return Err(invalid("当前人物没有提案政府的外交权限")); }
        let mut assessment = self.assess_proposal(order)?;
        let chip = assessment.chips.iter_mut().find(|chip| chip.kind == ChipKind::LeverageThreat)
            .ok_or_else(|| invalid("当前提案没有施压筹码"))?;
        chip.weight += LEVERAGE_WEIGHT;
        chip.label = format!("{}；核实资料 +12", chip.label);
        Ok(assessment)
    }

    /// Using the dossier reveals it: accepted and rejected proposals both spend
    /// it once. Retries of that exact order and placement return the prior result.
    pub fn submit_placed_proposal_with_leverage(&mut self, actor: &str, order: DiplomaticOrder, choices: Choices, id: u64) -> io::Result<bool> {
        let dossier = self.character_actions.leverage.get(&id).ok_or_else(|| invalid("资料不存在"))?;
        if dossier.owner != actor { return Err(invalid("不能使用他人的资料")); }
        let placement = saved_choices(choices);
        if let Some(used) = &dossier.used {
            return if used.order == order && used.choices == placement { Ok(used.accepted) }
                else { Err(invalid("资料已经用于另一笔交涉")) };
        }
        if choices[ChipKind::LeverageThreat.index()] != Some(Pan::Left) {
            return Err(invalid("使用资料须将施压筹码放入左盘"));
        }
        if self.recent_diplomatic_event(&order.id).is_some()
            || self.character_actions.leverage.values().any(|dossier| dossier.used.as_ref().is_some_and(|used| used.order.id == order.id)) {
            return Err(invalid("这笔外交提案编号已经使用"));
        }
        let sequence = self.check_diplomatic_draft(&order)?;
        let minute = self.clock.snapshot().total_minutes;
        let accepted = self.assess_proposal_with_leverage(actor, &order, id)?.accepts_choices(&order, choices);
        let office_history = self.office_history_count(&order.issuer).ok_or_else(|| invalid("提案政府任职记录不明"))?;
        if accepted {
            if let Err(error) = self.apply_diplomatic_order(order.clone()) {
                if !self.validates_diplomatic_commit(&order, minute, sequence) { return Err(error); }
            }
        } else {
            self.finalize_unused_diplomatic_draft(&order)?;
        }
        self.character_actions.leverage.get_mut(&id).unwrap().used = Some(LeverageUse {
            minute, order, choices: placement, accepted, committed_sequence: accepted.then_some(sequence), office_history });
        Ok(accepted)
    }

    /// Bind the old dossier proof to a validated legacy event before its
    /// report is evicted. A spent dossier owns this proof, not the display log.
    pub(in crate::formal_bootstrap) fn migrate_legacy_diplomatic_proofs(&mut self) -> io::Result<()> {
        let mut proofs = Vec::new();
        let mut spent = Vec::new();
        for (&id, dossier) in &self.character_actions.leverage {
            let Some(used) = dossier.used.as_ref() else { continue; };
            if used.committed_sequence.is_some() {
                return Err(invalid("legacy leverage unexpectedly has a compact sequence"));
            }
            spent.push(used.order.id.clone());
            if used.accepted {
                let sequence = self.recent_diplomatic_event(&used.order.id)
                    .filter(|event| event.minute == used.minute && event.order == used.order)
                    .and_then(|event| event.sequence)
                    .ok_or_else(|| invalid("legacy leverage has no committed diplomatic order"))?;
                proofs.push((id, sequence));
            }
        }
        for id in spent { self.reserve_legacy_diplomatic_identity(&id)?; }
        for (id, sequence) in proofs {
            self.character_actions.leverage.get_mut(&id).unwrap().used.as_mut().unwrap()
                .committed_sequence = Some(sequence);
        }
        Ok(())
    }

    pub(super) fn validate_character_intrigue(&self) -> io::Result<()> {
        let mut dossiers = self.desertion_dossier_ids()?;
        let mut sources = BTreeSet::new();
        let mut proposals = BTreeSet::new();
        let mut commit_sequences = BTreeSet::new();
        let mut loyalties: BTreeMap<&str, (&str, i64)> = BTreeMap::new();
        for record in self.character_actions.records.values() {
            let success = record.outcome == ActionOutcome::Succeeded;
            match (&record.order, &record.intrigue) {
                (CharacterAction::GatherLeverage { government }, Some(IntrigueContext::Evidence { source })) => {
                    if !self.crisis_source_exists(source, government, record.start_minute) {
                        return Err(invalid("搜集行动缺少当时存在的真实危机来源"));
                    }
                    if !success { continue; }
                    let minute = record.completed_minute.ok_or_else(|| invalid("资料行动未完成"))?;
                    let dossier = self.character_actions.leverage.get(&record.id).ok_or_else(|| invalid("已完成调查缺少个人资料库存"))?;
                    if dossier.id != record.id || dossier.owner != record.actor || dossier.government != *government
                        || dossier.source != *source || dossier.collected_minute != minute
                        || dossier.expires_minute != minute.checked_add(LEVERAGE_LIFETIME).ok_or_else(|| invalid("资料到期时间溢出"))?
                        || dossier.expires_minute > MAX_AMOUNT || !self.crisis_source_exists(source, government, minute) {
                        return Err(invalid("资料库存与正式调查结果不符"));
                    }
                    let LeverageSource::DynamicCrisis { crisis, .. } = source else {
                        return Err(invalid("个人脱队记录不能作为政府危机入库"));
                    };
                    if !sources.insert((&record.actor, government, crisis)) { return Err(invalid("同一事实重复生成了个人资料")); }
                    if !dossiers.insert(record.id) { return Err(invalid("同一资料编号不能对应多个来源")); }
                    if let Some(used) = &dossier.used {
                        if !(minute..dossier.expires_minute).contains(&used.minute) || used.minute > self.clock.snapshot().total_minutes
                            || used.order.counterparty != dossier.government || used.choices[ChipKind::LeverageThreat.index()] != Some(true)
                            || !self.held_office_at(&used.order.issuer, &dossier.owner, used.minute, Some(used.office_history))
                            || !self.crisis_source_exists(source, government, used.minute) || !proposals.insert(&used.order.id)
                            || used.accepted != used.committed_sequence.is_some()
                            || used.committed_sequence.is_some_and(|sequence|
                                !commit_sequences.insert(sequence) || !self.validates_diplomatic_commit(&used.order, used.minute, sequence)) {
                            return Err(invalid("个人资料使用记录缺少权限、有效来源或外交结果"));
                        }
                    }
                }
                (CharacterAction::SubvertTroops { army, government, funds }, Some(IntrigueContext::Garrison {
                    from, pool, strength, wounded, district, office_history, completed_office_history })) => {
                    let target = self.armies().get(army).ok_or_else(|| invalid("策反历史缺少原军团"))?;
                    let minimum = subversion_cost(*strength, *wounded).ok_or_else(|| invalid("策反编制超出支持范围"))?;
                    if *strength == 0 || !(minimum..=MAX_AMOUNT / 2).contains(funds) || from == government
                        || self.political_organization(from).is_none() || target.pool != *pool
                        || self.character_location_at(&record.place).admin_id != Some(*district)
                        || !self.held_office_at(government, &record.actor, record.start_minute, Some(*office_history))
                        || !success && completed_office_history.is_some() {
                        return Err(invalid("策反历史的编制、资金或在任权限无效"));
                    }
                    if success {
                        let minute = record.completed_minute.ok_or_else(|| invalid("策反尚未完成"))?;
                        if completed_office_history.is_none() || !self.held_office_at(government, &record.actor, minute, *completed_office_history) {
                            return Err(invalid("接收军团时缺少政府权限"));
                        }
                        if loyalties.get(army.as_str()).is_none_or(|(_, prior)| *prior <= minute) {
                            loyalties.insert(army, (government, minute));
                        }
                    }
                }
                (CharacterAction::GatherLeverage { .. } | CharacterAction::SubvertTroops { .. }, _) =>
                    return Err(invalid("秘密行动没有保存原始调查或军团记录")),
                (_, Some(_)) => return Err(invalid("普通行动携带了不相关秘密行动记录")),
                (_, None) => (),
            }
        }
        if dossiers.len() != self.character_actions.leverage.len() || loyalties.iter().any(|(id, (owner, _))|
            !self.military_lineage_matches(id, owner)) {
            return Err(invalid("个人资料或军团效忠与已结算行动不符"));
        }
        Ok(())
    }
}
