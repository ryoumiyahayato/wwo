//! Paris district lamps are isolated works. Neither method imports metered
//! electricity or supplies a household. These estimates are not meter readings.
use crate::calendar::{date_at_day, year_start_day};

pub(crate) mod arcs;
pub(crate) mod batignolles;
pub(crate) mod carbon;
pub(crate) mod residential;

pub(crate) const CENTER: &str = "market:center:place:paris";
pub(crate) const LAMPS_PER_BLOCK: u32 = 32;
pub(crate) const SERVICE_HOURS: u32 = 95;
const NIGHTS: u64 = 28;
const GAS_COAL_KG: i64 = 1750;
const STEAM_COAL_KG: i64 = 2200;

#[derive(Clone)]
pub(crate) struct LampReceipt {
    pub day: i64,
    pub operating: bool,
    pub work: u32,
    pub wage: WageBill,
    pub lots: Vec<(&'static str, i64, i64)>,
}

/// Installed lights and the paid service term survive restore. Missing
/// settlement detail is unknown, including after ledger compaction.
pub struct ParisLightingService {
    pub electric: bool,
    pub installed_lamps: u32,
    pub served_lamps: u32,
    pub service_day: Option<i64>,
    pub payment_day: Option<i64>,
    pub work_hours: Option<u32>,
    pub wage_centimes: Option<i64>,
    pub exact_wage_centimes: Option<f64>,
    pub rounding_centimes: Option<f64>,
    pub coal_centimes: Option<i64>,
    pub coke_centimes: Option<i64>,
    pub coal_kg: Option<i64>,
    pub coke_kg: Option<i64>,
    pub dark_minutes: u32,
    pub gas_minutes_per_lamp: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) struct WageBill {
    pub exact_centimes: f64,
    pub paid_centimes: i64,
}

/// The same seven-day industry sample as the existing sector rate. Keep
/// both totals until the full order is priced. No hourly minimum or advance.
pub(crate) fn wage_bill((cents, hours): (i128, f64), work: u32) -> Option<WageBill> {
    if cents <= 0 || !hours.is_finite() || hours <= 0. || work == 0 { return None; }
    let exact = cents as f64 * f64::from(work) / hours;
    if !exact.is_finite() || exact <= 0. || exact.ceil() > crate::formal_ledger::MAX_AMOUNT as f64 {
        return None;
    }
    Some(WageBill { exact_centimes: exact, paid_centimes: exact.ceil() as i64 })
}

/// Whole kilograms on a single purchase. The 1900 Clichy gasworks notice
/// gives 15 kg of heating coke per 100 kg distilled. There is no credited
/// by-product or opening supply of retained coke in the district works.
pub(crate) fn fuel(blocks: u8, electric: bool) -> Vec<(&'static str, i64)> {
    let n = i64::from(blocks);
    if electric { return vec![("coal", STEAM_COAL_KG * n)]; }
    let coal = GAS_COAL_KG * n;
    vec![("coal", coal), ("coke", (coal * 15 + 99) / 100)]
}

// Local solar time in Paris. Round the end of evening civil twilight up
// and the next morning's start down. Use each date's own declination.
pub(crate) fn twilight(day: i64, evening: bool) -> u32 {
    let year = date_at_day(day).0;
    let ordinal = day + year_start_day(1900) - year_start_day(year) + 1;
    let angle = (360. * (ordinal as f64 - 81.) / 365.).to_radians();
    let declination = (23.44 * angle.sin()).to_radians();
    let latitude = 48.86_f64.to_radians();
    let equation = 9.87 * (2. * angle).sin() - 7.53 * angle.cos() - 1.5 * angle.sin();
    let cosine = ((-6_f64).to_radians().sin() - latitude.sin() * declination.sin())
        / (latitude.cos() * declination.cos());
    let offset = 4. * cosine.acos().to_degrees();
    let noon = 720. - equation;
    if evening { (noon + offset).ceil() as u32 } else { (noon - offset).floor() as u32 }
}

pub(crate) fn dark_minutes(day: i64) -> u32 {
    1440 - twilight(day, true) + twilight(day + 1, false)
}

/// Equal fuel allowance for each night. The works notice reports 100M m³
/// per 320,000 t on average. Use 312.5 L/kg at the retort and the 140 L/h
/// reference burner still being replaced in 1900. No inferred line losses.
pub(crate) fn gas_minutes(coal_kg: u64, coke_kg: u64, lamps: u32, dark: u32) -> u32 {
    if lamps == 0 { return 0; }
    let charge = u128::from(coal_kg).min(u128::from(coke_kg) * 100 / 15);
    let minutes = charge * 625 * 60 / (2 * 140 * u128::from(lamps) * u128::from(NIGHTS));
    minutes.min(u128::from(dark)) as u32
}
