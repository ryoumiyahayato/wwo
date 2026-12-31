use super::*;
use crate::{formal_bootstrap::organization_registration::Organization, formal_enterprise::{EnterpriseEquity, IndustrialPlant}, formal_ledger::MAX_AMOUNT};

fn influence(people: &mut BTreeMap<String, CharacterResources>, person: &str, org: &str, amount: u16) {
    let n = people.entry(person.into()).or_default().influence.entry(org.into()).or_default();
    *n = n.saturating_add(amount).min(BP);
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn restore_character_enterprises(&mut self, credit: &crate::formal_bootstrap::finance::private_credit::PrivateCredit) -> io::Result<()> {
        for (firm, w) in &self.enterprises.workshops {
            let p = &w.plant;
            let expected = IndustrialPlant::workshop_plant(w.action_id, &p.name, &p.polity, &p.district,
                p.district_id, &p.labor_pool, &p.recipe)?;
            if *p != expected || *firm != p.firm() || self.organization(firm).is_some()
                || self.enterprise_opening.industry.contains_key(firm)
                || !self.identities.contains_key(&w.founder) || self.residence_unit_at(&w.place) != Some(p.labor_pool.as_str())
                || self.character_location_at(&w.place).admin_id != Some(p.district_id)
                || self.market_unit_at(&w.place) != Some(p.polity.as_str())
                || !(0..=self.clock.snapshot().total_minutes).contains(&w.founded_minute)
                || !(100..=MAX_AMOUNT / 2).contains(&w.capital)
                || self.enterprises.industry_batches.as_ref().and_then(|rows| rows.get(firm)).is_some_and(|&batches|
                    !self.valid_runtime_factory_output(credit, p, w.founded_minute / MINUTES_PER_DAY, batches))
                || p.inputs.keys().chain(p.outputs.keys()).any(|good| self.macro_economy.commodity_index(good).is_none()) {
                return Err(invalid("invalid runtime workshop identity or recipe"));
            }
        }
        self.runtime_organizations = self.enterprises.workshops.values()
            .map(|w| (w.plant.organization(), Organization::runtime_workshop(w))).collect();
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn close_action_history(&mut self, now: i64) -> io::Result<()> {
        // Crises use fourteen days of organization activity. Keep a full month
        // for the player, plus original founding, ownership and evidence links.
        self.expire_readings(now);
        let cutoff = now - 31 * MINUTES_PER_DAY;
        let book = &self.character_actions;
        let old = book.base.as_ref().map_or(0, |b| b.cutoff);
        if cutoff <= old || !(book.records.values().any(|r| r.completed_minute.is_some_and(|m| (old..cutoff).contains(&m))
            || r.withdrawn_minute.is_some_and(|m| (old..cutoff).contains(&m)))
            || book.publications.values().any(|p| p.issues.first().is_some_and(|i| i.minute < cutoff))) {
            return Ok(());
        }
        let mut retained = self.activity.referenced_actions();
        retained.extend(book.leaders.values().map(|l| l.action_id));
        let mut base = ActionBase { cutoff, ..Default::default() };
        self.replay_actions(Some(&mut base))?;
        let book = &mut self.character_actions;
        book.base = Some(base);
        for p in book.publications.values_mut() {
            let n = p.issues.partition_point(|i| i.minute < cutoff);
            for issue in p.issues.drain(..n) {
                p.archived += 1;
                p.printed |= issue.paid > 0;
            }
        }
        book.records.retain(|id, r| retained.contains(id) || r.settled.is_none()
            || r.completed_minute.is_none_or(|m| m >= cutoff)
            || r.outcome == ActionOutcome::Succeeded && matches!(r.order,
                CharacterAction::FoundPress { .. } | CharacterAction::FoundWorkshop { .. }
                | CharacterAction::Invest { .. } | CharacterAction::SubvertTroops { .. }
                | CharacterAction::GatherLeverage { .. } | CharacterAction::Join { covert: true, .. }));
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_character_actions(&self) -> io::Result<()> {
        self.validate_readings()?;
        self.replay_actions(None)
    }

    fn replay_actions(&self, mut capture: Option<&mut ActionBase>) -> io::Result<()> {
        let b = &self.character_actions;
        let now = self.clock.snapshot().total_minutes;
        let mut pending = BTreeSet::new();
        let mut holds = BTreeMap::new();
        let mut events = Vec::new();
        let mut ids = BTreeSet::new();
        for (&id, r) in &b.records {
            if id == 0 || id != r.id || id > b.sequence || !ids.insert(id) || !self.identities.contains_key(&r.actor)
                || !(0..=now).contains(&r.start_minute) || r.end_minute <= r.start_minute
                || r.end_minute > MAX_AMOUNT || r.end_minute - r.start_minute != r.quote.duration_minutes
                || r.roll_bps != draw(&r.actor, id, r.start_minute) || r.reason.is_empty() || r.reason.len() > 1024
                || self.market_unit_at(&r.place).is_none()
                || r.council_motion.is_some_and(|n| n == 0 || n > self.council_totals().filed
                    || r.outcome != ActionOutcome::Succeeded
                    || !matches!(r.order, CharacterAction::Campaign { .. } | CharacterAction::Lobby { .. }))
                || r.order.organization().is_some_and(|o| self.civic_organization(o).is_none()) {
                return Err(invalid("invalid character action identity, order or clock"));
            }
            if let Some(minute) = r.withdrawn_minute {
                if r.outcome != ActionOutcome::Succeeded || !matches!(r.order, CharacterAction::Join { covert: true, .. })
                    || r.completed_minute.is_none_or(|end| minute < end || minute > now) {
                    return Err(invalid("withdrawal without a prior clandestine admission"));
                }
                events.push((minute, 4, id));
            }
            match &r.order {
                CharacterAction::FoundPress { organization, district, underground, paper_milli, .. } => {
                    let civic = self.civic_organization(organization).unwrap();
                    if !(1..=1000).contains(paper_milli) || civic.district_id != Some(*district)
                        || self.character_location_at(&r.place).admin_id != Some(*district)
                        || !underground && civic.legality != super::super::organization_registration::CivicLegality::Legal {
                        return Err(invalid("invalid saved press location, legality or print run"));
                    }
                }
                CharacterAction::Join { organization, covert: false } if self.civic_organization(organization).unwrap().legality
                    != super::super::organization_registration::CivicLegality::Legal => return Err(invalid("nonlegal public admission")),
                CharacterAction::Train { trait_id } if r.resources_before.traits.contains(trait_id) => return Err(invalid("duplicate trait training")),
                _ => (),
            }
            let capital = match &r.order {
                CharacterAction::FoundWorkshop { capital, .. } if (100..=MAX_AMOUNT / 2).contains(capital) => *capital,
                CharacterAction::Invest { offer } => b.offers.get(offer).filter(|o| o.investor == r.actor && o.minute <= r.start_minute)
                    .ok_or_else(|| invalid("action has no matching investor offer"))?.amount,
                CharacterAction::SubvertTroops { funds, .. } if (100..=MAX_AMOUNT / 2).contains(funds) => *funds,
                CharacterAction::SubvertTroops { .. } => return Err(invalid("invalid subversion capital")),
                CharacterAction::FoundWorkshop { .. } => return Err(invalid("invalid workshop capital")),
                _ => 0,
            };
            let mut quote = ActionQuote::for_traits(&r.order, &r.resources_before); quote.capital = capital;
            if quote != r.quote { return Err(invalid("saved action terms differ from booked traits and resources")); }
            let from = self.ledger.default_account(&r.actor).unwrap().account_id;
            if let Some((fee, paid)) = r.settled {
                let expected = if r.outcome == ActionOutcome::Succeeded { capital } else { 0 };
                if fee != quote.fee || paid != expected || !r.completed_minute.is_some_and(|m| self.ledger.before_window(m))
                    || self.ledger.payment(&r.reference()).is_some()
                    || self.ledger.payment(&format!("character-equity:{id}")).is_some()
                    || self.ledger.payment(&format!("character-subversion:{id}")).is_some() {
                    return Err(invalid("invalid settled action"));
                }
            } else if !self.ledger.has_payment(&r.reference(), from, SERVICE_ACCOUNT, quote.fee, "service_fee", &r.reference())
                || self.ledger.payment_minute(&r.reference()) != Some(r.start_minute) {
                return Err(invalid("character action lacks its fee receipt"));
            }
            events.push((r.start_minute, 1, id));
            match r.outcome {
                ActionOutcome::Pending => {
                    if r.completed_minute.is_some() || r.end_minute <= now || !pending.insert(&r.actor)
                        || self.work.booking(&r.actor).is_some() || r.actor == self.player && self.player_day.booking.is_some() {
                        return Err(invalid("invalid pending character commitment"));
                    }
                    if quote.capital > 0 { holds.insert(r.hold(), (from.to_owned(), quote.capital)); }
                }
                _ => {
                    let end = r.completed_minute.filter(|&end| (r.start_minute..=r.end_minute.min(now)).contains(&end))
                        .ok_or_else(|| invalid("invalid completed character action clock"))?;
                    if r.outcome != ActionOutcome::Cancelled && end != r.end_minute
                        || r.outcome == ActionOutcome::Succeeded && r.roll_bps >= quote.success_bps {
                        return Err(invalid("invalid character action outcome"));
                    }
                    events.push((end, 2, id));
                }
            }
            if r.outcome == ActionOutcome::Succeeded && capital > 0 && r.settled.is_none() {
                if let CharacterAction::SubvertTroops { army, .. } = &r.order {
                    let receipt = format!("character-subversion:{id}");
                    if !self.ledger.has_payment(&receipt, from, SERVICE_ACCOUNT, capital, "service_fee", army)
                        || self.ledger.payment_minute(&receipt) != r.completed_minute {
                        return Err(invalid("missing paid subversion receipt"));
                    }
                    continue;
                }
                let org = match &r.order { CharacterAction::FoundWorkshop { .. } => format!("organization:character_workshop_{id}"),
                    CharacterAction::Invest { offer } => b.offers[offer].organization.clone(), _ => unreachable!() };
                let to = self.organization(&org).and_then(|o| o.account.as_deref()).ok_or_else(|| invalid("capital has no enterprise"))?;
                let receipt = format!("character-equity:{id}");
                if !self.ledger.has_payment(&receipt, from, to, capital, "equity_issue", &org)
                    || self.ledger.payment_minute(&receipt) != r.completed_minute {
                    return Err(invalid("missing paid-in capital receipt"));
                }
            }
        }
        self.gallery_holds(&mut holds)?;
        let actual: BTreeMap<_,_> = self.ledger.character_action_holds().map(|(id, a, n)| (id.into(), (a.into(), n))).collect();
        if actual != holds { return Err(invalid("character capital holds differ from pending actions")); }
        for (&id, o) in &b.offers {
            if id == 0 || id != o.id || id > b.sequence || !ids.insert(id) || !(0..=now).contains(&o.minute)
                || !(1..=MAX_AMOUNT / 2).contains(&o.amount) || !(1..=BP).contains(&o.shares_bps)
                || o.seller == o.investor || !self.identities.contains_key(&o.seller) || !self.identities.contains_key(&o.investor)
                || self.organization(&o.organization).is_none_or(|org| org.firm.is_none())
                || o.accepted_action.is_some_and(|a| !b.records.get(&a).is_some_and(|r|
                    r.outcome == ActionOutcome::Succeeded && r.actor == o.investor && r.order == CharacterAction::Invest { offer: id })) {
                return Err(invalid("invalid saved equity offer"));
            }
        }
        for (&id, p) in &b.publications {
            let r = b.records.get(&id).ok_or_else(|| invalid("publication has no founding action"))?;
            if p.settled_through < 0 || p.settled_through > 0 && !self.ledger.before_window(p.settled_through - 1)
                || !(1..=1000).contains(&p.paper_milli) || p.action_id != id || p.editor != r.actor || p.place != r.place || r.completed_minute != Some(p.founded_minute)
                || r.outcome != ActionOutcome::Succeeded
                || r.order != (CharacterAction::FoundPress { organization: p.organization.clone(), district: p.district,
                    ideology: p.ideology, underground: p.underground, paper_milli: p.paper_milli }) {
                return Err(invalid("publication differs from its founding action"));
            }
            let archived = b.base.as_ref().map_or(0, |base|
                (base.cutoff - 1 - p.founded_minute).max(0) / ISSUE_INTERVAL);
            if !(0..=archived).contains(&p.archived) || (!p.closed && p.archived != archived)
                || p.archived == 0 && p.printed {
                return Err(invalid("invalid archived issue count"));
            }
            for (i, issue) in p.issues.iter().enumerate() {
                if issue.minute != p.founded_minute + (p.archived + i as i64 + 1) * ISSUE_INTERVAL || issue.minute > now
                    || issue.reason.is_empty() || issue.reason.len() > 1024 { return Err(invalid("invalid publication chronology")); }
                events.push((issue.minute, 3, id));
            }
            if p.next_issue_minute != p.founded_minute + (p.issue_count() + 1) * ISSUE_INTERVAL
                || !p.closed && p.next_issue_minute <= now
                || p.closed && self.population.unit_for_person(&p.editor).is_some() {
                return Err(invalid("invalid publication schedule"));
            }
        }
        // A resignation at the instant admission settles precedes the next application.
        events.sort_unstable_by_key(|&(minute, event, id)| (minute, if event == 1 { 3 } else { event - 2 }, id));
        let mut people = BTreeMap::<String, CharacterResources>::new();
        let mut leaders = BTreeMap::<String, CivicLeadership>::new();
        let mut policies = BTreeMap::new();
        let mut districts = BTreeMap::new();
        let mut equity = BTreeMap::<String, EnterpriseEquity>::new();
        let mut transfers = self.auctions().equity_transfers().into_iter().peekable();
        let mut workshop_ids = BTreeSet::new();
        let mut presses = BTreeSet::new();
        let mut covert = BTreeMap::<String, BTreeSet<String>>::new();
        let mut last_day = 0;
        let mut intervals = BTreeMap::<String, i64>::new();
        let mut start = 0;
        if let Some(base) = &b.base {
            if !self.ledger.before_window(base.cutoff) || !(0..=base.cutoff / MINUTES_PER_DAY).contains(&base.last_day)
                || base.people.iter().any(|(id, p)| !self.identities.contains_key(id) || p.contacts > BP
                    || p.exposure > BP || p.reputation > BP || p.influence.values().any(|&n| n > BP))
                || base.districts.values().chain(base.policies.values()).any(|v| v.iter().map(|&n| u32::from(n)).sum::<u32>() != 10000) {
                return Err(invalid("invalid character carry"));
            }
            start = base.cutoff;
            last_day = base.last_day;
            people.clone_from(&base.people);
            leaders.clone_from(&base.leaders);
            districts.clone_from(&base.districts);
            policies.clone_from(&base.policies);
            covert.clone_from(&base.covert);
        }
        // The sentinel captures the state immediately before the new horizon.
        for (minute, event, id) in events.into_iter().chain([(i64::MAX, 0, 0)]) {
            if capture.as_ref().is_some_and(|base| minute >= base.cutoff) {
                let base = capture.take().unwrap();
                base.last_day = last_day;
                base.people.clone_from(&people);
                base.leaders.clone_from(&leaders);
                base.districts.clone_from(&districts);
                base.policies.clone_from(&policies);
                base.covert.clone_from(&covert);
                return Ok(());
            }
            if event == 0 { break; }
            let r = &b.records[&id];
            if minute < start {
                if event == 1 {
                    if !people.contains_key(&r.actor) { return Err(invalid("missing carried actor")); }
                    intervals.insert(r.actor.clone(), r.completed_minute.unwrap_or(r.end_minute));
                }
                // Only the durable factory and title registers still need rebuilding.
                if event != 2 || !matches!(r.order, CharacterAction::FoundWorkshop { .. }
                    | CharacterAction::Invest { .. } | CharacterAction::FoundPress { .. }) { continue; }
            }
            if minute >= start {
            let day = minute / MINUTES_PER_DAY;
            let recovery = ((day - last_day) * 25).min(10000) as u16;
            for p in people.values_mut() { p.exposure = p.exposure.saturating_sub(recovery); }
            last_day = day;
            }
            if event == 1 {
                let state = people.entry(r.actor.clone()).or_default();
                if *state != r.resources_before || state.contacts < r.quote.contacts
                    || u32::from(state.exposure) + u32::from(r.quote.exposure) > 10000
                    || intervals.get(&r.actor).is_some_and(|&end| end > minute) {
                    return Err(invalid("character resources or overlapping action intervals differ from history"));
                }
                intervals.insert(r.actor.clone(), r.completed_minute.unwrap_or(r.end_minute));
                state.contacts -= r.quote.contacts; state.exposure += r.quote.exposure;
            } else if event == 2 && r.outcome == ActionOutcome::Succeeded {
                match &r.order {
                    CharacterAction::GatherLeverage { .. } | CharacterAction::SubvertTroops { .. } => (),
                    CharacterAction::Join { organization, covert: hidden } => {
                        influence(&mut people, &r.actor, organization, 600);
                        if *hidden { covert.entry(organization.clone()).or_default().insert(r.actor.clone()); }
                    },
                    CharacterAction::Organize { organization } => {
                        influence(&mut people, &r.actor, organization, 700);
                        let p = people.get_mut(&r.actor).unwrap(); p.contacts = p.contacts.saturating_add(150).min(BP);
                    }
                    CharacterAction::Campaign { organization } => {
                        if r.council_motion.is_none() {
                            covert.entry(organization.clone()).or_default().remove(&r.actor);
                            leaders.insert(organization.clone(), CivicLeadership { leader: r.actor.clone(), action_id: id });
                        }
                        influence(&mut people, &r.actor, organization, 600);
                    }
                    CharacterAction::Lobby { organization, ideology } => {
                        if r.council_motion.is_none() {
                            let c = self.civic_organization(organization).unwrap();
                            let prior = policies.get(organization).copied().unwrap_or(catalog()?.query(&c.polity, &c.district).unwrap().distribution.basis_points());
                            policies.insert(organization.clone(), shift_ideology(prior, *ideology, 250)?);
                        }
                        influence(&mut people, &r.actor, organization, 200);
                    }
                    CharacterAction::FoundPress { organization, .. } => {
                        if !b.publications.contains_key(&id) { return Err(invalid("missing founded publication")); }
                        presses.insert(id);
                        if minute >= start { influence(&mut people, &r.actor, organization, 300); }
                    }
                    CharacterAction::Train { trait_id } => { people.get_mut(&r.actor).unwrap().traits.insert(*trait_id); }
                    CharacterAction::FoundWorkshop { name, recipe, .. } => {
                        let firm = format!("firm:character_workshop_{id}");
                        let w = self.enterprises.workshops.get(&firm).ok_or_else(|| invalid("missing founded workshop"))?;
                        if w.action_id != id || w.founder != r.actor || w.capital != r.quote.capital || w.place != r.place
                            || w.founded_minute != minute || w.plant.name != *name || w.plant.recipe != *recipe {
                            return Err(invalid("workshop differs from founding action"));
                        }
                        workshop_ids.insert(firm);
                        equity.insert(w.plant.organization(), EnterpriseEquity { manager: r.actor.clone(), shares: BTreeMap::from([(r.actor.clone(), BP)]) });
                    }
                    CharacterAction::Invest { offer } => {
                        let o = &b.offers[offer];
                        if o.accepted_action != Some(id) { return Err(invalid("investment offer is not settled")); }
                        while transfers.peek().is_some_and(|(_,s)| s.day*MINUTES_PER_DAY <= minute) {
                            let (org,sale)=transfers.next().unwrap();
                            equity.insert(org.to_owned(),sale.equity());
                        }
                        if !equity.contains_key(&o.organization) && (!self.organization(&o.organization).and_then(|org| org.principal())
                            .is_some_and(|p| self.estates.entitled_at(p, &o.seller, o.minute))
                            || self.ledger.payment_minute(&format!("partnership:{}", o.organization)).is_some()) {
                            return Err(invalid("first equity issue lacks the registered proprietor's consent"));
                        }
                        let e = equity.entry(o.organization.clone()).or_insert_with(|| EnterpriseEquity {
                            manager: o.seller.clone(), shares: BTreeMap::from([(o.seller.clone(), BP)]) });
                        // A sale can precede a death in the same minute.
                        self.estates.vest_shares(e, minute - 1)?;
                        // A charter appointment can change the signatory
                        // without rewriting the original register's manager.
                        if e.shares.get(&o.seller).copied().unwrap_or(0) < o.shares_bps {
                            self.estates.vest_shares(e, minute)?;
                        }
                        if e.shares.get(&o.seller).copied().unwrap_or(0) < o.shares_bps {
                            return Err(invalid("equity exceeded the consenting holder's shares"));
                        }
                        *e.shares.get_mut(&o.seller).unwrap() -= o.shares_bps;
                        *e.shares.entry(o.investor.clone()).or_default() += o.shares_bps;
                        e.shares.retain(|_, n| *n > 0);
                        if e.shares[&o.investor] > 5000 { e.manager = o.investor.clone(); }
                    }
                }
                if minute < start { continue; }
                let p = people.get_mut(&r.actor).unwrap(); p.reputation = p.reputation.saturating_add(120).min(BP);
            } else if event == 4 {
                let org = r.order.organization().unwrap();
                let members = covert.get_mut(org).ok_or_else(|| invalid("withdrawal without membership"))?;
                if !members.remove(&r.actor) { return Err(invalid("withdrawal of a nonmember")); }
                if members.is_empty() { covert.remove(org); }
            } else if event == 3 {
                let p = &b.publications[&id];
                let issue = p.issues.iter().find(|i| i.minute == minute).unwrap();
                let (polity, district) = self.district_identity(p.district)?;
                let before = districts.get(&p.district).copied().unwrap_or(catalog()?.query(&polity, &district).unwrap().distribution.basis_points());
                if issue.before != before { return Err(invalid("publication ideology history is discontinuous")); }
                let reference = format!("character-press:{id}:{minute}");
                if issue.paper_milli == 0 {
                    if issue.paid != 0 || issue.exposure != 0 || issue.shift_bps != 0 || issue.after != before
                        || self.ledger.has_purchase(&p.editor, &reference) { return Err(invalid("unprinted issue changed resources")); }
                } else {
                    let resources = &people[&p.editor];
                    let exposure = ActionQuote::for_traits(&r.order, resources).exposure / 2;
                    let after = shift_ideology(before, p.ideology, publication_shift(p.paper_milli))?;
                    let target = IDEOLOGIES.iter().position(|&i| i == p.ideology).unwrap();
                    if issue.paper_milli != p.paper_milli || issue.paid <= 0 || issue.after != after
                        || issue.shift_bps != after[target] - before[target] || issue.exposure != exposure
                        || match self.ledger.payment(&format!("purchase:{reference}")) {
                            Some(r) => !self.ledger.has_purchase(&p.editor, &reference) || r.amount != issue.paid || r.minute != minute,
                            None => minute >= p.settled_through,
                        } {
                        return Err(invalid("printed issue lacks conserved ideology or paid paper"));
                    }
                    districts.insert(p.district, after);
                    influence(&mut people, &p.editor, &p.organization, publication_shift(p.paper_milli) * 2);
                    let resources = people.get_mut(&p.editor).unwrap();
                    resources.exposure += exposure; resources.reputation = resources.reputation.saturating_add(30).min(BP);
                }
            }
        }
        let recovery = ((now / MINUTES_PER_DAY - last_day) * 25).min(10000) as u16;
        for p in people.values_mut() { p.exposure = p.exposure.saturating_sub(recovery); }
        // Successful investments remain in action history, but a later funded
        // insolvency resolution extinguishes the former owners' current rights.
        for (org,sale) in transfers {
            equity.insert(org.to_owned(),sale.equity());
        }
        equity.retain(|id, _| !self.finance.private_credit.sites().any(|s|
            s.organization == *id && s.original_equity_extinguished));
        for row in equity.values_mut() { self.estates.vest_shares(row, now)?; }
        if covert != b.covert_members || people != b.people || leaders != b.leaders || policies != b.policies || districts != b.district_ideology
            || equity != self.enterprises.equity || workshop_ids.len() != self.enterprises.workshops.len()
            || presses.len() != b.publications.len() || b.sequence > MAX_AMOUNT as u64 {
            return Err(invalid("character resources, leadership, equity or ideologies differ from settled history"));
        }
        for (org, members) in &b.covert_members {
            if self.civic_organization(org).is_none() || members.iter().any(|person|
                !b.records.values().any(|r| r.actor == *person && r.outcome == ActionOutcome::Succeeded && r.withdrawn_minute.is_none()
                    && r.order == CharacterAction::Join { organization: org.clone(), covert: true })) {
                return Err(invalid("covert membership lacks an admission"));
            }
        }
        self.validate_character_intrigue()
    }
}
