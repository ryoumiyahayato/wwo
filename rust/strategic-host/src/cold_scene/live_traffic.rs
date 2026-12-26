//! Display only. One symbol represents a band of occupied freight slots.
//! Cargo ownership, delivery times and capacity stay with the scheduler.
use super::{corridors::CorridorState, TransportNetwork};
use std::sync::Arc;
use wwo_map_lab::{
    formal_bootstrap::economy_read::{CorridorLoad, CorridorLoads},
    transport::SegmentAvailability,
};

pub(super) const MAX_ACTORS: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Flow {
    pub(super) count: usize,
    pub(super) speed: f64,
    pub(super) interrupted: bool,
}

impl Flow {
    fn read(load: CorridorLoad, access: Option<SegmentAvailability>) -> Self {
        let Some(access) = access else {
            return Self {
                interrupted: true,
                ..Default::default()
            };
        };
        Self::from_slots(load, !access.open || access.capacity_units == 0)
    }

    fn from_slots(load: CorridorLoad, closed: bool) -> Self {
        // An embargo may affect only one owner. Never suppress another
        // owner's cargo still authorized and actually moving on this edge.
        let interrupted = closed || load.detained_units != 0;
        let (count, speed) = match if closed { 0 } else { load.moving_units } {
            0 => (0, 0.),
            1..=9 => (1, 0.65),
            10..=99 => (2, 0.85),
            _ => (MAX_ACTORS, 1.),
        };
        Self {
            count,
            speed,
            interrupted,
        }
    }
}

pub(super) struct LiveTraffic<'a> {
    network: &'a TransportNetwork,
    loads: Arc<CorridorLoads>,
}

impl<'a> LiveTraffic<'a> {
    /// Service illustrations use public availability only. The authorised
    /// overlay independently projects actual consignments at their own times.
    pub(super) fn scheduled(network: &'a TransportNetwork) -> Self {
        Self { network, loads: Arc::default() }
    }

    #[cfg(test)]
    pub(super) fn with_loads(network: &'a TransportNetwork, loads: CorridorLoads) -> Self {
        Self {
            network,
            loads: Arc::new(loads),
        }
    }

    #[cfg(test)]
    pub(super) fn new(network: &'a TransportNetwork) -> Self {
        Self {
            network,
            loads: network.corridor_loads(),
        }
    }
}

impl CorridorState for LiveTraffic<'_> {
    fn flow(&self, edge: &str) -> Flow {
        Flow::read(
            self.loads.get(edge).copied().unwrap_or_default(),
            self.network.availability(edge),
        )
    }
}

impl CorridorState for crate::thematic_map::Logistics {
    fn flow(&self, edge: &str) -> Flow {
        let Some((open, moving_units)) = self.traffic(edge) else {return Flow::default();};
        Flow::from_slots(CorridorLoad { moving_units, detained_units: 0 }, !open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p78_density_speed_and_interruption_follow_occupied_slots() {
        let open = SegmentAvailability {
            open: true,
            capacity_units: 200,
            cause: None,
        };
        let load = |moving_units| CorridorLoad {
            moving_units,
            ..Default::default()
        };
        let bands = [0, 1, 10, 100].map(|n| Flow::read(load(n), Some(open)));
        assert_eq!(bands.map(|f| f.count), [0, 1, 2, 3]);
        assert!(bands.windows(2).all(|pair| pair[0].speed < pair[1].speed));
        for blocked in [
            Flow::read(
                load(100),
                Some(SegmentAvailability {
                    open: false,
                    ..open
                }),
            ),
            Flow::read(
                CorridorLoad {
                    detained_units: 100,
                    ..Default::default()
                },
                Some(open),
            ),
        ] {
            assert!(blocked.interrupted);
            assert_eq!((blocked.count, blocked.speed), (0, 0.));
        }
        let mixed = Flow::read(
            CorridorLoad {
                detained_units: 20,
                ..load(1)
            },
            Some(open),
        );
        assert!(mixed.interrupted && mixed.count == 1);
    }
}
