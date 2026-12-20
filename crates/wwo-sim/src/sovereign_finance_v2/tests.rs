use super::*;
fn note(p: &str) -> Money {
    Money::Notes(p.into())
}
fn ac(id: &str, polity: &str, role: Role, balances: Vec<(Money, u64)>) -> OpeningAccount {
    OpeningAccount {
        id: id.into(),
        polity: polity.into(),
        role,
        balances,
    }
}
fn fixture() -> FinanceBook {
    use Money::*;
    use Role::*;
    FinanceBook::open(
        0,
        vec![
            ac("north:treasury", "north", Treasury, vec![]),
            ac("east:treasury", "east", Treasury, vec![]),
            ac("west:treasury", "west", Treasury, vec![]),
            ac("A", "north", Bank, vec![(Gold, 7000), (Silver, 2000)]),
            ac("B", "east", Syndicate, vec![(Gold, 8000), (Silver, 3000)]),
            ac("C", "west", Capitalist, vec![(Gold, 500)]),
            ac(
                "north:port",
                "north",
                Merchant,
                vec![(Gold, 5000), (Silver, 4000), (note("north"), 3000)],
            ),
            ac(
                "east:port",
                "east",
                Merchant,
                vec![(Gold, 5000), (Silver, 4000), (note("east"), 3000)],
            ),
        ],
        ["north", "east", "west"]
            .map(|p| (p.into(), Grade::Aaa))
            .into_iter()
            .collect(),
    )
    .unwrap()
}
fn tariff(id: &str, side: CustomsSide, money: Money, value: u64) -> CustomsEntry {
    CustomsEntry {
        shipment: id.into(),
        origin: "east".into(),
        destination: "north".into(),
        side,
        payer: if side == CustomsSide::Import {
            "north:port"
        } else {
            "east:port"
        }
        .into(),
        good: "steel".into(),
        invoice_value: value,
        duty_bp: 500,
        money,
    }
}
fn bid(account: &str, max: u64) -> Bid {
    Bid {
        account: account.into(),
        max_units: max,
        reserve_floor: 0,
        min_grade: Grade::C,
        min_yield_bp: 0,
    }
}
fn issue(id: &str, m: Money) -> Issue {
    Issue {
        id: id.into(),
        polity: "north".into(),
        money: m,
        face: 1000,
        outlay: id.into(),
        base_yield_bp: 200,
        coupon_bp: 400,
        frequency: Frequency::Quarterly,
        periods: 1,
    }
}
fn register(b: &mut FinanceBook, id: &str, polity: &str, money: Money, limit: u64) -> FiscalOutlay {
    let terms = FiscalOutlay {
        id: id.into(),
        polity: polity.into(),
        payee: format!("{polity}:port"),
        money,
        limit,
    };
    b.register_outlay(terms.clone()).unwrap();
    terms
}
fn payment(outlay: &str, voucher: &str, units: u64) -> FiscalPayment {
    FiscalPayment {
        voucher: voucher.into(),
        outlay: outlay.into(),
        units,
    }
}
fn spend(b: &mut FinanceBook, outlay: &str, voucher: &str, units: u64) {
    let p = payment(outlay, voucher, units);
    assert_eq!(b.pay_outlay(p.clone()), Ok(units));
    assert_eq!(b.pay_outlay(p), Ok(0));
}
fn bytes(b: &FinanceBook) -> Vec<u8> {
    serde_json::to_vec(b).unwrap()
}
fn step(b: &mut FinanceBook, last: u32) {
    for day in b.day() + 1..=last {
        b.advance_to(day).unwrap();
    }
}
#[test]
fn customs_routes_import_and_export_by_jurisdiction_and_instrument() {
    let mut b = fixture();
    for (side, m, payer, treasury) in [
        (
            CustomsSide::Import,
            Money::Gold,
            "north:port",
            "north:treasury",
        ),
        (
            CustomsSide::Export,
            note("east"),
            "east:port",
            "east:treasury",
        ),
    ] {
        let before = b.balance(payer, &m).unwrap();
        assert_eq!(
            b.collect_customs(tariff("lot", side, m.clone(), 100)),
            Ok(5)
        );
        assert_eq!(b.balance(treasury, &m), Ok(5));
        assert_eq!(b.balance(payer, &m), Ok(before - 5));
    }
}
#[test]
fn domestic_other_currency_unknown_good_and_empty_trade_rejected() {
    let b = fixture();
    let t = tariff("T", CustomsSide::Import, Money::Gold, 100);
    for i in 0..5 {
        let mut c = b.clone();
        let mut e = t.clone();
        match i {
            0 => e.origin = e.destination.clone(),
            1 => e.money = note("east"),
            2 => e.good = "new_good".into(),
            3 => e.payer = "east:port".into(),
            _ => e.invoice_value = 0,
        };
        assert!(c.collect_customs(e).is_err());
        assert_eq!(b, c);
    }
}
#[test]
fn cash_shortfall_never_collects_or_mints_and_conflicting_replays_fail() {
    let mut b = fixture();
    let t = tariff("K", CustomsSide::Import, Money::Gold, 999999);
    let old = b.clone();
    assert_eq!(b.collect_customs(t), Err(Error::InsufficientCash));
    assert_eq!(b, old);
    let t = tariff("K", CustomsSide::Import, Money::Silver, 110);
    assert_eq!(b.collect_customs(t.clone()), Ok(5));
    assert_eq!(b.collect_customs(t.clone()), Ok(0));
    let mut mismatch = t;
    mismatch.invoice_value += 1;
    assert_eq!(b.collect_customs(mismatch), Err(Error::ReplayConflict));
}
#[test]
fn reserve_funded_subscription_is_atomic_and_leaves_own_reserves() {
    let mut b = fixture();
    register(&mut b, "N", "north", Money::Gold, 1000);
    let old = b.clone();
    let mut a = bid("A", 700);
    a.reserve_floor = 6500;
    let t = issue("N", Money::Gold);
    assert_eq!(
        b.issue(t.clone(), vec![a.clone(), bid("C", 499)]),
        Err(Error::NotSubscribed)
    );
    assert_eq!(b, old);
    b.issue(t, vec![bid("B", 500), a]).unwrap();
    assert_eq!(b.balance("A", &Money::Gold), Ok(6500));
    assert_eq!(b.balance("B", &Money::Gold), Ok(7500));
    assert_eq!(b.balance("north:treasury", &Money::Gold), Ok(1000));
    assert_eq!(b.totals(), old.totals());
    assert_eq!(b.bond("N").unwrap().holders.values().sum::<u64>(), 1000);
}
#[test]
fn order_independent_underwriting_rejects_duplicate_or_non_lender() {
    let mut a = fixture();
    register(&mut a, "N", "north", Money::Gold, 1000);
    let mut b = a.clone();
    let i = issue("N", Money::Gold);
    let bids = vec![bid("A", 600), bid("B", 600), bid("C", 500)];
    assert_eq!(
        a.issue(i.clone(), vec![bid("A", 1000), bid("A", 1000)]),
        Err(Error::Duplicate)
    );
    assert_eq!(
        a.issue(i.clone(), vec![bid("north:port", 1000)]),
        Err(Error::Terms)
    );
    assert_eq!(a, b);
    b.issue(i.clone(), bids.clone().into_iter().rev().collect())
        .unwrap();
    a.issue(i.clone(), bids.clone()).unwrap();
    assert_eq!(bytes(&a), bytes(&b));
    assert_eq!(a.issue(i, bids), Err(Error::Duplicate));
}
#[test]
fn only_deficits_fund_and_only_in_exact_instrument() {
    let mut b = fixture();
    let i = issue("N", Money::Gold);
    register(&mut b, "N", "north", Money::Gold, 999);
    assert_eq!(b.issue(i, vec![bid("A", 1000)]), Err(Error::OutsideDeficit));
    let i = issue("note", note("north"));
    register(&mut b, "note", "north", note("north"), 1000);
    assert_eq!(b.issue(i, vec![bid("A", 1000)]), Err(Error::NotSubscribed));
}
#[test]
fn real_calendar_quarter_and_annual_no_preemptive_payment() {
    let mut b = fixture();
    let mut i = issue("N", Money::Gold);
    i.periods = 4;
    register(&mut b, "N", "north", Money::Gold, 1000);
    b.issue(i, vec![bid("A", 1000)]).unwrap();
    spend(&mut b, "N", "installment", 1000);
    b.collect_customs(tariff("income", CustomsSide::Import, Money::Gold, 200))
        .unwrap();
    assert_eq!(b.bond("N").unwrap().due_days, vec![90, 181, 273, 365]);
    step(&mut b, 89);
    assert_eq!(b.postings().len(), 3);
    assert!(!b.postings().iter().any(|p| matches!(
        p.purpose,
        Purpose::Interest { .. } | Purpose::Redemption { .. }
    )));
    step(&mut b, 90);
    assert_eq!(b.bond("N").unwrap().settled, 1);
    assert_eq!(b.balance("A", &Money::Gold), Ok(6010));
    let mut annual = issue("A", Money::Silver);
    annual.frequency = Frequency::Annual;
    register(&mut b, "A", "north", Money::Silver, 1000);
    b.issue(annual, vec![bid("B", 1000)]).unwrap();
    assert_eq!(b.bond("A").unwrap().due_days, vec![455]);
}
#[test]
fn fractional_coupon_carry_is_not_lost() {
    let mut b = fixture();
    let mut t = issue("f", Money::Gold);
    t.face = 107;
    t.periods = 4;
    t.coupon_bp = 200;
    register(&mut b, "f", "north", Money::Gold, 107);
    b.issue(t, vec![bid("A", 107)]).unwrap();
    spend(&mut b, "f", "small-installment", 107);
    b.collect_customs(tariff(
        "fresh-income",
        CustomsSide::Import,
        Money::Gold,
        2080,
    ))
    .unwrap();
    b.collect_customs(tariff("income", CustomsSide::Import, Money::Gold, 100))
        .unwrap();
    step(&mut b, 365);
    let paid: u64 = b
        .postings()
        .iter()
        .filter(|p| matches!(p.purpose, Purpose::Interest { .. }))
        .map(|p| p.units)
        .sum();
    assert_eq!(paid, 2);
    assert_eq!(b.bond("f").unwrap().status, Status::Repaid);
}
#[test]
fn creditor_overflow_rolls_back_whole_transaction() {
    let mut b = fixture();
    b.accounts
        .get_mut("north:treasury")
        .unwrap()
        .balances
        .insert("gold".into(), u64::MAX);
    let before = b.clone();
    assert_eq!(
        b.collect_customs(tariff("lot", CustomsSide::Import, Money::Gold, 100)),
        Err(Error::Overflow)
    );
    assert_eq!(b, before);
}
#[test]
fn unpaid_coupon_preserves_claim_and_recovery_does_not_pay_twice() {
    let mut b = fixture();
    let i = issue("N", Money::Gold);
    register(&mut b, "N", "north", Money::Gold, 1000);
    b.issue(i, vec![bid("A", 1000)]).unwrap();
    step(&mut b, 90);
    assert_eq!(b.bond("N").unwrap().status, Status::InArrears);
    assert_eq!(b.bond("N").unwrap().settled, 0);
    assert_eq!(b.standing("north").unwrap().grade, Grade::AaPlus);
    step(&mut b, 92);
    assert_eq!(b.standing("north").unwrap().defaults, 1);
    b.collect_customs(tariff("late", CustomsSide::Import, Money::Gold, 20_200))
        .unwrap();
    step(&mut b, 93);
    assert_eq!(b.bond("N").unwrap().status, Status::Repaid);
    assert_eq!(b.balance("A", &Money::Gold), Ok(7010));
    let old = b.clone();
    b.advance_to(93).unwrap();
    assert_eq!(old, b);
}
#[test]
fn default_raises_foreign_hurdle_and_changes_real_subscription() {
    let mut b = fixture();
    let mut i = issue("N", Money::Gold);
    i.coupon_bp = 400;
    register(&mut b, "N", "north", Money::Gold, 1000);
    b.issue(i, vec![bid("A", 1000)]).unwrap();
    let initial = b.standing("north").unwrap().required_yield_bp(200, true);
    step(&mut b, 90);
    let credit = b.standing("north").unwrap();
    assert_eq!(credit.required_yield_bp(200, true), 375);
    assert!(credit.required_yield_bp(200, true) > initial);
    let mut n = issue("N2", Money::Gold);
    register(&mut b, "N2", "north", Money::Gold, 3000);
    n.coupon_bp = 350;
    assert_eq!(
        b.issue(n.clone(), vec![bid("B", 1000)]),
        Err(Error::NotSubscribed)
    );
    let mut domestic = bid("A", 1000);
    domestic.min_grade = Grade::Aaa;
    assert_eq!(
        b.issue(n.clone(), vec![domestic]),
        Err(Error::NotSubscribed)
    );
    b.issue(n, vec![bid("A", 1000)]).unwrap();
}
#[test]
fn skipped_day_or_bad_voucher_does_not_post() {
    let mut b = fixture();
    register(&mut b, "invoice", "east", Money::Gold, 5);
    let before = b.clone();
    assert_eq!(b.advance_to(2), Err(Error::Clock));
    let e = payment("invoice", "r", 5);
    assert_eq!(b.pay_outlay(e), Err(Error::InsufficientCash));
    assert_eq!(before, b);
}
#[test]
fn ninety_days_funded_maturity_default_daily_conservation_and_forty_five_day_replay() {
    let opening = fixture();
    fn run(b: &mut FinanceBook, opening: &FinanceBook, first: u32, last: u32) {
        let initial = opening.totals();
        for day in first..=last {
            if day == 1 {
                register(b, "performing", "north", Money::Gold, 1000);
                register(b, "distressed", "east", Money::Silver, 1000);
                b.issue(
                    issue("performing", Money::Gold),
                    vec![bid("A", 600), bid("B", 400)],
                )
                .unwrap();
                let mut x = issue("distressed", Money::Silver);
                x.polity = "east".into();
                b.issue(x, vec![bid("B", 1000)]).unwrap();
                spend(b, "distressed", "silver-installment", 1000);
                spend(b, "performing", "first-gold-installment", 400);
            }
            if day == 46 {
                let mut retry = issue("different-bond", Money::Gold);
                retry.outlay = "performing".into();
                retry.face = 1;
                let before = bytes(b);
                assert_eq!(
                    b.issue(retry.clone(), vec![bid("A", 1)]),
                    Err(Error::OutsideDeficit)
                );
                assert_eq!(
                    b.pay_outlay(payment("performing", "first-gold-installment", 400)),
                    Ok(0)
                );
                assert_eq!(before, bytes(b));
                assert_eq!(b.outlay("performing").unwrap().reserved, 600);
                spend(b, "performing", "last-gold-installment", 600);
                assert_eq!(
                    b.issue(retry, vec![bid("A", 1)]),
                    Err(Error::OutsideDeficit)
                );
                b.collect_customs(tariff(
                    "later-income",
                    CustomsSide::Import,
                    Money::Gold,
                    12_000,
                ))
                .unwrap();
            }
            for (side, m, v) in [
                (CustomsSide::Import, Money::Gold, 100),
                (CustomsSide::Export, Money::Gold, 20),
                (CustomsSide::Import, note("north"), 40),
                (CustomsSide::Export, note("east"), 20),
            ] {
                let t = tariff(&format!("{day}:{}", m.key().unwrap()), side, m, v);
                assert!(b.collect_customs(t.clone()).unwrap() > 0);
                assert_eq!(b.collect_customs(t), Ok(0));
            }
            b.advance_to(day).unwrap();
            assert_eq!(b.totals(), initial, "day {day}");
            // Independently replay every journal leg, from each opening wallet in its own denomination.
            let mut wallets: BTreeMap<_, _> = opening
                .accounts
                .iter()
                .map(|(id, a)| (id.clone(), a.balances.clone()))
                .collect();
            for p in b.postings() {
                let k = p.money.key().unwrap();
                let src = wallets.get_mut(&p.debit_from).unwrap().get_mut(&k).unwrap();
                *src = src.checked_sub(p.units).unwrap();
                let dst = wallets.get_mut(&p.credit_to).unwrap().entry(k).or_default();
                *dst = dst.checked_add(p.units).unwrap();
            }
            for (id, expected) in &wallets {
                assert_eq!(b.accounts[id].balances, *expected, "{day}: {id}");
            }
        }
    }
    let mut direct = opening.clone();
    run(&mut direct, &opening, 1, 90);
    let mut split = opening.clone();
    run(&mut split, &opening, 1, 45);
    let image = bytes(&split);
    let mut resumed: FinanceBook = serde_json::from_slice(&image).unwrap();
    assert_eq!(image, bytes(&resumed));
    resumed.advance_to(45).unwrap();
    assert_eq!(
        resumed.collect_customs(tariff("45:gold", CustomsSide::Import, Money::Gold, 100)),
        Ok(0)
    );
    assert_eq!(image, bytes(&resumed));
    run(&mut resumed, &opening, 46, 90);
    assert_eq!(bytes(&resumed), bytes(&direct));
    assert_eq!(direct.bond("performing").unwrap().status, Status::Repaid);
    assert_eq!(direct.bond("distressed").unwrap().status, Status::InArrears);
    assert_eq!(direct.balance("east:treasury", &Money::Silver), Ok(0));
    assert_eq!(direct.balance("east:treasury", &Money::Gold), Ok(90));
    assert_eq!(direct.balance("north:treasury", &Money::Gold), Ok(40));
}

#[test]
fn closed_invoice_cannot_be_financed_under_new_bond_ids_after_spend_and_reload() {
    let mut b = fixture();
    let terms = register(&mut b, "old", "north", Money::Gold, 1000);
    b.issue(issue("old", Money::Gold), vec![bid("A", 1000)])
        .unwrap();
    spend(&mut b, "old", "paid", 1000);
    assert_eq!(b.balance("north:treasury", &Money::Gold), Ok(0));
    step(&mut b, 45);
    let mut b: FinanceBook = serde_json::from_slice(&bytes(&b)).unwrap();
    let before = b.clone();
    let mut duplicate = issue("brand-new-bond-id", Money::Gold);
    duplicate.outlay = "old".into();
    assert_eq!(
        b.issue(duplicate, vec![bid("A", 1000)]),
        Err(Error::OutsideDeficit)
    );
    b.register_outlay(terms.clone()).unwrap();
    let mut wrong = terms.clone();
    wrong.limit += 1;
    assert_eq!(b.register_outlay(wrong), Err(Error::ReplayConflict));
    let mut wrong = terms;
    wrong.payee = "east:port".into();
    assert_eq!(b.register_outlay(wrong), Err(Error::ReplayConflict));
    assert_eq!(b, before);
    register(&mut b, "genuine-new", "north", Money::Gold, 1000);
    b.issue(issue("genuine-new", Money::Gold), vec![bid("A", 1000)])
        .unwrap();
    assert_eq!(b.outlay("genuine-new").unwrap().reserved, 1000);
}
#[test]
fn partial_draws_and_receipts_never_reuse_another_outlays_reserve() {
    let mut b = fixture();
    let totals = b.totals();
    register(&mut b, "a", "north", Money::Gold, 1000);
    register(&mut b, "b", "north", Money::Gold, 1000);
    let mut a = issue("a", Money::Gold);
    a.face = 400;
    b.issue(a.clone(), vec![bid("A", 400)]).unwrap();
    let mut other = issue("b", Money::Gold);
    other.face = 700;
    b.issue(other, vec![bid("A", 700)]).unwrap();
    assert_eq!(b.balance("north:treasury", &Money::Gold), Ok(1100));
    assert_eq!(b.available_cash("north:treasury", &Money::Gold), Ok(0));
    spend(&mut b, "a", "part-1", 150);
    assert_eq!(
        (b.outlay("a").unwrap().paid, b.outlay("a").unwrap().reserved),
        (150, 250)
    );
    let before = b.clone();
    assert_eq!(
        b.pay_outlay(payment("a", "would-raid-b", 251)),
        Err(Error::InsufficientCash)
    );
    assert_eq!(
        b.pay_outlay(payment("b", "part-1", 150)),
        Err(Error::ReplayConflict)
    );
    assert_eq!(b, before);
    a.id = "a-second".into();
    a.face = 601;
    assert_eq!(
        b.issue(a.clone(), vec![bid("A", 601)]),
        Err(Error::OutsideDeficit)
    );
    a.face = 600;
    b.issue(a, vec![bid("A", 600)]).unwrap();
    spend(&mut b, "a", "part-2", 850);
    assert_eq!(b.outlay("a").unwrap().paid, 1000);
    assert_eq!(b.outlay("a").unwrap().reserved, 0);
    assert_eq!(b.balance("north:treasury", &Money::Gold), Ok(700));
    assert_eq!(b.outlay("b").unwrap().reserved, 700);
    assert_eq!(b.totals(), totals);
}
#[test]
fn credits_post_to_the_bound_polity_and_instrument_and_general_debits_cannot_take_reserves() {
    let mut b = fixture();
    register(&mut b, "N", "north", Money::Gold, 1200);
    let mut bad = issue("N", Money::Silver);
    assert_eq!(
        b.issue(bad.clone(), vec![bid("B", 1000)]),
        Err(Error::Identity)
    );
    bad.money = Money::Gold;
    bad.polity = "east".into();
    assert_eq!(b.issue(bad, vec![bid("B", 1000)]), Err(Error::Identity));
    let mut t = issue("N", Money::Gold);
    t.face = 1200;
    b.issue(t, vec![bid("A", 1200)]).unwrap();
    let mut customs = tariff("self-pay", CustomsSide::Export, Money::Gold, 200);
    customs.origin = "north".into();
    customs.destination = "east".into();
    customs.payer = "north:treasury".into();
    assert_eq!(b.collect_customs(customs), Err(Error::Identity));
    register(&mut b, "E", "east", Money::Silver, 1000);
    let mut e = issue("E", Money::Silver);
    e.polity = "east".into();
    b.issue(e, vec![bid("B", 1000)]).unwrap();
    // Outlay terms bind recipient and currency, leaving old outstanding cash untouched.
    register(&mut b, "ordinary", "north", Money::Gold, 10);
    assert_eq!(
        b.pay_outlay(payment("ordinary", "no-free-cash", 10)),
        Err(Error::InsufficientCash)
    );
    step(&mut b, 90);
    assert_eq!(b.bond("N").unwrap().status, Status::InArrears);
    assert_eq!(b.balance("north:treasury", &Money::Gold), Ok(1200));
    assert_eq!(b.outlay("N").unwrap().reserved, 1200);
    assert_eq!(b.outlay("E").unwrap().reserved, 1000);
}
