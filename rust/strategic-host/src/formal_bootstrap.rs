use crate::{
    administrative::{AdminId, AdminStateTable, AdministrativeOpening, MarketStatus},
    formal_character::{self, CharacterOutput},
    formal_clock::{GameClock, MINUTES_PER_DAY, MINUTES_PER_HOUR},
    formal_enterprise::{BreadOffer, EnterpriseOpening, Enterprises},
    formal_household::{Household, HouseholdInvitation, Households},
    formal_ledger::{Balance, Ledger, MAX_AMOUNT},
    formal_livelihood::{self, Livelihood},
    formal_macro::{MacroEconomy, MarketInputs},
    formal_population::{AgeRangeCoverage, CohortId, HistoricalOpening, OpeningAssets, Population},
    formal_save::invalid,
    formal_service::{ServiceRoster, ServiceTarget},
    formal_stock::PersonalHolding,
    formal_wages::WageClaims,
    formal_work::{Job, WorkOpening, WorkState},
    transport::{operations::{Operations, OperationsState}, SegmentAvailability, TransportNetwork},
};
#[path = "formal_finance.rs"]
pub mod finance;
#[path = "formal_ai.rs"]
pub mod ai;
#[path = "formal_character_actions.rs"]
pub mod character_actions;
#[path = "formal_step.rs"]
mod step;
pub mod headless;
#[path = "formal_tech.rs"]
pub mod tech;
#[path = "formal_events.rs"]
pub mod events;
#[path = "formal_dynamic_crises.rs"]
pub mod dynamic_crises;
#[path = "formal_save_native.rs"]
mod save;
mod historical_places;
pub mod ideology;
mod opening;
mod administration;
mod economic_population;
pub(crate) mod bulk_trade;
pub(crate) use save::WorldSnapshot;
#[cfg(test)]
use step::day_measurement;
#[path = "formal_travel_live.rs"]
mod travel_live;
#[path = "formal_freight.rs"]
pub mod freight;
#[path = "formal_economy_read.rs"]
pub mod economy_read;
#[path = "formal_migration.rs"]
mod migration;
#[path = "formal_battle.rs"]
mod battle;
#[path = "formal_army.rs"]
pub mod army;
#[path = "formal_navy.rs"]
pub mod navy;
pub use battle::WorldLandBattle;
#[path = "formal_organization_registration.rs"]
pub mod organization_registration;
#[path = "formal_regime.rs"]
pub mod regime;
#[path = "formal_organization_activity.rs"]
pub mod organization_activity;
#[path = "formal_organization_diplomacy.rs"]
pub mod organization_diplomacy;
#[path = "formal_counter.rs"]
pub mod counter;
use organization_registration::{OrganizationDirectory, OrganizationMembers};
use organization_activity::OrganizationActivity;
use counter::CounterBook;
pub use travel_live::{mode_name, mode_set};
pub use travel_live::CharacterLocation;
pub use crate::formal_stock::ConsumptionAllocation;
#[path = "formal_enterprise/construction.rs"]
mod enterprise_construction;
pub(crate) use enterprise_construction::ConstructionBook;
pub use enterprise_construction::{
    CityParcel, ConstructionKind, ConstructionPhase, ConstructionRecord, ConstructionStart,
    ConstructionTransition,
};
pub use crate::formal_wages::CompletedFirmWork;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use historical_places::historical_place_polity;
use wwo_character_core::{Language, ASSUMPTION};
#[cfg(test)]
use wwo_character_core::Prologue;

#[derive(Deserialize)]
struct OpeningActivities {
    basis: String,
    lesson_effort: u16,
    lesson_start_hour: i64,
    lesson_hours: i64,
    meal_milli_for_recovery: i64,
    work_injury_interval: u32,
    work_injury_damage: u16,
    work_injury_permanent_loss: u16,
    openings: BTreeMap<String, Language>,
    written_job_notices: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PersonalActivity { Lesson, Rest, ReadNotice }

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ActivityBooking { kind: PersonalActivity, minute: i64 }

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct PlayerDay {
    booking: Option<ActivityBooking>,
    food_milli: i64,
    last_read_notice: Option<i64>,
    written_job_notice: bool,
}
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

#[path = "formal_enterprise/settlement.rs"]
mod industrial_settlement;

pub(crate) const START_DATE: &str = "1900-01-01";

// Player selection only chooses a place and identity. Every opening uses the
// same dated world sources, statistical bindings, and population totals.
pub const OPENINGS: &[(&str, &str)] = &[
    ("country_fra", "paris"),
    ("british_isles_1900", "london"),
    ("german_empire", "berlin"),
    ("russian_empire", "st_petersburg"),
    ("qing_empire", "beijing"),
    ("empire_of_japan", "tokyo"),
];

#[derive(Clone, Debug, Deserialize)]
pub struct Polity {
    pub id: String,
    pub name_zh: String,
    pub flag_id: String,
    pub valid_from: String,
    pub valid_to: String,
    pub controller_id: String,
    pub relationship: String,
    #[serde(default)]
    pub capital: Option<PolityCapital>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PolityCapital {
    pub name: String,
    pub lon: f64,
    pub lat: f64,
}

impl Polity {
    pub fn runtime_id(&self) -> String {
        format!("state:{}", self.id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthorityKind {
    Administration,
    Occupation,
    Protection,
    LegacyController,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub parent_country_id: String,
    #[serde(default)]
    pub parent_region_id: String,
    pub lon_lat: Option<[f64; 2]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteMode {
    Road,
    Rail,
    Shipping,
}

#[derive(Clone, Debug)]
pub struct Route {
    pub id: String,
    pub mode: RouteMode,
    pub from_place_id: String,
    pub to_place_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningPerson {
    pub id: String,
    pub claim_id: String,
    pub opening_source_id: String,
    pub polity_id: String,
    pub place_id: String,
    birth_year: u16,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RuntimePerson {
    origin: OpeningPerson,
    name: String,
    born_day: Option<u32>,
}

impl RuntimePerson {
    fn at(id: &str, name: String, place: &str, unit: &str, birth_year: u16, born_day: Option<u32>) -> Self {
        Self {
            origin: OpeningPerson {
                id: id.into(), claim_id: format!("formal_population_claim:{id}"),
                opening_source_id: unit.into(), polity_id: String::new(), place_id: place.into(), birth_year,
            },
            name, born_day,
        }
    }

    fn identity(&self) -> io::Result<formal_character::Identity> {
        if let Some(office) = organization_registration::opening_office_for(&self.origin.id) {
            if self.name != office.name || self.origin.place_id != office.seat
                || self.origin.birth_year != office.birth_year || self.born_day.is_some()
            {
                return Err(invalid("runtime identity differs from the historical officeholder"));
            }
            return formal_character::Identity::new(
                i64::from(office.birth_year), self.name.clone(), office.source.into(), true,
            ).map_err(io::Error::other);
        }
        match self.born_day {
            Some(day) => Ok(formal_character::Identity::native_birth(day, self.name.clone())),
            None => formal_character::Identity::new(
                i64::from(self.origin.birth_year), self.name.clone(), ASSUMPTION.into(), true,
            ).map_err(io::Error::other),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct OpeningArea {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct OpeningSite {
    pub id: String,
    pub label: String,
    pub coordinates: [f64; 2],
    pub path: Vec<OpeningArea>,
    pub unavailable: Option<String>,
}

pub struct WorldBootstrap {
    district_resources: Arc<crate::formal_macro::resources::ResourceOpening>,
    ai_calendar: Arc<ai::Calendar>,
    technology_catalog: Arc<tech::TechnologyCatalog>,
    administrative_opening: Arc<AdministrativeOpening>,
    organization_directory: Arc<OrganizationDirectory>,
    world: Arc<WorldSources>,
    population_assets: OpeningAssets,
    archived_population_worlds: BTreeMap<u32, std::sync::OnceLock<Arc<WorldSources>>>,
    populations: BTreeMap<String, u64>,
    market_opening_population: BTreeMap<String, u64>,
    historical_population: Arc<HistoricalOpening>,
    markets: Arc<MarketInputs>,
    residents: BTreeMap<String, i64>,
    opening_people: BTreeMap<String, Arc<OpeningPerson>>,
    opening_place_names: BTreeMap<String, String>,
    opening_sites: BTreeMap<String, Vec<OpeningSite>>,
    opening_cash: i64,
    work: Arc<WorkOpening>,
    enterprise_opening: Arc<EnterpriseOpening>,
    activities: Arc<OpeningActivities>,
}

#[derive(Clone)]
pub struct WorldSources {
    pub(crate) historical_population: Option<Arc<HistoricalOpening>>,
    polities: BTreeMap<String, Polity>,
    places: BTreeMap<String, Place>,
    routes: BTreeMap<String, Route>,
    place_population_units: BTreeMap<String, String>,
    dated_place_jurisdictions: BTreeMap<String, String>,
    polity_population_bindings: BTreeMap<String, String>,
    population_name_aliases: BTreeMap<String, String>,
    population_income: BTreeMap<String, u64>,
    people: BTreeMap<String, OpeningPerson>,
    regimental_opening_stations: BTreeMap<String, Vec<RegimentalOpeningStation>>,
}

/// The regiment's central station at the 1900 opening. Detached units can be elsewhere.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegimentalOpeningStation {
    pub regiment_id: String,
    pub name: String,
    pub name_zh: String,
    pub polity_id: String,
    pub place_id: String,
    pub source: String,
    pub source_url: String,
}

pub struct InitialWorld {
    district_resources: Arc<crate::formal_macro::resources::ResourceOpening>,
    ai_calendar: Arc<ai::Calendar>,
    technology: tech::TechnologySystem,
    administrative_opening: Arc<AdministrativeOpening>,
    administrative_state: Arc<AdminStateTable>,
    administrative_markets: Option<BTreeMap<AdminId, Arc<MarketStatus>>>,
    administrative_market_book: Option<administration::MarketBook>,
    organization_directory: Arc<OrganizationDirectory>,
    organization_members: OrganizationMembers,
    regime: regime::RegimeState,
    diplomacy: organization_diplomacy::Diplomacy,
    finance: finance::Finance,
    historical_events: events::EventBook,
    dynamic_crises: dynamic_crises::CrisisBook,
    character_actions: character_actions::CharacterActions,
    runtime_organizations: BTreeMap<String, organization_registration::Organization>,
    activity: OrganizationActivity,
    counters: CounterBook,
    sources: Arc<WorldSources>,
    pub(crate) player: String,
    player_origin: Arc<OpeningPerson>,
    opening_source: String,
    opening_appointment: Option<String>,
    opening_avatar_pool: Option<String>,
    avatar_office: Option<organization_registration::Organization>,
    identities: BTreeMap<String, formal_character::Identity>,
    runtime_people: BTreeMap<String, RuntimePerson>,
    clock: GameClock,
    pub(crate) population: Population,
    macro_economy: MacroEconomy,
    character: CharacterOutput,
    ledger: Ledger,
    pub(crate) holdings: BTreeMap<String, BTreeMap<String, PersonalHolding>>,
    next_living_record: u64,
    settled_purchase_requests: BTreeMap<String, BTreeSet<String>>,
    work_opening: Arc<WorkOpening>,
    work: WorkState,
    wages: WageClaims,
    enterprise_opening: Arc<EnterpriseOpening>,
    enterprises: Enterprises,
    pub(crate) livelihood: Livelihood,
    pub(crate) households: Households,
    homes: BTreeMap<String, String>,
    service: ServiceRoster,
    activities: Arc<OpeningActivities>,
    player_day: PlayerDay,
    transport: Operations,
    travel: travel_live::TravelState,
    migration: migration::MigrationState,
    freight: freight::FreightBook,
    land_battle: Option<WorldLandBattle>,
    armies: army::ArmyBook,
    navy: navy::NavyBook,
    land_battle_history: Vec<WorldLandBattle>,
    parcel_revision: u64,
}

#[derive(Serialize)]
pub struct ResidentAgeAvailability {
    pub population_total: u64,
    pub youngest: u16,
    pub oldest: u16,
    pub anonymous: AgeRangeCoverage,
    pub anonymous_outside_active_service: AgeRangeCoverage,
    pub named_in_age_range: u64,
    pub named_in_age_range_eligible_for_civilian_work: u64,
    pub named_in_age_range_in_active_service: u64,
    pub named_in_active_service_all_ages: u64,
    pub anonymous_in_active_service_all_ages: u64,
}

pub struct Consumption {
    pub record_id: String,
    pub effective_minute: i64,
    pub allocations: Vec<ConsumptionAllocation>,
}

impl InitialWorld {
    pub fn goods_held(&self) -> impl Iterator<Item = (&str, i64, bool)> {
        self.holdings.get(&self.player).into_iter().flatten().filter_map(|(good, holding)| {
            let available = holding.available();
            (available > 0).then_some((good.as_str(), available, self.macro_economy.is_consumable(good)))
        })
    }

    pub fn player_market_unit(&self) -> Option<&str> {
        self.market_unit_for_person(&self.player).or_else(|| self.population_unit_at(&self.player().place_id))
            .or_else(||self.domestic_market()).filter(|id|self.macro_economy.markets().contains_key(*id))
    }

    pub(crate) fn named_people(&self) -> impl Iterator<Item = &str> {
        self.identities.keys().map(String::as_str).filter(|person| self.population.unit_for_person(person).is_some())
    }

    pub fn current_place(&self, person: &str) -> Option<&str> {
        self.population.unit_for_person(person)?;
        self.present_at(person, &self.person(person)?.place_id)
    }

    pub fn player_current_place(&self) -> Option<&str> { self.current_place(&self.player) }

    pub fn player_home(&self) -> &str {
        self.person_home(&self.player).unwrap_or(&self.player().place_id)
    }

    pub fn person_home(&self, person: &str) -> Option<&str> {
        self.population.unit_for_person(person)?;
        self.homes.get(person).map(String::as_str).or_else(|| self.person(person).map(|row| row.place_id.as_str()))
    }

    pub fn transport(&self) -> &TransportNetwork { self.transport.network() }

    pub fn transport_stop_for_reservation(&self, reservation: u64) -> Option<&str> { self.transport.held(reservation) }
    pub fn occupied_transport_units(&self, segment: &str) -> u32 { self.transport.occupied_units(segment) }

    pub fn transport_service_capacity(&self, segment: &str, from: &str) -> Option<crate::transport::operations::ServiceCapacity> {
        self.transport.service_capacity(segment, from)
    }

    /// Apply a route-availability event from the world. In-progress trips retain their committed arrival.
    pub fn set_segment_access(&mut self, route: &str, open: bool, capacity: u32) -> io::Result<()> {
        self.transport.set_access(route, open, capacity)?;
        self.refresh_administrative_markets();
        Ok(())
    }

    pub fn apply_segment_availability(&mut self, route: &str, access: crate::transport::SegmentAvailability) -> io::Result<()> {
        self.transport.apply_access(route, access)?;
        self.refresh_administrative_markets();
        Ok(())
    }

    pub fn market_unit_for_person(&self, person: &str) -> Option<&str> {
        self.population_unit_at(self.current_place(person)?)
    }

    pub fn market_unit_for_population(&self, unit: &str) -> Option<&str> {
        let parent = self.population.parent_unit(unit)?;
        self.macro_economy.markets().contains_key(parent).then_some(parent)
    }

    pub fn market_unit_at(&self, place: &str) -> Option<&str> {
        self.population_unit_at(place)
    }

    pub fn population_unit_at(&self, place: &str) -> Option<&str> {
        let network = self.transport.network();
        let market = self.sources.population_unit_at(place)
            .or_else(|| network.unit_at(place))
            .or_else(|| self.population.parent_unit(self.population.partition_at(place)?))?;
        self.macro_economy.markets().get_key_value(market).map(|(id, _)| id.as_str())
    }

    /// An administrative parent can record a residence when its opening has an exclusive pool.
    pub fn residence_unit_at(&self, place: &str) -> Option<&str> {
        if let Some(pool) = 