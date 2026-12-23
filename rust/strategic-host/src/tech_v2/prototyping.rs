//! Isolated physical trials. The host supplies real, disjoint stocks, crew allocations,
//! completed operating throughput and dated observations. No cash or research bureau
//! can substitute for an input. The output is a knowledge identifier, not equipment.
use super::physical_evidence::{GaugeEvidence, GaugeTrace, OnSiteGauge, TrialSiteProof};
use super::physical_materials::{LotKind, MaterialLots};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const PROJECTS: &str = include_str!("../../../../data/tech_v2/prototypes_1900.json");
const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Domain {
    Industry,
    AgricultureForestry,
    Transport,
    MilitaryIndustry,
    Chemistry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Workshop,
    OperatingUnit,
    Institution,
}

/// What repeated on-site observations actually establish.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completion {
    #[default]
    TransferableKnowledge,
    LocalClothDyeing,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default)]
    pub completion: Completion,
    pub technology_id: String,
    pub title: String,
    pub domain: Domain,
    pub suggested_scale: Scale,
    pub site: String,
    pub tool: String,
    pub skill: String,
    pub min_level: u8,
    pub min_workers: u32,
    /// Per trial, in thousandths of each standard commodity's own unit.
    pub materials: BTreeMap<String, u64>,
    pub labour_hours_per_trial: u32,
    pub minimum_days_per_trial: u32,
    pub repeat_successes: u8,
    pub activity: String,
    pub experience_threshold: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u16,
    projects: Vec<Definition>,
}
#[derive(Deserialize)]
struct GoodsFile {
    commodities: Vec<Good>,
}
#[derive(Deserialize)]
struct Good {
    commodity_id: String,
}

#[derive(Debug)]
pub struct Catalogue(BTreeMap<String, Definition>);
impl Catalogue {
    pub fn built_in() -> Result<Self, String> {
        Self::from_json(PROJECTS)
    }

    /// Preserve the original 29-row catalogue as a distinct input; enable only
    /// the explicitly integrated supplemental trial at the settled host facade.
    pub(super) fn for_host() -> Result<Self,String> {
        use super::prototypes_full_audit::{built_in,Trial};
        let mut c=Self::built_in()?;
        let mut table=built_in()?;
        let p=table.supplemental.remove("ironworks").ok_or("missing furnace definition")?;
        let Trial::Conditional { materials,min_workers,labour_hours_per_trial,minimum_days_per_trial,repeat_successes,.. }=p.trial
            else { return Err("furnace has no trial".into()); };
        let learning=super::learning_audit::Catalog::opening()?;
        let practice=learning.learning_by_doing.iter().find(|r|r.blueprint == p.technology_id)
            .ok_or("missing furnace output rule")?;
        let super::learning_audit::Metric::MetricTonnes {activity,..} = &practice.evidence else {
            return Err("invalid furnace practice".into());
        };
        let def=Definition {
            completion:Completion::TransferableKnowledge,
            technology_id:p.technology_id.clone(),title:p.title,domain:Domain::Industry,
            suggested_scale:Scale::Institution,site:p.site,tool:p.tool,skill:p.skill,min_level:p.min_level,
            min_workers,materials:materials.into_iter().map(|m|(m.good_id,m.milliunits)).collect(),
            labour_hours_per_trial,minimum_days_per_trial,repeat_successes,
            activity:activity.clone(),experience_threshold:u64::from(practice.threshold.get()),
        };
        if c.0.insert(p.technology_id,def).is_some() {return Err("duplicate furnace project".into());}
        Ok(c)
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let goods: GoodsFile = serde_json::from_str(GOODS).map_err(|e| e.to_string())?;
        let count = goods.commodities.len();
        let ids: BTreeSet<_> = goods
            .commodities
            .into_iter()
            .map(|g| g.commodity_id)
            .collect();
        if count != 67 || ids.len() != count {
            return Err("expected 67 distinct standard goods".into());
        }
        let file: File = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if file.version != 1 || file.projects.is_empty() {
            return Err("empty catalogue or unsupported version".into());
        }
        let mut projects = BTreeMap::new();
        for p in file.projects {
            let valid = [&p.technology_id, &p.skill, &p.activity, &p.tool, &p.site]
                .iter()
                .all(|v| {
                    !v.is_empty()
                        && v.bytes()
                            .all(|b| b == b'_' || b.is_ascii_lowercase() || b.is_ascii_digit())
                });
            // A vat with purchased dyestuff verifies a finishing operation, not the
            // upstream chemical process. Omitting the narrow outcome must fail closed.
            if (p.technology_id == "chemical_processing") != (p.completion == Completion::LocalClothDyeing)
                || (p.completion == Completion::LocalClothDyeing && (p.site != "dye_works"
                    || p.tool != "dye_vats" || p.activity != "dyeing_batches"
                    || !p.materials.contains_key("industrial_chemicals")
                    || !p.materials.contains_key("cotton_cloth")))
                || !valid
                || p.title.trim().is_empty()
                || p.repeat_successes < 2
                || p.min_level == 0
                || p.min_workers == 0
                || p.labour_hours_per_trial == 0
                || p.minimum_days_per_trial == 0
                || p.experience_threshold == 0
                || p.materials.is_empty()
            {
                return Err(format!("invalid definition: {}", p.technology_id));
            }
            for (id, amount) in &p.materials {
                if *amount == 0 || !ids.contains(id) {
                    return Err(format!("{}: invalid material {id}", p.technology_id));
                }
            }
            let id = p.technology_id.clone();
            if projects.insert(id.clone(), p).is_some() {
                return Err(format!("duplicate project: {id}"));
            }
        }
        Ok(Self(projects))
    }
    pub fn definitions(&self) -> impl Iterator<Item = &Definition> {
        self.0.values()
    }
    pub fn get(&self, id: &str) -> Option<&Definition> {
        self.0.get(id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Actor {
    IndividualOrWorkshop,
    FactoryOrServiceUnit,
    SyndicateOrGovernment,
}

/// Exactly one site's assigned stock and installed capabilities, never actor-wide cash
/// or a union of capabilities from unrelated sites. Installed equipment is not a consumable.
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Site {
    pub kind: String,
    pub tools: BTreeSet<String>,
    pub stock: BTreeMap<String, u64>,
}

/// Labour supplied by the host for the current day. Pools must represent disjoint
/// assigned crews; do not count the same worker under two qualifications.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Crew {
    pub level: u8,
    pub qualified_workers: u32,
    pub available_hours: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Day {
    number: u32,
    crews: BTreeMap<String, Crew>,
    reported: BTreeMap<String, u64>,
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
struct Trial {
    start: u32,
    hours: u32,
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
struct Attempt {
    // Legacy abrasive runs did not record which stock was abrasive. They may
    // be re-proposed with identified stock, but not silently grandfathered.
    #[serde(default,skip_serializing_if="is_false")]
    charge_scoped: bool,
    consecutive: u8,
    trial: Option<Trial>,
    last_activity: Option<u32>,
    finished: bool,
}
fn is_false(value: &bool) -> bool { !*value }

#[derive(Debug, PartialEq, Eq)]
pub enum Block {
    UnknownProject,
    SealedFeedstock,
    MissingQualifiedMaterial(LotKind),
    InvalidMaterialLot,
    PriorChargeUnverified,
    NoDay,
    NonIncreasingDay,
    NoProposal,
    AlreadyProposed,
    AlreadyComplete,
    WrongSite,
    MissingTool,
    MissingCalibratedReference,
    InvalidTrialSite,
    MissingSkill,
    TooFewWorkers,
    MissingMaterial {
        good: String,
        required: u64,
        available: u64,
    },
    NoAvailableLabour,
    ExcessLabour,
    TrialAlreadyUpdatedToday,
    PrematureObservation,
    NoWorkOrObservation,
    ReversedThroughput,
    UnknownActivity,
    ThroughputOverflow,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observation {
    Passed,
    Failed,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Update {
    InProgress,
    RepeatRequired,
    TrialFailed,
    Verified { technology_id: String },
    LocalPracticeVerified { practice: Completion },
}
#[derive(Debug)]
pub struct Prototyper<'a> {
    catalogue: &'a Catalogue,
    pub actor: Actor,
    // The home site is fixed for the life of an attempt. The host updates only its stock
    // and equipment through the accessors below, not the site's identity.
    site: Site,
    site_proof: TrialSiteProof,
    day: Option<Day>,
    attempts: BTreeMap<String, Attempt>,
    pub(super) material_lots: MaterialLots,
    experience: BTreeMap<String, u64>,
}

impl<'a> Prototyper<'a> {
    pub fn new(catalogue: &'a Catalogue, actor: Actor, site: Site) -> Self {
        Self {
            catalogue,
            actor,
            site,
            site_proof: Default::default(),
            day: None,
            attempts: BTreeMap::new(),
            material_lots: MaterialLots::default(),
            experience: BTreeMap::new(),
        }
    }
    pub fn identify_existing_lot(&mut self, receipt:&str,kind:LotKind,amount:u64) -> Result<(),Block> {
        self.material_lots.insert(receipt,kind,amount,&self.site.stock)
    }
    pub fn stock(&self) -> &BTreeMap<String, u64> {
        &self.site.stock
    }
    /// A raw stock replacement does not preserve the identity of graded lots.
    pub fn stock_mut(&mut self) -> &mut BTreeMap<String, u64> {
        self.material_lots.retire_untracked_stock();
        &mut self.site.stock
    }
    pub fn tools_mut(&mut self) -> &mut BTreeSet<String> {
        &mut self.site.tools
    }

    /// Select the immutable physical address for a site whose old saves only named its kind.
    pub fn bind_site_id(&mut self, site_id: &str) -> Result<(), Block> {
        if site_id.trim().is_empty() || site_id.trim() != site_id
            || self.site_proof.site_id.as_deref().is_some_and(|old| old != site_id) {
            return Err(Block::InvalidTrialSite);
        }
        self.site_proof.site_id = Some(site_id.into());
        Ok(())
    }

    /// Host-only snapshot: an absent instrument can be withdrawn even within the same day.
    pub fn observe_gauge(&mut self, observed: Option<(&OnSiteGauge, &GaugeTrace)>) -> Result<(), Block> {
        let day = self.day.as_ref().ok_or(Block::NoDay)?.number;
        let gauge = observed.map(|(stock, trace)| GaugeEvidence::join(stock, trace)
            .ok_or(Block::MissingCalibratedReference)).transpose()?;
        let next = TrialSiteProof {site_id: self.site_proof.site_id.clone(), gauge};
        if !next.validate() || next.gauge.as_ref().is_some_and(|g| g.inspection_day != day)
            || self.site.kind != "metrology_bench" {
            return Err(Block::MissingCalibratedReference);
        }
        self.site_proof = next;
        Ok(())
    }
    pub fn begin_day(&mut self, number: u32, crews: BTreeMap<String, Crew>) -> Result<(), Block> {
        if self.day.as_ref().is_some_and(|d| number <= d.number) {
            return Err(Block::NonIncreasingDay);
        }
        self.day = Some(Day {
            number,
            crews,
            reported: BTreeMap::new(),
        });
        Ok(())
    }

    fn crew<'b>(site: &Site, proof: &TrialSiteProof, day: &'b Day, p: &Definition) -> Result<&'b Crew, Block> {
        if site.kind != p.site {
            return Err(Block::WrongSite);
        }
        if !site.tools.contains(&p.tool) {
            return Err(Block::MissingTool);
        }
        if p.technology_id == "gauge_blocks" && !proof.permits_gauge(day.number) {
            return Err(Block::MissingCalibratedReference);
        }
        let crew = day
            .crews
            .get(&p.skill)
            .filter(|c| c.level >= p.min_level)
            .ok_or(Block::MissingSkill)?;
        if crew.qualified_workers < p.min_workers {
            return Err(Block::TooFewWorkers);
        }
        Ok(crew)
    }

    fn materials(site: &Site, p: &Definition) -> Result<(), Block> {
        for (good, &required) in &p.materials {
            let available = site.stock.get(good).copied().unwrap_or(0);
            if available < required {
                return Err(Block::MissingMaterial {
                    good: good.clone(),
                    required,
                    available,
                });
            }
        }
        Ok(())
    }

    /// No prospective material or labour is debited. The same prerequisites are
    /// checked again on actual withdrawal; a proposal is not a free reservation.
    pub fn propose(&mut self, id: &str) -> Result<(), Block> {
        if matches!(id,"electrolytic_aluminium" | "stainless_steel") { return Err(Block::SealedFeedstock); }
        let p = self.catalogue.get(id).ok_or(Block::UnknownProject)?;
        let scoped=matches!(id,"abrasive_wheels" | "ironworks");
        if self.attempts.get(id).is_some_and(|s|!scoped || s.charge_scoped || s.finished) {
            return Err(Block::AlreadyProposed);
        }
        let day = self.day.as_ref().ok_or(Block::NoDay)?;
        if Self::crew(&self.site, &self.site_proof, day, p)?.available_hours == 0 {
            return Err(Block::NoAvailableLabour);
        }
        Self::materials(&self.site, p)?;
        self.material_lots.check(p)?;
        if id == "ironworks" && !self.site.tools.contains("blast_furnace_and_blast") { return Err(Block::MissingTool); }
        self.attempts.insert(id.to_owned(), Attempt {charge_scoped:scoped, ..Attempt::default()});
        Ok(())
    }

    /// Feed this site's *cumulative settled units for this activity on this day*.
    /// Replayed daily totals do not manufacture experience. At threshold, open eligible
    /// proposals automatically (in stable ID order), never grant the result itself.
    pub fn record_operation(
        &mut self,
        activity: &str,
        daily_total: u64,
    ) -> Result<Vec<String>, Block> {
        let day = self.day.as_mut().ok_or(Block::NoDay)?;
        if !self.catalogue.definitions().any(|p| p.activity == activity) {
            return Err(Block::UnknownActivity);
        }
        let previous = day.reported.get(activity).copied().unwrap_or(0);
        let increase = daily_total
            .checked_sub(previous)
            .ok_or(Block::ReversedThroughput)?;
        let prior = self.experience.get(activity).copied().unwrap_or(0);
        let total = prior
            .checked_add(increase)
            .ok_or(Block::ThroughputOverflow)?;
        day.reported.insert(activity.into(), daily_total);
        self.experience.insert(activity.into(), total);
        let ids: Vec<_> = self
            .catalogue
            .definitions()
            .filter(|p| p.activity == activity && total >= p.experience_threshold)
            .map(|p| p.technology_id.clone())
            .collect();
        Ok(ids
            .into_iter()
            .filter(|id| self.propose(id).is_ok())
            .collect())
    }

    /// Work a single trial. A new trial consumes a full kit exactly once and draws from
    /// today's remaining crew allocation. Failed trials consume their inputs too. Once
    /// enough hours AND calendar days have elapsed, the host may submit its physical
    /// observation, including failure. No tick or purchase alone implies a success.
    pub fn advance(
        &mut self,
        id: &str,
        hours: u32,
        observation: Option<Observation>,
    ) -> Result<Update, Block> {
        if matches!(id,"electrolytic_aluminium" | "stainless_steel") { return Err(Block::SealedFeedstock); }
        let p = self.catalogue.get(id).ok_or(Block::UnknownProject)?;
        let state = self.attempts.get_mut(id).ok_or(Block::NoProposal)?;
        if matches!(id,"abrasive_wheels"|"ironworks") && !state.finished && !state.charge_scoped {
            return Err(Block::PriorChargeUnverified);
        }
        if state.finished {
            return Err(Block::AlreadyComplete);
        }
        let day = self.day.as_mut().ok_or(Block::NoDay)?;
        // A delayed observation of work posted earlier today does not consume a
        // second kit. Never permit a second independent trial on the same date.
        let report_only = hours == 0 && observation.is_some() && state.trial.is_some();
        if state.last_activity == Some(day.number) && !report_only {
            return Err(Block::TrialAlreadyUpdatedToday);
        }
        let crew = Self::crew(&self.site, &self.site_proof, day, p)?;
        let new_trial = state.trial.is_none();
        if id == "ironworks" && !self.site.tools.contains("blast_furnace_and_blast") { return Err(Block::MissingTool); }
        if new_trial {
            Self::materials(&self.site, p)?;
            self.material_lots.check(p)?;
        }
        let (start, prior) = state
            .trial
            .as_ref()
            .map_or((day.number, 0), |t| (t.start, t.hours));
        if hours == 0 && (new_trial || observation.is_none()) {
            return Err(Block::NoWorkOrObservation);
        }
        if hours > crew.available_hours {
            return Err(Block::NoAvailableLabour);
        }
        if hours > p.labour_hours_per_trial - prior {
            return Err(Block::ExcessLabour);
        }
        let worked = prior + hours;
        let ready = worked == p.labour_hours_per_trial
            && day.number - start >= p.minimum_days_per_trial - 1;
        if observation.is_some() && !ready {
            return Err(Block::PrematureObservation);
        }

        // All failures are above this point. Commit the material and labour legs once.
        if new_trial {
            for (good, amount) in &p.materials {
                *self.site.stock.get_mut(good).expect("validated stock") -= amount;
            }
            self.material_lots.consume(p,&self.site.stock);
        }
        day.crews
            .get_mut(&p.skill)
            .expect("validated crew")
            .available_hours -= hours;
        state.last_activity = Some(day.number);
        match observation {
            None => {
                state.trial = Some(Trial {
                    start,
                    hours: worked,
                });
                Ok(Update::InProgress)
            }
            Some(Observation::Failed) => {
                state.consecutive = 0;
                state.trial = None;
                Ok(Update::TrialFailed)
            }
            Some(Observation::Passed) => {
                state.trial = None;
                state.consecutive += 1;
                if state.consecutive == p.repeat_successes {
                    state.finished = true;
                    Ok(match p.completion {
                        Completion::TransferableKnowledge => Update::Verified {
                            technology_id: p.technology_id.clone(),
                        },
                        Completion::LocalClothDyeing => Update::LocalPracticeVerified {
                            practice: Completion::LocalClothDyeing,
                        },
                    })
                } else {
                    Ok(Update::RepeatRequired)
                }
            }
        }
    }

    /// 100 is reserved for independently repeated observations; paid/unobserved work
    /// can display at most 99. A failed repeat resets the consecutive-success sequence.
    pub fn progress(&self, id: &str) -> Option<u8> {
        let p = self.catalogue.get(id)?;
        let s = self.attempts.get(id)?;
        if s.finished {
            return Some(100);
        }
        let target = u64::from(p.labour_hours_per_trial);
        let done =
            u64::from(s.consecutive) * target + u64::from(s.trial.as_ref().map_or(0, |t| t.hours));
        Some(((done * 100) / (target * u64::from(p.repeat_successes))).min(99) as u8)
    }
}


/// Persistent, owned part of one site's engine. Definitions are immutable build
/// data and are rebound by ID; no replay or re-issuance of consumed inputs.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedTrials {
    actor: Actor,
    site: Site,
    #[serde(default)] // legacy sites have no calibration evidence, never synthesize it
    site_proof: TrialSiteProof,
    day: Option<Day>,
    attempts: BTreeMap<String, Attempt>,
    #[serde(default,skip_serializing_if="MaterialLots::is_empty")]
    pub(super) material_lots: MaterialLots,
    experience: BTreeMap<String, u64>,
}

impl SavedTrials {
    pub(super) fn verified_day(&self, id: &str) -> Option<u32> {
        self.attempts.get(id).filter(|a| a.finished)?.last_activity
    }

    pub(super) fn bind(self, catalogue: &Catalogue) -> Prototyper<'_> {
        let Self {actor, site, site_proof, day, attempts, material_lots, experience} = self;
        Prototyper {catalogue, actor, site, site_proof, day, attempts, material_lots, experience}
    }
    pub(super) fn validate(&self, catalogue: &Catalogue) -> Result<(), String> {
        self.material_lots.validate(&self.site.stock)?;
        let day = self.day.as_ref().map(|d| d.number);
        if !self.site_proof.validate() || self.site_proof.gauge.as_ref().is_some_and(|g|
            self.site.kind != "metrology_bench" || Some(g.inspection_day) > day) {
            return Err("invalid saved calibrated reference".into());
        }
        for (id, a) in &self.attempts {
            let p = catalogue.get(id).ok_or_else(|| format!("unknown trial {id}"))?;
            if day.is_none()
                || a.consecutive > p.repeat_successes
                || a.finished != (a.consecutive == p.repeat_successes)
                || (a.finished && a.trial.is_some())
                || a.last_activity > day
                || (a.consecutive > 0 && a.last_activity.is_none())
                || a.trial.as_ref().is_some_and(|t| t.hours == 0
                    || t.hours > p.labour_hours_per_trial || Some(t.start) > a.last_activity)
            {
                return Err(format!("invalid saved trial {id}"));
            }
        }
        let known = |activity: &str| catalogue.definitions().any(|p| p.activity == activity);
        if self.experience.keys().any(|a| !known(a))
            || self.day.as_ref().is_some_and(|d| d.reported.iter().any(|(a, n)|
                !known(a) || self.experience.get(a).is_none_or(|total| total < n))) {
            return Err("invalid settled operation counters".into());
        }
        Ok(())
    }
}

impl Prototyper<'_> {
    pub(super) fn into_saved(self) -> SavedTrials {
        let Self {actor, site, site_proof, day, attempts, material_lots, experience, ..} = self;
        SavedTrials {actor, site, site_proof, day, attempts, material_lots, experience}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model<'a>(c: &'a Catalogue, id: &str, actor: Actor, kits: u64) -> Prototyper<'a> {
        let d = c.get(id).unwrap();
        let site = Site {
            kind: d.site.clone(),
            tools: [d.tool.clone()].into(),
            stock: d
                .materials
                .iter()
                .map(|(g, q)| (g.clone(), q * kits))
                .collect(),
        };
        Prototyper::new(c, actor, site)
    }
    fn crew(d: &Definition, hours: u32) -> BTreeMap<String, Crew> {
        [(
            d.skill.clone(),
            Crew {
                level: d.min_level,
                qualified_workers: d.min_workers,
                available_hours: hours,
            },
        )]
        .into()
    }
    #[test]
    fn catalogue_deserializes_all_domains_scales_and_references() {
        let c = Catalogue::built_in().unwrap();
        assert_eq!(c.definitions().count(), 29);
        assert_eq!(
            c.definitions()
                .map(|p| p.domain)
                .collect::<BTreeSet<_>>()
                .len(),
            5
        );
        for scale in [Scale::Workshop, Scale::OperatingUnit, Scale::Institution] {
            assert!(c.definitions().any(|p| p.suggested_scale == scale));
        }
        let sources: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../docs/tech_v2_opening_sources.json"
        )).unwrap();
        for def in c.definitions() {
            let row = &sources["projects"][&def.technology_id];
            assert!(row["reference"].as_str().is_some_and(|url| url.starts_with("https://") || url.starts_with("http://")));
            assert!(row["context_year"].as_u64().is_some_and(|year| (1900..=1920).contains(&year)));
        }
    }
    #[test]
    fn all_inputs_exist_in_authoritative_67_goods_and_unknown_or_free_lots_rejected() {
        let c = Catalogue::built_in().unwrap();
        let raw: serde_json::Value = serde_json::from_str(GOODS).unwrap();
        let goods: BTreeSet<_> = raw["commodities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["commodity_id"].as_str().unwrap())
            .collect();
        assert_eq!(goods.len(), 67);
        assert!(c
            .definitions()
            .all(|p| p.materials.keys().all(|g| goods.contains(g.as_str()))));
        let mut bad: serde_json::Value = serde_json::from_str(PROJECTS).unwrap();
        bad["projects"][0]["materials"]["free_gold"] = 1.into();
        assert!(Catalogue::from_json(&bad.to_string())
            .unwrap_err()
            .contains("free_gold"));
        let mut zero: serde_json::Value = serde_json::from_str(PROJECTS).unwrap();
        zero["projects"][0]["materials"]["paper"] = 0.into();
        assert!(Catalogue::from_json(&zero.to_string())
            .unwrap_err()
            .contains("paper"));
    }
    #[test]
    fn rejects_duplicate_projects_single_confirmation_and_empty_materials() {
        let raw: serde_json::Value = serde_json::from_str(PROJECTS).unwrap();
        let mut dup = raw.clone();
        dup["projects"][1] = raw["projects"][0].clone();
        assert!(Catalogue::from_json(&dup.to_string())
            .unwrap_err()
            .contains("duplicate"));
        for (field, value) in [
            ("repeat_successes", serde_json::json!(1)),
            ("materials", serde_json::json!({})),
        ] {
            let mut bad = raw.clone();
            bad["projects"][0][field] = value;
            assert!(Catalogue::from_json(&bad.to_string()).is_err());
        }
    }
    #[test]
    fn wrong_site_missing_tool_or_skill_never_debit_stock() {
        let c = Catalogue::built_in().unwrap();
        let id = "seed_testing";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::SyndicateOrGovernment, 1000);
        let stock = a.stock().clone();
        a.begin_day(1, BTreeMap::new()).unwrap();
        a.site.kind = "wrong".into();
        assert_eq!(a.propose(id), Err(Block::WrongSite));
        a.site.kind = p.site.clone();
        a.tools_mut().clear();
        assert_eq!(a.propose(id), Err(Block::MissingTool));
        a.tools_mut().insert(p.tool.clone());
        assert_eq!(a.propose(id), Err(Block::MissingSkill));
        let mut staff = crew(p, 100);
        staff.get_mut(&p.skill).unwrap().level = 0;
        a.begin_day(2, staff).unwrap();
        assert_eq!(a.propose(id), Err(Block::MissingSkill));
        assert_eq!(a.stock(), &stock);
        assert_eq!(a.progress(id), None);
    }
    #[test]
    fn one_person_can_make_two_paid_repeatable_trials_and_receive_only_id() {
        let c = Catalogue::built_in().unwrap();
        let id = "seed_testing";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::IndividualOrWorkshop, 2);
        a.begin_day(0, crew(p, 2)).unwrap();
        a.propose(id).unwrap();
        assert_eq!(a.progress(id), Some(0));
        assert_eq!(a.advance(id, 2, None), Ok(Update::InProgress));
        assert_eq!(
            a.advance(id, 0, Some(Observation::Passed)),
            Ok(Update::RepeatRequired)
        );
        assert_eq!(a.progress(id), Some(50));
        assert_eq!(
            a.advance(id, 2, Some(Observation::Passed)),
            Err(Block::TrialAlreadyUpdatedToday)
        );
        a.begin_day(1, crew(p, 2)).unwrap();
        assert_eq!(
            a.advance(id, 2, Some(Observation::Passed)),
            Ok(Update::Verified {
                technology_id: id.into()
            })
        );
        assert_eq!(a.progress(id), Some(100));
        assert!(a.stock().values().all(|&v| v == 0));
        assert_eq!(
            a.advance(id, 0, Some(Observation::Passed)),
            Err(Block::AlreadyComplete)
        );
    }
    #[test]
    fn operations_accumulate_only_settled_activity_and_automatically_propose_once() {
        let c = Catalogue::built_in().unwrap();
        let id = "self_aligning_bearings";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::FactoryOrServiceUnit, 2);
        a.begin_day(10, crew(p, 12)).unwrap();
        assert!(a
            .record_operation("medical_transport", 1000)
            .unwrap()
            .is_empty());
        assert!(a.record_operation(&p.activity, 40).unwrap().is_empty());
        assert!(a.record_operation(&p.activity, 40).unwrap().is_empty());
        assert_eq!(
            a.record_operation(&p.activity, 39),
            Err(Block::ReversedThroughput)
        );
        a.begin_day(11, crew(p, 12)).unwrap();
        assert!(a.record_operation(&p.activity, 34).unwrap().is_empty());
        assert_eq!(
            a.record_operation(&p.activity, 35).unwrap(),
            vec![id.to_owned()]
        );
        assert!(a.record_operation(&p.activity, 35).unwrap().is_empty());
        assert_eq!(a.progress(id), Some(0));
        assert_eq!(a.stock()["steel"], p.materials["steel"] * 2);
    }
    #[test]
    fn accumulated_service_experience_waits_for_real_resources() {
        let c = Catalogue::built_in().unwrap();
        let id = "motor_ambulance";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::FactoryOrServiceUnit, 1);
        a.begin_day(1, crew(p, 10)).unwrap();
        a.tools_mut().clear();
        assert!(a
            .record_operation(&p.activity, p.experience_threshold)
            .unwrap()
            .is_empty());
        assert_eq!(a.progress(id), None);
        a.tools_mut().insert(p.tool.clone());
        assert_eq!(
            a.record_operation(&p.activity, p.experience_threshold)
                .unwrap(),
            [id]
        );
    }
    #[test]
    fn mega_project_demands_large_kit_qualified_staff_not_actor_title() {
        let c = Catalogue::built_in().unwrap();
        let id = "synthetic_nitrogen";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::SyndicateOrGovernment, 1);
        a.begin_day(1, crew(p, 96)).unwrap();
        let needed = p.materials["machinery"];
        assert!(needed >= 10_000);
        a.stock_mut().insert("machinery".into(), needed - 1);
        assert_eq!(
            a.propose(id),
            Err(Block::MissingMaterial {
                good: "machinery".into(),
                required: needed,
                available: needed - 1
            })
        );
        a.stock_mut().insert("machinery".into(), needed);
        let mut staff = crew(p, 96);
        staff.get_mut(&p.skill).unwrap().qualified_workers = 1;
        a.begin_day(2, staff).unwrap();
        assert_eq!(a.propose(id), Err(Block::TooFewWorkers));
        // If a private workshop genuinely assembles equivalent resources, the label is no veto.
        let mut private = model(&c, id, Actor::IndividualOrWorkshop, 1);
        private.begin_day(1, crew(p, 96)).unwrap();
        assert_eq!(private.propose(id), Ok(()));
    }
    #[test]
    fn early_observation_is_atomic_and_real_elapsed_days_block_fast_forward_by_spending() {
        let c = Catalogue::built_in().unwrap();
        let id = "self_aligning_bearings";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::FactoryOrServiceUnit, 2);
        a.begin_day(10, crew(p, 30)).unwrap();
        a.propose(id).unwrap();
        let stock = a.stock().clone();
        assert_eq!(a.advance(id, 31, None), Err(Block::NoAvailableLabour));
        assert_eq!(
            a.advance(id, 30, Some(Observation::Passed)),
            Err(Block::PrematureObservation)
        );
        assert_eq!(a.stock(), &stock);
        assert_eq!(a.advance(id, 30, None), Ok(Update::InProgress));
        let used = a.stock().clone();
        a.begin_day(11, crew(p, 0)).unwrap();
        assert_eq!(
            a.advance(id, 0, Some(Observation::Passed)),
            Err(Block::PrematureObservation)
        );
        a.begin_day(12, crew(p, 0)).unwrap();
        assert_eq!(
            a.advance(id, 0, Some(Observation::Passed)),
            Ok(Update::RepeatRequired)
        );
        assert_eq!(a.stock(), &used);
    }
    #[test]
    fn failed_repeat_consumes_inputs_and_requires_two_new_successes() {
        let c = Catalogue::built_in().unwrap();
        let id = "seed_testing";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::IndividualOrWorkshop, 4);
        for (day, obs, progress) in [
            (1, Observation::Passed, 50),
            (2, Observation::Failed, 0),
            (3, Observation::Passed, 50),
            (4, Observation::Passed, 100),
        ] {
            a.begin_day(day, crew(p, 2)).unwrap();
            if day == 1 {
                a.propose(id).unwrap();
            }
            a.advance(id, 2, Some(obs)).unwrap();
            assert_eq!(a.progress(id), Some(progress));
            assert_eq!(
                a.stock()["wheat"],
                u64::from(4 - day) * p.materials["wheat"]
            );
        }
    }
    #[test]
    fn changing_stock_or_equipment_after_proposal_cannot_bypass_recheck() {
        let c = Catalogue::built_in().unwrap();
        let id = "seed_testing";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::IndividualOrWorkshop, 1);
        a.begin_day(1, crew(p, 2)).unwrap();
        a.propose(id).unwrap();
        a.stock_mut().remove("wheat");
        let before = a.stock().clone();
        assert!(matches!(
            a.advance(id, 1, None),
            Err(Block::MissingMaterial { .. })
        ));
        assert_eq!(a.stock(), &before);
        a.stock_mut().insert("wheat".into(), p.materials["wheat"]);
        a.tools_mut().clear();
        assert_eq!(a.advance(id, 1, None), Err(Block::MissingTool));
        a.tools_mut().insert(p.tool.clone());
        assert_eq!(a.advance(id, 1, None), Ok(Update::InProgress));
        assert_eq!(a.begin_day(1, crew(p, 500)), Err(Block::NonIncreasingDay));
        a.begin_day(2, crew(p, 1)).unwrap();
        assert_eq!(
            a.advance(id, 1, Some(Observation::Passed)),
            Ok(Update::RepeatRequired)
        );
        assert!(a.stock().values().all(|&v| v == 0));
    }
    #[test]
    fn concurrent_proposals_cannot_double_spend_same_crew_or_kit() {
        let mut j: serde_json::Value = serde_json::from_str(PROJECTS).unwrap();
        let mut twin = j["projects"][0].clone();
        twin["technology_id"] = "other_length_check".into();
        j["projects"].as_array_mut().unwrap().push(twin);
        let c = Catalogue::from_json(&j.to_string()).unwrap();
        let id = "metric_standards";
        let p = c.get(id).unwrap();
        let mut a = model(&c, id, Actor::IndividualOrWorkshop, 1);
        a.begin_day(0, crew(p, 2)).unwrap();
        a.propose(id).unwrap();
        a.propose("other_length_check").unwrap();
        a.advance(id, 2, Some(Observation::Passed)).unwrap();
        assert!(matches!(
            a.advance("other_length_check", 2, None),
            Err(Block::MissingMaterial { .. })
        ));
        for (g, q) in &p.materials {
            a.stock_mut().insert(g.clone(), *q);
        }
        assert_eq!(
            a.advance("other_length_check", 2, None),
            Err(Block::NoAvailableLabour)
        );
        assert_eq!(a.stock(), &p.materials);
    }
}
