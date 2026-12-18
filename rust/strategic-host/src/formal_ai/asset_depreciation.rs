//! Physical wear is attached to the plant. Installed capital, collateral and
//! the operator's borrowing history remain in the existing registers.
use super::{invalid, InitialWorld};
use crate::{
    formal_clock::{GameClock, MINUTES_PER_DAY},
    formal_enterprise::IndustrialPlant,
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    formal_macro::{LocalInputs, MacroEconomy, StopReason},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

// Simulation parameters. A line is one installed batch/day. Service consumes
// these milli-units per line every 28 days with actual output, regardless of profit.
const SERVICE_DAYS: i64 = 28;
pub(super) const UPKEEP: [(&str, i64); 4] = [("coal", 50), ("pig_iron", 10), ("lumber", 20), ("steel", 10)];
const FULL_BP: i64 = 10_000;
const MAX_LOSS_BP: i64 = 4_500;
const OVERDUE_WEAR_BP: i64 = 25;
const REPAIR_BP: i64 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssetWear {
    operating_days: i64,
    // Freeze the quantity at maturity. A subsequent expansion cannot enlarge old bills.
    overdue_lines: i64,
    loss_bp: i64,
    lost_batch_remainder: i64,
}

impl AssetWear {
    pub(crate) fn valid(&self, max_days: i64, peak: i64) -> bool {
        (0..SERVICE_DAYS).contains(&self.operating_days)
            && self.operating_days <= max_days
            && (0..=MAX_LOSS_BP).contains(&self.loss_bp)
            && (0..FULL_BP).contains(&self.lost_batch_remainder)
            && (self.loss_bp > 0 || (self.lost_batch_remainder == 0 && self.overdue_lines == 0))
            && self.loss_bp <= (max_days + 1 - SERVICE_DAYS).max(0) * OVERDUE_WEAR_BP
            && (0..=((max_days - self.operating_days) / SERVICE_DAYS).saturating_mul(peak))
                .contains(&self.overdue_lines)
    }

    // Whole batches only. Carry fractional downtime so even a single-line
    // workshop loses shifts in proportion to wear without permanently closing.
    fn shift_limit(&mut self, installed: i64) -> i64 {
        let lost = self.lost_batch_remainder + installed * self.loss_bp;
        self.lost_batch_remainder = lost % FULL_BP;
        installed - lost / FULL_BP
    }

    fn recover(&mut self) {
        self.loss_bp = (self.loss_bp - REPAIR_BP).max(0);
        if self.loss_bp == 0 {
            self.lost_batch_remainder = 0;
        }
    }

    fn finish_day(&mut self, ran: bool, repaired: i64) {
        self.overdue_lines -= repaired;
        if self.overdue_lines == 0 {
            self.recover();
        } else if ran && repaired == 0 {
            self.loss_bp = (self.loss_bp + OVERDUE_WEAR_BP).min(MAX_LOSS_BP);
        }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn prepare_factory_wear(&mut self) {
        use rayon::prelude::*;
        self.intraday.wear = self.enterprises.industry_wear.par_iter().filter_map(|(firm, &wear)| {
            if wear.loss_bp == 0 && wear.operating_days + 1 < SERVICE_DAYS && wear.overdue_lines == 0 { return None; }
            let plant = self.enterprise_opening.industry.get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm))?;
            let installed = self.finance.private_credit.sites.get(&plant.organization())
                .map_or(plant.daily_capacity, |site| site.daily_capacity)
                * self.enterprises.lines.get(firm).map_or(1, |l| l.plant.shifts_per_line());
            let mut next = wear;
            let limit = next.shift_limit(installed);
            Some((firm.clone(), (wear, installed, next, limit)))
        }).collect();
    }

    pub(in crate::formal_bootstrap) fn settle_factory_shifts(
        &mut self,
        boundary: GameClock,
        local: &mut BTreeMap<String, LocalInputs>,
    ) -> io::Result<()> {
        #[cfg(test)] let _dt_50=crate::diag_timer::scope(50,(0) as usize);
        // Settlement already applies the lower of installed capacity and a
        // per-firm batch limit. Overlay only stricter limits for this shift.
        // A real restart below the wear ceiling keeps its ordinary ramp-up.
        let mut overlays = Vec::new();
        for (firm, wear) in &mut self.enterprises.industry_wear {
            if wear.loss_bp == 0 {
                continue;
            }
            let plant = self
                .enterprise_opening
                .industry
                .get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm))
                .ok_or_else(|| invalid("unregistered worn plant"))?;
            let installed = self
                .finance
                .private_credit
                .sites
                .get(&plant.organization())
                .map_or(plant.daily_capacity, |site| site.daily_capacity)
                * self.enterprises.lines.get(firm).map_or(1, |l| l.plant.shifts_per_line());
            let limits = &mut self.enterprises.industry_restart_limits;
            let limit = match self.intraday.wear.get(firm) {
                Some(&(old, capacity, next, limit)) if old == *wear && capacity == installed => {
                    *wear = next;
                    limit
                }
                _ => wear.shift_limit(installed),
            };
            if limit < limits.get(firm).copied().unwrap_or(installed) {
                overlays.push((firm.clone(), limits.insert(firm.clone(), limit)));
            }
        }
        let result = self.settle_industrial_plants(boundary, local);
        for (firm, original) in overlays {
            let limits = &mut self.enterprises.industry_restart_limits;
            // Settlement can itself revoke a restart on closure or takeover.
            if let Some(original) = original {
                if let Some(limit) = limits.get_mut(&firm) {
                    *limit = original;
                }
            } else {
                limits.remove(&firm);
            }
        }
        result?;
        self.service_factory_assets(boundary)
    }

    // Only completed wear and installed lines justify a provision. Quote
    // a due kit once, not seven times, and never reset wear on this forecast.
    pub(in crate::formal_bootstrap) fn factory_overhauls(&self) -> BTreeMap<String, i64> {
        let mut costs = BTreeMap::new();
        for (firm, wear) in &self.enterprises.industry_wear {
            if wear.overdue_lines == 0 && wear.operating_days + 7 < SERVICE_DAYS { continue; }
            let Some(plant) = self.enterprise_opening.industry.get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm)) else { continue };
            let installed = self.finance.private_credit.sites.get(&plant.organization())
                .map_or(plant.daily_capacity, |s| s.daily_capacity);
            let lines = wear.overdue_lines.min(7 * installed)
                + if wear.operating_days + 7 >= SERVICE_DAYS { installed } else { 0 };
            let Ok(center) = self.credit_center(plant) else { continue };
            let Some(node) = self.macro_economy.local.get(&center) else { continue };
            let mut expected = 0;
            for (good, per_line) in UPKEEP {
                let cost = crate::formal_household::demand::precise_expense(
                    (lines * per_line) as u64, node.goods[good].price_ticks() as u64);
                expected = (expected + cost.min(MAX_AMOUNT as u64) as i64).min(MAX_AMOUNT);
            }
            costs.insert(firm.clone(), expected);
        }
        costs
    }

    fn service_factory_assets(&mut self, boundary: GameClock) -> io::Result<()> {
        let assets = &mut self.enterprises.industry_wear;
        for firm in self.enterprises.industry_daily_batches.keys() {
            if let Some(wear) = assets.get_mut(firm) {
                wear.operating_days += 1;
            } else {
                assets.insert(firm.clone(), AssetWear { operating_days: 1, ..Default::default() });
            }
        }
        let credit = &self.finance.private_credit;
        for (firm, wear) in assets {
            if wear.operating_days < SERVICE_DAYS && wear.overdue_lines == 0 {
                if wear.loss_bp > 0 {
                    wear.recover();
                }
                continue;
            }
            let ran = self.enterprises.industry_daily_batches.contains_key(firm);
            // Retry outstanding work even during an input shortage or a lost
            // shift, but never draw on a suspended operator or a closed estate.
            if self.enterprises.industry_daily_stops.get(firm).is_some_and(|stop| {
                matches!(
                    stop.reason,
                    StopReason::InactiveOperator
                        | StopReason::Retrofit
                        | StopReason::Removed
                        | StopReason::OperatorStopped
                        | StopReason::CreditSuspension
                        | StopReason::Contested
                )
            }) {
                continue;
            }
            let plant = self
                .enterprise_opening
                .industry
                .get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm))
                .ok_or_else(|| invalid("unregistered plant due for service"))?;
            let site = credit.sites.get(&plant.organization());
            let installed = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
            if wear.operating_days == SERVICE_DAYS {
                wear.operating_days = 0;
                wear.overdue_lines += installed;
            }
            let payer = site
                .and_then(|s| credit.active_operator(&s.operator))
                .and_then(|id| self.organization_directory.rows.get(id))
                .and_then(|org| org.firm.as_deref())
                .unwrap_or(firm);
            let domestic = &self.macro_economy.markets()[&plant.polity].id;
            let center = self
                .administrative_market_book
                .as_ref()
                .expect("opening market catchments")
                .plant_market(plant, domestic)
                .unwrap_or(domestic)
                .to_owned();
            // At most one installed fleet per day. Multiple missed periods
            // require multiple paid deliveries before capacity fully recovers.
            let lines = wear.overdue_lines.min(installed);
            let paid = purchase_upkeep(
                &mut self.ledger,
                &mut self.macro_economy,
                plant,
                payer,
                &center,
                lines,
                boundary.snapshot().total_minutes,
            )?;
            wear.finish_day(ran, if paid { lines } else { 0 });
        }
        Ok(())
    }
}

fn purchase_upkeep(
    ledger: &mut Ledger,
    market: &mut MacroEconomy,
    plant: &IndustrialPlant,
    payer: &str,
    center: &str,
    lines: i64,
    minute: i64,
) -> io::Result<bool> {
    let Some(balance) = ledger.default_account(payer) else { return Ok(false) };
    let Some(node) = market.local.get(center) else { return Ok(false) };
    let mut budget = ledger.factory_limit(balance.account_id, &plant.firm(), minute)
        .min(MAX_AMOUNT - node.receipts_due);
    if lines <= 0 || budget <= 0 {
        return Ok(false);
    }
    let domestic = &market.markets()[&plant.polity];
    let prefix = format!("upkeep:{}:{}", plant.firm(), minute / MINUTES_PER_DAY);
    if ledger.has_payment_batch(&prefix) {
        return Ok(false);
    }
    // A failed all-or-nothing checkout used to leave no upstream order.
    // Only solicit missing goods if the operator can afford the complete
    // kit at today's prices. No payment, service or wear reset on a bid.
    let mut room = budget as u64;
    let mut missing = Vec::new();
    for (good, per_line) in UPKEEP {
        let milli = lines * per_line;
        let stock = node.goods[good];
        let cost = crate::formal_household::demand::precise_expense(milli as u64, stock.price_ticks() as u64);
        if cost > room { return Ok(false); }
        room -= cost;
        let short = milli - (stock.inventory * 1000.).floor() as i64;
        if short > 0 { missing.push((good, short)); }
    }
    if !missing.is_empty() {
        market.request_upkeep(center, missing);
        return Ok(false);
    }
    let mut lots = Vec::with_capacity(UPKEEP.len());
    for (good, per_line) in UPKEEP {
        let milli = lines * per_line;
        let Ok((_, cost)) = market.credit_spot_quote(&plant.polity, center, good, milli) else {
            return Ok(false);
        };
        if cost <= 0 || cost > budget || domestic.commodities[good].inventory < milli as f64 / 1000. {
            return Ok(false);
        }
        lots.push((format!("{prefix}:{good}"), good, milli, cost));
        budget -= cost;
    }

    // Commit all four receipts together before withdrawing the distinct,
    // prequoted lots. Each withdrawal must match its exact paid invoice.
    let from = balance.account_id.to_owned();
    let to = format!("account:market_receipts:{}", domestic.id);
    let legs: Vec<_> = lots
        .iter()
        .map(|(id, good, _, amount)| PaymentLeg {
            id,
            from: &from,
            to: &to,
            amount: *amount,
            kind: "goods",
            reference: good,
        })
        .collect();
    ledger.with_market_seller(&domestic.id,
        |l| l.factory_payment(&plant.firm(), &prefix, &legs, minute))?;
    for (id, good, milli, _) in lots {
        market.credit_purchase(&plant.polity, center, good, milli, |amount| {
            if !ledger.has_payment(&id, &from, &to, amount, "goods", good) {
                return Err(invalid("service delivery differs from paid invoice"));
            }
            Ok(())
        })?;
    }
    Ok(true)
}

#[cfg(test)]
#[path = "asset_depreciation_tests.rs"]
mod tests;
