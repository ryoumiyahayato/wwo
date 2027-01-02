//! Technology adoption in the formal world. A project occupies one owner's research
//! slot for whole simulation days. Orders after midnight begin the following day.
use super::{invalid, local_id, GameClock, InitialWorld, OrganizationDirectory, MINUTES_PER_DAY};
use crate::diagnostics::Diagnostic;

#[path = "formal_personal_tech.rs"]
mod personal;
pub(in crate::formal_bootstrap) use personal::Adoption;
pub use personal::{DrawingOffer, MethodStatus, OrganizationTechnology, PatentFare, ResearchOrder};
#[path = "formal_tech_foundation.rs"]
mod foundation;
#[path = "formal_tech_pilots.rs"]
mod pilots;
#[path = "formal_tech_social.rs"]
mod social;
#[path = "formal_tech_institutes.rs"]
mod institutes;
#[path = "formal_tech_workshop_wait.rs"]
mod workshop_wait;
#[path="formal_tech/preliminary.rs"]mod preliminary;
#[path = "formal_tech_routes.rs"]
mod routes;
#[cfg(test)]
#[path = "formal_tech_native_tests.rs"]
mod native_tests;
pub use foundation::Foundation;
#[derive(Clone,Copy,PartialEq,Eq)]
pub(in crate::formal_bootstrap) enum DrawingDecision {Rejected,Pending,Paid}
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::Arc};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Category { Industry, AgriculturePopulation, Transport, Military }

/// Retired bonus categories. Kept for neutral compatibility queries, not gameplay.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    TransportCapacity,
    CensusEfficiency,
    PopulationHealth, MilitaryCommunications, MilitaryObservation, MilitaryMedicalSupport,
    MilitaryProtection,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Technology {
    pub name: String,
    pub category: Category,
    pub available_from: u16,
    pub research_days: u16,
    pub prerequisites: Vec<String>,
    pub modifiers: BTreeMap<Modifier, u16>,
    pub history: String,
    pub source: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Opening {
    unlocked: BTreeSet<String>,
    agenda: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TechnologyCatalog {
    #[serde(rename = "basis")]
    _basis: String,
    technologies: BTreeMap<String, Technology>,
    opening: BTreeMap<String, Opening>,
}

impl TechnologyCatalog {
    pub(super) fn load(directory: &OrganizationDirectory) -> io::Result<Self> {
        let mut catalog: Self = serde_json::from_slice(include_bytes!(
            "../../../data/world_map/historical/tech_tree_1900.json"
        ))?;
        let rows = &catalog.technologies;
        for (id, row) in rows {
            if !local_id(id) || row.name.is_empty() || row.research_days == 0
                || !row.modifiers.is_empty()
                || row.prerequisites.iter().any(|p| !rows.contains_key(p))
            {
                return Err(invalid(format!("invalid technology definition: {id}")));
            }
        }
        // Resolve the graph independently of JSON order.
        let mut reachable = BTreeSet::new();
        while reachable.len() < rows.len() {
            let before = reachable.len();
            for (id, row) in rows {
                if row.prerequisites.iter().all(|p| reachable.contains(p.as_str())) {
                    reachable.insert(id.as_str());
                }
            }
            if before == reachable.len() { return Err(invalid("cyclic technology prerequisites")); }
        }
        for (owner, seed) in &catalog.opening {
            if !directory.governments.contains(owner) {
                return Err(invalid(format!("unknown opening research organization: {owner}")));
            }
            let mut planned = seed.unlocked.clone();
            for id in &seed.unlocked {
                if !rows.get(id).is_some_and(|row| row.available_from <= 1900
                    && row.prerequisites.iter().all(|p| seed.unlocked.contains(p))) {
                    return Err(invalid(format!("invalid opening technology: {owner}/{id}")));
                }
            }
            for id in &seed.agenda {
                if !rows.get(id).is_some_and(|row| row.prerequisites.iter().all(|p| planned.contains(p)))
                    || !planned.insert(id.clone()) {
                    return Err(invalid(format!("invalid research agenda: {owner}/{id}")));
                }
            }
        }
        foundation::foundation()?.activate(&mut catalog.technologies)?;
        Ok(catalog)
    }

    fn unlocked_on(&self, owner: &str, state: &OwnerResearch, id: &str) -> Option<i64> {
        if self.opening.get(owner).is_some_and(|seed| seed.unlocked.contains(id)) { Some(0) }
        else { state.completed.get(id).copied() }
    }

    #[cfg(test)]
    fn prerequisites_met(&self, owner: &str, state: &OwnerResearch, row: &Technology, day: i64) -> bool {
        row.prerequisites.iter().all(|id| self.unlocked_on(owner, state, id).is_some_and(|when| when <= day))
    }

    #[cfg(test)]
    fn eligible(&self, owner: &str, state: &OwnerResearch, id: &str, day: i64, year: i64) -> bool {
        self.technologies.get(id).is_some_and(|row| i64::from(row.available_from) <= year
            && self.unlocked_on(owner, state, id).is_none()
            && self.prerequisites_met(owner, state, row, day))
    }
}


/// Pre-change booking limits are kept only for restoring already committed
/// freight. New quotes are always based on the physical network.
const LEGACY_BOOKED_TRANSPORT_BP: &[(&str, u64)] = &[
    ("ac_mainline", 190),
    ("aerodrome_control", 60),
    ("automatic_exchange", 45),
    ("civil_air_navigation", 45),
    ("civil_telegraph", 35),
    ("civil_telephone", 35),
    ("coastal_lights", 55),
    ("electric_canal_locks", 125),
    ("electric_metro", 140),
    ("electric_tramway", 100),
    ("flying_boat_service", 55),
    ("interregional_highways", 100),
    ("lighted_airways", 75),
    ("marine_gyrocompass", 65),
    ("maritime_radio", 75),
    ("ocean_diesel", 155),
    ("powered_flight", 15),
    ("rail_air_brakes", 80),
    ("rail_block_signalling", 60),
    ("rail_dispatch", 55),
    ("rail_standard_time", 55),
    ("railway_post", 50),
    ("refrigerated_shipping", 80),
    ("road_inventory", 55),
    ("scheduled_airmail", 65),
    ("steam_railway", 240),
    ("uniform_road_signs", 50),
];

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Project { technology: String, start_day: i64, #[serde(default)] workshop_required: bool }

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Appropriation {
    payment:String, payer:String, market:String, start_day:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    joint:Option<institutes::Agreement>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    trial:Option<preliminary::Trial>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnerResearch {
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    affiliated:BTreeMap<String,institutes::Placement>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    proposal:Option<institutes::Proposal>,
    /// Opening knowledge belongs to the catalog. Only subsequent unlock dates are saved.
    completed: BTreeMap<String, i64>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    appropriations:BTreeMap<String,Appropriation>,
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")]
    legacy_unreceipted:BTreeSet<String>,
    // At most the two exchange-verifiable industrial studies per registered owner.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    workshop_starts: BTreeMap<String, i64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    automatic_shop:Option<workshop_wait::Contract>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    autonomous_research_paused: bool,
    // Applies only to the current paid attempt. Idle pauses remain separate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pause_after_project: bool,
    active: Option<Project>,
    // Once a civic identity is legally retired, preserve the last actually
    // paid unfinished order as history, not a transferable slot or discovery.
    #[serde(default,skip_serializing_if="Option::is_none")]
    retired_project:Option<Project>,
}

pub(super) type ResearchBook = BTreeMap<String, OwnerResearch>;

impl OwnerResearch {
    fn finish_project(&mut self, day: i64) {
        let project = self.active.take().expect("active research");
        self.autonomous_research_paused = std::mem::take(&mut self.pause_after_project);
        self.completed.insert(project.technology, day);
    }
}

/// Only called when reading a genuine pre-receipt document (never on a new save).
pub(super) fn mark_original_research_history(book:&mut ResearchBook) {
    for s in book.values_mut() {
        s.legacy_unreceipted=s.completed.keys().cloned()
            .chain(s.active.iter().map(|p|p.technology.clone())).collect();
    }
}

pub(super) struct TechnologySystem {
    // Intraday staffing, reconstructed from the active pair on each shift.
    research_posts:BTreeMap<String,(i64,String)>,
    partnerships:BTreeSet<String>,
    catalog: Arc<TechnologyCatalog>,
    pub(super) dated_enterprise_opening: bool,
    pub(super) research: ResearchBook,
}

impl TechnologySystem {
    pub(super) fn opening(catalog: Arc<TechnologyCatalog>) -> Self {
        let research = catalog.opening.keys().map(|owner| (owner.clone(), OwnerResearch::default())).collect();
        Self { catalog, research, dated_enterprise_opening:true, research_posts:BTreeMap::new(),partnerships:BTreeSet::new() }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct ResearchProgress<'a> {
    pub technology: &'a str,
    pub start_day: i64,
    pub elapsed_days: i64,
    pub required_days: u16,
}

fn conversion_path(site: &str, recipe: &str, current: &str,
    target: &crate::tech_pm::ProductionMethod, year: i64) -> bool {
    use crate::tech_pm::industrial::{compatible_predecessor, installation_valid, site_allows};
    target.recipe == recipe && target.id != current && i64::from(target.available_from) <= year
        && installation_valid(site, &target.id) && site_allows(site, &target.id)
        && compatible_predecessor(current, &target.id)
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct ResearchRank {
    gain: std::cmp::Reverse<i128>,
    pub(super) distance: usize,
}

impl ResearchRank {
    fn neutral(distance: usize) -> Self {
        Self { gain: std::cmp::Reverse(0), distance }
    }

    pub(super) fn selection_key(self, days: u16, tech: &str) -> (Self, u16, &str) {
        (self, days, tech)
    }
}

fn rank_method_path<'a>(effects: &mut BTreeMap<&'a str, ResearchRank>, path: BTreeSet<&'a str>,
    gain: Option<i128>) {
    // A losing conversion cannot erase another use or lend it a shorter path.
    let gain = gain.unwrap_or(0);
    if gain < 0 { return; }
    let route = ResearchRank { gain: std::cmp::Reverse(gain), distance: path.len() };
    for id in path {
        let rank = effects.entry(id).or_insert(route);
        *rank = (*rank).min(route);
    }
}

fn next_full_day(clock: GameClock) -> i64 {
    let time = clock.snapshot();
    clock.current_day() + i64::from(time.total_minutes % MINUTES_PER_DAY != 0 || time.subminute_millis != 0)
}

impl InitialWorld {
    pub(super) fn opening_technology_diagnostics(&self) -> Vec<Diagnostic> {
        // A present, explicitly empty seed is intentional. Only a missing owner
        // row loses the sovereign government's opening research configuration.
        self.sources.polities.values().filter_map(|polity| {
            let runtime_id = polity.runtime_id();
            let owner = self.organization_directory.governments.for_polity(&runtime_id)?;
            (!self.technology.catalog.opening.contains_key(owner)).then(|| Diagnostic::error(
                "TECHNOLOGY_OPENING_SEED_MISSING", "formal_tech", "world.assembly",
                "主权政府的开局科技与研究计划未配置", "opening 中缺少整条政府配置；显式空配置仍合法",
            ).with_record(owner).with_field("opening")
                .with_dependency(format!("opening.{owner}"))
                .with_expected("已登记的科技 seed（允许 unlocked 与 agenda 均为空）")
                .with_actual("缺失")
                .embedded("data/world_map/historical/tech_tree_1900.json"))
        }).collect()
    }

    pub(super) fn technologies(&self) -> &BTreeMap<String, Technology> { &self.technology.catalog.technologies }

    pub fn research_foundation(&self) -> &'static Foundation {
        foundation::foundation().expect("validated on bootstrap")
    }

    pub(super) fn license_research_stopped(&self,owner:&str)->bool {
        self.technology.research.get(owner).is_some_and(|s|s.autonomous_research_paused || s.pause_after_project)
    }

    pub(super) fn autonomous_research_paused(&self, owner: &str) -> bool {
        self.research_owner(owner).and_then(|key|self.technology.research.get(key))
            .is_some_and(|s|s.autonomous_research_paused)
    }

    // Only new conversions use today's site and predecessor restrictions.
    // Existing installations and paid contracts keep their original authority.
    fn research_line(&self, owner: &str) -> Option<(&crate::formal_enterprise::IndustrialPlant, &str)> {
        let firm = self.organization(owner)?.firm.as_deref()?;
        let plant = self.funded_site_base(firm)?;
        let current = self.production_method(firm)?.operating_id()?;
        if !self.organization_operating(owner) || self.industrial_principal(plant)?.0 != owner
            || self.administration().get(plant.district_id).is_some_and(|r| r.contested)
            || self.pending_kit(owner).is_some()
        {
            return None;
        }
        Some((plant, current))
    }

    // An advanced shift can qualify only at a live, convertible base plant.
    // Market conditions govern the observation date, not replay of a past shift.
    pub(in crate::formal_bootstrap) fn extension_practice_site(&self,owner:&str,subject:&str)->bool {
        let Some(t)=crate::tech_pm::expansion::trial(subject) else {return false};
        let Some((plant,current))=self.research_line(owner) else {return false};
        current==t.base && crate::tech_pm::catalog().method(t.method)
            .is_ok_and(|m|self.research_conversion(plant,current,m))
    }
    fn research_conversion(&self, plant: &crate::formal_enterprise::IndustrialPlant,
        current: &str, target: &crate::tech_pm::ProductionMethod) -> bool {
        // Match the permanent installation ban without requiring mastery before study.
        plant.allows_new_method_contract()
            && conversion_path(plant.registered_key(), &plant.recipe, current, target, self.clock.current_date().year)
            && self.extension_market_ready(plant, target, false)
            && (target.id != "arms_factory.field_sets" || self.administration().get(plant.district_id)
                .and_then(|r| r.controlling_government_org_id.as_deref())
                .and_then(|o| self.active_opponent(o)).is_some())
    }

    // The catalogue validates an acyclic graph with prerequisites dated no later
    // than their dependent. Stop at knowledge already held by this organization.
    fn missing_research<'a>(&'a self, owner: &str, roots: impl IntoIterator<Item = &'a str>)
        -> BTreeSet<&'a str> {
        let mut pending: Vec<_> = roots.into_iter().collect();
        let mut missing = BTreeSet::new();
        while let Some(id) = pending.pop() {
            let Some((key, row)) = self.technologies().get_key_value(id) else { continue };
            if i64::from(row.available_from) <= self.clock.current_date().year
                && !self.technology_known_by(owner, id, self.clock.current_day())
                && missing.insert(key.as_str())
            {
                pending.extend(row.prerequisites.iter().map(String::as_str));
            }
        }
        missing
    }

    // Only an observed local use can sponsor a first appropriation. A
    // prerequisite can be the first payable step toward that use.
    pub(super) fn proposed_civic_research_cost(&self,owner:&str)->Option<i64> {
        if self.autonomous_research_paused(owner) || self.research_progress(owner).is_some()
            || !self.research_slot_available(owner,false) {return None;}
        let roots=self.member_research_uses(owner);
        let empty=OwnerResearch::default();
        let state=self.technology.research.get(owner).unwrap_or(&empty);
        self.missing_research(owner,roots)
            .into_iter().filter(|id|self.can_study(owner,state,id,self.clock.current_day(),self.clock.current_date().year) && !self.defer_automatic_study(owner,id))
            .map(|id|i64::from(self.technologies()[id].research_days)).min()
    }

    /// Rank plant subjects by the fewest missing studies to a usable method.
    /// A shared prerequisite keeps its best route. General uses remain eligible.
    fn research_effects(&self, owner: &str) -> BTreeMap<&str, ResearchRank> {
        self.ranked_effects(owner,None)
    }

    // Keep the use case on every missing edge. A radio prerequisite for
    // deployed infantry competes as defence, not as a general transport study.
    fn government_routes(&self,owner:&str,crisis:Option<Category>)->BTreeMap<&str,(bool,usize)> {
        let mut routes=BTreeMap::new();
        let mut offer=|root:&'static str,need:Option<Category>,practical:bool| {
            let path=self.missing_research(owner,[root]);
            let rank=(crisis.is_some() && crisis!=need,if practical {path.len()} else {usize::MAX});
            for id in path {
                let slot=routes.entry(id).or_insert(rank);
                *slot=(*slot).min(rank);
            }
        };
        for id in self.general_research_subjects(owner).into_iter()
            .chain(["triangulation_mapping","machine_tools","ac_distribution"]) {
            let industrial=self.technologies().get(id).is_some_and(|row|row.category==Category::Industry);
            offer(id,industrial.then_some(Category::Industry),false);
        }
        for root in self.service_research_subjects(owner) {offer(root,Some(Category::Military),true);}
        for root in self.naval_research_subjects(owner) {offer(root,Some(Category::Military),true);}
        if self.executive_budget_site(owner) {offer("executive_budget",None,true);}
        if self.rail_muster_site(owner) {offer("railway_mobilization",Some(Category::Military),true);}
        if self.motor_study_site(owner) {offer("motor_supply",Some(Category::Military),true);}
        if self.tow_study_site(owner) {offer("motorized_artillery",Some(Category::Military),true);}
        if self.ride_study_site(owner) {offer("motorized_infantry",Some(Category::Military),true);}
        if self.gun_study_site(owner) {offer("anti_tank_guns",Some(Category::Military),true);}
        if self.rocket_study_site(owner) {offer("rocket_artillery",Some(Category::Military),true);}
        if self.mobile_fuel_site(owner) {offer("mobile_fuel_depots",Some(Category::Military),true);}
        if self.air_watch_site(owner){offer("aerial_reconnaissance",Some(Category::Military),true);}
        if self.support_study(owner){offer("air_ground_radio",Some(Category::Military),true);}
        if self.flak_candidate(owner){offer("anti_aircraft_guns",Some(Category::Military),true);}
        if self.fighter_study(owner){offer("fighter_aircraft",Some(Category::Military),true);}
        if self.bomber_study(owner){offer("tactical_bombers",Some(Category::Military),true);}
        if self.close_study(owner){offer("close_air_support",Some(Category::Military),true);}
        if self.escort_study(owner){offer("formation_escort",Some(Category::Military),true);}
        if self.sea_air_study(owner){offer("maritime_anti_submarine_patrol",Some(Category::Military),true);}
        if self.float_study(owner){offer("floatplane_reconnaissance",Some(Category::Military),true);}
        if self.deck_training_site(owner){offer("carrier_aircrew_training",Some(Category::Military),true);}
        if self.naval_group_site(owner){offer("carrier_task_groups",Some(Category::Military),true);}
        if self.rear_site(owner){offer("echeloned_casualty_care",Some(Category::Military),true);}
        if let Some(id)=self.field_station_subject(owner){offer(id,Some(Category::Military),true);}
        if self.radar_study(owner){offer("air_warning_radar",Some(Category::Military),true);}
        if self.board_study(owner){offer("military_switchboards",Some(Category::Military),true);}
        if self.net_study(owner){offer("air_defence_network",Some(Category::Military),true);}
        if self.vector_study(owner){offer("radar_directed_interception",Some(Category::Military),true);}
        let today=self.clock.current_day();
        if self.photo_study_record(owner,today,false,true){
            offer("aerial_survey_photography",Some(Category::Military),true);
            if self.technology_known_by(owner,"aerial_survey_photography",today){
                offer("aerial_photo_interpretation",Some(Category::Military),true);
            }
        }
        if self.liaison_site(owner){offer("guerrilla_organization",Some(Category::Military),true);}
        if let Some(id)=self.radio_topic(owner) {offer(id,Some(Category::Military),true);}
        if self.group_site(owner,false){offer("armoured_formations",Some(Category::Military),true);}
        if self.group_site(owner,true){offer("mechanized_combined_arms",Some(Category::Military),true);}
        if self.armory_alloy_site(owner) || self.yard_alloy_site(owner) {offer("alloy_steel",Some(Category::Military),true);}
        if self.cutter_site(owner) {offer("carbide_cutting_tools",Some(Category::Military),true);}
        if self.rail_grinder_site(owner) {offer("precision_grinders",Some(Category::Military),true);}
        if let Some(id)=self.flight_topic(owner) {offer(id,Some(if id=="powered_flight"{Category::Transport}else{Category::Military}),true);}
        if self.engine_field_need(owner){offer("internal_combustion",Some(Category::Industry),true);}
        if let Some(id)=self.mail_topic(owner){offer(id,Some(Category::Transport),true);}
        if self.water_study(owner){offer("flying_boat_service",Some(Category::Transport),true);}
        if self.yard_alloy_site(owner) {offer("supercharged_engines",Some(Category::Military),true);}
        if self.welding_site(owner) {offer("welded_hulls",Some(Category::Industry),true);}
        if self.section_site(owner) {offer("sectional_shipbuilding",Some(Category::Industry),true);}
        if self.arsenal_parts_site(owner) {offer("interchangeable_parts_standards",Some(Category::Industry),true);}
        if self.teleprinter_site(owner) {offer("teleprinters",Some(Category::Transport),true);}
        if self.computer_study(owner,self.clock.current_day(),true){offer("electronic_computers",Some(Category::Industry),true);}
        if self.birth_statistics_study(owner){offer("birth_statistics",Some(Category::AgriculturePopulation),true);}
        if self.long_phone_site(owner) {offer("long_distance_telephony",Some(Category::Transport),true);}
        if self.rail_study_site(owner) {offer("heavy_haul_rail",Some(Category::Transport),true);}
        if self.panel_study(owner,self.clock.current_day(),true){offer("prefabricated_housing",Some(Category::Transport),true);}
        if self.bridge_study_site(owner,self.clock.current_day(),true) {offer("reinforced_concrete_bridges",Some(Category::Transport),true);}
        for id in ["interregional_highways","paved_trunk_roads"] {
            if self.road_study_site(owner,id,self.clock.current_day()) {offer(id,Some(Category::Transport),true);}
        }
        if self.control_site(owner) {offer("centralized_traffic_control",Some(Category::Transport),true);}
        if self.chassis_study_site(owner) {offer("tracked_chassis",Some(Category::Military),true);}
        if self.army_plate_site(owner) {offer("continuous_rolling",Some(Category::Military),true);}
        if self.tank_study_site(owner) {offer("early_tanks",Some(Category::Military),true);}
        if self.heavy_tank_site(owner) {offer("heavy_tanks",Some(Category::Military),true);}
        if self.universal_site(owner){offer("universal_tanks",Some(Category::Military),true);}
        if self.armour_parts_site(owner){offer("armoured_vehicle_standards",Some(Category::Military),true);}
        if self.carrier_site(owner) {offer("armoured_personnel_carriers",Some(Category::Military),true);}
        if self.tank_design_site(owner) {
            for design in ["light_tanks","infantry_tanks"] {offer(design,Some(Category::Military),true);}
            for design in ["medium_tanks","tank_destroyers","self_propelled_artillery"] {
                if self.medium_study_site(owner,design) {offer(design,Some(Category::Military),true);}
            }
        }
        if self.recovery_study_site(owner) {offer("armoured_recovery",Some(Category::Military),true);}
        if self.scout_study_site(owner) {offer("armoured_cars",Some(Category::Military),true);}
        if self.engineer_study_site(owner) {offer("mechanized_engineers",Some(Category::Military),true);}
        for root in self.field_research_subjects(owner) {offer(root,Some(Category::AgriculturePopulation),true);}
        for root in self.social_research_subjects(owner) {offer(root,None,true);}
        routes
    }

    // This call owns the entire review. No candidate can be saved or reused
    // across a mutation. The private payment path still checks live ownership,
    // slot, prerequisites, appropriations, pause and the available balance.
    pub(super) fn commission_government_study(&mut self,owner:&str,crisis:Option<Category>,cap:i64)->io::Result<()> {
        if self.political_organization(owner).is_none() || self.research_owner(owner)!=Some(owner)
            || !self.research_slot_available(owner,false) || cap<=0 {return Ok(());}
        let empty=OwnerResearch::default();
        let state=self.technology.research.get(owner).unwrap_or(&empty);
        let opening=self.technology.catalog.opening.get(owner);
        let day=self.clock.current_day();
        let year=self.clock.current_date().year;
        let selected=self.government_routes(owner,crisis).into_iter().filter_map(|(id,(other,distance))|{
            let row=&self.technologies()[id];
            if i64::from(row.research_days)>cap || !self.can_study(owner,state,id,day,year)
                || self.defer_automatic_study(owner,id) {return None;}
            let agenda=opening.and_then(|o|o.agenda.iter().position(|k|k==id)).unwrap_or(usize::MAX);
            Some((other,agenda,distance,row.research_days,id))
        }).min().map(|(_,_,_,_,id)|id.to_owned());
        // Preserve government crisis and opening priorities. An ordinary
        // review may take the mutually agreed study before a general item.
        if crisis.is_none() && !state.affiliated.is_empty()
            && selected.as_deref().is_none_or(|id|self.general_research_subjects(owner).contains(&id)
                && !opening.is_some_and(|o|o.agenda.iter().any(|k|k==id))) {
            if let Some((firm,id,close))=self.partnership_quotes(owner).into_iter()
                .filter(|(_,id,_)|(i64::from(self.technologies()[id].research_days)+1)/2<=cap)
                .filter(|(firm,id,close)|self.live_proposal(owner,firm,id,*close))
                .min_by_key(|(firm,_,_)|self.open_proposal(firm).map(|q|q.minute)) {
                return self.sign_partnership(owner,&firm,&id,close,false);
            }
        }
        if let Some(id)=selected {self.pay_selected_study(owner,&id,false)?;}
        Ok(())
    }

    fn general_research_subjects(&self,owner:&str)->Vec<&'static str> {
        let mut general = Vec::new();
        if !self.organization_operating(owner) {return general;}
        if self.recognized_fiscal_owner(owner) {
            if self.administrative_market_book().is_some_and(|book|book.nodes.values().filter(|n|
                n.population.residents>0 && !n.population.district_residents.is_empty()
                && n.population.district_residents.keys().all(|&d|self.fiscal_district_owner(d)==Some(owner)))
                .take(2).count()==2) {
                general.extend(["census_tabulation","vital_registers"]);
            }
            if self.clock.current_date().year>=1914 && !self.technology_known_by(owner,"telephone_repeaters",self.clock.current_day())
                && self.repeater_districts(owner) {general.push("telephone_repeaters");}

        }
        if self.organization(owner).is_some_and(|o|o.is_merchant() && o.goods.iter().any(|g|
            matches!(g.as_str(),"steel"|"lumber"|"cotton_cloth"|"wool_cloth"|"machinery"|"railway_equipment"))) {
            general.push("metric_standards");
        }
        if self.research_line(owner).is_some_and(|(p,_)|
            p.inputs.get("steel").is_some_and(|n|*n>0) && p.outputs.values().any(|n|*n>0)) {
            general.push("metric_standards");
            if self.spare_site(owner) {
                general.push("statistical_process_control");
            }
        }
        if self.merchant_wire_site(owner){general.push("civil_telegraph");}
        if self.merchant_rail_site(owner){general.push("steam_railway");}
        if self.diesel_study_site(owner){general.push("diesel_electric_locomotives");}
        if self.received_rail_post(owner).is_some() {general.push("railway_post");}
        general
    }

    fn ranked_effects(&self,owner:&str,returns:Option<&BTreeMap<String,i128>>)->BTreeMap<&str,ResearchRank> {
        if self.political_organization(owner).is_some() {
            return self.government_routes(owner,None).into_iter()
                .map(|(key,(_,rank))|(key,ResearchRank::neutral(rank))).collect();
        }
        let general=self.general_research_subjects(owner);
        let mut effects: BTreeMap<_, _> = self.missing_research(owner, general).into_iter()
            .map(|id| (id, usize::MAX)).collect();
        // A paid local classroom competes ahead of generic subjects.
        for id in preliminary::TOPICS{
            let Some(row)=self.technologies().get(id) else{continue};
            if i64::from(row.available_from)<=self.clock.current_date().year
                && !self.technology_known_by(owner,id,self.clock.current_day()) && self.production_trial_quote(owner,id).is_some(){
                for missing in self.missing_research(owner,[id]){
                    effects.entry(missing).and_modify(|r|*r=(*r).min(2)).or_insert(2);
                }
            }
        }
        // Government crisis priorities and explicit orders remain external.
        for id in self.social_research_subjects(owner) {
            for missing in self.missing_research(owner, [id]) {
                effects.insert(missing, 1);
            }
        }
        if self.alloy_study_site(owner) {
            for id in self.missing_research(owner,["alloy_steel"]) {effects.insert(id,1);}
        }
        if self.freezing_site(owner) {
            for id in self.missing_research(owner,["quick_freezing"]) {effects.insert(id,1);}
        }
        if self.rubber_study_site(owner,self.clock.current_day()){
            for id in self.missing_research(owner,["synthetic_rubber"]){effects.insert(id,1);}
        }
        if self.refining_site(owner) {
            for id in self.missing_research(owner,["catalytic_refining"]) {effects.insert(id,1);}
        } else if self.refinery_practice(owner) {
            for id in self.missing_research(owner,["catalytic_refining"]) {
                if id!="catalytic_refining" {effects.insert(id,1);}
            }
        }
        if self.chassis_study_site(owner) {
            for id in self.missing_research(owner,["tracked_chassis"]) {effects.insert(id,1);}
        }
        if self.copying_site(owner) {
            for id in self.missing_research(owner,["copying_machine_tools"]) {effects.insert(id,1);}
        }
        if self.cutter_site(owner) {
            for id in self.missing_research(owner,["carbide_cutting_tools"]) {effects.insert(id,1);}
        }
        if self.grinder_site(owner) {
            for id in self.missing_research(owner,["precision_grinders"]) {effects.insert(id,1);}
        } else if self.grinder_customer_order(owner) {
            for id in self.missing_research(owner,["self_aligning_bearings"]) {effects.insert(id,1);}
        }
        if self.spare_site(owner) {
            for id in self.missing_research(owner,["acceptance_sampling"]) {effects.insert(id,1);}
        }
        if self.standard_site(owner) {
            for id in self.missing_research(owner,["interchangeable_parts_standards"]) {effects.insert(id,1);}
        }
        if self.grid_study_site(owner) {
            for id in self.missing_research(owner,["regional_power_grid"]) {effects.insert(id,1);}
        }
        if self.dispatch_study(owner) {
            for id in self.missing_research(owner,["interconnected_dispatch"]) {effects.insert(id,1);}
        }
        if self.truck_study_site(owner) || self.motor_supplier_site(owner) {
            for id in self.missing_research(owner,["motor_trucks"]) {effects.insert(id,1);}
        } else if self.lorry_in_use(owner) {
            for id in self.missing_research(owner,["motor_trucks"]) {
                if id!="motor_trucks" {effects.insert(id,1);}
            }
        }
        if self.cable_research_site(owner) {
            for id in self.missing_research(owner,["submarine_cable_network"]) {effects.insert(id,1);}
        }
        if self.cold_transfer_research_site(owner) {
            for id in self.missing_research(owner,["cold_storage_transshipment"]) {effects.insert(id,1);}
        }
        if self.intermodal_site(owner) {
            for id in self.missing_research(owner,["intermodal_bills"]) {effects.insert(id,1);}
        } else if self.recent_mixed_delivery(owner) {
            for id in self.missing_research(owner,["rail_dispatch"]){effects.insert(id,1);}
        }
        let mut effects: BTreeMap<_, _> = effects.into_iter()
            .map(|(id, distance)| (id, ResearchRank::neutral(distance))).collect();
        // One capital review per merchant, shared by all candidate subjects.
        // Assignment rebuilds the routes before charging for the selected study.
        if self.organization(owner).is_some_and(|o| o.is_merchant() && o.principal().is_some()) {
            if let Some(id) = self.new_factory_research_method(owner) {
                if let Ok(method) = crate::tech_pm::catalog().method(&id) {
                    let path = self.missing_research(owner, method.required_technologies());
                    rank_method_path(&mut effects, path, None);
                }
            }
        }
        if let Some((plant, current)) = self.research_line(owner) {
            let catalog = crate::tech_pm::catalog();
            // Copying the working line has its own capital review. Only a
            // knowledge gap warrants it, both at selection and before payment.
            if let Ok(installed) = catalog.method(current) {
                let path = self.missing_research(owner, installed.required_technologies());
                if !path.is_empty() && self.has_expansion_research_use(owner, plant) {
                    rank_method_path(&mut effects, path, None);
                }
            }
            for method in catalog.methods()
                .filter(|m| self.research_conversion(plant, current, m))
            {
                let path = self.missing_research(owner, method.required_technologies());
                rank_method_path(&mut effects, path, returns.and_then(|r| r.get(&method.id)).copied());
            }
        }
        effects
    }

    pub(super) fn autonomous_research_has_effect(&self, owner:&str, tech:&str)->bool {
        self.research_effects(owner).contains_key(tech)
    }

    pub(super) fn held_before_retirement(&self, owner:&str, id:&str, day:i64) -> bool {
        if !self.civic_retired(owner) {return self.technology_known_by(owner,id,day);}
        self.civic_retirement(owner).is_some_and(|r|day<=r.day)
            && (self.reading_mastered(owner,id,day) || self.civic_record_mastered(owner,id,day)
                || self.technology.research.get(owner).and_then(|s|s.completed.get(id)).is_some_and(|&end|end<=day))
    }

    pub(super) fn retained_prerequisites(&self, owner:&str, row:&Technology, day:i64)->bool {
        let empty=OwnerResearch::default();
        self.owner_prerequisites(owner,self.technology.research.get(owner).unwrap_or(&empty),row,day)
    }

    fn owner_prerequisites(&self, owner:&str, state:&OwnerResearch, row:&Technology, day:i64)->bool {
        row.prerequisites.iter().all(|id|self.technology.catalog.unlocked_on(owner,state,id)
            .is_some_and(|d|d<=day) || self.dated_holder_learning(owner,id,day))
    }
    fn can_study(&self,owner:&str,state:&OwnerResearch,id:&str,day:i64,year:i64)->bool {
        if state.shop_waiting_for(id) {return false;}
        if id=="paved_trunk_roads" && !self.road_study_site(owner,id,day) {return false;}
        if id=="prefabricated_housing" && !self.panel_study(owner,day,true){return false;}
        if id=="postwar_reconstruction" && !self.rebuilding_study(owner,day,true){return false;}
        if id=="electronic_computers" && !self.computer_study(owner,day,true){return false;}
        if id=="birth_statistics" && !self.birth_statistics_study(owner){return false;}
        if id=="reinforced_concrete_bridges" && !self.bridge_study_site(owner,day,true) {return false;}
        if id=="heavy_haul_rail" && (!self.rail_study_site(owner) || !self.rail_record(owner,day)) {return false;}
        if id=="diesel_electric_locomotives" && (!self.diesel_study_site(owner) || !self.diesel_record(owner,day)){return false}
        if id=="centralized_traffic_control" && (!self.control_site(owner) || !self.control_record(owner,day)) {return false;}
        if id=="intermodal_bills" && (!self.intermodal_site(owner) || !self.intermodal_record(owner,day)) {return false;}
        if id=="international_postal_agreements" && !self.postal_trial_record(owner,day,true){return false;}
        if id=="international_air_traffic_control" && !self.aviation_control_record(owner,day,true){return false;}
        if preliminary::TOPICS.contains(&id) && !self.prior_route(owner,id,day)
            && self.production_trial_quote(owner,id).is_none(){return false;}
        if id=="supercharged_engines" && (!self.yard_alloy_site(owner) || !self.yard_alloy_record(owner,day)){return false;}
        if id=="welded_hulls" && (!self.welding_site(owner) || !self.welding_record(owner,day)) {return false;}
        if id=="sectional_shipbuilding" && (!self.section_site(owner) || !self.section_record(owner,day)) {return false;}
        if id=="standardized_escort_ships" && !self.series_record(owner,day,true) {return false;}
        if id=="fast_battleships" && !self.fast_study_record(owner,day,true){return false;}
        if id=="aircraft_carriers" && !self.carrier_study(owner,day){return false;}
        if id=="carbide_cutting_tools" && (!self.cutter_site(owner) || !self.cutter_record(owner,day)) {return false;}
        if id=="copying_machine_tools" && (!self.copying_site(owner) || !self.copying_record(owner,day)) {return false;}
        if id=="interchangeable_parts_standards"
            && !(self.standard_site(owner) && self.standard_record(owner,day)
                || self.arsenal_parts_site(owner) && self.arsenal_parts_record(owner,day)) {return false;}
        if id=="regional_power_grid" && (!self.grid_study_site(owner) || !self.grid_record(owner,day)) {return false;}
        if id=="interconnected_dispatch" && (!self.dispatch_study(owner) || !self.dispatch_record(owner,day)) {return false;}
        if id=="motor_trucks" && !self.truck_study_site(owner) && !self.motor_supplier_site(owner)
            && !self.motor_study_site(owner) {return false;}
        if id=="motor_supply" && !self.motor_study_site(owner) {return false;}
        if id=="tracked_chassis" && !self.chassis_study_site(owner) {return false;}
        if id=="continuous_rolling" && self.political_organization(owner).is_some() && !self.army_plate_site(owner) {return false;}
        if id=="early_tanks" && !self.tank_study_site(owner) {return false;}
        if id=="heavy_tanks" && !self.heavy_tank_site(owner) {return false;}
        if id=="universal_tanks" && !self.universal_site(owner){return false;}
        if id=="armoured_vehicle_standards" && !self.armour_parts_site(owner){return false;}
        if matches!(id,"armoured_formations"|"mechanized_combined_arms") && !self.group_site(owner,id=="mechanized_combined_arms"){return false;}
        if id=="armoured_personnel_carriers" && !self.carrier_site(owner) {return false;}
        if matches!(id,"light_tanks"|"infantry_tanks") && !self.tank_design_site(owner) {return false;}
        if matches!(id,"medium_tanks"|"tank_destroyers"|"self_propelled_artillery")
            && (!self.tank_design_site(owner) || !self.medium_study_site(owner,id)) {return false;}
        if id=="armoured_recovery" && !self.recovery_study_site(owner) {return false;}
        if id=="armoured_cars" && !self.scout_study_site(owner) {return false;}
        if id=="motorized_artillery" && !self.tow_study_site(owner) {return false;}
        if id=="motorized_infantry" && !self.ride_study_site(owner) {return false;}
        if id=="anti_tank_guns" && !self.gun_study_site(owner) {return false;}
        if id=="rocket_artillery" && !self.rocket_study_site(owner) {return false;}
        if id=="mobile_fuel_depots" && !self.mobile_fuel_site(owner) {return false;}
        if id=="aerial_reconnaissance" && !self.air_watch_site(owner){return false;}
        if id=="air_ground_radio" && !self.support_study(owner){return false;}
        if id=="anti_aircraft_guns" && !self.flak_candidate(owner){return false;}
        if id=="fighter_aircraft" && !self.fighter_study(owner){return false;}
        if id=="tactical_bombers" && !self.bomber_study(owner){return false;}
        if id=="close_air_support" && !self.close_study(owner){return false;}
        if id=="formation_escort" && !self.escort_study(owner){return false;}
        if id=="maritime_anti_submarine_patrol" && !self.sea_air_study(owner){return false;}
        if id=="floatplane_reconnaissance" && !self.float_study(owner){return false;}
        if id=="carrier_aircrew_training" && !self.deck_training_site(owner){return false;}
        if id=="carrier_task_groups" && !self.naval_group_site(owner){return false;}
        if id=="echeloned_casualty_care" && !self.rear_site(owner){return false;}
        if id=="air_warning_radar" && !self.radar_study(owner){return false;}
        if id=="military_switchboards" && !self.board_study(owner){return false;}
        if id=="air_defence_network" && !self.net_study(owner){return false;}
        if id=="radar_directed_interception" && !self.vector_study(owner){return false;}
        if matches!(id,"aerial_survey_photography"|"aerial_photo_interpretation")
            && !self.photo_study_record(owner,day,id=="aerial_photo_interpretation",true){return false;}
        if id=="guerrilla_organization" && (!self.liaison_site(owner) || !self.radio_record(owner,id,day)){return false;}
        if matches!(id,"field_radio"|"vehicle_radio") && (self.radio_topic(owner)!=Some(id) || !self.radio_record(owner,id,day)){return false;}
        if id=="mechanized_engineers" && !self.engineer_study_site(owner) {return false;}
        if id=="regional_variety_trials" && !self.received_seed_pair(owner,day) {return false;}
        if id=="disease_resistant_crops" && !self.resistance_site(owner,day){return false;}
        self.technologies().get(id).is_some_and(|row|i64::from(row.available_from)<=year
            && self.technology.catalog.unlocked_on(owner,state,id).is_none()
            && !self.dated_holder_learning(owner,id,day) && self.owner_prerequisites(owner,state,row,day))
    }

    // A state and its opening government refer to one owner. Other registered
    // organizations (including political organizations founded during play) have their own records.
    fn research_owner(&self, id: &str) -> Option<&str> {
        self.organization_directory.governments.for_polity(id)
            .or_else(|| self.political_organization(id).map(|org| org.identity.id.as_str()))
            .or_else(|| self.organization(id).map(|org| org.id.as_str()))
    }

    pub(super) fn technology_known_by(&self, owner: &str, id: &str, day: i64) -> bool {
        let Some(key) = self.research_owner(owner) else { return false };
        let empty = OwnerResearch::default();
        let state = self.technology.research.get(key).unwrap_or(&empty);
        self.technology.catalog.unlocked_on(key, state, id).is_some_and(|when| when <= day) || self.dated_holder_learning(key,id,day)
    }

    /// Public infrastructure is not an organization's own administration training.
    #[cfg(test)]
    pub(super) fn shared_technology_count(&self, owner:&str, _government:Option<&str>, technologies:&[&str], day:i64)->usize {
        technologies.iter().filter(|id|self.technology_known_by(owner,id,day)).count()
    }

    pub(crate) fn technology_unlocked(&self, owner: &str, id: &str) -> Option<bool> {
        let owner = self.research_owner(owner)?;
        self.technologies().get(id)?;
        Some(self.technology_known_by(owner, id, self.clock.current_day()))
    }

    pub(crate) fn technology_modifier_basis_points(&self, owner: &str, _target: Modifier) -> Option<u64> {
        self.research_owner(owner).map(|_| 0)
    }

    fn legacy_booked_transport_bp(&self, owner: &str, day: i64) -> u64 {
        let Some(owner) = self.research_owner(owner) else { return 0; };
        let catalog = &self.technology.catalog;
        let opening = catalog.opening.get(owner).into_iter().flat_map(|seed| &seed.unlocked);
        let additions = self.technology.research.get(owner).into_iter().flat_map(|state| &state.completed)
            .filter_map(|(id, &completed)| (completed <= day).then_some(id));
        opening.chain(additions).filter_map(|id| {
            let i = LEGACY_BOOKED_TRANSPORT_BP.binary_search_by_key(&id.as_str(), |&(tech, _)| tech).ok()?;
            Some(LEGACY_BOOKED_TRANSPORT_BP[i].1)
        }).sum()
    }

    fn legacy_transport_departure_limits(&self, former: &BTreeMap<crate::administrative::AdminId, u64>) -> Vec<u64> {
        let bonuses: BTreeMap<_, _> = self.government_roster().map(|government| {
            let owner = government.identity.id.as_str();
            (owner, self.legacy_booked_transport_bp(owner, i64::MAX))
        }).collect();
        self.transport.departure_technology(|node| {
            let network = self.transport.network();
            let district_at = |place: &str| self.administrative_opening.station_district(network, place);
            let district = district_at(node).or_else(|| {
                if network.node(node)?.kind != crate::transport::NodeKind::Port { return None; }
                // A pier point can fall in water. Its documented handling link
                // identifies the city whose controller operates the terminal.
                self.transport.connections(node).find_map(|(place, mode, _)| {
                    (mode == crate::transport::TransportMode::PortTransfer && network.node(place)?.kind == crate::transport::NodeKind::City)
                        .then(|| district_at(place)).flatten()
                })
            });
            if let Some(id) = district {
                let current = self.administration().get(id).and_then(|row| row.controlling_government_org_id.as_deref())
                    .and_then(|owner| bonuses.get(owner)).copied().unwrap_or(0);
                return current.max(former.get(&id).copied().unwrap_or(0));
            }
            // For a carrier without a district-level station, use the registered
            // transport-market jurisdiction and its political successor.
            let unit = network.unit_at(node).or_else(|| self.sources.dated_place_jurisdiction(node));
            let Some(polity) = unit.and_then(|unit| self.sources.polities().get(unit)) else { return 0 };
            let governments = &self.organization_directory.governments;
            let Some(mut owner) = governments.for_polity(&polity.runtime_id()).or_else(||
                self.sources.authority(&polity.id).and_then(|(authority, _)| governments.for_polity(&authority.runtime_id()))
            ) else { return 0 };
            let mut peak = 0;
            while let Some(successor) = self.political_successor(owner) {
                peak = peak.max(bonuses.get(owner).copied().unwrap_or(0));
                owner = successor;
            }
            peak.max(bonuses.get(owner).copied().unwrap_or(0))
        })
    }

    pub(super) fn refresh_transport_technology(&mut self) {
        self.transport.set_freight_technology(Vec::new());
    }

    // Committed bookings can outlive a change of carrier. Recover the largest
    // allowance the prior controllers actually held before they lost the district.
    pub(super) fn booked_transport_technology<'a>(&self, battles: impl Iterator<Item = &'a crate::administrative::BattleControlChange>) -> Vec<u64> {
        let mut former = BTreeMap::<_, u64>::new();
        let mut record = |district, owner: &str, minute| {
            let bp = self.legacy_booked_transport_bp(owner, minute / MINUTES_PER_DAY);
            let peak = former.entry(district).or_default();
            *peak = (*peak).max(bp);
        };
        for event in self.territorial_events() {
            for change in &event.changes {
                if let Some(owner) = &change.previous_controller { record(change.admin_id, owner, event.minute); }
            }
        }
        for change in battles { record(change.admin_id, &change.previous_government_org_id, change.at.total_minutes); }
        self.legacy_transport_departure_limits(&former)
    }

    // Practice can precede a paid order, but it cannot supply further
    // observations for the same subject once that study has started.
    pub(super) fn research_committed_from(&self, owner: &str, id: &str) -> Option<i64> {
        let state = self.technology.research.get(owner)?;
        state.appropriations.get(id).map(|r| r.start_day)
            .or_else(|| state.active.as_ref().filter(|p| p.technology == id).map(|p| p.start_day))
            .or_else(|| state.completed.get(id).map(|end| state.workshop_starts.get(id).copied()
                .unwrap_or_else(|| end - i64::from(self.technologies()[id].research_days))))
    }

    // The original tyre offer, paid lorry and pressure shift load after research.
    pub(super) fn validate_rubber_payments(&self)->io::Result<()>{
        for (owner,state) in &self.technology.research{
            let Some(r)=state.appropriations.get("synthetic_rubber") else{continue};
            if r.trial.is_some(){continue;}
            if self.ledger.payment_minute(&r.payment).is_none_or(|m|!self.rubber_record(owner,m/MINUTES_PER_DAY)){
                return Err(invalid("合成胶研究缺实付高压班和重车积压原单"));
            }
        }
        Ok(())
    }
    pub(super) fn seed_study_payment_day(&self,owner:&str)->Option<i64> {
        let bill=self.technology.research.get(owner)?.appropriations.get("regional_variety_trials")?;
        Some(self.ledger.payment_minute(&bill.payment)?/MINUTES_PER_DAY)
    }
    // Original waybills are restored after research and transport.
    pub(super) fn validate_diesel_origins(&self)->io::Result<()>{
        for (owner,state) in &self.technology.research{
            let Some(r)=state.appropriations.get("diesel_electric_locomotives") else{continue};
            if self.ledger.payment_minute(&r.payment).is_none_or(|m|!self.diesel_record(owner,m/MINUTES_PER_DAY)){
                return Err(invalid("柴电研究缺少实付专班及供油报价"))
            }
        }
        Ok(())
    }
    pub(super) fn validate_handover_origins(&self)->io::Result<()>{
        for (owner,state) in &self.technology.research{
            let Some(r)=state.appropriations.get("intermodal_bills") else{continue};
            if self.ledger.payment_minute(&r.payment).is_none_or(|m|!self.intermodal_record(owner,m/MINUTES_PER_DAY)){
                return Err(invalid("联运研究缺原始交接与退费单"))
            }
        }
        Ok(())
    }

    pub(super) fn research_progress(&self, owner: &str) -> Option<ResearchProgress<'_>> {
        let state = self.technology.research.get(self.research_owner(owner)?)?;
        let project = state.active.as_ref()?;
        Some(ResearchProgress {
            technology: &project.technology, start_day: project.start_day,
            elapsed_days: state.joint().map_or_else(||(self.clock.current_day()-project.start_day
                -state.shop_idle_days(&project.technology)).max(0),
                |a|a.days.len() as i64),
            required_days: self.technologies()[&project.technology].research_days,
        })
    }

    pub(super) fn eligible_research<'a>(&'a self, owner: &'a str) -> impl Iterator<Item = (&'a str, &'a Technology, usize)> {
        self.ranked_research(owner,None).map(|(id, tech, rank)| (id, tech, rank.distance))
    }

    pub(super) fn ranked_research<'a>(&'a self, owner:&'a str, returns:Option<&BTreeMap<String,i128>>)
        -> impl Iterator<Item=(&'a str,&'a Technology,ResearchRank)> {
        let catalog = &self.technology.catalog;
        let state = self.technology.research.get(owner);
        let agenda = catalog.opening.get(owner);
        let day = self.clock.current_day();
        let year = self.clock.current_date().year;
        let effects=self.ranked_effects(owner,returns);
        catalog.technologies.iter().filter_map(move |(id, tech)| {
            let empty = OwnerResearch::default();
            let s = state.unwrap_or(&empty);
            let mut route = *effects.get(id.as_str())?;
            if s.active.is_some() || !self.can_study(owner, s, id, day, year) { return None; }
            let priority = agenda.and_then(|a| a.agenda.iter().position(|entry| entry == id)).unwrap_or(usize::MAX);
            route.distance = route.distance.min(priority);
            Some((id.as_str(), tech, route))
        })
    }

    /// Funded command for autonomous simulation callers. Player orders use switch_research.
    pub(super) fn start_research(&mut self, owner: &str, id: &str) -> io::Result<()> {
        self.assign_research(owner, id, false)
    }

    #[cfg(test)]
    pub(super) fn research_available(&self, owner: &str, id: &str) -> bool {
        let Some(owner) = self.research_owner(owner) else { return false };
        self.political_successor(owner).is_none() && self.technology.catalog.eligible(
            owner, self.technology.research.get(owner).unwrap_or(&OwnerResearch::default()), id,
            self.clock.current_day(), self.clock.current_date().year,
        )
    }

    /// Invalid replacements leave the active project intact. Unfinished days do not transfer.
    pub(super) fn switch_research(&mut self, owner: &str, id: &str) -> io::Result<()> {
        let owner = self.player_research_owner(owner)?.to_owned();
        if self.research_progress(&owner).is_some_and(|p| p.technology == id) { return Ok(()) }
        self.assign_research(&owner, id, true)?;
        self.cancel_patent_request(&owner);
        self.technology.research.entry(owner).or_default().autonomous_research_paused=false;
        Ok(())
    }

    pub(super) fn cancel_research(&mut self, owner: &str) -> io::Result<()> {
        let owner = self.player_research_owner(owner)?.to_owned();
        if let Some(a)=self.technology.research.get(&owner).and_then(OwnerResearch::joint).cloned() {
            self.end_partnership(&a,None,Some(&owner));
            return Ok(());
        }
        let state=self.technology.research.get_mut(&owner).ok_or_else(||invalid("no active research project"))?;
        let project=state.active.take().ok_or_else(||invalid("no active research project"))?;
        state.clear_automatic_shop(&project.technology);
        state.appropriations.remove(&project.technology);
        state.legacy_unreceipted.remove(&project.technology);
        state.pause_after_project=false;
        state.autonomous_research_paused=true;
        self.suspend_drawing_orders(&owner);
        Ok(())
    }

    fn player_research_owner(&self, owner: &str) -> io::Result<&str> {
        let owner = self.research_owner(owner).ok_or_else(|| invalid("unknown research owner"))?;
        if self.political_successor(owner).is_some() { return Err(invalid("research organization has merged")); }
        if self.organization(owner).and_then(|org| org.firm.as_deref())
            .is_some_and(|firm| self.enterprises.construction.removed(firm)) {
            return Err(invalid("research organization has closed"));
        }
        let authorized = if self.political_organization(owner).is_some() {
            self.player_commands_government(owner)
        } else {
            self.org_can_operate(owner, &self.player)
        };
        if !self.player_alive() || !authorized {
            return Err(invalid("research orders require the current government signatory or operating manager"));
        }
        Ok(owner)
    }

    fn research_funding(&self, owner: &str) -> io::Result<(String, String, i64)> {
        if let Some(approved)=self.autonomous_civic_research_funds(owner) { return Ok(approved); }
        let (account, unit, budget) = if self.political_organization(owner).is_some() {
            let account = self.ledger.default_account(owner)
                .ok_or_else(|| invalid("research treasury has no funded account"))?;
            // Current districts also cover governments founded during play. A government
            // without a district binding uses its registered opening economic jurisdiction.
            let area = self.ai_calendar.jurisdictions.values().find(|area| {
                area.districts.iter().any(|&id| self.administration().get(id)
                    .is_some_and(|row| row.controlling_government_org_id.as_deref() == Some(owner)))
            }).or_else(|| self.ai_calendar.jurisdictions.values()
                .find(|area| area.opening.iter().any(|id| id == owner)))
                .ok_or_else(|| invalid("research government has no economic jurisdiction"))?;
            (account.account_id.to_owned(), area.unit.as_str(), self.discretionary_cash(owner))
        } else {
            let org = self.organization(owner).ok_or_else(|| invalid("unknown research organization"))?;
            let account = org.firm.as_deref().and_then(|firm| self.ledger.default_account(firm))
                .filter(|account| org.account.as_deref() == Some(account.account_id))
                .ok_or_else(|| invalid("research organization has no operating account"))?;
            (account.account_id.to_owned(), org.unit.as_str(), account.available)
        };
        let market = self.macro_economy.markets().get(unit)
            .ok_or_else(|| invalid("research funding market is unavailable"))?;
        Ok((account, market.id.clone(), budget))
    }

    #[cfg(test)]
    pub(super) fn fund_research_fixture(&mut self, owner: &str, amount: i64) {
        let owner = self.research_owner(owner).unwrap().to_owned();
        let (account, _, _) = self.research_funding(&owner).unwrap();
        let sponsor = if self.political_organization(&owner).is_some() {
            let id = format!("research_sponsor_{}", owner.trim_start_matches("organization:"));
            let account = format!("account:{id}");
            self.ledger.open_firm(&format!("firm:{id}"), &account, amount).unwrap();
            account
        } else {
            "account:opening_paris_workshop".into()
        };
        self.ledger.transfer(&format!("research-fixture:{owner}"), &sponsor,
            &account, amount, self.clock.snapshot().total_minutes, "service_fee", &owner).unwrap();
    }

    fn assign_research(&mut self, owner: &str, id: &str, replace: bool) -> io::Result<()> {
        let key=self.research_owner(owner).ok_or_else(||invalid("unknown research owner"))?;
        if !self.autonomous_research_has_effect(key,id) {return Err(invalid("technology unavailable"));}
        self.pay_selected_study(owner,id,replace)
    }

    fn pay_selected_study(&mut self, owner: &str, id: &str, replace: bool) -> io::Result<()> {
        let owner = self.research_owner(owner).ok_or_else(|| invalid("unknown research owner"))?;
        if self.political_successor(owner).is_some() { return Err(invalid("research organization has merged")); }
        let empty = OwnerResearch::default();
        let state = self.technology.research.get(owner).unwrap_or(&empty);
        if !self.research_slot_available(owner, replace) {
            return Err(invalid("组织执行名额已满，无法启动研究"));
        }
        if state.joint().is_some() || (!replace && (state.active.is_some() || state.autonomous_research_paused)) || !self.can_study(
            owner, state, id, self.clock.current_day(), self.clock.current_date().year,
        ) {
            return Err(invalid("research slot occupied or technology unavailable"));
        }
        let owner = owner.to_owned();
        let (account, market, budget) = self.research_funding(&owner)?;
        // Simulation appropriation: one centime per project-day. Existing reservations,
        // near-term debt and military spending are not available research funding.
        let fee = i64::from(self.technologies()[id].research_days);
        let trial=self.production_trial_quote(&owner,id);
        if fee+trial.as_ref().map_or(0,|t|t.total()) > budget { return Err(invalid("insufficient available research budget")); }
        let minute = self.clock.snapshot().total_minutes;
        let mut prefix = format!("research:{owner}:{id}:{minute}");
        if id=="military_switchboards"{prefix.push_str(":board");}
        if trial.is_some(){prefix.push_str(":trial");}
        let mut attempt = 0_u64;
        let mut payment = format!("{prefix}:{attempt}");
        // Cancel/restart and A -> B -> A in one minute are new paid attempts, never
        // an idempotent replay of a previous project's receipt. Ledger history survives saves.
        while self.ledger.payment_minute(&payment).is_some() {
            attempt = attempt.checked_add(1).ok_or_else(|| invalid("research payment sequence exhausted"))?;
            payment = format!("{prefix}:{attempt}");
        }
        if let Some(t)=&trial{
            self.pay_trial(t,id,&payment,&account,&market,minute,fee)?;
        }else{
            self.ledger.ensure_market_seller(&market)?;
            self.ledger.transfer(&payment, &account, &format!("account:market_receipts:{market}"),
                fee, minute, "research", id)?;
        }
        if id=="electronic_computers"{self.pin_computer_study(&owner);}
        if id=="birth_statistics"{self.pin_birth_study(&owner);}
        self.withdraw_proposals(&owner);
        let project = Project { technology: id.to_owned(), start_day: next_full_day(self.clock),
            workshop_required: self.open_shop_project(&owner,id) };
        let state=self.technology.research.entry(owner).or_default();
        if let Some(old)=state.active.take(){
            state.clear_automatic_shop(&old.technology);
            state.appropriations.remove(&old.technology);state.legacy_unreceipted.remove(&old.technology);
        }
        state.appropriations.insert(id.into(),Appropriation{payment,payer:account,market,start_day:project.start_day,joint:None,trial});
        state.pause_after_project=false;
        state.active=Some(project);
        Ok(())
    }

    pub(super) fn settle_research_day(&mut self, boundary: GameClock) {
        let day = boundary.current_day();
        self.close_partnerships(day);
        let retired: BTreeSet<_> = self.technology.research.keys()
            .filter(|owner| self.political_successor(owner).is_some()).cloned().collect();
        let retired_civic:BTreeSet<_>=self.technology.research.keys()
            .filter(|owner|self.civic_retirement(owner).is_some()).cloned().collect();
        let catalog = &self.technology.catalog;
        for (owner, state) in &mut self.technology.research {
            if state.joint().is_some() {continue;}
            if retired_civic.contains(owner) {
                state.pause_after_project=false;
                if let Some(project)=state.active.take(){state.retired_project=Some(project);}
                continue;
            }
            if retired.contains(owner) {
                state.pause_after_project=false;
                if let Some(old)=state.active.take(){state.appropriations.remove(&old.technology);state.legacy_unreceipted.remove(&old.technology);}
                continue;
            }
            if let Some(project) = &state.active {
                // Workshop shifts are verified later in this same close.
                if project.workshop_required {continue;}
                let duration = i64::from(catalog.technologies[&project.technology].research_days);
                if day - project.start_day < duration {
                    let verified=if state.legacy_unreceipted.contains(&project.technology){
                        self.technology_v2.workshop_verified(owner,&project.technology,day)
                    }else{self.technology_v2.earned_workshop_on(owner,&project.technology,day)};
                    if day<=project.start_day || !verified { continue; }
                    state.workshop_starts.insert(project.technology.clone(),project.start_day);
                }
                state.finish_project(day);
            }
        }
    }

    // The drive project also has a narrowly scoped use in furnace control.
    // Only a paid continuous mill can sponsor that cross-recipe dependency.
    fn rolling_study_plant(&self,owner:&str,id:&str)->Option<&crate::formal_enterprise::IndustrialPlant> {
        if !matches!(id,"automatic_regulators"|"individual_electric_drives") {return None;}
        self.funded_site_base(self.organization(owner)?.firm.as_deref()?)
            .filter(|p|p.recipe=="steelworks" && p.organization()==owner)
    }

    pub(super) fn alloy_study_paid(&self,owner:&str)->bool {
        self.technology.research.get(owner).is_some_and(|s|s.appropriations.contains_key("alloy_steel"))
    }

    fn retained_rolling_wages(&self)->impl Iterator<Item=String>+'_ {
        self.technology.research.iter().flat_map(move |(owner,state)|{
            state.appropriations.iter().filter_map(move |(id,r)|{
                let plant=self.rolling_study_plant(owner,id)?;
                let day=self.ledger.payment_minute(&r.payment)?/MINUTES_PER_DAY;
                Some([day-1,day].map(|d|format!("private-wage:{}:{}",plant.site(),d*MINUTES_PER_DAY)))
            }).flatten()
        })
    }
    // Keep the exact posted receipt while the study or its earned result exists.
    // A cancelled project remains paid but no longer confers an active claim.
    pub(super) fn retained_research_payments(&self)->impl Iterator<Item=String> + '_ {
        self.technology.research.values().flat_map(|s|s.appropriations.values().map(|r|r.payment.clone()))
            .chain(self.institute_receipts())
            .chain(self.trial_receipts())
            .chain(self.field_project_receipts())
            .chain(self.alloy_receipts())
            .chain(self.flight_receipts())
            .chain(self.watch_receipts())
            .chain(self.refining_receipts())
            .chain(self.freezing_receipts())
            .chain(self.rail_receipts())
            .chain(self.panel_receipts())
            .chain(self.rebuilding_receipts())
            .chain(self.paid_works_receipts())
            .chain(self.statistics_receipts())
            .chain(self.truck_receipts())
            .chain(self.spare_receipts())
            .chain(self.grid_receipts())
            .chain(self.motor_receipts())
            .chain(self.retained_rolling_wages())
    }

    pub(in crate::formal_bootstrap) fn paid_workshop_priority(&self,owner:&str,id:&str,closing:Option<u32>)->Option<i64> {
        let state=self.technology.research.get(owner)?;
        let project=state.active.as_ref()?;
        if !project.workshop_required || project.technology!=id || closing.is_some_and(|day|project.start_day>=i64::from(day)) {return None;}
        let r=state.appropriations.get(id)?;
        if self.ledger.disputed(&r.payment) || !self.verify_appropriation(owner,id,r,project.start_day) {return None;}
        self.ledger.payment_minute(&r.payment)
    }
    fn verify_appropriation(&self,owner:&str,id:&str,r:&Appropriation,start:i64)->bool {
        let Some(row)=self.technologies().get(id) else {return false};
        let Some(minute)=self.ledger.payment_minute(&r.payment) else {return false;};
        if let Some(a)=&r.joint {return r.trial.is_none() && self.verify_joint_leg(owner,id,r,start,a);}
        if r.trial.is_some() && !self.validate_trial(owner,id,r,minute){return false;}
        let prefix=format!("research:{owner}:{id}:{minute}:");
        let payer_owner=self.ledger.registered_account_owner(&r.payer);
        minute>=0 && minute<=self.clock.snapshot().total_minutes && r.start_day==start
            && (start==minute/MINUTES_PER_DAY+i64::from(minute%MINUTES_PER_DAY!=0) ||
                minute%MINUTES_PER_DAY==0 && start==minute/MINUTES_PER_DAY+1)
            && r.payment.strip_prefix(&prefix).is_some_and(|a|{
                let suffix=if r.trial.is_some(){a.strip_prefix("trial:").unwrap_or("")}
                    else if id=="military_switchboards"{a.strip_prefix("board:").unwrap_or(a)}else{a};
                suffix.parse::<u64>().is_ok_and(|n|n.to_string()==suffix)
            })
            && (payer_owner==Some(owner) || payer_owner.is_some() && payer_owner==self.organization(owner).and_then(|o|o.firm.as_deref()))
            && self.ledger.has_payment(&r.payment,&r.payer,&format!("account:market_receipts:{}",r.market),
                i64::from(row.research_days),"research",id)
    }

    // The switchboard site is restored with the telephone office. Old
    // numeric receipts predate this commissioning route.
    pub(in crate::formal_bootstrap) fn validate_board_studies(&self)->io::Result<()>{
        for (owner,state) in &self.technology.research {
            let Some(r)=state.appropriations.get("military_switchboards") else{continue;};
            if let Some(m)=self.ledger.payment_minute(&r.payment){
                if r.payment.starts_with(&format!("research:{owner}:military_switchboards:{m}:board:"))
                    && !self.board_record(owner,m/MINUTES_PER_DAY){return Err(invalid("军用交换台研究缺原同站回线和改装记录"));}
            }
        }
        Ok(())
    }
    // The civil works ledger is restored after the research book.
    pub(in crate::formal_bootstrap) fn validate_road_studies(&self)->io::Result<()> {
        for (owner,state) in &self.technology.research {
            if let Some(r)=state.appropriations.get("reinforced_concrete_bridges") {
                if self.ledger.payment_minute(&r.payment).is_none_or(|minute|!self.bridge_study_site(owner,minute/MINUTES_PER_DAY,false)) {
                    return Err(invalid("跨河研究缺付款日前本国实付勘测"));
                }
            }
            if let Some(r)=state.appropriations.get("paved_trunk_roads") {
                if self.ledger.payment_minute(&r.payment).is_none_or(|minute|!self.paving_record(owner,minute/MINUTES_PER_DAY)) {
                    return Err(invalid("铺装研究缺付款日前本国干线衔接验收"));
                }
            }
        }
        Ok(())
    }

    // The naval order book is restored after the research book.
    pub(in crate::formal_bootstrap) fn validate_welding_studies(&self)->io::Result<()> {
        for (owner,state) in &self.technology.research {
            if let Some(r)=state.appropriations.get("fast_battleships"){
                if self.ledger.payment_minute(&r.payment).is_none_or(|m|!self.fast_study_record(owner,m/MINUTES_PER_DAY,false)){
                    return Err(invalid("快速主力舰研究缺本国无畏舰先前实航记录"));
                }
            }
            if let Some(r)=state.appropriations.get("standardized_escort_ships") {
                if self.ledger.payment_minute(&r.payment).is_none_or(|m|!self.series_record(owner,m/MINUTES_PER_DAY,false)) {
                    return Err(invalid("批量护航舰研究缺付款日前本国分段舰护航记录"));
                }
            }
            if let Some(r)=state.appropriations.get("sectional_shipbuilding") {
                if self.ledger.payment_minute(&r.payment).is_none_or(|minute|!self.section_record(owner,minute/MINUTES_PER_DAY)) {
                    return Err(invalid("分段研究缺少付款日前两厂验收船段"));
                }
            }
            if let Some(r)=state.appropriations.get("welded_hulls") {
                if self.ledger.payment_minute(&r.payment).is_none_or(|minute|!self.welding_record(owner,minute/MINUTES_PER_DAY)) {
                    return Err(invalid("焊接研究缺少付款日前本国实收驱逐舰"));
                }
            }
        }
        Ok(())
    }

    pub(super) fn restore_research(&mut self, mut saved: ResearchBook) -> io::Result<()> {
        let catalog = &self.technology.catalog;
        let day = self.clock.current_day();
        self.validate_institutes(&saved)?;
        for (owner, state) in &mut saved {
            let retirement=self.civic_retirement(owner).map(|r|r.day);
            let historical=retirement.is_some();
            if self.research_owner(owner) != Some(owner.as_str()) && retirement.is_none(){
                return Err(invalid("invalid saved research owner"));
            }
            if historical {
                let key=crate::formal_bootstrap::market_party::OrgId::new(owner)?;
                let account=crate::formal_ledger::Ledger::org_fund_account_id(&key);
                if self.ledger.registered_account_owner(&account)!=Some(owner.as_str()) ||
                    !state.legacy_unreceipted.is_empty() || state.active.is_some() && state.retired_project.is_some() {
                    return Err(invalid("invalid retired research fund or order"));
                }
            } else if state.retired_project.is_some(){return Err(invalid("live owner has retired research"));}

            if state.pause_after_project && state.active.is_none() {return Err(invalid("missing project for completion order"));}
            if state.autonomous_research_paused && state.active.is_some(){return Err(invalid("paused research contains active order"));}
            let founded = self.political_organization(owner).map_or(0, |org| org.founded_minute);
            let first_day = (founded + MINUTES_PER_DAY - 1) / MINUTES_PER_DAY;
            if state.workshop_starts.len()>2 || state.workshop_starts.keys().any(|id|!state.completed.contains_key(id)){
                return Err(invalid("invalid workshop research archive"));
            }
            self.validate_shop_wait(owner,state,day)?;
            if self.technology.dated_enterprise_opening && !state.legacy_unreceipted.is_empty()
                || state.legacy_unreceipted.iter().any(|id|state.appropriations.contains_key(id))
                || state.appropriations.keys().chain(state.legacy_unreceipted.iter()).any(|id|!state.completed.contains_key(id) && !state.shop_waiting_for(id) &&
                state.active.as_ref().or(state.retired_project.as_ref()).is_none_or(|a|a.technology!=*id)){return Err(invalid("orphan research payment"));}
            // None of the new projects existed on the legacy wire.
            // Losses or demobilization after acceptance do not invalidate a paid study.
            if state.completed.keys().chain(state.active.iter().chain(&state.retired_project).map(|p| &p.technology))
                .any(|id| {
                    let invalid_owner = if state.appropriations.get(id).is_some_and(|r|r.trial.is_some()){
                        !preliminary::TOPICS.contains(&id.as_str())
                    } else if id=="disease_resistant_crops" {
                        self.political_organization(owner).is_none()
                            || state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                                .is_none_or(|m|!self.resistance_record(owner,m/MINUTES_PER_DAY))
                    } else if id=="regional_variety_trials" {
                        let b=&self.technology_v2.varieties;
                        self.political_organization(owner).is_none()
                            || state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                                .is_none_or(|minute|![b.lots.get(owner),b.originals.get(owner)].into_iter()
                                    .flatten().any(|l|l.arrived(minute/MINUTES_PER_DAY)))
                    } else if matches!(id.as_str(),"armoured_formations"|"mechanized_combined_arms") {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.group_record(owner,minute/MINUTES_PER_DAY,id=="mechanized_combined_arms"))
                    } else if id=="aerial_photo_interpretation" || id=="aerial_survey_photography" && state.appropriations.contains_key(id) {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.photo_study_record(owner,m/MINUTES_PER_DAY,id=="aerial_photo_interpretation",false))
                    } else if id=="air_ground_radio" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.support_record(owner,m/MINUTES_PER_DAY))
                    } else if id=="radar_directed_interception" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.vector_record(owner,m/MINUTES_PER_DAY))
                    } else if id=="air_defence_network" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.net_record(owner,m/MINUTES_PER_DAY))
                    } else if id=="air_warning_radar" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.completed_air_school(owner,m/MINUTES_PER_DAY)
                                || !self.radio_record(owner,id,m/MINUTES_PER_DAY))
                    } else if matches!(id.as_str(),"close_air_support"|"formation_escort") {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment)).is_none_or(|m|if id=="close_air_support"{
                                !self.close_record(owner,m/MINUTES_PER_DAY)
                            }else{!self.escort_record(owner,m/MINUTES_PER_DAY)})
                    } else if id=="echeloned_casualty_care" {
                        self.political_organization(owner).is_none() || !state.appropriations.contains_key(id)
                    } else if id=="carrier_task_groups" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.naval_group_record(owner,m/MINUTES_PER_DAY))
                    } else if id=="carrier_aircrew_training" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.deck_training_record(owner,m/MINUTES_PER_DAY))
                    } else if matches!(id.as_str(),"aerial_reconnaissance"|"anti_aircraft_guns"|"fighter_aircraft"|"tactical_bombers"|"maritime_anti_submarine_patrol"|"floatplane_reconnaissance"|"aircraft_carriers") {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.completed_air_school(owner,m/MINUTES_PER_DAY))
                    } else if matches!(id.as_str(),"field_radio"|"vehicle_radio"|"guerrilla_organization") {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.radio_record(owner,id,minute/MINUTES_PER_DAY))
                    } else if matches!(id.as_str(),"armoured_vehicle_standards"|"universal_tanks"|"heavy_tanks"|"medium_tanks"|"tank_destroyers"|"self_propelled_artillery") {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment)).is_none_or(|minute|
                                !self.chassis_study_record(owner,minute/MINUTES_PER_DAY)
                                || id=="heavy_tanks" && !self.heavy_tank_record(owner,minute/MINUTES_PER_DAY)
                                || id=="universal_tanks" && !self.universal_record(owner,minute/MINUTES_PER_DAY)
                                || id=="armoured_vehicle_standards" && !self.armour_parts_record(owner,minute/MINUTES_PER_DAY)
                                || !self.army_plate_record(owner,minute/MINUTES_PER_DAY))
                    } else if matches!(id.as_str(),"tracked_chassis"|"early_tanks"|"light_tanks"|"infantry_tanks"|"armoured_personnel_carriers") {
                        id!="tracked_chassis" && self.political_organization(owner).is_none() ||
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.chassis_study_record(owner,minute/MINUTES_PER_DAY))
                    } else if foundation::service_trial(id) || matches!(id.as_str(), "cost_of_living_surveys" | "housing_surveys" | "economic_planning" | "university_research_institutes" | "public_higher_education" | "effective_demand")
                        || foundation::FIELD_TRIALS.iter().any(|&(k, _)| k == id.as_str()) {
                        self.political_organization(owner).is_none()
                    } else if id=="wartime_press_censorship" || matches!(id.as_str(),"news_agencies"|"delegate_mandates"|"proportional_representation"|"coalition_government") && self.political_organization(owner).is_some() {
                        self.political_organization(owner).is_none() || state.appropriations.get(id).is_none_or(|r|
                            self.ledger.registered_account_owner(&r.payer)!=Some(owner.as_str()))
                    } else if social::member_trial(id) {
                        !historical && self.organization(owner).is_none_or(|o| !o.kind.accepts_members()
                            || matches!(id.as_str(),"workers_evening_schools"|"adult_literacy"|"integrated_social_insurance") &&
                                o.kind!=crate::formal_bootstrap::organization_registration::OrganizationKind::LaborUnion)
                            || state.appropriations.get(id).is_none_or(|r| self.organization_fund(owner)
                                .is_none_or(|fund| fund.account_id != r.payer))
                    } else if id=="birth_statistics" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.birth_study_record(owner,m/MINUTES_PER_DAY))
                    } else if id=="electronic_computers" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.computer_study(owner,m/MINUTES_PER_DAY,false))
                    } else if id=="postwar_reconstruction" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|m|!self.rebuilding_study(owner,m/MINUTES_PER_DAY,false))
                    } else if id=="prefabricated_housing" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.panel_study(owner,minute/MINUTES_PER_DAY,false))
                    } else if matches!(id.as_str(),"paved_trunk_roads"|"reinforced_concrete_bridges") {
                        self.political_organization(owner).is_none() || !state.appropriations.contains_key(id)
                    } else if id=="centralized_traffic_control" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.control_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="heavy_haul_rail" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.rail_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="diesel_electric_locomotives" {
                        self.organization(owner).is_none_or(|o|!o.is_merchant()) || !state.appropriations.contains_key(id)
                    } else if matches!(id.as_str(),"long_distance_telephony"|"teleprinters"|"radio_broadcasting"|"national_broadcast_network"|"public_broadcasting_charters"|"mother_tongue_education"|"cultural_censorship") {
                        // Circuit wage records load with the telegraph snapshot, after this book.
                        self.political_organization(owner).is_none() || !state.appropriations.contains_key(id)
                    } else if id=="international_air_traffic_control" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.aviation_control_record(owner,minute/MINUTES_PER_DAY,false))
                    } else if id=="international_postal_agreements" {
                        self.political_organization(owner).is_none() || state.appropriations.get(id)
                            .and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.postal_trial_record(owner,minute/MINUTES_PER_DAY,false))
                    } else if id=="intermodal_bills" {
                        !state.appropriations.contains_key(id)
                    } else if foundation::CARRIAGE_TRIALS.iter().any(|&(k,_)|k==id.as_str()) {
                        self.organization(owner).is_none_or(|o|!o.is_merchant())
                    } else if id=="carbide_cutting_tools" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.cutter_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="copying_machine_tools" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.copying_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="precision_grinders" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.grinder_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="acceptance_sampling" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.spare_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="interchangeable_parts_standards" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.standard_record(owner,minute/MINUTES_PER_DAY)
                                && !self.arsenal_parts_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="regional_power_grid" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.grid_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="interconnected_dispatch" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.dispatch_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="motor_trucks" {
                        self.political_organization(owner).is_none() && self.organization(owner).and_then(|o|o.firm.as_deref())
                            .and_then(|f|self.funded_site_base(f))
                            .is_none_or(|p|p.organization()!=*owner || p.recipe!="machine_works")
                    } else if id=="quick_freezing" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.freezing_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="synthetic_rubber" {
                        !state.appropriations.contains_key(id)
                    } else if id=="catalytic_refining" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.refining_record(owner,minute/MINUTES_PER_DAY))
                    } else if matches!(id.as_str(),"welded_hulls"|"sectional_shipbuilding") {
                        self.political_organization(owner).is_none() || !state.appropriations.contains_key(id)
                    } else if id=="supercharged_engines" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.yard_alloy_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="alloy_steel" {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.alloy_study_record(owner,minute/MINUTES_PER_DAY)
                                && !self.armory_alloy_record(owner,minute/MINUTES_PER_DAY)
                                && !self.yard_alloy_record(owner,minute/MINUTES_PER_DAY))
                    } else if id=="trade_protection" {
                        self.organization(owner).and_then(|o|o.firm.as_deref())
                            .and_then(|firm|self.funded_site_base(firm)).is_none_or(|p|p.organization()!=*owner)
                    } else if social::trial(id) {
                        self.political_organization(owner).is_none() &&
                            self.organization(owner).is_none_or(|o| o.firm.is_none() || o.account.is_none())
                    } else if id=="continuous_rolling" && self.political_organization(owner).is_some() {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|!self.army_plate_record(owner,minute/MINUTES_PER_DAY))
                    } else if let Some(plant)=self.rolling_study_plant(owner,id) {
                        state.appropriations.get(id).and_then(|r|self.ledger.payment_minute(&r.payment))
                            .is_none_or(|minute|{
                                let close=minute/MINUTES_PER_DAY;
                                crate::calendar::date_at_day(close).0<1936
                                    || !self.paid_rolling_pair(plant,close,false)
                                    || !(catalog.unlocked_on(owner,state,"continuous_rolling")
                                        .is_some_and(|d|d<=close-2)
                                        || self.dated_holder_learning(owner,"continuous_rolling",close-2))
                            })
                    } else if let Some(t) = crate::tech_pm::expansion::trial(id) {
                        self.organization(owner).and_then(|o| o.firm.as_deref())
                            .and_then(|firm| self.funded_site_base(firm))
                            .is_none_or(|p| p.organization() != *owner
                                || crate::tech_pm::catalog().method(t.method).map_or(true, |m| m.recipe != p.recipe))
                    } else { return false };
                    invalid_owner || !state.appropriations.contains_key(id)
                })
            {
                return Err(invalid("invalid trial payer or legacy exemption"));
            }
            let paid=|id:&str,start:i64|match state.appropriations.get(id){
                Some(r)=>self.verify_appropriation(owner,id,r,start) &&
                    retirement.is_none_or(|last| self.ledger.payment_minute(&r.payment)
                        .is_some_and(|minute| minute/MINUTES_PER_DAY<=last)),
                None=>state.legacy_unreceipted.contains(id), // pre-receipt legacy history is unknown
            };
            // A paid local shop cannot discard its shift requirement on reload.
            // Automatic contracts and joint teaching schedules were checked above.
            let needs_shop=|id:&str| !state.scheduled_shop(id)
                && state.appropriations.get(id).is_some_and(|r|r.joint.is_none())
                && self.shop_process_matches(owner,id);
            let mut intervals = Vec::new();
            for (id, &end) in &state.completed {
                let row = catalog.technologies.get(id).ok_or_else(|| invalid("unknown completed technology"))?;
                if !(0..=retirement.unwrap_or(day)).contains(&end) || catalog.opening.get(owner).is_some_and(|seed| seed.unlocked.contains(id)) {
                    return Err(invalid("invalid saved technology unlock"));
                }
                let start = if let Some(&start)=state.workshop_starts.get(id) {
                    if !(0..end).contains(&start)
                        || !(if state.legacy_unreceipted.contains(id) {self.technology_v2.workshop_verified(owner,id,end)}
                            else {self.technology_v2.earned_workshop_on(owner,id,end)}){
                        return Err(invalid("invalid industrial research proof"));
                    }
                    start
                } else if needs_shop(id) {
                    return Err(invalid("missing industrial research proof"));
                } else if let Some(a)=state.appropriations.get(id).filter(|r|r.joint.is_some()) {a.start_day} else { end - i64::from(row.research_days) };
                if !paid(id,start){return Err(invalid("invalid completed research payment"));}
                if !state.scheduled_shop(id) {intervals.push((start, end, row));}
            }
            if let Some(project) = state.active.as_ref().or(state.retired_project.as_ref()) {
                let id = &project.technology;
                let row = catalog.technologies.get(id).ok_or_else(|| invalid("unknown research project"))?;
                if project.start_day > next_full_day(self.clock) || retirement.is_some_and(|last|project.start_day>last+1)
                    || project.workshop_required && !self.shop_process_matches(owner,id)
                    || !project.workshop_required && needs_shop(id)
                    || !project.workshop_required && state.joint().is_none() && if let Some(last)=retirement {last.saturating_sub(project.start_day)>i64::from(row.research_days)}
                        else {day.saturating_sub(project.start_day)>=i64::from(row.research_days)}
                    || catalog.unlocked_on(owner, state, id).is_some() {
                    return Err(invalid("invalid saved research progress"));
                }
                if !paid(id,project.start_day){return Err(invalid("invalid active research payment"));}
                if !state.scheduled_shop(id) {
                    intervals.push((project.start_day, project.start_day + i64::from(row.research_days), row));
                }
            }
            state.append_shop_intervals(&mut intervals,catalog,day);
            intervals.sort_unstable_by_key(|&(start, _, _)| start);
            let mut free_day = first_day;
            for (start, end, row) in intervals {
                if start < free_day || !self.owner_prerequisites(owner, state, row, start) {
                    return Err(invalid("overlapping research or missing prior technology"));
                }
                let mut at_start = GameClock::default();
                at_start.advance_minutes(start * MINUTES_PER_DAY)?;
                if i64::from(row.available_from) > at_start.current_date().year {
                    return Err(invalid("technology researched before availability"));
                }
                free_day = end;
            }
            if historical { state.pause_after_project=false; if let Some(project)=state.active.take(){state.retired_project=Some(project);} }
        }
        // Older slots have no research records. Keep opening knowledge and start
        // subsequent projects on the regular funded review schedule.
        self.technology.partnerships=saved.iter().filter_map(|(owner,s)|
            s.joint().filter(|a|a.parties()[0]==owner.as_str()).map(|_|owner.clone())).collect();
        self.technology.research.extend(saved);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{organization_registration::OrganizationKind, WorldBootstrap};
    use crate::formal_save::{read_native_slot, write_native_slot};

    #[test]
    fn tech_production_paid_conversion_and_local_materials() -> io::Result<()> {
        use crate::tech_pm::{catalog, DailyAccount, FacilityPmState, LocalTerms, OldMethodClose, RetrofitResources};
        use crate::formal_enterprise::{IndustrialPlant, Line};
        let mut w = WorldBootstrap::load()?.create("german_empire")?;
        let reference = w.enterprise_opening.industry["firm:fried_krupp"].clone();
        let center = w.credit_center(&reference)?;
        let c = catalog();
        let contractor = "account:trial_builder";
        w.ledger.open_firm("firm:trial_builder", contractor, 0)?;
        for (index, t) in crate::tech_pm::expansion::TRIALS.iter().enumerate() {
            let full = c.method(t.method)?;
            let base = c.method(t.base)?;
            match t.subject {
                "automatic_regulators" => {
                    assert_eq!(full.outputs_milli["steel"]-base.outputs_milli["steel"],50);
                    assert_eq!(base.losses_milli["steel"]-full.losses_milli["steel"],50);
                    assert!(full.inputs_milli["electricity_service"]>base.inputs_milli["electricity_service"]);
                }
                "continuous_rolling" => {
                    assert_eq!(full.outputs_milli["steel"] - base.outputs_milli["steel"], 100);
                    assert_eq!(base.losses_milli["steel"] - full.losses_milli["steel"], 100);
                }
                "synthetic_fibres" => {
                    assert_eq!(full.outputs_milli, base.outputs_milli);
                    assert_eq!(base.inputs_milli["raw_cotton"] - full.inputs_milli["raw_cotton"],
                        full.inputs_milli["industrial_chemicals"]);
                }
                _ => {
                    assert_eq!(full.outputs_milli, base.outputs_milli);
                    assert!(full.daily_hours() < base.daily_hours());
                }
            }
            assert_eq!(w.technologies()[t.subject].research_days, w.technologies()[t.analogue].research_days);
            assert!(!w.autonomous_research_has_effect(&reference.organization(), t.subject));
            assert!(!full.unlocked(w.clock, |id| id != t.subject));
            if t.year > 1900 {
                assert!(!full.unlocked(w.clock, |_| true));
                let target = crate::calendar::year_start_day(i64::from(t.year)) - crate::calendar::year_start_day(1900);
                w.clock.advance_minutes((target - w.clock.current_day()) * MINUTES_PER_DAY)?;
            }
            let base = IndustrialPlant::workshop_plant(9001 + index as u64, "实作车间", &reference.polity,
                &reference.district, reference.district_id, &reference.labor_pool, &full.recipe)?;
            let site = base.site();
            let payer = base.account();
            w.ledger.open_firm(&base.firm(), &payer, 100_000)?;
            let options = c.site_options(&base.recipe, 1, base.batch_scale());
            let bill = options.method(t.method)?;
            let mut state = FacilityPmState::from_legacy(c, &site, &base.recipe)?;
            let terms = LocalTerms { unit_centimes: &|_| Some(1000), hourly_wage_milli: &|_,_| Some(1),
                available_electricity_milli: 1000 };
            let steps=if t.subject=="automatic_regulators" {vec![t.base,t.method]} else {vec![t.method]};
            for target in steps {
                let current=state.current_id().to_owned();
                let before=w.ledger.default_account(&base.firm()).unwrap().cash;
                let bill=options.method(target)?;
                // Isolate the paid PM contract from autonomous market ranking.
                let cost = bill.equipment_milli.values().map(|&n| i64::from(n)).sum::<i64>();
                let decision = options.evaluate_supplied(&state, w.clock, |_| true, &terms, 365,
                    |row| (row.id == current || row.id == target).then_some(i128::from(cost) * 1000),
                    |row| Ok(DailyAccount { revenue_milli: if row.id == target { 1_000_000 } else { 0 },
                        ..Default::default() }))?;
                let close = OldMethodClose { site_key: &site, method_id: &current,
                    through_minute: w.clock.snapshot().total_minutes, open_batches: 0, reserved_input_milli: 0,
                    undelivered_output_milli: 0, unpaid_centimes: 0 };
                let mut machines = i64::from(bill.equipment_milli["machinery"]);
                state.begin_funded(&options, target, &decision, w.clock, |_| true, close,
                    RetrofitResources { ledger: &mut w.ledger, payer: &payer, contractor,
                        free_machinery_milli: &mut machines }, 1, base.batch_scale(), cost)?;
                assert_eq!(machines, 0);
                assert_eq!(w.ledger.default_account(&base.firm()).unwrap().cash,
                    before - i64::from(bill.retrofit_centimes) - cost);
                w.clock.advance_minutes(i64::from(bill.retrofit_days)*MINUTES_PER_DAY - 1)?;
                state.advance(c, w.clock, |_| true)?;
                assert!(state.operating_id().is_none());
                w.clock.advance_minutes(1)?;
                state.advance(c, w.clock, |_| true)?;
                assert_eq!(state.operating_id(), Some(target));
            }
            let restored = FacilityPmState::restore(c, serde_json::from_value(serde_json::to_value(&state)?)?, &w.ledger, w.clock)?;
            let plant = Line::project(&base, &restored)?;
            let key = match full.recipe.as_str() {
                "preserving" => "steel",
                "cotton_mill" => "industrial_chemicals",
                _ => "electricity_service",
            };
            let good = &bill.primary_output;
            let minute = w.clock.snapshot().total_minutes;
            // A funded local bid. Machinery is both a consumable and an output.
            w.prepay_test_order(&plant.firm(), &center, good, 20_000);
            w.macro_economy.set_test_local_inventory(&center, good, 0.);
            for id in plant.inputs.keys() {
                w.macro_economy.set_test_local_inventory(&center, id, if id == key { 0. } else { 1. });
            }
            let node = w.macro_economy.local.get_mut(&center).unwrap();
            node.goods.get_mut(good).unwrap().set_price(100_000.);
            node.set_test_factory_order(good, 100.);
            let output = w.macro_economy.pending_factory_output(&center, good).0;
            let run = |w: &mut InitialWorld| w.macro_economy.process_industrial_materials(
                &plant, &center, 0, 1, plant.workers_per_batch, &mut w.ledger, minute);
            assert_eq!(run(&mut w)?, 0);
            assert_eq!(w.macro_economy.pending_factory_output(&center, good).0, output);
            w.macro_economy.set_test_local_inventory(&center, key, 1.);
            assert_eq!(run(&mut w)?, 1, "{}", t.method);
            assert_eq!(w.macro_economy.pending_factory_output(&center, good).0 - output, plant.outputs[good]);
            for (id, qty) in &plant.inputs {
                let used = 1. - w.macro_economy.local[&center].goods[id].inventory;
                assert_eq!((used * 1000.).round() as i64, *qty, "{id}");
            }
        }
        Ok(())
    }

    #[test]
    fn tech_route_expansion_rank_preserves_distinct_uses() {
        let mut ranks = BTreeMap::from([("chemical_processing", ResearchRank::neutral(1))]);
        let copy = BTreeSet::from(["chemical_processing", "petroleum_distillation"]);
        rank_method_path(&mut ranks, copy, None);
        assert_eq!(ranks["chemical_processing"], ResearchRank::neutral(1));
        assert_eq!(ranks["petroleum_distillation"], ResearchRank::neutral(2));
        let conversion = BTreeSet::from(["petroleum_distillation", "refinery_cracking"]);
        rank_method_path(&mut ranks, conversion, Some(-1));
        assert_eq!(ranks.len(), 2);
        assert_eq!(ranks["petroleum_distillation"], ResearchRank::neutral(2));
        assert!(!ranks.contains_key("refinery_cracking"));
    }

    #[test]
    fn tech_route_shared_prerequisite_keeps_gain_and_distance_together() {
        let short = BTreeSet::from(["machine_tools"]);
        let long = BTreeSet::from(["machine_tools", "electric_generators", "abrasive_wheels"]);
        for gain in [None, Some(0), Some(100)] {
            let mut ranks = BTreeMap::new();
            rank_method_path(&mut ranks, long.clone(), gain);
            rank_method_path(&mut ranks, short.clone(), Some(-1));
            // The per-subject maximum used to give the losing shortcut rank 1.
            assert_eq!(ranks["machine_tools"].distance, 3);
            assert_eq!(ranks["machine_tools"].gain.0, gain.unwrap_or(0));
        }
        let mut ranks = BTreeMap::new();
        rank_method_path(&mut ranks, short.clone(), Some(50));
        rank_method_path(&mut ranks, long, Some(100));
        let best = ranks["machine_tools"];
        assert_eq!((best.gain.0, best.distance), (100, 3));
        assert!(best < ResearchRank::neutral(1));
        rank_method_path(&mut ranks, short, Some(100));
        assert_eq!(ranks["machine_tools"].distance, 1);
        assert!(ranks["machine_tools"] < best);
        assert!(best.selection_key(20, "machine_tools") < best.selection_key(21, "electric_generators"));
        assert!(best.selection_key(20, "electric_generators") < best.selection_key(20, "machine_tools"));
    }

    #[test]
    fn tech_route_conversion_requires_site_date_and_predecessor() -> io::Result<()> {
        let catalog = crate::tech_pm::catalog();
        let ground = catalog.method("machine_works.ground")?;
        assert!(conversion_path("foochoo_arsenal", "machine_works", "machine_works", ground, 1900));
        assert!(!conversion_path("foochoo_arsenal", "machine_works", &ground.id, ground, 1900));
        assert!(!conversion_path("standard_oil_nj", "oil_refinery", "oil_refinery", ground, 1900));
        let crack = catalog.method("oil_refinery.cracking")?;
        assert!(!conversion_path("standard_oil_nj", "oil_refinery", "oil_refinery", crack, 1912));
        assert!(conversion_path("standard_oil_nj", "oil_refinery", "oil_refinery", crack, 1913));
        let boiler = catalog.method("freight_network.marine_oil_boiler")?;
        let steam = "freight_network.marine_compound";
        assert!(!conversion_path("cunard", "freight_network", "freight_network", boiler, 1925));
        assert!(!conversion_path("buenos_aires_great_southern", "freight_network", steam, boiler, 1925));
        assert!(conversion_path("cunard", "freight_network", steam, boiler, 1925));
        let rail = catalog.method("freight_network.compound")?;
        assert!(crate::tech_pm::industrial::installation_valid("cunard", &rail.id));
        assert!(!conversion_path("cunard", "freight_network", steam, rail, 1925));
        Ok(())
    }

    #[test]
    fn b3_foundation_and_unpriced_research_are_separate() -> io::Result<()> {
        let boot=WorldBootstrap::load()?;
        let w=boot.create("german_empire")?;
        let f=w.research_foundation();
        assert_eq!((f.research.existing.len(),f.research.additions.len(),f.society.topics.len(),f.society.practices.len()),(109,191,16,19));
        let mut priced = BTreeSet::new();
        let service = foundation::SERVICE_TRIALS.into_iter().chain(foundation::FIELD_TRIALS)
            .chain(foundation::CARRIAGE_TRIALS).chain(foundation::MILL_TRIALS)
            .map(|(id, basis)| (id, w.technologies()[basis].research_days));
        let production = crate::tech_pm::expansion::TRIALS.iter().map(|t| (t.subject, w.technologies()[t.analogue].research_days));
        let society = social::TRIALS.iter().map(|t| (t.id, t.days));
        for (id, days) in service.chain(production).chain(society) {
            assert!(priced.insert(id), "duplicate trial {id}");
            let candidate = &f.research.additions[id];
            let row = &w.technologies()[id];
            assert!(days > 0 && days == row.research_days);
            assert_eq!(row.available_from, candidate.available_from);
            assert_eq!(row.prerequisites, candidate.prerequisites);
            assert!(row.prerequisites.iter().all(|p| w.technologies()[p].available_from <= row.available_from));
        }
        assert_eq!(w.technologies().len(), 109 + priced.len());
        assert!(f.research.existing.keys().all(|id| w.technologies().contains_key(id)));
        for id in f.research.additions.keys() {
            assert_eq!(w.technologies().contains_key(id), priced.contains(id.as_str()), "{id}");
        }
        assert!(f.society.topics.keys().chain(f.society.practices.keys()).all(|id|!w.technologies().contains_key(id)));
        Ok(())
    }

    #[test]
    fn b3_refinery_holder_not_national_knowledge_or_future_adoption() -> io::Result<()> {
        let w=WorldBootstrap::load()?.create("german_empire")?;
        let company="organization:buenos_aires_great_southern";
        assert!(w.technology_known_by(company,"steam_railway",0)); // actual named holder
        assert!(!w.technology_known_by(company,"refinery_cracking",0));
        let merchant="organization:opening_berlin_merchant";
        assert!(w.technology_known_by("organization:gov_german_empire","ironworks",0));
        assert!(!w.technology_known_by(merchant,"ironworks",0));
        assert!(!w.autonomous_research_has_effect(merchant,"refinery_cracking"));
        assert!(!w.can_study(company,&OwnerResearch::default(),"refinery_cracking",0,1900));
        Ok(())
    }

    #[test]
    fn b3_refinery_dated_study_debits_research_but_never_installs_or_credits_outputs() -> io::Result<()> {
        let mut w=WorldBootstrap::load()?.create("german_empire")?;
        let (org,firm)=("organization:standard_oil_nj","firm:standard_oil_nj");
        let peer="organization:branobel";
        let industry=crate::tech_pm::catalog();
        let crack=industry.method("oil_refinery.cracking")?;
        let physical=|w:&InitialWorld| {
            let line=w.production_method(firm).unwrap();
            let market=&w.macro_economy.markets()["united_states_1900"];
            let stock=["crude_petroleum","kerosene","industrial_chemicals","machinery"].map(|g|market.commodities[g].inventory.to_bits());
            (line.current_id().to_owned(),line.operating_id().map(str::to_owned),line.retrofit().is_some(),stock,
                w.enterprises.industry_batches.as_ref().and_then(|m|m.get(firm)).copied().unwrap_or_default())
        };
        let initial=physical(&w); assert_eq!(initial.0,"oil_refinery");assert_eq!(initial.1.as_deref(),Some("oil_refinery"));
        assert!(w.site_pm_known_on(org,"united_states_1900","oil_refinery","petroleum_distillation",0));
        assert!(w.site_pm_known_on(peer,"russian_empire","oil_refinery","petroleum_distillation",0));
        // Removing an opening government row does not remove the actual units' own dated register.
        let public=w.organization_directory.governments.for_polity("state:united_states_1900").unwrap().to_owned();
        Arc::make_mut(&mut w.technology.catalog).opening.remove(&public);
        assert!(w.technology_known_by(org,"petroleum_distillation",0));
        assert_eq!(initial,physical(&w));
        assert!(!crack.unlocked(w.clock,|_|true)); // even a claimed future blueprint cannot beat the date
        let duration=i64::from(w.technologies()["refinery_cracking"].research_days);
        let account=w.ledger.default_account(firm).expect("registered refinery operating account");
        let (payer,before,available)=(account.account_id.to_owned(),account.cash,account.available);
        let cash_difference=w.ledger.cash_difference_centimes();
        assert!(available>=duration,"actual original Bayonne operating budget {available}, fee {duration}; no sponsor");
        assert!(w.start_research(org,"refinery_cracking").is_err());
        assert_eq!(w.ledger.default_account(firm).unwrap().cash,before);
        assert_eq!(w.ledger.default_account(firm).unwrap().available,available);

        // Adjust ONLY the research clock; this is not a world simulation of 13 years.
        let y=crate::calendar::year_start_day(1913)-crate::calendar::year_start_day(1900);
        w.clock.advance_minutes(y*MINUTES_PER_DAY)?;
        assert_eq!(w.clock.current_date().year,1913);
        let known=|w:&InitialWorld,id:&str|w.site_pm_known_on(org,"united_states_1900","oil_refinery",id,w.clock.current_day());
        assert!(!crack.unlocked(w.clock,|id|known(&w,id)));
        assert_eq!(physical(&w),initial);
        w.start_research(org,"refinery_cracking")?;
        assert_eq!(w.ledger.default_account(firm).unwrap().cash,before-duration);
        assert_eq!(w.ledger.default_account(firm).unwrap().available,available-duration);
        let r=&w.technology.research[org].appropriations["refinery_cracking"];
        let market=&w.macro_economy.markets()["united_states_1900"].id;
        assert_eq!(r.payer,payer);
        assert_eq!(&r.market,market);
        assert!(w.ledger.has_payment(&r.payment,&payer,&format!("account:market_receipts:{market}"),
            duration,"research","refinery_cracking"));
        println!("B3_REFINERY_ORIGINAL_FUNDS organization={org} account={payer} initial_cash={before} initial_available={available} fee={duration} receipt={}",r.payment);
        assert!(!known(&w,"refinery_cracking"));
        w.clock.advance_minutes((duration-1)*MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(w.research_progress(org).is_some());assert!(!known(&w,"refinery_cracking"));
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(w.research_progress(org).is_none());assert!(crack.unlocked(w.clock,|id|known(&w,id)));
        assert!(!w.technology_known_by(peer,"refinery_cracking",w.clock.current_day()));
        assert_eq!(w.ledger.default_account(firm).unwrap().cash,before-duration);
        assert_eq!(physical(&w),initial); // no refinery kit, paid retrofit, batches, stock, or oil granted
        let saved=serde_json::to_value(&w.technology.research)?;
        w.restore_research(serde_json::from_value(saved)?)?;
        assert_eq!(physical(&w),initial);
        assert_eq!(w.ledger.cash_difference_centimes(),cash_difference);
        Ok(())
    }

    #[test]
    fn b3_legacy_origin_cannot_waive_new_research_payment() -> io::Result<()> {
        let b=WorldBootstrap::load()?;
        let mut w=b.create("german_empire")?;
        let org="organization:gov_kingdom_of_nepal";
        w.technology.dated_enterprise_opening=false;
        w.seed_enterprise_technology();
        let fee=i64::from(w.technologies()["triangulation_mapping"].research_days);
        let (payer,market,budget)=w.research_funding(org)?;
        let old=w.ledger.default_account(org).expect("original treasury").cash;
        assert!(budget>=fee,"actual treasury discretionary budget {budget}, fee {fee}; no sponsor");
        let cash_difference=w.ledger.cash_difference_centimes();
        w.start_research(org,"triangulation_mapping")?;
        assert_eq!(w.ledger.default_account(org).unwrap().cash,old-fee);
        let rec=serde_json::to_value(&w.technology.research)?;
        let modern=rec[org]["appropriations"]["triangulation_mapping"]["payment"].as_str().unwrap();
        assert!(w.retained_research_payments().any(|p|p==modern));
        assert!(w.ledger.has_payment(modern,&payer,&format!("account:market_receipts:{market}"),
            fee,"research","triangulation_mapping"));
        println!("B3_LEGACY_ORIGINAL_TREASURY organization={org} account={payer} initial_cash={old} discretionary={budget} fee={fee} receipt={modern}");
        w.restore_research(serde_json::from_value(rec.clone())?)?;
        let mut missing=rec.clone();
        missing[org].as_object_mut().unwrap().remove("appropriations");
        assert!(w.restore_research(serde_json::from_value(missing.clone())?).is_err());
        let mut raw:ResearchBook=serde_json::from_value(missing)?;
        mark_original_research_history(&mut raw);
        w.restore_research(raw)?; // original legacy statement; never fabricate a payment
        let mut swapped=rec;
        swapped[org]["appropriations"]["triangulation_mapping"]["market"]=serde_json::json!("elsewhere");
        assert!(w.restore_research(serde_json::from_value(swapped)?).is_err());
        assert_eq!(w.ledger.cash_difference_centimes(),cash_difference);
        Ok(())
    }

    #[test]
    fn all_53_sovereign_openings_are_prerequisite_closed() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let catalog = &bootstrap.technology_catalog;
        let sovereigns: Vec<_> = bootstrap.sources().polities().values()
            .filter(|polity| bootstrap.sovereign_opening(&polity.id)).collect();
        assert_eq!(sovereigns.len(), 53);
        for polity in sovereigns {
            let owner = bootstrap.organization_directory.governments
                .for_polity(&polity.runtime_id()).unwrap();
            let seed = catalog.opening.get(owner)
                .unwrap_or_else(|| panic!("missing sovereign opening: {owner}"));
            for id in &seed.unlocked {
                let row = &catalog.technologies[id];
                assert!(row.available_from <= 1900, "future opening: {owner}/{id}");
                for prerequisite in &row.prerequisites {
                    assert!(seed.unlocked.contains(prerequisite),
                        "opening is not closed: {owner}/{id} requires {prerequisite}");
                }
            }
        }
        // Existing belligerent remains registered, outside the 53 sovereign starts.
        assert!(catalog.opening.contains_key("organization:gov_south_african_republic"));
        assert_eq!(catalog.opening.len(), 54);
    }

    #[test]
    fn every_sovereign_can_reach_the_entire_1925_technology_dag() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let catalog = &bootstrap.technology_catalog;
        for (id, row) in &catalog.technologies {
            let archive = &foundation::foundation().unwrap().research;
            if archive.existing.contains_key(id) {
                assert!((1900..=1925).contains(&row.available_from), "{id}");
            } else {
                assert_eq!(row.available_from, archive.additions[id].available_from, "{id}");
            }
            for prerequisite in &row.prerequisites {
                assert!(catalog.technologies[prerequisite].available_from <= row.available_from,
                    "dependency released after child: {prerequisite} -> {id}");
            }
        }
        for polity in bootstrap.sources().polities().values()
            .filter(|polity| bootstrap.sovereign_opening(&polity.id)) {
            let owner = bootstrap.organization_directory.governments
                .for_polity(&polity.runtime_id()).unwrap();
            let seed = &catalog.opening[owner];
            let mut state = OwnerResearch::default();
            // Exercise the real eligibility predicate. This checks structural reachability
            // at the 1925 date gate, not completion of the entire tree in one research slot.
            loop {
                let eligible: Vec<_> = catalog.technologies.keys()
                    .filter(|id| catalog.eligible(owner, &state, id, 10_000, 1925))
                    .cloned().collect();
                if eligible.is_empty() { break; }
                for id in eligible { state.completed.insert(id, 10_000); }
            }
            assert_eq!(seed.unlocked.len() + state.completed.len(), catalog.technologies.values().filter(|r| r.available_from <= 1925).count(),
                "unreachable technology for {owner}");
            assert!(catalog.technologies.keys().any(|id|
                catalog.eligible(owner, &OwnerResearch::default(), id, 0, 1900)),
                "no research available at opening: {owner}");
        }
    }

    #[test]
    fn autonomous_cycle_technology_and_price_elasticity() {
        use crate::formal_bootstrap::bulk_trade::tests::three_continent_bootstrap;
        let b = three_continent_bootstrap();
        let mut advanced = b.create("german_empire").unwrap();
        let mut expensive = b.create("german_empire").unwrap();
        advanced.start_crops_in_september();
        expensive.start_crops_in_september();
        let ids = ["place:berlin", "place:tokyo", "place:new_york"]
            .map(|p| advanced.stock_center(advanced.market_unit_at(p).unwrap(), p));
        // A domestic market is a residual, not necessarily a producing catchment.
        // Use the same staffed centers as the bakeries and isolate price from regional quotes.
        let farms = ids.clone();
        let crops = ["potatoes"; 3];
        let inputs = advanced.local_economic_inputs(&BTreeMap::new());
        let potato = advanced.macro_economy.commodity_index("potatoes").unwrap();
        let base = advanced.macro_economy.crisis_base_price("potatoes").unwrap() as f64;
        for (id, crop) in farms.iter().zip(crops) {
            let area = &inputs[id];
            assert!(
                area.hours > 0. && area.basket.get(crop).is_some_and(|&q| q > 0.)
                    && area.resources.capacity(potato, 1., None) > 0.,
                "{id} lacks labor, orders or land for {crop}"
            );
        }
        // Keep each country's opening survey prerequisites so mining draws the same labor.
        let mut b = three_continent_bootstrap();
        for seed in Arc::get_mut(&mut b.technology_catalog).unwrap().opening.values_mut() {
            seed.unlocked.retain(|id| matches!(id.as_str(), "triangulation_mapping" | "machine_tools"));
        }
        let mut control = b.create("german_empire").unwrap();
        control.start_crops_in_september();
        for (w, price) in [(&mut advanced, base), (&mut expensive, base * 2.), (&mut control, base)] {
            // Compare staffed bakeries with retail orders and sufficient inputs in all three catchments.
            for ((id,farm), crop) in ids.iter().zip(&farms).zip(crops) {
                let row = w.macro_economy.local.get_mut(farm).unwrap().goods.get_mut(crop).unwrap();
                row.inventory = 0.;
                row.set_price(price);
                assert_eq!(row.unit_price(), price);
                let node = w.macro_economy.local.get_mut(id).unwrap();
                node.goods.get_mut("bread").unwrap().inventory = 0.;
                let order = node.residents_served * 0.001;
                for good in ["flour", "coal"] {
                    node.goods.get_mut(good).unwrap().inventory += order;
                }
            }
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
                .unwrap();
        }
        for ((id,city), crop) in farms.into_iter().zip(ids).zip(crops) {
            let a = &advanced.macro_economy.local[&id];
            let p = &expensive.macro_economy.local[&id];
            let c = &control.macro_economy.local[&id];
            assert!(a.goods[crop].produced > 0., "{id} {crop} has no baseline harvest");
            eprintln!("{id} {crop} at {base} -> {} centimes/t: {} -> {} t (survey control: {} t)", base * 2.,
                a.goods[crop].produced, p.goods[crop].produced, c.goods[crop].produced);
            assert!(
                p.goods[crop].produced > a.goods[crop].produced,
                "{id} {crop} price response {:?} vs {:?}",
                p.goods[crop],
                a.goods[crop]
            );
            assert!(
                a.goods[crop].produced == c.goods[crop].produced,
                "{id} {crop} tech response {:?} vs {:?}",
                a.goods[crop],
                c.goods[crop]
            );
            assert!(
                advanced.macro_economy.local[&city].goods["bread"].produced == control.macro_economy.local[&city].goods["bread"].produced,
                "{id} industrial efficiency {:?} vs {:?}",
                advanced.macro_economy.local[&city].goods["bread"],
                control.macro_economy.local[&city].goods["bread"]
            );
        }
    }

    #[test]
    fn active_freight_survives_controller_losing_the_booked_allowance() {
        use crate::{
            administrative::{AdministrativeOpening, Occupation},
            formal_bootstrap::organization_registration::{historical_offices, TerritorialChange, TerritorialOrder},
            transport::{ModeSet, TransportMode},
        };
        let mut bootstrap = WorldBootstrap::load().unwrap();
        let country = "british_isles_1900";
        let owner = "organization:gov_british_isles_1900";
        let london = historical_offices().unwrap().iter().find(|o| o.seat == "place:london").unwrap();
        let district = bootstrap.organization_directory.office_seats[london.seat].0;
        let region = london.district;
        bootstrap.administrative_opening = Arc::new(AdministrativeOpening::decode(&serde_json::to_vec(&serde_json::json!({
            "admin": [{"id":region,"admin_id":district,"level":2}],
            "admin_state": [{"region_id":region,"admin_id":district,"state":{"controlling_government_org_id":owner,"occupation":"unoccupied"}}],
            "administrative_places":{"place:london":district}
        })).unwrap()).unwrap());
        let player = bootstrap.opening_people[country].id.clone();
        bootstrap.residents.insert(player, 1_000_000_000);
        let mut world = bootstrap.create(country).unwrap();
        let from = "place:london";
        let to = "place:port_london";
        let modes = ModeSet::only(TransportMode::PortTransfer);
        let leg = world.transport().segments().find(|s| s.from == from && s.to == to && s.mode == TransportMode::PortTransfer).unwrap().clone();
        let physical_limit = world.transport_service_capacity(&leg.id, from).unwrap().cargo_limit;
        let legacy = world.booked_transport_technology(std::iter::empty());
        world.transport.set_freight_technology(legacy);
        let booked = world.transport_service_capacity(&leg.id, from).unwrap().cargo_limit;
        assert!(booked > physical_limit);
        // The test is for a fully booked transfer, not a particular product.
        // Only use a lot actually offered at the departure market.
        let (good, quantity, price) = ["railway_equipment", "coal", "iron_ore", "steel", "timber", "wheat"]
            .into_iter().find_map(|good| {
                let mass = world.macro_economy.freight_mass(good).ok()?;
                let quantity = (mass.units_fitting(booked - 1) * 1000.).floor() as i64 + 1;
                Some((good, quantity, world.quote_stock(good, quantity).ok()?.unit_centimes))
            }).expect("a local lot large enough to occupy the whole departure");
        println!("London terminal load {quantity} milli {good}, reserved {booked}, physical {physical_limit}");
        let lot = world.buy_freight(good, quantity, price).unwrap();
        let id = world.dispatch_freight(lot, to, modes).unwrap();
        assert_eq!(world.transport.plan(id).unwrap().load_units(), booked);
        assert!(world.transport.moving(id));
        world.apply_territorial_order(TerritorialOrder {
            id: "terminal-cession".into(), occupation: Occupation::Occupied,
            change: TerritorialChange::Transfer { regions: [district].into(), from: owner.into(), to: "organization:gov_ethiopian_empire".into() },
        }).unwrap();
        let file = std::env::temp_dir().join(format!("wwo-freight-technology-{}.json", std::process::id()));
        write_native_slot(&file, &world).unwrap();
        let restored = read_native_slot(&file, &bootstrap);
        std::fs::remove_file(file).unwrap();
        let loaded = restored.unwrap();
        let current = loaded.transport_service_capacity(&leg.id, from).unwrap();
        assert!(current.cargo_limit < booked);
        assert_eq!(current.cargo_used, booked);
        assert!(loaded.transport.moving(id));
        let original = world.freight_for_reservation(id).unwrap();
        let cargo = loaded.freight_for_reservation(id).unwrap();
        assert_eq!((cargo.id, cargo.good.as_str(), cargo.quantity_milli), (lot, good, quantity));
        assert_eq!((cargo.owner(), cargo.purchase_centimes, cargo.freight_centimes),
            (original.owner(), original.purchase_centimes, original.freight_centimes));
        assert_eq!(world.ledger.cash_conservation(), loaded.ledger.cash_conservation());
        assert_eq!(loaded.transport.plan(id).unwrap().arrival_minute(), world.transport.plan(id).unwrap().arrival_minute());
    }

    #[test]
    fn three_continents_research_does_not_expand_freight_capacity() {
        use crate::transport::{operations::Traffic, ModeSet};
        let mut bootstrap = WorldBootstrap::load().unwrap();
        Arc::get_mut(&mut bootstrap.technology_catalog).unwrap().technologies
            .get_mut("electric_metro").unwrap().research_days = 1;
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let mut services = Vec::new();
        for (segment, government) in [
            ("rail:chiasso_como_san_giovanni", "state:swiss_confederation"),
            ("sea:015", "state:empire_of_japan"),
            ("sea:022", "state:united_states_1900"),
        ] {
            let leg = world.transport().segment(segment).unwrap().clone();
            // Isolate this real crossing from longer alternative shipping routes.
            let other = world.transport().segments().filter(|s| s.id != leg.id && s.mode == leg.mode
                && (s.from == leg.from || s.bidirectional && s.to == leg.from)).map(|s| s.id.clone()).collect::<Vec<_>>();
            for id in other { world.transport.set_closed(&id, true).unwrap(); }
            let modes = ModeSet::only(leg.mode);
            let before = world.transport_service_capacity(&leg.id, &leg.from).unwrap();
            let demand = before.cargo_limit + 1;
            assert!(world.transport.quote_service(&leg.from, &leg.to, modes, demand, 0, Traffic::Trade).is_err(), "{segment}");
            let reverse = world.transport_service_capacity(&leg.id, &leg.to).unwrap();
            world.start_research(government, "electric_metro").unwrap();
            services.push((leg, government, before, reverse, demand));
        }
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        for (leg, owner, before, reverse, demand) in &services {
            let after = world.transport_service_capacity(&leg.id, &leg.from).unwrap();
            assert_eq!(world.technology_unlocked(owner, "electric_metro"), Some(true));
            assert_eq!(after.cargo_limit, before.cargo_limit, "{} {}", leg.id, leg.from);
            assert_eq!((after.line_limit, after.seat_limit), (before.line_limit, before.seat_limit));
            assert_eq!(world.transport_service_capacity(&leg.id, &leg.to).unwrap().cargo_limit, reverse.cargo_limit);
            assert!(world.transport.quote_service(&leg.from, &leg.to, ModeSet::only(leg.mode),
                *demand, MINUTES_PER_DAY, Traffic::Trade).is_err(), "{}", leg.id);
        }
        let loaded = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        for (leg, _, _, _, _) in &services {
            assert_eq!(loaded.transport_service_capacity(&leg.id, &leg.from).unwrap().cargo_limit,
                world.transport_service_capacity(&leg.id, &leg.from).unwrap().cargo_limit);
        }
    }

    #[test]
    fn opening_technology_and_modifiers_follow_registered_governments() {
        let world = WorldBootstrap::load().unwrap().create("empire_of_japan").unwrap();
        let cases = [
            ("british_isles_1900", "turbine_generation", "mendelian_breeding"),
            ("country_fra", "observation_balloon", "electric_metro"),
            ("german_empire", "turbine_generation", "synthetic_nitrogen"),
            ("united_states_1900", "census_tabulation", "moving_assembly"),
            ("russian_empire", "census_tabulation", "observation_balloon"),
            ("empire_of_japan", "electric_tramway", "turbine_generation"),
            ("qing_empire", "ironworks", "electric_tramway"),
            ("argentina_1900", "electric_tramway", "field_trials"),
            ("ethiopian_empire", "field_hospital", "steam_railway"),
        ];
        for (polity, known, pending) in cases {
            let state = format!("state:{polity}");
            let government = world.research_owner(&state).unwrap();
            assert_eq!(world.technology_unlocked(&state, known), Some(true), "{polity}");
            assert_eq!(world.technology_unlocked(government, pending), Some(false), "{polity}");
            assert_eq!(world.shared_technology_count(&state, Some(government), &[known, pending], 0), 1);
            let admin = ["railway_post","metric_standards","census_tabulation","vital_registers",
                "telephone_repeaters","statistical_process_control"];
            let firm = "organization:opening_paris_workshop";
            let shared = admin.iter().filter(|id| world.technology_known_by(firm,id,0)
                || world.technology_known_by(government,id,0)).count();
            assert_eq!(world.shared_technology_count(firm,Some(government),&admin,0), shared, "{polity}");
        }
    }

    #[test]
    fn full_days_prerequisites_and_unlocks_are_isolated_per_organization() {
        let mut world = WorldBootstrap::load().unwrap().create("empire_of_japan").unwrap();
        // Shorten two durations in this fixture so the real world only advances four days.
        let catalog = Arc::get_mut(&mut world.technology.catalog).unwrap();
        catalog.technologies.get_mut("field_trials").unwrap().research_days = 1;
        catalog.technologies.get_mut("mendelian_breeding").unwrap().research_days = 2;
        let owner = world.organizations().find(|org| org.kind == OrganizationKind::Enterprise).unwrap().id.clone();
        world.fund_research_fixture(&owner, 10);
        let managed = BTreeMap::new();
        assert!(world.start_research(&owner, "mendelian_breeding").is_err());
        assert!(world.start_research(&owner, "moving_assembly").is_err());
        assert!(world.start_research("organization:missing", "field_trials").is_err());
        world.advance_migrated_domains(15, &managed).unwrap();
        world.start_research(&owner, "field_trials").unwrap();
        assert!(world.start_research(&owner, "field_trials").is_err());
        world.advance_migrated_domains(MINUTES_PER_DAY - 15, &managed).unwrap();
        assert_eq!(world.research_progress(&owner).unwrap().elapsed_days, 0);
        world.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
        assert_eq!(world.technology_unlocked(&owner, "field_trials"), Some(true));
        assert!(world.start_research(&owner, "field_trials").is_err());
        world.start_research(&owner, "mendelian_breeding").unwrap();
        world.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
        assert_eq!(world.research_progress(&owner).unwrap().elapsed_days, 1);
        assert_eq!(world.technology_unlocked(&owner, "mendelian_breeding"), Some(false));
        world.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
        assert!(world.research_progress(&owner).is_none());
        assert_eq!(world.technology_unlocked(&owner, "mendelian_breeding"), Some(true));
        assert_eq!(world.technology_unlocked("state:ethiopian_empire", "mendelian_breeding"), Some(false));
    }

    #[test]
    fn native_slot_restores_unlocks_and_active_research_and_migrates_legacy_slots() {
        let mut bootstrap = WorldBootstrap::load().unwrap();
        let catalog = Arc::get_mut(&mut bootstrap.technology_catalog).unwrap();
        let first = "triangulation_mapping";
        let second = "ac_distribution";
        catalog.technologies.get_mut(first).unwrap().research_days = 1;
        catalog.technologies.get_mut(second).unwrap().research_days = 2;
        let owner = "state:qing_empire";
        let government = "organization:gov_qing_empire";
        let mut world = bootstrap.create("qing_empire").unwrap();
        let opening = world.ledger.default_account(government).unwrap().cash;
        assert!(!world.autonomous_research_has_effect(government, "field_trials"));
        assert!(world.start_research(owner, "field_trials").is_err());
        assert!(world.research_progress(owner).is_none());
        assert_eq!(world.ledger.default_account(government).unwrap().cash, opening);
        world.start_research(owner, first).unwrap();
        assert_eq!(world.ledger.default_account(government).unwrap().cash, opening - 1);
        let managed = BTreeMap::new();
        world.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
        assert_eq!(world.technology_unlocked(owner, first), Some(true));
        // Save an active project independently of the government review date.
        if world.research_progress(owner).is_none() { world.start_research(owner, second).unwrap(); }
        assert_eq!(world.research_progress(owner).unwrap().technology, second);
        world.advance_migrated_domains(MINUTES_PER_DAY + 7, &managed).unwrap();
        assert_eq!(world.research_progress(owner).unwrap().elapsed_days, 1);
        let path = std::env::temp_dir().join(format!("wwo-tech-slot-{}.json", std::process::id()));
        write_native_slot(&path, &world).unwrap();
        let loaded = read_native_slot(&path, &bootstrap);
        std::fs::remove_file(path).unwrap();
        let mut loaded = loaded.unwrap();
        assert_eq!(loaded.research_progress(owner), world.research_progress(owner));
        assert_eq!(loaded.technology_unlocked(owner, first), Some(true));
        assert_eq!(loaded.technology_unlocked(owner, second), Some(false));
        for (id, start) in [(first, 0), (second, 1)] {
            let receipt = &loaded.technology.research[government].appropriations[id];
            assert!(loaded.verify_appropriation(government, id, receipt, start));
            if let Some(payment) = loaded.ledger.payment(&receipt.payment) {
                let completed = loaded.technology.research[government].completed.get(id);
                let status = completed.map_or_else(|| "active".to_owned(), |day| format!("completed=D{day}"));
                eprintln!("WWOB research reload_ok D{} owner={government} topic={id} {status} paid_day=D{} paid={}",
                    loaded.clock.current_day(), payment.minute / MINUTES_PER_DAY, payment.amount);
            }
        }
        world.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
        loaded.advance_migrated_domains(MINUTES_PER_DAY, &managed).unwrap();
        assert_eq!(loaded.snapshot()["technology"], world.snapshot()["technology"]);
        assert_eq!(loaded.technology_unlocked(owner, second), Some(true));
        eprintln!("WWOB research resumed D{} owner={government} completed={second}", loaded.clock.current_day());

        let mut invalid = loaded.snapshot();
        invalid["technology"][government]["completed"]["mendelian_breeding"] = 2.into();
        assert!(bootstrap.restore_native(serde_json::from_value(invalid).unwrap()).is_err());
        // No research payments before the first scheduled government review.
        let mut legacy = bootstrap.create("qing_empire").unwrap();
        legacy.advance_migrated_domains(7, &managed).unwrap();
        let mut old = legacy.snapshot();
        old.as_object_mut().unwrap().remove("technology");
        old.as_object_mut().unwrap().remove("production_methods");
        old["enterprises"].as_object_mut().unwrap().remove("stopped");
        let mut migrated = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
        assert_eq!(migrated.production_method("firm:fried_krupp").unwrap().current_id(), "steelworks");
        assert_eq!(migrated.technology_unlocked(owner, "ironworks"), Some(true));
        assert_eq!(migrated.technology_unlocked(owner, "field_trials"), Some(false));
        assert_eq!(migrated.technology_unlocked(owner, first), Some(false));
        assert_eq!(migrated.technology_unlocked(owner, second), Some(false));
        assert!(migrated.research_progress(owner).is_none());
        migrated.advance_migrated_domains(super::super::ai::REVIEW_DAYS * MINUTES_PER_DAY - 7, &managed).unwrap();
        let paid = migrated.ledger.personal_receipts(government)
            .find(|r| !r.incoming && r.kind == "research").expect("government research payment after migration");
        let state = &migrated.technology.research[government];
        let receipt = &state.appropriations[paid.reference];
        assert_eq!(receipt.payment, paid.id);
        assert!(migrated.verify_appropriation(government, paid.reference, receipt, receipt.start_day));
        assert!(migrated.research_progress(owner).is_some_and(|p| p.technology == paid.reference)
            || state.completed.contains_key(paid.reference) && migrated.technology_unlocked(owner, paid.reference) == Some(true));
        let status = if state.completed.contains_key(paid.reference) { "completed" } else { "active" };
        eprintln!("WWOB legacy research D{} owner={government} {status}={} paid_day=D{} paid={}",
            migrated.clock.current_day(), paid.reference, paid.minute / MINUTES_PER_DAY, paid.amount);
    }
}

impl InitialWorld {
    /// Earliest actual completion, with all simultaneous discoverers. Opening
    /// knowledge is dated zero and is baseline, never a new global announcement.
    pub(super) fn global_technology_completions(&self) -> BTreeMap<String,(i64,Vec<String>)> {
        let mut result=BTreeMap::<String,(i64,Vec<String>)>::new();
        for (owner,state) in &self.technology.research {
            for id in self.technologies().keys() {
                let Some(day)=self.technology.catalog.unlocked_on(owner,state,id) else {continue;};
                let row=result.entry(id.clone()).or_insert_with(||(day,Vec::new()));
                if day<row.0 {row.0=day;row.1.clear();}
                if day==row.0 {row.1.push(owner.clone());}
            }
        }
        result
    }
}
