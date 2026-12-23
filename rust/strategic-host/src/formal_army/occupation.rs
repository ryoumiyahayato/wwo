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
    required: u64,
    supplied: u64,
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
    pub(in crate::formal_bootstrap) fn repatriate_camps(&mut self, parties: &[String; 2]) -> io::Result<()> {
        for (home, holder) in [(&parties[0], &parties[1]), (&parties[1], &parties[0])] {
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
                let return_to_unit = &a.government == home && self.political_successor(home).is_none()
                    && self.military_organization(&a.organization).and_then(|o|o.parent()).is_some_and(|p|p.as_str() == home)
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
                    if let Some((person,_)) = &named { self.service.release_named(person); }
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
                }
            }
        }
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
    pub(super) fn settle_occupation_duties(&mut self) {
        let day = self.clock.current_day();
        let mut next = BTreeMap::new();
        let mut by_district = BTreeMap::<AdminId, Vec<(&StrategicArmy, u64)>>::new();
        for (id, unit) in &self.armies.units {
            if unit.strength == 0 || unit.destination.is_some() || self.army_unavailable_for_land(id)
                || self.armies.engaged(id) || self.armies.pending.contains(id) || unit.ordnance.last_day != Some(day) { continue }
            let Some(district) = self.deployed_district(unit) else { continue };
            let Some(ration) = &unit.ordnance.rations else { continue };
            let fed = u64::try_from(ration.issued_milli()).unwrap_or(0) / self.staple_weight_target().max(1) as u64;
            by_district.entry(district).or_default().push((unit, fed.saturating_sub(unit.condition.wounded).min(unit.strength)));
        }
        for (district, state) in self.administration().occupied_districts() {
            let Some(owner) = state.controlling_government_org_id.as_ref() else { continue };
            if self.active_opponent(owner).is_none() { continue }
            let residents = self.district_population_summary(district).map_or(0, |s| s.residents);
            if residents == 0 { continue }
            let agitated = self.district_ethos_profile(district).is_some_and(|p|
                SocialTraitAxis::Radicalization.above_upper_band(p.axis(SocialTraitAxis::Radicalization)));
            let local_culture = self.district_population_readout(district).dominant_culture;
            let mut supplied = 0u64;
            let mut local_liaison = false;
            let mut foreign_liaison = false;
            for &(unit, fed) in by_district.get(&district).into_iter().flatten() {
                if &unit.government != owner || fed == 0 { continue }
                supplied = supplied.saturating_add(fed);
                if let (Some(local), Some(home)) = (&local_culture, self.district_population_readout(unit.district).dominant_culture) {
                    if local == &home { local_liaison = true } else { foreign_liaison = true }
                }
            }
            // Different working communities require liaison staff, not a penalty
            // applied to an ethnic group. Unknown culture never counts as a mismatch.
            let required = residents.div_ceil(10_000) + u64::from(agitated || state.contested)
                + u64::from(foreign_liaison && !local_liaison);
            next.insert(district, DistrictDuty { controller: owner.clone(), required, supplied: supplied.min(required) });
        }
        self.armies.occupation_duties = next;
    }

    pub(super) fn occupation_service_shortfall(&self, district: AdminId) -> u16 {
        let Some(duty) = self.armies.occupation_duties.get(&district) else { return 0 };
        let current = self.administration().get(district).is_some_and(|s| s.occupation == crate::administrative::Occupation::Occupied
            && s.controlling_government_org_id.as_ref() == Some(&duty.controller));
        if current { u16::try_from(duty.required.saturating_sub(duty.supplied)).unwrap_or(u16::MAX).min(10_000) } else { 0 }
    }

    pub(super) fn validate_occupation_ledger(&self) -> io::Result<()> {
        let bad = || invalid("invalid district occupation or custody ledger");
        for (district,duty) in &self.armies.occupation_duties {
            if self.administration().get(*district).is_none() || self.political_organization(&duty.controller).is_none()
                || duty.required == 0 || duty.supplied > duty.required { return Err(bad()) }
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
