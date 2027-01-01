//! Transport reservations use half-open GameClock intervals on physical segments.
use super::{map_data, ModeSet, Route, RouteError, RouteLeg, SegmentAvailability, TransportMode, TransportNetwork, TransportRequest};
use crate::formal_bootstrap::WorldSources;
use crate::formal_clock::MINUTES_PER_DAY;
mod fleet;
mod canal;
mod heavy;
mod roads;
pub(super) mod decks;
mod wear;
mod bridge_damage;
mod meeting;
pub(crate) use meeting::Meeting;
mod susu;
mod steel;
#[cfg(test)]
mod waterway_tests;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::{Arc, RwLock}};

#[derive(Clone, Serialize, Deserialize)]
pub struct Plan {
    #[serde(default,skip_serializing_if="Option::is_none")]
    crossing:Option<decks::Crossing>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub(crate) heavy:BTreeMap<usize,(u64,u32)>,
    #[serde(with = "shared_route")]
    route: Arc<Route>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    naval_origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    steam_vessel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    liner_fuel_fare: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bunker_calls: BTreeMap<usize, BunkerCall>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pooled_steam: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    tier_berths: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    insured_merchant: bool,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    freight_gates: bool,
    load: u32,
    departure: i64,
    windows: Vec<Window>,
    #[serde(default)]
    congestion_tariff: bool,
    #[serde(default)]
    service_limits: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct BunkerCall {
    pub unit: String,
    pub center: String,
    pub good: String,
    pub kg: i64,
    pub estimate: i64,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Window {
    starts: i64,
    ends: i64,
}

// Share immutable legs across speculative quotes. Keep the original
// native representation, including for restored and historical services.
mod shared_route {
    use super::*;
    pub fn serialize<S: serde::Serializer>(route: &Route, serializer: S) -> Result<S::Ok, S::Error> {
        route.serialize(serializer)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Arc<Route>, D::Error> {
        Route::deserialize(d).map(Arc::new)
    }
}

// The 1892 postal calls on January 16 and 22 supply a phase difference
// only. Anchor the model at day zero, without backdating a 1900 sailing.
fn black_sea_departure(leg: &RouteLeg, minute: i64) -> Option<i64> {
    let repeat = 14 * MINUTES_PER_DAY;
    let phase = if leg.from == super::historical::BATUM_PORT { 6 * MINUTES_PER_DAY } else { 0 };
    minute.checked_add((phase - minute.rem_euclid(repeat)).rem_euclid(repeat))
}

fn next_liner_sailing(route: &Route, minute: i64) -> Option<i64> {
    let key = route.carrier_account_id.as_ref()?.bytes().chain(route.from.bytes())
        .chain(route.to.bytes()).fold(0u64, |h,b| h.wrapping_mul(131).wrapping_add(u64::from(b)));
    let week = 7 * MINUTES_PER_DAY;
    let phase = (key % 7) as i64 * MINUTES_PER_DAY;
    minute.checked_add((phase - minute.rem_euclid(week)).rem_euclid(week))
}

impl Plan {
    pub fn route(&self) -> &Route { &self.route }
    pub(crate) fn with_bunker_calls(mut self, calls: BTreeMap<usize, BunkerCall>) -> Self {
        self.bunker_calls = calls;
        self
    }
    pub(crate) fn with_merchant_cover(mut self, insured: bool) -> Self {
        self.insured_merchant = insured;
        self
    }
    pub(crate) fn merchant_cover(&self) -> bool { self.insured_merchant }
    pub(crate) fn pooled_steam(&self) -> bool { self.pooled_steam }
    pub(crate) fn bunker_stops(&self) -> impl Iterator<Item = (&str, &BunkerCall)> {
        self.bunker_calls.iter().map(|(&i, call)| (self.route.legs[i].from.as_str(), call))
    }
    fn with_quay_at(&self, leg: usize) -> bool {
        self.liner_fuel_fare.is_some() || self.bunker_calls.contains_key(&leg)
    }

    /// Bind a carrier to this booking only. Quoting never posts a payment.
    pub fn with_carrier_account(mut self, account_id: impl Into<String>) -> Self {
        Arc::make_mut(&mut self.route).carrier_account_id = Some(account_id.into());
        if self.pooled_steam {
            // A separately selected named vessel must tender its own real bunker.
            self.pooled_steam = false;
            self.bunker_calls.clear();
        }
        self
    }

    /// Explicit engineering reference for a named sea carrier; no profile is
    /// inferred from a country, port or an unclassified freight service.
    pub fn with_steam_vessel(mut self, vessel: impl Into<String>) -> Self {
        self.steam_vessel = Some(vessel.into());
        self
    }

    pub(crate) fn quoted_bunker_fare(&self) -> Option<i64> { self.liner_fuel_fare }

    pub fn steam_vessel(&self) -> Option<&str> { self.steam_vessel.as_deref() }

    pub(crate) fn naval_origin(&self) -> &str { self.naval_origin.as_deref().unwrap_or(&self.route.from) }
    pub fn load_units(&self) -> u32 { self.load }
    pub fn departure_minute(&self) -> i64 { self.departure }
    // Port transfers and loading stay warm. Only a wait at the first quay counts.
    pub(crate) fn initial_quay_wait(&self)->Option<(i64,i64)> {
        use super::TransportMode::{Shipping,PortTransfer};
        let (ready,index)=match self.route.legs.first()?.mode {
            Shipping=>(self.departure,0),
            PortTransfer if self.route.legs.get(1)?.mode==Shipping=>(self.windows.first()?.ends,1),
            _=>return None,
        };
        Some((ready,self.windows.get(index)?.starts))
    }

    pub fn first_departure_minute(&self) -> i64 {
        self.windows.first().map_or(self.departure, |window| window.starts)
    }
    pub fn arrival_minute(&self) -> i64 {
        self.windows.last().map_or(self.departure, |window| window.ends)
    }

    pub(crate) fn leg_fare(&self, index: usize) -> i64 {
        let leg = &self.route.legs[index];
        let base = i64::from(leg.profile.cost_units) * i64::from(self.load);
        let ready = if index == 0 { self.departure } else { self.windows[index - 1].ends };
        let first_liner_leg = self.liner_fuel_fare.is_some() && leg.mode == TransportMode::Shipping
            && !self.route.legs[..index].iter().any(|l| l.mode == TransportMode::Shipping);
        // A future timetabled departure on an empty berth is not congestion.
        let ready = if leg.segment_id == super::BLACK_SEA {
            black_sea_departure(leg, ready).unwrap_or(ready)
        } else if first_liner_leg { next_liner_sailing(&self.route, ready).unwrap_or(ready) }
            else { ready };
        let duration = i64::from(leg.profile.travel_minutes);
        let wait = (self.windows[index].starts - ready).clamp(0, duration);
        // Queueing increases the booking quote up to 25% of that leg's base rate.
        let supplement = if self.congestion_tariff && duration > 0 && wait > 0 {
            (i128::from(base) * i128::from(wait) / (4 * i128::from(duration))) as i64
        } else { 0 };
        let bunker = if self.pooled_steam { self.bunker_calls.get(&index).map_or(0, |c| c.estimate) }
            else { self.liner_fuel_fare.map_or(0, |total| {
            if first_liner_leg {
                total - self.bunker_calls.values().map(|call| call.estimate).sum::<i64>()
            } else {
                self.bunker_calls.get(&index).map_or(0, |call| call.estimate)
            }
        }) };
        base.saturating_add(supplement).saturating_add(bunker).saturating_add(self.gate_due(index))
    }

    pub fn fare_centimes(&self) -> i64 {
        (0..self.route.legs.len()).map(|i| self.leg_fare(i)).fold(0, i64::saturating_add)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Status { Scheduled, Moving, Returning, Held, Arrived }

impl Status {
    fn aboard(self) -> bool { matches!(self, Self::Moving | Self::Returning) }

    // An interception reverses a voyage before custody changes at the safe stop.
    fn inbound_eta(self, arrival: i64) -> Option<i64> {
        match self {
            Self::Scheduled | Self::Moving | Self::Arrived => Some(arrival),
            Self::Returning | Self::Held => None,
        }
    }
}

pub(crate) struct ReservedLeg<'a> {
    pub id: u64,
    pub leg: &'a RouteLeg,
    pub load_units: u32,
    pub starts: i64,
    pub ends: i64,
    pub moving: bool,
    pub traffic: Traffic,
}

/// One physical limit covers both directions. A directional mixed service
/// provides seats for half its nominal slots (development assumption).
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Traffic {
    #[default]
    Passenger,
    PlayerFreight,
    Migration,
    Trade,
    PriorityFreight,
}

impl Traffic {
    pub(super) fn seats(self) -> bool { matches!(self, Self::Passenger | Self::Migration) }
    fn visible(self) -> bool { matches!(self, Self::Passenger | Self::PlayerFreight) }
}

/// With no historical fleet roster, each directional service can take three quarters
/// of the nominal line slots, with up to two thirds for cargo and one half for seats.
#[derive(Clone, Copy, Debug)]
pub struct ServiceCapacity {
    pub line_limit: u32,
    pub service_limit: u32,
    pub cargo_limit: u32,
    pub seat_limit: u32,
    pub line_used: u32,
    pub service_used: u32,
    pub cargo_used: u32,
    pub seats_used: u32,
}

impl ServiceCapacity {
    pub(super) fn nominal(n: u32) -> Self {
        Self { line_limit: n, service_limit: n - n / 4, cargo_limit: n - n / 3, seat_limit: n.div_ceil(2),
            line_used: 0, service_used: 0, cargo_used: 0, seats_used: 0 }
    }

    pub(super) fn class_limit(&self, traffic: Traffic) -> u32 {
        if traffic.seats() { self.seat_limit } else { self.cargo_limit }
    }

    // Packing and handling improve the directional freight allowance. Seats and
    // the shared physical track/berth limit still compete under the same rules.
    pub(super) fn with_freight_technology(n: u32, basis_points: u64) -> Self {
        let mut limits = Self::nominal(n);
        let gain = (u64::from(limits.cargo_limit) * basis_points.min(10_000)).div_ceil(10_000);
        limits.cargo_limit = n.min(limits.cargo_limit.saturating_add(gain as u32));
        limits.service_limit = limits.service_limit.max(limits.cargo_limit);
        limits
    }

    fn admits(&self, load: u32, traffic: Traffic, service_limits: bool) -> bool {
        let class_used = if traffic.seats() { self.seats_used } else { self.cargo_used };
        load <= self.line_limit.saturating_sub(self.line_used) && (!service_limits ||
            load <= self.service_limit.saturating_sub(self.service_used) && load <= self.class_limit(traffic).saturating_sub(class_used))
    }
}

// Sum of the 27 retired transport allowances in the frozen legacy catalogue
// (formal_tech::LEGACY_BOOKED_TRANSPORT_BP). Never a live quote allowance.
const MAX_BOOKED_LEGACY_BP: u16 = 2160;

// Departure is an observed transport event, never a proxy for food receipt.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FirstBoard {
    Awaiting,
    At(i64),
    // The old format can prove motion, but not its first timestamp.
    EarlierUnknown,
    // Neither "never departed" nor "departed" is defensible from this old slot.
    LegacyUnknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MigrationJourney {
    pub anchor: u64, // first *observed* reservation for a legacy row
    pub legacy: bool,
    pub paid: bool, // set for an upgraded old row only by the manifest's real ticket
    pub first: FirstBoard,
}

impl MigrationJourney {
    fn board(&mut self, minute: i64) {
        self.first = match self.first {
            FirstBoard::Awaiting => FirstBoard::At(minute),
            FirstBoard::LegacyUnknown => FirstBoard::EarlierUnknown,
            previous => previous,
        }
    }

    pub(crate) fn valid_at(&self, reservation: u64, minute: i64) -> bool {
        self.anchor != 0 && self.anchor <= reservation && (self.legacy || self.paid) && match self.first {
            FirstBoard::At(at) => !self.legacy && (0..=minute).contains(&at),
            FirstBoard::Awaiting => !self.legacy,
            FirstBoard::EarlierUnknown | FirstBoard::LegacyUnknown => self.legacy,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MigrationRailBook {
    // Sealed before the first split. Rebooking and later concessions cannot
    // append new debts. An empty successfully posted batch is still performed.
    pub(crate) contracted: BTreeSet<usize>,
    pub(crate) posted: BTreeMap<usize,[i64;2]>,
}
impl MigrationRailBook {
    pub(crate) fn unpaid(&self)->impl Iterator<Item=usize>+'_ {
        self.contracted.iter().copied().filter(|i|!self.posted.contains_key(i))
    }
}

#[derive(Serialize, Deserialize)]
struct Reservation {
    #[serde(default,skip_serializing_if="Option::is_none")]
    road_booked:Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    journey: Option<MigrationJourney>,
    // Sparse, original-leg host/investor actuals; zero-valued atomic batches
    // also matter to recovery. Travels with the physical contract, not the census.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    migration_rail_book: Option<MigrationRailBook>,
    // Physical boarding observed, immediately interrupted before leaving this
    // sea terminal. A merely Scheduled/denied attempt cannot provide this.
    #[serde(default,skip_serializing_if="Option::is_none")]
    migration_instant_hold:Option<i64>,
    plan: Plan,
    freight: bool,
    #[serde(default)]
    traffic: Traffic,
    leg: usize,
    status: Status,
    stop_at_next: bool,
    // The original contract and booked windows stay intact. A naval interception
    // turns the ship back from its actual position, not from the departure port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intercepted_at: Option<i64>,
    // Attached only to an actual civilian booking returning from a new live denial.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    merchant_casualty: bool,
    // A legacy save may have paid for a directional slot under a released
    // technology allowance. Store that provenance on the occupied leg only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    booked_legacy_bp: BTreeMap<usize, u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public_bunker_paid: Option<(usize, i64)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) public_fare_earned: bool,
}

impl Reservation {
    fn claimable_merchant(&self) -> bool {
        self.traffic == Traffic::Trade || self.traffic == Traffic::PlayerFreight && self.plan.insured_merchant
    }

    fn return_minute(&self) -> Option<i64> {
        let intercepted = self.intercepted_at?;
        let elapsed = intercepted.checked_sub(self.plan.windows.get(self.leg)?.starts)?;
        intercepted.checked_add(elapsed)
    }

    fn next_event(&self) -> Option<i64> {
        let window = self.plan.windows.get(self.leg)?;
        match self.status {
            Status::Scheduled => Some(window.starts),
            Status::Moving => Some(window.ends),
            Status::Returning => self.return_minute(),
            _ => None,
        }
    }

    fn occupies(&self, index: usize) -> bool {
        if self.status == Status::Returning { index == self.leg } else {
            matches!(self.status, Status::Scheduled | Status::Moving) && index >= self.leg
                && (!self.stop_at_next || index == self.leg)
        }
    }

    fn occupied_window(&self, index: usize) -> Window {
        let mut window = self.plan.windows[index];
        if index == self.leg {
            if let Some(returns) = self.return_minute() { window.ends = window.ends.max(returns); }
        }
        window
    }

    fn spent_return_fare(&self) -> i64 {
        let loaded = self.public_bunker_paid.filter(|&(index, _)| index == self.leg)
            .map_or(0, |(_, amount)| amount);
        let Some(returns) = self.return_minute() else { return loaded };
        let window = self.plan.windows[self.leg];
        let duration = window.ends - window.starts;
        // Pay for the outward and return travel at the booked rate, up to the
        // prepaid leg fare. No refund is due before the ship actually docks.
        let used = (returns - window.starts).min(duration);
        let bunker_cap = if self.plan.pooled_steam {
            self.plan.bunker_calls.get(&self.leg).map_or(0, |c| c.estimate)
        } else { 0 };
        let earned = self.plan.leg_fare(self.leg) - bunker_cap;
        loaded + ((i128::from(earned) * i128::from(used)
            + i128::from(duration) - 1) / i128::from(duration)) as i64
    }

    fn station(&self) -> &str {
        self.plan.route.legs.get(self.leg).map_or(&self.plan.route.to, |leg| &leg.from)
    }
}

#[derive(Serialize, Deserialize)]
pub struct OperationsState {
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    wear:BTreeMap<String,wear::Wear>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    roads:Vec<roads::Road>,
    // A stamped slot may not silently lose individual migration manifests.
    #[serde(default)]
    migration_journey_version: u8,
    // New bookings at or above this cut are never pre-upgrade receipts with
    // an unknowable outcome. The only earlier ones we claim are the paid
    // manifests actually open and validated at upgrade (bounded at admission).
    #[serde(default)]
    migration_audit_from:u64,
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")]
    migration_legacy_paid:BTreeSet<u64>,
    #[serde(default)]
    canal_passages:[canal::Through;2],
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    regauged:BTreeMap<String,u32>,
    next_id: u64,
    closed: BTreeSet<String>,
    #[serde(default)]
    restrictions: BTreeMap<String, SegmentAvailability>,
    /// Slots of installed rail infrastructure still awaiting paid reconstruction.
    /// Independent of orders closing the same segment for other reasons.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rail_out_of_service: BTreeMap<String, u32>,
    // Only upgraded lines need a record. Values are exact released capacity
    // profiles, including the initial value needed by older paid contracts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    installed_capacity: BTreeMap<String, Vec<u32>>,
    // Completed additional berths, a bounded counter per physical transfer
    // edge. A legacy track-capacity upgrade did not purchase an extra berth.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    installed_berths: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "fleet::Fleet::empty")]
    fleet: fleet::Fleet,
    reservations: BTreeMap<u64, Reservation>,
}

impl Default for OperationsState {
    fn default() -> Self {
        Self { wear:BTreeMap::new(), roads:Vec::new(), migration_journey_version:2, migration_audit_from:1, migration_legacy_paid:BTreeSet::new(), regauged:Default::default(),canal_passages:Default::default(), rail_out_of_service: BTreeMap::new(), fleet: Default::default(), next_id: 1, closed: BTreeSet::new(), restrictions: BTreeMap::new(), installed_capacity: BTreeMap::new(), installed_berths: BTreeMap::new(), reservations: BTreeMap::new() }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FreightAccess {
    pub fare: u64,
    pub slots: u32,
    pub minutes: u64,
}

pub struct ActiveVehicle<'a> {
    pub reservation_id: u64,
    /// Port handling immediately before or after a booked sea leg.
    pub alongside_seaport: Option<&'a str>,
    pub segment_id: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub mode: TransportMode,
    pub progress: f32,
    pub freight: bool,
}

// Piecewise-constant booked load, after each minute boundary. Four classes cover
// the two directions and their passenger/freight services on the same physical line.
#[derive(Default)]
struct CapacityCalendar {
    changes: Vec<(i64, [i64; 4])>,
}

impl CapacityCalendar {
    fn split(&mut self, minute: i64) -> usize {
        match self.changes.binary_search_by_key(&minute, |&(at, _)| at) {
            Ok(index) => index,
            Err(index) => {
                let before = index.checked_sub(1).map_or([0; 4], |i| self.changes[i].1);
                self.changes.insert(index, (minute, before));
                index
            }
        }
    }

    fn adjust(&mut self, interval: Window, class: usize, delta: i64) {
        let first = self.split(interval.starts);
        let end = self.split(interval.ends);
        for (_, used) in &mut self.changes[first..end] {
            used[class] += delta;
        }
        // Only the endpoints can have become redundant.
        for i in [end, first] {
            let before = i.checked_sub(1).map_or([0; 4], |j| self.changes[j].1);
            if self.changes[i].1 == before { self.changes.remove(i); }
        }
    }

    fn earliest(&self, starts: i64, duration: i64, latest: i64, admits: impl Fn([i64; 4]) -> bool) -> Option<i64> {
        let i = self.changes.partition_point(|&(minute, _)| minute <= starts);
        let initial = i.checked_sub(1).map_or([0; 4], |j| self.changes[j].1);
        let mut candidate = admits(initial).then_some(starts);
        for &(minute, used) in &self.changes[i..] {
            if candidate.is_some_and(|at| minute - at >= duration) { return candidate; }
            if candidate.is_none() && minute > latest { return None; }
            if !admits(used) {
                candidate = None;
            } else if candidate.is_none() {
                if minute > latest { return None; }
                candidate = Some(minute);
            }
        }
        candidate
    }
}

#[derive(Clone)]
pub(crate) struct BulkRoute {
    heavy:BTreeMap<usize,(u64,u32)>,
    pub route: Arc<Route>,
    pub(crate) lines: Vec<usize>,
    departures: Vec<usize>,
    pub ceiling: u32,
}

// One predecessor tree serves all ordinary one-slot probes from this station.
// Match the reverse freight quotation: minimize posted fare first and
// transit minutes second. Passenger journey planning is independent.
struct BulkTree(Vec<BulkNode>);

/// Scoped to one clearing. Fuel at a departure quay can change between
/// clearings and must never enter the persistent physical route cache.
#[derive(Default)]
pub(crate) struct BunkerRoutes {
    calls: BTreeMap<(usize, usize, u32), bool>,
    trees: BTreeMap<(usize, u8, u32, BTreeSet<String>), BulkTree>,
}

// Keep the wider-path distance in the same space as the old optional
// predecessor pair. No predecessor for the root or unreachable stations.
#[derive(Clone, Copy)]
struct BulkNode {
    parent: usize,
    edge: usize,
    minutes: u64,
}

impl BulkTree {
    fn build(net: &TransportNetwork, start: usize, technology: &[u64], load: u32) -> Self {
        Self::for_traffic(net, start, technology, load, Traffic::Trade)
    }

    fn for_traffic(net: &TransportNetwork, start: usize, technology: &[u64], load: u32, traffic: Traffic) -> Self {
        Self::filtered(net, start, technology, load, traffic, |_, _| true)
    }

    fn filtered(net: &TransportNetwork, start: usize, technology: &[u64], load: u32, traffic: Traffic,
        mut allowed: impl FnMut(usize,usize)->bool) -> Self {
        use std::{cmp::Reverse, collections::BinaryHeap};
        let minimize_fare = load == 1 && traffic == Traffic::Trade;
        let mut nodes = vec![BulkNode { parent: usize::MAX, edge: usize::MAX, minutes: u64::MAX }; net.nodes.len()];
        nodes[start].minutes = 0;
        let mut costs = vec![(u64::MAX, u64::MAX); net.nodes.len()];
        costs[start] = (0, 0);
        let mut queue = BinaryHeap::from([Reverse(((0_u64, 0_u64), start))]);
        while let Some(Reverse(((fare, minutes), node))) = queue.pop() {
            if costs[node] != (fare, minutes) { continue; }
            for arc in &net.outgoing[node] {
                let edge = &net.segments[arc.segment];
                // The primary bulk route minimizes fare then minutes. Merchant and wider routes
                // use routing::search's exact (minutes, node) ordering.
                let next = (if minimize_fare { fare + u64::from(edge.profile.cost_units) } else { 0 },
                    minutes + u64::from(edge.profile.travel_minutes));
                if next >= costs[arc.to] || !ModeSet::ALL.contains(edge.mode)
                    || net.bridge_limits.get(&edge.id).is_some_and(|&kg|traffic!=Traffic::Trade
                        || decks::EMPTY_KG+1000*u64::from(load.saturating_sub(1))>=u64::from(kg))
                    || !net.availability[arc.segment].supports(load)
                    || net.freight_limits(arc.segment, edge.profile.capacity_units,
                        technology.get(node).copied().unwrap_or(0)).class_limit(traffic) < load
                    || !allowed(node, arc.segment) { continue; }
                nodes[arc.to] = BulkNode { parent: node, edge: arc.segment, minutes: next.1 };
                costs[arc.to] = next;
                queue.push(Reverse((next, arc.to)));
            }
        }
        Self(nodes)
    }

    fn path(&self, net: &TransportNetwork, start: usize, end: usize) -> Option<Vec<(usize, usize, usize)>> {
        let to = &net.nodes[end].id;
        if start == end || net.outgoing[end].is_empty() && net.catalogue.known(to) { return None; }
        let mut path = Vec::new();
        let mut node = end;
        while node != start {
            let step = self.0[node];
            if step.parent == usize::MAX { return None; }
            path.push((step.parent, step.edge, node));
            node = step.parent;
        }
        path.reverse();
        Some(path)
    }
}

// Destination-rooted shortest paths in finalized Dijkstra order. A
// capacity-only change can propagate new bottlenecks without a new search.
struct RateTree {
    rates: Arc<Vec<Option<FreightAccess>>>,
    edges: Vec<(usize, usize, usize)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SteamFreightTable {
    schema: String,
    as_of: String,
    fuel_good: String,
    rail_service_batches: Vec<RailSteamBatch>,
    rail_train_loads: Vec<RailTrainLoad>,
    sea_passage_profiles: Vec<SteamPassageProfile>,
    cargo_handling: Vec<SteamCargoHandling>,
    berth_groups: Vec<SteamBerthGroup>,
    berth_tiers: Vec<SteamBerthTier>,
}

#[derive(Deserialize)]
struct RailSteamBatch { pm_id: String, revenue_tonne_km: u32, coal_kg: u32 }
#[derive(Deserialize)]
struct RailTrainLoad { service: String, mean_revenue_cargo_kg_per_train: u32 }
#[derive(Deserialize)]
struct SteamPassageProfile {
    vessel: String, deadweight_kg: u32, passage_speed_milli_knots: u32, coal_kg_per_24h_underway: u32,
}
#[derive(Deserialize)]
struct SteamCargoHandling {
    port_id: String, vessel: String, operation: String, load: String, working_minutes: u32,
}
#[derive(Deserialize)]
struct SteamBerthGroup {
    polity_id: String, gateway: String, wharf: String, vessel_class: String, simultaneous_slots: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SteamBerthTier { minimum_transfer_capacity: u32, simultaneous_slots: u32 }

struct BerthPool { slots: u32, explicit: bool, bookings: CapacityCalendar }

impl SteamFreightTable {
    fn load() -> io::Result<Self> {
        let table: Self = serde_json::from_str(include_str!("../../../../data/transport_v2/steam_freight_profiles_1900.json"))?;
        let mut ships = BTreeSet::new();
        let mut wharves = BTreeSet::new();
        if table.schema != "wwo.transport_v2.steam_freight.v1" || table.as_of != "1900-01-01" || table.fuel_good != "coal"
            || table.rail_service_batches.iter().any(|r| r.pm_id.is_empty() || r.revenue_tonne_km == 0 || r.coal_kg == 0)
            || table.rail_train_loads.iter().any(|r| r.service.is_empty() || r.mean_revenue_cargo_kg_per_train == 0)
            || table.sea_passage_profiles.iter().any(|r| r.vessel.is_empty() || !ships.insert(&r.vessel)
                || r.deadweight_kg == 0 || r.passage_speed_milli_knots == 0 || r.coal_kg_per_24h_underway == 0)
            || table.cargo_handling.iter().any(|r| r.port_id.is_empty() || r.vessel.is_empty()
                || r.operation.is_empty() || r.load.is_empty() || r.working_minutes == 0)
            || table.berth_tiers.first().is_none_or(|tier| tier.minimum_transfer_capacity != 1)
            || table.berth_tiers.iter().any(|tier| tier.simultaneous_slots == 0)
            || table.berth_tiers.windows(2).any(|w| w[0].minimum_transfer_capacity >= w[1].minimum_transfer_capacity
                || w[0].simultaneous_slots >= w[1].simultaneous_slots)
            || table.berth_groups.iter().any(|r| r.polity_id.is_empty() || r.gateway.is_empty() || r.wharf.is_empty()
                || r.vessel_class != "ocean_steamer" || r.simultaneous_slots == 0
                || !wharves.insert((&r.polity_id, &r.gateway, &r.wharf)))
        {
            return Err(invalid("无效的蒸汽货运资料表。"));
        }
        Ok(table)
    }

    fn bind_berths(&self, net: &TransportNetwork, installed: &BTreeMap<String, Vec<u32>>) -> io::Result<(BTreeMap<usize, (String, String)>, BTreeMap<(String, String), BerthPool>)> {
        let mut edge_pools = BTreeMap::new();
        let mut pools = BTreeMap::<_, BerthPool>::new();
        for row in &self.berth_groups {
            let key = (row.polity_id.clone(), row.gateway.clone());
            let pool = pools.entry(key.clone()).or_insert(BerthPool { slots: 0, explicit: true, bookings: CapacityCalendar::default() });
            pool.slots = pool.slots.checked_add(row.simultaneous_slots).ok_or_else(|| invalid("泊位总数超限。"))?;
            for (i, edge) in net.segments.iter().enumerate().filter(|(_, e)| e.mode == TransportMode::PortTransfer) {
                // Ownership and the historical gateway identity must both match.
                // Catalogued wharves without a formal terminal do not fabricate one.
                let matched = [&edge.from, &edge.to].into_iter().any(|id|
                    net.node(id).is_some_and(|node| node.kind == super::NodeKind::Port)
                    && net.unit_at(id) == Some(row.polity_id.as_str())
                    && net.node_label(id) == Some(row.gateway.as_str()));
                if matched { edge_pools.insert(i, key.clone()); }
            }
        }
        // The physical transfer line is already sized by the port catalogue.
        // Derive a shared concurrent-call capacity only at existing gateways;
        // use recorded wharves instead wherever the catalogue has them.
        for (i, edge) in net.segments.iter().enumerate().filter(|(_, e)| e.mode == TransportMode::PortTransfer) {
            if edge_pools.contains_key(&i) || edge.prototype_only { continue }
            let Some(port) = [&edge.from, &edge.to].into_iter().find(|id|
                net.node(id).is_some_and(|node| node.kind == super::NodeKind::Port)) else {continue};
            let Some(unit) = net.unit_at(port) else { continue };
            let gateway = net.node_label(port).unwrap_or(port);
            let key = (unit.to_owned(),gateway.to_owned());
            let opening_capacity = installed.get(&edge.id).map_or(edge.profile.capacity_units, |levels| levels[0]);
            let Some(tier) = self.berth_tiers.iter().rev()
                .find(|tier| tier.minimum_transfer_capacity <= opening_capacity) else {continue};
            let pool = pools.entry(key.clone()).or_insert(BerthPool {
                slots: tier.simultaneous_slots, explicit: false, bookings: CapacityCalendar::default(),
            });
            if !pool.explicit { pool.slots = pool.slots.max(tier.simultaneous_slots); }
            edge_pools.insert(i,key);
        }
        Ok((edge_pools, pools))
    }
}

pub struct Operations {
    network: TransportNetwork,
    freight_technology: Vec<u64>,
    state: OperationsState,
    occupied: BTreeMap<String, Vec<(u64, usize)>>,
    // Current cargo/seats by direction. Future reservations remain only
    // in occupied/calendars until they actually board.
    aboard: Vec<[u64; 4]>,
    calendars: Vec<CapacityCalendar>,
    steam: SteamFreightTable,
    berth_edges: BTreeMap<usize, (String, String)>,
    berth_pools: BTreeMap<(String, String), BerthPool>,
    bulk_routes: std::collections::HashMap<(usize, usize, u8, u32), Option<Arc<BulkRoute>>>,
    bulk_trees: BTreeMap<(usize, u32), BulkTree>,
    merchant_trees: BTreeMap<usize, BulkTree>,
    fleet_limits: Vec<[u32; 2]>,
    freight_catchments: BTreeMap<String, usize>,
    freight_rates: RwLock<BTreeMap<(usize, u8, bool, Vec<String>), RateTree>>,
    incoming: Vec<Vec<(usize, usize)>>,
    trade_events: BTreeSet<u64>,
    visible: BTreeSet<u64>,
    events: BTreeSet<(i64, u64)>,
    freight_movement_revision: u64,
    // Runtime observation only. A mid-day restore cannot reconstruct that day's arrivals.
    observing_since: i64,
    freight_arrivals: [(i64, u64); 2],
    freight_booking_revision: u64,
    now: i64,
}

impl TransportNetwork {
    pub(crate) fn dated_rail_station(&self, place: &str) -> bool {
        self.node_ids.get(place).is_some_and(|&i| self.outgoing[i].iter().any(|arc| {
            let segment = &self.segments[arc.segment];
            segment.mode == TransportMode::Rail && self.evidence(&segment.id).is_some_and(|e| e.opened_on.is_some())
        }))
    }
}

/// An exclusive, validated timetable slot. Dropping it consumes neither an
/// ID nor line capacity. The borrow prevents the calendar changing before commit.
#[must_use]
pub(crate) struct PendingBooking<'a> {
    operations: &'a mut Operations,
    plan: Plan,
    traffic: Traffic,
    status: Status,
}

impl PendingBooking<'_> {
    pub(crate) fn id(&self) -> u64 { self.operations.state.next_id }
    pub(crate) fn plan(&self) -> &Plan { &self.plan }

    pub(crate) fn commit(self) -> u64 {
        self.operations.insert(self.plan, self.traffic, self.status)
    }
}

impl Operations {
    pub fn restore(sources: &WorldSources, now: i64, state: OperationsState) -> io::Result<Self> {
        Self::restore_with_freight_technology(sources, now, state, Vec::new())
    }

    pub(crate) fn restore_with_freight_technology(sources: &WorldSources, now: i64, state: OperationsState, freight_technology: Vec<u64>) -> io::Result<Self> {
        if !state.canal_passages.iter().enumerate().all(|(i,p)|p.valid(i,now)){return Err(invalid("运河日通行簿无效。"));}
        let mut network = map_data::load_world_network(sources, 64)?;
        // Existing market catchments cannot switch depots on a reload.
        let freight_catchments = Self::freight_catchments(sources, &network);
        roads::restore(&mut network,&state,now)?;
        for (id, history) in &state.installed_capacity {
            let edge = network.segment(id).ok_or_else(|| invalid("存档扩建线路不存在。"))?;
            if !Self::expandable(edge) || history.len() < 2 || history[0] != edge.profile.capacity_units
                || history.windows(2).any(|w| w[0] >= w[1])
                || history.last().copied().unwrap_or_default() > i32::MAX as u32 {
                return Err(invalid("存档扩建容量记录无效。"));
            }
            let index = network.segment_ids[id];
            let capacity = *history.last().unwrap();
            network.segments[index].profile.capacity_units = capacity;
            network.set_availability(id, true, capacity).map_err(io::Error::other)?;
        }
        for (id,original) in &state.regauged{
            let index=*network.segment_ids.get(id).ok_or_else(||invalid("改轨线路不存在。"))?;
            let edge=&mut network.segments[index];
            if !id.starts_with("interchange:rail:") || edge.mode!=TransportMode::Rail || !state.installed_capacity.contains_key(id)
                || *original!=edge.profile.travel_minutes || *original<=15 {return Err(invalid("改轨工程记录无效。"));}
            edge.profile.travel_minutes=15;
        }
        let mut incoming = vec![Vec::new(); network.nodes.len()];
        for (from, arcs) in network.outgoing.iter().enumerate() {
            for arc in arcs { incoming[arc.to].push((from, arc.segment)); }
        }
        let steam = SteamFreightTable::load()?;
        let (berth_edges, mut berth_pools) = steam.bind_berths(&network,&state.installed_capacity)?;
        for (edge, &extra) in &state.installed_berths {
            let key = network.segment_ids.get(edge).and_then(|index| berth_edges.get(index))
                .ok_or_else(|| invalid("存档泊位没有对应装卸线路。"))?;
            if extra == 0 || state.installed_capacity.get(edge)
                .is_none_or(|levels| u64::from(extra) >= levels.len() as u64)
            { return Err(invalid("存档扩建泊位无对应的竣工记录。")); }
            let pool = berth_pools.get_mut(key).expect("bound port berth pool");
            pool.slots = pool.slots.checked_add(extra).ok_or_else(|| invalid("存档港口泊位数超限。"))?;
        }
        let mut operations = Self { observing_since: now, freight_arrivals: [(-1, 0); 2],
            steam, berth_edges, berth_pools, aboard: vec![[0; 4]; network.segments.len()], calendars: (0..network.segments.len()).map(|_| CapacityCalendar::default()).collect(), network, freight_technology: Vec::new(), state, incoming, trade_events: BTreeSet::new(), bulk_routes: Default::default(), bulk_trees: BTreeMap::new(), merchant_trees: BTreeMap::new(), fleet_limits: Vec::new(), freight_catchments, freight_rates: RwLock::default(), occupied: BTreeMap::new(), visible: BTreeSet::new(), events: BTreeSet::new(), freight_movement_revision: 0, freight_booking_revision: 0, now };
        operations.restore_fleet(now)?;
        if operations.state.next_id == 0 {
            return Err(invalid("运输预约编号无效。"));
        }
        for segment in &operations.state.closed {
            let capacity = operations.network.segment(segment).ok_or_else(|| invalid("存档线路无效。"))?.profile.capacity_units;
            operations.network.set_availability(segment, false, capacity).map_err(io::Error::other)?;
        }
        for (id, recorded) in &operations.state.restrictions {
            let mut access = *recorded;
            let current_capacity = operations.network.segment(id)
                .ok_or_else(|| invalid("存档线路无效。"))?.profile.capacity_units;
            // New quotes use today's nominal limit. Retain the recorded limit in
            // the save: it may be a real cut below an older reservation's profile.
            if let Some(former) = operations.network.catalogue.former_profiles.get(id) {
                if !operations.state.installed_capacity.contains_key(id)
                    && former.iter().any(|old| access.capacity_units <= old.profile.capacity_units) {
                    access.capacity_units = access.capacity_units.min(current_capacity);
                }
            }
            operations.network.apply_availability(id, access).map_err(io::Error::other)?;
        }
        for (id, &missing) in &operations.state.rail_out_of_service {
            let edge = operations.network.segment(id).ok_or_else(|| invalid("损毁记录引用未知铁路。"))?;
            if edge.mode != TransportMode::Rail || edge.prototype_only || missing == 0
                || missing > edge.profile.capacity_units || operations.network.catalogue.retired_access.contains(id) {
                return Err(invalid("铁路受损容量不在已安装范围内。"));
            }
            let base = operations.network.availability(id).expect("restored base availability");
            let effective = Self::rail_overlay(base, edge.profile.capacity_units, missing);
            operations.network.apply_availability(id, effective).map_err(io::Error::other)?;
        }
        operations.restore_wear()?;
        operations.network.update_waterways(now / MINUTES_PER_DAY);
        let legacy_journeys = match operations.state.migration_journey_version {
            0 => true, 1 | 2 => false, _ => return Err(invalid("未知旅客发车记录版本。")),
        };
        if legacy_journeys {
            if operations.state.migration_audit_from!=0 || !operations.state.migration_legacy_paid.is_empty() {
                return Err(invalid("旧档混入新原票边界。"));
            }
            operations.state.migration_audit_from=operations.state.next_id;
        } else if !(1..=operations.state.next_id).contains(&operations.state.migration_audit_from)
            || operations.state.migration_legacy_paid.iter().any(|&n|n==0 || n>=operations.state.migration_audit_from) {
            return Err(invalid("原票审计起点无效。"));
        }
        let has_rail_books = operations.state.migration_journey_version == 2;
        for (&id,reservation) in &mut operations.state.reservations {
            if reservation.migration_rail_book.is_some() != (has_rail_books && reservation.traffic==Traffic::Migration) {
                return Err(invalid("迁移原票分账记录与运输档版本不符。"));
            }
            if let Some(at)=reservation.migration_instant_hold {
                if legacy_journeys || reservation.traffic!=Traffic::Migration || reservation.status!=Status::Held
                    || reservation.intercepted_at.is_some() || !(0..=now).contains(&at)
                    || reservation.plan.windows.get(reservation.leg).is_none_or(|w|w.starts!=at)
                    || reservation.plan.route.legs.get(reservation.leg).is_none_or(|leg|leg.mode!=TransportMode::Shipping) {
                    return Err(invalid("迁民同刻停靠凭据与实际航段不符。"));
                }
            }
            let witnessed = reservation.migration_instant_hold.is_some() || reservation.leg > 0 || reservation.status.aboard()
                || reservation.intercepted_at.is_some() || reservation.status == Status::Arrived;
            if legacy_journeys && reservation.journey.is_some() {
                return Err(invalid("旧运输档混有新旅客记录。"));
            }
            if reservation.traffic == Traffic::Migration {
                if legacy_journeys {
                    reservation.journey = Some(MigrationJourney { anchor:id, legacy:true, paid:false, first:if witnessed {
                        FirstBoard::EarlierUnknown
                    } else { FirstBoard::LegacyUnknown } });
                }
                let trace = reservation.journey.ok_or_else(||invalid("缺失旅客发车事实。"))?;
                if !trace.valid_at(id,now) || witnessed && matches!(trace.first,FirstBoard::Awaiting|FirstBoard::LegacyUnknown)
                    || matches!(trace.first,FirstBoard::At(at) if reservation.plan.windows.first().is_none_or(|w| at>w.starts
                        || trace.anchor == id && (at != w.starts || !witnessed))) {
                    return Err(invalid("旅客首发事实与实际运输状态冲突。"));
                }
            } else if reservation.journey.is_some() { return Err(invalid("非移民运输含迁籍历史。")); }
            if reservation.freight && reservation.traffic == Traffic::Passenger { reservation.traffic = Traffic::PlayerFreight; }
            if reservation.freight == reservation.traffic.seats() { return Err(invalid("存档运输服务与载荷种类不符。")); }
        }
        operations.state.migration_journey_version = 2;
        let mut grandfathered = Vec::new();
        for (&id, reservation) in &operations.state.reservations {
            if reservation.traffic.visible() { operations.visible.insert(id); }
            operations.validate_plan_profiles(&reservation.plan, true, None)?;
            if !operations.valid_road_booking(id,reservation) {return Err(invalid("公路原票与订票日、验收次序或里程不符"));}
            if !operations.deck_ok(&reservation.plan,reservation.traffic) {return Err(invalid("过桥重量与运单不符"));}
            if !reservation.plan.heavy.is_empty() && reservation.traffic!=Traffic::Trade {
                return Err(invalid("重载矿车必须持有货运预约。"));
            }
            operations.validate_susu(&reservation.plan, reservation.traffic)?;
            operations.validate_assam(&reservation.plan, reservation.traffic)?;
            let count = reservation.plan.windows.len();
            let interception_valid = if let Some(intercepted) = reservation.intercepted_at {
                reservation.plan.windows.get(reservation.leg).is_some_and(|w|
                    w.starts < intercepted && intercepted < w.ends && intercepted <= now)
                    && reservation.plan.route.legs.get(reservation.leg).is_some_and(|leg| leg.mode == TransportMode::Shipping)
                    && reservation.return_minute().is_some_and(|returns| match reservation.status {
                        Status::Returning => now < returns,
                        Status::Held => returns <= now,
                        _ => false,
                    })
            } else { reservation.status != Status::Returning };
            let status_valid = match reservation.status {
                Status::Scheduled => reservation.plan.windows.get(reservation.leg).is_some_and(|w| w.starts > now),
                Status::Moving => reservation.plan.windows.get(reservation.leg).is_some_and(|w| w.starts <= now && now < w.ends),
                Status::Returning => interception_valid,
                Status::Held => reservation.leg < count,
                Status::Arrived => reservation.leg == count && reservation.plan.arrival_minute() <= now,
            };
            let valid_bunker = match reservation.public_bunker_paid {
                Some((index, amount)) => reservation.plan.pooled_steam && index <= reservation.leg
                    && reservation.plan.bunker_calls.get(&index).is_some_and(|call| (1..=call.estimate).contains(&amount)),
                None => !reservation.plan.pooled_steam || reservation.plan.bunker_calls.keys().all(|&i|
                    i > reservation.leg || i == reservation.leg
                        && !reservation.status.aboard() && reservation.intercepted_at.is_none()),
            };
            if id == 0 || id >= operations.state.next_id || !status_valid || !interception_valid || !valid_bunker
                || reservation.public_fare_earned && (reservation.status != Status::Arrived || reservation.traffic != Traffic::Trade)
                || (reservation.merchant_casualty && (!reservation.claimable_merchant()
                    || reservation.intercepted_at.is_none()))
                || (reservation.stop_at_next && reservation.status != Status::Moving)
                || reservation.booked_legacy_bp.iter().any(|(&index, &bp)| {
                    bp == 0 || bp > MAX_BOOKED_LEGACY_BP || index >= count
                        || !reservation.plan.service_limits || !reservation.occupies(index)
                })
            {
                return Err(invalid("存档运输预约状态无效。"));
            }
            if reservation.status.aboard() {
                Self::adjust_aboard(&operations.network, &mut operations.aboard, reservation, true);
            }
            if let Some(event) = reservation.next_event() { operations.events.insert((event, id)); }
            for (index, window) in reservation.plan.windows.iter().enumerate() {
                if reservation.occupies(index) {
                    let leg = &reservation.plan.route.legs[index];
                    let recorded = reservation.booked_legacy_bp.get(&index).copied().unwrap_or(0);
                    let bp = if freight_technology.is_empty() || !reservation.plan.service_limits {
                        recorded
                    } else {
                        let released = operations.network.node_ids.get(&leg.from)
                            .and_then(|&node| freight_technology.get(node)).copied().unwrap_or(0);
                        let released = u16::try_from(released).ok()
                            .filter(|bp| *bp <= MAX_BOOKED_LEGACY_BP && *bp >= recorded)
                            .ok_or_else(|| invalid("存档运输预约与已发布的旧航段许可不符。"))?;
                        if released != 0 { grandfathered.push((id, index, released)); }
                        released
                    };
                    if !operations.fits_reserved(leg, *window, reservation.plan.load, reservation.traffic,
                        reservation.plan.service_limits, bp, reservation.plan.tier_berths,reservation.plan.heavy.contains_key(&index)) {
                        return Err(invalid("存档运输预约超出线路容量。"));
                    }
                    if reservation.plan.with_quay_at(index) {
                        if let Some((pier,work))=operations.liner_pier(leg){
                            if operations.quay_window(pier,window.starts,work,window.starts,reservation.plan.load,true,reservation.plan.tier_berths).is_none(){
                                return Err(invalid("存档班轮装煤泊位冲突。"));
                            }
                            Self::mark_liner_pier(&mut operations.calendars,&mut operations.berth_pools,operations.berth_edges.get(&pier),pier,window.starts,work,reservation.plan.load,1);
                        }
                    }
                    operations.occupied.entry(leg.segment_id.clone()).or_default().push((id, index));
                    let class = operations.booking_class(&leg.segment_id, &leg.from, reservation.traffic);
                    let line = operations.network.segment_ids[&leg.segment_id];
                    operations.calendars[line].adjust(*window, class, i64::from(reservation.plan.load));
                    if !reservation.traffic.seats() {
                        if let Some(key) = operations.berth_edges.get(&line) {
                            operations.berth_pools.get_mut(key).expect("known berth pool").bookings.adjust(*window, 0, 1);
                        }
                    }
                }
            }
        }
        for (id, index, bp) in grandfathered {
            operations.state.reservations.get_mut(&id).expect("validated booking")
                .booked_legacy_bp.insert(index, bp);
        }
        // Validate the original bookings first. A forced return can delay an
        // already booked later departure; can_start still checks actual aboard
        // load at that departure, and fresh quotes include this extra occupancy.
        let returning: Vec<_> = operations.state.reservations.iter()
            .filter_map(|(&id, r)| (r.status == Status::Returning).then_some(id)).collect();
        operations.validate_returning_capacity(&returning)?;
        for id in returning { operations.reserve_return_extension(id); }
        Ok(operations)
    }

    pub fn state(&self) -> &OperationsState { &self.state }

    /// An explicitly selected steam reference imposes its own fuel and
    /// deadweight constraint; the installed hull still governs commissioning.
    pub fn catalogued_passage(&self, plan: &Plan, km: u32) -> io::Result<Option<(u32, u32)>> {
        let Some(vessel) = plan.steam_vessel.as_deref() else { return Ok(None) };
        let profile = self.steam.sea_passage_profiles.iter().find(|r| r.vessel == vessel)
            .ok_or_else(|| invalid("未知的蒸汽船型。"))?;
        // 1 knot = 1.852 km/h. Round coal up to the physical kilogram.
        let burn = (u128::from(km) * u128::from(profile.coal_kg_per_24h_underway) * 1_000_000)
            .div_ceil(u128::from(profile.passage_speed_milli_knots) * 1_852 * 24);
        let coal = u32::try_from(burn).map_err(|_| invalid("燃煤重量超限。"))?;
        let payload = profile.deadweight_kg.checked_sub(coal).ok_or_else(|| invalid("燃煤超出船型载重。"))?;
        if km == 0 || payload == 0 { return Err(invalid("船型没有本航程可用载重。")); }
        Ok(Some((coal, payload)))
    }

    /// Report the catalogued number of simultaneous ocean-steamer berth slots.
    pub fn berth_slots_at(&self, polity: &str, gateway: &str) -> Option<u32> {
        self.berth_pools.get(&(polity.into(), gateway.into())).map(|p| p.slots)
    }
    pub fn network(&self) -> &TransportNetwork { &self.network }
    pub fn contains_node(&self, place: &str) -> bool { self.network.node(place).is_some() }

    pub(crate) fn departure_technology(&self, mut modifier: impl FnMut(&str) -> u64) -> Vec<u64> {
        self.network.nodes.iter().zip(&self.network.outgoing)
            .map(|(node, arcs)| if arcs.is_empty() { 0 } else { modifier(&node.id) }).collect()
    }

    pub(crate) fn set_freight_technology(&mut self, modifiers: Vec<u64>) {
        if self.freight_technology != modifiers {
            let net = &self.network;
            let previous = &self.freight_technology;
            let changed = net.segments.iter().enumerate().filter_map(|(i, edge)| {
                let nodes = [net.node_ids[&edge.from], net.node_ids[&edge.to]];
                if nodes.iter().all(|&node| previous.get(node) == modifiers.get(node)) { return None; }
                Some((i, nodes.map(|node| {
                    let bonus = previous.get(node).copied().unwrap_or_default();
                    net.freight_limits(i, edge.profile.capacity_units, bonus).cargo_limit
                })))
            }).collect();
            self.freight_technology = modifiers;
            self.refresh_cargo_limits(changed);
        }
    }

    fn expandable(edge: &super::TransportSegment) -> bool {
        if edge.id == crate::formal_macro::assam::RAIL { return false; }
        if super::historical::susu::restricted(&edge.id) { return false; }
        matches!(edge.mode, TransportMode::Rail | TransportMode::PortTransfer | TransportMode::InlandWaterway)
    }

    pub(crate) fn commission_regauged(&mut self,id:&str){
        if !id.starts_with("interchange:rail:") || self.state.regauged.contains_key(id) {return}
        let edge=&mut self.network.segments[self.network.segment_ids[id]];
        if edge.mode!=TransportMode::Rail || edge.profile.travel_minutes<=15{return}
        self.state.regauged.insert(id.into(),edge.profile.travel_minutes);
        edge.profile.travel_minutes=15;
        self.network.cache.clear();
        self.invalidate_freight_access();
    }
    fn accepts_installed_profile(&self, edge: &super::TransportSegment, leg: &RouteLeg) -> bool {
        if self.old_road_profile(leg) {return true;}
        leg.prototype_only == edge.prototype_only
            && (edge.profile.travel_minutes==leg.profile.travel_minutes || self.state.regauged.get(&edge.id)==Some(&leg.profile.travel_minutes))
            && super::SegmentProfile { capacity_units: leg.profile.capacity_units, travel_minutes:leg.profile.travel_minutes,..edge.profile } == leg.profile
            && self.state.installed_capacity.get(&edge.id)
                .is_some_and(|rows| rows.binary_search(&leg.profile.capacity_units).is_ok())
    }

    /// Check the completed works before the economic caller pays for them.
    pub(crate) fn expanded_capacity(&self, id: &str, increase: u32) -> io::Result<u32> {
        let edge = self.network.segment(id).ok_or_else(|| invalid("扩建线路不存在。"))?;
        if !Self::expandable(edge) || self.network.catalogue.retired_access.contains(&edge.id) || increase == 0 {
            return Err(invalid("只有在用铁路、内河航道和港口装卸线可增加安装运力。"));
        }
        if self.berth_edges.get(&self.network.segment_ids[id])
            .is_some_and(|key| self.berth_pools[key].slots == u32::MAX)
        { return Err(invalid("扩建后的港口泊位数超限。")); }
        edge.profile.capacity_units.checked_add(increase).filter(|&n| n <= i32::MAX as u32)
            .ok_or_else(|| invalid("扩建后的安装运力超限。"))
    }

    /// Commit prevalidated, funded works without changing endpoints, route
    /// geometry or already booked profiles. An active explicit cut remains.
    pub(crate) fn install_expanded_capacity(&mut self, id: &str, capacity: u32) {
        let index = self.network.segment_ids[id];
        let segment = &mut self.network.segments[index];
        let previous = segment.profile.capacity_units;
        segment.profile.capacity_units = capacity;
        let id = segment.id.clone();
        self.state.installed_capacity.entry(id.clone()).or_insert_with(|| vec![previous]).push(capacity);
        if let Some(key) = self.berth_edges.get(&index) {
            self.berth_pools.get_mut(key).expect("bound port berth pool").slots += 1;
            *self.state.installed_berths.entry(id.clone()).or_default() += 1;
        }

        let access = self.state.restrictions.get(&id).copied().unwrap_or(SegmentAvailability {
            open: !self.state.closed.contains(&id), capacity_units: capacity, cause: None,
        });
        // The previous explicit ceiling was valid under the smaller capacity.
        let missing = self.state.rail_out_of_service.get(&id).copied().unwrap_or(0);
        self.network.apply_availability(&id, Self::rail_overlay(access, capacity, missing))
            .expect("prevalidated installation");
        self.network.update_waterways(self.now / MINUTES_PER_DAY);
        self.network.availability_revision = self.network.availability_revision.wrapping_add(1);
        self.network.cache.clear();
        self.invalidate_freight_access();
        self.freight_rates.get_mut().unwrap().clear();
        self.freight_booking_revision = self.freight_booking_revision.wrapping_add(1);
    }

    pub(crate) fn expansion_basis(&self, id: &str) -> Option<(u32, usize)> {
        let edge = self.network.segment(id)?;
        Some(self.state.installed_capacity.get(id).map_or((edge.profile.capacity_units, 0),
            |levels| (levels[0], levels.len() - 1)))
    }

    pub(crate) fn has_berth_facility(&self, id: &str) -> bool {
        self.network.segment(id).is_some_and(|edge| edge.mode == TransportMode::PortTransfer)
    }

    pub(crate) fn berth_pool_busy(&self, id: &str) -> bool {
        let Some(pool) = self.network.segment_ids.get(id).and_then(|i| self.berth_edges.get(i))
            .and_then(|key| self.berth_pools.get(key)) else { return false; };
        let index = pool.bookings.changes.partition_point(|&(minute, _)| minute <= self.now);
        index.checked_sub(1).is_some_and(|i| {
            pool.bookings.changes[i].1[0] >= i64::from(pool.slots)
        })
    }

    fn directional_limits(&self, segment: &str, from: &str, nominal: u32) -> ServiceCapacity {
        let bonus = self.network.node_ids.get(from).and_then(|&i| self.freight_technology.get(i));
        self.network.freight_limits(self.network.segment_ids[segment], nominal, bonus.copied().unwrap_or(0))
    }

    pub fn destinations(&self) -> impl Iterator<Item = &str> {
        self.network.nodes.iter().filter(|node| node.kind == super::NodeKind::City).map(|node| node.id.as_str())
    }

    pub fn connections<'a>(&'a self, place: &str) -> impl Iterator<Item = (&'a str, TransportMode, bool)> + 'a {
        self.network.routing_node(place).and_then(|id|self.network.node_ids.get(id)).into_iter().flat_map(|&index| &self.network.outgoing[index])
            .map(|arc| {
                let segment = &self.network.segments[arc.segment];
                (self.network.nodes[arc.to].id.as_str(), segment.mode, self.network.availability(&segment.id).is_some_and(|access| access.open))
            })
    }

    pub(crate) fn direct_grid_edges<'a>(&'a self,station:&str)->impl Iterator<Item=(&'a str,&'a str)>+'a {
        self.network.node_ids.get(station).into_iter().flat_map(|&i|&self.network.outgoing[i])
            .filter_map(|arc|{
                let edge=&self.network.segments[arc.segment];
                (edge.mode==TransportMode::Rail && !edge.prototype_only)
                    .then_some((edge.id.as_str(),self.network.nodes[arc.to].id.as_str()))
            })
    }

    // A civilian timetable can be studied only on connected operating lines.
    // A research query neither books a seat nor inspects future calendars.
    pub(crate) fn rail_passenger_link(&self,from:&str,to:&str)->bool {
        let net=&self.network;
        let (Some(&start),Some(&end))=(net.node_ids.get(from),net.node_ids.get(to)) else{return false};
        if start==end {return false;}
        let mut seen=std::collections::BTreeSet::from([start]);
        let mut todo=vec![start];
        while let Some(i)=todo.pop() {
            for a in &net.outgoing[i] {
                let s=&net.segments[a.segment];
                if seen.contains(&a.to) || s.mode!=TransportMode::Rail || s.prototype_only
                    || !self.service_capacity(&s.id,&net.nodes[i].id).is_some_and(|c|c.admits(1,Traffic::Passenger,true))
                {continue;}
                if a.to==end {return true;}
                seen.insert(a.to);
                todo.push(a.to);
            }
        }
        false
    }

    pub(crate) fn has_local_shipping(&self,place:&str)->bool {
        use super::TransportMode::{Shipping,PortTransfer};
        let Some(&i)=self.network.routing_node(place).and_then(|id|self.network.node_ids.get(id)) else{return false};
        let serves=|index:usize,mode|self.network.outgoing[index].iter().any(|a|{
            let s=&self.network.segments[a.segment];
            s.mode==mode && self.service_capacity(&s.id,&self.network.nodes[index].id)
                .is_some_and(|c|c.admits(1,Traffic::PlayerFreight,true))
        });
        serves(i,Shipping) || self.network.outgoing[i].iter().any(|a|{
            let s=&self.network.segments[a.segment];
            s.mode==PortTransfer && self.service_capacity(&s.id,&self.network.nodes[i].id)
                .is_some_and(|c|c.admits(1,Traffic::PlayerFreight,true)) && serves(a.to,Shipping)
        })
    }

    pub(crate) fn has_cargo_service(&self, place: &str) -> bool {
        self.network.routing_node(place).and_then(|id| self.network.node_ids.get(id))
            .is_some_and(|&index| self.network.outgoing[index].iter().any(|arc| {
                let segment = &self.network.segments[arc.segment];
                let place = self.network.nodes[index].id.as_str();
                self.service_capacity(&segment.id, place).is_some_and(|capacity| capacity.admits(1, Traffic::PlayerFreight, true))
            }))
    }

    pub fn quote(&mut self, from: &str, to: &str, modes: ModeSet, load: u32, departure: i64) -> io::Result<Plan> {
        self.quote_service(from, to, modes, load, departure, Traffic::Passenger)
    }

    /// The receiver collects the single case at its own town. No inferred
    /// rural delivery, port transfer or reservation until the merchant signs.
    pub(crate) fn quote_land_copy(&self,from:&str,to:&str,now:i64,deadline:i64)->Option<Plan>{
        if now<self.now || now>=deadline || from==to{return None;}
        let modes=ModeSet::only(TransportMode::Rail).with(TransportMode::Road);
        let route=self.network.land_dispatch(from,to,modes,&self.freight_technology)?;
        if route.legs.is_empty() || route.legs.iter().any(|l|l.prototype_only){return None;}
        self.schedule(route,1,now,Traffic::PlayerFreight,deadline,None).ok()
    }

    /// One paid freight slot. No direct transfer from a railway platform to
    /// a rural reader. A real road service must operate the final leg.
    pub(crate) fn quote_road_delivery(&self,from:&str,to:&str,now:i64,deadline:i64)->Option<Plan> {
        if now<self.now || now>=deadline {return None;}
        let road=ModeSet::only(TransportMode::Road);
        [road.with(TransportMode::Rail),road].into_iter().find_map(|modes|{
            let route=self.network.land_dispatch(from,to,modes,&self.freight_technology)?;
            if route.legs.last()?.mode!=TransportMode::Road || route.legs.iter().any(|l|l.prototype_only) {return None;}
            let plan=self.schedule(route,1,now,Traffic::PlayerFreight,deadline,None).ok()?;
            (plan.fare_centimes()>0 && plan.arrival_minute()<deadline).then_some(plan)
        })
    }
    pub fn quote_service(&mut self, from: &str, to: &str, modes: ModeSet, load: u32, departure: i64, traffic: Traffic) -> io::Result<Plan> {
        self.quote_service_origin(from, to, None, modes, load, departure, traffic)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn quote_service_from_origin(&mut self, from: &str, to: &str, naval_origin: &str,
        modes: ModeSet, load: u32, departure: i64, traffic: Traffic) -> io::Result<Plan> {
        if self.network.routing_node(naval_origin).is_none() { return Err(invalid("货物原始出发地无效。")); }
        self.quote_service_origin(from, to, Some(naval_origin), modes, load, departure, traffic)
    }

    #[allow(clippy::too_many_arguments)]
    fn quote_service_origin(&mut self, from: &str, to: &str, naval_origin: Option<&str>,
        modes: ModeSet, load: u32, departure: i64, traffic: Traffic) -> io::Result<Plan> {
        self.quote_weighed(from,to,naval_origin,modes,load,departure,traffic,None)
    }

    pub(crate) fn quote_weighed(&mut self, from:&str,to:&str,naval_origin:Option<&str>,modes:ModeSet,
        load:u32,departure:i64,traffic:Traffic,grams:Option<u64>)->io::Result<Plan> {
        if naval_origin.is_some_and(|id|self.network.routing_node(id).is_none()) {return Err(invalid("货物原始出发地无效。"));}
        if from == to || departure < self.now { return Err(invalid("请选择不同的目的地和有效的出发时间。")); }
        let route = self.network.route_with_weight(&TransportRequest {
            from: from.into(), to: to.into(), allowed_modes: modes, capacity_units: load,
        }, Some(traffic), &self.freight_technology, naval_origin,grams).map_err(|error| invalid(match &error {
            RouteError::RiverGap(_, reason) => reason.as_str(),
            RouteError::UnknownEndpoint(_) => "未知交通地点。",
            RouteError::UnrefinedEndpoint(_) => "地点已登记，交通连接尚未细化。",
            RouteError::Unreachable => "所选方式没有可用的已知通路。",
            RouteError::Disrupted => "线路中断，当前没有可通行的路线。",
            RouteError::InsufficientCapacity { .. } => "载荷超出可用线路容量。",
            RouteError::InvalidDemand => "运输载荷必须大于零。",
        }))?;
        if route.legs.is_empty() { return Err(invalid("出发地和目的地指向同一交通节点。")); }
        let p=self.schedule(route, load, departure, traffic, i64::MAX, naval_origin)?;
        Ok(if let Some(g)=grams {p.with_goods(g)}else{p})
    }

    /// Retain the original contracting origin through neutral transshipment ports.
    pub(crate) fn quote_held_trade(&mut self, reservation:u64, from:&str, to:&str, modes:ModeSet, load:u32, departure:i64)->io::Result<Plan> {
        self.quote_held_trade_weighed(reservation, from, to, modes, load, departure, None)
    }

    pub(crate) fn quote_held_trade_weighed(&mut self, reservation:u64, from:&str, to:&str, modes:ModeSet,
        load:u32, departure:i64, grams:Option<u64>)->io::Result<Plan> {
        let previous=self.plan(reservation).ok_or_else(||invalid("missing held cargo"))?;
        if previous.route.legs.iter().any(|leg| leg.segment_id == crate::formal_macro::assam::RAIL) {
            return Err(invalid("阿萨姆罐车不得改道。"));
        }
        if previous.route.legs.iter().any(|leg| super::historical::susu::restricted(&leg.segment_id)) {
            let plan = self.susu_held(reservation, from, to, modes, load, departure)?;
            let plan = if let Some(weight) = grams { plan.with_goods(weight) } else { plan };
            if !self.deck_ok(&plan, Traffic::Trade) { return Err(invalid("苏苏港续运或退运货物超出桥梁核载。")); }
            return Ok(plan);
        }
        let origin=previous.naval_origin().to_owned();
        self.quote_weighed(from, to, Some(&origin), modes, load, departure, Traffic::Trade, grams)
    }

    // Only the one-slot graph is stable across fleet and technology changes.
    // Always price and schedule against the current reservation calendars.
    pub(crate) fn prepare_merchant_trees(&mut self, origins: &[String]) {
        use rayon::prelude::*;
        let net = &self.network;
        if net.has_naval_restrictions() { return; }
        let starts = origins.iter().filter_map(|place| net.node_ids.get(net.routing_node(place)?).copied())
            .filter(|i| !self.merchant_trees.contains_key(i)).collect::<BTreeSet<_>>();
        let trees: Vec<_> = starts.into_par_iter().map(|start| {
            (start, BulkTree::for_traffic(net, start, &self.freight_technology, 1, Traffic::PlayerFreight))
        }).collect();
        self.merchant_trees.extend(trees);
    }

    pub(crate) fn merchant_sample(&self, from: &str, to: &str, modes: ModeSet, now: i64) -> Option<Plan> {
        let net = &self.network;
        if now < self.now || from == to { return None; }
        if net.has_naval_restrictions() || modes.0 != ModeSet::ALL.0 {
            // Same one-slot PlayerFreight search, including both endpoints'
            // blockades and the empty-weight bridge exclusions. No cache writes.
            let route = net.one_slot_dispatch(from, to, modes, &self.freight_technology, Traffic::PlayerFreight)?;
            return self.schedule(route, 1, now, Traffic::PlayerFreight, i64::MAX, Some(from)).ok();
        }
        let start = *net.node_ids.get(net.routing_node(from)?)?;
        let end = *net.node_ids.get(net.routing_node(to)?)?;
        let fallback;
        let tree = if let Some(tree) = self.merchant_trees.get(&start) { tree } else {
            fallback = BulkTree::for_traffic(net, start, &self.freight_technology, 1, Traffic::PlayerFreight);
            &fallback
        };
        let path = tree.path(net, start, end)?;
        let route = net.describe(&TransportRequest {
            from: net.nodes[start].id.clone(), to: net.nodes[end].id.clone(),
            allowed_modes: modes, capacity_units: 1,
        }, &path);
        self.schedule(route, 1, now, Traffic::PlayerFreight, i64::MAX, Some(from)).ok()
    }

    // Up to the sampled route's bottleneck it remains the fastest route:
    // increasing load can only remove alternatives from the one-slot graph.
    pub(crate) fn merchant_resize(&self, sample: &Plan, load: u32) -> Option<Plan> {
        self.schedule_nominal(Arc::clone(&sample.route), load, sample.departure,
            Traffic::PlayerFreight, i64::MAX, sample.naval_origin.as_deref(), None).ok()
    }

    // Only a failed liner quotation may request this alternative. Reuse one
    // directed one-slot tree per merchant and access policy, then let the
    // merchant resize, price and book the actual load as for the primary.
    pub(crate) fn merchant_bunker_sample(&self, failed: &Plan, modes: ModeSet,
        cache: &mut BunkerRoutes, can_supply: impl Fn(&str, i64)->bool) -> Option<Plan> {
        self.supplied_freight_route(failed, modes, 1, cache, can_supply)
    }

    /// Interrupted equipment stays in one paid lot. Search the current
    /// station once at its full load, retaining the original naval origin.
    pub(crate) fn equipment_bunker_detour(&self, failed: &Plan, modes: ModeSet,
        can_supply: impl Fn(&str, i64)->bool) -> Option<Plan> {
        self.supplied_freight_route(failed, modes, failed.load, &mut BunkerRoutes::default(), can_supply)
    }

    fn supplied_freight_route(&self, failed: &Plan, modes: ModeSet, load: u32,
        cache: &mut BunkerRoutes, can_supply: impl Fn(&str, i64)->bool) -> Option<Plan> {
        let net = &self.network;
        let route = failed.route();
        let start = *net.node_ids.get(&route.from)?;
        let end = *net.node_ids.get(&route.to)?;
        let BunkerRoutes { calls, trees } = cache;
        let mut missing = false;
        for leg in route.legs.iter().filter(|leg| leg.mode == TransportMode::Shipping) {
            let line = *net.segment_ids.get(&leg.segment_id)?;
            let from = *net.node_ids.get(&leg.from)?;
            if !self.supplied_edge(from, line, failed.load, calls, &can_supply) {
                missing = true;
                break;
            }
        }
        if !missing { return None; }
        let blocked = net.blocked_for_trip(failed.naval_origin(), &route.to);
        let tree = trees.entry((start, modes.0, load, blocked.clone())).or_insert_with(|| {
            BulkTree::filtered(net, start, &self.freight_technology, load, Traffic::PlayerFreight, |from, line| {
                let edge = &net.segments[line];
                modes.contains(edge.mode) && !blocked.contains(&edge.id)
                    && self.supplied_edge(from, line, load, calls, &can_supply)
            })
        });
        let path = tree.path(net, start, end)?;
        let alternate = net.describe(&TransportRequest { from: route.from.clone(), to: route.to.clone(),
            allowed_modes: modes, capacity_units: load }, &path);
        self.schedule(alternate, load, failed.departure, Traffic::PlayerFreight, i64::MAX, Some(failed.naval_origin())).ok()
    }

    // A lot is sized to this path's physical bottleneck. Increasing its load up to the
    // ceiling cannot reveal a lower posted fare on a wider service.
    pub(crate) fn prepare_bulk_trees(&mut self, stations: &[(usize, u32)]) {
        use rayon::prelude::*;
        if self.network.has_naval_restrictions() { return; }
        let keys: Vec<_> = stations.iter().copied().filter(|key| !self.bulk_trees.contains_key(key))
            .collect::<BTreeSet<_>>().into_iter().collect();
        if keys.is_empty() { return; }
        let trees: Vec<_> = keys.into_par_iter().map(|(start, load)| {
            ((start, load), BulkTree::build(&self.network, start, &self.freight_technology, load))
        }).collect();
        self.bulk_trees.extend(trees);
    }

    pub(crate) fn bulk_route(&mut self, from: &str, to: &str, modes: ModeSet) -> Option<Arc<BulkRoute>> {
        self.bulk_route_for_load(from, to, modes, 1)
    }

    pub(crate) fn bulk_route_for_load(&mut self, from: &str, to: &str, modes: ModeSet, load: u32) -> Option<Arc<BulkRoute>> {
        self.station_route(self.freight_station(from)?, self.freight_station(to)?, modes, load)
    }

    pub(crate) fn line_count(&self) -> usize { self.calendars.len() }

    fn supplied_edge(&self, from: usize, line: usize, load: u32,
        calls: &mut BTreeMap<(usize, usize, u32), bool>, can_supply: &impl Fn(&str, i64)->bool) -> bool {
        let edge = &self.network.segments[line];
        edge.mode != TransportMode::Shipping || *calls.entry((from,line,load)).or_insert_with(|| {
            self.pooled_steam_kg(load, edge.profile.travel_minutes)
                .is_some_and(|kg| can_supply(&self.network.nodes[from].id, kg))
        })
    }

    // One reverse traversal for up to 64 shelves. Each bit travels only over
    // that bidder's permitted arcs. A reachable shelf still needs a live quote.
    pub(crate) fn supplied_departures(&self, end: usize, origins: &[(usize, ModeSet)],
        cache: &mut BunkerRoutes, can_supply: impl Fn(&str, i64)->bool) -> u64 {
        let net = &self.network;
        if origins.is_empty() || net.outgoing[end].is_empty() && net.catalogue.known(&net.nodes[end].id) {
            return 0;
        }
        assert!(origins.len() <= u64::BITS as usize);
        let mut allowed = [0_u64; u8::BITS as usize]; // Same bit positions as ModeSet::only.
        let mut blocked = BTreeMap::<String,u64>::new();
        let mut targets = vec![0_u64; net.nodes.len()];
        let mut remaining = 0_u64;
        for (i, &(start, modes)) in origins.iter().enumerate() {
            if start == end || net.outgoing[start].is_empty() { continue; }
            let bit = 1_u64 << i;
            remaining |= bit;
            targets[start] |= bit;
            for (j, mask) in allowed.iter_mut().enumerate() {
                if modes.0 & (1 << j) != 0 { *mask |= bit; }
            }
            for line in net.blocked_for_trip(&net.nodes[start].id, &net.nodes[end].id) {
                *blocked.entry(line).or_default() |= bit;
            }
        }
        if remaining == 0 { return 0; }
        let mut seen = vec![0_u64; net.nodes.len()];
        seen[end] = remaining;
        let mut queue = std::collections::VecDeque::from([(end, remaining)]);
        let mut found = 0;
        while let Some((node, bits)) = queue.pop_front() {
            let bits = bits & remaining;
            if bits == 0 { continue; }
            for &(from, line) in &self.incoming[node] {
                let edge = &net.segments[line];
                let next = bits & remaining & !seen[from] & allowed[edge.mode as usize]
                    & !blocked.get(&edge.id).copied().unwrap_or_default();
                if next == 0 || !net.availability[line].supports(1)
                    || net.freight_limits(line, edge.profile.capacity_units,
                        self.freight_technology.get(from).copied().unwrap_or(0)).class_limit(Traffic::Trade) == 0
                    || !self.supplied_edge(from, line, 1, &mut cache.calls, &can_supply) { continue; }
                seen[from] |= next;
                found |= next & targets[from];
                remaining &= !found;
                if remaining == 0 { return found; }
                queue.push_back((from, next));
            }
        }
        found
    }

    pub(crate) fn bunker_route(&self, primary: Arc<BulkRoute>, modes: ModeSet, load: u32,
        cache: &mut BunkerRoutes, can_supply: impl Fn(&str, i64)->bool) -> Option<Arc<BulkRoute>> {
        let net = &self.network;
        let BunkerRoutes { calls, trees } = cache;
        let mut supplied = |from, line| self.supplied_edge(from, line, load, calls, &can_supply);
        if primary.departures.iter().zip(&primary.lines).all(|(&from,&line)| supplied(from,line)) {
            return Some(primary);
        }
        let start = *primary.departures.first()?;
        let end = *net.node_ids.get(&primary.route.to)?;
        let blocked = net.blocked_for_trip(&net.nodes[start].id, &net.nodes[end].id);
        let tree = trees.entry((start,modes.0,load,blocked.clone())).or_insert_with(|| {
            BulkTree::filtered(net,start,&self.freight_technology,load,Traffic::Trade, |node,line| {
                let edge = &net.segments[line];
                modes.contains(edge.mode) && !blocked.contains(&edge.id) && supplied(node,line)
            })
        });
        let path = tree.path(net,start,end)?;
        let mut route = net.describe(&TransportRequest { from: net.nodes[start].id.clone(),
            to: net.nodes[end].id.clone(), allowed_modes: modes, capacity_units: load }, &path);
        self.nominal_profiles(&mut route);
        let lines: Vec<_> = path.iter().map(|&(_, i, _)| i).collect();
        let departures: Vec<_> = path.iter().map(|&(node, _, _)| node).collect();
        let ceiling = Self::bulk_ceiling(net,&self.freight_technology,&lines,&departures);
        Some(Arc::new(BulkRoute { heavy:BTreeMap::new(),route: Arc::new(route), lines, departures, ceiling }))
    }

    /// One-off exact loads may reuse a wholesale tree but must not leave a
    /// permanent origin × quantity cache behind after an inquiry.
    pub(crate) fn one_off_station_route(&mut self, start: usize, end: usize, modes: ModeSet, load: u32)
        -> Option<Arc<BulkRoute>> {
        let path = self.station_route(start, end, modes, 1)?;
        if path.ceiling >= load { return Some(path); }
        let key = (start, end, modes.0, load);
        if let Some(route) = self.bulk_routes.get(&key) { return route.clone(); }
        let existing = self.bulk_trees.contains_key(&(start, load));
        let result = self.station_route(start, end, modes, load);
        self.bulk_routes.remove(&key);
        if !existing { self.bulk_trees.remove(&(start, load)); }
        result
    }

    // The calendar and bunker stock still belong to the ordered auction. Only
    // the topology lookup (including failed connections) has a shared result.
    pub(crate) fn prepare_station_quotes(&mut self, pairs: &[(usize, usize, ModeSet)]) {
        use rayon::prelude::*;
        let mut keys: Vec<_> = pairs.iter().map(|&(a, b, modes)| (a, b, modes.0, 1_u32))
            .filter(|key| !self.bulk_routes.contains_key(key)).collect();
        if keys.is_empty() { return; }
        keys.sort_unstable();
        keys.dedup();
        let net = &self.network;
        let ordinary = !net.has_naval_restrictions();
        let routes: Vec<_> = keys.par_iter().with_min_len(8).filter_map(|&key| {
            let (start, end, modes, load) = key;
            let mode = ModeSet(modes);
            let route = if ordinary && mode == ModeSet::ALL {
                // Missing trees use the normal lazy path in station_route.
                let tree = self.bulk_trees.get(&(start, load))?;
                self.tree_route(tree, start, end, mode, load)
            } else {
                net.one_slot_dispatch(&net.nodes[start].id, &net.nodes[end].id, mode,
                    &self.freight_technology, Traffic::Trade).map(|route| self.quoted_route(route))
            };
            Some((key, route))
        }).collect();
        self.bulk_routes.extend(routes);
    }

    fn tree_route(&self, tree: &BulkTree, start: usize, end: usize, modes: ModeSet, load: u32) -> Option<Arc<BulkRoute>> {
        tree.path(&self.network, start, end).map(|path| {
            let net = &self.network;
            let mut route = net.describe(&TransportRequest {
                from: net.nodes[start].id.clone(), to: net.nodes[end].id.clone(),
                allowed_modes: modes, capacity_units: load,
            }, &path);
            let lines: Vec<_> = path.iter().map(|&(_, i, _)| i).collect();
            let departures: Vec<_> = path.iter().map(|&(node, _, _)| node).collect();
            let ceiling = Self::bulk_ceiling(net, &self.freight_technology, &lines, &departures);
            let mut capacity = u32::MAX;
            for (leg, &i) in route.legs.iter_mut().zip(&lines) {
                leg.profile = net.segments[i].profile;
                capacity = capacity.min(leg.profile.capacity_units);
            }
            route.capacity_units = Some(capacity);
            Arc::new(BulkRoute { heavy:BTreeMap::new(),route: Arc::new(route), lines, departures, ceiling })
        })
    }

    fn quoted_route(&self, mut route: Route) -> Arc<BulkRoute> {
        self.nominal_profiles(&mut route);
        let ceiling = self.route_load_limit(&route, Traffic::Trade).min(route.legs.iter()
            .filter_map(|l|self.network.bridge_limits.get(&l.segment_id))
            .map(|kg|(kg-decks::EMPTY_KG as u32).div_ceil(1000)).min().unwrap_or(u32::MAX));
        let lines = route.legs.iter().map(|leg| self.network.segment_ids[&leg.segment_id]).collect();
        let departures = route.legs.iter().map(|leg| self.network.node_ids[&leg.from]).collect();
        Arc::new(BulkRoute { heavy:BTreeMap::new(),route: Arc::new(route), lines, departures, ceiling })
    }

    pub(crate) fn station_route(&mut self, start: usize, end: usize, modes: ModeSet, load: u32) -> Option<Arc<BulkRoute>> {
        let key = (start, end, modes.0, load);
        if let Some(route) = self.bulk_routes.get(&key) { return route.clone(); }
        let result = if load >= 1 && modes.0 == ModeSet::ALL.0 && !self.network.has_naval_restrictions() {
            self.bulk_trees.entry((start, load))
                .or_insert_with(|| BulkTree::build(&self.network, start, &self.freight_technology, load));
            self.tree_route(&self.bulk_trees[&(start, load)], start, end, modes, load)
        } else {
            let from = self.network.nodes[start].id.clone();
            let to = self.network.nodes[end].id.clone();
            self.network.route_with_weight(&TransportRequest { from, to,
                allowed_modes: modes, capacity_units: load }, Some(Traffic::Trade), &self.freight_technology,None,Some(u64::from(load.saturating_sub(1))*1_000_000+1)).ok()
            .filter(|route| !route.legs.is_empty()).map(|route| self.quoted_route(route))
        };
        self.bulk_routes.insert(key, result.clone());
        result
    }

    // Cargo slots belong to the fleet. Ice limits the shared channel once.
    fn bulk_ceiling(net: &TransportNetwork, technology: &[u64], lines: &[usize], departures: &[usize]) -> u32 {
        lines.iter().zip(departures).map(|(&i, &from)| {
            let access = net.availability[i];
            if !access.open { return 0; }
            let bonus = technology.get(from).copied().unwrap_or_default();
            net.freight_limits(i, net.segments[i].profile.capacity_units, bonus)
                .cargo_limit.min(access.capacity_units)
                .min(net.bridge_limits.get(&net.segments[i].id).map_or(u32::MAX,|kg|(kg-decks::EMPTY_KG as u32).div_ceil(1000)))
        }).min().unwrap_or_default()
    }

    // Only compare the calendars of ordinary domestic land freight. A
    // shipping gate, a shared berth or an unknown intermediate jurisdiction
    // still requires a separate sequential quote. This creates no booking.
    pub(crate) fn disjoint_land_windows(&self, a: &Plan, b: &Plan, unit: &str) -> bool {
        let local = |p: &Plan| {
            !p.windows.is_empty() && p.windows.len() == p.route.legs.len()
                && p.steam_vessel.is_none() && p.liner_fuel_fare.is_none()
                && !p.pooled_steam && p.bunker_calls.is_empty()
                && p.route.legs.iter().zip(&p.windows).all(|(leg, w)| {
                    w.starts < w.ends && matches!(leg.mode,
                        TransportMode::Rail | TransportMode::Road | TransportMode::Domestic)
                        && self.network.segment_ids.get(&leg.segment_id)
                            .is_some_and(|i| !self.berth_edges.contains_key(i))
                        && self.network.unit_at(&leg.from) == Some(unit)
                        && self.network.unit_at(&leg.to) == Some(unit)
                })
        };
        local(a) && local(b) && a.route.legs.iter().zip(&a.windows).all(|(x, u)| {
            b.route.legs.iter().zip(&b.windows).all(|(y, v)| {
                x.segment_id != y.segment_id || u.ends <= v.starts || v.ends <= u.starts
            })
        })
    }

    pub(crate) fn quote_bulk(&self, path: &BulkRoute, load: u32, now: i64, latest: i64) -> io::Result<Plan> {
        if load == 0 || load > path.ceiling || now < self.now { return Err(invalid("无有效货运载荷或发车时间。")); }
        self.schedule_nominal(Arc::clone(&path.route), load, now, Traffic::Trade, latest, None, Some(path))
    }

    fn direct_route(&self, segment_id: &str, from: &str, to: &str) -> io::Result<Route> {
        let segment = self.network.segment(segment_id).ok_or_else(|| invalid("线路不存在。"))?;
        if segment.id == crate::formal_macro::assam::RAIL { return Err(invalid("阿萨姆罐车限井厂专票。")); }
        if super::historical::susu::restricted(&segment.id) { return Err(invalid("苏苏港仅承运专线货票。")); }
        let profile = segment.profile;
        let route = Route {
            from: from.into(), to: to.into(),
            carrier_account_id: None,
            legs: vec![RouteLeg { segment_id: segment.id.clone(), from: from.into(), to: to.into(),
                mode: segment.mode, profile, prototype_only: segment.prototype_only }],
            travel_minutes: u64::from(profile.travel_minutes),
            cost_units: u64::from(profile.cost_units),
            risk_points: u64::from(profile.risk_points),
            capacity_units: Some(profile.capacity_units),
        };
        Ok(route)
    }

    pub(crate) fn quote_direct(&self, segment: &str, from: &str, to: &str) -> io::Result<Plan> {
        if self.network.catalogue.retired_access.contains(segment)
            || !self.network.availability(segment).is_some_and(|access| access.supports(1))
        {
            return Err(invalid("线路目前中断或没有运力。"));
        }
        self.schedule(self.direct_route(segment, from, to)?, 1, self.now, Traffic::Passenger, i64::MAX, None)
    }

    pub(crate) fn import_journey(&mut self, segment: &str, from: &str, to: &str, starts: i64, ends: i64) -> io::Result<u64> {
        let route = self.direct_route(segment, from, to)?;
        let plan = Plan { crossing:None,heavy:BTreeMap::new(),freight_gates:false, route: Arc::new(route), naval_origin: None, steam_vessel: None, liner_fuel_fare: None, bunker_calls: BTreeMap::new(), pooled_steam: false, tier_berths: false, insured_merchant: false, load: 1, departure: starts, windows: vec![Window { starts, ends }], congestion_tariff: false, service_limits: false };
        self.validate_plan(&plan)?;
        let limits = self.directional_limits(segment, from, plan.route.legs[0].profile.capacity_units);
        if !(starts <= self.now && self.now < ends)
            || !self.fits(segment, plan.windows[0], 1, limits, Traffic::Passenger, from, false,false)
        {
            return Err(invalid("旧存档的在途预约无效。"));
        }
        Ok(self.pending(plan, Traffic::Passenger, Status::Moving)?.commit())
    }

    fn schedule(&self, mut route: Route, load: u32, departure: i64, traffic: Traffic, latest: i64, naval_origin: Option<&str>) -> io::Result<Plan> {
        self.nominal_profiles(&mut route);
        self.schedule_nominal(Arc::new(route), load, departure, traffic, latest, naval_origin, None)
    }

    fn nominal_profiles(&self, route: &mut Route) {
        // Keep nominal profiles for persistent plans. Current restrictions are checked separately.
        let mut capacity = u32::MAX;
        for leg in &mut route.legs {
            leg.profile = self.network.segment(&leg.segment_id).expect("route leg is known").profile;
            capacity = capacity.min(leg.profile.capacity_units);
        }
        route.capacity_units = Some(capacity);
    }

    // No public arcs. A loaded or empty movement buys the original line's slots now.
    pub(crate) fn assam_train(&self, loaded: bool, now: i64) -> Option<Plan> {
        use crate::formal_macro::assam::{FIELD, STILL, RAIL};
        let (from,to) = if loaded { (FIELD, STILL) } else { (STILL, FIELD) };
        let net = &self.network;
        let line = *net.segment_ids.get(RAIL)?;
        if now != self.now || net.blocked_for_trip(from,to).contains(RAIL) { return None; }
        let path = vec![(net.node_ids[from], line, net.node_ids[to])];
        // One tank working. Reserve the same 7 t envelope for the empty movement.
        let mut route = net.describe(&TransportRequest {
            from:from.into(), to:to.into(), allowed_modes:ModeSet::ALL, capacity_units:7,
        }, &path);
        self.nominal_profiles(&mut route);
        self.schedule_nominal(Arc::new(route),7,now,Traffic::Trade,now,None,None).ok()
    }

    fn validate_assam(&self, plan: &Plan, traffic: Traffic) -> io::Result<()> {
        use crate::formal_macro::assam::{FIELD, STILL, RAIL};
        let route = plan.route();
        if !route.legs.iter().any(|leg| leg.segment_id == RAIL) { return Ok(()); }
        if traffic != Traffic::Trade || !plan.freight_gates || !plan.service_limits || !plan.tier_berths
            || !plan.congestion_tariff || plan.naval_origin.is_some() || route.carrier_account_id.is_some()
            || plan.load != 7 || plan.fare_centimes() <= 0 || plan.first_departure_minute() != plan.departure
            || !matches!(route.legs.as_slice(), [leg] if leg.segment_id == RAIL && !leg.prototype_only
                && leg.mode == TransportMode::Rail
                && matches!((leg.from.as_str(),leg.to.as_str()),(FIELD,STILL)|(STILL,FIELD))) {
            return Err(invalid("invalid Digboi tank train"));
        }
        Ok(())
    }

    // A failed slot search needs no owned copy of the stations and legs.
    fn schedule_nominal(&self, route: Arc<Route>, load: u32, departure: i64,
        traffic: Traffic, latest: i64, naval_origin: Option<&str>, path: Option<&BulkRoute>) -> io::Result<Plan> {
        self.schedule_itinerary(route,load,departure,traffic,latest,naval_origin,path,None,None,path.map(|p|&p.heavy))
    }

    /// No timer or daily fleet scan: price and date the liner when its existing
    /// standing order is quoted. Slots are stable for the port pair and carrier.
    pub(crate) fn weekly_liner(&self, plan:Plan, carrier:&str, fuel:i64)->io::Result<Plan>{
        let route=plan.with_carrier_account(carrier);
        let mut booked = self.schedule_itinerary(Arc::clone(&route.route), route.load, route.departure,
            Traffic::PlayerFreight, i64::MAX, route.naval_origin.as_deref(), None, Some(fuel), None,None)?;
        booked.steam_vessel = route.steam_vessel;
        Ok(booked)
    }

    /// The public line licenses space in the existing scheduled steam service.
    /// It is not an extra named ship, and does not infer sail power from the
    /// absence of a company. Every fueled leg has a real loading quay and cap.
    pub(crate) fn price_pooled_steam(&self, plan: Plan, traffic: Traffic, latest: i64,
        mut quote: impl FnMut(&str, i64) -> io::Result<BunkerCall>) -> io::Result<Plan> {
        if !plan.route.legs.iter().any(|l| l.mode == TransportMode::Shipping) { return Ok(plan); }
        if traffic.seats() || plan.steam_vessel.is_some() || plan.liner_fuel_fare.is_some() {
            return Err(invalid("班轮动力报价与运输种类不符。"));
        }
        if plan.pooled_steam { return Ok(plan); }
        let mut calls = BTreeMap::new();
        for (index, leg) in plan.route.legs.iter().enumerate().filter(|(_, leg)| leg.mode == TransportMode::Shipping) {
            let shore = self.bunker_shore(&leg.from).ok_or_else(||invalid("出发港没有供船装料的码头。"))?;
            let kg = self.pooled_steam_kg(plan.load, leg.profile.travel_minutes)
                .ok_or_else(||invalid("货物与燃料超过班轮载重。"))?;
            calls.insert(index, quote(shore, kg)?);
            if calls.len() >= 60 { return Err(invalid("本次联运停靠港过多。")); }
        }
        let mut route = plan.route;
        // Forwarding agents cannot substitute for the line's physical operator.
        if route.carrier_account_id.is_some() {
            Arc::make_mut(&mut route).carrier_account_id = None;
        }
        let mut booked=self.schedule_itinerary(route, plan.load, plan.departure, traffic, latest,
            plan.naval_origin.as_deref(), None, None, Some(calls),Some(&plan.heavy))?;
        booked.crossing=plan.crossing;
        Ok(booked)
    }

    fn pooled_steam_kg(&self, cargo_slots: u32, travel_minutes: u32) -> Option<i64> {
        // Use the smallest applicable loaded steam profile. A pooled contract
        // books tonne slots rather than buying a ship. It loads enough bunker
        // for the outward leg and a possible return to the loading quay.
        // Unused bunkers remain with the carrier, not the saleable cargo.
        let cargo_kg = u128::from(cargo_slots) * 1_000;
        self.steam.sea_passage_profiles.iter().filter_map(|ship| {
            let fuel = (u128::from(ship.coal_kg_per_24h_underway) * u128::from(travel_minutes) * 2)
                .div_ceil(MINUTES_PER_DAY as u128);
            let payload = u128::from(ship.deadweight_kg).checked_sub(fuel)?;
            (fuel > 0 && cargo_kg <= payload).then_some((ship, fuel, payload))
        }).min_by_key(|(ship, _, _)| (ship.deadweight_kg, ship.passage_speed_milli_knots))
            .and_then(|(_, fuel, payload)| i64::try_from((fuel * cargo_kg).div_ceil(payload)).ok())
    }

    fn schedule_itinerary(&self, route: Arc<Route>,load:u32,departure:i64,traffic:Traffic,latest:i64,
        naval_origin:Option<&str>,path:Option<&BulkRoute>,liner_fuel:Option<i64>,
        public_calls:Option<BTreeMap<usize,BunkerCall>>,ore:Option<&BTreeMap<usize,(u64,u32)>>)->io::Result<Plan>{
        let mut heavy=BTreeMap::new();
        if self.network.has_naval_restrictions() {
            let blocked = self.network.blocked_for_trip(naval_origin.unwrap_or(&route.from), &route.to);
            if route.legs.iter().any(|l| blocked.contains(&l.segment_id)) { return Err(invalid("belligerent cargo blocked at sea")); }
        }
        let mut at = departure;
        // A bulk clearing has a single queue budget for the entire journey.
        // Advance the deadline by running time only. Unbounded quotes keep MAX.
        let mut latest_start = latest;
        let mut windows = Vec::with_capacity(route.legs.len());
        let mut first_sea=true;
        for (i, leg) in route.legs.iter().enumerate() {
            let duration = i64::from(leg.profile.travel_minutes);
            let (line, node) = if let Some(path) = path {
                (path.lines[i], path.departures[i])
            } else {
                (self.network.segment_ids[&leg.segment_id], self.network.node_ids[&leg.from])
            };
            let access = &self.network.availability[line];
            if !access.open { return Err(invalid("线路中断。")); }
            let bonus = self.freight_technology.get(node).copied().unwrap_or_default();
            let mut limits = self.network.freight_limits(line, leg.profile.capacity_units, bonus);
            limits.line_limit = access.capacity_units;
            if load>limits.cargo_limit && traffic==Traffic::Trade && access.cause.is_none()
                && access.capacity_units==leg.profile.capacity_units {
                if let Some(&serial)=ore.and_then(|m|m.get(&i)) {
                    limits.admit_ore(load);
                    heavy.insert(i,serial);
                }
            }
            let public_call = public_calls.as_ref().is_some_and(|calls| calls.contains_key(&i));
            let mut ready=if public_call { at.max(self.now.saturating_add(1)) } else { at };
            if liner_fuel.is_some() && leg.mode == TransportMode::Shipping && first_sea {
                first_sea=false;
                if leg.segment_id != super::BLACK_SEA {
                    ready = next_liner_sailing(&route, at).ok_or_else(||invalid("班轮时刻超限。"))?;
                }
            }
            // A quay delay changes the candidate time, not this leg's transfer
            // edge or loading duration. Never reuse the old availability window.
            let mut retry_pier = None;
            let starts=loop {
                if leg.segment_id == super::BLACK_SEA {
                    ready = black_sea_departure(leg, ready).ok_or_else(|| invalid("黑海班轮时刻超限。"))?;
                }
                let sail=self.first_slot(line,&leg.from,traffic,load,limits,true,ready,duration,latest_start,true)
                    .ok_or_else(||invalid("线路容量不足。"))?;
                // A free berth between two sailings cannot create a departure.
                if leg.segment_id == super::BLACK_SEA && sail != ready { ready = sail; continue; }
                if !traffic.seats(){
                    let next=self.gate_window(leg,sail,load).ok_or_else(||invalid("货载超出运河日限额。"))?;
                    if next!=sail {ready=next;continue}
                }
                if liner_fuel.is_none() && !public_call {break sail}
                let Some((pier,working))=retry_pier.or_else(||self.liner_pier(leg)) else {break sail};
                let quay=self.quay_window(pier,sail,working,latest_start,load,false,true)
                    .ok_or_else(||invalid("码头暂无装煤泊位。"))?;
                if quay==sail {break sail}
                retry_pier = Some((pier, working));
                ready=quay;
            };
            latest_start = latest_start.saturating_add(duration);
            at = starts.checked_add(duration).ok_or_else(|| invalid("运输时间超出世界时钟范围。"))?;
            let window = Window { starts, ends: at };
            if !self.can_cross(leg, window, load, false) {
                return Err(invalid("航段在运输期间封航或运力不足。"));
            }
            windows.push(window);
        }
        let plan = Plan { crossing:None,heavy,freight_gates:!traffic.seats(), route, naval_origin: naval_origin.map(str::to_owned), steam_vessel: None, liner_fuel_fare: liner_fuel, pooled_steam: public_calls.is_some(), bunker_calls: public_calls.unwrap_or_default(), tier_berths: true, insured_merchant: false, load, departure, windows, congestion_tariff: true, service_limits: true };
        self.validate_plan_profiles(&plan, false, path)?;
        Ok(plan)
    }

    pub fn reserve(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::Passenger) }
    pub fn reserve_freight(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::PlayerFreight) }

    pub fn reserve_migration(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::Migration) }
    /// Rebook only outstanding legs of a paid passenger contract, including
    /// its original blockade jurisdiction. A cheaper detour does not void a
    /// valid ticket, and a neutral connection cannot bypass a closed border.
    pub(crate) fn requote_held_migration(&self, reservation: u64, now: i64) -> io::Result<Plan> {
        let r = self.state.reservations.get(&reservation)
            .filter(|r| r.traffic == Traffic::Migration && r.status == Status::Held && now >= self.now)
            .ok_or_else(|| invalid("没有待恢复的客运行程。"))?;
        let old = &r.plan;
        let request = TransportRequest { from: r.station().to_owned(), to: old.route.to.clone(),
            allowed_modes: ModeSet::ALL, capacity_units: old.load };
        let path = old.route.legs[r.leg..].iter().map(|leg| (
            self.network.node_ids[&leg.from], self.network.segment_ids[&leg.segment_id], self.network.node_ids[&leg.to]
        )).collect();
        let mut route = self.network.describe(&request, &path);
        route.carrier_account_id.clone_from(&old.route.carrier_account_id);
        self.schedule(route, old.load, now, Traffic::Migration, i64::MAX, Some(old.naval_origin()))
    }

    pub(crate) fn prepare_migration(&mut self, plan: Plan) -> io::Result<PendingBooking<'_>> { self.prepare(plan, Traffic::Migration) }
    pub(crate) fn prepare_trade(&mut self, plan: Plan) -> io::Result<PendingBooking<'_>> { self.prepare(plan, Traffic::Trade) }
    #[cfg(test)]
    pub(crate) fn reserve_trade(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::Trade) }
    pub fn reserve_priority_freight(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::PriorityFreight) }

    fn book(&mut self, plan: Plan, traffic: Traffic) -> io::Result<u64> {
        Ok(self.prepare(plan, traffic)?.commit())
    }

    fn prepare(&mut self, plan: Plan, traffic: Traffic) -> io::Result<PendingBooking<'_>> {
        self.validate_plan(&plan)?;
        if !self.deck_ok(&plan,traffic) {return Err(invalid("公路桥缺少称重或超出核载。"));}
        self.validate_susu(&plan, traffic)?;
        self.validate_assam(&plan, traffic)?;
        if plan.merchant_cover() && traffic != Traffic::PlayerFreight {
            return Err(invalid("海运保单与托运种类不符。"));
        }
        if (plan.steam_vessel.is_some() || plan.pooled_steam) && traffic.seats() {
            return Err(invalid("该船型货运预约不能用作客运。"));
        }
        if self.network.has_naval_restrictions() {
            let blocked = self.network.blocked_for_trip(plan.naval_origin(), &plan.route.to);
            if plan.route.legs.iter().any(|l| blocked.contains(&l.segment_id)) { return Err(invalid("naval access changed since quote")); }
        }
        if plan.departure < self.now { return Err(invalid("出发报价已过期。")); }
        for (index,(leg, &window)) in plan.route.legs.iter().zip(&plan.windows).enumerate() {
            if plan.freight_gates && self.gate_window(leg,window.starts,plan.load)!=Some(window.starts){return Err(invalid("运河通行时段已订满。"));}
            if plan.with_quay_at(index) {
                if let Some((pier,work))=self.liner_pier(leg) {
                    if self.quay_window(pier,window.starts,work,window.starts,plan.load,false,true).is_none(){
                        return Err(invalid("泊位已订满，请重新询价。"));
                    }
                }
            }
            if !self.fits_current(leg, window, plan.load, traffic,plan.heavy.contains_key(&index)) {
                return Err(invalid("线路可用时间已改变，请重新查询。"));
            }
        }
        let status = if plan.windows[0].starts == self.now { Status::Moving } else { Status::Scheduled };
        self.pending(plan, traffic, status)
    }

    fn pending(&mut self, plan: Plan, traffic: Traffic, status: Status) -> io::Result<PendingBooking<'_>> {
        if self.state.next_id == u64::MAX { return Err(invalid("运输预约编号已用尽。")); }
        Ok(PendingBooking { operations: self, plan, traffic, status })
    }

    fn insert(&mut self, plan: Plan, traffic: Traffic, status: Status) -> u64 {
        let id = self.state.next_id;
        self.state.next_id += 1;
        let mut booked_legacy_bp = BTreeMap::new();
        for (index, leg) in plan.route.legs.iter().enumerate() {
            // A checkpoint may outlive the departure authority. Capture its
            // released allowance only on the leg actually contracted under
            // it. Current quotes have an empty technology table.
            if !self.freight_technology.is_empty() && plan.service_limits && !traffic.seats() {
                if let Some(bp) = self.network.node_ids.get(&leg.from)
                    .and_then(|&node| self.freight_technology.get(node))
                    .and_then(|&value| u16::try_from(value).ok())
                    .filter(|bp| (1..=MAX_BOOKED_LEGACY_BP).contains(bp)) {
                    booked_legacy_bp.insert(index, bp);
                }
            }
            if plan.with_quay_at(index) {
                if let Some((pier,work))=self.liner_pier(leg) {
                    Self::mark_liner_pier(&mut self.calendars,&mut self.berth_pools,self.berth_edges.get(&pier),pier,plan.windows[index].starts,work,plan.load,1);
                }
            }
            self.occupied.entry(leg.segment_id.clone()).or_default().push((id, index));
            let class = self.booking_class(&leg.segment_id, &leg.from, traffic);
            let line = self.network.segment_ids[&leg.segment_id];
            self.calendars[line].adjust(plan.windows[index], class, i64::from(plan.load));
            if !traffic.seats() {
                if let Some(key) = self.berth_edges.get(&line) {
                    self.berth_pools.get_mut(key).expect("known berth pool").bookings.adjust(plan.windows[index], 0, 1);
                }
            }
        }
        if traffic.visible() { self.visible.insert(id); }
        let journey = (traffic == Traffic::Migration).then_some(MigrationJourney { anchor:id, legacy:false, paid:true,
            first:if status.aboard() { FirstBoard::At(self.now) } else { FirstBoard::Awaiting } });
        let road_booked=plan.route.legs.iter().any(|leg|leg.segment_id.starts_with("paid-road:")).then_some(self.now);
        let reservation = Reservation { road_booked, migration_rail_book:journey.map(|_|MigrationRailBook::default()), migration_instant_hold:None, journey, plan, freight: !traffic.seats(), traffic, leg: 0, status, stop_at_next: false,
            intercepted_at: None, merchant_casualty: false, booked_legacy_bp, public_bunker_paid: None, public_fare_earned: false };
        if reservation.freight {
            self.freight_booking_revision = self.freight_booking_revision.wrapping_add(1);
        }
        if reservation.freight && status == Status::Moving {
            self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1);
        }
        if let Some(event) = reservation.next_event() { self.events.insert((event, id)); }
        if status.aboard() { Self::board_gate(&mut self.state.canal_passages,&reservation); Self::adjust_aboard(&self.network, &mut self.aboard, &reservation, true); }
        self.state.reservations.insert(id, reservation);
        id
    }

    pub(crate) fn remaining_modes(&self, id: u64) -> impl Iterator<Item = TransportMode> + '_ {
        self.state.reservations.get(&id).into_iter().flat_map(|r| r.plan.route.legs[r.leg..].iter().map(|leg| leg.mode))
    }

    pub(crate) fn migration_journey(&self, id: u64) -> Option<MigrationJourney> {
        self.state.reservations.get(&id)?.journey
    }

    pub(crate) fn valid_migration_owner(&self, id: u64, paid: Option<u64>, traversed: bool) -> bool {
        self.migration_journey(id).is_some_and(|trace|
            trace.paid == paid.is_some() && paid.is_none_or(|booking| booking == trace.anchor)
            && !(traversed && trace.first == FirstBoard::Awaiting))
    }

    pub(crate) fn bind_legacy_migration_journey(&mut self,id:u64,paid:Option<u64>,traversed:bool) -> io::Result<()> {
        let trace=self.state.reservations.get_mut(&id).and_then(|r|r.journey.as_mut())
            .filter(|t|t.legacy && !t.paid && t.anchor==id)
            .ok_or_else(||invalid("不能把新版原票伪装为旧票。"))?;
        if let Some(booking)=paid {
            if booking==0 || booking>id {return Err(invalid("旧票不能引用未来的预约。"));}
            if booking>=self.state.migration_audit_from || !self.state.migration_legacy_paid.insert(booking) {
                return Err(invalid("旧档真实原票不唯一。"));
            }
            trace.anchor=booking;
            trace.paid=true;
        }
        if traversed && trace.first==FirstBoard::LegacyUnknown {trace.first=FirstBoard::EarlierUnknown;}
        Ok(())
    }

    // On extinction in motion the only legal terminals are the ends of the
    // occupied leg. A later interception can send a moving ship back.
    pub(crate) fn migration_safe_terminals(&self,id:u64)->Option<(String,Option<String>)> {
        let r=self.state.reservations.get(&id).filter(|r|r.traffic==Traffic::Migration)?;
        Some(match r.status {
            Status::Moving=>{let leg=r.plan.route.legs.get(r.leg)?;(leg.to.clone(),Some(leg.from.clone()))},
            Status::Returning=>{let leg=r.plan.route.legs.get(r.leg)?;(leg.from.clone(),None)},
            _=>(r.station().to_owned(),None),
        })
    }

    pub(crate) fn observed_migration_journey(&self,id:u64,traversed:bool) -> Option<MigrationJourney> {
        let mut trace=self.migration_journey(id)?;
        if traversed && trace.first==FirstBoard::LegacyUnknown {trace.first=FirstBoard::EarlierUnknown;}
        Some(trace)
    }
    pub(crate) fn migration_clock(&self) -> i64 { self.now }
    pub(crate) fn completed_migration_legs(&self,id:u64)->Option<usize> {
        self.state.reservations.get(&id).filter(|r|r.traffic==Traffic::Migration).map(|r|r.leg)
    }

    pub(crate) fn audits_population_fare(&self,booking:u64)->bool {
        booking>=self.state.migration_audit_from || self.state.migration_legacy_paid.contains(&booking)
    }
    pub(crate) fn imported_population_fares(&self)->impl Iterator<Item=u64>+'_ {
        self.state.migration_legacy_paid.iter().copied()
    }

    pub(crate) fn issued_reservation(&self, id: u64) -> bool { id != 0 && id < self.state.next_id }

    pub(crate) fn migration_aboard(&self,id:u64) -> Option<bool> {
        let r = self.state.reservations.get(&id)?;
        (r.traffic == Traffic::Migration).then(||r.status.aboard())
    }

    pub(crate) fn migration_waiting_safe_stop(&self,id:u64) -> Option<bool> {
        let r = self.state.reservations.get(&id)?;
        (r.traffic == Traffic::Migration).then(||
            r.status == Status::Returning || r.status == Status::Moving && r.stop_at_next)
    }

    // Rebook the *same* journey. Future quotes are prepared while the old
    // contract is still intact. No intermediate fallible charge or release.
    pub(crate) fn rebook_held_migration(&mut self,old:u64,plan:Plan,traversed:bool) -> io::Result<u64> {
        let previous=self.state.reservations.get(&old).filter(|r| r.status==Status::Held && r.traffic==Traffic::Migration)
            .ok_or_else(||invalid("改签没有已停靠的移民原合同。"))?;
        if previous.plan.load != plan.load { return Err(invalid("改签不可重售原合同空位。")); }
        let mut trace=self.observed_migration_journey(old,traversed).ok_or_else(||invalid("改签缺少原旅程。"))?;
        let rail_book=previous.migration_rail_book.clone().ok_or_else(||invalid("改签不能遗失原区段分账。"))?;
        let id=self.reserve_migration(plan)?;
        let r=self.state.reservations.get_mut(&id).expect("new reservation");
        if r.status.aboard() { trace.board(self.now); }
        r.journey=Some(trace);
        r.migration_rail_book=Some(rail_book);
        self.finish(old);
        Ok(id)
    }

    pub fn plan(&self, id: u64) -> Option<&Plan> { Some(&self.state.reservations.get(&id)?.plan) }
    pub(super) fn pooled_fuel_paid_on(&self, id: u64, index: usize, ledger: &crate::formal_ledger::Ledger) -> i64 {
        let Some(trip) = self.state.reservations.get(&id).filter(|r| r.plan.pooled_steam) else { return 0 };
        if !trip.plan.bunker_calls.contains_key(&index) { return 0; }
        ledger.payment(&format!("marine_bunker_call:{id}:{index}")).map_or(0, |p| p.amount)
    }

    pub(crate) fn cached_public_bunker_payment(&self, id: u64) -> Option<(usize,i64)> {
        self.state.reservations.get(&id)?.public_bunker_paid
    }

    pub(crate) fn has_sailed(&self, id: u64) -> bool {
        self.state.reservations.get(&id).is_some_and(|r|
            r.plan.route.legs.iter().enumerate().any(|(i,l)| l.mode == TransportMode::Shipping
                && (i < r.leg || i == r.leg && (r.status.aboard() || r.intercepted_at.is_some()))))
    }

    pub(crate) fn active_bunker_tickets(&self) -> impl Iterator<Item=(u64, &Plan, Traffic)> {
        self.state.reservations.iter().filter_map(move |(&id,r)| {
            if r.plan.bunker_calls.is_empty() || r.stop_at_next || r.intercepted_at.is_some()
                || !matches!(r.status, Status::Scheduled | Status::Moving) { return None; }
            let next = r.leg + usize::from(r.status.aboard());
            if r.plan.bunker_calls.range(next..).next().is_none() { return None; }
            let blocked = self.network.blocked_for_trip(r.plan.naval_origin(), &r.plan.route.to);
            r.plan.route.legs[next..].iter().all(|leg| !blocked.contains(&leg.segment_id)
                && self.network.availability(&leg.segment_id).is_some_and(|a| a.open))
                .then_some((id,&r.plan,r.traffic))
        })
    }

    pub(crate) fn booked_bunker_calls(&self, id: u64)
        -> impl Iterator<Item=(usize, &RouteLeg, &BunkerCall, i64, bool)> {
        self.state.reservations.get(&id).into_iter().flat_map(|r| r.plan.bunker_calls.iter().map(move |(&index,call)| {
            let boarded = index < r.leg || index == r.leg
                && (r.status.aboard() || r.intercepted_at.is_some() || r.public_bunker_paid.is_some_and(|(i,_)| i==index));
            (index,&r.plan.route.legs[index],call,r.plan.windows[index].starts,boarded)
        }))
    }

    /// Restore an old owned lot's source before deriving naval access. An explicit
    /// source is immutable; this migration must never rewrite its route or tariff.
    pub(crate) fn bind_freight_origin(&mut self, id: u64, origin: &str) -> io::Result<()> {
        let origin_node = self.network.routing_node(origin).ok_or_else(|| invalid("货物原始出发地无效。"))?;
        let reservation = self.state.reservations.get_mut(&id).ok_or_else(|| invalid("货运预约不存在。"))?;
        if !reservation.freight || reservation.plan.naval_origin.as_deref()
            .is_some_and(|previous| self.network.routing_node(previous) != Some(origin_node)) {
            return Err(invalid("货运预约与货物原始出发地不一致。"));
        }
        // A direct shipment already uses route.from. Preserve its implicit
        // origin across reloads. Only a forwarded legacy lot needs migration.
        if reservation.plan.naval_origin.is_none()
            && self.network.routing_node(&reservation.plan.route.from) != Some(origin_node) {
            reservation.plan.naval_origin = Some(origin.to_owned());
        }
        Ok(())
    }
    pub fn traffic(&self, id: u64) -> Option<Traffic> { Some(self.state.reservations.get(&id)?.traffic) }
    pub fn is_freight(&self, id: u64) -> bool { self.state.reservations.get(&id).is_some_and(|r| r.freight) }
    /// Read the same origin-sensitive access result used when this trip boards.
    /// A neutral booking is not blocked merely because another government is
    /// denied the same geographical sea segment.
    pub fn naval_route_blocked(&self, id: u64, segment: &str) -> bool {
        self.plan(id).is_some_and(|plan| self.network
            .blocked_for_trip(plan.naval_origin.as_deref().unwrap_or(&plan.route.from), &plan.route.to)
            .contains(segment))
    }
    pub fn reservation_ids(&self) -> impl Iterator<Item = u64> + '_ { self.state.reservations.keys().copied() }
    pub fn location(&self, id: u64) -> Option<&str> { Some(self.state.reservations.get(&id)?.station()) }
    pub fn moving(&self, id: u64) -> bool { self.state.reservations.get(&id).is_some_and(|r| r.status.aboard()) }
    pub(crate) fn return_arrival_minute(&self, id: u64) -> Option<i64> {
        let r = self.state.reservations.get(&id)?;
        (r.status == Status::Returning).then(|| r.return_minute()).flatten()
    }
    pub(crate) fn inbound_eta(&self, id: u64) -> Option<i64> {
        let r = self.state.reservations.get(&id)?;
        r.status.inbound_eta(r.plan.arrival_minute())
    }
    pub fn completed(&self, id: u64) -> Option<&str> { self.station_with_status(id, Status::Arrived) }
    pub fn held(&self, id: u64) -> Option<&str> { self.station_with_status(id, Status::Held) }

    fn station_with_status(&self, id: u64, status: Status) -> Option<&str> {
        let reservation = self.state.reservations.get(&id)?;
        (reservation.status == status).then(|| reservation.station())
    }

    pub fn unused_fare(&self, id: u64) -> Option<i64> {
        let reservation = self.state.reservations.get(&id)?;
        (reservation.status == Status::Held).then(|| (reservation.leg..reservation.plan.route.legs.len())
            .map(|i| reservation.plan.leg_fare(i)).sum::<i64>() - reservation.spent_return_fare())
    }

    /// Cancellation while physically aboard takes effect at the next stop.
    pub fn stop(&mut self, id: u64) -> io::Result<()> {
        let reservation = self.state.reservations.get_mut(&id).ok_or_else(|| invalid("运输预约不存在。"))?;
        match reservation.status {
            Status::Scheduled => {
                self.events.remove(&(reservation.next_event().expect("scheduled departure"), id));
                reservation.status = Status::Held;
                if reservation.traffic == Traffic::Trade { self.trade_events.insert(id); }
            }
            Status::Moving => reservation.stop_at_next = true,
            Status::Returning | Status::Held | Status::Arrived => return Ok(()),
        }
        if reservation.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
        self.release_unused(id);
        Ok(())
    }

    pub fn finish(&mut self, id: u64) {
        self.trade_events.remove(&id);
        self.visible.remove(&id);
        if let Some(reservation) = self.state.reservations.get(&id) {
            Self::undo_instant_gate(&mut self.state.canal_passages,reservation,self.now);
            if reservation.status.aboard() {
                Self::adjust_aboard(&self.network, &mut self.aboard, reservation, false);
            }
            let route = Arc::clone(&reservation.plan.route);
            let start = reservation.leg;
            for (index, leg) in route.legs.iter().enumerate().skip(start) {
                self.release_edge(&leg.segment_id, id, index);
            }
        }
        if let Some(reservation) = self.state.reservations.remove(&id) {
            if reservation.freight && (reservation.status.aboard() || reservation.status == Status::Held) {
                self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1);
            }
            if let Some(event) = reservation.next_event() { self.events.remove(&(event, id)); }
        }
    }

    pub fn set_closed(&mut self, segment: &str, closed: bool) -> io::Result<()> {
        let capacity = self.network.segment(segment).ok_or_else(|| invalid("线路不存在。"))?.profile.capacity_units;
        self.set_access(segment, !closed, capacity)
    }

    pub(crate) fn set_access(&mut self, segment: &str, open: bool, capacity_units: u32) -> io::Result<()> {
        self.apply_access(segment, SegmentAvailability { open, capacity_units, cause: None })
    }

    pub(crate) fn rail_repair_queue(&self) -> &BTreeMap<String, u32> {
        &self.state.rail_out_of_service
    }

    /// Explicit bridge closures (including old saves) are physical repair orders
    /// too. Other administrative/seasonal closures never authorize repairs.
    pub(crate) fn outstanding_land_repairs(&self) -> BTreeMap<String, u32> {
        let mut queue = self.state.rail_out_of_service.clone();
        for (id,_,_) in self.road_work().filter(|(id,..)|self.road_work_open(id)) {
            queue.insert(id.into(),self.worn_slots(id));
        }
        for (id, restriction) in &self.state.restrictions {
            if restriction.cause != Some(super::InterruptionCause::BrokenBridge) { continue; }
            let Some(edge) = self.network.segment(id) else { continue };
            if !matches!(edge.mode, TransportMode::Rail | TransportMode::Road) || edge.prototype_only { continue; }
            let missing = edge.profile.capacity_units.saturating_sub(if restriction.open {restriction.capacity_units} else {0});
            if missing > 0 {
                let slots = queue.entry(id.clone()).or_default();
                *slots = (*slots).max(missing);
            }
        }
        queue
    }

    pub(crate) fn complete_land_repair(&mut self, segment: &str, restored: u32) {
        if self.paid_bridge_out(segment) {return;}
        if self.road_work_open(segment) && restored==1 {
            self.repair_surface(segment);
            return;
        }
        if let Some(old) = self.state.rail_out_of_service.get(segment).copied() {
            self.set_rail_out_of_service(segment, old.saturating_sub(restored));
        }
        if let Some(bridge) = self.state.restrictions.get(segment)
            .filter(|a| a.cause == Some(super::InterruptionCause::BrokenBridge)).copied() {
            let nominal = self.network.segment(segment).expect("known bridge").profile.capacity_units;
            let slots = (if bridge.open {bridge.capacity_units} else {0}).saturating_add(restored).min(nominal);
            self.apply_access(segment, SegmentAvailability { open: true, capacity_units: slots,
                cause: (slots < nominal).then_some(super::InterruptionCause::BrokenBridge) })
                .expect("repair bounded by installed bridge capacity");
        }
    }

    fn rail_overlay(mut base: SegmentAvailability, installed: u32, missing: u32) -> SegmentAvailability {
        if missing > 0 {
            let room = installed.saturating_sub(missing);
            base.capacity_units = base.capacity_units.min(room);
            if room == 0 && base.open {
                base.open = false;
                // Do not invent a bridge where the register only identifies a rail section.
            }
        }
        base
    }

    pub(crate) fn set_rail_out_of_service(&mut self, segment: &str, missing: u32) {
        let edge = self.network.segment(segment).expect("active rail segment");
        let installed = edge.profile.capacity_units;
        debug_assert!(edge.mode == TransportMode::Rail && missing <= installed);
        let base = self.state.restrictions.get(segment).copied().unwrap_or(SegmentAvailability {
            open: !self.state.closed.contains(segment), capacity_units: installed, cause: None,
        });
        let access = Self::rail_overlay(base, installed, missing);
        self.network.apply_availability(segment, access).expect("rail overlay never exceeds installed capacity");
        if missing == 0 {
            self.state.rail_out_of_service.remove(segment);
        } else {
            self.state.rail_out_of_service.insert(segment.to_owned(), missing);
        }
        self.invalidate_freight_access();
    }

    pub(crate) fn apply_access(&mut self, segment: &str, access: SegmentAvailability) -> io::Result<()> {
        if self.paid_bridge_out(segment) {
            if self.state.restrictions.get(segment)==Some(&access){return Ok(());}
            return Err(invalid("断桥须完成结构修复和复验"));
        }
        if self.network.bridge_limits.contains_key(segment) && access.cause==Some(super::InterruptionCause::BrokenBridge) {
            return Err(invalid("已建桥须由实战弹着记录封路"));
        }
        self.change_access(segment,access)
    }
    fn change_access(&mut self, segment:&str, access:SegmentAvailability)->io::Result<()> {
        let installed = self.network.segment(segment).ok_or_else(|| invalid("运输线路不存在。"))?.profile.capacity_units;
        if access.capacity_units > installed || (access.open && access.capacity_units == installed && access.cause.is_some()) {
            return Err(invalid("运输线路限制不符合已安装容量。"));
        }
        let missing = self.state.rail_out_of_service.get(segment).copied().unwrap_or_else(||self.worn_slots(segment));
        self.network.apply_availability(segment, Self::rail_overlay(access, installed, missing)).map_err(io::Error::other)?;
        self.invalidate_freight_access();
        let segment = self.network.segment(segment).expect("known segment").id.as_str();
        self.state.closed.remove(segment);
        if access.open && self.network.segment(segment).is_some_and(|s| s.profile.capacity_units == access.capacity_units) {
            self.state.restrictions.remove(segment);
        } else {
            self.state.restrictions.insert(segment.into(), access);
        }
        Ok(())
    }

    /// Derived from declared-war fleet control, independently of physical closures.
    /// Unsailed loads wait at their terminal. A ship already at sea must return
    /// from its current position before the existing diversion/refund path runs.
    #[cfg(test)]
    pub(crate) fn set_naval_access(&mut self, owners: BTreeMap<String, Vec<String>>, blocked: BTreeMap<String, BTreeSet<String>>) -> io::Result<()> {
        self.apply_naval_access(owners, blocked, &BTreeMap::new())
    }

    pub(crate) fn apply_naval_access(&mut self, owners: BTreeMap<String, Vec<String>>, blocked: BTreeMap<String, BTreeSet<String>>, exposure: &BTreeMap<String, BTreeSet<String>>) -> io::Result<()> {
        self.apply_naval_access_mode(owners,blocked,exposure,false)
    }

    // Typed native restore replays topology; it may not silently transform a
    // saved migration reservation into Held/Returning and thereby fake a dock.
    pub(crate) fn restore_migration_sea_access(&mut self,owners:BTreeMap<String,Vec<String>>,
        blocked:BTreeMap<String,BTreeSet<String>>) -> io::Result<()> {
        self.apply_naval_access_mode(owners,blocked,&BTreeMap::new(),true)
    }

    fn apply_naval_access_mode(&mut self, owners:BTreeMap<String,Vec<String>>,
        blocked:BTreeMap<String,BTreeSet<String>>, exposure:&BTreeMap<String,BTreeSet<String>>, restoring:bool) -> io::Result<()> {
        if self.network.sea_owners == owners && self.network.sea_blockades == blocked { return Ok(()); }
        if blocked.values().flatten().any(|id| self.network.segment(id).is_none_or(|s| s.mode != TransportMode::Shipping)) {
            return Err(invalid("海军封锁引用了无效海运航段。"));
        }
        let mut interrupted = Vec::new();
        for (&id, r) in &self.state.reservations {
            if !matches!(r.status, Status::Moving | Status::Scheduled) { continue; }
            let Some(leg) = r.plan.route.legs.get(r.leg) else { continue };
            let closed = [r.plan.naval_origin(), r.plan.route.to.as_str()].into_iter()
                .flat_map(|place| owners.get(self.network.routing_node(place).unwrap_or(place)).into_iter().flatten())
                .any(|owner| blocked.get(owner).is_some_and(|edges| edges.contains(&leg.segment_id)));
            if !closed { continue; }
            if restoring && r.traffic==Traffic::Migration {
                return Err(invalid("存档迁籍运输状态与重建线路限制相冲突。"));
            }
            let returning = r.status == Status::Moving && self.now > r.plan.windows[r.leg].starts;
            if returning && self.now.checked_add(self.now - r.plan.windows[r.leg].starts).is_none() {
                return Err(invalid("返航时间超出世界时钟范围。"));
            }
            let merchant_casualty = returning && r.claimable_merchant() && !exposure.is_empty()
                && [r.plan.naval_origin(), r.plan.route.to.as_str()].into_iter()
                    .flat_map(|place| owners.get(self.network.routing_node(place).unwrap_or(place)).into_iter().flatten())
                    .any(|owner| exposure.get(owner).is_some_and(|edges| edges.contains(&leg.segment_id)));
            interrupted.push((id, returning, merchant_casualty));
        }
        self.network.sea_owners = owners;
        self.network.sea_blockades = blocked;
        self.network.availability_revision = self.network.availability_revision.wrapping_add(1);
        self.network.cache.clear(); self.bulk_routes.clear(); self.bulk_trees.clear();
        self.merchant_trees.clear();
        self.freight_rates.get_mut().unwrap().clear();
        for (id, returning, merchant_casualty) in interrupted {
            let r = self.state.reservations.get_mut(&id).unwrap();
            if let Some(event) = r.next_event() { self.events.remove(&(event,id)); }
            if r.freight && r.status == Status::Moving { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
            if !returning && r.status.aboard() {
                Self::adjust_aboard(&self.network, &mut self.aboard, r, false);
            }
            if !returning && r.status==Status::Moving && r.traffic==Traffic::Migration
                && self.now==r.plan.windows[r.leg].starts {
                r.migration_instant_hold=Some(self.now);
            }
            r.status = if returning { Status::Returning } else { Status::Held };
            r.intercepted_at = returning.then_some(self.now);
            r.merchant_casualty = merchant_casualty;
            r.stop_at_next = false;
            if let Some(event) = r.next_event() { self.events.insert((event, id)); }
            if r.traffic == Traffic::Trade && !returning { self.trade_events.insert(id); }
            self.release_unused(id);
            if returning { self.reserve_return_extension(id); }
        }
        Ok(())
    }

    pub fn next_event(&self) -> Option<i64> { self.events.first().map(|&(at, _)| at) }

    fn invalidate_freight_access(&mut self) {
        self.bulk_routes.clear();
        self.bulk_trees.clear();
        self.merchant_trees.clear();
        self.freight_rates.get_mut().unwrap().retain(|key, _| key.2);
    }

    fn advance_access(&mut self, at: i64) {
        let day = at / MINUTES_PER_DAY;
        if day!=self.now/MINUTES_PER_DAY {self.road_month(day);}
        if day != self.now / MINUTES_PER_DAY && self.network.update_waterways(day) {
            self.invalidate_freight_access();
        }
        self.now = at;
    }

    pub fn advance(&mut self, now: i64) {
        self.advance_with_bunkering(now, &mut (), |_, _, _, _, _, _, _, _| None, |_, _, _, _| {});
    }

    pub(crate) fn advance_with_bunkering<C>(&mut self, now: i64, context: &mut C,
        mut load_bunker: impl FnMut(&Self, u64, usize, &Plan, &BunkerCall, i64, Traffic, &mut C) -> Option<i64>,
        mut train: impl FnMut(&mut Self, u64, i64, &mut C)) {
        while let Some(at) = self.next_event().filter(|&at| at <= now) {
            self.advance_access(at);
            let mut ready = Vec::new();
            while let Some((_, id)) = self.events.first().copied().filter(|&(event, _)| event == at) {
                self.events.pop_first();
                let r = self.state.reservations.get_mut(&id).expect("indexed trip");
                if r.status.aboard() { Self::adjust_aboard(&self.network, &mut self.aboard, r, false); }
                if r.status == Status::Returning {
                    if r.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
                    // The original leg remains uncompleted. Only now has the
                    // ship physically regained its departure terminal.
                    r.status = Status::Held;
                    if r.traffic == Traffic::Trade { self.trade_events.insert(id); }
                    self.release_unused(id);
                } else if r.status == Status::Moving {
                    if r.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
                    self.state.fleet.completed_leg(&r.plan, r.leg, r.freight);
                    let done=&r.plan.route.legs[r.leg];
                    let wear=(r.freight && done.segment_id.starts_with("paid-road:"))
                        .then(||(done.segment_id.clone(),r.plan.load,r.plan.gross_goods_kg()));
                    r.leg += 1;
                    // Hold at the safe terminal as soon as the next sea leg is
                    // blocked, including a future sailing. Restoring the same
                    // blockade must not change Scheduled into Held later.
                    let blocked_next = r.plan.route.legs.get(r.leg).is_some_and(|leg|
                        self.network.blocked_for_trip(r.plan.naval_origin(), &r.plan.route.to)
                            .contains(&leg.segment_id));
                    r.status = if r.leg == r.plan.windows.len() { Status::Arrived }
                        else if r.stop_at_next || blocked_next { Status::Held } else { Status::Scheduled };
                    if r.freight && r.status == Status::Arrived {
                        // (midnight, midnight] matches the closing settlement. Transfers
                        // and interrupted return voyages never reach this branch.
                        let day = (at - 1).div_euclid(MINUTES_PER_DAY);
                        let bucket = &mut self.freight_arrivals[day.rem_euclid(2) as usize];
                        if bucket.0 != day { *bucket = (day, 0); }
                        bucket.1 += u64::from(r.plan.load_units());
                    }
                    r.stop_at_next = false;
                    if r.traffic == Traffic::Trade && matches!(r.status, Status::Held | Status::Arrived) { self.trade_events.insert(id); }
                    // Prior legs were released on their own arrival. Only
                    // an interruption also invalidates the remaining legs.
                    if r.status == Status::Held {
                        self.release_unused(id);
                    } else {
                        let index = r.leg - 1;
                        let route = Arc::clone(&r.plan.route);
                        self.release_edge(&route.legs[index].segment_id, id, index);
                    }
                    if let Some((edge,n,kg))=wear {self.road_load(&edge,n,at/MINUTES_PER_DAY,kg);}
                }
                let r = &self.state.reservations[&id];
                if let Some(event) = r.next_event() {
                    if event == at { ready.push(id); } else { self.events.insert((event, id)); }
                }
            }
            // Moving loads keep their place. Requisitioned freight boards first
            // only when access cuts prevent fulfilling simultaneous reservations.
            ready.sort_by_key(|id| (self.state.reservations[id].traffic != Traffic::PriorityFreight, *id));
            for id in ready {
                let paid = self.can_start(id).then(|| {
                    let r = &self.state.reservations[&id];
                    match r.plan.bunker_calls.get(&r.leg) {
                        Some(call) => load_bunker(self, id, r.leg, &r.plan, call, at, r.traffic, context),
                        None => Some(0),
                    }
                }).flatten();
                if let Some(amount) = paid {
                    let r = self.state.reservations.get_mut(&id).unwrap();
                    if r.plan.pooled_steam && amount > 0 { r.public_bunker_paid = Some((r.leg, amount)); }
                    r.status = Status::Moving;
                    if let Some(trace) = &mut r.journey { trace.board(at); }
                    Self::board_gate(&mut self.state.canal_passages,r);
                    Self::adjust_aboard(&self.network, &mut self.aboard, r, true);
                    if r.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
                    self.events.insert((r.next_event().expect("arrival event"), id));
                    if r.traffic == Traffic::Trade && r.plan.route.legs[r.leg].segment_id
                        == crate::formal_enterprise::baku_rail_fuel::SEGMENT {
                        train(self, id, at, context);
                    }
                } else {
                    let r = self.state.reservations.get_mut(&id).unwrap();
                    r.status = Status::Held;
                    if r.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
                    if r.traffic == Traffic::Trade { self.trade_events.insert(id); }
                    self.release_unused(id);
                }
            }
        }
        self.advance_access(now);
    }

    pub(crate) fn previous_day_freight_arrivals(&self) -> Option<u64> {
        let day = self.now.div_euclid(MINUTES_PER_DAY) - 1;
        if self.observing_since > day * MINUTES_PER_DAY { return None; }
        let (recorded, slots) = self.freight_arrivals[day.rem_euclid(2) as usize];
        Some(if recorded == day { slots } else { 0 })
    }

    pub(crate) fn trade_event_pending(&self) -> bool { !self.trade_events.is_empty() }
    pub(crate) fn trade_events(&self) -> impl Iterator<Item = u64> + '_ {
        self.trade_events.iter().copied()
    }
    pub(crate) fn clear_trade_event(&mut self) { self.trade_events.clear(); }

    // Administrative openings also contain settlements outside the station
    // catalogue. Use the same local catchment radius as resource markets.
    // Bind once from geography, never from today's closures or spare capacity.
    // The original place remains the contracting party and the stock address.
    fn freight_catchments(sources: &WorldSources, net: &TransportNetwork) -> BTreeMap<String, usize> {
        let mut cities = BTreeMap::<_, Vec<_>>::new();
        for (i, node) in net.nodes.iter().enumerate() {
            if node.kind != super::NodeKind::City || net.outgoing[i].is_empty() { continue; }
            if sources.baku_rail && matches!(node.id.as_str(), "place:baku" | "hub:russian_empire:tiflis")
                || sources.donbas_rail && matches!(node.id.as_str(), "hub:russian_empire:kharkov"
                    | "hub:russian_empire:yuzovo" | "hub:russian_empire:yuzovka") {
                continue; // No inferred access legs for neighboring market addresses.
            }
            let Some(unit) = net.unit_at(&node.id) else { continue; };
            let Some(point) = net.node_coordinates(&node.id)
                .or_else(|| sources.places().get(&node.id)?.lon_lat) else { continue; };
            cities.entry(unit).or_default().push((i, point));
        }
        let mut served = BTreeMap::new();
        for (id, unit) in sources.freight_market_places() {
            if net.unit_at(id).is_some() || net.routing_node(id).is_some_and(|station| station != id)
                || net.node(id).is_some_and(|n| n.kind != super::NodeKind::Identity)
                || net.node_ids.get(id).is_some_and(|&i| !net.outgoing[i].is_empty()) { continue; }
            let Some([lon, lat]) = net.node_coordinates(id) else { continue; };
            let Some(candidates) = cities.get(unit) else { continue; };
            let nearest = candidates.iter().map(|&(i, [x, y])| {
                let distance = ((lat - y).to_radians() * 0.5).sin().powi(2)
                    + lat.to_radians().cos() * y.to_radians().cos() * ((lon - x).to_radians() * 0.5).sin().powi(2);
                (i, distance)
            }).min_by(|a,b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = nearest.filter(|&(_, d)| d <= 1_f64.to_radians().sin().powi(2)) {
                served.insert(id.to_owned(), i);
            }
        }
        served
    }

    pub(crate) fn freight_terminal(&self, place: &str) -> Option<&str> {
        self.freight_catchments.get(place).map(|&i| self.network.nodes[i].id.as_str())
            .or_else(|| self.network.routing_node(place))
    }

    pub(crate) fn freight_unit(&self, place: &str) -> Option<&str> {
        self.network.unit_at(place).or_else(|| self.network.unit_at(self.freight_terminal(place)?))
    }

    pub(crate) fn freight_station(&self, place: &str) -> Option<usize> {
        self.freight_terminal(place).and_then(|id| self.network.node_ids.get(id)).copied()
    }

    /// Indicative rates depend on physical access. Timetables and actual fares are quoted per lot.
    pub(crate) fn freight_rates(&self, end: usize, modes: ModeSet, nominal: bool) -> Arc<Vec<Option<FreightAccess>>> {
        self.freight_rates_for(None, end, modes, nominal)
    }

    pub(crate) fn freight_rates_from(&self, from: usize, end: usize, modes: ModeSet, nominal: bool) -> Arc<Vec<Option<FreightAccess>>> {
        self.freight_rates_for(Some(from), end, modes, nominal)
    }

    fn freight_rates_for(&self, from: Option<usize>, end: usize, modes: ModeSet, nominal: bool) -> Arc<Vec<Option<FreightAccess>>> {
        use std::{cmp::Reverse, collections::BinaryHeap};
        let closed = if nominal { BTreeSet::new() } else { self.network.blocked_for_trip(from.map_or("", |i| self.network.nodes[i].id.as_str()), &self.network.nodes[end].id) };
        let key = (end, modes.0, nominal, closed.iter().cloned().collect());
        if let Some(rates) = self.freight_rates.read().unwrap().get(&key) {
            return Arc::clone(&rates.rates);
        }
        let mut queue = BinaryHeap::from([Reverse((0_u64, 0_u64, end))]);
        let mut best = vec![(u64::MAX, u64::MAX); self.incoming.len()];
        best[end] = (0, 0);
        let mut slots = vec![u32::MAX; best.len()];
        let mut parent = vec![(0,0); best.len()];
        let mut edges = Vec::with_capacity(best.len());
        let mut rates = vec![None; best.len()];
        while let Some(Reverse((fare, minutes, node))) = queue.pop() {
            if best[node] != (fare, minutes) { continue; }
            if node != end {
                rates[node] = Some(FreightAccess { fare, slots: slots[node], minutes });
                edges.push((node, parent[node].0, parent[node].1));
            }
            for &(from, segment) in &self.incoming[node] {
                let edge = &self.network.segments[segment];
                if !modes.contains(edge.mode) || closed.contains(&edge.id) || (!nominal && !self.network.availability[segment].supports(1)) { continue; }
                let profile = edge.profile;
                let next = (fare + u64::from(profile.cost_units), minutes + u64::from(profile.travel_minutes));
                if next < best[from] {
                    best[from] = next;
                    let bonus = self.freight_technology.get(from).copied().unwrap_or(0);
                    let cargo = self.network.freight_limits(segment, profile.capacity_units, bonus).cargo_limit;
                    let line = if nominal { profile.capacity_units } else { self.network.availability[segment].capacity_units };
                    parent[from] = (node, segment);
                    slots[from] = slots[node].min(cargo).min(line);
                    queue.push(Reverse((next.0, next.1, from)));
                }
            }
        }
        let rates = Arc::new(rates);
        self.freight_rates.write().unwrap().insert(key, RateTree { rates: Arc::clone(&rates), edges });
        rates
    }

    pub fn occupied_units(&self, segment: &str) -> u32 {
        let Some(segment) = self.network.segment(segment) else { return 0 };
        self.occupied.get(&segment.id).into_iter().flatten().filter_map(|&(id, index)| {
            let r = &self.state.reservations[&id];
            (r.leg == index && r.status.aboard()).then_some(r.plan.load)
        }).sum()
    }

    pub(crate) fn moving_segments(&self) -> impl Iterator<Item = &str> {
        self.occupied.iter().filter_map(|(segment, entries)| {
            entries.iter().any(|&(id, index)| {
                let reservation = &self.state.reservations[&id];
                reservation.leg == index && reservation.status.aboard()
            }).then_some(segment.as_str())
        })
    }

    pub(crate) fn freight_movement_revision(&self) -> u64 { self.freight_movement_revision }
    pub(crate) fn freight_booking_revision(&self) -> u64 { self.freight_booking_revision }

    /// The original leg duration survives interception. Capacity occupancy
    /// may extend to the return event and cannot time a reversed animation.
    pub(crate) fn active_freight_minutes(&self, id: u64) -> Option<i64> {
        let r = self.state.reservations.get(&id)?;
        let window = r.plan.windows.get(r.leg)?;
        (r.freight && r.status.aboard()).then_some(window.ends - window.starts)
    }

    pub(crate) fn queued_cargo_ports(&self) -> BTreeSet<&str> {
        let mut ports = BTreeSet::new();
        for r in self.state.reservations.values() {
            // Scheduled means the preceding leg has actually finished. A later
            // transfer in the itinerary is not yet a load waiting on the quay.
            if !r.freight || r.status != Status::Scheduled || r.plan.departure > self.now
                || r.plan.windows[r.leg].starts <= self.now { continue; }
            let leg = &r.plan.route.legs[r.leg];
            if !self.network.node(&leg.from).is_some_and(|n| n.kind == super::NodeKind::Port)
                || !self.network.availability(&leg.segment_id).is_some_and(|a| a.open)
                || self.network.blocked_for_trip(r.plan.naval_origin(), &r.plan.route.to)
                    .contains(&leg.segment_id) { continue; }
            let berth_full = r.plan.service_limits && self.berth_pool_busy(&leg.segment_id);
            let capacity_full = self.service_capacity(&leg.segment_id, &leg.from)
                .is_some_and(|capacity| capacity.line_used > 0
                    && !capacity.admits(r.plan.load, r.traffic, r.plan.service_limits));
            if berth_full || capacity_full { ports.insert(leg.from.as_str()); }
        }
        ports
    }

    pub(crate) fn reserved_legs(&self, segment: &str) -> impl Iterator<Item = ReservedLeg<'_>> {
        self.occupied.get(segment).into_iter().flatten().map(|&(id, index)| {
            let reservation = &self.state.reservations[&id];
            let window = reservation.occupied_window(index);
            ReservedLeg {
                id,
                leg: &reservation.plan.route.legs[index],
                load_units: reservation.plan.load_units(),
                starts: window.starts,
                ends: window.ends,
                moving: reservation.leg == index && reservation.status.aboard(),
                traffic: reservation.traffic,
            }
        })
    }

    pub(crate) fn freight_leg(&self, id: u64) -> Option<(&RouteLeg, u32, bool)> {
        let r = self.state.reservations.get(&id)?;
        if !r.freight || matches!(r.status, Status::Scheduled | Status::Arrived) {
            return None;
        }
        let interrupted = r.stop_at_next || matches!(r.status, Status::Returning | Status::Held);
        Some((r.plan.route.legs.get(r.leg)?, r.plan.load_units(), interrupted))
    }

    pub(crate) fn held_leg(&self, id: u64) -> Option<&RouteLeg> {
        let reservation = self.state.reservations.get(&id)?;
        if reservation.status != Status::Held { return None; }
        reservation.plan.route.legs.get(reservation.leg)
    }

    /// Booking ceilings are independent of current occupancy. The scheduler checks
    /// occupied windows at the time of each leg, including future connections.
    pub(crate) fn route_load_limit(&self, route: &Route, traffic: Traffic) -> u32 {
        route.legs.iter().map(|leg| {
            let capacity = self.directional_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            self.network.availability(&leg.segment_id).filter(|a| a.open)
                .map_or(0, |a| a.capacity_units.min(capacity.service_limit).min(capacity.class_limit(traffic)))
        }).min().unwrap_or(0)
    }

    fn adjust_aboard(net: &TransportNetwork, loads: &mut [[u64; 4]], trip: &Reservation, boarding: bool) {
        let leg = &trip.plan.route.legs[trip.leg];
        let i = net.segment_ids[&leg.segment_id];
        let class = 2 * usize::from(net.segments[i].from != leg.from) + usize::from(trip.traffic.seats());
        let load = u64::from(trip.plan.load);
        if boarding { loads[i][class] += load; } else { loads[i][class] -= load; }
    }

    pub fn service_capacity(&self, segment: &str, from: &str) -> Option<ServiceCapacity> {
        let segment = self.network.segment(segment)?;
        if segment.from != from && !(segment.bidirectional && segment.to == from) { return None; }
        let access = self.network.availability(&segment.id)?;
        let mut limits = self.directional_limits(&segment.id, from, segment.profile.capacity_units);
        if super::historical::susu::restricted(&segment.id) {
            limits.seat_limit = 0;
            limits.service_limit = limits.cargo_limit;
        }
        limits.line_limit = if access.open { access.capacity_units } else { 0 };
        let loads = self.aboard[self.network.segment_ids[&segment.id]];
        let direction = 2 * usize::from(segment.from != from);
        limits.line_used = u32::try_from(loads.iter().sum::<u64>()).ok()?;
        limits.cargo_used = u32::try_from(loads[direction]).ok()?;
        limits.seats_used = u32::try_from(loads[direction+1]).ok()?;
        limits.service_used = limits.cargo_used + limits.seats_used;
        Some(limits)
    }

    fn can_start(&self, id: u64) -> bool {
        let r = &self.state.reservations[&id];
        if !self.deck_ok(&r.plan,r.traffic) {return false;}
        let leg = &r.plan.route.legs[r.leg];
        if self.network.blocked_for_trip(r.plan.naval_origin(), &r.plan.route.to).contains(&leg.segment_id) { return false; }
        let Some(mut capacity) = self.service_capacity(&leg.segment_id, &leg.from) else { return false };
        let segment = self.network.segment(&leg.segment_id).expect("known service");
        if leg.profile != segment.profile || leg.prototype_only != segment.prototype_only {
            if !self.accepts_installed_profile(segment, leg)
                && !self.network.catalogue.has_historical_profile(&segment.id, leg.profile, leg.prototype_only) {
                return false;
            }
            // Reallocation changes new quotes, not the service mix already booked.
            // Physical closure or a further explicit capacity cut still applies.
            let booked = self.directional_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            capacity.service_limit = booked.service_limit;
            capacity.cargo_limit = booked.cargo_limit;
            capacity.seat_limit = booked.seat_limit;
            let access = self.network.availability(&segment.id).expect("known service access");
            if access.open {
                let line = if access.capacity_units == segment.profile.capacity_units {
                    booked.line_limit
                } else {
                    booked.line_limit.min(access.capacity_units)
                };
                capacity.line_limit = self.state.restrictions.get(&segment.id)
                    .map_or(line, |recorded| line.min(recorded.capacity_units));
            }
        }
        if self.worn_slots(&segment.id)>0 {
            let cap=self.state.restrictions.get(&segment.id).map_or(segment.profile.capacity_units,
                |a|if a.open {a.capacity_units}else{0});
            capacity.line_limit=if self.state.closed.contains(&segment.id) {0}else{cap};
        }
        // Existing moving legs keep their contracted arrival. An unstarted
        // pre-season booking must still have a navigable passage.
        let window = r.plan.windows[r.leg];
        let quay_open = !r.plan.with_quay_at(r.leg) || self.liner_pier(leg).is_none_or(|(pier,_)| {
            let access = self.network.availability[pier];
            access.open && r.plan.load <= access.capacity_units
        });
        if r.plan.heavy.contains_key(&r.leg) {
            if self.network.availability(&segment.id).is_none_or(|a|a.cause.is_some() || a.capacity_units<leg.profile.capacity_units) {return false;}
            capacity.admit_ore(r.plan.load);
        }
        quay_open && capacity.admits(r.plan.load, r.traffic, r.plan.service_limits)
            && self.can_cross(leg, window, r.plan.load, true)
    }

    pub fn active_vehicles(&self) -> impl Iterator<Item = ActiveVehicle<'_>> {
        self.visible.iter().filter_map(|id| self.active_vehicle(*id))
    }

    pub(crate) fn visible_vehicle(&self, id: u64) -> Option<ActiveVehicle<'_>> {
        self.visible.contains(&id).then(|| self.active_vehicle(id)).flatten()
    }

    pub fn active_vehicles_on<'a>(&'a self, segment: &str) -> impl Iterator<Item = ActiveVehicle<'a>> + 'a {
        self.occupied.get(segment).into_iter().flatten().filter_map(|&(id, index)| {
            let r = &self.state.reservations[&id];
            (r.traffic.visible() && r.leg == index).then(|| self.active_vehicle(id)).flatten()
        })
    }

    pub(crate) fn active_vehicle(&self, id: u64) -> Option<ActiveVehicle<'_>> {
        let reservation = self.state.reservations.get(&id)?;
        if !reservation.status.aboard() { return None; }
        let leg = &reservation.plan.route.legs[reservation.leg];
        let window = reservation.plan.windows[reservation.leg];
        let legs = &reservation.plan.route.legs;
        let alongside_seaport = if leg.mode != TransportMode::PortTransfer { None }
            else if legs.get(reservation.leg + 1).is_some_and(|next| next.mode == TransportMode::Shipping) { Some(leg.to.as_str()) }
            else if reservation.leg.checked_sub(1).and_then(|i| legs.get(i)).is_some_and(|previous| previous.mode == TransportMode::Shipping) { Some(leg.from.as_str()) }
            else { None };
        let (from, to, progress) = if reservation.status == Status::Returning {
            let remaining = reservation.return_minute()? - self.now;
            (&leg.to, &leg.from, 1. - remaining as f32 / (window.ends - window.starts) as f32)
        } else {
            (&leg.from, &leg.to, (self.now - window.starts) as f32 / (window.ends - window.starts) as f32)
        };
        Some(ActiveVehicle {
            reservation_id: id,
            alongside_seaport,
            segment_id: &leg.segment_id, from, to, mode: leg.mode,
            progress,
            freight: reservation.freight,
        })
    }

    fn release_unused(&mut self, id: u64) {
        let reservation = &self.state.reservations[&id];
        let edges = reservation.plan.route.legs.iter().enumerate()
            .filter(|(index, _)| !reservation.occupies(*index))
            .map(|(index, leg)| (index, leg.segment_id.clone())).collect::<Vec<_>>();
        for (index, edge) in edges { self.release_edge(&edge, id, index); }
    }

    fn reserve_return_extension(&mut self, id: u64) {
        let r = &self.state.reservations[&id];
        let window = r.plan.windows[r.leg];
        let returns = r.return_minute().expect("validated return event");
        if returns <= window.ends { return; }
        if r.freight { self.freight_booking_revision = self.freight_booking_revision.wrapping_add(1); }
        let leg = &r.plan.route.legs[r.leg];
        let class = self.booking_class(&leg.segment_id, &leg.from, r.traffic);
        self.calendars[self.network.segment_ids[&leg.segment_id]]
            .adjust(Window { starts: window.ends, ends: returns }, class, i64::from(r.plan.load));
    }

    fn validate_returning_capacity(&self, returning: &[u64]) -> io::Result<()> {
        let segments: BTreeSet<_> = returning.iter().map(|id| {
            let r = &self.state.reservations[id];
            r.plan.route.legs[r.leg].segment_id.as_str()
        }).collect();
        for segment in segments {
            let aboard: Vec<_> = self.occupied[segment].iter().filter_map(|&(id, index)| {
                let r = &self.state.reservations[&id];
                (r.leg == index && r.status.aboard()).then_some(r)
            }).collect();
            let nominal = aboard.iter().fold(self.network.segment(segment).expect("validated segment").profile.capacity_units,
                |capacity, r| capacity.max(r.plan.route.legs[r.leg].profile.capacity_units));
            for r in &aboard {
                let leg = &r.plan.route.legs[r.leg];
                // In-flight loads retain their booked limits through access cuts.
                // Nominal windows alone cannot detect an overlap after a late return.
                let bp = r.booked_legacy_bp.get(&r.leg).copied().unwrap_or(0);
                let mut limits = self.network.freight_limits(self.network.segment_ids[segment], nominal, u64::from(bp));
                if r.plan.heavy.contains_key(&r.leg) {limits.admit_ore(r.plan.load);}
                for other in &aboard {
                    limits.line_used = limits.line_used.saturating_add(other.plan.load);
                    if other.plan.route.legs[other.leg].from == leg.from {
                        limits.service_used = limits.service_used.saturating_add(other.plan.load);
                        if other.traffic.seats() { limits.seats_used = limits.seats_used.saturating_add(other.plan.load); }
                        else { limits.cargo_used = limits.cargo_used.saturating_add(other.plan.load); }
                    }
                }
                let class_used = if r.traffic.seats() { limits.seats_used } else { limits.cargo_used };
                if limits.line_used > limits.line_limit || r.plan.service_limits &&
                    (limits.service_used > limits.service_limit || class_used > limits.class_limit(r.traffic)) {
                    return Err(invalid("存档返航载荷超出实际航段容量。"));
                }
            }
        }
        Ok(())
    }

    fn release_edge(&mut self, edge: &str, id: u64, index: usize) {
        if let Some(reservation) = self.state.reservations.get_mut(&id) {
            reservation.booked_legacy_bp.remove(&index);
        }
        let call=self.state.reservations.get(&id).and_then(|r|r.plan.with_quay_at(index).then(||
            self.liner_pier(&r.plan.route.legs[index]).map(|(pier,work)|(pier,r.plan.windows[index].starts,work,r.plan.load))).flatten());
        let Some(entries) = self.occupied.get_mut(edge) else { return };
        let Some(i) = entries.iter().position(|row| *row == (id, index)) else { return };
        if self.state.reservations[&id].freight {
            self.freight_booking_revision = self.freight_booking_revision.wrapping_add(1);
        }
        entries.remove(i);
        let line = self.network.segment_ids[edge];
        let reservation = &self.state.reservations[&id];
        if !reservation.traffic.seats() {
            if let Some(key) = self.berth_edges.get(&line) {
                self.berth_pools.get_mut(key).expect("known berth pool").bookings.adjust(reservation.occupied_window(index), 0, -1);
            }
        }
        if entries.is_empty() { self.occupied.remove(edge); }
        let r = &self.state.reservations[&id];
        let class = self.booking_class(edge, &r.plan.route.legs[index].from, r.traffic);
        self.calendars[line].adjust(r.occupied_window(index), class, -i64::from(r.plan.load));
        if let Some((pier,start,work,load))=call {
            Self::mark_liner_pier(&mut self.calendars,&mut self.berth_pools,self.berth_edges.get(&pier),pier,start,work,load,-1);
        }

    }

    fn booking_class(&self, edge: &str, from: &str, traffic: Traffic) -> usize {
        2 * usize::from(self.network.segment(edge).unwrap().from != from) + usize::from(traffic.seats())
    }

    #[allow(clippy::too_many_arguments)]
    fn first_slot(&self, edge: usize, from: &str, traffic: Traffic, load: u32, limits: ServiceCapacity,
        service_limits: bool, starts: i64, duration: i64, latest: i64, tier: bool) -> Option<i64> {
        if !limits.admits(load, traffic, service_limits) { return None; }
        let calendar = &self.calendars[edge];
        let berth = (!traffic.seats() && service_limits).then(|| self.berth_edges.get(&edge))
            .flatten().map(|key| &self.berth_pools[key]).filter(|pool| pool.explicit || tier);
        let class = 2 * usize::from(self.network.segments[edge].from != from) + usize::from(traffic.seats());
        let total = i64::from(load);
        let fits_line = |used: [i64; 4]| {
            total + used.iter().sum::<i64>() <= i64::from(limits.line_limit)
                && (!service_limits || (total + used[class] + used[class ^ 1] <= i64::from(limits.service_limit)
                    && total + used[class] <= i64::from(limits.class_limit(traffic))))
        };
        let mut candidate = starts;
        while candidate <= latest {
            let line = if calendar.changes.is_empty() { candidate }
                else { calendar.earliest(candidate, duration, latest, fits_line)? };
            let Some(berth) = berth else { return Some(line) };
            let quay = berth.bookings.earliest(line, duration, latest, |used| used[0] < i64::from(berth.slots))?;
            if line == quay { return Some(line); }
            candidate = quay;
        }
        None
    }
    // A bunkering call occupies the actual gateway transfer line and, where
    // enumerated, its shared ocean berths. The short loading interval occupies
    // the start of that leg (not the entire ocean crossing).
    pub(crate) fn has_bunker_terminal(&self, leg: &RouteLeg) -> bool { self.liner_pier(leg).is_some() }

    pub(crate) fn bunker_shore(&self, port: &str) -> Option<&str> {
        let pier = self.network.segment(&format!("transfer:{port}"))
            .or_else(||self.network.segment(&format!("transfer:{}",port.trim_start_matches("place:"))))?;
        (pier.mode == TransportMode::PortTransfer && pier.to == port).then_some(pier.from.as_str())
    }

    fn liner_pier(&self,leg:&RouteLeg)->Option<(usize,i64)> {
        (leg.mode==TransportMode::Shipping).then_some(())?;
        let i=*self.network.segment_ids.get(&format!("transfer:{}",leg.from))
            .or_else(|| self.network.segment_ids.get(&format!("transfer:{}", leg.from.trim_start_matches("place:"))))?;
        let edge=&self.network.segments[i];
        (edge.mode==TransportMode::PortTransfer).then(||(i,i64::from(edge.profile.travel_minutes.min(leg.profile.travel_minutes))))
    }

    fn quay_window(&self,pier:usize,at:i64,work:i64,latest:i64,load:u32,restore:bool,tier:bool)->Option<i64>{
        let edge=&self.network.segments[pier];
        let limit=if restore {edge.profile.capacity_units} else {
            self.network.availability[pier].open.then_some(self.network.availability[pier].capacity_units)?
        };
        let mut t=at;
        loop{
            let line=self.calendars[pier].earliest(t,work,latest,|u|u.iter().sum::<i64>()+i64::from(load)<=i64::from(limit))?;
            let Some(pool)=self.berth_edges.get(&pier).map(|k|&self.berth_pools[k]).filter(|pool| pool.explicit || tier) else{return Some(line)};
            let berth=pool.bookings.earliest(line,work,latest,|u|u[0]<i64::from(pool.slots))?;
            if line==berth{return Some(line)} t=berth;
        }
    }

    fn mark_liner_pier(calendars:&mut [CapacityCalendar],pools:&mut BTreeMap<(String,String),BerthPool>,key:Option<&(String,String)>,
        pier:usize,start:i64,work:i64,load:u32,sign:i64){
        let w=Window{starts:start,ends:start+work};
        calendars[pier].adjust(w,0,sign*i64::from(load));
        if let Some(k)=key{pools.get_mut(k).unwrap().bookings.adjust(w,0,sign)}
    }
    fn fits_reserved(&self, leg: &RouteLeg, window: Window, load: u32, traffic: Traffic, service_limits: bool, booked_bp: u16, tier: bool,heavy:bool) -> bool {
        // validate_plan_profiles has already required an exact released profile.
        // Old permissions are limited to this booked direction and do not affect quotes.
        let mut limits = self.network.freight_limits(self.network.segment_ids[&leg.segment_id],
            leg.profile.capacity_units, u64::from(booked_bp));
        if heavy {limits.admit_ore(load);}
        self.fits(&leg.segment_id, window, load, limits, traffic, &leg.from, service_limits,tier)
    }

    // Today's physical line limit is already enforced by first_slot or can_start.
    // Check the remaining passage [start, end) at each change of the monthly ice
    // margin, including any queue delay and other cargo in a narrower channel.
    fn can_cross(&self, leg: &RouteLeg, window: Window, load: u32, booked: bool) -> bool {
        use crate::calendar::{date_at_day, month_length};
        if !matches!(leg.mode, TransportMode::Shipping | TransportMode::InlandWaterway | TransportMode::PortTransfer)
            || (window.ends - 1) / MINUTES_PER_DAY == self.now / MINUTES_PER_DAY
        {
            return true;
        }
        let i = self.network.segment_ids[&leg.segment_id];
        let Some(link) = self.network.waterways.get(&i) else { return true };
        let mut start = window.starts;
        while start < window.ends {
            let day = start / MINUTES_PER_DAY;
            let limit = link.limit(day, leg.profile.capacity_units);
            if load > limit { return false; }
            let (year, month, date) = date_at_day(day);
            let days_left = month_length(year.rem_euclid(400) as i32, month) - date + 1;
            let next = (day + i64::from(days_left)).saturating_mul(MINUTES_PER_DAY).min(window.ends);
            // For a pre-season booking, today's boarding order decides who
            // keeps the berth. Count vessels already at sea in both directions.
            // Their combined load can only drop after this boundary.
            if booked && start > window.starts {
                let aboard = self.occupied.get(&leg.segment_id).into_iter().flatten()
                    .filter_map(|&(id, index)| {
                        let r = &self.state.reservations[&id];
                        (r.leg == index && r.status.aboard() && r.next_event()? > start)
                            .then_some(u64::from(r.plan.load))
                    }).sum::<u64>();
                if aboard + u64::from(load) > u64::from(limit) { return false; }
            } else if !booked && limit < self.network.availability[i].capacity_units
                && self.calendars[i].earliest(start, next - start, start, |used| {
                    used.iter().sum::<i64>() + i64::from(load) <= i64::from(limit)
                }).is_none()
            {
                return false;
            }
            start = next;
        }
        true
    }

    fn fits_current(&self, leg: &RouteLeg, window: Window, load: u32, traffic: Traffic,heavy:bool) -> bool {
        self.network.availability(&leg.segment_id).is_some_and(|access| {
            let mut limits = self.directional_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            if heavy {
                if traffic!=Traffic::Trade || access.cause.is_some() || access.capacity_units!=leg.profile.capacity_units {return false;}
                limits.admit_ore(load);
            }
            limits.line_limit = access.capacity_units;
            access.open && self.can_cross(leg, window, load, false)
                && self.fits(&leg.segment_id, window, load, limits, traffic, &leg.from, true,true)
        })
    }

    fn fits(&self, segment: &str, window: Window, load: u32, limits: ServiceCapacity, traffic: Traffic, from: &str, service_limits: bool,tier:bool) -> bool {
        self.first_slot(self.network.segment_ids[segment], from, traffic, load, limits, service_limits, window.starts, window.ends - window.starts, window.starts,tier).is_some()
    }

    fn validate_plan(&self, plan: &Plan) -> io::Result<()> {
        self.validate_plan_profiles(plan, false, None)
    }

    fn validate_plan_profiles(&self, plan: &Plan, restoring: bool, path: Option<&BulkRoute>) -> io::Result<()> {
        let route = &plan.route;
        let initial_sea = route.legs.iter().position(|leg| leg.mode == TransportMode::Shipping);
        let calls_valid = plan.bunker_calls.len() < 60
            && plan.bunker_calls.iter().all(|(&index, call)|
                route.legs.get(index).is_some_and(|leg| leg.mode == TransportMode::Shipping
                    && self.liner_pier(leg).is_some()
                    && if plan.pooled_steam {
                        call.good == "coal" && call.estimate > 0
                            && self.pooled_steam_kg(plan.load, leg.profile.travel_minutes) == Some(call.kg)
                    } else {
                        initial_sea.is_some_and(|first| first < index) && matches!(call.good.as_str(), "coal" | "crude_petroleum")
                    })
                && !call.unit.is_empty() && !call.center.is_empty()
                && (1..=i64::from(u32::MAX)).contains(&call.kg)
                && (0..=crate::formal_ledger::MAX_AMOUNT).contains(&call.estimate))
            && if plan.pooled_steam {
                initial_sea.is_some() && route.carrier_account_id.is_none() && plan.steam_vessel.is_none()
                    && plan.liner_fuel_fare.is_none()
                    && route.legs.iter().enumerate().all(|(i,l)|
                        l.mode != TransportMode::Shipping || plan.bunker_calls.contains_key(&i))
            } else {
                (plan.bunker_calls.is_empty() || route.carrier_account_id.is_some())
                    && plan.bunker_calls.values().map(|call| i128::from(call.estimate)).sum::<i128>()
                        <= i128::from(plan.liner_fuel_fare.unwrap_or(0))
            };
        if !calls_valid || !self.valid_heavy_plan(plan) || plan.insured_merchant && initial_sea.is_none()
            || plan.load == 0 || plan.departure < 0 || route.from == route.to || route.legs.is_empty()
            || plan.naval_origin.as_ref().is_some_and(|p|self.network.routing_node(p).is_none())
            || plan.liner_fuel_fare.is_some_and(|c| !(1..=crate::formal_ledger::MAX_AMOUNT).contains(&c)
                || route.carrier_account_id.is_none() || route.legs.len() > 60 || !route.legs.iter().any(|l|l.mode == TransportMode::Shipping))
            || route.legs.len() != plan.windows.len()
            || plan.steam_vessel.as_ref().is_some_and(|name|
                route.carrier_account_id.is_none() || !route.legs.iter().any(|leg| leg.mode == TransportMode::Shipping)
                || !self.steam.sea_passage_profiles.iter().any(|row| &row.vessel == name))
        {
            return Err(invalid("运输路线数据无效。"));
        }
        let mut from = route.from.as_str();
        let mut at = plan.departure;
        let mut totals = (0_u64, 0_u64, 0_u64, u32::MAX);
        for (i, (leg, window)) in route.legs.iter().zip(&plan.windows).enumerate() {
            let segment = if let Some(path) = path {
                self.network.segments.get(path.lines[i]).filter(|s| s.id == leg.segment_id)
            } else {
                self.network.segment(&leg.segment_id)
            }.ok_or_else(|| invalid("运输路线的线路不存在。"))?;
            let direction = segment.from == leg.from && segment.to == leg.to
                || segment.bidirectional && segment.to == leg.from && segment.from == leg.to;
            let current = leg.profile == segment.profile && leg.prototype_only == segment.prototype_only;
            let former = restoring && (self.accepts_installed_profile(segment, leg) || self.network.catalogue
                .has_historical_profile(&segment.id, leg.profile, leg.prototype_only));
            if !direction || leg.from != from || leg.mode != segment.mode || !(current || former) || window.starts < at
                || (segment.id == super::BLACK_SEA && black_sea_departure(leg, window.starts) != Some(window.starts))
                || window.ends.checked_sub(window.starts) != Some(i64::from(leg.profile.travel_minutes))
                || plan.load > leg.profile.capacity_units
            {
                return Err(invalid("运输路线与线路数据不一致。"));
            }
            from = &leg.to;
            at = window.ends;
            totals.0 += u64::from(leg.profile.travel_minutes);
            totals.1 += u64::from(leg.profile.cost_units);
            totals.2 += u64::from(leg.profile.risk_points);
            totals.3 = totals.3.min(leg.profile.capacity_units);
        }
        if from != route.to || (route.travel_minutes, route.cost_units, route.risk_points, route.capacity_units)
            != (totals.0, totals.1, totals.2, Some(totals.3))
            || i64::try_from(totals.1).ok().and_then(|cost| cost.checked_mul(i64::from(plan.load))).is_none()
            || plan.fare_centimes() > crate::formal_ledger::MAX_AMOUNT
        {
            return Err(invalid("运输路线的费用或汇总无效。"));
        }
        Ok(())
    }
}

fn invalid(message: &str) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message) }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    const FORMER_ACCESS: &str = "access:empire_of_japan:hub:empire_of_japan:yokohama";
    const FORMER_FROM: &str = "area:empire_of_japan";
    const FORMER_TO: &str = "hub:empire_of_japan:yokohama";

    #[test]
    fn supplied_departures_keep_rail_and_check_the_loading_end() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let net = &ops.network;
        let a = net.node_ids["place:paris"];
        let b = net.node_ids["place:rouen"];
        let rail = ModeSet::only(TransportMode::Rail);
        let sea = ModeSet::only(TransportMode::Shipping);
        let mut origins = [(a, rail); 64];
        origins[0] = (b, rail);
        origins[1] = (a, sea);
        assert_eq!(ops.supplied_departures(b, &origins, &mut BunkerRoutes::default(),
            |_, _| false), u64::MAX - 3);

        let (from, to) = ops.incoming.iter().enumerate().find_map(|(to, arcs)| {
            arcs.iter().find_map(|&(from, line)| {
                let edge = &net.segments[line];
                (edge.mode == TransportMode::Shipping && from != to && !net.outgoing[to].is_empty()
                    && net.availability[line].supports(1)
                    && net.freight_limits(line, edge.profile.capacity_units, 0).class_limit(Traffic::Trade) > 0
                    && ops.pooled_steam_kg(1, edge.profile.travel_minutes).is_some()
                    && !net.blocked_for_trip(&net.nodes[from].id, &net.nodes[to].id).contains(&edge.id))
                    .then_some((from, to))
            })
        }).expect("operating sea leg");
        for (port, expected) in [(to, 0), (from, 1)] {
            assert_eq!(ops.supplied_departures(to, &[(from, sea)], &mut BunkerRoutes::default(),
                |p, kg| p == net.nodes[port].id.as_str() && kg > 0), expected);
        }
    }

    #[test]
    fn bulk_technology_refresh_matches_cold_routes_in_both_directions() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let a = ops.network.node_ids["place:paris"];
        let b = ops.network.node_ids["place:rouen"];
        let n = ops.service_capacity("rail_paris_rouen", "place:paris").unwrap().cargo_limit;
        let read = |ops: &mut Operations| {
            let mut routes = Vec::new();
            for (start, end) in [(a, b), (b, a)] {
                let rate = ops.freight_rates(end, ModeSet::ALL, false)[start].map(|r| (r.fare, r.minutes, r.slots));
                for load in [1, n, n + 1] {
                    let path = ops.station_route(start, end, ModeSet::ALL, load)
                        .map(|p| (Arc::clone(&p.route), p.ceiling));
                    routes.push((rate, path));
                }
            }
            routes
        };
        let original = read(&mut ops);
        for bonus in [10_000, 0] {
            let mut modifiers = vec![0; ops.network.nodes.len()];
            modifiers[a] = bonus;
            ops.set_freight_technology(modifiers);
            let refreshed = read(&mut ops);
            ops.bulk_trees.clear();
            ops.bulk_routes.clear();
            ops.freight_rates.get_mut().unwrap().clear();
            assert_eq!(refreshed, read(&mut ops));
            assert_eq!(refreshed == original, bonus == 0);
        }
    }

    fn former_service_bookings(ops: &Operations, departure: i64, bookings: &[(u32, Traffic, bool)]) -> OperationsState {
        let former = ops.network.catalogue.former_profiles[FORMER_ACCESS].iter()
            .find(|old| old.version == crate::transport::profile_history::ProfileVersion::UnsplitNationalAccess)
            .expect("historical unsplit Yokohama access profile");
        let (profile, prototype_only) = (former.profile, former.prototype_only);
        // This persisted catalogue profile had 67 line slots: 51 per service,
        // 45 for freight and 34 for seats. The allocated link is now smaller.
        assert_eq!(profile.capacity_units, 67);
        assert!(ops.network.segment(FORMER_ACCESS).unwrap().profile.capacity_units < 34);
        let mut state = OperationsState::default();
        for &(load, traffic, reverse) in bookings {
            let (from, to) = if reverse { (FORMER_TO, FORMER_FROM) } else { (FORMER_FROM, FORMER_TO) };
            let mut route = ops.direct_route(FORMER_ACCESS, from, to).unwrap();
            route.legs[0].profile = profile;
            route.legs[0].prototype_only = prototype_only;
            route.travel_minutes = u64::from(profile.travel_minutes);
            route.cost_units = u64::from(profile.cost_units);
            route.risk_points = u64::from(profile.risk_points);
            route.capacity_units = Some(profile.capacity_units);
            let plan = Plan { crossing:None,heavy:BTreeMap::new(),freight_gates:false, route: Arc::new(route), naval_origin: None, steam_vessel: None, liner_fuel_fare: None, bunker_calls: BTreeMap::new(), pooled_steam: false, tier_berths: false, insured_merchant: false, load, departure,
                windows: vec![Window { starts: departure, ends: departure + i64::from(profile.travel_minutes) }],
                congestion_tariff: true, service_limits: true };
            state.reservations.insert(state.next_id, Reservation { road_booked:None, migration_rail_book:(traffic==Traffic::Migration).then(MigrationRailBook::default), migration_instant_hold:None, journey: (traffic == Traffic::Migration).then_some(
                MigrationJourney { anchor:state.next_id,legacy:false,paid:true,first:if departure == 0 { FirstBoard::At(0) } else { FirstBoard::Awaiting } }), plan, freight: !traffic.seats(), traffic, leg: 0,
                status: if departure == 0 { Status::Moving } else { Status::Scheduled }, stop_at_next: false, intercepted_at: None, merchant_casualty: false,
                booked_legacy_bp: BTreeMap::new(), public_bunker_paid: None, public_fare_earned: false });
            state.next_id += 1;
        }
        state
    }

    #[test]
    fn former_profiles_restore_all_service_limits_and_keep_committed_departures() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let reference = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let modes = ModeSet::only(TransportMode::Domestic).with(TransportMode::Rail);
        for departure in [0, 100] {
            let mut state = former_service_bookings(&reference, departure,
                &[(45, Traffic::Trade, false), (6, Traffic::Passenger, false)]);
            state.restrictions.insert(FORMER_ACCESS.into(), SegmentAvailability { open: true, capacity_units: 67, cause: None });
            let old_route = state.reservations[&1].plan.route.clone();
            let ends = state.reservations[&1].plan.arrival_minute();
            let saved = serde_json::to_vec(&state).unwrap();
            let mut ops = Operations::restore(bootstrap.sources(), 1, serde_json::from_slice(&saved).unwrap()).unwrap();
            assert!(ops.plan(1).unwrap().service_limits);
            assert_eq!(ops.plan(1).unwrap().route(), old_route.as_ref());
            assert_eq!(ops.plan(1).unwrap().first_departure_minute(), departure);
            assert_eq!(ops.plan(1).unwrap().arrival_minute(), ends);
            // New bookings use the connected railway, while older reservations
            // retain the window on the retired Yokohama access leg.
            assert!(ops.quote_direct(FORMER_ACCESS, FORMER_FROM, FORMER_TO).is_err());
            assert!(ops.quote_service(FORMER_FROM, FORMER_TO, modes, 45, 1, Traffic::Trade).is_err());
            let next = ops.quote_service(FORMER_FROM, FORMER_TO, modes, 1, 1, Traffic::Trade).unwrap();
            assert_eq!(next.first_departure_minute(), 1);
            assert!(next.route().legs.iter().any(|leg| leg.mode == TransportMode::Rail));
            assert!(next.route().legs.iter().all(|leg| leg.segment_id != FORMER_ACCESS));
            // Restoring the migrated state again keeps the accepted profile too.
            let saved = serde_json::to_vec(ops.state()).unwrap();
            ops = Operations::restore(bootstrap.sources(), 1, serde_json::from_slice(&saved).unwrap()).unwrap();
            if departure > 1 { ops.advance(departure); }
            assert!(ops.moving(1) && ops.moving(2));
            assert_eq!(ops.occupied_units(FORMER_ACCESS), 51);
            ops.advance(ends);
            assert_eq!(ops.completed(1), Some(FORMER_TO));
            assert_eq!(ops.completed(2), Some(FORMER_TO));
        }
    }

    #[test]
    fn former_profiles_still_reject_cargo_seat_service_and_line_overloads() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let reference = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        for bookings in [
            vec![(46, Traffic::Trade, false)],
            vec![(35, Traffic::Passenger, false)],
            vec![(45, Traffic::Trade, false), (7, Traffic::Passenger, false)],
            vec![(45, Traffic::Trade, false), (23, Traffic::Trade, true)],
        ] {
            let saved = former_service_bookings(&reference, 0, &bookings);
            assert!(Operations::restore(bootstrap.sources(), 1, saved).is_err());
        }
        let mut tampered = former_service_bookings(&reference, 0, &[(45, Traffic::Trade, false)]);
        let route = Arc::make_mut(&mut tampered.reservations.get_mut(&1).unwrap().plan.route);
        route.legs[0].profile.capacity_units = 68;
        route.capacity_units = Some(68);
        assert!(Operations::restore(bootstrap.sources(), 1, tampered).is_err());
    }

    #[test]
    fn former_scheduled_profiles_still_obey_runtime_closures_and_capacity_cuts() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let reference = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        // A genuine cut in the old catalogue must survive normalization for new bookings.
        let mut saved = former_service_bookings(&reference, 100, &[(45, Traffic::Trade, false)]);
        saved.restrictions.insert(FORMER_ACCESS.into(), SegmentAvailability { open: true, capacity_units: 44, cause: None });
        let ops = Operations::restore(bootstrap.sources(), 1, saved).unwrap();
        assert_eq!(ops.state().restrictions[FORMER_ACCESS].capacity_units, 44);
        let saved = serde_json::to_vec(ops.state()).unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 1, serde_json::from_slice(&saved).unwrap()).unwrap();
        ops.advance(100);
        assert_eq!(ops.held(1), Some(FORMER_FROM));
        for open in [false, true] {
            let saved = former_service_bookings(&reference, 100, &[(45, Traffic::Trade, false)]);
            let mut ops = Operations::restore(bootstrap.sources(), 1, saved).unwrap();
            ops.set_access(FORMER_ACCESS, open, 1).unwrap();
            ops.advance(100);
            assert_eq!(ops.held(1), Some(FORMER_FROM));
            assert_eq!(ops.occupied_units(FORMER_ACCESS), 0);
        }
    }

    #[test]
    fn service_cargo_and_seat_limits_share_line_slots_and_restore_legacy_loads() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let edge = "rail_paris_rouen";
        let (from, to) = ("place:paris", "place:rouen");
        let cap = ops.service_capacity(edge, from).unwrap();
        let freight = ops.quote_service(from, to, rail, cap.cargo_limit, 0, Traffic::Trade).unwrap();
        let clears = freight.arrival_minute();
        let cargo = ops.reserve_trade(freight).unwrap();
        let next = ops.quote_service(from, to, rail, 1, 0, Traffic::PlayerFreight).unwrap();
        assert_eq!(next.first_departure_minute(), clears);
        let free = cap.service_limit - cap.cargo_limit;
        let riders = ops.quote(from, to, rail, free, 0).unwrap();
        assert_eq!(riders.first_departure_minute(), 0);
        let riders = ops.reserve_migration(riders).unwrap();
        assert_eq!(ops.quote(from, to, rail, 1, 0).unwrap().first_departure_minute(), clears);
        assert_eq!(ops.quote(to, from, rail, 1, 0).unwrap().first_departure_minute(), 0);
        let loaded = ops.service_capacity(edge, from).unwrap();
        assert_eq!((loaded.line_used, loaded.service_used, loaded.cargo_used, loaded.seats_used),
            (cap.service_limit, cap.service_limit, cap.cargo_limit, free));

        ops.finish(riders);
        let mut saved = serde_json::to_value(ops.state()).unwrap();
        let old = saved["reservations"][cargo.to_string()]["plan"].as_object_mut().unwrap();
        old.remove("service_limits");
        old.insert("load".into(), cap.line_limit.into());
        let mut ops = Operations::restore(bootstrap.sources(), 0, serde_json::from_value(saved).unwrap()).unwrap();
        assert_eq!(ops.occupied_units(edge), cap.line_limit);
        assert_eq!(ops.quote(to, from, rail, 1, 0).unwrap().first_departure_minute(), clears);
        ops.advance(clears);
        assert_eq!(ops.occupied_units(edge), 0);
    }

    #[test]
    fn logistics_backend_scheduled_freight_revision_tracks_only_committed_changes() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let plan = ops.quote_service("place:paris", "place:rouen", rail, 2, 1, Traffic::Trade).unwrap();
        let start = ops.freight_booking_revision();
        let id = ops.reserve_trade(plan.clone()).unwrap();
        let reserved = ops.freight_booking_revision();
        assert_ne!(start, reserved);
        assert_eq!(ops.freight_movement_revision(), 0);
        ops.stop(id).unwrap();
        let stopped = ops.freight_booking_revision();
        assert_ne!(reserved, stopped);
        ops.finish(id);
        assert!(ops.stop(id).is_err());
        ops.advance(2);
        assert!(ops.reserve_trade(plan).is_err());
        assert_eq!(ops.freight_booking_revision(), stopped);
    }

    #[test]
    fn reduced_service_prioritizes_pending_freight_and_keeps_boarded_load() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let edge = "rail_paris_rouen";
        let from = "place:paris";
        let to = "place:rouen";
        let aboard = ops.quote_service(from, to, rail, 3, 0, Traffic::Trade).unwrap();
        let arrival = aboard.arrival_minute();
        let moving = ops.reserve_trade(aboard).unwrap();
        let civilian = ops.quote(from, to, rail, 2, 1).unwrap();
        let civilian = ops.reserve_migration(civilian).unwrap();
        let priority = ops.quote_service(from, to, rail, 2, 1, Traffic::PriorityFreight).unwrap();
        let priority = ops.reserve_priority_freight(priority).unwrap();
        ops.set_access(edge, true, 5).unwrap();
        ops.advance(1);
        assert_eq!(ops.occupied_units(edge), 5);
        assert!(ops.moving(moving) && ops.moving(priority));
        assert_eq!(ops.held(civilian), Some(from));
        assert_eq!(ops.next_event(), Some(arrival));
        ops.advance(arrival);
        assert_eq!(ops.occupied_units(edge), 2);
        ops.advance(arrival + 1);
        assert_eq!(ops.occupied_units(edge), 0);
    }
    #[test]
    fn naval_blockade_holds_a_future_sailing_at_transfer_and_restores_identically() {
        let b = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(b.sources(), 0, OperationsState::default()).unwrap();
        let mut plan = ops.quote_service("place:le_havre", "place:london", ModeSet::ALL, 1, 0, Traffic::Trade).unwrap();
        let sea = plan.route.legs.iter().position(|l| l.mode == TransportMode::Shipping).unwrap();
        assert!(sea > 0);
        let edge = plan.route.legs[sea].segment_id.clone();
        let terminal = plan.route.legs[sea].from.clone();
        let at = plan.windows[sea-1].ends;
        // A later scheduled sailing, after the cargo has reached its port.
        for window in plan.windows.iter_mut().skip(sea) { window.starts += 1440; window.ends += 1440; }
        let lot = ops.reserve_trade(plan).unwrap();
        let owners = BTreeMap::from([("place:london".into(), vec!["organization:gov_british_isles_1900".into()])]);
        let blocked = BTreeMap::from([("organization:gov_british_isles_1900".into(), BTreeSet::from([edge]))]);
        ops.set_naval_access(owners.clone(), blocked.clone()).unwrap();
        ops.advance(at);
        assert_eq!(ops.held(lot), Some(terminal.as_str()));
        assert!(ops.unused_fare(lot).unwrap() > 0);
        let saved = serde_json::to_value(ops.state()).unwrap();
        let mut restored = Operations::restore(b.sources(), at, serde_json::from_value(saved.clone()).unwrap()).unwrap();
        restored.set_naval_access(owners, blocked).unwrap();
        assert_eq!(saved, serde_json::to_value(restored.state()).unwrap());
        assert_eq!(ops.unused_fare(lot), restored.unused_fare(lot));
    }

    fn ten_day_sailing(ops: &Operations, departure: i64, load: u32, traffic: Traffic, origin: Option<&str>) -> Plan {
        let sea = ops.network.segment("sea:031").unwrap();
        assert_eq!(sea.profile.travel_minutes, 10 * 1440);
        ops.schedule(ops.direct_route(&sea.id, &sea.from, &sea.to).unwrap(), load, departure,
            traffic, i64::MAX, origin).unwrap()
    }

    #[test]
    fn returning_voyage_drops_the_outbound_eta_before_docking() {
        assert_eq!(Status::Scheduled.inbound_eta(90), Some(90));
        assert_eq!(Status::Moving.inbound_eta(90), Some(90));
        assert_eq!(Status::Returning.inbound_eta(90), None);
        assert_eq!(Status::Held.inbound_eta(90), None);
        assert_eq!(Status::Arrived.inbound_eta(90), Some(90));
    }

    #[test]
    fn intercepted_sailing_returns_from_its_position_and_only_refunds_unused_travel() {
        const DAY: i64 = 1440;
        let b = WorldBootstrap::load().unwrap();
        for day in [2, 5, 7] {
            let mut ops = Operations::restore(b.sources(), 0, OperationsState::default()).unwrap();
            let plan = ten_day_sailing(&ops, 0, 1, Traffic::PlayerFreight, None);
            let contract = serde_json::to_value(&plan).unwrap();
            let (from, to, fare) = (plan.route.from.clone(), plan.route.to.clone(), plan.fare_centimes());
            assert!(fare > 0);
            let id = ops.reserve_freight(plan).unwrap();
            ops.advance(day * DAY);
            let position = ops.visible_vehicle(id).unwrap().progress;
            let owners = BTreeMap::from([(from.clone(), vec!["organization:gov_british_isles_1900".into()])]);
            let blocked = BTreeMap::from([("organization:gov_british_isles_1900".into(), BTreeSet::from(["sea:031".into()]))]);
            ops.set_naval_access(owners.clone(), blocked.clone()).unwrap();
            let vehicle = ops.visible_vehicle(id).unwrap();
            assert_eq!((vehicle.from, vehicle.to), (to.as_str(), from.as_str()));
            assert!((1. - vehicle.progress - position).abs() < 0.00001);
            assert!(ops.moving(id));
            assert_eq!(ops.held(id), None);
            assert_eq!(ops.completed(id), None);
            assert_eq!(ops.unused_fare(id), None);
            let returns = 2 * day * DAY;
            assert_eq!(ops.return_arrival_minute(id), Some(returns));
            assert_eq!(ops.next_event(), Some(returns));
            // Neither cancellation, a physical closure, nor repeated/lifted naval
            // controls can turn an at-sea ship into a refundable docked load.
            ops.stop(id).unwrap();
            ops.set_closed("sea:031", true).unwrap();
            ops.set_naval_access(owners.clone(), BTreeMap::new()).unwrap();
            ops.set_naval_access(owners.clone(), blocked.clone()).unwrap();
            assert!(ops.moving(id) && ops.held(id).is_none() && ops.unused_fare(id).is_none());
            let saved = serde_json::to_value(ops.state()).unwrap();
            let mut premature = saved.clone();
            premature["reservations"][id.to_string()]["status"] = "Held".into();
            assert!(Operations::restore(b.sources(), day * DAY, serde_json::from_value(premature).unwrap()).is_err());
            let mut restored = Operations::restore(b.sources(), day * DAY, serde_json::from_value(saved.clone()).unwrap()).unwrap();
            restored.set_naval_access(owners, blocked).unwrap();
            assert_eq!(saved, serde_json::to_value(restored.state()).unwrap());
            assert_eq!(restored.next_event(), Some(returns));
            assert_eq!(serde_json::to_value(restored.plan(id).unwrap()).unwrap(), contract);
            restored.advance((day + 1) * DAY);
            let position = 1. - restored.visible_vehicle(id).unwrap().progress;
            assert!((position - (day - 1) as f32 / 10.).abs() < 0.00001);
            restored.advance(returns);
            assert_eq!(restored.held(id), Some(from.as_str()));
            assert_eq!(restored.completed(id), None);
            assert!(!restored.moving(id));
            let spent = (fare * (2 * day).min(10) + 9) / 10;
            assert_eq!(restored.unused_fare(id), Some(fare - spent));
            assert_eq!(restored.occupied_units("sea:031"), 0);
            let saved = serde_json::to_vec(restored.state()).unwrap();
            let docked = Operations::restore(b.sources(), returns, serde_json::from_slice(&saved).unwrap()).unwrap();
            assert_eq!(docked.held(id), Some(from.as_str()));
            assert_eq!(docked.unused_fare(id), Some(fare - spent));
        }
    }

    #[test]
    fn late_return_keeps_capacity_until_docking_and_restores_pending_departures() {
        const DAY: i64 = 1440;
        let b = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(b.sources(), 0, OperationsState::default()).unwrap();
        let sea = ops.network.segment("sea:031").unwrap();
        let from = sea.from.clone();
        let load = ops.service_capacity(&sea.id, &from).unwrap().cargo_limit;
        let first = ten_day_sailing(&ops, 0, load, Traffic::Trade, None);
        let first = ops.reserve_trade(first).unwrap();
        let later = ten_day_sailing(&ops, 10 * DAY, load, Traffic::Trade, Some("place:paris"));
        let later = ops.reserve_trade(later).unwrap();
        ops.advance(7 * DAY);
        let owners = BTreeMap::from([(from.clone(), vec!["organization:gov_british_isles_1900".into()])]);
        let blocked = BTreeMap::from([("organization:gov_british_isles_1900".into(), BTreeSet::from(["sea:031".into()]))]);
        ops.set_naval_access(owners.clone(), blocked.clone()).unwrap();
        assert_eq!(ops.return_arrival_minute(first), Some(14 * DAY));
        assert_eq!(ops.reserved_legs("sea:031").find(|r| r.id == first).unwrap().ends, 14 * DAY);
        // The second booking remains promised, but cannot board over the returning
        // full cargo service. Fresh bookings also respect its extended occupancy.
        let fresh = ten_day_sailing(&ops, 7 * DAY, 1, Traffic::Trade, Some("place:paris"));
        assert_eq!(fresh.first_departure_minute(), 20 * DAY);
        let saved = serde_json::to_value(ops.state()).unwrap();
        let mut tampered = saved.clone();
        tampered["reservations"][later.to_string()]["status"] = "Moving".into();
        assert!(Operations::restore(b.sources(), 11 * DAY, serde_json::from_value(tampered).unwrap()).is_err());
        let mut restored = Operations::restore(b.sources(), 7 * DAY, serde_json::from_value(saved.clone()).unwrap()).unwrap();
        restored.set_naval_access(owners, blocked).unwrap();
        assert_eq!(saved, serde_json::to_value(restored.state()).unwrap());
        restored.advance(10 * DAY);
        assert!(restored.moving(first));
        assert_eq!(restored.unused_fare(first), None);
        assert_eq!(restored.held(later), Some(from.as_str()));
        assert_eq!(restored.occupied_units("sea:031"), load);
        restored.advance(14 * DAY);
        assert_eq!(restored.held(first), Some(from.as_str()));
        assert_eq!(restored.unused_fare(first), Some(0));
        assert_eq!(restored.occupied_units("sea:031"), 0);
    }

    #[test]
    fn returning_legacy_seats_keep_their_contract_alongside_new_freight() {
        let b = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(b.sources(), 0, OperationsState::default()).unwrap();
        let plan = ten_day_sailing(&ops, 0, 1, Traffic::Passenger, None);
        let from = plan.route.from.clone();
        let seat_limit = ops.service_capacity("sea:031", &from).unwrap().seat_limit;
        let passenger = ops.reserve(plan).unwrap();
        let mut saved = serde_json::to_value(ops.state()).unwrap();
        saved["reservations"][passenger.to_string()]["plan"]["service_limits"] = false.into();
        saved["reservations"][passenger.to_string()]["plan"]["load"] = (seat_limit + 1).into();
        let mut ops = Operations::restore(b.sources(), 0, serde_json::from_value(saved).unwrap()).unwrap();
        let freight = ten_day_sailing(&ops, 0, 1, Traffic::Trade, None);
        let freight = ops.reserve_trade(freight).unwrap();
        ops.advance(7 * 1440);
        let owners = BTreeMap::from([(from, vec!["organization:gov_british_isles_1900".into()])]);
        let blocked = BTreeMap::from([("organization:gov_british_isles_1900".into(), BTreeSet::from(["sea:031".into()]))]);
        ops.set_naval_access(owners, blocked).unwrap();
        let saved = serde_json::to_value(ops.state()).unwrap();
        let restored = Operations::restore(b.sources(), 7 * 1440, serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert_eq!(saved, serde_json::to_value(restored.state()).unwrap());
        assert!(restored.moving(passenger) && restored.moving(freight));
        assert_eq!(restored.occupied_units("sea:031"), seat_limit + 2);
    }

    #[test]
    fn unstarted_sailing_keeps_legacy_restore_and_resumes_after_blockade_lifts() {
        let b = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(b.sources(), 0, OperationsState::default()).unwrap();
        let plan = ten_day_sailing(&ops, 1440, 1, Traffic::Trade, None);
        let (from, to, fare) = (plan.route.from.clone(), plan.route.to.clone(), plan.fare_centimes());
        let id = ops.reserve_trade(plan).unwrap();
        let saved = serde_json::to_value(ops.state()).unwrap();
        assert!(saved["reservations"][id.to_string()].get("intercepted_at").is_none());
        let mut ops = Operations::restore(b.sources(), 0, serde_json::from_value(saved).unwrap()).unwrap();
        let owners = BTreeMap::from([(from.clone(), vec!["organization:gov_british_isles_1900".into()])]);
        let blocked = BTreeMap::from([("organization:gov_british_isles_1900".into(), BTreeSet::from(["sea:031".into()]))]);
        ops.set_naval_access(owners.clone(), blocked).unwrap();
        assert_eq!(ops.held(id), Some(from.as_str()));
        assert_eq!(ops.unused_fare(id), Some(fare));
        assert_eq!(ops.return_arrival_minute(id), None);
        ops.set_naval_access(owners, BTreeMap::new()).unwrap();
        let onward = ops.quote_held_trade(id, &from, &to, ModeSet::only(TransportMode::Shipping), 1, 0).unwrap();
        assert_eq!(onward.naval_origin(), from);
        let arrival = onward.arrival_minute();
        let onward = ops.reserve_trade(onward).unwrap();
        ops.finish(id);
        assert!(ops.moving(onward));
        ops.advance(arrival);
        assert_eq!(ops.completed(onward), Some(to.as_str()));
    }

}
