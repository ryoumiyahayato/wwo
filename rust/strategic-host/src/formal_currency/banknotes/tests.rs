use super::*;
use crate::formal_bootstrap::{
    organization_diplomacy::{DiplomaticAction, DiplomaticOrder},
    WorldBootstrap,
};
use crate::formal_save::{read_native_slot, write_native_slot};
use Metal::*;
const US: &str = "organization:gov_united_states_1900";
const JP: &str = "organization:gov_empire_of_japan";
const UK: &str = "organization:gov_british_isles_1900";

fn world() -> io::Result<InitialWorld> {
    WorldBootstrap::load()?.create("british_isles_1900")
}

#[test]
fn funded_issue_redemption_and_rejection_are_atomic() -> io::Result<()> {
    let mut w = world()?;
    let base = w.ledger.base_money();
    w.trade_player_specie(Gold, 500)?;
    w.trade_player_specie(Silver, 100)?;
    let q = w.banknote_quote(US).unwrap();
    let paid = w.convert_player_notes(US, Gold, 200)?;
    let next = w.banknote_quote(US).unwrap();
    assert_eq!(next.reserves.gold, q.reserves.gold + paid);
    assert_eq!(next.outstanding, q.outstanding + 200);
    assert_eq!(
        next.gold_cover_bp,
        Some(next.reserves.gold * BP / next.outstanding)
    );
    assert_eq!(w.player_currency().face(US), 200);
    assert!(next.price_bp < BP);
    let payout = w.convert_player_notes(US, Silver, -100)?;
    assert_eq!(payout, next.price_bp / 100);
    assert_eq!(w.player_currency().specie.silver, 100 + payout);
    assert_eq!(
        w.banknote_quote(US).unwrap().reserves.silver,
        q.reserves.silver - payout
    );
    let before = w.player_currency();
    for n in [0, -101, i64::MIN, MAX_AMOUNT] {
        assert!(w.convert_player_notes(US, Gold, n).is_err());
    }
    assert!(w.trade_player_specie(Gold, MAX_AMOUNT).is_err());
    assert_eq!(before, w.player_currency());
    w.trade_player_specie(Silver, -100)?;
    assert_eq!(w.ledger.base_money(), base);
    w.validate_banknotes()?;
    w.finance
        .currency
        .as_mut()
        .unwrap()
        .issuers
        .get_mut(US)
        .unwrap()
        .liability += 1;
    assert!(w.validate_banknotes().is_err());
    let b = WorldBootstrap::load()?;
    assert!(b
        .restore_native(serde_json::from_value(w.snapshot())?)
        .is_err());
    Ok(())
}

#[test]
fn war_floats_claims_and_player_rebalances_without_cancelling_deposits() -> io::Result<()> {
    let mut w = world()?;
    w.trade_player_specie(Gold, 800)?;
    w.rebalance_player_notes(US, Gold, 400)?;
    w.rebalance_player_notes(JP, Gold, 200)?;
    let wallet = w.player_currency();
    let held = wallet.face(US);
    assert!(held > 0 && wallet.face(JP) > 0);
    let before = w.banknote_quote(US).unwrap();
    assert!(w.set_player_convertibility(US, false).is_err());
    let bank = "organization:civic_us_morgan".to_owned();
    let person = w.player.clone();
    super::super::credit_tests::subscribe_opening_bank(
        &mut w, "currency:capital", &bank, &person, 200,
    );
    let prior = w.private_credit().banks[&bank].deposit_total();
    w.deposit_in_bank("currency:deposit", &bank, &person, 300)?;
    assert_eq!(
        w.private_credit()
            .banks()
            .find(|b| b.organization == bank)
            .unwrap()
            .deposit_total(),
        prior + 300
    );
    let deposits = serde_json::to_value(w.private_credit())?;
    w.apply_diplomatic_order(DiplomaticOrder {
        id: w.next_diplomatic_order_id(),
        issuer: JP.into(),
        counterparty: US.into(),
        decision: DiplomaticAction::DeclareWar,
    })?;
    assert_eq!(w.banknote_quote(US).unwrap().suspension, None);
    close_port(&mut w, US, "port_new_york")?;
    let stop = w.banknote_quote(US).unwrap();
    assert_eq!(stop.suspension, Some(Suspension::War));
    assert!(stop.price_bp < before.price_bp);
    assert!(w.convert_player_notes(US, Gold, -held).is_err());
    assert_eq!(wallet, w.player_currency());
    w.settle_banknotes()?;
    let floating = w.banknote_quote(US).unwrap();
    assert!(floating.price_bp < stop.price_bp);
    assert_eq!(w.rebalance_player_notes(US, Gold, 400)?, -held);
    let safe = w.player_currency();
    assert_eq!(
        safe.specie.gold - wallet.specie.gold,
        held * floating.price_bp / BP
    );
    assert_eq!(safe.face(JP), wallet.face(JP));
    assert_eq!(stop.outstanding, w.banknote_quote(US).unwrap().outstanding);
    assert_eq!(deposits, serde_json::to_value(w.private_credit())?);
    w.validate_banknotes()
}

#[test]
fn run_stops_at_threshold_and_keeps_circulation() -> io::Result<()> {
    let mut w = world()?;
    let (id, q, n) = w
        .banknote_issuers()
        .find_map(|id| {
            let q = w.banknote_quote(id)?;
            if q.suspension.is_some() || q.outstanding < 40 {
                return None;
            }
            let n = q.reserves.gold * BP / q.price_bp;
            (n > 0 && n < q.outstanding - 10 && n < 1800).then(|| (id.to_owned(), q, n))
        })
        .expect("small fractional issuer");
    w.trade_player_specie(Gold, 2000)?;
    w.trade_player_specie(Silver, 50)?;
    w.trade_player_notes(&id, Gold, n + 4)?;
    w.convert_player_notes(&id, Gold, -n)?;
    let stop = w.banknote_quote(&id).unwrap();
    assert_eq!(stop.suspension, Some(Suspension::Run));
    assert!(stop.gold_cover_bp.unwrap() < RUN_BP);
    assert_eq!(stop.outstanding, q.outstanding - n);
    assert!(w.convert_player_notes(&id, Gold, -4).is_err());
    assert_eq!(w.player_currency().face(&id), 4);
    w.trade_player_notes(&id, Silver, 4)?;
    assert_eq!(w.player_currency().face(&id), 8);
    w.validate_banknotes()
}

#[test]
fn legacy_migration_uses_only_remaining_backing_once() -> io::Result<()> {
    let mut w = WorldBootstrap::load()?.base_opening("british_isles_1900", None, true)?;
    let stock = |w: &InitialWorld| {
        w.macro_economy
            .markets()
            .values()
            .map(|m| m.convertible() + m.currency_specie)
            .sum::<i64>()
    };
    let before = stock(&w);
    assert!(w.finance.currency.is_none());
    w.restore_banknotes()?;
    let assigned: i64 = w
        .macro_economy
        .markets()
        .values()
        .map(|m| m.currency_specie)
        .sum();
    assert!(assigned > 0);
    assert_eq!(stock(&w), before);
    assert!(w.open_banknotes().is_err());
    w.restore_banknotes()?;
    assert_eq!(stock(&w), before);
    assert_eq!(
        assigned,
        w.macro_economy
            .markets()
            .values()
            .map(|m| m.currency_specie)
            .sum::<i64>()
    );
    Ok(())
}

#[test]
fn basket_rates_and_credit_stress_change_quotes() {
    let mut bank = Issuer::open(3000, 500, &mut Wallet::default(), US);
    assert!(bank.quote(None, 10_000, SovereignRating::Aaa).price_bp > BP);
    for _ in 0..7 {
        bank.observe(100, 800, false);
    }
    assert_eq!(bank.stress, None);
    bank.observe(85, 800, false);
    assert_eq!(bank.stress, Some(Suspension::Deflation));
    bank.observe(100, 1800, false);
    assert_eq!(bank.stress, Some(Suspension::RateShock));
    bank.observe(100, 800, true);
    assert_eq!(bank.stress, Some(Suspension::Default));
}

fn day(w: &mut InitialWorld, d: i64) -> io::Result<()> {
    use crate::formal_ledger::MonetaryVoucherKind::*;
    let backing = |w: &InitialWorld| {
        w.macro_economy
            .markets()
            .values()
            .map(|m| m.convertible() + m.import_budget())
            .sum::<i64>()
    };
    let opening = backing(w);
    let base = w.ledger.base_money();
    let previous = w
        .ledger
        .monetary_vouchers()
        .iter()
        .rev()
        .take_while(|v| v.minute == (d - 1) * 1440)
        .count();
    for _ in 0..96 {
        w.advance_migrated_domains(15, &BTreeMap::new())?;
    }
    assert_eq!(w.clock().snapshot().total_minutes, d * 1440);
    let initial_notes:i64 = w.finance.currency.as_ref().unwrap().issuers.values().map(|i|i.liability).sum();
    let mut delta = 0;
    if w.banknote_quote(US).unwrap().suspension.is_none() {
        delta = if d % 2 == 1 { 10 } else { -10 };
        w.convert_player_notes(US, Gold, delta)?;
    }
    let mut conversion = 0;
    let mut retired = 0;
    for v in w
        .ledger
        .monetary_vouchers()
        .iter()
        .skip_while(|v| v.minute < (d - 1) * 1440)
        .skip(previous)
    {
        match v.kind {
            CurrencyIssuance => {
                assert!(
                    v.id.starts_with("issuance:reserve_conversion:"),
                    "unanchored issue {}",
                    v.id
                );
                conversion += v.amount;
            }
            CurrencyRetirement => retired += v.amount,
            BankDepositCreation => {}
        }
    }
    assert_eq!(base + conversion - retired, w.ledger.base_money());
    assert!(
        backing(w) + conversion <= opening,
        "day {d} backing recharged"
    );
    let (actual, authorized) = w.ledger.cash_conservation();
    assert_eq!(
        (actual, authorized),
        (i128::from(w.ledger.base_money()), actual)
    );
    w.validate_banknotes()?;
    let b = w.finance.currency.as_ref().unwrap();
    let notes: i64 = b.issuers.values().map(|i| i.liability).sum();
    assert_eq!(notes, initial_notes + delta);
    let remaining = backing(w);
    eprintln!("currency day={d} base={actual} notes={notes} backing={remaining} converted={conversion} retired={retired} face_delta={delta}");
    Ok(())
}

#[test]
#[ignore = "installed 331-market world and native WWOB replay"]
fn banknotes_331_markets_90_days() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    assert_eq!(w.macro_economy.local.len(), 331);
    for id in w.banknote_issuers() {
        let q = w.banknote_quote(id).unwrap();
        eprintln!(
            "issuer {} {} {} {} {:?} {:?} {:?}",
            id,
            q.reserves.gold,
            q.reserves.silver,
            q.outstanding,
            q.gold_cover_bp,
            q.rating,
            q.suspension
        );
    }
    let book = w.finance.currency.as_ref().unwrap();
    eprintln!(
        "opening base={} notes={} gold={} silver={}",
        w.ledger.base_money(),
        book.issuers.values().map(|b| b.liability).sum::<i64>(),
        book.dealer.specie.gold + book.issuers.values().map(|b| b.reserves.gold).sum::<i64>(),
        book.dealer.specie.silver
            + book
                .issuers
                .values()
                .map(|b| b.reserves.silver)
                .sum::<i64>()
    );
    w.trade_player_specie(Gold, 600)?;
    w.trade_player_specie(Silver, 100)?;
    // Exercise the floating-claim replay with an actual home blockade.
    assert_eq!(w.banknote_quote(UK).unwrap().suspension, None);
    close_port(&mut w, UK, "port_london")?;
    w.settle_banknotes()?;
    assert_eq!(
        w.banknote_quote(UK).unwrap().suspension,
        Some(Suspension::War)
    );
    w.trade_player_notes(UK, Gold, 100)?;
    w.refresh_naval_access()?;
    w.rebalance_player_notes(JP, Gold, 100)?;
    let slot = std::env::temp_dir().join(format!("492-currency-{}.bin", std::process::id()));
    let replay = slot.with_extension("replay");
    let mut saved_wallet = None;
    for d in 1..=90 {
        day(&mut w, d)?;
        if d == 15 {
            saved_wallet = Some(w.player_currency());
            write_native_slot(&slot, &w)?;
        }
        if d == 30 {
            let mut r = read_native_slot(&slot, &b)?;
            assert_eq!(Some(r.player_currency()), saved_wallet.take());
            for d in 16..=30 {
                day(&mut r, d)?;
            }
            write_native_slot(&slot, &w)?;
            write_native_slot(&replay, &r)?;
            let bytes = std::fs::read(&slot)?;
            assert!(bytes.starts_with(b"WWOB\x02") && bytes == std::fs::read(&replay)?);
            eprintln!("WWOB v2 identical {} bytes", bytes.len());
            std::fs::remove_file(&slot)?;
            std::fs::remove_file(&replay)?;
        }
    }
    Ok(())
}

fn close_port(w: &mut InitialWorld, id: &str, port: &str) -> io::Result<()> {
    let edges = crate::formal_bootstrap::navy::catalogue()?.routes.values()
        .filter(|r| r.from_port_id == port || r.to_port_id == port)
        .map(|r| r.id.clone()).collect();
    w.transport.set_naval_access(BTreeMap::new(), [(id.to_owned(), edges)].into())
}

#[test]
fn p492_boer_war_keeps_london_convertible_until_home_blockade() -> io::Result<()> {
    let mut w = world()?;
    assert!(w.active_opponent(UK).is_some());
    assert_eq!(w.banknote_quote(UK).unwrap().suspension, None);
    w.trade_player_specie(Gold, 100)?;
    w.trade_player_notes(UK, Gold, 20)?;
    assert!(w.convert_player_notes(UK, Gold, -10)? > 0);
    close_port(&mut w, UK, "port_bombay")?;
    assert_eq!(w.banknote_quote(UK).unwrap().suspension, None);
    close_port(&mut w, UK, "port_london")?;
    w.settle_banknotes()?;
    assert_eq!(w.banknote_quote(UK).unwrap().suspension, Some(Suspension::War));
    assert!(w.convert_player_notes(UK, Gold, -10).is_err());
    w.refresh_naval_access()?;
    w.settle_banknotes()?;
    assert_eq!(w.banknote_quote(UK).unwrap().suspension, None);
    assert!(w.convert_player_notes(UK, Gold, -10)? > 0);
    w.validate_banknotes()
}

#[test]
fn p492_war_requires_pressure_and_low_combined_reserves() -> io::Result<()> {
    let mut w = world()?;
    let mut bank = w.finance.currency.as_ref().unwrap().issuers[UK].clone();
    bank.liability = 10_000;
    bank.reserves = Specie {gold: 2_000, silver: 499};
    assert!(!w.war_emergency(UK, &bank));
    w.finance.debts.insert("test:arrears".into(), super::super::Debt {
        government: UK.into(), creditor_account: String::new(), start_day: -1,
        interval: 1, periods: 2, interest_per_period: 1, principal_per_period: 0,
        maturity_principal: 0, paid: Default::default(), defaulted: false, workout: None,
    });
    assert_eq!(w.currency_emergency(UK, &bank), Some(Suspension::War));
    bank.reserves.silver = 500;
    assert!(!w.war_emergency(UK, &bank));
    assert_eq!(w.currency_emergency(UK, &bank), Some(Suspension::Run));
    bank.settle_suspension(Some(Suspension::War));
    bank.reserves.gold = 3_999;
    assert!(!bank.can_resume());
    bank.settle_suspension(None);
    assert_eq!(bank.suspension, Some(Suspension::War));
    bank.reserves.gold = 4_000;
    assert!(bank.can_resume());
    bank.settle_suspension(None);
    assert_eq!((bank.suspension, bank.suspended_days), (None, 0));
    Ok(())
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn reserve_totals(&self) -> (i64,i64,i64,i64,i64,i64) {
        self.finance.currency.as_ref().unwrap().reserve_totals(&self.ledger)
    }

    pub(in crate::formal_bootstrap) fn currency_balances(&self) -> serde_json::Value {
        let book = self.finance.currency.as_ref().unwrap();
        serde_json::json!({
            "clearing": book.clearing, "dealers": book.dealer, "cash": book.cash, "holders": book.holders,
            "issuers": book.issuers.iter().map(|(id, b)|
                (id, (b.reserves, b.liability, b.issued, b.retired, b.subscribed, b.paid_out))
            ).collect::<BTreeMap<_, _>>()
        })
    }

    pub(in crate::formal_bootstrap) fn check_492_reload(&self, b: &WorldBootstrap) -> io::Result<()> {
        let slot = std::env::temp_dir().join(format!("wwo-492-state-{}-{:?}.bin", std::process::id(), std::thread::current().id()));
        write_native_slot(&slot, self)?;
        let loaded = read_native_slot(&slot, b)?;
        std::fs::remove_file(slot)?;
        loaded.validate_banknotes()?;
        assert_eq!(self.clock().snapshot(), loaded.clock().snapshot());
        assert_eq!(self.currency_balances(), loaded.currency_balances());
        assert_eq!(self.private_credit().retrofits, loaded.private_credit().retrofits);
        assert_eq!(self.ledger.cash_conservation(), loaded.ledger.cash_conservation());
        assert_eq!(self.macro_economy.shipments(), loaded.macro_economy.shipments());
        assert_eq!(serde_json::to_value(&self.freight)?, serde_json::to_value(&loaded.freight)?);
        assert!(self.enterprises.lines.keys().eq(loaded.enterprises.lines.keys()));
        for (firm, line) in &self.enterprises.lines {
            assert_eq!(line.state, loaded.enterprises.lines[firm].state, "{firm}");
        }
        Ok(())
    }
}
