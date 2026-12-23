//! Deterministic, host-independent technology section. A fact reported here
//! does not post a payment, manufacture a machine or advance the simulation clock.
pub mod acquisition;
pub mod physical_materials;
pub mod blueprints;
pub mod catalog_audit;
pub mod chronicle_audit;
pub mod diffusion;
pub mod learning_audit;
pub mod milestones;
pub mod opening_loader;
pub mod pm_expansion_audit;
pub mod prototypes_full_audit;
pub mod sealed_audit;
#[cfg(test)]
mod physics_sanity_audit;
pub mod prototyping;
pub mod physical_evidence;
pub mod ui_viewmodel;

use blueprints::{BlueprintError, BlueprintRegistry, HolderKind};
use diffusion::{
    Activity, DaySnapshot, Diffusion, Discovery, Observation, Site, Thresholds, Transfer,
};
use milestones::{
    AwarenessSignal, ChronicleLog, MilestoneCatalog, MilestoneCometEvent, MilestoneObserver,
};
use prototyping::{Actor, Block, Catalogue, Crew, Prototyper, SavedTrials, Update};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

pub const SCHEMA_VERSION: u16 = 3;
fn catalog() -> Result<&'static Catalogue, CoreError> {
    static CATALOG: OnceLock<Result<Catalogue, String>> = OnceLock::new();
    CATALOG
        .get_or_init(Catalogue::for_host)
        .as_ref()
        .map_err(|s| CoreError::Invalid(s.clone()))
}

#[derive(Debug, PartialEq, Eq)]
pub enum CoreError {
    Invalid(String),
    Trial(Block),
    Blueprint(BlueprintError),
    Diffusion(diffusion::StepError),
}
impl From<Block> for CoreError {
    fn from(b: Block) -> Self {
        Self::Trial(b)
    }
}
impl From<BlueprintError> for CoreError {
    fn from(b: BlueprintError) -> Self {
        Self::Blueprint(b)
    }
}
impl From<diffusion::StepError> for CoreError {
    fn from(b: diffusion::StepError) -> Self {
        Self::Diffusion(b)
    }
}

/// Evidence for path 3 is checked against actual custody or the person's retained
/// knowledge, not against an offer. The host attests physical presence at this
/// locality for this day; a holder cannot be at two distinct sites that day.
#[derive(Clone, Copy)]
pub enum HolderEvidence<'a> {
    Engineer,
    Paper(&'a str),
}
pub struct HolderContact<'a> {
    pub event_id: u64,
    pub at: Site,
    pub technology: &'a str,
    pub holder: &'a str,
    pub evidence: HolderEvidence<'a>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive<Book = acquisition::AcquisitionBook, Legs = physical_evidence::UsedLegs, Services = opening_loader::LocalServices> {
    version: u16,
    // Crosswalk, not a guessed parse of a world country or display label.
    countries: BTreeMap<u16, String>,
    // Stable inventor/organization ID -> site, settled work, active proposals.
    trials: BTreeMap<String, SavedTrials>,
    blueprints: BlueprintRegistry,
    // Static geographic facts, not holder-owned portable knowledge.
    local_services: Services,
    diffusion: Diffusion,
    milestones: MilestoneObserver,
    // Appended chronologically; same-day comets arrive sorted by milestone ID.
    pending_comets: Vec<MilestoneCometEvent>,
    // Same save boundary as custody: neither receipts nor job changes can replay independently.
    acquisition: Book,
    ship_legs: Legs,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TechV2State(#[serde(deserialize_with = "checked_archive")] Archive);

fn checked_archive<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Archive, D::Error> {
    use serde::de::Error;
    let wire = Archive::<Option<acquisition::AcquisitionBook>, Option<physical_evidence::UsedLegs>, Option<opening_loader::LocalServices>>::deserialize(d)?;
    let (acquisition, mut ship_legs) = match (wire.version, wire.acquisition, wire.ship_legs) {
        // The pre-integration v1 had no acquisition journal. Migrate only that
        // shape; never silently reset a missing journal in a current save.
        (1, None, None) => (Default::default(), Default::default()),
        (2, Some(book), None) => (book, Default::default()),
        (SCHEMA_VERSION, Some(book), Some(legs)) => (book, legs),
        _ => {
            return Err(D::Error::custom(
                "incompatible technology section or missing receipt journal",
            ))
        }
    };
    ship_legs.rebuild_indexes().map_err(D::Error::custom)?;
    for (person, job) in &acquisition.staff {
        if wire.blueprints.kind(person) != Ok(HolderKind::Person)
            || wire.blueprints.kind(&job.employer) != Ok(HolderKind::OrganizationWarehouse)
        {
            return Err(D::Error::custom(
                "unregistered employment in acquisition book",
            ));
        }
    }
    let local_services = match (wire.version, wire.local_services) {
        (1 | 2, None) => opening_loader::LocalServices::new(),
        (SCHEMA_VERSION, Some(services)) => services,
        _ => return Err(D::Error::custom("incompatible or missing local service index")),
    };
    opening_loader::checked_site_services(&local_services).map_err(D::Error::custom)?;
    let a = Archive {
        version: SCHEMA_VERSION,
        countries: wire.countries,
        trials: wire.trials,
        blueprints: wire.blueprints,
        local_services,
        diffusion: wire.diffusion,
        milestones: wire.milestones,
        pending_comets: wire.pending_comets,
        acquisition,
        ship_legs,
    };
    let mut names = BTreeSet::new();
    for id in a.countries.values() {
        if id.trim().is_empty() || id.trim() != id || !names.insert(id) {
            return Err(D::Error::custom("invalid country crosswalk"));
        }
    }
    let catalogue = catalog().map_err(|e| D::Error::custom(format!("{e:?}")))?;
    let mut assigned_lots=BTreeSet::new();
    for (holder, q) in &a.trials {
        if !q.material_lots.ids().all(|id|assigned_lots.insert(id)) {
            return Err(D::Error::custom("identified trial lot assigned twice"));
        }
        a.blueprints.kind(holder).map_err(D::Error::custom)?;
        q.validate(catalogue).map_err(D::Error::custom)?;
    }
    let history = a.milestones.chronicle().entries();
    let mut previous = None;
    for c in &a.pending_comets {
        let key = (c.day, c.milestone_id.as_str());
        let found = history
            .binary_search_by_key(&key, |e| (e.day, e.milestone_id.as_str()))
            .ok()
            .map(|i| &history[i]);
        if previous.is_some_and(|p| p >= key)
            || !found.is_some_and(|e| {
                e.origin == c.origin
                    && e.color == c.color
                    && e.title == c.title
                    && e.summary == c.chronicle_summary
            })
        {
            return Err(D::Error::custom("unmatched or unordered pending comet"));
        }
        previous = Some(key);
    }
    Ok(a)
}

impl Default for TechV2State {
    fn default() -> Self {
        Self(Archive {
            version: SCHEMA_VERSION,
            countries: BTreeMap::new(),
            trials: BTreeMap::new(),
            blueprints: BlueprintRegistry::default(),
            local_services: BTreeMap::new(),
            diffusion: Diffusion::default(),
            milestones: MilestoneObserver::default(),
            pending_comets: Vec::new(),
            acquisition: Default::default(),
            ship_legs: Default::default(),
        })
    }
}

impl TechV2State {
    /// New scenario only. The source owns organizations and physical papers, not
    /// persons, authority grants, numeric diffusion IDs or world-first events.
    /// Restore via Deserialize instead of reseeding a live archive.
    pub fn from_opening_1900() -> Result<Self, CoreError> {
        Self::audit_definitions()?;
        let opening =
            opening_loader::load_opening().map_err(|e| CoreError::Invalid(e.to_string()))?;
        let mut state = Self::default();
        state.0.blueprints = opening.registry;
        state.0.local_services = opening.coverage.into_iter()
            .filter(|(_, c)| !c.site_services.is_empty())
            .map(|(p, c)| (p, c.site_services)).collect();
        Ok(state)
    }

    /// Local availability at precisely this institution; not permission to teach,
    /// copy, open a second hospital or claim a bed without staff and supplies.
    pub fn has_local_service(&self, polity: &str, site: &opening_loader::SiteService) -> bool {
        self.0.local_services.get(polity).is_some_and(|v| v.contains(site))
    }

    /// Authority and observations are host-owned snapshots, never client toggles.
    pub fn build_personal_view(
        &self,
        person: &str,
        facts: &ui_viewmodel::PerspectiveFacts,
    ) -> Result<ui_viewmodel::PersonalTechView, CoreError> {
        ui_viewmodel::PersonalTechView::build(self, person, facts).map_err(CoreError::Invalid)
    }

    pub fn acquisitions(&self) -> &acquisition::AcquisitionBook {
        &self.0.acquisition
    }

    /// Load a verified existing employment once. A subsequent recruitment is a
    /// settled action, not another bootstrap that overwrites an existing job.
    pub fn register_employment(
        &mut self,
        person: &str,
        job: acquisition::Job,
    ) -> Result<(), acquisition::Error> {
        if self.0.blueprints.kind(person)? != HolderKind::Person
            || self.0.blueprints.kind(&job.employer)? != HolderKind::OrganizationWarehouse
        {
            return Err(acquisition::Error::WrongParty);
        }
        match self.0.acquisition.staff.entry(person.into()) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(job);
                Ok(())
            }
            std::collections::btree_map::Entry::Occupied(_) => {
                Err(acquisition::Error::DuplicateSettlement)
            }
        }
    }

    /// Route all four transactions against the sole live registry, never a stale seed.
    pub fn settle_acquisition(
        &mut self,
        key: &str,
        action: &acquisition::Action,
        facts: &acquisition::Facts,
    ) -> Result<acquisition::Settlement, acquisition::Error> {
        self.0
            .acquisition
            .settle(key, action, facts, &mut self.0.blueprints)
    }

    /// Validate both historical catalogs, the full PM bridge and its proposed rows.
    /// A proposed/blocked PM does not become live as a result of this audit.
    pub fn audit_definitions() -> Result<catalog_audit::AuditCounts, CoreError> {
        catalog()?;
        MilestoneCatalog::historical().map_err(CoreError::Invalid)?;
        let counts =
            catalog_audit::audit_catalog(catalog_audit::BRIDGE).map_err(CoreError::Invalid)?;
        // load() validates exact identity, prerequisites, object and commodity IDs
        // for the proposed subset against the same checked-in bridge and market.
        let expansion = pm_expansion_audit::load().map_err(CoreError::Invalid)?;
        if expansion.len() != counts.proposed_rows {
            return Err(CoreError::Invalid(
                "PM bridge/expansion count mismatch".into(),
            ));
        }
        Ok(counts)
    }
    /// Live paid furnace output feeds only the Prototyper throughput
    /// opportunity index. No test charge, laboratory qualification, or
    /// successful trial is created by this production receipt.
    pub(crate) fn record_furnace_work(&mut self, holder: &str, country: &str, day: u32,
        activity: &str, tonnes: u64,
    ) -> Result<(), CoreError> {
        if self.0.blueprints.kind(holder).is_err() {
            self.0.blueprints.register_holder(holder, HolderKind::OrganizationWarehouse, country)?;
        }
        if !self.0.trials.contains_key(holder) {
            let site = prototyping::Site { kind: "ironworks".to_owned(),
                tools: BTreeSet::from(["furnace_plant".to_owned(), "blast_furnace_and_blast".to_owned()]),
                stock: BTreeMap::new() };
            self.open_trials(holder, Actor::SyndicateOrGovernment, site)?;
        }
        self.begin_trial_day(holder, day, BTreeMap::new())?;
        self.record_operation(holder, activity, tonnes)?;
        Ok(())
    }

    pub fn blueprints(&self) -> &BlueprintRegistry {
        &self.0.blueprints
    }
    pub fn blueprints_mut(&mut self) -> &mut BlueprintRegistry {
        &mut self.0.blueprints
    }
    pub(crate) fn attest_local_practice(&mut self, at: Site, tech: &str) {
        self.0.diffusion.seed_existing(at, tech);
    }
    pub(crate) fn matches_countries<'a>(&self, expected: impl Iterator<Item = (u16, &'a str)>) -> bool {
        let mut actual = self.0.countries.iter();
        for (number, name) in expected {
            if !actual.next().is_some_and(|(&i, id)| i == number && id.as_str() == name) {
                return false;
            }
        }
        actual.next().is_none()
    }
    pub(crate) fn closed_on(&self, day: Option<u32>) -> bool {
        self.0.diffusion.last_closed_day() == day
            && self.0.milestones.last_closed_day().map(|v| v as u32) == day
    }
    pub fn diffusion(&self) -> &Diffusion {
        &self.0.diffusion
    }
    pub fn chronicle(&self) -> &ChronicleLog {
        self.0.milestones.chronicle()
    }
    pub fn pending_comets(&self) -> &[MilestoneCometEvent] {
        &self.0.pending_comets
    }
    pub fn take_comets(&mut self) -> Vec<MilestoneCometEvent> {
        std::mem::take(&mut self.0.pending_comets)
    }

    pub fn bind_country(&mut self, numeric: u16, stable: &str) -> Result<(), CoreError> {
        if self
            .0
            .countries
            .get(&numeric)
            .is_some_and(|id| id == stable)
        {
            return Ok(());
        }
        if stable.is_empty()
            || stable.trim() != stable
            || self.0.countries.contains_key(&numeric)
            || self.0.countries.values().any(|id| id == stable)
        {
            return Err(CoreError::Invalid(
                "invalid or conflicting country binding".into(),
            ));
        }
        self.0.countries.insert(numeric, stable.into());
        Ok(())
    }
    pub fn open_trials(
        &mut self,
        holder: &str,
        actor: Actor,
        site: prototyping::Site,
    ) -> Result<(), CoreError> {
        self.0.blueprints.kind(holder)?;
        if self.0.trials.contains_key(holder) {
            return Err(CoreError::Invalid("trial site already open".into()));
        }
        self.0.trials.insert(
            holder.into(),
            Prototyper::new(catalog()?, actor, site).into_saved(),
        );
        Ok(())
    }
    fn load_trials(&self, holder: &str) -> Result<Prototyper<'static>, CoreError> {
        Ok(self
            .0
            .trials
            .get(holder)
            .ok_or_else(|| CoreError::Invalid("unknown trial site".into()))?
            .clone()
            .bind(catalog()?))
    }
    fn edit_trials<T>(
        &mut self,
        holder: &str,
        edit: impl FnOnce(&mut Prototyper<'_>) -> Result<T, Block>,
    ) -> Result<T, CoreError> {
        let mut engine = self.load_trials(holder)?;
        let outcome = edit(&mut engine)?;
        self.0.trials.insert(holder.into(), engine.into_saved());
        Ok(outcome)
    }
    pub fn begin_trial_day(
        &mut self,
        holder: &str,
        day: u32,
        crews: BTreeMap<String, Crew>,
    ) -> Result<(), CoreError> {
        self.edit_trials(holder, |e| e.begin_day(day, crews))
    }
    pub fn propose(&mut self, holder: &str, technology: &str) -> Result<(), CoreError> {
        self.edit_trials(holder, |e| e.propose(technology))
    }
    pub fn record_operation(
        &mut self,
        holder: &str,
        activity: &str,
        daily_settled: u64,
    ) -> Result<Vec<String>, CoreError> {
        self.edit_trials(holder, |e| e.record_operation(activity, daily_settled))
    }
    pub(crate) fn verified_trial_day(&self, holder: &str, tech: &str) -> Option<u32> {
        self.0.trials.get(holder)?.verified_day(tech)
    }

    pub fn trial_progress(&self, holder: &str, technology: &str) -> Result<Option<u8>, CoreError> {
        Ok(self.load_trials(holder)?.progress(technology))
    }
    /// The caller supplies the stable physical item ID to use *on completion*.
    /// Stage the local trial and, only on verification, its two outputs. Any
    /// rejected publication leaves materials, hours, attempts and custody unchanged.
    pub fn advance_trial(
        &mut self,
        holder: &str,
        tech: &str,
        hours: u32,
        observed: Option<prototyping::Observation>,
        paper_id: &str,
    ) -> Result<Update, CoreError> {
        let mut engine = self.load_trials(holder)?;
        let update = engine.advance(tech, hours, observed)?;
        if let Update::Verified { technology_id } = &update {
            let (_, stable_id) = catalog_audit::verified_trial_result(technology_id)
                .map_err(CoreError::Invalid)?;
            self.0
                .blueprints
                .publish_invention(holder, stable_id, paper_id)?;
        }
        self.0.trials.insert(holder.into(), engine.into_saved());
        Ok(update)
    }

    /// Paths 1/2/4 use the host's settled local observations. Only the checked
    /// holdings adapter may supply path 3; duplicate fact IDs abort the whole day.
    pub fn advance_diffusion(
        &mut self,
        day: u32,
        rules: &BTreeMap<String, Thresholds>,
        ordinary: &DaySnapshot,
        holders: &[HolderContact<'_>],
    ) -> Result<Discovery, CoreError> {
        if ordinary
            .events
            .values()
            .any(|o| matches!(o.activity, Activity::Acquired(_)))
        {
            return Err(CoreError::Invalid(
                "holder evidence must be checked against custody".into(),
            ));
        }
        let mut snapshot = ordinary.clone();
        let mut whereabouts = BTreeMap::new();
        for h in holders {
            if whereabouts
                .insert(h.holder, h.at)
                .is_some_and(|s| s != h.at)
            {
                return Err(CoreError::Invalid("holder observed at two sites".into()));
            }
            let country = self
                .0
                .countries
                .get(&h.at.country)
                .ok_or_else(|| CoreError::Invalid("unbound country".into()))?;
            let k = self
                .0
                .blueprints
                .knowledge_eligibility(h.holder, country, h.technology)?;
            let transfer = match h.evidence {
                HolderEvidence::Engineer
                    if k.retained_knowledge
                        && self.0.blueprints.kind(h.holder)? == HolderKind::Person =>
                {
                    Transfer::EngineerArrived {
                        knows_process: true,
                    }
                }
                HolderEvidence::Paper(id) if k.legible_copies.contains(id) => {
                    Transfer::CopyInCustody { legible: true }
                }
                _ => {
                    return Err(CoreError::Invalid(
                        "missing local holder or legible copy".into(),
                    ))
                }
            };
            if snapshot
                .events
                .insert(
                    h.event_id,
                    Observation {
                        at: h.at,
                        tech: h.technology.into(),
                        activity: Activity::Acquired(transfer),
                    },
                )
                .is_some()
            {
                return Err(CoreError::Invalid("duplicate diffusion event".into()));
            }
        }
        Ok(self.0.diffusion.advance(day, rules, &snapshot)?)
    }
    /// Record pre-scenario firsts silently; nothing is queued for replay.
    pub fn seed_history(
        &mut self,
        day: i32,
        facts: &[milestones::Observation],
        definitions: &MilestoneCatalog,
    ) -> Result<(), CoreError> {
        self.0
            .milestones
            .seed_history(day, facts, definitions)
            .map_err(CoreError::Invalid)
    }
    /// Effects deliberately limited to this observer and the presentation queue.
    pub fn close_milestone_day(
        &mut self,
        day: i32,
        facts: &[milestones::Observation],
        definitions: &MilestoneCatalog,
    ) -> Result<Vec<AwarenessSignal>, CoreError> {
        let bulletin = self
            .0
            .milestones
            .close_day(day, facts, definitions)
            .map_err(CoreError::Invalid)?;
        self.0.pending_comets.extend(bulletin.comets);
        Ok(bulletin.signals)
    }
}

#[cfg(test)]
mod integration_tests;

#[cfg(test)]
mod complete_tests;
