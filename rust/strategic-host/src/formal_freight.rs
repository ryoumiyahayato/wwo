//! Personally owned and company-owned merchandise stays in one lot from market purchase through delivery and sale.
#[path = "formal_trade_arbitrage.rs"]
mod trade_arbitrage;
#[path = "formal_freight/measurement.rs"]
mod measurement;
#[path = "formal_freight/contact.rs"]
mod contact;
pub(in crate::formal_bootstrap) use contact::Contacts as MarketContacts;
#[path = "formal_freight/quay_cooling.rs"]
mod quay_cooling;
#[path = "formal_freight/intermodal.rs"]
mod intermodal;
pub(in crate::formal_bootstrap) use measurement::Comparisons;
#[path = "formal_freight/equipment.rs"]
mod equipment;
#[path = "formal_freight/retrofit.rs"]
mod retrofit;
#[path = "formal_freight/commissioning.rs"]
mod commissioning;
pub use retrofit::{FactoryStatement, KitFare, KitPayment, RetrofitCashQuote, RetrofitCashReceipt};
#[path = "formal_freight/logistics.rs"]
pub mod logistics;
use equipment::OwnedEquipment;
#[path = "formal_freight/marine_propulsion.rs"]
mod marine_propulsion;
pub(in crate::formal_bootstrap) use marine_propulsion::pooled_quay_open;

use super::{InitialWorld, market_party::FreightOwner};
use crate::{
    formal_bootstrap::bulk_trade::TradePolicy,
    formal_character,
    formal_ledger::{Ledger, MAX_AMOUNT, TRANSPORT_ACCOUNT},
    formal_save::invalid,
    transport::{operations::{Plan, Traffic}, ModeSet},
};
use serde::{Deserialize, Serialize};
use super::{army::MILITARY_GOODS, market_party::OrgId,
    regime::DistrictAction, organization_diplomacy::Conflict, MINUTES_PER_DAY};
use crate::{administrative::{AdminId, AdminStateTable, MilitaryConcession},
    military_grid::MilitaryCell};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreightSaleQuote {
    pub unit_centimes: i64,
    pub amount_centimes: i64,
    pub quantity_milli: i64,
    pub remaining_milli: i64,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FreightBook {
    lots: BTreeMap<u64, FreightLot>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    quay:BTreeMap<u64,quay_cooling::Booking>,
    #[serde(default,skip_serializing_if="intermodal::Bills::empty")]
    bills:intermodal::Bills,
    #[serde(default,skip_serializing_if="trade_arbitrage::trains::Trains::empty")]
    trains:trade_arbitrage::trains::Trains,
    #[serde(default,skip_serializing_if="trade_arbitrage::inquiries::Desk::empty")]
    inquiries:trade_arbitrage::inquiries::Desk,
    // These lots transfer depot-owned stock rather than buying market stock.
    // Keep their invoices separate from commercial purchase/sale counts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    depot_lots: BTreeMap<u64, FreightLot>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    standing: BTreeMap<u64, logistics::StandingRoute>,
    #[serde(default, skip_serializing_if = "freight_count_is_zero")]
    standing_sequence: u64,
    // Actual settled, autonomous spot sales; no goods, cash, credit or reservations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    commercial_samples: Vec<trade_arbitrage::SettledTrade>,
    // Only explicitly addressed allocations. Untagged direct transfers,
    // personal consignments and commercial lots never enter this book.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    army_orders: BTreeMap<String, ArmyOrder>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    delivered: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    missed: BTreeMap<String, BTreeMap<String, (i64, i64)>>,
    #[serde(default, skip_serializing_if = "freight_count_is_zero")]
    settled: u64,
    #[serde(skip)]
    moving: BTreeMap<u64, u64>, // reservation -> lot; rebuilt on restore
    #[serde(skip)]
    awaiting_bid: BTreeSet<u64>,
    // Runtime-only invalidation; native saves retain their existing freight layout.
    #[serde(skip)]
    network_geometry_revision: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FreightLot {
    pub id: u64,
    pub good: String,
    pub quantity_milli: i64,
    pub origin: String,
    pub purchase_centimes: i64,
    pub freight_centimes: i64,
    /// Carrier of the latest dispatch. A forwarded lot can change carriers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carrier_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consignee_army: Option<String>,
    pub state: FreightState,
    owner: String,
    purchase_unit_price: i64,
    /// Signed retail ask. Original retail receipts have no tick suffix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retail_ticks: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arbitrage: Option<trade_arbitrage::Consignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    equipment: Option<OwnedEquipment>,
    dispatches: Vec<Dispatch>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dispatch {
    #[serde(default)]
    lost_milli:i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ordinary_marine_loss: Option<i64>,
    reservation_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    carrier_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mass_slots: Option<u32>,
    from: String,
    to: String,
    fare_centimes: i64,
    refund_centimes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    landed: Option<String>,
}

impl Dispatch {
    fn posted_fare(&self, ledger: &Ledger, payer: &str) -> io::Result<i64> {
        let id = self.reservation_id;
        ledger.posted_amount(
            &format!("transport:fare:{id}"), payer, TRANSPORT_ACCOUNT,
            "transport_fare", &format!("transport:{id}"),
        ).filter(|&paid| paid == self.fare_centimes)
            .ok_or_else(|| invalid("货批与实收运费凭证不符。"))
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum FreightState {
    Purchased,
    InTransit {
        reservation_id: u64,
        destination: String,
    },
    Interrupted {
        place: String,
    },
    Delivered {
        destination: String,
    },
    Sold {
        destination: String,
        revenue_centimes: i64,
        net_centimes: i64,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PartialSale {
    quantity: i64,
    revenue: i64,
}

impl PartialSale {
    fn reference(&self, id: u64, destination: &str, index: usize) -> String {
        format!("freight-lot:{id}:{destination}:partial:{index}:{}", self.quantity)
    }
}

impl FreightLot {
    pub(in crate::formal_bootstrap) fn is_open_merchandise(&self) -> bool {
        self.equipment.is_none() && self.quantity_milli > 0
            && !matches!(self.state, FreightState::Sold { .. })
    }
    #[cfg(test)]
    pub(super) fn has_partial_sale(&self) -> bool { !self.fills().is_empty() }

    fn fills(&self) -> &[PartialSale] {
        self.arbitrage.as_ref().map_or(&[], |terms| &terms.fills)
    }

    // Unsold lots expose only the goods still held. Purchase and dispatch
    // receipts always refer to the original load, as does the final sale summary.
    fn purchase_quantity(&self) -> i64 {
        if matches!(self.state, FreightState::Sold { .. }) { return self.quantity_milli; }
        self.dispatches.iter().fold(self.fills().iter().fold(self.quantity_milli, |q, f| q.saturating_add(f.quantity)),|q,d|q.saturating_add(d.lost_milli))
    }

    /// Most recent dispatch in thousandths: sent, recorded losses, arrival if identifiable.
    /// The manifest deducts previous fills only on onward dispatches. Quayside
    /// expiry shares the loss counter and can erase the initial landed quantity.
    pub fn last_dispatch_quantities(&self) -> Option<(i64, i64, Option<i64>)> {
        let (last, earlier) = self.dispatches.split_last()?;
        let mut sent = self.purchase_quantity();
        if !earlier.is_empty() {
            for fill in self.fills() { sent = sent.checked_sub(fill.quantity)?; }
            for leg in earlier { sent = sent.checked_sub(leg.lost_milli)?; }
        }
        if sent <= 0 || !(0..=sent).contains(&last.lost_milli) { return None; }
        let expiry_ambiguous = self.quantity_milli == 0 && last.lost_milli > 0
            && crate::formal_macro::cold_chain::limits(&self.good).is_some();
        let landed = (last.landed.is_some() && !expiry_ambiguous).then_some(sent - last.lost_milli);
        Some((sent, last.lost_milli, landed))
    }

    fn marine_contract(&self, ledger: &Ledger) -> Option<(String, String, i64)> {
        let reference = format!("freight-lot:{}",self.id);
        let receipt = format!("marine-premium:{reference}");
        let owner = ledger.payment_party(&receipt,true)?;
        let payer = ledger.default_account(owner)?.account_id.to_owned();
        let premium = ledger.posted_amount(&receipt,&payer,crate::formal_ledger::MARINE_MUTUAL,
            "marine_premium",&reference)?;
        Some((reference,payer,premium))
    }

    fn marine_premium(&self, ledger: &Ledger) -> i64 {
        self.marine_contract(ledger).map_or(0,|(_,_,premium)|premium)
    }

    pub fn owner(&self) -> &str { &self.owner }

    pub(in crate::formal_bootstrap) fn diverted_sale(&self, net:&crate::transport::TransportNetwork)->Option<i64> {
        let FreightState::Sold{destination,net_centimes,..}=&self.state else {return None;};
        let leg=self.dispatches.last()?;
        (net.routing_node(&leg.to)!=net.routing_node(destination)).then_some(*net_centimes)
    }

    pub(in crate::formal_bootstrap) fn lost_lot_cost(&self,ledger:&Ledger)->i64 {
        let claim=ledger.payment(&format!("marine-claim:freight-lot:{}",self.id)).map_or(0,|p|p.amount);
        let proceeds=self.fills().iter().map(|f| f.revenue).fold(0i64,i64::saturating_add);
        (self.purchase_centimes.saturating_add(self.freight_centimes)
            .saturating_add(self.marine_premium(ledger))-claim-proceeds).max(0)
    }

    fn dispatch_origin(&self) -> io::Result<&str> {
        match &self.state {
            FreightState::Purchased => Ok(&self.origin),
            FreightState::Interrupted { place } => Ok(place),
            FreightState::Delivered { destination } => Ok(destination),
            _ => Err(invalid("在途或已出售的货批不能发运。")),
        }
    }

    // A held lot may be sold where custody actually ended. The original
    // dispatch never becomes a delivery or earns a carrier supplement.
    fn sale_place(&self) -> io::Result<&str> {
        match &self.state {
            FreightState::Interrupted { place } => Ok(place),
            _ => self.delivery(),
        }
    }

    fn sale_reference(&self, destination: &str, network: &crate::transport::TransportNetwork) -> String {
        let mut reference = format!("freight-lot:{}:{destination}", self.id);
        if let Some(leg) = self.dispatches.last() {
            if network.routing_node(&leg.to) != network.routing_node(destination) {
                reference.push_str(&format!(":held:{}:{}", leg.reservation_id, leg.to));
            }
        }
        reference
    }

    fn delivery(&self) -> io::Result<&str> {
        match &self.state {
            FreightState::Delivered { destination } => Ok(destination),
            _ => Err(invalid("货批尚未交割或已出售。")),
        }
    }

    #[cfg(test)]
    pub(crate) fn test_purchase_reference(&self) -> String { self.purchase_reference() }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn test_equipment_terms(
        &self, ledger: &Ledger,
    ) -> io::Result<(&str, &str, Option<i64>, i64, i64, i64)> {
        let e = self.equipment.as_ref().ok_or_else(|| invalid("missing equipment terms"))?;
        let payer = ledger.default_account(&self.owner).ok_or_else(|| invalid("missing equipment payer"))?;
        let mut fare = 0;
        for dispatch in &self.dispatches {
            fare += dispatch.posted_fare(ledger, payer.account_id)? - dispatch.refund_centimes;
        }
        assert_eq!(fare, self.freight_centimes);
        let receipt = format!("purchase:{}", self.purchase_reference());
        let payment = ledger.payment(&receipt).ok_or_else(|| invalid("missing equipment purchase"))?;
        assert_eq!(payment.amount, self.purchase_centimes);
        assert_eq!(ledger.payment_party(&receipt, true), Some(self.owner()));
        assert!(ledger.has_payment_batch(&e.hold));
        if e.source_stock == e.destination_stock {
            assert!(self.dispatches.is_empty() && e.duties.is_empty() && fare == 0);
            assert!(matches!(&self.state, FreightState::Delivered { destination } if destination == &self.origin));
        }
        Ok((&e.source_stock, &e.destination_stock, e.installed_minute, payment.minute,
            self.purchase_quantity(), e.duties.iter().map(|(_, amount)| amount).sum()))
    }

    fn purchase_reference(&self) -> String {
        let reference = format!(
            "freight-lot:{}:{}:{}:{}:{}",
            self.id, self.origin, self.good, self.purchase_quantity(), self.purchase_unit_price
        );
        // A routed invoice cannot be replayed as a same-center handover.
        if let Some(e) = self.equipment.as_ref()
            .filter(|e| e.is_conversion() && e.source_stock == e.destination_stock)
        {
            return format!("{reference}:local:{}:{}", e.source_stock, e.hold);
        }
        match &self.arbitrage {
            Some(order) => format!("{reference}:arbitrage:{}:{}", order.ticks, order.bid),
            None => match self.retail_ticks {
                Some(ticks) => format!("{reference}:retail:{ticks}"),
                None => reference,
            },
        }
    }
}

fn freight_count_is_zero(id: &u64) -> bool { *id == 0 }

// Called only for a completed, uninstalled conversion ticket. Mark the
// review before testing access, including a refusal at the final leg.
fn review_kit(ticket: u64, now: i64, paid: Option<i64>, reviewed: &mut BTreeSet<u64>,
    allowed: impl FnOnce() -> bool) -> bool {
    now % MINUTES_PER_DAY == 0 && paid.is_some_and(|at| at < now)
        && reviewed.insert(ticket) && allowed()
}

// Intersect the integer ticks displaying this price with those invoicing this
// amount. Old receipts record neither the fractional ask nor any lower cap.
fn legacy_retail_matches(quantity: i64, displayed: i64, paid: i64) -> bool {
    if !(1..=MAX_AMOUNT).contains(&quantity) || displayed <= 0 || !(1..=MAX_AMOUNT).contains(&paid) {
        return false;
    }
    let scale = i128::from(crate::formal_macro::PRICE_SCALE);
    let center = i128::from(displayed) * scale;
    let low = (center - scale / 2).max(scale);
    let high = (center + scale / 2 - 1).min(i128::from(i64::MAX));
    let amount = i128::from(paid);
    let divisor = 1000 * scale;
    let q = i128::from(quantity);
    low.max((amount - 1) * divisor / q + 1) <= high.min(amount * divisor / q)
}

impl FreightBook {
    fn next_id(&self) -> io::Result<u64> {
        self.settled.checked_add(self.lots.len() as u64).and_then(|n| n.checked_add(1))
            .ok_or_else(|| invalid("货批编号耗尽。"))
    }
}

impl InitialWorld {
    pub(super) fn close_receipts(&mut self, now: i64) -> io::Result<()> {
        use crate::formal_ledger::WINDOW;
        if now <= WINDOW { return Ok(()); }
        let mut live = self.intraday.receipts.take().unwrap_or_default();
        self.close_action_history(now)?;
        self.close_construction(now - WINDOW, &mut live)?;
        self.enterprises.close_deliveries(now - WINDOW, &self.ledger);
        self.close_procurements(now - WINDOW);
        self.close_event_receipts(now - WINDOW);
        self.negotiations.close_payments(now - WINDOW, &self.ledger, &mut live);
        self.close_action_payments(now - WINDOW, &mut live);
        self.close_organization_capital(now - WINDOW, &mut live);
        self.organization_members.retain_current_sessions(&self.ledger, &mut live);
        self.retain_subscription_payments(&mut live);
        self.macro_economy.retain_cart_receipts(now-WINDOW,&mut live);
        self.retain_council_agreements(&mut live);
        self.close_district_history(now, &mut live);
        self.dynamic_crises.close_history(now / crate::formal_clock::MINUTES_PER_DAY,
            &self.referenced_crises(), &self.ledger, &mut live);
        let mut days = self.activity.work_days().collect::<BTreeSet<_>>();
        for (order, _, delivered) in self.enterprises.material_deliveries() {
            days.extend([order.day, delivered]);
        }
        self.close_counter_history(now - WINDOW);
        self.ledger.wage_dependencies(now - WINDOW, &mut days, &mut live, self.intraday.wages.take());
        // Open estates may reverse a write-off. A closed, zero-cash award is
        // not a payment reference and should not pin work detail forever.
        live.references.extend(self.finance.auctions.active.values().flat_map(|lot|lot.claims.keys())
            .filter(|id| id.starts_with("work:")).cloned());
        live.references.extend(self.finance.auctions.sales().flat_map(|(lot,_)|lot.claims.iter())
            .filter(|(id, c)| c.paid > 0 && id.starts_with("work:")).map(|(id, _)| id.clone()));
        self.retain_evening_work(&mut live);
        self.wages.close_history(now - WINDOW, &days, &mut live)?;
        self.finance.close_debts(&self.ledger, now - WINDOW, &mut live);
        self.finance.private_credit.close_history(now - WINDOW, &self.ledger,&self.finance.auctions);
        live.ids.extend(self.finance.private_credit.flows.values().filter(|r| self.finance.private_credit.retain_finance_flow(r) && self.finance.auctions.pin_auction_flow(&r.id)).map(|r| r.id.clone()));
        live.references.extend(self.macro_economy.shipment_rows()
            .chain(self.macro_economy.last_arrivals()).chain(self.macro_economy.settled_cargo()).map(|s| s.id.clone()));
        live.references.extend(self.holdings.values().flat_map(|goods| goods.values())
            .flat_map(|holding| holding.live_records()).chain(self.livelihood.live_records()).chain(self.enterprises.contested_records()).map(str::to_owned));
        live.ids.extend(self.final_fares());
        if let Some(book) = self.macro_economy.local.get(crate::formal_macro::paris_lighting::CENTER)
            .and_then(|node| node.avenue_carbons.as_deref()) {
            book.retain(&mut live);
        }
        live.ids.extend(self.transport.fleet_receipts());
        self.transport.retain_population_fare_books(self.open_population_contract_ids(),&mut live);
        live.references.extend(self.active_population_ticket_references());
        live.ids.extend(self.workshop_license_receipts());
        live.ids.extend(self.destroyer_receipts());
        live.ids.extend(self.phone_receipts());
        live.ids.extend(self.bridge_receipts());
        live.references.extend(self.transport.reservation_ids().map(|id| format!("transport:{id}")));
        live.ids.extend(self.transport.reservation_ids().flat_map(|id|
            self.transport.booked_bunker_calls(id).filter(|(_,_,_,_,boarded)| *boarded)
                .map(move |(index,_,_,_,_)| format!("marine_bunker_call:{id}:{index}"))));
        live.references.extend(self.freight.depot_lots.values().flat_map(|lot|
            lot.dispatches.iter().map(|leg| format!("transport:{}",leg.reservation_id))));
        let ledger = &self.ledger;
        let pending_ocean_bills = self.pending_ocean_bills();
        let mut comparison_lots=self.technology_v2.comparisons.pins();
        comparison_lots.extend(self.freight.trains.pins());
        comparison_lots.extend(self.technology_v2.train_lessons.values().flat_map(|b|b.values().flatten().map(|r|r.0)));
        comparison_lots.extend(self.freight.inquiries.pins());
        comparison_lots.extend(self.technology_v2.dealings.pins());
        live.ids.extend(self.freight.inquiries.receipts());
        comparison_lots.extend(self.technology_v2.measured.values().map(|r|r.0));
        let through_lots=self.freight.bills.pins();
        let retired = &mut self.freight.settled;
        self.freight.lots.retain(|id, lot| {
            let mut ids = vec![format!("purchase:{}", lot.purchase_reference()), format!("arbitrage-funding:{id}")];
            if lot.marine_premium(ledger) > 0 {
                ids.extend([format!("marine-premium:freight-lot:{id}"), format!("marine-claim:freight-lot:{id}")]);
            }
            if let Some(dues) = lot.arbitrage.as_ref().and_then(|terms| terms.duties.as_ref()) {
                ids.push(format!("spot-freight:{id}"));
                ids.extend((0..dues.len()).map(|i| format!("arrival-duty:freight-lot:{id}:{i}")));
            }
            if let Some(place) = lot.dispatches.first().and_then(|d| d.landed.as_deref()) {
                for (i, fill) in lot.fills().iter().enumerate() {
                    let reference = fill.reference(*id, place, i);
                    ids.push(format!("sale:{reference}"));
                    if i > 0 { ids.push(format!("arbitrage-funding:{reference}")); }
                }
            }
            for dispatch in &lot.dispatches {
                if let Some(equipment) = &lot.equipment {
                    ids.push(equipment.hold.clone());
                    for i in 0..equipment.duties.len() { ids.push(format!("equipment-duty:{}:{i}",dispatch.reservation_id)); }
                }
                for kind in ["fare", "refund", "carrier"] {
                    ids.push(format!("transport:{kind}:{}", dispatch.reservation_id));
                }
            }
            if let FreightState::Sold { destination, .. } = &lot.state {
                let sale = format!("sale:{}", lot.sale_reference(destination, self.transport.network()));
                ids.push(sale.clone());
                if !lot.fills().is_empty() { ids.push(format!("arbitrage-funding:freight-lot:{id}:{destination}")); }
                if !comparison_lots.contains(id) && !through_lots.contains(id) && ledger.payment_minute(&sale).is_some_and(|m| m < now - WINDOW)
                    && !pending_ocean_bills.contains(id)
                    && !ids.iter().any(|id| ledger.disputed(id)) {
                    *retired += 1;
                    return false;
                }
            }
            if lot.dispatches.first().and_then(|d|d.ordinary_marine_loss).is_some_and(|at| at < now-WINDOW)
                && !comparison_lots.contains(id) && !through_lots.contains(id)
                && !pending_ocean_bills.contains(id) && !ids.iter().any(|id|ledger.disputed(id)) {
                *retired += 1;
                return false;
            }
            live.ids.extend(ids);
            true
        });
        let lots=&self.freight.lots;
        self.armies.retain_farm_sets(|id|lots.contains_key(id));
        self.freight.quay.retain(|id,_|lots.contains_key(id));
        self.freight.bills.retain(lots);
        self.freight.trains.retain(lots,&mut live);
        for b in self.freight.quay.values() {live.ids.extend(b.receipts());}
        // A retained conversion leg keeps the equipment invoice in the same atomic batch.
        for line in self.enterprises.lines.values() {
            live.ids.extend(line.state.contracts().map(|job| job.receipt(line.state.key())));
        }
        self.finance.auctions.pin_title_proofs(&mut live);
        self.ledger.close_history(now, live)?;
        self.finance.auctions.finish_auction_cash(&mut self.finance.private_credit,&self.ledger)?;
        self.finance.private_credit.finish_clearing_cash(&self.ledger);
        self.finance.auctions.close_wage_loss_proofs(&self.wages)?;
        self.finance.finalize_reserve_history(&self.ledger)
    }

    // Personal cargo changes title, not its purchase or the payer of a
    // dispatch already under way. State estates retain sealed custody.
    pub(super) fn vest_freight(&mut self, former: &str, heir: &str) {
        for lot in self.freight.lots.values_mut().filter(|l| l.owner == former
            && !matches!(l.state, FreightState::Sold { .. })) {
            self.technology_v2.dealings.clear(lot.id);
            lot.owner = heir.to_owned();
        }
    }

    pub fn treasury_freight_lots<'a>(&'a self, government: &'a str) -> impl Iterator<Item = &'a FreightLot> {
        self.freight.lots.values().filter(move |lot| self.estates.settled(&lot.owner)
            && self.estate_owner(&lot.owner) == government && !matches!(lot.state, FreightState::Sold { .. }))
    }

    pub fn freight_lots(&self) -> impl DoubleEndedIterator<Item = &FreightLot> {
        self.freight.lots.values().filter(|lot| self.can_manage_lot(lot))
    }

    pub(in crate::formal_bootstrap) fn allocation_lots(&self) -> impl Iterator<Item = &FreightLot> {
        self.freight.lots.values()
    }

    pub(in crate::formal_bootstrap) fn allocation_lot(&self, id: u64) -> Option<&FreightLot> {
        self.freight.lots.get(&id)
    }

    pub fn freight_for_reservation(&self, reservation: u64) -> Option<&FreightLot> {
        let lot = self.freight.lots.get(self.freight.moving.get(&reservation)?)?;
        self.can_manage_lot(lot).then_some(lot)
    }

    fn can_manage_lot(&self, lot: &FreightLot) -> bool {
        lot.equipment.is_none() && self.player_alive() && (lot.owner == self.player || self.work_opening.organization(&lot.owner)
            .is_some_and(|org| self.org_can_operate(org, &self.player)))
    }

    fn owned_lot(&self, id: u64) -> io::Result<&FreightLot> {
        self.freight
            .lots
            .get(&id)
            .filter(|lot| self.can_manage_lot(lot))
            .ok_or_else(|| invalid("货批不存在或当前人物无权处置。"))
    }

    pub fn buy_freight(
        &mut self,
        good: &str,
        quantity_milli: i64,
        quoted_unit_price: i64,
    ) -> io::Result<u64> {
        self.buy_owned_freight(FreightOwner::Person(self.player.clone()), good, quantity_milli, quoted_unit_price)
    }

    pub fn organization_freight_offer(&self, shop: &str, good: &str, quantity_milli: Option<i64>) -> Option<(i64, i64, i64)> {
        let org = self.organization(shop)?;
        if !org.is_merchant() || !self.org_can_operate(shop, &self.player)
            || self.player_current_place()? != org.place || !org.goods.iter().any(|id| id == good) {
            return None;
        }
        let unit = self.market_unit_at(&org.place)?;
        let center = self.stock_center(unit, &org.place);
        let price = self.retail_quote_at(unit, &center, good, 1).ok()?.unit_centimes;
        let qty = quantity_milli.unwrap_or_else(|| (1000 + price - 1) / price);
        let key=format!("trade:{good}");
        if self.org_registry.allocation.stopped(shop,&key)
            || !self.covered_by_known_demand(shop,good,qty) {return None;}
        self.macro_economy.freight_mass(good).ok()?.slots_milli(qty).ok()?;
        let amount = self.retail_quote_at(unit, &center, good, qty).ok()?.amount_centimes;
        let party = self.market_firm(&self.market_org_id(shop).ok()?).ok()?;
        (self.ledger.default_account(&party.firm)?.available >= amount).then_some((qty, price, amount))
    }

    pub fn buy_organization_freight(&mut self, shop: &str, good: &str, quantity_milli: i64, price: i64) -> io::Result<u64> {
        let (qty, current, _) = self.organization_freight_offer(shop, good, Some(quantity_milli)).ok_or_else(|| invalid("企业当前无法现场购货。"))?;
        if current != price { return Err(invalid("购货报价已变动。")); }
        let party = self.market_firm(&self.market_org_id(shop)?)?;
        let key = format!("trade:{good}");
        let book = &self.org_registry.allocation;
        if book.stopped(shop,&key) || (!book.pending(shop,&key) && self.allocation_room(shop)==0) {
            return Err(invalid("商号已停办此业务或没有空余执行名额。"));
        }
        let id = self.buy_owned_freight(FreightOwner::Organization(party), good, qty, price)?;
        self.org_registry.allocation.bind_cargo(shop,good,id);
        Ok(id)
    }

    fn buy_owned_freight(&mut self, owner: FreightOwner, good: &str, quantity_milli: i64, quoted_unit_price: i64) -> io::Result<u64> {
        if !self.player_alive() || self.passenger_in_transit() {
            return Err(invalid("人物当前无法在场办理购货。"));
        }
        self.macro_economy.freight_mass(good)?.slots_milli(quantity_milli)?;
        let origin = self.last_station().to_owned();
        let unit = self.market_unit_at(&origin)
            .ok_or_else(|| invalid("当前地点没有正式统计市场。"))?.to_owned();
        let market = self
            .macro_economy
            .markets()
            .get(&unit)
            .ok_or_else(|| invalid("当前统计市场不存在。"))?
            .id
            .clone();
        let id = self.freight.next_id()?;
        let center = self.stock_center(&unit, &origin);
        let quote = self.retail_quote_at(&unit, &center, good, quantity_milli)?;
        let retail_ticks = Some(
            self.macro_economy.local[&center].goods[good].ask_ticks_at(quote.unit_centimes));
        let mut lot = FreightLot {
            id,
            origin,
            owner: owner.ledger_owner(),
            good: good.into(),
            quantity_milli,
            purchase_unit_price: quoted_unit_price,
            retail_ticks,
            arbitrage: None,
            equipment: None,
            purchase_centimes: 0,
            freight_centimes: 0,
            carrier_account_id: None,
            consignee_army: None,
            state: FreightState::Purchased,
            dispatches: Vec::new(),
        };
        let reference = lot.purchase_reference();
        let available = self
            .ledger.default_account(&lot.owner)
            .ok_or_else(|| invalid("缺少货主现金账户。"))?
            .available;
        let day =
            u32::try_from(self.clock.current_day()).map_err(|_| invalid("正式日期超出范围。"))?;
        let minute = self.clock.snapshot().total_minutes;
        let (paid, character) = self.macro_economy.sell_existing_stock(
            &unit,
            &market,
            quote,
            quoted_unit_price,
            |amount| {
                let character = (lot.owner == self.player).then(|| formal_character::assess_purchase(
                    &self.player,
                    &self.identities,
                    day,
                    &self.character,
                    &market,
                    amount as u64,
                    available as u64,
                )).transpose().map_err(io::Error::other)?;
                self.ledger
                    .buy_from_market(&lot.owner, &market, &reference, amount, minute)?;
                Ok(character)
            },
        )?;
        if let Some(character) = character { self.character = character; }
        lot.purchase_centimes = paid;
        self.freight.lots.insert(id, lot);
        Ok(id)
    }

    fn freight_departure(&self, id: u64) -> io::Result<(&str, u32)> {
        let lot = self.owned_lot(id)?;
        let from = lot.dispatch_origin()?;
        if matches!(lot.state, FreightState::Purchased)
            && (self.passenger_in_transit() || self.last_station() != from)
        {
            return Err(invalid("首次发运须在购货地交货。"));
        }
        Ok((from, self.macro_economy.freight_mass(&lot.good)?.slots_milli(lot.quantity_milli)?))
    }

    fn freight_trade_modes(&self, lot: &FreightLot, from: &str, to: &str, policy: &TradePolicy) -> Option<ModeSet> {
        let network = self.transport.network();
        let origin = network.routing_node(&lot.origin)?;
        let from = network.routing_node(from)?;
        let to = network.routing_node(to)?;
        // Forwarding the same owned lot cannot erase its original trading source.
        Some(policy.modes_for_good(origin, to, None, &lot.good)?
            .intersection(policy.modes_for_good(from, to, None, &lot.good)?))
    }

    pub fn quote_freight(&mut self, id: u64, to: &str, modes: ModeSet) -> io::Result<Plan> {
        let (from, units) = self.freight_departure(id)?;
        if self.transport.network().routing_node(from) == self.transport.network().routing_node(to) {
            return Err(invalid("货运目的地须不同于出发地。"));
        }
        let allowed = self.freight_trade_modes(&self.freight.lots[&id], from, to, &self.trade_policy())
            .ok_or_else(|| invalid("现行贸易限制禁止本批货物发运。"))?;
        let from = from.to_owned();
        let origin = self.freight.lots[&id].origin.clone();
        let lot=&self.freight.lots[&id];
        let grams=self.macro_economy.freight_mass(&lot.good)?.grams_milli(lot.quantity_milli)?;
        let plan = self.transport
            .quote_weighed(&from,to,Some(&origin),modes.intersection(allowed),units,
                self.clock.snapshot().total_minutes,Traffic::PlayerFreight,Some(grams))?;
        self.macro_economy.quote_pooled_sea(&self.transport, plan, Traffic::PlayerFreight, i64::MAX)
    }

    pub fn dispatch_freight(&mut self, id: u64, to: &str, modes: ModeSet) -> io::Result<u64> {
        let plan = self.quote_freight(id, to, modes)?;
        self.dispatch_quoted_freight(id, plan)
    }

    pub fn dispatch_quoted_freight(&mut self, id: u64, plan: Plan) -> io::Result<u64> {
        let (location,units)=self.freight_departure(id)?;
        let location=location.to_owned();
        self.dispatch_authorized_lot(id,plan,&location,units)
    }

    fn dispatch_authorized_lot(&mut self,id:u64,plan:Plan,location:&str,units:u32)->io::Result<u64> {
        let lot=&self.freight.lots[&id];
        let fuel = self.marine_manifest(&plan, &lot.good, lot.quantity_milli)?;
        let plan = if fuel.is_none() {
            self.macro_economy.quote_pooled_sea(&self.transport, plan, Traffic::PlayerFreight, i64::MAX)?
        } else { plan };
        let plan=plan.with_goods(self.macro_economy.freight_mass(&lot.good)?.grams_milli(lot.quantity_milli)?);
        if self.named_cargo_yield(lot,plan.arrival_minute())==0. {
            return Err(invalid("此批鲜货无法在变质前抵达。"));
        }
        if !plan.canal_dues_allowed(&self.ledger,true){return Err(invalid("运河经营方无法收款。"));}
        if self.transport.network().routing_node(location) != Some(plan.route().from.as_str()) || units != plan.load_units() {
            return Err(invalid("运输报价与本批货物的所在地或载荷不符。"));
        }
        let origin = &self.freight.lots[&id].origin;
        if self.transport.network().routing_node(plan.naval_origin()) != self.transport.network().routing_node(origin) {
            return Err(invalid("运输报价未保留本批货物的原始货源地，请重新查询。"));
        }
        let allowed = self.freight_trade_modes(&self.freight.lots[&id], location, &plan.route().to, &self.trade_policy());
        if allowed.is_none_or(|modes| plan.route().legs.iter().any(|leg| !modes.contains(leg.mode))) {
            return Err(invalid("现行贸易限制禁止本批货物发运，请重新查询。"));
        }
        let carrier_account_id = &plan.route().carrier_account_id;
        if carrier_account_id.as_deref().is_some_and(|id| !self.ledger.is_carrier_account(id)) {
            return Err(invalid("承运人收款账户无效。"));
        }
        let fare = plan.fare_centimes();
        if let Some(e)=&lot.equipment {
            let operator=self.equipment_operator(lot).ok_or_else(||invalid("设备货主、原付款人与现运营方不符。"))?;
            let extra=lot.equipment_offer(&e.organization)
                .filter(|(key,_,_,_)|self.org_registry.allocation.pending(operator,key))
                .map_or(0,|(_,cap,quoted,_)|cap.min(quoted));
            if !matches!(lot.state,FreightState::Interrupted{..})
                || lot.dispatches.first().is_none_or(|d|d.to!=plan.route().to)
                || fare>lot.freight_room().saturating_add(extra) {
                return Err(invalid("续运须保持原设备目的地，超额运费须另行核准。"));
            }
        }
        self.freight.lots[&id]
            .freight_centimes
            .checked_add(fare)
            .filter(|n| *n <= MAX_AMOUNT)
            .ok_or_else(|| invalid("累计托运费超出正式范围。"))?;
        let lot = &self.freight.lots[&id];
        let prior_contract = if let Some((hold, bid)) = lot.arbitrage_hold() {
            let destination = lot.delivery()?;
            let unit = self.market_unit_at(destination).ok_or_else(|| invalid("missing previous bid market"))?;
            let account = Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
            let duty_id = format!("freight-lot:{id}");
            if self.ledger.held_destination_order(&duty_id, &account)? != bid
                || self.ledger.held_import_duty(&duty_id, &account)? != 0 {
                return Err(invalid("cannot readdress cargo with inconsistent prior agreement"));
            }
            Some((duty_id, hold, account, bid))
        } else { None };
        let plan = plan.with_merchant_cover(false);
        let plan = if let Some(ref bunker) = fuel {
            let calls = self.bunker_calls(bunker,plan.quoted_bunker_fare());
            plan.with_bunker_calls(calls)
        } else { plan };
        let reservation_id = self.transport.reserve_freight(plan)?;
        let payer = self.freight.lots[&id].owner.clone();
        let paid = if let Some(fuel) = fuel {
            self.settle_marine_passage(&payer, fare, reservation_id, fuel)
        } else { self.pay_passage(&payer, fare, reservation_id) };
        if let Err(error) = paid {
            self.transport.finish(reservation_id);
            return Err(error);
        }
        if let Some((duty_id, hold, account, bid)) = prior_contract {
            self.ledger.cancel_destination_order(&duty_id, &hold, &account, bid, 0)?;
        }
        self.record_dispatch(id, reservation_id);
        Ok(reservation_id)
    }

    fn record_dispatch(&mut self, id: u64, reservation_id: u64) {
        self.clear_train_sample(id);
        self.technology_v2.dealings.clear(id);
        let plan = self.transport.plan(reservation_id).expect("reserved freight");
        let from = plan.route().from.clone();
        let to = plan.route().to.clone();
        let carrier_account_id = plan.route().carrier_account_id.clone();
        let fare = plan.fare_centimes();
        let units = plan.load_units();
        self.freight.awaiting_bid.remove(&id);
        let lot = self.freight.lots.get_mut(&id).expect("quoted owned lot");
        lot.dispatches.push(Dispatch {
            lost_milli:0, ordinary_marine_loss:None,
            reservation_id,
            carrier_account_id: carrier_account_id.clone(),
            mass_slots: Some(units),
            from,
            to: to.clone(),
            fare_centimes: fare,
            refund_centimes: 0,
            landed: None,
        });
        lot.carrier_account_id = carrier_account_id;
        lot.freight_centimes += fare;
        lot.state = FreightState::InTransit {
            reservation_id,
            destination: to,
        };
        self.freight.moving.insert(reservation_id, id);
        self.reserve_quay(id);
        self.mark_through_cargo(id);
    }

    pub(super) fn hold_restricted_freight(&mut self, policy: &TradePolicy) -> io::Result<()> {
        self.hold_restricted_arms(policy)?;
        for (&reservation, &id) in &self.freight.moving {
            if self.intraday.blocked_kits.contains(&reservation) { continue; }
            let lot = &self.freight.lots[&id];
            let dispatch = lot.dispatches.last().expect("dispatched freight lot");
            let allowed = self.freight_trade_modes(lot, &dispatch.from, &dispatch.to, policy);
            if allowed.is_none_or(|modes| self.transport.remaining_modes(reservation).any(|mode| !modes.contains(mode))) {
                self.transport.stop(reservation)?;
            }
        }
        for lot in self.freight.depot_lots.values() {
            let FreightState::InTransit { reservation_id, .. } = lot.state else { continue; };
            let dispatch = lot.dispatches.last().expect("dispatched depot lot");
            if self.freight_trade_modes(lot, &dispatch.from, &dispatch.to, policy).is_none_or(|modes|
                self.transport.remaining_modes(reservation_id).any(|mode| !modes.contains(mode)))
            {
                self.transport.stop(reservation_id)?;
            }
        }
        self.settle_freight()
    }

    fn named_cargo_yield(&self,lot:&FreightLot,at:i64)->f64 {
        if crate::formal_macro::cold_chain::limits(&lot.good).is_none(){return 1.}
        let Some(start)=self.ledger.payment_minute(&format!("purchase:{}",lot.purchase_reference())) else{return 0.};
        crate::formal_macro::cold_chain::retention(&lot.good,at.saturating_sub(start),self.quay_minutes(lot,at))
    }

    // A stalled offer can also expire on the quay. Release its unspent bid, never
    // mint a synthetic sale just to retire the consignment. Receipts remain gross.
    fn retire_expired_quayside(&mut self,id:u64)->io::Result<()> {
        let Some(lot)=self.freight.lots.get(&id) else{return Ok(())};
        if lot.quantity_milli<=0 || lot.sale_place().is_err() ||
            self.named_cargo_yield(lot,self.clock.snapshot().total_minutes)>0. {return Ok(())}
        if let Some((hold,bid))=lot.arbitrage_hold(){
            let unit=self.market_unit_at(lot.delivery()?).ok_or_else(||invalid("missing consignment market"))?;
            let account=Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
            self.finance.trade_ledger(&mut self.ledger)?.cancel_destination_order(&format!("freight-lot:{id}"),&hold,&account,bid,0)?;
        }
        let lot=self.freight.lots.get_mut(&id).unwrap();
        lot.dispatches.last_mut().expect("landed waybill").lost_milli+=lot.quantity_milli;
        lot.quantity_milli=0;
        self.technology_v2.dealings.clear(id);
        self.freight.awaiting_bid.remove(&id);
        self.end_merchant_instruction(id);
        Ok(())
    }

    fn named_cover_premium(&self, plan:&Plan, good:&str, invoice:i64) -> i64 {
        if matches!(good, "small_arms" | "ammunition") {return 0}
        crate::formal_macro::marine_premium(self.transport.marine_cover_bp(plan.route()),invoice)
    }

    pub(crate) fn settle_freight(&mut self) -> io::Result<()> {
        self.settle_freight_after_kits(&BTreeSet::new())
    }

    // Midnight transport has advanced. Release only prior paid conversion
    // lots through the ordinary customs and carrier settlement before PM.
    // Remember even a blocked ticket for the rest of this boundary.
    pub(super) fn settle_kit_landings(&mut self) -> io::Result<BTreeSet<u64>> {
        let now = self.clock.snapshot().total_minutes;
        let mut reviewed = BTreeSet::new();
        if now % MINUTES_PER_DAY != 0 || !self.economic_opening.industry_kit_landing() {
            return Ok(reviewed);
        }
        let policy = std::cell::OnceCell::new();
        let mut landed = Vec::new();
        for (&ticket, &id) in &self.freight.moving {
            if self.intraday.blocked_kits.contains(&ticket) { continue; }
            let Some(place) = self.transport.completed(ticket) else { continue };
            let lot = &self.freight.lots[&id];
            if !lot.equipment.as_ref().is_some_and(|e| e.is_conversion() && e.installed_minute.is_none()) { continue; }
            let paid = self.ledger.payment_minute(&format!("purchase:{}", lot.purchase_reference()));
            if review_kit(ticket, now, paid, &mut reviewed, ||
                self.freight_can_land(ticket, lot, policy.get_or_init(|| self.kit_landing_trade_rules()))) {
                landed.push((ticket, id, place.to_owned(), None));
            } else if reviewed.contains(&ticket) {
                self.intraday.blocked_kits.insert(ticket);
            }
        }
        self.post_freight_stops(landed, &policy)?;
        Ok(reviewed)
    }

    fn freight_can_land(&self, ticket: u64, lot: &FreightLot, policy: &TradePolicy) -> bool {
        let plan = self.transport.plan(ticket).expect("completed freight reservation");
        // Keep custody until the final leg is allowed. An earlier completed
        // sea leg is not retroactively blocked by a later blockade.
        self.freight_trade_modes(lot, &plan.route().from, &plan.route().to, policy)
            .is_some_and(|modes| plan.route().legs.last().is_some_and(|leg| modes.contains(leg.mode)))
    }

    pub(super) fn settle_freight_after_kits(&mut self, reviewed: &BTreeSet<u64>) -> io::Result<()> {
        if !self.freight.army_orders.is_empty() { self.settle_army_allocations()?; }
        if !self.freight.depot_lots.is_empty() { self.settle_depot_freight()?; }
        self.settle_foreign_arms()?;
        self.settle_troop_transits()?;
        let policy = std::cell::OnceCell::new();
        // At midnight the market has posted the day's receipts. Give arrived
        // balances a chance to clear before new orders earmark the free cash.
        if self.clock.snapshot().total_minutes % MINUTES_PER_DAY == 0 {
            for id in self.freight.awaiting_bid.clone() {
                if !self.freight.lots[&id].fills().is_empty() {
                    let current = policy.get_or_init(|| self.trade_policy());
                    self.try_arbitrage_sale(id, current)?;
                }
            }
        }
        self.settle_train_returns()?;
        self.settle_fuel_arrivals()?;
        if self.freight.moving.is_empty() && reviewed.is_empty() { return Ok(()); }
        self.fund_departed_consignment_bills()?;
        // Transit alone needs no customs lookup. Re-evaluate every completed
        // delivery (including previously blocked ones) against this instant.
        let stopped: Vec<_> = self
            .freight
            .moving
            .iter()
            .filter_map(|(&reservation, &lot)| {
                if reviewed.contains(&reservation) || self.intraday.blocked_kits.contains(&reservation) { return None; }
                self.transport
                    .completed(reservation)
                    .filter(|_| self.freight_can_land(reservation, &self.freight.lots[&lot],
                        policy.get_or_init(|| self.trade_policy())))
                    .map(|place| (reservation, lot, place.to_owned(), None))
                    .or_else(|| {
                        self.transport.held(reservation).map(|place| {
                            (
                                reservation,
                                lot,
                                place.to_owned(),
                                self.transport.unused_fare(reservation),
                            )
                        })
                    })
            })
            .collect();
        self.post_freight_stops(stopped, &policy)?;
        self.settle_equipment_arrivals()
    }

    fn post_freight_stops(&mut self, stopped: Vec<(u64, u64, String, Option<i64>)>,
        policy: &std::cell::OnceCell<TradePolicy>) -> io::Result<()> {
        for (reservation_id, id, place, refund) in stopped {
            let lot = &self.freight.lots[&id];
            let hold = lot.arbitrage_hold();
            let now=self.clock.snapshot().total_minutes;
            // The purchase and insurance receipts remain gross. Decay is settled
            // once per landed leg, including time spent waiting for a departure.
            let retained=self.named_cargo_yield(lot,now);
            let casualty = if refund.is_some() && self.transport.plan(reservation_id).is_some_and(Plan::merchant_cover) {
                self.transport.merchant_casualty_debit(reservation_id)
            } else {None};
            let lost=if casualty.is_some() {lot.quantity_milli}
            else if retained>=1. {0} else {
                let original=lot.purchase_quantity();
                let prior=lot.dispatches.iter().map(|l| l.lost_milli).sum::<i64>();
                let sold=lot.fills().iter().map(|f| f.quantity).sum::<i64>();
                let live_at_purchase=(original-sold).max(0);
                let expired=(live_at_purchase-(live_at_purchase as f64*retained).floor() as i64).max(0);
                if retained==0. {lot.quantity_milli} else {(expired-prior).clamp(0,lot.quantity_milli)}
            };
            let lost_all=lost==lot.quantity_milli;
            let next = if let Some(amount) = refund {
                // The withdrawn fare for a prior leg pays its actual canal
                // operator before releasing the unearned tail to the payer.
                self.transport.pay_completed_canal_dues(&mut self.ledger,reservation_id,TRANSPORT_ACCOUNT,now)?;
                if amount > 0 {
                    let payer = self.ledger.payment_party(&format!("transport:fare:{reservation_id}"), true)
                        .ok_or_else(|| invalid("freight refund lacks original payer"))?.to_owned();
                    let account = self.ledger.default_account(&payer).ok_or_else(||invalid("货主账户缺失。"))?;
                    if !self.ledger.has_payment(&format!("transport:refund:{reservation_id}"),TRANSPORT_ACCOUNT,
                        account.account_id,amount,"transport_refund",&format!("transport:{reservation_id}")) {
                        self.refund_passage(&payer, amount, reservation_id)?;
                    }
                    if self.estates.settled(&payer) {
                        self.sweep_estate_receipts(self.clock.snapshot().total_minutes)?;
                    }
                }
                FreightState::Interrupted {
                    place: place.clone(),
                }
            } else {
                let lot = &self.freight.lots[&id];
                if let Some(carrier) = lot.carrier_account_id.as_deref() {
                    // Only the accepted dispatch earns its own posted fare. Earlier
                    // trips, refunds and other lots share the same receipts account.
                    let dispatch = lot.dispatches.last().expect("dispatched freight lot");
                    let payer = self.ledger.payment_party(&format!("transport:fare:{reservation_id}"), true)
                        .and_then(|p| self.ledger.default_account(p))
                        .ok_or_else(|| invalid("货主账户缺失。"))?;
                    let paid = dispatch.posted_fare(&self.ledger, payer.account_id)?;
                    let payment_id = format!("transport:carrier:{reservation_id}");
                    let reference = format!("transport:{reservation_id}");
                    // If a subsequent customs ledger write fails, retry only
                    // that write; do not pay the successful carrier again.
                    let kind=self.freight.trains.kind(reservation_id);
                    if !self.ledger.has_payment(&payment_id, TRANSPORT_ACCOUNT, carrier, paid, kind, &reference) {
                        self.finance.trade_ledger(&mut self.ledger)?.transfer(&payment_id, TRANSPORT_ACCOUNT, carrier, paid,
                            self.clock.snapshot().total_minutes, kind, &reference)?;
                    }
                }
                let plan=self.transport.plan(reservation_id).expect("arrived freight");
                plan.pay_canal_dues(&mut self.ledger,reservation_id,lot.carrier_account_id.as_deref().unwrap_or(TRANSPORT_ACCOUNT),self.clock.snapshot().total_minutes)?;
                self.settle_pledged_carrier_fare(reservation_id)?;
                FreightState::Delivered {
                    destination: place.clone(),
                }
            };
            let loss_at = if casualty.is_some() {
                let lot = &self.freight.lots[&id];
                let (contract,payer,premium) = lot.marine_contract(&self.ledger)
                    .ok_or_else(||invalid("海损货单没有实付保费。"))?;
                // The signed claim is idempotent even if a subsequent release
                // detects an inconsistent customs hold. Do not apply the ship
                // or cargo write-off until all releases have succeeded.
                self.ledger.settle_marine_loss(&contract,&payer,premium,lot.purchase_centimes,now)?;
                Some(self.ledger.payment_minute(&format!("marine-claim:{contract}")).unwrap_or(now))
            } else { None };
            if let Some((key, amount)) = hold {
                let lot = &self.freight.lots[&id];
                if let Some(terms) = lot.arbitrage.as_ref().filter(|t| t.duties.is_some()) {
                    let due = terms.duty_total()?;
                    let dues = terms.duties.clone().expect("reserved contract");
                    let intended = &lot.dispatches[0].to;
                    let unit = self.market_unit_at(intended)
                        .ok_or_else(|| invalid("missing destination for cargo customs"))?.to_owned();
                    let buyer = Ledger::market_account_id(&self.macro_economy.markets()[&unit].id);
                    let duty_id = format!("freight-lot:{id}");
                    if self.ledger.held_destination_order(&duty_id, &buyer)? != amount {
                        return Err(invalid("cargo bid reserve disagrees with dispatch"));
                    }
                    let merchant_pays = lot.spot_contract(&self.ledger);
                    let importer = if merchant_pays {
                        self.ledger.default_account(&lot.owner).ok_or_else(|| invalid("missing importer"))?.account_id.to_owned()
                    } else { buyer.clone() };
                    if refund.is_some() {
                        // The onward dispatch is not this contract's delivery.
                        if merchant_pays { self.finance.trade_ledger(&mut self.ledger)?.cancel_import_duty(&duty_id, &importer)?; }
                        self.finance.trade_ledger(&mut self.ledger)?.cancel_destination_order(&duty_id, &key, &buyer, amount, if merchant_pays { 0 } else { due })?;
                    } else {
                        self.book_arrival_duty(&duty_id, &importer, &unit, Some(due), dues,
                            self.clock.snapshot().total_minutes)?;
                        if lost_all {
                            self.finance.trade_ledger(&mut self.ledger)?.cancel_destination_order(&duty_id,&key,&buyer,amount,0)?;
                        }
                        // Only edible cargo can retain the signed bid until resale.
                    }
                } else {
                    self.finance.trade_ledger(&mut self.ledger)?.release(&key, amount)?;
                }
            }
            if let Some((edge, slots)) = casualty { self.transport.apply_merchant_casualty(edge,slots); }
            self.cancel_unissued_sea_discount(id);
            self.settle_quay(id,now);
            let lot = self.freight.lots.get_mut(&id).expect("indexed freight lot");
            let leg = lot.dispatches.last_mut().expect("dispatched freight lot");
            leg.lost_milli=lost;
            leg.ordinary_marine_loss=loss_at;
            lot.quantity_milli-=lost;
            leg.refund_centimes = refund.unwrap_or(0);
            leg.landed = Some(place);
            lot.freight_centimes -= leg.refund_centimes;
            lot.state = next;
            #[cfg(feature = "cycle-observer")]
            if let FreightState::Delivered { destination } = &lot.state {
                if lot.quantity_milli > 0 && (lot.equipment.is_some() || matches!(lot.good.as_str(),
                    "machinery" | "railway_equipment" | "steel" | "copper" | "coal" | "coke")) {
                    eprintln!("{}", format!("CYCLE_DELIVERY {}", serde_json::json!({
                        "minute": now, "lot_id": id, "destination": destination,
                        "reservation_id": reservation_id, "good": lot.good, "owner": lot.owner,
                        "quantity_milli": lot.quantity_milli, "has_carrier": lot.carrier_account_id.is_some()
                    })));
                }
            }
            self.freight.moving.remove(&reservation_id);
            let sale_pending=lot.auto_sale_pending();
            if !contact::pending(lot) || lost_all{
                self.technology_v2.dealings.clear(id);
            }
            self.offer_through_cargo(id);
            self.receive_train_sample(id,reservation_id);
            self.transport.finish(reservation_id);
            if sale_pending {
                self.freight.awaiting_bid.insert(id);
                let current = policy.get_or_init(|| self.trade_policy());
                self.try_arbitrage_sale(id, current)?;
            }
            if lost_all { self.end_merchant_instruction(id); }
        }
        Ok(())
    }

    /// A market can draw on its finite reserve for goods it needs to restock.
    pub fn freight_sale_quote(&self, id: u64) -> io::Result<(i64, i64)> {
        self.freight_sale_details(id).map(|q| (q.unit_centimes, q.amount_centimes))
    }

    pub fn freight_sale_details(&self, id: u64) -> io::Result<FreightSaleQuote> {
        let lot = self.owned_lot(id)?;
        let (unit_centimes, amount_centimes, quantity_milli) = self.lot_sale_quote(lot, &self.trade_policy())?;
        Ok(FreightSaleQuote { unit_centimes, amount_centimes, quantity_milli,
            remaining_milli: lot.quantity_milli - quantity_milli })
    }

    // A new replenishment authorization is possible only on a later day.
    // An initial sale can never draw a second advance against its signed order.
    fn remainder_funds(&self, lot: &FreightLot, unit: &str, center: &str) -> i64 {
        if lot.arbitrage.as_ref().is_some_and(|terms| terms.standing_route.is_some()) { return 0; }
        let Some((i, last)) = lot.fills().iter().enumerate().next_back() else { return 0 };
        if lot.dispatches.len() != 1 || self.macro_economy.spot_cash_shortfall(unit, &self.ledger) > 0 {
            return 0;
        }
        let Ok(destination) = lot.delivery() else { return 0 };
        let reference = last.reference(lot.id, destination, i);
        if self.ledger.payment_minute(&format!("sale:{reference}"))
            .is_none_or(|at| at / MINUTES_PER_DAY >= self.clock.current_day()) {
            return 0;
        }
        self.producer_float(center)
    }

    fn lot_sale_quote(&self, lot: &FreightLot, policy: &TradePolicy) -> io::Result<(i64, i64, i64)> {
        let destination = lot.sale_place()?;
        if self.named_cargo_yield(lot,self.clock.snapshot().total_minutes)==0. {return Err(invalid("此批鲜货已经变质。"));}
        let from = &lot.dispatches.last().expect("delivered freight lot").from;
        // No transport remains after permitted delivery; an embargo still bars
        // sale of the original source's goods even when a previous leg forwarded them.
        if self.freight_trade_modes(lot, from, destination, policy).is_none() {
            return Err(invalid("现行贸易限制禁止本批货物交割。"));
        }
        let unit = self.market_unit_at(destination)
            .ok_or_else(|| invalid("交割地没有统计市场。"))?;
        let center = self.stock_center(unit, destination);
        let bid = self.freight_bid_at(unit, &center, &lot.good, lot.quantity_milli)?;
        let hold = lot.arbitrage_hold();
        if hold.is_some() || (!lot.fills().is_empty() && lot.dispatches.len() == 1) {
            let limit = hold.map_or(0, |(_, amount)| amount);
            let id = format!("freight-lot:{}", lot.id);
            let buyer = Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
            if self.ledger.held_destination_order(&id, &buyer)? != limit {
                return Err(invalid("destination order has no funded bid voucher"));
            }
            if lot.spot_contract(&self.ledger) {
                let budget = limit.saturating_add(self.spot_cash(unit))
                    .saturating_add(self.remainder_funds(lot, unit, &center));
                if bid.amount_centimes > budget {
                    // freight_bid rounds proceeds down. Keep at least one cent
                    // of saleable stock for a later retry at the same price.
                    let scale = 1000 * i128::from(crate::formal_macro::PRICE_SCALE);
                    let ticks = i128::from(self.macro_economy.local[&center].goods[&lot.good].price_ticks_at(bid.unit_centimes));
                    let affordable = ((i128::from(budget) + 1) * scale - 1) / ticks;
                    let minimum = (scale + ticks - 1) / ticks;
                    let quantity = affordable.min(i128::from(lot.quantity_milli) - minimum);
                    if quantity < minimum { return Err(invalid("目的市场现款不足以交割。")); }
                    let part = self.macro_economy.freight_bid(unit, &center, &lot.good, quantity as i64, bid.unit_centimes)?;
                    return Ok((part.unit_centimes, part.amount_centimes, quantity as i64));
                }
                return Ok((bid.unit_centimes, bid.amount_centimes, lot.quantity_milli));
            }
            return Ok((bid.unit_centimes, bid.amount_centimes.min(limit), lot.quantity_milli));
        }
        if self.macro_economy.bid_budget(unit, &lot.good, &self.ledger) < bid.amount_centimes {
            return Err(invalid("交割市场的实收资金和可用补货预算不足。"));
        }
        Ok((bid.unit_centimes, bid.amount_centimes, lot.quantity_milli))
    }

    pub fn sell_freight(&mut self, id: u64, quoted_unit_price: i64) -> io::Result<i64> {
        self.owned_lot(id)?;
        self.retire_expired_quayside(id)?;
        let (_, value, quantity) = self.lot_sale_quote(self.owned_lot(id)?, &self.trade_policy())?;
        let extra = if matches!(self.freight.lots[&id].state, FreightState::Interrupted { .. }) {
            0
        } else {
            self.freight_supplement(id, &self.trade_policy())
        };
        self.settle_lot_sale(id, quoted_unit_price, value, quantity, extra)
    }

    fn settle_lot_sale(&mut self, id: u64, quoted_unit_price: i64, value: i64, quantity: i64, extra: i64) -> io::Result<i64> {
        let lot = &self.freight.lots[&id];
        let destination = lot.sale_place()?.to_owned();
        let unit = self.market_unit_at(&destination)
            .expect("quoted destination market").to_owned();
        let fill = (quantity < lot.quantity_milli).then_some(PartialSale { quantity, revenue: value });
        let reference = fill.as_ref().map_or_else(|| lot.sale_reference(&destination, self.transport.network()),
            |part| part.reference(id, &destination, lot.fills().len()));
        let cumulative = lot.fills().iter().try_fold(value, |sum, part| sum.checked_add(part.revenue))
            .filter(|n| *n <= MAX_AMOUNT).ok_or_else(|| invalid("累计货款超限。"))?;
        // A completed reserved delivery cleared customs at the port. Do not
        // tax it again on resale even if the market bid moved in transit.
        let prepaid = lot.arbitrage.as_ref().is_some_and(|t| t.duties.is_some())
            && lot.dispatches.first().is_some_and(|leg| leg.landed.as_ref().is_some_and(|arrived| {
                self.transport.network().routing_node(arrived) == self.transport.network().routing_node(&leg.to)
                    && self.market_unit_at(&leg.to) == Some(unit.as_str())
            }));
        let duties = if prepaid { Vec::new() } else { self.freight_duties(&lot.origin, &destination, &unit, &lot.good, value)? };
        let center = self.stock_center(&unit, &destination);
        let mut bid = self.freight_bid_at(&unit, &center, &lot.good, quantity)?;
        bid.amount_centimes = value;
        let seller = if self.work_opening.organization(&lot.owner).is_some() {
            FreightOwner::Organization(self.market_firm_by_alias(&lot.owner)?)
        } else {
            FreightOwner::Person(lot.owner.clone())
        };
        let duty_id = format!("freight-lot:{id}");
        let escrow = lot.arbitrage_hold().map(|(_, bid)| (duty_id.as_str(), bid));
        let tax = lot.merchant_tax(&self.ledger)?;
        let supplement = format!("spot-freight:{id}");
        let charge = if extra > 0 {
            let payer = self.ledger.default_account(&lot.owner).ok_or_else(|| invalid("missing freight payer"))?;
            let carrier = lot.carrier_account_id.as_deref().unwrap_or(TRANSPORT_ACCOUNT);
            if extra > value + payer.available || extra > MAX_AMOUNT - lot.freight_centimes
                || (carrier != TRANSPORT_ACCOUNT && !self.ledger.is_carrier_account(carrier)) || self.ledger.payment(&supplement).is_some() {
                return Err(invalid("unfunded or repeated freight supplement"));
            }
            Some((payer.account_id.to_owned(), carrier))
        } else { None };
        let draw = if lot.dispatches.len() == 1 && !lot.fills().is_empty() {
            (value - self.spot_cash(&unit)).max(0)
        } else { 0 };
        if draw > self.remainder_funds(lot, &unit, &center) {
            return Err(invalid("余货补货资金已变动。"));
        }
        let now = self.clock.snapshot().total_minutes;
        let buyer = Ledger::market_account_id(&self.macro_economy.markets()[&unit].id);
        let funding = format!("arbitrage-funding:{reference}");
        let advance = (draw > 0).then_some(crate::formal_ledger::PaymentLeg {
            id: &funding, from: crate::formal_ledger::SOURCE, to: &buyer,
            amount: draw, kind: "producer_receipts", reference: &center,
        });
        let ledger = self.finance.trade_ledger(&mut self.ledger)?;
        ledger.with_merchant_advances(&funding, advance.as_slice(), now, |ledger| {
            self.macro_economy.receive_player_freight_reserved(&unit, bid, quoted_unit_price,
                ledger, &seller.ledger_owner(), &reference, now, escrow).map(|_| ())
        })?;
        if draw > 0 {
            self.macro_economy.local.get_mut(&center).unwrap().producer_cash -= draw as f64;
        }
        if let Some((payer, carrier)) = charge {
            self.finance.trade_ledger(&mut self.ledger)?.transfer(&supplement, &payer, carrier, extra, self.clock.snapshot().total_minutes,
                "cargo_extra_freight", &reference)?;
        }
        let net = cumulative - lot.purchase_centimes - lot.freight_centimes - extra - tax - lot.marine_premium(&self.ledger);
        self.record_duties(&unit, duties);
        let sold = self.freight.lots.get_mut(&id).unwrap();
        sold.freight_centimes += extra;
        if let Some(part) = fill {
            sold.quantity_milli -= quantity;
            sold.arbitrage.as_mut().unwrap().fills.push(part);
            self.collect_sea_sale(id, &reference, cumulative, (value - extra).max(0))?;
            return Ok(value - extra);
        }
        self.freight.awaiting_bid.remove(&id);
        sold.quantity_milli = sold.purchase_quantity();
        sold.state = FreightState::Sold {
            destination,
            revenue_centimes: cumulative,
            net_centimes: net,
        };
        self.collect_sea_sale(id, &reference, cumulative, (value - extra).max(0))?;
        self.observe_settled_trade(id, &reference);
        self.observe_merchant_measurement(id);
        self.settle_train_sample(id);
        self.settle_market_contact(id);
        Ok(net)
    }

    pub(crate) fn freight_reservation_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.freight.moving.keys().copied().chain(self.troop_reservation_ids()).chain(self.arms_reservation_ids())
            .chain(self.freight.trains.returns())
            .chain(self.freight.depot_lots.values().filter_map(|lot| match lot.state {
                FreightState::InTransit { reservation_id, .. } => Some(reservation_id),
                _ => None,
            }))
    }

    #[cfg(test)]
    pub(crate) fn validate_freight(&mut self) -> io::Result<()> {
        self.restore_freight_routes()?;
        self.validate_equipment_books()
    }

    pub(super) fn restore_freight_routes(&mut self) -> io::Result<()> {
        self.restore_standing_routes()?;
        let mut used = BTreeSet::new();
        let mut moving = BTreeMap::new();
        let mut sales = 0;
        let mut carrier_payments = 0;
        let mut duty_holds = BTreeSet::new();
        let mut bid_holds = BTreeSet::new();
        let next = self.freight.next_id()?;
        for (&id, lot) in &self.freight.lots {
            let account = self.ledger.default_account(&lot.owner).ok_or_else(|| invalid("货主账户缺失。"))?.account_id;
            let company = self.work_opening.organization(&lot.owner).and_then(|id| self.organization(id));
            if company.is_some() && lot.equipment.is_none() { self.market_firm_by_alias(&lot.owner)?; }
            let mass = self.macro_economy.freight_mass(&lot.good)?;
            let wasted=lot.dispatches.iter().try_fold(0_i64,|sum,l|{
                (l.lost_milli>=0 && (l.lost_milli==0 && l.ordinary_marine_loss.is_none() || l.landed.is_some() &&
                    (l.ordinary_marine_loss.is_some() || crate::formal_macro::cold_chain::limits(&lot.good).is_some()))).then_some(())?;
                sum.checked_add(l.lost_milli).filter(|v|*v<=MAX_AMOUNT)
            }).ok_or_else(||invalid("invalid perishable freight loss"))?;
            let exhausted=lot.quantity_milli==0 && wasted>0 && matches!(lot.state,FreightState::Delivered{..}|FreightState::Interrupted{..});
            if lot.consignee_army.is_some() || !exhausted && !(1..=MAX_AMOUNT).contains(&lot.quantity_milli) {
                return Err(invalid("invalid saved commercial freight target or quantity"));
            }
            let unit = self.market_unit_at(&lot.origin)
                .ok_or_else(|| invalid("存档购货地不存在。"))?;
            let market = self
                .macro_economy
                .markets()
                .get(unit)
                .ok_or_else(|| invalid("存档供货市场不存在。"))?;
            let reference = lot.purchase_reference();
            let receipt = format!("purchase:{reference}");
            let purchaser = self.ledger.payment_party(&receipt, true)
                .ok_or_else(|| invalid("freight lacks purchase payer"))?;
            let purchase_account = self.ledger.default_account(purchaser).ok_or_else(|| invalid("unknown cargo purchaser"))?;
            let purchased_at = self.ledger.payment_minute(&receipt);
            let personal_owner = purchased_at
                .is_some_and(|minute| self.was_controller_at(purchaser, minute));
            let titled = if let FreightState::Sold { destination, .. } = &lot.state {
                self.ledger.payment_minute(&format!("sale:{}", lot.sale_reference(destination, self.transport.network())))
                    .is_some_and(|at| self.estates.entitled_at(purchaser, &lot.owner, at))
            } else { self.estates.stock_custodian(purchaser) == lot.owner };
            if !titled { return Err(invalid("cargo ownership differs from purchase and estate title")); }
            if lot.retail_ticks.is_some() && (lot.arbitrage.is_some() || lot.equipment.is_some()) {
                return Err(invalid("非零售货批不得附带零售成交价。"));
            }
            let expected_purchase = match &lot.arbitrage {
                Some(order) => {
                    if order.standing_owner.is_some() && order.standing_route.is_none() {
                        return Err(invalid("长期货批缺少组织路线编号。"));
                    }
                    if let Some(route) = order.standing_route {
                        if route == 0 || route > self.freight.standing_sequence
                            || order.duties.is_none() || !lot.spot_contract(&self.ledger) {
                            return Err(invalid("长期货批的原始路线或付款合同无效。"));
                        }
                        // Today's standing mandate binds the recorded operating account,
                        // including after cancellation. Old lots keep their original
                        // controller authorization at the time of purchase.
                        if let Some(owner) = &order.standing_owner {
                            let party = self.market_firm(owner.org_id())?;
                            if self.org_registry.get(owner.org_id()).is_err() || party.firm != purchaser
                                || party.account != purchase_account.account_id {
                                return Err(invalid("长期货批与组织付款凭证不符。"));
                            }
                        }
                        // Partially sold loads retain the original purchase quantity.
                        if let Some(row) = self.freight.standing.get(&route) {
                            if row.latest_lot.is_none_or(|last| last < id)
                                || purchased_at.is_none_or(|minute| minute / MINUTES_PER_DAY > row.last_attempt_day
                                    || order.standing_owner.as_ref().map_or_else(
                                        || !self.was_controller_at(&row.created_by, minute), |owner| owner != &row.owner))
                                || self.work_opening.organization(&lot.owner) != Some(row.owner.as_str())
                                || lot.good != row.request.good || lot.purchase_quantity() != row.request.quantity_milli
                                || lot.dispatches.first().is_none_or(|leg| leg.to != row.request.destination) {
                                return Err(invalid("长期货批与原始路线不符。"));
                            }
                        }
                    }
                    order.invoice(lot, account, &self.ledger,&self.freight.trains)?
                }
                None if lot.equipment.is_some() => self.equipment_invoice(lot, account, &reference)?,
                None => {
                    let quantity = lot.purchase_quantity();
                    let rounded = (i128::from(quantity) * i128::from(lot.purchase_unit_price) + 999) / 1000;
                    if let Some(ticks) = lot.retail_ticks {
                        let scale = crate::formal_macro::PRICE_SCALE;
                        let unit = (i128::from(ticks) + i128::from(scale / 2)) / i128::from(scale);
                        // A statutory ceiling can lower the ask to an integer cap.
                        if ticks < scale || unit > i128::from(lot.purchase_unit_price)
                            || unit < i128::from(lot.purchase_unit_price) && ticks % scale != 0 {
                            return Err(invalid("零售货批成交价与原报价不符。"));
                        }
                        i128::from(crate::formal_household::demand::precise_expense(quantity as u64, ticks as u64))
                    } else if rounded == i128::from(lot.purchase_centimes) {
                        rounded
                    } else if legacy_retail_matches(quantity, lot.purchase_unit_price, lot.purchase_centimes) {
                        // The unsuffixed ledger reference and full payment are checked below.
                        i128::from(lot.purchase_centimes)
                    } else {
                        return Err(invalid("旧零售货批实付超出原报价可成交范围。"));
                    }
                }
            };
            if !(1..next).contains(&id)
                || lot.id != id
                || (lot.equipment.is_none() && !personal_owner && !company.is_some_and(|org| org.is_merchant()
                    && org.place == lot.origin && org.goods.contains(&lot.good)))
                || !self.macro_economy.purchasable(&lot.good)
                || lot.purchase_unit_price <= 0
                || !(1..=MAX_AMOUNT).contains(&lot.purchase_centimes)
                || i128::from(lot.purchase_centimes) != expected_purchase
                || !self.ledger.has_payment(
                    &receipt,
                    purchase_account.account_id,
                    &Ledger::market_account_id(&market.id),
                    lot.purchase_centimes,
                    "purchase",
                    &reference,
                )
            {
                return Err(invalid("货批与正式购货凭证不符。"));
            }
            let marine = lot.marine_contract(&self.ledger);
            if marine.as_ref().is_some_and(|(reference, payer, premium)| {
                !lot.spot_contract(&self.ledger) || payer != purchase_account.account_id
                    || !(1..=lot.purchase_centimes).contains(premium)
                    || self.ledger.payment_minute(&format!("marine-premium:{reference}")) != purchased_at
                    || self.ledger.posted_amount(&format!("marine-claim:{reference}"), crate::formal_ledger::MARINE_MUTUAL,
                        payer,"marine_claim",reference).is_some_and(|paid|
                            !(1..=lot.purchase_centimes).contains(&paid)
                            || lot.dispatches.first().and_then(|d|d.ordinary_marine_loss)
                                != self.ledger.payment_minute(&format!("marine-claim:{reference}")))
            }) || lot.dispatches.iter().enumerate().any(|(index, d)| d.ordinary_marine_loss.is_some_and(|at| at < purchased_at.unwrap_or(i64::MAX) || at > self.clock.snapshot().total_minutes
                    || index != 0 || marine.is_none() || lot.quantity_milli != 0 || !lot.fills().is_empty()
                        || lot.dispatches.len() != 1 || !matches!(lot.state,FreightState::Interrupted{..}))) {
                return Err(invalid("货批海险与实付凭证不符。"));
            }
            if let FreightState::InTransit {reservation_id,..} = lot.state {
                self.validate_bunker_calls(reservation_id)?;
            }
            let node = |place: &str| self.transport.network().routing_node(place);
            let mut place = node(&lot.origin);
            let mut total = 0_i64;
            let mut filled = 0_i64;
            let mut proceeds = 0_i64;
            let mut first_sale = None;
            if !lot.fills().is_empty() {
                let first = lot.dispatches.first().ok_or_else(|| invalid("partial sale without dispatch"))?;
                let dest = first.landed.as_deref().filter(|p| node(p) == node(&first.to))
                    .ok_or_else(|| invalid("partial sale before arrival"))?;
                let unit = self.market_unit_at(dest).ok_or_else(|| invalid("missing partial sale market"))?;
                let buyer = Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
                let order = lot.arbitrage.as_ref().unwrap();
                if !lot.spot_contract(&self.ledger) || order.duties.is_none() || lot.purchase_quantity() > MAX_AMOUNT {
                    return Err(invalid("invalid partial consignment"));
                }
                for (i, part) in lot.fills().iter().enumerate() {
                    let reference = part.reference(id, dest, i);
                    if part.quantity <= 0 || part.revenue <= 0
                        || !self.ledger.has_payment(&format!("sale:{reference}"), &buyer, account,
                            part.revenue, "freight_sale", &reference) {
                        return Err(invalid("invalid partial sale receipt"));
                    }
                    if i == 0 {
                        if !self.ledger.matches_settled_destination_order(&format!("freight-lot:{id}"), order.bid, &reference) {
                            return Err(invalid("partial sale did not release signed bid"));
                        }
                        first_sale = Some(reference);
                    }
                    filled = filled.checked_add(part.quantity).filter(|n| *n <= MAX_AMOUNT)
                        .ok_or_else(|| invalid("partial quantity overflow"))?;
                    proceeds = proceeds.checked_add(part.revenue).filter(|n| *n <= MAX_AMOUNT)
                        .ok_or_else(|| invalid("partial revenue overflow"))?;
                    sales += 1;
                }
            }
            let original = lot.purchase_quantity();
            if filled >= original { return Err(invalid("partial sales exhaust original cargo")); }
            let mut previous_loss=0;
            for (leg, dispatch) in lot.dispatches.iter().enumerate() {
                let load = if leg == 0 { original } else { original - filled - previous_loss };
                if dispatch.lost_milli>load {return Err(invalid("freight spoilage exceeds physical load"));}
                previous_loss+=dispatch.lost_milli;
                let reservation = dispatch.reservation_id;
                let payment_ref = format!("transport:{reservation}");
                let from = node(&dispatch.from);
                let to = node(&dispatch.to);
                let delivered = dispatch.landed.as_deref().and_then(node).is_some_and(|landed| Some(landed) == to);
                let fare_id = format!("transport:fare:{reservation}");
                let payer = self.ledger.payment_party(&fare_id, true)
                    .filter(|p| self.ledger.payment_minute(&fare_id).is_some_and(|at|
                        self.estates.entitled_at(purchaser, p, at)))
                    .and_then(|p| self.ledger.default_account(p)).ok_or_else(|| invalid("invalid dispatch payer"))?;
                let paid = dispatch.posted_fare(&self.ledger, payer.account_id)?;
                if dispatch.mass_slots.is_some_and(|slots| mass.slots_milli(load).ok() != Some(slots))
                    || self.transport.plan(reservation).is_some_and(|p|mass.grams_milli(load).ok().is_none_or(|g|!p.cargo_matches(g)))
                    || reservation == 0
                    || !used.insert(reservation)
                    || from.is_none() || to.is_none()
                    || place != from
                    || from == to
                    || dispatch
                        .landed
                        .as_ref()
                        .is_some_and(|p| node(p).is_none())
                    || !(1..=MAX_AMOUNT).contains(&dispatch.fare_centimes)
                    || !(0..=dispatch.fare_centimes).contains(&dispatch.refund_centimes)
                    || dispatch.refund_centimes == 0
                        && self.ledger.payment(&format!("transport:refund:{reservation}")).is_some()
                    || dispatch.refund_centimes > 0
                        && !self.ledger.has_payment(
                            &format!("transport:refund:{reservation}"),
                            TRANSPORT_ACCOUNT,
                            payer.account_id,
                            dispatch.refund_centimes,
                            "transport_refund",
                            &payment_ref,
                        )
                    || (dispatch.landed.is_none() || delivered) && dispatch.refund_centimes != 0
                {
                    return Err(invalid("货批行程或运费凭证不符。"));
                }
                if let Some(carrier) = dispatch.carrier_account_id.as_deref() {
                    if !self.ledger.is_carrier_account(carrier) {
                        return Err(invalid("承运人收款账户无效。"));
                    }
                    if delivered {
                        if !self.ledger.has_payment(
                            &format!("transport:carrier:{reservation}"), TRANSPORT_ACCOUNT,
                            carrier, paid, self.freight.trains.kind(reservation), &payment_ref,
                        ) {
                            return Err(invalid("承运人结算与实收运费不符。"));
                        }
                        carrier_payments += 1;
                    }
                }
                total = total
                    .checked_add(paid - dispatch.refund_centimes)
                    .filter(|n| *n <= MAX_AMOUNT)
                    .ok_or_else(|| invalid("货批累计费用超限。"))?;
                place = dispatch.landed.as_deref().and_then(node);
            }
            let last = lot.dispatches.last();
            if lot.carrier_account_id.as_deref() != last.and_then(|d| d.carrier_account_id.as_deref()) {
                return Err(invalid("货批与最近一次发运的承运人不符。"));
            }
            let supplement = format!("spot-freight:{id}");
            if let Some(payment) = self.ledger.payment(&supplement) {
                let reference = first_sale.or_else(|| match &lot.state {
                    FreightState::Sold { destination, .. } if lot.dispatches.len() == 1 && node(destination) == node(&lot.dispatches[0].to) =>
                        Some(format!("freight-lot:{id}:{destination}")),
                    _ => None,
                }).ok_or_else(|| invalid("freight supplement without sale"))?;
                let carrier = lot.dispatches[0].carrier_account_id.as_deref().unwrap_or(TRANSPORT_ACCOUNT);
                if !lot.spot_contract(&self.ledger) || !self.ledger.has_payment(&supplement, account,
                    carrier, payment.amount, "cargo_extra_freight", &reference) {
                    return Err(invalid("invalid arrival freight supplement"));
                }
                total = total.checked_add(payment.amount).filter(|n| *n <= MAX_AMOUNT)
                    .ok_or_else(|| invalid("freight supplement overflow"))?;
            }
            let valid = match &lot.state {
                FreightState::Purchased => last.is_none(),
                FreightState::InTransit {
                    reservation_id,
                    destination,
                } => {
                    let plan = self.transport.plan(*reservation_id);
                    moving.insert(*reservation_id, id);
                    place.is_none()
                        && self.transport.traffic(*reservation_id) == Some(Traffic::PlayerFreight)
                        && last.zip(plan).is_some_and(|(dispatch, plan)| {
                            *reservation_id == dispatch.reservation_id
                                && node(destination) == node(&dispatch.to)
                                && Some(plan.route().from.as_str()) == node(&dispatch.from)
                                && Some(plan.route().to.as_str()) == node(destination)
                                && plan.route().carrier_account_id == dispatch.carrier_account_id
                                && plan.merchant_cover() == (lot.dispatches.len() == 1 && lot.marine_premium(&self.ledger) > 0)
                                && plan.fare_centimes() == dispatch.fare_centimes
                                && i64::from(plan.load_units()) == dispatch.mass_slots.map_or((lot.quantity_milli + 999) / 1000, i64::from)
                        })
                }
                FreightState::Interrupted { place: held } => {
                    place == node(held) && place.is_some() && last.is_some_and(|d| node(&d.to) != place)
                }
                FreightState::Delivered { destination } => {
                    place == node(destination) && place.is_some()
                        && (last.is_some_and(|d| node(&d.to) == place) || self.local_kit_delivery(lot))
                }
                FreightState::Sold {
                    destination,
                    revenue_centimes,
                    net_centimes,
                } => {
                    sales += 1;
                    let buyer = self.market_unit_at(destination)
                        .and_then(|unit| self.macro_economy.markets().get(unit));
                    let interrupted = last.is_some_and(|d| node(&d.to) != place);
                    let sale_ref = lot.sale_reference(destination, self.transport.network());
                    place == node(destination) && place.is_some()
                        && last.is_some_and(|d| !interrupted || d.landed.as_ref() == Some(destination))
                        && (1..=MAX_AMOUNT).contains(revenue_centimes)
                        && *net_centimes == *revenue_centimes - lot.purchase_centimes - total - lot.merchant_tax(&self.ledger)? - lot.marine_premium(&self.ledger)
                        && buyer.is_some_and(|market| {
                            self.ledger.has_payment(
                                &format!("sale:{sale_ref}"),
                                &Ledger::market_account_id(&market.id),
                                account,
                                *revenue_centimes - proceeds,
                                "freight_sale",
                                &sale_ref,
                            )
                        })
                }
            };
            if let Some((key, amount)) = lot.arbitrage_hold().filter(|_| lot.arbitrage.as_ref().is_some_and(|t| t.duties.is_none())) {
                let buyer = self.market_unit_at(&last.unwrap().to)
                    .and_then(|unit| self.macro_economy.markets().get(unit))
                    .ok_or_else(|| invalid("自动货批目的地缺少收购市场。"))?;
                // reserve is idempotent only for the same account and amount.
                // Missing holds must fail restore, never be silently recreated.
                let before = self.ledger.market_cash(&buyer.id);
                self.ledger.reserve(&key, &Ledger::market_account_id(&buyer.id), amount)?;
                if before != self.ledger.market_cash(&buyer.id) {
                    return Err(invalid("在途货批缺少市场收购准备金。"));
                }
            }
            if let Some(order) = lot.arbitrage.as_ref().filter(|t| t.duties.is_some()) {
                let first = lot.dispatches.first().ok_or_else(|| invalid("reserved consignment lacks a dispatch"))?;
                let unit = self.market_unit_at(&first.to).ok_or_else(|| invalid("cargo customs destination is missing"))?;
                let buyer = Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
                let duty_id = format!("freight-lot:{id}");
                let due = order.duty_total()?;
                let spot = lot.spot_contract(&self.ledger);
                let importer = if spot { self.ledger.default_account(&lot.owner).unwrap().account_id } else { &buyer };
                let live_bid = lot.arbitrage_hold().map_or(0, |(_, amount)| amount);
                if self.ledger.held_destination_order(&duty_id, &buyer)? != live_bid {
                    return Err(invalid("saved consignment lacks its live destination bid"));
                }
                if live_bid > 0 { bid_holds.insert(duty_id.clone()); }
                let live = if live_bid > 0 && matches!(lot.state, FreightState::InTransit { .. }) { due } else { 0 };
                if let FreightState::Sold { destination, revenue_centimes, .. } = &lot.state {
                    if order.fills.is_empty() && lot.dispatches.len() == 1 && node(destination) == node(&first.to)
                        && ((!spot && *revenue_centimes > order.bid)
                        || !self.ledger.matches_settled_destination_order(&duty_id, order.bid, &format!("{duty_id}:{destination}"))) {
                        return Err(invalid("saved freight sale did not use its destination voucher"));
                    }
                }
                if self.ledger.held_import_duty(&duty_id, importer)? != live {
                    return Err(invalid("saved cargo customs reserve disagrees with live consignment"));
                }
                if live > 0 { duty_holds.insert(duty_id.clone()); }
                if first.landed.as_deref().and_then(node).is_some_and(|p| Some(p) == node(&first.to)) {
                    for (i, (government, amount)) in order.duties.as_ref().unwrap().iter().enumerate() {
                        if !self.ledger.has_payment(&format!("arrival-duty:{duty_id}:{i}"), importer,
                            &format!("account:treasury:{government}"), *amount, "import_duty", unit) {
                            return Err(invalid("saved consignment is missing its customs payment"));
                        }
                    }
                }
            }
            if !valid || lot.freight_centimes != total {
                return Err(invalid("货批库存、状态或结算金额不符。"));
            }
        }
        if self.ledger.all_destination_orders().any(|(id, _, _)| !bid_holds.contains(id)) {
            return Err(invalid("orphaned destination order"));
        }
        if self.ledger.all_import_duty_holds().any(|(id, _, _)| id.starts_with("freight-lot:") && !duty_holds.contains(id)) {
            return Err(invalid("orphaned consignment customs reserve"));
        }
        if self.ledger.freight_transaction_counts() != (self.freight.lots.len(), sales, carrier_payments) {
            return Err(invalid("账载购销或承运人结算笔数与货批不符。"));
        }
        self.validate_merchant_comparisons()?;
        self.validate_market_contacts()?;

        // Old slots did not copy a forwarded lot's purchase origin into Plan.
        // Bind it only after the lot, dispatch chain and payments have validated;
        // reject conflicting explicit origins instead of laundering a saved plan.
        for (&reservation, &id) in &moving {
            self.transport.bind_freight_origin(reservation, &self.freight.lots[&id].origin)?;
        }
        self.freight.moving = moving;
        self.freight.awaiting_bid = self.freight.lots.values().filter(|lot| lot.auto_sale_pending())
            .map(|lot| lot.id).collect();
        Ok(())
    }
}

#[cfg(test)]
#[path = "formal_freight/policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formal_bootstrap::WorldBootstrap, transport::TransportMode};

    const GOOD: &str = "potatoes";
    const FRANCE: &str = "country_fra";

    #[test]
    fn midnight_kit_records_denial_once_and_excludes_new_payments() {
        let mut reviewed = BTreeSet::new();
        let now = MINUTES_PER_DAY;
        assert!(review_kit(1, now, Some(now - 1), &mut reviewed, || true));
        assert!(!review_kit(2, now, Some(now - 1), &mut reviewed, || false));
        assert!(!review_kit(2, now, Some(now - 1), &mut reviewed, || panic!("second review")));
        assert!(!review_kit(3, now, Some(now), &mut reviewed, || true));
        assert!(!review_kit(4, now + 1, Some(now - 1), &mut reviewed, || true));
        assert!(!review_kit(5, now, None, &mut reviewed, || true));
        assert_eq!(reviewed, BTreeSet::from([1, 2]));
    }

    fn restore(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
        bootstrap
            .restore_native(serde_json::from_value(world.snapshot()).unwrap())
            .unwrap()
    }

    const CARRIER: &str = "firm:opening_paris_workshop";

    fn rail_lot(bootstrap: &WorldBootstrap, to: &str) -> (InitialWorld, u64, Plan) {
        let mut world = bootstrap.create(FRANCE).unwrap();
        let price = world.quote_stock(GOOD, 1000).unwrap().unit_centimes;
        let id = world.buy_freight(GOOD, 1000, price).unwrap();
        let plan = world.quote_freight(id, to, ModeSet::only(TransportMode::Rail)).unwrap();
        (world, id, plan)
    }

    fn cash(world: &InitialWorld, owner: &str) -> i64 {
        world.ledger.default_account(owner).unwrap().cash
    }

    #[test]
    fn carrier_settlement_posts_the_collected_fare_once_on_delivery_and_conserves_cash() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:rouen");
        let account = world.ledger.default_account(CARRIER).unwrap().account_id.to_owned();
        let carrier_before = cash(&world, CARRIER);
        let transport_before = cash(&world, "service:formal_transport");
        let owner_before = world.balance().unwrap().cash;
        let (_, budget) = world.ledger.cash_conservation();
        let arrival = plan.arrival_minute();
        let plan = plan.with_carrier_account(&account);
        assert_eq!(cash(&world, CARRIER), carrier_before);
        assert_eq!(world.balance().unwrap().cash, owner_before);

        let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
        let credit = format!("transport:carrier:{reservation}");
        let paid = world.ledger.payment(&format!("transport:fare:{reservation}")).unwrap().amount;
        assert!(paid > 0);
        assert_eq!(cash(&world, "service:formal_transport"), transport_before + paid);
        let mut world = restore(&bootstrap, &world);
        world.advance_migrated_domains(arrival - 1, &BTreeMap::new()).unwrap();
        assert!(world.transport.moving(reservation));
        assert_eq!(cash(&world, CARRIER), carrier_before);
        assert!(world.ledger.payment(&credit).is_none());

        world.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
        assert_eq!(world.freight.lots[&id].delivery().unwrap(), "place:rouen");
        assert!(world.ledger.has_payment(&credit, TRANSPORT_ACCOUNT, &account, paid,
            "freight", &format!("transport:{reservation}")));
        assert_eq!(world.ledger.payment_minute(&credit), Some(arrival));
        let mut world = restore(&bootstrap, &world);
        world.settle_freight().unwrap();
        assert_eq!(cash(&world, CARRIER), carrier_before + paid);
        assert_eq!(cash(&world, "service:formal_transport"), transport_before);
        assert_eq!(world.balance().unwrap().cash, owner_before - paid);
        assert_eq!(world.ledger.cash_conservation(), (budget, budget));
    }

    #[test]
    fn logistics_backend_interrupted_local_sale_preserves_refund_and_actual_station() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:le_havre");
        // The historical railway resolves map place IDs to physical stations.
        let rouen = world.transport().routing_node("place:rouen").unwrap().to_owned();
        let havre = world.transport().routing_node("place:le_havre").unwrap().to_owned();
        let mut legs = plan.route().legs.iter();
        let approach = legs.find(|leg| leg.to == rouen).expect("train must call at Rouen").segment_id.clone();
        let next = legs.next().expect("train must continue beyond Rouen");
        assert_eq!(next.from, rouen);
        assert_eq!(next.to, havre);
        let onward = next.segment_id.clone();
        let account = world.ledger.default_account(CARRIER).unwrap().account_id;
        let reservation = world.dispatch_quoted_freight(id, plan.with_carrier_account(account)).unwrap();
        // The booked path can include Mantes before Rouen. Close the onward
        // segment only once this reservation is aboard the approach to Rouen.
        let depart = world.transport.reserved_legs(&approach)
            .find(|r| r.id == reservation && r.leg.to == rouen).unwrap().starts;
        let boarding = world.transport.reserved_legs(&onward)
            .find(|r| r.id == reservation && r.leg.from == rouen).unwrap().starts;
        world.advance_migrated_domains(depart - world.clock().snapshot().total_minutes, &BTreeMap::new()).unwrap();
        assert!(world.transport.reserved_legs(&approach)
            .any(|r| r.id == reservation && r.moving && r.leg.to == rouen));
        world.transport.set_closed(&onward, true).unwrap();
        world.advance_migrated_domains(boarding - world.clock().snapshot().total_minutes, &BTreeMap::new()).unwrap();
        let mut world = restore(&bootstrap, &world);
        let lot = &world.freight.lots[&id];
        assert_eq!(lot.state, FreightState::Interrupted { place: rouen.clone() });
        assert!(lot.delivery().is_err());
        let cost = lot.purchase_centimes + lot.freight_centimes;
        let unit = world.market_unit_at(&rouen).unwrap().to_owned();
        let center = world.stock_center(&unit, &rouen);
        let bid = world.freight_bid_at(&unit, &center, GOOD, 1000).unwrap();
        let missing = bid.amount_centimes - world.macro_economy.bid_budget(&unit, GOOD, &world.ledger);
        if missing > 0 {
            assert!(world.freight_sale_quote(id).is_err());
            let market = world.macro_economy.markets()[&unit].id.clone();
            let payer = world.balance().unwrap().account_id.to_owned();
            let minute = world.clock().snapshot().total_minutes;
            world.ledger.ensure_market_seller(&market).unwrap();
            world.ledger.transfer("freight-fixture:held-bid", &payer, &format!("account:market_receipts:{market}"),
                missing, minute, "service_fee", &market).unwrap();
        }
        let (price, value) = world.freight_sale_quote(id).unwrap();
        assert_eq!(world.freight_sale_details(id).unwrap(), FreightSaleQuote {
            unit_centimes: price, amount_centimes: value, quantity_milli: 1000, remaining_milli: 0,
        });
        let before = world.balance().unwrap().cash;
        assert!(world.sell_freight(id, price + 1).is_err());
        assert_eq!(world.sell_freight(id, price).unwrap(), value - cost);
        assert!(world.sell_freight(id, price).is_err());
        let world = restore(&bootstrap, &world);
        assert_eq!(world.balance().unwrap().cash, before + value);
        assert!(world.ledger.payment(&format!("transport:refund:{reservation}")).is_some());
        assert!(world.ledger.payment(&format!("transport:carrier:{reservation}")).is_none());
        assert_eq!(world.freight.lots[&id].state, FreightState::Sold {
            destination: rouen, revenue_centimes: value, net_centimes: value - cost,
        });
        assert_eq!(world.freight.lots[&id].dispatches[0].to, havre);
    }

    // Paris–Le Havre now calls at Mantes before Rouen. Close the onward
    // segment during the actual booked approach, not at the first stop.
    fn interrupt_rail_at_rouen(world: &mut InitialWorld, reservation: u64) -> String {
        let rouen = world.transport().routing_node("place:rouen").unwrap().to_owned();
        let havre = world.transport().routing_node("place:le_havre").unwrap();
        let plan = world.transport.plan(reservation).unwrap();
        let mut legs = plan.route().legs.iter();
        let approach = legs.find(|leg| leg.to == rouen).expect("train must call at Rouen");
        let next = legs.next().expect("train must continue beyond Rouen");
        assert_eq!(next.from, rouen);
        assert_eq!(next.to, havre);
        let approach = approach.segment_id.clone();
        let onward = next.segment_id.clone();
        let depart = world.transport.reserved_legs(&approach)
            .find(|r| r.id == reservation && r.leg.to == rouen).unwrap().starts;
        let boarding = world.transport.reserved_legs(&onward)
            .find(|r| r.id == reservation && r.leg.from == rouen).unwrap().starts;
        world.advance_migrated_domains(depart - world.clock().snapshot().total_minutes, &BTreeMap::new()).unwrap();
        assert!(world.transport.reserved_legs(&approach)
            .any(|r| r.id == reservation && r.moving && r.leg.to == rouen));
        world.transport.set_closed(&onward, true).unwrap();
        world.advance_migrated_domains(boarding - world.clock().snapshot().total_minutes, &BTreeMap::new()).unwrap();
        onward
    }

    #[test]
    fn carrier_settlement_skips_interrupted_dispatch_and_pays_only_the_onward_fare() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:le_havre");
        let account = world.ledger.default_account(CARRIER).unwrap().account_id;
        let before = cash(&world, CARRIER);
        let first = world.dispatch_quoted_freight(id, plan.with_carrier_account(account)).unwrap();
        let closed = interrupt_rail_at_rouen(&mut world, first);
        assert_eq!(world.freight.lots[&id].state, FreightState::Interrupted { place: "place:rouen".into() });
        assert!(world.freight.lots[&id].freight_centimes > 0);
        assert!(world.ledger.payment(&format!("transport:refund:{first}")).is_some());
        assert!(world.ledger.payment(&format!("transport:carrier:{first}")).is_none());
        assert_eq!(cash(&world, CARRIER), before);

        let mut world = restore(&bootstrap, &world);
        world.transport.set_closed(&closed, false).unwrap();
        let onward = world.quote_freight(id, "place:le_havre", ModeSet::only(TransportMode::Rail)).unwrap();
        let arrival = onward.arrival_minute();
        let next = "firm:opening_paris_bakery";
        let next_before = cash(&world, next);
        let account = world.ledger.default_account(next).unwrap().account_id;
        let second = world.dispatch_quoted_freight(id, onward.with_carrier_account(account)).unwrap();
        let paid = world.ledger.payment(&format!("transport:fare:{second}")).unwrap().amount;
        world.advance_migrated_domains(arrival - world.clock().snapshot().total_minutes, &BTreeMap::new()).unwrap();
        let world = restore(&bootstrap, &world);
        assert_eq!(cash(&world, CARRIER), before);
        assert_eq!(cash(&world, next), next_before + paid);
        assert!(world.freight.lots[&id].freight_centimes > paid);
    }

    #[test]
    fn carrier_settlement_legacy_lot_and_route_leave_fare_in_transport_account() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:rouen");
        let before = cash(&world, "service:formal_transport");
        let arrival = plan.arrival_minute();
        let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
        let paid = world.ledger.payment(&format!("transport:fare:{reservation}")).unwrap().amount;
        let saved = world.snapshot();
        let lot = &saved["freight"]["lots"][id.to_string()];
        let route = &saved["transport"]["reservations"][reservation.to_string()]["plan"]["route"];
        for record in [lot, &lot["dispatches"][0], route] {
            assert!(!record.as_object().unwrap().contains_key("carrier_account_id"));
        }
        let mut world = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        world.advance_migrated_domains(arrival, &BTreeMap::new()).unwrap();
        let world = restore(&bootstrap, &world);
        assert_eq!(world.freight.lots[&id].delivery().unwrap(), "place:rouen");
        assert_eq!(cash(&world, "service:formal_transport"), before + paid);
        assert!(world.ledger.payment(&format!("transport:carrier:{reservation}")).is_none());
    }

    #[test]
    fn transport_freight_prices_light_and_heavy_cargo_by_mass_and_honors_a_signed_old_fare() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create(FRANCE).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let from = "place:paris";
        let to = "place:rouen";
        let quote = |world: &mut InitialWorld, good| {
            let price = world.quote_stock(good, 200).unwrap().unit_centimes;
            let lot = world.buy_freight(good, 200, price).unwrap();
            (lot, world.quote_freight(lot, to, rail).unwrap())
        };
        let (_, light) = quote(&mut world, "silk_goods");
        let (heavy, plan) = quote(&mut world, "railway_equipment");
        assert_eq!((light.load_units(), plan.load_units()), (1, 4));
        assert_eq!(light.fare_centimes() * 4, plan.fare_centimes());
        let mass = world.macro_economy.freight_mass("railway_equipment").unwrap();
        assert_eq!(mass.slots(0.2).unwrap(), plan.load_units());
        assert_eq!(mass.slots_milli(200).unwrap(), plan.load_units());

        let old = world.transport.quote_service(from, to, rail, 1, 0, Traffic::PlayerFreight).unwrap();
        let fare = old.fare_centimes();
        let arrival = old.arrival_minute();
        let reservation = world.transport.reserve_freight(old).unwrap();
        world.pay_transport(fare, reservation).unwrap();
        let lot = world.freight.lots.get_mut(&heavy).unwrap();
        lot.dispatches.push(Dispatch { lost_milli:0, ordinary_marine_loss:None, reservation_id: reservation, carrier_account_id: None, from: from.into(), to: to.into(),
            fare_centimes: fare, refund_centimes: 0, landed: None, mass_slots: None });
        lot.freight_centimes = fare;
        lot.state = FreightState::InTransit { reservation_id: reservation, destination: to.into() };
        let mut world = restore(&bootstrap, &world);
        assert_eq!(world.transport.plan(reservation).unwrap().load_units(), 1);
        world.advance_migrated_domains(arrival, &BTreeMap::new()).unwrap();
        assert_eq!(world.freight.lots[&heavy].delivery().unwrap(), to);
        assert_eq!(world.quote_freight(heavy, from, rail).unwrap().load_units(), 4);
    }

    #[test]
    fn finality_transport_freight_purchase_delivery_and_sale_conserve_cash_and_goods_after_restore() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create(FRANCE).unwrap();
        let before = world.macro_economy.markets()[FRANCE].commodities[GOOD];
        let purchase = world.quote_stock(GOOD, 1000).unwrap().unit_centimes;
        let cash = world.balance().unwrap().cash;
        let id = world
            .buy_freight(GOOD, 1000, purchase)
            .unwrap();
        assert_eq!(
            world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory,
            before.inventory - 1.0
        );
        assert_eq!(world.holding_milli(GOOD), 0);
        assert!(world.consume_purchased_stock(GOOD, 1000).is_err());
        let plan = world
            .quote_freight(id, "place:rouen", ModeSet::ALL)
            .unwrap();
        let fare = plan.fare_centimes();
        world
            .dispatch_freight(id, "place:rouen", ModeSet::ALL)
            .unwrap();
        assert!(world.sell_freight(id, before.price_centimes).is_err());
        assert!(world
            .dispatch_freight(id, "place:rouen", ModeSet::ALL)
            .is_err());
        let mut world = restore(&bootstrap, &world);
        world
            .advance_migrated_domains(plan.arrival_minute(), &BTreeMap::new())
            .unwrap();
        assert_eq!(world.player_current_place(), Some("place:paris"));
        // The earlier purchase belongs to the producer. Top up the destination's
        // own purchasing cash independently of those outstanding receipts.
        let market = world.macro_economy.markets()[FRANCE].id.clone();
        let destination = world.stock_center(FRANCE, "place:rouen");
        let bid = world.freight_bid_at(FRANCE, &destination, GOOD, 1000).unwrap();
        let missing = (bid.amount_centimes - world.macro_economy.bid_budget(FRANCE, GOOD, &world.ledger)).max(0);
        if missing > 0 {
            assert!(world.freight_sale_quote(id).is_err());
            let payer = world.balance().unwrap().account_id.to_owned();
            let minute = world.clock().snapshot().total_minutes;
            world.ledger.ensure_market_seller(&market).unwrap();
            world.ledger.transfer("freight-fixture:fund-bid", &payer, &format!("account:market_receipts:{market}"),
                missing, minute, "service_fee", &market).unwrap();
            assert_eq!(world.balance().unwrap().cash, cash - purchase - fare - missing);
        }
        let (sale_price, revenue) = world.freight_sale_quote(id).unwrap();
        assert_eq!((sale_price, revenue), (bid.unit_centimes, bid.amount_centimes));
        assert!(world.sell_freight(id, sale_price + 1).is_err());
        assert_eq!(
            world.sell_freight(id, sale_price).unwrap(),
            revenue - purchase - fare
        );
        let mut world = restore(&bootstrap, &world);
        assert!(world.sell_freight(id, sale_price).is_err());
        assert_eq!(world.balance().unwrap().cash, cash + revenue - purchase - fare - missing);
        assert_eq!(
            world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory,
            before.inventory
        );
        assert_eq!(
            world
                .ledger
                .default_account("service:formal_transport")
                .unwrap()
                .cash,
            fare
        );
        use crate::formal_ledger::{Exception, WINDOW};
        let purchase_price = purchase;
        let purchase = format!("purchase:{}", world.freight.lots[&id].purchase_reference());
        let sale = format!("sale:freight-lot:{id}:place:rouen");
        let minute = world.clock.snapshot().total_minutes;
        world.ledger.mark_exception(&purchase, Exception::RefundPending).unwrap();
        world.close_receipts(minute + WINDOW + 1).unwrap();
        assert!(world.freight.lots.contains_key(&id));
        assert!(world.ledger.payment(&sale).is_some());
        world.ledger.resolve_exception(&purchase, Exception::RefundPending).unwrap();
        world.close_receipts(minute + WINDOW + 1440).unwrap();
        assert!(!world.freight.lots.contains_key(&id));
        assert!(world.ledger.payment(&purchase).is_none() && world.ledger.payment(&sale).is_none());
        assert_eq!(world.freight.next_id().unwrap(), id + 1);
        assert_eq!(world.balance().unwrap().cash, cash + revenue - purchase_price - fare - missing);
    }

    #[test]
    fn transport_freight_interruption_returns_untraveled_fare_and_one_lot_resumes_at_the_stop() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:le_havre");
        let rail = ModeSet::only(TransportMode::Rail);
        let traveled = world.quote_freight(id, "place:rouen", rail).unwrap();
        assert!(traveled.route().legs.iter().map(|l| &l.segment_id).eq(
            plan.route().legs.iter().take_while(|l| l.from != "place:rouen").map(|l| &l.segment_id)));
        let reservation = world.dispatch_freight(id, "place:le_havre", rail).unwrap();
        let closed = interrupt_rail_at_rouen(&mut world, reservation);
        let mut world = restore(&bootstrap, &world);
        let lot = &world.freight.lots[&id];
        assert_eq!(
            lot.state,
            FreightState::Interrupted {
                place: "place:rouen".into()
            }
        );
        assert_eq!(lot.freight_centimes, traveled.fare_centimes());
        assert_eq!(world.ledger.payment(&format!("transport:refund:{reservation}")).unwrap().amount,
            plan.fare_centimes() - traveled.fare_centimes());
        assert!(world.quote_freight(id, "place:le_havre", rail).is_err());
        world.transport.set_closed(&closed, false).unwrap();
        let onward = world.quote_freight(id, "place:le_havre", rail).unwrap();
        assert_eq!(onward.route().from, "place:rouen");
        world.dispatch_freight(id, "place:le_havre", rail).unwrap();
        world
            .advance_migrated_domains(
                onward.arrival_minute() - world.clock.snapshot().total_minutes,
                &BTreeMap::new(),
            )
            .unwrap();
        let world = restore(&bootstrap, &world);
        assert_eq!(world.freight_lots().count(), 1);
        assert_eq!(
            world.freight.lots[&id].state,
            FreightState::Delivered {
                destination: "place:le_havre".into()
            }
        );
        assert_eq!(
            world.freight.lots[&id].freight_centimes,
            plan.fare_centimes()
        );
    }

    #[test]
    fn transport_freight_japanese_tea_clears_at_the_qing_market_bid() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let managed = BTreeMap::new();
        world.advance_migrated_domains(2 * crate::formal_clock::MINUTES_PER_DAY, &managed).unwrap();
        let good = "tea";
        let source = "empire_of_japan";
        let destination = "qing_empire";
        let seller = world.macro_economy.markets()[source].id.clone();
        let buyer = world.macro_economy.markets()[destination].id.clone();
        let from_stock = world.macro_economy.markets()[source].commodities[good];
        let purchase = world.quote_stock(good, 1000).unwrap().unit_centimes;
        let seller_cash = world.ledger.market_cash(&seller);
        let player_cash = world.balance().unwrap().cash;
        let lot = world.buy_freight(good, 1000, purchase).unwrap();
        assert_eq!(world.macro_economy.markets()[source].commodities[good].inventory, from_stock.inventory - 1.0);
        assert_eq!(world.ledger.market_cash(&seller), seller_cash + purchase);
        let plan = world.quote_freight(lot, "area:qing_empire", ModeSet::ALL).unwrap();
        let arrival = plan.arrival_minute();
        let fee = plan.fare_centimes();
        assert!(plan.route().legs.iter().any(|leg| leg.mode == TransportMode::Shipping));
        world.dispatch_quoted_freight(lot, plan).unwrap();
        assert_eq!(world.balance().unwrap().cash, player_cash - purchase - fee);
        let mut world = restore(&bootstrap, &world);
        world.advance_migrated_domains(arrival - world.clock.snapshot().total_minutes, &managed).unwrap();
        let stock_at_delivery = world.macro_economy.markets()[destination].commodities[good].inventory;
        // The 58-route network can spend the buyer's reserve before this lot
        // lands. Establish a funded-buyer scenario using existing player cash,
        // rather than assuming an untouched market or creating free money.
        let center = world.stock_center(destination, "area:qing_empire");
        let sale = world.freight_bid_at(destination, &center, good, 1000).unwrap().amount_centimes;
        let funding = (sale - world.macro_economy.bid_budget(destination, good, &world.ledger)).max(0);
        if funding > 0 {
            let payer = world.balance().unwrap().account_id.to_owned();
            world.ledger.ensure_market_seller(&buyer).unwrap();
            let account = world.ledger.default_account(&buyer).unwrap().account_id.to_owned();
            let before = world.balance().unwrap().cash;
            world.ledger.transfer("fixture:tea_buyer", &payer, &account, funding,
                world.clock.snapshot().total_minutes, "loan_issue", "fixture:tea_buyer").unwrap();
            assert_eq!(world.balance().unwrap().cash, before - funding);
        }
        let reserve = world.macro_economy.markets()[destination].gold_reserve_units;
        let local_cash = world.ledger.market_cash(&buyer);
        let cash_at_delivery = world.balance().unwrap().cash;
        let (price, amount) = world.freight_sale_quote(lot).unwrap();
        let net = world.sell_freight(lot, price).unwrap();
        assert_eq!(world.balance().unwrap().cash, cash_at_delivery + amount);
        assert_eq!(world.macro_economy.markets()[destination].commodities[good].inventory, stock_at_delivery + 1.0);
        let redeemed = reserve - world.macro_economy.markets()[destination].gold_reserve_units;
        assert_eq!(redeemed, (amount - local_cash).max(0) as f64);
        assert_eq!(world.ledger.market_cash(&buyer), local_cash + redeemed as i64 - amount);
        assert_eq!(net, amount - purchase - fee);
        let mut world = restore(&bootstrap, &world);
        assert!(world.sell_freight(lot, price).is_err());
        println!("Japanese tea: source {:.3} -> {:.3}; Qing {:.3} -> {:.3}; buy {}, sale {amount}, freight {fee}, net {net}, reserve redeemed {redeemed}",
            from_stock.inventory, from_stock.inventory - 1.0, stock_at_delivery, stock_at_delivery + 1.0, purchase);
    }

    #[test]
    fn transport_freight_australian_wool_reaches_a_british_buyer_at_the_arrival_bid() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("cshapes_gw_901").unwrap();
        let managed = BTreeMap::new();
        let source = "australia_colonies_1900";
        let target = "british_isles_1900";
        let good = "wool";
        let origin = world.macro_economy.markets()[source].commodities[good];
        let purchase = world.quote_stock(good, 1000).unwrap().unit_centimes;
        let lot = world.buy_freight(good, 1000, purchase).unwrap();
        assert_eq!(world.macro_economy.markets()[source].commodities[good].inventory, origin.inventory - 1.0);
        let plan = world.quote_freight(lot, "place:london", ModeSet::ALL).unwrap();
        assert!(plan.route().legs.iter().any(|leg| leg.segment_id == "sea:011"));
        let journey = plan.arrival_minute();
        let fare = plan.fare_centimes();
        world.dispatch_quoted_freight(lot, plan).unwrap();
        let mut world = restore(&bootstrap, &world);
        world.advance_migrated_domains(journey, &managed).unwrap();
        let destination = world.macro_economy.markets()[target].commodities[good].inventory;
        // This is a funded-buyer transport scenario, like the tea route above.
        // Income-sensitive textile orders need not leave a replenishment bid
        // after the voyage. Use existing cash and retain the unfunded rejection.
        let buyer = world.macro_economy.markets()[target].id.clone();
        let center = world.stock_center(target, "place:london");
        let arrival_value = world.freight_bid_at(target, &center, good, 1000).unwrap().amount_centimes;
        let funding = (arrival_value - world.macro_economy.bid_budget(target, good, &world.ledger)).max(0);
        if funding > 0 {
            assert!(world.freight_sale_quote(lot).is_err());
            let payer = world.balance().unwrap().account_id.to_owned();
            world.ledger.ensure_market_seller(&buyer).unwrap();
            let account = world.ledger.default_account(&buyer).unwrap().account_id.to_owned();
            let before = world.balance().unwrap().cash;
            world.ledger.transfer("fixture:wool_buyer", &payer, &account, funding,
                world.clock.snapshot().total_minutes, "loan_issue", "fixture:wool_buyer").unwrap();
            assert_eq!(world.balance().unwrap().cash, before - funding);
        }
        let reserve = world.macro_economy.markets()[target].gold_reserve_units;
        let local_cash = world.ledger.market_cash(&buyer);
        let cash = world.balance().unwrap().cash;
        let (bid, sale) = world.freight_sale_quote(lot).unwrap();
        let net = world.sell_freight(lot, bid).unwrap();
        assert_eq!(world.macro_economy.markets()[target].commodities[good].inventory, destination + 1.0);
        assert_eq!(world.balance().unwrap().cash, cash + sale);
        let redeemed = reserve - world.macro_economy.markets()[target].gold_reserve_units;
        assert_eq!(redeemed, (sale - local_cash).max(0) as f64);
        assert_eq!(world.ledger.market_cash(&buyer), local_cash + redeemed as i64 - sale);
        assert_eq!(net, sale - purchase - fare);
        println!("Australian wool 1 t: source {:.3} -> {:.3}; London {:.3} -> {:.3}; buy {} sale {sale} fare {fare} net {net} arrival minute {journey}",
            origin.inventory, origin.inventory - 1.0, destination, destination + 1.0, purchase);
        assert!(restore(&bootstrap, &world).sell_freight(lot, bid).is_err());
    }

    #[test]
    fn transport_freight_unfunded_destination_preserves_ownership_and_can_forward_the_lot() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create(FRANCE).unwrap();
        let price = world.quote_stock(GOOD, 1000).unwrap().unit_centimes;
        let id = world.buy_freight(GOOD, 1000, price).unwrap();
        let plan = world
            .quote_freight(id, "place:london", ModeSet::ALL)
            .unwrap();
        let arrival = plan.arrival_minute();
        world.dispatch_quoted_freight(id, plan).unwrap();
        world
            .advance_migrated_domains(arrival, &BTreeMap::new())
            .unwrap();
        // Today's formal market can use both receipts and its finite reserve.
        // Make the intended unfunded buyer explicit in this saved test scenario.
        let market = world.macro_economy.markets()["british_isles_1900"].id.clone();
        let available = world.ledger.market_cash(&market);
        if available > 0 {
            let account = world.ledger.default_account(&market).unwrap().account_id.to_owned();
            world.ledger.reserve("fixture:unfunded_buyer", &account, available).unwrap();
        }
        let mut save = world.snapshot();
        let states = &mut save["markets"][1].as_array_mut().unwrap().iter_mut()
            .find(|row| row[0] == "market_states").unwrap()[1][1];
        let state = &mut states.as_array_mut().unwrap().iter_mut()
            .find(|row| row[0] == market).unwrap()[1][1];
        state.as_array_mut().unwrap().iter_mut().find(|row| row[0] == "gold_reserve_units").unwrap()[1]
            = crate::legacy_variant::encode_number(0.);
        let mut world = bootstrap.restore_native(serde_json::from_value(save).unwrap()).unwrap();
        assert_eq!(world.macro_economy.bid_budget("british_isles_1900", GOOD, &world.ledger), 0);
        let cash = world.balance().unwrap().cash;
        assert!(world.freight_sale_quote(id).is_err());
        assert!(world.sell_freight(id, price).is_err());
        assert_eq!(world.balance().unwrap().cash, cash);
        assert_eq!(
            world.freight.lots[&id].state,
            FreightState::Delivered {
                destination: "place:london".into()
            }
        );
        let onward = world
            .quote_freight(id, "place:le_havre", ModeSet::ALL)
            .unwrap();
        assert_eq!(onward.route().from, "place:london");
    }
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct ArmyOrder {
    receiver: String,
    government: String,
    district: AdminId,
    good: String,
    milli: i64,
}

impl ArmyOrder {
    fn matches(&self, lot: &crate::formal_macro::Shipment) -> bool {
        self.good == lot.commodity && MILITARY_GOODS.contains(&self.good.as_str())
            && (1..=MAX_AMOUNT).contains(&self.milli) && self.milli as f64 / 1000. == lot.units
            && (lot.units * 1000.).round() as i64 == self.milli
    }
}

impl InitialWorld {
    pub fn dispatch_player_army_allocation(&mut self, army: &str, from: &str, to: &str,
        good: &str, milli: i64) -> io::Result<()> {
        if !self.armies().get(army).is_some_and(|a| self.player_commands_government(&a.government)) {
            return Err(invalid("no authority to allocate this government's stock"));
        }
        self.dispatch_army_allocation(army, from, to, good, milli)
    }

    /// An organization command. Acquire the same service, permits and
    /// physical stock as any other direct transfer, then address that lot.
    pub(crate) fn dispatch_army_allocation(&mut self, army: &str, from: &str, to: &str,
        good: &str, milli: i64) -> io::Result<()> {
        if self.org_registry.allocation.stopped(army,good)
            || (!self.org_registry.allocation.pending(army,good) && self.allocation_room(army)==0)
            || self.in_transit_army_milli(army,good)>0 {
            return Err(invalid("该军需已有在途批次，或部队当前不能启动补给。"));
        }
        let receiver = self.armies().get(army).filter(|a| a.strength > 0
            && self.army_supplied_by_home(a) && self.military_counter_public(a) && !self.army_unavailable_for_land(army))
            .ok_or_else(|| invalid("not an active public recipient"))?;
        let district = self.deployed_district(receiver).ok_or_else(|| invalid("recipient not deployed"))?;
        let target=self.org_registry.allocation.target(army,good);
        let daily=if good=="preserved_food" {
            (receiver.strength.saturating_add(receiver.condition.wounded) as i64).saturating_mul(self.staple_weight_target())
        } else {receiver.daily_military_demand(true).get(good).copied().unwrap_or(0)};
        let equipment=target.limit(receiver.equipment_targets().get(good).copied().unwrap_or(0));
        let deficit=(equipment-receiver.ordnance.equipment_milli.get(good).copied().unwrap_or(0)).max(0)
            .saturating_add(target.limit(daily)).saturating_sub(self.unissued_army_freight_milli(army,good));
        if milli>deficit {return Err(invalid("超过部队已核定的供应缺口。"));}
        let controls = |p: &str| self.administrative_opening.places.get(p)
            .filter(|&&id| self.supply_controller(id) == Some(receiver.government.as_str()))
            .and_then(|&id| self.administration().get(id))
            .and_then(|r| r.controlling_government_org_id.as_ref()) == Some(&receiver.government);
        if !controls(from) || !controls(to) || self.administrative_opening.places.get(to) != Some(&district)
            || !MILITARY_GOODS.contains(&good) || !(1..=MAX_AMOUNT).contains(&milli)
            || ((milli as f64 / 1000.) * 1000.).round() as i64 != milli {
            return Err(invalid("invalid military allocation endpoints or quantity"));
        }
        let order = ArmyOrder { receiver: army.into(), government: receiver.government.clone(),
            district, good: good.into(), milli };
        self.dispatch_allocation(from, to, good, milli)?;
        let id = self.macro_economy.last_allocation_id().to_owned();
        self.freight.army_orders.insert(id, order);
        Ok(())
    }


    /// On-hand stock in transit or resting at the actual terminal. This is not
    /// public market inventory and cannot be sold by the ordinary cargo menu.
    pub fn military_depot_freight(&self) -> impl Iterator<Item = &FreightLot> {
        self.freight.depot_lots.values()
    }

    #[cfg(test)]
    pub(crate) fn dispatch_depot_freight(&mut self, owner: &str, army: &str, from: &str, to: &str,
        good: &str, milli: i64,
    ) -> io::Result<i64> {
        Ok(self.book_depot_freight(owner,army,from,to,good,milli,MAX_AMOUNT)?.0)
    }

    // A named carrier buys its own bunker invoice at checkout. Otherwise the
    // public line must include each real quay's fuel in the signed fare.
    fn priced_depot_plan(&self, plan: Plan, good: &str, milli: i64) -> Option<Plan> {
        if self.marine_manifest(&plan, good, milli).ok()?.is_some() {
            return Some(plan);
        }
        let plan = self.macro_economy.quote_pooled_sea(&self.transport, plan, Traffic::PlayerFreight, i64::MAX).ok()?;
        if plan.bunker_stops().any(|(port, call)| !marine_propulsion::pooled_quay_open(
            &self.transport, &self.administrative_opening, &self.administrative_state, port, call,
        )) { return None; }
        Some(plan)
    }

    // No booking or debit at quote time. Other units can consume the very
    // same departure before checkout, so an old quote is never a reservation.
    pub(in crate::formal_bootstrap) fn quote_depot_freight(&mut self, owner: &str, army: &str, from: &str, to: &str,
        good: &str, milli: i64,
    ) -> io::Result<Option<(i64,Plan)>> {
        if self.org_registry.allocation.stopped(army,good)
            || (!self.org_registry.allocation.pending(army,good) && self.allocation_room(army)==0)
            || self.in_transit_army_milli(army,good)>0 { return Ok(None); }
        let Some(unit) = self.armies().get(army) else { return Ok(None) };
        if unit.government != owner || !self.army_supplied_by_home(unit)
            || !self.military_counter_public(unit) { return Ok(None); }
        if from == to || !MILITARY_GOODS.contains(&good) || !(1..=MAX_AMOUNT).contains(&milli) {
            return Err(invalid("invalid addressed depot freight"));
        }
        let Some(modes) = self.trade_policy().modes_for_good(from, to, None, good) else { return Ok(None) };
        let mass = self.macro_economy.freight_mass(good)?;
        let now = self.clock.snapshot().total_minutes;
        let quote=|transport:&mut crate::transport::operations::Operations,qty|transport.quote_weighed(from,to,None,modes,
            mass.slots_milli(qty)?,now,Traffic::PlayerFreight,Some(mass.grams_milli(qty)?));
        let (milli,plan)=if let Ok(p)=quote(&mut self.transport,milli){(milli,p)}else{
            let Ok(one)=quote(&mut self.transport,1) else{return Ok(None)};
            let ceiling=one.route().legs.iter().filter_map(|l|self.transport.service_capacity(&l.segment_id,&l.from))
                .map(|c|c.line_limit.min(c.service_limit).min(c.cargo_limit)).min().unwrap_or(0);
            let part=milli.min((mass.units_fitting(ceiling)*1000.).floor() as i64);
            if part<=0 || part==milli{return Ok(None)}
            let Ok(p)=quote(&mut self.transport,part) else{return Ok(None)}; (part,p)
        };
        let Some(plan) = self.priced_depot_plan(plan, good, milli) else { return Ok(None) };
        if plan.fare_centimes()<=0 || !plan.canal_dues_allowed(&self.ledger,true) {return Ok(None);}
        Ok(Some((milli,plan)))
    }

    pub(in crate::formal_bootstrap) fn book_depot_freight(&mut self, owner:&str,army:&str,
        from:&str,to:&str,good:&str,milli:i64,cap:i64)->io::Result<(i64,i64)> {
        if cap<=0 {return Ok((0,0));}
        let Some((mut milli,mut plan))=self.quote_depot_freight(owner,army,from,to,good,milli)?
            else {return Ok((0,0));};
        if plan.fare_centimes()>cap {
            // Try a reduced load once. Minimum fares and fixed dues still bind.
            let part=((i128::from(milli)*i128::from(cap))/i128::from(plan.fare_centimes())) as i64;
            if part<=0 {return Ok((0,0));}
            let Some(smaller)=self.quote_depot_freight(owner,army,from,to,good,part)? else {return Ok((0,0));};
            (milli,plan)=smaller;
            if plan.fare_centimes()>cap {return Ok((0,0));}
        }
        let Some(leg) = self.purchase_depot_leg(owner, good, milli, plan)? else { return Ok((0,0)) };
        let fare=leg.fare_centimes;
        let id = leg.reservation_id;
        let lot = FreightLot {
            id, good: good.into(), quantity_milli: milli, origin: leg.from.clone(), owner: owner.into(),
            consignee_army: Some(army.into()), purchase_unit_price: 0, retail_ticks: None, purchase_centimes: 0,
            freight_centimes: leg.fare_centimes, carrier_account_id: leg.carrier_account_id.clone(),
            arbitrage: None, equipment: None,
            state: FreightState::InTransit { reservation_id: id, destination: leg.to.clone() },
            dispatches: vec![leg],
        };
        self.freight.depot_lots.insert(id, lot);
        Ok((milli,fare))
    }

    fn purchase_depot_leg(&mut self, owner: &str, good: &str, milli: i64, plan: Plan)
        -> io::Result<Option<Dispatch>>
    {
        if !plan.canal_dues_allowed(&self.ledger,true) { return Ok(None); }
        let slots=plan.load_units();
        let carrier = plan.route().carrier_account_id.clone();
        let fare = plan.fare_centimes();
        if fare <= 0 || carrier.as_deref().is_some_and(|id| !self.ledger.is_carrier_account(id))
            || self.ledger.default_account(owner).is_none_or(|a| a.available < fare)
        { return Ok(None); }
        let fuel = match self.marine_manifest(&plan, good, milli) {
            Ok(fuel) => fuel,
            Err(_) => return Ok(None),
        };
        let plan = if let Some(bunker) = &fuel {
            let Ok(bills) = self.bunker_invoices(bunker, None) else { return Ok(None) };
            let cost = bills.iter().map(|bill| bill.cost).sum::<i64>();
            if self.ledger.default_account(&bunker.owner).is_none_or(|a| a.available < cost) {
                return Ok(None);
            }
            let calls = self.bunker_calls(bunker, plan.quoted_bunker_fare());
            plan.with_bunker_calls(calls)
        } else { plan };
        let from = plan.route().from.clone();
        let to = plan.route().to.clone();
        let id = self.transport.reserve_freight(plan)?;
        let paid = if let Some(fuel) = fuel { self.settle_marine_passage(owner, fare, id, fuel) }
            else { self.pay_passage(owner, fare, id) };
        if let Err(err) = paid {
            self.transport.finish(id);
            // Rejected stock/fuel invoice leaves the actual depot untouched.
            return Err(err);
        }
        Ok(Some(Dispatch { lost_milli: 0, ordinary_marine_loss: None, reservation_id: id,
            carrier_account_id: carrier, from, to, mass_slots: Some(slots), fare_centimes: fare,
            refund_centimes: 0, landed: None }))
    }

    fn depot_station_controlled(&self, owner: &str, station: &str) -> Option<AdminId> {
        let district = self.administrative_opening.station_district(self.transport.network(), station)?;
        let local = self.administration().get(district)?;
        (!local.contested && local.controlling_government_org_id.as_deref() == Some(owner)
            && self.supply_controller(district) == Some(owner)).then_some(district)
    }

    fn depot_still_addressed(&self, lot: &FreightLot) -> bool {
        let Some(army) = lot.consignee_army.as_ref().and_then(|id| self.armies().get(id)) else { return false };
        army.government == lot.owner && army.strength > 0 && self.army_supplied_by_home(army)
            && lot.dispatches.first().and_then(|leg| self.administrative_opening
                .station_district(self.transport.network(), &leg.to))
                .is_some_and(|d| self.deployed_district(army) == Some(d))
    }

    pub(in crate::formal_bootstrap) fn interrupted_depot_milli(&self, army: &str, good: &str) -> i64 {
        self.freight.depot_lots.values().filter(|lot| lot.consignee_army.as_deref() == Some(army)
            && lot.good == good && matches!(lot.state, FreightState::Interrupted { .. })
            && self.depot_still_addressed(lot))
            .fold(0i64, |n, lot| n.saturating_add(lot.quantity_milli))
    }

    pub(in crate::formal_bootstrap) fn can_release_depot_assignment(&self, army: &str, good: &str) -> bool {
        let held = self.interrupted_depot_milli(army, good);
        held > 0 && held == self.in_transit_army_milli(army, good)
    }

    // The carriage has already ended and the untravelled fare was refunded.
    // Relinquish only the reservation of stock for this specific unit.
    pub(in crate::formal_bootstrap) fn release_depot_assignment(&mut self, army: &str, good: &str) {
        let Some(unit) = self.armies().get(army).filter(|a| self.army_supplied_by_home(a)) else { return };
        let owner = unit.government.clone();
        // An old stop may predate a redeployment. Returning to the former
        // district after reopening the channel must not revive that order.
        for lot in self.freight.depot_lots.values_mut() {
            if lot.consignee_army.as_deref() == Some(army) && lot.good == good && lot.owner == owner
                && matches!(lot.state, FreightState::Interrupted { .. }) {
                lot.consignee_army = None;
            }
        }
    }

    // An interrupted consignment already left the depot. Only its remaining
    // fare authority and actual load can be reused, with a fresh reservation.
    pub(in crate::formal_bootstrap) fn resume_depot_freight(&mut self, army: &str, good: &str, need: i64)
        -> io::Result<()>
    {
        if self.freight.depot_lots.is_empty() || self.org_registry.allocation.stopped(army, good)
            || self.unissued_army_freight_milli(army, good) >= need { return Ok(()); }
        let Some(unit) = self.armies().get(army) else { return Ok(()) };
        if unit.destination.is_some() || !self.military_counter_public(unit)
            || self.army_unavailable_for_land(army) { return Ok(()); }
        let held = self.interrupted_depot_milli(army, good);
        if held == 0 || self.in_transit_army_milli(army, good) - held >= need { return Ok(()); }
        // Older saves can contain several interrupted bookings for one good.
        // Try the next lot if the first cannot leave its actual station.
        let ids: Vec<_> = self.freight.depot_lots.iter().filter_map(|(&id, lot)|
            (lot.consignee_army.as_deref() == Some(army) && lot.good == good
                && matches!(lot.state, FreightState::Interrupted { .. }) && self.depot_still_addressed(lot))
                .then_some(id)).collect();
        for id in ids {
            let Some(plan) = self.quote_depot_resumption(id)? else { continue };
            let lot = &self.freight.depot_lots[&id];
            let (owner, quantity) = (lot.owner.clone(), lot.quantity_milli);
            let Some(leg) = self.purchase_depot_leg(&owner, good, quantity, plan)? else { continue };
            let lot = self.freight.depot_lots.get_mut(&id).expect("interrupted depot consignment");
            lot.freight_centimes += leg.fare_centimes;
            lot.carrier_account_id = leg.carrier_account_id.clone();
            lot.state = FreightState::InTransit { reservation_id: leg.reservation_id, destination: leg.to.clone() };
            lot.dispatches.push(leg);
            break;
        }
        Ok(())
    }

    fn quote_depot_resumption(&mut self, id: u64) -> io::Result<Option<Plan>> {
        let lot = &self.freight.depot_lots[&id];
        let FreightState::Interrupted { place } = &lot.state else { return Ok(None) };
        let target = &lot.dispatches[0].to;
        let Some(stop) = self.depot_station_controlled(&lot.owner, place) else { return Ok(None) };
        if self.depot_station_controlled(&lot.owner, target).is_none_or(|d| d == stop) || lot.freight_room() <= 0 {
            return Ok(None);
        }
        let Some(modes) = self.freight_trade_modes(lot, place, target, &self.trade_policy()) else { return Ok(None) };
        let slots = self.macro_economy.freight_mass(&lot.good)?.slots_milli(lot.quantity_milli)?;
        let grams=self.macro_economy.freight_mass(&lot.good)?.grams_milli(lot.quantity_milli)?;
        let Ok(plan) = self.transport.quote_weighed(place,target,Some(&lot.origin),modes,slots,
            self.clock.snapshot().total_minutes,Traffic::PlayerFreight,Some(grams)) else {return Ok(None)};
        let Some(plan) = self.priced_depot_plan(plan, &lot.good, lot.quantity_milli) else { return Ok(None) };
        if plan.fare_centimes() > lot.freight_room() || plan.route().from != *place || plan.route().to != *target {
            return Ok(None);
        }
        Ok(Some(plan))
    }

    fn settle_depot_freight(&mut self) -> io::Result<()> {
        let stopped: Vec<_> = self.freight.depot_lots.iter().filter_map(|(&id, lot)| {
            let FreightState::InTransit { reservation_id, .. } = &lot.state else { return None };
            let completed = self.transport.completed(*reservation_id);
            let station = completed.or_else(|| self.transport.held(*reservation_id))?.to_owned();
            Some((id, *reservation_id, station, completed.is_some()))
        }).collect();
        for (id, reservation, station, arrived) in stopped {
            let lot = &self.freight.depot_lots[&id];
            let owner = lot.owner.clone();
            let refund = self.transport.unused_fare(reservation).unwrap_or(0);
            if arrived {
                if let Some(carrier) = lot.carrier_account_id.as_deref() {
                    let fare = lot.dispatches.last().expect("paid depot dispatch").fare_centimes;
                    let reference = format!("transport:{reservation}");
                    let payment = format!("depot-freight:carrier:{reservation}");
                    if !self.ledger.has_payment(&payment, TRANSPORT_ACCOUNT, carrier, fare,
                        "freight", &reference)
                    {
                        self.finance.trade_ledger(&mut self.ledger)?.transfer(&payment, TRANSPORT_ACCOUNT,
                            carrier, fare, self.clock.snapshot().total_minutes,
                            "freight", &reference)?;
                    }
                }
                let plan=self.transport.plan(reservation).expect("arrived depot freight");
                plan.pay_canal_dues(&mut self.ledger,reservation,lot.carrier_account_id.as_deref().unwrap_or(TRANSPORT_ACCOUNT),self.clock.snapshot().total_minutes)?;
            } else {
                self.transport.pay_completed_canal_dues(&mut self.ledger, reservation, TRANSPORT_ACCOUNT,
                    self.clock.snapshot().total_minutes)?;
                self.refund_passage(&owner, refund, reservation)?;
            }
            let lot = self.freight.depot_lots.get_mut(&id).expect("indexed depot freight");
            let leg = lot.dispatches.last_mut().expect("paid depot dispatch");
            leg.landed = Some(station.clone());
            leg.refund_centimes = refund;
            lot.freight_centimes -= refund;
            lot.state = if arrived { FreightState::Delivered { destination: station } }
                else { FreightState::Interrupted { place: station } };
            self.transport.finish(reservation);
        }
        let claimable: Vec<_> = self.freight.depot_lots.iter().filter_map(|(&id, lot)| {
            let FreightState::Delivered { destination } = &lot.state else { return None };
            let recipient = lot.consignee_army.as_ref()?;
            let army = self.armies().get(recipient)?;
            let district = self.depot_station_controlled(&lot.owner, destination)?;
            (army.government == lot.owner && army.strength > 0 && army.destination.is_none()
                && self.army_supplied_by_home(army) && self.military_counter_public(army) && !self.army_unavailable_for_land(recipient)
                && self.deployed_district(army) == Some(district))
                .then(|| (id, recipient.clone(), lot.good.clone(), lot.quantity_milli))
        }).collect();
        for (id, recipient, good, n) in claimable {
            let stores = self.freight.delivered.entry(recipient).or_default();
            let row = stores.entry(good).or_default();
            if n <= MAX_AMOUNT - *row {
                *row += n;
                self.freight.depot_lots.remove(&id);
            }
        }
        Ok(())
    }

    fn validate_depot_freight(&self) -> io::Result<()> {
        let mut tickets = BTreeSet::new();
        for (&id, lot) in &self.freight.depot_lots {
            let unrouted = || invalid("invalid saved depot consignment");
            let first = lot.dispatches.first().ok_or_else(unrouted)?;
            let leg = lot.dispatches.last().ok_or_else(unrouted)?;
            let reservation = leg.reservation_id;
            let network = self.transport.network();
            let payer = self.ledger.default_account(&lot.owner).ok_or_else(unrouted)?;
            let slots = self.macro_economy.freight_mass(&lot.good)?.slots_milli(lot.quantity_milli)?;
            let grams=self.macro_economy.freight_mass(&lot.good)?.grams_milli(lot.quantity_milli)?;
            let mut net = 0;
            let mut previous = 0;
            let mut from = lot.origin.as_str();
            for (index, row) in lot.dispatches.iter().enumerate() {
                let ticket = row.reservation_id;
                let paid = row.posted_fare(&self.ledger, payer.account_id)?;
                let refunded = self.ledger.posted_amount(&format!("transport:refund:{ticket}"),
                    TRANSPORT_ACCOUNT, payer.account_id, "transport_refund", &format!("transport:{ticket}"));
                if ticket <= previous || !tickets.insert(ticket) || row.from != from || row.to != first.to
                    || row.from == row.to || network.routing_node(&row.from).is_none()
                    || row.carrier_account_id.as_deref().is_some_and(|c| !self.ledger.is_carrier_account(c))
                    || row.lost_milli != 0 || row.ordinary_marine_loss.is_some() || row.mass_slots != Some(slots)
                    || paid <= 0 || paid > first.fare_centimes - net || !(0..=paid).contains(&row.refund_centimes)
                    || row.refund_centimes != refunded.unwrap_or(0) { return Err(unrouted()); }
                if index + 1 < lot.dispatches.len() {
                    from = row.landed.as_deref().ok_or_else(unrouted)?;
                }
                net += paid - row.refund_centimes;
                previous = ticket;
            }
            let paid = leg.fare_centimes;
            let destination = network.routing_node(&leg.to);
            let valid_state = match &lot.state {
                FreightState::InTransit { reservation_id, destination: to } if *reservation_id == reservation => {
                    self.validate_bunker_calls(reservation)?;
                    self.transport.traffic(reservation) == Some(Traffic::PlayerFreight)
                        && self.transport.plan(reservation).is_some_and(|p| Some(p.route().to.as_str()) == destination
                            && p.cargo_matches(grams)
                            && network.routing_node(p.naval_origin()) == network.routing_node(&lot.origin)
                            && p.route().from == leg.from && p.route().carrier_account_id == leg.carrier_account_id
                            && p.fare_centimes() == paid && Some(p.load_units()) == leg.mass_slots)
                        && *to == leg.to && leg.landed.is_none() && leg.refund_centimes == 0
                }
                FreightState::Delivered { destination: to } =>
                    leg.landed.as_ref() == Some(to) && leg.to == *to && leg.refund_centimes == 0
                        && leg.carrier_account_id.as_deref().is_none_or(|carrier| {
                            self.ledger.has_payment(&format!("depot-freight:carrier:{reservation}"), TRANSPORT_ACCOUNT,
                                carrier, paid, "freight", &format!("transport:{reservation}"))
                        }),
                FreightState::Interrupted { place } =>
                    leg.landed.as_ref() == Some(place) && network.routing_node(place).is_some(),
                _ => false,
            };
            if id == 0 || id != lot.id || id != first.reservation_id || destination.is_none()
                || lot.carrier_account_id != leg.carrier_account_id
                || self.political_organization(&lot.owner).is_none()
                || lot.consignee_army.as_ref().map_or(!matches!(lot.state, FreightState::Interrupted { .. }),
                    |a| !self.armies().contains_key(a))
                || !MILITARY_GOODS.contains(&lot.good.as_str()) || !(1..=MAX_AMOUNT).contains(&lot.quantity_milli)
                || lot.arbitrage.is_some() || lot.equipment.is_some()
                || lot.purchase_centimes != 0 || lot.purchase_unit_price != 0 || lot.retail_ticks.is_some()
                || lot.freight_centimes != net || !valid_state
            { return Err(unrouted()); }
        }
        Ok(())
    }

    fn assigned_recipient(&self, order: &ArmyOrder) -> bool {
        // A change of posture cannot cancel a signed direct allocation.
        // The original command, presence and custody are still required.
        self.armies().get(&order.receiver).is_some_and(|a| a.strength > 0 && a.government == order.government
            && self.army_supplied_by_home(a) && !self.army_unavailable_for_land(&order.receiver)
            && self.supply_controller(order.district) == Some(order.government.as_str())
            && self.deployed_district(a) == Some(order.district))
    }

    pub(crate) fn in_transit_army_milli(&self, army: &str, good: &str) -> i64 {
        // Waiting for a replacement service is still part of the original
        // order while its consignee holds the destination assignment.
        let depot = self.freight.depot_lots.values().filter(|lot| lot.consignee_army.as_deref()==Some(army)
            && lot.good == good && self.armies().get(army).is_some_and(|a|
                a.government == lot.owner && self.army_supplied_by_home(a) && match &lot.state {
                    FreightState::InTransit { .. } => true,
                    FreightState::Interrupted { .. } => self.depot_still_addressed(lot),
                    FreightState::Delivered { destination } => self.administrative_opening
                        .station_district(self.transport.network(), destination).is_some_and(|d|
                            self.deployed_district(a) == Some(d) && self.supply_controller(d) == Some(lot.owner.as_str())),
                    _ => false,
                }))
            .fold(0i64, |sum, lot| sum.saturating_add(lot.quantity_milli));
        self.freight.army_orders.iter().filter(|(id, o)| o.receiver == army && o.good == good
            && self.assigned_recipient(o)
            && self.macro_economy.army_lot(id).is_some_and(|lot| lot.carriage.as_ref().is_some_and(|c| !c.returning)))
            .fold(depot, |sum, (_,o)| sum.saturating_add(o.milli))
    }

    pub(in crate::formal_bootstrap) fn unissued_army_freight_milli(&self, army: &str, good: &str) -> i64 {
        self.freight.delivered.get(army).and_then(|stock| stock.get(good)).copied().unwrap_or(0)
    }

    // A consignment keeps its owner and physical station until handover.
    // If its addressee has left that command, a local unit of the same owner
    // may draw it on actual demand. Keep any remainder in that unit's stores.
    fn recover_landed_depot_lots(&mut self, army: &str, good: &str, limit: i64) {
        let mut held = self.unissued_army_freight_milli(army, good);
        if held >= limit || self.org_registry.allocation.stopped(army, good) { return; }
        let Some(unit) = self.armies().get(army) else { return };
        let Some(d) = self.deployed_district(unit) else { return };
        if unit.strength == 0 || unit.destination.is_some() || self.army_unavailable_for_land(army)
            || !self.army_supplied_by_home(unit) || !self.military_counter_public(unit) { return; }
        let mut claims = Vec::new();
        for (&id, lot) in &self.freight.depot_lots {
            if lot.good != good || lot.owner != unit.government || lot.quantity_milli > MAX_AMOUNT - held { continue; }
            let station = match &lot.state {
                FreightState::Delivered { destination } => destination,
                FreightState::Interrupted { place } => place,
                _ => continue,
            };
            if self.depot_station_controlled(&lot.owner, station) != Some(d)
                || lot.consignee_army.as_deref() != Some(army) && self.depot_still_addressed(lot) { continue; }
            held += lot.quantity_milli;
            claims.push(id);
            if held >= limit { break; }
        }
        if !claims.is_empty() {
            for id in claims { self.freight.depot_lots.remove(&id); }
            self.freight.delivered.entry(army.to_owned()).or_default().insert(good.to_owned(), held);
        }
    }

    pub(crate) fn take_army_allocation(&mut self, army: &str, good: &str, limit: i64) -> i64 {
        if !self.freight.depot_lots.is_empty() { self.recover_landed_depot_lots(army, good, limit); }
        let Some(stock) = self.freight.delivered.get_mut(army) else { return 0 };
        let Some(q) = stock.get_mut(good) else { return 0 };
        let issued = limit.max(0).min(*q);
        *q -= issued;
        if *q == 0 { stock.remove(good); }
        if stock.is_empty() { self.freight.delivered.remove(army); }
        issued
    }

    pub(crate) fn missed_army_milli(&self, army: &str, good: &str) -> i64 {
        self.freight.missed.get(army).and_then(|m| m.get(good))
            .filter(|(day,_)| *day >= self.clock.current_day()).map_or(0, |(_,n)| *n)
    }

    fn underground_recipient(&self, district: AdminId, sender: &str) -> Option<&str> {
        let row = self.administration().get(district)?;
        let mut largest = None;
        let mut strength = 0u128;
        for (id, unit) in self.armies() {
            if unit.strength == 0 || id == sender || unit.destination.is_some()
                || self.army_unavailable_for_land(id)
                || self.military_counter_public(unit) || self.military_organization(&unit.organization).is_none()
                || self.deployed_district(unit) != Some(district) { continue; }
            strength += u128::from(unit.strength);
            if largest.is_none_or(|(_, n)| unit.strength > n) { largest = Some((id.as_str(), unit.strength)); }
        }
        let recipient = largest?.0;
        let guard = self.district_decisions().filter_map(|d| {
            let DistrictAction::PublicOrder { army } = &d.order.action else { return None };
            if d.order.district != district || !(0..7).contains(&(self.clock.current_day() - d.minute / MINUTES_PER_DAY))
                || !self.can_garrison(&d.order.government,district,army) { return None; }
            Some(army)
        }).collect::<BTreeSet<_>>().into_iter().map(|army| u128::from(self.armies()[army].strength.min(500))).sum::<u128>();
        // Integer comparisons keep the game deterministic on every platform.
        (guard * 10_000 < strength * (10_000 + u128::from(row.unrest_bp))).then_some(recipient)
    }


    fn settle_army_allocations(&mut self) -> io::Result<()> {
        let lots: Vec<_> = self.freight.army_orders.keys().cloned().collect();
        let minute = self.clock.snapshot().total_minutes;
        for id in lots {
            let order = &self.freight.army_orders[&id];
            let Some(lot) = self.macro_economy.army_lot(&id) else {
                self.freight.army_orders.remove(&id);
                continue;
            };
            if !order.matches(lot) { return Err(invalid("allocation manifest differs from shipment")); }
            let freight = lot.carriage.as_ref().ok_or_else(|| invalid("missing allocation carriage"))?;
            if freight.returning || !self.assigned_recipient(order) {
                // A moved or surrendered unit cannot teleport goods. Ordinary
                // market arrival/return is now solely responsible for the lot.
                self.freight.army_orders.remove(&id);
                continue;
            }
            let reservation = freight.reservation;
            let at = |node: &str| self.administrative_opening.station_district(self.transport.network(), node);
            if let Some(vehicle) = self.transport.active_vehicle(reservation) {
                if at(vehicle.to).and_then(|d| self.underground_recipient(d, &order.receiver)).is_some() {
                    // Stop means *next station*. Neither the last station nor an
                    // anticipated one can take custody of a moving shipment.
                    self.transport.stop(reservation)?;
                }
                continue;
            }
            if self.transport.moving(reservation) { continue; }
            let Some(node) = self.transport.location(reservation) else { continue; };
            if node == freight.from { continue; }
            let arrived = self.transport.completed(reservation).is_some();
            let station = node.to_owned();
            let district = at(node);
            let captured = district.and_then(|d| self.underground_recipient(d, &order.receiver)).map(str::to_owned);
            let taker = if let Some(unit) = &captured {
                self.transport.stop(reservation)?;
                unit
            } else if arrived && district == Some(order.district) {
                &order.receiver
            } else {
                if arrived { self.freight.army_orders.remove(&id); }
                continue;
            };
            let mut stock = self.freight.delivered.get(taker).and_then(|m| m.get(&order.good)).copied().unwrap_or(0);
            self.macro_economy.collect_army_lot(&id, &station, &mut self.transport, &mut self.ledger, minute, &mut stock)?;
            self.freight.delivered.entry(taker.clone()).or_default().insert(order.good.clone(), stock);
            if captured.is_some() {
                // Only the next procurement issue observes the failed receipt;
                // unrelated goods and later market purchases are not blocked.
                let day = self.clock.current_day() + i64::from(minute % MINUTES_PER_DAY != 0);
                let miss = self.freight.missed.entry(order.receiver.clone()).or_default()
                    .entry(order.good.clone()).or_insert((day, 0));
                if miss.0 != day { *miss = (day,0); }
                miss.1 = miss.1.saturating_add(order.milli).min(MAX_AMOUNT);
            }
            self.freight.army_orders.remove(&id);
        }
        Ok(())
    }

    pub(crate) fn registration_allows_recruitment(&self, district: AdminId) -> bool {
        self.administration().get(district).is_some_and(|row| !row.occupation_restricts_recruitment())
    }

    pub(crate) fn occupation_tax_share_bp(&self, district: AdminId) -> u16 {
        let Some(row) = self.administration().get(district) else { return 0 };
        if !row.occupation_restricts_recruitment() { return 10_000; }
        let faction = row.controlling_government_org_id.as_deref()
            .and_then(|government| self.market_org_id(government).ok())
            .and_then(|government| self.org_registry.live(&government).ok())
            .and_then(|government| government.resident_faction());
        row.collectible_share_bp(faction)
    }

    fn reserve_cell(&self, id: &str) -> io::Result<(AdminId, MilitaryCell)> {
        let parcel = &self.military_reserve_uses().find(|(key, row)| *key == id && row.released.is_none())
            .ok_or_else(|| invalid("inactive military reserve"))?.1.parcel;
        let district = self.military_reserve_district(&parcel.city_id)?;
        let points = super::enterprise_construction::allocated_reserve_points(
            &self.enterprise_opening.city_models, &BTreeSet::from([parcel.city_id.as_str()]))?;
        let cell = points.into_iter().find(|(key, _)| key == parcel).and_then(|(_,p)| MilitaryCell::at_with_topology(p, 5, self.military_grid_topology()))
            .ok_or_else(|| invalid("reserve has no located five-kilometre parcel"))?;
        Ok((district,cell))
    }

    fn is_at_war(&self, host: &str, foreign: &str) -> bool {
        self.bilateral_relation(host,foreign).is_some_and(|r| r.conflict == Conflict::War)
    }

    pub fn grant_military_concession(&mut self, reserve: &str, branch: &OrgId) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let allocation = self.military_reserve_uses().find(|(id, row)| *id == reserve && row.released.is_none())
            .ok_or_else(|| invalid("inactive military reserve"))?.1;
        let host = self.reserve_authority(&allocation.organization, &self.player, &allocation.parcel)?;
        let (district,cell) = self.reserve_cell(reserve)?;
        let foreign = self.military_organization(branch).and_then(|o| o.parent())
            .map(OrgId::as_str).filter(|g| *g != host && self.diplomatic_actor(g) && !self.is_at_war(host,g))
            .ok_or_else(|| invalid("an active foreign branch at peace is required"))?;
        let lease = MilitaryConcession { reserve: reserve.into(), cell,
            host: host.into(), foreign: foreign.into(), branch: branch.clone() };
        if !AdminStateTable::grant_concession(&mut self.administrative_state, district, lease) {
            return Err(invalid("lease conflicts with the reserve or control of this district"));
        }
        Ok(())
    }

    pub(crate) fn validate_concession_entry(&self, mover: &str, next: [f64;2]) -> io::Result<()> {
        if self.military_reserve_uses().next().is_none() { return Ok(()); }
        let cell = MilitaryCell::at_with_topology(next, 5, self.military_grid_topology()).ok_or_else(|| invalid("invalid reserve position"))?;
        if self.administration().concessions().any(|(_,l)| l.cell == cell &&
            !l.permits(mover, cell, self.is_at_war(&l.host, &l.foreign))) {
            return Err(invalid("进入外国军用租界须先进入战争状态"));
        }
        Ok(())
    }

    pub(crate) fn validate_military_freight(&self) -> io::Result<()> {
        self.validate_depot_freight()?;
        for (id, order) in &self.freight.army_orders {
            if !self.armies().contains_key(&order.receiver) || self.administration().get(order.district).is_none()
                || !self.macro_economy.army_lot(id).is_some_and(|lot| order.matches(lot)
                    && lot.carriage.as_ref().is_some_and(|c| !c.returning)) {
                return Err(invalid("invalid saved military allocation"));
            }
        }
        let valid = |id:&str, g:&str, n:i64| self.armies().contains_key(id)
            && MILITARY_GOODS.contains(&g) && (1..=MAX_AMOUNT).contains(&n);
        if self.freight.delivered.iter().any(|(id,m)| m.is_empty() || m.iter().any(|(g,&n)| !valid(id,g,n)))
            || self.freight.missed.iter().any(|(id,m)| m.is_empty()
                || m.iter().any(|(g,&(d,n))| !valid(id,g,n) || !(0..=self.clock.current_day()+1).contains(&d))) {
            return Err(invalid("invalid saved unit stores"));
        }
        let mut leased = BTreeSet::new();
        for (district, lease) in self.administration().concessions() {
            if !leased.insert(lease.cell) || self.reserve_cell(&lease.reserve)? != (district, lease.cell)
                || self.military_organization(&lease.branch).and_then(|o| o.parent()).map(OrgId::as_str) != Some(&lease.foreign) {
                return Err(invalid("invalid saved foreign military concession"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod p75_army_freight {
    use super::*;
    use crate::org_core::{Amendment, Percent};
    use crate::{administrative::Occupation,
        formal_bootstrap::bulk_trade::tests::three_continent_markets};
    use std::sync::Arc;

    const FRONT: &str = "army:front";
    const HIDDEN: &str = "army:underground";
    const FROM: &str = "place:berlin";
    const LAND: &str = "place:chicago";
    const LONDON: &str = "place:london";
    const LIVERPOOL: &str = "place:liverpool";
    const TO: &str = "place:new_york";
    const GOOD: &str = "steel";

    fn opening() -> InitialWorld {
        let mut b = three_continent_markets(&[
            (9650, LAND, "administrative_region:newberry_us_il_state", "united_states_1900", 2),
            (531, LONDON, "administrative_region:gb_historic_surrey", "british_isles_1900", 2),
            (499, LIVERPOOL, "administrative_region:gb_historic_lancashire", "british_isles_1900", 2),
            (562, "place:hamburg", "administrative_region:germany_hamburg", "german_empire", 2),
        ]);
        // The source-only roster lists cities. A stopped consignment records
        // the operating station instead, so register the same district there.
        if let Some(opening) = Arc::get_mut(&mut b.administrative_opening) {
            if let Some(&id) = opening.places.get(LIVERPOOL) {
                opening.places.entry("hub:british_isles_1900:liverpool".into()).or_insert(id);
            }
        }
        let mut w = b.create("united_states_1900").unwrap();
        let owner = "organization:gov_united_states_1900";
        for army in [FRONT, HIDDEN] {
            w.recruit_army(army,owner,TO,if army == FRONT {300} else {100},25).unwrap();
        }
        let origin = w.administrative_opening.places[FROM];
        Arc::make_mut(&mut w.administrative_state).set_control(origin,owner,Occupation::Unoccupied);
        let source = w.stock_center(w.market_unit_at(FROM).unwrap(),FROM);
        w.macro_economy.set_test_local_inventory(&source, GOOD, 100.);
        let inland = w.stock_center(w.market_unit_at(LAND).unwrap(), LAND);
        assert_ne!(inland, w.stock_center(w.market_unit_at(TO).unwrap(), TO));
        w.macro_economy.set_test_local_inventory(&inland, GOOD, 100.);
        w
    }

    fn openness(w: &mut InitialWorld, pct: u8) {
        let id = w.armies()[HIDDEN].organization.clone();
        w.org_registry.amend(&id,Amendment::Openness(Percent::new(pct).unwrap())).unwrap();
    }

    #[test]
    fn p75_openness_reprojects_immediately_and_only_paid_present_guards_count() {
        let mut w = opening();
        let deployed = w.deployed_district(&w.armies()[HIDDEN]).unwrap();
        for pct in [49, 50, 5, 100] {
            openness(&mut w, pct);
            assert_eq!(w.military_counter_public(&w.armies()[HIDDEN]), pct >= 50);
            assert_eq!(w.underground_recipient(deployed, FRONT), (pct < 50).then_some(HIDDEN));
            assert_eq!(w.can_garrison(&w.armies()[HIDDEN].government, deployed, HIDDEN), pct >= 50);
        }
        openness(&mut w,5);
        let owner = w.armies()[FRONT].government.clone();
        // Recruitment invalidates local catchments. Rebuild them as in the
        // existing public-order tests and fund the decision with a real levy.
        w.refresh_administrative_markets();
        let treasury = w.ledger.treasury_account(&owner).unwrap();
        let domestic = w.market_unit_at(TO).unwrap().to_owned();
        w.macro_economy.fund_scenario_treasury(&domestic, &mut w.ledger, &treasury, 0, 10_000).unwrap();
        let before = w.ledger.cash_conservation();
        let free = w.ledger.default_account(&owner).unwrap().available;
        let mut records = w.administrative_opening.records(w.administration());
        records.iter_mut().find(|r| r.admin_id == deployed).unwrap().state.unrest_bp = 2500;
        w.administrative_state = Arc::new(w.administrative_opening.merge(w.administration(), records).unwrap());
        w.apply_district_order(crate::formal_bootstrap::regime::DistrictOrder {
            id: "guard_test".into(), district: deployed, government: owner.clone(),
            action: DistrictAction::PublicOrder {army:FRONT.into()}
        }).unwrap();
        assert_eq!(w.underground_recipient(deployed, FRONT),None);
        assert_eq!(w.ledger.default_account(&owner).unwrap().available,free-7*300);
        assert_eq!(w.ledger.cash_conservation(),before);
        // A historical payment alone cannot provide a garrison.
        w.armies.units.get_mut(FRONT).unwrap().destination = Some(w.armies()[HIDDEN].cell);
        assert_eq!(w.underground_recipient(deployed, FRONT),Some(HIDDEN));
    }

    fn paid_atlantic_origin(w: &mut InitialWorld, owner: &str) -> &'static str {
        let army = &w.armies()[FRONT];
        assert_eq!(army.government, owner);
        assert!(w.army_supplied_by_home(army) && w.military_counter_public(army));
        assert!(!w.org_registry.allocation.stopped(FRONT, GOOD));
        assert!(w.org_registry.allocation.pending(FRONT, GOOD) || w.allocation_room(FRONT) > 0);
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), 0);
        let cash = w.ledger.default_account(owner).unwrap().available;
        let mut failures = Vec::new();
        // Prefer the scheduled Liverpool–New York crossing. Retain the
        // through routes only when their own loading quays can supply them.
        for from in [LIVERPOOL, FROM, LONDON] {
            if let Some((qty, plan)) = w.quote_depot_freight(owner, FRONT, from, TO, GOOD, 1000).unwrap() {
                assert_eq!(qty, 1000);
                assert!(plan.pooled_steam());
                assert!(cash >= plan.fare_centimes(), "{from}: treasury {cash}, fare {}", plan.fare_centimes());
                let (port, call) = plan.bunker_stops().next().unwrap();
                let shore = w.transport.bunker_shore(port).unwrap();
                let district = w.administrative_opening.station_district(w.transport.network(), shore)
                    .or_else(|| call.center.strip_prefix("market:center:").and_then(|p|
                        w.administrative_opening.station_district(w.transport.network(), p)))
                    .unwrap_or_else(|| panic!("{shore} missing operating district for {}", call.center));
                let coal = w.macro_economy.local_good(&call.center, "coal").unwrap().inventory;
                assert!(coal * 1000. >= call.kg as f64);
                crate::administrative::AdminStateTable::set_contested(&mut w.administrative_state, district, true);
                assert_rejected_depot(w, owner, from);
                assert_eq!(coal, w.macro_economy.local_good(&call.center, "coal").unwrap().inventory);
                crate::administrative::AdminStateTable::set_contested(&mut w.administrative_state, district, false);
                return from;
            }
            assert_rejected_depot(w, owner, from);
            let reason = (|| -> io::Result<()> {
                let modes = w.trade_policy().modes_for_good(from, TO, None, GOOD)
                    .ok_or_else(|| invalid("trade policy"))?;
                let slots = w.macro_economy.freight_mass(GOOD)?.slots_milli(1000)?;
                let plan = w.transport.quote_service(from, TO, modes, slots,
                    w.clock.snapshot().total_minutes, Traffic::PlayerFreight)?;
                w.marine_manifest(&plan, GOOD, 1000)?;
                let plan = w.macro_economy.quote_pooled_sea(&w.transport, plan, Traffic::PlayerFreight, i64::MAX)?;
                Err(invalid(format!("check quay districts and dues, fare {}", plan.fare_centimes())))
            })().unwrap_err();
            failures.push(format!("{from}: {reason}"));
        }
        panic!("Atlantic depot, treasury {cash}: {failures:?}");
    }

    fn assert_rejected_depot(w: &mut InitialWorld, owner: &str, from: &str) {
        let ledger = w.ledger.snapshot();
        let schedule = serde_json::to_value(w.transport.state()).unwrap();
        assert!(w.quote_depot_freight(owner, FRONT, from, TO, GOOD, 1000).unwrap().is_none());
        assert_eq!(w.dispatch_depot_freight(owner, FRONT, from, TO, GOOD, 1000).unwrap(), 0);
        assert!(w.military_depot_freight().next().is_none());
        assert!(ledger == w.ledger.snapshot());
        assert_eq!(schedule, serde_json::to_value(w.transport.state()).unwrap());
    }

    fn arrive_paid_depot(w: &mut InitialWorld, ticket: u64, arrival: i64) {
        let calls = w.transport.booked_bunker_calls(ticket)
            .map(|(index, _, call, _, boarded)| {
                assert!(!boarded);
                assert_eq!(call.good, "coal");
                (index, call.center.clone(), call.kg)
            }).collect::<Vec<_>>();
        assert!(!calls.is_empty());
        let coal = |w: &InitialWorld| calls.iter().map(|(_, center, _)| center)
            .collect::<BTreeSet<_>>().into_iter()
            .map(|center| w.macro_economy.local_good(center, "coal").unwrap().inventory).sum::<f64>();
        let before = coal(w);
        w.clock.advance_minutes(arrival - w.clock.snapshot().total_minutes).unwrap();
        w.advance_paid_transport(arrival);
        w.validate_bunker_calls(ticket).unwrap();
        assert!(w.transport.completed(ticket).is_some());
        let kg = calls.iter().map(|(_, _, kg)| kg).sum::<i64>();
        assert!(((before - coal(w)) * 1000. - kg as f64).abs() < 0.01);
        let ledger = w.ledger.snapshot();
        w.advance_paid_transport(arrival);
        assert!(ledger == w.ledger.snapshot());
        assert!(((before - coal(w)) * 1000. - kg as f64).abs() < 0.01);
    }

    fn stopped_depot_lot() -> (InitialWorld, String, u64, i64) {
        use crate::formal_bootstrap::allocation::AllocationChange;
        let mut w = opening();
        openness(&mut w, 100);
        w.refresh_administrative_markets();
        let owner = w.armies()[FRONT].government.clone();
        w.set_army_composition(&owner, FRONT, crate::formal_bootstrap::army::ArmyComposition {
            infantry: 260, artillery: 40, ..Default::default()
        }).unwrap();
        let treasury = w.ledger.treasury_account(&owner).unwrap();
        let domestic = w.market_unit_at(TO).unwrap().to_owned();
        w.macro_economy.fund_scenario_treasury(&domestic, &mut w.ledger, &treasury, 0, 10_000).unwrap();
        let available = w.ledger.default_account(&owner).unwrap().available;
        // Book a real future departure and cancel while still on the platform.
        w.clock.advance_minutes(1).unwrap();
        let from = paid_atlantic_origin(&mut w, &owner);
        let district = w.administrative_opening.places[from];
        Arc::make_mut(&mut w.administrative_state).set_control(district, &owner, Occupation::Unoccupied);
        assert_eq!(w.dispatch_depot_freight(&owner, FRONT, from, TO, GOOD, 1000).unwrap(), 1000);
        let id = w.military_depot_freight().next().unwrap().id;
        let used = w.allocation_view(FRONT).unwrap().active;
        assert!(used > 0);
        assert!(w.apply_player_allocation(FRONT, AllocationChange::Stop(GOOD.into())).is_err());
        w.transport.stop(id).unwrap();
        w.transport.advance(w.clock.snapshot().total_minutes);
        w.settle_freight().unwrap();
        w.validate_military_freight().unwrap();
        assert_eq!(w.allocation_view(FRONT).unwrap().active, used);
        assert_eq!(w.interrupted_depot_milli(FRONT, GOOD), 1000);
        assert_eq!(w.ledger.default_account(&owner).unwrap().available, available);
        assert_eq!(w.take_army_allocation(FRONT, GOOD, 1000), 0);
        assert_eq!(w.dispatch_depot_freight(&owner, FRONT, from, TO, GOOD, 1000).unwrap(), 0);
        (w, owner, id, available)
    }

    #[test]
    fn p75_depot_interruption_rebooks_same_lot_once_with_refunded_fare() {
        let (mut w, owner, id, available) = stopped_depot_lot();
        let treasury = w.ledger.treasury_account(&owner).unwrap();
        let cash = w.ledger.cash_conservation();
        w.ledger.reserve("depot_test_hold", &treasury, available).unwrap();
        w.resume_depot_freight(FRONT, GOOD, 1000).unwrap();
        assert_eq!(w.interrupted_depot_milli(FRONT, GOOD), 1000);
        w.ledger.release("depot_test_hold", available).unwrap();
        w.resume_depot_freight(FRONT, GOOD, 1000).unwrap();
        w.resume_depot_freight(FRONT, GOOD, 1000).unwrap();
        let saved = serde_json::to_vec(&w.freight).unwrap();
        w.freight = serde_json::from_slice(&saved).unwrap();
        w.validate_military_freight().unwrap();
        let lot = &w.freight.depot_lots[&id];
        assert_eq!(lot.dispatches.len(), 2);
        let ticket = lot.dispatches[1].reservation_id;
        assert_ne!(ticket, id);
        assert_eq!(lot.freight_centimes, lot.dispatches[1].fare_centimes);
        assert!(lot.freight_centimes <= lot.dispatches[0].refund_centimes);
        assert_eq!(w.ledger.default_account(&owner).unwrap().available, available - lot.freight_centimes);
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), 1000);
        let arrival = w.transport.plan(ticket).unwrap().arrival_minute();
        arrive_paid_depot(&mut w, ticket, arrival);
        w.settle_freight().unwrap();
        assert_eq!(w.take_army_allocation(FRONT, GOOD, 1000), 1000);
        w.settle_freight().unwrap();
        assert_eq!(w.take_army_allocation(FRONT, GOOD, 1000), 0);
        assert_eq!(w.ledger.cash_conservation(), cash);
        assert_eq!(w.military_depot_freight().count(), 0);
    }

    #[test]
    fn p75_depot_termination_keeps_stock_at_stop_and_reopening_does_not_redispatch() {
        use crate::formal_bootstrap::allocation::AllocationChange;
        let (mut w, owner, id, available) = stopped_depot_lot();
        let used = w.allocation_view(FRONT).unwrap().active;
        w.apply_player_allocation(FRONT, AllocationChange::Stop(GOOD.into())).unwrap();
        assert_eq!(w.allocation_view(FRONT).unwrap().active, used - 1);
        w.apply_player_allocation(FRONT, AllocationChange::Resume(GOOD.into())).unwrap();
        w.resume_depot_freight(FRONT, GOOD, 1000).unwrap();
        w.validate_military_freight().unwrap();
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), 0);
        assert_eq!(w.take_army_allocation(FRONT, GOOD, 1000), 0);
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, 1000), 0);
        let lot = &w.freight.depot_lots[&id];
        assert_eq!(lot.state, FreightState::Interrupted { place: lot.origin.clone() });
        assert_eq!(lot.owner, owner);
        assert!(lot.consignee_army.is_none());
        assert_eq!(lot.quantity_milli, 1000);
        assert_eq!(w.ledger.default_account(&owner).unwrap().available, available);
        // Stage a local unit at the actual station. The source-only fixture
        // uses the named recruiting station instead of a district raster.
        let from = lot.origin.clone();
        let cell = w.world_military_cell_at(w.place_coordinates(&from).unwrap(), 5).unwrap();
        w.stage_army_on_land(HIDDEN, cell);
        let unit = w.armies.units.get_mut(HIDDEN).unwrap();
        unit.recruiting_place = from.clone();
        unit.district = w.administrative_opening.places[&from];
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, 400), 400);
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, 1000), 600);
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, 1000), 0);
        assert_eq!(w.military_depot_freight().count(), 0);
    }

    #[test]
    fn p75_affiliation_release_during_depot_transit_keeps_title_and_single_delivery() {
        let mut w = opening();
        openness(&mut w, 100);
        w.refresh_administrative_markets();
        let owner = w.armies()[FRONT].government.clone();
        let treasury = w.ledger.treasury_account(&owner).unwrap();
        let domestic = w.market_unit_at(TO).unwrap().to_owned();
        w.macro_economy.fund_scenario_treasury(&domestic, &mut w.ledger, &treasury, 0, 10_000).unwrap();
        let cash = w.ledger.cash_conservation();
        // The dispatch accepts a quantity already allocated from the owner's
        // inventory. Here the shipment itself is the opening stock under test.
        let from = paid_atlantic_origin(&mut w, &owner);
        let before = w.ledger.default_account(&owner).unwrap().available;
        let shipped = w.dispatch_depot_freight(&owner, FRONT, from, TO, GOOD, 1000).unwrap();
        assert_eq!(shipped, 1000);
        let id = w.military_depot_freight().next().unwrap().id;
        let fare = w.transport.plan(id).unwrap().fare_centimes();
        assert_eq!(w.ledger.default_account(&owner).unwrap().available, before - fare);
        assert_eq!(w.ledger.payment(&format!("transport:fare:{id}")).unwrap().amount, fare);
        let arrival = w.transport.plan(id).unwrap().arrival_minute();
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), shipped);
        w.apply_affiliation_decision(&owner, FRONT, crate::org_core::AffiliationAction::Release).unwrap();
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), 0);
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, shipped), 0);
        arrive_paid_depot(&mut w, id, arrival);
        w.settle_freight().unwrap();
        w.validate_military_freight().unwrap();
        assert_eq!(w.take_army_allocation(FRONT, GOOD, shipped), 0);
        assert_eq!(w.military_depot_freight().next().unwrap().owner, owner);
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, 400), 400);
        w.settle_freight().unwrap();
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, shipped), 600);
        assert_eq!(w.take_army_allocation(HIDDEN, GOOD, shipped), 0);
        assert_eq!(w.military_depot_freight().count(), 0);
        assert_eq!(w.ledger.cash_conservation(), cash);
        w.validate_military_freight().unwrap();
    }

    #[test]
    fn tactical_cover_preserves_signed_army_freight_but_blocks_new_public_orders() {
        use crate::formal_bootstrap::{army::{ArmyComposition, ArmyDirective, ArmyPosture}, council::Directory};
        let mut w = opening();
        let owner = "organization:gov_united_states_1900";
        let unit = w.armies()[FRONT].organization.clone();
        let district = w.deployed_district(&w.armies()[FRONT]).unwrap();
        w.set_army_composition(owner, FRONT, ArmyComposition {
            infantry: 260, artillery: 40, ..Default::default()
        }).unwrap();
        let observer = w.government_cabinet("organization:gov_empire_of_japan").unwrap().leader.clone().unwrap();
        w.player = w.government_cabinet(owner).unwrap().leader.clone().unwrap();
        assert!(w.player_commands_army(FRONT));
        let conceal = ArmyDirective { posture: ArmyPosture::Guerrilla, ..Default::default() };
        w.issue_player_directive(FRONT, conceal).unwrap();
        assert!(w.dispatch_player_army_allocation(FRONT, FROM, TO, GOOD, 1000).is_err());
        assert!(w.dispatch_player_army_allocation(FRONT, LAND, TO, GOOD, 1000).is_err());
        w.issue_player_directive(FRONT, ArmyDirective::default()).unwrap();
        // A direct transfer has no fare from which a steamship can buy fuel.
        let source = w.stock_center(w.market_unit_at(FROM).unwrap(), FROM);
        let stock = w.macro_economy.local_good(&source, GOOD).unwrap().inventory;
        let ledger = w.ledger.snapshot();
        let schedule = serde_json::to_value(w.transport.state()).unwrap();
        let rejection = w.dispatch_player_army_allocation(FRONT, FROM, TO, GOOD, 1000).unwrap_err();
        let reason = rejection.to_string();
        assert!(reason.contains("装料") || reason.contains("燃料") || reason.contains("material: coal"),
            "expected an unfunded Atlantic shipment to fail at fuel booking, got {reason}");
        assert_eq!(w.macro_economy.local_good(&source, GOOD).unwrap().inventory, stock);
        assert!(w.macro_economy.shipments().is_empty() && w.freight.army_orders.is_empty());
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), 0);
        assert!(w.player_commands_army(FRONT));
        assert!(ledger == w.ledger.snapshot());
        assert_eq!(schedule, serde_json::to_value(w.transport.state()).unwrap());
        w.dispatch_player_army_allocation(FRONT, LAND, TO, GOOD, 1000).unwrap();
        let carriage = w.macro_economy.shipments().last().unwrap().carriage.as_ref().unwrap();
        assert_eq!(carriage.fare_centimes, 0);
        assert!(w.transport.plan(carriage.reservation).unwrap().route().legs.iter()
            .all(|leg| leg.mode != crate::transport::TransportMode::Shipping));
        let arrival = carriage.arrival_minute;
        w.issue_player_directive(FRONT, conceal).unwrap();
        assert_eq!(w.military_organization(&unit).unwrap().charter().openness.get(), 100);
        assert!(!w.can_garrison(owner, district, FRONT));
        assert_eq!(w.underground_recipient(district, HIDDEN), Some(FRONT));
        w.player = observer;
        assert!(!w.player_commands_army(FRONT));
        assert_eq!(w.council_access(&unit), 0);
        assert_eq!(w.council_name(&unit), "未公开组织");
        assert!(!w.find_organizations(Directory::Military, FRONT).contains(&unit));
        w.settle_freight().unwrap();
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), 1000);
        w.clock.advance_minutes(arrival - w.clock.snapshot().total_minutes).unwrap();
        w.transport.advance(arrival);
        w.settle_freight().unwrap();
        w.settle_freight().unwrap();
        w.validate_military_freight().unwrap();
        assert_eq!(w.in_transit_army_milli(FRONT, GOOD), 0);
        assert_eq!(w.take_army_allocation(FRONT, GOOD, 1001), 1000);
        assert_eq!(w.take_army_allocation(FRONT, GOOD, 1), 0);
    }

    #[test]
    fn p75_direct_allocation_transfers_once_with_real_goods_without_cash() {
        let mut w = opening();
        let from = LAND;
        // A pure infantry formation cannot order steel simply because
        // its spending target is 100%. Forty artillery crew need 1,200
        // for equipment and up to 20 for a wartime day's maintenance.
        assert!(w.dispatch_army_allocation(FRONT,from,TO,GOOD,1000).is_err());
        w.set_army_composition("organization:gov_united_states_1900", FRONT,
            crate::formal_bootstrap::army::ArmyComposition {
                infantry:260, artillery:40, ..Default::default()
            }).unwrap();
        assert!(w.dispatch_army_allocation(FRONT,from,TO,GOOD,1221).is_err());
        let source = w.stock_center(w.market_unit_at(from).unwrap(),from);
        let target = w.stock_center(w.market_unit_at(TO).unwrap(),TO);
        let stock = |w:&InitialWorld, key: &str| w.macro_economy.local_good(key,GOOD).unwrap().inventory;
        let balance = w.ledger.cash_conservation();
        assert_eq!(balance.0, balance.1);
        let initial = stock(&w,&target);
        assert!(w.dispatch_army_allocation(FRONT,from,TO,"sugar",1000).is_err());
        assert!(w.dispatch_army_allocation(FRONT,TO,from,GOOD,1000).is_err());
        for (n, open, winner) in [(1,5,HIDDEN), (2,100,FRONT)] {
            openness(&mut w,open);
            w.dispatch_army_allocation(FRONT,from,TO,GOOD,1000).unwrap();
            assert_eq!(stock(&w,&source), 100.-f64::from(n));
            assert_eq!(w.in_transit_army_milli(FRONT,GOOD),1000);
            w.validate_military_freight().unwrap();
            let c = w.macro_economy.shipments().last().unwrap().carriage.as_ref().unwrap();
            let (id, arrival) = (c.reservation,c.arrival_minute);
            assert_eq!(w.take_army_allocation(winner,GOOD,1000),0);
            w.clock.advance_minutes(arrival - w.clock.snapshot().total_minutes).unwrap();
            w.transport.advance(arrival);
            w.settle_freight().unwrap();
            w.settle_freight().unwrap();
            w.macro_economy.settle_transport(&mut w.transport,&mut w.ledger,arrival).unwrap();
            assert!(w.transport.plan(id).is_none());
            assert_eq!(w.in_transit_army_milli(FRONT,GOOD),0);
            assert_eq!(stock(&w,&target),initial);
            assert_eq!(w.ledger.cash_conservation(),balance);
            w.freight = serde_json::from_slice(&serde_json::to_vec(&w.freight).unwrap()).unwrap();
            w.validate_military_freight().unwrap();
            assert_eq!(w.take_army_allocation(winner,GOOD,400),400);
            assert_eq!(w.take_army_allocation(winner,GOOD,1000),600);
            assert_eq!(w.take_army_allocation(winner,GOOD,1000),0);
            if winner == HIDDEN {
                assert_eq!(w.missed_army_milli(FRONT,GOOD),1000);
                assert_eq!(w.take_army_allocation(FRONT,GOOD,1000),0);
            }
        }
        // A direct transfer without a military recipient is never diverted.
        openness(&mut w,5);
        w.dispatch_allocation(from,TO,GOOD,1000).unwrap();
        let arrival=w.macro_economy.shipments().last().unwrap().carriage.as_ref().unwrap().arrival_minute;
        w.clock.advance_minutes(arrival - w.clock.snapshot().total_minutes).unwrap();
        w.transport.advance(arrival);
        w.settle_freight().unwrap();
        w.macro_economy.settle_transport(&mut w.transport,&mut w.ledger,arrival).unwrap();
        assert_eq!(stock(&w,&target),initial+1.);
        assert_eq!(w.take_army_allocation(HIDDEN,GOOD,1000),0);
        assert_eq!(w.ledger.cash_conservation(),balance);
    }
}

#[cfg(test)]
impl InitialWorld {
    // Count the original paid load once, even after partial delivery or forwarding.
    pub(super) fn commercial_dispatches(&self) -> impl Iterator<Item = (&FreightLot, i64, bool)> {
        self.freight.lots.values().filter_map(|lot| {
            let equipment = lot.equipment.as_ref().is_some_and(|e| e.source_stock != e.destination_stock);
            (lot.arbitrage.is_some() || equipment).then(|| (lot, lot.purchase_quantity(), equipment))
        })
    }

    pub(super) fn arbitrage_lots(&self) -> impl Iterator<Item = &FreightLot> {
        self.freight.lots.values().filter(|lot| lot.arbitrage.is_some())
    }
}
