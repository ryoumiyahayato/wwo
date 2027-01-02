//! Physical stocks are owned by catchments. The domestic book is their consolidated report.
use super::*;
#[cfg(test)]
use super::l1_split_ledger::{self as split, Kind};
use rayon::prelude::*;
use std::collections::BTreeSet;
use crate::formal_population::workforce::opening_recipes;
use crate::formal_bootstrap::{market_party::LocalPopulation, EconomicOpening};
use crate::formal_ledger::producer_clearing::PlantInvoice;

mod carryover;
mod alloy;
mod refining;
mod freezing;
mod spares;
mod grid;
mod trucks;
mod opening_orders;
mod metered_power;
mod late_payroll;
mod works_lighting;
const RETAIL_COMMISSION: f64 = 0.02;
mod living;
mod farming;
mod seasonal;
pub(crate) mod shanghai_oil;
pub(crate) mod refinery_output;
mod background_wages;
pub(crate) use background_wages::{IndustryAttendance,IndustryWorker};
use background_wages::{BackgroundWages, Shift as BackgroundShift, Source as WorkSource, Window as WageWindow, WorkKind};

type BackgroundShifts = BTreeMap<WorkSource, BackgroundShift>;
pub(crate) type FactoryPayroll=BTreeMap<String,([i128;5],BTreeMap<String,i128>)>;

fn operating_income(name: &str) -> WorkSource {
    WorkSource { kind: WorkKind::OperatingIncome, operation: name.into() }
}

fn track_shift(shifts: &mut BackgroundShifts, kind: WorkKind, operation: &str,
    hours: f64, payroll: f64, crop_payroll: f64,
) {
    if hours > 0. {
        let row = shifts.entry(WorkSource { kind, operation: operation.into() }).or_default();
        row.hours += hours;
        row.payroll += payroll;
        row.crop_payroll += crop_payroll;
    }
}

fn resource_kind(category: &str) -> WorkKind {
    match category {
        "energy_raw" | "mineral_raw" => WorkKind::Mine,
        _ => WorkKind::Farm,
    }
}

fn reorder_value(funded: f64, shelf: f64, inbound: f64, price: f64) -> f64 {
    (funded - shelf - inbound).max(0.) * price
}

fn reorder_room(cost: f64, cash: i64, sales: f64, prior: f64, wages: f64) -> i64 {
    (cost - cash as f64).min(sales - prior - wages).floor().clamp(0., MAX_AMOUNT as f64) as i64
}

/// Development assumptions for background producers only. The payroll pool
/// comes from completed work. Allocate it independently of the residual sales
/// pool so that a proprietary draw cannot dilute an already earned wage.
/// Class order: manual, smallholder, salaried, proprietor, unclassified.
fn earned_shares(shares: [f64; 5], wages: f64, sales: f64) -> [f64; 5] {
    let mut earned = [0.; 5];
    for (pool, weights) in [
        (wages, [1.30, 0.55, 1.55, 0.35, 1.]),
        (sales, [1.10, 1.45, 0.80, 1.65, 1.]),
    ] {
        let sum = (0..5).map(|i| shares[i] * weights[i]).sum::<f64>();
        if sum > 0. && pool > 0. {
            for i in 0..5 {
                earned[i] += pool * (shares[i] * weights[i] / sum);
            }
        }
    }
    earned
}

/// Accrue a draw only on actual checkout proceeds, never on gross output or
/// outstanding orders. Keep the next payroll and any prior claims intact.
/// The ledger still limits what can be paid by this center's net redemption.
fn accrue_retail_draw(accounts: &mut [ClassAccount; 5], shares: [f64; 5],
    sales: &mut f64, payroll: f64, tax: f64) -> f64 {
    let owed: f64 = accounts.iter().map(|a| a.unpaid_income.unwrap_or_default()).sum();
    // One more shift at the observed payroll, plus the already accrued pay.
    let draw = (*sales - owed - payroll).max(0.).floor();
    if draw == 0. || shares.iter().all(|n| *n == 0.) { return 0.; }
    let withheld = draw * tax;
    let earned = earned_shares(shares, 0., draw - withheld);
    for (a, income) in accounts.iter_mut().zip(earned) {
        *a.unpaid_income.get_or_insert(0.) += income;
    }
    // Only the remainder can be carried as sales into tomorrow's accrual
    // and as producer working capital. The same lot cannot pay twice.
    *sales -= draw;
    withheld
}

// A fixed recipe cannot discard its slowest output. Allow one indivisible
// startup lot, then value excess stock down to zero at twice the target.
pub(crate) fn joint_limit(outputs: impl Iterator<Item = (f64, f64, f64, f64)>, cost: f64) -> f64 {
    let mut room = f64::INFINITY;
    let mut receipts = 0.;
    for (units, price, stock, target) in outputs {
        let ceiling = (2. * target).max(units);
        room = room.min((ceiling - stock).max(0.) / units);
        receipts += units * price * (2. * (1. - stock / ceiling)).clamp(0., 1.);
    }
    if receipts > cost { room } else { 0. }
}

impl CommodityState {
    pub(super) fn receive_local_haul(&mut self,units:f64) {
        // Paid carriage has its own balanced receipts. Blend domestic stock into
        // the shelf rather than carrying an exhausted import's landed quote.
        if units > 0. { self.manufactured_here = false; }
        self.add_local_output(units);
    }
    fn add_local_output(&mut self, units: f64) {
        self.add_output_with_hold(units, 0.);
    }
    fn add_output_with_hold(&mut self, units: f64, held: f64) {
        if units <= 0. { return; }
        // Exhausted imports cannot set the cost of future domestic batches.
        // A temporary batch hold is still part of the costed warehouse.
        if let Some(cost) = self.landed_unit_cost {
            let stock = self.inventory + held;
            self.landed_unit_cost = (stock > QUANTITY_EPSILON).then(||
                (stock * cost + units * self.unit_price()) / (stock + units));
        }
        self.inventory += units;
    }
}

struct BatchHold {
    index: usize,
    limit: f64,
    units: f64,
}

impl BatchHold {
    fn reserve(&mut self, row: &mut CommodityState, added: f64, _id: &str) {
        let gap = self.limit - self.units;
        let take = gap.min(added).min(row.inventory);
        if take <= 0. { return; }
        // The next shift floors its shelf to whole charges. Once covered,
        // retain the booked limit without a second rounding of the gap.
        let total = if take == gap { self.limit } else { self.units + take };
        #[cfg(test)]
        {
            split::rounding(None, _id, row.inventory, -take, 0.);
            split::rounding(None, _id, self.units, take, total - (self.units + take));
        }
        row.inventory -= take;
        self.units = total;
    }
}

enum Checkout<'a> {
    Planned { ledger: &'a Ledger, center: &'a str, minute: i64, spent: &'a mut [i64; 5],
        incoming: Option<&'a BTreeMap<String, f64>>, available: i64 },
    #[cfg(test)]
    Direct { ledger: &'a mut Ledger, center: &'a str, market: &'a str, minute: i64 },
}

/// One market's local settlement, in millionths of a centime. Order payments
/// outside this window convert reserves to ledger cash and are not rebates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WholesaleReserveAudit {
    pub opening: i128,
    pub inflow: i128,
    pub rebate: i128,
    pub working_capital: i128,
    pub closing: i128,
    expected_balance: f64,
}

impl WholesaleReserveAudit {
    pub(crate) fn ticks(balance: f64) -> i128 {
        (balance * PRICE_SCALE as f64).round() as i128
    }

    fn open(balance: f64) -> Self {
        Self {
            opening: Self::ticks(balance),
            expected_balance: balance,
            ..Self::default()
        }
    }

    // Replay the requested amounts independently of the actual reserve. Use
    // differences of rounded running balances to carry sub-tick residues across
    // catchments, rather than rounding every commission or advance in isolation.
    fn post(&mut self, amount: f64) -> i128 {
        let before = Self::ticks(self.expected_balance);
        self.expected_balance += amount;
        Self::ticks(self.expected_balance) - before
    }

    fn close(&mut self, actual: f64) -> bool {
        self.closing = Self::ticks(actual);
        actual.is_finite() && actual >= 0. && self.expected_balance == actual
            && self.opening + self.inflow - self.rebate - self.working_capital == self.closing
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Productivity {
    pub industry_crisis: f64,
    pub health: f64,
    pub tax: f64,
}

#[derive(Clone)]
pub(crate) struct LocalInputs {
    pub resources: resources::ResourceDay,
    pub people: f64,
    pub classes: [f64; 5],
    pub reserved_household_cash: [f64; 5],
    pub hours: f64,
    pub basket: BTreeMap<&'static str, f64>,
    pub technology: Productivity,
}

/// Household lamp-oil basket, measured in catalogue tonnes. Checkout
/// quantities are integer thousandths of a tonne (kg). Public stock includes
/// the V14 Shanghai warehouse, but excludes paid household reserves.
#[derive(Clone, Default, Serialize)]
pub struct LightingOilSettlement {
    pub day: i64,
    pub observed_minute: i64,
    pub residents_in_basket: f64,
    pub base_tonnes: f64,
    pub effective_order_kg: u64,
    pub funded_unfilled_kg: u64,
    /// Includes spending priorities and integer rounding after checkout.
    pub unsupported_by_budget_kg: u64,
    /// Manual, smallholder, salaried, proprietor, unclassified.
    pub bought_kg_by_class: [u64; 5],
    pub paid_centimes_by_class: [u64; 5],
    /// Net cargo receipts already included in the pre-shift stock.
    pub arrivals_through_boundary_tonnes: f64,
    pub pre_shift_stock_tonnes: f64,
    pub produced_tonnes: f64,
    pub stock_at_checkout_close_tonnes: f64,
    /// Gross physical withdrawals since checkout, through observed_minute.
    pub dispatches_after_checkout_tonnes: f64,
    pub observed_stock_tonnes: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub household_oil: Option<Box<HouseholdOil>>,
    #[serde(skip)]
    pub(crate) settled: bool,
}

/// V10 Qing, V21 Indies, V29 Raj and V80 Russian lamp fuel. Five retail wallets, in tonnes.
/// Only the pantry quantity survives a save. Purchases are measured in kg.
#[derive(Clone, Default, Serialize)]
pub struct HouseholdOil {
    pub opening_tonnes: [f64; 5],
    pub lighting_need_tonnes: [f64; 5],
    pub burned_tonnes: [f64; 5],
    pub after_checkout_tonnes: [f64; 5],
    pub observed_tonnes: [f64; 5],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) alternative: Option<crate::formal_household::demand::LampReceipt>,
}

impl HouseholdOil {
    fn kerosene_need(&self, c: usize) -> f64 {
        let substituted = self.alternative.as_ref().map_or(0, |r| r.substituted_kg[c]);
        (self.lighting_need_tonnes[c] - substituted as f64 / 1000.).max(0.)
    }
}

impl LightingOilSettlement {
    pub(crate) fn add_household_oil(&mut self, market: &Self) {
        let Some(local) = &market.household_oil else { return; };
        let total = self.household_oil.get_or_insert_with(Default::default);
        if let Some(line) = &local.alternative {
            total.alternative.get_or_insert_with(Default::default).include(line);
        }
        for c in 0..5 {
            total.opening_tonnes[c] += local.opening_tonnes[c];
            total.lighting_need_tonnes[c] += local.lighting_need_tonnes[c];
            total.burned_tonnes[c] += local.burned_tonnes[c];
            total.after_checkout_tonnes[c] += local.after_checkout_tonnes[c];
            total.observed_tonnes[c] += local.observed_tonnes[c];
        }
    }
}

/// Wholesale terms at dispatch. Invoices and advances are distinct from
/// household checkout receipts.
#[derive(Clone, Default, Serialize)]
pub struct GeneratorDispatch {
    pub account: String,
    pub priced_batches: i64,
    pub quoted_sale_centimes: f64,
    pub quoted_payroll_centimes: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual_payroll_centimes: Option<f64>,
    pub replacement_centimes: f64,
    pub quoted_spot_centimes: f64,
    pub materials: BTreeMap<String, GeneratorMaterial>,
    pub wholesale_invoice_centimes: i64,
    pub netted_material_centimes: i64,
    pub advanced_material_centimes: i64,
    pub advanced_payroll_centimes: i64,
    pub new_receivable_centimes: i64,
}

#[derive(Clone, Default, Serialize)]
pub struct GeneratorMaterial {
    pub shelf_centimes_per_unit: f64,
    pub landed_centimes_per_unit: Option<f64>,
    pub replacement_centimes_per_unit: f64,
    pub quoted_milli: i64,
    pub spot_withdrawn_milli: i64,
    #[serde(skip)]
    pub(crate) direct_milli: i64,
}

/// Two independent delivery circuits in V10. Factory withdrawals are components
/// of industrial_use_mwh. Household payments remain part of the basket debit.
#[derive(Clone, Default, Serialize)]
pub struct PowerCircuits {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) halles: Option<Box<super::paris_lighting::carbon::halles::Reading>>,
    #[serde(skip)]
    pub(crate) carbon_inquiry: Option<Box<super::paris_lighting::carbon::inquiry::Inquiry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) avenue: Option<Box<super::paris_lighting::arcs::ArcService>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) square: Option<Box<super::paris_lighting::arcs::ArcService>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basf_lighting: Option<Box<works_lighting::WorksLighting>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feeders: Option<Box<super::industrial_feeders::FeederReadings>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract: Option<Box<metered_power::MeterContract>>,
    pub generator_dispatch: BTreeMap<String, GeneratorDispatch>,
    pub industrial_forecast_mwh: f64,
    pub industrial_order_mwh: f64,
    pub industrial_unfilled_mwh: f64,
    pub next_industrial_order_mwh: f64,
    pub factory_use_milli_mwh: BTreeMap<String, i64>,
    pub workshop_use_mwh: f64,
    pub residential_supply_milli_mwh: i64,
    /// Whole replacement batches left at the station, ahead of the household meter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement_spill_kwh: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement_entry_peak_w: Option<u64>,
    pub basket_people: f64,
    pub connected_people: f64,
    pub residential_forecast_milli_mwh: u64,
    pub discretionary_centimes_by_class: [u64; 5],
    pub residential_budget_centimes_by_class: [u64; 5],
    pub residential_funded_unfilled_milli_mwh_by_class: [u64; 5],
    pub residential_purchase_milli_mwh_by_class: [u64; 5],
    pub residential_budget_gap_milli_mwh: u64,
    pub checkout_centimes_per_mwh: f64,
}

/// Last live V3 checkout only. A native restore has no itemized payment record.
/// Quantities are MWh except for the explicitly marked milli-MWh readings.
#[derive(Clone, Default, Serialize)]
pub struct LocalPowerSettlement {
    pub day: i64,
    pub residential_connection_limit: u64,
    #[serde(skip)]
    pub(crate) residential_people_by_class: Option<[f64; 5]>,
    pub potential_mwh: f64,
    pub connected_mwh: f64,
    pub generation_milli_mwh: BTreeMap<String, i64>,
    pub industrial_use_mwh: f64,
    pub ordered_milli_mwh: u64,
    pub purchased_milli_mwh: u64,
    pub funded_shortfall_milli_mwh: u64,
    /// Included in each class's combined retail payment. No separate transfer.
    pub paid_centimes_by_class: [u64; 5],
    pub discarded_industrial_mwh: f64,
    pub discarded_residential_mwh: f64,
    pub discarded_mwh: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circuits: Option<Box<PowerCircuits>>,
    #[serde(skip)]
    pub(crate) released: bool,
    #[serde(skip)]
    pub(crate) settled: bool,
}

impl LocalPowerSettlement {
    fn residential_shares(&self) -> Option<[f64; 5]> {
        let covered = self.residential_people_by_class?;
        let total = covered.iter().sum::<f64>();
        Some(covered.map(|people| if total > 0. { people / total } else { 0. }))
    }
}

#[derive(Clone, Default)]
pub(crate) struct WorkshopRuns {
    pub(crate) products: std::collections::BTreeSet<(&'static str, usize)>,
    pub(crate) metals: bool,
    pub(crate) room: Option<Box<MetalRoom>>,
}

#[derive(Clone, Default)]
pub(crate) struct MetalRoom {
    pub(crate) rates: BTreeMap<usize, (f64, f64)>,
    pub(crate) planned: Option<(f64, f64, BTreeMap<usize, f64>)>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocalMarket {
    #[serde(skip)]
    pub(crate) power: Option<Box<LocalPowerSettlement>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_clichy: Option<Box<metered_power::ShiftMeter>>,
    #[serde(skip)]
    pub(crate) lighting_oil: Option<Box<LightingOilSettlement>>,
    #[serde(skip)]
    pub(crate) refinery_output: Option<Box<refinery_output::RefineryOutput>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) shanghai_oil: Option<Box<shanghai_oil::ShanghaiOil>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) susu: Option<Box<susu::Susu>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) aden: Option<Box<aden::Yard>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) assam: Option<Box<super::assam::FieldBook>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) namdang: Option<Box<super::assam::lease::MakumLease>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) balakhany: Option<Box<super::balakhany::Pipe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) grozny_pipe: Option<Box<super::grozny_pipe::Pipe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) campina_pipe: Option<Box<super::grozny_pipe::Pipe>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) yuzovka: Option<Box<super::yuzovka_coal::Charge>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) yuzovka_coke: Option<Box<super::yuzovka_coal::Yard>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) avenue_carbons: Option<Box<super::paris_lighting::carbon::CarbonBook>>,
    #[serde(default)]
    pub(crate) short_legs:short_legs::Book,
    #[serde(default,skip_serializing_if="Option::is_none")]
    frozen:Option<freezing::Parcel>,
    #[serde(skip)] pub(super) named_origin_milli:BTreeMap<String,i64>,
    // Current unfilled counter demand, in kilograms and spendable centimes.
    // Not a reservation, payment or carry-over entitlement.
    #[serde(skip)] pub(crate) meal_bids: Vec<(u64, u64)>,
    /// This shift's producer-held output and direct site-to-factory deliveries.
    /// Gross production is still counted, but neither amount reached the hub shelf.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    off_market_output: BTreeMap<String, f64>,
    #[serde(default)]
    farm: farming::Plan,
    #[serde(default)]
    pub(crate) staffed_jobs: Option<[u64; 4]>,
    // Current shift only. Persist occupied posts, never a second workforce.
    #[serde(skip)]
    pub(crate) paid_workshop_hours: f64,
    #[serde(skip)]
    pub(crate) plant_hours: f64,
    #[serde(default)]
    disappointment: f64,
    // Old WWOB v2 slots inherit the site's opening warehouse on restore.
    #[serde(default)]
    pub warehouse: Option<warehouse::Warehouse>,
    #[serde(default, skip_serializing_if = "history::TradeHistory::is_empty")]
    pub(super) history: history::TradeHistory,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub relief_food: BTreeMap<String,f64>,
    // Pending kilograms are a designation within relief_food, never extra stock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) public_meals: Option<Box<seasonal::PublicMeals>>,
    #[serde(default, skip_serializing_if = "seasonal::ReserveBook::is_empty")]
    pub(crate) seasonal: seasonal::ReserveBook,
    /// Unretired participation bought by this catchment's proprietor wallet.
    /// At risk: only actual subsequent clearing commissions can redeem it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opening_float_share: Option<i64>,
    /// Harvest meals and workshop withdrawals, excluded from public quotes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    internal_use: BTreeMap<String, [f64; 2]>,
    /// Subset of physical exports with no open-market counterparty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) private_exports: BTreeMap<String, f64>,
    // Direct allocations are physical departures without a buyer/invoice.
    // Paid relief and signed firm sales are private but are NOT in this subset.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) allocated_exports: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) cargo_losses: BTreeMap<String, super::detention::CargoLoss>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) civic_upkeep: BTreeMap<String, super::civic_upkeep::CivicUpkeep>,
    #[serde(default, skip_serializing_if = "crate::formal_population::sanitation::CivicHealth::empty")]
    pub(crate) civic_health: crate::formal_population::sanitation::CivicHealth,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) town_works: BTreeMap<crate::administrative::AdminId, super::civic_upkeep::TownWorks>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) farm_fields: BTreeMap<crate::administrative::AdminId, super::ag_modernization::Field>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) housing: Option<super::housing::HousingBook>,
    // Derived once at restoration or the market unit's 28-day review. The
    // existing daily health close reads one total; it never walks all works.
    #[serde(skip)]
    pub(crate) town_service: Option<(i64, [u64; 5])>,
    pub unit: String,
    pub goods: BTreeMap<String, CommodityState>,
    #[serde(default)]
    pub input_orders: BTreeMap<String, f64>,
    // For a partially supplied next-shift workshop order only: shelf already
    // credited when publishing its net deficit. Not cash, cargo, daily
    // turnover, additional orders, or a physical withdrawal.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    upstream_shelf_credit: BTreeMap<String, ShiftShelfReceipt>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub export_bids: BTreeMap<String, f64>,
    // Rebuilt from installed V3 lines and the saved inquiries at shift open.
    #[serde(skip)]
    pub(crate) net_restock: std::collections::BTreeSet<String>,
    // Same-clearing evidence only. A named plant's output is not a workshop run.
    #[serde(skip)]
    pub(crate) workshop_runs: Option<WorkshopRuns>,
    // Destination side of accepted paper export bids, before any dispatch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_forwarded: Option<(i64,f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) upkeep: Option<Box<super::service::upkeep::UpkeepSession>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) repair_parts: Option<Box<super::service::parts::Parts>>,
    // The net collection request is one shift, never a recurring daily sale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rubber_collection_bid: Option<(i64, f64)>,
    /// Actual non-household spot sales outside the market's daily settlement.
    /// The two values are unobserved volume and its trailing daily rate.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    paid_orders: BTreeMap<String, [f64; 2]>,
    /// Paid turnover and unfilled bids backed by the last clearing's wallets.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    funded_household: BTreeMap<String, [f64; 2]>,
    /// Unfulfilled day-zero reservations only; never a completed checkout.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    opening_retail_bids: BTreeMap<String, opening_orders::OpeningRetailBid>,
    /// Only the most recent checkout. Each entry is [actual daily demand, actual use]
    /// by wallet, in catalogue units. None means no attributed receipt in this save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) class_checkout: Option<BTreeMap<String, ClassCheckout>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    household_remainders: BTreeMap<String, [u32; 5]>,
    // Billed fractions only, never an addition to an available wallet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clichy_meter_prepayment: Option<[u32; 5]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) material_turnover: BTreeMap<String, f64>,
    /// Actual local wages paid by comparable production processes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) workshop_hourly_wages: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "BackgroundWages::is_empty")]
    background_wages: BackgroundWages,
    #[serde(skip)]
    background_shifts: BackgroundShifts,
    pub producer_cash: f64,
    pub receipts_due: i64,
    /// One unpaid delivered invoice per funded site, not a cash balance.
    /// A site may not issue another while the first remains outstanding.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) factory_payables: BTreeMap<String, FactoryPayable>,
    pub household_cash: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_accounts: Option<[ClassAccount; 5]>,
    pub residents_served: f64,
    pub worked_hours: f64,
    // Whole shifts left after the settled local payroll, capped at one
    // road crew. A missing observation provides no next-day preference.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(crate) unplaced_shift: Option<(i64,u8)>,
    pub income: f64,
    pub sales: f64,
    pub nutrition: f64,
    pub satisfaction: f64,
    /// Trailing food and basic-needs conditions for fertility. Old slots use
    /// their saved local conditions to seed the missing prehistory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fertility_conditions: Option<[f64; 2]>,
    /// Last month's smoothed coverage of the regional core food ration. Only
    /// delivered/consumed energy, not diet variety, prices or goods on order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    core_meal_coverage: Option<f64>,
    pub famine_deaths: u64,
    pub demographic_remainders: BTreeMap<String, [f64; 3]>,
}

// Independent observations at the point of matching. Do not trust an
// isolated saved credit; a later auction can legitimately move the shelf or
// increase the open book without changing what this shift already netted.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "[f64; 4]", into = "[f64; 4]")]
struct ShiftShelfReceipt { planned: f64, shelf: f64, published_open: f64, credit: f64 }

impl From<ShiftShelfReceipt> for [f64; 4] {
    fn from(r: ShiftShelfReceipt) -> Self { [r.planned, r.shelf, r.published_open, r.credit] }
}
impl TryFrom<[f64; 4]> for ShiftShelfReceipt {
    type Error = &'static str;
    fn try_from([planned, shelf, published_open, credit]: [f64; 4]) -> Result<Self, Self::Error> {
        let close = |a:f64,b:f64| (a-b).abs() <= 16.*f64::EPSILON*a.abs().max(b.abs()).max(1.);
        if ![planned,shelf,published_open,credit].into_iter().all(|q| q.is_finite() && q > 0.)
            || shelf >= planned || published_open >= planned
            || (planned - shelf > published_open && !close(planned - shelf, published_open))
            || !close(credit,(planned-published_open).min(shelf)) {
            return Err("invalid partial workshop shelf receipt");
        }
        Ok(Self {planned,shelf,published_open,credit})
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FactoryPayable {
    pub(super) account: String,
    pub(super) minute: i64,
    pub(super) remaining: i64,
    /// Part of remaining already delivered before the most recent shift.
    #[serde(default)]
    pub(super) prior: i64,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClassCheckout {
    #[serde(default)]
    pub(crate) amounts: [[f64; 2]; 5],
    // The outstanding part of this shelf's last checkout, never a second order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lamp_pending_kg: Option<(i64, [u64; 5])>,
    // Last completed food checkout only. None means this older receipt did
    // not retain source detail, not that its households ate nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) food_sources: Option<FoodSources>,
    /// Public rations carry a market receipt, but not a recipient wallet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) public_rations: bool,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FoodSources {
    // A reserve purchase is NOT a meal. Only checkout.bought and actual
    // pantry draws are included, never reserve orders or warehouse balances.
    pub(crate) paid_milli: [u64; 5],
    pub(crate) pantry: [f64; 5],
    pub(crate) own_harvest: f64,
    pub(crate) public_issue: f64,
}

impl ClassCheckout {
    fn valid_lamp_ticket(&self, day: i64, pending: f64) -> bool {
        match self.lamp_pending_kg {
            None => pending == 0.,
            Some((date, kg)) => date == day && day > 0 && pending > 0.
                && kg.into_iter().try_fold(0u64, u64::checked_add)
                    .is_some_and(|sum| sum as f64 / 1000. == pending),
        }
    }

    fn valid_food_sources(&self, consumed: f64) -> bool {
        let Some(s) = &self.food_sources else { return true; };
        let tolerance = 16. * f64::EPSILON * consumed.max(1.);
        if !s.own_harvest.is_finite() || s.own_harvest < 0.
            || !s.public_issue.is_finite() || s.public_issue < 0.
            || (s.public_issue > 0.) != self.public_rations { return false; }
        let mut total = s.public_issue;
        for c in 0..5 {
            let qty = s.paid_milli[c] as f64 / 1000. + s.pantry[c]
                + if c == SMALLHOLDER { s.own_harvest } else { 0. };
            if !s.pantry[c].is_finite() || s.pantry[c] < 0.
                || (qty - self.amounts[c][1]).abs() > tolerance { return false; }
            total += qty;
        }
        (total - consumed).abs() <= tolerance
    }
}

/// Class order follows the population module: manual, smallholder, salaried, proprietor, unclassified.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClassAccount {
    #[serde(default)]
    pub(crate) living: living::Living,
    pub cash: f64,
    pub income: f64,
    pub spending: f64,
    /// Net earnings already charged to the till but not yet paid from
    /// redeemed sales. Earlier slots used the last income as their claim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unpaid_income: Option<f64>,
    /// Already in cash, credited after checkout. Count it as income exactly
    /// once, at the next visit, without adding it to the balance again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_income: Option<i64>,
    /// Transient receipt attribution during this atomic daily close. The actual
    /// balance and the next checkout's income already live in existing fields.
    #[serde(skip)]
    mirrored_after_retail: i64,
    /// Last quoted survival basket, centimes. Older native saves omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basic_cost_centimes: Option<u64>,
}

impl ClassAccount {
    fn lamp_need(&self, class: usize, base: f64, tier: crate::formal_household::demand::Tier) -> f64 {
        use crate::formal_household::demand::{parameters, BP};
        base * self.living.scale(tier, parameters().profiles[class].preference_bp) as f64 / BP as f64
    }
}

// Only the current burn competes for the ordinary basket. Pantry refills wait.
fn split_lamp_need(base: f64, scale: u64, held: f64, missing: f64) -> (f64, f64) {
    let net = (base * scale as f64 / crate::formal_household::demand::BP as f64 - held).max(0.);
    let today = net.min(missing);
    (today, net - today)
}

impl LocalMarket {
    pub(crate) fn settled_household_earnings(&self,now:i64)->Option<(i128,i128)>{
        self.background_wages.settled_household_earnings(now)
    }
    // Retail only. This must not change the named markets' freight rights.
    // Opening cash is posted to all five accounts, even for an empty class.
    pub(crate) fn retail_lamp_register(&self) -> bool {
        self.warehouse.is_some() && self.goods.contains_key("kerosene") && self.class_accounts.as_ref()
            .is_some_and(|accounts| accounts.iter().all(|a| a.unpaid_income.is_some()))
    }

    pub(crate) fn settled_retail_lamps(&self) -> bool {
        self.retail_lamp_register() && self.class_accounts.as_ref()
            .is_some_and(|accounts| accounts.iter().all(|a| a.basic_cost_centimes.is_some()))
            && self.class_checkout.is_some()
    }

    fn split_lamp_market(&self, catalog: &MarketInputs) -> bool {
        matches!(self.unit.as_str(), "qing_empire" | "cshapes_gw_850" | "cshapes_gw_750"
            | "russian_empire" | "united_states_1900")
            || catalog.industry_german_lighting && self.unit == "german_empire"
            || self.import_lamp_market(catalog)
    }

    fn import_lamp_market(&self, catalog: &MarketInputs) -> bool {
        catalog.industry_lamp_imports
            && matches!(self.unit.as_str(), "british_isles_1900" | "country_fra" | "empire_of_japan")
            || catalog.industry_romanian_lighting && self.unit == "kingdom_of_romania"
    }

    pub(crate) fn lamp_ticket(&self, day: i64) -> Option<[u64; 5]> {
        // The caller checks the applicable market and opening revision.
        if day <= 0 { return None; }
        let receipt = self.class_checkout.as_ref()?.get("kerosene")?;
        if !receipt.valid_lamp_ticket(day, self.funded_household_orders("kerosene")[1]) { return None; }
        Some(receipt.lamp_pending_kg.map_or([0; 5], |(_, kg)| kg))
    }

    pub(super) fn joint_lamp_window(&self, catalog: &MarketInputs, day: i64, days: f64) -> Option<f64> {
        if !self.split_lamp_market(catalog) { return None; }
        let bids = self.lamp_ticket(day)?;
        let receipt = self.class_checkout.as_ref()?.get("kerosene")?;
        let held = self.seasonal.pantry.get("kerosene").copied().unwrap_or_default();
        Some(Self::lamp_window(&receipt.amounts, held, bids, days, false))
    }

    // A funded but unfilled bid overlaps only its own wallet's next burns.
    pub(crate) fn lamp_window(classes: &[[f64; 2]; 5], held: [f64; 5], pending: [u64; 5],
        days: f64, protect: bool) -> f64 {
        let index = if protect { 0 } else { 1 };
        (0..5).map(|c| (days * classes[c][index] - held[c]).max(pending[c] as f64 / 1000.)).sum()
    }

    pub(crate) fn factory_payroll_since(&self, since: i64, starts: &BTreeMap<String,i64>) -> FactoryPayroll {
        use works_lighting::{SITE, WATCH};
        // A site-only insurance review includes its own paid work order.
        // An explicit breakdown keeps the two disjoint rows.
        let Some(&start) = starts.get(SITE).filter(|_| !starts.contains_key(WATCH)) else {
            return self.background_wages.factory_payroll_since(since, starts);
        };
        let mut included = starts.clone();
        included.insert(WATCH.into(), start);
        let mut payroll = self.background_wages.factory_payroll_since(since, &included);
        if let Some((extra, workers)) = payroll.remove(WATCH) {
            let (totals, people) = payroll.entry(SITE.into()).or_default();
            for (total, paid) in totals.iter_mut().zip(extra) { *total += paid; }
            for (person, paid) in workers { *people.entry(person).or_default() += paid; }
        }
        payroll
    }
    pub(crate) fn paid_class_work_since(&self, since: i64) -> [i128; 5] {
        self.background_wages.paid_class_work_since(since)
    }

    pub(crate) fn active_town_service(&self, day: i64) -> [u64; 5] {
        self.town_service.filter(|(d, _)| (0..28).contains(&(day-d)))
            .map_or([0;5], |(_, published)| published)
    }

    pub(crate) fn register_town_service(&mut self, day: i64, offered: [u64; 4]) {
        let prev = self.town_service.filter(|(d,_)| *d == day).map_or([0;5], |(_, sums)| sums);
        let offered = [offered[0], offered[1], offered[2], offered[3], (offered[0]/14).min(offered[1])];
        self.town_service = Some((day, std::array::from_fn(|i| prev[i] + offered[i])));
    }

    pub(super) fn note_owner_wages(&mut self, ledger: &Ledger, center: &str, minute: i64,
        account: &str, site: &str, wages: i64) -> io::Result<()> {
        self.background_wages.accept_private_payment(ledger, center, minute, account, site, wages)
    }

    pub(crate) fn advance_fertility_conditions(&mut self) {
        // Unlike the ten-day signals used by relief and famine, fertility
        // responds to sustained household conditions over about four months.
        const DAYS: f64 = 120.;
        let observed = [self.nutrition, self.satisfaction];
        let means = self.fertility_conditions.get_or_insert(observed);
        for (mean, today) in means.iter_mut().zip(observed) {
            *mean += (today - *mean) / DAYS;
        }
    }

    pub(crate) fn monthly_famine_excess(&self) -> f64 {
        // The household basket already separates a minimum starch ration
        // from additional foods. Only a sustained, severe shortfall of that
        // minimum starts excess deaths; public crisis declarations are not
        // another physical exposure. Retain the scenario's starvation limit.
        const SEVERE: f64 = 2. / 3.;
        let coverage = self.core_meal_coverage.unwrap_or(1.);
        0.035 * ((SEVERE - coverage).max(0.) / SEVERE).powi(2)
    }

    pub(crate) fn fertility_food_factor(&self) -> f64 {
        let [food, basics] = self.fertility_conditions.unwrap_or([self.nutrition, self.satisfaction]);
        // This bounds only the nutrition-related suppression. Without
        // reproductive exposure the scenario still records zero births.
        (food * basics.sqrt()).clamp(0.35, 1.)
    }

    pub(crate) fn paid_industrial_shift(&self, minute: i64, sites: &std::collections::BTreeSet<String>,
        minerals: &std::collections::BTreeSet<String>) -> Option<i64> {
        if sites.contains(works_lighting::SITE) && !sites.contains(works_lighting::WATCH) {
            let mut included = sites.clone();
            included.insert(works_lighting::WATCH.into());
            return self.background_wages.paid_industrial_shift(minute, &included, minerals);
        }
        self.background_wages.paid_industrial_shift(minute, sites, minerals)
    }

    pub(crate) fn paid_sector_work(&self, minute: i64) -> [(Option<i64>, u64); 2] {
        self.background_wages.paid_sector_work(minute)
    }

    pub(crate) fn industry_wage_sample(&self, minute: i64) -> (i128, f64) {
        self.background_wages.sector_sample(minute)[1]
    }

    /// Seven-day (cleared centimes, hours worked) totals for school-term wage
    /// calculations, in agricultural then industrial order.
    pub(crate) fn sector_wage_samples(&self, minute: i64) -> [(i128, f64); 2] {
        self.background_wages.sector_sample(minute)
    }

    #[cfg(test)]
    pub(crate) fn fixture_occupational_wages(&mut self, minute: i64) -> io::Result<()> {
        use background_wages::{Source, Window, WorkKind};
        self.background_wages.accrue(minute, Source {
            kind: WorkKind::Farm, operation: "fixture-farm".into(),
        }, 56_000., [0., 56_000., 0., 0., 0.])?;
        self.background_wages.accrue(minute, Source {
            kind: WorkKind::Workshop, operation: "fixture-workshop".into(),
        }, 56_000., [112_000., 0., 0., 0., 0.])?;
        self.background_wages.settle(minute, Window::Producer, [112_000, 56_000, 0, 0, 0])
    }

    pub(crate) fn post_public_instruction(&mut self, amount: i64) -> io::Result<()> {
        self.mirror_after_retail(2, amount)
    }

    pub(crate) fn named_source(&mut self, district:crate::administrative::AdminId,good:&str,milli:i64) {
        if self.short_legs.started() && milli>0 {
            self.short_legs.add(district,good,milli as f64/1000.);
            *self.named_origin_milli.entry(good.to_owned()).or_default()+=milli;
        }
    }
    #[cfg(test)]
    pub(crate) fn opening_volume(&self, i: usize) -> f64 {
        self.history.pending_volume(i)
    }

    pub(super) fn record_paid_order(&mut self, good: &str, quantity: f64) {
        self.paid_orders.entry(good.to_owned()).or_default()[0] += quantity;
    }

    fn visible_paid_rate(orders: &BTreeMap<String, [f64; 2]>, good: &str) -> f64 {
        let rate = orders.get(good).map_or(0., |order| order[1]);
        // Keep a fractional observation out of hiring, reserves and orders.
        if good == "machinery" && rate < 0.001 { 0. } else { rate }
    }

    pub(crate) fn paid_order_rate(&self, good: &str) -> f64 {
        Self::visible_paid_rate(&self.paid_orders, good)
    }

    pub(crate) fn funded_household_orders(&self, good: &str) -> [f64; 2] {
        self.funded_household.get(good).copied().unwrap_or_default()
    }

    fn kitchen_purchase_milli(&self, id: &str, paid: f64, indies: bool, raj: bool) -> u64 {
        let sold = (paid * 1000.).round() as u64;
        if id != "vegetable_oil" || !(self.unit == "qing_empire"
            || indies && self.unit == "cshapes_gw_850"
            || raj && self.unit == "cshapes_gw_750") { return sold; }
        // Only the food receipt can identify a meal after a reload. An
        // attributed checkout with no kitchen line can be a lamp-only sale.
        let Some(receipts) = &self.class_checkout else { return sold; };
        let Some(row) = receipts.get(id) else { return 0; };
        row.food_sources.as_ref().map_or(sold, |s| s.paid_milli.iter().sum::<u64>().min(sold))
    }
    fn net_hub_output(&self, good: &str, gross: f64) -> f64 {
        let [meals, workshop] = self.internal_use.get(good).copied().unwrap_or_default();
        (gross - meals - workshop - self.seasonal.retained.get(good).copied().unwrap_or_default()
            - self.off_market_output.get(good).copied().unwrap_or_default()).max(0.)
    }
    pub(crate) fn public_flows(&self, good: &str) -> (f64, f64) {
        let row = &self.goods[good];
        let [meals, workshop] = self.internal_use.get(good).copied().unwrap_or_default();
        let inputs = self.input_orders.get(good).copied().unwrap_or_default();
        let demand = (row.demanded - meals).max(0.) + (inputs - workshop).max(0.)
            + self.paid_order_rate(good);
        (demand, self.net_hub_output(good, row.produced))
    }
    pub(crate) fn settled_factory_material_milli(&self, good: &str) -> i64 {
        let all = self.material_turnover.get(good).copied().unwrap_or_default();
        let workshop = self.internal_use.get(good).map_or(0., |q| q[1]);
        ((all - workshop) * 1000.).round() as i64
    }
    #[cfg(test)]
    pub(crate) fn set_test_factory_order(&mut self, good: &str, quantity: f64) {
        let available = self.producer_cash / self.goods[good].unit_price();
        self.export_bids.insert(good.into(), quantity.min(available));
    }
    // An inquiry to a named line must not also start an anonymous workshop.
    pub(super) fn workshop_exports(&self, good: &str) -> f64 {
        if self.net_restock.contains(good) { 0. }
        else { self.export_bids.get(good).copied().unwrap_or_default() }
    }

    pub(super) fn funded_export_turnover(&self, good: &str) -> f64 {
        (self.goods[good].exports - self.allocated_exports.get(good).copied().unwrap_or_default()).max(0.)
    }

    pub(super) fn shift_shelf_credit(&self, good: &str) -> f64 {
        self.upstream_shelf_credit.get(good).map_or(0., |receipt| receipt.credit)
    }

    pub(crate) fn funded_daily_orders(&self, good: &str) -> f64 {
        let [filled, pending] = self.funded_household_orders(good);
        let planned = self.input_orders.get(good).copied().unwrap_or_default();
        let withdrawn = self.material_turnover.get(good).copied().unwrap_or_default();
        filled + pending + planned.max(withdrawn) + self.paid_order_rate(good)
    }
    pub(super) fn roll_paid_orders(&mut self) {
        self.roll_paid_orders_with_machine_carry(false);
    }

    pub(super) fn roll_paid_orders_with_machine_carry(&mut self, carry: bool) {
        // Use the existing weekly wholesale horizon. A one-off purchase
        // supports replacement of the lot without becoming a permanent order.
        self.paid_orders.retain(|good, order| {
            // Consecutive small sales may reach a full milli-unit per day.
            // Absent another payment, retain only the usual visible rate.
            let observed = carry && good == "machinery" && order[0] > 0.;
            order[1] = (order[1] * 6. + order[0]) / 7.;
            order[0] = 0.;
            order[1] >= 0.001 || observed
        });
    }

    pub(crate) fn move_unpaid_claims(&mut self, minute: i64, from: usize, to: usize,
        moved: u64, population: u64) -> io::Result<()> {
        self.background_wages.move_claims(minute, from, to, moved, population)
    }

    pub(crate) fn initialize_household_accounts(&mut self, shares: [f64; 5]) {
        self.class_accounts.get_or_insert_with(|| {
            shares.map(|share| ClassAccount { cash: share * self.household_cash, ..ClassAccount::default() })
        });
    }

    pub(crate) fn open_household_cash(&mut self, ledger: &mut Ledger, center: &str, pop: &LocalInputs) -> io::Result<()> {
        self.post_opening_cash(ledger, center, self.opening_cash(pop)?)
    }

    pub(crate) fn opening_cash(&self, pop: &LocalInputs) -> io::Result<[i64; 5]> {
        use crate::formal_household::demand::{tier, Tier};
        // Scenario assumption in ClassAccount order. Give unidentified households
        // the same one-week buffer as manual workers. Round once per endowment.

        let daily = pop.basket.iter()
            .filter(|(id, _)| tier(id) == Some(Tier::Survival))
            .map(|(&id, &quantity)| quantity * self.goods[id].unit_price())
            .sum::<f64>();
        let mut cash = [0; 5];
        for (c, share) in pop.classes.into_iter().enumerate() {
            let amount = (daily * share * f64::from(OPENING_CASH_DAYS[c])).ceil();
            if !(0. ..=MAX_AMOUNT as f64).contains(&amount) {
                return Err(invalid("invalid opening household basket value"));
            }
            cash[c] = amount as i64;
        }
        Ok(cash)
    }

    pub(crate) fn post_opening_cash(&mut self, ledger: &mut Ledger, center: &str, cash: [i64;5]) -> io::Result<()> {
        ledger.open_household_accounts(center, cash)?;
        // Mirror posted balances for reports and migration, with no accrued income.
        self.class_accounts = Some(cash.map(|amount| ClassAccount {
            cash: amount as f64, unpaid_income: Some(0.), ..Default::default()
        }));
        self.household_cash = cash.iter().sum::<i64>() as f64;
        Ok(())
    }
}

// Product, district resource, daily output per tonne of site capacity,
// workshop hours per tonne. These are operating assumptions, not endowments.
const WORKSHOPS: &[(&str, &str, f64, f64)] = &[
    // Coal and logs already have household orders. Scale only the
    // mine/forest crew, with no speculative minimum for these two.
    ("coal", "coal", 0., 12.),
    ("timber", "timber", 0., 16.),
    ("iron_ore", "iron_ore", 0.65, 8.),
    ("limestone", "limestone", 0.60, 5.),
    ("nitrates", "nitrates", 0.65, 16.),
    ("phosphate_guano", "phosphate_guano", 0.08, 24.),
    ("sulfur", "sulfur", 0.08, 48.),
    ("natural_rubber", "natural_rubber", 0.0018, 2400.),
    ("lumber", "timber", 0.10, 10.),
    ("cement", "limestone", 0.35, 16.),
    ("coke", "coal", 0.08, 6.),
    ("pig_iron", "iron_ore", 0.35, 12.),
    ("steel", "iron_ore", 0.25, 18.),
];

// Fixed 1900 workshop labor assumptions, hours per tonne at unit productivity.
// Distinct from current commodity prices and only valid with the commodity's own resource slot.
pub(super) const PRIMARY_SHIFT_HOURS: &[(&str, f64)] = &[
    ("rice", 315.),
    ("pulses", 338.),
    ("salt", 128.),
    ("coffee", 2147.),
    ("tea", 2567.),
    ("cocoa", 2287.),
    ("tobacco", 1773.),
    ("oilseeds", 420.),
    ("wool", 1680.),
    ("raw_silk", 6067.),
    ("jute", 607.),
    ("natural_rubber", 3617.),
    ("phosphate_guano", 490.),
    ("nitrates", 840.),
    ("sulfur", 583.),
    ("limestone", 89.),
];

const SUGAR_REFINERY: &str = "sugar_refinery";
pub(super) const SUGAR_CROP_TONNES: f64 = 10.;
const SUGAR_COAL_TONNES: f64 = 0.5;
const SUGAR_BATCH_HOURS: f64 = 160.;

#[derive(Clone)]
pub(super) struct Process {
    recipe: Option<&'static str>,
    inputs: Vec<(usize, f64)>,
    outputs: Vec<(usize, f64)>,
    hours: f64,
}

impl Process {
    // Dairy and slaughter draw on the same daily pasture and district labor.
    // One herd lot supports either the catalogue milk yield or the meat line.
    fn resource(&self, catalog: &MarketInputs) -> (usize, f64) {
        if self.recipe == Some("farm_livestock") {
            (catalog.indexes["livestock"], 1.)
        } else {
            self.outputs[0]
        }
    }

    // These shifts send their entire output to the hub. Livestock and hides
    // use the same ordinary collection leg. Milk shares their pasture limit.
    fn collection_product<'a>(&self, goods: &'a [Commodity], resources: &resources::ResourceDay) -> Option<&'a str> {
        if !self.inputs.is_empty() || !resources.short_legs_active()
            || self.outputs.iter().any(|&(i, _)| goods[i].unit_mass_kg == 0) {
            return None;
        }
        match self.outputs.as_slice() {
            [(i, _)] => {
                let id = goods[*i].commodity_id.as_str();
                matches!(id, "milk" | "fish" | "timber" | "coal" | "iron_ore"
                    | "wool" | "tea" | "coffee" | "oilseeds" | "raw_cotton" | "tobacco").then_some(id)
            }
            [(a, _), (b, _)] if self.recipe == Some("farm_livestock") => {
                match (goods[*a].commodity_id.as_str(), goods[*b].commodity_id.as_str()) {
                    ("livestock", "hides") | ("hides", "livestock") => Some("livestock"),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn primary_hours(&self, index: usize) -> Option<f64> {
        let [(product, units)] = self.outputs.as_slice() else { return None };
        (self.inputs.is_empty() && *product == index).then(|| self.hours / units)
    }
}

/// Restrict local shifts and quotes by opening revision. Registered plants
/// keep their own recipes, equipment and payroll.
impl MarketInputs {
    pub(crate) fn with_registered_equipment_only(mut self, revision: EconomicOpening) -> Self {
        // Selecting a restriction for production AFTER opening must not
        // silently replace the existing stock estimate with a larger seed
        // minimum. Freeze the same pre-restriction graph for opening stock
        // estimation, never for an order, shift or real supplier quote.
        if self.opening_stock_processes.is_none() {
            self.opening_stock_processes = Some(self.processes.clone());
        }
        self.equipment_opening = Some(revision);
        // Filter after the full graph is linked: removing an output before then
        // could synthesize a fallback "primary" source or reject lawful users of
        // imported machinery. Importing, operating and making it are distinct.
        let mut processes = std::mem::take(&mut self.processes);
        processes.retain(|p| p.recipe.is_none_or(|id| self.anonymous_quote_permitted(id)));
        self.processes = processes;
        self
    }

    fn opening_stock_processes(&self) -> &[Process] {
        self.opening_stock_processes.as_deref().unwrap_or(&self.processes)
    }

    // A prior save can carry a wage observed before process-equipment
    // enforcement. Keep that observation without admitting a new shift.
    fn historical_workshop_recipe(&self, recipe: &str) -> bool {
        self.equipment_opening.is_none() || !(registered_equipment_recipe(recipe)
            // A registered still already runs through its own plant invoice.
            // No district has a second, independently equipped anonymous line.
            || self.industry_registered_stills && recipe == "oil_refinery"
            || self.separate_power_circuits && recipe == "thermal_power")
    }

    pub(super) fn anonymous_quote_permitted(&self, recipe: &str) -> bool {
        self.historical_workshop_recipe(recipe)
            && !self.equipment_opening.is_some_and(|revision| revision.requires_process_equipment(recipe))
    }
}

fn registered_equipment_recipe(recipe: &str) -> bool {
    matches!(recipe, "machine_works" | "railway_works")
}

#[cfg(test)]
mod registered_equipment_tests {
    use super::*;

    #[test]
    fn equipment_gate_preserves_goods_and_users_across_openings() {
        let original = MarketInputs::load(BTreeMap::new()).unwrap();
        let goods = original.indexes.clone();
        let before: Vec<_> = original.processes.iter().map(|p| p.recipe).collect();
        for id in ["machine_works", "railway_works"] {
            assert!(original.anonymous_quote_permitted(id));
            assert!(before.contains(&Some(id)));
        }
        let named: Vec<_> = opening_recipes().iter().map(|r| r.recipe_id.as_str()).collect();
        let candidate = original.with_registered_equipment_only(EconomicOpening::EquipmentWorks1900V2);
        let after: Vec<_> = candidate.processes.iter().map(|p| p.recipe).collect();
        assert_eq!(before.len(), after.len() + 2);
        assert_eq!(after, before.into_iter().filter(|r| !r.is_some_and(registered_equipment_recipe)).collect::<Vec<_>>());
        assert_eq!(goods, candidate.indexes);
        for (id, good) in [("machine_works", "machinery"), ("railway_works", "railway_equipment")] {
            assert!(named.contains(&id));
            assert!(!candidate.anonymous_quote_permitted(id));
            let index = candidate.indexes[good];
            assert!(!candidate.processes.iter().any(|p| p.outputs.iter().any(|&(j, _)| j == index)));
            // At least one retained process may still take the real equipment.
            assert!(candidate.processes.iter().any(|p| p.inputs.iter().any(|&(j, _)| j == index)));
        }
        for id in ["oil_refinery", "chemical_works", "blast_furnace", "steelworks", "coke_works", "sawmill", "oil_press"] {
            assert!(candidate.anonymous_quote_permitted(id));
            assert!(after.contains(&Some(id)), "unrelated background method {id} was lost");
        }
        for revision in [EconomicOpening::JointIndustryPowerEquipment1900V161,
            EconomicOpening::JointIndustryProcessEquipment1900V162, EconomicOpening::JointIndustryRetailLamps1900V164] {
            let mut catalog = MarketInputs::load(BTreeMap::new()).unwrap();
            catalog.industry_registered_stills = revision.industry_registered_stills();
            catalog.separate_power_circuits = revision.donbas_rail();
            let catalog = catalog.with_registered_equipment_only(revision);
            let legacy = revision == EconomicOpening::JointIndustryPowerEquipment1900V161;
            assert_eq!(goods, catalog.indexes);
            for (id, good) in [("blast_furnace", "pig_iron"), ("steelworks", "steel"),
                ("chemical_works", "industrial_chemicals"), ("coke_works", "coke")] {
                assert!(named.contains(&id) && catalog.historical_workshop_recipe(id));
                assert_eq!(catalog.anonymous_quote_permitted(id), legacy);
                let i = catalog.indexes[good];
                assert_eq!(catalog.processes.iter().any(|p| p.outputs.iter().any(|&(j, _)| j == i)), legacy);
                assert!(catalog.direct_primary_posting(i).is_none());
            }
            for id in ["oil_refinery", "thermal_power", "machine_works", "railway_works"] {
                assert!(!catalog.anonymous_quote_permitted(id));
            }
            for id in ["sawmill", "oil_press", "soap_works"] {
                assert!(catalog.processes.iter().any(|p| p.recipe == Some(id)));
            }
        }
    }

    #[test]
    fn equipment_gate_preserves_opening_stock_estimate_and_prepaid_subscriptions() {
        // This is a component opening-estimation fixture, not historical
        // evidence. The no-reservation node must not acquire the national
        // generic minimum merely because a workshop line loses permission.
        const COUNTRY: &str = "german_empire";
        let mut results = Vec::new();
        for gate in [false, true] {
            let country = super::super::CountryInputs {
                income: 2200, confidence: 10_000, agriculture: 100, industry: 100,
                minerals: [70; 5],
            };
            let catalog = MarketInputs::load(BTreeMap::from([(COUNTRY.to_owned(), country)])).unwrap();
            let catalog = if gate {
                // A repeated selection must not overwrite the full historical graph.
                let revision = EconomicOpening::JointIndustryRetailLamps1900V164;
                catalog.with_registered_equipment_only(revision).with_registered_equipment_only(revision)
            } else { catalog };
            assert_eq!(gate, !catalog.anonymous_quote_permitted("machine_works"));
            assert_eq!(gate, !catalog.anonymous_quote_permitted("railway_works"));
            if gate {
                assert!(catalog.processes.iter().all(|p| !p.recipe.is_some_and(registered_equipment_recipe)));
                assert_eq!(catalog.opening_stock_processes().len(), catalog.processes.len() + 6);
            }
            let mut economy = MacroEconomy::initialize(std::sync::Arc::new(catalog),
                &BTreeMap::from([(COUNTRY.to_owned(), 2000)]));
            economy.open_local([("unsubscribed", COUNTRY, 1000), ("subscribed", COUNTRY, 1000)].into_iter());
            let goods = ["machinery", "natural_rubber", "railway_equipment"];
            let seed = goods.map(|g| economy.local["unsubscribed"].goods[g].inventory);
            assert_eq!(seed, [20.;3]);
            let pop = LocalInputs {
                resources: resources::ResourceDay::new(0, &Default::default(), 0, 1., &BTreeMap::new(), |_| true),
                people: 1000., classes: [1.,0.,0.,0.,0.],
                reserved_household_cash: [0.;5], hours: 0., basket: BTreeMap::new(),
                technology: Default::default(),
            };
            let local = BTreeMap::from([("unsubscribed".to_owned(), pop.clone()), ("subscribed".to_owned(), pop)]);
            // This map represents the pre-existing formal subscription protection
            // accepted by open_workshop_stocks, not a fabricated new purchase.
            let subscriptions = BTreeMap::from([("subscribed".to_owned(),
                goods.map(str::to_owned).into_iter().collect::<BTreeSet<_>>())]);
            economy.open_workshop_stocks(&local, &subscriptions);
            for (i,g) in goods.into_iter().enumerate() {
                let a = economy.local["unsubscribed"].goods[g];
                let b = economy.local["subscribed"].goods[g];
                assert!(a.inventory.is_finite() && a.inventory > 0. && a.inventory < seed[i], "{g}: {a:?}");
                assert_eq!(b.inventory, seed[i], "already protected {g} stock was recalibrated");
                assert_eq!(economy.markets[COUNTRY].commodities[g].inventory, a.inventory + b.inventory);
                assert_eq!(a.produced + b.produced + a.imports + b.imports, 0.);
            }
            // Whole catalogue check: pruning one route does not modify any
            // historical valuation, including co-products or upstream inputs.
            results.push(economy.local.iter().map(|(center, node)|
                (center.clone(), node.goods.clone())).collect::<BTreeMap<_,_>>());
        }
        assert_eq!(results[0], results[1]);
    }
}

#[cfg(test)]
impl MarketInputs {
    pub(super) fn direct_primary_posting(&self, index: usize) -> Option<Kind> {
        // The same first eligible catalog entry as MarketInputs::primary_labor.
        self.processes.iter().find(|p| p.primary_hours(index).is_some())
            .map(|p| if p.recipe.is_some() { Kind::Primary } else { Kind::Fallback })
    }
}

pub(super) fn processes(
    goods: &[Commodity],
    index: &BTreeMap<String, usize>,
) -> io::Result<Vec<Process>> {
    let mut recipes = Vec::new();
    let mut covered = vec![false; goods.len()];
    for r in opening_recipes() {
        let rows =
            |items: &[crate::formal_population::workforce::RecipeOutput]| -> io::Result<Vec<_>> {
                items
                    .iter()
                    .map(|row| {
                        Ok((
                            *index
                                .get(&row.commodity_id)
                                .ok_or_else(|| invalid("unknown production commodity"))?,
                            row.units,
                        ))
                    })
                    .collect()
            };
        let mut outputs = rows(&r.outputs)?;
        for &(i, _) in &outputs {
            covered[i] = true;
        }
        if r.recipe_id == "farm_livestock" {
            let milk = outputs.iter().position(|&(i, _)| goods[i].commodity_id == "milk")
                .ok_or_else(|| invalid("missing dairy yield"))?;
            recipes.push(Process {
                recipe: Some(r.recipe_id.as_str()),
                inputs: vec![],
                outputs: vec![outputs.remove(milk)],
                hours: r.workers_per_batch as f64 * 8.,
            });
        }
        recipes.push(Process {
            recipe: Some(r.recipe_id.as_str()),
            inputs: rows(&r.inputs)?,
            outputs,
            // Keep the named line's catalogue crew separate from a neighbourhood
            // bakehouse's paid oven hours for this physical batch.
            hours: if r.recipe_id == "bakery" {
                r.outputs.iter().filter(|q| q.commodity_id == "bread")
                    .map(|q| q.units * 64.).sum()
            } else { r.workers_per_batch as f64 * 8. },
        });
    }
    // Cane/beet is harvested for this shift only and never enters the market
    // catalogue or a persistent stock bucket. Coal is a real warehouse input.
    let sugar = *index.get("sugar").ok_or_else(|| invalid("missing sugar commodity"))?;
    let coal = *index.get("coal").ok_or_else(|| invalid("missing sugar refinery fuel"))?;
    if covered[sugar] {
        return Err(invalid("sugar must use the crop-gated refinery"));
    }
    covered[sugar] = true;
    recipes.push(Process {
        recipe: Some(SUGAR_REFINERY),
        inputs: vec![(coal, SUGAR_COAL_TONNES)],
        outputs: vec![(sugar, 1.)],
        hours: SUGAR_BATCH_HOURS,
    });

    let mut ordered = Vec::new();
    let mut available = vec![false; goods.len()];
    for (i, g) in goods.iter().enumerate().filter(|(i, _)| !covered[*i]) {
        let hours = PRIMARY_SHIFT_HOURS.iter().find_map(|&(id, hours)| (id == g.commodity_id).then_some(hours))
            .ok_or_else(|| invalid(format!("commodity {} has no production route", g.commodity_id)))?;
        ordered.push(Process {
            recipe: None,
            inputs: vec![],
            outputs: vec![(i, 1.)],
            hours,
        });
        available[i] = true;
    }
    while !recipes.is_empty() {
        let i = recipes
            .iter()
            .position(|r| r.inputs.iter().all(|&(i, _)| available[i]))
            .ok_or_else(|| invalid("cyclic production recipe"))?;
        let recipe = recipes.remove(i);
        for &(i, _) in &recipe.outputs {
            available[i] = true;
        }
        ordered.push(recipe);
    }
    // An established background pit/forest is the same physical workplace
    // on January 1 and on later days, including a supplier hired by a mill.
    // Do not apply the named factory's entire payroll to a fractional lot.
    for process in &mut ordered {
        let [(i, units)] = process.outputs.as_slice() else { continue };
        let id = goods[*i].commodity_id.as_str();
        if let Some(w) = WORKSHOPS.iter().find(|w| w.0 == id) {
            process.hours = units * w.3;
        } else if let Some(hours) = match (process.recipe, id) {
            (Some("farm_wheat"), "wheat") => Some(40.),
            (Some("farm_maize"), "maize") => Some(58.),
            (Some("farm_potatoes"), "potatoes") => Some(28.),
            (Some("farm_livestock"), "milk") => Some(84.),
            _ => None,
        } {
            process.hours = units * hours;
        }
    }
    Ok(ordered)
}

impl MacroEconomy {
    // Only a real machine-works extension with money left after the shift.
    // Do not pool unrelated factories' prices, volumes or cash positions.
    pub(crate) fn rubber_buyer(&self, center: &str, price: f64, incoming: f64, paid: f64, ledger: &Ledger)
        -> Option<(&str, f64)> {
        self.rubber_buyer_window(center, price, incoming, paid, ledger).map(|(a, q, _)| (a, q))
    }

    pub(crate) fn rubber_buyer_window(&self, center: &str, price: f64, incoming: f64, paid: f64, ledger: &Ledger)
        -> Option<(&str, f64, f64)> {
        let bids = self.industrial_bids.get(center)?.get("natural_rubber")?;
        let shelf = self.local[center].bulk_inventory("natural_rubber");
        bids.iter().filter_map(|bid| {
            let c = bid.cover.as_ref()?;
            if !c.fallback || bid.landed_limit != price
                || bid.units_per_day * c.days.min(7.) <= shelf + incoming { return None; }
            let cash = c.cash.min(ledger.operating_cash(&c.account, &c.firm)).saturating_sub(c.prior);
            // Callers subtract all incoming stock from this cumulative limit.
            // Cash only has to cover the next purchase, not the paid cargo.
            let prepaid = if self.inputs.industry_rubber_transit { paid.min(incoming).max(0.) } else { 0. };
            let volume = (bid.units_per_day * c.days - shelf).min(prepaid + cash as f64 / price);
            (volume >= 0.001).then_some((c.account.as_str(), volume, c.days))
        }).max_by(|a,b| a.1.total_cmp(&b.1))
    }

    pub(crate) fn pending_rubber(&self, center: &str, input: &LocalInputs) -> f64 {
        let legs = &self.local[center].short_legs;
        if self.inputs.industry_rubber_haul {
            legs.pending_replenishment(&self.inputs, &input.resources)[self.inputs.indexes["natural_rubber"]]
        } else { legs.off_shelf("natural_rubber") }
    }

    pub(crate) fn rubber_shift(&self, center: &str, input: &LocalInputs, room: f64)
        -> (f64, i64, i64) {
        let seller = &self.local[center];
        let i = self.inputs.indexes["natural_rubber"];
        let rate = WORKSHOPS.iter().find(|w| w.0 == "natural_rubber").unwrap().3
            / self.inputs.countries[&seller.unit].production_factor(&self.inputs.commodities[i]);
        let dock = seller.warehouse.as_ref().map_or(0., |w| w.transfer_tonnes());
        input.resources.rubber_collection(i, rate, room.min(input.hours / rate).min(dock),
            self.inputs.industry_rubber_haul, None)
    }

    /// Called once per market after the last household/relief delivery and
    /// before distributing its rates across census pools. Do not add wallet
    /// or pantry totals to row.consumed: they are already in that receipt.
    pub(crate) fn settle_household_conditions(&mut self, inputs: &BTreeMap<String, LocalInputs>) {
        let foods: Vec<_> = self.inputs.commodities.iter().filter_map(|g| {
            let id = g.commodity_id.as_str();
            let kcal = energy(id) * f64::from(g.unit_mass_kg);
            let core = matches!(id, "bread" | "flour" | "rice" | "rye" | "maize" | "potatoes" | "wheat");
            (kcal > 0.).then_some((id, kcal, core))
        }).collect();
        for (center, node) in &mut self.local {
            node.advance_fertility_conditions();
            let basket = &inputs[center].basket;
            let mut core_need = 0.;
            let mut eaten = 0.;
            for &(id, kcal, core) in &foods {
                if core {
                    // Before any price, wallet or substitution changes.
                    core_need += basket.get(id).copied().unwrap_or(0.) * kcal;
                }
                // All physically consumed energy-bearing substitutes, including
                // beans and oil, count even if not requested in the core ration.
                eaten += node.goods[id].consumed * kcal;
            }
            if core_need > 0. {
                let observed = (eaten / core_need).clamp(0., 1.);
                // No missing historical meal receipt is evidence of starvation.
                let mean = node.core_meal_coverage.get_or_insert(1.);
                *mean += (observed - *mean) / 30.;
            } else {
                node.core_meal_coverage = None;
            }
        }
    }

    pub(crate) fn household_flows(&self, center: &str) -> Option<(
        crate::formal_population::Subsistence, crate::formal_population::CashConsumption,
    )> {
        use crate::formal_population::{CashConsumption, Subsistence};
        let node = self.local.get(center)?;
        let accounts = node.class_accounts.as_ref()?;
        let mut cash = CashConsumption {
            spent_centimes: accounts.iter().map(|a| a.spending as u64).sum(),
            food_grams: 0,
        };
        let mut subsistence = Subsistence::default();
        for good in &self.inputs.commodities {
            if !matches!(good.category.as_str(), "agricultural_food" | "processed_food") {
                continue;
            }
            let id = &good.commodity_id;
            let [paid, _] = node.funded_household_orders(id);
            // One milli-unit weighs unit_mass_kg grams. Consumed also includes relief.
            cash.food_grams += node.kitchen_purchase_milli(id, paid,
                self.inputs.industry_indies_lighting, self.inputs.industry_raj_lighting)
                * u64::from(good.unit_mass_kg);
            if good.category != "agricultural_food" || !staple(id) { continue; }
            let row = node.goods.get(id)?;
            let kg = f64::from(good.unit_mass_kg);
            subsistence.produced_kg += row.produced * kg;
            subsistence.available_to_retain_kg += node.internal_use.get(id).map_or(0., |q| q[0]) * kg;
        }
        Some((subsistence, cash))
    }

    pub(crate) fn household_demand_scales(&self, unit: Option<&str>) -> Option<[[u64;2];5]> {
        use crate::formal_household::demand::{self,Tier};
        let mut totals = [[0u64;3];5];
        let mut premiums = [[0u128; 2]; 5];
        let mut observed = false;
        for node in self.local.values().filter(|n| unit.is_none_or(|u| n.unit == u)) {
            let Some(accounts) = node.class_accounts else {continue};
            for (c,a) in accounts.iter().enumerate() {
                let Some(basic) = a.basic_cost_centimes else {continue};
                observed = true;
                for (p,t) in premiums[c].iter_mut().zip([Tier::Ordinary,Tier::Affluent]) {
                    *p += u128::from(basic) * u128::from(a.living.scale(t,demand::BP));
                }
                for (sum,value) in totals[c].iter_mut().zip([
                    // Reconstruct cash immediately before this day's purchases.
                    (a.cash + a.spending - a.closing_income.unwrap_or(0) as f64)
                        .floor().clamp(0.,MAX_AMOUNT as f64) as u64,
                    a.income.floor().clamp(0.,MAX_AMOUNT as f64) as u64, basic]) {
                    *sum = sum.saturating_add(value);
                }
            }
        }
        observed.then(|| std::array::from_fn(|c| {
            let [cash,income,basic] = totals[c];
            std::array::from_fn(|i| {
                let tier = [Tier::Ordinary,Tier::Affluent][i];
                let scale = demand::scale_bp(&demand::parameters().profiles[c],tier,cash,income,basic,100,100);
                demand::mul_div(scale, (premiums[c][i] / u128::from(basic.max(1))) as u64, demand::BP)
            })
        }))
    }

    pub(crate) fn local_good(&self, center: &str, good: &str) -> Option<&CommodityState> {
        self.local.get(center)?.goods.get(good)
    }

    pub(crate) fn open_local<'a>(&mut self, nodes: impl Iterator<Item = (&'a str, &'a str, u64)>) {
        let nodes: Vec<_> = nodes.collect();
        let mut totals = BTreeMap::new();
        for &(_, unit, n) in &nodes {
            *totals.entry(unit).or_insert(0u64) += n;
        }
        for (id, unit, n) in nodes {
            let market = &self.markets[unit];
            let share = if totals[unit] != 0 {
                n as f64 / totals[unit] as f64
            } else {
                f64::from(id == market.id)
            };
            let goods: BTreeMap<_, _> = market
                .commodities
                .iter()
                .map(|(good, row)| {
                    let mut row = *row;
                    for value in [
                        &mut row.inventory,
                        &mut row.produced,
                        &mut row.demanded,
                        &mut row.consumed,
                        &mut row.unmet,
                        &mut row.imports,
                        &mut row.exports,
                    ] {
                        *value *= share;
                    }
                    (good.clone(), row)
                })
                .collect();
            // One opening working-capital endowment, valued at a week of household purchases.
            let till = self
                .inputs
                .commodities
                .iter()
                .map(|g| {
                    g.daily_demand(n, self.inputs.countries[unit].income)
                        * g.base_price_centimes as f64
                })
                .sum::<f64>()
                * 7.;
            self.local.insert(
                id.into(),
                LocalMarket {
                    power: None, last_clichy: None, lighting_oil: None, refinery_output: None, farm: Default::default(), staffed_jobs: None, disappointment: 0.,
                    frozen:None, short_legs:Default::default(), named_origin_milli:Default::default(), off_market_output:Default::default(), meal_bids:Vec::new(),
                    paid_workshop_hours: 0., plant_hours: 0.,
                    warehouse: Some({
                        let mut store = warehouse::Warehouse::open(n, self.inputs.countries[unit].industry);
                        if self.inputs.industry_assam && id == super::assam::CENTER
                            || self.inputs.industry_amazon && super::AMAZON_MARKETS.iter().any(|row| row.2 == id) {
                            // Reassign only the population-linked share of the existing depot.
                            store.capacity_slots -= warehouse::Warehouse::open(0, self.inputs.countries[unit].industry).capacity_slots;
                        }
                        store
                    }),
                    internal_use: BTreeMap::new(),
                    private_exports: BTreeMap::new(), allocated_exports: BTreeMap::new(),
                    cargo_losses: BTreeMap::new(),
                    civic_upkeep: BTreeMap::new(),
            civic_health: Default::default(), town_works: Default::default(), housing: None, farm_fields: Default::default(), town_service: None,
                    history: history::TradeHistory::new(&self.inputs),
                    relief_food: BTreeMap::new(), public_meals: None,
                    seasonal: Default::default(), opening_float_share: None, shanghai_oil: None,
                    susu: (self.inputs.industry_service && id == susu::CENTER).then(Box::default),
                    aden: (self.inputs.industry_aden_coal && id == aden::CENTER).then(Box::default),
                    assam: (self.inputs.industry_assam && id == super::assam::CENTER).then(Box::default),
                    namdang: (self.inputs.industry_namdang && id == super::assam::CENTER).then(Box::default),
                    balakhany: None,
                    grozny_pipe: None,
                    campina_pipe: None,
                    yuzovka: None,
                    yuzovka_coke: None,
                    avenue_carbons: None,
                    unit: unit.into(),
                    goods,
                    input_orders: BTreeMap::new(), upstream_shelf_credit: BTreeMap::new(),
                    export_bids: BTreeMap::new(), net_restock: Default::default(), workshop_runs: None,
                    paper_forwarded: None,
                    upkeep: None,
                    repair_parts: None,
                    rubber_collection_bid: None,
                    paid_orders: BTreeMap::new(),
                    funded_household: BTreeMap::new(), opening_retail_bids: BTreeMap::new(), class_checkout: None,
                    household_remainders: BTreeMap::new(),
                    clichy_meter_prepayment: (self.inputs.industry_supply && id == "market:center:place:paris")
                        .then_some([0; 5]),
                    material_turnover: BTreeMap::new(),
                    workshop_hourly_wages: BTreeMap::new(),
                    background_wages: Default::default(), background_shifts: Default::default(),
                    producer_cash: till * 6. / 7.,
                    receipts_due: 0, factory_payables: Default::default(),
                    household_cash: till / 7.,
                    class_accounts: None,
                    residents_served: n as f64,
                    income: 0.,
                    worked_hours: 0., unplaced_shift: None,
                    sales: 0.,
                    nutrition: 1.,
                    satisfaction: 1.,
                    fertility_conditions: Some([1.; 2]),
                    core_meal_coverage: None,
                    famine_deaths: 0,
                    demographic_remainders: BTreeMap::new(),
                },
            );
        }
        self.rebuild_producer_receipts();
    }

    /// Capital is allocated after the neutral WWOB opening has been fixed.
    /// No issue, reserve conversion, customer deposit or expected income is
    /// spendable here. All legs debit the same legally participating wallet.
    pub(crate) fn allocate_opening_savings(&mut self, mut plans: BTreeMap<String, Vec<(String, i64)>>,
        ledger: &mut Ledger) -> io::Result<()> {
        let catalog = &self.inputs;
        for (center, node) in &mut self.local {
            let participants = plans.remove(center).unwrap_or_default();
            let demand = catalog.commodities.iter().filter(|g| g.category != "local_service")
                .map(|g| g.daily_demand(node.residents_served as u64, catalog.countries[&node.unit].income)
                    * node.goods[&g.commodity_id].unit_price()).sum::<f64>().floor().clamp(0., MAX_AMOUNT as f64) as i64;
            let wallet = ledger.household_wallets(center, 0)?[3];
            // The proprietor opening wallet covers fourteen days of staple
            // meals. Preserve seven days, in addition to any existing hold.
            let free = (wallet.available - wallet.cash.div_euclid(2) - wallet.cash.rem_euclid(2)).max(0);
            let desired = participants.iter().map(|(_, n)| i128::from(*n)).sum::<i128>();
            // The working target is seven days of priced turnover in centimes,
            // not the old statistical count of gold units. An unfunded gap
            // remains a gap: never manufacture additional convertible specie.
            let float = free.min(demand.saturating_mul(7)).min(free / 2);
            let capital = i128::from(free - float).min(desired);
            if float == 0 && capital == 0 { continue; }
            let payer = ledger.opening_proprietor_account(center)?;
            if float > 0 {
                let market = &self.markets[&node.unit].id;
                ledger.ensure_market_seller(market)?;
                ledger.transfer(&format!("opening-float-share:{center}"), &payer,
                    &Ledger::market_account_id(market), float, 0, "equity_issue", center)?;
                node.opening_float_share = Some(float);
            }
            let mut cumulative = 0_i128;
            let mut posted = 0;
            for (account, need) in participants {
                cumulative += i128::from(need);
                let through = if desired == 0 { 0 } else { (capital * cumulative / desired) as i64 };
                let amount = through - posted;
                if amount > 0 {
                    ledger.transfer(&format!("opening-plant-working:{account}"), &payer, &account,
                        amount, 0, "equity_issue", center)?;
                }
                posted = through;
            }
            let balances = node.class_accounts.as_mut().ok_or_else(|| invalid("missing opening class register"))?;
            balances[3].cash = (wallet.cash - float - posted) as f64;
            node.household_cash = balances.iter().map(|a| a.cash).sum();
        }
        Ok(())
    }

    /// Size uncommitted opening stocks in catalogue units, once, before
    /// checkout. A generic minimum per polity has no consistent physical
    /// meaning for tonnes, hundreds of items and millions of items.
    pub(crate) fn open_workshop_stocks(&mut self, local: &BTreeMap<String, LocalInputs>,
        subscriptions: &BTreeMap<String, BTreeSet<String>>) {
        use crate::formal_household::demand::{tier, Tier};
        let catalog = &self.inputs;
        // This is a historical opening inventory *estimate*. It creates no
        // production, signed purchase or supplier quote. Keep the same
        // estimates across future operating-permission changes.
        let stock_graph = catalog.opening_stock_processes();
        // A missing local outlet means zero demand for a linked input.
        // Preserve the separate endowments of goods outside this chain.
        let mut linked: Vec<_> = catalog.commodities.iter().map(|g|
            tier(&g.commodity_id).is_some() || g.category == "local_service").collect();
        for process in stock_graph.iter().rev() {
            if process.outputs.iter().any(|&(i, _)| linked[i]) {
                for &(i, _) in &process.inputs { linked[i] = true; }
            }
        }
        let main_products: BTreeSet<_> = stock_graph.iter().map(|p| p.outputs[0].0).collect();
        for (center, node) in &mut self.local {
            let pop = &local[center];
            if pop.people == 0. { continue; }
            let country = &catalog.countries[&node.unit];
            // Regional needs already converted annual quantities, package
            // sizes and kilograms. Trace primary outputs backwards in the
            // same topological order as the workshop production planner.
            let mut daily: Vec<_> = catalog.commodities.iter().map(|g| {
                // No dispatch history exists on day zero. Estimate business
                // services from the catalogue until the first paid shift.
                pop.basket.get(g.commodity_id.as_str()).copied().unwrap_or_else(|| {
                    if g.category == "local_service" {
                        g.daily_demand(pop.people as u64, country.income)
                    } else { 0. }
                })
            }).collect();
            // An opening throughput estimate is not a booked purchase. A joint batch
            // supplies every co-product, so a subsequent supplier covers only the residual.
            let mut supplied = vec![0.; daily.len()];
            for process in stock_graph.iter().rev().filter(|p| !p.inputs.is_empty()) {
                let primary = process.outputs[0].0;
                let batches = process.outputs.iter().filter(|&&(i, _)| i == primary || !main_products.contains(&i))
                    .map(|&(i, q)| (daily[i] - supplied[i]).max(0.) / q).fold(0., f64::max);
                for &(i, q) in &process.outputs { supplied[i] += batches * q; }
                for &(input, quantity) in &process.inputs { daily[input] += batches * quantity; }
            }
            for ((good, rate), linked) in catalog.commodities.iter().zip(daily).zip(&linked) {
                let id = &good.commodity_id;
                // Keep the original subsistence endowment and the stock
                // against which a registered mill already bought its kit.
                if good.target_stock_days <= 0. || tier(id) == Some(Tier::Survival)
                    || subscriptions.get(center).is_some_and(|goods| goods.contains(id))
                    || !linked { continue; }
                let days = (8. + 22. * country.production_factor(good)).min(good.target_stock_days);
                let stock = node.goods.get_mut(id).unwrap();
                stock.inventory = rate * days;
                let quote = DistrictCommodity { id, unit: &good.unit_name_zh, base_price_centimes: good.base_price_centimes,
                    basket_weight: good.base_daily_units_per_million, demand_per_resident: good.base_daily_units_per_million / 1_000_000.,
                    target_stock_days: good.target_stock_days };
                stock.price_centimes = quote.price(pop.basket.get(id.as_str()).copied().unwrap_or_default(), 0., stock.inventory).0;
                if catalog.industry_supply && id == "kerosene" && center == "market:center:place:shanghai"
                    && node.unit == "qing_empire" {
                    node.shanghai_oil = shanghai_oil::ShanghaiOil::split(&mut stock.inventory, rate);
                }
            }
        }
        // Rebuild domestic totals from their physical warehouses once.
        for market in self.markets.values_mut() {
            for row in market.commodities.values_mut() { row.inventory = 0.; }
        }
        for node in self.local.values() {
            let market = self.markets.get_mut(&node.unit).unwrap();
            for (id, row) in &node.goods { market.commodities.get_mut(id).unwrap().inventory += row.inventory; }
        }
        self.stock_revision += 1;
    }

    // Price and restore passes have no ResourceDay. Only the registered
    // oil opening has a well warehouse, and the address set is immutable.
    pub(super) fn named_oil_center(&self, center: &str) -> bool {
        if self.inputs.industry_assam && center == super::assam::CENTER { return true; }
        const FIELD: &str = "market:center:hub:cshapes_gw_750:yenangyaung";
        if center == "market:center:hub:cshapes_gw_850:pangkalan_brandan" {
            return self.local.contains_key(center);
        }
        matches!(center, FIELD | "market:center:place:rangoon") && self.local.contains_key(FIELD)
    }

    pub(crate) fn restore_local(&mut self, mut local: BTreeMap<String, LocalMarket>, migration: CatalogMigration,
        ledger: &Ledger, minute: i64,
    ) -> io::Result<()> {
        // Seed only catchments belonging to the explicit catalogue additions.
        // Existing stocks and working capital must come entirely from the slot.
        for (id, node) in self.local.iter().filter(|(_, node)| migration.added_units().contains(&node.unit.as_str())) {
            if local.insert(id.clone(), node.clone()).is_some() {
                return Err(invalid("legacy slot already contains an added market catchment"));
            }
        }
        if self.local.keys().ne(local.keys()) {
            return Err(invalid("saved market catchments differ"));
        }
        self.validate_opening_retail_state_in(&local, ledger, minute)?;
        let opening_retail_phase = self.opening_retail_phase(minute);
        let mut stocks = BTreeMap::<(&str, &str), f64>::new();
        let mut factory_workers=BTreeSet::new();
        for (id, node) in &mut local {
            if node.grozny_pipe.as_ref().is_some_and(|pipe| !self.inputs.industry_grozny_pipe
                || node.unit != "russian_empire" || id == super::balakhany::CENTER
                || !pipe.valid(super::grozny_pipe::GROZNY, id, minute, ledger, self.minerals.get(982, "crude_petroleum"),
                    &self.markets[&node.unit].id)) {
                return Err(invalid("invalid Grozny field custody"));
            }
            if node.campina_pipe.as_ref().is_some_and(|pipe| !self.inputs.industry_campina_pipe
                || node.unit != "kingdom_of_romania"
                || !pipe.valid(super::grozny_pipe::CAMPINA, id, minute, ledger, self.minerals.get(7282, "crude_petroleum"),
                    &self.markets[&node.unit].id)) {
                return Err(invalid("invalid Campina field custody"));
            }
            if node.balakhany.as_ref().is_some_and(|book| !self.inputs.industry_balakhany
                || id != super::balakhany::CENTER || node.unit != "russian_empire"
                || !book.valid(minute,ledger,self.minerals.get(super::balakhany::FIELD,"crude_petroleum"),
                    self.inputs.industry_field_supply, self.inputs.industry_balakhany_watches)) {
                return Err(invalid("invalid Balakhany pipeline custody"));
            }
            if node.namdang.is_some() != (self.inputs.industry_namdang && id == super::assam::CENTER)
                || node.namdang.as_ref().is_some_and(|book| node.unit != "cshapes_gw_750"
                    || !book.valid(minute / crate::formal_clock::MINUTES_PER_DAY, node.short_legs.off_shelf("coal"))) {
                return Err(invalid("invalid Namdang working account"));
            }
            if node.assam.is_some() != (self.inputs.industry_assam && id == super::assam::CENTER)
                || node.assam.as_ref().is_some_and(|book| node.unit != "cshapes_gw_750"
                    || !book.valid(minute, ledger, self.inputs.industry_assam_rail, self.minerals.get(4429, "crude_petroleum")
                        .map_or(0, |deposit| deposit.extracted_milli()))) {
                return Err(invalid("invalid Digboi oil custody"));
            }
            if node.aden.is_some() != (self.inputs.industry_aden_coal && id == aden::CENTER)
                || node.aden.as_ref().is_some_and(|yard| node.unit != aden::UNIT || !yard.valid()) {
                return Err(invalid("invalid Aden coal custody"));
            }
            // V17 registers an empty terminal only. A route and real freight
            // contracts must exist before a later opening can move inventory.
            if node.susu.is_some() != (self.inputs.industry_service && id == susu::CENTER)
                || node.susu.as_ref().is_some_and(|port| node.unit != "cshapes_gw_850"
                    || !port.valid(self.inputs.industry_susu, minute, susu::SHIFT_KG, &self.markets["cshapes_gw_850"].id, ledger)) {
                return Err(invalid("invalid Pangkalan Susu stock or pipe receipt"));
            }
            let metered = self.inputs.industry_supply && id == "market:center:place:paris";
            if node.last_clichy.is_some() && (!self.inputs.industry_clichy_dispatch || !metered
                || node.unit != "country_fra" || self.markets.get(&node.unit).is_none_or(|market|
                    !node.valid_clichy_shift(self.last_settlement_hour() / 24, ledger, &market.id,
                        self.inputs.industry_clichy_lighting, self.inputs.industry_batignolles,
                        self.inputs.industry_clichy_entry))) {
                return Err(invalid("invalid Clichy shift receipt"));
            }
            if node.clichy_meter_prepayment.is_some() != metered
                || node.clichy_meter_prepayment.is_some_and(|amounts| amounts.into_iter()
                    .any(|n| n >= crate::formal_household::demand::METER_TICKS_PER_CENTIME
                        || (self.last_settlement_hour() < 24 && n != 0))) {
                return Err(invalid("invalid Clichy residential meter prepayment"));
            }
            node.background_wages.restore(ledger, id, minute)?;
            node.background_wages.index_workers(&mut factory_workers)?;
            let as_of = minute / MINUTES_PER_DAY;
            if node.unplaced_shift.is_some_and(|(d,h)|d<0 || d>as_of || h==0 || h>64 || h%8!=0){
                return Err(invalid("invalid local residual work hours"));
            }
            for (district, field) in &node.farm_fields {
                if !crate::administrative::registered_district_ids()?.contains(district) || !field.valid(as_of) {
                    return Err(invalid("invalid agricultural improvement"));
                }
            }
            if node.housing.is_none() {
                // Legacy slots carry no property census; initialize from the original
                // opening footprint, not from today's potentially migrated population.
                node.housing = self.local[id].housing.clone();
            }
            if let Some(h) = &mut node.housing {
                let ids = crate::administrative::registered_district_ids()?;
                if h.districts.iter().any(|(d,s)| !ids.contains(d) || !s.valid(as_of)) {
                    return Err(invalid("invalid district housing stock"));
                }
                h.crowded_residents = h.districts.values().map(|s|s.crowded_residents()).fold(0_u64,u64::saturating_add);
            }
            let mut restored = None;
            for work in node.town_works.values() {
                if self.inputs.industry_service && work.served[3] >
                    u32::from(work.blocks[3]) * super::paris_lighting::LAMPS_PER_BLOCK {
                    return Err(invalid("municipal lamp service exceeds installed lights"));
                }
                if !work.valid(as_of) { return Err(invalid("invalid municipal work")); }
                if let Some(stamp) = work.service_day.filter(|d| (0..28).contains(&(as_of-d))) {
                    let (day, totals) = restored.get_or_insert((stamp, [0_u64;5]));
                    if *day != stamp { return Err(invalid("inconsistent municipal billing period")); }
                    let services = work.deliveries(as_of);
                    for (v, qty) in totals.iter_mut().zip(services) { *v += qty; }
                    totals[4]+=(services[0]/14).min(services[1]);
                }
            }
            node.town_service = restored;
            let expected = &self.local[id];
            if node.factory_payables.len() > 4096 || node.factory_payables.iter().any(|(site,bill)|
                !site.starts_with("site:") || !ledger.operating_payee(&bill.account) ||
                !(1..=MAX_AMOUNT).contains(&bill.remaining) || !(0..=bill.remaining).contains(&bill.prior)
                || !(0..=minute).contains(&bill.minute)) {
                return Err(invalid("invalid delivered factory invoice"));
            }
            if let Some(store) = &node.warehouse {
                store.validate(&node.goods)?;
            } else {
                node.warehouse = expected.warehouse.clone();
            }
            if node.town_works.keys().any(|district|
                !crate::administrative::registered_district_ids().is_ok_and(|ids| ids.contains(district)))
                || !node.civic_health.valid(self.last_settlement_hour() / 24) || node.civic_upkeep.iter().any(|(owner, review)| owner.is_empty()
                || !review.valid(self.last_settlement_hour() / 24))
                || node.staffed_jobs.is_some_and(|jobs| jobs.iter().any(|&n| n > crate::formal_population::MAX_POPULATION))
                || !node.short_legs.valid(&self.inputs)
                || !node.short_legs.valid_receipts(&self.inputs,ledger,&self.markets[&expected.unit].id,id,minute)
                || !node.farm.valid() || !(0.0..=1.).contains(&node.disappointment)
                || node.opening_float_share.is_some_and(|p| !(1..=MAX_AMOUNT).contains(&p))
                || !node.seasonal.valid(&node.relief_food)
                || node.relief_food.iter().any(|(g,q)| energy(g)==0. || !q.is_finite() || !(0. ..=MAX_AMOUNT as f64/1000.).contains(q))
                || node.class_accounts.is_some_and(|accounts| {
                accounts.iter().any(|a| {
                    !a.living.valid() || a.basic_cost_centimes.is_some_and(|q| q > MAX_AMOUNT as u64)
                        || a.unpaid_income.is_some_and(|q| !q.is_finite() || q < 0.)
                        || a.closing_income.is_some_and(|q| !(1..=MAX_AMOUNT).contains(&q))
                        || [a.cash, a.income, a.spending]
                        .iter()
                        .any(|q| !q.is_finite() || *q < 0.)
                }) || (accounts.iter().map(|a| a.cash).sum::<f64>() - node.household_cash).abs()
                    > node.household_cash.max(1.) * 1e-9
            }) || !(0..=MAX_AMOUNT).contains(&node.receipts_due)
                || node
                    .demographic_remainders
                    .values()
                    .flatten()
                    .any(|x| !(0. ..1.).contains(x))
                || node
                    .input_orders
                    .iter()
                    .chain(&node.export_bids)
                    .chain(&node.material_turnover)
                    .chain(&node.off_market_output)
                    .any(|(good, q)| !node.goods.contains_key(good) || !q.is_finite() || *q < 0.)
                || node.upstream_shelf_credit.iter().any(|(good, r)|
                    !node.input_orders.get(good).is_some_and(|gross| {
                        let live = *gross - node.material_turnover.get(good).copied().unwrap_or_default();
                        live + 16.*f64::EPSILON*gross.abs().max(1.) >= r.published_open
                    }))
                || node.paper_forwarded.is_some_and(|(day,q)|day!=self.last_settlement_hour()/24
                    || !node.goods.contains_key("paper") || !q.is_finite() || q<=0.)
                || node.rubber_collection_bid.is_some_and(|(day, q)| !self.inputs.industry_susu
                    || day <= 0 || day != self.last_settlement_hour()/24 || !q.is_finite()
                    || q < self.inputs.rubber_draw_minimum()
                    || !node.goods.contains_key("natural_rubber") || node.export_bids.contains_key("natural_rubber")
                    || q > self.center_terms("natural_rubber").map_or(0., |terms| terms.2))
                || node.paid_orders.iter().chain(&node.funded_household).chain(&node.internal_use).any(|(good, q)| {
                    !node.goods.contains_key(good) || q.iter().any(|n| !n.is_finite() || *n < 0.)
                })
                || node.cargo_losses.iter().any(|(id, loss)| !node.goods.contains_key(id)
                    || !loss.units.is_finite() || loss.units < 0. || loss.centimes < 0)
                || node.allocated_exports.iter().any(|(id, q)| !q.is_finite() || *q <= 0.
                    || !node.private_exports.get(id).is_some_and(|all| q <= all))
                || node.private_exports.iter().any(|(id, q)| {
                    !q.is_finite() || *q < 0. || !node.goods.get(id).is_some_and(|row| *q <= row.exports)
                })
                || !opening_retail_phase && self.inputs.industry_lamp_room && (node.split_lamp_market(&self.inputs)
                    || self.inputs.industry_retail_lamps && node.settled_retail_lamps())
                    && node.funded_household_orders("kerosene")[1] > 0.
                    && node.lamp_ticket(self.last_settlement_hour() / 24).is_none()
                || node.class_checkout.as_ref().is_some_and(|book| book.iter().any(|(good, classes)| {
                    let Some(row) = node.goods.get(good) else { return true; };
                    if classes.lamp_pending_kg.is_some() && (!self.inputs.industry_lamp_room
                        || good != "kerosene" || !(node.split_lamp_market(&self.inputs)
                            || self.inputs.industry_retail_lamps && node.settled_retail_lamps())
                        || node.funded_household_orders(good)[1] <= 0.) { return true; }
                    let totals = classes.amounts.iter().fold([0.; 2], |[d, u], [x, y]| [d + x, u + y]);
                    !classes.valid_food_sources(row.consumed) || classes.amounts.iter().any(|[ordered, used]|
                        !ordered.is_finite() || !used.is_finite() || *used < 0. || used > ordered)
                        || totals.into_iter().zip([row.demanded, row.consumed]).any(|(sum, full)| {
                            let roundoff = 16. * f64::EPSILON * full.max(1.);
                            !sum.is_finite() || sum - full > roundoff
                                || !classes.public_rations && (sum - full).abs() > roundoff
                        })
                }))
                || node.household_remainders.iter().any(|(good, amounts)| {
                    !node.goods.contains_key(good) || !carryover::valid(amounts)
                })
                || node.workshop_hourly_wages.iter().any(|(recipe, wage)| {
                    !wage.is_finite() || *wage <= 0.
                        || matches!(recipe.as_str(), "oil_well" | "oil_refinery") && self.named_oil_center(id)
                        || !self.inputs.historical_workshop_recipe(recipe)
                        || !self.inputs.opening_stock_processes().iter().any(|process| process.recipe == Some(recipe.as_str()))
                })
                || expected.unit != node.unit
                || node.goods.keys().ne(expected.goods.keys())
                || ![
                    node.producer_cash,
                    node.household_cash,
                    node.residents_served,
                    node.worked_hours,
                    node.sales,
                    node.income,
                ]
                .into_iter()
                .all(|x| x.is_finite() && x >= 0.)
                || ![node.nutrition, node.satisfaction].into_iter()
                    .chain(node.fertility_conditions.into_iter().flatten())
                    .chain(node.core_meal_coverage)
                    .all(|x| (0. ..=1.).contains(&x))
            {
                return Err(invalid("invalid local market accounts"));
            }
            node.fertility_conditions.get_or_insert([node.nutrition, node.satisfaction]);
            for (id, row) in &node.goods {
                if row.manufactured_here && !matches!(id.as_str(), "cotton_cloth" | "wool_cloth" | "machinery" | "railway_equipment")
                    || !(0..=i32::MAX as i64).contains(&row.price_centimes)
                    || row.ask_cap_centimes.is_some_and(|cap| !(1..=i32::MAX as i64).contains(&cap))
                    || row.precise_price.is_some_and(|price| {
                        !(PRICE_SCALE..=i64::from(i32::MAX) * PRICE_SCALE).contains(&price)
                            || (price + PRICE_SCALE / 2) / PRICE_SCALE != row.price_centimes
                    })
                    || row.landed_unit_cost.is_some_and(|cost| !cost.is_finite() || cost <= 0.)
                    || ![
                        row.inventory,
                        row.produced,
                        row.demanded,
                        row.consumed,
                        row.unmet,
                        row.imports,
                        row.exports,
                    ]
                    .into_iter()
                    .all(|x| x.is_finite() && x >= 0.)
                {
                    return Err(invalid("invalid local commodity balance"));
                }
                *stocks.entry((&node.unit, id)).or_default() += row.inventory;
            }
        }
        for ((unit, good), sum) in stocks {
            let total = self.markets[unit].commodities[good].inventory;
            if (total - sum).abs() > total.max(1.) * 1e-9 {
                return Err(invalid("local and consolidated stock disagree"));
            }
        }
        // Validate both sides of old snapshots above, then expire any legacy
        // closing service balance without touching physical stocks or cash.
        for node in local.values_mut() {
            if let Some(power) = node.goods.get_mut("electricity_service") { power.inventory = 0.; }
        }
        for market in self.markets.values_mut() {
            if let Some(power) = market.commodities.get_mut("electricity_service") { power.inventory = 0.; }
        }
        self.validate_civic_receipts(&local, ledger, minute)?;
        if local.values().any(|m|m.paper_forwarded.is_some()) {
            let sent=local.values().filter_map(|m|m.export_bids.get("paper")).sum::<f64>();
            let assigned=local.values().filter_map(|m|m.paper_forwarded.map(|(_,q)|q)).sum::<f64>();
            if !sent.is_finite() || !assigned.is_finite() || (sent-assigned).abs()>1e-9*sent.max(1.) {
                return Err(invalid("paper commissions do not match accepted exports"));
            }
        }
        let mut sequence = 0;
        for node in local.values_mut() {
            sequence = sequence.max(node.history.restore(&self.inputs, self.last_settlement_hour / HOURS_PER_DAY)?);
        }
        self.trade_sequence = sequence;
        self.local = local;
        self.rebuild_producer_receipts();
        self.stock_revision += 1;
        Ok(())
    }

    /// The last household settlement is still intact here. Only actual net
    /// incomes (including smallholder draws) and completed private shifts
    /// can claim funds. Orders, unsold production and new receipts cannot.
    pub(crate) fn settle_producer_payouts(
        &mut self, ledger: &mut Ledger, minute: i64, mut invoices: BTreeMap<String, Vec<PlantInvoice>>,
        inputs: &BTreeMap<String, LocalInputs>,
    ) -> io::Result<()> {
        let mut budgets = ledger.producer_budgets(minute);
        if self.inputs.industrial_feeders {
            if let Some(node) = self.local.get_mut("market:center:place:paris") {
                node.open_meter_receipt();
            }
        }
        for center in invoices.keys() {
            budgets.entry(center.clone()).or_default();
        }
        for (center, budget) in budgets {
            let node = self.local.get_mut(&center).ok_or_else(|| invalid("missing producer settlement market"))?;
            let market = &self.markets[&node.unit].id;
            let mut bills = Vec::new();
            for row in invoices.remove(&center).unwrap_or_default() {
                if ledger.has_payment(&row.reference, &Ledger::market_account_id(market), &row.account,
                    row.surplus, "goods", &row.site) {
                    if row.premium > 0 {
                        let split=node.background_wages.private_split(minute,&row.site,row.premium,false);
                        ledger.pay_hiring_premium(&row.account,&center,&row.site,minute,row.premium,&split)?;
                        node.background_wages.accept_private_payment(ledger, &center, minute, &row.account, &row.site, row.premium)?;
                    }
                } else {
                    bills.push(row);
                }
            }
            if budget == 0 && bills.is_empty() { continue; }
            let cents = |n: f64| n.floor().clamp(0., MAX_AMOUNT as f64) as i64;
            let mut classes = node.class_accounts.unwrap_or_default().map(|a| cents(a.unpaid_income.unwrap_or(a.income)));
            // Settle outstanding deliveries only from this catchment's cleared,
            // unencumbered proceeds. Today's self-funded output is never sold to itself.
            let senior: i128 = classes.iter().copied().chain(bills.iter().map(|b| b.surplus)).map(i128::from).sum();
            let free = (i128::from(budget) - senior).clamp(0, i128::from(MAX_AMOUNT)) as i64;
            let asks: BTreeMap<_,_> = node.factory_payables.iter().filter_map(|(site,bill)| {
                let mature = if bill.minute < minute { bill.remaining } else { bill.prior };
                (mature > 0).then(|| (site.clone(), mature.min(ledger.room_for_receipt(&bill.account).unwrap_or(0))))
            }).collect();
            let allocated = crate::formal_ledger::split_budget(free,&asks,minute/MINUTES_PER_DAY);
            for (site, &n) in &allocated {
                if n == 0 { continue; }
                let bill = &node.factory_payables[site];
                bills.push(PlantInvoice { account: bill.account.clone(), site: site.clone(),
                    reference: format!("settled-supplier-credit:{site}:{minute}"), surplus: n, premium: 0 });
            }
            // Reconcile older net seller balances weekly. The collector's
            // budget already excludes fresh redemptions and merchant advances.
            // Never touch another center's balance, an accrued wage, the next
            // sales draw or a shift of working capital.
            let mut paid = 0;
            let mut reserve_draw = [0.; 5];
            if minute > 0 && minute % (7 * MINUTES_PER_DAY) == 0 {
                let business: i64 = bills.iter().map(|b| b.surplus).sum();
                let prior = classes.iter().sum::<i64>() + business;
                let reserve = node.sales.ceil() + node.income.ceil();
                let free = (budget - prior - cents(reserve)).max(0)
                    .min(cents(node.producer_cash - reserve));
                if free > 0 {
                    let due = earned_shares(inputs[&center].classes, 0., free as f64);
                    for ((class, draw), amount) in classes.iter_mut().zip(&mut reserve_draw).zip(due) {
                        let credit = cents(amount).min(free - paid);
                        *class += credit;
                        *draw = credit as f64;
                        paid += credit;
                    }
                }
            }
            let posted = ledger.settle_producer_workers(
                &center, &self.markets[&node.unit].id, minute, budget, classes, &bills,
                |p|node.background_wages.preview_split(p),
                |row|node.background_wages.private_split(minute,&row.site,row.premium,false))?;
            for (site, n) in allocated {
                if n == 0 { continue; }
                let bill = node.factory_payables.get_mut(&site).expect("allocated supplier");
                bill.remaining -= n;
                bill.prior = (bill.prior - n).max(0);
                if bill.remaining == 0 { node.factory_payables.remove(&site); }
            }
            node.background_wages.accrue(minute, operating_income("weekly_residual"), 0., reserve_draw)?;
            let named=node.background_wages.accept_posted(ledger, &center, minute, WageWindow::Producer, posted)?;
            // Checkout retires the full cohort receipt, including the weekly
            // draw. Mirror that claim here and retire only direct worker pay.
            if let Some(accounts) = &mut node.class_accounts {
                for ((a, draw), n) in accounts.iter_mut().zip(reserve_draw).zip(named) {
                    if draw > 0. || n > 0 {
                        a.unpaid_income = Some((a.unpaid_income.unwrap_or(a.income) + draw - n as f64).max(0.));
                    }
                }
            }
            for row in bills.iter().filter(|row| row.premium > 0) {
                node.background_wages.accept_private_payment(ledger, &center, minute, &row.account, &row.site, row.premium)?;
            }
            node.producer_cash -= paid as f64;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn settle_local_markets(&mut self, inputs: &BTreeMap<String, LocalInputs>) -> io::Result<()> {
        // Standalone price and resource calculations have no world ledger.
        self.clear_local_markets(&mut inputs.clone(), None, None)
    }

    #[cfg(test)]
    pub(crate) fn finish_resident_settlement(&mut self, clock: GameClock, inputs: &BTreeMap<String, LocalInputs>,
        ledger: &mut Ledger) -> io::Result<()> {
        self.close_resident_shifts(clock, &mut inputs.clone(), ledger, None)
    }

    pub(crate) fn close_resident_shifts(&mut self, clock: GameClock, inputs: &mut BTreeMap<String, LocalInputs>,
        ledger: &mut Ledger, transport: Option<&crate::transport::operations::Operations>) -> io::Result<()> {
        if self.last_settlement_hour == 0 { ledger.release_opening_retail_bids()?; }
        self.clear_local_markets(inputs, Some((ledger, clock.snapshot().total_minutes)), transport)?;
        self.last_settlement_hour = clock.current_hour();
        self.stock_revision += 1;
        Ok(())
    }

    fn clear_local_markets(&mut self, inputs: &mut BTreeMap<String, LocalInputs>,
        mut payment: Option<(&mut Ledger, i64)>, transport: Option<&crate::transport::operations::Operations>) -> io::Result<()> {
        let catalog = &self.inputs;
        let fares = self.carriage_fares();
        let mut weighted = BTreeMap::<String, f64>::new();
        let mut working_capital = BTreeMap::<String, Vec<(String, f64)>>::new();
        for market in self.markets.values_mut() {
            market.wholesale_reserve_audit = Some(WholesaleReserveAudit::open(market.gold_reserve_units));
            market.daily_totals = Some(DailyTotals::default());
            for row in market.commodities.values_mut() {
                *row = CommodityState::default();
            }
        }
        let mut prices = BTreeMap::<(&str, usize), f64>::new();
        // Keep private deliveries in the physical import totals. They are
        // not new public offers at the receiving market's clearing.
        let mut private = BTreeMap::<String, Vec<(usize, f64)>>::new();
        for shipment in self.last_arrivals.iter().filter(|s| !s.settlement().public()) {
            private.entry(self.receiving_market(shipment)).or_default()
                .push((catalog.indexes[&shipment.commodity], shipment.units));
        }
        let mut inbound: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
        for shipment in self.fulfillable_shipments().filter(|s| s.settlement().public()
            && transport.is_none_or(|t| s.deliverable_with(t))) {
            *inbound.entry(self.receiving_market(shipment)).or_default()
                .entry(shipment.commodity.clone()).or_default() += shipment.received_units();
        }
        self.reorders.clear();
        let markets = &self.markets;
        let claims = &self.producer_receipts;
        // A center owns its five wallets. Other centers' checkouts can touch
        // the common collector, never these wallets. Compute against the same
        // read-only ledger and defer all shared writes, including tape IDs.
        let jobs: Vec<_> = self.local.iter_mut().map(|(id, node)| {
            (id, node, self.industrial_output_milli.remove(id).unwrap_or_default(),
                self.industrial_hours.remove(id).unwrap_or(0.),
                self.industrial_payroll.remove(id).unwrap_or(0.),
                self.industrial_orders.remove(id).unwrap_or_default())
        }).collect();
        #[cfg(test)]
        let recording = soak::recording();
        #[cfg(test)]
        let recording_split = split::recording();
        let results: Vec<_> = jobs.into_par_iter().map(|(id, node, plant, crew, wages, orders)| {
            #[cfg(test)]
            let audit = recording.then(soak::LocalTape::begin);
            #[cfg(test)]
            let split_parent = recording_split.then(|| split::enter_worker(id));
            let mut rows: Vec<_> = catalog.commodities.iter()
                .map(|g| node.goods[&g.commodity_id]).collect();
            let transfers = private.get(id);
            if let Some(lots) = transfers {
                for &(i, qty) in lots { rows[i].imports = (rows[i].imports - qty).max(0.); }
            }
            let mut fills = Vec::with_capacity(rows.len() * 2);
            let mut spent = [0; 5];
            let available = payment.as_ref().map_or(0, |(ledger, _)| {
                markets[&node.unit].available_cash(ledger, Self::producer_receipts_due(claims, &node.unit))
            });
            let previous_reserves = node.seasonal.clone();
            let previous_oil = node.shanghai_oil.clone();
            let result = node.settle(
                catalog, &mut fills, &inputs[id], &mut rows, &plant, crew, wages, orders,
                fares.get(id).copied().unwrap_or_default(),
                payment.as_ref().map(|(ledger, minute)| Checkout::Planned {
                    ledger, center: id, minute: *minute, spent: &mut spent,
                    incoming: inbound.get(id),
                    available,
                }),
            );
            #[cfg(test)]
            let result = (result, audit.map(soak::LocalTape::finish), split_parent.map(split::leave_worker));
            if let Some(lots) = transfers {
                for &(i, _) in lots {
                    rows[i].imports = node.goods[&catalog.commodities[i].commodity_id].imports;
                }
            }
            // No new physical claim exists before the cash receipt succeeds.
            // If any center's payment fails, unposted centers retain their own opening stores.
            let staged_reserves = std::mem::replace(&mut node.seasonal, previous_reserves);
            let staged_oil = std::mem::replace(&mut node.shanghai_oil, previous_oil);
            (id, node, rows, fills, spent, result, staged_reserves, staged_oil)
        }).collect();
        // Indexed collection preserves BTreeMap center order, including the
        // original floating point sum, rebate and working capital order.
        let mut staple_needs = BTreeMap::<String, i64>::new();
        for (id, node, rows, fills, spent, result, staged_reserves, staged_oil) in results {
            #[cfg(test)]
            let result = {
                let (result, audit, split) = result;
                if let Some(tape) = split { tape.publish(); }
                if let Some(tape) = audit { tape.publish(); }
                result
            };
            let (commission, withholding, reorder, lots, remaining) = result?;
            inputs.get_mut(id).unwrap().resources.close_labor(remaining);
            let population = &inputs[id];
            let market = self.markets.get_mut(&node.unit).unwrap();
            if let Some((_, minute)) = &payment {
                let day = minute / crate::formal_clock::MINUTES_PER_DAY;
                for (district, i, quantity) in lots {
                    if catalog.industry_namdang && district.index() == 4429 && catalog.commodities[i].commodity_id == "coal" {
                        node.namdang.as_mut().ok_or_else(|| invalid("coal outside Namdang lease"))?
                            .settle(day, quantity)?;
                        continue;
                    }
                    self.minerals.extract(district.index() as u16, &catalog.commodities[i].commodity_id, day, quantity)?;
                    if catalog.industry_ore_origin && catalog.commodities[i].commodity_id == "iron_ore" {
                        node.short_legs.confirm_extraction(district, quantity);
                    }
                }
            }
            let mut wholesale = commission + withholding;
            if let Some((ledger, minute)) = &mut payment {
                // The parallel checkout priced every other item with the
                // subscription withheld. Release here, immediately before
                // the one basket debit. Only delivered units enter spent.
                if let Some(line) = node.power.as_mut().and_then(|p| p.circuits.as_mut())
                    .and_then(|c| c.contract.as_mut()) {
                    line.release(ledger, id)?;
                }
                ledger.pay_household_orders(LocalPopulation { center: id }, &market.id, *minute, spent)?;
                if let Some(power) = &mut node.power {
                    power.settled = power.day == *minute / crate::formal_clock::MINUTES_PER_DAY;
                }
                if let Some(oil) = &mut node.lighting_oil {
                    oil.settled = oil.day == *minute / crate::formal_clock::MINUTES_PER_DAY;
                }
                if let Some(output) = &mut node.refinery_output {
                    output.settled = output.day == *minute / crate::formal_clock::MINUTES_PER_DAY;
                }
                let near = inbound.get(id);
                let gap = catalog.commodities.iter().zip(&rows).filter(|(g, _)| staple(&g.commodity_id)
                    && g.unit_mass_kg > 0 && g.international_liquidity_units > 0).map(|(g, row)| {
                    let incoming = near.and_then(|m| m.get(&g.commodity_id)).copied().unwrap_or(0.);
                    let missing = (row.unmet - row.inventory - incoming).max(0.).min(g.international_liquidity_units as f64);
                    missing * row.unit_price()
                }).sum::<f64>().ceil().clamp(0., MAX_AMOUNT as f64) as i64;
                if gap > 0 {
                    let asked = staple_needs.entry(node.unit.clone()).or_default();
                    *asked = asked.saturating_add(gap).min(MAX_AMOUNT);

                }
                let before_retail = node.power.as_ref().and_then(|p| p.circuits.as_ref())
                    .and_then(|c| c.contract.as_ref()).and_then(|line| line.receipt.as_ref())
                    .map(|_| node.background_wages.factory_fraction(metered_power::SITE));
                node.close_retail_income(ledger, id, &market.id, *minute)?;
                node.finish_basf_wages(*minute);
                if let Some(before) = before_retail {
                    node.finish_meter_receipt(*minute, before);
                }
                if catalog.industry_clichy_dispatch && id == "market:center:place:paris" {
                    node.close_clichy_shift(catalog.industry_clichy_lighting, catalog.industry_clichy_settlement,
                        catalog.industry_clichy_entry)?;
                }
                // Same balance as regional mobility. classes is a resident
                // share, not a headcount. Limit the comparison to class 0.
                let left=population.hours-node.worked_hours;
                let shifts=(left*population.classes[0].clamp(0.,1.)/8.).floor().min(8.);
                node.unplaced_shift=(left.is_finite() && population.classes[0].is_finite() && shifts>=1.)
                    .then_some((*minute/MINUTES_PER_DAY,8*shifts.max(0.) as u8));
                for a in node.class_accounts.as_mut().unwrap().iter_mut().take(4) {
                    a.living.surplus = a.living.surplus.saturating_add(a.income as i64 - a.spending as i64);
                }
                let due = node.class_accounts.unwrap_or_default().iter()
                    .map(|a| a.unpaid_income.unwrap_or_default()).sum::<f64>();
                // The received portion is now actual cash in the market's
                // account. Do not also add it to the wholesale float.
                let realized = ledger.wholesale_cash(id, &market.id, *minute,
                    wholesale.floor() as i64, (node.sales + due).ceil() as i64)?;
                wholesale -= realized as f64;
                if let Some(principal) = node.opening_float_share {
                    // A redemption comes exclusively from this day's actually
                    // received merchant commission, never fiscal withholding,
                    // another center's sales or an issuance entitlement.
                    let free = market.available_cash(ledger, Self::producer_receipts_due(claims, &node.unit));
                    let paid = principal.min(realized.min(commission.floor() as i64) / 4).min(free);
                    if paid > 0 {
                        let owner = ledger.opening_proprietor_account(id)?;
                        ledger.transfer(&format!("opening-float-return:{id}:{minute}"),
                            &Ledger::market_account_id(&market.id), &owner, paid, *minute, "asset_trade", id)?;
                        node.opening_float_share = (paid < principal).then_some(principal - paid);
                        node.class_accounts.as_mut().unwrap()[3].cash += paid as f64;
                        node.household_cash += paid as f64;
                    }
                }
                let protected = (node.sales + due).ceil() as i64 - reorder;
                if let Some(draw) = ledger.reorder_limit(id, &market.id, *minute, reorder, protected) {
                    self.reorders.insert(id.clone(), draw);
                }
            }
            node.seasonal = staged_reserves;
            node.shanghai_oil = staged_oil;
            for (i, price, units) in fills {
                node.history.fill(&mut self.trade_sequence, i, price, units);
            }
            // Surplus wholesale float returns to the producers who supplied this market.
            // Gross sales, not the portion still awaiting distribution.
            let reserve_target = 7. * commission * (0.98 / 0.02);
            let rebate = commission.min((market.gold_reserve_units - reserve_target).max(0.));
            node.producer_cash += rebate;
            node.sales += rebate;
            market.withdraw_float(rebate);
            market.gold_reserve_units += wholesale;
            let audit = market.wholesale_reserve_audit.as_mut().unwrap();
            audit.rebate -= audit.post(-rebate);
            audit.inflow += audit.post(wholesale);
            *weighted.entry(node.unit.clone()).or_default() += population.people;
            let totals = market.daily_totals.as_mut().unwrap();
            for (i, (g, row)) in catalog.commodities.iter().zip(rows).enumerate() {
                let sum = market.commodities.get_mut(&g.commodity_id).unwrap();
                sum.inventory += row.inventory;
                sum.demanded += row.demanded;
                sum.consumed += row.consumed;
                sum.produced += row.produced;
                sum.unmet += row.unmet;
                sum.imports += row.imports;
                totals.demanded += row.demanded;
                totals.consumed += row.consumed;
                totals.produced += row.produced;
                totals.unmet += row.unmet;
                *prices.entry((&node.unit, i)).or_default() +=
                    row.unit_price() * population.people;
                *node.goods.get_mut(&g.commodity_id).unwrap() = row;
            }
            // Fund at most one day's basic orders for the next shift. Unlike
            // sales, these needs remain observable when an empty till stops
            // production and therefore earns no retail commission.
            let basic_turnover = population.basket.iter()
                .filter(|(good, _)| essential(good))
                .map(|(good, quantity)| quantity * node.goods[*good].unit_price())
                .sum::<f64>();
            let shortfall = (basic_turnover - node.producer_cash).max(0.);
            if shortfall > 0. {
                working_capital.entry(node.unit.clone()).or_default()
                    .push((id.clone(), shortfall));
            }
        }
        for (unit, market) in &mut self.markets {
            if let Some((book, _)) = payment.as_ref() {
                let gap = staple_needs.get(unit).copied().unwrap_or(0);
                let due = Self::producer_receipts_due(&self.producer_receipts, unit);
                // Earmark only money left after the original producer/worker
                // payments. No transfer, deduction or new collection is needed.
                market.reserve_staples(book, due, gap);
            }
            market.daily_totals.as_mut().unwrap().refresh_fulfillment();
            for (i, g) in catalog.commodities.iter().enumerate() {
                market
                    .commodities
                    .get_mut(&g.commodity_id)
                    .unwrap()
                    .price_centimes = if weighted[unit] > 0. {
                    (prices[&(unit.as_str(), i)] / weighted[unit])
                        .round()
                        .max(1.) as i64
                } else {
                    g.base_price_centimes
                };
            }
        }
        for (unit, requests) in working_capital {
            let market = self.markets.get_mut(&unit).unwrap();
            let needed: f64 = requests.iter().map(|(_, shortfall)| shortfall).sum();
            // Bound this advance to one seventh of the actual reserve per
            // day, using the existing weekly wholesale horizon. Allocate by
            // cash shortfall so node iteration order cannot drain the budget.
            let budget = (market.gold_reserve_units.max(0.) / 7.).min(needed);
            let share = budget / needed;
            let mut remaining = budget;
            for (id, shortfall) in requests {
                let returned = (shortfall * share).min(remaining)
                    .min(market.gold_reserve_units.max(0.));
                // Internal financing is not a new sale that proprietors may
                // withdraw as yesterday's profit.
                market.withdraw_float(returned);
                self.local.get_mut(&id).unwrap().producer_cash += returned;
                let audit = market.wholesale_reserve_audit.as_mut().unwrap();
                audit.working_capital -= audit.post(-returned);
                remaining -= returned;
            }
        }
        for market in self.markets.values_mut() {
            let audit = market.wholesale_reserve_audit.as_mut().unwrap();
            if !audit.close(market.gold_reserve_units) {
                return Err(invalid(format!("wholesale reserve mismatch for {}: {audit:?}", market.id)));
            }
        }
        Ok(())
    }
}

impl DailyTotals {
    fn refresh_fulfillment(&mut self) {
        self.fulfillment_bp = if self.demanded > 0. {
            (10000. * self.consumed / self.demanded).round() as i64
        } else {
            BASIS_POINTS
        };
    }
}

pub(super) fn energy(id: &str) -> f64 {
    match id {
        "bread" => 2570.,
        "flour" | "maize" => 3640.,
        "rice" => 3560.,
        "rye" => 3380.,
        "potatoes" => 770.,
        "vegetable_oil" => 8840.,
        "wheat" | "pulses" => 3400.,
        _ => 0.,
    }
}

pub(super) fn staple(id: &str) -> bool {
    energy(id) > 0.
}

// The smallholder wallet owns the unincorporated harvest. No other
// household can claim its food, and named plants sell their own output.
const SMALLHOLDER: usize = 1;
pub(super) const OPENING_CASH_DAYS: [u32;5] = [7,9,12,14,7];

struct Rations {
    buy: Vec<f64>,
    needs: Vec<f64>,
    eaten: Vec<f64>,
}

impl Rations {
    fn harvest(&mut self, i: usize, quantity: f64) -> f64 {
        let meal = quantity.min(self.needs[i]);
        self.needs[i] -= meal;
        self.eaten[i] += meal;
        quantity - meal
    }
}

/// Replace shortages using local, physically obtainable equivalents. The
/// preferred basket persists when none of its alternatives can be supplied. Unavailable fats or pulses can also be replaced on a calorie basis.
fn substitute(catalog: &MarketInputs, rows: &[CommodityState], needs: &mut [f64], supply: &[f64]) {
    let mut foods: Vec<_> = catalog
        .commodities
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let kcal = energy(&g.commodity_id) * f64::from(g.unit_mass_kg);
            (kcal > 0.).then_some((i, kcal))
        })
        .collect();
    foods.sort_by(|&(a, x), &(b, y)| {
        (rows[a].unit_price() / x).total_cmp(&(rows[b].unit_price() / y))
    });
    for &(i, kcal) in foods.iter().rev() {
        let mut deficit = (needs[i] - supply[i]).max(0.) * kcal;
        for &(other, equivalent) in &foods {
            if deficit <= 0. {
                break;
            }
            let replaced = deficit.min((supply[other] - needs[other]).max(0.) * equivalent);
            needs[i] = (needs[i] - replaced / kcal).max(0.);
            needs[other] += replaced / equivalent;
            deficit -= replaced;
        }
    }
    for rule in &catalog.heating {
        let fuel = catalog.indexes[&rule.fuel];
        let other = catalog.indexes[&rule.alternative];
        let ratio = rule.ratio();
        let replacement = (needs[fuel] - supply[fuel]).max(0.)
            .min((supply[other] - needs[other]).max(0.) / ratio);
        needs[fuel] -= replacement;
        needs[other] += ratio * replacement;
    }
}

/// When the preferred diet exceeds a family's purse, switch food purchases
/// toward cheaper calories on the same shelf before reducing meals.
fn affordable_staples(
    goods: &[Commodity],
    rows: &[CommodityState],
    needs: &mut [f64],
    supply: &[f64],
    cash: f64,
) {
    let expenditure: f64 = goods
        .iter()
        .zip(rows)
        .zip(needs.iter())
        .filter(|((g, _), _)| essential(&g.commodity_id))
        .map(|((_, r), &q)| q * r.unit_price())
        .sum();
    let mut shortfall = expenditure - cash;
    if shortfall <= 0. {
        return;
    }
    let mut alternatives: Vec<_> = goods
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let energy = energy(&g.commodity_id) * f64::from(g.unit_mass_kg);
            (energy > 0.).then_some((i, energy, rows[i].unit_price() / energy))
        })
        .collect();
    alternatives.sort_by(|a, b| a.2.total_cmp(&b.2));
    for &(from, kcal, price) in alternatives.iter().rev() {
        for &(to, other, cheaper) in &alternatives {
            if cheaper >= price || needs[from] <= 0. {
                break;
            }
            let switched = (shortfall / (price - cheaper))
                .min(needs[from] * kcal)
                .min((supply[to] - needs[to]).max(0.) * other);
            needs[from] = (needs[from] - switched / kcal).max(0.);
            needs[to] += switched / other;
            shortfall -= switched * (price - cheaper);
            if shortfall <= 1e-8 {
                return;
            }
        }
    }
}

impl LocalMarket {
    #[cfg(test)]
    pub(crate) fn crop_shift_hours(&self) -> f64 { self.farm.shifted_hours }

    pub(crate) fn unrest_bp(&self) -> u16 {
        ((1. - (0.7 * self.nutrition + 0.3 * self.satisfaction) + 0.3 * self.disappointment)
            .clamp(0., 1.) * 10_000.).round() as u16
    }

    fn settle(
        &mut self,
        catalog: &MarketInputs,
        fills: &mut Vec<(usize, f64, f64)>,
        pop: &LocalInputs,
        rows: &mut [CommodityState],
        plant: &BTreeMap<String, i64>,
        plant_hours: f64,
        plant_wages: f64,
        material_orders: BTreeMap<String, MaterialOrder>,
        carriage: f64,
        checkout: Option<Checkout<'_>>,
    ) -> io::Result<(f64, f64, i64, resources::MineLots, (Vec<Option<f64>>,f64))> {
        let work_minute = match &checkout {
            Some(Checkout::Planned { minute, .. }) => Some(*minute),
            #[cfg(test)]
            Some(Checkout::Direct { minute, .. }) => Some(*minute),
            None => None,
        };
        let replacement = match &checkout {
            Some(Checkout::Planned { incoming, available, .. }) => Some((*incoming, *available)),
            _ => None,
        };
        self.residents_served = pop.people;
        if let Some(store) = &mut self.warehouse {
            store.set_shares(pop.classes);
        }
        let goods = &catalog.commodities;
        self.seasonal.windows.clear();
        self.seasonal.retained.clear();
        self.off_market_output.clear();
        for (i,g) in goods.iter().enumerate().filter(|(_,g)| crate::l0_seasons::reserve::cereal(&g.commodity_id)) {
            let h = pop.resources.reserve_window(i);
            let id = g.commodity_id.as_str();
            // Bread-eating districts have no raw wheat on their nominal menu.
            // Keep the grain actually drawn by mills and the preceding real
            // local basket, not an invented bread -> wheat conversion.
            let need = pop.basket.get(id).copied().unwrap_or_default().max(rows[i].demanded)
                + self.material_turnover.get(id).copied().unwrap_or_default()
                    .max(material_orders.get(id).map_or(0., |order| order.taken));
            if h.days > 0 && need > 0. { self.seasonal.windows.insert(g.commodity_id.clone(), (h, need)); }
        }
        let mut household = Vec::with_capacity(goods.len());
        let mut free_meals = Vec::with_capacity(goods.len());
        let mut public_rations = Vec::new();
        for (row, g) in rows.iter_mut().zip(goods) {
            let quantity = pop
                .basket
                .get(g.commodity_id.as_str())
                .copied()
                .unwrap_or(0.);
            let store=self.relief_food.entry(g.commodity_id.clone()).or_default();
            let held = self.public_meals.as_deref().map_or(0., |m| m.held(&g.commodity_id));
            let emergency = self.nutrition < 0.8;
            let ordinary = if held > 0. {
                let available = self.seasonal.releasable(&g.commodity_id, *store, emergency);
                quantity.min((available - held - 2. * f64::EPSILON * store.max(1.)).max(0.))
            } else { quantity };
            let ration=self.seasonal.release_public(&g.commodity_id, ordinary, *store, emergency);
            #[cfg(test)]
            split::mutation(None, &g.commodity_id, Kind::Household, ration, *store);
            *store-=ration;
            if ration > 0. { public_rations.push((g.commodity_id.as_str(), ration)); }
            free_meals.push(ration);
            household.push(quantity-ration);
            row.produced = plant.get(&g.commodity_id).copied().unwrap_or(0) as f64 / 1000.;
            // Named generators inject into this catchment's live bus at dispatch.
            // Only the residual is still available after named factories draw it.
            let electric = g.commodity_id == "electricity_service";
            if g.category == "local_service" && !electric { row.inventory = 0.; }
            let at_source=self.named_origin_milli.remove(&g.commodity_id).unwrap_or(0) as f64/1000.;
            if at_source > 0. { self.off_market_output.insert(g.commodity_id.clone(), at_source); }
            let hub_output = row.produced-at_source;
            #[cfg(test)]
            {
                split::rounding(None, &g.commodity_id, row.produced,-at_source,0.);
                split::rounding(None, &g.commodity_id, row.inventory,hub_output,0.);
            }
            if row.inventory == 0. && hub_output > 0. && matches!(g.commodity_id.as_str(), "cotton_cloth" | "wool_cloth" | "machinery" | "railway_equipment") {
                row.manufactured_here = true;
            }
            if !electric { row.add_local_output(hub_output); }
        }
        // Yesterday's funded discretionary orders guide the next shift and its upstream purchases.
        // Preserve at most one shift of funded replacement inputs. Otherwise
        // workshop and household checkout can empty the shelf every night
        // before a whole industrial batch can accumulate. The stock remains
        // in the warehouse, with no withdrawal or income until actually used.
        let mut held = Vec::new();
        for (id, book) in &material_orders {
            if book.next_batch <= 0. { continue; }
            let i = catalog.indexes[id];
            let mut hold = BatchHold { index: i, limit: book.next_batch, units: 0. };
            let opening = rows[i].inventory;
            hold.reserve(&mut rows[i], opening, id);
            held.push(hold);
        }
        let mut processes = catalog.processes.clone();
        if catalog.industrial_feeders {
            // A workshop without an identified connection cannot withdraw
            // from a private industrial line or order power for tomorrow.
            let power = catalog.indexes["electricity_service"];
            processes.retain(|p| !p.inputs.iter().chain(&p.outputs).any(|&(i, _)| i == power));
        }
        if self.namdang.is_some() {
            processes.retain(|p| p.recipe != Some("coal_mine"));
        }
        if pop.resources.named_oil_only() {
            // One list drives reservations, planned hours, actual shifts,
            // workshop wages and next-day replenishment in both oil markets.
            processes.retain(|p| !matches!(p.recipe, Some("oil_well" | "oil_refinery")));
        }
        // Bulk cement stays local; it does not need export sacks.
        for process in processes.iter_mut().filter(|p| p.recipe == Some("cement_works")) {
            process.inputs.retain(|&(j, _)| goods[j].commodity_id != "jute");
        }
        for process in processes.iter_mut().filter(|p| p.recipe == Some("preserving")) {
            let meat = catalog.indexes["meat"];
            let fish = catalog.indexes["fish"];
            let quantity = |index| process.inputs.iter().find(|(i, _)| *i == index).map(|(_, q)| *q);
            let (Some(m), Some(f)) = (quantity(meat), quantity(fish)) else { continue };
            // The named-plant holdback has already been taken from these rows.
            let stock = |i: usize| (rows[i].inventory - household[i]).max(0.);
            if let Some(feed) = super::single_preserving_feed(m, f, m + f, stock(meat), stock(fish)) {
                let (keep, omit) = if feed == "fish" { (fish, meat) } else { (meat, fish) };
                process.inputs.retain(|(id, _)| *id != omit);
                if let Some((_, qty)) = process.inputs.iter_mut().find(|(id, _)| *id == keep) {
                    *qty = m + f;
                }
            }
        }
        for process in &mut processes {
            let [(out, _)] = process.outputs.as_slice() else { continue };
            if goods[*out].category != "processed_food" { continue; }
            let Some((feed, qty)) = process.inputs.first_mut() else { continue };
            if !catalog.milling_grains.contains(&goods[*feed].commodity_id)
                || rows[*feed].inventory >= *qty { continue; }
            if let Some(alt) = catalog.milling_grains.iter().map(|g| catalog.indexes[g])
                .filter(|&i| goods[i].unit_mass_kg == goods[*feed].unit_mass_kg
                    && rows[i].inventory >= *qty + household[i])
                .min_by(|&a,&b| rows[a].unit_price().total_cmp(&rows[b].unit_price())) {
                *feed = alt;
            }
        }
        for rule in &catalog.heating {
            let fuel = catalog.indexes[&rule.fuel];
            let alt = catalog.indexes[&rule.alternative];
            let local_alt = rows[alt].inventory > 0. || pop.resources.capacity(alt, 1., None) > 0.;
            for process in &mut processes {
                // The first ingredient is feedstock. Change only the heat
                // input, and plan, price and withdraw the same physical kit.
                // In the refinery the feedstock is a same-shift field draw,
                // not an inventory ID. Its first warehouse input is boiler fuel.
                let feed_slots = usize::from(process.recipe != Some(SUGAR_REFINERY));
                let Some(i) = process.inputs.iter().skip(feed_slots).position(|&(j,_)| j == fuel)
                    .map(|n| n + feed_slots) else { continue };
                let qty = process.inputs[i].1;
                if rows[fuel].inventory >= qty + household[fuel] { continue; }
                if let ([(feed, units), _], [(product, out)]) =
                    (process.inputs.as_slice(), process.outputs.as_slice()) {
                    if rule.covers_heat(catalog, *feed, *units, *product, *out, qty) {
                        process.inputs.remove(i);
                        continue;
                    }
                }
                if !local_alt || rows[fuel].inventory >= qty &&
                    rows[alt].inventory < household[alt] + qty * rule.ratio() { continue; }
                let replacement = qty * rule.ratio();
                if process.recipe == Some(SUGAR_REFINERY) &&
                    (rows[alt].inventory - household[alt]).max(0.) / replacement
                        <= rows[fuel].inventory / qty { continue; }
                process.inputs.remove(i);
                if let Some((_, q)) = process.inputs.iter_mut().find(|(j,_)| *j == alt) {
                    *q += replacement;
                } else {
                    process.inputs.push((alt, replacement));
                }
            }
        }
        let country = &catalog.countries[&self.unit];
        let mut forecast = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let local = if staple(&goods[i].commodity_id)
                    || catalog.heating.iter().any(|r| r.fuel == goods[i].commodity_id || r.alternative == goods[i].commodity_id)
                {
                    // Use the surviving single-output shift and its collection
                    // route. A resource slot alone cannot supply the household.
                    processes.iter().find_map(|p| {
                        let hours = p.primary_hours(i)?;
                        let factor = match goods[i].category.as_str() {
                            "mineral_raw" | "energy_raw" => (country.industry as f64 / 100.).max(0.03),
                            _ if goods[i].commodity_id == "timber" => (country.agriculture as f64 / 100.).max(0.05),
                            _ => country.production_factor(&goods[i]),
                        };
                        let product = p.collection_product(goods, &pop.resources);
                        Some(pop.resources.local_primary_capacity(i, hours / factor, product))
                    }).unwrap_or(0.)
                } else {
                    0.
                };
                // The shelf already includes named deliveries net of batch holds.
                // ResourceDay offers only capacity left after the named shifts.
                r.inventory + local
            })
            .collect::<Vec<_>>();
        // Reserve against the primary basket first. Forecast flour and bread
        // below may require the very grain that would feed this household.
        let mut own_plan = household.clone();
        substitute(catalog, rows, &mut own_plan, &forecast);
        for (i, q) in own_plan.iter_mut().enumerate() {
            *q *= pop.classes[SMALLHOLDER];
            if goods[i].category == "agricultural_food" && staple(&goods[i].commodity_id) {
                forecast[i] = (forecast[i] - *q).max(0.);
            }
        }
        for process in processes.iter().filter(|p| !p.inputs.is_empty()) {
            let (i, qty) = process.outputs[0];
            if staple(&goods[i].commodity_id) {
                let batches = process
                    .inputs
                    .iter()
                    .map(|&(j, q)| forecast[j] / q)
                    .fold(f64::INFINITY, f64::min);
                forecast[i] += qty * batches.min(pop.hours / process.hours);
            }
        }
        let mut planned: Vec<_> = household.iter().map(|q| q * (1. - pop.classes[SMALLHOLDER])).collect();
        substitute(catalog, rows, &mut planned, &forecast);
        for (q, own) in planned.iter_mut().zip(&own_plan) { *q += own; }

        let mut orders: Vec<_> = goods.iter().zip(&planned).map(|(good, &q)| {
                let [filled, pending] = self.funded_household_orders(&good.commodity_id);
                // Subsistence production can cover physical household needs.
                // Only funded needs enter the wholesale order book.
                // Unsold local services expire before the next checkout. Schedule
                // against today's local needs, without posting a sale or a funded bid.
                let households = if catalog.separate_power_circuits && good.commodity_id == "electricity_service" { 0. }
                    else if good.commodity_id == "vegetable_oil"
                        && self.lighting_oil.as_ref().and_then(|s| s.household_oil.as_ref())
                            .is_some_and(|s| s.alternative.is_some()) {
                        // Food is already represented by q. Only realized
                        // non-food turnover is additional replacement work.
                        let food = self.kitchen_purchase_milli(&good.commodity_id, filled,
                            catalog.industry_indies_lighting, catalog.industry_raj_lighting);
                        q + (filled - food as f64 / 1000.).max(0.)
                    }
                    else if essential(&good.commodity_id) { q }
                    else if good.category == "local_service" { q.max(filled + pending) }
                    else { filled + pending };
                households
                    + self.paid_order_rate(&good.commodity_id)
                    + self.workshop_exports(&good.commodity_id)
                    + material_orders.get(&good.commodity_id).map_or(0., |q| q.ordered)
            })
            .collect();
        // Carriers already received the fare. Use the same paid volume as
        // named producers to plan work, without posting another sale.
        if let Some(&i) = catalog.indexes.get(market_production::CARRIAGE) {
            orders[i] += carriage / rows[i].unit_price();
        }
        // Both passes of the harvest draw on the same ration balance.
        let mut rations = Rations {
            buy: vec![0.; goods.len()],
            needs: own_plan,
            eaten: vec![0.; goods.len()],
        };
        // Dispatch can follow the retail close. Price its public lots once in
        // the next clearing, even if the trade bar has already been published.
        let mut other_sales: Vec<_> = rows.iter().map(|row| row.exports).collect();
        for (id, units) in std::mem::take(&mut self.private_exports) {
            let i = catalog.indexes[&id];
            other_sales[i] = (other_sales[i] - units).max(0.);
        }
        let equipment = material_orders.get("machinery").map_or(0., |q| q.pending_assets);
        if self.rubber_collection_bid.is_some_and(|(day, _)|
            work_minute.map(|m| m / MINUTES_PER_DAY) != day.checked_add(1)) {
            self.rubber_collection_bid = None;
        }
        let (smallholder_wages, mut input_orders, mut inputs_used, material_gap, lots, remaining_labor) =
            self.produce(catalog, &processes, pop, rows, &orders, plant_hours, plant_wages, &mut rations, equipment, &mut held);
        #[cfg(test)]
        soak::workshop(goods.iter().map(|g| g.commodity_id.as_str()).zip(&inputs_used));
        // Internal withdrawals are physical turnover only. Keep them separate
        // from the invoiced plant inputs when deriving today's public supply.
        self.internal_use.clear();
        for (i, &meal) in rations.eaten.iter().enumerate() {
            free_meals[i] += meal;
            if meal > 0. || inputs_used[i] > 0. {
                self.internal_use.insert(goods[i].commodity_id.clone(), [meal, inputs_used[i]]);
            }
        }
        let mut import_quotes = vec![0.; goods.len()];
        for (id, book) in &material_orders {
            let i = catalog.indexes[id];
            import_quotes[i] = book.replacement_cost;
            input_orders[i] += book.ordered;
            inputs_used[i] += book.taken;
            other_sales[i] += book.taken;
            // Direct primary lots were extracted and consumed at source.
            // Count the output once without adding it to the shelf.
            #[cfg(test)]
            if book.direct > 0. && split::recording() {
                // A direct delivery changes the route, not its production method.
                let kind = catalog.direct_primary_posting(i).expect("settled direct source");
                split::post(None, &id, kind, book.direct);
                split::post(None, &id, Kind::Industry, book.direct);
            }
            if book.direct > 0. { *self.off_market_output.entry(id.clone()).or_default() += book.direct; }
            rows[i].produced += book.direct;
        }
        // A wage share of realized work plus smallholders' draw on yesterday's sales.
        // Both are funded by the same till that receives today's retail payments.
        let wages = smallholder_wages + plant_wages;
        // A sold inventory lot still belongs to its producers on a day off.
        let proprietor_income = (self.sales - wages).max(0.);
        let gross = (wages + proprietor_income).min(self.producer_cash);
        let mut withholding = gross * pop.technology.tax;
        self.income = gross - withholding;
        self.producer_cash -= gross;
        let shifts = std::mem::take(&mut self.background_shifts);
        if let Some(minute) = work_minute {
            // The producer window has already paid yesterday's claims.
            // Measure fractions retired there before adding today's wages.
            let mut meter = self.power.as_mut().and_then(|p| p.circuits.as_mut())
                .and_then(|c| c.contract.as_mut()).and_then(|line| line.receipt.as_deref_mut());
            if let Some(receipt) = meter.as_deref_mut() {
                let carried = self.background_wages.factory_fraction(metered_power::SITE);
                receipt.mixed_retired_centimes = std::array::from_fn(|c|
                    (receipt.opening_fraction_centimes[c] - carried[c]).max(0.));
            }
            // The class shares and withholding below are the same as the
            // checkout's aggregate. Decompose, rather than fund, that accrual.
            let crop = self.farm.earnings.min(wages);
            let mut labor = earned_shares(pop.classes, wages - crop, 0.);
            labor[SMALLHOLDER] += crop;
            let net = earned_shares(pop.classes, 0., proprietor_income);
            let booked: f64 = labor.iter().zip(net).map(|(a,b)| a+b).sum();
            let observed: f64 = shifts.values().map(|s| s.payroll).sum();
            if (wages - observed).abs() > wages.max(1.) * 1e-12 {
                return Err(invalid("background shift wages differ from completed production"));
            }
            let rate = if booked > 0. { self.income / booked } else { 0. };
            // Historical cohorts are assigned in aggregate, not by named
            // workers. Split the same aggregate wages across worked sources.
            let crop_share = if self.farm.earnings > 0. { crop / self.farm.earnings } else { 0. };
            for (source, shift) in shifts {
                let smallholder = (shift.crop_payroll * crop_share).min(shift.payroll);
                let mut pay = earned_shares(pop.classes, shift.payroll - smallholder, 0.);
                pay[SMALLHOLDER] += smallholder;
                let net_pay = pay.map(|n| n * rate);
                if source.kind == WorkKind::Factory && source.operation == metered_power::SITE {
                    if let Some(receipt) = meter.as_deref_mut() {
                        receipt.net_wage_claim_centimes = net_pay;
                    }
                }
                self.background_wages.accrue(minute, source, shift.hours, net_pay)?;
            }
            self.background_wages.accrue(minute, operating_income("market_sales"), 0., net.map(|n| n * rate))?;
        }
        // Close the industrial bus before any household shelf calculation.
        // Another station's unsold power cannot substitute for this feeder.
        if let Some(power) = &mut self.power {
            if power.released { return Err(invalid("residential power already released this shift")); }
            let row = &mut rows[catalog.indexes["electricity_service"]];
            power.discarded_industrial_mwh = row.inventory;
            let station = power.generation_milli_mwh.get("firm:paris_clichy_1890")
                .copied().unwrap_or_default();
            let municipal = power.circuits.as_ref().map_or(0, |c| c.municipal_kwh());
            let mut residential = station - municipal;
            if let Some(circuits) = &mut power.circuits {
                if catalog.industry_clichy_spill && station > 0 {
                    let line = circuits.contract.as_ref()
                        .ok_or_else(|| invalid("Clichy generation without meter contract"))?;
                    if line.direct_batches.is_none() {
                        if municipal != 0 { return Err(invalid("unconnected Clichy municipal dispatch")); }
                        let (sent, peak) = line.replacement_entry(power.day, station)?;
                        circuits.replacement_spill_kwh = Some(station - sent);
                        circuits.replacement_entry_peak_w = Some(peak);
                        residential = sent;
                    }
                }
                circuits.residential_supply_milli_mwh = residential;
                circuits.basket_people = pop.people;
                let [paid, open] = self.funded_household.get("electricity_service").copied().unwrap_or_default();
                if catalog.metered_power && power.residential_connection_limit > 0 {
                    let line = circuits.contract.get_or_insert_with(|| Box::new(metered_power::MeterContract {
                        status: "not_dispatched", ..Default::default()
                    }));
                    circuits.residential_forecast_milli_mwh = line.units();
                } else {
                    circuits.residential_forecast_milli_mwh = ((paid + open) * 1000.).round() as u64;
                }
                circuits.industrial_forecast_mwh = self.input_orders.get("electricity_service").copied().unwrap_or_default()
                    .max(self.material_turnover.get("electricity_service").copied().unwrap_or_default());
            }
            row.inventory = residential as f64 / 1000.;
            power.released = true;
        }
        let shelf: Vec<_> = rows.iter().zip(goods).map(|(r,g)| r.inventory + self.seasonal.private(&g.commodity_id)
            + self.opening_oil_tonnes(&g.commodity_id)).collect();
        substitute(catalog, rows, &mut household, &shelf);
        let own_shelf: Vec<_> = shelf.iter().map(|q| q * pop.classes[SMALLHOLDER]).collect();
        for (need, buy) in rations.needs.iter_mut().zip(&rations.buy) { *need += buy; }
        substitute(catalog, rows, &mut rations.needs, &own_shelf);
        // Preserve the last funded book before today's purchases replace it.
        let previous: Vec<_> = goods.iter()
            .map(|g| {
                let id = &g.commodity_id;
                let [paid, pending] = self.funded_household_orders(id);
                let inputs = self.input_orders.get(id).copied().unwrap_or_default();
                let used = self.material_turnover.get(id).copied().unwrap_or_default();
                let retail = if catalog.metered_power && id == "electricity_service" { 0. } else { paid + pending };
                retail + (inputs - used).max(0.) + self.paid_order_rate(id)
            })
            .collect();
        // Yesterday's closing receipts fund this checkout. They were already
        // reported as income yesterday and must not enter today's report twice.
        let carried = self.class_accounts.unwrap_or_default().map(|a| a.closing_income.unwrap_or(0));
        if let Some(line) = self.lighting_oil.as_mut().and_then(|oil| oil.household_oil.as_mut())
            .and_then(|book| book.alternative.as_mut()) {
            // Next-batch reserves already left the working shelf. Protect
            // the balance of today's material orders from lamp purchases.
            let i = catalog.indexes["vegetable_oil"];
            let protected = held.iter().find(|h| h.index == i).map_or(0., |h| h.units);
            line.outstanding_industrial_kg = ((input_orders[i] - inputs_used[i] - protected)
                .max(0.) * 1000.).ceil() as u64;
        }
        // Clear tonight's lamp bids before optional pantry refills. The
        // living basket includes paid oil drawn even on a cashless day.
        let retail_lamps = catalog.industry_retail_lamps && !self.split_lamp_market(catalog)
            && self.lighting_oil.as_ref().is_some_and(|o| o.household_oil.is_some());
        let lamp_priority = retail_lamps || catalog.industry_lamp_priority
            && matches!(self.unit.as_str(), "qing_empire" | "cshapes_gw_850")
            || catalog.industry_russian_lighting && self.unit == "russian_empire"
            || catalog.industry_american_lighting && self.unit == "united_states_1900"
            || catalog.industry_german_lighting && self.unit == "german_empire"
            || self.import_lamp_market(catalog);
        let (effective, consumed, spending, stock_sales) = self.checkout_with_reserves(
            goods,
            rows,
            &household,
            Some(&rations.needs),
            pop.classes,
            pop.reserved_household_cash,
            wages,
            proprietor_income,
            checkout,
            lamp_priority || catalog.industry_raj_lamp_budget && self.unit == "cshapes_gw_750",
            lamp_priority || catalog.industry_raj_lamp_use && self.unit == "cshapes_gw_750",
            catalog.industry_lamp_room && (retail_lamps || self.split_lamp_market(catalog)),
            catalog.industry_lamp_wallet,
        )?;
        if let Some(receipt) = &mut self.class_checkout {
            for (id, issued) in public_rations {
                let record = receipt.entry(id.to_owned()).or_default();
                record.public_rations = true;
                record.food_sources.get_or_insert_with(FoodSources::default).public_issue += issued;
            }
        }
        for (account, credit) in self.class_accounts.as_mut().unwrap().iter_mut().zip(carried) {
            account.income -= credit as f64;
            self.income -= credit as f64;
        }
        for BatchHold { index: i, units, .. } in held {
            if units <= 0. { continue; }
            // Energy set aside for a replacement batch also expires today.
            if goods[i].commodity_id == "electricity_service" {
                if let Some(power) = &mut self.power {
                    power.discarded_industrial_mwh += units;
                    continue;
                }
            }
            #[cfg(test)]
            split::rounding(None, &goods[i].commodity_id, rows[i].inventory, units, 0.);
            rows[i].inventory += units;
        }
        self.relief_food.retain(|_,q|*q>0.);
        self.input_orders.clear();
        self.material_turnover.clear();
        let mut food = [0.; 2];
        let mut basic = [0.; 2];
        for (i, (row, g)) in rows.iter_mut().zip(goods).enumerate() {
            let q = effective[i]+free_meals[i];
            let eaten=consumed[i]+free_meals[i];
            row.demanded = q;
            row.consumed = eaten;
            if catalog.industry_ore_origin && g.commodity_id == "iron_ore" {
                // All local uses retire origin before a later export can
                // claim it. Direct mine inputs may reduce this lower bound.
                self.short_legs.ore_draw(inputs_used[i] + eaten + stock_sales[i] as f64 / 1000.);
            }
            if staple(&g.commodity_id) {
                let kcal = f64::from(g.unit_mass_kg) * energy(&g.commodity_id);
                food[0] += eaten * kcal;
                food[1] += q * kcal;
            }
            if essential(&g.commodity_id) {
                basic[0] += eaten * g.base_price_centimes as f64;
                basic[1] += q * g.base_price_centimes as f64;
            }
            if input_orders[i] > 0. {
                self.input_orders
                    .insert(g.commodity_id.clone(), input_orders[i]);
            }
            if inputs_used[i] > 0. {
                self.material_turnover.insert(g.commodity_id.clone(), inputs_used[i]);
            }
            // Private feeder receipts stay on the concession meter. Neither
            // those sales nor the isolated generation quote the public bus.
            let feeder = catalog.metered_power && g.commodity_id == "electricity_service";
            let [paid, open] = if feeder { [0.; 2] } else { self.funded_household_orders(&g.commodity_id) };
            // Checkout used these exact ticks. clear_price posts tomorrow's quote.
            let sold = paid + stock_sales[i] as f64 / 1000.;
            if sold > 0. { fills.push((i, row.ask_ticks() as f64 / PRICE_SCALE as f64, sold)); }
            // The rolling spot rate already buffers stock in previous[i].
            // A past sale cannot act as a fresh funded bid every day.
            let traded = sold + other_sales[i];
            let open_bids = open + (input_orders[i] - inputs_used[i]).max(0.)
                + self.export_bids.get(&g.commodity_id).copied().unwrap_or_default();
            let mut gap = material_gap[i].unwrap_or_default();
            // Only a currently funded shortage may respond to a physical
            // seller. Apply the same markup and bounds as local input costs.
            if open_bids > 0. && import_quotes[i] > row.unit_price() {
                gap = gap.max(1. - row.unit_price() / import_quotes[i]);
            }
            let mut quote = *row;
            quote.inventory += self.opening_oil_tonnes(&g.commodity_id);
            quote.produced = self.net_hub_output(&g.commodity_id, row.produced);
            if feeder {
                let generated = self.power.as_ref().and_then(|p| p.circuits.as_ref())
                    .map_or(0., |c| (c.residential_supply_milli_mwh + c.replacement_spill_kwh.unwrap_or(0)
                        + c.municipal_kwh()) as f64 / 1000.);
                quote.produced = (quote.produced - generated).max(0.);
                quote.inventory = 0.;
            }
            let coverage = self.seasonal.windows.get(&g.commodity_id)
                .map_or(g.target_stock_days, |(h,_)| g.target_stock_days.max(seasonal::grain_days(&g.commodity_id,*h)));
            quote.clear_price_for(g, traded, open_bids, previous[i], gap, coverage, open);
            row.price_centimes = quote.price_centimes;
            row.precise_price = quote.precise_price;
            if g.commodity_id == "kerosene" {
                if let Some(output) = &mut self.refinery_output {
                    output.close(row.produced);
                }
                if let Some(oil) = &mut self.lighting_oil {
                    oil.produced_tonnes = row.produced;
                    oil.stock_at_checkout_close_tonnes = quote.inventory;
                }
            }
            // Metered output/consumption and the price survive. Energy does not.
            if g.commodity_id == "electricity_service" {
                if let Some(power) = &mut self.power {
                    power.industrial_use_mwh = inputs_used[i];
                    if let Some(circuits) = &mut power.circuits {
                        circuits.industrial_order_mwh = input_orders[i].max(inputs_used[i]);
                        circuits.industrial_unfilled_mwh = (input_orders[i] - inputs_used[i]).max(0.);
                        circuits.workshop_use_mwh = self.internal_use.get(&g.commodity_id)
                            .map_or(0., |amounts| amounts[1]);
                    }
                    power.discarded_residential_mwh = row.inventory;
                    power.discarded_mwh = power.discarded_industrial_mwh + row.inventory;
                    if let Some(spill) = power.circuits.as_ref().and_then(|c| c.replacement_spill_kwh) {
                        power.discarded_mwh += spill as f64 / 1000.;
                    }
                }
                row.inventory = 0.;
            }
        }
        let fulfillment = |[bought, needed]: [f64; 2]| {
            if needed > 0. {
                (bought / needed).clamp(0., 1.)
            } else {
                1.
            }
        };
        self.nutrition += (fulfillment(food) - self.nutrition) / 10.;
        self.satisfaction += (fulfillment(basic) - self.satisfaction) / 10.;
        // The distributor retains its retail commission to finance freight and replenishment.
        let commission = spending * RETAIL_COMMISSION;
        self.sales = spending - commission;
        let mut reorder = 0;
        let bulk_oil = self.opening_oil_tonnes("kerosene");
        if let Some(accounts) = self.class_accounts.as_mut().filter(|a| a[0].unpaid_income.is_some()) {
            if let Some((incoming, available)) = replacement {
                // A gross sale is not profit. Protect one day of actually
                // funded purchases not already covered by stock, shipments
                // or posted wholesale cash. No shortfall means no retention.
                let mut needed = 0.;
                for (g, row) in goods.iter().zip(rows.iter()) {
                    if g.category == "local_service" || g.international_liquidity_units == 0
                        || g.unit_mass_kg == 0 { continue; }
                    let id = &g.commodity_id;
                    let [sold, pending] = self.funded_household.get(id).copied().unwrap_or_default();
                    let input = self.input_orders.get(id).copied().unwrap_or_default();
                    let spot = Self::visible_paid_rate(&self.paid_orders, id);
                    let transit = incoming.and_then(|lots| lots.get(id)).copied().unwrap_or_default();
                    let available_stock = if id == "kerosene" { row.inventory + bulk_oil } else { row.inventory };
                    needed += reorder_value(sold + pending + input + spot, available_stock, transit, row.unit_price());
                }
                let prior = accounts.iter().map(|a| a.unpaid_income.unwrap_or_default()).sum::<f64>();
                reorder = reorder_room(needed, available, self.sales, prior, wages);
            }
            let before = accounts.map(|a| a.unpaid_income.unwrap_or_default());
            withholding += accrue_retail_draw(accounts, pop.classes, &mut self.sales,
                wages + reorder as f64, pop.technology.tax);
            if let Some(minute) = work_minute {
                let delta = std::array::from_fn(|i| accounts[i].unpaid_income.unwrap_or_default() - before[i]);
                self.background_wages.accrue(minute, operating_income("retail_draw"), 0., delta)?;
            }
        }
        self.producer_cash += self.sales;
        self.reserve_upstream_orders(catalog, &processes, &material_orders, rows, &pop.resources, (pop.hours - plant_hours).max(0.));
        if let Some(circuits) = self.power.as_mut().and_then(|p| p.circuits.as_mut()) {
            // Reservations made after checkout are prospective, not failed
            // deliveries on the shift that just closed.
            circuits.next_industrial_order_mwh = self.input_orders.get("electricity_service").copied().unwrap_or_default()
                .max(self.material_turnover.get("electricity_service").copied().unwrap_or_default());
        }
        Ok((commission, withholding, reorder, lots, remaining_labor))
    }

    fn reserve_upstream_orders(
        &mut self, catalog: &MarketInputs, processes: &[Process], named: &BTreeMap<String, MaterialOrder>,
        rows: &[CommodityState], resources: &resources::ResourceDay, mut hours: f64,
    ) {
        let goods = &catalog.commodities;
        let mut requirements: Vec<_> = goods.iter().map(|good| {
            let [sold, pending] = self.funded_household_orders(&good.commodity_id);
            // Named plants have their own funded input orders. Do not feed yesterday's
            // aggregate workshop reservations back through the chain.
            let household = if catalog.separate_power_circuits && good.commodity_id == "electricity_service" { 0. }
                else { sold + pending };
            household + self.paid_order_rate(&good.commodity_id)
                + named.get(&good.commodity_id).map_or(0., |b| (b.ordered - b.taken).max(0.))
                + self.workshop_exports(&good.commodity_id)
        }).collect();
        let mut supplied = vec![0.; goods.len()];
        let mut reserved = vec![0.; goods.len()];
        let mut cash = self.producer_cash;
        // Carry newly cleared sales upstream before the next named shift.
        // These matched plans share one working-capital and labor budget.
        for process in processes.iter().rev().filter(|process| !process.inputs.is_empty()) {
            // The binding output can change from one day to the next.
            // One batch replenishes all co-products. Do not sum the runs
            // or pledge unsold co-products as working capital.
            let needed = |&(product, units): &(usize, f64)| {
                let daily = requirements[product];
                let gap = (daily * goods[product].target_stock_days.max(1.) - rows[product].inventory).max(0.);
                (daily.min(gap) - supplied[product]).max(0.) / units
            };
            let needs = process.outputs.iter().map(needed).fold(0., f64::max);
            if needs <= 0. || cash <= 0. || hours <= 0. { continue; }
            let materials = process.inputs.iter().map(|&(input, quantity)| quantity * rows[input].input_price()).sum::<f64>();
            let receipts = process.outputs.iter().map(|item| {
                let (output, quantity) = *item;
                quantity * rows[output].unit_price() * (needed(item) / needs)
            }).sum::<f64>();
            let wage = process.recipe.and_then(|recipe| self.workshop_hourly_wages.get(recipe))
                .map_or(0.72 * (receipts - materials).max(0.), |rate| rate * process.hours);
            let cost = materials + wage;
            if cost >= receipts { continue; }
            let mut batches = needs.min(hours / process.hours).min(cash / cost);
            if process.recipe == Some(SUGAR_REFINERY) {
                // Do not reserve coal for an unworkable future crop shift.
                batches = batches.min(resources.sugar_crop_capacity(
                    process.hours / SUGAR_CROP_TONNES,
                ) / SUGAR_CROP_TONNES);
            }
            hours -= batches * process.hours;
            cash -= batches * cost;
            for &(product, units) in &process.outputs { supplied[product] += batches * units; }
            for &(input, quantity) in &process.inputs {
                let order = batches * quantity;
                requirements[input] += order;
                reserved[input] += order;
            }
        }
        // Plans covered by inventory do not enter input_orders. Keep them
        // available to the same clearing before it solicits additional work.
        if let Some(room) = self.workshop_runs.as_mut().and_then(|r| r.room.as_deref_mut()) {
            let held = reserved.iter().copied().enumerate().filter(|&(i, q)| q > 0.
                && matches!(goods[i].commodity_id.as_str(), "iron_ore" | "pig_iron" | "coke" | "limestone"))
                .collect();
            room.planned = Some((hours, (self.producer_cash - cash).max(0.), held));
        }
        self.upstream_shelf_credit.clear();
        for ((good, stock), quantity) in goods.iter().zip(rows).zip(reserved) {
            // A reservation against our own remaining stock does not require a purchase.
            let shortage = quantity - stock.inventory;
            if shortage <= 0. { continue; }
            // The order book stores gross orders; its consumers subtract completed
            // material turnover once. Today's paid deliveries cannot erase a distinct
            // net reservation for the next shift.
            let taken = self.material_turnover.get(&good.commodity_id).copied().unwrap_or_default();
            let order = self.input_orders.entry(good.commodity_id.clone()).or_default();
            *order = order.max(taken + shortage);
            // Existing gross orders may already represent some or all of the
            // same plan. Restore only the missing distinction for a later
            // quote that nets physical inventory; never annualize this part.
            let published_open = *order - taken;
            let credit = (quantity - published_open).min(stock.inventory);
            if let Ok(receipt) = ShiftShelfReceipt::try_from([quantity, stock.inventory, published_open, credit]) {
                self.upstream_shelf_credit.insert(good.commodity_id.clone(), receipt);
            }
        }
    }

    fn produce(
        &mut self,
        catalog: &MarketInputs,
        processes: &[Process],
        pop: &LocalInputs,
        rows: &mut [CommodityState],
        household: &[f64],
        plant_hours: f64,
        plant_wages: f64,
        rations: &mut Rations,
        equipment: f64,
        held: &mut [BatchHold],
    ) -> (f64, Vec<f64>, Vec<f64>, Vec<Option<f64>>, resources::MineLots, (Vec<Option<f64>>,f64)) {
        let goods = &catalog.commodities;
        let country = &catalog.countries[&self.unit];
        // A state transfer removes shelf stock but does not pay a workshop
        // to replace it. Keep all paid export modes, including relief.
        let allocated = std::mem::take(&mut self.allocated_exports);
        let mut requirements: Vec<_> = household.iter().zip(rows.iter_mut()).zip(goods)
            .map(|((q, row), good)| q + (std::mem::take(&mut row.exports)
                - allocated.get(&good.commodity_id).copied().unwrap_or_default()).max(0.))
            .collect();
        // Merchants cannot quote mining output before a first lot exists.
        // Size a working lot from active district limits, not national GDP.
        // The export mines work to a longer shipping cycle than local mills.
        // Unsold stock stops further work. This is a production plan only:
        // margin, wages, joint labor, withdrawals and extraction still bind.
        // The first clearing establishes the district's actual wage bill.
        // Do not pre-empt current orders with a speculative opening purchase.
        let float = if self.worked_hours > 0. {
            (self.producer_cash - plant_wages).max(0.)
        } else { 0. };
        for &(product, resource, fraction, _) in WORKSHOPS {
            if fraction == 0. { continue; }
            let i = catalog.indexes[product];
            // A deposit cannot commission a speculative batch on a missing line.
            if matches!(product, "coke" | "pig_iron" | "steel")
                && !processes.iter().any(|p| p.outputs[0].0 == i) { continue; }
            let (share, days) = match product {
                "nitrates" => (0.15, 30.),
                "sulfur" | "phosphate_guano" => (0.03, 14.),
                "natural_rubber" => (0.01, 30.),
                // A furnace charge and the following steel heat tie up
                // more working capital than unprocessed ore (model estimate).
                "pig_iron" | "steel" => (0.02, 7.),
                _ => (0.01, 7.),
            };
            // Only the ore pit's own replenishment scales with reachable
            // output. A furnace can still work from its existing feedstock.
            let shipment = if product == "iron_ore" {
                processes.iter().find(|p| p.primary_hours(i).is_some())
                    .and_then(|p| p.collection_product(goods, &pop.resources))
            } else { None };
            let mut supply = pop.resources.local_primary_capacity(catalog.indexes[resource], 1., shipment);
            // Do not commission speculative sawmilling or coking against
            // fuel and timber needed for local delivery. The full recipe
            // still governs withdrawal and orders from actual customers.
            if matches!(resource, "coal" | "timber") {
                let j = catalog.indexes[resource];
                supply = supply.min((rows[j].inventory - requirements[j]).max(0.));
            }
            // Furnaces can also work at the fuel end of the route. Size
            // the indicative shift from a week's actual feedstock, using
            // the catalogue charge. No delivery is assumed in execution.
            if matches!(product, "pig_iron" | "steel") {
                let feed = if product == "pig_iron" { "coke" } else { "pig_iron" };
                let j = catalog.indexes[feed];
                let spare = (rows[j].inventory - requirements[j]).max(0.);
                if let Some(process) = processes.iter().find(|p| p.outputs[0].0 == i) {
                    if let Some(&(_, input)) = process.inputs.iter().find(|&&(k, _)| k == j) {
                        let output = spare / days * process.outputs[0].1 / input;
                        supply = supply.max(output / fraction);
                    }
                }
            }
            let shift = (supply * fraction).min(share * float / rows[i].unit_price());
            let room = (shift * days - rows[i].inventory).max(0.);
            requirements[i] = requirements[i].max(shift.min(room));
        }
        // At-origin and paid-in-transit lots cannot be bought or fed into a
        // recipe, but they already count towards its stock replenishment goal.
        let pending = self.short_legs.pending_replenishment(catalog, &pop.resources);
        let mut resources = pop.resources.clone();
        // Consume once. Existing household, workshop and independent
        // district plans go through their original buffer calculation.
        let collection = self.rubber_collection_bid.take().map_or(0., |(_, units)| units);
        let mut ordinary_rubber = None;
        let mut plans = vec![(0., 0.); processes.len()];
        let mut material_gap = vec![None::<f64>; goods.len()];
        let mut labor = 0.;
        let mut payroll = 0.;
        // Work backwards from retail and intermediate orders before allocating scarce hours.
        for (process, plan) in processes.iter().zip(&mut plans).rev() {
            let (i, _) = process.outputs[0];
            let g = &goods[i];
            // Geological availability is entirely district-local. Historical
            // national output of a mineral is not a limit on its workers' efficiency.
            let productivity = if process.recipe == Some(SUGAR_REFINERY) {
                (country.agriculture as f64 / 100.).clamp(0.05, 2.2)
                    .min((country.industry as f64 / 100.).clamp(0.03, 2.4))
            } else if process.inputs.is_empty()
                && matches!(g.category.as_str(), "mineral_raw" | "energy_raw")
            {
                (country.industry as f64 / 100.).max(0.03)
            } else if g.commodity_id == "timber" || process.inputs.is_empty()
                && matches!(process.recipe, Some("farm_livestock" | "fishery")) {
                // Milking and inshore landings are primary work. The retail
                // category "processed food" is not a local factory prerequisite.
                (country.agriculture as f64 / 100.).max(0.05)
            } else {
                country.production_factor(g)
            };
            let capacity = if process.inputs.is_empty() { productivity }
                else { productivity * (1. + pop.technology.industry_crisis) };
            if capacity <= 0. {
                continue;
            }
            let value = |items: &[(usize, f64)], current: bool| {
                items
                    .iter()
                    .map(|&(j, q)| {
                        q * if current {
                            rows[j].unit_price()
                        } else {
                            goods[j].base_price_centimes as f64
                        }
                    })
                    .sum::<f64>()
            };
            let revenue = value(&process.outputs, true);
            let cost = value(&process.inputs, true);
            // A stopped line has no realized costs. Quote its actual recipe
            // before the margin gate, valuing all co-products together.
            // Use the least costly route when recipes share an output.
            let gap = if cost > revenue && cost.is_finite() { (cost - revenue) / cost } else { 0. };
            for &(output, _) in &process.outputs {
                let best = material_gap[output].get_or_insert(gap);
                *best = best.min(gap);
            }
            let reference = value(&process.outputs, false);
            let standard_margin = (reference - value(&process.inputs, false)).max(reference * 0.1);
            let margin = ((revenue - cost) / standard_margin).max(0.);
            // Inventories clear gradually. Smoothed spot prices move jobs among profitable lines.
            // Scale the replacement plan before subtracting named farm deliveries.
            // Physical district caps, labor and cash still bind independently.
            let product = process.collection_product(goods, &resources);
            let harvest = if process.recipe == Some(SUGAR_REFINERY) {
                resources.harvest_factor(resources::ResourceKey::SugarCrop, None)
            } else if process.inputs.is_empty() && !matches!(product, Some("coal" | "iron_ore")) {
                resources.harvest_factor(resources::ResourceKey::Commodity(process.resource(catalog).0), product)
            } else { 1. };
            let orders = process
                .outputs
                .iter()
                .map(|&(j, qty)| {
                    let buffer = (goods[j].target_stock_days.max(1.) * requirements[j]).max(self.reserve_shelf(&goods[j].commodity_id));
                    let coverage = if buffer > 0. {
                        (rows[j].inventory + self.opening_oil_tonnes(&goods[j].commodity_id)) / buffer
                    } else {
                        1.
                    };
                    // A named plant has already delivered into this shelf.
                    (requirements[j] * harvest * (1.25 - 0.25 * coverage).clamp(0., 1.25)
                        - rows[j].produced).max(0.) / qty
                })
                .fold(0., f64::max);
            // Capacity already determines hours per batch. Multiplying the
            // order by it again idles labor even on an empty shelf. Refill at
            // the daily replacement rate and use margin for buffer stock only.
            let mut batches = if margin > 0. {
                orders * (1. + 0.25 * (margin.sqrt() - 1.).clamp(-1., 1.))
            } else { 0. };
            // A funded capital request has no inventory horizon. Named
            // deliveries are already on the shelf and cargo was netted
            // before the shift. The same recipe, hours and material gates
            // remain in force and other buyers still share the output.
            let machines = if equipment > 0. && margin > 0. && g.commodity_id == "machinery" {
                (equipment - rows[i].inventory).max(0.) / process.outputs[0].1
            } else { 0. };
            batches = batches.max(machines);
            if process.outputs.len() > 1 && batches > 0. {
                let replacement = process.inputs.iter().map(|&(i, q)| q * rows[i].input_price()).sum::<f64>();
                let payroll = 0.72 * (revenue - cost).max(0.);
                batches = batches.min(joint_limit(process.outputs.iter().map(|&(i, units)| {
                    let good = &goods[i];
                    // Include same-shift requirements passed back from later
                    // recipes (e.g. hides for tanners, livestock for butchers).
                    // Cash and physical inputs are still checked at execution;
                    // a second copy of yesterday's order is not added.
                    let downstream = (requirements[i] - household[i]).max(0.);
                    let demand = requirements[i].min(self.funded_daily_orders(&good.commodity_id)
                        .max(downstream) + self.workshop_exports(&good.commodity_id));
                    (units, rows[i].unit_price(), rows[i].inventory + self.opening_oil_tonnes(&good.commodity_id),
                        good.target_stock_days.max(1.) * demand)
                }), replacement + payroll));
            }
            if g.category != "local_service" {
                // Primary crops and processed goods share the same finite
                // warehouse target. Do not pay to fill it a second time.
                let remaining = process.outputs.iter().map(|&(j, qty)| {
                    // Fractional workshops share the shelf with named plants.
                    // Avoid replenishing months of equipment after one order.
                    // A pit can dispatch its existing coal before paying for
                    // another week of unsold output. Keep forward purchases
                    // and actual export withdrawals in requirements.
                    let id = goods[j].commodity_id.as_str();
                    // Unfilled furnace plans can recur when a co-input is
                    // missing. Do not mine sixty days of ore against them.
                    let days = if market_production::industrial_buffer(id) {
                        7.
                    } else { goods[j].target_stock_days.max(1.) };
                    // Caloric crops also supply on-farm meals before the cart
                    // arrives. Do not close those harvest shifts on a haulage quote.
                    let inbound = if staple(id) { 0. } else { pending[j] };
                    ((days * requirements[j]).max(self.reserve_shelf(id)) - rows[j].inventory
                        - self.opening_oil_tonnes(id) - inbound).max(0.) / qty
                }).fold(0., f64::max);
                batches = batches.min(remaining.max(machines));
            }
            if catalog.industry_susu && collection > 0. && margin > 0.
                && process.inputs.is_empty() && g.commodity_id == "natural_rubber" {
                if catalog.industry_rubber_haul { ordinary_rubber = Some(batches); }
                batches += collection / process.outputs[0].1;
            }
            if process.recipe == Some(SUGAR_REFINERY) {
                batches = batches.min(resources.sugar_crop_capacity(
                    process.hours / (capacity * SUGAR_CROP_TONNES),
                ) / SUGAR_CROP_TONNES);
            } else if process.inputs.is_empty() {
                let (primary, units) = process.resource(catalog);
                batches = batches.min(
                    resources.local_primary_capacity(primary, process.hours / (capacity * units), product) / units,
                );
            }
            let hours = batches * process.hours / capacity;
            *plan = (batches, hours);
            labor += hours;
            payroll += 0.72 * batches * (revenue - cost).max(0.);
            for &(j, q) in &process.inputs {
                requirements[j] += batches * q;
            }
        }
        payroll += self.farm.allocate(catalog, &self.unit, pop, rows, processes, &mut plans,
            &requirements, self.nutrition, rations);
        let labor_share = if labor > 0. {
            ((pop.hours - plant_hours).max(0.) / labor).min(1.)
        } else {
            0.
        };
        let share = if payroll > 0. {
            labor_share.min((self.producer_cash - plant_wages).max(0.) / payroll)
        } else {
            labor_share
        };
        let mut input_orders = vec![0.; goods.len()];
        let mut inputs_used = vec![0.; goods.len()];
        self.worked_hours = plant_hours;
        self.plant_hours = plant_hours;
        self.paid_workshop_hours = 0.;
        let mut wages = 0.;
        // A recipe blocked by stock or district limits leaves part of its
        // payroll and shift unused. Offer the remaining hours and cash once
        // to the unstarted fraction of the same plans, in production order.
        let mut finished = vec![0.; plans.len()];
        for retry in [false, true] {
            let fraction = if retry { 1. - share } else { share };
            if fraction <= 0. && !retry { continue; }
            for ((process, &(batches, hours)), completed) in processes.iter().zip(&plans).zip(&mut finished) {
                if batches <= 0. {
                    continue;
                }
                // A mineral's grade and kg rounding can leave an unfunded
                // fraction even at share=1. Retry only the unfilled quantity.
                let mut actual = if retry && process.inputs.is_empty()
                    && resources.is_mineral(process.resource(catalog).0) {
                    (batches - *completed).max(0.)
                } else { batches * fraction };
                if actual <= 0. { continue; }
                for &(i, q) in &process.inputs {
                    if !retry { input_orders[i] += batches * share * q; }
                    actual = actual.min(rows[i].inventory / q);
                }
                if retry {
                    // Failed kits have no claim on unspent wages or hours.
                    // Recheck both constraints as each feasible line draws.
                    let value = |items: &[(usize, f64)]| items.iter()
                        .map(|&(i, q)| q * rows[i].unit_price()).sum::<f64>();
                    let rate = 0.72 * (value(&process.outputs) - value(&process.inputs)).max(0.);
                    actual = actual.min((pop.hours - self.worked_hours).max(0.) * batches / hours);
                    if rate > 0. {
                        let own = match process.outputs.as_slice() {
                            [(i, units)] if process.inputs.is_empty()
                                && goods[*i].category == "agricultural_food" && staple(&goods[*i].commodity_id)
                                => rations.needs[*i] / units,
                            _ => 0.,
                        };
                        actual = actual.min(own + (self.producer_cash - plant_wages - wages).max(0.) / rate);
                    }
                }
                let mut lift_value = 0.;
                #[cfg(test)]
                let mut lift_inputs = Vec::new();
                let mut worked = hours * actual / batches;
                if process.recipe == Some(SUGAR_REFINERY) {
                    // Apply after stock/payroll/shift gates, before either side
                    // of the warehouse transaction. No cane is cut for a lot
                    // the steam mill cannot run, and each district hour/tonne
                    // committed here is unavailable to a second batch.
                    let crop = resources.harvest_sugar_crop_for_mill(
                        actual * SUGAR_CROP_TONNES,
                        hours / (batches * SUGAR_CROP_TONNES),
                    );
                    actual = actual.min(crop / SUGAR_CROP_TONNES);
                    worked = hours * actual / batches;
                } else if process.inputs.is_empty() {
                    let (primary, units) = process.resource(catalog);
                    let rate = hours / (batches * units);
                    let product = process.collection_product(goods, &resources);
                    if resources.is_mineral(primary) || matches!(product, Some("coal" | "iron_ore")) {
                        let budget = if retry { (pop.hours - self.worked_hours).max(0.) } else { worked };
                        let ids = [catalog.indexes["coal"], catalog.indexes["machinery"]];
                        let supplies = ids.map(|i| rows[i].inventory.max(0.));
                        // The working copy shares the opening catchment. Check each
                        // draw again as other shifts can exhaust the connected pit.
                        let (extracted, used, spent) = resources.extract_equipped_matching(
                            primary, actual * units, rate,
                            |id| product.is_none_or(|p| pop.resources.collection_leg(id, p).is_some()),
                            budget, supplies);
                        for (i, q) in ids.into_iter().zip(spent) {
                            inputs_used[i] += q;
                            input_orders[i] += q;
                            lift_value += rows[i].unit_price() * q;
                            let stock = rows[i].inventory;
                            #[cfg(test)]
                            if q > 0. {
                                let good = &goods[i].commodity_id;
                                split::mutation(None, good, Kind::Industry, q, stock);
                                split::clamp(good, stock, q, (q - stock).max(0.));
                                lift_inputs.push((good.clone(), q));
                            }
                            rows[i].inventory = (stock - q).max(0.);
                        }
                        actual = extracted / units;
                        worked = used;
                    } else {
                        let (draw, saved) = if let Some(ordinary) = ordinary_rubber
                            .filter(|_| goods[primary].commodity_id == "natural_rubber") {
                            (resources.extract_rubber_order(primary, actual * units, rate,
                                (ordinary - *completed).max(0.) * units), 0.)
                        } else {
                            resources.local_primary_shift(primary, actual * units, rate, product)
                        };
                        actual = draw / units;
                        worked = (hours * actual / batches - saved).max(0.);
                    }
                }
                let mut added_value = 0.;
                let mut materials = lift_value;
                for &(i, q) in &process.inputs {
                    // The second pass posts only extra material actually withdrawn.
                    if retry { input_orders[i] += (*completed + actual - batches * share).max(0.) * q; }
                    inputs_used[i] += actual * q;
                    #[cfg(test)]
                    {
                        let stock = rows[i].inventory;
                        split::mutation(None, &goods[i].commodity_id, Kind::Industry, actual * q, stock);
                        split::clamp(&goods[i].commodity_id, stock, actual * q,
                            (actual * q - stock).max(0.));
                    }
                    rows[i].inventory = (rows[i].inventory - actual * q).max(0.);
                    materials += actual * q * rows[i].unit_price();
                }
                for &(i, q) in &process.outputs {
                    let output = actual * q;
                    #[cfg(test)]
                    let retained = if process.inputs.is_empty()
                        && goods[i].category == "agricultural_food" && staple(&goods[i].commodity_id)
                    { output.min(rations.needs[i]) } else { 0. };
                    let saleable = if process.inputs.is_empty()
                        && goods[i].category == "agricultural_food" && staple(&goods[i].commodity_id) {
                        let remaining = rations.harvest(i, output);
                        let id = goods[i].commodity_id.as_str();
                        let farmer_meal = rations.eaten[i] + rations.needs[i];
                        let domestic = pop.basket.get(id).copied().unwrap_or_default();
                        // Only the unincorporated farm's own surplus goes into its
                        // pantry. Keep today's other meals and contracted lots on sale.
                        let leave = (domestic - farmer_meal).max(0.)
                            + self.workshop_exports(id);
                        let kept = self.seasonal.keep_harvest(id,remaining,rows[i].inventory,
                            leave,pop.classes[SMALLHOLDER],farmer_meal);
                        let reserves = &mut self.seasonal;
                        resources.record_field_harvest(i,output,kept,&mut self.farm_fields,
                            |d,day,wet| reserves.dry_retained(id,d,day,wet));
                        remaining - kept
                    } else { output };
                    #[cfg(test)]
                    if split::recording() && output > 0. {
                        let good = &goods[i].commodity_id;
                        split::line(None, process.recipe.unwrap_or("generic"), good, output,
                            worked,
                            process.inputs.iter().map(|&(j, n)| (goods[j].commodity_id.clone(), actual * n))
                                .chain(lift_inputs.iter().cloned()),
                            process.recipe.is_none());
                        split::post(None, good, Kind::Household, retained);
                        split::rounding(None, good, output, -retained, 0.);
                    }
                    if saleable > 0. && !process.inputs.is_empty() {
                        if let (Some(runs), Some(recipe)) = (&mut self.workshop_runs, process.recipe) {
                            runs.products.insert((recipe, i));
                            if runs.metals && matches!(recipe, "steelworks" | "blast_furnace")
                                && process.outputs.len() == 1 && worked > 0.
                                && catalog.processes.iter().any(|p| p.recipe == Some(recipe)
                                    && p.inputs == process.inputs && p.outputs == process.outputs) {
                                let payroll = 0.72 * (saleable * rows[i].unit_price() - materials).max(0.);
                                let room = runs.room.get_or_insert_with(Default::default);
                                room.rates.insert(i, (worked / saleable, payroll / saleable));
                            }
                        }
                    }
                    if process.inputs.is_empty() && resources.short_legs_active()
                        && goods[i].unit_mass_kg>0 && saleable>0. && !resources.last_draw.is_empty() {
                        #[cfg(test)]
                        split::post(None,&goods[i].commodity_id,Kind::TransferOut,saleable);
                        *self.off_market_output.entry(goods[i].commodity_id.clone()).or_default() += saleable;
                        let total:f64=resources.last_draw.iter().map(|p|p.1).sum();
                        let mut left=saleable;
                        for (n,&(id,draw)) in resources.last_draw.iter().enumerate() {
                            let units=if n+1==resources.last_draw.len() {left} else {(saleable*(draw/total)).min(left)};
                            self.short_legs.add(id,&goods[i].commodity_id,units);
                            if catalog.industry_ore_origin && goods[i].commodity_id == "iron_ore"
                                && resources.is_mineral(i) {
                                self.short_legs.record_extraction(id, units.min(draw));
                            }
                            left-=units;
                        }
                    } else {
                        #[cfg(test)]
                        split::rounding(None, &goods[i].commodity_id, rows[i].inventory,saleable,0.);
                        let before = rows[i].inventory;
                        let hold = if saleable > 0. && !process.inputs.is_empty()
                            && goods[i].category != "local_service" && goods[i].commodity_id != "electricity_service" {
                            held.iter_mut().find(|h| h.index == i)
                        } else { None };
                        let protected = hold.as_ref().map_or(0., |h| h.units);
                        if before == 0. && protected == 0. && saleable > 0. && worked > 0. && !process.inputs.is_empty()
                            && matches!((process.recipe, goods[i].commodity_id.as_str()), (Some("machine_works"), "machinery") | (Some("railway_works"), "railway_equipment")) {
                            rows[i].manufactured_here = true;
                        }
                        rows[i].add_output_with_hold(saleable, protected);
                        // Both passes share the opening hold. Only this workshop's
                        // shelf increment can fill the gap before the next recipe.
                        if let Some(hold) = hold {
                            let added = (rows[i].inventory - before).min(saleable);
                            hold.reserve(&mut rows[i], added, &goods[i].commodity_id);
                        }
                    }
                    rows[i].produced += output;
                    if process.recipe == Some("oil_refinery") && goods[i].commodity_id == "kerosene" {
                        if let Some(book) = &mut self.refinery_output {
                            book.anonymous_tonnes += output;
                        }
                    }
                    added_value += saleable * rows[i].unit_price();
                }
                self.worked_hours += worked;
                let payroll = 0.72 * (added_value - materials).max(0.);
                wages += payroll;
                if payroll > 0. { self.paid_workshop_hours += worked; }
                let product = &goods[process.outputs[0].0];
                let kind = if process.inputs.is_empty() { resource_kind(&product.category) }
                    else { WorkKind::Workshop };
                let before_crop = self.farm.earnings;
                if process.inputs.is_empty() {
                    self.farm.harvest_pay(&product.commodity_id, hours, worked, payroll);
                }
                track_shift(&mut self.background_shifts, kind,
                    process.recipe.unwrap_or(&product.commodity_id), worked, payroll, self.farm.earnings - before_crop);
                if let Some(recipe) = process.recipe.filter(|_| *completed == 0. && worked > 0. && payroll > 0.) {
                    let observed = payroll / worked;
                    self.workshop_hourly_wages.entry(recipe.into())
                        .and_modify(|rate| *rate = (3. * *rate + observed) / 4.)
                        .or_insert(observed);
                }
                *completed += actual;
            }
        }
        // A missing co-input can prevent a whole batch. Net the idle inputs
        // against the warehouse once across all recipes, after withdrawals.
        for ((order, &used), stock) in input_orders.iter_mut().zip(&inputs_used).zip(rows.iter()) {
            *order = used + (*order - used - stock.inventory).max(0.);
        }
        // Use the depleted district ledger, not the opening headcount. Both
        // loading and unloading draw from the same observed handling capacity.
        self.short_legs.rubber_room = None;
        if catalog.industry_rubber_haul && pop.hours > self.worked_hours
            && self.short_legs.remaining_dock > 0. {
            if let Some(&i) = catalog.indexes.get("natural_rubber") {
                let rate = WORKSHOPS.iter().find(|w| w.0 == "natural_rubber").unwrap().3
                    / country.production_factor(&goods[i]);
                let room = (self.short_legs.remaining_dock / 2.).min(1.);
                let spare = resources.rubber_collection(i, rate, room, true,
                    Some(pop.hours - self.worked_hours));
                if spare.0 >= catalog.rubber_draw_minimum() { self.short_legs.rubber_room = Some(spare); }
            }
        }
        (wages, input_orders, inputs_used, material_gap, resources.mine_lots(), resources.take_labor())
    }

    fn close_retail_income(&mut self, ledger: &mut Ledger, center: &str, market: &str, minute: i64) -> io::Result<()> {
        self.background_wages.compact(minute)?;
        let accounts = self.class_accounts.as_mut().unwrap();
        if accounts.iter().all(|a| a.spending == 0.) { return Ok(()); }
        let due = accounts.map(|a| a.unpaid_income.unwrap_or_default().floor().min(MAX_AMOUNT as f64) as i64);
        let paid = ledger.settle_retail_workers(center,market,minute,due,|p|self.background_wages.preview_split(p))?;
        let named=self.background_wages.accept_posted(ledger, center, minute, WageWindow::Retail, paid)?;
        for ((account, gross),person) in accounts.iter_mut().zip(paid).zip(named) {
            if gross>0 {*account.unpaid_income.as_mut().unwrap()-=gross as f64;}
            let credit=gross-person;
            if credit == 0 { continue; }
            account.cash += credit as f64;
            account.closing_income = Some(credit);
            account.income += credit as f64;
            self.income += credit as f64;
        }
        self.household_cash = accounts.iter().map(|a| a.cash).sum();
        Ok(())
    }

    #[cfg(test)]
    fn settle_class_purchases(
        &mut self,
        goods: &[Commodity],
        rows: &mut [CommodityState],
        needs: &[f64],
        smallholder_needs: Option<&[f64]>,
        shares: [f64; 5],
        reserved: [f64; 5],
        wages: f64,
        proprietor_income: f64,
        checkout: Option<Checkout<'_>>,
    ) -> io::Result<(Vec<f64>, Vec<f64>, f64)> {
        let old = self.seasonal.clone();
        match self.checkout_with_reserves(goods, rows, needs, smallholder_needs, shares,
            reserved, wages, proprietor_income, checkout, false, false, false, false) {
            Ok((demand,eaten,spent,_)) => Ok((demand,eaten,spent)),
            Err(error) => { self.seasonal = old; Err(error) }
        }
    }

    fn checkout_with_reserves(
        &mut self,
        goods: &[Commodity],
        rows: &mut [CommodityState],
        needs: &[f64],
        smallholder_needs: Option<&[f64]>,
        shares: [f64; 5],
        reserved: [f64; 5],
        wages: f64,
        proprietor_income: f64,
        checkout: Option<Checkout<'_>>,
        defer_lamp_reserve: bool,
        score_lamp_use: bool,
        retain_lamp_ticket: bool,
        protect_lamp_wallet: bool,
    ) -> io::Result<(Vec<f64>, Vec<f64>, f64, Vec<u64>)> {
        let wallets = match &checkout {
            Some(Checkout::Planned { ledger, center, minute, .. }) =>
                Some(ledger.household_wallets(center, *minute)?),
            #[cfg(test)]
            Some(Checkout::Direct { ledger, center, minute, .. }) =>
                Some(ledger.household_wallets(center, *minute)?),
            None => None,
        };
        let mut accounts = self.class_accounts.unwrap_or_else(|| shares.map(|share|
            ClassAccount { cash: share * self.household_cash, ..Default::default() }));
        // The smallholders supplied the diverted labor. Assign only their
        // realized part of existing payroll, with the usual cash/claims split.
        let crop_pay = self.farm.earnings.min(wages);
        let mut claims = earned_shares(shares, wages - crop_pay, proprietor_income);
        claims[SMALLHOLDER] += crop_pay;
        let claimed: f64 = claims.iter().sum();
        for (c, a) in accounts.iter_mut().enumerate() {
            let accrued = if claimed > 0. {
                self.income * claims[c] / claimed
            } else {
                0.
            };
            // Accrued work determines the next producer claim. Only posted
            // money can pay for goods in a live market, including on day one.
            if let Some(w) = &wallets {
                let due = a.unpaid_income.unwrap_or(a.income);
                a.unpaid_income = Some((due - w[c].producer_income as f64).max(0.) + accrued);
                a.income = w[c].income as f64 + a.closing_income.take().unwrap_or(0) as f64;
                // Keep pre-ledger passengers' frozen shares representable
                // until arrival. They never enter the available amount below.
                a.cash = (w[c].cash as f64).max(reserved[c]);
            } else {
                if a.unpaid_income.is_some() { return Err(invalid("live households require a ledger")); }
                a.income = accrued;
                a.cash += accrued;
            }
            a.spending = 0.;
            a.mirrored_after_retail = 0;
        }
        let available = |c: usize| {
            let liquid = wallets.as_ref().map_or(accounts[c].cash, |w| w[c].available as f64);
            (liquid - reserved[c]).max(0.)
        };
        let mut pantry_meals = vec![0.; goods.len()];
        let mut class_use = vec![[[0.; 2]; 5]; goods.len()];
        let mut lamp = self.lighting_oil.as_mut().and_then(|oil| oil.household_oil.as_deref_mut());
        if let Some(book) = lamp.as_mut() {
            book.opening_tonnes = self.seasonal.pantry.get("kerosene").copied().unwrap_or_default();
        }
        let connected = self.power.as_deref().and_then(LocalPowerSettlement::residential_shares);
        let mut class_needs = std::array::from_fn::<_, 5, _>(|c| {
            let mut basket: Vec<_> = match smallholder_needs {
                Some(residual) if c == SMALLHOLDER => residual.to_vec(),
                _ => needs.iter().map(|q| q * shares[c]).collect(),
            };
            for (i,g) in goods.iter().enumerate() {
                if g.commodity_id == "electricity_service" {
                    if let Some(served) = connected { basket[i] = needs[i] * served[c]; }
                }
                // Lamp stocks offset the scaled target below, not the base basket.
                if g.commodity_id == "kerosene" { continue; }
                let eaten = self.seasonal.draw(&g.commodity_id, c, basket[i], rows[i].inventory * shares[c], available(c), rows[i].unit_price());
                basket[i] -= eaten;
                pantry_meals[i] += eaten;
                class_use[i][c] = [eaten, eaten];
            }
            let shelf: Vec<_> = rows.iter().map(|r| r.inventory * shares[c]).collect();
            affordable_staples(goods, rows, &mut basket, &shelf, available(c));
            basket
        });
        // The old native market stores doubles. Quantize once at this boundary;
        // all new demand, budgets, stock allocation and payments are integer.
        // Keep existing sub-centime / sub-milli residues in their original owner.
        use crate::formal_household::demand::{self, Account, Good, Tier};
        let quantize = |value: f64| value.floor().clamp(0., MAX_AMOUNT as f64) as u64;
        let mut fixed_goods: Vec<_> = goods.iter().zip(rows.iter()).map(|(g, r)| Good {
            // A non-storable household utility competes for the ordinary
            // discretionary wallet. Only a listed local need can place an order.
            tier: if g.category == "local_service" { Tier::Ordinary }
                else { demand::tier(&g.commodity_id).unwrap_or(Tier::Affluent) },
            staple: staple(&g.commodity_id),
            price: r.ask_ticks() as u64,
            reference_price: (g.base_price_centimes.max(1) * PRICE_SCALE) as u64,
        }).collect();
        let mut remainders: Vec<_> = goods.iter().map(|g|
            self.household_remainders.get(&g.commodity_id).copied().unwrap_or_default()
        ).collect();
        let mut stock: Vec<_> = rows.iter().map(|r| quantize(r.inventory * 1000.)).collect();
        // Quote available oil once. A budget alone cannot draw a case.
        let oil_offer = self.shanghai_oil.as_ref().filter(|_| wallets.is_some()).and_then(|lot| {
            let i = goods.iter().position(|g| g.commodity_id == "kerosene")?;
            let shelf = stock[i];
            stock[i] = shelf.saturating_add(quantize(lot.kg()));
            Some((i, shelf))
        });
        let mut fixed_accounts = std::array::from_fn(|c| Account {
            cash: quantize(available(c)),
            income: quantize(accounts[c].income),
            spending: 0,
        });
        let mut retail = Vec::new();
        let day = match &checkout {
            Some(Checkout::Planned { minute, .. }) => *minute / crate::formal_clock::MINUTES_PER_DAY,
            _ => 0,
        };
        if !self.meal_bids.is_empty() {
            retail.resize(goods.len(), 0u64);
            let mut shelf: Vec<_> = goods.iter().enumerate().filter_map(|(i, g)|
                (stock[i] > 0 && crate::formal_livelihood::counts_as_food(&g.commodity_id))
                    .then_some((fixed_goods[i].price, &g.commodity_id, i))).collect();
            shelf.sort_unstable();
            for (mut needed, mut cash) in self.meal_bids.drain(..) {
                for &(ticks, _, i) in &shelf {
                    let affordable = demand::mul_div(cash, 1000 * PRICE_SCALE as u64, ticks);
                    let q = needed.min(affordable).min(stock[i] - retail[i]);
                    retail[i] += q;
                    needed -= q;
                    cash -= demand::precise_expense(q, ticks);
                    if needed == 0 || cash == 0 { break; }
                }
            }
        }
        // Only funded households can draw on the sealed counter. Meal
        // reservations above were bounded by the ordinary shelf alone.
        let counter=self.frozen.as_ref().map(|p|p.available(day)).filter(|&q|q>0)
            .and_then(|q|goods.iter().position(|g|g.commodity_id=="meat").map(|i|(i,q)));
        if let Some((i,q))=counter {stock[i]+=q;}
        let mut service = self.power.as_ref().and_then(|power| {
            let circuits = power.circuits.as_ref()?;
            let i = goods.iter().position(|g| g.commodity_id == "electricity_service")?;
            let mut budget = demand::ServiceBudget::power(i, power.residential_connection_limit, circuits.basket_people);
            if let Some(served) = power.residential_people_by_class {
                budget.restrict_to(served, shares);
            }
            if let Some(line) = &circuits.contract {
                if let Some(carry) = line.carry { remainders[i] = carry; }
                budget.signed = Some(line.signed_kwh);
                budget.prepayment = line.receipt.as_ref().and_then(|r| r.prepayment);
                budget.limits = circuits.residential_budget_centimes_by_class;
                budget.available = circuits.discretionary_centimes_by_class;
                if line.retail_ticks_per_mwh > 0 { fixed_goods[i].price = line.retail_ticks_per_mwh; }
                // The signed amount is already integral kWh. Do not lose
                // the last kWh to a binary MWh round trip.
                stock[i] = circuits.residential_supply_milli_mwh.max(0) as u64;
            }
            Some(budget)
        });
        let contract = service.as_ref().and_then(|s| s.signed.map(|signed| (s.index, signed)));
        let lamp_need = |c: usize, base: f64, tier| accounts[c].lamp_need(c, base, tier);
        let mut choice = lamp.as_ref().filter(|book| wallets.is_some()
            && (book.alternative.is_some() || defer_lamp_reserve)).and_then(|book| {
            let k = goods.iter().position(|g| g.commodity_id == "kerosene")?;
            let v = goods.iter().position(|g| g.commodity_id == "vegetable_oil")?;
            // A split order can be for kerosene alone. Zero substitute
            // entitlement leaves all edible oil with its original buyers.
            let burn_limit = if book.alternative.is_none() { [0; 5] } else { std::array::from_fn(|c| {
                let need = lamp_need(c, class_needs[c][k], fixed_goods[k].tier);
                quantize((need - book.opening_tonnes[c]).max(0.) * 1000.)
            }) };
            let receipt = demand::LampReceipt {
                outstanding_industrial_kg: book.alternative.as_ref().map_or(0, |r| r.outstanding_industrial_kg),
                ..Default::default()
            };
            // Preview only. The actual wallet quote below advances carry once.
            // An indivisible kg can outlast today's burn; vegetable oil cannot.
            let daily_limit = defer_lamp_reserve.then(|| std::array::from_fn(|c| {
                let mut prior = remainders[k][c];
                let need = lamp_need(c, class_needs[c][k], fixed_goods[k].tier);
                carryover::order(&mut prior, (need - book.opening_tonnes[c]).max(0.), demand::BP)
            }));
            Some(demand::LampBid { kerosene: k, vegetable: v, burn_limit, receipt, daily_limit,
                pending_wallet_centimes: (protect_lamp_wallet && retain_lamp_ticket).then_some([0; 5]) })
        });
        let split_lamp_order = choice.as_ref().is_some_and(|bid| bid.daily_limit.is_some());
        let (purchases, basic) = demand::settle_with_lamps(&fixed_goods, &mut stock, &mut fixed_accounts, &retail, day as u64, service.as_mut(), choice.as_mut(),
            |i, c, factor| {
                if let Some((_, signed)) = contract.filter(|(index, _)| *index == i) {
                    class_use[i][c][0] += signed[c] as f64 / 1000.;
                    return 0;
                }
                let tier = fixed_goods[i].tier;
                let scale = accounts[c].living.scale(tier, factor);
                let base = class_needs[c][i];
                let q = if let Some(book) = lamp.as_mut().filter(|_| goods[i].commodity_id == "kerosene") {
                    // Preference and habits affect lamp use. Cash and prices
                    // affect the purchase target, including multi-day lots.
                    let need = lamp_need(c, base, tier);
                    book.lighting_need_tonnes[c] = need;
                    let held = book.opening_tonnes[c];
                    class_needs[c][i] = (need - held).max(0.);
                    if split_lamp_order {
                        let (today, later) = split_lamp_need(base, scale, held, class_needs[c][i]);
                        let due = carryover::order(&mut remainders[i][c], today, demand::BP);
                        due.saturating_add(quantize(later * 1000.))
                    } else if held > 0. {
                        let net = (base * scale as f64 / demand::BP as f64 - held).max(0.);
                        carryover::order(&mut remainders[i][c], net, demand::BP)
                    } else {
                        carryover::order(&mut remainders[i][c], base, scale)
                    }
                } else {
                    carryover::order(&mut remainders[i][c], base, scale)
                };
                class_use[i][c][0] += q as f64 / 1000.;
                q
            });
        let mut frozen_sale=0;
        if let Some((i,q))=counter {
            frozen_sale=q.saturating_sub(stock[i]).min(purchases.bought[i]);
            stock[i]=stock[i].saturating_sub(q-frozen_sale);
        }
        if let (Some(line), Some(bid)) = (lamp.as_mut().and_then(|book| book.alternative.as_mut()), &choice) {
            *line = bid.receipt.clone();
        }
        if let Some((i, shelf)) = oil_offer {
            let draw = purchases.bought[i].saturating_sub(shelf);
            stock[i] = shelf.saturating_sub(purchases.bought[i]);
            if draw > 0 {
                self.shanghai_oil.as_mut().unwrap().counter(draw);
                if let Some(output) = &mut self.refinery_output {
                    output.shanghai_counter_kg += draw;
                }
                rows[i].inventory += draw as f64 / 1000.;
            }
        }
        // Today's survival and ordinary checkout is complete. Buy reserve lots
        // only with spare cash; keep a normal week of necessities liquid.
        let pending = choice.as_ref().and_then(|bid| bid.pending_wallet_centimes).unwrap_or_default();
        let mut stored = vec![0u64; goods.len()];
        for (i,g) in goods.iter().enumerate() {
            let Some(&(h,daily)) = self.seasonal.windows.get(&g.commodity_id) else { continue; };
            if !h.stocking { continue; }
            let price = fixed_goods[i].price;
            let public = self.relief_food.get(&g.commodity_id).copied().unwrap_or_default();
            let available_stock = stock[i].saturating_sub(quantize(daily * 1000.));
            let mut bids = [0;5];
            for c in 0..5 {
                // Both ceilings apply to the same purse. An unpaid meal can
                // already be part of the week of necessities.
                let keep = basic[c].saturating_mul(demand::SAVINGS_DAYS).max(pending[c]);
                let liquid = fixed_accounts[c].cash.saturating_sub(keep);
                // The household may reserve only its own realized food basket,
                // never a mill's industrial input budget at the family's expense.
                let need = class_needs[c][i].min(daily * shares[c]);
                let deficit = (need * seasonal::grain_days(&g.commodity_id,h) - public * shares[c]
                    - self.seasonal.holding(&g.commodity_id,c)).max(0.);
                bids[c] = quantize(deficit * 1000.).min(demand::mul_div(liquid, 1000 * PRICE_SCALE as u64,price));
            }
            let allocated = demand::allocate_stock(available_stock,bids);
            #[cfg(test)]
            soak::checkout(&g.commodity_id, allocated, price, None);
            for (c,quantity) in allocated.into_iter().enumerate() {
                if quantity == 0 {continue;}
                let bill = demand::precise_expense(quantity, price);
                fixed_accounts[c].cash -= bill;
                fixed_accounts[c].spending += bill;
                let account = &mut self.seasonal.pantry.entry(g.commodity_id.clone()).or_default()[c];
                #[cfg(test)]
                split::rounding(None, &g.commodity_id, *account, quantity as f64 / 1000., 0.);
                *account += quantity as f64 / 1000.;
                stored[i] += quantity;
            }
            stock[i] -= stored[i];
        }
        let spending = fixed_accounts.map(|a| a.spending as i64);
        match checkout {
            Some(Checkout::Planned { spent, .. }) => *spent = spending,
            #[cfg(test)]
            Some(Checkout::Direct { ledger, center, market, minute }) =>
                ledger.pay_household_orders(LocalPopulation { center }, market, minute, spending)?,
            None => {}
        }
        self.funded_household.clear();
        for (i, row) in rows.iter_mut().enumerate() {
            // Carry and spending belong to the same local checkout.
            let id = &goods[i].commodity_id;
            let mut settled = purchases.by_class[i];
            if let Some(bid) = choice.as_ref().filter(|bid| bid.kerosene == i) {
                for c in 0..5 { settled[c] += bid.receipt.substituted_kg[c]; }
            }
            let next = carryover::settle(remainders[i], settled);
            if next == [0; 5] {
                self.household_remainders.remove(id);
            } else if let Some(saved) = self.household_remainders.get_mut(id) {
                *saved = next;
            } else {
                self.household_remainders.insert(id.clone(), next);
            }
            // One shelf withdrawal, paid invoice and replenishment signal.
            // FoodSources and meal coverage retain only the kitchen line.
            let mut sold = purchases.by_class[i];
            if let Some(bid) = choice.as_ref().filter(|bid| bid.vegetable == i) {
                for c in 0..5 { sold[c] += bid.receipt.substituted_kg[c]; }
            }
            #[cfg(test)]
            soak::checkout(id, sold, fixed_goods[i].price,
                service.as_ref().filter(|s| s.index == i && s.prepayment.is_some()).map(|s| s.billed));
            #[cfg(test)]
            if row.produced > 0. && purchases.by_class[i][SMALLHOLDER] > 0 {
                soak::smallholder_purchase(id);
            }
            if id == "kerosene" {
                if let Some(oil) = &mut self.lighting_oil {
                    oil.effective_order_kg = purchases.demand[i];
                    oil.funded_unfilled_kg = purchases.unfilled_funded[i];
                    oil.unsupported_by_budget_kg = purchases.demand[i] - purchases.bought[i]
                        - purchases.unfilled_funded[i];
                    oil.bought_kg_by_class = purchases.by_class[i];
                    if let Some(book) = &mut oil.household_oil {
                        for (c, kg) in purchases.by_class[i].into_iter().enumerate() {
                            let need = book.kerosene_need(c);
                            let drawn = self.seasonal.draw(id, c, need, 0., 0., 0.);
                            let paid = kg as f64 / 1000.;
                            let used = paid.min(need - drawn);
                            let extra = paid - used;
                            if extra > 0. {
                                let held = &mut self.seasonal.pantry.entry(id.clone()).or_default()[c];
                                #[cfg(test)]
                                split::rounding(None, id, *held, extra, 0.);
                                *held += extra;
                            }
                            #[cfg(test)]
                            split::post(None, id, Kind::Household, used);
                            book.burned_tonnes[c] = (drawn + used).min(need);
                            book.after_checkout_tonnes[c] = self.seasonal.holding(id, c);
                        }
                    }
                    // Components of the combined debit, at the original checkout
                    // ticks. A partial refill shares the same rounded invoice.
                    oil.paid_centimes_by_class = purchases.by_class[i]
                        .map(|q| demand::precise_expense(q, fixed_goods[i].price));
                }
            }
            if id == "electricity_service" {
                if let Some(power) = &mut self.power {
                    power.ordered_milli_mwh = purchases.demand[i];
                    power.purchased_milli_mwh = purchases.bought[i];
                    power.funded_shortfall_milli_mwh = purchases.unfilled_funded[i];
                    power.paid_centimes_by_class = service.as_ref().filter(|s| s.signed.is_some())
                        .map_or_else(|| purchases.by_class[i].map(|q| demand::precise_expense(q, fixed_goods[i].price)),
                            |s| s.billed);
                    if let Some(circuits) = &mut power.circuits {
                        circuits.residential_purchase_milli_mwh_by_class = purchases.by_class[i];
                        if let Some(service) = &service {
                            circuits.connected_people = service.connected;
                            circuits.discretionary_centimes_by_class = service.available;
                            circuits.residential_budget_centimes_by_class = service.limits;
                            circuits.residential_funded_unfilled_milli_mwh_by_class = service.pending;
                        }
                        circuits.residential_budget_gap_milli_mwh = purchases.demand[i]
                            - purchases.bought[i] - purchases.unfilled_funded[i];
                        circuits.checkout_centimes_per_mwh = fixed_goods[i].price as f64 / PRICE_SCALE as f64;
                        if let Some(line) = &mut circuits.contract {
                            circuits.checkout_centimes_per_mwh = line.retail_ticks_per_mwh as f64 / PRICE_SCALE as f64;
                            circuits.residential_budget_gap_milli_mwh = (0..5)
                                .map(|c| line.wanted_kwh[c].saturating_sub(line.affordable_kwh[c])).sum();
                            if line.units() > 0 {
                                line.status = if purchases.bought[i] == 0 { "unserved" }
                                    else if purchases.bought[i] < line.units() { "partially_delivered" }
                                    else { "delivered" };
                            }
                            if let Some(receipt) = &mut line.receipt {
                                receipt.prepayment = service.as_ref().and_then(|s| s.prepayment);
                            }
                            for c in 0..5 {
                                let paid = power.paid_centimes_by_class[c];
                                if paid > line.held[c] as u64 {
                                    return Err(invalid("unbacked residential meter charge"));
                                }
                                line.released_centimes[c] = line.reserved_centimes[c] - paid;
                            }
                        }
                    }
                }
            }
            let sold_milli = sold.iter().sum::<u64>();
            let filled = sold_milli as f64 / 1000.;
            let pending = purchases.unfilled_funded[i] as f64 / 1000.;
            // In-kind meals satisfy equal quantities of demand and consumption.
            // Subtract once in integer units, before adding either float.
            row.unmet = (purchases.demand[i] - purchases.bought[i]) as f64 / 1000.;
            // Purchases cannot exceed the integer shelf. Multiplying by 1000
            // can round a balance just below a milli-unit boundary up to it.
            // Keep positive residues and discard only round-off at sellout.
            let saved = stored[i] as f64 / 1000.;
            let delivered=if id=="meat" && frozen_sale>0 {
                self.frozen.as_mut().unwrap().sell(day,frozen_sale);
                frozen_sale
            } else {0};
            let withdrawn = (sold_milli - delivered) as f64 / 1000. + saved;
            #[cfg(test)]
            {
                if delivered>0 {split::post(None,id,Kind::TransferIn,delivered as f64/1000.);}
                if id != "kerosene" || self.lighting_oil.as_ref().is_none_or(|o| o.household_oil.is_none()) {
                    split::post(None, id, Kind::Household, filled);
                }
                split::rounding(None, id, row.inventory, -withdrawn, 0.);
                split::rounding(None, id, -filled, -saved, 0.);
            }
            row.inventory -= withdrawn;
            if stock[i] == 0 && withdrawn > 0. && row.inventory < 0. {
                #[cfg(test)]
                split::clamp(id, row.inventory + withdrawn, withdrawn, -row.inventory);
                debug_assert!(-row.inventory <= 2. * f64::EPSILON * withdrawn);
                row.inventory = 0.;
            }
            if filled + pending > 0. {
                self.funded_household.insert(goods[i].commodity_id.clone(), [filled, pending]);
            }
        }
        for (c, (a, fixed)) in accounts.iter_mut().zip(fixed_accounts).enumerate() {
            a.basic_cost_centimes = Some(basic[c]);
            a.spending = fixed.spending as f64;
            a.cash -= a.spending;
        }
        let mut receipt = self.class_checkout.take().unwrap_or_default();
        receipt.clear();
        for (i, mut classes) in class_use.into_iter().enumerate() {
            let id = &goods[i].commodity_id;
            let pantry = classes.map(|r| r[1]);
            for (amount, bought) in classes.iter_mut().zip(purchases.by_class[i]) {
                amount[1] += bought as f64 / 1000.;
            }
            if id == "kerosene" {
                if let Some(book) = self.lighting_oil.as_ref().and_then(|o| o.household_oil.as_ref()) {
                    // Commodity consumption and class totals record burning.
                    // funded_household and the checkout debit retain gross purchases.
                    classes = std::array::from_fn(|c| [book.kerosene_need(c), book.burned_tonnes[c]]);
                }
            }
            // Internal use [0] is grain actually eaten by the producing smallholders;
            // public relief has no household wallet receipt and stays in the total.
            let retained = self.internal_use.get(id).map_or(0., |q| q[0]);
            classes[SMALLHOLDER][0] += retained;
            classes[SMALLHOLDER][1] += retained;
            let lamp_pending_kg = choice.as_ref().filter(|bid| retain_lamp_ticket
                && bid.kerosene == i && purchases.unfilled_funded[i] > 0)
                .map(|bid| (day, bid.receipt.pending_kerosene_kg));
            if lamp_pending_kg.is_some() || classes.iter().any(|q| q[0] > 0. || q[1] > 0.) {
                let food_sources = (staple(id) || matches!(goods[i].category.as_str(), "agricultural_food" | "processed_food"))
                    .then_some(FoodSources { paid_milli: purchases.by_class[i], pantry, own_harvest: retained, public_issue: 0. });
                receipt.insert(id.clone(), ClassCheckout { amounts: classes, food_sources,
                    lamp_pending_kg, public_rations: false });
            }
        }
        self.class_checkout = Some(receipt);
        // Only the completed draw can distinguish fuel burned tonight
        // from paid oil that is still in this household's pantry.
        let lamp_use = self.lighting_oil.as_ref().and_then(|oil| oil.household_oil.as_deref())
            .filter(|_| score_lamp_use && split_lamp_order);
        self.disappointment = 0.;
        for c in 0..4 {
            if shares[c] <= 0. { continue; }
            let lighting = choice.as_ref().map(|bid| {
                let k = bid.kerosene;
                let vegetable = bid.receipt.substituted_kg[c];
                if let Some(book) = lamp_use {
                    (k, book.lighting_need_tonnes[c], book.burned_tonnes[c] * 1000. + vegetable as f64)
                } else {
                    (k, class_needs[c][k], (purchases.by_class[k][c] + vegetable) as f64)
                }
            });
            let level = &mut accounts[c].living;
            level.checkout(&fixed_goods, &class_needs[c], &purchases.by_class, c, lighting);
            self.disappointment += shares[c] * level.disappointment;
        }
        self.disappointment = self.disappointment.min(1.);
        let mut bought: Vec<_> = purchases.bought.into_iter().zip(&pantry_meals).map(|(q,m)| q as f64 / 1000. + m).collect();
        let mut demand: Vec<_> = purchases.demand.into_iter().zip(pantry_meals).map(|(q,m)| q as f64 / 1000. + m).collect();
        if let Some(book) = self.lighting_oil.as_ref().and_then(|o| o.household_oil.as_ref()) {
            if let Some(i) = goods.iter().position(|g| g.commodity_id == "kerosene") {
                demand[i] = (0..5).map(|c| book.kerosene_need(c)).sum();
                bought[i] = book.burned_tonnes.iter().sum();
                rows[i].unmet = (demand[i] - bought[i]).max(0.);
            }
        }
        self.household_cash = accounts.iter().map(|a| a.cash).sum();
        if wallets.is_some() { self.income = accounts.iter().map(|a| a.income).sum(); }
        self.class_accounts = Some(accounts);
        Ok((demand, bought, accounts.iter().map(|a| a.spending).sum(), stored))
    }
}

impl CommodityState {
    #[cfg(test)]
    fn clear_price(&mut self, good: &Commodity, traded: f64, open_bids: f64, previous: f64, material_gap: f64) {
        self.clear_price_for(good,traded,open_bids,previous,material_gap,good.target_stock_days,0.);
    }
    fn clear_price_for(&mut self, good: &Commodity, traded: f64, open_bids: f64, previous: f64, material_gap: f64, coverage_days: f64, funded_retail: f64) {
        // Scenario bounds. Only the next quote changes here.
        const NORMAL_STEP: f64 = 0.04;
        const MAX_MARKUP: f64 = 0.06;
        let orders = traded + open_bids;
        let supply = self.produced + self.imports;
        if ![orders, supply, self.inventory, previous, open_bids]
            .iter().all(|x| x.is_finite() && *x >= 0.) {
            return;
        }
        // A warehouse balance is not a new offer. With no new supply
        // or funded orders there is no observation to reprice against.
        if orders <= 0. && supply <= 0. { return; }
        // A large inherited balance is weak evidence if today's inflow
        // cannot even replace actual withdrawals.
        let covered = self.inventory / coverage_days.max(1.);
        let turnover = orders.max(previous);
        let overhang = if good.target_stock_days > 0. {
            let excess = (supply - traded).max(0.);
            (covered - turnover).max(0.) / (covered + turnover + QUANTITY_EPSILON)
                * (excess / (supply + QUANTITY_EPSILON))
        } else {
            0.
        };
        // Count unfilled funded bids and sales drawing down a thin shelf.
        // Physical needs without a buyer's funds never bid the quote up.
        // An empty shelf has no prints to corroborate bids. Wallet-funded
        // orders still compete there; stocked shelves require fresh evidence.
        let new_volume = (orders - previous).max(0.);
        // Replenishment can bid for up to the same week of demonstrated
        // turnover used by wholesale buyers. A silent book cannot do so.
        let horizon = good.target_stock_days.clamp(1., 7.);
        // Fresh offers or a quoted loss on every processing route are
        // supply-side evidence even if the first batch has yet to clear.
        let confirmed = if supply > 0. || material_gap > 0. {
            open_bids
        } else {
            let verified = if self.inventory == 0. { funded_retail.min(open_bids) } else { 0. };
            open_bids.min(traded * horizon + new_volume).max(verified)
        };
        // A day's fresh production may just replace sales while leaving
        // shelves below target. Only actual trades confirm this restock bid.
        let restock = (traded - covered).max(0.) / horizon;
        let gap = confirmed + (traded - supply).max(restock);
        let thin = (orders - covered).max(0.) / (orders + covered + QUANTITY_EPSILON);
        let scarcity = thin * (gap / (orders + QUANTITY_EPSILON));
        let price = self.unit_price();
        let base = good.base_price_centimes as f64;
        // Limit compounding above base. When materials alone exceed the
        // output value, funded bids can close a quarter of the relative gap,
        // subject to the same daily ceiling. Cost alone cannot force a sale.
        let markup = NORMAL_STEP * (base / price).min(1.) + 0.25 * material_gap;
        // A large shipment can leave a scarcity premium long after local
        // demand subsides. When sales confirm more than a week of stock,
        // release up to a quarter of that premium, never on a silent book.
        let markdown = if traded > 0. && market_production::weekly_restock(&good.commodity_id) {
            let surplus = (self.inventory - horizon * turnover).max(0.);
            let weight = surplus / (self.inventory + QUANTITY_EPSILON);
            0.25 * weight * (1. - base / price).max(0.)
        } else { 0. };
        let change = (scarcity * markup - (NORMAL_STEP * overhang).max(markdown)).clamp(-NORMAL_STEP, MAX_MARKUP);
        let floor = (base / 4.).max(1.).min(price);
        let ceiling = (base * 4.).min(i32::MAX as f64).max(price);
        let next = (price * (1. + change)).clamp(floor, ceiling);
        if next != price {
            self.set_price(next);
        }
    }
}

fn essential(id: &str) -> bool {
    staple(id) || matches!(id, "salt" | "coal" | "timber" | "clothing")
}

#[cfg(test)]
mod migration_cash_tests {
    use super::*;

    #[test]
    fn sparse_volume_moves_the_precise_quote_and_idle_stock_does_not_crash() {
        let world = crate::formal_bootstrap::WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let catalogue = &world.macro_economy().inputs;
        let good = &catalogue.commodities[catalogue.indexes["iron_ore"]];
        let old = CommodityState { inventory: good.target_stock_days.max(1.), price_centimes: 70, ..CommodityState::default() };
        let mut row = old;
        row.clear_price(good, 0., 0., 1., 0.);
        assert_eq!(row, old);
        row.clear_price(good, 1., 0.001, 1., 0.);
        assert_ne!(row.price_ticks(), old.price_ticks());
        assert_eq!(row.price_centimes, old.price_centimes);
        assert_eq!(row.quote(1000).unwrap(), 71);
        let restored: CommodityState = serde_json::from_value(serde_json::to_value(row).unwrap()).unwrap();
        assert_eq!(row, restored);
    }

    #[test]
    fn hub_collection_recognizes_split_pasture_and_single_cash_crops() {
        use crate::formal_macro::resources::{Catchment, ResourceDay};
        let mut catalog = MarketInputs::load(BTreeMap::new()).unwrap();
        let mut sites = Catchment::default();
        let inactive = ResourceDay::new(0, &Default::default(), 0, 1., &BTreeMap::new(), |_| true);
        sites.locate_hub(None, None, |_, _| false);
        let active = ResourceDay::new(0, &sites.into(), 0, 1., &BTreeMap::new(), |_| true);
        let shift = |id: &str| catalog.processes.iter().find(|p| p.inputs.is_empty()
            && p.outputs.iter().any(|&(i, _)| i == catalog.indexes[id])).unwrap();
        let product = |p: &Process| p.collection_product(&catalog.commodities, &active);
        for id in ["milk", "wool", "tea", "coffee", "oilseeds", "raw_cotton", "tobacco"] {
            assert_eq!(product(shift(id)), Some(id));
            assert_eq!(shift(id).collection_product(&catalog.commodities, &inactive), None);
        }
        assert_eq!(product(shift("wheat")), None);
        let joint = shift("livestock");
        assert_eq!(product(joint), Some("livestock"));
        assert_eq!(joint.resource(&catalog), shift("milk").resource(&catalog));
        assert_eq!(joint.collection_product(&catalog.commodities, &inactive), None);
        let mut other = joint.clone();
        other.recipe = None;
        assert_eq!(product(&other), None);
        other = joint.clone();
        other.outputs[1] = shift("milk").outputs[0];
        assert_eq!(product(&other), None);
        other = joint.clone();
        other.inputs.push((catalog.indexes["wheat"], 1.));
        assert_eq!(product(&other), None);
        catalog.commodities[catalog.indexes["hides"]].unit_mass_kg = 0;
        assert_eq!(joint.collection_product(&catalog.commodities, &active), None);
    }

    #[test]
    fn p70_milk_shortage_cannot_pay_for_glutted_joint_output() {
        let limit = |animals, hides| joint_limit([
            (1., 850., animals, 10.), (6., 110., 0., 12.), (0.2, 440., hides, 9.),
        ].into_iter(), 0.72 * (850. + 660. + 88.));
        assert_eq!(limit(0., 0.), 4.);
        assert_eq!(limit(19., 0.), 0.); // below cap, but negative net margin
        assert_eq!(limit(0., 18.), 0.);
        assert!((limit(0., 17.9) - 0.5).abs() < 1e-9);
        let mut stock = CommodityState { price_centimes: 260, landed_unit_cost: Some(400.), ..Default::default() };
        stock.add_local_output(8.);
        assert_eq!(stock.input_price(), 260.);
    }

    #[test]
    fn opening_retail_receipts_bind_exact_wallet_holds_and_do_not_replace_lamp_tickets() -> io::Result<()> {
        let (mut node, _) = household_fixture();
        node.unit = "russian_empire".into();
        node.goods.insert("kerosene".into(), CommodityState { price_centimes: 100, ..Default::default() });
        node.funded_household.insert("kerosene".into(), [0., 0.155]);
        node.opening_retail_bids.insert("kerosene".into(), opening_orders::OpeningRetailBid {
            price_ticks: 100 * PRICE_SCALE as u64, by_class_milli: [120, 35, 0, 0, 0],
        });
        let costs = node.opening_retail_bid_amounts(true)?;
        assert_eq!(costs, [12, 4, 0, 0, 0]); // 3.5 cents rounds up for the second class
        assert!(node.lamp_ticket(0).is_none()); // not a completed checkout
        let mut ledger = Ledger::initialize_people([])?;
        ledger.open_household_accounts("town", [100; 5])?;
        let accounts: Vec<_> = (0..5).map(|c| ledger.opening_class_account("town", c)).collect::<io::Result<_>>()?;
        let key = |class: usize| format!("opening-retail-bid:{}", accounts[class]);
        let mut expected = BTreeMap::new();
        for (c, amount) in costs.into_iter().enumerate().filter(|(_, n)| *n > 0) {
            ledger.reserve(&key(c), &accounts[c], amount)?;
            expected.insert(accounts[c].clone(), amount);
        }
        ledger.validate_opening_retail_bids(&expected)?;
        let preserved: LocalMarket = serde_json::from_value(serde_json::to_value(&node)?)?;
        let saved_ledger = ledger.snapshot();
        let restored = Ledger::restore(&saved_ledger, true)?;
        assert_eq!(preserved.opening_retail_bid_amounts(true)?, costs);
        restored.validate_opening_retail_bids(&expected)?;
        assert_eq!(restored.snapshot(), saved_ledger);
        let cash = restored.cash_conservation();
        assert_eq!(cash.0, cash.1);

        let mut bad = node.clone();
        bad.opening_retail_bids.clear();
        assert!(bad.opening_retail_bid_amounts(true).is_err());
        let mut bad = node.clone();
        bad.funded_household.clear();
        assert!(bad.opening_retail_bid_amounts(true).is_err());
        let mut bad = node.clone();
        bad.funded_household.insert("kerosene".into(), [0., 0.156]);
        assert!(bad.opening_retail_bid_amounts(true).is_err());
        let mut bad = node.clone();
        bad.funded_household.insert("kerosene".into(), [0.001, 0.155]);
        assert!(bad.opening_retail_bid_amounts(true).is_err());
        let mut bad = node.clone();
        bad.class_checkout = Some(BTreeMap::from([("kerosene".into(), ClassCheckout {
            lamp_pending_kg: Some((0, [120, 35, 0, 0, 0])), ..Default::default()
        })]));
        assert!(bad.opening_retail_bid_amounts(true).is_err());

        for (class, wrong_account, wrong_amount) in [(0, 0, 0), (0, 0, 13), (0, 1, 12)] {
            let mut bad = Ledger::restore(&saved_ledger, true)?;
            bad.release(&key(class), costs[class])?;
            if wrong_amount > 0 { bad.reserve(&key(class), &accounts[wrong_account], wrong_amount)?; }
            assert!(bad.validate_opening_retail_bids(&expected).is_err());
            assert_eq!(bad.cash_conservation(), cash);
        }
        let mut extra = Ledger::restore(&saved_ledger, true)?;
        extra.reserve(&key(2), &accounts[2], 1)?;
        assert!(extra.validate_opening_retail_bids(&expected).is_err());

        // Day one may not retain the opening record or substitute it for
        // the separately verified, actual lamp-clearing ticket.
        assert!(node.opening_retail_bid_amounts(false).is_err());
        node.opening_retail_bids.clear();
        assert_eq!(node.opening_retail_bid_amounts(false)?, [0; 5]);
        assert!(node.lamp_ticket(1).is_none());
        node.class_checkout = Some(BTreeMap::from([("kerosene".into(), ClassCheckout {
            lamp_pending_kg: Some((1, [120, 35, 0, 0, 0])), ..Default::default()
        })]));
        assert_eq!(node.lamp_ticket(1), Some([120, 35, 0, 0, 0]));
        assert!(node.lamp_ticket(2).is_none());
        node.class_checkout.as_mut().unwrap().get_mut("kerosene").unwrap()
            .lamp_pending_kg = Some((1, [120, 34, 0, 0, 0]));
        assert!(node.lamp_ticket(1).is_none());
        Ok(())
    }

    #[test]
    #[ignore = "requires the installed complete current game atlas and water data"]
    fn v164_russian_day_zero_native_carried_retail_roundtrip() -> io::Result<()> {
        use crate::formal_bootstrap::WorldBootstrap;
        use crate::formal_save::{read_native_game_slot, write_native_slot};
        use crate::formal_clock::MINUTES_PER_DAY;
        let data = crate::formal_population::default_data_directory()?;
        let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
        let bootstrap = WorldBootstrap::load_current_game(&data, &water)?;
        let mut world = bootstrap.create("russian_empire")?;
        world.advance_migrated_domains(120, &BTreeMap::new())?;
        let center = "market:center:place:st_petersburg";
        let node = &world.macro_economy().local[center];
        assert!(node.funded_household_orders("kerosene")[1] > 0. && node.lamp_ticket(0).is_none());
        let native_orders = serde_json::to_value(&node.opening_retail_bids)?;
        let pending = node.funded_household_orders("kerosene");
        let ledger = world.ledger().snapshot();
        let cash = world.ledger().cash_conservation();
        assert_eq!(cash.0, cash.1);
        let path = std::env::temp_dir().join(format!("wwo-v164-russian-d0-{}-{}.wwob",
            std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        write_native_slot(&path, &world)?;
        let recovered = read_native_game_slot(&path, &bootstrap);
        std::fs::remove_file(&path)?;
        let mut recovered = recovered?;
        assert_eq!(world.clock(), recovered.clock());
        assert_eq!(recovered.ledger().snapshot(), ledger);
        assert_eq!(recovered.ledger().cash_conservation(), cash);
        let node = &recovered.macro_economy().local[center];
        assert_eq!(node.funded_household_orders("kerosene"), pending);
        assert_eq!(serde_json::to_value(&node.opening_retail_bids)?, native_orders);
        // Run only the first ordinary close; the original holds and short-lived
        // opening orders must expire once, not be repaid or frozen on recovery.
        recovered.advance_migrated_domains(MINUTES_PER_DAY - 120, &BTreeMap::new())?;
        assert!(recovered.macro_economy().local.values().all(|m| m.opening_retail_bids.is_empty()));
        recovered.ledger().validate_opening_retail_bids(&BTreeMap::new())?;
        let after = recovered.ledger().cash_conservation();
        assert_eq!(after.0, after.1);
        let path = path.with_extension("day1.wwob");
        write_native_slot(&path, &recovered)?;
        let day_one = read_native_game_slot(&path, &bootstrap);
        std::fs::remove_file(&path)?;
        let day_one = day_one?;
        assert_eq!(recovered.clock(), day_one.clock());
        assert_eq!(recovered.ledger().snapshot(), day_one.ledger().snapshot());
        assert!(day_one.macro_economy().local.values().all(|m| m.opening_retail_bids.is_empty()));
        Ok(())
    }

    fn household_fixture() -> (LocalMarket, Commodity) {
        let market = LocalMarket {
            power: None, last_clichy: None, lighting_oil: None, refinery_output: None, farm: Default::default(), staffed_jobs: None, disappointment: 0.,
            frozen:None, short_legs:Default::default(), named_origin_milli:Default::default(), off_market_output:Default::default(), meal_bids:Vec::new(),
                    paid_workshop_hours: 0., plant_hours: 0.,
            warehouse: None,
            internal_use: BTreeMap::new(),
            private_exports: BTreeMap::new(), allocated_exports: BTreeMap::new(),
            cargo_losses: BTreeMap::new(),
            civic_upkeep: BTreeMap::new(),
            civic_health: Default::default(), town_works: Default::default(), housing: None, farm_fields: Default::default(), town_service: None,
            history: history::TradeHistory::default(),
            relief_food: BTreeMap::new(), public_meals: None,
            seasonal: Default::default(), opening_float_share: None, shanghai_oil: None,
            susu: None,
            aden: None,
            assam: None,
            namdang: None,
            balakhany: None,
            grozny_pipe: None,
            campina_pipe: None,
            yuzovka: None,
            yuzovka_coke: None,
            avenue_carbons: None,
            unit: "fixture".into(), goods: BTreeMap::new(), input_orders: BTreeMap::new(), upstream_shelf_credit: BTreeMap::new(), export_bids: BTreeMap::new(), net_restock: Default::default(), workshop_runs: None, paper_forwarded:None, upkeep: None, repair_parts: None, rubber_collection_bid:None, paid_orders: BTreeMap::new(),
            funded_household: BTreeMap::new(), opening_retail_bids: BTreeMap::new(), class_checkout: None, household_remainders: BTreeMap::new(),
            clichy_meter_prepayment: None,
            material_turnover: BTreeMap::new(), workshop_hourly_wages: BTreeMap::new(),
            background_wages: Default::default(), background_shifts: Default::default(),
            producer_cash: 0., receipts_due: 0, factory_payables: Default::default(), household_cash: 100., class_accounts: None,
            residents_served: 1., worked_hours: 0., unplaced_shift: None, income: 0., sales: 0., nutrition: 1., satisfaction: 1.,
            fertility_conditions: Some([1.; 2]),
            core_meal_coverage: None,
            famine_deaths: 0, demographic_remainders: BTreeMap::new(),
        };
        let coal = Commodity {
            commodity_id: "coal".into(), name_zh: "煤".into(), category: "fuel".into(), unit_name_zh: "吨".into(),
            unit_mass_kg: 1000, base_price_centimes: 100, base_daily_units_per_million: 1., income_elasticity_bp: 0,
            international_liquidity_units: 0, trade_class: "bulk".into(), target_stock_days: 1.,
        };
        (market, coal)
    }

    #[test]
    fn v164_next_batch_holds_only_shelved_workshop_output_once() {
        let unit = "german_empire";
        let country = super::super::CountryInputs {
            income: 2200, confidence: 10_000, agriculture: 100, industry: 100, minerals: [70; 5],
        };
        let mut catalog = MarketInputs::load(BTreeMap::from([(unit.into(), country)])).unwrap();
        catalog.processes.retain(|p| matches!(p.recipe, Some("steelworks" | "railway_works" | "soap_works")));
        let pop = LocalInputs {
            resources: resources::ResourceDay::new(0, &Default::default(), 0, 1., &BTreeMap::new(), |_| true),
            people: 1000., hours: 500., classes: [1., 0., 0., 0., 0.], reserved_household_cash: [0.; 5],
            basket: BTreeMap::new(), technology: Productivity::default(),
        };
        let steel = catalog.indexes["steel"];
        let rail = catalog.indexes["railway_equipment"];
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
        for (opening, limit, output, retry) in [
            (0.000194, 0.024, 0.164978, false),
            (0., 0.024, 0.164978, true),
            (0.000194, 0.024, 0.01, true),
            (0.000194, 0., 0.164978, false),
        ] {
            let mut node = household_fixture().0;
            node.unit = unit.into();
            node.producer_cash = 1_000_000.;
            let mut rows = vec![CommodityState { price_centimes: 10, ..Default::default() }; catalog.commodities.len()];
            for id in ["coke", "limestone", "lumber", "machinery"] { rows[catalog.indexes[id]].inventory = 10.; }
            rows[catalog.indexes["pig_iron"]].inventory = output * 8. / 7.4;
            rows[steel].inventory = opening;
            rows[steel].set_price(1000.);
            rows[rail].set_price(50_000.);
            rows[rail].inventory = 0.001;
            rows[rail].landed_unit_cost = Some(60_000.);
            node.export_bids.insert("railway_equipment".into(), 0.02);
            if retry {
                // A blocked soap line releases most of the hours for the second pass.
                rows[catalog.indexes["soap"]].set_price(1000.);
                node.export_bids.insert("soap".into(), 48.);
            }
            let orders = BTreeMap::from([
                ("steel".into(), MaterialOrder { ordered: 0.024, next_batch: limit, ..Default::default() }),
                ("railway_equipment".into(), MaterialOrder { ordered: 0.001, next_batch: 0.001, ..Default::default() }),
            ]);
            node.settle(&catalog, &mut Vec::new(), &pop, &mut rows, &BTreeMap::new(), 0., 0., orders, 0., None).unwrap();
            near(rows[steel].produced, output);
            near(rows[steel].inventory, limit.min(opening + output));
            if opening + output >= limit { assert!(rows[steel].inventory >= limit); }
            // opening_recipes applies the railway_works method (14,000 milli steel per 1,000 milli equipment).
            let steel_used = 14. * rows[rail].produced;
            near(node.material_turnover.get("steel").copied().unwrap_or_default(), steel_used);
            near(rows[steel].inventory + steel_used, opening + output);
            near(rows[rail].inventory, 0.001 + rows[rail].produced);
            assert!(!node.material_turnover.contains_key("railway_equipment"));
            assert!(!rows[rail].manufactured_here);
            near(rows[rail].landed_unit_cost.unwrap(), (60. + rows[rail].produced * 50_000.) / rows[rail].inventory);
        }
    }

    #[test]
    fn v164_partial_workshop_inputs_credit_the_shelf_once() {
        // Actual catalog process and producer commission gate. This is a
        // component fixture, not a claim about any particular natural factory.
        let unit = "german_empire";
        let center = "fixture";
        let chemical = "industrial_chemicals";
        let country = super::super::CountryInputs {
            income: 2200, confidence: 10_000, agriculture: 100, industry: 100,
            minerals: [70; 5],
        };
        let catalog = std::sync::Arc::new(MarketInputs::load(
            BTreeMap::from([(unit.into(), country)])).unwrap());
        let recipe = catalog.processes.iter().find(|p| p.recipe == Some("soap_works")).unwrap();
        let output = recipe.outputs.iter().find(|(i,_)| *i == catalog.indexes["soap"]).unwrap().1;
        let input = recipe.inputs.iter().find(|(i,_)| *i == catalog.indexes[chemical]).unwrap().1;
        assert_eq!(input * 20., 10.);
        let mut e = MacroEconomy::initialize(catalog.clone(), &BTreeMap::from([(unit.into(), 1000)]));
        e.open_local([(center, unit, 1000)].into_iter());
        let resources = resources::ResourceDay::new(0, &Default::default(), 0, 1., &BTreeMap::new(), |_| true);
        // Audit each real quote. No ledger payment or physical movement intended.
        let near = |a:f64,b:f64| assert!((a-b).abs() < 1e-8, "{a} != {b}");
        let ample_cash = 1_000_000.;
        let whole_shift = 20. * recipe.hours;
        for (shelf, hours, cash, old_order, committed, expected, visible, credit) in [
            (0., whole_shift, ample_cash, 0., 0, 10., 10., 0.),
            (6., whole_shift, ample_cash, 0., 0, 4., 4., 6.),
            (6., whole_shift, ample_cash, 0., 4000, 0., 4., 6.),
            (10., whole_shift, ample_cash, 0., 0, 0., 0., 0.),
            (12., whole_shift, ample_cash, 0., 0, 0., 0., 0.),
            (6., 0., ample_cash, 0., 0, 0., 0., 0.),
            (6., whole_shift, 0., 0., 0, 0., 0., 0.),
            // A prior gross request may partly or wholly cover the same plan.
            (6., whole_shift, ample_cash, 8., 0, 4., 8., 2.),
            (6., whole_shift, ample_cash, 12., 0, 6., 12., 0.),
        ] {
            e.industrial_output_milli.clear();
            e.industrial_output_milli.entry(center.into()).or_default().insert(chemical.into(), committed);
            let n = e.local.get_mut(center).unwrap();
            n.input_orders.clear(); n.material_turnover.clear(); n.export_bids.clear();
            n.funded_household.clear(); n.paid_orders.clear();
            n.funded_household.insert("soap".into(), [0., output * 20.]);
            if old_order > 0. { n.input_orders.insert(chemical.into(), old_order); }
            n.producer_cash = cash;
            for state in n.goods.values_mut() {
                state.inventory = 0.; state.exports = 0.; state.landed_unit_cost = None;
                state.set_price(10.);
            }
            n.goods.get_mut("soap").unwrap().set_price(1000.);
            n.goods.get_mut(chemical).unwrap().inventory = shelf;
            let rows = catalog.commodities.iter().map(|g| n.goods[&g.commodity_id]).collect::<Vec<_>>();
            n.reserve_upstream_orders(&catalog, std::slice::from_ref(recipe), &BTreeMap::new(), &rows,
                &resources, hours);
            near(n.funded_daily_orders(chemical), visible); // no new daily rate or freight budget
            near(n.goods[chemical].inventory, shelf);
            near(n.producer_cash, cash);
            let saved = serde_json::to_value(&*n).unwrap();
            let recovered: LocalMarket = serde_json::from_value(saved).unwrap();
            *n = recovered;
            near(e.commissioning_shortfall(center, chemical), expected);
            near(e.domestic_supply_shortfall(center, chemical), expected);
            let (on_hand, ceiling) = e.joint_position(center, chemical);
            near(on_hand, shelf + committed as f64/1000.);
            near(ceiling, visible * e.target_stock_days(chemical).unwrap() + credit);
            // Actual additional stock acquired between the reservation and
            // tomorrow's shift must still satisfy the outstanding quantity.
            if credit == 6. && committed == 0 {
                e.local.get_mut(center).unwrap().goods.get_mut(chemical).unwrap().inventory += 4.;
                near(e.commissioning_shortfall(center, chemical), 0.);
                let mut slot = serde_json::to_value(&e.local[center]).unwrap();
                // Increasing only a stored credit must be rejected even if
                // the ledger, open demand, and present shelf remain valid.
                slot["upstream_shelf_credit"][chemical][3] = serde_json::json!(600000.);
                assert!(serde_json::from_value::<LocalMarket>(slot).is_err());
            }
        }
    }

    #[test]
    fn seasonal_reserve_civil_calendar_and_public_emergency() {
        use crate::l0_seasons::{harvest_month, navigation, Waterway, reserve::horizon};
        let crop = |d,lat| horizon(d, |t| harvest_month(crate::calendar::date_at_day(t).1,lat),93);
        assert!(crop(243,45.).stocking);
        assert!(!crop(243,-45.).stocking);
        assert!(crop(59,-45.).stocking);
        assert!(crop(243,45.).days > 240 && crop(243,0.).days < 100);
        // 1904 is a leap year; January winter must carry February 29.
        assert_eq!(crop(1460,45.).days,244);
        let ice = |d,lat| horizon(d,|t| navigation(t,lat,Waterway::Port).navigable,45);
        assert!(!ice(180,65.).stocking);
        assert!(ice(320,65.).stocking == navigation(320,65.,Waterway::Port).navigable);
        assert_eq!(ice(320,12.).days,0);
        assert_eq!(horizon(0, |_| false,45).days,0);
        let (mut local, _) = household_fixture();
        assert_eq!(local.public_shortfall_days(28),0);
        local.core_meal_coverage=Some((29_f64/30.).powi(28));
        assert_eq!(local.public_shortfall_days(28),6);
        local.core_meal_coverage=Some(1.);
        assert_eq!(local.public_shortfall_days(28),0);
        local.core_meal_coverage=None;
        local.seasonal.windows.insert("wheat".into(), (crop(243,45.),1.));
        local.seasonal.granary.insert("wheat".into(),8.);
        local.relief_food.insert("wheat".into(),10.);
        let wheat=local.public_ration_supply("wheat",4.);
        assert_eq!((wheat.free,wheat.locked,wheat.awarded),(2.,8.,0.));
        assert_eq!(wheat.ceiling,2_f64.max(wheat.reserve_gap));
        local.relief_food.remove("wheat");
        assert_eq!(local.seasonal.release_public("wheat",4.,10.,false),2.);
        assert_eq!(local.seasonal.release_public("wheat",4.,8.,true),4.);
        assert_eq!(local.seasonal.granary["wheat"],4.);
        let mut queue = seasonal::PublicMeals { day: 1, reviewed: true, ..Default::default() };
        // Two applicants share 2 kg with 6 kg of household need. Each
        // draw accrues half a seat. A reload keeps the next turn.
        let draw = |q: &mut seasonal::PublicMeals| q.queue(
            vec!["b".into(), "a".into()], vec![("rye", 2, -0.004)], 0.006, 0.002, 0);
        draw(&mut queue);
        assert!(queue.pending.is_empty());
        queue = serde_json::from_value(serde_json::to_value(queue).unwrap()).unwrap();
        draw(&mut queue);
        assert_eq!(queue.pending.remove("a").as_deref(), Some("rye"));
        draw(&mut queue);
        draw(&mut queue);
        assert_eq!(queue.pending["b"], "rye");
        local.seasonal.windows.insert("rye".into(), (crop(243,45.),1.));
        local.seasonal.granary.insert("rye".into(),0.002);
        local.relief_food.insert("rye".into(),0.002);
        assert!(!local.covers_public_meals("rye",1,false));
        assert!(local.covers_public_meals("rye",1,true));
        queue.emergency = true;
        local.public_meals = Some(Box::new(queue));
        let locked=local.public_ration_supply("rye",0.001);
        assert_eq!((locked.free,locked.locked,locked.awarded),(0.,0.001,0.001));
        local.nutrition=0.79;
        let open=local.public_ration_supply("rye",0.001);
        assert_eq!((open.free,open.locked,open.awarded),(0.001,0.,0.001));
        local.nutrition=1.;
        assert!(local.take_public_meal("fixture","b",1).is_none());
        assert_eq!(local.take_public_meal("fixture","b",2).as_deref(), Some("rye"));
        assert!(local.take_public_meal("fixture","b",2).is_none());
        assert_eq!(local.relief_food["rye"],0.001);
        assert_eq!(local.seasonal.granary["rye"],0.001);
        // Own crop is physical, not subsidized: no harvest/insufficient surplus
        // yields none, and only the smallholder share enters private storage.
        assert_eq!(local.seasonal.keep_harvest("wheat",0.,20.,2.,0.5,1.),0.);
        assert_eq!(local.seasonal.keep_harvest("wheat",2.,0.,3.,0.5,1.),0.);
        assert_eq!(local.seasonal.keep_harvest("wheat",10.,0.,2.,0.5,1.),5.);
        assert_eq!(local.seasonal.holding("wheat",SMALLHOLDER),5.);
        assert_eq!(local.seasonal.holding("wheat",0),0.);
        assert_eq!(local.seasonal.retained["wheat"],5.);
        assert_eq!(local.household_cash,100.);
    }

    // Same civil calendar, food demand, private purse, available sources and
    // prices in each A/B. The former fixed target never changes. This is
    // a controlled two-market stress fixture, not an annual global forecast.
    fn seasonal_curve(port: bool, seasonal: bool, supply_limit: f64, cash: f64) -> (usize,f64,f64) {
        use crate::transport::operations::{Operations, OperationsState};
        use crate::formal_macro::resources::{Catchment, ResourceDay, ResourceOpening};
        use crate::administrative::AdminId;
        use std::sync::Arc;
        let bootstrap = crate::formal_bootstrap::WorldBootstrap::load().unwrap();
        let mut transport = Operations::restore(bootstrap.sources(),0,OperationsState::default()).unwrap();
        let sea = transport.network().segment("sea:061").unwrap().to.clone(); // Copenhagen to Reykjavík.
        let port_station = transport.freight_station(&sea).unwrap();
        let catalog = MarketInputs::load(BTreeMap::new()).unwrap();
        let registry = serde_json::from_str(include_str!("../../../../data/world_map/historical/admin_id_registry.json")).unwrap();
        let opening = ResourceOpening::load(&catalog,&registry).unwrap();
        let id = AdminId::from_pixel(573).unwrap(); // Temperate Brandenburg wheat.
        let slot = Arc::clone(&opening.districts[&id]);
        assert_eq!(slot.crop_day(243).unwrap().shock,crate::l0_seasons::Shock::None);
        let sites = Arc::new(Catchment::from(vec![slot]));
        let wheat = catalog.indexes["wheat"];
        let (mut local, _) = household_fixture();
        let grain = &catalog.commodities[wheat]; // Real legacy wheat target: 30 days.
        let price = grain.base_price_centimes as f64;
        let mut shelf = [CommodityState {price_centimes:grain.base_price_centimes,inventory:1.,..Default::default()}];
        local.household_cash = cash;
        let mut wholesaler = 100_000_u64;
        let (mut producer,mut foreign_cash,mut outgoing,mut losses,mut eaten,mut scarce) = (0u64,0u64,0.,0.,0.,0);
        let mut source = if port {800.} else {0.};
        let mut delivery = 0.;
        let mut external_buyer = 100_000_u64;
        let mut deposited = 0.;
        let mut funded_grain_days = 0usize;
        let mut csv = String::from("civil_day,received,menu,posted_need,eaten,shelf,household_stock,spoilage,paid\n");
        for offset in 0..365 {
            let day = 243 + offset;
            transport.advance(day * MINUTES_PER_DAY);
            let mut shift = ResourceDay::new(day,&sites,8,1.,&BTreeMap::new(), |_| true);
            let window = if port { transport.network().grain_ice_window(port_station,day) }
                else { shift.reserve_window(wheat) };
            if seasonal && window.days > 0 { local.seasonal.windows.insert("wheat".into(),(window,1.)); }
            else { local.seasonal.windows.clear(); }
            let mut receipt = 0.;
            if port {
                if transport.network().availability("sea:061").unwrap().open {
                    let need = grain.target_stock_days.max(local.reserve_bid("wheat",1.)) - shelf[0].inventory;
                    let cap = need.max(0.).min(supply_limit).min(source).min(wholesaler as f64/price);
                    let milli = (cap * 1000.).floor() as u64;
                    receipt = milli as f64 / 1000.;
                    let bill = crate::formal_household::demand::expense(milli,grain.base_price_centimes as u64);
                    // The source seller receives precisely the importer's expenditure.
                    wholesaler -= bill; foreign_cash += bill;
                }
            } else {
                let hours = shift.available_labor_hours();
                receipt = shift.extract(wheat,supply_limit,1.,Some(id));
                assert!((hours - shift.available_labor_hours() - receipt).abs() < 1e-9);
                // Only real land/harvest/labor can add grain to this fixture.
                source += receipt;
            }
            source -= receipt; shelf[0].inventory += receipt; delivery += receipt;
            let (demand,bought,spent) = local.settle_class_purchases(std::slice::from_ref(grain),&mut shelf,&[1.],None,[1.,0.,0.,0.,0.],[0.;5],0.,0.,None).unwrap();
            assert_eq!(spent.fract(),0.); producer += spent as u64; eaten += bought[0];
            assert!((demand[0]-1.).abs() < 0.001001, "daily basket {demand:?}");
            scarce += usize::from(demand[0] - bought[0] > 1e-12);
            let pantry = local.seasonal.private("wheat");
            if pantry > deposited {deposited = pantry;}
            if pantry > 0. {funded_grain_days += 1;}
            // Excess is shipped outside, not erased; ownership is recorded.
            let reserve = grain.target_stock_days.max(local.reserve_shelf("wheat"));
            let milli = (1000.*(shelf[0].inventory-reserve).max(0.).min(external_buyer as f64/price)).floor() as u64;
            let sell = milli as f64 / 1000.;
            let bill = crate::formal_household::demand::expense(milli,grain.base_price_centimes as u64);
            external_buyer -= bill; producer += bill;
            outgoing += sell; shelf[0].inventory -= sell;
            let mut lost = shelf[0].inventory * 0.0005; shelf[0].inventory -= lost;
            if let Some(held) = local.seasonal.pantry.get_mut("wheat") {
                let loss = held[0] * 0.0005; lost += loss; held[0] -= loss;
            }
            losses += lost;
            let goods = if port {801.} else {1.+delivery};
            assert!((source+outgoing+losses+eaten+shelf[0].inventory+local.seasonal.private("wheat")-goods).abs() <= goods * 1e-12);
            assert_eq!(local.household_cash.fract(),0.);
            assert_eq!(local.household_cash as u64 + producer + wholesaler + foreign_cash + external_buyer, cash as u64 + 200_000);
            csv.push_str(&format!("{day},{receipt},1,{},{},{},{},{lost},{spent}\n",demand[0],bought[0],shelf[0].inventory,pantry));
        }
        if let Ok(dir) = std::env::var("WWO_RESERVE_CURVES") {
            std::fs::write(std::path::Path::new(&dir).join(format!("port-{port}-adaptive-{seasonal}-cap-{supply_limit}-cash-{cash}.csv")),csv).unwrap();
        }
        eprintln!("SEASONAL 365 port={port} adaptive={seasonal} limit={supply_limit} cash={cash} shortage_days={scarce} eaten={eaten:.5}/365 delivered={delivery:.5} peak_paid_pantry={deposited:.5} pantry_days={funded_grain_days}");
        (scarce,eaten,deposited)
    }

    #[test]
    fn seasonal_reserve_rejected_duplicate_checkout_cannot_create_private_stock() {
        let (mut m, mut wheat)=household_fixture();
        wheat.commodity_id="wheat".into(); wheat.category="agricultural_food".into();
        let h=crate::l0_seasons::reserve::Horizon {days:30,stocking:true};
        m.seasonal.windows.insert("wheat".into(),(h,1.));
        let mut rows=[CommodityState {inventory:5.,price_centimes:100,..Default::default()}];
        let mut ledger=Ledger::initialize_people([]).unwrap();
        ledger.open_firm("firm:mill","account:mill",0).unwrap();
        ledger.open_household_accounts("town",[10_000,0,0,0,0]).unwrap();
        let execute=|m:&mut LocalMarket,rows:&mut [CommodityState],ledger:&mut Ledger| {
            m.settle_class_purchases(std::slice::from_ref(&wheat), rows,&[1.],None,
                [1.,0.,0.,0.,0.],[0.;5],0.,0.,Some(Checkout::Direct {ledger,
                center:"town",market:"market",minute:1440}))
        };
        execute(&mut m,&mut rows,&mut ledger).unwrap();
        assert_eq!(m.seasonal.private("wheat"),3.);
        // A later delivery is present, but this day's receipt already exists.
        rows[0].inventory=10.;
        let before=serde_json::to_vec(&m.seasonal).unwrap();
        let cash=ledger.snapshot();
        assert!(execute(&mut m,&mut rows,&mut ledger).is_err());
        assert_eq!(serde_json::to_vec(&m.seasonal).unwrap(),before);
        assert_eq!(rows[0].inventory,10.);
        assert_eq!(ledger.snapshot(),cash);
    }

    #[test]
    fn seasonal_reserve_temperate_365_and_real_failed_harvest() {
        let old=seasonal_curve(false,false,8.,100_000.);
        let new=seasonal_curve(false,true,8.,100_000.);
        assert!(old.0>200 && new.0==0 && new.2>200.);
        assert!(seasonal_curve(false,true,1.,100_000.).0>200);
    }
    #[test]
    fn seasonal_reserve_frozen_port_365_and_unfunded_household() {
        let old=seasonal_curve(true,false,10.,100_000.);
        let new=seasonal_curve(true,true,10.,100_000.);
        assert!(old.0>30 && new.0==0 && new.2>30.);
        let empty=seasonal_curve(true,true,10.,0.);
        assert_eq!(empty,(365,0.,0.));
    }

    #[test]
    fn p73b_reorder_never_double_counts_transit_stock_cash_or_wages() {
        assert_eq!(reorder_value(10.,3.,7.,200.),0.);
        let need = reorder_value(10.,3.,4.5,200.);
        assert_eq!(need,500.);
        assert_eq!(reorder_room(need,500,900.,10.,100.),0);
        assert_eq!(reorder_room(need,100,350.,50.,300.),0);
        assert_eq!(reorder_room(need,100,350.,50.,200.),100);
        assert_eq!(reorder_room(need,100,901.,50.,200.),400);
        assert_eq!(reorder_room(need,100,0.,0.,0.),0);
    }

    #[test]
    fn p73b_retail_draw_follows_real_inventory_sales_and_does_not_pay_again() {
        let (mut town, _) = household_fixture();
        let mut book = Ledger::initialize_people([]).unwrap();
        book.open_firm("firm:mill", "account:mill", 0).unwrap();
        book.open_household_accounts("town", [1000, 0, 0, 0, 0]).unwrap();
        let minute = MINUTES_PER_DAY;
        let mut accounts = [ClassAccount { unpaid_income: Some(0.), ..Default::default() }; 5];
        accounts[0].unpaid_income = Some(100.);
        accounts[0].spending = 1000.;
        let mut net = 980.;
        let shares = [0.5,0.5,0.,0.,0.];
        let tax = accrue_retail_draw(&mut accounts, shares, &mut net, 200., 0.1);
        assert_eq!((net,tax), (300.,68.));
        // A pre-existing wage and a future shift reduce the distributable sale.
        let accrued = accounts.iter().map(|a| a.unpaid_income.unwrap()).sum::<f64>();
        assert!((accrued - 712.).abs() < 1e-8);
        assert_eq!(accrue_retail_draw(&mut accounts, shares, &mut net, 200., 0.1), 0.);
        town.class_accounts = Some(accounts);
        town.close_retail_income(&mut book, "town", "market", minute).unwrap();
        assert_eq!(town.household_cash, 0., "no ledger sale, no payout");
        book.pay_household_orders(LocalPopulation { center: "town" }, "market", minute, [1000,0,0,0,0]).unwrap();
        let base = book.base_money();
        town.close_retail_income(&mut book, "town", "market", minute).unwrap();
        assert!((711. ..=712.).contains(&town.household_cash));
        assert!(town.class_accounts.unwrap()[1].cash > 0.);
        assert_eq!(book.cash_conservation(), (1000,1000));
        assert_eq!(book.base_money(),base);
        let mut restored = Ledger::restore(&book.snapshot(), true).unwrap();
        assert!(town.close_retail_income(&mut restored, "town", "market", minute).is_err());
        assert_eq!(restored.snapshot(),book.snapshot());
    }

    #[test]
    fn p73b_operating_income_cannot_dilute_wages_or_pay_absent_classes() {
        let shares = [0.45,0.4,0.1,0.05,0.];
        let wages = earned_shares(shares, 500., 0.);
        let sales = earned_shares(shares, 0., 200.);
        let together = earned_shares(shares, 500., 200.);
        for i in 0..5 { assert!((together[i]-wages[i]-sales[i]).abs() < 1e-9); }
        assert!(wages[0] > 250. && sales[1] > sales[3]);
        assert_eq!(together[4],0.);
        assert!((together.iter().sum::<f64>()-700.).abs()<1e-9);
        assert_eq!(earned_shares(shares,0.,0.),[0.;5]);
    }

    #[test]
    fn small_cohort_carries_clothing_salt_and_scaled_orders_to_ledger_checkout() {
        let (mut market, _) = household_fixture();
        let goods = [("clothing", 850), ("salt", 55), ("rye", 100), ("soap", 200)].map(|(id, price)| {
            let (_, mut good) = household_fixture();
            good.commodity_id = id.into();
            good.base_price_centimes = price;
            good
        });
        let mut stock = goods.each_ref().map(|g| CommodityState {
            inventory: 1., price_centimes: g.base_price_centimes, ..Default::default()
        });
        let mut ledger = Ledger::initialize_people([]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 0).unwrap();
        ledger.open_household_accounts("town", [0, 0, 0, 100, 0]).unwrap();
        // 111 owners, 85 adult equivalents. A small ordinary order also
        // crosses the threshold only after applying the preference factor.
        let needs = [111. * 1.55 / 365_000., 85. * 0.010 / 1000., 0.00125, 0.00008];
        let checkout = |market: &mut LocalMarket, stock: &mut [CommodityState], ledger: &mut Ledger, day| {
            market.settle_class_purchases(&goods, stock, &needs, None, [0., 0., 0., 1., 0.],
                [0.; 5], 0., 0., Some(Checkout::Direct { ledger, center: "town", market: "market",
                    minute: day * MINUTES_PER_DAY }))
        };
        let mut spent = 0;
        let mut soap = 0.;
        for day in 1..=4 {
            let (orders, bought, paid) = checkout(&mut market, &mut stock, &mut ledger, day).unwrap();
            assert_eq!(orders, bought);
            assert_eq!(bought[0], if day == 3 { 0.001 } else { 0. });
            assert_eq!(bought[1], if day > 1 { 0.001 } else { 0. });
            assert_eq!(bought[2], if day == 4 { 0.002 } else { 0.001 });
            soap += bought[3];
            assert!(market.household_remainders.values().all(|v| v[0..3] == [0; 3] && v[4] == 0));
            let minute = day * MINUTES_PER_DAY;
            assert!(ledger.has_payment(&format!("household-retail:town:{minute}:3"),
                "account:cohort:producers:town:3", "account:market_receipts:market", paid as i64, "purchase", "town"));
            spent += paid as i64;
            assert_eq!(ledger.household_wallets("town", minute).unwrap()[3].cash, 100 - spent);
            assert_eq!(ledger.cash_conservation(), (100, 100));
            println!("owners=111 day={day} bought_clothing_salt_rye_soap={bought:?} paid={paid}");
        }
        assert!(soap > 0.);
        let before = market.household_remainders.clone();
        assert!(checkout(&mut market, &mut stock, &mut ledger, 4).is_err());
        assert_eq!(market.household_remainders, before);
    }

    #[test]
    fn household_opening_cash_uses_local_survival_prices_and_posts_once() {
        let (mut market, _) = household_fixture();
        market.goods.insert("coal".into(), CommodityState { price_centimes: 80, ..Default::default() });
        let pop = LocalInputs {
            resources: resources::ResourceDay::new(0, &Default::default(), 0, 1., &BTreeMap::new(), |_| true),
            people: 8., classes: [0.25, 0.25, 0.125, 0.125, 0.25],
            reserved_household_cash: [0.; 5], hours: 0.,
            basket: BTreeMap::from([("coal", 2.), ("milk", 10.)]),
            technology: Productivity::default(),
        };
        let mut ledger = Ledger::initialize_people([]).unwrap();
        let before = ledger.snapshot();
        // Without regional batch support even the preceding issue must roll back.
        assert!(market.open_household_cash(&mut ledger, "town", &pop).is_err());
        assert_eq!(ledger.snapshot(), before);
        assert!(market.class_accounts.is_none());
        ledger.open_firm("firm:mill", "account:mill", 0).unwrap();
        market.open_household_cash(&mut ledger, "town", &pop).unwrap();
        let wallets = ledger.household_wallets("town", 0).unwrap();
        assert_eq!(wallets.map(|w| w.available), [280, 360, 240, 280, 280]);
        assert_eq!(ledger.cash_conservation(), (1440, 1440));
        assert_eq!(ledger.monetary_vouchers().len(), 1);
        assert!(ledger.producer_budgets(1).is_empty());
        let saved = ledger.snapshot();
        assert!(market.open_household_cash(&mut ledger, "town", &pop).is_err());
        assert_eq!(ledger.snapshot(), saved);
        ledger.pay_household_orders(LocalPopulation { center: "town" }, "market", 1, [10, 0, 0, 0, 0]).unwrap();
        assert!(ledger.open_household_accounts("other", [1; 5]).is_err());
        assert_eq!(ledger.cash_conservation(), (1440, 1440));
    }

    #[test]
    fn resident_payout_checkout_ignores_statistical_cash_and_spends_only_free_ledger_funds() {
        let (mut market, coal) = household_fixture();
        let mut stock = [CommodityState { inventory: 1., price_centimes: 100, ..CommodityState::default() }];
        let mut ledger = Ledger::initialize_people([]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 150).unwrap();
        let vouchers = ledger.monetary_vouchers().len();
        let checkout = |node: &mut LocalMarket, rows: &mut [CommodityState], ledger: &mut Ledger, minute| {
            node.settle_class_purchases(std::slice::from_ref(&coal), rows, &[1.], None,
                [1., 0., 0., 0., 0.], [10., 0., 0., 0., 0.], 100., 0.,
                Some(Checkout::Direct { ledger, center: "town", market: "market", minute }))
        };
        market.income = 10_000.;
        assert_eq!(checkout(&mut market, &mut stock, &mut ledger, 1).unwrap().2, 0.);
        assert_eq!(market.household_cash, 10.); // only the legacy passenger hold
        assert_eq!(stock[0].inventory, 1.);
        ledger.pay_private_income("account:mill", "town", "mill", 2, 100, "wage").unwrap();
        ledger.pay_private_income("account:mill", "town", "mill", 2, 50, "dividend").unwrap();
        let worker = "account:cohort:producers:town:0";
        ledger.reserve("rent", worker, 30).unwrap();
        let (_, bought, spent) = checkout(&mut market, &mut stock, &mut ledger, 2).unwrap();
        assert_eq!((bought, spent), (vec![0.6], 60.));
        assert!(ledger.has_payment("household-retail:town:2:0", worker,
            "account:market_receipts:market", 60, "purchase", "town"));
        assert_eq!(market.household_cash, 90.);
        assert_eq!(ledger.default_account("cohort:producers:town:3").unwrap().cash, 50);
        assert_eq!(ledger.default_account("cohort:producers:town:0").unwrap().available, 10);
        let saved = ledger.snapshot();
        let mut restored = Ledger::restore(&saved, true).unwrap();
        assert!(checkout(&mut market, &mut stock, &mut restored, 2).is_err());
        assert_eq!(restored.snapshot(), saved);
        assert_eq!(stock[0].inventory, 0.4);
        assert!(restored.move_household_savings("town", "next", 1, 3, [11, 0, 0, 0, 0]).is_err());
        assert_eq!(restored.snapshot(), saved);
        restored.move_household_savings("town", "next", 1, 3, [10, 0, 0, 0, 0]).unwrap();
        assert_eq!(restored.default_account("cohort:producers:town:0").unwrap().available, 0);
        assert_eq!(restored.default_account("cohort:producers:next:0").unwrap().cash, 10);
        assert_eq!(restored.monetary_vouchers().len(), vouchers);
        assert_eq!(restored.cash_conservation(), (150, 150));

        market.close_retail_income(&mut ledger, "town", "market", 2).unwrap();
        let worker = market.class_accounts.unwrap()[0];
        assert_eq!((worker.cash, worker.closing_income), (100., Some(60)));
        assert_eq!(worker.unpaid_income, Some(9940.));
        market.income = 0.;
        assert_eq!(checkout(&mut market, &mut stock, &mut ledger, 3).unwrap().2, 40.);
        let worker = market.class_accounts.unwrap()[0];
        assert_eq!((worker.income, worker.cash, worker.closing_income), (60., 60., None));
        assert_eq!(worker.unpaid_income, Some(9940.));
        assert_eq!(ledger.default_account("cohort:producers:town:0").unwrap().cash, 60);
        assert_eq!(ledger.cash_conservation(), (150, 150));
    }

    #[test]
    fn v164_weekly_residual_preserves_unpaid_wage_fraction() {
        let (mut town, coal) = household_fixture();
        let country = CountryInputs {
            income: 2200, confidence: 10_000, agriculture: 100, industry: 100, minerals: [70; 5],
        };
        let catalog = MarketInputs::load(BTreeMap::from([(town.unit.clone(), country)])).unwrap();
        let mut economy = MacroEconomy::initialize(Arc::new(catalog), &BTreeMap::from([(town.unit.clone(), 1)]));
        let market = economy.markets[&town.unit].id.clone();
        let pop = LocalInputs {
            resources: resources::ResourceDay::new(0, &Default::default(), 0, 1., &BTreeMap::new(), |_| true),
            people: 1., hours: 0., classes: [1., 0., 0., 0., 0.], reserved_household_cash: [0.; 5],
            basket: BTreeMap::new(), technology: Productivity::default(),
        };
        let mut ledger = Ledger::initialize_people([]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 0).unwrap();
        ledger.open_household_accounts("town", [11, 0, 0, 0, 0]).unwrap();
        let minute = 7 * MINUTES_PER_DAY;
        let prior = minute - MINUTES_PER_DAY;
        ledger.pay_household_orders(LocalPopulation { center: "town" }, &market, prior, [11, 0, 0, 0, 0]).unwrap();
        let wage = [2.75, 0., 0., 0., 0.];
        town.background_wages.accrue(prior, WorkSource { kind: WorkKind::Factory, operation: "mill".into() }, 1., wage).unwrap();
        town.class_accounts = Some(wage.map(|q| ClassAccount { unpaid_income: Some(q), ..Default::default() }));
        town.household_cash = 0.;
        town.producer_cash = 8.;
        economy.local.insert("town".into(), town);
        let shares = pop.classes;
        economy.settle_producer_payouts(&mut ledger, minute, BTreeMap::new(), &BTreeMap::from([("town".into(), pop)])).unwrap();
        let town = economy.local.get_mut("town").unwrap();
        assert_eq!(town.class_accounts.unwrap()[0].unpaid_income, Some(10.75));
        let mut shelf = [CommodityState { price_centimes: 100, ..Default::default() }];
        town.settle_class_purchases(&[coal], &mut shelf, &[1.], None, shares, [0.; 5], 0., 0.,
            Some(Checkout::Direct { ledger: &mut ledger, center: "town", market: &market, minute })).unwrap();
        let worker = town.class_accounts.unwrap()[0];
        assert_eq!((worker.income, worker.cash, town.producer_cash), (10., 10., 0.));
        assert_eq!(worker.unpaid_income, Some(0.75));
        assert_eq!(town.background_wages.factory_fraction("mill")[0], 0.75);
        assert_eq!(ledger.cash_conservation(), (11, 11));
    }

    #[test]
    fn v164_late_household_postings_budget_once_and_restore() {
        let (mut market, coal) = household_fixture();
        let center = "zone:market:town";
        let mut ledger = Ledger::initialize_people([]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 1_000).unwrap();
        ledger.open_household_accounts(center, [25,0,10,0,0]).unwrap();
        market.class_accounts = Some([ClassAccount {unpaid_income:Some(0.), ..Default::default()};5]);
        // The manual and salaried class already earned this cash before the late window.
        let a=market.class_accounts.as_mut().unwrap();
        a[0].cash=25.; a[2].cash=10.; market.household_cash=35.;
        ledger.pay_private_income("account:mill",center,"early",1440,25,"wage").unwrap();
        let start=ledger.household_income_cursor();
        // Representative genuine post-checkout freight wage, school wage, proprietor dividend.
        let worker=ledger.opening_class_account(center,0).unwrap();
        let teacher=ledger.opening_class_account(center,2).unwrap();
        ledger.transfer("oil-unload:7:wage","account:mill",&worker,160,1440,"wage","station:1").unwrap();
        ledger.transfer("school:term:pay","account:mill",&teacher,50,1440,"wage","catchment:1").unwrap();
        market.post_public_instruction(50).unwrap();
        ledger.pay_private_income("account:mill",center,"late",1440,30,"dividend").unwrap();
        // A real non-income receipt changes the wallet but not receipt attribution.
        ledger.transfer("not-pay","account:mill",&worker,10,1440,"goods","item").unwrap();
        let rows=ledger.later_household_earnings(start,1440).unwrap();
        assert_eq!(rows.len(),1);
        assert_eq!(rows[center],[160,0,50,30,0]);
        let before=ledger.cash_conservation();
        // A remittance refreshes only its own class. The proprietor's
        // dividend is still absent from the mirror and school pay is tagged.
        let cash=ledger.household_wallets(center,1440).unwrap().map(|w|w.cash);
        let accounts=market.class_accounts.as_mut().unwrap();
        accounts[0].cash=cash[0] as f64;
        market.household_cash=accounts.iter().map(|a|a.cash).sum();
        // An old passenger manifest can still pin a fractional balance.
        let mut frozen=market.clone();
        frozen.class_accounts.as_mut().unwrap()[3].cash=30.5;
        frozen.household_cash+=30.5;
        frozen.accept_late_earnings(rows[center],cash,[0.,0.,0.,30.5,0.]).unwrap();
        assert_eq!((frozen.class_accounts.unwrap()[3].cash,frozen.household_cash),(30.5,310.5));
        market.accept_late_earnings(rows[center],cash,[0.;5]).unwrap();
        let a=market.class_accounts.unwrap();
        assert_eq!((a[0].cash,a[3].cash,market.household_cash),(220.,30.,310.));
        assert_eq!(a.map(|r|r.closing_income.unwrap_or(0)),[160,0,50,30,0]);
        assert_eq!(a.map(|r|r.income as i64),[160,0,50,30,0]);
        assert_eq!(a[2].cash,60.); // no double school payment or credit.
        assert_eq!(a[0].living.surplus,160);
        // Controlled before/after: same cash, prices, basic need and shelf. Only
        // classification of the verified wage changes the next real basket.
        use crate::formal_household::demand::{self,Account,Good};
        let goods=[("bread",100),("soap",100)].map(|(id,price)| Good {
            tier:demand::tier(id).unwrap(),staple:id=="bread",price,reference_price:price,
        });
        let baskets=std::array::from_fn(|i|if i==0 {vec![1000,20000]}else{vec![0,0]});
        let real=ledger.household_wallets(center,2880).unwrap()[0];
        let buy=|income:u64| {
            let mut budgets=[Account::default();5];
            budgets[0]=Account{cash:real.available as u64,income,spending:0};
            let mut stock=[1000,20000];
            let purchases=demand::settle(&goods,&baskets,&mut stock,&mut budgets);
            assert_eq!(budgets[0].cash+budgets[0].spending,real.available as u64);
            (purchases.by_class[0][0],purchases.by_class[1][0],budgets[0].spending)
        };
        let baseline=buy(real.income as u64);
        let fixed=buy((real.income+a[0].closing_income.unwrap()) as u64);
        assert_eq!((baseline.0,fixed.0),(1000,1000));
        assert!(fixed.1>baseline.1 && fixed.2>baseline.2);
        assert!(ledger.later_household_earnings(ledger.household_income_cursor(),1440).unwrap().is_empty());
        let mut restored=Ledger::restore(&ledger.snapshot(),true).unwrap();
        let restored_classes=serde_json::from_value(serde_json::to_value(a).unwrap()).unwrap();
        market.class_accounts=Some(restored_classes);
        assert_eq!(market.class_accounts.unwrap().map(|a|a.cash),restored.household_wallets(center,2880).unwrap().map(|w|w.cash as f64));
        assert_eq!(ledger.household_wallets(center,2880).unwrap()[0].income,0); // old minute-only read.
        let mut shelf=[CommodityState{inventory:0.,price_centimes:100,..Default::default()}];
        let quote=|m:&mut LocalMarket,l:&mut Ledger,s:&mut [CommodityState],minute|
            m.settle_class_purchases(std::slice::from_ref(&coal),s,&[1.],None,[1.,0.,0.,0.,0.],[0.;5],0.,0.,
                Some(Checkout::Direct{ledger:l,center,market:"local",minute}));
        quote(&mut market,&mut restored,&mut shelf,2880).unwrap();
        assert_eq!(market.class_accounts.unwrap()[0].income,160.);
        assert_eq!(market.class_accounts.unwrap()[2].income,50.);
        assert_eq!(market.class_accounts.unwrap()[3].income,30.);
        quote(&mut market,&mut restored,&mut shelf,4320).unwrap();
        assert_eq!(market.class_accounts.unwrap()[0].income,0.);
        assert_eq!(before,restored.cash_conservation());
        assert_eq!(before.0,before.1);
    }

    #[test]
    fn household_purchases_cannot_spend_departed_families_savings() {
        let (mut market, coal) = household_fixture();
        let mut stock = [CommodityState { inventory: 1., price_centimes: 100, ..CommodityState::default() }];
        let (_, bought, spent) = market.settle_class_purchases(std::slice::from_ref(&coal), &mut stock, &[1.], None, [1., 0., 0., 0., 0.], [40., 0., 0., 0., 0.], 0., 0., None).unwrap();
        assert_eq!(bought, [0.6]);
        assert_eq!(spent, 60.);
        assert_eq!(market.household_cash, 40.);
        assert_eq!(market.class_accounts.unwrap()[0].cash, 40.);
        assert_eq!(stock[0].inventory, 0.4);

        stock[0].inventory = 0.117_f64.next_down();
        let (_, bought, spent) = market.settle_class_purchases(&[coal], &mut stock, &[1.], None, [1., 0., 0., 0., 0.], [0.; 5], 0., 0., None).unwrap();
        assert_eq!(bought, [0.117]);
        assert_eq!(spent, 12.);
        assert_eq!(market.household_cash, 28.);
        assert_eq!(stock[0].inventory, 0.);
    }
}

impl MacroEconomy {
    #[cfg(test)]
    pub(crate) fn pending_factory_output(&self, center: &str, good: &str) -> (i64, i64) {
        let total = self.industrial_output_milli.get(center)
            .and_then(|rows| rows.get(good)).copied().unwrap_or_default();
        let node = &self.local[center];
        let origin = node.named_origin_milli.get(good).copied().unwrap_or_default();
        (total, origin)
    }

    pub(crate) fn factory_credit(&self, center: &str, site: &str) -> Option<(&str, i64, i64, i64)> {
        self.local.get(center)?.factory_payables.get(site)
            .map(|bill| (bill.account.as_str(), bill.minute, bill.prior, bill.remaining))
    }

    pub(crate) fn record_factory_shift(&mut self, center: &str, site: &str,
        suppliers: BTreeMap<String, [f64; 2]>, hours: f64, payroll: f64,
    ) {
        if let Some(node) = self.local.get_mut(center) {
            track_shift(&mut node.background_shifts, WorkKind::Factory, site, hours, payroll, 0.);
            for (good, [hours, wages]) in suppliers {
                let kind = resource_kind(&self.inputs.commodities[self.inputs.indexes[&good]].category);
                track_shift(&mut node.background_shifts, kind, &format!("direct:{good}"), hours, wages, 0.);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn check_background_wages(&self) -> io::Result<usize> {
        for market in self.local.values() { market.background_wages.validate()?; }
        Ok(self.local.values().filter(|node| !node.background_wages.is_empty()).count())
    }

    pub(crate) fn is_staple(&self, good: &str) -> bool { staple(good) }
    pub(crate) fn relief_limit(&self, center: &str, good: &str) -> i64 {
        if !staple(good) { return 0; }
        self.local_good(center, good).map_or(0, |r| {
            (r.unmet.min(r.inventory).max(0.) * 1000.).floor().min(1_000_000_000.) as i64
        })
    }

    /// Distribute a paid lot against the current day's unfilled household meals.
    /// The statistical sale already removed this stock. Amend the same day's
    /// ten-day moving averages by just the incremental fulfilled share.
    pub(crate) fn distribute_relief(&mut self, unit: &str, center: &str, good: &str, milli: i64,
        pay: impl FnOnce(i64) -> io::Result<()>) -> io::Result<(i64,i64)> {
        if milli <= 0 || milli > self.relief_limit(center,good) {
            return Err(invalid("relief exceeds existing staple stock or unsettled household meals"));
        }
        let bill = self.credit_purchase(unit, center, good, milli, pay)?;
        let delivered = milli as f64 / 1000.;
        #[cfg(test)]
        {
            split::reclassify_spot(center, good, delivered);
            split::post(Some(center), good, Kind::Household, delivered);
        }
        let node = self.local.get_mut(center).unwrap();
        if let Some(receipt) = &mut node.class_checkout {
            let record = receipt.entry(good.to_owned()).or_insert_with(|| ClassCheckout {
                food_sources: Some(FoodSources::default()), ..Default::default()
            });
            record.public_rations = true;
            // Don't fabricate a source breakdown when amending a legacy receipt.
            if let Some(sources) = &mut record.food_sources { sources.public_issue += delivered; }
        }
        let item = &self.inputs.commodities[self.inputs.indexes[good]];
        let mut food_target = 0.;
        let mut basic_target = 0.;
        for g in &self.inputs.commodities {
            let demand = node.goods[&g.commodity_id].demanded;
            food_target += demand * energy(&g.commodity_id) * f64::from(g.unit_mass_kg);
            if essential(&g.commodity_id) { basic_target += demand * g.base_price_centimes as f64; }
        }
        if food_target > 0. {
            node.nutrition = (node.nutrition + delivered * energy(good) * f64::from(item.unit_mass_kg) / food_target / 10.).min(1.);
        }
        if basic_target > 0. && essential(good) {
            node.satisfaction = (node.satisfaction + delivered * item.base_price_centimes as f64 / basic_target / 10.).min(1.);
        }
        let market = self.markets.get_mut(unit).unwrap();
        let domestic = market.commodities.get_mut(good).unwrap();
        for row in [node.goods.get_mut(good).unwrap(), domestic] {
            row.consumed += delivered;
            row.unmet = (row.unmet - delivered).max(0.);
        }
        if let Some(totals) = &mut market.daily_totals {
            totals.consumed += delivered;
            totals.unmet = (totals.unmet - delivered).max(0.);
            totals.refresh_fulfillment();
        }
        Ok(bill)
    }
}

#[cfg(test)]
mod wholesale_reserve_tests {
    use super::*;

    #[test]
    fn wholesale_reserve_rejects_an_unrecorded_debit() {
        let mut audit = WholesaleReserveAudit::open(100.);
        audit.inflow += audit.post(2.);
        assert!(!audit.close(101.));
        assert!(!audit.close(102. - 1e-9));
    }
}

#[cfg(test)]
mod dynamic_pricing_tests {
    use super::*;
    use crate::formal_bootstrap::{InitialWorld, WorldBootstrap};

    const UNITS: [&str; 3] = ["united_states_1900", "german_empire", "empire_of_japan"];

    #[test]
    fn bounded_quotes_require_new_orders_or_new_supply() {
        let good = Commodity {
            commodity_id: "milk".into(), name_zh: "鲜奶".into(), category: "processed_food".into(),
            unit_name_zh: "吨".into(), unit_mass_kg: 1000, base_price_centimes: 110,
            base_daily_units_per_million: 320., income_elasticity_bp: 0,
            international_liquidity_units: 0, trade_class: "local".into(), target_stock_days: 2.,
        };
        let mut row = CommodityState {
            price_centimes: 110, demanded: 100., unmet: 100., ..Default::default()
        };
        row.clear_price(&good, 0., 0., 0., 0.8);
        assert_eq!(row.unit_price(), 110.);
        let mut stopped = row;
        stopped.clear_price(&good, 0., 100., 0., 0.8);
        assert_eq!(stopped.unit_price(), 116.6);
        row.set_price(f64::NAN);
        row.set_price(f64::INFINITY);
        row.clear_price(&good, f64::MAX, f64::MAX, 0., 0.);
        assert_eq!(row.unit_price(), 110.);
        row.inventory = 100.;
        row.clear_price(&good, 0., 0., 0., 0.);
        assert_eq!(row.unit_price(), 110.);
        for (inventory, bids, limit) in [(0., 100., 440.), (100., 0., 27.5)] {
            row.inventory = inventory;
            row.produced = inventory;
            for _ in 0..100 {
                let before = row.price_ticks();
                row.clear_price(&good, 0., bids, 0., 0.);
                assert!((row.price_ticks() - before).abs() <= before / 25 + 1);
                assert!((27.5..=440.).contains(&row.unit_price()));
            }
            assert_eq!(row.unit_price(), limit);
        }
        row.set_price(110.);
        row.produced = 0.;
        row.inventory = 1.;
        row.imports = 1.;
        row.clear_price(&good, 1., 0., 0., 0.);
        assert_eq!(row.unit_price(), 110.);
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Sample {
        price: f64,
        paid: f64,
        pending: f64,
        closing: CommodityState,
    }

    fn advance(world: &mut InitialWorld, centers: &[String]) -> Vec<[Sample; 2]> {
        const GOODS: [&str; 2] = ["clothing", "milk"];
        let day = world.clock().current_day() + 1;
        // Households pay the opening quote. The closing quote applies tomorrow.
        let prices: Vec<_> = centers.iter().map(|center| {
            GOODS.map(|id| world.macro_economy().local[center].goods[id].unit_price())
        }).collect();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock().current_day(), day);
        let (cash, budget) = world.ledger().cash_conservation();
        assert_eq!(cash - budget, 0);
        for market in world.macro_economy().markets().values() {
            let audit = market.wholesale_reserve_audit.unwrap();
            assert_eq!(audit.opening + audit.inflow - audit.rebate - audit.working_capital - audit.closing, 0);
            for (id, row) in &market.commodities {
                assert!(row.inventory >= 0., "day {day} {} {id} stock={}", market.id, row.inventory);
            }
        }
        centers.iter().zip(prices).map(|(center, opening)| {
            let node = &world.macro_economy().local[center];
            if day == 1 || day == 30 {
                for id in ["cotton_cloth", "wool_cloth"] {
                    let input = node.goods[id];
                    println!("{center} {id} day={day} price={} stock={} produced={}",
                        input.unit_price(), input.inventory, input.produced);
                }
            }
            std::array::from_fn(|i| {
                let id = GOODS[i];
                let price = opening[i];
                let [paid, pending] = node.funded_household_orders(id);
                let closing = node.goods[id];
                assert!(closing.unit_price() <= price * 1.06 + 1e-6);
                assert!(closing.unit_price() >= price * 0.96 - 1e-6);
                if day == 1 || day == 30 || (id == "clothing" && closing.produced > 0.) {
                    println!("{center} {id} day={day} price={price:.6} paid={paid:.3} produced={:.6} stock={:.6}",
                        closing.produced, closing.inventory);
                }
                Sample { price, paid, pending, closing }
            })
        }).collect()
    }

    #[test]
    fn thirty_days_of_funded_shortages_and_overstock_replay() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("qing_empire").unwrap();
        let mut saved = world.snapshot();
        let mut centers = Vec::new();
        // Move finished clothing to a peer without changing national stocks or
        // wallets. Start below the cost of cloth. Keep the original milk stocks.
        for unit in UNITS {
            let mut nodes = world.macro_economy().local.iter()
                .filter(|(_, n)| n.unit == unit && n.residents_served > 0.);
            let (peer, peer_node) = nodes.next().unwrap();
            let (center, node) = nodes.max_by(|a, b| a.1.residents_served.total_cmp(&b.1.residents_served)).unwrap();
            let stock = &mut saved["local_markets"];
            stock[peer]["goods"]["clothing"]["inventory"] =
                json!(peer_node.goods["clothing"].inventory + node.goods["clothing"].inventory);
            stock[center]["goods"]["clothing"]["inventory"] = json!(0.);
            stock[center]["goods"]["clothing"]["price_centimes"] = json!(500);
            centers.push(center.clone());
        }
        drop(world);
        let mut world = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        let mut trace = Vec::new();
        for _ in 0..27 { trace.push(advance(&mut world, &centers)); }
        let saved = serde_json::to_vec(&world.snapshot()).unwrap();
        for _ in 27..30 { trace.push(advance(&mut world, &centers)); }
        let final_local = serde_json::to_vec(&world.macro_economy().local).unwrap();
        let final_cash = world.ledger().cash_conservation();
        drop(world);
        let mut restored = bootstrap.restore_native(serde_json::from_slice(&saved).unwrap()).unwrap();
        for expected in &trace[27..] { assert_eq!(&advance(&mut restored, &centers), expected); }
        assert!(serde_json::to_vec(&restored.macro_economy().local).unwrap() == final_local);
        assert_eq!(restored.ledger().cash_conservation(), final_cash);
        // Restarts require both material inputs. At least one catchment must
        // actually produce and sell after the shortage raises its quote.
        assert!(trace.iter().skip(1).any(|day| day.iter().any(|[shirt, _]| {
            shirt.price > 500. && shirt.closing.produced > 0. && shirt.paid > 0.
        })));
        for (i, center) in centers.iter().enumerate() {
            let [short, surplus] = trace[0][i];
            let [clothing, milk] = trace[29][i];
            assert!(short.pending > 0. && short.paid == 0. && short.closing.produced == 0.);
            assert!(clothing.price > short.price, "{center}");
            // Price discovery must work even where cloth is unavailable.
            // The matched-book test below isolates the response with inputs.
            assert!(short.closing.unit_price() > short.price);
            assert!(surplus.closing.inventory > 2. * surplus.paid);
            assert!(milk.price < surplus.price, "{center}");
            assert!(trace.iter().any(|day| day[i][1].paid > surplus.paid &&
                day[i][1].closing.inventory < surplus.closing.inventory), "{center}");
        }
    }

    #[test]
    fn thirty_days_against_unchanged_opening_quotes() {
        // Isolate the price response from migration, imports and changing
        // product mix. All three runs use the same real recipes and accounts.
        let world = WorldBootstrap::load().unwrap().create("qing_empire").unwrap();
        let unit = UNITS[0];
        let mut economy = MacroEconomy::initialize(world.macro_economy().inputs.clone(), world.population_units());
        let center = economy.markets[unit].id.clone();
        economy.open_local(std::iter::once((center.as_str(), unit, world.population_units()[unit])));
        economy.set_test_local_inventory(&center, "clothing", 0.);
        let mut node = economy.local.remove(&center).unwrap();
        node.goods.get_mut("clothing").unwrap().set_price(500.);
        let catalog = &economy.inputs;
        let inputs = LocalInputs {
            resources: resources::ResourceDay::new(0, &Default::default(), 100_000, 1., &BTreeMap::new(), |_| true),
            people: node.residents_served, hours: 100_000.,
            classes: [1., 0., 0., 0., 0.], reserved_household_cash: [0.; 5],
            basket: BTreeMap::from([("clothing", 0.2), ("milk", 1.)]),
            technology: Productivity::default(),
        };
        let mut rows: Vec<_> = catalog.commodities.iter().map(|g| node.goods[&g.commodity_id]).collect();
        let clothes = catalog.indexes["clothing"];
        let milk = catalog.indexes["milk"];
        let initial = rows.clone();
        let mut restarted = false;
        let mut extra_sales = 0.;
        let mut commission = 0.;
        let cash = node.household_cash + node.producer_cash;
        for day in 1..=30 {
            // Reprice one good at a time on an identical opening book.
            let control = |i: usize| {
                let mut fixed = rows.clone();
                fixed[i].set_price(initial[i].unit_price());
                let mut copy = node.clone();
                copy.settle(catalog, &mut Vec::new(), &inputs, &mut fixed, &BTreeMap::new(), 0., 0., BTreeMap::new(), 0., None).unwrap();
                fixed[i]
            };
            let old_clothing = control(clothes);
            let old_milk = control(milk);
            let prices = [rows[clothes].unit_price(), rows[milk].unit_price()];
            commission += node.settle(catalog, &mut Vec::new(), &inputs, &mut rows, &BTreeMap::new(), 0., 0., BTreeMap::new(), 0., None).unwrap().0;
            let [shirt, dairy] = [rows[clothes], rows[milk]];
            restarted |= old_clothing.produced == 0. && shirt.produced > 0. && shirt.consumed > 0.;
            extra_sales += dairy.consumed - old_milk.consumed;
            assert_eq!(WholesaleReserveAudit::ticks(node.household_cash + node.producer_cash + commission - cash), 0);
            assert_eq!(node.funded_household_orders("clothing")[0], shirt.consumed);
            assert_eq!(node.funded_household_orders("milk")[0], dairy.consumed);
            if day == 1 {
                assert!(shirt.produced == 0. && node.funded_household_orders("clothing")[1] > 0.);
            }
            if day == 30 {
                assert!(shirt.produced > 0. && shirt.consumed > 0.);
                assert!(dairy.consumed > old_milk.consumed);
            }
            if day == 1 || day == 30 {
                println!("controlled day={day} clothing price={} paid={} produced={} milk price={} paid={} stock={}",
                    prices[0], shirt.consumed, shirt.produced, prices[1], dairy.consumed, dairy.inventory);
            }
        }
        assert!(restarted && rows[clothes].unit_price() > initial[clothes].unit_price());
        assert!(extra_sales > 0. && rows[milk].unit_price() < initial[milk].unit_price());
        assert!(rows[milk].inventory < initial[milk].inventory);
    }
}
