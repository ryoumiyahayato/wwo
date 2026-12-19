//! Presentation contracts, not a technology tree or a second world state.
//! The host supplies current authority and addressed, already-observed evidence.
//! Rebuild a personal page on a relevant state/authority change, never on a render
//! tick. Send only the returned DTO, never the archive or the host facts, to a client.

use super::{
    blueprints::{BlueprintItem, Custody, HolderKind, KnowledgeRecord, PaperCondition},
    milestones::{Category, ChronicleLog, CometColor, MilestoneCatalog, Origin},
    prototyping::{Crew, Definition, Site},
    TechV2State,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Input from authoritative organization control and observation logs, never
/// client-supplied visibility toggles. Co-location and nationality grant nothing.
#[derive(Default)]
pub struct PerspectiveFacts {
    /// Person ID -> organizations they actually control, not all their employers.
    pub controlled: BTreeMap<String, BTreeSet<String>>,
    /// Recipient ID -> facts delivered to that person/organization.
    pub evidence: BTreeMap<String, BTreeSet<ObservedClue>>,
}

/// The only external detail allowed through is the observed subject. A market
/// record names the finished good (not its recipe, inventor or project). A
/// report names only its attested topic. There is no general payload, future
/// tech catalogue, project status, or hidden count to pass on accidentally.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "observation_kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObservedClue {
    MarketProduct {
        day: i32,
        market_id: String,
        good_id: String,
    },
    Intelligence {
        day: i32,
        observed_organization: String,
        reported_subject: String,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonalTechView {
    pub person_id: String,
    pub holders: BTreeMap<String, HolderView>,
    pub observed_clues: BTreeSet<ObservedClue>,
}

#[derive(Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolderView {
    pub knowledge: BTreeSet<KnowledgeRecord>,
    pub papers: BTreeMap<String, PaperView>,
    pub active_trials: BTreeMap<String, TrialView>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperView {
    pub technology_id: String,
    pub condition: PaperCondition,
    /// Physically in the organization's custody, not a freely usable copy.
    pub impounded: bool,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialView {
    pub title: String,
    pub progress: u8,
    pub consecutive_passes: u8,
    pub required_passes: u8,
    pub current_attempt_hours: u32,
    pub required_hours_per_attempt: u32,
    pub current_attempt_started: Option<u32>,
    pub minimum_days_per_attempt: u32,
    pub gaps: Vec<TrialGap>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrialGap {
    IdentifiedLot { required: super::physical_materials::LotKind },
    UnverifiedPriorCharge,
    Site {
        required: String,
    },
    Material {
        good_id: String,
        missing: u64,
    },
    Tool {
        required: String,
    },
    Skill {
        skill: String,
        required_level: u8,
        current_level: Option<u8>,
    },
    Workers {
        skill: String,
        missing: u32,
    },
    NoAssignedHours {
        skill: String,
    },
}

// Only these two opaque domain sections lack item/attempt enumerators at the
// pinned base. Read their existing serde contracts internally, rather than
// inventing allocations/ownership or serializing the whole TechV2State.
// Missing required fields fail closed; extra unrelated archive fields are ignored.
#[derive(Deserialize)]
struct HoldingsPage {
    version: u16,
    holders: BTreeMap<String, ArchivedHolder>,
    items: BTreeMap<String, BlueprintItem>,
}
#[derive(Deserialize)]
struct ArchivedHolder {
    knowledge: BTreeSet<KnowledgeRecord>,
}
#[derive(Deserialize)]
struct TrialPage {
    #[serde(default)]
    material_lots: super::physical_materials::MaterialLots,
    site: Site,
    day: Option<AssignedDay>,
    attempts: BTreeMap<String, ActiveRecord>,
}
#[derive(Deserialize)]
struct AssignedDay {
    crews: BTreeMap<String, Crew>,
}
#[derive(Deserialize)]
struct ActiveRecord {
    #[serde(default)]
    charge_scoped: bool,
    consecutive: u8,
    trial: Option<Work>,
    finished: bool,
}
#[derive(Deserialize)]
struct Work {
    start: u32,
    hours: u32,
}

fn read_section<T: serde::de::DeserializeOwned>(s: &impl Serialize) -> Result<T, String> {
    // Do not expose parse input, unknown IDs or domain diagnostics to the viewer.
    serde_json::to_vec(s)
        .and_then(|b| serde_json::from_slice(&b))
        .map_err(|_| "incompatible technology presentation source".into())
}

impl PersonalTechView {
    pub fn build(
        state: &TechV2State,
        person: &str,
        facts: &PerspectiveFacts,
    ) -> Result<Self, String> {
        let registry = state.blueprints();
        if registry.kind(person).ok() != Some(HolderKind::Person) {
            return Err("no player perspective".into());
        }
        let mut holders = BTreeMap::from([(person.to_owned(), HolderView::default())]);
        for org in facts.controlled.get(person).into_iter().flatten() {
            // Never upgrade another person to a controlled archive.
            if registry.kind(org).ok() == Some(HolderKind::OrganizationWarehouse) {
                holders.insert(org.clone(), HolderView::default());
            }
        }
        let mut holdings: HoldingsPage = read_section(registry)?;
        if holdings.version != super::blueprints::BLUEPRINT_SCHEMA_VERSION {
            return Err("unsupported holdings version".into());
        }
        let mut clues = BTreeSet::new();
        for (id, view) in &mut holders {
            if let Some(delivered) = facts.evidence.get(id) {
                clues.extend(delivered.iter().cloned());
            }
            view.knowledge = holdings
                .holders
                .remove(id)
                .ok_or("incompatible holder index")?
                .knowledge;
            if let Some(saved) = state.0.trials.get(id) {
                let section: TrialPage = read_section(saved)?;
                let catalog = super::catalog().map_err(|_| "invalid prototype catalog")?;
                let engine = saved.clone().bind(catalog);
                for (tech, attempt) in &section.attempts {
                    if attempt.finished {
                        continue;
                    }
                    let def = catalog.get(tech).ok_or("unknown owned prototype")?;
                    view.active_trials.insert(
                        tech.clone(),
                        TrialView {
                            title: def.title.clone(),
                            progress: engine.progress(tech).ok_or("missing owned attempt")?,
                            consecutive_passes: attempt.consecutive,
                            required_passes: def.repeat_successes,
                            current_attempt_hours: attempt.trial.as_ref().map_or(0, |w| w.hours),
                            required_hours_per_attempt: def.labour_hours_per_trial,
                            current_attempt_started: attempt.trial.as_ref().map(|w| w.start),
                            minimum_days_per_attempt: def.minimum_days_per_trial,
                            gaps: readiness_gaps(def, &section, attempt),
                        },
                    );
                }
            }
        }
        for (paper, item) in holdings.items {
            let (owner, impounded) = match item.custody {
                Custody::Held { holder_id } => (holder_id, false),
                Custody::Impounded { warehouse_id } => (warehouse_id, true),
                Custody::Lost { .. } => continue,
            };
            if let Some(owned) = holders.get_mut(&owner) {
                owned.papers.insert(
                    paper,
                    PaperView {
                        technology_id: item.technology_id,
                        condition: item.condition,
                        impounded,
                    },
                );
            }
        }
        Ok(Self {
            person_id: person.into(),
            holders,
            observed_clues: clues,
        })
    }
}

fn readiness_gaps(def: &Definition, page: &TrialPage, record: &ActiveRecord) -> Vec<TrialGap> {
    let mut out = Vec::new();
    if def.site != page.site.kind {
        out.push(TrialGap::Site {
            required: def.site.clone(),
        });
    }
    // The trial engine consumes the kit at the first real work posting, not on
    // proposal or each tick. A half-finished trial must not demand a second kit.
    if matches!(def.technology_id.as_str(),"abrasive_wheels"|"ironworks") && !record.charge_scoped {
        out.push(TrialGap::UnverifiedPriorCharge);
    }
    if def.technology_id == "ironworks" && !page.site.tools.contains("blast_furnace_and_blast") {
        out.push(TrialGap::Tool {required:"blast_furnace_and_blast".into()});
    }
    if record.trial.is_none() {
        if let Err(super::prototyping::Block::MissingQualifiedMaterial(required)) = page.material_lots.check(def) {
            out.push(TrialGap::IdentifiedLot {required});
        }
        for (good, required) in &def.materials {
            let missing = required.saturating_sub(*page.site.stock.get(good).unwrap_or(&0));
            if missing > 0 {
                out.push(TrialGap::Material {
                    good_id: good.clone(),
                    missing,
                });
            }
        }
    }
    if !page.site.tools.contains(&def.tool) {
        out.push(TrialGap::Tool {
            required: def.tool.clone(),
        });
    }
    let crew = page.day.as_ref().and_then(|d| d.crews.get(&def.skill));
    let level = crew.map(|c| c.level);
    if level.is_none_or(|l| l < def.min_level) {
        out.push(TrialGap::Skill {
            skill: def.skill.clone(),
            required_level: def.min_level,
            current_level: level,
        });
    }
    let missing = def
        .min_workers
        .saturating_sub(crew.map_or(0, |c| c.qualified_workers));
    if missing > 0 {
        out.push(TrialGap::Workers {
            skill: def.skill.clone(),
            missing,
        });
    }
    if crew.is_none_or(|c| c.available_hours == 0)
        && record
            .trial
            .as_ref()
            .is_none_or(|w| w.hours < def.labour_hours_per_trial)
    {
        out.push(TrialGap::NoAssignedHours {
            skill: def.skill.clone(),
        });
    }
    out
}

/// An ephemeral animation, never a map marker. Integer animation time is
/// supplied by the presenter, not sampled from a wall clock.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CometCue {
    pub milestone_id: String,
    pub day: i32,
    pub color: CometColor,
    pub origin: Origin,
    pub title: String,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CometPhase {
    Travelling,
    Fading,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CometBannerFrame {
    pub milestone_id: String,
    pub color: CometColor,
    pub origin: Origin,
    pub title: String,
    pub elapsed_ms: u32,
    pub duration_ms: u32,
    pub phase: CometPhase,
    pub opacity_per_mille: u16,
}
pub const COMET_PLAY_MS: u32 = 3200;
pub const COMET_FADE_MS: u32 = 800;

/// The single presentation consumer acknowledges the existing pending queue.
/// The sole mutation is a drain of presentation notifications; archived history
/// and all gameplay facts remain unchanged. Never reconstruct cues from history.
pub fn take_comet_cues(state: &mut TechV2State) -> Vec<CometCue> {
    state
        .take_comets()
        .into_iter()
        .map(|c| CometCue {
            milestone_id: c.milestone_id,
            day: c.day,
            color: c.color,
            origin: c.origin,
            title: c.title,
        })
        .collect()
}
impl CometCue {
    /// None after expiry: there is no persistent star or final static frame.
    pub fn frame_at(&self, elapsed_ms: u32) -> Option<CometBannerFrame> {
        if elapsed_ms >= COMET_PLAY_MS {
            return None;
        }
        let fading = elapsed_ms >= COMET_PLAY_MS - COMET_FADE_MS;
        Some(CometBannerFrame {
            milestone_id: self.milestone_id.clone(),
            color: self.color,
            origin: self.origin.clone(),
            title: self.title.clone(),
            elapsed_ms,
            duration_ms: COMET_PLAY_MS,
            phase: if fading {
                CometPhase::Fading
            } else {
                CometPhase::Travelling
            },
            opacity_per_mille: if fading {
                ((COMET_PLAY_MS - elapsed_ms) * 1000 / COMET_FADE_MS) as u16
            } else {
                1000
            },
        })
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChronicleView {
    pub entries: Vec<ChronicleRow>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChronicleRow {
    pub day: i32,
    pub milestone_id: String,
    pub category: Category,
    pub title: String,
    pub origin: Origin,
    pub impact_summary: String,
}
impl ChronicleView {
    pub fn build(
        log: &ChronicleLog,
        definitions: &MilestoneCatalog,
        filter: Option<Category>,
    ) -> Result<Self, String> {
        let categories: BTreeMap<_, _> = definitions
            .definitions()
            .map(|d| (d.id.as_str(), d.category))
            .collect();
        let mut entries = Vec::new();
        for e in log.entries() {
            let category = *categories
                .get(e.milestone_id.as_str())
                .ok_or("unrecognized archived milestone")?;
            if filter.is_some_and(|wanted| wanted != category) {
                continue;
            }
            entries.push(ChronicleRow {
                day: e.day,
                milestone_id: e.milestone_id.clone(),
                category,
                title: e.title.clone(),
                origin: e.origin.clone(),
                impact_summary: e.summary.clone(),
            });
        }
        entries.sort_by(|a, b| {
            b.day
                .cmp(&a.day)
                .then_with(|| a.milestone_id.cmp(&b.milestone_id))
        });
        Ok(Self { entries })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        blueprints::{
            HolderKind::{OrganizationWarehouse, Person},
            Transfer,
        },
        milestones::{MilestoneCatalog, Observation as MilestoneFact},
        prototyping::{Actor, Observation as TrialObservation},
    };
    use super::*;
    const ME: &str = "person:player";
    const MINE: &str = "org:workshop";
    const OTHER: &str = "org:private";
    const TECH: &str = "metric_standards";

    fn world() -> TechV2State {
        let mut state = TechV2State::default();
        for (id, kind) in [
            (ME, Person),
            ("person:bystander", Person),
            (MINE, OrganizationWarehouse),
            (OTHER, OrganizationWarehouse),
        ] {
            state
                .blueprints_mut()
                .register_holder(id, kind, "FRA")
                .unwrap();
        }
        state
    }
    fn facts() -> PerspectiveFacts {
        PerspectiveFacts {
            controlled: [(ME.into(), [MINE.into()].into())].into(),
            ..Default::default()
        }
    }
    fn view(s: &TechV2State, f: &PerspectiveFacts) -> PersonalTechView {
        PersonalTechView::build(s, ME, f).unwrap()
    }
    fn json<T: Serialize>(value: &T) -> Vec<u8> {
        serde_json::to_vec(value).unwrap()
    }
    fn trial(state: &mut TechV2State, who: &str, id: &str, kits: u64) {
        let p = super::super::catalog().unwrap().get(id).unwrap();
        state
            .open_trials(
                who,
                Actor::IndividualOrWorkshop,
                Site {
                    kind: p.site.clone(),
                    tools: [p.tool.clone()].into(),
                    stock: p
                        .materials
                        .iter()
                        .map(|(g, n)| (g.clone(), n * kits))
                        .collect(),
                },
            )
            .unwrap();
        staff_day(state, who, id, 1);
        if id == "gauge_blocks" {
            let site = format!("bench:{who}");
            state.bind_trial_site_id(who, &site).unwrap();
            use super::super::physical_evidence::{GaugeTrace, OnSiteGauge};
            let stock = OnSiteGauge { site_id: site, inspection_day: 1, item_id: "fixture:gauge".into(),
                trace_id: "fixture:calibration".into() };
            let cert = GaugeTrace::Calibration { certificate_id: stock.trace_id.clone(),
                instrument_id: stock.item_id.clone(), standard_id: "fixture:standard".into(),
                issued: 0, valid_through: 2 };
            state.observe_trial_gauge(who, Some((&stock, &cert))).unwrap();
        }
        state.propose(who, id).unwrap();
    }
    fn staff_day(state: &mut TechV2State, who: &str, id: &str, day: u32) {
        let p = super::super::catalog().unwrap().get(id).unwrap();
        state
            .begin_trial_day(
                who,
                day,
                [(
                    p.skill.clone(),
                    Crew {
                        level: p.min_level,
                        qualified_workers: p.min_workers,
                        available_hours: p.labour_hours_per_trial,
                    },
                )]
                .into(),
            )
            .unwrap();
    }
    fn holdings(state: &mut TechV2State, who: &str, tech: &str, copy: &str) {
        let r = state.blueprints_mut();
        r.record_knowledge(who, tech).unwrap();
        r.transcribe(who, tech, copy).unwrap();
    }
    fn confirm(s: &mut TechV2State, c: &MilestoneCatalog, day: i32, ids: &[&str]) {
        let observations: Vec<_> = ids
            .iter()
            .map(|id| {
                let d = c.definitions().find(|d| d.id == *id).unwrap();
                MilestoneFact {
                    origin: Origin {
                        site_id: format!("city:{id}"),
                        longitude_e6: 48_000_001,
                        latitude_e6: -4_000_002,
                    },
                    subject_id: format!("subject:{id}"),
                    fact: d.requires.clone(),
                }
            })
            .collect();
        s.close_milestone_day(day, &observations, c).unwrap();
    }

    #[test]
    fn unauthorized_research_paper_and_knowledge_are_byte_invisible() {
        let mut s = world();
        let f = facts();
        let before = json(&view(&s, &f));
        holdings(&mut s, OTHER, "secret_process", "paper:secret");
        trial(&mut s, OTHER, "gauge_blocks", 1);
        let after = json(&view(&s, &f));
        assert_eq!(before, after); // no count, block, question mark, member or order side channel
        let wire = String::from_utf8(after).unwrap();
        for secret in [
            OTHER,
            "paper:secret",
            "secret_process",
            "gauge_blocks",
            "████",
            "?",
        ] {
            assert!(!wire.contains(secret));
        }
    }
    #[test]
    fn actual_actor_and_controlled_organization_are_distinct() {
        let mut s = world();
        holdings(&mut s, ME, "memory:a", "paper:a");
        holdings(&mut s, MINE, "memory:b", "paper:b");
        trial(&mut s, MINE, TECH, 1);
        let before = json(&s);
        let v = view(&s, &facts());
        assert_eq!(json(&s), before);
        assert!(v.holders[ME].knowledge.contains("memory:a"));
        assert!(v.holders[MINE].papers.contains_key("paper:b"));
        assert!(!v.holders[ME].knowledge.contains("memory:b"));
        assert!(v.holders[MINE].active_trials[TECH].gaps.is_empty());
        assert!(!v.holders.contains_key(OTHER));
        assert!(!view(&s, &PerspectiveFacts::default())
            .holders
            .contains_key(MINE));
    }
    #[test]
    fn non_person_actor_and_mistyped_organization_do_not_raise_privileges() {
        let mut f = facts();
        let mut s = world();
        holdings(&mut s, "person:bystander", "secret", "paper:private");
        f.controlled
            .get_mut(ME)
            .unwrap()
            .insert("person:bystander".into());
        assert!(PersonalTechView::build(&s, MINE, &f).is_err());
        assert!(PersonalTechView::build(&s, "absent", &f).is_err());
        assert!(!view(&s, &f).holders.contains_key("person:bystander"));
    }
    #[test]
    fn custody_is_current_and_independent_of_memory() {
        let mut s = world();
        holdings(&mut s, ME, "weaving", "paper:weaving");
        s.blueprints_mut().damage("paper:weaving", ME).unwrap();
        assert_eq!(
            view(&s, &facts()).holders[ME].papers["paper:weaving"].condition,
            PaperCondition::Unreadable
        );
        s.blueprints_mut()
            .transfer("paper:weaving", ME, OTHER, Transfer::SettledSale)
            .unwrap();
        let v = view(&s, &facts());
        assert!(v.holders[ME].papers.is_empty());
        assert!(v.holders[ME].knowledge.contains("weaving"));
        s.blueprints_mut()
            .impound("paper:weaving", OTHER, MINE)
            .unwrap();
        assert!(view(&s, &facts()).holders[MINE].papers["paper:weaving"].impounded);
    }
    #[test]
    fn real_outward_payloads_have_no_developer_fields_or_text() {
        use super::super::physics_sanity_audit::runtime_text_hits;
        let clean = |v: &serde_json::Value| {
            let hits = runtime_text_hits(v); assert!(hits.is_empty(), "{hits:?}");
        };
        let mut s=world(); let mut f=facts();
        holdings(&mut s, ME, TECH, "paper:copy");
        trial(&mut s, MINE, TECH, 1);
        let clues=[ObservedClue::MarketProduct{day:1,market_id:"market:port".into(),good_id:"steel".into()},
            ObservedClue::Intelligence{day:2,observed_organization:"org:mill".into(),reported_subject:"市售钢材".into()}];
        f.evidence.insert(ME.into(), clues.into());
        let personal=serde_json::to_value(view(&s,&f)).unwrap();
        assert_eq!(personal["observed_clues"].as_array().unwrap().len(),2);
        assert!(personal["observed_clues"][0]["observation_kind"].is_string());
        assert!(personal["holders"][MINE]["active_trials"][TECH]["title"].is_string());
        clean(&personal);
        let c=MilestoneCatalog::historical().unwrap();
        let ids: Vec<_>=c.definitions().map(|d|d.id.as_str()).collect();
        confirm(&mut s,&c,10,&ids);
        let chron=ChronicleView::build(s.chronicle(),&c,None).unwrap();
        assert_eq!(chron.entries.len(),17);
        clean(&serde_json::to_value(chron).unwrap());
        let cues=take_comet_cues(&mut s);assert_eq!(cues.len(),17);
        for cue in cues {clean(&serde_json::to_value(&cue).unwrap());clean(&serde_json::to_value(cue.frame_at(0).unwrap()).unwrap());}
        for row in super::super::chronicle_audit::load().unwrap().values() {
            let r=row.render(super::super::chronicle_audit::OriginNames{year:1902,city:"港城",polity:"甲国",org:"工会"}).unwrap();
            clean(&serde_json::json!([r.comet_title,r.chronicle,r.press]));
        }
    }
    #[test]
    fn addressed_observations_never_expand_to_external_recipes() {
        let mut f = facts();
        let mut s = world();
        trial(&mut s, OTHER, "gauge_blocks", 1);
        let known = ObservedClue::MarketProduct {
            day: 1,
            market_id: "market:port".into(),
            good_id: "steel".into(),
        };
        let heard = ObservedClue::Intelligence {
            day: 2,
            observed_organization: "org:observed".into(),
            reported_subject: "公开样品".into(),
        };
        let unseen = ObservedClue::Intelligence {
            day: 2,
            observed_organization: OTHER.into(),
            reported_subject: "未送达情报".into(),
        };
        f.evidence.insert(ME.into(), [known.clone()].into());
        f.evidence
            .insert(MINE.into(), [heard.clone(), known.clone()].into());
        f.evidence.insert(OTHER.into(), [unseen].into());
        let v = view(&s, &f);
        assert_eq!(v.observed_clues, [heard, known].into());
        let j = String::from_utf8(json(&v)).unwrap();
        assert!(!j.contains("未送达情报") && !j.contains("gauge_blocks") && !j.contains(OTHER));
    }
    #[test]
    fn partially_paid_trial_does_not_demand_its_kit_again() {
        let mut s = world();
        trial(&mut s, MINE, TECH, 1);
        s.advance_trial(MINE, TECH, 1, None, "unused").unwrap();
        let p = &view(&s, &facts()).holders[MINE].active_trials[TECH];
        assert_eq!(
            (
                p.progress,
                p.current_attempt_hours,
                p.current_attempt_started
            ),
            (25, 1, Some(1))
        );
        assert!(p.gaps.is_empty());
        staff_day(&mut s, MINE, TECH, 2);
        s.advance_trial(MINE, TECH, 1, Some(TrialObservation::Passed), "unused")
            .unwrap();
        let p = &view(&s, &facts()).holders[MINE].active_trials[TECH];
        assert_eq!(p.progress, 50);
        assert_eq!(
            p.gaps,
            vec![
                TrialGap::Material {
                    good_id: "paper".into(),
                    missing: 5
                },
                TrialGap::Material {
                    good_id: "steel".into(),
                    missing: 3
                },
            ]
        );
    }
    #[test]
    fn skill_and_tool_gaps_use_one_current_site_and_daily_crew() {
        let mut s = world();
        trial(&mut s, MINE, TECH, 1);
        s.begin_trial_day(MINE, 2, BTreeMap::new()).unwrap();
        // The core has no live tool-removal facade at this base. Load a valid
        // archived fixture with a removed tool, without editing any domain file.
        let mut archive = serde_json::to_value(s).unwrap();
        archive["trials"][MINE]["site"]["tools"] = serde_json::json!([]);
        let restored: TechV2State = serde_json::from_value(archive).unwrap();
        let gaps = &view(&restored, &facts()).holders[MINE].active_trials[TECH].gaps;
        assert!(gaps.contains(&TrialGap::Tool {
            required: "length_reference".into()
        }));
        assert!(gaps.contains(&TrialGap::Skill {
            skill: "metrologist".into(),
            required_level: 1,
            current_level: None
        }));
        assert!(gaps.contains(&TrialGap::Workers {
            skill: "metrologist".into(),
            missing: 1
        }));
        assert!(gaps.contains(&TrialGap::NoAssignedHours {
            skill: "metrologist".into()
        }));
    }
    #[test]
    fn completed_trials_leave_active_view_but_knowledge_and_paper_remain() {
        let mut s = world();
        trial(&mut s, MINE, TECH, 2);
        s.advance_trial(MINE, TECH, 2, Some(TrialObservation::Passed), "unused")
            .unwrap();
        staff_day(&mut s, MINE, TECH, 2);
        s.advance_trial(
            MINE,
            TECH,
            2,
            Some(TrialObservation::Passed),
            "paper:completed",
        )
        .unwrap();
        let h = &view(&s, &facts()).holders[MINE];
        assert!(h.active_trials.is_empty() && h.knowledge.contains(TECH));
        assert_eq!(h.papers["paper:completed"].technology_id, TECH);
    }
    #[test]
    fn personal_serde_stable_across_input_order_and_world_restore() {
        let mut a = world();
        let mut b = world();
        for (s, order) in [(&mut a, ["x", "z"]), (&mut b, ["z", "x"])] {
            for tech in order {
                holdings(s, ME, tech, &format!("paper:{tech}"));
            }
        }
        let bytes = json(&view(&a, &facts()));
        let restored: TechV2State = serde_json::from_slice(&json(&b)).unwrap();
        assert_eq!(bytes, json(&view(&restored, &facts())));
        assert_eq!(
            bytes,
            json(&serde_json::from_slice::<PersonalTechView>(&bytes).unwrap())
        );
    }
    #[test]
    fn only_pending_queue_plays_once_including_after_save_reload() {
        let c = MilestoneCatalog::historical().unwrap();
        let mut s = world();
        confirm(&mut s, &c, 10, &["integrated_steelworks"]);
        let mut restored: TechV2State = serde_json::from_slice(&json(&s)).unwrap();
        let expected = json(restored.chronicle());
        let cues = take_comet_cues(&mut restored);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].origin.latitude_e6, -4_000_002);
        assert_eq!(cues[0].origin.longitude_e6, 48_000_001);
        assert!(!cues[0].title.is_empty());
        assert!(take_comet_cues(&mut restored).is_empty());
        let mut after: TechV2State = serde_json::from_slice(&json(&restored)).unwrap();
        assert!(take_comet_cues(&mut after).is_empty());
        assert_eq!(expected, json(after.chronicle()));
    }
    #[test]
    fn travel_fades_then_expires_without_persistent_marker() {
        let c = MilestoneCatalog::historical().unwrap();
        let mut s = world();
        confirm(
            &mut s,
            &c,
            1,
            &[
                "integrated_steelworks",
                "mechanized_formation",
                "constitutional_settlement",
            ],
        );
        let cues = take_comet_cues(&mut s);
        assert_eq!(
            cues.iter().map(|c| c.color).collect::<Vec<_>>(),
            [CometColor::Red, CometColor::Gold, CometColor::Iron]
        );
        for cue in cues {
            let first = cue.frame_at(0).unwrap();
            assert_eq!(first.phase, CometPhase::Travelling);
            assert_eq!(
                (first.opacity_per_mille, first.duration_ms),
                (1000, COMET_PLAY_MS)
            );
            let midway = cue.frame_at(COMET_PLAY_MS - COMET_FADE_MS / 2).unwrap();
            assert_eq!(midway.phase, CometPhase::Fading);
            assert_eq!(midway.opacity_per_mille, 500);
            assert_eq!(
                json(&midway),
                json(&serde_json::from_slice::<CometBannerFrame>(&json(&midway)).unwrap())
            );
            assert!(cue.frame_at(COMET_PLAY_MS).is_none() && cue.frame_at(u32::MAX).is_none());
        }
    }
    #[test]
    fn chronicle_only_confirmed_newest_first_stable_ties_and_real_category() {
        let c = MilestoneCatalog::historical().unwrap();
        let mut s = world();
        confirm(&mut s, &c, -5, &["integrated_steelworks"]);
        confirm(
            &mut s,
            &c,
            3,
            &["first_working_locomotive", "public_electric_grid"],
        );
        let v = ChronicleView::build(s.chronicle(), &c, None).unwrap();
        assert_eq!(
            v.entries
                .iter()
                .map(|r| (r.day, r.milestone_id.as_str()))
                .collect::<Vec<_>>(),
            [
                (3, "first_working_locomotive"),
                (3, "public_electric_grid"),
                (-5, "integrated_steelworks")
            ]
        );
        let t = ChronicleView::build(s.chronicle(), &c, Some(Category::TransportCommunication))
            .unwrap();
        assert_eq!(t.entries.len(), 1);
        assert_eq!(t.entries[0].origin.site_id, "city:first_working_locomotive");
        assert!(!t.entries[0].impact_summary.is_empty());
        assert!(!String::from_utf8(json(&t))
            .unwrap()
            .contains("unassisted_loaded_rail_runs"));
        assert!(
            ChronicleView::build(s.chronicle(), &c, Some(Category::Warfare))
                .unwrap()
                .entries
                .is_empty()
        );
        assert_eq!(
            json(&v),
            json(&serde_json::from_slice::<ChronicleView>(&json(&v)).unwrap())
        );
    }
}
