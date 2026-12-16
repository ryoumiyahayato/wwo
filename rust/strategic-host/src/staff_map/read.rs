//! Read-only projection of the active save. Deliberately lives under army::board:
//! no duplicated positions, model writes, new save fields or terrain generation.
use crate::{
    administrative::AdminState,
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

impl InitialWorld {
    /// Resolve the registered military organization before exposing a counter.
    /// The roster and issue records remain borrowed from the active world.
    pub fn staff_unit(&self, id: &str) -> Option<&StrategicArmy> {
        let a = self.armies().get(id)?;
        self.military_organization(&a.organization)?;
        (a.organization.as_str() == id && a.strength > 0 && self.staff_deployed(id)).then_some(a)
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
