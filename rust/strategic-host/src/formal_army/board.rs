use super::*;
use crate::battlefield_terrain::{
    BattleWorldSite, BattlefieldTerrain, BuildingState, CityParcelId, GameGround, GameParcel,
    REGION_BOUNDS,
};
use std::sync::{Arc,RwLock};

#[path = "../staff_map/read.rs"]
mod staff_read;
pub use staff_read::StaffSiteIndex;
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
    topology: GridTopology,
    pub(super) supply: super::supply::SupplyNetwork,
    pub(super) supply_cells: BTreeMap<MilitaryCell, Option<AdminId>>,
    districts: BTreeMap<MilitaryCell, BTreeMap<MilitaryCell, Option<AdminId>>>,
    parcels: BTreeMap<MilitaryCell, Vec<(CityParcelId, [f64; 2], BuildingState)>>,
    keys: BTreeSet<MilitaryCell>,
    // A parcel can grant an order address without making it a public map feature.
    parcel_only: BTreeSet<MilitaryCell>,
    ports: BTreeSet<MilitaryCell>,
}

fn inside(point: MilitaryCell, container: MilitaryCell) -> bool {
    std::iter::successors(Some(point), |cell| cell.parent()).any(|cell| cell == container)
}

impl Sites {
    fn register(&mut self, point: [f64; 2], district: AdminId, key: bool) {
        self.register_site(point, district, key, false);
    }

    fn register_site(&mut self, point: [f64; 2], district: AdminId, key: bool, parcel: bool) {
        let Some(cell) = MilitaryCell::at_with_topology(point, 5, self.topology) else {
            return;
        };
        self.supply_cells.entry(cell).and_modify(|d| {
            if *d != Some(district) { *d = None; }
        }).or_insert(Some(district));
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
            let added = self.keys.insert(cell);
            if !parcel {
                self.parcel_only.remove(&cell);
            } else if added {
                self.parcel_only.insert(cell);
            }
        }
    }

    fn from_world(world: &InitialWorld) -> io::Result<Self> {
        let mut sites = Self { topology: world.military_grid_topology(), ..Self::default() };
        for (place, &district) in &world.administrative_opening.places {
            if let Some(point) = world.place_coordinates(place) {
                // A formal settlement is a strategic control point in the game.
                let settlement = world.sources.is_residential_place(world.transport.network(), place)
                    || world.organization_directory.office_seats.contains_key(place.as_str());
                sites.register(point, district, settlement);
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
            let Some(_) = occupied.get(&parcel) else {
                continue;
            };
            let Some(region) = world.world_military_cell_at(point, 50) else {
                continue;
            };
            if let Ok(district) = world.military_reserve_district(&parcel.city_id) {
                sites.register_site(point, district, true, true);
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
        let supply = super::supply::SupplyNetwork::new(world);
        // Take the locations from the same registered stations and port transfers
        // that actually supply troops. Ambiguous ownership stays non-capturable.
        for (cell, district, port) in supply.strategic_terminals(world) {
            if let Some(point) = cell.interior_point() {
                sites.register(point, district, true);
                if port { sites.ports.insert(cell); }
            }
        }
        sites.supply = supply;
        Ok(sites)
    }

    pub(in crate::formal_bootstrap) fn district_keys(&self, id: AdminId) -> BTreeSet<MilitaryCell> {
        self.keys.iter().copied().filter(|c|
            self.districts.get(&c.region()).and_then(|r| r.get(c)) == Some(&Some(id))
        ).collect()
    }

    /// The 5 km lanes used internally by transport are not strategic sites.
    pub(super) fn strategic_cell(&self, point: [f64; 2], requested: u8) -> Option<MilitaryCell> {
        if !matches!(requested, 5 | 25 | 50) { return None; }
        let cell = MilitaryCell::at_with_topology(point, requested, self.topology)?;
        if requested == 5 && !self.keys.contains(&cell) { cell.parent() } else { Some(cell) }
    }

    pub(super) fn port_at(&self, cell: MilitaryCell) -> bool {
        self.ports.iter().any(|&p| inside(p,cell))
    }

    #[cfg(test)]
    pub(super) fn objective(
        &self,
        cell: MilitaryCell,
        mut accepts: impl FnMut(AdminId) -> bool,
    ) -> Option<(MilitaryCell, AdminId)> {
        self.objective_at(cell,|_,district|accepts(district))
    }

    pub(super) fn objective_at(
        &self, cell:MilitaryCell, mut accepts:impl FnMut(MilitaryCell,AdminId)->bool,
    ) -> Option<(MilitaryCell,AdminId)> {
        self.districts
            .get(&cell.region())?
            .iter()
            .find_map(|(&point, &id)| {
                let id = id?;
                (self.keys.contains(&point) && inside(point, cell) && accepts(point,id))
                    .then_some((point, id))
            })
    }

    fn board(
        &self,
        region: MilitaryCell,
        saved_site: Option<(MilitaryCell, AdminId)>,
    ) -> io::Result<BattlefieldTerrain> {
        let topology = self.topology;
        // A local game grid. Streets use the same procedural town pattern in
        // every registered settlement; no survey, imagery or real buildings enter it.
        let width = WIDTH;
        let mut parcels = vec![GameParcel::default(); width * width];
        let mut districts = self.districts.get(&region).cloned().unwrap_or_default();
        if let Some((objective, id)) = saved_site {
            // Only legacy engagement addresses may be finer than a strategic key.
            if let Some(key) = objective.interior_point().and_then(|point| MilitaryCell::at_with_topology(point, 5, topology)) {
                districts.entry(key).or_insert(Some(id));
            }
        }
        // Street detail is generated only for the requested occupied site.
        // A regional inspection must not expand every settlement in the region.
        let selected = saved_site.and_then(|(c,_)| c.interior_point())
            .and_then(|p| MilitaryCell::at_with_topology(p, 5, topology));
        for cell in districts.keys().filter(|cell| Some(**cell) == selected && self.keys.contains(cell)) {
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
                    admin_id: MilitaryCell::at_with_topology(point, 5, topology)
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
    // View-only lazy index. Avoid rebuilding the city/rail registry on pointer motion.
    inspected: RwLock<Option<(u64,Arc<Sites>)>>,
    terrain: Option<(
        MilitaryCell,
        Option<(MilitaryCell, AdminId)>,
        Arc<BattlefieldTerrain>,
    )>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn military_district_keys(&mut self, id: AdminId) -> io::Result<BTreeSet<MilitaryCell>> {
        Ok(self.army_sites()?.district_keys(id))
    }

    /// Only these cells can be requested by the staff map. Internal march
    /// waypoints and legacy engagement addresses never grant street access.
    pub fn military_site_grid(&self, point: [f64;2], requested: u8) -> Option<MilitaryCell> {
        if requested != 5 {
            return matches!(requested,25|50).then(|| self.world_military_cell_at(point, requested)).flatten();
        }
        self.map_sites()?.strategic_cell(point, requested)
    }

    fn cached_map_sites(&self) -> Option<Arc<Sites>> {
        let cache = &self.armies.cache;
        if cache.revision == Some(self.parcel_revision) { return Some(Arc::clone(&cache.sites)); }
        if let Ok(read) = cache.inspected.read() {
            if let Some((rev,sites)) = &*read {
                if *rev == self.parcel_revision { return Some(Arc::clone(sites)); }
            }
        }
        None
    }

    fn map_sites(&self) -> Option<Arc<Sites>> {
        if let Some(sites) = self.cached_map_sites() { return Some(sites); }
        let sites = Arc::new(Sites::from_world(self).ok()?);
        if let Ok(mut write) = self.armies.cache.inspected.write() {
            *write = Some((self.parcel_revision, Arc::clone(&sites)));
        }
        Some(sites)
    }

    pub(super) fn army_sites(&mut self) -> io::Result<Arc<Sites>> {
        if self.armies.cache.revision != Some(self.parcel_revision) {
            self.armies.cache = BoardCache {
                revision: Some(self.parcel_revision),
                sites: Arc::new(Sites::from_world(self)?),
                inspected: Default::default(),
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

#[cfg(test)]
mod p75_grid {
    use super::*;

    #[test]
    fn p75_grid_empty_land_stops_at_25_and_keys_exclude_ambiguous_claims() {
        let mut s=Sites::default();
        let p=[10.1,48.1];
        let district=AdminId::from_pixel(531).unwrap();
        let five=MilitaryCell::at(p,5).unwrap();
        assert!(s.strategic_cell(p,1).is_none());
        assert_eq!(s.strategic_cell(p,5),five.parent());
        s.register(p,district,false);
        assert_eq!(s.strategic_cell(p,5),five.parent());
        s.register(p,district,true);
        assert_eq!(s.strategic_cell(p,5),Some(five));
        assert!(s.strategic_cell(p,1).is_none());
        assert_eq!(s.district_keys(district),[five].into());
        assert_eq!(s.objective_at(five,|cell,id|cell==five && id==district),Some((five,district)));
        s.register(p,AdminId::from_pixel(9671).unwrap(),true);
        assert!(s.district_keys(district).is_empty());
        assert!(s.objective(five,|_|true).is_none());
        assert!(!s.port_at(five));
        s.ports.insert(five);
        assert!(s.port_at(five.parent().unwrap()));
        assert!(!s.port_at(five.same_band_neighbors()[0].unwrap()));
    }
}
