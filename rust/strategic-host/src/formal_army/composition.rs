//! Formation shares are personnel, not vehicle counts. Balance coefficients are
//! explicit game assumptions for 1900–1925, not historical equipment statistics.
use super::*;
use crate::land_battle::LandCombatModifiers;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArmyComposition {
    pub infantry: u64,
    pub cavalry: u64,
    pub artillery: u64,
    pub armor: u64,
}
impl ArmyComposition {
    pub fn total(self) -> Option<u64> {
        self.infantry.checked_add(self.cavalry)?.checked_add(self.artillery)?.checked_add(self.armor)
    }
    pub fn infantry(strength: u64) -> Self { Self { infantry: strength, ..Self::default() } }
    // Largest-remainder apportionment preserves the authoritative living strength.
    pub(super) fn resized(self, strength: u64) -> Self {
        let total = self.total().unwrap_or(0);
        if total == 0 { return Self::infantry(strength); }
        let counts = [self.infantry, self.cavalry, self.artillery, self.armor];
        let mut result = counts.map(|n| (u128::from(n) * u128::from(strength) / u128::from(total)) as u64);
        let mut order = [0, 1, 2, 3];
        order.sort_by_key(|&i| (std::cmp::Reverse(u128::from(counts[i]) * u128::from(strength) % u128::from(total)), i));
        let rest = strength - result.iter().sum::<u64>();
        for i in order.into_iter().take(rest as usize) { result[i] += 1; }
        Self { infantry: result[0], cavalry: result[1], artillery: result[2], armor: result[3] }
    }
    fn share(self, n: u64) -> u64 { (u128::from(n) * 10_000 / u128::from(self.total().unwrap_or(0).max(1))) as u64 }
    pub(crate) fn modifiers(self, rail: bool) -> LandCombatModifiers {
        LandCombatModifiers { cavalry: self.share(self.cavalry), artillery: self.share(self.artillery),
            armor: self.share(self.armor), rail, ..Default::default() }
    }
}
impl StrategicArmy {
    pub fn effective_composition(&self) -> ArmyComposition {
        self.composition.unwrap_or_else(|| ArmyComposition::infantry(self.strength))
    }
    /// The tactical roster has no branch assignment for individual members
    /// of mixed units. Only a complete, homogeneous roster proves the identity.
    pub(super) fn exclusively_artillery(&self) -> bool {
        self.strength != 0 && self.composition.is_some_and(|c| {
            c.total() == Some(self.strength) && c.artillery == self.strength
        })
    }

    /// Read eligibility at deployment, not on impact: the formation or its
    /// daily issue can change before an already reported event settles.
    pub(super) fn deploys_artillery(&self, day: i64) -> bool {
        self.exclusively_artillery()
            && self.ordnance.last_day == Some(day)
            && self.ordnance.ammunition_bp > 0
            && self.ordnance.field_stores_milli.get("ammunition").is_some_and(|n| *n > 0)
            && self.equipment_coverage() == 10_000
    }

    pub(super) fn resize_composition(&mut self) {
        if let Some(c) = self.composition { self.composition = Some(c.resized(self.strength)); }
    }
    pub(crate) fn formation_modifiers(&self) -> LandCombatModifiers {
        let mut result = self.effective_composition().modifiers(self.ordnance.rail_supported);
        result.readiness = self.combat_readiness_bp();
        result.mobility_readiness = 10_000 - (result.armor + result.artillery)
            * (10_000 - u64::from(self.ordnance.maintenance_bp)) / 10_000 * 3 / 4;
        result
    }
}
impl InitialWorld {
    pub fn armor_available(&self, owner: &str) -> bool {
        self.clock.current_date().year >= 1916 && ["ironworks", "machine_tools", "internal_combustion"]
            .into_iter().all(|id| self.technology_unlocked(owner, id) == Some(true))
    }
    pub fn army_specialist_limit(&self, id: &str) -> Option<u64> {
        let army = self.armies.units.get(id)?;
        let skills = self.population.service_skills(&army.pool,self.clock)?;
        let already = self.armies.units.iter()
            .filter(|(other,a)| other.as_str() != id && a.pool == army.pool)
            .map(|(_,a)| {let c=a.effective_composition(); c.artillery.saturating_add(c.armor)})
            .fold(0u64,u64::saturating_add);
        Some(skills.maximum(army.strength,already))
    }

    /// Reorganize existing personnel. Equipment must still be bought with treasury cash.
    pub fn set_army_composition(&mut self, owner: &str, id: &str, composition: ArmyComposition) -> io::Result<()> {
        let army = self.armies.units.get(id).filter(|a| a.government == owner && self.home_commands_army(a))
            .ok_or_else(|| invalid("organization does not command this army"))?;
        if self.political_successor(owner).is_some() || self.armies.engaged(id) || self.army_unavailable_for_land(id)
            || composition.total() != Some(army.strength) || composition.armor > 0 && !self.armor_available(owner) {
            return Err(invalid("invalid composition, active battle or locked armor technology"));
        }
        if composition.artillery.saturating_add(composition.armor) > self.army_specialist_limit(id).unwrap_or(0) {
            return Err(invalid("deployment exceeds the recruiting pool's literacy or skilled workforce"));
        }
        let army = self.armies.units.get_mut(id).unwrap();
        army.composition = Some(composition);
        army.ordnance.ammunition_bp = 0;
        army.ordnance.maintenance_bp = 0;
        army.ordnance.equipment_bp = army.equipment_coverage();
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TroopTransit {
    army: String,
    owner: String,
    pool: String,
    from: String,
    to: String,
    district: AdminId,
    members: u32,
}

impl TroopTransit {
    fn target(reservation: u64) -> ServiceTarget {
        ServiceTarget::Strategic(format!("troop-transit:{reservation}"))
    }

    pub(super) fn target_booking(target: &str) -> Option<u64> {
        let suffix = target.strip_prefix("troop-transit:")?;
        let id = suffix.parse::<u64>().ok().filter(|n| *n > 0)?;
        (suffix == id.to_string()).then_some(id)
    }
}

impl InitialWorld {
    /// The existing citizen roster and migration reservations remain authoritative.
    /// New untrained replacements dilute current cohesion rather than granting
    /// the full formation's expertise to a fresh intake.
    pub fn reinforce_army(&mut self, owner:&str, id:&str, members:u64) -> io::Result<()> {
        use crate::transport::{operations::Traffic, ModeSet};
        let a = self.armies.units.get(id).ok_or_else(||invalid("unknown reinforcement target"))?;
        let deployed = self.deployed_district(a).ok_or_else(|| invalid("unknown reinforcement destination"))?;
        let controlled = |district| self.administration().get(district).is_some_and(|state|
            !state.contested && state.controlling_government_org_id.as_deref() == Some(owner)
                && state.occupation == crate::administrative::Occupation::Unoccupied);
        if !self.can_order_army_march(owner,id) || a.destination.is_some() || members == 0
            || !controlled(a.district) || !controlled(deployed) || !self.district_owes_military_service(a.district, owner)
            || self.armies.troop_transits.values().any(|row| row.army == id) {
            return Err(invalid("reinforcement needs controlled recruiting and receiving districts"));
        }
        a.strength.checked_add(members).ok_or_else(||invalid("reinforcement overflow"))?;
        let issue=self.reinforce_issue(id,deployed,members)?;
        let pool = a.pool.clone();
        let response = u128::from(self.recruitment_response_bp(owner, a.district));
        let mut needed = members;
        let mut assignments = vec![];
        for (cohort,definition,n) in self.population.cohorts_in(&a.pool) {
            if !definition.age_bounds(self.clock).is_some_and(|(min,max)| min >= 18 && max <= 64) { continue; }
            let reserved = self.migration_reserved_cohort(&a.pool,Some(cohort));
            let free = self.service.civilian_available(&self.population,&a.pool,cohort,n,reserved)?;
            let response = (u128::from(n) * response / 10_000) as u64;
            let take = needed.min(free).min(response.saturating_sub(n-free));
            if take > 0 { assignments.push((cohort.clone(),take,reserved)); needed -= take; }
            if needed == 0 { break; }
        }
        if needed != 0 { return Err(invalid("reinforcement exceeds available adult residents")); }
        let origin = self.transport.network().routing_node(&a.recruiting_place);
        let at_recruiting_place = deployed == a.district
            && self.place_coordinates(&a.recruiting_place) == Some(a.point);
        let terminal = if at_recruiting_place { origin }
            else { self.controlled_logistics_station(owner, deployed, a.point) };
        if at_recruiting_place || deployed == a.district && origin.is_some() && origin == terminal {
            let target = ServiceTarget::Strategic(id.into());
            for (cohort,take,reserved) in assignments {
                self.service.enlist_cohort(&self.population, &pool, &cohort, target.clone(),take,reserved,true)?;
            }
            if let Some(issue)=issue {self.issue_muster_stock(owner,deployed,id,issue);}
            return self.join_reinforcements(id, members);
        }

        let seats = u32::try_from(members).map_err(|_| invalid("too many passengers in one reinforcement batch"))?;
        let from = origin.ok_or_else(|| invalid("recruiting place has no passenger station"))?.to_owned();
        let to = terminal.ok_or_else(|| invalid("receiving district has no passenger station"))?.to_owned();
        if from == to || self.administrative_opening.station_district(self.transport.network(), &from) != Some(a.district) {
            return Err(invalid("cross-district reinforcement requires a physical journey"));
        }
        let plan = self.transport.quote_service(&from, &to, ModeSet::ALL, seats,
            self.clock.snapshot().total_minutes, Traffic::Passenger)?;
        let fare = plan.fare_centimes();
        if fare <= 0 || self.ledger.default_account(owner).is_none_or(|row| row.available < fare) {
            return Err(invalid("insufficient treasury cash to buy reinforcement tickets"));
        }

        let reservation = self.transport.reserve(plan)?;
        // A temporary strategic service target makes these cohorts unavailable
        // to civilian migration, labour and another recruitment during the trip.
        let target = TroopTransit::target(reservation);
        let mut enlisted = 0;
        let result = (|| {
            for (cohort, take, reserved) in &assignments {
                self.service.enlist_cohort(&self.population, &pool, cohort, target.clone(), *take, *reserved, true)?;
                enlisted += 1;
            }
            self.pay_passage(owner, fare, reservation)
        })();
        if let Err(err) = result {
            for (cohort, take, _) in &assignments[..enlisted] {
                self.service.release_cohort(&pool, cohort, &target, *take)?;
            }
            self.transport.finish(reservation);
            return Err(err);
        }
        // Hold the kit with the actual receiving unit. If the passengers
        // cannot join it the kit stays there, still available to a later intake.
        if let Some(issue)=issue {self.issue_muster_stock(owner,deployed,id,issue);}
        self.armies.troop_transits.insert(reservation, TroopTransit {
            army: id.into(), owner: owner.into(), pool, from, to, district: deployed, members: seats,
        });
        self.administrative_market_book = None;
        Ok(())
    }

    fn join_reinforcements(&mut self, id: &str, members: u64) -> io::Result<()> {
        let army = self.armies.units.get_mut(id).ok_or_else(|| invalid("missing reinforcement target"))?;
        let combined = army.strength.checked_add(members).ok_or_else(|| invalid("reinforcement overflow"))?;
        let cohesion = (u128::from(army.condition.organization_bp) * u128::from(army.strength)
            / u128::from(combined)) as u16;
        let mut roster = army.effective_composition();
        roster.infantry += members;
        army.strength = combined;
        army.composition = Some(roster);
        army.condition.organization_bp = cohesion;
        army.ordnance.equipment_bp = army.equipment_coverage();
        if army.condition.conscripted { self.register_draft_pressure(id,members); }
        self.administrative_market_book = None;
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn troop_reservation_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.armies.troop_transits.keys().copied()
    }

    pub(in crate::formal_bootstrap) fn settle_troop_transits(&mut self) -> io::Result<()> {
        let finished: Vec<_> = self.armies.troop_transits.iter().filter_map(|(&id, row)| {
            let arrived = self.transport.completed(id) == Some(row.to.as_str());
            (arrived || self.transport.held(id).is_some()).then_some((id, row.clone(), arrived))
        }).collect();
        for (booking, row, arrived) in finished {
            let target = TroopTransit::target(booking);
            let assignments: Vec<_> = self.service.assigned_cohorts(&row.pool, &target)
                .map(|(cohort, n)| (cohort.clone(), n)).collect();
            if assignments.iter().map(|(_,n)| *n).sum::<u64>() != u64::from(row.members) {
                return Err(invalid("reinforcement passenger roster does not match booked seats"));
            }
            let joins = arrived && self.armies.units.get(&row.army).is_some_and(|a| a.strength > 0
                && self.formation_stock_ready(&row.army,u64::from(row.members))
                && a.government == row.owner && a.pool == row.pool && a.destination.is_none()
                && self.military_organization(&a.organization).and_then(|o| o.commanded_by())
                    .is_some_and(|p| p.as_str() == row.owner)
                && !self.armies.engaged(&row.army) && !self.army_unavailable_for_land(&row.army)
                && a.strength.checked_add(u64::from(row.members)).is_some()
                && self.deployed_district(a) == Some(row.district)
                && self.administration().get(row.district).is_some_and(|state| !state.contested
                    && state.occupation == crate::administrative::Occupation::Unoccupied
                    && state.controlling_government_org_id.as_deref() == Some(row.owner.as_str())));
            let refund = self.transport.unused_fare(booking).unwrap_or(0);
            self.refund_passage(&row.owner, refund, booking)?;
            let receiver = ServiceTarget::Strategic(row.army.clone());
            for (cohort, n) in assignments {
                let committed = self.migration_reserved_cohort(&row.pool, Some(&cohort));
                self.service.release_cohort(&row.pool, &cohort, &target, n)?;
                if joins {
                    // Same population pool and cohort: only the roster target
                    // changes. A cancelled movement does not create residents.
                    self.service.enlist_cohort(&self.population, &row.pool, &cohort,
                        receiver.clone(), n, committed, true)?;
                }
            }
            if joins { self.join_reinforcements(&row.army, u64::from(row.members))?; }
            self.transport.finish(booking);
            self.armies.troop_transits.remove(&booking);
            self.administrative_market_book = None;
        }
        Ok(())
    }

    pub(super) fn validate_troop_transits(&self) -> io::Result<()> {
        use crate::{formal_ledger::TRANSPORT_ACCOUNT, transport::operations::Traffic};
        let bad = || invalid("invalid saved reinforcement passage or cohort roster");
        let mut counts = BTreeMap::<u64, u64>::new();
        for (pool, target, n) in self.service.strategic_assignments() {
            let ServiceTarget::Strategic(target) = target else { continue; };
            let Some(booking) = TroopTransit::target_booking(target) else { continue; };
            if self.armies.troop_transits.get(&booking).is_none_or(|row| row.pool != pool) {
                return Err(bad());
            }
            let count = counts.entry(booking).or_default();
            *count = count.checked_add(n).ok_or_else(bad)?;
        }
        let mut receivers = BTreeSet::new();
        for (&booking, row) in &self.armies.troop_transits {
            let network = self.transport.network();
            let route_valid = self.transport.plan(booking).zip(self.ledger.default_account(&row.owner))
                .is_some_and(|(plan, payer)| plan.route().from == row.from && plan.route().to == row.to
                    && plan.load_units() == row.members && row.from != row.to && plan.fare_centimes() > 0
                    && self.ledger.has_payment(&format!("transport:fare:{booking}"),
                        payer.account_id, TRANSPORT_ACCOUNT, plan.fare_centimes(), "transport_fare",
                        &format!("transport:{booking}")));
            if row.members == 0 || counts.get(&booking).copied() != Some(u64::from(row.members))
                || !receivers.insert(row.army.as_str())
                || self.armies.units.get(&row.army).is_none_or(|army| army.pool != row.pool
                    || network.routing_node(&army.recruiting_place) != Some(row.from.as_str()))
                || self.administrative_opening.station_district(network, &row.to) != Some(row.district)
                || self.transport.traffic(booking) != Some(Traffic::Passenger)
                || self.transport.held(booking).is_some() || self.transport.completed(booking).is_some()
                || !route_valid
            { return Err(bad()); }
        }
        if self.named_people().any(|person| matches!(self.service.named_target(person),
            Some(ServiceTarget::Strategic(id)) if TroopTransit::target_booking(id).is_some())) {
            return Err(bad());
        }
        Ok(())
    }

    pub fn conscript_army(&mut self, id:&str, owner:&str, place:&str, members:u64, size_km:u8) -> io::Result<()> {
        self.recruit_army(id,owner,place,members,size_km)?;
        self.armies.units.get_mut(id).unwrap().condition.conscripted = true;
        self.register_draft_pressure(id,members);
        Ok(())
    }

    fn register_draft_pressure(&mut self, id:&str, members:u64) {
        let a = &self.armies.units[id];
        let district = a.district;
        let residents = self.population.resident_pool(&a.pool).unwrap_or(0).max(1);
        let burden = (u128::from(members)*10_000).div_ceil(u128::from(residents)).min(10_000) as u16;
        let effects = self.armies.war.districts.entry(district).or_default();
        effects.draft_pressure_bp = effects.draft_pressure_bp.saturating_add(burden).min(10_000);
        let parent = self.org_registry.get(&a.organization).ok()
            .and_then(|org|org.parent()).cloned();
        if let Some(parent) = parent {
            if let Ok(org) = self.org_registry.get(&parent) {
                if let Some(residents) = org.resident_faction() {
                    let pressure = (u16::from(residents.discontent.get()) + burden.div_ceil(100)).min(100) as u8;
                    self.org_registry.set_discontent(&parent,0,
                        crate::org_core::Percent::new(pressure).expect("bounded resident discontent"))
                        .expect("live military parent has a resident faction");
                }
            }
        }
        self.refresh_administrative_markets();
    }
}
