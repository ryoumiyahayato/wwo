//! Strategic service and command. Personnel, contracts, claims and money stay in
//! their owning domains. No named person is added to the statistical cohorts.
use super::*;
use crate::{
    formal_bootstrap::character_actions::{LeverageDossier, LeverageSource, LEVERAGE_LIFETIME},
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_negotiation::{BreachLeverage, NegotiationVerdict},
    formal_service::{DutyCondition, FieldDuty},
    org_core::{Alignment, DemandKind, Leader, Outcome, Percent, Side},
    org_core::{Holdings, Kind, Org},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum ArmyPosture {
    #[default]
    Attack,
    Defend,
    Guerrilla,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum SupplyPriority {
    Low,
    #[default]
    Normal,
    High,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArmyDirective {
    pub posture: ArmyPosture,
    pub priority: SupplyPriority,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ArmyMandate {
    March(MilitaryCell),
    Appoint,
}

#[derive(Clone, Copy, Debug)]
pub struct ArmyBargain {
    pub deal: u64,
    pub mandate: ArmyMandate,
    pub cash: i64,
    pub endorse: bool,
    pub use_arrears: bool,
}

/// One roster event backs one personal dossier, never a second offence or a
/// fabricated investigation. Pre-dossier records lack a contemporaneous grant.
#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Desertion {
    pub owner: String,
    pub person: String,
    pub from: String,
    pub to: String,
    pub collected_minute: i64,
    pub expires_minute: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grant: Option<DesertionGrant>,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DesertionGrant {
    id: u64,
    government: String,
    // Save the actual named principal, not just a vacant or rotating title.
    signer: DesertionSigner,
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "role", rename_all = "snake_case", deny_unknown_fields)]
enum DesertionSigner {
    Executive { person: String },
    Cabinet { leader: String, office_history: usize },
}

impl Desertion {
    fn dossier(&self, grant: &DesertionGrant) -> LeverageDossier {
        LeverageDossier {
            id: grant.id,
            owner: self.owner.clone(),
            government: grant.government.clone(),
            source: LeverageSource::ArmyDesertion {
                person: self.person.clone(),
                from: self.from.clone(),
                to: self.to.clone(),
            },
            collected_minute: self.collected_minute,
            expires_minute: self.expires_minute,
            used: None,
        }
    }
}

pub(super) fn available(army: &StrategicArmy, state: DutyCondition) -> u64 {
    match state {
        DutyCondition::Active => army.strength,
        DutyCondition::Wounded => army.condition.wounded,
        DutyCondition::Captured => army.condition.captured,
    }
}

impl InitialWorld {
    pub fn army_directive(&self, id: &str) -> ArmyDirective {
        self.armies.directives.get(id).copied().unwrap_or_default()
    }

    pub fn player_field_duty(&self) -> Option<&FieldDuty> {
        self.service.field_duty(&self.player)
    }

    /// Read through the roster each time, including while between stations.
    pub fn soldier_point(&self, person: &str) -> Option<[f64; 2]> {
        let ServiceTarget::Strategic(id) = self.service.named_target(person)? else {
            return None;
        };
        self.service.field_duty(person)?;
        Some(self.armies.units.get(id)?.point)
    }

    fn player_in_ranks(&self, id: &str) -> bool {
        self.service.serving_in(id) == Some(self.player.as_str())
            && self
                .player_field_duty()
                .is_some_and(|d| d.condition == DutyCondition::Active)
            && self.player_alive()
    }

    pub fn player_commands_army(&self, id: &str) -> bool {
        let Some(army) = self.armies.units.get(id) else {
            return false;
        };
        let Some(org) = self.military_organization(&army.organization) else {
            return false;
        };
        self.personal_signature_available(&self.player)
            && army.strength > 0
            && (matches!(org.executive(), Some(Leader::Player))
                && self.org_registry.office_held_by(&army.organization, &self.player)
                && self.org_registry.office_control(&army.organization) > 0
                && self.player_in_ranks(id)
                && self.player_field_duty().is_some_and(|d| d.commanding)
                || org.commanded_by().is_some_and(|p| {
                    p.as_str() == army.government && self.player_commands_government(&army.government)
                }))
    }

    pub fn military_counter_public(&self, unit: &StrategicArmy) -> bool {
        self.military_organization(&unit.organization).is_some_and(|row| {
            match self.armies.field_visibility.get(unit.organization.as_str()) {
                Some(FieldVisibility::Concealed) => false,
                Some(FieldVisibility::Announced) => true,
                None => row.charter().openness.get() >= 50,
            }
        })
    }

    pub fn announce_army_uprising(&mut self, army: &str) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let unit = self.armies.units.get(army)
            .filter(|a| a.strength > 0 && self.player_commands_army(army))
            .ok_or_else(|| invalid("only a serving military commander can announce an uprising"))?;
        if self.military_counter_public(unit) { return Ok(()); }
        let district = self.deployed_district(unit);
        self.armies.field_visibility.insert(army.into(), FieldVisibility::Announced);
        if let Some(district) = district {
            self.report_colonial_rising(district, army);
        }
        Ok(())
    }

    pub fn issue_player_directive(&mut self, id: &str, order: ArmyDirective) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.player_commands_army(id)
            || self.armies.engaged(id)
            || self.army_unavailable_for_land(id)
        {
            return Err(invalid("commander or unit unavailable"));
        }
        let previous = self.army_directive(id);
        self.supersede_dispatch(id);
        if order.posture != previous.posture {
            self.armies.units.get_mut(id).unwrap().leave_post();
            if order.posture == ArmyPosture::Guerrilla {
                self.armies.field_visibility.insert(id.into(), FieldVisibility::Concealed);
            } else if previous.posture == ArmyPosture::Guerrilla {
                self.armies.field_visibility.remove(id);
            }
        }
        if order.posture == ArmyPosture::Defend {
            self.armies.units.get_mut(id).unwrap().destination = None;
        }
        self.armies.directives.insert(id.to_owned(), order);
        Ok(())
    }

    /// Access to a public recruiting desk does not grant the right to
    /// inspect a unit's stocks, to issue orders, or to browse hidden units.
    pub fn army_at_player_station(&self, id: &str) -> bool {
        let Some(army) = self.armies.units.get(id) else { return false };
        self.player_service().is_none()
            && self.military_counter_public(army)
            && army.strength > 0
            && army.destination.is_none()
            && self.player_current_place()
                .and_then(|place| self.place_coordinates(place))
                .and_then(|point| self.world_military_cell_at(point, 5))
                .is_some_and(|cell| self.world_military_cell_at(army.point, 5) == Some(cell))
    }

    /// Only the player's serving unit may reveal the employer's non-ruling
    /// factions. A different demand cannot be replaced by a new power claim.
    pub fn army_power_claims(&self, id: &str) -> Vec<(usize, Option<crate::org_core::Demand>)> {
        if !self.player_in_ranks(id) || self.player_commands_army(id) {
            return Vec::new();
        }
        let Some(parent) = self.armies.units.get(id)
            .and_then(|army| self.military_organization(&army.organization))
            .and_then(|unit| unit.parent())
            .and_then(|home| self.org_registry.live(home).ok())
        else { return Vec::new() };
        (0..parent.factions().len())
            .filter(|&slot| slot != parent.ruling_faction())
            .map(|slot| (slot, parent.demand(slot))).collect()
    }

    pub fn check_player_enlistment(&self, id: &str) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let army = self
            .armies
            .units
            .get(id)
            .ok_or_else(|| invalid("unknown service unit"))?;
        if !self.player_alive()
            || !(18..=64).contains(&self.person_age_years(&self.player)?)
            || !self.character.work_eligible.contains(&self.player)
            || self.has_committed_player_day()
            || self.work.booking(&self.player).is_some()
            || self.commute_base().is_some()
            || self.character_action_busy(&self.player)
            || !self.army_at_player_station(id)
            || self.service.serving_in(id).is_some()
            || self.armies.engaged(id)
            || self.army_unavailable_for_land(id)
        {
            return Err(invalid("not available for local voluntary enlistment"));
        }
        army.strength.checked_add(1).ok_or_else(|| invalid("unit strength overflow"))?;
        Ok(())
    }

    pub fn enlist_player_army(&mut self, id: &str) -> io::Result<()> {
        self.check_player_enlistment(id)?;
        let strength = self.armies.units[id].strength + 1;
        self.service.enlist_named(
            &self.population,
            &self.player,
            ServiceTarget::Strategic(id.to_owned()),
            true,
            true,
        )?;
        self.work.remove_actor(&self.player);
        self.release_ended_employment_offices(&self.player.clone());
        self.service.duties.insert(
            self.player.clone(),
            FieldDuty::new(self.clock.snapshot().total_minutes),
        );
        let a = self.armies.units.get_mut(id).unwrap();
        a.strength = strength;
        a.resize_composition();
        self.administrative_market_book = None;
        Ok(())
    }

    // When the unit has no named executive, the only signer is its real
    // superior's living cabinet leader, not an invented personal account.
    pub fn army_signatory(&self, id: &str) -> Option<&str> {
        let a = self.armies.units.get(id)?;
        let org = self.military_organization(&a.organization)?;
        let person = match org.executive() {
            Some(Leader::Historical { person, .. }) => {
                if !self.personal_signature_available(person)
                    || self.service.field_duty(person).is_some_and(|d| d.condition != DutyCondition::Active)
                    || !self.org_registry.office_held_by(&a.organization, person)
                    || self.org_registry.office_control(&a.organization) == 0 { return None; }
                person.as_str()
            }
            Some(Leader::Player) => {
                return self
                    .player_commands_army(id)
                    .then_some(self.player.as_str())
            }
            _ => {
                let parent = org.commanded_by()?;
                let signer = self.government_cabinet(parent.as_str())?.leader.as_deref()?;
                if !self.government_signatory(parent.as_str(), signer) { return None; }
                signer
            }
        };
        self.population.unit_for_person(person)?;
        Some(person)
    }

    pub fn soldier_wage_breach(&self, id: &str) -> Option<BreachLeverage> {
        if !self.player_in_ranks(id) {
            return None;
        }
        let army = self.armies.units.get(id)?;
        let employer = self
            .military_organization(&army.organization)?
            .parent()?
            .as_str();
        let day = army.condition.payees.get(employer)?.get(&self.player)?.overdue_since?;
        let collected = day.checked_mul(MINUTES_PER_DAY)?;
        let expires = collected.checked_add(30 * MINUTES_PER_DAY)?;
        let now = self.clock.snapshot().total_minutes;
        let defaulter = self.army_signatory(id)?;
        if !(collected..expires).contains(&now)
            || collected < self.player_field_duty()?.joined_minute
            || self.military_breach_spent(&self.player, employer, day)
        {
            return None;
        }
        Some(BreachLeverage {
            promise_id: day as u64,
            owner: self.player.clone(),
            defaulter: defaulter.into(),
            collected_minute: collected,
            expires_minute: expires,
        })
    }

    fn can_fill_ruling(&self, id: &str) -> io::Result<usize> {
        let unit = &self.armies.units[id].organization;
        let org = self.org_registry.live(unit)?;
        if !matches!(org.executive(), None | Some(Leader::Temporary { .. })) {
            return Err(invalid("an occupied permanent seat may not be overwritten"));
        }
        Ok(org.ruling_faction())
    }

    fn assign_player_executive(&mut self, id: &str, slot: usize) -> io::Result<()> {
        let unit = &self.armies.units[id].organization;
        self.org_registry.grant_military_command(unit, slot, &self.player, self.clock.current_day())?;
        self.service
            .duties
            .get_mut(&self.player)
            .unwrap()
            .commanding = true;
        Ok(())
    }
    fn check_army_request(&self, id: &str, mandate: ArmyMandate) -> io::Result<Option<usize>> {
        self.ensure_no_incomplete_day()?;
        let army = self
            .armies
            .units
            .get(id)
            .ok_or_else(|| invalid("unknown army"))?;
        let gov = army.government.clone();
        if self.player_commands_army(id)
            || self.armies.engaged(id)
            || self.army_unavailable_for_land(id)
            || self
                .player_field_duty()
                .is_some_and(|d| d.condition != DutyCondition::Active)
            || !self.military_counter_public(army)
        {
            return Err(invalid("no available military counterparty"));
        }
        let mut slot = None;
        match mandate {
            ArmyMandate::March(to) => self.validate_army_march(&gov, id, to)?,
            ArmyMandate::Appoint => {
                if !self.player_in_ranks(id)
                    || self.player_field_duty().unwrap().completed_days == 0
                {
                    return Err(invalid("appointment requires credited service"));
                }
                slot = Some(self.can_fill_ruling(id)?);
            }
        }
        Ok(slot)
    }

    /// Read-only scoring for the same order as the eventual countersignature.
    /// A UI draft is not a signed offer, reservation or gameplay record.
    pub fn preview_army_command(
        &self, id: &str, terms: ArmyBargain,
    ) -> io::Result<(i64, NegotiationVerdict)> {
        self.check_army_request(id, terms.mandate)?;
        self.army_offer_projection(id, terms)
    }

    /// The four-chip evaluator is fed real signatories, wages and account
    /// balances. At acceptance the military order and receipt settle together.
    pub fn negotiate_army_command(
        &mut self,
        id: &str,
        terms: ArmyBargain,
    ) -> io::Result<NegotiationVerdict> {
        let slot = self.check_army_request(id, terms.mandate)?;
        let verdict = self.countersign_army_request(id, terms)?;
        if verdict.decision == crate::formal_negotiation::Decision::Accepted {
            match terms.mandate {
                ArmyMandate::March(to) => {
                    self.supersede_dispatch(id);
                    let army = self.armies.units.get_mut(id).unwrap();
                    army.leave_post();
                    army.destination = Some(to)
                }
                ArmyMandate::Appoint => self.assign_player_executive(id, slot.unwrap())?,
            }
        }
        Ok(verdict)
    }

    /// The soldier can add a single day of standing to a real subordinate
    /// faction's claim. A live employer breach adds pressure, not free cash.
    pub fn press_army_power(
        &mut self,
        id: &str,
        slot: usize,
    ) -> io::Result<crate::org_core::Demand> {
        self.ensure_no_incomplete_day()?;
        if !self.player_in_ranks(id) || self.player_commands_army(id) {
            return Err(invalid("a serving claimant is required"));
        }
        let duty = self.player_field_duty().unwrap();
        let day = duty.through_day;
        if duty.completed_days == 0
            || duty.last_claim_day == Some(day)
            || day != self.clock.current_day()
        {
            return Err(invalid("service day already claimed or not yet completed"));
        }
        let origin = &self.armies.units[id].organization;
        let unit = self.org_registry.live(origin)?;
        let parent = unit
            .parent()
            .cloned()
            .ok_or_else(|| invalid("independent unit"))?;
        let resentment = unit
            .factions()
            .iter()
            .map(|f| u16::from(f.control.get()) * u16::from(f.discontent.get()))
            .sum::<u16>()
            / 100;
        let arrears = self.soldier_wage_breach(id).is_some();
        // Scenario tuning: 5 points per credited day, 0..10 from the weighted
        // unit mood and 5 from an active wage breach. Calls cannot farm days.
        let increment = Percent::new(5 + (resentment / 10) as u8 + 5 * u8::from(arrears))?;
        let demand = self.org_registry.advance(
            &parent,
            slot,
            DemandKind::Power,
            increment,
        )?;
        self.service
            .duties
            .get_mut(&self.player)
            .unwrap()
            .last_claim_day = Some(day);
        Ok(demand)
    }

    /// A soldier can only champion an already full power claim. The government
    /// registry resolves the complete roster; no free demand progress here.
    pub fn join_army_showdown(&mut self, id: &str, slot: usize) -> io::Result<Outcome> {
        self.ensure_no_incomplete_day()?;
        if !self.player_in_ranks(id)
            || self.armies.engaged(id)
            || self.army_unavailable_for_land(id)
        {
            return Err(invalid("active local service required"));
        }
        let unit = self.armies.units[id].organization.clone();
        let home = self.org_registry
            .live(&unit)?
            .parent()
            .cloned()
            .ok_or_else(|| invalid("independent unit"))?;
        let ruling = self.can_fill_ruling(id)?;
        let demand = self.org_registry
            .live(&home)?
            .demand(slot)
            .ok_or_else(|| invalid("no power claim"))?;
        if demand.kind != DemandKind::Power || demand.progress.get() != 100 {
            return Err(invalid("power claim is not full"));
        }
        let children: Vec<_> = self
            .armies
            .units
            .values()
            .filter(|a| {
                self.military_organization(&a.organization)
                    .is_some_and(|o| o.parent() == Some(&home))
            })
            .collect();
        // Multiple regiments require layer A's full civil-war decision and
        // asset apportionment. Do not invent their stands on the player's behalf.
        if children.len() != 1 {
            return Err(invalid("resolve the complete military alignment first"));
        }
        let service = self.player_field_duty().unwrap();
        if service.completed_days == 0 || service.last_claim_day.is_none() {
            return Err(invalid("unaffiliated military claimant"));
        }
        let legitimacy = service.completed_days.min(100) as i8;
        let economic_leverage = i8::from(self.soldier_wage_breach(id).is_some());
        let alignment = [Alignment {
            child: &unit,
            legitimacy,
            ideology: 0,
            economic_leverage,
        }];
        let result = self.resolve_military_showdown(home.as_str(), slot, &alignment, None)?;
        if result.outcome
            == (Outcome::Suppression {
                winner: Side::Challenger,
            })
        {
            self.assign_player_executive(id, ruling)?;
        }
        Ok(result.outcome)
    }

    pub fn army_desertion_records(&self, owner: &str) -> impl Iterator<Item = &Desertion> {
        let person = owner.to_owned();
        self.armies
            .desertions
            .iter()
            .filter(move |d| d.owner == person)
    }

    /// Transfer the one actual living deserter; no free soldiers, stock or cash.
    pub fn desert_player_army(&mut self) -> io::Result<String> {
        self.ensure_no_incomplete_day()?;
        let Some(ServiceTarget::Strategic(id)) = self.player_service().cloned() else {
            return Err(invalid("not enlisted"));
        };
        if !self.player_in_ranks(&id)
            || self.armies.engaged(&id)
            || self.army_unavailable_for_land(&id)
            || self.armies.pending.contains(&id)
            || self.player_commands_army(&id)
        {
            return Err(invalid("cannot desert this assignment"));
        }
        let actor = self.player.clone();
        let minute = self.clock.snapshot().total_minutes;
        let commander = self
            .army_signatory(&id)
            .filter(|p| *p != actor)
            .ok_or_else(|| invalid("missing living commander"))?
            .to_owned();
        let old = &self.armies.units[&id];
        let point = old.point;
        let place = self
            .administrative_opening
            .places
            .iter()
            .find(|(p, _)| {
                self.place_coordinates(p)
                    .and_then(|p| self.world_military_cell_at(p, 5))
                    == self.world_military_cell_at(point, 5)
            })
            .map(|(name, _)| name.clone())
            .ok_or_else(|| invalid("no local recruiting site"))?;
        let (district, pool) = self
            .army_recruitment_site(&place)
            .ok_or_else(|| invalid("missing local pool"))?;
        let fresh = (self.armies.units.len() + 1..)
            .map(|n| format!("army:desert_{n}"))
            .find(|k| !self.armies.units.contains_key(k))
            .unwrap();
        let org = OrgId::military_unit(&fresh);
        let row = StrategicArmy {
            organization: org.clone(),
            government: old.government.clone(),
            recruiting_place: place,
            district,
            pool: pool.to_owned(),
            strength: 1,
            composition: Some(ArmyComposition::infantry(1)),
            ordnance: Default::default(),
            morale: old.morale,
            supply: ArmySupply::CutOff,
            condition: Default::default(),
            cell: old.cell,
            point,
            destination: None,
        };
        let parent = self.org_registry.live(&old.organization)?;
        let government = parent.parent().map_or(old.government.as_str(), |p| p.as_str());
        let signer = if let Some(Leader::Historical { person, .. }) = parent.executive() {
            DesertionSigner::Executive { person: person.clone() }
        } else {
            DesertionSigner::Cabinet {
                leader: commander.clone(),
                office_history: self.office_history_count(government)
                    .ok_or_else(|| invalid("unregistered military signer"))?,
            }
        };
        // Reserve the next ID in the existing character sequence before
        // transferring anyone. No synthetic investigation or dice roll.
        let grant = DesertionGrant {
            id: self.character_actions.sequence.checked_add(1)
                .filter(|id| *id <= MAX_AMOUNT as u64 && !self.character_actions.leverage.contains_key(id))
                .ok_or_else(|| invalid("dossier sequence exhausted"))?,
            government: government.to_owned(),
            signer,
        };
        let event = Desertion {
            owner: commander,
            person: actor.clone(),
            from: id.clone(),
            to: fresh.clone(),
            collected_minute: minute,
            expires_minute: minute
                .checked_add(LEVERAGE_LIFETIME)
                .filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("evidence time overflow"))?,
            grant: Some(grant.clone()),
        };
        // The breakaway organization adopts its own founding disclosure rule.
        let mut charter = parent.charter();
        charter.openness = Percent::new(5)?;
        let shell = Org::new(
            Holdings::Organization(org.clone()),
            Kind::MilitaryUnit,
            charter,
            parent.factions().to_vec(),
        )?;
        self.org_registry.insert(shell, None)?;
        self.org_registry.discharge_commander(&self.armies.units[&id].organization, &actor, self.clock.current_day());
        self.service.release_named(&actor);
        self.service.enlist_named(
            &self.population,
            &actor,
            ServiceTarget::Strategic(fresh.clone()),
            true,
            true,
        )?;
        self.service.duties.insert(actor, FieldDuty::new(minute));
        let old = self.armies.units.get_mut(&id).unwrap();
        old.strength -= 1;
        if old.strength == 0 {
            old.destination = None;
        }
        old.resize_composition();
        self.armies.units.insert(fresh.clone(), row);
        self.armies.field_visibility.insert(fresh.clone(), FieldVisibility::Concealed);
        self.armies.directives.insert(
            fresh.clone(),
            ArmyDirective {
                posture: ArmyPosture::Guerrilla,
                priority: SupplyPriority::Normal,
            },
        );
        self.assign_player_executive(&fresh, 0)?;
        self.character_actions.sequence = grant.id;
        self.character_actions.leverage.insert(grant.id, event.dossier(&grant));
        self.armies.desertions.push(event);
        self.administrative_market_book = None;
        Ok(fresh)
    }

    pub(in crate::formal_bootstrap) fn desertion_dossier_ids(&self) -> io::Result<BTreeSet<u64>> {
        let book = &self.character_actions;
        let mut ids = BTreeSet::new();
        for event in &self.armies.desertions {
            // The old record did not contain a grant or office history.
            // Keep it as history, but never infer a signer from today's army.
            let Some(grant) = &event.grant else { continue };
            let issued = match &grant.signer {
                DesertionSigner::Executive { person } => *person == event.owner,
                DesertionSigner::Cabinet { leader, office_history } => {
                    *leader == event.owner && self.held_office_at(
                        &grant.government, leader, event.collected_minute, Some(*office_history))
                }
            };
            if !issued || grant.id == 0 || grant.id > book.sequence || !ids.insert(grant.id)
                || book.records.contains_key(&grant.id) || book.offers.contains_key(&grant.id)
                || self.political_organization(&grant.government).is_none()
                || book.leverage.get(&grant.id) != Some(&event.dossier(grant))
            {
                return Err(invalid("invalid personal desertion dossier or signer"));
            }
        }
        Ok(ids)
    }

    pub(super) fn validate_command_history(&self) -> io::Result<()> {
        if self
            .armies
            .directives
            .keys()
            .any(|id| !self.armies.units.contains_key(id))
        {
            return Err(invalid("unknown directive unit"));
        }
        if self.armies.field_visibility.iter().any(|(id, state)|
            !self.armies.units.contains_key(id) || *state == FieldVisibility::Concealed
                && self.army_directive(id).posture != ArmyPosture::Guerrilla)
            || self.armies.directives.iter().any(|(id, order)|
                order.posture == ArmyPosture::Guerrilla && !self.armies.field_visibility.contains_key(id))
        {
            return Err(invalid("invalid military field visibility"));
        }
        let mut seen = BTreeSet::new();
        for d in &self.armies.desertions {
            let Desertion {
                person, from, to, ..
            } = d;
            if from == to
                || !seen.insert(to)
                || !self.identities.contains_key(person)
                || !self.identities.contains_key(&d.owner)
                || *person == d.owner
                || !self.armies.units.contains_key(from)
                || !self.armies.units.contains_key(to)
                || !(0..=self.clock.snapshot().total_minutes).contains(&d.collected_minute)
                || d.collected_minute.checked_add(LEVERAGE_LIFETIME) != Some(d.expires_minute)
            {
                return Err(invalid("invalid desertion record"));
            }
        }
        Ok(())
    }
}

// A roll partitions the already settled losses. It never introduces a second
// casualty roll or changes the number of residents killed by the simulation.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum FieldOutcome {
    Survived,
    Killed,
    Wounded,
    Captured,
}

pub(super) fn field_outcome(rank: u64, deaths: u64, wounded: u64, captured: u64) -> FieldOutcome {
    if rank < deaths {
        FieldOutcome::Killed
    } else if rank - deaths < wounded {
        FieldOutcome::Wounded
    } else if rank - deaths - wounded < captured {
        FieldOutcome::Captured
    } else {
        FieldOutcome::Survived
    }
}

impl InitialWorld {
    /// A named death occupies one slot out of the pre-existing loss budget.
    /// Return true only if the caller must skip that death in the cohort debit.
    pub(super) fn apply_named_loss(
        &mut self,
        id: &str,
        deaths: u64,
        wounds: u64,
        captures: u64,
    ) -> io::Result<bool> {
        use wwo_character_core::LifeEvent;
        if deaths == 0 && wounds == 0 && captures == 0 {
            return Ok(false);
        }
        let Some(person) = self.service.serving_in(id).map(str::to_owned) else {
            return Ok(false);
        };
        let duty = &self.service.duties[&person];
        if duty.condition != DutyCondition::Active {
            return Ok(false);
        }
        let size = self.armies.units[id].strength;
        if deaths
            .checked_add(wounds)
            .and_then(|n| n.checked_add(captures))
            .is_none_or(|n| n > size)
        {
            return Err(invalid("assignment losses exceed active roll"));
        }
        let now = self.clock.snapshot().total_minutes;
        let sequence = duty
            .loss_serial
            .checked_add(1)
            .ok_or_else(|| invalid("service event overflow"))?;
        // Stable across process restarts and save/resume, including multiple
        // distinct events on the same world minute.
        let draw = id
            .bytes()
            .chain(person.bytes())
            .chain(now.to_le_bytes())
            .chain(sequence.to_le_bytes())
            .fold(0xcbf29ce484222325u64, |hash, b| {
                (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
        let rank = ((u128::from(draw) * u128::from(size)) >> 64) as u64;
        let outcome = field_outcome(rank, deaths, wounds, captures);
        if matches!(outcome, FieldOutcome::Killed | FieldOutcome::Wounded) {
            let event = if outcome == FieldOutcome::Killed {
                self.prepare_will_circle()?;
                LifeEvent::Death {
                    cause: "服役阵亡".into(),
                }
            } else {
                let current = self
                    .character
                    .system
                    .records()
                    .find(|r| r.identity.id == person)
                    .ok_or_else(|| invalid("missing member health"))?
                    .health
                    .current;
                // An injury in this partition survived. Character constitution
                // may at most double the raw damage; never turn it into a kill.
                let damage = (current.saturating_sub(1) / 2).min(250);
                LifeEvent::Injury {
                    label: "服役负伤".into(),
                    damage,
                    permanent_loss: 0,
                }
            };
            let mut character = self.character.clone();
            let notice = character
                .system
                .apply_next_event(&person, event)
                .map_err(io::Error::other)?;
            if notice.is_some() != (outcome == FieldOutcome::Killed) {
                return Err(invalid("unexpected service mortality"));
            }
            if notice.is_some()
                || !character
                    .system
                    .can_do_physical_work(&person)
                    .map_err(io::Error::other)?
            {
                character.work_eligible.remove(&person);
            }
            character
                .refresh_player(&self.player)
                .map_err(io::Error::other)?;
            if let Some(death) = notice {
                character.deaths.push(death);
                // Settle exactly one named death; the general death callback must
                // not remove another active slot from the same service roll.
                self.service.release_named(&person);
                self.settle_person_death(&person, now)?;
                self.character = character;
                self.settle_will_succession()?;
                return Ok(true);
            }
            self.character = character;
        }
        let duty = self.service.duties.get_mut(&person).unwrap();
        duty.loss_serial = sequence;
        duty.condition = match outcome {
            FieldOutcome::Captured => DutyCondition::Captured,
            FieldOutcome::Wounded => DutyCondition::Wounded,
            _ => DutyCondition::Active,
        };
        if duty.condition == DutyCondition::Captured { self.refresh_custody_offices(); }
        Ok(false)
    }

    // Encirclement moves convalescents separately from the active loss draw.
    pub(in crate::formal_bootstrap) fn capture_named_wounded(&mut self, id: &str) {
        let wounded = self.service.serving_in(id).and_then(|p| self.service.field_duty(p))
            .is_some_and(|d| d.condition == DutyCondition::Wounded);
        self.service
            .transfer_named_wounded(id, DutyCondition::Captured);
        if wounded { self.refresh_custody_offices(); }
    }

    /// Natural/noncombat deaths have no preallocated army loss budget.
    pub(in crate::formal_bootstrap) fn remove_deceased_from_ranks(
        &mut self,
        person: &str,
    ) -> io::Result<()> {
        let Some(ServiceTarget::Strategic(id)) = self.service.named_target(person).cloned() else {
            return Ok(());
        };
        let Some(duty) = self.service.field_duty(person) else {
            return Ok(());
        };
        let army = self
            .armies
            .units
            .get_mut(&id)
            .ok_or_else(|| invalid("missing military assignment"))?;
        if duty.condition == DutyCondition::Captured { occupation::remove_named_captive(&mut army.condition); }
        let counter = match duty.condition {
            DutyCondition::Active => &mut army.strength,
            DutyCondition::Wounded => &mut army.condition.wounded,
            DutyCondition::Captured => &mut army.condition.captured,
        };
        *counter = counter
            .checked_sub(1)
            .ok_or_else(|| invalid("empty military assignment"))?;
        if army.strength == 0 {
            army.destination = None;
        }
        if army.strength == 0 { army.morale = 0; }
        army.resize_composition();
        if duty.condition == DutyCondition::Active && self.armies.engaged(&id) {
            self.resize_contact_after_attrition(&id);
        }
        Ok(())
    }
}
