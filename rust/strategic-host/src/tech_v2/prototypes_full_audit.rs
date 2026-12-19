//! Audit of the physical trial supplement. Coverage means a catalogue decision,
//! not a grant of knowledge or permission to operate a factory. An otherwise
//! valid project may be sealed, or its local site or input lots may be absent.
//! Kept independent of host registration; this module never posts stock or cash.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const BASE: &str = include_str!("../../../../data/tech_v2/prototypes_1900.json");
const EXTRA: &str = include_str!("../../../../data/tech_v2/prototypes_extra_54.json");
const BRIDGE: &str = include_str!("../../../../data/tech_v2/tech_pm_bridge_1900.json");
const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    pub good_id: String,
    /// One thousandth of this good's *own* registered unit, per independent trial.
    pub milliunits: u64,
}
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SiteCondition {
    /// Stable ID within the project, separate from the player-facing text.
    pub id: String,
    pub label: String,
}
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum Trial {
    Conditional {
        materials: Vec<Charge>,
        conditions: Vec<SiteCondition>,
        min_workers: u32,
        labour_hours_per_trial: u32,
        minimum_days_per_trial: u32,
        repeat_successes: u8,
        verification: String,
    },
    // Deliberately cannot carry a runnable recipe or a reward.
    Sealed {
        constraint: String,
        missing: String,
    },
}
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub technology_id: String,
    pub title: String,
    pub requires: Vec<String>,
    pub suggested_scale: String,
    pub site: String,
    pub tool: String,
    pub skill: String,
    pub min_level: u8,
    pub trial: Trial,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Supplement {
    version: u16,
    projects: Vec<Project>,
}

/// Pass only physically available material/crew at this one assigned site.
/// `conditions` must be certified facts about this project, site and input lots
/// (not flags accumulated across different workshops or differently graded lots).
/// This is a preflight query. It neither spends inputs nor completes a trial.
pub struct TrialSite<'a> {
    pub kind: &'a str,
    pub tools: &'a BTreeSet<String>,
    pub knowledge: &'a BTreeSet<String>,
    pub crew_skill: &'a str,
    pub crew_level: u8,
    pub available_workers: u32,
    pub available_hours: u32,
    pub stock: &'a BTreeMap<String, u64>,
    pub conditions: &'a BTreeSet<String>,
}
impl Project {
    pub fn can_begin_at(&self, site: &TrialSite<'_>) -> bool {
        // Also fail closed for stale/deserialized project definitions supplied
        // directly to the public preflight API, not just validated catalogue rows.
        if matches!(self.technology_id.as_str(),"electrolytic_aluminium" | "stainless_steel") {
            return false;
        }
        let Trial::Conditional {
            materials,
            conditions,
            min_workers,
            ..
        } = &self.trial
        else {
            return false;
        };
        self.site == site.kind
            && site.tools.contains(&self.tool)
            && self.skill == site.crew_skill
            && site.crew_level >= self.min_level
            && site.available_workers >= *min_workers
            && site.available_hours > 0
            && self.requires.iter().all(|id| site.knowledge.contains(id))
            && conditions.iter().all(|c| site.conditions.contains(&c.id))
            && materials
                .iter()
                .all(|c| site.stock.get(&c.good_id).copied().unwrap_or(0) >= c.milliunits)
    }
}

#[derive(Deserialize)]
struct Goods {
    commodities: Vec<Good>,
}
#[derive(Deserialize)]
struct Good {
    commodity_id: String,
}
#[derive(Deserialize)]
struct Baseline {
    projects: Vec<Original>,
}
#[derive(Deserialize)]
struct Original {
    technology_id: String,
    materials: BTreeMap<String, u64>,
}
#[derive(Deserialize)]
struct Bridge {
    entries: Vec<Entry>,
    prerequisite_only: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    tech_id: String,
    requires: Vec<String>,
}
#[derive(Deserialize)]
struct Entry {
    tech_id: String,
    title: String,
    requires: Vec<String>,
    layer: String,
    binding: Binding,
    trial: BridgeTrial,
}
#[derive(Deserialize)]
struct Binding {
    kind: String,
    reason: Option<String>,
}
#[derive(Deserialize)]
struct BridgeTrial {
    tool: String,
    site: String,
    skill: String,
    min_level: u8,
    recommended_scale: String,
}
fn parse<T: serde::de::DeserializeOwned>(s: &str) -> Result<T> {
    serde_json::from_str(s).map_err(|e| e.to_string())
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == b'_')
}
fn set<'a>(what: &str, it: impl Iterator<Item = &'a String>) -> Result<BTreeSet<String>> {
    let mut s = BTreeSet::new();
    for k in it {
        if !id(k) || !s.insert(k.clone()) {
            return Err(format!("invalid/duplicate {what}: {k}"));
        }
    }
    Ok(s)
}
fn validate_graph(graph: &BTreeMap<String, Vec<String>>) -> Result<()> {
    fn visit<'a>(
        v: &'a str,
        g: &'a BTreeMap<String, Vec<String>>,
        path: &mut BTreeSet<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> Result<()> {
        if done.contains(v) {
            return Ok(());
        }
        let deps = g
            .get(v)
            .ok_or_else(|| format!("unknown prerequisite {v}"))?;
        if !path.insert(v) {
            return Err(format!("cyclic prerequisite: {v}"));
        }
        for d in deps {
            visit(d, g, path, done)?;
        }
        path.remove(v);
        done.insert(v);
        Ok(())
    }
    let (mut path, mut done) = (BTreeSet::new(), BTreeSet::new());
    for k in graph.keys() {
        visit(k, graph, &mut path, &mut done)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Audit {
    pub existing_blueprints: BTreeSet<String>,
    pub existing_non_blueprints: BTreeSet<String>,
    pub supplemental: BTreeMap<String, Project>,
    pub sealed: BTreeSet<String>,
}
pub fn built_in() -> Result<Audit> {
    audit(BASE, EXTRA, BRIDGE, GOODS)
}

pub fn audit(base: &str, extra: &str, bridge: &str, goods: &str) -> Result<Audit> {
    let (base, extra, bridge, goods): (Baseline, Supplement, Bridge, Goods) =
        (parse(base)?, parse(extra)?, parse(bridge)?, parse(goods)?);
    let permitted = set("good", goods.commodities.iter().map(|x| &x.commodity_id))?;
    if permitted.len() != 67 {
        return Err("expected 67 standard goods".into());
    }
    let old = set(
        "baseline project",
        base.projects.iter().map(|x| &x.technology_id),
    )?;
    if old.len() != 29 {
        return Err("expected 29 original projects".into());
    }
    for p in &base.projects {
        if p.materials.is_empty()
            || p.materials
                .iter()
                .any(|(id, n)| !permitted.contains(id) || *n == 0)
        {
            return Err(format!("invalid original inputs: {}", p.technology_id));
        }
    }
    let mut graph = BTreeMap::new();
    for (k, r) in bridge
        .entries
        .iter()
        .map(|x| (&x.tech_id, &x.requires))
        .chain(
            bridge
                .prerequisite_only
                .iter()
                .map(|x| (&x.tech_id, &x.requires)),
        )
    {
        set("dependency", r.iter())?;
        if !id(k) || graph.insert(k.clone(), r.clone()).is_some() {
            return Err(format!("duplicate/invalid graph vertex {k}"));
        }
    }
    validate_graph(&graph)?;
    if bridge.entries.len() != 88
        || bridge.prerequisite_only.len() != 21
        || bridge
            .entries
            .iter()
            .any(|x| !matches!(x.layer.as_str(), "Layer1Blueprint" | "Layer2Milestone"))
    {
        return Err("unexpected bridge dimensions/layer".into());
    }
    let concrete: BTreeMap<_, _> = bridge
        .entries
        .iter()
        .filter(|x| x.layer == "Layer1Blueprint")
        .map(|x| (x.tech_id.clone(), x))
        .collect();
    let wanted: BTreeSet<_> = concrete.keys().cloned().collect();
    let existing: BTreeSet<_> = wanted.intersection(&old).cloned().collect();
    let omitted: BTreeSet<_> = old.difference(&wanted).cloned().collect();
    let missing: BTreeSet<_> = wanted.difference(&old).cloned().collect();
    if wanted.len() != 83 || existing.len() != 25 || missing.len() != 58 || extra.version != 1 {
        return Err("expected 83 concrete blueprints, 25 original matches, 58 gaps; unsupported version or baseline drift".into());
    }
    let actual = set(
        "supplemental project",
        extra.projects.iter().map(|p| &p.technology_id),
    )?;
    if actual != missing {
        return Err(format!(
            "misaligned supplement: omitted {:?}, unexpected {:?}",
            missing.difference(&actual),
            actual.difference(&missing)
        ));
    }
    let mut projects = BTreeMap::new();
    let mut sealed = BTreeSet::new();
    for mut p in extra.projects {
        let k = p.technology_id.clone();
        let e = concrete[&k];
        p.requires.sort();
        if set("project dependency", p.requires.iter())? != e.requires.iter().cloned().collect()
            || p.title != e.title
            || p.site != e.trial.site
            || p.tool != e.trial.tool
            || p.skill != e.trial.skill
            || p.min_level == 0
            || p.min_level != e.trial.min_level
            || p.suggested_scale != e.trial.recommended_scale
            || !matches!(
                p.suggested_scale.as_str(),
                "workshop" | "operating_unit" | "institution"
            )
        {
            return Err(format!("inconsistent trial identity or prerequisites: {k}"));
        }
        match &mut p.trial {
            Trial::Sealed {
                constraint,
                missing,
            } => {
                let physical = match e.binding.reason.as_deref() {
                    Some("recorded_medium_not_catalogued") => Some("recording_blank"),
                    Some("bauxite_and_aluminium_not_in_goods") => Some("alumina_charge_and_metal"),
                    Some("alloy_feed_and_steel_grade_absent") => {
                        Some("chromium_feed_and_identified_grade")
                    }
                    Some("electronic_component_chain_absent") => Some("vacuum_tube_components"),
                    _ => None,
                };
                if e.binding.kind != "held"
                    || physical != Some(constraint.as_str())
                    || missing.trim().is_empty()
                {
                    return Err(format!("unsupported seal {k}"));
                }
                sealed.insert(k.clone());
            }
            Trial::Conditional {
                materials,
                conditions,
                min_workers,
                labour_hours_per_trial,
                minimum_days_per_trial,
                repeat_successes,
                verification,
            } => {
                let charged = set("trial input", materials.iter().map(|m| &m.good_id))?;
                let gates = set("site condition", conditions.iter().map(|c| &c.id))?;
                if k == "ironworks" && (charged != ["coke","iron_ore","limestone"].map(String::from).into()
                    || gates != ["blast_furnace_and_blast","flux_grade","ore_and_coke_grade"].map(String::from).into()) {
                    return Err("ironworks: incomplete furnace, feed or flux".into());
                }
                if charged.is_empty()
                    || !charged.is_subset(&permitted)
                    || materials.iter().any(|m| m.milliunits == 0)
                    || gates.is_empty()
                    || conditions.iter().any(|c| c.label.trim().is_empty())
                    || *min_workers == 0
                    || *labour_hours_per_trial == 0
                    || *minimum_days_per_trial == 0
                    || *repeat_successes < 2
                    || verification.trim().is_empty()
                {
                    return Err(format!("invalid physical trial: {k}"));
                }
                // A qanat maintenance trial is NOT a release of unrestricted irrigation production.
                // No amount of paper, labour or lumber creates water, grade or access.
                if e.binding.kind == "held"
                    && !(k == "qanat_irrigation"
                        && e.binding.reason.as_deref()
                            == Some("water_source_and_maintenance_required")
                        && [
                            "replenished_aquifer",
                            "gravity_head_gallery",
                            "maintained_access_shafts",
                            "local_water_rights_mandate",
                        ]
                        .iter()
                        .all(|g| gates.contains(*g)))
                {
                    return Err(format!("unresolved held binding: {k}"));
                }
                materials.sort_by(|a, b| a.good_id.cmp(&b.good_id));
                conditions.sort_by(|a, b| a.id.cmp(&b.id));
            }
        }
        projects.insert(k, p);
    }
    let expected: BTreeSet<String> = [
        "electrical_recording",
        "electrolytic_aluminium",
        "stainless_steel",
        "thermionic_diode",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    if sealed != expected {
        return Err("unexpected physical supply seals".into());
    }
    Ok(Audit {
        existing_blueprints: existing,
        existing_non_blueprints: omitted,
        supplemental: projects,
        sealed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn changed(extra: impl FnOnce(&mut Value)) -> Result<Audit> {
        let mut v: Value = parse(EXTRA)?;
        extra(&mut v);
        audit(BASE, &v.to_string(), BRIDGE, GOODS)
    }
    fn row<'a>(v: &'a mut Value, id: &str) -> &'a mut Value {
        v["projects"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|x| x["technology_id"] == id)
            .unwrap()
    }
    fn conditions(p: &Project) -> BTreeSet<String> {
        if let Trial::Conditional { conditions, .. } = &p.trial {
            conditions.iter().map(|v| v.id.clone()).collect()
        } else {
            BTreeSet::new()
        }
    }
    #[test]
    fn actual_intersection_not_29_plus_54() {
        let a = built_in().unwrap();
        assert_eq!(a.existing_blueprints.len(), 25);
        let exceptions = [
            "chemical_processing",
            "moving_assembly",
            "synthetic_nitrogen",
            "timber_testing",
        ]
        .map(str::to_string)
        .into_iter()
        .collect();
        assert_eq!(a.existing_non_blueprints, exceptions);
        assert_eq!(a.supplemental.len(), 58);
        assert_eq!(a.existing_blueprints.len() + a.supplemental.len(), 83);
        assert_eq!(
            a.supplemental
                .values()
                .filter(|p| matches!(&p.trial, Trial::Conditional { .. }))
                .count(),
            54
        );
        assert_eq!(a.sealed.len(), 4);
    }
    #[test]
    fn missing_row_and_repeated_row_fail_separately() {
        assert!(changed(|v| {
            v["projects"].as_array_mut().unwrap().pop();
        })
        .is_err());
        assert!(changed(|v| {
            let x = v["projects"][0].clone();
            v["projects"].as_array_mut().unwrap().push(x);
        })
        .is_err());
    }
    #[test]
    fn replacing_a_gap_by_an_old_or_milestone_id_fails() {
        for alias in ["metric_standards", "moving_assembly", "made_up_project"] {
            assert!(changed(|v| v["projects"][0]["technology_id"] = json!(alias)).is_err());
        }
    }
    #[test]
    fn physical_charges_reject_unknown_zero_negative_or_duplicate() {
        for (key, value) in [
            ("good_id", json!("invented_feed")),
            ("milliunits", json!(0)),
            ("milliunits", json!(-1)),
        ] {
            assert!(
                changed(|v| row(v, "ironworks")["trial"]["materials"][0][key] = value).is_err()
            );
        }
        assert!(changed(|v| {
            let m = row(v, "ironworks")["trial"]["materials"]
                .as_array_mut()
                .unwrap();
            m.push(m[0].clone());
        })
        .is_err());
    }
    #[test]
    fn percent_buff_cash_shortcut_and_developer_notes_not_in_schema() {
        for key in [
            "output_bonus_bp",
            "cash_price",
            "historical_basis",
            "context_year",
            "reference",
        ] {
            assert!(changed(|v| v["projects"][0][key] = json!(10)).is_err());
        }
        assert!(changed(|v| v["projects"][0]["trial"]["buff"] = json!(20)).is_err());
        for forbidden in ["待人工复核", "模型估计", "仅供参考", "http://", "https://"]
        {
            assert!(!EXTRA.contains(forbidden));
        }
    }
    #[test]
    fn complete_prerequisite_graph_rejects_cycle_and_dangling_id() {
        for parent in ["ac_mainline", "no_such_vertex"] {
            let mut v: Value = parse(BRIDGE).unwrap();
            // Travel through a bridge-only prerequisite and back to a concrete blueprint.
            let node = v["prerequisite_only"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|x| x["tech_id"] == "ac_distribution")
                .unwrap();
            node["requires"] = json!([parent]);
            assert!(audit(BASE, EXTRA, &v.to_string(), GOODS).is_err());
        }
    }
    #[test]
    fn supplement_cannot_skip_an_existing_prerequisite() {
        assert!(changed(|v| row(v, "ac_mainline")["requires"] = json!([])).is_err());
    }
    #[test]
    fn held_items_cannot_be_opened_by_copying_any_other_recipe() {
        for key in [
            "electrical_recording",
            "electrolytic_aluminium",
            "stainless_steel",
            "thermionic_diode",
        ] {
            assert!(changed(|v| {
                let r = row(v, "synthetic_graphite")["trial"].clone();
                row(v, key)["trial"] = r;
            })
            .is_err());
        }
        assert!(changed(
            |v| row(v, "stainless_steel")["trial"]["constraint"] = json!("recording_blank")
        )
        .is_err());
    }
    #[test]
    fn qanat_needs_actual_water_head_and_maintenance() {
        let a = built_in().unwrap();
        let p = &a.supplemental["qanat_irrigation"];
        let Trial::Conditional {
            materials,
            min_workers,
            ..
        } = &p.trial
        else {
            panic!()
        };
        let stock = materials
            .iter()
            .map(|x| (x.good_id.clone(), x.milliunits))
            .collect();
        let tools = [p.tool.clone()].into_iter().collect();
        let known = p.requires.iter().cloned().collect();
        let all = conditions(p);
        let allowed = |facts: &BTreeSet<String>| {
            p.can_begin_at(&TrialSite {
                kind: &p.site,
                tools: &tools,
                knowledge: &known,
                crew_skill: &p.skill,
                crew_level: p.min_level,
                available_workers: *min_workers,
                available_hours: 1,
                stock: &stock,
                conditions: facts,
            })
        };
        assert!(allowed(&all));
        for gate in &all {
            let mut incomplete = all.clone();
            incomplete.remove(gate);
            assert!(!allowed(&incomplete));
        }
        assert!(changed(|v| {
            row(v, "qanat_irrigation")["trial"]["conditions"]
                .as_array_mut()
                .unwrap()
                .pop();
        })
        .is_err());
    }
    #[test]
    fn furnace_requires_ore_coke_flux_equipment_and_workers() {
        let a = built_in().unwrap();
        let p = &a.supplemental["ironworks"];
        let Trial::Conditional {
            materials,
            min_workers,
            ..
        } = &p.trial
        else {
            panic!()
        };
        let mut stock: BTreeMap<_, _> = materials
            .iter()
            .map(|m| (m.good_id.clone(), m.milliunits))
            .collect();
        assert_eq!(
            stock.keys().map(String::as_str).collect::<Vec<_>>(),
            ["coke", "iron_ore", "limestone"]
        );
        let tools = [p.tool.clone()].into_iter().collect();
        let know = p.requires.iter().cloned().collect();
        let facts = conditions(p);
        let can = |s: &BTreeMap<String, u64>, t: &BTreeSet<String>, n: u32, h: u32| {
            p.can_begin_at(&TrialSite {
                kind: &p.site,
                tools: t,
                knowledge: &know,
                crew_skill: &p.skill,
                crew_level: p.min_level,
                available_workers: n,
                available_hours: h,
                stock: s,
                conditions: &facts,
            })
        };
        assert!(can(&stock, &tools, *min_workers, 1));
        assert!(!can(&stock, &tools, *min_workers, 0));
        assert!(!can(&stock, &BTreeSet::new(), *min_workers, 1));
        assert!(!can(&stock, &tools, *min_workers - 1, 1));
        stock.insert("pig_iron".into(), u64::MAX);
        stock.insert("iron_ore".into(), 0);
        assert!(!can(&stock, &tools, *min_workers, 1));
    }
    #[test]
    fn sealed_definition_denies_even_a_fully_stocked_facility() {
        let a = built_in().unwrap();
        let all: Goods = parse(GOODS).unwrap();
        let stock = all
            .commodities
            .into_iter()
            .map(|g| (g.commodity_id, u64::MAX))
            .collect();
        for id in a.sealed {
            let p = &a.supplemental[&id];
            let tools = [p.tool.clone()].into_iter().collect();
            let know = p.requires.iter().cloned().collect();
            let facts = BTreeSet::new();
            assert!(!p.can_begin_at(&TrialSite {
                kind: &p.site,
                tools: &tools,
                knowledge: &know,
                crew_skill: &p.skill,
                crew_level: 255,
                available_workers: u32::MAX,
                available_hours: u32::MAX,
                stock: &stock,
                conditions: &facts
            }));
        }
    }
    #[test]
    fn relabeling_a_conditional_project_cannot_start_a_sealed_alloy() {
        let a = built_in().unwrap();
        let mut p=a.supplemental["ironworks"].clone();
        let stock=match &p.trial {
            Trial::Conditional{materials,..}=>materials.iter().map(|m|(m.good_id.clone(),m.milliunits)).collect(),
            _=>panic!(),
        };
        let tools=[p.tool.clone()].into();
        let facts=conditions(&p);
        let know=p.requires.iter().cloned().collect();
        let original=p.clone();
        let site=TrialSite { kind:&original.site,tools:&tools,knowledge:&know,
            crew_skill:&original.skill,crew_level:255,available_workers:999,available_hours:999,
            stock:&stock,conditions:&facts };
        assert!(p.can_begin_at(&site));
        for id in ["electrolytic_aluminium","stainless_steel"] {
            p.technology_id=id.into();
            assert!(!p.can_begin_at(&site));
        }
    }
    #[test]
    fn crop_reproduction_requires_parents_seasons_and_repeated_observations() {
        let a = built_in().unwrap();
        let p = &a.supplemental["double_cross_maize"];
        assert!(conditions(p).contains("four_inbred_lines"));
        let Trial::Conditional {
            materials,
            minimum_days_per_trial,
            repeat_successes,
            ..
        } = &p.trial
        else {
            panic!()
        };
        assert!(materials.iter().any(|m| m.good_id == "maize"));
        assert!(*minimum_days_per_trial >= 300 && *repeat_successes >= 2);
    }
    #[test]
    fn timing_repetition_and_grade_facts_cannot_be_empty() {
        for k in [
            "minimum_days_per_trial",
            "min_workers",
            "labour_hours_per_trial",
            "repeat_successes",
        ] {
            assert!(changed(|v| row(v, "early_wheat")["trial"][k] = json!(0)).is_err());
        }
        assert!(changed(|v| row(v, "early_wheat")["trial"]["conditions"] = json!([])).is_err());
    }
    #[test]
    fn duplicate_goods_or_nonstandard_directory_fail() {
        let mut g: Value = parse(GOODS).unwrap();
        let x = g["commodities"][0].clone();
        g["commodities"][1] = x;
        assert!(audit(BASE, EXTRA, BRIDGE, &g.to_string()).is_err());
    }
    #[test]
    fn deterministic_under_reverse_order_and_readback() {
        let initial = built_in().unwrap();
        let reversed = changed(|v| {
            let rows = v["projects"].as_array_mut().unwrap();
            rows.reverse();
            for p in rows {
                p["requires"].as_array_mut().unwrap().reverse();
                for k in ["conditions", "materials"] {
                    if let Some(a) = p["trial"].get_mut(k).and_then(Value::as_array_mut) {
                        a.reverse();
                    }
                }
            }
        })
        .unwrap();
        let bytes = serde_json::to_vec(&initial).unwrap();
        let stored = Supplement {
            version: 1,
            projects: initial.supplemental.values().cloned().collect(),
        };
        let loaded = audit(
            BASE,
            &serde_json::to_string(&stored).unwrap(),
            BRIDGE,
            GOODS,
        )
        .unwrap();
        assert_eq!(bytes, serde_json::to_vec(&loaded).unwrap());
        assert_eq!(bytes, serde_json::to_vec(&reversed).unwrap());
        assert_eq!(bytes, serde_json::to_vec(&built_in().unwrap()).unwrap());
    }
}
