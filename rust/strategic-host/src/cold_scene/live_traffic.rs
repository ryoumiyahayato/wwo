//! Display only. One symbol represents a band of occupied freight slots.
//! Cargo ownership, delivery times and capacity stay with the scheduler.
use super::{corridors::CorridorState, Camera, TransportNetwork};
use crate::overlay::Mesh;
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
            return Self::default();
        };
        let closed = !access.open || access.capacity_units == 0 || load.war_zone;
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
    #[cfg(test)]
    pub(super) fn with_loads(network: &'a TransportNetwork, loads: CorridorLoads) -> Self {
        Self {
            network,
            loads: Arc::new(loads),
        }
    }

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

/// Use the existing geographic tracks, including corridors without a safe
/// 3D placement window. No invented straight line over missing geometry.
pub(crate) fn mark_interruptions(
    net: &TransportNetwork,
    camera: &Camera,
    size: [u32; 2],
    mesh: &mut Mesh,
) -> std::io::Result<()> {
    let live = LiveTraffic::new(net);
    let mut marked = 0;
    let empty_closures = net.restrictions().filter_map(|(id, access)| {
        ((!access.open || access.capacity_units == 0) && !live.loads.contains_key(id)).then_some(id)
    });
    for edge in live.loads.keys().map(String::as_str).chain(empty_closures) {
        if !live.flow(edge).interrupted {
            continue;
        }
        let Some(track) = net.map_geometry()?.tracks.get(edge) else {
            continue;
        };
        let anchor = track
            .globe_points()
            .filter_map(|p| camera.project(p, size))
            .find(|&[x, y]| {
                x >= 6. && y >= 6. && x + 6. < size[0] as f64 && y + 6. < size[1] as f64
            });
        let Some([x, y]) = anchor.map(|p| p.map(|n| n as f32)) else {
            continue;
        };
        for s in [-4., 4.] {
            mesh.line([x - 4., y - s], [x + 4., y + s], 4., [49, 29, 24, 220]);
            mesh.line(
                [x - 4., y - s],
                [x + 4., y + s],
                2.,
                crate::freight_overlay::WARNING_RGBA,
            );
        }
        marked += 1;
        if marked == crate::freight_overlay::MAX_WARNING_SEGMENTS {
            break;
        }
    }
    Ok(())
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
                    war_zone: true,
                    ..load(100)
                },
                Some(open),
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
