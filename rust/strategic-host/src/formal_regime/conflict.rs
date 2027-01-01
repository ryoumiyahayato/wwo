//! Named participants, work stoppages and competing governments in the formal world.
use crate::administrative::{AdminId, Occupation};
use crate::formal_bootstrap::{
    invalid, local_id, organization_diplomacy::{Conflict, DiplomaticAction, DiplomaticOrder},
    organization_registration::{PoliticalOrganizationKind, PoliticalOrganizationSeed, TerritorialChange, TerritorialOrder},
    InitialWorld, MINUTES_PER_DAY,
};
use crate::formal_service::ServiceTarget;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChallengeKind { Strike, Mutiny, Coup, Revolution }

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RivalGovernment { pub id: String, pub name: String }

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PoliticalChallenge {
    pub id: String,
    pub kind: ChallengeKind,
    pub leader: String,
    pub incumbent: String,
    pub regions: BTreeSet<AdminId>,
    pub rival: Option<RivalGovernment>,
}

impl PoliticalChallenge {
    fn valid(&self) -> bool {
        local_id(&self.id) && self.id.len() <= 120 && !self.regions.is_empty()
            && match &self.rival {
                None => self.kind == ChallengeKind::Strike,
                Some(rival) => self.kind != ChallengeKind::Strike && rival.id != self.incumbent
                    && rival.id.strip_prefix("organization:gov_").is_some_and(local_id)
                    && rival.id.len() <= 240 && !rival.name.trim().is_empty() && rival.name.len() <= 240,
            }
    }

    fn territorial_order(&self) -> Option<TerritorialOrder> {
        let rival = self.rival.as_ref()?;
        Some(TerritorialOrder {
            id: format!("regime:secession:{}", self.id),
            change: TerritorialChange::Secede {
                regions: self.regions.clone(), from: self.incumbent.clone(),
                founded: PoliticalOrganizationSeed { id: rival.id.clone(), name: rival.name.clone(),
                    kind: PoliticalOrganizationKind::Government },
            },
            occupation: Occupation::Occupied,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChallengeOutcome { Defeated, Strike, RivalGovernment }

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeSettlement {
    pub minute: i64,
    pub participants: BTreeSet<String>,
    /// Count of unrest signals, one each for contested control, occupation and a recent strike.
    /// Use the least unsettled district when several districts are claimed together.
    pub district_unrest: u8,
    pub inherited_prestige: u16,
    pub incumbent_officers: usize,
    pub outcome: ChallengeOutcome,
}

impl ChallengeSettlement {
    // Game rules: collective action needs a second person. A successful work
    // stoppage takes two workers. A split must outweigh the remaining cabinet.
    fn outcome_for(&self, order: &PoliticalChallenge) -> ChallengeOutcome {
        if !self.participants.contains(&order.leader) || self.participants.len() < 2 {
            return ChallengeOutcome::Defeated;
        }
        if order.kind == ChallengeKind::Strike { return ChallengeOutcome::Strike; }
        let support = self.participants.len().saturating_add(usize::from(self.district_unrest))
            .saturating_add(usize::from(self.inherited_prestige.min(2)));
        if support > self.incumbent_officers.max(1) { ChallengeOutcome::RivalGovernment }
        else { ChallengeOutcome::Defeated }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeRecord {
    pub order: PoliticalChallenge,
    pub legal_polity: String,
    pub opened_minute: i64,
    pub supporters: BTreeSet<String>,
    pub settlement: Option<ChallengeSettlement>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct ConflictBook(BTreeMap<String, ChallengeRecord>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GovernmentRivalry { Standoff, CivilWar, Armistice, Settled }

impl InitialWorld {
    pub fn regime_challenges(&self) -> impl Iterator<Item = &ChallengeRecord> {
        self.regime.conflict.0.values()
    }

    pub fn regime_challenge(&self, id: &str) -> Option<&ChallengeRecord> {
        self.regime.conflict.0.get(id)
    }

    /// A competing cabinet keeps its predecessor's legal claim. Other #313
    /// foundations can represent independence and do not acquire that claim.
    pub fn regime_legal_polity(&self, government: &str) -> Option<&str> {
        let mut org = self.political_organization(government)?;
        loop {
            if let Some(polity) = &org.opening_polity_id { return Some(polity); }
            let parent = org.predecessor.as_deref()?;
            let same_polity = self.regime.conflict.0.values().any(|row|
                row.order.incumbent == parent && row.order.rival.as_ref().is_some_and(|r| r.id == org.identity.id)
                    && row.settlement.as_ref().is_some_and(|result| result.outcome == ChallengeOutcome::RivalGovernment));
            if !same_polity { return None; }
            org = self.political_organization(parent)?;
        }
    }

    pub fn regime_struggle_participant(&self, event: &str, person: &str) -> bool {
        self.regime_challenge(event).is_some_and(|row| row.order.kind != ChallengeKind::Strike
            && row.settlement.as_ref().is_some_and(|result| result.participants.contains(person)))
    }

    /// Submit a named casualty from this resolution to the formal character domain.
    pub fn record_regime_struggle_death(&mut self, event: &str, person: &str) -> io::Result<()> {
        if self.regime_casualty_event(person) == Some(event) { return Ok(()); }
        if !self.regime_struggle_participant(event, person) {
            return Err(invalid("casualty was not a participant in the resolved struggle"));
        }
        let minute = self.regime_challenge(event).unwrap().settlement.as_ref().unwrap().minute;
        if minute != self.clock().snapshot().total_minutes {
            return Err(invalid("new struggle deaths must be reported at the resolution minute"));
        }
        self.apply_struggle_death(event, person)
    }

    pub(in crate::formal_bootstrap) fn on_regime_strike(&self, person: &str) -> bool {
        let day = self.clock().current_day();
        self.regime.conflict.0.values().any(|row| row.settlement.as_ref().is_some_and(|result|
            result.outcome == ChallengeOutcome::Strike && result.minute / MINUTES_PER_DAY == day
                && result.participants.contains(person)))
    }

    pub fn regime_district_unrest(&self, district: AdminId) -> Option<u8> {
        let area = self.administration().get(district)?;
        let day = self.clock().current_day();
        let recent_strike = self.regime.conflict.0.values().any(|row| row.order.regions.contains(&district)
            && row.settlement.as_ref().is_some_and(|result| result.outcome == ChallengeOutcome::Strike
                && day - result.minute / MINUTES_PER_DAY < 7));
        Some(u8::from(area.contested) + u8::from(area.occupation == Occupation::Occupied) + u8::from(recent_strike))
    }

    fn challenge_cabinet_seat(&self, government: &str, person: &str) -> bool {
        self.government_cabinet(government).is_some_and(|cabinet| cabinet.contains(person))
    }

    fn challenge_participant_eligible(&self, order: &PoliticalChallenge, person: &str) -> bool {
        if self.population.unit_for_person(person).is_none() { return false; }
        if self.regime_office_for(person).is_some_and(|government| government != order.incumbent) {
            return false;
        }
        let in_region = self.character_location(person).and_then(|loc| loc.admin_id)
            .is_some_and(|district| order.regions.contains(&district));
        let holds_office = self.challenge_cabinet_seat(&order.incumbent, person);
        let serving = match self.service.named_target(person) {
            Some(ServiceTarget::Strategic(id)) => self.armies().get(id).is_some_and(|army|
                army.government == order.incumbent && army.strength > 0 && order.regions.contains(&army.district)),
            _ => false,
        };
        match order.kind {
            ChallengeKind::Strike => in_region && self.work.booking(person).is_none()
                && self.work.contract(&self.work_opening, person).is_some_and(|job| self.current_place(person) == Some(&job.place)),
            ChallengeKind::Mutiny if person == order.leader => serving,
            ChallengeKind::Coup if person == order.leader => holds_office || serving,
            _ => in_region || holds_office || serving,
        }
    }

    fn challenge_jurisdiction(&self, order: &PoliticalChallenge) -> io::Result<&str> {
        let polity = self.regime_legal_polity(&order.incumbent)
            .filter(|_| self.government_cabinet(&order.incumbent).is_some() && self.political_successor(&order.incumbent).is_none())
            .ok_or_else(|| invalid("challenge requires an active government under a known polity"))?;
        if !order.regions.iter().all(|&district| self.administration().get(district).is_some_and(|row|
            row.controlling_government_org_id.as_deref() == Some(&order.incumbent)
                && row.legal_polity_id.as_deref() == Some(polity)))
        { return Err(invalid("challenge districts must be governed within the same legal polity")); }
        Ok(polity)
    }

    pub fn trigger_regime_challenge(&mut self, order: PoliticalChallenge) -> io::Result<()> {
        if let Some(prior) = self.regime_challenge(&order.id) {
            return if prior.order == order { Ok(()) } else { Err(invalid("political challenge ID already used")) };
        }
        if !order.valid() || !self.challenge_participant_eligible(&order, &order.leader) {
            return Err(invalid("invalid challenge or ineligible initiator"));
        }
        let legal_polity = self.challenge_jurisdiction(&order)?.to_owned();
        if order.rival.as_ref().is_some_and(|rival| self.political_organization(&rival.id).is_some()) {
            return Err(invalid("proposed competing government already exists"));
        }
        let mut supporters=BTreeSet::from([order.leader.clone()]);
        for who in self.labor_supporters(&order){
            if self.challenge_participant_eligible(&order,&who){supporters.insert(who);}
        }
        let record = ChallengeRecord {
            supporters, opened_minute: self.clock().snapshot().total_minutes,
            order, legal_polity, settlement: None,
        };
        self.regime.conflict.0.insert(record.order.id.clone(), record);
        Ok(())
    }

    pub fn endorse_regime_challenge(&mut self, id: &str, person: &str) -> io::Result<()> {
        let row = self.regime_challenge(id).ok_or_else(|| invalid("unknown political challenge"))?;
        if row.supporters.contains(person) { return Ok(()); }
        if row.settlement.is_some() || !self.challenge_participant_eligible(&row.order, person) {
            return Err(invalid("challenge is closed or supporter lacks standing"));
        }
        self.regime.conflict.0.get_mut(id).unwrap().supporters.insert(person.to_owned());
        Ok(())
    }

    pub fn resolve_regime_challenge(&mut self, id: &str) -> io::Result<ChallengeOutcome> {
        let row = self.regime_challenge(id).ok_or_else(|| invalid("unknown political challenge"))?;
        if let Some(result) = &row.settlement { return Ok(result.outcome); }
        let order = row.order.clone();
        self.challenge_jurisdiction(&order)?;
        let participants: BTreeSet<_> = row.supporters.iter()
            .filter(|person| self.challenge_participant_eligible(&order, person)).cloned().collect();
        let cabinet = self.government_cabinet(&order.incumbent).expect("checked jurisdiction");
        let mut result = ChallengeSettlement {
            minute: self.clock().snapshot().total_minutes,
            incumbent_officers: cabinet.members()
                .filter(|officer| !participants.contains(*officer) && self.population.unit_for_person(officer).is_some()).count(),
            inherited_prestige: self.political_prestige(&order.leader),
            district_unrest: order.regions.iter().filter_map(|&district| self.regime_district_unrest(district)).min().unwrap_or(0),
            participants, outcome: ChallengeOutcome::Defeated,
        };
        result.outcome = result.outcome_for(&order);
        if result.outcome == ChallengeOutcome::RivalGovernment {
            let transfer = order.territorial_order().expect("validated competing government");
            if self.territorial_events().iter().any(|event| event.order.id == transfer.id) {
                return Err(invalid("political challenge territory ID already used"));
            }
            let founded = &order.rival.as_ref().unwrap().id;
            let key = super::super::market_party::OrgId::new(founded)?;
            if self.org_registry.get(&key).is_ok() {
                return Err(invalid("competing government organization already exists"));
            }
            let clauses = self.regime_government(&order.incumbent).unwrap().clauses();
            // #313 validates every district and the retained territory before it commits.
            self.apply_territorial_order(transfer)?;
            self.sync_ratified_organization_charter(founded, clauses)?;
            let ministers = result.participants.iter().filter(|id| **id != order.leader).cloned().collect();
            self.install_competing_cabinet(&order.incumbent, founded, &order.leader, ministers);
            self.remember_player_office();
        }
        let outcome = result.outcome;
        self.regime.conflict.0.get_mut(id).unwrap().settlement = Some(result);
        Ok(outcome)
    }

    pub fn government_rivalry(&self, challenge: &str) -> Option<GovernmentRivalry> {
        let row = self.regime_challenge(challenge)?;
        if row.settlement.as_ref()?.outcome != ChallengeOutcome::RivalGovernment { return None; }
        let Some(pair) = self.bilateral_relation(&row.order.incumbent, &row.order.rival.as_ref()?.id)
            else { return Some(GovernmentRivalry::Settled); };
        Some(match pair.conflict {
            Conflict::War => GovernmentRivalry::CivilWar,
            Conflict::Armistice { .. } => GovernmentRivalry::Armistice,
            Conflict::Peace if pair.conflict_changed_day.is_none() => GovernmentRivalry::Standoff,
            Conflict::Peace => GovernmentRivalry::Settled,
        })
    }

    pub fn escalate_government_rivalry(&mut self, challenge: &str, actor: &str) -> io::Result<()> {
        let row = self.regime_challenge(challenge).ok_or_else(|| invalid("unknown political challenge"))?;
        let rival = row.order.rival.as_ref().ok_or_else(|| invalid("challenge has no rival government"))?;
        let (issuer, counterparty) = if self.challenge_cabinet_seat(&rival.id, actor) {
            (&rival.id, &row.order.incumbent)
        } else if self.challenge_cabinet_seat(&row.order.incumbent, actor) {
            (&row.order.incumbent, &rival.id)
        } else { return Err(invalid("only a serving rival government officer can declare civil war")); };
        if self.population.unit_for_person(actor).is_none() { return Err(invalid("officer has died")); }
        match self.government_rivalry(challenge) {
            Some(GovernmentRivalry::CivilWar) => return Ok(()),
            Some(GovernmentRivalry::Standoff) => (),
            _ => return Err(invalid("rival governments are not in a standoff")),
        }
        if !self.government_signatory(issuer, actor) {
            return Err(invalid("当前人物没有政府宣战签署权"));
        }
        self.apply_diplomatic_order(DiplomaticOrder {
            id: self.next_diplomatic_order_id(), issuer: issuer.clone(), counterparty: counterparty.clone(),
            decision: DiplomaticAction::DeclareWar,
        })
    }

    pub(in crate::formal_bootstrap) fn validate_regime_conflicts(&self) -> io::Result<()> {
        let now = self.clock().snapshot().total_minutes;
        let mut transfers = BTreeMap::new();
        for event in self.territorial_events().iter().filter(|event| event.order.id.starts_with("regime:secession:")) {
            transfers.insert(event.order.id.as_str(), event);
        }
        for (id, row) in &self.regime.conflict.0 {
            if id != &row.order.id || !row.order.valid() || !(0..=now).contains(&row.opened_minute)
                || self.regime_legal_polity(&row.order.incumbent) != Some(&row.legal_polity)
                || !row.order.regions.iter().all(|&district| {
                    let legal = Some(&row.legal_polity);
                    self.administrative_opening.initial.get(district).is_some_and(|area| area.legal_polity_id.as_ref() == legal)
                        && self.administration().get(district).is_some_and(|area| area.legal_polity_id.as_ref() == legal)
                })
                || !row.supporters.contains(&row.order.leader)
                || !row.supporters.iter().all(|person| self.identities.contains_key(person)
                    && self.population.death_minute(person).is_none_or(|t| t >= row.opened_minute))
            { return Err(invalid("invalid political challenge or supporters in native save")); }
            if let Some(result) = &row.settlement {
                if !(row.opened_minute..=now).contains(&result.minute) || result.district_unrest > 3
                    || result.incumbent_officers > self.identities.len() || !result.participants.is_subset(&row.supporters)
                    || result.participants.iter().any(|person| self.population.death_minute(person).is_some_and(|t| t < result.minute))
                    || result.outcome != result.outcome_for(&row.order)
                { return Err(invalid("invalid political challenge settlement in native save")); }
                if result.outcome == ChallengeOutcome::RivalGovernment {
                    let order = row.order.territorial_order().ok_or_else(|| invalid("split has no competing government"))?;
                    if !transfers.remove(order.id.as_str()).is_some_and(|event| event.order == order && event.minute == result.minute && !event.rejected) {
                        return Err(invalid("saved political split differs from territorial history"));
                    }
                    let rival = &row.order.rival.as_ref().unwrap().id;
                    let gov = self.regime_government(rival).ok_or_else(|| invalid("saved split has no cabinet"))?;
                    let parent = self.regime_government(&row.order.incumbent).ok_or_else(|| invalid("saved split has no parent cabinet"))?;
                    if gov.founded_minute != result.minute || gov.founding_cabinet.leader.as_ref() != Some(&row.order.leader)
                        || !gov.founding_cabinet.members().all(|member| result.participants.contains(member))
                        || gov.founding_cabinet.ministers.len() + 1 != result.participants.len()
                        || !parent.records.iter().any(|record| record.minute == result.minute && matches!(&record.action,
                            super::governance::GovernmentAction::Defection { to, .. } if to == rival))
                    { return Err(invalid("competing cabinet differs from its founding participants")); }
                }
            }
        }
        if !transfers.is_empty() { return Err(invalid("saved political secession lacks its challenge")); }
        Ok(())
    }
}

#[cfg(test)]
#[path = "conflict_tests.rs"]
mod tests;
