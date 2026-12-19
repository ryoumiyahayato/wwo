//! Static production/service proposals, NOT opening inventory or a runtime unlock.
//! Commissioning consumes one listed lot and books the listed headcounts for the
//! stated hours per worker. Tool and site are existing resources, not products.
//! Output is a durable typed object; only commodity_byproducts re-enter inventory.
//! Operation consumes a separate lot per staffed shift of ONE commissioned object.
//! Capacity is a ceiling for actual eligible work; never mint a good, patient,
//! passenger, purchase, or an unobserved report from unused slots. Evidence gates
//! for transport include an actual powered/paid leg (and available space), not
//! an invented fuel good. The refrigerated ship's coal is for refrigeration.
//! All numeric coefficients are proposed game parameters, not historical measurements.
//! No legacy PM, game loop or mod.rs is changed by this independent module.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const EXPANSION: &str = include_str!("../../../../data/tech_v2/pm_expansion_51.json");
const BRIDGE: &str = include_str!("../../../../data/tech_v2/tech_pm_bridge_1900.json");
const TREE: &str = include_str!("../../../../data/world_map/historical/tech_tree_1900.json");
const MARKET: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");

macro_rules! record {
    ($name:ident { $( $f:ident: $t:ty ),* $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name { $(pub $f: $t),* }
    };
}
record!(GoodAmount {
    good: String,
    milli: u32
});
record!(Crew {
    laborers: u16,
    skilled_workers: u16,
    specialists: u16,
    specialty: String,
    min_level: u16,
    hours_each: u32,
});
record!(ObjectLot {
    kind: AssetKind,
    object: String,
    count: u32
});
record!(Commission {
    site: String, installed_tool: String, inputs: Vec<GoodAmount>, crew: Crew,
    output: ObjectLot, commodity_byproducts: Vec<GoodAmount>,
});
record!(Capacity {
    unit: String,
    quantity: u32
});
record!(Operation {
    inputs: Vec<GoodAmount>, crew: Crew, condition: String,
    capacity: Capacity, commodity_byproducts: Vec<GoodAmount>,
});
record!(Expansion {
    tech_id: String, title: String, category: String, available_from: u16,
    requires: Vec<String>, commission: Commission, operate: Operation,
});
record!(File {version: u16, quantity_basis: String, entries: Vec<Expansion>});

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Equipment,
    Carrier,
    Site,
    Institution,
}

#[derive(Deserialize)]
struct Bridge {
    entries: Vec<BridgeRow>,
}
#[derive(Deserialize)]
struct BridgeRow {
    tech_id: String,
    title: String,
    category: String,
    requires: Vec<String>,
    binding: Binding,
    trial: Trial,
}
#[derive(Deserialize)]
struct Binding {
    kind: String,
    asset_kind: Option<AssetKind>,
    object: Option<String>,
}
#[derive(Deserialize)]
struct Trial {
    site: String,
    skill: String,
    min_level: u16,
}
#[derive(Deserialize)]
struct Market {
    commodities: Vec<Commodity>,
}
#[derive(Deserialize)]
struct Commodity {
    commodity_id: String,
}
#[derive(Deserialize)]
struct Tree {
    technologies: BTreeMap<String, Tech>,
}
#[derive(Deserialize)]
struct Tech {
    available_from: u16,
    category: String,
    prerequisites: Vec<String>,
}

/// Quantities in the two inventories are thousandths of their own standard market
/// unit. For example machinery and paper cannot just be summed as if both were kg.
fn goods<'a>(
    list: &'a [GoodAmount],
    universe: &BTreeSet<String>,
    required: bool,
) -> Result<BTreeMap<&'a str, u32>, String> {
    if required && list.is_empty() {
        return Err("empty material lot".into());
    }
    let mut seen = BTreeMap::new();
    for g in list {
        if g.milli == 0 || !universe.contains(&g.good) {
            return Err(format!("unknown or zero material {}", g.good));
        }
        if seen.insert(g.good.as_str(), g.milli).is_some() {
            return Err(format!("duplicate material {}", g.good));
        }
    }
    Ok(seen)
}

fn lot(
    inputs: &[GoodAmount],
    byproducts: &[GoodAmount],
    universe: &BTreeSet<String>,
) -> Result<(), String> {
    let debit = goods(inputs, universe, true)?;
    for (id, credit) in goods(byproducts, universe, false)? {
        // In this expansion only clean offcuts can be returned. No entire debit
        // is refundable and there is no conversion between unlike commodity units.
        if credit >= debit.get(id).copied().unwrap_or(0) {
            return Err(format!("unbacked byproduct {id}"));
        }
    }
    Ok(())
}
fn crew(c: &Crew, min_level: u16) -> bool {
    c.specialists > 0 && c.hours_each > 0 && c.min_level > 0 && c.min_level == min_level
}

// Closed, non-tradable units and their corresponding evidence domain. These are
// capacities of the paid operating shift, not standard goods or a percentage field.
fn service_pair(gate: &str, unit: &str) -> bool {
    matches!(
        (gate, unit),
        ("active_rail_section", "energized_track_section_shift")
            | ("actual_field_returns", "district_crop_return")
            | ("available_lift_service", "observation_log")
            | ("certified_flight_leg", "mail_sack_leg" | "patient_seat_leg")
            | ("certified_training_flight", "supervised_training_seat")
            | ("certified_trial_flight", "observed_test_flight")
            | ("certified_water_flight_leg", "passenger_seat_leg")
            | ("completed_hydrographic_leg", "hydrographic_sheet")
            | ("completed_survey_flight", "survey_photo_sheet")
            | (
                "connected_line",
                "accepted_telegram"
                    | "completed_call_slot"
                    | "patched_call_slot"
                    | "staffed_trunk_circuit_shift"
            )
            | ("energized_rail_leg", "passenger_seat_leg")
            | ("enumerated_cards", "census_card_batch")
            | ("identified_dairy_lot", "inspected_milk_lot_record")
            | ("metered_raw_water_batch", "treated_water_batch")
            | ("observed_station_weather", "station_weather_return")
            | ("operating_airfield", "movement_slot")
            | ("operating_rail_leg", "passenger_seat_leg")
            | ("watered_operating_lock_chamber", "lockage_slot")
            | ("paid_cold_chain_leg", "chilled_cargo_tonne_leg")
            | ("paid_motor_leg", "patient_berth_leg")
            | ("paid_motor_ship_leg", "cargo_tonne_leg")
            | (
                "paid_rail_traction",
                "patient_berth_leg" | "sorted_mail_sack_leg"
            )
            | ("paid_sea_passage", "patient_berth_leg")
            | ("participating_ship_pair", "logged_ship_message")
            | ("present_applicant", "completed_fitness_record")
            | (
                "present_issued_kit",
                "issued_protective_kit" | "person_kit_inspection"
            )
            | (
                "present_patients",
                "diagnostic_appointment"
                    | "patient_fitting"
                    | "staffed_bed_shift"
                    | "staffed_nursing_shift"
                    | "supervised_therapy_session"
            )
            | ("present_rail_vehicle", "inspected_car_set")
            | ("present_vessel", "vessel_navigation_watch")
            | ("source_birth_register", "district_birth_return")
            | ("source_death_register", "district_death_return")
            | ("surveyed_airway", "lit_beacon_watch")
            | (
                "surveyed_road_alignment",
                "maintained_signed_junction" | "road_inventory_sheet"
            )
            | ("accepted_junction_section", "maintained_road_km")
            | ("surveyed_route", "route_standard_file")
            | (
                "surveyed_station",
                "lit_beacon_watch" | "survey_control_sheet"
            )
            | ("verified_time_signal", "station_timetable")
    )
}

const INSTALL_TOOLS: &[&str] = &[
    "aeronautical_workshop",
    "airframe_workshop",
    "canal_construction_plant",
    "carriage_fitting_bay",
    "chart_table",
    "clinical_kit",
    "compass_bench",
    "construction_tools",
    "dock_workshop_plant",
    "electrical_fitting_bay",
    "electrical_workbench",
    "glazing_hoist",
    "hospital_fitting_berth",
    "instrument_workbench",
    "line_test_console",
    "locomotive_works",
    "marine_engine_berth",
    "optical_workbench",
    "pattern_jig",
    "radio_test_set",
    "rail_assembly_bay",
    "rail_service_bench",
    "reference_clock",
    "registry_index",
    "road_survey_kit",
    "road_works_plant",
    "sample_case",
    "seaplane_fitting_bay",
    "sewing_frame",
    "sheet_press",
    "sign_stencil",
    "survey_ledger",
    "tabulator_shop",
    "therapy_equipment",
    "training_aerodrome_plant",
    "vehicle_fitting_bay",
    "vehicle_test_bay",
    "ward_equipment",
    "waterworks_installation_bay",
];

pub type Catalog = BTreeMap<String, Expansion>;

/// Validate and return a deterministic index suitable for later local integration.
pub fn load() -> Result<Catalog, String> {
    audit(EXPANSION, BRIDGE, MARKET, TREE)
}

pub fn audit(data: &str, bridge: &str, market: &str, tree: &str) -> Result<Catalog, String> {
    fn read<T: serde::de::DeserializeOwned>(s: &str, kind: &str) -> Result<T, String> {
        serde_json::from_str(s).map_err(|e| format!("{kind}: {e}"))
    }
    let file: File = read(data, "expansion")?;
    let m: Market = read(market, "market")?;
    let tree: Tree = read(tree, "tree")?;
    let b: Bridge = read(bridge, "bridge")?;
    let n_market = m.commodities.len();
    let universe: BTreeSet<String> = m.commodities.into_iter().map(|g| g.commodity_id).collect();
    if n_market != 67 || universe.len() != 67 {
        return Err("expected 67 distinct source goods".into());
    }
    if file.version != 1 || file.quantity_basis != "milli_market_unit" {
        return Err("unsupported expansion schema or unit".into());
    }
    let registered_skills: BTreeSet<&str> =
        b.entries.iter().map(|e| e.trial.skill.as_str()).collect();
    let mut expected = BTreeMap::new();
    let mut all = BTreeSet::new();
    for row in &b.entries {
        if !all.insert(row.tech_id.as_str()) {
            return Err(format!("duplicate bridge row {}", row.tech_id));
        }
        if row.binding.kind == "proposed" {
            expected.insert(row.tech_id.as_str(), row);
        }
    }
    if expected.len() != 51 || file.entries.len() != 51 {
        return Err("expected exactly 51 proposed rows and recipes".into());
    }
    let mut index = Catalog::new();
    let mut objects = BTreeSet::new();
    for r in file.entries {
        let id = r.tech_id.clone();
        let source = expected
            .get(id.as_str())
            .ok_or_else(|| format!("not a proposed tech: {id}"))?;
        let tech = tree
            .technologies
            .get(&id)
            .ok_or_else(|| format!("absent from tech tree: {id}"))?;
        let c = &r.commission;
        let o = &r.operate;
        if r.title != source.title
            || r.category != source.category
            || r.category != tech.category
            || r.requires != source.requires
            || r.available_from != tech.available_from
            || r.requires != {
                let mut v = tech.prerequisites.clone();
                v.sort();
                v
            }
        {
            return Err(format!(
                "{id}: source identity, prerequisites or year mismatch"
            ));
        }
        // Commission *one* local retrofit/tie-in, not an entire waterway or
        // highway. Operation is a shift on that existing, accepted asset.
        let civil = match id.as_str() {
            "electric_canal_locks" => Some(("existing_lock_chamber", "electrified_lock_chamber",
                "watered_operating_lock_chamber", "lockage_slot", 4)),
            "interregional_highways" => Some(("existing_adjacent_road_ends", "highway_junction_tie_in",
                "accepted_junction_section", "maintained_road_km", 1)),
            _ => None,
        };
        if let Some((site, object, condition, unit, capacity)) = civil {
            if c.site != site || c.output.count != 1 || c.output.object != object
                || o.condition != condition || o.capacity.unit != unit || o.capacity.quantity != capacity {
                return Err(format!("{id}: civil works extend beyond the local asset or shift"));
            }
        }
        if c.output.count == 0
            || c.output.object.is_empty()
            || universe.contains(&c.output.object)
            || Some(c.output.object.as_str()) != source.binding.object.as_deref()
            || Some(c.output.kind) != source.binding.asset_kind
            || !objects.insert(c.output.object.clone())
        {
            return Err(format!(
                "{id}: missing, duplicated or mismatched object output"
            ));
        }
        if c.site != source.trial.site
            || !INSTALL_TOOLS.contains(&c.installed_tool.as_str())
            || c.installed_tool == c.output.object
            || !crew(&c.crew, source.trial.min_level)
            || !registered_skills.contains(c.crew.specialty.as_str())
            || !crew(&o.crew, source.trial.min_level)
            || o.crew.specialty != source.trial.skill
        {
            return Err(format!(
                "{id}: inadequate site, tool, or paid specialist crew"
            ));
        }
        lot(&c.inputs, &c.commodity_byproducts, &universe)
            .map_err(|e| format!("{id} commissioning: {e}"))?;
        lot(&o.inputs, &o.commodity_byproducts, &universe)
            .map_err(|e| format!("{id} operation: {e}"))?;
        if o.capacity.quantity == 0 || !service_pair(&o.condition, &o.capacity.unit) {
            return Err(format!("{id}: missing service, units or evidence gate"));
        }
        if index.insert(id.clone(), r).is_some() {
            return Err(format!("duplicate expansion: {id}"));
        }
    }
    // Both sets have the same size; each input was unique and found in expected.
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn parse(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }
    fn changed(f: impl FnOnce(&mut Value)) -> Result<Catalog, String> {
        let mut v = parse(EXPANSION);
        f(&mut v);
        audit(&v.to_string(), BRIDGE, MARKET, TREE)
    }
    fn reject(f: impl FnOnce(&mut Value)) {
        assert!(changed(f).is_err());
    }
    #[test]
    fn exactly_the_proposed_ids_not_legacy_or_blocked() {
        let v = load().unwrap();
        let b = parse(BRIDGE);
        let source: BTreeSet<_> = b["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["binding"]["kind"] == "proposed")
            .map(|r| r["tech_id"].as_str().unwrap())
            .collect();
        assert_eq!(source.len(), 51);
        assert_eq!(
            v.keys().map(String::as_str).collect::<BTreeSet<_>>(),
            source
        );
        for (k, n) in [
            (AssetKind::Equipment, 16),
            (AssetKind::Carrier, 14),
            (AssetKind::Institution, 11),
            (AssetKind::Site, 10),
        ] {
            assert_eq!(
                v.values().filter(|r| r.commission.output.kind == k).count(),
                n
            );
        }
        for (k, n) in [
            ("industry", 1),
            ("agriculture_population", 6),
            ("military", 22),
            ("transport", 22),
        ] {
            assert_eq!(v.values().filter(|r| r.category == k).count(), n);
        }
    }
    #[test]
    fn a_local_civil_package_is_neither_new_route_mileage_nor_an_entire_canal() {
        for (id, gate, count) in [("electric_canal_locks", "operating_waterway", 4),
                                  ("interregional_highways", "surveyed_road_alignment", 1)] {
            let c = load().unwrap();
            assert_eq!(c[id].commission.output.count, 1);
            assert_eq!(c[id].operate.capacity.quantity, count);
            for (ptr, value) in [
                ("/commission/output/count", json!(2)),
                ("/operate/condition", json!(gate)),
                ("/operate/capacity/quantity", json!(count+1)),
            ] {
                reject(|v| {
                    let r = v["entries"].as_array_mut().unwrap().iter_mut()
                        .find(|r| r["tech_id"] == id).unwrap();
                    *r.pointer_mut(ptr).unwrap() = value;
                });
            }
        }
    }
    #[test]
    fn fails_on_missing_extra_duplicate_or_swapped_tech() {
        reject(|v| {
            v["entries"].as_array_mut().unwrap().remove(5);
        });
        reject(|v| {
            let r = v["entries"][5].clone();
            v["entries"].as_array_mut().unwrap().push(r);
        });
        reject(|v| v["entries"][0] = v["entries"][1].clone());
        reject(|v| v["entries"][0]["tech_id"] = json!("abrasive_wheels"));
    }
    #[test]
    fn rejects_unknown_buff_fields_at_all_levels() {
        for path in [
            "",
            "/entries/0",
            "/entries/0/commission",
            "/entries/0/commission/inputs/0",
            "/entries/0/commission/crew",
            "/entries/0/commission/output",
            "/entries/0/operate",
            "/entries/0/operate/capacity",
        ] {
            reject(|v| v.pointer_mut(path).unwrap()["throughput_bonus_bp"] = json!(25));
        }
        reject(|v| v["entries"][0]["operate"]["capacity"]["unit"] = json!("+20% output"));
        reject(|v| v["entries"][0]["commission"]["installed_tool"] = json!("modifier_multiplier"));
    }
    #[test]
    fn every_material_position_is_limited_to_distinct_standard_goods() {
        for stage in ["commission", "operate"] {
            reject(|v| v["entries"][0][stage]["inputs"][0]["good"] = json!("free_hydrogen"));
            reject(|v| {
                v["entries"][0][stage]["commodity_byproducts"] = json!([{"good":"bogus","milli":1}])
            });
            reject(|v| {
                let g = v["entries"][0][stage]["inputs"][0].clone();
                v["entries"][0][stage]["inputs"]
                    .as_array_mut()
                    .unwrap()
                    .push(g);
            });
        }
        let mut m = parse(MARKET);
        m["commodities"][1] = m["commodities"][0].clone();
        assert!(audit(EXPANSION, BRIDGE, &m.to_string(), TREE).is_err());
    }
    #[test]
    fn unsigned_nonempty_lots_and_nonzero_outputs_are_mandatory() {
        for stage in ["commission", "operate"] {
            for invalid in [json!(-1), json!(0), json!(0.25), json!("10%")] {
                reject(|v| v["entries"][0][stage]["inputs"][0]["milli"] = invalid);
            }
            reject(|v| v["entries"][0][stage]["inputs"] = json!([]));
        }
        reject(|v| v["entries"][0]["commission"]["output"]["object"] = json!(""));
        reject(|v| v["entries"][0]["commission"]["output"]["count"] = json!(0));
        reject(|v| v["entries"][0]["operate"]["capacity"]["quantity"] = json!(0));
    }
    #[test]
    fn no_unbacked_or_full_refund_from_offcuts() {
        for stage in ["commission", "operate"] {
            reject(|v| {
                v["entries"][0][stage]["commodity_byproducts"] = json!([{"good":"milk","milli":1}])
            });
            reject(|v| {
                v["entries"][0][stage]["commodity_byproducts"] =
                    json!([v["entries"][0][stage]["inputs"][0].clone()])
            });
        }
    }
    #[test]
    fn wrong_site_tool_skill_time_or_source_object_is_rejected() {
        reject(|v| v["entries"][0]["commission"]["site"] = json!("anywhere"));
        reject(|v| v["entries"][0]["commission"]["installed_tool"] = json!(""));
        for stage in ["commission", "operate"] {
            for (k, x) in [
                ("hours_each", json!(0)),
                ("specialists", json!(0)),
                ("specialty", json!("no_skill")),
                ("min_level", json!(0)),
            ] {
                reject(|v| v["entries"][0][stage]["crew"][k] = x);
            }
        }
        reject(|v| v["entries"][0]["commission"]["output"]["kind"] = json!("carrier"));
        reject(|v| v["entries"][0]["commission"]["output"]["object"] = json!("machinery"));
        reject(|v| {
            v["entries"][0]["commission"]["output"]["object"] =
                v["entries"][1]["commission"]["output"]["object"].clone()
        });
    }
    #[test]
    fn workshop_craft_is_distinct_from_the_eventual_service_operator() {
        let rows = load().unwrap();
        let mail = &rows["railway_post"];
        assert_eq!(mail.commission.crew.specialty, "rail_mechanic");
        assert_eq!(mail.operate.crew.specialty, "postal_clerk");
        let plane = &rows["air_medical_transport"];
        assert_eq!(plane.commission.crew.specialty, "aircraft_mechanic");
        assert_eq!(plane.operate.crew.specialty, "medical_coordinator");
    }
    #[test]
    fn year_dependencies_and_canonical_category_are_not_relaxed() {
        reject(|v| v["entries"][0]["available_from"] = json!(1800));
        reject(|v| v["entries"][0]["requires"] = json!([]));
        reject(|v| v["entries"][0]["category"] = json!("industry"));
    }
    #[test]
    fn passenger_places_statistics_and_water_are_not_stock_grants() {
        let v = load().unwrap();
        for (id, gate, unit) in [
            (
                "electric_tramway",
                "energized_rail_leg",
                "passenger_seat_leg",
            ),
            (
                "birth_statistics",
                "source_birth_register",
                "district_birth_return",
            ),
            (
                "milk_hygiene",
                "identified_dairy_lot",
                "inspected_milk_lot_record",
            ),
            (
                "municipal_disinfection",
                "metered_raw_water_batch",
                "treated_water_batch",
            ),
            (
                "telephone_repeaters",
                "connected_line",
                "staffed_trunk_circuit_shift",
            ),
        ] {
            let r = &v[id].operate;
            assert_eq!(r.condition, gate);
            assert_eq!(r.capacity.unit, unit);
            assert!(r.commodity_byproducts.is_empty());
        }
        reject(|v| v["entries"][0]["operate"]["condition"] = json!("always"));
        reject(|v| v["entries"][0]["operate"]["capacity"]["unit"] = json!("district_death_return"));
    }
    #[test]
    fn shuffled_source_order_yields_identical_validated_index() {
        let a = serde_json::to_vec(&load().unwrap()).unwrap();
        let b = changed(|v| v["entries"].as_array_mut().unwrap().reverse()).unwrap();
        assert_eq!(a, serde_json::to_vec(&b).unwrap());
    }
}
