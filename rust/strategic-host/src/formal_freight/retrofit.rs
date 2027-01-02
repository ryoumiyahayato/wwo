//! Site-owned capital orders use the freight book. One signed payment batch
//! covers every cargo, carrier and duty. Only delivered lots can be installed.
use super::*;
use super::equipment::KitFuel;
use std::cell::OnceCell;
use std::time::{Duration, Instant};
use crate::transport::operations::{BulkRoute, BunkerRoutes};
use crate::formal_bootstrap::bulk_trade::export_reserve;
use crate::formal_bootstrap::production_methods::retrofit_cooperation::Use as MachineUse;
use crate::formal_bootstrap::finance::CustomsEndpoint;
use crate::formal_bootstrap::finance::retrofit_loan::{fund, RetrofitLoan};
use crate::{
    formal_enterprise::IndustrialPlant,
    formal_ledger::PaymentLeg,
    tech_pm::{catalog, ProductionMethod},
};

const PREFIX: &str = "pm-order:";
fn field_machine(hold:&str)->bool {
    parse_key(hold).is_some_and(|(_,_,target,_)|
        matches!(target,"farm_wheat.reaper"|"farm_wheat.tractor"|"farm_wheat.precision"|"farm_maize.row_crop"))
}

#[path = "retrofit/installments.rs"]
mod installments;
#[path = "retrofit/timely.rs"]
mod timely;
#[path = "retrofit/inquiry.rs"]
mod inquiry;
#[path = "retrofit/tranche_coal.rs"]
mod tranche_coal;
use installments::{batch_key, SUFFIX};

// Only the original dispatch belongs to the purchase batch. Rerouting
// payments and refunds have their own receipts, even after a takeover.
#[derive(Default)]
struct KitInvoice {
    payer: String,
    started: Option<i64>,
    receipts: BTreeMap<i64, BTreeSet<String>>,
}

impl KitInvoice {
    fn record(&mut self, world: &InitialWorld, lot: &FreightLot, plant: &IndustrialPlant) -> io::Result<()> {
        let bad = || invalid("设备原合同货款、运费、关税或付款方不符");
        let e = lot.equipment.as_ref().ok_or_else(bad)?;
        let reference = lot.purchase_reference();
        let purchase = format!("purchase:{reference}");
        let owner = world.ledger.payment_party(&purchase, true).ok_or_else(bad)?;
        let account = world.ledger.default_account(owner).ok_or_else(bad)?.account_id;
        if self.receipts.is_empty() {
            self.payer = account.to_owned();
            self.started = e.installed_minute;
        }
        let unit = &world.macro_economy.local.get(&e.source_stock).ok_or_else(bad)?.unit;
        let seller = Ledger::market_account_id(&world.macro_economy.markets().get(unit).ok_or_else(bad)?.id);
        let minute = world.lot_signing_minute(lot).ok_or_else(bad)?;
        let receipts = self.receipts.entry(minute).or_default();
        if owner != lot.owner || self.payer != account || self.started != e.installed_minute
            || !receipts.insert(purchase.clone())
            || !world.ledger.has_payment(&purchase, account, &seller, lot.purchase_centimes, "purchase", &reference)
        { return Err(bad()); }
        world.kit_invoice_at(lot, account, &reference, plant)?;
        if let Some(first) = lot.dispatches.first() {
            first.posted_fare(&world.ledger, account)?;
            let ticket = first.reservation_id;
            if !receipts.insert(format!("transport:fare:{ticket}")) { return Err(bad()); }
            for i in 0..e.duties.len() {
                if !receipts.insert(format!("equipment-duty:{ticket}:{i}")) { return Err(bad()); }
            }
        }
        Ok(())
    }

    fn matches(&self, ledger: &Ledger, hold: &str) -> bool {
        let Some((first, ..)) = parse_key(hold) else { return false };
        self.receipts.contains_key(&first) && self.receipts.iter().all(|(&minute, receipts)| {
            ledger.payment_batch_ids(&batch_key(hold, minute)).is_some_and(|ids|
                ids.len() == receipts.len()
                    && ids.iter().all(|id| id.as_str().is_some_and(|id| receipts.contains(id))))
        })
    }
}

/// Last closed shift, restricted to the current operator's account. Counter
/// turnover is pooled by origin, never credited again to this factory.
#[derive(Default)]
pub struct FactoryStatement {
    pub minute: i64,
    pub workshop_founded_minute: Option<i64>,
    pub current_cash: i64,
    pub prior_cash: i64,
    pub current_due: i64,
    pub prior_due: i64,
    pub materials: i64,
    pub wages: i64,
    pub counter_orders: BTreeMap<String, (i128, i128)>,
    pub machine_minimum_milli: i128,
    pub machine_round_minimum_milli: i128,
    // Steel and rubber use kg. Market dispatches are shared warehouse cargo.
    pub input_gaps: BTreeMap<String, (f64, f64, f64, f64, &'static str)>,
    /// One source at the freight floor: required kg, offerable kg, demand days.
    pub rubber_bounds: Option<(i64, i64, i64)>,
    /// Smallest executable warehouse retry before final allocation, kg and centimes.
    pub rubber_quote: Option<(i64, i64)>,
}

pub struct KitPayment<'a> {
    pub machine_minima: Vec<(String, i64)>,
    pub staged_required_milli: Option<i64>,
    pub lot: &'a FreightLot,
    pub order: &'a str,
    pub minute: i64,
    pub target: &'a str,
    pub installed: Option<(i64, i64)>,
    pub remaining_days: Option<u16>,
    pub completed_minute: Option<i64>,
    pub latest_shift: Option<(i64, i64)>,
    pub duty: i128,
    pub legs: Vec<KitFare<'a>>,
}

pub struct KitFare<'a> {
    pub ticket: u64,
    pub expected_arrival: Option<i64>,
    pub awaiting_release: bool,
    pub from: &'a str,
    pub to: &'a str,
    pub landed: Option<&'a str>,
    pub paid: i64,
    pub refunded: i64,
}

/// Player view omits foreign inventories, treasury balances and unchosen offers.
#[derive(Default, PartialEq, serde::Serialize)]
pub struct RetrofitCashQuote {
    /// Selected quantities at counters already published to this buyer.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub selected_sources_milli: BTreeMap<String, BTreeMap<String, i64>>,
    pub firm: String,
    pub target: String,
    pub installation_centimes: i64,
    pub downtime_days: u16,
    pub machinery_milli: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installment_milli: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previously_paid_milli: Option<i64>,
    /// (industrial supply confirmed at this site, full daily requirement).
    pub power_kwh: Option<(u64, u64)>,
    pub goods_centimes: i64,
    pub fare_centimes: i64,
    pub duty_centimes: i64,
    pub signing_block: Option<&'static str>,
    #[serde(skip)]
    acceptance: Option<CashTerms>,
    pub budget_centimes: i64,
    pub delivered_cost_centimes: Option<i64>,
    pub arrival_minute: Option<i64>,
    pub incomplete_good: Option<String>,
    pub incomplete_good_includes_startup: bool,
    pub local_machine_offer: bool,
    pub routed_machine_offer: bool,
    pub limits: BTreeSet<&'static str>,
    pub outcome: &'static str,
}

// Never restored or exposed to the caller. A fresh allocation, including
// each train's windows and bunker calls, must still match on acceptance.
#[derive(PartialEq)]
struct CashTerms {
    player: String,
    operator: String,
    payer: String,
    current: String,
    scale: u32,
    room: usize,
    booking_revision: u64,
    stock_revision: u64,
    cargo: serde_json::Value,
    shelves: Vec<(f64, f64, i64)>,
}

impl RetrofitCashQuote {
    pub fn can_sign(&self) -> bool {
        self.acceptance.is_some() && self.signing_block.is_none()
            && matches!(self.outcome, "quoted" | "installment_quoted")
    }
}

#[derive(Debug, serde::Serialize)]
pub struct RetrofitCashReceipt {
    pub order: String,
    pub lots: Vec<u64>,
    pub goods_centimes: i64,
    pub fare_centimes: i64,
    pub duty_centimes: i64,
    pub paid_centimes: i64,
    pub arrival_minute: i64,
}

#[derive(Default, serde::Serialize)]
pub(in crate::formal_bootstrap) struct KitInquiry {
    #[serde(skip)]
    preview: Option<i64>,
    #[serde(skip)]
    brief: bool,
    #[serde(skip)]
    counter_only: bool,
    pub quote: RetrofitCashQuote,
    items: BTreeMap<String, KitItem>,
}

#[derive(Default, serde::Serialize)]
struct KitItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    sources: Option<inquiry::Sources>,
    equipment_milli: i64,
    startup_milli: i64,
    local_shelf_milli: i64,
    local_quoted_milli: i64,
    remote_shelf_milli: i64,
    remote_held_or_capped_milli: i64,
    remote_offerable_milli: i64,
    // Independent route ceilings in the first wave, not a joint booking.
    remote_first_wave_quoted_milli: i64,
    matched_milli: i64,
    limits: BTreeSet<&'static str>,
}

impl KitItem {
    fn shortage(&self) -> &'static str {
        let required = self.equipment_milli + self.startup_milli;
        if self.remote_shelf_milli + self.local_shelf_milli < required {
            return if self.startup_milli > 0 { "startup_material_shortfall" } else { "equipment_shelf_shortfall" };
        }
        if self.remote_held_or_capped_milli > 0
            && self.remote_offerable_milli + self.local_shelf_milli < required {
            return "protected_or_capped";
        }
        if self.limits.len() == 1 { return *self.limits.first().unwrap(); }
        if self.startup_milli > 0 { "startup_material_shortfall" } else { "incomplete_kit" }
    }
}

fn incomplete(report: Option<&mut KitInquiry>, reason: &'static str) -> io::Result<Option<Kit>> {
    if let Some(report) = report { report.quote.outcome = reason; }
    Ok(None)
}

// One automatic, budget-limited request may already include a staggered retry.
// Keep the passes separate. Neither the quote nor its partial matches are orders.
#[cfg(feature = "cycle-observer")]
#[derive(Default)]
pub(in crate::formal_bootstrap) struct ReviewKitPass {
    notes: KitInquiry,
    staggered: bool,
    detail: ReviewKitDetail,
}

#[cfg(feature = "cycle-observer")]
#[derive(Default)]
struct ReviewKitDetail {
    remote_scanned: bool,
    remaining_budget: i64,
    stop: Option<&'static str>,
    first_candidate_route: Option<(String, String, String)>,
    wave: Option<(i64, i64, i64)>,
}

#[cfg(feature = "cycle-observer")]
impl ReviewKitPass {
    pub(in crate::formal_bootstrap) fn summary(&self) -> serde_json::Value {
        let good = self.notes.quote.incomplete_good.as_ref();
        let row = good.and_then(|id| self.notes.items.get(id));
        let detail = &self.detail;
        serde_json::json!({
            "staggered": self.staggered, "outcome": self.notes.quote.outcome, "good": good,
            "stop": detail.stop.unwrap_or(self.notes.quote.outcome),
            "required_milli": row.map(|r| r.equipment_milli + r.startup_milli),
            "equipment_milli": row.map(|r| r.equipment_milli),
            "startup_milli": row.map(|r| r.startup_milli),
            "matched_milli": row.map(|r| r.matched_milli),
            "local_shelf_milli": row.map(|r| r.local_shelf_milli),
            "local_quoted_milli": row.filter(|_| detail.wave.is_some() && good.is_some_and(|id| id == "machinery"))
                .map(|r| r.local_quoted_milli),
            "remote_shelf_milli": row.filter(|_| detail.remote_scanned).map(|r| r.remote_shelf_milli),
            "remote_held_or_capped_milli": row.filter(|_| detail.remote_scanned).map(|r| r.remote_held_or_capped_milli),
            "remote_offerable_milli": row.filter(|_| detail.remote_scanned).map(|r| r.remote_offerable_milli),
            "remote_first_wave_quoted_milli": row.filter(|_| detail.wave.is_some()).map(|r| r.remote_first_wave_quoted_milli),
            "limits": row.map(|r| &r.limits),
            "first_candidate_route": detail.first_candidate_route.as_ref().map(|(source, from, to)|
                serde_json::json!({"source": source, "from": from, "to": to})),
            "remaining_budget_centimes": detail.remaining_budget,
            "last_wave": detail.wave.map(|(need, wave, capacity)| serde_json::json!({
                "need_milli": need, "wave_milli": wave, "independent_quotes_milli": capacity
            }))
        })
    }
}

fn source_line<'a>(item: &'a mut Option<&mut KitItem>, source: &str) -> Option<&'a mut inquiry::SourceLine> {
    Some(item.as_deref_mut()?.sources.as_mut()?.at(source))
}

fn note_limit(item: &mut Option<&mut KitItem>, source: &str, limit: &'static str) {
    if let Some(line) = source_line(item, source) { line.blocked(limit); }
    if let Some(item) = item.as_deref_mut() { item.limits.insert(limit); }
}
pub(in crate::formal_bootstrap) struct Kit {
    issued_minute: i64,
    cargo: Vec<(FreightLot, Option<Plan>, String)>,
    pub total: i64,
    pub arrival: i64,
}

impl Kit {
    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn test_shipments_for<'a>(
        &'a self, good: &'a str,
    ) -> impl Iterator<Item = (&'a str, i64, &'a Plan)> {
        self.cargo.iter().filter_map(move |(lot, plan, _)| {
            if lot.good != good { return None; }
            Some((lot.equipment.as_ref()?.source_stock.as_str(), lot.quantity_milli, plan.as_ref()?))
        })
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn test_shipments(
        &self,
    ) -> impl Iterator<Item = (&str, i64, &Plan)> {
        self.cargo.iter().filter_map(|(lot, plan, _)| {
            Some((
                lot.equipment.as_ref().unwrap().source_stock.as_str(),
                lot.quantity_milli,
                plan.as_ref()?,
            ))
        })
    }

    pub(in crate::formal_bootstrap) fn machinery_purchase(&self) -> i64 {
        self.cargo.iter().filter(|(lot, _, _)| lot.good == "machinery")
            .map(|(lot, _, _)| lot.purchase_centimes).sum()
    }

    pub(in crate::formal_bootstrap) fn key(&self) -> &str {
        &self.cargo[0].0.equipment.as_ref().unwrap().hold
    }
}

pub(in crate::formal_bootstrap) struct Order {
    pub target: String,
    pub lines: u32,
    pub ready: bool,
    pub machinery: i64,
    quantities: BTreeMap<String, i64>,
    pub(in crate::formal_bootstrap) key: String,
}

impl Order {
    pub(in crate::formal_bootstrap) fn matches_bill(&self, active: &ProductionMethod, target: &ProductionMethod) -> bool {
        self.ready && self.complete_manifest(active,target)
    }

    fn complete_manifest(&self, active:&ProductionMethod, target:&ProductionMethod) -> bool {
        self.quantities == bill(active, target, self.key.ends_with("|works"))
    }
}

fn terminal(world: &InitialWorld, center: &str) -> Option<String> {
    let unit = &world.macro_economy.local.get(center)?.unit;
    center
        .strip_prefix("market:center:")
        .or_else(|| world.transport.network().area_node(unit))
        .map(str::to_owned)
}

fn bill(active: &ProductionMethod, target: &ProductionMethod, works: bool) -> BTreeMap<String, i64> {
    let mut goods = target.starting_fuel(active);
    // Old orders keep the sealed bill their payer actually bought.
    for (id, &qty) in &target.equipment_milli {
        if works || id == "machinery" {
            *goods.entry(id.clone()).or_default() += i64::from(qty);
        }
    }
    goods
}

impl OwnedEquipment {
    pub(super) fn is_conversion(&self) -> bool {
        self.hold.starts_with(PREFIX)
    }

    fn pending_organization(&self) -> Option<&str> {
        (self.installed_minute.is_none() && self.is_conversion()).then_some(&self.organization)
    }
}

// A slot rounds up, while duty rounds down per invoice. A greedy unit-price
// sort can strand an expensive last milli-unit. Keep the exact cost curve for
// each reachable seller and solve the bounded purchase in milli-units.
struct Supply {
    source: String,
    costs: Vec<i64>,
    plans: BTreeMap<u32, Plan>,
    // Lowest cost per unit as an exact fraction (cost, milli-units).
    floor: (i64, i64),
}

struct KitSource<'a> {
    market: &'a String,
    node: &'a crate::formal_macro::LocalMarket,
    stock: &'a crate::formal_macro::CommodityState,
    surplus: f64,
    terminal: String,
    modes: ModeSet,
    invoices: Vec<(i64, i64)>,
}

// A pre-shift inquiry never returns a bookable Kit. The only prospective
// quantity is the residual after the last payable wave of real shelf stock.
#[derive(Clone)]
struct MachineInquiry<'a> {
    joint: Option<&'a BTreeMap<String, i64>>,
    traffic: MachineUse,
    preview: Option<i64>,
    shelves: &'a BTreeMap<String, f64>,
    future: Option<(&'a str, i64, i64)>,
    minimum_sale: i64,
    shortfall: Option<i64>,
    delivered: Option<(i64, i64)>,
    installation: i64,
}

impl MachineInquiry<'_> {
    fn additional(&self, source: &str) -> i64 {
        if let Some(shares) = self.joint { return shares.get(source).copied().unwrap_or(0); }
        self.future.filter(|&(id, _, _)| id == source).map_or(0, |(_, gap, _)| gap)
    }
}

fn future_machine_price(stock: &crate::formal_macro::CommodityState, q: i64) -> io::Result<(i64, i64)> {
    let ticks = stock.ask_ticks_at(stock.price_centimes);
    if q <= 0 || ticks <= 0 || stock.price_centimes <= 0 { return Err(invalid("invalid machine ask")); }
    let scale = crate::formal_macro::PRICE_SCALE;
    let price = (ticks + scale / 2) / scale;
    let value = i64::try_from(crate::formal_household::demand::precise_expense(q as u64, ticks as u64))
        .ok().filter(|v| (1..=MAX_AMOUNT).contains(v)).ok_or_else(|| invalid("machine price overflow"))?;
    Ok((price, value))
}

// At most 2 MiB of invoice pairs across all suppliers in one kit quote.
// Charge capacity, including spare slots, not just the number of entries.
const KIT_INVOICE_SLOTS: usize = 2 * 1024 * 1024 / std::mem::size_of::<(i64, i64)>();

// Quantities are quoted in order from one in each wave. No dispatch,
// fare or remaining spending authority is part of this prefix.
fn wave_invoice(
    invoices: &mut Vec<(i64, i64)>, spare: &mut usize, split: bool, quantity: i64, ceiling: i64,
    quote: impl FnOnce() -> io::Result<i64>, duty: impl FnOnce(i64) -> i64,
) -> Option<(i64, i64)> {
    let index = (quantity - 1) as usize;
    if let Some(&entry) = invoices.get(index) {
        return (entry.0 <= ceiling).then_some(entry);
    }
    let value = quote().ok()?;
    if value <= 0 || value > ceiling { return None; }
    let entry = (value, duty(value));
    if split && index == invoices.len() {
        let old = invoices.capacity();
        if index == old {
            let extra = old.max(4).min(*spare);
            if extra == 0 || invoices.try_reserve_exact(extra).is_err() {
                return Some(entry);
            }
            *spare = spare.saturating_sub(invoices.capacity() - old);
        }
        invoices.push(entry);
    }
    Some(entry)
}

fn wave_limit(qty: i64, surplus: f64, committed: i64) -> i64 {
    // Keep the original order of floating-point operations at the shelf boundary.
    let remaining = surplus - committed as f64 / 1000.;
    let mut cap = qty.min((remaining * 1000.).floor() as i64);
    if cap as f64 / 1000. > remaining {
        cap -= 1;
    }
    cap
}

// One guard per coarse phase, never per seller, trial quantity or route.
// Drop also records the elapsed portion on early returns and propagated errors.
struct QuotePhase<'a> {
    total: &'a mut Duration,
    start: Instant,
}

impl<'a> QuotePhase<'a> {
    #[inline]
    fn begin<const OBSERVE: bool>(phases: &'a mut [Duration], index: usize) -> Option<Self> {
        if OBSERVE {
            Some(Self { total: &mut phases[index], start: Instant::now() })
        } else {
            None
        }
    }
}

impl Drop for QuotePhase<'_> {
    fn drop(&mut self) {
        *self.total = self.total.saturating_add(self.start.elapsed());
    }
}

#[inline]
fn count_work<const OBSERVE: bool>(work: &mut [u64], index: usize, n: u64) {
    if OBSERVE {
        work[index] = work[index].saturating_add(n);
    }
}

#[derive(Default)]
struct MachineWaves {
    stagger: bool,
    can_defer: bool,
    over_budget: bool,
}

fn landed_order(a: &Supply, b: &Supply) -> std::cmp::Ordering {
    (i128::from(a.floor.0) * i128::from(b.floor.1))
        .cmp(&(i128::from(b.floor.0) * i128::from(a.floor.1)))
}

impl MachineWaves {
    // Count each shelf only once. Later dispatches can use only the remaining
    // stock, and must obtain new slots, fuel and fares in the next iteration.
    fn size(&mut self, sellers: &[Supply], stock: &[i64], need: i64, original: i64) -> i64 {
        if sellers.len() < 2 || stock.iter().sum::<i64>() < need
            || !sellers.iter().zip(stock).any(|(s, &n)| n > s.costs.len() as i64 - 1) {
            return original;
        }
        let mut ranked: Vec<_> = sellers.iter().zip(stock).collect();
        ranked.sort_by(|a, b| landed_order(a.0, b.0));
        let mut remaining = need;
        let mut proposed = 0;
        for (seller, &stock) in ranked {
            let share = remaining.min(stock);
            proposed += share.min(seller.costs.len() as i64 - 1);
            remaining -= share;
            if remaining == 0 { break; }
        }
        if proposed > 0 && proposed < original {
            self.can_defer = true;
            if self.stagger { return proposed; }
        }
        original
    }
}

fn cheapest(sellers: &mut [Supply], need: i64, budget: i64) -> Option<Vec<(usize, i64)>> {
    cheapest_counted::<false>(sellers, need, budget, &mut [])
}

fn cheapest_counted<const OBSERVE: bool>(
    sellers: &mut [Supply], need: i64, budget: i64, work: &mut [u64],
) -> Option<Vec<(usize, i64)>> {
    sellers.sort_by(landed_order);
    // Each state is the cheapest partial invoice for a quantity. A later
    // seller cannot undercut the current price floor, even with free choice
    // of load size. Prune states that cannot beat a complete invoice.
    let mut best = budget.checked_add(1)?;
    let mut partial = BTreeMap::from([(0_i64, (0_i64, Vec::new()))]);
    let mut result = None;
    let mut remaining: i64 = sellers.iter().map(|s| s.costs.len() as i64 - 1).sum();
    for (index, seller) in sellers.iter().enumerate() {
        let cap = seller.costs.len() as i64 - 1;
        remaining -= cap;
        let (cost, units) = seller.floor;
        let mut next = BTreeMap::new();
        for (filled, (paid, path)) in partial.into_iter().rev() {
            let left = need - filled;
            let competitive = |n: i64, room: i64| {
                i128::from(n) * i128::from(cost) <= i128::from(room) * i128::from(units)
            };
            if !competitive(left, best - paid - 1) {
                continue;
            }
            let first = (left - remaining).max(0);
            let last = cap.min(left);
            // The loop below has only continues, no breaks. Both bounds are
            // nonnegative; convert before +1 so even 0..=i64::MAX fits.
            if OBSERVE && first <= last {
                count_work::<OBSERVE>(work, 3, (last - first) as u64 + 1);
            }
            for q in (first..=last).rev() {
                let price = seller.costs[q as usize];
                if price >= best - paid {
                    continue;
                }
                let total = paid + price;
                if let Some(next_seller) = sellers.get(index + 1) {
                    let (p, n) = next_seller.floor;
                    if i128::from(left - q) * i128::from(p)
                        > i128::from(best - total - 1) * i128::from(n)
                    {
                        continue;
                    }
                }
                if q == left {
                    best = total;
                    let mut parts = path.clone();
                    parts.push((index, q));
                    result = Some(parts);
                    continue;
                }

                let state = next.entry(filled + q).or_insert_with(|| (best, Vec::new()));
                if total < state.0 {
                    *state = (total, path.clone());
                    if q > 0 {
                        state.1.push((index, q));
                    }
                }
            }
        }
        partial = next;
        if partial.is_empty() {
            break;
        }
    }
    result
}

// Separate attempts share the immutable live ticket scan. Only the chosen
// waves of a single attempt share provisional calls.
struct FuelBasket<'a> {
    live: &'a OnceCell<KitFuel>,
    staged: Option<KitFuel>,
}

impl<'a> FuelBasket<'a> {
    fn new(live: &'a OnceCell<KitFuel>) -> Self { Self { live, staged: None } }

    fn available(&self, world: &InitialWorld) -> &KitFuel {
        self.staged.as_ref().unwrap_or_else(|| self.live.get_or_init(|| KitFuel::active(world)))
    }

    fn take(&mut self, world: &InitialWorld, plan: &Plan) -> bool {
        if !plan.pooled_steam() || !world.economic_opening.industry_kit_coal() { return true; }
        let live = self.live;
        self.staged.get_or_insert_with(|| live.get_or_init(|| KitFuel::active(world)).clone())
            .check(world, plan, true).is_ok()
    }
}

impl InitialWorld {
    fn quote_kit_freight(&self, primary: &std::sync::Arc<BulkRoute>, modes: ModeSet,
        routes: &mut BunkerRoutes, slots: u32, start: i64, latest: i64,
        mut detail: Option<&mut inquiry::SourceLine>, fuel: &FuelBasket<'_>) -> Result<Plan, &'static str> {
        // Each load checks its own fuel weight. Never reuse a fuel detour
        // as the primary path for the next, heavier lot.
        let supplied = if self.economic_opening.chemnitz_opening() {
            self.transport.bunker_route(primary.clone(), modes, slots, routes,
                |port, kg| if self.economic_opening.industry_kit_coal() {
                    fuel.available(self).supplies(self, port, kg, None)
                } else { self.can_supply_bulk_quay(port, kg) })
        } else { Some(primary.clone()) };
        // When all paths fail, retain the original quote's diagnostic only.
        // Even a priced voyage cannot override a closed loading quay.
        let route = supplied.as_ref().unwrap_or(primary);
        if let Some(line) = detail.as_deref_mut() { line.route(route); }
        let plan = self.transport.quote_bulk(route, slots, start, latest).map_err(|_| "no_transport_slot")?;
        if self.economic_opening.black_sea_opening()
            && plan.route().legs.iter().any(|leg| leg.mode == crate::transport::TransportMode::Shipping)
        {
            let mut failure = "no_steam_service";
            let priced = self.transport.price_pooled_steam(plan, Traffic::PlayerFreight, latest, |shore, kg| {
                self.macro_economy.quote_pooled_call(&self.transport, shore, kg).map_err(|err| {
                    failure = if let Some(line) = detail.as_deref_mut() {
                        line.bunker_failure(self, shore, kg)
                    } else if self.macro_economy.pooled_bunker_market(&self.transport, shore).is_none() {
                        "no_bunker_market"
                    } else { "no_bunker_quote" };
                    err
                })
            }).map_err(|_| failure)?;
            if self.economic_opening.industry_kit_coal() && supplied.is_some() {
                let held = fuel.available(self);
                if let Err(blocked) = held.verify(self, &priced) {
                    let other = self.transport.bunker_route(primary.clone(), modes, slots,
                        &mut BunkerRoutes::default(), |port, kg| held.supplies(self, port, kg, Some(blocked)))
                        .ok_or("no_bunker_quote")?;
                    let next = self.transport.quote_bulk(&other, slots, start, latest)
                        .map_err(|_| "no_transport_slot")?;
                    let next = self.macro_economy.quote_pooled_sea(&self.transport, next,
                        Traffic::PlayerFreight, latest).map_err(|_| "no_bunker_quote")?;
                    held.verify(self, &next).map_err(|_| "no_bunker_quote")?;
                    if let Some(line) = detail { line.route(&other); }
                    return Ok(next);
                }
            }
            return supplied.map(|_| priced).ok_or("no_steam_service");
        }
        supplied.map(|_| plan).ok_or("no_steam_service")
    }

    fn local_machine_orders(&self) -> bool {
        use crate::formal_bootstrap::EconomicOpening;
        self.economic_opening.joint_industry_rules() || matches!(self.economic_opening,
            EconomicOpening::EquipmentWorks1900V2 | EconomicOpening::ParisClichyEquipment1900V2)
    }

    #[cfg(test)]
    fn local_machine_supply(
        &self, center: &str, polity: &str, qty: i64, limit: i64, pending: i64,
    ) -> Option<Supply> {
        self.local_machine_curve(center, polity, qty, limit, pending, &mut None, 0)
    }

    fn local_machine_curve(
        &self, center: &str, polity: &str, qty: i64, limit: i64, pending: i64,
        item: &mut Option<&mut KitItem>, additional: i64,
    ) -> Option<Supply> {
        if !self.local_machine_orders() || !center.starts_with("market:center:") { return None; }
        let node = self.macro_economy.local.get(center).filter(|n| n.unit == polity)?;
        let stock = node.goods.get("machinery")?;
        let mut quote = self.macro_economy.construction_input_quotes(
            polity, center, "machinery", Some(stock));
        let room = (MAX_AMOUNT - node.receipts_due - pending).min(limit);
        let mut seller = Supply {
            source: center.to_owned(), costs: vec![0], plans: BTreeMap::new(),
            floor: (i64::MAX, 1),
        };
        let available = wave_limit(qty, stock.inventory, 0).max(0);
        for q in 1..=qty.min(available.saturating_add(additional)) {
            let price = if q > available { future_machine_price(stock, q).map(|p| p.1) } else { quote(q) };
            let Ok(value) = price else {
                if let Some(line) = source_line(item, center) { line.attempt(q); }
                note_limit(item, center, "local_price"); break;
            };
            if value <= 0 || value > room {
                if let Some(line) = source_line(item, center) { line.attempt(q); }
                note_limit(item, center, if value <= 0 { "local_price" }
                    else if room < limit { "seller_receipts" } else { "budget" });
                break;
            }
            if i128::from(value) * i128::from(seller.floor.1)
                < i128::from(seller.floor.0) * i128::from(q)
            {
                seller.floor = (value, q);
            }
            seller.costs.push(value);
        }
        if seller.costs.len() > 1 {
            if let Some(line) = source_line(item, center) { line.quoted(seller.costs.len() as i64 - 1); }
            Some(seller)
        } else { None }
    }

    // The local purchase receipt binds the stock and contract to this physical
    // lot. Only this form of delivery has no carrier or transport reservation.
    pub(super) fn local_kit_delivery(&self, lot: &FreightLot) -> bool {
        let Some(e) = &lot.equipment else { return false };
        // Preserve already signed V2 aggregate receipts. New quotes and checkout
        // require a located center, and V3 never accepts an aggregate handover.
        let located = e.source_stock.starts_with("market:center:");
        let old_receipt = !self.economic_opening.joint_industry_rules()
            && e.source_stock.starts_with("market:legacy_aggregate:");
        self.local_machine_orders() && (located || old_receipt) && e.is_conversion() && lot.good == "machinery"
            && e.source_stock == e.destination_stock && lot.dispatches.is_empty()
            && matches!(&lot.state, FreightState::Delivered { destination } if destination == &lot.origin)
            && lot.freight_centimes == 0 && lot.carrier_account_id.is_none()
            && e.duties.is_empty() && e.added_fares.is_empty() && e.supplement.is_none()
            && lot.arbitrage.is_none() && lot.retail_ticks.is_none() && lot.consignee_army.is_none()
    }

    /// The operating firm may differ from the registered site after acquisition.
    pub fn player_retrofit_operator(&self, firm: &str) -> Option<String> {
        if !self.economic_opening.donbas_rail() || !self.player_alive() { return None; }
        let plant = &self.enterprises.lines.get(firm)?.plant;
        if plant.namdang_site() { return None; }
        let (operator, _, _) = self.industrial_principal(plant)?;
        (self.player_directs(&operator) && self.player_controls_research(&operator)).then_some(operator)
    }

    pub fn player_factory_operator(&self, firm: &str) -> Option<String> {
        if !self.economic_opening.industrial_feeders() || !self.player_alive() { return None; }
        let (operator, _, _) = self.industrial_principal(self.funded_site_base(firm)?)?;
        (self.player_directs(&operator) && self.player_controls_research(&operator)).then_some(operator)
    }

    // method_round detaches lines during checkout. Use the same registered
    // counter for individual and combined withdrawals from proven output.
    fn machine_maker_at(&self, firm: &str, center: &str) -> bool {
        self.enterprises.lines.get(firm).map(|line| &line.plant)
            .or_else(|| self.funded_site_base(firm))
            .is_some_and(|plant| plant.recipe == "machine_works" && !plant.is_market_opening()
                && self.credit_center(plant).ok().as_deref() == Some(center))
    }

    pub(in crate::formal_bootstrap) fn finish_machine_sales(&mut self) {
        let Some(close) = self.macro_economy.machine_close.take() else { return };
        if !self.economic_opening.industry_machine_sales() { return; }
        for (center, tickets, total, mut makers) in close.combined() {
            makers.retain(|firm, _| self.machine_maker_at(firm, &center));
            if makers.is_empty() { continue; }
            let Some(last) = tickets.last().and_then(|id| self.freight.lots.get_mut(id))
                .and_then(|lot| lot.equipment.as_mut()) else { continue };
            last.machine_sales = Some(Box::new(super::equipment::MachineSales { tickets, total, makers }));
        }
    }

    pub fn player_factory_statement(&self, firm: &str) -> io::Result<FactoryStatement> {
        self.ensure_no_incomplete_day()?;
        let denied = || invalid("无权查看该厂结算账。");
        self.player_factory_operator(firm).ok_or_else(denied)?;
        let plant = self.enterprises.lines.get(firm).map(|l| &l.plant)
            .or_else(|| self.funded_site_base(firm)).ok_or_else(denied)?;
        let (_, owner, account) = self.industrial_principal(plant).ok_or_else(denied)?;
        let balance = self.ledger.default_account(&owner).ok_or_else(denied)?;
        let minute = self.clock.current_day() * MINUTES_PER_DAY;
        let site = plant.site();
        let market = &self.macro_economy.markets()[&plant.polity].id;
        let center = self.credit_center(plant).unwrap_or_else(|_| market.clone());
        let seller = Ledger::market_account_id(market);
        let mut row = FactoryStatement {
            minute,
            workshop_founded_minute: self.enterprises.workshops.get(firm).map(|w| w.founded_minute),
            ..Default::default()
        };
        if let Some(assessment) = self.stopped_plant_attributions().get(firm)
            .filter(|stop| stop.day == self.clock.current_day())
            .and_then(|stop| stop.assessment.as_ref()).filter(|a| a.center == center) {
            for missing in &assessment.missing_materials {
                let Some(review) = self.macro_economy.input_inquiries.get(&center)
                    .and_then(|goods| goods.get(&missing.good))
                    .filter(|r| r.buyers.get(firm) == Some(&account)) else { continue };
                let status = match review.supply.get() {
                    _ if review.dispatched > 0. => "市场已订运，货权归市场",
                    None => "本次未进入现货补料撮合",
                    Some(s) if s.origins.is_empty() => "外站未报足最小现货批量",
                    Some(s) if s.routes == 0 => "未取得可用运价",
                    Some(s) if s.retries == 0 => "未取得符合周缺口与运价条件的补料候选",
                    _ if review.cash_checked == 0 => "余款、接货额度或余货不足",
                    _ if review.route_checked == 0 => "未取得可装运路线",
                    _ if review.departures == 0 => "当日班期无可用舱位",
                    _ if review.minimum.is_none() => "运费、税费与资金限制下未取得有利报价",
                    _ => "有利报价未在最终分摊与复核后成交",
                };
                let kg = |charges| plant.charge_milli(&missing.good, charges);
                row.input_gaps.insert(missing.good.clone(), (kg(missing.required_milli), kg(missing.reserve_milli),
                    kg(missing.local_milli), review.dispatched * 1000., status));
                if missing.good == "natural_rubber" {
                    row.rubber_bounds = review.supply.get().and_then(|s| s.rubber.get(firm))
                        .map(|r| (r.least_milli, r.available_milli, r.days_needed));
                    if review.buyers.len() == 1 && row.rubber_bounds.is_some() {
                        row.rubber_quote = review.minimum.map(|(qty, bill)| ((qty * 1000.).round() as i64, bill));
                    }
                }
            }
        }
        // Enrollment may have occurred after close. Both invoice forms are
        // keyed by the same site and must point to the actual present payee.
        let cash = |id: &str| self.ledger.posted_amount(id, &seller, &account, "goods", &site)
            .filter(|_| self.ledger.payment_minute(id) == Some(minute)).unwrap_or(0);
        let mut funded = plant.clone();
        funded.set_settlement_account(account.clone());
        row.current_cash = cash(&funded.production_payment_reference(minute));
        if row.current_cash == 0 { row.current_cash = cash(&plant.production_payment_reference(minute)); }
        row.prior_cash = cash(&format!("settled-supplier-credit:{site}:{minute}"));
        if let Some((_, at, prior, remaining)) = self.macro_economy.factory_credit(&center, &site)
            .filter(|(payee, ..)| *payee == account.as_str()) {
            row.prior_due = if at == minute { prior } else { remaining };
            row.current_due = remaining - row.prior_due;
        }
        let input = format!("factory-spot-inputs:{site}:{minute}");
        let wage = format!("private-wage:{site}:{minute}");
        let worker = format!("{wage}:worker:");
        for tx in self.ledger.account_receipts(&balance).filter(|tx| tx.minute == minute && !tx.incoming) {
            if tx.kind == "goods" && tx.id == input && tx.reference == center {
                row.materials = tx.amount;
            } else if tx.kind == "wage" && tx.reference == site && (tx.id == wage || tx.id.starts_with(&worker)) {
                row.wages = row.wages.checked_add(tx.amount).ok_or_else(|| invalid("工资合计溢出。"))?;
            }
        }
        for lot in self.freight.lots.values() {
            let Some(e) = &lot.equipment else { continue };
            if e.source_stock != center || !plant.outputs.contains_key(&lot.good) { continue; }
            let reference = lot.purchase_reference();
            let id = format!("purchase:{reference}");
            if self.ledger.payment_minute(&id) != Some(minute) { continue; }
            let payer = self.ledger.default_account(&lot.owner).ok_or_else(|| invalid("设备付款账户缺失。"))?;
            if !self.ledger.has_payment(&id, payer.account_id, &seller, lot.purchase_centimes, "purchase", &reference)
                || !self.ledger.has_payment_batch(&batch_key(&e.hold, minute)) { return Err(invalid("设备出库凭证不符。")); }
            let order = row.counter_orders.entry(lot.good.clone()).or_default();
            order.0 += i128::from(lot.purchase_quantity());
            order.1 += i128::from(lot.purchase_centimes);
            if let Some((_, qty)) = lot.machine_minima().find(|&(maker, _)| maker == firm) {
                row.machine_minimum_milli += i128::from(qty);
            }
            if let Some(group) = &e.machine_sales {
                let Some(&made) = group.makers.get(firm) else { continue };
                // Subtract every loss from the pooled bound. The individual
                // proofs can be stronger if the losses fell on other tickets.
                let mut net = 0_i128;
                let mut individual = 0_i128;
                for id in &group.tickets {
                    let Some(part) = self.freight.lots.get(id) else { continue };
                    net += i128::from(part.quantity_milli);
                    if let Some((_, qty)) = part.machine_minima().find(|&(maker, _)| maker == firm) {
                        individual += i128::from(qty);
                    }
                }
                row.machine_round_minimum_milli += (net - i128::from(group.total - made) - individual).max(0);
            }
        }
        row.machine_round_minimum_milli += row.machine_minimum_milli;
        Ok(row)
    }

    pub(in crate::formal_bootstrap) fn kit_arrival_plan(&self, lot: &FreightLot) -> Option<i64> {
        let FreightState::InTransit { reservation_id, .. } = lot.state else { return None };
        if self.transport.held(reservation_id).is_some()
            || self.transport.completed(reservation_id).is_some()
            || self.transport.freight_leg(reservation_id).is_some_and(|(_, _, stopping)| stopping)
        { return None; }
        let at = self.transport.plan(reservation_id)?.arrival_minute();
        (at >= self.clock.snapshot().total_minutes).then_some(at)
    }

    fn kit_tenure_intact(&self, firm: &str, org: &str, opened: i64) -> bool {
        let day = opened / MINUTES_PER_DAY;
        !self.auctions().last_sale(firm).and_then(|lot| lot.sale.as_ref())
            .is_some_and(|sale| sale.day >= day)
            && !self.private_credit().cases.get(org).is_some_and(|case|
                case.acquirer.is_some() && case.resolved_day.is_none_or(|sold| sold >= day))
    }

    /// Active order, cash after dividends, installation and (for partial
    /// orders) seven days' operating allowance. This never authorizes a bid.
    pub fn player_kit_budget(&self, firm: &str) -> Option<(String, i64, i64, Option<i64>)> {
        if !self.economic_opening.industry_kit_followup() { return None; }
        self.ensure_no_incomplete_day().ok()?;
        let operator = self.player_retrofit_operator(firm)?;
        let plant = &self.enterprises.lines.get(firm)?.plant;
        let org = plant.organization();
        let (op, owner, payer) = self.industrial_principal(plant)?;
        if op != operator || op != org || owner != firm || payer != plant.account()
            || self.equipment_buyer(&org, &owner) != Some(op.as_str()) { return None; }
        let order = self.pending_kit(&org)?;
        let (opened, buyer, target, lines) = parse_key(&order.key)?;
        if buyer != firm || !self.kit_tenure_intact(firm, &org, opened)
            || self.org_registry.allocation.kit_terminated(&order.key)
            || self.org_registry.allocation.kit_stored(&order.key)
            || self.private_credit().sites.get(&org).map_or(plant.daily_capacity, |s| s.daily_capacity)
                != i64::from(lines) { return None; }
        self.verify_kit_payment(&order, &payer, plant).ok()?;
        let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
        let method = options.method(target).ok()?;
        let available = self.ledger.default_account(&owner)?.available - self.ledger.dividend_guard(&payer, firm);
        let week = if order.part_paid(plant.method.as_ref()?, method) {
            let active = options.method(&plant.method.as_ref()?.id).ok()?;
            Some(self.installment_week(plant, &self.credit_center(plant).ok()?, active)?)
        } else { None };
        Some((order.key, available.max(0), i64::from(method.retrofit_centimes), week))
    }

    pub fn player_kit_payments(&self, firm: &str) -> io::Result<Vec<KitPayment<'_>>> {
        self.ensure_no_incomplete_day()?;
        let denied = || invalid("无权查看该厂设备付款账。");
        self.player_retrofit_operator(firm).ok_or_else(denied)?;
        if !self.economic_opening.industrial_feeders() { return Ok(Vec::new()); }
        let line = self.enterprises.lines.get(firm).ok_or_else(denied)?;
        let plant = &line.plant;
        let (_, owner, account) = self.industrial_principal(plant).ok_or_else(denied)?;
        let mut rows = Vec::new();
        let to = Ledger::market_account_id(&self.macro_economy.markets()[&plant.polity].id);
        let balance = self.ledger.default_account(&owner).ok_or_else(denied)?;
        let jobs: BTreeMap<_, _> = line.state.contracts().map(|job| (job.started_minute, job)).collect();
        let mut invoices = BTreeMap::<&str, KitInvoice>::new();
        let installations: BTreeMap<_, _> = self.ledger.account_receipts(&balance)
            .filter(|tx| !tx.incoming && tx.kind == "capital_equipment"
                && tx.id == format!("tech_pm:{}:{}", plant.site(), tx.minute)
                && self.ledger.has_payment(tx.id, &account, &to, tx.amount, tx.kind, tx.reference))
            .map(|tx| (tx.minute, (tx.reference, tx.amount))).collect();
        for lot in self.freight.lots.values() {
            if lot.owner != owner { continue; }
            let Some(e) = &lot.equipment else { continue };
            let Some((minute, buyer, target, lines)) = parse_key(&e.hold) else { continue };
            if buyer != firm || e.organization != plant.organization() { continue; }
            let bad = || invalid("设备货款、运费或退款凭证不符。");
            if self.economic_opening.industry_lighting() {
                let invoice = invoices.entry(&e.hold).or_default();
                invoice.record(self, lot, plant)?;
                if invoice.payer != account { return Err(bad()); }
            } else {
                let reference = lot.purchase_reference();
                let unit = &self.macro_economy.local.get(&e.source_stock).ok_or_else(bad)?.unit;
                let seller = Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
                if !self.ledger.has_payment(&format!("purchase:{reference}"), &account, &seller,
                    lot.purchase_centimes, "purchase", &reference) { return Err(bad()); }
                self.kit_invoice(lot, &account, &reference)?;
            }
            let mut net = 0_i128;
            let mut legs = Vec::new();
            for d in &lot.dispatches {
                let ticket = d.reservation_id;
                let paid = d.posted_fare(&self.ledger, &account)?;
                let refunded = self.ledger.posted_amount(&format!("transport:refund:{ticket}"),
                    TRANSPORT_ACCOUNT, &account, "transport_refund", &format!("transport:{ticket}")).unwrap_or(0);
                if refunded != d.refund_centimes || !(0..=paid).contains(&refunded) { return Err(bad()); }
                net += i128::from(paid - refunded);
                let expected_arrival = match lot.state {
                    FreightState::InTransit { reservation_id, .. } if reservation_id == ticket =>
                        self.kit_arrival_plan(lot),
                    _ => None,
                };
                let awaiting_release = self.economic_opening.industry_shift_fuel()
                    && matches!(lot.state, FreightState::InTransit { reservation_id, .. } if reservation_id == ticket)
                    && self.transport.completed(ticket).is_some();
                legs.push(KitFare { ticket, expected_arrival, awaiting_release, from: &d.from, to: &d.to,
                    landed: d.landed.as_deref(), paid, refunded });
            }
            if net != i128::from(lot.freight_centimes) { return Err(bad()); }
            let (mut remaining_days, mut completed_minute, mut latest_shift) = (None, None, None);
            let installed = if let Some(at) = e.installed_minute {
                let (reference, paid) = installations.get(&at).ok_or_else(bad)?;
                if !reference.ends_with(&format!(":{target}")) { return Err(bad()); }
                if self.economic_opening.industry_lighting() {
                    let job = jobs.get(&at).ok_or_else(bad)?;
                    if !job.uses_freight() || !job.payer_is(&account) || job.target_id != target
                        || job.lines != lines || i64::from(job.paid_centimes) != *paid { return Err(bad()); }
                    if job.remaining_days > 0 {
                        remaining_days = Some(job.remaining_days);
                    } else {
                        let duration = i64::from(catalog().method(target)?.retrofit_days) * MINUTES_PER_DAY;
                        let end = at.checked_add(duration).filter(|&end| end <= line.state.as_of_minute()).ok_or_else(bad)?;
                        completed_minute = Some(end);
                        let day = self.clock.current_day();
                        let close = day * MINUTES_PER_DAY;
                        // The commissioning close belongs to the outage. Only
                        // the newest active contract may claim a later run.
                        if close > end && line.state.operating_id() == Some(target)
                            && jobs.last_key_value().is_some_and(|(&latest, _)| latest == at) {
                            latest_shift = self.enterprises.industry_daily_batches.get(firm).copied()
                                .or_else(|| self.stopped_plant_attributions().get(firm)
                                    .filter(|stop| stop.day == day).map(|_| 0))
                                .map(|batches| (close, batches));
                        }
                    }
                }
                Some((at, *paid))
            } else { None };
            let staged_required_milli = if e.hold.ends_with(SUFFIX) {
                let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
                Some(i64::from(options.method(target)?.equipment_milli["machinery"]))
            } else { None };
            let minute = if staged_required_milli.is_some() { self.lot_signing_minute(lot).ok_or_else(bad)? } else { minute };
            rows.push(KitPayment { lot, order: &e.hold, minute, target, installed, staged_required_milli,
                machine_minima: lot.machine_minima().filter_map(|(firm, qty)| {
                    Some((self.enterprises.lines.get(firm)?.plant.organization(), qty))
                }).collect(),
                remaining_days, completed_minute, latest_shift,
                duty: e.duties.iter().map(|(_, n)| i128::from(*n)).sum(), legs });
        }
        if invoices.iter().any(|(hold, bill)| !bill.matches(&self.ledger, hold)) {
            return Err(invalid("设备货批与原合同付款批号不符"));
        }
        rows.sort_by_key(|row| (std::cmp::Reverse(row.minute), row.order, row.lot.id));
        Ok(rows)
    }

    /// Cash-only inquiry. The transport planner may warm its route cache.
    /// Nothing is reserved and no credit, payment or stock movement is posted.
    pub fn player_retrofit_cash_quote(&mut self, firm: &str, target: &str)
        -> io::Result<Option<RetrofitCashQuote>> {
        Ok(self.player_cash_order(firm, target, false)?.map(|(quote, _)| quote))
    }

    /// Give the authorized player the first reason the ordinary quote was declined.
    pub fn inquire_player_retrofit(&mut self, firm: &str, target: &str) -> io::Result<RetrofitCashQuote> {
        self.player_cash_order(firm, target, true)?.map(|(quote, _)| quote)
            .ok_or_else(|| invalid("厂址、经营方或研发权限已变，请重新选择工厂。"))
    }

    fn player_cash_order(&mut self, firm: &str, target: &str, explain: bool)
        -> io::Result<Option<(RetrofitCashQuote, Option<Kit>)>> {
        self.ensure_no_incomplete_day()?;
        let Some(line) = self.enterprises.lines.get(firm) else { return Ok(None) };
        let Some((operator, owner, payer)) = self.industrial_principal(&line.plant) else { return Ok(None) };
        if !self.player_alive() || !self.player_directs(&operator) || !self.player_controls_research(&operator) {
            return Ok(None);
        }
        let org = line.plant.organization();
        let current = line.state.current_id().to_owned();
        let scale = line.plant.batch_scale();
        let Some((report, kit)) = self.prepare_retrofit_with_reason(firm, target, explain)? else { return Ok(None) };
        let mut quote = report.quote;
        let Some(kit) = kit else { return Ok(Some((quote, None))) };
        quote.selected_sources_milli = kit.public_sources(self);
        let room = self.allocation_room(&operator);
        quote.signing_block = if !self.economic_opening.donbas_rail() {
            Some("当前开局仅支持询价")
        } else if self.clock.snapshot().total_minutes % MINUTES_PER_DAY != 0 {
            Some("须在每日 00:00 重新询价签购")
        } else if !self.org_can_borrow_or_transfer_asset(&operator, &self.player) {
            Some("当前签字权限不足以办理企业设备投资")
        } else if self.equipment_buyer(&org, &owner) != Some(operator.as_str())
            || !crate::tech_pm::industrial::compatible_predecessor(&current, target) {
            Some("现经营权或原工艺不符")
        } else if (self.has_owned_equipment(&org) && !kit.staged()) || self.ledger.machine_holds().any(|(_, a, _)| a == payer)
            || self.ledger.has_payment_batch(&kit.purchase_batch(self.clock.snapshot().total_minutes))
            || kit.key().strip_suffix("|works").is_some_and(|old| self.ledger.has_payment_batch(old)) {
            Some("已有待结设备、扩产留款或重复订单")
        } else if room == 0 && !quote.previously_paid_milli.is_some_and(|q| q > 0) {
            Some("没有空余执行名额")
        } else if self.union_shift(&operator).is_some_and(|s| s.striking > 0) {
            Some("经营方仍在罢工")
        } else { None };
        if quote.signing_block.is_none() {
            let destination = &kit.cargo[0].0.equipment.as_ref().unwrap().destination_stock;
            let onsite = kit.cargo.iter().filter(|(_, plan, _)| plan.is_none())
                .map(|(lot, _, _)| lot.purchase_centimes).sum::<i64>();
            if onsite + quote.installation_centimes > MAX_AMOUNT - self.macro_economy.local[destination].receipts_due {
                quote.signing_block = Some("当地市场应收空间不足以收取设备款和安装费");
                return Ok(Some((quote, None)));
            }
            let mut shelves = Vec::new();
            for (lot, _, _) in &kit.cargo {
                let e = lot.equipment.as_ref().unwrap();
                let node = &self.macro_economy.local[&e.source_stock];
                let stock = &node.goods[&lot.good];
                shelves.push((stock.inventory, self.macro_economy.markets()[&node.unit].commodities[&lot.good].inventory,
                    stock.ask_ticks_at(stock.price_centimes)));
            }
            quote.acceptance = Some(CashTerms {
                player: self.player.clone(), operator, payer, current, scale, room,
                booking_revision: self.transport.freight_booking_revision(),
                stock_revision: self.macro_economy.stock_revision(),
                cargo: serde_json::to_value(&kit.cargo)?, shelves,
            });
        }
        Ok(Some((quote, Some(kit))))
    }

    /// Cash only. The signed invoice covers delivery. Installation remains
    /// subject to the ordinary later shift close, its own fee and review.
    pub fn accept_retrofit_cash_quote(&mut self, quote: &RetrofitCashQuote) -> io::Result<RetrofitCashReceipt> {
        if !quote.can_sign() {
            return Err(invalid(quote.signing_block.unwrap_or("未取得可签购的整套报价")));
        }
        let Some((fresh, Some(kit))) = self.player_cash_order(&quote.firm, &quote.target, false)? else {
            return Err(invalid("经营权、工艺资格、余款或整套供货已变，请重新询价"));
        };
        if let Some(reason) = fresh.signing_block { return Err(invalid(reason)); }
        if &fresh != quote { return Err(invalid("报价、货源、班期或执行条件已变，请重新询价")); }
        let receipt = RetrofitCashReceipt {
            order: kit.key().to_owned(),
            lots: kit.cargo.iter().map(|(lot, _, _)| lot.id).collect(),
            goods_centimes: fresh.goods_centimes, fare_centimes: fresh.fare_centimes,
            duty_centimes: fresh.duty_centimes, paid_centimes: kit.total, arrival_minute: kit.arrival,
        };
        for (lot, _, _) in &kit.cargo {
            for (account, _) in &lot.equipment.as_ref().unwrap().duties {
                let government = account.strip_prefix("account:treasury:")
                    .ok_or_else(|| invalid("关税收款方不符"))?;
                self.ledger.treasury_account(government)?;
            }
        }
        let batch = kit.purchase_batch(self.clock.snapshot().total_minutes);
        self.checkout_kit(kit, &fresh.acceptance.unwrap().payer, None)?;
        if !self.ledger.has_payment_batch(&batch) {
            return Err(invalid("货源、准入或运输席位复核失败，未签购，请重新询价"));
        }
        Ok(receipt)
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn retrofit_procurement(&mut self, firm: &str, target: &str)
        -> io::Result<Option<KitInquiry>> {
        Ok(self.prepare_retrofit(firm, target)?.map(|(report, _)| report))
    }

    fn prepare_retrofit(&mut self, firm: &str, target: &str)
        -> io::Result<Option<(KitInquiry, Option<Kit>)>> {
        self.prepare_retrofit_with_reason(firm, target, false)
    }

    fn prepare_retrofit_with_reason(&mut self, firm: &str, target: &str, explain: bool)
        -> io::Result<Option<(KitInquiry, Option<Kit>)>> {
        let unavailable = |reason: &str| if explain { Err(invalid(reason)) } else { Ok(None) };
        let Some(line) = self.enterprises.lines.get(firm) else { return unavailable("该厂已无生产线。") };
        let plant = &line.plant;
        if plant.namdang_site() { return unavailable("本厂采用专用设备规则，不能通过普通渠道改装。"); }
        let Some((operator, owner, payer)) = self.industrial_principal(plant)
            else { return unavailable("本厂经营及付款主体待确认。") };
        let org = plant.organization();
        if self.verified_retrofit_operator(plant, self.private_credit(), None)
            .as_deref() != Some(operator.as_str()) { return unavailable("经营方未通过本厂设备投资资格复核。"); }
        let prior = self.pending_kit(&org);
        let Some(active) = line.state.operating_id() else { return unavailable("本厂目前没有可改装的在用工艺。") };
        if active == target { return unavailable("本厂已在使用此工艺。"); }
        if plant.method.is_none() { return unavailable("本厂尚未登记原工艺。"); }
        if prior.as_ref().is_some_and(|o| !o.staged() || o.target != target) {
            return unavailable("已有待结设备订单，请先查看设备进度。");
        }
        if self.wages.unpaid_for(&payer) > 0 { return unavailable("付款方仍有欠薪，请先清偿。"); }
        if self.enterprises.stopped.contains(firm)
            || self.player_directs(&operator) && self.enterprises.stopped.contains(&owner) {
            return unavailable("本厂或所属企业已停业。");
        }
        if self.org_registry.allocation.stopped(&operator, "production") {
            return unavailable("经营方已暂停生产任务。");
        }
        if self.administrative_state.get(plant.district_id).is_some_and(|s| s.contested) {
            return unavailable("厂址所在地区的控制权仍有争议。");
        }
        let lines = self.private_credit().sites.get(&org).map_or(plant.daily_capacity, |s| s.daily_capacity);
        if !(1..=1000).contains(&lines) { return unavailable("本厂产能超出可询价范围。"); }
        let options = catalog().site_options(&plant.recipe, lines as u32, plant.batch_scale());
        let Ok(method) = options.method(target) else { return unavailable("该工艺不适用于当前生产线。") };
        if method.recipe != plant.recipe || !crate::tech_pm::industrial::site_allows(plant.registered_key(), target) {
            return unavailable("本厂产品或场址不符合该工艺要求。");
        }
        if !method.unlocked(self.clock, |tech| self.operator_pm_known_on(
                &operator, plant, tech, self.clock.current_day())) {
            if self.clock.current_date().year < i64::from(method.available_from) {
                return unavailable(&format!("该工艺最早于 {} 年开放。", method.available_from));
            }
            return unavailable("经营方尚未满足本厂应用该工艺所需的技术条件。");
        }
        let Some(account) = self.ledger.default_account(&owner).filter(|a| a.account_id == payer)
            else { return unavailable("经营方付款账户与登记不符。") };
        let budget = account.available - self.ledger.dividend_guard(&payer, firm) - i64::from(method.retrofit_centimes);
        let center = self.credit_center(plant).unwrap_or_else(|_| self.macro_economy.markets()[&plant.polity].id.clone());
        let plant = plant.clone();
        let mut report = KitInquiry::default();
        report.quote.firm = firm.into();
        report.quote.target = target.into();
        report.quote.installation_centimes = i64::from(method.retrofit_centimes);
        report.quote.downtime_days = method.retrofit_days;
        report.quote.machinery_milli = i64::from(method.equipment_milli.get("machinery").copied().unwrap_or_default());
        report.quote.budget_centimes = budget;
        if self.economic_opening.industrial_feeders() {
            report.quote.power_kwh = method.inputs_milli.get("electricity_service").map(|&draw| {
                (self.macro_economy.industrial_supply_kwh(&center, firm),
                    u64::from(draw) * u64::from(method.batches_per_day))
            });
        }
        report.quote.outcome = "no_destination_terminal";
        let mut kit = if prior.is_none() {
            self.quote_kit_inner::<false>(&plant, &center, method, lines as u32, &owner,
                budget, None, &mut [], &mut [], Some(&mut report), None)?
        } else { None };
        if kit.is_none() && self.economic_opening.industry_installments() {
            if let Some(balance) = self.staged_balance(&plant, method, lines as u32, prior.as_ref()) {
                let active = options.method(&plant.method.as_ref().unwrap().id)?;
                if let Some(week) = self.installment_week(&plant, &center, active) {
                    let room = budget.saturating_sub(week);
                    if prior.is_some() {
                        report.quote.outcome = "incomplete_kit";
                        report.quote.previously_paid_milli = Some(balance.paid);
                        report.quote.budget_centimes = room;
                        report.quote.incomplete_good = Some("machinery".into());
                    }
                    kit = self.quote_installment(&plant, &center, method, lines as u32, &balance, room,
                        Some(&mut report))?;
                    if let Some(batch) = &kit {
                        report.quote.budget_centimes = room;
                        report.quote.installment_milli = Some(batch.quantity());
                        report.quote.previously_paid_milli = Some(balance.paid);
                    }
                } else if prior.is_some() { return unavailable("分期订单的周转资金条件无法核定。"); }
            } else if prior.is_some() { return unavailable("分期订单余量无法核定，请查看设备进度。"); }
        }
        if let Some(machine) = report.items.get("machinery") {
            report.quote.local_machine_offer = machine.local_quoted_milli > 0;
            report.quote.routed_machine_offer = machine.remote_first_wave_quoted_milli > 0;
        }
        if let Some(kit) = &kit {
            for (lot, plan, _) in &kit.cargo {
                report.quote.goods_centimes += lot.purchase_centimes;
                report.quote.fare_centimes += plan.as_ref().map_or(0, Plan::fare_centimes);
                report.quote.duty_centimes += lot.equipment.as_ref().unwrap().duties.iter().map(|(_, fee)| fee).sum::<i64>();
            }
            report.quote.delivered_cost_centimes = Some(kit.total);
            report.quote.arrival_minute = Some(kit.arrival);
            report.quote.incomplete_good = None;
            report.quote.outcome = if kit.staged() { "installment_quoted" } else { "quoted" };
        } else if let Some(item) = report.quote.incomplete_good.as_ref().and_then(|id| report.items.get(id)) {
            report.quote.incomplete_good_includes_startup = item.startup_milli > 0;
            report.quote.limits.clone_from(&item.limits);
            if let Some(sources) = &item.sources { sources.public_limits(&mut report.quote.limits); }
        }
        Ok(Some((report, kit)))
    }

    pub(in crate::formal_bootstrap) fn quote_kit(
        &mut self,
        plant: &IndustrialPlant,
        center: &str,
        target: &ProductionMethod,
        lines: u32,
        owner: &str,
        budget: i64,
    ) -> io::Result<Option<Kit>> {
        self.quote_kit_inner::<false>(plant, center, target, lines, owner, budget, None, &mut [], &mut [], None, None)
    }

    // Only the ordinary, measured call site uses this entry point. The slices
    // stay local to that single call and retain partial work on Ok(None).
    #[cfg(not(feature = "cycle-observer"))]
    pub(in crate::formal_bootstrap) fn quote_kit_observed(
        &mut self, plant: &IndustrialPlant, center: &str, target: &ProductionMethod,
        lines: u32, owner: &str, budget: i64, phases: &mut [Duration; 3], work: &mut [u64; 4],
    ) -> io::Result<Option<Kit>> {
        self.quote_kit_inner::<true>(plant, center, target, lines, owner, budget, None, phases, work, None, None)
    }

    #[cfg(feature = "cycle-observer")]
    pub(in crate::formal_bootstrap) fn quote_review_kit<const OBSERVE: bool>(
        &mut self, plant: &IndustrialPlant, center: &str, target: &ProductionMethod,
        lines: u32, owner: &str, budget: i64, phases: &mut [Duration], work: &mut [u64],
        passes: Option<&mut Vec<ReviewKitPass>>,
    ) -> io::Result<Option<Kit>> {
        self.quote_kit_attempt::<OBSERVE>(plant, center, target, lines, owner, budget, None,
            phases, work, None, None, &OnceCell::new(), passes)
    }

    pub(in crate::formal_bootstrap) fn quote_kit_arriving_by(
        &mut self, plant: &IndustrialPlant, center: &str, target: &ProductionMethod,
        lines: u32, owner: &str, budget: i64, deadline: i64,
    ) -> io::Result<Option<Kit>> {
        self.quote_kit_inner::<false>(plant, center, target, lines, owner, budget, Some(deadline), &mut [], &mut [], None, None)
    }

    fn quote_kit_inner<const OBSERVE: bool>(
        &mut self, plant: &IndustrialPlant, center: &str, target: &ProductionMethod,
        lines: u32, owner: &str, budget: i64, deadline: Option<i64>,
        phases: &mut [Duration], work: &mut [u64], report: Option<&mut KitInquiry>,
        inquiry: Option<&mut MachineInquiry<'_>>,
    ) -> io::Result<Option<Kit>> {
        self.quote_kit_attempt::<OBSERVE>(plant, center, target, lines, owner, budget, deadline,
            phases, work, report, inquiry, &OnceCell::new(),
            #[cfg(feature = "cycle-observer")] None)
    }

    fn quote_kit_attempt<const OBSERVE: bool>(
        &mut self, plant: &IndustrialPlant, center: &str, target: &ProductionMethod,
        lines: u32, owner: &str, budget: i64, deadline: Option<i64>,
        phases: &mut [Duration], work: &mut [u64], mut report: Option<&mut KitInquiry>,
        mut inquiry: Option<&mut MachineInquiry<'_>>, live: &OnceCell<KitFuel>,
        #[cfg(feature = "cycle-observer")] mut passes: Option<&mut Vec<ReviewKitPass>>,
    ) -> io::Result<Option<Kit>> {
        let mut waves = MachineWaves::default();
        let first = self.quote_kit_pass::<OBSERVE>(plant, center, target, lines, owner, budget,
            deadline, phases, work, report.as_deref_mut(), inquiry.as_deref_mut(), &mut waves, live,
            #[cfg(feature = "cycle-observer")] passes.as_deref_mut())?;
        if first.is_some() || !waves.can_defer || !waves.over_budget { return Ok(first); }

        // Keep the original diagnosis unless one complete alternative succeeds.
        // Forecasting never returns a bookable kit, even on success.
        let mut alternate = report.as_ref().map(|r| KitInquiry { brief: r.brief,
            counter_only: r.counter_only, preview: r.preview, ..Default::default() });
        let mut forecast = inquiry.as_deref().cloned();
        if let Some(m) = &mut forecast { m.shortfall = None; m.delivered = None; }
        waves.stagger = true;
        let second = self.quote_kit_pass::<OBSERVE>(plant, center, target, lines, owner, budget,
            deadline, phases, work, alternate.as_mut(), forecast.as_mut(), &mut waves, live,
            #[cfg(feature = "cycle-observer")] passes)?;
        if let (Some(r), Some(mut a)) = (report, alternate) {
            if second.is_some() { std::mem::swap(&mut r.items, &mut a.items); }
            r.merge_sources(a);
        }
        if let (Some(m), Some(a)) = (inquiry, forecast.filter(|a| a.delivered.is_some())) { *m = a; }
        Ok(second)
    }

    fn quote_kit_pass<const OBSERVE: bool>(
        &mut self, plant: &IndustrialPlant, center: &str, target: &ProductionMethod,
        lines: u32, owner: &str, budget: i64, deadline: Option<i64>,
        phases: &mut [Duration], work: &mut [u64], report: Option<&mut KitInquiry>,
        mut inquiry: Option<&mut MachineInquiry<'_>>, waves: &mut MachineWaves,
        live: &OnceCell<KitFuel>,
        #[cfg(feature = "cycle-observer")] passes: Option<&mut Vec<ReviewKitPass>>,
    ) -> io::Result<Option<Kit>> {
        // Resolve all inquiry-only behavior from the real request. A brief
        // observer sink never opens per-source or bunker diagnostics.
        let reporting = report.is_some();
        let read_only = inquiry.is_some() || reporting;
        let preview = report.as_ref().and_then(|r| r.preview);
        let counter_only = report.as_ref().is_some_and(|r| r.counter_only);
        #[cfg(not(feature = "cycle-observer"))]
        let mut notes = report;
        #[cfg(feature = "cycle-observer")]
        let (mut notes, mut detail) = if let Some(passes) = passes {
            passes.push(ReviewKitPass {
                notes: KitInquiry { brief: true, ..Default::default() },
                staggered: waves.stagger,
                detail: ReviewKitDetail { remaining_budget: budget, ..Default::default() },
            });
            let pass = passes.last_mut().unwrap();
            (Some(&mut pass.notes), Some(&mut pass.detail))
        } else { (report, None) };
        let Some(to) = terminal(self, center) else {
            return incomplete(notes, "no_destination_terminal");
        };
        let local_terminal = (self.local_machine_orders() && center.starts_with("market:center:")
            && self.credit_center(plant).is_ok_and(|id| id == center))
            .then(|| self.transport.freight_terminal(&to))
            .flatten().filter(|p| self.market_unit_at(p) == Some(plant.polity.as_str()))
            .map(str::to_owned);
        let now = inquiry.as_ref().and_then(|m| m.future.map(|(_, _, ready)| ready).or(m.preview))
            .or(preview)
            .unwrap_or_else(|| self.clock.snapshot().total_minutes);
        let works = target.equipment_milli.len() > 1;
        let suffix = if works { "|works" } else { "" };
        let key = format!("{PREFIX}{now}|{}|{}|{lines}{suffix}", plant.firm(), target.id);
        let policy = self.trade_policy();
        let mut bunker_routes = BunkerRoutes::default();
        let mut fuel = FuelBasket::new(live);
        let mut kit = Kit {
            issued_minute: now,
            cargo: Vec::new(),
            total: 0,
            arrival: now,
        };
        // Each routed wave needs its own dispatch. Keep the quote
        // read-only until every wave can be paid and booked together.
        let mut receipts = BTreeMap::<String, i64>::new();
        let mut invoice_slots = KIT_INVOICE_SLOTS;
        // The receiving polity and terminal stay fixed within this quote. A
        // pooled offer uses the unlocated destination instead of the station.
        let mut destinations = [None, None];
        let mut source_tariffs = BTreeMap::new();
        let requirements = bill(plant.method.as_ref().unwrap(), target, works);
        if inquiry.is_some() && (requirements.len() != 1 || !requirements.contains_key("machinery")) {
            return Ok(None);
        }
        if let Some(r) = notes.as_deref_mut() {
            for (good, &qty) in &requirements {
                let equipment = target.equipment_milli.get(good).copied().map(i64::from).unwrap_or_default();
                r.items.insert(good.clone(), KitItem {
                    sources: (!r.brief).then(inquiry::Sources::default),
                    equipment_milli: equipment, startup_milli: qty - equipment, ..Default::default()
                });
            }
        }
        for (good, mut qty) in requirements {
            #[cfg(feature = "cycle-observer")]
            if let Some(d) = detail.as_deref_mut() {
                *d = ReviewKitDetail { remaining_budget: budget - kit.total, ..Default::default() };
            }
            let mut item = notes.as_deref_mut().map(|r| {
                r.quote.incomplete_good = Some(good.clone());
                let row = r.items.get_mut(&good).unwrap();
                if let Some(stock) = self.macro_economy.local[center].goods.get(&good) {
                    row.local_shelf_milli = wave_limit(i64::MAX, stock.inventory, 0).max(0);
                }
                if good == "machinery" && local_terminal.is_none() {
                    row.limits.insert("no_located_counter");
                }
                row
            });
            let Some((mass, days, _)) = self.macro_economy.freight_terms(&good) else {
                return incomplete(notes, "no_freight_terms");
            };
            let mut committed = BTreeMap::<String, i64>::new();
            let mut withdrawn = BTreeMap::<String, i64>::new();
            let mut start = kit.arrival;
            if qty <= 0 { continue; }
            if budget <= kit.total {
                count_work::<OBSERVE>(work, 0, 1);
                #[cfg(feature = "cycle-observer")]
                if let Some(d) = detail.as_deref_mut() { d.stop = Some("no_remaining_budget"); }
                return incomplete(notes, "budget");
            }
            // This read-only inquiry cannot increase stock or change terminal
            // permissions. Keep market iteration order, including tied offers.
            let mut sources = Vec::new();
            if !counter_only {
                let _phase = QuotePhase::begin::<OBSERVE>(phases, 0);
                let shelves = inquiry.as_ref().map(|m| m.shelves);
                let all = &self.macro_economy.local;
                let markets = shelves.into_iter().flat_map(|index| index.keys().map(|id| (id, &all[id])))
                    .chain(shelves.is_none().then_some(all).into_iter().flatten());
                for (source, node) in markets {
                    if source == center {
                        continue;
                    }
                    let Some(stock) = node.goods.get(&good) else {
                        continue;
                    };
                    let surplus = if let Some(index) = shelves {
                        index[source]
                    } else if source.starts_with("market:center:") {
                        stock.inventory
                            - export_reserve(node.funded_daily_orders(&good), stock.produced, days)
                    } else {
                        self.macro_economy.aggregate_surplus(&node.unit, &good)
                    };
                    if let Some(row) = item.as_deref_mut() {
                        let shelf = wave_limit(i64::MAX, stock.inventory, 0).max(0);
                        let offerable = wave_limit(i64::MAX, surplus, 0).max(0);
                        row.remote_shelf_milli += shelf;
                        row.remote_offerable_milli += offerable;
                        row.remote_held_or_capped_milli += (shelf - offerable).max(0);
                    }
                    if wave_limit(qty, surplus, 0) <= 0 && inquiry.as_ref().is_none_or(|m| m.additional(source) == 0) {
                        continue;
                    }
                    let Some(from) = terminal(self, source) else {
                        note_limit(&mut item, source, "no_source_terminal");
                        continue;
                    };
                    let Some(modes) = self.equipment_trade_modes(&from,&to,&good,&policy)
                    else {
                        note_limit(&mut item, source, "trade_restricted");
                        continue;
                    };
                    sources.push(KitSource {
                        market: source, node, stock, surplus, terminal: from, modes, invoices: Vec::new(),
                    });
                }
            }
            if let Some((producer, _, _)) = inquiry.as_ref().and_then(|m| m.future) {
                if (producer == center && local_terminal.is_none())
                    || (producer != center && !sources.iter().any(|s| s.market == producer))
                {
                    return Ok(None);
                }
            }
            let staggerable = good == "machinery" && self.economic_opening.industrial_feeders();
            #[cfg(feature = "cycle-observer")]
            if let Some(d) = detail.as_deref_mut() { d.remote_scanned = true; }
            while qty > 0 {
                count_work::<OBSERVE>(work, 0, 1);
                let limit = budget - kit.total;
                if limit <= 0 {
                    waves.over_budget = staggerable;
                    #[cfg(feature = "cycle-observer")]
                    if let Some(d) = detail.as_deref_mut() { d.stop = Some("no_remaining_budget"); }
                    return incomplete(notes, "budget");
                }
                let supplier_phase = QuotePhase::begin::<OBSERVE>(phases, 0);
                let mut sellers = Vec::new();
                let mut stock = Vec::new();
                let mut price_limited = false;
                // A counter sale competes on the same cost curve. It consumes
                // real local stock, not the surplus reserved for export.
                if good == "machinery" && local_terminal.is_some() && !committed.contains_key(center)
                    && deadline.is_none_or(|by| now <= by)
                {
                    let pending = receipts.get(center).copied().unwrap_or(0);
                    let extra = inquiry.as_ref().map_or(0, |m| m.additional(center));
                    let cap = if inquiry.as_ref().is_some_and(|m| m.joint.is_some()) { qty.min(extra) } else { qty };
                    if let Some(local) = self.local_machine_curve(center, &plant.polity, cap, limit, pending, &mut item, extra) {
                        if let Some(row) = item.as_deref_mut() {
                            row.local_quoted_milli = local.costs.len() as i64 - 1;
                        }
                        if staggerable { stock.push(local.costs.len() as i64 - 1); }
                        sellers.push(local);
                    }
                }
                for offer in &mut sources {
                    let (source, node) = (offer.market, offer.node);
                    let (from, modes) = (offer.terminal.as_str(), offer.modes);
                    let used = committed.get(source).copied().unwrap_or(0);
                    let extra = inquiry.as_ref().map_or(0, |m| m.additional(source));
                    let cap = if extra > 0 {
                        wave_limit(i64::MAX, offer.surplus, 0).max(0).saturating_add(extra)
                            .saturating_sub(used).min(qty)
                    } else { wave_limit(qty, offer.surplus, used) };
                    if cap <= 0 { continue; }
                    let Some(mut route) = self.transport.bulk_route(from, &to, modes) else {
                        note_limit(&mut item, source, "no_transport_route");
                        continue;
                    };
                    if self.market_unit_at(&route.route.from) != Some(node.unit.as_str()) {
                        note_limit(&mut item, source, "source_terminal_mismatch");
                        continue;
                    }
                    let located = source.starts_with("market:center:")
                        && center.starts_with("market:center:");
                    let dest = destinations[usize::from(located)].get_or_insert_with(||
                        self.customs_endpoint(&plant.polity, if located { &to } else { "" }));
                    let domestic = node.unit == plant.polity;
                    let (origin, uniform) = source_tariffs.entry(source.as_str()).or_insert_with(|| {
                        let origin = self.customs_endpoint(&node.unit, if located { from } else { "" });
                        let uniform = dest.uniform_rate(&origin, domestic);
                        (origin, uniform)
                    });
                    let room =
                        MAX_AMOUNT - node.receipts_due - receipts.get(source).copied().unwrap_or(0);
                    let mut seller = Supply {
                        source: source.clone(),
                        costs: vec![0],
                        plans: BTreeMap::new(),
                        floor: (i64::MAX, 1),
                    };
                    let mut fare = 0;
                    let mut load = 0;
                    let mut last_milli = 0;
                    let mut input_quote = self.macro_economy
                        .construction_input_quotes(&node.unit, source, &good, Some(offer.stock));
                    let mut attempted = 0;
                    for q in 1..=cap {
                        attempted = q;
                        count_work::<OBSERVE>(work, 1, 1);
                        let slots = if q <= last_milli { load } else { mass.slots_milli(q)? };
                        if slots != load {
                            if slots > route.ceiling {
                                let Some(wider) =
                                    self.transport.bulk_route_for_load(from, &to, modes, slots)
                                else {
                                    note_limit(&mut item, source, "no_load_capacity");
                                    break;
                                };
                                route = wider;
                            }
                            count_work::<OBSERVE>(work, 2, 1);
                            #[cfg(feature = "cycle-observer")]
                            if let Some(d) = detail.as_deref_mut() {
                                d.first_candidate_route.get_or_insert_with(||
                                    (source.clone(), route.route.from.clone(), route.route.to.clone()));
                            }
                            let plan = match self.quote_kit_freight(
                                &route, modes, &mut bunker_routes,
                                slots,
                                start,
                                if good == "machinery" && load == 0 {
                                    // Even the smallest vehicle may queue for several days.
                                    i64::MAX
                                } else {
                                    start + MINUTES_PER_DAY - 1
                                }.min(deadline.unwrap_or(i64::MAX)),
                                source_line(&mut item, source), &fuel,
                            ) {
                                Ok(plan) => plan,
                                Err(reason) => {
                                    note_limit(&mut item, source, reason);
                                    break;
                                }
                            };
                            if deadline.is_some_and(|by| plan.arrival_minute() > by) {
                                note_limit(&mut item, source, "deadline");
                                break;
                            }
                            load = slots;
                            last_milli = mass.milli_fitting(load);
                            fare = plan.fare_centimes();
                            if fare <= 0 {
                                note_limit(&mut item, source, "no_carrier_fare");
                                break;
                            }
                            seller.plans.insert(slots, plan);
                        }
                        let mut invalid_price = false;
                        let Some((value, duty)) = wave_invoice(
                            &mut offer.invoices, &mut invoice_slots, good == "machinery", q, room.min(limit),
                            || {
                                let invoice = if extra > 0 {
                                    future_machine_price(offer.stock, q).map(|p| p.1)
                                } else { input_quote(q) };
                                invalid_price = !matches!(&invoice, Ok(v) if *v > 0);
                                invoice
                            }, |value| match *uniform {
                                Some(rate) => CustomsEndpoint::duty(value, rate),
                                None => dest.duty_from(origin, domestic, value),
                            },
                        ) else {
                            price_limited |= !invalid_price && room >= limit;
                            note_limit(&mut item, source, if invalid_price { "source_price" }
                                else if room < limit { "seller_receipts" } else { "budget" });
                            break;
                        };
                        let cost = value.saturating_add(fare).saturating_add(duty);
                        if cost > limit { note_limit(&mut item, source, "landed_over_budget"); }
                        if i128::from(cost) * i128::from(seller.floor.1)
                            < i128::from(seller.floor.0) * i128::from(q)
                        {
                            seller.floor = (cost, q);
                        }
                        seller.costs.push(cost);
                    }
                    if let Some(line) = source_line(&mut item, source) {
                        line.attempt(attempted);
                        line.quoted(seller.costs.len() as i64 - 1);
                    }
                    if seller.costs.len() > 1 {
                        if let Some(row) = item.as_deref_mut() {
                            if committed.is_empty() {
                                row.remote_first_wave_quoted_milli += seller.costs.len() as i64 - 1;
                            }
                        }
                        if staggerable { stock.push(cap); }
                        sellers.push(seller);
                    }
                }
                let quoted = if good == "machinery" || item.is_some() {
                    sellers.iter().map(|s| s.costs.len() as i64 - 1).sum::<i64>()
                } else { 0 };
                // The extra count for a non-machine observation is diagnostic
                // only. Preserve the original capacity used by wave selection.
                let capacity = if good == "machinery" || reporting { quoted } else { 0 };
                let wave = if good == "machinery" { qty.min(capacity) } else { qty };
                let wave = if staggerable { waves.size(&sellers, &stock, qty, wave) } else { wave };
                #[cfg(feature = "cycle-observer")]
                if let Some(d) = detail.as_deref_mut() { d.wave = Some((qty, wave, quoted)); }
                if wave <= 0 {
                    waves.over_budget = staggerable && price_limited;
                    #[cfg(feature = "cycle-observer")]
                    if let Some(d) = detail.as_deref_mut() { d.stop = Some("no_quoted_wave"); }
                    if let Some(m) = inquiry.as_deref_mut() {
                        m.shortfall = Some(qty);
                    }
                    let reason = item.as_deref().map_or("incomplete_kit", KitItem::shortage);
                    return incomplete(notes, reason);
                }
                drop(supplier_phase);
                let parts = {
                    let _phase = QuotePhase::begin::<OBSERVE>(phases, 1);
                    if OBSERVE {
                        cheapest_counted::<true>(&mut sellers, wave, limit, work)
                    } else {
                        cheapest(&mut sellers, wave, limit)
                    }
                };
                let Some(parts) = parts else {
                    waves.over_budget = staggerable && capacity >= wave;
                    #[cfg(feature = "cycle-observer")]
                    if let Some(d) = detail.as_deref_mut() {
                        d.stop = Some(if quoted >= wave { "no_combination_within_limit" }
                            else { "quoted_capacity_below_wave" });
                    }
                    let reason = if quoted >= wave { "budget" }
                        else { item.as_deref().map_or("incomplete_kit", KitItem::shortage) };
                    return incomplete(notes, reason);
                };
                let _recheck_phase = QuotePhase::begin::<OBSERVE>(phases, 2);
                #[cfg(feature = "cycle-observer")]
                if let Some(d) = detail.as_deref_mut() { d.stop = Some("recheck"); }
                qty -= wave;
                for (index, qty) in parts {
                    let supplier = &mut sellers[index];
                    let source = &supplier.source;
                    let unit = &self.macro_economy.local[source].unit;
                    *committed.entry(source.clone()).or_default() += qty;
                    let taken = withdrawn.entry(unit.clone()).or_default();
                    *taken += qty;
                    let future = inquiry.as_ref().and_then(|m| m.future)
                        .filter(|&(id, _, _)| self.macro_economy.local[id].unit == *unit);
                    let joint = inquiry.as_ref().and_then(|m| m.joint);
                    let extra = if let Some(shares) = joint {
                        shares.iter().filter(|(id, _)| self.macro_economy.local[*id].unit == *unit)
                            .map(|(id, &n)| n.min(committed.get(id).copied().unwrap_or_default()))
                            .sum::<i64>()
                    } else { future.map_or(0, |(id, n, _)| {
                        n.min(committed.get(id).copied().unwrap_or_default())
                    }) };
                    if *taken as f64 / 1000.
                        > self.macro_economy.markets()[unit].commodities[&good].inventory
                            + extra as f64 / 1000.
                            + crate::formal_macro::QUANTITY_EPSILON
                    {
                        note_limit(&mut item, source, "national_stock_limit");
                        return incomplete(notes, "national_stock_limit");
                    }
                    let (price, value) = if joint.is_some() || future.is_some_and(|(id, _, _)| id == source) {
                        future_machine_price(&self.macro_economy.local[source].goods[&good], qty)?
                    } else {
                        self.macro_economy.credit_spot_quote(unit, source, &good, qty)?
                    };
                    let (plan, origin, duties, cost) = if source == center {
                        if value != supplier.costs[qty as usize] || value > budget - kit.total {
                            waves.over_budget = staggerable && value > budget - kit.total;
                            let reason = if value > budget - kit.total { "budget" } else { "local_price" };
                            note_limit(&mut item, source, reason);
                            return incomplete(notes, reason);
                        }
                        (None, local_terminal.clone().ok_or_else(|| invalid("missing local terminal"))?, Vec::new(), value)
                    } else {
                        let mut plan = supplier.plans.remove(&mass.slots_milli(qty)?).unwrap();
                        let quoted_fare = plan.fare_centimes();
                        // Different sea segments may draw from the same coal
                        // shelf. The seller curves predate this wave's picks.
                        // Shared segments already get a fresh quote below.
                        let reprice_fuel = self.economic_opening.industry_kit_bunkers()
                            && plan.pooled_steam() && fuel.staged.as_ref().is_some_and(|held|
                                held.short_of_coal(self, &plan))
                            && !kit.cargo.iter().filter_map(|(_, p, _)| p.as_ref()).any(|p|
                                p.arrival_minute() > start && p.route().legs.iter().any(|a|
                                    plan.route().legs.iter().any(|b| a.segment_id == b.segment_id)));
                        if reprice_fuel {
                            let Some(origin) = sources.iter().find(|o| o.market == source) else {
                                return incomplete(notes, "no_transport_route");
                            };
                            let slots = plan.load_units();
                            let Some(route) = self.transport.bulk_route_for_load(
                                &origin.terminal, &to, origin.modes, slots)
                            else {
                                note_limit(&mut item, source, "no_load_capacity");
                                return incomplete(notes, "no_load_capacity");
                            };
                            let latest = if good == "machinery" && slots == mass.slots_milli(1)? {
                                i64::MAX
                            } else { start + MINUTES_PER_DAY - 1 };
                            plan = match self.quote_kit_freight(&route, origin.modes, &mut bunker_routes,
                                slots, start, latest.min(deadline.unwrap_or(i64::MAX)),
                                source_line(&mut item, source), &fuel) {
                                Ok(next) => next,
                                Err(reason) => {
                                    note_limit(&mut item, source, reason);
                                    return incomplete(notes, reason);
                                }
                            };
                        }
                        // Only the first machinery wave can keep independently
                        // quoted land tickets with provably separate occupations.
                        let mut parallel = self.economic_opening.industry_kit_windows()
                            && good == "machinery" && start == now && unit == &plant.polity
                            && source.starts_with("market:center:") && center.starts_with("market:center:");
                        let mut clear = start;
                        for (lot, other, _) in &kit.cargo {
                            let Some(other) = other else { continue };
                            if other.arrival_minute() <= start || !other.route().legs.iter().any(|a|
                                plan.route().legs.iter().any(|b| a.segment_id == b.segment_id))
                            { continue; }
                            // Keep the original maximum across ALL shared paths
                            // if any ticket must be re-quoted at another time.
                            clear = clear.max(other.arrival_minute());
                            parallel = parallel && lot.good == good && lot.equipment.as_ref().is_some_and(|e|
                                e.source_stock.starts_with("market:center:")
                                    && self.macro_economy.local.get(&e.source_stock)
                                        .is_some_and(|node| node.unit == plant.polity))
                                && self.transport.disjoint_land_windows(other, &plan, &plant.polity);
                        }
                        if !parallel && clear > start {
                            let at = clear;
                            let from = terminal(self, source).unwrap();
                            let Some(modes)=self.equipment_trade_modes(&from,&to,&good,&policy)
                                else {
                                    note_limit(&mut item, source, "trade_restricted");
                                    return incomplete(notes, "trade_restricted");
                                };
                            let Some(route) = self.transport.bulk_route_for_load(
                                &from,
                                &to,
                                modes,
                                plan.load_units(),
                            ) else {
                                note_limit(&mut item, source, "no_load_capacity");
                                return incomplete(notes, "no_load_capacity");
                            };
                            let later = match self.quote_kit_freight(&route, modes, &mut bunker_routes,
                                plan.load_units(), at, deadline.unwrap_or(i64::MAX), source_line(&mut item, source), &fuel) {
                                Ok(plan) => plan,
                                Err(reason) => {
                                    note_limit(&mut item, source, reason);
                                    return incomplete(notes, reason);
                                }
                            };
                            if self.economic_opening.chemnitz_opening() && kit.cargo.iter()
                                .filter_map(|(_, earlier, _)| earlier.as_ref()).any(|earlier|
                                    earlier.arrival_minute() > later.first_departure_minute()
                                    && earlier.route().legs.iter().any(|a|
                                        later.route().legs.iter().any(|b| a.segment_id == b.segment_id))) {
                                note_limit(&mut item, source, "no_transport_slot");
                                return incomplete(notes, "no_transport_slot");
                            }
                            plan = later;
                        }
                        if reprice_fuel && (plan.fare_centimes() <= 0 || !plan.canal_dues_allowed(&self.ledger, true)) {
                            note_limit(&mut item, source, "no_carrier_fare");
                            return incomplete(notes, "no_carrier_fare");
                        }
                        if deadline.is_some_and(|by| plan.arrival_minute() > by) {
                            note_limit(&mut item, source, "deadline");
                            return incomplete(notes, "deadline");
                        }
                        let from = terminal(self, source).unwrap();
                        let places = (source.starts_with("market:center:")
                            && center.starts_with("market:center:"))
                        .then_some((from.as_str(), to.as_str()));
                        let dues = self.import_duties_with_policy(Some(&policy), unit, &plant.polity, places, value);
                        let cost =
                            value + plan.fare_centimes() + dues.iter().map(|(_, a)| a).sum::<i64>();
                        if cost - plan.fare_centimes() + quoted_fare != supplier.costs[qty as usize]
                            || cost > budget - kit.total
                        {
                            waves.over_budget = staggerable && cost > budget - kit.total;
                            let reason = if cost > budget - kit.total { "budget" } else { "landed_price" };
                            note_limit(&mut item, source, reason);
                            return incomplete(notes, reason);
                        }
                        let duties = dues
                            .into_iter()
                            .map(|(gov, amt)| {
                                let account = if read_only { format!("account:treasury:{gov}") }
                                    else { self.ledger.treasury_account(&gov)? };
                                Ok((account, amt))
                            })
                            .collect::<io::Result<_>>()?;
                        if !fuel.take(self, &plan) {
                            note_limit(&mut item, source, "no_bunker_quote");
                            return incomplete(notes, "no_bunker_quote");
                        }
                        if plan.pooled_steam() && self.economic_opening.industry_kit_coal() {
                            bunker_routes = BunkerRoutes::default();
                        }
                        kit.arrival = kit.arrival.max(plan.arrival_minute());
                        let origin = plan.route().from.clone();
                        (Some(plan), origin, duties, cost)
                    };
                    *receipts.entry(source.clone()).or_default() += value;
                    let seller = Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
                    kit.total += cost;
                    #[cfg(feature = "cycle-observer")]
                    if let Some(d) = detail.as_deref_mut() { d.remaining_budget = budget - kit.total; }
                    let state = if plan.is_some() { FreightState::Purchased } else {
                        FreightState::Delivered { destination: origin.clone() }
                    };
                    let lot = FreightLot {
                        id: self.freight.next_id()? + kit.cargo.len() as u64,
                        good: good.clone(),
                        quantity_milli: qty,
                        owner: owner.into(),
                        origin,
                        purchase_unit_price: price,
                        retail_ticks: None,
                        purchase_centimes: value,
                        freight_centimes: 0,
                        carrier_account_id: None,
                        consignee_army: None,
                        state,
                        dispatches: Vec::new(),
                        arbitrage: None,
                        equipment: Some(OwnedEquipment {
                            organization: plant.organization(),
                            source_stock: source.clone(),
                            destination_stock: center.into(),
                            hold: key.clone(),
                            duties,
                            machine_sources: BTreeMap::new(),
                            machine_sales: None,
                            supplement:None,
                            added_fares:BTreeMap::new(),
                            installed_minute: None,
                        }),
                    };
                    if let Some(row) = item.as_deref_mut() { row.matched_milli += qty; }
                    kit.cargo.push((lot, plan, seller));
                }
                start = kit.arrival.max(start + MINUTES_PER_DAY);
            }
            // A later timetable may make another origin reachable. Never
            // attribute its shipment to a workshop that the basket did not use.
            if inquiry.as_ref().and_then(|m| m.joint).is_some_and(|shares| *shares != committed) {
                return Ok(None);
            }
            if let Some((producer, minimum)) = inquiry.as_ref().and_then(|m|
                m.future.map(|(source, gap, _)| (source, gap.max(m.minimum_sale)))) {
                let sold = committed.get(producer).copied().unwrap_or_default();
                if sold < minimum { return Ok(None); }
            }
        }
        if let Some(m) = inquiry {
            let mut credits = BTreeMap::<&str, i64>::new();
            let mut total = kit.total;
            for (lot, plan, seller) in &kit.cargo {
                let e = lot.equipment.as_ref().unwrap();
                *credits.entry(seller).or_default() += lot.purchase_centimes;
                if let Some(plan) = plan {
                    *credits.entry(TRANSPORT_ACCOUNT).or_default() += plan.fare_centimes();
                    if self.macro_economy.local[&e.source_stock].unit != plant.polity {
                        let rate = self.transport.marine_cover_bp(plan.route());
                        total = total.saturating_add(crate::formal_macro::marine_premium(rate, lot.purchase_centimes));
                    }
                }
                for (account, duty) in &e.duties {
                    *credits.entry(account).or_default() += *duty;
                }
            }
            waves.over_budget = total > budget;
            if total <= budget && !self.ledger.has_payment_batch(kit.key())
                && credits.iter().all(|(a, v)| *v <= self.ledger.room_for_receipt(a).unwrap_or(MAX_AMOUNT))
                && receipts.get(center).copied().unwrap_or(0) + m.installation
                    <= MAX_AMOUNT - self.macro_economy.local[center].receipts_due
            {
                m.delivered = Some((total, kit.arrival));
                if self.economic_opening.industry_machine_cooperation() {
                    for (lot, plan, _) in &kit.cargo {
                        let source = &lot.equipment.as_ref().unwrap().source_stock;
                        m.traffic.record(self, source, lot.purchase_centimes, plan.as_ref());
                    }
                }
            }
            return Ok(None);
        }
        Ok(Some(kit))
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn order_kit(
        &mut self,
        kit: Kit,
        payer: &str,
    ) -> io::Result<()> {
        self.checkout_kit(kit, payer, None)
    }

    pub(in crate::formal_bootstrap) fn checkout_kit(
        &mut self,
        kit: Kit,
        payer: &str,
        loan: Option<Vec<RetrofitLoan>>,
    ) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let lot = &kit.cargo.first().ok_or_else(|| invalid("empty retrofit order"))?.0;
        let site = &lot.equipment.as_ref().ok_or_else(|| invalid("missing retrofit site"))?.organization;
        let (_, firm, target, _) = parse_key(kit.key()).ok_or_else(|| invalid("invalid retrofit site key"))?;
        // The automatic review detaches the line book before placing orders.
        let plant = self.funded_site_base(firm).ok_or_else(|| invalid("missing retrofit factory"))?;
        // Like any stale quote, lost authority leaves no booking or payment.
        // Manual acceptance also requires the newly posted batch below.
        let Some(operator) = self.verified_retrofit_operator(plant, self.private_credit(), None)
            else { return Ok(()) };
        let method = catalog().method(target)?;
        if plant.organization() != *site || plant.firm() != firm
            || self.equipment_buyer(site, &lot.owner) != Some(operator.as_str())
            || self.ledger.default_account(&lot.owner).is_none_or(|a| a.account_id != payer)
            || kit.cargo.iter().any(|(part, _, _)| part.owner != lot.owner
                || part.equipment.as_ref().is_none_or(|e| e.organization != *site || e.hold != kit.key()))
        {
            return Err(invalid("改装厂运营方、货主与付款账户不符"));
        }
        if method.recipe != plant.recipe || !crate::tech_pm::industrial::site_allows(plant.registered_key(), target)
            || !method.unlocked(self.clock, |tech| self.operator_pm_known_on(
                &operator, plant, tech, self.clock.current_day())) {
            return Ok(());
        }
        if kit.staged() {
            if loan.is_some() || !self.staged_checkout_valid(&kit, payer) {
                return Err(invalid("分批购置的原合同、付款人或待购数量已变"));
            }
        } else if self.has_owned_equipment(site) {
            return Err(invalid("原设备尚在运输、待安装或封存中，不能重复购置"));
        }
        // A payment for the old-format key also owns this order slot.
        if kit.key().strip_suffix("|works").is_some_and(|old| self.ledger.has_payment_batch(old)) {
            return Err(invalid("retrofit order already paid"));
        }
        if let Some(contracts) = &loan {
            if contracts.iter().any(|c|c.principal>self.bank_approval_room(&c.lender,&c.borrower,
                crate::formal_bootstrap::finance::private_credit::LoanPurpose::Expansion)) {
                return Ok(());
            }
            let lot = &kit.cargo[0].0;
            let mut lenders = BTreeSet::new();
            let terms: Vec<_> = contracts.iter().collect();
            let machinery_purchase = kit.machinery_purchase();
            let invalid_pledge = contracts.first().filter(|c| c.equipment_pledge.is_some())
                .is_some_and(|c| {
                    self.enterprises.lines.get(&c.firm).map(|line| &line.plant)
                        // The active line is temporarily removed during autonomous review.
                        .or_else(|| self.enterprise_opening.industry.get(&c.firm))
                        .is_none_or(|plant| !self.retrofit_pledge_current(plant, machinery_purchase, contracts))
                });
            if invalid_pledge
                || !self.retrofit_contract_principal_valid(&terms, Some(machinery_purchase))
                || self
                    .ledger
                    .default_account(&lot.owner)
                    .is_none_or(|b| b.account_id != payer)
                || self
                    .private_credit()
                    .retrofit_loans()
                    .any(|l| l.order() == kit.key())
                || contracts.iter().any(|contract| {
                    contract.order() != kit.key()
                        || contract.invoice != kit.total
                        || contract.issued_day != self.clock.current_day()
                        || contract.firm != lot.owner
                        || contract.borrower != lot.equipment.as_ref().unwrap().organization
                        || contract.principal <= 0
                        || !lenders.insert(&contract.lender)
                })
            {
                return Err(invalid("retrofit loan does not match purchase"));
            }
        }
        // A stale sub-order must invalidate the whole kit before any booking
        // or signed debit. Simulate the same ordered subtractions as credit_purchase.
        if kit.cargo.iter().any(|(_, plan, _)| plan.is_none()) && lot.id != self.freight.next_id()? {
            return Ok(());
        }
        let policy=self.trade_policy();
        let live = OnceCell::new();
        let mut fuel = FuelBasket::new(&live);
        for (lot,plan,_) in &kit.cargo {
            let e=lot.equipment.as_ref().unwrap();
            let Some(from)=terminal(self,&e.source_stock) else {return Ok(())};
            let Some(to)=terminal(self,&e.destination_stock) else {return Ok(())};
            let Some(plan) = plan else {
                if !e.source_stock.starts_with("market:center:") || !self.local_kit_delivery(lot)
                    || self.transport.freight_terminal(&to) != Some(lot.origin.as_str())
                    || kit.issued_minute != now
                    || self.macro_economy.credit_spot_quote(&self.macro_economy.local[&e.source_stock].unit,
                        &e.source_stock, &lot.good, lot.quantity_milli).ok()
                        != Some((lot.purchase_unit_price, lot.purchase_centimes))
                { return Ok(()); }
                continue;
            };
            if !fuel.take(self, plan) || self.equipment_trade_modes(&from,&to,&lot.good,&policy).is_none()
                || self.freight_trade_modes(lot,&plan.route().from,&plan.route().to,&policy).is_none() {
                return Ok(());
            }
        }
        let mut available = BTreeMap::new();
        let mut aggregate = BTreeMap::new();
        let mut receipts = BTreeMap::new();
        for (lot, _, _) in &kit.cargo {
            let e = lot.equipment.as_ref().unwrap();
            let node = &self.macro_economy.local[&e.source_stock];
            let unit = &node.unit;
            let due = receipts.entry(&e.source_stock).or_insert(node.receipts_due);
            let left = available
                .entry((&e.source_stock, &lot.good))
                .or_insert(node.goods[&lot.good].inventory);
            let total = aggregate
                .entry((unit, &lot.good))
                .or_insert(self.macro_economy.markets()[unit].commodities[&lot.good].inventory);
            let quantity = lot.quantity_milli as f64 / 1000.;
            if quantity > *left
                || lot.quantity_milli > (*left * 1000.).floor() as i64
                || quantity > *total + crate::formal_macro::QUANTITY_EPSILON
            {
                return Ok(());
            }
            *left -= quantity;
            *total -= quantity;
            if self
                .macro_economy
                .construction_input_quote(unit, &e.source_stock, &lot.good, lot.quantity_milli)
                .ok()
                != Some(lot.purchase_centimes)
                || *due > MAX_AMOUNT - lot.purchase_centimes
            {
                return Ok(());
            }
            *due += lot.purchase_centimes;
            self.ledger
                .ensure_market_seller(&self.macro_economy.markets()[unit].id)?;
        }
        if kit.staged() {
            for (lot, _, _) in &kit.cargo {
                for (account, _) in &lot.equipment.as_ref().unwrap().duties {
                    let gov = account.strip_prefix("account:treasury:").ok_or_else(|| invalid("关税收款方不符"))?;
                    self.ledger.treasury_account(gov)?;
                }
            }
        }
        let ledger = self.finance.trade_ledger(&mut self.ledger)?;
        let mut booked = Vec::new();
        let mut invoices = Vec::new();
        for (lot, plan, seller) in &kit.cargo {
            let reference = lot.purchase_reference();
            invoices.push((
                format!("purchase:{reference}"),
                seller.as_str(),
                lot.purchase_centimes,
                "purchase",
                reference.clone(),
            ));
            let Some(plan) = plan else { continue };
            let Ok(id) = self.transport.reserve_freight(plan.clone()) else {
                for id in booked {
                    self.transport.finish(id);
                }
                return Ok(());
            };
            booked.push(id);
            invoices.push((
                format!("transport:fare:{id}"),
                TRANSPORT_ACCOUNT,
                plan.fare_centimes(),
                "transport_fare",
                format!("transport:{id}"),
            ));
            for (i, (account, amount)) in lot.equipment.as_ref().unwrap().duties.iter().enumerate()
            {
                invoices.push((
                    format!("equipment-duty:{id}:{i}"),
                    account.as_str(),
                    *amount,
                    "import_duty",
                    reference.clone(),
                ));
            }
        }
        let legs = invoices
            .iter()
            .map(|(id, to, amount, kind, reference)| PaymentLeg {
                id,
                from: payer,
                to,
                amount: *amount,
                kind,
                reference,
            })
            .collect::<Vec<_>>();
        let key = kit.purchase_batch(now);
        let checkout = |l: &mut Ledger| l.batch_payment(&key, &legs, now, &BTreeMap::new());
        let credit = &mut self.finance.private_credit;
        let loans = loan.unwrap_or_default();
        let issues: Vec<_> = loans.iter().map(|l| l.funding(credit, payer)).collect();
        let result = fund(ledger, &issues, now, &checkout).map(|()| {
            for (loan, issue) in loans.into_iter().zip(issues) {
                // Financing this delivered kit is separate from the bank's
                // weekly register of industrial applicants.
                credit.flows.insert(issue.id.clone(), issue);
                credit.retrofits.insert(loan.kit.clone(), loan);
            }
        });
        if let Err(err) = result {
            for id in booked {
                self.transport.finish(id);
            }
            return Err(err);
        }
        // All withdrawals were checked under this exclusive world borrow.
        let mut reservations = booked.into_iter();
        for (mut lot, plan, _) in kit.cargo {
            let source = &lot.equipment.as_ref().unwrap().source_stock;
            let unit = self.macro_economy.local[source].unit.clone();
            let before = (lot.good == "machinery" && self.macro_economy.machine_close.is_some())
                .then(|| self.macro_economy.local[source].goods["machinery"].inventory);
            self.macro_economy.credit_purchase(
                &unit,
                source,
                &lot.good,
                lot.quantity_milli,
                |_| Ok(()),
            )?;
            if lot.good == "machinery" && field_machine(&lot.equipment.as_ref().unwrap().hold) {
                self.supply_farm_set(source, lot.id, lot.quantity_milli);
            }
            if let Some(before) = before {
                let ticket = self.economic_opening.industry_machine_sales().then_some(lot.id);
                let mut marks = self.macro_economy.machine_issue(source, before, lot.quantity_milli, ticket);
                marks.retain(|firm, _| self.machine_maker_at(firm, source));
                lot.equipment.as_mut().unwrap().machine_sources = marks;
            }
            let id = lot.id;
            self.freight.lots.insert(id, lot);
            if plan.is_some() {
                self.record_dispatch(id, reservations.next().expect("booked equipment dispatch"));
            }
        }
        Ok(())
    }

    // Index once per shift. Retain a negative balance only for a prospective
    // producer that must rebuild its own market's reserve before exporting.
    pub(in crate::formal_bootstrap) fn machine_shelves<'a>(&self, sources: impl Iterator<Item = &'a String>)
        -> BTreeMap<String, f64> {
        let Some((_, days, liquidity)) = self.macro_economy.freight_terms("machinery")
            else { return BTreeMap::new() };
        let producers: BTreeSet<_> = sources.collect();
        let mut shelves = BTreeMap::new();
        for (id, node) in &self.macro_economy.local {
            let Some(stock) = node.goods.get("machinery") else { continue };
            let daily = node.funded_daily_orders("machinery");
            let balance = if id.starts_with("market:center:") {
                stock.inventory - export_reserve(daily, stock.produced, days)
            } else {
                // Same reserve and liquidity ceiling as aggregate_surplus,
                // retaining any deficit for the future-shift estimate.
                (stock.inventory - (stock.demanded * 10.).max(crate::formal_macro::SPOT_DAYS * daily))
                    .min(liquidity - stock.exports)
            };
            if balance.is_finite() && (wave_limit(i64::MAX, balance, 0) > 0 || producers.contains(id)) {
                shelves.insert(id.clone(), balance);
            }
        }
        shelves
    }

    pub(in crate::formal_bootstrap) fn machine_shelf_milli(&self, stock: f64) -> i64 {
        wave_limit(i64::MAX, stock, 0).max(0)
    }

    pub(in crate::formal_bootstrap) fn machine_output_needed(&self, shelves: &BTreeMap<String, f64>,
        center: &str, source: &str, gap: i64) -> Option<i64> {
        let balance = *shelves.get(source)?;
        if source == center { return Some(gap); }
        if !source.starts_with("market:center:") {
            let (_, _, liquidity) = self.macro_economy.freight_terms("machinery")?;
            let stock = &self.macro_economy.local[source].goods["machinery"];
            let available = wave_limit(i64::MAX, balance, 0).max(0);
            if wave_limit(i64::MAX, liquidity - stock.exports, 0) < available.checked_add(gap)? {
                return None;
            }
        }
        gap.checked_add((-balance.min(0.) * 1000.).ceil() as i64)
    }

    pub(in crate::formal_bootstrap) fn machine_shortfall(&mut self, plant: &IndustrialPlant,
        center: &str, target: &ProductionMethod, lines: u32, owner: &str, budget: i64,
        shelves: &BTreeMap<String, f64>, preview: Option<i64>) -> io::Result<Option<i64>> {
        let mut inquiry = MachineInquiry { joint: None, traffic: MachineUse::default(),
            shelves, preview, future: None, minimum_sale: 0,
            shortfall: None, delivered: None, installation: 0 };
        self.quote_kit_inner::<false>(plant, center, target, lines, owner, budget, None,
            &mut [], &mut [], None, Some(&mut inquiry))?;
        Ok(inquiry.shortfall)
    }

    pub(in crate::formal_bootstrap) fn machine_kit_forecast(&mut self, plant: &IndustrialPlant,
        center: &str, target: &ProductionMethod, lines: u32, owner: &str, budget: i64, installation: i64,
        shelves: &BTreeMap<String, f64>, source: &str, gap: i64, ready: i64, minimum_sale: i64)
        -> io::Result<Option<(i64, i64, MachineUse)>> {
        let mut inquiry = MachineInquiry { joint: None, traffic: MachineUse::default(),
            shelves, preview: None, future: Some((source, gap, ready)), minimum_sale,
            shortfall: None, delivered: None, installation };
        self.quote_kit_inner::<false>(plant, center, target, lines, owner, budget, None,
            &mut [], &mut [], None, Some(&mut inquiry))?;
        Ok(inquiry.delivered.map(|(cost, arrival)| (cost, arrival, inquiry.traffic)))
    }

    pub(in crate::formal_bootstrap) fn first_machine_candidate(&self, plant: &IndustrialPlant,
        target: &ProductionMethod, operator: &str, owner: &str, payer: &str) -> bool {
        let Some(active) = plant.method.as_ref() else { return false };
        self.original_workshop(plant) && owner == plant.firm() && operator == plant.organization()
            && payer == plant.account() && !self.has_owned_equipment(operator)
            && self.can_commission_method(operator, plant, &target.id)
            && crate::tech_pm::industrial::compatible_predecessor(&active.id, &target.id)
            && installments::standard(active, target).is_some()
    }

    pub(in crate::formal_bootstrap) fn machine_joint_forecast(&mut self, plant: &IndustrialPlant,
        center: &str, method: &ProductionMethod, lines: u32, budget: i64, ready: i64,
        shares: &BTreeMap<String, i64>) -> io::Result<Option<(i64, i64, MachineUse)>> {
        let Some(need) = method.equipment_milli.get("machinery") else { return Ok(None) };
        let mut shelves = BTreeMap::new();
        let mut quantity = 0i64;
        for (source, &qty) in shares {
            if qty <= 0 || !self.macro_economy.local.contains_key(source) { return Ok(None); }
            quantity = quantity.saturating_add(qty);
            shelves.insert(source.clone(), 0.);
        }
        if quantity == 0 || quantity > i64::from(*need) { return Ok(None); }
        let mut target = method.clone();
        target.equipment_milli.insert("machinery".into(), quantity as u32);
        let mut inquiry = MachineInquiry { joint: Some(shares), traffic: MachineUse::default(),
            shelves: &shelves, preview: Some(ready), future: None, minimum_sale: 0,
            shortfall: None, delivered: None, installation: i64::from(method.retrofit_centimes) };
        self.quote_kit_inner::<false>(plant, center, &target, lines, &plant.firm(), budget, None,
            &mut [], &mut [], None, Some(&mut inquiry))?;
        Ok(inquiry.delivered.map(|(cost, arrival)| (cost, arrival, inquiry.traffic)))
    }

    // Upper bound before checking any routes. Include even inaccessible offers:
    // a blocked shipment alone must never be a reason to commission new machines.
    pub(in crate::formal_bootstrap) fn machine_offer_bound(&self) -> (i64, BTreeMap<String, i64>) {
        let mut total = 0i64;
        let mut local_only = BTreeMap::new();
        let Some((_, days, _)) = self.macro_economy.freight_terms("machinery")
            else { return (i64::MAX, local_only) };
        for (id, node) in &self.macro_economy.local {
            let Some(stock) = node.goods.get("machinery") else { continue };
            let located = id.starts_with("market:center:");
            let surplus = if located {
                stock.inventory - export_reserve(node.funded_daily_orders("machinery"), stock.produced, days)
            } else {
                self.macro_economy.aggregate_surplus(&node.unit, "machinery")
            };
            let sale = wave_limit(i64::MAX, surplus, 0).max(0);
            total = total.saturating_add(sale);
            if located {
                let held = wave_limit(i64::MAX, stock.inventory, 0).saturating_sub(sale);
                if held > 0 { local_only.insert(id.clone(), held); }
            }
        }
        (total, local_only)
    }

    pub(in crate::formal_bootstrap) fn equipment_owners_waiting(&self) -> (BTreeSet<String>, BTreeSet<String>) {
        self.freight.lots.values().filter_map(|lot| {
            let equipment = lot.equipment.as_ref()?;
            equipment.installed_minute.is_none().then(|| (lot.owner.clone(), equipment.organization.clone()))
        }).unzip()
    }

    pub(in crate::formal_bootstrap) fn machine_interest_buyer(&self, site: &str, owner: &str, operator: &str) -> bool {
        self.equipment_buyer(site, owner) == Some(operator)
    }

    // Price the full future lot at the existing ask, without asking the
    // warehouse for a sale, constructing a FreightLot or booking the train.
    pub(in crate::formal_bootstrap) fn machine_interest_cost(&mut self, plant: &IndustrialPlant,
        center: &str, source: &str, qty: i64, ready: i64, budget: i64) -> Option<(i64, i64)> {
        let node = self.macro_economy.local.get(source)?;
        let stock = node.goods.get("machinery")?;
        let ticks = stock.ask_ticks_at(stock.price_centimes);
        if qty <= 0 || ticks <= 0 { return None; }
        let value = i64::try_from(crate::formal_household::demand::precise_expense(
            qty as u64, ticks as u64)).ok()?;
        if value <= 0 || value > budget || value > MAX_AMOUNT - node.receipts_due { return None; }
        let to = terminal(self, center)?;
        if source == center {
            let station = self.transport.freight_terminal(&to)?;
            return (self.local_machine_orders() && center.starts_with("market:center:")
                && self.credit_center(plant).ok()? == center && node.unit == plant.polity
                && self.market_unit_at(station)? == plant.polity).then_some((value, ready));
        }
        if !source.starts_with("market:center:") {
            let (_, _, liquidity) = self.macro_economy.freight_terms("machinery")?;
            if wave_limit(qty, liquidity - stock.exports, 0) < qty { return None; }
        }
        let from = terminal(self, source)?;
        let policy = self.trade_policy();
        let modes = self.equipment_trade_modes(&from, &to, "machinery", &policy)?;
        let slots = self.macro_economy.freight_terms("machinery")?.0.slots_milli(qty).ok()?;
        let path = self.transport.bulk_route_for_load(&from, &to, modes, slots)?;
        if self.market_unit_at(&path.route.from)? != node.unit { return None; }
        let plan = self.quote_kit_freight(&path, modes, &mut BunkerRoutes::default(), slots, ready, i64::MAX,
            None, &FuelBasket::new(&OnceCell::new())).ok()?;
        if plan.fare_centimes() <= 0 { return None; }
        let places = (source.starts_with("market:center:") && center.starts_with("market:center:"))
            .then_some((from.as_str(), to.as_str()));
        let mut total = value.checked_add(plan.fare_centimes())?;
        for (gov, duty) in self.import_duties_with_policy(Some(&policy), &node.unit, &plant.polity, places, value) {
            let account = format!("account:treasury:{gov}");
            if self.ledger.room_for_receipt(&account).unwrap_or(MAX_AMOUNT) < duty { return None; }
            total = total.checked_add(duty)?;
        }
        if node.unit != plant.polity {
            // Risk allowance only. The existing equipment invoice stays unchanged.
            let rate = self.transport.marine_cover_bp(plan.route());
            total = total.checked_add(crate::formal_macro::marine_premium(rate, value))?;
        }
        (total <= budget).then_some((total, plan.arrival_minute()))
    }

    pub(in crate::formal_bootstrap) fn pending_kit_organizations(&self) -> BTreeSet<String> {
        self.freight.lots.values()
            .filter_map(|lot| lot.equipment.as_ref()?.pending_organization())
            .map(str::to_owned)
            .collect()
    }

    pub(in crate::formal_bootstrap) fn pending_kit(&self, org: &str) -> Option<Order> {
        let mut lots = self
            .freight
            .lots
            .values()
            .filter(|lot| {
                lot.equipment.as_ref().and_then(OwnedEquipment::pending_organization) == Some(org)
            })
            .peekable();
        let key = lots.peek()?.equipment.as_ref()?.hold.clone();
        let (_, _, target, lines) = parse_key(&key)?;
        let mut order = Order {
            target: target.into(),
            lines,
            ready: true,
            machinery: 0,
            quantities: BTreeMap::new(),
            key,
        };
        for lot in lots {
            order.ready &= lot.equipment.as_ref().is_some_and(|e| e.hold == order.key)
                && matches!(lot.state, FreightState::Delivered { .. })
                && self.equipment_operator(lot).is_some()
                && lot.equipment.as_ref().is_some_and(|e| e.supplement.is_none())
                && !self.unpaid_cargo_bill(lot.id);
            let qty = order.quantities.entry(lot.good.clone()).or_default();
            if let Some(total) = qty.checked_add(lot.quantity_milli) {
                *qty = total;
            } else {
                order.ready = false;
            }
            if lot.good == "machinery" {
                order.machinery = *qty;
            }
        }
        if order.staged() {
            let (_, firm, ..) = parse_key(&order.key)?;
            let base = self.enterprise_opening.industry.get(firm)?;
            let options = catalog().site_options(&base.recipe, lines, base.batch_scale());
            order.ready &= options.method(&order.target).is_ok_and(|m|
                m.equipment_milli.get("machinery").is_some_and(|&q| i64::from(q) == order.machinery));
        }
        Some(order)
    }

    pub(in crate::formal_bootstrap) fn kit_matches_site(&self, site: &str, order: &Order) -> bool {
        order.ready && self.kit_manifest_matches_site(site,order)
    }

    pub(in crate::formal_bootstrap) fn kit_manifest_matches_site(&self, site:&str, order:&Order) -> bool {
        let Some((_, firm, _, _)) = parse_key(&order.key) else { return false };
        let Some(line) = self.enterprises.lines.get(firm) else { return false };
        let plant = &line.plant;
        let lines = self.private_credit().sites.get(site).map_or(plant.daily_capacity, |s| s.daily_capacity);
        if plant.organization() != site || lines != i64::from(order.lines) || line.state.retrofit().is_some()
            || self.enterprises.construction.removed(firm)
            || self.administrative_state.get(plant.district_id).is_some_and(|s| s.contested) { return false; }
        let options = catalog().site_options(&plant.recipe, order.lines, plant.batch_scale());
        let (Ok(active), Ok(target)) = (options.method(line.state.current_id()), options.method(&order.target))
            else { return false };
        order.complete_manifest(active, target) || (self.original_workshop(plant) && order.part_paid(active, target))
    }

    pub(in crate::formal_bootstrap) fn kit_site(&self, hold: &str) -> Option<String> {
        let (_, firm, _, _) = parse_key(hold)?;
        Some(self.funded_site_base(firm)?.organization())
    }

    pub(in crate::formal_bootstrap) fn farm_kit_installed(&self,id:u64)->Option<i64> {
        Some(self.freight.lots.get(&id)?.equipment.as_ref()?.installed_minute?/MINUTES_PER_DAY)
    }

    pub(in crate::formal_bootstrap) fn farm_kit_source(&self,id:u64,source:&str,day:u32,milli:i64,installed:bool)->bool {
        let Some(lot)=self.freight.lots.get(&id) else {return false};
        let Some(e)=lot.equipment.as_ref() else {return false};
        let bill=format!("purchase:{}",lot.purchase_reference());
        let now=i64::from(day)*MINUTES_PER_DAY;
        lot.good=="machinery" && lot.purchase_centimes>0 && lot.purchase_quantity()>=milli
            && e.source_stock == source && field_machine(&e.hold)
            && self.lot_signing_minute(lot) == Some(now)
            && self.ledger.payment_batch_ids(&batch_key(&e.hold, now)).is_some_and(|ids|
                ids.iter().any(|v| v.as_str() == Some(bill.as_str())))
            && (!installed || e.installed_minute.is_some_and(|m|m>now && m<=self.clock.snapshot().total_minutes)
                && lot.quantity_milli>=milli && matches!(lot.state,FreightState::Delivered{..})
                && !self.unpaid_cargo_bill(id) && !self.ledger.disputed(&bill)
                && !self.ledger.disputed(&e.hold) && !self.ledger.disputed(&batch_key(&e.hold, now))
                && lot.dispatches.iter().all(|d|!self.ledger.disputed(&format!("transport:fare:{}",d.reservation_id))))
    }

    pub(in crate::formal_bootstrap) fn kit_purchase_day(&self, hold: &str) -> Option<i64> {
        Some(parse_key(hold)?.0 / MINUTES_PER_DAY)
    }

    pub(in crate::formal_bootstrap) fn kit_custody_dates(&self, hold: &str) -> Option<(i64, Option<i64>)> {
        let (purchase, ..) = parse_key(hold)?;
        let mut lots = self.freight.lots.values().filter(|l| l.equipment.as_ref().is_some_and(|e| e.hold == hold)).peekable();
        let installed = lots.peek()?.equipment.as_ref()?.installed_minute;
        lots.all(|l| matches!(l.state, FreightState::Delivered { .. }) && !self.unpaid_cargo_bill(l.id)
            && l.equipment.as_ref().is_some_and(|e| e.supplement.is_none() && e.installed_minute == installed))
            .then_some((purchase / MINUTES_PER_DAY, installed.map(|m| m / MINUTES_PER_DAY)))
    }

    pub(in crate::formal_bootstrap) fn verify_kit_payment(&self, order: &Order, payer: &str,
        plant: &IndustrialPlant) -> io::Result<()> {
        let mut invoice = KitInvoice::default();
        for lot in self.freight.lots.values().filter(|lot| lot.equipment_order() == Some(order.key.as_str())) {
            invoice.record(self, lot, plant)?;
        }
        if invoice.started.is_some() || invoice.payer != payer || !invoice.matches(&self.ledger, &order.key) {
            return Err(invalid("改装开工方与整套设备购货原票不符"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn install_kit(&mut self, order: Order, now: i64) {
        for e in self
            .freight
            .lots
            .values_mut()
            .filter_map(|l| l.equipment.as_mut())
            .filter(|e| e.hold == order.key)
        {
            e.installed_minute = Some(now);
        }
    }
}

fn parse_key(key: &str) -> Option<(i64, &str, &str, u32)> {
    let mut parts = key.strip_prefix(PREFIX)?.split('|');
    let result = (
        parts.next()?.parse().ok()?,
        parts.next()?,
        parts.next()?,
        parts.next()?.parse().ok()?,
    );
    match (parts.next(), parts.next()) {
        (None, None) | (Some("works" | "staged"), None) => Some(result),
        _ => None,
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn retrofit_invoice(
        &self,
        key: &str,
        firm: &str,
        day: i64,
    ) -> Option<i64> {
        let (minute, buyer, _, _) = parse_key(key)?;
        if buyer != firm || minute != day * MINUTES_PER_DAY {
            return None;
        }
        let mut total = 0i64;
        for lot in self.freight.lots.values() {
            let Some(e) = lot.equipment.as_ref().filter(|e| e.hold == key) else {
                continue;
            };
            total = total
                .checked_add(lot.purchase_centimes)?
                .checked_add(if self.local_kit_delivery(lot) { 0 } else { lot.dispatches.first()?.fare_centimes })?;
            for (_, duty) in &e.duties {
                total = total.checked_add(*duty)?;
            }
        }
        Some(total)
    }

    pub(in crate::formal_bootstrap) fn retrofit_machinery_invoice(
        &self, key: &str, firm: &str, day: i64,
    ) -> Option<i64> {
        let (minute, buyer, _, _) = parse_key(key)?;
        if buyer != firm || minute != day.checked_mul(MINUTES_PER_DAY)? {
            return None;
        }
        self.freight.lots.values().filter(|lot| {
            lot.good == "machinery" && lot.equipment.as_ref().is_some_and(|e| e.hold == key)
        }).try_fold(0_i64, |n, lot| n.checked_add(lot.purchase_centimes))
    }

    pub(super) fn kit_invoice(
        &self,
        lot: &FreightLot,
        payer: &str,
        reference: &str,
    ) -> io::Result<i128> {
        let bad = || invalid("invalid retrofit shipment");
        let e = lot.equipment.as_ref().ok_or_else(bad)?;
        let (_, firm, _, _) = parse_key(&e.hold).ok_or_else(bad)?;
        let plant = &self.enterprises.lines.get(firm).ok_or_else(bad)?.plant;
        self.kit_invoice_at(lot, payer, reference, plant)
    }

    // The live PM review temporarily detaches the line book.
    fn kit_invoice_at(&self, lot: &FreightLot, payer: &str, reference: &str,
        plant: &IndustrialPlant) -> io::Result<i128> {
        let bad = || invalid("invalid retrofit shipment");
        let e = lot.equipment.as_ref().ok_or_else(bad)?;
        let (_, firm, _, _) = parse_key(&e.hold).ok_or_else(bad)?;
        let minute = self.lot_signing_minute(lot).ok_or_else(bad)?;
        if firm != plant.firm() || e.organization != plant.organization()
            || lot.arbitrage.is_some()
            || e.hold.ends_with(SUFFIX) && (!self.economic_opening.industry_installments()
                || lot.owner != firm || lot.good != "machinery" || minute < 0)
            || !self.ledger.has_payment_batch(&batch_key(&e.hold, minute))
            || e.installed_minute.is_some_and(|m| {
                m <= minute || !matches!(lot.state, FreightState::Delivered { .. })
            })
        {
            return Err(bad());
        }
        if e.source_stock == e.destination_stock {
            if !self.local_kit_delivery(lot)
                || minute < 0 || minute > self.clock.snapshot().total_minutes
                || e.installed_minute.is_some_and(|m| m > self.clock.snapshot().total_minutes)
            { return Err(bad()); }
            return Ok(i128::from(lot.purchase_centimes));
        }
        let dispatch = lot.dispatches.first().filter(|_| lot.valid_equipment_route()).ok_or_else(bad)?;
        for (i, (account, amount)) in e.duties.iter().enumerate() {
            if !self.ledger.has_payment(
                &format!("equipment-duty:{}:{i}", dispatch.reservation_id),
                payer,
                account,
                *amount,
                "import_duty",
                reference,
            ) {
                return Err(bad());
            }
        }
        Ok(i128::from(lot.purchase_centimes))
    }

    // Native restore reconstructs local markets after the transport book.
    // Check endpoints against those stocks, never against the empty opening map.
    pub(crate) fn validate_kits(&self) -> io::Result<()> {
        let bad = || invalid("retrofit order does not match delivered inputs or contract");
        let mut kits = BTreeMap::<_, BTreeMap<_, i64>>::new();
        let mut invoices = BTreeMap::<&str, KitInvoice>::new();
        let mut sources = BTreeSet::new();
        let mut grouped = BTreeSet::new();
        for lot in self.freight.lots.values() {
            if let Some(e) = lot.equipment.as_ref().filter(|e| e.machine_sales.is_some()) {
                let group = e.machine_sales.as_ref().unwrap();
                if !self.economic_opening.industry_machine_sales() || group.total <= 0
                    || group.makers.is_empty() || group.tickets.len() < 2
                    || group.tickets.last() != Some(&lot.id)
                    || group.tickets.windows(2).any(|w| w[0] >= w[1])
                    || group.makers.values().map(|&n| i128::from(n)).sum::<i128>() > i128::from(group.total)
                { return Err(bad()); }
                let at = self.lot_signing_minute(lot).ok_or_else(bad)?;
                if at % MINUTES_PER_DAY != 0 { return Err(bad()); }
                let mut withdrawn = 0_i64;
                for id in &group.tickets {
                    let part = self.freight.lots.get(id).ok_or_else(bad)?;
                    let origin = part.equipment.as_ref().ok_or_else(bad)?;
                    if !grouped.insert(*id) || part.good != "machinery" || !origin.is_conversion()
                        || origin.source_stock != e.source_stock || self.lot_signing_minute(part) != Some(at)
                        || part.purchase_quantity() <= 0 { return Err(bad()); }
                    withdrawn = withdrawn.checked_add(part.purchase_quantity()).ok_or_else(bad)?;
                }
                if withdrawn > group.total { return Err(bad()); }
                for (maker, &made) in &group.makers {
                    let plant = &self.enterprises.lines.get(maker).ok_or_else(bad)?.plant;
                    if made <= 0 || made > group.total || plant.recipe != "machine_works"
                        || plant.is_market_opening() || self.credit_center(plant)? != e.source_stock
                    { return Err(bad()); }
                    let other = group.total - made;
                    let mut proven = 0;
                    for id in &group.tickets {
                        let part = &self.freight.lots[id];
                        let mark = part.equipment.as_ref().unwrap().machine_sources.get(maker).copied().unwrap_or(0);
                        if mark != (part.purchase_quantity() - other).max(0) { return Err(bad()); }
                        proven += mark;
                    }
                    if withdrawn - other <= proven { return Err(bad()); }
                }
            }
            if let Some(e) = lot.equipment.as_ref().filter(|e| !e.machine_sources.is_empty()) {
                if !self.economic_opening.industry_machine_origin() || !e.is_conversion()
                    || lot.good != "machinery" || e.machine_sources.values().map(|&n| i128::from(n)).sum::<i128>()
                        > i128::from(lot.purchase_quantity()) { return Err(bad()); }
                for (maker, &n) in &e.machine_sources {
                    let plant = &self.enterprises.lines.get(maker).ok_or_else(bad)?.plant;
                    if n <= 0 || plant.recipe != "machine_works" || plant.is_market_opening()
                        || self.credit_center(plant)? != e.source_stock { return Err(bad()); }
                }
            }
            let Some(e) = lot.equipment.as_ref().filter(|e| e.is_conversion()) else {
                continue;
            };
            let (_, firm, _, _) = parse_key(&e.hold).ok_or_else(bad)?;
            let plant = &self.enterprises.lines.get(firm).ok_or_else(bad)?.plant;
            if self.economic_opening.industry_lighting() {
                invoices.entry(&e.hold).or_default().record(self, lot, plant)?;
            }
            let from = terminal(self, &e.source_stock).ok_or_else(bad)?;
            let to = terminal(self, &e.destination_stock).ok_or_else(bad)?;
            let market = &self.macro_economy.markets()[&plant.polity].id;
            let endpoints_match = if e.source_stock == e.destination_stock {
                self.local_kit_delivery(lot)
                    && self.macro_economy.local[&e.source_stock].unit == plant.polity
                    && self.transport.freight_terminal(&to) == Some(lot.origin.as_str())
            } else {
                let dispatch = lot.dispatches.first().filter(|_| lot.valid_equipment_route()).ok_or_else(bad)?;
                self.transport.freight_terminal(&from) == Some(dispatch.from.as_str())
                    && self.transport.freight_terminal(&to) == Some(dispatch.to.as_str())
            };
            if self.credit_center(plant).as_ref().unwrap_or(market) != &e.destination_stock
                || self.market_unit_at(&lot.origin)
                    != Some(self.macro_economy.local[&e.source_stock].unit.as_str())
                || !endpoints_match
            {
                return Err(invalid(
                    "retrofit endpoints differ from the contracting markets",
                ));
            }
            let signed = if e.hold.ends_with(SUFFIX) { self.lot_signing_minute(lot).ok_or_else(bad)? } else { 0 };
            if ((lot.good != "machinery" || e.source_stock == e.destination_stock)
                    && !sources.insert((&e.hold, signed, &lot.good, &e.source_stock)))
                || lot.quantity_milli <= 0
            {
                return Err(bad());
            }
            let total = kits
                .entry((&e.hold, e.installed_minute))
                .or_default()
                .entry(lot.good.clone())
                .or_default();
            *total = total.checked_add(lot.quantity_milli).ok_or_else(bad)?;
        }
        if self.economic_opening.industry_installments() {
            // Each retained equipment purchase pins its whole payment batch.
            // Require the reverse link as well, including later cash tranches.
            let expected: BTreeSet<_> = invoices.iter().filter(|(hold, _)| hold.ends_with(SUFFIX))
                .flat_map(|(&hold, invoice)| invoice.receipts.keys().map(move |&m| batch_key(hold, m)))
                .collect();
            if self.ledger.retrofit_batches().any(|id|
                (id.ends_with(SUFFIX) || id.contains("|staged|")) && !expected.contains(id))
            { return Err(invalid("分批购机凭据缺少对应货批")); }
        }
        let mut installed = BTreeSet::new();
        let mut pending = BTreeSet::new();
        for ((key, start), goods) in kits {
            let (minute, firm, target, lines) = parse_key(key).ok_or_else(bad)?;
            let invoice = invoices.get(key.as_str());
            if invoice.is_some_and(|bill| !bill.matches(&self.ledger, key)) { return Err(bad()); }
            let line = self.enterprises.lines.get(firm).ok_or_else(bad)?;
            if !(1..=1000).contains(&lines) || minute % MINUTES_PER_DAY != 0 {
                return Err(bad());
            }
            let options =
                catalog().site_options(&line.plant.recipe, lines, line.plant.batch_scale());
            let mut previous = line.plant.opening_method_id();
            if let Some(start) = start {
                let job = line
                    .state
                    .contracts()
                    .find(|job| {
                        if job.started_minute == start {
                            return true;
                        }
                        previous = &job.target_id;
                        false
                    })
                    .ok_or_else(bad)?;
                if !job.uses_freight()
                    || job.target_id != target
                    || job.lines != lines
                    || invoice.is_some_and(|bill| !job.payer_is(&bill.payer))
                    || !installed.insert((firm, start))
                {
                    return Err(bad());
                }
            } else {
                if line.state.retrofit().is_some() || !pending.insert(firm) {
                    return Err(bad());
                }
                previous = line.state.current_id();
            }
            let active = options.method(previous)?;
            let method = options.method(target)?;
            if key.ends_with(SUFFIX) {
                let need = installments::standard(active, method).ok_or_else(bad)?;
                let base = self.enterprise_opening.industry.get(firm).ok_or_else(bad)?;
                let paid = *goods.get("machinery").ok_or_else(bad)?;
                if !self.original_workshop(base) || invoice.is_none_or(|i| i.payer != base.account())
                    || goods.len() != 1 || paid > need || minute < 0 || previous == target
                    || self.private_credit().retrofit_loans().any(|l| l.order() == key.as_str())
                    || paid == need && invoice.is_none_or(|bill| bill.receipts.len() < 2)
                    || !crate::tech_pm::industrial::site_allows(base.registered_key(), target)
                    || !crate::tech_pm::industrial::compatible_predecessor(previous, target)
                { return Err(bad()); }
                if start.is_none() && paid < need { continue; }
            }
            if target == previous
                || goods != bill(active, method, key.ends_with("|works"))
            {
                return Err(bad());
            }
        }
        for (firm, line) in &self.enterprises.lines {
            if line.state.contracts().any(|j| {
                j.uses_freight() && !installed.contains(&(firm.as_str(), j.started_minute))
            }) {
                return Err(bad());
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn delivered_machinery(&self, firm: &str) -> i64 {
        self.freight
            .lots
            .values()
            .filter(|lot| {
                lot.owner == firm
                    && lot.good == "machinery"
                    && lot.equipment.as_ref().is_some_and(|e| e.is_conversion())
                    && matches!(lot.state, FreightState::Delivered { .. })
            })
            .map(|lot| lot.quantity_milli)
            .sum()
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn retrofit_counts(&self) -> (usize, usize, usize, usize) {
        let mut orders = BTreeMap::new();
        for lot in self.freight.lots.values() {
            let Some(e) = lot.equipment.as_ref().filter(|e| e.is_conversion()) else {
                continue;
            };
            if lot.good == "machinery" {
                *orders.entry(&e.hold).or_insert(true) &=
                    matches!(lot.state, FreightState::Delivered { .. });
            }
        }
        let mut count = (
            orders.len(),
            orders.values().filter(|&&ready| ready).count(),
            0,
            0,
        );
        for job in self
            .enterprises
            .lines
            .values()
            .flat_map(|line| line.state.contracts())
            .filter(|j| j.uses_freight())
        {
            count.2 += 1;
            count.3 += usize::from(job.remaining_days == 0);
        }
        count
    }
}

#[test]
#[ignore = "requires WWO_DATA_DIR with the installed regional atlas and water geometry"]
fn batch3_v2_local_machinery_short_kit_keeps_stock_and_cash() -> io::Result<()> {
    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let bootstrap = crate::formal_bootstrap::WorldBootstrap::load_joint_industry_candidate(&data, &water)?;
    let mut w = bootstrap.create("country_fra")?;
    let firm = "firm:branobel";
    let plant = w.enterprises.lines[firm].plant.clone();
    let center = w.credit_center(&plant)?;
    let lines = plant.daily_capacity as u32;
    let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
    let target = options.method("oil_refinery.cracking")?;
    let need = i64::from(target.equipment_milli["machinery"]);
    let balances = |w: &InitialWorld| {
        let node = &w.macro_economy.local[&center];
        (node.goods["machinery"].inventory, node.receipts_due,
            w.ledger.default_account(firm).unwrap().available, w.freight.lots.len())
    };
    let before = balances(&w);
    let budget = before.2 - w.ledger.dividend_guard(&plant.account(), firm)
        - i64::from(target.retrofit_centimes);
    assert!(w.local_machine_orders());
    assert!(center.starts_with("market:legacy_aggregate:"));
    assert!(w.local_machine_supply(&center, &plant.polity, need, budget, 0).is_none());
    let mut local = [w.macro_economy.local.keys()
        .find_map(|id| w.local_machine_supply(id, &plant.polity, need, budget, 0))
        .expect("located Russian machinery shelf")];
    let source = local[0].source.clone();
    let available = wave_limit(need, w.macro_economy.local[&source].goods["machinery"].inventory, 0);
    assert!(available > 0 && available < need);
    assert_eq!(local[0].costs.len(), available as usize + 1);
    assert!(local[0].plans.is_empty());
    let (_, price) = w.macro_economy.credit_spot_quote(&plant.polity, &source, "machinery", available)?;
    assert_eq!(local[0].costs[available as usize], price);
    assert_eq!(cheapest(&mut local, available, price), Some(vec![(0, available)]));
    assert!(cheapest(&mut local, available, price - 1).is_none());
    assert!(w.quote_kit(&plant, &center, target, lines, firm, budget)?.is_none());
    assert_eq!(balances(&w), before);
    Ok(())
}

#[test]
fn machinery_waves_keep_only_goods_and_duty() {
    let mut invoices = Vec::new();
    let mut spare = 2;
    assert_eq!(wave_invoice(&mut invoices, &mut spare, true, 1, 100, || Ok(33), |v| v / 10), Some((33, 3)));
    assert_eq!(wave_invoice(&mut invoices, &mut spare, true, 2, 100, || Ok(65), |v| v / 10), Some((65, 6)));
    assert_eq!(spare, 0);
    assert_eq!(wave_invoice(&mut invoices, &mut spare, true, 1, 33, || panic!(), |_| panic!()), Some((33, 3)));
    assert_eq!(wave_invoice(&mut invoices, &mut spare, true, 2, 64, || panic!(), |_| panic!()), None);
    assert_eq!(wave_invoice(&mut invoices, &mut spare, true, 3, 100, || Ok(98), |v| v / 10), Some((98, 9)));
    assert_eq!(invoices.len(), 2);
    let mut other = Vec::new();
    assert_eq!(wave_invoice(&mut other, &mut spare, true, 1, 33, || Ok(32), |_| 1), Some((32, 1)));
    assert_eq!(other.capacity(), 0);
    // The original floating-point shelf check floors (0.125 - 0.100) * 1000.
    assert_eq!(wave_limit(100, 0.125, 100), 24);
    assert_eq!(wave_limit(100, 0.125, 125), 0);
    let mut single = Vec::new();
    let mut spare = KIT_INVOICE_SLOTS;
    assert_eq!(wave_invoice(&mut single, &mut spare, false, 1, 33, || Ok(33), |_| 0), Some((33, 0)));
    assert_eq!(spare, KIT_INVOICE_SLOTS);
    assert!(single.is_empty());
}

#[test]
fn p492_combination_cost_includes_the_last_slot() {
    let curve = |prices: &[i64], floor| Supply {
        source: String::new(),
        costs: prices.to_vec(),
        plans: BTreeMap::new(),
        floor,
    };
    // Taking all three units at the best average price costs 9 + 8.
    // Taking two from each costs 7 + 9, including the last paid slot.
    let mut offers = [curve(&[0, 5, 7, 9], (9, 3)), curve(&[0, 8, 9], (9, 2))];
    assert_eq!(cheapest(&mut offers, 4, 16), Some(vec![(0, 2), (1, 2)]));
    assert!(cheapest(&mut offers, 4, 15).is_none());
    assert!(cheapest(&mut offers, 6, 100).is_none());
}
