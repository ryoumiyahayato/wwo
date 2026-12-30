//! Controlled stock and budget shocks using the real army, seller and formal ledger.
use super::*;
use crate::formal_livelihood::STAPLES;

const ID: &str = "army:ration";

fn ready(b: &WorldBootstrap, case: usize) -> (InitialWorld, String, String) {
    let (place, owner, _, size) = CASES[case];
    let mut w = b.create("empire_of_japan").unwrap();
    wave5::fund(&mut w, owner, 1_000_000, "rations");
    w.recruit_army(ID, owner, place, 1000, size).unwrap();
    w.refresh_administrative_markets();
    let sites = w.army_sites().unwrap();
    let sources = sites.procurement_sources(&w, &w.armies()[ID]);
    assert_eq!(sources.len(), 1);
    let (unit, center, _) = &sources[0];
    // Isolate cash changes on the ration book without disabling other purchases.
    for good in STAPLES.into_iter().chain(MILITARY_GOODS) {
        w.macro_economy.set_test_local_inventory(center, good, 0.);
    }
    let seller = w.macro_economy.markets()[unit].id.clone();
    (w, center.clone(), seller)
}

fn inventory(w: &InitialWorld, center: &str, good: &str) -> i64 {
    (w.macro_economy.local_good(center, good).unwrap().inventory * 1000.).round() as i64
}

#[test]
fn staple_issue_reconciles_paid_lots_at_full_partial_and_zero_stock() {
    let b = opening();
    for (case, bp) in [10_000u16, 2500, 0].into_iter().enumerate() {
        let (mut w, center, seller) = ready(&b, case);
        let owner = CASES[case].1;
        let expected = w.staple_weight_target() * 1000;
        let amount = expected * i64::from(bp) / 10_000;
        w.macro_economy
            .set_test_local_inventory(&center, "rice", (amount / 2) as f64 / 1000.);
        w.macro_economy.set_test_local_inventory(
            &center,
            "potatoes",
            (amount - amount / 2) as f64 / 1000.,
        );
        let stocks = STAPLES.map(|g| inventory(&w, &center, g));
        let before = w.ledger.cash_conservation();
        let buyer = w.ledger.default_account(owner).unwrap().cash;
        let sold = w.ledger.market_cash(&seller);
        w.advance_army_day().unwrap();
        let o = &w.armies()[ID].ordnance;
        let r = o.rations.as_ref().unwrap();
        assert!(r.linked);
        assert_eq!(r.required_milli, expected);
        assert_eq!(r.issued_milli(), amount);
        assert_eq!(r.shortfall_milli(), expected - amount);
        assert_eq!(r.spending() > 0, amount > 0);
        assert_eq!(r.spending(), o.last_spending);
        assert_eq!(
            r.spending(),
            buyer - w.ledger.default_account(owner).unwrap().cash
        );
        assert_eq!(r.spending(), w.ledger.market_cash(&seller) - sold);
        assert_eq!(w.ledger.cash_conservation(), before);
        assert_eq!(before.0 - before.1, 0);
        assert!(r.valid(&w, ID, o));
        for (good, start) in STAPLES.into_iter().zip(stocks) {
            let issued: i64 = r
                .lots
                .iter()
                .filter(|l| l.good == good)
                .map(|l| l.quantity_milli)
                .sum();
            assert_eq!(start - inventory(&w, &center, good), issued);
            assert!(!o.field_stores_milli.contains_key(good));
        }
        let facts = w.staff_readings(ID, std::iter::empty()).unwrap();
        assert_eq!(facts.field_rations_bp, Some(bp));
        assert!(!facts.ration_path_missing);
        assert_eq!(facts.reachable_food_bp, Some(0));
        println!(
            "{owner} demand={expected} issued={amount} bp={bp} paid={} cash_delta=0",
            r.spending()
        );
    }
}

#[test]
fn limited_free_treasury_uses_precise_price_and_does_not_replay() {
    let b = opening();
    let (mut w, center, _) = ready(&b, 2);
    let owner = CASES[2].1;
    let account = w.ledger.treasury_account(owner).unwrap();
    let hold = w.ledger.default_account(owner).unwrap().available - 20;
    w.ledger.reserve("ration:hold", &account, hold).unwrap();
    w.macro_economy
        .set_test_local_inventory(&center, "bread", 10.);
    w.macro_economy
        .local
        .get_mut(&center)
        .unwrap()
        .goods
        .get_mut("bread")
        .unwrap()
        .set_price(100.49);
    // Opening quotes reconstruct the local posted price. Preserve its
    // fractional tick and independently check the ceiling invoice boundary.
    let unit = w.market_unit_at(CASES[2].0).unwrap().to_owned();
    let price = w
        .local_market_quote(&unit, &center, "bread")
        .unwrap()
        .unit_centimes;
    let quote = |n| {
        w.macro_economy
            .retail_quote(&unit, &center, "bread", n, price)
            .unwrap()
            .amount_centimes
    };
    let first_too_costly = (1..=1000).find(|&n| quote(n) > 20).unwrap();
    let expected = first_too_costly - 1;
    assert!(expected > 0);
    assert_eq!(quote(expected), 20);
    let sites = w.army_sites().unwrap();
    w.procure_army_day(ID, &sites).unwrap();
    let r = w.armies()[ID].ordnance.rations.as_ref().unwrap();
    assert_eq!((r.spending(), r.issued_milli()), (20, expected));
    assert_eq!(inventory(&w, &center, "bread"), 10_000 - expected);
    assert_eq!(w.ledger.default_account(owner).unwrap().available, 0);
    w.ledger.release("ration:hold", hold).unwrap();
    let before_retry = w.snapshot();
    w.procure_army_day(ID, &sites).unwrap();
    assert!(
        w.snapshot() == before_retry,
        "unfreezing funds must not repeat a day"
    );
}

#[test]
fn cut_supply_is_not_an_empty_shop_or_access_to_distant_stocks() {
    let b = opening();
    let (mut w, center, _) = ready(&b, 0);
    let (_, owner, district, _) = CASES[0];
    w.macro_economy
        .set_test_local_inventory(&center, "bread", 20.);
    territory(
        &mut w,
        "ration_cut",
        TerritorialChange::Transfer {
            regions: [AdminId::from_pixel(district).unwrap()].into(),
            from: owner.into(),
            to: CASES[1].1.into(),
        },
    );
    w.refresh_administrative_markets();
    let money = w.ledger.default_account(owner).unwrap().cash;
    let sites = w.army_sites().unwrap();
    assert!(sites.procurement_sources(&w, &w.armies()[ID]).is_empty());
    w.procure_army_day(ID, &sites).unwrap();
    let r = w.armies()[ID].ordnance.rations.as_ref().unwrap();
    assert!(!r.linked);
    assert_eq!(r.issued_milli(), 0);
    assert_eq!(r.shortfall_milli(), r.required_milli);
    assert_eq!(w.ledger.default_account(owner).unwrap().cash, money);
    assert_eq!(inventory(&w, &center, "bread"), 20_000);
    let facts = w.staff_readings(ID, std::iter::empty()).unwrap();
    assert!(facts.ration_path_missing);
    assert_eq!(facts.field_rations_bp, None);
}

#[test]
fn native_slot_preserves_rations_and_next_day_uses_remaining_personnel() {
    let b = opening();
    let (place, owner, _, size) = CASES[2];
    let mut w = b.create("empire_of_japan").unwrap();
    wave5::fund(&mut w, owner, 1_000_000, "daily_rations");
    w.recruit_army(ID, owner, place, 1000, size).unwrap();
    w.refresh_administrative_markets();
    let unit = w.market_unit_at(place).unwrap().to_owned();
    let center = w.stock_center(&unit, place);
    w.macro_economy
        .set_test_local_inventory(&center, "bread", 100_000.);
    assert!(!w.snapshot()["armies"]["units"][ID]["ordnance"]
        .as_object()
        .unwrap()
        .contains_key("rations"));
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    let r = w.armies()[ID].ordnance.rations.as_ref().unwrap();
    assert_eq!(r.personnel, 1000);
    assert!(r.issued_milli() > 0);
    let mut bad = w.snapshot();
    bad["armies"]["units"][ID]["ordnance"]["rations"]["lots"][0]["quantity_milli"] =
        json!(r.lots[0].quantity_milli - 1);
    assert!(b
        .restore_native(serde_json::from_value(bad).unwrap())
        .is_err());
    let mut missing = w.snapshot();
    missing["armies"]["units"][ID]["ordnance"]["rations"]["lots"] = json!([]);
    assert!(b
        .restore_native(serde_json::from_value(missing).unwrap())
        .is_err());
    let mut restored = resume(&b, &w, 713);
    assert!(
        restored.snapshot() == w.snapshot(),
        "native roundtrip changed the world"
    );
    let sites = restored.army_sites().unwrap();
    restored.procure_army_day(ID, &sites).unwrap();
    assert!(
        restored.snapshot() == w.snapshot(),
        "load replayed a ration issue"
    );
    for state in [&mut w, &mut restored] {
        assert_eq!(state.demobilize_army(owner, ID, 2500).unwrap(), 250);
        state
            .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        let r = state.armies()[ID].ordnance.rations.as_ref().unwrap();
        assert_eq!(r.personnel, 750);
        assert_eq!(r.required_milli, 750 * state.staple_weight_target());
        let (actual, authorized) = state.ledger.cash_conservation();
        assert_eq!(actual - authorized, 0);
    }
    assert!(
        restored.snapshot() == w.snapshot(),
        "native continuation diverged"
    );
}

/// Two formations share one physical centre; casualties remain distinct from
/// wounded attached personnel, and neither unit can consume the other's lot.
#[test]
fn two_formations_share_the_stock_once_and_exclude_captives() {
    let b = opening();
    let (mut w, center, seller) = ready(&b, 1);
    let (place, owner, _, size) = CASES[1];
    let other = "army:ration_b";
    w.recruit_army(other, owner, place, 600, size).unwrap();
    w.record_tactical_losses(ID, 120, 80).unwrap();
    w.refresh_administrative_markets();
    let a = &w.armies()[ID];
    assert!(a.condition.wounded > 0);
    assert_eq!(a.condition.captured, 80);
    let present = a.strength + a.condition.wounded;
    let need = present as i64 * w.staple_weight_target();
    let stock = need + 250;
    w.macro_economy
        .set_test_local_inventory(&center, "bread", stock as f64 / 1000.);
    let cash = w.ledger.default_account(owner).unwrap().cash;
    let market = w.ledger.market_cash(&seller);
    let sites = w.army_sites().unwrap();
    w.procure_army_day(ID, &sites).unwrap();
    w.procure_army_day(other, &sites).unwrap();
    let first = w.armies()[ID].ordnance.rations.as_ref().unwrap();
    let second = w.armies()[other].ordnance.rations.as_ref().unwrap();
    assert_eq!(first.personnel, present);
    assert_eq!(first.issued_milli(), need);
    assert_eq!(second.issued_milli(), 250);
    assert_eq!(first.issued_milli() + second.issued_milli(), stock);
    assert_eq!(inventory(&w, &center, "bread"), 0);
    let spent = first.spending() + second.spending();
    assert_eq!(cash - w.ledger.default_account(owner).unwrap().cash, spent);
    assert_eq!(w.ledger.market_cash(&seller) - market, spent);
}

#[test]
fn short_daily_issue_closes_its_project_at_the_receipt_and_does_not_reopen() {
    use crate::formal_bootstrap::allocation::{AllocationChange, AllocationPhase, Satisfaction};
    let b = opening();
    let (mut w, center, seller) = ready(&b, 1);
    let key = "preserved_food";
    let before = w.allocation_view(ID).unwrap().active;
    w.apply_player_allocation(ID, AllocationChange::Target(key.into(), Some(Satisfaction::Medium))).unwrap();
    w.apply_player_allocation(ID, AllocationChange::Start(key.into())).unwrap();
    let number = w.allocation_serial(ID, key).unwrap();
    assert_eq!(w.allocation_view(ID).unwrap().active, before + 1);
    let full = w.staple_weight_target() * 1000;
    let supply = full / 4;
    w.macro_economy.set_test_local_inventory(&center, "bread", supply as f64 / 1000.);
    let paid = w.ledger.market_cash(&seller);
    w.advance_army_day().unwrap();
    let receipt = w.armies()[ID].ordnance.rations.as_ref().unwrap();
    assert_eq!(receipt.issued_milli(), supply);
    assert!(receipt.spending() > 0);
    assert_eq!(w.ledger.market_cash(&seller) - paid, receipt.spending());
    let after = w.ledger.cash_conservation();
    w.advance_allocations().unwrap();
    assert_eq!(w.allocation_phase(ID, key, number), Some(AllocationPhase::Failed));
    let view = w.allocation_view(ID).unwrap();
    let item = view.items.iter().find(|item| item.id == key).unwrap();
    assert!(item.detail.contains("短发"));
    assert!(!item.stopped && item.manual);
    assert_eq!(view.active, before);
    w.macro_economy.set_test_local_inventory(&center, "bread", full as f64 / 1000.);
    w.clock.advance_minutes(crate::formal_clock::MINUTES_PER_DAY).unwrap();
    w.advance_army_day().unwrap();
    w.advance_allocations().unwrap();
    assert_eq!(w.armies()[ID].ordnance.rations.as_ref().unwrap().issued_milli(), Satisfaction::Medium.limit(full));
    assert_eq!(w.allocation_phase(ID, key, number), Some(AllocationPhase::Failed));
    assert_eq!(w.allocation_serial(ID, key), Some(number));
    assert_eq!(w.ledger.cash_conservation(), after);
}

#[test]
fn daily_supply_splits_one_shelf_by_gap_then_charter_and_priority() {
    use crate::formal_bootstrap::allocation::{AllocationChange,Priority};
    let b=opening();
    let (place,owner,_,scale)=CASES[1];
    let other="army:ration_b";
    for (mode,stock,expected) in [(0,1000,[625,375]),(1,750,[250,500]),(2,500,[0,500])] {
        let (mut w,center,seller)=ready(&b,1);
        w.recruit_army(other,owner,place,600,scale).unwrap();
        w.refresh_administrative_markets();
        assert_eq!(w.army_directive(ID).priority,w.army_directive(other).priority);
        if mode==1 {
            for (id,weight) in [(ID,1),(other,2)] {
                w.apply_player_allocation(id,AllocationChange::Share("preserved_food".into(),Some(weight))).unwrap();
            }
        } else if mode==2 {
            w.apply_player_allocation(other,AllocationChange::Priority("preserved_food".into(),Priority::First)).unwrap();
        }
        w.macro_economy.set_test_local_inventory(&center,"bread",stock as f64/1000.);
        let cash=w.ledger.default_account(owner).unwrap().cash;
        let sold=w.ledger.market_cash(&seller);
        w.advance_army_day().unwrap();
        let mut total=0;
        for (id,amount) in [ID,other].into_iter().zip(expected) {
            let o=&w.armies()[id].ordnance;
            let receipt=o.rations.as_ref().unwrap();
            assert_eq!(receipt.issued_milli(),amount,"case {mode}, {id}");
            assert!(receipt.valid(&w,id,o));
            total+=receipt.spending();
        }
        assert_eq!(inventory(&w,&center,"bread"),0);
        assert_eq!(w.ledger.market_cash(&seller)-sold,total);
        assert_eq!(cash-w.ledger.default_account(owner).unwrap().cash,total);
    }
}

#[test]
fn daily_supply_prioritizes_later_unit_on_one_treasury() {
    use crate::formal_bootstrap::allocation::{AllocationChange,Priority};
    let b=opening();
    let (mut w,center,seller)=ready(&b,2);
    let (place,owner,_,scale)=CASES[2];
    let other="army:ration_b";
    w.recruit_army(other,owner,place,600,scale).unwrap();
    w.refresh_administrative_markets();
    assert_eq!(w.army_directive(ID).priority,w.army_directive(other).priority);
    w.apply_player_allocation(other,AllocationChange::Priority("preserved_food".into(),Priority::First)).unwrap();
    w.macro_economy.set_test_local_inventory(&center,"bread",10.);
    let unit=w.market_unit_at(place).unwrap();
    let price=w.local_market_quote(unit,&center,"bread").unwrap().unit_centimes;
    let bill=w.macro_economy.retail_quote(unit,&center,"bread",600*w.staple_weight_target(),price).unwrap().amount_centimes;
    let treasury=w.ledger.treasury_account(owner).unwrap();
    let hold=w.ledger.default_account(owner).unwrap().available-bill;
    w.ledger.reserve("ration:pooled",&treasury,hold).unwrap();
    let sold=w.ledger.market_cash(&seller);
    w.advance_army_day().unwrap();
    let second=w.armies()[other].ordnance.rations.as_ref().unwrap();
    assert_eq!(second.shortfall_milli(),0);
    assert_eq!(second.spending(),bill);
    assert_eq!(w.armies()[ID].ordnance.rations.as_ref().unwrap().issued_milli(),0);
    assert_eq!(w.ledger.market_cash(&seller)-sold,bill);
    assert_eq!(inventory(&w,&center,"bread"),10_000-second.issued_milli());
    assert_eq!(w.ledger.default_account(owner).unwrap().available,0);
}

#[test]
fn treasury_with_no_unreserved_funds_does_not_take_food_on_credit() {
    let b = opening();
    let (mut w, center, _) = ready(&b, 0);
    let owner = CASES[0].1;
    let treasury = w.ledger.treasury_account(owner).unwrap();
    let cash = w.ledger.default_account(owner).unwrap().available;
    w.ledger.reserve("rations:held", &treasury, cash).unwrap();
    w.macro_economy
        .set_test_local_inventory(&center, "potatoes", 100.);
    let sites = w.army_sites().unwrap();
    let ledger_before = w.ledger.snapshot();
    w.procure_army_day(ID, &sites).unwrap();
    let r = w.armies()[ID].ordnance.rations.as_ref().unwrap();
    assert!(r.linked && r.lots.is_empty());
    assert_eq!(r.shortfall_milli(), r.required_milli);
    assert_eq!(inventory(&w, &center, "potatoes"), 100_000);
    assert!(w.ledger.snapshot() == ledger_before);
    let facts = w.staff_readings(ID, std::iter::empty()).unwrap();
    assert_eq!(facts.field_rations_bp, Some(0));
    assert_eq!(facts.reachable_food_bp, Some(10_000));
}

#[test]
fn invalid_supply_quotes_are_reported_without_debit_or_blocking_valid_lots() {
    let b = opening();
    let (place, owner, _, scale) = CASES[0];
    let mut w = b.create("empire_of_japan").unwrap();
    wave5::fund(&mut w, owner, 1_000_000, "quote_errors");
    // Settle once so the real book consults local prices rather than opening estimates.
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    w.recruit_army(ID, owner, place, 1000, scale).unwrap();
    w.refresh_administrative_markets();
    let sites = w.army_sites().unwrap();
    let sources = sites.procurement_sources(&w, &w.armies()[ID]);
    assert_eq!(sources.len(), 1);
    let (unit, center, _) = &sources[0];
    for good in STAPLES.into_iter().chain(MILITARY_GOODS) {
        let available = if matches!(good, "ammunition" | "bread" | "rice") { 10. } else { 0. };
        w.macro_economy.set_test_local_inventory(center, good, available);
    }
    // A wrong market returns an error; zero prices are otherwise valid reads.
    assert!(w.army_supply_price(ID, "missing-unit", center, "rice").is_none());
    for good in ["ammunition", "bread"] {
        w.macro_economy.local.get_mut(center).unwrap().goods.get_mut(good).unwrap().price_centimes = 0;
    }
    let opening = w.ledger.default_account(owner).unwrap().cash;
    let balance = w.ledger.cash_conservation();
    w.procure_army_day(ID, &sites).unwrap();
    let report = crate::diagnostics::current_report();
    for (good, cause) in [("rice", "unit=missing-unit"), ("ammunition", "unit_centimes=0"), ("bread", "unit_centimes=0")] {
        assert!(report.diagnostics.iter().any(|d| {
            d.code == "ARMY_SUPPLY_QUOTE_REJECTED" && d.record_id.as_deref() == Some(ID)
                && d.dependency_id.as_deref() == Some(center.as_str())
                && d.field.as_deref() == Some(good) && d.cause.contains(cause)
                && d.cause.contains(&format!("day={}", w.clock.current_day()))
                && (good == "rice" || d.cause.contains(unit.as_str()))
        }), "missing quote diagnostic for {good}: {report}");
    }
    let o = &w.armies()[ID].ordnance;
    assert_eq!(o.last_day, Some(w.clock.current_day()));
    assert!(!o.last_bought_milli.contains_key("ammunition"));
    for good in ["ammunition", "bread"] {
        assert_eq!(inventory(&w, center, good), 10_000);
    }
    let food = o.rations.as_ref().unwrap();
    assert!(food.spending() > 0);
    assert_eq!(food.lots.len(), 1);
    assert_eq!(food.lots[0].good, "rice");
    assert_eq!(10_000 - inventory(&w, center, "rice"), food.issued_milli());
    assert_eq!(opening - w.ledger.default_account(owner).unwrap().cash, food.spending());
    assert_eq!(w.ledger.cash_conservation(), balance);
    let settled = w.snapshot();
    w.procure_army_day(ID, &sites).unwrap();
    assert!(w.snapshot() == settled, "successful daily close must not issue twice");
}
