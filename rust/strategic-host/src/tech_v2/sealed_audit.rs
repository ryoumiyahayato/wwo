//! Site-scoped, read-only evidence gates. No recipe here mints a good, a capability or knowledge.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const SPEC: &str = include_str!("../../../../data/tech_v2/sealed_and_prereq_27.json");
const BRIDGE: &str = include_str!("../../../../data/tech_v2/tech_pm_bridge_1900.json");
const EXPANSION: &str = include_str!("../../../../data/tech_v2/pm_expansion_51.json");
const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordKind {
    FacilityRecord,
    PrerequisiteRecord,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    pub tech_id: String,
    pub kind: RecordKind,
    pub requires: Vec<String>,
    pub capabilities: Vec<String>,
    /// Consumption readings, not bills of materials: the actual ledger amount must be positive.
    pub metered_goods: Vec<String>,
    pub observations: Vec<String>,
    pub acceptance: String,
    pub subject: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    version: u8,
    rows: Vec<Gate>,
}

#[derive(Deserialize)]
struct Bridge {
    prerequisite_only: Vec<Dependency>,
    entries: Vec<Core>,
}
#[derive(Deserialize)]
struct Dependency {
    tech_id: String,
    requires: Vec<String>,
}
#[derive(Deserialize)]
struct Core {
    tech_id: String,
    requires: Vec<String>,
    binding: Binding,
}
#[derive(Deserialize)]
struct Binding {
    kind: String,
    #[serde(default)]
    object: String,
}
#[derive(Deserialize)]
struct Expansion {
    entries: Vec<TechId>,
}
#[derive(Deserialize)]
struct TechId {
    tech_id: String,
}
#[derive(Deserialize)]
struct Goods {
    commodities: Vec<Good>,
}
#[derive(Deserialize)]
struct Good {
    commodity_id: String,
}

/// Exact scope of the host's authoritative receipts. Keys from other runs cannot be pooled.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Scope {
    pub organization: String,
    pub site: String,
    pub operation: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Attestation {
    pub scope: Scope,
    pub source_record: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MeteredUse {
    pub attestation: Attestation,
    /// In the host ledger's smallest unit for this good. Not a stock balance or a promise.
    pub consumed_units: u64,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AcceptedObject {
    pub attestation: Attestation,
    pub subject: String,
    pub acceptance: String,
    pub object_id: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SiteCase {
    pub scope: Scope,
    /// Qualified knowledge present at this site, not the national technology list.
    pub local_knowledge: BTreeSet<String>,
    pub capabilities: BTreeMap<String, Attestation>,
    pub metered_use: BTreeMap<String, MeteredUse>,
    pub observations: BTreeMap<String, Attestation>,
    pub accepted_object: Option<AcceptedObject>,
}
impl SiteCase {
    fn owns(&self, a: &Attestation) -> bool {
        a.scope == self.scope && !a.source_record.trim().is_empty()
    }
}
fn required_feed(id: &str) -> Option<&'static str> {
    match id {
        "electrolytic_aluminium" => Some("assayed_alumina_lot_charged"),
        "stainless_steel" => Some("iron_base_and_chromium_charge_traced"),
        _ => None,
    }
}
/// Return a borrowed reference to an *existing* accepted object or qualification.
impl Gate {
    pub fn accepted<'a>(&self, case: &'a SiteCase) -> Option<&'a AcceptedObject> {
        if required_feed(&self.tech_id).is_some_and(|f|
            case.observations.get(f).is_none_or(|att| !case.owns(att))) {
            return None;
        }
        let s = &case.scope;
        if [&s.organization, &s.site, &s.operation]
            .iter()
            .any(|x| x.trim().is_empty())
            || !self
                .requires
                .iter()
                .all(|x| case.local_knowledge.contains(x))
            || !self
                .capabilities
                .iter()
                .all(|x| case.capabilities.get(x).is_some_and(|a| case.owns(a)))
            || !self
                .observations
                .iter()
                .all(|x| case.observations.get(x).is_some_and(|a| case.owns(a)))
            || !self.metered_goods.iter().all(|x| {
                case.metered_use
                    .get(x)
                    .is_some_and(|a| a.consumed_units > 0 && case.owns(&a.attestation))
            })
        {
            return None;
        }
        case.accepted_object.as_ref().filter(|o| {
            case.owns(&o.attestation)
                && !o.object_id.trim().is_empty()
                && o.subject == self.subject
                && o.acceptance == self.acceptance
        })
    }
}

type Catalog = BTreeMap<String, Gate>;
fn read<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, String> {
    serde_json::from_str(s).map_err(|e| e.to_string())
}
fn unique<'a>(v: impl Iterator<Item = &'a str>) -> Result<BTreeSet<&'a str>, String> {
    let mut s = BTreeSet::new();
    for x in v {
        if !s.insert(x) {
            return Err(format!("duplicate: {x}"));
        }
    }
    Ok(s)
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.split('_').all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_lowercase())
                && !matches!(
                    p,
                    "buff"
                        | "bonus"
                        | "modifier"
                        | "percent"
                        | "pct"
                        | "multiplier"
                        | "provenance"
                        | "historical"
                        | "estimate"
                        | "citation"
                )
        })
}
fn check_list(xs: &mut [String]) -> Result<(), String> {
    if let Some(x) = xs.iter().find(|x| !token(x)) {
        return Err(format!("not a domain key: {x}"));
    }
    unique(xs.iter().map(String::as_str))?;
    xs.sort();
    Ok(())
}
fn acyclic(graph: &BTreeMap<String, Vec<String>>) -> Result<(), String> {
    fn visit<'a>(
        key: &'a str,
        graph: &'a BTreeMap<String, Vec<String>>,
        visiting: &mut BTreeSet<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> Result<(), String> {
        if done.contains(key) {
            return Ok(());
        }
        if !visiting.insert(key) {
            return Err(format!("cycle: {key}"));
        }
        for next in graph
            .get(key)
            .ok_or_else(|| format!("missing dependency: {key}"))?
        {
            visit(next, graph, visiting, done)?;
        }
        visiting.remove(key);
        done.insert(key);
        Ok(())
    }
    let (mut visiting, mut done) = (BTreeSet::new(), BTreeSet::new());
    for k in graph.keys() {
        visit(k, graph, &mut visiting, &mut done)?;
    }
    Ok(())
}
/// Validate the complete bridge, then overlay only the held and prerequisite-only gate sets.
pub fn audited_catalog() -> Result<BTreeMap<String, Gate>, String> {
    audit(SPEC, BRIDGE, EXPANSION, GOODS)
}
fn audit(spec: &str, bridge: &str, expansion: &str, goods: &str) -> Result<Catalog, String> {
    let spec: Spec = read(spec)?;
    let b: Bridge = read(bridge)?;
    let goods: Goods = read(goods)?;
    let exp: Expansion = read(expansion)?;
    let allowed = unique(goods.commodities.iter().map(|g| g.commodity_id.as_str()))?;
    let commissioned = unique(exp.entries.iter().map(|g| g.tech_id.as_str()))?;
    let core = unique(b.entries.iter().map(|r| r.tech_id.as_str()))?;
    let prereq = unique(b.prerequisite_only.iter().map(|r| r.tech_id.as_str()))?;
    let held: BTreeMap<_, _> = b
        .entries
        .iter()
        .filter(|r| r.binding.kind == "held")
        .map(|r| (r.tech_id.as_str(), r.binding.object.as_str()))
        .collect();
    let proposed: BTreeSet<_> = b
        .entries
        .iter()
        .filter(|r| r.binding.kind == "proposed")
        .map(|r| r.tech_id.as_str())
        .collect();
    if spec.version != 1
        || allowed.len() != 67
        || core.len() != 88
        || prereq.len() != 21
        || held.len() != 6
        || commissioned.len() != 51
        || commissioned != proposed
        || !core.is_disjoint(&prereq)
    {
        return Err("reference catalog/classification drift".into());
    }
    let mut graph = BTreeMap::new();
    for (id, deps) in b.entries.iter().map(|r| (&r.tech_id, &r.requires)).chain(
        b.prerequisite_only
            .iter()
            .map(|r| (&r.tech_id, &r.requires)),
    ) {
        let mut deps = deps.clone();
        check_list(&mut deps)?;
        graph.insert(id.clone(), deps);
    }
    acyclic(&graph)?;
    let mut out = BTreeMap::new();
    let mut receipts = BTreeSet::new();
    for mut r in spec.rows {
        let id = r.tech_id.as_str();
        let object = match r.kind {
            RecordKind::FacilityRecord => *held.get(id).ok_or_else(|| format!("not held: {id}"))?,
            RecordKind::PrerequisiteRecord if prereq.contains(id) => id,
            _ => return Err(format!("not prerequisite-only: {id}")),
        };
        if !token(id)
            || object != r.subject
            || !token(&r.acceptance)
            || r.capabilities.is_empty()
            || r.observations.is_empty()
            || !receipts.insert(r.acceptance.clone())
        {
            return Err(format!("invalid gate/subject: {id}"));
        }
        for v in [
            &mut r.requires,
            &mut r.capabilities,
            &mut r.metered_goods,
            &mut r.observations,
        ] {
            check_list(v)?;
        }
        // A record for a finished sample must still trace the same batch's
        // upstream feed; electricity, a finished imported piece or a generic
        // metal invoice cannot stand in for this observation.
        if required_feed(id).is_some_and(|f| !r.observations.iter().any(|s|s==f)) {
            return Err(format!("missing feedstock observation: {id}"));
        }
        if graph[id] != r.requires
            || r.metered_goods
                .iter()
                .any(|g| !allowed.contains(g.as_str()))
        {
            return Err(format!("invalid dependency or good: {id}"));
        }
        if id == "qanat_irrigation" && (!r.capabilities.iter().any(|k| k == "water_steward")
            || ["local_water_rights_mandate_recorded", "water_shares_allocated_to_registered_users"]
                .iter().any(|key| !r.observations.iter().any(|k| k == *key))) {
            return Err("missing water rights or shared allocation at this qanat".into());
        }
        let id = id.to_string();
        if out.insert(id.clone(), r).is_some() {
            return Err(format!("duplicate gate: {id}"));
        }
    }
    if out.len() != held.len() + prereq.len() {
        return Err("missing gate".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn full(g: &Gate) -> SiteCase {
        let scope = Scope {
            organization: "works".into(),
            site: "yard".into(),
            operation: "trial".into(),
        };
        let att = |k: &str| Attestation {
            scope: scope.clone(),
            source_record: format!("journal/{k}"),
        };
        SiteCase {
            scope: scope.clone(),
            local_knowledge: g.requires.iter().cloned().collect(),
            capabilities: g.capabilities.iter().map(|k| (k.clone(), att(k))).collect(),
            metered_use: g
                .metered_goods
                .iter()
                .map(|k| {
                    (
                        k.clone(),
                        MeteredUse {
                            attestation: att(k),
                            consumed_units: 1,
                        },
                    )
                })
                .collect(),
            observations: g.observations.iter().map(|k| (k.clone(), att(k))).collect(),
            accepted_object: Some(AcceptedObject {
                attestation: att(&g.acceptance),
                acceptance: g.acceptance.clone(),
                subject: g.subject.clone(),
                object_id: "lot:7".into(),
            }),
        }
    }
    fn change(f: impl FnOnce(&mut Value)) -> Result<Catalog, String> {
        let mut v = read(SPEC)?;
        f(&mut v);
        audit(&v.to_string(), BRIDGE, EXPANSION, GOODS)
    }
    #[test]
    fn delivery_alone_does_not_prove_water_rights_or_a_chemical_process() {
        let c = audited_catalog().unwrap();
        let g = &c["qanat_irrigation"];
        let case = full(g);
        assert!(g.accepted(&case).is_some());
        for key in ["local_water_rights_mandate_recorded", "water_shares_allocated_to_registered_users"] {
            let mut other = case.clone();
            other.observations.get_mut(key).unwrap().scope.organization = "another_community".into();
            assert!(g.accepted(&other).is_none());
            other.observations.remove(key);
            assert!(g.accepted(&other).is_none());
        }
        let g = &c["chemical_processing"];
        let mut case = full(g);
        assert!(g.accepted(&case).is_some());
        let sample = case.observations.remove("product_identity_assayed").unwrap();
        case.observations.insert("cloth_dyed".into(), sample);
        assert!(g.accepted(&case).is_none());
    }
    #[test]
    fn reference_sets_and_goods_exact() {
        let c = audited_catalog().unwrap();
        assert_eq!(
            (
                c.len(),
                c.values()
                    .filter(|r| r.kind == RecordKind::FacilityRecord)
                    .count()
            ),
            (27, 6)
        );
        let b: Bridge = read(BRIDGE).unwrap();
        assert_eq!(
            c.values()
                .filter(|r| r.kind == RecordKind::PrerequisiteRecord)
                .map(|r| r.tech_id.as_str())
                .collect::<BTreeSet<_>>(),
            b.prerequisite_only
                .iter()
                .map(|r| r.tech_id.as_str())
                .collect()
        );
    }
    #[test]
    fn duplicate_missing_and_wrong_class_fail() {
        assert!(change(|v| {
            v["rows"].as_array_mut().unwrap().pop();
        })
        .is_err());
        assert!(change(|v| {
            let old = v["rows"][0].clone();
            v["rows"][1] = old;
        })
        .is_err());
        assert!(change(|v| v["rows"][0]["kind"] = json!("facility_record")).is_err());
        assert!(change(|v| v["rows"][0]["subject"] = json!("another_works")).is_err());
    }
    #[test]
    fn non_catalogue_goods_and_magic_fields_fail() {
        for key in ["output_bonus", "historical_basis", "citation", "year"] {
            assert!(change(|v| v["rows"][0][key] = json!(1)).is_err());
        }
        assert!(change(|v| v["rows"][0]["metered_goods"] = json!(["aluminium"])).is_err());
        assert!(change(|v| v["rows"][0]["observations"] = json!(["output_percent"])).is_err());
        assert!(change(|v| v["rows"][0]["observations"] = json!(["throughput+10%"])).is_err());
    }
    #[test]
    fn dependency_swap_unknown_and_cross_class_cycle_fail() {
        assert!(change(|v| v["rows"][0]["requires"] = json!(["machine_tools"])).is_err());
        let mut v: Value = read(BRIDGE).unwrap();
        let entries = v["entries"].as_array_mut().unwrap();
        entries
            .iter_mut()
            .find(|r| r["tech_id"] == "thermionic_diode")
            .unwrap()["requires"] = json!(["thermionic_triode"]);
        assert!(audit(SPEC, &v.to_string(), EXPANSION, GOODS)
            .unwrap_err()
            .contains("cycle"));
        let mut v: Value = read(BRIDGE).unwrap();
        v["prerequisite_only"][0]["requires"] = json!(["missing_ancestor"]);
        assert!(audit(SPEC, &v.to_string(), EXPANSION, GOODS)
            .unwrap_err()
            .contains("missing dependency"));
    }
    #[test]
    fn expansion_overlap_is_rejected() {
        let mut e: Value = read(EXPANSION).unwrap();
        e["entries"][0]["tech_id"] = json!("qanat_irrigation");
        assert!(audit(SPEC, BRIDGE, &e.to_string(), GOODS).is_err());
    }
    #[test]
    fn all_facts_precede_each_local_qualification() {
        for g in audited_catalog().unwrap().values() {
            let s = full(g);
            assert_eq!(g.accepted(&s).unwrap().object_id, "lot:7");
            for obs in &g.observations {
                let mut t = s.clone();
                t.observations.remove(obs);
                assert!(g.accepted(&t).is_none(), "{obs}");
            }
            for cap in &g.capabilities {
                let mut t = s.clone();
                t.capabilities.remove(cap);
                assert!(g.accepted(&t).is_none(), "{cap}");
            }
            for dep in &g.requires {
                let mut t = s.clone();
                t.local_knowledge.remove(dep);
                assert!(g.accepted(&t).is_none(), "{dep}");
            }
            let mut t = s.clone();
            t.accepted_object = None;
            assert!(g.accepted(&t).is_none());
        }
    }
    #[test]
    fn sealed_objects_need_their_physical_inputs_and_inspections() {
        let c = audited_catalog().unwrap();
        for (id, fact) in [
            ("electrical_recording", "blank_master_disc_in_custody"),
            ("electrolytic_aluminium", "assayed_alumina_lot_charged"),
            (
                "phenolic_moulding",
                "qualified_phenolic_moulding_compound_charged",
            ),
            ("qanat_irrigation", "gravity_gradient_to_outlet_surveyed"),
            ("stainless_steel", "iron_base_and_chromium_charge_traced"),
            (
                "thermionic_diode",
                "evacuated_envelope_and_feedthroughs_checked",
            ),
        ] {
            let g = &c[id];
            let mut s = full(g);
            assert!(s.observations.remove(fact).is_some());
            let unrelated = s.capabilities.values().next().unwrap().clone();
            for good in ["steel", "paper", "industrial_chemicals"] {
                s.metered_use.insert(
                    good.into(),
                    MeteredUse {
                        attestation: unrelated.clone(),
                        consumed_units: 999,
                    },
                );
            }
            assert!(g.accepted(&s).is_none(), "{id}");
        }
    }
    #[test]
    fn stale_deserialized_gate_cannot_drop_the_feed_requirement() {
        let original=audited_catalog().unwrap();
        for id in ["electrolytic_aluminium","stainless_steel"] {
            let mut gate=original[id].clone();
            gate.observations.retain(|o| Some(o.as_str()) != required_feed(id));
            assert!(gate.accepted(&full(&gate)).is_none());
        }
    }
    #[test]
    fn positive_measured_usage_not_cash_or_stock() {
        let c = audited_catalog().unwrap();
        let g = &c["electrolytic_aluminium"];
        let mut s = full(g);
        let meter = s.metered_use.get_mut("electricity_service").unwrap();
        meter.consumed_units = 0;
        assert!(g.accepted(&s).is_none());
        s.metered_use.clear();
        assert!(g.accepted(&s).is_none());
    }
    #[test]
    fn no_cross_site_org_or_batch_receipt_pooling() {
        let c = audited_catalog().unwrap();
        let g = &c["phenolic_moulding"];
        let s = full(g);
        for field in 0..4 {
            let mut t = s.clone();
            let a = t.observations.values_mut().next().unwrap();
            match field {
                0 => a.scope.organization.push('x'),
                1 => a.scope.site.push('x'),
                2 => a.scope.operation.push('x'),
                _ => a.source_record.clear(),
            };
            assert!(g.accepted(&t).is_none());
        }
        let mut t = s.clone();
        t.accepted_object
            .as_mut()
            .unwrap()
            .attestation
            .scope
            .operation
            .push('x');
        assert!(g.accepted(&t).is_none());
    }
    #[test]
    fn output_must_already_exist_and_match_the_gate() {
        let c = audited_catalog().unwrap();
        let g = &c["stainless_steel"];
        let s = full(g);
        for field in 0..4 {
            let mut t = s.clone();
            let a = t.accepted_object.as_mut().unwrap();
            match field {
                0 => a.object_id.clear(),
                1 => a.subject = "ordinary_steel".into(),
                2 => a.acceptance = "visually_clean".into(),
                _ => a.attestation.source_record.clear(),
            };
            assert!(g.accepted(&t).is_none());
        }
    }
    #[test]
    fn canonical_bytes_and_read_only_repeated_evaluation() {
        let c = audited_catalog().unwrap();
        let reversed = change(|v| {
            v["rows"].as_array_mut().unwrap().reverse();
            for r in v["rows"].as_array_mut().unwrap() {
                for k in ["requires", "capabilities", "observations", "metered_goods"] {
                    r[k].as_array_mut().unwrap().reverse();
                }
            }
        })
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&c).unwrap(),
            serde_json::to_vec(&reversed).unwrap()
        );
        let g = &c["qanat_irrigation"];
        let state = full(g);
        let bytes = serde_json::to_vec(&state).unwrap();
        let copy: SiteCase = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(g.accepted(&copy), g.accepted(&state));
        assert_eq!(serde_json::to_vec(&copy).unwrap(), bytes);
    }
}
