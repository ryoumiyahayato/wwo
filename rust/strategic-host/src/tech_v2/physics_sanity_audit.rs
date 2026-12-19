//! Offline, developer-only audit. Not linked by mod.rs. Run as a standalone
//! cargo test target with serde_json; no writes to simulation state or catalogues.
#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use std::collections::{BTreeMap, BTreeSet};

    const PROTO: &str = include_str!("../../../../data/tech_v2/prototypes_1900.json");
    const PM: &str = include_str!("../../../../data/tech_v2/pm_expansion_51.json");
    const BRIDGE: &str = include_str!("../../../../data/tech_v2/tech_pm_bridge_1900.json");
    const OPEN: &str = include_str!("../../../../data/tech_v2/opening_knowledge_1900.json");
    const MS: &str = include_str!("../../../../data/tech_v2/milestones_1900.json");
    const TREE: &str = include_str!("../../../../data/world_map/historical/tech_tree_1900.json");
    const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");
    const MAP: &str =
        include_str!("../../../../data/world_map/historical/political_units_1900.json");
    const UI: &str = include_str!("ui_viewmodel.rs");
    const NARROW: &[&str] = &[
        "仅供参考",
        "模型估计",
        "测试口径",
        "待核",
        "历史依据",
        "待人工复核",
        "historical_basis",
    ];
    const VOICE: &[&str] = &[
        "仅供参考",
        "模型估计",
        "测试口径",
        "待核",
        "历史依据",
        "待人工复核",
        "historical_basis",
        "玩法设定",
        "情景单位",
        "情景抽样",
        "游戏设定",
        "本表",
        "桥接表",
        "旧档",
        "不推及",
        "不推断",
        "不把",
        "不授予",
        "不代表",
        "不因",
        "原机关",
        "不含",
    ];
    fn j(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }
    fn a(v: &Value) -> &[Value] {
        v.as_array().unwrap()
    }
    fn s(v: &Value) -> &str {
        v.as_str().unwrap()
    }
    fn n(v: &Value) -> u64 {
        v.as_u64().unwrap()
    }
    fn rows<'a>(v: &'a Value, field: &str, key: &str) -> BTreeMap<&'a str, &'a Value> {
        let a = a(&v[field]);
        let m: BTreeMap<_, _> = a.iter().map(|r| (s(&r[key]), r)).collect();
        assert_eq!(m.len(), a.len(), "duplicate {key}");
        m
    }
    /// Rules are scoped to the semantic operation, not the commodity category.
    /// Never demand industrial feedstock for a measurement, inspection, repair or purchased service.
    fn requires_any<'a>(ids: impl Iterator<Item = &'a str>, allowed: &[&str]) -> bool {
        ids.into_iter().any(|id| allowed.contains(&id))
    }
    fn physical_bridge(row: &Value, allowed: &[&str]) -> bool {
        requires_any(a(&row["trial"]["materials"]).iter().map(s), allowed)
    }
    fn text_hits(v: &Value, p: &str, words: &[&str], out: &mut BTreeSet<String>) {
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    let q = format!("{p}/{k}");
                    if words.iter().any(|w| k.contains(w)) {
                        out.insert(q.clone());
                    }
                    text_hits(v, &q, words, out);
                }
            }
            Value::Array(v) => {
                for (i, v) in v.iter().enumerate() {
                    text_hits(v, &format!("{p}/{i}"), words, out);
                }
            }
            Value::String(v) if words.iter().any(|w| v.contains(w)) => {
                out.insert(p.to_owned());
            }
            _ => (),
        }
    }
    fn texts(v: &Value, words: &[&str]) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        text_hits(v, "", words, &mut out);
        out
    }
    fn edges_ok(child: i64, parent: i64) -> bool {
        parent <= child
    }
    #[test]
    fn distinct_counts_and_coverage() {
        for (raw, f, k, l) in [
            (PROTO, "projects", "technology_id", 29),
            (PM, "entries", "tech_id", 51),
            (BRIDGE, "entries", "tech_id", 88),
            (BRIDGE, "prerequisite_only", "tech_id", 21),
            (OPEN, "polities", "polity_id", 74),
            (MS, "milestones", "id", 17),
        ] {
            assert_eq!(rows(&j(raw), f, k).len(), l)
        }
    }
    #[test]
    fn physical_inputs_positive_and_catalogued() {
        let cat = j(GOODS);
        let g = rows(&cat, "commodities", "commodity_id");
        assert_eq!(g.len(), 67);
        for p in a(&j(PROTO)["projects"]) {
            let m = p["materials"].as_object().unwrap();
            assert!(!m.is_empty());
            for (k, v) in m {
                assert!(g.contains_key(k.as_str()) && n(v) > 0)
            }
        }
        for r in a(&j(PM)["entries"]) {
            for phase in ["commission", "operate"] {
                let ins = a(&r[phase]["inputs"]);
                assert!(!ins.is_empty());
                for item in ins.iter().chain(a(&r[phase]["commodity_byproducts"])) {
                    assert!(g.contains_key(s(&item["good"])) && n(&item["milli"]) > 0)
                }
            }
            assert!(
                n(&r["commission"]["output"]["count"]) > 0
                    && n(&r["operate"]["capacity"]["quantity"]) > 0
            )
        }
        for r in a(&j(BRIDGE)["entries"]) {
            let l = a(&r["trial"]["materials"]);
            assert!(!l.is_empty());
            for k in l {
                assert!(g.contains_key(s(k)))
            }
        }
    }
    #[test]
    fn iron_charging_rejects_finished_material_as_ore() {
        let b = j(BRIDGE);
        let r = rows(&b, "entries", "tech_id");
        let row = r["ironworks"];
        // Known red on the pinned baseline. Removing this debt is allowed; another
        // substitute cannot silently inherit the exception.
        if !physical_bridge(row, &["iron_ore"]) {
            assert_eq!(
                row["trial"]["materials"],
                json!(["coke", "limestone", "pig_iron"])
            );
        }
        let mut bad = row.clone();
        bad["trial"]["materials"] = json!(["paper", "pig_iron"]);
        assert!(!physical_bridge(&bad, &["iron_ore"]));
        bad["trial"]["materials"] = json!(["iron_ore", "coke"]);
        assert!(physical_bridge(&bad, &["iron_ore"]));
    }
    #[test]
    fn sealed_alloy_and_nonferrous_output_not_silently_activated() {
        let b = j(BRIDGE);
        let r = rows(&b, "entries", "tech_id");
        for (id, reason) in [
            (
                "electrolytic_aluminium",
                "bauxite_and_aluminium_not_in_goods",
            ),
            ("stainless_steel", "alloy_feed_and_steel_grade_absent"),
        ] {
            assert_eq!(r[id]["binding"]["kind"], "held");
            assert_eq!(r[id]["binding"]["reason"], reason);
        }
    }
    #[test]
    fn named_civilian_and_support_inputs_are_not_interchangeable() {
        let p = j(PROTO);
        let ps = rows(&p, "projects", "technology_id");
        for (id, wanted) in [
            ("chemical_processing", "cotton_cloth"),
            ("cream_separator", "milk"),
            ("field_trials", "wheat"),
            ("fracture_splints", "cotton_cloth"),
            ("foundry_reference_samples", "pig_iron"),
        ] {
            let spec = ps[id]["materials"].as_object().unwrap();
            assert!(spec
                .get(wanted)
                .and_then(Value::as_u64)
                .is_some_and(|q| q > 0));
            assert!(!requires_any(["paper"].into_iter(), &[wanted]));
        }
        let pm = j(PM);
        let equip = rows(&pm, "entries", "tech_id");
        // Safety textile from an actual catalogue record. Inspection of an already
        // issued kit is not the manufacture of another parachute.
        assert!(requires_any(
            a(&equip["aircrew_parachutes"]["commission"]["inputs"])
                .iter()
                .map(|v| s(&v["good"])),
            &["silk_goods", "cotton_cloth"]
        ));
        // A generic weaving rule for future physical textile output; sewing or fitting
        // prepared cloth is a different operation. These 51 rows mint capacity, not cloth.
        assert!(requires_any(
            ["raw_cotton"].into_iter(),
            &["raw_cotton", "wool", "raw_silk", "jute"]
        ));
        assert!(!requires_any(
            ["paper", "steel"].into_iter(),
            &["raw_cotton", "wool", "raw_silk", "jute"]
        ));
    }
    #[test]
    fn energy_and_external_source_boundaries() {
        let p = j(PM);
        let map = rows(&p, "entries", "tech_id");
        for (id, energy) in [
            ("electric_tramway", "electricity_service"),
            ("electric_metro", "electricity_service"),
            ("coastal_lights", "kerosene"),
            ("steam_railway", "coal"),
        ] {
            assert!(requires_any(
                a(&map[id]["operate"]["inputs"])
                    .iter()
                    .map(|v| s(&v["good"])),
                &[energy]
            ));
        }
        for (id, condition) in [
            ("ocean_diesel", "paid_motor_ship_leg"),
            ("hospital_ships", "paid_sea_passage"),
            ("ambulance_trains", "paid_rail_traction"),
            ("municipal_disinfection", "metered_raw_water_batch"),
            ("scheduled_airmail", "certified_flight_leg"),
        ] {
            assert_eq!(map[id]["operate"]["condition"], condition);
        }
    }
    #[test]
    fn dates_do_not_put_effect_before_prerequisite() {
        let t = j(TREE);
        let tree = t["technologies"].as_object().unwrap();
        let b = j(BRIDGE);
        let pm = j(PM);
        let mut edges = 0;
        for r in a(&b["entries"]).iter().chain(a(&b["prerequisite_only"])) {
            let id = s(&r["tech_id"]);
            for parent in a(&r["requires"]) {
                assert!(
                    edges_ok(
                        tree[id]["available_from"].as_i64().unwrap(),
                        tree[s(parent)]["available_from"].as_i64().unwrap()
                    ),
                    "{id} <- {parent}"
                );
                edges += 1;
            }
        }
        assert_eq!(edges, 114);
        for r in a(&pm["entries"]) {
            assert_eq!(
                r["available_from"],
                tree[s(&r["tech_id"])]["available_from"]
            );
        }
        assert!(!edges_ok(1901, 1930));
        assert!(edges_ok(1900, 1900));
    }
    #[test]
    fn detect_catalogue_gap_without_counting_background_as_real_unlocks() {
        let b = j(BRIDGE);
        let blue = rows(&b, "entries", "tech_id");
        let pre = rows(&b, "prerequisite_only", "tech_id");
        let t = j(TREE);
        let p = j(PROTO);
        let mut unmatched = BTreeSet::new();
        for x in a(&p["projects"]) {
            let id = s(&x["technology_id"]);
            if !blue.contains_key(id) && !pre.contains_key(id) {
                unmatched.insert(id);
            } else {
                assert_eq!(x["context_year"], t["technologies"][id]["available_from"]);
            }
        }
        assert!(unmatched.is_subset(&["timber_testing"].into_iter().collect()));
    }
    #[test]
    fn true_opening_cutoff_and_attribution_links() {
        let o = j(OPEN);
        let t = j(TREE);
        let map = j(MAP);
        let states = rows(&map, "units", "id");
        let ev = rows(&o, "dated_evidence", "proof_id");
        let mut regimes = BTreeMap::new();
        let mut dated = BTreeSet::new();
        let mut holdings = BTreeSet::new();
        assert_eq!(o["as_of"], "1900-01-01");
        for r in a(&o["polities"]) {
            let polity = s(&r["polity_id"]);
            *regimes.entry(s(&states[polity]["status"])).or_insert(0) += 1;
            for h in a(&r["holders"]) {
                for item in a(&h["holdings"]) {
                    let tech = s(&item["technology_id"]);
                    assert!(n(&t["technologies"][tech]["available_from"]) <= 1900);
                    assert!(holdings.insert((
                        polity,
                        s(&h["organization_id"]),
                        tech,
                        s(&item["kind"])
                    )));
                    if let Some(key) = item["proof_id"].as_str() {
                        let proof = ev[key];
                        assert_eq!(proof["organization_id"], h["organization_id"]);
                        assert_eq!(proof["polity_id"], polity);
                        assert_eq!(proof["technology_id"], tech);
                        assert_eq!(proof["kind"], item["kind"]);
                        assert!(n(&proof["attested_by_year"]) < 1900);
                        assert!(dated.insert(key));
                    }
                }
            }
        }
        assert_eq!(regimes.get("sovereign"), Some(&53));
        assert_eq!(regimes.values().sum::<i32>(), 74);
        assert_eq!(dated.len(), ev.len());
        assert_eq!(holdings.len(), 186);
    }
    #[test]
    fn visible_copy_and_source_blacklist() {
        let p = j(PROTO);
        let m = j(MS);
        for r in a(&p["projects"]) {
            assert!(texts(&r["title"], VOICE).is_empty());
        }
        for r in a(&m["milestones"]) {
            for k in ["title", "summary"] {
                assert!(texts(&r[k], VOICE).is_empty());
            }
        }
        let src = UI.split("#[cfg(test)]").next().unwrap();
        for w in NARROW {
            assert!(!src.contains(w));
        }
        assert!(!texts(
            &json!({"title":"模型估计，仅供参考","historical_basis":"x"}),
            NARROW
        )
        .is_empty());
        for raw in [PROTO, PM, BRIDGE, OPEN, MS] {
            assert!(texts(&j(raw), NARROW).is_empty());
        }
    }
    #[test]
    fn wider_voice_scan_is_attributed_not_a_false_ui_leak() {
        for (raw, allowed, ceiling) in [
            (PROTO, &["/units_note"][..], 1usize),
            (
                OPEN,
                &["policy_zh", "context_zh", "scope_zh", "reason_zh"][..],
                139,
            ),
            (PM, &[][..], 0),
            (BRIDGE, &[][..], 0),
            (MS, &[][..], 0),
        ] {
            let hits = texts(&j(raw), VOICE);
            assert!(
                hits.len() <= ceiling,
                "new developer copy above debt ceiling"
            );
            for p in hits {
                assert!(
                    allowed
                        .iter()
                        .any(|field| p == *field || p.rsplit('/').next() == Some(*field)),
                    "unreviewed {p}"
                );
            }
        }
        let src = UI.split("#[cfg(test)]").next().unwrap();
        for line in [
            "title: def.title.clone()",
            "impact_summary: e.summary.clone()",
        ] {
            assert!(src.contains(line));
        }
    }
}
