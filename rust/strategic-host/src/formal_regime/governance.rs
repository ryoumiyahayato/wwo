//! Constitutional articles and officeholders of registered governments.
use crate::formal_bootstrap::{organization_registration::historical_offices, InitialWorld};
use crate::formal_save::invalid;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

#[path = "governance/clauses.rs"]
mod clauses;
pub use clauses::*;
#[path = "governance/motions.rs"]
mod motions;
#[path = "governance/assembly.rs"]
mod assembly;
pub use assembly::ConstitutionCommand;
pub(in crate::formal_bootstrap) type JointMinistry=assembly::coalition::Compact;
#[path = "governance/procedure.rs"]
mod procedure;
#[path = "governance/restore.rs"]
mod restore;
#[path = "governance/regency.rs"]
mod regency;
#[path = "governance/mandate.rs"]
mod mandate;
pub use mandate::GovernmentMandate;
#[cfg(test)]
#[path = "governance/tests.rs"]
mod tests;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cabinet {
    pub leader: Option<String>,
    pub ministers: BTreeSet<String>,
}

impl Cabinet {
    pub fn members(&self) -> impl Iterator<Item = &str> {
        self.leader.iter().chain(self.ministers.iter()).map(String::as_str)
    }

    pub fn contains(&self, person: &str) -> bool {
        self.leader.as_deref() == Some(person) || self.ministers.contains(person)
    }

    fn valid(&self) -> bool {
        self.leader.as_ref().is_none_or(|leader| !self.ministers.contains(leader))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum GovernmentProposal {
    Amend(Amendment),
    Transfer { path: PowerTransfer, incoming: Cabinet },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GovernmentMotion {
    pub proposer: String,
    /// Missing only in saves made before staged constitutional proceedings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<Box<ConstitutionSession>>,
    /// Sponsorship conveys agenda access, never an additional ballot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sponsor: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_by: Option<String>,
    pub proposal: GovernmentProposal,
    pub electorate: BTreeSet<String>,
    pub approvals: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub rejections: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub abstentions: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub neutral: BTreeSet<String>,
    pub introduced_minute: i64,
    /// The office/constitutional state which authorized the proposal, retained
    /// when an approved transfer outlives its proposer or approving officers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub introduced_record_count: Option<usize>,
    /// A crisis may sponsor one specific motion, retained in its ratification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crisis_reference: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConstitutionSession {
    pub locked: bool,
    pub vetoes: BTreeSet<String>,
    // Only when the relevant constitutional roll has no named electors.
    pub seats: BTreeMap<usize, u32>,
    pub votes: BTreeMap<usize, crate::formal_bootstrap::council::Ballot>,
    pub alternatives: Vec<GovernmentMotion>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum GovernmentAction {
    Ratified { motion: GovernmentMotion, enacted_by: String, resulting_clauses: GovernanceClauses,
        name_before: RegimeName, name_after: RegimeName },
    Defection { to: String, remaining: Cabinet },
    Vacated { deceased: String, remaining: Cabinet },
    /// A change of head alone. Ministers keep their offices, the outgoing
    /// head joins them and the articles in force are not ratified again.
    HeadSuccession {
        remaining: Cabinet,
        /// The titular officer resigned while their deputy continued to sign.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        relinquished: Option<String>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GovernmentRecord {
    pub minute: i64,
    pub action: GovernmentAction,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Government {
    pub founding_clauses: GovernanceClauses,
    pub founding_cabinet: Cabinet,
    pub founded_minute: i64,
    pub records: Vec<GovernmentRecord>,
    pub motion: Option<GovernmentMotion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regency: Option<regency::Regency>,
    /// One scheduled election was blocked by unfinished constitutional business.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deferred_succession: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last_decision: Vec<String>,
}

impl Government {
    fn founded(clauses: GovernanceClauses, cabinet: Cabinet, minute: i64) -> Self {
        Self { founding_clauses: clauses, founding_cabinet: cabinet, founded_minute: minute, records: Vec::new(), motion: None, regency: None, deferred_succession: false, last_decision: Vec::new() }
    }
    fn clauses_after(&self, count: usize) -> GovernanceClauses {
        self.records[..count].iter().rev().find_map(|record| match &record.action {
            GovernmentAction::Ratified { resulting_clauses, .. } => Some(*resulting_clauses),
            _ => None,
        }).unwrap_or(self.founding_clauses)
    }
    pub fn clauses(&self) -> GovernanceClauses { self.clauses_after(self.records.len()) }
    pub(in crate::formal_bootstrap) fn cabinet_after(&self, count: usize) -> &Cabinet {
        self.records[..count].iter().rev().find_map(|record| match &record.action {
            GovernmentAction::Ratified { motion: GovernmentMotion { proposal: GovernmentProposal::Transfer { incoming, .. }, .. }, .. } => Some(incoming),
            GovernmentAction::Defection { remaining, .. } | GovernmentAction::Vacated { remaining, .. }
            | GovernmentAction::HeadSuccession { remaining, .. } => Some(remaining),
            _ => None,
        }).unwrap_or(&self.founding_cabinet)
    }
    pub fn cabinet(&self) -> &Cabinet { self.cabinet_after(self.records.len()) }

    fn elected_since(&self) -> Option<i64> {
        // An elected head can retain the term while a committee appoints
        // another minister to sign. A delegation also leaves that term intact.
        let mut cabinet = &self.founding_cabinet;
        let mut head = cabinet.leader.as_deref();
        let mut since = (self.founding_clauses.head == HeadOfState::PeriodicallyElected
            && head.is_some()).then_some(self.founded_minute);
        for record in &self.records {
            match &record.action {
                GovernmentAction::Ratified { motion, .. } => match &motion.proposal {
                    GovernmentProposal::Transfer { path, incoming } => {
                        cabinet = incoming;
                        if *path == PowerTransfer::Election {
                            // A collective election has a date but no personal title.
                            head = incoming.leader.as_deref();
                            since = Some(record.minute);
                        }
                    }
                    GovernmentProposal::Amend(Amendment::Head(_)) => {
                        head = None;
                        since = None;
                    }
                    _ => (),
                },
                GovernmentAction::HeadSuccession { remaining, relinquished } => {
                    if head.is_some() && (head == relinquished.as_deref()
                        || remaining.leader.is_none() && head == cabinet.leader.as_deref()) {
                        since = None;
                    }
                    cabinet = remaining;
                }
                GovernmentAction::Defection { remaining, .. }
                | GovernmentAction::Vacated { remaining, .. } => cabinet = remaining,
            }
            if head.is_some_and(|person| !cabinet.contains(person)) { since = None; }
        }
        since
    }
}

#[derive(Default, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Governance(BTreeMap<String, Government>);

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn record_head_succession(
        &mut self, id: &str, leader: Option<String>, relinquished: Option<String>,
    ) -> io::Result<()> {
        let gov = self.regime.governance.0.get_mut(id).ok_or_else(|| invalid("unknown government"))?;
        let mut remaining = gov.cabinet().clone();
        if remaining.leader == leader && relinquished.is_none() { return Ok(()); }
        if relinquished.as_ref().is_some_and(|p| remaining.leader != leader || !remaining.ministers.contains(p)) {
            return Err(invalid("辞职人或留任代理与内阁名册不符"));
        }
        if gov.motion.is_some() {
            if !gov.regency.as_ref().is_some_and(|r| leader.as_deref() == Some(r.holder.as_str())) {
                return Err(invalid("政府有待决议程，不能替换授权内阁"));
            }
            // A binding decision belongs to the institution. Its authorization
            // remains tied to the roll at the time of the vote.
            if let Some(m) = gov.motion.as_mut().filter(|m| m.carried()) {
                m.introduced_record_count.get_or_insert(gov.records.len());
            } else {
                gov.end_session("摄政期满，未表决议案须由现任选民重新审议");
            }
        }
        if let Some(former) = remaining.leader.take() { remaining.ministers.insert(former); }
        if let Some(incoming) = &leader { remaining.ministers.remove(incoming); }
        remaining.leader = leader;
        gov.records.push(GovernmentRecord {
            minute: self.clock.snapshot().total_minutes,
            action: GovernmentAction::HeadSuccession { remaining, relinquished },
        });
        self.remember_player_office();
        self.refresh_crisis_reform_choices();
        Ok(())
    }

    // Compatibility office IDs refer to the same national government.
    fn government_key<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        if self.regime.governance.0.contains_key(id) { return Some(id); }
        if !id.starts_with("organization:historical_") { return None; }
        let office = historical_offices().ok()?.iter().find(|office| office.organization == id)?;
        self.organization_directory.governments.for_polity(&format!("state:{}", office.polity))
    }

    pub fn regime_government(&self, id: &str) -> Option<&Government> {
        self.regime.governance.0.get(self.government_key(id)?)
    }

    pub fn government_cabinet(&self, id: &str) -> Option<&Cabinet> {
        Some(self.regime_government(id)?.cabinet())
    }

    pub(in crate::formal_bootstrap) fn serves_government(&self, id: &str, person: &str) -> bool {
        self.government_key(id).is_some_and(|key| self.political_successor(key).is_none())
            && self.population.unit_for_person(person).is_some()
            && self.government_cabinet(id).is_some_and(|cabinet| cabinet.contains(person))
    }

    /// Cabinet membership carries its own legislative franchise. Binding
    /// orders require the actual signature, including any registered deputy.
    pub(in crate::formal_bootstrap) fn government_signatory(&self, id: &str, person: &str) -> bool {
        self.diplomatic_actor(id) && !self.in_custody(person) && self.serves_government(id, person)
            && self.government_cabinet(id).is_some_and(|cabinet| cabinet.leader.as_deref() == Some(person))
            && self.cabinet_age_qualified(id, person)
            && self.org_registry.reporting_row(id).is_some_and(|row|
                row.status() == crate::org_core::Status::Active
                    && self.org_registry.office_held_by(row.id(), person)
                    && self.org_registry.office_control(row.id()) > 0)
    }

    pub(in crate::formal_bootstrap) fn government_title(&self, id: &str, person: &str) -> &'static str {
        let Some(gov) = self.regime_government(id) else { return "在任官员" };
        if !self.serves_government(id, person) { return "已离任"; }
        if gov.records.is_empty() && gov.founded_minute == 0 {
            if person.starts_with("person:opening_envoy_") { return "政务代表"; }
            if let Some(office) = historical_offices().ok().and_then(|rows| rows.iter().find(|o| o.person == person)) {
                if self.government_key(id) == self.government_key(office.organization) { return office.title; }
            }
        }
        if gov.regency.as_ref().is_some_and(|r| r.holder == person) { return "在位君主（未成年）"; }
        if gov.regency.is_some() && gov.cabinet().leader.as_deref() == Some(person) { return "摄政"; }
        if let Some(mandate) = self.government_mandate(id) {
            if mandate.head_of_state == Some(person) { return "国家元首"; }
            if mandate.cabinet_chiefs.contains(&person) { return "内阁首席"; }
            if mandate.signatory == Some(person) && mandate.acting { return "代理签署人"; }
        }
        if gov.cabinet().leader.as_deref() == Some(person) { "政府签署人" } else { "执政班子成员" }
    }

    pub(in crate::formal_bootstrap) fn regime_office_for(&self, person: &str) -> Option<&str> {
        self.population.unit_for_person(person)?;
        self.regime.governance.0.iter().find_map(|(id, gov)|
            (gov.cabinet().contains(person) && self.political_successor(id).is_none()).then_some(id.as_str()))
    }

    // The caller already iterates live residents. In the event of overlapping
    // cabinets, keep the same first government as regime_office_for.
    pub(in crate::formal_bootstrap) fn current_cabinet_seats(&self) -> std::collections::BTreeMap<&str, &str> {
        let mut seats = std::collections::BTreeMap::new();
        for (id, government) in &self.regime.governance.0 {
            if self.political_successor(id).is_some() { continue; }
            for member in government.cabinet().members() {
                seats.entry(member).or_insert(id.as_str());
            }
        }
        seats
    }

    pub(in crate::formal_bootstrap) fn office_history_count(&self, id: &str) -> Option<usize> {
        Some(self.regime_government(id)?.records.len())
    }

    pub(in crate::formal_bootstrap) fn held_office_at(&self, id: &str, person: &str, minute: i64, count: Option<usize>) -> bool {
        let Some(gov) = self.regime_government(id) else { return false };
        let index = count.unwrap_or_else(|| gov.records.partition_point(|record| record.minute <= minute));
        index <= gov.records.len() && gov.founded_minute <= minute
            && self.population.death_minute(person).is_none_or(|death| death >= minute)
            && (index == 0 || gov.records[index - 1].minute <= minute)
            && gov.records.get(index).is_none_or(|record| record.minute >= minute)
            && gov.cabinet_after(index).contains(person)
    }

    fn founding_cabinet(&self, polity: &str) -> io::Result<Cabinet> {
        let mut cabinet = Cabinet::default();
        let officers = historical_offices()?.iter().filter(|off| off.polity == polity && self.identities.contains_key(off.person));
        for officer in officers {
            if cabinet.leader.is_none() { cabinet.leader = Some(officer.person.to_owned()); }
            else { cabinet.ministers.insert(officer.person.to_owned()); }
        }
        // Distinguish the power to appoint a cabinet from the registered opening avatar.
        let appointing_ruler = match polity {
            "qing_empire" => Some("person:historical_cixi"),
            "empire_of_japan" => Some("person:historical_meiji"),
            _ => None,
        };
        if let Some(ruler) = appointing_ruler.filter(|ruler| cabinet.ministers.remove(*ruler)) {
            if let Some(officer) = cabinet.leader.replace(ruler.into()) {
                cabinet.ministers.insert(officer);
            }
        }
        if cabinet.leader.is_none() {
            let envoy = format!("person:opening_envoy_{polity}");
            if self.identities.contains_key(&envoy) { cabinet.leader = Some(envoy); }
        }
        Ok(cabinet)
    }

    pub(in crate::formal_bootstrap) fn initialize_governance(&mut self) -> io::Result<()> {
        let mut rows = BTreeMap::new();
        for org in self.government_roster() {
            if let Some(polity) = org.opening_polity_id.as_deref().and_then(|id| id.strip_prefix("state:")) {
                rows.insert(org.identity.id.clone(), Government::founded(GovernanceClauses::opening(polity), self.founding_cabinet(polity)?, 0));
            }
        }
        self.regime.governance = Governance(rows);
        Ok(())
    }

    /// Keep founding and ratified cabinets as history; only the current office
    /// projection loses the deceased. A binding vote survives its voters.
    /// A transfer cannot install an incoming officer who has since died.
    pub(in crate::formal_bootstrap) fn vacate_government_offices(&mut self, person: &str, minute: i64) {
        use crate::formal_bootstrap::market_party::OrgId;
        use crate::org_core::Principal;
        for (id, gov) in &mut self.regime.governance.0 {
            let binding = gov.motion.as_ref().is_some_and(GovernmentMotion::carried);
            if gov.cabinet().contains(person) {
                if binding {
                    gov.motion.as_mut().unwrap().introduced_record_count.get_or_insert(gov.records.len());
                }
                let mut remaining = gov.cabinet().clone();
                let head_died = remaining.leader.as_deref() == Some(person);
                if head_died { remaining.leader = None; }
                remaining.ministers.remove(person);
                gov.records.push(GovernmentRecord { minute, action: GovernmentAction::Vacated {
                    deceased: person.to_owned(), remaining,
                } });
                if !binding { gov.end_session("内阁发生空缺，未决定议案须重新取得授权"); }
                if gov.regency.as_ref().is_some_and(|r| r.holder == person || r.parent == person) {
                    let Ok(key) = OrgId::new(id) else { continue };
                    let Some(slot) = self.org_registry.live(&key).ok().map(|r| r.ruling_faction()) else { continue };
                    let Some(office) = self.org_registry.offices.0.get_mut(&key) else { continue };
                    if gov.regency.as_ref().is_some_and(|r| r.holder == person) {
                        // The parent has lost the legal basis to act for the
                        // child. Do not vest the crown in the former regent.
                        gov.regency = None;
                        office.vacate(self.clock.current_day());
                        let mut remaining = gov.cabinet().clone();
                        if let Some(regent) = remaining.leader.take() {
                            remaining.ministers.insert(regent);
                            gov.records.push(GovernmentRecord { minute,
                                action: GovernmentAction::HeadSuccession { remaining, relinquished: None } });
                        }
                    }
                    // A deceased regent cannot put a minor in charge. The
                    // existing government administers pending majority.
                    office.acting = Some(Principal::Faction(slot));
                    continue;
                }
                // If only the delegate died, return the signature to the
                // titular minister. An adopted transfer keeps its electorate
                // until enactment and is administered collectively meanwhile.
                if head_died {
                    let Ok(key) = OrgId::new(id) else { continue };
                    let Some(slot) = self.org_registry.live(&key).ok().map(|r| r.ruling_faction()) else { continue };
                    let Some(office) = self.org_registry.offices.0.get_mut(&key) else { continue };
                    if !matches!(&office.acting, Some(Principal::Person(p)) if p == person) { continue; }
                    let Some(Principal::Person(titular)) = &office.incumbent else { continue };
                    if !gov.cabinet().ministers.contains(titular) { continue; }
                    if binding {
                        office.acting = Some(Principal::Faction(slot));
                    } else {
                        let mut remaining = gov.cabinet().clone();
                        remaining.ministers.remove(titular);
                        remaining.leader = Some(titular.clone());
                        gov.records.push(GovernmentRecord { minute,
                            action: GovernmentAction::HeadSuccession { remaining, relinquished: None } });
                        office.acting = None;
                    }
                }
            }
        }
        self.refresh_crisis_reform_choices();
    }

    /// Old saves may retain dead incumbents. Recognize those vacancies at the
    /// restored clock without rewriting or backdating their political history.
    pub(in crate::formal_bootstrap) fn reconcile_government_vacancies(&mut self) {
        let deceased: Vec<_> = self.identities.keys()
            .filter(|person| self.population.known_dead(person)).cloned().collect();
        let minute = self.clock.snapshot().total_minutes;
        for person in deceased { self.vacate_government_offices(&person, minute); }
        // Preserve mandates that already had a binding majority under the
        // previous procedure. Unresolved referrals need a real caucus now.
        let endorsements: Vec<_> = self.regime.governance.0.iter().filter_map(|(id, gov)| {
            let m = gov.motion.as_ref()?;
            if m.session.is_some() || m.carried() || m.sponsor.is_some() { return None; }
            let key = crate::formal_bootstrap::market_party::OrgId::new(id).ok()?;
            self.sponsoring_caucus(&key, &m.proposer, &m.proposal).map(|slot| (id.clone(),slot))
        }).collect();
        for (id, slot) in endorsements {
            self.regime.governance.0.get_mut(&id).unwrap().motion.as_mut().unwrap().sponsor = Some(slot);
        }
    }

    pub(in crate::formal_bootstrap) fn install_competing_cabinet(&mut self, parent: &str, founded: &str, leader: &str, ministers: BTreeSet<String>) {
        let minute = self.clock.snapshot().total_minutes;
        let source = self.regime.governance.0.get_mut(parent).expect("validated source government");
        let clauses = source.clauses();
        let incoming = Cabinet { leader: Some(leader.into()), ministers };
        let mut remaining = source.cabinet().clone();
        remaining.ministers.retain(|person| !incoming.contains(person));
        if remaining.leader.as_deref().is_some_and(|person| incoming.contains(person)) { remaining.leader = None; }
        if source.motion.as_ref().is_some_and(|m| !m.carried()) {
            source.end_session("内阁分裂，未决定议案须重新取得授权");
        }
        source.records.push(GovernmentRecord { minute, action: GovernmentAction::Defection { to: founded.into(), remaining } });
        if source.regency.as_ref().is_some_and(|term| incoming.contains(&term.holder)) {
            source.regency = None;
        }
        let preserve_regency = source.regency.is_some();
        self.regime.governance.0.insert(founded.into(), Government::founded(clauses, incoming, minute));
        if !preserve_regency {
            self.sync_cabinet_office(parent);
        } else if self.government_cabinet(parent).is_some_and(|cabinet| cabinet.leader.is_none()) {
            if let Ok(key) = crate::formal_bootstrap::market_party::OrgId::new(parent) {
                let caretaker = self.caretaker_for_regency(&key);
                if let Some(office) = self.org_registry.offices.0.get_mut(&key) {
                    office.acting = caretaker;
                }
            }
        }
        self.sync_cabinet_office(founded);
    }
}
