use super::{
    economy_read::FirmMaterialOrder,
    organization_registration::{OrganizationKind, OrganizationRole},
    InitialWorld,
};
use crate::{
    formal_clock::{GameClock, MINUTES_PER_DAY},
    formal_enterprise::MaterialOrder,
    formal_save::invalid,
    formal_work::Job,
};
use serde::{Deserialize, Serialize};
#[path = "formal_organization_activity/dock.rs"]
mod dock;
#[path = "formal_organization_activity/trucks.rs"]
mod trucks;
#[path = "formal_organization_activity/industrial.rs"]
mod industrial;
use std::{cmp::Reverse, collections::{BTreeMap, BTreeSet}, io};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OrganizationActivity {
    #[serde(default,skip_serializing_if="trucks::Orders::empty")]
    trucks:trucks::Orders,
    pending: Vec<MaterialOrder>,
    events: Vec<OrganizationEvent>,
    /// Only changes of signatory at an active referral service are needed.
    /// Historical referrals keep their then-valid signer after a handover.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    coordinators: BTreeMap<String, Vec<(i64, Option<String>)>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrganizationAction { MaterialRequest, MaterialDelivery, JobReferral, CharacterInitiative }

impl OrganizationAction {
    pub fn label(self) -> &'static str {
        match self { Self::MaterialRequest => "原料采购申请", Self::MaterialDelivery => "原料交割", Self::JobReferral => "介绍就业", Self::CharacterInitiative => "人物主动行动" }
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OrganizationEvent {
    pub organization: String,
    pub initiator: String,
    pub target: String,
    pub reason: String,
    pub action: OrganizationAction,
    pub resources: String,
    pub result: String,
    pub consequence: String,
    pub start_minute: i64,
    pub end_minute: i64,
}

/// Read-only UI projection. The serialized event above retains its machine references.
#[derive(Clone, Debug)]
pub struct OrganizationEventDisplay {
    pub organization: String,
    pub initiator: String,
    pub target: String,
    pub reason: String,
    pub action: String,
    pub resources: String,
    pub result: String,
    pub consequence: String,
    pub start_minute: i64,
    pub end_minute: i64,
}

impl OrganizationActivity {
    pub(super) fn referenced_actions(&self) -> BTreeSet<u64> {
        self.events.iter().filter_map(|e| e.resources.strip_prefix("character-action:")?.parse().ok()).collect()
    }

    pub(super) fn work_days(&self) -> impl Iterator<Item = i64> + '_ {
        self.events.iter().filter(|e| matches!(e.action, OrganizationAction::MaterialRequest | OrganizationAction::MaterialDelivery))
            .map(|e| e.start_minute / MINUTES_PER_DAY + i64::from(e.action == OrganizationAction::MaterialRequest))
    }

    fn record(&mut self, event: OrganizationEvent) {
        // Keep the latest occurrence of each actual interaction. Receipts, employment and
        // deliveries retain their authoritative histories in their respective components.
        self.events.retain(|old| !(old.organization == event.organization && old.initiator == event.initiator
            && old.action == event.action && old.target == event.target
            && (event.action != OrganizationAction::JobReferral || old.resources == event.resources)));
        self.events.push(event);
    }
}

impl InitialWorld {
    pub fn organization_display_name(&self, id: &str, english: bool) -> String {
        use crate::display_names;
        if let Some(name) = display_names::name_ref(id, english) { return name.into(); }
        if let Some(org) = self.organization(id) {
            let (kind, key) = match org.kind {
                OrganizationKind::Enterprise => ("enterprises", org.firm.as_deref().unwrap_or(id)),
                OrganizationKind::Government => ("political_units", org.unit.as_str()),
                _ => ("civic_organizations", id),
            };
            return display_names::entity_or(kind, key, &org.name, english);
        }
        if let Some(org) = self.political_organization(id) {
            return if let Some(polity) = org.opening_polity_id.as_deref() {
                display_names::entity_or("political_units", polity, &org.identity.name, english)
            } else {
                display_names::entity_or("civic_organizations", id, &org.identity.name, english)
            };
        }
        display_names::entity("civic_organizations", id, english)
    }

    fn activity_party_display(&self, id: &str, english: bool) -> String {
        if self.organization(id).is_some() || self.political_organization(id).is_some() {
            return self.organization_display_name(id, english);
        }
        let original = self.person_profile(id).ok().map(|profile| profile.name).unwrap_or_default();
        crate::display_names::entity_or("people", id, &original, english)
    }

    pub fn organization_event_display(&self, event: &OrganizationEvent, english: bool) -> OrganizationEventDisplay {
        use crate::display_names;
        let mut display = OrganizationEventDisplay {
            organization: self.organization_display_name(&event.organization, english),
            initiator: self.activity_party_display(&event.initiator, english),
            target: self.activity_party_display(&event.target, english),
            action: display_names::label("organization_actions", &format!("{:?}", event.action), english),
            reason: event.reason.clone(), resources: event.resources.clone(),
            result: event.result.clone(), consequence: event.consequence.clone(),
            start_minute: event.start_minute, end_minute: event.end_minute,
        };
        match event.action {
            OrganizationAction::JobReferral => {
                display.resources = self.work_opening.job(&event.resources).map(|job| {
                    let employer = self.work_opening.organization(&job.employer)
                        .map(|id| self.organization_display_name(id, english))
                        .unwrap_or_else(|| display_names::entity("enterprises", &job.employer, english));
                    let title = job.label.as_deref().filter(|label| !label.contains('_') && !label.contains(':')
                        && (english || label.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))));
                    let title = title.unwrap_or(if english { "Vacant position" } else { "招聘岗位" });
                    if english { format!("{employer} · {title} · {} hours · {}/hour", job.hours, self.currency_at(&job.place).localized(job.wage_per_hour, true)) }
                    else { format!("{employer} · {title} · {} 小时 · 每小时 {}", job.hours, self.currency_at(&job.place).amount(job.wage_per_hour)) }
                }).unwrap_or_else(|| if english { "Referred position unavailable" } else { "所介绍岗位暂无展示资料" }.into());
            }
            OrganizationAction::CharacterInitiative => {
                let record = event.resources.strip_prefix("character-action:")
                    .and_then(|id| id.parse::<u64>().ok()).and_then(|id| self.character_action(id));
                if let Some(record) = record {
                    display.reason = display_names::label("character_action_kinds", &format!("{:?}", record.order.kind()), english);
                    display.resources = if english {
                        format!("Fee {} · reserved capital {} · contacts {}", self.organization_currency(&event.organization).localized(record.quote.fee, english), self.organization_currency(&event.organization).localized(record.quote.capital, english), record.quote.contacts)
                    } else {
                        format!("费用 {}；资本预留 {}；人脉 {}", self.organization_currency(&event.organization).localized(record.quote.fee, english), self.organization_currency(&event.organization).localized(record.quote.capital, english), record.quote.contacts)
                    };
                    let outcome = display_names::label("character_action_outcomes", &format!("{:?}", record.outcome), english);
                    display.consequence = if english { format!("Exposure +{} basis points · {outcome}", record.quote.exposure) }
                        else { format!("暴露增加 {} 基点；{outcome}", record.quote.exposure) };
                    display.result = match record.reason.as_str() {
                        "actor left action site" if !english => "人物已离开行动地点".into(),
                        reason if !english && !reason.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) => outcome,
                        _ => record.reason.clone(),
                    };
                } else {
                    display.reason = if english { "Character initiative" } else { "人物主动行动" }.into();
                    display.resources = if english { "Action details unavailable" } else { "行动详情暂无展示资料" }.into();
                    display.consequence = if english { "See the recorded result" } else { "参见已记录的行动结果" }.into();
                }
            }
            OrganizationAction::MaterialRequest | OrganizationAction::MaterialDelivery => (),
        }
        display.reason = display_names::text(&display.reason, english);
        display.resources = display_names::text(&display.resources, english);
        display.result = display_names::text(&display.result, english);
        display.consequence = display_names::text(&display.consequence, english);
        display
    }

    pub fn player_referral_contacts(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.activity.events.iter().rev().filter(|e| e.action == OrganizationAction::JobReferral && e.target == self.player)
            .filter_map(|e| {
                let office = self.organization(&e.organization)?;
                if !seen.insert(&e.initiator) { return None; }
                if e.initiator == office.id {
                    return Some(format!("{}曾为我介绍工作。", self.organization_display_name(&office.id, false)));
                }
                let person = self.runtime_people.get(&e.initiator)?;
                Some(format!("{}的{}曾当面为我介绍工作。", self.organization_display_name(&office.id, false),
                    crate::display_names::entity_or("people", &e.initiator, &person.name, false)))
            }).collect()
    }

    pub fn organization_events<'a>(&'a self, organization: &'a str) -> impl DoubleEndedIterator<Item = &'a OrganizationEvent> {
        let manager = self.org_can_operate(organization, &self.player);
        let firm = self.organization(organization).and_then(|org| org.firm.as_deref());
        self.activity.events.iter().filter(move |event| (event.organization == organization || event.target == organization)
            && (manager || event.initiator == self.player || event.target == self.player
                || (event.action == OrganizationAction::MaterialDelivery && firm.is_some_and(|firm| self.worked_at(firm, event.end_minute)))))
    }

    pub fn firm_material_orders<'a>(&'a self, unit: Option<&'a str>) -> impl Iterator<Item = FirmMaterialOrder<'a>> + 'a {
        let pending = self.activity.pending.iter().map(|order| (order, 0, None));
        let delivered = self.enterprises.material_deliveries().rev()
            .map(|(order, units, day)| (order, units, Some(day)));
        pending.chain(delivered).filter_map(move |(order, delivered, delivery_day)| {
            let buyer = self.organization(self.work_opening.organization(&order.buyer)?)?;
            let seller = self.organization(self.work_opening.organization(&order.seller)?)?;
            if unit.is_some_and(|unit| self.population_unit_at(&buyer.place) != Some(unit)
                && self.population_unit_at(&seller.place) != Some(unit)) {
                return None;
            }
            let can_manage = self.org_can_operate(&buyer.id, &self.player)
                || self.org_can_operate(&seller.id, &self.player);
            if !can_manage && !(self.player_alive() && order.worker == self.player) { return None; }
            let reference = order.reference();
            let goods_payment = (can_manage && delivery_day.is_some())
                .then(|| self.ledger.payment(&reference)).flatten();
            Some(FirmMaterialOrder {
                reference,
                buyer: &buyer.id,
                seller: &seller.id,
                from: &seller.place,
                to: &buyer.place,
                requested: order.quantity,
                pending: delivery_day.is_none().then_some(order.quantity).unwrap_or(0),
                delivered,
                order_day: order.day,
                delivery_day,
                goods_payment,
            })
        })
    }

    pub fn organization_site_goods(&self, organization: &str) -> Option<(i64, i64)> {
        if !self.org_can_operate(organization, &self.player) { return None; }
        let firm = self.organization(organization)?.firm.as_deref()?;
        self.enterprises.site_goods(&self.enterprise_opening, firm)
    }

    pub fn organization_relations(&self, organization: &str) -> Vec<String> {
        let Some(org) = self.organization(organization) else { return Vec::new() };
        let manager = self.org_can_operate(organization, &self.player);
        let local = self.player_current_place() == Some(&org.place);
        let mut relations = Vec::new();
        for other in self.organizations() {
            if other.id == org.id { continue; }
            let (office, employer) = if org.kind == OrganizationKind::MutualAid { (org, other) } else { (other, org) };
            if office.kind == OrganizationKind::MutualAid && self.activity.events.iter().any(|e| e.action == OrganizationAction::JobReferral
                && e.organization == office.id && employer.jobs.contains(&e.resources)
                && (manager || local || e.target == self.player)) {
                relations.push(format!("{}与{}有实际岗位介绍记录。相同工资条件下优先介绍已联系的岗位。",
                    self.organization_display_name(&office.id, false), self.organization_display_name(&employer.id, false)));
            }
            let (Some(firm), Some(counterparty)) = (org.firm.as_deref(), other.firm.as_deref()) else { continue };
            for (buyer, seller, direction) in [(firm, counterparty, "购入"), (counterparty, firm, "售出")] {
                let (count, grain) = self.enterprises.delivered_grain(buyer, seller);
                if count > 0 && (manager || self.enterprises.witnessed_delivery(firm, counterparty, &self.player, &self.wages)) {
                    let terms = if self.enterprises.established_supplier(&self.enterprise_opening, buyer, seller, self.clock.current_day())
                        { "可在本班续订" } else { "再次订货须等候供方确认" };
                    if manager {
                        relations.push(format!("与{}现场交割 {count} 次，{direction}粮食 {grain}。{terms}。", self.organization_display_name(&other.id, false)));
                    } else {
                        relations.push(format!("当班见过与{}的粮食交割。{terms}。", self.organization_display_name(&other.id, false)));
                    }
                }
            }
            for (winner, rival, outcome) in [(firm, counterparty, "本方成交"), (counterparty, firm, "对方成交")] {
                if let Some(sale) = self.enterprises.contested_sale(winner, rival) {
                    if manager {
                        relations.push(format!("与{}竞争当地面包订单，{outcome}，实收 {}。", self.organization_display_name(&other.id, false), sale.amount));
                    } else if self.worked_at(firm, sale.minute) {
                        relations.push(format!("当班时与{}同时供应面包，{outcome}。", self.organization_display_name(&other.id, false)));
                    } else if local {
                        relations.push(format!("{}与{}在此地供应同一面包订单，最终由{outcome}。",
                            self.organization_display_name(&org.id, false), self.organization_display_name(&other.id, false)));
                    }
                }
            }
        }
        relations
    }

    fn worked_at(&self, firm: &str, minute: i64) -> bool {
        self.wages.completed_firm_work(firm, minute / MINUTES_PER_DAY).iter().any(|work| work.worker == self.player)
    }

    pub(crate) fn settle_organization_activity(&mut self, boundary: GameClock) -> io::Result<()> {
        let day = boundary.current_day();
        for order in std::mem::take(&mut self.activity.pending) {
            self.complete_material_order(&order, boundary)?;
        }
        for order in self.enterprises.material_requests(&self.enterprise_opening, &self.wages, day) {
            if self.enterprises.stopped.contains(&order.buyer) { continue; }
            let buyer = self.market_firm_by_alias(&order.buyer)?.org;
            let seller = self.market_firm_by_alias(&order.seller)?.org;
            let start = self.work.contract_booking(&order.worker).unwrap_or(boundary.snapshot().total_minutes);
            let end = self.work.contract(&self.work_opening, &order.worker).map_or(start, |job| start + job.hours * 60);
            let established = self.enterprises.established_supplier(&self.enterprise_opening, &order.buyer, &order.seller, day);
            self.activity.record(OrganizationEvent {
                organization: buyer.into_string(), initiator: order.worker.clone(), target: seller.into_string(),
                reason: "本站余粮低于实际在岗班次在计划期内的用量，已知供货消息到达".into(), action: OrganizationAction::MaterialRequest,
                resources: format!("粮食 {}；企业原有采购授权", order.quantity),
                start_minute: start, end_minute: end, result: "采购方已向获授权的当地供方下单".into(),
                consequence: if established { "已有现场交割记录，可在本班向同一供应商续订" }
                    else { "新接洽或中断后的采购等候供方次日确认" }.into(),
            });
            if established { self.complete_material_order(&order, boundary)?; }
            else { self.activity.pending.push(order); }
        }
        Ok(())
    }

    fn complete_material_order(&mut self, order: &MaterialOrder, boundary: GameClock) -> io::Result<()> {
        let buyer = self.market_firm_by_alias(&order.buyer)?.org;
        let seller = self.market_firm_by_alias(&order.seller)?.org;
        let outcome = self.enterprises.deliver_material(&self.enterprise_opening, &mut self.ledger, order, boundary.current_day());
        let (result, consequence) = match outcome {
            Ok((quantity, _)) => (format!("已当场交粮 {quantity}，货款结清"),
                "收货站点可在下一班投产。双方剩余交接能力与累计授权数量已扣减。".into()),
            Err(error) => {
                self.enterprises.interrupt_supply(order, boundary.current_day());
                (error.to_string(), "本次订单未成交。下次采购需重办供方确认。".into())
            }
        };
        self.activity.record(OrganizationEvent {
            organization: buyer.into_string(), initiator: order.worker.clone(), target: seller.into_string(),
            reason: "生产岗位报告实际原料缺口，企业执行既有采购授权".into(), action: OrganizationAction::MaterialDelivery,
            resources: format!("申请粮食 {}；双方须有在岗交接能力，采购方须能支付", order.quantity),
            start_minute: order.day * MINUTES_PER_DAY, end_minute: boundary.snapshot().total_minutes,
            result, consequence,
        });
        Ok(())
    }

    pub(crate) fn can_take_organization_job(&self, person: &str, job: &Job) -> bool {
        let Some(id) = self.work_opening.organization(&job.employer) else { return false };
        !self.enterprises.stopped.contains(&job.employer)
            && !self.org_can_operate(id, person)
            && (self.work_opening.market_employer(&job.employer) || self.enterprise_opening.has_firm(&job.employer)
                || self.merchant_needs_worker(&job.employer))
            && !self.character_action_busy(person)
            && self.employer_current(person, job)
    }

    fn employer_current(&self, person: &str, job: &Job) -> bool {
        let day = self.clock.current_day();
        let unpaid = || self.wages.oldest_unpaid_day(person, &job.employer);
        if self.work_opening.regional_employer(&job.employer) {
            return unpaid().is_none_or(|due| due > day);
        }
        !self.work_opening.refuses_arrears(person, unpaid, day)
    }

    fn referral_authority(&self, organization: &str) -> Option<&str> {
        let id = super::market_party::OrgId::new(organization).ok()?;
        if !self.org_registry.office_registered(&id) { return self.appointed_coordinator(organization); }
        match self.org_registry.office(&id)?.effective()? {
            crate::org_core::Principal::Person(p) => Some(p.as_str()),
            _ => Some(self.organization(organization)?.id.as_str()),
        }
    }

    pub(super) fn sync_referral_authority(&mut self, organization: &str) {
        if !self.organization(organization).is_some_and(|o| o.kind == OrganizationKind::MutualAid) { return; }
        let holder = self.referral_authority(organization).map(str::to_owned);
        let terms = self.activity.coordinators.entry(organization.into()).or_default();
        if terms.last().is_none_or(|(_, last)| last != &holder) {
            terms.push((self.clock.snapshot().total_minutes, holder));
        }
    }

    fn authorized_referral(&self, event: &OrganizationEvent) -> bool {
        if let Some(terms) = self.activity.coordinators.get(&event.organization) {
            // Several transfers or counter transactions may share a minute.
            let through = terms.partition_point(|(minute, _)| *minute <= event.start_minute);
            let before = terms.partition_point(|(minute, _)| *minute < event.start_minute);
            if terms[before.saturating_sub(1)..through].iter()
                .any(|(_, who)| who.as_ref() == Some(&event.initiator)) { return true; }
            if before > 0 { return false; }
        }
        self.appointed_coordinator(&event.organization).unwrap_or(&event.organization) == event.initiator
    }

    fn referral_for(&self, organization: &str, person: &str) -> Option<(String, String)> {
        let association = self.organization(organization)?;
        if !matches!(association.kind, OrganizationKind::MutualAid) || self.current_place(person)? != association.place
            || self.work.has_contract(person) || !self.eligible_for_civil_work(person) { return None; }
        let key = super::market_party::OrgId::new(organization).ok()?;
        let coordinator = self.active_coordinator(organization).or_else(||
            (self.org_registry.office_control(&key) > 0 && self.referral_authority(organization) == Some(organization))
                .then_some(organization)).filter(|id| *id != person)?;
        let job = self.work_opening.entry_jobs_at(&association.place).filter(|job| {
            self.work.vacancies(job) > 0 && !self.work.has_referral(person, &job.id)
                && self.can_take_organization_job(person, job)
        }).max_by_key(|job| (job.wage_per_hour, self.previously_referred(organization, &job.id), Reverse(&job.id)))?;
        (self.person_age_years(person).ok()? >= 18).then(|| (coordinator.into(), job.id.clone()))
    }

    fn previously_referred(&self, organization: &str, job: &str) -> bool {
        self.activity.events.iter().any(|e| e.action == OrganizationAction::JobReferral && e.organization == organization && e.resources == job)
    }

    fn record_referral(&mut self, organization: &str, person: &str, coordinator: String, job: String) -> String {
        let minute = self.clock.snapshot().total_minutes;
        self.sync_referral_authority(organization);
        self.work.learn_referral(person, &job, self.clock.current_day());
        self.activity.record(OrganizationEvent {
            organization: organization.into(), initiator: coordinator, target: person.into(), action: OrganizationAction::JobReferral,
            reason: "用人组织有当地入门空缺，求职者可以在场申请".into(), resources: job.clone(),
            start_minute: minute, end_minute: minute, result: "求职者已获知岗位与合同条件".into(),
            consequence: "求职者可向用人组织应聘；获聘后按实际班次结算工资".into(),
        });
        job
    }

    pub fn available_job_referral(&self, organization: &str) -> Option<String> {
        self.referral_for(organization, &self.player).map(|(_, job)| job)
    }

    pub fn request_job_referral(&mut self, organization: &str) -> io::Result<String> {
        let (coordinator, job) = self.referral_for(organization, &self.player)
            .ok_or_else(|| invalid("当前无法当面介绍可申请的本地空缺。"))?;
        Ok(self.record_referral(organization, &self.player.clone(), coordinator, job))
    }

    pub(crate) fn settle_organization_employment(&mut self) -> io::Result<()> {
        self.book_merchant_managers()?;
        let offices: Vec<_> = self.organizations().filter(|org| matches!(org.kind, OrganizationKind::MutualAid))
            .map(|org| (org.id.clone(), org.place.clone())).collect();
        let mut officers = BTreeMap::new();
        for person in self.appointed_officers() {
            *officers.entry(person).or_insert(0usize) += 1;
        }
        // Only a sole, unpaid local liaison may combine the office with a
        // civilian shift. A manager's contract has its own booking rules.
        let liaisons = offices.iter().filter_map(|(id, place)| {
            let org = self.organization(id)?;
            let person = self.active_coordinator(id)?;
            if org.firm.is_some() || org.account.is_some() || org.terms.is_some()
                || officers.get(person) != Some(&1) || person == self.player
                || self.clock.current_day() == 0 && self.player_current_place() == Some(place.as_str())
                || self.person_age_years(person).ok()? < 18 || self.character_action_busy(person)
                || self.on_regime_strike(person) || self.regime_office_for(person).is_some()
                || self.work.contract(&self.work_opening, person)
                    .is_some_and(|job| self.work_opening.manager_job(&job.id).is_some())
            { return None; }
            Some((person.to_owned(), place.clone()))
        }).collect::<Vec<_>>();
        // Leaving a referral association ends introductions, not a signed
        // employment contract. Manager shifts are handled separately above.
        let members = self.referral_members().map(str::to_owned).collect::<BTreeSet<_>>();
        let automatic = self.work_opening.automatic().map(str::to_owned).collect::<BTreeSet<_>>();
        let mut candidates: Vec<_> = members.iter().chain(&automatic).map(String::as_str)
            .chain(self.work.dispatched_employees(&self.work_opening))
            .collect::<BTreeSet<_>>().into_iter().filter(|&person| person != self.player && !officers.contains_key(person)
            && !self.on_regime_strike(person) && !self.character_action_busy(person)
            && self.eligible_for_civil_work(person) && self.work.booking(person).is_none() && self.population.unit_for_person(person).is_some())
            .map(str::to_owned).collect();
        let mut local_seekers = BTreeMap::<String, Vec<String>>::new();
        for person in &candidates {
            let Some(place) = self.current_place(person).map(str::to_owned) else { continue };
            if self.clock.current_day() == 0 && self.player_current_place() == Some(place.as_str()) { continue; }
            if let Some(job) = self.work.contract(&self.work_opening, person) {
                if !self.employer_current(person, job) {
                    self.work.release(person)?;
                    self.release_ended_employment_offices(person);
                }
            }
            if (members.contains(person) || automatic.contains(person)) && !self.work.has_contract(person) {
                local_seekers.entry(place).or_default().push(person.clone());
            }
        }
        for (place, seekers) in local_seekers {
            let office = offices.iter().find(|(_, town)| *town == place).map(|(id, _)| id.as_str());
            self.fill_local_vacancies(&place, office, seekers, &members)?;
        }
        // Ordinary applications have gone first. Protect referrals still in
        // transit and a local player's chance to apply before moving a contract.
        let mut reserved = BTreeMap::<String, usize>::new();
        for (person, id, _) in self.work.referrals() {
            if !self.work.has_contract(person) && person != self.player
                && self.work_opening.entry_job(id).is_some_and(|job|
                    self.current_place(person) == Some(job.place.as_str())
                    && !self.work.ready_to_apply(&self.work_opening, person, job, self.clock.current_day())) {
                *reserved.entry(id.to_owned()).or_default() += 1;
            }
        }
        for person in &candidates {
            self.reassign_idle_counter_worker(person, &reserved);
        }
        let ordinary = candidates.len();
        for (person, place) in liaisons {
            if !self.work.has_contract(&person) && !self.work_opening.entry_jobs_at(&place)
                .any(|job| self.work.vacancies(job) > 0 && self.can_take_organization_job(&person, job)) {
                continue;
            }
            if self.organizations().any(|o| o.kind == OrganizationKind::Enterprise
                && matches!(self.effective_organization_role(&o.id, &person),
                    Some(OrganizationRole::Owner | OrganizationRole::Manager))) {
                continue;
            }
            if let Some(job) = self.work.contract(&self.work_opening, &person) {
                if !self.employer_current(&person, job) {
                    self.work.release(&person)?;
                    self.release_ended_employment_offices(&person);
                }
            }
            if !self.work.has_contract(&person) {
                // Consult public notices, never issue a personal referral.
                // Keep places for ordinary applicants awaiting delivery.
                let job = self.work_opening.entry_jobs_at(&place).filter(|job| {
                    let seats = self.work.vacancies(job);
                    seats > 0 && job.wage_per_hour > 0 && self.can_take_organization_job(&person, job)
                        && seats > candidates[..ordinary].iter().chain(std::iter::once(&self.player))
                            .filter(|p| !self.work.has_contract(p)
                            && self.current_place(p) == Some(place.as_str())
                            && self.work.has_referral(p, &job.id)
                            && self.can_take_organization_job(p, job)).count()
                }).max_by_key(|job| (job.wage_per_hour, Reverse(&job.id))).map(|job| job.id.clone());
                if let Some(job) = job {
                    self.consult_local_work(&person)?;
                    if self.work_opening.job(&job).is_some_and(|j|
                        self.work.ready_to_apply(&self.work_opening, &person, j, self.clock.current_day())) {
                        self.apply_for_work_as(&person, &job)?;
                    }
                }
            }
            candidates.push(person);
        }
        for person in candidates {
            let Some(place) = self.current_place(&person) else { continue };
            if self.clock.current_day() == 0 && self.player_current_place() == Some(place) { continue; }
            if self.work.contract(&self.work_opening, &person).is_some_and(|job| self.can_take_organization_job(&person, job))
                && self.work.can_book(&self.work_opening, &person, Some(place), self.clock) {
                self.book_work_as(&person)?;
            }
        }
        Ok(())
    }

    // Called only for the unbooked civilian applicant list, never officers,
    // managers or the player. A quiet counter alone does not end employment.
    fn reassign_idle_counter_worker(&mut self, person: &str, reserved: &BTreeMap<String, usize>) {
        let Some(old) = self.work.contract(&self.work_opening, person) else { return };
        if !self.work_opening.regional_employer(&old.employer)
            || self.work_opening.manager_job(&old.id).is_some() || self.merchant_needs_worker(&old.employer)
            || !self.person_age_years(person).is_ok_and(|age| age >= 18) { return; }
        let Some(place) = self.current_place(person) else { return };
        if self.clock.current_day() == 0 && self.player_current_place() == Some(place) { return; }
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        let next = self.work_opening.entry_jobs_at(place).filter(|job| {
            if job.employer == old.employer || job.wage_per_hour <= 0
                || !crate::formal_work::shift_fits(job, minute)
                || self.work.has_referral(person, &job.id)
                    && !self.work.ready_to_apply(&self.work_opening, person, job, day) { return false; }
            let player = !self.work.has_contract(&self.player) && self.player_current_place() == Some(place)
                && self.can_take_organization_job(&self.player, job);
            self.work.vacancies(job) > reserved.get(&job.id).copied().unwrap_or_default() + usize::from(player)
                && self.can_take_organization_job(person, job)
        }).max_by_key(|job| (job.wage_per_hour, Reverse(&job.id)));
        let Some(job) = next else { return };
        if self.administrative_opening.district_for_place(place, self.place_coordinates(place))
            .and_then(|id| self.administration().get(id)).is_some_and(|d| d.contested) { return; }
        let place = place.to_owned();
        let id = job.id.clone();
        if !self.work.ready_to_apply(&self.work_opening, person, job, day) {
            // Reading all notices must not bypass another introduction's delay.
            if self.work_opening.entry_jobs_at(&place).any(|j| self.work.has_referral(person, &j.id)
                && !self.work.ready_to_apply(&self.work_opening, person, j, day)) { return; }
            self.work.consult_local_notices(&self.work_opening, person, &place);
        }
        if self.work.switch_and_book_entry(&self.work_opening, person, &place, &id, self.clock) {
            self.release_ended_employment_offices(person);
        }
    }

    fn fill_local_vacancies(&mut self, place: &str, office: Option<&str>, mut seekers: Vec<String>,
        members: &BTreeSet<String>) -> io::Result<()> {
        let day = self.clock.current_day();
        while !seekers.is_empty() {
            let mut applications = BTreeMap::<String, Vec<String>>::new();
            for person in std::mem::take(&mut seekers) {
                if let Some((office, (coordinator, job))) = office.and_then(|id|
                    self.referral_for(id, &person).map(|offer| (id, offer))) {
                    self.record_referral(office, &person, coordinator, job);
                } else if members.contains(&person)
                    && self.person_age_years(&person).is_ok_and(|age| age >= 18)
                    && self.work_opening.entry_jobs_at(place).any(|job|
                        self.work.vacancies(job) > 0 && job.wage_per_hour > 0
                        && !self.work.has_referral(&person, &job.id)
                        && !self.work.ready_to_apply(&self.work_opening, &person, job, day)
                        && self.can_take_organization_job(&person, job))
                    && !self.work_opening.entry_jobs_at(place).any(|job|
                        self.work.has_referral(&person, &job.id)
                        && !self.work.ready_to_apply(&self.work_opening, &person, job, day))
                {
                    // A closed or unstaffed office does not close public notices.
                    // Never use a visit to bypass a referral's delivery delay.
                    self.consult_local_work(&person)?;
                }
                self.read_job_panel(&person,place);
                let job = self.work.local_jobs(&self.work_opening, &person, Some(place), day)
                    .filter(|job| self.work.vacancies(job) > 0 && self.can_take_organization_job(&person, job)
                        && self.work.ready_to_apply(&self.work_opening, &person, job, day))
                    .max_by_key(|job| (job.wage_per_hour, Reverse(&job.id)));
                if let Some(job) = job { applications.entry(job.id.clone()).or_default().push(person); }
            }
            for (id, mut applicants) in applications {
                let job = self.work_opening.job(&id).expect("applicants know this vacancy");
                let openings = self.work.vacancies(job);
                if applicants.len() > openings {
                    let recognized = if self.work_opening.regional_employer(&job.employer) {
                        self.counter_handover_workers(&job.employer)
                    } else { self.enterprises.successful_buyers(&job.employer).collect() };
                    applicants.sort_by(|a, b| recognized.contains(b.as_str()).cmp(&recognized.contains(a.as_str())).then_with(|| a.cmp(b)));
                    seekers.extend(applicants.split_off(openings));
                }
                for person in applicants { self.apply_for_work_as(&person, &id)?; }
            }
        }
        Ok(())
    }

    pub(crate) fn validate_organization_activity(&self) -> io::Result<()> {
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        let expected = self.enterprises.material_requests(&self.enterprise_opening, &self.wages, day);
        for (id, changes) in &self.activity.coordinators {
            if !self.organization(id).is_some_and(|o| o.kind == OrganizationKind::MutualAid)
                || changes.is_empty() || changes.windows(2).any(|pair| pair[0].0 > pair[1].0)
                || changes.iter().any(|(at, who)| !(0..=minute).contains(at)
                    || who.as_ref().is_some_and(|p| p != id && !self.identities.contains_key(p))) {
                return Err(invalid("无效的互助会转介经办记录"));
            }
        }
        let mut pending_buyers = BTreeSet::new();
        if !self.enterprises.validate_sales(&self.enterprise_opening, &self.ledger, minute)
            || !self.enterprises.validate_orders(&self.enterprise_opening, &self.ledger, &self.wages, day)
            || !self.activity.pending.iter().all(|order| pending_buyers.insert(&order.buyer)
                && expected.iter().any(|candidate| candidate == order))
            || !self.activity.events.iter().all(|e| (0..=minute).contains(&e.start_minute)
                && (e.start_minute..=minute).contains(&e.end_minute) && self.valid_event_parties(e)
                && [&e.reason, &e.resources, &e.result, &e.consequence].iter().all(|s| !s.is_empty() && s.len() <= 1024))
            || !self.work.referrals().all(|(person, job, learned)| self.activity.events.iter().any(|event|
                event.action == OrganizationAction::JobReferral && event.target == person && event.resources == job
                    && event.start_minute / MINUTES_PER_DAY == learned)) {
            return Err(invalid("组织活动、原料交割或招聘消息与正式记录不符。"));
        }
        Ok(())
    }

    fn valid_event_parties(&self, event: &OrganizationEvent) -> bool {
        // A recorded initiative outlives its chapter. Only accept the original
        // character record, without restoring the retired organization to the directory.
        let org = self.organization(&event.organization);
        if org.is_none() && !self.civic_retired(&event.organization) { return false; }
        match event.action {
            OrganizationAction::CharacterInitiative => event.resources.strip_prefix("character-action:")
                .and_then(|id| id.parse::<u64>().ok()).and_then(|id| self.character_organization_event(id))
                .is_some_and(|expected| expected == *event),
            OrganizationAction::JobReferral => org.is_some_and(|org| org.kind == OrganizationKind::MutualAid && self.authorized_referral(event)
                && self.person(&event.target).is_some() && event.target != event.initiator
                && self.work_opening.entry_job(&event.resources).is_some_and(|job| job.place == org.place)
                && (self.population.unit_for_person(&event.target).is_none() || self.work.has_referral(&event.target, &event.resources))),
            OrganizationAction::MaterialRequest | OrganizationAction::MaterialDelivery => {
                let Some(buyer) = org.and_then(|o| o.firm.as_deref()) else { return false };
                let Some(seller) = self.organization(&event.target).and_then(|o| o.firm.as_deref()) else { return false };
                let work_day = event.start_minute / MINUTES_PER_DAY + i64::from(event.action == OrganizationAction::MaterialRequest);
                self.enterprise_opening.authorized_material_pair(buyer, seller, work_day)
                    && self.wages.completed_firm_work(buyer, work_day).iter().any(|w| w.worker == event.initiator)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formal_bootstrap::WorldBootstrap, transport::ModeSet};
    use std::collections::BTreeMap;

    #[test]
    fn organization_activity_remote_firms_trade_compete_and_continue_after_restore() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let baker = "firm:opening_paris_bakery";
        let supplier = "firm:opening_paris_workshop";
        // Use the first real London cart delivery with a funded shift.
        // The ordinary queue decides selection and any payment still uses
        // the employer's own account on the following payroll.
        let mut sampled = false;
        while world.clock.current_day() < 23 {
            let next = (world.clock.current_day() + 1) * MINUTES_PER_DAY;
            let offer = (!sampled && world.clock.current_day() < 22).then(|| {
                let shop = world.local_dock_work()?;
                let post = world.dock_work_offer(&shop)?;
                post.reason.is_none().then_some((shop, post))
            }).flatten();
            if let Some((shop, post)) = offer {
                assert!(post.hours > 0 && post.wage > 0);
                let id = format!("dock:{}", world.organization(&shop).unwrap().jobs[0]);
                world.apply_dock_work(&shop, post.day, post.wage).unwrap();
                assert!(world.apply_dock_work(&shop, post.day, post.wage).is_err());
                world.cancel_dock_work(&shop, post.day).unwrap();
                assert!(world.work.booking(&world.player).is_none());
                world.apply_dock_work(&shop, post.day, post.wage).unwrap();
                world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
                world.advance_migrated_domains(next - 60 - world.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
                assert!(world.cancel_dock_work(&shop, post.day).is_err());
                let selected = world.work.dock.contains_key(&world.player);
                world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
                world.advance_migrated_domains(60, &BTreeMap::new()).unwrap();
                assert!(!world.work.dock.contains_key(&world.player));
                let claim = world.wages.dock_pay(&world.player, &id, post.day);
                assert_eq!(claim.is_some(), world.work.last_dock.as_ref().unwrap().2);
                if claim.is_some() {
                    assert!(selected);
                    assert_eq!(claim, Some((post.day + 1, 0, post.wage)));
                }
                world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
                world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
                let settled = world.wages.dock_pay(&world.player, &id, post.day);
                assert_eq!(claim.is_some(), settled.is_some());
                if let Some((due, paid, left)) = settled {
                    assert_eq!((due, paid + left), (post.day + 1, post.wage));
                    let key = format!("work:{}:{}:{id}", post.day, world.player);
                    let from = world.organization(&shop).unwrap().account.as_deref().unwrap();
                    let to = world.ledger.default_account(&world.player).unwrap().account_id;
                    assert_eq!(world.ledger.posted_amount(&format!("r1:wage:{key}:0"), from, to, "wage", &key).unwrap_or(0), paid);
                }
                eprintln!("dock London shop={shop} day={} hourly={} selected={selected} restored(due,paid,left)={settled:?}", post.day, post.wage);
                sampled = true;
            } else {
                world.advance_migrated_domains(next - world.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
            }
        }
        if !sampled { eprintln!("dock London: no eligible opening shift before day 23"); }
        assert_eq!(world.player_current_place(), Some("place:london"));
        assert_eq!(world.activity.pending.len(), 1);
        let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        world.advance_migrated_domains(3 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let (deliveries, quantity) = world.enterprises.delivered_grain(baker, supplier);
        assert!(deliveries >= 2 && quantity >= deliveries as i64);
        assert!(world.enterprises.contested_sale(baker, supplier).is_some() || world.enterprises.contested_sale(supplier, baker).is_some());
        let org = "organization:opening_paris_workshop";
        assert!(world.organization_relations(org).is_empty());
        let plan = world.quote_player_travel("place:paris", ModeSet::ALL).unwrap();
        let arrival = plan.arrival_minute();
        world.depart_player(plan).unwrap();
        world.advance_migrated_domains(arrival - world.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
        let relations = world.organization_relations(org);
        assert!(relations.iter().any(|line| line.contains("面包订单")));
        assert!(relations.iter().any(|line| line.contains("岗位介绍")));
        assert!(world.organization_site_goods(org).is_none());
        let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.organization_relations(org), relations);
        let mut missing_delivery = world.snapshot();
        missing_delivery["enterprises"]["deliveries"].as_array_mut().unwrap().pop();
        assert!(bootstrap.restore_native(serde_json::from_value(missing_delivery).unwrap()).is_err());
    }

    #[test]
    fn organization_activity_local_referral_changes_job_knowledge_and_respects_employee_permissions() {
        use wwo_character_core::{Education, Family, Prologue, Temperament, Youth};
        let bootstrap = WorldBootstrap::load().unwrap();
        let opening = Prologue { age: 18, family: Family::Poor, education: Education::HomeWork,
            youth: Youth::Apprentice, temperament: Temperament::Practice };
        let mut world = bootstrap.create_with_prologue("country_fra", opening).unwrap();
        let job = "job:opening_paris_workshop";
        let firm = "organization:opening_paris_workshop";
        let office = "organization:opening_paris_association";
        assert!(world.apply_for_work(job).is_err());
        assert!(world.player_referral_contacts().is_empty());
        assert!(world.oral_work_offer().is_none());
        assert_eq!(world.request_job_referral(office).unwrap(), job);
        let name = world.person_profile(world.appointed_coordinator(office).unwrap()).unwrap().name;
        assert_eq!(world.player_referral_contacts().len(), 1);
        assert!(world.character_for_player().history[0].contains(&name));
        assert_eq!(world.oral_work_offer().unwrap().0.id, job);
        assert!(!world.can_read_opening_language());
        world.apply_for_work(job).unwrap();
        assert!(world.oral_work_employment().is_some_and(|(terms, booked)| terms.id == job && !booked));
        world.book_work().unwrap();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.completed_firm_work("firm:opening_paris_workshop", 1).unwrap()[0].worker, world.player);
        assert!(world.organization_relations(office).iter().any(|line| line.contains("岗位介绍")));
        assert!(world.organization_site_goods(firm).is_none());
        assert!(!world.org_can_operate(firm, &world.player));
        world.advance_migrated_domains(22 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert!(world.organization_events(firm).all(|e| e.action != OrganizationAction::MaterialDelivery));
        world.book_work().unwrap();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let handover = world.organization_events(firm).find(|e| e.action == OrganizationAction::MaterialDelivery).unwrap();
        assert!(handover.result.contains("已当场交粮"));
        assert!(world.organization_relations(firm).iter().any(|line| line.contains("当班见过")));
        assert!(world.organization_site_goods(firm).is_none());
    }

    #[test]
    fn organization_activity_counter_rehires_the_worker_who_handed_over_the_order() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let place = "place:london";
        let shop = "organization:opening_london_merchant";
        let firm = "firm:opening_london_merchant";
        let job = world.organization(shop).unwrap().jobs[0].clone();
        let worker = "person:opening_london_association_jobseeker";
        let novice = "person:counter_applicant";
        let offer = world.organization_counter_offer(shop, "coal").unwrap();
        world.order_at_counter(shop, "coal", offer.goods_centimes + offer.service_centimes).unwrap();
        let office = "organization:opening_london_association";
        assert_eq!(world.organization_role(world.organization(office).unwrap(), worker), Some(OrganizationRole::Member));
        let members = world.referral_members().map(str::to_owned).collect();
        world.fill_local_vacancies(place, None, vec![worker.into()], &members).unwrap();
        assert_eq!(world.work.contract(&world.work_opening, worker).unwrap().id, job);
        assert!(!world.work.has_referral(worker, &job));
        assert_eq!(world.factory_contract_conflict(worker), Some("原门市有待办订单"));
        world.book_work_as(worker).unwrap();
        assert_eq!(world.factory_contract_conflict(worker), Some("原合同已有排班"));
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(world.counter_handover_workers(firm), BTreeSet::from([worker]));
        assert!(!world.merchant_needs_worker(firm));
        assert_eq!(world.factory_contract_conflict(worker), None);
        // Both residents choose to await another counter order. Withdraw any
        // provisional factory applications before releasing the shop contract.
        let liaison = world.active_coordinator(office).unwrap().to_owned();
        assert!(!world.factory_excluded_officers().contains(liaison.as_str()));
        for person in [worker, liaison.as_str()] {
            if let Some(b) = world.work.industrial.get(person).cloned() {
                let previous = std::mem::replace(&mut world.player, person.to_owned());
                world.cancel_factory_shift(&b.site, b.start).unwrap();
                world.player = previous;
            }
        }
        world.settle_organization_employment().unwrap();
        assert_eq!(world.work.contract(&world.work_opening, worker).unwrap().id, job);
        assert!(world.work.booking(worker).is_none());
        world.work.release(worker).unwrap();
        world.settle_organization_employment().unwrap();
        assert!(!world.work.has_contract(&liaison), "no counter order, no vacancy");
        world.materialize_resident(novice, "Applicant".into(), place, 1875, None).unwrap();
        world.consult_local_work(novice).unwrap();
        // Rehiring depends on actual handover history, not continued coal stock.
        let offer = world.organization(shop).unwrap().goods.iter()
            .find_map(|good| world.organization_counter_offer(shop, good)).expect("stocked counter good");
        world.order_at_counter(shop, &offer.good, offer.goods_centimes + offer.service_centimes).unwrap();
        assert_eq!(world.organization_role(world.organization(office).unwrap(), worker), Some(OrganizationRole::Member));
        let members = world.referral_members().map(str::to_owned).collect();
        world.fill_local_vacancies(place, Some(office), vec![novice.into(), worker.into()], &members).unwrap();
        assert_eq!(world.work.contract(&world.work_opening, worker).unwrap().id, job);
        assert!(world.work.has_referral(worker, &job));
        assert!(world.work.contract(&world.work_opening, novice).is_none());
        assert!(world.referral_for(office, &liaison).is_none());
        assert!(!world.work.has_contract(&liaison));

        // Resigning membership alone leaves the contract and its wages intact.
        let mut retained = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        let player = std::mem::replace(&mut retained.player, worker.to_owned());
        retained.leave_local_association(office).unwrap();
        retained.player = player;
        assert!(!retained.referral_members().any(|p| p == worker));
        for _ in 0..2 { retained.settle_organization_employment().unwrap(); }
        assert!(retained.work.booking(worker).is_some());
        retained.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let shifts = retained.completed_firm_work(firm, 2).unwrap();
        assert_eq!(shifts.len(), 1);
        assert_eq!((shifts[0].worker, shifts[0].paid_wages), (worker, offer.service_centimes));

        // The returning employee declines the post and leaves the referral
        // pool. Only now is this counter shift open to the unpaid liaison.
        let original = std::mem::replace(&mut world.player, worker.to_owned());
        world.leave_employment().unwrap();
        world.leave_local_association(office).unwrap();
        world.player = original;
        assert!(world.referral_for(office, &liaison).is_none());
        for _ in 0..2 { world.settle_organization_employment().unwrap(); }
        assert_eq!(world.work.contract(&world.work_opening, &liaison).unwrap().id, job);
        assert!(!world.work.has_referral(&liaison, &job));
        assert!(world.work.booking(&liaison).is_some());
        assert!(!world.org_can_operate(shop, &liaison));
        assert!(world.work.booking(&world.player).is_none());
        world.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let shifts = world.completed_firm_work(firm, 2).unwrap();
        let mut worked = shifts.iter().filter(|s| s.worker == liaison);
        assert_eq!(worked.next().unwrap().paid_wages, offer.service_centimes);
        assert!(worked.next().is_none());
        assert!(world.ledger.personal_receipts(&liaison)
            .any(|r| r.incoming && r.kind == "wage" && r.amount == offer.service_centimes));
        bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    }

    #[test]
    fn organization_activity_unpaid_counter_worker_can_leave_after_a_failed_handover() {
        let bootstrap = WorldBootstrap::load().unwrap();
        for open in [false, true] {
            let mut world = bootstrap.create("british_isles_1900").unwrap();
            check_failed_handover(&mut world, open);
        }
    }

    fn check_failed_handover(world: &mut InitialWorld, open: bool) {
        let shop = "organization:opening_london_merchant";
        let firm = "firm:opening_london_merchant";
        let office = "organization:opening_london_association";
        let good = world.organization(shop).unwrap().goods[0].clone();
        let offer = world.organization_counter_offer(shop, &good).unwrap();
        let order = world.next_living_record;
        world.order_at_counter(shop, &good, offer.goods_centimes + offer.service_centimes).unwrap();
        let job = world.request_job_referral(office).unwrap();
        world.apply_for_work(&job).unwrap();
        world.book_work().unwrap();
        assert!(world.leave_employment().is_err());
        let terms = world.employment().unwrap().0;
        assert_eq!(terms.employer, firm);
        assert_eq!(terms.wage_delay, 1);
        let hours = terms.hours;
        let earned = hours * terms.wage_per_hour;
        assert_eq!(world.ledger.default_account(firm).unwrap().cash, 0);
        if !open {
            // Stop accepting new business without cancelling the booked shift.
            let owner = world.organization(shop).unwrap().principal().unwrap().to_owned();
            assert!(world.population.unit_for_person(&owner).is_some());
            assert!(world.org_can_operate(shop, &owner));
            let employee = std::mem::replace(&mut world.player, owner);
            world.set_counter_open(shop, false).unwrap();
            world.player = employee;
        }
        assert_eq!(world.counter_open(shop), open);
        let account = world.ledger.default_account(firm).unwrap().account_id;
        assert_eq!(world.bulk_carriers().values().any(|id| id == account), open);
        world.advance_migrated_domains(hours * 60, &BTreeMap::new()).unwrap();
        let plan = world.quote_player_travel("place:paris", ModeSet::ALL).unwrap();
        world.depart_player(plan).unwrap();
        world.advance_migrated_domains(MINUTES_PER_DAY - hours * 60, &BTreeMap::new()).unwrap();
        assert_eq!(world.wages.oldest_unpaid_day(&world.player, firm), Some(2));
        assert_eq!(world.balance().unwrap().reserved, 0);
        assert!(world.ledger.payment_minute(&format!("purchase:personal_life:{order}")).is_none());
        assert!(world.ledger.payment_minute(&format!("service:counter:{order}")).is_none());
        let available = world.ledger.default_account(firm).unwrap().available;
        let receipts: Vec<_> = world.ledger.personal_receipts(firm).filter(|r| r.incoming)
            .map(|r| (r.id, r.kind, r.amount)).collect();
        if open {
            assert!(available >= earned, "available={available}, receipts={receipts:?}");
            let revenue: i64 = receipts.iter().filter(|(_, kind, _)| matches!(*kind, "service_fee" | "freight"))
                .map(|(_, _, amount)| *amount).sum();
            assert!(revenue >= earned, "receipts={receipts:?}");
        } else {
            assert_eq!(available, 0, "receipts={receipts:?}");
        }
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let (terms, booked, _) = world.employment().unwrap();
        assert!(!booked);
        assert!(!world.counter_handover_workers(&terms.employer).contains(world.player.as_str()));
        let shift = world.completed_firm_work(firm, 1).unwrap().into_iter()
            .find(|s| s.worker == world.player).unwrap();
        let paid = if open { earned } else { 0 };
        assert_eq!((shift.hours, shift.accrued_wages, shift.paid_wages, shift.unpaid_wages),
            (hours, earned, paid, earned - paid));
        assert_eq!(world.ledger.posted_amount(&format!("r1:wage:{}:0", shift.work_id),
            world.ledger.default_account(firm).unwrap().account_id, world.balance().unwrap().account_id,
            "wage", shift.work_id), open.then_some(earned));
        assert_eq!(world.wages.oldest_unpaid_day(&world.player, firm), (!open).then_some(2));
        assert_eq!(world.employer_current(&world.player, terms), open);
        world.leave_employment().unwrap();
        assert!(world.employment().is_none());
        assert_eq!(world.wages.oldest_unpaid_day(&world.player, firm), (!open).then_some(2));
    }
}

impl InitialWorld {
    fn character_organization_event(&self, id: u64) -> Option<OrganizationEvent> {
        use super::character_actions::{CharacterAction, ActionOutcome};
        let r = self.character_action(id)?;
        let end = r.completed_minute?;
        let organization = match &r.order {
            CharacterAction::Invest { offer } => self.character_actions.offers.get(offer)?.organization.clone(),
            CharacterAction::FoundWorkshop { .. } if r.outcome == ActionOutcome::Succeeded => format!("organization:character_workshop_{id}"),
            _ => r.order.organization()?.to_owned(),
        };
        Some(OrganizationEvent { organization: organization.clone(), initiator: r.actor.clone(), target: organization,
            reason: format!("{:?}", r.order.kind()), action: OrganizationAction::CharacterInitiative,
            resources: format!("character-action:{id}"), result: r.reason.clone(),
            consequence: format!("费用 {}；资本预留 {}；人脉 {}；暴露增加 {} bps；{:?}",
                r.quote.fee, r.quote.capital, r.quote.contacts, r.quote.exposure, r.outcome),
            start_minute: r.start_minute, end_minute: end })
    }
    pub(super) fn record_character_organization_event(&mut self, id: u64) {
        if let Some(event) = self.character_organization_event(id) { self.activity.record(event); }
    }
}
