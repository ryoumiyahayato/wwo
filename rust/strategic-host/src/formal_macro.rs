#[path = "formal_enterprise/market_production.rs"]
mod market_production;
mod industrial_feeders;
pub(crate) use industrial_feeders::FeederPlan;
pub(crate) mod fuel_energy;
pub use market_production::{MaterialShortfall, PlantAssessment, StopReason, StoppedPlantAttribution};
pub(crate) use market_production::{IndustrialRun, ShiftCapacity, CARRIAGE};
pub(crate) use market_production::{allocate_shift_funding, ShiftBid, ShiftFunding};
#[cfg(test)]
use crate::formal_bootstrap::market_stability_soak as soak;
#[cfg(test)]
pub(crate) mod l1_split_ledger;
mod catalog;
pub(crate) mod opening_money;
pub mod warehouse;
pub(crate) mod cold_chain;
mod settlement;
mod purchase_budget;
pub(crate) mod steel_request;
mod rubber_request;
pub(crate) use purchase_budget::DailyBuyer;
mod service;
pub use service::{RepairBuyer, RepairPurchase};
pub(crate) mod civic_upkeep;
pub(crate) mod susu;
pub(crate) mod aden;
pub(crate) mod assam;
// Regional accounts for the two original census districts, not city counts.
pub(crate) const AMAZON_MARKETS: [(u16, &str, &str); 2] = [
    (9586, "br_amazonas", "market:center:hub:brazil_1900:manaus"),
    (9595, "br_para", "market:center:hub:brazil_1900:belem"),
];
pub(crate) mod balakhany;
pub(crate) mod grozny_pipe;
pub(crate) mod kumazawa;
pub(crate) mod yuzovka_coal;
pub(crate) mod susu_inquiry;
mod machine_origin;
pub(crate) mod paris_lighting;
pub use paris_lighting::ParisLightingService;
pub(crate) mod housing;
pub(crate) mod ag_modernization;
pub use civic_upkeep::CivicUpkeep;
mod detention;
pub use settlement::{Agreement, SettlementMode};
mod relief;
pub use relief::ReliefContract;
#[path = "formal_enterprise/credit_market.rs"]
mod credit_market;
#[path = "formal_finance/personal_spot.rs"]
mod personal_spot;
mod local;
mod short_legs;
mod history;
pub use history::{MarketScope, TradeBar};
pub use local::{LightingOilSettlement, LocalPowerSettlement, WholesaleReserveAudit};
mod crises;
pub(crate) mod resources;
pub(crate) use catalog::CatalogMigration;
pub(crate) use local::{LocalMarket, LocalInputs, Productivity, joint_limit};
pub(crate) use local::{IndustryAttendance,IndustryWorker};
pub(crate) fn staple_good(good: &str) -> bool { local::staple(good) }
use crate::{
    formal_bootstrap::{columns, local_id},
    formal_clock::{GameClock, MINUTES_PER_DAY, MINUTES_PER_HOUR},
    formal_ledger::{Ledger, PaymentLeg, TRANSPORT_ACCOUNT, MAX_AMOUNT},
    formal_population::{
        households::HouseholdCommodity,
        needs::{conditional_market_food_energy, recorded_food_energy, FoodEnergyEstimate},
    },
    transport::operations::{Operations, Plan, Traffic},
    formal_save::{field, lookup, integer, invalid, map, number, tagged, typed_int, typed_map},
    legacy_variant::encode_number,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io, sync::Arc};

// Prefer the mixed batch when both proteins are available.
fn single_preserving_feed<T: PartialOrd>(
    meat: T, fish: T, total: T, available_meat: T, available_fish: T,
) -> Option<&'static str> {
    if available_meat < meat && available_fish >= total {
        Some("fish")
    } else if available_fish < fish && available_meat >= total {
        Some("meat")
    } else {
        None
    }
}

const HOURS_PER_DAY: i64 = MINUTES_PER_DAY / MINUTES_PER_HOUR;
const BASIS_POINTS: i64 = 10_000;
pub(crate) const PRICE_SCALE: i64 = 1_000_000;
pub(crate) const QUANTITY_EPSILON: f64 = 0.0001;
pub(crate) const SPOT_DAYS: f64 = 2.;

// Radius (km), maximum elapsed minutes and tonnes per clearing. Scenario
// limits for uncooled local wholesale, never international liquidity.
pub(crate) fn fresh_terms(good: &str) -> Option<(f64, i64, f64)> {
    match good {
        "milk" => Some((300., 12 * 60, 240.)),
        "bread" => Some((100., 8 * 60, 120.)),
        "meat" => Some((320., 24 * 60, 240.)),
        _ => None,
    }
}

pub(crate) const FRESH_MODES: crate::transport::ModeSet = {
    use crate::transport::TransportMode::*;
    crate::transport::ModeSet::only(Rail).with(Road).with(InlandWaterway)
};

pub(crate) fn fresh_yield(good: &str, minutes: i64) -> f64 {
    cold_chain::retention(good,minutes,0)
}

#[derive(Clone)]
pub(crate) struct CountryInputs {
    pub income: u64,
    pub confidence: u64,
    pub agriculture: u64,
    pub industry: u64,
    pub minerals: [u64; 5],
}

#[derive(Deserialize)]
struct Commodity {
    commodity_id: String,
    name_zh: String,
    category: String,
    unit_name_zh: String,
    unit_mass_kg: u32,
    base_price_centimes: i64,
    base_daily_units_per_million: f64,
    income_elasticity_bp: i64,
    international_liquidity_units: u64,
    trade_class: String,
    target_stock_days: f64,
}

/// One freight slot carries up to 1,000 kg. People use the separate seat allocation.
#[derive(Clone, Copy)]
pub(crate) struct FreightMass(u32);

impl FreightMass {
    pub(crate) fn grams_milli(self,milli:i64)->io::Result<u64>{
        self.slots_milli(milli)?;
        Ok(milli as u64*u64::from(self.0))
    }
    pub(crate) fn grams(self,units:f64)->u64 {
        let milli=(units*1000.).round() as i64;
        if milli as f64/1000.==units {
            if let Ok(g)=self.grams_milli(milli){return g;}
        }
        (self.tonnes(units)*1_000_000.).ceil() as u64
    }
    pub(crate) fn tonnes(self, units: f64) -> f64 { units * f64::from(self.0) / 1000.0 }

    pub(crate) fn slots(self, units: f64) -> io::Result<u32> {
        let slots = self.tonnes(units).ceil();
        if !(1.0..=f64::from(u32::MAX)).contains(&slots) { return Err(invalid("invalid freight mass")); }
        Ok(slots as u32)
    }

    pub(crate) fn fits_payload_kg(self, milli: i64, capacity_kg: u32) -> bool {
        (1..=MAX_AMOUNT).contains(&milli) && self.0 > 0
            && i128::from(milli) * i128::from(self.0) <= i128::from(capacity_kg) * 1000
    }

    pub(crate) fn slots_milli(self, milli: i64) -> io::Result<u32> {
        if !(1..=MAX_AMOUNT).contains(&milli) { return Err(invalid("invalid freight quantity")); }
        let grams = i128::from(milli) * i128::from(self.0);
        u32::try_from((grams + 999_999) / 1_000_000).map_err(|_| invalid("freight mass exceeds capacity bounds"))
    }

    // Exact upper end of the interval for a positive load from slots_milli.
    pub(crate) fn milli_fitting(self, slots: u32) -> i64 {
        if self.0 == 0 { return MAX_AMOUNT; }
        (i64::from(slots) * 1_000_000 / i64::from(self.0)).min(MAX_AMOUNT)
    }

    pub(crate) fn units_fitting(self, slots: u32) -> f64 { f64::from(slots) * 1000.0 / f64::from(self.0) }
}

#[test]
fn equipment_slot_bound_matches_rounded_mass() {
    for kg in [1, 333, 1000, 1_000_001, u32::MAX] {
        let mass = FreightMass(kg);
        for q in [1, 999, 1000, 1001, 100_003] {
            let slots = mass.slots_milli(q).unwrap();
            let last = mass.milli_fitting(slots);
            assert!(last >= q);
            assert_eq!(mass.slots_milli(last).unwrap(), slots);
            assert!(mass.slots_milli(last + 1).unwrap() > slots);
        }
    }
    assert!(FreightMass(u32::MAX).slots_milli(1_000_001).is_err());
}

struct TradeRoute {
    id: String,
    origin: String,
    destination: String,
    duration_hours: i64,
}

// Scenario heat equivalents in catalogue units. Only auxiliary heat is
// interchangeable. Never replace a feedstock or transform warehouse stock.
#[derive(Deserialize)]
struct HeatingSubstitute {
    fuel: String,
    alternative: String,
    // Computed once after catalogue mass units are resolved (common factor of 1000 cancels).
    #[serde(skip)]
    energy: [u64; 2],
    crop_residue_recovery_bp: u32,
}

impl HeatingSubstitute {
    fn ratio(&self) -> f64 { self.energy[0] as f64 / self.energy[1] as f64 }
    fn required_milli(&self, milli: i64) -> Option<i64> {
        i64::try_from(fuel_energy::rounded_replacement(u64::try_from(milli).ok()?, self.energy[0], self.energy[1])?).ok()
    }

    // A dry crop press or mill can burn its own husks. Only the
    // unrepresented mass left after ALL saleable output is deducted
    // qualifies. No fuel or by-product is credited to the warehouse.
    fn covers_heat(&self, catalog: &MarketInputs, feed: usize, units: f64,
        product: usize, yield_units: f64, fuel: f64) -> bool {
        let input = &catalog.commodities[feed];
        let output = &catalog.commodities[product];
        if !input.category.starts_with("agricultural") || output.category != "processed_food" {
            return false;
        }
        let residue = units * input.unit_mass_kg as f64 - yield_units * output.unit_mass_kg as f64;
        let dry = residue * self.crop_residue_recovery_bp as f64 / 10_000.;
        let mass = catalog.commodities[catalog.indexes[&self.alternative]].unit_mass_kg;
        dry >= fuel * self.ratio() * mass as f64
    }
}

pub(crate) struct MarketInputs {
    heating: Vec<HeatingSubstitute>,
    milling_grains: Vec<String>,
    countries: BTreeMap<String, CountryInputs>,
    commodities: Vec<Commodity>,
    routes: Vec<TradeRoute>,
    processes: Vec<local::Process>,
    equipment_opening: Option<crate::formal_bootstrap::EconomicOpening>,
    pub(crate) separate_power_circuits: bool,
    pub(crate) metered_power: bool,
    pub(crate) industrial_feeders: bool,
    pub(crate) industry_supply: bool,
    pub(crate) industry_service: bool,
    pub(crate) industry_susu: bool,
    pub(crate) industry_rubber_haul: bool,
    pub(crate) industry_rubber_balance: bool,
    pub(crate) industry_rubber_transit: bool,
    pub(crate) industry_ore_origin: bool,
    pub(crate) industry_aden_coal: bool,
    pub(crate) industry_assam: bool,
    pub(crate) industry_amazon: bool,
    pub(crate) industry_assam_rail: bool,
    pub(crate) industry_namdang: bool,
    pub(crate) industry_balakhany: bool,
    pub(crate) industry_grozny_pipe: bool,
    pub(crate) industry_campina_pipe: bool,
    pub(crate) industry_field_supply: bool,
    pub(crate) industry_balakhany_watches: bool,
    pub(crate) industry_indies_lighting: bool,
    pub(crate) industry_raj_lighting: bool,
    pub(crate) industry_raj_lamp_budget: bool,
    pub(crate) industry_raj_lamp_use: bool,
    pub(crate) industry_lamp_priority: bool,
    pub(crate) industry_lamp_room: bool,
    pub(crate) industry_lamp_wallet: bool,
    pub(crate) industry_machine_carry: bool,
    pub(crate) industry_russian_lighting: bool,
    pub(crate) industry_american_lighting: bool,
    pub(crate) industry_german_lighting: bool,
    pub(crate) industry_lamp_imports: bool,
    pub(crate) industry_romanian_lighting: bool,
    pub(crate) industry_retail_lamps: bool,
    pub(crate) industry_clichy_crew: bool,
    pub(crate) industry_clichy_reserve: bool,
    pub(crate) industry_clichy_coal_cover: bool,
    pub(crate) industry_clichy_restock: bool,
    pub(crate) industry_clichy_entry: bool,
    pub(crate) industry_clichy_spill: bool,
    pub(crate) industry_clichy_settlement: bool,
    pub(crate) industry_clichy_basket: bool,
    pub(crate) industry_clichy_tail: bool,
    pub(crate) industry_clichy_pair: bool,
    pub(crate) industry_registered_stills: bool,
    pub(crate) industry_clichy_dispatch: bool,
    pub(crate) industry_clichy_lighting: bool,
    pub(crate) industry_batignolles: bool,
    // Inventory estimates describe the opening state, not current permission
    // to operate an anonymous industrial line. Populated only for the
    // explicitly selected equipment restriction; no per-world/save state.
    opening_stock_processes: Option<Vec<local::Process>>,
    indexes: BTreeMap<String, usize>,
}

#[derive(Clone, Copy, Default)]
struct MaterialOrder {
    // Units, not a daily rate: at most one whole machine per cash hold.
    pending_assets: f64,
    ordered: f64,
    taken: f64,
    direct: f64,
    next_batch: f64,
    replacement_cost: f64,
}

pub struct MacroEconomy {
    pub(crate) minerals: crate::mineral_lifecycle::MineralBook,
    trade_sequence: u64,
    inputs: Arc<MarketInputs>,
    markets: BTreeMap<String, Market>,
    // Keys are booking positions, not reservation IDs: a reroute must not
    // change delivery order. The public slice is materialized only on demand.
    shipments: BTreeMap<u64, Shipment>,
    trade_positions: BTreeMap<u64, u64>,
    shipment_view: std::sync::OnceLock<Vec<Shipment>>,
    last_arrivals: Vec<Shipment>,
    // Derived positions only. Each review rechecks payment, time and control.
    customs_index: std::sync::OnceLock<BTreeMap<String,Vec<usize>>>,
    // Already delivered. Kept for recourse only, never included in imports.
    settled_cargo: Vec<Shipment>,
    last_settlement_hour: i64,
    next_shipment: u64,
    stock_revision: u64,
    pub(crate) local: BTreeMap<String, LocalMarket>,
    // Derived from the per-center amounts and reconstructed on load.
    producer_receipts: BTreeMap<String, i128>,
    industrial_output_milli: BTreeMap<String, BTreeMap<String, i64>>,
    industrial_orders: BTreeMap<String, BTreeMap<String, MaterialOrder>>,
    industrial_bids: BTreeMap<String, BTreeMap<String, Vec<IndustrialBid>>>,
    // One boundary only. A pooled market booking confers no title on a mill.
    pub(crate) input_inquiries: BTreeMap<String, BTreeMap<String, InputInquiry>>,
    pub(crate) susu_inquiry: Option<Box<susu_inquiry::OilInquiry>>,
    pub(crate) machine_close: Option<machine_origin::MachineClose>,
    pub(crate) kumazawa_inquiry: Option<kumazawa::Inquiry>,
    // Same-boundary quote ceilings only. The original cash is never moved
    // until the carrier and stock are committed, and never via a voucher.
    reorders: BTreeMap<String, crate::formal_ledger::producer_clearing::Reorder>,
    service_requests: BTreeMap<String, service::ServiceRequest>,
    // Boundary-only operating receipts. Never reconstructed from aggregate spending.
    repairs: Option<service::RepairDay>,
    industrial_payroll: BTreeMap<String,f64>,
    industrial_hours: BTreeMap<String,f64>,
}

struct IndustrialBid {
    units_per_day: f64,
    landed_limit: f64,
    cover: Option<InputCover>,
    // Factory net requirement and its uncovered part at the failed shift (kg).
    rail_milli: Option<(i64, i64)>,
}

#[derive(Default, Debug)]
pub(crate) struct InputInquiry {
    #[cfg(test)]
    pub restart_routes: Vec<String>,
    pub buyers: BTreeMap<String, String>,
    pub supply: std::sync::OnceLock<InputSupply>,
    pub cash_checked: usize,
    pub route_checked: usize,
    pub departures: usize,
    pub minimum: Option<(f64, i64)>,
    pub dispatched: f64,
}

#[cfg(test)]
impl MacroEconomy {
    pub(crate) fn machine_input_bids(&self, center: &str, good: &str) -> Vec<(f64, f64)> {
        self.industrial_bids.get(center).and_then(|m| m.get(good)).into_iter().flatten()
            .map(|b| (b.units_per_day, b.landed_limit)).collect()
    }
}

#[derive(Default, Debug)]
pub(crate) struct InputSupply {
    pub rubber: BTreeMap<String, rubber_request::RubberBounds>,
    // Quoted physical shelves, saleable after protection, largest saleable origin.
    pub origins: BTreeMap<String, (usize, f64, f64, String, f64)>,
    pub inbound: f64,
    pub routes: usize,
    pub floor: Option<u64>,
    pub retries: usize,
}

// One shift's indication. No reservation, receivable or future cash flow.
struct InputCover {
    steel: Option<steel_request::SteelShift>,
    account: String,
    firm: String,
    days: f64,
    cash: i64,
    prior: i64,
    fallback: bool,
}

#[derive(Default)]
pub(crate) struct IndustrialCurve {
    pub regular: Vec<(f64, f64)>,
    // Weekly shortage, maximum quantity, delivered price. Physical stock only.
    pub fallback: Vec<(f64, f64, f64)>,
}

/// A current offer for one physical stock center. The host supplies its posted
/// local price, including active trade restrictions; aggregate prices are statistical.
pub struct RetailQuote {
    pub unit_centimes: i64,
    pub amount_centimes: i64,
    stock_center: String,
    commodity_id: String,
    quantity_milli: i64,
}

pub(crate) struct FreightBid {
    pub unit_centimes: i64,
    pub amount_centimes: i64,
    stock_center: String,
    commodity_id: String,
    quantity_milli: i64,
}

pub(crate) struct DistrictCommodity<'a> {
    pub id: &'a str,
    pub unit: &'a str,
    pub base_price_centimes: i64,
    pub basket_weight: f64,
    pub demand_per_resident: f64,
    target_stock_days: f64,
}

impl DistrictCommodity<'_> {
    pub fn price(&self, demand: f64, production: f64, stock: f64) -> (i64, f64) {
        let remaining = stock + production - demand;
        let unmet = (-remaining).max(0.0);
        let multiplier = if demand > 0.0 {
            let target = demand * self.target_stock_days;
            let available = remaining.max(0.0);
            // Keep differences between well-stocked nodes instead of mapping them all
            // to the same discount once the stock is twice the target.
            let pressure = if target + available > 0.0 {
                (target - available) / (target + available)
            } else { 0.0 };
            1.0 + 0.55 * unmet / demand + 0.35 * pressure
        } else { 1.0 };
        let price = ((self.base_price_centimes as f64 * multiplier).round() as i64).max(1);
        (price, unmet)
    }
}

/// A non-clonable right to redeem a specific, already existing stock of
/// wholesale specie. Statistical sales and turnover never create this right.
pub(crate) struct Redeemable(i64);

impl Redeemable {
    pub(crate) fn amount(&self) -> i64 { self.0 }
    pub(crate) fn spend(&mut self, n: i64) {
        assert!((0..=self.0).contains(&n));
        self.0 -= n;
    }
    #[cfg(test)]
    pub(crate) fn fixture(n: i64) -> Self { Self(n) }
}

pub struct Market {
    pub id: String,
    pub commodities: BTreeMap<String, CommodityState>,
    pub gold_reserve_units: f64,
    convertible: Redeemable,
    // Deterministically rebuilt from the frozen market roster, not a balance.
    opening_metal_ceiling: i64,
    historical_money: bool,
    pub(crate) currency_specie: i64,
    import_specie: Redeemable,
    staple_cash: i64,
    staple_deficit: bool,
    pub trade_balance_centimes: i64,
    pub tariff_revenue_centimes: i64,
    daily_totals: Option<DailyTotals>,
    /// Derived for the most recent local settlement only, never used to fund orders.
    pub wholesale_reserve_audit: Option<WholesaleReserveAudit>,
}

#[derive(Default)]
struct DailyTotals {
    demanded: f64,
    produced: f64,
    consumed: f64,
    unmet: f64,
    fulfillment_bp: i64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct CommodityState {
    // An empty shelf refilled by local fabrication; receipts of unknown origin invalidate it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) manufactured_here: bool,
    pub inventory: f64,
    pub price_centimes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    precise_price: Option<i64>,
    /// Local sale ceiling. Never used as the next public closing price.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ask_cap_centimes: Option<i64>,
    /// Observed cost of received stock, including booked freight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    landed_unit_cost: Option<f64>,
    pub demanded: f64,
    pub produced: f64,
    pub consumed: f64,
    pub unmet: f64,
    pub imports: f64,
    pub exports: f64,
}

#[derive(Serialize)]
pub struct MarketFoodFlow<'a> {
    pub commodity: &'a str,
    pub market_unit_mass_kg: u32,
    pub inventory_units: f64,
    pub price_centimes_per_market_unit: i64,
    pub last_settlement: Option<MarketFoodSettlement>,
}

#[derive(Serialize)]
pub struct MarketFoodSettlement {
    pub hour: i64,
    pub modeled_demand_units: f64,
    pub modeled_local_production_units: f64,
    pub removed_from_macro_stock_units: f64,
    pub unmet_modeled_demand_units: f64,
    pub energy_in_removed_stock: Option<FoodEnergyEstimate>,
    pub conditional_energy_in_removed_stock: Option<FoodEnergyEstimate>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shipment {
    pub id: String,
    pub origin: String,
    pub destination: String,
    pub commodity: String,
    pub units: f64,
    pub value_centimes: i64,
    pub dispatch_hour: i64,
    pub arrival_hour: i64,
    pub route_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carriage: Option<TradeCarriage>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TradeCarriage {
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    refrigerated_hold:bool,
    #[serde(default, skip_serializing_if = "SettlementMode::public")]
    pub settlement: SettlementMode,
    /// None denotes a legacy shipment without a dispatch assessment or
    /// non-commercial movement. Some([]) is a contracted zero tariff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_duties: Option<Vec<(String, i64)>>,
    pub reservation: u64,
    pub from: String,
    pub fare_centimes: i64,
    pub arrival_minute: i64,
    pub held: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_since: Option<i64>,
    #[serde(default)]
    pub returning: bool,
    /// Contracting centers survive a change of carrier or intermediate station.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centers: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_markets: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_slots: Option<u32>,
    // A change of routing or booking never creates a second insured interest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marine_premium_centimes: Option<i64>,
    /// Already attested on the supplying shelf at dispatch. Returning or
    /// reselling a mixed consignment cannot re-create this fact at its port.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locally_made_equipment: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kryvyi: Option<Box<short_legs::OreCart>>,
}

/// Physical consignment. The timetable and commercial terms are supplied separately.
pub(crate) struct Cargo<'a> {
    pub origin: &'a str,
    pub receiver: &'a str,
    pub commodity: &'a str,
    pub units: f64,
    pub centers: Option<[String; 2]>,
    pub stock_markets: Option<[String; 2]>,
}

impl MacroEconomy {
    pub(crate) fn rubber_draw_minimum(&self) -> f64 { self.inputs.rubber_draw_minimum() }

    pub(crate) fn initialize(inputs: Arc<MarketInputs>, population: &BTreeMap<String, u64>) -> Self {
        let ceilings = opening_money::metal_ceilings(&inputs, population);
        let mut markets = BTreeMap::new();
        for (unit, country) in &inputs.countries {
            let population = population[unit];
            let commodities = inputs.commodities.iter().map(|commodity| {
                let demand = commodity.daily_demand(population, country.income);
                let factor = country.production_factor(commodity);
                let inventory = if commodity.commodity_id == "electricity_service" { 0. } else {
                    (demand * (8.0 + 22.0 * factor)).max(factor * 40.0)
                };
                (commodity.commodity_id.clone(), CommodityState {
                    inventory, price_centimes: commodity.base_price_centimes, ..Default::default()
                })
            }).collect();
            // Frozen legacy WWOB anchor; fresh circulation and its separate metal backing
            // are denominated once at world opening, never by treating this index as cash.
            let confidence = (country.confidence as f64 / BASIS_POINTS as f64).max(0.1);
            let gold_reserve_units = (population as f64 * country.income as f64 * confidence / 1_000_000.0).max(1.0);
            // One day's imported goods float out of the existing seven-day
            // wholesale reserve (same horizon as local working advances).
            // Remove that day's backing from the general till, not in addition.
            let imports = gold_reserve_units.floor() as i64 / 7;
            let gold_reserve_units = gold_reserve_units - imports as f64;
            markets.insert(unit.clone(), Market {
                id: format!("market:legacy_aggregate:{unit}"),
                commodities,
                gold_reserve_units,
                convertible: Redeemable(gold_reserve_units.floor() as i64),
                opening_metal_ceiling: ceilings[unit], historical_money: false,
                currency_specie: 0,
                import_specie: Redeemable(imports),
                staple_cash: 0,
                staple_deficit: false,
                trade_balance_centimes: 0,
                tariff_revenue_centimes: 0,
                daily_totals: None,
                wholesale_reserve_audit: None,
            });
        }
        Self { minerals: crate::mineral_lifecycle::opening().clone(),
            input_inquiries: BTreeMap::new(),
            susu_inquiry: None,
            machine_close: None,
            kumazawa_inquiry: None,
            trade_sequence: 0, inputs, markets, shipments: BTreeMap::new(), trade_positions: BTreeMap::new(), shipment_view: Default::default(), customs_index: Default::default(), last_arrivals: Vec::new(), settled_cargo: Vec::new(), last_settlement_hour: 0, next_shipment: 1, stock_revision: 0, local: BTreeMap::new(), producer_receipts: BTreeMap::new(), industrial_orders:BTreeMap::new(),industrial_bids:BTreeMap::new(), reorders:BTreeMap::new(), service_requests:BTreeMap::new(), repairs:None, industrial_payroll:BTreeMap::new(), industrial_hours: BTreeMap::new(), industrial_output_milli: BTreeMap::new() }
    }

    // Only existing domestic specie can fund the currency counter.
    pub(crate) fn earmark_currency_specie(&mut self, unit: &str) -> i64 {
        let market = self.markets.get_mut(unit).expect("registered currency market");
        let amount = market.convertible() / 10;
        market.convertible.spend(amount);
        market.withdraw_float(amount as f64);
        market.currency_specie += amount;
        amount
    }

    pub fn markets(&self) -> &BTreeMap<String, Market> {
        &self.markets
    }

    pub(crate) fn reorder_cash(&self, center: &str) -> i64 {
        self.reorders.get(center).map_or(0, |r| r.left())
    }

    // Both the matcher and the actual dispatch use the same ring-fenced
    // sources. Import backing for staples may pay freight as well as goods.
    pub(crate) fn staple_trade_budget(&self, unit: &str, good: &str, ledger: &Ledger) -> i64 {
        let market = &self.markets[unit];
        let due = Self::producer_receipts_due(&self.producer_receipts, unit);
        market.staple_trade_budget(ledger, due, good)
    }

    pub(crate) fn any_staple_budget(&self, unit: &str, ledger: &Ledger) -> i64 {
        let market = &self.markets[unit];
        let due = Self::producer_receipts_due(&self.producer_receipts, unit);
        market.staple_funds(ledger, due)
    }
    pub(crate) fn discretionary_import_budget(&self, unit: &str) -> i64 {
        let market = &self.markets[unit];
        if market.staple_deficit { 0 } else { market.import_budget() }
    }
    pub(crate) fn close_reorders(&mut self) { self.reorders.clear(); }

    /// If the wallet is already short of senior claims, a merchant's
    /// earmarked funding cannot be used to cure a different debt.
    pub(crate) fn spot_cash_shortfall(&self, unit: &str, ledger: &Ledger) -> i64 {
        let m = &self.markets[unit];
        Self::producer_receipts_due(&self.producer_receipts, unit)
            .saturating_add(m.staple_cash).saturating_sub(ledger.market_cash(&m.id)).max(0)
    }

    /// Posted seller receipts remain payable to the producing catchments.
    /// Only the market's unencumbered cash and wholesale reserve fund new orders.
    pub(crate) fn trade_budget(&self, unit: &str, ledger: &Ledger) -> i64 {
        self.markets[unit].available_trade_budget(ledger, Self::producer_receipts_due(&self.producer_receipts, unit))
    }

    #[cfg(test)]
    pub(crate) fn test_only_reorder_funding(&mut self, ledger: &Ledger, center: &str, sale: i64) {
        // Model exhausted backing; the test must use posted retail cash alone.
        let local = self.local.get_mut(center).unwrap();
        let market = self.markets.get_mut(&local.unit).unwrap();
        market.convertible.0 = 0;
        market.import_specie.0 = 0;
        let r = ledger.reorder_limit(center, &market.id, 0, sale, 0).unwrap();
        assert_eq!(r.left(), sale);
        self.reorders.insert(center.into(), r);
        local.sales += sale as f64;
        local.producer_cash += sale as f64;
    }

    #[cfg(test)]
    pub(crate) fn set_test_local_inventory(&mut self, center: &str, good: &str, inventory: f64) {
        let local = self.local.get_mut(center).unwrap();
        let stock = &mut local.goods.get_mut(good).unwrap().inventory;
        let delta = inventory - *stock;
        *stock = inventory;
        self.markets.get_mut(&local.unit).unwrap().commodities.get_mut(good).unwrap().inventory += delta;
        self.stock_revision += 1;
    }

    #[cfg(test)]
    pub(crate) fn exhaust_test_inventory(&mut self, unit: &str, good: &str) {
        let total = self.markets[unit].commodities[good].inventory;
        assert!(total.is_finite() && total >= 0., "{unit} {good}: invalid national stock");
        let stocks: Vec<_> = self.local.values_mut()
            .filter(|node| node.unit == unit)
            .map(|node| &mut node.goods.get_mut(good).unwrap().inventory)
            .collect();
        assert!(!stocks.is_empty(), "{unit} {good}: no local stocks");
        let mut sum = 0.;
        for local in &stocks {
            let stock = **local;
            assert!(stock.is_finite() && stock >= 0., "{unit} {good}: invalid local stock");
            sum += stock;
        }
        assert!((total - sum).abs() <= total.max(1.) * 1e-9,
            "{unit} {good}: national stock {total} differs from local sum {sum}");
        for stock in stocks {
            *stock = 0.;
        }
        self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap().inventory = 0.;
        self.stock_revision += 1;
    }

    pub(crate) fn remit_levy(&mut self, unit: &str, ledger: &mut Ledger, treasury: &str, day: i64, amount: i64) -> io::Result<()> {
        if amount == 0 { return Ok(()); }
        let market = self.markets.get(unit).ok_or_else(|| invalid("unknown fiscal market"))?;
        let id = format!("levy:{unit}:{treasury}:{day}");
        let payer = Ledger::market_account_id(&market.id);
        if ledger.has_payment(&id, &payer, treasury, amount, "market_levy", unit) { return Ok(()); }
        let minute = day.checked_mul(MINUTES_PER_DAY).ok_or_else(|| invalid("invalid levy day"))?;
        if amount < 0 || ledger.unremitted_sales_tax(&market.id, minute) < amount {
            return Err(invalid("domestic levy exceeds collected sale receipts"));
        }
        ledger.transfer(&id, &payer, treasury, amount, minute, "market_levy", unit)
    }

    #[cfg(test)]
    pub(crate) fn fund_scenario_treasury(&mut self, unit: &str, ledger: &mut Ledger, treasury: &str, day: i64, amount: i64) -> io::Result<()> {
        // Explicit, finitely backed setup for scenarios that require a solvent treasury;
        // this is not tax collection and must not manufacture taxable retail turnover.
        self.remit_market_payment(unit, ledger, treasury, day, amount, ("scenario-capital", "service_fee"))
    }

    pub(crate) fn remit_tax(&mut self, unit: &str, ledger: &mut Ledger, treasury: &str, day: i64, amount: i64, customs: bool) -> io::Result<()> {
        if !customs { return self.remit_levy(unit, ledger, treasury, day, amount); }
        self.remit_market_payment(unit, ledger, treasury, day, amount, ("customs", "import_duty"))
    }

    pub(crate) fn remit_opening_official_support(&mut self, unit: &str, ledger: &mut Ledger, treasury: &str, amount: i64) -> io::Result<()> {
        self.remit_market_payment(unit, ledger, treasury, 0, amount, ("official-support-opening", "market_levy"))
    }

    /// Opening material checkout has paid cash into this market and records
    /// the corresponding catchment's gross receivable. Withhold its actual
    /// statutory tax once; the remaining claim belongs entirely to suppliers.
    pub(crate) fn remit_opening_working_levies(&mut self, unit: &str, total_weight: i64,
        fiscal: &[(String, i64, i64)], ledger: &mut Ledger) -> io::Result<()> {
        let market = &self.markets[unit].id;
        let payer = Ledger::market_account_id(market);
        let income = self.inputs.countries[unit].income;
        for (center, node) in self.local.iter_mut().filter(|(_, n)| n.unit == unit) {
            let gross = node.receipts_due;
            if gross <= 0 {continue;}
            let daily = self.inputs.commodities.iter().filter(|g| g.category != "local_service")
                .map(|g| g.daily_demand(node.residents_served as u64, income) * node.goods[&g.commodity_id].unit_price())
                .sum::<f64>().floor().clamp(0., MAX_AMOUNT as f64) as i64;
            let review = (i128::from(daily) * 28).min(i128::from(MAX_AMOUNT));
            for (treasury, weight, rate) in fiscal {
                let assessed = (i128::from(gross).min(review) * i128::from(*weight) * i128::from(*rate)
                    / (i128::from(total_weight) * 10_000)) as i64;
                let amount = assessed.min(ledger.market_cash(market)).min(node.receipts_due);
                if amount <= 0 {continue;}
                ledger.transfer(&format!("opening-levy:{center}:{treasury}"), &payer, treasury,
                    amount, 0, "market_levy", unit)?;
                Self::update_producer_receipts(&mut self.producer_receipts, node, -amount);
            }
        }
        Ok(())
    }

    fn remit_market_payment(&mut self, unit: &str, ledger: &mut Ledger, treasury: &str, day: i64, amount: i64,
        (prefix, kind): (&str, &str)) -> io::Result<()> {
        if amount == 0 { return Ok(()); }
        let receipts_due = Self::producer_receipts_due(&self.producer_receipts, unit);
        let market = self.markets.get_mut(unit).ok_or_else(|| invalid("unknown fiscal market"))?;
        let id = format!("{prefix}:{unit}:{treasury}:{day}");
        let minute = day * MINUTES_PER_DAY;
        let payer = Ledger::market_account_id(&market.id);
        if ledger.has_payment(&id, &payer, treasury, amount, kind, unit) { return Ok(()); }
        let total = if kind == "import_duty" { market.tariff_revenue_centimes.checked_add(amount).ok_or_else(|| invalid("tariff total overflow"))? }
            else { market.tariff_revenue_centimes };
        market.pay_order(ledger, amount, receipts_due, &id, minute, |ledger, _| {
            ledger.transfer(&id, &payer, treasury, amount, minute, kind, unit)
        })?;
        market.tariff_revenue_centimes = total;
        Ok(())
    }

    pub(crate) fn bulk_terms(&self, good: &str) -> Option<(FreightMass, f64, f64)> {
        let item = &self.inputs.commodities[*self.inputs.indexes.get(good)?];
        if item.trade_class != "global_bulk" { return None; }
        self.freight_terms(good)
    }

    pub(crate) fn center_terms(&self, good: &str) -> Option<(FreightMass, f64, f64)> {
        if let Some((_, _, limit)) = fresh_terms(good) {
            let item = &self.inputs.commodities[*self.inputs.indexes.get(good)?];
            return Some((FreightMass(item.unit_mass_kg), 1., limit));
        }
        self.freight_terms(good)
    }

    pub(crate) fn freight_terms(&self, good: &str) -> Option<(FreightMass, f64, f64)> {
        let item = &self.inputs.commodities[*self.inputs.indexes.get(good)?];
        (item.category != "local_service" && item.international_liquidity_units > 0 && item.unit_mass_kg > 0)
            .then_some((FreightMass(item.unit_mass_kg), item.target_stock_days, item.international_liquidity_units as f64))
    }

    pub(crate) fn stock_revision(&self) -> u64 { self.stock_revision }

    pub(crate) fn target_stock_days(&self, good: &str) -> Option<f64> {
        self.inputs.indexes.get(good).map(|&index| self.inputs.commodities[index].target_stock_days)
    }

    pub(crate) fn machine_limit_price(&self, center: &str) -> i64 {
        // An indication for setting a buyer limit, never an executable quote.
        let ticks = self.local[center].goods["machinery"].ask_ticks();
        crate::formal_household::demand::precise_expense(1000, ticks.max(0) as u64) as i64
    }

    pub(crate) fn capital_bids(&self, ledger: &Ledger) -> BTreeMap<String, f64> {
        let mut count = BTreeMap::new();
        for (key, _, limit) in ledger.machine_holds() {
            let Some((_, center)) = key.rsplit_once('|') else { continue };
            if self.local.contains_key(center) && self.machine_limit_price(center) <= limit {
                *count.entry(center.to_owned()).or_default() += 1.;
            }
        }
        count
    }

    pub(crate) fn offer_machine_work(&mut self, bids: BTreeMap<String, f64>,
        inbound: &BTreeMap<(String, String), f64>) {
        for (center, quantity) in bids {
            let arriving = inbound.get(&(center.clone(), "machinery".into())).copied().unwrap_or_default();
            self.industrial_orders.entry(center).or_default().entry("machinery".into())
                .or_default().pending_assets = (quantity - arriving).max(0.);
        }
    }

    pub(crate) fn note_replacement_cost(&mut self, center: String, good: String, cost: f64) {
        // Day-local observation. Never use an unaffordable offer above
        // the scenario ceiling to justify a new bid or a market price.
        if cost <= 4. * self.inputs.commodities[self.inputs.indexes[&good]].base_price_centimes as f64 {
            self.industrial_orders.entry(center).or_default().entry(good)
                .or_default().replacement_cost = cost;
        }
    }

    pub(crate) fn shift_rail_gap(&self, center: &str, good: &str, shelf: f64) -> Option<(f64, f64)> {
        let bids = self.industrial_bids.get(center)?.get(good)?;
        bids.iter().find_map(|bid| {
            let (net, missing) = bid.rail_milli?;
            let gap = missing.min(net - (shelf.max(0.) * 1000.).floor() as i64);
            (gap > 0).then_some((bid.landed_limit, gap as f64 / 1000.))
        })
    }

    /// Descending delivered-price ceilings; each volume is cumulative, not a
    /// second independent order. All tranches share one auction destination.
    pub(crate) fn industrial_freight_curve(&self, center: &str, good: &str,
        minimum: f64, days: f64, shelf: f64, need: f64, ledger: &Ledger) -> IndustrialCurve {
        let mut curve = IndustrialCurve::default();
        let Some(bids) = self.industrial_bids.get(center).and_then(|m| m.get(good)) else {
            return curve;
        };
        let mut tiers: Vec<_> = bids.iter().filter(|b| b.landed_limit >= minimum).collect();
        tiers.sort_by(|a,b| b.landed_limit.total_cmp(&a.landed_limit));
        let mut volume = 0.;
        let mut extra = 0.;
        let (mut eligible, mut extension) = (0., 0.);
        for (i,b) in tiers.iter().enumerate() {
            volume += b.units_per_day * days;
            if let Some(cover) = &b.cover {
                // Recheck after payroll, maintenance and any earlier commitments.
                // The daily rate already nets the factory's prepaid materials.
                let cash = cover.cash.min(ledger.operating_cash(&cover.account, &cover.firm))
                    .saturating_sub(cover.prior).max(0);
                let affordable = (cash as f64 * 1000. / b.landed_limit).floor() / 1000.;
                let increment = (b.units_per_day * (cover.days - days).max(0.)).min(affordable);
                if good == "natural_rubber" { extra += increment; }
                if cover.fallback && increment >= 0.001 {
                    eligible += b.units_per_day * days;
                    extension += increment;
                }
            }
            if tiers.get(i+1).is_some_and(|next| next.landed_limit == b.landed_limit) { continue; }
            let quantity = (volume - shelf).min(need);
            if quantity >= 0.001 { curve.regular.push((quantity, b.landed_limit)); }
            if quantity >= need { break; }
            // Keep the original weekly tier executable if a larger lot fails.
            let extended = (volume + extra - shelf).min(need);
            if extended > quantity && extended >= 0.001 { curve.regular.push((extended, b.landed_limit)); }
            let weekly = eligible - shelf;
            let maximum = (weekly + extension).min(need);
            if weekly > 0. && maximum > quantity && maximum >= 0.001 {
                curve.fallback.push((weekly, maximum, b.landed_limit));
            }
        }
        curve
    }

    /// Ex-works price for a funded order against surplus stock. Keep
    /// replacement inputs, the workshop wage share of value added and any higher
    /// landed cost. Only the share outside the local spot reserve can be discounted.
    pub(crate) fn surplus_input_ask(&self, center: &str, good: &str, posted: f64, surplus: f64) -> f64 {
        let node = &self.local[center];
        let stock = node.goods[good];
        let physical = stock.inventory + node.opening_oil_tonnes(good);
        if surplus < 1. || physical < 1. { return posted; }
        let recipes = crate::formal_population::workforce::production_recipes();
        let mut costs = recipes.iter().filter_map(|recipe| {
            let [out] = recipe.outputs.as_slice() else { return None };
            if out.commodity_id != good || recipe.inputs.is_empty() { return None; }
            Some(recipe.inputs.iter().map(|i| node.goods[&i.commodity_id].input_price() * i.units)
                .sum::<f64>() / out.units)
        });
        let inputs = match costs.next() {
            Some(cost) => cost,
            // Raw suppliers also have a wage bill but no purchased
            // ingredients. Discount only real surplus, never forecast output.
            None if self.inputs.processes.iter().any(|p|
                p.primary_hours(self.inputs.indexes[good]).is_some()) => 0.,
            None => return posted,
        };
        // A mixed output or an ambiguous recipe has no unique replacement cost.
        if costs.next().is_some() || inputs >= posted { return posted; }
        let floor = (inputs + 0.72 * (posted - inputs)).max(stock.landed_unit_cost.unwrap_or_default());
        let share = (surplus / physical).min(1.);
        (posted - (posted - floor).max(0.) * share).max(1.)
    }

    pub(crate) fn district_commodities(&self) -> impl Iterator<Item = DistrictCommodity<'_>> {
        self.inputs.commodities.iter().filter_map(Self::district_terms)
    }

    pub(crate) fn district_commodity(&self, id: &str) -> Option<DistrictCommodity<'_>> {
        Self::district_terms(&self.inputs.commodities[*self.inputs.indexes.get(id)?])
    }

    fn district_terms(item: &Commodity) -> Option<DistrictCommodity<'_>> {
        if item.category == "local_service" || item.unit_name_zh.is_empty() { return None; }
        Some(DistrictCommodity {
            id: &item.commodity_id, unit: &item.unit_name_zh, base_price_centimes: item.base_price_centimes,
            basket_weight: item.base_daily_units_per_million,
            demand_per_resident: item.base_daily_units_per_million / 1_000_000.,
            target_stock_days: item.target_stock_days,
        })
    }

    /// Unadjusted catalogue calibration in market units per person/day.
    pub fn household_catalogue_rate(&self, good: &str) -> Option<HouseholdCommodity<'_>> {
        let item = &self.inputs.commodities[*self.inputs.indexes.get(good)?];
        Some(HouseholdCommodity {
            unit: &item.unit_name_zh,
            mass_kg: item.unit_mass_kg,
            daily_units_per_person: item.base_daily_units_per_million / 1_000_000.0,
        })
    }

    pub fn food_flows(&self, unit: &str) -> Option<impl Iterator<Item = MarketFoodFlow<'_>>> {
        let market = self.markets.get(unit)?;
        let rows = self.inputs.commodities.iter().filter(|commodity| {
            matches!(commodity.category.as_str(), "agricultural_food" | "processed_food")
        });
        Some(rows.map(move |commodity| {
            let state = &market.commodities[&commodity.commodity_id];
            MarketFoodFlow {
                commodity: &commodity.commodity_id,
                market_unit_mass_kg: commodity.unit_mass_kg,
                inventory_units: state.inventory,
                price_centimes_per_market_unit: state.price_centimes,
                last_settlement: market.daily_totals.as_ref().map(|_| {
                    let removed_kg = state.consumed * f64::from(commodity.unit_mass_kg);
                    MarketFoodSettlement {
                        hour: self.last_settlement_hour,
                        modeled_demand_units: state.demanded,
                        modeled_local_production_units: state.produced,
                        removed_from_macro_stock_units: state.consumed,
                        unmet_modeled_demand_units: state.unmet,
                        energy_in_removed_stock: recorded_food_energy(&commodity.commodity_id, removed_kg),
                        conditional_energy_in_removed_stock: conditional_market_food_energy(&commodity.commodity_id, removed_kg),
                    }
                }),
            }
        }))
    }

    pub(crate) fn resident_daily_milli(&self, unit: &str, good: &str) -> f64 {
        if self.last_settlement_hour > 0 {
            let people: f64 = self.local.values().filter(|node| node.unit == unit).map(|node| node.residents_served).sum();
            return self.markets.get(unit).and_then(|m| m.commodities.get(good))
                .map_or(0., |row| 1000.*row.demanded/people.max(1.));
        }
        self.inputs.commodities.iter().find(|c| c.commodity_id == good)
            .zip(self.inputs.countries.get(unit))
            .map_or(0.0, |(commodity, country)| commodity.daily_demand(1, country.income) * 1000.0)
    }

    pub(crate) fn last_rail_order(&self)->Option<&Shipment> {
        self.shipments.get(&self.next_shipment.checked_sub(1)?)
    }
    pub(crate) fn rail_order(&self,reservation:u64)->Option<&Shipment> {
        self.shipments.get(self.trade_positions.get(&reservation)?)
    }

    pub(crate) fn shipment_rows(&self) -> impl Iterator<Item = &Shipment> {
        self.shipments.values()
    }

    pub fn shipments(&self) -> &[Shipment] {
        self.shipment_view.get_or_init(|| self.shipments.values().cloned().collect())
    }

    fn insert_shipment(&mut self, position: u64, shipment: Shipment) {
        if let Some(c) = &shipment.carriage {
            self.trade_positions.insert(c.reservation, position);
        }
        self.shipment_view.take();
        self.shipments.insert(position, shipment);
    }

    fn changed_shipments(&self, transport: &Operations) -> Vec<u64> {
        let mut changed: Vec<_> = transport.trade_events()
            .filter_map(|id| self.trade_positions.get(&id).copied()).collect();
        changed.sort_unstable();
        changed
    }

    /// Paid cargo in custody still belongs to the buyer, but cannot cover a new shortage.
    pub(crate) fn fulfillable_shipments(&self) -> impl Iterator<Item = &Shipment> {
        self.shipments.values().filter(|shipment| {
            shipment.carriage.as_ref().is_none_or(|carriage| !carriage.held && !carriage.returning)
        })
    }

    pub(crate) fn local_customs_arrivals(&self,center:&str)->impl Iterator<Item=&Shipment> {
        let index=self.customs_index.get_or_init(||{
            let mut m=BTreeMap::<String,Vec<usize>>::new();
            for (i,r) in self.last_arrivals.iter().chain(&self.settled_cargo).enumerate() {
                let Some(c)=&r.carriage else {continue};
                if r.origin==r.destination || c.held || c.returning || c.import_duties.as_ref().is_none_or(Vec::is_empty)
                    || !matches!(c.settlement,SettlementMode::OpenMarket|SettlementMode::InternalReference(_))
                    || r.value_centimes<=0 || r.received_units()<=0. {continue;}
                let Some(to)=c.stock_markets.as_ref().map(|pair|pair[1].clone())
                    .or_else(||c.centers.as_ref().map(|pair|format!("market:center:{}",pair[1]))) else {continue};
                if to==self.receiving_market(r) {m.entry(to).or_default().push(i);}
            }
            m
        });
        index.get(center).into_iter().flatten().map(|&i|{
            if i<self.last_arrivals.len() {&self.last_arrivals[i]} else {&self.settled_cargo[i-self.last_arrivals.len()]}
        })
    }

    pub fn last_arrivals(&self) -> &[Shipment] {
        &self.last_arrivals
    }

    pub fn settled_cargo(&self) -> &[Shipment] { &self.settled_cargo }

    pub(crate) fn restore_arrivals(&mut self, arrivals: Vec<Shipment>, settled: Vec<Shipment>, now: i64) -> io::Result<()> {
        let mut ids = self.shipments.values().map(|row| &row.id).collect::<std::collections::BTreeSet<_>>();
        for (row, archived) in arrivals.iter().map(|r| (r,false)).chain(settled.iter().map(|r| (r,true))) {
            let sequence = row.id.strip_prefix("formal_shipment:").and_then(|id| id.parse::<u64>().ok());
            let route = self.inputs.routes.iter().find(|route| route.id == row.route_id);
            if row.commodity == "electricity_service" || !ids.insert(&row.id) || !sequence.is_some_and(|id| (1..self.next_shipment).contains(&id))
                || row.dispatch_hour < 0 || row.dispatch_hour >= row.arrival_hour
                || archived != (row.arrival_hour <= self.last_settlement_hour - HOURS_PER_DAY)
                || row.carriage.as_ref().map_or(row.arrival_hour > self.last_settlement_hour, |c| c.held || c.arrival_minute < 0 || c.arrival_minute > now || c.arrival_minute.checked_add(59).map(|n| n / 60) != Some(row.arrival_hour))
                || !row.units.is_finite() || row.units <= 0.0 || !row.valid_invoice()
                || (row.origin == row.destination && !row.internal_transfer()) || !self.markets.contains_key(&row.origin)
                || !self.markets.get(&row.destination).is_some_and(|market| market.commodities.contains_key(&row.commodity))
                || row.carriage.is_none() && !route.is_some_and(|route| row.dispatch_hour.checked_add(route.duration_hours) == Some(row.arrival_hour)
                    && ((route.origin == row.origin && route.destination == row.destination)
                        || (route.origin == row.destination && route.destination == row.origin)))
            {
                return Err(invalid("invalid completed macro shipment"));
            }
        }
        self.customs_index.take();
        self.last_arrivals = arrivals;
        self.settled_cargo = settled;
        Ok(())
    }

    pub fn last_settlement_hour(&self) -> i64 {
        self.last_settlement_hour
    }

    pub(crate) fn freight_mass(&self, good: &str) -> io::Result<FreightMass> {
        self.inputs.indexes.get(good).map(|&index| &self.inputs.commodities[index]).filter(|item| item.unit_mass_kg > 0)
            .map(|item| FreightMass(item.unit_mass_kg)).ok_or_else(|| invalid("该商品没有可托运的实物质量。"))
    }

    pub fn freight_tonnes(&self, good: &str, units: f64) -> Option<f64> {
        self.freight_mass(good).ok().filter(|_| units >= 0.0 && units.is_finite()).map(|mass| mass.tonnes(units))
    }

    pub(crate) fn resource_commodity(&self, index: usize) -> &str {
        &self.inputs.commodities[index].commodity_id
    }

    pub fn commodity_info(&self, good: &str) -> Option<(&str, &str, &str)> {
        let info = &self.inputs.commodities[*self.inputs.indexes.get(good)?];
        Some((&info.name_zh, &info.category, &info.unit_name_zh))
    }

    pub fn purchasable(&self, good: &str) -> bool {
        self.commodity_info(good).is_some_and(|(_, category, unit)| category != "local_service" && !unit.is_empty())
    }

    /// National statistical benchmark. Purchases use a physical center's RetailQuote.
    pub fn quote(&self, unit: &str, good: &str, quantity_milli: i64) -> io::Result<i64> {
        let state = self.markets.get(unit).and_then(|market| market.commodities.get(good))
            .filter(|_| self.purchasable(good)).ok_or_else(|| invalid("该商品不可购买。"))?;
        state.quote(quantity_milli)
    }

    pub(crate) fn retail_quote(&self, unit: &str, center: &str, good: &str, quantity: i64, price: i64) -> io::Result<RetailQuote> {
        let stock = self.local.get(center).filter(|node| node.unit == unit)
            .and_then(|node| node.goods.get(good)).filter(|_| self.purchasable(good))
            .ok_or_else(|| invalid("unknown local seller or unavailable commodity"))?;
        if price <= 0 || !(1..=MAX_AMOUNT).contains(&quantity) {
            return Err(invalid("invalid local purchase price or quantity"));
        }
        let amount_centimes = stock.quote_at(quantity, stock.ask_ticks_at(price))?;
        Ok(RetailQuote { unit_centimes: price, amount_centimes,
            stock_center: center.into(), commodity_id: good.into(), quantity_milli: quantity })
    }

    pub(crate) fn is_consumable(&self, good: &str) -> bool {
        self.inputs.commodities.iter().any(|commodity| {
            commodity.commodity_id == good && matches!(commodity.category.as_str(),
                "agricultural_food" | "processed_food" | "colonial_consumable" | "household_consumable")
        })
    }

    /// Match the current local offer against existing physical stock. The aggregate
    /// market receives payment and records the inventory total, but supplies no price.
    /// Invoices settle in whole minor units, quantities are thousandths of a catalogue unit.
    pub(crate) fn sell_existing_stock<T>(
        &mut self,
        resident_unit: &str,
        market_id: &str,
        quote: RetailQuote,
        expected_price: i64,
        pay: impl FnOnce(i64) -> io::Result<T>,
    ) -> io::Result<(i64, T)> {
        self.sell_quoted_stock(resident_unit,market_id,quote,expected_price,None,pay)
    }

    // The same local stock, collector, price floor and producer ledger as a
    // retail sale. A funded consumer pool may bid only for uncommitted surplus.
    pub(crate) fn pooled_price(&self, quote:&RetailQuote, reserve:f64)->io::Result<(i64,i64,i64)>{
        let node=&self.local[&quote.stock_center];
        let stock=node.goods[&quote.commodity_id];
        let supply=stock.inventory-reserve.max(node.reserve_shelf(&quote.commodity_id));
        if supply<quote.quantity_milli as f64/1000. || supply<1. {return Err(invalid("本店没有足量可批售余货"));}
        let posted=stock.ask_ticks_at(quote.unit_centimes);
        let ticks=(self.surplus_input_ask(&quote.stock_center,&quote.commodity_id,
            posted as f64/PRICE_SCALE as f64,supply)*PRICE_SCALE as f64).ceil() as i64;
        if ticks>=posted{return Err(invalid("本店当前没有批售优惠"));}
        Ok((posted,ticks,stock.quote_at(quote.quantity_milli,ticks)?))
    }

    pub(crate) fn sell_quoted_stock<T>(&mut self,resident_unit:&str,market_id:&str,
        quote:RetailQuote,expected_price:i64,reserve:Option<f64>,pay:impl FnOnce(i64)->io::Result<T>,
    )->io::Result<(i64,T)>{
        let pooled=reserve.map(|r|self.pooled_price(&quote,r)).transpose()?;
        let RetailQuote { stock_center, commodity_id, quantity_milli, unit_centimes, amount_centimes } = quote;
        let current = self.retail_quote(resident_unit, &stock_center, &commodity_id, quantity_milli, unit_centimes)?;
        if expected_price != current.unit_centimes || amount_centimes != current.amount_centimes {
            return Err(invalid("purchase quote price has changed"));
        }
        let market = self.markets.get_mut(resident_unit).filter(|market| market.id == market_id)
            .ok_or_else(|| invalid("person cannot access this statistical market"))?;
        let state = market.commodities.get_mut(&commodity_id)
            .ok_or_else(|| invalid("commodity is absent from the market"))?;
        let quantity = quantity_milli as f64 / 1000.;
        let amount_centimes=pooled.map_or(amount_centimes,|(_,_,cost)|cost);
        let paid = pay(amount_centimes)?;
        let node = self.local.get_mut(&stock_center).unwrap();
        let ticks = pooled.map_or_else(||node.goods[&commodity_id].ask_ticks_at(unit_centimes),|(_,price,_)|price);
        node.history.fill(&mut self.trade_sequence, self.inputs.indexes[&commodity_id],
            ticks as f64 / PRICE_SCALE as f64, quantity);
        #[cfg(test)]
        l1_split_ledger::mutation(Some(&stock_center), &commodity_id, l1_split_ledger::Kind::SpotOut,
            quantity, node.goods[&commodity_id].inventory);
        node.goods.get_mut(&commodity_id).unwrap().inventory -= quantity;
        if commodity_id == "iron_ore" { node.short_legs.ore_draw(quantity); }
        #[cfg(test)]
        soak::spot(&commodity_id, quantity, ticks, amount_centimes);
        node.record_paid_order(&commodity_id, quantity);
        Self::update_producer_receipts(&mut self.producer_receipts, node, amount_centimes);
        state.inventory = (state.inventory-quantity).max(0.);
        self.stock_revision += 1;
        Ok((amount_centimes, paid))
    }

    /// A consigned lot enters the destination's physical inventory at its effective
    /// local price. Round buyer payouts down; the receiver need not own stock already.
    pub(crate) fn freight_bid(&self, unit: &str, center: &str, good: &str, quantity_milli: i64, price: i64) -> io::Result<FreightBid> {
        let stock = self.local.get(center).filter(|node| node.unit == unit).and_then(|node| node.goods.get(good))
            .filter(|_| self.purchasable(good))
            .ok_or_else(|| invalid("目的地没有接收此货物的市场。"))?;
        if !(1..=MAX_AMOUNT).contains(&quantity_milli) || price <= 0 {
            return Err(invalid("货量或买价无效。"));
        }
        let value = i128::from(quantity_milli) * i128::from(stock.price_ticks_at(price)) / (1000 * i128::from(PRICE_SCALE));
        let amount = i64::try_from(value).ok().filter(|amount| (1..=crate::formal_ledger::MAX_AMOUNT).contains(amount))
            .ok_or_else(|| invalid("货批金额超出可结算范围。"))?;
        Ok(FreightBid { unit_centimes: price, amount_centimes: amount,
            stock_center: center.into(), commodity_id: good.into(), quantity_milli })
    }

    /// Share the two ledger reads across all indicative one-unit bids at this node.
    pub(crate) fn quote_budgets(&self, unit: &str, ledger: &Ledger) -> Vec<i64> {
        let market = &self.markets[unit];
        let due = Self::producer_receipts_due(&self.producer_receipts, unit);
        let cash = market.available_cash(ledger, due);
        let trade = market.available_trade_budget(ledger, due);
        self.inputs.commodities.iter().map(|c| {
            let state = &market.commodities[&c.commodity_id];
            if state.unmet > 0. || state.inventory < state.demanded * c.target_stock_days { trade } else { cash }
        }).collect()
    }

    pub(crate) fn bid_budget(&self, unit: &str, good: &str, ledger: &Ledger) -> i64 {
        let market = &self.markets[unit];
        let state = market.commodities[good];
        let restocking = self.inputs.commodities.iter().find(|c| c.commodity_id == good)
            .is_some_and(|c| state.unmet > 0.0 || state.inventory < state.demanded * c.target_stock_days);
        let receipts_due = Self::producer_receipts_due(&self.producer_receipts, unit);
        if restocking { market.available_trade_budget(ledger, receipts_due) }
        else { market.available_cash(ledger, receipts_due) }
    }

    #[cfg(test)]
    pub(crate) fn receive_player_freight(
        &mut self, unit: &str, bid: FreightBid, expected_price: i64,
        ledger: &mut Ledger, seller: &str, reference: &str, now: i64,
    ) -> io::Result<i64> {
        self.receive_player_freight_reserved(unit, bid, expected_price, ledger, seller, reference, now, None)
    }

    pub(crate) fn receive_player_freight_reserved(
        &mut self, unit: &str, bid: FreightBid, expected_price: i64,
        ledger: &mut Ledger, seller: &str, reference: &str, now: i64, reserved: Option<(&str, i64)>,
    ) -> io::Result<i64> {
        let FreightBid { stock_center, commodity_id: good, quantity_milli, unit_centimes: price, amount_centimes: amount } = bid;
        let current = self.freight_bid(unit, &stock_center, &good, quantity_milli, price)?;
        if expected_price != current.unit_centimes || !(1..=current.amount_centimes).contains(&amount) {
            return Err(invalid("目的地收购报价已变动。"));
        }
        let receipts_due = Self::producer_receipts_due(&self.producer_receipts, unit);
        let stock = self.local.get_mut(&stock_center).filter(|node| node.unit==unit).and_then(|n| n.goods.get_mut(&good))
            .ok_or_else(|| invalid("unknown freight receiver"))?;
        let market = self.markets.get_mut(unit).expect("quoted market");
        let state = market.commodities.get(&good).expect("quoted commodity");
        let inventory = state.inventory + quantity_milli as f64 / 1000.0;
        if !inventory.is_finite() || inventory <= state.inventory {
            return Err(invalid("目的地无法登记这批库存。"));
        }
        if let Some((id, signed_bid)) = reserved {
            // Only unencumbered posted cash may supplement the original voucher.
            let free = market.available_cash(ledger, receipts_due);
            ledger.settle_destination_order(id, &market.id, signed_bid, seller, reference, amount, now, free)?;
        } else {
            market.pay_order(ledger, amount, receipts_due, reference, now, |ledger, market| {
                ledger.pay_market_bid(market, seller, reference, amount, now)
            })?;
        }
        #[cfg(test)]
        soak::resale(&good, quantity_milli, amount);
        #[cfg(test)]
        l1_split_ledger::mutation(Some(&stock_center), &good, l1_split_ledger::Kind::TradeIn,
            quantity_milli as f64 / 1000., stock.inventory);
        stock.manufactured_here = false;
        stock.inventory += quantity_milli as f64 / 1000.;
        market.commodities.get_mut(&good).unwrap().inventory = inventory;
        let units = quantity_milli as f64 / 1000.;
        self.local.get_mut(&stock_center).unwrap().history.fill(&mut self.trade_sequence,
            self.inputs.indexes[&good], amount as f64 / units, units);
        self.stock_revision += 1;
        Ok(amount)
    }

    pub(crate) fn restore(
        inputs: Arc<MarketInputs>,
        population: &BTreeMap<String, u64>,
        value: &Value,
        clock: GameClock,
    ) -> io::Result<Self> {
        let state = map(value)?;
        let migration = CatalogMigration::for_snapshot(value)?;
        let last_day = integer(field(state, "last_day_index")?)?;
        let expected_day = if clock.current_day() == 0 { -1 } else { clock.current_day() };
        if field(state, "schema_id")?.as_str() != Some("formal_world_economy_state_v6")
            || integer(field(state, "total_hour")?)? != clock.current_hour()
            || last_day != expected_day
        {
            return Err(invalid("saved macro economy does not match its formal clock"));
        }
        let mut economy = Self::initialize(inputs, population);
        economy.stock_revision = 1;
        economy.last_settlement_hour = last_day.max(0) * HOURS_PER_DAY;
        let markets = map(field(state, "market_states")?)?;
        // Only the complete, frozen 50-market catalogue may acquire the eleven
        // additions. They retain their deterministic opening stock and gold,
        // with no invented past activity; every old market is restored below.
        let added = migration.added_units();
        if markets.len() + added.len() != economy.markets.len()
            || added.iter().any(|unit| !economy.markets.contains_key(*unit))
        {
            return Err(invalid("saved market roster differs from the formal world"));
        }
        for pair in markets {
            let row = map(&pair[1])?;
            let unit = text(row, "source_economic_aggregate_id")?;
            let market = economy.markets.get_mut(unit)
                .ok_or_else(|| invalid("unknown market in saved macro economy"))?;
            if pair[0].as_str() != Some(market.id.as_str())
                || text(row, "market_id")? != market.id
                || integer(field(row, "last_settlement_hour")?)? != economy.last_settlement_hour
            {
                return Err(invalid("saved market identity or settlement hour mismatch"));
            }
            market.restore(row)?;
        }
        economy.next_shipment = u64::try_from(integer(field(state, "next_shipment_sequence")?)?)
            .ok().filter(|&sequence| sequence > 0).ok_or_else(|| invalid("invalid shipment sequence"))?;
        let mut ids = std::collections::BTreeSet::new();
        for row in tagged(field(state, "shipments")?, "array")? {
            let shipment = Shipment::restore(map(row)?)?;
            let sequence = shipment.id.strip_prefix("formal_shipment:").and_then(|suffix| suffix.parse::<u64>().ok())
                .filter(|&sequence| sequence > 0 && sequence < economy.next_shipment);
            let valid_route = economy.inputs.routes.iter().any(|route| route.id == shipment.route_id &&
                ((route.origin == shipment.origin && route.destination == shipment.destination)
                || (route.destination == shipment.origin && route.origin == shipment.destination)));
            if shipment.commodity == "electricity_service" || !sequence.is_some_and(|id| ids.insert(id))
                || shipment.dispatch_hour < 0 || shipment.dispatch_hour > clock.current_hour()
                || shipment.settlement().public() && shipment.dispatch_hour > economy.last_settlement_hour
                || (shipment.carriage.is_none() && shipment.arrival_hour <= economy.last_settlement_hour) || shipment.arrival_hour <= shipment.dispatch_hour
                || shipment.units <= 0.0 || !shipment.valid_invoice()
                || matches!(shipment.settlement(), SettlementMode::Relief(t)
                    if t.custody_since.is_some_and(|at| at > clock.snapshot().total_minutes))
                || (shipment.origin == shipment.destination && !shipment.internal_transfer()) || !economy.markets.contains_key(&shipment.origin)
                || shipment.carriage.is_none() && !valid_route
                || !economy.markets.get(&shipment.destination).is_some_and(|m| m.commodities.contains_key(&shipment.commodity))
            {
                return Err(invalid("invalid saved macro shipment"));
            }
            if shipment.carriage.as_ref().is_some_and(|c| economy.trade_positions.contains_key(&c.reservation)) {
                return Err(invalid("duplicate cargo reservation"));
            }
            economy.insert_shipment(economy.shipments.len() as u64, shipment);
        }
        Ok(economy)
    }

    /// Values owned by the daily market simulation, in the original save schema.
    /// The composition root supplies the evidence references and seller accounts.
    pub fn persistent_fields(&self, clock: GameClock) -> [(&'static str, Value); 7] {
        let markets = self.markets.iter().map(|(unit, market)| {
            (market.id.as_str(), market.snapshot(unit, self.last_settlement_hour))
        });
        let shipments = self.shipments.values().map(Shipment::snapshot).collect::<Vec<_>>();
        let last_day = if self.last_settlement_hour == 0 { -1 } else { self.last_settlement_hour / HOURS_PER_DAY };
        [
            ("schema_id", json!("formal_world_economy_state_v6")),
            ("catalog_version", typed_int(catalog::CURRENT_VERSION)),
            ("total_hour", typed_int(clock.current_hour())),
            ("market_states", typed_map(markets)),
            ("shipments", json!(["array", shipments])),
            ("next_shipment_sequence", typed_int(self.next_shipment as i64)),
            ("last_day_index", typed_int(last_day)),
        ]
    }

    pub(crate) fn check_responsibility(
        &self, population: &BTreeMap<String, u64>, managed_population: &BTreeMap<String, u64>,
    ) -> io::Result<()> {
        if population.len() != self.markets.len() || self.markets.keys().any(|id| !population.contains_key(id))
            || managed_population.iter().any(|(id, managed)| population.get(id).is_none_or(|total| managed > total))
        {
            return Err(invalid("invalid macro population responsibility"));
        }
        Ok(())
    }

    // The simulation owner calls this with the formal clock and current
    // population responsibility at each day boundary.
    #[cfg(test)]
    pub(crate) fn begin_settlement(
        &mut self,
        clock: GameClock,
        population: &BTreeMap<String, u64>,
        managed_population: &BTreeMap<String, u64>,
        transport: &mut Operations,
        ledger: &mut Ledger,
    ) -> io::Result<usize> {
        self.begin_settlement_with_rail(clock,population,managed_population,transport,ledger,&mut |_,_,_,_,_|Ok(()))
    }

    pub(crate) fn begin_settlement_with_rail(
        &mut self,
        clock: GameClock,
        population: &BTreeMap<String, u64>,
        managed_population: &BTreeMap<String, u64>,
        transport: &mut Operations,
        ledger: &mut Ledger,
        rail: &mut impl FnMut(&crate::transport::operations::Plan,&mut Ledger,u64,&str,i64)->io::Result<()>,
    ) -> io::Result<usize> {
        if self.last_settlement_hour.checked_add(HOURS_PER_DAY) != Some(clock.current_hour())
            || clock.snapshot().total_minutes % MINUTES_PER_DAY != 0
        {
            return Err(invalid("macro settlement requires the next daily boundary"));
        }
        self.check_responsibility(population, managed_population)?;
        // Close yesterday's stock before deliveries at the midnight boundary.
        self.settle_warehouses(clock.snapshot().total_minutes, ledger)?;
        self.industrial_bids.clear();
        self.input_inquiries.clear();
        self.susu_inquiry = None;
        self.reorders.clear();
        self.service_requests.clear();
        self.repairs = None;
        let hour = clock.current_hour();
        for market in self.markets.values_mut() {
            for state in market.commodities.values_mut() {
                state.imports = 0.0;
            }
        }
        for node in self.local.values_mut() {
            for row in node.goods.values_mut() { row.imports = 0.; }
        }
        let minute = clock.snapshot().total_minutes;
        self.customs_index.take();
        self.last_arrivals.retain(|row| {
            if row.arrival_hour > hour - HOURS_PER_DAY { return true; }
            self.settled_cargo.push(row.clone());
            false
        });
        let claims = ledger.disputed_shipments();
        self.settled_cargo.retain(|row| {
            let delivered = row.carriage.as_ref().map_or(row.arrival_hour * 60, |c| c.arrival_minute);
            delivered >= minute - crate::formal_ledger::WINDOW || claims.contains(row.id.as_str())
        });
        drop(claims);
        // The transport clock has already delivered and assessed intraday
        // receipts. Include them in this day's supply without posting stock,
        // money or duties again. Midnight arrivals append below.
        for row in &self.last_arrivals {
            if matches!(row.settlement(), SettlementMode::Relief(_)) { continue; }
            let center = self.receiving_market(row);
            self.local.get_mut(&center).unwrap().goods.get_mut(&row.commodity).unwrap().imports += row.received_units();
            self.markets.get_mut(&row.destination).unwrap().commodities.get_mut(&row.commodity).unwrap().imports += row.received_units();
        }
        let first_arrival = self.last_arrivals.len();
        self.deliver_legacy_shipments(hour);
        self.settle_transport_with_rail(transport, ledger, minute,rail)?;

        for (id,node) in &mut self.local {
            let paid = ledger.redeem_producer_receipts(&self.markets[&node.unit].id,id,node.receipts_due,minute)?;
            Self::update_producer_receipts(&mut self.producer_receipts, node, -paid);
            node.producer_cash += paid as f64;
            node.sales += paid as f64;
            if self.inputs.industry_machine_carry {
                node.roll_paid_orders_with_machine_carry(true);
            } else {
                node.roll_paid_orders();
            }
        }
        Ok(first_arrival)
    }

    #[cfg(test)]
    pub(crate) fn finish_settlement(&mut self, clock: GameClock, inputs: &BTreeMap<String, LocalInputs>) -> io::Result<()> {
        self.settle_local_markets(inputs)?;
        self.close_trade_day(clock.current_day());
        self.last_settlement_hour = clock.current_hour();
        self.stock_revision += 1;
        Ok(())
    }

    fn deliver_legacy_shipments(&mut self, hour: i64) {
        if self.shipments.len() == self.trade_positions.len() { return; }
        let arrived: Vec<_> = self.shipments.extract_if(.., |_, row|
            row.carriage.is_none() && row.arrival_hour <= hour).collect();
        if !arrived.is_empty() { self.shipment_view.take(); }
        for (_, shipment) in arrived { self.deliver(shipment); }
    }

    pub(crate) fn receiving_market(&self, shipment: &Shipment) -> String {
        shipment.carriage.as_ref().and_then(|c| c.stock_markets.as_ref().map(|ids| ids[1].clone())
            .or_else(|| c.centers.as_ref().map(|ids| format!("market:center:{}", ids[1]))))
            .filter(|id| self.local.get(id).is_some_and(|node| node.unit == shipment.destination))
            .unwrap_or_else(|| self.markets[&shipment.destination].id.clone())
    }

    pub(crate) fn pooled_bunker_market<'a>(&'a self, transport: &Operations, shore: &str)
        -> Option<(&'a str, String)> {
        let network = transport.network();
        let (unit, market) = self.markets.get_key_value(network.unit_at(shore)?)?;
        if shore == aden::SHORE && self.inputs.industry_aden_coal {
            return (unit == aden::UNIT && self.local.get(aden::CENTER)
                .is_some_and(|m| &m.unit == unit && m.aden.is_some())).then(|| (unit.as_str(), aden::CENTER.into()));
        }
        if shore == susu::SHORE {
            return (self.inputs.industry_susu && self.local.get(susu::CENTER)
                .is_some_and(|n| &n.unit == unit && n.susu.is_some())).then(|| (unit.as_str(), susu::CENTER.into()));
        }
        let center = format!("market:center:{shore}");
        if self.local.get(&center).is_some_and(|m| &m.unit == unit) { return Some((unit, center)); }
        // The national warehouse is physically at its established capital.
        // Do not teleport reserve coal from it to an unstocked remote quay.
        let station = network.routing_node(shore)?;
        if network.market_capital(unit).and_then(|capital| network.routing_node(capital)) == Some(station) {
            return Some((unit, market.id.clone()));
        }
        // The quay uses the operating hub ID, while a census warehouse can
        // retain its place ID. A matching name alone never establishes access.
        let (jurisdiction, city) = station.strip_prefix("hub:")?.split_once(':')?;
        if jurisdiction != unit.as_str() { return None; }
        let place = format!("place:{city}");
        if network.routing_node(&place) != Some(station) || network.unit_at(&place)? != unit.as_str() {
            return None;
        }
        let center = format!("market:center:{place}");
        self.local.get(&center).filter(|m| &m.unit == unit).map(|_| (unit.as_str(), center))
    }

    pub(crate) fn quote_pooled_call(&self, transport: &Operations, shore: &str, kg: i64)
        -> io::Result<crate::transport::operations::BunkerCall> {
        let (unit, center) = self.pooled_bunker_market(transport, shore)
            .ok_or_else(|| invalid(format!("装料码头 {shore} 没有相连的本地燃料货架。")))?;
        let estimate = if shore == susu::SHORE { self.susu_quote(kg)? }
            else if shore == aden::SHORE && self.inputs.industry_aden_coal { self.aden_rate(kg, false)? }
            else { self.construction_input_quote(unit, &center, "coal", kg)? };
        Ok(crate::transport::operations::BunkerCall { unit: unit.to_owned(),
            center, good: "coal".into(), kg, estimate })
    }

    pub(crate) fn quote_pooled_sea(&self, transport: &Operations, plan: Plan, traffic: Traffic, latest: i64)
        -> io::Result<Plan> {
        transport.price_pooled_steam(plan, traffic, latest, |shore, kg| self.quote_pooled_call(transport, shore, kg))
    }

    pub(crate) fn validate_pooled_bunkers(&self, ledger: &Ledger, transport: &Operations, reservation: u64)
        -> io::Result<()> {
        if !transport.plan(reservation).is_some_and(Plan::pooled_steam) { return Ok(()); }
        for (index, leg, call, at, boarded) in transport.booked_bunker_calls(reservation) {
            let (unit, center) = transport.bunker_shore(&leg.from)
                .and_then(|shore| self.pooled_bunker_market(transport, shore))
                .ok_or_else(|| invalid("班轮装料码头缺少本地货架。"))?;
            let receipt = format!("marine_bunker_call:{reservation}:{index}");
            let seller = Ledger::market_account_id(&self.markets[unit].id);
            let amount = ledger.posted_amount(&receipt, TRANSPORT_ACCOUNT, &seller, "goods", &call.good);
            let cached = transport.cached_public_bunker_payment(reservation)
                .filter(|&(k,_)| k == index).map(|(_,n)| n);
            if call.unit != unit || call.center != center || cached.is_some_and(|n| amount != Some(n)) || if boarded {
                amount.is_none_or(|n| !(1..=call.estimate).contains(&n)) || ledger.payment_minute(&receipt) != Some(at)
            } else { ledger.payment(&receipt).is_some() } {
                #[cfg(test)]
                eprintln!("bunker receipt {reservation}/{index} {}/{} vs {unit}/{center}, boarded={boarded} at {at}, paid {amount:?} on {:?}, estimate {} cached {cached:?}",
                    call.unit, call.center, ledger.payment_minute(&receipt), call.estimate);
                return Err(invalid("班轮装料与实付款凭证不符。"));
            }
        }
        Ok(())
    }

    /// Historical low-level fixture, with no contracted customs terms.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn book_trade(&mut self, origin: &str, receiver: &str, commodity: &str, units: f64, value: i64,
        plan: Plan, centers: Option<[String; 2]>, stock_markets: Option<[String; 2]>, transport: &mut Operations,
        ledger: &mut Ledger, hour: i64,
    ) -> io::Result<()> {
        let cargo = Cargo { origin, receiver, commodity, units, centers, stock_markets };
        self.dispatch_cargo(cargo, plan, SettlementMode::OpenMarket, value, transport, ledger, hour * MINUTES_PER_HOUR)
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub(crate) fn dispatch_cargo(&mut self, cargo: Cargo<'_>, plan: Plan, settlement: SettlementMode,
        value: i64, transport: &mut Operations, ledger: &mut Ledger, now: i64,
    ) -> io::Result<()> {
        self.dispatch_cargo_with_duty(cargo, plan, settlement, value, transport, ledger, now, None)
    }

    // Legacy fixture only: a one-off public order must not obtain a new
    // single-buyer allowance outside the production auction.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dispatch_cargo_with_duty(&mut self, cargo: Cargo<'_>, plan: Plan, settlement: SettlementMode,
        value: i64, transport: &mut Operations, ledger: &mut Ledger, now: i64,
        import_duties: Option<Vec<(String, i64)>>,
    ) -> io::Result<()> {
        // A single negotiated transfer has no public auction. For a
        // standalone public quote plan exactly one buyer by the same rules.
        let target = cargo.stock_markets.as_ref().map_or(&self.markets[cargo.receiver].id, |m| &m[1]);
        let day = now / MINUTES_PER_DAY;
        let mut buyers = BTreeMap::new();
        if settlement.public() {
            let mut order = DailyBuyer::request(day, cargo.receiver, target, cargo.commodity);
            order.consider(MAX_AMOUNT, cargo.receiver != cargo.origin);
            buyers.insert(0, order);
            self.approve_buyers(day, &mut buyers, ledger);
        }
        self.dispatch_order(cargo, plan, settlement, value, transport, ledger, now, import_duties, buyers.get_mut(&0))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dispatch_order(&mut self, cargo: Cargo<'_>, plan: Plan, settlement: SettlementMode,
        value: i64, transport: &mut Operations, ledger: &mut Ledger, now: i64,
        import_duties: Option<Vec<(String, i64)>>, budget: Option<&mut DailyBuyer>,
    ) -> io::Result<()> {
        let plan = self.quote_pooled_sea(transport, plan, Traffic::Trade, i64::MAX)?;
        if !plan.canal_dues_allowed(ledger,!matches!(settlement,SettlementMode::DirectAllocation))
            || plan.pooled_steam() && matches!(settlement, SettlementMode::DirectAllocation)
        { return Err(invalid("海运燃料及运河通行须有实付运费。")); }
        if settlement.public() != budget.is_some() {
            return Err(invalid("dispatch mode and buyer voucher disagree"));
        }
        if let Some(duties) = &import_duties {
            if matches!(settlement, SettlementMode::DirectAllocation)
                || Ledger::import_quote_total(duties)? > value {
                return Err(invalid("invalid contracted import tax"));
            }
        }
        let Cargo { origin, receiver, commodity, units, centers, stock_markets } = cargo;
        let source = stock_markets.as_ref().map_or(&self.markets[origin].id, |ids| &ids[0]).clone();
        let destination = stock_markets.as_ref().map_or(&self.markets[receiver].id, |ids| &ids[1]).clone();
        let slots = self.freight_mass(commodity)?.slots(units)?;
        let bulk = matches!(&settlement, SettlementMode::OpenMarket) && stock_markets.is_some();
        let dedicated = susu::dedicated(centers.as_ref());
        if destination == aden::CENTER && centers.as_ref().is_some_and(|p| p[1] == aden::SHORE)
            && !(self.inputs.industry_aden_coal && bulk && plan.pooled_steam() && import_duties.is_some()
                && centers.as_ref().is_some_and(|p| aden::endpoints(commodity,origin,receiver,p,stock_markets.as_ref())
                    && transport.freight_terminal(&p[0]) == Some(plan.route().from.as_str())
                    && plan.route().to == p[1]
                    && plan.route().legs.last().is_some_and(|l| transport.bunker_shore(&l.from) == Some(aden::SHORE)))) {
            return Err(invalid("invalid Aden coal consignment"));
        }
        if dedicated != susu::uses_quay(&plan) { return Err(invalid("Susu route and stock ticket disagree")); }
        if dedicated && !(self.inputs.industry_susu && bulk && plan.pooled_steam()
            && import_duties.is_some() && susu::endpoints(commodity, centers.as_ref(), stock_markets.as_ref())
            && centers.as_ref().is_some_and(|p| plan.route().from == p[0] && plan.route().to == p[1])) {
            return Err(invalid("invalid Susu invoice or endpoint"));
        }
        if !plan.heavy.is_empty() && (commodity!="iron_ore" || !matches!(&settlement,SettlementMode::OpenMarket))
            || slots != plan.load_units() || source == destination
            || !self.local.get(&source).is_some_and(|s| s.unit == origin && s.goods.get(commodity).is_some_and(|g|
                if dedicated && source == susu::CENTER { s.susu.as_ref().is_some_and(|p| p.stock(commodity) >= units) }
                else { g.inventory >= units || (bulk && s.bulk_inventory(commodity) >= units) }))
            || !self.local.get(&destination).is_some_and(|s| s.unit == receiver && s.goods.contains_key(commodity)) {
            return Err(invalid("invalid freight load, stock or destination"));
        }
        if plan.route().carrier_account_id.as_deref().is_some_and(|id| !ledger.is_carrier_account(id)) {
            return Err(invalid("invalid macro carrier account"));
        }
        if !settlement.public() {
            let aggregate = self.markets[origin].commodities[commodity].inventory;
            let available = self.local[&source].goods[commodity].inventory;
            let receiving = self.local[&destination].goods[commodity].inventory;
            if aggregate < units || aggregate - units >= aggregate || available - units >= available
                || receiving + units <= receiving {
                return Err(invalid("insufficient or unrepresentable transfer stock"));
            }
        }
        let premium = if settlement.insured() && origin != receiver && import_duties.is_some() {
            marine_premium(transport.marine_cover_bp(plan.route()), value)
        } else { 0 };
        let cooled=self.voyage_cooling(&source,commodity,&plan,now)>0;
        let plan=plan.with_goods(self.freight_mass(commodity)?.grams(units));
        let booking = transport.prepare_trade(plan)?;
        let plan = booking.plan();
        let arrival = plan.arrival_minute();
        let shipment = Shipment {
            id: format!("formal_shipment:{}", self.next_shipment), origin: origin.into(), destination: receiver.into(),
            commodity: commodity.into(), units, value_centimes: value, dispatch_hour: now / MINUTES_PER_HOUR,
            arrival_hour: (arrival + 59) / 60, route_id: carriage_corridor(plan).into(),
            carriage: Some(TradeCarriage {
                refrigerated_hold:cooled,
                kryvyi: None,
                marine_premium_centimes: (premium > 0).then_some(premium),
                locally_made_equipment: matches!(commodity,"machinery"|"railway_equipment")
                    && self.local[&source].goods[commodity].manufactured_here,
                stock_markets, centers, reservation: booking.id(), from: plan.route().from.clone(), fare_centimes: settlement.fare(plan),
                arrival_minute: arrival, held: false, held_since: None, returning: false, mass_slots: Some(slots), settlement, import_duties,
            }),
        };
        if !shipment.valid_invoice() { return Err(invalid("invalid dispatch invoice")); }
        self.settle_dispatch(&shipment, &source, &destination, ledger, now, budget)?;
        let ticket = booking.commit();
        if cooled {self.local.get_mut(&source).unwrap().warehouse.as_mut().unwrap().cold.bunkered=false;}
        self.release_stock(&source, shipment, now);
        transport.burn_baku_lot(ticket, now, self, ledger);
        Ok(())
    }

    // All fallible work is complete. A single withdrawal creates a single in-transit lot.
    fn release_stock(&mut self, source: &str, mut shipment: Shipment, now: i64) {
        let units = shipment.units;
        let node = self.local.get_mut(source).unwrap();
        if !shipment.settlement().public() {
            *node.private_exports.entry(shipment.commodity.clone()).or_default() += units;
            if matches!(shipment.settlement(), SettlementMode::DirectAllocation) {
                *node.allocated_exports.entry(shipment.commodity.clone()).or_default() += units;
            }
        }
        // The warehouse is distinct from shelf stock claimed by private owners.
        let issued = if shipment.commodity == "kerosene" && matches!(shipment.settlement(), SettlementMode::OpenMarket)
            && shipment.carriage.as_ref().is_some_and(|c| c.stock_markets.is_some()) {
            if shipment.carriage.as_ref().is_some_and(|c| susu::dedicated(c.centers.as_ref())) {
                node.susu.as_mut().unwrap().issue(units)
            } else { node.shanghai_oil.as_mut().map_or(0., |lot| lot.dispatch(units)) }
        } else { 0. };
        let stock = node.goods.get_mut(&shipment.commodity).unwrap();
        if shipment.commodity == "iron_ore" && self.inputs.industry_ore_origin {
            // A restored intraday warehouse never inherits a closing lot.
            let cart = if now % MINUTES_PER_DAY == 0 {
                node.short_legs.ore_issue(now / MINUTES_PER_DAY, stock.inventory, units)
            } else {
                node.short_legs.ore_draw(units);
                None
            };
            if let Some(c) = shipment.carriage.as_mut().filter(|c|
                matches!(c.settlement, SettlementMode::OpenMarket) && c.stock_markets.is_some()) {
                c.kryvyi = cart.map(Box::new);
            }
        }
        #[cfg(test)]
        soak::stock_transfer(&shipment.commodity, -units);
        #[cfg(test)]
        l1_split_ledger::mutation(Some(source), &shipment.commodity, l1_split_ledger::Kind::Dispatch,
            units, stock.inventory + issued);
        let shelf = units - issued;
        stock.inventory = (stock.inventory - shelf).max(0.);
        stock.exports += units;
        let good = self.markets.get_mut(&shipment.origin).unwrap().commodities.get_mut(&shipment.commodity).unwrap();
        good.inventory = (good.inventory - shelf).max(0.);
        good.exports += units;
        #[cfg(test)]
        {
            l1_split_ledger::transit(self, &shipment, "dispatch", units);
            if !shipment.settlement().public() {
                l1_split_ledger::transit(self, &shipment, "explicit_org_dispatch", units);
            }
        }
        self.insert_shipment(self.next_shipment, shipment);
        self.next_shipment += 1;
        self.stock_revision += 1;
    }

    fn deliver(&mut self, shipment: Shipment) {
        let key = self.receiving_market(&shipment);
        let net = shipment.received_units();
        if net < shipment.units {
            let loss = self.local.get_mut(&key).unwrap().cargo_losses
                .entry(shipment.commodity.clone()).or_default();
            loss.units += shipment.units - net;
            loss.centimes += (shipment.value_centimes as f64 * (1. - net / shipment.units)).round() as i128;
        }
        self.unload_hold(&key,&shipment);
        self.record_arrival_cost(&shipment, &key);
        #[cfg(test)]
        {
            l1_split_ledger::transit(self, &shipment, "arrival", net);
            l1_split_ledger::transit(self, &shipment, "loss", shipment.units - net);
            l1_split_ledger::transit(self, &shipment, "closed_gross", shipment.units);
            if !shipment.settlement().public() {
                l1_split_ledger::transit(self, &shipment, "explicit_org_arrival", net);
            }
        }
        if matches!(shipment.settlement(), SettlementMode::Relief(_)) {
            if net > 0. {
                *self.local.get_mut(&key).unwrap().relief_food.entry(shipment.commodity.clone()).or_default() += net;
            }
        } else {
            self.land_cargo(&key, &shipment, &shipment.destination, net);
        }
        self.customs_index.take();
        self.last_arrivals.push(shipment);
        self.stock_revision += 1;
    }

    fn land_cargo(&mut self, key: &str, row: &Shipment, destination: &str, units: f64) {
        if key == aden::CENTER && aden::bound(row) {
            let node = self.local.get_mut(key).unwrap();
            let port = node.aden.as_mut().unwrap();
            #[cfg(test)]
            soak::stock_transfer("coal", units);
            #[cfg(test)]
            l1_split_ledger::mutation(Some(key), "coal", l1_split_ledger::Kind::Arrival, units, port.stock());
            port.land(units);
            node.goods.get_mut("coal").unwrap().imports += units;
            self.markets.get_mut(destination).unwrap().commodities.get_mut("coal").unwrap().imports += units;
            return;
        }
        if key == susu::CENTER && row.carriage.as_ref().is_some_and(|c| susu::dedicated(c.centers.as_ref())) {
            let node = self.local.get_mut(key).unwrap();
            let port = node.susu.as_mut().unwrap();
            #[cfg(test)]
            soak::stock_transfer(&row.commodity, units);
            #[cfg(test)]
            l1_split_ledger::mutation(Some(key), &row.commodity, l1_split_ledger::Kind::Arrival,
                units, port.stock(&row.commodity));
            port.land(&row.commodity, units, &row.id);
            node.goods.get_mut(&row.commodity).unwrap().imports += units;
            self.markets.get_mut(destination).unwrap().commodities.get_mut(&row.commodity).unwrap().imports += units;
        } else { self.receive_stock(key, &row.commodity, destination, units); }
    }

    fn receive_stock(&mut self, key: &str, commodity: &str, destination: &str, units: f64) {
        let stock = self.local.get_mut(key).unwrap().goods.get_mut(commodity).unwrap();
        #[cfg(test)]
        soak::stock_transfer(commodity, units);
        #[cfg(test)]
        l1_split_ledger::mutation(Some(key), commodity, l1_split_ledger::Kind::Arrival,
            units, stock.inventory);
        stock.manufactured_here = false;
        stock.inventory += units;
        stock.imports += units;
        let good = self.markets.get_mut(destination).unwrap().commodities.get_mut(commodity).unwrap();
        good.inventory += units;
        good.imports += units;
    }

    pub(crate) fn reservation_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.shipments.values().filter_map(|s| s.carriage.as_ref().map(|c| c.reservation))
            .chain(self.local.get(assam::CENTER).and_then(|n| n.assam.as_ref()?.reservation()))
    }

    // Equipment is sourced at an actual freight terminal. Scenario assumption:
    // 100 kg of capital goods per additional tonne of directional capacity.
    pub(crate) fn buy_freight_equipment(&mut self, center: &str, capacity: u32, available: i64,
        ledger: &mut Ledger, now: i64, receipt: &str) -> io::Result<Option<(u32, String, String, i64)>> {
        let Some(node) = self.local.get(center) else { return Ok(None) };
        let unit = node.unit.clone();
        let market = self.markets[&unit].id.clone();
        let equipment = self.inputs.commodities.iter()
            .filter(|g| g.category == "capital_good" && g.unit_mass_kg > 0)
            .filter_map(|g| {
                // Buy a smaller tranche when the till or stock cannot cover all slots.
                let id = &g.commodity_id;
                let kg = i64::from(g.unit_mass_kg);
                let mut low = 0;
                let mut high = capacity;
                let mut best = None;
                while low < high {
                    let slots = low + (high - low).div_ceil(2);
                    let milli = (i64::from(slots) * 100_000 + kg - 1) / kg;
                    let price = self.construction_input_quote(&unit, center, id, milli).ok();
                    if let Some(cost) = price.filter(|&c| c > 0 && c <= available.min(MAX_AMOUNT - node.receipts_due)) {
                        best = Some((std::cmp::Reverse(slots), cost, id.clone(), milli));
                        low = slots;
                    } else {
                        high = slots - 1;
                    }
                }
                best
            }).min();
        let Some((std::cmp::Reverse(slots), cost, good, milli)) = equipment else { return Ok(None) };
        ledger.ensure_market_seller(&market)?;
        let account = Ledger::market_account_id(&market);
        self.credit_purchase(&unit, center, &good, milli, |amount|
            ledger.transfer(receipt, TRANSPORT_ACCOUNT, &account, amount, now, "capital_equipment", &good))?;
        Ok(Some((slots, market, good, cost)))
    }

    pub(crate) fn validate_arrival_duties(&self, ledger: &Ledger) -> io::Result<()> {
        for row in self.last_arrivals.iter().chain(&self.settled_cargo) {
            let Some(c) = &row.carriage else { continue };
            let Some(dues) = c.import_duties.as_deref() else { continue };
            let payer = c.settlement.payer(&self.markets[&row.destination].id)
                .ok_or_else(|| invalid("allocation cannot carry arrival duty"))?;
            if Ledger::import_quote_total(dues)? > row.value_centimes
                || ledger.held_import_duty(&row.id, &payer)? != 0 {
                return Err(invalid("open or inconsistent tariff on completed shipment"));
            }
            if ledger.before_window(c.arrival_minute) { continue; }
            if ledger.has_settled_import_duty(&row.id) != !dues.is_empty()
                || dues.iter().enumerate().any(|(index, (government, amount))|
                    {
                        let id = format!("arrival-duty:{}:{index}", row.id);
                        let treasury = format!("account:treasury:{government}");
                        if payer.as_ref() == treasury { ledger.payment(&id).is_some() }
                        else { !ledger.has_payment(&id, &payer, &treasury, *amount, "import_duty", &row.destination) }
                    }) {
                return Err(invalid("missing receipt on completed import"));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_transport(&self, transport: &Operations, ledger: &Ledger) -> io::Result<()> {
        transport.validate_fleet(ledger)?;
        let mut open: BTreeMap<_, _> = ledger.all_import_duty_holds()
            .filter(|(id, ..)| id.starts_with("formal_shipment:"))
            .map(|(id, payer, amount)| (id, (payer, amount))).collect();
        for row in self.shipments.values() {
            let Some(c) = row.carriage.as_ref() else { continue };
            let Some(dues) = &c.import_duties else { continue };
            let payer = c.settlement.payer(&self.markets[&row.destination].id)
                .ok_or_else(|| invalid("allocation cannot carry import duty"))?;
            let amount = Ledger::import_quote_total(dues)?;
            if c.returning || amount > row.value_centimes || ledger.has_settled_import_duty(&row.id)
                || amount > 0 && open.remove(row.id.as_str()) != Some((payer.as_ref(), amount)) {
                return Err(invalid("missing or inconsistent in-transit customs reserve"));
            }
        }
        // A transport tick hands delivered lots to the tax phase. In this
        // interval they are no longer in transit but still own their holds.
        // A saved world is a closed tick: it additionally requires the paid
        // receipt for every assessed arrival (validate_arrival_duties).
        for row in &self.last_arrivals {
            let Some((payer, amount)) = open.remove(row.id.as_str()) else { continue };
            let c = row.carriage.as_ref().ok_or_else(|| invalid("legacy shipment carries a hold"))?;
            let dues = c.import_duties.as_deref().ok_or_else(|| invalid("arrival has no duty assessment"))?;
            if c.returning || c.held || ledger.has_settled_import_duty(&row.id)
                || c.settlement.payer(&self.markets[&row.destination].id).as_deref() != Some(payer)
                || amount != Ledger::import_quote_total(dues)? || amount > row.value_centimes {
                return Err(invalid("incorrect arrival customs reserve"));
            }
        }
        if !open.is_empty() { return Err(invalid("orphan macro customs reserve")); }
        self.check_relief_tickets(ledger)?;
        self.validate_susu_road_ticket(ledger)?;
        for shipment in self.shipments.values().chain(&self.last_arrivals).chain(&self.settled_cargo) {
            let Some(c) = &shipment.carriage else { continue };
            if !shipment.check_payments(c, ledger, &self.markets[&shipment.origin].id, &self.markets[&shipment.destination].id)
                || aden::bound(shipment) && !(self.inputs.industry_aden_coal
                    && matches!(c.settlement, SettlementMode::OpenMarket) && c.import_duties.is_some() != c.returning
                    && c.centers.as_ref().is_some_and(|p| aden::endpoints(&shipment.commodity,
                        &shipment.origin,&shipment.destination,p,c.stock_markets.as_ref())))
                || susu::dedicated(c.centers.as_ref()) && !(self.inputs.industry_susu
                    && matches!(c.settlement, SettlementMode::OpenMarket)
                    && susu::endpoints(&shipment.commodity, c.centers.as_ref(), c.stock_markets.as_ref()))
                || !c.settlement.public() && (c.centers.is_none() || c.stock_markets.is_none() || c.mass_slots.is_none())
                || c.centers.as_ref().is_some_and(|[from, to]| from == to
                    || transport.freight_unit(from) != Some(&shipment.origin)
                    || transport.freight_unit(to) != Some(&shipment.destination))
                || transport.network().segment(&shipment.route_id).is_none()
                || c.mass_slots.is_some_and(|slots| self.freight_mass(&shipment.commodity).and_then(|m| m.slots(shipment.units)).ok() != Some(slots))
                || c.arrival_minute.checked_add(59).map(|m| m / 60) != Some(shipment.arrival_hour)
            { return Err(invalid("macro shipment conflicts with recorded goods or freight payment")); }
        }
        for shipment in self.shipments.values() {
            let Some(c) = &shipment.carriage else { continue };
            let plan = transport.plan(c.reservation).ok_or_else(|| invalid("macro freight reservation missing"))?;
            if !plan.cargo_matches(self.freight_mass(&shipment.commodity)?.grams(shipment.units)){
                return Err(invalid("货运过桥重量与原发货不符"));
            }
            if !plan.heavy.is_empty() && (shipment.commodity!="iron_ore" || !matches!(&c.settlement,SettlementMode::OpenMarket)) {
                return Err(invalid("重载车次与矿石现货单不符。"));
            }
            let via = susu::dedicated(c.centers.as_ref());
            if aden::bound(shipment) && (c.centers.as_ref().is_none_or(|p|
                    transport.freight_terminal(&p[0]) != Some(plan.naval_origin()))
                || plan.route().legs.iter().any(|leg| leg.mode == crate::transport::TransportMode::Domestic)
                || !c.returning && plan.route().legs.last().is_none_or(|leg|
                    transport.bunker_shore(&leg.from) != Some(aden::SHORE))) {
                return Err(invalid("Aden coal booking differs from original bill"));
            }
            if !via && susu::uses_quay(plan)
                || via && c.centers.as_ref().is_none_or(|p| plan.naval_origin() != p[0]) {
                return Err(invalid("Susu booking differs from original bill"));
            }
            let buyer = c.settlement.payer(&self.markets[&shipment.destination].id);
            self.validate_pooled_bunkers(ledger, transport, c.reservation)?;
            let refund = transport.unused_fare(c.reservation).unwrap_or(0);
            // A cancellation at the loading terminal keeps the unused outbound
            // ticket. A completed return instead keeps its spent return ticket.
            let cancelled_at_source = shipment.relief_in_custody() && c.held;
            if shipment.relief_in_custody() {
                let home = c.centers.as_ref().and_then(|p| transport.freight_terminal(&p[0]));
                let station = if c.held { transport.held(c.reservation) } else { transport.completed(c.reservation) };
                if station.is_none() || station != home || ledger.has_settled_import_duty(&shipment.id) {
                    return Err(invalid("退运公粮与原仓保管票不符"));
                }
            }
            if transport.traffic(c.reservation) != Some(Traffic::Trade)
                || plan.route().carrier_account_id.as_deref().is_some_and(|id| !ledger.is_carrier_account(id))
                || carriage_corridor(plan) != shipment.route_id || plan.route().from != c.from
                || c.held_since.is_some_and(|since| !c.held || since < 0)
                || c.centers.as_ref().map_or_else(|| transport.network().area_node(
                    if c.returning { &shipment.origin } else { &shipment.destination }),
                    |pair| transport.freight_terminal(&pair[usize::from(!c.returning || cancelled_at_source)])) != Some(plan.route().to.as_str())
                || plan.load_units() != c.mass_slots.unwrap_or_else(|| shipment.units.ceil() as u32) || c.fare_centimes != c.settlement.fare(plan)
                || plan.arrival_minute() != c.arrival_minute || c.held != transport.held(c.reservation).is_some()
                || refund == 0 && matches!(c.settlement, SettlementMode::Relief(_))
                    && ledger.payment(&format!("held-refund:{}", c.reservation)).is_some()
                || refund > 0 && buyer.is_some_and(|account| !ledger.has_payment(&format!("held-refund:{}", c.reservation), TRANSPORT_ACCOUNT, &account, refund, "cargo_refund", &shipment.id))
            { return Err(invalid("macro shipment conflicts with reservation or payment")); }
        }
        Ok(())
    }

    /// Synchronize detention and unused-fare refunds without delivering arrivals.
    /// Naval access can change between ticks, including during native restoration
    /// before local inventories and finance have been restored.
    pub(crate) fn settle_held_transport(&mut self, transport: &Operations, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        if !transport.trade_event_pending() { return Ok(()); }
        for position in self.changed_shipments(transport) {
            let row = self.shipments.get_mut(&position).unwrap();
            let c = row.carriage.as_mut().unwrap();
            if !c.held && transport.held(c.reservation).is_some() {
                if c.fare_centimes > 0 {
                    transport.pay_completed_canal_dues(ledger,c.reservation,TRANSPORT_ACCOUNT,now)?;
                }
                c.refund_unused(&self.markets[&row.destination].id, &row.id, transport, ledger, now)?;
                self.shipment_view.take();
                c.held = true;
                c.held_since = Some(now);
                self.stock_revision += 1;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn settle_transport(&mut self, transport: &mut Operations, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        self.settle_transport_with_rail(transport,ledger,now,&mut |_,_,_,_,_|Ok(()))
    }

    pub(crate) fn settle_transport_with_rail(&mut self, transport: &mut Operations, ledger: &mut Ledger, now: i64, rail: &mut impl FnMut(&crate::transport::operations::Plan,&mut Ledger,u64,&str,i64)->io::Result<()>) -> io::Result<()> {
        if !transport.trade_event_pending() { return Ok(()); }
        self.settle_held_transport(transport, ledger, now)?;
        // Refunds precede deliveries. Commit the same successful prefix on
        // payment errors and keep undelivered reservations available to retry.
        for position in self.changed_shipments(transport) {
            let row = &self.shipments[&position];
            if row.relief_in_custody() { continue; }
            let c = row.carriage.as_ref().unwrap();
            if c.held && row.settlement().insured() {
                if let Some((edge, slots)) = transport.merchant_casualty_debit(c.reservation) {
                    // Only the physical write-off is covered. Detention alone is not a loss.
                    let row = row.clone();
                    let destination = &self.markets[&row.destination].id;
                    if let Some(premium) = c.marine_premium_centimes {
                        ledger.settle_marine_loss(&row.id, &c.settlement.payer(destination).unwrap(), premium,
                            row.value_centimes, now)?;
                    }
                    c.cancel_duty_hold(&row.id, destination, ledger)?;
                    transport.apply_merchant_casualty(edge, slots);
                    self.cancel_susu_cart(&row, ledger)?;
                    self.write_off(&row, 0, true);
                    #[cfg(test)]
                    Self::observe_relief_exit(&row, "marine", 0.);
                    self.close_detention(position, transport);
                    continue;
                }
            }
            if transport.completed(c.reservation).is_none() { continue; }
            self.settle_carrier(row, c, transport, ledger, now)?;
            if c.fare_centimes>0 && !matches!(c.settlement,SettlementMode::DirectAllocation) {
                let plan=transport.plan(c.reservation).expect("completed trade");
                if let Some(carrier)=plan.route().carrier_account_id.as_deref(){
                    rail(plan,ledger,c.reservation,carrier,now)?;
                }
            }
            if c.returning {
                if matches!(c.settlement, SettlementMode::Relief(_)) {
                    self.retain_relief(position, ledger, now)?;
                    continue;
                }
                let row = row.clone();
                self.return_goods(&row, ledger, now)?;
                self.cancel_susu_cart(&row, ledger)?;
                self.close_detention(position, transport);
                continue;
            }
            let prior = aden::prior_freight(ledger, row, &self.markets[&row.destination].id)?;
            transport.finish(c.reservation);
            self.trade_positions.remove(&c.reservation);
            self.shipment_view.take();
            let shipment = self.shipments.remove(&position).unwrap();
            if prior > 0. && shipment.received_units() > 0. {
                self.local.get_mut(aden::CENTER).unwrap().aden.as_mut().unwrap().capitalize(prior);
            }
            self.deliver(shipment);
        }
        transport.clear_trade_event();
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn retry_held(&mut self, transport: &mut Operations, ledger: &mut Ledger, now: i64,
        policy: &crate::formal_bootstrap::bulk_trade::TradePolicy) -> io::Result<()> {
        self.retry_authorized(transport, ledger, now, policy, &BTreeMap::new(), |_, _| false)
    }

    pub(crate) fn retry_authorized(&mut self, transport: &mut Operations, ledger: &mut Ledger, now: i64,
        policy: &crate::formal_bootstrap::bulk_trade::TradePolicy,
        relief: &BTreeMap<u64, (bool, bool, i64)>, route_open: impl Fn(&Operations, &Plan) -> bool) -> io::Result<()> {
        let mut expired = Vec::new();
        let held: Vec<_> = self.shipments.iter().filter_map(|(&position,row)|
            row.carriage.as_ref().is_some_and(|c| c.held || row.relief_in_custody()).then_some(position)).collect();
        for position in held {
            let row = &self.shipments[&position];
            if row.relief_in_custody() {
                let c = row.carriage.as_ref().unwrap();
                if row.net_at(now) == 0. {
                    let row = row.clone();
                    self.write_off(&row, 0, true);
                    #[cfg(test)]
                    Self::observe_relief_exit(&row, "expired", 0.);
                    self.close_detention(position, transport);
                } else if relief.get(&c.reservation).is_some_and(|r| r.1)
                    && self.relief_resale_price(row, ledger, now).is_ok() {
                    let station = transport.location(c.reservation).ok_or_else(|| invalid("公粮缺保管站"))?;
                    let row = row.clone();
                    if self.salvage_goods(&row, station, transport, ledger, now)? {
                        self.close_detention(position, transport);
                    }
                }
                continue;
            }
            let row = self.shipments.get_mut(&position).expect("held shipment");
            let c = row.carriage.as_mut().expect("held carriage");
            let from = transport.held(c.reservation).expect("held cargo station").to_owned();
            let to = transport.plan(c.reservation).expect("held reservation").route().to.clone();
            // Legacy saves have no detention clock. Start one on first review.
            if c.held_since.is_none() { self.shipment_view.take(); }
            let since = *c.held_since.get_or_insert(now);
            let timeout = now.saturating_sub(since) >= 2 * MINUTES_PER_DAY;
            let home = c.centers.as_ref().map_or_else(|| transport.network().area_node(&row.origin),
                |pair| transport.freight_terminal(&pair[0])).map(str::to_owned);
            let item = self.inputs.commodities.iter().find(|item| item.commodity_id == row.commodity)
                .ok_or_else(|| invalid("unknown held cargo"))?;
            let slots = FreightMass(item.unit_mass_kg).slots(row.units)?;
            let grams=FreightMass(item.unit_mass_kg).grams(row.units);
            let row = &self.shipments[&position];
            let c = row.carriage.as_ref().expect("held carriage");
            if matches!(c.settlement, SettlementMode::Relief(_)) && row.net_at(now) == 0. {
                c.cancel_duty_hold(&row.id, &self.markets[&row.destination].id, ledger)?;
                let row = row.clone();
                self.write_off(&row, 0, true);
                #[cfg(test)]
                Self::observe_relief_exit(&row, "expired", 0.);
                self.close_detention(position, transport);
                continue;
            }
            let market = &self.markets[&row.destination];
            let receipts_due = Self::producer_receipts_due(&self.producer_receipts, &row.destination);
            let mut quote = |target: &str, returning: bool| {
                let modes = if returning && (susu::dedicated(c.centers.as_ref()) || aden::bound(row)) {
                    let [a,b] = c.centers.as_ref()?;
                    policy.modes_for_good(&row.destination,&row.origin,Some(&[b.clone(),a.clone()]),&row.commodity)
                } else if returning { policy.modes_for_good(&from, target, None, &row.commodity) }
                    else { policy.modes_for_good(&row.origin, &row.destination, c.centers.as_ref(), &row.commodity) }?;
                let modes = if !c.refrigerated_hold && c.settlement.insured() && fresh_terms(&row.commodity).is_some() {
                    modes.intersection(FRESH_MODES)
                } else { modes };
                let modes = if aden::bound(row) { modes.without(crate::transport::TransportMode::Domestic) } else { modes };
                let plan = transport.quote_held_trade_weighed(c.reservation, &from, target, modes, slots, now, Some(grams)).ok()?;
                if aden::bound(row) && !returning && plan.route().legs.last()
                    .is_none_or(|leg| transport.bunker_shore(&leg.from) != Some(aden::SHORE)) { return None; }
                let plan = self.quote_pooled_sea(transport, plan, Traffic::Trade, i64::MAX).ok()?;
                if plan.pooled_steam() && matches!(c.settlement, SettlementMode::DirectAllocation) { return None; }
                if let SettlementMode::Relief(t) = &c.settlement {
                    let &(onward, home_open, protected) = relief.get(&c.reservation)?;
                    let fare = plan.fare_centimes();
                    let target_place = &c.centers.as_ref()?[usize::from(!returning)];
                    policy.modes_for_good(&from, target_place, None, &row.commodity)?;
                    if !home_open && returning || !onward && !returning || fare <= 0
                        || !plan.canal_dues_allowed(ledger, true) || !route_open(transport, &plan)
                        || row.net_at(plan.arrival_minute()) <= 0.
                        || ledger.default_account(&t.owner)?.available.saturating_sub(protected) < fare
                        || t.committed(row, ledger)?.checked_add(fare)? > t.cap { return None; }
                }
                c.settlement.can_rebook(market, ledger, c.settlement.fare(&plan), receipts_due)
                    .then_some((plan, returning))
            };
            let route = quote(&to, c.returning).or_else(|| {
                if !timeout || c.returning { return None; }
                quote(home.as_deref().filter(|&id| id != from)?, true)
            });
            let Some((plan, returning)) = route else {
                let at_home = home.as_ref() == Some(&from);
                // New charters stranded away from home retain title and custody
                // until an onward or return voyage is physically possible.
                let pooled = transport.plan(c.reservation).is_some_and(Plan::pooled_steam);
                let release = if matches!(c.settlement, SettlementMode::Relief(_)) {
                    at_home && relief.get(&c.reservation).is_some_and(|r| r.1)
                } else { at_home || !pooled };
                if timeout && release { expired.push((position, at_home, from)); }
                continue;
            };
            let plan = match &transport.plan(c.reservation).unwrap().route().carrier_account_id {
                Some(account) if !plan.pooled_steam() && !matches!(c.settlement, SettlementMode::Relief(_)) =>
                    plan.with_carrier_account(account),
                _ => plan,
            };
            let fare = c.settlement.fare(&plan);
            let arrival = plan.arrival_minute();
            let route_id = carriage_corridor(&plan).to_owned();
            let booking = transport.prepare_trade(plan)?;
            let row = self.shipments.get_mut(&position).expect("held shipment");
            let c = row.carriage.as_mut().expect("held carriage");
            let market = self.markets.get_mut(&row.destination).expect("receiving market");
            c.settlement.pay_rebooking(market, ledger, fare, receipts_due, now, booking.id(), &row.id)?;
            if let SettlementMode::Relief(t) = &mut c.settlement { t.previous.push(c.reservation); }
            if returning {
                c.cancel_duty_hold(&row.id, &market.id, ledger)?;
                c.import_duties = None;
            }
            let id = booking.commit();
            transport.finish(c.reservation);
            self.shipment_view.take();
            self.trade_positions.remove(&c.reservation);
            self.trade_positions.insert(id, position);
            c.reservation = id;
            c.from = from;
            c.fare_centimes = fare;
            c.arrival_minute = arrival;
            c.held = false;
            c.held_since = None;
            c.returning = returning;
            self.stock_revision += 1;
            c.mass_slots = Some(slots);
            row.route_id = route_id;
            row.arrival_hour = (arrival + 59) / 60;
            transport.burn_baku_lot(id, now, self, ledger);
        }
        for (position, at_home, station) in expired {
            let row = self.shipments[&position].clone();
            if at_home && matches!(row.settlement(), SettlementMode::Relief(_)) {
                self.retain_relief(position, ledger, now)?;
                continue;
            }
            if at_home {
                self.return_goods(&row, ledger, now)?;
            } else if !self.salvage_goods(&row, &station, transport, ledger, now)? {
                continue;
            }
            self.cancel_susu_cart(&row, ledger)?;
            self.close_detention(position, transport);
        }
        Ok(())
    }

    pub(crate) fn baku_train_cargo(&self, ticket: u64, at: i64, ledger: &Ledger) -> Option<(i64, i64)> {
        let row = self.shipments.get(self.trade_positions.get(&ticket)?)?;
        let c = row.carriage.as_ref()?;
        let payer = c.settlement.payer(&self.markets.get(&row.destination)?.id)?;
        if c.reservation != ticket || c.returning || !ledger.has_payment(&format!("carriage:{ticket}"),
            &payer, crate::formal_ledger::TRANSPORT_ACCOUNT, c.fare_centimes, "freight", &row.id) { return None; }
        // A subsequent hold must not invalidate the weight at an earlier
        // departure. Use the cargo still sound at that minute, not its slots.
        let grams = row.net_at(at) * f64::from(self.freight_mass(&row.commodity).ok()?.0) * 1000.;
        (grams.is_finite() && grams > 0.).then_some((grams.floor() as i64, c.fare_centimes))
    }

    /// The aggregate fallback buys for two settlements out of its own warehouse.
    /// Count only orders backed by wallets once the first clearing is available.
    pub(crate) fn aggregate_shortages(&self, receiver: &str, inbound: &BTreeMap<(String, String), f64>, machines: f64, paper: f64,
        upkeep: Option<&BTreeMap<String, f64>>)
        -> Vec<(String, f64, FreightMass)>
    {
        let market = &self.markets[receiver].id;
        let node = &self.local[market];
        let mut shortages: Vec<_> = self.inputs.commodities.iter().filter_map(|commodity| {
            let id = &commodity.commodity_id;
            let (mass, _, liquidity) = self.freight_terms(id)?;
            let stock = node.goods[id];
            let (daily, pending) = if self.last_settlement_hour == 0 {
                (stock.demanded + node.input_orders.get(id).copied().unwrap_or_default()
                    + node.paid_order_rate(id), stock.unmet)
            } else {
                (node.funded_daily_orders(id), node.funded_household_orders(id)[1])
            };
            let assets = if id == "machinery" { machines } else if id == "paper" { paper }
                else { upkeep.and_then(|m| m.get(id)).copied().unwrap_or_default() };
            let target = pending + (SPOT_DAYS * (daily - node.public_flows(id).1).max(0.) + assets - stock.inventory).max(0.);
            if target <= QUANTITY_EPSILON { return None; }
            let due = inbound.get(&(market.clone(), id.clone())).copied().unwrap_or_default();
            let unmet = target.min(liquidity) - due;
            (unmet > QUANTITY_EPSILON).then(|| (id.clone(), unmet, mass))
        }).collect();
        shortages.sort_by(|a, b| b.1.total_cmp(&a.1));
        shortages
    }
}

impl Shipment {
    pub(crate) fn deliverable_with(&self, transport: &Operations) -> bool {
        self.delivery_eta(transport).is_some()
    }

    pub(crate) fn delivery_eta(&self, transport: &Operations) -> Option<i64> {
        let Some(c) = &self.carriage else { return Some(self.arrival_hour.saturating_mul(MINUTES_PER_HOUR)); };
        if c.held || c.returning { return None; }
        transport.inbound_eta(c.reservation).filter(|&eta| eta == c.arrival_minute)
    }

    // Wholesale clears on the hour. Waits and rebookings extend the
    // original exposure. Preserve the gross load for invoices and bookings.
    pub(crate) fn received_units(&self) -> f64 {
        self.net_at(self.carriage.as_ref().map_or(self.arrival_hour*MINUTES_PER_HOUR,|c|c.arrival_minute))
    }

    fn net_at(&self, minute: i64) -> f64 {
        let elapsed=minute.saturating_sub(self.dispatch_hour.saturating_mul(MINUTES_PER_HOUR));
        if self.carriage.as_ref().is_some_and(|c|c.refrigerated_hold) {
            self.units*cold_chain::retention(&self.commodity,elapsed,cold_chain::BUNKER_MINUTES)
        } else {self.units*fresh_yield(&self.commodity,elapsed)}
    }
}

pub(crate) fn marine_premium(bp: i64, invoice: i64) -> i64 {
    ((i128::from(invoice.max(0)) * i128::from(bp.clamp(0, 10_000)) + 9_999) / 10_000) as i64
}

fn carriage_corridor(plan: &crate::transport::operations::Plan) -> &str {
    let legs = &plan.route().legs;
    &legs.iter().max_by_key(|leg| leg.profile.travel_minutes).expect("nonempty carriage").segment_id
}

impl CommodityState {
    pub(crate) fn unit_price(self) -> f64 {
        self.price_ticks() as f64 / PRICE_SCALE as f64
    }

    pub(crate) fn price_ticks(self) -> i64 {
        self.precise_price.unwrap_or_else(|| self.price_centimes.saturating_mul(PRICE_SCALE)).max(PRICE_SCALE)
    }

    pub(crate) fn price_ticks_at(self, quoted_centimes: i64) -> i64 {
        let ticks = quoted_centimes.saturating_mul(PRICE_SCALE);
        let fraction = self.precise_price.map_or(0, |price| price - self.price_centimes * PRICE_SCALE);
        ticks.saturating_add(fraction).max(PRICE_SCALE)
    }

    pub(crate) fn ask_ticks_at(self, quoted_centimes: i64) -> i64 {
        let ticks = self.price_ticks_at(quoted_centimes);
        self.ask_cap_centimes.map_or(ticks, |cap| ticks.min(cap * PRICE_SCALE))
    }

    fn ask_ticks(self) -> i64 {
        self.ask_ticks_at(self.price_centimes)
    }

    pub(crate) fn input_price(self) -> f64 {
        self.landed_unit_cost.filter(|_| self.inventory > QUANTITY_EPSILON)
            .unwrap_or_else(|| self.unit_price()).max(self.unit_price())
    }

    pub(crate) fn set_price(&mut self, price: f64) {
        // A non-finite quote must never cast to a zero tick price.
        if !price.is_finite() {
            return;
        }
        let ticks = (price.clamp(1., i32::MAX as f64) * PRICE_SCALE as f64).round() as i64;
        self.precise_price = Some(ticks);
        self.price_centimes = (ticks + PRICE_SCALE / 2) / PRICE_SCALE;
    }

    fn quote(self, quantity_milli: i64) -> io::Result<i64> {
        self.quote_at(quantity_milli, self.ask_ticks())
    }

    fn quote_at(self, quantity_milli: i64, price_ticks: i64) -> io::Result<i64> {
        use crate::formal_ledger::MAX_AMOUNT;
        if quantity_milli <= 0 || quantity_milli as f64 / 1000.0 > self.inventory {
            return Err(invalid("市场现货不足或数量无效。"));
        }
        let amount = crate::formal_household::demand::precise_expense(quantity_milli as u64, price_ticks as u64);
        i64::try_from(amount).ok().filter(|v| *v <= MAX_AMOUNT)
            .ok_or_else(|| invalid("purchase amount exceeds formal bounds"))
    }
}

impl MacroEconomy {
    fn producer_receipts_due(totals: &BTreeMap<String, i128>, unit: &str) -> i64 {
        // Pending amounts are nonnegative. Clamp on read to preserve the old
        // saturating sum and keep redemptions accurate even above that bound.
        totals.get(unit).copied().unwrap_or(0).min(i128::from(i64::MAX)) as i64
    }

    fn update_producer_receipts(totals: &mut BTreeMap<String, i128>, node: &mut LocalMarket, delta: i64) {
        if delta == 0 { return; }
        node.receipts_due += delta;
        if let Some(total) = totals.get_mut(&node.unit) {
            *total += i128::from(delta);
        } else {
            totals.insert(node.unit.clone(), i128::from(delta));
        }
    }

    pub(crate) fn record_conversion_fee(&mut self, center: &str, amount: i64) {
        Self::update_producer_receipts(&mut self.producer_receipts, self.local.get_mut(center).unwrap(), amount);
    }

    #[cfg(test)]
    pub(crate) fn add_test_producer_receipts(&mut self, center: &str, amount: i64) {
        Self::update_producer_receipts(&mut self.producer_receipts, self.local.get_mut(center).unwrap(), amount);
    }

    fn rebuild_producer_receipts(&mut self) {
        self.producer_receipts.clear();
        for node in self.local.values().filter(|node| node.receipts_due != 0) {
            *self.producer_receipts.entry(node.unit.clone()).or_default() += i128::from(node.receipts_due);
        }
    }
}

#[cfg(test)]
mod producer_receipts_tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn p73b_backing_is_one_stock_not_recharged_by_turnover() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let unit = world.player_market_unit().unwrap();
        let people = world.population_units();
        let mut economy = MacroEconomy::initialize(Arc::clone(&world.macro_economy().inputs), people);
        let country = &economy.inputs.countries[unit];
        let opening = (people[unit] as f64 * country.income as f64 *
            (country.confidence as f64 / BASIS_POINTS as f64).max(0.1) / 1_000_000.).max(1.);
        let market = economy.markets.get_mut(unit).unwrap();
        assert_eq!(market.convertible() + market.import_budget(), opening.floor() as i64);
        let mut book = Ledger::initialize_people([("person:buyer", 31), ("person:seller", 0)]).unwrap();
        book.buy_from_market("person:buyer", &market.id, "stock", 31, 0).unwrap();
        let initial = market.convertible();
        market.pay_order(&mut book,31,0,"ordinary",1,|l,id|
            l.pay_market_bid(id,"person:seller","ordinary",31,1)).unwrap();
        assert_eq!((market.convertible(),book.base_money()),(initial,31));
        let saved = book.snapshot();
        assert!(market.pay_order(&mut book,initial + 1,0,"excess",2,|_,_| panic!()).is_err());
        assert!(market.pay_order(&mut book,1,0,"sale",2,|_,_| Err(invalid("cancel"))).is_err());
        assert_eq!((book.snapshot(),market.convertible()),(saved,initial));
        market.pay_order(&mut book,1,0,"sale",2,|l,id|
            l.pay_market_bid(id,"person:seller","sale",1,2)).unwrap();
        assert_eq!((book.base_money(),market.convertible()),(32,initial - 1));
        market.gold_reserve_units += 100_000.;
        assert_eq!(market.convertible(),initial - 1);
        let row = market.snapshot(unit,0);
        market.restore(map(&row).unwrap()).unwrap();
        assert_eq!(market.convertible(),initial - 1);
        assert_eq!(book.cash_conservation(),(32,32));
        // A high statistical balance in the payload must not permit even
        // one extra centime of domestic or import backing.
        for (field, cap) in [("remaining_specie", initial), ("import_specie", market.import_budget())] {
            let mut bad = row.clone();
            let fields = bad[1].as_array_mut().unwrap();
            fields.iter_mut().find(|r| r[0] == field).unwrap()[1] = typed_int(cap + 1);
            assert!(market.restore(map(&bad).unwrap()).is_err());
            assert_eq!(market.convertible(), initial - 1);
        }
    }

    #[test]
    fn producer_totals_follow_posting_redemption_and_rebuild() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let unit = world.player_market_unit().unwrap();
        let mut economy = MacroEconomy::initialize(Arc::clone(&world.macro_economy().inputs), world.population_units());
        let center = economy.markets()[unit].id.clone();
        economy.open_local(std::iter::once((center.as_str(), unit, world.population_units()[unit])));
        economy.add_test_producer_receipts(&center, 73);
        assert_eq!(MacroEconomy::producer_receipts_due(&economy.producer_receipts, unit), 73);

        economy.rebuild_producer_receipts();
        assert_eq!(MacroEconomy::producer_receipts_due(&economy.producer_receipts, unit), 73);
        MacroEconomy::update_producer_receipts(
            &mut economy.producer_receipts, economy.local.get_mut(&center).unwrap(), -19,
        );
        assert_eq!(economy.local[&center].receipts_due, 54);
        assert_eq!(MacroEconomy::producer_receipts_due(&economy.producer_receipts, unit), 54);
    }
}

impl Market {
    // Gross liquidity retained for existing fixture assertions only.
    #[cfg(test)]
    pub(crate) fn trade_budget(&self, ledger: &Ledger) -> i64 {
        self.available_trade_budget(ledger, 0)
    }

    pub(crate) fn import_budget(&self) -> i64 { self.import_specie.amount() }

    pub(crate) fn convertible(&self) -> i64 {
        self.convertible.amount().min(self.gold_reserve_units.floor() as i64)
    }

    // Loss of actual float (rebate or working advance) can only lower the
    // remaining backing. A future accounting inflow cannot undo that loss.
    fn withdraw_float(&mut self, amount: f64) {
        self.gold_reserve_units -= amount;
        self.convertible.0 = self.convertible();
    }

    fn total_free_cash(&self, ledger: &Ledger, receipts_due: i64) -> i64 {
        ledger.market_cash(&self.id).saturating_sub(receipts_due).max(0)
    }

    fn available_cash(&self, ledger: &Ledger, receipts_due: i64) -> i64 {
        self.total_free_cash(ledger, receipts_due).saturating_sub(self.staple_cash).max(0)
    }

    fn staple_trade_budget(&self, ledger: &Ledger, receipts_due: i64, good: &str) -> i64 {
        if local::staple(good) { self.staple_funds(ledger, receipts_due) } else { 0 }
    }

    fn staple_funds(&self, ledger: &Ledger, receipts_due: i64) -> i64 {
        if !self.staple_deficit { return 0; }
        self.staple_cash.min(self.total_free_cash(ledger, receipts_due)).saturating_add(self.import_budget()).min(MAX_AMOUNT)
    }

    fn reserve_staples(&mut self, ledger: &Ledger, receipts_due: i64, gap: i64) {
        self.staple_deficit = gap > 0;
        let ceiling = self.total_free_cash(ledger, receipts_due) * 7 / 10;
        self.staple_cash = gap.max(0).min(ceiling);
    }

    fn available_trade_budget(&self, ledger: &Ledger, receipts_due: i64) -> i64 {
        self.available_cash(ledger, receipts_due)
            .saturating_add(self.convertible()).min(MAX_AMOUNT)
    }

    pub(crate) fn pay_order(
        &mut self, ledger: &mut Ledger, amount: i64, receipts_due: i64, reference: &str, now: i64,
        pay: impl FnOnce(&mut Ledger, &str) -> io::Result<()>,
    ) -> io::Result<()> {
        if !(0..=MAX_AMOUNT).contains(&amount) { return Err(invalid("invalid order amount")); }
        let shortfall = (amount - self.available_cash(ledger, receipts_due)).max(0);
        if shortfall > self.convertible() { return Err(invalid("market cannot fund the purchase")); }
        ledger.pay_with_market_reserve(&self.id, &mut self.convertible, shortfall, reference, now, pay)?;
        self.withdraw_float(shortfall as f64);
        Ok(())
    }

    fn restore(&mut self, row: &[Value]) -> io::Result<()> {
        let inventory = map(field(row, "inventory")?)?;
        let prices = map(field(row, "prices")?)?;
        let metrics = map(field(row, "daily_metrics")?)?;
        if [inventory, prices, metrics].into_iter().any(|values| values.len() != self.commodities.len()) {
            return Err(invalid("saved market commodity roster differs from the formal world"));
        }
        for (id, commodity) in &mut self.commodities {
            let metric = map(field(metrics, id)?)?;
            *commodity = CommodityState {
                manufactured_here: false,
                inventory: nonnegative(inventory, id)?,
                price_centimes: integer(field(prices, id)?)?,
                precise_price: None,
                ask_cap_centimes: None,
                landed_unit_cost: None,
                demanded: nonnegative(metric, "demand")?,
                produced: nonnegative(metric, "produced")?,
                consumed: nonnegative(metric, "consumed")?,
                unmet: nonnegative(metric, "unmet")?,
                imports: nonnegative(metric, "imports")?,
                exports: nonnegative(metric, "exports")?,
            };
            if !(0..=i32::MAX as i64).contains(&commodity.price_centimes) {
                return Err(invalid("saved market price is outside the simulation range"));
            }
        }
        if let Some(version) = lookup(row, "money_stock_version") {
            if integer(version)? != 1 { return Err(invalid("unknown opening money stock")); }
            self.apply_metal_ceiling();
        }
        self.gold_reserve_units = nonnegative(row, "gold_reserve_units")?;
        // Older saves do not carry the provenance of their statistical float.
        // It is still working capital, never a fresh issuance entitlement.
        let domestic = lookup(row, "remaining_specie").map(integer).transpose()?.unwrap_or(0);
        let imports = lookup(row, "import_specie").map(integer).transpose()?.unwrap_or(0);
        let currency = lookup(row, "currency_specie").map(integer).transpose()?.unwrap_or(0);
        if !(0..=self.convertible.amount() / 10).contains(&currency)
            || !(0..=self.convertible().min(self.convertible.amount() - currency)).contains(&domestic)
            || !(0..=self.import_budget()).contains(&imports) {
            return Err(invalid("saved specie exceeds wholesale backing"));
        }
        self.currency_specie = currency;
        self.convertible.0 = domestic;
        self.import_specie.0 = imports;
        self.staple_cash = lookup(row, "staple_cash").map(integer).transpose()?.unwrap_or(0);
        let shortage = lookup(row, "staple_deficit").map(integer).transpose()?.unwrap_or(0);
        if !(0..=MAX_AMOUNT).contains(&self.staple_cash) || !(0..=1).contains(&shortage)
            || shortage == 0 && self.staple_cash != 0 {
            return Err(invalid("invalid saved staple designation"));
        }
        self.staple_deficit = shortage != 0;
        self.wholesale_reserve_audit = None;
        self.trade_balance_centimes = integer(field(row, "trade_balance_centimes")?)?;
        self.tariff_revenue_centimes = integer(field(row, "tariff_revenue_centimes")?)?;
        let totals = map(field(row, "daily_totals")?)?;
        self.daily_totals = if totals.is_empty() { None } else { Some(DailyTotals {
            demanded: nonnegative(totals, "demand_units")?,
            produced: nonnegative(totals, "produced_units")?,
            consumed: nonnegative(totals, "consumed_units")?,
            unmet: nonnegative(totals, "unmet_units")?,
            fulfillment_bp: integer(field(totals, "fulfillment_bp")?)?,
        }) };
        Ok(())
    }

    fn snapshot(&self, unit: &str, hour: i64) -> Value {
        let inventory = typed_map(self.commodities.iter().map(|(id, row)| (id, encode_number(row.inventory))));
        let prices = typed_map(self.commodities.iter().map(|(id, row)| (id, typed_int(row.price_centimes))));
        let metrics = typed_map(self.commodities.iter().map(|(id, row)| {
            (id, typed_map([
                ("demand", encode_number(row.demanded)),
                ("produced", encode_number(row.produced)),
                ("consumed", encode_number(row.consumed)),
                ("unmet", encode_number(row.unmet)),
                ("imports", encode_number(row.imports)),
                ("exports", encode_number(row.exports)),
            ]))
        }));
        let totals = self.daily_totals.as_ref().map_or_else(|| json!(["map", []]), |totals| typed_map([
            ("demand_units", encode_number(totals.demanded)),
            ("produced_units", encode_number(totals.produced)),
            ("consumed_units", encode_number(totals.consumed)),
            ("unmet_units", encode_number(totals.unmet)),
            ("fulfillment_bp", typed_int(totals.fulfillment_bp)),
        ]));
        typed_map([
            ("market_id", json!(self.id)),
            ("source_economic_aggregate_id", json!(unit)),
            ("inventory", inventory),
            ("prices", prices),
            ("daily_metrics", metrics),
            ("daily_totals", totals),
            ("gold_reserve_units", encode_number(self.gold_reserve_units)),
            ("remaining_specie", typed_int(self.convertible())),
            ("import_specie", typed_int(self.import_budget())),
            ("staple_cash", typed_int(self.staple_cash)),
            ("staple_deficit", typed_int(i64::from(self.staple_deficit))),
            ("trade_balance_centimes", typed_int(self.trade_balance_centimes)),
            ("tariff_revenue_centimes", typed_int(self.tariff_revenue_centimes)),
            ("last_settlement_hour", typed_int(hour)),
        ].into_iter().chain((self.currency_specie > 0).then(|| ("currency_specie", typed_int(self.currency_specie))))
            .chain(self.historical_money.then(|| ("money_stock_version", typed_int(1)))))
    }
}

impl Shipment {
    fn internal_transfer(&self) -> bool {
        self.origin == self.destination && self.carriage.as_ref().and_then(|c| c.centers.as_ref()).is_some_and(|[a,b]| a != b)
    }

    fn restore(row: &[Value]) -> io::Result<Self> {
        if text(row, "status")? != "in_transit" {
            return Err(invalid("expected an in-transit macro shipment"));
        }
        Ok(Self {
            id: text(row, "shipment_id")?.to_owned(),
            origin: text(row, "origin_entity_id")?.to_owned(),
            destination: text(row, "destination_entity_id")?.to_owned(),
            commodity: text(row, "commodity_id")?.to_owned(),
            units: number(field(row, "units")?)?,
            value_centimes: integer(field(row, "value_centimes")?)?,
            dispatch_hour: integer(field(row, "dispatch_hour")?)?,
            arrival_hour: integer(field(row, "arrival_hour")?)?,
            route_id: text(row, "route_id")?.to_owned(),
            carriage: lookup(row, "carriage").map(|value| -> io::Result<_> {
                let fields = map(value)?;
                Ok(TradeCarriage {
                    kryvyi: lookup(fields,"kryvyi").map(|v| serde_json::from_value(v.clone())).transpose()?,
                    refrigerated_hold:lookup(fields,"refrigerated_hold").map(|v|v.as_bool().ok_or_else(||invalid("invalid cold carriage"))).transpose()?.unwrap_or(false),
                    settlement: lookup(fields, "settlement").map(|v| serde_json::from_value(v.clone())).transpose()?.unwrap_or_default(),
                    locally_made_equipment: lookup(fields,"locally_made_equipment").map(|v|v.as_bool()
                        .ok_or_else(||invalid("invalid equipment origin"))).transpose()?.unwrap_or(false),
                    marine_premium_centimes: lookup(fields, "marine_premium").map(integer).transpose()?,
                    import_duties: lookup(fields, "import_duties").map(|v| serde_json::from_value(v.clone())).transpose()?,
                    stock_markets: lookup(fields, "stock_markets").map(|v| {
                    let m = map(v)?;
                    Ok::<_,io::Error>([text(m,"origin")?.to_owned(),text(m,"destination")?.to_owned()])
                }).transpose()?,
                centers: lookup(fields, "centers").map(|value| -> io::Result<_> {
                        let places = map(value)?;
                        Ok([text(places, "origin")?.into(), text(places, "destination")?.into()])
                    }).transpose()?,
                    reservation: u64::try_from(integer(field(fields, "reservation")?)?).map_err(|_| invalid("invalid carriage ID"))?,
                    mass_slots: lookup(fields, "mass_slots").map(|v| u32::try_from(integer(v)?).map_err(|_| invalid("invalid signed cargo load"))).transpose()?,
                    from: text(fields, "from")?.to_owned(),
                    fare_centimes: integer(field(fields, "fare")?)?,
                    arrival_minute: integer(field(fields, "arrival")?)?,
                    held: field(fields, "held")?.as_bool().ok_or_else(|| invalid("invalid cargo custody"))?,
                    held_since: lookup(fields, "held_since").map(integer).transpose()?,
                    returning: lookup(fields, "returning").map(|v| v.as_bool()
                        .ok_or_else(|| invalid("invalid return flag"))).transpose()?.unwrap_or(false),
                })
            }).transpose()?,
        })
    }

    fn snapshot(&self) -> Value {
        let mut fields = vec![
            ("shipment_id", json!(self.id)),
            ("origin_entity_id", json!(self.origin)),
            ("destination_entity_id", json!(self.destination)),
            ("commodity_id", json!(self.commodity)),
            ("units", encode_number(self.units)),
            ("value_centimes", typed_int(self.value_centimes)),
            ("dispatch_hour", typed_int(self.dispatch_hour)),
            ("arrival_hour", typed_int(self.arrival_hour)),
            ("route_id", json!(self.route_id)),
            ("status", json!("in_transit")),
        ];
        if let Some(c) = &self.carriage {
            let mut carriage = vec![("reservation", typed_int(c.reservation as i64)), ("from", json!(c.from)),
                ("fare", typed_int(c.fare_centimes)), ("arrival", typed_int(c.arrival_minute)), ("held", json!(c.held))];
            if !c.settlement.public() { carriage.push(("settlement", json!(c.settlement))); }
            if c.refrigerated_hold {carriage.push(("refrigerated_hold",json!(true)));}
            if c.locally_made_equipment {carriage.push(("locally_made_equipment", json!(true)));}
            if let Some(cart) = &c.kryvyi { carriage.push(("kryvyi", json!(cart))); }
            if let Some(premium) = c.marine_premium_centimes { carriage.push(("marine_premium", typed_int(premium))); }
            if let Some(dues) = &c.import_duties { carriage.push(("import_duties", json!(dues))); }
            if let Some(since) = c.held_since { carriage.push(("held_since", typed_int(since))); }
            if c.returning { carriage.push(("returning", json!(true))); }
            if let Some([from,to]) = &c.stock_markets {
                carriage.push(("stock_markets", typed_map([("origin",json!(from)),("destination",json!(to))])));
            }
            if let Some(slots) = c.mass_slots { carriage.push(("mass_slots", typed_int(i64::from(slots)))); }
            if let Some([from, to]) = &c.centers {
                carriage.push(("centers", typed_map([("origin", json!(from)), ("destination", json!(to))])));
            }
            fields.push(("carriage", typed_map(carriage)));
        }
        typed_map(fields)
    }
}

fn text<'a>(row: &'a [Value], key: &str) -> io::Result<&'a str> {
    field(row, key)?.as_str().ok_or_else(|| invalid(format!("invalid saved macro text {key}")))
}

fn nonnegative(row: &[Value], key: &str) -> io::Result<f64> {
    let value = number(field(row, key)?)?;
    if value < 0.0 {
        return Err(invalid(format!("negative saved macro field {key}")));
    }
    Ok(value)
}

impl MacroEconomy {
    pub(crate) fn aggregate_surplus(&self, unit: &str, good: &str) -> f64 {
        let Some((_, _, liquidity)) = self.freight_terms(good) else { return 0. };
        let node = &self.local[&self.markets[unit].id];
        let stock = node.goods[good];
        // Keep the aggregate reserve and never re-export the center's funded spot cover.
        let reserve = if matches!(good, "coal" | "timber") {
            node.funded_daily_orders(good).max(stock.demanded - stock.produced)
        } else {
            (stock.demanded * 10.).max(SPOT_DAYS * node.funded_daily_orders(good))
        };
        (stock.inventory - reserve).min(liquidity - stock.exports).max(0.)
    }
}

impl CountryInputs {
    fn production_factor(&self, commodity: &Commodity) -> f64 {
        const MINERALS: &[&str] = &["coal", "iron_ore", "copper_ore", "crude_petroleum", "timber"];
        if let Some(index) = MINERALS.iter().position(|id| *id == commodity.commodity_id) {
            return (self.minerals[index] as f64 / 70.0).clamp(0.0, 2.5);
        }
        let agriculture = self.agriculture as f64 / 100.0;
        let industry = self.industry as f64 / 100.0;
        match commodity.category.as_str() {
            "agricultural_food" | "agricultural_raw" => agriculture.clamp(0.05, 2.2),
            "industrial_intermediate" | "capital_good" | "mass_manufacture" | "processed_food" | "military_good" =>
                industry.clamp(0.03, 2.4),
            _ => ((agriculture + industry) * 0.5).clamp(0.05, 1.8),
        }
    }
}

impl Commodity {
    fn daily_demand(&self, population: u64, income: u64) -> f64 {
        let income = (income as f64 / 2200.0).clamp(0.25, 3.0);
        let elasticity = self.income_elasticity_bp as f64 / BASIS_POINTS as f64;
        let factor = (1.0 + (income - 1.0) * elasticity).clamp(0.3, 3.5);
        self.base_daily_units_per_million * population as f64 / 1_000_000.0 * factor
    }
}

impl MarketInputs {
    // District and cart books measure tonnes continuously. Exclude numerical
    // dust from the top-up. Only long-distance freight requires a whole kg.
    fn rubber_draw_minimum(&self) -> f64 {
        if self.industry_rubber_balance { 16. * f64::EPSILON } else { 0.001 }
    }

    pub(crate) fn opening_demand_value(&self, unit: &str, good: &str, population: u64) -> Option<f64> {
        let item = self.commodities.iter().find(|item| item.commodity_id == good && item.category != "local_service")?;
        Some(item.daily_demand(population, self.countries.get(unit)?.income) * item.base_price_centimes as f64)
    }

    pub(crate) fn load(countries: BTreeMap<String, CountryInputs>) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Goods {
            schema_id: String,
            commodities: Vec<Commodity>,
            heating_substitutes: Vec<HeatingSubstitute>,
            milling_grains: Vec<String>,
        }
        let goods: Goods = serde_json::from_slice(include_bytes!("../../../data/alpha/commodity_market_1900.json"))?;
        if goods.schema_id != "alpha_commodity_market_1900_v1" || goods.commodities.is_empty() {
            return Err(invalid("invalid formal commodity catalog"));
        }
        let mut ids = std::collections::BTreeSet::new();
        for commodity in &goods.commodities {
            if !local_id(&commodity.commodity_id)
                || !ids.insert(&commodity.commodity_id)
                || !(1..=i32::MAX as i64).contains(&commodity.base_price_centimes)
                || commodity.base_daily_units_per_million < 0.0
            {
                return Err(invalid("invalid macro commodity source record"));
            }
        }
        let routes = load_routes(&countries)?;
        let indexes = goods.commodities.iter().enumerate().map(|(i,g)| (g.commodity_id.clone(), i)).collect();
        let processes = local::processes(&goods.commodities, &indexes)?;
        for grain in &goods.milling_grains {
            let Some(&i) = indexes.get(grain) else { return Err(invalid("unknown milling grain")); };
            if goods.commodities[i].category != "agricultural_food" || local::energy(grain) <= 0. {
                return Err(invalid("invalid milling grain"));
            }
        }
        let mut heating = goods.heating_substitutes;
        for rule in &mut heating {
            let energy = |id: &str| -> Option<u64> {
                let mass = goods.commodities[*indexes.get(id)?].unit_mass_kg;
                Some(u64::from(mass) * u64::from(fuel_energy::mj_per_tonne(id)?))
            };
            rule.energy = [energy(&rule.fuel).unwrap_or(0), energy(&rule.alternative).unwrap_or(0)];
            if !indexes.contains_key(&rule.fuel) || !indexes.contains_key(&rule.alternative)
                || rule.crop_residue_recovery_bp > 10_000
                || rule.fuel == rule.alternative || rule.energy.contains(&0) {
                return Err(invalid("invalid heating substitution"));
            }
        }
        Ok(Self { countries, commodities: goods.commodities, routes, indexes, processes,
            equipment_opening: None, separate_power_circuits: false, metered_power: false,
            industrial_feeders: false,
            industry_supply: false,
            industry_service: false,
            industry_susu: false,
            industry_rubber_haul: false,
            industry_rubber_balance: false,
            industry_rubber_transit: false,
            industry_ore_origin: false,
            industry_aden_coal: false,
            industry_assam: false,
            industry_amazon: false,
            industry_assam_rail: false,
            industry_namdang: false,
            industry_balakhany: false,
            industry_grozny_pipe: false,
            industry_campina_pipe: false,
            industry_field_supply: false,
            industry_balakhany_watches: false,
            industry_indies_lighting: false,
            industry_raj_lighting: false,
            industry_raj_lamp_budget: false,
            industry_raj_lamp_use: false,
            industry_lamp_priority: false,
            industry_lamp_room: false,
            industry_lamp_wallet: false,
            industry_machine_carry: false,
            industry_russian_lighting: false,
            industry_american_lighting: false,
            industry_german_lighting: false,
            industry_lamp_imports: false,
            industry_romanian_lighting: false,
            industry_retail_lamps: false,
            industry_clichy_crew: false,
            industry_clichy_reserve: false,
            industry_clichy_coal_cover: false,
            industry_clichy_restock: false,
            industry_clichy_entry: false,
            industry_clichy_spill: false,
            industry_clichy_settlement: false,
            industry_clichy_basket: false,
            industry_clichy_tail: false,
            industry_clichy_pair: false,
            industry_registered_stills: false,
            industry_clichy_dispatch: false,
            industry_clichy_lighting: false,
            industry_batignolles: false,
            opening_stock_processes: None, heating, milling_grains: goods.milling_grains })
    }
}

fn load_routes(countries: &BTreeMap<String, CountryInputs>) -> io::Result<Vec<TradeRoute>> {
    #[derive(Deserialize)]
    struct Transport {
        schema_id: String,
        maritime_field_order: Vec<String>,
        maritime_rows: Vec<Vec<Value>>,
        river_field_order: Vec<String>,
        river_rows: Vec<Vec<Value>>,
    }
    let table: Transport = serde_json::from_slice(include_bytes!(
        "../../../data/alpha/historical_transport_network_1900/transport_compact.json"
    ))?;
    if table.schema_id != "historical_transport_network_1900_compact_tables_v1" {
        return Err(invalid("invalid macro transport source table"));
    }
    let mut routes = Vec::new();
    let [id, origin, destination, days, capacity] = columns(&table.maritime_field_order, [
        "corridor_id", "origin_entity_id", "destination_entity_id", "duration_days", "capacity_index",
    ])?;
    for row in table.maritime_rows {
        if row.len() != table.maritime_field_order.len() {
            return Err(invalid("invalid maritime route row"));
        }
        let [id, origin, destination] = [id, origin, destination].map(|index| row[index].as_str());
        let (Some(id), Some(origin), Some(destination), Some(days), Some(_capacity)) =
            (id, origin, destination, row[days].as_u64(), row[capacity].as_u64())
        else {
            return Err(invalid("invalid maritime route fields"));
        };
        if origin == destination || !countries.contains_key(origin) || !countries.contains_key(destination) {
            continue;
        }
        let duration_hours = i64::try_from(days.max(1)).ok().and_then(|value| value.checked_mul(HOURS_PER_DAY))
            .ok_or_else(|| invalid("invalid maritime route duration"))?;
        routes.push(TradeRoute { id: id.to_owned(), origin: origin.to_owned(),
            destination: destination.to_owned(), duration_hours });
    }
    let [id, units, capacity] = columns(&table.river_field_order, ["corridor_id", "entity_ids", "capacity_index"])?;
    for row in table.river_rows {
        if row.len() != table.river_field_order.len() {
            return Err(invalid("invalid river route row"));
        }
        let (Some(id), Some(units), Some(_capacity)) = (row[id].as_str(), row[units].as_array(), row[capacity].as_u64())
        else {
            return Err(invalid("invalid river route fields"));
        };
        for (index, pair) in units.windows(2).enumerate() {
            let (Some(origin), Some(destination)) = (pair[0].as_str(), pair[1].as_str()) else {
                return Err(invalid("invalid river route economy"));
            };
            if origin == destination || !countries.contains_key(origin) || !countries.contains_key(destination) {
                continue;
            }
            routes.push(TradeRoute { id: format!("{id}:{index}"), origin: origin.to_owned(),
                destination: destination.to_owned(), duration_hours: 3 * HOURS_PER_DAY });
        }
    }
    Ok(routes)
}

#[cfg(test)]
mod staple_funding_tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn p73b_staple_budget_protects_both_sources_and_keeps_seller_cash_separate() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let unit = world.player_market_unit().unwrap();
        let mut economy = MacroEconomy::initialize(Arc::clone(&world.macro_economy().inputs), world.population_units());
        let market = economy.markets.get_mut(unit).unwrap();
        let mut book = Ledger::initialize_people([("person:buyer", 100), ("person:seller", 0)]).unwrap();
        book.buy_from_market("person:buyer", &market.id, "stock", 100, 0).unwrap();
        market.convertible.0 = 10;
        market.reserve_staples(&book, 25, 90);
        assert_eq!(market.staple_cash, 75);
        market.reserve_staples(&book, 25, 60);
        assert_eq!(market.staple_cash, 60);
        let imports = market.import_budget();
        assert_eq!(market.available_trade_budget(&book, 25), 25);
        assert_eq!(market.staple_trade_budget(&book, 25, "wheat"), 60 + imports);
        assert_eq!(market.staple_trade_budget(&book, 25, "raw_cotton"), 0);
        assert!(market.pay_order(&mut book, 26, 25, "ordinary", 1, |_, _| panic!()).is_err());
        let saved = market.snapshot(unit, 0);
        market.restore(map(&saved).unwrap()).unwrap();
        assert_eq!(market.available_trade_budget(&book, 25), 25);
        assert_eq!(market.staple_trade_budget(&book, 25, "wheat"), 60 + imports);
        assert_eq!(economy.discretionary_import_budget(unit), 0);
        assert_eq!(book.cash_conservation(), (100, 100));
    }
}
