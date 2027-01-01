//! The dated research archive is a reference catalogue, not an appropriation.
use super::{invalid, Technology};
use serde::Deserialize;
use std::{collections::{BTreeMap, BTreeSet}, io};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Domain { Production, Military, Society }
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Direction { pub domain: Domain, pub name: String }
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Annotation { pub direction: String, pub effect_note: String }
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub name: String, pub direction: String, pub available_from: u16,
    pub prerequisites: Vec<String>, pub effect_note: String, pub adoption_note: String,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Research {
    schema_version: u16, base_catalog: String,
    pub directions: BTreeMap<String, Direction>, pub existing: BTreeMap<String, Annotation>,
    pub additions: BTreeMap<String, Candidate>,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SocialReference {
    pub name: String, pub group: String, pub reference_year: u16,
    pub related_research: Vec<String>, pub related_practices: Vec<String>,
    pub example: String, pub limit: String,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Society {
    schema_version: u16, pub topics: BTreeMap<String, SocialReference>,
    pub practices: BTreeMap<String, SocialReference>,
}
pub struct Foundation { pub research: Research, pub society: Society }
pub(super) fn foundation() -> io::Result<&'static Foundation> {
    static ROWS: std::sync::OnceLock<Result<Foundation,String>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| -> Result<_,String> {
        Ok(Foundation {
            research: serde_json::from_slice(include_bytes!("../../../data/technology_foundation/research.json")).map_err(|e|e.to_string())?,
            society: serde_json::from_slice(include_bytes!("../../../data/technology_foundation/society.json")).map_err(|e|e.to_string())?,
        })
    }).as_ref().map_err(invalid)
}
// Only implemented subjects with a priced analogue enter the paid catalogue.
// Durations are simulation assumptions, not claims about historical trials:
// uniform personal equipment uses the steel helmet cycle, gun crew trials
// use the survey and ranging cycle of the existing military mapping project.
pub(super) const SERVICE_TRIALS: [(&str, &str); 70] = [
    ("echeloned_casualty_care","military_nursing"),
    ("field_radio","naval_wireless"),
    ("guerrilla_organization","steel_helmet"),
    ("aerial_reconnaissance","military_aviation"),
    ("air_ground_radio","naval_wireless"),
    ("anti_aircraft_guns","triangulation_mapping"),
    ("fighter_aircraft","military_aviation"),
    ("tactical_bombers","military_aviation"),
    ("close_air_support","military_aviation"),
    ("formation_escort","military_aviation"),
    ("air_warning_radar","naval_wireless"),
    ("air_defence_network","military_switchboards"),
    ("radar_directed_interception","naval_wireless"),
    ("aerial_photo_interpretation","aerial_survey_photography"),
    ("vehicle_radio","naval_wireless"),
    ("armoured_formations","ambulance_trains"),
    ("mechanized_combined_arms","ambulance_trains"),
    ("heavy_tanks","ambulance_trains"),
    ("universal_tanks","ambulance_trains"),
    ("armoured_vehicle_standards","ambulance_trains"),
    ("armoured_personnel_carriers","ambulance_trains"),
    ("medium_tanks","ambulance_trains"),
    ("tank_destroyers","ambulance_trains"),
    ("self_propelled_artillery","ambulance_trains"),
    ("ocean_cruisers","naval_wireless"),
    ("dreadnoughts","naval_wireless"),
    ("fast_battleships","naval_wireless"),
    ("aircraft_carriers","naval_wireless"),
    ("carrier_aircrew_training","military_aviation"),
    ("carrier_task_groups","naval_wireless"),
    ("light_tanks","ambulance_trains"),
    ("infantry_tanks","ambulance_trains"),
    ("armoured_cars","ambulance_trains"),
    ("tracked_chassis","ambulance_trains"),
    ("early_tanks","ambulance_trains"),
    ("armoured_recovery","ambulance_trains"),
    ("motor_supply","ambulance_trains"),
    // Simulation duration for sea trials follows the existing ship-to-shore trial.
    ("destroyers", "naval_wireless"),
    ("standardized_escort_ships","naval_wireless"),
    ("coastal_submarines", "naval_wireless"),
    ("ocean_submarines", "naval_wireless"),
    ("active_sonar", "naval_echo_survey"),
    ("maritime_anti_submarine_patrol","military_aviation"),
    ("floatplane_reconnaissance","military_aviation"),
    ("convoy_escort", "naval_wireless"),
    // Use the existing 120-day troop transport scheduling analogue.
    ("railway_mobilization", "ambulance_trains"),
    // Simulation duration: surveying and siting use the mapping cycle.
    // Dispersed infantry command uses the field telephone drill cycle.
    ("field_fortification", "triangulation_mapping"),
    ("bridging_engineers", "triangulation_mapping"),
    ("mechanized_engineers", "triangulation_mapping"),
    ("service_rifles", "steel_helmet"),
    ("semi_automatic_rifles", "steel_helmet"),
    ("assault_rifles", "steel_helmet"),
    // Use the same personal equipment trial cycle as service rifles.
    ("light_machine_guns", "steel_helmet"),
    ("submachine_guns", "steel_helmet"),
    ("anti_tank_rifles", "steel_helmet"),
    ("infantry_anti_tank_weapons", "steel_helmet"),
    ("open_order_tactics", "field_telephone"),
    ("quick_firing_field_guns", "triangulation_mapping"),
    ("motorized_artillery","triangulation_mapping"),
    ("motorized_infantry","ambulance_trains"),
    ("anti_tank_guns","triangulation_mapping"),
    ("rocket_artillery","triangulation_mapping"),
    ("mobile_fuel_depots","triangulation_mapping"),
    // Crew-served pieces need a ranging cycle. Linking prepared positions
    // uses the existing field signalling drill, with no free weapons issued.
    ("heavy_machine_guns", "triangulation_mapping"),
    ("mortars", "triangulation_mapping"),
    ("heavy_howitzers", "triangulation_mapping"),
    ("positional_defence", "field_telephone"),
    // Rehearse relief orders over the same command-link cycle as the forward line.
    ("defence_in_depth", "field_telephone"),
    // Use the mapping cycle to range a marked target and the telephone
    // cycle to practise calling fire during an infantry assault.
    ("artillery_spotting", "triangulation_mapping"),
    ("infantry_artillery_coordination", "field_telephone"),
];

// Field rotations use the existing plot cycle, channels the irrigation
// works cycle, and nutrient comparisons the replicated field trial cycle.
pub(super) const FIELD_TRIALS: [(&str, &str); 8] = [
    ("disease_resistant_crops","experimental_plot_statistics"),
    ("regional_variety_trials", "experimental_plot_statistics"),
    ("universal_tractor_hitch", "row_crop_tractors"),
    ("mechanical_grain_drying", "grain_grading"),
    ("combine_harvesters", "farm_tractors"),
    ("crop_rotation", "field_trials"),
    ("irrigation_drainage", "qanat_irrigation"),
    ("soil_nutrient_analysis", "experimental_plot_statistics"),
];

pub(super) const CARRIAGE_TRIALS:[(&str,&str);13]=[("teleprinters","automatic_exchange"),("long_distance_telephony","civil_telephone"),("submarine_cable_network","civil_telegraph"),
    ("diesel_electric_locomotives","steam_railway"),
    ("prefabricated_housing","interregional_highways"),
    ("international_air_traffic_control","aerodrome_control"),
    ("international_postal_agreements","scheduled_airmail"),
    ("reinforced_concrete_bridges","road_inventory"),
    ("paved_trunk_roads","interregional_highways"),
    ("centralized_traffic_control","rail_dispatch"),
    ("heavy_haul_rail","steam_railway"),
    ("cold_storage_transshipment","refrigerated_shipping"),("intermodal_bills","rail_dispatch")];

pub(super) const MILL_TRIALS:[(&str,&str);16]=[("alloy_steel","crystal_analysis"),("motor_trucks","internal_combustion"),
    ("electronic_computers","thermionic_triode"),
    ("synthetic_rubber","high_pressure_catalysis"),
    ("carbide_cutting_tools","abrasive_wheels"),
    ("copying_machine_tools","self_aligning_bearings"),
    ("precision_grinders","self_aligning_bearings"),
    ("supercharged_engines","compression_ignition"),
    ("welded_hulls","crystal_analysis"),
    ("sectional_shipbuilding","moving_assembly"),
    ("quick_freezing","centrifugal_chillers"),
    ("catalytic_refining","refinery_cracking"),
    ("regional_power_grid","ac_distribution"),("interconnected_dispatch","ac_distribution"),
    ("acceptance_sampling","statistical_process_control"),("interchangeable_parts_standards","statistical_process_control")];

pub(super) fn service_trial(id: &str) -> bool {
    SERVICE_TRIALS.iter().any(|&(subject, _)| subject == id)
}

impl Foundation {
    pub(super) fn activate(&self, rows: &mut BTreeMap<String, Technology>) -> io::Result<()> {
        // Validate all archive edges against the unchanged opening graph first.
        self.validate(rows)?;
        let production = crate::tech_pm::expansion::TRIALS.iter().map(|t|
            (t.subject, t.analogue, Domain::Production, super::Category::Industry));
        let service = SERVICE_TRIALS.into_iter().map(|(id, basis)|
            (id, basis, Domain::Military, super::Category::Military));
        let field = FIELD_TRIALS.into_iter().map(|(id, basis)|
            (id, basis, Domain::Production, super::Category::AgriculturePopulation));
        let carriage=CARRIAGE_TRIALS.into_iter().map(|(id,basis)|
            (id,basis,if matches!(id,"submarine_cable_network"|"long_distance_telephony"|"teleprinters"|"intermodal_bills"|"international_postal_agreements"|"international_air_traffic_control") {Domain::Society} else {Domain::Production},super::Category::Transport));
        let mill=MILL_TRIALS.into_iter().map(|(id,basis)|
            (id,basis,Domain::Production,super::Category::Industry));
        // Collect only implemented trials. Archive-only additions cannot
        // satisfy a bill, and a new trial cannot price another trial.
        let trials=mill.chain(service).chain(production).chain(field).chain(carriage).collect::<Vec<_>>();
        let mut payable=BTreeSet::new();
        for id in trials.iter().map(|t|t.0).chain(super::social::TRIALS.iter().map(|t|t.id)) {
            if rows.contains_key(id) || !payable.insert(id) {
                return Err(invalid(format!("duplicate payable trial {id}")));
            }
        }
        let implemented=|id:&str|rows.contains_key(id) || payable.contains(id);
        let mut additions=BTreeMap::<String,Technology>::new();
        for (id, analogue, domain, category) in trials {
            let candidate = self.research.additions.get(id).ok_or_else(|| invalid("missing trial"))?;
            let basis = rows.get(analogue).ok_or_else(|| invalid("missing trial duration basis"))?;
            if self.research.directions[&candidate.direction].domain != domain
                || id=="alloy_steel" && candidate.direction!="metallurgy"
                || id=="electronic_computers" && candidate.direction!="electrical_equipment"
                || matches!(id,"precision_grinders"|"copying_machine_tools"|"carbide_cutting_tools") && candidate.direction!="precision_machining"
                || matches!(id,"welded_hulls"|"sectional_shipbuilding") && candidate.direction!="shipbuilding"
                || matches!(id,"catalytic_refining"|"synthetic_rubber") && candidate.direction!="chemical_materials"
                || id=="quick_freezing" && candidate.direction!="refrigeration"
                || matches!(id,"motor_trucks"|"supercharged_engines") && candidate.direction!="combustion_engines"
                || matches!(id,"regional_power_grid"|"interconnected_dispatch") && candidate.direction!="power_engineering"
                || matches!(id,"acceptance_sampling"|"interchangeable_parts_standards") && candidate.direction!="quality_control"
                || category == super::Category::AgriculturePopulation && candidate.direction !=
                    (match id {
                        "combine_harvesters" | "universal_tractor_hitch" => "agricultural_machinery",
                        "mechanical_grain_drying" => "food_processing",
                        "regional_variety_trials"|"disease_resistant_crops" => "crop_breeding",
                        _ => "agronomy",
                    })
                || category == super::Category::Transport && candidate.direction != (match id {
                    "international_postal_agreements"=>"postal_services",
                    "international_air_traffic_control"=>"transport_management",
                    "heavy_haul_rail"|"centralized_traffic_control"|"diesel_electric_locomotives"=>"railway_engineering",
                    "paved_trunk_roads"|"reinforced_concrete_bridges"|"prefabricated_housing"=>"municipal_engineering",
                    "submarine_cable_network"|"long_distance_telephony"|"teleprinters"=>"telecommunications","intermodal_bills"=>"transport_management",_=>"refrigeration"})
                || basis.category != category || !self.research.existing.contains_key(analogue)
                || !candidate.prerequisites.iter().all(|p| implemented(p))
            {
                return Err(invalid("unpriced or unreachable trial"));
            }
            if let Some(t) = crate::tech_pm::expansion::trial(id) {
                let catalog = crate::tech_pm::catalog();
                let bill = catalog.method(t.method)?;
                if t.year != candidate.available_from || t.year != bill.available_from
                    || bill.recipe != catalog.method(t.base)?.recipe
                    || !bill.required_technologies().any(|key| key == id)
                    || bill.required_technologies().any(|key| !implemented(key))
                {
                    return Err(invalid("production trial does not match its bill"));
                }
            }
            let row = Technology {
                name: candidate.name.clone(), category,
                available_from: candidate.available_from, research_days: basis.research_days,
                prerequisites: candidate.prerequisites.clone(), modifiers: BTreeMap::new(),
                history: format!("{}{}", candidate.effect_note, candidate.adoption_note),
                source: format!("data/technology_foundation/research.json#{id} · 模拟工期参照{}", basis.name),
            };
            additions.insert(id.into(), row);
        }
        for trial in super::social::TRIALS {
            let id = trial.id;
            let candidate = self.research.additions.get(id).ok_or_else(|| invalid("missing social trial"))?;
            if self.research.directions[&candidate.direction].domain != Domain::Society
                || candidate.direction != trial.direction || trial.days == 0
                || !candidate.prerequisites.iter().all(|p| implemented(p))
            {
                return Err(invalid("unpriced or unreachable social trial"));
            }
            additions.insert(id.into(), Technology {
                name: candidate.name.clone(), category: if id=="trade_protection" {super::Category::Industry}
                    else {super::Category::AgriculturePopulation},
                available_from: candidate.available_from, research_days: trial.days,
                prerequisites: candidate.prerequisites.clone(), modifiers: BTreeMap::new(),
                history: format!("{}{}", candidate.effect_note, candidate.adoption_note),
                source: format!("data/technology_foundation/research.json#{id} · 模拟工期参照{}", trial.basis),
            });
        }
        rows.append(&mut additions);
        Ok(())
    }

    pub(super) fn validate(&self, base:&BTreeMap<String, Technology>) -> io::Result<()> {
        let r=&self.research; let s=&self.society;
        if r.schema_version!=1 || s.schema_version!=1 || r.base_catalog!="data/world_map/historical/tech_tree_1900.json"
            || !r.existing.keys().eq(base.keys())
            || r.directions.values().any(|v|v.name.trim().is_empty())
            || r.existing.values().any(|v|!r.directions.contains_key(&v.direction) || v.effect_note.trim().is_empty())
        { return Err(invalid("incompatible research archive")); }
        let mut graph:BTreeMap<&str,(&[String],u16)>=base.iter().map(|(id,v)|(id.as_str(),(v.prerequisites.as_slice(),v.available_from))).collect();
        for (id,v) in &r.additions {
            if !super::local_id(id) || !r.directions.contains_key(&v.direction) || v.name.trim().is_empty()
                || v.effect_note.trim().is_empty() || v.adoption_note.trim().is_empty()
                || graph.insert(id,(&v.prerequisites,v.available_from)).is_some() {return Err(invalid(format!("invalid archive row {id}")));}
        }
        for (id,(deps,y)) in &graph {
            if deps.iter().collect::<BTreeSet<_>>().len()!=deps.len() ||
                deps.iter().any(|p|graph.get(p.as_str()).is_none_or(|(_,year)|year>y)) {
                return Err(invalid(format!("invalid archive prerequisite {id}")));
            }
        }
        let mut done=BTreeSet::new();
        while done.len()<graph.len() {
            let before=done.len();
            for (&id,(deps,_)) in &graph {
                if deps.iter().all(|p|done.contains(p.as_str())) {done.insert(id);}
            }
            if done.len()==before {return Err(invalid("cycle in research archive"));}
        }
        for (id,v) in s.topics.iter().chain(&s.practices) {
            if graph.contains_key(id.as_str()) || s.topics.contains_key(id) && s.practices.contains_key(id)
                || v.related_research.iter().any(|p|!graph.contains_key(p.as_str())) ||
                v.related_practices.iter().any(|p|!s.practices.contains_key(p)) ||
                v.name.is_empty() || v.group.is_empty() || v.example.is_empty() || v.limit.is_empty() {
                return Err(invalid(format!("invalid social reference {id}")));
            }
        }
        Ok(())
    }
}
