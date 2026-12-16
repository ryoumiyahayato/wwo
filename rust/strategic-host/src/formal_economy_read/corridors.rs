//! One projection per change to the live bookings or the military situation.
use super::InitialWorld;
use crate::{
    administrative::AdminStateTable, military_grid::MilitaryCell, transport::TransportNetwork,
};
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Weak},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CorridorLoad {
    pub moving_units: u64,
    pub detained_units: u64,
    pub war_zone: bool,
}

pub type CorridorLoads = BTreeMap<String, CorridorLoad>;

pub(crate) struct CorridorCache {
    states: Weak<AdminStateTable>,
    revision: (u64, u64, Option<u64>),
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
    pub fn map_freight_network(&self) -> io::Result<&TransportNetwork> {
        let net = self.transport();
        let contact = self.staff_contact();
        let revision = (
            self.freight_movement_revision(),
            net.availability_revision(),
            contact.map(|b| b.id),
        );
        let states = Arc::downgrade(self.administration());
        if net
            .corridor_cache
            .read()
            .unwrap()
            .as_ref()
            .is_some_and(|c| c.revision == revision && c.states.ptr_eq(&states))
        {
            return Ok(net);
        }

        let mut loads = CorridorLoads::new();
        let lots = self.freight_reservation_ids().map(|id| (id, false));
        for (id, held) in lots.chain(self.macro_economy.corridor_carriages()) {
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
        let cell = contact.map(|b| b.cell());
        let contested = |point| {
            self.staff_district(point).is_some_and(|d| d.contested)
                || cell.is_some_and(|c| MilitaryCell::at(point, c.size_km) == Some(c))
        };
        if !loads.is_empty() {
            let geometry = net.map_geometry()?;
            for (id, row) in &mut loads {
                let Some(edge) = net.segment(id) else {
                    continue;
                };
                row.war_zone = [&edge.from, &edge.to]
                    .into_iter()
                    .filter_map(|node| net.node_coordinates(node))
                    .any(contested)
                    || geometry
                        .tracks
                        .get(id)
                        .is_some_and(|track| track.globe_points().any(contested));
            }
        }
        *net.corridor_cache.write().unwrap() = Some(CorridorCache {
            states,
            revision,
            loads: Arc::new(loads),
        });
        Ok(net)
    }
}
