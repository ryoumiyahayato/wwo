//! Catalog-only bridge; no method here grants technology, throughput or stock.
//! The historical snapshot has 109 IDs. Wave 1 names its 21 additions explicitly:
//! those IDs close the prerequisite graph, but are *not* extra adoption rows.
//! An existing PM is eligible only via its own full requires list and operating
//! inputs. A proposed object is an integration contract, not an installed asset.
//! Held objects stay unavailable. Trial materials are identities, not a production
//! recipe or a balance calibration. A milestone link can be evaluated only from
//! independent world facts by the milestone system; it is never an unlock gate.
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

pub const BRIDGE: &str = include_str!("../../../../data/tech_v2/tech_pm_bridge_1900.json");
const TREE: &str = include_str!("../../../../data/world_map/historical/tech_tree_1900.json");
const WAVE: &str = include_str!("../../../../tools/world_data/wave1_e_opening_profiles.json");
const MARKET: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");
const PMS: &str = include_str!("../../../../data/alpha/tech_pm_1900_1925.json");
const TRAVEL: &str = include_str!("../../../../data/v2_3/transport_modes.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bridge {
    version: u32,
    entries: Vec<Entry>,
    auxiliary_results: Vec<Auxiliary>,
    prerequisite_only: Vec<Reference>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Auxiliary {
    project_id: String,
    record_id: String,
    kind: AuxiliaryKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all="snake_case")]
pub enum AuxiliaryKind { StructuralTimberTestMethod }

/// The historical ID on a paper remains stable. An auxiliary outcome has no
/// PM binding, carries no opening entitlement and is not a prerequisite vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultClass { Blueprint, MilestoneLinked, PrerequisiteOnly, Auxiliary(AuxiliaryKind) }
pub fn verified_trial_result(id: &str) -> Result<(ResultClass, &str)> {
    use std::sync::OnceLock;
    static INDEX: OnceLock<Result<BTreeMap<String,(ResultClass,String)>>> = OnceLock::new();
    let table = INDEX.get_or_init(|| {
        let b:Bridge = decode("bridge",BRIDGE)?;
        checked_auxiliary(&b)?;
        let mut rows = BTreeMap::new();
        for e in b.entries {
            rows.insert(e.tech_id.clone(),(match e.layer {
                Layer::Layer1Blueprint=>ResultClass::Blueprint,
                Layer::Layer2Milestone=>ResultClass::MilestoneLinked,
            },e.tech_id));
        }
        for r in b.prerequisite_only {
            rows.insert(r.tech_id.clone(),(ResultClass::PrerequisiteOnly,r.tech_id));
        }
        for a in b.auxiliary_results {
            rows.insert(a.project_id,(ResultClass::Auxiliary(a.kind),a.record_id));
        }
        Ok(rows)
    }).as_ref().map_err(Clone::clone)?;
    table.get(id).map(|(k,v)|(*k,v.as_str())).ok_or_else(||format!("unregistered trial outcome: {id}"))
}
/// The only production methods promoted to the formal host in this wave.
pub(crate) const FORMAL_PM_METHODS: [&str; 3] = [
    "cotton_mill.electric", "paper_mill.electric", "steelworks.open_hearth",
];

#[derive(Default)]
pub(crate) struct FormalPmGate {
    pub(crate) bound_blueprints: BTreeSet<String>,
    pub(crate) required_knowledge: BTreeSet<String>,
}

/// Resolve operating knowledge from existing trainable blueprints, never from
/// trial material IDs, proposed objects, held rows, or global milestones.
/// The formal tech book tracks ownership, dates and actual prerequisite completion.
pub(crate) fn formal_pm_requirements(json: &str) -> Result<BTreeMap<String, FormalPmGate>> {
    let b: Bridge = decode("bridge", json)?;
    if b.version != 1 {
        return Err("unsupported formal production bridge version".into());
    }
    let mut rows = BTreeMap::<String, FormalPmGate>::new();
    for e in b.entries {
        if !matches!(e.layer, Layer::Layer1Blueprint) {
            continue;
        }
        let Binding::ExistingPm { ids, formal_activation: true } = e.binding else {
            continue;
        };
        if ids.is_empty() || !ordered(&ids)
            || ids.iter().any(|id| !FORMAL_PM_METHODS.contains(&id.as_str()))
        {
            return Err(format!("invalid formal production links: {}", e.tech_id));
        }
        for id in ids {
            let gate = rows.entry(id).or_default();
            if !gate.bound_blueprints.insert(e.tech_id.clone()) {
                return Err(format!("duplicate formal production link: {}", e.tech_id));
            }
            gate.required_knowledge.insert(e.tech_id.clone());
            gate.required_knowledge.extend(e.requires.iter().cloned());
        }
    }
    if rows.keys().map(String::as_str).ne(FORMAL_PM_METHODS) {
        return Err("missing promoted formal production link".into());
    }
    Ok(rows)
}

fn checked_auxiliary(b: &Bridge) -> Result<()> {
    match b.auxiliary_results.as_slice() {
        [a] if a.project_id == "timber_testing" && a.record_id == a.project_id
            && a.kind == AuxiliaryKind::StructuralTimberTestMethod
            && !b.entries.iter().any(|e|e.tech_id == a.project_id)
            && !b.prerequisite_only.iter().any(|r|r.tech_id == a.project_id) => Ok(()),
        _ => Err("missing, colliding or remapped auxiliary timber result".into())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    tech_id: String,
    title: String,
    category: String,
    layer: Layer,
    milestone_fact: Option<String>,
    requires: Vec<String>,
    binding: Binding,
    trial: Trial,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    tech_id: String,
    requires: Vec<String>,
}
#[derive(Deserialize)]
enum Layer {
    Layer1Blueprint,
    Layer2Milestone,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Binding {
    ExistingPm {
        ids: Vec<String>,
        #[serde(default)]
        formal_activation: bool,
    },
    Proposed {
        asset_kind: AssetKind,
        object: String,
        travel_mode_anchor: Option<String>,
    },
    Held {
        object: String,
        reason: Hold,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum AssetKind {
    Carrier,
    Equipment,
    Site,
    Institution,
}
#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Hold {
    BauxiteAndAluminiumNotInGoods,
    ElectronicComponentChainAbsent,
    ResinPartUseNotCatalogued,
    AlloyFeedAndSteelGradeAbsent,
    RecordedMediumNotCatalogued,
    WaterSourceAndMaintenanceRequired,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trial {
    scope: Option<PhysicalScope>,
    materials: Vec<String>,
    tool: String,
    site: String,
    skill: String,
    min_level: u8,
    recommended_scale: Scale,
}
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all="snake_case")]
enum PhysicalScope { GrindSteelWithReceivedAbrasive, ClosedWithoutAluminaCharge, ClosedWithoutChromiumCharge }

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Scale {
    Workshop,
    OperatingUnit,
    Institution,
}

#[derive(Deserialize)]
struct Tree {
    technologies: BTreeMap<String, Tech>,
}
#[derive(Deserialize)]
struct Tech {
    name: String,
    category: String,
    prerequisites: Vec<String>,
}
#[derive(Deserialize)]
struct Wave {
    new_technology_ids: Vec<String>,
}
#[derive(Deserialize)]
struct Market {
    commodities: Vec<Good>,
}
#[derive(Deserialize)]
struct Good {
    commodity_id: String,
}
#[derive(Deserialize)]
struct Methods {
    methods: Vec<Method>,
}
#[derive(Deserialize)]
struct Method {
    id: String,
    requires: Vec<String>,
}
#[derive(Deserialize)]
struct Travel {
    modes: Vec<Mode>,
}
#[derive(Deserialize)]
struct Mode {
    mode_id: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct AuditCounts {
    pub blueprints: usize,
    pub fact_links: usize,
    pub references: usize,
    pub existing_pm_rows: usize,
    pub proposed_rows: usize,
    pub held_rows: usize,
    pub goods: usize,
    pub dependency_edges: usize,
    pub by_category: BTreeMap<String, usize>,
}
type Result<T> = std::result::Result<T, String>;
fn decode<T: serde::de::DeserializeOwned>(label: &str, text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|e| format!("{label}: {e}"))
}
fn ensure(ok: bool, error: impl FnOnce() -> String) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(error())
    }
}
fn ordered(v: &[String]) -> bool {
    v.windows(2).all(|s| s[0] < s[1])
}
fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        && s.split('_').all(|p| {
            !matches!(
                p,
                "" | "buff"
                    | "bonus"
                    | "percent"
                    | "percentage"
                    | "multiplier"
                    | "pct"
                    | "bps"
                    | "modifier"
                    | "modifiers"
            )
        })
}
fn assert_dag(graph: &BTreeMap<String, Vec<String>>) -> Result<()> {
    fn visit(
        id: &str,
        g: &BTreeMap<String, Vec<String>>,
        active: &mut BTreeSet<String>,
        done: &mut BTreeSet<String>,
    ) -> Result<()> {
        if done.contains(id) {
            return Ok(());
        }
        ensure(active.insert(id.to_string()), || {
            format!("dependency cycle at {id}")
        })?;
        for pred in g
            .get(id)
            .ok_or_else(|| format!("unknown prerequisite {id}"))?
        {
            visit(pred, g, active, done)?;
        }
        active.remove(id);
        done.insert(id.to_owned());
        Ok(())
    }
    let (mut active, mut done) = (BTreeSet::new(), BTreeSet::new());
    for id in graph.keys() {
        visit(id, graph, &mut active, &mut done)?
    }
    Ok(())
}
// Contract shared with the separate milestone catalog. Links never mean that the
// adoption of a blueprint alone proves the historical fact.
fn fact(id: &str) -> Option<&'static str> {
    Some(match id {
        "moving_assembly" => "moving_assembly_line",
        "synthetic_nitrogen" => "industrial_nitrogen_fixation",
        "powered_flight" => "powered_flight",
        "military_aviation" => "operational_military_aviation",
        "steam_railway" => "first_working_locomotive",
        _ => return None,
    })
}
fn hold(id: &str) -> Option<Hold> {
    Some(match id {
        "electrolytic_aluminium" => Hold::BauxiteAndAluminiumNotInGoods,
        "thermionic_diode" => Hold::ElectronicComponentChainAbsent,
        "phenolic_moulding" => Hold::ResinPartUseNotCatalogued,
        "stainless_steel" => Hold::AlloyFeedAndSteelGradeAbsent,
        "electrical_recording" => Hold::RecordedMediumNotCatalogued,
        "qanat_irrigation" => Hold::WaterSourceAndMaintenanceRequired,
        _ => return None,
    })
}
/// Verify effect eligibility against the PM catalog, identities against both
/// historical tables, and each direct edge (including the 21 reference-only rows).
pub fn audit_catalog(json: &str) -> Result<AuditCounts> {
    let b: Bridge = decode("bridge", json)?;
    checked_auxiliary(&b)?;
    ensure(b.version == 1, || "unsupported bridge version".into())?;
    let tech = decode::<Tree>("legacy", TREE)?.technologies;
    let wave = decode::<Wave>("wave", WAVE)?
        .new_technology_ids
        .into_iter()
        .collect::<BTreeSet<_>>();
    let goods = decode::<Market>("goods", MARKET)?
        .commodities
        .into_iter()
        .map(|v| v.commodity_id)
        .collect::<BTreeSet<_>>();
    let pm = decode::<Methods>("methods", PMS)?.methods;
    let modes = decode::<Travel>("modes", TRAVEL)?
        .modes
        .into_iter()
        .map(|v| v.mode_id)
        .collect::<BTreeSet<_>>();
    ensure(
        tech.len() == 109 && wave.len() == 21 && goods.len() == 67,
        || "upstream identity counts changed".into(),
    )?;
    let expected: BTreeSet<_> = tech
        .keys()
        .filter(|id| !wave.contains(*id))
        .cloned()
        .collect();
    let ref_set: BTreeSet<_> = b
        .prerequisite_only
        .iter()
        .map(|r| r.tech_id.clone())
        .collect();
    let core: BTreeSet<_> = b.entries.iter().map(|r| r.tech_id.clone()).collect();
    ensure(
        b.entries.len() == 88 && core.len() == 88 && core == expected,
        || {
            "core tech ID set must equal legacy minus Wave 1; duplicate, missing or extra row"
                .into()
        },
    )?;
    ensure(b.prerequisite_only.len() == 21 && ref_set == wave, || {
        "reference-only tech ID set mismatch".into()
    })?;
    let mut graph = BTreeMap::new();
    for (id, edges) in b.entries.iter().map(|r| (&r.tech_id, &r.requires)).chain(
        b.prerequisite_only
            .iter()
            .map(|r| (&r.tech_id, &r.requires)),
    ) {
        let mut required = tech
            .get(id)
            .ok_or_else(|| format!("upstream missing {id}"))?
            .prerequisites
            .clone();
        required.sort();
        ensure(ordered(edges) && edges == &required, || {
            format!("{id}: real prerequisite edges differ")
        })?;
        graph.insert(id.clone(), edges.clone());
    }
    assert_dag(&graph)?;
    let mut stats = AuditCounts {
        references: ref_set.len(),
        goods: goods.len(),
        dependency_edges: graph.values().map(Vec::len).sum(),
        ..Default::default()
    };
    let mut designs = BTreeSet::new();
    for e in b.entries {
        let id = &e.tech_id;
        let src = &tech[id];
        ensure(e.title == src.name && e.category == src.category, || {
            format!("{id}: source category or title changed")
        })?;
        *stats.by_category.entry(e.category).or_default() += 1;
        let f = fact(id);
        ensure(f == e.milestone_fact.as_deref(), || {
            format!("{id}: invalid milestone fact reference")
        })?;
        match (&e.layer, f) {
            (Layer::Layer1Blueprint, None) => stats.blueprints += 1,
            (Layer::Layer2Milestone, Some(_)) => stats.fact_links += 1,
            _ => return Err(format!("{id}: wrong layer")),
        }
        let t = &e.trial;
        let scope = match id.as_str() {
            "abrasive_wheels" => Some(PhysicalScope::GrindSteelWithReceivedAbrasive),
            "electrolytic_aluminium" => Some(PhysicalScope::ClosedWithoutAluminaCharge),
            "stainless_steel" => Some(PhysicalScope::ClosedWithoutChromiumCharge),
            _ => None,
        };
        ensure(t.scope == scope, || format!("{id}: inappropriate trial scope"))?;
        if id == "ironworks" {
            ensure(t.materials == ["coke","iron_ore","limestone"], || "ironworks: charge must contain ore, coke and limestone, not the output".into())?;
        }
        ensure(
            !t.materials.is_empty()
                && ordered(&t.materials)
                && t.materials.iter().all(|g| goods.contains(g)),
            || format!("{id}: invalid, repeated or missing material"),
        )?;
        ensure(
            [&t.tool, &t.site, &t.skill].iter().all(|s| slug(s)) && (1..=4).contains(&t.min_level),
            || format!("{id}: invalid tool/site/skill or level"),
        )?;
        // This is a recommendation only, not an actor restriction or free input.
        let _recommendation = &t.recommended_scale;
        let actual: BTreeSet<_> = pm
            .iter()
            .filter(|m| m.requires.contains(id))
            .map(|m| m.id.clone())
            .collect();
        match e.binding {
            Binding::ExistingPm { ids, .. } => {
                ensure(
                    !ids.is_empty()
                        && ordered(&ids)
                        && ids.into_iter().collect::<BTreeSet<_>>() == actual,
                    || format!("{id}: nonexistent, unrelated or omitted direct PM"),
                )?;
                stats.existing_pm_rows += 1;
            }
            Binding::Proposed {
                asset_kind,
                object,
                travel_mode_anchor,
            } => {
                ensure(
                    actual.is_empty()
                        && hold(id).is_none()
                        && slug(&object)
                        && designs.insert(object),
                    || format!("{id}: invalid proposed entity or lost PM"),
                )?;
                let anchor = match id.as_str() {
                    "steam_railway" => Some("regional_train"),
                    "electric_tramway" | "electric_metro" => Some("urban_transit"),
                    _ => None,
                };
                ensure(
                    anchor == travel_mode_anchor.as_deref()
                        && travel_mode_anchor.as_ref().is_none_or(|k| {
                            matches!(asset_kind, AssetKind::Carrier) && modes.contains(k)
                        }),
                    || format!("{id}: invalid travel mode anchor"),
                )?;
                stats.proposed_rows += 1;
            }
            Binding::Held { object, reason } => {
                ensure(
                    actual.is_empty()
                        && hold(id) == Some(reason)
                        && slug(&object)
                        && designs.insert(object),
                    || format!("{id}: invalid production hold or lost PM"),
                )?;
                stats.held_rows += 1;
            }
        }
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn bad(change: impl FnOnce(&mut Value), why: &str) {
        let mut b: Value = serde_json::from_str(BRIDGE).unwrap();
        change(&mut b);
        let e = audit_catalog(&b.to_string()).unwrap_err();
        assert!(e.contains(why), "expected {why}: {e}");
    }
    fn row<'a>(doc: &'a mut Value, id: &str) -> &'a mut Value {
        doc["entries"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r["tech_id"] == id)
            .unwrap()
    }
    #[test]
    fn frozen_catalog_is_complete_and_counts_are_disjoint() {
        let s = audit_catalog(BRIDGE).unwrap();
        assert_eq!(
            (s.blueprints, s.fact_links, s.references, s.goods),
            (83, 5, 21, 67)
        );
        assert_eq!(
            (s.existing_pm_rows, s.proposed_rows, s.held_rows),
            (31, 51, 6)
        );
        assert_eq!(s.existing_pm_rows + s.proposed_rows + s.held_rows, 88);
        assert_eq!(s.dependency_edges, 114);
        assert_eq!(
            s.by_category.values().copied().collect::<Vec<_>>(),
            vec![22; 4]
        );
    }
    #[test]
    fn missing_and_duplicate_core_are_rejected() {
        bad(
            |b| {
                b["entries"].as_array_mut().unwrap().pop();
            },
            "core tech ID set",
        );
        bad(
            |b| {
                b["entries"][0] = b["entries"][1].clone();
            },
            "core tech ID set",
        );
    }
    #[test]
    fn wave_id_is_not_a_core_blueprint() {
        bad(
            |b| {
                b["entries"][0]["tech_id"] = json!("machine_tools");
            },
            "core tech ID set",
        );
        bad(
            |b| {
                b["prerequisite_only"][0]["tech_id"] = json!("steam_railway");
            },
            "reference-only tech ID set",
        );
    }
    #[test]
    fn deny_percent_channels_at_every_level() {
        bad(|b| b["buff"] = json!(20), "unknown field");
        bad(
            |b| row(b, "steam_railway")["modifiers"] = json!({"transport_capacity":90}),
            "unknown field",
        );
        bad(
            |b| row(b, "ironworks")["binding"]["output_percent"] = json!(4),
            "unknown field",
        );
        bad(
            |b| row(b, "soil_survey")["trial"]["input_discount"] = json!(5),
            "unknown field",
        );
        bad(
            |b| b["prerequisite_only"][0]["efficiency"] = json!(120),
            "unknown field",
        );
        bad(
            |b| row(b, "telephone_repeaters")["binding"]["object"] = json!("output_bonus"),
            "invalid proposed entity",
        );
        bad(
            |b| row(b, "field_trials")["trial"]["tool"] = json!("+10%"),
            "invalid tool/site/skill",
        );
    }
    #[test]
    fn illegal_materials_empty_materials_and_empty_skills_are_rejected() {
        for v in [
            json!([]),
            json!(["paper", "paper"]),
            json!(["chromium_ore"]),
        ] {
            bad(
                |b| row(b, "gauge_blocks")["trial"]["materials"] = v,
                "invalid, repeated or missing material",
            );
        }
        bad(
            |b| row(b, "gauge_blocks")["trial"]["skill"] = json!(""),
            "invalid tool/site/skill",
        );
        bad(
            |b| row(b, "gauge_blocks")["trial"]["min_level"] = json!(0),
            "invalid tool/site/skill",
        );
        bad(
            |b| row(b, "gauge_blocks")["trial"]["recommended_scale"] = json!("free_money"),
            "unknown variant",
        );
    }
    #[test]
    fn unrelated_fictional_and_omitted_pm_are_rejected() {
        bad(
            |b| row(b, "cream_separator")["binding"]["ids"] = json!(["steelworks"]),
            "unrelated or omitted direct PM",
        );
        bad(
            |b| row(b, "cream_separator")["binding"]["ids"] = json!(["cream.fake"]),
            "unrelated or omitted direct PM",
        );
        bad(
            |b| {
                row(b, "ironworks")["binding"]["ids"]
                    .as_array_mut()
                    .unwrap()
                    .pop();
            },
            "unrelated or omitted direct PM",
        );
        bad(
            |b| {
                row(b, "cream_separator")["binding"] =
                    json!({"kind":"proposed","object":"separator","asset_kind":"equipment"})
            },
            "invalid proposed entity",
        );
    }
    #[test]
    fn missing_material_chain_does_not_become_an_executable_pm() {
        bad(
            |b| {
                row(b, "stainless_steel")["binding"] =
                    json!({"kind":"existing_pm","ids":["steelworks"]})
            },
            "unrelated or omitted direct PM",
        );
        bad(
            |b| {
                row(b, "electrolytic_aluminium")["binding"] =
                    json!({"kind":"proposed","asset_kind":"site","object":"smelter"})
            },
            "invalid proposed entity",
        );
        bad(
            |b| {
                row(b, "thermionic_diode")["binding"]["reason"] =
                    json!("water_source_and_maintenance_required")
            },
            "invalid production hold",
        );
    }
    #[test]
    fn milestone_is_a_specific_fact_reference_not_an_unlock() {
        bad(
            |b| row(b, "powered_flight")["milestone_fact"] = json!("moving_assembly_line"),
            "invalid milestone",
        );
        bad(
            |b| row(b, "gauge_blocks")["layer"] = json!("Layer2Milestone"),
            "wrong layer",
        );
        bad(
            |b| row(b, "powered_flight")["unlock_all"] = json!(true),
            "unknown field",
        );
    }
    #[test]
    fn genuine_mode_anchor_is_not_a_new_carrier_or_free_capacity() {
        bad(
            |b| row(b, "steam_railway")["binding"]["travel_mode_anchor"] = json!("urban_transit"),
            "travel mode anchor",
        );
        bad(
            |b| row(b, "hospital_ships")["binding"]["travel_mode_anchor"] = json!("hospital_ship"),
            "travel mode anchor",
        );
        bad(
            |b| row(b, "electric_tramway")["binding"]["capacity"] = json!(100),
            "unknown field",
        );
    }
    #[test]
    fn exact_edges_for_core_and_reference_only_checked() {
        bad(
            |b| row(b, "powered_flight")["requires"] = json!([]),
            "real prerequisite edges",
        );
        bad(
            |b| b["prerequisite_only"][0]["requires"] = json!(["unknown"]),
            "real prerequisite edges",
        );
    }
    #[test]
    fn graph_rejects_cycles_and_dangling_edges_including_reference_only_nodes() {
        let mut g = BTreeMap::from([
            ("core".into(), vec!["reference".into()]),
            ("reference".into(), vec!["core".into()]),
        ]);
        assert!(assert_dag(&g).unwrap_err().contains("cycle"));
        g.remove("core");
        assert!(assert_dag(&g).unwrap_err().contains("unknown prerequisite"));
    }
    #[test]
    fn order_of_catalog_rows_cannot_change_counts_or_dependency_resolution() {
        let mut data: Value = serde_json::from_str(BRIDGE).unwrap();
        data["entries"].as_array_mut().unwrap().reverse();
        data["prerequisite_only"].as_array_mut().unwrap().reverse();
        assert_eq!(
            audit_catalog(&data.to_string()).unwrap(),
            audit_catalog(BRIDGE).unwrap()
        );
    }
}
