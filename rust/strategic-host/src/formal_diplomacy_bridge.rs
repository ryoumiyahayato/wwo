//! Borrowed projections for trade and territory consumers. Decisions and treaty
//! withdrawals stay in their owning systems; polling this view writes no events.
use super::{navy, organization_diplomacy::{BilateralCrisis, Conflict, TreatyKind}, InitialWorld};
use crate::{diplomacy_v2::{CommercialTerms, Ledger}, transport::TransportMode};
use serde::Serialize;
use std::{collections::BTreeMap, io, sync::OnceLock};

/// The host clock and the international-instrument ledger are separate clocks.
/// A missing, stale or unmapped instrument ledger is unknown, not "no MFN".
#[derive(Debug, Clone, Copy, Serialize)]
pub struct BilateralStatus {
    pub day: i64,
    pub conflict: Conflict,
    pub conflict_changed_day: Option<i64>,
    pub crisis: Option<BilateralCrisis>,
    pub peace_mfn: bool,
    pub mutual_trade_agreement: bool,
    pub exporter_embargoes_importer: bool,
    pub importer_embargoes_exporter: bool,
    pub import_terms: Option<CommercialTerms>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SeaApproaches {
    pub unblockaded: usize,
    pub blockaded: usize,
}

impl SeaApproaches {
    /// None: no operational approach is registered, so no blockade conclusion follows.
    pub fn fully_blockaded(self) -> Option<bool> {
        (self.blockaded != 0 || self.unblockaded != 0).then_some(self.unblockaded == 0)
    }

    fn record(&mut self, permitted: bool) {
        if permitted { self.unblockaded += 1; } else { self.blockaded += 1; }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PortBlockadeStatus {
    pub inbound: SeaApproaches,
    pub outbound: SeaApproaches,
}

struct Approach<'a> {
    edge: &'a str,
    incoming: bool,
    outgoing: bool,
}

pub struct DiplomacyStatusBridge<'a> {
    world: &'a InitialWorld,
    instruments: Option<&'a Ledger>,
    approaches: OnceLock<BTreeMap<&'a str, Vec<Approach<'a>>>>,
}

impl InitialWorld {
    /// The host currently owns the opening instruments, not the optional V2
    /// bundle. Date a read-only copy from the present clock on each policy build.
    pub(super) fn opening_commercial_instruments(&self) -> Option<Ledger> {
        static OPENING: OnceLock<Option<Ledger>> = OnceLock::new();
        let mut ledger = OPENING.get_or_init(|| Ledger::opening().ok()).clone()?;
        ledger.advance_to(self.diplomatic_date()?).ok()?;
        Some(ledger)
    }

    fn diplomatic_date(&self) -> Option<u32> {
        let date = self.clock().current_date();
        let year = u32::try_from(date.year).ok().filter(|y| *y <= 9999)?;
        Some(year * 10_000 + date.month * 100 + date.day)
    }

    /// With a V2 bundle, pass its live treaties() ledger; no opening ledger is
    /// substituted when the world has advanced, or when a treaty was repudiated.
    pub fn diplomacy_status_bridge<'a>(&'a self, instruments: Option<&'a Ledger>)
        -> DiplomacyStatusBridge<'a>
    {
        let stamp = self.diplomatic_date();
        DiplomacyStatusBridge {
            world: self,
            instruments: instruments.filter(|ledger| Some(ledger.day()) == stamp),
            approaches: OnceLock::new(),
        }
    }
}

impl<'a> DiplomacyStatusBridge<'a> {
    fn polity_id(&self, government: &str) -> Option<&str> {
        self.world.political_organization(government)?.opening_polity_id.as_deref()?
            .strip_prefix("state:")
    }

    /// Orientation is shipment origin -> destination, not sorted treaty-party order.
    pub fn bilateral(&self, exporter: &str, importer: &str) -> Option<BilateralStatus> {
        let relation = self.world.bilateral_relation(exporter, importer)?;
        let mut import_terms = self.instruments.and_then(|ledger| Some(ledger.commercial_terms(
            self.polity_id(importer)?, self.polity_id(exporter)?)));
        let peace_mfn = relation.has_peace_mfn();
        if peace_mfn {
            let terms = import_terms.get_or_insert_with(CommercialTerms::default);
            terms.has_commercial_clause = true;
            terms.most_favoured_nation = true;
        }
        Some(BilateralStatus {
            day: self.world.clock().current_day(),
            conflict: relation.conflict,
            conflict_changed_day: relation.conflict_changed_day,
            crisis: relation.crisis,
            peace_mfn,
            mutual_trade_agreement: relation.treaty_index(TreatyKind::TradeAgreement, exporter).is_some(),
            exporter_embargoes_importer: self.world.trade_restrictions(exporter, importer)?.embargo,
            importer_embargoes_exporter: self.world.trade_restrictions(importer, exporter)?.embargo,
            import_terms,
        })
    }

    /// Actual installed shipping edges only. A diplomatic decree alone cannot close a port.
    /// An existing port with no registered usable edges has unknown access in that direction.
    pub fn port_for_government(&self, port_id: &str, government: &str)
        -> io::Result<Option<PortBlockadeStatus>>
    {
        if !self.world.diplomatic_actor(government) { return Ok(None); }
        let Some(port) = navy::catalogue()?.ports.get(port_id) else { return Ok(None); };
        let network = self.world.transport();
        let node = if port.transport_node_id.is_empty() {
            network.routing_node(&format!("place:{}", port.id))
        } else {
            network.routing_node(&port.transport_node_id)
        };
        let mut status = PortBlockadeStatus::default();
        let Some(node) = node else { return Ok(Some(status)); };
        let ports = self.approaches.get_or_init(|| {
            let mut ports: BTreeMap<&str, Vec<Approach<'_>>> = BTreeMap::new();
            for edge in network.segments().filter(|edge| edge.mode == TransportMode::Shipping) {
                if !network.availability(&edge.id).is_some_and(|a| a.open && a.capacity_units > 0) {
                    continue;
                }
                ports.entry(&edge.from).or_default().push(Approach {
                    edge: &edge.id, incoming: edge.bidirectional, outgoing: true,
                });
                ports.entry(&edge.to).or_default().push(Approach {
                    edge: &edge.id, incoming: true, outgoing: edge.bidirectional,
                });
            }
            ports
        });
        for approach in ports.get(node).into_iter().flatten() {
            let free = network.sea_access_for(government, approach.edge);
            if approach.incoming { status.inbound.record(free); }
            if approach.outgoing { status.outbound.record(free); }
        }
        Ok(Some(status))
    }
}
