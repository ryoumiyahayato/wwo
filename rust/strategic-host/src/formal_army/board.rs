use super::*;
use crate::battlefield_terrain::{
    BattleWorldSite, BattlefieldTerrain, BuildingState, CityParcelId, GameGround, GameParcel,
    REGION_BOUNDS,
};
use std::sync::Arc;

#[path = "../staff_map/read.rs"]
mod staff_read;
#[path = "../staff_map/facts.rs"]
pub(super) mod facts;

const SPACING: u32 = 250;
const WIDTH: usize = 50_000 / SPACING as usize + 1;

fn parcel_index([x, z]: [f32; 2]) -> usize {
    let sample = |v: f32| ((f64::from(v) - REGION_BOUNDS[0]) / f64::from(SPACING)).round() as usize;
    sample(x).min(WIDTH - 1) + sample(z).min(WIDTH - 1) * WIDTH
}

// The political layer admits only registered game sites. A blank or ambiguous
// cell can host a field battle, but cannot transfer an administrative district.
#[derive(Default)]
pub(super) struct Sites {
    pub(super) supply: super::supply::SupplyNetwork,
    pub(super) supply_cells: BTreeMap<MilitaryCell, Option<AdminId>>,
    districts: BTreeMap<MilitaryCell, BTreeMap<MilitaryCell, Option<AdminId>>>,
    parcels: BTreeMap<MilitaryCell, Vec<(CityParcelId, [f64; 2], BuildingState)>>,
    keys: BTreeSet<MilitaryCell>,
}

fn inside(point: MilitaryCell, container: MilitaryCell) -> bool {
    std::iter::successors(Some(point), |cell| cell.parent()).any(|cell| cell == container)
}

impl Sites {
    fn register(&mut self, point: [f64; 2], district: AdminId, key: bool) {
        if let Some(local) = MilitaryCell::at(point, 5) {
            self.supply_cells.entry(local).and_modify(|d| {
                if *d != Some(district) { *d = None; }
            }).or_insert(Some(district));
        }
        let Some(cell) = MilitaryCell::at(point, 1) else {
            return;
        };
        let row = self
            .districts
            .entry(cell.region())
            .or_default()
            .entry(cell)
            .or_insert(Some(district));
        if *row != Some(district) {
            *row = None;
        }
        if key {
            self.keys.insert(cell);
        }
    }

    fn from_world(world: &InitialWorld) -> io::Result<Self> {
        let mut sites = Self::default();
        for (place, &district) in &world.administrative_opening.places {
            if let Some(point) = world.place_coordinates(place) {
                // A formal settlement is a strategic control point in the game.
                sites.register(point, district, world.can_reside_at(place));
            }
        }
        let mut occupied = BTreeMap::new();
        for row in world
            .construction_records()
            .filter(|p| p.phase().holds_parcel())
        {
            occupied.insert(&row.project.parcel, false);
        }
        for (_, row) in world
            .military_reserve_uses()
            .filter(|(_, r)| r.released.is_none())
        {
            occupied.insert(&row.parcel, true);
        }
        let cities = occupied.keys().map(|p| p.city_id.as_str()).collect();
        for (parcel, point) in super::super::enterprise_construction::allocated_reserve_points(
            &world.enterprise_opening.city_models,
            &cities,
        )? {
            let Some(&military) = occupied.get(&parcel) else {
                continue;
            };
            let Some(region) = MilitaryCell::at(point, 50) else {
                continue;
            };
            if let Ok(district) = world.military_reserve_district(&parcel.city_id) {
                sites.register(point, district, military);
            }
            let state = if world.city_parcel_is_damaged(&parcel) {
                BuildingState::Damaged
            } else {
                BuildingState::Standing
            };
            sites
                .parcels
                .entry(region)
                .or_default()
                .push((parcel, point, state));
        }
        sites.supply = super::supply::SupplyNetwork::new(world);
        Ok(sites)
    }

    pub(super) fn objective(
        &self,
        cell: MilitaryCell,
        mut accepts: impl FnMut(AdminId) -> bool,
    ) -> Option<(MilitaryCell, AdminId)> {
        self.districts
            .get(&cell.region())?
            .iter()
            .find_map(|(&point, &id)| {
                let id = id?;
                (self.keys.contains(&point) && inside(point, cell) && accepts(id))
                    .then_some((point, id))
            })
    }

    fn board(
        &self,
        region: MilitaryCell,
        saved_site: Option<(MilitaryCell, AdminId)>,
    ) -> io::Result<BattlefieldTerrain> {
        // A local game grid. Streets use the same procedural town pattern in
        // every registered settlement; no survey, imagery or real buildings enter it.
        let width = WIDTH;
        let mut parcels = vec![GameParcel::default(); width * width];
        let mut districts = self.districts.get(&region).cloned().unwrap_or_default();
        if let Some((objective, id)) = saved_site {
            districts.entry(objective).or_insert(Some(id));
        }
        for cell in districts.keys() {
            let Some(center) = cell.interior_point().and_then(|p| region.local_at(p)) else {
                continue;
            };
            let index = parcel_index(center);
            let (x, z) = (index % width, index / width);
            for i in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                parcels[z * width + i].ground = GameGround::Street;
            }
            for j in z.saturating_sub(1)..=(z + 1).min(width - 1) {
                parcels[j * width + x].ground = GameGround::Street;
            }
        }
        let mut buildings = BTreeMap::new();
        for (parcel, point, state) in self.parcels.get(&region).into_iter().flatten() {
            let Some(local) = region.local_at(*point) else {
                continue;
            };
            let index = parcel_index(local);
            parcels[index].building = *state;
            // Multiple parcels in one board sample have no unique damage recipient.
            buildings
                .entry(index)
                .and_modify(|id| *id = None)
                .or_insert_with(|| Some(parcel.clone()));
        }
        Ok(
            BattlefieldTerrain::from_game_parcels(SPACING, parcels)?.with_world_sites(
                move |point| BattleWorldSite {
                    admin_id: MilitaryCell::at(point, 1)
                        .and_then(|c| districts.get(&c).copied().flatten()),
                    building_parcel: region
                        .local_at(point)
                        .and_then(|local| buildings.get(&parcel_index(local))?.clone()),
                },
            ),
        )
    }
}

#[derive(Default)]
pub(super) struct BoardCache {
    revision: Option<u64>,
    sites: Arc<Sites>,
    terrain: Option<(
        MilitaryCell,
        Option<(MilitaryCell, AdminId)>,
        Arc<BattlefieldTerrain>,
    )>,
}

impl InitialWorld {
    pub(super) fn army_sites(&mut self) -> io::Result<Arc<Sites>> {
        if self.armies.cache.revision != Some(self.parcel_revision) {
            self.armies.cache = BoardCache {
                revision: Some(self.parcel_revision),
                sites: Arc::new(Sites::from_world(self)?),
                terrain: None,
            };
        }
        Ok(Arc::clone(&self.armies.cache.sites))
    }

    pub(in crate::formal_bootstrap) fn army_board(
        &mut self,
        region: MilitaryCell,
        objective: Option<(MilitaryCell, AdminId)>,
    ) -> io::Result<Arc<BattlefieldTerrain>> {
        let sites = self.army_sites()?;
        let terrain = &mut self.armies.cache.terrain;
        if let Some((saved_region, saved_objective, board)) = terrain {
            if *saved_region == region && *saved_objective == objective {
                return Ok(Arc::clone(board));
            }
        }
        let board = Arc::new(sites.board(region, objective)?);
        *terrain = Some((region, objective, Arc::clone(&board)));
        Ok(board)
    }
}
