use super::InitialWorld;

#[path = "formal_economy_read/corridors.rs"]
mod corridors;
pub use corridors::{CorridorLoad, CorridorLoads};
pub(crate) use corridors::CorridorCache;
use crate::{
    formal_clock::MINUTES_PER_HOUR,
    formal_ledger::LedgerPayment,
    formal_macro::Shipment,
    transport::operations::{ActiveVehicle, ReservedLeg, Traffic},
};
use crate::formal_macro::StopReason;
use crate::formal_save::invalid;
#[cfg(test)]
use crate::formal_save::{field, integer, map, tagged};
use serde::Serialize;
use std::{collections::{BTreeMap, BTreeSet}, io};

impl InitialWorld {
    /// Last settled day by original plant, including stopped sites. This is a
    /// read-only maintenance view. Do not use current recruitment or quote
    /// calculations to reconstruct a historical shift.
    pub fn inspect_industry_close(&self) -> io::Result<serde_json::Value> {
        use serde_json::json;
        let snapshot = self.market_debug_snapshot(None)?;
        let minute = snapshot.last_settlement_hour * MINUTES_PER_HOUR;
        let day = minute / crate::formal_clock::MINUTES_PER_DAY;
        let mut plants = Vec::new();
        for (plant, cumulative) in self.industrial_plants() {
            let firm = plant.firm();
            let site = plant.site();
            let stop = self.stopped_plant_attributions().get(&firm);
            let batches = self.enterprises.industry_daily_batches.get(&firm);
            let center = stop.and_then(|s| s.assessment.as_ref()).map(|a| a.center.clone())
                .or_else(|| self.credit_center(plant).ok());
            let payroll = center.as_ref().and_then(|id| self.macro_economy.local.get(id))
                .map(|m| m.factory_payroll_at(minute, &site));
            plants.push(json!({
                "firm": firm, "site": site, "organization": plant.organization(),
                "operator_and_payer": self.industrial_shift_principal(plant),
                "name": plant.name, "site_name": plant.site_name, "polity": plant.polity,
                "district": plant.district, "labor_pool": plant.labor_pool, "center": center,
                "recipe": plant.recipe, "outputs_milli_per_batch": plant.outputs,
                "method": self.enterprises.lines.get(&firm).map(|l| l.state.current_id()),
                "daily_capacity": plant.daily_capacity, "workers_per_batch": plant.workers_per_batch,
                "completed": batches.copied().or_else(|| stop.map(|_| 0)), "cumulative": cumulative,
                "stopped": stop, "last_staffed": self.enterprises.industry_staffed_positions.get(&firm),
                "posts": self.settled_industry_posts(&firm, day), "payroll": payroll,
            }));
        }
        Ok(json!({
            "day": day, "minute": minute, "cash": snapshot.cash, "credit": snapshot.credit,
            "credit_net": snapshot.calculated_credit_net,
            "credit_difference": snapshot.credit_reconciliation_difference,
            "industry": snapshot.industry, "plants": plants,
        }))
    }
}
use crate::administrative::{AdminId, DistrictMarketQuote};
pub use super::administration::MarketPopulation;

/// Formal-denomination centimes, including reserved balances. Household
/// mirrors are not additional cash. Producer float and wholesale reserves
/// remain outside the ledger.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MarketCashPools {
    pub residents: i128,
    pub private_business: i128,
    /// Net of the issuing banks' derived-deposit liabilities.
    pub banks_and_credit: i128,
    pub treasury_and_public_business: i128,
    /// Ledger counterpart of redeemed producer receipts (opening_source).
    pub producer_clearing: i128,
    pub trade_and_carriers: i128,
}

impl MarketCashPools {
    pub fn total(&self) -> i128 {
        self.residents + self.private_business + self.banks_and_credit
            + self.treasury_and_public_business + self.producer_clearing + self.trade_and_carriers
    }

    fn change_since(self, old: Self) -> Self {
        Self {
            residents: self.residents - old.residents,
            private_business: self.private_business - old.private_business,
            banks_and_credit: self.banks_and_credit - old.banks_and_credit,
            treasury_and_public_business: self.treasury_and_public_business - old.treasury_and_public_business,
            producer_clearing: self.producer_clearing - old.producer_clearing,
            trade_and_carriers: self.trade_and_carriers - old.trade_and_carriers,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct MarketDebugCash {
    pub minute: i64,
    pub pools: MarketCashPools,
    pub derived_deposits: i128,
    pub ledger_cash: i128,
    pub authorized_budget: i128,
    pub conservation_difference: i128,
}

/// Cumulative commercial credit in centimes. The independent net balance is
/// already in MarketCashPools::banks_and_credit.
#[derive(Debug, Default, Serialize)]
pub struct MarketDebugCredit {
    pub banks: usize,
    pub capital_paid: i128,
    pub principal_issued: i128,
    pub principal_repaid: i128,
    pub interest_received: i128,
}

impl MarketDebugCredit {
    /// Subtotal for the legacy four-line loan summary, not the cash position of
    /// an institution with specie, deposit, remittance or other business.
    pub fn calculated_balance(&self) -> i128 {
        (self.principal_repaid - self.principal_issued) + self.capital_paid + self.interest_received
    }
}

/// Complete independent reconciliation. The loan summary remains available to
/// existing clients without misclassifying other transactions as earned interest.
#[derive(Debug, Default, Serialize)]
pub struct BankCreditReconciliation {
    #[serde(flatten)]
    pub loans: MarketDebugCredit,
    pub specie_counter_net: i128,
    pub customer_deposits_net: i128,
    pub equity_returned: i128,
    pub remittance_fees: i128,
    pub corridor_principal_outstanding: i128,
    pub other_settlements_net: i128,
    pub derived_deposit_liability: i128,
    /// Already inside gross reserves, not additional cash.
    pub reserved_cash: i128,
    /// Memo items within the principal and interest totals above.
    pub retrofit_principal_net: i128,
    pub discounted_bill_principal_net: i128,
    pub discounted_bill_interest: i128,
    pub corridor_interest: i128,
}

impl std::ops::Deref for BankCreditReconciliation {
    type Target = MarketDebugCredit;
    fn deref(&self) -> &Self::Target { &self.loans }
}

impl BankCreditReconciliation {
    pub fn calculated_balance(&self) -> i128 {
        self.loans.calculated_balance() + self.specie_counter_net + self.customer_deposits_net - self.equity_returned
            + self.remittance_fees - self.corridor_principal_outstanding + self.other_settlements_net
            - self.derived_deposit_liability
    }
}

/// Quantities use the catalogue unit for this commodity, never mixed across goods.
#[derive(Debug, Serialize)]
pub struct MarketDebugQuote {
    pub price_centimes: f64,
    pub base_price_centimes: i64,
    /// Relative to the catalogue base, not the previous observation.
    pub change_bp: i64,
    pub inventory: f64,
    /// No finite coverage estimate when there are no funded orders.
    pub stock_days: Option<f64>,
    pub funded_demand: f64,
    pub unfilled_funded: f64,
    pub traded: f64,
    pub produced: f64,
}

#[derive(Debug, Serialize)]
pub struct MarketDebugIndustry {
    pub operating: usize,
    pub stopped: usize,
    pub by_reason: Vec<(StopReason, usize)>,
}

#[derive(Debug, Serialize)]
pub struct MarketDebugSnapshot {
    pub day: i64,
    pub last_settlement_hour: i64,
    pub cash: MarketDebugCash,
    pub credit: BankCreditReconciliation,
    pub calculated_credit_net: i128,
    /// Signed centimes: receipt-derived net cash minus independent account net cash.
    pub credit_reconciliation_difference: i128,
    pub baseline_minute: Option<i64>,
    pub net_change: Option<MarketCashPools>,
    /// Commodity ID -> quote. Global prices are weighted by residents served.
    pub global: BTreeMap<String, MarketDebugQuote>,
    /// Domestic market unit -> commodity ID -> quote.
    pub markets: BTreeMap<String, BTreeMap<String, MarketDebugQuote>>,
    pub industry: MarketDebugIndustry,
}

#[derive(Default)]
struct MarketVolume {
    inventory: f64,
    produced: f64,
    traded: f64,
    open: f64,
}

impl MarketVolume {
    fn quote(&self, price: f64, base: i64) -> MarketDebugQuote {
        let demand = self.traded + self.open;
        MarketDebugQuote {
            price_centimes: price,
            base_price_centimes: base,
            change_bp: ((price - base as f64) * 10_000. / base as f64).round() as i64,
            inventory: self.inventory,
            stock_days: (demand > 0.).then(|| self.inventory / demand),
            funded_demand: demand,
            unfilled_funded: self.open,
            traded: self.traded,
            produced: self.produced,
        }
    }
}

impl InitialWorld {
    pub(super) fn check_opening_institution_cash(&self) -> io::Result<()> {
        let cash = self.market_debug_cash()?;
        if cash.conservation_difference != 0 || self.market_debug_credit()?.calculated_balance() != cash.pools.banks_and_credit {
            return Err(invalid("opening institution balances disagree with funded receipts"));
        }
        Ok(())
    }

    /// Reconcile account roles without serializing every payment and batch.
    fn market_debug_cash(&self) -> io::Result<MarketDebugCash> {
        // A subsidy or a factory's location alone does not establish state ownership.
        let public_accounts: BTreeSet<_> = self.organizations()
            .filter(|org| org.account.is_some() && self.public_business(org))
            .filter_map(|org| org.account.as_deref()).collect();
        let mut pools = MarketCashPools::default();
        let mut derived_deposits = 0;
        for (id, role, balance) in self.ledger.cash_accounts() {
            let cash = i128::from(balance);
            match role {
                "personal_cash" | "r1_cohort" => pools.residents += cash,
                "commercial_bank" => {
                    let liability = i128::from(self.ledger.derived_deposits(id));
                    derived_deposits += liability;
                    pools.banks_and_credit += cash - liability;
                }
                "opening_source" => pools.producer_clearing += cash,
                "public_treasury" => pools.treasury_and_public_business += cash,
                // Civic funds retain their former firm classification, even when
                // the same owner has a separate commercial bank account.
                "r1_firm" | "organization_fund" if public_accounts.contains(id) => pools.treasury_and_public_business += cash,
                "r1_firm" | "organization_fund" | "background_payer" => pools.private_business += cash,
                "market_receipts" | "transport_receipts" | "r1_carrier" | "marine_mutual" => pools.trade_and_carriers += cash,
                _ => return Err(invalid(format!("unclassified market debug account {id} (role: {role})"))),
            }
        }
        let (ledger_cash, authorized_budget) = self.ledger.cash_conservation();
        if pools.total() != ledger_cash {
            return Err(invalid("market cash pools do not reconcile with the ledger"));
        }
        Ok(MarketDebugCash {
            minute: self.clock.snapshot().total_minutes,
            pools, derived_deposits, ledger_cash, authorized_budget,
            conservation_difference: ledger_cash - authorized_budget,
        })
    }

    fn market_debug_credit(&self) -> io::Result<BankCreditReconciliation> {
        let mut totals = BankCreditReconciliation::default();
        for bank in self.private_credit().banks() {
            self.add_bank_credit_receipts(bank, &mut totals)?;
        }
        Ok(totals)
    }

    /// F6 requests just the selected catchment. Use the same funded-order
    /// denominator as the domestic book, independently of the execution tape.
    pub fn market_debug_local_quotes(&self, center: &str) -> BTreeMap<String, MarketDebugQuote> {
        let economy = &self.macro_economy;
        let Some(node) = economy.local.get(center) else { return BTreeMap::new(); };
        node.goods.iter().filter_map(|(good, row)| {
            let base = economy.crisis_base_price(good)?;
            let (turnover, open) = economy.commissioned_orders(center, good);
            let volume = MarketVolume { inventory: row.inventory, produced: row.produced,
                traded: turnover - node.paid_order_rate(good), open };
            Some((good.clone(), volume.quote(row.unit_price(), base)))
        }).collect()
    }

    /// Caller supplies a previous reading from the same timeline. Without one
    /// net change is unknown.
    pub fn market_debug_snapshot(&self, baseline: Option<&MarketDebugCash>) -> io::Result<MarketDebugSnapshot> {
        self.ensure_no_incomplete_day()?;
        let cash = self.market_debug_cash()?;
        if baseline.is_some_and(|old| old.minute > cash.minute) {
            return Err(invalid("market debug baseline is in the future"));
        }
        let economy = &self.macro_economy;
        // A fare belongs to exactly one receiving market. Group it once in
        // booking order instead of rescanning all cargo for each catchment.
        let fares = economy.carriage_fares();
        let mut local = BTreeMap::new();
        for (center, node) in &economy.local {
            let (people, volumes) = local.entry(node.unit.as_str())
                .or_insert_with(|| (0., BTreeMap::<&str, MarketVolume>::new()));
            *people += node.residents_served;
            for good in node.goods.keys() {
                let (mut turnover, open) = economy.commodity_orders(center, good);
                if good == crate::formal_macro::CARRIAGE {
                    turnover += fares.get(center).copied().unwrap_or_default() / node.goods[good].unit_price();
                }
                let volume = volumes.entry(good).or_default();
                // Keep paid retail, materials, dispatches and carriage. The rolling
                // spot rate is a forecast, not another sale in this clearing.
                volume.traded += turnover - node.paid_order_rate(good);
                volume.open += open;
            }
        }

        let mut markets = BTreeMap::new();
        let mut totals = BTreeMap::new();
        for (unit, market) in economy.markets() {
            let (people, mut volumes) = local.remove(unit.as_str()).unwrap_or_default();
            let mut quotes = BTreeMap::new();
            for (good, row) in &market.commodities {
                let base = economy.crisis_base_price(good).ok_or_else(|| invalid("missing catalogue base price"))?;
                let price = row.unit_price();
                let mut volume = volumes.remove(good.as_str()).unwrap_or_default();
                // Domestic stocks and production already consolidate all catchments.
                volume.inventory = row.inventory;
                volume.produced = row.produced;
                quotes.insert(good.clone(), volume.quote(price, base));
                let (sum, weighted, weight, _) = totals.entry(good)
                    .or_insert_with(|| (MarketVolume::default(), 0., 0., base));
                sum.inventory += volume.inventory;
                sum.produced += volume.produced;
                sum.traded += volume.traded;
                sum.open += volume.open;
                *weighted += people * price;
                *weight += people;
            }
            markets.insert(unit.clone(), quotes);
        }
        let global = totals.into_iter().map(|(good, (volume, weighted, weight, base))| {
            let price = if weight > 0. { weighted / weight } else { base as f64 };
            (good.clone(), volume.quote(price, base))
        }).collect();

        let stops = self.stopped_plant_attributions();
        let mut by_reason = Vec::new();
        for stop in stops.values() {
            if let Some((_, count)) = by_reason.iter_mut().find(|(reason, _)| *reason == stop.reason) {
                *count += 1;
            } else {
                by_reason.push((stop.reason, 1));
            }
        }
        let credit = self.market_debug_credit()?;
        let calculated_credit_net = credit.calculated_balance();
        Ok(MarketDebugSnapshot {
            day: self.clock.current_day(),
            last_settlement_hour: economy.last_settlement_hour(),
            cash,
            credit,
            calculated_credit_net,
            credit_reconciliation_difference: calculated_credit_net - cash.pools.banks_and_credit,
            baseline_minute: baseline.map(|old| old.minute),
            net_change: baseline.map(|old| cash.pools.change_since(old.pools)),
            global, markets,
            industry: MarketDebugIndustry {
                operating: self.enterprises.industry_daily_batches.len(),
                stopped: stops.len(),
                by_reason,
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipmentStatus {
    Scheduled,
    InTransit,
    Returning,
    Held,
    Delivered,
    LegacyInTransit,
}

pub struct ReliefSettlement {
    pub premium: i64,
    pub assessed: i64,
    pub frozen: i64,
    pub released: i64,
    pub net_paid: i64,
    pub net_units: f64,
}

pub struct TradeShipment<'a> {
    pub shipment: &'a Shipment,
    pub status: ShipmentStatus,
    /// Last reached station. During movement this is the station behind the vehicle.
    pub at: Option<&'a str>,
    pub arrival_minute: Option<i64>,
    pub load_units: Option<u32>,
    pub goods_payment: Option<LedgerPayment<'a>>,
    /// The ledger entry for the latest carriage. An earlier carriage may have been refunded.
    pub freight_payment: Option<LedgerPayment<'a>>,
    pub refund: Option<LedgerPayment<'a>>,
}

pub struct EconomicTransportFlow<'a> {
    pub reservation_id: u64,
    pub from: &'a str,
    pub to: &'a str,
    pub load_units: u32,
    /// Capacity occupancy window for this leg; its end may extend during return.
    pub starts: i64,
    pub ends: i64,
    /// Actual reverse-direction progress when intercepted at sea. Capacity
    /// windows remain booked occupancy, not a vehicle-position clock.
    pub return_progress: Option<f64>,
    /// Final booked arrival, or the actual return-to-port event after interception.
    pub arrival_minute: i64,
}

pub struct SegmentReservation<'a> {
    pub reservation_id: u64,
    pub from: &'a str,
    pub to: &'a str,
    pub load_units: u32,
    pub starts: i64,
    pub ends: i64,
    pub moving: bool,
    pub freight: bool,
    /// Only populated when the current player can manage the booked lot.
    pub freight_lot: Option<u64>,
}

pub struct SegmentEconomy<'a> {
    pub from_market: Option<&'a str>,
    pub to_market: Option<&'a str>,
    pub reservations: Vec<SegmentReservation<'a>>,
    pub trade: Vec<TradeShipment<'a>>,
    /// Completed records carry the stored corridor identity.
    pub last_arrivals: Vec<TradeShipment<'a>>,
    pub interrupted_trade: Vec<TradeShipment<'a>>,
}

pub struct MarketOpportunity<'a> {
    pub place: &'a str,
    pub point: [f64; 2],
    pub unit: &'a str,
    pub ask: Option<i64>,
    pub bid: Option<i64>,
    pub stock: i64,
    pub production: f64,
    pub demand: f64,
    pub carrier: bool,
    pub pending_order: i64,
}

pub struct FirmMaterialOrder<'a> {
    pub reference: String,
    pub buyer: &'a str,
    pub seller: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub requested: i64,
    pub pending: i64,
    pub delivered: i64,
    pub order_day: i64,
    pub delivery_day: Option<i64>,
    pub goods_payment: Option<LedgerPayment<'a>>,
}

impl InitialWorld {
    /// Last daily clearing of the catchment serving this resident pool.
    /// Shared markets are reported once at their actual scope. No per-village
    /// shares are imputed. Missing bindings or an unsettled opening return None.
    pub fn regional_livelihood(&self, pool: &str) -> Option<crate::formal_population::RegionalLivelihood<'_>> {
        let book = self.administrative_market_book()?;
        let center = book.pool_markets.get(pool)?;
        let close = self.macro_economy.last_settlement_hour() * MINUTES_PER_HOUR;
        if close == 0 || self.pending_day_start.is_some() { return None; }
        let migration = self.population.settled_migration(close, |p| {
            book.pool_markets.get(p) == Some(center)
        });
        let (subsistence, cash) = self.macro_economy.household_flows(center)?;
        Some(crate::formal_population::RegionalLivelihood {
            market_id: center, settlement_minute: close, subsistence, cash, migration,
        })
    }

    pub fn administrative_price_index(&self, id: AdminId) -> Option<i64> {
        self.administrative_market_population(id)?;
        let book = self.administrative_market_book()?;
        self.district_price_index(book, &book.districts.get(&id)?.0)
    }

    /// Population of the district's market catchment, counting each resident once.
    pub fn administrative_market_population(&self, id: AdminId) -> Option<&MarketPopulation> {
        let book = self.administrative_market_book()?;
        let (market_id, _) = book.districts.get(&id)?;
        let node = &book.nodes[market_id];
        self.can_read_polity_record(&node.unit).then_some(&node.population)
    }

    pub fn administrative_market_quote(&self, id: AdminId, good: &str) -> Option<DistrictMarketQuote> {
        self.administrative_market_report(id, good).map(|(_, quote)| quote)
    }

    /// Reports preserve the publishing center and its delivery time. Never
    /// substitute this reference price for a local offer or available stock.
    pub fn administrative_market_report(&self, id: AdminId, good: &str) -> Option<(&str, DistrictMarketQuote)> {
        let book = self.administrative_market_book()?;
        let (market_id, _) = book.districts.get(&id)?;
        let node = &book.nodes[market_id];
        if !self.can_read_polity_record(&node.unit) { return None; }
        let observer = self.player_quote_center()?;
        let unit = self.macro_economy.commodity_info(good)?.2;
        let (source, quote) = self.district_quote_snapshot(book, &observer, market_id, good)?;
        Some((source, quote.district(unit)))
    }

    /// District details only. An aggregate has no trading floor. Its main
    /// center's local bulletin is a price reference, never a stock report.
    pub fn district_reference_price(&self, id: AdminId, good: &str) -> Option<(&str, i64, i64)> {
        let book = self.administrative_market_book()?;
        let (market, scope) = book.districts.get(&id)?;
        if market != &scope.domestic_market_id || !self.can_read_polity_record(&book.nodes[market].unit) {
            return None;
        }
        book.main_centers(market).find_map(|source| {
            let quote = self.market_quote_snapshot(source, source, good)?;
            Some((source, quote.unit_centimes, quote.observed_minute))
        })
    }

    pub fn market_opportunities<'a>(&'a self, good: &str) -> Vec<MarketOpportunity<'a>> {
        let economy = &self.macro_economy;
        if good == "grain" && economy.commodity_info(good).is_none() {
            let mut sites = std::collections::BTreeMap::new();
            for order in self.firm_material_orders(None).filter(|row| row.pending > 0) {
                if !self.can_read_place_record(order.to) { continue; }
                let (Some(unit), Some(point)) = (self.market_unit_at(order.to), self.place_coordinates(order.to)) else { continue; };
                if !economy.markets().contains_key(unit) { continue; }
                let site = sites.entry(order.to).or_insert_with(|| MarketOpportunity {
                    place: order.to, point, unit, ask: None, bid: None, stock: 0, production: 0., demand: 0.,
                    carrier: self.transport.has_cargo_service(order.to), pending_order: 0,
                });
                site.pending_order += order.pending;
            }
            return sites.into_values().collect();
        }
        if !economy.purchasable(good) { return Vec::new(); }
        let Some(observer) = self.player_quote_center() else { return Vec::new(); };
        let network = self.transport.network();
        economy.markets().keys().filter_map(|unit| {
            if !self.can_read_polity_record(unit) { return None; }
            let local = self.market_unit_for_person(&self.player) == Some(unit.as_str());
            let place = if local { self.player_current_place() } else { network.area_node(unit) }?;
            let point = self.place_coordinates(place)?;
            let center = self.stock_center(unit, place);
            let row = self.market_quote_snapshot(&observer, &center, good)?;
            let stock = row.stock_milli();
            let ask = (!row.out_of_stock()).then_some(row.unit_centimes);
            let carrier = self.transport.has_cargo_service(place);
            let bid = row.bid_funded.then_some(row.unit_centimes);
            if (!local && !carrier) || (ask.is_none() && bid.is_none()) { return None; }
            Some(MarketOpportunity { place, point, unit, ask, bid, stock,
                production: row.production, demand: row.demand, carrier, pending_order: 0 })
        }).collect()
    }
    pub fn transport_vehicle(&self, reservation: u64) -> Option<ActiveVehicle<'_>> {
        self.transport.visible_vehicle(reservation)
    }

    pub fn moving_transport_segments(&self) -> impl Iterator<Item = &str> {
        self.transport.moving_segments()
    }

    pub fn freight_movement_revision(&self) -> u64 {
        self.transport.freight_movement_revision()
    }

    pub fn freight_naval_route_blocked(&self, reservation: u64, segment: &str) -> bool {
        self.transport.naval_route_blocked(reservation, segment)
    }

    pub fn commodity_carriages(&self, good: &str) -> BTreeSet<u64> {
        use super::freight::FreightState;
        let shipments = self.macro_economy.shipments().iter()
            .filter(|shipment| shipment.commodity == good && (self.can_read_polity_record(&shipment.origin)
                || self.can_read_polity_record(&shipment.destination)))
            .filter_map(|shipment| shipment.carriage.as_ref().map(|leg| leg.reservation));
        let lots = self.freight_lots().filter(|lot| lot.good == good)
            .filter_map(|lot| match &lot.state {
                FreightState::InTransit { reservation_id, .. } => Some(*reservation_id),
                _ => None,
            });
        shipments.chain(lots).collect()
    }

    pub fn economic_transport_on(&self, segment: &str) -> impl Iterator<Item = EconomicTransportFlow<'_>> {
        self.transport.reserved_legs(segment)
            .filter(|row| row.moving && carries_freight(row.traffic))
            .map(|row| {
                let returning = self.transport.return_arrival_minute(row.id);
                let vehicle = returning.and_then(|_| self.transport.active_vehicle(row.id));
                EconomicTransportFlow {
                    reservation_id: row.id,
                    from: vehicle.as_ref().map_or(row.leg.from.as_str(), |vehicle| vehicle.from),
                    to: vehicle.as_ref().map_or(row.leg.to.as_str(), |vehicle| vehicle.to),
                    load_units: row.load_units,
                    starts: row.starts,
                    ends: row.ends,
                    return_progress: vehicle.map(|vehicle| f64::from(vehicle.progress)),
                    arrival_minute: returning.unwrap_or_else(||
                        self.transport.plan(row.id).expect("reserved leg has a plan").arrival_minute()),
                }
            })
    }

    pub fn transport_economy(&self, segment: &str) -> Option<SegmentEconomy<'_>> {
        let segment = self.transport.network().segment(segment)?;
        let mut trade_reservations = BTreeSet::new();
        let reservations = self.transport.reserved_legs(&segment.id).map(|row| {
            if row.traffic == Traffic::Trade {
                trade_reservations.insert(row.id);
            }
            self.segment_reservation(row)
        }).collect();

        let mut trade = Vec::new();
        let mut interrupted_trade = Vec::new();
        for shipment in self.macro_economy.shipments() {
            if let Some(carriage) = &shipment.carriage {
                if trade_reservations.contains(&carriage.reservation) {
                    trade.push(self.trade_shipment(shipment, false));
                } else if carriage.held && self.transport.held_leg(carriage.reservation)
                    .is_some_and(|leg| leg.segment_id == segment.id) {
                    interrupted_trade.push(self.trade_shipment(shipment, false));
                }
            } else if shipment.route_id == segment.id {
                trade.push(self.trade_shipment(shipment, false));
            }
        }
        let last_arrivals = self.macro_economy.last_arrivals().iter()
            .filter(|shipment| shipment.route_id == segment.id)
            .map(|shipment| self.trade_shipment(shipment, true))
            .collect();
        Some(SegmentEconomy {
            from_market: self.market_unit_at(&segment.from),
            to_market: self.market_unit_at(&segment.to),
            reservations,
            trade,
            last_arrivals,
            interrupted_trade,
        })
    }

    pub fn trade_shipments(&self) -> impl Iterator<Item = TradeShipment<'_>> {
        self.scoped_trade_shipments(None)
    }

    pub fn trade_market_shipments<'a>(&'a self, unit: &'a str) -> impl Iterator<Item = TradeShipment<'a>> + 'a {
        self.scoped_trade_shipments(Some(unit))
    }

    fn scoped_trade_shipments<'a>(&'a self, unit: Option<&'a str>) -> impl Iterator<Item = TradeShipment<'a>> + 'a {
        let economy = &self.macro_economy;
        economy.last_arrivals().iter().map(|shipment| (shipment, true))
            .chain(economy.shipments().iter().map(|shipment| (shipment, false)))
            .filter(move |(shipment, _)| unit.is_none_or(|unit| shipment.origin == unit || shipment.destination == unit))
            .map(move |(shipment, arrived)| self.trade_shipment(shipment, arrived))
    }

    fn segment_reservation<'a>(&'a self, row: ReservedLeg<'a>) -> SegmentReservation<'a> {
        SegmentReservation {
            reservation_id: row.id,
            from: &row.leg.from,
            to: &row.leg.to,
            load_units: row.load_units,
            starts: row.starts,
            ends: row.ends,
            moving: row.moving,
            freight: carries_freight(row.traffic),
            freight_lot: self.freight_for_reservation(row.id).map(|lot| lot.id),
        }
    }

    pub fn relief_settlement(&self, shipment: &Shipment) -> Option<ReliefSettlement> {
        let crate::formal_macro::SettlementMode::Relief(t) = shipment.settlement() else { return None };
        if !self.can_read_polity_record(&shipment.destination) { return None; }
        let c = shipment.carriage.as_ref()?;
        let assessed = crate::formal_ledger::Ledger::import_quote_total(&t.duties).ok()?;
        let frozen = self.ledger.held_import_duty(&shipment.id, &t.payer).ok()?;
        let released = if c.returning { assessed } else if self.ledger.has_settled_import_duty(&shipment.id) {
            t.duties.iter().find(|(g, _)| g == &t.owner).map_or(0, |p| p.1)
        } else { 0 };
        let net_paid = t.committed(shipment, &self.ledger)? - frozen - if c.returning { 0 } else { released };
        Some(ReliefSettlement { premium: c.marine_premium_centimes.unwrap_or(0), assessed, frozen,
            released, net_paid, net_units: shipment.received_units() })
    }

    fn trade_shipment<'a>(&'a self, shipment: &'a Shipment, arrived: bool) -> TradeShipment<'a> {
        let mut read = TradeShipment {
            shipment,
            status: if arrived { ShipmentStatus::Delivered } else { ShipmentStatus::LegacyInTransit },
            at: None,
            arrival_minute: shipment.arrival_hour.checked_mul(MINUTES_PER_HOUR),
            load_units: None,
            goods_payment: None,
            freight_payment: None,
            refund: None,
        };
        if let Some(carriage) = &shipment.carriage {
            let id = carriage.reservation;
            let return_arrival = self.transport.return_arrival_minute(id);
            read.at = self.transport.location(id);
            read.status = if arrived {
                ShipmentStatus::Delivered
            } else if return_arrival.is_some() || carriage.returning && !carriage.held {
                ShipmentStatus::Returning
            } else if carriage.held {
                ShipmentStatus::Held
            } else if self.transport.moving(id) {
                ShipmentStatus::InTransit
            } else {
                ShipmentStatus::Scheduled
            };
            read.arrival_minute = return_arrival.or_else(||
                (read.status != ShipmentStatus::Held).then_some(carriage.arrival_minute));
            read.load_units = carriage.mass_slots.or_else(|| self.transport.plan(id).map(|plan| plan.load_units()));
            let goods = match shipment.settlement() {
                crate::formal_macro::SettlementMode::Relief(t) => t.receipt(shipment, carriage),
                _ => format!("goods:{}", shipment.id),
            };
            read.goods_payment = self.ledger.payment(&goods);
            read.freight_payment = self.ledger.payment(&format!("carriage:{id}"));
            read.refund = self.ledger.payment(&format!("held-refund:{id}"));
        }
        read
    }
}

fn carries_freight(traffic: Traffic) -> bool {
    matches!(traffic, Traffic::Trade | Traffic::PlayerFreight | Traffic::PriorityFreight)
}

#[cfg(test)]
#[test]
fn market_debug_snapshot_30_days() {
    use super::WorldBootstrap;
    use crate::formal_clock::MINUTES_PER_DAY;
    use crate::formal_ledger::MonetaryVoucherKind;

    const SOURCE_OWNER: &str = "scenario:livelihood_r1";

    // Total the pre-read account rows by role, independently of the monitor's buckets.
    fn reconcile(world: &InitialWorld, ledger: &serde_json::Value, cash: &MarketDebugCash) -> io::Result<()> {
        let accounts = field(map(ledger)?, "accounts")?;
        let mut roles = BTreeMap::<&str, i128>::new();
        let mut public_firms = 0;
        let mut deposits = 0;
        for account in tagged(accounts, "array")? {
            let row = map(account)?;
            if field(row, "denomination")? != crate::formal_ledger::CURRENCY { continue; }
            let role = field(row, "role")?.as_str().unwrap();
            let id = field(row, "account_id")?.as_str().unwrap();
            let balance = i128::from(integer(field(row, "balance")?)?);
            *roles.entry(role).or_default() += balance;
            deposits += i128::from(world.ledger.derived_deposits(id));
            if matches!(role, "r1_firm" | "organization_fund") && world.organizations().any(|org| {
                org.account.as_deref() == Some(id) && world.public_business(org)
            }) {
                public_firms += balance;
            }
        }
        let sum = |role: &str| roles.get(role).copied().unwrap_or_default();
        assert_eq!(cash.derived_deposits, deposits);
        assert_eq!(cash.pools, MarketCashPools {
            residents: sum("personal_cash") + sum("r1_cohort"),
            private_business: sum("r1_firm") + sum("organization_fund") + sum("background_payer") - public_firms,
            banks_and_credit: sum("commercial_bank") - deposits,
            treasury_and_public_business: sum("public_treasury") + public_firms,
            producer_clearing: roles["opening_source"],
            trade_and_carriers: sum("market_receipts") + sum("transport_receipts") + sum("r1_carrier") + sum("marine_mutual"),
        });
        // In a fresh opening the source starts at zero. A conversion posts
        // both an issuance voucher and an outgoing transfer for the same sum.
        let source = world.ledger.default_account(SOURCE_OWNER).unwrap();
        let vouchers: i128 = world.ledger.monetary_vouchers().iter()
            .filter(|v| v.account == source.account_id)
            .map(|v| match v.kind {
                MonetaryVoucherKind::CurrencyIssuance => i128::from(v.amount),
                MonetaryVoucherKind::CurrencyRetirement => -i128::from(v.amount),
                MonetaryVoucherKind::BankDepositCreation => panic!("deposit credited to clearing account"),
            }).sum();
        let mut receipts = BTreeMap::new();
        for row in world.ledger.personal_receipts(SOURCE_OWNER) {
            let signed = if row.incoming { row.amount } else { -row.amount };
            *receipts.entry(row.kind).or_insert(0i128) += i128::from(signed);
        }
        assert_eq!(cash.pools.producer_clearing, vouchers + receipts.values().sum::<i128>());
        let pending: i128 = world.macro_economy.local.values().map(|n| i128::from(n.receipts_due)).sum();
        println!("minute={} treasury={} public_firms={public_firms} banks={} clearing_vouchers={vouchers} clearing_transfers={receipts:?} pending={pending}",
            cash.minute, sum("public_treasury"), world.ledger.private_bank_owners().count());

        // Follow postings in reverse: orders after the last redemption can
        // share its timestamp. Keep them separate from earlier market inflows.
        let mut before_cutoff = false;
        let mut market_inflows = BTreeMap::new();
        let mut redeemed = BTreeMap::new();
        let mut producer_outflow = 0i128;
        let mut opening_cash = 0i128;
        let mut daily_households = BTreeMap::<i64, (i128, i128)>::new();
        let mut household_payout = 0i128;
        let mut private_funding = 0i128;
        let mut retail_funding = 0i128;
        let mut dividends = 0i128;
        let mut premiums = 0i128;
        let mut daily_premiums = 0i128;
        let mut wage_payers = BTreeSet::new();
        let mut daily_wage_payers = BTreeSet::new();
        let mut dividend_markets = BTreeSet::new();
        let mut wage_markets = BTreeSet::new();
        let mut retail_remitted = 0i128;
        let mut restocking = 0i128;
        for tx in tagged(field(map(ledger)?, "transactions")?, "array")?.iter().rev() {
            let row = map(tx)?;
            if field(row, "denomination")? != crate::formal_ledger::CURRENCY { continue; }
            let to = field(row, "to_account_id")?.as_str().unwrap();
            let kind = field(row, "kind")?.as_str().unwrap();
            let from = field(row, "from_account_id")?.as_str().unwrap();
            let id = field(row, "transaction_id")?.as_str().unwrap();
            let amount = i128::from(integer(field(row, "amount")?)?);
            let minute = integer(field(row, "effective_minute")?)?;
            let day = minute / MINUTES_PER_DAY;
            // Neither the producer payout nor merchant restocking is a new redemption.
            if kind == "producer_receipts" && from == source.account_id {
                producer_outflow += amount;
                if id.starts_with("arbitrage-funding:") {
                    restocking += amount;
                } else if to.starts_with("account:cohort:producers:") {
                    household_payout += amount;
                    daily_households.entry(day).or_default().1 += amount;
                } else {
                    assert!(id.ends_with(":industry") && to.starts_with("account:market_receipts:"));
                    private_funding += amount;
                }
            } else if to.starts_with("account:cohort:producers:") {
                let (center, _) = to["account:cohort:producers:".len()..].rsplit_once(':').unwrap();
                match kind {
                    "opening_cash" => {
                        assert_eq!(minute, 0);
                        assert_eq!(from, source.account_id);
                        opening_cash += amount;
                    }
                    "cohort_migration" => assert!(from.starts_with("account:cohort:producers:")),
                    "dividend" => {
                        assert!(to.ends_with(":3"));
                        dividends += amount;
                        dividend_markets.insert(&world.macro_economy.local[center].unit);
                    }
                    "wage" => {
                        assert!(to.ends_with(":0"));
                        premiums += amount;
                        wage_payers.insert(from);
                        if minute == cash.minute {
                            daily_premiums += amount;
                            daily_wage_payers.insert(from);
                        }
                        wage_markets.insert(&world.macro_economy.local[center].unit);
                    }
                    _ => panic!("unexpected cohort receipt {id}"),
                }
            } else if from.starts_with("account:cohort:producers:") {
                assert_eq!(kind, "purchase");
                assert!(to.starts_with("account:market_receipts:"));
                retail_funding += amount;
                daily_households.entry(day).or_default().0 += amount;
            }
            if to == source.account_id && kind == "producer_receipts" {
                if id.starts_with("producer-receipts:retail:") { retail_remitted += amount; }
                before_cutoff = true;
                *redeemed.entry(day).or_insert(0i128) += amount;
            } else if let Some(market) = to.strip_prefix("account:market_receipts:") {
                let order = id.strip_prefix("reserve_conversion:").and_then(|s| s.strip_prefix(market))
                    .and_then(|s| s.strip_prefix(':')).unwrap_or(id);
                let path = order.split(':').next().unwrap();
                let period = if before_cutoff { "through_clearing" } else { "after_clearing" };
                *market_inflows.entry((period, kind, path)).or_insert(0i128) += amount;
            }
        }
        let producer_inflow = redeemed.values().sum::<i128>();
        assert_eq!(producer_inflow - producer_outflow, receipts.get("producer_receipts").copied().unwrap_or(0));
        assert_eq!(producer_outflow, restocking + household_payout + private_funding);
        assert_eq!(retail_remitted, retail_funding);
        let issued: i128 = world.ledger.monetary_vouchers().iter()
            .filter(|v| v.id.starts_with("issuance:opening:households:"))
            .map(|v| {
                assert_eq!((v.minute, v.kind), (0, MonetaryVoucherKind::CurrencyIssuance));
                assert_eq!(v.account, source.account_id);
                i128::from(v.amount)
            }).sum();
        assert_eq!(opening_cash, issued);
        assert_eq!(sum("r1_cohort"), opening_cash + household_payout + dividends + premiums - retail_funding);
        for day in 1..=cash.minute / MINUTES_PER_DAY {
            let (spent, paid) = daily_households[&day];
            assert!(spent > 0 && paid > 0, "day {day}: purchases={spent} producer_income={paid}");
        }
        println!("opening_cash={opening_cash} daily_purchases_and_producer_income={daily_households:?}");
        println!("dividends={dividends} wage_premiums={premiums} household_purchases={retail_funding}");
        println!("wage_payers={} wage_polities={} daily_payers={} daily_premiums={daily_premiums}",
            wage_payers.len(), wage_markets.len(), daily_wage_payers.len());
        println!("dividend_markets={dividend_markets:?} wage_markets={wage_markets:?}");
        println!("producer_inflow={producer_inflow} producer_outflow={producer_outflow} restocking={restocking} household_payout={household_payout} private_funding={private_funding} retail_funding={retail_funding}");
        println!("daily_redemptions={redeemed:?} market_inflows={market_inflows:?}");
        Ok(())
    }

    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    let mut baseline = world.market_debug_cash().unwrap();
    assert_eq!(baseline.pools.total(), baseline.authorized_budget);
    for day in 1..=30 {
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let (actual, authorized) = world.ledger.cash_conservation();
        assert_eq!(actual, authorized, "day {day}");
        let clearing = i128::from(world.ledger.default_account(SOURCE_OWNER).unwrap().cash);
        let dispatch_hour = world.macro_economy.last_settlement_hour();
        let dispatched = || world.macro_economy.shipments().iter()
            .filter(|s| s.dispatch_hour == dispatch_hour);
        let centers = dispatched().filter(|s| s.carriage.as_ref().is_some_and(|c| c.centers.is_some())).count();
        if day != 1 && day != 30 {
            println!("day={day} center_shipments={centers} aggregate_shipments={}", dispatched().count() - centers);
            let cash = world.market_debug_cash().unwrap();
            assert_eq!(cash.pools.producer_clearing, clearing, "day {day}");
            assert_eq!(cash.pools.total(), actual, "day {day}");
            assert_eq!(cash.conservation_difference, 0, "day {day}");
            continue;
        }
        let before = world.snapshot();
        let sample = world.market_debug_snapshot(Some(&baseline)).unwrap();
        let encoded = serde_json::to_vec(&sample).unwrap();
        reconcile(&world, &before["ledger"], &sample.cash).unwrap();
        // Compare every byte without retaining two full world object trees.
        let saved = serde_json::to_vec(&before).unwrap();
        drop(before);
        assert!(saved == serde_json::to_vec(&world.snapshot()).unwrap(), "monitor changed the world on day {day}");
        drop(saved);
        assert_eq!(sample.day, day);
        assert_eq!(sample.last_settlement_hour, day * 24);
        assert_eq!(sample.cash.ledger_cash, actual);
        assert_eq!(sample.cash.authorized_budget, authorized);
        assert_eq!(sample.cash.conservation_difference, 0);
        assert_eq!(sample.cash.pools.total(), actual);
        let delta = sample.net_change.unwrap();
        assert_eq!(delta.producer_clearing, clearing - baseline.pools.producer_clearing);
        assert_eq!(delta.treasury_and_public_business,
            sample.cash.pools.treasury_and_public_business - baseline.pools.treasury_and_public_business);
        assert_eq!(delta.total(), actual - baseline.ledger_cash);
        assert_eq!(sample.baseline_minute, Some(baseline.minute));

        let industry = &sample.industry;
        assert_eq!(industry.operating + industry.stopped, world.industrial_plants().count());
        assert_eq!(industry.stopped, industry.by_reason.iter().map(|(_, n)| n).sum::<usize>());
        for (reason, count) in &industry.by_reason {
            assert_eq!(*count, world.stopped_plant_attributions().values().filter(|s| s.reason == *reason).count());
        }
        if day == 30 {
            let vacancies: Vec<_> = world.stopped_plant_attributions().values()
                .filter(|s| s.reason == StopReason::InsufficientLabor)
                .filter_map(|s| s.assessment.as_ref()).collect();
            println!("labor_stops={} without_orders={} without_margin={} without_cash={} missing_materials={}",
                vacancies.len(),
                vacancies.iter().filter(|q| q.commissioned_batches == Some(0)).count(),
                vacancies.iter().filter(|q| q.replacement_margin <= 0. || q.rounded_surplus <= 0).count(),
                vacancies.iter().filter(|q| q.available_cash.is_none_or(|cash| cash < q.required_cash)).count(),
                vacancies.iter().filter(|q| !q.missing_materials.is_empty()).count());
        }
        let markets = world.macro_economy.markets();
        assert_eq!(sample.markets.len(), markets.len());
        for (unit, market) in markets {
            assert_eq!(sample.markets[unit].len(), market.commodities.len());
            for (good, row) in &market.commodities {
                let quote = &sample.markets[unit][good];
                assert_eq!(quote.price_centimes, row.unit_price());
                assert_eq!(quote.inventory, row.inventory);
                assert_eq!(quote.produced, row.produced);
            }
        }
        assert_eq!(sample.global.len(), markets.values().next().unwrap().commodities.len());
        for (good, quote) in &sample.global {
            let rows = || sample.markets.values().map(|m| &m[good]);
            assert_eq!(quote.inventory, rows().map(|r| r.inventory).sum::<f64>());
            assert_eq!(quote.produced, rows().map(|r| r.produced).sum::<f64>());
            assert_eq!(quote.traded, rows().map(|r| r.traded).sum::<f64>());
            assert_eq!(quote.unfilled_funded, rows().map(|r| r.unfilled_funded).sum::<f64>());
            assert!(quote.traded >= 0. && quote.unfilled_funded >= 0.);
            assert_eq!(quote.funded_demand, quote.traded + quote.unfilled_funded);
            assert_eq!(quote.stock_days, (quote.funded_demand > 0.).then(|| quote.inventory / quote.funded_demand));
        }
        let mut movers: Vec<_> = sample.global.iter().collect();
        movers.sort_by_key(|(_, q)| q.change_bp);
        println!("day={day} markets={} goods={} bytes={} cash={} since_minute={} delta={} industry={industry:?}",
            sample.markets.len(), sample.global.len(), encoded.len(), serde_json::to_string(&sample.cash).unwrap(),
            baseline.minute, serde_json::to_string(&delta).unwrap());
        println!("day={day} credit={:?} calculated_balance={}", sample.credit, sample.credit.calculated_balance());
        // Keep freight and cloth visible even when cloth is no longer an extreme price mover.
        let cloth = dispatched().filter(|s| s.commodity == "cotton_cloth");
        let received: f64 = world.macro_economy.local.values().map(|m| m.goods["cotton_cloth"].imports).sum();
        let arrivals = world.macro_economy.last_arrivals().iter().filter(|s| s.commodity == "cotton_cloth");
        let delivered = arrivals.clone().map(|s| s.units).sum::<f64>();
        assert!((received - delivered).abs() < crate::formal_macro::QUANTITY_EPSILON);
        let longest = cloth.clone().map(|s| s.arrival_hour - s.dispatch_hour).max().unwrap_or_default();
        let paid_carriers = arrivals.clone().filter(|s| s.carriage.as_ref().is_some_and(|c|
            world.ledger.payment(&format!("carriage-earned:{}", c.reservation)).is_some())).count();
        println!("day={day} cloth_arrivals={} cloth_carrier_payouts={paid_carriers} cloth_longest_hours={longest}",
            arrivals.count());
        if day == 30 {
            let mut local = world.macro_economy.local.iter().map(|(id, node)| {
                let (_, open) = world.macro_economy.commissioned_orders(id, "cotton_cloth");
                (id, node.goods["cotton_cloth"].inventory, open)
            }).collect::<Vec<_>>();
            local.sort_by(|a, b| b.1.total_cmp(&a.1));
            println!("cloth_largest_stocks (market, stock, open) {:?}", &local[..3]);
            local.sort_by(|a, b| b.2.total_cmp(&a.2));
            println!("cloth_largest_gaps (market, stock, open) {:?}", &local[..3]);
        }
        let export_bids: f64 = world.macro_economy.local.values().filter_map(|m| m.export_bids.get("cotton_cloth")).sum();
        println!("day={day} local_markets={} center_shipments={centers} aggregate_shipments={} cloth_batches={} cloth_dispatched={} cloth_received={received} cloth_export_bids={export_bids} cotton_cloth {:?}",
            world.macro_economy.local.len(), dispatched().count() - centers, cloth.clone().count(),
            cloth.map(|s| s.units).sum::<f64>(), sample.global["cotton_cloth"]);
        for (label, (good, quote)) in [("high", movers[movers.len() - 1]), ("low", movers[0])] {
            let (name, _, unit) = world.macro_economy.commodity_info(good).unwrap();
            println!("day={day} {label} {good} {name} ({unit}) {quote:?}");
        }
        baseline = sample.cash;
    }
}

#[cfg(test)]
mod overlay_read_tests {
    use crate::{formal_bootstrap::WorldBootstrap, transport::{ModeSet, TransportMode}};

    #[test]
    fn moving_freight_read_preserves_committed_windows_and_world_state() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let price = world.quote_stock("potatoes", 1000).unwrap().unit_centimes;
        let lot = world.buy_freight("potatoes", 1000, price).unwrap();
        let plan = world.quote_freight(lot, "place:rouen", ModeSet::only(TransportMode::Rail)).unwrap();
        let starts = plan.first_departure_minute();
        let ends = starts + i64::from(plan.route().legs[0].profile.travel_minutes);
        let final_arrival = plan.arrival_minute();
        let segment = plan.route().legs[0].segment_id.clone();
        let reservation = world.dispatch_quoted_freight(lot, plan).unwrap();
        let before = world.snapshot();
        for _ in 0..3 {
            let rows: Vec<_> = world.economic_transport_on(&segment).collect();
            let row = rows.iter().find(|row| row.reservation_id == reservation).unwrap();
            assert_eq!((row.starts, row.ends, row.arrival_minute), (starts, ends, final_arrival));
            assert!(row.starts <= world.clock().snapshot().total_minutes);
            assert!(world.clock().snapshot().total_minutes < row.ends);
        }
        assert_eq!(before, world.snapshot(), "read-only overlay snapshots changed the world");
    }
}

// Same census pools and opening shortage. Only access to outside carriers differs.
#[test]
fn rural_market_population_audit() {
    use super::WorldBootstrap;
    use crate::{formal_clock::MINUTES_PER_DAY, transport::ModeSet};
    use std::collections::BTreeMap;

    const RURAL: &str = "mx_veracruz";
    const CITY: &str = "mx_distrito_federal";
    const UNIT: &str = "mexican_republic";
    let bootstrap = WorldBootstrap::load().unwrap();
    let run = |connected: bool| {
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        world.start_crops_in_september();
        world.refresh_administrative_markets();
        let population = |w: &InitialWorld| {
            [RURAL, CITY, UNIT].map(|id| w.population.population_total(id).unwrap())
        };
        let [rural, city, region] = population(&world);
        let [manual, smallholders, ..] = world.population.market_classes(RURAL, rural);
        assert!(smallholders > manual);
        let global = world.population.global_total();
        let book = world.administrative_market_book().unwrap();
        let [from, to] = [CITY, RURAL].map(|id| book.pool_markets[id].clone());
        let [origin, destination] = [CITY, RURAL].map(|id| {
            world.transport().routing_node(id).unwrap().to_owned()
        });
        assert_ne!(from, to);
        assert!(world.regional_livelihood(RURAL).is_none());
        // The city warehouse holds the two pools’ opening rye stock.
        let stock = |id: &str| world.macro_economy.local[id].goods["rye"].inventory;
        let combined = stock(&to) + stock(&from);
        world.macro_economy.set_test_local_inventory(&to, "rye", 0.);
        world.macro_economy.set_test_local_inventory(&from, "rye", combined);
        world.fund_test_migration(CITY,RURAL,8);
        let links: Vec<_> = world.transport().segments()
            .filter(|s| s.from == destination || s.to == destination)
            .map(|s| s.id.clone()).collect();
        assert!(!links.is_empty());
        if !connected {
            for link in links {
                world.close_transport_segment(&link, true).unwrap();
            }
        }

        // Both worlds request the same shipment and passenger seats.
        let cargo = world.transport.quote_service(&origin, &destination, ModeSet::ALL, 1, 0, Traffic::Trade);
        assert_eq!(cargo.is_ok(), connected, "{:?}", cargo.as_ref().err());
        if let Ok(plan) = cargo {
            let tonnes = combined.min(1.);
            let value = (tonnes * world.macro_economy.local[&from].goods["rye"].unit_price()).ceil() as i64;
            world.macro_economy.book_trade(UNIT, UNIT, "rye", tonnes, value, plan,
                Some([origin, destination]), Some([from, to.clone()]),
                &mut world.transport, &mut world.ledger, 0).unwrap();
        }
        let cohort = world.population.cohorts_in(CITY).find(|(_, _, n)| *n >= 8)
            .map(|(id, _, _)| id.clone());
        let trip = match cohort {
            Some(id) => world.dispatch_cohort_migration(CITY, RURAL, &id, 8, 0),
            None => world.dispatch_background_migration(CITY, RURAL, 8, 0),
        };
        assert_eq!(trip.is_ok(), connected, "{trip:?}");
        assert_eq!(population(&world), [rural, city, region]);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let report = world.regional_livelihood(RURAL).unwrap();
        let other = world.regional_livelihood(CITY).unwrap();
        let market = &world.macro_economy.local[&to];
        let paid = market.funded_household_orders("rye")[0];
        let delivered: f64 = world.macro_economy.last_arrivals().iter()
            .filter(|s| s.commodity == "rye" && world.macro_economy.receiving_market(s) == to)
            .fold(0., |total, s| total + s.units);
        let [r, c, total] = population(&world);
        println!("mx_veracruz connected={connected} {report:?} rye_delivered_t={delivered} rye_paid_t={paid} net={} \
            rural={rural}->{r} city={city}->{c} region={region}->{total} global={global}->{}",
            report.migration.net(), world.population.global_total());
        assert_eq!(delivered, if connected { combined.min(1.) } else { 0. });
        assert!(paid <= delivered);
        assert_eq!(report, world.regional_livelihood(RURAL).unwrap());
        assert_eq!(report.settlement_minute, MINUTES_PER_DAY);
        assert_eq!(report.market_id, to);
        let moved = if connected { 8 } else { 0 };
        assert_eq!((report.migration.incoming, report.migration.outgoing), (moved, 0));
        assert_eq!(report.migration.net(), -other.migration.net());
        // Daily births and deaths are booked before the migration close.
        // Reconcile the exact migration delta independently of natural growth.
        let without_vitals = |scope, count: u64| {
            let days = world.population.recorded_population_days(scope, world.clock, 1);
            let today = days.last().unwrap();
            count + today.deaths - today.births
        };
        assert_eq!([without_vitals(Some(RURAL), r), without_vitals(Some(CITY), c),
            without_vitals(Some(UNIT), total)], [rural + moved, city - moved, region]);
        assert_eq!(without_vitals(None, world.population.global_total()), global);
        assert_eq!(report.cash.spent_centimes,
            market.class_accounts.unwrap().iter().map(|a| a.spending as u64).sum::<u64>());
        assert!(report.subsistence.available_to_retain_kg <= report.subsistence.produced_kg);
        (report.subsistence, report.cash, paid)
    };
    let (isolated, local_cash, local_rye) = run(false);
    let (connected, market_cash, market_rye) = run(true);
    assert_eq!(local_rye, 0.);
    assert!(market_rye > 0.);
    assert!(market_cash.food_grams > local_cash.food_grams);
    assert!(market_cash.spent_centimes > local_cash.spent_centimes);
    assert!(isolated.produced_kg > 0.);
    assert!(connected.available_to_retain_kg > 0.);
    // Delivered rye displaces locally grown substitutes in this opening basket.
    assert!(connected.produced_kg < isolated.produced_kg);
    assert!(connected.available_to_retain_kg < isolated.available_to_retain_kg);
}
