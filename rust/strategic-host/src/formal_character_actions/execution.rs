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
            if self.civic_chapter(id).is_some() && matches!(order, CharacterAction::Join { .. }) {
                return Err(invalid("registered chapters require a funded application"));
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
            CharacterAction::TrainCatalogTrait { trait_id } => {
                let Some(def) = wwo_character_core::trait_def(trait_id) else {
                    return Err(invalid("unknown catalog trait"));
                };
                if def.scope != wwo_character_core::TraitScope::Universal
                    || def.acquisition != wwo_character_core::TraitAcquisition::Trainable {
                    return Err(invalid("trait cannot be learned through training"));
                }
                if self.person_age_years(actor)? < u32::from(def.min_age) {
                    return Err(invalid("actor below trait minimum age"));
                }
                let mut owned: BTreeSet<String> = self.character.person_trait_ids(actor).into_iter().collect();
                owned.extend(self.character_resources(actor).unwrap().catalog_traits);
                if owned.contains(trait_id) {
                    return Err(invalid("trait already unlocked"));
                }
                if wwo_character_core::exclusive_conflict(&owned, trait_id).is_some() {
                    return Err(invalid("trait conflicts with an existing trait"));
                }
                Ok(())
            }
            CharacterAction::FoundWorkshop { name, recipe, capital } => {
                if !(100..=MAX_AMOUNT / 2).contains(capital) { return Err(invalid("workshop requires at least 100 minor units of paid capital")); }
                self.prepare_workshop(actor, self.character_actions.sequence.saturating_add(1), name, recipe).map(|_| ())
            }
            CharacterAction::Invest { offer } => {
                let offer = self.character_actions.offers.get(offer).ok_or_else(|| invalid("unknown equity offer"))?;
                let equity = self.enterprises.equity.get(&offer.organization);
                if offer.investor != actor || offer.accepted_action.is_some() || !self.local_to_enterprise(actor, &offer.organization)
                    || !self.organization_can_manage(&offer.organization, &offer.seller)
                    || equity.is_some_and(|e| e.shares.get(&offer.seller).copied().unwrap_or(0) < offer.shares_bps) {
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
                return Err(invalid("workshop lacks local pasture"));
            }
        }
        if plant.inputs.keys().chain(plant.outputs.keys()).any(|id| self.macro_economy.commodity_index(id).is_none()) {
            return Err(invalid("workshop recipe is outside the formal market catalogue"));
        }
        Ok(plant)
    }
    pub fn quote_character_action(&self, actor: &str, order: &CharacterAction) -> io::Result<ActionQuote> {
        self.eligible_character_order(actor, order)?;
        if self.character_action_busy(actor) || self.work.booking(actor).is_some()
            || actor == self.player && (self.player_day.booking.is_some() || self.commute_base().is_some()) {
            return Err(invalid("actor already has a timed commitment"));
        }
        let resources = self.character_resources(actor).unwrap();
        let core_traits: BTreeSet<String> = self.character.person_trait_ids(actor).into_iter().collect();
        let mut quote = ActionQuote::for_traits_with_core(order, &resources, &core_traits);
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
        let core_traits: BTreeSet<String> = self.character.person_trait_ids(actor).into_iter().collect();
        let record = CharacterActionRecord { id, actor: actor.into(), order, place: self.current_place(actor).unwrap().into(),
            start_minute: start, end_minute: end, completed_minute: None, quote,
            resources_before: self.character_resources(actor).unwrap(), core_traits, roll_bps: draw(actor, id, start),
            outcome: ActionOutcome::Pending, reason: "行动进行中".into(), settled: None, intrigue };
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
        for r in self.character_actions.people.values_mut() {
            let bonus = wwo_character_core::action_modifiers_from_owned(&r.catalog_traits, "infiltration").exposure_daily_decay_bonus;
            r.exposure = r.exposure.saturating_sub(25 + bonus);
        }
    }
    pub(crate) fn settle_character_actions(&mut self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let due: Vec<_> = self.character_actions.records.values()
            .filter(|r| r.outcome == ActionOutcome::Pending && r.end_minute <= now).map(|r| r.id).collect();
        for id in due { self.complete_character_action(id)?; }
        let issues: Vec<_> = self.character_actions.publications.values()
            .filter(|p| !p.closed && p.next_issue_minute <= now).map(|p| p.action_id).collect();
        for id in issues { self.publish_character_issue(id)?; }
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
        if record.outcome == ActionOutcome::Succeeded {
            if let CharacterAction::Campaign { organization } = &r.order {
                self.report_campaign(id,&r.actor,organization,&r.place,true);
            }
        }
        self.record_character_organization_event(id);
        Ok(())
    }
    fn apply_character_success(&mut self, r: &CharacterActionRecord) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let mods = action_mods_for_record(r);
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
                let gain = (150 * u32::from(mods.contacts_gain_mul_bps) / 10_000).clamp(1, u32::from(BP)) as u16;
                p.contacts = p.contacts.saturating_add(gain).min(BP);
            }
            CharacterAction::Campaign { organization } => {
                // The previous historical leader remains an ordinary member after an election.
                if let Some(chapter) = self.civic_chapter_mut(organization) {
                    chapter.coordinator = r.actor.clone();
                } else {
                    if let Some(previous) = self.civic_leader(organization).map(str::to_owned) {
                        self.admit_character_member(organization, &previous);
                    }
                    self.admit_character_member(organization, &r.actor);
                }
                self.character_actions.covert_members.entry(organization.clone()).or_default().remove(&r.actor);
                self.character_actions.leaders.insert(organization.clone(), CivicLeadership { leader: r.actor.clone(), action_id: r.id });
                self.gain_influence(&r.actor, organization, 600);
            }
            CharacterAction::Lobby { organization, ideology } => {
                let before = self.organization_policy_bps(organization).unwrap();
                self.character_actions.policies.insert(organization.clone(), shift_ideology(before, *ideology, 250)?);
                self.gain_influence(&r.actor, organization, 200);
            }
            CharacterAction::FoundPress { organization, district, ideology, underground, paper_milli } => {
                self.character_actions.publications.insert(r.id, Publication { action_id: r.id, editor: r.actor.clone(),
                    organization: organization.clone(), place: r.place.clone(), district: *district, ideology: *ideology,
                    underground: *underground, paper_milli: *paper_milli, founded_minute: now, next_issue_minute: now + ISSUE_INTERVAL, closed: false, issues: Vec::new(), settled_through: 0, archived: 0, printed: false });
                self.gain_influence(&r.actor, organization, 300);
            }
            CharacterAction::Train { trait_id } => {
                self.character_actions.people.get_mut(&r.actor).unwrap().traits.insert(*trait_id);
                let _ = self.character.grant_trait(&r.actor, trait_id.catalog_id(), &format!("action:{}", r.id));
            }
            CharacterAction::TrainCatalogTrait { trait_id } => {
                self.character.grant_trait(&r.actor, trait_id, &format!("action:{}", r.id))
                    .map_err(|e| invalid(e.to_string()))?;
                self.character_actions.people.get_mut(&r.actor).unwrap().catalog_traits.insert(trait_id.clone());
            }
            CharacterAction::FoundWorkshop { name, recipe, .. } => {
                let plant = self.prepare_workshop(&r.actor, r.id, name, recipe)?;
                let from = self.ledger.default_account(&r.actor).unwrap().account_id.to_owned();
                self.ledger.open_firm(&plant.firm(), &plant.account(), 0)?;
                self.commit_character_capital(r, &from, &plant.account(), &plant.organization())?;
                let w = Workshop { action_id: r.id, founder: r.actor.clone(), place: r.place.clone(), founded_minute: now,
                    capital: r.quote.capital, plant };
                self.enterprises.equity.insert(w.plant.organization(), EnterpriseEquity {
                    shares: BTreeMap::from([(r.actor.clone(), BP)]), manager: r.actor.clone() });
                self.runtime_organizations.insert(w.plant.organization(), Organization::runtime_workshop(&w));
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
                if e.shares[&r.actor] > 5000 { e.manager = r.actor.clone(); }
                self.character_actions.offers.get_mut(&offer.id).unwrap().accepted_action = Some(r.id);
            }
        }
        let p = self.character_actions.people.get_mut(&r.actor).unwrap();
        let rep_gain = (120 * u32::from(mods.reputation_gain_mul_bps) / 10_000).clamp(1, u32::from(BP)) as u16;
        p.reputation = p.reputation.saturating_add(rep_gain).min(BP);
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
        publication.issues.push(issue);
        if first_public_trace || exposure_suspension {
            self.report_press(id,&p.organization,&p.place,p.district,exposure_suspension);
        }
        Ok(())
    }
    pub(super) fn print_character_issue(&mut self, p: &Publication, issue: &mut PublicationIssue) -> io::Result<()> {
        if self.current_place(&p.editor) != Some(p.place.as_str()) || !self.character_is_member(&p.organization, &p.editor) {
            return Err(invalid("editor is absent or lacks organization access"));
        }
        let resources = self.character_resources(&p.editor).unwrap();
        let (core_traits_owned, mods) = match self.character_actions.records.get(&p.action_id) {
            Some(found_record) => (
                found_record.core_traits.clone(),
                action_mods_for_record(found_record),
            ),
            None => (
                self.character_trait_ids(&p.editor).into_iter().collect(),
                wwo_character_core::ActionTraitModifiers::default(),
            ),
        };
        let order = CharacterAction::FoundPress { organization: p.organization.clone(), district: p.district,
            ideology: p.ideology, underground: p.underground, paper_milli: p.paper_milli };
        let exposure = ActionQuote::for_traits_with_core(&order, &resources, &core_traits_owned).exposure / 2;
        if resources.exposure.saturating_add(exposure) > 9000 { return Err(invalid("exposure too high for another issue")); }
        let unit = self.market_unit_at(&p.place).ok_or_else(|| invalid("press has no local market"))?.to_owned();
        let center = self.stock_center(&unit, &p.place);
        let market = self.macro_economy.markets()[&unit].id.clone();
        let quote = self.retail_quote_at(&unit, &center, "paper", p.paper_milli)?;
        let price = quote.unit_centimes;
        let reference = format!("character-press:{}:{}", p.action_id, issue.minute);
        let ledger = &mut self.ledger;
        let (paid, ()) = self.macro_economy.sell_existing_stock(&unit, &market, quote, price,
            |amount| ledger.buy_from_market(&p.editor, &market, &reference, amount, issue.minute))?;
        // No fallible mutations after the atomic purchase.
        let shift = publication_shift_with_mods(p.paper_milli, mods.press_shift_mul_bps);
        let after = shift_ideology(issue.before, p.ideology, shift).expect("validated distribution");
        let index = IDEOLOGIES.iter().position(|&i| i == p.ideology).unwrap();
        issue.shift_bps = after[index] - issue.before[index];
        issue.after = after; issue.paper_milli = p.paper_milli; issue.paid = paid; issue.exposure = exposure;
        self.character_actions.district_ideology.insert(p.district, after);
        self.gain_influence(&p.editor, &p.organization, shift * 2);
        let r = self.character_actions.people.get_mut(&p.editor).unwrap();
        r.exposure += exposure; r.reputation = r.reputation.saturating_add(30).min(BP);
        Ok(())
    }
    /// A manager consents to a specified transfer of their own shares for new paid-in capital.
    pub fn offer_character_equity(&mut self, seller: &str, investor: &str, organization: &str,
        amount: i64, shares_bps: u16) -> io::Result<u64> {
        let org = self.organization(organization).ok_or_else(|| invalid("unknown enterprise"))?;
        let owned = self.enterprises.equity.get(organization).map_or(BP, |e| e.shares.get(seller).copied().unwrap_or(0));
        if org.kind != OrganizationKind::Enterprise || !self.organization_can_manage(organization, seller)
            || !self.local_to_enterprise(seller, organization) || !self.local_to_enterprise(investor, organization)
            || self.enterprises.equity.get(organization).is_none() && (org.principal().map(|p| self.estate_owner(p)) != Some(seller)
                || self.ledger.payment_minute(&format!("partnership:{organization}")).is_some())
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
        if !self.organization_can_manage(organization, actor) { return Err(invalid("dividend requires enterprise management")); }
        let org = self.organization(organization).unwrap();
        let firm = org.firm.as_deref().unwrap();
        let equity = self.enterprises.equity.get(organization).ok_or_else(|| invalid("enterprise has no share register"))?;
        // All operating history, not the AI's rolling profit window. Capital is never a profit.
        let distributable = self.ledger.realized_profit(firm);
        if amount <= 0 || i128::from(amount) > distributable || self.ledger.default_account(firm).unwrap().available < amount {
            return Err(invalid("dividend exceeds realized retained profit or available cash"));
        }
        let from = org.account.clone().unwrap();
        let mut allocations: Vec<_> = equity.shares.iter().map(|(person, &share)| {
            (person.clone(), (i128::from(amount) * i128::from(share) / 10000) as i64,
                (i128::from(amount) * i128::from(share) % 10000) as u16)
        }).collect();
        let remainder = amount - allocations.iter().map(|(_, n, _)| n).sum::<i64>();
        allocations.sort_by(|a,b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        for (_, n, _) in allocations.iter_mut().take(remainder as usize) { *n += 1; }
        let id = self.character_actions.sequence.checked_add(1).filter(|&n| n <= MAX_AMOUNT as u64).ok_or_else(|| invalid("sequence exhausted"))?;
        let accounts: Vec<_> = allocations.iter().filter(|(_, n, _)| *n > 0).map(|(person, n, _)|
            (format!("character-dividend:{id}:{person}"), self.ledger.default_account(person).unwrap().account_id.to_owned(), *n)).collect();
        let legs: Vec<_> = accounts.iter().map(|(ref_id, to, n)| PaymentLeg { id: ref_id, from: &from, to, amount: *n, kind: "dividend", reference: organization }).collect();
        self.ledger.batch_payment(&format!("character-dividend:{id}"), &legs, self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        self.character_actions.sequence = id;
        Ok(())
    }
}
