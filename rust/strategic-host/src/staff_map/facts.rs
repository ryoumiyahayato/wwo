//! Read-only inspection. Unreserved market stock is never an issue receipt.
use super::{parcel_index, GameParcel, Sites};
use crate::{
    formal_bootstrap::{
        army::{ArmyOrdnance, ArmySupply},
        tactical_2d, InitialWorld,
    },
    formal_livelihood::STAPLES,
    land_battle::LandTeam,
    military_grid::MilitaryCell,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StaffReadings {
    /// Today's actual food issues / recorded demand. No route is distinct
    /// from a valid route that could supply zero food.
    pub field_rations_bp: Option<u16>,
    pub ration_path_missing: bool,
    /// Uncommitted food on the exact procurement routes / one day of staple needs.
    /// An availability ceiling, not an allocation, purchase or affordability claim.
    pub reachable_food_bp: Option<u16>,
    pub defending_objective: bool,
    pub fort_on_tile: bool,
    pub friendly_fort: Option<bool>,
    pub blocked_tile: bool,
    /// Terrain only, before integer rounding in the 2D solver. Never stacked with forts.
    pub cover_reduction_bp: Option<u16>,
}

fn coverage(stock: u128, need: u128) -> Option<u16> {
    (need > 0).then(|| (stock.min(need) * 10_000 / need) as u16)
}

fn issued(o: &ArmyOrdnance, day: i64) -> Option<u16> {
    if o.last_day != Some(day) {
        return None;
    }
    if let Some(r) = &o.rations {
        return if r.linked { coverage(r.issued_milli() as u128, r.required_milli as u128) } else { None };
    }
    // Read only explicit recorded issues in the older inventory-shaped contract;
    // industrial-only saves have no staple demand and remain unreported.
    let sum = |stores: &std::collections::BTreeMap<String, i64>| {
        STAPLES
            .iter()
            .filter_map(|&good| stores.get(good))
            .map(|&n| n.max(0) as u128)
            .sum()
    };
    coverage(sum(&o.field_stores_milli), sum(&o.last_demand_milli))
}

impl Sites {
    // Exactly the sample addressed by the 2D board at the centre of a 1 km
    // tile. Streets do not give cover. Do not count a building elsewhere in
    // the same province, or regenerate the 50 km terrain inside a draw pass.
    fn tile_ground(&self, cell: MilitaryCell) -> Option<GameParcel> {
        let region = cell.region();
        let index = parcel_index(region.local_at(cell.interior_point()?)?);
        let mut ground = GameParcel::default();
        for (_, point, state) in self.parcels.get(&region).into_iter().flatten() {
            if region.local_at(*point).map(parcel_index) == Some(index) {
                ground.building = *state;
            }
        }
        Some(ground)
    }
}

fn cover_reduction(ground: GameParcel) -> Option<u16> {
    // A standing building gives cover geometrically but cannot be entered by
    // the 2D solver. Do not award a bonus at an impassable objective.
    ground
        .passable()
        .then(|| (10_000 - 10_000 / tactical_2d::cover_divisor(ground)) as u16)
}

impl InitialWorld {
    pub fn staff_reading_revision(&self) -> (u64, u64, bool, bool) {
        (
            self.parcel_revision,
            self.macro_economy.stock_revision(),
            self.armies.cache.revision == Some(self.parcel_revision),
            self.administrative_markets_cached(),
        )
    }

    /// Map symbols are filtered for dated, active military forts by the view.
    /// Require the very same cell AND controlling district, not a name match.
    pub fn staff_readings<'a>(
        &self,
        id: &str,
        forts: impl Iterator<Item = (&'a str, [f64; 2])>,
    ) -> Option<StaffReadings> {
        let a = self.armies().get(id)?;
        if !self.staff_deployed(id) || a.strength == 0 {
            return None;
        }
        let mut result = StaffReadings {
            field_rations_bp: issued(&a.ordnance, self.clock.current_day()),
            ration_path_missing: a.ordnance.last_day == Some(self.clock.current_day())
                && a.ordnance.rations.as_ref().is_some_and(|r| !r.linked),
            ..Default::default()
        };
        let cache = &self.armies.cache;
        // A cold save can lack the transient board cache. Building a sites
        // index without occupied parcels is memory-only. Otherwise wait for
        // the simulation's authoritative cache rather than opening city files.
        let cold;
        let sites = if cache.revision == Some(self.parcel_revision) {
            Some(cache.sites.as_ref())
        } else if !self
            .military_reserve_uses()
            .any(|(_, r)| r.released.is_none())
            && !self
                .construction_records()
                .any(|p| p.phase().holds_parcel())
        {
            cold = Sites::from_world(self).ok();
            cold.as_ref()
        } else {
            None
        };
        if a.supply == ArmySupply::CutOff {
            result.reachable_food_bp = Some(0);
        } else if let Some(sites) = sites.filter(|_| self.administrative_markets_cached()) {
            let mut stock = 0u128;
            // procurement_sources already checks ownership, blockades and
            // connectivity, and de-duplicates local centres. Catalogue tonnes
            // become whole milli-units just as in procurement.
            for (_, center, _) in sites.procurement_sources(self, a) {
                for good in STAPLES {
                    if let Some(row) = self.macro_economy.local_good(&center, good) {
                        if row.inventory.is_finite() && row.inventory > 0. {
                            stock += (row.inventory * 1000.).floor() as u64 as u128;
                        }
                    }
                }
            }
            result.reachable_food_bp = coverage(
                stock,
                (u128::from(a.strength) + u128::from(a.condition.wounded))
                    * self.staple_weight_target() as u128,
            );
        }

        let target = self
            .staff_contact()
            .and_then(|b| b.active_parties())
            .and_then(|(_, owner, attacker, cell, district)| {
                let defender = match attacker {
                    LandTeam::Friendly => LandTeam::Opposing,
                    LandTeam::Opposing => LandTeam::Friendly,
                };
                (self.staff_force(defender) == Some(id) && a.government == owner)
                    .then_some((cell, district))
            });
        result.defending_objective = target.is_some();
        let (cell, district) = if let Some((cell, district)) = target {
            (cell, Some(district))
        } else {
            (MilitaryCell::at_with_topology(a.point, 1, self.military_grid_topology())?,
                self.deployed_district(a))
        };
        if let Some(ground) = sites.and_then(|s| s.tile_ground(cell)) {
            result.blocked_tile = !ground.passable();
            result.cover_reduction_bp = cover_reduction(ground);
        }
        let mut fort = Some(false);
        for (place, point) in forts.filter(|(_, p)| {
            // A bandless Lambert cell is not a geographic staff-grid tile.
            cell.band.is_some()
                && MilitaryCell::at_with_topology(*p, cell.size_km, cell.topology()) == Some(cell)
        }) {
            result.fort_on_tile = true;
            let registered = self
                .administrative_opening
                .district_at(point)
                .or_else(|| self.administrative_opening.places.get(place).copied());
            let Some((here, there)) = district.zip(registered) else {
                fort = None;
                continue;
            };
            if here != there {
                continue;
            }
            match self
                .administration()
                .get(here)
                .and_then(|state| state.controlling_government_org_id.as_deref())
            {
                Some(owner) if owner == a.government => {
                    fort = Some(true);
                    break;
                }
                Some(_) => {}
                None => fort = None,
            }
        }
        result.friendly_fort = fort;
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staff_cover_reads_the_same_tile_as_the_solver_not_the_entire_district() {
        use crate::battlefield_terrain::{BuildingState, CityParcelId};
        let cell = MilitaryCell::at([2., 46.], 1).unwrap();
        let point = cell.interior_point().unwrap();
        let region = cell.region();
        let [x, z] = region.local_at(point).unwrap().map(f64::from);
        let parcel = CityParcelId {
            city_id: "city".into(),
            parcel_id: [2, 1],
        };
        let mut sites = Sites::default();
        assert_eq!(sites.tile_ground(cell).and_then(cover_reduction), Some(0));
        for (state, expected) in [
            (BuildingState::Standing, None),
            (BuildingState::Damaged, Some(5000)),
            (BuildingState::Cleared, Some(0)),
        ] {
            sites
                .parcels
                .insert(region, vec![(parcel.clone(), point, state)]);
            let board = sites.board(region, None).unwrap();
            let tile = board.parcel_at(x, z).unwrap();
            assert_eq!(sites.tile_ground(cell), Some(tile));
            assert_eq!(cover_reduction(tile), expected);
            let neighbor = cell
                .same_band_neighbors()
                .into_iter()
                .flatten()
                .next()
                .unwrap();
            assert_eq!(
                sites.tile_ground(neighbor).and_then(cover_reduction),
                Some(0)
            );
        }
    }

    #[test]
    fn staff_ration_records_need_real_demand_and_current_unspent_stock() {
        // Synthetic input contract only: the current industrial issue schema
        // has no recorded staple lines and must not report them as issued.
        let mut o = ArmyOrdnance::default();
        o.last_day = Some(3);
        o.field_stores_milli.insert("coal".into(), 999);
        o.last_demand_milli.insert("coal".into(), 999);
        assert_eq!(issued(&o, 3), None);
        o.last_demand_milli.insert("rice".into(), 100);
        o.last_bought_milli.insert("rice".into(), 100);
        o.field_stores_milli.insert("rice".into(), 100);
        assert_eq!(issued(&o, 3), Some(10_000));
        o.field_stores_milli.insert("rice".into(), 23);
        assert_eq!(issued(&o, 3), Some(2_300));
        o.field_stores_milli.remove("rice");
        assert_eq!(issued(&o, 3), Some(0));
        assert_eq!(issued(&o, 4), None);
    }
}
