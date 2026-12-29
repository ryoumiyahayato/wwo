//! Read-only projection of the active save. Deliberately lives under army::board:
//! no duplicated positions, model writes, new save fields or terrain generation.
use crate::{
    administrative::AdminState,
    military_grid::{MilitaryCell, BAND_LONGITUDE_DEGREES, GRID_EARTH_RADIUS_M},
    formal_bootstrap::{army::StrategicArmy, navy, InitialWorld, WorldLandBattle},
    land_battle::{formation_terrain, FormationTerrain, LandTeam},
};

impl StrategicArmy {
    pub fn staff_position(&self) -> [f64; 2] {
        self.point
    }
}

impl WorldLandBattle {
    /// Project only the saved deployment centre; grid internals stay private.
    pub fn staff_position(&self) -> Option<[f64; 2]> {
        self.cell().interior_point()
    }
}

/// Immutable view of the last published grid while a worker owns the world.
/// Keep the registry private. Only a single addressed point may resolve a
/// parcel-only cell. The bulk projection always omits those cells.
pub struct StaffSiteIndex {
    sites: std::sync::Arc<super::Sites>,
    revision: u64,
}

impl StaffSiteIndex {
    pub fn revision(&self) -> u64 { self.revision }

    pub fn topology(&self) -> crate::military_grid::GridTopology { self.sites.topology }

    pub fn cell_at(&self, point: [f64; 2]) -> Option<MilitaryCell> {
        self.sites.strategic_cell(point, 5)
    }

    /// Public strategic sites near a local chart. Reuse the cached 50 km
    /// district index, ordered by size, easting, northing and then band.
    pub fn staff_map_sites(&self, [lon, lat]: [f64; 2], radius_m: f64,
                           mut visit: impl FnMut(MilitaryCell)) {
        let sites = &self.sites;
        let radius = radius_m / GRID_EARTH_RADIUS_M;
        let phi = lat.to_radians();
        let half = BAND_LONGITUDE_DEGREES * 0.5;
        let longitude_span = if phi.abs() + radius >= std::f64::consts::FRAC_PI_2 {
            180.
        } else {
            (radius.sin() / phi.cos()).asin().to_degrees() + half
        };
        // Transverse northing differs from latitude by less than one
        // mother row, including the polar blend. Pad both ends.
        let row = |angle: f64| (angle * GRID_EARTH_RADIUS_M / 50_000.).floor() as i32;
        let first = row(phi - radius) - 1;
        let end = row(phi + radius) + 2;
        let columns = (half.to_radians() * GRID_EARTH_RADIUS_M / 50_000.).ceil() as i32;
        for east in -columns..columns {
            let bound = |north| MilitaryCell { size_km: 50, east, north, band: None };
            for (region, cells) in sites.districts.range(bound(first)..bound(end)) {
                let Some(band) = region.band else { continue; };
                let center = (f64::from(band.index()) + 0.5) * BAND_LONGITUDE_DEGREES - 180.;
                if ((center - lon + 180.).rem_euclid(360.) - 180.).abs() > longitude_span { continue; }
                for &cell in cells.keys() {
                    if sites.keys.contains(&cell) && !sites.parcel_only.contains(&cell) {
                        visit(cell);
                    }
                }
            }
        }
    }
}

impl InitialWorld {
    /// Called before a worker takes ownership. Never warm a cold military map.
    pub fn cached_staff_sites(&self) -> Option<StaffSiteIndex> {
        let sites = self.cached_map_sites()?;
        (sites.topology == self.military_grid_topology())
            .then_some(StaffSiteIndex { sites, revision: self.parcel_revision })
    }

    pub fn staff_map_sites(&self, center: [f64; 2], radius_m: f64,
                           visit: impl FnMut(MilitaryCell)) -> bool {
        let Some(sites) = self.map_sites() else { return false; };
        let view = StaffSiteIndex { sites, revision: self.parcel_revision };
        view.staff_map_sites(center, radius_m, visit);
        true
    }

    pub fn staff_deployed(&self, id: &str) -> bool {
        !self.army_unavailable_for_land(id)
    }
    /// Historical display slots are NOT district IDs. Use the resident formal district raster.
    pub fn staff_district(&self, point: [f64; 2]) -> Option<&AdminState> {
        self.administration()
            .get(self.administrative_opening.district_at(point)?)
    }

    /// Exclude exercises, completed encounters and contact data left over from another battle.
    pub fn staff_contact(&self) -> Option<&WorldLandBattle> {
        let b = self.land_battle_record()?;
        (b.battle.outcome.is_none()
            && (self.armies.contact_battle_id() == Some(b.id) || b.active_parties().is_some()))
        .then_some(b)
    }

    pub fn staff_force(&self, side: LandTeam) -> Option<&str> {
        let b = self.staff_contact()?;
        (self.armies.contact_battle_id() == Some(b.id))
            .then(|| self.battle_army_id(side))
            .flatten()
    }

    /// Return the spread of the existing terrain factors across live pieces, not
    /// an estimate from the strategic map. A not-yet-cached board has no reading.
    pub fn staff_terrain(&self, side: LandTeam) -> Option<([u64; 2], [u64; 2])> {
        let b = self.staff_contact()?;
        let cache = &self.armies.cache;
        let (region, objective, terrain) = cache.terrain.as_ref()?;
        if cache.revision != Some(self.parcel_revision)
            || *region != b.region
            || *objective != b.active_parties().map(|(_, _, _, p, d)| (p, d))
        {
            return None;
        }
        let factors = self
            .armies()
            .get(self.staff_force(side)?)?
            .formation_modifiers();
        let mut movement = [u64::MAX, 0];
        let mut power = [u64::MAX, 0];
        for unit in b
            .battle
            .units
            .iter()
            .filter(|u| u.team == side && u.health > 0)
        {
            let ground: FormationTerrain = formation_terrain(terrain, unit.position);
            let m = factors.mobility_bp(ground);
            let p = factors.firepower_bp(ground);
            movement = [movement[0].min(m), movement[1].max(m)];
            power = [power[0].min(p), power[1].max(p)];
        }
        (movement[0] != u64::MAX).then_some((movement, power))
    }

    /// The transport book, not a blockade order or a port's opening flag,
    /// determines whether that port's government is actually blocked.
    pub fn staff_blockades(&self) -> Vec<([f64; 2], [f64; 2])> {
        let network = self.transport();
        if !network.has_naval_restrictions() {
            return Vec::new();
        }
        let Ok(c) = navy::catalogue() else {
            return Vec::new();
        };
        let mut ports = std::collections::BTreeMap::new();
        for fleet in self.naval_fleets().values() {
            let (Some(target), navy::NavalStation::Sea { zone, .. }) =
                (&fleet.blockade_target, &fleet.station)
            else {
                continue;
            };
            if !self.naval_war(&fleet.government, target)
                || fleet.effective_power() == 0
                || self.sea_control(target, zone) != navy::SeaControl::EnemyControl
            {
                continue;
            }
            let Some(sea) = self.naval_zone_position(zone) else {
                continue;
            };
            for r in c
                .routes
                .values()
                .filter(|r| r.sea_zones.contains(zone) && !network.sea_access_for(target, &r.id))
            {
                for port in [&r.from_port_id, &r.to_port_id] {
                    let Some(point) = c.ports.get(port).and_then(|p| p.lon_lat) else {
                        continue;
                    };
                    if self.naval_port_government(port).as_ref() == Some(target) {
                        ports.entry(port).or_insert((point, sea));
                    }
                }
            }
        }
        ports.into_values().collect()
    }
}
