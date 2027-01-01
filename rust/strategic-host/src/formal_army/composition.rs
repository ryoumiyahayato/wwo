//! Formation shares are personnel, not vehicle counts. Balance coefficients are
//! explicit game assumptions for 1900–1925, not historical equipment statistics.
use super::*;
use crate::land_battle::LandCombatModifiers;
#[path = "bridging.rs"]
pub(super) mod bridging;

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
        self.resize_post();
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
        army.leave_post();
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
    #[serde(default, skip_serializing_if = "TroopTransit::not_recalled")]
    recalled: bool,
    #[serde(default, skip_serializing_if="Option::is_none")]
    bridge: Option<bridging::Crossing>,
}

impl TroopTransit {
    fn not_recalled(value: &bool) -> bool { !*value }

    pub(super) fn assignment(&self) -> Option<(&str, &str, AdminId, u64)> {
        (!self.recalled).then_some((&self.army, &self.owner, self.district, u64::from(self.members)))
    }

    fn target(reservation: u64) -> ServiceTarget {
        ServiceTarget::Strategic(format!("troop-transit:{reservation}"))
    }

    pub(super) fn target_booking(target: &str) -> Option<u64> {
        let suffix = target.strip_prefix("troop-transit:")?;
        let id = suffix.parse::<u64>().ok().filter(|n| *n > 0)?;
        (suffix == id.to_string()).then_some(id)
    }
}

pub(super) enum Reinforcement {
    Accepted,
    Declined(io::Error),
    Quoted(i64,i64,String,String,Option<String>),
}

impl InitialWorld {
    pub(super) fn admits_reinforcements(&self, owner: &str, district: AdminId) -> bool {
        let Some(state) = self.administration().get(district) else { return false };
        if state.contested || state.occupation != crate::administrative::Occupation::Unoccupied
            || self.supply_controller(district) != Some(owner) { return false; }
        if let Some((subject, _)) = self.imperial_district(district) {
            if subject.status != super::super::organization_registration::GovernmentStatus::Dominion {
                return self.colonial_post_authorized(owner, district);
            }
            if self.dominion_protector(district) != Some(owner) { return false; }
        }
        state.controlling_government_org_id.as_deref() == Some(owner)
    }

    fn reinforcement_authorized(&self, owner: &str, a: &StrategicArmy, deployed: AdminId) -> bool {
        a.government == owner && self.home_commands_army(a) && self.army_supplied_by_home(a)
            && !self.military_refuses_orders(a.organization.as_str())
            && self.political_successor(owner).is_none()
            && self.validate_concession_entry(owner, a.point).is_ok()
            && self.administration().get(a.district).is_some_and(|s|
                s.controlling_government_org_id.as_deref() == Some(owner))
            && self.registration_allows_recruitment(a.district)
            && self.district_owes_military_service(a.district, owner)
            && self.admits_reinforcements(owner, a.district)
            && (a.district == deployed || self.admits_reinforcements(owner, deployed))
    }

    /// The existing citizen roster and migration reservations remain authoritative.
    /// New untrained replacements dilute current cohesion rather than granting
    /// the full formation's expertise to a fresh intake.
    pub fn reinforce_army(&mut self, owner:&str, id:&str, members:u64) -> io::Result<()> {
        match self.try_reinforce_army(owner, id, members, i64::MAX)? {
            Reinforcement::Accepted => Ok(()),
            Reinforcement::Declined(error) => Err(error),
            Reinforcement::Quoted(..) => Err(invalid("增援尚未出票")),
        }
    }

    pub(in crate::formal_bootstrap) fn rail_muster_site(&self,owner:&str)->bool {
        if self.technology_known_by(owner,"railway_mobilization",self.clock.current_day()) {return false;}
        let net=self.transport.network();
        self.armies.units.iter().any(|(id,a)|{
            if a.government!=owner || a.strength==0 || a.destination.is_some()
                || !self.can_order_army_march(owner,id) || self.armies.troop_transits.values().any(|r|r.army==*id)
            {return false;}
            let Some(d)=self.deployed_district(a) else{return false};
            if d==a.district && self.field_trial_site(id,a).0 && a.condition.arrears_centimes==0
                && a.condition.payroll_posting_day().is_some_and(|t|(self.clock.current_day()-1..=self.clock.current_day()).contains(&t)){
                let Some(from)=self.reinforcement_station(owner,d,a.point) else{return false;};
                return net.segments().any(|e|{
                    if e.prototype_only || e.mode!=crate::transport::TransportMode::Rail
                        || !(e.from==from || e.bidirectional && e.to==from){return false;}
                    let to=if e.from==from{&e.to}else{&e.from};
                    self.administrative_opening.station_district(net,to).is_some_and(|target|
                        target!=d && self.reinforcement_authorized(owner,a,target))
                        && self.transport.rail_passenger_link(from,to)
                });
            }
            if d==a.district || !self.reinforcement_authorized(owner,a,d)
                || !self.army_volunteers(owner,a.district,&a.pool,1).is_ok_and(|(n,_)|n==1)
                || self.reinforce_issue(id,d,1).is_err() {return false;}
            let Some(from)=net.routing_node(&a.recruiting_place) else{return false};
            self.administrative_opening.station_district(net,from)==Some(a.district)
                && self.reinforcement_station(owner,d,a.point).is_some_and(|to|self.transport.rail_passenger_link(from,to))
        })
    }

    /// Only a refusal before enlistment or booking permits trying a different unit.
    pub(super) fn try_reinforce_army(&mut self, owner:&str, id:&str, members:u64,
        fare_limit: i64) -> io::Result<Reinforcement> {
        self.reinforcement_order(owner,id,members,fare_limit,false)
    }

    pub fn player_replacement_need(&self,id:&str)->Option<u64>{
        let unit=self.armies.units.get(id)?;
        let owner=&unit.government;
        if !self.player_commands_army(id) || !self.player_commands_government(owner)
            || !self.public_works_authorized(owner,Some(&self.player)) || !self.can_order_army_march(owner,id)
            || self.armies.troop_transits.values().any(|t|t.army==id) || self.military_pay_overdue(owner)
            || !self.reinforcement_authorized(owner,unit,self.deployed_district(unit)?)
        {return None;}
        self.paid_replacement_need(id)
    }

    pub fn player_replacement_quote(&mut self,id:&str)->io::Result<(u64,i64,i64,String,String,Option<String>)>{
        let n=self.player_replacement_need(id).ok_or_else(||invalid("无跨区增援缺额或授权"))?;
        let owner=self.armies.units[id].government.clone();
        let cash=self.ledger.default_account(&owner).ok_or_else(||invalid("缺国库账户"))?;
        let budget=(i128::from(self.discretionary_cash(&owner).min(cash.available))-i128::from(self.wages.unpaid_for(cash.account_id)))
            .max(0) as i64;
        match self.reinforcement_order(&owner,id,n,budget,true)? {
            Reinforcement::Quoted(fare,kit,from,to,edge)=>Ok((n,fare,kit,from,to,edge)),
            Reinforcement::Declined(e)=>Err(e),
            Reinforcement::Accepted=>Err(invalid("缺少增援报价")),
        }
    }

    pub fn confirm_player_replacements(&mut self,id:&str,quote:(u64,i64,i64,String,String,Option<String>))->io::Result<()>{
        if self.player_replacement_quote(id)?!=quote {return Err(invalid("缺额、票价、桥材或路线已变，请重新报价"));}
        let owner=self.armies.units[id].government.clone();
        let budget=quote.1.checked_add(quote.2).ok_or_else(||invalid("增援预算超限"))?;
        match self.try_reinforce_army(&owner,id,quote.0,budget)? {
            Reinforcement::Accepted=>Ok(()),
            Reinforcement::Declined(e)=>Err(e),
            Reinforcement::Quoted(..)=>Err(invalid("未完成增援")),
        }
    }

    fn reinforcement_order(&mut self,owner:&str,id:&str,members:u64,fare_limit:i64,preview:bool)->io::Result<Reinforcement>{
        use crate::transport::{operations::Traffic, ModeSet};
        use Reinforcement::{Accepted, Declined};
        let a = self.armies.units.get(id).ok_or_else(||invalid("unknown reinforcement target"))?;
        let Some(deployed) = self.deployed_district(a) else {
            return Ok(Declined(invalid("unknown reinforcement destination")));
        };
        if !self.can_order_army_march(owner,id) || a.destination.is_some() || members == 0
            || !self.reinforcement_authorized(owner, a, deployed)
            || self.armies.troop_transits.values().any(|row| row.army == id) {
            return Ok(Declined(invalid("reinforcement needs controlled recruiting and receiving districts")));
        }
        a.strength.checked_add(members).ok_or_else(||invalid("reinforcement overflow"))?;
        let issue = match self.reinforce_issue(id, deployed, members) {
            Ok(stock) => stock,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => return Ok(Declined(e)),
            Err(e) => return Err(e),
        };
        let pool = a.pool.clone();
        let (eligible, assignments) = self.army_volunteers(owner, a.district, &pool, members)?;
        if eligible != members { return Ok(Declined(invalid("reinforcement exceeds available adult residents"))); }
        let origin = self.transport.network().routing_node(&a.recruiting_place);
        let at_recruiting_place = deployed == a.district
            && self.place_coordinates(&a.recruiting_place) == Some(a.point);
        let terminal = if at_recruiting_place { origin }
            else { self.reinforcement_station(owner, deployed, a.point) };
        if at_recruiting_place || deployed == a.district && origin.is_some() && origin == terminal {
            if preview {return Ok(Declined(invalid("本地补员无需跨区购票")));}
            let target = ServiceTarget::Strategic(id.into());
            for (cohort,take,reserved) in assignments {
                self.service.enlist_cohort(&self.population, &pool, &cohort, target.clone(),take,reserved,true)?;
            }
            if let Some(issue)=issue {self.issue_muster_stock(owner,deployed,id,issue);}
            self.join_reinforcements(id, members)?;
            return Ok(Accepted);
        }

        let seats = u32::try_from(members).map_err(|_| invalid("too many passengers in one reinforcement batch"))?;
        let Some(from) = origin.map(str::to_owned) else {
            return Ok(Declined(invalid("recruiting place has no passenger station")));
        };
        let Some(to) = terminal.map(str::to_owned) else {
            return Ok(Declined(invalid("receiving district has no passenger station")));
        };
        if from == to || self.administrative_opening.station_district(self.transport.network(), &from) != Some(a.district) {
            return Ok(Declined(invalid("cross-district reinforcement requires a physical journey")));
        }
        let now=self.clock.snapshot().total_minutes;
        let mobilized=self.technology_known_by(owner,"railway_mobilization",self.clock.current_day());
        let available=self.ledger.default_account(owner).map_or(0,|a|a.available).min(fare_limit);
        let mut choice=self.transport.quote_service(&from,&to,ModeSet::ALL,seats,now,Traffic::Passenger);
        if choice.as_ref().is_err_and(|e|e.kind()!=io::ErrorKind::InvalidInput) {return Err(choice.err().unwrap());}
        if mobilized {
            // Ask for a through rail service separately. If its first slot
            // is occupied, muster for that booked train instead of queueing
            // at the station from now. The actual fare comes from the carrier.
            let rail=ModeSet::only(crate::transport::TransportMode::Rail);
            let mut depart=now;
            for _ in 0..2 {
                let candidate=match self.transport.quote_service(&from,&to,rail,seats,depart,Traffic::Passenger) {
                    Ok(plan)=>plan,
                    Err(e) if e.kind()==io::ErrorKind::InvalidInput=>break,
                    Err(e)=>return Err(e),
                };
                let slot=candidate.first_departure_minute();
                let cost=candidate.fare_centimes();
                if cost>0 && cost<=available && choice.as_ref().map_or(true,|old|
                    old.fare_centimes()<=0 || old.fare_centimes()>available ||
                    (candidate.arrival_minute(),cost)<(old.arrival_minute(),old.fare_centimes())) {
                    choice=Ok(candidate);
                }
                if slot<=depart {break;}
                depart=slot;
            }
        }
        let (reservation,bridge)=match choice {
        Err(e)=>{
            if e.kind()!=io::ErrorKind::InvalidInput {return Err(e);}
            match self.book_bridge_batch(owner,id,&from,&to,seats,fare_limit,&pool,&assignments,preview)? {
                None=>return Ok(Declined(e)),
                Some(bridging::Pass::Quoted(fare,kit,edge))=>return Ok(Reinforcement::Quoted(fare,kit,from,to,Some(edge))),
                Some(bridging::Pass::Booked(booking,pass))=>(booking,Some(pass)),
            }
        }
        Ok(plan)=>{
        let fare = plan.fare_centimes();
        if fare <= 0 || fare > fare_limit || self.ledger.default_account(owner).is_none_or(|row| row.available < fare) {
            return Ok(Declined(invalid("insufficient treasury cash to buy reinforcement tickets")));
        }

        if preview {return Ok(Reinforcement::Quoted(fare,0,from,to,None));}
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
        (reservation,None)
        }
        };
        // Hold the kit with the actual receiving unit. If the passengers
        // cannot join it the kit stays there, still available to a later intake.
        if let Some(issue)=issue {self.issue_muster_stock(owner,deployed,id,issue);}
        self.armies.troop_transits.insert(reservation, TroopTransit {
            army: id.into(), owner: owner.into(), pool, from, to, district: deployed, members: seats, recalled: false, bridge,
        });
        self.administrative_market_book = None;
        Ok(Accepted)
    }

    fn join_reinforcements(&mut self, id: &str, members: u64) -> io::Result<()> {
        let army = self.armies.units.get_mut(id).ok_or_else(|| invalid("missing reinforcement target"))?;
        let combined = army.strength.checked_add(members).ok_or_else(|| invalid("reinforcement overflow"))?;
        let cohesion = (u128::from(army.condition.organization_bp) * u128::from(army.strength)
            / u128::from(combined)) as u16;
        let mut roster = army.effective_composition();
        roster.infantry += members;
        army.leave_post();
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
        // On a final leg a stop request still produces an arrival. Keep the
        // recall until the manifest is closed, even if authority returns.
        let revoked: Vec<_> = self.armies.troop_transits.iter().filter_map(|(&id, row)| {
            (!row.recalled && !self.armies.units.get(&row.army).is_some_and(|a|
                a.pool == row.pool && self.reinforcement_authorized(&row.owner, a, row.district)
                    && self.visit_joint_muster(&row.owner, a.district, &row.pool, |_| {}).is_some()))
                .then_some(id)
        }).collect();
        for id in revoked {
            self.transport.stop(id)?;
            self.armies.troop_transits.get_mut(&id).unwrap().recalled = true;
        }
        let finished: Vec<_> = self.armies.troop_transits.iter().filter_map(|(&id, row)| {
            let arrived = self.transport.completed(id) == Some(row.to.as_str());
            (arrived || self.transport.held(id).is_some()).then(|| (id, row.clone(), arrived && !row.recalled))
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
                && a.destination.is_none()
                && !self.armies.engaged(&row.army) && !self.army_unavailable_for_land(&row.army)
                && a.strength.checked_add(u64::from(row.members)).is_some()
                && self.deployed_district(a) == Some(row.district));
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
        if self.transport.temporary_parties().any(|id|self.armies.troop_transits.get(&id).is_none_or(|r|r.bridge.is_none())){
            return Err(bad());
        }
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
                || row.recalled && !self.transport.moving(booking)
                || self.transport.held(booking).is_some() || self.transport.completed(booking).is_some()
                || !route_valid || !self.valid_bridge_batch(booking,row)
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
