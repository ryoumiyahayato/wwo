#[path = "formal_enterprise/market_production.rs"]
mod market_production;
mod catalog;
mod clearing;
mod production_cost;
#[path = "formal_enterprise/credit_market.rs"]
mod credit_market;
mod local;
mod paid_sales;
mod crises;
pub(crate) mod resources;
pub(crate) use catalog::CatalogMigration;
pub(crate) use local::{LocalMarket, LocalInputs, Productivity};
use paid_sales::PaidReplenishment;
use crate::{
    formal_bootstrap::{columns, local_id},
    formal_clock::{GameClock, MINUTES_PER_DAY, MINUTES_PER_HOUR},
    formal_ledger::{Ledger, PaymentLeg, TRANSPORT_ACCOUNT, MAX_AMOUNT},
    formal_population::{
        households::HouseholdCommodity,
        needs::{conditional_market_food_energy, recorded_food_energy, FoodEnergyEstimate},
    },
    transport::{ModeSet, operations::{Operations, Traffic}},
    formal_save::{field, lookup, integer, invalid, map, number, tagged, typed_int, typed_map},
    legacy_variant::encode_number,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io, sync::Arc};

const HOURS_PER_DAY: i64 = MINUTES_PER_DAY / MINUTES_PER_HOUR;
const BASIS_POINTS: i64 = 10_000;
const QUANTITY_EPSILON: f64 = 0.0001;
pub(crate) const MAX_DAILY_SHIPMENTS: usize = 96;
const MAX_SUPPLIERS_PER_GOOD: usize = 4;
const MAX_GOODS_PER_BUYER: usize = 10;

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
    pub(crate) fn tonnes(self, units: f64) -> f64 { units * f64::from(self.0) / 1000.0 }

    pub(crate) fn slots(self, units: f64) -> io::Result<u32> {
        let slots = self.tonnes(units).ceil();
        if !(1.0..=f64::from(u32::MAX)).contains(&slots) { return Err(invalid("invalid freight mass")); }
        Ok(slots as u32)
    }

    pub(crate) fn slots_milli(self, milli: i64) -> io::Result<u32> {
        if !(1..=MAX_AMOUNT).contains(&milli) { return Err(invalid("invalid freight quantity")); }
        let grams = i128::from(milli) * i128::from(self.0);
        u32::try_from((grams + 999_999) / 1_000_000).map_err(|_| invalid("freight mass exceeds capacity bounds"))
    }

    pub(crate) fn units_fitting(self, slots: u32) -> f64 { f64::from(slots) * 1000.0 / f64::from(self.0) }

    /// Largest quantity at/below the preceding whole-tonne boundary when
    /// the current lot pays for a partly empty last tonne. Quantity ticks are
    /// whole catalogue units (1,000 milli) or individual milli-units; never use
    /// floating multiplication to round a physical boundary up.
    pub(crate) fn lower_tonne_boundary(self, quantity: u64, milli_per_quantity: u64) -> Option<u64> {
        if self.0 == 0 || milli_per_quantity == 0 { return None; }
        let milli = quantity.checked_mul(milli_per_quantity)?;
        if milli == 0 || milli > MAX_AMOUNT as u64 { return None; }
        let grams = u128::from(milli) * u128::from(self.0);
        if grams % 1_000_000 == 0 { return None; }
        let full_tonne_grams = (grams / 1_000_000) * 1_000_000;
        let denominator = u128::from(self.0) * u128::from(milli_per_quantity);
        u64::try_from(full_tonne_grams / denominator).ok()
            .filter(|q| *q > 0 && *q < quantity)
    }

    /// Goods are funded by the local wholesaler; only carriage is funded by
    /// the national clearing pool. Freight buys whole one-tonne slots even when
    /// the commodity's catalogue unit is lighter than one tonne.
    pub(crate) fn affordable_units(self, ceiling: u32, price: i64, slot_fare: i64,
        goods_budget: f64, freight_budget: i64) -> f64 {
        if self.0 == 0 || price <= 0 || slot_fare < 0 || !goods_budget.is_finite()
            || goods_budget < 1. || freight_budget < 0 { return 0.; }
        let slots = if slot_fare == 0 { ceiling } else {
            u32::try_from(freight_budget / slot_fare).unwrap_or(u32::MAX).min(ceiling)
        };
        (goods_budget.floor() / price as f64).min(self.units_fitting(slots))
    }
}

/// An unsuccessful margin check is not a capacity/cash upper bound: a small
/// lot can lose money on a rounded tonne even when a larger lot earns a margin.
pub(crate) enum TradeLotQuote<T> {
    TooLarge,
    Unprofitable,
    Ready(T),
}

/// Try the full requested integer quantity first. The bounded fallback quotes
/// at most 131 candidates (full, 64 bracket steps, at most one distinct rounded
/// tonne boundary each, and the minimum). Typical successful lots need one.
/// Candidate quotation is read only; exactly one accepted plan is booked later.
/// This is a bounded opportunity search, not a global quantity optimum.
pub(crate) fn find_trade_lot<T>(
    maximum: u64,
    lower_tonne_boundary: impl Fn(u64) -> Option<u64>,
    mut quote: impl FnMut(u64) -> TradeLotQuote<T>,
) -> Option<(u64, T)> {
    fn boundary<T>(
        quantity: u64, lower: &impl Fn(u64) -> Option<u64>,
        quote: &mut impl FnMut(u64) -> TradeLotQuote<T>,
        seen: &mut std::collections::BTreeSet<u64>, accepted: &mut Option<(u64, T)>,
    ) {
        let Some(candidate) = lower(quantity).filter(|q| *q > 0 && *q < quantity)
            else { return };
        if !seen.insert(candidate) { return; }
        if let TradeLotQuote::Ready(result) = quote(candidate) {
            if accepted.as_ref().is_none_or(|(best, _)| candidate > *best) {
                *accepted = Some((candidate, result));
            }
        }
    }
    if maximum == 0 { return None; }
    let mut seen = std::collections::BTreeSet::from([maximum]);
    let mut accepted = None;
    match quote(maximum) {
        TradeLotQuote::Ready(result) => return Some((maximum, result)),
        TradeLotQuote::Unprofitable =>
            boundary(maximum, &lower_tonne_boundary, &mut quote, &mut seen, &mut accepted),
        TradeLotQuote::TooLarge => {}
    }
    let (mut low, mut high) = (1, maximum - 1);
    while low <= high {
        let quantity = low + (high - low) / 2;
        seen.insert(quantity);
        match quote(quantity) {
            TradeLotQuote::TooLarge => high = quantity - 1,
            TradeLotQuote::Unprofitable => {
                // Cash and calendar constraints passed. Seek their upper
                // feasible bracket, but separately probe the lower full-tonne
                // quantity: rounded slot costs make margin non-monotone.
                boundary(quantity, &lower_tonne_boundary, &mut quote, &mut seen, &mut accepted);
                low = quantity + 1;
            }
            TradeLotQuote::Ready(result) => {
                if accepted.as_ref().is_none_or(|(best, _)| quantity > *best) {
                    accepted = Some((quantity, result));
                }
                low = quantity + 1;
            }
        }
    }
    // A minimum lot can depart immediately when larger lots wait and pay the
    // 25% congestion supplement. A middle-lot loss must not hide that trade.
    if accepted.is_none() && seen.insert(1) {
        if let TradeLotQuote::Ready(result) = quote(1) { return Some((1, result)); }
    }
    accepted
}

/// A physical milli-unit invoice, rounded up once to ledger minor units.
pub(crate) fn trade_goods_value(milli: u64, price: i64) -> Option<i64> {
    if milli == 0 || milli > MAX_AMOUNT as u64 || price <= 0 { return None; }
    let value = (i128::from(milli) * i128::from(price) + 999) / 1000;
    i64::try_from(value).ok().filter(|v| (1..=MAX_AMOUNT).contains(v))
}

struct TradeRoute {
    id: String,
    origin: String,
    destination: String,
    duration_hours: i64,
}

pub(crate) struct MarketInputs {
    countries: BTreeMap<String, CountryInputs>,
    commodities: Vec<Commodity>,
    routes: Vec<TradeRoute>,
    processes: Vec<local::Process>,
    indexes: BTreeMap<String, usize>,
}

pub struct MacroEconomy {
    inputs: Arc<MarketInputs>,
    markets: BTreeMap<String, Market>,
    shipments: Vec<Shipment>,
    last_arrivals: Vec<Shipment>,
    last_settlement_hour: i64,
    next_shipment: u64,
    stock_revision: u64,
    pub(crate) local: BTreeMap<String, LocalMarket>,
    industrial_output_milli: BTreeMap<String, BTreeMap<String, i64>>,
    industrial_orders: BTreeMap<String,BTreeMap<String,[f64;2]>>,
    // One daily forecast rebuilt from actual paid Investment records; no save state.
    paid_investment_orders: BTreeMap<String, BTreeMap<String, f64>>,
    industrial_payroll: BTreeMap<String,f64>,
    industrial_hours: BTreeMap<String,f64>,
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

pub struct Market {
    pub id: String,
    pub commodities: BTreeMap<String, CommodityState>,
    pub gold_reserve_units: f64,
    pub trade_balance_centimes: i64,
    pub tariff_revenue_centimes: i64,
    daily_totals: Option<DailyTotals>,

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
    pub inventory: f64,
    pub price_centimes: i64,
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

#[derive(Debug, Deserialize, PartialEq, Serialize)]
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

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TradeCarriage {
    pub reservation: u64,
    pub from: String,
    pub fare_centimes: i64,
    pub arrival_minute: i64,
    pub held: bool,
    /// Contracting centers survive a change of carrier or intermediate station.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centers: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_markets: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_slots: Option<u32>,
}

impl MacroEconomy {
    pub(crate) fn initialize(inputs: Arc<MarketInputs>, population: &BTreeMap<String, u64>) -> Self {
        let mut markets = BTreeMap::new();
        for (unit, country) in &inputs.countries {
            let population = population[unit];
            let commodities = inputs.commodities.iter().map(|commodity| {
                let demand = commodity.daily_demand(population, country.income);
                let factor = country.production_factor(commodity);
                let inventory = (demand * (8.0 + 22.0 * factor)).max(factor * 40.0);
                (commodity.commodity_id.clone(), CommodityState {
                    inventory, price_centimes: commodity.base_price_centimes, ..Default::default()
                })
            }).collect();
            let confidence = (country.confidence as f64 / BASIS_POINTS as f64).max(0.1);
            let gold_reserve_units = (population as f64 * country.income as f64 * confidence / 1_000_000.0).max(1.0);
            markets.insert(unit.clone(), Market {
                id: format!("market:legacy_aggregate:{unit}"),
                commodities,
                gold_reserve_units,
                trade_balance_centimes: 0,
                tariff_revenue_centimes: 0,
                daily_totals: None,

            });
        }
        Self { inputs, markets, shipments: Vec::new(), last_arrivals: Vec::new(), last_settlement_hour: 0, next_shipment: 1, stock_revision: 0, local: BTreeMap::new(), industrial_orders:BTreeMap::new(),paid_investment_orders:BTreeMap::new(),industrial_payroll:BTreeMap::new(), industrial_hours: BTreeMap::new(), industrial_output_milli: BTreeMap::new() }
    }

    pub fn markets(&self) -> &BTreeMap<String, Market> {
        &self.markets
    }

    #[cfg(test)]
    pub(crate) fn set_test_local_inventory(&mut self, center: &str, good: &str, inventory: f64) {
        let local = self.local.get_mut(center).unwrap();
        let previous = local.goods[good].inventory;
        // A test that explicitly removes physical fixture stock also removes
        // its proportional basis; newly inserted fixture stock has no paid basis.
        if inventory < previous {
            local.costs_mut().write_off(good, previous, previous - inventory).unwrap();
            local.refresh_cost_balance();
        }
        let delta = inventory - previous;
        local.goods.get_mut(good).unwrap().inventory = inventory;
        self.markets.get_mut(&local.unit).unwrap().commodities.get_mut(good).unwrap().inventory += delta;
        self.stock_revision += 1;
    }

    pub(crate) fn remit_levy(&mut self, unit: &str, ledger: &mut Ledger, treasury: &str, day: i64, amount: i64) -> io::Result<()> {
        self.remit_tax(unit, ledger, treasury, day, amount, false)
    }

    pub(crate) fn remit_tax(&mut self, unit: &str, ledger: &mut Ledger, treasury: &str, day: i64, amount: i64, customs: bool) -> io::Result<()> {
        if amount == 0 { return Ok(()); }
        let market = self.markets.get_mut(unit).ok_or_else(|| invalid("unknown fiscal market"))?;
        let (prefix, kind) = if customs { ("customs", "import_duty") } else { ("levy", "market_levy") };
        let id = format!("{prefix}:{unit}:{treasury}:{day}");
        let minute = day * MINUTES_PER_DAY;
        let payer = format!("account:market_receipts:{}", market.id);
        if ledger.has_payment(&id, &payer, treasury, amount, kind, unit) { return Ok(()); }
        let total = if customs { market.tariff_revenue_centimes.checked_add(amount).ok_or_else(|| invalid("tariff total overflow"))? }
            else { market.tariff_revenue_centimes };
        market.pay_order(ledger, amount, &id, minute, |ledger, _| {
            ledger.transfer(&id, &payer, treasury, amount, minute, kind, unit)
        })?;
        market.tariff_revenue_centimes = total;
        Ok(())
    }

    pub(crate) fn bulk_terms(&self, good: &str) -> Option<(FreightMass, f64, f64)> {
        let item = &self.inputs.commodities[*self.inputs.indexes.get(good)?];
        (item.trade_class == "global_bulk" && item.international_liquidity_units > 0 && item.unit_mass_kg > 0)
            .then_some((FreightMass(item.unit_mass_kg), item.target_stock_days, item.international_liquidity_units as f64))
    }

    pub(crate) fn stock_revision(&self) -> u64 { self.stock_revision }

    pub(crate) fn district_commodities(&self) -> impl Iterator<Item = DistrictCommodity<'_>> {
        self.inputs.commodities.iter().filter_map(move |item| {
            if item.category == "local_service" || item.unit_name_zh.is_empty() { return None; }
            Some(DistrictCommodity {
                id: &item.commodity_id, unit: &item.unit_name_zh, base_price_centimes: item.base_price_centimes,
                basket_weight: item.base_daily_units_per_million,
                demand_per_resident: item.base_daily_units_per_million / 1_000_000.,
                target_stock_days: item.target_stock_days,
            })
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

    pub fn shipments(&self) -> &[Shipment] {
        &self.shipments
    }

    /// Paid cargo in custody still belongs to the buyer, but cannot cover a new shortage.
    pub(crate) fn fulfillable_shipments(&self) -> impl Iterator<Item = &Shipment> {
        self.shipments.iter().filter(|shipment| {
            shipment.carriage.as_ref().is_none_or(|carriage| !carriage.held)
        })
    }

    pub fn last_arrivals(&self) -> &[Shipment] {
        &self.last_arrivals
    }

    pub(crate) fn restore_arrivals(&mut self, arrivals: Vec<Shipment>, now: i64) -> io::Result<()> {
        let mut ids = self.shipments.iter().map(|row| &row.id).collect::<std::collections::BTreeSet<_>>();
        for row in &arrivals {
            let sequence = row.id.strip_prefix("formal_shipment:").and_then(|id| id.parse::<u64>().ok());
            let route = self.inputs.routes.iter().find(|route| route.id == row.route_id);
            if !ids.insert(&row.id) || !sequence.is_some_and(|id| (1..self.next_shipment).contains(&id))
                || row.dispatch_hour < 0 || row.dispatch_hour >= row.arrival_hour
                || row.arrival_hour < self.last_settlement_hour - HOURS_PER_DAY + 1
                || row.carriage.as_ref().map_or(row.arrival_hour > self.last_settlement_hour, |c| c.held || c.arrival_minute < 0 || c.arrival_minute > now || c.arrival_minute.checked_add(59).map(|n| n / 60) != Some(row.arrival_hour))
                || !row.units.is_finite() || row.units <= 0.0 || row.value_centimes <= 0
                || (row.origin == row.destination && !row.internal_transfer()) || !self.markets.contains_key(&row.origin)
                || !self.markets.get(&row.destination).is_some_and(|market| market.commodities.contains_key(&row.commodity))
                || row.carriage.is_none() && !route.is_some_and(|route| row.dispatch_hour.checked_add(route.duration_hours) == Some(row.arrival_hour)
                    && ((route.origin == row.origin && route.destination == row.destination)
                        || (route.origin == row.destination && route.destination == row.origin)))
            {
                return Err(invalid("invalid completed macro shipment"));
            }
        }
        self.last_arrivals = arrivals;
        Ok(())
    }

    pub fn last_settlement_hour(&self) -> i64 {
        self.last_settlement_hour
    }

    pub(crate) fn freight_mass(&self, good: &str) -> io::Result<FreightMass> {
        self.inputs.commodities.iter().find(|item| item.commodity_id == good && item.unit_mass_kg > 0)
            .map(|item| FreightMass(item.unit_mass_kg)).ok_or_else(|| invalid("该商品没有可托运的实物质量。"))
    }

    pub fn freight_tonnes(&self, good: &str, units: f64) -> Option<f64> {
        self.freight_mass(good).ok().filter(|_| units >= 0.0 && units.is_finite()).map(|mass| mass.tonnes(units))
    }

    pub fn commodity_info(&self, good: &str) -> Option<(&str, &str, &str)> {
        let info = self.inputs.commodities.iter().find(|item| item.commodity_id == good)?;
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
        let amount_centimes = CommodityState { price_centimes: price, ..*stock }.quote(quantity)?;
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
    /// Prices are whole minor units, quantities are thousandths of a catalogue unit.
    pub(crate) fn sell_existing_stock<T>(
        &mut self,
        resident_unit: &str,
        market_id: &str,
        quote: RetailQuote,
        expected_price: i64,
        minute: i64,
        pay: impl FnOnce(i64) -> io::Result<T>,
    ) -> io::Result<(i64, T)> {
        let RetailQuote { stock_center, commodity_id, quantity_milli, unit_centimes, amount_centimes } = quote;
        let current = self.retail_quote(resident_unit, &stock_center, &commodity_id, quantity_milli, unit_centimes)?;
        if expected_price != current.unit_centimes || amount_centimes != current.amount_centimes {
            return Err(invalid("purchase quote price has changed"));
        }
        let market = self.markets.get_mut(resident_unit).filter(|market| market.id == market_id)
            .ok_or_else(|| invalid("person cannot access this statistical market"))?;
        let state = market.commodities.get_mut(&commodity_id)
            .ok_or_else(|| invalid("commodity is absent from the market"))?;
        let local = self.local.get_mut(&stock_center).unwrap();
        let settled_minute = self.last_settlement_hour.checked_mul(MINUTES_PER_HOUR)
            .ok_or_else(|| invalid("paid sale settlement date exceeds world clock"))?;
        let quantity_after = local.paid_replenishment.quantity_after_sale(
            &commodity_id, quantity_milli, minute, settled_minute)?;
        let quantity = quantity_milli as f64 / 1000.;
        let receipts = local.receipts_due.checked_add(amount_centimes)
            .filter(|amount| *amount <= MAX_AMOUNT)
            .ok_or_else(|| invalid("producer sales claim exceeds bounds"))?;
        let mut costs = local.cost_book();
        costs.credit_sale(&commodity_id, local.goods[&commodity_id].inventory, quantity)?;
        costs.assets()?;
        let paid = pay(amount_centimes)?;
        local.goods.get_mut(&commodity_id).unwrap().inventory -= quantity;
        local.receipts_due = receipts;
        local.apply_cost_book(costs)?;
        local.paid_replenishment.record_paid_sale(commodity_id, quantity_after, minute);
        state.inventory = (state.inventory-quantity).max(0.);
        self.stock_revision += 1;
        Ok((amount_centimes, paid))
    }

    /// A consigned lot enters the destination's physical inventory at its effective
    /// local price. Round buyer payouts down; the receiver need not own stock already.
    pub(crate) fn freight_bid(&self, unit: &str, center: &str, good: &str, quantity_milli: i64, price: i64) -> io::Result<FreightBid> {
        self.local.get(center).filter(|node| node.unit == unit).and_then(|node| node.goods.get(good))
            .filter(|_| self.purchasable(good))
            .ok_or_else(|| invalid("目的地没有接收此货物的市场。"))?;
        if !(1..=MAX_AMOUNT).contains(&quantity_milli) || price <= 0 {
            return Err(invalid("货量或买价无效。"));
        }
        let value = i128::from(quantity_milli) * i128::from(price) / 1000;
        let amount = i64::try_from(value).ok().filter(|amount| (1..=crate::formal_ledger::MAX_AMOUNT).contains(amount))
            .ok_or_else(|| invalid("货批金额超出可结算范围。"))?;
        Ok(FreightBid { unit_centimes: price, amount_centimes: amount,
            stock_center: center.into(), commodity_id: good.into(), quantity_milli })
    }

    pub(crate) fn bid_budget(&self, unit: &str, good: &str, ledger: &Ledger) -> i64 {
        let market = &self.markets[unit];
        let state = market.commodities[good];
        let restocking = self.inputs.commodities.iter().find(|c| c.commodity_id == good)
            .is_some_and(|c| state.unmet > 0.0 || state.inventory < state.demanded * c.target_stock_days);
        if restocking { market.trade_budget(ledger) } else { ledger.market_cash(&market.id) }
    }

    pub(crate) fn receive_player_freight(
        &mut self, unit: &str, bid: FreightBid, expected_price: i64,
        ledger: &mut Ledger, seller: &str, reference: &str, now: i64,
    ) -> io::Result<i64> {
        let FreightBid { stock_center, commodity_id: good, quantity_milli, unit_centimes: price, amount_centimes: amount } = bid;
        let current = self.freight_bid(unit, &stock_center, &good, quantity_milli, price)?;
        if expected_price != current.unit_centimes || amount != current.amount_centimes {
            return Err(invalid("目的地收购报价已变动。"));
        }
        let local = self.local.get_mut(&stock_center).filter(|node| node.unit==unit && node.goods.contains_key(&good))
            .ok_or_else(|| invalid("unknown freight receiver"))?;
        let mut costs = local.cost_book();
        // The same country's market/gold pays this consignment. It is a real
        // cash-to-inventory capital transfer, not another debit to local P and
        // not a zero-cost gift to be distributed as gross sales later.
        costs.add_stock(&good, amount as f64)?;
        costs.assets()?;
        let market = self.markets.get_mut(unit).expect("quoted market");
        let state = market.commodities.get(&good).expect("quoted commodity");
        let inventory = state.inventory + quantity_milli as f64 / 1000.0;
        if !inventory.is_finite() || inventory <= state.inventory {
            return Err(invalid("目的地无法登记这批库存。"));
        }
        market.pay_order(ledger, amount, reference, now, |ledger, market| {
            ledger.pay_market_bid(market, seller, reference, amount, now)
        })?;
        local.apply_cost_book(costs)?;
        local.goods.get_mut(&good).unwrap().inventory += quantity_milli as f64 / 1000.;
        market.commodities.get_mut(&good).unwrap().inventory = inventory;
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
            if !sequence.is_some_and(|id| ids.insert(id))
                || shipment.dispatch_hour < 0 || shipment.dispatch_hour > economy.last_settlement_hour
                || (shipment.carriage.is_none() && shipment.arrival_hour <= economy.last_settlement_hour) || shipment.arrival_hour <= shipment.dispatch_hour
                || shipment.units <= 0.0 || shipment.value_centimes <= 0
                || (shipment.origin == shipment.destination && !shipment.internal_transfer()) || !economy.markets.contains_key(&shipment.origin)
                || shipment.carriage.is_none() && !valid_route
                || !economy.markets.get(&shipment.destination).is_some_and(|m| m.commodities.contains_key(&shipment.commodity))
            {
                return Err(invalid("invalid saved macro shipment"));
            }
            economy.shipments.push(shipment);
        }
        Ok(economy)
    }

    /// Exercise the existing native market readers without materializing the
    /// population or ledger journals. The current catchment directory supplies
    /// the expected local identities; all saved numeric rows still pass through
    /// the normal strict restore and local/consolidated-stock reconciliation.
    pub(crate) fn validate_native_market_state(
        &self, population: &BTreeMap<String, u64>, clock: GameClock,
    ) -> io::Result<()> {
        let saved = typed_map(self.persistent_fields(clock));
        let migration = CatalogMigration::for_snapshot(&saved)?;
        let mut restored = Self::restore(Arc::clone(&self.inputs), population, &saved, clock)?;
        let local: BTreeMap<String, LocalMarket> =
            serde_json::from_value(serde_json::to_value(&self.local)?)?;
        restored.local = self.local.clone();
        restored.restore_local(local, migration, clock.snapshot().total_minutes)?;
        let arrivals: Vec<Shipment> =
            serde_json::from_value(serde_json::to_value(&self.last_arrivals)?)?;
        restored.restore_arrivals(arrivals, clock.snapshot().total_minutes)?;
        Ok(())
    }

    /// Values owned by the daily market simulation, in the original save schema.
    /// The composition root supplies the evidence references and seller accounts.
    pub fn persistent_fields(&self, clock: GameClock) -> [(&'static str, Value); 7] {
        let markets = self.markets.iter().map(|(unit, market)| {
            (market.id.as_str(), market.snapshot(unit, self.last_settlement_hour))
        });
        let shipments = self.shipments.iter().map(Shipment::snapshot).collect::<Vec<_>>();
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

    // Economic-only callers use the same opening/closing phases. The formal
    // world inserts its named industrial plants after receipts and arrivals.
    pub(crate) fn settle(
        &mut self,
        clock: GameClock,
        population: &BTreeMap<String, u64>,
        managed_population: &BTreeMap<String, u64>,
        inputs: &BTreeMap<String, LocalInputs>,
        transport: &mut Operations,
        ledger: &mut Ledger,
    ) -> io::Result<usize> {
        let first_arrival = self.prepare_daily_settlement(
            clock, population, managed_population, transport, ledger)?;
        self.finish_daily_settlement(clock, inputs);
        Ok(first_arrival)
    }

    /// Open the next daily import window before either industrial or household
    /// production uses its shelves. Non-midnight deliveries remain immediate.
    pub(crate) fn prepare_daily_settlement(
        &mut self,
        clock: GameClock,
        population: &BTreeMap<String, u64>,
        managed_population: &BTreeMap<String, u64>,
        transport: &mut Operations,
        ledger: &mut Ledger,
    ) -> io::Result<usize> {
        if self.last_settlement_hour.checked_add(HOURS_PER_DAY) != Some(clock.current_hour())
            || clock.snapshot().total_minutes % MINUTES_PER_DAY != 0
        {
            return Err(invalid("macro settlement requires the next daily boundary"));
        }
        self.check_responsibility(population, managed_population)?;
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
        self.last_arrivals.retain(|row| row.arrival_hour > hour - HOURS_PER_DAY);
        let first_arrival = self.last_arrivals.len();
        self.deliver_legacy_shipments(hour);
        self.settle_transport(transport, ledger, minute)?;

        self.redeem_producer_receipts(ledger, minute)?;
        Ok(first_arrival)
    }

    /// Complete exactly the day opened above, after the formal world's plants
    /// have posted their real input purchases, output, hours and wages.
    pub(crate) fn finish_daily_settlement(
        &mut self,
        clock: GameClock,
        inputs: &BTreeMap<String, LocalInputs>,
    ) {
        self.settle_local_markets(inputs);
        self.last_settlement_hour = clock.current_hour();
        self.stock_revision += 1;
    }

    fn deliver_legacy_shipments(&mut self, hour: i64) {
        let arrived: Vec<_> = self.shipments.extract_if(.., |row| row.carriage.is_none() && row.arrival_hour <= hour).collect();
        for shipment in arrived { self.deliver(shipment); }
    }

    pub(crate) fn receiving_market(&self, shipment: &Shipment) -> String {
        shipment.carriage.as_ref().and_then(|c| c.stock_markets.as_ref().map(|ids| ids[1].clone())
            .or_else(|| c.centers.as_ref().map(|ids| format!("market:center:{}", ids[1]))))
            .filter(|id| self.local.get(id).is_some_and(|node| node.unit == shipment.destination))
            .unwrap_or_else(|| self.markets[&shipment.destination].id.clone())
    }

    fn deliver(&mut self, shipment: Shipment) {
        let key = self.receiving_market(&shipment);
        let market = self.markets.get_mut(&shipment.destination).expect("known destination");
        let good = market.commodities.get_mut(&shipment.commodity).expect("known good");
        let local = self.local.get_mut(&key).expect("receiving catchment");
        let mut costs = local.cost_book();
        costs.arrive(&shipment.commodity, shipment.value_centimes as f64)
            .expect("a delivery transfers the existing paid consignment cost");
        local.apply_cost_book(costs).expect("finite delivered stock cost");
        let stock = local.goods.get_mut(&shipment.commodity).unwrap();
        stock.inventory += shipment.units;
        stock.imports += shipment.units;
        good.inventory += shipment.units;
        good.imports += shipment.units;
        market.trade_balance_centimes -= shipment.value_centimes;
        self.markets.get_mut(&shipment.origin).unwrap().trade_balance_centimes += shipment.value_centimes;
        self.last_arrivals.push(shipment);
        self.stock_revision += 1;
    }

    pub(crate) fn reservation_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.shipments.iter().filter_map(|s| s.carriage.as_ref().map(|c| c.reservation))
    }

    pub(crate) fn validate_transport(&self, transport: &Operations, ledger: &Ledger) -> io::Result<()> {
        for shipment in self.shipments.iter().chain(&self.last_arrivals) {
            let Some(c) = &shipment.carriage else { continue };
            let buyer = format!("account:market_receipts:{}", self.markets[&shipment.destination].id);
            let seller = format!("account:market_receipts:{}", self.markets[&shipment.origin].id);
            if !shipment.internal_transfer() && !ledger.has_payment(&format!("goods:{}", shipment.id), &buyer, &seller, shipment.value_centimes, "goods", &shipment.id)
                || !ledger.has_payment(&format!("carriage:{}", c.reservation), &buyer, TRANSPORT_ACCOUNT, c.fare_centimes, "freight", &shipment.id)
                || c.centers.as_ref().is_some_and(|[from, to]| from == to
                    || transport.network().unit_at(from) != Some(&shipment.origin)
                    || transport.network().unit_at(to) != Some(&shipment.destination))
                || transport.network().segment(&shipment.route_id).is_none()
                || c.mass_slots.is_some_and(|slots| self.freight_mass(&shipment.commodity).and_then(|m| m.slots(shipment.units)).ok() != Some(slots))
                || c.arrival_minute.checked_add(59).map(|m| m / 60) != Some(shipment.arrival_hour)
            { return Err(invalid("macro shipment conflicts with recorded goods or freight payment")); }
        }
        for shipment in &self.shipments {
            let Some(c) = &shipment.carriage else { continue };
            let plan = transport.plan(c.reservation).ok_or_else(|| invalid("macro freight reservation missing"))?;
            let buyer = format!("account:market_receipts:{}", self.markets[&shipment.destination].id);
            let refund = transport.unused_fare(c.reservation).unwrap_or(0);
            if transport.traffic(c.reservation) != Some(Traffic::Trade)
                || carriage_corridor(plan) != shipment.route_id || plan.route().from != c.from
                || c.centers.as_ref().map_or_else(|| transport.network().area_node(&shipment.destination),
                    |[_, to]| transport.network().routing_node(to)) != Some(plan.route().to.as_str())
                || plan.load_units() != c.mass_slots.unwrap_or_else(|| shipment.units.ceil() as u32) || c.fare_centimes != plan.fare_centimes()
                || plan.arrival_minute() != c.arrival_minute || c.held != transport.held(c.reservation).is_some()
                || refund > 0 && !ledger.has_payment(&format!("held-refund:{}", c.reservation), TRANSPORT_ACCOUNT, &buyer, refund, "cargo_refund", &shipment.id)
            { return Err(invalid("macro shipment conflicts with reservation or payment")); }
        }
        Ok(())
    }

    /// Synchronize detention and unused-fare refunds without delivering arrivals.
    /// Naval access can change between ticks, including during native restoration
    /// before local inventories and finance have been restored.
    pub(crate) fn settle_held_transport(&mut self, transport: &Operations, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        if !transport.trade_event_pending() { return Ok(()); }
        for row in &mut self.shipments {
            let Some(c) = &mut row.carriage else { continue };
            if !c.held && transport.held(c.reservation).is_some() {
                let refund = transport.unused_fare(c.reservation).unwrap_or(0);
                if refund > 0 {
                    let account = format!("account:market_receipts:{}", self.markets[&row.destination].id);
                    ledger.transfer(&format!("held-refund:{}", c.reservation), TRANSPORT_ACCOUNT,
                        &account, refund, now, "cargo_refund", &row.id)?;
                }
                c.held = true;
                self.stock_revision += 1;
            }
        }
        Ok(())
    }

    pub(crate) fn settle_transport(&mut self, transport: &mut Operations, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        if !transport.trade_event_pending() { return Ok(()); }
        self.settle_held_transport(transport, ledger, now)?;
        let mut idx = 0;
        while idx < self.shipments.len() {
            let row = &mut self.shipments[idx];
            let Some(c) = &mut row.carriage else { idx += 1; continue };
            if transport.completed(c.reservation).is_some() {
                transport.finish(c.reservation);
                let row = self.shipments.remove(idx);
                self.deliver(row);
                continue;
            }
            idx += 1;
        }
        transport.clear_trade_event();
        Ok(())
    }

    pub(crate) fn retry_held(&mut self, transport: &mut Operations, ledger: &mut Ledger, now: i64,
        policy: &crate::formal_bootstrap::bulk_trade::TradePolicy) -> io::Result<()> {
        for row in &mut self.shipments {
            let Some(c) = row.carriage.as_mut().filter(|c| c.held) else { continue };
            let from = transport.held(c.reservation).expect("held cargo station").to_owned();
            let to = transport.plan(c.reservation).expect("held reservation").route().to.clone();
            let Some(modes) = policy.modes(&row.origin, &row.destination, c.centers.as_ref()) else { continue };
            let item = self.inputs.commodities.iter().find(|item| item.commodity_id == row.commodity)
                .ok_or_else(|| invalid("unknown held cargo"))?;
            let slots = FreightMass(item.unit_mass_kg).slots(row.units)?;
            let Ok(plan) = transport.quote_held_trade(c.reservation, &from, &to, modes, slots, now) else { continue };
            let buyer = &self.markets[&row.destination].id;
            let fare = plan.fare_centimes();
            if self.markets[&row.destination].trade_budget(ledger) < fare { continue; }
            let arrival = plan.arrival_minute();
            let route_id = carriage_corridor(&plan).to_owned();
            let id = transport.reserve_trade(plan)?;
            let payer = format!("account:market_receipts:{buyer}");
            let reference = format!("carriage:{id}");
            if let Err(error) = self.markets.get_mut(&row.destination).unwrap().pay_order(
                ledger, fare, &reference, now, |ledger, _| {
                    ledger.transfer(&reference, &payer, TRANSPORT_ACCOUNT, fare, now, "freight", &row.id)
                },
            ) {
                transport.finish(id);
                return Err(error);
            }
            transport.finish(c.reservation);
            *c = TradeCarriage { stock_markets: c.stock_markets.take(), centers: c.centers.take(), reservation: id, from, fare_centimes: fare, arrival_minute: arrival, held: false, mass_slots: Some(slots) };
            row.route_id = route_id;
            row.arrival_hour = (arrival + 59) / 60;
        }
        Ok(())
    }

    pub(crate) fn dispatch_shortages(&mut self, hour: i64, transport: &mut Operations, ledger: &mut Ledger,
        policy: &crate::formal_bootstrap::bulk_trade::TradePolicy, center_units: &std::collections::BTreeSet<String>, mut dispatched: usize) -> io::Result<()> {
        let now = hour * MINUTES_PER_HOUR;
        if dispatched >= MAX_DAILY_SHIPMENTS { return Ok(()); }
        let mut inbound = BTreeMap::<String, BTreeMap<String, f64>>::new();
        for s in self.fulfillable_shipments() {
            *inbound.entry(self.receiving_market(s)).or_default().entry(s.commodity.clone()).or_default() += s.units;
        }
        // Stocks can only be sold down during this matching pass. Recheck each seller
        // against its remaining inventory before committing an order.
        let mut surplus_markets = BTreeMap::<String, Vec<String>>::new();
        for (unit, market) in &self.markets {
            for (id, stock) in &self.local[&market.id].goods {
                if stock.surplus() > QUANTITY_EPSILON {
                    surplus_markets.entry(id.clone()).or_default().push(unit.clone());
                }
            }
        }
        let inputs = Arc::clone(&self.inputs);
        let stations: BTreeMap<_, _> = inputs.countries.keys().filter_map(|unit| {
            let place = transport.network().area_node(unit)?;
            Some((unit, transport.freight_station(place)?))
        }).collect();
        for receiver in inputs.countries.keys() {
            let Some(to) = transport.network().area_node(receiver).map(str::to_owned) else { continue };

            let mut shortages: Vec<_> = inputs.commodities.iter()
                .filter(|commodity| commodity.international_liquidity_units > 0 && commodity.unit_mass_kg > 0)
                .filter_map(|commodity| {
                    let id = &commodity.commodity_id;
                    let due = inbound.get(&self.markets[receiver].id).and_then(|market| market.get(id)).copied().unwrap_or(0.0);
                    let local = self.local[&self.markets[receiver].id].goods[id];
                    // Buy for the next two settlements when local output cannot replenish the stock.
                    let material_orders = self.local[&self.markets[receiver].id].input_orders.get(id).copied().unwrap_or(0.);
                    let unmet = local.unmet + (2.0 * (local.demanded + material_orders - local.produced) - local.inventory).max(0.0) - due;
                    (unmet > QUANTITY_EPSILON).then_some((id, unmet, FreightMass(commodity.unit_mass_kg)))
                }).collect();
            if shortages.is_empty() || self.markets[receiver].trade_budget(ledger) == 0 { continue; }
            let Some(&station) = stations.get(receiver) else { continue };

            // Route ceilings and base fares are shared by all goods on a market pair.
            // Occupied windows and congestion supplements are quoted anew for each lot.
            shortages.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut filled_goods = 0;
            for (commodity, mut remaining, mass) in shortages {
                let Some(origins) = surplus_markets.get(commodity) else { continue };
                let bid = self.local[&self.markets[receiver].id].goods[commodity].price_centimes as u128 * 1000;
                let mut suppliers: Vec<_> = origins.iter().filter_map(|origin| {
                    // A second aggregate order must not bypass a center's customs or blocked route.
                    if center_units.contains(receiver) && center_units.contains(origin)
                        && self.bulk_terms(commodity).is_some() { return None; }
                    let source_station = *stations.get(origin)?;
                    let rate = transport.freight_rates_from(source_station, station, ModeSet::ALL, false)[source_station]?.fare;
                    let good = self.local[&self.markets[origin].id].goods[commodity];
                    let landed = good.price_centimes as u128 * 1000 + u128::from(rate) * u128::from(mass.0);
                    (landed <= bid && good.surplus() > QUANTITY_EPSILON).then_some((landed, origin))
                }).collect();
                suppliers.sort_unstable();
                let mut filled_suppliers = 0;
                for (_, origin) in suppliers {
                    if remaining <= QUANTITY_EPSILON || self.markets[receiver].trade_budget(ledger) <= 0 { break; }
                    let Some(from) = transport.network().area_node(origin).map(str::to_owned) else { continue };
                    let Some(modes) = policy.modes(origin, receiver, None) else { continue };
                    let Some(path) = transport.bulk_route(&from, &to, modes) else { continue };
                    let ceiling = path.ceiling;
                    let base_fare = path.base_fare_per_tonne();
                    let budget = self.markets[receiver].trade_budget(ledger);
                    let good = self.local[&self.markets[origin].id].goods[commodity];
                    let affordable = self.local[&self.markets[receiver].id].producer_cash / good.price_centimes as f64;
                    let units = remaining.min(good.surplus()).min(affordable.floor())
                        .min(mass.affordable_units(ceiling, good.price_centimes, base_fare,
                            self.local[&self.markets[receiver].id].producer_cash, budget));
                    if units <= QUANTITY_EPSILON { continue; }
                    // A full lot may miss the departure window or its real
                    // congestion fare may exceed the indicative budget. Keep
                    // the original aggregate contract (goods + carriage here;
                    // formal customs are assessed by the host on arrival),
                    // and search smaller transferable quantities before giving up.
                    let maximum = local::available_milli(units);
                    let goods_cash = self.local[&self.markets[receiver].id].producer_cash;
                    let bid_price = self.local[&self.markets[receiver].id].goods[commodity].price_centimes;
                    let Some((milli, (plan, value))) = find_trade_lot(maximum, |q| mass.lower_tonne_boundary(q, 1), |milli| {
                        let Some(value) = trade_goods_value(milli, good.price_centimes) else { return TradeLotQuote::TooLarge };
                        let Ok(slots) = mass.slots_milli(milli as i64) else { return TradeLotQuote::TooLarge };
                        let Ok(plan) = transport.quote_bulk(&path, slots, now, now + MINUTES_PER_DAY - 1)
                            else { return TradeLotQuote::TooLarge };
                        let fare = plan.fare_centimes();
                        if value as f64 > goods_cash || fare > budget { return TradeLotQuote::TooLarge; }
                        let Some(destination_value) = trade_goods_value(milli, bid_price) else { return TradeLotQuote::TooLarge };
                        if value.checked_add(fare).is_none_or(|paid| paid > destination_value) {
                            return TradeLotQuote::Unprofitable;
                        }
                        TradeLotQuote::Ready((plan, value))
                    }) else { continue };
                    let units = milli as f64 / 1000.;
                    self.book_trade(origin, receiver, commodity, units, value, plan, None, None, transport, ledger, hour)?;
                    remaining -= units;
                    dispatched += 1;
                    if dispatched == MAX_DAILY_SHIPMENTS { return Ok(()); }
                    filled_suppliers += 1;
                    if filled_suppliers == MAX_SUPPLIERS_PER_GOOD { break; }
                }
                if filled_suppliers > 0 {
                    filled_goods += 1;
                    if filled_goods == MAX_GOODS_PER_BUYER { break; }
                }
            }
        }
        Ok(())
    }
}

impl MacroEconomy {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn book_trade(&mut self, origin: &str, receiver: &str, commodity: &str, units: f64, value: i64,
        plan: crate::transport::operations::Plan, centers: Option<[String; 2]>, stock_markets: Option<[String; 2]>, transport: &mut Operations,
        ledger: &mut Ledger, hour: i64,
    ) -> io::Result<()> {
        let from = plan.route().from.clone();
        let source = stock_markets.as_ref().map_or(&self.markets[origin].id, |ids| &ids[0]).clone();
        if !self.local_good(&source, commodity).is_some_and(|g| units > 0. && g.inventory >= units) {
            return Err(invalid("insufficient stock at dispatch center"));
        }
        let destination = stock_markets.as_ref().map_or(&self.markets[receiver].id, |ids| &ids[1]).clone();
        if self.local[&destination].producer_cash < value as f64 { return Err(invalid("importer working capital exhausted")); }
        if source == destination { return Err(invalid("trade requires distinct physical stock owners")); }
        // The actual goods invoice belongs to this active consignment until
        // arrival. The seller recognizes only the basis of the dispatched units.
        // Prevalidate both bounded cost books before reservation or payment.
        let mut importer_costs = self.local[&destination].cost_book();
        importer_costs.dispatch_purchase(value as f64)?;
        importer_costs.assets()?;
        let mut seller_costs = self.local[&source].cost_book();
        seller_costs.cash_sale(commodity, self.local[&source].goods[commodity].inventory, units)?;
        seller_costs.assets()?;
        let internal = origin == receiver;
        let buyer = &self.markets[receiver].id;
        let now = hour * MINUTES_PER_HOUR;
        let slots = plan.load_units();
        let fare = plan.fare_centimes();
        let arrival = plan.arrival_minute();
        let route_id = carriage_corridor(&plan).to_owned();
        let id = format!("formal_shipment:{}", self.next_shipment);
        let payer = format!("account:market_receipts:{buyer}");
        let seller = format!("account:market_receipts:{}", self.markets[origin].id);
        ledger.ensure_market_seller(&self.markets[origin].id)?;
        let reservation = transport.reserve_trade(plan)?;
        let goods_id = format!("goods:{id}");
        let fare_id = format!("carriage:{reservation}");
        let legs = [
            PaymentLeg { id: &goods_id, from: &payer, to: &seller, amount: value, kind: "goods", reference: &id },
            PaymentLeg { id: &fare_id, from: &payer, to: TRANSPORT_ACCOUNT, amount: fare, kind: "freight", reference: &id },
        ];
        // The local wholesaler buys the consignment. External goods payments go
        // through the existing domestic clearing account and the seller's receipt ledger.
        if !internal { self.markets.get_mut(receiver).unwrap().gold_reserve_units += value as f64; }
        if let Err(error) = self.markets.get_mut(receiver).unwrap().pay_order(
            ledger, if internal { fare } else { value + fare }, &id, now, |ledger, _| {
                ledger.batch_payment(&id, if internal { &legs[1..] } else { &legs }, now, &BTreeMap::new())
            },
        ) {
            if !internal { self.markets.get_mut(receiver).unwrap().gold_reserve_units -= value as f64; }
            transport.finish(reservation);
            return Err(error);
        }
        let importer = self.local.get_mut(&destination).unwrap();
        importer.producer_cash -= value as f64;
        importer.apply_cost_book(importer_costs)?;
        // The goods invoice has already arrived in the seller's account. Do
        // not leave it available to finance another country's/center's carriage
        // until tomorrow: that stranded 128.3M of real producer claims in the
        // 730-day audit. Redeem only this sale, under its stable shipment ID.
        // This is outside pay_order's atomic callback: it must never make an
        // already successful goods/fare batch look like a rolled-back failure.
        let settled = internal || ledger.redeem_trade_sale(
            &self.markets[origin].id, &source, &id, value, now)?;
        let producer = self.local.get_mut(&source).unwrap();
        if settled {
            producer.producer_cash += value as f64;
            producer.sales += value as f64;
        }
        producer.apply_cost_book(seller_costs)?;
        let good = self.markets.get_mut(origin).unwrap().commodities.get_mut(commodity).unwrap();
        let stock = self.local.get_mut(&source).unwrap().goods.get_mut(commodity).unwrap();
        stock.inventory -= units;
        stock.exports += units;
        good.inventory = (good.inventory - units).max(0.);
        good.exports += units;
        self.shipments.push(Shipment {
            id, origin: origin.to_owned(), destination: receiver.to_owned(), commodity: commodity.to_owned(),
            units, value_centimes: value, dispatch_hour: hour, arrival_hour: (arrival + 59) / 60,
            route_id,
            carriage: Some(TradeCarriage { stock_markets, centers, reservation, from, fare_centimes: fare, arrival_minute: arrival, held: false, mass_slots: Some(slots) }),
        });
        self.next_shipment += 1;
        self.stock_revision += 1;
        Ok(())
    }
}

fn carriage_corridor(plan: &crate::transport::operations::Plan) -> &str {
    let legs = &plan.route().legs;
    &legs.iter().max_by_key(|leg| leg.profile.travel_minutes).expect("nonempty carriage").segment_id
}

impl CommodityState {
    fn quote(self, quantity_milli: i64) -> io::Result<i64> {
        use crate::formal_ledger::MAX_AMOUNT;
        if quantity_milli <= 0 || quantity_milli as f64 / 1000.0 > self.inventory {
            return Err(invalid("市场现货不足或数量无效。"));
        }
        let amount = quantity_milli.checked_mul(self.price_centimes).filter(|total| *total <= MAX_AMOUNT - 999)
            .ok_or_else(|| invalid("purchase amount exceeds formal bounds"))?;
        Ok((amount + 999) / 1000)
    }
}

impl Market {
    pub(crate) fn trade_budget(&self, ledger: &Ledger) -> i64 {
        ledger.market_cash(&self.id).saturating_add(self.gold_reserve_units.floor() as i64).min(MAX_AMOUNT)
    }

    fn pay_order(
        &mut self, ledger: &mut Ledger, amount: i64, reference: &str, now: i64,
        pay: impl FnOnce(&mut Ledger, &str) -> io::Result<()>,
    ) -> io::Result<()> {
        let shortfall = (amount - ledger.market_cash(&self.id)).max(0);
        if shortfall > self.gold_reserve_units.floor() as i64 { return Err(invalid("market cannot fund the purchase")); }
        ledger.pay_with_market_reserve(&self.id, shortfall, reference, now, pay)?;
        self.gold_reserve_units -= shortfall as f64;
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
                inventory: nonnegative(inventory, id)?,
                price_centimes: integer(field(prices, id)?)?,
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
        self.gold_reserve_units = nonnegative(row, "gold_reserve_units")?;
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
            ("trade_balance_centimes", typed_int(self.trade_balance_centimes)),
            ("tariff_revenue_centimes", typed_int(self.tariff_revenue_centimes)),
            ("last_settlement_hour", typed_int(hour)),
        ])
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

impl CommodityState {
    fn surplus(&self) -> f64 {
        (self.inventory - self.demanded * 10.0).max(0.0)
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
    pub(crate) fn opening_demand_value(&self, unit: &str, good: &str, population: u64) -> Option<f64> {
        let item = self.commodities.iter().find(|item| item.commodity_id == good && item.category != "local_service")?;
        Some(item.daily_demand(population, self.countries.get(unit)?.income) * item.base_price_centimes as f64)
    }

    pub(crate) fn load(countries: BTreeMap<String, CountryInputs>) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Goods {
            schema_id: String,
            commodities: Vec<Commodity>,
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
        Ok(Self { countries, commodities: goods.commodities, routes, indexes, processes })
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
mod freight_budget_tests {
    use super::FreightMass;

    #[test]
    fn goods_and_carriage_use_their_actual_separate_cash_pools() {
        let tonne = FreightMass(1_000);
        assert_eq!(tonne.affordable_units(100, 1_000, 10, 1_000., 15), 1.,
            "a solvent wholesaler need not fund its goods a second time from national cash");
        assert!(tonne.affordable_units(100, 1_000, 10, 999., 1_000_000) < 1.,
            "national money cannot cover missing local goods cash");
        assert_eq!(tonne.affordable_units(100, 1_000, 10, 1_000_000., 9), 0.,
            "local goods cash cannot pay an unfunded national freight slot");
        assert_eq!(tonne.affordable_units(100, 1_000, 10, 1_000.9, 15), 1.,
            "the invoice rounds to whole minor units");
    }

    #[test]
    fn split_cash_still_pays_whole_tonne_slots_and_respects_physical_capacity() {
        let light = FreightMass(50);
        assert_eq!(light.affordable_units(1_000, 100, 10, 500., 9), 0.);
        assert_eq!(light.affordable_units(1_000, 100, 10, 500., 10), 5.);
        assert_eq!(light.slots(5.).unwrap(), 1);
        let heavy = FreightMass(3_500);
        let units = heavy.affordable_units(3, 100, 10, 1_000_000., 1_000_000);
        assert!(units < 1.);
        assert_eq!(heavy.slots(units).unwrap(), 3);
        assert_eq!(light.affordable_units(1, 100, 0, 500., 0), 5.);
    }
}

#[cfg(test)]
mod partial_lot_tests {
    use super::{find_trade_lot, trade_goods_value, FreightMass, TradeLotQuote};

    #[test]
    fn queued_middle_lots_do_not_hide_a_profitable_immediate_minimum() {
        let mut checked = Vec::new();
        let (units, paid) = find_trade_lot(8, |q| FreightMass(1000).lower_tonne_boundary(q, 1000), |units| {
            checked.push(units);
            if units >= 8 { return TradeLotQuote::TooLarge; }
            let base = 10 * units as i64;
            // The free minimum leaves now; larger fundable lots must wait for
            // the same leg and pay its published maximum 25% supplement.
            let fare = base + if units == 1 { 0 } else { base / 4 };
            let paid = trade_goods_value(units * 1000, 100).unwrap() + fare;
            if paid >= 111 * units as i64 { return TradeLotQuote::Unprofitable; }
            TradeLotQuote::Ready(paid)
        }).unwrap();
        assert_eq!((units, paid), (1, 110));
        assert_eq!(checked[0], 8);
        assert!(checked.iter().any(|q| (2..8).contains(q)));
        assert!(checked.len() <= 8);
    }

    #[test]
    fn partly_empty_second_tonne_does_not_hide_a_profitable_full_first_tonne() {
        let mass = FreightMass(100);
        let (units, paid) = find_trade_lot(18,
            |q| mass.lower_tonne_boundary(q, 1000), |units| {
                let slots = mass.slots_milli((units * 1000) as i64).unwrap();
                let paid = trade_goods_value(units * 1000, 100).unwrap() + 100 * i64::from(slots);
                if paid >= 111 * units as i64 { return TradeLotQuote::Unprofitable; }
                TradeLotQuote::Ready(paid)
            }).unwrap();
        assert_eq!((units, paid), (10, 1100));
        assert_eq!(mass.lower_tonne_boundary(18, 1000), Some(10));
        assert_eq!(mass.lower_tonne_boundary(18_001, 1), Some(10_000));
        assert_eq!(mass.lower_tonne_boundary(10, 1000), None);
    }

    #[test]
    fn rounded_tonne_cost_does_not_reject_all_larger_profitable_lots() {
        let light = FreightMass(50);
        let mut checked = Vec::new();
        let (units, bill) = find_trade_lot(21, |q| light.lower_tonne_boundary(q, 1000), |units| {
            checked.push(units);
            let tonnes = light.slots_milli((units * 1000) as i64).unwrap();
            // One tonne is physically free, with ten minor units of carriage.
            // Units 1..=10 cannot earn a positive margin; units 11..=20 can.
            if tonnes > 1 { return TradeLotQuote::TooLarge; }
            let invoice = trade_goods_value(units * 1000, 9).unwrap() + 10;
            if invoice >= units as i64 * 10 { return TradeLotQuote::Unprofitable; }
            TradeLotQuote::Ready(invoice)
        }).unwrap();
        assert_eq!((units, bill), (20, 190));
        assert_eq!(checked[0], 21);
        assert!(checked.contains(&10), "a rounded-lot loss must not discard the feasible upper bracket");
        assert!(checked.len() <= 7);
    }
}
