//! Full native-world test: real registered firms, local markets, shipping and daily dispatch.
//! Opening bank subscriptions use existing industrial earnings, never test-created cash.
use super::{private_credit::*, *};
use crate::formal_bootstrap::WorldBootstrap;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const BANKS: [&str; 2] = ["organization:civic_us_morgan", "organization:civic_jp_mitsui"];
const FIRMS: [&str; 6] = ["amoskeag", "salts", "bombay_dyeing", "finch_pruyn_forest", "henschel", "kawasaki_dockyard"];
const DAYS: i64 = 180;

#[derive(Serialize)]
struct Metric {
    day: i64, world_day: i64, loans_outstanding: i64, cumulative_lending: i64,
    bank_cash: i64, deposits: i64, reserve_ratio_bp: i64, npl_bp: i64,
    bank_capital: i64, bank_losses: i64, normal: usize, overdue: usize,
    acquired: usize, bankrupt: usize, liquidating: usize, credit_rejections: usize,
    workers_retained: i64, workers_released: i64,
    market_liquidity: i64, credit_liquidity: i64, output: i64, historical_output: i64, world_output: i64,
    cross_continent_arrivals: usize, ledger_total: i128, ledger_budget: i128, ledger_gap: i128,
}
fn continent(unit: &str) -> Option<u8> {
    match unit {
        "united_states_1900" | "dominion_of_canada" | "mexico_1900" => Some(1),
        "british_isles_1900" | "german_empire" | "country_fra" | "belgium_1900" | "swiss_confederation" | "austria_hungary" => Some(2),
        "empire_of_japan" | "qing_empire" | "cshapes_gw_750" => Some(3),
        "argentina_1900" | "brazil_1900" | "chile_1900" | "peru_1900" => Some(4),
        "khedivate_of_egypt" | "congo_free_state" => Some(5),
        "cshapes_gw_920" => Some(6),
        // Omit transcontinental/unknown national aggregates (notably Russia)
        // instead of claiming that every shipment to them crosses a continent.
        _ => None,
    }
}
pub(in crate::formal_bootstrap) fn initial_world(bootstrap: &WorldBootstrap) -> InitialWorld {
    let mut world = bootstrap.create("united_states_1900").unwrap();
    // Established earnings precede subscriptions. This is a test scenario, not an opening grant.
    for _ in 0..7 { world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap(); }
    fund_portfolio(&mut world);
    world
}
pub(in crate::formal_bootstrap) fn fund_portfolio(world: &mut InitialWorld) {
    for bank in BANKS { world.register_commercial_bank(bank, BankPolicy::default()).unwrap(); }
    let excluded: BTreeSet<_> = FIRMS.iter().map(|s| format!("firm:{s}")).collect();
    let donors: Vec<_> = world.enterprise_opening.industry.keys().filter(|f| !excluded.contains(*f)).cloned().collect();
    for (bank_index, bank) in BANKS.iter().enumerate() {
        let mut remaining = 25_000;
        for (i, owner) in donors.iter().enumerate() {
            let cash = world.ledger.default_account(owner).unwrap().available;
            let amount = (cash / 2).min(remaining);
            if amount > 0 {
                world.subscribe_bank_capital(&format!("capital:{bank_index}:{i}"), bank, owner, amount).unwrap();
                remaining -= amount;
            }
            if remaining == 0 { break; }
        }
        assert_eq!(remaining, 0, "insufficient real earnings to capitalize {bank}");
        let mut remaining = 5_000;
        for (i, owner) in donors.iter().enumerate() {
            let cash = world.ledger.default_account(owner).unwrap().available;
            let amount = (cash / 2).min(remaining);
            if amount > 0 {
                world.deposit_in_bank(&format!("deposit:{bank_index}:{i}"), bank, owner, amount).unwrap();
                remaining -= amount;
            }
            if remaining == 0 { break; }
        }
        assert_eq!(remaining, 0);
    }
    // The three industrial owners subscribe their retained earnings as long-term
    // bank equity before borrowing. Both scenarios share this paid portfolio:
    // equity remains an illiquid investment, not a second spendable cash balance.
    for key in &FIRMS[..3] {
        let owner = format!("firm:{key}");
        let cash = world.ledger.default_account(&owner).unwrap().available;
        if cash > 0 { world.subscribe_bank_capital(&format!("industrial_equity:{key}"), BANKS[0], &owner, cash).unwrap(); }
    }
    for (index, key) in FIRMS.iter().enumerate() {
        let plant = world.enterprise_opening.industry[&format!("firm:{key}")].clone();
        let purpose = if index < 3 { LoanPurpose::WorkingCapital } else { LoanPurpose::Expansion };
        let order = LoanOrder { id: format!("stress_{key}"), lender: BANKS[index / 3].into(), borrower: plant.organization(),
            principal: 5_000, annual_rate_bp: 1_000, period_days: 30, periods: 6, purpose };
        world.request_enterprise_loan(order.clone()).unwrap();
        let center = world.credit_center(&plant).unwrap();
        if purpose == LoanPurpose::Expansion {
            world.invest_enterprise_loan(&format!("machine:{key}"), &order.id, "machinery", 1_000).unwrap();
        } else {
            let good = plant.inputs.keys().max_by_key(|g| {
                let stock = world.macro_economy.local[&center].goods[*g];
                (stock.inventory * 1000.).floor() as i64 * stock.price_centimes
            }).unwrap();
            let stock = world.macro_economy.local[&center].goods[good];
            let cash = world.ledger.default_account(&plant.firm()).unwrap().available;
            let quantity = ((i128::from(cash) * 1000 * i128::from(crate::formal_macro::PRICE_SCALE)
                / i128::from(stock.price_ticks())) as i64)
                .min((stock.inventory * 1000.).floor() as i64).min(1_000_000_000);
            world.invest_enterprise_loan(&format!("materials:{key}"), &order.id, good, quantity).unwrap();
        }
    }
    world.validate_private_credit().unwrap();
}
pub(in crate::formal_bootstrap) fn depress_exposed_quotes(world: &mut InitialWorld) {
    for key in &FIRMS[..3] {
        let plant = world.enterprise_opening.industry[&format!("firm:{key}")].clone();
        let center = world.credit_center(&plant).unwrap();
        for good in plant.inputs.keys().chain(plant.outputs.keys()) {
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
        }
    }
}
fn simulate(bootstrap: &WorldBootstrap, saved: &serde_json::Value, shock: bool) -> Vec<Metric> {
    let mut world = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    let starting_day = world.clock.current_day();
    let prices: BTreeMap<_, _> = world.macro_economy.markets().iter().map(|(unit, market)|
        (unit.clone(), market.commodities.iter().map(|(good, row)| (good.clone(), row.price_centimes)).collect::<BTreeMap<_, _>>())).collect();
    let mut rows = Vec::new();
    let mut arrived = BTreeSet::new();
    let mut rejections = 0;
    for day in 1..=DAYS {
        let before: BTreeMap<_, _> = world.industrial_plants().map(|(p, n)| (p.firm(), n)).collect();
        // Exogenous commodity-price collapse for the three exposed sites, days 1..90.
        // This changes actual local quotes; it neither edits loan state nor removes money.
        if shock && day <= 90 { depress_exposed_quotes(&mut world); }
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock.current_day(), starting_day + day, "native daily dispatch stopped before the requested date");
        if shock && rejections == 0 && world.private_credit().banks().any(|b| b.status != BankStatus::Operating) {
            let order = LoanOrder { id: "after_loss_credit_request".into(), lender: BANKS[0].into(),
                borrower: "organization:carnegie_steel".into(), principal: 5_000, annual_rate_bp: 1_000,
                period_days: 30, periods: 6, purpose: LoanPurpose::WorkingCapital };
            let prior = world.ledger.snapshot();
            assert!(world.request_enterprise_loan(order).is_err(), "bank impairment must restrict new credit");
            assert_eq!(world.ledger.snapshot(), prior);
            rejections += 1;
        }
        for shipment in world.macro_economy.last_arrivals() {
            if let (Some(a), Some(b)) = (continent(&shipment.origin), continent(&shipment.destination)) {
                if a != b { arrived.insert(shipment.id.clone()); }
            }
        }
        let credit = world.private_credit();
        let outstanding: i64 = credit.loans().map(|l| l.remaining_principal).sum();
        let npl: i64 = credit.loans().filter(|l| l.overdue(world.clock.current_day())).map(|l| l.remaining_principal).sum();
        let bank_cash: i64 = credit.banks().map(|b| world.ledger.default_account(&b.owner()).unwrap().cash).sum();
        let deposits: i64 = credit.banks().map(|b| b.deposit_total()).sum();
        let value = |plant: &crate::formal_enterprise::IndustrialPlant, batches: i64| -> i64 {
            plant.outputs.iter().map(|(g, q)| (i128::from(batches) * i128::from(*q) * i128::from(prices[&plant.polity][g]) / 1000) as i64).sum()
        };
        let mut output = 0;
        let mut historical_output = 0;
        for (plant, batches) in world.industrial_plants() {
            let production = value(plant, batches - before[&plant.firm()]);
            historical_output += production;
            if FIRMS.iter().any(|key| plant.firm() == format!("firm:{key}")) { output += production; }
        }
        let (ledger_total, ledger_budget) = world.ledger.cash_conservation();
        assert_eq!(ledger_total, ledger_budget);
        assert!(world.macro_economy.markets().values().all(|m| m.gold_reserve_units.is_finite()
            && m.commodities.values().all(|g| [g.inventory, g.produced, g.demanded, g.consumed].iter().all(|v| v.is_finite()))));
        // National daily production consolidates every local producer, including
        // farms and unnamed workshops, and already includes named industrial sites.
        // Do not add site output twice or mistake a named-site stoppage for a global
        // collapse. Quantize the legacy macro quantity at the milli-unit boundary;
        // fixed pre-shock prices and all valuation arithmetic remain integral.
        let world_output: i64 = world.macro_economy.markets().iter().map(|(unit, market)| {
            let value: i128 = market.commodities.iter().map(|(good, row)| {
                assert!(row.produced >= 0. && row.produced <= (MAX_AMOUNT / 1000) as f64);
                let milli = (row.produced * 1000.).round() as i64;
                i128::from(milli) * i128::from(prices[unit][good]) / 1000
            }).sum();
            i64::try_from(value).expect("market output valuation overflow")
        }).try_fold(0_i64, i64::checked_add).expect("global output valuation overflow");
        assert!(world_output > 0, "global gross output collapsed on day {day}; historical sites={historical_output}");
        let overdue = credit.sites().filter(|s| s.status == EnterpriseStatus::Operating
            && credit.loans().any(|l| l.order.borrower == s.organization && l.overdue(world.clock.current_day()))).count();
        let normal = credit.sites().filter(|s| s.status == EnterpriseStatus::Operating).count() - overdue;
        let market_liquidity = world.macro_economy.markets().values().map(|m| world.ledger.market_cash(&m.id)).sum();
        rows.push(Metric { day, world_day: world.clock.current_day(), loans_outstanding: outstanding,
            cumulative_lending: credit.loans().map(|l| l.order.principal).sum(), bank_cash, deposits,
            reserve_ratio_bp: if deposits == 0 { 10_000 } else { fraction(bank_cash, 10_000, deposits) },
            npl_bp: if outstanding == 0 { 0 } else { fraction(npl, 10_000, outstanding) },
            bank_capital: credit.banks().map(|b| b.capital()).sum(), bank_losses: credit.banks().map(|b| b.principal_written_off).sum(),
            normal, overdue, acquired: credit.sites().filter(|s| s.status == EnterpriseStatus::Acquired).count(),
            bankrupt: credit.sites().filter(|s| s.status == EnterpriseStatus::Closed).count(),
            liquidating: credit.sites().filter(|s| matches!(s.status, EnterpriseStatus::Administration | EnterpriseStatus::Liquidating)).count(),
            credit_rejections: rejections, market_liquidity,
            workers_retained: credit.bankruptcies().map(|c| c.workers_retained).sum(),
            workers_released: credit.bankruptcies().map(|c| c.workers_released).sum(),
            credit_liquidity: credit.banks().filter(|b| b.status == BankStatus::Operating)
                .map(|b| world.ledger.default_account(&b.owner()).unwrap().available).sum(), output, historical_output, world_output,
            cross_continent_arrivals: arrived.len(), ledger_total, ledger_budget, ledger_gap: ledger_total - ledger_budget });
        if day % 30 == 0 {
            println!("credit stress shock={shock} day={day} capital={} loss={} normal={normal} overdue={overdue} output={output} arrivals={}",
                rows.last().unwrap().bank_capital, rows.last().unwrap().bank_losses, arrived.len());
            world.validate_private_credit().unwrap();
            world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        }
    }
    assert!(!arrived.is_empty(), "the native run must deliver actual intercontinental shipments");
    assert!(rows.last().unwrap().normal >= 3, "the unexposed bank's borrowers must survive");
    if shock {
        assert!(world.private_credit().bankruptcies().count() > 0, "commodity shock did not reach enterprise solvency");
        assert!(rows.iter().any(|r| r.npl_bp > 0));
        assert!(world.private_credit().bankruptcies().any(|c| c.workers_at_filing > 0 && c.workers_released > 0),
            "resolution must release real previously staffed positions");
        assert!(rejections > 0, "bank losses did not propagate into credit supply");
    } else {
        assert_eq!(world.private_credit().bankruptcies().count(), 0);
        assert!(world.private_credit().loans().all(|l| l.written_off == 0));
        let last_day = world.clock.current_day();
        for loan in world.private_credit().loans().filter(|l| l.maturity_day <= last_day && !l.closed) {
            // A last-day shortfall must remain a recognized receivable. This
            // sample ends at the coupon, before missed payments can age into
            // insolvency, and must not silently forgive any remaining debt.
            assert_eq!(loan.maturity_day, last_day, "old matured debt: {}", loan.order.id);
            assert_eq!(loan.first_overdue_day, Some(last_day), "untracked or persistent arrears: {}", loan.order.id);
            assert!(loan.overdue(last_day));
            assert_eq!(loan.paid_principal + loan.remaining_principal, loan.order.principal);
            assert!(loan.remaining_principal > 0 || loan.accrued_interest > loan.paid_interest);
        }
        assert!(BANKS.iter().all(|id| { let b = &world.private_credit().banks[*id]; b.capital() > b.capital_paid }), "both banks in the original portfolio must earn a funded profit");
    }
    rows
}
#[test]
fn private_credit_180_day_native_multicity_cross_continent_stress() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = initial_world(&bootstrap);
    let saved = world.snapshot();
    let steady = simulate(&bootstrap, &saved, false);
    let shock = simulate(&bootstrap, &saved, true);
    if let Some(directory) = std::env::var_os("WWO_CREDIT_AUDIT_DIR") {
        let path = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&path).unwrap();
        let data = serde_json::json!({"schema": "wwo_wave3_b_credit_stress_v1", "days": DAYS,
            "basis": "simulation assumptions; actual native daily dispatch, paid investments and delivered shipments",
            "shock": "days 1-90: local input and output quotes collapse to one minor unit at three exposed factories",
            "conservation": "private transfers preserve total cash; native reserve conversions remain in the existing ledger budget; gap = cash minus budget",
            "output_basis": "world_output is all local production consolidated nationally (including named sites); historical_output is named sites only; output is the financed subset. Fixed pre-shock prices, milli-unit quantities; gross output, not GDP.",
            "banks": BANKS, "firms": FIRMS, "steady": steady, "shocked": shock});
        std::fs::write(path.join("wave3_b_credit_stress.json"), serde_json::to_vec_pretty(&data).unwrap()).unwrap();
    }
}
