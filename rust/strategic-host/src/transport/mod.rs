//! On-demand transport queries. The caller owns the source IDs and supplies segment profiles.
use crate::formal_clock::GameClock;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;

pub mod map_data;
mod historical;
pub use historical::geometry;
mod profile_history;
pub(crate) use historical::{opening_place_jurisdictions, BLACK_SEA};
pub(crate) use historical::susu::SEA as SUSU_SEA;
pub use historical::{DomesticStatistics, MapIdentity, MapIdentityKind, NetworkLayer, NodeCoverage, SegmentEvidence};
pub mod models;
pub mod operations;
mod routing;
mod waterways;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeKind {
    City,
    Port,
    Junction,
    Area,
    Identity,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransportNode {
    pub id: String,
    pub kind: NodeKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[non_exhaustive]
pub enum TransportMode {
    Road,
    Rail,
    Shipping,
    PortTransfer,
    InlandWaterway,
    Domestic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModeSet(u8);

impl ModeSet {
    pub const ALL: Self = Self::only(TransportMode::Road)
        .with(TransportMode::Rail)
        .with(TransportMode::Shipping)
        .with(TransportMode::PortTransfer)
        .with(TransportMode::InlandWaterway)
        .with(TransportMode::Domestic);

    pub const fn only(mode: TransportMode) -> Self {
        Self(1 << mode as u8)
    }

    pub const fn with(self, mode: TransportMode) -> Self {
        Self(self.0 | Self::only(mode).0)
    }

    pub const fn without(self, mode: TransportMode) -> Self {
        Self(self.0 & !Self::only(mode).0)
    }

    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub const fn contains(self, mode: TransportMode) -> bool {
        self.0 & Self::only(mode).0 != 0
    }
}

/// Minutes and cost per traversal, shared carrying capacity, and additive risk points.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct SegmentProfile {
    pub travel_minutes: u32,
    pub cost_units: u32,
    pub capacity_units: u32,
    pub risk_points: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransportSegment {
    pub id: String,
    pub from: String,
    pub to: String,
    pub mode: TransportMode,
    pub bidirectional: bool,
    pub profile: SegmentProfile,
    pub prototype_only: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransportRequest {
    pub from: String,
    pub to: String,
    pub allowed_modes: ModeSet,
    /// Passenger and freight callers express their load in the same capacity units.
    pub capacity_units: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct RouteLeg {
    pub segment_id: String,
    pub from: String,
    pub to: String,
    pub mode: TransportMode,
    /// The capacity in a returned profile is the availability at query time.
    pub profile: SegmentProfile,
    pub prototype_only: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Route {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carrier_account_id: Option<String>,
    pub legs: Vec<RouteLeg>,
    pub travel_minutes: u64,
    pub cost_units: u64,
    /// The minimum available capacity across the legs. A zero-leg trip has no bottleneck.
    pub capacity_units: Option<u32>,
    pub risk_points: u64,
}

impl Route {
    pub fn arrival_clock(&self, mut start: GameClock) -> io::Result<GameClock> {
        let minutes = i64::try_from(self.travel_minutes).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "transport duration exceeds clock range",
            )
        })?;
        start.advance_minutes(minutes)?;
        Ok(start)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RouteError {
    UnknownEndpoint(String),
    /// A dated identity is registered, but has no evidenced operational link.
    UnrefinedEndpoint(String),
    RiverGap(NodeCoverage, String),
    InvalidDemand,
    /// No directed path exists using the requested modes.
    Unreachable,
    /// Every such path crosses a closed segment.
    Disrupted,
    /// An open path exists, but each open path has a bottleneck below the demand.
    InsufficientCapacity {
        required_units: u32,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InterruptionCause {
    BrokenBridge,
    Blockade,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SegmentAvailability {
    pub open: bool,
    pub capacity_units: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<InterruptionCause>,
}

impl SegmentAvailability {
    fn supports(self, demand: u32) -> bool {
        self.open && self.capacity_units >= demand
    }
}

#[derive(Clone, Copy)]
struct Arc {
    segment: usize,
    to: usize,
}

pub struct TransportNetwork {
    // Map-only derived data. Never part of OperationsState or a native slot.
    pub(crate) corridor_cache: std::sync::RwLock<Option<crate::formal_bootstrap::economy_read::CorridorCache>>,
    catalogue: historical::Catalogue,
    sea_owners: BTreeMap<String, Vec<String>>,
    sea_blockades: BTreeMap<String, BTreeSet<String>>,
    availability_revision: u64,
    nodes: Vec<TransportNode>,
    node_ids: HashMap<String, usize>,
    segments: Vec<TransportSegment>,
    segment_ids: HashMap<String, usize>,
    outgoing: Vec<Vec<Arc>>,
    availability: Vec<SegmentAvailability>,
    waterways: BTreeMap<usize, waterways::WaterLink>,
    // Directed inbound water corridors, including the actual port-to-city transfer.
    grain_inlets: BTreeMap<usize, Vec<(usize, Option<usize>)>>,
    pub(super) freight_slots: Vec<i32>,
    bridge_limits: BTreeMap<String,u32>,
    cache: VecDeque<routing::CacheEntry>,
    cache_limit: usize,
}

impl TransportNetwork {
    /// Builds a fixed topology. Input order cannot change route tie-breaking.
    pub fn new(
        mut nodes: Vec<TransportNode>,
        mut segments: Vec<TransportSegment>,
        cache_limit: usize,
    ) -> Result<Self, String> {
        nodes.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        segments.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        let mut node_ids = HashMap::new();
        for (index, node) in nodes.iter().enumerate() {
            if node.id.is_empty() || node_ids.insert(node.id.clone(), index).is_some() {
                return Err(format!(
                    "empty or duplicate transport node ID {:?}",
                    node.id
                ));
            }
        }
        let mut segment_ids = HashMap::new();
        let mut outgoing = vec![Vec::new(); nodes.len()];
        let mut junction_modes = vec![None; nodes.len()];
        let mut availability = Vec::with_capacity(segments.len());
        for (index, segment) in segments.iter().enumerate() {
            if segment.id.is_empty() || segment_ids.insert(segment.id.clone(), index).is_some() {
                return Err(format!(
                    "empty or duplicate transport segment ID {:?}",
                    segment.id
                ));
            }
            let endpoint = |id: &str| {
                node_ids
                    .get(id)
                    .copied()
                    .ok_or_else(|| format!("unknown endpoint {id} on {}", segment.id))
            };
            let from = endpoint(&segment.from)?;
            let to = endpoint(&segment.to)?;
            if from == to {
                return Err(format!(
                    "transport segment {} has identical endpoints",
                    segment.id
                ));
            }
            let kinds = (nodes[from].kind, nodes[to].kind);
            let valid = match segment.mode {
                TransportMode::PortTransfer => matches!(
                    kinds,
                    (NodeKind::City, NodeKind::Port) | (NodeKind::Port, NodeKind::City)
                ) || (kinds == (NodeKind::Junction, NodeKind::Port)
                    && segment.id == historical::susu::LINES[2]
                    && segment.from == historical::susu::STOPS[3]
                    && segment.to == historical::susu::STOPS[2]),
                TransportMode::Shipping | TransportMode::InlandWaterway =>
                    [kinds.0, kinds.1].iter().all(|k| matches!(k, NodeKind::Port | NodeKind::Junction)),
                TransportMode::Domestic => matches!(kinds,
                    (NodeKind::Area, NodeKind::City) | (NodeKind::City, NodeKind::Area)),
                TransportMode::Road | TransportMode::Rail => {
                    kinds.0 != NodeKind::Port && kinds.1 != NodeKind::Port
                }
            };
            if !valid {
                return Err(format!(
                    "invalid {:?} endpoints on {}",
                    segment.mode, segment.id
                ));
            }
            for node in [from, to] {
                if nodes[node].kind == NodeKind::Junction {
                    let mode = junction_modes[node].get_or_insert(segment.mode);
                    if *mode != segment.mode {
                        return Err(format!(
                            "implicit mode change at junction {}",
                            nodes[node].id
                        ));
                    }
                }
            }
            outgoing[from].push(Arc { segment: index, to });
            if segment.bidirectional {
                outgoing[to].push(Arc {
                    segment: index,
                    to: from,
                });
            }
            availability.push(SegmentAvailability {
                open: true,
                capacity_units: segment.profile.capacity_units,
                cause: None,
            });
        }
        Ok(Self {
            catalogue: historical::Catalogue::default(),
            sea_owners: BTreeMap::new(),
            sea_blockades: BTreeMap::new(),
            availability_revision: 0,
            corridor_cache: Default::default(),
            nodes,
            node_ids,
            freight_slots: vec![0; segments.len()],
            bridge_limits: BTreeMap::new(),
            segments,
            segment_ids,
            outgoing,
            availability,
            waterways: BTreeMap::new(),
            grain_inlets: BTreeMap::new(),
            cache_limit,
            cache: VecDeque::new(),
        })
    }

    pub fn sea_access_for(&self, owner: &str, segment: &str) -> bool {
        let id = self.segment(segment).map_or(segment, |s| s.id.as_str());
        !self.sea_blockades.get(owner).is_some_and(|edges| edges.contains(id))
    }
    pub fn has_sea_blockade(&self, owner: &str) -> bool { self.sea_blockades.get(owner).is_some_and(|s| !s.is_empty()) }
    pub(crate) fn has_naval_restrictions(&self) -> bool { self.sea_blockades.values().any(|edges| !edges.is_empty()) }
    pub(crate) fn blocked_for_trip(&self, from: &str, to: &str) -> BTreeSet<String> {
        if !self.has_naval_restrictions() { return BTreeSet::new(); }
        [from, to].into_iter().flat_map(|p| self.sea_owners.get(self.routing_node(p).unwrap_or(p)).into_iter().flatten())
            .filter_map(|o| self.sea_blockades.get(o)).flatten().cloned().collect()
    }
    pub fn node(&self, id: &str) -> Option<&TransportNode> {
        self.node_ids.get(id).map(|&index| &self.nodes[index])
    }

    pub fn nodes(&self) -> impl Iterator<Item = &TransportNode> { self.nodes.iter() }
    pub fn segments(&self) -> impl Iterator<Item = &TransportSegment> {
        self.segments.iter().filter(|segment| !self.catalogue.retired_access.contains(&segment.id))
    }
    pub fn availability_revision(&self) -> u64 { self.availability_revision }

    pub fn segment(&self, id: &str) -> Option<&TransportSegment> {
        self.segment_ids.get(id).map(|&index| &self.segments[index])
    }

    pub fn availability(&self, id: &str) -> Option<SegmentAvailability> {
        self.segment_ids
            .get(id)
            .map(|&index| self.availability[index])
    }

    pub fn restrictions(&self) -> impl Iterator<Item = (&str, SegmentAvailability)> {
        self.segments.iter().zip(&self.availability).filter_map(|(segment, &available)| {
            (!available.open || available.capacity_units != segment.profile.capacity_units)
                .then_some((segment.id.as_str(), available))
        })
    }

    /// The availability belongs to one physical segment, including both travel directions.
    pub fn set_availability(
        &mut self,
        id: &str,
        open: bool,
        capacity_units: u32,
    ) -> Result<(), String> {
        self.apply_availability(id, SegmentAvailability { open, capacity_units, cause: None })
    }

    pub(crate) fn apply_availability(&mut self, id: &str, current: SegmentAvailability) -> Result<(), String> {
        let &index = self
            .segment_ids
            .get(id)
            .ok_or_else(|| format!("unknown transport segment {id}"))?;
        let nominal = self.segments[index].profile.capacity_units;
        if current.capacity_units > nominal {
            return Err(format!("availability exceeds nominal capacity on {id}"));
        }
        if current.cause.is_some() && current.open && current.capacity_units == nominal {
            return Err(format!("interruption on unrestricted transport segment {id}"));
        }
        let current = match self.waterways.get_mut(&index) {
            Some(link) => link.set_access(current),
            None => current,
        };
        let previous = self.availability[index];
        if previous != current {
            self.availability_revision = self.availability_revision.wrapping_add(1);
            self.availability[index] = current;
            self.cache
                .retain(|entry| !entry.affected(index, previous, current));
        }
        Ok(())
    }
}
