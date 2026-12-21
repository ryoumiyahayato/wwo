//! Derived water access. Only explicit restrictions belong in the save.
use super::{NodeKind, SegmentAvailability, TransportMode, TransportNetwork};
use crate::l0_seasons::{navigation, Waterway};
use std::{collections::BTreeMap, io};

pub(super) struct WaterLink {
    water: Waterway,
    latitude: f64,
    other: Option<f64>,
    explicit: SegmentAvailability,
    seasonal_limit: u32,
}

impl WaterLink {
    pub(super) fn limit(&self, day: i64, nominal: u32) -> u32 {
        let capacity = |latitude| {
            let state = navigation(day, latitude, self.water);
            if state.navigable {
                state.capacity_bp
            } else {
                0
            }
        };
        // A single frozen terminal blocks both directions on this physical link.
        let mut bp = capacity(self.latitude);
        if let Some(other) = self.other {
            bp = bp.min(capacity(other));
        }
        (u64::from(nominal) * u64::from(bp) / 10_000) as u32
    }

    fn effective(&self) -> SegmentAvailability {
        SegmentAvailability {
            open: self.explicit.open && self.seasonal_limit > 0,
            capacity_units: self.explicit.capacity_units.min(self.seasonal_limit),
            cause: self.explicit.cause,
        }
    }

    pub(super) fn set_access(&mut self, access: SegmentAvailability) -> SegmentAvailability {
        self.explicit = access;
        self.effective()
    }
}

impl TransportNetwork {
    pub(crate) fn grain_ice_window(&self, station: usize, day: i64) -> crate::l0_seasons::reserve::Horizon {
        let links: Vec<_> = self.outgoing[station].iter().filter_map(|arc|
            self.waterways.get(&arc.segment).map(|link|
                (link,self.segments[arc.segment].profile.capacity_units))).collect();
        if links.is_empty() { return Default::default(); }
        crate::l0_seasons::reserve::horizon(day,
            |d| links.iter().any(|(link, capacity)| link.limit(d, *capacity) > 0), 45)
    }

    pub(super) fn bind_waterways(&mut self, rivers: &BTreeMap<String, u32>) -> io::Result<()> {
        let latitude = |node: &str| {
            self.node_coordinates(node).map(|p| p[1]).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("missing port coordinates: {node}"),
                )
            })
        };
        let mut links = BTreeMap::new();
        for (i, edge) in self.segments.iter().enumerate() {
            let (latitude, other) = match edge.mode {
                TransportMode::Shipping | TransportMode::InlandWaterway => {
                    (latitude(&edge.from)?, Some(latitude(&edge.to)?))
                }
                TransportMode::PortTransfer => {
                    let port = if self.nodes[self.node_ids[&edge.from]].kind == NodeKind::Port {
                        &edge.from
                    } else {
                        &edge.to
                    };
                    (latitude(port)?, None)
                }
                _ => continue,
            };
            let water = match rivers.get(&edge.id) {
                Some(&seasonality_bp) => Waterway::River { seasonality_bp },
                None => Waterway::Port,
            };
            links.insert(
                i,
                WaterLink {
                    water,
                    latitude,
                    other,
                    explicit: self.availability[i],
                    seasonal_limit: edge.profile.capacity_units,
                },
            );
        }
        self.waterways = links;
        Ok(())
    }

    pub(super) fn update_waterways(&mut self, day: i64) -> bool {
        let mut changed = false;
        for (&i, link) in &mut self.waterways {
            link.seasonal_limit = link.limit(day, self.segments[i].profile.capacity_units);
            let access = link.effective();
            if access != self.availability[i] {
                self.availability[i] = access;
                changed = true;
            }
        }
        if changed {
            self.availability_revision = self.availability_revision.wrapping_add(1);
            self.cache.clear();
        }
        changed
    }
}
