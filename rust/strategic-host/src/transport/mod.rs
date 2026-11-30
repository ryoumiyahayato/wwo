//! On-demand transport queries. The caller owns the source IDs and supplies segment profiles.
use crate::formal_clock::GameClock;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;

pub mod map_data;
mod historical;
mod profile_history;
mod freight_policy;
pub(crate) use historical::opening_place_jurisdictions;
pub use historical::{DomesticStatistics, MapIdentity, MapIdentityKind, NetworkLayer, NodeCoverage, SegmentEvidence};
pub mod models;
pub mod operations;
mod routing;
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

/// Minutes and abstract cost per traversal, released capacity points, and risk.
/// Operations converts these unchanged points to physical freight capacity using
/// each contract's frozen terms; passenger seats retain their published allowance.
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
    catalogue: historical::Catalogue,
    sea_owners: BTreeMap<String, Vec<String>>,
    sea_blockades: BTreeMap<String, BTreeSet<String>>,
    availability_revision: u64,
    nodes: Vec<TransportNode>,
    node_ids: HashMap<String, usize>,
    segments: Vec<TransportSegment>,
    segment_ids: HashMap<String, usize>,
    // Derived from the admitted stop catalogue; native plans retain their exact leg IDs.
    service_parents: Vec<usize>,
    service_members: Vec<Vec<usize>>,
    outgoing: Vec<Vec<Arc>>,
    availability: Vec<SegmentAvailability>,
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
                ),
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
        let service_parents = (0..segments.len()).collect();
        let service_members = (0..segments.len()).map(|i| vec![i]).collect();
        Ok(Self {
            catalogue: historical::Catalogue::default(),
            sea_owners: BTreeMap::new(),
            sea_blockades: BTreeMap::new(),
            availability_revision: 0,
            nodes,
            node_ids,
            segments,
            segment_ids,
            service_parents,
            service_members,
            outgoing,
            availability,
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
    fn blocked_for_trip(&self, from: &str, to: &str) -> BTreeSet<String> {
        [from, to].into_iter().flat_map(|p| self.sea_owners.get(self.routing_node(p).unwrap_or(p)).into_iter().flatten())
            .filter_map(|o| self.sea_blockades.get(o)).flatten().cloned().collect()
    }
    pub fn node(&self, id: &str) -> Option<&TransportNode> {
        self.node_ids.get(id).map(|&index| &self.nodes[index])
    }

    pub fn nodes(&self) -> impl Iterator<Item = &TransportNode> { self.nodes.iter() }
    pub fn segments(&self) -> impl Iterator<Item = &TransportSegment> { self.segments.iter() }
    pub fn availability_revision(&self) -> u64 { self.availability_revision }

    pub fn segment(&self, id: &str) -> Option<&TransportSegment> {
        self.segment_ids.get(id).map(|&index| &self.segments[index])
    }

    /// Parts keep their own endpoints, travel times and fares but never create
    /// a second train/cargo allowance beside the released through service.
    pub(super) fn bind_shared_service(&mut self, parent: &str, parts: &[String]) -> Result<(), String> {
        let &parent_index = self.segment_ids.get(parent).ok_or("unknown parent rail service")?;
        let full = &self.segments[parent_index];
        if full.mode != TransportMode::Rail || !full.bidirectional || parts.is_empty()
            || self.service_parents[parent_index] != parent_index || self.service_members[parent_index].len() != 1 {
            return Err("invalid parent rail service".into());
        }
        let indices: Vec<_> = parts.iter().map(|id| self.segment_ids.get(id).copied()
            .ok_or_else(|| format!("unknown service part {id}"))).collect::<Result<_, _>>()?;
        if indices.contains(&parent_index) || indices.iter().collect::<BTreeSet<_>>().len() != indices.len() {
            return Err("duplicated parent or partial rail service".into());
        }
        let mut from = full.from.as_str();
        let mut totals = (0_u64, 0_u64, 0_u64);
        for &index in &indices {
            let part = &self.segments[index];
            if part.mode != full.mode || !part.bidirectional || part.from != from
                || part.profile.capacity_units != full.profile.capacity_units
                || part.prototype_only != full.prototype_only
                || part.profile.travel_minutes == 0 || part.profile.cost_units == 0
                || self.service_parents[index] != index || self.service_members[index].len() != 1 {
                return Err("inconsistent partial rail service".into());
            }
            from = &part.to;
            totals.0 += u64::from(part.profile.travel_minutes);
            totals.1 += u64::from(part.profile.cost_units);
            totals.2 += u64::from(part.profile.risk_points);
        }
        if from != full.to || totals != (u64::from(full.profile.travel_minutes),
            u64::from(full.profile.cost_units), u64::from(full.profile.risk_points)) {
            return Err("partial rail services change the released through profile".into());
        }
        self.service_members[parent_index].extend(indices.iter().copied());
        for index in indices { self.service_parents[index] = parent_index; }
        Ok(())
    }

    /// Newly admitted intermediate stops are known extensions of an existing
    /// railway, not evidence that an older save had a separate market account.
    pub(crate) fn admitted_rail_stops(&self) -> impl Iterator<Item = &str> {
        self.segments.iter().enumerate().filter_map(|(index, part)| {
            let parent = self.service_parents[index];
            (parent != index && part.to != self.segments[parent].to).then_some(part.to.as_str())
        })
    }

    pub(super) fn service_group(&self, segment: &str) -> Option<&[usize]> {
        let &index = self.segment_ids.get(segment)?;
        Some(&self.service_members[self.service_parents[index]])
    }

    pub(super) fn service_id(&self, segment: &str) -> Option<&str> {
        let &index = self.segment_ids.get(segment)?;
        Some(&self.segments[self.service_parents[index]].id)
    }

    /// All parts are oriented in the parent's from -> to direction. Technology
    /// and directional seat/cargo shares belong to that service, not a new stop.
    pub(super) fn service_origin(&self, segment: &str, from: &str) -> Option<&str> {
        let &index = self.segment_ids.get(segment)?;
        let part = &self.segments[index];
        let parent = &self.segments[self.service_parents[index]];
        if part.from == from { Some(&parent.from) }
        else if part.bidirectional && part.to == from { Some(&parent.to) }
        else { None }
    }

    pub(super) fn service_origin_index(&self, segment: usize, from: usize) -> usize {
        let parent = self.service_parents[segment];
        if parent == segment { return from; }
        let origin = if self.segments[segment].from == self.nodes[from].id {
            &self.segments[parent].from
        } else { &self.segments[parent].to };
        self.node_ids[origin]
    }

    pub fn availability(&self, id: &str) -> Option<SegmentAvailability> {
        self.segment_ids
            .get(id)
            .map(|&index| self.availability[index])
    }

    pub fn restrictions(&self) -> impl Iterator<Item = (&str, SegmentAvailability)> {
        self.segments.iter().zip(&self.availability).enumerate().filter_map(|(index, (segment, &available))| {
            // One interruption belongs to the shared physical service. Parts
            // expose the same availability without publishing duplicate events.
            (self.service_parents[index] == index
                && (!available.open || available.capacity_units != segment.profile.capacity_units))
                .then_some((segment.id.as_str(), available))
        })
    }

    /// Availability belongs to one physical service, including both directions and admitted parts.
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
        let index = self.service_parents[index];
        let nominal = self.segments[index].profile.capacity_units;
        if current.capacity_units > nominal {
            return Err(format!("availability exceeds nominal capacity on {id}"));
        }
        if current.cause.is_some() && current.open && current.capacity_units == nominal {
            return Err(format!("interruption on unrestricted transport segment {id}"));
        }
        if self.service_members[index].iter().any(|&member| self.availability[member] != current) {
            self.availability_revision = self.availability_revision.wrapping_add(1);
            for &member in &self.service_members[index] {
                let previous = self.availability[member];
                self.availability[member] = current;
                self.cache.retain(|entry| !entry.affected(member, previous, current));
            }
        }
        Ok(())
    }
}
