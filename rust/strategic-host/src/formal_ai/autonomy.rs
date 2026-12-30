//! Low-frequency NPC decisions. Orders are settled by the same authority and
//! paid stock/transport paths as explicit commands. This module owns no balances.
use super::InitialWorld;
use crate::{
    administrative::AdminId,
    formal_bootstrap::finance::PrivateFinanceOrder,
    resource_layers::contract::MineralSurveyKind,
    transport::{operations::Traffic, TransportMode},
};
use std::{collections::{BTreeMap, BTreeSet}, io};

// Weekly appointments are deterministic without saved queues or per-day logs.
fn appointment(key: &str, day: i64) -> bool {
    let spread = key.bytes().fold(0u32, |n, b| n.wrapping_mul(31).wrapping_add(u32::from(b)));
    i64::from(spread % 7) == day.rem_euclid(7)
}

fn project_key(key: &str) -> u64 {
    key.bytes().fold(0xcbf29ce484222325u64,
        |n, b| (n ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

// A quote may be refused for normal lack of authority, funds, work or stock.
// I/O/integrity failures should still abort the world operation.
fn declined(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData)
}

impl InitialWorld {
    // Only the internal carrier review may sign for its own legal entity.
    // There is no proxy person, personal withdrawal or command delegation.
    pub(in crate::formal_bootstrap) fn carrier_mandate(&self,id:&str,actor:&str)->bool {
        if actor!=id {return actor!=self.player && self.org_can_borrow_or_transfer_asset(id,actor);}
        let Some(org)=self.organization(id).filter(|o|o.is_merchant()) else {return false};
        let Ok(key)=self.market_org_id(id) else {return false};
        if self.player_directs(id) || self.merchant_operator(org)!=Some(id)
            || self.org_registry.office_control(&key)==0 || self.org_registry.office_is_acting(&key)
            || self.market_firm(&key).is_err() {return false;}
        let Ok(row)=self.org_registry.live(&key) else {return false};
        match self.org_registry.office_holder(&key) {
            Some(crate::org_core::Principal::Faction(i))=>row.factions().get(i).is_some_and(|f|f.control.get()>0),
            Some(crate::org_core::Principal::Organization(parent))=>
                row.parent()==Some(&parent) && row.can_direct(crate::org_core::SuperiorRight::Finance)
                && self.org_registry.office_control(&parent)>0 && !self.player_directs(parent.as_str()),
            _=>false,
        }
    }

    // This week's equipment request joins the same day's field invoices.
    // It has no second stock entitlement, cash grant or execution slot.
    pub(in crate::formal_bootstrap) fn preposition_due(&self, id:&str, day:i64)->bool {
        appointment(id,day) && self.armies().get(id).is_some_and(|a|
            a.strength>0 && !a.ordnance.peacetime && !self.player_directs(&a.government)
            && self.can_order_army_march(&a.government,id) && self.active_opponent(&a.government).is_some()
            && self.deployed_district(a).is_some() && self.military_counter_public(a)
            && a.destination.is_none() && !self.armies.engaged(id))
    }

    pub(super) fn review_autonomous_logistics(&mut self, day: i64) -> io::Result<()> {
        let mut war = BTreeSet::new();
        let army_ids: Vec<_> = self.armies().iter().filter_map(|(id, army)| {
            if !appointment(id, day) || army.strength == 0 || army.ordnance.peacetime
                || self.player_directs(&army.government)
                || !self.can_order_army_march(&army.government, id)
            { return None; }
            let owner = &army.government;
            if !war.contains(owner) {
                if self.active_opponent(owner).is_none() { return None; }
                war.insert(owner.clone());
            }
            Some((id.clone(), owner.clone()))
        }).collect();
        let mut recruited = BTreeSet::new();
        for (id, owner) in army_ids {
            if recruited.contains(&owner) || self.discretionary_cash(&owner) <= 0 { continue; }
            let Some(need) = self.paid_replacement_need(&id) else { continue; };
            match self.reinforce_army(&owner, &id, need) {
                Ok(()) => { recruited.insert(owner); },
                Err(error) if declined(&error) => {},
                Err(error) => return Err(error),
            }
        }
        if day >= 7 {
            self.review_transport_bottlenecks(day)?;
        }
        Ok(())
    }

    fn review_transport_bottlenecks(&mut self, day: i64) -> io::Result<()> {
        // Only topology is cached. A restored world reconstructs it; current owner,
        // cash, damage, reservations and capacity are still read at the appointment.
        let revision = self.network_geometry_revision();
        if self.intraday.review_edges.as_ref().is_none_or(|(r, _)| *r != revision) {
            let net = self.transport.network();
            let mut edges = BTreeMap::<String, Vec<String>>::new();
            for edge in net.segments().filter(|e| !e.prototype_only && matches!(e.mode,
                TransportMode::Rail | TransportMode::PortTransfer | TransportMode::InlandWaterway)) {
                for place in [&edge.from, &edge.to] {
                    edges.entry(place.clone()).or_default().push(edge.id.clone());
                    if let Some(transfer) = net.segment(&format!("transfer:{place}")) {
                        if &transfer.from != place {
                            edges.entry(transfer.from.clone()).or_default().push(edge.id.clone());
                        }
                    }
                }
            }
            self.intraday.review_edges = Some((revision, edges));
        }
        let carriers = self.bulk_carriers();
        if carriers.is_empty() { return Ok(()); }
        let owners: BTreeMap<_, _> = self.organizations().filter_map(|org| {
            if !org.is_merchant() || self.player_directs(&org.id) { return None; }
            let actor = self.merchant_operator(org)?;
            let account = self.ledger.default_account(org.firm.as_deref()?)?;
            if account.available <= 0 || !self.carrier_mandate(&org.id, actor) {
                return None;
            }
            Some((account.account_id, (org.id.as_str(), actor)))
        }).collect();
        let now = self.clock.snapshot().total_minutes;
        let (_, index) = self.intraday.review_edges.as_ref().expect("transport review index");
        let edges: BTreeSet<_> = carriers.iter().filter(|(_, account)|
            owners.get(account.as_str()).is_some_and(|(owner, _)| appointment(owner, day)))
            .filter_map(|(station, _)| index.get(station)).flatten().collect();
        let candidates: Vec<_> = edges.into_iter().filter_map(|id| {
            let edge = self.transport.network().segment(id)?;
            let access = self.transport.network().availability(&edge.id)?;
            if !access.open || access.cause.is_some() || access.capacity_units != edge.profile.capacity_units {
                return None;
            }
            let (opening, stages) = self.transport.expansion_basis(&edge.id)?;
            // At most two autonomous improvements per physical segment.
            if stages >= 2 { return None; }
            let &(owner, actor) = [&edge.from, &edge.to].into_iter().find_map(|place|
                carriers.get(place).or_else(||self.transport.network().segment(&format!("transfer:{place}")).and_then(|e|carriers.get(&e.from)))
                    .and_then(|account| owners.get(account.as_str())))?;
            // A second-end carrier cannot claim the first owner's weekly review.
            if !appointment(owner, day) { return None; }
            let available = |from: &str| self.transport.service_capacity(&edge.id, from).map(|c|
                c.line_limit.saturating_sub(c.line_used)
                    .min(c.service_limit.saturating_sub(c.service_used))
                    .min(c.cargo_limit.saturating_sub(c.cargo_used)));
            let room = available(&edge.from)?.max(available(&edge.to).unwrap_or(0));
            let waiting = self.transport.reserved_legs(&edge.id).any(|r|
                !r.moving && r.starts > now && !matches!(r.traffic, Traffic::Passenger | Traffic::Migration)
                && self.transport.plan(r.id).is_some_and(|p| p.departure_minute() <= now
                    && p.first_departure_minute() == r.starts
                    && p.route().legs.first().is_some_and(|l| l.segment_id == edge.id))
                && (self.transport.berth_pool_busy(&edge.id)
                    || available(&r.leg.from).is_some_and(|n| n < r.load_units)));
            let full = room == 0 && self.transport.service_capacity(&edge.id, &edge.from)
                .is_some_and(|c| c.line_used != 0);
            if !waiting && !full && !self.transport.berth_pool_busy(&edge.id) { return None; }
            Some((!waiting, edge.id.clone(), owner.to_owned(), actor.to_owned(),
                edge.mode, stages, (opening / 8).clamp(1, 128)))
        }).collect();
        let mut candidates = candidates;
        candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut committed = BTreeSet::new();
        // Preserve the former ceiling of sixteen proposals per week.
        let quota = if day.rem_euclid(7) < 2 { 3 } else { 2 };
        for (_, edge, owner, actor, mode, stage, slots) in candidates.into_iter().take(quota) {
            if committed.contains(&owner) { continue; }
            let amount = i64::from(slots) * 1000;
            let required = if mode == TransportMode::Rail { "railway_equipment" } else { "cement" };
            let project = format!("ai-expansion-{:016x}-{stage}", project_key(&edge));
            let inputs = [(required, amount), ("steel", amount / 2), ("lumber", amount / 4)];
            let result = if matches!(mode, TransportMode::Rail | TransportMode::InlandWaterway) {
                self.propose_carrier_works(&edge, &owner, &actor, slots)
            } else { self.commission_autonomous_berth(&project, &edge, &owner, &actor, slots, &inputs) };
            match result {
                Ok(()) => { committed.insert(owner); },
                Err(error) if declined(&error) || error.kind()==io::ErrorKind::WouldBlock => {},
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub(super) fn review_autonomous_minerals(&mut self, owner: &str, districts: &[AdminId]) -> io::Result<()> {
        if self.discretionary_cash(owner) <= 0 || self.fiscal_standing(owner).is_some_and(|s| s.under_pressure) {
            return Ok(());
        }
        if !self.autonomous_mineral_authority(owner) { return Ok(()); }
        let mut candidates: Vec<_> = districts.iter().copied().flat_map(|district|
            self.minerals().district(district.index() as u16).filter_map(move |(good, mine)| {
                let total = mine.shallow_total_milli();
                let shallow = mine.shallow_remaining_milli();
                if !mine.discovered() || total == 0 { return None; }
                // A paid discovery opens a construction opportunity, not a working mine.
                let greenfield=mine.working_capacity_milli()==0 && shallow>0;
                if !greenfield && shallow > total / 10 {return None}
                // Specie directly administered by the treasury are not private
                // investment opportunities. Consider only recognized market minerals.
                if !crate::mineral_lifecycle::market_mineral(good) { return None; }
                let target = if greenfield { Some(mine.capacity_milli()) } else if mine.deep_surveyed() {
                    let capacity = mine.working_capacity_milli();
                    let limit = mine.capacity_milli();
                    if mine.reserve_milli() == 0 || capacity >= limit
                        || (capacity > 0 && mine.deep_remaining_milli() <= capacity.saturating_mul(14))
                    { return None; }
                    Some(limit)
                } else {
                    if mine.working_capacity_milli() == 0 || mine.deep_total_milli() == 0 { return None; }
                    None
                };
                Some((shallow, district, good, target))
            })).collect();
        candidates.sort_unstable();
        for (_, district, good, target) in candidates.into_iter().take(4) {
            let stage = if let Some(capacity) = target {
                self.invest_mineral_mine_as(owner, owner, district, good, Some(capacity))
            } else {
                self.dispatch_mineral_survey_as(owner, owner, district, good, MineralSurveyKind::Deep)
            };
            match stage {
                Ok(_) => break,
                Err(error) if declined(&error) || error.kind()==io::ErrorKind::WouldBlock => {},
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub(super) fn review_merchant_remittance(&mut self, id: &str, day: i64) -> io::Result<()> {
        use crate::formal_bootstrap::finance::private_credit::BankStatus;
        if day < 7 || self.player_directs(id) { return Ok(()); }
        let Some(holder) = self.organization(id).filter(|org| org.is_merchant()) else { return Ok(()); };
        let Some(actor) = self.merchant_operator(holder) else { return Ok(()); };
        let Some(account) = holder.firm.as_deref().and_then(|f| self.ledger.default_account(f)) else { return Ok(()); };
        if !self.carrier_mandate(id, actor) { return Ok(()); }

        let recent = self.ledger.operating_result(account.account_id, day - 6);
        let gap = recent.saturating_neg().saturating_sub(i128::from(account.available))
            .clamp(0, i128::from(crate::formal_ledger::MAX_AMOUNT)) as i64;
        if gap < 200 { return Ok(()); }
        let account_currency = account.denomination;
        let destination = holder.place.as_str();
        let registry_holder = self.market_org_id(id).ok().and_then(|key| self.org_registry.live(&key).ok());
        let parent = registry_holder.filter(|org| org.can_direct(crate::org_core::SuperiorRight::Finance))
            .and_then(|org| org.parent());
        // Covered drafts require a genuine existing acceptance; the formal host
        // has no pending merchant-acceptance register to buy from. Never create
        // another company's debt just because a holder needs working cash.
        // The remittance path instead transfers existing cash between related
        // organizations, once per recipient, so AI cannot add a daily receipt log.
        let order_id = format!("ai-merchant-remit-{:016x}", project_key(id));
        if self.has_institution_clearing(&order_id) { return Ok(()); }
        let payer = self.organizations().filter(|org| org.id != id && org.place != destination
                && !self.player_directs(&org.id))
            .filter_map(|org| {
                let payer_actor = self.merchant_operator(org)?;
                let registry_payer = self.market_org_id(&org.id).ok().and_then(|key| self.org_registry.live(&key).ok());
                let sibling = parent.is_some_and(|parent| registry_payer
                    .filter(|row| row.can_direct(crate::org_core::SuperiorRight::Finance))
                    .and_then(|row| row.parent()) == Some(parent));
                let shared_owner = match (registry_holder.map(|row| row.owner()), registry_payer.map(|row| row.owner())) {
                    (Some(crate::org_core::Owner::Person(a)), Some(crate::org_core::Owner::Person(b))) => a == b,
                    _ => false,
                };
                if !(sibling || shared_owner || payer_actor == actor)
                    || !self.carrier_mandate(&org.id, payer_actor) { return None; }
                let cash = self.ledger.default_account(org.firm.as_deref()?)?;
                if cash.denomination != account_currency { return None; }
                let profit = self.ledger.operating_result(cash.account_id, day - 6).max(0);
                let amount = i128::from(cash.available / 4).min(profit / 2).min(i128::from(gap)) as i64;
                (amount >= 200).then_some((amount, org.id.as_str(), payer_actor))
            }).max();
        let Some((principal, payer, payer_actor)) = payer else { return Ok(()); };
        let bank = self.private_credit().banks().filter(|bank|
            bank.status == BankStatus::Operating && bank.capital() > 0
                && bank.organization != payer && bank.organization != id
                && !self.player_directs(&bank.organization))
            .filter_map(|bank| {
                let org = self.organization(&bank.organization)?;
                let bank_key = self.market_org_id(&org.id).ok()?;
                let executive = if self.org_registry.office_registered(&bank_key) {
                    self.org_registry.office_person(&bank_key)
                } else {
                    self.org_registry.live(&bank_key).ok().and_then(|row| match row.executive()? {
                        crate::org_core::Leader::Historical { person, .. } => Some(person.as_str()),
                        _ => None,
                    })
                };
                let bank_actor = [executive, org.principal(), self.civic_leader(&org.id),
                    self.chamber(&org.id).map(|row| row.founder.as_str())].into_iter().flatten()
                    .find(|person| *person != self.player && self.org_can_borrow_or_transfer_asset(&org.id, person))?;
                let funds = self.ledger.org_account(&bank_key)?;
                if funds.denomination != account_currency { return None; }
                Some((org.place != destination && org.place != self.organization(payer)?.place,
                    org.id.as_str(), bank_actor))
            }).min();
        let Some((_, bank, bank_actor)) = bank else { return Ok(()); };
        let order = PrivateFinanceOrder::RemitAcrossRegions {
            id: order_id, bank: bank.to_owned(), payer: payer.to_owned(), payee: id.to_owned(),
            principal, fee_bp: 50,
        };
        // The related-party, currency, earned surplus and bank signature
        // checks above apply to this one typed transfer, never to player input.
        if !self.carrier_mandate(payer,payer_actor) || !self.org_can_borrow_or_transfer_asset(bank,bank_actor) {
            return Ok(());
        }
        match self.apply_private_finance_order(order) {
            Ok(()) => Ok(()),
            Err(error) if declined(&error) => Ok(()),
            Err(error) => Err(error),
        }
    }
}
