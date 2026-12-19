//! Opening ownership, not a national unlock table. The host can call
//! `load_opening()` once when constructing a NEW 1900 world. Never reapply this
//! seed to a resumed game. No money, tools, workforce, production or new world
//! organization is created. Empty registered holders carry NO implied capability.
//!
//! Source policy: the old government opening profile is only an upper bound
//! for sovereign subjects. A dated capability of a colony must have its own
//! site/department-specific proof; no code follows controller_id. A proof of
//! public operation is not proof that a concessionaire's plans were handed to
//! its government. Unassigned practices remain visible to the data auditor,
//! **not** to the player or the production eligibility lookup.
use super::blueprints::{
    BlueprintItem, BlueprintRegistry, Custody, HolderKind, KnowledgeRecord, PaperCondition,
    BLUEPRINT_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
const OPENING: &str = include_str!("../../../../data/tech_v2/opening_knowledge_1900.json");
const POLITIES: &str =
    include_str!("../../../../data/world_map/historical/political_units_1900.json");
const FIRMS: &str =
    include_str!("../../../../data/world_map/historical/industrial_enterprises_1900.json");
const CIVICS: &str =
    include_str!("../../../../data/world_map/historical/civic_organizations_1900.json");
const CIVIC_SUPPLEMENT: &str =
    include_str!("../../../../data/world_map/historical/civic_organizations_1900.supplement.json");
const TREE: &str = include_str!("../../../../data/world_map/historical/tech_tree_1900.json");
const BRIDGE: &str = include_str!("../../../../data/tech_v2/tech_pm_bridge_1900.json");

#[derive(Debug)]
pub struct OpeningError(String);
impl fmt::Display for OpeningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for OpeningError {}
impl From<serde_json::Error> for OpeningError {
    fn from(e: serde_json::Error) -> Self {
        Self(e.to_string())
    }
}
type Result<T> = std::result::Result<T, OpeningError>;
fn ensure(ok: bool, why: impl Into<String>) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(OpeningError(why.into()))
    }
}
fn external(s: &str) -> bool {
    s.strip_prefix("https://").is_some_and(|rest| {
        !rest.contains(char::is_whitespace)
            && rest.split('/').next().is_some_and(|h| h.contains('.'))
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Knowledge,
    Paper,
}
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    OpeningProfile,
    RegisteredEnterprise,
    DatedLocal,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    version: u16,
    as_of: String,
    profiles: BTreeSet<String>,
    polities: Vec<Polity>,
    dated_evidence: Vec<Proof>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Polity {
    polity_id: String,
    profile: String,
    holders: Vec<Holder>,
    #[serde(default)]
    site_services: Vec<SiteService>,
    unassigned: Vec<UnassignedPractice>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnassignedPractice {
    pub technology_id: String,
}
/// A local service at a named institution, not a technology or an inventory.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteService {
    pub site_id: String,
    pub locality_id: String,
    pub service: LocalServiceKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalServiceKind {
    FixedHospitalCare,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Holder {
    organization_id: String,
    holdings: Vec<Grant>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    technology_id: String,
    kind: Kind,
    basis: Basis,
    proof_id: Option<String>,
    paper_id: Option<String>,
    operating_unit: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    proof_id: String,
    polity_id: String,
    organization_id: String,
    technology_id: String,
    kind: Kind,
    attested_by_year: i32,
}
#[derive(Deserialize)]
struct Political {
    units: Vec<Unit>,
}
#[derive(Deserialize)]
struct Unit {
    id: String,
    status: String,
    relationship: String,
}
#[derive(Deserialize)]
struct Firms {
    sites: Vec<Site>,
}
#[derive(Deserialize)]
struct Site {
    key: String,
    polity: String,
    recipe: String,
    source: String,
}
#[derive(Deserialize)]
struct Civics {
    organizations: Vec<Civic>,
}
#[derive(Deserialize)]
struct Civic {
    id: String,
    polity: String,
}
#[derive(Deserialize)]
struct Tree {
    technologies: BTreeMap<String, Technology>,
    opening: BTreeMap<String, OldOpening>,
}
#[derive(Deserialize)]
struct Technology {
    available_from: i32,
}
#[derive(Deserialize)]
struct OldOpening {
    unlocked: BTreeSet<String>,
}
#[derive(Deserialize)]
struct Bridge {
    entries: Vec<BridgeId>,
    prerequisite_only: Vec<BridgeId>,
}
#[derive(Deserialize)]
struct BridgeId {
    tech_id: String,
}
enum Actor {
    Government,
    Civic,
    Enterprise { recipe: String, source: String },
}
struct Catalog {
    sovereign: BTreeSet<String>,
    polities: BTreeSet<String>,
    orgs: BTreeMap<String, (String, Actor)>,
    bridge: BTreeSet<String>,
    tree: Tree,
}
impl Catalog {
    fn load() -> Result<Self> {
        let mut s = Self {
            sovereign: BTreeSet::new(),
            polities: BTreeSet::new(),
            orgs: BTreeMap::new(),
            bridge: BTreeSet::new(),
            tree: serde_json::from_str(TREE)?,
        };
        for u in serde_json::from_str::<Political>(POLITIES)?.units {
            ensure(
                s.polities.insert(u.id.clone()),
                "duplicate polity in registry",
            )?;
            if u.status == "sovereign" && u.relationship == "independent_state" {
                s.sovereign.insert(u.id.clone());
            }
            // Same scaffold key as formal_organization_registration/government.rs,
            // including dependencies. It is not an independent-country authority grant.
            s.actor(
                format!("organization:gov_{}", u.id),
                u.id,
                Actor::Government,
            )?;
        }
        for z in serde_json::from_str::<Firms>(FIRMS)?.sites {
            // IndustrialPlant::organization(), NOT the firm's money account or site ID.
            s.actor(
                format!("organization:{}", z.key),
                z.polity,
                Actor::Enterprise {
                    recipe: z.recipe,
                    source: z.source,
                },
            )?;
        }
        for src in [CIVICS, CIVIC_SUPPLEMENT] {
            for z in serde_json::from_str::<Civics>(src)?.organizations {
                s.actor(z.id, z.polity, Actor::Civic)?;
            }
        }
        let b: Bridge = serde_json::from_str(BRIDGE)?;
        // The 21 real prerequisite technologies also have entries in the tree,
        // e.g. machine_tools at Jiangnan. They are not 21 additional core PMs.
        for z in b.entries.into_iter().chain(b.prerequisite_only) {
            ensure(
                s.tree.technologies.contains_key(&z.tech_id) && s.bridge.insert(z.tech_id),
                "duplicate or unknown bridge technology",
            )?;
        }
        ensure(
            s.sovereign.len() == 53,
            "1900 independent roster changed; review coverage",
        )?;
        Ok(s)
    }
    fn actor(&mut self, id: String, polity: String, kind: Actor) -> Result<()> {
        ensure(
            self.polities.contains(&polity)
                && self.orgs.insert(id.clone(), (polity, kind)).is_none(),
            format!("invalid or duplicate source organization {id}"),
        )
    }
    fn tech(&self, id: &str) -> Result<()> {
        ensure(
            self.bridge.contains(id)
                && self
                    .tree
                    .technologies
                    .get(id)
                    .is_some_and(|v| v.available_from <= 1900),
            format!("absent or not available at opening: {id}"),
        )
    }
    fn old_gate(&self, p: &str, id: &str) -> Result<()> {
        if self.sovereign.contains(p) {
            ensure(
                self.tree
                    .opening
                    .get(&format!("organization:gov_{p}"))
                    .is_some_and(|s| s.unlocked.contains(id)),
                format!("{p}: {id} is not in the historical opening (agenda is not possession)"),
            )?;
        }
        Ok(())
    }
}
// These are operating domains, not factories learning new technologies from their recipe.
// A positive item still needs a curated grant and the source site's own citation.
fn enterprise_domain(recipe: &str, tech: &str) -> bool {
    match tech {
        "machine_tools" => matches!(
            recipe,
            "steelworks" | "machine_works" | "railway_works" | "arms_factory"
        ),
        "petroleum_distillation" => recipe == "oil_refinery",
        "steam_railway" => matches!(recipe, "railway_works" | "freight_network"),
        _ => false,
    }
}
fn gov_domain(tech: &str) -> bool {
    matches!(
        tech,
        "tax_assessment"
            | "budget_audit"
            | "cadastral_survey"
            | "vital_registers"
            | "railway_post"
            | "census_tabulation"
            | "machine_tools"
            | "civil_telegraph"
            | "field_telegraph"
            | "coastal_lights"
    )
}
/// Private DTOs for bootstrapping both kinds INDEPENDENTLY via the registry's
/// checked v1 deserializer; public transcribe() requires prior knowledge and
/// would incorrectly teach a paper-only holder. A schema change must fail closed.
#[derive(Serialize)]
struct Archive {
    version: u16,
    holders: BTreeMap<String, Warehouse>,
    items: BTreeMap<String, BlueprintItem>,
}
#[derive(Serialize)]
struct Warehouse {
    kind: HolderKind,
    country_id: String,
    knowledge: BTreeSet<KnowledgeRecord>,
}
pub type LocalServices = BTreeMap<String, BTreeSet<SiteService>>;

pub(crate) fn checked_site_services(services: &LocalServices) -> Result<()> {
    // Existing worlds without geographic facts are not silently reseeded.
    if !services.is_empty() {
        let src: Source = serde_json::from_str(OPENING)?;
        let expected: LocalServices = src.polities.into_iter().filter(|p| !p.site_services.is_empty())
            .map(|p| (p.polity_id, p.site_services.into_iter().collect())).collect();
        ensure(services == &expected, "unrecognized opening site service")?;
    }
    Ok(())
}

/// Audit/coverage index. Never an alternate source of production eligibility.
#[derive(Debug, Serialize)]
pub struct OpeningCoverage {
    pub profile: String,
    pub holder_ids: BTreeSet<String>,
    operating_units: BTreeMap<String, BTreeMap<String, String>>,
    pub site_services: BTreeSet<SiteService>,
    pub unassigned: BTreeMap<String, UnassignedPractice>,
}
#[derive(Debug, Serialize)]
pub struct OpeningKnowledge {
    pub registry: BlueprintRegistry,
    pub coverage: BTreeMap<String, OpeningCoverage>,
}

impl OpeningKnowledge {
    /// Whether this exact unit practiced the process at the opening, not a right
    /// to produce, a ban on later learning, or an inference from national custody.
    pub fn practiced_at_opening(&self, polity: &str, holder: &str, technology: &str, unit: &str) -> bool {
        self.coverage.get(polity)
            .and_then(|p| p.operating_units.get(holder))
            .and_then(|h| h.get(technology)).is_some_and(|u| u == unit)
    }
}

pub fn load_opening() -> Result<OpeningKnowledge> {
    load_opening_json(OPENING)
}
/// All parsing and references are checked before exposing ANY state; duplicates
/// and unsupported versions reject the whole seed rather than partially loading.
pub fn load_opening_json(src: &str) -> Result<OpeningKnowledge> {
    let raw: Source = serde_json::from_str(src)?;
    ensure(
        raw.version == 1 && raw.as_of == "1900-01-01",
        "unsupported opening date or version",
    )?;
    let cat = Catalog::load()?;
    let mut proofs = BTreeMap::new();
    for pf in raw.dated_evidence {
        ensure(
            !pf.proof_id.is_empty()
                && (1..1900).contains(&pf.attested_by_year),
            "bad dated/local source; a year of 1900 without an opening-day date is insufficient",
        )?;
        ensure(
            proofs.insert(pf.proof_id.clone(), pf).is_none(),
            "duplicate dated evidence identifier",
        )?;
    }
    let mut archive = Archive {
        version: BLUEPRINT_SCHEMA_VERSION,
        holders: BTreeMap::new(),
        items: BTreeMap::new(),
    };
    let mut coverage = BTreeMap::new();
    for pol in raw.polities {
        let p = &pol.polity_id;
        ensure(
            cat.polities.contains(p) && !coverage.contains_key(p),
            format!("unknown or duplicate polity: {p}"),
        )?;
        ensure(
            raw.profiles.contains(&pol.profile) && !pol.profile.trim().is_empty()
                && (pol.profile == "dependent_local_node") != cat.sovereign.contains(p)
                && !pol.holders.is_empty(),
            format!("invalid coverage record: {p}"),
        )?;
        let mut info = OpeningCoverage {
            profile: pol.profile,
            holder_ids: BTreeSet::new(),
            operating_units: BTreeMap::new(),
            site_services: BTreeSet::new(),
            unassigned: BTreeMap::new(),
        };
        for service in pol.site_services {
            let valid_key = |key: &str| !key.is_empty() && key.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'
            });
            ensure(valid_key(&service.site_id) && valid_key(&service.locality_id)
                && info.site_services.insert(service), "invalid or duplicate local service")?;
        }
        let mut granted = BTreeSet::new();
        for h in pol.holders {
            let id = h.organization_id;
            let (owner, actor) = cat
                .orgs
                .get(&id)
                .ok_or_else(|| OpeningError(format!("unregistered holder: {id}")))?;
            ensure(
                owner == p
                    && info.holder_ids.insert(id.clone())
                    && !archive.holders.contains_key(&id),
                format!("wrong polity or repeated holder: {id}"),
            )?;
            let mut w = Warehouse {
                kind: HolderKind::OrganizationWarehouse,
                country_id: p.clone(),
                knowledge: BTreeSet::new(),
            };
            for grant in h.holdings {
                let tech = &grant.technology_id;
                cat.tech(tech)?;
                cat.old_gate(p, tech)?;
                if grant.basis == Basis::DatedLocal {
                    let key = grant
                        .proof_id
                        .as_deref()
                        .ok_or_else(|| OpeningError("missing proof ID".into()))?;
                    let proof = proofs
                        .remove(key)
                        .ok_or_else(|| OpeningError(format!("missing or reused proof: {key}")))?;
                    ensure(
                        proof.polity_id == *p
                            && proof.organization_id == id
                            && proof.technology_id == *tech
                            && proof.kind == grant.kind,
                        format!("evidence scoped to another grant: {key}"),
                    )?;
                } else {
                    ensure(
                        cat.sovereign.contains(p)
                            && grant.kind == Kind::Knowledge
                            && grant.proof_id.is_none(),
                        "paper and territorial grants require dated local evidence",
                    )?;
                    let accepted=match (&grant.basis,actor) {
                        (Basis::OpeningProfile,Actor::Government)=>gov_domain(tech),
                        (Basis::RegisteredEnterprise,Actor::Enterprise{recipe,source})=>external(source) && enterprise_domain(recipe,tech),
                        _=>false
                    };
                    ensure(
                        accepted,
                        format!("unsupported actor/source or practice: {id} {tech}"),
                    )?;
                }
                match (grant.kind, grant.operating_unit) {
                    (Kind::Knowledge, Some(unit)) if !unit.is_empty() && unit.bytes().all(|b| b == b'_' || b.is_ascii_lowercase() || b.is_ascii_digit()) => {
                        ensure(info.operating_units.entry(id.clone()).or_default().insert(tech.clone(), unit).is_none(),
                               format!("duplicate opening practice: {id} {tech}"))?;
                    }
                    (Kind::Paper, None) => (),
                    _ => return Err(OpeningError("missing or unexpected opening operating unit".into())),
                }
                granted.insert(tech.clone());
                match grant.kind {
                    Kind::Knowledge => ensure(
                        grant.paper_id.is_none()
                            && w.knowledge.insert(KnowledgeRecord {
                                technology_id: tech.clone(),
                            }),
                        format!("duplicate or malformed knowledge: {id} {tech}"),
                    )?,
                    Kind::Paper => {
                        let item = grant
                            .paper_id
                            .ok_or_else(|| OpeningError("paper without item ID".into()))?;
                        ensure(
                            item.strip_prefix("blueprint:opening:").is_some_and(|v| {
                                !v.is_empty()
                                    && v.bytes().all(|c| {
                                        c == b'_' || c.is_ascii_lowercase() || c.is_ascii_digit()
                                    })
                            }),
                            format!("invalid paper ID: {item}"),
                        )?;
                        ensure(
                            archive
                                .items
                                .insert(
                                    item.clone(),
                                    BlueprintItem {
                                        technology_id: tech.clone(),
                                        condition: PaperCondition::Legible,
                                        custody: Custody::Held {
                                            holder_id: id.clone(),
                                        },
                                    },
                                )
                                .is_none(),
                            format!("duplicate physical item: {item}"),
                        )?;
                    }
                }
            }
            archive.holders.insert(id, w);
        }
        for gap in pol.unassigned {
            let tech = &gap.technology_id;
            cat.tech(tech)?;
            cat.old_gate(p, tech)?;
            ensure(
                !granted.contains(tech)
                    && info.unassigned.insert(tech.clone(), gap).is_none(),
                "duplicate, granted, or unsubstantiated unassigned practice",
            )?;
        }
        coverage.insert(p.clone(), info);
    }
    ensure(
        cat.sovereign.iter().all(|id| coverage.contains_key(id)),
        "missing sovereign polity",
    )?;
    ensure(proofs.is_empty(), "orphan documentary evidence")?;
    let registry = serde_json::from_value(serde_json::to_value(archive)?)?;
    Ok(OpeningKnowledge { registry, coverage })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn doc() -> Value {
        serde_json::from_str(OPENING).unwrap()
    }
    fn row<'a>(v: &'a mut Value, p: &str) -> &'a mut Value {
        v["polities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|z| z["polity_id"] == p)
            .unwrap()
    }
    fn copy(v: &mut Value, p: &str) -> Value {
        let a = row(v, p)["holders"].as_array().unwrap();
        a.iter()
            .flat_map(|h| h["holdings"].as_array().unwrap())
            .find(|x| x["kind"] == "knowledge")
            .unwrap()
            .clone()
    }
    fn reject(v: Value, msg: &str) {
        let error = load_opening_json(&v.to_string()).unwrap_err().to_string();
        assert!(error.contains(msg), "{error:?} missing {msg:?}");
    }
    #[test]
    fn all_53_registered_independents_and_21_territories_have_ownership_rows() {
        let s = load_opening().unwrap();
        let c = Catalog::load().unwrap();
        assert_eq!(
            s.coverage
                .keys()
                .filter(|p| c.sovereign.contains(*p))
                .count(),
            53
        );
        let extra: BTreeSet<_> = s
            .coverage
            .keys()
            .filter(|p| !c.sovereign.contains(*p))
            .map(String::as_str)
            .collect();
        let expected:BTreeSet<_>="colony_of_newfoundland cshapes_gw_561 cshapes_gw_562 cshapes_gw_615 cshapes_gw_750 cshapes_gw_780 cshapes_gw_815 cshapes_gw_821 cshapes_gw_827 cshapes_gw_840 cshapes_gw_850 cshapes_gw_901 cshapes_gw_902 cshapes_gw_903 cshapes_gw_904 cshapes_gw_905 cshapes_gw_906 cshapes_gw_920 dominion_of_canada khedivate_of_egypt taiwan_under_japan".split_whitespace().collect();
        assert_eq!(extra, expected);
        assert!(!s.coverage.contains_key("orange_free_state"));
        for p in [
            "british_isles_1900",
            "german_empire",
            "united_states_1900",
            "country_fra",
            "kingdom_of_belgium",
            "swiss_confederation",
        ] {
            assert_eq!(s.coverage[p].profile, "frontier_industry");
        }
        for p in [
            "austria_hungary",
            "russian_empire",
            "empire_of_japan",
            "kingdom_of_italy",
        ] {
            assert_eq!(s.coverage[p].profile, "secondary_industry");
        }
    }
    #[test]
    fn firm_machine_shop_and_blast_furnace_do_not_unlock_the_country() {
        let s = load_opening().unwrap();
        let known = |holder, tech| {
            s.registry
                .knowledge_eligibility(holder, "qing_empire", tech)
                .unwrap()
                .retained_knowledge
        };
        assert!(
            known("organization:jiangnan_arsenal", "machine_tools")
                && known("organization:foochoo_arsenal", "machine_tools")
        );
        assert!(known("organization:hanyang_iron_works", "ironworks"));
        assert!(
            !known("organization:jiangnan_arsenal", "ironworks")
                && !known("organization:gov_qing_empire", "machine_tools")
        );
    }
    #[test]
    fn a_hospital_or_an_irrigation_community_is_not_a_portable_state_blueprint() {
        use super::super::blueprints::BlueprintError;
        let mut s = load_opening().unwrap();
        let service = SiteService {
            site_id: "bir_hospital".into(), locality_id: "kathmandu".into(),
            service: LocalServiceKind::FixedHospitalCare,
        };
        assert_eq!(s.coverage["kingdom_of_nepal"].site_services, [service].into());
        for (p, tech) in [
            ("kingdom_of_nepal", "field_hospital"),
            ("persia_qajar", "qanat_irrigation"),
            ("sultanate_of_muscat_oman", "qanat_irrigation"),
        ] {
            let gov = format!("organization:gov_{p}");
            let pupil = format!("person:student_{p}");
            s.registry.register_holder(&pupil, HolderKind::Person, p).unwrap();
            assert!(!s.registry.knowledge_eligibility(&gov, p, tech).unwrap().may_adopt());
            assert_eq!(s.registry.teach(&gov, &pupil, tech), Err(BlueprintError::NotKnown));
            assert_eq!(s.registry.transcribe(&gov, tech, "paper:unissued"), Err(BlueprintError::NotKnown));
            assert!(s.registry.item("paper:unissued").is_err());
            if tech == "qanat_irrigation" {
                assert!(s.coverage[p].unassigned.contains_key(tech));
            }
        }
    }
    #[test]
    fn local_service_cannot_be_deserialized_as_a_portable_grant() {
        let mut v = doc();
        let n = row(&mut v, "kingdom_of_nepal");
        let local = n["site_services"][0].clone();
        n["holders"][0]["holdings"].as_array_mut().unwrap().push(local);
        assert!(load_opening_json(&v.to_string()).is_err());
        let mut v = doc();
        row(&mut v, "kingdom_of_nepal")["site_services"][0]["service"] = json!("field_hospital");
        assert!(load_opening_json(&v.to_string()).is_err());
    }
    #[test]
    fn unresolved_traditions_are_not_free_national_knowledge() {
        let s = load_opening().unwrap();
        let c = &s.coverage["sultanate_of_muscat_oman"];
        assert!(c.unassigned.contains_key("qanat_irrigation"));
        assert!(!s
            .registry
            .knowledge_eligibility(
                "organization:gov_sultanate_of_muscat_oman",
                "sultanate_of_muscat_oman",
                "qanat_irrigation"
            )
            .unwrap()
            .may_adopt());
        let b = &s.coverage["kingdom_of_bhutan"];
        assert!(!b.holder_ids.is_empty());
        assert!(!s
            .registry
            .knowledge_eligibility(
                "organization:gov_kingdom_of_bhutan",
                "kingdom_of_bhutan",
                "machine_tools"
            )
            .unwrap()
            .may_adopt());
    }
    #[test]
    fn paper_only_holder_really_loses_eligibility_if_its_only_copy_is_lost() {
        let mut s = load_opening().unwrap();
        let id = "blueprint:opening:gwr_block_1895";
        let owner = "organization:great_western_railway";
        let elig = |r: &BlueprintRegistry| {
            r.knowledge_eligibility(owner, "british_isles_1900", "rail_block_signalling")
                .unwrap()
        };
        assert_eq!(
            s.registry.item(id).unwrap().custody,
            Custody::Held {
                holder_id: owner.into()
            }
        );
        assert!(
            !elig(&s.registry).retained_knowledge && elig(&s.registry).legible_copies.contains(id)
        );
        s.registry.lose(id, owner).unwrap();
        assert!(!elig(&s.registry).may_adopt());
    }
    #[test]
    fn paper_and_retained_knowledge_can_coexist_without_duplication() {
        let mut s = load_opening().unwrap();
        let id = "blueprint:opening:india_gts_volume_viii";
        let h = "organization:gov_cshapes_gw_750";
        s.registry.lose(id, h).unwrap();
        let k = s
            .registry
            .knowledge_eligibility(h, "cshapes_gw_750", "triangulation_mapping")
            .unwrap();
        assert!(k.retained_knowledge && k.legible_copies.is_empty());
        assert!(!s
            .registry
            .knowledge_eligibility(h, "cshapes_gw_750", "turbine_generation")
            .unwrap()
            .may_adopt());
    }
    #[test]
    fn independent_loads_and_permuted_seed_have_identical_bytes() {
        let a = serde_json::to_vec(&load_opening().unwrap()).unwrap();
        let b = serde_json::to_vec(&load_opening().unwrap()).unwrap();
        assert_eq!(a, b);
        let mut v = doc();
        v["polities"].as_array_mut().unwrap().reverse();
        v["dated_evidence"].as_array_mut().unwrap().reverse();
        for p in v["polities"].as_array_mut().unwrap() {
            p["holders"].as_array_mut().unwrap().reverse();
            p["unassigned"].as_array_mut().unwrap().reverse();
            for h in p["holders"].as_array_mut().unwrap() {
                h["holdings"].as_array_mut().unwrap().reverse();
            }
        }
        let s = load_opening_json(&v.to_string()).unwrap();
        assert_eq!(a, serde_json::to_vec(&s).unwrap());
        let bytes = serde_json::to_vec(&s.registry).unwrap();
        let native: BlueprintRegistry = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&native).unwrap());
    }
    #[test]
    fn rejects_nonexistent_actors_and_cross_polity_assignment() {
        let mut v = doc();
        row(&mut v, "kingdom_of_bhutan")["holders"][0]["organization_id"] =
            json!("organization:imaginary");
        reject(v, "unregistered holder");
        let mut v = doc();
        row(&mut v, "kingdom_of_bhutan")["holders"][0]["organization_id"] =
            json!("organization:jiangnan_arsenal");
        reject(v, "wrong polity");
        let mut v = doc();
        row(&mut v, "kingdom_of_bhutan")["polity_id"] = json!("imaginary");
        reject(v, "unknown or duplicate polity");
    }
    #[test]
    fn rejects_duplicates_and_missing_sovereign() {
        let mut v = doc();
        let rows = v["polities"].as_array_mut().unwrap();
        rows.retain(|r| r["polity_id"] != "kingdom_of_bhutan");
        reject(v, "missing sovereign");
        let mut v = doc();
        let x = copy(&mut v, "argentina_1900");
        let rows = &mut row(&mut v, "argentina_1900")["holders"]
            .as_array_mut()
            .unwrap();
        let i = rows
            .iter()
            .position(|h| h["holdings"].as_array().unwrap().contains(&x))
            .unwrap();
        rows[i]["holdings"].as_array_mut().unwrap().push(x);
        reject(v, "duplicate");
    }
    #[test]
    fn future_unknown_and_research_agenda_are_not_opening_possessions() {
        for (tech, error) in [
            ("invented_not_in_bridge", "absent or not available"),
            ("moving_assembly", "absent or not available"),
            ("field_trials", "not in the historical opening"),
        ] {
            let mut v = doc();
            let h = &mut row(&mut v, "qing_empire")["holders"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|h| h["organization_id"] == "organization:jiangnan_arsenal")
                .unwrap()["holdings"][0];
            h["technology_id"] = json!(tech);
            reject(v, error);
        }
    }
    #[test]
    fn wrong_colony_wrong_technology_or_late_local_source_rejected() {
        let mut v = doc();
        let g = &mut row(&mut v, "cshapes_gw_901")["holders"][0]["holdings"][0];
        g["technology_id"] = json!("ironworks");
        reject(v, "evidence scoped");
        let mut v = doc();
        let g = &mut row(&mut v, "cshapes_gw_901")["holders"][0]["holdings"][0];
        g["proof_id"] = json!("gov_cshapes_gw_903:civil_telegraph:knowledge");
        reject(v, "evidence scoped");
        let mut v = doc();
        v["dated_evidence"][0]["attested_by_year"] = json!(1900);
        reject(v, "bad dated/local");
    }
    #[test]
    fn papers_need_source_with_matching_medium_and_globally_unique_item_id() {
        let mut v = doc();
        let g = &mut row(&mut v, "cshapes_gw_750")["holders"][0]["holdings"];
        let i = g
            .as_array()
            .unwrap()
            .iter()
            .position(|x| x["kind"] == "paper")
            .unwrap();
        g[i]["paper_id"] = json!("blueprint:opening:gwr_block_1895");
        reject(v, "duplicate physical item");
        let mut v = doc();
        let h = &mut row(&mut v, "cshapes_gw_901")["holders"][0]["holdings"][0];
        h["kind"] = json!("paper");
        h["paper_id"] = json!("blueprint:opening:unproven");
        reject(v, "evidence scoped");
    }
    #[test]
    fn archived_citations_cannot_reenter_runtime_and_local_practice_is_not_national() {
        let s = load_opening().unwrap();
        let holder = "organization:gov_cshapes_gw_827";
        assert!(s.practiced_at_opening("cshapes_gw_827", holder, "coastal_lights", "horsburgh_lighthouse"));
        for (p,h,t,u) in [
            ("cshapes_gw_827",holder,"coastal_lights","burgos_lighthouse"),
            ("cshapes_gw_840",holder,"coastal_lights","horsburgh_lighthouse"),
            ("cshapes_gw_827","organization:gov_cshapes_gw_840","coastal_lights","horsburgh_lighthouse"),
            ("cshapes_gw_827",holder,"steam_railway","horsburgh_lighthouse"),
        ] { assert!(!s.practiced_at_opening(p,h,t,u)); }
        let mut v = doc();
        v["dated_evidence"][0]["source"] = json!("https://example.org");
        reject(v, "unknown field");
        let mut v = doc();
        let g = &mut row(&mut v,"cshapes_gw_901")["holders"][0]["holdings"][0];
        g["operating_unit"] = json!(null);
        reject(v, "operating unit");
    }
    #[test]
    fn record_version_and_evidence_domain_fail_closed() {
        let mut v = doc();
        v["version"] = json!(2);
        reject(v, "unsupported opening");
        let mut v = doc();
        let g = row(&mut v, "united_states_1900")["holders"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|v| v["organization_id"] == "organization:standard_oil_nj")
            .unwrap();
        g["holdings"][0]["technology_id"] = json!("railway_post");
        reject(v, "unsupported actor/source or practice");
    }
}
