use super::*;
use crate::formal_bootstrap::WorldBootstrap;

const ORG: &str = "organization:finch_pruyn_forest";
const FIRM: &str = "firm:finch_pruyn_forest";
const BANK: &str = "organization:civic_us_morgan";
const BUYER: &str = "person:formal_generated_country_fra_0001";
const SUPPLIER: &str = "firm:carnegie_steel";
const US: &str = "united_states_1900";
const SPONSOR: &str = "organization:opening_new_york_merchant";
const BRANCH: &str = "organization:construction_auction_branch";
const BRANCH_FIRM: &str = "firm:construction_auction_branch";
const BIDDER: &str = "organization:construction_ai_capital_steelworks--auction_branch";
const BIDDER_FIRM: &str = "firm:construction_ai_capital_steelworks--auction_branch";

fn commissioned_fixture(fund_buyer:bool) -> io::Result<(WorldBootstrap,InitialWorld,
    crate::formal_bootstrap::enterprise_construction::tests::TestPlans)> {
    use crate::formal_bootstrap::{bulk_trade::tests::three_continent_markets,
        enterprise_construction::tests::industrial_plans, CityParcel, ConstructionKind, ConstructionStart};
    let mut bootstrap = three_continent_markets(&[]);
    if fund_buyer { *bootstrap.residents.get_mut(BUYER).unwrap() = 60_000_000; }
    let plans = industrial_plans(&mut bootstrap, &[("new_york", "reba:chandler:996", 36)]);
    let mut w = bootstrap.create("empire_of_japan")?;
    w.register_arrival_organizations("place:new_york")?;
    let account = w.organization(SPONSOR).unwrap().account.clone().unwrap();
    w.ledger.transfer("auction:construction", "account:opening_paris_workshop", &account,
        200, 0, "service_fee", SPONSOR)?;
    let center = w.stock_center(US, "place:new_york");
    // The unqualified project uses the shop's retail range. Only the two
    // purchase cases need a specific processor with an existing peer.
    let (project_id,org,firm) = if fund_buyer {
        ("construction:ai_capital_steelworks--auction_branch",BIDDER,BIDDER_FIRM)
    } else {
        ("construction:auction_branch",BRANCH,BRANCH_FIRM)
    };
    let mut materials = vec![("cement", 125.), ("steel", 430.), ("lumber", 180.)];
    if fund_buyer { materials.push(("machinery",1000.)); }
    for (good, price) in materials {
        w.macro_economy.set_test_local_inventory(&center, good, 1.);
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
    }
    let project = ConstructionStart {
        id: project_id.into(), organization: SPONSOR.into(),
        kind: ConstructionKind::NewFactory,
        parcel: CityParcel { city_id: "reba:chandler:996".into(), parcel_id: [1, 1] },
        footprint_m2: 36,
    };
    let invoice = w.private_build_cost(&project, "place:new_york").unwrap();
    let payer = w.organization(SPONSOR).unwrap().firm.clone().unwrap();
    let balance = w.ledger.default_account(&payer).unwrap().available;
    w.start_organization_construction(project, None)?;
    assert_eq!(w.ledger.default_account(&payer).unwrap().available, balance-invoice);
    if fund_buyer {
        let receipt = format!("construction-materials:{project_id}:machinery");
        assert_eq!(w.ledger.payment(&receipt).unwrap().amount,10);
        assert_eq!(w.macro_economy.local[&center].goods["machinery"].inventory,0.99);
    }
    assert!(w.auction_factory(firm).is_none());
    advance(&mut w)?;
    assert_eq!(w.factory_wage_debtor(firm).as_deref(), Some(org));
    assert!(w.enterprises.workshops.keys().all(|firm| w.auction_factory(firm).is_none()));
    let restored=bootstrap.restore_native(serde_json::from_value(w.snapshot())?)?;
    Ok((bootstrap,restored,plans))
}

fn commissioned_factory() -> io::Result<InitialWorld> {
    Ok(commissioned_fixture(false)?.1)
}

fn opening_peer(w:&InitialWorld, buyer:&IndustrialPlant) -> io::Result<IndustrialPlant> {
    let peer = &w.enterprise_opening.industry["firm:bethlehem_steel"];
    assert_ne!(peer.firm(),SUPPLIER);
    assert_eq!(buyer.recipe,"steelworks");
    assert_eq!(w.residence_unit_at("place:new_york"),Some(buyer.labor_pool.as_str()));
    let method = crate::tech_pm::catalog().method(&buyer.recipe)?;
    // The plant carries a market polity key. Research belongs to the
    // registered government. Check the actual installations separately.
    let government = &w.government_scaffold_for_polity(&buyer.polity).unwrap().organization;
    assert!(method.unlocked(w.clock(), |tech| w.technology_known_by(government,tech,0)));
    for plant in [buyer,peer] {
        assert_eq!(plant.polity,US);
        assert_eq!(plant.recipe,buyer.recipe);
        assert_eq!(w.production_method(&plant.firm()).unwrap().current_id(), method.id.as_str());
        let center = w.credit_center(plant)?;
        assert!(w.macro_economy.local[&center].residents_served >= plant.workers_per_batch as f64);
        let pool = w.population.structure_for_inspection(Some(&plant.labor_pool),w.clock(),false).unwrap();
        // Include the recruitable share of mixed age bands as in shift_labor.
        let adults = pool.cohorts.iter().filter_map(|c| {
            let age = c.age_years?;
            let free = c.members.saturating_sub(w.service.cohort_serving(c.unit_id,c.id))
                .saturating_sub(w.migration_reserved_cohort(c.unit_id,Some(c.id)));
            Some(free as f64 * crate::formal_population::households::age_share(age.youngest,age.oldest,18,64))
        }).sum::<f64>();
        assert!(adults.floor() >= plant.workers_per_batch as f64,"{}",plant.labor_pool);
        assert!(w.organization_operating(&plant.organization()));
        assert_eq!(w.industrial_principal(plant),Some((plant.organization(),plant.firm(),plant.account())));
    }
    Ok(peer.clone())
}

#[test]
fn legacy_site_purchase_binds_commissioned_operator_across_restore() -> io::Result<()> {
    let (bootstrap,mut w,_plans)=commissioned_fixture(true)?;
    let buyer=w.credit_plant(BIDDER)?.clone();
    let peer=opening_peer(&w,&buyer)?;
    let org=peer.organization();
    let from=w.ledger.default_account(BUYER).unwrap().account_id.to_owned();
    w.ledger.transfer("legacy_peer_capital",&from,&buyer.account(),50_000_000,
        MINUTES_PER_DAY,"capital_equipment",BIDDER)?;
    w.register_financed_plant(&org,&peer);
    // Only the old, pre-auction filing is a compatibility fixture. Complete
    // the sale itself with real capital through the original purchase order.
    super::super::credit_tests::legacy_administration(&mut w,&org);
    w.enterprises.stopped.remove(BIDDER_FIRM);
    w.acquire_insolvent_enterprise(&org,BIDDER)?;
    let paid=w.ledger.default_account(BIDDER_FIRM).unwrap().cash;
    assert!(w.ledger.payment(&format!("private_credit:acquire:{org}")).is_some());
    w.acquire_insolvent_enterprise(&org,BIDDER)?;
    assert_eq!(w.ledger.default_account(BIDDER_FIRM).unwrap().cash,paid);
    let mut loaded=bootstrap.restore_native(serde_json::from_value(w.snapshot())?)?;
    advance(&mut loaded)?;
    let loaded=bootstrap.restore_native(serde_json::from_value(loaded.snapshot())?)?;
    assert_eq!(loaded.private_credit().sites[&org].status,EnterpriseStatus::Acquired);
    assert_eq!(loaded.industrial_principal(&peer),Some((BIDDER.to_owned(),BIDDER_FIRM.to_owned(),buyer.account())));
    assert!(loaded.factory_roster().contains(&(peer.firm(),BIDDER.to_owned(),BIDDER_FIRM.to_owned())));
    assert!(!loaded.organization_operating(&org));
    Ok(())
}

#[test]
fn commissioned_site_sale_preserves_filing_title_without_restoring_command() -> io::Result<()> {
    let (bootstrap, mut w, _plans) = commissioned_fixture(true)?;
    let branch = w.credit_plant(BIDDER)?.clone();
    let peer = opening_peer(&w, &branch)?;
    let buyer = peer.organization();
    let owner = w.organization(SPONSOR).unwrap().firm.clone().unwrap();
    let from = w.ledger.default_account(BUYER).unwrap().account_id.to_owned();
    w.ledger.transfer("legacy_site_capital", &from, &peer.account(), 50_000_000,
        MINUTES_PER_DAY, "capital_equipment", &buyer)?;
    w.register_financed_plant(BIDDER, &branch);
    super::super::credit_tests::legacy_administration(&mut w, BIDDER);
    let title = BTreeMap::from([(owner.clone(), 10_000)]);
    assert_eq!(w.private_credit().cases[BIDDER].equity_snapshot.as_ref(), Some(&title));
    let before = w.ledger.default_account(&owner).unwrap().cash;
    w.enterprises.stopped.remove(&peer.firm());
    w.acquire_insolvent_enterprise(BIDDER, &buyer)?;
    w.validate_credit_resolution()?;
    let saved = serde_json::from_value(w.snapshot())?;
    drop(w);
    let loaded = bootstrap.restore_native(saved)?;
    let row = loaded.org_registry.reporting_row(BIDDER).unwrap();
    assert!(row.parent().is_none() && loaded.proprietor(row).is_none());
    let assets = loaded.council_assets(row.id());
    assert!(assets.iter().any(|s| s.contains("原股本已注销")));
    assert!(!assets.iter().any(|s| s.contains("累计经营留存") || s.contains("保留资产和股本")));
    let operator = loaded.council_name(loaded.org_registry.reporting_row(&buyer).unwrap().id());
    assert!(loaded.council_holding_details(row.id()).contains(&format!("经营与结算方  {operator}")));
    assert!(loaded.readable_district_parcels(branch.district_id).iter().any(|(kind, parcel, place)|
        *kind == "工业" && parcel.city_id == "reba:chandler:996" && *place == Some("place:new_york")));
    assert_eq!(loaded.private_credit().cases[BIDDER].equity_snapshot.as_ref(), Some(&title));
    assert_eq!(loaded.ledger.default_account(&owner).unwrap().cash, before);
    assert_eq!(loaded.industrial_principal(&branch), Some((buyer, peer.firm(), peer.account())));
    Ok(())
}

#[test]
fn commissioned_peer_buys_at_auction_and_restores_factory_accounts() -> io::Result<()> {
    let (bootstrap,mut w,_plans)=commissioned_fixture(true)?;
    let buyer=w.credit_plant(BIDDER)?.clone();
    let peer=opening_peer(&w,&buyer)?;
    let org=peer.organization();
    let firm=peer.firm();
    w.submit_default_bill(&org,"peer_supplier",ClaimKind::Supplier,SUPPLIER,100_000_000)?;
    for _ in 0..30 {advance(&mut w)?;}
    let lot=&w.auctions().active[&org];
    let listed=lot.listed;
    let price=lot.replacement;
    let installed=w.private_credit().sites[&org].peak_capacity;
    let asset_value=w.private_credit().sites[&org].equipment_value;
    let from=w.ledger.default_account(BUYER).unwrap().account_id.to_owned();
    w.ledger.transfer("peer_purchase_capital",&from,&buyer.account(),price*5,
        listed*MINUTES_PER_DAY,"capital_equipment",BIDDER)?;
    // Keep rival factories out of this round. The active estate remains
    // subject to the original tender and unpaid supplier's claim.
    w.enterprises.stopped.extend(w.enterprise_opening.industry.values()
        .filter(|p|p.recipe==buyer.recipe).map(|p|p.firm()));
    w.enterprises.stopped.remove(BIDDER_FIRM);
    let before=w.ledger.default_account(BIDDER_FIRM).unwrap().cash;
    let err=w.acquire_insolvent_enterprise(&org,BIDDER).unwrap_err();
    assert!(err.to_string().contains("在册拍卖"));
    assert_eq!(w.ledger.default_account(BIDDER_FIRM).unwrap().cash,before);
    assert_eq!(w.best_bid(&org,listed+1).unwrap().buyer,BIDDER_FIRM);
    advance(&mut w)?;
    let sale=w.auctions().last_sale(&firm).unwrap();
    assert_eq!(sale.sale.as_ref().unwrap().buyer,BIDDER_FIRM);
    assert!(sale.claims["peer_supplier"].paid>0);
    for (prefix,amount,kind) in [("auction",price,"asset_trade"),("restart",price/10,"equity_issue")] {
        assert!(w.ledger.has_payment(&format!("private_credit:{prefix}:{org}:{listed}"),
            &buyer.account(),&peer.account(),amount,kind,&org));
    }
    let mut restored=bootstrap.restore_native(serde_json::from_value(w.snapshot())?)?;
    for state in [&w,&restored] {
        assert_eq!(state.direct_estate_owner(&org).as_deref(),Some(BIDDER));
        assert_eq!(state.corporate_estate_controller(&org).as_deref(),Some(BIDDER));
        assert_eq!(state.enterprise_equity(&org).unwrap().manager,BIDDER_FIRM);
        let site=&state.private_credit().sites[&org];
        assert_eq!((site.daily_capacity,site.equipment_value),(installed,asset_value));
        assert_eq!(state.industrial_principal(&peer),Some((org.clone(),firm.clone(),peer.account())));
    }
    assert_eq!(restored.ledger.default_account(BIDDER_FIRM).unwrap().cash,
        w.ledger.default_account(BIDDER_FIRM).unwrap().cash);
    advance(&mut restored)?;
    bootstrap.restore_native(serde_json::from_value(restored.snapshot())?)?;
    Ok(())
}

#[test]
fn commissioned_factory_idle_clock_and_title() -> io::Result<()> {
    review_idle_branch(false)
}

#[test]
fn seceded_branch_returns_estate_surplus_to_registered_owner() -> io::Result<()> {
    review_idle_branch(true)
}

fn review_idle_branch(secede: bool) -> io::Result<()> {
    use crate::formal_macro::{StopReason, StoppedPlantAttribution};
    let mut w = commissioned_factory()?;
    if secede {
        let id = w.org_registry.reporting_row(BRANCH).unwrap().id().clone();
        w.org_registry.set_parent_control(&id, crate::org_core::Percent::default())?;
        w.apply_affiliation_decision(BRANCH, SPONSOR, crate::org_core::AffiliationAction::Secede)?;
        let row = w.org_registry.live(&id)?;
        assert!(row.parent().is_none());
        assert_eq!(w.proprietor(row).as_deref(), Some(SPONSOR));
    }
    let plant = w.credit_plant(BRANCH)?.clone();
    let center = w.credit_center(&plant)?;
    for good in plant.inputs.keys() {
        w.macro_economy.set_test_local_inventory(&center, good, 0.);
    }
    assert_eq!(w.ledger.default_account(BRANCH_FIRM).unwrap().cash, 0);
    for days in 1..=IDLE_GRACE_DAYS {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        let day = w.clock.current_day();
        w.enterprises.industry_daily_stops.insert(BRANCH_FIRM.into(), StoppedPlantAttribution {
            day, reason: StopReason::NoFundedDemand, assessment: None,
        });
        w.review_factory_defaults(day)?;
        if days < IDLE_GRACE_DAYS {
            assert_eq!(w.auctions().idle_reviews[BRANCH_FIRM], days);
            assert!(!w.auctions().active.contains_key(BRANCH));
        }
        if days == 1 {
            w.validate_auctions()?;
            w.finance.auctions.idle_reviews.insert(BRANCH_FIRM.into(), 2);
            assert!(w.validate_auctions().is_err());
            w.finance.auctions.idle_reviews.insert(BRANCH_FIRM.into(), 1);
        }
    }
    assert!(!w.auctions().idle_reviews.contains_key(BRANCH_FIRM));
    assert_eq!(w.auctions().active[BRANCH].firm, BRANCH_FIRM);
    let case = &w.private_credit().cases[BRANCH];
    assert!(case.dormant_filing);
    let owner = w.organization(SPONSOR).unwrap().firm.clone().unwrap();
    let title = BTreeMap::from([(owner.clone(), 10_000)]);
    assert_eq!(case.equity_snapshot.as_ref().unwrap(), &title);
    w.validate_auctions()?;
    w.validate_credit_resolution()?;
    // An older filing with an unnamed beneficiary remains in escrow.
    w.finance.private_credit.cases.get_mut(BRANCH).unwrap().equity_snapshot = Some(BTreeMap::new());
    w.validate_credit_resolution()?;
    w.finance.private_credit.cases.get_mut(BRANCH).unwrap().equity_snapshot = Some(title);
    let before = w.ledger.default_account(&owner).unwrap().cash;
    let day = w.clock.current_day();
    w.ledger.transfer("branch:late", "account:opening_paris_workshop", &plant.account(),
        25, day * MINUTES_PER_DAY, "goods", BRANCH)?;
    w.finance.private_credit.return_estate_equity(&mut w.ledger, BRANCH, day)?;
    assert_eq!(w.ledger.default_account(&owner).unwrap().cash, before + 25);
    assert_eq!(w.private_credit().cases[BRANCH].unclaimed_equity, 0);
    w.validate_credit_resolution()?;
    Ok(())
}

#[test]
fn commissioned_factory_wage_claim_follows_the_estate() -> io::Result<()> {
    let mut w = commissioned_factory()?;
    let worker = w.player.clone();
    for (id, delay) in [("mill", 0), ("deferred", 30)] {
        let job = serde_json::from_value(serde_json::json!({
            "id":id, "employer":BRANCH_FIRM, "place":"place:new_york", "positions":1,
            "hours":4, "wage_per_hour":10_000, "wage_delay":delay, "skill":0
        }))?;
        w.wages.record_shift(&worker, &job, 2, &w.ledger)?;
    }
    assert_eq!(w.factory_invoice_dues(2).get(BRANCH), Some(&40_000));
    assert!(!w.factory_invoice_dues(2).contains_key(SPONSOR));
    for day in 2..=31 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.service_private_credit()?;
        assert_eq!(w.private_credit().sites[BRANCH].illiquid_days, day - 1);
    }
    let lot = &w.auctions().active[BRANCH];
    assert_eq!(lot.claims[&format!("work:2:{worker}:mill")].kind, ClaimKind::Wage);
    assert!(!w.private_credit().cases[BRANCH].dormant_filing);
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.review_factory_defaults(32)?;
    let deferred = &w.auctions().active[BRANCH].claims[&format!("work:2:{worker}:deferred")];
    assert_eq!((&deferred.creditor, deferred.amount), (&worker, 40_000));
    Ok(())
}

fn advance(w: &mut InitialWorld) -> io::Result<()> {
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    let (cash, auth) = w.ledger.cash_conservation();
    assert_eq!(cash, auth);
    Ok(())
}

#[test]
fn historical_and_labor_law_have_distinct_minor_unit_waterfalls() {
    use ClaimKind::*;
    let mut lot = Lot {
        market: "local".into(),
        polity: US.into(),
        firm: FIRM.into(),
        pm: "logging".into(),
        listed: 30,
        replacement: 20000,
        initial_condition: 10000,
        priority: Priority::Historical1900,
        claims: BTreeMap::from([
            ("state".into(), Claim::new(Tax, "treasury", 100)),
            ("worker".into(), Claim::new(Wage, "worker", 300)),
            ("goods".into(), Claim::new(Supplier, "supplier", 200)),
        ]),
        loans: BTreeSet::new(),
        inventory: BTreeMap::new(),
        prepaid: BTreeMap::new(),
        sale: None,
    };
    let pay = |l: &Lot, cash| {
        let mut p = BTreeMap::from([("bank".into(), 400)]);
        let mut i = BTreeMap::from([("bank".into(), 0)]);
        let a = l.allocate(cash, &mut p, &mut i);
        (a["state"], p["bank"], a["goods"], a["worker"])
    };
    assert_eq!(pay(&lot, 50), (50, 0, 0, 0));
    assert_eq!(pay(&lot, 400), (100, 200, 100, 0));
    assert_eq!(pay(&lot, 401), (100, 201, 100, 0));
    assert_eq!(pay(&lot, 800), (100, 400, 200, 100));
    lot.priority = Priority::WagesAfterTax;
    assert_eq!(pay(&lot, 400), (100, 0, 0, 300));
    assert_eq!(pay(&lot, 1001), (100, 400, 200, 300));
    assert_eq!((lot.ask(59), lot.condition(59)), (10000, 10000));
    assert_eq!((lot.ask(60), lot.condition(60)), (8000, 9000));
    assert_eq!((lot.ask(90), lot.condition(90)), (6000, 8100));
    assert_eq!((lot.ask(3000), lot.condition(3000)), (2000, 2000));
    lot.sale = Some(Sale {
        day: 60,
        buyer: BUYER.into(),
        price: 8000,
        public: false,
        cross_market: true,
    });
    let mut book = AuctionBook::default();
    book.sold.push((lot, BankruptcyCase::default()));
    book.owners.insert(FIRM.into(), 0);
    assert_eq!((61..=70).map(|d| book.shift_limit(FIRM, d, 1)).sum::<i64>(), 9);
}

#[test]
fn actual_default_reduces_bank_capital_and_late_sale_reverses_loss() -> io::Result<()> {
    let (_, mut w) = super::super::credit_tests::funded_world();
    super::super::credit_tests::spend_opening_cash(&mut w, FIRM);
    let opening = &w.private_credit().banks[BANK];
    let capital = opening.capital();
    let cash = opening.balance(&w.ledger).unwrap().cash;
    w.request_enterprise_loan(LoanOrder {
        id: "short".into(),
        lender: BANK.into(),
        borrower: ORG.into(),
        principal: 2000,
        annual_rate_bp: 1,
        period_days: 1,
        periods: 1,
        purpose: LoanPurpose::WorkingCapital,
    })?;
    let firm = w.ledger.default_account(FIRM).unwrap().account_id.to_owned();
    let supplier = w.ledger.default_account(SUPPLIER).unwrap().account_id.to_owned();
    w.ledger.transfer("spent", &firm, &supplier, 2000, 0, "goods", ORG)?;
    let total = w.ledger.cash_conservation();
    let treasury = w.government_scaffold_for_polity(US).unwrap().organization.clone();
    w.submit_default_bill(ORG, "tax", ClaimKind::Tax, &treasury, 100)?;
    w.submit_default_bill(ORG, "coal", ClaimKind::Supplier, SUPPLIER, 1000)?;
    let job = serde_json::from_value(serde_json::json!({
        "id":"sawmill","employer":FIRM,"place":"place:new_york","positions":1,
        "hours":10,"wage_per_hour":30,"wage_delay":0,"skill":0
    }))?;
    w.wages.record_shift(BUYER, &job, 1, &w.ledger)?;
    w.submit_default_bill(ORG, "worker", ClaimKind::Wage, BUYER, 300)?;
    assert!(w
        .submit_default_bill(ORG, "worker", ClaimKind::Wage, BUYER, 300)
        .is_err());
    for d in 1..=30 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.service_private_credit()?;
        if d < 30 {
            assert_eq!(w.private_credit().sites[ORG].illiquid_days, d);
            assert!(w.auctions().active.is_empty());
        }
    }
    let bank = &w.private_credit().banks[BANK];
    assert_eq!((bank.capital(), bank.principal_written_off), (capital - 2000, 2000));
    assert_eq!(bank.balance(&w.ledger).unwrap().cash, cash - 2000);
    assert_eq!(bank.balance(&w.ledger).unwrap().reserved, bank.reserve_commitment());
    assert_eq!(w.auctions().supplier_loss(SUPPLIER), 1000);
    assert_eq!(w.auctions().wage_shocks().map(|(_, _, loss)| loss).sum::<i64>(), 600);
    assert_eq!(w.wages.unpaid_for(&firm), 0);
    assert_eq!(w.wages.wage_losses().next().unwrap().1, 300);
    w.ledger
        .transfer("late", &supplier, &firm, 1600, 30 * MINUTES_PER_DAY, "goods", ORG)?;
    w.settle_auction(ORG, 30)?;
    let lot = &w.auctions().active[ORG];
    assert_eq!(lot.claims["tax"].paid, 100);
    assert_eq!(lot.claims["coal"].paid, 500);
    assert_eq!(lot.claims["worker"].paid, 0);
    let bank = &w.private_credit().banks[BANK];
    assert_eq!((bank.capital(), bank.principal_written_off), (capital - 1000, 1000));
    assert_eq!(bank.balance(&w.ledger).unwrap().cash, cash - 1000);
    assert_eq!(bank.balance(&w.ledger).unwrap().reserved, bank.reserve_commitment());
    assert_eq!(w.auctions().supplier_loss(SUPPLIER), 500);
    assert_eq!(w.ledger.cash_conservation(), total);
    w.validate_private_credit()
}

#[test]
fn cured_bill_breaks_the_thirty_day_clock() -> io::Result<()> {
    let mut w = WorldBootstrap::load()?.create(US)?;
    w.submit_default_bill(ORG, "first", ClaimKind::Wage, BUYER, 200)?;
    for _ in 1..=29 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.service_private_credit()?;
    }
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 29);
    let payer = w.ledger.default_account(BUYER).unwrap().account_id.to_owned();
    let firm = w.ledger.default_account(FIRM).unwrap().account_id.to_owned();
    w.ledger
        .transfer("capital", &payer, &firm, 200, 29 * MINUTES_PER_DAY, "equity_issue", ORG)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.service_private_credit()?;
    assert!(w.auctions().active.is_empty());
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 0);
    w.submit_default_bill(ORG, "second", ClaimKind::Wage, BUYER, 200)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.service_private_credit()?;
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 1);
    Ok(())
}

#[test]
fn cross_market_purchase_restores_live_plant_and_native_ownership() -> io::Result<()> {
    let mut bootstrap = WorldBootstrap::load()?;
    *bootstrap.residents.get_mut(BUYER).unwrap() = 200_000;
    let mut w = bootstrap.create(US)?;
    let policy = Law {
        priority: Priority::WagesAfterTax,
        state_ownership: true,
    };
    w.set_insolvency_law(US, policy)?;
    w.submit_default_bill(ORG, "coal", ClaimKind::Supplier, SUPPLIER, 100_000_000)?;
    let worker = w.player.clone();
    w.submit_default_bill(ORG, "pay", ClaimKind::Wage, &worker, 100)?;
    let plant = w.enterprise_opening.industry[FIRM].clone();
    let center = w.credit_center(&plant)?;
    let restore = |w: &InitialWorld| -> io::Result<InitialWorld> {
        let loaded = bootstrap.restore_native(serde_json::from_value(w.snapshot())?)?;
        assert_eq!(loaded.auctions(), w.auctions());
        assert_eq!(loaded.ledger.cash_conservation(), w.ledger.cash_conservation());
        assert_eq!(loaded.private_credit().sites[ORG], w.private_credit().sites[ORG]);
        assert_eq!(loaded.enterprise_equity(ORG), w.enterprise_equity(ORG));
        Ok(loaded)
    };
    for day in 1..=30 {
        for g in plant.outputs.keys() {
            w.macro_economy
                .local
                .get_mut(&center)
                .unwrap()
                .goods
                .get_mut(g)
                .unwrap()
                .set_price(1.);
        }
        advance(&mut w)?;
        if day == 29 {
            w = restore(&w)?;
            assert_eq!(w.private_credit().sites[ORG].illiquid_days, 29);
        }
    }
    let lot = &w.auctions().active[ORG];
    assert_eq!(lot.priority, policy.priority);
    assert_eq!(lot.market, center);
    assert_eq!(w.private_credit().sites[ORG].employed, 0);
    assert_eq!(w.private_credit().sites[ORG].daily_capacity, 0);
    let pm = lot.pm.clone();
    w = restore(&w)?;
    advance(&mut w)?;
    let (lot, case) = &w.auctions().sold[0];
    assert_eq!(lot.pm, pm);
    assert!(lot.sale.as_ref().unwrap().cross_market);
    assert_eq!(case.acquirer.as_deref(), Some(BUYER));
    assert_eq!(lot.claims["pay"].paid, 100);
    assert_eq!(w.enterprise_equity(ORG).unwrap().manager, BUYER);
    assert_eq!(w.private_credit().sites[ORG].status, EnterpriseStatus::Operating);
    assert!(w.private_credit().sites[ORG].equipment_disposals.is_empty());
    w = restore(&w)?;
    let mut corrupt = w.snapshot();
    corrupt["finance"]["auctions"]["sold"][0][0]["sale"]["price"] = 1.into();
    assert!(bootstrap.restore_native(serde_json::from_value(corrupt)?).is_err());
    w.prepay_test_order(FIRM, &center, plant.outputs.keys().next().unwrap(), 1_000_000);
    for g in plant.outputs.keys() {
        let node = w.macro_economy.local.get_mut(&center).unwrap();
        node.goods.get_mut(g).unwrap().set_price(10000.);
        node.goods.get_mut(g).unwrap().demanded = 1_000_000.;
        node.set_test_factory_order(g, 1_000_000.);
    }
    advance(&mut w)?;
    assert!(w.enterprises.industry_daily_batches.get(FIRM).is_some_and(|&n| n > 0));
    restore(&w)?;
    Ok(())
}

#[test]
fn idle_plant_depreciates_until_government_is_authorized() -> io::Result<()> {
    let mut bootstrap = WorldBootstrap::load()?;
    for cash in bootstrap.residents.values_mut() {
        *cash = (*cash).min(2000);
    }
    let mut w = bootstrap.create("country_fra")?;
    let gov = w.government_scaffold_for_polity(US).unwrap().organization.clone();
    let treasury = w.ledger.default_account(&gov).unwrap().account_id.to_owned();
    w.ledger.open_firm("firm:taxpayer", "account:taxpayer", 1_000_000)?;
    w.ledger.transfer(
        "tax_receipt",
        "account:taxpayer",
        &treasury,
        1_000_000,
        0,
        "market_levy",
        US,
    )?;
    // Opening working capital now funds this mill. Pay its prior operating
    // expense to the supplier before the separately unpaid invoice falls due.
    // A household recipient could bid for the plant with that same money.
    let opening = w.ledger.default_account(FIRM).unwrap();
    let (from, spent) = (opening.account_id.to_owned(), opening.available);
    let supplier = w.ledger.default_account(SUPPLIER).unwrap();
    let (to, previous) = (supplier.account_id.to_owned(), supplier.cash);
    let conserved = w.ledger.cash_conservation();
    if spent > 0 {
        w.ledger.transfer("logging_service", &from, &to, spent, 0, "service_fee", FIRM)?;
    }
    assert_eq!(w.ledger.default_account(FIRM).unwrap().cash, 0);
    assert_eq!(w.ledger.default_account(SUPPLIER).unwrap().cash, previous + spent);
    assert_eq!(w.ledger.cash_conservation(), conserved);
    w.submit_default_bill(ORG, "insolvent", ClaimKind::Supplier, SUPPLIER, 100)?;
    w.set_insolvency_law(
        "country_fra",
        Law {
            priority: Priority::WagesAfterTax,
            state_ownership: true,
        },
    )?;
    let total = w.ledger.cash_conservation();
    for day in 1..=60 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.service_private_credit()?;
        if day < 30 {
            assert_eq!(w.private_credit().sites[ORG].illiquid_days, day);
        } else {
            assert!(w.auctions().active.contains_key(ORG), "day {day}, sale {:?}",
                w.auctions().last_sale(FIRM).and_then(|lot| lot.sale.as_ref()));
        }
    }
    let l = &w.auctions().active[ORG];
    assert_eq!(l.priority, Priority::Historical1900);
    assert_eq!(l.ask(60), l.replacement * 4 / 10);
    assert_eq!(l.condition(60), 9000);
    assert_eq!(w.ledger.default_account(FIRM).unwrap().cash, 0);
    let price = l.ask(60);
    let before = w.ledger.default_account(&gov).unwrap().cash;
    w.set_insolvency_law(
        US,
        Law {
            state_ownership: true,
            ..Law::default()
        },
    )?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.service_private_credit()?;
    assert!(w.auctions().state_owned(FIRM));
    assert_eq!(
        before - w.ledger.default_account(&gov).unwrap().cash,
        price + price / 10
    );
    assert_eq!(w.auctions().supplier_loss(SUPPLIER), 0);
    assert_eq!(w.auctions().sold[0].1.unclaimed_equity, price - 100);
    assert_eq!(w.ledger.cash_conservation(), total);
    w.validate_private_credit()?;

    // Acquisition conveys title. Only a subsequent mandate makes the buyer
    // liable for the operating firm's shortfall, never for its whole invoice.
    use crate::org_core::AffiliationAction::{Establish, Release};
    let company = w.org_registry.reporting_row(ORG).unwrap();
    assert!(w.public_proprietor(company));
    assert!(company.parent().is_none());
    w.apply_affiliation_decision(&gov, ORG, Establish)?;
    let cash = w.ledger.default_account(FIRM).unwrap().available;
    let account = w.ledger.default_account(FIRM).unwrap().account_id.to_owned();
    w.submit_default_bill(ORG, "after_purchase", ClaimKind::Supplier, SUPPLIER, cash + 50)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.service_private_credit()?;
    let receipt = format!("affiliation:guarantee:62:{ORG}");
    assert_eq!(w.ledger.posted_amount(&receipt, &treasury, &account, "production_subsidy", ORG), Some(50));
    assert!(w.ledger.payment_minute("mature_bill:after_purchase").is_some());
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 0);
    let after = w.ledger.default_account(&gov).unwrap().cash;
    w.service_private_credit()?;
    assert_eq!(w.ledger.default_account(&gov).unwrap().cash, after);
    w.apply_affiliation_decision(&gov, ORG, Release)?;
    assert!(w.public_proprietor(w.org_registry.reporting_row(ORG).unwrap()));
    w.submit_default_bill(ORG, "after_release", ClaimKind::Supplier, SUPPLIER, 50)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.service_private_credit()?;
    assert!(w.ledger.payment_minute("mature_bill:after_release").is_none());
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 1);
    w.apply_affiliation_decision(&gov, ORG, Establish)?;
    let limit = w.ledger.default_account(&gov).unwrap().available;
    let borrower = w.ledger.default_account(FIRM).unwrap().available;
    w.submit_default_bill(ORG, "over_limit", ClaimKind::Supplier, SUPPLIER, limit + borrower + 1)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.service_private_credit()?;
    assert_eq!(w.ledger.default_account(&gov).unwrap().available, limit);
    assert_eq!(w.ledger.default_account(FIRM).unwrap().available, borrower);
    assert!(w.ledger.payment_minute(&format!("affiliation:guarantee:64:{ORG}")).is_none());
    assert!(w.ledger.payment_minute("mature_bill:over_limit").is_none());
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 2);
    assert_eq!(w.ledger.cash_conservation(), total);
    w.validate_private_credit()?;

    // A paid shift is divisible even when the supplier batch cannot clear.
    // The firm pays two first. The second pass can only pay the remainder.
    assert_eq!(borrower, 0);
    let worker = w.player.clone();
    let prior = w.ledger.default_account(&worker).unwrap().cash;
    let buyer = w.ledger.default_account(SUPPLIER).unwrap().account_id.to_owned();
    let job = serde_json::from_value(serde_json::json!({
        "id":"logging", "employer":FIRM, "place":w.organization(ORG).unwrap().place,
        "positions":1, "hours":1, "wage_per_hour":17, "wage_delay":0, "skill":0
    }))?;
    w.ledger.transfer("logging_sale", &buyer, &account, 2, 64 * MINUTES_PER_DAY, "goods", FIRM)?;
    w.wages.record_shift(&worker, &job, 65, &w.ledger)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    assert_eq!(w.wages.settle_due(&mut w.ledger, w.clock, |firm| firm != FIRM)?, 1);
    assert_eq!(w.ledger.default_account(&worker).unwrap().cash, prior + 2);
    w.service_private_credit()?;
    let receipt = format!("affiliation:guarantee:65:{ORG}");
    assert_eq!(w.ledger.posted_amount(&receipt, &treasury, &account, "production_subsidy", ORG), Some(15));
    assert_eq!(w.ledger.default_account(&worker).unwrap().cash, prior + 17);
    assert_eq!(w.ledger.default_account(FIRM).unwrap().available, 0);
    assert!(w.ledger.payment_minute("mature_bill:over_limit").is_none());
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 3);
    w.service_private_credit()?;
    assert_eq!(w.wages.settle_due(&mut w.ledger, w.clock, |firm| firm != FIRM)?, 0);
    assert_eq!(w.ledger.default_account(&gov).unwrap().available, limit - 15);
    assert_eq!(w.ledger.cash_conservation(), total);
    w.validate_private_credit()
}

#[test]
fn new_working_credit_breaks_the_streak_even_when_payroll_is_larger() -> io::Result<()> {
    let (_, mut w) = super::super::credit_tests::funded_world();
    super::super::credit_tests::spend_opening_cash(&mut w, FIRM);
    w.submit_default_bill(ORG, "unpaid", ClaimKind::Wage, BUYER, 10000)?;
    for _ in 1..=29 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.service_private_credit()?;
    }
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 29);
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.request_enterprise_loan(LoanOrder {
        id: "renewal".into(),
        lender: BANK.into(),
        borrower: ORG.into(),
        principal: 1000,
        annual_rate_bp: 800,
        period_days: 30,
        periods: 1,
        purpose: LoanPurpose::WorkingCapital,
    })?;
    w.service_private_credit()?;
    assert_eq!(w.private_credit().sites[ORG].illiquid_days, 0);
    assert!(w.auctions().active.is_empty());
    Ok(())
}

#[test]
fn paid_stock_enters_the_market_once_and_installed_machinery_stays() -> io::Result<()> {
    let (_, mut w) = super::super::credit_tests::funded_world();
    super::super::credit_tests::spend_opening_cash(&mut w, SUPPLIER);
    let org = "organization:carnegie_steel";
    let p = w.credit_plant(org)?.clone();
    let center = w.credit_center(&p)?;
    w.request_enterprise_loan(LoanOrder {
        id: "iron".into(),
        lender: BANK.into(),
        borrower: org.into(),
        principal: 2500,
        annual_rate_bp: 1,
        period_days: 1,
        periods: 1,
        purpose: LoanPurpose::WorkingCapital,
    })?;
    w.macro_economy
        .local
        .get_mut(&center)
        .unwrap()
        .goods
        .get_mut("pig_iron")
        .unwrap()
        .set_price(25000.);
    w.invest_enterprise_loan("paid_input", "iron", "pig_iron", 100)?;
    let before = w.macro_economy.local[&center].goods["pig_iron"].inventory;
    let installed = w.macro_economy.local[&center].goods["machinery"].inventory;
    for good in p.inputs.keys() {
        w.macro_economy
            .local
            .get_mut(&center)
            .unwrap()
            .goods
            .get_mut(good)
            .unwrap()
            .set_price(5.);
    }
    w.prepay_test_order(SUPPLIER, &center, "pig_iron", 10000);
    for _ in 1..=30 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.service_private_credit()?;
    }
    let iron = p.remaining_material_milli("pig_iron") + 100;
    let site = &w.private_credit().sites[org];
    assert_eq!(site.disposed_materials_milli["pig_iron"], iron);
    assert_eq!(w.private_credit().cases[org].proceeds, 1078);
    assert!(site.equipment_disposals.is_empty());
    let supply = w.ledger.cash_conservation();
    w.settle_auction(org, 30)?;
    assert_eq!(
        w.macro_economy.local[&center].goods["pig_iron"].inventory,
        before + iron as f64 / 1000.
    );
    assert_eq!(w.macro_economy.local[&center].goods["machinery"].inventory, installed);
    assert_eq!(w.ledger.cash_conservation(), supply);
    assert_eq!(supply.0, supply.1);
    w.validate_private_credit()
}
