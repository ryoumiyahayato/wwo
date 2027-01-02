use crate::administrative::{AdminId, DistrictMarketQuote, MarketLevel, MarketScope};
use crate::diagnostics::Diagnostic;
use crate::formal_clock::MINUTES_PER_DAY;
use crate::formal_population::households::NeedPeriod;
use crate::transport::NodeKind;
use rayon::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

use super::InitialWorld;
use crate::formal_bootstrap::MarketLayout;
use super::super::bulk_trade::TradePolicy;

mod alignment;
mod clichy;
mod rangoon;
mod langkat;
mod assam;
mod amazon;
pub(super) const BRANDAN_HUB: &str = langkat::PLACE;
pub(super) use rangoon::stock_market as burma_stock_market;

#[derive(serde::Deserialize)]
struct MarketPlan {
    capital_units: BTreeSet<String>,
    stations_only: BTreeSet<String>,
    promoted: BTreeSet<String>,
}

static PLAN: std::sync::LazyLock<MarketPlan> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../../data/formal/build495/markets.json"))
        .expect("opening market plan")
});

#[derive(serde::Deserialize)]
struct City {
    market_id: String,
    city: String,
    tier: u8,
}

static CITIES: std::sync::LazyLock<BTreeMap<String, City>> = std::sync::LazyLock::new(|| {
    let rows: Vec<City> = serde_json::from_str(include_str!(
        "../../../../../data/formal/build494/market.json"
    )).expect("historical market tiers");
    rows.into_iter().filter_map(|row| {
        let place = row.market_id.strip_prefix("market:center:")?;
        if PLAN.stations_only.contains(place) { return None; }
        Some((place.to_owned(), row))
    }).collect()
});

// Tier is a city's reach, distinct from the district's MarketLevel.
pub(crate) fn market_tier(center: &str) -> Option<u8> {
    let place = center.strip_prefix("market:center:")?;
    if PLAN.promoted.contains(place) { return Some(1); }
    if PLAN.stations_only.contains(place) { return None; }
    if let Some(unit) = place.strip_prefix("hub:").and_then(|s| s.split_once(':')).map(|p| p.0) {
        if PLAN.capital_units.contains(unit) { return Some(1); }
    }
    CITIES.get(place).map(|row| row.tier)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CommercialIdentity {
    center_aliases: BTreeMap<String, String>,
    market_coordinates: BTreeMap<String, [f64; 2]>,
}

fn commercial_identity() -> &'static CommercialIdentity {
    static IDENTITIES: OnceLock<CommercialIdentity> = OnceLock::new();
    IDENTITIES.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../../data/formal/commercial_market_identity_1900.json"
        ))
        .expect("checked commercial market identities")
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CommercialCity {
    id: String,
    name_zh: String,
    polity: String,
    lon_lat: [f64; 2],
    transport_v2_node: Option<String>,
    market_place: String,
}

fn commercial_cities() -> &'static [CommercialCity] {
    static CITIES: OnceLock<Vec<CommercialCity>> = OnceLock::new();
    CITIES.get_or_init(|| {
        let cities: Vec<CommercialCity> = serde_json::from_str(include_str!(
            "../../../../../data/formal/commercial_cities_wave1_1900.json"
        )).expect("checked opening commercial city list");
        let mut ids = BTreeSet::new();
        let mut terminals = BTreeSet::new();
        let network = crate::transport_v2::commercial_network();
        let mut endpoints = BTreeSet::new();
        for city in &cities {
            let [lon, lat] = city.lon_lat;
            assert!(ids.insert(&city.id) && !city.name_zh.is_empty());
            assert!((-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat));
            assert!(terminals.insert(&city.market_place));
            if let Some(endpoint) = &city.transport_v2_node {
                assert!(endpoints.insert(endpoint), "duplicate commercial endpoint {endpoint}");
                assert_eq!(network.endpoint(endpoint), Some(city.lon_lat),
                    "commercial endpoint {endpoint} must match an operating corridor");
            }
        }
        cities
    })
}

impl MarketLayout {
    pub(crate) fn centers(self) -> impl Iterator<Item = String> {
        commercial_cities().iter().filter(move |city| self.connects(city))
            .map(|city| format!("market:center:{}", city.market_place))
    }

    // Select only a known opening. The restored local and quote books must
    // still match its entire address set, including non-commercial markets.
    pub(crate) fn from_centers(contains: impl Fn(&str) -> bool) -> Self {
        if !Self::COMMERCIAL_CENTERS.into_iter().all(&contains) {
            Self::Legacy
        } else if Self::Wave1.centers().all(|id| contains(&id)) {
            Self::Wave1
        } else {
            Self::Commercial
        }
    }

    fn connects(self, city: &CommercialCity) -> bool {
        city.transport_v2_node.is_some() && match self {
            Self::Legacy => false,
            Self::Commercial => Self::COMMERCIAL_CENTERS.iter()
                .any(|id| id.strip_prefix("market:center:") == Some(city.market_place.as_str())),
            Self::Wave1 => true,
        }
    }
}

pub(super) fn market_coordinates(world: &InitialWorld, place: &str) -> Option<[f64; 2]> {
    if world.economic_opening.industry_assam() && place == assam::PLACE {
        // geonames:1263532 locates the town only, not its historic population.
        return Some([95.66796, 27.28482]);
    }
    if world.economic_opening.industry_works() && place == langkat::PLACE {
        return Some([98.2782, 4.0238]);
    }
    if matches!(world.market_layout, MarketLayout::Legacy) {
        return world.place_coordinates(place);
    }
    commercial_identity().market_coordinates.get(place).copied()
        .or_else(|| commercial_cities().iter()
            .find(|city| city.market_place == place && world.market_layout.connects(city))
            .map(|city| city.lon_lat))
        .or_else(|| world.place_coordinates(place))
}

fn market_center<'a>(world: &InitialWorld, place: &'a str, unit: &str) -> &'a str {
    if matches!(world.market_layout, MarketLayout::Legacy) {
        return place;
    }
    let Some(hub) = commercial_identity().center_aliases.get(place) else { return place; };
    let network = world.transport.network();
    if network.routing_node(place) == Some(hub.as_str()) && network.unit_at(hub) == Some(unit) {
        hub
    } else {
        place
    }
}

type Stamp = (i64, usize, u64, u64, u64, u64, u64, usize);

#[derive(Clone, Default)]
pub struct MarketPopulation {
    pub residents: u64,
    pub(in crate::formal_bootstrap) urban_residents: u64,
    pub district_residents: BTreeMap<AdminId, u64>,
    pub(in crate::formal_bootstrap) district_urban_residents: BTreeMap<AdminId, u64>,
    pub(in crate::formal_bootstrap) classes: [u64; 5],
    pub(in crate::formal_bootstrap) background: u64,
    pub(in crate::formal_bootstrap) indies_lamp_background: [u64; 2],
    pub annual_civilian_labor_hours: u64,
    pub(in crate::formal_bootstrap) district_hours: BTreeMap<AdminId,u64>,
    pub worked_hours_last_day: f64,
    pub disposable_income_centimes_last_day: f64,
    pub nutrition_bp: u16,
    pub basic_needs_fulfilled_bp: u16,
    pub cumulative_famine_deaths: u64,
    pub pending_arrivals: u64,
    pub pending_departures: u64,
    pub(in crate::formal_bootstrap) household_demand: BTreeMap<&'static str, f64>,
    pub(in crate::formal_bootstrap) connected_dwellings: Option<u64>,
    clichy_present: Option<[u64; 5]>,
}

impl MarketPopulation {
    pub(in crate::formal_bootstrap) fn connected_power(&self, potential: f64, people: f64) -> f64 {
        use crate::formal_population::households::{
            ANNUAL_POWER_MWH_PER_PERSON, DEMAND_YEAR_DAYS, URBAN_HOUSEHOLD_SIZE,
        };
        if let Some(served) = self.clichy_class_coverage(people) {
            let nominal = (self.connected_dwellings.unwrap_or_default() as f64 * URBAN_HOUSEHOLD_SIZE).min(people);
            if nominal <= 0. { return 0.; }
            // Cap the original basket before removing unserved class shares.
            let original = potential.min(nominal * ANNUAL_POWER_MWH_PER_PERSON / DEMAND_YEAR_DAYS);
            return original * (served.into_iter().sum::<f64>() / nominal).min(1.);
        }
        self.connected_dwellings.map_or(potential, |homes| potential.min(
            homes as f64 * URBAN_HOUSEHOLD_SIZE * ANNUAL_POWER_MWH_PER_PERSON / DEMAND_YEAR_DAYS))
    }
}

#[derive(Clone)]
pub(in crate::formal_bootstrap) struct Node {
    pub(in crate::formal_bootstrap) unit: String,
    pub(in crate::formal_bootstrap) population: MarketPopulation,
    pub(in crate::formal_bootstrap) resources: crate::formal_macro::resources::CatchmentSlots,
    pub(in crate::formal_bootstrap) quotes: BTreeMap<String, Arc<DistrictMarketQuote>>,
    pub(in crate::formal_bootstrap) index: Option<i64>,
}

impl Node {
    fn new(unit: &str) -> Self {
        Self {
            unit: unit.into(),
            population: MarketPopulation::default(),
            resources: Arc::default(),
            quotes: BTreeMap::new(),
            index: None,
        }
    }
}

pub(super) const KHARKOV: &str = "hub:russian_empire:kharkov";
pub(super) const YUZOVKA: &str = "hub:russian_empire:yuzovka";
const KHARKOV_MARKET: &str = "market:center:hub:russian_empire:kharkov";
const YUZOVKA_MARKET: &str = "market:center:hub:russian_empire:yuzovka";

struct CityShare {
    hub: &'static str,
    market: &'static str,
    pool: &'static str,
    point: [f64; 2],
    city: u64,
    province: u64,
    firms: &'static [&'static str],
}

// 1897 city/province weights within existing labor accounts. The Yuzovka
// location is a town warehouse proxy, distinct from the public Yuzovo station.
const DONBAS_CITIES: [CityShare; 2] = [
    CityShare { hub: KHARKOV, market: KHARKOV_MARKET, pool: "administrative_region:ristat_province_52",
        point: [36.230384, 49.9935], city: 173_989, province: 2_492_316,
        firms: &["firm:kharkov_locomotive"] },
    CityShare { hub: YUZOVKA, market: YUZOVKA_MARKET, pool: "administrative_region:ristat_province_54",
        point: [37.80224, 48.023], city: 28_076, province: 2_113_674,
        firms: &["firm:new_russia_yuzovka", "firm:bosse_gennefeld"] },
];

impl CityShare {
    fn split(&self, world: &InitialWorld, primary: &BTreeMap<String, String>,
        shares: &BTreeMap<String, Vec<(String, u64)>>) -> Option<Vec<(String, u64)>> {
        world.population.resident_pool(self.pool)?;
        if world.market_unit_for_population(self.pool) != Some("russian_empire")
            || world.population.admitted_opening(self.pool)?.population_value == 0
            || world.transport.freight_terminal(self.hub) != Some(self.hub)
            || world.transport.freight_unit(self.hub) != Some("russian_empire")
            || world.transport.freight_station(self.hub).is_none()
            || world.transport.network().node_coordinates(self.hub) != Some(self.point)
        { return None; }
        let mut row = shares.get(self.pool).cloned().unwrap_or(vec![(primary.get(self.pool)?.clone(), 1)]);
        let total = row.iter().try_fold(0u64, |sum, (_, w)| sum.checked_add(*w))?;
        if total == 0 || row.iter().any(|(id, _)| id == self.market) { return None; }
        total.checked_mul(self.province)?;
        for (_, weight) in &mut row { *weight *= self.province - self.city; }
        row.insert(0, (self.market.into(), total * self.city));
        Some(row)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn donbas_markets_bound(&self) -> bool {
        let Some(book) = self.administrative_market_book() else { return false };
        DONBAS_CITIES.iter().all(|city| {
            book.pool_shares.get(city.pool).and_then(|r| r.first())
                .is_some_and(|(id, w)| id == city.market && *w > 0)
                && self.stock_center("russian_empire", city.hub) == city.market
                && self.macro_economy.local.get(city.market).is_some_and(|m| m.unit == "russian_empire")
                && city.firms.iter().all(|&firm| self.enterprise_opening.industry.get(firm)
                    .is_some_and(|plant| plant.labor_pool == city.pool && self.credit_center(plant).is_ok_and(|id| id == city.market)))
        })
    }
}

pub(super) const CHEMNITZ_HUB: &str = "hub:german_empire:chemnitz";
const CHEMNITZ_MARKET: &str = "market:center:hub:german_empire:chemnitz";
const SAXONY: &str = "administrative_region:germany_sachsen";

// Before the 1900 annexations, use the city's 1895 share of the same census.
// The existing Saxon account and the relative weights of other markets stay intact.
fn chemnitz_shares(world: &InitialWorld, primary: &BTreeMap<String, String>,
    shares: &BTreeMap<String, Vec<(String, u64)>>) -> Option<Vec<(String, u64)>> {
    world.population.resident_pool(SAXONY)?;
    let network = world.transport.network();
    let rail = network.segment("rail:de:leipzig_chemnitz")?;
    if world.market_unit_for_population(SAXONY) != Some("german_empire")
        || world.population.admitted_opening(SAXONY)?.population_value == 0
        || world.transport.freight_terminal(CHEMNITZ_HUB) != Some(CHEMNITZ_HUB)
        || world.transport.freight_unit(CHEMNITZ_HUB) != Some("german_empire")
        || world.transport.freight_station(CHEMNITZ_HUB).is_none()
        || network.node_coordinates(CHEMNITZ_HUB) != Some([12.91667, 50.83333])
        || rail.mode != crate::transport::TransportMode::Rail
        || (rail.from != CHEMNITZ_HUB && rail.to != CHEMNITZ_HUB)
    { return None; }
    let mut row = shares.get(SAXONY).cloned().unwrap_or(vec![(primary.get(SAXONY)?.clone(), 1)]);
    let total = row.iter().try_fold(0u64, |sum, (_, w)| sum.checked_add(*w))?;
    if total == 0 || row.iter().any(|(id, _)| id == CHEMNITZ_MARKET) { return None; }
    const CITY: u64 = 161_017;
    const KINGDOM: u64 = 3_787_688;
    total.checked_mul(KINGDOM)?;
    for (_, weight) in &mut row { *weight *= KINGDOM - CITY; }
    row.insert(0, (CHEMNITZ_MARKET.into(), total * CITY));
    Some(row)
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn chemnitz_market_bound(&self) -> bool {
        let Some(book) = self.administrative_market_book() else { return false };
        let Some(plant) = self.enterprise_opening.industry.get("firm:hartmann_chemnitz") else { return false };
        plant.chemnitz_site() && self.credit_center(plant).is_ok_and(|id| id == CHEMNITZ_MARKET)
            && book.pool_shares.get(SAXONY).and_then(|row| row.first())
                .is_some_and(|(id, weight)| id == CHEMNITZ_MARKET && *weight > 0)
            && self.macro_economy.local.get(CHEMNITZ_MARKET).is_some_and(|m| m.unit == "german_empire")
            && self.stock_center("german_empire", CHEMNITZ_HUB) == CHEMNITZ_MARKET
    }
}

pub(super) const BATUM_HUB: &str = "hub:russian_empire:batumi";
const BATUM_MARKET: &str = "market:center:hub:russian_empire:batumi";
const KUTAIS: &str = "administrative_region:ristat_province_62";

// The 1897 city observation is nested in the provincial observation.
// Keep the census account and all rural catchments, including their relative
// weights. Only the existing anonymous resident projection can be split.
fn batum_shares(world: &InitialWorld, primary: &BTreeMap<String, String>,
    shares: &BTreeMap<String, Vec<(String, u64)>>) -> Option<(&'static str, Vec<(String, u64)>)> {
    let pool = "ru1897_66";
    world.population.resident_pool(pool)?;
    let district = *world.district_resources.by_region.get("administrative_region:ristat_district_570")?;
    if world.population.resident_pool(KUTAIS).is_some() || world.market_unit_for_population(pool) != Some("russian_empire")
        || world.population.admitted_opening(pool)?.population_value == 0
        || district.index() != 933 || world.district_resources.districts.get(&district)?.parent.as_deref() != Some(KUTAIS)
        || world.transport.freight_terminal(BATUM_HUB) != Some(BATUM_HUB)
        || world.transport.freight_unit(BATUM_HUB) != Some("russian_empire")
        || world.transport.freight_station(BATUM_HUB).is_none()
        || world.transport.network().node_coordinates(BATUM_HUB) != Some([41.6306, 41.64077])
    { return None; }
    let mut row = shares.get(pool).cloned().unwrap_or(vec![(primary.get(pool)?.clone(), 1)]);
    let total = row.iter().try_fold(0u64, |n, (_, w)| n.checked_add(*w))?;
    if total == 0 || row.iter().any(|(id, _)| id == BATUM_MARKET) { return None; }
    const CITY: u64 = 28_508;
    const PROVINCE: u64 = 1_058_241;
    total.checked_mul(PROVINCE)?;
    for (_, w) in &mut row { *w *= PROVINCE - CITY; }
    row.insert(0, (BATUM_MARKET.into(), total * CITY));
    Some((pool, row))
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn batum_market_bound(&self) -> bool {
        let Some(book) = self.administrative_market_book() else { return false };
        book.pool_shares.get("ru1897_66").and_then(|row| row.first()).is_some_and(|(id, _)| id == BATUM_MARKET)
            && book.nodes.get(BATUM_MARKET).is_some_and(|m| m.unit == "russian_empire")
            && self.macro_economy.local.get(BATUM_MARKET).is_some_and(|m| m.unit == "russian_empire")
            && self.stock_center("russian_empire", BATUM_HUB) == BATUM_MARKET
            && self.macro_economy.pooled_bunker_market(&self.transport, BATUM_HUB)
                .is_some_and(|(_, center)| center == BATUM_MARKET)
    }
}

const BAKU_POOL: &str = "administrative_region:ristat_province_67";
const BAKU_MARKET: &str = "market:center:place:baku";

#[derive(Clone)]
pub(in crate::formal_bootstrap) struct MarketBook {
    baku_rail: bool,
    donbas_rail: bool,
    pub(in crate::formal_bootstrap) districts: BTreeMap<AdminId, (String, Arc<MarketScope>)>,
    pub(in crate::formal_bootstrap) center_districts: BTreeMap<String, Vec<AdminId>>,
    pub(in crate::formal_bootstrap) nodes: BTreeMap<String, Node>,
    // Read-only sources for districts with no published local quote.
    // A commercial center is never substituted for a local stock owner.
    main_centers: BTreeMap<String, Vec<String>>,
    pub(in crate::formal_bootstrap) resource_centers: BTreeMap<AdminId,String>,
    pub(super) readable: BTreeSet<String>,
    pub(super) domestic_prices: BTreeMap<String, i64>,
    pub(in crate::formal_bootstrap) pool_markets: BTreeMap<String, String>,
    // Only pools whose projected main market differs from their original account.
    settlement_centers: BTreeMap<String, String>,
    // Only broad census pools have multiple shares. Original pool IDs remain
    // authoritative for named residents, migration, cohorts and native saves.
    pool_shares: BTreeMap<String, Vec<(String, u64)>>,
    pool_districts: BTreeMap<String,AdminId>,
    district_shares: alignment::DistrictShares,
    population_stamp: Option<(i64, bool, bool, usize, u64, u64)>,
    stamp: Option<Stamp>,
    arrivals: usize,
    policy: Arc<TradePolicy>,
    // Retain the quote book's stamp separately. A treaty change does
    // not make yesterday's quantities current.
    policy_stamp: Option<(i64, u64, u64, usize)>,
    transport_restricted: bool,
    pub(super) quote_view: Option<(String, i64)>,
}

#[derive(Clone, Copy)]
struct Center<'a> {
    place: &'a str,
    point: [f64; 2],
    city: bool,
}

/// Dated market registry entry. A missing V2 endpoint does not imply that
/// the city lacks historical transport; it means this catalogue cannot dispatch it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CommercialMarketSite {
    pub name_zh: &'static str,
    pub polity: &'static str,
    pub place: &'static str,
    pub lon_lat: [f64; 2],
    pub connected: bool,
}

impl InitialWorld {
    /// The retail ledger belongs to a catchment, not to each district within it.
    /// Return only exact unions of entire market catchments. Use all possible
    /// contributing pools, not this instant's post-migration headcounts.
    pub(crate) fn population_receipt_centers(&self, scope: Option<&str>) -> Option<Vec<&str>> {
        let market = &self.macro_economy.local;
        let Some(scope) = scope else { return Some(market.keys().map(String::as_str).collect()); };
        let book = self.administrative_market_book()?;
        if self.population.totals().contains_key(scope) {
            let centers: Vec<_> = market.iter().filter(|(_, node)| node.unit == scope)
                .map(|(id, _)| id.as_str()).collect();
            return (!centers.is_empty()).then_some(centers);
        }
        let mut catchments = BTreeMap::<&str, u8>::new();
        for (pool, primary) in &book.pool_markets {
            let flag = if self.population.pool_in_scope(pool, scope) { 1 } else { 2 };
            for (center, _) in book.portions(pool, primary, 0) {
                *catchments.entry(center).or_default() |= flag;
            }
        }
        if catchments.values().any(|&flag| flag == 3) { return None; }
        let centers: Vec<_> = catchments.into_iter().filter_map(|(center, flag)|
            (flag == 1).then_some(center)).collect();
        (!centers.is_empty()).then_some(centers)
    }

    /// Currently assigned resident headcounts in registered districts of an
    /// opening population unit. These are operating counts, not census-source
    /// rows; an observed pool with only a broad scope may still be absent.
    pub fn resident_counts_by_district(&self, unit: &str) -> Option<BTreeMap<AdminId, u64>> {
        self.population.totals().get(unit)?;
        let mut counts = BTreeMap::new();
        for node in self.administrative_market_book()?.nodes.values().filter(|n| n.unit == unit) {
            for (&id, &n) in &node.population.district_residents {
                *counts.entry(id).or_default() += n;
            }
        }
        Some(counts)
    }

    pub fn commercial_market_sites(&self) -> impl Iterator<Item = CommercialMarketSite> {
        let layout = self.market_layout;
        commercial_cities().iter().map(move |city| CommercialMarketSite {
            name_zh: &city.name_zh,
            polity: &city.polity,
            place: &city.market_place,
            lon_lat: city.lon_lat,
            connected: layout.connects(city),
        })
    }

    /// Resolve two registered market addresses by distance. Route.ports lists
    /// water and rail terminals. This lookup issues no freight or payments.
    pub fn commercial_market_v2_route(&self, from: &str, to: &str)
        -> Option<wwo_sim::maritime_backhaul::Route>
    {
        let endpoint = |market: &str| {
            self.macro_economy.local.get(market)?;
            let place = market.strip_prefix("market:center:")?;
            commercial_cities().iter()
                .find(|city| city.market_place == place && self.market_layout.connects(city))?
                .transport_v2_node.as_deref()
        };
        crate::transport_v2::commercial_network().route(endpoint(from)?, endpoint(to)?)
    }


    /// Administrative place membership records geography. Only a declared
    /// economic binding requires a market.
    pub(in crate::formal_bootstrap) fn opening_market_reference_diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        let opening = &self.administrative_opening;
        let network = self.transport.network();
        for (place, &id) in &opening.places {
            let record = opening.region_id(id).map(str::to_owned)
                .unwrap_or_else(|| format!("admin:{}", id.index()));
            let field = format!("administrative_places[{place}]");
            let registered = self.sources.places().contains_key(place)
                || network.node(place).is_some() || network.routing_node(place).is_some()
                || self.organization_directory.office_seats.contains_key(place.as_str());
            if !registered {
                diagnostics.push(Diagnostic::error(
                    "ADMIN_PLACE_MISSING", "administrative.markets", "bootstrap.markets",
                    "政区显式地点无法归入正式市场；市场中心与人口归属受影响", "显式地点 ID 未在正式地点或交通节点登记",
                ).with_record(record).with_field(field).with_dependency(place));
                continue;
            }
            if let Some(unit) = self.declared_market_unit_at(place)
                .filter(|unit| !self.macro_economy.markets().contains_key(*unit)) {
                diagnostics.push(Diagnostic::error(
                    "ADMIN_PLACE_MARKET_MISSING", "administrative.markets", "bootstrap.markets",
                    "政区显式地点缺少正式市场；不能建立市场中心与交易归属", "已登记地点引用的市场不存在或市场归属未登记",
                ).with_record(record).with_field(format!("{field}.market")).with_dependency(unit));
            }
        }
        let market_ids: BTreeSet<_> = self.macro_economy.markets().values().map(|market| market.id.as_str())
            .chain(self.macro_economy.local.keys().map(String::as_str)).collect();
        for &id in opening.market_regions.keys() {
            let Some(market) = opening.initial.get(id).and_then(|state| state.market_id.as_deref()) else { continue; };
            if !market_ids.contains(market) {
                diagnostics.push(Diagnostic::error(
                    "ADMIN_MARKET_MISSING", "administrative.markets", "bootstrap.markets",
                    "政区显式市场引用失效；交易与价格归属不可用", "market_id 未在已装配的正式市场登记",
                ).with_record(opening.region_id(id).unwrap_or(market)).with_field("market_id").with_dependency(market));
            }
        }
        diagnostics
    }
}

impl MarketBook {
    pub(in crate::formal_bootstrap) fn main_centers<'a>(&'a self, market: &'a str)
        -> impl Iterator<Item = &'a str> + 'a
    {
        self.nodes.get(market).and_then(|node| self.main_centers.get(&node.unit))
            .into_iter().flatten().map(String::as_str).filter(move |&id| id != market)
    }

    pub(in crate::formal_bootstrap) fn plant_market(
        &self, plant: &crate::formal_enterprise::IndustrialPlant, domestic: &str,
    ) -> Option<&str> {
        if plant.assam_site() || plant.namdang_site() {
            return self.nodes.get(assam::CENTER).filter(|n| n.unit == plant.polity).map(|_| assam::CENTER);
        }
        if plant.langkat_site() {
            return self.nodes.get(langkat::CENTER).filter(|n| n.unit == plant.polity).map(|_| langkat::CENTER);
        }
        if plant.rangoon_site() {
            let center = rangoon::district_market(&plant.polity, plant.district_id)?;
            return self.nodes.get(center).filter(|n| n.unit == plant.polity).map(|_| center);
        }
        if self.donbas_rail {
            let market = match plant.registered_key() {
                "new_russia_yuzovka" | "bosse_gennefeld" => {
                    if !plant.donbas_site() || plant.district_id.index() != 867 { return None; }
                    Some(YUZOVKA_MARKET)
                }
                "kharkov_locomotive" => {
                    if !plant.kharkov_site() { return None; }
                    Some(KHARKOV_MARKET)
                }
                _ => None,
            };
            if let Some(id) = market {
                return self.nodes.get(id).filter(|n| n.unit == plant.polity).map(|_| id);
            }
        }
        if plant.registered_key() == "hartmann_chemnitz" {
            return (plant.chemnitz_site() && self.nodes.get(CHEMNITZ_MARKET).is_some_and(|n| n.unit == plant.polity))
                .then_some(CHEMNITZ_MARKET);
        }
        if plant.registered_key() == "baku_eisenschmidt" {
            return (self.baku_rail && plant.eisenschmidt_site()
                && self.nodes.get(BAKU_MARKET).is_some_and(|n| n.unit == plant.polity))
                .then(|| self.pool_markets.get(BAKU_POOL)).flatten()
                .map(String::as_str).filter(|&market| market == BAKU_MARKET);
        }
        if self.baku_rail && plant.registered_key() == "branobel" {
            return (plant.polity == "russian_empire" && plant.recipe == "oil_refinery"
                && plant.district == "modern_admin1_fallback:AZE-1689:russian_empire"
                && plant.labor_pool == BAKU_POOL && plant.site() == "site:branobel"
                && self.nodes.get(BAKU_MARKET).is_some_and(|n| n.unit == plant.polity))
                .then(|| self.pool_markets.get(BAKU_POOL)).flatten()
                .map(String::as_str).filter(|&market| market == BAKU_MARKET);
        }
        let same_polity = |id: &&String| self.nodes.get(*id).is_some_and(|node| node.unit == plant.polity);
        let district = self.districts.get(&plant.district_id).map(|(id, _)| id)
            .filter(same_polity).or_else(|| self.resource_centers.get(&plant.district_id).filter(same_polity));
        let workforce = self.pool_markets.get(&plant.labor_pool).filter(same_polity);
        if plant.requires_still_market() {
            // No separate rail terminal is registered here. Require the actual
            // Terek or Prahova workforce and the district counter to coincide.
            let center = workforce?;
            if center == BAKU_MARKET || self.resource_centers.get(&plant.district_id) != Some(center)
                || self.district_shares.get(&plant.labor_pool).is_some_and(|markets|
                    !markets.get(center).is_some_and(|rows| rows.iter().any(|&(id, n)| id == plant.district_id && n > 0))) {
                return None;
            }
            return Some(center.as_str());
        }
        // Use the same census market for the subscription and workshop.
        // Niigata's public counter does not include a private well's stock.
        if plant.newark_tools_site() || plant.kashiwazaki_site() {
            return workforce.map(String::as_str);
        }
        // A market-generated processor can have only a registered polity
        // fallback as its address. The atlas routes that entire polygon to a
        // nearby city, not necessarily the market that funds and staffs it.
        if plant.resource_lot().is_none() && plant.is_market_opening()
            && plant.district.strip_prefix("political_unit_fallback:") == Some(plant.polity.as_str())
        {
            return workforce.map(String::as_str);
        }
        // An unlocated industrial district can use the plant's registered
        // workforce market, rather than a domestic till without its workers.
        // Extraction remains tied to the resource catchment.
        if plant.resource_lot().is_none() && district.is_none_or(|id| id == domestic) {
            workforce.or(district).map(String::as_str)
        } else {
            district.or(workforce).map(String::as_str)
        }
    }

    pub(super) fn open(world: &InitialWorld) -> Self {
        Self::open_with_assam(world, world.economic_opening.industry_assam())
    }

    fn open_with_assam(world: &InitialWorld, transfer: bool) -> Self {
        let opening = &world.administrative_opening;
        let economy = world.macro_economy.markets();
        let network = world.transport.network();
        let slots = &world.district_resources.districts;
        let installed = !slots.is_empty() && slots.keys().all(|id| opening.market_regions.contains_key(id));
        let mut district_units = BTreeMap::<_, BTreeSet<_>>::new();
        let mut anchors = BTreeMap::<_, Vec<_>>::new();
        let mut local_anchors = BTreeMap::<_, Center<'_>>::new();
        let mut pool_districts = BTreeMap::<_, BTreeSet<_>>::new();
        for (place, &id) in &opening.places {
            let Some(unit) = world.market_unit_at(place) else {
                continue;
            };
            district_units.entry(id).or_default().insert(unit);
            if let Some(pool) = world
                .population
                .partition_at(place)
                .or_else(|| network.population_at(place).filter(|pool| *pool != unit))
            {
                pool_districts.entry(pool).or_default().insert(id);
            }
            // Removing a city must not promote a second, unlisted atlas
            // identity in the same polygon. Keep its census crosswalk above.
            if installed && !CITIES.contains_key(place) { continue; }
            let Some(point) = market_coordinates(world, place) else {
                continue;
            };
            let city = network
                .routing_node(place)
                .and_then(|node| network.node(node))
                .is_some_and(|node| node.kind == NodeKind::City);
            let center = Center { place: market_center(world, place, unit), point, city };
            anchors.entry(unit).or_default().push(center);
            let local = local_anchors.entry((id, unit)).or_insert(center);
            if (!center.city, center.place) < (!local.city, local.place) {
                *local = center;
            }
        }

        let mut nodes: BTreeMap<_, _> = economy
            .iter()
            .map(|(unit, market)| (market.id.clone(), Node::new(unit)))
            .collect();
        // Only existing operating V2 endpoints get a trade-facing address.
        for city in commercial_cities().iter().filter(|city| world.market_layout.connects(city)) {
            let Some(unit) = world.sources.polity_population_bindings().get(&city.polity) else { continue; };
            if economy.contains_key(unit) {
                let id = format!("market:center:{}", city.market_place);
                nodes.entry(id).or_insert_with(|| Node::new(unit));
            }
        }
        let mut districts = BTreeMap::new();
        let mut named_districts = BTreeMap::new();
        // The political crosswalk limits the catchment. A unique place binding
        // can provide the market unit when that crosswalk is absent.
        for (&id, region) in &opening.market_regions {
            let polity = opening
                .initial
                .get(id)
                .and_then(|state| state.legal_polity_id.as_deref())
                .or_else(|| region.market_polity())
                .filter(|id| world.sources.polity_population_bindings()
                    .contains_key(id.strip_prefix("state:").unwrap_or(id)))
                .or_else(|| world.district_resources.districts.get(&id).map(|slot| slot.polity.as_str()));
            let unit = polity
                .and_then(|id| {
                    world
                        .sources
                        .polity_population_bindings()
                        .get(id.strip_prefix("state:").unwrap_or(id))
                })
                .map(String::as_str)
                .or_else(|| {
                    district_units
                        .get(&id)
                        .filter(|units| units.len() == 1)?
                        .first()
                        .copied()
                });
            let Some(unit) = unit else {
                continue;
            };
            let Some(domestic) = economy.get(unit) else {
                continue;
            };
            let local = local_anchors.get(&(id, unit));
            let nearby = || {
                let point = bounds_center(region.bounds?)?;
                anchors.get(unit)?.iter().filter(|center| center.city)
                    .map(|center| (center, distance_order(point, center.point)))
                    .min_by(|(a, da), (b, db)| da.total_cmp(db).then(a.place.cmp(b.place)))
                    .map(|(center, _)| center)
            };
            let (center, level) = match local {
                Some(center) => (
                    Some(center),
                    if region.level == 2 {
                        MarketLevel::District
                    } else {
                        MarketLevel::Regional
                    },
                ),
                None => nearby().map_or((None, MarketLevel::Domestic), |center| {
                    (Some(center), MarketLevel::Regional)
                }),
            };
            let market_id = center.map_or_else(
                || domestic.id.clone(),
                |center| format!("market:center:{}", center.place),
            );
            nodes
                .entry(market_id.clone())
                .or_insert_with(|| Node::new(unit));
            let scope = MarketScope {
                level,
                center_place: center.map(|center| center.place.to_owned()),
                domestic_market_id: domestic.id.clone(),
            };
            districts.insert(id, (market_id, Arc::new(scope)));
            if let Some(region_id) = opening.region_id(id) {
                named_districts.insert(region_id, id);
            }
        }

        let mut pool_markets = BTreeMap::new();
        let mut census_districts = BTreeMap::new();
        for (pool, _) in world.population.resident_pools() {
            let Some(unit) = world.market_unit_for_population(pool) else {
                continue;
            };
            // Root balances with no finer census residence stay at the domestic market.
            let mapped = (pool != unit).then_some(pool).and_then(|pool| {
                named_districts.get(pool).copied().or_else(|| {
                    let ids = pool_districts.get(pool).filter(|ids| ids.len() == 1)?;
                    ids.first().copied()
                })
            });
            let district = world.district_resources.by_region.get(pool).copied().or(mapped);
            let market_for = |id: AdminId| {
                let (center, _) = districts.get(&id)?;
                (nodes[center].unit == unit).then(|| center.clone())
            };
            let mapped_market = mapped.and_then(market_for);
            let resource_market = district.and_then(market_for);
            let station = || {
                let route = network.routing_node(network.population_node(pool)?)?;
                (pool != unit && !route.starts_with("station:") && (!installed || CITIES.contains_key(route))
                    && network.node(route)?.kind == NodeKind::City && network.unit_at(route) == Some(unit))
                    .then(|| format!("market:center:{route}"))
            };
            let old_center = mapped_market.or_else(station);
            if let Some(id) = &old_center {
                // Old slots may own stock or paid shipments at this registered station.
                nodes.entry(id.clone()).or_insert_with(|| Node::new(unit));
            }
            let center = resource_market.or(old_center).or_else(|| {
                // Headless openings have district coordinates in the resource registry
                // even when the optional administrative atlas is absent. Bind both
                // the census workforce and the mine/farm to the same physical market.
                let slot = world.district_resources.districts.get(&district?)?;
                let nearest = anchors.get(unit)?.iter().filter(|c| c.city)
                    .map(|c| (c.place, distance_order(slot.point,c.point)))
                    .min_by(|a,b| a.1.total_cmp(&b.1))?;
                (nearest.1 <= 1_f64.to_radians().sin().powi(2))
                    .then(|| format!("market:center:{}", nearest.0))
            }).unwrap_or_else(|| economy[unit].id.clone());
            nodes.entry(center.clone()).or_insert_with(|| Node::new(unit));
            // One mapped city can anchor a whole census province. Its workforce
            // still lives throughout the province's subordinate districts.
            if let Some(id) = district.filter(|_| !world.district_resources.census_regions.contains(pool)) {
                census_districts.insert(pool.to_owned(), id);
            }
            pool_markets.insert(pool.to_owned(), center);
        }
        // Keep the legacy fallback for mapless openings and partial atlases:
        // an incomplete set of map districts cannot replace real coverage.
        let population_centers: BTreeSet<_> = pool_markets.values().cloned().collect();
        for (center, scope) in districts.values_mut() {
            if installed || population_centers.contains(center) {
                continue;
            }
            let domestic = &economy[&nodes[center].unit].id;
            if population_centers.contains(domestic) {
                *center = domestic.clone();
                *scope = Arc::new(MarketScope {
                    level: MarketLevel::Domestic,
                    center_place: None,
                    domestic_market_id: domestic.clone(),
                });
            }
        }
        let census_centers: BTreeMap<_,_> = census_districts.iter()
            .map(|(pool, &id)| (id, &pool_markets[pool])).collect();
        // Source-only openings can still resolve the nearby freight city from its
        // registered coordinates. Distant rural districts retain the area station.
        let mut cities = BTreeMap::<_,Vec<_>>::new();
        for (id, node) in &nodes {
            if !population_centers.contains(id) { continue; }
            if let Some(point) = id.strip_prefix("market:center:").and_then(|p| market_coordinates(world, p)) {
                cities.entry(node.unit.as_str()).or_default().push((id, point));
            }
        }
        let mut resource_centers = BTreeMap::new();
        let mut district_slots = BTreeMap::<String, Vec<_>>::new();
        for (&id, slot) in &world.district_resources.districts {
            let Some(unit) = world.sources.polity_population_bindings().get(&slot.polity) else { continue };
            let matches_unit = |center: &&String| nodes[*center].unit == *unit;
            let center = districts.get(&id).map(|(center, _)| center).filter(matches_unit).or_else(|| {
                // Headless worlds use the same geographic endowments at the district's
                // census or domestic market. Never assign an unlocated mine to a different polity.
                if let Some(center) = census_centers.get(&id).copied().filter(matches_unit) { return Some(center); }
                let region = opening.region_id(id);
                if let Some(center) = region.and_then(|r| pool_markets.get(r)).filter(matches_unit) { return Some(center); }
                if let Some(center) = slot.parent.as_deref().and_then(|r| pool_markets.get(r))
                    .filter(|c| nodes[*c].unit == *unit) {
                    return Some(center);
                }
                let nearby = cities.get(unit.as_str()).into_iter().flatten()
                    .map(|(id, point)| (*id, distance_order(slot.point, *point)))
                    .min_by(|a,b| a.1.total_cmp(&b.1));
                // Mapless catchments extend two degrees of great-circle distance from their center.
                nearby.filter(|(_,distance)| *distance <= 1_f64.to_radians().sin().powi(2))
                    .map(|(id,_)| id).or_else(|| Some(&economy.get(unit)?.id))
            });
            if let Some(center) = center { resource_centers.insert(id,center.clone()); district_slots.entry(center.clone()).or_default().push(Arc::clone(slot)); }
        }
        let mut pool_shares = BTreeMap::new();
        let mut district_shares = BTreeMap::new();
        let mut settlement_centers = BTreeMap::new();
        if installed {
            // A listed town remains a stock owner when its census leaf
            // happens to share the nearest district with a larger neighbour.
            for (place, row) in CITIES.iter() {
                let (unit, _) = row.city.split_once('/').expect("registered market unit");
                // Apply the same address rule as district anchors when filling the atlas.
                let center = market_center(world, place, unit);
                nodes.entry(format!("market:center:{center}")).or_insert_with(|| Node::new(unit));
            }
            for unit in &PLAN.capital_units {
                if let Some(place) = network.market_capital(unit).filter(|_| economy.contains_key(unit)) {
                    nodes.insert(format!("market:center:{place}"), Node::new(unit));
                }
            }
            (pool_shares, district_shares, settlement_centers) = alignment::align(world, &nodes, &mut districts, &mut resource_centers,
                &mut pool_markets, &mut census_districts);
        }
        if world.economic_opening.rangoon_opening() {
            rangoon::bind(world, &mut nodes, &mut pool_markets, &mut pool_shares, &mut census_districts,
                &mut district_shares, &mut resource_centers, &mut districts);
        }
        if world.economic_opening.industry_works() {
            // The opening guard rejects an incomplete binding.
            let _ = langkat::bind(world, installed, &mut nodes, &pool_markets, &mut pool_shares,
                &mut census_districts, &mut district_shares, &mut resource_centers, &mut districts);
        }
        if transfer {
            let _ = assam::bind(world, &mut nodes, &pool_markets, &mut pool_shares,
                &mut census_districts, &mut district_shares, &mut resource_centers, &mut districts);
        } else if world.economic_opening.industry_assam() {
            nodes.insert(assam::CENTER.into(), Node::new("cshapes_gw_750"));
        }
        if world.economic_opening.industry_amazon() {
            amazon::bind(world, transfer, &mut nodes, &mut pool_markets, &mut pool_shares,
                &mut census_districts, &mut district_shares, &mut resource_centers, &mut districts,
                &mut settlement_centers);
        }
        if installed || world.economic_opening.rangoon_opening() {
            district_slots.clear();
            for (&id, center) in &resource_centers {
                district_slots.entry(center.clone()).or_default().push(Arc::clone(&slots[&id]));
            }
        }
        // Bind only this existing labor account after atlas alignment. Keep
        // every census pool, district assignment and resource lot in place.
        let baku_rail = world.economic_opening.baku_rail();
        if baku_rail && world.market_unit_for_population(BAKU_POOL) == Some("russian_empire")
            && nodes.get(BAKU_MARKET).is_some_and(|n| n.unit == "russian_empire")
            && !district_shares.contains_key(BAKU_POOL)
        {
            if let Some(primary) = pool_markets.get_mut(BAKU_POOL) {
                *primary = BAKU_MARKET.to_owned();
                pool_shares.remove(BAKU_POOL);
                settlement_centers.remove(BAKU_POOL);
            }
        }
        if world.economic_opening.black_sea_opening() && !nodes.contains_key(BATUM_MARKET) {
            if let Some((pool, row)) = batum_shares(world, &pool_markets, &pool_shares) {
                nodes.insert(BATUM_MARKET.into(), Node::new("russian_empire"));
                pool_shares.insert(pool.into(), row);
            }
        }
        if world.economic_opening.chemnitz_opening() && !nodes.contains_key(CHEMNITZ_MARKET)
            && !district_shares.contains_key(SAXONY) {
            if let Some(row) = chemnitz_shares(world, &pool_markets, &pool_shares) {
                nodes.insert(CHEMNITZ_MARKET.into(), Node::new("german_empire"));
                pool_shares.insert(SAXONY.into(), row);
            }
        }
        let donbas_rail = world.economic_opening.donbas_rail();
        if donbas_rail {
            for city in &DONBAS_CITIES {
                if nodes.contains_key(city.market) || district_shares.contains_key(city.pool) { continue; }
                if let Some(row) = city.split(world, &pool_markets, &pool_shares) {
                    nodes.insert(city.market.into(), Node::new("russian_empire"));
                    pool_shares.insert(city.pool.into(), row);
                }
            }
        }
        for (center, resources) in district_slots {
            let node=nodes.get_mut(&center).expect("district resource market");
            let mut catchment:crate::formal_macro::resources::Catchment=resources.into();
            catchment.named_oil_only = (world.economic_opening.industry_works() && center == langkat::CENTER)
                || world.economic_opening.industry_assam() && center == assam::CENTER
                || world.economic_opening.rangoon_opening()
                && center.strip_prefix("market:center:").is_some_and(|place|
                    rangoon::stock_market(&node.unit, place) == Some(center.as_str()));
            let place=center.strip_prefix("market:center:").or_else(||network.market_capital(&node.unit));
            catchment.locate_hub(place.and_then(|p|market_coordinates(world,p)),place.and_then(|p|network.routing_node(p)),
                |from,to| opening.land_segment(from,to).unwrap_or(false));
            if world.economic_opening.industry_namdang() && center == assam::CENTER {
                let pit = crate::formal_macro::assam::lease::COLLIERY;
                if let Some(hub) = market_coordinates(world, assam::PLACE)
                    .filter(|hub| opening.land_segment(pit, *hub).unwrap_or(false)) {
                    catchment.bind_namdang(hub);
                }
            }
            node.resources=Arc::new(catchment);
        }
        let mut main_centers = BTreeMap::<String, Vec<String>>::new();
        for (id, node) in &nodes {
            let Some(place) = id.strip_prefix("market:center:") else { continue; };
            let capital = network.market_capital(&node.unit);
            let seat = capital.is_some_and(|p| p == place || market_center(world, p, &node.unit) == place
                || network.routing_node(p).is_some_and(|route| network.routing_node(place) == Some(route)));
            if !seat && market_tier(id) != Some(1) { continue; }
            let centers = main_centers.entry(node.unit.clone()).or_default();
            if seat { centers.insert(0, id.clone()); } else { centers.push(id.clone()); }
        }
        // Index the final crosswalk after population alignment. Control is live.
        let mut center_districts = BTreeMap::<String, Vec<AdminId>>::new();
        for (&id, (center, _)) in &districts {
            center_districts.entry(center.clone()).or_default().push(id);
        }
        Self {
            baku_rail,
            donbas_rail,
            districts,
            center_districts,
            main_centers,
            resource_centers,
            nodes,
            pool_markets,
            settlement_centers,
            pool_shares,
            pool_districts:census_districts,
            district_shares,
            readable: BTreeSet::new(),
            domestic_prices: BTreeMap::new(),
            population_stamp: None,
            stamp: None,
            arrivals: 0,
            policy: Arc::default(),
            policy_stamp: None,
            transport_restricted: false,
            quote_view: None,
        }
    }

    fn current_stamp(world: &InitialWorld) -> Stamp {
        (
            world.clock().current_day(),
            world.population.journal_revision(),
            world.macro_economy.stock_revision(),
            world.migration.revision,
            world.service.cohort_revision(),
            world.transport.network().availability_revision(),
            world.diplomatic_event_count(),
            world.territorial_events().len(),
        )
    }

    pub(super) fn refresh(&mut self, world: &InitialWorld) -> bool {
        let economy = &world.macro_economy;
        let stamp = Self::current_stamp(world);
        let mut changed = self.stamp != Some(stamp);
        if changed {
            // Each delivery appends one arrival and increments the stock
            // revision once. A sale, dispatch, hold or day change forces a
            // full refresh, as do diplomacy, migration and network changes.
            let arrivals = economy.last_arrivals();
            let only_arrivals = self.stamp.is_some_and(|mut old| {
                old.2 += arrivals.len().saturating_sub(self.arrivals) as u64;
                old == stamp
            });
            if only_arrivals && economy.last_settlement_hour() > 0 {
                let mut goods = BTreeSet::new();
                changed = world.administrative_state.commodity_id().is_some();
                for shipment in &arrivals[self.arrivals..] {
                    let center = economy.receiving_market(shipment);
                    let good = &shipment.commodity;
                    let Some(quote) = self.nodes.get_mut(&center).and_then(|node| node.quotes.get_mut(good)) else {
                        // First delivery to an empty catchment changes its price index.
                        self.recalculate(world);
                        changed = true;
                        goods.clear();
                        break;
                    };
                    let quote = Arc::make_mut(quote);
                    quote.allocated_stock_units = economy.local[&center].goods[good].inventory;
                    quote.observed_minute = world.clock().snapshot().total_minutes;
                    if self.transport_restricted || !self.policy.is_empty() { goods.insert(good.as_str()); }
                }
                if !goods.is_empty() { changed |= self.refresh_premiums(world, &goods); }
            } else {
                self.recalculate(world);
            }
            self.arrivals = arrivals.len();
            self.stamp = Some(stamp);
        }
        let new_access = economy
            .markets()
            .keys()
            .any(|unit| self.readable.contains(unit) != world.can_read_polity_record(unit));
        if new_access {
            self.readable = economy
                .markets()
                .keys()
                .filter(|id| world.can_read_polity_record(id))
                .cloned()
                .collect();
        }
        changed || new_access
    }

    fn refresh_premiums(&mut self, world: &InitialWorld, goods: &BTreeSet<&str>) -> bool {
        let premiums = super::super::bulk_trade::arrival_premiums(world, self, &self.policy, goods);
        let economy = &world.macro_economy;
        self.nodes.par_iter_mut().map(|(center, node)| {
            #[cfg(test)] super::super::step::settlement_tests::worker(0);
            let stock = &economy.local[center].goods;
            let mut repriced = false;
            for &id in goods {
                let Some(quote) = node.quotes.get_mut(id) else { continue; };
                let premium = premiums.get(center).and_then(|prices| prices.get(id)).copied().unwrap_or(0);
                let price = stock[id].price_centimes + premium;
                if price == quote.unit_centimes { continue; }
                let quote = Arc::make_mut(quote);
                quote.observed_minute = world.clock().snapshot().total_minutes;
                quote.unit_centimes = price;
                let base = economy.crisis_base_price(id).expect("quoted commodity");
                quote.price_index_bp = (price as f64 / base as f64 * 10_000.).round() as i64;
                repriced = true;
            }
            if repriced {
                let (mut cost, mut base) = (0., 0.);
                for good in economy.district_commodities() {
                    if let Some(q) = node.quotes.get(good.id) {
                        cost += good.basket_weight * q.unit_centimes as f64;
                        base += good.basket_weight * good.base_price_centimes as f64;
                    }
                }
                let index = price_index(cost, base);
                let changed = node.index != index;
                node.index = index;
                changed
            } else { false }
        }).reduce(|| false, |a, b| a | b)
    }

    fn current_population_stamp(world: &InitialWorld) -> (i64, bool, bool, usize, u64, u64) {
        let date = world.clock().current_date();
        // The two cohort age models change at New Year and on the last day of the year.
        (date.year, (date.month, date.day) == (1, 1), (date.month, date.day) == (12, 31),
            world.population.journal_revision(), world.service.cohort_revision(), world.migration.revision)
    }

    /// Only an established, single-district residence, not a projected catchment.
    pub(in crate::formal_bootstrap) fn fixed_residence_district(&self, pool: &str) -> Option<AdminId> {
        self.pool_districts.get(pool).copied()
    }

    /// Project current census residents through the same market and district
    /// apportionment as the daily population book, without mutating it.
    pub(in crate::formal_bootstrap) fn district_resident_portions(
        &self, pool: &str, primary: &String, residents: u64, named: u64,
    ) -> BTreeMap<AdminId, u64> {
        let mut portions = BTreeMap::new();
        for (center, count, _) in self.resident_portions(pool, primary, residents, named) {
            if count == 0 { continue; }
            if let Some(rows) = self.district_shares.get(pool).and_then(|markets| markets.get(center)) {
                for (id, n) in alignment::district_portions(count, rows).filter(|&(_, n)| n > 0) {
                    *portions.entry(id).or_default() += n;
                }
            } else if let Some(&id) = self.pool_districts.get(pool) {
                *portions.entry(id).or_default() += count;
            }
        }
        portions
    }

    pub(in crate::formal_bootstrap) fn collect_population(&mut self, world: &InitialWorld) {
        let clock = world.clock();
        let stamp = Self::current_population_stamp(world);
        if self.population_stamp == Some(stamp) { return; }
        self.population_stamp = Some(stamp);
        let start = std::time::Instant::now();
        let economy = &world.macro_economy;
        for node in self.nodes.values_mut() {
            node.population = MarketPopulation::default();
        }
        // Keep census order for every floating-point contribution to the basket.
        let pools: Vec<_> = world.population.resident_pools()
            .filter(|(_, residents)| *residents != 0)
            .filter_map(|(pool, residents)| Some((pool, residents, self.pool_markets.get(pool)?)))
            .collect();
        let contributions: Vec<_> = pools.into_par_iter().map(|(pool, residents, market_id)| {
            let (hours, needs) = world.population.market_household_inputs(
                pool,
                residents,
                clock,
                world.migration_reserved_at(pool),
                |id| world.service.cohort_serving(pool, id) + world.migration_reserved_cohort(pool,Some(id)),
                |id| economy.household_catalogue_rate(id),
            );
            (pool, residents, market_id, hours, needs, world.population.market_classes(pool, residents))
        }).collect();
        // Only additions to the same market share a floating-point accumulator.
        // Group in census order before folding the markets independently.
        let mut grouped = BTreeMap::new();
        for (pool, residents, market_id, hours, needs, classes) in &contributions {
            let mut classes = *classes;
            let named = world.population.named_in_pool(pool);
            let mut before = 0;
            for (center, n, background) in self.resident_portions(pool, market_id, *residents, named) {
                if n == 0 { continue; }
                let labor = alignment::pro_rata(*hours, before, before + n, *residents);
                let counts = alignment::split_classes(&mut classes, n);
                let ratio = n as f64 / *residents as f64;
                grouped.entry(center).or_insert_with(Vec::new)
                    .push((*pool, n, labor, needs, counts, background, ratio));
                before += n;
            }
        }
        crate::formal_bootstrap::step::detail_since("markets.population_groups", start);
        let start = std::time::Instant::now();
        let districts = &self.pool_districts;
        let district_shares = &self.district_shares;
        let populations: Vec<_> = grouped.into_par_iter().map(|(market, rows)| {
            let mut population = MarketPopulation::default();
            for (pool, residents, hours, needs, classes, background, ratio) in rows {
                for (count, n) in population.classes.iter_mut().zip(classes) { *count += n; }
                population.residents += residents;
                let urban = world.population.urban_household_pool(pool);
                if urban { population.urban_residents += residents; }
                population.background += background;
                if world.economic_opening.industry_indies_lighting() {
                    population.count_indies_lamps(&world.population, pool, background);
                }
                population.annual_civilian_labor_hours += hours;
                if let Some(rows) = district_shares.get(pool).and_then(|markets| markets.get(market.as_str())) {
                    let mut assigned = 0;
                    for (id, n) in alignment::district_portions(residents, rows) {
                        if n == 0 { continue; }
                        let labor = alignment::pro_rata(hours, assigned, assigned + n, residents);
                        *population.district_residents.entry(id).or_default() += n;
                        if urban { *population.district_urban_residents.entry(id).or_default() += n; }
                        *population.district_hours.entry(id).or_default() += labor;
                        assigned += n;
                    }
                } else if let Some(&district) = districts.get(pool) {
                    *population.district_residents.entry(district).or_default() += residents;
                    if urban { *population.district_urban_residents.entry(district).or_default() += residents; }
                    *population.district_hours.entry(district).or_default() += hours;
                }
                for need in needs {
                    let Some(good) = need.commodity_id else { continue };
                    let daily = match need.period {
                        NeedPeriod::Day => need.quantity,
                        NeedPeriod::Year => need.quantity / crate::formal_population::households::DEMAND_YEAR_DAYS,
                        NeedPeriod::Occupancy => continue,
                    };
                    *population.household_demand.entry(good).or_default() += daily * ratio;
                }
            }
            (market.clone(), population)
        }).collect();
        for (market, population) in populations {
            self.nodes.get_mut(&market).unwrap().population = population;
        }
        if world.economic_opening.joint_industry_rules() {
            let connections = world.clichy_connections(self);
            let present = world.economic_opening.industry_clichy_access().then(|| self.clichy_present(world));
            for (id, node) in &mut self.nodes {
                let pop = &mut node.population;
                pop.connected_dwellings = Some(if id == "market:center:place:paris" { connections } else { 0 });
                if id == "market:center:place:paris" { pop.clichy_present = present; }
                // A missing entry invokes the generic opening service estimate.
                // An explicit zero preserves the separate industrial input path.
                pop.household_demand.entry("electricity_service").or_default();
            }
        }
        for (source, destination, members) in world.market_migrations() {
            if self.pool_markets.get(source) == self.pool_markets.get(destination) {
                continue;
            }
            // Reserved groups remain in the origin's resident pool until arrival.
            if let Some(id) = self.pool_markets.get(source) {
                self.nodes
                    .get_mut(id)
                    .unwrap()
                    .population
                    .pending_departures += members;
            }
            if let Some(id) = self.pool_markets.get(destination) {
                self.nodes.get_mut(id).unwrap().population.pending_arrivals += members;
            }
        }
        crate::formal_bootstrap::step::detail_since("markets.population_totals", start);
    }

    // Bound only fresh bulk calculations. A still-valid quote or a stale
    // opening census goes through current_quote unchanged.
    pub(super) fn bulk_retail_floor(&self, world: &InitialWorld, center: &str, id: &str) -> Option<i64> {
        let economy = &world.macro_economy;
        economy.bulk_terms(id)?;
        if self.stamp == Some(Self::current_stamp(world)) { return None; }
        if economy.last_settlement_hour() != 0 {
            return economy.local_good(center, id).map(|row| row.price_centimes);
        }
        if self.population_stamp != Some(Self::current_population_stamp(world)) { return None; }
        let good = economy.district_commodity(id)?;
        Some(Self::base_quote(world, center, self.nodes.get(center)?, &good)?.unit_centimes)
    }

    /// Resolve execution terms from the current market book, never from a delivered report.
    /// A stale display cache never becomes the transaction's price authority.
    pub(in crate::formal_bootstrap) fn current_quote(&self, world: &InitialWorld, center: &str, id: &str) -> Option<DistrictMarketQuote> {
        // After the first settlement, pricing and trade premiums use the local
        // day's recorded flows. Only opening quotes need reconstructed households.
        if world.macro_economy.last_settlement_hour() == 0
            && self.population_stamp != Some(Self::current_population_stamp(world)) {
            let mut current = self.clone();
            current.collect_population(world);
            return current.current_quote(world, center, id);
        }
        let node = self.nodes.get(center)?;
        let stamp = Self::current_stamp(world);
        if self.stamp == Some(stamp) {
            if let Some(quote) = node.quotes.get(id).filter(|q| q.valid_at(world.clock().snapshot().total_minutes)) {
                return Some((**quote).clone());
            }
        }
        let good = world.macro_economy.district_commodity(id)?;
        let mut quote = Self::base_quote(world, center, node, &good)?;
        if let Some((_, days, liquidity)) = world.macro_economy.bulk_terms(id) {
            let spot = days.min(crate::formal_macro::SPOT_DAYS);
            let deficit = (quote.demand_units_per_day - quote.production_units_per_day).max(0.);
            let target = spot * quote.demand_units_per_day + (days - spot) * deficit;
            if (target - quote.allocated_stock_units).min(liquidity) < 1. { return Some(quote); }
            // A birth, transfer of workers or sale invalidates the quantity
            // above, not the controllers or treaties. Keep one policy across
            // all those purchases, including on the monthly census boundary.
            // Only a network revision can change a route closure, capacity
            // limit or naval blockade. Do not rescan all edges for each sale.
            let fresh;
            let (policy, restricted) = if self.policy_stamp == Some(Self::policy_key(stamp)) {
                (self.policy.as_ref(), self.transport_restricted)
            } else {
                use super::super::step::{observe_probe, Probe};
                let (new_policy, restricted) = observe_probe(Probe::Policy,
                    || (world.trade_policy(), Self::transport_restricted(world)));
                fresh = new_policy;
                (&fresh, restricted)
            };
            if !restricted && policy.is_empty() { return Some(quote); }
            quote.unit_centimes += super::super::bulk_trade::current_premium(world, self, policy, restricted, center, id, &quote);
            quote.price_index_bp = (quote.unit_centimes as f64 / good.base_price_centimes as f64 * 10_000.).round() as i64;
        }
        Some(quote)
    }

    pub(in crate::formal_bootstrap) fn base_quote(world: &InitialWorld, center: &str, node: &Node,
        good: &crate::formal_macro::DistrictCommodity<'_>) -> Option<DistrictMarketQuote> {
        let economy = &world.macro_economy;
        let settled = economy.local.get(center)?;
        let row = settled.goods.get(good.id)?;
        let population = &node.population;
        let stock = row.inventory;
        let (demand, production) = if economy.last_settlement_hour() == 0 {
            let need = population.household_demand.get(good.id).copied();
            let opening = if good.id == "electricity_service" && population.connected_dwellings.is_some() {
                let connected = population.connected_power(need.unwrap_or_default() * population.background as f64
                    / population.residents.max(1) as f64, population.background as f64);
                if world.economic_opening.industry_clichy_minutes() && center == crate::formal_macro::paris_lighting::CENTER {
                    connected * crate::formal_macro::paris_lighting::residential::daily_factor(0)
                } else { connected }
            } else {
                need.unwrap_or(good.demand_per_resident * population.residents as f64)
            };
            (opening + settled.input_orders.get(good.id).copied().unwrap_or_default()
                + settled.paid_order_rate(good.id), row.produced)
        } else { settled.public_flows(good.id) };
        let (price, unmet) = if economy.last_settlement_hour() == 0 {
            good.price(demand, production, settled.bulk_inventory(good.id))
        } else { (row.price_centimes, row.unmet) };
        let minute = world.clock().snapshot().total_minutes;
        Some(DistrictMarketQuote {
            observed_minute: minute, valid_until_minute: minute.saturating_add(MINUTES_PER_DAY - minute % MINUTES_PER_DAY),
            unit: good.unit.into(), demand_units_per_day: demand, production_units_per_day: production,
            allocated_stock_units: stock, unmet_units_per_day: unmet, unit_centimes: price,
            price_index_bp: (price as f64 / good.base_price_centimes as f64 * 10_000.).round() as i64,
        })
    }

    fn transport_restricted(world: &InitialWorld) -> bool {
        let net = world.transport.network();
        net.has_naval_restrictions() || net.restrictions().next().is_some()
    }

    fn policy_key((day, _, _, _, _, network, diplomacy, territory): Stamp) -> (i64, u64, u64, usize) {
        (day, network, diplomacy, territory)
    }

    pub(in crate::formal_bootstrap) fn prepare_retail_policy(&mut self, world: &InitialWorld) {
        let stamp = Self::policy_key(Self::current_stamp(world));
        if self.policy_stamp != Some(stamp) {
            self.policy = Arc::new(world.trade_policy());
            self.transport_restricted = Self::transport_restricted(world);
            self.policy_stamp = Some(stamp);
        }
    }

    fn recalculate(&mut self, world: &InitialWorld) {
        let start = std::time::Instant::now();
        self.collect_population(world);
        crate::formal_bootstrap::step::detail_since("markets.population", start);
        let start = std::time::Instant::now();
        let economy = &world.macro_economy;
        // The national baskets use the entire catalogue in the same order;
        // a local basket below includes only goods with an actual quote.
        let goods: Vec<_> = economy.district_commodities().collect();
        let catalogue_base = goods.iter().fold(0.0, |base, good|
            base + good.basket_weight * good.base_price_centimes as f64);
        self.domestic_prices = economy
            .markets()
            .iter()
            .filter_map(|(unit, market)| {
                let mut cost = 0.0;
                for good in &goods {
                    cost += good.basket_weight * market.commodities[good.id].price_centimes as f64;
                }
                price_index(cost, catalogue_base).map(|index| (unit.clone(), index))
            })
            .collect();
        self.nodes.par_iter_mut().for_each(|(center, node)| {
            node.index = None;
            let settled = &economy.local[center];
            let population = &mut node.population;
            population.worked_hours_last_day = settled.worked_hours;
            population.disposable_income_centimes_last_day = settled.income;
            population.nutrition_bp = (settled.nutrition * 10_000.).round() as u16;
            population.basic_needs_fulfilled_bp = (settled.satisfaction * 10_000.).round() as u16;
            population.cumulative_famine_deaths = settled.famine_deaths;
            let mut cost = 0.;
            let mut base_cost = 0.;
            for good in &goods {
                if node.population.residents == 0 && settled.goods[good.id].inventory == 0. {
                    node.quotes.remove(good.id);
                    continue;
                }
                let Some(quote) = Self::base_quote(world, center, node, good) else { node.quotes.remove(good.id); continue; };
                cost += good.basket_weight * quote.unit_centimes as f64;
                base_cost += good.basket_weight * good.base_price_centimes as f64;
                if let Some(previous) = node.quotes.get_mut(good.id) {
                    *Arc::make_mut(previous) = quote;
                } else {
                    node.quotes.insert(good.id.into(), Arc::new(quote));
                }
            }
            node.index = price_index(cost, base_cost);
        });
        crate::formal_bootstrap::step::detail_since("markets.baskets", start);
        let start = std::time::Instant::now();
        self.policy = Arc::new(world.trade_policy());
        self.policy_stamp = Some(Self::policy_key(Self::current_stamp(world)));
        self.transport_restricted = Self::transport_restricted(world);
        crate::formal_bootstrap::step::detail_since("markets.policy", start);
        if self.transport_restricted || !self.policy.is_empty() {
            let start = std::time::Instant::now();
            let mut premiums = BTreeMap::new();
            super::super::bulk_trade::match_centers(world, self, &self.policy, None, Some(&mut premiums), None);
            crate::formal_bootstrap::step::detail_since("markets.premiums", start);
            for (center, changes) in premiums {
                let node = self.nodes.get_mut(&center).expect("quoted center");
                let (mut cost, mut base) = (0., 0.);
                for good in &goods {
                    let Some(q) = node.quotes.get_mut(good.id) else { continue };
                    if let Some(premium) = changes.get(good.id) {
                        let q = Arc::make_mut(q);
                        q.unit_centimes += premium;
                        q.price_index_bp = (q.unit_centimes as f64 / good.base_price_centimes as f64 * 10_000.).round() as i64;
                    }
                    cost += good.basket_weight * q.unit_centimes as f64;
                    base += good.basket_weight * good.base_price_centimes as f64;
                }
                node.index = price_index(cost, base);
            }
        }
    }
}

fn price_index(cost: f64, base_cost: f64) -> Option<i64> {
    (cost > 0.0 && base_cost > 0.0).then(|| (cost / base_cost * 10_000.0).round() as i64)
}

fn bounds_center([west, south, east, north]: [f64; 4]) -> Option<[f64; 2]> {
    [west, south, east, north]
        .into_iter()
        .all(f64::is_finite)
        .then(|| {
            let east = if east < west { east + 360.0 } else { east };
            [(west + east) * 0.5, (south + north) * 0.5]
        })
}

fn distance_order([lon_a, lat_a]: [f64; 2], [lon_b, lat_b]: [f64; 2]) -> f64 {
    let dlon = (lon_a - lon_b).to_radians();
    let dlat = (lat_a - lat_b).to_radians();
    (dlat * 0.5).sin().powi(2)
        + lat_a.to_radians().cos() * lat_b.to_radians().cos() * (dlon * 0.5).sin().powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        administrative::{AdministrativeOpening, MarketDisplay},
        formal_bootstrap::WorldBootstrap,
    };
    use serde_json::{json, Map, Value};

    #[test]
    fn commercial_wave1_catalog_only_binds_real_v2_endpoints() {
        let world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        let commercial_route = |from: &str, to: &str| world.commercial_market_v2_route(from, to);
        let cities = commercial_cities();
        assert_eq!(cities.len(), 14);
        let id = |slug: &str| {
            let city = cities.iter().find(|city| city.id == slug).unwrap();
            format!("market:center:{}", city.market_place)
        };
        let network = crate::transport_v2::commercial_network();
        let mut endpoints = BTreeSet::new();
        for city in cities {
            let endpoint = city.transport_v2_node.as_deref().unwrap();
            assert!(endpoints.insert(endpoint));
            assert_eq!(network.endpoint(endpoint), Some(city.lon_lat));
            if city.id != "hong_kong" {
                let route = commercial_route(&id(&city.id), &id("hong_kong")).unwrap();
                assert!(route.decikm > 0);
                assert_eq!(commercial_route(&id("hong_kong"), &id(&city.id)).unwrap().decikm,
                    route.decikm);
                assert_eq!(route.ports.first().unwrap(), endpoint);
                assert_eq!(route.ports.last().unwrap(), "hk_hong_kong");
            }
        }
        for (from, to, start, end) in [
            ("hong_kong", "singapore", "hk_hong_kong", "sg_singapore"),
            ("singapore", "colombo", "sg_singapore", "lk_colombo"),
            ("hong_kong", "colombo", "hk_hong_kong", "lk_colombo"),
        ] {
            let route = commercial_route(&id(from), &id(to)).unwrap();
            assert!(route.decikm > 0);
            assert_eq!(route, wwo_sim::maritime_backhaul::historic_route(start, end).unwrap());
        }
        let rail = commercial_route(&id("pittsburgh"), &id("san_francisco")).unwrap();
        assert!(rail.ports.iter().any(|node| node == "us_chicago"));
        assert!(wwo_sim::maritime_backhaul::historic_route("us_pittsburgh", "us_san_francisco").is_err());
        assert!(commercial_route(&id("hong_kong"), &id("hong_kong")).is_none());
        assert!(commercial_route("market:center:place:unknown", &id("hong_kong")).is_none());
        let intermodal = commercial_route(&id("sao_paulo"), &id("hong_kong")).unwrap();
        assert_eq!(&intermodal.ports[..3], ["br_sao_paulo", "br_santos", "br_rio_de_janeiro"]);
        let river = commercial_route(&id("chongqing"), &id("hong_kong")).unwrap();
        assert_eq!(river.ports, [
            "cn_chongqing", "cn_yichang", "cn_hankou", "cn_shanghai", "hk_hong_kong",
        ]);
        assert_eq!(river.decikm, 6037 + 5369 + 9495 + 15758);
        assert_eq!(commercial_identity().center_aliases["place:rosario"],
            "hub:argentina_1900:rosario");
    }

    #[test]
    fn commercial_wave1_albany_markets_do_not_alias_each_other() {
        let points = &commercial_identity().market_coordinates;
        assert_eq!(points["hub:united_states_1900:albany"], [-73.756, 42.652]);
        assert!(!points.contains_key("hub:cshapes_gw_902:albany"));
        let legacy: Value = serde_json::from_str(include_str!(
            "../../../../../data/alpha/historical_transport_network_1900/gateway_positions.json"
        )).unwrap();
        assert!(legacy["positions"].as_array().unwrap().iter().any(|row|
            row == &json!(["Albany", "geonames:2077963", [117.88369, -35.02692]])));
        let rail: Value = serde_json::from_str(include_str!(
            "../../../../../data/transport_v2/international_rail_1900_expanded.json"
        )).unwrap();
        let istanbul = rail["nodes"].as_array().unwrap().iter()
            .find(|n| n["id"] == "tr_istanbul").unwrap();
        assert_eq!(istanbul["lon_lat"], json!(points["place:istanbul"]));
    }

    #[test]
    fn commercial_wave1_opening_keeps_market_ids_unique_and_cash_balanced() {
        fn compare(world: &InitialWorld, loaded: InitialWorld) {
            assert_eq!(loaded.market_layout, world.market_layout);
            let cash = loaded.ledger.cash_conservation();
            assert_eq!(cash, world.ledger.cash_conservation());
            assert_eq!(cash.0, cash.1);
            assert_eq!(cash.0, i128::from(loaded.ledger.base_money()));
            loaded.validate_banknotes().unwrap();
            assert!(loaded.administrative_market_book().unwrap().nodes.keys()
                .eq(world.administrative_market_book().unwrap().nodes.keys()));
            assert_eq!(loaded.macro_economy.local.len(), world.macro_economy.local.len());
            for (id, local) in &world.macro_economy.local {
                assert_eq!(serde_json::to_value(&loaded.macro_economy.local[id]).unwrap(),
                    serde_json::to_value(local).unwrap(), "{id}");
            }
        }

        let bootstrap = WorldBootstrap::load().unwrap();
        let round_trip = |world: &InitialWorld| {
            let path = std::env::temp_dir().join(format!("wwo-market-layout-{}-{:?}.json",
                std::process::id(), world.market_layout));
            crate::formal_save::write_native_slot(&path, world).unwrap();
            let loaded = crate::formal_save::read_native_slot(&path, &bootstrap);
            std::fs::remove_file(path).unwrap();
            compare(world, loaded.unwrap());
        };
        let world = bootstrap.create("united_states_1900").unwrap();
        assert_eq!(world.market_layout, MarketLayout::Wave1);
        let original = WorldBootstrap::finish_opening(bootstrap.opening_with_controller(
            "united_states_1900", None, None, None, Some(bootstrap.historical_population.version()),
            false, None, MarketLayout::Commercial,
        ).unwrap()).unwrap();
        assert_eq!(original.market_layout, MarketLayout::Commercial);
        let book = world.administrative_market_book().unwrap();
        let (actual, authorized) = world.ledger.cash_conservation();
        assert_eq!((actual, authorized), original.ledger.cash_conservation());
        assert_eq!(actual, authorized);
        assert_eq!(actual, i128::from(world.ledger.base_money()));
        world.validate_banknotes().unwrap();
        let economy = &world.macro_economy;
        let physical: Vec<_> = economy.trade_catalogue().into_iter()
            .filter(|g| economy.commodity_info(g).unwrap().1 != "local_service")
            .collect();
        assert_eq!(physical.len(), 65);
        assert_eq!(economy.markets().len(), 151);
        for (unit, market) in economy.markets() {
            let locals: Vec<_> = economy.local.values().filter(|n| &n.unit == unit).collect();
            for &good in &physical {
                let stock: f64 = locals.iter().map(|n| n.goods[good].inventory).sum();
                assert_eq!(stock - market.commodities[good].inventory, 0.0, "{unit}/{good}");
                let before = original.macro_economy.markets()[unit].commodities[good].inventory;
                assert_eq!(stock - before, 0.0, "opening stock changed for {unit}/{good}");
            }
        }
        assert_eq!(world.commercial_market_sites().filter(|s| s.connected).count(), 14);
        let rosario = book.nodes.keys().filter(|id| id.ends_with(":rosario")).count();
        assert_eq!(rosario, 1, "fresh opening must have exactly one Rosario");
        let mut endpoints = BTreeSet::new();
        let mut original_nodes = BTreeSet::new();
        assert_eq!(original.commercial_market_sites().filter(|site| !site.connected).count(), 11);
        for city in commercial_cities() {
            let id = format!("market:center:{}", city.market_place);
            let unit = &world.sources.polity_population_bindings()[&city.polity];
            assert_eq!(&book.nodes[&id].unit, unit, "{id}");
            assert_eq!(&world.macro_economy.local[&id].unit, unit, "{id}");
            if original.market_layout.connects(city) {
                assert!(original.administrative_market_book().unwrap().nodes.contains_key(&id),
                    "missing market for {}", city.name_zh);
                assert!(original.macro_economy.local.contains_key(&id));
                original_nodes.insert(city.transport_v2_node.as_deref().unwrap());
                endpoints.insert(id);
            } else {
                assert!(original.commercial_market_v2_route(&id, MarketLayout::COMMERCIAL_CENTERS[0]).is_none());
            }
        }
        assert_eq!(original_nodes, BTreeSet::from(["hk_hong_kong", "lk_colombo", "sg_singapore"]));
        assert_eq!(endpoints, BTreeSet::from(MarketLayout::COMMERCIAL_CENTERS.map(String::from)));
        assert!(world.macro_economy.local.keys().all(|id| book.nodes.contains_key(id)));
        round_trip(&world);
        drop(world);
        let book = original.administrative_market_book().unwrap();
        assert_eq!(book.nodes.keys().filter(|id| id.ends_with(":rosario")).count(), 1);
        assert!(original.macro_economy.local.keys().all(|id| book.nodes.contains_key(id)));
        round_trip(&original);
        let mut partial = original.snapshot();
        drop(original);
        assert!(partial["local_markets"].as_object_mut().unwrap()
            .remove(MarketLayout::COMMERCIAL_CENTERS[0]).is_some());
        assert!(bootstrap.restore_native(serde_json::from_value(partial).unwrap()).is_err());

        let legacy = WorldBootstrap::finish_opening(bootstrap.native_opening_for_slot(
            "united_states_1900", None, Some(bootstrap.historical_population.version()),
            false, MarketLayout::Legacy, crate::formal_bootstrap::EconomicOpening::BatchX,
        ).unwrap()).unwrap();
        assert_eq!(legacy.market_layout, MarketLayout::Legacy);
        let book = legacy.administrative_market_book().unwrap();
        for id in MarketLayout::COMMERCIAL_CENTERS {
            assert!(!book.nodes.contains_key(id));
            assert!(!legacy.macro_economy.local.contains_key(id));
        }
        let slots = &legacy.district_resources.districts;
        let installed = !slots.is_empty() && slots.keys()
            .all(|id| legacy.administrative_opening.market_regions.contains_key(id));
        if installed {
            for id in ["market:center:place:rosario", "market:center:hub:argentina_1900:rosario"] {
                assert!(book.nodes.contains_key(id));
                assert!(legacy.macro_economy.local.contains_key(id));
            }
        }
        round_trip(&legacy);
        compare(&legacy, bootstrap.restore_native(serde_json::from_value(legacy.snapshot()).unwrap()).unwrap());
    }

    #[test]
    fn global_151_market_coverage_and_conservation() {
        let accounts: Value = serde_json::from_str(include_str!(
            "../../../../../data/historical_population_1900/world_accounts.json"
        )).unwrap();
        let units = accounts["research_units"].as_array().unwrap();
        assert_eq!(units.len(), 160);
        let total: u64 = units.iter().map(|row| row["population_value"].as_u64().unwrap()).sum();
        assert_eq!(total, 1_595_074_246);
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        world.refresh_administrative_markets();
        let book = world.administrative_market_book().unwrap();
        let economy = &world.macro_economy;
        let (_, polities) = super::super::super::historical_places::load_polities().unwrap();
        assert_eq!(polities.len(), 151);
        assert_eq!(economy.markets().len(), polities.len());
        let mut residents = BTreeMap::<_, u64>::new();
        for (id, local) in &economy.local {
            let node = &book.nodes[id];
            assert_eq!(node.unit, local.unit);
            *residents.entry(&local.unit).or_default() += node.population.residents;
        }
        for polity in &polities {
            assert_eq!(world.sources.polity_population_bindings()[polity], *polity);
            assert_eq!(economy.local[&economy.markets()[polity].id].unit, *polity);
            assert!(residents[polity] > 0, "no resident market in {polity}");
            assert_eq!(residents[polity], world.population.totals()[polity], "{polity}");
            assert_eq!(residents[polity], bootstrap.populations[polity], "{polity}");
        }
        let slots = &world.district_resources.districts;
        let empty = slots.values().filter(|slot| slot.polity.is_empty()).count();
        assert_eq!((empty, slots.len()), (0, 8722));
        assert_eq!(book.resource_centers.len(), slots.len());
        assert_eq!(slots.values().map(|s| &s.polity).collect::<BTreeSet<_>>().len(), polities.len());
        for (id, slot) in slots {
            assert_eq!(economy.local[&book.resource_centers[id]].unit, slot.polity, "{id:?}");
        }
        assert_eq!(world.population.global_total(), total);
        assert_eq!(residents.values().sum::<u64>(), total);
        let (cash, budget) = world.ledger.cash_conservation();
        assert_eq!(cash - budget, 0);
        println!("covered={}/{} local_markets={} empty={}/{} population={total} cash_difference={}",
            residents.len(), polities.len(), economy.local.len(), empty, slots.len(), cash - budget);
        for good in ["raw_cotton", "sugar", "coffee", "natural_rubber", "coal", "iron_ore",
            "copper_ore", "crude_petroleum", "phosphate_guano", "sulfur", "salt", "nitrates", "limestone"] {
            let index = economy.commodity_index(good).unwrap();
            let eligible: Vec<_> = if good == "sugar" {
                assert!(slots.values().all(|slot| !slot.supports_working_capacity(index, 1)));
                slots.values().filter(|slot| slot.supports_sugar_crop(1)).collect()
            } else {
                slots.values().filter(|slot| slot.supports_working_capacity(index, 1)).collect()
            };
            let suppliers: BTreeSet<_> = eligible.iter().map(|slot| &slot.polity).collect();
            assert!(!suppliers.is_empty(), "{good}");
            println!("{good}: districts={} polities={}", eligible.len(), suppliers.len());
        }
        let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.population.global_total(), total);
        assert_eq!(restored.macro_economy.local.len(), economy.local.len());
        assert_eq!(restored.ledger.cash_conservation(), (cash, budget));
    }

    // Economic outcomes belong to the market book regardless of which records
    // the current character can read. These fixtures deliberately lack literacy.
    fn district_node(world: &InitialWorld, id: AdminId) -> &Node {
        let book = world.administrative_market_book().unwrap();
        &book.nodes[&book.districts[&id].0]
    }

    fn district_quote<'a>(world: &'a InitialWorld, id: AdminId, good: &str) -> &'a DistrictMarketQuote {
        let quote = &district_node(world, id).quotes[good];
        assert!(quote.valid_at(world.clock().snapshot().total_minutes));
        quote
    }

    #[test]
    fn same_tick_stock_changes_reprice_local_asks_and_empty_market_bids() {
        use wwo_character_core::{Education, Family, Prologue, Temperament, Youth};

        let unit = "british_isles_1900";
        let prologue = Prologue {
            age: 20, family: Family::Ordinary, education: Education::ReadingLessons,
            youth: Youth::Labor, temperament: Temperament::Practice,
        };
        let mut world = WorldBootstrap::load().unwrap()
            .create_at_with_prologue(unit, "place:london", prologue, None).unwrap();
        assert!(world.can_read_opening_language());
        // Opening registration can invalidate population inputs after the first
        // market publication. Settle that revision before installing this fixture.
        world.refresh_administrative_markets();
        let center = world.stock_center(unit, "place:london");
        let market = world.macro_economy.markets()[unit].id.clone();
        let cash = world.balance().unwrap().cash;
        // Coal's catalogue base is 85. This opening has demand 10, no output,
        // and stock 10; the independent rounded prices are 115, 138 and 162
        // with stock 10, 5 and 0 respectively.
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        let coal = local.goods.get_mut("coal").unwrap();
        coal.inventory = 10.;
        coal.produced = 0.;
        local.input_orders.remove("coal");
        let book = world.administrative_market_book.as_mut().unwrap();
        book.nodes.get_mut(&center).unwrap().population.household_demand.insert("coal", 10.);
        book.stamp = None;
        // Publish the fixture as the opening report before either purchase.
        world.market_quotes = Default::default();
        world.sync_market_quotes();
        let inputs = world.local_market_quote(unit, &center, "coal").unwrap();
        assert_eq!((inputs.demand_units_per_day, inputs.production_units_per_day, inputs.allocated_stock_units), (10., 0., 10.));
        let national = world.macro_economy.markets()[unit].commodities["coal"].price_centimes;
        assert_ne!(national, 162);
        let quote = world.quote_stock("coal", 5000).unwrap();
        assert_eq!((quote.unit_centimes, quote.amount_centimes), (115, 575));
        assert_eq!(world.buy_quoted_stock(&market, "coal", 5000, 115).unwrap(), 575);
        // No UI refresh or tick intervenes after this inventory change.
        assert_eq!(world.administrative_market_book.as_ref().unwrap().nodes[&center].quotes["coal"].unit_centimes, 115);
        let live = world.local_market_quote(unit, &center, "coal").unwrap();
        assert_eq!((live.allocated_stock_units, live.unit_centimes), (5., 138));
        let offer = world.market_opportunities("coal").into_iter().find(|offer| offer.unit == unit).unwrap();
        assert_eq!((offer.stock, offer.ask), (10_000, Some(115)));
        assert!(world.buy_quoted_stock(&market, "coal", 5000, 115).is_err());
        assert_eq!(world.buy_quoted_stock(&market, "coal", 5000, 138).unwrap(), 690);
        assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory, 0.);
        assert!(world.quote_stock("coal", 1).is_err());
        // An empty destination may buy a delivery. The fixed 25-milli lot at
        // 162 pays 4 after downward rounding, not the national price's amount.
        let bid = world.freight_bid_at(unit, &center, "coal", 25).unwrap();
        assert_eq!((bid.unit_centimes, bid.amount_centimes), (162, 4));
        let national_inventory = world.macro_economy.markets()[unit].commodities["coal"].inventory;
        let owner = world.player.clone();
        assert!(world.macro_economy.receive_player_freight(unit, bid, national, &mut world.ledger,
            &owner, "local-arrival", 0).is_err());
        let bid = world.freight_bid_at(unit, &center, "coal", 25).unwrap();
        assert_eq!(world.macro_economy.receive_player_freight(unit, bid, 162, &mut world.ledger,
            &owner, "local-arrival", 0).unwrap(), 4);
        assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory, 0.025);
        assert_eq!(world.macro_economy.markets()[unit].commodities["coal"].inventory, national_inventory + 0.025);
        assert_eq!(world.balance().unwrap().cash, cash - 1261);
        assert_eq!(world.clock().snapshot().total_minutes, 0);
        // A separate empty-warehouse quote has neither residents nor demand.
        // It may receive coal at the fixed catalogue base 85, but cannot sell it.
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("coal").unwrap().inventory = 0.;
        let population = &mut world.administrative_market_book.as_mut().unwrap().nodes.get_mut(&center).unwrap().population;
        population.residents = 0;
        population.household_demand.insert("coal", 0.);
        let bid = world.freight_bid_at(unit, &center, "coal", 25).unwrap();
        assert_eq!((bid.unit_centimes, bid.amount_centimes), (85, 2));
        assert!(world.quote_stock("coal", 1).is_err());
    }

    #[test]
    fn global_district_markets_publish_prices_and_follow_population() {
        // These IDs and levels come from the formal regional catalogue. Keep
        // a small copy of its metadata for source checkouts without map assets.
        let samples = [
            (
                573,
                "place:berlin",
                "administrative_region:germany_prussia_brandenburg",
                2,
                "state:german_empire",
            ),
            (
                9544,
                "place:tokyo",
                "administrative_region:codh_jp_13",
                2,
                "state:empire_of_japan",
            ),
            (
                9671,
                "place:new_york",
                "administrative_region:newberry_us_ny_state",
                2,
                "state:united_states_1900",
            ),
            (
                9643,
                "place:washington",
                "administrative_region:newberry_us_dc",
                2,
                "state:united_states_1900",
            ),
        ];
        let mut bootstrap = WorldBootstrap::load().unwrap();
        if bootstrap.administrative_opening.market_regions.is_empty() {
            let districts: Vec<_> = samples.iter().map(|&(id, _, region, level, polity)| {
                json!({"id":region, "admin_id":id, "level":level, "registration":{"polity_id":polity}})
            }).collect();
            let places: Map<String, Value> = samples
                .iter()
                .map(|&(id, place, ..)| (place.to_owned(), json!(id)))
                .collect();
            bootstrap.administrative_opening = Arc::new(
                AdministrativeOpening::decode(
                    &serde_json::to_vec(
                        &json!({"admin":districts, "administrative_places":places}),
                    )
                    .unwrap(),
                )
                .unwrap(),
            );
        }
        let mut world = bootstrap.create("german_empire").unwrap();
        world.select_administrative_commodity("bread");
        for (&id, region) in &world.administrative_opening.market_regions {
            let has_market = region.market_polity().is_some_and(|polity| {
                world.sources.polity_population_bindings().contains_key(polity.trim_start_matches("state:"))
            });
            if region.level == 2 && has_market {
                let row = world.administration().get(id).unwrap();
                assert!(
                    row.market_id.is_some() && row.price_index_bp.is_some(),
                    "unbound registered level-two region {:?}",
                    world.administrative_opening.region_id(id)
                );
            }
        }
        let mut prices = BTreeSet::new();
        for (_, place, ..) in samples {
            let id = world.administrative_opening.places[place];
            let level = world.administrative_opening.market_regions[&id].level;
            let row = world.administration().get(id).unwrap();
            let scope = row.market_scope.as_ref().unwrap();
            assert_eq!(scope.center_place.as_deref(), Some(place));
            assert_eq!(
                scope.level,
                if level == 2 {
                    MarketLevel::District
                } else {
                    MarketLevel::Regional
                }
            );
            assert_eq!(
                row.market_id.as_deref(),
                Some(format!("market:center:{place}").as_str())
            );
            assert!(row.price_index_bp.is_some_and(|index| index > 0));
            let reading = &district_node(&world, id).population;
            let published_population = world.administrative_market_population(id).unwrap();
            assert_eq!(published_population.residents, reading.residents, "{place}");
            assert_eq!(published_population.annual_civilian_labor_hours, reading.annual_civilian_labor_hours, "{place}");
            assert!(reading.residents > 0, "{place}");
            assert!(reading.annual_civilian_labor_hours > 0, "{place}");
            let quote = district_quote(&world, id, "bread");
            assert!(
                quote.demand_units_per_day > 0.0 && quote.production_units_per_day == 0.0,
                "{place}"
            );
            assert!(quote.allocated_stock_units > 0.0, "{place}");
            assert!(quote.unit_centimes > 0, "{place}");
            assert!(quote.valid_at(0) && !quote.valid_at(MINUTES_PER_DAY));
            // Open polities publish population records. Price reports instead
            // travel from the actual market: only Berlin's opening bulletin is local.
            let report = world.administrative_market_report(id, "bread");
            if place == "place:berlin" {
                assert_eq!(world.administrative_price_index(id), row.price_index_bp);
                let (center, delivered) = report.expect("local Berlin opening bulletin");
                assert_eq!(Some(center), row.market_id.as_deref());
                assert_eq!(delivered.unit_centimes, quote.unit_centimes);
                assert_eq!(world.administrative_market_quote(id, "bread"), Some(delivered));
                assert!(matches!(row.market_display(), MarketDisplay::Modeled(p) if p == quote.unit_centimes));
            } else {
                assert!(world.administrative_price_index(id).is_none(), "{place}");
                assert!(report.is_none(), "undelivered opening bulletin: {place}");
                assert!(world.administrative_market_quote(id, "bread").is_none(), "{place}");
                assert!(matches!(row.market_display(), MarketDisplay::NoQuote), "{place}");
            }
            prices.insert(quote.unit_centimes);
        }
        let absent = AdminId::from_pixel(u16::MAX).unwrap();
        assert!(!world.administrative_market_book().unwrap().districts.contains_key(&absent));
        assert!(world.administrative_price_index(absent).is_none());
        assert!(world.administrative_market_population(absent).is_none());
        assert!(world.administrative_market_quote(absent, "bread").is_none());
        assert!(
            prices.len() > 1,
            "prices across the three continents must differ"
        );

        let washington = world.administrative_opening.places["place:washington"];
        let new_york = world.administrative_opening.places["place:new_york"];
        let source = world
            .residence_unit_at("place:washington")
            .unwrap()
            .to_owned();
        let destination = world
            .residence_unit_at("place:new_york")
            .unwrap()
            .to_owned();
        let at_booking = district_node(&world, new_york).population.residents;
        let market = world.administrative_market_book().unwrap().districts[&new_york].0.clone();
        world.fund_test_migration(&source,&destination,5);
        let (cohort, _, _) = world
            .population
            .cohorts_in(&source)
            .find(|(_, _, members)| *members > 5)
            .unwrap();
        world
            .dispatch_cohort_migration(&source, &destination, &cohort.clone(), 5, 0)
            .unwrap();
        let arrival = world.background_migration(&source).unwrap().arrival_minute;
        world.refresh_administrative_markets();
        assert_eq!(
            district_node(&world, washington).population.pending_departures,
            5
        );
        assert_eq!(
            district_node(&world, new_york).population.pending_arrivals,
            5
        );
        assert_eq!(
            district_node(&world, new_york).population.residents,
            at_booking
        );
        // This journey crosses several natural daily closes. Isolate the
        // physical transfer from births, deaths and consumption on earlier days.
        world.advance_migrated_domains(arrival - 1, &BTreeMap::new()).unwrap();
        let pending = world.background_migration(&source).expect("passengers still in transit");
        assert_eq!((pending.arrival_minute, pending.members), (arrival, 5));
        assert_eq!((arrival - 1) / MINUTES_PER_DAY, arrival / MINUTES_PER_DAY,
            "this fixture isolates an intraday arrival");
        let origin_before = district_node(&world, washington).population.residents;
        let residents_before = district_node(&world, new_york).population.residents;
        let demand_before = district_node(&world, new_york).population.household_demand["bread"];
        world.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
        assert!(world.background_migration(&source).is_none(), "contract must have landed");
        assert_eq!(
            district_node(&world, washington).population.residents,
            origin_before - 5
        );
        assert_eq!(
            district_node(&world, new_york).population.residents,
            residents_before + 5
        );
        assert_eq!(
            district_node(&world, new_york).population.pending_arrivals,
            0
        );
        assert!(world.administrative_market_book().unwrap().nodes[&market]
            .population.household_demand["bread"] > demand_before);
        let settled = &world.macro_economy.local[&market];
        assert_eq!(district_quote(&world, new_york, "bread").demand_units_per_day,
            settled.goods["bread"].demanded + settled.input_orders.get("bread").copied().unwrap_or(0.));

        let book = world.administrative_market_book().unwrap();
        let unit = world.market_unit_at("place:new_york").unwrap();
        let stock: f64 = book
            .nodes
            .values()
            .filter(|node| node.unit == unit)
            .filter_map(|node| node.quotes.get("bread"))
            .map(|quote| quote.allocated_stock_units)
            .sum();
        let held = world.macro_economy.markets()[unit].commodities["bread"].inventory;
        assert!((stock - held).abs() < held * 1e-10);

        let saved = world.snapshot();
        let restored = bootstrap
            .restore_native(serde_json::from_value(saved).unwrap())
            .unwrap();
        assert_eq!(
            restored
                .administration()
                .get(new_york)
                .unwrap()
                .price_index_bp,
            world.administration().get(new_york).unwrap().price_index_bp
        );
        assert_eq!(
            district_quote(&restored, new_york, "bread"),
            district_quote(&world, new_york, "bread")
        );
        assert_eq!(restored.administrative_market_population(new_york).unwrap().residents,
            residents_before + 5);
        assert_eq!(restored.administrative_market_quote(new_york, "bread"),
            world.administrative_market_quote(new_york, "bread"));
        assert_eq!(restored.administrative_price_index(new_york),
            world.administrative_price_index(new_york));
    }
}

#[cfg(test)]
#[path = "markets/subpopulation_tests.rs"]
mod subpopulation_tests;
