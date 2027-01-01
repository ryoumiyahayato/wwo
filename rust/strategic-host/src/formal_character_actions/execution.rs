use super::*;
use crate::{formal_bootstrap::organization_registration::{CivicLegality, Organization, OrganizationKind},
    formal_enterprise::{EnterpriseEquity, IndustrialPlant, Workshop}, formal_ledger::{MAX_AMOUNT, PaymentLeg}};

impl InitialWorld {
    fn local_to_civic(&self, actor: &str, id: &str) -> bool {
        let Some(org) = self.organization(id) else { return false };
        self.current_place(actor) == Some(org.place.as_str()) || self.civic_organization(id).is_some_and(|c|
            self.character_location(actor).and_then(|l| l.admin_id).is_some_and(|d| Some(d) == c.district_id))
    }
    fn eligible_character_order(&self, actor: &str, order: &CharacterAction) -> io::Result<()> {
        if self.population.unit_for_person(actor).is_none() || self.person_age_years(actor)? < 18
            || self.current_place(actor).is_none() || self.service.named_target(actor).is_some() {
            return Err(invalid("action requires a living adult civilian at a known location"));
        }
        if let Some(id) = order.organization() {
            if let CharacterAction::Join { covert, .. } = order {
                if !self.accepts_direct_membership(id, *covert) { return Err(invalid("该组织当前不受理此类入会申请。")); }
            }
            let civic = self.civic_organization(id).ok_or_else(|| invalid("action requires a registered civic organization"))?;
            if !self.local_to_civic(actor, id) { return Err(invalid("actor is outside the organization's district")); }
            match order {
                CharacterAction::Join { covert, .. } => {
                    if self.character_is_member(id, actor) { return Err(invalid("actor already belongs to this organization")); }
                    if !covert && civic.legality != CivicLegality::Legal { return Err(invalid("nonlegal organization requires clandestine entry")); }
                }
                _ if !self.character_is_member(id, actor) => return Err(invalid("actor has no standing in this organization")),
                CharacterAction::Campaign { .. } if !self.can_propose_faction_policy(id, actor)
                    || self.organization_control_bps(id, actor) < 5000 || self.civic_leader(id) == Some(actor) =>
                    return Err(invalid("campaign requires a majority support base and a contested leadership")),
                CharacterAction::Lobby { .. } if !self.can_propose_faction_policy(id, actor) =>
                    return Err(invalid("faction proposal requires 2000 influence")),
                CharacterAction::FoundPress { district, underground, paper_milli, .. } => {
                    if !(1..=1000).contains(paper_milli) || civic.district_id != Some(*district)
                        || self.character_location(actor).and_then(|l| l.admin_id) != Some(*district)
                        || !underground && civic.legality != CivicLegality::Legal
                        || self.publications().any(|p| p.editor == actor && !p.closed) {
                        return Err(invalid("press requires local standing, legal form and no existing active publication"));
                    }
                    self.district_ideology_bps(*district)?;
                }
                _ => (),
            }
        }
        match order {
            CharacterAction::GatherLeverage { government } => self.gatherable_leverage(actor, government).map(|_| ()),
            CharacterAction::SubvertTroops { army, government, funds } => self.validate_subversion(actor, army, government, *funds),
            CharacterAction::Train { trait_id } if self.character_resources(actor).unwrap().traits.contains(trait_id) =>
                Err(invalid("trait already unlocked")),
            CharacterAction::FoundWorkshop { name, recipe, capital } => {
                if !(100..=MAX_AMOUNT / 2).contains(capital) { return Err(invalid("workshop requires at least 100 minor units of paid capital")); }
                self.prepare_workshop(actor, self.character_actions.sequence.saturating_add(1), name, recipe).map(|_| ())
            }
            CharacterAction::Invest { offer } => {
                let offer = self.character_actions.offers.get(offer).ok_or_else(|| invalid("unknown equity offer"))?;
                if offer.investor != actor || offer.accepted_action.is_some() || !self.local_to_enterprise(actor, &offer.organization)
                    || !self.org_can_operate(&offer.organization, &offer.seller)
                    || self.saleable_equity(&offer.organization, &offer.seller) < offer.shares_bps {
                    return Err(invalid("equity offer lacks live owner consent or sufficient shares"));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn local_to_enterprise(&self, actor: &str, id: &str) -> bool {
        self.organization(id).is_some_and(|o| o.kind == OrganizationKind::Enterprise && self.current_place(actor) == Some(o.place.as_str()))
    }
    fn prepare_workshop(&self, actor: &str, id: u64, name: &str, recipe: &str) -> io::Result<IndustrialPlant> {
        let location = self.character_location(actor).ok_or_else(|| invalid("workshop needs a location"))?;
        let district = location.admin_id.ok_or_else(|| invalid("workshop needs a registered district"))?;
        let (polity, region) = self.district_identity(district)?;
        let pool = self.residence_unit_at(self.current_place(actor).unwrap()).ok_or_else(|| invalid("workshop lacks local population"))?;
        let plant = IndustrialPlant::workshop_plant(id, name, &polity, &region, district, pool, recipe)?;
        if let Some((good, units)) = plant.resource_lot() {
            let index = self.macro_economy.commodity_index(good).ok_or_else(|| invalid("unknown resource"))?;
            let capacity = (units * 1000.).ceil() as u64;
            if !self.district_resources.districts.get(&district)
                .is_some_and(|d| d.supports_working_capacity(index, capacity)) {
                return Err(invalid("workshop lacks local agricultural capacity"));
            }
        }
        if plant.inputs.keys().chain(plant.outputs.keys()).any(|id| self.macro_economy.commodity_index(id).is_none()) {
            return Err(invalid("workshop recipe is outside the formal market catalogue"));
        }
        Ok(plant)
    }
    pub fn quote_character_action(&self, actor: &str, order: &CharacterAction) -> io::Result<ActionQuote> {
        // Only a new application passes here. Existing action tickets are
        // settled and restored against their original terms.
        if matches!(order, CharacterAction::FoundWorkshop { recipe, .. }
            if self.economic_opening.requires_process_equipment(recipe)) {
            return Err(invalid("须由具备工艺授权的企业建厂，每个生产单元须实购并安装0.010组机械。个人作坊出资不含设备。"));
        }
        if self.economic_opening.industry_power_equipment()
            && matches!(order, CharacterAction::FoundWorkshop { recipe, .. } if recipe == "thermal_power") {
            return Err(invalid("火电厂须通过企业建厂购置发电机组。作坊出资不含设备和供电线路。"));
        }
        if self.economic_opening.industry_registered_stills()
            && matches!(order, CharacterAction::FoundWorkshop { recipe, .. } if recipe == "oil_refinery") {
            return Err(invalid("炼油须通过企业建厂采购并安装蒸馏设备。普通作坊只缴资本，无法开办炼厂。"));
        }
        self.eligible_character_order(actor, order)?;
        if self.character_action_busy(actor) || self.work.booking(actor).is_some()
            || actor == self.player && (self.player_day.booking.is_some() || self.commute_base().is_some()) {
            return Err(invalid("actor already has a timed commitment"));
        }
        let resources = self.character_resources(actor).unwrap();
        let mut quote = ActionQuote::for_traits(order, &resources);
        quote.capital = match order {
            CharacterAction::FoundWorkshop { capital, .. } => *capital,
            CharacterAction::Invest { offer } => self.character_actions.offers[offer].amount,
            CharacterAction::SubvertTroops { funds, .. } => *funds,
            _ => 0,
        };
        if resources.contacts < quote.contacts || u32::from(resources.exposure) + u32::from(quote.exposure) > 10000
            || self.ledger.default_account(actor).is_none_or(|a| a.available < quote.fee + quote.capital) {
            return Err(invalid("insufficient funds, contacts or concealment"));
        }
        Ok(quote)
    }
    pub fn start_character_action(&mut self, actor: &str, order: CharacterAction) -> io::Result<u64> {
        let quote = self.quote_character_action(actor, &order)?;
        let id = self.character_actions.sequence.checked_add(1).filter(|&id| id <= MAX_AMOUNT as u64)
            .ok_or_else(|| invalid("character action sequence exhausted"))?;
        let start = self.clock.snapshot().total_minutes;
        let end = start.checked_add(quote.duration_minutes).filter(|&t| t <= MAX_AMOUNT)
            .ok_or_else(|| invalid("character action exceeds supported clock"))?;
        let intrigue = self.character_intrigue_context(actor, &order)?;
        let record = CharacterActionRecord { id, actor: actor.into(), order, place: self.current_place(actor).unwrap().into(),
            start_minute: start, end_minute: end, completed_minute: None, quote,
            resources_before: self.character_resources(actor).unwrap(), roll_bps: draw(actor, id, start),
            outcome: ActionOutcome::Pending, reason: "行动进行中".into(), settled: None, intrigue,
            council_motion: None, withdrawn_minute: None };
        if self.ledger.default_account(SERVICE).is_none() { self.ledger.open_firm(SERVICE, SERVICE_ACCOUNT, 0)?; }
        let from = self.ledger.default_account(actor).unwrap().account_id.to_owned();
        if quote.capital > 0 { self.ledger.reserve(&record.hold(), &from, quote.capital)?; }
        if let Err(e) = self.ledger.transfer(&record.reference(), &from, SERVICE_ACCOUNT, quote.fee, start, "service_fee", &record.reference()) {
            if quote.capital > 0 { self.ledger.release(&record.hold(), quote.capital)?; }
            return Err(e);
        }
        let resources = self.character_actions.people.entry(actor.into()).or_default();
        resources.contacts -= quote.contacts;
        resources.exposure += quote.exposure;
        self.character_actions.sequence = id;
        if let CharacterAction::Campaign { organization } = &record.order {
            self.report_campaign(id,actor,organization,&record.place,false);
        }
        self.character_actions.records.insert(id, record);
        Ok(id)
    }
    pub fn cancel_character_action(&mut self, actor: &str, id: u64) -> io::Result<()> {
        let r = self.character_actions.records.get(&id).ok_or_else(|| invalid("unknown action"))?;
        if r.actor != actor || r.outcome != ActionOutcome::Pending { return Err(invalid("action cannot be cancelled by this actor")); }
        if r.quote.capital > 0 { self.ledger.release(&r.hold(), r.quote.capital)?; }
        let r = self.character_actions.records.get_mut(&id).unwrap();
        r.outcome = ActionOutcome::Cancelled;
        r.completed_minute = Some(self.clock.snapshot().total_minutes);
        r.reason = "行动取消；释放资本预留，已发生的费用不退回".into();
        self.record_character_organization_event(id);
        Ok(())
    }
    pub(crate) fn next_character_action_minute(&self) -> Option<i64> {
        self.character_actions.records.values().filter(|r| r.outcome == ActionOutcome::Pending).map(|r| r.end_minute)
            .chain(self.character_actions.publications.values().filter(|p| !p.closed).map(|p| p.next_issue_minute)).min()
    }
    pub(crate) fn stop_character_actions_on_death(&mut self, actor: &str, minute: i64) -> io::Result<()> {
        let ids: Vec<_> = self.character_action_records().filter(|r| r.actor == actor && r.outcome == ActionOutcome::Pending).map(|r| r.id).collect();
        for id in ids {
            let r = &self.character_actions.records[&id];
            if r.quote.capital > 0 { self.ledger.release(&r.hold(), r.quote.capital)?; }
            let r = self.character_actions.records.get_mut(&id).unwrap();
            r.outcome = ActionOutcome::Cancelled; r.completed_minute = Some(minute); r.reason = "人物死亡，行动终止并释放资本预留".into();
            self.record_character_organization_event(id);
        }
        for p in self.character_actions.publications.values_mut().filter(|p| p.editor == actor) { p.closed = true; }
        Ok(())
    }
    pub(crate) fn recover_character_exposure(&mut self) {
        for r in self.character_actions.people.values_mut() { r.exposure = r.exposure.saturating_sub(25); }
    }
    pub(crate) fn settle_character_actions(&mut self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let due: Vec<_> = self.character_actions.records.values()
            .filter(|r| r.outcome == ActionOutcome::Pending && r.end_minute <= now).map(|r| r.id).collect();
        for id in due { self.complete_character_action(id)?; }
        let issues: Vec<_> = self.character_actions.publications.values()
            .filter(|p| !p.closed && p.next_issue_minute <= now).map(|p| p.action_id).collect();
        for id in issues { self.consider_news(id,now); self.publish_character_issue(id)?; }
        Ok(())
    }
    fn complete_character_action(&mut self, id: u64) -> io::Result<()> {
        let r = self.character_actions.records[&id].clone();
        let valid = self.eligible_character_order(&r.actor, &r.order)
            .and_then(|_| if self.current_place(&r.actor) == Some(&r.place) { Ok(()) } else { Err(invalid("actor left action site")) });
        let outcome = match valid {
            Err(e) => Err(e),
            Ok(()) if r.roll_bps >= r.quote.success_bps => Err(invalid("本次行动未获足够支持")),
            Ok(()) => self.apply_character_success(&r),
        };
        if outcome.is_err() && r.quote.capital > 0 { self.ledger.release(&r.hold(), r.quote.capital)?; }
        let record = self.character_actions.records.get_mut(&id).unwrap();
        record.completed_minute = Some(self.clock.snapshot().total_minutes);
        match outcome {
            Ok(()) => { record.outcome = ActionOutcome::Succeeded; record.reason = "行动成功，结果已写回正式世界".into(); }
            Err(e) => { record.outcome = ActionOutcome::Failed; record.reason = e.to_string(); }
        }
        if let Some(n) = record.council_motion {
            record.reason = format!("已取得派系提名，进入第 {n} 号议案，结果以正式决定为准");
        }
        self.record_character_organization_event(id);
        Ok(())
    }
    fn apply_character_success(&mut self, r: &CharacterActionRecord) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        match &r.order {
            CharacterAction::GatherLeverage { .. } | CharacterAction::SubvertTroops { .. } => self.complete_character_intrigue(r)?,
            CharacterAction::Join { organization, covert } => {
                if *covert { self.character_actions.covert_members.entry(organization.clone()).or_default().insert(r.actor.clone()); }
                else { self.admit_character_member(organization, &r.actor); }
                self.gain_influence(&r.actor, organization, 600);
            }
            CharacterAction::Organize { organization } => {
                self.gain_influence(&r.actor, organization, 700);
                let p = self.character_actions.people.get_mut(&r.actor).unwrap();
                p.contacts = p.contacts.saturating_add(150).min(BP);
            }
            CharacterAction::Campaign { organization } => {
                let measure = crate::formal_bootstrap::council::Measure::Appoint(
                    crate::org_core::Principal::Person(r.actor.clone()));
                let n = self.secure_civic_hearing(organization, &r.actor, measure)?;
                self.character_actions.records.get_mut(&r.id).unwrap().council_motion = Some(n);
                self.gain_influence(&r.actor, organization, 600);
            }
            CharacterAction::Lobby { organization, ideology } => {
                let measure = crate::formal_bootstrap::council::Measure::Programme(*ideology);
                let n = self.secure_civic_hearing(organization, &r.actor, measure)?;
                self.character_actions.records.get_mut(&r.id).unwrap().council_motion = Some(n);
                self.gain_influence(&r.actor, organization, 200);
            }
            CharacterAction::FoundPress { organization, district, ideology, underground, paper_milli } => {
                self.character_actions.publications.insert(r.id, Publication { action_id: r.id, editor: r.actor.clone(),
                    organization: organization.clone(), place: r.place.clone(), district: *district, ideology: *ideology,
                    underground: *underground, paper_milli: *paper_milli, founded_minute: now, next_issue_minute: now + ISSUE_INTERVAL, closed: false, issues: Vec::new(), settled_through: 0, archived: 0, printed: false });
                self.gain_influence(&r.actor, organization, 300);
            }
            CharacterAction::Train { trait_id } => { self.character_actions.people.get_mut(&r.actor).unwrap().traits.insert(*trait_id); }
            CharacterAction::FoundWorkshop { name, recipe, .. } => {
                let plant = self.prepare_workshop(&r.actor, r.id, name, recipe)?;
                let from = self.ledger.default_account(&r.actor).unwrap().account_id.to_owned();
                self.ledger.open_firm(&plant.firm(), &plant.account(), 0)?;
                self.commit_character_capital(r, &from, &plant.account(), &plant.organization())?;
                let w = Workshop { action_id: r.id, founder: r.actor.clone(), place: r.place.clone(), founded_minute: now,
                    capital: r.quote.capital, plant };
                self.enterprises.equity.insert(w.plant.organization(), EnterpriseEquity {
                    shares: BTreeMap::from([(r.actor.clone(), BP)]), manager: r.actor.clone() });
                let identity = Organization::runtime_workshop(&w);
                self.register_civil_org(&identity)?;
                self.runtime_organizations.insert(w.plant.organization(), identity);
                self.record_existing_officer(&w.plant.organization(), &r.actor);
                crate::formal_enterprise::Line::register(&mut self.enterprises.lines, &w.plant)?;
                self.enterprises.workshops.insert(w.plant.firm(), w);
            }
            CharacterAction::Invest { offer } => {
                let offer = self.character_actions.offers[offer].clone();
                let org = self.organization(&offer.organization).unwrap();
                let to = org.account.clone().unwrap();
                let from = self.ledger.default_account(&r.actor).unwrap().account_id.to_owned();
                self.commit_character_capital(r, &from, &to, &offer.organization)?;
                let e = self.enterprises.equity.entry(offer.organization.clone()).or_insert_with(|| EnterpriseEquity {
                    manager: offer.seller.clone(), shares: BTreeMap::from([(offer.seller.clone(), BP)]) });
                *e.shares.get_mut(&offer.seller).unwrap() -= offer.shares_bps;
                *e.shares.entry(r.actor.clone()).or_default() += offer.shares_bps;
                e.shares.retain(|_, n| *n > 0);
                if e.shares[&r.actor] > 5000 {
                    e.manager = r.actor.clone();
                    self.record_capital_appointment(&offer.organization, &r.actor);
                }
                // A serving shareholder may have sold their last qualifying
                // share without transferring a majority to anyone.
                self.release_departed_officers(&offer.organization);
                self.character_actions.offers.get_mut(&offer.id).unwrap().accepted_action = Some(r.id);
            }
        }
        let p = self.character_actions.people.get_mut(&r.actor).unwrap();
        p.reputation = p.reputation.saturating_add(120).min(BP);
        Ok(())
    }
    fn commit_character_capital(&mut self, r: &CharacterActionRecord, from: &str, to: &str, organization: &str) -> io::Result<()> {
        let reference = format!("character-equity:{}", r.id);
        let hold = r.hold();
        self.ledger.batch_payment(&reference, &[PaymentLeg { id: &reference, from, to,
            amount: r.quote.capital, kind: "equity_issue", reference: organization }], self.clock.snapshot().total_minutes,
            &BTreeMap::from([(hold.as_str(), r.quote.capital)]))
    }
    fn gain_influence(&mut self, actor: &str, organization: &str, amount: u16) {
        let influence = self.character_actions.people.entry(actor.into()).or_default().influence.entry(organization.into()).or_default();
        *influence = influence.saturating_add(amount).min(BP);
    }
    fn publish_character_issue(&mut self, id: u64) -> io::Result<()> {
        let p = self.character_actions.publications[&id].clone();
        let now = self.clock.snapshot().total_minutes;
        if self.population.unit_for_person(&p.editor).is_none() {
            self.character_actions.publications.get_mut(&id).unwrap().closed = true;
            return Ok(());
        }
        let before = self.district_civic_ideology_bps(p.district)?;
        let mut issue = PublicationIssue { minute: now, paper_milli: 0, paid: 0, exposure: 0, shift_bps: 0,
            reason: String::new(), before, after: before };
        let result = self.print_character_issue(&p, &mut issue);
        issue.reason = match result { Ok(()) => "已印行并传播".into(), Err(e) => format!("停刊一期：{e}") };
        let publication = self.character_actions.publications.get_mut(&id).unwrap();
        publication.next_issue_minute = now + ISSUE_INTERVAL;
        let first_public_trace = p.underground && issue.paid > 0 && !p.printed && !p.issues.iter().any(|old| old.paid > 0);
        let exposure_suspension = p.underground && issue.reason.contains("exposure too high")
            && !p.issues.last().is_some_and(|old|old.reason.contains("exposure too high"));
        let offer = !p.underground && issue.paid>0 && issue.paper_milli>0;
        publication.issues.push(issue);
        if offer {self.offer_public_reading(&p,now); self.review_wire_news(id,now);}
        if first_public_trace || exposure_suspension {
            self.report_press(id,&p.organization,&p.place,p.district,exposure_suspension);
        }
        Ok(())
    }
    fn issue_market(&self, p: &Publication) -> io::Result<(u16,String,String)> {
        if self.current_place(&p.editor) != Some(p.place.as_str()) || !self.character_is_member(&p.organization, &p.editor) {
            return Err(invalid("editor is absent or lacks organization access"));
        }
        let resources = self.character_resources(&p.editor).ok_or_else(||invalid("unknown editor"))?;
        let order = CharacterAction::FoundPress { organization: p.organization.clone(), district: p.district,
            ideology: p.ideology, underground: p.underground, paper_milli: p.paper_milli };
        let exposure = ActionQuote::for_traits(&order, &resources).exposure / 2;
        if resources.exposure.saturating_add(exposure) > 9000 { return Err(invalid("exposure too high for another issue")); }
        let unit = self.market_unit_at(&p.place).ok_or_else(|| invalid("press has no local market"))?.to_owned();
        let center = self.stock_center(&unit, &p.place);
        Ok((exposure,unit,center))
    }

    pub(in crate::formal_bootstrap) fn add_press_orders(&self, orders:&mut BTreeMap<String,i64>) {
        let now=self.clock.snapshot().total_minutes;
        let mut issues=self.publications().filter(|p| !p.closed && p.next_issue_minute>now
            && p.next_issue_minute-now<=ISSUE_INTERVAL).collect::<Vec<_>>();
        issues.sort_unstable_by_key(|p|(p.next_issue_minute,p.action_id));
        let mut balances=BTreeMap::new();
        for p in issues {
            if self.population.unit_for_person(&p.editor).is_none() {continue;}
            let Ok((_,unit,center))=self.issue_market(p) else {continue};
            let Some(ticks)=self.paper_ask(&unit,&center) else {continue};
            let cost=crate::formal_household::demand::precise_expense(p.paper_milli as u64,ticks);
            let available=balances.entry(p.editor.as_str()).or_insert_with(||
                self.ledger.default_account(&p.editor).map_or(0,|a|a.available.max(0) as u64));
            if cost>*available {continue;}
            *available-=cost;
            let total=orders.entry(center).or_default();
            *total=total.saturating_add(p.paper_milli);
        }
    }

    pub(super) fn print_character_issue(&mut self, p: &Publication, issue: &mut PublicationIssue) -> io::Result<()> {
        let (exposure,unit,center)=self.issue_market(p)?;
        let market = self.macro_economy.markets()[&unit].id.clone();
        let quote = self.retail_quote_at(&unit, &center, "paper", p.paper_milli)?;
        let price = quote.unit_centimes;
        let reference = format!("character-press:{}:{}", p.action_id, issue.minute);
        let ledger = &mut self.ledger;
        let (paid, ()) = self.macro_economy.sell_existing_stock(&unit, &market, quote, price,
            |amount| ledger.buy_from_market(&p.editor, &market, &reference, amount, issue.minute))?;
        // Only a funded, issued paper counts. Do not record private or school paper purchases.
        if paid > 0 {
            let government = self.administrative_state.get(p.district).and_then(|d| d.controlling_government_org_id.clone());
            let deaths = government.as_deref().and_then(|g| self.war_exhaustion(g)).map_or(0, |w| w.deaths);
            let press = self.telegraph.press.entry(p.district).or_default();
            if press.government != government {
                press.government = government;
                press.recent_lost = Some(deaths);
            }
            press.record_issue(p.ideology, p.paper_milli as u64);
        }
        // No fallible mutations after the atomic purchase.
        let after = shift_ideology(issue.before, p.ideology, publication_shift(p.paper_milli)).expect("validated distribution");
        let index = IDEOLOGIES.iter().position(|&i| i == p.ideology).unwrap();
        issue.shift_bps = after[index] - issue.before[index];
        issue.after = after; issue.paper_milli = p.paper_milli; issue.paid = paid; issue.exposure = exposure;
        self.character_actions.district_ideology.insert(p.district, after);
        self.gain_influence(&p.editor, &p.organization, publication_shift(p.paper_milli) * 2);
        let r = self.character_actions.people.get_mut(&p.editor).unwrap();
        r.exposure += exposure; r.reputation = r.reputation.saturating_add(30).min(BP);
        Ok(())
    }
    /// A manager consents to a specified transfer of their own shares for new paid-in capital.
    // Rechecked when the investment settles. A manager cannot create a
    // personal block of shares out of a public enterprise or a branch.
    fn saleable_equity(&self, id: &str, seller: &str) -> u16 {
        if let Some(equity) = self.enterprises.equity.get(id) {
            return equity.shares.get(seller).copied().unwrap_or(0);
        }
        let Some(row) = self.org_registry.reporting_row(id) else { return 0 };
        if self.proprietor(row).is_some() { return 0; }
        if let crate::org_core::Owner::Person(owner) = row.owner() {
            return if self.estate_owner(owner) == seller { BP } else { 0 };
        }
        let Some(org) = self.organization(id) else { return 0 };
        if org.principal().is_some_and(|p| self.registered_site_owner(org, p)
            && self.estate_owner(p) == seller) { BP } else { 0 }
    }

    pub fn offer_character_equity(&mut self, seller: &str, investor: &str, organization: &str,
        amount: i64, shares_bps: u16) -> io::Result<u64> {
        let org = self.organization(organization).ok_or_else(|| invalid("unknown enterprise"))?;
        let owned = self.saleable_equity(organization, seller);
        if org.kind != OrganizationKind::Enterprise || !self.org_can_operate(organization, seller)
            || !self.local_to_enterprise(seller, organization) || !self.local_to_enterprise(investor, organization)
            || seller == investor || self.population.unit_for_person(investor).is_none()
            || !(1..=MAX_AMOUNT / 2).contains(&amount) || shares_bps == 0 || shares_bps > owned
            || org.account.is_none() {
            return Err(invalid("invalid equity offer or no owner consent"));
        }
        let id = self.character_actions.sequence.checked_add(1).filter(|&id| id <= MAX_AMOUNT as u64).ok_or_else(|| invalid("sequence exhausted"))?;
        self.character_actions.sequence = id;
        self.character_actions.offers.insert(id, EquityOffer { id, seller: seller.into(), investor: investor.into(),
            organization: organization.into(), amount, shares_bps, minute: self.clock.snapshot().total_minutes, accepted_action: None });
        Ok(id)
    }
    pub fn enterprise_equity(&self, organization: &str) -> Option<&EnterpriseEquity> { self.enterprises.equity.get(organization) }
    pub fn distribute_character_dividend(&mut self, actor: &str, organization: &str, amount: i64) -> io::Result<()> {
        if !self.org_can_operate(organization, actor) { return Err(invalid("dividend requires enterprise management")); }
        self.post_company_dividend(organization, amount)
    }

    pub(in crate::formal_bootstrap) fn post_company_dividend(&mut self, organization: &str, amount: i64) -> io::Result<()> {
        let (from, available) = self.distribution_room(organization, self.clock.snapshot().total_minutes)
            .ok_or_else(|| invalid("现行章程、到期债务或实有盈余不允许本次分红"))?;
        if amount <= 0 || amount > available {
            return Err(invalid("dividend exceeds realized retained profit or available cash"));
        }
        let allocations = self.dividend_allocations(organization, amount)
            .ok_or_else(|| invalid("缺少可付款的股权登记或可分配金额过小"))?;
        let id = self.character_actions.sequence.checked_add(1).filter(|&n| n <= MAX_AMOUNT as u64).ok_or_else(|| invalid("sequence exhausted"))?;
        let accounts = allocations.iter().map(|(person, n)| {
            let recipient = self.ledger.equity_account(person).ok_or_else(|| invalid("缺少登记受领账户"))?;
            Ok((format!("character-dividend:{id}:{person}"), recipient.account_id.to_owned(), *n))
        }).collect::<io::Result<Vec<_>>>()?;
        let legs: Vec<_> = accounts.iter().map(|(ref_id, to, n)| PaymentLeg { id: ref_id, from: &from, to, amount: *n, kind: "dividend", reference: organization }).collect();
        self.ledger.batch_payment(&format!("character-dividend:{id}"), &legs, self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        self.character_actions.sequence = id;
        Ok(())
    }
}
