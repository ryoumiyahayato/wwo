//! Current district duties and living personnel in custody, not a second service roll.
use super::*;
use crate::{formal_service::DutyCondition, formal_population::ethos::SocialTraitAxis, formal_ledger::MAX_AMOUNT};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Camp {
    home: String,
    holder: String,
    pub(super) active: u64,
    pub(super) wounded: u64,
    pub(super) named_origin: Option<DutyCondition>,
    meal: Option<(i64, RationIssue)>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct DistrictDuty {
    controller: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colonial_unrest: Option<u16>,
    required: u64,
    supplied: u64,
}

const UNREST_STEP_BP: u16 = 500;
// Excessive remittance, requisition (double), costly food and agitation.
const MAX_UNREST_BP: u16 = 5 * UNREST_STEP_BP;

#[derive(Default)]
pub(in crate::formal_bootstrap) struct DistrictPressure {
    districts: u32,
    pub(in crate::formal_bootstrap) occupied: u32,
    pub(in crate::formal_bootstrap) shortfall: u32,
}

impl DistrictPressure {
    fn add_shortfall(&mut self, unrest: u16, required: u64, supplied: u64) {
        if supplied >= required { return; }
        let uncovered = u128::from(required - supplied) * u128::from(unrest.min(MAX_UNREST_BP));
        self.shortfall += (100 * uncovered / (u128::from(required) * u128::from(MAX_UNREST_BP))) as u32;
    }

    pub(in crate::formal_bootstrap) fn pressure(&self) -> u8 {
        ((75 * self.occupied + self.shortfall) / self.districts.max(1)) as u8
    }
}

#[test]
fn local_garrison_shortfall_is_not_whole_territory_occupation() {
    let mut area = DistrictPressure { districts: 1, ..Default::default() };
    area.add_shortfall(UNREST_STEP_BP, 10, 0);
    assert_eq!(area.pressure(), 20);
    let mut area = DistrictPressure { districts: 1, occupied: 1, shortfall: 0 };
    assert_eq!(area.pressure(), 75);
    area.districts = 4;
    assert!(area.pressure() < 30);
    area.add_shortfall(MAX_UNREST_BP, 10, 5);
    assert_eq!(area.pressure(), 31);
    for _ in 0..2 { area.add_shortfall(MAX_UNREST_BP, 10, 0); }
    assert!(area.pressure() >= 60);
}

fn pair_key(home: &str, holder: &str) -> String { format!("{}:{home}:{holder}",home.len()) }

pub(super) fn camp_entry<'a>(condition: &'a mut ArmyCondition, home: &str, holder: &str, district: AdminId) -> &'a mut Camp {
    condition.camps.entry(pair_key(home,holder)).or_default().entry(district).or_insert_with(||
        Camp { home: home.into(), holder: holder.into(), ..Camp::default() })
}

fn meal_id(unit: &str, owner: &str, district: AdminId) -> String {
    format!("camp:{}:{unit}:{}:{owner}:{}", unit.len(), owner.len(), district.index())
}

pub(super) fn remove_named_captive(condition: &mut ArmyCondition) {
    for camps in condition.camps.values_mut() {
        for camp in camps.values_mut() {
            if let Some(origin) = camp.named_origin.take() {
                if origin == DutyCondition::Wounded { camp.wounded -= 1; } else { camp.active -= 1; }
            }
        }
        camps.retain(|_, c| c.active != 0 || c.wounded != 0);
    }
    condition.camps.retain(|_, c| !c.is_empty());
}

impl InitialWorld {
    /// Only unmet field obligations affect institutional confidence. Reuse
    /// the settled district roster rather than estimating a second garrison.
    pub(in crate::formal_bootstrap) fn troubled_affiliations(&self) -> BTreeMap<&str, DistrictPressure> {
        let mut result = BTreeMap::<&str, DistrictPressure>::new();
        let book = self.administrative_market_book();
        // The scaffold is historical. A formally ceded district no longer
        // measures the original administration's reach, even if occupied again.
        let retained = |district| self.administration().get(district).is_some_and(|state|
            self.administrative_opening.initial.get(district).is_some_and(|old|
                state.legal_polity_id == old.legal_polity_id));
        for (district, _) in self.administration().occupied_districts() {
            if !retained(district) { continue; }
            let Some(subject) = self.district_government_scaffold(district) else { continue };
            let entry = result.entry(&subject.organization).or_default();
            entry.occupied += 1;
            if !book.is_some_and(|b| b.districts.contains_key(&district)) { entry.districts += 1; }
        }
        for (&district, duty) in &self.armies.occupation_duties {
            let Some(unrest) = duty.colonial_unrest else { continue };
            if duty.supplied >= duty.required || !book.is_some_and(|b| b.districts.contains_key(&district)) { continue; }
            let Some((s, p)) = self.imperial_district(district) else { continue };
            if p.organization != duty.controller || !self.fiscal_affiliation(s, p).is_some_and(|a| a.obligations.protection) { continue; }
            result.entry(&s.organization).or_default().add_shortfall(unrest, duty.required, duty.supplied);
        }
        // Include unaffected districts once, including those without garrisons.
        if !result.is_empty() {
            for &district in book.into_iter().flat_map(|b| b.districts.keys()) {
                let Some(subject) = self.district_government_scaffold(district) else { continue };
                if let Some(entry) = result.get_mut(subject.organization.as_str()) {
                    if retained(district) { entry.districts += 1; }
                }
            }
        }
        result
    }

    /// Bilateral peace discharges district assignments, not neutral garrisons.
    /// Pending field contacts have no independent personnel or allocation.
    pub(in crate::formal_bootstrap) fn withdraw_bilateral_duties(&mut self, parties: &[String; 2], withdrawals: &[BTreeSet<AdminId>; 2]) {
        let states = &self.administrative_state;
        self.armies.occupation_duties.retain(|district, duty| duty.colonial_unrest.is_some()
            || !parties.contains(&duty.controller) || states.get(*district).is_some_and(|s|
                s.occupation == crate::administrative::Occupation::Occupied && s.controlling_government_org_id.as_ref() == Some(&duty.controller)));
        let units = &self.armies.units;
        self.armies.contact.retain(|_, c| c.battle_id != 0 || !c.defender.as_ref().is_some_and(|d|
            parties.contains(&units[&c.attacker.id].government) && parties.contains(&units[&d.id].government)
            && units[&c.attacker.id].government != units[&d.id].government));
        // Withdraw the old garrison mandate immediately. Surviving field units
        // use normal movement; a missing/overseas itinerary never teleports them.
        let leaving: Vec<_> = self.armies.units.iter().filter_map(|(id, a)| {
            let side = parties.iter().position(|p| p == &a.government)?;
            let district = self.deployed_district(a)?;
            (withdrawals[side].contains(&district) && self.home_commands_army(a) && !self.armies.engaged(id)
                && !self.army_unavailable_for_land(id)).then(||
                (id.clone(), a.government.clone(), self.place_coordinates(&a.recruiting_place)
                    .and_then(|p| self.world_military_cell_at(p, a.cell.size_km))))
        }).collect();
        for (id, owner, home) in leaving {
            self.armies.pending.retain(|p| p != &id);
            self.armies.units.get_mut(&id).unwrap().destination = None;
            if let Some(cell) = home { let _ = self.order_army_march(&owner, &id, cell); }
        }
    }

    pub(in crate::formal_bootstrap) fn record_custody_from_report(&mut self, id: &str, other: &str,
        count: u64, prior_named: Option<DutyCondition>) {
        if count == 0 { return }
        let Some(unit) = self.armies.units.get(id) else { return };
        let Some(owner) = self.armies.units.get(other).filter(|o| o.government != unit.government)
            .map(|o| o.government.clone()) else { return };
        let Some(district) = self.deployed_district(unit) else { return };
        let named = prior_named == Some(DutyCondition::Active)
            && self.service.serving_in(id).and_then(|p|self.service.field_duty(p)).is_some_and(|d|d.condition == DutyCondition::Captured);
        let army = self.armies.units.get_mut(id).unwrap();
        let camp = camp_entry(&mut army.condition, &army.government, &owner, district);
        camp.active += count;
        if named { camp.named_origin = Some(DutyCondition::Active); }
    }

    /// Transfer only people whose actual captor was recorded. Anonymous legacy
    /// capture totals cannot be attributed to an arbitrary peace agreement.
    pub(in crate::formal_bootstrap) fn repatriate_camps(&mut self, parties: &[String; 2], final_peace: bool) -> io::Result<()> {
        let mut released_named = false;
        for (home, holder) in [(&parties[0], &parties[1]), (&parties[1], &parties[0])] {
            let stand_down = final_peace && self.country_can_stand_down(home);
            let key = pair_key(home, holder);
            let ids: Vec<_> = self.armies.units.iter().filter(|(_,a)| a.condition.camps.contains_key(&key))
                .map(|(id,_)|id.clone()).collect();
            for id in ids {
                let a = &self.armies.units[&id];
                let camps = &a.condition.camps[&key];
                let active: u64 = camps.values().map(|c|c.active).sum();
                let wounded: u64 = camps.values().map(|c|c.wounded).sum();
                let named_origin = camps.values().find_map(|c|c.named_origin);
                let named = named_origin.and_then(|o| self.service.serving_in(&id).map(|p|(p.to_owned(),o)));
                released_named |= named.is_some();
                let return_to_unit = !stand_down && !a.ordnance.peacetime
                    && &a.government == home && self.political_successor(home).is_none()
                    && self.military_organization(&a.organization).and_then(|o|o.commanded_by()).is_some_and(|p|p.as_str() == home)
                    && !self.army_unavailable_for_land(&id) && !self.armies.engaged(&id);
                if !return_to_unit {
                    // The old formation changed allegiance, dissolved or is unavailable.
                    // Cancel already-existing reservations in the original resident pool;
                    // neither invent replacement personnel nor reinforce a foreign formation.
                    let target = ServiceTarget::Strategic(id.clone());
                    let groups: Vec<_> = self.service.assigned_cohorts(&a.pool, &target)
                        .map(|(c,n)|(c.clone(),n)).collect();
                    let mut ordinary = active + wounded - u64::from(named.is_some());
                    if groups.iter().map(|(_,n)|u128::from(*n)).sum::<u128>() < u128::from(ordinary) {
                        return Err(invalid("missing repatriated service reservations"));
                    }
                    for (cohort,n) in groups {
                        let release = n.min(ordinary);
                        if release != 0 { self.service.release_cohort(&a.pool,&cohort,&target,release)?; ordinary -= release; }
                        if ordinary == 0 { break }
                    }
                    if let Some((person,_)) = &named {
                        self.org_registry.discharge_commander(&a.organization, person, self.clock.current_day());
                        self.service.release_named(person);
                    }
                    self.administrative_market_book = None;
                } else if let Some((person,condition)) = named {
                    self.service.duties.get_mut(&person).unwrap().condition = condition;
                }
                let army = self.armies.units.get_mut(&id).unwrap();
                army.condition.camps.remove(&key);
                army.condition.captured -= active + wounded;
                if return_to_unit {
                    army.strength += active;
                    army.condition.wounded += wounded;
                    army.resize_composition();
                } else {
                    // These residents never left the population pool. Releasing service
                    // is their sole return to civilian life; no population credit.
                    army.ordnance.demobilized = army.ordnance.demobilized.saturating_add(active + wounded);
                    let war = self.armies.war.countries.entry(home.clone()).or_default();
                    war.demobilized = war.demobilized.saturating_add(active + wounded);
                    if stand_down && army.strength == 0 && army.condition.wounded == 0 {
                        army.ordnance.peacetime = true;
                    }
                }
            }
        }
        if released_named { self.refresh_custody_offices(); }
        Ok(())
    }

    fn camp_sources(&self, district: AdminId) -> Vec<(String, String, bool)> {
        let Some(book) = self.administrative_market_book() else { return Vec::new() };
        let Some((center, _)) = book.districts.get(&district) else { return Vec::new() };
        let Some(node) = book.nodes.get(center) else { return Vec::new() };
        let net = self.transport.network();
        let here = center.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit))
            .and_then(|p| self.administrative_opening.station_district(net, p)
                .or_else(|| self.administrative_opening.district_for_place(p, self.place_coordinates(p))));
        if here != Some(district) { return Vec::new() }
        vec![(node.unit.clone(), center.clone(), false)]
    }

    pub(super) fn settle_camp_meals(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let mut due = Vec::new();
        for (id, army) in &self.armies.units {
            for (key, camps) in &army.condition.camps {
                for (&district, camp) in camps {
                    if camp.meal.as_ref().is_some_and(|(d,_)| *d == day) { continue }
                    let n = camp.active.checked_add(camp.wounded).ok_or_else(|| invalid("camp roll overflow"))?;
                    due.push((id.clone(), key.clone(), camp.holder.clone(), district, n));
                }
            }
        }
        for (id, key, owner, district, n) in due {
            let sources = self.camp_sources(district);
            let payer = self.ledger.treasury_account(&owner)?;
            let issue = self.purchase_staple_issue(&meal_id(&id, &key, district), &sources, &payer, owner.clone(), n)?;
            self.armies.units.get_mut(&id).unwrap().condition.camps.get_mut(&key).unwrap()
                .get_mut(&district).unwrap().meal = Some((day,issue));
        }
        Ok(())
    }

    /// Staff must already be present, stationary, out of battle and fed by the
    /// existing ration settlement. The same unit cannot serve two districts,
    /// and its regular daily food is never purchased a second time.
    pub(super) fn settle_occupation_duties(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let mut next = BTreeMap::new();
        let mut by_district = BTreeMap::<AdminId, Vec<(&str, &StrategicArmy, u64)>>::new();
        for (id, unit) in &self.armies.units {
            if unit.strength == 0 || unit.destination.is_some() || self.army_unavailable_for_land(id)
                || self.military_refuses_orders(id)
                || self.armies.engaged(id) || self.armies.pending.contains(id) || unit.ordnance.last_day != Some(day) { continue }
            let Some(district) = self.deployed_district(unit) else { continue };
            let Some(ration) = &unit.ordnance.rations else { continue };
            let fed = u64::try_from(ration.issued_milli()).unwrap_or(0) / self.staple_weight_target().max(1) as u64;
            by_district.entry(district).or_default().push((id.as_str(), unit, fed.saturating_sub(unit.condition.wounded).min(unit.strength)));
        }
        // All duties are computed before any ethos/recruitment mutation. Build the
        // resident shares once and only if an eligible district actually needs them.
        let resident_index = std::cell::OnceCell::new();
        let pools = |district| resident_index.get_or_init(|| self.district_resident_index())
            .get(&district).map(Vec::as_slice).unwrap_or(&[]);
        let residents_of = |district| pools(district).iter().map(|&(_, n)| n).sum::<u64>();
        let agitated_in = |district| self.district_ethos_from_pools(pools(district))
            .is_some_and(|p| SocialTraitAxis::Radicalization.above_upper_band(p.axis(SocialTraitAxis::Radicalization)));
        let culture = |district| self.district_readout_from_pools(district, Some(pools(district))).dominant_culture;
        for (district, state) in self.administration().occupied_districts() {
            let Some(owner) = state.controlling_government_org_id.as_ref() else { continue };
            if self.active_opponent(owner).is_none() { continue }
            let residents = residents_of(district);
            if residents == 0 { continue }
            let agitated = agitated_in(district);
            let local_culture = culture(district);
            let mut supplied = 0u64;
            let mut local_liaison = false;
            let mut foreign_liaison = false;
            for &(_, unit, fed) in by_district.get(&district).into_iter().flatten() {
                if &unit.government != owner || fed == 0 { continue }
                supplied = supplied.saturating_add(fed);
                if let (Some(local), Some(home)) = (&local_culture, culture(unit.district)) {
                    if local == &home { local_liaison = true } else { foreign_liaison = true }
                }
            }
            // Different working communities require liaison staff, not a penalty
            // applied to an ethnic group. Unknown culture never counts as a mismatch.
            let required = residents.div_ceil(10_000) + u64::from(agitated || state.contested)
                + u64::from(foreign_liaison && !local_liaison);
            next.insert(district, DistrictDuty { controller: owner.clone(), colonial_unrest: None, required, supplied: supplied.min(required) });
        }
        // The enclave's treaty is not a transfer of sovereignty. Only actual
        // dependent districts can incur this burden; dominions keep home rule.
        if let Some(book) = self.administrative_market_book() {
            let mut prices = BTreeMap::new();
            let seized: BTreeSet<_> = self.dynamic_crisis_log().iter().filter_map(|r| {
                let choice = r.choice.as_ref()?;
                let super::super::dynamic_crises::Scope::District(id) = r.signal.scope else {return None};
                (matches!(choice.decision, super::super::dynamic_crises::Decision::Requisition {quantity_milli, ..} if quantity_milli > 0)
                    && (0..28).contains(&(day-choice.day))).then(|| (id, choice.government.as_ref().unwrap_or(&r.signal.government).as_str()))
            }).collect();
            for (&id,(center,_)) in &book.districts {
                let Some((subject,parent)) = self.imperial_district(id) else {continue};
                if !self.fiscal_affiliation(subject, parent).is_some_and(|a| a.obligations.protection) { continue; }
                if subject.status == super::super::organization_registration::GovernmentStatus::Dominion {continue}
                let Some(node) = book.nodes.get(center) else {continue};
                let fiscal = self.excessive_colonial_remittance(&node.unit, &subject.organization, day);
                let taking = seized.contains(&(id, parent.organization.as_str()));
                let costly = *prices.entry(center).or_insert_with(||
                    self.macro_economy.crisis_food_metrics(center).1 >= 15_000);
                if !fiscal && !taking && !costly {continue}
                let mood = agitated_in(id);
                let pressure = UNREST_STEP_BP * (u16::from(fiscal) + 2*u16::from(taking) + u16::from(costly) + u16::from(mood));
                let residents = residents_of(id);
                if residents == 0 {continue}
                let required = u64::try_from((u128::from(residents) * u128::from(pressure)).div_ceil(10_000_000)).unwrap_or(u64::MAX);
                let mut fed = 0u64;
                for &(_,unit,count) in by_district.get(&id).into_iter().flatten() {
                    if unit.government == parent.organization {
                        fed = fed.saturating_add(count);
                    }
                }
                next.insert(id, DistrictDuty {controller: parent.organization.clone(), required,
                    supplied: fed.min(required), colonial_unrest: Some(pressure)});
            }
        }
        let exposures = next.iter().filter_map(|(&d,r)|
            r.colonial_unrest.map(|bp| (d,bp/100))).collect();
        self.armies.occupation_duties = next;
        if self.armies.colonial_review_day == Some(day) {return Ok(())}
        self.armies.colonial_review_day = Some(day);
        self.settle_exposed_ethos(&exposures, SocialTraitAxis::Radicalization, 1);
        self.defend_dominions(day);
        if day % 7 == 0 && !self.armies.units.is_empty() {
            self.review_colonial_garrisons(day)?;
        }
        Ok(())
    }

    pub(super) fn available_for_garrison(&self, id: &str, army: &StrategicArmy, day: i64) -> bool {
        army.destination.is_none() && army.supply == ArmySupply::Connected
            && army.condition.arrears_centimes == 0 && army.condition.shortage_days == 0
            && army.ordnance.last_day == Some(day)
            && army.ordnance.rations.as_ref().is_some_and(|r| r.shortfall_milli() == 0)
            && self.army_supplied_by_home(army) && self.military_counter_public(army)
            && self.army_directive(id).posture == ArmyPosture::Attack
            && !self.armies.pending.iter().any(|pending| pending == id)
            && !self.player_commands_army(id) && self.can_order_army_march(&army.government, id)
            && self.active_policing(id).next().is_none()
            && !self.administration().concessions().any(|(_, lease)| lease.branch == army.organization)
    }

    /// A dependent administration can admit the protector's troops without
    /// transferring its territory, recruitment pool or stores to that power.
    pub(super) fn colonial_post_authorized(&self, owner: &str, district: AdminId) -> bool {
        let Some((subject, parent)) = self.imperial_district(district) else { return false };
        if parent.organization != owner
            || subject.status == super::super::organization_registration::GovernmentStatus::Dominion
            || !self.fiscal_affiliation(subject, parent).is_some_and(|a|
                a.obligations.protection && a.obligations.supplies
                    && a.can_direct(crate::org_core::SuperiorRight::Command))
            || !self.administration().get(district).is_some_and(|state|
                state.occupation == crate::administrative::Occupation::Unoccupied
                    && state.controlling_government_org_id.as_deref().is_some_and(|id|
                        id == owner || id == subject.organization))
        { return false; }
        [owner, subject.organization.as_str()].into_iter().all(|id|
            self.org_registry.reporting_row(id).is_some_and(|row|
                row.efficiency_bp() > 0 && self.organization_operating(id)
                    && (!self.org_registry.office_registered(row.id()) || self.org_registry.office_control(row.id()) > 0)))
    }

    fn review_colonial_garrisons(&mut self, day: i64) -> io::Result<()> {
        use std::cmp::Reverse;
        let mut needs = Vec::new();
        for (&district, duty) in &self.armies.occupation_duties {
            let Some(unrest) = duty.colonial_unrest else { continue };
            if duty.supplied >= duty.required { continue; }
            let owner = &duty.controller;
            if !self.colonial_post_authorized(owner, district)
                || self.imperial_district(district).is_some_and(|(subject, _)| self.player_directs(&subject.organization))
            { continue; }
            needs.push((Reverse(unrest), Reverse(duty.required - duty.supplied), district,
                owner.clone(), duty.required));
        }
        if needs.is_empty() { return Ok(()); }
        needs.sort_unstable();
        let mut funding = BTreeMap::new();
        for (_, _, _, owner, _) in &needs {
            funding.entry(owner.clone()).or_insert_with(|| {
                if self.player_directs(owner) || self.military_pay_overdue(owner) { return 0; }
                let Some(treasury) = self.ledger.default_account(owner) else { return 0 };
                let unpaid = i64::try_from(self.wages.unpaid_for(treasury.account_id)).unwrap_or(i64::MAX);
                self.discretionary_cash(owner).saturating_sub(unpaid)
            });
        }
        funding.retain(|_, balance| *balance > 0);
        if funding.is_empty() { return Ok(()); }
        let incoming: BTreeMap<_, _> = self.armies.troop_transits.values().filter_map(|row| {
            let (army, owner, district, members) = row.assignment()?;
            Some((army, (owner, district, members)))
        }).collect();
        let mut reserves = BTreeMap::<String, Vec<String>>::new();
        let mut stationed = BTreeMap::<AdminId, (u64, Vec<String>)>::new();
        let mut approaching = BTreeSet::new();
        for (id, army) in &self.armies.units {
            if !funding.contains_key(&army.government) || army.strength == 0
                || !self.home_commands_army(army) || self.army_unavailable_for_land(id) {
                continue;
            }
            if let Some(goal) = army.destination {
                if let Some(d) = self.land_march_point(goal)?.and_then(|p| self.administrative_opening.district_at(p)) {
                    approaching.insert((army.government.clone(), d));
                }
                continue;
            }
            let Some(d) = self.deployed_district(army) else { continue };
            if let Some(duty) = self.armies.occupation_duties.get(&d) {
                if duty.controller != army.government || duty.colonial_unrest.is_none() { continue; }
                // Pending arrivals reduce the demand for a new booking only.
                // They have not arrived or eaten here and cannot count as service.
                let (total, candidates) = stationed.entry(d).or_default();
                *total = total.saturating_add(army.strength);
                if let Some(&(owner, target, n)) = incoming.get(id.as_str()) {
                    if owner == army.government && target == d { *total = total.saturating_add(n); }
                } else if self.available_for_garrison(id, army, day) {
                    candidates.push(id.clone());
                }
            } else if d == army.district && !incoming.contains_key(id.as_str())
                && army.ordnance.ammunition_bp > 0 && self.available_for_garrison(id, army, day)
                && self.admits_reinforcements(&army.government, d)
                && self.validate_concession_entry(&army.government, army.point).is_ok()
            {
                // A deployed relief force cannot be bounced between districts.
                reserves.entry(army.government.clone()).or_default().push(id.clone());
            }
        }
        for (Reverse(unrest), _, district, owner, required) in needs {
            let Some(&cash) = funding.get(&owner) else { continue };
            if approaching.contains(&(owner.clone(), district)) { continue; }
            if let Some((present, candidates)) = stationed.get(&district) {
                let count = required.saturating_sub(*present).min(50);
                if count == 0 || candidates.is_empty() { continue; }
                let wages = crate::formal_work::Job::watch_centimes(count)? * 7;
                let budget = cash - wages;
                if budget < 0 { continue; }
                if self.reinforce_garrison(&owner, candidates, count, budget)? {
                    funding.remove(&owner);
                }
            } else if unrest >= 3 * UNREST_STEP_BP {
                let Some(units) = reserves.get(&owner) else { continue };
                if self.dispatch_colonial_relief(&owner, units, district)? {
                    funding.remove(&owner);
                }
            }
        }
        Ok(())
    }

    pub(super) fn reinforce_garrison(&mut self, owner: &str, candidates: &[String], count: u64, budget: i64)
        -> io::Result<bool>
    {
        for id in candidates {
            if let composition::Reinforcement::Accepted = self.try_reinforce_army(owner, id, count, budget)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Consider a week's normal land march at most. These checks place no
    /// personnel on the destination roll and spend no fuel, wages or food.
    fn dispatch_colonial_relief(&mut self, owner: &str, reserves: &[String], district: AdminId)
        -> io::Result<bool>
    {
        let sites = self.army_sites()?;
        let mut options = Vec::new();
        let radius = (7 * DAILY_MARCH_METRES) as f64;
        for cell in sites.district_keys(district) {
            let Some(center) = cell.interior_point() else { continue };
            if !strategic(cell) || !reserves.iter().any(|id|
                ground_distance_metres(self.armies.units[id].point, center) <= radius + cell.step_m())
            { continue; }
            let Some(point) = self.land_march_point(cell)? else { continue };
            if self.administrative_opening.district_at(point) != Some(district) { continue; }
            for id in reserves {
                let distance = ground_distance_metres(self.armies.units[id].point, point);
                if distance <= radius { options.push((distance as u64, id, cell)); }
            }
        }
        options.sort_unstable();
        let mut admits = BTreeMap::new();
        'candidate: for (_, id, cell) in options {
            let Some(end) = self.land_march_point(cell)? else { continue };
            let mut probe = self.armies.units[id].clone();
            loop {
                let (point, arrived) = march_leg(probe.point, end, MARCH_LEG_METRES as f64);
                let Some(d) = self.administrative_opening.district_at(point) else { continue 'candidate };
                if !*admits.entry(d).or_insert_with(|| self.admits_reinforcements(owner, d))
                    || self.validate_concession_entry(owner, point).is_err()
                    || !self.administrative_opening.land_segment(probe.point, point)?
                { continue 'candidate; }
                probe.point = point;
                if arrived { break; }
            }
            probe.cell = cell;
            if self.validate_army_march(owner, id, cell).is_err() || !sites.army_supplied(self, &probe) { continue; }
            self.order_army_march(owner, id, cell)?;
            self.govt_march(id);
            return Ok(true);
        }
        Ok(false)
    }

    // A change of military control alone cannot grant the occupier a
    // defensive mandate. Dependent administrations keep their own terms.
    pub(super) fn army_relief_authority(&self,d:AdminId)->Option<&str>{
        if let Some(owner)=self.dominion_protector(d){return Some(owner);}
        if self.imperial_district(d).is_some(){return None;}
        let state=self.administration().get(d)?;
        let owner=self.government_scaffold_for_polity(state.legal_polity_id.as_deref()?)?.organization.as_str();
        (self.diplomatic_actor(owner) && self.organization_operating(owner)
            && self.political_successor(owner).is_none()
            && state.controlling_government_org_id.as_deref().is_none_or(|other|other==owner || self.at_war(owner,other)))
            .then_some(owner)
    }

    // Home rule carries no peacetime garrison quota. A public enemy formation
    // actually on the ground can prompt a march, never a survey of hidden
    // orders, a declaration of war or an automatic overseas transfer.
    pub(super) fn defend_dominions(&mut self, day: i64) {
        let mut belligerents = BTreeMap::new();
        let mut threats = BTreeMap::new();
        for (id, enemy) in &self.armies.units {
            if enemy.strength == 0 || !*belligerents.entry(enemy.government.as_str())
                .or_insert_with(|| self.declared_opponent(&enemy.government).is_some())
                || self.army_unavailable_for_land(id) || !self.military_counter_public(enemy)
                || !self.home_commands_army(enemy) { continue; }
            let Some(d) = self.deployed_district(enemy) else { continue };
            let Some(owner) = self.army_relief_authority(d) else { continue };
            if self.at_war(owner, &enemy.government) && !self.player_directs(owner) {
                threats.entry((d, enemy.cell)).or_insert_with(|| (owner.to_owned(), enemy.point));
            }
        }
        let mut committed = BTreeSet::new();
        for ((_, target), (owner, point)) in threats {
            if committed.contains(&owner) { continue; }
            let mut available = Vec::new();
            let mut covered = false;
            for (id, army) in &self.armies.units {
                if army.government != owner || army.strength == 0 || self.army_unavailable_for_land(id)
                    || !self.home_commands_army(army) { continue; }
                let present = same_space(army.cell, target);
                if present && self.armies.engaged(id) {
                    covered = true;
                    break;
                }
                if army.supply != ArmySupply::Connected || !self.army_supplied_by_home(army)
                    || army.ordnance.last_day != Some(day) || army.ordnance.ammunition_bp == 0
                    || !army.ordnance.rations.as_ref().is_some_and(|r| r.shortfall_milli() == 0)
                { continue; }
                if present && army.destination.is_none() {
                    covered = true;
                    break;
                }
                if !self.can_order_army_march(&owner, id) { continue; }
                if let Some(goal) = army.destination {
                    if same_space(goal, target) && self.validate_army_march(&owner, id, goal).is_ok() {
                        covered = true;
                        break;
                    }
                    continue;
                }
                if self.armies.pending.contains(id) || self.player_commands_army(id)
                    || self.armies.directives.contains_key(id) || self.government_cabinet(&owner)
                        .is_some_and(|g|g.leader.as_ref()==Some(&self.player)) { continue; }
                available.push((ground_distance_metres(army.point, point) as u64, id.clone()));
            }
            if covered { continue; }
            available.sort_unstable();
            for (_, id) in available {
                // The domain checks land continuity and concession access
                // before setting a destination. No daily issue is repeated.
                if self.order_army_march(&owner, &id, target).is_ok() {
                    self.govt_march(&id);
                    self.call_armour_reserve(&id,day);
                    committed.insert(owner);
                    break;
                }
            }
        }
    }

    pub(super) fn occupation_service_shortfall(&self, district: AdminId) -> u16 {
        let Some(duty) = self.armies.occupation_duties.get(&district) else { return 0 };
        if let Some(pressure) = duty.colonial_unrest {
            if self.imperial_district(district).is_some_and(|(s,p)| p.organization == duty.controller
                && self.fiscal_affiliation(s, p).is_some_and(|a| a.obligations.protection)) {
                return pressure.saturating_add(u16::try_from(duty.required-duty.supplied).unwrap_or(u16::MAX)).min(10_000);
            }
            return 0;
        }
        let current = self.administration().get(district).is_some_and(|s| s.occupation == crate::administrative::Occupation::Occupied
            && s.controlling_government_org_id.as_ref() == Some(&duty.controller));
        if current { u16::try_from(duty.required.saturating_sub(duty.supplied)).unwrap_or(u16::MAX).min(10_000) } else { 0 }
    }

    pub(super) fn validate_occupation_ledger(&self) -> io::Result<()> {
        let bad = || invalid("invalid district occupation or custody ledger");
        if self.armies.colonial_review_day.is_some_and(|day| !(0..=self.clock.current_day()).contains(&day)) {
            return Err(bad());
        }
        for (district,duty) in &self.armies.occupation_duties {
            if self.administration().get(*district).is_none() || self.political_organization(&duty.controller).is_none()
                || duty.colonial_unrest.is_some_and(|p| !(1..=10_000).contains(&p)) || duty.required == 0 || duty.supplied > duty.required { return Err(bad()) }
        }
        for (id, army) in &self.armies.units {
            let mut total = 0u64;
            let mut named = false;
            for (key, camps) in &army.condition.camps {
                if camps.is_empty() { return Err(bad()) }
                for (&district, c) in camps {
                    let n = c.active.checked_add(c.wounded).filter(|n| *n != 0).ok_or_else(bad)?;
                    total = total.checked_add(n).ok_or_else(bad)?;
                    if self.administration().get(district).is_none() || c.holder == c.home || self.political_organization(&c.holder).is_none()
                        || self.political_organization(&c.home).is_none() || key != &pair_key(&c.home, &c.holder) { return Err(bad()) }
                    if let Some(origin) = c.named_origin {
                        if named || origin == DutyCondition::Captured || (origin == DutyCondition::Active && c.active == 0)
                            || (origin == DutyCondition::Wounded && c.wounded == 0)
                            || self.service.serving_in(id).and_then(|p|self.service.field_duty(p)).is_none_or(|d|d.condition != DutyCondition::Captured) { return Err(bad()) }
                        named = true;
                    }
                    if let Some((day,meal)) = &c.meal {
                        if !(0..=self.clock.current_day()).contains(day) || meal.payer != c.holder || meal.lots.len() > crate::formal_livelihood::STAPLES.len()
                            || !meal.valid_for_day(self,&meal_id(id,key,district),*day,MAX_AMOUNT) { return Err(bad()) }
                    }
                }
            }
            if total > army.condition.captured { return Err(bad()) }
        }
        Ok(())
    }
}
