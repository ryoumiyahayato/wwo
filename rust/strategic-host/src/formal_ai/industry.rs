//! Demand and physical feasibility are assessed at the same catchment that settles the plant.
use super::super::finance::private_credit::{BankPolicy, BankStatus, EnterpriseStatus, LoanOrder, LoanPurpose};
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_enterprise::IndustrialPlant, formal_ledger::Ledger, formal_macro::MacroEconomy};

pub(in crate::formal_bootstrap) struct Opportunity {
    pub center: String,
    pub premium: f64,
    pub gap: f64,
    pub margin: f64,
    pub high_margin: bool,
    pub feasible: bool,
    pub can_restart: bool,
    pub glut: bool,
    pub working_reserve: i64,
}

// Gameplay estimates per installed daily batch and four-week service interval,
// in milli-units. These are independent repairs, consumed at delivery. A whole
// machine is a separate investment and must go through the capacity register.
const UPKEEP: [(&str, i64); 4] = [("coal", 50), ("pig_iron", 10), ("lumber", 20), ("steel", 10)];

fn service_plant(
    ledger: &mut Ledger, market: &mut MacroEconomy, plant: &IndustrialPlant,
    center: &str, capacity: i64, minute: i64, mut budget: i64,
) -> io::Result<()> {
    let seller = market.markets()[&plant.polity].id.clone();
    let to = format!("account:market_receipts:{seller}");
    let from = plant.account();
    let prefix = format!("upkeep:{}:{}", plant.firm(), minute / MINUTES_PER_DAY);
    for (good, per_line) in UPKEEP {
        let quantity = per_line * capacity;
        let id = format!("{prefix}:{good}");
        // Ledger transfers are idempotent, but a second stock withdrawal is not.
        if ledger.payment(&id).is_some() { continue; }
        let Ok((_, cost)) = market.credit_spot_quote(&plant.polity, center, good, quantity) else {
            continue;
        };
        if cost <= 0 || cost > budget { continue; }
        ledger.ensure_market_seller(&seller)?;
        market.credit_purchase(&plant.polity, center, good, quantity, |amount| {
            ledger.transfer(&id, &from, &to, amount, minute, "goods", good)
        })?;
        budget -= cost;
    }
    Ok(())
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn industrial_opportunity(
        &self, plant: &IndustrialPlant, crisis: &super::super::dynamic_crises::IndustryEffects<'_>,
    ) -> Option<Opportunity> {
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
        let mut revenue = 0.;
        let mut glut = true;
        let wage_bp = crisis.wage_bp(plant.district_id);
        let mut value = -self.macro_economy.industrial_wage_bill(plant, &center, plant.workers_per_batch, wage_bp);
        let batches = plant.daily_capacity as f64 * REVIEW_DAYS as f64;
        let mut working_cost = -value * batches;
        let mut feasible = !self
            .administration()
            .get(plant.district_id)
            .is_some_and(|s| s.contested) && !crisis.strikes(plant.district_id);
        let mut can_restart = feasible && plant.daily_capacity > 0;
        for (good, qty) in &plant.outputs {
            let row = local.goods.get(good)?;
            let (turnover, open) = self.macro_economy.commissioned_orders(&center, good);
            let orders = turnover + open;
            let missing = self.macro_economy.commissioning_shortfall(&center, good);
            gap = gap.max((missing / orders.max(1.)).clamp(0., 1.));
            premium = premium.max(row.unit_price() / domestic.get(good)?.unit_price() - 1.);
            glut &= missing <= 0.;
            let sales = row.unit_price() * *qty as f64 / 1000.;
            revenue += sales;
            value += sales;
        }
        if plant.inputs.is_empty() {
            let primary = &crate::formal_population::workforce::production_recipe(&plant.recipe)?
                .outputs
                .first()?
                .commodity_id;
            let good = self.macro_economy.commodity_index(primary)?;
            let required = (plant.outputs[primary] * (1 + plant.daily_capacity)) as u64;
            can_restart &= self.district_resources.districts.get(&plant.district_id)
                .is_some_and(|d| d.supports_working_capacity(good, plant.outputs[primary] as u64));
            feasible &= self.district_resources.districts.get(&plant.district_id)
                .is_some_and(|d| d.supports_working_capacity(good, required));
        }
        for (good, qty) in &plant.inputs {
            let row = local.goods.get(good)?;
            let stock = row.inventory * 1000. + plant.remaining_material_milli(good, completed) as f64;
            can_restart &= stock >= *qty as f64;
            feasible &= stock >= *qty as f64 * (plant.daily_capacity + 1) as f64;
            let prepaid = plant.remaining_material_milli(good, completed) as f64;
            let price = self.macro_economy.industrial_input_price(&center, good);
            working_cost += price * (batches * *qty as f64 - prepaid).max(0.) / 1000.;
            value -= price * *qty as f64 / 1000.;
        }
        Some(Opportunity {
            center,
            gap,
            premium,
            margin: value,
            // Fast review assumption: keep at least 20% of sales after
            // replacing every input at landed cost and paying the crew.
            high_margin: value > 0. && value >= revenue * 0.20,
            working_reserve: working_cost.ceil() as i64,
            feasible,
            can_restart,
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
        let crisis = self.dynamic_crises.industry_effects(day);
        let mut distressed = Vec::new();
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
            let Some(mut signal) = self.industrial_opportunity(plant, &crisis) else {
                continue;
            };
            let firm = plant.firm();
            let result = self.ledger.operating_result(&plant.account(), day - REVIEW_DAYS + 1);
            let previous = if day >= 2 * REVIEW_DAYS {
                self.ledger.operating_result(&plant.account(), day - 2 * REVIEW_DAYS + 1) - result
            } else { 0 };
            let repeated_loss = result < 0 && previous < 0;
            if self.supply_mandate(plant, id, &signal.center).is_some() {
                // The next shift rechecks the appropriation against actual lots.
                continue;
            }
            if repeated_loss && self.ledger.default_account(&firm).is_some_and(|a| a.cash == 0) {
                if let Some(shortfall) = self.uncovered_losses(&firm, previous, result) {
                    let recovery = signal.margin > 0. && signal.gap > 0. && signal.can_restart;
                    distressed.push((plant.clone(), shortfall, recovery));
                    continue;
                }
            }
            let eligible = previous > 0 && result > 0 && signal.margin > 0.
                && !busy.contains(id) && !self.enterprises.stopped.contains(&firm)
                && !self.enterprises.industry_restart_limits.contains_key(&firm);
            // Service existing equipment even when all output orders are filled.
            // Keep four weeks of wages and inputs, and spend at most a quarter
            // of the smaller of two consecutive realized surpluses.
            let cash = self.ledger.default_account(&firm).map_or(0, |b| b.available);
            let budget = i128::from(cash - signal.working_reserve).min(previous.min(result) / 4);
            if eligible && budget > 0 && signal.can_restart {
                let capacity = self.private_credit().sites.get(id).map_or(plant.daily_capacity, |s| s.daily_capacity);
                service_plant(&mut self.ledger, &mut self.macro_economy, plant, &signal.center,
                    capacity, self.clock.snapshot().total_minutes, budget as i64)?;
                // Servicing may consume a production input needed for expansion.
                let Some(updated) = self.industrial_opportunity(plant, &crisis) else { continue };
                signal = updated;
            }
            let recovery = signal.margin > 0. && signal.gap > 0. && signal.can_restart;
            // The firm receives only a positive net wholesale payout. Its ledger
            // can therefore show zero while its producer pool bears a current
            // operating loss; review that margin directly at this AI boundary.
            if signal.glut || signal.margin <= 0. || repeated_loss && !recovery {
                self.enterprises.set_operating(&firm, false);
                continue;
            }
            // Old losses restrict expansion below, but must not veto a currently
            // profitable, demanded and physically possible recovery batch.
            if self.enterprises.stopped.contains(&firm) && recovery {
                self.enterprises.set_operating(&firm, true);
                self.enterprises.industry_restart_limits.insert(firm.clone(), 1);
            }
            if !eligible || !signal.feasible || signal.gap <= 0. { continue; }
            let result = self.ledger.operating_result(&plant.account(), day - REVIEW_DAYS + 1);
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
        for (plant, shortfall, recovery) in distressed {
            self.resolve_private_distress(&plant, shortfall, recovery)?;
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
    if cash <= reserve { return None; }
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
    use crate::{formal_bootstrap::WorldBootstrap, formal_save::{read_native_slot, write_native_slot}};
    use serde_json::json;

    fn advance_day(world: &mut InitialWorld) {
        let day = world.clock.current_day();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock.current_day(), day + 1);
        let (cash, base) = world.ledger.cash_conservation();
        assert_eq!(cash - base, 0, "day {}", day + 1);
    }

    #[test]
    fn industrial_reinvestment_thirty_days_and_cold_replay() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        // First double-window review falls on day 56.
        for _ in 0..54 { advance_day(&mut world); }
        let path = std::env::temp_dir().join(format!("wwo-upkeep-{}.json", std::process::id()));
        write_native_slot(&path, &world).unwrap();
        for _ in 0..30 { advance_day(&mut world); }
        let mut totals = BTreeMap::<String, (usize, i64)>::new();
        for (firm, plant) in &world.enterprise_opening.industry {
            let seller = &world.macro_economy.markets()[&plant.polity].id;
            for r in world.ledger.personal_receipts(firm).take_while(|r| r.minute > 54 * MINUTES_PER_DAY) {
                let good = if r.id.starts_with("upkeep:") { r.reference }
                    else if r.id.starts_with("private_credit:investment:machine:ai_") { "machinery" }
                    else { continue };
                assert!(!r.incoming);
                assert!(world.ledger.has_payment(r.id, &plant.account(), &format!("account:market_receipts:{seller}"),
                    r.amount, r.kind, r.reference));
                let row = totals.entry(good.to_owned()).or_default();
                row.0 += 1;
                row.1 += r.amount;
                println!("{} {} {} {}", r.minute / MINUTES_PER_DAY, firm, good, r.amount);
            }
        }
        println!("days 55..84 {totals:?}");
        assert!(UPKEEP.iter().any(|(good, _)| totals.contains_key(*good)));
        assert!(totals.contains_key("machinery"));

        // Compare complete native saves without holding two large JSON trees.
        let end = path.with_extension("final.json");
        write_native_slot(&end, &world).unwrap();
        drop(world);
        let expected = std::fs::read(&end).unwrap();
        std::fs::remove_file(&end).unwrap();
        let mut resumed = read_native_slot(&path, &bootstrap).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(resumed.clock.current_day(), 54);
        let (cash, base) = resumed.ledger.cash_conservation();
        assert_eq!(cash, base);
        for _ in 0..30 { advance_day(&mut resumed); }
        write_native_slot(&end, &resumed).unwrap();
        let actual = std::fs::read(&end).unwrap();
        std::fs::remove_file(end).unwrap();
        assert!(expected == actual, "day 84 native saves differ after cold replay");
        println!("day 84 native saves identical ({} bytes)", actual.len());
    }

    #[test]
    fn upkeep_and_machinery_require_realized_profits_and_unreserved_cash() {
        let bootstrap = WorldBootstrap::load().unwrap();
        for case in ["loss", "reserved", "funded"] {
            let mut world = bootstrap.create("empire_of_japan").unwrap();
            let firm = "firm:carnegie_steel";
            let plant = world.enterprise_opening.industry[firm].clone();
            let center = world.credit_center(&plant).unwrap();
            let seller = world.macro_economy.markets()[&plant.polity].id.clone();
            let batch = Batch { plants: vec![plant.organization()], ..Default::default() };
            for good in ["coal", "pig_iron", "lumber", "steel", "machinery"] {
                world.macro_economy.set_test_local_inventory(&center, good, 1000.);
            }
            // Two actual wholesale settlements. Keep the same profitable
            // forward quote in all three cases to isolate cash and history.
            for (prior, price) in [(0, 15_000.), (2, 5_000.)] {
                world.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY).unwrap();
                let node = world.macro_economy.local.get_mut(&center).unwrap();
                node.goods.get_mut("steel").unwrap().set_price(price);
                node.set_test_factory_order("steel", 100.);
                let made = world.macro_economy.process_industrial_materials(&plant, &center, prior, 2,
                    plant.workers_per_batch, &mut world.ledger, world.clock.snapshot().total_minutes).unwrap();
                assert_eq!(made, 2);
            }
            world.enterprises.industry_batches.as_mut().unwrap().insert(firm.into(), 4);
            let account = plant.account();
            let cash = world.ledger.default_account(firm).unwrap().available;
            if case == "reserved" {
                world.ledger.reserve("test:hold", &account, cash - 1).unwrap();
            }
            if case == "loss" {
                let to = format!("account:market_receipts:{seller}");
                world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("pig_iron").unwrap().set_price(240.);
                world.macro_economy.credit_purchase(&plant.polity, &center, "pig_iron", 400_000, |amount| {
                    world.ledger.transfer("test:materials", &account, &to, amount,
                        world.clock.snapshot().total_minutes, "goods", "pig_iron")
                }).unwrap();
            }
            let signal = world.industrial_opportunity(&plant, &world.dynamic_crises.industry_effects(56)).unwrap();
            assert!(signal.gap > 0. && signal.feasible && signal.margin > 0.);
            assert_eq!(world.ledger.operating_result(&account, 29) < 0, case == "loss");
            let before = world.ledger.default_account(firm).unwrap().available;
            let receipts = world.ledger.market_cash(&seller);
            let stock = world.macro_economy.local[&center].goods.clone();
            let conservation = world.ledger.cash_conservation();
            world.review_industrial_capital(&batch).unwrap();
            let after = world.ledger.default_account(firm).unwrap().available;
            assert_eq!(conservation.0, conservation.1);
            assert_eq!(world.ledger.cash_conservation(), conservation);
            assert_eq!(world.ledger.market_cash(&seller) - receipts, before - after);
            assert_eq!(world.private_credit().loans().count(), 0);
            let funded = case == "funded";
            assert_eq!(world.private_credit().investments.len(), usize::from(funded));
            let mut paid = 0;
            for (good, quantity) in UPKEEP.map(|(g, q)| (g, q * plant.daily_capacity))
                .into_iter().chain([("machinery", 1000)]) {
                let delta = stock[good].inventory - world.macro_economy.local[&center].goods[good].inventory;
                let expected = if funded { quantity as f64 / 1000. } else { 0. };
                assert!((delta - expected).abs() < 1e-9, "{case} {good}");
                let id = if good == "machinery" { "private_credit:investment:machine:ai_carnegie_steel_56".into() }
                    else { format!("upkeep:{firm}:56:{good}") };
                let payment = world.ledger.payment(&id);
                assert_eq!(payment.is_some(), funded, "{case} {good}");
                paid += payment.map_or(0, |r| r.amount);
            }
            assert_eq!(before - after, paid);
            if funded {
                assert!(paid > 0 && after >= signal.working_reserve);
                assert_eq!(world.private_credit().sites[&plant.organization()].daily_capacity, plant.daily_capacity + 1);
                println!("controlled settlement: firm {before} -> {after}, seller {receipts} -> {}, paid {paid}",
                    world.ledger.market_cash(&seller));
            } else {
                assert_eq!(after, before);
            }
        }
    }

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
        input.set_price(1.);
        let output = node.goods.get_mut("steel").unwrap();
        output.inventory = 0.;
        output.produced = 0.;
        output.demanded = 100.;
        output.unmet = 100.;
        output.set_price(10_000.);
        node.set_test_factory_order("steel", 100.);
        let batch = Batch { plants: vec![owner.into()], ..Default::default() };
        let before = world.private_credit().investments.len();
        for (stock, should_restart) in [(0.999, false), (1., true)] {
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("iron_ore").unwrap().inventory = stock;
            world.enterprises.set_operating(firm, false);
            let signal = world.industrial_opportunity(&plant, &world.dynamic_crises.industry_effects(world.clock.current_day())).unwrap();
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
    fn expansion_borrows_only_a_covered_shortfall_at_a_supported_return() {
        assert_eq!(expansion_principal(1000, 3000, 1000, 20., 800), Some(0));
        assert_eq!(expansion_principal(1000, 800, 500, 20., 800), Some(700));
        assert_eq!(expansion_principal(1000, 800, 500, 0.1, 800), None);
        assert_eq!(expansion_principal(1000, 800, 500, 5., 800), None);
        assert_eq!(expansion_principal(1000, 100, 500, 20., 800), None);
        assert_eq!(expansion_principal(1000, 500, 500, 50., 800), None);
    }
}
