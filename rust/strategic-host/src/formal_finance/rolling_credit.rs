//! Weekly orders use the same market, credit contracts and asset register as manual investment.
use super::{credit_world::EQUIPMENT_PER_BATCH, fraction, invalid, private_credit::*, InitialWorld, BP, MINUTES_PER_DAY};
use crate::formal_ledger::MAX_AMOUNT;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

const WEEK: i64 = 7;

/// Keep one observation across saves. A new catchment or a different by-product
/// cannot extend last week's shortage, even for the same firm.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WeeklyShortages {
    day: i64,
    lines: BTreeSet<(String, String, String)>,
}

impl WeeklyShortages {
    pub(super) fn valid(&self, world: &InitialWorld) -> bool {
        self.day >= WEEK && self.day == world.clock.current_day() / WEEK * WEEK
            && self.lines.iter().all(|(firm, center, good)| {
                world.enterprise_opening.industry.get(firm).is_some_and(|plant| {
                    world.enterprises.lines.get(firm).map_or_else(|| plant.outputs.contains_key(good),
                        |l| l.method_on(self.day).is_some_and(|m| m.outputs_milli.contains_key(good))) && world.macro_economy.local.get(center)
                        .is_some_and(|market| market.unit == plant.polity && market.goods.contains_key(good))
                })
            })
    }
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct Proposal {
    expand: bool,
    income: i128,
    firm: String,
    shift: i64,
}

impl InitialWorld {
    pub(super) fn review_rolling_credit(&mut self, day: i64) -> io::Result<()> {
        if day < WEEK || day % WEEK != 0 { return Ok(()); }
        if day >= 2 * WEEK { self.capitalize_first_banks(day)?; }

        let credit = self.private_credit();
        let mut lenders = BTreeMap::<String, Vec<String>>::new();
        for bank in credit.banks() {
            if bank.status != BankStatus::Operating || self.player_directs(&bank.organization)
                || self.crisis_bank_restricted(&bank.organization) { continue; }
            if let Some(org) = self.organization(&bank.organization) {
                lenders.entry(org.unit.clone()).or_default().push(org.id.clone());
            }
        }
        // A closed facility releases its collateral. Do not finance a coupon or
        // buy a second machine after the ordinary AI review on the same day.
        let busy: BTreeSet<_> = credit.loans().filter(|l| !l.closed).map(|l| &l.order.borrower)
            .chain(credit.retrofit_loans().filter(|l| l.estate_day.is_none() && l.remaining_principal() > 0).map(|l| &l.borrower))
            .chain(credit.investments.values().filter(|i| i.minute / MINUTES_PER_DAY == day)
                .map(|i| &i.organization)).collect();
        let reserved = self.pending_machine_firms()?;
        let previous = self.finance.weekly_shortages.as_ref().filter(|s| s.day == day - WEEK);
        let mut current = WeeklyShortages { day, lines: BTreeSet::new() };
        let crisis = self.dynamic_crises.industry_effects(day);
        let mut proposals = Vec::new();
        for (firm, &shift) in &self.enterprises.industry_daily_batches {
            let Some(plant) = self.enterprise_opening.industry.get(firm) else { continue };
            let plant = self.enterprises.lines.get(firm).map_or(plant, |l| &l.plant);
            let id = plant.organization();
            let site = credit.sites.get(&id);
            if shift <= 0 || self.player_directs(&id) || credit.banks.contains_key(&id)
                || self.enterprises.stopped.contains(firm) || self.enterprises.industry_restart_limits.contains_key(firm)
                || site.is_some_and(|s| s.status != EnterpriseStatus::Operating || s.operator != id) {
                continue;
            }
            let account = plant.account();
            let week = self.ledger.operating_result(&account, day - WEEK + 1);
            if week <= 0 { continue; }
            let Some(signal) = self.industrial_opportunity(plant, &crisis) else { continue };
            if signal.margin <= 0. || !signal.can_restart || self.supply_mandate(plant, &id, &signal.center).is_some() {
                continue;
            }
            let capacity = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
            let mut sustained = false;
            if shift == capacity * plant.shifts_per_line() && capacity < 1_000 && signal.high_margin {
                for (good, &lot) in &plant.outputs {
                    if self.macro_economy.commissioning_shortfall(&signal.center, good) * 1000. < lot as f64 {
                        continue;
                    }
                    let line = (firm.clone(), signal.center.clone(), good.clone());
                    sustained |= previous.is_some_and(|s| s.lines.contains(&line));
                    current.lines.insert(line);
                }
            }
            if day < 2 * WEEK || busy.contains(&id) || reserved.contains(&id) { continue; }
            let income = week.min(self.ledger.operating_result(&account, day - 2 * WEEK + 1) - week);
            if income <= 0 { continue; }
            let expand = sustained && signal.feasible;
            if expand || lenders.contains_key(&plant.polity) {
                proposals.push(Proposal { expand, income, firm: firm.clone(), shift });
            }
        }
        // Prefer full lines with repeated orders, then the smaller week's surplus.
        proposals.sort_unstable_by(|a, b| b.cmp(a));
        let subscribers: BTreeSet<_> = credit.flows.values().filter(|f| f.kind == "bank_capital")
            .map(|f| (f.to.clone(), f.from.clone())).collect();
        for proposal in proposals {
            self.fund_weekly_purchase(day, proposal, &lenders, &subscribers)?;
        }
        self.finance.weekly_shortages = Some(current);
        Ok(())
    }

    fn fund_weekly_purchase(
        &mut self, day: i64, proposal: Proposal, lenders: &BTreeMap<String, Vec<String>>,
        subscribers: &BTreeSet<(String, String)>,
    ) -> io::Result<()> {
        let Proposal { expand, income, firm, shift } = proposal;
        let plant = &self.enterprise_opening.industry[&firm];
        let plant = self.enterprises.lines.get(&firm).map_or(plant, |l| &l.plant);
        let borrower = plant.organization();
        let Some(_) = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&firm)) else { return Ok(()) };
        let site = self.private_credit().sites.get(&borrower);
        let equipment = site.map_or(plant.daily_capacity * EQUIPMENT_PER_BATCH, |s| s.equipment_value);
        let crisis = self.dynamic_crises.industry_effects(day);
        // Earlier fills may have consumed the last machine or a required input.
        let Some(signal) = self.industrial_opportunity(plant, &crisis) else { return Ok(()) };
        if !signal.can_restart || signal.margin <= 0. { return Ok(()); }
        let balance = self.ledger.default_account(&firm).ok_or_else(|| invalid("missing plant account"))?;
        let cash = balance.available;
        let id = format!("rolling_{}_{day}", borrower.trim_start_matches("organization:"));
        let machine = format!("machine:{id}");
        let machine_price = if expand && signal.feasible && signal.high_margin {
            self.macro_economy.credit_spot_quote(&plant.polity, &signal.center, "machinery", 1000)
                .ok().map(|(_, price)| price).filter(|price| equipment <= MAX_AMOUNT - price)
        } else { None };
        if let Some(price) = machine_price {
            if price <= cash / 2 && cash - price >= signal.working_reserve {
                return self.expand_with_retained_earnings(&machine, &borrower);
            }
        }
        let collateral = fraction(equipment, COLLATERAL_LENDING_BP, BP);
        let limit = collateral.min(income.min(i128::from(cash)) as i64);
        let mut best = None;
        for lender in lenders.get(&plant.polity).into_iter().flatten() {
            let bank = &self.private_credit().banks[lender];
            if subscribers.contains(&(bank.account.clone(), plant.account())) { continue; }
            let available = self.ledger.default_account(&bank.owner()).ok_or_else(|| invalid("bank account missing"))?.available;
            let offer = limit.min(available).min(bank.single_borrower_limit());
            if offer > 0 && best.is_none_or(|(prior, _)| offer > prior) { best = Some((offer, lender)); }
        }
        let Some((limit, lender)) = best else { return Ok(()) };
        // The spot quote uses opening stock, so include all unconsumed
        // purchases and the currently installed capacity on repeat visits.
        let plant = &plant.shift_stock(self.enterprises.material_stock(&firm), site);
        let quote = if plant.inputs.is_empty() {
            // Extraction has no material order. Its resource limit was
            // checked by industrial_opportunity, including the extra line.
            machine_price.and_then(|price| {
                let principal = price - (cash - signal.working_reserve).max(0);
                ((1..=limit).contains(&principal) && signal.margin * WEEK as f64 >= principal as f64 * 0.4)
                    .then(|| (LoanPurpose::Expansion, "machinery".to_owned(), 1000, principal))
            })
        } else {
            self.macro_economy.first_credit_purchase(
                plant, &signal.center, shift, crisis.wage_bp(plant.district_id), cash, limit,
            )
        };
        let Some((purpose, good, milli, principal)) = quote else { return Ok(()) };
        let purchase = match purpose {
            LoanPurpose::Expansion if machine_price.is_some() => machine,
            LoanPurpose::Expansion => return Ok(()),
            LoanPurpose::WorkingCapital => {
                if site.and_then(|s| s.purchased_materials_milli.get(&good)).is_some_and(|n| *n > MAX_AMOUNT - milli) {
                    return Ok(());
                }
                format!("materials:{id}")
            }
        };
        let order = LoanOrder {
            id: id.clone(), lender: lender.clone(), borrower, principal,
            annual_rate_bp: 800, period_days: WEEK as u32, periods: 4, purpose,
        };
        if !order.earns_interest() || self.private_credit().loans.contains_key(&id)
            || self.private_credit().investments.contains_key(&purchase)
            || self.ledger.payment_minute(&format!("private_credit:issue:{id}")).is_some()
            || self.ledger.payment_minute(&format!("private_credit:investment:{purchase}")).is_some() {
            return Ok(());
        }
        self.request_enterprise_loan(order)?;
        self.invest_enterprise_loan(&purchase, &id, &good, milli)
    }
}

#[cfg(test)]
#[path = "rolling_credit_tests.rs"]
mod rolling_credit_tests;
