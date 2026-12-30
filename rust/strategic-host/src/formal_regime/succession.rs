//! Player control follows a living person. Offices, journeys and property remain personal.
use crate::formal_bootstrap::{formal_character, invalid, InitialWorld, OpeningPerson};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::Arc};
pub use crate::formal_bootstrap::travel_live::Purpose as JourneyPurpose;

const STRUGGLE_DEATH_PREFIX: &str = "政治斗争身亡 · ";

#[cfg(test)]
#[path = "succession/tests.rs"]
mod tests;

#[derive(Clone, Copy)]
enum DeputyPool {
    SavedResidents,
    LivingWorld,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoliticalLegacy {
    pub organizations: BTreeSet<String>,
    pub contacts: BTreeSet<String>,
    pub prestige: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FinalJourney {
    pub station: String,
    pub ticket: Option<ClosedTicket>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ClosedTicket {
    pub reservation: u64,
    pub purpose: JourneyPurpose,
    pub legacy: bool,
    pub route: crate::transport::Route,
    pub departure: i64,
    pub arrival: i64,
    pub fare: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuccessionCause {
    Death,
    PoliticalDeath { event: String },
    LossOfOffice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WillSuccession {
    pub predecessor: String,
    pub successor: String,
    pub minute: i64,
    pub cause: SuccessionCause,
    pub legacy: PoliticalLegacy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    departed_government: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StruggleCasualty {
    event: String,
    // Identifies the controller even when a cabinet transfer and a casualty
    // commit at the same world minute.
    prior_handoffs: usize,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuccessionBook {
    origin: Option<OpeningPerson>,
    circle: BTreeSet<String>,
    deputy: Option<String>,
    designated: Option<String>,
    last_office: Option<String>,
    legacy: PoliticalLegacy,
    history: Vec<WillSuccession>,
    casualties: BTreeMap<String, StruggleCasualty>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    final_journeys: BTreeMap<String, FinalJourney>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn final_fares(&self) -> impl Iterator<Item=String> + '_ {
        self.regime.succession.final_journeys.values().filter_map(|j| j.ticket.as_ref())
            .map(|t| format!("transport:fare:{}", t.reservation))
    }

    pub fn final_journey(&self, predecessor: &str) -> Option<&FinalJourney> {
        self.regime.succession.final_journeys.get(predecessor)
    }

    pub(in crate::formal_bootstrap) fn preserve_final_journey(&mut self) {
        if self.final_journey(&self.player).is_none() {
            let journey = self.current_final_journey();
            self.regime.succession.final_journeys.insert(self.player.clone(), journey);
        }
    }

    pub(crate) fn will_original_person(&self, person: &str) -> Option<&OpeningPerson> {
        self.regime.succession.origin.as_ref().filter(|origin| origin.id == person)
    }

    pub(crate) fn will_opening_place(&self) -> &str {
        &self.regime.succession.origin.as_ref().unwrap_or(self.player()).place_id
    }

    pub fn will_succession_history(&self) -> &[WillSuccession] { &self.regime.succession.history }
    pub fn political_legacy(&self) -> &PoliticalLegacy { &self.regime.succession.legacy }
    pub fn will_deputy(&self) -> Option<&str> { self.regime.succession.deputy.as_deref() }
    pub fn designated_heir(&self) -> Option<&str> { self.regime.succession.designated.as_deref() }
    pub fn will_heir_candidates(&self) -> Vec<String> {
        let mut people = self.will_organization_links().contacts;
        people.extend(self.will_faction_members().iter().cloned());
        people.into_iter().filter(|id| self.available_heir(id)).collect()
    }
    pub fn will_faction_members(&self) -> &BTreeSet<String> { &self.regime.succession.circle }
    pub fn regime_casualty_event(&self, person: &str) -> Option<&str> {
        self.regime.succession.casualties.get(person).map(|row| row.event.as_str())
    }

    pub(crate) fn was_controller_at(&self, person: &str, minute: i64) -> bool {
        if !(0..=self.clock.snapshot().total_minutes).contains(&minute) { return false; }
        let book = &self.regime.succession;
        let mut controller = book.origin.as_ref().map_or(self.player.as_str(), |origin| origin.id.as_str());
        for entry in &book.history {
            if minute < entry.minute { break; }
            if minute == entry.minute && controller == person { return true; }
            controller = &entry.successor;
        }
        controller == person
    }

    pub fn political_prestige(&self, person: &str) -> u16 {
        if self.player == person { return self.political_legacy().prestige; }
        self.will_succession_history().iter().rev().find(|entry| entry.successor == person)
            .map_or(0, |entry| entry.legacy.prestige)
    }

    /// The designation establishes a personal tie within an existing organization or faction.
    pub fn designate_will_heir(&mut self, heir: Option<&str>) -> io::Result<()> {
        if !self.player_alive() { return Err(invalid("已故人物不能指定继承人")); }
        if let Some(id) = heir {
            if !self.available_heir(id) || !(self.will_faction_members().contains(id)
                || self.will_organization_links().contacts.contains(id)) {
                return Err(invalid("意志继承人须为同组织或同派系的在世成员"));
            }
            self.regime.succession.circle.insert(id.to_owned());
        }
        self.regime.succession.designated = heir.map(str::to_owned);
        Ok(())
    }

    fn available_heir(&self, person: &str) -> bool {
        person != self.player && self.population.unit_for_person(person).is_some()
            && !self.will_succession_history().iter().any(|entry| entry.predecessor == person)
    }

    fn will_organization_links(&self) -> PoliticalLegacy {
        let mut links = PoliticalLegacy::default();
        if let Some(id) = self.regime_office_for(&self.player) {
            links.organizations.insert(id.to_owned());
        }
        links.organizations.extend(self.organizations().filter(|org| self.player_organization_role(&org.id).is_some())
            .map(|org| org.id.clone()));
        for id in &links.organizations {
            if let Some(cabinet) = self.government_cabinet(id) {
                links.contacts.extend(cabinet.leader.iter().chain(&cabinet.ministers).cloned());
            }
            links.contacts.extend(self.organization_members(id).iter().map(|member| member.person.to_owned()));
        }
        links.contacts.remove(&self.player);
        links
    }

    pub(crate) fn prepare_will_circle(&mut self) -> io::Result<()> {
        self.prepare_will_circle_from(DeputyPool::LivingWorld)
    }

    fn prepare_will_circle_from(&mut self, pool: DeputyPool) -> io::Result<()> {
        if self.regime.succession.origin.is_none() {
            self.regime.succession.origin = Some(self.player().clone());
        }
        self.regime.succession.circle.insert(self.player.clone());
        let links = self.will_organization_links();
        let deputy = self.will_deputy().filter(|id| self.available_heir(id)).map(str::to_owned);
        if self.designated_heir().is_some_and(|id| !self.available_heir(id)) {
            self.regime.succession.designated = None;
        }
        let deputy = match deputy {
            Some(id) => id,
            None => self.recruit_will_deputy(&self.player.clone(), &links.contacts, pool)?,
        };
        self.remember_player_office();
        let book = &mut self.regime.succession;
        book.legacy.organizations.extend(links.organizations);
        book.legacy.contacts.extend(links.contacts);
        book.legacy.contacts.insert(deputy.clone());
        book.circle.insert(deputy.clone());
        book.deputy = Some(deputy);
        Ok(())
    }

    fn recruit_will_deputy(&mut self, principal: &str, colleagues: &BTreeSet<String>, pool: DeputyPool) -> io::Result<String> {
        let eligible = |id: &str| id != principal && self.available_heir(id);
        let family = self.household_of(principal).into_iter().flat_map(|(_, row)| &row.members);
        if let Some(id) = self.will_faction_members().iter().chain(colleagues).chain(family)
            .find(|id| eligible(id)) {
            return Ok(id.clone());
        }
        let seat = self.person_home(principal).or_else(|| self.person(principal).map(|p| p.place_id.as_str()))
            .ok_or_else(|| invalid("派系负责人缺少正式人物来源"))?.to_owned();
        // Without a personal tie, prefer a neighbour or compatriot. Never
        // use an unrelated foreign cabinet as the fallback for a private will.
        let homeland = self.character_location_at(&seat).polity_id;
        let mut compatriot = None;
        let mut fallback = None;
        for id in self.named_people().filter(|id| eligible(id)) {
            let Some(home) = self.person_home(id) else { continue };
            if home == seat { return Ok(id.to_owned()); }
            if compatriot.is_some() { continue; }
            if homeland.is_some() && self.character_location_at(home).polity_id == homeland {
                compatriot = Some(id.to_owned());
            } else if fallback.is_none() && self.regime_office_for(id).is_none() {
                fallback = Some(id.to_owned());
            }
        }
        if let Some(person) = compatriot { return Ok(person); }
        if matches!(pool, DeputyPool::SavedResidents) {
            return fallback.ok_or_else(|| invalid("旧档没有可任亲信副手的在世具名居民"));
        }
        // Only live play can draw an adult from the principal's own population pool.
        let year = self.clock.current_date().year;
        let birth = self.residence_unit_at(&seat).and_then(|unit| (25..=60).find_map(|age| {
            let birth = u16::try_from(year - age).ok()?;
            self.materialization_cohort(&self.population, unit, birth, None).map(|_| birth)
        }));
        if let Some(birth) = birth {
            let mut sequence = self.regime.succession.circle.len();
            let id = loop {
                let id = format!("person:will_deputy_{sequence}");
                if !self.identities.contains_key(&id) { break id; }
                sequence += 1;
            };
            self.materialize_resident(&id, format!("亲信副手 {sequence}"), &seat, birth, None)?;
            return Ok(id);
        }
        fallback.ok_or_else(|| invalid("没有在世居民可任亲信副手"))
    }

    pub(crate) fn inherit_after_loss(&mut self) -> io::Result<()> {
        self.inherit_after_loss_from(DeputyPool::LivingWorld)
    }

    fn inherit_after_loss_from(&mut self, pool: DeputyPool) -> io::Result<()> {
        let book = &self.regime.succession;
        let since = book.history.last().map_or(0, |entry| entry.minute);
        if self.regime_office_for(&self.player).is_some() || !book.last_office.as_ref().is_some_and(|id|
            self.recorded_office_loss(id, &self.player, since, self.clock.snapshot().total_minutes))
        {
            return Err(invalid("人物未完全失去曾任的政治职务"));
        }
        self.pass_player_will(SuccessionCause::LossOfOffice, pool)
    }

    pub(in crate::formal_bootstrap) fn remember_player_office(&mut self) {
        if let Some(id) = self.regime_office_for(&self.player).map(str::to_owned) {
            self.regime.succession.last_office = Some(id);
        }
    }

    fn recorded_office_loss(&self, id: &str, person: &str, since: i64, until: i64) -> bool {
        use super::governance::{GovernmentAction, GovernmentProposal};
        use crate::formal_bootstrap::organization_registration::TerritorialChange;
        if self.political_organization(id).is_none() { return false; }
        let Some(gov) = self.regime_government(id) else { return false; };
        let mut seated = gov.founding_cabinet.contains(person);
        for record in gov.records.iter().take_while(|row| row.minute <= until) {
            match &record.action {
                GovernmentAction::Ratified { motion, .. } => {
                    if let GovernmentProposal::Transfer { incoming, .. } = &motion.proposal {
                        if seated && !incoming.contains(person) && record.minute == until && record.minute >= since {
                            return true;
                        }
                        seated = incoming.contains(person);
                    }
                }
                // Defecting officers take a new seat in the rival's founding cabinet.
                GovernmentAction::Defection { remaining, .. } | GovernmentAction::Vacated { remaining, .. }
                | GovernmentAction::HeadSuccession { remaining, .. } => seated = remaining.contains(person),
            }
        }
        // A #313 merger may be settled by the succession domain at the next
        // midnight. The last cabinet is retained as history by the retired shell.
        seated && self.territorial_events().iter().any(|event| !event.rejected && (since..=until).contains(&event.minute)
            && matches!(&event.order.change, TerritorialChange::Merge { from, .. } if from == id))
    }

    /// Called only after the conflict domain has accepted a named casualty for its outcome.
    pub(super) fn apply_struggle_death(&mut self, event: &str, person: &str) -> io::Result<()> {
        if let Some(previous) = self.regime_casualty_event(person) {
            return if previous == event { Ok(()) } else { Err(invalid("人物已有其他斗争死亡记录")) };
        }
        if !self.regime_struggle_participant(event, person) || self.population.unit_for_person(person).is_none() {
            return Err(invalid("斗争伤亡须为该事件的在世参与者"));
        }
        self.prepare_will_circle()?;
        let cause = format!("{STRUGGLE_DEATH_PREFIX}{event}");
        let character = formal_character::political_death(&self.player, &self.identities, self.character.day,
            &self.character, person, &cause).map_err(io::Error::other)?;
        self.settle_person_death(person, self.clock.snapshot().total_minutes)?;
        self.character = character;
        let book = &mut self.regime.succession;
        book.casualties.insert(person.to_owned(), StruggleCasualty { event: event.to_owned(), prior_handoffs: book.history.len() });
        self.settle_will_succession()
    }

    pub(crate) fn settle_will_succession(&mut self) -> io::Result<()> {
        self.settle_will_from(DeputyPool::LivingWorld)
    }

    pub(in crate::formal_bootstrap) fn migrate_will_succession(&mut self) -> io::Result<()> {
        self.settle_will_from(DeputyPool::SavedResidents)
    }

    fn settle_will_from(&mut self, pool: DeputyPool) -> io::Result<()> {
        self.prepare_will_circle_from(pool)?;
        if !self.player_alive() {
            self.preserve_final_journey();
            let cause = match self.regime_casualty_event(&self.player) {
                Some(event) => SuccessionCause::PoliticalDeath { event: event.into() },
                None => SuccessionCause::Death,
            };
            self.pass_player_will(cause, pool)?;
        } else if self.regime.succession.last_office.is_some() && self.regime_office_for(&self.player).is_none() {
            self.inherit_after_loss_from(pool)?;
        }
        Ok(())
    }

    fn pass_player_will(&mut self, cause: SuccessionCause, pool: DeputyPool) -> io::Result<()> {
        let next = self.designated_heir().filter(|id| self.available_heir(id))
            .or_else(|| self.will_deputy().filter(|id| self.available_heir(id)))
            .ok_or_else(|| invalid("没有符合条件的意志继承人"))?.to_owned();
        let origin = self.player_origin_for_heir(&next)?;
        let contacts = self.regime.succession.legacy.contacts.clone();
        let deputy = self.recruit_will_deputy(&next, &contacts, pool)?;
        let mut character = self.character.clone();
        character.refresh_player(&next).map_err(io::Error::other)?;
        let previous = self.player.clone();
        let office = self.regime_office_for(&next).map(str::to_owned);
        self.travel.hand_over_player(&previous, &next, self.player_alive());
        let book = &mut self.regime.succession;
        if matches!(cause, SuccessionCause::PoliticalDeath { .. }) {
            book.legacy.prestige = book.legacy.prestige.saturating_add(1);
        }
        book.legacy.contacts.insert(previous.clone());
        let departed_government = (cause == SuccessionCause::LossOfOffice).then(|| book.last_office.clone()).flatten();
        book.history.push(WillSuccession { predecessor: previous, successor: next.clone(),
            minute: self.clock.snapshot().total_minutes, cause, legacy: book.legacy.clone(), departed_government });
        book.designated = None;
        book.circle.insert(deputy.clone());
        book.legacy.contacts.insert(deputy.clone());
        book.deputy = Some(deputy);
        book.last_office = office;
        self.character_engine.career = Default::default();
        self.character_engine.commission = None;
        self.character_engine.field_career = None;
        if let Some(org)=self.character_engine.starter_equity_org.take(){
            let stake=self.character_engine.starter_equity_share_bps;
            if self.character_engine.starter==Some(crate::formal_character::StarterItem::Equity) && stake>0 && !self.enterprises.equity.contains_key(&org) {
                self.estates.certificate=Some((self.player.clone(),org,stake));
                self.estates.certificate_day=Some(self.clock.current_day() as u32);
            }
        }
        self.character_engine.starter_equity_share_bps = 0;
        self.character_engine.relinquish_starter_contacts();
        self.character_engine.bridge_source_org = None;
        if self.player_alive() {
            self.org_registry.bind_departing_player(&self.player);
        }
        self.player = next;
        self.character_engine.prune_lever_cooldowns(&self.player, self.clock.current_day().max(0) as u32);
        self.player_origin = Arc::new(origin);
        self.character = character;
        self.player_day = Default::default();
        Ok(())
    }

    fn player_origin_for_heir(&self, id: &str) -> io::Result<OpeningPerson> {
        let mut origin = self.person(id).cloned().ok_or_else(|| invalid("继承人没有正式人物来源"))?;
        if origin.polity_id.is_empty() {
            if let Some(polity) = self.character_location_at(&origin.place_id).polity_id
                .and_then(|id| self.sources.polities.get(id)) {
                origin.opening_source_id = polity.id.clone();
                origin.polity_id = polity.runtime_id();
            }
        }
        Ok(origin)
    }

    pub(crate) fn restore_will_controller(&mut self) -> io::Result<()> {
        let Some(original) = &self.regime.succession.origin else {
            return if self.regime.succession.history.is_empty() { Ok(()) } else { Err(invalid("继承记录缺少开局人物")) };
        };
        let opening = self.player();
        if original.id != opening.id || original.claim_id != opening.claim_id || original.place_id != opening.place_id
            || original.polity_id != opening.polity_id || original.opening_source_id != opening.opening_source_id
            || original.birth_year != opening.birth_year {
            return Err(invalid("继承记录与开局人物不符"));
        }
        if let Some(record) = self.will_succession_history().last() {
            let origin = self.player_origin_for_heir(&record.successor)?;
            self.player = origin.id.clone();
            self.player_origin = Arc::new(origin);
        }
        Ok(())
    }

    pub(crate) fn validate_will_succession(&self, deaths: &[wwo_character_core::DeathNotice]) -> io::Result<()> {
        let book = &self.regime.succession;
        let origin = book.origin.as_ref().ok_or_else(|| invalid("缺少意志派系创立人"))?;
        let known = |id: &str| self.identities.contains_key(id);
        let mut terminal_records = 0;
        for record in &book.history {
            if record.cause != SuccessionCause::LossOfOffice {
                terminal_records += 1;
                if !book.final_journeys.get(&record.predecessor)
                    .is_some_and(|journey| self.valid_final_journey(&record.predecessor, record.minute, journey)) {
                    return Err(invalid("传承记录缺少前任最后的站点或对应旅票"));
                }
            }
        }
        if book.final_journeys.len() != terminal_records { return Err(invalid("前任旅程与死亡继承记录不符")); }
        if !book.circle.contains(&origin.id) || !book.circle.iter().all(|id| known(id))
            || !self.player_alive()
            || book.deputy.as_ref().is_none_or(|id| !book.circle.contains(id) || !self.available_heir(id))
            || book.designated.as_ref().is_some_and(|id| !book.circle.contains(id) || !self.available_heir(id)) {
            return Err(invalid("意志派系或在世继承人无效"));
        }
        let political_deaths: BTreeMap<_, _> = deaths.iter().filter_map(|notice|
            notice.death.cause.strip_prefix(STRUGGLE_DEATH_PREFIX).map(|event| (notice.person_id.as_str(), event))).collect();
        if political_deaths.len() != book.casualties.len() || book.casualties.iter().any(|(person, casualty)| {
            let event = casualty.event.as_str();
            let index = casualty.prior_handoffs;
            let Some(result) = self.regime_challenge(event).and_then(|row| row.settlement.as_ref()) else { return true; };
            if index > book.history.len() || political_deaths.get(person.as_str()).copied() != Some(event)
                || !self.regime_struggle_participant(event, person)
                || self.population.death_minute(person) != Some(result.minute) { return true; }
            let previous = book.history[..index].last();
            let next = book.history.get(index);
            let controller = previous.map_or(origin.id.as_str(), |record| record.successor.as_str());
            previous.is_some_and(|record| record.minute > result.minute) || next.is_some_and(|record| record.minute < result.minute)
                || controller == person && !next.is_some_and(|record| record.predecessor == *person
                    && record.minute == result.minute && matches!(&record.cause, SuccessionCause::PoliticalDeath { event: cause } if cause == event))
        }) {
            return Err(invalid("人物斗争死亡记录与政局不符"));
        }
        let valid_legacy = |row: &PoliticalLegacy| row.contacts.iter().all(|id| known(id)) &&
            row.organizations.iter().all(|id| self.organization(id).is_some() || self.political_organization(id).is_some());
        let mut previous = origin.id.as_str();
        let mut minute = 0;
        let mut prestige = 0u16;
        let mut seen = BTreeSet::from([previous]);
        for (index, record) in book.history.iter().enumerate() {
            if record.predecessor != previous || !seen.insert(&record.successor) || !book.circle.contains(&record.successor)
                || !(minute..=self.clock.snapshot().total_minutes).contains(&record.minute)
                || !valid_legacy(&record.legacy) {
                return Err(invalid("意志传承次序或关系无效"));
            }
            match &record.cause {
                SuccessionCause::Death | SuccessionCause::PoliticalDeath { .. }
                    if !self.population.known_dead(previous) || self.population.death_minute(previous).is_some_and(|death| death > record.minute) =>
                    return Err(invalid("意志传承死亡时间不符")),
                SuccessionCause::PoliticalDeath { event } => {
                    if !book.casualties.get(previous).is_some_and(|casualty| casualty.event == *event && casualty.prior_handoffs == index)
                        || self.population.death_minute(previous) != Some(record.minute) {
                        return Err(invalid("意志传承的斗争记录无效"));
                    }
                    prestige = prestige.saturating_add(1);
                }
                SuccessionCause::Death if book.casualties.contains_key(previous) =>
                    return Err(invalid("意志传承遗漏人物的政治死因")),
                SuccessionCause::LossOfOffice => {
                    if !record.departed_government.as_ref().is_some_and(|id| self.recorded_office_loss(id, previous, minute, record.minute))
                        || self.population.death_minute(previous).is_some_and(|death| death < record.minute) {
                        return Err(invalid("失势继承缺少换届或政府合并记录"));
                    }
                }
                _ => {}
            }
            if (record.cause == SuccessionCause::LossOfOffice) != record.departed_government.is_some()
                || prestige != record.legacy.prestige { return Err(invalid("政治职务或声望与传承原因不符")); }
            previous = &record.successor;
            minute = record.minute;
        }
        let last_office_valid = match (self.regime_office_for(&self.player), &book.last_office) {
            (Some(current), last) => last.as_deref() == Some(current),
            (None, Some(last)) => self.recorded_office_loss(last, &self.player, minute, self.clock.snapshot().total_minutes),
            (None, None) => true,
        };
        if previous != self.player || !last_office_valid || !valid_legacy(&book.legacy) || book.legacy.prestige != prestige {
            return Err(invalid("当前控制人物或政治遗产不符"));
        }
        Ok(())
    }
}
