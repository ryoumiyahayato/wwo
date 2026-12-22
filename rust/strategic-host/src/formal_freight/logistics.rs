//! Read-only trade projection and recurring orders over the formal freight book.
use super::*;
use crate::org_core::{OrgAction, StandingRouteOwner};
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

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogisticsMapSnapshot {
    /// Deterministic token over the visible projection only.
    pub revision: u64,
    /// Trusted cache invalidation for an operation change, without editing coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network_geometry_revision: Option<u64>,
    pub nodes: Vec<LogisticsNode>,
    pub edges: Vec<LogisticsEdge>,
    pub flows: Vec<LogisticsFlow>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogisticsNode {
    pub id: String,
    pub coordinates: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<CommodityBalance>,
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
    /// Minimum absolute expected net return after tariff, fare and expected loss.
    pub minimum_margin_centimes: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ShipmentPreview {
    pub origin: String,
    pub destination: String,
    pub quantity_milli: i64,
    pub purchase_centimes: i64,
    pub fare_centimes: i64,
    pub duty_centimes: i64,
    pub expected_margin_centimes: i64,
    pub departure_minute: i64,
    pub arrival_minute: i64,
    pub quote_minute: i64,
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
            status: row.status, reason: row.reason, last_attempt_day: row.last_attempt_day, latest_lot: row.latest_lot })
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
                let (moving, booked) = directions.entry((&row.leg.from, &row.leg.to)).or_default();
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
        segment: &TransportSegment, policy: &TradePolicy, bulk: Option<&BTreeSet<u64>>) -> Option<LogisticsEdgeDetail> {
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
        Some(LogisticsEdgeDetail {
            edge: LogisticsEdge { id: segment.id.clone(), from: segment.from.clone(), to: segment.to.clone(),
                mode: segment.mode, open, capacity_slots: if open { state.capacity_units } else { 0 }, capacity },
            flows,
            bilateral: Vec::new(),
        })
    }

    pub fn query_edge_detail(&self, scope: ViewerScope<'_>, query: LogisticsQuery<'_>,
        id: &str) -> Result<Option<LogisticsEdgeDetail>, DenyReason> {
        let observer = self.logistics_viewer(scope)?;
        self.validate_logistics_query(query)?;
        let Some(segment) = self.transport.network().segments().find(|s| s.id == id) else { return Ok(None) };
        let rules = self.bilateral_trade_rules();
        let Some(mut detail) = self.logistics_edge(scope, query, observer.as_deref(), segment, &rules,
            self.logistics_bulk_filter(scope, query).as_ref()) else { return Ok(None) };
        detail.bilateral = rules.corridor(self, segment);
        detail.edge.open = detail.bilateral.iter().any(|direction| direction.open);
        if !detail.edge.open { detail.edge.capacity_slots = 0; }
        Ok(Some(detail))
    }

    fn validate_logistics_query(&self, query: LogisticsQuery<'_>) -> Result<(), DenyReason> {
        if query.good.is_some_and(|id| self.macro_economy.freight_mass(id).is_err()) {
            return Err(DenyReason::InvalidRoute);
        }
        Ok(())
    }

    pub fn logistics_map_snapshot(&self, scope: ViewerScope<'_>, query: LogisticsQuery<'_>)
        -> Result<LogisticsMapSnapshot, DenyReason> {
        let observer = self.logistics_viewer(scope)?;
        self.validate_logistics_query(query)?;
        let policy = self.trade_policy();
        let bulk = self.logistics_bulk_filter(scope, query);
        let mut details = self.transport.network().segments().filter_map(|s|
            self.logistics_edge(scope, query, observer.as_deref(), s, &policy, bulk.as_ref())).collect::<Vec<_>>();
        details.sort_by(|a, b| a.edge.id.cmp(&b.edge.id));
        let mut nodes = BTreeSet::new();
        for detail in &details {
            nodes.insert(detail.edge.from.as_str());
            nodes.insert(detail.edge.to.as_str());
        }
        if scope == ViewerScope::DebugGlobal {
            nodes.extend(self.transport.network().nodes().map(|p| p.id.as_str()));
        }
        let nodes = nodes.into_iter().map(|id| {
            let balance = query.good.and_then(|good| {
                let unit = self.market_unit_at(id)?;
                let center = self.stock_center(unit, id);
                if scope != ViewerScope::DebugGlobal && observer.as_deref() != Some(center.as_str())
                    && !self.can_read_polity_record(unit) { return None; }
                let observed = if scope == ViewerScope::DebugGlobal { center.as_str() } else { observer.as_deref()? };
                let q = self.market_quote_snapshot(observed, &center, good)?;
                let net = q.production - q.demand;
                if !net.is_finite() || !q.unmet.is_finite() { return None; }
                Some(CommodityBalance { observed_minute: q.observed_minute,
                    net_units_per_day: net, unmet_units_per_day: q.unmet })
            });
            LogisticsNode { id: id.into(), coordinates: self.place_coordinates(id), balance }
        }).collect::<Vec<_>>();
        let mut edges = Vec::with_capacity(details.len());
        let mut flows = Vec::new();
        for detail in details {
            edges.push(detail.edge);
            flows.extend(detail.flows);
        }
        // Avoid exposing a global generation counter to a player's view.
        let visible_bytes = serde_json::to_vec(&(&nodes, &edges, &flows)).map_err(|_| DenyReason::InvalidRoute)?;
        let revision = visible_bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64,
            |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3));
        let network_geometry_revision =
            (scope == ViewerScope::DebugGlobal).then(|| self.network_geometry_revision());
        Ok(LogisticsMapSnapshot { revision, network_geometry_revision, nodes, edges, flows })
    }

    pub fn network_geometry_revision(&self) -> u64 {
        self.freight.network_geometry_revision
    }

    /// Return existing capacity to service after infrastructure work, up to the
    /// installed profile. As the full nominal value clears an existing override,
    /// this never creates a native save field or an extra restriction record.
    /// New installed capacity needs a transport-catalogue operation, not a larger quote.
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

    pub fn standing_routes(&self) -> impl Iterator<Item = &StandingRoute> {
        self.freight.standing.values().filter(|route| self.player_alive()
            && self.org_can_act(route.owner.as_str(), &self.player, OrgAction::ManageStandingRoute))
    }

    /// Registering an instruction does not buy or reserve anything. Its first
    /// attempt is at the next real daily settlement, even after a replacement.
    pub fn add_standing_route(&mut self, actor_id: &str, request: ShipmentRequest) -> Result<u64, DenyReason> {
        if actor_id != self.player || !self.player_alive() ||
            !self.org_can_act(&request.organization, actor_id, OrgAction::ManageStandingRoute) {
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
            status: StandingRouteStatus::Ready, reason: None, last_attempt_day: self.clock.current_day(), latest_lot: None });
        Ok(id)
    }

    pub fn cancel_standing_route(&mut self, actor_id: &str, id: u64) -> bool {
        if actor_id != self.player || !self.player_alive() ||
            !self.freight.standing.get(&id).is_some_and(|r|
                self.org_can_act(r.owner.as_str(), actor_id, OrgAction::ManageStandingRoute)) {
            return false;
        }
        self.freight.standing.remove(&id).is_some()
    }

    pub(super) fn restore_standing_routes(&mut self) -> io::Result<()> {
        let mut keys = BTreeSet::new();
        let mut legacy = Vec::new();
        let next = self.freight.next_id()?;
        for (&id, row) in &self.freight.standing {
            let policy_valid = row.reason.map_or(
                matches!(row.status, StandingRouteStatus::Ready | StandingRouteStatus::Dispatched),
                |reason| row.status == StandingRouteStatus::from(reason));
            if id == 0 || id != row.id || id > self.freight.standing_sequence ||
                !keys.insert((row.owner.as_str(), &row.request.destination, &row.request.good)) ||
                !policy_valid || !row.created_by.starts_with("person:") || row.created_by.len() <= "person:".len() ||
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
