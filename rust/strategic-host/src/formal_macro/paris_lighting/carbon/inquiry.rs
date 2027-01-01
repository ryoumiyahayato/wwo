//! Nanterre, one missed operation on the single kiln. This is a same-day
//! indication to the Paris merchant, never an order on the treasury.
use super::{CarbonBook, Job, Ledger, MAX_AMOUNT, square::SquareLots};
use crate::formal_enterprise::IndustrialPlant;
use crate::formal_household::demand::precise_expense;
use crate::formal_macro::{LocalMarket, paris_lighting::CENTER};

/// Keep the full deliverable shift possible. Paid material inside the power
/// station can offset only its own need, never the carbon workshop's bill.
pub(crate) fn shelf_reserve(plant: &IndustrialPlant, good: &str, batches: i64) -> i64 {
    let gross = plant.inputs.get(good).copied().unwrap_or_default()
        .saturating_mul(batches);
    gross.saturating_sub(plant.remaining_material_milli(good).max(0)).max(0)
}

#[derive(Clone)]
pub(crate) struct Inquiry {
    owner: String,
    day: i64,
    square: bool,
    job: Job,
    wage: i64,
    missing: [i64; 2],
}

const FUELS: [&str; 2] = ["coal", "coke"];

fn missing(node: &LocalMarket, plant: &IndustrialPlant, job: Job, batches: i64) -> Option<[i64; 2]> {
    let mut short = [0; 2];
    for &(good, kg) in job.inputs() {
        let i = FUELS.iter().position(|&id| id == good)?;
        let stock = node.goods.get(good)?.inventory;
        if !stock.is_finite() || stock < 0. { return None; }
        let free = ((stock * 1000.).floor() as i64 - shelf_reserve(plant, good, batches)).max(0);
        short[i] = (kg - free).max(0);
    }
    short.iter().any(|&kg| kg > 0).then_some(short)
}

impl Inquiry {
    /// Called only after checking the actual district roster and work hours.
    /// The unpaid job still needs the whole input set at the current ask.
    pub(crate) fn missed(node: &LocalMarket, plant: &IndustrialPlant, ledger: &Ledger,
        market: &str, day: i64, square: bool, job: Job, wage: i64, room: i64, batches: i64) -> Option<Self> {
        let row = Self {
            owner: node.avenue_carbons.as_ref()?.owner.clone(), day, square, job, wage,
            missing: missing(node, plant, job, batches)?,
        };
        row.authorized(node, ledger, market, day, room)?;
        Some(row)
    }

    fn authorized(&self, node: &LocalMarket, ledger: &Ledger, market: &str,
        day: i64, discretionary: i64) -> Option<()> {
        let city: &CarbonBook = node.avenue_carbons.as_deref()?;
        if day != self.day || self.owner != city.owner || self.wage <= 0 { return None; }
        let next = if self.square {
            if city.square.is_none() && city.lot.len() < 4 { return None; }
            city.square.as_deref().map_or_else(|| SquareLots::default().next(city, day),
                |s| s.next(city, day))
        } else { city.next(day) };
        if next != Some(self.job) { return None; }
        let treasury = ledger.default_account(&city.owner)?;
        if treasury.account_id != format!("account:treasury:{}", city.owner) { return None; }
        let worker = ledger.opening_class_account(CENTER, 0).ok()?;
        let seller = Ledger::market_account_id(market);
        let mut materials = 0_i64;
        for &(good, kg) in self.job.inputs() {
            let ticks = u64::try_from(node.goods.get(good)?.ask_ticks()).ok()?;
            let quote = i64::try_from(precise_expense(kg as u64, ticks)).ok()?;
            if quote <= 0 { return None; }
            materials = materials.checked_add(quote)?;
        }
        let limit = discretionary.min(city.available(day)).min(treasury.available);
        (materials > 0 && materials.checked_add(self.wage)? <= limit
            && ledger.room_for_receipt(&worker).unwrap_or(0) >= self.wage
            && materials <= MAX_AMOUNT - node.receipts_due
            && ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT) >= materials).then_some(())
    }

    /// Reprice after actual dispatch, maintenance, household purchases and
    /// other local use. Neither later stock losses nor station reserves can
    /// enlarge the original request. The auction deducts inbound cargo.
    pub(crate) fn at_close(&self, node: &LocalMarket, plant: &IndustrialPlant,
        ledger: &Ledger, market: &str, day: i64, discretionary: i64, batches: i64) -> Option<FuelNeed> {
        self.authorized(node, ledger, market, day, discretionary)?;
        let now = missing(node, plant, self.job, batches)?;
        let mut kg = [0; 2];
        for i in 0..2 { kg[i] = now[i].min(self.missing[i]); }
        kg.iter().any(|&q| q > 0).then_some(FuelNeed(kg))
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct FuelNeed([i64; 2]);

impl FuelNeed {
    pub(crate) fn tonnes(self, center: &str, good: &str) -> f64 {
        if center != CENTER { return 0.; }
        FUELS.iter().position(|&id| id == good).map_or(0., |i| self.0[i] as f64 / 1000.)
    }
}
