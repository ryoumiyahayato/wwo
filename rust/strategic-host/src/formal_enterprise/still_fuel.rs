//! One charge retained at the original still for the immediately following day.
//! Neither the unmarketed balance nor the charge enters stock or collateral.
use super::{IndustrialPlant, InitialWorld};
use crate::formal_enterprise::StillFuelShift;
use std::collections::BTreeMap;

const CRUDE: i64 = 10_000;
const COAL: i64 = 500;
const CHARGE: i64 = COAL * 67 / 100;

pub(super) struct Charge {
    day: i64,
    account: String,
    limit: i64,
    ready: bool,
}

impl InitialWorld {
    pub fn still_fuel_applies(&self, firm: &str) -> bool {
        matches!(firm, "firm:branobel" | "firm:langkat_brandan")
            && self.economic_opening.industry_still_fuel()
            && (self.still_fuel_shift(firm).is_some()
                || self.still_charges(self.clock.current_day().max(1)).contains_key(firm))
    }

    pub fn still_fuel_shift(&self, firm: &str) -> Option<&StillFuelShift> {
        self.enterprises.still_fuel.get(firm).filter(|r| r.day == self.clock.current_day())
    }

    // Called before clearing the previous day's batches, once for both passes.
    pub(super) fn still_charges(&self, day: i64) -> BTreeMap<String,Charge> {
        if !self.economic_opening.industry_still_fuel() || day < 1 { return BTreeMap::new(); }
        ["firm:branobel","firm:langkat_brandan"].into_iter().filter_map(|firm| {
            let base = self.enterprise_opening.industry.get(firm)?;
            let line = self.enterprises.lines.get(firm)?;
            let plant = &line.plant;
            let org = base.organization();
            let (operator, payer, account) = self.industrial_principal(base)?;
            if base.recipe != "oil_refinery" || base.firm() != firm || base.daily_capacity != 1
                || plant.firm() != firm || plant.site() != line.state.key() || plant.district_id != base.district_id
                || plant.batch_scale() != 1 || plant.shift_capacity() != 1
                || line.state.operating_id() != Some("oil_refinery") || line.state.contracts().next().is_some()
                || self.enterprises.construction.removed(firm)
                || operator != org || payer != firm || account != base.account()
                || self.finance.auctions.last_sale(firm).is_some()
                || self.finance.auctions.active.contains_key(&org)
                || self.enterprises.equity.contains_key(&org)
                || plant.inputs.len() != 2 || plant.inputs.get("crude_petroleum") != Some(&CRUDE)
                || plant.inputs.get("coal") != Some(&COAL) || plant.outputs.len() != 2
                || plant.outputs.get("kerosene") != Some(&5200)
                || plant.outputs.get("industrial_chemicals") != Some(&500) { return None; }
            // The PM residue also includes fuel mass. Only the crude balance
            // after ALL saleable outputs bounds a subsequent furnace charge.
            let limit = CRUDE - plant.outputs.values().sum::<i64>();
            let previous = day - 1;
            let mut ready = previous > 0 && limit >= CHARGE
                && self.macro_economy.last_settlement_hour() == previous * 24
                && self.enterprises.industry_daily_batches.get(firm) == Some(&1)
                && self.enterprises.industry_batches.as_ref().and_then(|m| m.get(firm)).is_some_and(|&n| n > 0)
                && self.enterprises.insurance.sites.get(firm).is_some_and(|s| s.day == previous)
                && !self.enterprises.industry_daily_stops.contains_key(firm)
                && !self.enterprises.stopped.contains(firm)
                && line.method_on(previous).is_some_and(|m| m.id == "oil_refinery");
            let book = &self.finance.private_credit;
            if let Some(site) = book.sites.get(&org) {
                if site.firm != firm || site.site != plant.site() || site.operator != org
                    || site.settlement_account != account || site.original_equity_extinguished
                    || site.daily_capacity != 1 || site.peak_capacity != 1 { return None; }
                if ready && site.enrolled_day < previous {
                    ready = book.production.iter().rev().any(|p| p.day == previous
                        && p.organization == org && p.batches == 1 && p.workers > 0);
                }
            }
            Some((firm.to_owned(),Charge { day, account, limit, ready }))
        }).collect()
    }
}

impl Charge {
    pub(super) fn apply(&self, plant: &mut IndustrialPlant) {
        if self.ready && plant.account() == self.account && plant.shift_capacity() == 1
            && plant.inputs.get("coal") == Some(&COAL) && plant.inputs.get("crude_petroleum") == Some(&CRUDE) {
            plant.inputs.remove("coal");
        }
    }

    // Read the executed bill with its pre-withdrawal balances. Quotes and
    // unsuccessful shifts create neither usage nor a fresh charge.
    pub(super) fn receipt(&self, plant: &IndustrialPlant) -> StillFuelShift {
        let coal = plant.inputs.get("coal").copied().unwrap_or(0);
        let prepaid = plant.remaining_material_milli("coal").min(coal);
        let used = self.ready && coal == 0;
        StillFuelShift {
            day:self.day, source_day:used.then_some(self.day - 1),
            residue_limit_kg:self.limit, residue_used_kg:if used { CHARGE } else { 0 },
            coal_used_kg:coal, coal_prepaid_kg:prepaid, coal_spot_kg:coal-prepaid,
            crude_kg:CRUDE, retained_kg:CHARGE.min(self.limit),
        }
    }
}
