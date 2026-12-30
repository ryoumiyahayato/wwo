use super::*;
use crate::formal_bootstrap::{
    finance::{BondOrder, BondPurpose, TaxRates},
    WorldBootstrap,
};
const US: &str = "organization:gov_united_states_1900";
const JP: &str = "organization:gov_empire_of_japan";

fn balanced(w: &InitialWorld) -> io::Result<()> {
    w.validate_banknotes()?;
    let (actual, authorized) = w.ledger.cash_conservation();
    assert_eq!(actual, authorized);
    assert_eq!(actual, i128::from(w.ledger.base_money()));
    Ok(())
}

#[test]
fn p494_bank_and_person_subscribe_then_redeem() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let bank = "organization:civic_us_morgan";
    let player = w.player.clone();
    super::super::credit_tests::subscribe_opening_bank(&mut w, "reserve-capital", bank, &player, 1000);
    let prior = w.private_credit().banks[bank].deposit_total();
    w.deposit_in_bank("reserve-deposit", bank, &player, 400)?;
    assert_eq!(w.private_credit().banks[bank].deposit_total(), prior + 400);
    let base = w.ledger.base_money();
    w.allocate_notes()?;
    balanced(&w)?;
    let (_, _, _, _, banks, people) = w.reserve_totals();
    assert!(banks > 0 && people > 0, "banks={banks} people={people}");
    let subscribed = w.finance.currency.as_ref().unwrap().holders[bank].face(US);
    assert!(subscribed > 0);
    assert_eq!(w.player_currency(), Wallet::default());
    w.check_492_reload(&b)?;
    w.request_bank_withdrawal(bank, &player, 400)?;
    w.allocate_notes()?;
    let (_, redeemed, _, _, after, _) = w.reserve_totals();
    assert!(after < banks && redeemed > 0);
    assert_eq!(w.finance.currency.as_ref().unwrap().holders[bank].face(US), 0);
    assert_eq!(w.private_credit().banks[bank].deposit_total(), prior + 400);
    assert_eq!(w.private_credit().banks[bank].withdrawal_requests[&player], 400);
    assert_eq!(w.ledger.base_money(), base);
    balanced(&w)?;
    w.check_492_reload(&b)
}

#[test]
fn p494_war_bond_draw_stop_and_repayment() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let id = "organization:gov_south_african_republic";
    assert!(w.active_opponent(id).is_some());
    w.set_tax_rates(
        id,
        TaxRates {
            domestic_bp: 0,
            import_bp: 0,
        },
    )?;
    let q = w.banknote_quote(id).unwrap();
    let amount = q.reserves.gold + q.reserves.silver;
    assert!(amount > 0 && q.suspension.is_none());
    // The cabinet evaluates debt against available treasury cash. Finance
    // the initial appropriation from existing balances before seeking consent.
    let treasury = w.ledger.treasury_account(id)?;
    let unit = w.currency_units()[id].clone();
    let required = amount * 10 - w.ledger.default_account(id).unwrap().available;
    if required > 0 {
        w.macro_economy.fund_scenario_treasury(&unit, &mut w.ledger, &treasury, 0, required)?;
    }
    // The historical reserve is larger than a workshop's cash balance.
    // Place the foreign issue with a funded treasury at the quoted coupon.
    let investor = "organization:gov_country_fra";
    let bond = |world: &InitialWorld, name: &str, period_days| BondOrder {
        id: name.into(),
        government: id.into(),
        investor: investor.into(),
        purpose: BondPurpose::War,
        principal: amount,
        coupon_bp: world.sovereign_coupon(id, amount, period_days, 0),
        period_days,
        periods: 1,
    };
    let first = bond(&w, "war494", 1);
    let interest = fraction(amount, i64::from(first.coupon_bp), BP);
    let opening = w.ledger.bond_investor(investor).unwrap().available;
    assert!(opening >= amount && interest > 0);
    w.issue_government_bond(first).expect("a funded war loan must pass the budget vote");
    assert_eq!(w.ledger.bond_investor(investor).unwrap().available, opening - amount);
    let recipient = w.balance().unwrap().account_id.to_owned();
    let free = w.ledger.default_account(id).unwrap().available;
    // Keep the coupon and a small working balance for the first day's
    // payroll. Only the actual proceeds of the purchase fund the gold bid.
    let spend = free - interest - amount / 20;
    assert!(spend >= amount);
    w.ledger.transfer(
        "fixture:war-spend",
        &treasury,
        &recipient,
        spend,
        0,
        "purchase",
        "war-supply",
    )?;
    let wallet = w.balance().unwrap().available;
    w.trade_player_specie(Metal::Gold, amount)?;
    assert_eq!(w.balance().unwrap().available, wallet - amount);
    assert_eq!(w.player_currency().specie.gold, amount);
    balanced(&w)?;
    w.advance_migrated_domains(1440, &BTreeMap::new())?;
    let stop = w.banknote_quote(id).unwrap();
    assert_eq!(stop.suspension, Some(Suspension::War), "{stop:?}");
    assert!(stop.gold_cover_bp.unwrap() < RUN_BP);
    assert_eq!(w.bond_payments("war494").unwrap().principal, amount);
    assert_eq!(w.bond_payments("war494").unwrap().interest, interest);
    let drawn = w.reserve_movements(w.finance.currency.as_ref().unwrap())?[id];
    assert!(drawn.gold + drawn.silver < 0);
    balanced(&w)?;
    w.check_492_reload(&b)?;
    let opening = w.ledger.bond_investor(investor).unwrap().available;
    let refusal = w.issue_government_bond(bond(&w, "bridge494", 30)).unwrap_err();
    assert!(refusal.get_ref().is_some_and(|e| e.is::<crate::org_core::parliament::Veto>()));
    assert_eq!(w.ledger.bond_investor(investor).unwrap().available, opening);
    assert!(w.bond_payments("bridge494").is_none());
    // A cancelled portion of the advance can be returned by its actual
    // recipient. There is no second loan until a fresh vote approves it.
    let returned = 9 * amount;
    assert!(returned < spend - amount && w.balance().unwrap().available >= returned);
    let minute = w.clock.snapshot().total_minutes;
    w.ledger.transfer("fixture:war-refund", &recipient, &treasury, returned,
        minute, "purchase", "war-supply")?;
    w.issue_government_bond(bond(&w, "covered494", 30)).expect("backed refinancing must clear the vote");
    assert_eq!(w.ledger.bond_investor(investor).unwrap().available, opening - amount);
    w.advance_migrated_domains(1440, &BTreeMap::new())?;
    let resumed = w.banknote_quote(id).unwrap();
    assert_eq!(resumed.suspension, None, "{resumed:?}");
    assert!(resumed.gold_cover_bp.unwrap() >= RESUME_BP);
    let net = w.reserve_movements(w.finance.currency.as_ref().unwrap())?[id];
    assert!(net.gold + net.silver > drawn.gold + drawn.silver);
    balanced(&w)?;
    w.check_492_reload(&b)
}
#[test]
fn p494_deficit_settles_only_net_goods_principal() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let units = w.currency_units();
    let market = |id: &str| w.macro_economy.markets()[&units[id]].id.clone();
    const AT: &str = "organization:gov_austria_hungary";
    let (us, jp, at) = (market(US), market(JP), market(AT));
    let base = w.ledger.base_money();
    for (from, to, cost, order) in [
        (&us, &jp, 50, "import"), (&jp, &us, 30, "export"),
        (&us, &at, 50, "import_at"), (&at, &us, 30, "export_at"),
    ] {
        w.ledger.buy_from_market(&w.player, from, order, cost, 0)?;
        w.ledger.ensure_market_seller(to)?;
        let reference = format!("formal_shipment:{order}");
        w.ledger.transfer(
            &format!("goods:{reference}"),
            &Ledger::market_account_id(from),
            &Ledger::market_account_id(to),
            cost,
            0,
            "goods",
            &reference,
        )?;
    }
    let before = w.banknote_quote(US).unwrap();
    let japan = w.banknote_quote(JP).unwrap();
    for _ in 0..7 {
        w.clock.advance_minutes(1440)?;
        w.clear_reserves()?;
        balanced(&w)?;
    }
    // Gold-standard sight balances net bilaterally. This small invoice
    // cannot pay for its own voyage. No gold has reached Japan.
    let book = w.finance.currency.as_ref().unwrap();
    let shipping = serde_json::to_value(&book.specie_shipping)?;
    assert_eq!(shipping["balances"][JP][US], -20);
    assert_eq!(w.specie_reservations().count(), 0);
    assert_eq!(w.banknote_quote(JP).unwrap(), japan);
    // The mixed-standard pair clears metal at the weekly close.
    let flows = w.reserve_movements(book)?;
    assert_eq!(flows[US].gold + flows[US].silver, -20);
    assert_eq!(flows[AT].gold + flows[AT].silver, 20);
    assert_eq!(flows[JP], Specie::default());
    assert_eq!(before.reserves.gold - w.banknote_quote(US).unwrap().reserves.gold, -flows[US].gold);
    // At the historical circulation scale twenty centimes do not move a
    // rounded basis point. Clear a funded wholesale invoice as well.
    let wholesale = before.outstanding * 2 / BP + 1;
    w.ledger.transfer("goods:formal_shipment:wholesale", &Ledger::market_account_id(&us),
        &Ledger::market_account_id(&at), wholesale, 7 * 1440, "goods", "formal_shipment:wholesale")?;
    for _ in 0..7 {
        w.clock.advance_minutes(1440)?;
        w.clear_reserves()?;
        balanced(&w)?;
    }
    let after = w.banknote_quote(US).unwrap();
    let flows = w.reserve_movements(w.finance.currency.as_ref().unwrap())?;
    assert_eq!(flows[US].gold + flows[US].silver, -20 - wholesale);
    assert_eq!(flows[AT].gold + flows[AT].silver, 20 + wholesale);
    assert!(before.gold_cover_bp > after.gold_cover_bp);
    assert_eq!(before.outstanding, after.outstanding);
    w.clear_reserves()?;
    assert_eq!(w.banknote_quote(US).unwrap(), after);
    assert_eq!(w.ledger.base_money(), base);
    balanced(&w)?;
    // Round-trip the clearing journal independently of this isolated clock.
    let saved = serde_json::to_vec(w.finance.currency.as_ref().unwrap())?;
    w.finance.currency = Some(serde_json::from_slice(&saved)?);
    assert_eq!(serde_json::to_value(&w.finance.currency.as_ref().unwrap().specie_shipping)?, shipping);
    assert_eq!(w.banknote_quote(US).unwrap(), after);
    assert_eq!(
        w.reserve_movements(w.finance.currency.as_ref().unwrap())?,
        flows
    );
    balanced(&w)
}

#[test]
fn p495_grade_moves_the_bid_and_tight_money_reverses_the_spread() -> io::Result<()> {
    let mut world = WorldBootstrap::load()?.create("british_isles_1900")?;
    let book = world.finance.currency.as_mut().unwrap();
    let bank = book.issuers.get_mut(US).unwrap();
    let high = bank.quote(None, 10_000, SovereignRating::AaPlus);
    let low = bank.quote(None, 10_000, SovereignRating::C);
    assert!(high.price_bp > low.price_bp);
    assert_ne!(high.rating, low.rating);
    let normal = bank.discount_bp();
    bank.reserves.gold = bank.liability;
    assert!(bank.discount_bp() < normal);
    bank.reserves.gold = bank.liability / 2;
    assert!(bank.discount_bp() > normal);
    Ok(())
}
