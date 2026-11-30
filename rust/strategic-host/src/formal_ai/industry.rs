//! Demand and physical feasibility are assessed at the same catchment that settles the plant.
use super::super::finance::private_credit::{BankPolicy, BankStatus, EnterpriseStatus, LoanOrder, LoanPurpose};
use super::*;
use crate::formal_enterprise::IndustrialPlant;

pub(super) struct Opportunity {
    pub center: String,
    pub premium: f64,
    pub gap: f64,
    pub margin: f64,
    pub feasible: bool,
    pub can_restart: bool,
    pub needs_replenishment: bool,
    pub glut: bool,
    pub working_reserve: i64,
}

impl InitialWorld {
    pub(super) fn industrial_opportunity(&self, plant: &IndustrialPlant) -> Option<Opportunity> {
        let center = self.credit_center(plant).ok()?;
        let local = self.macro_economy.local.get(&center)?;
        let domestic = &self.macro_economy.markets().get(&plant.polity)?.commodities;
        let completed = self
            .enterprises
            .industry_batches
            .as_ref()?
            .get(&plant.firm())
            .copied()
            .unwrap_or(0);
        let financed = self
            .private_credit()
            .sites
            .get(&plant.organization())
            .map(|s| plant.financed(s, completed));
        let plant = financed.as_ref().unwrap_or(plant);
        let mut gap = 0.0_f64;
        let mut premium = 0.0_f64;
        let mut glut = true;
        let day = self.clock.current_day();
        let wage_bp = self.dynamic_crises.wage_bp(plant.district_id, day);
        let mut value = -self.macro_economy.industrial_wage_bill(plant, plant.workers_per_batch, wage_bp);
        let batches = plant.daily_capacity as f64 * REVIEW_DAYS as f64;
        let mut working_cost = -value * batches;
        let mut feasible = !self
            .administration()
            .get(plant.district_id)
            .is_some_and(|s| s.contested) && !self.dynamic_crises.strikes(plant.district_id, day);
        let mut can_restart = feasible;
        let mut needs_replenishment = false;
        for (good, qty) in &plant.outputs {
            let row = local.goods.get(good)?;
            let orders = row.demanded
                + row.exports
                + local.input_orders.get(good).copied().unwrap_or(0.)
                + local.export_bids.get(good).copied().unwrap_or(0.);
            let horizon = self.macro_economy.stock_days(good)?;
            needs_replenishment |= orders > 0. && row.inventory < orders * horizon.max(1.);
            let width = orders.max(1.);
            gap = gap.max(((orders - row.produced - row.inventory / 7.).max(row.unmet) / width).clamp(0., 1.));
            premium = premium.max(row.price_centimes as f64 / domestic.get(good)?.price_centimes.max(1) as f64 - 1.);
            glut &= row.inventory > 28. * width && row.unmet == 0.;
            value += row.price_centimes as f64 * *qty as f64 / 1000.;
        }
        if plant.inputs.is_empty() {
            let primary = &crate::formal_population::workforce::production_recipe(&plant.recipe)?
                .outputs
                .first()?
                .commodity_id;
            let good = self.macro_economy.commodity_index(primary)?;
            let batch = plant.outputs[primary] as u64;
            can_restart &= self.district_resources.districts.get(&plant.district_id)
                .is_some_and(|d| d.supports_working_capacity(good, batch));
            let required = (plant.outputs[primary] * (1 + plant.daily_capacity)) as u64;
            feasible &= self.district_resources.districts.get(&plant.district_id)
                .is_some_and(|d| d.supports_working_capacity(good, required));
        }
        for (good, qty) in &plant.inputs {
            let row = local.goods.get(good)?;
            let stock = row.inventory * 1000. + plant.remaining_material_milli(good, completed) as f64;
            can_restart &= stock >= *qty as f64;
            feasible &= stock >= *qty as f64 * (plant.daily_capacity + 1) as f64;
            let prepaid = plant.remaining_material_milli(good, completed) as f64;
            working_cost += row.price_centimes as f64 * (batches * *qty as f64 - prepaid).max(0.) / 1000.;
            value -= row.price_centimes as f64 * *qty as f64 / 1000.;
        }
        Some(Opportunity {
            center,
            gap,
            premium,
            margin: value,
            working_reserve: working_cost.ceil() as i64,
            feasible,
            can_restart,
            needs_replenishment,
            glut,
        })
    }

    fn review_group(&mut self, id: &str) -> io::Result<()> {
        // A consortium can open a lender only after a domestic producer can actually subscribe.
        // Reserve working capital and leave existing financial mandates alone.
        if self.player_directs(id) || self.private_credit().banks.contains_key(id) {
            return Ok(());
        }
        let Some(group) = self.organization(id) else {
            return Ok(());
        };
        let Some(investors) = self.ai_calendar.investors.get(&group.unit) else {
            return Ok(());
        };
        let cutoff = (self.clock.current_day() - REVIEW_DAYS + 1).max(0);
        let candidate = investors
            .iter()
            .filter(|id| !self.player_directs(id) && !self.private_credit().sites.contains_key(*id))
            .filter_map(|id| {
                let firm = self.organization(id)?.firm.as_deref()?;
                let cash = self.ledger.bond_investor(firm)?;
                let earnings = self.ledger.operating_result(cash.account_id, cutoff);
                let contribution = (cash.available / 8).min(earnings.clamp(0, 100_000) as i64 / 4);
                (contribution >= 1_000).then_some((contribution, firm.to_owned()))
            })
            .max();
        if let Some((capital, investor)) = candidate {
            self.register_commercial_bank(id, BankPolicy::default())?;
            self.subscribe_bank_capital(&format!("ai_subscription:{id}"), id, &investor, capital)?;
        }
        Ok(())
    }

    /// Firms keep one review cycle of payroll and inputs liquid. Half the genuine
    /// surplus can be held on demand at a domestic bank. Retrieve that asset
    /// before applying for new debt; the statutory withdrawal queue pays it.
    fn manage_plant_deposit(&mut self, organization: &str, lenders: &[String]) -> io::Result<bool> {
        if self.player_directs(organization) || lenders.is_empty() ||
            self.private_credit().loans().any(|l| !l.closed && l.order.borrower == organization) ||
            self.private_credit().sites.get(organization).is_some_and(|s| s.operator != organization ||
                s.status != EnterpriseStatus::Operating) { return Ok(false); }
        let Some(plant) = self.organization(organization).and_then(|o| o.firm.as_ref())
            .and_then(|f| self.enterprise_opening.industry.get(f)) else {return Ok(false);};
        let Some(signal) = self.industrial_opportunity(plant) else {return Ok(false);};
        let firm = plant.firm();
        let cash = self.ledger.default_account(&firm).map_or(0,|a| a.available);
        let reserve = signal.working_reserve;
        let day = self.clock.current_day();
        let earnings = self.ledger.operating_result(&plant.account(), day - REVIEW_DAYS + 1);
        let bank = lenders.iter().find(|id| self.private_credit().banks[*id].deposits.contains_key(&firm))
            .unwrap_or(&lenders[0]).clone();
        let balance = self.private_credit().banks[&bank].deposits.get(&firm).copied().unwrap_or(0);
        if cash < reserve && balance > 0 {
            let amount = (reserve - cash).min(balance);
            self.request_bank_withdrawal(&bank, &firm, amount)?;
            return Ok(true);
        }
        let target = (i128::from(cash) + i128::from(balance) - i128::from(reserve)).max(0) / 2;
        let transfer = (target - i128::from(balance)).min(earnings.max(0)).max(0) as i64;
        if transfer > 0 {
            self.deposit_in_bank(&format!("deposit:{}:{day}", organization.trim_start_matches("organization:")),
                &bank, &firm, transfer)?;
        }
        Ok(false)
    }

    /// Finance input deliveries until the next four-week procurement review. The bank pays
    /// the actual borrower, the mill pays the supplier, and receipts service
    /// installments. No refinancing, inventory issue or guarantee by the state.
    fn review_working_capital(&mut self, borrower: &str, lenders: &[String]) -> io::Result<()> {
        const STOCK_DAYS: i64 = REVIEW_DAYS;
        const PAYMENT_DAYS: u32 = 7;
        let day = self.clock.current_day();
        if self.player_directs(borrower)
            || self.private_credit().loans().any(|l| !l.closed && l.order.borrower == borrower) {
            return Ok(());
        }
        let Some(firm) = self.organization(borrower).and_then(|o| o.firm.as_ref()) else { return Ok(()); };
        let Some(plant) = self.enterprise_opening.industry.get(firm) else { return Ok(()); };
        if plant.inputs.is_empty() || self.enterprises.stopped.contains(firm) { return Ok(()); }
        let batches = self.enterprises.industry_batches.as_ref().and_then(|r| r.get(firm)).copied().unwrap_or(0);
        let site = self.private_credit().sites.get(borrower);
        if site.is_some_and(|s| s.operator != borrower || s.status != EnterpriseStatus::Operating) { return Ok(()); }
        let Some(signal) = self.industrial_opportunity(plant) else { return Ok(()); };
        if signal.margin <= 0. || signal.glut
            || self.administration().get(plant.district_id).is_some_and(|s| s.contested)
            || self.dynamic_crises.strikes(plant.district_id, day) { return Ok(()); }
        let local = &self.macro_economy.local[&signal.center];
        let plant = site.map_or_else(|| plant.clone(), |s| plant.financed(s, batches));
        let equipment_value = site.map_or(plant.daily_capacity * 10_000, |s| s.equipment_value);
        let cash = self.ledger.default_account(firm).map_or(0, |b| b.available);
        let demand_batches = plant.outputs.iter().map(|(id, per_batch)| {
            let row = &local.goods[id];
            let orders = row.demanded + row.exports + local.input_orders.get(id).copied().unwrap_or(0.)
                + local.export_bids.get(id).copied().unwrap_or(0.);
            ((orders * STOCK_DAYS as f64 - row.inventory).max(0.) * 1000. / *per_batch as f64).ceil() as i64
        }).max().unwrap_or(0).min(plant.daily_capacity * STOCK_DAYS);
        let wage = self.macro_economy.industrial_wage_bill(&plant, plant.workers_per_batch,
            self.dynamic_crises.wage_bp(plant.district_id, day));
        let payroll = (wage * demand_batches as f64).ceil() as i64;
        let needed = |id: &String, per_batch: i64| (per_batch * demand_batches
            - plant.remaining_material_milli(id, batches)).max(0);
        let material_budget: i64 = plant.inputs.iter().map(|(id, &per_batch)|
            (needed(id, per_batch) as f64 / 1000. * local.goods[id].price_centimes as f64).ceil() as i64).sum();
        // Acquire the shortest-covered input first; the other inputs must cover
        // at least one batch, and the quoted stock must be immediately available.
        let mut lots = Vec::new();
        let mut supplies_confirmed = true;
        for (id, per_batch) in &plant.inputs {
            let stock = plant.remaining_material_milli(id, batches);
            let shelf = (local.goods[id].inventory * 1000.).floor() as i64;
            if stock.saturating_add(shelf) < *per_batch {
                // Include only paid, scheduled supplies reaching this same site
                // before the next review. Unbooked export offers cannot count.
                let due: f64 = self.macro_economy.shipments().iter().filter(|s| s.commodity == *id
                    && s.arrival_hour <= (day + STOCK_DAYS) * 24
                    && s.carriage.as_ref().is_some_and(|c| !c.held)
                    && self.macro_economy.receiving_market(s) == signal.center).map(|s| s.units).sum();
                if stock + shelf + ((due * 1000.).floor() as i64) < *per_batch { supplies_confirmed = false; }
            }
            let qty = (per_batch * demand_batches - stock).min(shelf);
            if qty > 0 { lots.push((stock / per_batch, id.clone(), qty)); }
        }
        lots.sort();
        // A mill with a positive operating record can assemble one shift in
        // several actual deliveries. A spot bank does not need perfect knowledge
        // of its future co-input arrivals, but puts less collateral at risk.
        let established = batches > 0 && self.ledger.operating_result(
            &plant.account(), day - 3 * REVIEW_DAYS + 1,
        ) > 0;
        for (_, good, qty) in lots {
            // When co-inputs have no scheduled delivery, a firm can risk its own
            // cash on one shift. A bank only funds a covered, executable order.
            let qty = if supplies_confirmed { qty } else { qty.min((plant.inputs[&good] - plant.remaining_material_milli(&good, batches)).max(0)) };
            if qty <= 0 { continue; }
            let Ok((quote, price)) = self.macro_economy.credit_spot_quote(&plant.polity, &signal.center, &good, qty) else { continue; };
            // An invoice cannot consume cash committed to the other inputs of
            // the very same runs. Keep their accrued purchase cost and wages.
            let own_budget = (needed(&good, plant.inputs[&good]) as f64 / 1000. * quote as f64).ceil() as i64;
            let free_cash = (cash - payroll - (material_budget - own_budget)).max(0);
            let key = format!("stock_{}_{}", borrower.trim_start_matches("organization:"), day);
            if free_cash >= price {
                self.stock_from_earnings(&format!("inputs:{key}"), borrower, &good, qty)?;
                return Ok(());
            }
            if !supplies_confirmed && !established { continue; }
            for lender in lenders {
                let bank = &self.private_credit().banks[lender];
                let room = self.private_credit().lending_room(&self.ledger, bank, borrower, equipment_value);
                let room = if supplies_confirmed { room } else { room / 2 };
                // A solvent bank may cover a smaller executable lot. Re-price the
                // rounded invoice, and never borrow beyond what the goods cost.
                let affordable = (i128::from(free_cash) + i128::from(room)) * 1000 / i128::from(quote);
                let quantity = i128::from(qty).min(affordable) as i64;
                let uncovered = plant.inputs[&good].saturating_sub(plant.remaining_material_milli(&good, batches)).max(1);
                if quantity <= 0 || quantity < uncovered && !established { continue; }
                let Ok((_, invoice)) = self.macro_economy.credit_spot_quote(&plant.polity, &signal.center, &good, quantity) else { continue; };
                let principal = invoice - free_cash;
                let covered_batches = if supplies_confirmed { demand_batches as f64 }
                    else { (quantity as f64 / plant.inputs[&good] as f64).min(1.) };
                if principal <= 0 || signal.margin * covered_batches < principal as f64 * 0.30 { continue; }
                let order = LoanOrder { id: key.clone(), lender: lender.clone(), borrower: borrower.into(), principal,
                    annual_rate_bp: 800, period_days: PAYMENT_DAYS, periods: 4, purpose: LoanPurpose::WorkingCapital };
                if self.request_enterprise_loan(order).is_ok() {
                    self.invest_enterprise_loan(&format!("inputs:{key}"), &key, &good, quantity)?;
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    pub(super) fn review_industrial_capital(&mut self, batch: &Batch) -> io::Result<()> {
        let day = self.clock.current_day();
        if day < REVIEW_DAYS {
            return Ok(());
        }
        for id in &batch.groups {
            self.review_group(id)?;
        }
        let busy: BTreeSet<_> = self
            .private_credit()
            .loans()
            .filter(|l| !l.closed)
            .map(|l| l.order.borrower.clone())
            .collect();
        let mut banks = BTreeMap::<String, Vec<String>>::new();
        for bank in self
            .private_credit()
            .banks()
            .filter(|b| b.status == BankStatus::Operating && !self.player_directs(&b.organization))
        {
            if let Some(org) = self.organization(&bank.organization) {
                banks.entry(org.unit.clone()).or_default().push(org.id.clone());
            }
        }
        let mut retrieving = BTreeSet::new();
        let mut candidates = Vec::new();
        for id in &batch.plants {
            if self.player_directs(id)
                || self
                    .private_credit()
                    .sites
                    .get(id)
                    .is_some_and(|s| s.operator != *id || s.status != EnterpriseStatus::Operating)
            {
                continue;
            }
            if let Some(lenders) = self.organization(id).and_then(|o| banks.get(&o.unit)) {
                if self.manage_plant_deposit(id, lenders)? {
                    retrieving.insert(id.clone());
                    continue;
                }
            }
            let Some(plant) = self
                .organization(id)
                .and_then(|o| o.firm.as_ref())
                .and_then(|f| self.enterprise_opening.industry.get(f))
            else {
                continue;
            };
            let Some(signal) = self.industrial_opportunity(plant) else {
                continue;
            };
            let firm = plant.firm();
            let result = self.ledger.operating_result(&plant.account(), day - REVIEW_DAYS + 1);
            let repeated_loss = result < 0 && day >= 2 * REVIEW_DAYS
                && self.ledger.operating_result(&plant.account(), day - 2 * REVIEW_DAYS + 1) < result;
            if signal.glut || result < 0 && signal.margin < 0. || repeated_loss {
                self.enterprises.set_operating(&firm, false);
                continue;
            }
            if self.enterprises.stopped.contains(&firm) && signal.margin > 0. && signal.needs_replenishment && signal.can_restart {
                self.enterprises.set_operating(&firm, true);
            }
            if !signal.feasible
                || signal.gap <= 0.
                || signal.margin <= 0.
                || result <= 0
                || day < 2 * REVIEW_DAYS
                || busy.contains(id)
                || self.enterprises.stopped.contains(&firm)
            {
                continue;
            }
            let Ok((_, price)) = self
                .macro_economy
                .credit_spot_quote(&plant.polity, &signal.center, "machinery", 1000)
            else {
                continue;
            };
            let cash = self.ledger.default_account(&firm).map_or(0, |b| b.available);
            // One incremental batch per day, capped by earnings actually received.
            let projected = signal.margin.min(result as f64 / REVIEW_DAYS as f64);
            let annual_rate_bp = 800;
            let Some(principal) = expansion_principal(price, cash, signal.working_reserve, projected, annual_rate_bp) else {
                continue;
            };
            if principal > 0 && self.private_credit().banks.is_empty() {
                continue;
            }
            candidates.push((
                signal.gap * (1. + signal.premium) * projected / price as f64,
                id.clone(),
                plant.polity.clone(),
                signal.center,
                price,
                principal,
                annual_rate_bp,
            ));
        }
        // Limited domestic bank reserves go to the most valuable feasible proposals first.
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, borrower, unit, center, price, principal, annual_rate_bp) in candidates {
            // Earlier orders in this batch may already have bought the last machine.
            let Ok((_, invoice)) = self.macro_economy.credit_spot_quote(&unit, &center, "machinery", 1000) else {
                continue;
            };
            let plant = &self.enterprise_opening.industry[self.organization(&borrower).unwrap().firm.as_ref().unwrap()];
            let site = self.private_credit().sites.get(&borrower);
            if invoice != price || site.map_or(plant.daily_capacity, |s| s.daily_capacity) >= 1000
                || site.is_some_and(|s| s.equipment_value > crate::formal_ledger::MAX_AMOUNT - invoice)
            {
                continue;
            }
            let key = format!("ai_{}_{}", borrower.trim_start_matches("organization:"), day);
            if principal == 0 {
                self.expand_with_retained_earnings(&format!("machine:{key}"), &borrower)?;
                continue;
            }
            for lender in banks.get(&unit).into_iter().flatten() {
                let order = LoanOrder {
                    id: key.clone(),
                    lender: lender.clone(),
                    borrower: borrower.clone(),
                    principal,
                    annual_rate_bp,
                    period_days: REVIEW_DAYS as u32,
                    periods: 4,
                    purpose: LoanPurpose::Expansion,
                };
                if self.request_enterprise_loan(order).is_ok() {
                    self.invest_enterprise_loan(&format!("machine:{key}"), &key, "machinery", 1000)?;
                    break;
                }
            }
        }
        for id in &batch.plants {
            if !retrieving.contains(id) {
                let lenders = self.organization(id).and_then(|o| banks.get(&o.unit)).map(Vec::as_slice).unwrap_or_default();
                self.review_working_capital(id, lenders)?;
            }
        }
        Ok(())
    }
}


/// Four equal principal installments. Keep operating funds liquid and require both
/// trailing earnings and the marginal batch to cover the first payment with headroom.
fn expansion_principal(price: i64, cash: i64, reserve: i64, daily_profit: f64, annual_rate_bp: u16) -> Option<i64> {
    let contribution = (cash - reserve).max(0).min(cash / 2);
    let principal = (price - contribution).max(0);
    let rate = f64::from(annual_rate_bp) / 10_000.;
    let service = principal as f64 * (0.25 + rate * REVIEW_DAYS as f64 / 365.);
    let affordable = daily_profit * 365. > 2. * rate * price as f64
        && daily_profit * REVIEW_DAYS as f64 >= 1.5 * service
        && (cash + principal - price) as f64 >= service;
    affordable.then_some(principal)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expansion_borrows_only_a_covered_shortfall_at_a_supported_return() {
        assert_eq!(expansion_principal(1000, 3000, 1000, 20., 800), Some(0));
        assert_eq!(expansion_principal(1000, 800, 500, 20., 800), Some(700));
        assert_eq!(expansion_principal(1000, 800, 500, 0.1, 800), None);
        assert_eq!(expansion_principal(1000, 800, 500, 5., 800), None);
        assert_eq!(expansion_principal(1000, 100, 500, 20., 800), None);
    }
}
