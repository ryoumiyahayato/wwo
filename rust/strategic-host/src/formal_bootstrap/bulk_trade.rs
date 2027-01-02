//! Daily orders between distinct market catchments. Each reservation carries both physical stock endpoints.
use super::{market_party::BackgroundPool, administration::MarketBook, InitialWorld};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_macro::{fresh_terms, fresh_yield, FRESH_MODES, Cargo, DailyBuyer, FreightMass, SettlementMode, PRICE_SCALE, SPOT_DAYS},
    transport::{ModeSet, operations::{BulkRoute, BunkerRoutes, Plan}},
};
#[cfg(test)]
use crate::formal_macro::QUANTITY_EPSILON;
use rayon::prelude::*;
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet, BinaryHeap}, io, sync::Arc};

mod equipment;
mod bunker_reserve;
mod aden;
mod raj_oil;
mod oil_route;
mod chemical_lots;
mod susu;
mod restart;
mod restart_rail;
mod steel;
mod metals;
mod rubber;
mod coke;
mod rail_parts;
mod repair_parts;
mod machine_supply;
pub(super) use equipment::EquipmentFreightQuote;
mod transfer;
mod relief;
#[cfg(test)]
mod startup_494;

type Inbound = BTreeMap<(String, String), f64>;

fn restock_product(good: &str) -> bool {
    matches!(good, "kerosene" | "industrial_chemicals" | "pig_iron" | "steel")
}

impl InitialWorld {
    fn named_restock_good(&self, good: &str) -> bool {
        restock_product(good) || good == rail_parts::GOOD && self.economic_opening.industry_rail_parts()
            || good == "coke" && self.economic_opening.requires_process_equipment("coke_works")
    }

    fn named_restock_line(&self, plant: &crate::formal_enterprise::IndustrialPlant) -> Option<String> {
        if self.economic_opening.industry_rail_parts() && plant.recipe == "railway_works" {
            if plant.outputs.len() != 1 || !plant.outputs.contains_key(rail_parts::GOOD)
                || !plant.method.as_ref().is_some_and(|method|
                    self.installed_industrial_operation(&plant.firm(), &plant.site(), &method.id)) {
                return None;
            }
            return self.operating_restock_line(plant);
        }
        if !matches!(plant.recipe.as_str(), "oil_refinery" | "chemical_works" | "blast_furnace" | "steelworks")
            && !(plant.recipe == "coke_works" && self.economic_opening.requires_process_equipment(&plant.recipe)) {
            return None;
        }
        self.operating_restock_line(plant)
    }

    fn operating_restock_line(&self, plant: &crate::formal_enterprise::IndustrialPlant) -> Option<String> {
        if plant.requires_still_market() && self.credit_center(plant).is_err() { return None; }
        // Opening coke plants have a registered firm, subscribed crew and
        // daily lots. They buy their own coal at settlement.
        if plant.is_market_opening() && plant.recipe != "coke_works" { return None; }
        let firm = plant.firm();
        let (operator, payer) = self.industrial_shift_principal(plant)?;
        if self.production_method(&firm).is_some_and(|pm| pm.operating_id().is_none())
            || self.enterprises.construction.removed(&firm)
            || self.enterprises.stopped.contains(&firm)
            || self.player_directs(&operator) && self.enterprises.stopped.contains(&payer)
            || self.org_registry.allocation.stopped(&operator, "production")
            || self.administration().get(plant.district_id).is_some_and(|s| s.contested)
            || self.union_shift(&operator).is_some_and(|s| s.striking > 0) {
            return None;
        }
        Some(operator)
    }

    // Quote one prospective shift. Leave actual hiring, input purchases,
    // domestic orders and the operating margin to the ordinary shift.
    fn restock_batches(&self, plant: &crate::formal_enterprise::IndustrialPlant,
        crisis: &super::dynamic_crises::IndustryEffects) -> i64 {
        let Some(operator) = self.named_restock_line(plant) else { return 0 };
        self.operating_restock_batches(plant, crisis, operator)
    }

    pub(super) fn machine_shift_batches(&self, plant: &crate::formal_enterprise::IndustrialPlant,
        crisis: &super::dynamic_crises::IndustryEffects) -> i64 {
        if plant.recipe != "machine_works" || plant.outputs.len() != 1 { return 0; }
        let Some(operator) = self.operating_restock_line(plant) else { return 0 };
        self.operating_restock_batches(plant, crisis, operator)
    }

    fn operating_restock_batches(&self, plant: &crate::formal_enterprise::IndustrialPlant,
        crisis: &super::dynamic_crises::IndustryEffects, operator: String) -> i64 {
        if crisis.strikes(plant.district_id) { return 0; }
        let day = self.clock.current_day() + 1;
        let firm = plant.firm();
        let site = self.private_credit().sites.get(&plant.organization());
        let installed = site.map_or(plant.daily_capacity, |s| s.daily_capacity) * plant.shifts_per_line();
        let scheduled = self.org_registry.allocation.target(&operator, "production").scheduled(installed, day);
        let mut batches = self.finance.auctions.shift_limit(&firm, day, scheduled)
            .min(self.enterprises.industry_restart_limits.get(&firm).copied().unwrap_or(installed));
        if let Some(mut wear) = self.enterprises.industry_wear.get(&firm).copied() {
            batches = batches.min(wear.shift_limit(installed));
        }
        if let Some(case) = site.filter(|s| s.status == super::finance::private_credit::EnterpriseStatus::Acquired)
            .and_then(|s| self.private_credit().cases.get(&s.organization)) {
            if case.resolved_day.and_then(|d| d.checked_add(1)) == Some(day) {
                let crew = plant.workers_per_batch.max(1);
                let retained = if plant.salin_original_staff() {
                    plant.shift_stock(None, site).batches_for_posts(case.workers_retained, crew)
                } else { case.workers_retained / crew };
                batches = batches.min(retained);
            }
        }
        batches.max(0)
    }

    // Export inquiries survive a native save. Reconstruct their treatment
    // from actual installed capacity before the next shift, including reloads.
    pub(super) fn refresh_named_restock(&mut self) {
        if !self.economic_opening.joint_industry_rules() { return; }
        let Some(book) = self.administrative_market_book() else { return };
        let mut active = Vec::new();
        for (plant, _) in self.industrial_plants() {
            if self.named_restock_line(plant).is_none() { continue; }
            let domestic = &self.macro_economy.markets()[&plant.polity].id;
            let center = book.plant_market(plant, domestic).unwrap_or(domestic);
            let original = plant.original_still_batches();
            if original > 0 && self.private_credit().sites.get(&plant.organization())
                .is_some_and(|s| s.daily_capacity > original)
                && self.macro_economy.local[center].export_bids.contains_key("industrial_chemicals") {
                active.push((center.to_owned(), "industrial_chemicals".into()));
            }
            for (good, &qty) in &plant.outputs {
                if qty > 0 && self.named_restock_good(good) && self.macro_economy.local[center].export_bids.contains_key(good) {
                    active.push((center.to_owned(), good.clone()));
                }
            }
        }
        for node in self.macro_economy.local.values_mut() {
            node.net_restock.clear();
            let runs = node.workshop_runs.get_or_insert_with(Default::default);
            runs.products.clear();
            runs.metals = self.economic_opening.industry_metal_lots();
            runs.room = None;
        }
        for (center, good) in active {
            self.macro_economy.local.get_mut(&center).unwrap().net_restock.insert(good);
        }
    }
}

// One book per clearing. Every committed booking updates both horizons
// before downstream restock and merchant decisions.
#[derive(Clone, Default)]
pub(super) struct InboundBook {
    pub all: Inbound,
    pub soon: Inbound,
    // Subsets of the original book, never extra cargo.
    paid_rubber: BTreeMap<String, f64>,
    paid_lamps: BTreeMap<String, Vec<(i64, f64)>>,
    raj_outside: BTreeMap<String, f64>,
    raj_unavailable_soon: BTreeMap<String, f64>,
    // One session or edition per buyer. Never included in daily consumption.
    paper: BTreeMap<String,f64>,
    upkeep: BTreeMap<String, BTreeMap<String, f64>>,
    rail_due: BTreeMap<String, BTreeMap<String, f64>>,
    carbon: crate::formal_macro::paris_lighting::carbon::inquiry::FuelNeed,
    // One outstanding basket per buyer. Never multiply this by stock days.
    meals: BTreeMap<String, Vec<(u64, u64)>>,
    bunkers: BunkerOrders,
    // Temporary targets for the single follow-up purchase of physical coal.
    quay_coal: BTreeMap<String, f64>,
}

// Cumulative tonnes in loading order, never a daily consumption rate.
#[derive(Clone,Default)]
struct BunkerOrders(BTreeMap<String,BTreeMap<String,Vec<(i64,f64)>>>);

impl BunkerOrders {
    fn funded(world: &InitialWorld) -> Self {
        let mut book = Self::default();
        let aden = aden::calls(world);
        for (at,call) in world.funded_bunker_calls() {
            if world.economic_opening.industry_susu() && call.center==crate::formal_macro::susu::CENTER {continue;}
            let store = if aden.contains(&std::ptr::from_ref(call)) {
                crate::formal_macro::aden::SHORE.to_owned()
            } else { call.center.clone() };
            let calls = book.0.entry(store).or_default().entry(call.good.clone()).or_default();
            let total = calls.last().map_or(0., |p| p.1) + call.kg as f64 / 1000.;
            calls.push((at,total));
        }
        book
    }

    fn target(&self, center:&str, good:&str) -> f64 {
        self.0.get(center).and_then(|goods| goods.get(good))
            .and_then(|calls| calls.last()).map_or(0., |p| p.1)
    }

    fn deadline(&self, center:&str, good:&str, covered:f64) -> Option<i64> {
        let calls = self.0.get(center)?.get(good)?;
        let index = calls.partition_point(|&(_,total)| total <= covered + 1e-9);
        calls.get(index).map(|p| p.0 - 1)
    }

    fn window(&self, offer:&Offer, stock:f64, incoming:f64, cutoff:i64, spot:bool) -> DeliveryWindow {
        let regular = DeliveryWindow { cutoff, ordinary: offer.need - incoming };
        if spot || offer.need <= offer.baseline { return regular; }
        // Boarding precedes delivery at the same minute. Ordinary orders
        // remain executable even when a new lot would miss its sailing.
        let cutoff = self.deadline(&offer.destination.pool.stock,&offer.good,stock + incoming).unwrap_or(0);
        DeliveryWindow { cutoff, ordinary: offer.baseline - incoming }
    }
}

pub(super) fn uncovered(target: f64, urgent: f64, total: f64, near: f64) -> f64 {
    (target - total).max(urgent.min(target) - near).max(0.)
}

fn meal_request(wallets: &[(u64, u64)], ticks: i64, covered: f64, same_good: f64) -> f64 {
    let milli = wallets.iter().map(|&(qty, cash)| qty.min(crate::formal_household::demand::mul_div(
        cash, 1000 * PRICE_SCALE as u64, ticks as u64))).sum::<u64>();
    let missing = (milli as f64 / 1000. - covered).max(0.);
    // The shared auction subtracts this commodity's own inbound quantity.
    // Reuse exactly that coverage, including cargo outside the spot window.
    if missing + 1e-12 < 0.001 { 0. } else { missing + same_good.min(covered) }
}

impl InboundBook {
    fn record_arrival(&mut self, key: (String, String), eta: Option<i64>, cutoff: i64, units: f64,
        paid_at_counter: bool, outside: bool) {
        let Some(eta) = eta else { return };
        if paid_at_counter {
            match key.1.as_str() {
                "kerosene" => self.paid_lamps.entry(key.0.clone()).or_default().push((eta, units)),
                "natural_rubber" => *self.paid_rubber.entry(key.0.clone()).or_default() += units,
                _ => {}
            }
        }
        if outside {
            *self.raj_outside.entry(key.0.clone()).or_default() += units;
            if eta <= cutoff { *self.raj_unavailable_soon.entry(key.0.clone()).or_default() += units; }
        }
        if eta <= cutoff { *self.soon.entry(key.clone()).or_default() += units; }
        *self.all.entry(key).or_default() += units;
    }

    fn upkeep_lot(&self, center: &str, good: &str) -> f64 {
        self.upkeep.get(center).and_then(|m| m.get(good)).copied().unwrap_or_default()
    }

    fn rail_lot(&self, center: &str, good: &str) -> f64 {
        self.rail_due.get(center).and_then(|m| m.get(good)).copied().unwrap_or_default()
    }

    fn staple_coverage(&self, center: &str) -> f64 {
        crate::formal_livelihood::MEAL_GOODS.iter().map(|&good|
            self.all.get(&(center.to_owned(), good.to_owned())).copied().unwrap_or_default()
        ).sum()
    }

    fn forward_meal(&self, center: &str, ticks: i64, same_good: f64, commissioned: f64) -> f64 {
        let Some(wallets) = self.meals.get(center) else { return 0. };
        meal_request(wallets, ticks, self.staple_coverage(center) + commissioned, same_good)
    }
}

fn restock_limit(daily_gap: f64, urgent: f64, near: f64, incoming: f64, one_off: f64) -> f64 {
    daily_gap.max(urgent - near).max(urgent + one_off - incoming).max(0.)
}

// Compare netback per catalogue unit. Each queued price starts as an
// upper bound. A real timetable quote can only lower it (whole slots,
// congestion and customs). Always re-quote after losing the first place.
struct Candidate {
    index: usize,
    ask: f64,
    net: f64,
    need: f64,
    spot: bool,
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.spot.cmp(&other.spot)
            .then_with(|| self.net.total_cmp(&other.net))
            .then_with(|| other.ask.total_cmp(&self.ask))
            .then_with(|| other.index.cmp(&self.index))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(other)) }
}
impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool { self.cmp(other).is_eq() }
}
impl Eq for Candidate {}

// Most candidates are never re-priced. Sort their immutable upper bounds
// once, then merge only the changed bids through a small priority queue.
struct Auction {
    initial: Vec<Candidate>,
    revised: BinaryHeap<Candidate>,
}

impl Auction {
    fn peek(&self) -> Option<&Candidate> { self.initial.last().max(self.revised.peek()) }

    fn pop(&mut self) -> Option<Candidate> {
        if self.initial.last() > self.revised.peek() { self.initial.pop() }
        else { self.revised.pop() }
    }
}

// Prefer a terminal merchant, then a registered agent on the actual route.
// Without an agent the line itself earns its posted fare.
fn assign_carrier(plan: Plan, carriers: &BTreeMap<String, String>) -> Plan {
    if plan.pooled_steam() { return plan; }
    let route = plan.route();
    let account = carriers.get(&route.to).or_else(|| carriers.get(&route.from))
        .or_else(|| route.legs.iter().find_map(|leg| carriers.get(&leg.to)));
    match account {
        Some(account) => plan.with_carrier_account(account),
        None => plan,
    }
}

pub(crate) use super::bilateral_rules::BilateralTradeRules as TradePolicy;

impl InitialWorld {
    pub(super) fn trade_policy(&self) -> TradePolicy {
        #[cfg(test)] super::step::settlement_tests::count(0, 1);
        self.embargo_trade_rules()
    }

    pub(super) fn enforce_trade_restrictions(&mut self) -> io::Result<()> {
        let policy = self.trade_policy();
        self.hold_restricted_trade(&policy)
    }

    fn hold_restricted_trade(&mut self, policy: &TradePolicy) -> io::Result<()> {
        // Also releases personally/company-owned cargo awaiting permitted delivery
        // when the last restriction has just been lifted.
        self.hold_restricted_freight(policy)?;
        self.hold_restricted_specie(policy)?;
        if policy.is_empty() { return Ok(()); }
        for row in self.macro_economy.fulfillable_shipments() {
            let Some(c) = &row.carriage else { continue };
            let modes = policy.modes_for_good(&row.origin, &row.destination, c.centers.as_ref(), &row.commodity);
            if modes.is_none_or(|modes| self.transport.remaining_modes(c.reservation).any(|mode| !modes.contains(mode))) {
                self.transport.stop(c.reservation)?;
            }
        }
        let first = self.macro_economy.last_arrivals().len();
        self.macro_economy.settle_transport_with_rail(&mut self.transport, self.finance.trade_ledger(&mut self.ledger)?, self.clock.snapshot().total_minutes,
            &mut |plan,ledger,id,carrier,now|self.finance.divide_rail_fares(plan,ledger,id,carrier,now))?;
        self.assess_arrivals(first)
    }

    // Use current shelves and route access before the shift. Nothing
    // carries across a save boundary or reserves a second cargo slot.
    pub(super) fn observe_replacement_costs(&mut self) {
        let Some(book) = self.administrative_market_book() else { return };
        if self.macro_economy.last_settlement_hour() == 0 { return; }
        let goods = self.macro_economy.local.par_iter().flat_map_iter(|(_, node)| {
            node.goods.iter().filter_map(|(id, stock)| {
                let orders = self.raj_lamps(node, id).map_or_else(|| node.funded_daily_orders(id), |oil| oil.purchase(1.));
                (orders > stock.inventory + node.opening_oil_tonnes(id) && orders > stock.produced).then_some(id.as_str())
            })
        }).collect::<BTreeSet<_>>();
        let quotes = match_quotes(self, book, &self.trade_policy(), Some(&goods), None, None, None, None, None);
        for (center, good, cost) in quotes {
            self.macro_economy.note_replacement_cost(center, good, cost);
        }
    }

    pub(super) fn settle_market_orders(&mut self, inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>)
        -> io::Result<InboundBook> {
        let now = self.clock.snapshot().total_minutes;
        let policy = self.trade_policy();
        self.hold_restricted_trade(&policy)?;
        self.retry_trade_orders(now, &policy)?;
        self.transport.review_fleet(now, &mut self.macro_economy, self.finance.trade_ledger(&mut self.ledger)?)?;
        let mut upkeep = if self.economic_opening.industry_upkeep() {
            self.macro_economy.funded_upkeep(&self.ledger, now, super::ai::asset_depreciation::UPKEEP)
        } else { BTreeMap::new() };
        let parts_day = self.economic_opening.industry_repair_parts().then(|| self.clock.current_day());
        self.macro_economy.publish_service_orders(&self.ledger, parts_day, &mut upkeep);
        self.refresh_administrative_markets();
        super::step::mark("policy_admin");
        let mut offers = Vec::new();
        let mut bids = Vec::new();
        let mut center_units = BTreeSet::new();
        let mut ordered = self.inbound_book();
        ordered.upkeep = upkeep;
        if self.economic_opening.industry_rail_upkeep() {
            ordered.rail_due = self.rail_upkeep_inquiries(self.clock.current_day());
        }
        ordered.carbon = self.nanterre_fuel(self.clock.current_day()).unwrap_or_default();
        ordered.bunkers = BunkerOrders::funded(self);
        ordered.paper = self.paper_orders()?;
        ordered.meals = self.unfilled_meal_bids(self.clock.current_day() as u32);
        if let Some(book) = self.administrative_market_book() {
            for (key, _) in book.districts.values() {
                let node = &book.nodes[key];
                if !node.quotes.is_empty() { center_units.insert(node.unit.clone()); }
            }
            match_quotes(self, book, &policy, None, None, Some(&mut offers), None, Some(&mut bids), Some(&ordered));
        }
        // Both passes draw on the same warehouse orders and transport calendar.
        super::step::mark("match");
        self.aggregate_offers(&policy, &center_units, &ordered, &mut offers);
        self.clear_offers(offers, &mut ordered)?;
        super::step::mark("dispatch");
        super::step::mark("shortages");
        self.place_restock_bids_with_inputs(bids, &ordered, inputs)?;
        self.macro_economy.close_reorders();
        self.advance_paid_transport(now);
        Ok(ordered)
    }

    // Only solicit production for orders that could pay for a real departure
    // after the next clearing. Do not reserve the train or move money for a bid.
    #[cfg(test)]
    fn place_restock_bids(&mut self, bids: Vec<Offer>, inbound: &InboundBook) -> io::Result<()> {
        self.place_restock_bids_with_inputs(bids, inbound, &BTreeMap::new())
    }

    fn place_restock_bids_with_inputs(&mut self, bids: Vec<Offer>, inbound: &InboundBook,
        inputs: &BTreeMap<String, crate::formal_macro::LocalInputs>) -> io::Result<()> {
        let mut routes = BunkerRoutes::default();
        let day=self.clock.current_day();
        for node in self.macro_economy.local.values_mut() {
            node.export_bids.clear();
            node.net_restock.clear();
            node.paper_forwarded=None;
            node.rubber_collection_bid = None;
        }
        let mut capital = BTreeMap::new();
        let mut budgets = BTreeMap::new();
        let mut imports = BTreeMap::new();
        let mut staples = BTreeMap::new();
        let mut reorders = BTreeMap::new();
        let next = self.clock.snapshot().total_minutes + MINUTES_PER_DAY;
        let machines = self.macro_economy.capital_bids(&self.ledger);
        // The stock index includes the commodity. Alternatives are retries
        // of one destination order, not a new order for each origin.
        let mut assigned = BTreeSet::new();
        let mut offered_stock = BTreeMap::<usize, f64>::new();
        let metal_lots = self.economic_opening.industry_metal_lots();
        let mut metal_calls = metals::Calls::default();
        let v3 = self.economic_opening.joint_industry_rules();
        // Quotes preceded physical dispatch. Refresh joint-output headroom
        // from the remaining stock, after expiry of the previous inquiries.
        let mut refineries = BTreeMap::<String, Vec<(i64, f64, f64)>>::new();
        let chemical_lots = self.economic_opening.industry_chemical_lots();
        if self.economic_opening.donbas_rail() && bids.iter().any(|b|
            b.good.as_str() == "kerosene" || chemical_lots && b.good.as_str() == "industrial_chemicals") {
            if let Some(book) = self.administrative_market_book() {
                let crisis = self.dynamic_crises.industry_effects(day + 1);
                for (plant, _) in self.industrial_plants().filter(|(p, _)| p.recipe == "oil_refinery") {
                    let original = plant.original_still_batches();
                    if original > 0 {
                        let batches = self.restock_batches(plant, &crisis);
                        if batches < 1 { continue; }
                        let domestic = &self.macro_economy.markets()[&plant.polity].id;
                        let center = book.plant_market(plant, domestic).unwrap_or(domestic);
                        let lines = refineries.entry(center.to_owned()).or_default();
                        let oil = plant.output_lots("kerosene", plant.outputs["kerosene"]);
                        lines.push((batches.min(original), oil.total(1) as f64 / 1000., 0.));
                        if let Some(method) = plant.method.as_ref().filter(|_| batches > original) {
                            lines.push((batches - original, oil.interval(original, 1) as f64 / 1000.,
                                f64::from(method.outputs_milli["industrial_chemicals"]) / 1000.));
                        }
                        continue;
                    }
                    let (Some(&oil), Some(&chemicals)) = (
                        plant.outputs.get("kerosene"), plant.outputs.get("industrial_chemicals"),
                    ) else { continue };
                    let batches = self.restock_batches(plant, &crisis);
                    if batches <= 0 || oil <= 0 || chemicals <= 0 { continue; }
                    let domestic = &self.macro_economy.markets()[&plant.polity].id;
                    let center = book.plant_market(plant, domestic).unwrap_or(domestic);
                    refineries.entry(center.to_owned()).or_default().push((
                        batches, oil as f64 / 1000., chemicals as f64 / 1000.,
                    ));
                }
            }
        }
        let rail_parts = self.economic_opening.industry_rail_parts();
        let rail_room = if rail_parts && bids.iter().any(|b| b.good.as_str() == rail_parts::GOOD) {
            rail_parts::available(self)
        } else { BTreeMap::new() };
        let mut commissioned_meals = BTreeMap::<String, f64>::new();
        let mut rubber = rubber::Requests::default();
        let mut parts = Vec::new();
        for bid in bids {
            // Forward production inquiries only. Dispatch of warehouse stock
            // has already run and requires no distillation equipment.
            if self.economic_opening.industry_registered_stills() && bid.good.as_str() == "kerosene"
                && (bid.shift_supply.is_none() || !refineries.contains_key(&bid.origin.pool.stock)) {
                continue;
            }
            if bid.good.as_str() == "natural_rubber" && bid.fallback.is_some() {
                rubber.extra.push(bid);
                continue;
            }
            let machinery = bid.good.as_str() == "machinery";
            let railway = rail_parts && bid.good.as_str() == rail_parts::GOOD;
            let industrial = v3 && self.named_restock_good(&bid.good);
            if bid.shift_supply.is_none() && (railway || industrial && self.economic_opening.industry_process_equipment()) {
                continue;
            }
            let chemical = chemical_lots && bid.good.as_str() == "industrial_chemicals";
            let compare_loads = chemical || bid.good.as_str() == "kerosene" && self.economic_opening.donbas_rail();
            let mut upkeep = inbound.upkeep_lot(&bid.destination.pool.stock, &bid.good);
            let rail_due = inbound.rail_lot(&bid.destination.pool.stock, &bid.good);
            if machinery && upkeep > 0. && self.economic_opening.industry_machine_supply() {
                // Save all quoted routes before the ordinary assignment drops
                // alternatives. Do not spend repair money on a capital order.
                parts.push((bid.destination.pool.stock.clone(), bid.origin.pool.stock.clone(),
                    bid.need, bid.route_units));
                upkeep = 0.;
            }
            let carbon = inbound.carbon.tonnes(&bid.destination.pool.stock, &bid.good);
            let alternatives = machinery || bid.good.as_str() == "coke" || industrial || upkeep > 0.
                || rail_due > 0. || carbon > 0.;
            if alternatives && assigned.contains(&bid.target) { continue; }
            let key = (bid.destination.pool.stock.clone(), bid.good.as_ref().clone());
            let incoming = inbound.all.get(&key).copied().unwrap_or_default();
            // A full train or a blocked connection is not a production deficit.
            // Only ask for the part of the next lot not already on the shelf.
            let seller = &self.macro_economy.local[&bid.origin.pool.stock];
            let (_, days, _) = self.macro_economy.center_terms(&bid.good).expect("freight bid");
            let produced = seller.public_flows(&bid.good).1;
            let keep = self.raj_lamps(seller, &bid.good).map_or_else(||
                available_reserve(&bid.good, seller.funded_daily_orders(&bid.good), produced, days),
                |oil| oil.reserve(days, produced));
            let spare = (seller.bulk_inventory(&bid.good) - inbound.upkeep_lot(&bid.origin.pool.stock, &bid.good)
                - inbound.rail_lot(&bid.origin.pool.stock, &bid.good) - keep
                .max(seller.reserve_shelf(&bid.good)).max(inbound.bunkers.target(&bid.origin.pool.stock,&bid.good))).max(0.);
            // The warehouse target can span months. Commission only the
            // uncovered spot window or one shift's net replacement today.
            let buyer = &self.macro_economy.local[&bid.destination.pool.stock];
            // This excludes onward export inquiries and export turnover.
            let lamps = self.raj_lamps(buyer, &bid.good);
            let daily = lamps.as_ref().map_or_else(|| buyer.funded_daily_orders(&bid.good), |oil| oil.purchase(1.));
            let spare = if metal_lots { (spare - metal_calls.held(bid.source)).max(0.) } else { spare };
            // Coke nets both the shelf and prior calls in whole kg at source.
            let coking = bid.good.as_str() == "coke" && self.economic_opening.industry_coke_load();
            let spare = if industrial && !coking {
                (spare - offered_stock.get(&bid.source).copied().unwrap_or_default()).max(0.)
            } else { spare };
            // Both the industrial tier and its ordinary fallback draw from
            // this same source. Only a funded shortfall can request coke.
            let mut coke_charge = None;
            let mut metal_charge = None;
            let stock = &buyer.goods[bid.good.as_str()];
            let near = inbound.soon.get(&key).copied().unwrap_or_default();
            let physical = stock.inventory + buyer.opening_oil_tonnes(&bid.good);
            let urgent = lamps.as_ref().map_or(SPOT_DAYS * daily, |oil| oil.purchase(SPOT_DAYS)) - physical;
            let mut fuel_window = None;
            let mut refinery_call = None;
            let mut ordinary_equipment = 0.;
            let amount = if machinery {
                // Export bids were cleared above. Only unfilled orders and funded
                // equipment holds qualify, never sales history or a stock target.
                // The plant nets its own shelf and committed output ONCE against
                // the sum of all accepted destinations at commissioning.
                let (_, open) = self.macro_economy.commodity_orders(&key.0, "machinery");
                let assets = machines.get(&key.0).copied().unwrap_or_default();
                // Do not pass a foreign customer's order on to another factory.
                let forwarded = buyer.export_bids.get("machinery").copied().unwrap_or_default();
                ordinary_equipment = open - forwarded + assets - stock.inventory - incoming;
                let gap = ordinary_equipment + upkeep;
                gap.min(bid.need - incoming).min(bid.route_units)
            } else {
                let session = if bid.good.as_str()=="paper" {
                    inbound.paper.get(&key.0).copied().unwrap_or_default()
                } else if let Some(ticks) = bid.meal_ticks {
                    // Recheck one basket against actual dispatches, including
                    // substitute staples. It is never a daily rate.
                    inbound.forward_meal(&key.0, ticks, incoming,
                        commissioned_meals.get(&key.0).copied().unwrap_or_default())
                } else { upkeep + rail_due };
                let replenish = restock_limit(daily - buyer.public_flows(&bid.good).1, urgent, near, incoming, session);
                // A missed Nanterre job is already net of the local shelf.
                // A prior dispatch covers it, even outside the spot window.
                let replenish = if carbon > 0. {
                    replenish.max((urgent + session).max(0.) + carbon - incoming)
                } else { replenish };
                let covered = physical + incoming;
                let fuel = inbound.bunkers.target(&key.0,&bid.good) - covered;
                let normal = uncovered(bid.baseline.min(bid.need),urgent,incoming,near).min(replenish);
                // Quote a possible day's replacement first. Each route below
                // must then qualify on its own timetable, including bunkering.
                let normal = if let Some(oil) = lamps.as_ref()
                    .filter(|oil| industrial && (oil.arrival_replacement || oil.russian_replacement(self, &bid)))
                {
                    let call = raj_oil::RefineryCall {
                        lamps: oil, days, produced: buyer.public_flows(&bid.good).1,
                        covered, ordinary: normal, outstanding: bid.baseline.min(bid.need) - incoming,
                        incoming, timed: inbound.paid_lamps.get(&key.0).map_or(&[][..], Vec::as_slice),
                    };
                    let ceiling = call.limit(days);
                    refinery_call = Some(call);
                    ceiling
                } else { normal };
                if fuel > normal {
                    fuel_window = inbound.bunkers.deadline(&key.0,&bid.good,covered)
                        .map(|cutoff| DeliveryWindow { cutoff, ordinary: normal - spare });
                }
                let extra = if fuel_window.is_some_and(|w| w.cutoff > next) { fuel.min(bid.need - incoming) } else { 0. };
                // The cheapest indicative route is not a ceiling on other
                // routes. Each oil quote below applies its own physical cap.
                let mut gross = normal.max(extra);
                if chemical {
                    // All stock dispatches have cleared. An incoming chemical
                    // lot covers the order even if it misses the spot window.
                    gross = gross.min(bid.need - incoming);
                } else if !compare_loads {
                    gross = gross.min(bid.route_units);
                }
                if let Some(mut limit) = bid.shift_supply.filter(|_| !coking) {
                    if railway {
                        let Some(&room) = rail_room.get(&bid.origin.pool.stock) else { continue };
                        // A maintenance shortfall supports one current order, never
                        // a recurring 180-day commitment. Include all paid transit.
                        gross = gross.min(daily + rail_due - covered).min(bid.need - incoming);
                        limit = limit.min(room);
                    }
                    if chemical {
                        let origin = &bid.origin.pool.stock;
                        if let Some(lines) = refineries.get(origin) {
                            limit = chemical_lots::with_oil_room(self, origin, lines, limit);
                        }
                    }
                    if bid.good.as_str() == "kerosene" {
                        let origin = &bid.origin.pool.stock;
                        if let Some(lines) = refineries.get(origin) {
                            // A new oil inquiry can absorb lamp oil, never its
                            // co-product. Share the same chemical shelf across
                            // lines. Recheck any chemical bids already placed.
                            let (mut held, target) = self.macro_economy.joint_position(origin, "industrial_chemicals");
                            let mut oil = 0.;
                            for &(capacity, product, co_product) in lines {
                                if co_product == 0. {
                                    oil += capacity as f64 * product;
                                    continue;
                                }
                                let ceiling = (2. * target).max(co_product);
                                let batches = ((ceiling - held).max(0.) / co_product).floor().min(capacity as f64);
                                held += batches * co_product;
                                oil += batches * product;
                            }
                            limit = limit.min(oil);
                        }
                    }
                    // Previous accepted buyers share this same installed output.
                    let placed = seller.export_bids.get(bid.good.as_str()).copied().unwrap_or_default();
                    gross = gross.min(spare + (limit - placed).max(0.));
                }
                // A consolidated load pays for its full rail slots and value.
                // Only the short portion calls for production.
                if coking {
                    if (daily <= 0. && carbon <= 0.) || gross < 0.001 { continue; }
                    let used = offered_stock.get(&bid.source).copied().unwrap_or_default();
                    let Some(charge) = coke::Charge::at_source(self, inbound, &bid, spare, used) else { continue };
                    let Some(amount) = charge.limit(gross.min(bid.need - incoming)) else { continue };
                    coke_charge = Some(charge);
                    amount
                } else if metal_lots && bid.shift_supply.is_none() && metals::recipe(&bid.good).is_some() {
                    let Some(pop) = inputs.get(&bid.origin.pool.stock) else { continue };
                    let Some(charge) = metal_calls.quote(self, inbound, &bid, spare, pop, &capital, &offered_stock)
                        else { continue };
                    let Some(amount) = charge.load.limit(gross.min(bid.need - incoming)) else { continue };
                    metal_charge = Some(charge);
                    amount
                } else if industrial {
                    if gross - spare < 0.001 { continue; }
                    gross
                } else { gross - spare }
            };
            if amount < 0.001 { continue; }
            let cash = capital.entry(bid.destination.pool.stock.clone())
                .or_insert_with(|| self.macro_economy.local[&bid.destination.pool.stock].producer_cash.floor());
            let fees = budgets.entry(bid.destination.pool.unit.clone())
                .or_insert_with(|| self.macro_economy.trade_budget(&bid.destination.pool.unit, &self.ledger));
            let remaining = reorders.entry(bid.destination.pool.stock.clone())
                .or_insert_with(|| self.macro_economy.reorder_cash(&bid.destination.pool.stock));
            let staple = staples.entry((bid.destination.pool.unit.clone(), crate::formal_macro::staple_good(&bid.good)))
                .or_insert_with(|| self.macro_economy.staple_trade_budget(&bid.destination.pool.unit, &bid.good, &self.ledger));
            let budget = (*fees).saturating_add(*remaining).saturating_add(*staple).min(MAX_AMOUNT);
            if *cash < 1. || budget <= 0 { continue; }
            let Some(path) = bid.stock_route(self, &mut routes, 1) else { continue };
            let path=self.upgraded_ore_route(&bid.good,&path).map(Arc::new).unwrap_or(path);
            let (mass, _, _) = self.macro_economy.center_terms(&bid.good).expect("freight bid");
            let foreign = bid.destination.pool.unit != bid.origin.pool.unit;
            let drawer = imports.entry(bid.destination.pool.unit.clone())
                .or_insert_with(|| self.macro_economy.discretionary_import_budget(&bid.destination.pool.unit));
            let separate = if foreign { *drawer } else { MAX_AMOUNT };
            let limit = LotLimit { mass, amount, ask: bid.ask, capital: *cash, budget, separate, whole_units: false };
            let rate = if foreign { self.transport.marine_cover_bp(&path.route) } else { 0 };
            let duties = |value| bid.duties(value).saturating_add(crate::formal_macro::marine_premium(rate,value));
            let quoted = if compare_loads {
                // Quote the next shift against its actual departure day. A
                // narrow cheap path may not carry even the existing surplus.
                let window = DeliveryWindow { cutoff: self.spot_cutoff(), ordinary: bid.need - incoming };
                let quote_load = |world: &InitialWorld, path: &BulkRoute, full: &mut bool| -> io::Result<Option<Lot>> {
                    let mut sized = limit;
                    if let Some(call) = refinery_call.as_ref().filter(|call|
                        !call.lamps.arrival_replacement && !raj_oil::Lamps::domestic_path(world, path))
                    {
                        sized.amount = sized.amount.min(call.ordinary);
                        if sized.amount - spare < 0.001 { return Ok(None); }
                    }
                    loop {
                        let Some(lot) = bid.quote_path_at(world, &sized, path, full, window, next)?
                            else { return Ok(None) };
                        let Some(call) = &refinery_call else { return Ok(Some(lot)) };
                        let cap = call.delivered(next - MINUTES_PER_DAY, lot.plan.arrival_minute());
                        if lot.units <= cap { return Ok(Some(lot)); }
                        if cap - spare < 0.001 { return Ok(None); }
                        // A smaller load may make an earlier sailing. Reprice
                        // all fees and recheck arrival on the smaller booking.
                        sized.amount = cap;
                    }
                };
                let mut primary_full = false;
                let primary = quote_load(self, &path, &mut primary_full)?;
                let mut best = primary.filter(|lot| lot.units - spare >= 0.001);
                if mass.tonnes(amount.min(*cash / bid.ask)) > f64::from(path.ceiling) {
                    if let Some(wide) = bid.stock_route(self, &mut routes, path.ceiling.saturating_add(1)) {
                        let other = quote_load(self, &wide, &mut false)?;
                        if let Some(lot) = other.filter(|lot| lot.units - spare >= 0.001) {
                            let unit_cost = |q: &Lot| q.landed as f64 / q.units;
                            if best.as_ref().is_none_or(|old| unit_cost(&lot) < unit_cost(old)) {
                                best = Some(lot);
                            }
                        }
                    }
                }
                if best.is_none() && primary_full && industrial {
                    if let Some(rail) = oil_route::refinery_rail(self, &bid, &path, next) {
                        best = quote_load(self, &rail, &mut false)?.filter(|lot| lot.units - spare >= 0.001);
                    }
                }
                best
            } else {
                limit.quote_at(self, &path, next, duties)?
            };
            let Some(mut lot) = quoted else { continue };
            if let Some(window) = fuel_window.filter(|w| !w.admits(&lot)) {
                if window.ordinary < 0.001 { continue; }
                let reduced = LotLimit { amount: window.ordinary, ..limit };
                let Some(smaller) = reduced.quote_at(self,&path,next,duties)? else { continue };
                lot = smaller;
            }
            if lot.plan.arrival_minute() > self.spot_cutoff() && lot.units > bid.need - incoming { continue; }
            if lot.landed as f64 >= bid.bid * lot.units * saleable_at(self,&bid.origin.pool.stock,&bid.good, &lot.plan, next) { continue; }
            let commission = if let Some(charge) = &metal_charge {
                let Some((stock, fresh)) = charge.split(lot.units) else { continue };
                *offered_stock.entry(bid.source).or_default() += stock;
                fresh
            } else if let Some(charge) = coke_charge {
                let Some((stock, fresh)) = charge.split(lot.units) else { continue };
                *offered_stock.entry(bid.source).or_default() += stock;
                fresh
            } else if industrial {
                if lot.units - spare < 0.001 { continue; }
                *offered_stock.entry(bid.source).or_default() += spare;
                lot.units - spare
            } else {
                if metal_lots && matches!(bid.good.as_str(), "iron_ore" | "limestone") {
                    *offered_stock.entry(bid.source).or_default() += spare;
                }
                lot.units
            };
            if alternatives { assigned.insert(bid.target); }
            if self.economic_opening.industry_susu() && bid.good.as_str() == "natural_rubber" {
                rubber.prior(self, &bid);
            }
            if crate::formal_livelihood::counts_as_food(&bid.good) && inbound.meals.contains_key(&key.0) {
                *commissioned_meals.entry(key.0.clone()).or_default() += lot.units;
            }
            *cash -= lot.value as f64;
            if let Some(charge) = metal_charge {
                let origin = &bid.origin.pool.stock;
                let room = capital.entry(origin.clone()).or_insert_with(|| self.macro_economy.local[origin].producer_cash.floor());
                metal_calls.accept(charge, origin, commission, room);
            }
            let dedicated = lot.value.min(separate);
            if foreign { *drawer -= dedicated; }
            let preferred = (*staple).min(lot.landed - dedicated);
            *staple -= preferred;
            let shared = lot.landed - dedicated - preferred;
            let local = (shared - *fees).max(0).min(*remaining);
            *remaining -= local;
            *fees -= shared - local;
            let mut commission = commission;
            if machinery && upkeep > 0. {
                if let Some(row) = self.macro_economy.local.get_mut(&key.0).and_then(|n| n.repair_parts.as_deref_mut()) {
                    let routed = row.forward(&bid.origin.pool.stock, lot.units, ordinary_equipment);
                    commission -= routed;
                    if commission <= 1e-9 { continue; }
                }
            } else if bid.good.as_str()=="paper" {
                let destination=self.macro_economy.local.get_mut(&key.0).unwrap();
                destination.paper_forwarded.get_or_insert((day,0.)).1+=lot.units;
            } else if upkeep > 0. {
                if let Some(row) = self.macro_economy.local.get_mut(&key.0).and_then(|n| n.upkeep.as_deref_mut()) {
                    row.forward(&key.1, lot.units, upkeep);
                }
            }
            let seller = self.macro_economy.local.get_mut(&bid.origin.pool.stock).unwrap();
            let good = Arc::unwrap_or_clone(bid.good);
            if bid.shift_supply.is_some() { seller.net_restock.insert(good.clone()); }
            *seller.export_bids.entry(good).or_default() += commission;
        }
        if !rubber.extra.is_empty() {
            rubber.place(self, inputs, inbound, &mut capital, &mut budgets, &mut imports, &mut reorders, &mut routes)?;
        }
        if !parts.is_empty() {
            self.place_shop_orders(parts, inbound, &machines, &mut capital, &mut budgets,
                &mut imports, &mut reorders, &mut routes)?;
        }
        Ok(())
    }

    #[cfg(test)]
    fn dispatch_center_offers(&mut self, offers: Vec<Offer>) -> io::Result<Inbound> {
        let mut book = self.inbound_book();
        self.clear_offers(offers, &mut book)?;
        Ok(book.all)
    }

    fn clear_offers(&mut self, offers: Vec<Offer>, book: &mut InboundBook) -> io::Result<()> {
        let mut reserve = bunker_reserve::Reserve::default();
        self.clear_round(offers, book, &mut reserve)?;
        // End the first round before the coal round starts. The detailed
        // dispatch timers are subsets of auction_orders.
        super::step::mark("auction_reserve");
        if !book.quay_coal.is_empty() {
            let coal = reserve.offers(self, book);
            self.clear_round(coal, book, &mut reserve)?;
            super::step::mark("auction_reserve");
            book.quay_coal.clear();
        }
        Ok(())
    }

    fn clear_round(&mut self, mut offers: Vec<Offer>, book: &mut InboundBook,
        reserve: &mut bunker_reserve::Reserve) -> io::Result<()> {
        #[cfg(test)] super::step::settlement_tests::count(2, offers.len());
        let carriers = self.bulk_carriers();
        // A catchment and its fallback station share the same stock and incoming cargo.
        let cutoff = self.spot_cutoff();
        let quay = if self.economic_opening.industry_susu() && book.quay_coal.is_empty() {
            self.susu_offers(book)?
        } else { Vec::new() };
        let aden = self.aden_offers(book);
        let InboundBook { all: ordered, soon, paper, upkeep, rail_due, bunkers, paid_rubber, paid_lamps, .. } = book;
        let (stocks, mut pairs) = offers.iter().fold((0, 0), |(stocks, pairs), o|
            (stocks.max(o.source.max(o.target) + 1), pairs.max(o.pair + 1)));
        // A closed departure window cannot be reused across different
        // loading times. Cash, stock and line reservations are still shared.
        let oil_trade = self.economic_opening.donbas_rail();
        if oil_trade {
            let mut oil_paths = BTreeMap::new();
            for offer in offers.iter_mut().filter(|o| o.good.as_str() == "kerosene") {
                offer.pair = *oil_paths.entry(offer.pair).or_insert_with(|| {
                    pairs += 1;
                    pairs - 1
                });
            }
        }
        let chemical_lots = self.economic_opening.industry_chemical_lots();
        let compare_routes = |candidate: &Candidate, offer: &Offer| {
            candidate.spot || oil_trade && offer.good.as_str() == "kerosene"
                || chemical_lots && offer.good.as_str() == "industrial_chemicals"
        };
        let mut used = vec![0.; stocks];
        // This round only. A prior voyage that actually unloaded may be
        // forwarded, and a failed or merely advertised sale has no effect.
        let mut raj_storage_bought = BTreeSet::new();
        let mut raj_routes = BTreeSet::new();
        let mut incoming = vec![0.; used.len()];
        let mut near = vec![0.; used.len()];
        // Same stock indices as used/incoming. These are snapshots of the live
        // books, refreshed from the authoritative posting after every sale.
        let n = self.macro_economy.local.len();
        let mut inventory = vec![None; used.len()];
        let mut capital: Vec<_> = self.macro_economy.local.values().map(|m| m.producer_cash.floor()).collect();
        let mut targets = vec![None; used.len()];
        let mut queue = Vec::with_capacity(offers.len());
        let mut lamp_storage = Vec::new();
        let mut retries = Vec::new();
        let mut economic = Vec::new();
        // The heap compares (spot, netback, lower ask, original index),
        // equivalent to stable sorting all offers by ask before insertion.
        super::step::mark("prepare_auction");
        for (index, offer) in offers.iter().enumerate() {
            inventory[offer.source].get_or_insert_with(||
                self.macro_economy.local[&offer.origin.pool.stock].bulk_inventory(&offer.good));
            let (spot_target, stock, raj_cap) = *targets[offer.target].get_or_insert_with(|| {
                let buyer = &self.macro_economy.local[&offer.destination.pool.stock];
                let key = (offer.destination.pool.stock.clone(), offer.good.as_ref().clone());
                incoming[offer.target] = ordered.get(&key).copied().unwrap_or_default();
                near[offer.target] = soon.get(&key).copied().unwrap_or_default();
                let lamps = self.raj_lamps(buyer, &offer.good);
                let spot = lamps.as_ref().map_or_else(
                    || SPOT_DAYS * buyer.funded_daily_orders(&offer.good), |oil| oil.purchase(SPOT_DAYS));
                let stock = buyer.bulk_inventory(&offer.good);
                let cap = lamps.filter(|_| self.economic_opening.industry_raj_oil_trade()).and_then(|oil| {
                    let (_, days, _) = self.macro_economy.center_terms(&offer.good)?;
                    let target = oil.target(days, buyer.public_flows(&offer.good).1);
                    let outside = book.raj_outside.get(&key.0).copied().unwrap_or_default();
                    let unavailable = book.raj_unavailable_soon.get(&key.0).copied().unwrap_or_default();
                    // Only the auction's temporary coverage is reduced. The
                    // underlying booking still owns its place in both books.
                    near[offer.target] = (near[offer.target] - unavailable).max(0.);
                    Some(target - stock + outside)
                });
                (spot, stock, cap)
            });
            let due = incoming[offer.target];
            // Even a fractional tonne pays for at least one slot. The
            // reverse search minimizes fare across *all* open paths, so
            // neither a wider route nor a shorter lot can beat this floor.
            let timely = near[offer.target];
            let planned_paper = offer.good.as_str()=="paper" && paper.contains_key(&offer.destination.pool.stock)
                || rail_due.get(&offer.destination.pool.stock).is_some_and(|m| m.contains_key(offer.good.as_str()))
                || upkeep.get(&offer.destination.pool.stock).is_some_and(|m| m.contains_key(offer.good.as_str()));
            let baseline = offer.baseline.min(offer.need);
            let immediate = if !book.quay_coal.is_empty() || offer.fallback.is_some() { 0. }
                else if offer.aggregate && !planned_paper { baseline } else { (spot_target - stock).min(baseline) };
            let immediate = raj_cap.map_or(immediate, |room| immediate.min(room - due + timely).max(0.));
            if !offer.can_cover_fare(offer.supply.min(uncovered(offer.need, immediate, due, timely))) { continue; }
            let net = offer.ask + offer.margin;
            let fast = offer.minutes <= (SPOT_DAYS * MINUTES_PER_DAY as f64) as u64;
            if immediate > timely && (fast || due == timely) {
                queue.push(Candidate { index, ask: offer.ask, net, need: immediate, spot: true });
            }
            if offer.need > due && (offer.need > immediate || timely < due) {
                let candidate = Candidate { index, ask: offer.ask, net, need: offer.need, spot: false };
                if offer.raj_storage && book.quay_coal.is_empty() && self.lamp_port(&offer.destination.pool.unit) {
                    lamp_storage.push(candidate);
                } else if offer.steel_request.is_some() { economic.push(candidate); }
                else if offer.fallback.is_some() { retries.push(candidate); } else { queue.push(candidate); }
            }
        }
        // Freeze the plan against one pre-auction balance, once per
        // destination and good. No payment, supplier receipt, re-quote or
        // stock change can raise a sibling's allowance during this auction.
        let day = self.clock.current_day();
        // The warehouse/product index already identifies one buyer, even
        // when several origins or delivery windows compete for that buyer.
        // Use it directly on the hot quote path. Only the per-target plan
        // enters the ordered allocator, preserving its rounding/tie order.
        let mut buyers: Vec<Option<DailyBuyer>> = (0..stocks).map(|_| None).collect();
        for candidate in &queue {
            let o = &offers[candidate.index];
            let d = &o.destination.pool;
            let covered = if candidate.spot { near[o.target] } else { incoming[o.target] };
            let requested = ((candidate.need - covered) * o.bid).ceil() as i64;
            buyers[o.target].get_or_insert_with(|| DailyBuyer::request(day, &d.unit, &d.stock, &o.good))
                .consider(requested, o.origin.pool.unit != d.unit);
        }
        let mut plan = buyers.iter_mut().enumerate()
            .filter_map(|(target, slot)| slot.take().map(|buyer| (target, buyer))).collect::<BTreeMap<_,_>>();
        for entry in &quay {entry.request(day,&mut plan);}
        for entry in &aden { entry.request(day, &mut plan); }
        let gathering = self.economic_opening.industrial_feeders() && book.quay_coal.is_empty();
        if book.quay_coal.is_empty() {
            self.macro_economy.approve_buyers(day, &mut plan, &self.ledger);
            // A pure long-horizon oil request cannot dilute a current invoice.
            // Keep one voucher per shelf. Freeze its allowance before any sale.
            if !lamp_storage.is_empty() {
                let mut extra = BTreeMap::new();
                for candidate in &lamp_storage {
                    let o = &offers[candidate.index];
                    if plan.contains_key(&o.target) { continue; }
                    let d = &o.destination.pool;
                    let requested = ((candidate.need - incoming[o.target]) * o.bid).ceil() as i64;
                    extra.entry(o.target).or_insert_with(|| DailyBuyer::request(day, &d.unit, &d.stock, &o.good))
                        .consider(requested, o.origin.pool.unit != d.unit);
                }
                let room = self.macro_economy.unassigned_coal_room(&self.ledger, &plan);
                crate::formal_macro::MacroEconomy::approve_coal_buyers(day, &mut extra, &room);
                plan.append(&mut extra);
            }
            if gathering {
                reserve.freeze(self, &plan);
            }
        } else {
            reserve.approve(day, &mut plan);
        }
        if let Some(&index)=plan.keys().next_back().filter(|&&i|i>=buyers.len()) {
            buyers.resize_with(index+1,||None);
        }
        for (target, buyer) in plan { buyers[target] = Some(buyer); }
        queue.par_sort_unstable();
        let mut summary = crate::runtime_perf::auction_summary_enabled().then(|| crate::runtime_perf::AuctionSummary {
            initial_candidates: (queue.len() + retries.len() + economic.len() + lamp_storage.len()) as u64, ..Default::default()
        });
        let mut queue = Auction { initial: queue, revised: BinaryHeap::new() };
        super::step::mark("priorities");
        let mut paths = vec![DispatchPath::default(); pairs];
        let mut routes = BunkerRoutes::default();
        let mut budgets = vec![None; self.macro_economy.local.len()];
        // Prepare primary quotes against one calendar. Merge repriced candidates
        // back into the live heap before taking the next item in the window.
        let mut phases = [std::time::Duration::ZERO; 4];
        let mut rail = Vec::new();
        let mut blocked = Vec::new();
        let mut detours = steel::Detours::default();
        let mut oil_rail = oil_route::RailQuotes::default();
        let oil_retry = self.economic_opening.industry_oil_route();
        let mut pending = Vec::with_capacity(4096);
        let mut station_pairs = Vec::with_capacity(4096);
        while queue.peek().is_some() || !retries.is_empty() || !rail.is_empty()
            || !blocked.is_empty() || !economic.is_empty() || !lamp_storage.is_empty() {
            if queue.peek().is_none() && retries.is_empty() && rail.is_empty() && blocked.is_empty()
                && economic.is_empty() && !lamp_storage.is_empty() {
                queue.initial = std::mem::take(&mut lamp_storage);
                queue.initial.sort_unstable();
            }
            if queue.peek().is_none() {
                // All existing lots, including their alternative routes, clear
                // before a larger single-slot steel purchase may use the balance.
                if retries.is_empty() && rail.is_empty() && blocked.is_empty() {
                    retries = std::mem::take(&mut economic);
                }
                let secondary = retries.is_empty();
                let last = secondary && rail.is_empty();
                let (candidates, next) = if last { (std::mem::take(&mut blocked), &mut rail) }
                    else if secondary { (std::mem::take(&mut rail), &mut blocked) }
                    else { (std::mem::take(&mut retries), &mut rail) };
                queue.initial = self.prepare_restarts(candidates, &mut offers,
                    &incoming, &used, &mut buyers, reserve, &mut paths, &mut routes, secondary, last, next, &mut detours)?;
                if queue.initial.is_empty() { continue; }
                queue.initial.sort_unstable();
            }
            let start = std::time::Instant::now();
            super::step::checkpoint()?;
            let mut batch = Vec::with_capacity(4096);
            station_pairs.clear();
            for _ in 0..4096 {
                let Some(candidate) = queue.pop() else { break };
                if let Some(s) = &mut summary { s.dequeued += 1; }
                let offer = &offers[candidate.index];
                let covered = if candidate.spot { near[offer.target] } else { incoming[offer.target] };
                if offer.fallback.is_some_and(|open| offer.need - covered < open) { continue; }
                let amount = (offer.supply - used[offer.source]).min(candidate.need - covered);
                let viable = offer.can_cover_fare(amount);
                if viable && !paths[offer.pair].full && paths[offer.pair].primary.is_none() {
                    station_pairs.push((offer.origin.station, offer.destination.station, offer.modes));
                }
                pending.push((candidate, amount, viable));
            }
            // Path discovery does not consume stock, fuel, funds or capacity.
            // Process failures and every mutable quote in the exact queue order.
            super::step::observe_probe(super::step::Probe::Station,
                || self.transport.prepare_station_quotes(&station_pairs));
            for (candidate, amount, viable) in pending.drain(..) {
                let offer = &offers[candidate.index];
                let path = &mut paths[offer.pair];
                if gathering && path.full && path.primary.is_none() {
                    reserve.failed(candidate.index, offer);
                }
                if !viable || (path.full && (!compare_routes(&candidate, offer) || path.wider_full)
                    && !oil_rail.available(oil_retry, offer, path)) {
                    if let Some(s) = &mut summary { s.early_exits += 1; }
                    continue;
                }
                if path.primary.is_none() {
                    path.primary = offer.stock_route(self, &mut routes, 1);
                    if path.primary.is_none() {
                        if gathering { reserve.failed(candidate.index, offer); }
                        path.full = true; path.wider_full = true; continue;
                    }
                }
                let budget = *budgets[offer.destination.budget_index]
                    .get_or_insert_with(|| self.macro_economy.trade_budget(&offer.destination.pool.unit, &self.ledger));
                batch.push((candidate, amount, budget));
            }
            // Collect distinct origin/load keys before price changes. Only
            // topology is shared. Recheck the live timetable in auction order.
            phases[0] += start.elapsed();
            let start = std::time::Instant::now();
            let limits: Vec<_> = batch.par_iter().with_min_len(32).map(|(candidate, amount, budget)| {
                let offer = &offers[candidate.index];
                offer.limit(self, inventory[offer.source].unwrap(), capital[offer.target % n], *amount, *budget, buyers[offer.target].as_ref().expect("queued buyer"))
            }).collect();
            let wide: Vec<_> = batch.par_iter().zip(&limits).with_min_len(32).filter_map(|((candidate, ..), limit)| {
                let offer = &offers[candidate.index];
                if !compare_routes(candidate, offer) { return None; }
                let path = &paths[offer.pair];
                if path.wider_full || path.wider.is_some() { return None; }
                let route = path.primary.as_ref()?;
                let limit = limit.as_ref()?;
                if limit.mass.tonnes(limit.amount.min(limit.capital / limit.ask)) <= f64::from(route.ceiling) {
                    return None;
                }
                Some((candidate.index, (offer.origin.station, route.ceiling.saturating_add(1))))
            }).collect();
            self.transport.prepare_bulk_trees(&wide.iter().map(|&(_, key)| key).collect::<Vec<_>>());
            for (index, (_, load)) in wide {
                let offer = &offers[index];
                let path = &mut paths[offer.pair];
                if !path.wider_full && path.wider.is_none() {
                    path.wider = offer.stock_route(self, &mut routes, load);
                    path.wider_full = path.wider.is_none();
                }
            }
            super::step::checkpoint()?;
            phases[1] += start.elapsed();
            let start = std::time::Instant::now();
            let quotes: Vec<_> = batch.par_iter().zip(&limits).with_min_len(32).map(|((candidate, ..), limit)| {
                let offer = &offers[candidate.index];
                let path = &paths[offer.pair];
                let (Some(route), Some(limit)) = (path.primary.as_ref(), limit.as_ref()) else {
                    return BatchQuote::Unavailable;
                };
                let compare = compare_routes(candidate, offer) &&
                    limit.mass.tonnes(limit.amount.min(limit.capital / limit.ask)) > f64::from(route.ceiling);
                if compare && !path.wider_full && path.wider.is_none() { return BatchQuote::Unavailable; }
                #[cfg(test)] super::step::settlement_tests::worker(2);
                let wider = path.wider.as_deref().filter(|_| compare);
                // Distinct sea routes can share a bunker quay. The auction must
                // re-quote even when neither the buyer nor a line was touched.
                let has_sea = |p: &BulkRoute| p.route.legs.iter()
                    .any(|leg| leg.mode == crate::transport::TransportMode::Shipping);
                if has_sea(route) || wider.is_some_and(has_sea) { return BatchQuote::Requote; }
                let (mut full, mut wider_full) = (path.full, path.wider_full);
                let window = bunkers.window(offer,targets[offer.target].unwrap().1,incoming[offer.target],cutoff,candidate.spot);
                let lot = offer.quote_routes(self, limit, route, &mut full, wider, &mut wider_full, window);
                // Only the serial auction may look up a new itinerary after
                // the ordinary one-slot departure actually failed.
                if full && matches!(&lot, Ok(None)) && oil_rail.available(oil_retry, offer, path) {
                    return BatchQuote::Requote;
                }
                BatchQuote::Priced { lot, full, wider_full, compare }
            }).collect();
            phases[2] += start.elapsed();
            let start = std::time::Instant::now();
            let mut touched = vec![false; budgets.len()];
            let mut sold = vec![false; used.len()];
            let mut occupied = vec![false; self.transport.line_count()];
            let mut pending = batch.into_iter().zip(quotes).peekable();
            while let Some(((next, ..), _)) = pending.peek() {
                let (mut candidate, prepared, from_heap) = if queue.peek().is_some_and(|top| top > next) {
                    let candidate = queue.pop().unwrap();
                    if let Some(s) = &mut summary { s.dequeued += 1; }
                    (candidate, BatchQuote::Requote, true)
                } else {
                    let ((candidate, ..), prepared) = pending.next().unwrap();
                    // An absent route stays absent for the clearing. A failed
                    // lot limit can improve only if the buyer receives cash.
                    let offer = &offers[candidate.index];
                    if matches!(prepared, BatchQuote::Unavailable) && !touched[offer.destination.budget_index] {
                        if let Some(s) = &mut summary { s.early_exits += 1; }
                        continue;
                    }
                    (candidate, prepared, false)
                };
                let offer = &offers[candidate.index];
                // Stock indices include the good. Never sell back to the
                // same counterparty. A third market's funded shortage or
                // industrial order can draw only the original offer less
                // prior sales; incoming cargo never augments that offer.
                let port_storage = offer.raj_storage && self.lamp_port(&offer.destination.pool.unit);
                let raj_oil = self.economic_opening.industry_raj_lamp_budget()
                    && offer.good.as_str() == "kerosene"
                    && (offer.origin.pool.unit == "cshapes_gw_750"
                        || offer.destination.pool.unit == "cshapes_gw_750"
                        || self.lamp_port(&offer.origin.pool.unit) || self.lamp_port(&offer.destination.pool.unit));
                if raj_oil && (raj_routes.contains(&(offer.target, offer.source))
                    || offer.raj_storage && !port_storage && used[offer.target] > 0.)
                { continue; }
                // The snapshot already deducted physical stock. Offset sales
                // against the distant request once, even on a requeued quote.
                // Incoming includes signed voyages and today's net arrivals.
                let prepared = if port_storage && !candidate.spot && used[offer.target] > 0. {
                    candidate.need = candidate.need.min(offer.need - used[offer.target]);
                    if candidate.need - incoming[offer.target] < 0.001 { continue; }
                    BatchQuote::Requote
                } else { prepared };
                if candidate.spot {
                    if let Some(room) = targets[offer.target].unwrap().2 {
                        // A distant purchase may have filled part of the
                        // horizon since the parallel snapshot was taken.
                        let cap = room - incoming[offer.target] + near[offer.target];
                        if cap - near[offer.target] < 0.001 { continue; }
                        candidate.need = candidate.need.min(cap);
                    }
                }
                let prepared = if raj_oil && !candidate.spot && raj_storage_bought.contains(&offer.source)
                    && offer.weekly_limit.is_some_and(|q| q < candidate.need) {
                    candidate.need = offer.weekly_limit.unwrap();
                    if candidate.need - incoming[offer.target] < 0.001 { continue; }
                    BatchQuote::Requote
                } else { prepared };
                if offer.fallback.is_some_and(|open| offer.need - incoming[offer.target] < open) { continue; }
                let path = &mut paths[offer.pair];
                if path.full && (!compare_routes(&candidate, offer) || path.wider_full)
                    && !oil_rail.available(oil_retry, offer, path) {
                    if let Some(s) = &mut summary { s.early_exits += 1; }
                    continue;
                }
                let clean = |p: &BulkRoute| p.lines.iter().all(|&i| !occupied[i]);
                let result = match prepared {
                    BatchQuote::Priced { lot, full, wider_full, compare }
                        if !sold[offer.source] && !touched[offer.destination.budget_index]
                            && clean(path.primary.as_ref().unwrap())
                            && (!compare || path.wider.as_deref().is_none_or(clean)) => {
                        if let Some(s) = &mut summary { s.adopted += 1; }
                        path.full |= full;
                        path.wider_full |= wider_full;
                        lot?
                    }
                    original => {
                        if let Some(s) = &mut summary {
                            s.recomputed += 1;
                            match original {
                                BatchQuote::Requote if from_heap => s.recompute_heap += 1,
                                BatchQuote::Requote => s.recompute_sea += 1,
                                BatchQuote::Unavailable => s.recompute_budget += 1,
                                BatchQuote::Priced { .. } => s.recompute_stale += 1,
                            }
                        }
                        let covered = if candidate.spot { near[offer.target] } else { incoming[offer.target] };
                        let amount = (offer.supply - used[offer.source]).min(candidate.need - covered);
                        let budget = *budgets[offer.destination.budget_index]
                            .get_or_insert_with(|| self.macro_economy.trade_budget(&offer.destination.pool.unit, &self.ledger));
                        let Some(limit) = offer.limit(self, inventory[offer.source].unwrap(), capital[offer.target % n], amount, budget, buyers[offer.target].as_ref().expect("queued buyer")) else { continue };
                        let window = bunkers.window(offer,targets[offer.target].unwrap().1,incoming[offer.target],cutoff,candidate.spot);
                        let started = summary.as_mut().map(|s| {
                            s.quote_stock_calls += 1;
                            std::time::Instant::now()
                        });
                        let mut result = offer.quote_stock(self, limit, compare_routes(&candidate, offer), path, window, &mut routes)?;
                        if result.is_none() && path.full && oil_rail.available(oil_retry, offer, path) {
                            // Spot coverage excludes slow arrivals. A single factory
                            // batch, however, cannot order the same cargo twice.
                            let mut retry = limit;
                            if let Some(gap) = offer.rail_gap {
                                retry.amount = retry.amount.min(gap - incoming[offer.target]);
                            }
                            let ore = offer.good.as_str() == "iron_ore";
                            let source = &offer.origin.pool.stock;
                            let day = self.clock.current_day();
                            if ore && self.clock.snapshot().total_minutes % MINUTES_PER_DAY != 0 {
                                // Only the closing auction can pass an unloaded
                                // cart's receipt to the outgoing rail carriage.
                                retry.amount = 0.;
                            } else if ore {
                                let kg = self.macro_economy.kryvyi_rail_kg(source, day, None);
                                retry.amount = retry.amount.min(kg as f64 / 1000.);
                            }
                            if retry.amount >= 0.001 {
                                result = oil_rail.quote(self, offer, path, retry, window)?
                                    .filter(|lot| !ore || self.macro_economy.kryvyi_rail_kg(source, day, Some(lot.units)) > 0);
                            }
                        }
                        if let (Some(started), Some(s)) = (started, &mut summary) {
                            s.quote_stock_time += started.elapsed();
                        }
                        result
                    }
                };
                #[cfg(test)] super::step::settlement_tests::count(3, 1);
                let Some(Lot { units, value, landed, plan, meeting }) = result else { continue };
                if offer.steel_request.as_ref().is_some_and(|r|
                    !r.accepts(offer.need - incoming[offer.target], units, landed, &self.ledger)) { continue; }
                // DeliveryWindow already capped the quote. A stale prepared
                // lot must never silently disappear after a clearing change.
                let eta = plan.arrival_minute();
                let timely = eta <= cutoff;
                if !timely && units > offer.need - incoming[offer.target] {
                    return Err(crate::formal_save::invalid("stale delivery window at dispatch"));
                }
                let yield_ratio = saleable_at(self,&offer.origin.pool.stock,&offer.good, &plan, self.clock.snapshot().total_minutes);
                if yield_ratio<=0. || offer.bid*yield_ratio*units <= landed as f64 {continue;}
                candidate.net = offer.bid * yield_ratio - (landed - value) as f64 / units;
                if queue.peek().is_some_and(|next| next > &candidate)
                    || pending.peek().is_some_and(|((next, ..), _)| next > &candidate) {
                    queue.revised.push(candidate);
                    if let Some(s) = &mut summary { s.requeued += 1; }
                    continue;
                }
                if !book.quay_coal.is_empty() &&
                    !reserve.allow_coal(self, offer, &plan, units, bunkers) { continue; }
                sold[offer.source] = true;
                touched[offer.origin.budget_index] = true;
                touched[offer.destination.budget_index] = true;
                for path in path.primary.iter().chain(path.wider.iter()).chain(oil_rail.route(offer)) {
                    if std::ptr::eq(path.route.as_ref(), plan.route()) {
                        for &i in &path.lines { occupied[i] = true; }
                    }
                }
                #[cfg(test)] super::step::settlement_tests::count(4, 1);
                let plan = assign_carrier(plan, &carriers);
                let origin = &offer.origin.pool.unit;
                let receiver = &offer.destination.pool.unit;
                let centers = (!offer.aggregate).then(|| [offer.origin.place.clone(), offer.destination.place.clone()]);
                let duties = offer.assess_duties(value);
                let rate = if origin != receiver { self.transport.marine_cover_bp(plan.route()) } else { 0 };
                let premium = crate::formal_macro::marine_premium(rate, value);
                if crate::formal_ledger::Ledger::import_quote_total(&duties)? != landed - value - plan.fare_centimes() - premium {
                    return Err(crate::formal_save::invalid("customs terms changed during quote"));
                }
                let cargo = Cargo { origin, receiver, commodity: &offer.good, units, centers,
                    stock_markets: (!offer.aggregate).then(|| [offer.origin.pool.stock.clone(), offer.destination.pool.stock.clone()]) };
                let started = summary.as_ref().map(|_| std::time::Instant::now());
                self.macro_economy.dispatch_order(cargo, plan, SettlementMode::OpenMarket, value,
                    &mut self.transport, self.finance.trade_ledger(&mut self.ledger)?, self.clock.snapshot().total_minutes,
                    Some(duties), buyers[offer.target].as_mut())?;
                self.note_rail_dispatch(meeting);
                if let (Some(started), Some(s)) = (started, &mut summary) {
                    s.dispatch_order_time += started.elapsed();
                    s.dispatched += 1;
                }
                budgets[offer.destination.budget_index] = None;
                budgets[offer.origin.budget_index] = None;
                let seller = &self.macro_economy.local[&offer.origin.pool.stock];
                inventory[offer.source] = Some(seller.bulk_inventory(&offer.good));
                capital[offer.source % n] = seller.producer_cash.floor();
                capital[offer.target % n] = self.macro_economy.local[&offer.destination.pool.stock].producer_cash.floor();
                used[offer.source] += units;
                if raj_oil { raj_routes.insert((offer.source, offer.target)); }
                if offer.raj_storage { raj_storage_bought.insert(offer.target); }
                let expected = units * yield_ratio;
                if self.economic_opening.industry_lamp_transit() && !offer.aggregate
                    && offer.good.as_str() == "kerosene" && value > 0 {
                    paid_lamps.entry(offer.destination.pool.stock.clone()).or_default().push((eta, expected));
                }
                if self.economic_opening.industry_rubber_transit() && !offer.aggregate
                    && offer.good.as_str() == "natural_rubber" && value > 0 {
                    *paid_rubber.entry(offer.destination.pool.stock.clone()).or_default() += expected;
                }
                if matches!(offer.good.as_str(), "steel" | "natural_rubber") {
                    if let Some(row) = self.macro_economy.input_inquiries.get_mut(&offer.destination.pool.stock)
                        .and_then(|rows| rows.get_mut(offer.good.as_str())) {
                        row.dispatched += units;
                    }
                }
                incoming[offer.target] += expected;
                let key = (offer.destination.pool.stock.clone(), offer.good.as_ref().clone());
                if timely {
                    near[offer.target] += expected;
                    *soon.entry(key.clone()).or_default() += expected;
                }
                ordered.insert(key, incoming[offer.target]);
            }
            phases[3] += start.elapsed();
        }
        super::step::mark("auction_orders");
        for entry in quay {self.susu_dispatch(entry,book,&mut buyers)?;}
        if !aden.is_empty() { self.aden_dispatch(aden, reserve, &mut buyers)?; }
        if gathering {
            // Failed sea quotations are reviewed again for bunker purchases.
            // Pass the final net request; collect deducts incoming separately.
            if self.economic_opening.industry_lamp_ports() {
                for offer in &mut offers {
                    if !offer.raj_storage || !self.lamp_port(&offer.destination.pool.unit) { continue; }
                    offer.need = if raj_routes.contains(&(offer.target, offer.source))
                        || raj_storage_bought.contains(&offer.source) {
                        0.
                    } else { (offer.need - used[offer.target]).max(0.) };
                    offer.baseline = offer.baseline.min(offer.need);
                }
            }
            reserve.collect(self, book, &offers, &mut buyers, &used)?;
        }
        for (label, elapsed) in ["dispatch_primary", "dispatch_wider", "quote_routes", "commit_auction"].into_iter().zip(phases) {
            crate::runtime_perf::stage(self.clock.snapshot().total_minutes - 15, label, elapsed);
        }
        #[cfg(test)]
        eprintln!("auction day={} primary/wider/quote/commit_ms={:.3?}", self.clock.current_day(),
            phases.map(|d| d.as_secs_f64() * 1000.));
        if let Some(summary) = summary {
            crate::runtime_perf::auction_summary(self.clock.snapshot().total_minutes - 15, summary);
        }
        Ok(())
    }

    #[cfg(test)]
    fn dispatch_shortages(&mut self, policy: &TradePolicy, center_units: &BTreeSet<String>,
        inbound: &mut Inbound) -> io::Result<()> {
        let mut offers = Vec::new();
        self.aggregate_offers(policy, center_units, &self.inbound_book(), &mut offers);
        *inbound = self.dispatch_center_offers(offers)?;
        Ok(())
    }

    fn aggregate_offers(&self, policy: &TradePolicy, center_units: &BTreeSet<String>,
        book: &InboundBook, offers: &mut Vec<Offer>) {
        let inbound=&book.soon;
        let indices = self.stock_indices();
        let stations: BTreeMap<_, _> = self.macro_economy.markets().iter().filter_map(|(unit, market)| {
            let place = self.transport.network().area_node(unit)?;
            let terminal = Arc::new(Endpoint {
                budget_index: indices[market.id.as_str()], station: self.transport.freight_station(place)?,
                pool: BackgroundPool { stock: market.id.clone(), unit: unit.clone() }, place: place.into(),
                customs: self.customs_endpoint(unit, ""),
            });
            Some((unit, (terminal, self.transport.freight_station(place)?)))
        }).collect();
        let mut sellers = BTreeMap::<&str, Vec<_>>::new();
        for (&unit, (origin, station)) in &stations {
            let node = &self.macro_economy.local[&origin.pool.stock];
            for (id, stock) in &node.goods {
                let mut supply = self.distribution_surplus(unit, id);
                if id=="paper" { supply-=book.paper.get(&origin.pool.stock).copied().unwrap_or_default(); }
                supply -= book.upkeep_lot(&origin.pool.stock, id);
                supply -= book.rail_lot(&origin.pool.stock, id);
                supply = supply.min(stock.inventory - book.bunkers.target(&origin.pool.stock,id));
                if supply < 0.001 { continue; }
                let posted = stock.unit_price();
                let ask = if self.macro_economy.last_settlement_hour() > 0 {
                    self.macro_economy.surplus_input_ask(&origin.pool.stock, id, posted, supply)
                } else { posted };
                sellers.entry(id).or_default().push((origin, *station, supply, ask));
            }
        }
        let n = indices.len();
        let first = offers.iter().map(|o| o.pair + 1).max().unwrap_or_default();
        let machines = self.macro_economy.capital_bids(&self.ledger);
        for (&unit, (destination, station)) in &stations {
            let target = &destination.pool.stock;
            if (self.macro_economy.trade_budget(unit, &self.ledger) == 0
                && self.macro_economy.reorder_cash(target) == 0
                && self.macro_economy.any_staple_budget(unit, &self.ledger) == 0)
                || self.macro_economy.local[target].producer_cash < 1. { continue; }
            // The ordinary fallback uses only nearby arrivals. A capital
            // plan also waits for its distant shipment rather than reordering.
            let mut lots = machines.get(target).copied().unwrap_or_default() + book.upkeep_lot(target, "machinery");
            if lots > 0. {
                let key = (target.clone(), "machinery".to_owned());
                let total = book.all.get(&key).copied().unwrap_or_default();
                lots = (lots - (total - inbound.get(&key).copied().unwrap_or_default()).max(0.)).max(0.);
            }
            let paper=book.paper.get(target).copied().unwrap_or_default();
            let mut combined;
            let sessions = if let Some(rail) = book.rail_due.get(target) {
                combined = book.upkeep.get(target).cloned().unwrap_or_default();
                // Keep the full kit in the baseline. clear_offers deducts
                // distant arrivals once, outside the immediate daily window.
                for (good, &amount) in rail {
                    *combined.entry(good.clone()).or_default() += amount;
                }
                Some(&combined)
            } else { book.upkeep.get(target) };
            let mut shortages = self.macro_economy.aggregate_shortages(unit, inbound, lots, paper, sessions);
            let buyer = &self.macro_economy.local[target];
            if let Some(oil) = self.raj_lamps(buyer, "kerosene") {
                let good = "kerosene";
                shortages.retain(|row| row.0 != good);
                if let Some((mass, _, liquidity)) = self.macro_economy.freight_terms(good) {
                    let due = (inbound.get(&(target.clone(), good.into())).copied().unwrap_or_default()
                        - book.raj_unavailable_soon.get(target).copied().unwrap_or_default()).max(0.);
                    let remaining = (oil.purchase(SPOT_DAYS) - buyer.bulk_inventory(good)).min(liquidity) - due;
                    if remaining >= 0.001 {
                        let at = shortages.partition_point(|row| row.1 <= remaining);
                        shortages.insert(at, (good.into(), remaining, mass));
                    }
                }
            }
            if let Some(fuels) = book.bunkers.0.get(target) {
                for good in fuels.keys() {
                    if shortages.iter().any(|row| &row.0 == good) { continue; }
                    if let Some((mass,_,_)) = self.macro_economy.freight_terms(good) {
                        shortages.push((good.clone(),0.,mass));
                    }
                }
            }
            for (good, remaining, mass) in shortages {
                let Some(origins) = sellers.get(good.as_str()) else { continue };
                let shelf = self.macro_economy.local[target].goods[&good];
                let bid = shelf.unit_price();
                let baseline = if remaining > 0. {
                    let unavailable = if good == "kerosene" {
                        book.raj_unavailable_soon.get(target).copied().unwrap_or_default()
                    } else { 0. };
                    remaining + (inbound.get(&(target.clone(), good.clone())).copied().unwrap_or_default() - unavailable).max(0.)
                } else { 0. };
                let fuel = book.bunkers.target(target,&good) - shelf.inventory;
                let need = if fuel > baseline { fuel.min(self.macro_economy.freight_terms(&good).unwrap().2) } else { baseline };
                if need < 0.001 { continue; }
                let offset = self.macro_economy.commodity_index(&good).unwrap() * n;
                for &(origin, source, supply, ask) in origins {
                    if origin.pool.unit == *unit || ask >= bid
                        || center_units.contains(unit) && center_units.contains(&origin.pool.unit) { continue; }
                    let Some(modes) = policy.modes_for_good(&origin.pool.unit, unit, None, &good) else { continue };
                    let Some(rate) = self.transport.freight_rates_from(source, *station, modes, false)[source] else { continue };
                    let margin = bid - ask - rate.fare as f64 * mass.tonnes(1.);
                    if margin <= 0. { continue; }
                    let a = indices[origin.pool.stock.as_str()];
                    let b = indices[target.as_str()];
                    let schedule = policy.treaty_duty_schedule(&origin.customs, &destination.customs, false, Some(&good)).map(Arc::new);
                    let duty_bp = if schedule.is_some() { None }
                        else { destination.customs.uniform_rate(&origin.customs, false) };
                    offers.push(Offer {
                        raj_storage: false, weekly_limit: None, rail_gap: None,
                        baseline, shift_supply: None, fallback: None, steel_request: None,
                        source: offset + a, target: offset + b, pair: first + b * n + a,
                        aggregate: true, meal_ticks: None, origin: Arc::clone(origin), destination: Arc::clone(destination),
                        good: Arc::new(good.clone()), mass, modes, ask, bid, margin, supply, need,
                        duty_bp, treaty_duties: schedule,
                        fare_floor: rate.fare, minutes: rate.minutes, route_units: mass.units_fitting(rate.slots),
                    });
                }
            }
        }
    }

    fn stock_indices(&self) -> BTreeMap<&str, usize> {
        self.macro_economy.local.keys().enumerate().map(|(i,k)| (k.as_str(),i)).collect()
    }

    pub(super) fn spot_cutoff(&self) -> i64 {
        self.clock.snapshot().total_minutes + (SPOT_DAYS * MINUTES_PER_DAY as f64) as i64
    }

    #[cfg(test)]
    fn bulk_inbound(&self) -> Inbound { self.inbound_book().all }

    pub(super) fn inbound_book(&self) -> InboundBook { self.inbound_by(self.spot_cutoff()) }

    fn inbound_by(&self, cutoff: i64) -> InboundBook {
        let mut orders = InboundBook::default();
        for row in self.macro_economy.fulfillable_shipments() {
            if matches!(row.settlement(), SettlementMode::Relief(_)) { continue; }
            if crate::formal_macro::aden::bound(row) { continue; }
            let eta = row.delivery_eta(&self.transport);
            let key = (self.macro_economy.receiving_market(row), row.commodity.clone());
            if self.economic_opening.industry_susu() && key.0==crate::formal_macro::susu::CENTER
                && row.carriage.as_ref().and_then(|c|c.centers.as_ref()).is_some_and(|p|p[1]==crate::formal_macro::susu::SHORE) {
                if eta.is_some() && self.macro_economy.local[&key.0].susu.as_ref().is_some_and(|p|p.furnace_ticket(&row.id)) {
                    *orders.all.entry(key).or_default()+=row.received_units();
                }
                continue;
            }
            // Only the receiving counter's paid, deliverable commercial tickets.
            // A cart, a merchant's unsold cargo or a private allocation cannot
            // release cash room for a second purchase.
            let paid = (row.commodity == "kerosene" && self.economic_opening.industry_lamp_transit()
                || row.commodity == "natural_rubber" && self.economic_opening.industry_rubber_transit())
                && row.value_centimes > 0 && matches!(row.settlement(), SettlementMode::OpenMarket)
                && row.carriage.as_ref().and_then(|c| c.stock_markets.as_ref()).is_some_and(|s| s[1] == key.0);
            let outside = eta.is_some_and(|at| self.raj_outside_cover(&row.destination, &row.commodity, at,
                row.carriage.as_ref().map(|c| c.reservation)));
            orders.record_arrival(key, eta, cutoff, row.received_units(), paid, outside);
        }
        if self.economic_opening.industry_susu() {
            let center=crate::formal_macro::susu::CENTER;
            if let Some(port)=self.macro_economy.local.get(center).and_then(|m|m.susu.as_ref()).filter(|p|p.on_road()>0.) {
                *orders.all.entry((center.into(),"coal".into())).or_default()+=port.on_road();
            }
        }
        self.macro_economy.expected_cart_arrivals(self.clock.current_day(), cutoff / MINUTES_PER_DAY,
            |center, good, units| {
                let key = (center.to_owned(), good.to_owned());
                *orders.all.entry(key.clone()).or_default() += units;
                *orders.soon.entry(key).or_default() += units;
            });
        self.add_arbitrage_inbound(&mut orders.all, i64::MAX, &mut orders.raj_outside);
        self.add_arbitrage_inbound(&mut orders.soon, cutoff, &mut orders.raj_unavailable_soon);
        orders
    }
}

#[test]
fn returning_public_cargo_reopens_one_unit_and_releases_paid_cover() {
    let mut book = InboundBook::default();
    let key = ("B".to_owned(), "natural_rubber".to_owned());
    let missing = |b: &InboundBook| uncovered(1., 1., b.all.get(&key).copied().unwrap_or_default(),
        b.soon.get(&key).copied().unwrap_or_default()).min(1.);
    book.record_arrival(key.clone(), None, 90, 1., true, false);
    book.record_arrival(("B".into(), "kerosene".into()), None, 90, 1., true, true);
    assert!(book.all.is_empty() && book.soon.is_empty() && book.paid_rubber.is_empty()
        && book.paid_lamps.is_empty() && book.raj_outside.is_empty() && book.raj_unavailable_soon.is_empty());
    assert_eq!(missing(&book), 1.);
    book.record_arrival(key.clone(), Some(90), 90, 1., true, false);
    assert_eq!(book.paid_rubber["B"], 1.);
    assert_eq!(missing(&book), 0.);
    let mut later = InboundBook::default();
    later.record_arrival(key.clone(), Some(91), 90, 1., true, false);
    assert_eq!(later.all[&key], 1.);
    assert!(later.soon.is_empty());
}

#[derive(Clone, Copy)]
struct LotLimit {
    mass: FreightMass,
    amount: f64,
    ask: f64,
    // Internal transfers do not settle a second goods leg; imports must
    // fund the price too, except the part covered by dedicated specie.
    separate: i64,
    capital: f64,
    budget: i64,
    whole_units: bool,
}

struct Lot {
    meeting:Option<crate::transport::operations::Meeting>,
    units: f64,
    value: i64,
    landed: i64,
    plan: Plan,
}

enum BatchQuote {
    Unavailable,
    Requote,
    Priced { lot: io::Result<Option<Lot>>, full: bool, wider_full: bool, compare: bool },
}

#[derive(Clone, Copy)]
struct DeliveryWindow {
    cutoff: i64,
    ordinary: f64,
}

impl DeliveryWindow {
    fn admits(self, lot: &Lot) -> bool {
        lot.plan.arrival_minute() <= self.cutoff || lot.units <= self.ordinary
    }
}

impl LotLimit {
    /// If a full lot exceeds the journey's queue allowance or delivered budget,
    /// try a smaller load. Quotes reserve neither slots nor money.
    #[cfg(test)]
    fn quote(&self, world: &InitialWorld, path: &BulkRoute, duties: impl Fn(i64) -> i64) -> io::Result<Option<Lot>> {
        self.quote_at(world, path, world.clock.snapshot().total_minutes, duties)
    }

    fn quote_at(&self, world: &InitialWorld, path: &BulkRoute, now: i64, duties: impl Fn(i64) -> i64) -> io::Result<Option<Lot>> {
        self.quote_departure(world, path, now, duties, &mut false, false, false)
    }

    fn quote_departure(&self, world: &InitialWorld, path: &BulkRoute, now: i64, duties: impl Fn(i64) -> i64,
        full: &mut bool, oil_loading: bool, probe: bool) -> io::Result<Option<Lot>> {
        // A pooled ship must bunker before boarding. A midnight clearing
        // therefore covers minutes 1..=1440 for a direct timed crossing.
        // No extra queue allowance for feeder legs or onward transfers.
        let lead = i64::from(oil_loading && now % MINUTES_PER_DAY == 0
            && matches!(path.route.legs.as_slice(), [leg] if leg.segment_id == crate::transport::BLACK_SEA
                && leg.mode == crate::transport::TransportMode::Shipping));
        let latest = now + lead + MINUTES_PER_DAY - 1;
        let ready = now + lead + world.rail_interchange_wait(&path.route);
        let base = path.route.cost_units;
        let slots = if base == 0 { path.ceiling } else {
            (self.budget.max(0) as u64 / base).min(u64::from(path.ceiling)) as u32
        };
        let limit = self.amount.min(self.capital.min(MAX_AMOUNT as f64) / self.ask).min(self.mass.units_fitting(slots));
        // The last cargo slot can be partly full. Its exact billed weight
        // depends on the bid quantity, even on a cached departure.
        let deck=world.transport.bulk_payload_kg(path);
        let limit=deck.map_or(limit,|kg|limit.min(self.mass.units_fitting(kg)/1000.));
        let scale = if self.whole_units { 1. } else { 1000. };
        // Multiplication can round the float just below a milli-unit up to
        // the next integer. Never invoice more than the physical inventory.
        let mut high = (limit * scale).floor() as u64;
        if high as f64 / scale > limit { high = high.saturating_sub(1); }
        if high == 0 { return Ok(None); }
        let desired = high as f64 / scale;
        // Binary search can visit the same whole-slot load many times.
        // The calendar is immutable for the duration of this quotation.
        let mut last: Option<(u32, Option<Plan>)> = None;
        let mut meeting=None;
        let mut quote = |units: f64, take_plan: bool| -> io::Result<Option<Lot>> {
            if *full || units > limit { return Ok(None); }
            let value = (units * self.ask).ceil() as i64;
            if value as f64 > self.capital || value > MAX_AMOUNT { return Ok(None); }
            let slots = self.mass.slots(units)?;
            if deck.is_some_and(|kg|self.mass.grams(units)>1000*u64::from(kg)) {return Ok(None);}
            if last.as_ref().is_none_or(|(load, _)| *load != slots) {
                let mut plan = world.transport.quote_bulk(path, slots, ready, latest).and_then(|plan| {
                    if probe { return bunker_reserve::probe_sea(world, plan, latest); }
                    world.macro_economy.quote_pooled_sea(&world.transport, plan,
                        crate::transport::operations::Traffic::Trade, latest)
                }).ok();
                meeting=plan.as_mut().and_then(|p|world.coordinate_new_train(p));
                last = Some((slots, plan));
            }
            let Some(plan) = &last.as_ref().unwrap().1 else {
                // This clearing only adds reservations. A failed one-slot
                // departure rules out every load on this path until tomorrow.
                // Never cache a price, buyer budget or duty rejection.
                if slots == 1 { *full = true; }
                return Ok(None);
            };
            if !plan.canal_dues_allowed(&world.ledger,true){return Ok(None)}
            // The dispatch invoice locks this assessment; arrival settles the same hold.
            let fees = plan.fare_centimes().saturating_add(duties(value));
            let landed = value.saturating_add(fees);
            if landed - value.min(self.separate) > self.budget || landed > MAX_AMOUNT { return Ok(None); }
            let plan = if take_plan { last.take().unwrap().1.unwrap() } else { plan.clone() };
            let plan=plan.with_goods(self.mass.grams(units));
            Ok(Some(Lot { units, value, landed, plan, meeting }))
        };
        if let Some(lot) = quote(desired, true)? { return Ok(Some(lot)); }
        if high <= 1 { return Ok(None); }
        // A full connection can rule out every load for this departure day.
        let Some(smallest) = quote(1. / scale, false)? else { return Ok(None) };
        let mut low = 1;
        let mut best = Some(smallest);
        while high > low + 1 {
            let mid = low + (high - low) / 2;
            if let Some(lot) = quote(mid as f64 / scale, false)? {
                low = mid;
                best = Some(lot);
            } else {
                high = mid;
            }
        }
        Ok(best)
    }
}

struct Endpoint {
    budget_index: usize,
    station: usize,
    pool: BackgroundPool,
    place: String,
    customs: super::finance::CustomsEndpoint,
}

#[cfg_attr(test, derive(Clone))]
pub(super) struct Offer {
    raj_storage: bool,
    weekly_limit: Option<f64>,
    rail_gap: Option<f64>,
    baseline: f64,
    // Opening uncovered amount of a last-resort cash inquiry. Any sale
    // to the same stock account for this good retires all its retries.
    fallback: Option<f64>,
    steel_request: Option<Arc<crate::formal_macro::steel_request::SteelRequest>>,
    shift_supply: Option<f64>,
    meal_ticks: Option<i64>,
    source: usize, target: usize, pair: usize, aggregate: bool,
    origin: Arc<Endpoint>, destination: Arc<Endpoint>, good: Arc<String>, mass: FreightMass,
    modes: ModeSet, ask: f64, bid: f64, margin: f64, supply: f64, need: f64,
    duty_bp: Option<u16>, treaty_duties: Option<Arc<super::finance::TreatyDutySchedule>>,
    fare_floor: u64, minutes: u64, route_units: f64,
}

#[derive(Default, Clone)]
struct DispatchPath {
    primary: Option<Arc<BulkRoute>>,
    full: bool,
    wider: Option<Arc<BulkRoute>>,
    wider_full: bool,
}

// Profit before timetable congestion is bounded by an affine spread
// minus fare * max(1, tonnes). Its maximum lies at zero, one full slot
// or the offered amount. Use zero duty as a lower bound for split customs.
// Allow a centime for rounded-down duties and slack for floating-point error.
fn can_pay_freight(amount: f64, ask: f64, bid: f64, mass: FreightMass, fare: u64, bp: Option<u16>) -> bool {
    if amount < 0.001 { return false; }
    let fare = fare as f64;
    let slack = 2. + 16. * f64::EPSILON * ((bid + ask) * amount + fare);
    let spread = bid - ask - ask * f64::from(bp.unwrap_or(0)) / 10_000.;
    let first = spread.max(0.) * amount.min(mass.units_fitting(1));
    first + slack >= fare || spread * amount + slack >= fare * mass.tonnes(amount).max(1.)
}

impl Offer {
    fn stock_route(&self, world: &mut InitialWorld, routes: &mut BunkerRoutes, load: u32) -> Option<Arc<BulkRoute>> {
        use super::step::{observe_probe, Probe};
        let path = observe_probe(Probe::Station, ||
            world.transport.station_route(self.origin.station, self.destination.station, self.modes, load))?;
        observe_probe(Probe::Bunkers, ||
            world.transport.bunker_route(path, self.modes, load, routes, |port, kg| world.can_supply_bulk_quay(port, kg)))
    }

    fn can_cover_fare(&self, amount: f64) -> bool {
        can_pay_freight(amount, self.ask, self.bid, self.mass, self.fare_floor, self.duty_bp)
    }

    fn limit(&self, world: &InitialWorld, inventory: f64, capital: f64, amount: f64, budget: i64,
        buyer: &DailyBuyer) -> Option<LotLimit> {
        self.limit_from(world, inventory, capital, amount, buyer, || self.buyer_limits(world, buyer, budget))
    }

    fn buyer_limits(&self, world: &InitialWorld, buyer: &DailyBuyer, budget: i64) -> (i64, i64) {
        let d = &self.destination.pool;
        buyer.limits(self.origin.pool.unit == d.unit, budget,
            world.macro_economy.staple_trade_budget(&d.unit, &self.good, &world.ledger),
            world.macro_economy.reorder_cash(&d.stock),
            world.macro_economy.discretionary_import_budget(&d.unit))
    }

    fn limit_from(&self, world: &InitialWorld, inventory: f64, capital: f64, amount: f64,
        buyer: &DailyBuyer, room: impl FnOnce() -> (i64, i64)) -> Option<LotLimit> {
        // These caps can only fall during this clearing. A new receipt
        // cannot rescue an exhausted grant, even on a serial re-quote.
        if !buyer.has_room() { return None; }
        let amount = if crate::formal_macro::cold_chain::limits(&self.good).is_some_and(|(a,b)|b>a)
            && world.macro_economy.cold_hold_available(&self.origin.pool.stock,world.clock.snapshot().total_minutes)
            { amount.min(self.mass.units_fitting(130)) } else { amount };
        let amount = amount.min(inventory);
        if !self.can_cover_fare(amount) { return None; }
        let (budget, separate) = room();
        let capital = buyer.receiving_cap(capital);
        if capital < 1. || budget <= 0 { return None; }
        Some(LotLimit { mass: self.mass, amount, ask: self.ask, capital, budget, separate, whole_units: false })
    }

    fn quote_path(&self, world: &InitialWorld, limit: &LotLimit, route: &BulkRoute, full: &mut bool,
        window: DeliveryWindow) -> io::Result<Option<Lot>> {
        self.quote_path_at(world, limit, route, full, window, world.clock.snapshot().total_minutes)
    }

    fn quote_path_at(&self, world: &InitialWorld, limit: &LotLimit, route: &BulkRoute, full: &mut bool,
        window: DeliveryWindow, now: i64) -> io::Result<Option<Lot>> {
        self.price_path(world, limit, route, full, window, now, false)
    }

    fn price_path(&self, world: &InitialWorld, limit: &LotLimit, route: &BulkRoute, full: &mut bool,
        window: DeliveryWindow, now: i64, probe: bool) -> io::Result<Option<Lot>> {
        if *full { return Ok(None); }
        let upgraded=world.upgraded_ore_route(&self.good,route);
        let route=upgraded.as_ref().unwrap_or(route);
        let units = limit.amount.min(limit.capital / limit.ask).min(limit.mass.units_fitting(route.ceiling));
        if !can_pay_freight(units, self.ask, self.bid, self.mass, route.route.cost_units, self.duty_bp) { return Ok(None); }
        let oil_loading = self.good.as_str() == "kerosene" && world.economic_opening.donbas_rail();
        let rate = if self.origin.pool.unit != self.destination.pool.unit {
            world.transport.marine_cover_bp(&route.route)
        } else { 0 };
        let duties = |value| self.duties(value).saturating_add(crate::formal_macro::marine_premium(rate, value));
        if let Some(open) = self.fallback {
            if window.ordinary < open { return Ok(None); }
            let lot = self.minimum_restart(world, limit, route, full, window, now, probe, duties)?;
            return Ok(lot.filter(|lot| self.steel_request.as_ref().is_none_or(|r|
                r.accepts(open, lot.units, lot.landed, &world.ledger))));
        }
        let Some(lot) = limit.quote_departure(world, route, now, duties, full, oil_loading, probe)? else { return Ok(None); };
        let accepts = |lot: &Lot| (lot.landed as f64) < self.bid * lot.units * saleable_at(world,&self.origin.pool.stock,&self.good, &lot.plan, now) && window.admits(lot);
        if accepts(&lot) { return Ok(Some(lot)); }

        // An affordable lot can have negative margin just above a whole-slot
        // boundary, or be too large for the timely schedule. Try the adjacent
        // slot boundary and the smallest whole load. Reuse the original quote
        // engine against the same voucher; this never frees or moves any hold.
        let load = lot.plan.load_units();
        let previous = if load > 1 { limit.mass.units_fitting(load - 1) } else { 0. };
        let first = if load > 2 { limit.mass.units_fitting(1) } else { 0. };
        let ordinary = if window.admits(&lot) { 0. } else { window.ordinary };
        let mut sizes = [previous, first, ordinary];
        sizes.sort_unstable_by(|a, b| b.total_cmp(a));
        for (i, &amount) in sizes.iter().enumerate() {
            if amount <= 0. || amount >= lot.units || i > 0 && amount == sizes[i - 1] { continue; }
            let reduced = LotLimit { amount, ..*limit };
            if let Some(smaller) = reduced.quote_departure(world, route, now, duties, full, oil_loading, probe)?.filter(&accepts) {
                return Ok(Some(smaller));
            }
        }
        Ok(None)
    }

    fn quote_stock(&self, world: &mut InitialWorld, limit: LotLimit, unfilled: bool, cache: &mut DispatchPath,
        window: DeliveryWindow, routes: &mut BunkerRoutes) -> io::Result<Option<Lot>> {
        if cache.primary.is_none() {
            cache.primary = self.stock_route(world, routes, 1);
        }
        let Some(path) = cache.primary.as_ref() else { return Ok(None) };

        // Search once above the narrowest leg, not once for each possible
        // order size. Both paths must clear real slots, capital and customs.
        let units = limit.amount.min(limit.capital / limit.ask);
        let compare = unfilled && limit.mass.tonnes(units) > f64::from(path.ceiling);
        if compare && !cache.wider_full && cache.wider.is_none() {
            cache.wider = self.stock_route(world, routes, path.ceiling.saturating_add(1));
            cache.wider_full = cache.wider.is_none();
        }
        self.quote_routes(world, &limit, path, &mut cache.full,
            cache.wider.as_deref().filter(|_| compare), &mut cache.wider_full, window)
    }

    fn quote_routes(&self, world: &InitialWorld, limit: &LotLimit, path: &BulkRoute, full: &mut bool,
        wider: Option<&BulkRoute>, wider_full: &mut bool, window: DeliveryWindow) -> io::Result<Option<Lot>> {
        let primary = self.quote_path(world, limit, path, full, window)?;
        let Some(wider) = wider else { return Ok(primary) };
        let Some(lot) = self.quote_path(world, limit, wider, wider_full, window)? else { return Ok(primary) };
        let fees = |lot: &Lot| (lot.landed - lot.value) as f64 / lot.units;
        if primary.as_ref().is_some_and(|first| fees(first) <= fees(&lot)) { return Ok(primary); }
        Ok(Some(lot))
    }

    fn assess_duties(&self, value: i64) -> Vec<(String, i64)> {
        if let Some(schedule) = &self.treaty_duties { return schedule.assess(value); }
        self.destination.customs.assess_from(&self.origin.customs,
            self.origin.pool.unit == self.destination.pool.unit, value)
    }

    fn duties(&self, value: i64) -> i64 {
        if let Some(schedule) = &self.treaty_duties { return schedule.total(value); }
        if let Some(rate) = self.duty_bp { return super::finance::CustomsEndpoint::duty(value, rate); }
        self.destination.customs.duty_from(&self.origin.customs, self.origin.pool.unit == self.destination.pool.unit, value)
    }
}

#[cfg(test)]
pub(in crate::formal_bootstrap) mod tests;

type Premiums = BTreeMap<String, BTreeMap<String, i64>>;

fn bulk_feedstock(good: &str) -> bool {
    matches!(good, "coal" | "timber" | "iron_ore" | "coke" | "pig_iron" | "limestone")
}

pub(super) fn available_reserve(good: &str, daily: f64, produced: f64, days: f64) -> f64 {
    if fresh_terms(good).is_some() {
        // Local checkout has priority. Hold only the next net shortfall
        // when tomorrow's production replaces today's perishable sales.
        (daily - produced).max(0.)
    } else if bulk_feedstock(good) {
        // Keep two shifts when entirely dependent on outside supply.
        // Active mines and forests replace their own sales each shift.
        (2. * daily - produced).max(0.)
    } else {
        export_reserve(daily, produced, days)
    }
}

fn saleable(good: &str, plan: &Plan, now: i64) -> f64 {
    let Some((_, horizon, _)) = fresh_terms(good) else { return fresh_yield(good,plan.arrival_minute()-now) };
    let minutes = plan.arrival_minute() - now;
    if minutes <= 0 || minutes > horizon
        || plan.route().legs.iter().any(|leg| !FRESH_MODES.contains(leg.mode)) {
        return 0.;
    }
    fresh_yield(good, minutes)
}

fn saleable_at(world:&InitialWorld,center:&str,g:&str,plan:&Plan,now:i64)->f64 {
    let cold=world.macro_economy.voyage_cooling(center,g,plan,now);
    if cold>0 {crate::formal_macro::cold_chain::retention(g,plan.arrival_minute()-now,cold)}
    else {saleable(g,plan,now)}
}

pub(super) fn export_reserve(daily: f64, produced: f64, days: f64) -> f64 {
    SPOT_DAYS * daily + (days.min(7.) - SPOT_DAYS).max(0.) * (daily - produced).max(0.)
}

/// Scan distinct quoted centers once. A reverse search shares the route costs across all goods.
/// Keep the local reserve. Use actual delivered cost to qualify any positive spread.
/// Funded wholesale orders still need a positive margin after freight and duties.
pub(super) fn match_centers(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    orders: Option<&mut Vec<Offer>>, premiums: Option<&mut Premiums>, bids: Option<&mut Vec<Offer>>,
) {
    match_quotes(world, book, policy, None, None, orders, premiums, bids, None);
}

pub(super) fn current_premium(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    transport_restricted: bool, center: &str, good: &str, quote: &crate::administrative::DistrictMarketQuote) -> i64 {
    let net = world.transport.network();
    let place = center.strip_prefix("market:center:").or_else(|| net.area_node(&book.nodes[center].unit));
    if !transport_restricted && !place.is_some_and(|place| policy.embargo_target(place)) { return 0; }
    #[cfg(test)] super::step::settlement_tests::count(1, 1);
    super::step::observe_probe(super::step::Probe::Premium, || {
        if fresh_terms(good).is_none() {
            return shelf_premium(world, book, policy, center, good, quote).unwrap_or_default();
        }
        // Perishables use the radius, horizon and cold-chain checks in the
        // multi-market quote book.
        let mut premiums = BTreeMap::new();
        match_quotes(world, book, policy, Some(&BTreeSet::from([good])), Some(center), None, Some(&mut premiums), None, None);
        premiums.get(center).and_then(|goods| goods.get(good)).copied().unwrap_or(0)
    })
}

fn exportable(physical: f64, reserve: f64, one_off: f64, commissioned: f64,
    winter: f64, bunker: f64, liquidity: f64) -> f64 {
    (physical - reserve - one_off).max(commissioned)
        .min((physical - winter.max(bunker)).max(0.)).min(physical).min(liquidity)
}

fn freight_saving(local_price: f64, ask: f64, mass: FreightMass, need: f64, supply: f64,
    route: &crate::transport::operations::FreightAccess) -> f64 {
    let volume = need.min(supply).min(mass.units_fitting(route.slots));
    (local_price - (ask + mass.tonnes(1.) * route.fare as f64)).max(0.) * (volume / need)
}

fn premium_gap(normal: f64, open: f64, target: f64, physical: f64) -> i64 {
    let shortage = ((target - physical) / target).clamp(0., 1.);
    ((normal - open) * shortage).ceil() as i64
}

// One live, non-perishable retail quote only needs two independent
// maxima. No buyer, credit, inbound order or new production enters this
// pass. Re-read each physical shelf on every call, including after a sale.
fn shelf_premium(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    center: &str, good: &str, q: &crate::administrative::DistrictMarketQuote) -> Option<i64> {
    let economy = &world.macro_economy;
    let market = economy.local.get(center)?;
    let ticks = market.goods.get(good)?.price_ticks_at(q.unit_centimes);
    if ticks <= PRICE_SCALE { return None; } // Even a free route cannot beat the price floor.
    let local = ticks as f64 / PRICE_SCALE as f64;
    let (mass, days, liquidity) = economy.center_terms(good)?;
    let spot = days.min(SPOT_DAYS);
    let daily = q.demand_units_per_day;
    let target = (spot * daily + (days - spot) * (daily - q.production_units_per_day).max(0.))
        .max(market.reserve_bid(good, daily));
    let physical = q.allocated_stock_units + market.opening_oil_tonnes(good);
    let need = (target - physical).min(liquidity).max(0.);
    if need < 0.001 { return None; }
    let transport = &world.transport;
    let net = transport.network();
    let buyer = book.nodes.get(center)?;
    let to = center.strip_prefix("market:center:").or_else(|| net.area_node(&buyer.unit))?;
    let end = transport.freight_station(to)?;
    if transport.freight_unit(to) != Some(buyer.unit.as_str()) { return None; }
    let check_bans = !policy.is_empty() && policy.embargo_target(to);
    let nominal = transport.freight_rates(end, ModeSet::ALL, true);
    let common = (!net.has_naval_restrictions()).then(|| transport.freight_rates(end, ModeSet::ALL, false));
    if !check_bans && common.as_ref().is_some_and(|live| nominal.iter().zip(live.iter()).all(|(a, b)| {
        a.is_none_or(|a| b.is_some_and(|b| a.fare >= b.fare && a.slots <= b.slots))
    })) { return None; }
    // On opening day use today's census and the opening price curve.
    // MarketBook::current_quote has already checked the population stamp.
    let census = if economy.last_settlement_hour() == 0 { Some(economy.district_commodity(good)?) } else { None };
    let (mut normal, mut open) = (0.0_f64, 0.0_f64);
    for (key, seller) in &economy.local {
        let Some(row) = seller.goods.get(good) else { continue };
        let stock = row.inventory + seller.opening_oil_tonnes(good);
        if stock < 0.001 { continue; }
        let opening = if let Some(item) = &census {
            let Some(node) = book.nodes.get(key) else { continue };
            let Some(q) = MarketBook::base_quote(world, key, node, item) else { continue };
            Some(q)
        } else { None };
        let price = opening.as_ref().map_or(row.price_centimes, |q| q.unit_centimes);
        let ask = row.price_ticks_at(price) as f64 / PRICE_SCALE as f64;
        if local - ask <= normal.min(open) { continue; }
        let Some(node) = book.nodes.get(key) else { continue };
        let Some(from) = key.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit)) else { continue };
        if from == to { continue; }
        let Some(start) = transport.freight_station(from) else { continue };
        if transport.freight_unit(from) != Some(node.unit.as_str()) { continue; }
        let (demand, produced) = opening.map_or_else(|| seller.public_flows(good),
            |q| (q.demand_units_per_day, q.production_units_per_day));
        let offered = seller.export_bids.get(good).copied().unwrap_or_default().min(produced);
        let supply = exportable(stock, SPOT_DAYS * demand, 0., offered, seller.reserve_shelf(good), 0., liquidity);
        if supply < 0.001 { continue; }
        if let Some(rate) = &nominal[start] {
            normal = normal.max(freight_saving(local, ask, mass, need, supply, rate));
        }
        if check_bans && policy.modes_for_good(from, to, None, good).is_none() { continue; }
        let access = common.as_ref().map_or_else(
            || transport.freight_rates_from(start, end, ModeSet::ALL, false)[start], |live| live[start]);
        if let Some(rate) = access {
            open = open.max(freight_saving(local, ask, mass, need, supply, &rate));
        }
    }
    (normal > open).then(|| premium_gap(normal, open, target, physical))
}

pub(super) fn arrival_premiums(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    goods: &BTreeSet<&str>) -> Premiums {
    let mut premiums = BTreeMap::new();
    // A new supplier can change opportunity cost at every destination,
    // including destinations which had a premium before this delivery.
    match_quotes(world, book, policy, Some(goods), None, None, Some(&mut premiums), None, None);
    premiums
}

#[cfg(test)]
pub(super) fn observe_meal_quotes(world: &InitialWorld, center: &str) {
    let Some(book) = world.administrative_market_book() else { return };
    let mut inbound = world.inbound_book();
    inbound.meals = world.unfilled_meal_bids(world.clock.current_day() as u32);
    let mut offers = Vec::new();
    let mut bids = Vec::new();
    match_quotes(world, book, &world.trade_policy(), Some(&BTreeSet::from(crate::formal_livelihood::MEAL_GOODS)),
        Some(center), Some(&mut offers), None, Some(&mut bids), Some(&inbound));
    let market = &world.macro_economy.local[center];
    println!("after close {center} staple cover {} stock candidates {} forward candidates {} warehouse cash {} trade budget {}",
        inbound.staple_coverage(center), offers.len(), bids.len(), market.producer_cash.floor(),
        world.macro_economy.trade_budget(&market.unit, &world.ledger));
}

fn match_quotes(world: &InitialWorld, book: &MarketBook, policy: &TradePolicy,
    current_goods: Option<&BTreeSet<&str>>, only_target: Option<&str>,
    mut orders: Option<&mut Vec<Offer>>, mut premiums: Option<&mut Premiums>, mut bids: Option<&mut Vec<Offer>>,
    existing_inbound: Option<&InboundBook>,
) -> Vec<(String, String, f64)> {
    let mut replacement_quotes = Vec::new();
    let started = std::time::Instant::now();
    let premiums_only = premiums.is_some() && orders.is_none() && bids.is_none();
    let pricing = orders.is_none() && premiums.is_none() && bids.is_none();
    let net = world.transport.network();
    let current = current_goods.map(|goods| {
        if goods.len() == 1 {
            return world.macro_economy.district_commodity(goods.first().unwrap()).into_iter().collect::<Vec<_>>();
        }
        world.macro_economy.district_commodities().filter(|good| goods.contains(good.id)).collect()
    });
    // Single-retailer probes require only potential savings. A seller cannot
    // offer more than its entire physical shelf, or improve upon its own ask
    // before nonnegative freight. Opening prices still need population flows.
    let retail = only_target.filter(|_| premiums_only).and_then(|target| {
        let [item] = current.as_deref()? else { return None };
        let row = world.macro_economy.local.get(target)?.goods.get(item.id)?;
        let ceiling = (world.macro_economy.last_settlement_hour() > 0)
            .then(|| row.price_ticks_at(row.price_centimes));
        Some((target, item.id, ceiling))
    });
    // Keep the BTreeMap order through parallel filtering. Single-product
    // retail reads are small, so group adjacent centers into one job.
    let nodes: Vec<_> = book.nodes.iter().filter(|(key, _)| {
        let Some((target, good, ceiling)) = retail else { return true };
        if key.as_str() == target { return true; }
        let Some(market) = world.macro_economy.local.get(*key) else { return false };
        let Some(row) = market.goods.get(good) else { return false };
        row.inventory + market.opening_oil_tonnes(good) >= 0.001
            && ceiling.is_none_or(|price| row.price_ticks_at(row.price_centimes) < price)
    }).collect();
    let chunk = if only_target.is_some() { 64 } else { 8 };
    let centers: Vec<_> = nodes.into_par_iter().with_min_len(chunk).filter_map(|(key, node)| {
        // Residents without a finer census binding keep their existing domestic
        // quote and dispatch through the statistical market's registered area station.
        let place = key.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit))?;
        let route = world.transport.freight_station(place)?;
        let quotes: Vec<_> = if let Some(goods) = &current {
            goods.iter().filter_map(|good| MarketBook::base_quote(world, key, node, good)
                .map(|quote| (good.id, Cow::Owned(quote)))).collect()
        } else {
            node.quotes.iter().map(|(good, quote)| (good.as_str(), Cow::Borrowed(quote.as_ref()))).collect()
        };
        (!quotes.is_empty() && world.transport.freight_unit(place) == Some(node.unit.as_str()))
            .then_some((key.as_str(), place, route, node, quotes))
    }).collect();
    // Address the local stock once per center. A single pass never changes stock.
    let markets: Vec<_> = centers.iter().map(|(key, ..)| &world.macro_economy.local[*key]).collect();
    super::step::detail_since("match.centers", started);
    let started = std::time::Instant::now();
    // An idle named plant is a potential supplier. Only actual shelf stock
    // enters an executable freight offer.
    let mut potential_outputs = BTreeSet::new();
    let mut machine_works = BTreeSet::new();
    let v3 = world.economic_opening.joint_industry_rules();
    let process_equipment = world.economic_opening.industry_process_equipment();
    let mut named_outputs = BTreeMap::<(&str, &str), f64>::new();
    let mut operating_workshops = BTreeSet::new();
    let metal_lots = world.economic_opening.industry_metal_lots();
    let mut registered_metals = BTreeSet::new();
    if bids.is_some() {
        // An idle workshop can receive a forward order if its own inputs
        // can cover a profitable start. It still has to produce before dispatch.
        let workshops: Vec<_> = centers.par_iter().map(|&(center, _, _, node, _)| {
            let mut outputs = Vec::new();
            let seller = &world.macro_economy.local[center];
            for recipe in crate::formal_population::workforce::production_recipes() {
                if recipe.inputs.is_empty() || world.economic_opening.requires_process_equipment(&recipe.recipe_id) {
                    continue;
                }
                if recipe.recipe_id == "oil_refinery" && (node.resources.named_oil_only
                    || world.economic_opening.industry_registered_stills()) { continue; }
                // Qualify a joint process for each export separately. Only
                // existing local orders can cover its other outputs.
                for out in &recipe.outputs {
                    if world.economic_opening.industry_rail_parts() && out.commodity_id == rail_parts::GOOD {
                        continue;
                    }
                    if v3 && restock_product(&out.commodity_id)
                        && !world.macro_economy.commodity_index(&out.commodity_id).is_some_and(|i|
                            seller.workshop_runs.as_ref().is_some_and(|runs| runs.products.contains(&(recipe.recipe_id.as_str(), i)))) {
                        continue;
                    }
                    let price = seller.goods[&out.commodity_id].unit_price();
                    let fractional = metal_lots && metals::recipe(&out.commodity_id) == Some(recipe.recipe_id.as_str());
                    if fractional && !seller.workshop_runs.as_ref().and_then(|runs| runs.room.as_ref())
                        .is_some_and(|room| room.planned.is_some()) { continue; }
                    let inputs = recipe.inputs.iter().map(|item| {
                        let stock = seller.goods[&item.commodity_id];
                        if !fractional && stock.inventory < item.units / out.units { return f64::INFINITY; }
                        stock.input_price() * item.units
                    }).sum::<f64>();
                    let other = recipe.outputs.iter().filter(|p| p.commodity_id != out.commodity_id)
                        .map(|p| {
                            let row = seller.goods[&p.commodity_id];
                            let need = (seller.funded_daily_orders(&p.commodity_id) - seller.bulk_inventory(&p.commodity_id)).max(0.);
                            row.unit_price() * p.units.min(need * out.units)
                        }).sum::<f64>();
                    if inputs < price * out.units + other && (fractional || seller.producer_cash >= price) {
                        outputs.push((center, out.commodity_id.as_str()));
                    }
                }
            }
            outputs
        }).collect();
        if v3 {
            // Keep the prior best anonymous shop only with an actual output
            // record and the existing input, cash and margin qualification.
            operating_workshops.extend(workshops.iter().flatten().copied().filter(|&(center, good)|
                restock_product(good) && world.macro_economy.local[center].public_flows(good).1 > 0.));
        }
        potential_outputs.extend(workshops.into_iter().flatten());
        for (admin, good, mine) in world.minerals().iter() {
            if mine.daily_limit_milli() == 0 { continue; }
            let district = crate::administrative::AdminId::from_pixel(admin).unwrap();
            if let Some(center) = book.resource_centers.get(&district) {
                if good == "crude_petroleum" && book.nodes[center].resources.named_oil_only { continue; }
                potential_outputs.insert((center.as_str(), good));
            }
        }
        let crisis = v3.then(|| world.dynamic_crises.industry_effects(world.clock.current_day() + 1));
        for (plant, _) in world.industrial_plants() {
            if plant.resource_lot().is_some_and(|(good, units)| {
                !world.supports_extraction(plant.district_id, good, (units * 1000.).ceil() as u64)
            }) { continue; }
            let domestic = &world.macro_economy.markets()[&plant.polity].id;
            let market = book.plant_market(plant, domestic);
            if plant.requires_still_market() && market.is_none() { continue; }
            let center = market.unwrap_or(domestic);
            if plant.outputs.contains_key("machinery") && (!process_equipment
                || crisis.as_ref().is_some_and(|effects| world.machine_shift_batches(plant, effects) > 0)) {
                machine_works.insert(center);
            }
            let batches = crisis.as_ref().map_or(0, |effects| world.restock_batches(plant, effects));
            let original = plant.original_still_batches();
            if original > 0 && batches > original {
                if let Some(method) = &plant.method {
                    let good = "industrial_chemicals";
                    let lots = plant.output_lots(good, i64::from(method.outputs_milli[good]));
                    *named_outputs.entry((center, good)).or_default() += lots.total(batches) as f64 / 1000.;
                    potential_outputs.insert((center, good));
                }
            }
            for good in plant.outputs.keys() {
                if metal_lots && !plant.is_market_opening() && metals::recipe(good).is_some() {
                    registered_metals.insert((center, good.as_str()));
                }
                if batches > 0 && world.named_restock_good(good) && plant.outputs[good] > 0 {
                    *named_outputs.entry((center, good.as_str())).or_default() +=
                        plant.output_lots(good, plant.outputs[good]).total(batches) as f64 / 1000.;
                }
                potential_outputs.insert((center, good.as_str()));
            }
        }
    }
    super::step::detail_since("match.workshops", started);
    let started = std::time::Instant::now();
    let one_off = |center:&str, good:&str| if good=="paper" {
        existing_inbound.and_then(|book|book.paper.get(center)).copied().unwrap_or_default()
    } else { existing_inbound.map_or(0., |book| book.upkeep_lot(center, good) + book.rail_lot(center, good)) };
    let bunker = |center:&str, good:&str| existing_inbound.map_or(0.,|book|book.bunkers.target(center,good));
    let quay_coal = existing_inbound.map(|book| &book.quay_coal).filter(|q| !q.is_empty());
    let funded_only = world.macro_economy.last_settlement_hour() > 0 && (pricing || bids.is_some() || quay_coal.is_some());
    let demand = |market: &crate::formal_macro::LocalMarket, good: &str, opening: f64| {
        if !funded_only { opening }
        else { market.funded_daily_orders(good) }
    };
    let quote = |market: &crate::formal_macro::LocalMarket, good: &str, displayed| {
        market.goods[good].price_ticks_at(displayed) as f64 / PRICE_SCALE as f64
    };
    // Build the supply curve in parallel, then append suppliers in center ID
    // order. Equal delivered prices keep the first supplier in that order.
    let supply_rows: Vec<_> = centers.par_chunks(chunk).enumerate().map(|(group, slice)| {
        let mut rows = Vec::new();
        for (offset, (key, place, route, node, quotes)) in slice.iter().enumerate() {
            let index = group * chunk + offset;
            let market = markets[index];
            for (good, q) in quotes {
                let Some((_, days, liquidity)) = world.macro_economy.center_terms(good) else { continue };
                let daily = demand(market, good, q.demand_units_per_day);
                let lamps = if funded_only && *good == "kerosene" { world.raj_lamps(market, good) } else { None };
                let reserve = if let Some(oil) = &lamps { oil.reserve(days, q.production_units_per_day) }
                    else if funded_only { available_reserve(good, daily, q.production_units_per_day, days) }
                    else { SPOT_DAYS * daily };
                // Fresh output commissioned at a funded delivered bid must be
                // saleable even if the general warehouse buffer isn't full.
                let commissioned = market.export_bids.get(*good)
                    .copied().unwrap_or_default().min(q.production_units_per_day);
                let winter = market.reserve_shelf(good);
                let physical = q.allocated_stock_units + market.opening_oil_tonnes(good);
                let supply = exportable(physical, reserve, one_off(key,good),
                    if lamps.is_some() { 0. } else { commissioned }, winter, bunker(key,good), liquidity);
                // Yesterday's production and resource slots cannot stand in
                // for an installed line. Physical stock remains saleable.
                let potential = bids.is_some() && node.population.annual_civilian_labor_hours > 0
                    && if process_equipment && *good == "machinery" {
                        machine_works.contains(*key)
                    } else if process_equipment && world.named_restock_good(good) {
                        named_outputs.contains_key(&(*key, *good))
                    } else {
                        potential_outputs.contains(&(*key, *good))
                        || (*good == "salt" && node.resources.districts.iter().any(|d| d.sea_salt_milli > 0))
                        || (!crate::mineral_lifecycle::market_mineral(good)
                            && (q.production_units_per_day > 0.
                                || world.macro_economy.commodity_index(good).is_some_and(|i| node.resources.produces(i))))
                    };
                if supply >= 0.001 || potential {
                    let ask = quote(market, good, q.unit_centimes);
                    let wholesale = if funded_only {
                        world.macro_economy.surplus_input_ask(key, good, ask, supply)
                    } else { ask };
                    rows.push((*good, (index, *place, *route, ask, wholesale, supply.max(0.), potential)));
                }
            }
        }
        rows
    }).collect();
    let mut sellers = BTreeMap::<_, Vec<_>>::new();
    for (good, row) in supply_rows.into_iter().flatten() {
        sellers.entry(good).or_default().push(row);
    }
    if premiums_only {
        // A premium is the difference of two independent maxima. Price order
        // permits an exact upper bound on each remaining saving. Keep the
        // center order untouched for any pass creating a bid or an offer.
        for rows in sellers.values_mut() {
            rows.sort_unstable_by(|a, b| a.3.total_cmp(&b.3).then(a.0.cmp(&b.0)));
        }
    }
    super::step::detail_since("match.supply", started);
    let started = std::time::Instant::now();
    let indices = if premiums_only { BTreeMap::new() } else { world.stock_indices() };
    let center_indices: Vec<_> = if premiums_only { Vec::new() } else {
        centers.iter().map(|(k, ..)| indices[*k]).collect()
    };
    // Only uncooled fresh goods use radius, mode or transit-time cuts.
    // A warehouse and its location are immutable for this entire quote pass.
    let fresh_sites = sellers.keys().any(|good| fresh_terms(good).is_some()).then(|| {
        let now = world.clock.snapshot().total_minutes;
        centers.iter().map(|(key, place, ..)| (
            world.place_coordinates(place),
            world.macro_economy.cold_hold_available(key, now),
        )).collect::<Vec<_>>()
    });
    let origin_sensitive = net.has_naval_restrictions();
    let embargo_only = !pricing && orders.is_none() && bids.is_none() && !origin_sensitive && net.restrictions().next().is_none();
    // Intern each stock address once. Most quotations never become a shipment.
    let endpoints: Vec<_> = if !pricing && orders.is_none() && bids.is_none() { Vec::new() } else {
        // Tax holidays and jurisdiction can change during the day. Cache
        // rates per immutable clearing pass, never across a policy change.
        centers.par_iter().map_init(BTreeMap::new, |rates, (key, place, station, node, _)| Arc::new(Endpoint {
            budget_index: indices[world.macro_economy.markets()[&node.unit].id.as_str()], station: *station,
            pool: BackgroundPool { stock: (*key).into(), unit: node.unit.clone() }, place: (*place).into(),
            customs: world.cached_customs_endpoint(&node.unit, place, rates),
        })).collect()
    };
    let inbound = (funded_only && premiums.is_none()).then(|| existing_inbound
        .map(Cow::Borrowed).unwrap_or_else(|| Cow::Owned(world.inbound_book())));
    // Each destination sees the same immutable pre-auction book. Keep local
    // seller ties and append results in the original center ID order.
    let want_orders = orders.is_some();
    let machines = if want_orders { world.macro_economy.capital_bids(&world.ledger) } else { BTreeMap::new() };
    let want_bids = bids.is_some();
    let want_premiums = premiums.is_some();
    super::step::detail_since("match.addresses", started);
    let started = std::time::Instant::now();
    let match_target = |target_index: usize| {
        let (key, to, destination, _, quotes) = &centers[target_index];
        let mut orders = want_orders.then(Vec::new);
        let mut bids = want_bids.then(Vec::new);
        let mut premiums = want_premiums.then(Premiums::new);
        let mut replacements = Vec::new();
        if quay_coal.is_some_and(|targets| !targets.contains_key(*key))
            || only_target.is_some_and(|target| target != *key)
            || embargo_only && !policy.embargo_target(to) {
            return (orders, bids, premiums, replacements);
        }
        #[cfg(test)] if want_orders { super::step::settlement_tests::worker(1); }
        // A quote book is immutable for this pass. Share the reverse search
        // across goods, but keep origin-specific access under a blockade.
        let rates = |modes, nominal| world.transport.freight_rates(*destination, modes, nominal);
        let mut live = [None, None];
        let mut by_source = if origin_sensitive { vec![None; 2 * centers.len()] } else { Vec::new() };
        let mut duty_rates = if premiums_only { Vec::new() } else { vec![None; centers.len()] };
        let mut civil_sheets = if want_orders || want_bids { vec![None; centers.len()] } else { Vec::new() };
        let check_bans = !policy.is_empty() && policy.embargo_target(to);
        let mut nominal = [None, None];
        let market = markets[target_index];
        let mut meals = existing_inbound.and_then(|orders| {
            let wallets = orders.meals.get(*key)?;
            for good in crate::formal_livelihood::MEAL_GOODS {
                let row = market.goods.get(good)?;
                // A sellout belongs to the local checkout. Do not turn the
                // same missed meal into a second order for each substitute.
                if row.inventory >= 0.001 || market.public_flows(good).1 >= 0.001 || row.imports >= 0.001 {
                    return None;
                }
            }
            Some((wallets, orders.staple_coverage(key)))
        });
        for (good, q) in quotes {
            let inquiry = if want_orders && want_bids && existing_inbound.is_some()
                && matches!(*good, "steel" | "natural_rubber") {
                world.macro_economy.input_inquiries.get(*key).and_then(|rows| rows.get(*good))
            } else { None };
            let Some(sources) = sellers.get(good) else {
                if let Some(row) = inquiry {
                    let inbound = existing_inbound.and_then(|rows|
                        rows.all.get(&((*key).to_owned(), (*good).to_owned()))).copied().unwrap_or_default();
                    let _ = row.supply.set(crate::formal_macro::InputSupply { inbound, ..Default::default() });
                }
                continue;
            };
            let (mass, days, liquidity) = world.macro_economy.center_terms(good).expect("freight supplier");
            // Residents and workshops need an immediate reserve. Only the part not
            // replenished by local production needs imports over the catalogue horizon.
            let spot_days = days.min(SPOT_DAYS);
            let lamps = if funded_only && *good == "kerosene" { world.raj_lamps(market, good) } else { None };
            let funded = lamps.as_ref().map_or_else(|| demand(market, good, q.demand_units_per_day), |oil| oil.purchase(1.));
            // The retail turnover of individual paper invoices supports the
            // weekly window only, not eighty days of recurring factory input.
            let turnover = if *good=="paper" && funded_only {
                market.paid_order_rate(good)
            } else {0.};
            let daily_deficit = (funded - turnover - q.production_units_per_day).max(0.);
            let coverage = || inbound.as_ref().map_or((0., 0.), |rows| {
                let k = ((*key).to_owned(), (*good).to_owned());
                let all = rows.all.get(&k).copied().unwrap_or_default();
                let unavailable = if lamps.is_some() {
                    rows.raj_unavailable_soon.get(*key).copied().unwrap_or_default()
                } else { 0. };
                (all, if all == 0. { 0. } else { (rows.soon.get(&k).copied().unwrap_or_default() - unavailable).max(0.) })
            });
            let (supplement, meal_ticks) = meals.filter(|_| crate::formal_livelihood::counts_as_food(good))
                .map_or((0., None), |(wallets, covered)| {
                    let ticks = market.goods[*good].ask_ticks_at(q.unit_centimes);
                    let quantity = meal_request(wallets, ticks, covered, coverage().0);
                    (quantity, (quantity > 0.).then_some(ticks))
                });
            let prior = orders.as_ref().map_or(0, Vec::len);
            let assets = if *good == "machinery" { machines.get(*key).copied().unwrap_or_default() + one_off(key, good) } else { one_off(key,good) + supplement };
            let winter = market.reserve_bid(good,funded);
            let target = (lamps.as_ref().map_or(spot_days * funded + (days - spot_days) * daily_deficit,
                |oil| oil.target(days, q.production_units_per_day)) + assets).max(winter);
            let target = quay_coal.map_or(target, |targets| targets[*key]);
            let physical = q.allocated_stock_units + market.opening_oil_tonnes(good);
            // The kiln request already excludes available stock. Do not
            // subtract it again or round away one kg against a large shelf.
            let carbon = if want_orders && want_bids && quay_coal.is_none() {
                existing_inbound.map_or(0., |book| book.carbon.tonnes(key, good))
            } else { 0. };
            let baseline = if carbon > 0. {
                ((target - physical).max(0.) + carbon).min(liquidity)
            } else { (target - physical).min(liquidity).max(0.) };
            let raj_storage = lamps.is_some() && world.economic_opening.industry_raj_lamp_budget()
                && (market.unit == "cshapes_gw_750"
                    || world.lamp_port(&market.unit))
                && lamps.as_ref().is_some_and(|oil| physical >= oil.reserve(days, q.production_units_per_day))
                && assets <= 0. && winter <= physical && bunker(key,good) <= physical;
            let fuel = (bunker(key,good) - physical).min(liquidity);
            let need = baseline.max(fuel);
            let start = if *good == "machinery" && *key == crate::formal_macro::balakhany::CENTER
                && want_orders && want_bids && existing_inbound.is_some() && quay_coal.is_none()
                && world.economic_opening.industry_still_stores() {
                (world.still_parts_request() as f64 / 1000.).min(liquidity)
            } else { 0. };
            if need < 0.001 && start < 0.001 { continue; }
            // All spot, industrial and ordinary lots are bounded by need.
            // A fully covered order cannot buy another milli-unit.
            let (incoming, near) = coverage();
            let urgent = lamps.as_ref().map_or(spot_days * funded, |oil| oil.purchase(spot_days)) - physical;
            let regular = need >= 0.001 && uncovered(need, urgent, incoming, near) >= 0.001;
            // This shelf deficit overlaps ordinary orders. Never add it to
            // recurring demand, capital holds, repairs or production bids.
            let stores = start > need && start - incoming >= 0.001;
            if !regular && !stores { continue; }
            let local_price = if quay_coal.is_some() {
                let shelf = market.goods[*good];
                shelf.ask_ticks_at(shelf.price_centimes) as f64 / PRICE_SCALE as f64
            } else { quote(market, good, q.unit_centimes) };
            // A recurring, funded material requirement can pay a delivered
            // price above the ordinary quote up to its real operating margin.
            let curve = if want_orders && quay_coal.is_none() {
                world.macro_economy.industrial_freight_curve(key, good, local_price,
                    days.min(7.), physical, baseline, &world.ledger)
            } else { Default::default() };
            let steel_request = if *good == "steel" && inquiry.is_some() && quay_coal.is_none()
                && world.economic_opening.industry_steel() {
                world.macro_economy.steel_request(key, physical, incoming, baseline,
                    local_price, &curve, &world.ledger).map(Arc::new)
            } else { None };
            let industrial = curve.regular;
            // One uncovered original Clichy lot may improve the freight
            // ceiling on an existing order, never its tonnage or duration.
            let watch = if *good == "coal" && *key == crate::formal_macro::paris_lighting::CENTER
                && want_orders && want_bids && quay_coal.is_none() && existing_inbound.is_some()
                && world.economic_opening.industry_clichy_reserve() {
                market.clichy_coal_offer(world.clock.current_day(), &world.ledger)
                    .map(|(gap, ceiling)| (gap.min(baseline), ceiling))
                    .filter(|&(volume, ceiling)| volume - incoming >= 0.001 && ceiling > local_price
                        && !industrial.iter().any(|&(q, limit)| q >= volume && limit >= ceiling))
            } else { None };
            let rail_gap = if !industrial.is_empty()
                && (world.economic_opening.industry_salin_rail() && matches!(*good, "coal" | "salt" | "limestone")
                    || world.economic_opening.industry_ore_rail() && *good == "iron_ore"
                        && *key == crate::formal_macro::yuzovka_coal::CENTER) {
                world.macro_economy.shift_rail_gap(key, good, physical)
            } else { None };
            let mut supply_seen = inquiry.map(|_| crate::formal_macro::InputSupply {
                inbound: incoming, ..Default::default()
            });
            // The same weekly wholesale window applies to funded retail and
            // workshop replenishment. Neither can exceed spot without a factory bid.
            let restock = if funded_only {
                // Durable fuel, logs and furnace charges keep the catalogue reserve horizon.
                // Cutting that horizon also cuts the buyer's pro-rata freight
                // allowance. Let real surplus compete for the entire deficit.
                if bulk_feedstock(good) || winter > 0. { need }
                else if let Some(oil) = &lamps { (oil.purchase(days.min(7.)) - physical).min(need) }
                else { (funded * days.min(7.) + assets - physical).max(fuel).min(need) }
            } else { 0. };
            let order_good = (want_orders || want_bids).then(|| Arc::new((*good).to_owned()));
            let mut open_saving = 0.0_f64;
            let mut normal_saving = 0.0_f64;
            let ranked_industry = v3 && want_bids && world.named_restock_good(good);
            let rubber = *good == "natural_rubber" && world.economic_opening.industry_susu()
                && inquiry.is_some() && !curve.fallback.is_empty();
            let rubber_requests = if rubber {
                world.macro_economy.rubber_requests(key, physical, incoming, baseline, local_price, &world.ledger)
            } else { Vec::new() };
            let mut best: Option<(f64, Offer)> = None;
            let mut alternatives = Vec::new();
            let mut replacement = f64::INFINITY;
            let seek_quote = pricing && restock >= 0.001 && daily_deficit > 0.
                && physical < funded;
            if pricing && !seek_quote { continue; }
            let offset = world.macro_economy.commodity_index(good).unwrap() * indices.len();
            #[cfg(test)]
            let mut trace = (only_target.is_some() && want_orders && supplement > 0.)
                .then_some((0usize, 0usize, 0usize, u64::MAX));
            #[cfg(test)]
            let mut oil_ports = (want_orders && want_bids && *good == "kerosene"
                && world.economic_opening.industry_raj_oil_trade()
                && matches!(*key, "market:center:place:kolkata" | "market:center:place:bombay")
                && std::env::var_os("WWO_B3_INDUSTRY_VERSION").is_some())
                .then(|| BTreeMap::from(["place:rangoon", "place:new_york", "place:baku",
                    "hub:russian_empire:batumi"].map(|id| (id, ("not_offered", 0., 0., None::<u64>)))));
            let perishable = fresh_terms(good);
            let can_chill = perishable.is_some()
                && crate::formal_macro::cold_chain::limits(good).is_some_and(|(a, b)| b > a);
            for &(index, from, route, ask, wholesale, supply, potential) in sources {
                // Non-negative freight and volume / need <= 1. A later source
                // cannot improve either maximum once both reach this bound.
                if premiums_only && local_price - ask <= normal_saving.min(open_saving) { break; }
                if let Some(seen) = supply_seen.as_mut().filter(|_| supply >= 0.001 && from != *to) {
                    let unit = &endpoints[index].pool.unit;
                    let stock = &endpoints[index].pool.stock;
                    let entry = seen.origins.entry(unit.clone()).or_default();
                    entry.0 += 1;
                    entry.1 += world.macro_economy.local[stock].goods[*good].inventory;
                    entry.2 += (supply * 1000.).floor() / 1000.;
                    if supply > entry.4 { entry.3 = stock.clone(); entry.4 = supply; }
                }
                if from == *to || supplement > 0. && route == *destination { continue; }
                let cooled = can_chill && fresh_sites.as_ref().unwrap()[index].1;
                if let Some((radius, _, _)) = perishable.filter(|_| !cooled) {
                    let sites = fresh_sites.as_ref().unwrap();
                    let (Some(a), Some(b)) = (sites[index].0, sites[target_index].0) else { continue };
                    if crate::transport::map_data::distance_km(a, b) > radius { continue; }
                }
                // Speculative exchange orders may not trade on a foreign ask
                // before it arrives. Still settle at the live executable ask;
                // dedicated, funded industrial supply orders remain contracts.
                let indicative = if (want_orders || want_bids) && centers[target_index].3.unit != centers[index].3.unit {
                    let sheet=*civil_sheets[index].get_or_insert_with(||world.civil_market_sheet(key,centers[index].0));
                    sheet.map_or(true,|rows|world.macro_economy.trade_index(good)
                        .and_then(|i|rows.get(i)).and_then(Option::as_ref)
                        .is_some_and(|q|quote(markets[index],good,q.unit_centimes)<local_price))
                } else { true };
                let ordinary = indicative && ask < local_price;
                #[cfg(test)]
                if let Some(entry) = oil_ports.as_mut().and_then(|ports| ports.get_mut(from)) {
                    *entry = (if !indicative { "civil_quote" } else if !ordinary { "ask" }
                        else { "policy_or_route" }, ask, supply, None);
                }
                let available = indicative && restock >= 0.001 && supply >= 0.001 && wholesale < local_price;
                let start_offer = stores && indicative && supply >= 0.001 && wholesale < local_price;
                let quote_stock = seek_quote && supply >= 0.001;
                if !ordinary && industrial.is_empty() && curve.fallback.is_empty()
                    && steel_request.is_none() && watch.is_none() && !available && !start_offer && !quote_stock { continue; }
                #[cfg(test)]
                if let Some(t) = &mut trace { t.0 += usize::from(supply >= 0.001); }
                // Economic sanctions decide whether these parties may trade. Only
                // the transport network's actual naval control closes sea routes.
                // Cache local-only routes separately. A cheap ferry must not
                // mask a viable railway, or leak into the next fresh booking.
                let fresh = usize::from(perishable.is_some() && !cooled);
                let modes = if fresh == 1 { FRESH_MODES } else { ModeSet::ALL };
                let source_index = fresh * centers.len() + index;
                let cost = |rate: u64| ask + mass.tonnes(1.) * rate as f64;
                let saving = |route| freight_saving(local_price, ask, mass, need, supply, route);
                if premiums.is_some() {
                    if let Some(rate) = nominal[fresh].get_or_insert_with(|| rates(modes, true))[route].as_ref() {
                        normal_saving = normal_saving.max(saving(rate));
                    }
                }
                // A product-specific ban is not part of the route cache key.
                if check_bans && policy.modes_for_good(from, to, None, good).is_none() {
                    continue;
                }
                let access = if origin_sensitive {
                    &*by_source[source_index].get_or_insert_with(||
                        world.transport.freight_rates_from(route, *destination, modes, false)[route])
                } else {
                    &live[fresh].get_or_insert_with(|| rates(modes, false))[route]
                };
                let Some(rate) = access.as_ref() else { continue };
                if let Some(seen) = supply_seen.as_mut().filter(|_| supply >= 0.001) {
                    seen.routes += 1;
                    seen.floor = Some(seen.floor.map_or(rate.fare, |old| old.min(rate.fare)));
                }
                if !cooled && perishable.is_some_and(|(_, horizon, _)| rate.minutes > horizon as u64) { continue; }
                #[cfg(test)]
                if let Some(t) = &mut trace {
                    if supply >= 0.001 {
                        t.1 += 1;
                        t.3 = t.3.min(rate.fare);
                    }
                }
                let landed = cost(rate.fare);
                #[cfg(test)]
                if let Some(entry) = oil_ports.as_mut().and_then(|ports| ports.get_mut(from)) {
                    if ordinary {
                        entry.0 = if landed >= local_price { "freight_floor" }
                            else if supply < 0.001 { "forward_only" }
                            else { "needs_lot_quote" };
                        entry.3 = Some(rate.fare);
                    }
                }
                if want_premiums { open_saving = open_saving.max(saving(rate)); }
                if !pricing && orders.is_none() && bids.is_none() { continue; }
                let route_units = mass.units_fitting(rate.slots);
                let domestic = endpoints[index].pool.unit == endpoints[target_index].pool.unit;
                let treaty_duties = policy.treaty_duty_schedule(&endpoints[index].customs,
                    &endpoints[target_index].customs, domestic, Some(good)).map(Arc::new);
                let duty_bp = if treaty_duties.is_some() { None } else {
                    *duty_rates[index].get_or_insert_with(|| endpoints[target_index].customs
                        .uniform_rate(&endpoints[index].customs, domestic))
                };
                let offer = |price, bid, quantity| Offer {
                    raj_storage: false, weekly_limit: None, rail_gap: None,
                    baseline: baseline.min(quantity), shift_supply: None, fallback: None, steel_request: None,
                    meal_ticks,
                    source: offset + center_indices[index], target: offset + center_indices[target_index], aggregate: false, pair: (2 * target_index + fresh) * centers.len() + index,
                    origin: Arc::clone(&endpoints[index]), destination: Arc::clone(&endpoints[target_index]),
                    good: Arc::clone(order_good.as_ref().unwrap()), mass, modes, ask: price, bid,
                    margin: bid - price - mass.tonnes(1.) * rate.fare as f64, supply, need: quantity,
                    duty_bp, treaty_duties: treaty_duties.clone(),
                    fare_floor: rate.fare, minutes: rate.minutes, route_units,
                };
                // An empty shelf may have no local price discovery. Keep
                // the cheapest indicative landed offer for actual surplus.
                // No reservation, purchase or income until a trade clears.
                if quote_stock {
                    let units = restock.min(route_units).min(supply);
                    if units >= 0.001 {
                        let value = (units * wholesale).ceil() as i64;
                        let freight = mass.tonnes(units).ceil() * rate.fare as f64;
                        let duty = treaty_duties.as_ref().map_or_else(||
                            endpoints[target_index].customs.duty_from(&endpoints[index].customs, domestic, value),
                            |schedule| schedule.total(value));
                        replacement = replacement.min((value as f64 + freight + duty as f64) / units);
                    }
                }
                if pricing { continue; }
                // Apply the one-slot floor before allocating a candidate
                // during settlement. Indicative and forward bids use their
                // own volumes and are never filtered by today's inventory.
                let viable = |price: f64, bid: f64, quantity: f64| {
                    if inbound.is_none() { return true; }
                    let units = supply.min(uncovered(quantity, urgent, incoming, near));
                    can_pay_freight(units, price, bid, mass, rate.fare, duty_bp)
                };
                #[cfg(test)]
                if let Some(t) = &mut trace {
                    t.2 += usize::from((available && viable(wholesale, local_price, restock))
                        || (ordinary && viable(ask, local_price, need)));
                }
                if start_offer {
                    let ceiling = local_price.min(market.goods[*good].unit_price());
                    if wholesale < ceiling && can_pay_freight(supply.min(start - incoming),
                        wholesale, ceiling, mass, rate.fare, duty_bp) {
                        if let Some(list) = orders.as_mut() {
                            let mut order = offer(wholesale, ceiling, start);
                            // All inbound, including today's other purchases,
                            // covers the single lot regardless of arrival date.
                            order.baseline = 0.;
                            list.push(order);
                        }
                    }
                }
                if !regular { continue; }
                if let Some((volume, ceiling)) = watch {
                    if indicative && wholesale < ceiling && can_pay_freight(supply.min(volume - incoming),
                        wholesale, ceiling, mass, rate.fare, duty_bp) {
                        if let Some(list) = orders.as_mut() {
                            let mut order = offer(wholesale, ceiling, volume);
                            // No urgent tranche. Every previously booked cargo,
                            // including late coal, counts against this one lot.
                            order.baseline = 0.;
                            list.push(order);
                        }
                    }
                }
                if available && viable(wholesale, local_price, restock) && (!ordinary || wholesale < ask) && industrial.last().is_none_or(|&(quantity, _)| quantity < restock)
                    && local_price - wholesale - mass.tonnes(1.) * rate.fare as f64 > 0. {
                    if let Some(list) = orders.as_mut() {
                        let mut order = offer(wholesale, local_price, restock);
                        order.raj_storage = raj_storage;
                        if raj_storage { order.weekly_limit = Some(0.); }
                        list.push(order);
                    }
                }
                // A separate non-binding inquiry for an active rubber district.
                // It never enters the dispatch auction or the stock count.
                if rubber && potential && from != *to {
                    for &(weekly, maximum, bid) in &curve.fallback {
                        if weekly <= incoming || landed >= bid { continue; }
                        let paid = inbound.as_ref().and_then(|b| b.paid_rubber.get(*key)).copied().unwrap_or_default();
                        let Some((_, cap)) = world.macro_economy.rubber_buyer(key, bid, incoming, paid, &world.ledger) else { continue };
                        let volume = maximum.min(cap);
                        let open = (volume - incoming).min(route_units);
                        if !can_pay_freight(open, ask, bid, mass, rate.fare, duty_bp) { continue; }
                        let mut request = offer(ask, bid, volume);
                        request.fallback = Some(volume - incoming);
                        let value = (open * ask).ceil() as i64;
                        let cost = (value as f64 + request.duties(value) as f64
                            + mass.tonnes(open).ceil() * rate.fare as f64) / open;
                        alternatives.push((cost, request));
                    }
                }
                // Stock only. Never turn a slot minimum into a commission
                // against prospective output, or into a second urgent order.
                if let Some(list) = orders.as_mut() {
                    for &(weekly, maximum, bid) in &curve.fallback {
                        let open = maximum - incoming;
                        if weekly > incoming && supply >= 0.001 && wholesale < bid {
                            if let Some(seen) = &mut supply_seen {
                                for request in rubber_requests.iter().filter(|r| r.bid == bid) {
                                    request.record(&mut seen.rubber, wholesale, rate.fare,
                                        supply.min(open).min(route_units));
                                }
                            }
                        }
                        if weekly <= incoming || wholesale >= bid
                            || !can_pay_freight(supply.min(open), wholesale, bid, mass, rate.fare, duty_bp) { continue; }
                        let mut retry = offer(wholesale, bid, maximum);
                        retry.fallback = Some(open);
                        if let Some(seen) = &mut supply_seen { seen.retries += 1; }
                        list.push(retry);
                    }
                    if let Some(r) = &steel_request {
                        let open = r.maximum - incoming;
                        if wholesale < r.bid && can_pay_freight(supply.min(open), wholesale, r.bid, mass, rate.fare, duty_bp) {
                            let mut retry = offer(wholesale, r.bid, r.maximum);
                            retry.fallback = Some(open);
                            retry.steel_request = Some(Arc::clone(r));
                            if let Some(seen) = &mut supply_seen { seen.retries += 1; }
                            list.push(retry);
                        }
                    }
                }
                for (is_restock, (quantity, bid)) in industrial.iter().copied().map(|o| (true, o))
                    .chain(ordinary.then_some((false, (need, local_price))))
                {
                    // New output must stand on its own prices. Surplus discounts
                    // can apply only to physical stock in an executable contract.
                    // The cheapest indicative workshop can fail the one-slot minimum.
                    // Retry executable routes for the SAME funded order. Coke
                    // workshops at the cheap indicative origin may lose at the
                    // actual departure window or the rounded freight slot.
                    let try_alternatives = (*good == "machinery" && machine_works.contains(centers[index].0))
                        || (*good == "coke" && is_restock && potential);
                    if ranked_industry {
                        let source = (centers[index].0, *good);
                        let capacity = named_outputs.get(&source).copied();
                        // A shared shelf cannot identify an anonymous order after reload.
                        // Leave any registered line to its own capacity and crew checks.
                        let shop = !registered_metals.contains(&source) && operating_workshops.contains(&source);
                        if potential && (capacity.is_some() || shop) && landed < bid {
                            let units = quantity.min(route_units).min(capacity.map_or(f64::INFINITY, |q| supply + q));
                            if units >= 0.001 {
                                let mut candidate = offer(ask, bid, quantity);
                                candidate.shift_supply = capacity;
                                let value = (units * ask).ceil() as i64;
                                let cost = (value as f64 + candidate.duties(value) as f64
                                    + mass.tonnes(units).ceil() * rate.fare as f64) / units;
                                if capacity.is_some() || metal_lots && metals::recipe(good).is_some() {
                                    alternatives.push((cost, candidate));
                                } else if best.as_ref().is_none_or(|(old, _)| cost < *old) {
                                    best = Some((cost, candidate));
                                }
                            }
                        }
                    } else if try_alternatives && want_bids && landed < bid {
                        let candidate = offer(ask, bid, quantity);
                        let units = quantity.min(route_units);
                        if units >= 0.001 {
                            let value = (units * ask).ceil() as i64;
                            let cost = (value + candidate.duties(value)) as f64
                                + mass.tonnes(units).ceil() * rate.fare as f64;
                            alternatives.push((cost / units, candidate));
                        }
                    } else if potential && landed < bid && best.as_ref().is_none_or(|(cost,_)| landed < *cost) {
                        let candidate = offer(ask, bid, quantity);
                        let lot = quantity.min(route_units);
                        if lot >= 0.001 {
                            let duty = candidate.duties((ask * lot).ceil() as i64);
                            let delivered = landed + duty as f64 / lot;
                            if delivered < bid && best.as_ref().is_none_or(|(cost,_)| delivered < *cost) {
                                best = Some((delivered, candidate));
                            }
                        }
                    }
                    if supply < 0.001 { continue; }
                    let price = if is_restock { wholesale } else { ask };
                    if price + mass.tonnes(1.) * rate.fare as f64 >= bid || !viable(price, bid, quantity) { continue; }
                    if let Some(list) = orders.as_mut() {
                        let mut order = offer(price, bid, quantity);
                        if is_restock && domestic {
                            order.rail_gap = rail_gap.filter(|&(price, gap)| price == bid && gap > incoming)
                                .map(|(_, gap)| gap);
                        }
                        order.raj_storage = raj_storage && !is_restock;
                        if !is_restock && *good == "kerosene" {
                            order.weekly_limit = Some(if raj_storage { 0. } else { restock.max(0.) });
                        }
                        list.push(order);
                    }
                }
            }
            if let (Some(row), Some(seen)) = (inquiry, supply_seen) { let _ = row.supply.set(seen); }
            #[cfg(test)]
            if let Some(ports) = oil_ports {
                eprintln!("B3 D{} market={key} kerosene_preauction bid_centimes_t={local_price} stage_ask_spare_t_floor_per_slot={ports:?}",
                    world.clock.current_day());
            }
            #[cfg(test)]
            if let Some((stock, routes, affordable, fare)) = trace {
                println!("after close {good} extra {supplement} total {need} bid {local_price} priced stock/routes/fare screen {stock}/{routes}/{affordable} minimum slot {:?}",
                    (fare != u64::MAX).then_some(fare));
            }
            if supplement > 0. && orders.as_ref().is_some_and(|v| v.len() > prior) {
                meals = None;
            }
            if replacement.is_finite() && replacement > local_price {
                replacements.push(((*key).to_owned(), (*good).to_owned(), replacement));
            }
            if let Some(list) = bids.as_mut() {
                // Rank by full indicative cost. At clearing at most one
                // profitable alternative can use the destination's order.
                if ranked_industry { alternatives.extend(best.take()); }
                alternatives.sort_by(|a, b| a.0.total_cmp(&b.0));
                list.extend(alternatives.into_iter().map(|(_, offer)| offer));
                if let Some((_, offer)) = best { list.push(offer); }
            }
            if normal_saving > open_saving {
                if let Some(changes) = premiums.as_mut() {
                    // A missing low-cost replenishment matters in proportion to the missing stock buffer.
                    let premium = premium_gap(normal_saving, open_saving, target, physical);
                    changes.entry((*key).into()).or_default().insert((*good).into(), premium);
                }
            }
        }
        (orders, bids, premiums, replacements)
    };
    let results: Vec<_> = if only_target.is_some() {
        centers.iter().position(|(key, ..)| Some(*key) == only_target)
            .map(match_target).into_iter().collect()
    } else {
        (0..centers.len()).into_par_iter().with_min_len(4).map(match_target).collect()
    };
    super::step::detail_since("match.destinations", started);
    if let Some(out) = orders.as_mut() {
        out.reserve(results.iter().filter_map(|r| r.0.as_ref()).map(Vec::len).sum());
    }
    for (sales, restocks, changes, replacements) in results {
        replacement_quotes.extend(replacements);
        if let (Some(out), Some(rows)) = (orders.as_mut(), sales) { out.extend(rows); }
        if let (Some(out), Some(rows)) = (bids.as_mut(), restocks) { out.extend(rows); }
        if let (Some(out), Some(rows)) = (premiums.as_mut(), changes) {
            for (center, goods) in rows { out.entry(center).or_default().extend(goods); }
        }
    }
    replacement_quotes
}
