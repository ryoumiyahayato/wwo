//! Developer-only regressions. Included by the formal host under cfg(test);
//! no audit data is linked into the release or written to simulation state.
#[cfg(test)]
pub(crate) fn runtime_text_hits(v: &serde_json::Value) -> Vec<String> {
    const META: &[&str] = &["仅供参考","模型估计","测试口径","待核","历史依据","待人工复核","史实出处","历史出处","来源说明",
        "开发备注","开发说明","玩法设定","情景单位","情景抽样","游戏设定","本表","桥接表","旧档","不推及","不推断",
        "不把","不授予","不代表","不因","原机关","不含","http://","https://","data/world_map/","historical_basis"];
    const KEYS: &[&str] = &["source","sources","sourceurl","sourcezh","sourceref","sourcerefs","sourcepath","sourcenote","sourcenotes",
        "citation","citations","citationurl","citationkey","reference","references","referenceurl","sourceid","provenance",
        "historicalbasis","historicalsource","historicalsources","historicalreference","historicalreferences","historicalcontext",
        "bibliography","bibliographicreference","url","urls","footnote","footnotes","auditnote","auditnotes","devnote",
        "devnotes","developernote","developernotes","comment","comments","unitsnote","policyzh","contextzh","scopezh",
        "reasonzh","contextyear","出处","史料来源","参考资料","引文","文献","备注"];
    fn walk(v: &serde_json::Value, path: &str, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(m) => for (k,v) in m {
                let p = format!("{path}/{k}");
                let norm = k.replace(['_', '-', ' '], "").to_lowercase();
                if KEYS.contains(&norm.as_str()) || META.iter().any(|w| k.contains(w)) { out.push(p.clone()); }
                walk(v,&p,out);
            }
            serde_json::Value::Array(a) => for (i,v) in a.iter().enumerate() { walk(v,&format!("{path}/{i}"),out); },
            serde_json::Value::String(s) if META.iter().any(|w| s.to_lowercase().contains(w)) => out.push(path.to_owned()),
            _ => ()
        }
    }
    let mut hits = Vec::new(); walk(v,"",&mut hits); hits
}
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
    const ARCHIVE: &str = include_str!("../../../../docs/tech_v2_opening_sources.json");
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
        // An actual ore charge is mandatory; the product may not stand in for it.
        let feed: BTreeSet<_> = a(&row["trial"]["materials"]).iter().map(s).collect();
        assert_eq!(feed, BTreeSet::from(["iron_ore", "coke", "limestone"]));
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
                assert_eq!(j(ARCHIVE)["projects"][id]["context_year"], t["technologies"][id]["available_from"]);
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
        let local: Vec<_> = a(&o["polities"]).iter().flat_map(|p| {
            p["site_services"].as_array().into_iter().flatten().map(move |r| (
                s(&p["polity_id"]), s(&r["site_id"]), s(&r["locality_id"]), s(&r["service"])
            ))
        }).collect();
        assert_eq!(local, [("kingdom_of_nepal", "bir_hospital", "kathmandu", "fixed_hospital_care")]);
        assert_eq!((holdings.len(), dated.len(), local.len()), (185, 44, 1));
        assert_eq!(holdings.len() + local.len(), 186);
        assert!(!holdings.contains(&("kingdom_of_nepal", "organization:gov_kingdom_of_nepal",
            "field_hospital", "knowledge")));
    }
    // This ledger is only compiled in tests: a grade is not a player-facing power.
    #[test]
    fn every_portable_opening_row_has_exactly_one_evidence_grade() {
        let doc = j(OPEN);
        let mut grants = BTreeMap::new();
        for p in a(&doc["polities"]) {
            for h in a(&p["holders"]) {
                for g in a(&h["holdings"]) {
                    let key = (s(&p["polity_id"]), s(&h["organization_id"]), s(&g["technology_id"]), s(&g["kind"]));
                    assert!(grants.insert(key, s(&g["basis"])).is_none());
                }
            }
        }
        let mut grades = BTreeMap::new();
        for line in include_str!("../../../../docs/tech_v2_review/opening_evidence_grades.tsv").lines().skip(1) {
            let v: Vec<_> = line.split('\t').collect();
            assert_eq!(v.len(), 6);
            let basis = match v[4] {
                "legacy_only" => "opening_profile",
                "enterprise_secondary" | "enterprise_other" => "registered_enterprise",
                "dated_scoped" => "dated_local",
                grade => panic!("unexpected grade {grade}")
            };
            assert!(!v[5].is_empty());
            assert_eq!(grants.remove(&(v[0],v[1],v[2],v[3])), Some(basis));
            *grades.entry(v[4]).or_insert(0) += 1;
        }
        assert!(grants.is_empty());
        assert_eq!(grades, [("legacy_only",120),("enterprise_secondary",16),
            ("enterprise_other",5),("dated_scoped",44)].into());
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
        use std::path::{Path, PathBuf};
        fn list(dir: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() { list(&p,out); } else if p.extension().is_some_and(|x| x=="json") { out.push(p); }
            }
        }
        let manifest = option_env!("CARGO_MANIFEST_DIR").map(Path::new).unwrap_or_else(|| Path::new("."));
        let paths = [Path::new(file!()).to_owned(),manifest.join(file!()),manifest.to_owned(),std::env::current_dir().unwrap()];
        let root = paths.iter().flat_map(|p| p.ancestors()).map(|a| a.join("data/tech_v2"))
            .find(|p| p.join("opening_knowledge_1900.json").is_file()).expect("repository runtime catalogues not found");
        let mut files = Vec::new(); list(&root,&mut files); files.sort();
        let mut names = BTreeSet::new();
        for p in files {
            let doc = j(&std::fs::read_to_string(&p).unwrap());
            let hits = super::runtime_text_hits(&doc);
            assert!(hits.is_empty(), "{}: {hits:?}", p.display());
            names.insert(p.strip_prefix(&root).unwrap().to_owned());
        }
        for name in ["prototypes_1900.json","opening_knowledge_1900.json","tech_pm_bridge_1900.json",
            "pm_expansion_51.json","milestones_1900.json","milestone_chronicles_zh.json","learning_and_reverse_1900.json",
            "sealed_and_prereq_27.json","prototypes_extra_54.json"] { assert!(names.contains(Path::new(name)),"{name} missing"); }
        let src = UI.split("#[cfg(test)]").next().unwrap();
        for line in ["title: def.title.clone()", "impact_summary: e.summary.clone()"] { assert!(src.contains(line)); }
        for (bad,n) in [
            (json!({"extra":[{"unused":{"Source_URL":"abc","citation":null}}]}),2),
            (json!({"impact_summary":"史实出处：档案馆","feed":[{"caption":"待人工复核"}]}),2),
            (json!({"foo":"DATA/WORLD_MAP/historical/file.json","developerNotes":true}),2),
            (json!({"source":false,"extra_zh":"玩法设定"}),2),
            (json!({"evidence":{"activity":"archiving"},"tool":"length_reference","unit":"milliunits",
               "operating_unit":"horsburgh_lighthouse","observation_kind":"market_product"}),0),
        ] { assert_eq!(super::runtime_text_hits(&bad).len(),n); }
    }
    #[test]
    fn offline_sources_are_complete_resolvable_and_scoped_to_their_own_rows() {
        let d = j(ARCHIVE);
        let obj = |k: &str| d[k].as_object().unwrap();
        let (projects,grants,dated,gaps) = (obj("projects"),obj("grants"),obj("dated"),obj("unassigned"));
        assert_eq!((projects.len(),grants.len(),dated.len(),gaps.len()),(29,141,45,4));
        let linked = |s: &str| s.strip_prefix("https://").is_some_and(|r| !r.contains(char::is_whitespace) && r.split('/').next().is_some_and(|h| h.contains('.')));
        let o = j(OPEN);
        let firms = j(include_str!("../../../../data/world_map/historical/industrial_enterprises_1900.json"));
        let sites = rows(&firms,"sites","key");
        let mut seen_grants = BTreeSet::new(); let mut seen_gaps = BTreeSet::new(); let mut seen_dated = BTreeSet::new();
        let mut counts = [0usize;2];
        let tree = j(TREE);
        for row in a(&o["polities"]) {
            let p = s(&row["polity_id"]); assert!(!s(&d["polities"][p]).trim().is_empty());
            for h in a(&row["holders"]) {
                let id = s(&h["organization_id"]);
                for g in a(&h["holdings"]) {
                    let tech = s(&g["technology_id"]); let kind=s(&g["kind"]);
                    if let Some(key)=g["proof_id"].as_str() {
                        let old = &dated[key];
                        assert_eq!((&old["polity_id"],&old["organization_id"],&old["technology_id"],&old["kind"]),(&row["polity_id"],&h["organization_id"],&g["technology_id"],&g["kind"]));
                        assert!(seen_dated.insert(key)); continue;
                    }
                    let key = [p,id,tech,kind].join("|");
                    let old = &grants[&key]; assert!(seen_grants.insert(key));
                    assert_eq!(old["basis"], g["basis"]); assert!(!s(&old["scope_zh"]).trim().is_empty());
                    let src = s(&old["source"]);
                    match s(&g["basis"]) {
                        "opening_profile" => {
                            assert_eq!(src,format!("data/world_map/historical/tech_tree_1900.json#/opening/{id}/unlocked"));
                            assert!(a(&tree["opening"][id]["unlocked"]).iter().any(|t|t==tech)); counts[0]+=1;
                        }
                        "registered_enterprise" => {
                            let site=&sites[id.strip_prefix("organization:").unwrap()];
                            assert!(linked(src)); assert_eq!(s(&site["source"]),src); assert_eq!(s(&site["polity"]),p); counts[1]+=1;
                        }
                        _ => panic!("unexpected opening grant"),
                    }
                }
            }
            for gap in a(&row["unassigned"]) {
                let key=[p,s(&gap["technology_id"])].join("|"); let old=&gaps[&key];
                assert!(linked(s(&old["source"])) && !s(&old["reason_zh"]).trim().is_empty());
                assert!(seen_gaps.insert(key));
            }
        }
        for pf in a(&o["dated_evidence"]) {
            let key=s(&pf["proof_id"]);let old=&dated[key];
            assert!(seen_dated.contains(key)); assert_eq!(old["attested_by_year"],pf["attested_by_year"]);
        }
        for old in dated.values() {
            assert!(linked(s(&old["source"])) && !s(&old["scope_zh"]).trim().is_empty());
            assert!((1..1900).contains(&n(&old["attested_by_year"])));
        }
        assert_eq!(counts,[120,21]); assert_eq!(seen_grants.len(),grants.len()); assert_eq!(seen_gaps.len(),gaps.len());
        let retired: BTreeSet<_>=dated.keys().map(String::as_str).filter(|k|!seen_dated.contains(k)).collect();
        assert_eq!(retired, ["gov_kingdom_of_nepal:field_hospital:knowledge"].into());
    }
}
