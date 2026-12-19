use super::*;

fn opening() -> Opening {
    Opening {
        accounts: BTreeMap::from([
            ("office".into(), Account { cash: 20, ..Account::default() }),
            ("store".into(), Account {
                cash: 3, stock: BTreeMap::from([("wheat".into(), 10)]),
            }),
        ]),
        budget_holders: BTreeSet::from(["office".into()]),
        requisition_authorities: BTreeSet::from(["office".into()]),
    }
}
fn terms() -> Terms {
    Terms { buyer: "office".into(), seller: "store".into(), good: "wheat".into(),
        requested: 9, unit_price: 3 }
}
fn setup() -> Bridge { Bridge::new(opening()).unwrap() }
fn purchase(b: &mut Bridge, k: &str, budget: u64) -> Result<Receipt, Error> {
    b.apply(k, Command::Purchase { terms: terms(), budget })
}
fn war(b: &mut Bridge) {
    b.apply("state", Command::Wartime { active: true,
        caps: BTreeMap::from([("wheat".into(), 3)]) }).unwrap();
}
fn claim(b: &mut Bridge) -> Receipt {
    b.apply("claim", Command::Requisition { terms: terms() }).unwrap()
}
fn goods(b: &Bridge) -> u64 {
    b.accounts.values().map(|a| a.stock.get("wheat").copied().unwrap_or(0)).sum()
}
fn cash(b: &Bridge) -> u64 { b.accounts.values().map(|a| a.cash).sum() }

#[test]
fn catalog_is_exact_and_canonical() {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../data/alpha/commodity_market_1900.json"
    )).unwrap();
    let expected: BTreeSet<_> = data["commodities"].as_array().unwrap().iter()
        .map(|row| row["commodity_id"].as_str().unwrap()).collect();
    assert_eq!(expected.len(), 67);
    assert_eq!(expected, goods::IDS.into_iter().collect());
}
#[test]
fn budget_caps_whole_units() {
    let mut b = setup();
    assert_eq!(purchase(&mut b, "buy", 8).unwrap(), Receipt::Transfer {
        units: 2, paid: 6, debt: 0, public_trust_loss: 0, credit_loss: 0,
    });
    assert_eq!(b.account("office").unwrap().cash, 14);
    assert_eq!(b.account("store").unwrap().stock["wheat"], 8);
    assert_eq!((cash(&b), goods(&b)), (23, 10));
}
#[test]
fn funded_limit_never_overdraws_even_with_high_order_budget() {
    let mut b = setup();
    purchase(&mut b, "first", 100).unwrap();
    assert_eq!(b.account("office").unwrap().cash, 2);
    purchase(&mut b, "next", 100).unwrap();
    assert_eq!(b.account("office").unwrap().cash, 2);
    assert_eq!((cash(&b), goods(&b)), (23, 10));
}
#[test]
fn stock_caps_purchase() {
    let mut o = opening();
    o.accounts.get_mut("store").unwrap().stock.insert("wheat".into(), 1);
    let mut b = Bridge::new(o).unwrap();
    purchase(&mut b, "buy", 60).unwrap();
    assert_eq!(b.account("office").unwrap().stock["wheat"], 1);
    assert_eq!(b.account("store").unwrap().stock["wheat"], 0);
    assert_eq!(cash(&b), 23);
}
#[test]
fn noncanonical_good_is_rejected_without_writes() {
    let mut b = setup();
    let before = b.save().unwrap();
    let mut t = terms(); t.good = "not_a_commodity".into();
    assert_eq!(b.apply("buy", Command::Purchase { terms: t, budget: 20 }), Err(Error::Invalid));
    assert_eq!(b.save().unwrap(), before);
}
#[test]
fn peace_rejects_requisition() {
    let mut b = setup();
    let before = b.save().unwrap();
    assert_eq!(b.apply("claim", Command::Requisition { terms: terms() }), Err(Error::Unauthorized));
    assert_eq!(before, b.save().unwrap());
}
#[test]
fn unauthorized_buyer_rejected() {
    let mut b = setup();
    let mut t = terms();
    std::mem::swap(&mut t.buyer, &mut t.seller);
    assert_eq!(b.apply("buy", Command::Purchase { terms: t.clone(), budget: 20 }), Err(Error::Unauthorized));
    war(&mut b);
    assert_eq!(b.apply("claim", Command::Requisition { terms: t }), Err(Error::Unauthorized));
}
#[test]
fn requisition_obeys_price_cap() {
    let mut b = setup();
    war(&mut b);
    let mut t = terms(); t.unit_price = 4;
    assert_eq!(b.apply("claim", Command::Requisition { terms: t }), Err(Error::Unauthorized));
}
#[test]
fn requisition_moves_real_stock_and_books_debt_only() {
    let mut b = setup();
    war(&mut b);
    assert_eq!(claim(&mut b), Receipt::Transfer {
        units: 9, paid: 0, debt: 27, public_trust_loss: 9, credit_loss: 9,
    });
    assert_eq!(b.account("office").unwrap().stock["wheat"], 9);
    assert_eq!((cash(&b), goods(&b)), (23, 10));
    assert_eq!(b.claim("claim").unwrap().outstanding, 27);
}
#[test]
fn repayment_reduces_only_outstanding_and_never_mints() {
    let mut b = setup();
    war(&mut b);
    claim(&mut b);
    assert_eq!(b.apply("pay", Command::Compensate { claim: "claim".into(), budget: 100 }).unwrap(),
        Receipt::Compensation { paid: 20, remaining: 7 });
    assert_eq!(b.claim("claim").unwrap().original, 27);
    assert_eq!(b.account("store").unwrap().cash, 23);
    assert_eq!((cash(&b), goods(&b)), (23, 10));
}
#[test]
fn masks_are_read_only_absolute_limits_and_reopen() {
    let mut b = setup();
    let set = |status| Command::SetEdge { edge: "edge_a".into(), status };
    b.apply("block", set(EdgeStatus::Closed)).unwrap();
    assert_eq!(b.edge_capacity("edge_a", 100), 0);
    assert_eq!(b.edge_capacity("edge_b", 100), 100);
    b.apply("cap", set(EdgeStatus::Capped(14))).unwrap();
    assert_eq!(b.edge_capacity("edge_a", 100), 14);
    assert_eq!(b.edge_capacity("edge_a", 5), 5);
    b.apply("open", set(EdgeStatus::Open)).unwrap();
    assert_eq!(b.edge_capacity("edge_a", 100), 100);
}
#[test]
fn replay_does_not_spend_twice_after_save() {
    let mut b = setup();
    war(&mut b);
    claim(&mut b);
    let paid = Command::Compensate { claim: "claim".into(), budget: 7 };
    let first = b.apply("pay", paid.clone()).unwrap();
    let bytes = b.save().unwrap();
    let mut restored = Bridge::restore(&bytes).unwrap();
    assert_eq!(restored.apply("pay", paid).unwrap(), first);
    assert_eq!(restored.save().unwrap(), bytes);
    assert_eq!(restored.claim("claim").unwrap().outstanding, 20);
    assert_eq!(purchase(&mut restored, "pay", 10), Err(Error::ReplayConflict));
}
#[test]
fn serialization_is_canonical_and_resumable() {
    let mut b = setup();
    b.apply("close", Command::SetEdge { edge: "edge".into(), status: EdgeStatus::Closed }).unwrap();
    purchase(&mut b, "first", 8).unwrap();
    let bytes = b.save().unwrap();
    let mut r = Bridge::restore(&bytes).unwrap();
    assert_eq!(r.edge_capacity("edge", 10), 0);
    assert_eq!(r.save().unwrap(), bytes);
    assert_eq!(purchase(&mut b, "next", 8), purchase(&mut r, "next", 8));
    assert_eq!(r.save().unwrap(), b.save().unwrap());
}
#[test]
fn overflow_is_atomic() {
    let mut o = opening();
    o.accounts.get_mut("store").unwrap().cash = u64::MAX;
    let mut b = Bridge::new(o).unwrap();
    let before = b.save().unwrap();
    assert_eq!(purchase(&mut b, "buy", 7), Err(Error::Overflow));
    assert_eq!(b.save().unwrap(), before);
}
#[test]
fn duplicate_saved_journal_is_rejected() {
    let mut b = setup();
    purchase(&mut b, "first", 7).unwrap();
    let mut a: Archive = serde_json::from_slice(&b.save().unwrap()).unwrap();
    a.journal.push(a.journal[0].clone());
    assert!(matches!(Bridge::restore(&serde_json::to_vec(&a).unwrap()), Err(Error::Save)));
}


#[test]
fn a_budget_signature_is_not_a_requisition_commission() {
    let mut o = opening();
    o.requisition_authorities.clear();
    let mut b = Bridge::new(o).unwrap();
    war(&mut b);
    let prior = b.save().unwrap();
    assert_eq!(b.apply("claim", Command::Requisition { terms: terms() }), Err(Error::Unauthorized));
    assert_eq!(b.save().unwrap(), prior);
    assert!(purchase(&mut b, "buy", 3).is_ok());
}
