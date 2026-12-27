//! Read-only activity for a single, already placed model. The catalogue
//! anchor is recorded before the dry-ground correction used by placement.
use super::{Catalog, Geo, GpuMeshId};
use std::collections::BTreeMap;
use wwo_map_lab::{
    formal_bootstrap::InitialWorld,
    resource_layers::contract::{MineralSiteStatus, ViewerScope},
};

pub(super) enum Site {
    Mill(&'static str),
    Mine { id: String, anchor: Geo },
}

// Static material choices share the existing instance stream. Keep the
// explicitly located mill separate from industrial district architecture.
pub(super) fn materials(catalog: &Catalog) -> BTreeMap<GpuMeshId, f32> {
    catalog.0.iter().filter_map(|(&name, (asset, _))| {
        let finish = match name {
            "site_heavy_mill" => 1.,
            "site_coal_mine" => 2.,
            "site_oil_derrick" => 3.,
            "site_iron_quarry" => 4.,
            // Only 1..=4 participate in activity. These static finishes
            // are keyed by the actual mesh already chosen by placement.
            "site_sea_port" => 5.,
            "grain_elevator_1900" => 6.,
            "railhead_1900" => 7.,
            _ if name.ends_with("_railway_station") => 7.,
            "site_river_wharf" => 8.,
            "plantation_estate_1900" => 9.,
            "timber_sawmill_1900" => 10.,
            "village_east_asia" => 11.,
            "village_med_ottoman" => 12.,
            "village_west_europe" => 13.,
            "village_industrial_farm" => 14.,
            _ => return None,
        };
        Some((asset.id, finish))
    }).collect()
}

#[derive(Default)]
pub(super) struct Worksites {
    pub(super) plots: BTreeMap<usize, Site>,
    // Only publicly discovered mineral sites are cached. Mill permissions
    // may change without advancing the clock and are checked on every draw.
    minute: Option<(usize, i64)>,
    working: BTreeMap<String, Vec<(Geo, f32)>>,
}

impl Worksites {
    pub(super) fn activity(&mut self, index: usize, world: &InitialWorld, observer: bool) -> f32 {
        let Some(site) = self.plots.get(&index) else { return 0.; };
        let clock = world.clock();
        let day = clock.current_day();
        if day <= 0 || world.macro_economy().last_settlement_hour() != day * 24 {
            return 0.;
        }
        match site {
            Site::Mill(firm) => world.visible_mill_workload(firm, observer).unwrap_or(0.),
            Site::Mine { id, anchor } => {
                let key = (std::ptr::from_ref(world) as usize, clock.snapshot().total_minutes);
                if self.minute != Some(key) {
                    self.working.clear();
                    for row in world.mineral_site_live_states(&ViewerScope::Public) {
                        if row.discovered && matches!(row.status, MineralSiteStatus::Active)
                            && row.last_extraction_day == Some(day)
                            && row.extraction_today_milli.is_some_and(|amount| amount > 0)
                        {
                            self.working.entry(row.resource_id).or_default().push((
                                row.anchor, (row.extraction_rate_bp as f32 / 10_000.).min(1.),
                            ));
                        }
                    }
                    self.minute = Some(key);
                }
                // Calibrated district centres sometimes retain the directory
                // id but have a different anchor. They cannot light this plot.
                self.working.get(id).and_then(|sites| sites.iter()
                    .find(|(p, _)| p == anchor).map(|(_, load)| *load)).unwrap_or(0.)
            }
        }
    }
}
