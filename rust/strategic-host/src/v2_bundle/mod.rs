//! Cross-domain pre-integration. No native tick, save slot or UI is modified.
//! Immutable catalogues are shared. Archives hold actual in-flight work and settlement records.
use crate::{
    character_v2, culture_v2, diplomacy_v2, events_v2, gov_amendments, intel_v2, media_v2, org_v2,
    tech_v2,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Format {
    #[serde(rename = "wwo.v2-systems-bundle.1")]
    V1,
}

/// Evidence used at signing; not an inferred identity or a global population change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CulturalContact {
    pub spheres: Option<(String, String)>,
    pub faiths: Option<(String, String)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct V2SystemsBundle {
    format: Format,
    tech: tech_v2::TechV2State,
    government: gov_amendments::AmendmentWorld,
    #[serde(deserialize_with = "restore_bargains")]
    bargaining: character_v2::BargainingBook,
    #[serde(deserialize_with = "restore_event_journal")]
    events: events_v2::Journal,
    routes: RouteWorld,
    intel: intel_v2::covert::CovertState,
    press: media_v2::press::PressWorld,
    print_accounts: media_v2::press::PrintAccounts,
    organizations: org_v2::Kernel,
    holdings: org_v2::Holdings,
    faction_slots: BTreeMap<String, BTreeMap<u16, String>>,
    diplomacy: diplomacy_v2::Ledger,
    signed_contacts: BTreeMap<String, CulturalContact>,
    civic_evidence: CivicEvidence,
}
fn restore_bargains<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<character_v2::BargainingBook, D::Error> {
    use serde::de::Error;
    let native = character_v2::BargainingBook::deserialize(d)?;
    let bytes = serde_json::to_vec(&native).map_err(D::Error::custom)?;
    character_v2::BargainingBook::restore_json(&bytes)
        .map_err(|e| D::Error::custom(format!("{e:?}")))
}
fn culture_catalog() -> Result<&'static culture_v2::catalog::Catalog, String> {
    static CATALOG: std::sync::OnceLock<Result<culture_v2::catalog::Catalog, String>> =
        std::sync::OnceLock::new();
    CATALOG
        .get_or_init(culture_v2::catalog::Catalog::opening_1900)
        .as_ref()
        .map_err(Clone::clone)
}
impl V2SystemsBundle {
    /// No money, equipment, officeholder, or passage right is manufactured here.
    pub fn from_opening_1900() -> Result<Self, String> {
        culture_catalog()?;
        bundle_physical_book()?;
        Ok(Self {
            format: Format::V1,
            tech: tech_v2::TechV2State::from_opening_1900().map_err(|e| format!("{e:?}"))?,
            government: gov_amendments::AmendmentWorld::new(0),
            diplomacy: diplomacy_v2::Ledger::opening()?,
            bargaining: Default::default(),
            events: Default::default(),
            routes: Default::default(),
            intel: Default::default(),
            press: Default::default(),
            organizations: Default::default(),
            holdings: Default::default(),
            faction_slots: Default::default(),
            signed_contacts: Default::default(),
            print_accounts: Default::default(),
            civic_evidence: Default::default(),
        })
    }
    pub fn tech(&self) -> &tech_v2::TechV2State {
        &self.tech
    }
    pub fn tech_mut(&mut self) -> &mut tech_v2::TechV2State {
        &mut self.tech
    }
    pub fn treaties(&self) -> &diplomacy_v2::Ledger {
        &self.diplomacy
    }
    pub fn treaties_mut(&mut self) -> &mut diplomacy_v2::Ledger {
        &mut self.diplomacy
    }
    pub fn government(&mut self) -> &mut gov_amendments::AmendmentWorld {
        &mut self.government
    }
    pub fn bargaining(&mut self) -> &mut character_v2::BargainingBook {
        &mut self.bargaining
    }
    pub fn events(&self) -> &events_v2::Journal {
        &self.events
    }
    pub fn intel(&self) -> &intel_v2::covert::CovertState {
        &self.intel
    }
    pub fn route_facts(&mut self) -> &mut RouteWorld {
        &mut self.routes
    }
    pub fn press(&self) -> &media_v2::press::PressWorld {
        &self.press
    }
    pub fn newsroom(
        &mut self,
    ) -> (
        &mut media_v2::press::PressWorld,
        &mut media_v2::press::PrintAccounts,
    ) {
        (&mut self.press, &mut self.print_accounts)
    }
    pub fn factions_and_assets(&mut self) -> (&mut org_v2::Kernel, &mut org_v2::Holdings) {
        (&mut self.organizations, &mut self.holdings)
    }
    pub fn signed_cultural_contacts(&self) -> &BTreeMap<String, CulturalContact> {
        &self.signed_contacts
    }
    pub fn cultural_catalog(&self) -> Result<&'static culture_v2::catalog::Catalog, String> {
        culture_catalog()
    }
}
mod trade_bridge {
    use super::V2SystemsBundle;
    use crate::{
        character_v2::bargaining_engine as b,
        diplomacy_v2::treaties as treaty,
        intel_v2::covert as i,
        tech_v2::{acquisition as a, diffusion as d, HolderContact},
    };
    use std::collections::BTreeMap;

    /// Trusted host evidence. A principal may sign only for their actual employer.
    /// Pair-specific observations are optional; no faith is inferred from nationality.
    pub struct RecruitmentEvidence {
        pub employer_for_signer: BTreeMap<String, String>,
        pub locations: BTreeMap<String, String>,
        pub sphere_pair: Option<(String, String)>,
        pub faith_pair: Option<(String, String)>,
        pub movement_cleared: bool,
    }

    /// One dated attempt against a particular physical item. Agent and target
    /// presence below are district facts, not guesses from a country label.
    pub struct PaperAttempt {
        pub day: u32,
        pub agent: String,
        pub target: String,
        pub paper: String,
    }
    pub struct PaperDayEvidence {
        pub organization_for_agent: BTreeMap<String, String>,
        pub district_for_holder: BTreeMap<String, String>,
        pub custody_facts: a::Facts,
    }
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PaperDecision {
        Case(i::CaseReceipt),
        Custody(a::Settlement),
    }

    impl V2SystemsBundle {
        /// Apply a directed technology embargo to the matching *inbound
        /// service*, never to domestic trial work, an already-owned machine,
        /// a different process, or a holder who has actually arrived.
        pub fn diffuse_under_treaties(
            &mut self,
            day: u32,
            countries: &BTreeMap<u16, String>,
            rules: &BTreeMap<String, d::Thresholds>,
            ordinary: &d::DaySnapshot,
            holders: &[HolderContact<'_>],
        ) -> Result<d::Discovery, String> {
            let mut tech = self.tech.clone();
            let registry = treaty::Registry::canonical()?;
            for (&key, id) in countries {
                if !registry.sovereigns.contains(id) {
                    return Err(format!("unknown treaty jurisdiction: {id}"));
                }
                tech.bind_country(key, id).map_err(|e| format!("{e:?}"))?;
            }
            let mut input = ordinary.clone();
            for obs in input.events.values_mut() {
                let (from, capacity) = match &mut obs.activity {
                    d::Activity::ImportedPractice {
                        source_country,
                        access: d::ImportedAccess::InboundService { link_capacity },
                        ..
                    } => (*source_country, link_capacity),
                    d::Activity::Encounter(c)
                        if matches!(
                            c.channel,
                            d::ContactChannel::PortTrade | d::ContactChannel::RailCaravan
                        ) =>
                    {
                        (c.from.country, &mut c.link_capacity)
                    }
                    _ => continue,
                };
                if from == obs.at.country {
                    continue;
                }
                let a = countries
                    .get(&from)
                    .ok_or("missing source treaty jurisdiction")?;
                let z = countries
                    .get(&obs.at.country)
                    .ok_or("missing destination treaty jurisdiction")?;
                if self
                    .diplomacy
                    .embargoed(a, z, &treaty::Export::Technology(obs.tech.clone()))
                {
                    *capacity = d::Openness::CLOSED;
                }
            }
            let discovery = tech
                .advance_diffusion(day, rules, &input, holders)
                .map_err(|e| format!("{e:?}"))?;
            self.tech = tech;
            Ok(discovery)
        }

        /// This hiring contract supports one denominated daily salary and an
        /// optional signed office warrant. Other material terms are not silently
        /// translated into wages. A warrant confers no free cash or office.
        pub fn recruit_at_table(
            &mut self,
            facts: &b::TableFacts,
            offer: &b::Offer,
            signatures: &[b::Assent; 2],
            host: &RecruitmentEvidence,
        ) -> Result<b::Agreement, String> {
            let employer = host
                .employer_for_signer
                .get(&facts.issuer)
                .ok_or("signer lacks hiring authority")?;
            let old = self
                .tech
                .acquisitions()
                .staff
                .get(&facts.respondent)
                .ok_or("unknown engineer")?
                .employer
                .clone();
            let culture = super::culture_catalog()?;
            let affinity = |pair: &Option<(String, String)>, faith: bool| -> Result<i16, String> {
                let Some((a, z)) = pair else { return Ok(0) };
                let bp = if faith {
                    culture.faith_affinity_bp(a, z)
                } else {
                    culture.sphere_affinity_bp(a, z)
                };
                // The catalog specifies 5000 bp as the neutral cross-group prior.
                Ok(((i32::from(bp.ok_or("unknown affinity pair")?) - 5000) / 50) as i16)
            };
            let mut f = facts.clone();
            f.cultural_affinity = affinity(&host.sphere_pair, false)?;
            f.religious_affinity = affinity(&host.faith_pair, true)?;
            let mut book = self.bargaining.clone();
            let agreement = book
                .sign(
                    &b::TraitCatalog::bundled().map_err(|e| format!("{e:?}"))?,
                    &f,
                    offer,
                    signatures,
                )
                .map_err(|e| format!("{e:?}"))?
                .clone();
            let mut terms = agreement.reserved.values();
            let salary = terms
                .next()
                .filter(|x| x.kind == b::MaterialKind::Salary)
                .ok_or("one reserved daily salary required")?;
            if terms.next().is_some() {
                return Err("unsupported mixed material terms for hiring".into());
            }
            let position = if let Some(id) = &agreement.promise_id {
                let p = book.promise(id).ok_or("missing signed warrant")?;
                if !matches!(&p.grant, b::Grant::Office(_)) {
                    return Err("not an office warrant".into());
                }
                Some(a::PositionWarrant {
                    promise_id: id.clone(),
                    due_day: p.due_day,
                    daily_value: 0,
                })
            } else {
                None
            };
            let action = a::Action::Recruit {
                engineer: f.respondent.clone(),
                from: old.clone(),
                to: employer.clone(),
            };
            let hire = a::Offer {
                engineer: f.respondent.clone(),
                from: old,
                to: employer.clone(),
                wage: salary.amount,
                shares: None,
                position,
                movement_cleared: host.movement_cleared,
            };
            let settlement = a::Facts {
                day: f.day,
                locations: host.locations.clone(),
                offers: [(agreement.id.clone(), hire)].into(),
                ..Default::default()
            };
            let mut tech = self.tech.clone();
            match tech
                .settle_acquisition(&agreement.id, &action, &settlement)
                .map_err(|e| format!("{e:?}"))?
            {
                a::Settlement::Applied(a::Outcome::Recruited { .. }) => {
                    self.signed_contacts.insert(
                        agreement.id.clone(),
                        super::CulturalContact {
                            spheres: host.sphere_pair.clone(),
                            faiths: host.faith_pair.clone(),
                        },
                    );
                    self.tech = tech;
                    self.bargaining = book;
                    Ok(agreement)
                }
                _ => Err("engineer did not accept the employment transfer".into()),
            }
        }

        /// One daily batch: an inquiry from intel blocks the actual custody action;
        /// otherwise the blueprint registry and its own protection checks decide.
        /// A rejected batch commits neither inquiries nor paper movements.
        pub fn resolve_paper_day(
            &mut self,
            world: &i::WorldDay,
            host: &PaperDayEvidence,
            attempts: &BTreeMap<String, PaperAttempt>,
        ) -> Result<BTreeMap<String, PaperDecision>, String> {
            if host.custody_facts.day != world.day {
                return Err("mixed snapshot dates".into());
            }
            let mut intel = self.intel.clone();
            let mut tech = self.tech.clone();
            intel.advance(world).map_err(|e| format!("{e:?}"))?;
            let mut decisions = BTreeMap::new();
            for (id, attempt) in attempts {
                if attempt.day != world.day || id.is_empty() {
                    return Err("invalid dated paper attempt".into());
                }
                let cell = host
                    .organization_for_agent
                    .get(&attempt.agent)
                    .ok_or("unaffiliated game actor")?;
                let org = world
                    .organizations
                    .get(cell)
                    .ok_or("missing acting organization")?;
                if org.openness_bp >= i::PUBLIC_BP
                    || org.action_marks.missing_paper == 0
                    || [&attempt.agent, &attempt.target]
                        .iter()
                        .any(|holder| host.district_for_holder.get(*holder) != Some(&org.district))
                {
                    return Err("no matching local underground action".into());
                }
                let d = &world.districts[&org.district];
                let out = if i::exposed(org.action_marks, d.invested_points, org.concealment) {
                    let case = intel
                        .case_receipts(&d.investigating_authority)
                        .iter()
                        .rev()
                        .find(|r| r.organization == *cell && r.located_district == org.district)
                        .ok_or("missing inquiry receipt")?;
                    PaperDecision::Case(case.clone())
                } else {
                    let action = a::Action::TakePaper {
                        agent: attempt.agent.clone(),
                        target: attempt.target.clone(),
                        paper: attempt.paper.clone(),
                        concealment: u16::try_from(org.concealment)
                            .map_err(|_| "concealment outside custody scale")?,
                    };
                    // A local event id is scoped to its dated host snapshot.
                    let key = format!("paper-day:{}:{}", world.day, id);
                    PaperDecision::Custody(
                        tech.settle_acquisition(&key, &action, &host.custody_facts)
                            .map_err(|e| format!("{e:?}"))?,
                    )
                };
                decisions.insert(id.clone(), out);
            }
            self.intel = intel;
            self.tech = tech;
            Ok(decisions)
        }
    }
}
pub use trade_bridge::{PaperAttempt, PaperDayEvidence, PaperDecision, RecruitmentEvidence};

/// Daily observed continuity after an enacted revision. Government naming stops counting
/// at its own 30-day threshold; the historical tech catalog separately requires 180 days.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct CivicEvidence(std::collections::BTreeMap<String, CivicStreak>);
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CivicStreak {
    revision: u32,
    days: u32,
    saw_tax: bool,
    saw_payroll: bool,
}

pub struct CivicDay {
    pub regime_firsts: Vec<crate::gov_amendments::RegimeMilestoneFact>,
    pub awareness: Vec<crate::tech_v2::milestones::AwarenessSignal>,
    pub news_dispatched: Vec<String>,
}

impl V2SystemsBundle {
    /// Close the government and milestone day once. Settlement rows are the named
    /// polities' *closed ledger facts*, not budgets or another set of cash postings.
    /// `locations` maps a polity to its observed city/market, not to every city in
    /// the country. Combine any other producers' facts here (not a second daily close).
    /// Dispatching the red milestone never consumes the pending UI comet or prints paper.
    pub fn close_civic_and_milestone_day(
        &mut self,
        day: u32,
        settlements: &std::collections::BTreeMap<String, crate::gov_amendments::DailySettlement>,
        locations: &std::collections::BTreeMap<String, crate::tech_v2::milestones::Origin>,
        other_facts: &[crate::tech_v2::milestones::Observation],
        regimes: &crate::gov_amendments::Catalog,
        milestones: &crate::tech_v2::milestones::MilestoneCatalog,
    ) -> Result<CivicDay, String> {
        use crate::media_v2::press::{Dispatch, Topic};
        use crate::tech_v2::milestones::{Observation, ObservedFact};
        const ID: &str = "constitutional_settlement";
        if other_facts.iter().any(|o| o.fact.id() == ID) {
            return Err("constitutional evidence must come from the government register".into());
        }
        let date = i32::try_from(day).map_err(|_| "day outside milestone range")?;
        let (min_amendments, min_days) = milestones
            .definitions()
            .find_map(|d| match &d.requires {
                ObservedFact::ConstitutionalSettlement {
                    enacted_regime_changing_amendments,
                    consecutive_days_new_regime_in_force,
                } => Some((
                    *enacted_regime_changing_amendments,
                    *consecutive_days_new_regime_in_force,
                )),
                _ => None,
            })
            .ok_or("missing constitutional milestone rule")?;
        // Publish the coupled changes only after *all* subsystem validations succeed.
        let mut government = self.government.clone();
        let regime_firsts = government
            .close_day(day, settlements, regimes)
            .map_err(|e| format!("government close: {e:?}"))?;
        let mut evidence = CivicEvidence::default();
        let mut facts = other_facts.to_vec();
        let already_announced = self
            .tech
            .chronicle()
            .entries()
            .iter()
            .any(|e| e.milestone_id == ID);
        for (polity, row) in settlements {
            let p = government.polity(polity).ok_or("unknown polity")?;
            if row.active_civil_war
                || row.active_rebellion
                || row.tax_due != row.tax_settled
                || row.payroll_due != row.payroll_settled
                || p.history().is_empty()
            {
                continue;
            }
            // Absence, arrears, unrest or a new revision break the streak. A restored
            // mature label alone can never invent the days needed by the tech catalog.
            let revision = u32::try_from(p.history().len()).map_err(|_| "revision out of range")?;
            let previous = self
                .civic_evidence
                .0
                .get(polity)
                .filter(|s| s.revision == revision);
            let verified = CivicStreak {
                revision,
                days: previous.map_or(0, |s| s.days).saturating_add(1),
                saw_tax: row.tax_settled > 0 || previous.is_some_and(|s| s.saw_tax),
                saw_payroll: row.payroll_settled > 0 || previous.is_some_and(|s| s.saw_payroll),
            };
            let eligible = !already_announced
                && verified.days >= min_days
                && revision >= min_amendments
                && verified.saw_tax
                && verified.saw_payroll
                && p.mature_identity()
                    .and_then(|identity| government.firsts().get(&identity.key))
                    .is_some_and(|first| first.origins.get(polity) == Some(&p.clauses()));
            if eligible {
                let origin = locations
                    .get(polity)
                    .ok_or_else(|| format!("missing originating market: {polity}"))?;
                facts.push(Observation {
                    origin: origin.clone(),
                    subject_id: polity.clone(),
                    fact: ObservedFact::ConstitutionalSettlement {
                        enacted_regime_changing_amendments: revision,
                        consecutive_days_new_regime_in_force: verified.days,
                    },
                });
            }
            evidence.0.insert(polity.clone(), verified);
        }
        let mut tech = self.tech.clone();
        let awareness = tech
            .close_milestone_day(date, &facts, milestones)
            .map_err(|e| format!("milestone close: {e:?}"))?;
        let mut press = self.press.clone();
        press
            .advance_to(day.into())
            .map_err(|e| format!("press clock: {e:?}"))?;
        let mut news_dispatched = Vec::new();
        for s in awareness.iter().filter(|s| s.milestone_id == ID) {
            let row = tech
                .chronicle()
                .entries()
                .iter()
                .find(|e| {
                    e.milestone_id == s.milestone_id && e.day == s.day && e.origin == s.origin
                })
                .ok_or("missing confirmed chronicle entry")?;
            let fact_id = format!("milestone:{}", s.milestone_id);
            let dispatch = Dispatch {
                fact_id: fact_id.clone(),
                origin: row.origin.site_id.clone(),
                topic: Topic::RegimeChange,
                headline: row.title.clone(),
            };
            if press
                .submit(&dispatch)
                .map_err(|e| format!("news dispatch: {e:?}"))?
            {
                news_dispatched.push(fact_id);
            }
        }
        // Origin sees the story today; downstream dated links remain in flight.
        press
            .advance_to(day.into())
            .map_err(|e| format!("press arrival: {e:?}"))?;
        self.government = government;
        self.tech = tech;
        self.press = press;
        self.civic_evidence = evidence;
        Ok(CivicDay {
            regime_firsts,
            awareness,
            news_dispatched,
        })
    }

    /// Independent of delivery: charge only the local newspaper's existing paper
    /// and money and credit its printer atomically, using the press module's receipt.
    pub fn publish_local_issue(
        &mut self,
        newsroom: &str,
        story: &str,
        edition: crate::media_v2::press::Edition,
        copies: u32,
    ) -> Result<crate::media_v2::press::Outcome, crate::media_v2::press::Error> {
        self.press
            .publish(&mut self.print_accounts, newsroom, story, edition, copies)
    }
}

/// Deserialize the event journal through its catalogue validator (including duplicate keys).
fn restore_event_journal<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<crate::events_v2::Journal, D::Error> {
    use serde::de::Error;
    #[derive(serde::Deserialize, serde::Serialize)]
    #[serde(deny_unknown_fields)]
    struct Wire {
        #[serde(deserialize_with = "unique_decisions")]
        decisions: std::collections::BTreeMap<String, crate::events_v2::Decision>,
    }
    fn unique_decisions<'a, T: serde::Deserializer<'a>>(
        de: T,
    ) -> Result<std::collections::BTreeMap<String, crate::events_v2::Decision>, T::Error> {
        struct Unique;
        impl<'a> serde::de::Visitor<'a> for Unique {
            type Value = std::collections::BTreeMap<String, crate::events_v2::Decision>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("unique event decisions")
            }
            fn visit_map<M: serde::de::MapAccess<'a>>(
                self,
                mut m: M,
            ) -> Result<Self::Value, M::Error> {
                let mut out = Self::Value::new();
                while let Some((k, v)) = m.next_entry()? {
                    if out.insert(k, v).is_some() {
                        return Err(M::Error::custom("duplicate event decision"));
                    }
                }
                Ok(out)
            }
        }
        de.deserialize_map(Unique)
    }
    let wire = <Wire as serde::Deserialize>::deserialize(d)?;
    let bytes = serde_json::to_vec(&wire).map_err(D::Error::custom)?;
    crate::events_v2::Catalog::embedded()
        .and_then(|c| c.restore_journal(&bytes))
        .map_err(D::Error::custom)
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EventShowdown {
    pub contest: crate::org_v2::showdown::Contest,
    pub split: Option<crate::org_v2::showdown::Split>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EventFactionResult {
    pub receipt: String,
    pub organization: String,
    pub faction: String,
    pub demand: crate::org_v2::showdown::Demand,
    /// Measured after the demand increment, before any reallocation of the roster.
    pub efficiency_bp: u16,
    pub outcome: Option<crate::org_v2::showdown::Outcome>,
}

impl V2SystemsBundle {
    /// Bind a validated native event slot to its stable faction ID once at scenario wiring.
    /// A later reordering of the organization's map cannot redirect an existing slot.
    pub fn bind_event_faction_slot(
        &mut self,
        org: &str,
        slot: u16,
        faction: &str,
    ) -> Result<(), String> {
        if !self
            .organizations
            .get(org)
            .is_some_and(|o| o.factions().contains_key(faction))
        {
            return Err("event slot: unknown organization or faction".into());
        }
        let bindings = self.faction_slots.entry(org.to_owned()).or_default();
        if let Some(old) = bindings.get(&slot) {
            return if old == faction {
                Ok(())
            } else {
                Err("event slot already bound".into())
            };
        }
        if bindings.values().any(|f| f == faction) {
            return Err("faction already bound to another slot".into());
        }
        bindings.insert(slot, faction.to_owned());
        Ok(())
    }

    /// Applies an embedded historical option against an observed regional snapshot. Only
    /// the faction command has a local adapter here: payment and diplomatic proposals
    /// must use their own real settlement paths. The snapshot and identified slot are
    /// provided by the authoritative host, not by a player-supplied option payload.
    ///
    /// All fallible work is staged together: a missing asset observation, invalid
    /// demand, or impossible integer split leaves journal, roster and holdings unchanged.
    pub fn choose_faction_event(
        &mut self,
        snapshot: &crate::events_v2::Snapshot,
        actor: &str,
        event_id: &str,
        option_id: &str,
        confrontation: Option<&EventShowdown>,
    ) -> Result<EventFactionResult, String> {
        use crate::{events_v2 as ev, org_v2::showdown as org};
        // Validate the scope, option, conditions and parent decisions using the same
        // catalogue that reloads the journal; never accept an independently supplied command.
        let catalogue = ev::Catalog::embedded()?;
        struct Commit<'a> {
            bindings:
                &'a std::collections::BTreeMap<String, std::collections::BTreeMap<u16, String>>,
            orgs: &'a mut org::Kernel,
            holdings: &'a mut org::Holdings,
            confrontation: Option<&'a EventShowdown>,
            result: Option<EventFactionResult>,
        }
        impl ev::Settlement for Commit<'_> {
            fn commit(
                &mut self,
                receipt: &str,
                _event: &str,
                _option: &str,
                _actor: &str,
                _day: u32,
                cmd: &ev::Command,
            ) -> Result<(), String> {
                let ev::Command::AdvanceDemand {
                    organization,
                    slot,
                    meter,
                    points,
                } = cmd
                else {
                    return Err("event action requires a different settlement adapter".into());
                };
                let faction = self
                    .bindings
                    .get(organization)
                    .and_then(|m| m.get(slot))
                    .ok_or("unbound event faction slot")?;
                let kind = match meter {
                    ev::Demand::Treatment => org::DemandKind::Treatment,
                    ev::Demand::Power => org::DemandKind::Power,
                };
                // Source event points are on the native 0..100 scale; org_v2 is in basis points.
                let demand =
                    self.orgs
                        .advance(organization, faction, kind, u16::from(*points) * 100)?;
                let efficiency_bp = self
                    .orgs
                    .get(organization)
                    .ok_or("missing organization")?
                    .efficiency_bp();
                let eligible =
                    demand.kind == org::DemandKind::Power && demand.progress_bp == org::FULL;
                let outcome = match (eligible, self.confrontation) {
                    (false, None) => None,
                    (true, Some(ctx)) => Some(self.orgs.showdown(
                        receipt,
                        organization,
                        faction,
                        ctx.contest,
                        ctx.split.as_ref(),
                        self.holdings,
                    )?),
                    (true, None) => return Err("full power demand requires showdown facts".into()),
                    (false, Some(_)) => return Err("premature showdown".into()),
                };
                self.result = Some(EventFactionResult {
                    receipt: receipt.to_owned(),
                    organization: organization.clone(),
                    faction: faction.clone(),
                    demand,
                    efficiency_bp,
                    outcome,
                });
                Ok(())
            }
        }
        let mut orgs = self.organizations.clone();
        let mut holdings = self.holdings.clone();
        let mut journal = self.events.clone();
        let mut adapter = Commit {
            bindings: &self.faction_slots,
            orgs: &mut orgs,
            holdings: &mut holdings,
            confrontation,
            result: None,
        };
        catalogue.choose(
            snapshot,
            &mut journal,
            actor,
            event_id,
            option_id,
            &mut adapter,
        )?;
        let result = adapter.result.ok_or("missing faction event receipt")?;
        // A breakaway moves the claimant out of its old organization's slot; never
        // resolve this former slot against whichever faction happens to sort next.
        if matches!(result.outcome, Some(org::Outcome::Breakaway { .. })) {
            if let Some(slots) = self.faction_slots.get_mut(&result.organization) {
                slots.retain(|_, id| id != &result.faction);
            }
        }
        self.events = journal;
        self.organizations = orgs;
        self.holdings = holdings;
        Ok(result)
    }
}

/// Runtime transport facts supplied by the world, not inferred from a treaty or from a
/// modern country prefix. The audited 1900 physical catalogue is immutable and shared.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteWorld {
    wars: std::collections::BTreeSet<(String, String)>,
    port_authorities: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug)]
pub struct RouteLeg<'a> {
    /// ID in the audited opening catalogue (not a player-supplied mode or distance).
    pub corridor: &'a str,
    /// Reverse the real corridor, keeping both internal and inter-line handling.
    pub reverse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutePurpose {
    /// Tests geometry and active blockades only, NOT a freight booking or right to move units.
    OrdinaryConnection,
    TreatyTransit,
    TreatySupply,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteGate {
    Reachable { gauge_handling_minutes: u64 },
    NotOperating { corridor: String },
    UnknownCorridor { corridor: String },
    Disconnected { corridor: String },
    UnknownPortAuthority { port: String },
    MissingRight { grantor: String },
    Blocked { issuer: String, corridor: String },
}

struct BundleCorridor {
    ends: [String; 2],
    mode: crate::diplomacy_v2::Mode,
    jurisdictions: Option<[String; 2]>,
    gauges: Vec<u16>,
    internal_handling: u16,
}
struct BundlePhysicalBook {
    edges: std::collections::BTreeMap<String, BundleCorridor>,
    excluded: std::collections::BTreeSet<String>,
    ports: std::collections::BTreeSet<String>,
    sovereigns: std::collections::BTreeSet<String>,
}
fn bundle_physical_book() -> Result<&'static BundlePhysicalBook, String> {
    static BOOK: std::sync::OnceLock<Result<BundlePhysicalBook, String>> =
        std::sync::OnceLock::new();
    BOOK.get_or_init(|| {
        use crate::diplomacy_v2::{Mode, Registry};
        use crate::transport_v2::{audit, RAIL_JSON, SEA_JSON};
        #[derive(serde::Deserialize)]
        struct Exclusion {
            id: String,
        }
        #[derive(serde::Deserialize)]
        struct Book<T> {
            edges: Vec<T>,
            excluded: Vec<Exclusion>,
        }
        #[derive(serde::Deserialize)]
        struct Rail {
            id: String,
            path: Vec<String>,
            jurisdictions_1900: [String; 2],
            gauge_mm: Vec<u16>,
            transfer_minutes_model: u16,
        }
        #[derive(serde::Deserialize)]
        struct Sea {
            id: String,
            from_node: String,
            to_node: String,
        }
        // The audit verifies the original books (distances, topology, historical exclusions,
        // provenance, gauges). This projection reads only the fields needed for a query.
        audit(RAIL_JSON, SEA_JSON)?;
        let rails: Book<Rail> = serde_json::from_str(RAIL_JSON).map_err(|e| e.to_string())?;
        let seas: Book<Sea> = serde_json::from_str(SEA_JSON).map_err(|e| e.to_string())?;
        let mut book = BundlePhysicalBook {
            edges: Default::default(),
            ports: Default::default(),
            excluded: rails
                .excluded
                .into_iter()
                .chain(seas.excluded)
                .map(|x| x.id)
                .collect(),
            sovereigns: Registry::canonical()?.sovereigns,
        };
        for e in rails.edges {
            let ends = [
                e.path.first().ok_or("missing first rail node")?.clone(),
                e.path.last().ok_or("missing last rail node")?.clone(),
            ];
            book.edges.insert(
                e.id,
                BundleCorridor {
                    ends,
                    mode: Mode::Land,
                    jurisdictions: Some(e.jurisdictions_1900),
                    gauges: e.gauge_mm,
                    internal_handling: e.transfer_minutes_model,
                },
            );
        }
        for e in seas.edges {
            let ends = [e.from_node, e.to_node];
            book.ports.extend(ends.iter().cloned());
            book.edges.insert(
                e.id,
                BundleCorridor {
                    ends,
                    mode: Mode::Sea,
                    jurisdictions: None,
                    gauges: vec![],
                    internal_handling: 0,
                },
            );
        }
        Ok(book)
    })
    .as_ref()
    .map_err(Clone::clone)
}

impl RouteWorld {
    /// Confirm or clear a war according to authoritative scenario facts. Reversed pairs
    /// identify the same conflict. Declaring a treaty with a blockade does not start a war.
    pub fn set_war(&mut self, a: &str, b: &str, at_war: bool) -> Result<(), String> {
        let nations = &bundle_physical_book()?.sovereigns;
        if a == b || !nations.contains(a) || !nations.contains(b) {
            return Err("war requires two distinct registered sovereigns".into());
        }
        let key = if a < b {
            (a.to_owned(), b.to_owned())
        } else {
            (b.to_owned(), a.to_owned())
        };
        if at_war {
            self.wars.insert(key);
        } else {
            self.wars.remove(&key);
        }
        Ok(())
    }

    /// Sea-book endpoints identify ports but not sovereign grantors. For treaty passage
    /// missing authorities fail closed; never infer them from a modern port ID prefix.
    pub fn set_port_authority(&mut self, port: &str, controller: &str) -> Result<(), String> {
        let book = bundle_physical_book()?;
        if !book.ports.contains(port) || !book.sovereigns.contains(controller) {
            return Err("unknown 1900 port or sovereign".into());
        }
        self.port_authorities.insert(port.into(), controller.into());
        Ok(())
    }
}

impl V2SystemsBundle {
    /// Read-only opening-network query: no dispatch, capacity award, payment or invented
    /// freight link. Land jurisdictions come from the 1900 operating row. All *foreign*
    /// grantors must grant the requested kind of treaty passage. Blockade applies only to
    /// the named traveler, physical corridor, its true mode, and an active war.
    pub fn route_gate(
        &self,
        traveler: &str,
        itinerary: &[RouteLeg<'_>],
        purpose: RoutePurpose,
    ) -> Result<RouteGate, String> {
        use crate::diplomacy_v2::Right;
        use RouteGate::*;
        let physical = bundle_physical_book()?;
        if !physical.sovereigns.contains(traveler) || itinerary.is_empty() {
            return Err("registered traveler and nonempty route required".into());
        }
        let right = match purpose {
            RoutePurpose::OrdinaryConnection => None,
            RoutePurpose::TreatyTransit => Some(Right::Transit),
            RoutePurpose::TreatySupply => Some(Right::Supply),
        };
        let mut previous: Option<&str> = None;
        let mut end_gauge = None;
        let mut minutes: u64 = 0;
        for leg in itinerary {
            let Some(edge) = physical.edges.get(leg.corridor) else {
                return Ok(if physical.excluded.contains(leg.corridor) {
                    NotOperating {
                        corridor: leg.corridor.into(),
                    }
                } else {
                    UnknownCorridor {
                        corridor: leg.corridor.into(),
                    }
                });
            };
            let start = usize::from(leg.reverse);
            if previous.is_some_and(|p| p != edge.ends[start]) {
                return Ok(Disconnected {
                    corridor: leg.corridor.into(),
                });
            }
            previous = Some(&edge.ends[1 - start]);
            for (a, b) in &self.routes.wars {
                let issuer = if a == traveler {
                    b
                } else if b == traveler {
                    a
                } else {
                    continue;
                };
                if self
                    .diplomacy
                    .blocked(issuer, traveler, leg.corridor, edge.mode, true)
                {
                    return Ok(Blocked {
                        issuer: issuer.clone(),
                        corridor: leg.corridor.into(),
                    });
                }
            }
            if let Some(right) = right {
                let grants = match &edge.jurisdictions {
                    Some(pair) => [&pair[0], &pair[1]],
                    None => {
                        let [a, b] = &edge.ends;
                        let Some(ga) = self.routes.port_authorities.get(a) else {
                            return Ok(UnknownPortAuthority { port: a.clone() });
                        };
                        let Some(gb) = self.routes.port_authorities.get(b) else {
                            return Ok(UnknownPortAuthority { port: b.clone() });
                        };
                        [ga, gb]
                    }
                };
                for g in grants {
                    if g != traveler && !self.diplomacy.permits(g, traveler, right) {
                        return Ok(MissingRight { grantor: g.clone() });
                    }
                }
            }
            minutes = minutes
                .checked_add(u64::from(edge.internal_handling))
                .ok_or("handling overflow")?;
            let (first, last) = if leg.reverse {
                (edge.gauges.last(), edge.gauges.first())
            } else {
                (edge.gauges.first(), edge.gauges.last())
            };
            if let (Some(g), Some(&next)) = (end_gauge, first) {
                minutes = minutes
                    .checked_add(u64::from(
                        crate::transport_v2::gauge_transfer_minutes(g, next)
                            .ok_or("unrecognized gauge in audited rail book")?,
                    ))
                    .ok_or("handling overflow")?;
            }
            // A sea crossing interrupts the rail vehicle; do not infer a direct gauge handoff.
            end_gauge = last.copied();
        }
        Ok(Reachable {
            gauge_handling_minutes: minutes,
        })
    }
}

#[cfg(test)]
mod integration_tests;
