//! Read-only trade projection and recurring orders over the formal freight book.
use super::*;
use crate::org_core::StandingRouteOwner;
use crate::formal_bootstrap::bilateral_rules::CorridorTradeRules;
use crate::transport::{TransportMode, TransportSegment};

/// DebugGlobal is for trusted diagnostics, not a player-provided authorization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewerScope<'a> {
    Player { actor_id: &'a str },
    DebugGlobal,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LogisticsQuery<'a> {
    /// None requests aggregate capacity slots, never sums unlike commodity units.
    pub good: Option<&'a str>,
}

/// Global diagnostics only. Node sets are live, arrivals cover the last
/// complete day, filings are open cases and acquisitions are completed sales.
pub struct FreightIndustryMonitor {
    pub arrived_slots: Option<u64>,
    pub congested_nodes: Vec<String>,
    pub blocked_nodes: Vec<String>,
    pub bankruptcies: usize,
    pub acquisitions: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogisticsMapSnapshot {
    /// Deterministic token over the visible projection only.
    pub revision: u64,
    /// Trusted cache invalidation for an operation change, without editing coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network_geometry_revision: Option<u64>,
    /// Next delivered report or close. Scheduling is independent of visible data.
    pub refresh_minute: i64,
    pub nodes: Vec<LogisticsNode>,
    pub edges: Vec<LogisticsEdge>,
    pub flows: Vec<LogisticsFlow>,
    /// Market centre -> last delivered, traded unit price. A catchment
    /// may include several districts and no named transport station.
    pub market_prices: BTreeMap<String, i64>,
    pub cargo: Vec<LogisticsCargo>,
    pub naval_blocks: BTreeMap<String, Vec<String>>,
    pub blocked: BTreeSet<String>,
}

/// Authorised moving legs only. The renderer interpolates the recorded
/// window and never expands a visible corridor into other parties' lots.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogisticsCargo {
    pub reservation: u64,
    pub lot: String,
    pub good: String,
    pub origin: String,
    pub destination: String,
    pub quantity: f64,
    pub edge: String,
    pub reversed: bool,
    pub starts: i64,
    pub ends: i64,
    pub arrival: i64,
    pub returning: bool,
    pub rerouted: bool,
    pub load: u32,
    pub detours: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum NodeStatus { Normal, Shortage, Congested, NoData }

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogisticsNode {
    pub id: String,
    pub coordinates: Option<[f64; 2]>,
    pub throughput_slots: u64,
    pub status: NodeStatus,
    pub quote_price_centimes: Option<i64>,
    pub quote_delay_minutes: Option<i64>,
    pub interrupted_lots: Vec<u64>,
    /// Debug single-commodity totals, never actionable FreightBook identifiers.
    #[serde(skip_serializing_if = "no_held_trade")]
    pub held_trade_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<CommodityBalance>,
}

fn no_held_trade(count: &usize) -> bool { *count == 0 }

impl LogisticsNode {
    pub fn has_interruption(&self) -> bool {
        !self.interrupted_lots.is_empty() || self.held_trade_count > 0
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CommodityBalance {
    pub observed_minute: i64,
    /// Observed production minus daily demand, not uncommitted warehouse stock.
    pub net_units_per_day: f64,
    pub unmet_units_per_day: f64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LogisticsEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub mode: TransportMode,
    pub open: bool,
    pub capacity_slots: u32,
    pub restricted: bool,
    pub load_bp: Option<u16>,
    /// Available for a local observer or trusted diagnostics, never remote third-party traffic.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capacity: Option<LogisticsServiceCapacity>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum LogisticsPressure {
    Open,
    Congested,
    Saturated,
    Blocked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct LogisticsServiceCapacity {
    /// Unused cargo slots at the current instant in either permitted direction, not their sum.
    pub available_cargo_slots: u32,
    pub pressure: LogisticsPressure,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LogisticsFlow {
    pub edge_id: String,
    pub from: String,
    pub to: String,
    pub moving_slots: u64,
    pub booked_slots: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LogisticsEdgeDetail {
    pub edge: LogisticsEdge,
    pub flows: Vec<LogisticsFlow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bilateral: Vec<CorridorTradeRules>,
    pub base_fare_centimes: i64,
    pub bilateral_tariff_bp: Option<i64>,
    pub reverse_tariff_bp: Option<i64>,
    pub interruptions: Vec<LogisticsRestriction>,
}

/// Conditions visible on a corridor, excluding affected third parties or their cargo.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum LogisticsRestriction {
    BrokenBridge, Blockade, Closed, NoCapacity, ReducedCapacity,
    Embargo, ForwardEmbargo, ReverseEmbargo, NavalRestriction,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum DenyReason {
    Unauthorized,
    InvalidRoute,
    NoCash,
    NoStock,
    Blocked,
    LowMargin,
    NoPublishedQuote,
    NoFundedDemand,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShipmentRequest {
    pub organization: String,
    pub destination: String,
    pub good: String,
    pub quantity_milli: i64,
    /// Minimum absolute expected return after tariff, fare, premium and expected loss.
    pub minimum_margin_centimes: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ShipmentPreview {
    pub request: ShipmentRequest,
    /// Ordered, directed segments of the quoted service. No transport profile is exposed.
    pub legs: Vec<(String, String, String)>,
    #[serde(skip)]
    pub(super) next_lot: u64,
    pub origin: String,
    pub destination: String,
    pub quantity_milli: i64,
    pub purchase_centimes: i64,
    pub fare_centimes: i64,
    pub premium_centimes: i64,
    /// Goods, freight and marine cover debited at signing.
    pub payment_centimes: i64,
    /// Payment plus the import duty hold, excluding projected losses.
    pub required_centimes: i64,
    pub duty_centimes: i64,
    pub telegraph_value_centimes: i64,
    pub gross_margin_centimes: i64,
    pub expected_loss_centimes: i64,
    /// Expected net return used for the existing minimum-margin check.
    pub expected_margin_centimes: i64,
    pub departure_minute: i64,
    pub arrival_minute: i64,
    pub quote_minute: i64,
}

pub struct FreightCharges {
    pub premium_centimes: i64,
    pub held_duty_centimes: i64,
    pub paid_duty_centimes: i64,
    /// Already deducted from FreightLot::freight_centimes.
    pub refunded_centimes: i128,
}

impl InitialWorld {
    pub fn freight_charges(&self, id: u64) -> io::Result<FreightCharges> {
        let lot = self.owned_lot(id)?;
        let payer = self.ledger.default_account(lot.owner()).ok_or_else(|| invalid("货主账户不存在。"))?;
        Ok(FreightCharges {
            premium_centimes: lot.marine_premium(&self.ledger),
            held_duty_centimes: self.ledger.held_import_duty(&format!("freight-lot:{id}"), payer.account_id)?,
            paid_duty_centimes: lot.merchant_tax(&self.ledger)?,
            refunded_centimes: lot.dispatches.iter().map(|leg| i128::from(leg.refund_centimes)).sum(),
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum StandingRouteStatus {
    Ready,
    Dispatched,
    PausedNoCash,
    NoStock,
    Blocked,
    LowMargin,
}

impl From<DenyReason> for StandingRouteStatus {
    fn from(reason: DenyReason) -> Self {
        match reason {
            DenyReason::NoCash | DenyReason::NoFundedDemand => Self::PausedNoCash,
            DenyReason::NoStock => Self::NoStock,
            DenyReason::NoPublishedQuote | DenyReason::LowMargin => Self::LowMargin,
            _ => Self::Blocked,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "StandingRouteWire")]
pub struct StandingRoute {
    pub id: u64,
    pub owner: StandingRouteOwner,
    #[serde(rename = "actor_id")]
    pub created_by: String,
    pub request: ShipmentRequest,
    pub status: StandingRouteStatus,
    pub reason: Option<DenyReason>,
    pub last_attempt_day: i64,
    pub latest_lot: Option<u64>,
    /// A manual stop preserves the result of the most recent settlement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manually_paused: bool,
    /// None for an explicit instruction; otherwise missed weekly buying opportunities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) merchant_misses: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StandingRouteWire {
    id: u64,
    #[serde(default)]
    owner: Option<StandingRouteOwner>,
    actor_id: String,
    request: ShipmentRequest,
    status: StandingRouteStatus,
    reason: Option<DenyReason>,
    last_attempt_day: i64,
    latest_lot: Option<u64>,
    #[serde(default)]
    manually_paused: bool,
    #[serde(default)]
    merchant_misses: Option<u8>,
}

impl TryFrom<StandingRouteWire> for StandingRoute {
    type Error = io::Error;

    fn try_from(row: StandingRouteWire) -> io::Result<Self> {
        let owner = if let Some(owner) = row.owner { owner }
            else { StandingRouteOwner::from_legacy_string(&row.request.organization)? };
        if owner.as_str() != row.request.organization {
            return Err(invalid("长期货运路线与注册组织不符。"));
        }
        Ok(Self { id: row.id, owner, created_by: row.actor_id, request: row.request,
            status: row.status, reason: row.reason, last_attempt_day: row.last_attempt_day,
            latest_lot: row.latest_lot, manually_paused: row.manually_paused, merchant_misses: row.merchant_misses })
    }
}

impl InitialWorld {
    fn logistics_viewer(&self, scope: ViewerScope<'_>) -> Result<Option<String>, DenyReason> {
        match scope {
            ViewerScope::Player { actor_id } if actor_id == self.player && self.player_alive() =>
                Ok(self.player_quote_center()),
            ViewerScope::Player { .. } => Err(DenyReason::Unauthorized),
            ViewerScope::DebugGlobal => Ok(None),
        }
    }

    fn logistics_center(&self, place: &str) -> Option<String> {
        let unit = self.market_unit_at(place)?;
        Some(self.stock_center(unit, place))
    }

    fn logistics_bulk_filter(&self, scope: ViewerScope<'_>, query: LogisticsQuery<'_>) -> Option<BTreeSet<u64>> {
        let good = query.good.filter(|_| scope == ViewerScope::DebugGlobal)?;
        Some(self.macro_economy.shipments().iter()
            .filter(|s| s.commodity == good).filter_map(|s| s.carriage.as_ref().map(|c| c.reservation)).collect())
    }

    fn logistics_edge_activity(&self, scope: ViewerScope<'_>, query: LogisticsQuery<'_>,
        segment: &TransportSegment, bulk: Option<&BTreeSet<u64>>) -> Vec<LogisticsFlow> {
        let debug = scope == ViewerScope::DebugGlobal;
        let mut directions = BTreeMap::<(&str, &str), (u64, u64)>::new();
        for row in self.transport.reserved_legs(&segment.id) {
            let visible = if debug {
                match row.traffic {
                    Traffic::PlayerFreight => self.freight.moving.get(&row.id)
                        .and_then(|id| self.freight.lots.get(id))
                        .is_some_and(|lot| query.good.is_none_or(|g| lot.good == g)),
                    Traffic::Trade => bulk.is_none_or(|ids| ids.contains(&row.id)),
                    _ => false,
                }
            } else {
                self.freight_for_reservation(row.id).is_some_and(|lot| query.good.is_none_or(|g| lot.good == g))
            };
            if visible {
                let reverse = row.moving && self.transport.return_arrival_minute(row.id).is_some();
                let (moving, booked) = directions.entry(if reverse { (&row.leg.to, &row.leg.from) }
                    else { (&row.leg.from, &row.leg.to) }).or_default();
                if row.moving { *moving += u64::from(row.load_units); }
                else { *booked += u64::from(row.load_units); }
            }
        }
        directions.into_iter().map(|((from, to), (moving_slots, booked_slots))| LogisticsFlow {
            edge_id: segment.id.clone(), from: from.into(), to: to.into(), moving_slots, booked_slots,
        }).collect()
    }

    fn logistics_service_capacity(
        &self, segment: &TransportSegment, forward: bool, reverse: bool,
    ) -> LogisticsServiceCapacity {
        let status = |available_cargo_slots, pressure| LogisticsServiceCapacity { available_cargo_slots, pressure };
        if !forward && !reverse {
            return status(0, LogisticsPressure::Blocked);
        }
        // TransportOperations books both directions against the same line/port-transfer
        // pool. It also enforces the directional service and cargo limits.
        let room = |from: &str, allowed: bool| {
            if !allowed { return 0; }
            self.transport.service_capacity(&segment.id, from).map_or(0, |c| {
                c.line_limit.saturating_sub(c.line_used)
                    .min(c.service_limit.saturating_sub(c.service_used))
                    .min(c.cargo_limit.saturating_sub(c.cargo_used))
            })
        };
        let from_room = room(segment.from.as_str(), forward);
        let to_room = room(segment.to.as_str(), reverse);
        let cargo_room = from_room.max(to_room);
        if cargo_room == 0 {
            return status(0, LogisticsPressure::Saturated);
        }
        let now = self.clock.snapshot().total_minutes;
        let waits_for_service = self.transport.reserved_legs(&segment.id).any(|row| {
            let available = if row.leg.from == segment.from && forward { from_room }
                else if row.leg.from == segment.to && reverse { to_room }
                else { return false; };
            !matches!(row.traffic, Traffic::Passenger | Traffic::Migration)
                && !row.moving && row.starts > now && row.load_units > available
                && self.transport.plan(row.id).is_some_and(|plan| {
                    // Count only a loaded first leg already ready to depart, not a
                    // future transfer whose cargo has yet to reach this terminal.
                    plan.departure_minute() <= now && plan.first_departure_minute() == row.starts
                        && plan.route().legs.first().is_some_and(|first|
                            first.segment_id == segment.id && first.from == row.leg.from)
                })
        });
        status(cargo_room, if waits_for_service { LogisticsPressure::Congested } else { LogisticsPressure::Open })
    }

    fn logistics_edge(&self, scope: ViewerScope<'_>, query: LogisticsQuery<'_>, observer: Option<&str>,
        segment: &TransportSegment, policy: &TradePolicy, bulk: Option<&BTreeSet<u64>>) -> Option<(LogisticsEdge, Vec<LogisticsFlow>)> {
        let flows = self.logistics_edge_activity(scope, query, segment, bulk);
        // The current catchment and actual owned bookings can observe operations.
        // Remote quote readership alone must not expose live edge capacity.
        let observes_operations = scope == ViewerScope::DebugGlobal || observer.is_some_and(|o| {
            [segment.from.as_str(), segment.to.as_str()].into_iter()
                .any(|p| self.logistics_center(p).as_deref() == Some(o))
        });
        if !observes_operations && flows.is_empty() {
            return None;
        }
        let network = self.transport.network();
        let state = network.availability(&segment.id)?;
        let allowed = |from, to| policy.modes(from, to, None).is_some_and(|modes| modes.contains(segment.mode));
        // Keep the bulk projection and per-edge bilateral report in agreement:
        // a blockade of either endpoint serves neither direction of this segment.
        let blockaded = network.blocked_for_trip(&segment.from, &segment.to).contains(&segment.id);
        let physically_open = state.open && state.capacity_units > 0 && !blockaded;
        let forward = physically_open && allowed(&segment.from, &segment.to);
        let reverse = physically_open && segment.bidirectional && allowed(&segment.to, &segment.from);
        let open = forward || reverse;
        let capacity = observes_operations.then(|| self.logistics_service_capacity(segment, forward, reverse));
        let restricted = open && (state.capacity_units < segment.profile.capacity_units ||
            segment.bidirectional && forward != reverse);
        let used = flows.iter().map(|f|f.moving_slots).sum::<u64>();
        let load_bp = open.then(|| (used.saturating_mul(10_000) / u64::from(state.capacity_units)).min(10_000) as u16);
        Some((LogisticsEdge { id: segment.id.clone(), from: segment.from.clone(), to: segment.to.clone(),
            mode: segment.mode, open, capacity_slots: if open { state.capacity_units } else { 0 },
            restricted, load_bp, capacity }, flows))
    }

    pub fn query_edge_detail(&self, scope: ViewerScope<'_>, query: LogisticsQuery<'_>,
        id: &str) -> Result<Option<LogisticsEdgeDetail>, DenyReason> {
        let observer = self.logistics_viewer(scope)?;
        self.validate_logistics_query(query)?;
        let Some(s) = self.transport.network().segment(id) else { return Ok(None); };
        let policy = self.bilateral_trade_rules();
        let Some((mut edge, flows)) = self.logistics_edge(scope, query, observer.as_deref(), s, &policy,
            self.logistics_bulk_filter(scope, query).as_ref()) else { return Ok(None); };
        let bilateral = policy.corridor(self, s);
        edge.open = bilateral.iter().any(|direction| direction.open);
        if !edge.open {
            edge.capacity_slots = 0;
            edge.restricted = false;
            edge.load_bp = None;
        }
        let tariff = |from: &str, to: &str| {
            bilateral.iter().find(|r| r.from == from && r.to == to && r.open)?
                .uniform_import_bp.map(i64::from)
        };
        let bilateral_tariff_bp = tariff(&edge.from,&edge.to);
        let reverse_tariff_bp = if s.bidirectional { tariff(&edge.to,&edge.from) } else { None };
        use LogisticsRestriction as Restriction;
        let mut interruptions = Vec::new();
        let net = self.transport.network();
        if let Some(state) = net.availability(id) {
            use crate::transport::InterruptionCause;
            match state.cause {
                Some(InterruptionCause::BrokenBridge) => interruptions.push(Restriction::BrokenBridge),
                Some(InterruptionCause::Blockade) => interruptions.push(Restriction::Blockade),
                None if !state.open => interruptions.push(Restriction::Closed),
                None if state.capacity_units == 0 => interruptions.push(Restriction::NoCapacity),
                None if state.capacity_units < s.profile.capacity_units => interruptions.push(Restriction::ReducedCapacity),
                None => {}
            }
        }
        if bilateral.iter().any(|r| r.blockaded) && !interruptions.contains(&Restriction::Blockade) {
            interruptions.push(Restriction::Blockade);
        }
        let embargo = |a:&str,b:&str| bilateral.iter().any(|r| r.from == a && r.to == b && r.embargoed);
        match (embargo(&s.from,&s.to), s.bidirectional && embargo(&s.to,&s.from)) {
            (true,true) => interruptions.push(Restriction::Embargo),
            (true,false) => interruptions.push(Restriction::ForwardEmbargo),
            (false,true) => interruptions.push(Restriction::ReverseEmbargo),
            _ => {}
        }
        // Same visible indication as logistics_cargo. Never expose the targeted governments here.
        if edge.mode == TransportMode::Shipping && self.naval_fleets().values()
            .filter_map(|fleet|fleet.blockade_target.as_deref()).any(|g|!net.sea_access_for(g,id)) {
            interruptions.push(Restriction::NavalRestriction);
        }
        Ok(Some(LogisticsEdgeDetail { edge, flows, base_fare_centimes:i64::from(s.profile.cost_units),
            bilateral, bilateral_tariff_bp, reverse_tariff_bp, interruptions }))
    }

    /// Internal invalidation only. The public snapshot revision covers visible facts alone.
    pub fn logistics_booking_revision(&self) -> u64 { self.transport.freight_booking_revision() }

    fn validate_logistics_query(&self, query: LogisticsQuery<'_>) -> Result<(), DenyReason> {
        if query.good.is_some_and(|id| self.macro_economy.freight_mass(id).is_err()) {
            return Err(DenyReason::InvalidRoute);
        }
        Ok(())
    }

    pub fn freight_industry_monitor(&self) -> FreightIndustryMonitor {
        let network = self.transport.network();
        let targets: BTreeSet<_> = self.naval_fleets().values()
            .filter_map(|fleet| fleet.blockade_target.as_deref()).collect();
        let mut blocked = BTreeSet::new();
        for segment in network.segments() {
            let endpoints = [segment.from.as_str(), segment.to.as_str()];
            if network.availability(&segment.id).is_some_and(|state|
                state.cause == Some(crate::transport::InterruptionCause::Blockade))
                || (segment.mode == TransportMode::Shipping && targets.iter()
                    .any(|government| !network.sea_access_for(government, &segment.id)))
            {
                blocked.extend(endpoints);
            }
        }
        // Auction sales move the resolved case out of private credit.
        let mut bankruptcies = 0;
        let mut acquisitions = self.auctions().sales().count();
        for case in self.private_credit().bankruptcies() {
            if case.resolved_day.is_none() { bankruptcies += 1; }
            else if case.acquirer.is_some() { acquisitions += 1; }
        }
        FreightIndustryMonitor {
            arrived_slots: self.transport.previous_day_freight_arrivals(),
            congested_nodes: self.transport.queued_cargo_ports().into_iter().map(str::to_owned).collect(),
            blocked_nodes: blocked.into_iter().map(str::to_owned).collect(),
            bankruptcies, acquisitions,
        }
    }

    pub fn logistics_map_snapshot(&self, scope: ViewerScope<'_>, query: LogisticsQuery<'_>)
        -> Result<LogisticsMapSnapshot, DenyReason> {
        let observer = self.logistics_viewer(scope)?;
        self.validate_logistics_query(query)?;
        let policy = self.trade_policy();
        let bulk = self.logistics_bulk_filter(scope, query);
        let mut details = self.transport.network().segments().filter_map(|s|
            self.logistics_edge(scope, query, observer.as_deref(), s, &policy, bulk.as_ref())).collect::<Vec<_>>();
        details.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        let debug = scope == ViewerScope::DebugGlobal;
        let mut nodes = BTreeSet::new();
        let mut throughput = BTreeMap::<&str,u64>::new();
        let mut congested = BTreeSet::new();
        for (edge, flows) in &details {
            let moving = flows.iter().map(|f| f.moving_slots).sum::<u64>();
            for id in [edge.from.as_str(),edge.to.as_str()] {
                nodes.insert(id);
                *throughput.entry(id).or_default() += moving;
                if edge.load_bp == Some(10_000) && flows.iter().any(|f|f.booked_slots>0) {
                    congested.insert(id);
                }
            }
        }
        // Public geography lets the user select a distant destination. It
        // confers neither access to adjacent lanes nor a remote stock feed.
        nodes.extend(self.transport.network().nodes().filter(|p| debug || matches!(p.kind,
            crate::transport::NodeKind::City | crate::transport::NodeKind::Port)).map(|p|p.id.as_str()));
        let mut interrupted = BTreeMap::<&str,Vec<u64>>::new();
        // Retained loss receipts have no goods left to sell or dispatch.
        for lot in self.freight.lots.values().filter(|l| l.quantity_milli > 0 && (debug || self.can_manage_lot(l))
            && query.good.is_none_or(|g|g==l.good)) {
            if let FreightState::Interrupted {place} = &lot.state {
                nodes.insert(place.as_str());
                interrupted.entry(place).or_default().push(lot.id);
            }
        }
        // A held bulk carriage has released its future reservations. Its
        // current station is authoritative even after a previous reroute.
        let mut held_trade = BTreeMap::<&str, usize>::new();
        if let Some(good) = query.good.filter(|_| debug) {
            for shipment in self.macro_economy.shipments().iter().filter(|s| s.commodity == good) {
                let Some(carriage) = shipment.carriage.as_ref().filter(|c| c.held) else { continue; };
                let Some(station) = self.transport.held(carriage.reservation) else { continue; };
                nodes.insert(station);
                *held_trade.entry(station).or_default() += 1;
            }
        }
        let mut market_prices = BTreeMap::new();
        let mut readings = BTreeMap::new();
        let mut refresh_minute = (self.clock.current_day()+1) * crate::formal_clock::MINUTES_PER_DAY;
        for (center,unit,_) in self.observer_local_markets() {
            if !debug && observer.as_deref()!=Some(center) && !self.can_read_polity_record(unit) {continue;}
            let Some(viewer) = (if debug {Some(center)} else {observer.as_deref()}) else {continue;};
            let q = query.good.and_then(|good|self.market_quote_snapshot(viewer,center,good));
            let shortage = if query.good.is_some() {q.map(|q|q.unmet>0.)} else {self.delivered_shortage(viewer,center)};
            let price = q.filter(|q|q.volume.is_some_and(|v|v>0.)).map(|q|q.unit_centimes);
            if let Some(price)=price {market_prices.insert(center.to_owned(),price);}
            let balance = q.and_then(|q| {
                let net = q.production - q.demand;
                if !net.is_finite() || !q.unmet.is_finite() { return None; }
                Some(CommodityBalance { observed_minute:q.observed_minute,net_units_per_day:net,unmet_units_per_day:q.unmet })
            });
            let delay = self.market_quote_delay_minutes(viewer,center);
            if let Some(receipt) = delay.and_then(|d|self.next_quote_receipt(d)) {
                refresh_minute = refresh_minute.min(receipt);
            }
            readings.insert(center,(shortage,price,balance,price.and(delay)));
        }
        let nodes = nodes.into_iter().map(|id| {
            let (shortage,quote_price_centimes,balance,quote_delay_minutes) = self.logistics_center(id)
                .and_then(|c|readings.get(c.as_str())).cloned().unwrap_or_default();
            let status = if congested.contains(id) { NodeStatus::Congested }
                else { match shortage { Some(true)=>NodeStatus::Shortage, Some(false)=>NodeStatus::Normal, None=>NodeStatus::NoData } };
            LogisticsNode { id:id.into(), coordinates:self.place_coordinates(id).or_else(||self.transport.network().node_coordinates(id)),
                balance,throughput_slots:throughput.get(id).copied().unwrap_or(0),status,
                held_trade_count: held_trade.remove(id).unwrap_or_default(),
                quote_price_centimes,quote_delay_minutes,interrupted_lots:interrupted.remove(id).unwrap_or_default() }
        }).collect::<Vec<_>>();
        let mut edges = Vec::with_capacity(details.len());
        let mut flows = Vec::new();
        for (edge, activity) in details {
            edges.push(edge);
            flows.extend(activity);
        }
        let (cargo, naval_blocks, blocked) = self.logistics_cargo(debug, query.good, &edges, &flows);
        // Avoid exposing a global generation counter to a player's view.
        let visible_bytes = serde_json::to_vec(&(&nodes, &edges, &flows, &market_prices, query.good, debug, &cargo, &naval_blocks, &blocked))
            .map_err(|_| DenyReason::InvalidRoute)?;
        let revision = visible_bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64,
            |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
        let network_geometry_revision =
            (scope == ViewerScope::DebugGlobal).then(|| self.network_geometry_revision());
        Ok(LogisticsMapSnapshot { revision, network_geometry_revision, refresh_minute, nodes, edges, flows,
            market_prices, cargo, naval_blocks, blocked })
    }

    pub fn network_geometry_revision(&self) -> u64 {
        self.freight.network_geometry_revision
    }

    /// Return temporarily unavailable capacity to the current *installed*
    /// ceiling, including approved capacity beyond the opening catalogue.
    pub fn restore_logistics_capacity(&mut self, id: &str) -> io::Result<u64> {
        let nominal = self.transport.network().segment(id).ok_or_else(|| invalid("运输线路不存在。"))?
            .profile.capacity_units;
        let before = self.transport.network().availability(id).ok_or_else(|| invalid("运输线路不存在。"))?;
        if !before.open || before.cause.is_some() {
            return Err(invalid("封闭线路不能补充运力。"));
        }
        if before.capacity_units < nominal {
            self.apply_segment_availability(id, crate::transport::SegmentAvailability {
                open: true, capacity_units: nominal, cause: None,
            })?;
            // Seasonal ceilings continue to apply; only visible capacity gain bumps the token.
            if self.transport.network().availability(id).is_some_and(|a| a.capacity_units > before.capacity_units) {
                self.freight.network_geometry_revision = self.freight.network_geometry_revision.saturating_add(1);
            }
        }
        Ok(self.network_geometry_revision())
    }

    /// Settlement boundary for a completed rail or port expansion. Its paid
    /// bill of materials must be filled locally before newly installed
    /// capacity is visible. The caller supplies the approved project scope and
    /// material quantities. This is not an arbitrary availability override.
    pub fn commission_logistics_capacity(&mut self, project: &str, segment: &str, sponsor: &str,
        actor: &str, increase: u32, materials: &[(&str, i64)]) -> io::Result<()> {
        if !self.org_can_act(sponsor,actor,crate::org_core::OrgAction::BorrowOrTransferAsset) {
            return Err(invalid("扩建项目付款授权无效。"));
        }
        self.settle_logistics_capacity(project,segment,sponsor,increase,materials)
    }

    pub(in crate::formal_bootstrap) fn commission_autonomous_berth(&mut self, project:&str,segment:&str,
        sponsor:&str,actor:&str,increase:u32,materials:&[(&str,i64)]) -> io::Result<()> {
        if !self.carrier_mandate(sponsor,actor) || self.player_directs(sponsor)
            || !self.transport.network().segment(segment).is_some_and(|e|e.mode==TransportMode::PortTransfer) {
            return Err(invalid("码头扩建缺少承运商号授权。"));
        }
        self.settle_logistics_capacity(project,segment,sponsor,increase,materials)
    }

    fn settle_logistics_capacity(&mut self,project:&str,segment:&str,sponsor:&str,
        increase:u32,materials:&[(&str,i64)]) -> io::Result<()> {
        use crate::formal_ledger::PaymentLeg;
        if project.is_empty() || project.len() > 100
            || !project.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            || self.allocation_room(sponsor)==0
        {
            return Err(invalid("扩建项目编号或付款授权无效。"));
        }
        let capacity = self.transport.expanded_capacity(segment, increase)?;
        let edge = self.transport.network().segment(segment).ok_or_else(|| invalid("扩建线路不存在。"))?;
        let required = match edge.mode {
            TransportMode::Rail => "railway_equipment",
            TransportMode::PortTransfer => "cement",
            _ => return Err(invalid("此线路不接受扩建。")),
        };
        if materials.is_empty() || materials.len() > 4
            || !materials.iter().any(|&(good, quantity)| good == required && quantity > 0)
        {
            return Err(invalid("扩建缺少必需建筑材料。"));
        }
        // A mapped transfer expansion commissions a berth, not merely an
        // operational slot. Refuse incomplete physical works before checkout.
        if self.transport.has_berth_facility(segment) {
            let minimum = i64::from(increase) * 1000;
            if !materials.iter().any(|&(good, n)| good == "cement" && n >= minimum)
                || !materials.iter().any(|&(good, n)| good == "steel" && n >= minimum / 2)
                || !materials.iter().any(|&(good, n)| good == "lumber" && n >= minimum / 4)
            { return Err(invalid("码头泊位扩建缺少足量水泥、钢材或木料。")); }
        }
        let firm = self.organization(sponsor).and_then(|org| org.firm.as_deref())
            .ok_or_else(|| invalid("扩建组织没有运营账户。"))?;
        let payer = self.ledger.default_account(firm).ok_or_else(|| invalid("扩建付款账户不存在。"))?.account_id.to_owned();
        let place = &edge.from;
        let unit = self.market_unit_at(place).ok_or_else(|| invalid("扩建站没有本地市场。"))?.to_owned();
        let center = self.stock_center(&unit, place);
        let market = self.macro_economy.markets()[&unit].id.clone();
        let seller = Ledger::market_account_id(&market);
        let order = format!("transport-expansion:{project}");
        if self.ledger.has_payment_batch(&order) { return Err(invalid("扩建项目已经结算。")); }
        let minute = self.clock.snapshot().total_minutes;
        let ledger = &mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit, &center, materials, |costs| {
            let ids = materials.iter().map(|&(good, _)| format!("{order}:{good}")).collect::<Vec<_>>();
            let legs = costs.iter().zip(materials).zip(&ids).map(|((&amount, &(good, _)), id)| PaymentLeg {
                id, from: &payer, to: &seller, amount, kind: "goods", reference: good,
            }).collect::<Vec<_>>();
            ledger.with_market_seller(&market, |ledger| ledger.batch_payment(&order, &legs, minute, &BTreeMap::new()))
        })?;
        self.transport.install_expanded_capacity(segment, capacity);
        self.refresh_administrative_markets();
        Ok(())
    }

    fn logistics_cargo(&self, debug: bool, good: Option<&str>, edges: &[LogisticsEdge], flows: &[LogisticsFlow])
        -> (Vec<LogisticsCargo>, BTreeMap<String,Vec<String>>, BTreeSet<String>) {
        let net = self.transport.network();
        let mut metadata = BTreeMap::new();
        if debug {
            for lot in self.macro_economy.shipments().iter().filter(|l|good.is_none_or(|g|g==l.commodity)) {
                let Some(c) = lot.carriage.as_ref().filter(|c| !c.held) else {continue;};
                let (from,to) = c.centers.as_ref().map(|[a,b]|(a.as_str(),b.as_str())).unwrap_or_else(||
                    (net.area_node(&lot.origin).unwrap_or(&lot.origin),net.area_node(&lot.destination).unwrap_or(&lot.destination)));
                let rerouted = net.routing_node(from).zip(net.routing_node(&c.from)).is_some_and(|(a,b)|a!=b);
                metadata.insert(c.reservation,(lot.id.clone(),lot.commodity.as_str(),from,to,lot.units,rerouted));
            }
        }
        for (&reservation,id) in &self.freight.moving {
            let Some(lot) = self.freight.lots.get(id).filter(|l|(debug || self.can_manage_lot(l)) && good.is_none_or(|g|g==l.good)) else {continue;};
            let FreightState::InTransit {destination,..}=&lot.state else {continue;};
            metadata.insert(reservation,(format!("owned:{id}"),lot.good.as_str(),lot.origin.as_str(),
                destination.as_str(),lot.quantity_milli as f64 / 1000.,lot.dispatches.len()>1));
        }
        let mut naval = BTreeMap::new();
        let mut blocked = BTreeSet::new();
        let mut alternatives = BTreeMap::<_,Vec<_>>::new();
        let targets = self.naval_fleets().values().filter_map(|fleet|fleet.blockade_target.as_deref()).collect::<BTreeSet<_>>();
        for e in edges {
            if net.availability(&e.id).is_some_and(|a|a.cause==Some(crate::transport::InterruptionCause::Blockade)) {
                blocked.insert(e.id.clone());
            }
            if e.mode == TransportMode::Shipping {
                let affected = targets.iter().filter(|g|!net.sea_access_for(g,&e.id)).map(|g|(*g).to_owned()).collect::<Vec<_>>();
                if !affected.is_empty() {
                    naval.insert(e.id.clone(), if debug {affected} else {Vec::new()});
                    if let Some(s) = net.segment(&e.id) {
                        alternatives.entry((&s.from,&s.to)).or_default().push(s);
                        alternatives.entry((&s.to,&s.from)).or_default().push(s);
                    }
                }
            }
        }
        let mut cargo = Vec::new();
        for id in flows.iter().filter(|f|f.moving_slots>0).map(|f|f.edge_id.as_str()).collect::<BTreeSet<_>>() {
            let Some(edge) = net.segment(id) else {continue;};
            for row in self.economic_transport_on(id) {
                let Some((lot,good,origin,destination,quantity,rerouted)) = metadata.remove(&row.reservation_id) else {continue;};
                let detours = alternatives.get(&(&edge.from,&edge.to)).into_iter().flatten()
                    .filter(|other|other.profile.travel_minutes<edge.profile.travel_minutes
                        && self.freight_naval_route_blocked(row.reservation_id,&other.id))
                    .map(|other|other.id.clone()).collect::<Vec<_>>();
                let (starts,ends) = if row.return_progress.is_some() {
                    let Some(minutes)=self.transport.active_freight_minutes(row.reservation_id) else {continue;};
                    (row.arrival_minute-minutes,row.arrival_minute)
                } else {(row.starts,row.ends)};
                cargo.push(LogisticsCargo { reservation:row.reservation_id, lot, good:good.into(), origin:origin.into(),
                    destination:if row.return_progress.is_some() {row.to.into()} else {destination.into()},
                    quantity, edge:id.into(), reversed:edge.from!=row.from, starts, ends,
                    arrival:row.arrival_minute, returning:row.return_progress.is_some(), rerouted:rerouted||!detours.is_empty(),
                    load:row.load_units, detours });
            }
        }
        cargo.sort_by_key(|c|c.reservation);
        (cargo,naval,blocked)
    }

    pub fn standing_routes(&self) -> impl Iterator<Item = &StandingRoute> {
        self.freight.standing.values().filter(|route| self.player_alive()
            && self.org_can_manage_standing_route(route.owner.as_str(), &self.player))
    }

    /// Registering an instruction does not buy or reserve anything. Its first
    /// attempt is at the next real daily settlement, even after a replacement.
    pub fn add_standing_route(&mut self, actor_id: &str, request: ShipmentRequest) -> Result<u64, DenyReason> {
        if actor_id != self.player || !self.player_alive() ||
            !self.org_can_manage_standing_route(&request.organization, actor_id) {
            return Err(DenyReason::Unauthorized);
        }
        self.register_route_instruction(actor_id, request, false)
    }

    /// Only this module's player entry point and the internal merchant clearing can
    /// register instructions. Neither path acquires authority from an actor-id string.
    pub(super) fn register_route_instruction(&mut self, actor_id: &str, request: ShipmentRequest,
        autonomous: bool) -> Result<u64, DenyReason> {
        let org = self.organization(&request.organization).ok_or(DenyReason::InvalidRoute)?;
        let by_office = autonomous && actor_id == org.id && self.organization_operating(&org.id);
        if (!by_office && !self.org_can_manage_standing_route(&org.id, actor_id)) ||
            autonomous && (actor_id == self.player || self.merchant_operator(org) != Some(actor_id)
                || self.org_can_manage_standing_route(&org.id, &self.player)) {
            return Err(DenyReason::Unauthorized);
        }
        self.validate_shipment_request(&request)?;
        let owner = StandingRouteOwner::from_org_id(self.market_org_id(&request.organization)
            .map_err(|_| DenyReason::InvalidRoute)?);
        self.market_firm(owner.org_id()).map_err(|_| DenyReason::InvalidRoute)?;
        if self.freight.standing.values().any(|r| r.request.organization == request.organization
            && r.request.destination == request.destination && r.request.good == request.good) {
            return Err(DenyReason::InvalidRoute);
        }
        let id = self.freight.standing_sequence.checked_add(1).ok_or(DenyReason::InvalidRoute)?;
        self.freight.standing_sequence = id;
        self.freight.standing.insert(id, StandingRoute { id, owner, created_by: actor_id.to_owned(), request,
            status: StandingRouteStatus::Ready, reason: None, last_attempt_day: self.clock.current_day(),
            latest_lot: None, manually_paused: false, merchant_misses: autonomous.then_some(0) });
        Ok(id)
    }

    pub fn set_standing_route_paused(&mut self, actor_id: &str, id: u64, paused: bool) -> Result<(), DenyReason> {
        if actor_id != self.player || !self.player_alive() || !self.freight.standing.get(&id)
            .is_some_and(|r| self.org_can_manage_standing_route(r.owner.as_str(), actor_id)) {
            return Err(DenyReason::Unauthorized);
        }
        self.freight.standing.get_mut(&id).expect("authorized route").manually_paused = paused;
        Ok(())
    }

    pub fn cancel_standing_route(&mut self, actor_id: &str, id: u64) -> bool {
        if actor_id != self.player || !self.player_alive() ||
            !self.freight.standing.get(&id).is_some_and(|r|
                self.org_can_manage_standing_route(r.owner.as_str(), actor_id)) {
            return false;
        }
        self.freight.standing.remove(&id).is_some()
    }

    pub(super) fn restore_standing_routes(&mut self) -> io::Result<()> {
        self.validate_commercial_samples()?;
        let mut keys = BTreeSet::new();
        let mut legacy = Vec::new();
        let next = self.freight.next_id()?;
        for (&id, row) in &self.freight.standing {
            let policy_valid = row.reason.map_or(
                matches!(row.status, StandingRouteStatus::Ready | StandingRouteStatus::Dispatched),
                |reason| row.status == StandingRouteStatus::from(reason));
            if row.merchant_misses.is_some_and(|n| n >= 4) || id == 0 || id != row.id || id > self.freight.standing_sequence ||
                !keys.insert((row.owner.as_str(), &row.request.destination, &row.request.good)) ||
                !policy_valid || (!(row.merchant_misses.is_some() && row.created_by == row.owner.as_str())
                    && (!row.created_by.starts_with("person:") || row.created_by.len() <= "person:".len())) ||
                row.last_attempt_day < 0 || row.owner.as_str() != row.request.organization ||
                self.org_registry.get(row.owner.org_id()).is_err() ||
                self.market_firm(row.owner.org_id()).is_err() ||
                row.last_attempt_day > self.clock.current_day() || self.validate_shipment_request(&row.request).is_err() ||
                row.latest_lot.is_some_and(|last| last == 0 || last >= next || row.status == StandingRouteStatus::Ready) ||
                row.status == StandingRouteStatus::Dispatched && row.latest_lot.is_none() {
                return Err(invalid("长期货运路线存档无效。"));
            }
            // Closed lots may already have left the live book. A later loss
            // of management authority pauses the instruction at settlement.
            let Some(last) = row.latest_lot else { continue };
            let Some(lot) = self.freight.lots.get(&last) else { continue };
            let terms = lot.arbitrage.as_ref().ok_or_else(|| invalid("长期路线缺少采购合同。"))?;
            let party = self.market_firm(row.owner.org_id())?;
            if lot.id != last || lot.owner != party.firm || lot.good != row.request.good
                || lot.purchase_quantity() != row.request.quantity_milli
                || terms.standing_route.is_some_and(|route| route != id) || !lot.spot_contract(&self.ledger) {
                return Err(invalid("长期货运路线与原始货批不符。"));
            }
            if terms.standing_route.is_none() { legacy.push((last, id)); }
        }
        // Only a still-linked legacy dispatch has an identifiable source.
        for (lot, route) in legacy {
            self.freight.lots.get_mut(&lot).unwrap().arbitrage.as_mut().unwrap().standing_route = Some(route);
        }
        Ok(())
    }
}
