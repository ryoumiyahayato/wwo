use super::*;

const A: &str = "account:personal:a";
const B: &str = "account:personal:b";
const C: &str = "account:personal:c";

fn ledger() -> io::Result<Ledger> {
    let mut ledger = Ledger::initialize_people([
        ("person:a", MAX_AMOUNT),
        ("person:b", 0),
        ("person:c", 0),
    ])?;
    ledger.open_firm("firm:test", "account:test", 0)?;
    Ok(ledger)
}

fn leg<'a>(id: &'a str, from: &'a str, to: &'a str, amount: i64) -> PaymentLeg<'a> {
    PaymentLeg { id, from, to, amount, kind: "loan_repayment", reference: "schedule" }
}

fn assert_gross_limit(legs: &[PaymentLeg<'_>]) -> io::Result<()> {
    let mut ledger = ledger()?;
    let before = ledger.snapshot();
    let err = ledger.batch_payment("batch", legs, 1, &BTreeMap::new()).unwrap_err();
    // An unfunded payer would also fail later. Require the gross-limit rejection.
    assert_eq!(err.to_string(), "payment batch total exceeds amount limit");
    assert_eq!(ledger.snapshot(), before);
    Ok(())
}

#[test]
fn debit_one_over_limit_across_two_payees() -> io::Result<()> {
    assert_gross_limit(&[leg("ab", A, B, MAX_AMOUNT), leg("ac", A, C, 1)])
}

#[test]
fn credit_one_over_limit_across_two_payers() -> io::Result<()> {
    assert_gross_limit(&[leg("ac", A, C, MAX_AMOUNT), leg("bc", B, C, 1)])
}

#[test]
fn two_holds_can_release_exactly_the_limit() -> io::Result<()> {
    let mut ledger = ledger()?;
    ledger.reserve("first", A, MAX_AMOUNT - 1)?;
    ledger.reserve("last", A, 1)?;
    let releases = BTreeMap::from([("first", MAX_AMOUNT - 1), ("last", 1)]);
    ledger.batch_payment("batch", &[leg("ab", A, B, MAX_AMOUNT)], 1, &releases)?;
    let payer = ledger.default_account("person:a").unwrap();
    assert_eq!((payer.cash, payer.reserved), (0, 0));
    assert_eq!(ledger.default_account("person:b").unwrap().cash, MAX_AMOUNT);
    Ok(())
}

#[test]
fn one_unit_still_reserved_blocks_full_debit_without_consuming_holds() -> io::Result<()> {
    let mut ledger = ledger()?;
    ledger.reserve("first", A, MAX_AMOUNT - 2)?;
    ledger.reserve("last", A, 2)?;
    let before = ledger.snapshot();
    let releases = BTreeMap::from([("first", MAX_AMOUNT - 2), ("last", 1)]);
    let err = ledger.batch_payment("batch", &[leg("ab", A, B, MAX_AMOUNT)], 1, &releases).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert_eq!(ledger.snapshot(), before);
    ledger.batch_payment("batch", &[leg("ab", A, B, MAX_AMOUNT - 1)], 1, &releases)?;
    let payer = ledger.default_account("person:a").unwrap();
    assert_eq!((payer.cash, payer.reserved), (1, 1));
    assert_eq!(ledger.default_account("person:b").unwrap().cash, MAX_AMOUNT - 1);
    Ok(())
}
