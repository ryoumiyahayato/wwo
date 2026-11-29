use crate::{administrative::AdminId, formal_clock::ClockSnapshot};
use serde::{Deserialize, Serialize};
use std::{fs, io::{self, Read}, path::Path};

pub const REGION_ID: &str = "training:cedar-rivergate-ridgevale:50km";
pub const REGION_BOUNDS: [f64; 4] = [-22_500., -22_500., 27_500., 27_500.];
pub const RIDGEVALE_BOUNDS: [f64; 4] = [-2_500., -2_500., 2_500., 2_500.];

#[derive(Deserialize)]
struct RegionManifest {
    schema: String,
    training_only: bool,
    bounds: [f64; 4],
    native_ridgevale_bounds: [f64; 4],
}

pub struct BattlefieldTerrain {
    region: HeightGrid,
    ridgevale: Option<HeightGrid>,
    game_parcels: Option<Vec<GameParcel>>,
    world_sites: Option<Box<dyn Fn([f64; 2]) -> BattleWorldSite + Send + Sync>>,
}

/// The city plan's stable city and parcel identifiers.
#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CityParcelId {
    pub city_id: String,
    pub parcel_id: [i32; 2],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CityParcelBattleEvent {
    pub parcel: CityParcelId,
    pub at: ClockSnapshot,
    pub building: BuildingState,
}

#[derive(Default)]
pub struct BattleWorldSite {
    pub admin_id: Option<AdminId>,
    pub building_parcel: Option<CityParcelId>,
}

/// Saved gameplay properties of a generated local cell. Its address is relative to the game board.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub struct GameParcel {
    pub ground: GameGround,
    pub building: BuildingState,
    pub elevation_dm: i16,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub enum GameGround { #[default] Open, Street, Water }

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub enum BuildingState { #[default] Vacant, Standing, Damaged, Cleared }

impl GameParcel {
    pub fn passable(self) -> bool {
        self.ground != GameGround::Water && self.building != BuildingState::Standing
    }

    pub fn provides_cover(self) -> bool {
        self.ground != GameGround::Water && matches!(self.building, BuildingState::Standing | BuildingState::Damaged)
    }
}

struct HeightGrid {
    width: usize,
    origin_m: f64,
    spacing_m: u32,
    heights: Vec<f32>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct HeightSample {
    pub height_m: f64,
    pub spacing_m: u32,
}

impl BattlefieldTerrain {
    pub fn open(root: &Path) -> io::Result<Self> {
        let region_root = root.join("continuous/assets");
        let manifest: RegionManifest = serde_json::from_reader(fs::File::open(region_root.join("region.json"))?)?;
        if manifest.schema != "continuous-training-region-v1" || !manifest.training_only
            || manifest.bounds != REGION_BOUNDS || manifest.native_ridgevale_bounds != RIDGEVALE_BOUNDS
        {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported training terrain manifest"));
        }
        let region = HeightGrid::open(&region_root.join("height_50m.f32"), 1001, REGION_BOUNDS[0], 50)?;
        let ridgevale_path = root.join("ridgevale/assets/height_4m.f32");
        let ridgevale = match HeightGrid::open(&ridgevale_path, 1251, RIDGEVALE_BOUNDS[0], 4) {
            Ok(grid) => Some(grid),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(Self { region, ridgevale, game_parcels: None, world_sites: None })
    }

    /// Build the local board from the game world's generated parcels, including their current buildings.
    pub fn from_game_parcels(spacing_m: u32, parcels: Vec<GameParcel>) -> io::Result<Self> {
        let span = (REGION_BOUNDS[2] - REGION_BOUNDS[0]) as u32;
        if spacing_m == 0 || span % spacing_m != 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid game parcel spacing"));
        }
        let width = (span / spacing_m + 1) as usize;
        if width.checked_mul(width) != Some(parcels.len()) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid game parcel count"));
        }
        let heights = parcels.iter().map(|parcel| f32::from(parcel.elevation_dm) / 10.).collect();
        Ok(Self {
            region: HeightGrid { width, origin_m: REGION_BOUNDS[0], spacing_m, heights },
            ridgevale: None,
            game_parcels: Some(parcels),
            world_sites: None,
        })
    }

    /// Bind the official land and city plan indexes for this board. The
    /// lookup takes WGS84 coordinates and returns IDs for the land at that point.
    pub fn with_world_sites(
        mut self, lookup: impl Fn([f64; 2]) -> BattleWorldSite + Send + Sync + 'static,
    ) -> Self {
        self.world_sites = Some(Box::new(lookup));
        self
    }

    pub(crate) fn world_site_at(&self, lon_lat: [f64; 2]) -> Option<BattleWorldSite> {
        Some(self.world_sites.as_ref()?(lon_lat))
    }

    pub(crate) fn has_world_sites(&self) -> bool { self.world_sites.is_some() }

    pub fn game_parcels(&self) -> Option<(u32, &[GameParcel])> {
        self.game_parcels.as_deref().map(|parcels| (self.region.width as u32, parcels))
    }

    pub fn parcel_at(&self, x_m: f64, z_m: f64) -> Option<GameParcel> {
        let [x, z] = self.region.grid_position(x_m, z_m)?;
        // The original fictional training board has an open floor throughout its grid.
        let Some(parcels) = self.game_parcels.as_ref() else { return Some(GameParcel::default()); };
        parcels.get(z.round() as usize * self.region.width + x.round() as usize).copied()
    }

    pub fn is_passable(&self, x_m: f64, z_m: f64) -> bool {
        self.parcel_at(x_m, z_m).is_some_and(GameParcel::passable)
    }

    pub fn sample(&self, x_m: f64, z_m: f64) -> Option<HeightSample> {
        self.ridgevale.as_ref().and_then(|grid| grid.sample(x_m, z_m))
            .or_else(|| self.region.sample(x_m, z_m))
    }

    pub fn sample_region(&self, x_m: f64, z_m: f64) -> Option<HeightSample> {
        self.region.sample(x_m, z_m)
    }
}

impl HeightGrid {
    fn open(path: &Path, width: usize, origin_m: f64, spacing_m: u32) -> io::Result<Self> {
        let expected = width * width * size_of::<f32>();
        let mut bytes = Vec::with_capacity(expected);
        fs::File::open(path)?.take(expected as u64 + 1).read_to_end(&mut bytes)?;
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, format!("invalid height grid: {}", path.display()));
        if bytes.len() != expected {
            return Err(invalid());
        }
        let heights: Vec<_> = bytes.chunks_exact(4).map(|sample| f32::from_le_bytes(sample.try_into().unwrap())).collect();
        if heights.iter().any(|height| !height.is_finite()) {
            return Err(invalid());
        }
        Ok(Self { width, origin_m, spacing_m, heights })
    }

    fn grid_position(&self, x_m: f64, z_m: f64) -> Option<[f64; 2]> {
        let spacing = f64::from(self.spacing_m);
        let edge_m = self.origin_m + (self.width - 1) as f64 * spacing;
        if ![x_m, z_m].into_iter().all(|value| (self.origin_m..=edge_m).contains(&value)) {
            return None;
        }
        Some([(x_m - self.origin_m) / spacing, (z_m - self.origin_m) / spacing])
    }

    fn sample(&self, x_m: f64, z_m: f64) -> Option<HeightSample> {
        let [fx, fz] = self.grid_position(x_m, z_m)?;
        let last = self.width - 1;
        let x = (fx.floor() as usize).min(last - 1);
        let z = (fz.floor() as usize).min(last - 1);
        let tx = fx - x as f64;
        let tz = fz - z as f64;
        let index = z * self.width + x;
        let a = f64::from(self.heights[index]);
        let b = f64::from(self.heights[index + 1]);
        let c = f64::from(self.heights[index + self.width]);
        let d = f64::from(self.heights[index + self.width + 1]);
        // Preserve the b–c triangle diagonal used by the original mesh and collider.
        let height_m = if tx + tz <= 1. {
            a + (b - a) * tx + (c - a) * tz
        } else {
            d + (c - d) * (1. - tx) + (b - d) * (1. - tz)
        };
        Some(HeightSample { height_m, spacing_m: self.spacing_m })
    }
}

#[cfg(test)]
mod parcel_tests {
    use super::*;

    #[test]
    fn local_cells_use_their_game_building_state() {
        let mut parcels = vec![GameParcel::default(); 4];
        parcels[1].building = BuildingState::Standing;
        parcels[2].building = BuildingState::Damaged;
        parcels[3].ground = GameGround::Water;
        let board = BattlefieldTerrain::from_game_parcels(50_000, parcels).unwrap();
        let [west, north, east, south] = REGION_BOUNDS;
        assert!(board.is_passable(west, north));
        assert!(!board.is_passable(east, north));
        assert!(board.parcel_at(east, north).unwrap().provides_cover());
        assert!(board.is_passable(west, south));
        assert!(board.parcel_at(west, south).unwrap().provides_cover());
        assert!(!board.is_passable(east, south));
        assert!(!board.parcel_at(east, south).unwrap().provides_cover());
        assert!(board.parcel_at(east + 1., south).is_none());
    }
}
