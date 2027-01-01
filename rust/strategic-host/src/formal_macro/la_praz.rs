//! One captive SEMF trial. Neither a grid connection nor a stock of energy.
use super::MacroEconomy;
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_enterprise::IndustrialPlant,
    formal_ledger::{Ledger, SOURCE},
    l0_seasons::{CropDay, Shock},
};
use std::io;

pub(crate) const FIRM: &str = "firm:semf_la_praz";
pub(crate) const OPERATOR: &str = "organization:semf_la_praz";
pub(crate) const ACCOUNT: &str = "account:semf_la_praz";
pub(crate) const SITE: &str = "site:semf_la_praz";
pub(crate) const POOL: &str = "administrative_region:france_arrondissement_733";
pub(crate) const FIELD: u16 = 291;

// 1900 Congrès de l'acétylène, pp. 101–103, CNAM 8XAE483/0106.
// The 75 m head drove 14 turbines. Allow one share of the reported
// low flow of 10 m³/s. Do not add the other fall on the same river.
const FLOW_L_S: i64 = 10_000 / 14;
const WATER_J_L: i64 = 75 * 98 / 10;
// Scenario, not measured at La Praz. Turbine at the low end of the
// 1900 jury report (8XAE568.2), dynamo at Guy's 87%. The 500 metric hp
// shaft rating is a ceiling from the 1902 visit (La Houille Blanche,
// p.167), not a claim that all sixteen later sets were present in 1900.
const SHAFT_J_L: i64 = WATER_J_L * 80 / 100;
const SHAFT_W: i64 = 500 * 735;
const TRIAL_KWH: i64 = 309;
const WATCH_POSTS: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    Site, Authority, NoOrder, AlreadyWorked, NoWater, Window, Crew, Upkeep, Cash, ReceiptRoom,
}

/// Uncommitted flow at the original intake throughout this shift. Neither
/// the historical minimum nor a district crop index grants this allocation.
#[derive(Clone, Copy)]
pub(crate) struct Intake {
    pub district: u16,
    pub minute: i64,
    pub free_litres_per_second: i64,
}

/// Construct only from the original plant and a fully checked, staged
/// electrolysis order. Materials exclude electricity. Wage ticks are
/// milli-centimes/hour times minutes, before rounding either department.
pub(crate) struct Trial<'a> {
    pub plant: &'a IndustrialPlant,
    pub operator: &'a str,
    pub center: &'a str,
    pub minute: i64,
    pub authorized: bool,
    pub weather: Option<CropDay>,
    pub intake: Option<Intake>,
    // The same work order must post cell and watch attendance together
    // to accrue_shop_work. No second machine-wear invoice here.
    pub maintenance_authorized: bool,
    pub window_minutes: i64,
    pub wage_bp: u16,
    pub required_kwh: i64,
    pub process_posts: i64,
    pub process_minutes: i64,
    pub process_wage_ticks: i64,
    pub materials: i64,
    pub protected_cash: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Charge {
    pub minute: i64,
    pub run_minutes: i64,
    pub net_capacity_w: i64,
    pub passed_litres: i64,
    pub generated_wh: i64,
    pub cell_wh: i64,
    pub watch_wage_ticks: i64,
    pub total_posts: i64,
    pub total_person_minutes: i64,
    pub materials: i64,
    pub total_wages: i64,
}

// No positive energy balance survives the order. A second pass also
// checks the actual shift receipt, independently of this transient meter.
#[derive(Clone, Default)]
pub(crate) struct WorksMeter {
    pub last: Option<Charge>,
}

impl WorksMeter {
    pub(crate) fn quote(&self, economy: &MacroEconomy, ledger: &Ledger,
        job: &Trial<'_>, adults: i64, hours: f64) -> Result<Charge, Block> {
        let plant = job.plant;
        if plant.firm() != FIRM || plant.site() != SITE || plant.account() != ACCOUNT
            || plant.district_id.index() != FIELD || plant.district != POOL || plant.labor_pool != POOL
            || plant.polity != "country_fra" || job.minute <= 0 || job.minute % MINUTES_PER_DAY != 0
            || economy.local.get(job.center).is_none_or(|node| node.unit != plant.polity)
            || ledger.default_account(FIRM).is_none_or(|a| a.account_id != ACCOUNT) {
            return Err(Block::Site);
        }
        if !job.authorized || job.operator != OPERATOR || plant.organization() != OPERATOR {
            return Err(Block::Authority);
        }
        if job.required_kwh != TRIAL_KWH || job.materials < 0 || job.protected_cash < 0
            || job.process_wage_ticks <= 0 || job.process_posts <= 0 || job.process_minutes != 180 {
            return Err(Block::NoOrder);
        }
        if self.last.as_ref().is_some_and(|r| r.minute >= job.minute)
            || ledger.has_payment_batch(&format!("factory-own:{SITE}:{}", job.minute))
            || ledger.payment_minute(&format!("private-wage:{SITE}:{}", job.minute)).is_some() {
            return Err(Block::AlreadyWorked);
        }
        if !job.maintenance_authorized { return Err(Block::Upkeep); }
        if job.weather.is_none_or(|w| w.shock != Shock::None || w.severe_loss) {
            return Err(Block::NoWater);
        }
        let flow = job.intake.filter(|w| w.district == FIELD && w.minute == job.minute
            && w.free_litres_per_second > 0).ok_or(Block::NoWater)?
            .free_litres_per_second.min(FLOW_L_S);
        let cell_wh = job.required_kwh * 1000;
        let shaft_w = SHAFT_W.min(flow * SHAFT_J_L);
        let net_w = shaft_w * 87 / 100;
        let run_minutes = (cell_wh * 60 + net_w - 1) / net_w;
        let per_litre = SHAFT_J_L * 87;
        let passed_litres = (cell_wh * 3600 * 100 + per_litre - 1) / per_litre;
        if passed_litres > flow * run_minutes * 60 || run_minutes > 480 { return Err(Block::NoWater); }
        if !(run_minutes..=480).contains(&job.window_minutes)
            || job.process_posts.checked_mul(job.window_minutes).is_none_or(|n| n < job.process_minutes) {
            return Err(Block::Window);
        }
        // One engineer and one skilled attendant for the entire run.
        // Proxy for a single set, not the reported carbide-shop workforce.
        let total_posts = job.process_posts.checked_add(WATCH_POSTS).ok_or(Block::Crew)?;
        let total_person_minutes = job.process_minutes + run_minutes * WATCH_POSTS;
        if adults < total_posts || !hours.is_finite() || hours * 60. < total_person_minutes as f64
            || job.wage_bp == 0 { return Err(Block::Crew); }
        let rates = economy.pm_wages(job.center, "thermal_power", job.wage_bp);
        let hourly = i64::from(rates("skilled_worker", Some("engineering")).ok_or(Block::Crew)?)
            + i64::from(rates("skilled_worker", None).ok_or(Block::Crew)?);
        let watch_wage_ticks = hourly * run_minutes;
        let total_wages = job.process_wage_ticks.checked_add(watch_wage_ticks)
            .and_then(|v| v.checked_add(59_999)).ok_or(Block::Cash)? / 60_000;
        if job.materials.checked_add(total_wages).and_then(|v|v.checked_add(job.protected_cash))
            .is_none_or(|v| v > ledger.operating_cash(ACCOUNT, FIRM)) { return Err(Block::Cash); }
        let workers = format!("account:cohort:producers:{}:0", job.center);
        if ledger.room_for_receipt(&workers).is_none_or(|room| room < total_wages)
            || job.materials > 0 && ledger.room_for_receipt(SOURCE).is_none_or(|room| room < job.materials) {
            return Err(Block::ReceiptRoom);
        }
        // Throttle the last minute to the load. There is no evidence for
        // a separately billed transmission leg inside the works.
        Ok(Charge { minute: job.minute, run_minutes, net_capacity_w: net_w, passed_litres, generated_wh: cell_wh,
            cell_wh, watch_wage_ticks, total_posts, total_person_minutes,
            materials: job.materials, total_wages })
    }

    /// Caller prepares physical withdrawals and the output lot on a working
    /// copy. Only an infallible swap may follow the single joint payment.
    pub(crate) fn settle(&mut self, economy: &mut MacroEconomy, ledger: &mut Ledger,
        job: &Trial<'_>, adults: &mut i64, hours: &mut f64,
        commit_lot: impl FnOnce(&mut MacroEconomy, &Charge)) -> io::Result<Result<(), Block>> {
        let bill = match self.quote(economy, ledger, job, *adults, *hours) {
            Ok(bill) => bill,
            Err(block) => return Ok(Err(block)),
        };
        economy.local.get_mut(job.center).expect("quoted SEMF center")
            .fund_owner_wages(ledger, job.center, job.minute, ACCOUNT, FIRM, SITE,
                bill.materials, bill.total_wages)?;
        *adults -= bill.total_posts;
        *hours -= bill.total_person_minutes as f64 / 60.;
        commit_lot(economy, &bill);
        self.last = Some(bill);
        Ok(Ok(()))
    }
}
