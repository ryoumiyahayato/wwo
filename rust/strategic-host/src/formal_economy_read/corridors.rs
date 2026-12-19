//! Read-only transport projection for the resident map. Rebuild on freight or access changes.
use super::InitialWorld;
use crate::transport::TransportNetwork;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CorridorLoad {
    pub moving_units: u64,
    pub detained_units: u64,
}

pub type CorridorLoads = BTreeMap<String, CorridorLoad>;

pub(crate) struct CorridorCache {
    revision: (u64, u64),
    loads: Arc<CorridorLoads>,
}

impl TransportNetwork {
    pub fn corridor_loads(&self) -> Arc<CorridorLoads> {
        self.corridor_cache
            .read()
            .unwrap()
            .as_ref()
            .map(|cache| Arc::clone(&cache.loads))
            .unwrap_or_default()
    }
}

impl InitialWorld {
    /// The cold scene receives only the network. Publish the projection on that
    /// world's network so different sessions cannot share stale cargo.
    pub fn map_freight_network(&self) -> &TransportNetwork {
        let net = self.transport();
        let revision = (
            self.freight_movement_revision(),
            net.availability_revision(),
        );
        if net
            .corridor_cache
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|c| c.revision == revision)
        {
            return net;
        }

        let mut loads = CorridorLoads::new();
        let lots = self.freight_reservation_ids().map(|id| (id, false));
        let shipments = self.macro_economy.shipments().iter().filter_map(|row| {
            let c = row.carriage.as_ref()?;
            Some((c.reservation, c.held))
        });
        for (id, held) in lots.chain(shipments) {
            let Some((leg, units, interrupted)) = self.transport.freight_leg(id) else {
                continue;
            };
            let row = loads.entry(leg.segment_id.clone()).or_default();
            if held || interrupted {
                row.detained_units += u64::from(units);
            } else {
                row.moving_units += u64::from(units);
            }
        }
        *net.corridor_cache.write().unwrap() = Some(CorridorCache {
            revision,
            loads: Arc::new(loads),
        });
        net
    }
}
