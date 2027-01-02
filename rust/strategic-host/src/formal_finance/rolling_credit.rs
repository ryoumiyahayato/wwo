//! Weekly orders use the same market, credit contracts and asset register as manual investment.
use super::{credit_world::EQUIPMENT_PER_BATCH, fraction, invalid, private_credit::*, InitialWorld, BP};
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
                world.funded_site_base(firm).is_some_and(|plant| {
                    world.enterprises.lines.get(firm).map_or_else(|| plant.outputs.contains_key(good),
                        |l| l.method_on(self.day).is_some_and(|m| m.outputs_milli.contains_key(good))) && world.macro_economy.local.get(center)
                        .is_some_and(|market| market.unit == plant.polity && market.goods.contains_key(good))
                })
            })
    }
}

#[derive(Clone,Eq, Ord, PartialEq, PartialOrd)]
struct Proposal {
    expand: bool,
    income: i128,
    firm: String,
    shift: i64,
}

#[derive(Default)]
struct BranchBudget {
    // Independent books by actual lender. One full, indivisible order
    // cannot borrow another portfolio's unspent grant.
    requests: BTreeMap<String,[i64;2]>,
    granted: BTreeMap<String,[i64;2]>,
    issued: BTreeMap<String,[i64;2]>,
    applicants: BTreeMap<String, Application>,
}

struct Application {
    lender: String,
    portfolio: usize,
    site: String,
    good: String,
    principal: i64,
    paid: i64,
}

// One row for this visit only. Absent fields mean the condition or quote was
// never reached. Keep partial rows on propagated settlement errors as well.
#[cfg(feature = "cycle-observer")]
struct WeeklyQuote(serde_json::Value);

#[cfg(feature = "cycle-observer")]
impl Drop for WeeklyQuote {
    fn drop(&mut self) {
        eprintln!("{}", format!("CYCLE_CREDIT_QUOTE {}", self.0));
    }
}

impl InitialWorld {
    fn still_order_covers_next(&self, plant: &crate::formal_enterprise::IndustrialPlant,
        center: &str, shift: i64, good: &str, lot: i64) -> bool {
        let output = plant.output_lots(good, lot);
        let next = output.interval(shift, 1);
        // The book is already net of the current runs. No original still
        // establishes a weekly delivery history for a missing co-product.
        output.total(shift) > 0 && next > 0
            && self.macro_economy.plant_shortfall(plant, center, good) * 1000. >= next as f64
    }

    pub(super) fn review_rolling_credit(&mut self, day: i64) -> io::Result<()> {
        if day < WEEK || day % WEEK != 0 { return Ok(()); }
        if day >= 2 * WEEK { self.capitalize_first_banks(day)?; }

        let credit = self.private_credit();
        let mut lenders = BTreeMap::<String, Vec<String>>::new();
        for bank in credit.banks() {
            if bank.status != BankStatus::Operating
                || self.crisis_bank_restricted(&bank.organization) { continue; }
            if let Some(org) = self.organization(&bank.organization) {
                lenders.entry(org.unit.clone()).or_default().push(org.id.clone());
            }
        }
        // A closed facility releases its collateral. Do not finance a coupon or
        // buy a second machine after the ordinary AI review on the same day.
        let mut busy = credit.unavailable_industrial_operators(day);
        let reserved = self.pending_machine_firms()?;
        let previous = self.finance.weekly_shortages.as_ref().filter(|s| s.day == day - WEEK);
        let mut current = WeeklyShortages { day, lines: BTreeSet::new() };
        let crisis = self.dynamic_crises.industry_effects(day);
        let mut proposals = Vec::new();
        for (firm, &shift) in &self.enterprises.industry_daily_batches {
            let Some(plant) = self.funded_site_base(firm) else { continue };
            let plant = self.enterprises.lines.get(firm).map_or(plant, |l| &l.plant);
            let id = plant.organization();
            let site = credit.sites.get(&id);
            let Some((operator, _, account)) = self.industrial_principal(plant) else { continue };
            if shift <= 0 || self.player_directs(&operator) || credit.banks.contains_key(&operator)
                || self.enterprises.stopped.contains(firm) || self.enterprises.industry_restart_limits.contains_key(firm)
                {
                continue;
            }
            let week = self.ledger.operating_result(&account, day - WEEK + 1);
            if week <= 0 { continue; }
            let Some(signal) = self.industrial_opportunity(plant, &crisis) else { continue };
            if signal.margin <= 0. || !signal.can_restart || self.supply_mandate(plant, &operator, &signal.center).is_some() {
                continue;
            }
            let capacity = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
            let mut sustained = false;
            if shift == capacity * plant.shifts_per_line() && capacity < 1_000 && signal.high_margin {
                let installed = (self.economic_opening.industry_still_credit() && plant.original_still_batches() > 0)
                    .then(|| plant.shift_stock(self.enterprises.material_stock(firm), site));
                let plant = installed.as_ref().unwrap_or(plant);
                for (good, &lot) in &plant.outputs {
                    if installed.is_some() {
                        if !self.still_order_covers_next(plant, &signal.center, shift, good, lot) { continue; }
                    } else if self.macro_economy.plant_shortfall(plant, &signal.center, good) * 1000. < lot as f64 {
                        continue;
                    }
                    let line = (firm.clone(), signal.center.clone(), good.clone());
                    sustained |= previous.is_some_and(|s| s.lines.contains(&line));
                    current.lines.insert(line);
                }
            }
            if day < 2 * WEEK || busy.contains(&operator) || reserved.contains(&id) || reserved.contains(&operator) { continue; }
            let income = week.min(self.ledger.operating_result(&account, day - 2 * WEEK + 1) - week);
            if income <= 0 { continue; }
            let expand = sustained && signal.feasible;
            if expand || lenders.contains_key(&plant.polity) {
                proposals.push(Proposal { expand, income, firm: firm.clone(), shift });
            }
        }
        // Prefer full lines with repeated orders, then the smaller week's surplus.
        proposals.sort_unstable_by(|a, b| b.cmp(a));
        #[cfg(feature = "cycle-observer")]
        let observed_candidates = proposals.iter().map(|p| serde_json::json!({
            "firm": p.firm, "shift": p.shift, "expand": p.expand,
            "min_weekly_income": p.income.to_string()
        })).collect::<Vec<_>>();
        let subscribers: BTreeSet<_> = credit.flows.values().filter(|f| f.kind == "bank_capital")
            .map(|f| (f.to.clone(), f.from.clone())).collect();
        let mut branch = BranchBudget::default();
        let mut applicants = busy.clone();
        for proposal in &proposals {
            self.fund_weekly_purchase(day, proposal.clone(), &lenders, &subscribers, &mut applicants,&mut branch,true)?;
        }
        let keys = [LoanPurpose::Expansion.portfolio(), LoanPurpose::WorkingCapital.portfolio()];
        for (id,asks) in &branch.requests {
            use crate::formal_bootstrap::allocation::Claim;
            let bank = &self.private_credit().banks[id];
            let room = bank.balance(&self.ledger).map_or(0,|b|bank.cash_for_new_risk(b.available));
            let grants = self.org_registry.allocation.split(id,room,&[
                Claim::new(keys[0],asks[0]),Claim::new(keys[1],asks[1])]);
            branch.granted.insert(id.clone(),[grants[0],grants[1]]);
        }
        for proposal in proposals {
            self.fund_weekly_purchase(day, proposal, &lenders, &subscribers, &mut busy,&mut branch,false)?;
        }
        #[cfg(feature = "cycle-observer")]
        {
            let prior = self.finance.weekly_shortages.as_ref().filter(|s| s.day == day - WEEK);
            let shortages = current.lines.iter().map(|line| serde_json::json!({
                "firm": line.0, "center": line.1, "good": line.2,
                "sustained": prior.map(|s| s.lines.contains(line))
            })).collect::<Vec<_>>();
            // A zero payment alone does not identify why the order was not funded.
            let purposes = [LoanPurpose::Expansion, LoanPurpose::WorkingCapital];
            let applications = branch.applicants.iter().map(|(borrower, a)| serde_json::json!({
                "borrower": borrower, "lender": a.lender, "site": a.site, "good": a.good,
                "purpose": purposes[a.portfolio],
                "principal": a.principal, "paid": a.paid
            })).collect::<Vec<_>>();
            eprintln!("{}", format!("CYCLE_CREDIT_REVIEW {}", serde_json::json!({
                "day": day, "previous_day": prior.map(|s| s.day), "shortages": shortages,
                "candidates": observed_candidates, "applicants": applications
            })));
        }
        let mut applications = BTreeMap::<_, BTreeMap<_,_>>::new();
        for (borrower, a) in branch.applicants {
            applications.entry((a.lender, a.portfolio)).or_default()
                .insert(borrower, (a.principal, a.paid));
        }
        for ((lender, i), batch) in applications {
            self.org_registry.allocation.review_credit(&lender, keys[i], day, batch);
        }
        self.finance.weekly_shortages = Some(current);
        Ok(())
    }

    fn fund_weekly_purchase(
        &mut self, day: i64, proposal: Proposal, lenders: &BTreeMap<String, Vec<String>>,
        subscribers: &BTreeSet<(String, String)>, busy: &mut BTreeSet<String>,
        branch:&mut BranchBudget, quoting:bool,
    ) -> io::Result<()> {
        let Proposal { expand, income, firm, shift } = proposal;
        #[cfg(feature = "cycle-observer")]
        let mut row = WeeklyQuote(serde_json::json!({
            "day": day, "phase": if quoting { "quote" } else { "execute" },
            "firm": firm, "shift": shift, "expand": expand, "min_weekly_income": income.to_string(),
            "outcome": "incomplete"
        }));
        macro_rules! finish {
            ($reason:expr) => {{
                #[cfg(feature = "cycle-observer")]
                { row.0["outcome"] = ($reason).into(); }
                return Ok(());
            }};
        }
        // Observe at the operand, preserving short-circuit order and single evaluation.
        macro_rules! observed {
            ($key:literal, $expr:expr) => {{
                let value = $expr;
                #[cfg(feature = "cycle-observer")]
                { row.0[$key] = serde_json::json!(value); }
                value
            }};
        }
        let Some(plant) = self.funded_site_base(&firm) else { finish!("missing_site") };
        let plant = self.enterprises.lines.get(&firm).map_or(plant, |l| &l.plant);
        let target = plant.organization();
        #[cfg(feature = "cycle-observer")]
        { row.0["site"] = serde_json::json!(target); }
        let Some((borrower, payer, account)) = self.industrial_principal(plant) else { finish!("no_operator") };
        #[cfg(feature = "cycle-observer")]
        { row.0["borrower"] = serde_json::json!(borrower); }
        if busy.contains(&borrower) { finish!("operator_busy"); }
        let Some(_) = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&firm)) else { finish!("no_batches") };
        let site = self.private_credit().sites.get(&target);
        let equipment = site.map_or(plant.daily_capacity * EQUIPMENT_PER_BATCH, |s| s.equipment_value);
        let crisis = self.dynamic_crises.industry_effects(day);
        // Earlier fills may have consumed the last machine or a required input.
        let Some(signal) = self.industrial_opportunity(plant, &crisis) else { finish!("no_opportunity") };
        #[cfg(feature = "cycle-observer")]
        {
            row.0["center"] = serde_json::json!(signal.center);
            row.0["signal"] = serde_json::json!({
                "can_restart": signal.can_restart, "margin": signal.margin, "feasible": signal.feasible,
                "high_margin": signal.high_margin, "working_reserve": signal.working_reserve
            });
        }
        if !signal.can_restart { finish!("cannot_restart"); }
        if signal.margin <= 0. { finish!("nonpositive_margin"); }
        let balance = self.ledger.default_account(&payer).ok_or_else(|| invalid("missing plant account"))?;
        let cash = observed!("cash", balance.available);
        let id = format!("rolling_{}_{day}", target.trim_start_matches("organization:"));
        let machine = format!("machine:{id}");
        let still_credit = self.economic_opening.industry_still_credit() && plant.original_still_batches() > 0;
        let installed = still_credit.then(|| plant.shift_stock(self.enterprises.material_stock(&firm), site));
        let same_order = installed.as_ref().is_none_or(|line| {
            expand && shift == line.shift_capacity() && self.finance.weekly_shortages.as_ref()
                .filter(|s| s.day == day - WEEK).is_some_and(|s| line.outputs.iter().any(|(good, &lot)| {
                    s.lines.contains(&(firm.clone(), signal.center.clone(), good.clone()))
                        && self.still_order_covers_next(line, &signal.center, shift, good, lot)
                }))
        });
        #[cfg(feature = "cycle-observer")]
        {
            row.0["same_order"] = same_order.into();
            row.0["equipment_value"] = equipment.into();
        }
        let machine_price = if expand && same_order && signal.feasible && signal.high_margin
            && observed!("below_peak_limit", site.is_none_or(|s| s.peak_capacity < 1000))
            && observed!("can_expand_line", self.can_expand_industrial_line(plant))
            && !observed!("owns_equipment", self.has_owned_equipment(&target))
            && observed!("allocation_room", self.allocation_room(&borrower)) > 0
            && !observed!("machine_hold", self.ledger.machine_holds().any(|(_,a,_)|a==plant.account())) {
            let spot = self.macro_economy.credit_spot_quote(&plant.polity, &signal.center, "machinery", 1000);
            #[cfg(feature = "cycle-observer")]
            if let Err(error) = &spot { row.0["machine_quote_error"] = error.to_string().into(); }
            spot.ok().map(|(_, price)| observed!("machine_invoice", price))
                .filter(|price| observed!("equipment_value_fits", equipment <= MAX_AMOUNT - price))
        } else { None };
        if let Some(price) = machine_price {
            if observed!("can_self_fund_machine", price <= cash / 2 && cash - price >= signal.working_reserve) {
                if !quoting { self.expand_at_operated_site(&machine, &borrower, &target)?; }
                busy.insert(borrower);
                finish!(if quoting { "machine_self_fundable" } else { "machine_self_funded" });
            }
        }
        // Underwrite only the operator's own eligible title, not the old firm's
        // equipment again under its buyer's name. A nonindustrial custodian
        // has no registered plant security under this loan facility.
        let Ok(security) = self.credit_plant(&borrower) else { finish!("no_collateral_site") };
        if self.industrial_principal(security).is_none_or(|(owner,_,_)| owner != borrower) {
            finish!("collateral_not_operated_by_borrower");
        }
        if self.enterprises.stopped.contains(&security.firm()) { finish!("collateral_stopped"); }
        let collateral_book = self.private_credit().sites.get(&borrower)
            .map_or(security.daily_capacity * EQUIPMENT_PER_BATCH, |s| s.equipment_value);
        let collateral = fraction(collateral_book, COLLATERAL_LENDING_BP, BP);
        let limit = collateral.min(income.min(i128::from(cash)) as i64);
        #[cfg(feature = "cycle-observer")]
        {
            row.0["collateral_book"] = collateral_book.into();
            row.0["collateral_limit"] = collateral.into();
            row.0["limit"] = limit.into();
        }
        // A mill can apply for a machine OR for inputs. A lender's authority
        // for one purpose does not confer authority for the other. Repricing
        // must stay with the originally quoted applicant, site and portfolio.
        let mut offers = [0i64; 2];
        let mut selected = [None; 2];
        let original = branch.applicants.get(&borrower);
        if !quoting && original.is_none_or(|a| a.site != target) {
            finish!(if original.is_none() { "no_application" } else { "other_site_application" });
        }
        let banks = lenders.get(&plant.polity);
        #[cfg(feature = "cycle-observer")]
        { row.0["bank_count"] = banks.map_or(0, Vec::len).into(); }
        for lender in banks.into_iter().flatten() {
            let bank = &self.private_credit().banks[lender];
            if subscribers.contains(&(bank.account.clone(), account.clone())) {
                #[cfg(feature = "cycle-observer")]
                { row.0["banks"][lender]["subscriber"] = true.into(); }
                continue;
            }
            let available = bank.balance(&self.ledger).ok_or_else(|| invalid("bank account missing"))?.available;
            #[cfg(feature = "cycle-observer")]
            { row.0["banks"][lender]["available"] = available.into(); }
            for (i, purpose) in [LoanPurpose::Expansion, LoanPurpose::WorkingCapital].into_iter().enumerate() {
                if i == 0 && machine_price.is_none() || i == 1 && observed!("no_inputs", plant.inputs.is_empty()) { continue; }
                #[cfg(feature = "cycle-observer")]
                let portfolio = &mut row.0["banks"][lender][["expansion", "working_capital"][i]];
                let mut room = limit.min(available);
                if let Some(a) = original {
                    if a.portfolio != i || &a.lender != lender {
                        #[cfg(feature = "cycle-observer")]
                        { portfolio["other_application"] = true.into(); }
                        continue;
                    }
                    let left = branch.granted[lender][i] - branch.issued.get(lender).map_or(0, |paid| paid[i]);
                    #[cfg(feature = "cycle-observer")]
                    {
                        portfolio["requested"] = a.principal.into();
                        portfolio["grant_left"] = left.into();
                    }
                    room = room.min(a.principal).min(left);
                }
                #[cfg(feature = "cycle-observer")]
                {
                    portfolio["room"] = room.into();
                    portfolio["best_so_far"] = offers[i].into();
                }
                if room <= offers[i] { continue; }
                let approval = self.bank_approval_room(lender, &borrower, purpose);
                let offer = room.min(approval);
                #[cfg(feature = "cycle-observer")]
                {
                    portfolio["approval_room"] = approval.into();
                    portfolio["offer"] = offer.into();
                }
                if offer > offers[i] { offers[i] = offer; selected[i] = Some(lender); }
            }
        }
        #[cfg(feature = "cycle-observer")]
        {
            row.0["expansion_limit"] = offers[0].into();
            row.0["working_limit"] = offers[1].into();
        }
        if offers == [0; 2] {
            finish!(if banks.is_none() { "no_local_lender" } else { "no_offer" });
        }
        // The spot quote uses opening stock, so include all unconsumed
        // purchases and the currently installed capacity on repeat visits.
        let plant = &installed.unwrap_or_else(|| plant.shift_stock(self.enterprises.material_stock(&firm), site));
        let quote = if plant.inputs.is_empty() {
            // Extraction has no material order. Its resource limit was
            // checked by industrial_opportunity, including the extra line.
            machine_price.and_then(|price| {
                let principal = observed!("machine_net", price - (cash - signal.working_reserve).max(0));
                (observed!("machine_net_in_limit", (1..=offers[0]).contains(&principal))
                    && observed!("machine_margin_ok", signal.margin * WEEK as f64 >= principal as f64 * 0.4))
                    .then(|| (LoanPurpose::Expansion, "machinery".to_owned(), 1000, principal))
            })
        } else if still_credit {
            self.macro_economy.first_credit_purchase_with_outlet(
                plant, &signal.center, shift, crisis.wage_bp(plant.district_id), cash, offers[0], offers[1],
                Some(signal.expansion_margin),
                #[cfg(feature = "cycle-observer")] &mut row.0["market"],
            )
        } else {
            #[cfg(not(feature = "cycle-observer"))]
            {
                self.macro_economy.first_credit_purchase(
                    plant, &signal.center, shift, crisis.wage_bp(plant.district_id), cash, offers[0], offers[1],
                )
            }
            #[cfg(feature = "cycle-observer")]
            {
                self.macro_economy.first_credit_purchase_with_outlet(
                    plant, &signal.center, shift, crisis.wage_bp(plant.district_id), cash, offers[0], offers[1],
                    None, &mut row.0["market"],
                )
            }
        };
        let Some((purpose, good, milli, principal)) = quote else { finish!("no_financeable_purchase") };
        #[cfg(feature = "cycle-observer")]
        {
            row.0["order"] = serde_json::json!({
                "id": id, "purpose": purpose, "good": good, "milli": milli, "principal": principal
            });
        }
        let i = usize::from(purpose == LoanPurpose::WorkingCapital);
        let Some(lender) = selected[i] else { finish!("no_selected_lender") };
        #[cfg(feature = "cycle-observer")]
        { row.0["order"]["lender"] = serde_json::json!(lender); }
        if original.is_some_and(|a| a.good != good) { finish!("application_good_changed"); }
        let purchase = match purpose {
            LoanPurpose::Expansion if machine_price.is_some() => machine,
            LoanPurpose::Expansion => finish!("no_machine_price"),
            LoanPurpose::WorkingCapital => {
                if site.and_then(|s| s.purchased_materials_milli.get(&good)).is_some_and(|n| *n > MAX_AMOUNT - milli) {
                    finish!("material_amount_overflow");
                }
                format!("materials:{id}")
            }
        };
        let order = LoanOrder {
            id: id.clone(), lender: lender.clone(), borrower: borrower.clone(), principal,
            annual_rate_bp: 800, period_days: WEEK as u32, periods: 4, purpose,
        };
        if !order.earns_interest() { finish!("no_interest"); }
        if self.private_credit().loans.contains_key(&id) { finish!("existing_loan"); }
        if self.private_credit().investments.contains_key(&purchase) { finish!("existing_investment"); }
        if self.ledger.payment_minute(&format!("private_credit:issue:{id}")).is_some() {
            finish!("existing_issue_receipt");
        }
        if self.ledger.payment_minute(&format!("private_credit:investment:{purchase}")).is_some() {
            finish!("existing_investment_receipt");
        }
        // An outstanding pledge or a later competing order is an ordinary refusal,
        // not a reason to abort the world's weekly settlement. Other errors
        // (e.g. a broken payment receipt) must remain visible.
        if self.private_credit().sites.get(&order.borrower).is_some_and(|s|
            s.status != EnterpriseStatus::Operating || s.operator != order.borrower
                || s.liquidation_estate.is_some() || !s.equipment_disposals.is_empty()) {
            finish!("collateral_ineligible");
        }
        if self.private_credit().retrofit_loans().any(|l| l.borrower == order.borrower && l.estate_day.is_none() && l.remaining_principal() > 0) {
            finish!("outstanding_retrofit");
        }
        if self.private_credit().cases.contains_key(&order.borrower) { finish!("existing_case"); }
        if principal > observed!("final_approval_room", self.bank_approval_room(lender,&borrower,purpose)) {
            finish!("approval_limit");
        }
        if quoting {
            let amount = &mut branch.requests.entry(lender.clone()).or_default()[i];
            *amount = amount.saturating_add(principal);
            branch.applicants.insert(borrower.clone(), Application {
                lender: lender.clone(), portfolio: i, site: target, good, principal, paid: 0,
            });
            busy.insert(borrower);
            finish!("application");
        }
        let granted = branch.granted.get(lender).map_or(0,|g|g[i]);
        let paid = &mut branch.issued.entry(lender.clone()).or_default()[i];
        if principal > observed!("grant_left", granted - *paid) { finish!("grant_limit"); }
        self.request_site_loan(order, Some(&target))?;
        #[cfg(feature = "cycle-observer")]
        { row.0["issued"] = principal.into(); }
        *paid += principal;
        self.invest_at_operated_site(&purchase, &id, &target, &good, milli)?;
        branch.applicants.get_mut(&borrower).expect("weekly applicant").paid = principal;
        busy.insert(borrower);
        finish!("funded");
    }
}

#[cfg(test)]
#[path = "rolling_credit_tests.rs"]
mod rolling_credit_tests;
