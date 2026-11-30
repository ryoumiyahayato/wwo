//! Demand and physical feasibility are assessed at the same catchment that settles the plant.
use super::super::finance::private_credit::{BankPolicy, BankStatus, EnterpriseStatus, LoanOrder, LoanPurpose};
use super::*;
use crate::formal_enterprise::IndustrialPlant;

// Existing commodity stock horizons range from weeks to months. A healthy
// target buffer must not trigger the old universal 28-day shutdown threshold.
// Stop above 125% of the published buffer; resume below the buffer, when a
// real profitable batch is feasible. This gap prevents policy oscillation.
const EXCESS_STOCK_MULTIPLIER: f64 = 1.25;

pub(in crate::formal_bootstrap) struct Opportunity {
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
    pub(in crate::formal_bootstrap) fn industrial_opportunity(&self, plant: &IndustrialPlant) -> Option<Opportunity> {
        let center = self.credit_center(plant).ok()?;
        let local = self.macro_economy.local.get(&center)?;
        let domestic = &self.macro_economy.markets().get(&plant.polity)?.commodities;
        let completed = self
            .enterprises
            .industry_batches
            .as_ref()
            .and_then(|rows| rows.get(&plant.firm()))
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
        let mut needs_replenishment = false;
        let day = self.clock.current_day();
        let wage_bp = self.dynamic_crises.wage_bp(plant.district_id, day);
        let operator = self.private_credit().sites.get(&plant.organization())
            .map_or_else(|| plant.organization(), |site| site.operator.clone());
        let technology = self.catchment_productivity(&plant.polity, &center);
        let crew = self.macro_economy.industrial_crew_per_batch(
            plant, technology, self.dynamic_crises.industry_bonus(&operator));
        let mut value = -self.macro_economy.industrial_wage_bill(plant, crew, wage_bp);
        let batches = plant.daily_capacity as f64 * REVIEW_DAYS as f64;
        let mut working_cost = -value * batches;
        let mut feasible = !self
            .administration()
            .get(plant.district_id)
            .is_some_and(|s| s.contested) && !self.dynamic_crises.strikes(plant.district_id, day);
        // Restarting an existing line needs one batch. Expanding it still needs
        // the current capacity plus the additional batch; actual settlement
        // separately rechecks labor, hours, paid throughput and real resources.
        let mut can_restart = feasible && plant.daily_capacity > 0;
        for (good, qty) in &plant.outputs {
            let row = local.goods.get(good)?;
            let orders = row.demanded
                + row.exports
                + local.input_orders.get(good).copied().unwrap_or(0.)
                + local.export_bids.get(good).copied().unwrap_or(0.)
                + self.macro_economy.observed_paid_replenishment_order_at(&center, good);
            let width = orders.max(1.);
            let target_days = self.macro_economy.commodity_target_stock_days(good)?.max(1.);
            needs_replenishment |= orders > 0. && row.inventory < target_days * orders;
            gap = gap.max(((orders - row.produced - row.inventory / 7.).max(row.unmet) / width).clamp(0., 1.));
            premium = premium.max(row.price_centimes as f64 / domestic.get(good)?.price_centimes.max(1) as f64 - 1.);
            glut &= row.inventory > EXCESS_STOCK_MULTIPLIER * target_days * orders && row.unmet == 0.;
            value += row.price_centimes as f64 * *qty as f64 / 1000.;
        }
        if plant.inputs.is_empty() {
            let primary = &crate::formal_population::workforce::production_recipe(&plant.recipe)?
                .outputs
                .first()?
                .commodity_id;
            let good = self.macro_economy.commodity_index(primary)?;
            let per_batch = plant.outputs[primary] as u64;
            let resources = self.district_resources.districts.get(&plant.district_id);
            can_restart &= resources.is_some_and(|d| d.supports_working_capacity(good, per_batch));
            feasible &= resources.is_some_and(|d|
                d.supports_working_capacity(good, per_batch * (1 + plant.daily_capacity) as u64));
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
    use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
    use serde_json::json;

    #[test]
    fn a_ten_batch_factory_restarts_with_one_batch_of_inputs_without_expanding() {
        let mut bootstrap = WorldBootstrap::load().unwrap();
        let firm = "firm:carnegie_steel";
        let owner = "organization:carnegie_steel";
        let opening = Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap();
        let mut plant = serde_json::to_value(&opening.industry[firm]).unwrap();
        plant["daily_capacity"] = json!(10);
        plant["workers_per_batch"] = json!(1);
        plant["inputs"] = json!({"iron_ore": 1000});
        plant["outputs"] = json!({"steel": 1000});
        plant["opening_stock_milli"] = json!({});
        opening.industry.insert(firm.into(), serde_json::from_value(plant).unwrap());
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        world.clock.advance_minutes(28 * MINUTES_PER_DAY).unwrap();
        let plant = world.enterprise_opening.industry[firm].clone();
        let center = world.credit_center(&plant).unwrap();
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        let input = node.goods.get_mut("iron_ore").unwrap();
        input.inventory = 1.; // Exactly 1,000 milli-units, enough for one batch.
        input.price_centimes = 1;
        let output = node.goods.get_mut("steel").unwrap();
        output.inventory = 0.;
        output.produced = 0.;
        output.demanded = 100.;
        output.unmet = 100.;
        output.price_centimes = 10_000;
        let batch = Batch { plants: vec![owner.into()], ..Default::default() };
        let before = world.private_credit().investments.len();
        for (stock, should_restart) in [(0.999, false), (1., true)] {
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("iron_ore").unwrap().inventory = stock;
            world.enterprises.set_operating(firm, false);
            let signal = world.industrial_opportunity(&plant).unwrap();
            assert!(signal.margin > 0. && signal.gap > 0.);
            assert_eq!(signal.can_restart, should_restart);
            assert!(!signal.feasible, "one batch cannot justify an eleventh batch of capacity");
            world.review_industrial_capital(&batch).unwrap();
            assert_eq!(!world.enterprises.stopped.contains(firm), should_restart);
        }
        assert_eq!(world.enterprise_opening.industry[firm].daily_capacity, 10);
        assert_eq!(world.private_credit().investments.len(), before);
    }

    #[test]
    fn industrial_quote_uses_the_settlers_actual_catchment_technology_and_crew() {
        let mut world = crate::formal_bootstrap::WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let plant = world.industrial_plants()
            .find(|(p, _)| p.polity == "german_empire" && p.recipe == "machine_works").unwrap().0.clone();
        world.enterprises.industry_batches.get_or_insert_with(BTreeMap::new);
        let center = world.credit_center(&plant).unwrap();
        let inputs = world.local_economic_inputs(&BTreeMap::new());
        let actual_technology = inputs[&center].technology;
        let crew = world.macro_economy.industrial_crew_per_batch(
            &plant, actual_technology, world.dynamic_crises.industry_bonus(&plant.organization()));
        assert!(crew < plant.workers_per_batch,
            "the registered opening German technology provides a nontrivial regression case");
        let local = &world.macro_economy.local[&center];
        let value = |goods: &BTreeMap<String, i64>| goods.iter()
            .map(|(good, q)| local.goods[good].price_centimes as f64 * *q as f64 / 1000.)
            .sum::<f64>();
        let added_value = value(&plant.outputs) - value(&plant.inputs);
        let wage_bp = world.dynamic_crises.wage_bp(plant.district_id, world.clock.current_day());
        let expected = added_value - world.macro_economy.industrial_wage_bill(&plant, crew, wage_bp);
        let legacy = added_value - world.macro_economy.industrial_wage_bill(&plant, plant.workers_per_batch, wage_bp);
        let before = world.ledger.snapshot();
        let quote = world.industrial_opportunity(&plant).unwrap();
        assert!((quote.margin - expected).abs() < 1e-9);
        assert!(quote.margin > legacy);
        assert_eq!(world.ledger.snapshot(), before,
            "sharing production assumptions must not pay cash or produce stock during assessment");
    }

    #[test]
    fn one_existing_batch_can_be_feasible_without_the_full_expansion_scale() {
        let mut world = crate::formal_bootstrap::WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        world.enterprises.industry_batches.get_or_insert_with(BTreeMap::new);
        let mut proposal = world.industrial_plants().find(|(p, _)| p.firm() == "firm:fried_krupp").unwrap().0.clone();
        let center = world.credit_center(&proposal).unwrap();
        let stocks: BTreeMap<_, _> = world.macro_economy.local[&center].goods.iter()
            .map(|(id, row)| (id.clone(), row.inventory)).collect();
        let before = world.ledger.snapshot();
        assert!(world.industrial_opportunity(&proposal).unwrap().feasible);
        // Assess a larger proposed operating scale against the exact same owned
        // materials and market stock. Neither money nor inventory is edited.
        proposal.daily_capacity = 1000;
        let opportunity = world.industrial_opportunity(&proposal).unwrap();
        assert!(opportunity.can_restart);
        assert!(!opportunity.feasible);
        assert_eq!(world.ledger.snapshot(), before);
        assert_eq!(world.macro_economy.local[&center].goods.iter()
            .map(|(id, row)| (id.clone(), row.inventory)).collect::<BTreeMap<_, _>>(), stocks);
    }

    #[test]
    fn a_healthy_published_buffer_does_not_stop_a_factory_and_real_orders_restart_it() {
        let mut world = crate::formal_bootstrap::WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        world.advance_migrated_domains(2 * REVIEW_DAYS * crate::formal_clock::MINUTES_PER_DAY,
            &BTreeMap::new()).unwrap();
        let plant = world.industrial_plants()
            .find(|(p, _)| p.polity == "german_empire" && p.recipe == "coal_mine").unwrap().0.clone();
        let center = world.credit_center(&plant).unwrap();
        let good = plant.outputs.keys().next().unwrap().clone();
        let order = plant.outputs[&good] as f64 / 1000.;
        let days = world.macro_economy.commodity_target_stock_days(&good).unwrap();
        assert!(days > 28., "the real commodity buffer exposes the old shutdown mismatch");
        let base = world.macro_economy.crisis_base_price(&good).unwrap();
        let target = order * days;
        let set_stock = |world: &mut InitialWorld, inventory: f64| {
            let local = world.macro_economy.local.get_mut(&center).unwrap();
            local.input_orders.remove(&good);
            local.export_bids.remove(&good);
            let row = local.goods.get_mut(&good).unwrap();
            row.price_centimes = base;
            row.demanded = order;
            row.produced = order;
            row.exports = 0.;
            row.unmet = 0.;
            row.inventory = inventory;
        };
        let batch = Batch { plants: vec![plant.organization()], ..Default::default() };
        set_stock(&mut world, target);
        world.enterprises.set_operating(&plant.firm(), true);
        let signal = world.industrial_opportunity(&plant).unwrap();
        assert!(!signal.glut && !signal.needs_replenishment);
        let before = world.ledger.snapshot();
        world.review_industrial_capital(&batch).unwrap();
        assert!(!world.enterprises.stopped.contains(&plant.firm()),
            "a fully provisioned normal buffer is not an excess-stock crisis");

        set_stock(&mut world, 1.5 * target);
        world.review_industrial_capital(&batch).unwrap();
        assert!(world.enterprises.stopped.contains(&plant.firm()),
            "real excess inventory still suspends unnecessary shifts");

        set_stock(&mut world, target - order);
        let signal = world.industrial_opportunity(&plant).unwrap();
        assert!(signal.needs_replenishment && signal.can_restart && signal.margin > 0.);
        assert_eq!(signal.gap, 0., "buffer replenishment is not a shortage-led expansion proposal");
        world.review_industrial_capital(&batch).unwrap();
        assert!(!world.enterprises.stopped.contains(&plant.firm()),
            "an existing profitable line can resume without pretending expansion demand exists");
        assert_eq!(world.macro_economy.local[&center].goods[&good].inventory, target - order);
        assert_eq!(world.ledger.snapshot(), before,
            "reviewing or resuming a shift cannot manufacture output, income or a loan");
    }

    #[test]
    fn a_paid_machine_order_counts_as_replenishment_without_household_machine_demand() {
        let mut world = crate::formal_bootstrap::WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        world.enterprises.industry_batches.get_or_insert_with(BTreeMap::new);
        let plant = world.industrial_plants().find(|(p, _)| p.recipe == "machine_works").unwrap().0.clone();
        let center = world.credit_center(&plant).unwrap();
        let good = "machinery";
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        local.input_orders.remove(good);
        local.export_bids.remove(good);
        let row = local.goods.get_mut(good).unwrap();
        row.demanded = 0.;
        row.exports = 0.;
        row.unmet = 0.;
        row.inventory = 1.;
        let old = world.industrial_opportunity(&plant).unwrap();
        assert!(!old.needs_replenishment);
        let before = world.ledger.snapshot();
        world.macro_economy.set_paid_investment_orders(BTreeMap::from([
            (center, BTreeMap::from([(good.into(), 1.)]))]));
        let funded = world.industrial_opportunity(&plant).unwrap();
        assert!(funded.needs_replenishment && !funded.glut);
        assert_eq!(world.ledger.snapshot(), before,
            "observing an already-funded replenishment order is not a second purchase");
    }

    #[test]
    fn expansion_borrows_only_a_covered_shortfall_at_a_supported_return() {
        assert_eq!(expansion_principal(1000, 3000, 1000, 20., 800), Some(0));
        assert_eq!(expansion_principal(1000, 800, 500, 20., 800), Some(700));
        assert_eq!(expansion_principal(1000, 800, 500, 0.1, 800), None);
        assert_eq!(expansion_principal(1000, 800, 500, 5., 800), None);
        assert_eq!(expansion_principal(1000, 100, 500, 20., 800), None);
    }
}
