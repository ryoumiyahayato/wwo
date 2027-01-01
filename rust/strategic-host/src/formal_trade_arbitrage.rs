//! Daily spot consignments from registered merchants to connected markets.
//! The exporting firm bears the tariff, freight and resale price risk.
use super::logistics::{DenyReason, ShipmentPreview, ShipmentRequest, StandingRouteStatus};
use super::{FreightLot, FreightState, InitialWorld, Ledger, Plan, TradePolicy, Traffic, TRANSPORT_ACCOUNT};
use crate::{
    formal_bootstrap::allocation::{AllocationBook, Claim, Priority},
    formal_bootstrap::bulk_trade::{InboundBook, uncovered},
    formal_bootstrap::market_party::{BackgroundPool, MarketFirm, OrgId},
    formal_bootstrap::organization_registration::Organization,
    formal_ledger::PaymentLeg,
    formal_macro::{FreightMass, RetailQuote, PRICE_SCALE},
    formal_save::invalid,
};
use std::{collections::BTreeMap, io, sync::OnceLock};
use rayon::prelude::*;
use crate::transport::operations::BunkerRoutes;
#[path="formal_freight/trains.rs"]
pub(super) mod trains;
#[path="formal_freight/inquiries.rs"]
pub(super) mod inquiries;

const CLEARING: &str = "scenario:livelihood_r1";

fn consignment_eta(state: &FreightState, ticket: u64, pending: bool, now: i64, cutoff: i64,
    inbound: impl FnOnce(u64) -> Option<i64>) -> Option<i64> {
    match state {
        FreightState::InTransit { reservation_id, .. } if *reservation_id == ticket =>
            inbound(ticket).filter(|&at| at <= cutoff),
        FreightState::Delivered { .. } if pending => Some(now),
        _ => None,
    }
}

#[test]
fn returning_consignment_exits_both_windows_but_unsold_delivery_remains() {
    let leg = FreightState::InTransit { reservation_id: 7, destination: "B".into() };
    let landed = FreightState::Delivered { destination: "B".into() };
    for cutoff in [90, i64::MAX] {
        assert_eq!(consignment_eta(&leg, 7, true, 30, cutoff, |_| None), None);
        assert_eq!(consignment_eta(&leg, 7, true, 30, cutoff, |_| Some(91)), (cutoff >= 91).then_some(91));
        assert_eq!(consignment_eta(&landed, 7, true, 30, cutoff, |_| unreachable!()), Some(30));
        assert_eq!(consignment_eta(&landed, 7, false, 30, cutoff, |_| unreachable!()), None);
    }
}

struct Merchant {
    party: MarketFirm,
    place: String,
    station: String,
    goods: Vec<String>,
}

struct Terminal {
    import_credit_bp: i64,
    station: String,
    agent: Option<String>,
    market: BackgroundPool,
}

// Scoped to one merchant's opening bids. The timetable, published prices and
// receiving funds can change once the first route is actually booked.
struct OpeningDesk<'a> {
    sheet: Option<&'a [Option<crate::formal_bootstrap::market_quotes::MarketQuoteSnapshot>]>,
    sample: Option<(crate::transport::ModeSet, Option<Plan>)>,
    demand: &'a [[OnceLock<DemandTerms>; 2]],
}

// The public receiver's stock and incoming loads are common to this batch.
// A merchant's own goods and spending target are never shared with its peers.
#[derive(Clone, Copy)]
struct DemandTerms {
    horizon: f64, spot: f64, on_hand: f64, incoming: f64, soon: f64,
}

impl DemandTerms {
    fn remaining(self, ratio: f64, manual: &ManualStock, center: &str) -> (f64, f64) {
        let target = self.horizon * ratio - self.on_hand;
        let (held, timely) = manual.cover(center);
        let total = self.incoming + held;
        let near = self.soon + timely;
        (uncovered(target, self.spot * ratio - self.on_hand, total, near), target - total)
    }
}

// Uncontracted goods remain private stock. A shipment to one market
// cannot displace an order for a different market, and a parcel without
// an address uses the firm's aggregate headroom only once.
#[derive(Clone, Default)]
struct ManualStock {
    unassigned: i64,
    addressed: BTreeMap<String, (i64, i64)>, // total, arriving within the spot window
}

impl ManualStock {
    fn cover(&self, center: &str) -> (f64, f64) {
        let (all, soon) = self.addressed.get(center).copied().unwrap_or_default();
        (all as f64 / 1000., soon as f64 / 1000.)
    }
}

// One supplier quote per commodity during proposal collection. Recompute
// it before each actual booking, after earlier merchants have spent stock.
struct Supply {
    market: BackgroundPool,
    manual: ManualStock,
    target_ratio: f64,
    mass: FreightMass,
    days: f64,
    liquidity: f64,
    units: f64,
    price: i64,
    ticks: i64,
}

struct Order {
    merchant: OrgId,
    good: String,
    quantity: i64,
    terms: Consignment,
    ask: RetailQuote,
    plan: Plan,
    profit: i64,
    premium: i64,
    funding: Funding,
}

// None denotes a fixed route, Some(desk) a resizable spot quote.
type Offer = (Option<usize>, Order, String, Priority, i64);

// The charter weights commodities, not route IDs. A shop cannot multiply
// its share by registering the same good for several receiving markets.
fn merchant_grants(book: &AllocationBook, org: &str, cash: i64,
    quotes: &[(&str, i64, bool)]) -> Vec<i64> {
    if !quotes.iter().any(|q| q.2) {
        let claims = quotes.iter().map(|&(key,bill,_)| Claim::new(key,bill)).collect::<Vec<_>>();
        return book.split(org,cash,&claims);
    }
    let mut totals = BTreeMap::<&str, i64>::new();
    for &(item, bill, _) in quotes {
        let total = totals.entry(item).or_default();
        *total = total.saturating_add(bill);
    }
    let claims = totals.iter().map(|(&key,&bill)| Claim::new(key,bill)).collect::<Vec<_>>();
    let shares = book.split(org,cash,&claims);
    let mut room = totals.keys().copied().zip(shares).collect::<BTreeMap<_,_>>();
    let mut grants = vec![0; quotes.len()];
    let mut free = cash;
    let mut indivisible = Vec::new();
    for (i,&(key,bill,fixed)) in quotes.iter().enumerate() {
        let share = room.get_mut(key).unwrap();
        if fixed && bill > *share {
            indivisible.push(i);
            continue;
        }
        grants[i] = bill.min(*share);
        *share -= grants[i];
        free -= grants[i];
    }
    // Pool only unspent fractions. Never shrink a signed lot or borrow
    // a flexible quote's award. Break equal residues by service age.
    indivisible.sort_by(|&a,&b| {
        let (x,px,_) = quotes[a];
        let (y,py,_) = quotes[b];
        book.priority(org,x).cmp(&book.priority(org,y))
            .then_with(|| (i128::from(room[y])*i128::from(px)).cmp(&(i128::from(room[x])*i128::from(py))))
            .then_with(|| book.last_served(org,x).cmp(&book.last_served(org,y)))
    });
    for tier in [Priority::First, Priority::Normal, Priority::Secondary] {
        if free == 0 { break; }
        for &i in &indivisible {
            let (key,bill,_) = quotes[i];
            if book.priority(org,key) == tier && bill <= free && room[key] > 0 {
                grants[i] = bill;
                free -= bill;
                room.insert(key,0);
            }
        }
        if free == 0 { break; }
        let open = quotes.iter().enumerate().map(|(i,&(key,bill,fixed))| {
            let available = if fixed || book.priority(org,key) != tier {0} else {bill-grants[i]};
            Claim::new(key,bill).offered(available)
        }).collect::<Vec<_>>();
        for (g,extra) in grants.iter_mut().zip(book.split(org,free,&open)) {
            *g += extra;
            free -= extra;
        }
        // An unusable residue from a higher tier may now cover an exact
        // order whose original grant was zero. Skip closed channels.
        for &i in &indivisible {
            let (key,bill,_) = quotes[i];
            if grants[i] == 0 && bill <= free && book.priority(org,key) == tier && !book.stopped(org,key) {
                grants[i] = bill;
                free -= bill;
            }
        }
    }
    grants
}

impl Order {
    fn landed(&self) -> io::Result<i64> {
        self.ask.amount_centimes.checked_add(self.plan.fare_centimes())
            .and_then(|n| n.checked_add(self.premium)?.checked_add(self.terms.duty_total().ok()?))
            .ok_or_else(||invalid("货款、保费与运费超额。"))
    }

    fn earnings_cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Rank the actual affordable lot by expected net earnings per day of capital tied up.
        let duration = |o: &Self| i128::from((o.plan.arrival_minute() - o.plan.departure_minute())
            .max(crate::formal_clock::MINUTES_PER_DAY));
        (i128::from(self.profit) * duration(other)).cmp(&(i128::from(other.profit) * duration(self)))
            .then(self.profit.cmp(&other.profit))
    }

    fn better_destination(&self, other: &Self) -> bool {
        self.earnings_cmp(other).is_gt()
    }
}

fn largest_fitting<T>(mut low: i64, mut high: i64, mut quote: impl FnMut(i64) -> Option<T>) -> Option<T> {
    if low > high { return None; }
    if let Some(full) = quote(high) { return Some(full); }
    let mut best = None;
    while low < high {
        let mid = low + (high - low) / 2;
        if let Some(order) = quote(mid) {
            best = Some(order);
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    best
}

struct Funding {
    supplier: BackgroundPool,
    customer: BackgroundPool,
    capital: i64,
    restock: i64,
    posted: i64,
}

#[derive(Clone, Copy, Default)]
struct Room {
    posted: i64,
    restock: i64,
    opening: i64,
}

type Needs = BTreeMap<String, BTreeMap<String, i64>>;

/// Split the initial posted clearing balance between real centers, then
/// between their named business requests. A center's spent or unawarded
/// amount never backs a sibling during this auction.
fn clearing_grants(
    day: i64, cash: i64, requests: &Needs, center_cash: impl Fn(&str) -> i64,
) -> BTreeMap<String, i64> {
    use crate::formal_ledger::split_budget;
    let caps = requests.iter().map(|(center, rows)| {
        let need = rows.values().fold(0_i64, |sum, &n| sum.saturating_add(n));
        (center.clone(), center_cash(center).min(need))
    }).collect();
    split_budget(cash, &caps, day).into_iter()
        .flat_map(|(center, cash)| split_budget(cash, &requests[&center], day))
        .collect()
}

/// An observation is not a bid, an invoice or a claim to future output.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SettledTrade {
    lot: u64,
    day: i64,
    organization: String,
    origin: String,
    destination: String,
    good: String,
    quantity_milli: i64,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
enum SpotOrigin { AutonomousCash, AutonomousFinanced }

fn review_day(organization: &str, day: i64) -> bool {
    i64::from(crate::formal_population::ethos::regional_review_slot(organization)) % 7 == day.rem_euclid(7)
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Consignment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<SpotOrigin>,
    pub(super) ticks: i64,
    pub(super) bid: i64,
    // Keep the funding rule with the signed lot after cancellation or a later dispatch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) standing_route: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) standing_owner: Option<crate::org_core::StandingRouteOwner>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) fills: Vec<super::PartialSale>,
    /// The signed dispatch assessment. None is an older, unreserved lot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) duties: Option<Vec<(String, i64)>>,
    // Old contracts already followed their original bank terms. Only new
    // signed export consignments queue an offer upon physical sea departure.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    sea_discount_pending: bool,
}

impl FreightLot {
    // The purchase batch identifies the contract on restore, including zero-duty routes.
    // Older batches retain the destination-paid tariff and signed price ceiling.
    pub(super) fn spot_contract(&self, ledger: &Ledger) -> bool {
        let Some(terms) = &self.arbitrage else { return false };
        let reference = self.purchase_reference();
        // The first standing-route saves used the ordinary spot batch name.
        ledger.has_payment_batch(&format!("spot:{reference}")) ||
            terms.standing_route.is_some_and(|id| ledger.has_payment_batch(&format!("spot:standing:{id}:{reference}")))
    }

    pub(super) fn merchant_tax(&self, ledger: &Ledger) -> io::Result<i64> {
        if self.spot_contract(ledger) && ledger.has_settled_import_duty(&format!("freight-lot:{}", self.id)) {
            return self.arbitrage.as_ref().unwrap().duty_total();
        }
        Ok(0)
    }

    pub(super) fn arbitrage_hold(&self) -> Option<(String, i64)> {
        let order = self.arbitrage.as_ref()?;
        if self.quantity_milli==0 {return None;}
        if self.dispatches.len() != 1 || !order.fills.is_empty() { return None; }
        if order.duties.is_some() {
            matches!(self.state, FreightState::InTransit { .. } | FreightState::Delivered { .. })
                .then(|| (Ledger::destination_order_key(&format!("freight-lot:{}", self.id)), order.bid))
        } else {
            matches!(self.state, FreightState::InTransit { .. })
                .then(|| (format!("arbitrage:{}", self.id), order.bid))
        }
    }

    pub(super) fn auto_sale_pending(&self) -> bool {
        self.quantity_milli>0 && self.arbitrage.is_some()
            && self.dispatches.len() == 1
            && matches!(self.state, FreightState::Delivered { .. })
    }

    // Mirror add_arbitrage_inbound. After an interruption the original
    // bid is released. The remaining cargo still belongs to the merchant.
    fn held_outside_inbound_book(&self) -> bool {
        self.is_open_merchandise() && (self.arbitrage.is_none()
            || (!self.auto_sale_pending() && !matches!(self.state, FreightState::InTransit { .. })))
    }
}

impl Consignment {
    pub(super) fn duty_total(&self) -> io::Result<i64> {
        let Some(dues) = &self.duties else { return Ok(0) };
        if dues.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err(invalid("duplicate or unordered consignment customs beneficiaries"));
        }
        dues.iter().try_fold(0_i64, |sum, (government, amount)| {
            (!government.is_empty() && *amount > 0).then_some(())
                .and_then(|()| sum.checked_add(*amount).filter(|n| *n <= self.bid))
                .ok_or_else(|| invalid("invalid consignment duty assessment"))
        })
    }

    pub(super) fn invoice(&self, lot: &FreightLot, payer: &str, ledger: &Ledger, trains:&trains::Trains) -> io::Result<i128> {
        self.duty_total()?;
        let ticks = self.ticks;
        if !(1..=super::MAX_AMOUNT).contains(&self.bid)
            || ticks < PRICE_SCALE
            || (i128::from(ticks) + i128::from(PRICE_SCALE / 2)) / i128::from(PRICE_SCALE)
                != i128::from(lot.purchase_unit_price)
            || !(lot.spot_contract(ledger) || ledger.has_payment_batch(&lot.purchase_reference()))
            || lot
                .dispatches
                .first()
                .and_then(|leg| leg.carrier_account_id.as_deref())
                .map_or_else(|| !lot.spot_contract(ledger), |id| id == payer && !trains.owned(lot,payer))
        {
            return Err(invalid("自动采购的成交价、付款批次或承运人无效。"));
        }
        let scale = 1000 * i128::from(PRICE_SCALE);
        Ok((i128::from(lot.purchase_quantity()) * i128::from(ticks) + scale - 1) / scale)
    }
}

// The catalogue quotes daily spoilage in basis points. Prorate it over the
// actual schedule, including waits. This is an expected cost, not a second
// inventory write or a payment to an invented loss account.
fn expected_loss(good: &str, value: i64, plan: &Plan) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct Catalogue {
        commodities: Vec<Commodity>,
    }
    #[derive(serde::Deserialize)]
    struct Commodity {
        commodity_id: String,
        spoilage_bp_per_day: u32,
    }
    static RATES: std::sync::LazyLock<BTreeMap<String, u32>> = std::sync::LazyLock::new(|| {
        let catalogue: Catalogue =
            serde_json::from_slice(include_bytes!("../../../data/alpha/commodity_market_1900.json"))
                .expect("validated commodity catalogue");
        catalogue.commodities.into_iter().map(|row| (row.commodity_id, row.spoilage_bp_per_day)).collect()
    });
    let scale = i128::from(crate::formal_clock::MINUTES_PER_DAY) * 10_000;
    let minutes = i128::from(plan.arrival_minute() - plan.departure_minute());
    let fraction = (minutes * i128::from(*RATES.get(good)?)).min(scale);
    Some(((i128::from(value) * fraction + scale - 1) / scale) as i64)
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn bulk_carriers(&self) -> BTreeMap<String, String> {
        self.freight_carrier_rows().map(|(party, station, _, _)| (station.to_owned(), party.account)).collect()
    }

    fn freight_merchants(&self) -> Vec<Merchant> {
        self.freight_carrier_rows().map(|(party, station, place, goods)| Merchant {
            party, station: station.to_owned(), place: place.to_owned(), goods: goods.to_vec(),
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn consignment_party(&self, org: &Organization) -> Option<MarketFirm> {
        if !org.is_merchant() { return None; }
        self.merchant_operator(org)?;
        let party = self.market_firm(&self.market_org_id(&org.id).ok()?).ok()?;
        self.ledger.is_carrier_account(&party.account).then_some(party)
    }

    fn freight_carrier_rows(&self) -> impl Iterator<Item = (MarketFirm, &str, &str, &[String])> {
        self.organizations()
            .filter_map(|org| {
                let party = self.consignment_party(org)?;
                if !self.transport.has_cargo_service(&org.place)
                {
                    return None;
                }
                let station = self.transport.network().routing_node(&org.place)?;
                Some((party, station, org.place.as_str(), org.goods.as_slice()))
            })
    }

    // A speculative sale may spend posted cash, never convert a wholesale
    // reserve into newly issued money or draw on receipts owed to producers.
    pub(super) fn spot_cash(&self, unit: &str) -> i64 {
        let market = &self.macro_economy.markets()[unit];
        (self.macro_economy.trade_budget(unit, &self.ledger) - market.convertible()).max(0)
    }

    // Producer receipts cleared by begin_settlement are already in the
    // ledger. The local till is the corresponding spending limit, not a
    // second source of cash. Never spend unpaid receipts or convert gold.
    pub(super) fn producer_float(&self, center: &str) -> i64 {
        // The first day's wholesale trades clear at the next day boundary.
        if self.clock.current_day() < 2 {
            return 0;
        }
        let local = &self.macro_economy.local[center];
        let clearing = self.ledger.default_account(CLEARING).map_or(0, |a| a.available);
        clearing.min(local.producer_cash.floor() as i64)
    }

    // Only new merchant contracts float with the current rate for the same
    // origin, terminal and load. No available service means no new charge.
    pub(super) fn freight_supplement(&mut self, id: u64, policy: &TradePolicy) -> i64 {
        let lot = &self.freight.lots[&id];
        if lot.dispatches.len() != 1 || !lot.fills().is_empty() || !lot.spot_contract(&self.ledger) { return 0; }
        let dispatch = &lot.dispatches[0];
        if self.freight.trains.kind(dispatch.reservation_id)=="transport_refund"{return 0;}
        let Some(slots) = dispatch.mass_slots else { return 0 };
        let Some(modes) = policy.modes_for_good(&dispatch.from, &dispatch.to, None, &lot.good) else { return 0 };
        self.transport.quote_service_from_origin(&lot.origin, &dispatch.to, &lot.origin,
            modes, slots, self.clock.snapshot().total_minutes, Traffic::PlayerFreight)
            .map_or(0, |plan| (plan.fare_centimes() - dispatch.fare_centimes).max(0))
    }

    pub(super) fn try_arbitrage_sale(&mut self, id: u64, policy: &TradePolicy) -> io::Result<()> {
        self.retire_expired_quayside(id)?;
        let lot = &self.freight.lots[&id];
        let Ok((price, amount, quantity)) = self.lot_sale_quote(lot, policy) else { return Ok(()) };
        if lot.arbitrage.as_ref().is_some_and(|order| order.duties.is_some()) {
            let extra = self.freight_supplement(id, policy);
            let seller = self.ledger.default_account(&self.freight.lots[&id].owner)
                .ok_or_else(|| invalid("missing merchant for resale"))?;
            if seller.available + amount < extra { return Ok(()); }
            return self.settle_lot_sale(id, price, amount, quantity, extra).map(|_| ());
        }
        let unit = self.market_unit_at(lot.delivery()?).expect("quoted market");
        let cash = self.spot_cash(unit);
        let floor = lot.arbitrage.as_ref().map_or(amount, |order| order.bid);
        if cash >= amount.min(floor) {
            self.settle_lot_sale(id, price, amount.min(cash), quantity, 0)?;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn add_arbitrage_inbound(&self, incoming: &mut BTreeMap<(String, String), f64>,
        cutoff: i64, raj_outside: &mut BTreeMap<String, f64>) {
        for &id in self.freight.moving.values().chain(&self.freight.awaiting_bid) {
            let lot = &self.freight.lots[&id];
            if lot.arbitrage.is_none() {
                continue;
            }
            let dispatch = lot.dispatches.last().expect("consigned lot");
            // A live interception reverses the leg before the merchant's
            // dispatch changes. Omit it from both cover and its late subset.
            let Some(eta) = consignment_eta(&lot.state, dispatch.reservation_id, lot.auto_sale_pending(),
                self.clock.snapshot().total_minutes, cutoff, |ticket| self.transport.inbound_eta(ticket))
                else { continue };
            let to = &dispatch.to;
            if let Some(unit) = self.market_unit_at(to) {
                let center = self.stock_center(unit, to);
                let units = (lot.quantity_milli as f64 / 1000.).min(lot.purchase_quantity() as f64 / 1000.
                    * self.named_cargo_yield(lot, eta));
                // An unsold lot already at the receiving quay has no live
                // reservation. It still offsets a new purchase at that quay.
                if lot.good == "kerosene" && !self.freight.awaiting_bid.contains(&id)
                    && self.raj_outside_cover(unit, &lot.good, eta, Some(dispatch.reservation_id)) {
                    *raj_outside.entry(center.clone()).or_default() += units;
                }
                *incoming.entry((center, lot.good.clone())).or_default() += units;
            }
        }
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn settle_trade_arbitrage(&mut self) -> io::Result<()> {
        self.settle_arbitrage_with(self.inbound_book())
    }

    // A diverted standing order has lost its buyer's escrow. Only a signed
    // autonomous instruction, still managed by the same shop, may forward
    // that cargo. Never infer authority from a player leaving the office.
    fn autonomous_standing_cargo(&self, lot: &FreightLot) -> bool {
        let Some(terms) = &lot.arbitrage else { return false };
        let Some(owner) = &terms.standing_owner else { return false };
        let Some(route) = terms.standing_route.and_then(|n| self.freight.standing.get(&n)) else { return false };
        if terms.origin.is_none() || route.merchant_misses.is_none() || route.manually_paused
            || &route.owner != owner || route.latest_lot != Some(lot.id)
            || self.work_opening.organization(lot.owner()) != Some(owner.as_str())
            || self.player_directs(owner.as_str()) || self.org_can_manage_standing_route(owner.as_str(), &self.player)
        { return false; }
        self.organization(owner.as_str()).is_some_and(|org|
            org.firm.as_deref() == Some(lot.owner()) && self.merchant_operator(org).is_some_and(|p|
                p != self.player && (p == org.id || self.org_can_manage_standing_route(&org.id, p))))
    }

    fn resume_standing_cargo(&mut self, id: u64, policy: &TradePolicy) -> io::Result<bool> {
        let lot = &self.freight.lots[&id];
        let FreightState::Interrupted { place } = &lot.state else { return Ok(false) };
        let first = &lot.dispatches[0];
        let place = place.clone();
        let to = first.to.clone();
        let room = lot.freight_room();
        if room == 0 || !lot.fills().is_empty() || lot.dispatches.iter().any(|leg| leg.to != to) {
            return Ok(false);
        }
        let units = self.macro_economy.freight_mass(&lot.good)?.slots_milli(lot.quantity_milli)?;
        let Ok(plan) = self.quote_remaining_freight(id, &place, &to, policy, units) else { return Ok(false) };
        let lot = &self.freight.lots[&id];
        let fare = plan.fare_centimes();
        if fare <= 0 || fare > room || self.ledger.default_account(lot.owner()).is_none_or(|a| a.available < fare)
            || self.named_cargo_yield(lot, plan.arrival_minute()) == 0.
            || plan.bunker_stops().any(|(port, call)| !super::marine_propulsion::pooled_quay_open(
                &self.transport, &self.administrative_opening, &self.administrative_state, port, call))
        { return Ok(false); }
        match self.dispatch_authorized_lot(id, plan, &place, units) {
            Ok(_) => Ok(true),
            Err(e) if matches!(e.kind(), io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData) => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn settle_diverted_cargo(&mut self, policy: &TradePolicy) -> io::Result<bool> {
        let stranded = self.freight.lots.iter().filter_map(|(&id, lot)| {
            if lot.quantity_milli <= 0 || !(matches!(lot.state, FreightState::Interrupted { .. })
                || lot.dispatches.len() > 1 && matches!(lot.state, FreightState::Delivered { .. })) { return None; }
            if lot.arbitrage.as_ref()?.standing_route.is_some() {
                return (self.autonomous_standing_cargo(lot)
                    && lot.dispatches.iter().all(|leg| leg.to == lot.dispatches[0].to)).then_some((id, true));
            }
            let org = self.organization(self.work_opening.organization(lot.owner())?)?;
            ((lot.dispatches.len() == 1 || self.freight.bills.forwarded(id,lot))
                && (!self.player_directs(&org.id) || self.signed_through_cargo(id))
                && self.merchant_operator(org).is_some()).then_some((id, false))
        }).collect::<Vec<_>>();
        let mut resumed = false;
        for (id, standing) in stranded {
            self.retire_expired_quayside(id)?;
            if self.freight.lots[&id].quantity_milli == 0 { continue; }
            let continued=if standing {self.resume_standing_cargo(id,policy)?} else {self.resume_through_cargo(id,policy)?};
            if continued {
                resumed = true;
                continue;
            }
            // Local resale uses the real stop, current duties and cash. No
            // second advance, destination voucher or arrival fare supplement.
            let lot = &self.freight.lots[&id];
            if !standing && self.work_opening.organization(lot.owner()).is_some_and(|o|self.player_directs(o)) {continue;}
            if let Ok((price, amount, quantity)) = self.lot_sale_quote(lot, policy) {
                if (standing || self.freight.bills.forwarded(id,lot)) && self.market_unit_at(lot.sale_place()?).is_none_or(|unit| self.spot_cash(unit) < amount) {
                    continue;
                }
                self.settle_lot_sale(id, price, amount, quantity, 0)?;
            }
        }
        Ok(resumed)
    }

    pub(in crate::formal_bootstrap) fn settle_arbitrage_with(&mut self,
        mut book: crate::formal_bootstrap::bulk_trade::InboundBook) -> io::Result<()> {
        let mut start = std::time::Instant::now();
        let minute = self.clock.snapshot().total_minutes - 15;
        let policy = self.bilateral_trade_rules();
        self.appoint_merchant_managers()?;
        let before_retry = self.macro_economy.stock_revision();
        for id in self.freight.awaiting_bid.clone() {
            self.try_arbitrage_sale(id, &policy)?;
        }
        let resumed = self.settle_diverted_cargo(&policy)?;
        let merchants = self.freight_merchants();
        self.org_registry.allocation.review_pending_trade(self.clock.current_day());
        if merchants.is_empty() { return Ok(()); }
        // A receiving market need not be one of the opening merchant cities.
        // Use registered freight stations only. The line retains its posted fare
        // when the destination has no independent commission agent.
        let mut stations = BTreeMap::new();
        for (center, local) in &self.macro_economy.local {
            let network = self.transport.network();
            let Some(place) = center.strip_prefix("market:center:").or_else(|| network.area_node(&local.unit)) else { continue };
            let Some(to) = network.routing_node(place) else { continue };
            if self.transport.freight_station(to).is_some() && self.market_unit_at(to) == Some(local.unit.as_str())
                && self.stock_center(&local.unit, to) == *center {
                stations.insert(to.to_owned(), None);
            }
        }
        for m in &merchants {
            stations.insert(m.station.clone(), Some(m.party.account.clone()));
        }
        let credit = self.import_credit_bp();
        let terminals = stations.into_iter().filter_map(|(station, agent)| {
            let unit = self.market_unit_at(&station)?;
            let import_credit_bp = credit.get(unit).copied().unwrap_or(0);
            let market = BackgroundPool { unit: unit.into(), stock: self.stock_center(unit, &station) };
            Some(Terminal { station, agent, import_credit_bp, market })
        }).collect::<Vec<_>>();
        if resumed || self.macro_economy.stock_revision() != before_retry {
            // Refresh physical arrivals only. The session's warehouse orders
            // have already been quoted against the opening budget.
            let refreshed = self.inbound_book();
            book.all = refreshed.all;
            book.soon = refreshed.soon;
        }
        // Protect the cash and slots of due fixed instructions in the spot
        // auction too. Player renewals still settle after the spot auction.
        let mut shared = Some(book);
        self.review_repeat_trade(self.clock.current_day(), &mut shared);
        let mut scheduled=self.standing_offers(&mut shared,true);
        let mut route_grants=BTreeMap::new();
        let book = shared.as_ref().expect("provided inbound book");
        let incoming = &book.all;
        let soon = &book.soon;
        // Plan all bids against one opening snapshot per shop.
        // No receipt that these orders generate is visible to the allocator.
        let metro = terminals.iter().map(|t| {
            let d = self.administrative_opening.station_district(self.transport.network(), &t.station)?;
            let govt = self.district_government_scaffold(d)?;
            (self.fiscal_district_owner(d) == Some(govt.organization.as_str())
                && self.diplomatic_actor(&govt.organization)).then(|| govt.organization.clone())
        }).collect::<Vec<_>>();
        let mut proposed = Vec::new();
        let mut active = BTreeMap::<String,usize>::new();
        let mut stocks = BTreeMap::<String, BTreeMap<String, ManualStock>>::new();
        for lot in self.allocation_lots().filter(|l|l.is_open_merchandise() || self.unpaid_cargo_bill(l.id)) {
            *active.entry(lot.owner().to_owned()).or_default() += 1;
            if lot.held_outside_inbound_book() {
                let stock = stocks.entry(lot.owner().into()).or_default().entry(lot.good.clone()).or_default();
                self.include_manual_lot(stock, lot);
            }
        }
        let held = |owner: &Merchant, good: &str| stocks.get(&owner.party.firm).and_then(|s|s.get(good));
        // Opening bids and their resizes only observe funds. One lazy pair
        // per terminal, discarded before the first standing route can settle.
        let opening_funds = vec![OnceLock::new(); terminals.len()];
        // At world opening demand is the shop's own dated telegram. Only
        // settled daily orders can share receiver terms across merchants.
        let width = if self.macro_economy.last_settlement_hour() > 0 {
            self.macro_economy.trade_catalogue().len()
        } else { 0 };
        let demand = vec![[OnceLock::new(), OnceLock::new()]; terminals.len() * width];
        let mut shops = merchants.iter().enumerate().filter_map(|(shop, owner)| {
            let mut cash = self.ledger.default_account(&owner.party.firm).unwrap().available;
            if self.work_opening.unfunded_regional_shop(&owner.party.firm, &self.ledger) {
                let unit = self.market_unit_at(&owner.place)?;
                cash = self.producer_float(&self.stock_center(unit, &owner.place));
            }
            if cash <= 1 { return None; }
            let org = owner.party.org.as_str();
            let slots = self.allocation_room_for(org,Some(active.get(&owner.party.firm).copied().unwrap_or(0)));
            Some((shop, cash, slots, scheduled.remove(org).unwrap_or_default()))
        }).collect::<Vec<_>>();
        self.transport.prepare_merchant_trees(&shops.iter().map(|s| merchants[s.0].place.clone()).collect::<Vec<_>>());
        crate::runtime_perf::stage(minute, "spot.prepare", start.elapsed());
        start = std::time::Instant::now();
        // No plans below reserve a seat, spend cash or update a mandate. Indexed
        // collection keeps the shop order, including the first error and ties.
        let mut quoted = Vec::with_capacity(shops.len());
        for chunk in shops.chunks_mut(64) {
            crate::formal_bootstrap::step::checkpoint()?;
            let batch: Vec<_> = chunk.par_iter_mut().map(|(shop, cash, slots, scheduled)| {
                let (shop, cash, slots) = (*shop, *cash, *slots);
                let owner = &merchants[shop];
                let org = owner.party.org.as_str();
                let mut bunkers = BunkerRoutes::default();
                let mut desks = None;
                let mut lines = Vec::new();
                let mut supplies = BTreeMap::new();
                let principal = self.administrative_opening.station_district(self.transport.network(), &owner.place)
                    .and_then(|d| self.imperial_district(d))
                    .filter(|(subject,parent)| self.fiscal_affiliation(subject,parent).is_some_and(|a| a.control.get()>0))
                    .map(|(_, p)| p.organization.clone());
                for good in &owner.goods {
                    if slots == 0 && !self.org_registry.allocation.pending(org,&format!("trade:{good}")) { continue; }
                    let mut reserved = Vec::new();
                    if let Some(orders) = scheduled.remove(good) {
                        let key=format!("trade:{good}");
                        let priority=self.org_registry.allocation.priority(org,&key);
                        let mut weekly = false;
                        for order in orders {
                            let bill=order.landed()?;
                            weekly |= order.terms.standing_route.is_some_and(|id| self.freight.standing[&id].merchant_misses.is_some());
                            reserved.push(order.funding.customer.stock.clone());
                            lines.push((None,order,key.clone(),priority,bill));
                        }
                        // A weekly route is this merchant's autonomous choice.
                        // A player's fixed route still allows a different market.
                        if weekly { continue; }
                    }
                    let Some(supply) = self.merchant_supply(owner, good, held(owner,good), incoming, soon) else { continue };
                    let Some(index) = self.macro_economy.trade_index(good) else { continue };
                    let desks = desks.get_or_insert_with(|| terminals.iter().enumerate().map(|(i, terminal)| OpeningDesk {
                        sheet: self.delivered_sheet(&supply.market.stock, &terminal.market.stock),
                        sample: None,
                        demand: &demand[i * width..(i + 1) * width],
                    }).collect::<Vec<_>>());
                    // Preferences rank already feasible paid offers. They never create a bid,
                    // export consumed household staples, or send an unprofitable cargo.
                    let colonial_material = principal.is_some() && self.macro_economy.commodity_info(good)
                        .is_some_and(|(_, class, _)| matches!(class, "industrial_raw"|"mineral_raw"|"energy_raw"|"agricultural_raw"))
                        && self.macro_economy.local.get(&supply.market.stock).and_then(|n| n.goods.get(good))
                           .is_some_and(|stock| stock.produced > 0.);
                    let mut selected_priority = false;
                    let mut destination: Option<(usize, Order)> = None;
                    for (desk, carrier) in terminals.iter().enumerate() {
                        if owner.station == carrier.station || carrier.agent.as_ref() == Some(&owner.party.account) { continue; }
                        if reserved.contains(&carrier.market.stock) { continue; }
                        if let Some(order) = self.arbitrage_offer_with_room(owner, carrier, good, &supply, cash, &policy,
                            incoming, soon, None, &opening_funds[desk], &mut bunkers, Some((index, &mut desks[desk]))) {
                            let priority = colonial_material && metro[desk].as_ref() == principal.as_ref()
                                && self.macro_economy.domestic_supply_shortfall(&carrier.market.stock, good) > 0.;
                            if destination.as_ref().is_none_or(|(_, b)| priority > selected_priority
                                || priority == selected_priority && order.better_destination(b)) {
                                selected_priority = priority;
                                destination = Some((desk, order));
                            }
                        }
                    }
                    if let Some((desk,order)) = destination {
                        let key = format!("trade:{good}");
                        let priority = self.org_registry.allocation.priority(org,&key);
                        let bill = order.landed()?;
                        supplies.insert(good.as_str(),supply);
                        lines.push((Some(desk),order,key,priority,bill));
                    }
                }
                Ok::<_, io::Error>((shop, cash, slots, lines, supplies))
            }).collect();
            quoted.extend(batch);
        }
        crate::runtime_perf::stage(minute, "spot.opening_quotes", start.elapsed());
        drop(demand);
        start = std::time::Instant::now();
        for result in quoted {
            let (shop, cash, slots, mut lines, supplies) = result?;
            let owner = &merchants[shop];
            let org = owner.party.org.as_str();
            let mut bunkers = BunkerRoutes::default();
            let mut grants = self.allocate_merchant_offers(org,slots,cash,&mut lines);
            // A reduced spot bid may no longer cover a single profitable
            // unit plus the fare. Remove one infeasible bid at a time, in
            // reverse rank, so two small grants can still fund one order.
            // Keep the selected destination and the original supply quote.
            let mut resized: Vec<Option<(i64,Order)>> = (0..lines.len()).map(|_| None).collect();
            loop {
                let mut rejected = None;
                for (i,(desk,order,_,_,bill)) in lines.iter().enumerate().rev() {
                    let Some(desk) = *desk else { continue };
                    let grant = grants[i];
                    if grant == 0 || grant >= *bill || resized[i].as_ref().is_some_and(|q|q.0==grant) {continue;}
                    let reduced = if grant <= 1 { None } else {
                        self.arbitrage_offer_with_room(owner,&terminals[desk],&order.good,
                            &supplies[order.good.as_str()],grant,&policy,incoming,soon,None,&opening_funds[desk],&mut bunkers,None)
                    };
                    if let Some(smaller) = reduced {
                        if smaller.landed()? <= grant {
                            resized[i] = Some((grant,smaller));
                            continue;
                        }
                    }
                    rejected = Some(i);
                    break;
                }
                let Some(i) = rejected else { break };
                let (_,_,key,_,bill) = lines.remove(i);
                resized.remove(i);
                self.org_registry.allocation.observe_routes(org,&key,self.clock.current_day(),bill);
                let quotes = lines.iter().map(|(desk,_,key,_,bill)|
                    (key.as_str(),*bill,desk.is_none())).collect::<Vec<_>>();
                grants = merchant_grants(&self.org_registry.allocation,org,cash,&quotes);
            }
            self.freight.trains.fund(&self.org_registry.allocation,org,cash,&lines,&grants,true,&self.freight.standing);
            for (((desk, mut order, key, _, bill), grant),reduced) in lines.into_iter().zip(grants).zip(resized) {
                let Some(desk)=desk else {
                    if let Some(route)=order.terms.standing_route {
                        if self.freight.standing[&route].merchant_misses.is_some() {
                            self.org_registry.allocation.observe_routes(org,&key,self.clock.current_day(),bill);
                            route_grants.insert(route,grant);
                        }
                    }
                    continue;
                };
                self.org_registry.allocation.observe_routes(org,&key,self.clock.current_day(),bill);
                if grant <= 1 { continue; }
                if grant < bill {
                    order = reduced.expect("affordable resized bid").1;
                }
                proposed.push((shop, desk, order));
            }
        }
        // Both kinds of offer have received their share of the same opening
        // balance. Requote weekly lots first, then tighten spot bids against
        // their actual stock withdrawals, transport slots and destination holds.
        drop(opening_funds);
        crate::runtime_perf::stage(minute, "spot.grants", start.elapsed());
        start = std::time::Instant::now();
        self.execute_route_group(true,&route_grants,&mut shared)?;
        let book = shared.as_mut().expect("shared receiving book");
        let incoming = &mut book.all;
        let soon = &mut book.soon;
        let day = self.clock.current_day();
        let mut wallets = Needs::new();
        let mut clearing = Needs::new();
        let key = |shop: usize, order: &Order| {
            format!("{}:{}:{}", order.funding.customer.stock, order.good, merchants[shop].party.firm)
        };
        for (shop, _, order) in &proposed {
            let name = key(*shop, order);
            let bill = order.terms.bid;
            wallets.entry(order.funding.customer.unit.clone()).or_default().insert(name.clone(), bill);
            if order.funding.capital > 0 {
                clearing.entry(order.funding.supplier.stock.clone()).or_default()
                    .insert(format!("opening:{name}"), order.funding.capital);
            }
        }
        let posted = wallets.iter().flat_map(|(unit, requests)| {
            crate::formal_ledger::split_budget(self.spot_cash(unit), requests, day)
        }).collect::<BTreeMap<_, _>>();
        for (shop, _, order) in &proposed {
            let target = &order.funding.customer;
            let name = key(*shop, order);
            let bill = order.terms.bid;
            let restock = bill - posted.get(&name).copied().unwrap_or(0);
            if restock > 0 && self.macro_economy.spot_cash_shortfall(&target.unit, &self.ledger) == 0 {
                clearing.entry(target.stock.clone()).or_default().insert(format!("restock:{name}"), restock);
            }
        }
        let funds = self.ledger.default_account(CLEARING).map_or(0, |account| account.available);
        let cleared = clearing_grants(day, funds, &clearing, |center| self.producer_float(center));
        #[cfg(test)]
        let mut dispatched = std::collections::BTreeSet::new();
        for (shop, desk, proposed) in proposed {
            let name = key(shop, &proposed);
            let room = Room {
                posted: posted.get(&name).copied().unwrap_or(0),
                opening: cleared.get(&format!("opening:{name}")).copied().unwrap_or(0),
                restock: cleared.get(&format!("restock:{name}")).copied().unwrap_or(0),
            };
            let owner = &merchants[shop];
            let account = self.ledger.default_account(&owner.party.firm).expect("merchant account");
            let cash = if proposed.funding.capital > 0 { room.opening.min(self.producer_float(&proposed.funding.supplier.stock)) }
                else { account.available.min(proposed.landed()?) };
            if cash <= 1 || room.posted + room.restock == 0 { continue; }
            // Stock, deadlines, reservations and protected cash can only
            // tighten this grant; never replace it with a sibling's share.
            let Some(supply) = self.merchant_supply(owner,&proposed.good,held(owner,&proposed.good),incoming,soon) else { continue };
            let Some(order) = self.arbitrage_offer_with_room(owner, &terminals[desk], &proposed.good, &supply, cash,
                &policy, incoming, soon, Some(room), &OnceLock::new(), &mut BunkerRoutes::default(), None) else { continue };
            let center = order.funding.customer.stock.clone();
            let arrives_soon = order.plan.arrival_minute() <= self.spot_cutoff();
            let name = order.good.clone();
            let quantity = order.quantity as f64 / 1000.;
            let paid = order.landed()?;
            if self.book_arbitrage(owner, order)? {
                self.org_registry.allocation.paid_route(owner.party.org.as_str(),&format!("trade:{name}"),day,paid);
                #[cfg(test)]
                dispatched.insert(name.clone());
                if arrives_soon { *soon.entry((center.clone(), name.clone())).or_default() += quantity; }
                *incoming.entry((center, name)).or_default() += quantity;
            }
        }
        crate::runtime_perf::stage(minute, "spot.booking", start.elapsed());
        // Closed lots can leave the live book before the observation date.
        #[cfg(test)]
        if !dispatched.is_empty() && std::env::var_os("WWO_YEAR_DIR").is_some() {
            eprintln!("P495B dispatch day={day} goods={dispatched:?}");
        }
        Ok(())
    }

    #[cfg(test)]
    fn arbitrage_offer(
        &mut self, owner: &Merchant, carrier: &Merchant, good: &str, cash: i64,
        policy: &TradePolicy, incoming: &BTreeMap<(String, String), f64>, soon: &BTreeMap<(String, String), f64>,
    ) -> Option<Order> {
        let unit = self.market_unit_at(&carrier.station)?;
        let market = BackgroundPool { unit: unit.into(), stock: self.stock_center(unit, &carrier.station) };
        let terminal = Terminal { import_credit_bp: 0, station: carrier.station.clone(), agent: Some(carrier.party.account.clone()), market };
        let stock = self.manual_stock(&owner.party.firm,good);
        let supply = self.merchant_supply(owner, good, Some(&stock), incoming, soon)?;
        self.arbitrage_offer_with_room(owner, &terminal, good, &supply, cash, policy, incoming, soon, None, &OnceLock::new(),
            &mut BunkerRoutes::default(), None)
    }

    fn merchant_supply(&self, owner: &Merchant, good: &str, manual: Option<&ManualStock>,
        incoming:&BTreeMap<(String,String),f64>, soon:&BTreeMap<(String,String),f64>) -> Option<Supply> {
        let org = owner.party.org.as_str();
        let key = format!("trade:{good}");
        if self.org_registry.allocation.stopped(org,&key) { return None; }
        let target_ratio = f64::from(self.org_registry.allocation.target(org,&key).percent()) / 100.;
        let (mass, days, liquidity) = self.macro_economy.freight_terms(good)?;
        let source = self.market_unit_at(&owner.place)?.to_owned();
        let from_stock = self.stock_center(&source, &owner.place);
        if self.macro_economy.local.get(&from_stock)?.goods.get(good)?.inventory <= 0. { return None; }
        let buy = self.local_market_quote(&source, &from_stock, good).ok()?;
        let (price, ticks, supply) = self.consignment_supply(
            &from_stock, good, &buy, days, liquidity,
        ).ok()?;
        let manual = manual.cloned().unwrap_or_default();
        let supply = if manual.unassigned>0 {
            let room = self.remaining_consignment_milli(&source,&from_stock,good,days,target_ratio,&manual,incoming,soon,
                (supply*1000.).ceil() as i64);
            if room <= 0 {return None;}
            supply.min(room as f64/1000.)
        } else {supply};
        Some(Supply { market: BackgroundPool { unit: source, stock: from_stock }, manual,
            target_ratio, mass, days, liquidity, units: supply, price, ticks })
    }

    fn include_manual_lot(&self, stock: &mut ManualStock, lot: &FreightLot) {
        let addressed = match &lot.state {
            FreightState::InTransit { reservation_id, destination } => self.transport.inbound_eta(*reservation_id)
                .map(|eta| (destination, eta <= self.spot_cutoff())),
            FreightState::Delivered { destination } => Some((destination, true)),
            _ => None,
        };
        if let Some((center, soon)) = addressed.and_then(|(place,soon)|Some((self.market_center_at(place)?,soon))) {
            let entry = stock.addressed.entry(center).or_default();
            entry.0 = entry.0.saturating_add(lot.quantity_milli);
            if soon {entry.1 = entry.1.saturating_add(lot.quantity_milli);}
        } else {
            stock.unassigned = stock.unassigned.saturating_add(lot.quantity_milli);
        }
    }

    fn manual_stock(&self, firm:&str, good:&str) -> ManualStock {
        let mut stock = ManualStock::default();
        for lot in self.allocation_lots().filter(|l|l.owner()==firm && l.good==good && l.held_outside_inbound_book()) {
            self.include_manual_lot(&mut stock, lot);
        }
        stock
    }

    // Both merchant auctions and fixed-size standing instructions consume
    // the same buyer's paid orders. Only timely arrivals cover urgent demand.
    pub(in crate::formal_bootstrap) fn has_consignment_demand(&self, org:&str,good:&str) -> bool {
        self.organization(org).and_then(|shop| self.consignment_party(shop)).is_some()
            && self.covered_by_known_demand(org,good,1)
    }

    pub(in crate::formal_bootstrap) fn covered_by_known_demand(&self,org:&str,good:&str,quantity:i64)->bool {
        let Some(shop) = self.organization(org).filter(|shop|shop.is_merchant()) else { return false };
        let Some(source) = self.market_unit_at(&shop.place) else { return false };
        let Some((_,days,liquidity)) = self.macro_economy.freight_terms(good) else { return false };
        let Some(firm)=shop.firm.as_deref() else {return false;};
        let origin = self.stock_center(source,&shop.place);
        let ratio = f64::from(self.org_registry.allocation.target(org,&format!("trade:{good}")).percent())/100.;
        // Before the first close there need not be a delivered telegram.
        // A shop can stock for transshipment up to its home catchment's
        // measured household turnover over the catalogue stock interval,
        // limited by trade liquidity. This is a ceiling, not a second bid.
        if self.macro_economy.last_settlement_hour()==0 {
            if let Ok(local)=self.local_market_quote(source,&origin,good) {
                let stock = self.allocation_lots().filter(|l|l.owner()==firm && l.good==good && l.is_open_merchandise())
                    .fold(0_i64,|total,l|total.saturating_add(l.quantity_milli));
                let cap=((local.demand_units_per_day*days).min(liquidity)*ratio*1000.).floor() as i64;
                if quantity<=cap.saturating_sub(stock) {return true;}
            }
        }
        let manual=self.manual_stock(firm,good);
        let incoming = self.inbound_book();
        quantity<=self.remaining_consignment_milli(source,&origin,good,days,ratio,&manual,&incoming.all,&incoming.soon,quantity)
    }

    fn remaining_consignment_milli(&self,source:&str,origin:&str,good:&str,days:f64,ratio:f64,manual:&ManualStock,
        incoming:&BTreeMap<(String,String),f64>,soon:&BTreeMap<(String,String),f64>,ceiling:i64)->i64 {
        let credit = self.import_credit_bp();
        let mut total=0_i64;
        for (center,node) in &self.macro_economy.local {
            if center == origin || !node.goods.contains_key(good) {continue;}
            let Some(sale) = self.market_quote_snapshot(origin,center,good) else {continue;};
            let customer = BackgroundPool { stock:center.clone(), unit:node.unit.clone() };
            let (near,regular) = self.consignment_demand(source,&customer,credit.get(&node.unit).copied().unwrap_or(0),
                good,days,sale.demand,ratio,manual,incoming,soon);
            total=total.saturating_add((near.max(regular).max(0.)*1000.).floor() as i64);
            if total.saturating_sub(manual.unassigned) >= ceiling {return ceiling;}
        }
        total.saturating_sub(manual.unassigned).max(0)
    }

    fn consignment_demand(
        &self, source: &str, customer: &BackgroundPool, import_credit_bp: i64,
        good: &str, days: f64, opening_daily: f64, target_ratio: f64, manual:&ManualStock,
        incoming: &BTreeMap<(String, String), f64>, soon: &BTreeMap<(String, String), f64>,
    ) -> (f64, f64) {
        self.consignment_terms(source, customer, import_credit_bp, good, days, opening_daily, incoming, soon)
            .remaining(target_ratio, manual, &customer.stock)
    }

    fn consignment_terms(
        &self, source: &str, customer: &BackgroundPool, import_credit_bp: i64,
        good: &str, days: f64, opening_daily: f64,
        incoming: &BTreeMap<(String, String), f64>, soon: &BTreeMap<(String, String), f64>,
    ) -> DemandTerms {
        let local = &self.macro_economy.local[&customer.stock];
        let daily = if self.macro_economy.last_settlement_hour() == 0 { opening_daily }
            else { local.funded_daily_orders(good) };
        let on_hand = if good == "kerosene" && self.economic_opening.industry_lamp_orders() {
            local.bulk_inventory(good)
        } else { local.goods[good].inventory };
        let financing = if source == customer.unit { 1. } else { 1. + import_credit_bp as f64 / 10_000. };
        let lamps = self.raj_lamps(local, good);
        let horizon = lamps.as_ref().map_or(days * financing * daily, |oil| oil.purchase(days * financing));
        let spot = lamps.as_ref().map_or(crate::formal_macro::SPOT_DAYS * daily,
            |oil| oil.purchase(crate::formal_macro::SPOT_DAYS));
        let key = (customer.stock.clone(), good.into());
        DemandTerms {
            horizon: horizon.max(local.reserve_bid(good, daily)), spot, on_hand,
            incoming: incoming.get(&key).copied().unwrap_or_default(),
            soon: soon.get(&key).copied().unwrap_or_default(),
        }
    }

    fn arbitrage_offer_with_room(
        &self,
        owner: &Merchant,
        carrier: &Terminal,
        good: &str,
        supply: &Supply,
        cash: i64,
        policy: &TradePolicy,
        incoming: &BTreeMap<(String, String), f64>,
        soon: &BTreeMap<(String, String), f64>,
        room: Option<Room>,
        destination_funds: &OnceLock<(i64, i64)>,
        bunkers: &mut BunkerRoutes,
        opening: Option<(usize, &mut OpeningDesk<'_>)>,
    ) -> Option<Order> {
        let to = &carrier.station;
        let BackgroundPool { unit: source, stock: from_stock } = &supply.market;
        let BackgroundPool { unit: target, stock: to_stock } = &carrier.market;
        if from_stock == to_stock { return None; }
        let Supply { days, ticks, .. } = *supply;
        // Only the publication already delivered to this shop may inform its bid.
        let sale = match &opening {
            Some((i, desk)) => desk.sheet?[*i].as_ref()?,
            None => self.market_quote_snapshot(from_stock, to_stock, good)?,
        };
        let bid_ticks = sale.unit_centimes.checked_mul(PRICE_SCALE)?;
        if ticks >= bid_ticks {
            return None;
        }
        let read = || self.consignment_terms(source, &carrier.market, carrier.import_credit_bp,
            good, days, sale.demand, incoming, soon);
        let terms = match opening.as_ref().and_then(|(i, desk)| desk.demand.get(*i)) {
            Some(cases) => *cases[usize::from(source != target)].get_or_init(read),
            None => read(),
        };
        let (need, regular_need) = terms.remaining(supply.target_ratio, &supply.manual, to_stock);
        if need <= 0. { return None; }
        let modes = policy.modes_for_good(&owner.station, to, None, good)?;
        // Only the opening allocation can give a zero-balance owner a
        // positive quote limit. Eligibility is checked once per merchant.
        let seed = self.ledger.default_account(&owner.party.firm)?.cash == 0;
        let (spot, own) = *destination_funds.get_or_init(|| {
            let spot = self.spot_cash(target);
            let own = if self.macro_economy.spot_cash_shortfall(target, &self.ledger) > 0 {
                0
            } else {
                self.producer_float(to_stock)
            };
            (spot, own)
        });
        let posted = room.map_or(spot, |cap| spot.min(cap.posted));
        let restock_limit = room.map_or(own, |cap| own.min(cap.restock));
        let budget = posted.saturating_add(restock_limit).min(super::MAX_AMOUNT);
        if budget <= 0 {
            return None;
        }
        let now = self.clock.snapshot().total_minutes;
        let sample = if let Some((_, desk)) = opening {
            if desk.sample.as_ref().is_none_or(|(mode, _)| *mode != modes) {
                desk.sample = Some((modes, self.transport.merchant_sample(&owner.place, to, modes, now)));
            }
            desk.sample.as_ref()?.1.clone()?
        } else {
            self.transport.merchant_sample(&owner.place, to, modes, now)?
        };
        let price_service = |sample, rejected: &mut Option<Plan>| {
            self.price_merchant_service(owner, carrier, good, supply, policy, sample,
                cash, posted, budget, seed, bid_ticks, need, regular_need, rejected)
        };
        let mut rejected = None;
        if let Some(order) = price_service(sample, &mut rejected) { return Some(order); }
        let alternate = self.transport.merchant_bunker_sample(&rejected?, modes, bunkers,
            |port, kg| self.can_supply_bulk_quay(port, kg))?;
        price_service(alternate, &mut None)
    }

    // A pooled call buys only when the ship loads. At quotation and signature
    // the same warehouse stock may not cover two calls or both cargo and fuel.
    fn pooled_order_stock(&self, plan: &Plan, good: &str, qty: i64, unit: &str, store: &str, ask: i64) -> bool {
        if !plan.pooled_steam() { return true; }
        let mut loads = BTreeMap::new();
        for (_, call) in plan.bunker_stops() {
            let kg = loads.entry((&call.unit, &call.center, &call.good)).or_insert(0_i64);
            let Some(total) = kg.checked_add(call.kg) else { return false };
            *kg = total;
        }
        loads.into_iter().all(|((country, center, fuel), kg)|
            self.macro_economy.consignment_bunker_quote(country, center, fuel, kg,
                unit, store, good, qty, ask).is_some())
    }

    fn price_merchant_service(&self, owner: &Merchant, carrier: &Terminal, good: &str,
        supply: &Supply, policy: &TradePolicy, sample: Plan, cash: i64, posted: i64,
        budget: i64, seed: bool, bid_ticks: i64, need: f64, regular_need: f64,
        rejected: &mut Option<Plan>) -> Option<Order> {
        let to = &carrier.station;
        let BackgroundPool { unit: source, stock: from_stock } = &supply.market;
        let BackgroundPool { unit: target, stock: to_stock } = &carrier.market;
        let Supply { mass, liquidity, units, price, ticks, .. } = *supply;
        if sample.fare_centimes() >= cash {
            return None;
        }
        let ceiling = self.transport.route_load_limit(sample.route(), Traffic::PlayerFreight);
        let ceiling = if seed { ceiling.min(1) } else { ceiling };
        let cutoff = self.spot_cutoff();
        let need = if sample.arrival_minute() <= cutoff { need } else { regular_need };
        let physical = need.min(units).min(liquidity).min(mass.units_fitting(ceiling));
        let scale = 1000 * i128::from(PRICE_SCALE);
        // Bid rounds down, supplier rounds up. Do not lose fractional units at a budget boundary.
        let max_bid = ((i128::from(budget) + 1) * scale - 1) / i128::from(bid_ticks);
        let max_ask = i128::from(cash) * scale / i128::from(ticks);
        let upper = i128::from((physical * 1000.).floor() as i64).min(max_bid).min(max_ask)
            .min(i128::from(super::MAX_AMOUNT)) as i64;
        let minimum = ((scale + i128::from(bid_ticks) - 1) / i128::from(bid_ticks)) as i64;
        if upper < minimum { return None; }
        // Even a full slot cannot pay for this path if the unrounded
        // spread falls below its posted fare. Bound each slot upwards by
        // one milli-unit. Real invoices round the bid down and the ask up.
        let per_slot = upper.min(mass.milli_fitting(1) + 1);
        if i128::from(bid_ticks - ticks) * i128::from(per_slot)
            <= i128::from(sample.route().cost_units) * scale { return None; }

        let clearing = self.ledger.default_account(CLEARING)?.available;
        let mut plan = sample;
        // Affordability is monotone within a quoted service. Profit is not:
        // one extra milli-unit can trigger a whole additional freight slot.
        let mut quote = |quantity: i64| -> Option<Order> {
            let slots = mass.slots_milli(quantity).ok()?;
            if slots != plan.load_units() {
                plan = self.transport.merchant_resize(&plan, slots)?;
            }
            if plan.arrival_minute() > cutoff && quantity as f64 / 1000. > regular_need { return None; }
            let ask = self.macro_economy.retail_quote(source, from_stock, good, quantity, price).ok()?;
            let bid = i64::try_from(i128::from(quantity) * i128::from(bid_ticks) / scale).ok()?;
            let dues = policy.duties(self, (source, target), (&owner.place, to), good, bid);
            let duty = Ledger::import_quote_total(&dues).ok()?;
            let fare = plan.fare_centimes();
            let premium = self.named_cover_premium(&plan, good, ask.amount_centimes);
            let landed = ask.amount_centimes.checked_add(fare)?.checked_add(duty)?.checked_add(premium)?;
            if fare <= 0 || landed > cash || bid > budget { return None; }
            let capital = if seed { landed } else { 0 };
            let restock = (bid - posted).max(0);
            if capital.checked_add(restock)? > clearing { return None; }
            // Allow one centime of adverse rounding even for non-perishable goods.
            let risk = expected_loss(good, bid, &plan)?.max(1);
            Some(Order {
                merchant: owner.party.org.clone(), good: good.into(), quantity,
                terms: Consignment { origin: None, ticks, bid, standing_route: None, standing_owner: None, duties: Some(dues), fills: Vec::new(), sea_discount_pending: false },
                ask, plan: plan.clone(), profit: bid - landed - risk, premium,
                funding: Funding {
                    supplier: BackgroundPool { stock: from_stock.clone(), unit: source.clone() },
                    customer: BackgroundPool { stock: to_stock.clone(), unit: target.clone() },
                    capital, restock, posted,
                },
            })
        };
        let mut order = largest_fitting(minimum, upper, &mut quote)?;
        // A partially filled last slot can cost more than its marginal sales.
        // Also try full smaller loads if congestion made the largest lot unprofitable.
        let mut slots = order.plan.load_units();
        while slots > 1 {
            slots -= 1;
            let boundary = (mass.units_fitting(slots) * 1000.).floor() as i64;
            if boundary < minimum { break; }
            if let Some(smaller) = quote(boundary) {
                if smaller.profit > order.profit { order = smaller; }
                if order.profit > 0 { break; }
            }
        }
        if order.profit <= 0 { return None; }
        let liner = |mut order: Order| -> Result<Order, (DenyReason, Plan)> {
            if let Some(account) = &carrier.agent { order.plan = order.plan.with_carrier_account(account); }
            if order.plan.route().legs.iter().any(|leg|leg.mode == crate::transport::TransportMode::Shipping) {
                match self.quote_liner(order.plan.clone(), good, order.quantity, source, from_stock, order.ask.amount_centimes) {
                    Ok(plan) if self.pooled_order_stock(&plan, good, order.quantity, source, from_stock,
                        order.ask.amount_centimes) => order.plan = plan,
                    Ok(_) => return Err((DenyReason::NoStock, order.plan)),
                    Err(why) => return Err((why, order.plan)),
                }
            }
            Ok(order)
        };
        let affordable = |order: &Order, landed: i64| {
            landed <= cash && (!seed || landed <= clearing - order.funding.restock)
        };
        let mut base = order.plan.fare_centimes();
        order = match liner(order) {
            Ok(full) => full,
            Err((reason, failed)) => {
                let slots = failed.load_units();
                *rejected = Some(failed);
                let first = mass.slots_milli(minimum).ok()?;
                if reason != DenyReason::NoStock || slots <= first { return None; }
                // Probe physical supply on this itinerary, without requiring the
                // smallest shipment to earn back the fixed fare. Reprice every
                // actual load. A larger ship can use a different coal profile.
                let probe = |row: Order| {
                    let fare = row.plan.fare_centimes();
                    liner(row).ok().map(|o| (fare, o))
                };
                let mut best = probe(quote(minimum)?)?;
                let mut low = first;
                let mut high = slots - 1;
                while low <= high {
                    let mid = low + (high-low)/2;
                    let qty = (mass.units_fitting(mid)*1000.).floor() as i64;
                    if let Some(candidate) = quote(qty.min(upper)).and_then(probe) {
                        best = candidate;
                        low = mid + 1;
                    } else {
                        high = mid - 1;
                    }
                }
                base = best.0;
                best.1
            }
        };
        let mut landed = order.landed().ok()?;
        if !affordable(&order, landed) {
            // The initial service has no bunker bill. Leave room for the quoted
            // surcharge when resizing, then check the actual tariff once more.
            // Pooled fuel and quay time depend only on the number of slots.
            let extra = order.plan.fare_centimes().checked_sub(base)?;
            let mut smaller = largest_fitting(minimum, order.quantity - 1, |quantity| {
                let row = quote(quantity)?;
                affordable(&row, row.landed().ok()?.checked_add(extra)?).then_some(row)
            })?;
            order = if order.plan.pooled_steam() && order.plan.load_units() == smaller.plan.load_units() {
                smaller.plan = order.plan;
                smaller
            } else {
                liner(smaller).map_err(|(_, failed)| *rejected = Some(failed)).ok()?
            };
            landed = order.landed().ok()?;
            if !affordable(&order, landed) { return None; }
        }
        let risk = expected_loss(good, order.terms.bid, &order.plan)?.max(1);
        order.profit = order.terms.bid.checked_sub(landed)?.checked_sub(risk)?;
        if order.profit <= 0 || order.plan.arrival_minute() > cutoff && order.quantity as f64 / 1000. > regular_need {
            return None;
        }
        if seed { order.funding.capital = landed; }
        Some(order)
    }

    /// Same export reserve and wholesale-discount cost floor for spot and
    /// recurring consignments. This never buys against anticipated production.
    fn consignment_supply(
        &self, from_stock: &str, good: &str, buy: &crate::administrative::DistrictMarketQuote,
        days: f64, liquidity: f64,
    ) -> Result<(i64, i64, f64), DenyReason> {
        let settled = self.macro_economy.last_settlement_hour() > 0;
        let daily = if settled { self.macro_economy.local[from_stock].funded_daily_orders(good) }
            else { buy.demand_units_per_day };
        let (spot, discount_reserve) = if let Some(oil) = self.raj_lamps(&self.macro_economy.local[from_stock], good) {
            (oil.reserve(crate::formal_macro::SPOT_DAYS, buy.production_units_per_day),
                oil.reserve(days, buy.production_units_per_day))
        } else { merchant_export_reserves(good, settled, daily, buy.production_units_per_day, days) };
        let stock = self.macro_economy.local[from_stock].goods[good];
        let winter = self.macro_economy.local[from_stock].reserve_shelf(good);
        let mut supply = buy.allocated_stock_units - spot.max(winter);
        if supply <= 0. { return Err(DenyReason::NoStock); }
        let mut price = buy.unit_centimes;
        if settled {
            let surplus = (buy.allocated_stock_units - discount_reserve.max(winter)).min(liquidity);
            let posted = stock.price_ticks_at(price) as f64 / PRICE_SCALE as f64;
            let ask = self.macro_economy.surplus_input_ask(from_stock, good, posted, surplus);
            // Keep the posted fractional tick in both the quote and invoice.
            let discount = (posted - ask).floor() as i64;
            if discount > 0 {
                price -= discount;
                supply = surplus;
            }
        }
        Ok((price, stock.ask_ticks_at(price), supply))
    }

    pub(super) fn validate_shipment_request(&self, request: &ShipmentRequest) -> Result<(), DenyReason> {
        let org = self.organization(&request.organization).ok_or(DenyReason::InvalidRoute)?;
        let destination = request.destination.as_str();
        if !org.is_merchant() || !org.goods.iter().any(|g| g == &request.good)
            || !matches!(self.transport.network().routing_node(destination), Some(node) if node == destination)
            || self.market_unit_at(destination).is_none()
            || self.transport.network().routing_node(&org.place) == Some(destination)
            || !(0..=super::MAX_AMOUNT).contains(&request.minimum_margin_centimes)
            || !(1..=super::MAX_AMOUNT).contains(&request.quantity_milli) {
            return Err(DenyReason::InvalidRoute);
        }
        self.macro_economy.freight_mass(&request.good).and_then(|m| m.slots_milli(request.quantity_milli))
            .map_err(|_| DenyReason::InvalidRoute)?;
        Ok(())
    }

    /// Same real stock, route and cash mechanisms as daily consignments. This
    /// quotes an exact, explicitly requested lot; it never grants merchant or
    /// buyer advances and never substitutes a different size or destination.
    fn standing_order_quote(&mut self, actor_id: &str, request: &ShipmentRequest,
        inbound: &mut Option<InboundBook>)
        -> Result<(Merchant, Order, ShipmentPreview), DenyReason> {
        if actor_id != self.player || !self.player_alive()
            || !self.org_can_manage_standing_route(&request.organization, actor_id) {
            return Err(DenyReason::Unauthorized);
        }
        self.quote_org_standing_order(request, inbound)
    }

    fn quote_org_standing_order(&mut self, request: &ShipmentRequest, inbound: &mut Option<InboundBook>)
        -> Result<(Merchant, Order, ShipmentPreview), DenyReason> {
        self.quote_after_confirmation(request,inbound,false)
    }

    fn quote_after_confirmation(&mut self,request:&ShipmentRequest,inbound:&mut Option<InboundBook>,connected:bool)
        -> Result<(Merchant, Order, ShipmentPreview), DenyReason> {
        self.validate_shipment_request(request)?;
        let org = self.organization(&request.organization).ok_or(DenyReason::Unauthorized)?;
        let active_manager = self.merchant_operator(org).ok_or(DenyReason::Blocked)?;
        let key = format!("trade:{}",request.good);
        let by_office = active_manager == org.id && self.organization_operating(&org.id);
        if !self.counter_open(&org.id) || (!by_office && !self.org_can_manage_standing_route(&org.id, active_manager))
            || self.org_registry.allocation.stopped(&org.id,&key)
            || (!self.org_registry.allocation.pending(&org.id,&key) && self.allocation_room(&org.id)==0) {
            return Err(DenyReason::Blocked);
        }
        let ratio = f64::from(self.org_registry.allocation.target(&org.id,&key).percent()) / 100.;
        let place = org.place.clone();
        let station = self.transport.network().routing_node(&place).ok_or(DenyReason::Blocked)?;
        let owner = Merchant {
            party: self.market_firm(&self.market_org_id(&org.id).map_err(|_| DenyReason::InvalidRoute)?)
                .map_err(|_| DenyReason::Blocked)?,
            place, station: station.to_owned(), goods: org.goods.clone(),
        };
        let to = request.destination.as_str();
        let good = request.good.as_str();
        let quantity = request.quantity_milli;
        let cash = self.ledger.default_account(&owner.party.firm).ok_or(DenyReason::NoCash)?.available;
        if cash <= 0 { return Err(DenyReason::NoCash); }
        let policy = self.bilateral_trade_rules();
        let modes = policy.modes_for_good(&owner.station, to, None, good).ok_or(DenyReason::Blocked)?;
        let source = self.market_unit_at(&owner.place).ok_or(DenyReason::InvalidRoute)?.to_owned();
        let target = self.market_unit_at(to).ok_or(DenyReason::InvalidRoute)?.to_owned();
        let from_stock = self.stock_center(&source, &owner.place);
        let to_stock = self.stock_center(&target, to);
        if from_stock == to_stock { return Err(DenyReason::InvalidRoute); }
        let (mass, days, liquidity) = self.macro_economy.freight_terms(good).ok_or(DenyReason::InvalidRoute)?;
        let buy = self.local_market_quote(&source, &from_stock, good).map_err(|_| DenyReason::NoStock)?;
        let (price, ticks, supply) = self.consignment_supply(&from_stock, good, &buy, days, liquidity)?;
        if quantity as f64 / 1000. > supply.min(liquidity) { return Err(DenyReason::NoStock); }
        let ask = self.macro_economy.retail_quote(&source, &from_stock, good, quantity, price)
            .map_err(|_| DenyReason::NoStock)?;
        if cash < ask.amount_centimes { return Err(DenyReason::NoCash); }
        let observer=if connected {&to_stock} else {&from_stock};
        let sale = *self.market_quote_snapshot(observer,&to_stock,good).ok_or(DenyReason::NoPublishedQuote)?;
        let slots = mass.slots_milli(quantity).map_err(|_| DenyReason::InvalidRoute)?;
        let now = self.clock.snapshot().total_minutes;
        let mut plan = self.transport.quote_service_from_origin(&owner.place, to, &owner.place, modes,
            slots, now, Traffic::PlayerFreight).map_err(|_| DenyReason::Blocked)?;
        if slots > self.transport.route_load_limit(plan.route(), Traffic::PlayerFreight) {
            return Err(DenyReason::Blocked);
        }
        let bid = i64::try_from(i128::from(quantity) * i128::from(sale.unit_centimes) / 1000)
            .ok().filter(|n| (1..=super::MAX_AMOUNT).contains(n)).ok_or(DenyReason::LowMargin)?;
        let dues = policy.duties(self, (&source, &target), (&owner.place, to), good, bid);
        let duty = Ledger::import_quote_total(&dues).map_err(|_| DenyReason::InvalidRoute)?;
        if let Some(account) = self.bulk_carriers().get(to) { plan = plan.with_carrier_account(account); }
        plan=self.quote_liner(plan,good,quantity,&source,&from_stock,ask.amount_centimes)?;
        if !self.pooled_order_stock(&plan,good,quantity,&source,&from_stock,ask.amount_centimes) {
            return Err(DenyReason::NoStock);
        }
        let fare = plan.fare_centimes();
        let premium = self.named_cover_premium(&plan, good, ask.amount_centimes);
        let payment = ask.amount_centimes.checked_add(fare).and_then(|n| n.checked_add(premium))
            .ok_or(DenyReason::NoCash)?;
        let landed = payment.checked_add(duty).ok_or(DenyReason::NoCash)?;
        if fare <= 0 { return Err(DenyReason::Blocked); }
        if landed > cash { return Err(DenyReason::NoCash); }
        let risk = expected_loss(good, bid, &plan).ok_or(DenyReason::InvalidRoute)?.max(1);
        let gross_margin = bid.checked_sub(landed).ok_or(DenyReason::LowMargin)?;
        let profit = gross_margin.checked_sub(risk).ok_or(DenyReason::LowMargin)?;
        if profit <= 0 || profit < request.minimum_margin_centimes { return Err(DenyReason::LowMargin); }
        // No estimate or budget advance from regional clearing can back this
        // order. The receiving market must already be able to fund its bid.
        // Never return the other market's account balance to the caller.
        let posted = self.spot_cash(&target);
        if posted < bid { return Err(DenyReason::NoFundedDemand); }
        let credit = self.import_credit_bp().get(&target).copied().unwrap_or_default();
        let customer = BackgroundPool { stock: to_stock, unit: target };
        let book = inbound.get_or_insert_with(|| self.inbound_book());
        let manual = self.manual_stock(&owner.party.firm,good);
        if manual.unassigned > 0 && quantity > self.remaining_consignment_milli(&source,&from_stock,good,days,ratio,
            &manual,&book.all,&book.soon,quantity) {return Err(DenyReason::NoFundedDemand);}
        let (near, regular) = self.consignment_demand(&source, &customer, credit, good, days,
            sale.demand, ratio, &manual, &book.all, &book.soon);
        let need = if plan.arrival_minute() <= self.spot_cutoff() { near } else { regular };
        if quantity > (need * 1000.).floor() as i64 { return Err(DenyReason::NoFundedDemand); }
        let preview = ShipmentPreview {
            request: request.clone(),
            legs: plan.route().legs.iter().map(|leg|
                (leg.segment_id.clone(), leg.from.clone(), leg.to.clone())).collect(),
            next_lot: self.freight.next_id().map_err(|_| DenyReason::InvalidRoute)?,
            origin: owner.place.clone(), destination: to.to_owned(), quantity_milli: quantity,
            purchase_centimes: ask.amount_centimes, fare_centimes: fare, duty_centimes: duty,
            premium_centimes: premium, payment_centimes: payment, required_centimes: landed,
            telegraph_value_centimes: bid, gross_margin_centimes: gross_margin, expected_loss_centimes: risk,
            expected_margin_centimes: profit, departure_minute: plan.departure_minute(),
            arrival_minute: plan.arrival_minute(), quote_minute: sale.observed_minute,
        };
        let order = Order {
            merchant: owner.party.org.clone(), good: good.to_owned(), quantity,
            terms: Consignment { origin: None, ticks, bid, standing_route: None, standing_owner: None, duties: Some(dues), fills: Vec::new(), sea_discount_pending: false },
            ask, plan, profit, premium,
            funding: Funding {
                supplier: BackgroundPool { stock: from_stock, unit: source },
                customer,
                capital: 0, restock: 0, posted,
            },
        };
        Ok((owner, order, preview))
    }

    /// A station can serve multiple shop locations. Return only manageable merchants.
    pub fn shipment_merchants(&self, actor_id: &str, origin: &str) -> Result<Vec<String>, DenyReason> {
        if actor_id != self.player || !self.player_alive() { return Err(DenyReason::Unauthorized); }
        let station = self.transport.network().routing_node(origin).ok_or(DenyReason::InvalidRoute)?;
        let shops = self.organizations().filter(|org| org.is_merchant()
            && self.transport.network().routing_node(&org.place) == Some(station)
            && self.org_can_manage_standing_route(&org.id, actor_id))
            .map(|org| org.id.clone()).collect::<Vec<_>>();
        if shops.is_empty() { Err(DenyReason::Unauthorized) } else { Ok(shops) }
    }

    // A manual order requires the telegram to have reached the player, including on confirmation.
    fn manual_shipment_quote(&mut self, actor_id: &str, request: &ShipmentRequest)
        -> Result<(Merchant, Order, ShipmentPreview), DenyReason> {
        if actor_id != self.player || !self.player_alive()
            || !self.org_can_manage_standing_route(&request.organization, actor_id) {
            return Err(DenyReason::Unauthorized);
        }
        self.validate_shipment_request(request)?;
        let viewer = self.player_quote_center().ok_or(DenyReason::NoPublishedQuote)?;
        let target = self.market_unit_at(&request.destination).ok_or(DenyReason::InvalidRoute)?;
        let destination = self.stock_center(target, &request.destination);
        if viewer != destination && !self.can_read_polity_record(target) {
            return Err(DenyReason::Unauthorized);
        }
        let observed = self.market_quote_snapshot(&viewer, &destination, &request.good)
            .ok_or(DenyReason::NoPublishedQuote)?.observed_minute;
        // Even a failed margin or demand check would disclose a newer telegram.
        let merchant = self.organization(&request.organization).ok_or(DenyReason::Unauthorized)?;
        let origin = self.market_center_at(&merchant.place).ok_or(DenyReason::InvalidRoute)?;
        let received = self.market_quote_snapshot(&origin, &destination, &request.good)
            .ok_or(DenyReason::NoPublishedQuote)?.observed_minute;
        if observed < received { return Err(DenyReason::NoPublishedQuote); }
        self.standing_order_quote(actor_id, request, &mut None)
    }

    /// Route-probe caches may be filled, but this never changes the simulation,
    /// finances, transport occupancy, or serialized state.
    pub fn preview_shipment(&mut self, actor_id: &str, request: &ShipmentRequest) -> Result<ShipmentPreview, DenyReason> {
        self.manual_shipment_quote(actor_id, request).map(|(_, _, view)| view)
    }

    /// Project the first service, excluding waiting time, from this same authorized
    /// quote. Keep the original preview for the existing submission comparison.
    pub fn preview_shipment_schedule(&mut self, actor_id: &str, request: &ShipmentRequest)
        -> Result<(ShipmentPreview, Option<(i64,i64)>), DenyReason> {
        self.manual_shipment_quote(actor_id, request).map(|(_, order, view)| {
            let plan = &order.plan;
            let times = (!plan.route().legs.is_empty())
                .then(|| (plan.first_departure_minute(), plan.arrival_minute()));
            (view, times)
        })
    }

    /// Requote against current authority, stock, demand, capacity and cash.
    /// The quote is transient. Committing any new lot retires its sequence slot.
    pub fn submit_shipment(&mut self, actor_id: &str, preview: &ShipmentPreview)
        -> io::Result<Result<u64, DenyReason>> {
        let (owner, order, current) = match self.manual_shipment_quote(actor_id, &preview.request) {
            Ok(quote) => quote,
            Err(reason) => return Ok(Err(reason)),
        };
        if &current != preview {
            return Err(invalid("报价已变动，请重新询价。"));
        }
        Ok(self.book_consignment(&owner, order)?.ok_or(DenyReason::NoFundedDemand))
    }

    pub(super) fn end_merchant_instruction(&mut self, id: u64) {
        if let Some(route) = self.freight.lots[&id].arbitrage.as_ref().and_then(|t| t.standing_route) {
            if self.freight.standing.get(&route).is_some_and(|r| r.merchant_misses.is_some() && r.latest_lot == Some(id)) {
                // Ending a buying instruction is not cancellation of a cargo or a debt.
                self.freight.standing.remove(&route);
            }
        }
    }

    // Only the final paid sale reaches this hook. A partial payment, loss,
    // diverted leg or unsigned historical lot cannot establish recurring demand.
    fn paid_trade_sample(&self, id: u64, reference: &str) -> Option<SettledTrade> {
        let lot = &self.freight.lots[&id];
        let Some(terms) = &lot.arbitrage else { return None };
        let Some(origin) = &terms.origin else { return None };
        let FreightState::Sold { destination, net_centimes, .. } = &lot.state else { return None };
        let [leg] = lot.dispatches.as_slice() else { return None };
        if leg.landed.as_deref() != Some(destination) || &leg.to != destination ||
            leg.refund_centimes != 0 || leg.ordinary_marine_loss.is_some() { return None; }
        let sale = format!("sale:{reference}");
        if self.ledger.payment_party(&sale, false) != Some(lot.owner.as_str()) ||
            self.ledger.disputed(&sale) || !lot.spot_contract(&self.ledger) { return None; }
        let interest = match origin {
            SpotOrigin::AutonomousCash => 0,
            SpotOrigin::AutonomousFinanced => {
                // Conservative evidence: the sale itself retired the entire bill.
                // Do not infer successful trade from a write-off, recourse, partial
                // indemnity or the mere absence of a live bill after maturity.
                if !lot.fills().is_empty() { return None; }
                let FreightState::Sold { revenue_centimes, .. } = &lot.state else { return None };
                let bill = format!("ocean-bill:{id}");
                let repayment = format!("{bill}:sale:{revenue_centimes}");
                let Some(principal) = self.ledger.payment(&format!("{repayment}:principal")) else { return None };
                let Some(fee) = self.ledger.payment(&format!("{repayment}:interest")) else { return None };
                if self.ledger.payment(&format!("{bill}:advance")).is_none_or(|p| p.amount != principal.amount)
                    || self.pending_ocean_bills().contains(&id) { return None; }
                fee.amount
            }
        };
        if self.train_net(lot,*net_centimes)? <= interest { return None; }
        let Some(party) = self.work_opening.organization(&lot.owner) else { return None };
        let Some(at) = self.ledger.payment_minute(&sale) else { return None };
        let qty = lot.quantity_milli.checked_sub(leg.lost_milli)?;
        if qty <= 0 { return None; }
        Some(SettledTrade { lot: id, day: at / super::MINUTES_PER_DAY,
            organization: party.to_owned(), origin: lot.origin.clone(), destination: destination.clone(),
            good: lot.good.clone(), quantity_milli: qty })
    }

    pub(super) fn observe_settled_trade(&mut self, id: u64, reference: &str) {
        let Some(row) = self.paid_trade_sample(id, reference) else {
            self.end_merchant_instruction(id);
            return;
        };
        // Repeated executions of the instruction are never proof for signing a new one.
        if self.freight.lots[&id].arbitrage.as_ref().is_some_and(|t| t.standing_route.is_some()) ||
            self.freight.standing.values().any(|r| r.request.organization == row.organization
                && r.request.destination == row.destination && r.request.good == row.good) { return; }
        let samples = &mut self.freight.commercial_samples;
        if samples.iter().any(|r| r.lot == id) { return; }
        if let Some(old) = samples.iter_mut().find(|s| s.day == row.day &&
            s.organization == row.organization && s.origin == row.origin &&
            s.destination == row.destination && s.good == row.good) {
            if row.quantity_milli < old.quantity_milli { *old = row; }
            return;
        }
        if samples.len() == 60 {
            // A busy trading day cannot evict every other day's evidence. If no
            // observation is expendable, forego learning; do not fabricate a route.
            let lane = |s: &SettledTrade| s.organization == row.organization &&
                s.origin == row.origin && s.destination == row.destination && s.good == row.good;
            let repeats = samples.iter().any(lane);
            let old = samples.iter().position(|s| row.day - s.day >= 7 && !lane(s))
                .or_else(|| repeats.then(|| samples.iter().position(|s| !lane(s))).flatten());
            let Some(index) = old else { return };
            samples.remove(index);
        }
        samples.push(row);
    }

    pub(super) fn validate_commercial_samples(&self) -> io::Result<()> {
        let rows = &self.freight.commercial_samples;
        let today = self.clock.current_day();
        let next = self.freight.next_id()?;
        let mut seen = std::collections::BTreeSet::new();
        if rows.len() > 60 || rows.iter().any(|r| r.lot == 0 || r.lot >= next || !seen.insert(r.lot)
            || !(0..=today).contains(&r.day) || !(1..=super::MAX_AMOUNT).contains(&r.quantity_milli)
            || self.organization(&r.organization).is_none_or(|org| !org.is_merchant() || org.place != r.origin
                || !org.goods.contains(&r.good))
            || self.market_unit_at(&r.destination).is_none() || self.market_unit_at(&r.origin).is_none()
            || self.transport.network().routing_node(&r.origin) == Some(r.destination.as_str())) {
            return Err(invalid("商号已结购销记录无效。"));
        }
        Ok(())
    }

    // No change to the exchange sheet or outstanding instructions. A paid
    // live confirmation allows a single earlier review of a settled route.
    pub(in crate::formal_bootstrap) fn phone_sale(&self,owner:&str,center:&str,other:&str,eligible:impl Fn(u64)->bool)
        -> Option<(u64,String,String,i64)> {
        self.freight.commercial_samples.iter().rev().filter(|s|s.organization==owner && eligible(s.lot)).find_map(|s|{
            let lot=self.freight.lots.get(&s.lot)?;
            if lot.arbitrage.as_ref()?.standing_route.is_some() || self.clock.current_day()-s.day>90
                || self.market_center_at(&s.origin)?.as_str()!=center || self.market_center_at(&s.destination)?.as_str()!=other
                || self.org_registry.allocation.stopped(owner,&format!("trade:{}",s.good))
                || self.freight.standing.values().any(|r|r.request.organization==owner
                    && r.request.destination==s.destination && r.request.good==s.good) {return None;}
            let paid=self.paid_trade_sample(s.lot,&lot.sale_reference(&s.destination,self.transport.network()))?;
            (paid.organization==owner && paid.origin==s.origin && paid.destination==s.destination
                && paid.day==s.day && paid.good==s.good && paid.quantity_milli==s.quantity_milli)
                .then(||(s.lot,s.destination.clone(),s.good.clone(),s.quantity_milli))
        })
    }

    pub(in crate::formal_bootstrap) fn phone_review(&mut self,owner:&str,manager:&str,destination:&str,good:&str,quantity_milli:i64)->bool {
        let request=ShipmentRequest { organization:owner.into(),destination:destination.into(),good:good.into(),
            quantity_milli,minimum_margin_centimes:1 };
        if self.quote_after_confirmation(&request,&mut None,true).is_err()
            || self.register_route_instruction(manager,request,manager!=self.player).is_err() {return false;}
        self.freight.commercial_samples.retain(|s|s.organization!=owner || s.destination!=destination || s.good!=good);
        true
    }

    fn cable_lane(&self,s:&SettledTrade)->Option<(String,i64,i64)> {
        let lot=self.freight.lots.get(&s.lot)?;
        if lot.arbitrage.as_ref()?.standing_route.is_some() || !self.complete_port_sale(&s.organization,lot) {return None;}
        let reference=lot.sale_reference(&s.destination,self.transport.network());
        let paid=self.paid_trade_sample(s.lot,&reference)?;
        if paid.organization!=s.organization || paid.origin!=s.origin || paid.destination!=s.destination
            || paid.good!=s.good || paid.day!=s.day || paid.quantity_milli!=s.quantity_milli {return None;}
        self.port_wire_window(&s.origin,&s.destination)
    }

    pub(in crate::formal_bootstrap) fn cable_research_site(&self,owner:&str)->bool {
        self.freight.commercial_samples.iter().any(|s|s.organization==owner && self.cable_lane(s).is_some())
    }

    fn cable_repeat_signal(&self,s:&SettledTrade)->Option<bool> {
        let tech="submarine_cable_network";
        if !self.technology_known_by(&s.organization,tech,self.clock.current_day()) {return None;}
        let pair=self.port_wire_pair(self.cable_lane(s)?,&s.good)?;
        let day=pair[0].observed_minute/super::MINUTES_PER_DAY;
        if day<=s.day || !self.technology_known_by(&s.organization,tech,day-1) {return None;}
        let lot=self.freight.lots.get(&s.lot)?;
        let FreightState::Sold {revenue_centimes,net_centimes,..}=&lot.state else {return None};
        let interest=self.ledger.payment(&format!("ocean-bill:{}:sale:{revenue_centimes}:interest",s.lot))
            .map_or(0,|p|p.amount);
        let cost=i128::from(*revenue_centimes)-i128::from(*net_centimes)+i128::from(interest);
        let viable=pair.map(|q| q.bid_funded && q.demand>0. && q.volume.is_some_and(|v|v>0.)
            && i128::from(q.unit_centimes)*i128::from(s.quantity_milli)>cost*1000);
        // Mixed signals leave the ordinary two-sale rule in force.
        (viable[0]==viable[1]).then_some(viable[0])
    }
    /// Two independently settled, profitable lots on different days establish
    /// a history, not a forward sale. Re-use the lesser actually delivered size.
    fn review_repeat_trade(&mut self, day: i64, inbound: &mut Option<InboundBook>) {
        let mut first = BTreeMap::new();
        let mut candidates = BTreeMap::new();
        let mut signals=BTreeMap::new();
        let mut early=BTreeMap::new();
        self.freight.commercial_samples.retain(|s| day.saturating_sub(s.day) <= 90);
        for s in self.freight.commercial_samples.iter().rev().filter(|s| review_day(&s.organization, day)) {
            let key = (s.organization.clone(), s.destination.clone(), s.good.clone());
            let (when, size) = *first.entry(key.clone()).or_insert((s.day, s.quantity_milli));
            match *signals.entry(key.clone()).or_insert_with(||self.cable_repeat_signal(s)) {
                Some(false)=>continue,
                Some(true) if when==s.day=>{early.entry(key.clone()).or_insert(size);}
                _=>{}
            }
            if when != s.day { candidates.entry(key).or_insert(size.min(s.quantity_milli)); }
        }
        for (key,size) in early { candidates.entry(key).or_insert(size); }
        for ((organization, destination, good), quantity_milli) in candidates {
            if self.freight.standing.values().any(|r| r.request.organization == organization
                && r.request.destination == destination && r.request.good == good) { continue; }
            let request = ShipmentRequest { organization, destination, good, quantity_milli, minimum_margin_centimes: 1 };
            let Some(manager) = self.organization(&request.organization).and_then(|o| self.merchant_operator(o))
                .filter(|&p| p != self.player).map(str::to_owned) else { continue };
            if self.org_can_manage_standing_route(&request.organization, &self.player)
                || self.quote_org_standing_order(&request, inbound).is_err() { continue; }
            if self.register_route_instruction(&manager, request.clone(), true).is_ok() {
                // Consumed evidence cannot recreate a cancelled instruction on replay.
                self.freight.commercial_samples.retain(|s| s.organization != request.organization ||
                    s.destination != request.destination || s.good != request.good);
            }
        }
    }

    fn allocate_merchant_offers(&self, org: &str, mut slots: usize, cash: i64,
        lines: &mut Vec<Offer>) -> Vec<i64> {
        let book = &self.org_registry.allocation;
        let rank = |key:&str| (!book.pending(org,key),book.last_served(org,key));
        let latest = |o:&Order| o.terms.standing_route.and_then(|r| self.freight.standing.get(&r)?.latest_lot);
        lines.sort_by(|a,b| a.3.cmp(&b.3).then_with(|| rank(&a.2).cmp(&rank(&b.2)))
            .then_with(|| a.0.is_some().cmp(&b.0.is_some()))
            .then_with(|| latest(&a.1).cmp(&latest(&b.1)))
            .then_with(|| b.1.earnings_cmp(&a.1)));
        // One explicit start can cover one shipment, not all destinations.
        let mut claimed = std::collections::BTreeSet::new();
        lines.retain(|(_,_,key,_,_)| {
            if book.pending(org,key) && claimed.insert(key.clone()) { return true; }
            if slots == 0 { return false; }
            slots -= 1;
            true
        });
        if lines.first().is_some_and(|(_,o,..)| o.funding.capital>0) { lines.truncate(1); }
        let quotes = lines.iter().map(|(desk,_,key,_,bill)| (key.as_str(),*bill,desk.is_none())).collect::<Vec<_>>();
        merchant_grants(book,org,cash,&quotes)
    }

    pub(in crate::formal_bootstrap) fn settle_standing_routes(&mut self) -> io::Result<()> {
        let mut inbound = None;
        let mut grants = BTreeMap::new();
        // Reprice after the auction. Lost stock, carrier space or funded
        // demand no longer participates in this shop's remaining allocation.
        for (org,goods) in self.standing_offers(&mut inbound,false) {
            let mut lines = Vec::new();
            for (good,orders) in goods {
                let key = format!("trade:{good}");
                let priority = self.org_registry.allocation.priority(&org,&key);
                for order in orders {
                    let bill = order.landed()?;
                    lines.push((None,order,key.clone(),priority,bill));
                }
            }
            let Some(cash) = self.organization(&org).and_then(|o|o.firm.as_deref())
                .and_then(|firm|self.ledger.default_account(firm)).map(|a|a.available) else {continue};
            let amounts = self.allocate_merchant_offers(&org,self.allocation_room(&org),cash,&mut lines);
            self.freight.trains.fund(&self.org_registry.allocation,&org,cash,&lines,&amounts,false,&self.freight.standing);
            for ((_,order,key,_,bill),grant) in lines.into_iter().zip(amounts) {
                self.org_registry.allocation.observe_routes(&org,&key,self.clock.current_day(),bill);
                if let Some(route) = order.terms.standing_route { grants.insert(route,grant); }
            }
        }
        self.execute_route_group(false,&grants,&mut inbound)
    }

    fn standing_offers(&mut self,inbound:&mut Option<InboundBook>, include_weekly:bool)
        ->BTreeMap<String,BTreeMap<String,Vec<Order>>> {
        let day=self.clock.current_day();
        let mut orders=BTreeMap::<String,BTreeMap<String,Vec<Order>>>::new();
        if self.freight.standing.is_empty() {return orders;}
        let pending=if include_weekly {self.pending_ocean_bills()} else {Default::default()};
        let due=self.freight.standing.values().filter(|r| !r.manually_paused && r.last_attempt_day<day
            && r.owner.as_str()==r.request.organization && self.org_registry.live(r.owner.org_id()).is_ok()
            && (r.merchant_misses.is_none() || include_weekly && review_day(r.owner.as_str(),day)
                && !r.latest_lot.is_some_and(|id|pending.contains(&id) || self.freight.lots.get(&id)
                    .is_some_and(|lot|!matches!(lot.state,FreightState::Sold{..})))))
            .map(|r|(r.id,r.request.clone(),r.merchant_misses.is_some())).collect::<Vec<_>>();
        for (route,request,weekly) in due {
            if weekly && (self.organization(&request.organization).and_then(|o|self.merchant_operator(o))
                .is_none_or(|p|p==self.player) || self.org_can_manage_standing_route(&request.organization,&self.player)) {
                continue;
            }
            // A recurring quantity is not an exclusive forward sale. Price
            // against residual demand at this destination, including prior
            // contracts and the shop's stock outside the inbound book.
            let Ok((_,mut order,_))=self.quote_org_standing_order(&request,inbound) else {continue;};
            let group=orders.entry(request.organization).or_default().entry(request.good).or_default();
            if weekly {
                if let Some(other)=group.iter_mut().find(|o|o.terms.standing_route
                    .is_some_and(|id|self.freight.standing[&id].merchant_misses.is_some())) {
                    if order.better_destination(other) {
                        order.terms.standing_route=Some(route);
                        *other=order;
                    }
                    continue;
                }
            }
            order.terms.standing_route=Some(route);
            group.push(order);
        }
        orders
    }

    fn execute_route_group(&mut self, autonomous:bool, grants:&BTreeMap<u64,i64>, inbound: &mut Option<InboundBook>) -> io::Result<()> {
        let day = self.clock.current_day();
        let pending = if autonomous { self.pending_ocean_bills() } else { Default::default() };
        let mut due = self.freight.standing.values().filter(|r| !r.manually_paused && r.last_attempt_day < day
            && r.merchant_misses.is_some() == autonomous && (!autonomous || review_day(r.owner.as_str(), day)))
            .map(|r| (r.id, r.owner.clone(), r.request.clone(), r.latest_lot)).collect::<Vec<_>>();
        due.sort_by_key(|(id,_,request,previous)| {
            let key = format!("trade:{}",request.good);
            let book = &self.org_registry.allocation;
            (grants.get(id).copied().unwrap_or(0)==0, book.priority(&request.organization,&key),
                book.last_served(&request.organization,&key), *previous)
        });
        for (id, registered_owner, request, previous) in due {
            // No second purchase against an undelivered, interrupted or unpaid
            // contract, even when it falls outside the near-arrival horizon.
            let last = previous.and_then(|lot| self.freight.lots.get(&lot));
            let waiting = autonomous && (last.is_some_and(|l| !matches!(l.state, FreightState::Sold { .. }))
                || previous.is_some_and(|id| pending.contains(&id)));
            let quote = if waiting { Err(DenyReason::Blocked) }
                else if autonomous && self.organization(&request.organization)
                    .and_then(|org| self.merchant_operator(org)).is_none_or(|p| p == self.player)
                    || autonomous && self.org_can_manage_standing_route(&request.organization, &self.player) {
                    Err(DenyReason::Unauthorized)
                } else if registered_owner.as_str() == request.organization
                && self.org_registry.live(registered_owner.org_id()).is_ok() {
                self.quote_org_standing_order(&request, inbound)
            } else { Err(DenyReason::Unauthorized) };
            let mut deferred=false;
            let outcome = match quote {
                Err(reason) => Err(reason),
                Ok((_,ref order,_)) if order.landed()? > grants.get(&id).copied().unwrap_or(0)=>{
                    deferred=true;
                    Err(DenyReason::NoCash)
                }
                Ok((owner, mut order, _)) => {
                    let bill=order.landed()?;
                    if autonomous { order.terms.origin = Some(SpotOrigin::AutonomousCash); }
                    order.terms.standing_route = Some(id);
                    order.terms.standing_owner = Some(registered_owner);
                    let key = (order.funding.customer.stock.clone(), order.good.clone());
                    let units = order.quantity as f64 / 1000.;
                    let soon = order.plan.arrival_minute() <= self.spot_cutoff();
                    self.book_consignment(&owner, order)?.ok_or(DenyReason::NoFundedDemand).map(|lot| {
                        self.org_registry.allocation.paid_route(&request.organization,
                            &format!("trade:{}",request.good),day,bill);
                        let book = inbound.as_mut().expect("quoted standing order has a receiving book");
                        if soon { *book.soon.entry(key.clone()).or_default() += units; }
                        *book.all.entry(key).or_default() += units;
                        lot
                    })
                }
            };
            let route = self.freight.standing.get_mut(&id).expect("standing route remains registered");
            route.last_attempt_day = day;
            match outcome {
                Ok(lot) => {
                    route.latest_lot = Some(lot);
                    if let Some(n) = &mut route.merchant_misses { *n = 0; }
                    route.status = StandingRouteStatus::Dispatched;
                    route.reason = None;
                }
                Err(reason) => {
                    route.status = reason.into();
                    route.reason = Some(reason);
                    if !waiting && !deferred {
                        if let Some(n) = &mut route.merchant_misses {
                            *n += 1;
                            if *n >= 4 { self.freight.standing.remove(&id); }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn book_arbitrage(&mut self, owner: &Merchant, mut order: Order) -> io::Result<bool> {
        order.terms.origin = Some(SpotOrigin::AutonomousCash);
        self.book_consignment(owner, order).map(|lot| lot.is_some())
    }

    fn book_consignment(&mut self, owner: &Merchant, mut order: Order) -> io::Result<Option<u64>> {
        let target = self.market_unit_at(&order.plan.route().to).ok_or_else(|| invalid("missing bid market"))?.to_owned();
        if order.merchant != owner.party.org || order.funding.customer.unit != target
            || self.market_unit_at(&owner.place) != Some(order.funding.supplier.unit.as_str()) {
            return Err(invalid("consignment principals changed"));
        }
        if !self.pooled_order_stock(&order.plan, &order.good, order.quantity,
            &order.funding.supplier.unit, &order.funding.supplier.stock, order.ask.amount_centimes) {
            return Ok(None);
        }
        let train=self.prepare_train(owner,&mut order);
        let buyer_market = &self.macro_economy.markets()[&target].id;
        let buyer = Ledger::market_account_id(buyer_market);
        self.ledger.ensure_market_seller(buyer_market)?;
        let Order { good, quantity, mut terms, ask, plan, funding, premium, .. } = order;
        if premium != self.named_cover_premium(&plan, &good, ask.amount_centimes) { return Ok(None); }
        if crate::formal_macro::fresh_yield(&good,plan.arrival_minute()-self.clock.snapshot().total_minutes)==0. {return Ok(None);}
        terms.sea_discount_pending = funding.supplier.unit != funding.customer.unit && plan.route().legs.iter()
            .any(|leg| leg.mode == crate::transport::TransportMode::Shipping);
        let standing = terms.standing_route;
        if standing.is_some() && (funding.capital != 0 || funding.restock != 0) {
            return Err(invalid("standing order cannot draw a merchant advance"));
        }
        let bid = terms.bid;
        let duty = terms.duty_total()?;
        if self.spot_cash(&target).saturating_add(funding.restock) < bid
            || funding.restock > 0 && self.macro_economy.spot_cash_shortfall(&target, &self.ledger) > 0 {
            return Ok(None);
        }
        let center = funding.customer.stock.clone();
        let authorized = funding.posted + funding.restock;
        let unit = funding.supplier.unit.clone();
        let market = self.macro_economy.markets()[&unit].id.clone();
        // A named ship is not exempt from bunker, payload or range when the
        // order was placed by a merchant rather than by the direct freight desk.
        let bunker = match self.marine_manifest(&plan, &good, quantity) {
            Err(_) => return Ok(None),
            Ok(None) => None,
            Ok(Some(fuel)) => {
                let Ok(bills) = self.bunker_invoices(&fuel, Some((&unit,&funding.supplier.stock,
                    &good,quantity,ask.amount_centimes))) else {return Ok(None)};
                let Some(cost) = bills.iter().try_fold(0i64,|n,b|n.checked_add(b.cost)) else {return Ok(None)};
                let spendable = self.ledger.default_account(&fuel.owner).map_or(0, |b| b.available);
                let other = if fuel.carrier == owner.party.account {
                    ask.amount_centimes.checked_add(plan.fare_centimes()).and_then(|x| x.checked_add(duty)?.checked_add(premium))
                        .ok_or_else(|| invalid("货款与运费超额。"))?.saturating_sub(funding.capital).max(0)
                } else {0};
                if spendable < cost || spendable-cost < other { return Ok(None); }
                for b in &bills { self.ledger.ensure_market_seller(&self.macro_economy.markets()[&b.unit].id)?; }
                Some((fuel,bills))
            }
        };
        let id = self.freight.next_id()?;
        let lot = FreightLot {
            id,
            origin: owner.place.clone(),
            owner: owner.party.firm.clone(),
            good,
            quantity_milli: quantity,
            purchase_unit_price: ask.unit_centimes,
            retail_ticks: None,
            arbitrage: Some(terms),
            equipment: None,
            purchase_centimes: ask.amount_centimes,
            freight_centimes: 0,
            carrier_account_id: None,
            consignee_army: None,
            state: FreightState::Purchased,
            dispatches: Vec::new(),
        };
        let reference = lot.purchase_reference();
        let batch = match standing {
            Some(route) => format!("spot:standing:{route}:{reference}"),
            None => format!("spot:{reference}"),
        };
        let now = self.clock.snapshot().total_minutes;
        let fare = plan.fare_centimes();
        self.ledger.ensure_market_seller(&market)?;
        let daily_room = self.spot_cash(&target).saturating_add(funding.restock).min(authorized);
        let Funding { supplier, customer, capital, restock, .. } = funding;
        let capital_id = format!("merchant-opening:{}", owner.party.firm);
        let funding_id = format!("arbitrage-funding:{id}");
        let mut advances = Vec::with_capacity(2);
        if capital > 0 {
            advances.push(PaymentLeg {
                id: &capital_id, from: crate::formal_ledger::SOURCE, to: &owner.party.account,
                amount: capital, kind: "employer_reserve", reference: &supplier.stock,
            });
        }
        if restock > 0 {
            advances.push(PaymentLeg {
                id: &funding_id, from: crate::formal_ledger::SOURCE, to: &buyer,
                amount: restock, kind: "producer_receipts", reference: &customer.stock,
            });
        }
        let duty_id = format!("freight-lot:{id}");
        let hold = Ledger::destination_order_key(&duty_id);
        let plan = if let Some((ref bunker, _)) = bunker {
            let calls = self.bunker_calls(bunker,plan.quoted_bunker_fare());
            plan.with_bunker_calls(calls)
        } else { plan };
        let ledger = self.finance.trade_ledger(&mut self.ledger)?;
        let reservation = self.transport.reserve_freight(plan.with_merchant_cover(premium > 0))?;
        let return_hold=format!("train-return:{reservation}");
        if let Some((run,_))=&train{
            if ledger.reserve(&return_hold,&owner.party.account,run.back_limit).is_err(){
                self.transport.finish(reservation);
                return Ok(None)
            }
        }
        let purchase = self.macro_economy.settle_consignment(
            &unit, &market, ask, lot.purchase_unit_price, &advances, |amount| {
                let fuel_ids: Vec<_> = (0..bunker.as_ref().map_or(0,|(_,bs)|bs.len()))
                    .map(|i|super::marine_propulsion::FuelInvoice::id(reservation,i)).collect();
                let purchase_id = format!("purchase:{reference}");
                let fare_id = format!("transport:fare:{reservation}");
                let fare_ref = format!("transport:{reservation}");
                let seller_id = Ledger::market_account_id(&market);
                let mut legs = vec![
                    PaymentLeg {
                        id: &purchase_id, from: &owner.party.account,
                        to: &seller_id, amount, kind: "purchase",
                        reference: &reference,
                    },
                    PaymentLeg {
                        id: &fare_id, from: &owner.party.account,
                        to: TRANSPORT_ACCOUNT, amount: fare, kind: "transport_fare",
                        reference: &fare_ref,
                    },
                ];
                let train_ids=train.as_ref().map(|(run,_)|run.ids(reservation));
                if let (Some((run,worker)),Some(tx))=(&train,&train_ids){
                    legs.extend(run.bills(tx,&owner.party.account,&seller_id,worker,&supplier.stock));
                }
                if let Some((ref fuel, ref bills)) = bunker {
                    legs.extend(bills.iter().zip(&fuel_ids).map(|(b,id)|PaymentLeg { id, from:&fuel.carrier,
                        to:&b.seller, amount:b.cost,kind:"goods",reference:fuel.good }));
                }
                ledger.with_merchant_advances(&funding_id, &advances, now, |ledger| {
                    ledger.lock_destination_order(&duty_id, &hold, &buyer,
                        bid, 0, daily_room, now, &center, &lot.good)?;
                    if let Err(err) = ledger.lock_import_duty(&duty_id, &owner.party.account, duty) {
                        ledger.cancel_destination_order(&duty_id, &hold, &buyer, bid, 0)?;
                        return Err(err);
                    }
                    if let Err(err) = ledger.book_named_marine_purchase(&batch, &legs, &duty_id, &owner.party.account, amount, premium, now) {
                        ledger.cancel_import_duty(&duty_id, &owner.party.account)?;
                        ledger.cancel_destination_order(&duty_id, &hold, &buyer, bid, 0)?;
                        return Err(err);
                    }
                    Ok(())
                })
            });
        if let Err(err) = purchase {
            self.transport.finish(reservation);
            if let Some((run,_))=&train{ledger.release(&return_hold,run.back_limit)?;}
            return Err(err);
        }
        if let Some((fuel,bills)) = bunker {
            for b in bills { self.macro_economy.withdraw_paid_bunker(&b.unit,&b.center,fuel.good,b.kg,b.cost); }
        }
        if let Some((run,_))=train { self.depart_train(reservation,run,&unit,&supplier.stock)?; }
        self.org_registry.allocation.bind_cargo(owner.party.org.as_str(),&lot.good,id);
        self.freight.lots.insert(id, lot);
        self.record_dispatch(id, reservation);
        self.mark_market_contact(id,owner.party.org.as_str(),&supplier.stock,&center);
        Ok(Some(id))
    }

    pub(super) fn fund_departed_consignment_bills(&mut self) -> io::Result<()> {
        let ready: Vec<_> = self.freight.moving.iter().filter_map(|(&reservation,&id)| {
            let row = &self.freight.lots[&id];
            let order = row.arbitrage.as_ref().filter(|t| t.sea_discount_pending)?;
            let info = self.transport.plan(reservation)?;
            if row.dispatches.len() != 1 || self.transport.held(reservation).is_some()
                || !self.transport.has_sailed(reservation) { return None; }
            Some((id,row.owner.clone(),self.market_unit_at(&row.origin)?.to_owned(),row.purchase_centimes,
                order.bid,info.arrival_minute()))
        }).collect();
        for (id, owner, unit, invoice, bid, arrival) in ready {
            self.offer_sea_discount(id,&owner,&unit,invoice,bid,arrival)?;
            let financed = self.ledger.payment(&format!("ocean-bill:{id}:advance")).is_some();
            let terms = self.freight.lots.get_mut(&id).and_then(|row| row.arbitrage.as_mut())
                .expect("departed consignment");
            if financed && terms.origin.is_some() { terms.origin = Some(SpotOrigin::AutonomousFinanced); }
            terms.sea_discount_pending = false;
        }
        Ok(())
    }

    pub(super) fn cancel_unissued_sea_discount(&mut self, id:u64) {
        if let Some(order) = self.freight.lots.get_mut(&id).and_then(|row| row.arbitrage.as_mut()) {
            order.sea_discount_pending=false;
        }
    }
}

// Coke already uses a net, two-shift reserve at the wholesale desk. The same
// warehouse must not hold a conflicting reserve when a merchant buys that coke.
fn merchant_export_reserves(good: &str, settled: bool, daily: f64, produced: f64, days: f64) -> (f64, f64) {
    let spot = crate::formal_macro::SPOT_DAYS * daily;
    if settled && good == "coke" {
        let reserve = crate::formal_bootstrap::bulk_trade::available_reserve(good, daily, produced, days);
        (reserve, reserve)
    } else {
        (spot, crate::formal_bootstrap::bulk_trade::export_reserve(daily, produced, days))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder, TreatyKind},
        WorldBootstrap,
    };
    use crate::transport::TransportMode;

    const FROM: &str = "place:london";
    const TO: &str = "place:berlin";
    const SHOP: &str = "organization:opening_london_merchant";
    const OWNER: &str = "firm:opening_london_merchant";
    const CARRIER: &str = "firm:opening_berlin_merchant";
    const GOOD: &str = "kerosene";

    fn advance(w: &mut InitialWorld, minutes: i64) {
        w.advance_migrated_domains(minutes, &BTreeMap::new()).unwrap();
        let (cash, authorized) = w.ledger.cash_conservation();
        assert_eq!(cash, authorized);
    }

    fn center(w: &InitialWorld, place: &str) -> String {
        w.stock_center(w.market_unit_at(place).unwrap(), place)
    }

    fn cash(w: &InitialWorld, firm: &str) -> i64 {
        w.ledger.default_account(firm).unwrap().cash
    }

    fn fixture(b: &WorldBootstrap) -> InitialWorld {
        london_market(b, true)
    }

    fn london_market(b: &WorldBootstrap, subscribe: bool) -> InitialWorld {
        let mut w = b.create("british_isles_1900").unwrap();
        // The founder's offer closes as soon as the shop receives its
        // first payment, which can happen during the first day's trade.
        if subscribe {
            w.accept_organization_partnership(SHOP).unwrap();
        }
        advance(&mut w, 1440);
        if subscribe {
            w.contribute_to_business(SHOP, 500).unwrap();
        }
        prepare_london_quotes(w)
    }

    fn prepare_london_quotes(mut w: InitialWorld) -> InitialWorld {
        let target = w.market_unit_at(TO).unwrap().to_owned();
        let market = w.macro_economy.markets()[&target].id.clone();
        let payer = w.balance().unwrap().account_id.to_owned();
        w.ledger.ensure_market_seller(&market).unwrap();
        w.ledger
            .transfer(
                "test:market",
                &payer,
                &format!("account:market_receipts:{market}"),
                1200,
                1440,
                "purchase",
                &market,
            )
            .unwrap();
        for (place, inventory, price) in [(FROM, 100000., 120.25), (TO, 0., 800.)] {
            let key = center(&w, place);
            w.macro_economy.set_test_local_inventory(&key, GOOD, inventory);
            let row = w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap();
            row.set_price(price);
            // Stage a wholesale order without rewriting settled household
            // demand, which must still match the class checkout on reload.
            w.macro_economy.local.get_mut(&key).unwrap().input_orders.insert(GOOD.into(), 10.);
        }
        publish_and_wait(&mut w, TO);
        // These cases exercise a funded posting and its cancellation. The
        // opening auction may already have taken the last bunker at a quay.
        // Stock the actual departure shelves for the quoted Channel service.
        let from = w.transport.network().routing_node(FROM).unwrap();
        let modes = w.bilateral_trade_rules().modes_for_good(from, TO, None, GOOD).unwrap();
        let load = w.macro_economy.freight_terms(GOOD).unwrap().0.slots_milli(1000).unwrap();
        let plan = w.transport.quote_service_from_origin(FROM, TO, FROM, modes, load,
            w.clock.snapshot().total_minutes, Traffic::PlayerFreight).unwrap();
        for leg in plan.route().legs.iter().filter(|leg| leg.mode == TransportMode::Shipping) {
            let shore = w.transport.bunker_shore(&leg.from).unwrap();
            let port = center(&w, shore);
            let coal = w.macro_economy.local[&port].goods["coal"].inventory;
            if coal < 50. {
                eprintln!("Channel fixture: {shore} {port}, available coal {coal}");
                w.macro_economy.set_test_local_inventory(&port, "coal", 50.);
            }
        }
        let source = center(&w, FROM);
        let unit = w.market_unit_at(FROM).unwrap();
        let buy = w.local_market_quote(unit, &source, GOOD).unwrap();
        let (_, days, liquidity) = w.macro_economy.freight_terms(GOOD).unwrap();
        let reserve = w.macro_economy.local[&source].funded_daily_orders(GOOD) * crate::formal_macro::SPOT_DAYS;
        if buy.allocated_stock_units < reserve + 100. {
            eprintln!("Channel fixture: {source}, oil {} reserved {reserve}", buy.allocated_stock_units);
            w.macro_economy.set_test_local_inventory(&source, GOOD, reserve + 100.);
        }
        let buy = w.local_market_quote(w.market_unit_at(FROM).unwrap(), &source, GOOD).unwrap();
        assert!(w.consignment_supply(&source, GOOD, &buy, days, liquidity).unwrap().2 >= 1.);
        w
    }

    fn publish_and_wait(w: &mut InitialWorld, to: &str) {
        advance(w, 1);
        w.sync_market_quotes();
        let delay = w.market_quote_delay_minutes(&center(w, FROM), &center(w, to)).unwrap();
        advance(w, delay);
    }

    fn standing_request() -> ShipmentRequest {
        ShipmentRequest { organization: SHOP.into(), destination: TO.into(), good: GOOD.into(),
            quantity_milli: 1000, minimum_margin_centimes: 1 }
    }

    #[test]
    fn allocation_closed_counter_rejects_new_trade_but_keeps_paid_cargo() {
        use crate::formal_bootstrap::allocation::{AllocationChange, AllocationPhase};
        let b = WorldBootstrap::load().unwrap();
        let mut w = manual_london_market(&b, wwo_character_core::Education::ReadingLessons);
        let key = format!("trade:{GOOD}");
        let start = || AllocationChange::Start(key.clone());
        let slots = w.allocation_view(SHOP).unwrap().active;
        w.check_allocation_request(SHOP, &start()).unwrap();
        w.set_counter_open(SHOP, false).unwrap();
        assert!(w.covered_by_known_demand(SHOP, GOOD, 1));
        assert!(w.check_allocation_request(SHOP, &start()).is_err());
        w.set_counter_open(SHOP, true).unwrap();
        w.apply_player_allocation(SHOP, start()).unwrap();
        let first = w.allocation_serial(SHOP, &key).unwrap();
        w.set_counter_open(SHOP, false).unwrap();
        w.advance_allocations().unwrap();
        assert_eq!(w.allocation_phase(SHOP, &key, first), Some(AllocationPhase::Failed));
        assert_eq!(w.allocation_view(SHOP).unwrap().active, slots);

        w.set_counter_open(SHOP, true).unwrap();
        w.apply_player_allocation(SHOP, start()).unwrap();
        let paid = w.allocation_serial(SHOP, &key).unwrap();
        assert_ne!(first, paid);
        let actor = w.player.clone();
        let quote = w.preview_shipment(&actor, &standing_request()).unwrap();
        let id = w.submit_shipment(&actor, &quote).unwrap().unwrap();
        let order = format!("freight-lot:{id}");
        let target = w.market_unit_at(TO).unwrap();
        let buyer = Ledger::market_account_id(&w.macro_economy.markets()[target].id);
        let held = w.ledger.held_destination_order(&order, &buyer).unwrap();
        assert!(held > 0);
        let balance = cash(&w, OWNER);
        w.set_counter_open(SHOP, false).unwrap();
        w.org_registry.allocation.review_pending_trade(w.clock.current_day());
        w.advance_allocations().unwrap();
        assert_eq!(w.allocation_phase(SHOP, &key, paid), Some(AllocationPhase::Waiting));
        assert_eq!(w.allocation_view(SHOP).unwrap().active, slots + 1);
        assert_eq!(cash(&w, OWNER), balance);
        assert_eq!(w.ledger.held_destination_order(&order, &buyer).unwrap(), held);
        let lot = &w.freight.lots[&id];
        assert_eq!(lot.quantity_milli, quote.quantity_milli);
        assert!(matches!(&lot.state, FreightState::InTransit { destination, .. } if destination == TO));
    }

    #[test]
    fn allocation_merchant_unassigned_and_addressed_stock_cover_once() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = manual_london_market(&b, wwo_character_core::Education::ReadingLessons);
        let from = center(&w, FROM);
        let to = center(&w, TO);
        let source = w.market_unit_at(FROM).unwrap().to_owned();
        let (_, days, _) = w.macro_economy.freight_terms(GOOD).unwrap();
        let (qty, price, amount) = w.organization_freight_offer(SHOP, GOOD, Some(1000)).unwrap();
        let before = cash(&w, OWNER);
        let id = w.buy_organization_freight(SHOP, GOOD, qty, price).unwrap();
        assert_eq!(cash(&w, OWNER), before - amount);
        assert_eq!(amount, price + 1);
        let ticks = price * PRICE_SCALE + PRICE_SCALE / 4;
        assert_eq!(w.freight.lots[&id].retail_ticks, Some(ticks));
        assert!(w.ledger.has_purchase(OWNER, &w.freight.lots[&id].purchase_reference()));
        let book = w.inbound_book();
        let room = |stock: &ManualStock| w.remaining_consignment_milli(&source, &from, GOOD, days, 1.,
            stock, &book.all, &book.soon, i64::MAX);
        let stock = w.manual_stock(OWNER, GOOD);
        assert_eq!(stock.unassigned, qty);
        assert_eq!(room(&ManualStock::default()) - room(&stock), qty);

        let plan = w.quote_freight(id, TO, crate::transport::ModeSet::ALL).unwrap();
        let timely = plan.arrival_minute() <= w.spot_cutoff();
        w.dispatch_quoted_freight(id, plan).unwrap();
        let stock = w.manual_stock(OWNER, GOOD);
        assert_eq!(stock.unassigned, 0);
        assert_eq!(stock.cover(&to), (1., if timely { 1. } else { 0. }));
        assert_eq!(stock.cover(&from), (0., 0.));
        // Manual stock has no public bid. Only this shop sees its cover.
        assert_eq!(book.all, w.inbound_book().all);

        // New receipts sign the actual ask even for an integer shelf price.
        w.macro_economy.local.get_mut(&from).unwrap().goods.get_mut(GOOD).unwrap().set_price(price as f64);
        let integer = w.quote_stock(GOOD,1000).unwrap();
        assert_eq!(integer.amount_centimes,integer.unit_centimes);
        let personal = w.buy_freight(GOOD,1000,integer.unit_centimes).unwrap();
        let old = format!("freight-lot:{personal}:{FROM}:{GOOD}:1000:{}",integer.unit_centimes);
        let signed = format!("{old}:retail:{}", integer.unit_centimes * PRICE_SCALE);
        assert!(w.ledger.has_purchase(&w.player,&signed));
        let saved = w.snapshot();
        let mut loaded = b.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        assert_eq!(loaded.freight.lots[&personal].purchase_reference(),signed);
        assert_eq!(loaded.freight.lots[&id].retail_ticks,Some(ticks));
        let mut legacy = loaded.snapshot();
        loaded.freight.lots.get_mut(&personal).unwrap().retail_ticks = None;
        assert!(loaded.validate_freight().is_err());
        loaded.freight.lots.get_mut(&personal).unwrap().retail_ticks = Some(integer.unit_centimes * PRICE_SCALE);
        loaded.freight.lots.get_mut(&id).unwrap().retail_ticks = None;
        assert!(loaded.validate_freight().is_err());
        drop(loaded);

        // Model the original receipt layout in memory, retaining both real
        // payments, the parties, quantities, balances and transport records.
        for number in [personal, id] {
            let reference = w.freight.lots[&number].purchase_reference();
            let plain = reference.split_once(":retail:").unwrap().0;
            legacy["freight"]["lots"][number.to_string()].as_object_mut().unwrap().remove("retail_ticks");
            let fields = legacy["ledger"][1].as_array_mut().unwrap();
            let rows = fields.iter_mut().find(|e| e[0] == "transactions").unwrap()[1][1].as_array_mut().unwrap();
            let tx = format!("purchase:{reference}");
            let row = rows.iter_mut().find(|r| r[1].as_array().unwrap().iter()
                .any(|e| e[0] == "transaction_id" && e[1] == tx.as_str())).unwrap()[1].as_array_mut().unwrap();
            row.iter_mut().find(|e| e[0] == "transaction_id").unwrap()[1] = format!("purchase:{plain}").into();
            row.iter_mut().find(|e| e[0] == "reference_id").unwrap()[1] = plain.into();
        }
        let mut restored = b.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
        assert_eq!(restored.freight.lots[&personal].purchase_reference(),old);
        assert_eq!(restored.freight.lots[&id].retail_ticks,None);
        assert_eq!(restored.freight.lots[&id].purchase_centimes,amount);
        assert_eq!(cash(&restored, OWNER), cash(&w, OWNER));
        restored.freight.lots.get_mut(&id).unwrap().purchase_centimes = price;
        assert!(restored.validate_freight().is_err());
        use super::super::legacy_retail_matches;
        assert!(legacy_retail_matches(1000,120,121));
        assert!(!legacy_retail_matches(1000,120,122));
        assert!(legacy_retail_matches(2000,120,239));
        assert!(!legacy_retail_matches(2000,120,238));
        assert!(!legacy_retail_matches(1_000_000_000,120,120_500_000));
        assert!(!legacy_retail_matches(2_000_000_000,120,240_000_001));
    }

    #[test]
    fn logistics_backend_projection_does_not_leak_foreign_reservations() {
        use super::super::logistics::{LogisticsQuery, ViewerScope};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = fixture(&bootstrap);
        let actor = w.player.clone();
        let viewer = ViewerScope::Player { actor_id: &actor };
        let query = LogisticsQuery::default();
        let before = w.logistics_map_snapshot(viewer, query).unwrap();
        assert!(!before.edges.is_empty());
        assert!(before.nodes.iter().all(|n| n.balance.is_none()));
        assert!(w.logistics_map_snapshot(ViewerScope::Player { actor_id: "untrusted" }, query).is_err());
        let debug = w.logistics_map_snapshot(ViewerScope::DebugGlobal, query).unwrap();
        assert!(debug.edges.len() > before.edges.len());
        let (foreign, plan) = debug.edges.iter()
            .filter(|e| e.open && !before.edges.iter().any(|seen| seen.id == e.id))
            .find_map(|e| w.transport.quote_service_from_origin(&e.from, &e.to, &e.from,
                crate::transport::ModeSet::only(e.mode), 1, w.clock.snapshot().total_minutes, Traffic::Trade)
                .ok().map(|p| (e, p))).expect("distant operating segment");
        assert!(w.query_edge_detail(viewer, query, &foreign.id).unwrap().is_none());
        let id = w.transport.reserve_trade(plan).unwrap();
        assert_eq!(w.logistics_map_snapshot(viewer, query).unwrap(), before);
        assert_ne!(w.logistics_map_snapshot(ViewerScope::DebugGlobal, query).unwrap(), debug);
        w.transport.finish(id);
        let one = LogisticsQuery { good: Some(GOOD) };
        assert!(w.logistics_map_snapshot(viewer, one).unwrap().nodes.iter().any(|n| n.balance.is_some()));
    }

    #[test]
    fn logistics_backend_debug_includes_unmanaged_lots() {
        use super::super::logistics::{LogisticsQuery, ViewerScope};
        let b = WorldBootstrap::load().unwrap();
        let mut w = london_market(&b, false);
        let payer = w.balance().unwrap().account_id.to_owned();
        let account = w.ledger.default_account(OWNER).unwrap().account_id.to_owned();
        w.ledger.transfer("fixture:working-capital", &payer, &account, 500, w.clock.snapshot().total_minutes,
            "purchase", OWNER).unwrap();
        let query = LogisticsQuery { good: Some(GOOD) };
        let player = ViewerScope::Player { actor_id: &w.player };
        let visible = w.logistics_map_snapshot(player, query).unwrap();
        let global = w.logistics_map_snapshot(ViewerScope::DebugGlobal, query).unwrap();
        book_berlin(&mut w);
        let reservation = w.freight.lots[&1].dispatches[0].reservation_id;
        assert!(w.freight_for_reservation(reservation).is_none());
        let player = ViewerScope::Player { actor_id: &w.player };
        assert_eq!(w.logistics_map_snapshot(player, query).unwrap().flows, visible.flows);
        assert_ne!(w.logistics_map_snapshot(ViewerScope::DebugGlobal, query).unwrap().flows, global.flows);
    }

    #[test]
    fn logistics_backend_edge_reason_requires_visible_lane() {
        use super::super::logistics::{LogisticsQuery, LogisticsRestriction, ViewerScope};
        use crate::transport::{InterruptionCause,SegmentAvailability};
        let mut w=fixture(&WorldBootstrap::load().unwrap());
        let actor=w.player.clone();
        let scope=ViewerScope::Player {actor_id:&actor};
        let query=LogisticsQuery::default();
        let map=w.logistics_map_snapshot(scope,query).unwrap();
        let id=&map.edges.iter().find(|e|e.open).unwrap().id;
        let before=w.query_edge_detail(scope,query,id).unwrap().unwrap();
        for (cause,reason) in [(InterruptionCause::Blockade,LogisticsRestriction::Blockade),
            (InterruptionCause::BrokenBridge,LogisticsRestriction::BrokenBridge)] {
            w.apply_segment_availability(id,SegmentAvailability{open:false,capacity_units:0,cause:Some(cause)}).unwrap();
            let detail=w.query_edge_detail(scope,query,id).unwrap().unwrap();
            assert!(!detail.edge.open && detail.interruptions.contains(&reason));
            assert_eq!(detail.base_fare_centimes,before.base_fare_centimes);
            assert_eq!(detail.bilateral_tariff_bp,None);
            assert!(w.query_edge_detail(ViewerScope::Player{actor_id:"foreign"},query,id).is_err());
        }
    }

    #[test]
    fn logistics_backend_late_telegram_masks_merchant_refusals() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = manual_london_market(&bootstrap, wwo_character_core::Education::ReadingLessons);
        let actor = w.player.clone();
        let mut request = standing_request();
        let preview = w.preview_shipment(&actor, &request).unwrap();
        let destination = center(&w, TO);
        // Choose a station where the earlier Berlin bulletin has arrived,
        // but the one already in London is still in transit.
        let station = w.transport.network().nodes().find_map(|node| {
            let market = w.market_center_at(&node.id)?;
            let report = w.market_quote_snapshot(&market, &destination, GOOD)?;
            (report.observed_minute < preview.quote_minute).then(|| node.id.clone())
        }).expect("a real station with an older delivered Berlin quote");
        std::sync::Arc::make_mut(&mut w.player_origin).place_id = station.clone();
        assert_eq!(w.player_current_place(), Some(station.as_str()));
        let viewer = w.player_quote_center().unwrap();
        let old = w.market_quote_snapshot(&viewer, &destination, GOOD).unwrap();
        assert!(old.observed_minute < preview.quote_minute);
        request.minimum_margin_centimes = super::super::MAX_AMOUNT;
        assert!(matches!(w.standing_order_quote(&actor, &request, &mut None), Err(DenyReason::LowMargin)));
        assert_eq!(w.preview_shipment(&actor, &request), Err(DenyReason::NoPublishedQuote));
        request.minimum_margin_centimes = preview.request.minimum_margin_centimes;
        w.macro_economy.set_test_local_inventory(&destination, GOOD, 100_000.);
        assert!(matches!(w.standing_order_quote(&actor, &request, &mut None), Err(DenyReason::NoFundedDemand)));
        assert_eq!(w.preview_shipment(&actor, &request), Err(DenyReason::NoPublishedQuote));
        assert_eq!(w.submit_shipment(&actor, &preview).unwrap(), Err(DenyReason::NoPublishedQuote));
        assert!(w.freight.lots.is_empty());
    }

    #[test]
    fn logistics_backend_received_telegram_does_not_require_literacy() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = manual_london_market(&bootstrap, wwo_character_core::Education::HomeWork);
        let actor = w.player.clone();
        assert!(w.org_can_manage_standing_route(SHOP, &actor));
        assert!(!w.can_read_translated_records());
        let request = standing_request();
        let preview = w.preview_shipment(&actor, &request).unwrap();
        assert!(w.submit_shipment(&actor, &preview).unwrap().is_ok());
    }

    fn manual_london_market(b: &WorldBootstrap, education: wwo_character_core::Education) -> InitialWorld {
        use wwo_character_core::{Family, Prologue, Temperament, Youth};
        let mut w = b.create_at_with_prologue("british_isles_1900", FROM, Prologue {
            age: 20, family: Family::Ordinary, education,
            youth: Youth::Labor, temperament: Temperament::Practice,
        }, None).unwrap();
        w.accept_organization_partnership(SHOP).unwrap();
        advance(&mut w, 1440);
        assert!(w.has_partnership(w.organization(SHOP).unwrap()));
        assert!(w.org_can_operate(SHOP, &w.player));
        w.contribute_to_business(SHOP, 500).unwrap();
        prepare_london_quotes(w)
    }

    #[test]
    fn logistics_backend_single_shipment_requotes_and_books_once() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = manual_london_market(&bootstrap, wwo_character_core::Education::ReadingLessons);
        let actor = w.player.clone();
        let quote = w.preview_shipment(&actor, &standing_request()).unwrap();
        assert!(w.shipment_merchants(&actor, &quote.origin).unwrap().contains(&quote.request.organization));
        assert_eq!(w.shipment_merchants("not-the-player", &quote.origin), Err(DenyReason::Unauthorized));
        assert!(!quote.legs.is_empty());
        assert!(quote.premium_centimes > 0);
        assert_eq!(quote.payment_centimes,quote.purchase_centimes+quote.fare_centimes+quote.premium_centimes);
        assert_eq!(quote.required_centimes,quote.payment_centimes+quote.duty_centimes);
        assert_eq!(quote.gross_margin_centimes,quote.telegraph_value_centimes-quote.required_centimes);
        assert!(quote.expected_loss_centimes>0);
        assert_eq!(quote.expected_margin_centimes,quote.gross_margin_centimes-quote.expected_loss_centimes);
        assert!(quote.legs.windows(2).all(|pair| pair[0].2 == pair[1].1));
        let before = w.snapshot();
        let mut expired = quote.clone();
        expired.fare_centimes += 1;
        assert!(w.submit_shipment(&actor, &expired).is_err());
        let mut uninsured = quote.clone();
        uninsured.premium_centimes = 0;
        assert!(w.submit_shipment(&actor, &uninsured).is_err());
        assert_eq!(w.submit_shipment("not-the-player", &quote).unwrap(), Err(DenyReason::Unauthorized));
        assert_eq!(before, w.snapshot());
        let balance = cash(&w, OWNER);
        let available = w.ledger.default_account(OWNER).unwrap().available;
        let id = w.submit_shipment(&actor, &quote).unwrap().unwrap();
        let lot = &w.freight.lots[&id];
        assert!(matches!(&lot.state, FreightState::InTransit { destination, .. } if destination == TO));
        assert_eq!(lot.quantity_milli, quote.quantity_milli);
        let charges = w.freight_charges(id).unwrap();
        assert_eq!(charges.premium_centimes, quote.premium_centimes);
        assert_eq!(charges.held_duty_centimes, quote.duty_centimes);
        assert_eq!((charges.paid_duty_centimes,charges.refunded_centimes),(0,0));
        assert_eq!(cash(&w, OWNER), balance - quote.payment_centimes);
        assert_eq!(w.ledger.default_account(OWNER).unwrap().available, available - quote.required_centimes);
        assert!(w.standing_routes().next().is_none());
        let booked = w.snapshot();
        assert!(!matches!(w.submit_shipment(&actor, &quote), Ok(Ok(_))));
        assert_eq!(booked, w.snapshot());
        bootstrap.restore_native(serde_json::from_value(booked).unwrap()).unwrap();
    }

    #[test]
    fn logistics_backend_preview_refusals_are_read_only() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = manual_london_market(&bootstrap, wwo_character_core::Education::ReadingLessons);
        let actor = w.player.clone();
        let request = standing_request();
        let before = w.snapshot();
        assert_eq!(w.preview_shipment("not-the-player", &request), Err(DenyReason::Unauthorized));
        let preview = w.preview_shipment(&actor, &request).expect("funded physical quote");
        assert_eq!(preview.quantity_milli, request.quantity_milli);
        assert_eq!(before, w.snapshot(), "preview must not change serialized state");
        let opening_lots = before["freight"]["lots"].clone();
        drop(before);

        let recipient = center(&w, TO);
        let original = w.macro_economy.local[&recipient].goods[GOOD].inventory;
        w.macro_economy.set_test_local_inventory(&recipient, GOOD, 100_000.);
        let full = w.snapshot();
        assert_eq!(w.preview_shipment(&actor, &request), Err(DenyReason::NoFundedDemand));
        assert_eq!(w.snapshot(), full);
        drop(full);
        w.macro_economy.set_test_local_inventory(&recipient, GOOD, original);
        let mut covered = w.inbound_book();
        covered.all.insert((recipient.clone(), GOOD.into()), 100_000.);
        covered.soon.insert((recipient, GOOD.into()), 100_000.);
        assert!(matches!(w.standing_order_quote(&actor, &request, &mut Some(covered)),
            Err(DenyReason::NoFundedDemand)));
        assert_eq!(w.preview_shipment(&actor, &request).unwrap(), preview);

        let party = w.market_firm(&w.market_org_id(SHOP).unwrap()).unwrap();
        let balance = w.ledger.default_account(OWNER).unwrap().available;
        let protected = balance - preview.required_centimes + 1;
        w.ledger.reserve("test:one-short", &party.account, protected).unwrap();
        assert_eq!(w.preview_shipment(&actor, &request), Err(DenyReason::NoCash));
        w.ledger.release("test:one-short", protected).unwrap();
        w.ledger.reserve("test:standing-budget", &party.account, balance).unwrap();
        assert_eq!(w.preview_shipment(&actor, &request), Err(DenyReason::NoCash));
        w.ledger.release("test:standing-budget", balance).unwrap();
        let center = center(&w, FROM);
        let stock = w.macro_economy.local[&center].goods[GOOD].inventory;
        w.macro_economy.set_test_local_inventory(&center, GOOD, 0.);
        assert_eq!(w.preview_shipment(&actor, &request), Err(DenyReason::NoStock));
        w.macro_economy.set_test_local_inventory(&center, GOOD, stock);

        let mut unprofitable = request.clone();
        unprofitable.minimum_margin_centimes = super::super::MAX_AMOUNT;
        assert_eq!(w.preview_shipment(&actor, &unprofitable), Err(DenyReason::LowMargin));
        let uk = "organization:gov_british_isles_1900";
        w.apply_diplomatic_order(DiplomaticOrder {
            id: w.next_diplomatic_order_id(),
            issuer: uk.into(),
            counterparty: "organization:gov_german_empire".into(),
            decision: DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, until_day: None },
        }).unwrap();
        let embargoed = w.snapshot();
        assert_eq!(w.preview_shipment(&actor, &request), Err(DenyReason::Blocked));
        assert_eq!(w.snapshot(), embargoed);
        assert_eq!(embargoed["freight"]["lots"], opening_lots);
        let (cash, base) = w.ledger.cash_conservation();
        assert_eq!(cash, base);
    }

    #[test]
    fn logistics_backend_standing_remainder_stays_cash_only() {
        let mut b = WorldBootstrap::load().unwrap();
        b.residents.insert(b.opening_people["british_isles_1900"].id.clone(), 50_000);
        let mut w = fixture(&b);
        let actor = w.player.clone();
        let id = w.add_standing_route(&actor, standing_request()).unwrap();
        w.freight.standing.get_mut(&id).unwrap().last_attempt_day -= 1;
        w.settle_standing_routes().unwrap();
        let lot = w.freight.standing[&id].latest_lot.unwrap();
        assert!(w.cancel_standing_route(&actor, id));
        let reservation = w.freight.lots[&lot].dispatches[0].reservation_id;
        let arrival = w.transport.plan(reservation).unwrap().arrival_minute();
        let now = w.clock.snapshot().total_minutes;
        advance(&mut w, arrival - now - 1);
        let unit = w.market_unit_at(TO).unwrap().to_owned();
        let market = w.macro_economy.markets()[&unit].id.clone();
        let buyer = Ledger::market_account_id(&market);
        let target = center(&w, TO);
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(2400.);
        let other = w.ledger.market_cash(&market);
        if other > 0 { w.ledger.reserve("fixture:other", &buyer, other).unwrap(); }
        advance(&mut w, 1);
        assert_eq!(w.freight.lots[&lot].fills().len(), 1);
        if other > 0 { w.ledger.release("fixture:other", other).unwrap(); }

        let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let tomorrow = (arrival / 1440 + 1).max(2) * 1440;
        w.clock.advance_minutes(tomorrow - arrival).unwrap();
        w.transport.advance(tomorrow);
        let payer = w.balance().unwrap().account_id.to_owned();
        let clearing = w.ledger.default_account(CLEARING).unwrap().account_id.to_owned();
        w.ledger.transfer("fixture:producer-float", &payer, &clearing, 100, tomorrow, "purchase", &target).unwrap();
        w.macro_economy.local.get_mut(&target).unwrap().producer_cash = 100.;
        // Leave senior producer receipts and staple cash in the market.
        let free = w.spot_cash(&unit);
        if free > 0 { w.ledger.reserve("fixture:other", &buyer, free).unwrap(); }
        let due = w.macro_economy.spot_cash_shortfall(&unit, &w.ledger);
        if due > 0 { w.ledger.transfer("fixture:senior", &payer, &buyer, due, tomorrow, "purchase", &market).unwrap(); }
        assert_eq!(w.spot_cash(&unit), 0);
        assert_eq!(w.macro_economy.spot_cash_shortfall(&unit, &w.ledger), 0);
        assert_eq!(w.producer_float(&target), 100);
        let before = w.ledger.snapshot();
        w.try_arbitrage_sale(lot, &w.trade_policy()).unwrap();
        assert_eq!(w.freight.lots[&lot].fills().len(), 1);
        assert_eq!(w.macro_economy.local[&target].producer_cash, 100.);
        assert_eq!(w.ledger.snapshot(), before);
    }

    #[test]
    fn logistics_backend_manual_pause_preserves_route_and_native_history() {
        use crate::formal_save::{read_native_slot, write_native_slot};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = fixture(&bootstrap);
        let actor = w.player.clone();
        let id = w.add_standing_route(&actor, standing_request()).unwrap();
        let legacy = w.snapshot();
        assert!(legacy["freight"]["standing"][id.to_string()].get("manually_paused").is_none());
        let restored = bootstrap.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
        assert!(!restored.freight.standing[&id].manually_paused);
        drop(restored);
        assert_eq!(w.set_standing_route_paused("another", id, true), Err(DenyReason::Unauthorized));
        w.freight.standing.get_mut(&id).unwrap().last_attempt_day -= 1;
        let previous = w.freight.standing[&id].clone();
        w.set_standing_route_paused(&actor, id, true).unwrap();
        w.settle_standing_routes().unwrap();
        assert!(w.freight.lots.is_empty());
        w.set_standing_route_paused(&actor, id, false).unwrap();
        assert_eq!(w.freight.standing[&id], previous);
        w.settle_standing_routes().unwrap();
        let dispatched = w.freight.standing[&id].clone();
        assert!(dispatched.latest_lot.is_some());
        w.set_standing_route_paused(&actor, id, true).unwrap();
        let path = std::env::temp_dir().join(format!("wwo-standing-{}-{}.json", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        write_native_slot(&path, &w).unwrap();
        let restored = read_native_slot(&path, &bootstrap);
        std::fs::remove_file(&path).unwrap();
        let mut w = restored.unwrap();
        assert!(w.freight.standing[&id].manually_paused);
        w.set_standing_route_paused(&actor, id, false).unwrap();
        assert_eq!(w.freight.standing[&id], dispatched);
        w.settle_standing_routes().unwrap();
        assert_eq!(w.freight.lots.len(), 1);
    }

    #[test]
    fn allocation_standing_routes_share_one_charter_weight_across_destinations() -> io::Result<()> {
        use crate::formal_bootstrap::allocation::AllocationChange;
        let mut w = WorldBootstrap::load()?.create("british_isles_1900")?;
        let oil = "trade:kerosene";
        let paper = "trade:paper";
        let bids = [(oil,30,true),(oil,30,true),(paper,120,false)];
        assert_eq!(merchant_grants(&w.org_registry.allocation,SHOP,90,&bids), [30,0,60]);
        w.apply_allocation(SHOP,AllocationChange::Share(oil.into(),Some(1)))?;
        // Each commodity receives 45. The second exact lot cannot take
        // paper's share. Its unused 15 returns to the flexible bid.
        assert_eq!(merchant_grants(&w.org_registry.allocation,SHOP,90,&bids), [30,0,60]);
        assert_eq!(merchant_grants(&w.org_registry.allocation,SHOP,120,&bids), [30,30,60]);
        w.apply_allocation(SHOP,AllocationChange::Share(oil.into(),Some(3)))?;
        assert_eq!(merchant_grants(&w.org_registry.allocation,SHOP,80,&bids), [30,30,20]);
        let fixed = [(paper,50,true),(oil,50,true)];
        assert_eq!(merchant_grants(&w.org_registry.allocation,SHOP,50,&fixed), [0,50]);
        w.apply_player_allocation(SHOP,AllocationChange::Priority(paper.into(),Priority::First))?;
        assert_eq!(merchant_grants(&w.org_registry.allocation,SHOP,50,&fixed), [50,0]);
        let residual = [(paper,60,true),(paper,60,true),(oil,40,true)];
        assert_eq!(merchant_grants(&w.org_registry.allocation,SHOP,100,&residual), [60,0,40]);
        Ok(())
    }

    #[test]
    fn allocation_due_routes_respect_priority_and_frozen_cash_before_dispatch() -> io::Result<()> {
        use crate::formal_bootstrap::allocation::AllocationChange;
        let bootstrap = WorldBootstrap::load()?;
        let mut w = manual_london_market(&bootstrap, wwo_character_core::Education::ReadingLessons);
        let actor = w.player.clone();
        let mut first = standing_request();
        first.good = "paper".into();
        for (place, stock, price) in [(FROM,100_000.,120.25),(TO,0.,800.)] {
            let market = center(&w,place);
            w.macro_economy.set_test_local_inventory(&market,&first.good,stock);
            let node = w.macro_economy.local.get_mut(&market).unwrap();
            let row = node.goods.get_mut(&first.good).unwrap();
            row.set_price(price);
            row.demanded = 10.;
            node.input_orders.insert(first.good.clone(),10.);
        }
        publish_and_wait(&mut w,TO);
        let landed = |w:&mut InitialWorld, request:&ShipmentRequest| {
            w.standing_order_quote(&actor,request,&mut None).unwrap().1.landed().unwrap()
        };
        let paper = landed(&mut w,&first);
        let oil = landed(&mut w,&standing_request());
        let low = w.add_standing_route(&actor,first).unwrap();
        let high = w.add_standing_route(&actor,standing_request()).unwrap();
        w.apply_player_allocation(SHOP,AllocationChange::Priority("trade:paper".into(),Priority::Secondary))?;
        w.apply_player_allocation(SHOP,AllocationChange::Priority("trade:kerosene".into(),Priority::First))?;
        let account = w.ledger.default_account(OWNER).unwrap();
        let reserve = account.available - paper.max(oil);
        let account = account.account_id.to_owned();
        assert!(reserve > 0);
        w.ledger.reserve("test:unrelated",&account,reserve)?;
        let before = cash(&w,OWNER);
        for id in [low,high] { w.freight.standing.get_mut(&id).unwrap().last_attempt_day -= 1; }
        w.settle_standing_routes()?;
        assert!(w.freight.standing[&low].latest_lot.is_none());
        let id = w.freight.standing[&high].latest_lot.unwrap();
        assert_eq!(w.freight.lots[&id].quantity_milli,1000);
        assert_eq!(cash(&w,OWNER),before-oil);
        assert_eq!(w.ledger.default_account(OWNER).unwrap().available,paper.max(oil)-oil);
        assert_eq!(w.org_registry.allocation.last_served(SHOP,"trade:kerosene"),Some(w.clock.current_day()));
        w.validate_freight()?;
        w.validate_allocations()?;
        Ok(())
    }

    #[test]
    fn logistics_backend_standing_dispatch_and_automatic_pause() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = manual_london_market(&bootstrap, wwo_character_core::Education::ReadingLessons);
        let actor = w.player.clone();
        let request = standing_request();
        let preview = w.preview_shipment(&actor, &request).unwrap();
        let (_, quoted, _) = w.manual_shipment_quote(&actor, &request).unwrap();
        assert!(quoted.premium > 0);
        assert_eq!(preview.premium_centimes, quoted.premium);
        assert_eq!(preview.required_centimes, quoted.landed().unwrap());
        assert_eq!(preview.expected_loss_centimes,expected_loss(GOOD,quoted.terms.bid,&quoted.plan).unwrap().max(1));
        let opening_lots = w.freight.lots.len();
        let id = w.add_standing_route(&actor, request.clone()).unwrap();
        assert!(w.add_standing_route(&actor, request).is_err());
        let before = cash(&w, OWNER);
        let start = center(&w, FROM);
        let stock = w.macro_economy.local[&start].goods[GOOD].inventory;
        w.settle_standing_routes().unwrap();
        assert_eq!(w.standing_routes().next().unwrap().status, StandingRouteStatus::Ready);
        // Use the already-settled fixture's official D1 clock and an instruction
        // registered on D0, without advancing across a second auction here.
        w.freight.standing.get_mut(&id).unwrap().last_attempt_day -= 1;
        w.settle_standing_routes().unwrap();
        let standing = w.standing_routes().next().unwrap();
        assert_eq!(standing.status, StandingRouteStatus::Dispatched);
        let lot_id = standing.latest_lot.unwrap();
        let lot = &w.freight.lots[&lot_id];
        assert!(!w.autonomous_standing_cargo(lot), "a player's mandate stays manual");
        assert_eq!(lot.quantity_milli, preview.quantity_milli);
        assert!(matches!(&lot.state, FreightState::InTransit { destination, .. } if destination == TO));
        assert_eq!(w.macro_economy.local[&start].goods[GOOD].inventory, stock - 1.);
        assert_eq!(lot.marine_premium(&w.ledger), quoted.premium);
        let after = before - preview.purchase_centimes - preview.fare_centimes - quoted.premium;
        assert_eq!(after, before - preview.payment_centimes);
        assert_eq!(cash(&w, OWNER), after);
        w.validate_freight().unwrap();
        let mut invalid_actor = w.snapshot();
        invalid_actor["freight"]["standing"][id.to_string()]["actor_id"] = "unknown-actor".into();
        assert!(bootstrap.restore_native(serde_json::from_value(invalid_actor).unwrap()).is_err());
        let mut wrong_quantity = w.snapshot();
        wrong_quantity["freight"]["standing"][id.to_string()]["request"]["quantity_milli"] = 999.into();
        assert!(bootstrap.restore_native(serde_json::from_value(wrong_quantity).unwrap()).is_err());
        bootstrap.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        w.settle_standing_routes().unwrap();
        assert_eq!(w.freight.lots.len(), opening_lots + 1, "cannot dispatch twice on the same day");
        assert_eq!(cash(&w, OWNER), after);

        let party = w.market_firm(&w.market_org_id(SHOP).unwrap()).unwrap();
        let available = w.ledger.default_account(OWNER).unwrap().available;
        w.ledger.reserve("test:standing-pause", &party.account, available).unwrap();
        w.freight.standing.get_mut(&id).unwrap().last_attempt_day -= 1;
        w.settle_standing_routes().unwrap();
        let standing = w.standing_routes().next().unwrap();
        assert_eq!(standing.status, StandingRouteStatus::PausedNoCash);
        assert_eq!(standing.reason, Some(DenyReason::NoCash));
        assert_eq!(standing.latest_lot, Some(lot_id));
        assert_eq!(w.freight.lots.len(), opening_lots + 1);
        assert_eq!(cash(&w, OWNER), after);
        let (cash, base) = w.ledger.cash_conservation();
        assert_eq!(cash, base);

        w.ledger.release("test:standing-pause", available).unwrap();
        let mut paused = w.snapshot();
        bootstrap.restore_native(serde_json::from_value(paused.clone()).unwrap()).unwrap();
        paused["freight"]["standing"][id.to_string()]["latest_lot"] = serde_json::Value::Null;
        assert!(bootstrap.restore_native(serde_json::from_value(paused.clone()).unwrap()).is_err());
        paused["freight"]["standing"][id.to_string()]["request"]["quantity_milli"] = 999.into();
        assert!(bootstrap.restore_native(serde_json::from_value(paused).unwrap()).is_err());
    }

    #[test]
    #[ignore = "installed 331-market world, 90 autonomous days"]
    fn p491_formal_90_days() -> io::Result<()> {
        use std::{collections::BTreeSet, env, fs::File, io::Write, path::PathBuf};
        let root = PathBuf::from(env::var_os("WWO_FORMAL_MAP_DATA").unwrap());
        let out = PathBuf::from(env::var_os("WWO_491_OUT").unwrap());
        let mut w = WorldBootstrap::load_from(&root)?.create("united_states_1900")?;
        let mut daily = File::create(out.join("daily.csv"))?;
        let mut sales = File::create(out.join("sales.csv"))?;
        let mut spread = File::create(out.join("spread.csv"))?;
        writeln!(daily, "day,markets,cash,authorized,delta,purchases,sales,in_transit,awaiting,interrupted")?;
        writeln!(sales, "day,id,merchant,origin,destination,good,milli,purchase,freight,supplement,tax,revenue,net")?;
        writeln!(spread, "day,good,p10,p50,p90")?;
        // Keep cumulative IDs outside the world: old paid lots retire during the run.
        let mut bought = BTreeSet::new();
        let mut sold = BTreeSet::new();
        for day in 1..=90 {
            for _ in 0..96 { w.advance_migrated_domains(15, &BTreeMap::new())?; }
            let markets = w.macro_economy.local.len();
            assert_eq!(markets, 331);
            assert_eq!(w.clock.current_day(), day);
            let (money, base) = w.ledger.cash_conservation();
            let (start, paid) = (bought.len(), sold.len());
            let (mut moving, mut waiting, mut stopped) = (0, 0, 0);
            for (&id, lot) in &w.freight.lots {
                if lot.arbitrage.is_none() { continue; }
                bought.insert(id);
                match &lot.state {
                    FreightState::Sold { destination, revenue_centimes, net_centimes } if sold.insert(id) => {
                        let extra = w.ledger.payment(&format!("spot-freight:{id}")).map_or(0, |p| p.amount);
                        writeln!(sales, "{day},{id},{},{},{destination},{},{},{},{},{extra},{},{revenue_centimes},{net_centimes}",
                            lot.owner, lot.origin, lot.good, lot.quantity_milli, lot.purchase_centimes,
                            lot.freight_centimes, lot.merchant_tax(&w.ledger)?)?;
                    }
                    FreightState::InTransit { .. } => moving += 1,
                    FreightState::Delivered { .. } => waiting += 1,
                    FreightState::Interrupted { .. } => stopped += 1,
                    _ => {}
                }
            }
            writeln!(daily, "{day},{markets},{money},{base},{},{},{},{moving},{waiting},{stopped}",
                money - base, bought.len() - start, sold.len() - paid)?;
            for good in ["wheat", "rice", "sugar", "coal", "steel", "kerosene"] {
                let mut prices = w.macro_economy.local.values().map(|m| m.goods[good].unit_price()).collect::<Vec<_>>();
                prices.sort_unstable_by(f64::total_cmp);
                let p = |n: usize| prices[(markets - 1) * n / 100];
                writeln!(spread, "{day},{good},{},{},{}", p(10), p(50), p(90))?;
            }
            eprintln!("D{day} markets={markets} cash_delta={} purchased={} sold={}", money - base, bought.len(), sold.len());
            assert_eq!(money, base);
        }
        Ok(())
    }

    fn offer(w: &mut InitialWorld, cash: i64) -> Order {
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        w.arbitrage_offer(owner, carrier, GOOD, cash, &w.trade_policy(),
            &BTreeMap::new(), &BTreeMap::new()).unwrap()
    }

    #[test]
    fn p494_manager_payroll_uses_funded_contract_and_survives_reload() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("british_isles_1900").unwrap();
        let manager = w.organization(SHOP).unwrap().principal().unwrap().to_owned();
        assert_eq!(w.work.merchant_manager(OWNER), Some(manager.as_str()));
        let job = w.work.contract(&w.work_opening, &manager).unwrap();
        assert_eq!(job.employer, OWNER);
        let amount = job.hours * job.wage_per_hour;
        let payment = format!("work:1:{manager}:{}", job.id);
        w.accept_organization_partnership(SHOP).unwrap();
        w.contribute_to_business(SHOP, 500).unwrap();
        w.book_merchant_managers().unwrap();
        advance(&mut w, 1440);
        let mut w = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let transaction = format!("r1:wage:{payment}:0");
        assert!(w.ledger.payment(&transaction).is_none());
        advance(&mut w, 1440);
        assert!(w.ledger.has_payment(&transaction, w.ledger.default_account(OWNER).unwrap().account_id,
            w.ledger.default_account(&manager).unwrap().account_id, amount, "wage", &payment));
        assert!(w.person_livelihood(&manager).unwrap().last_day.unwrap().food_received_milli > 0);
        assert_eq!(w.current_place(&manager), Some(FROM));
    }

    #[test]
    fn p494_vacant_merchant_trades_without_appointing_a_resident() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = london_market(&b, false);
        let payer = w.balance().unwrap().account_id.to_owned();
        let account = w.ledger.default_account(OWNER).unwrap().account_id.to_owned();
        w.ledger.transfer("fixture:working-capital", &payer, &account, 500, w.clock.snapshot().total_minutes,
            "purchase", OWNER).unwrap();
        check_succession(&b, w, false);
    }

    #[test]
    fn p494_present_partner_precedes_deputy() {
        let b = WorldBootstrap::load().unwrap();
        check_succession(&b, fixture(&b), true);
    }

    fn check_diverted_instruction(b: &WorldBootstrap, mut w: InitialWorld) {
        let request = standing_request();
        let route = w.register_route_instruction(SHOP, request.clone(), true).unwrap();
        let (owner, mut order, _) = w.quote_org_standing_order(&request, &mut None).unwrap();
        // Use the same published purchase, but reserve a departure one
        // minute later so the whole unused fare remains at the platform.
        let now = w.clock.snapshot().total_minutes;
        let policy = w.bilateral_trade_rules();
        let modes = policy.modes_for_good(&owner.station, TO, None, GOOD).unwrap();
        let plan = w.transport.quote_service_from_origin(FROM, TO, FROM, modes,
            order.plan.load_units(), now + 1, Traffic::PlayerFreight).unwrap();
        order.plan = w.macro_economy.quote_pooled_sea(&w.transport, plan, Traffic::PlayerFreight, i64::MAX).unwrap();
        order.terms.standing_route = Some(route);
        order.terms.standing_owner = Some(w.freight.standing[&route].owner.clone());
        order.terms.origin = Some(SpotOrigin::AutonomousCash);
        let cash = w.ledger.cash_conservation();
        let id = w.book_consignment(&owner, order).unwrap().unwrap();
        let instruction = w.freight.standing.get_mut(&route).unwrap();
        instruction.latest_lot = Some(id);
        instruction.status = StandingRouteStatus::Dispatched;
        let ticket = w.freight.lots[&id].dispatches[0].reservation_id;
        w.transport.stop(ticket).unwrap();
        w.settle_freight().unwrap();
        assert!(matches!(w.freight.lots[&id].state, FreightState::Interrupted { .. }));
        assert!(w.freight.lots[&id].arbitrage_hold().is_none());
        assert_eq!(w.freight.lots[&id].freight_centimes, 0);
        let stock = center(&w, FROM);
        let inventory = w.macro_economy.local[&stock].goods[GOOD].inventory;
        let before = w.ledger.snapshot();
        w.freight.standing.get_mut(&route).unwrap().manually_paused = true;
        assert!(!w.settle_diverted_cargo(&policy).unwrap());
        w.freight.standing.get_mut(&route).unwrap().manually_paused = false;
        assert_eq!(w.ledger.snapshot(), before);
        // The alternate replay has no spendable freight budget. It can only
        // sell against a genuine local cash bid at the actual stopping point.
        {
            let mut local = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
            let free = local.ledger.default_account(OWNER).unwrap().available;
            local.ledger.reserve("test:standing-fare", &owner.party.account, free).unwrap();
            let lot = &local.freight.lots[&id];
            let stop = lot.sale_place().unwrap().to_owned();
            let unit = local.market_unit_at(&stop).unwrap();
            let bid = local.lot_sale_quote(lot, &policy).ok()
                .filter(|(_, value, _)| *value <= local.spot_cash(unit));
            assert!(!local.settle_diverted_cargo(&policy).unwrap());
            let lot = &local.freight.lots[&id];
            assert_eq!(lot.dispatches.len(), 1);
            if let Some((_, amount, _)) = bid {
                assert!(matches!(&lot.state, FreightState::Sold { destination, revenue_centimes, .. }
                    if destination == &stop && *revenue_centimes == amount));
                assert!(!local.freight.standing.contains_key(&route));
            } else {
                assert_eq!(lot.sale_place().unwrap(), stop.as_str());
                assert_eq!(lot.quantity_milli, request.quantity_milli);
            }
            local.ledger.release("test:standing-fare", free).unwrap();
            assert_eq!(local.ledger.cash_conservation(), cash);
            local.validate_freight().unwrap();
        }
        w.clock.advance_minutes(1).unwrap();
        w.advance_paid_transport(now + 1);
        assert!(w.settle_diverted_cargo(&policy).unwrap());
        let lot = &w.freight.lots[&id];
        assert_eq!(lot.dispatches.len(), 2);
        assert_ne!(ticket, lot.dispatches[1].reservation_id);
        assert!(lot.freight_centimes <= lot.dispatches[0].refund_centimes);
        assert_eq!(lot.quantity_milli, request.quantity_milli);
        assert_eq!(w.macro_economy.local[&stock].goods[GOOD].inventory, inventory);
        let after = w.ledger.snapshot();
        assert!(!w.settle_diverted_cargo(&policy).unwrap());
        assert_eq!(w.ledger.snapshot(), after);
        assert_eq!(w.ledger.cash_conservation(), cash);
        w.validate_freight().unwrap();
    }

    fn check_succession(b: &WorldBootstrap, mut w: InitialWorld, partner: bool) {
        let id = w.market_org_id(SHOP).unwrap();
        let founder = w.organization(SHOP).unwrap().principal().unwrap().to_owned();
        let character = crate::formal_character::political_death(&w.player, &w.identities, w.character.day,
            &w.character, &founder, "merchant succession").unwrap();
        w.settle_person_death(&founder, w.clock.snapshot().total_minutes).unwrap();
        w.character = character;
        w.settle_will_succession().unwrap();
        assert_eq!(w.current_place(&founder), None);
        let cash = w.ledger.cash_conservation();
        let office = w.org_registry.office(&id).unwrap().clone();
        assert_eq!(w.work.merchant_manager(OWNER), None);
        let first_new = w.freight.next_id().unwrap();
        if !partner {
            check_diverted_instruction(b, b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap());
        }
        w.settle_trade_arbitrage().unwrap();
        assert_eq!(w.org_registry.office(&id), Some(&office));
        let next = w.merchant_operator(w.organization(SHOP).unwrap()).unwrap();
        assert_ne!(next, founder);
        if partner {
            assert_eq!(next, w.player);
            assert_eq!(w.current_place(next), Some(FROM));
            assert!(w.org_can_operate(SHOP, next));
        } else {
            assert_eq!(next, SHOP);
            assert_eq!(w.organization(SHOP).unwrap().place, FROM);
            assert!(office.effective().is_none());
            assert!(!w.org_can_operate(SHOP, next));
            assert!(!w.org_can_operate(SHOP, &w.player));
        }
        assert_ne!(w.estate_owner(&founder), next);
        assert_eq!(w.work.merchant_manager(OWNER), None);
        let booked = w.arbitrage_lots().find(|lot| lot.owner == OWNER && lot.id >= first_new).unwrap();
        assert!(booked.quantity_milli > 0 && booked.purchase_centimes > 0);
        let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let retained = &restored.freight.lots[&booked.id];
        assert_eq!(retained.owner, OWNER);
        assert_eq!(retained.quantity_milli, booked.quantity_milli);
        assert_eq!(retained.purchase_centimes, booked.purchase_centimes);
        assert_eq!(restored.ledger.snapshot(), w.ledger.snapshot());
        assert_eq!(restored.org_registry.office(&id), Some(&office));
        assert_eq!(restored.work.merchant_manager(OWNER), w.work.merchant_manager(OWNER));
        assert_eq!(restored.merchant_operator(restored.organization(SHOP).unwrap()), Some(next));
        assert_eq!(restored.org_can_operate(SHOP, next), partner);
        assert_eq!(restored.ledger.cash_conservation(), cash);
    }

    #[test]
    fn p496b_coke_merchants_can_load_only_the_shared_wholesale_surplus() {
        // One coke market with 8 t on the shelf and another 6 t produced this
        // shift, against a real 5 t/day order book: leave 4 t for the next
        // two shifts, even when the dealer receives no wholesale discount.
        let (spot, discounted) = merchant_export_reserves("coke", true, 5., 6., 7.);
        assert_eq!((8. - spot, 8. - discounted), (4., 4.));
        // With the ovens off, the same stock cannot be sold at either price.
        let (spot, discounted) = merchant_export_reserves("coke", true, 5., 0., 7.);
        assert!(8. <= spot && 8. <= discounted);
        // Opening has no settled replacement output; other goods keep their
        // established merchant reserve.
        assert_eq!(merchant_export_reserves("coke", false, 5., 6., 7.).0, 10.);
        assert_eq!(merchant_export_reserves("steel", true, 5., 3., 7.), (10., 20.));
    }

    #[test]
    fn p492_merchant_scan_includes_configured_bulk_lines() {
        let mut w = WorldBootstrap::load().unwrap().create("british_isles_1900").unwrap();
        advance(&mut w, 1440);
        let shops = w.freight_merchants();
        for (city, lines) in [
            ("london", &["kerosene", "wheat", "sugar"][..]),
            ("berlin", &["paper", "steel"][..]),
            ("st_petersburg", &["flour", "wheat"][..]),
            ("tokyo", &["fish", "rice", "sugar"][..]),
        ] {
            let owner = shops.iter().find(|m| m.place == format!("place:{city}")).unwrap();
            for &good in lines.iter().chain(&["paper", "soap", "kerosene", "preserved_food",
                "salt", "clothing", "steel", "coal", "cement", "lumber"]) {
                assert_eq!(owner.goods.iter().filter(|id| *id == good).count(), 1, "{city} {good}");
                assert!(w.macro_economy.freight_terms(good).is_some());
            }
        }
    }

    #[test]
    fn p491_one_time_opening_draw_includes_the_merchants_duty() {
        let mut b = WorldBootstrap::load().unwrap();
        b.residents.insert(b.opening_people["british_isles_1900"].id.clone(), 10_000);
        let mut w = london_market(&b, false);
        // Isolate the opening draw from prior counter fees and carrier receipts.
        // Use the scenario's untraded accounts with the fixture's published prices.
        // The dealer's cash and its note book must come from the same close.
        let opening = b.create("british_isles_1900").unwrap();
        w.ledger = opening.ledger;
        w.finance = opening.finance;
        let market = &w.macro_economy.markets()[w.market_unit_at(TO).unwrap()].id;
        let payer = w.balance().unwrap().account_id.to_owned();
        w.ledger.ensure_market_seller(market).unwrap();
        w.ledger.transfer("fixture:buyer", &payer, &Ledger::market_account_id(market),
            4000, w.clock.snapshot().total_minutes, "purchase", market).unwrap();
        assert!(w.work_opening.unfunded_regional_shop(OWNER, &w.ledger));
        let before = w.ledger.cash_conservation();
        w.clock.advance_minutes(1440).unwrap();
        let now = w.clock.snapshot().total_minutes;
        w.transport.advance(now);
        let stock = center(&w, FROM);
        let payer = w.balance().unwrap().account_id.to_owned();
        let clearing = w.ledger.default_account(CLEARING).unwrap().account_id.to_owned();
        w.ledger.transfer("fixture:producer", &payer, &clearing, 1000, now, "purchase", &stock).unwrap();
        w.macro_economy.local.get_mut(&stock).unwrap().producer_cash += 1000.;
        let available = w.producer_float(&stock);
        let order = offer(&mut w, available);
        let funded = order.ask.amount_centimes + order.plan.fare_centimes() + order.terms.duty_total().unwrap();
        assert_eq!(order.funding.capital, funded);
        assert_eq!(order.plan.load_units(), 1);
        let owner = w.freight_merchants().into_iter().find(|m| m.party.firm == OWNER).unwrap();
        // A declined invoice must not consume the opening advance or the duty.
        let mut short = offer(&mut w, available);
        short.funding.capital -= 1;
        let opening = w.ledger.snapshot();
        let float = w.macro_economy.local[&stock].producer_cash;
        assert!(w.book_arbitrage(&owner, short).is_err());
        assert_eq!(opening, w.ledger.snapshot());
        assert_eq!(float, w.macro_economy.local[&stock].producer_cash);
        w.validate_banknotes().unwrap();
        assert!(w.book_arbitrage(&owner, order).unwrap());
        assert!(w.ledger.has_payment(&format!("merchant-opening:{OWNER}"), &clearing, &owner.party.account,
            funded, "employer_reserve", &stock));
        assert!(!w.work_opening.unfunded_regional_shop(OWNER, &w.ledger));
        assert_eq!(before, w.ledger.cash_conservation());
    }

    #[test]
    fn batch2_unmeasured_channel_shipping_cannot_reserve_or_debit() -> io::Result<()> {
        let mut w=fixture(&WorldBootstrap::load()?);
        let owner=w.freight_merchants().into_iter().find(|m|m.party.firm==OWNER).unwrap();
        let cash=cash(&w,OWNER);
        let mut a=offer(&mut w,cash);
        a.plan=a.plan.with_carrier_account(w.ledger.default_account("firm:cunard").unwrap().account_id);
        let err=w.marine_manifest(&a.plan,&a.good,a.quantity).err().expect("no nautical track for this historic connection");
        assert_eq!(err.to_string(),"缺少实测航路。");
        let before=w.ledger.snapshot();
        let reservations=w.transport.reservation_ids().collect::<Vec<_>>();
        assert!(!w.book_arbitrage(&owner,a)?);
        assert_eq!(w.ledger.snapshot(),before);
        assert_eq!(w.transport.reservation_ids().collect::<Vec<_>>(),reservations);
        Ok(())
    }

    #[test]
    fn batch2_merchant_booking_tenders_shipowner_bunker_atomically() -> io::Result<()> {
        let mut b = WorldBootstrap::load()?;
        let investor="person:formal_generated_country_fra_0001";
        *b.residents.get_mut(investor).unwrap()=1_000_000;
        let mut w = b.create("empire_of_japan")?;
        let carrier=w.ledger.default_account("firm:nippon_yusen").unwrap().account_id.to_owned();
        let payer=w.ledger.default_account(investor).unwrap().account_id.to_owned();
        let party=w.market_firm_by_alias("firm:opening_tokyo_merchant")?;
        let from=w.last_station().to_owned();
        let to="area:qing_empire";
        let unit=w.market_unit_at(&from).unwrap().to_owned();
        let target=w.market_unit_at(to).unwrap().to_owned();
        let stock=w.stock_center(&unit,&from);
        let destination=w.stock_center(&target,to);
        let buyer_market=w.macro_economy.markets()[&target].id.clone();
        w.ledger.ensure_market_seller(&buyer_market)?;
        for (i,account) in [&carrier,&party.account,&Ledger::market_account_id(&buyer_market)].into_iter().enumerate() {
            w.ledger.transfer(&format!("test:marine-capital:{i}"),&payer,account,100_000,0,"purchase",&stock)?;
        }
        let owner=Merchant {party,place:from.clone(),station:w.transport.network().routing_node(&from).unwrap().into(),goods:vec!["tea".into()]};
        // Use an existing priced and surveyed coastwise service, not a fabricated segment.
        let good="tea";
        let ask=w.quote_stock(good,1000)?.unit_centimes;
        let sample=w.buy_freight(good,1000,ask)?;
        let operator="firm:nippon_yusen";
        super::super::marine_propulsion::commission_compound_test_ship(&mut w, operator)?;
        let plan=w.quote_freight(sample,to,crate::transport::ModeSet::ALL)?.with_carrier_account(&carrier);
        let bid=250;
        let order=|world:&mut InitialWorld| -> io::Result<Order> {
            let invoice=world.macro_economy.retail_quote(&unit,&stock,good,1000,ask)?;
            let premium=world.named_cover_premium(&plan,good,invoice.amount_centimes);
            Ok(Order{merchant:owner.party.org.clone(),good:good.into(),quantity:1000,premium,
                terms:Consignment{origin:None,ticks:ask*PRICE_SCALE,bid,standing_route:None,standing_owner:None,
                    duties:Some(vec![]),fills:vec![],sea_discount_pending:false},
                ask:invoice,plan:plan.clone(),profit:1,
                funding:Funding{supplier:BackgroundPool{stock:stock.clone(),unit:unit.clone()},
                    customer:BackgroundPool{stock:destination.clone(),unit:target.clone()},
                    capital:0,restock:0,posted:bid}})
        };
        assert!(w.spot_cash(&target)>=bid);
        let a=order(&mut w)?;
        let bunker=w.marine_manifest(&a.plan,&a.good,a.quantity)?.expect("charted named coastal leg");
        assert_eq!(bunker.owner,operator);
        assert_eq!(bunker.good,"coal");
        let port = bunker.center;
        let market = w.macro_economy.markets()[&bunker.unit].id.clone();
        let store = a.funding.supplier.stock.clone();
        let coal = bunker.fuel_kg;
        assert!(coal > 0);
        w.macro_economy.set_test_local_inventory(&port,"coal",0.);
        let ledger = w.ledger.snapshot();
        let freight_count = w.freight.lots.len();
        let reservations = w.transport.reservation_ids().collect::<Vec<_>>();
        let cargo = w.macro_economy.local[&store].goods[good].inventory;
        assert!(!w.book_arbitrage(&owner,a)?);
        assert_eq!(w.ledger.snapshot(),ledger);
        assert_eq!(w.freight.lots.len(),freight_count);
        assert_eq!(w.transport.reservation_ids().collect::<Vec<_>>(),reservations);
        assert_eq!(w.macro_economy.local[&store].goods[good].inventory,cargo);
        w.macro_economy.set_test_local_inventory(&port,"coal",coal as f64/1000.+10.);
        let cost=w.macro_economy.construction_input_quote(&bunker.unit,&port,"coal",coal)?;
        let funds=cash(&w,operator);
        let totals=w.ledger.cash_conservation();
        let a = order(&mut w)?;
        let quantity = a.quantity;
        let merchant_cash = cash(&w,&owner.party.firm);
        let premium = a.premium;
        let outlay = a.ask.amount_centimes + a.plan.fare_centimes() + premium;
        let id = w.freight.next_id()?;
        assert!(w.book_arbitrage(&owner,a)?);
        assert_eq!(cash(&w,&owner.party.firm),merchant_cash-outlay);
        assert_eq!(w.freight.lots[&id].marine_premium(&w.ledger),premium);
        let ticket = w.freight.lots[&id].dispatches[0].reservation_id;
        assert!(w.ledger.has_payment(&format!("marine_bunker:{ticket}"),&carrier,
            &Ledger::market_account_id(&market),cost,"goods","coal"));
        assert_eq!(cash(&w,operator),funds-cost);
        assert_eq!(w.ledger.cash_conservation(),totals);
        assert_eq!(w.macro_economy.local[&store].goods[good].inventory,cargo-quantity as f64/1000.);
        assert!((w.macro_economy.local[&port].goods["coal"].inventory-10.).abs()<1e-12);
        Ok(())
    }

    #[test]
    fn p491_tax_inclusive_offer_and_affordable_purchase() {
        use crate::formal_bootstrap::bulk_trade::tests::three_continent_markets;
        let b = three_continent_markets(&[
            (531, FROM, "administrative_region:gb_historic_surrey", "british_isles_1900", 2),
        ]);
        let mut w = fixture(&b);
        // The archived London district has no opening controller. Exercise
        // a defined foreign exporter, since unassigned trade carries no duty.
        let origin = w.administrative_opening.places[FROM];
        std::sync::Arc::make_mut(&mut w.administrative_state).set_control(
            origin, "organization:gov_british_isles_1900", crate::administrative::Occupation::Unoccupied,
        );
        let owner = w.freight_merchants().into_iter().find(|m| m.party.firm == OWNER).unwrap();
        let cash = w.ledger.default_account(OWNER).unwrap().available;
        let full = offer(&mut w, cash);
        let tax = full.terms.duty_total().unwrap();
        assert!(tax > 0, "untaxed bid {} for {} milli", full.terms.bid, full.quantity);
        assert!(full.premium > 0);
        let cost = full.ask.amount_centimes + full.plan.fare_centimes() + full.premium + tax;
        assert_eq!(cost, full.landed().unwrap());
        assert_eq!(full.profit, full.terms.bid - cost - expected_loss(GOOD, full.terms.bid, &full.plan).unwrap().max(1));
        let budget = cost - tax;
        w.ledger.reserve("fixture:protected", &owner.party.account, cash - budget).unwrap();
        let smaller = offer(&mut w, budget);
        assert!(smaller.quantity < full.quantity && smaller.profit > 0);
        let duty = smaller.terms.duty_total().unwrap();
        let premium = smaller.premium;
        let amount = smaller.ask.amount_centimes + smaller.plan.fare_centimes() + premium + duty;
        assert!(premium > 0 && duty > 0);
        assert_eq!(amount, smaller.landed().unwrap());
        assert!(amount <= budget);
        let qty = smaller.quantity;
        let id = w.freight.next_id().unwrap();
        let before = w.ledger.default_account(OWNER).unwrap().cash;
        let supply = w.ledger.cash_conservation();
        assert!(w.book_arbitrage(&owner, smaller).unwrap());
        assert_eq!(w.freight.lots[&id].quantity_milli, qty);
        assert_eq!(w.freight.lots[&id].marine_premium(&w.ledger), premium);
        assert_eq!(w.ledger.held_import_duty(&format!("freight-lot:{id}"), &owner.party.account).unwrap(), duty);
        assert_eq!(w.ledger.default_account(OWNER).unwrap().cash, before - (amount - duty));
        assert_eq!(w.ledger.default_account(OWNER).unwrap().available, budget - amount);
        assert_eq!(w.ledger.cash_conservation(), supply);
        w.validate_freight().unwrap();
    }

    #[test]
    fn p491_hundred_tonnes_shrinks_to_eighty_including_fare_and_customs() {
        let qty = largest_fitting(1, 100_000, |q| {
            let purchase = (q * 1000 + 999) / 1000;
            let fare = (q + 999) / 1000 * 50;
            let tax = q * 100 / 1000;
            (purchase + fare + tax <= 80 * 1150).then_some(q)
        });
        assert_eq!(qty, Some(80_000));
    }

    fn book_berlin(w: &mut InitialWorld) -> u64 {
        let owner = w.freight_merchants().into_iter().find(|m| m.party.firm == OWNER).unwrap();
        let order = offer(w, w.ledger.default_account(OWNER).unwrap().available);
        let id = w.freight.next_id().unwrap();
        assert!(w.book_arbitrage(&owner, order).unwrap());
        id
    }

    #[test]
    fn p491_congestion_in_transit_is_paid_to_the_carrier() {
        let mut w = fixture(&WorldBootstrap::load().unwrap());
        let supply = w.ledger.cash_conservation();
        let before = cash(&w, OWNER);
        let carrier = cash(&w, CARRIER);
        book_berlin(&mut w);
        let dispatch = &w.freight.lots[&1].dispatches[0];
        let plan = w.transport.plan(dispatch.reservation_id).unwrap();
        let arrival = plan.arrival_minute();
        let load = w.transport.route_load_limit(plan.route(), Traffic::PlayerFreight);
        let policy = w.trade_policy();
        let modes = policy.modes(&dispatch.from, &dispatch.to, None).unwrap();
        let fare = dispatch.fare_centimes;
        // Concurrent shipments occupy the next service after our original departure.
        let busy = w.transport.quote_service_from_origin(FROM, TO, FROM, modes, load, arrival,
            Traffic::PlayerFreight).unwrap();
        let booking = w.transport.reserve_freight(busy).unwrap();
        w.clock.advance_minutes(arrival - w.clock.snapshot().total_minutes).unwrap();
        w.transport.advance(arrival);
        let extra = w.freight_supplement(1, &policy);
        assert!(extra > 0, "congestion did not raise the tariff");
        w.settle_freight().unwrap();
        w.transport.finish(booking);
        let lot = &w.freight.lots[&1];
        let FreightState::Sold { net_centimes, .. } = lot.state else { panic!("sale pending") };
        assert_eq!(lot.freight_centimes, fare + extra);
        assert_eq!(cash(&w, CARRIER) - carrier, fare + extra);
        assert_eq!(cash(&w, OWNER) - before, net_centimes);
        assert_eq!(w.ledger.cash_conservation(), supply);
        w.validate_freight().unwrap();
    }

    fn check_berlin_sale(w: &InitialWorld, id: u64, premium: i64, tax: i64) -> (i64, i64) {
        let lot = &w.freight.lots[&id];
        let FreightState::Sold { revenue_centimes, net_centimes, ref destination } = lot.state
            else { panic!("sale pending: {lot:?}") };
        assert_eq!(destination, TO);
        let payer = w.ledger.default_account(OWNER).unwrap().account_id;
        let unit = w.market_unit_at(TO).unwrap();
        let buyer = Ledger::market_account_id(&w.macro_economy.markets()[unit].id);
        let reference = lot.sale_reference(TO, w.transport.network());
        assert!(w.ledger.has_payment(&format!("sale:{reference}"), &buyer, payer,
            revenue_centimes, "freight_sale", &reference));
        let voucher = format!("freight-lot:{id}");
        assert_eq!(w.ledger.held_import_duty(&voucher, payer).unwrap(), 0);
        assert_eq!(w.ledger.held_destination_order(&voucher, &buyer).unwrap(), 0);
        assert_eq!(lot.merchant_tax(&w.ledger).unwrap(), tax);
        for (i,(government,amount)) in lot.arbitrage.as_ref().unwrap().duties.as_ref().unwrap().iter().enumerate() {
            assert!(w.ledger.has_payment(&format!("arrival-duty:{voucher}:{i}"), payer,
                &format!("account:treasury:{government}"), *amount, "import_duty", unit));
        }
        assert_eq!(lot.marine_premium(&w.ledger), premium);
        let supplement = w.ledger.payment(&format!("spot-freight:{id}")).map_or(0, |p| p.amount);
        let mut freight = supplement;
        for leg in &lot.dispatches {
            let refund = w.ledger.payment(&format!("transport:refund:{}",leg.reservation_id)).map_or(0, |p| p.amount);
            assert_eq!(refund, leg.refund_centimes);
            freight += leg.posted_fare(&w.ledger,payer).unwrap() - refund;
        }
        assert_eq!(lot.freight_centimes, freight);
        assert_eq!(net_centimes, revenue_centimes - lot.purchase_centimes - freight - tax - premium);
        (revenue_centimes, net_centimes)
    }

    fn settle_at(price: f64, gain: bool) {
        let mut w = fixture(&WorldBootstrap::load().unwrap());
        let before = cash(&w, OWNER);
        let supply = w.ledger.cash_conservation();
        let id = book_berlin(&mut w);
        let lot = &w.freight.lots[&id];
        let premium = lot.marine_premium(&w.ledger);
        assert!(premium > 0);
        let tax = lot.arbitrage.as_ref().unwrap().duty_total().unwrap();
        let qty = lot.quantity_milli;
        let arrival = w.transport.plan(lot.dispatches[0].reservation_id).unwrap().arrival_minute();
        let target = center(&w, TO);
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(price);
        w.macro_economy.set_test_local_inventory(&target, GOOD, 0.);
        w.clock.advance_minutes(arrival - w.clock.snapshot().total_minutes).unwrap();
        w.advance_paid_transport(arrival);
        let value = w.freight_bid_at(w.market_unit_at(TO).unwrap(), &target, GOOD, qty).unwrap().amount_centimes;
        // Observe the ordinary first phase of settle_freight before the sale
        // can extinguish its bill. The second offer must not issue it again.
        let drawer = w.ledger.default_account(OWNER).unwrap().account_id.to_owned();
        let reference = format!("ocean-bill:{id}");
        let advance = format!("{reference}:advance");
        assert!(w.ledger.payment(&advance).is_none());
        let booked = cash(&w, OWNER);
        w.fund_departed_consignment_bills().unwrap();
        let bills = |world: &InitialWorld| {
            let mut credit = serde_json::to_value(&world.finance.private_credit).unwrap();
            credit["sea_bills"]["live"].take()
        };
        let opened = bills(&w);
        let bill = &opened[id.to_string()];
        assert_eq!(bill["drawer"], OWNER);
        let bank = w.finance.private_credit.banks[bill["bank"].as_str().unwrap()].account.clone();
        let principal = bill["principal"].as_i64().unwrap();
        let charge = bill["charge"].as_i64().unwrap();
        assert!(principal > 0 && charge > 0);
        assert!(w.ledger.has_payment(&advance,&bank,&drawer,principal,"loan_issue",&reference));
        assert_eq!(cash(&w, OWNER), booked + principal);
        let receipts = w.ledger.ocean_bill_receipts(&bank);
        w.settle_freight().unwrap();
        let (revenue_centimes, net_centimes) = check_berlin_sale(&w, id, premium, tax);
        assert_eq!(revenue_centimes, value);
        let extra = w.ledger.payment(&format!("spot-freight:{id}")).map_or(0,|p|p.amount);
        let proceeds = (value - extra).max(0);
        let paid = principal.min(proceeds);
        let interest = charge.min(proceeds - paid);
        for (part, amount, kind) in [("principal",paid,"loan_repayment"),("interest",interest,"bill_discount_interest")] {
            let receipt = format!("{reference}:sale:{value}:{part}");
            if amount == 0 {
                assert!(w.ledger.payment(&receipt).is_none());
            } else {
                assert!(w.ledger.has_payment(&receipt,&drawer,&bank,amount,kind,&reference));
            }
        }
        assert_eq!(w.ledger.ocean_bill_receipts(&bank),
            [receipts[0], receipts[1] + i128::from(paid), receipts[2] + i128::from(interest)]);
        let outstanding = bills(&w);
        let balance = &outstanding[id.to_string()];
        if gain {
            assert_eq!((paid,interest),(principal,charge));
            assert!(!w.unpaid_cargo_bill(id) && balance.is_null());
        } else {
            assert!(paid > 0 && paid < principal && interest == 0);
            assert!(w.unpaid_cargo_bill(id));
            assert_eq!(balance["bank"],bill["bank"]);
            assert_eq!(balance["drawer"],OWNER);
            assert_eq!(balance["principal"],principal-paid);
            assert_eq!(balance["charge"],charge);
            assert_eq!(balance["last_sale"],value);
        }
        assert_eq!(cash(&w, OWNER) - before, net_centimes + principal - paid - interest);
        assert!(if gain { net_centimes > 0 } else { net_centimes < 0 });
        assert_eq!(w.ledger.cash_conservation(), supply);
        let settled = w.ledger.snapshot();
        w.settle_freight().unwrap();
        assert_eq!(bills(&w),outstanding);
        assert!(w.ledger.snapshot() == settled);
        w.validate_freight().unwrap();
    }

    #[test]
    fn p491_profitable_resale_credits_real_cash() { settle_at(700., true); }

    #[test]
    fn p491_price_reversal_is_a_real_loss() { settle_at(50., false); }

    #[test]
    fn p490_consignment_cleared_grants_order_independent_and_scoped() {
        let entries = [
            ("center:a", "restock:merchant-1", 90),
            ("center:a", "restock:merchant-2", 90),
            ("center:b", "opening:merchant-3", 80),
        ];
        let mut forward = Needs::new();
        let mut reverse = Needs::new();
        for (center, key, amount) in entries {
            forward.entry(center.into()).or_default().insert(key.into(), amount);
        }
        for (center, key, amount) in entries.into_iter().rev() {
            reverse.entry(center.into()).or_default().insert(key.into(), amount);
        }
        let cash = |c: &str| if c == "center:a" { 100 } else { 50 };
        let awards = clearing_grants(3, 120, &forward, cash);
        assert_eq!(awards, clearing_grants(3, 120, &reverse, cash));
        assert_eq!(awards.values().sum::<i64>(), 120);
        assert_eq!(awards["restock:merchant-1"], 40);
        assert_eq!(awards["restock:merchant-2"], 40);
        assert_eq!(awards["opening:merchant-3"], 40);
    }

    #[test]
    fn p490_consignment_arrears_cannot_consume_cleared_restock() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        w.clock.advance_minutes(1440).unwrap();
        let now = w.clock.snapshot().total_minutes;
        w.transport.advance(now);
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        let target = w.market_unit_at(&carrier.station).unwrap().to_owned();
        let stock = center(&w, &carrier.station);
        let market = w.macro_economy.markets()[&target].id.clone();
        let payer = w.balance().unwrap().account_id.to_owned();
        let clearing = w.ledger.default_account(CLEARING).unwrap().account_id.to_owned();
        let capital = w.balance().unwrap().available.min(200);
        assert!(capital > 0);
        w.ledger.transfer("fixture:paid-producer-float", &payer, &clearing, capital, now, "purchase", &stock).unwrap();
        w.macro_economy.local.get_mut(&stock).unwrap().producer_cash += capital as f64;
        assert!(w.producer_float(&stock) > 0);
        let merchant_cash = w.ledger.default_account(OWNER).unwrap().available;
        let policy = w.trade_policy();
        assert!(w.arbitrage_offer(owner, carrier, GOOD, merchant_cash, &policy, &BTreeMap::new(), &BTreeMap::new()).is_some());
        let arrears = w.ledger.market_cash(&market) + 1;
        w.macro_economy.add_test_producer_receipts(&stock, arrears);
        assert!(w.macro_economy.spot_cash_shortfall(&target, &w.ledger) > 0);
        let before = w.ledger.snapshot();
        assert!(w.arbitrage_offer(owner, carrier, GOOD, merchant_cash, &policy, &BTreeMap::new(), &BTreeMap::new()).is_none());
        assert_eq!(w.ledger.snapshot(), before);
    }

    #[test]
    fn p494_partial_sale_retains_goods_and_replays_without_double_payment() {
        let mut b = WorldBootstrap::load().unwrap();
        b.residents.insert(b.opening_people["british_isles_1900"].id.clone(), 50_000);
        let mut w = fixture(&b);
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        let source = center(&w, &owner.place);
        let target = center(&w, &carrier.station);
        assert_eq!(source, center(&w, FROM));
        assert_eq!(target, center(&w, TO));
        let unit = w.market_unit_at(&carrier.station).unwrap().to_owned();
        let market = w.macro_economy.markets()[&unit].id.clone();
        let buyer = Ledger::market_account_id(&market);
        let report = w.market_quote_snapshot(&source, &target, GOOD).unwrap();
        assert!(report.unit_centimes >= 800 && report.demand > 0.);
        assert!(w.macro_economy.local[&target].funded_daily_orders(GOOD) > 0.);
        // Isolate the posted purchasing money from unrelated day-one sales.
        let surplus = w.spot_cash(&unit) - 1200;
        assert!(surplus >= 0);
        if surplus > 0 { w.ledger.reserve("fixture:other-buyers", &buyer, surplus).unwrap(); }
        let book = w.inbound_book();
        let policy = w.trade_policy();
        let bid = |w: &mut InitialWorld| {
            let available = w.ledger.default_account(OWNER).unwrap().available;
            w.arbitrage_offer(owner, carrier, GOOD, available, &policy, &book.all, &book.soon)
                .expect("delivered Berlin bid, London stock and funded Channel service")
        };
        let full = bid(&mut w);
        assert!(full.premium > 0 && full.profit > 0);
        // A one-centime shortfall on the real insured fare must resize the
        // consignment without charging or reserving anything during quoting.
        let budget = full.landed().unwrap() - 1;
        let protected = w.ledger.default_account(OWNER).unwrap().available - budget;
        assert!(protected > 0);
        w.ledger.reserve("fixture:working-capital", &owner.party.account, protected).unwrap();
        let prior = w.ledger.snapshot();
        let reservations = w.transport.reservation_ids().collect::<Vec<_>>();
        let order = bid(&mut w);
        assert!(order.quantity < full.quantity && order.profit > 0 && order.landed().unwrap() <= budget);
        assert!(w.ledger.snapshot() == prior);
        assert_eq!(w.transport.reservation_ids().collect::<Vec<_>>(), reservations);
        drop(prior);
        let id = w.freight.next_id().unwrap();
        let initial = cash(&w, OWNER);
        assert!(w.book_arbitrage(owner, order).unwrap());
        let lot = &w.freight.lots[&id];
        assert_eq!(lot.owner, OWNER);
        assert_eq!(lot.good, GOOD);
        let original = lot.quantity_milli;
        let signed = lot.arbitrage.as_ref().unwrap().bid;
        let premium = lot.marine_premium(&w.ledger);
        assert!(premium > 0);
        assert_eq!(initial - cash(&w, OWNER), lot.purchase_centimes + lot.freight_centimes + premium);
        assert_eq!(w.ledger.held_destination_order(&format!("freight-lot:{id}"), &buyer).unwrap(), signed);
        assert_eq!(w.spot_cash(&unit), 1200 - signed);
        let arrival = w.transport.plan(lot.dispatches[0].reservation_id).unwrap().arrival_minute();
        w.ledger.release("fixture:working-capital", protected).unwrap();
        if surplus > 0 { w.ledger.release("fixture:other-buyers", surplus).unwrap(); }
        let now = w.clock.snapshot().total_minutes;
        advance(&mut w, arrival - now - 1);
        let stock = w.macro_economy.local[&target].goods[GOOD].inventory;
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(2400.);
        // Invalidate the intraday quote cache without changing on-hand stock.
        w.macro_economy.set_test_local_inventory(&target, GOOD, stock);
        assert!(w.freight_bid_at(&unit, &target, GOOD, original).unwrap().amount_centimes > signed);
        let other = w.spot_cash(&unit);
        if other > 0 { w.ledger.reserve("fixture:other", &buyer, other).unwrap(); }
        assert_eq!(w.spot_cash(&unit), 0);
        let bill_repaid = |world: &InitialWorld, sale: i64| {
            ["principal", "interest"].iter().map(|kind| {
                let receipt = format!("ocean-bill:{id}:sale:{sale}:{kind}");
                world.ledger.payment(&receipt).map_or(0, |p| p.amount)
            }).sum::<i64>()
        };
        let before = cash(&w, OWNER);
        let supply = w.ledger.cash_conservation();
        advance(&mut w, 1);
        // Arrival itself presents the original voucher. Later events in the
        // same minute can post new cash before a manual resale of the balance.
        let lot = &w.freight.lots[&id];
        assert!(lot.auto_sale_pending());
        assert_eq!(lot.fills().len(), 1);
        let part = &lot.fills()[0];
        let destination = lot.delivery().unwrap().to_owned();
        let first = part.reference(id, &destination, 0);
        let voucher = format!("freight-lot:{id}");
        assert!(w.ledger.matches_settled_destination_order(&voucher, signed, &first));
        assert!(w.ledger.has_payment(&format!("sale:{first}"), &buyer, &owner.party.account,
            part.revenue, "freight_sale", &first));
        assert_eq!(w.ledger.payment_minute(&format!("sale:{first}")), Some(arrival));
        assert_eq!(original, lot.quantity_milli + part.quantity);
        assert_eq!(w.macro_economy.local[&target].goods[GOOD].inventory, stock + part.quantity as f64 / 1000.);
        assert!((1..=signed).contains(&part.revenue));
        let extra = w.ledger.payment(&format!("spot-freight:{id}")).map_or(0, |p| p.amount);
        let tax = lot.merchant_tax(&w.ledger).unwrap();
        let mut repaid = bill_repaid(&w, part.revenue);
        assert_eq!(cash(&w, OWNER) - before, part.revenue - extra - tax - repaid);
        assert_eq!(w.ledger.held_destination_order(&format!("freight-lot:{id}"), &buyer).unwrap(), 0);
        let first_revenue = part.revenue;
        let remaining = lot.quantity_milli;
        let landed = w.macro_economy.local[&target].goods[GOOD].inventory;
        let free = w.spot_cash(&unit);
        let policy = w.trade_policy();
        let quote = w.lot_sale_quote(lot, &policy);
        let market_before = w.ledger.market_cash(&market);
        let merchant_before = cash(&w, OWNER);
        let prior = w.ledger.snapshot();
        w.try_arbitrage_sale(id, &policy).unwrap();
        let lot = &w.freight.lots[&id];
        assert!(lot.auto_sale_pending());
        if let Ok((_, amount, quantity)) = quote {
            assert!((1..=free).contains(&amount));
            assert!((1..remaining).contains(&quantity));
            let second = lot.fills().last().unwrap();
            assert_eq!((second.quantity, second.revenue), (quantity, amount));
            let reference = second.reference(id, &destination, 1);
            assert_ne!(first, reference);
            assert!(w.ledger.has_payment(&format!("sale:{reference}"), &buyer, &owner.party.account,
                amount, "freight_sale", &reference));
            assert_eq!(w.ledger.payment_minute(&format!("sale:{reference}")), Some(arrival));
            assert!(!w.ledger.matches_settled_destination_order(&voucher, signed, &reference));
            assert_eq!(market_before - w.ledger.market_cash(&market), amount);
            let repayment = bill_repaid(&w, first_revenue + amount);
            assert_eq!(cash(&w, OWNER) - merchant_before, amount - repayment);
            repaid += repayment;
            assert_eq!(lot.quantity_milli, remaining - quantity);
            assert_eq!(w.macro_economy.local[&target].goods[GOOD].inventory, landed + quantity as f64 / 1000.);
        } else {
            assert!(prior == w.ledger.snapshot());
            assert_eq!(lot.quantity_milli, remaining);
            assert_eq!(w.macro_economy.local[&target].goods[GOOD].inventory, landed);
        }
        assert_eq!(original, lot.quantity_milli + lot.fills().iter().map(|p| p.quantity).sum::<i64>());
        assert_eq!(w.ledger.held_destination_order(&voucher, &buyer).unwrap(), 0);
        assert_eq!(w.ledger.cash_conservation(), supply);
        drop(prior);
        // Without fresh funds another same-minute attempt must have no effect.
        assert!(w.lot_sale_quote(lot, &policy).is_err());
        let prior = w.ledger.snapshot();
        let unsold = lot.quantity_milli;
        w.try_arbitrage_sale(id, &policy).unwrap();
        assert!(prior == w.ledger.snapshot());
        assert_eq!(w.freight.lots[&id].quantity_milli, unsold);
        drop(prior);
        if other > 0 { w.ledger.release("fixture:other", other).unwrap(); }

        // A later restock may use cleared local income, but an overdue
        // producer claim or a failed price check must leave it untouched.
        let mut retry = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let tomorrow = ((arrival / 1440 + 1).max(2)) * 1440;
        retry.clock.advance_minutes(tomorrow - arrival).unwrap();
        retry.transport.advance(tomorrow);
        let payer = retry.balance().unwrap().account_id.to_owned();
        let clearing = retry.ledger.default_account(CLEARING).unwrap().account_id.to_owned();
        retry.ledger.transfer("fixture:producer-float", &payer, &clearing, 100, tomorrow, "purchase", &target).unwrap();
        retry.macro_economy.local.get_mut(&target).unwrap().producer_cash = 100.;
        let free = retry.spot_cash(&unit);
        if free > 0 { retry.ledger.reserve("fixture:other", &buyer, free).unwrap(); }
        let protected_receipts = retry.ledger.market_cash(&market);
        assert_eq!(retry.spot_cash(&unit), 0);
        retry.macro_economy.add_test_producer_receipts(&target, 1);
        let due = retry.macro_economy.spot_cash_shortfall(&unit, &retry.ledger);
        assert!(due > 0);
        let policy = retry.trade_policy();
        assert!(retry.lot_sale_quote(&retry.freight.lots[&id], &policy).is_err());
        retry.ledger.transfer("fixture:senior", &payer, &buyer, due, tomorrow, "purchase", &market).unwrap();
        let (price, amount, quantity) = retry.lot_sale_quote(&retry.freight.lots[&id], &policy).unwrap();
        assert!((1..=100).contains(&amount));
        let prior = retry.ledger.snapshot();
        assert!(retry.settle_lot_sale(id, price + 1, amount, quantity, 0).is_err());
        assert!(prior == retry.ledger.snapshot());
        assert_eq!(retry.macro_economy.local[&target].producer_cash, 100.);
        let available = retry.ledger.default_account(CLEARING).unwrap().available;
        retry.try_arbitrage_sale(id, &policy).unwrap();
        assert_eq!(retry.ledger.default_account(CLEARING).unwrap().available, available - amount);
        assert_eq!(retry.ledger.market_cash(&market), protected_receipts + due);
        assert_eq!(retry.spot_cash(&unit), 0);
        assert_eq!(retry.macro_economy.local[&target].producer_cash, (100 - amount) as f64);
        assert_eq!(retry.ledger.cash_conservation(), supply);
        retry.validate_freight().unwrap();

        let mut replay = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        for world in [&mut w, &mut replay] {
            assert!(world.freight.awaiting_bid.contains(&id));
            let payer = world.balance().unwrap().account_id.to_owned();
            world.ledger.transfer("fixture:spot", &payer, &buyer, 20_000, arrival, "purchase", &market).unwrap();
            world.try_arbitrage_sale(id, &world.trade_policy()).unwrap();
            let lot = &world.freight.lots[&id];
            let FreightState::Sold { revenue_centimes, net_centimes, .. } = lot.state else { panic!("pending") };
            assert_eq!(lot.quantity_milli, original);
            assert_eq!(cash(world, OWNER) - before,
                revenue_centimes - extra - tax - repaid - bill_repaid(world, revenue_centimes));
            assert_eq!(net_centimes, revenue_centimes - lot.freight_centimes - lot.purchase_centimes - tax - premium);
            let settled = world.ledger.snapshot();
            world.try_arbitrage_sale(id, &world.trade_policy()).unwrap();
            assert!(world.ledger.snapshot() == settled);
            assert_eq!(world.ledger.cash_conservation(), supply);
            world.validate_freight().unwrap();
        }
        assert_eq!(w.snapshot()["freight"], replay.snapshot()["freight"]);
        assert!(w.ledger.snapshot() == replay.ledger.snapshot());
        b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    }

    #[test]
    fn p490_consignment_duty_survives_reload_and_repricing_with_no_other_cash() {
        use crate::formal_bootstrap::finance::TaxRates;
        const GERMANY: &str = "organization:gov_german_empire";
        let mut b = WorldBootstrap::load().unwrap();
        b.residents.insert(b.opening_people["british_isles_1900"].id.clone(), 10_000);
        let mut w = fixture(&b);
        w.set_tax_rates(GERMANY, TaxRates { domestic_bp: 10, import_bp: 1_000 }).unwrap();
        book_berlin(&mut w);
        let lot = &w.freight.lots[&1];
        let terms = lot.arbitrage.as_ref().unwrap();
        let dues = terms.duties.clone().unwrap();
        let signed_bid = terms.bid;
        let duty = terms.duty_total().unwrap();
        assert!(duty > 0 && !dues.is_empty());
        let unit = w.market_unit_at(TO).unwrap().to_owned();
        let market = w.macro_economy.markets()[&unit].id.clone();
        let buyer = Ledger::market_account_id(&market);
        let importer = w.ledger.default_account(OWNER).unwrap().account_id.to_owned();
        let center = center(&w, TO);
        let FreightState::InTransit { reservation_id, .. } = lot.state else { panic!("no shipment") };
        let arrival = w.transport.plan(reservation_id).unwrap().arrival_minute();
        let duty_id = "freight-lot:1";
        assert_eq!(w.ledger.held_import_duty(duty_id, &importer).unwrap(), duty);
        let mut replay = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert_eq!(replay.ledger.held_import_duty(duty_id, &importer).unwrap(), duty);
        // A missing live reserve must not be recreated at restore.
        let mut damaged = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        damaged.ledger.cancel_import_duty(duty_id, &importer).unwrap();
        assert!(damaged.validate_freight().is_err());
        for world in [&mut w, &mut replay] {
            let cash = world.ledger.cash_conservation();
            world.set_tax_rates(GERMANY, TaxRates { domestic_bp: 10, import_bp: 5_000 }).unwrap();
            world.macro_economy.set_test_local_inventory(&center, GOOD, 0.);
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(GOOD).unwrap().set_price(1_600.);
            let remaining = world.ledger.market_cash(&market);
            if remaining > 0 {
                world.ledger.reserve("fixture:another-buyer", &buyer, remaining).unwrap();
            }
            assert_eq!(world.ledger.market_cash(&market), 0);
            let now = world.clock.snapshot().total_minutes;
            world.clock.advance_minutes(arrival - now).unwrap();
            world.transport.advance(arrival);
            world.settle_freight().unwrap();
            world.settle_freight().unwrap();
            assert!(matches!(world.freight.lots[&1].state, FreightState::Delivered { .. }));
            let part = &world.freight.lots[&1].fills()[0];
            assert!((1..=signed_bid).contains(&part.revenue));
            assert_eq!(world.ledger.held_destination_order(duty_id, &buyer).unwrap(), 0);
            world.validate_freight().unwrap();
            // Another buyer's cash is unavailable, even when a spot price rises.
            if remaining > 0 { world.ledger.release("fixture:another-buyer", remaining).unwrap(); }
            let payer = world.balance().unwrap().account_id.to_owned();
            world.ledger.transfer("fixture:spot", &payer, &buyer, signed_bid + 2, arrival, "purchase", &market).unwrap();
            world.try_arbitrage_sale(1, &world.trade_policy()).unwrap();
            let FreightState::Sold { revenue_centimes, .. } = world.freight.lots[&1].state else { panic!("no sale") };
            assert!(revenue_centimes > signed_bid);
            assert_eq!(world.ledger.held_destination_order(duty_id, &buyer).unwrap(), 0);
            assert_eq!(world.ledger.held_import_duty(duty_id, &importer).unwrap(), 0);
            for (i, (government, amount)) in dues.iter().enumerate() {
                assert!(world.ledger.has_payment(&format!("arrival-duty:{duty_id}:{i}"), &importer,
                    &format!("account:treasury:{government}"), *amount, "import_duty", &unit));
            }
            assert_eq!(world.ledger.cash_conservation(), cash);
            world.validate_freight().unwrap();
        }
        assert_eq!(w.snapshot()["freight"], replay.snapshot()["freight"]);
        assert_eq!(w.ledger.snapshot(), replay.ledger.snapshot());
    }

    #[test]
    fn p490_consignment_cancellation_releases_duty_without_paying_treasury() {
        use crate::formal_bootstrap::bulk_trade::tests::three_continent_markets;
        let b = three_continent_markets(&[
            (531, FROM, "administrative_region:gb_historic_surrey", "british_isles_1900", 2),
        ]);
        let mut w = fixture(&b);
        let origin = w.administrative_opening.places[FROM];
        std::sync::Arc::make_mut(&mut w.administrative_state).set_control(
            origin, "organization:gov_british_isles_1900", crate::administrative::Occupation::Unoccupied,
        );
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        let policy = w.trade_policy();
        let mut order = w.arbitrage_offer(owner, carrier, GOOD, w.ledger.default_account(OWNER).unwrap().available,
            &policy, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        // An immediate-departure plan is already aboard when booked; stop()
        // can hold it only at a later station. Reserve an actual future
        // departure so this case exercises cancellation before customs.
        let now = w.clock.snapshot().total_minutes;
        let modes = policy.modes_for_good(&owner.station, &carrier.station, None, GOOD).unwrap();
        let future = w.transport.quote_service_from_origin(&owner.place, &carrier.station, &owner.place, modes,
            order.plan.load_units(), now + 1, Traffic::PlayerFreight).unwrap()
            .with_carrier_account(&carrier.party.account);
        let supplier = &order.funding.supplier;
        order.plan = w.quote_liner(future, GOOD, order.quantity, &supplier.unit, &supplier.stock,
            order.ask.amount_centimes).unwrap();
        order.premium = w.named_cover_premium(&order.plan, GOOD, order.ask.amount_centimes);
        let fare = order.plan.fare_centimes();
        let terminal = order.plan.route().from.clone();
        assert!(order.plan.first_departure_minute() > now && fare > 0);
        let id = w.freight.next_id().unwrap();
        let reference = format!("freight-lot:{id}");
        let premium = order.premium;
        assert!(w.book_arbitrage(owner, order).unwrap());
        let owner_before = cash(&w, OWNER);
        let lot = &w.freight.lots[&id];
        assert_eq!(lot.marine_premium(&w.ledger),premium);
        let order = lot.arbitrage.as_ref().unwrap();
        let duty = order.duty_total().unwrap();
        assert!(duty > 0);
        let held = order.bid;
        assert_eq!(w.ledger.held_import_duty(&reference, &owner.party.account).unwrap(), duty);
        let FreightState::InTransit { reservation_id, .. } = lot.state else { panic!("no shipment") };
        let market = w.macro_economy.markets()[w.market_unit_at(TO).unwrap()].id.clone();
        let before = w.ledger.market_cash(&market);
        let cash_before = w.ledger.cash_conservation();
        w.transport.stop(reservation_id).unwrap();
        assert_eq!(w.transport.held(reservation_id), Some(terminal.as_str()));
        w.settle_freight().unwrap();
        assert!(matches!(w.freight.lots[&id].state, FreightState::Interrupted { .. }));
        assert_eq!(cash(&w, OWNER), owner_before + fare);
        let costs = w.freight_charges(id).unwrap();
        assert_eq!(costs.refunded_centimes, i128::from(fare));
        assert_eq!(costs.premium_centimes, premium);
        assert_eq!((costs.held_duty_centimes,costs.paid_duty_centimes),(0,0));
        assert_eq!(w.ledger.market_cash(&market), before + held);
        assert_eq!(w.ledger.held_import_duty(&reference, &owner.party.account).unwrap(), 0);
        assert!(w.ledger.payment(&format!("arrival-duty:{reference}:0")).is_none());
        assert_eq!(w.ledger.cash_conservation(), cash_before);
        w.validate_freight().unwrap();
    }

    #[test]
    fn headless_carrier_delivery_and_multiday_replay() {
        let mut b = WorldBootstrap::load().unwrap();
        b.residents.insert(b.opening_people["british_isles_1900"].id.clone(), 50_000);
        let mut w = fixture(&b);
        let initial = w.ledger.cash_conservation();
        let source = center(&w, FROM);
        let target = center(&w, TO);
        let stock = w.macro_economy.local[&source].goods[GOOD].inventory;
        let owner = cash(&w, OWNER);
        let opening = w.freight.lots.len();
        let id = book_berlin(&mut w);

        assert_eq!(w.freight.lots.len(), opening + 1);
        let lot = &w.freight.lots[&id];
        assert_eq!(lot.owner(), OWNER);
        assert_eq!(lot.good, GOOD);
        let qty = lot.quantity_milli as f64 / 1000.;
        assert_eq!(w.macro_economy.local[&source].goods[GOOD].inventory, stock - qty);
        let FreightState::InTransit { reservation_id, ref destination } = lot.state else { panic!() };
        assert_eq!(destination, TO);
        let plan = w.transport.plan(reservation_id).unwrap();
        assert!(plan.pooled_steam());
        assert!(plan.route().carrier_account_id.is_none());
        let fare = plan.fare_centimes();
        let arrival = plan.arrival_minute();
        assert!(fare > 0);
        let premium = lot.marine_premium(&w.ledger);
        let tax = lot.arbitrage.as_ref().unwrap().duty_total().unwrap();
        assert!(premium > 0);
        assert_eq!(cash(&w, OWNER), owner - lot.purchase_centimes - fare - premium);
        let carrier = w.freight_merchants().into_iter()
            .find(|m| m.party.firm == OWNER && m.place == FROM).unwrap();
        assert_eq!(lot.dispatches[0].posted_fare(&w.ledger,&carrier.party.account).unwrap(), fare);
        let calls: Vec<_> = w.transport.booked_bunker_calls(reservation_id).map(|(i,_,call,at,_)| {
            let seller = Ledger::market_account_id(&w.macro_economy.markets()[&call.unit].id);
            (format!("marine_bunker_call:{reservation_id}:{i}"),seller,call.good.clone(),call.estimate,at)
        }).collect();
        assert!(!calls.is_empty());

        // The pooled service keeps its own fare. Exercise a named carrier on
        // a separate, locally staffed rail service before the sea lot arrives.
        let price = w.quote_stock(GOOD,1000).unwrap();
        let personal_before = w.balance().unwrap().cash;
        let rail_id = w.buy_freight(GOOD,1000,price.unit_centimes).unwrap();
        let rail_lot = &w.freight.lots[&rail_id];
        let ticks = rail_lot.retail_ticks.expect("fractional London retail quote");
        assert_eq!(ticks, price.unit_centimes * PRICE_SCALE + PRICE_SCALE / 4);
        assert_eq!(price.amount_centimes, price.unit_centimes + 1);
        assert_eq!(rail_lot.purchase_centimes, price.amount_centimes);
        assert_eq!(w.balance().unwrap().cash, personal_before - price.amount_centimes);
        assert!(w.ledger.has_purchase(&w.player,&rail_lot.purchase_reference()));
        assert_eq!(w.freight.lots[&rail_id].origin, FROM);
        let stops: std::collections::BTreeSet<_> = w.transport.network().segments()
            .filter(|s| s.mode == TransportMode::Rail)
            .filter_map(|s| if s.from == carrier.station { Some(s.to.clone()) }
                else if s.bidirectional && s.to == carrier.station { Some(s.from.clone()) } else { None })
            .filter(|to| w.market_unit_at(to) == w.market_unit_at(FROM)).collect();
        let rail = stops.iter().filter_map(|to| w.quote_freight(rail_id,to,
            crate::transport::ModeSet::only(TransportMode::Rail)).ok())
            .filter(|p| p.arrival_minute() < arrival && p.arrival_minute() % 1440 != 0 && p.fare_centimes() > 0)
            .min_by_key(|p|p.arrival_minute()).expect("available domestic rail departure from London")
            .with_carrier_account(&carrier.party.account);
        let rail_arrival = rail.arrival_minute();
        let rail_fare = rail.fare_centimes();
        let payer_before = w.balance().unwrap().cash;
        let rail_ticket = w.dispatch_quoted_freight(rail_id,rail).unwrap();
        assert_eq!(w.balance().unwrap().cash,payer_before-rail_fare);
        assert_eq!(w.freight.lots[&rail_id].carrier_account_id.as_deref(),Some(carrier.party.account.as_str()));
        assert_eq!(w.ledger.cash_conservation(), initial);
        let mut replay = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert_eq!(replay.freight.lots[&rail_id].retail_ticks,Some(ticks));
        replay.freight.lots.get_mut(&rail_id).unwrap().retail_ticks = Some(ticks + 1);
        assert!(replay.validate_freight().is_err(), "same invoice, different signed retail price");
        replay.freight.lots.get_mut(&rail_id).unwrap().retail_ticks = Some(ticks);
        replay.validate_freight().unwrap();
        let credit = format!("transport:carrier:{reservation_id}");
        let rail_credit = format!("transport:carrier:{rail_ticket}");
        for world in [&mut w, &mut replay] {
            let wait = rail_arrival - world.clock.snapshot().total_minutes - 1;
            if wait > 0 { advance(world, wait); }
            assert!(world.ledger.payment(&rail_credit).is_none());
            let payee = cash(world, OWNER);
            advance(world, 1);
            assert!(matches!(world.freight.lots[&rail_id].state, FreightState::Delivered { .. }));
            assert_eq!(cash(world, OWNER), payee + rail_fare);
            assert!(world.ledger.has_payment(&rail_credit, TRANSPORT_ACCOUNT, &carrier.party.account,
                rail_fare, "freight", &format!("transport:{rail_ticket}")));
            assert_eq!(world.ledger.payment_minute(&rail_credit),Some(rail_arrival));
            let remaining = arrival - world.clock.snapshot().total_minutes - 1;
            if remaining > 0 { advance(world, remaining); }
            // This replay covers an immediately funded sale, including rising spot prices.
            // The separate no-other-cash case covers retention and later resale.
            let market = &world.macro_economy.markets()[world.market_unit_at(TO).unwrap()].id;
            let payer = world.balance().unwrap().account_id.to_owned();
            world.ledger.transfer("fixture:funded-resale", &payer, &Ledger::market_account_id(market),
                20_000, arrival - 1, "purchase", market).unwrap();
            let before = world.ledger.cash_conservation();
            let on_hand = world.macro_economy.local[&target].goods[GOOD].inventory;
            let payee = cash(world, CARRIER);
            let seller = cash(world, OWNER);
            assert!(world.ledger.payment(&credit).is_none());
            advance(world, 1);
            let (revenue_centimes, _) = check_berlin_sale(world,id,premium,tax);
            assert_eq!(world.macro_economy.local[&target].goods[GOOD].inventory, on_hand + qty);
            let supplement = world.ledger.payment(&format!("spot-freight:{id}")).map_or(0, |p| p.amount);
            let repaid: i64 = ["principal","interest"].iter().map(|kind|
                world.ledger.payment(&format!("ocean-bill:{id}:sale:{revenue_centimes}:{kind}")).map_or(0,|p|p.amount)).sum();
            assert_eq!(cash(world, CARRIER), payee);
            assert_eq!(cash(world, OWNER), seller + revenue_centimes - supplement - tax - repaid);
            assert_eq!(world.ledger.cash_conservation(), before);
            assert!(world.ledger.payment(&credit).is_none());
            for (receipt,seller,good,cap,at) in &calls {
                let paid = world.ledger.posted_amount(receipt,TRANSPORT_ACCOUNT,seller,"goods",good).unwrap();
                assert!((1..=*cap).contains(&paid));
                assert_eq!(world.ledger.payment_minute(receipt),Some(*at));
            }
            println!(
                "arrival={arrival} before={} after={} fare={} revenue={} quantity_milli={}",
                before.0,
                world.ledger.cash_conservation().0,
                fare,
                revenue_centimes,
                world.freight.lots[&id].quantity_milli
            );
            advance(world, 1440);
        }
        assert_eq!(w.snapshot()["freight"], replay.snapshot()["freight"]);
        assert!(w.ledger.snapshot() == replay.ledger.snapshot());
        let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        check_berlin_sale(&restored,id,premium,tax);
        assert_eq!(restored.ledger.payment(&rail_credit).unwrap().amount,rail_fare);
        assert!(restored.ledger.payment(&credit).is_none());
        let (cash, base) = restored.ledger.cash_conservation();
        let (_, sold, payments) = restored.ledger.freight_transaction_counts();
        let received: i64 = restored
            .freight
            .lots
            .values()
            .flat_map(|l| &l.dispatches)
            .filter_map(|d| restored.ledger.payment(&format!("transport:carrier:{}", d.reservation_id)))
            .map(|p| p.amount)
            .sum();
        assert!(sold > 0 && payments > 0);
        let credited = restored.freight.lots.values().filter(|lot| lot.carrier_account_id.is_some()
            && matches!(lot.state, FreightState::Delivered { .. } | FreightState::Sold { .. })).count();
        assert_eq!(credited, payments);
        assert_eq!(cash, base);
        println!(
            "sold={sold} carrier_centimes={received} ledger_cash={cash} authorized={base} delta={}",
            cash - base
        );
    }

    #[test]
    fn daily_matching_compares_funded_bids_across_three_continents() {
        let mut b = WorldBootstrap::load().unwrap();
        let country = "british_isles_1900";
        // A well-capitalized opening customer funds both competing markets
        // and the exporter. No balance is injected after the world opens.
        b.residents.insert(b.opening_people[country].id.clone(), 500_000);
        let mut w = b.create(country).unwrap();
        w.accept_organization_partnership(SHOP).unwrap();
        w.register_arrival_organizations("place:new_york").unwrap();
        w.set_counter_open(SHOP, false).unwrap();
        advance(&mut w, 1440);
        w.set_counter_open(SHOP, true).unwrap();
        w.contribute_to_business(SHOP, 10_000).unwrap();
        let source = center(&w, FROM);
        w.macro_economy.set_test_local_inventory(&source, GOOD, 100_000.);
        w.macro_economy.local.get_mut(&source).unwrap().goods.get_mut(GOOD).unwrap().set_price(150.);
        let payer = w.balance().unwrap().account_id.to_owned();
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        for place in ["place:tokyo", "place:new_york"] {
            let carrier = merchants.iter().find(|m| m.place == place).unwrap();
            let unit = w.market_unit_at(&carrier.station).unwrap().to_owned();
            let market = w.macro_economy.markets()[&unit].id.clone();
            let key = center(&w, &carrier.station);
            w.ledger.ensure_market_seller(&market).unwrap();
            w.ledger
                .transfer(
                    &format!("customer:{place}"),
                    &payer,
                    &format!("account:market_receipts:{market}"),
                    200_000,
                    1440,
                    "service_fee",
                    &market,
                )
                .unwrap();
            // The next day clears today's input orders before merchants act.
            // Purchase a week's supply now so that both competing buyers
            // also have a paid replacement order at the next clearing.
            w.macro_economy.set_test_local_inventory(&key, GOOD, 350.);
            w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap().set_price(100.);
            w.macro_economy.credit_purchase(&unit, &key, GOOD, 350_000, |amount| {
                w.ledger.transfer(&format!("restock:{place}"), &payer, &format!("account:market_receipts:{market}"),
                    amount, 1440, "purchase", &market)
            }).unwrap();
            let row = w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap();
            assert_eq!(row.inventory, 0.);
            row.set_price(3500.);
            row.demanded = 50.;
            w.macro_economy.local.get_mut(&key).unwrap().input_orders.insert(GOOD.into(), 50.);
        }
        assert!(w.freight.lots.values().all(|lot| lot.owner() != OWNER));
        // Hold the shop's capital while the two reports travel at different speeds.
        let capital = w.ledger.default_account(OWNER).unwrap().available;
        w.ledger.reserve("fixture:compare", &owner.party.account, capital).unwrap();
        // Carriage fees can arrive while initial capital is reserved. Hold
        // the counter closed until both reports reach the same auction.
        w.set_counter_open(SHOP, false).unwrap();
        advance(&mut w, 1);
        w.sync_market_quotes();
        let delay = ["place:tokyo", "place:new_york"].into_iter().map(|place| {
            let carrier = merchants.iter().find(|m| m.place == place).unwrap();
            w.market_quote_delay_minutes(&source, &center(&w, &carrier.station)).unwrap()
        }).max().unwrap();
        advance(&mut w, delay);
        w.set_counter_open(SHOP, true).unwrap();
        w.ledger.release("fixture:compare", capital).unwrap();
        // Isolate kerosene offers without erasing the shared bunker shelf.
        for good in owner.goods.iter().filter(|good| good.as_str() != GOOD && good.as_str() != "coal") {
            w.macro_economy.set_test_local_inventory(&source, good, 0.);
        }
        assert!(w.freight.lots.values().all(|lot| lot.owner() != OWNER));
        // Check today's actual service before staging the auction. A quay
        // without a warehouse cannot be used even by the funded fixture.
        let now = w.clock.snapshot().total_minutes;
        let mut ports = std::collections::BTreeSet::new();
        let before = (w.ledger.posting_count(), w.transport.freight_booking_revision(), w.freight.lots.len());
        for place in ["place:new_york", "place:tokyo"] {
            let carrier = merchants.iter().find(|m| m.place == place).unwrap();
            let modes = w.trade_policy().modes_for_good(&owner.station, &carrier.station, None, GOOD).unwrap();
            let sample = w.transport.merchant_sample(&owner.place, &carrier.station, modes, now).unwrap();
            let mut missing = false;
            for leg in sample.route().legs.iter().filter(|leg| leg.mode == TransportMode::Shipping) {
                let shore = w.transport.bunker_shore(&leg.from).unwrap();
                if w.macro_economy.pooled_bunker_market(&w.transport, shore).is_none() {
                    missing = true;
                    println!("three-continent {place} rejects unserved quay {shore}");
                    assert!(w.macro_economy.quote_pooled_call(&w.transport, shore, 1).is_err());
                    assert!(!w.can_supply_bulk_quay(&leg.from, 1));
                    assert!(w.macro_economy.quote_pooled_sea(&w.transport, sample.clone(),
                        Traffic::PlayerFreight, i64::MAX).is_err());
                }
            }
            let supplied = w.transport.merchant_bunker_sample(&sample, modes, &mut BunkerRoutes::default(),
                |port, kg| w.can_supply_bulk_quay(port, kg));
            if missing && supplied.is_none() {
                let cash = w.ledger.default_account(OWNER).unwrap().available;
                assert!(w.arbitrage_offer(owner, carrier, GOOD, cash, &w.trade_policy(),
                    &BTreeMap::new(), &BTreeMap::new()).is_none(), "{place}: unexpected funded route");
                assert_eq!(w.ledger.default_account(OWNER).unwrap().available, cash);
                println!("three-continent {place} no supplied alternate before fixture");
            }
            // Identify the shelves on one connected alternative. This is
            // inventory setup only: discard this plan and its routing cache.
            // All offers below must obtain independent, paid service quotes.
            let setup = if let Some(plan) = supplied { plan } else if missing {
                w.transport.merchant_bunker_sample(&sample, modes, &mut BunkerRoutes::default(),
                    |port, _| w.transport.bunker_shore(port).is_some_and(|shore|
                        w.macro_economy.pooled_bunker_market(&w.transport, shore).is_some()))
                    .unwrap_or_else(|| panic!("no connected physical loading shelves to {place}"))
            } else { sample };
            let stock_check = w.macro_economy.quote_pooled_sea(&w.transport, setup.clone(),
                Traffic::PlayerFreight, i64::MAX);
            println!("three-continent {place} before inventory setup: {:?}",
                stock_check.as_ref().map(|plan| (plan.fare_centimes(), plan.arrival_minute())));
            for leg in setup.route().legs.iter().filter(|leg| leg.mode == TransportMode::Shipping) {
                let shore = w.transport.bunker_shore(&leg.from).unwrap();
                let (unit, key) = w.macro_economy.pooled_bunker_market(&w.transport, shore).unwrap();
                println!("three-continent {place} alternate loading {shore} -> {key} ({unit}), available coal {} t",
                    w.macro_economy.local[&key].goods["coal"].inventory);
                ports.insert(key);
            }
        }
        assert_eq!(before, (w.ledger.posting_count(), w.transport.freight_booking_revision(), w.freight.lots.len()));
        for port in ports {
            let coal = w.macro_economy.local[&port].goods["coal"].inventory;
            if coal < 50. {
                println!("three-continent fixture loading shelf {port} coal {coal} -> 50 t");
                w.macro_economy.set_test_local_inventory(&port, "coal", 50.);
            }
        }
        let mut quotes = BTreeMap::new();
        let mut winner: Option<Order> = None;
        for place in ["place:tokyo", "place:new_york"] {
            let carrier = merchants.iter().find(|m| m.place == place).unwrap();
            let offer = w
                .arbitrage_offer(
                    owner,
                    carrier,
                    GOOD,
                    w.ledger.default_account(OWNER).unwrap().available,
                    &w.trade_policy(),
                    &BTreeMap::new(),
                    &BTreeMap::new(),
                )
                .unwrap_or_else(|| {
                    let key = center(&w, &carrier.station);
                    let unit = w.market_unit_at(&carrier.station).unwrap().to_owned();
                    let modes = w.trade_policy().modes_for_good(&owner.station, &carrier.station, None, GOOD);
                    let now = w.clock.snapshot().total_minutes;
                    let sample = modes.and_then(|m| w.transport.merchant_sample(&owner.place, &carrier.station, m, now));
                    let service = sample.map(|p| {
                        let fare = p.fare_centimes();
                        let alternative = w.transport.merchant_bunker_sample(&p, modes.unwrap(),
                            &mut BunkerRoutes::default(), |port, kg| w.can_supply_bulk_quay(port, kg))
                            .map(|plan| w.macro_economy.quote_pooled_sea(&w.transport,plan,Traffic::PlayerFreight,i64::MAX)
                                .map(|q| (q.fare_centimes(), q.arrival_minute())));
                        let public = w.macro_economy.quote_pooled_sea(&w.transport,p,Traffic::PlayerFreight,i64::MAX)
                            .map(|plan| plan.fare_centimes());
                        (fare,public,alternative)
                    });
                    let stock = &w.macro_economy.local[&key];
                    let supply = w.merchant_supply(owner, GOOD, None, &BTreeMap::new(), &BTreeMap::new());
                    panic!("no funded offer {place} published {:?} source (ticks,units) {:?} stock {} paid demand {} buyer cash {} supplier cash {} modes {modes:?} first fare/liner {service:?}",
                        w.market_quote_snapshot(&source,&key,GOOD).map(|q|q.unit_centimes), supply.map(|s|(s.ticks,s.units)),
                        stock.goods[GOOD].inventory, stock.funded_daily_orders(GOOD), w.spot_cash(&unit),
                        w.ledger.default_account(OWNER).unwrap().available);
                });
            assert!(offer.terms.bid <= offer.funding.posted + offer.funding.restock);
            assert!(offer.landed().unwrap() <= w.ledger.default_account(OWNER).unwrap().available);
            if place == "place:new_york" {
                assert!(offer.plan.pooled_steam() && offer.plan.load_units() > 1,
                    "Atlantic comparison needs a multi-slot public liner, load {}", offer.plan.load_units());
                // Leave only the actual one-slot bunkers. The full service
                // must fail on stock, yet a smaller profitable order can sail.
                let sample = w.transport.merchant_resize(&offer.plan, 1).unwrap();
                let small = w.macro_economy.quote_pooled_sea(&w.transport, sample.clone(), Traffic::PlayerFreight, i64::MAX).unwrap();
                let (port, call) = small.bunker_stops().next().unwrap();
                let shore = w.transport.bunker_shore(port).unwrap().to_owned();
                let (unit, key) = w.macro_economy.pooled_bunker_market(&w.transport, &shore).unwrap();
                assert_eq!(unit, call.unit);
                assert_eq!(key, call.center);
                println!("Atlantic quoted loading {port} via {shore} warehouse {key} single-slot kg {}", call.kg);
                let prior = w.macro_economy.local[&call.center].goods[&call.good].inventory;
                println!("three-continent shortage check {key} coal t {prior} -> 0 -> {} -> {prior}",
                    (call.kg as f64 + 0.5)/1000.);
                w.macro_economy.set_test_local_inventory(&key, "coal", 0.);
                assert!(w.macro_economy.quote_pooled_call(&w.transport, &shore, 1)
                    .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock));
                assert!(w.macro_economy.quote_pooled_sea(&w.transport, sample.clone(), Traffic::PlayerFreight, i64::MAX)
                    .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock));
                w.macro_economy.set_test_local_inventory(&call.center, &call.good, (call.kg as f64 + 0.5)/1000.);
                let full = w.transport.merchant_resize(&sample, offer.plan.load_units()).unwrap();
                assert!(w.macro_economy.quote_pooled_sea(&w.transport, full, Traffic::PlayerFreight, i64::MAX)
                    .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock));
                let reduced = w.arbitrage_offer(owner, carrier, GOOD, w.ledger.default_account(OWNER).unwrap().available,
                    &w.trade_policy(), &BTreeMap::new(), &BTreeMap::new()).expect("paid smaller Atlantic order");
                assert!(reduced.profit > 0 && reduced.quantity < offer.quantity);
                assert!(reduced.plan.load_units() < offer.plan.load_units());
                w.macro_economy.set_test_local_inventory(&call.center, &call.good, prior);
            }
            println!("bid {place} quantity {} value {} landed {} net {} ETA {}",
                offer.quantity, offer.terms.bid, offer.landed().unwrap(), offer.profit, offer.plan.arrival_minute());
            let route = offer.plan.route();
            let net = w.transport.network();
            let destination = net.routing_node(&carrier.station).unwrap();
            assert_eq!(net.routing_node(&route.to), Some(destination));
            assert!(route.legs.iter().any(|leg| leg.mode == TransportMode::Shipping));
            if offer.plan.pooled_steam() {
                assert!(route.carrier_account_id.is_none());
                assert!(offer.plan.bunker_stops().next().is_some());
                for (port, call) in offer.plan.bunker_stops() {
                    assert!(w.can_supply_bulk_quay(port, call.kg));
                    println!("bid {place} loading {port} from {} coal kg {} cost {}", call.center, call.kg, call.estimate);
                }
            } else {
                assert!(w.marine_manifest(&offer.plan, GOOD, offer.quantity).unwrap().is_some());
                assert!(route.carrier_account_id.is_some());
            }
            assert!(quotes.insert(destination.to_owned(), route.carrier_account_id.clone()).is_none());
            assert!(offer.profit > 0);
            if winner.as_ref().is_none_or(|old| offer.better_destination(old)) { winner = Some(offer); }
        }
        let winner = winner.unwrap();
        let opening_coal: BTreeMap<_,_> = winner.plan.bunker_stops().map(|(_,call)|
            (call.center.clone(),w.macro_economy.local[&call.center].goods[&call.good].inventory)).collect();
        w.settle_trade_arbitrage().unwrap();
        let lots: Vec<_> = w.freight.lots.values().filter(|lot| lot.owner() == OWNER).collect();
        assert_eq!(lots.len(), 1, "shipments: {:?}", lots.iter().map(|lot| &lot.good).collect::<Vec<_>>());
        let lot = lots[0];
        assert_eq!(lot.good, GOOD);
        let destination = w.transport.network().routing_node(&lot.dispatches[0].to).unwrap();
        assert_eq!(quotes.get(destination), Some(&lot.carrier_account_id));
        assert_eq!(Some(destination), w.transport.network().routing_node(&winner.plan.route().to));
        assert_eq!(lot.quantity_milli, winner.quantity);
        println!("matched {destination} lot {} quantity {} bid {}", lot.id, lot.quantity_milli, lot.arbitrage.as_ref().unwrap().bid);
        let FreightState::InTransit { reservation_id, .. } = lot.state else { panic!() };
        let dispatched = lots.len();
        assert!(w.ledger.payment(&format!("transport:carrier:{reservation_id}")).is_none());
        if winner.plan.pooled_steam() {
            let (index, call, at) = w.transport.booked_bunker_calls(reservation_id)
                .map(|(i,_,c,t,_)| (i,c.clone(),t)).next().unwrap();
            w.advance_paid_transport(at.max(now));
            let seller = Ledger::market_account_id(&w.macro_economy.markets()[&call.unit].id);
            let receipt = format!("marine_bunker_call:{reservation_id}:{index}");
            let paid = w.ledger.posted_amount(&receipt, TRANSPORT_ACCOUNT, &seller, "goods", &call.good).unwrap();
            assert!(paid > 0 && paid <= call.estimate);
            assert_eq!(w.ledger.payment_minute(&receipt), Some(at));
            assert!(w.macro_economy.local[&call.center].goods[&call.good].inventory
                <= opening_coal[&call.center] - call.kg as f64 / 1000.);
        }
        let (cash, base) = w.ledger.cash_conservation();
        println!(
            "daily_dispatched={dispatched} in_transit=1 carrier_centimes=0 ledger_cash={cash} authorized={base} delta={}",
            cash - base
        );
    }

    #[test]
    fn no_order_under_embargo_blockade_unfunded_or_unprofitable() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("british_isles_1900").unwrap();
        // Keep the seller out of day-one bulk carriage that the embargo would settle.
        w.accept_organization_partnership(SHOP).unwrap();
        w.set_counter_open(SHOP, false).unwrap();
        advance(&mut w, 1440);
        w.set_counter_open(SHOP, true).unwrap();
        w.contribute_to_business(SHOP, 500).unwrap();
        let mut w = prepare_london_quotes(w);
        // Advance the report and routing clocks without settling unrelated
        // wholesale carriage into the same wallet during the offer check.
        let deliver = |w: &mut InitialWorld| {
            let before = w.ledger.cash_conservation();
            w.clock.advance_minutes(1).unwrap();
            w.sync_market_quotes();
            let delay = w.market_quote_delay_minutes(&center(w, FROM), &center(w, TO)).unwrap();
            assert!(delay > 0);
            w.clock.advance_minutes(delay).unwrap();
            w.transport.advance(w.clock.snapshot().total_minutes);
            assert_eq!(w.ledger.cash_conservation(), before);
            assert_eq!(before.0, before.1);
        };
        let purchases = |world: &InitialWorld| world.freight.lots.iter().map(|(&id, lot)|
            (id, (lot.owner().to_owned(), lot.purchase_reference(), lot.purchase_centimes,
                lot.dispatches.iter().map(|d|d.reservation_id).collect::<Vec<_>>()))).collect::<BTreeMap<_,_>>();
        let freight_before = purchases(&w);
        let counts_before = w.ledger.freight_transaction_counts();
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.party.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.party.firm == CARRIER).unwrap();
        let offer = |w: &mut InitialWorld| {
            let available = w.ledger.default_account(OWNER).unwrap().available;
            w.arbitrage_offer(owner, carrier, GOOD, available, &w.trade_policy(), &BTreeMap::new(), &BTreeMap::new())
        };
        let first = offer(&mut w).unwrap();
        assert!(expected_loss(GOOD, first.terms.bid, &first.plan).unwrap() > 0);
        let cash_before = cash(&w, OWNER);
        let stock_before = w.macro_economy.local[&center(&w, FROM)].goods[GOOD].inventory;
        let hold = cash_before - first.plan.fare_centimes() / i64::from(first.plan.load_units());
        w.ledger.reserve("test:hold", &owner.party.account, hold).unwrap();
        assert!(offer(&mut w).is_none());
        w.ledger.release("test:hold", hold).unwrap();
        let target = center(&w, TO);
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(121.);
        assert!(offer(&mut w).is_some(), "a distant intraday price is not visible yet");
        w.macro_economy.set_test_local_inventory(&target, GOOD, 0.);
        deliver(&mut w);
        assert!(offer(&mut w).is_none());
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(800.);
        w.macro_economy.set_test_local_inventory(&target, GOOD, 0.);
        deliver(&mut w);
        let uk = "organization:gov_british_isles_1900";
        let sea = w
            .transport
            .network()
            .segments()
            .filter(|s| s.mode == TransportMode::Shipping)
            .map(|s| s.id.clone())
            .collect();
        w.transport.set_naval_access([(FROM.into(), vec![uk.into()])].into(), [(uk.into(), sea)].into()).unwrap();
        assert!(offer(&mut w).is_none());
        w.transport.set_naval_access(BTreeMap::new(), BTreeMap::new()).unwrap();
        assert!(offer(&mut w).is_some());
        assert_eq!(w.ledger.freight_transaction_counts(), counts_before);
        // Enforcing an embargo also settles earlier arrivals. Their status and
        // carrier payments may change, but no purchase or dispatch is added.
        w.apply_diplomatic_order(DiplomaticOrder {
            id: w.next_diplomatic_order_id(),
            issuer: uk.into(),
            counterparty: "organization:gov_german_empire".into(),
            decision: DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, until_day: None },
        })
        .unwrap();
        assert!(offer(&mut w).is_none());
        let after = purchases(&w);
        assert_eq!(after.len(), freight_before.len());
        for (id, invoice) in &freight_before {
            assert_eq!(after.get(id), Some(invoice), "purchase or dispatch changed on lot {id}");
        }
        assert_eq!(cash(&w, OWNER), cash_before, "receipts: {:?}", w.ledger.personal_receipts(OWNER)
            .take(6).map(|row| (row.id, row.minute, row.amount)).collect::<Vec<_>>());
        assert_eq!(w.macro_economy.local[&center(&w, FROM)].goods[GOOD].inventory, stock_before);
        assert_eq!(w.ledger.freight_transaction_counts().0, counts_before.0);
        w.settle_trade_arbitrage().unwrap();
        assert!(w.freight.lots.values().filter(|lot| lot.owner() == OWNER)
            .all(|lot| w.market_unit_at(&lot.dispatches[0].to) != w.market_unit_at(TO)));
    }

    #[test]
    fn real_opening_merchant_settlement() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = b.create("united_states_1900").unwrap();
        let merchants = w.freight_merchants();
        let mut wholesale = std::collections::BTreeSet::new();
        let mut funded = 0;
        let mut paid_purchases = 0;
        let mut dispatch_days = 0;
        let mut completed = std::collections::BTreeSet::new();
        let mut sold = 0;
        // Allow up to one review period for long voyages and repeat
        // dispatch. Leave prices, stock, registration and endowments alone.
        for day in 1..=crate::formal_bootstrap::ai::REVIEW_DAYS {
            let before = w.freight.next_id().unwrap();
            advance(&mut w, crate::formal_clock::MINUTES_PER_DAY);
            assert_eq!(w.clock.current_day(), day);
            let sent = w.freight.lots.range(before..).filter(|(_, lot)| lot.arbitrage.is_some()).count();
            dispatch_days += usize::from(sent > 0);
            // Only registered goods may belong to a shop. Track wholesale
            // deliveries separately, including goods outside shop catalogues.
            for row in w.macro_economy.last_arrivals() {
                if row.origin != row.destination && row.value_centimes > 0 && row.units > 0. {
                    if wholesale.insert(row.commodity.clone()) {
                        eprintln!("day={day} wholesale={} {} -> {}", row.commodity, row.origin, row.destination);
                    }
                }
            }
            // Some opening merchants already earn transport fees and need no advance.
            // Check every purchase against the firm's actual payment and tariff hold.
            for (&id, lot) in w.freight.lots.range(before..) {
                let account = w.ledger.default_account(lot.owner()).unwrap().account_id;
                let market = &w.macro_economy.markets()[w.market_unit_at(&lot.origin).unwrap()].id;
                let reference = lot.purchase_reference();
                assert!(w.ledger.has_payment(&format!("purchase:{reference}"), account,
                    &Ledger::market_account_id(market), lot.purchase_centimes, "purchase", &reference));
                let held = w.ledger.held_import_duty(&format!("freight-lot:{id}"), account).unwrap();
                if let Some(order) = &lot.arbitrage {
                    assert_eq!(held, order.duty_total().unwrap());
                    paid_purchases += 1;
                } else {
                    assert_eq!(held, 0);
                    assert_eq!(w.equipment_invoice(lot, account, &reference).unwrap(), i128::from(lot.purchase_centimes));
                }
            }
            // Check the advance on dispatch day, before paid receipts age out.
            for m in &merchants {
                let id = format!("merchant-opening:{}", m.party.firm);
                let Some(payment) = w.ledger.payment(&id) else { continue };
                if payment.minute != w.clock.snapshot().total_minutes { continue; }
                let payer = w.ledger.default_account(CLEARING).unwrap().account_id;
                assert!(w.ledger.has_payment(
                    &id, payer, &m.party.account, payment.amount, "employer_reserve", &center(&w, &m.place),
                ));
                let (_, lot) = w.freight.lots.range(before..).find(|(_, lot)| lot.owner() == m.party.firm && lot.arbitrage.is_some()).unwrap();
                assert_eq!(payment.amount, lot.purchase_centimes + lot.dispatches[0].fare_centimes
                    + lot.marine_premium(&w.ledger) + lot.arbitrage.as_ref().unwrap().duty_total().unwrap());
                assert_eq!(lot.dispatches[0].mass_slots, Some(1));
                assert!(!w.work_opening.unfunded_regional_shop(&m.party.firm, &w.ledger));
                funded += 1;
            }
            let (purchases, sales, carriers) = w.ledger.freight_transaction_counts();
            assert_eq!(purchases, w.freight.lots.len());
            let credited = w.freight.lots.values().filter(|lot| lot.carrier_account_id.is_some()
                && matches!(lot.state, FreightState::Delivered { .. } | FreightState::Sold { .. })).count();
            assert_eq!(carriers, credited);
            // Each partial fill has its own receipt. Only the final receipt
            // closes a consignment; a retired marine loss is not a sale.
            let mut receipts = 0;
            for lot in w.freight.lots.values() {
                receipts += lot.fills().len();
                if let FreightState::Sold { destination, .. } = &lot.state {
                    let reference = lot.sale_reference(destination, w.transport.network());
                    assert!(w.ledger.payment(&format!("sale:{reference}")).is_some());
                    receipts += 1;
                    completed.insert(lot.id);
                }
            }
            assert_eq!(sales, receipts);
            let sales = completed.len();
            let (cash, base) = w.ledger.cash_conservation();
            eprintln!("day={day} sent={sent} sold={} delta={}", sales - sold, cash - base);
            sold = sales;
            if sold >= 3 && dispatch_days >= 3 && funded > 0 {
                break;
            }
        }
        w.validate_freight().unwrap();
        let goods: std::collections::BTreeSet<_> = w.freight.lots.values().filter_map(|lot| {
            let FreightState::Sold { destination, .. } = &lot.state else { return None };
            assert!(lot.arbitrage.is_some());
            assert_ne!(w.market_center_at(&lot.origin), w.market_center_at(destination));
            Some(lot.good.as_str())
        }).collect();
        eprintln!(
            "funded={funded} dispatch_days={dispatch_days} sold={sold} \
             merchant_sales={goods:?} wholesale_arrivals={wholesale:?}"
        );
        assert!(paid_purchases >= sold && dispatch_days >= 2 && sold >= 2);
    }
}
