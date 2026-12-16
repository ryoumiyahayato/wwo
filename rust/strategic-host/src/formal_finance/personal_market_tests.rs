use super::*;
use crate::{
    formal_bootstrap::{organization_registration::OrganizationKind, WorldBootstrap},
    formal_clock::MINUTES_PER_DAY,
    formal_save::{read_native_slot, write_native_slot},
};

fn cash(w: &InitialWorld) -> (i128, i128) {
    let pair = w.ledger.cash_conservation();
    assert_eq!(pair.0 - pair.1, 0);
    pair
}

// These are independent invariants. Domestic stock is the consolidation of
// the physical catchments: never add the two books to each other.
fn stocks(w: &InitialWorld, good: &str) -> (i64, i64) {
    let (unit, center) = w.personal_location().unwrap();
    let held = w.holding_milli(good) + w.pledged_milli(good);
    let count = |n: f64| (n * 1000.).round() as i64 + held;
    (count(w.macro_economy.local[&center].goods[good].inventory),
        count(w.macro_economy.markets()[&unit].commodities[good].inventory))
}

// Use distinct opening accounts, never a reserve conversion, balance edit or money voucher.
fn donor(w: &InitialWorld) -> String {
    w.named_people().find(|&id| id != w.player && w.ledger.default_account(id)
        .is_some_and(|b| b.available >= 2_000)).expect("opening subscriber with 2,000 free").to_owned()
}

fn endow(w: &mut InitialWorld, target: &str, id: &str) {
    let before = cash(w);
    let from = w.ledger.default_account(&donor(w)).unwrap().account_id.to_owned();
    w.ledger.transfer(id, &from, target, 2_000, 0, "employer_reserve", id).unwrap();
    assert_eq!(cash(w), before);
}

fn funded_bank(w: &mut InitialWorld, local: bool) -> String {
    let (unit, center) = w.personal_location().unwrap();
    let id = w.organizations().find(|org|
        matches!(org.kind, OrganizationKind::Conglomerate | OrganizationKind::Enterprise)
        && (if local { org.unit == unit && w.stock_center(&unit, &org.place) == center } else { org.unit != unit })
        && !w.player_directs(&org.id) && !w.private_credit().banks.contains_key(&org.id))
        .expect("registered institution").id.clone();
    w.register_commercial_bank(&id, BankPolicy::default()).unwrap();
    let before = cash(w);
    // The dated scenario has six fully funded anchor people, not one per
    // polity. Three non-player subscribers support a 1,200 single-name limit.
    let subscriptions = if local { 3 } else { 1 };
    for n in 0..subscriptions {
        w.subscribe_bank_capital(&format!("sub:{id}:{n}"), &id, &donor(w), 2_000).unwrap();
        assert_eq!(cash(w), before);
    }
    id
}

fn fund_market(w: &mut InitialWorld) {
    let (unit, _) = w.personal_location().unwrap();
    let market = w.macro_economy.markets()[&unit].id.clone();
    w.ledger.ensure_market_seller(&market).unwrap();
    endow(w, &format!("account:market_receipts:{market}"), "test-spot-float");
}

fn roundtrip(b: &WorldBootstrap, w: &InitialWorld) -> InitialWorld {
    let path = std::env::temp_dir().join(format!("wwo-personal-{}-{}.json",
        std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    write_native_slot(&path, w).unwrap();
    let result = read_native_slot(&path, b);
    std::fs::remove_file(&path).unwrap();
    let resumed = result.unwrap();
    assert_eq!(cash(&resumed), cash(w));
    assert!(resumed.ledger.snapshot() == w.ledger.snapshot(), "native slot changed ledger");
    assert_eq!(serde_json::to_value(resumed.private_credit()).unwrap(), serde_json::to_value(w.private_credit()).unwrap());
    resumed
}

#[test]
fn personal_market_trade_rising_bid_credit_payoff_and_native_slot() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("german_empire").unwrap();
    let bank = funded_bank(&mut w, true);
    fund_market(&mut w);
    let me = w.balance().unwrap().account_id.to_owned();
    endow(&mut w, &me, "test-owner-funds");
    let (unit, center) = w.personal_location().unwrap();
    let before = cash(&w);
    let gold = w.macro_economy.markets()[&unit].gold_reserve_units;
    let initial_stock = stocks(&w, "coal");
    let initial_cash = w.balance().unwrap().cash;
    let paid = w.buy_personal_spot("buy", "coal", 1_000).unwrap();
    assert_eq!(w.holding_milli("coal"), 1_000);
    assert_eq!(w.balance().unwrap().cash, initial_cash - paid);
    assert_eq!(stocks(&w, "coal"), initial_stock);
    assert_eq!(cash(&w), before);
    // A local demand shock raises the actual opening quote. No caller-provided bid.
    let node = w.macro_economy.local.get_mut(&center).unwrap();
    let prior = node.input_orders.insert("coal".into(), 100. * (1. + node.goods["coal"].inventory));
    let received = w.sell_personal_spot("sell", "coal", 1_000).unwrap();
    assert!(received > paid, "paid={paid} received={received}");
    assert_eq!(w.balance().unwrap().cash, initial_cash + received - paid);
    assert_eq!(w.holding_milli("coal"), 0);
    assert_eq!(stocks(&w, "coal"), initial_stock);
    assert_eq!(cash(&w), before);
    assert_eq!(w.macro_economy.markets()[&unit].gold_reserve_units, gold);
    let orders = &mut w.macro_economy.local.get_mut(&center).unwrap().input_orders;
    if let Some(n) = prior { orders.insert("coal".into(), n); } else { orders.remove("coal"); }
    let amount = w.balance().unwrap().cash;
    let id = w.request_personal_loan("line", &bank, 1_200, None).unwrap();
    assert_eq!(w.balance().unwrap().cash, amount + 1_200);
    assert_eq!(cash(&w), before);
    assert_eq!(stocks(&w, "coal"), initial_stock);
    let mut w = roundtrip(&b, &w);
    assert_eq!(stocks(&w, "coal"), initial_stock);
    assert!(w.buy_personal_spot("buy", "coal", 1_000).is_err());
    // 1,200 * 800 bp * four days accrues one whole centime before coupon one.
    for _ in 0..4 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        cash(&w);
    }
    // Production, meals and ordinary issuances happen during day settlement;
    // compare transfers against the post-settlement world, not against yesterday.
    let after_day = cash(&w);
    let held = stocks(&w, "coal");
    let me = w.balance().unwrap().cash;
    let bank_owner = w.private_credit().banks[&bank].owner();
    let bank_cash = w.ledger.default_account(&bank_owner).unwrap().cash;
    assert_eq!(w.repay_personal_loan(&id).unwrap(), 1_201);
    assert!(w.repay_personal_loan(&id).is_err());
    assert_eq!(w.balance().unwrap().cash, me - 1_201);
    assert_eq!(w.ledger.default_account(&bank_owner).unwrap().cash, bank_cash + 1_201);
    assert_eq!(cash(&w), after_day);
    assert_eq!(stocks(&w, "coal"), held);
    let resumed = roundtrip(&b, &w);
    let loan = &resumed.private_credit().loans[&id];
    assert!(loan.closed);
    assert_eq!((loan.paid_principal, loan.paid_interest), (1_200, 1));
    assert_eq!(stocks(&resumed, "coal"), held);
    println!("spot {center} coal 1000 milli: buy={paid} sell={received}; principal=1200 interest=1; cash_delta=0 stock_delta=0");
}

#[test]
fn personal_market_pledge_blocks_sale_meals_and_double_borrow_after_restore() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("german_empire").unwrap();
    let bank = funded_bank(&mut w, true);
    let before = cash(&w);
    // Pick actual food that this catchment has sufficient physical stock of,
    // valued at roughly 1,050 centimes. Don't edit price, quantity or liquidity.
    let (good, qty) = crate::formal_livelihood::STAPLES.into_iter().find_map(|good| {
        let price = w.quote_stock(good, 1_000).ok()?.unit_centimes;
        let qty = 1_050_000 / price;
        w.quote_stock(good, qty).ok().map(|_| (good, qty))
    }).expect("backed edible collateral");
    let stock = stocks(&w, good);
    w.buy_personal_spot("grain", good, qty).unwrap();
    let (unit, center) = w.personal_location().unwrap();
    let bid = w.freight_bid_at(&unit, &center, good, qty).unwrap().amount_centimes;
    let limit = fraction(bid, COLLATERAL_LENDING_BP, BP);
    assert!(limit >= 500);
    assert!(w.request_personal_loan("too_much", &bank, limit + 1, Some((good, qty))).is_err());
    let id = w.request_personal_loan("pledge", &bank, 500, Some((good, qty))).unwrap();
    assert_eq!(cash(&w), before);
    assert_eq!(stocks(&w, good), stock);
    let mut invalid = w.snapshot();
    invalid["holdings"].as_object_mut().unwrap().remove(&w.player);
    assert!(b.restore_native(serde_json::from_value(invalid).unwrap()).is_err());
    let mut w = roundtrip(&b, &w);
    assert_eq!((w.holding_milli(good), w.pledged_milli(good)), (0, qty));
    assert!(w.sell_personal_spot("locked", good, qty).is_err());
    assert!(w.consume_purchased_stock(good, 1).is_err());
    assert!(w.request_personal_loan("second", &bank, 500, None).is_err());
    let payer = w.balance().unwrap();
    let (account, available) = (payer.account_id.to_owned(), payer.available);
    w.ledger.reserve("test", &account, available).unwrap();
    let untouched = w.ledger.snapshot();
    assert!(w.repay_personal_loan(&id).is_err());
    assert_eq!(w.ledger.snapshot(), untouched);
    assert_eq!(w.pledged_milli(good), qty);
    // A missed coupon must not release the lien. Recover from a real later
    // payment; no fictitious repossession, write-off or replacement grain.
    w.service_funded_loans(7).unwrap();
    assert_eq!(w.private_credit().loans[&id].first_overdue_day, Some(7));
    assert_eq!(cash(&w), before);
    assert_eq!(stocks(&w, good), stock);
    assert_eq!(w.pledged_milli(good), qty);
    w.ledger.release("test", available).unwrap();
    for day in [8, 14, 21, 28] {
        w.service_funded_loans(day).unwrap();
        assert_eq!(cash(&w), before);
        assert_eq!(stocks(&w, good), stock);
        if day < 28 { assert_eq!(w.pledged_milli(good), qty); }
    }
    let loan = &w.private_credit().loans[&id];
    assert!(loan.closed && loan.paid_interest > 0);
    assert_eq!((w.holding_milli(good), w.pledged_milli(good)), (qty, 0));
    println!("{good} qty={qty} bid={bid} LTV_limit={limit} pledged_principal=500 interest={} missed_coupon=7 released=28; cash_delta=0 stock_delta=0", loan.paid_interest);
}

#[test]
fn personal_market_rejects_unfunded_or_invalid_orders_without_side_effects() {
    let mut w = WorldBootstrap::load().unwrap().create("german_empire").unwrap();
    let bank = funded_bank(&mut w, true);
    let remote = funded_bank(&mut w, false);
    let before = cash(&w);
    let stock = stocks(&w, "potatoes");
    let wallet = w.balance().unwrap();
    let (account, total) = (wallet.account_id.to_owned(), wallet.available);
    w.ledger.reserve("unavailable", &account, total).unwrap();
    assert!(w.buy_personal_spot("retry", "potatoes", 1000).is_err());
    w.ledger.release("unavailable", total).unwrap();
    let loan_before = w.ledger.snapshot();
    assert!(w.request_personal_loan("abroad", &remote, 400, None).is_err());
    assert!(w.request_personal_loan("oversize", &bank, total, None).is_err());
    assert_eq!(w.ledger.snapshot(), loan_before);
    assert_eq!(w.private_credit().loans().count(), 0);
    assert!(w.buy_personal_spot("invalid", "not-a-good", 1000).is_err());
    assert!(w.buy_personal_spot("zero", "potatoes", 0).is_err());
    w.buy_personal_spot("retry", "potatoes", 1_000).unwrap();
    let unit = w.player_market_unit().unwrap();
    let market = w.macro_economy.markets()[unit].id.clone();
    let account = w.ledger.default_account(&market).unwrap().account_id.to_owned();
    let reserve = w.ledger.market_cash(&market);
    w.ledger.reserve("frozen", &account, reserve).unwrap();
    let previous = w.ledger.snapshot();
    assert!(w.sell_personal_spot("retry-sale", "potatoes", 1_000).is_err());
    assert!(w.sell_personal_spot("oversell", "potatoes", 1_001).is_err());
    assert_eq!(w.ledger.snapshot(), previous);
    assert_eq!(w.holding_milli("potatoes"), 1_000);
    assert_eq!(cash(&w), before);
    assert_eq!(stocks(&w, "potatoes"), stock);
    w.ledger.release("frozen", reserve).unwrap();
    fund_market(&mut w);
    w.sell_personal_spot("retry-sale", "potatoes", 500).unwrap();
    assert!(w.sell_personal_spot("retry-sale", "potatoes", 500).is_err());
    assert_eq!(w.holding_milli("potatoes"), 500);
    assert_eq!(stocks(&w, "potatoes"), stock);
    assert_eq!(cash(&w), before);
}

#[test]
fn personal_market_distinct_openings_and_legacy_empty_stock() {
    let b = WorldBootstrap::load().unwrap();
    for source in ["country_fra", "german_empire", "empire_of_japan"] {
        let mut w = b.create(source).unwrap();
        if source == "german_empire" {
            let mut slot = w.snapshot();
            slot.as_object_mut().unwrap().remove("holdings");
            slot.as_object_mut().unwrap().remove("settled_purchase_requests");
            w = b.restore_native(serde_json::from_value(slot).unwrap()).unwrap();
            assert_eq!(w.goods_held().count(), 0);
        }
        fund_market(&mut w);
        let original = cash(&w);
        let stock = stocks(&w, "potatoes");
        w.buy_personal_spot("goods1", "potatoes", 500).unwrap();
        w.buy_personal_spot("goods2", "potatoes", 500).unwrap();
        w.sell_personal_spot("out", "potatoes", 750).unwrap();
        assert_eq!(w.holding_milli("potatoes"), 250);
        assert_eq!(cash(&w), original);
        assert_eq!(stocks(&w, "potatoes"), stock);
        println!("{source} potatoes 500+500-750 = 250 milli; cash_delta=0 stock_delta=0");
    }
    // An opening without local wheat cannot debit the national book and
    // pretend delivery. Exercise the actual shortage exposed in that market.
    let mut w = b.create("united_states_1900").unwrap();
    let (_, center) = w.personal_location().unwrap();
    let quantity = (w.macro_economy.local[&center].goods["wheat"].inventory * 1000.).ceil() as i64 + 1;
    let before = cash(&w);
    let stock = stocks(&w, "wheat");
    let wallet = w.balance().unwrap().cash;
    assert!(w.buy_personal_spot("exhausted", "wheat", quantity).is_err());
    assert_eq!(w.balance().unwrap().cash, wallet);
    assert_eq!(cash(&w), before);
    assert_eq!(stocks(&w, "wheat"), stock);
}

#[test]
fn personal_market_bank_holds_fail_before_issue_or_early_payoff() {
    let mut w = WorldBootstrap::load().unwrap().create("german_empire").unwrap();
    let bank = funded_bank(&mut w, true);
    let account = w.private_credit().banks[&bank].account.clone();
    let before = cash(&w);
    let available = w.ledger.default_account(&w.private_credit().banks[&bank].owner()).unwrap().available;
    w.ledger.reserve("other-bank-hold", &account, available).unwrap();
    let locked = w.ledger.snapshot();
    assert!(w.request_personal_loan("line", &bank, 500, None).is_err());
    assert_eq!(w.ledger.snapshot(), locked);
    assert_eq!(w.private_credit().loans().count(), 0);
    w.ledger.release("other-bank-hold", available).unwrap();
    let id = w.request_personal_loan("line", &bank, 500, None).unwrap();
    assert_eq!(cash(&w), before);
    // An unexpected additional hold used to make update_reserve fail *after*
    // cash moved. The operation must now fail before its first payment.
    w.ledger.reserve("other-bank-hold", &account, 1).unwrap();
    let locked = w.ledger.snapshot();
    assert!(w.repay_personal_loan(&id).is_err());
    assert_eq!(w.ledger.snapshot(), locked);
    assert_eq!(w.private_credit().loans[&id].remaining_principal, 500);
    w.ledger.release("other-bank-hold", 1).unwrap();
    assert_eq!(w.repay_personal_loan(&id).unwrap(), 500);
    assert_eq!(cash(&w), before);
}

#[test]
fn personal_market_estate_keeps_pledge_and_deposit_title_on_native_reload() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("german_empire").unwrap();
    let bank = funded_bank(&mut w, true);
    let former = w.player.clone();
    let heir = w.will_deputy().unwrap().to_owned();
    w.designate_will_heir(Some(&heir)).unwrap();
    let before = cash(&w);
    let vouchers = w.ledger.monetary_vouchers().len();
    let personal = w.balance().unwrap().account_id.to_owned();
    endow(&mut w, &personal, "estate-deposit-balance");
    w.deposit_in_bank("estate-deposit", &bank, &former, 30).unwrap();
    let (good, qty) = crate::formal_livelihood::STAPLES.into_iter().find_map(|good| {
        let quantity = 1_050_000 / w.quote_stock(good, 1_000).ok()?.unit_centimes;
        w.quote_stock(good, quantity).ok().map(|_| (good, quantity))
    }).unwrap();
    w.buy_personal_spot("estate-grain", good, qty).unwrap();
    let id = w.request_personal_loan("estate_pledge", &bank, 500, Some((good, qty))).unwrap();
    let next = crate::formal_character::political_death(&w.player, &w.identities, w.character.day,
        &w.character, &former, "regression: named casualty").unwrap();
    w.settle_person_death(&former, 0).unwrap();
    w.character = next;
    w.settle_will_succession().unwrap();
    let mut w = roundtrip(&b, &w);
    assert_eq!(w.player, heir);
    assert_eq!(w.ledger.default_account(&former).unwrap().cash, 0);
    assert_eq!((w.holding_milli(good), w.pledged_milli(good)), (0, qty));
    assert!(w.sell_personal_spot("estate-locked", good, qty).is_err());
    assert!(w.request_personal_loan("estate_second", &bank, 500, None).is_err());
    assert!(w.request_bank_withdrawal(&bank, &former, 30).is_err());
    w.request_bank_withdrawal(&bank, &heir, 30).unwrap();
    assert_eq!(w.repay_personal_loan(&id).unwrap(), 500);
    assert_eq!((w.holding_milli(good), w.pledged_milli(good)), (qty, 0));
    let mut w = roundtrip(&b, &w);
    assert_eq!(cash(&w), before);
    assert_eq!(w.ledger.monetary_vouchers().len(), vouchers);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(w.ledger.default_account(&former).unwrap().cash, 0);
    assert!(w.ledger.personal_receipts(&former).any(|r| r.kind == "bank_withdrawal" && r.amount == 30));
    assert!(w.ledger.personal_receipts(&heir).any(|r| r.kind == "inheritance" && r.minute == MINUTES_PER_DAY && r.amount >= 30));
    roundtrip(&b, &w);
}
