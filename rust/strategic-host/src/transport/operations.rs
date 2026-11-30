//! Transport reservations use half-open GameClock intervals on physical segments.
use super::{map_data, ModeSet, Route, RouteError, RouteLeg, SegmentAvailability, TransportMode, TransportNetwork, TransportRequest};
use crate::formal_bootstrap::WorldSources;
use super::freight_policy::{capacity_quanta, FreightTerms, FREIGHT_TONNES_PER_CAPACITY_POINT_V1};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::{Arc, RwLock}};

// Wave 7-B scenario calibration: keep a new trade order's cumulative queue within
// one four-week economic review. Previously only its first departure had a
// deadline, so later bottlenecks could tie up goods and cash for many years.
// This budgets waiting only; all published travel times and physical limits remain.
const MAX_TRADE_QUEUE_DAYS: i64 = 28;
const MAX_TRADE_QUEUE_MINUTES: i64 = MAX_TRADE_QUEUE_DAYS * crate::formal_clock::MINUTES_PER_DAY;

#[derive(Clone, Serialize, Deserialize)]
pub struct Plan {
    route: Route,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    naval_origin: Option<String>,
    load: u32,
    departure: i64,
    windows: Vec<Window>,
    #[serde(default)]
    congestion_tariff: bool,
    #[serde(default)]
    service_limits: bool,
    #[serde(default, skip_serializing_if = "FreightTerms::is_legacy")]
    freight_terms: FreightTerms,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Window {
    starts: i64,
    ends: i64,
}

impl Plan {
    pub fn route(&self) -> &Route { &self.route }
    pub(crate) fn naval_origin(&self) -> &str { self.naval_origin.as_deref().unwrap_or(&self.route.from) }
    pub fn load_units(&self) -> u32 { self.load }
    pub fn departure_minute(&self) -> i64 { self.departure }
    pub fn first_departure_minute(&self) -> i64 {
        self.windows.first().map_or(self.departure, |window| window.starts)
    }
    pub fn arrival_minute(&self) -> i64 {
        self.windows.last().map_or(self.departure, |window| window.ends)
    }

    fn leg_fare(&self, index: usize) -> i64 {
        let leg = &self.route.legs[index];
        let rate = self.freight_terms.fare_per_load(leg.profile.cost_units);
        let base = i64::from(rate).checked_mul(i64::from(self.load)).unwrap_or(i64::MAX);
        let ready = if index == 0 { self.departure } else { self.windows[index - 1].ends };
        let duration = i64::from(leg.profile.travel_minutes);
        let wait = (self.windows[index].starts - ready).clamp(0, duration);
        // Queueing increases the booking quote up to 25% of that leg's base rate.
        let supplement = if self.congestion_tariff && duration > 0 {
            (i128::from(base) * i128::from(wait) / (4 * i128::from(duration))) as i64
        } else { 0 };
        base.saturating_add(supplement)
    }

    pub fn fare_centimes(&self) -> i64 {
        (0..self.route.legs.len()).map(|i| self.leg_fare(i)).fold(0, i64::saturating_add)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Status { Scheduled, Moving, Returning, Held, Arrived }

impl Status {
    fn aboard(self) -> bool { matches!(self, Self::Moving | Self::Returning) }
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
    fn seats(self) -> bool { matches!(self, Self::Passenger | Self::Migration) }
    fn visible(self) -> bool { matches!(self, Self::Passenger | Self::PlayerFreight) }
    fn freight_terms(self) -> FreightTerms { if self.seats() { FreightTerms::Legacy } else { FreightTerms::CURRENT } }
}

/// Line, service and cargo limits/usage are integer shared capacity quanta.
/// One new freight tonne occupies one quantum; a seat or legacy booked tonne
/// retains one original capacity point (1,000 quanta in the frozen v1 policy).
/// Seat limits and usage remain actual people. The released three-quarter
/// service, two-third cargo and one-half seat shares are otherwise unchanged.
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

    // Packing and handling improve the directional freight allowance. Seats and
    // the shared physical track/berth limit still compete under the same rules.
    pub(super) fn with_freight_technology(n: u32, basis_points: u64) -> Self {
        let mut limits = Self::nominal(n);
        let gain = (u64::from(limits.cargo_limit) * basis_points.min(10_000)).div_ceil(10_000);
        limits.cargo_limit = n.min(limits.cargo_limit.saturating_add(gain as u32));
        limits.service_limit = limits.service_limit.max(limits.cargo_limit);
        limits
    }

    pub(super) fn with_freight_capacity(n: u32, basis_points: u64) -> Option<Self> {
        let mut limits = Self::with_freight_technology(n, basis_points);
        limits.line_limit = capacity_quanta(limits.line_limit)?;
        limits.service_limit = capacity_quanta(limits.service_limit)?;
        limits.cargo_limit = capacity_quanta(limits.cargo_limit)?;
        Some(limits)
    }

    fn class_quanta(&self, traffic: Traffic) -> u64 {
        if traffic.seats() { u64::from(self.seat_limit) * u64::from(FREIGHT_TONNES_PER_CAPACITY_POINT_V1) }
        else { u64::from(self.cargo_limit) }
    }

    fn available_load(&self, traffic: Traffic, terms: FreightTerms, service_limits: bool) -> u32 {
        let mut free = u64::from(self.line_limit.saturating_sub(self.line_used));
        if service_limits {
            let class_used = if traffic.seats() {
                u64::from(self.seats_used) * u64::from(FREIGHT_TONNES_PER_CAPACITY_POINT_V1)
            } else { u64::from(self.cargo_used) };
            free = free.min(u64::from(self.service_limit.saturating_sub(self.service_used)))
                .min(self.class_quanta(traffic).saturating_sub(class_used));
        }
        let per_load = terms.shared_load(1, traffic.seats()).expect("one capacity share fits");
        (free / u64::from(per_load)) as u32
    }

    fn admits(&self, load: u32, traffic: Traffic, terms: FreightTerms, service_limits: bool) -> bool {
        load <= self.available_load(traffic, terms, service_limits)
    }

    pub(super) fn admits_current(&self, load: u32, traffic: Traffic) -> bool {
        self.admits(load, traffic, traffic.freight_terms(), true)
    }
}

#[derive(Serialize, Deserialize)]
struct Reservation {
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
}

impl Reservation {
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
        let Some(returns) = self.return_minute() else { return 0 };
        let window = self.plan.windows[self.leg];
        let duration = window.ends - window.starts;
        // Pay for the outward and return travel at the booked rate, up to the
        // prepaid leg fare. No refund is due before the ship actually docks.
        let used = (returns - window.starts).min(duration);
        ((i128::from(self.plan.leg_fare(self.leg)) * i128::from(used)
            + i128::from(duration) - 1) / i128::from(duration)) as i64
    }

    fn station(&self) -> &str {
        self.plan.route.legs.get(self.leg).map_or(&self.plan.route.to, |leg| &leg.from)
    }
}

#[derive(Serialize, Deserialize)]
pub struct OperationsState {
    next_id: u64,
    closed: BTreeSet<String>,
    #[serde(default)]
    restrictions: BTreeMap<String, SegmentAvailability>,
    reservations: BTreeMap<u64, Reservation>,
}

impl Default for OperationsState {
    fn default() -> Self {
        Self { next_id: 1, closed: BTreeSet::new(), restrictions: BTreeMap::new(), reservations: BTreeMap::new() }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FreightAccess {
    pub fare: u64,
    pub slots: u32,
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

pub(crate) struct BulkRoute {
    pub route: Route,
    pub ceiling: u32,
}

impl BulkRoute {
    /// One current freight tonne, before the separately quoted congestion supplement.
    pub(crate) fn base_fare_per_tonne(&self) -> i64 {
        self.route.legs.iter().map(|leg| i64::from(FreightTerms::CURRENT.fare_per_load(leg.profile.cost_units)))
            .fold(0, i64::saturating_add)
    }
}

/// One physically completed leg at the fare frozen in its paid reservation.
/// Current availability, future tariff changes and uncompleted legs are irrelevant.
pub(crate) struct CompletedTradeLeg<'a> {
    pub index: usize,
    pub from: &'a str,
    pub to: &'a str,
    pub segment: &'a str,
    pub completed_minute: i64,
    pub fare_centimes: i64,
}

pub struct Operations {
    network: TransportNetwork,
    freight_technology: Vec<u64>,
    state: OperationsState,
    occupied: BTreeMap<String, Vec<(u64, usize)>>,
    calendars: BTreeMap<String, CapacityCalendar>,
    bulk_routes: BTreeMap<(String, String, u8), Option<Arc<BulkRoute>>>,
    freight_rates: RwLock<BTreeMap<(usize, u8, bool, Vec<String>), Arc<Vec<Option<FreightAccess>>>>>,
    incoming: Vec<Vec<(usize, usize)>>,
    trade_event: bool,
    // Derived work list, rebuilt from active completed progress on native restore.
    trade_income_dirty: BTreeSet<u64>,
    visible: BTreeSet<u64>,
    events: BTreeSet<(i64, u64)>,
    freight_movement_revision: u64,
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

impl Operations {
    pub fn restore(sources: &WorldSources, now: i64, state: OperationsState) -> io::Result<Self> {
        Self::restore_with_freight_technology(sources, now, state, Vec::new())
    }

    pub(crate) fn restore_with_freight_technology(sources: &WorldSources, now: i64, state: OperationsState, freight_technology: Vec<u64>) -> io::Result<Self> {
        let network = map_data::load_world_network(sources, 64)?;
        // Reject unrepresentable sources/saves instead of overflowing scaled
        // shared capacity. Every current and released profile is checked.
        if network.segments.iter().any(|s| capacity_quanta(s.profile.capacity_units).is_none())
            || network.catalogue.former_profiles.values().flatten()
                .any(|p| capacity_quanta(p.profile.capacity_units).is_none())
            || state.restrictions.values().any(|a| capacity_quanta(a.capacity_units).is_none()) {
            return Err(invalid("transport capacity exceeds the physical freight representation"));
        }
        // Shared-stop saves have one physical restriction, always under the
        // released parent ID. Old saves never had these new child IDs. Reject
        // them instead of letting map iteration order reopen a closed parent.
        // Existing spelling aliases of an unsplit segment remain admissible.
        if state.closed.iter().chain(state.restrictions.keys()).any(|id| {
            network.segment(id).is_some_and(|segment|
                network.service_id(id) != Some(segment.id.as_str()))
        }) {
            return Err(invalid("partial railway restrictions must use their parent service ID"));
        }
        let mut incoming = vec![Vec::new(); network.nodes.len()];
        for (from, arcs) in network.outgoing.iter().enumerate() {
            for arc in arcs { incoming[arc.to].push((from, arc.segment)); }
        }
        let mut operations = Self { network, freight_technology, state, incoming, trade_event: false, trade_income_dirty: BTreeSet::new(), calendars: BTreeMap::new(), bulk_routes: BTreeMap::new(), freight_rates: RwLock::default(), occupied: BTreeMap::new(), visible: BTreeSet::new(), events: BTreeSet::new(), freight_movement_revision: 0, now };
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
                if former.iter().any(|old| access.capacity_units <= old.profile.capacity_units) {
                    access.capacity_units = access.capacity_units.min(current_capacity);
                }
            }
            operations.network.apply_availability(id, access).map_err(io::Error::other)?;
        }
        for reservation in operations.state.reservations.values_mut() {
            if reservation.freight && reservation.traffic == Traffic::Passenger { reservation.traffic = Traffic::PlayerFreight; }
            if reservation.freight == reservation.traffic.seats()
                || reservation.traffic.seats() && !reservation.plan.freight_terms.is_legacy() {
                return Err(invalid("存档运输服务与载荷种类不符。"));
            }
        }
        for (&id, reservation) in &operations.state.reservations {
            if reservation.traffic.visible() { operations.visible.insert(id); }
            if reservation.traffic == Traffic::Trade && reservation.leg > 0 {
                operations.trade_income_dirty.insert(id);
            }
            operations.validate_plan_profiles(&reservation.plan, true)?;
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
            if id == 0 || id >= operations.state.next_id || !status_valid || !interception_valid
                || (reservation.stop_at_next && reservation.status != Status::Moving)
            {
                return Err(invalid("存档运输预约状态无效。"));
            }
            if let Some(event) = reservation.next_event() { operations.events.insert((event, id)); }
            for (index, window) in reservation.plan.windows.iter().enumerate() {
                if reservation.occupies(index) {
                    let leg = &reservation.plan.route.legs[index];
                    if !operations.fits_reserved(leg, *window, reservation.plan.load, reservation.traffic, reservation.plan.freight_terms, reservation.plan.service_limits) {
                        return Err(invalid("存档运输预约超出线路容量。"));
                    }
                    operations.occupied.entry(leg.segment_id.clone()).or_default().push((id, index));
                    let class = operations.booking_class(&leg.segment_id, &leg.from, reservation.traffic);
                    operations.calendars.entry(operations.network.service_id(&leg.segment_id).expect("known service").to_owned()).or_default().adjust(*window, class, i64::from(reservation.plan.freight_terms.shared_load(reservation.plan.load, reservation.traffic.seats())
                        .ok_or_else(|| invalid("saved transport load exceeds capacity representation"))?));
                }
            }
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
    pub fn network(&self) -> &TransportNetwork { &self.network }
    pub fn contains_node(&self, place: &str) -> bool { self.network.node(place).is_some() }

    pub(crate) fn departure_technology(&self, mut modifier: impl FnMut(&str) -> u64) -> Vec<u64> {
        self.network.nodes.iter().zip(&self.network.outgoing)
            .map(|(node, arcs)| if arcs.is_empty() { 0 } else { modifier(&node.id) }).collect()
    }

    pub(crate) fn set_freight_technology(&mut self, modifiers: Vec<u64>) {
        if self.freight_technology != modifiers {
            self.freight_technology = modifiers;
            self.network.cache.clear();
            self.bulk_routes.clear();
            self.freight_rates.get_mut().unwrap().clear();
            self.network.availability_revision = self.network.availability_revision.wrapping_add(1);
        }
    }

    fn directional_limits(&self, from: &str, nominal: u32) -> ServiceCapacity {
        let bonus = self.network.node_ids.get(from).and_then(|&i| self.freight_technology.get(i));
        ServiceCapacity::with_freight_capacity(nominal, bonus.copied().unwrap_or(0)).expect("validated transport profile")
    }

    fn service_limits(&self, segment: &str, from: &str, nominal: u32) -> ServiceCapacity {
        let origin = self.network.service_origin(segment, from).expect("known service direction");
        self.directional_limits(origin, nominal)
    }

    fn service_bookings<'a>(&'a self, segment: &str) -> impl Iterator<Item = (u64, usize)> + 'a {
        self.network.service_group(segment).into_iter().flatten().flat_map(move |&index| {
            self.occupied.get(&self.network.segments[index].id).into_iter().flatten().copied()
        })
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

    pub(crate) fn has_cargo_service(&self, place: &str) -> bool {
        self.network.routing_node(place).and_then(|id| self.network.node_ids.get(id))
            .is_some_and(|&index| self.network.outgoing[index].iter().any(|arc| {
                let segment = &self.network.segments[arc.segment];
                let place = self.network.nodes[index].id.as_str();
                self.service_capacity(&segment.id, place).is_some_and(|capacity| capacity.admits_current(1, Traffic::PlayerFreight))
            }))
    }

    pub fn quote(&mut self, from: &str, to: &str, modes: ModeSet, load: u32, departure: i64) -> io::Result<Plan> {
        self.quote_service(from, to, modes, load, departure, Traffic::Passenger)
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
        if from == to || departure < self.now { return Err(invalid("请选择不同的目的地和有效的出发时间。")); }
        let route = self.network.route_with_origin(&TransportRequest {
            from: from.into(), to: to.into(), allowed_modes: modes, capacity_units: load,
        }, Some(traffic), &self.freight_technology, naval_origin).map_err(|error| invalid(match &error {
            RouteError::RiverGap(_, reason) => reason.as_str(),
            RouteError::UnknownEndpoint(_) => "未知交通地点。",
            RouteError::UnrefinedEndpoint(_) => "地点已登记，交通连接尚未细化。",
            RouteError::Unreachable => "所选方式没有可用的已知通路。",
            RouteError::Disrupted => "线路中断，当前没有可通行的路线。",
            RouteError::InsufficientCapacity { .. } => "载荷超出可用线路容量。",
            RouteError::InvalidDemand => "运输载荷必须大于零。",
        }))?;
        if route.legs.is_empty() { return Err(invalid("出发地和目的地指向同一交通节点。")); }
        self.schedule(route, load, departure, traffic, i64::MAX, naval_origin)
    }

    /// Retain the original contracting origin through neutral transshipment ports.
    pub(crate) fn quote_held_trade(&mut self, reservation:u64, from:&str, to:&str, modes:ModeSet, load:u32, departure:i64)->io::Result<Plan> {
        let previous=self.plan(reservation).ok_or_else(||invalid("missing held cargo"))?;
        let origin=previous.naval_origin().to_owned();
        self.quote_service_from_origin(from, to, &origin, modes, load, departure, Traffic::Trade)
    }

    // A lot is sized to this path's physical bottleneck. Increasing its load up to the
    // ceiling cannot reveal a shorter path than the one already found for one slot.
    pub(crate) fn bulk_route(&mut self, from: &str, to: &str, modes: ModeSet) -> Option<Arc<BulkRoute>> {
        let key = (from.to_owned(), to.to_owned(), modes.0);
        if let Some(route) = self.bulk_routes.get(&key) { return route.clone(); }
        let result = self.network.route_for_service(&TransportRequest { from: from.into(), to: to.into(),
            allowed_modes: modes, capacity_units: 1 }, Some(Traffic::Trade), &self.freight_technology).ok()
            .filter(|route| !route.legs.is_empty()).map(|route| {
                let ceiling = self.route_load_limit(&route, Traffic::Trade);
                Arc::new(BulkRoute { route, ceiling })
            });
        self.bulk_routes.insert(key, result.clone());
        result
    }

    pub(crate) fn quote_bulk(&self, path: &BulkRoute, load: u32, now: i64, latest: i64) -> io::Result<Plan> {
        if load == 0 || load > path.ceiling || now < self.now { return Err(invalid("无有效货运载荷或发车时间。")); }
        self.schedule(path.route.clone(), load, now, Traffic::Trade, latest, None)
    }

    /// Terminal diagnostics use the same route and reservation calendars as actual
    /// bulk orders. Only derived route caches may change; no slot is reserved.
    pub(crate) fn headless_trade_probe(&mut self, from: &str, to: &str, modes: ModeSet,
        requested_load: u32, now: i64) -> serde_json::Value {
        use serde_json::json;
        let Some(path) = self.bulk_route(from, to, modes) else {
            return json!({"from": from, "to": to, "requested_load_tonnes": requested_load,
                "error": "no live bulk route"});
        };
        let load = requested_load.min(path.ceiling);
        let latest = now.saturating_add(crate::formal_clock::MINUTES_PER_DAY - 1);
        let quote = |load| match self.quote_bulk(&path, load, now, latest) {
            Ok(plan) => json!({"load_tonnes": load, "fare_minor": plan.fare_centimes(),
                "first_departure_minute": plan.first_departure_minute(),
                "arrival_minute": plan.arrival_minute(),
                "queue_minutes": plan.arrival_minute() - now - path.route.travel_minutes as i64,
                "windows": plan.windows.iter().map(|w| json!({"starts": w.starts, "ends": w.ends})).collect::<Vec<_>>()}),
            Err(error) => json!({"load_tonnes": load, "error": error.to_string()}),
        };
        let legs: Vec<_> = path.route.legs.iter().map(|leg| {
            let current = self.service_capacity(&leg.segment_id, &leg.from).map(|c| json!({
                "line_limit": c.line_limit, "service_limit": c.service_limit,
                "cargo_limit_tonnes": c.cargo_limit, "seat_limit": c.seat_limit,
                "line_used": c.line_used, "service_used": c.service_used,
                "cargo_reserved_tonne_capacity": c.cargo_used, "seats_used": c.seats_used,
            }));
            let mut bookings = 0_u64;
            let mut freight_tonne_minutes = 0_u64;
            let mut seat_minutes = 0_u64;
            let mut last_clear = now;
            for (id, index) in self.service_bookings(&leg.segment_id) {
                let trip = &self.state.reservations[&id];
                let window = trip.plan.windows[index];
                if !trip.occupies(index) || window.ends <= now { continue; }
                bookings += 1;
                let remaining = window.ends - window.starts.max(now);
                let area = u64::from(trip.plan.load).saturating_mul(remaining as u64);
                if trip.traffic.seats() { seat_minutes = seat_minutes.saturating_add(area); }
                else { freight_tonne_minutes = freight_tonne_minutes.saturating_add(area); }
                last_clear = last_clear.max(window.ends);
            }
            json!({"segment": leg.segment_id, "from": leg.from, "to": leg.to,
                "mode": leg.mode, "travel_minutes": leg.profile.travel_minutes,
                "abstract_cost_per_leg": leg.profile.cost_units,
                "base_minor_per_tonne": FreightTerms::CURRENT.fare_per_load(leg.profile.cost_units),
                "nominal_shared_line_load": leg.profile.capacity_units, "current": current,
                "shared_service": self.network.service_id(&leg.segment_id),
                "outstanding_booked_legs_both_directions": bookings,
                "outstanding_freight_tonne_minutes_both_directions": freight_tonne_minutes,
                "outstanding_seat_minutes_both_directions": seat_minutes,
                "last_booked_clear_minute": last_clear,
                "source": self.network.evidence(&leg.segment_id).map(|e| e.source.as_str())})
        }).collect();
        json!({"from": from, "to": to, "requested_load_tonnes": requested_load,
            "quoted_load_tonnes": load, "route_load_ceiling_tonnes": path.ceiling,
            "nominal_travel_minutes": path.route.travel_minutes,
            "base_minor_per_tonne": path.base_fare_per_tonne(),
            "freight_terms": FreightTerms::CURRENT,
            "tonnes_per_capacity_point": FREIGHT_TONNES_PER_CAPACITY_POINT_V1,
            "full_lot": quote(load), "one_tonne": quote(1), "legs": legs})
    }

    fn direct_route(&self, segment_id: &str, from: &str, to: &str) -> io::Result<Route> {
        let segment = self.network.segment(segment_id).ok_or_else(|| invalid("线路不存在。"))?;
        let profile = segment.profile;
        let route = Route {
            from: from.into(), to: to.into(),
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
        if !self.network.availability(segment).is_some_and(|access| access.supports(1)) {
            return Err(invalid("线路目前中断或没有运力。"));
        }
        self.schedule(self.direct_route(segment, from, to)?, 1, self.now, Traffic::Passenger, i64::MAX, None)
    }

    pub(crate) fn import_journey(&mut self, segment: &str, from: &str, to: &str, starts: i64, ends: i64) -> io::Result<u64> {
        let route = self.direct_route(segment, from, to)?;
        let plan = Plan { route, naval_origin: None, load: 1, departure: starts, windows: vec![Window { starts, ends }], congestion_tariff: false, service_limits: false, freight_terms: FreightTerms::Legacy };
        self.validate_plan(&plan)?;
        let limits = self.service_limits(segment, from, plan.route.legs[0].profile.capacity_units);
        if !(starts <= self.now && self.now < ends)
            || !self.fits(segment, plan.windows[0], 1, limits, Traffic::Passenger, FreightTerms::Legacy, from, false)
        {
            return Err(invalid("旧存档的在途预约无效。"));
        }
        self.insert(plan, Traffic::Passenger, Status::Moving)
    }

    fn schedule(&self, mut route: Route, load: u32, departure: i64, traffic: Traffic, latest: i64, naval_origin: Option<&str>) -> io::Result<Plan> {
        // Keep nominal profiles for persistent plans. Current restrictions are checked separately.
        let mut capacity = u32::MAX;
        for leg in &mut route.legs {
            leg.profile = self.network.segment(&leg.segment_id).expect("route leg is known").profile;
            capacity = capacity.min(leg.profile.capacity_units);
        }
        route.capacity_units = Some(capacity);
        if route.legs.iter().any(|l| self.network.blocked_for_trip(naval_origin.unwrap_or(&route.from), &route.to).contains(&l.segment_id)) { return Err(invalid("belligerent cargo blocked at sea")); }
        let mut at = departure;
        let mut windows = Vec::with_capacity(route.legs.len());
        let mut remaining_wait = (traffic == Traffic::Trade).then_some(MAX_TRADE_QUEUE_MINUTES);
        for leg in &route.legs {
            let duration = i64::from(leg.profile.travel_minutes);
            let access = self.network.availability(&leg.segment_id).filter(|a| a.open).ok_or_else(|| invalid("线路中断。"))?;
            let mut limits = self.service_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            limits.line_limit = capacity_quanta(access.capacity_units).expect("validated transport access");
            let queue_latest = remaining_wait.map_or(i64::MAX, |left| at.saturating_add(left));
            let leg_latest = if windows.is_empty() { latest.min(queue_latest) } else { queue_latest };
            let starts = self.first_slot(&leg.segment_id, &leg.from, traffic, traffic.freight_terms(), load, limits, true, at, duration, leg_latest)
                .ok_or_else(|| invalid("线路容量不足。"))?;
            if let Some(left) = &mut remaining_wait { *left -= starts - at; }
            at = starts.checked_add(duration).ok_or_else(|| invalid("运输时间超出世界时钟范围。"))?;
            windows.push(Window { starts, ends: at });
        }
        let plan = Plan { route, naval_origin: naval_origin.map(str::to_owned), load, departure, windows, congestion_tariff: true, service_limits: true, freight_terms: traffic.freight_terms() };
        self.validate_plan(&plan)?;
        Ok(plan)
    }

    pub fn reserve(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::Passenger) }
    pub fn reserve_freight(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::PlayerFreight) }

    pub fn reserve_migration(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::Migration) }
    pub(crate) fn reserve_trade(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::Trade) }
    pub fn reserve_priority_freight(&mut self, plan: Plan) -> io::Result<u64> { self.book(plan, Traffic::PriorityFreight) }

    fn book(&mut self, plan: Plan, traffic: Traffic) -> io::Result<u64> {
        self.validate_plan(&plan)?;
        if traffic.seats() && !plan.freight_terms.is_legacy() { return Err(invalid("freight tariff cannot price a passenger seat")); }
        if plan.route.legs.iter().any(|l| self.network.blocked_for_trip(plan.naval_origin(), &plan.route.to).contains(&l.segment_id)) { return Err(invalid("naval access changed since quote")); }
        if plan.departure < self.now { return Err(invalid("出发报价已过期。")); }
        for (leg, &window) in plan.route.legs.iter().zip(&plan.windows) {
            if !self.fits_current(leg, window, plan.load, traffic, plan.freight_terms) {
                return Err(invalid("线路可用时间已改变，请重新查询。"));
            }
        }
        let status = if plan.windows[0].starts == self.now { Status::Moving } else { Status::Scheduled };
        self.insert(plan, traffic, status)
    }

    fn insert(&mut self, plan: Plan, traffic: Traffic, status: Status) -> io::Result<u64> {
        let id = self.state.next_id;
        self.state.next_id = id.checked_add(1).ok_or_else(|| invalid("运输预约编号已用尽。"))?;
        for (index, leg) in plan.route.legs.iter().enumerate() {
            self.occupied.entry(leg.segment_id.clone()).or_default().push((id, index));
            let class = self.booking_class(&leg.segment_id, &leg.from, traffic);
            self.calendars.entry(self.network.service_id(&leg.segment_id).expect("known service").to_owned()).or_default().adjust(plan.windows[index], class, i64::from(plan.freight_terms.shared_load(plan.load, traffic.seats())
                .ok_or_else(|| invalid("transport load exceeds capacity representation"))?));
        }
        if traffic.visible() { self.visible.insert(id); }
        let reservation = Reservation { plan, freight: !traffic.seats(), traffic, leg: 0, status, stop_at_next: false, intercepted_at: None };
        if reservation.freight && status == Status::Moving {
            self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1);
        }
        if let Some(event) = reservation.next_event() { self.events.insert((event, id)); }
        self.state.reservations.insert(id, reservation);
        Ok(id)
    }

    pub(crate) fn remaining_modes(&self, id: u64) -> impl Iterator<Item = TransportMode> + '_ {
        self.state.reservations.get(&id).into_iter().flat_map(|r| r.plan.route.legs[r.leg..].iter().map(|leg| leg.mode))
    }

    pub fn plan(&self, id: u64) -> Option<&Plan> { Some(&self.state.reservations.get(&id)?.plan) }
    /// Restore an old owned lot's source before deriving naval access. An explicit
    /// source is immutable; this migration must never rewrite its route or tariff.
    pub(crate) fn bind_freight_origin(&mut self, id: u64, origin: &str) -> io::Result<()> {
        let origin_node = self.network.routing_node(origin).ok_or_else(|| invalid("货物原始出发地无效。"))?;
        let reservation = self.state.reservations.get_mut(&id).ok_or_else(|| invalid("货运预约不存在。"))?;
        if !reservation.freight || reservation.plan.naval_origin.as_deref()
            .is_some_and(|previous| self.network.routing_node(previous) != Some(origin_node)) {
            return Err(invalid("货运预约与货物原始出发地不一致。"));
        }
        if reservation.plan.naval_origin.is_none() { reservation.plan.naval_origin = Some(origin.to_owned()); }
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
    pub fn completed(&self, id: u64) -> Option<&str> { self.station_with_status(id, Status::Arrived) }
    pub fn held(&self, id: u64) -> Option<&str> { self.station_with_status(id, Status::Held) }

    fn station_with_status(&self, id: u64, status: Status) -> Option<&str> {
        let reservation = self.state.reservations.get(&id)?;
        (reservation.status == status).then(|| reservation.station())
    }

    pub(crate) fn trade_income_reservations(&self) -> impl Iterator<Item = u64> + '_ {
        self.trade_income_dirty.iter().copied()
    }

    /// The saved leg cursor advances only after physical arrival. Thus [0, leg)
    /// is earned and [leg, len) is still reserved for future service or refund.
    pub(crate) fn completed_trade_legs(&self, id: u64) -> impl Iterator<Item = CompletedTradeLeg<'_>> {
        self.state.reservations.get(&id).filter(|r| r.traffic == Traffic::Trade)
            .into_iter().flat_map(|reservation| (0..reservation.leg).map(move |index| {
                let leg = &reservation.plan.route.legs[index];
                CompletedTradeLeg { index, from: &leg.from, to: &leg.to, segment: &leg.segment_id,
                    completed_minute: reservation.plan.windows[index].ends,
                    fare_centimes: reservation.plan.leg_fare(index) }
            }))
    }

    pub(crate) fn clear_trade_income(&mut self, id: u64) {
        self.trade_income_dirty.remove(&id);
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
                if reservation.traffic == Traffic::Trade { self.trade_event = true; }
            }
            Status::Moving => reservation.stop_at_next = true,
            Status::Returning | Status::Held | Status::Arrived => return Ok(()),
        }
        self.release_unused(id);
        Ok(())
    }

    pub fn finish(&mut self, id: u64) {
        self.trade_income_dirty.remove(&id);
        self.visible.remove(&id);
        if let Some(reservation) = self.state.reservations.get(&id) {
            let edges: Vec<_> = reservation.plan.route.legs.iter().map(|leg| leg.segment_id.clone()).collect();
            for (index, edge) in edges.iter().enumerate() { self.release_edge(edge, id, index); }
        }
        if let Some(reservation) = self.state.reservations.remove(&id) {
            if reservation.freight && reservation.status.aboard() {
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

    pub(crate) fn apply_access(&mut self, segment: &str, access: SegmentAvailability) -> io::Result<()> {
        if capacity_quanta(access.capacity_units).is_none() { return Err(invalid("transport access exceeds capacity representation")); }
        self.network.apply_availability(segment, access).map_err(io::Error::other)?;
        self.bulk_routes.clear();
        self.freight_rates.get_mut().unwrap().clear();
        let segment = self.network.service_id(segment).expect("known service");
        // Clear saved spelling aliases of this service before recording its
        // one canonical restriction. Native partial keys are rejected above.
        self.state.closed.retain(|id| self.network.service_id(id) != Some(segment));
        self.state.restrictions.retain(|id, _| self.network.service_id(id) != Some(segment));
        if !(access.open && self.network.segment(segment).is_some_and(|s| s.profile.capacity_units == access.capacity_units)) {
            self.state.restrictions.insert(segment.into(), access);
        }
        Ok(())
    }

    /// Derived from declared-war fleet control, independently of physical closures.
    /// Unsailed loads wait at their terminal. A ship already at sea must return
    /// from its current position before the existing diversion/refund path runs.
    pub(crate) fn set_naval_access(&mut self, owners: BTreeMap<String, Vec<String>>, blocked: BTreeMap<String, BTreeSet<String>>) -> io::Result<()> {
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
            let returning = r.status == Status::Moving && self.now > r.plan.windows[r.leg].starts;
            if returning && self.now.checked_add(self.now - r.plan.windows[r.leg].starts).is_none() {
                return Err(invalid("返航时间超出世界时钟范围。"));
            }
            interrupted.push((id, returning));
        }
        self.network.sea_owners = owners;
        self.network.sea_blockades = blocked;
        self.network.availability_revision = self.network.availability_revision.wrapping_add(1);
        self.network.cache.clear(); self.bulk_routes.clear(); self.freight_rates.get_mut().unwrap().clear();
        for (id, returning) in interrupted {
            let r = self.state.reservations.get_mut(&id).unwrap();
            if let Some(event) = r.next_event() { self.events.remove(&(event,id)); }
            if r.freight && r.status == Status::Moving { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
            r.status = if returning { Status::Returning } else { Status::Held };
            r.intercepted_at = returning.then_some(self.now);
            r.stop_at_next = false;
            if let Some(event) = r.next_event() { self.events.insert((event, id)); }
            if r.traffic == Traffic::Trade && !returning { self.trade_event = true; }
            self.release_unused(id);
            if returning { self.reserve_return_extension(id); }
        }
        Ok(())
    }

    pub fn next_event(&self) -> Option<i64> { self.events.first().map(|&(at, _)| at) }

    pub fn advance(&mut self, now: i64) {
        while let Some(at) = self.next_event().filter(|&at| at <= now) {
            let mut ready = Vec::new();
            while let Some((_, id)) = self.events.first().copied().filter(|&(event, _)| event == at) {
                self.events.pop_first();
                let r = self.state.reservations.get_mut(&id).expect("indexed trip");
                if r.status == Status::Returning {
                    if r.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
                    // The original leg remains uncompleted. Only now has the
                    // ship physically regained its departure terminal.
                    r.status = Status::Held;
                    if r.traffic == Traffic::Trade { self.trade_event = true; }
                    self.release_unused(id);
                } else if r.status == Status::Moving {
                    if r.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
                    r.leg += 1;
                    // Hold at the safe terminal as soon as the next sea leg is
                    // blocked, including a future sailing. Restoring the same
                    // blockade must not change Scheduled into Held later.
                    let blocked_next = r.plan.route.legs.get(r.leg).is_some_and(|leg|
                        self.network.blocked_for_trip(r.plan.naval_origin(), &r.plan.route.to)
                            .contains(&leg.segment_id));
                    r.status = if r.leg == r.plan.windows.len() { Status::Arrived }
                        else if r.stop_at_next || blocked_next { Status::Held } else { Status::Scheduled };
                    r.stop_at_next = false;
                    if r.traffic == Traffic::Trade {
                        self.trade_event = true;
                        self.trade_income_dirty.insert(id);
                    }
                    self.release_unused(id);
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
                if self.can_start(id) {
                    let r = self.state.reservations.get_mut(&id).unwrap();
                    r.status = Status::Moving;
                    if r.freight { self.freight_movement_revision = self.freight_movement_revision.wrapping_add(1); }
                    self.events.insert((r.next_event().expect("arrival event"), id));
                } else {
                    let r = self.state.reservations.get_mut(&id).unwrap();
                    r.status = Status::Held;
                    if r.traffic == Traffic::Trade { self.trade_event = true; }
                    self.release_unused(id);
                }
            }
        }
        self.now = now;
    }

    pub(crate) fn trade_event_pending(&self) -> bool { self.trade_event }
    pub(crate) fn clear_trade_event(&mut self) { self.trade_event = false; }

    pub(crate) fn freight_station(&self, place: &str) -> Option<usize> {
        self.network.routing_node(place).and_then(|id| self.network.node_ids.get(id)).copied()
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
            return Arc::clone(rates);
        }
        let mut queue = BinaryHeap::from([Reverse((0_u64, 0_u64, end))]);
        let mut best = vec![(u64::MAX, u64::MAX); self.incoming.len()];
        best[end] = (0, 0);
        let mut slots = vec![u32::MAX; best.len()];
        let mut rates = vec![None; best.len()];
        while let Some(Reverse((minutes, fare, node))) = queue.pop() {
            if best[node] != (minutes, fare) { continue; }
            if node != end { rates[node] = Some(FreightAccess { fare, slots: slots[node] }); }
            for &(from, segment) in &self.incoming[node] {
                let edge = &self.network.segments[segment];
                if !modes.contains(edge.mode) || closed.contains(&edge.id) || (!nominal && !self.network.availability[segment].supports(1)) { continue; }
                let profile = edge.profile;
                let next = (minutes + u64::from(profile.travel_minutes), fare + u64::from(FreightTerms::CURRENT.fare_per_load(profile.cost_units)));
                if next < best[from] {
                    best[from] = next;
                    let bonus = self.freight_technology.get(self.network.service_origin_index(segment, from)).copied().unwrap_or(0);
                    let cargo = ServiceCapacity::with_freight_capacity(profile.capacity_units, bonus).expect("validated transport profile").cargo_limit;
                    let points = if nominal { profile.capacity_units } else { self.network.availability[segment].capacity_units };
                    let line = capacity_quanta(points).expect("validated transport access");
                    slots[from] = slots[node].min(cargo).min(line);
                    queue.push(Reverse((next.0, next.1, from)));
                }
            }
        }
        let rates = Arc::new(rates);
        self.freight_rates.write().unwrap().insert(key, Arc::clone(&rates));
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

    pub(crate) fn held_leg(&self, id: u64) -> Option<&RouteLeg> {
        let reservation = self.state.reservations.get(&id)?;
        if reservation.status != Status::Held { return None; }
        reservation.plan.route.legs.get(reservation.leg)
    }

    /// Booking ceilings are independent of current occupancy. The scheduler checks
    /// occupied windows at the time of each leg, including future connections.
    pub(crate) fn route_load_limit(&self, route: &Route, traffic: Traffic) -> u32 {
        route.legs.iter().map(|leg| {
            let mut capacity = self.service_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            self.network.availability(&leg.segment_id).filter(|a| a.open)
                .map_or(0, |a| {
                    capacity.line_limit = capacity_quanta(a.capacity_units).expect("validated transport access");
                    capacity.available_load(traffic, traffic.freight_terms(), true)
                })
        }).min().unwrap_or(0)
    }

    pub fn service_capacity(&self, segment: &str, from: &str) -> Option<ServiceCapacity> {
        let segment = self.network.segment(segment)?;
        if segment.from != from && !(segment.bidirectional && segment.to == from) { return None; }
        let access = self.network.availability(&segment.id)?;
        let mut limits = self.service_limits(&segment.id, from, segment.profile.capacity_units);
        limits.line_limit = if access.open { capacity_quanta(access.capacity_units)? } else { 0 };
        for (id, index) in self.service_bookings(&segment.id) {
            let trip = &self.state.reservations[&id];
            if trip.leg != index || !trip.status.aboard() { continue; }
            let load = trip.plan.load;
            let shared = trip.plan.freight_terms.shared_load(load, trip.traffic.seats())?;
            limits.line_used = limits.line_used.checked_add(shared)?;
            let booked = &trip.plan.route.legs[index];
            if self.booking_class(&booked.segment_id, &booked.from, Traffic::Trade)
                == self.booking_class(&segment.id, from, Traffic::Trade) {
                limits.service_used = limits.service_used.checked_add(shared)?;
                if trip.traffic.seats() { limits.seats_used = limits.seats_used.checked_add(load)?; }
                else { limits.cargo_used = limits.cargo_used.checked_add(shared)?; }
            }
        }
        Some(limits)
    }

    fn can_start(&self, id: u64) -> bool {
        let r = &self.state.reservations[&id];
        let leg = &r.plan.route.legs[r.leg];
        if self.network.blocked_for_trip(r.plan.naval_origin(), &r.plan.route.to).contains(&leg.segment_id) { return false; }
        let Some(mut capacity) = self.service_capacity(&leg.segment_id, &leg.from) else { return false };
        let segment = self.network.segment(&leg.segment_id).expect("known service");
        if leg.profile != segment.profile || leg.prototype_only != segment.prototype_only {
            if !self.network.catalogue.has_historical_profile(&segment.id, leg.profile, leg.prototype_only) {
                return false;
            }
            // Reallocation changes new quotes, not the service mix already booked.
            // Physical closure or a further explicit capacity cut still applies.
            let booked = self.service_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            capacity.service_limit = booked.service_limit;
            capacity.cargo_limit = booked.cargo_limit;
            capacity.seat_limit = booked.seat_limit;
            let access = self.network.availability(&segment.id).expect("known service access");
            if access.open {
                let line = if access.capacity_units == segment.profile.capacity_units {
                    booked.line_limit
                } else {
                    booked.line_limit.min(capacity_quanta(access.capacity_units).expect("validated transport access"))
                };
                capacity.line_limit = self.state.restrictions.get(self.network.service_id(&segment.id).expect("known service"))
                    .map_or(line, |recorded| line.min(capacity_quanta(recorded.capacity_units).expect("validated saved access")));
            }
        }
        capacity.admits(r.plan.load, r.traffic, r.plan.freight_terms, r.plan.service_limits)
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
        let leg = &r.plan.route.legs[r.leg];
        let class = self.booking_class(&leg.segment_id, &leg.from, r.traffic);
        let service = self.network.service_id(&leg.segment_id).expect("known return service");
        let shared = r.plan.freight_terms.shared_load(r.plan.load, r.traffic.seats())
            .expect("validated returning load");
        self.calendars.entry(service.to_owned()).or_default()
            .adjust(Window { starts: window.ends, ends: returns }, class, i64::from(shared));
    }

    fn validate_returning_capacity(&self, returning: &[u64]) -> io::Result<()> {
        let services: BTreeSet<_> = returning.iter().map(|id| {
            let r = &self.state.reservations[id];
            self.network.service_id(&r.plan.route.legs[r.leg].segment_id).expect("known return service")
        }).collect();
        for service in services {
            let aboard: Vec<_> = self.service_bookings(service).filter_map(|(id, index)| {
                let r = &self.state.reservations[&id];
                (r.leg == index && r.status.aboard()).then_some(r)
            }).collect();
            let nominal = aboard.iter().fold(self.network.segment(service).expect("validated service").profile.capacity_units,
                |capacity, r| capacity.max(r.plan.route.legs[r.leg].profile.capacity_units));
            for r in &aboard {
                let leg = &r.plan.route.legs[r.leg];
                // In-flight loads retain their booked limits through access cuts.
                // A seat/legacy tonne keeps its 1,000 shared quanta on return;
                // new tonnes still use one. Actual seat counts stay unscaled.
                let mut limits = self.service_limits(&leg.segment_id, &leg.from, nominal);
                for other in &aboard {
                    let load = other.plan.load;
                    let shared = other.plan.freight_terms.shared_load(load, other.traffic.seats())
                        .ok_or_else(|| invalid("returning load exceeds capacity representation"))?;
                    limits.line_used = limits.line_used.checked_add(shared)
                        .ok_or_else(|| invalid("returning line load overflow"))?;
                    let booked = &other.plan.route.legs[other.leg];
                    if self.booking_class(&booked.segment_id, &booked.from, Traffic::Trade)
                        == self.booking_class(&leg.segment_id, &leg.from, Traffic::Trade) {
                        limits.service_used = limits.service_used.checked_add(shared)
                            .ok_or_else(|| invalid("returning service load overflow"))?;
                        if other.traffic.seats() {
                            limits.seats_used = limits.seats_used.checked_add(load)
                                .ok_or_else(|| invalid("returning seat load overflow"))?;
                        } else {
                            limits.cargo_used = limits.cargo_used.checked_add(shared)
                                .ok_or_else(|| invalid("returning cargo load overflow"))?;
                        }
                    }
                }
                let (class_used, class_limit) = if r.traffic.seats() {
                    (limits.seats_used, limits.seat_limit)
                } else { (limits.cargo_used, limits.cargo_limit) };
                if limits.line_used > limits.line_limit || r.plan.service_limits &&
                    (limits.service_used > limits.service_limit || class_used > class_limit) {
                    return Err(invalid("存档返航载荷超出实际航段容量。"));
                }
            }
        }
        Ok(())
    }

    fn release_edge(&mut self, edge: &str, id: u64, index: usize) {
        let Some(entries) = self.occupied.get_mut(edge) else { return };
        let Some(i) = entries.iter().position(|row| *row == (id, index)) else { return };
        entries.remove(i);
        if entries.is_empty() { self.occupied.remove(edge); }
        let r = &self.state.reservations[&id];
        let class = self.booking_class(edge, &r.plan.route.legs[index].from, r.traffic);
        let service = self.network.service_id(edge).expect("known service");
        let calendar = self.calendars.get_mut(service).expect("booked shared calendar");
        calendar.adjust(r.occupied_window(index), class,
            -i64::from(r.plan.freight_terms.shared_load(r.plan.load, r.traffic.seats()).expect("validated booked load")));
        // The last booking on this partial segment may not be the last booking
        // on its parent service. Remove only an actually empty shared calendar.
        if calendar.changes.is_empty() { self.calendars.remove(service); }
    }

    fn booking_class(&self, edge: &str, from: &str, traffic: Traffic) -> usize {
        // All partial segments are admitted in the parent's forward direction.
        // This keeps Paris->stop and stop->Lille in the same directional service.
        2 * usize::from(self.network.segment(edge).unwrap().from != from) + usize::from(traffic.seats())
    }

    #[allow(clippy::too_many_arguments)]
    fn first_slot(&self, edge: &str, from: &str, traffic: Traffic, terms: FreightTerms, load: u32, limits: ServiceCapacity,
        service_limits: bool, starts: i64, duration: i64, latest: i64) -> Option<i64> {
        if !limits.admits(load, traffic, terms, service_limits) { return None; }
        let Some(calendar) = self.calendars.get(self.network.service_id(edge)?) else { return Some(starts) };
        let class = self.booking_class(edge, from, traffic);
        let total = i64::from(terms.shared_load(load, traffic.seats())?);
        calendar.earliest(starts, duration, latest, |used| {
            total + used.iter().sum::<i64>() <= i64::from(limits.line_limit)
                && (!service_limits || (total + used[class] + used[class ^ 1] <= i64::from(limits.service_limit)
                    && total + used[class] <= limits.class_quanta(traffic) as i64))
        })
    }
    fn fits_reserved(&self, leg: &RouteLeg, window: Window, load: u32, traffic: Traffic, terms: FreightTerms, service_limits: bool) -> bool {
        // validate_plan_profiles has already required an exact released profile.
        // Restore the complete booked line/cargo/seat limits, not just its line limit.
        let limits = self.service_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
        self.fits(&leg.segment_id, window, load, limits, traffic, terms, &leg.from, service_limits)
    }

    fn fits_current(&self, leg: &RouteLeg, window: Window, load: u32, traffic: Traffic, terms: FreightTerms) -> bool {
        self.network.availability(&leg.segment_id).is_some_and(|access| {
            let mut limits = self.service_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            limits.line_limit = capacity_quanta(access.capacity_units).expect("validated transport access");
            access.open && self.fits(&leg.segment_id, window, load, limits, traffic, terms, &leg.from, true)
        })
    }

    fn fits(&self, segment: &str, window: Window, load: u32, limits: ServiceCapacity, traffic: Traffic, terms: FreightTerms, from: &str, service_limits: bool) -> bool {
        self.first_slot(segment, from, traffic, terms, load, limits, service_limits, window.starts, window.ends - window.starts, window.starts).is_some()
    }

    fn validate_plan(&self, plan: &Plan) -> io::Result<()> {
        self.validate_plan_profiles(plan, false)
    }

    fn validate_plan_profiles(&self, plan: &Plan, restoring: bool) -> io::Result<()> {
        let route = &plan.route;
        if plan.load == 0 || plan.departure < 0 || route.from == route.to || route.legs.is_empty()
            || plan.naval_origin.as_ref().is_some_and(|p|self.network.routing_node(p).is_none())
            || route.legs.len() != plan.windows.len()
            || !plan.freight_terms.is_legacy() && !plan.service_limits
        {
            return Err(invalid("运输路线数据无效。"));
        }
        let mut from = route.from.as_str();
        let mut at = plan.departure;
        let mut totals = (0_u64, 0_u64, 0_u64, u32::MAX);
        for (leg, window) in route.legs.iter().zip(&plan.windows) {
            let segment = self.network.segment(&leg.segment_id).ok_or_else(|| invalid("运输路线的线路不存在。"))?;
            let direction = segment.from == leg.from && segment.to == leg.to
                || segment.bidirectional && segment.to == leg.from && segment.from == leg.to;
            let current = leg.profile == segment.profile && leg.prototype_only == segment.prototype_only;
            let former = restoring && self.network.catalogue
                .has_historical_profile(&segment.id, leg.profile, leg.prototype_only);
            if !direction || leg.from != from || leg.mode != segment.mode || !(current || former) || window.starts < at
                || window.ends.checked_sub(window.starts) != Some(i64::from(leg.profile.travel_minutes))
                || plan.freight_terms.profile_load_limit(leg.profile.capacity_units).is_none_or(|limit| plan.load > limit)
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
            let plan = Plan { route, naval_origin: None, load, departure,
                windows: vec![Window { starts: departure, ends: departure + i64::from(profile.travel_minutes) }],
                congestion_tariff: true, service_limits: true, freight_terms: FreightTerms::Legacy };
            state.reservations.insert(state.next_id, Reservation { plan, freight: !traffic.seats(), traffic, leg: 0,
                status: if departure == 0 { Status::Moving } else { Status::Scheduled }, stop_at_next: false, intercepted_at: None });
            state.next_id += 1;
        }
        state
    }

    #[test]
    fn earned_trade_legs_follow_physical_completion_and_restore_dirty_progress() {
        let bootstrap = WorldBootstrap::load().unwrap();
        for legacy in [false, true] {
            let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
            let mut plan = ops.quote_service("place:le_havre", "place:london",
                ModeSet::ALL, 1, 0, Traffic::Trade).unwrap();
            assert!(plan.route.legs.len() > 1);
            if legacy { plan.freight_terms = FreightTerms::Legacy; }
            let full_fare = plan.fare_centimes();
            let first_fare = plan.leg_fare(0);
            let first_arrival = plan.windows[0].ends;
            let first_departure = plan.route.legs[0].from.clone();
            let station = plan.route.legs[0].to.clone();
            let id = ops.reserve_trade(plan).unwrap();
            ops.advance(first_arrival - 1);
            assert_eq!(ops.completed_trade_legs(id).count(), 0,
                "a moving leg has not earned any of its fare");
            assert_eq!(ops.trade_income_reservations().count(), 0);
            ops.stop(id).unwrap();
            ops.advance(first_arrival);
            assert_eq!(ops.held(id), Some(station.as_str()));
            let earned: Vec<_> = ops.completed_trade_legs(id)
                .map(|leg| (leg.index, leg.from.to_owned(), leg.completed_minute, leg.fare_centimes)).collect();
            assert_eq!(earned, vec![(0, first_departure, first_arrival, first_fare)]);
            assert_eq!(first_fare + ops.unused_fare(id).unwrap(), full_fare,
                "earned service and the native unused-fare refund are exact complements");
            assert!(ops.trade_income_reservations().any(|pending| pending == id));
            ops.clear_trade_income(id);
            assert_eq!(ops.trade_income_reservations().count(), 0);

            let saved = serde_json::to_value(ops.state()).unwrap();
            let mut restored = Operations::restore(bootstrap.sources(), first_arrival,
                serde_json::from_value(saved.clone()).unwrap()).unwrap();
            assert_eq!(serde_json::to_value(restored.state()).unwrap(), saved,
                "derived dirty work must not alter native state");
            assert!(restored.trade_income_reservations().any(|pending| pending == id));
            let next = restored.quote_held_trade(id, &station, "place:london",
                ModeSet::ALL, 1, first_arrival).unwrap();
            let next_arrival = next.arrival_minute();
            let next_fare = next.fare_centimes();
            let next_id = restored.reserve_trade(next).unwrap();
            restored.finish(id);
            assert!(!restored.trade_income_reservations().any(|pending| pending == id));
            restored.advance(next_arrival);
            assert_eq!(restored.completed_trade_legs(next_id)
                .map(|leg| leg.fare_centimes).sum::<i64>(), next_fare);
            assert_eq!(restored.completed_trade_legs(id).count(), 0);
        }
    }

    #[test]
    fn former_profiles_restore_all_service_limits_and_keep_committed_departures() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let reference = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let modes = ModeSet::only(TransportMode::Domestic);
        for departure in [0, 100] {
            let mut state = former_service_bookings(&reference, departure,
                &[(45, Traffic::Trade, false), (6, Traffic::Passenger, false)]);
            state.restrictions.insert(FORMER_ACCESS.into(), SegmentAvailability { open: true, capacity_units: 67, cause: None });
            let old_route = state.reservations[&1].plan.route.clone();
            let ends = state.reservations[&1].plan.arrival_minute();
            let saved = serde_json::to_vec(&state).unwrap();
            let mut ops = Operations::restore(bootstrap.sources(), 1, serde_json::from_slice(&saved).unwrap()).unwrap();
            assert!(ops.plan(1).unwrap().service_limits);
            assert_eq!(ops.plan(1).unwrap().route(), &old_route);
            assert_eq!(ops.plan(1).unwrap().first_departure_minute(), departure);
            assert_eq!(ops.plan(1).unwrap().arrival_minute(), ends);
            // A fresh booking cannot use the former, larger freight allowance.
            assert!(ops.quote_service(FORMER_FROM, FORMER_TO, modes, 45*FREIGHT_TONNES_PER_CAPACITY_POINT_V1, 1, Traffic::Trade).is_err());
            let next = ops.quote_service(FORMER_FROM, FORMER_TO, modes, 1, 1, Traffic::Trade).unwrap();
            assert_eq!(next.first_departure_minute(), ends);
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
    fn legacy_paid_freight_new_tonnes_and_passengers_share_exact_capacity_and_roundtrip() {
        use crate::formal_ledger::{Ledger, TRANSPORT_ACCOUNT};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let (from,to,edge) = ("place:paris","place:rouen","rail_paris_rouen");
        let limits = ops.service_capacity(edge,from).unwrap();
        let raw = ops.network.segment(edge).unwrap().profile;
        assert_eq!(limits.line_limit, raw.capacity_units*FREIGHT_TONNES_PER_CAPACITY_POINT_V1);
        assert_eq!(limits.seat_limit, raw.capacity_units.div_ceil(2));
        let mut ledger = Ledger::initialize_people(std::iter::empty::<(&str,i64)>()).unwrap();
        ledger.open_firm("firm:cargo_payer","account:cargo_payer",100_000_000).unwrap();
        ledger.ensure_transport_account().unwrap();
        let payer = ledger.default_account("firm:cargo_payer").unwrap().account_id.to_owned();
        let money = ledger.cash_conservation();

        let mut old = ops.quote_service(from,to,rail,1,0,Traffic::Trade).unwrap();
        old.freight_terms = FreightTerms::Legacy; // exact pre-v1 native contract
        let old_fare = old.fare_centimes();
        assert_eq!(old_fare,i64::from(raw.cost_units));
        let arrival = old.arrival_minute();
        let old_id = ops.reserve_trade(old).unwrap();
        ledger.transfer("paid_old",&payer,TRANSPORT_ACCOUNT,old_fare,0,"freight","old").unwrap();

        let tonnes = limits.cargo_limit-FREIGHT_TONNES_PER_CAPACITY_POINT_V1;
        let current = ops.quote_service(from,to,rail,tonnes,0,Traffic::Trade).unwrap();
        assert_eq!(current.load_units(),tonnes);
        assert_eq!(current.first_departure_minute(),0);
        let current_fare = current.fare_centimes();
        assert_eq!(current_fare,i64::from(FreightTerms::CURRENT.fare_per_load(raw.cost_units))*i64::from(tonnes));
        let new_id = ops.reserve_trade(current).unwrap();
        ledger.transfer("paid_current",&payer,TRANSPORT_ACCOUNT,current_fare,0,"freight","current").unwrap();
        let seats = (limits.service_limit-limits.cargo_limit)/FREIGHT_TONNES_PER_CAPACITY_POINT_V1;
        assert!(seats>0);
        let rider = ops.quote(from,to,rail,seats,0).unwrap();
        let rider_fare = rider.fare_centimes();
        assert_eq!(rider_fare,i64::from(raw.cost_units)*i64::from(seats));
        let rider_id = ops.reserve_migration(rider).unwrap();
        ledger.transfer("paid_riders",&payer,TRANSPORT_ACCOUNT,rider_fare,0,"transport_fare","riders").unwrap();
        assert_eq!(ledger.cash_conservation(),money);

        let occupied = ops.service_capacity(edge,from).unwrap();
        assert_eq!((occupied.line_used,occupied.service_used,occupied.cargo_used,occupied.seats_used),
            (limits.service_limit,limits.service_limit,limits.cargo_limit,seats));
        assert_eq!(ops.quote_service(from,to,rail,1,0,Traffic::Trade).unwrap().first_departure_minute(),arrival);
        assert_eq!(ops.quote(from,to,rail,1,0).unwrap().first_departure_minute(),arrival);
        let saved = serde_json::to_value(ops.state()).unwrap();
        assert!(saved["reservations"][old_id.to_string()]["plan"].get("freight_terms").is_none());
        assert_eq!(saved["reservations"][new_id.to_string()]["plan"]["freight_terms"],"scenario1900_v1");
        let mut restored = Operations::restore(bootstrap.sources(),0,serde_json::from_value(saved.clone()).unwrap()).unwrap();
        let paid = Ledger::restore(&ledger.snapshot(),true).unwrap();
        assert_eq!(paid.cash_conservation(),money);
        assert_eq!(serde_json::to_value(restored.state()).unwrap(),saved);
        assert_eq!(restored.plan(old_id).unwrap().fare_centimes(),old_fare);
        assert_eq!(restored.plan(new_id).unwrap().fare_centimes(),current_fare);
        assert_eq!(restored.plan(rider_id).unwrap().fare_centimes(),rider_fare);
        restored.advance(arrival);
        assert!(restored.completed(old_id).is_some() && restored.completed(new_id).is_some() && restored.completed(rider_id).is_some());
        assert_eq!(restored.occupied_units(edge),0);
    }

    #[test]
    fn a_capacity_change_invalidates_a_blocked_tonne_route_without_changing_generic_units() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(),0,OperationsState::default()).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let (from,to,edge) = ("place:paris","place:rouen","rail_paris_rouen");
        // Keep the published Paris-Rouen edge, excluding alternative departures
        // so this is specifically a capacity-cache transition.
        let alternatives: Vec<_> = ops.network.segments().filter(|s| s.id != edge
            && s.mode == TransportMode::Rail && (s.from == from || s.bidirectional && s.to == from))
            .map(|s| s.id.clone()).collect();
        for other in alternatives { ops.set_closed(&other,true).unwrap(); }
        let request = TransportRequest { from: from.into(), to: to.into(),
            allowed_modes: rail, capacity_units: 1_500 };
        ops.set_access(edge,true,1).unwrap();
        assert!(ops.quote_service(from,to,rail,1_500,0,Traffic::Trade).is_err());
        assert!(ops.network.route(&request).is_err());
        ops.set_access(edge,true,2).unwrap();
        let freight = ops.quote_service(from,to,rail,1_500,0,Traffic::Trade).unwrap();
        assert_eq!(freight.first_departure_minute(),0);
        assert_eq!(freight.load_units(),1_500);
        assert!(ops.network.route(&request).is_err(),
            "generic and military-connectivity requests still use source points");
    }

    #[test]
    fn legacy_cancellation_releases_its_original_share_and_refunds_only_its_paid_fare() {
        use crate::formal_ledger::{Ledger, TRANSPORT_ACCOUNT};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(),0,OperationsState::default()).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let (from,to,edge) = ("place:paris","place:rouen","rail_paris_rouen");
        let cap = ops.service_capacity(edge,from).unwrap().cargo_limit;
        let mut old = ops.quote_service(from,to,rail,1,60,Traffic::Trade).unwrap();
        old.freight_terms = FreightTerms::Legacy;
        let fare = old.fare_centimes();
        let old_id = ops.reserve_trade(old).unwrap();
        let current = ops.quote_service(from,to,rail,cap-FREIGHT_TONNES_PER_CAPACITY_POINT_V1,60,Traffic::Trade).unwrap();
        ops.reserve_trade(current).unwrap();
        let mut ledger = Ledger::initialize_people(std::iter::empty::<(&str,i64)>()).unwrap();
        ledger.open_firm("firm:refund_payer","account:refund_payer",1_000_000).unwrap();
        ledger.ensure_transport_account().unwrap();
        let payer = ledger.default_account("firm:refund_payer").unwrap().account_id.to_owned();
        let money = ledger.cash_conservation();
        ledger.transfer("legacy_fare",&payer,TRANSPORT_ACCOUNT,fare,0,"freight","legacy").unwrap();
        ops.stop(old_id).unwrap();
        assert_eq!(ops.unused_fare(old_id),Some(fare));
        ledger.transfer("legacy_refund",TRANSPORT_ACCOUNT,&payer,fare,0,"cargo_refund","legacy").unwrap();
        assert_eq!(ledger.cash_conservation(),money);
        assert_eq!(ledger.default_account("service:formal_transport").unwrap().cash,0);
        let reclaimed = ops.quote_service(from,to,rail,FREIGHT_TONNES_PER_CAPACITY_POINT_V1,60,Traffic::Trade).unwrap();
        assert_eq!(reclaimed.first_departure_minute(),60);
        ops.reserve_trade(reclaimed).unwrap();
        let saved = serde_json::to_value(ops.state()).unwrap();
        let mut ops = Operations::restore(bootstrap.sources(),0,serde_json::from_value(saved).unwrap()).unwrap();
        ops.advance(60);
        assert_eq!(ops.service_capacity(edge,from).unwrap().cargo_used,cap);
        assert_eq!(ops.held(old_id),Some(from));
        let committed = serde_json::to_value(ops.state()).unwrap();
        assert!(ops.set_access(edge,true,u32::MAX).is_err());
        assert_eq!(serde_json::to_value(ops.state()).unwrap(),committed);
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
        let route = &mut tampered.reservations.get_mut(&1).unwrap().plan.route;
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
        let free = (cap.service_limit - cap.cargo_limit) / FREIGHT_TONNES_PER_CAPACITY_POINT_V1;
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
        old.remove("freight_terms");
        let legacy_load = cap.line_limit / FREIGHT_TONNES_PER_CAPACITY_POINT_V1;
        old.insert("load".into(), legacy_load.into());
        let mut ops = Operations::restore(bootstrap.sources(), 0, serde_json::from_value(saved).unwrap()).unwrap();
        assert_eq!(ops.occupied_units(edge), legacy_load);
        assert_eq!(ops.quote(to, from, rail, 1, 0).unwrap().first_departure_minute(), clears);
        ops.advance(clears);
        assert_eq!(ops.occupied_units(edge), 0);
    }

    #[test]
    fn reduced_service_prioritizes_pending_freight_and_keeps_boarded_load() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 0, OperationsState::default()).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let edge = "rail_paris_rouen";
        let from = "place:paris";
        let to = "place:rouen";
        let aboard = ops.quote_service(from, to, rail, 3*FREIGHT_TONNES_PER_CAPACITY_POINT_V1, 0, Traffic::Trade).unwrap();
        let arrival = aboard.arrival_minute();
        let moving = ops.reserve_trade(aboard).unwrap();
        let civilian = ops.quote(from, to, rail, 2, 1).unwrap();
        let civilian = ops.reserve_migration(civilian).unwrap();
        let priority = ops.quote_service(from, to, rail, 2*FREIGHT_TONNES_PER_CAPACITY_POINT_V1, 1, Traffic::PriorityFreight).unwrap();
        let priority = ops.reserve_priority_freight(priority).unwrap();
        ops.set_access(edge, true, 5).unwrap();
        ops.advance(1);
        assert_eq!(ops.occupied_units(edge), 5*FREIGHT_TONNES_PER_CAPACITY_POINT_V1);
        assert!(ops.moving(moving) && ops.moving(priority));
        assert_eq!(ops.held(civilian), Some(from));
        assert_eq!(ops.next_event(), Some(arrival));
        ops.advance(arrival);
        assert_eq!(ops.occupied_units(edge), 2*FREIGHT_TONNES_PER_CAPACITY_POINT_V1);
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
        let earned = ops.completed_trade_legs(lot).map(|leg| leg.fare_centimes).sum::<i64>();
        assert_eq!(earned + ops.unused_fare(lot).unwrap(), ops.plan(lot).unwrap().fare_centimes());
        assert!(ops.completed_trade_legs(lot).all(|leg| leg.index < sea),
            "the blockaded sailing must remain refundable, not earned");
    }

    fn ten_day_sailing(ops: &Operations, departure: i64, load: u32, traffic: Traffic, origin: Option<&str>) -> Plan {
        let sea = ops.network.segment("sea:031").unwrap();
        assert_eq!(sea.profile.travel_minutes, 10 * 1440);
        ops.schedule(ops.direct_route(&sea.id, &sea.from, &sea.to).unwrap(), load, departure,
            traffic, i64::MAX, origin).unwrap()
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
        // The late-return calendar must keep the legacy seat shares as well as
        // the new freight tonne occupied until day 14, including after reload.
        let full_cargo = ops.service_capacity("sea:031", ops.plan(freight).unwrap().route().from.as_str()).unwrap().cargo_limit;
        for state in [&ops, &restored] {
            let next = ten_day_sailing(state, 7 * 1440, full_cargo, Traffic::Trade, Some("place:paris"));
            assert_eq!(next.first_departure_minute(), 14 * 1440);
        }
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

#[cfg(test)]
#[path = "operations_queue_tests.rs"]
mod queue_tests;

#[cfg(test)]
#[path = "operations_rail_stops_tests.rs"]
mod rail_stops_tests;

