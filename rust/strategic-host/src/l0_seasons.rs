//! Daily climate, independent of markets, ownership, rendering and wall time.
//! Coordinates are [longitude, latitude] in degrees. Day zero is 1900-01-01.
use crate::calendar::{date_at_day, month_length};

pub(crate) mod reserve;

const FULL: u32 = 10_000;
const WEATHER_SEED: u64 = 19_000_101;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CropPhase {
    Sowing,
    Growing,
    Harvest,
    Dormant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shock {
    None,
    Drought,
    Flood,
    Frost,
    WeakMonsoon,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CropDay {
    pub season: Season,
    pub phase: CropPhase,
    pub shock: Shock,
    /// Yield relative to a normal harvest of this crop cycle.
    pub yield_bp: u32,
    /// This season's contribution relative to the normal annual crop.
    pub season_output_bp: u32,
    /// Multiplier on the district's baseline daily crop limit. Can exceed 10,000.
    pub output_bp: u32,
    pub severe_loss: bool,
}

// Same civil-month offset and tropical boundary as local_season and the
// crop fields in globe.wgsl. Calendar months preserve opposite harvest dates.
fn local_month(month: u32, latitude: f64) -> u32 {
    if latitude < 0.0 {
        (month + 5) % 12 + 1
    } else {
        month
    }
}

fn season(month: u32) -> Season {
    match month {
        3..=5 => Season::Spring,
        6..=8 => Season::Summer,
        9..=11 => Season::Autumn,
        _ => Season::Winter,
    }
}

// The opening CRU grid encodes moisture and the first annual rainfall
// harmonic (January = positive real, July = negative real). Use the observed
// warm-season rain concentration, not a country label or latitude alone.
// Missing/weak observations do not qualify for this additional shock.
fn depends_on_monsoon([lon, lat]: [f64; 2], autumn: bool) -> bool {
    if lat.abs() > 35.0 || (lat >= 0.) != autumn { return false; }
    let [moisture, _, real, imag] = climate_cell([lon, lat]);
    // Project onto the July/August rainy season (January/February south).
    // A near-uniform rainfall year, arid site, or winter-wet coast is excluded.
    let phase = (2 * i32::from(real) - 255) * 97 + (2 * i32::from(imag) - 255) * 26;
    moisture >= 85 && (if autumn { -phase } else { phase }) >= 255 * 30
}

pub(crate) fn wet_road_month(point:[f64;2],day:i64)->bool {
    let [moisture,_,real,imag]=climate_cell(point);
    let angle=f64::from(date_at_day(day).1-1)*std::f64::consts::TAU/12.;
    let rain=(2.*f64::from(real)-255.)*angle.cos()+(2.*f64::from(imag)-255.)*angle.sin();
    moisture>=85 && rain>=255.*0.30
}

fn climate_cell([lon,lat]:[f64;2])->[u8;4] {
    static NORMALS: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
        let data = zstd::stream::decode_all(&include_bytes!(
            "../../../data/resource-geography/cru-cl-2.rgba.zst"
        )[..]).expect("invalid climate normals");
        assert_eq!(data.len(), 720 * 360 * 4);
        data
    });
    let x = (((lon + 180.) * 2.).floor() as i32).rem_euclid(720) as usize;
    let y = (((90. - lat) * 2.).floor() as i32).clamp(0, 359) as usize;
    let i = 4 * (y * 720 + x);
    [NORMALS[i], NORMALS[i+1], NORMALS[i+2], NORMALS[i+3]]
}

// Each five-degree cell and harvest has its own PCG32 sequence. No mutable
// stream crosses a district, a worker thread, or a save boundary.
fn weather([lon, lat]: [f64; 2], year: i64, autumn: bool) -> (Shock, u32) {
    let x = ((lon + 180.0) / 5.0).floor() as u64 % 72;
    let y = (((lat + 90.0) / 5.0).floor() as u64).min(35);
    let region = 72 * y + x;
    let crop = (year as u64).wrapping_mul(72 * 36).wrapping_add(region);
    let mut state = WEATHER_SEED
        .wrapping_add(crop.wrapping_mul(2))
        .wrapping_add(u64::from(autumn));
    let mut draw = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let bits = (((state >> 18) ^ state) >> 27) as u32;
        bits.rotate_right((state >> 59) as u32)
    };
    let shock = match draw() % FULL {
        0..700 => Shock::Drought,
        700..1300 => Shock::Flood,
        1300..1700 if lat.abs() >= 23.5 => Shock::Frost,
        1700..2200 if lat.abs() >= 50.0 => Shock::Frost,
        2200..3100 if depends_on_monsoon([lon, lat], autumn) => Shock::WeakMonsoon,
        _ => Shock::None,
    };
    let normal = 9200 + draw() % 1601;
    let retained = if shock == Shock::None {
        FULL
    } else {
        3000 + draw() % 5501
    };
    (shock, normal * retained / FULL)
}

pub(crate) fn harvest_month(month: u32, latitude: f64) -> bool {
    let local = local_month(month, latitude);
    matches!(season(local), Season::Autumn)
        || (latitude.abs() < 23.5 && matches!(season(local), Season::Spring))
}

/// Reconstruct a district's crop from its coordinates and the production day.
/// Tropical fields have two sow/grow/harvest cycles and no dormant quarter.
pub fn crop_day(day: i64, point: [f64; 2]) -> CropDay {
    let (year, month, date) = date_at_day(day);
    let local = local_month(month, point[1]);
    let season = season(local);
    let tropical = point[1].abs() < 23.5;
    let phase = match season {
        _ if harvest_month(month, point[1]) => CropPhase::Harvest,
        Season::Spring => CropPhase::Sowing,
        _ if tropical && matches!(local, 6 | 12) => CropPhase::Sowing,
        Season::Winter if !tropical => CropPhase::Dormant,
        _ => CropPhase::Growing,
    };
    // A southern or tropical December crop matures the following March.
    // The same shock persists from the growing period through settlement.
    let (shock, yield_bp) = match phase {
        CropPhase::Growing | CropPhase::Harvest => weather(
            point,
            year + i64::from(month == 12),
            (6..=11).contains(&month),
        ),
        _ => (Shock::None, FULL),
    };
    let (season_output_bp, output_bp) = if phase == CropPhase::Harvest {
        let share = if tropical { yield_bp / 2 } else { yield_bp };
        let year = year.rem_euclid(400) as i32;
        let days = 337 + month_length(year, 2);
        let start = if month < 6 { 3 } else { 9 };
        let length = |m| month_length(year, m);
        let count: u32 = (start..start + 3).map(length).sum();
        let index = (start..month).map(length).sum::<u32>() + date - 1;
        // Cumulative rounding conserves the entire seasonal allowance even
        // across 91/92-day quarters and leap years.
        let through = |n| n * days * share / count;
        (share, through(index + 1) - through(index))
    } else {
        (0, 0)
    };
    CropDay {
        season,
        phase,
        shock,
        yield_bp,
        season_output_bp,
        output_bp,
        severe_loss: phase == CropPhase::Harvest && yield_bp <= 5500,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Waterway {
    Port,
    River { seasonality_bp: u32 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Navigation {
    pub navigable: bool,
    pub capacity_bp: u32,
}

/// Monthly ice margin in tenths of a degree. Within the next five degrees
/// towards the pole, drifting ice progressively removes usable capacity.
pub fn navigation(day: i64, latitude: f64, water: Waterway) -> Navigation {
    const ICE_MARGIN: [u32; 12] = [570, 570, 600, 640, 700, 780, 860, 840, 770, 690, 620, 580];
    let (_, month, _) = date_at_day(day);
    let month = local_month(month, latitude);
    let margin = ICE_MARGIN[month as usize - 1];
    let inland = match water {
        Waterway::Port => 0,
        Waterway::River { seasonality_bp } => 70 + 60 * seasonality_bp.min(FULL) / FULL,
    };
    let latitude = (latitude.abs().min(90.0) * 10.0).round() as u32;
    let ice = (latitude + inland).saturating_sub(margin).min(50);
    let capacity_bp = FULL - ice * FULL / 50;
    Navigation {
        navigable: capacity_bp > 0,
        capacity_bp,
    }
}

#[cfg(test)]
mod tests;
