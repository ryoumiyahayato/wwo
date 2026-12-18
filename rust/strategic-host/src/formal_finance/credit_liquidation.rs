//! Realized inventory and installed-equipment sales for an insolvency estate.
use super::{private_credit::{EnterpriseStatus, EquipmentDisposal, PrivateCredit}, invalid, InitialWorld, MINUTES_PER_DAY};
use crate::formal_ledger::{Ledger, MAX_AMOUNT};
use std::io;

/// Convert exactly the local purchaser's payment into the formal ledger. The
/// market receipt balance is only a bridge; existing sellers retain every unit.
fn pay_liquidation_purchase(credit: &mut PrivateCredit, ledger: &mut Ledger, market: &mut crate::formal_macro::Market, due: i64,
    suffix: &str, to: &str, amount: i64, minute: i64, kind: &str, estate: &str) -> io::Result<bool> {
    let id = format!("private_credit:{suffix}");
    let from = format!("account:market_receipts:{}", market.id);
    if credit.flows.contains_key(&id) {
        return credit.pay(ledger, suffix, &from, to, amount, minute, kind, estate);
    }
    let case = credit.cases.get(estate).ok_or_else(|| invalid("unknown liquidation estate"))?;
    if !(1..=MAX_AMOUNT).contains(&amount) || case.proceeds > MAX_AMOUNT - amount {
        return Err(invalid("liquidation proceeds exceed numeric bounds"));
    }
    market.pay_order(ledger, amount, due, &id, minute, |ledger, _| {
        if credit.pay(ledger, suffix, &from, to, amount, minute, kind, estate)? {
            Ok(())
        } else {
            // Never leave a reserve conversion behind for an already posted sale.
            Err(invalid("liquidation payment was already posted"))
        }
    })?;
    Ok(true)
}

impl InitialWorld {
    /// Dispose of one asset, possibly owned by another firm's liquidation estate.
    /// The caller retains control of creditor distributions and case closure.
    pub(crate) fn liquidate_enterprise_assets(&mut self, asset: &str, estate: &str, day: i64) -> io::Result<bool> {
        let site = self.finance.private_credit.sites.get(asset)
            .ok_or_else(|| invalid("unknown liquidating asset"))?;
        let case = self.finance.private_credit.cases.get(estate)
            .ok_or_else(|| invalid("liquidation owner has no bankruptcy case"))?;
        // A backdated lot would post at the ledger's current minute under
        // an older sale ID, bypassing the one-lot-per-day replay guard.
        if day != self.clock.current_day() || day < case.opened_day
            || !matches!(site.status, EnterpriseStatus::Liquidating | EnterpriseStatus::Closed)
            || asset != estate && (site.liquidation_estate.as_deref() != Some(estate)
                || !case.controlled_sites.contains(asset))
            || asset == estate && site.liquidation_estate.is_some() {
            return Err(invalid("asset is not in the specified liquidation estate"));
        }
        let plant = self.enterprise_opening.industry.get(&site.firm)
            .ok_or_else(|| invalid("unknown liquidating plant"))?;
        let plant = self.enterprises.lines.get(&site.firm).map_or(plant, |l| &l.plant).clone();
        let equipment_quantity = site.peak_capacity.checked_mul(1000)
            .filter(|n| (1..=MAX_AMOUNT).contains(n))
            .ok_or_else(|| invalid("invalid installed equipment quantity"))?;
        let equipment_value = site.equipment_value;
        let disposed_quantity: i128 = site.equipment_disposals.values().map(|d| i128::from(d.quantity_milli)).sum();
        let disposed_book: i128 = site.equipment_disposals.values().map(|d| i128::from(d.book_value)).sum();
        if !(0..=i128::from(equipment_quantity)).contains(&disposed_quantity)
            || !(0..=i128::from(equipment_value)).contains(&disposed_book)
            || !(0..=MAX_AMOUNT).contains(&equipment_value) {
            return Err(invalid("invalid equipment disposal balance or date"));
        }
        let estate_site = self.finance.private_credit.sites.get(estate)
            .ok_or_else(|| invalid("unknown liquidation owner"))?;
        let to = self.ledger.default_account(&estate_site.firm)
            .ok_or_else(|| invalid("liquidation estate has no account"))?.account_id.to_owned();
        if site.status == EnterpriseStatus::Closed {
            if disposed_quantity != i128::from(equipment_quantity) || disposed_book != i128::from(equipment_value)
                || plant.inputs.keys().any(|good| self.enterprises.opening_balance(&plant, good)
                    + site.prepaid_materials_milli.get(good).copied().unwrap_or(0)
                    > site.disposed_materials_milli.get(good).copied().unwrap_or(0)) {
                return Err(invalid("closed asset still owns undisposed property"));
            }
            return Ok(true);
        }
        let center = self.credit_center(&plant)?;
        let minute = self.ledger.last_minute().max(day * MINUTES_PER_DAY);
        let mut complete = true;
        let materials: std::collections::BTreeSet<_> = plant.inputs.keys().chain(plant.initial_materials().keys())
            .chain(site.prepaid_materials_milli.keys()).cloned().collect();
        for good in &materials {
            let site = &self.finance.private_credit.sites[asset];
            let offered = (self.enterprises.opening_balance(&plant, good)
                + site.prepaid_materials_milli.get(good).copied().unwrap_or(0)
                - site.disposed_materials_milli.get(good).copied().unwrap_or(0)).max(0);
            if offered == 0 { continue; }
            let suffix = format!("inventory:{asset}:{good}:{day}");
            if let Some(flow) = self.finance.private_credit.flows.get(&format!("private_credit:{suffix}")) {
                if flow.reference != estate { return Err(invalid("inventory sale belongs to another estate")); }
                // A funded partial lot may be retried after cash arrives, but the
                // next lot needs a new day and therefore a new payment identity.
                complete = false;
                continue;
            }
            let credit = &mut self.finance.private_credit;
            let ledger = &mut self.ledger;
            let (sold, amount) = self.macro_economy.credit_liquidation_sale(&plant.polity, &center, good, offered, ledger,
                |ledger, market, due, amount| pay_liquidation_purchase(credit, ledger, market, due, &suffix, &to, amount, minute, "goods", estate))?;
            if sold > 0 {
                *credit.sites.get_mut(asset).unwrap().disposed_materials_milli.entry(good.clone()).or_default() += sold;
                credit.cases.get_mut(estate).unwrap().proceeds += amount;
            }
            complete &= sold == offered;
        }

        // New estates sell the installed plant intact. Only pre-auction slots
        // with the legacy disposal contract may sell machinery as inventory.
        if self.finance.auctions.active.contains_key(estate) { return Ok(complete); }
        let offered = equipment_quantity - disposed_quantity as i64;
        if offered == 0 { return Ok(complete); }
        if let Some(record) = self.finance.private_credit.sites[asset].equipment_disposals.get(&day) {
            if record.estate != estate { return Err(invalid("equipment disposal belongs to another estate")); }
            return Ok(false);
        }
        let suffix = format!("equipment:{asset}:{day}");
        if self.finance.private_credit.flows.contains_key(&format!("private_credit:{suffix}")) {
            return Err(invalid("equipment payment lacks its physical disposal record"));
        }
        let price = self.macro_economy.local.get(&center).and_then(|n| n.goods.get("machinery"))
            .ok_or_else(|| invalid("liquidation market has no machinery quote"))?.price_centimes;
        let credit = &mut self.finance.private_credit;
        let ledger = &mut self.ledger;
        let (sold, amount) = self.macro_economy.credit_liquidation_sale(&plant.polity, &center, "machinery", offered, ledger,
            |ledger, market, due, amount| pay_liquidation_purchase(credit, ledger, market, due, &suffix, &to, amount, minute, "asset_trade", estate))?;
        if sold > 0 {
            let cumulative_book = i128::from(equipment_value) * (disposed_quantity + i128::from(sold))
                / i128::from(equipment_quantity);
            credit.sites.get_mut(asset).unwrap().equipment_disposals.insert(day, EquipmentDisposal {
                estate: estate.to_owned(), quantity_milli: sold, unit_price: price,
                book_value: (cumulative_book - disposed_book) as i64, proceeds: amount, minute,
            });
            credit.cases.get_mut(estate).unwrap().proceeds += amount;
        }
        Ok(complete && sold == offered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{finance::private_credit::{BankPolicy, LoanOrder, LoanPurpose}, WorldBootstrap};
    use std::collections::BTreeMap;

    const BANK: &str = "organization:civic_us_morgan";
    const FOREST: &str = "organization:finch_pruyn_forest";
    const FOREST_FIRM: &str = "firm:finch_pruyn_forest";

    #[test]
    fn liquidation_sale_uses_local_cash_and_preserves_pending_seller_receipts() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let plant = world.enterprise_opening.industry[FOREST_FIRM].clone();
        let center = world.credit_center(&plant).unwrap();
        let market = world.macro_economy.markets()[&plant.polity].id.clone();
        let seller = format!("account:market_receipts:{market}");
        world.ledger.ensure_market_seller(&market).unwrap();
        let buyer = world.named_people().find_map(|person| world.ledger.default_account(person)
            .filter(|a| a.available >= 73).map(|a| a.account_id.to_owned())).unwrap();
        // A prior, unrelated sale already obliges the national clearing account.
        world.ledger.transfer("pending_producer_sale", &buyer, &seller, 73, 0, "goods", &center).unwrap();
        world.macro_economy.add_test_producer_receipts(&center, 73);
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        local.producer_cash = 1_000.;
        local.goods.get_mut("machinery").unwrap().set_price(1_000.);
        let local_stock = local.goods["machinery"].inventory;
        let pending = local.receipts_due;
        let national_stock = world.macro_economy.markets()[&plant.polity].commodities["machinery"].inventory;
        let national_cash = world.ledger.market_cash(&market);
        let estate_cash = world.ledger.default_account(FOREST_FIRM).unwrap().cash;
        let ledger_cash = world.ledger.cash_conservation().0;
        let ledger = &mut world.ledger;
        let sold = world.macro_economy.credit_liquidation_sale(&plant.polity, &center, "machinery", 1_000, ledger, |ledger, market, due, amount| {
            assert_eq!(amount, 700);
            market.pay_order(ledger, amount, due, "local_liquidation_test", 0, |ledger, _| {
                ledger.transfer("local_liquidation_test", &seller, &plant.account(), amount, 0, "asset_trade", FOREST)
            })?;
            Ok(true)
        }).unwrap();
        assert_eq!(sold, (1_000, 700));
        let local = &world.macro_economy.local[&center];
        assert_eq!(local.producer_cash, 300.);
        assert_eq!(local.goods["machinery"].inventory, local_stock + 1.);
        assert_eq!(world.macro_economy.markets()[&plant.polity].commodities["machinery"].inventory, national_stock + 1.);
        assert_eq!(world.ledger.default_account(FOREST_FIRM).unwrap().cash, estate_cash + 700);
        assert_eq!(world.ledger.market_cash(&market), national_cash);
        assert_eq!(local.receipts_due, pending);
        // Count the physical pool and ledger independently of the ledger budget.
        assert_eq!(ledger_cash + 1_000, world.ledger.cash_conservation().0 + 300);
    }

    #[test]
    fn liquidation_sale_payment_replay_cannot_change_stock_or_cash() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let plant = world.enterprise_opening.industry[FOREST_FIRM].clone();
        let center = world.credit_center(&plant).unwrap();
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        local.producer_cash = 1_000.;
        local.goods.get_mut("machinery").unwrap().set_price(1_000.);
        let before = serde_json::to_value(&world.macro_economy.local).unwrap();
        let stock = world.macro_economy.markets()[&plant.polity].commodities["machinery"].inventory;
        let ledger = world.ledger.snapshot();
        assert_eq!(world.macro_economy.credit_liquidation_sale(&plant.polity, &center, "machinery", 1_000, &mut world.ledger,
            |_, _, _, amount| { assert_eq!(amount, 700); Ok(false) }).unwrap(), (0, 0));
        assert_eq!(serde_json::to_value(&world.macro_economy.local).unwrap(), before);
        assert_eq!(world.macro_economy.markets()[&plant.polity].commodities["machinery"].inventory, stock);
        assert_eq!(world.ledger.snapshot(), ledger);
    }

    fn forest_in_administration() -> (WorldBootstrap, InitialWorld, String) {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        world.register_commercial_bank(BANK, BankPolicy::default()).unwrap();
        let people: Vec<_> = world.named_people().filter_map(|person| world.ledger.default_account(person)
            .filter(|a| a.available >= 2_000).map(|_| person.to_owned())).take(7).collect();
        assert_eq!(people.len(), 7);
        for (i, person) in people.iter().enumerate() {
            world.subscribe_bank_capital(&format!("forest_subscription:{i}"), BANK, person, 2_000).unwrap();
        }
        let plant = world.enterprise_opening.industry[FOREST_FIRM].clone();
        assert!(plant.inputs.is_empty(), "the registered extraction site has no consumable input stock");
        let center = world.credit_center(&plant).unwrap();
        world.request_enterprise_loan(LoanOrder {
            id: "forest_equipment_loan".into(), lender: BANK.into(), borrower: FOREST.into(),
            principal: 2_000, annual_rate_bp: 1_000, period_days: 1, periods: 1, purpose: LoanPurpose::Expansion,
        }).unwrap();
        // The loan buys one indivisible machine. The extraction site's
        // opening catchment need not already hold a machine on its shelf.
        world.macro_economy.set_test_local_inventory(&center, "machinery", 1.);
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("machinery").unwrap().set_price(2_000.);
        let total = world.macro_economy.markets()[&plant.polity].commodities["machinery"].inventory;
        world.invest_enterprise_loan("forest_extra_machine", "forest_equipment_loan", "machinery", 1_000).unwrap();
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, 0.);
        assert_eq!(world.macro_economy.markets()[&plant.polity].commodities["machinery"].inventory, total - 1.);
        assert_eq!(world.ledger.default_account(FOREST_FIRM).unwrap().cash, 0);
        for _ in 0..3 {
            // An actual quote shock makes logging unprofitable; the ordinary
            // dispatcher records arrears before the legacy filing below.
            for good in plant.outputs.keys() {
                world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
            }
            world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        }
        super::super::credit_tests::legacy_administration(&mut world,FOREST);
        assert_eq!(world.private_credit().sites[FOREST].status, EnterpriseStatus::Administration);
        assert_eq!(world.private_credit().sites[FOREST].peak_capacity, 3);
        assert_eq!(world.private_credit().sites[FOREST].equipment_value, 22_000);
        world.validate_private_credit().unwrap();
        (bootstrap, world, center)
    }

    #[test]
    fn input_free_plant_disposes_installed_equipment_and_native_retry_is_idempotent() {
        let (bootstrap, mut world, center) = forest_in_administration();
        let administered = world.snapshot();
        assert!(world.liquidate_enterprise_assets(FOREST, FOREST, world.clock.current_day()).is_err());
        assert_eq!(world.snapshot(), administered, "administration alone does not authorize an asset sale");
        world.begin_enterprise_liquidation(FOREST).unwrap();
        let day = world.clock.current_day();
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        local.producer_cash = 1_000.;
        local.goods.get_mut("machinery").unwrap().set_price(1_000.);
        let stock = local.goods["machinery"].inventory;
        let cash = world.ledger.default_account(FOREST_FIRM).unwrap().cash;
        assert!(!world.liquidate_enterprise_assets(FOREST, FOREST, day).unwrap());
        let site = &world.private_credit().sites[FOREST];
        assert_eq!(site.status, EnterpriseStatus::Liquidating);
        assert!(site.disposed_materials_milli.is_empty());
        let disposal = &site.equipment_disposals[&day];
        assert_eq!(disposal.quantity_milli, 1_428);
        assert_eq!(disposal.book_value, 10_472);
        assert_eq!(disposal.proceeds, 999);
        assert_eq!(world.private_credit().cases[FOREST].proceeds, 999);
        assert_eq!(world.ledger.default_account(FOREST_FIRM).unwrap().cash, cash + 999);
        assert_eq!(world.macro_economy.local[&center].producer_cash, 1.);
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, stock + 1.428);
        world.validate_private_credit().unwrap();

        for restore in [false, true] {
            if restore { world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap(); }
            let ledger = world.ledger.snapshot();
            let credit = serde_json::to_value(world.private_credit()).unwrap();
            let local = serde_json::to_value(&world.macro_economy.local).unwrap();
            assert!(!world.liquidate_enterprise_assets(FOREST, FOREST, day).unwrap());
            assert_eq!(world.ledger.snapshot(), ledger);
            assert_eq!(serde_json::to_value(world.private_credit()).unwrap(), credit);
            assert_eq!(serde_json::to_value(&world.macro_economy.local).unwrap(), local);
        }
    }

    #[test]
    fn input_free_plant_is_fully_disposed_only_after_its_equipment_is_transferred() {
        let (bootstrap, mut world, center) = forest_in_administration();
        world.begin_enterprise_liquidation(FOREST).unwrap();
        let day = world.clock.current_day();
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        local.producer_cash = 3_000.;
        local.goods.get_mut("machinery").unwrap().set_price(1_000.);
        let stock = local.goods["machinery"].inventory;
        assert!(world.liquidate_enterprise_assets(FOREST, FOREST, day).unwrap());
        let record = &world.private_credit().sites[FOREST].equipment_disposals[&day];
        assert_eq!(record.quantity_milli, 3_000);
        assert_eq!(record.book_value, 22_000);
        assert_eq!(record.proceeds, 2_100);
        assert_eq!(world.macro_economy.local[&center].producer_cash, 900.);
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, stock + 3.);
        assert_eq!(world.private_credit().sites[FOREST].status, EnterpriseStatus::Liquidating);
        assert!(world.private_credit().cases[FOREST].resolved_day.is_none(), "the caller owns case closure");
        world.validate_private_credit().unwrap();
        world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        let before = world.snapshot();
        assert!(world.liquidate_enterprise_assets(FOREST, FOREST, day).unwrap());
        assert_eq!(world.snapshot(), before);
    }

    #[test]
    fn legacy_closed_input_free_plant_recovers_unsold_equipment_once() {
        let (bootstrap, mut world, center) = forest_in_administration();
        let day = world.clock.current_day();
        // Reproduce the old Closed meaning explicitly: its input-only disposal
        // loop had no rows, wrote off the loan, and closed without a machine sale.
        // This is a legacy-format fixture, not the current liquidation path.
        let remaining = world.private_credit().loans["forest_equipment_loan"].remaining_principal;
        assert!(remaining > 0);
        world.finance.private_credit.distribute_estate(&mut world.ledger, FOREST, day, true).unwrap();
        let site = world.finance.private_credit.sites.get_mut(FOREST).unwrap();
        site.status = EnterpriseStatus::Closed;
        site.daily_capacity = 0;
        site.retained_workers_bp = 0;
        site.employed = 0;
        site.staffed_positions = 0;
        site.original_equity_extinguished = true;
        assert!(site.equipment_disposals.is_empty());
        world.enterprises.stopped.insert(FOREST_FIRM.into());
        world.enterprises.equity.remove(FOREST);
        let case = world.finance.private_credit.cases.get_mut(FOREST).unwrap();
        case.workers_released = case.workers_at_filing;
        case.resolved_day = Some(day);
        assert_eq!(case.proceeds, 0);
        assert_eq!(case.principal_written_off, remaining);
        let mut legacy = world.snapshot();
        let credit = legacy["finance"]["private_credit"].as_object_mut().unwrap();
        credit.remove("liquidation_revision");
        for site in credit.get_mut("sites").unwrap().as_object_mut().unwrap().values_mut() {
            let site = site.as_object_mut().unwrap();
            site.remove("equipment_disposals");
            site.remove("liquidation_estate");
        }
        for case in credit.get_mut("cases").unwrap().as_object_mut().unwrap().values_mut() {
            let case = case.as_object_mut().unwrap();
            for field in ["equity_snapshot", "equity_returned", "unclaimed_equity", "controlled_sites",
                "controlled_workers_released", "legacy_resolved_day"] {
                case.remove(field);
            }
        }
        let ledger = world.ledger.snapshot();
        let stock = world.macro_economy.local[&center].goods["machinery"].inventory;
        world = bootstrap.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
        assert_eq!(world.private_credit().sites[FOREST].status, EnterpriseStatus::Liquidating);
        assert!(world.private_credit().sites[FOREST].equipment_disposals.is_empty());
        assert_eq!(world.private_credit().cases[FOREST].legacy_resolved_day, Some(day));
        assert_eq!(world.private_credit().cases[FOREST].resolved_day, None);
        assert_eq!(world.private_credit().cases[FOREST].proceeds, 0);
        assert_eq!(world.ledger.snapshot(), ledger, "migration cannot invent auction receipts");
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, stock);

        let migrated_credit = serde_json::to_value(world.private_credit()).unwrap();
        world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(world.private_credit()).unwrap(), migrated_credit);
        assert_eq!(world.ledger.snapshot(), ledger);
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        local.producer_cash = 3_000.;
        local.goods.get_mut("machinery").unwrap().set_price(1_000.);
        assert!(world.liquidate_enterprise_assets(FOREST, FOREST, day).unwrap());
        assert_eq!(world.private_credit().sites[FOREST].equipment_disposals[&day].quantity_milli, 3_000);
        assert_eq!(world.private_credit().cases[FOREST].proceeds, 2_100);
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, stock + 3.);
        world.validate_private_credit().unwrap();
        world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        let sold = world.snapshot();
        assert!(world.liquidate_enterprise_assets(FOREST, FOREST, day).unwrap());
        assert_eq!(world.snapshot(), sold);
    }
}
