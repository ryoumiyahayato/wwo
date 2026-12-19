use super::*;

fn accounts(gbp: Amount, francs: Amount, steel: Amount) -> OrganizationBooks {
    OrganizationBooks::from_balances(
        BTreeMap::from([("gbp".into(), gbp), ("franc".into(), francs)]),
        BTreeMap::from([("steel".into(), steel)]),
        100,
    )
    .unwrap()
}

fn world(
    seller_stock: Amount,
    seller_cash: Amount,
    buyer_cash: Amount,
) -> OrganizationMarketBridge {
    OrganizationMarketBridge::new(
        0,
        BTreeMap::from([
            ("smelter".into(), accounts(seller_cash, 0, seller_stock)),
            ("works".into(), accounts(buyer_cash, 200, 0)),
            ("rail_co".into(), accounts(0, 0, 0)),
            ("ship_co".into(), accounts(0, 0, 0)),
            ("stores".into(), accounts(0, 0, 0)),
        ]),
    )
    .unwrap()
}

fn terms() -> SupplyContract {
    SupplyContract {
        id: "steel_dispatch".into(),
        seller: "smelter".into(),
        buyer: "works".into(),
        commodity: "steel".into(),
        currency: "gbp".into(),
        units: 5,
        unit_price: 10,
        period_days: 30,
        first_due: 1,
        late_penalty: 12,
        credit_penalty: 7,
    }
}

fn assent(c: &SupplyContract) -> [ContractAssent; 2] {
    [&c.buyer, &c.seller].map(|organization| ContractAssent {
        organization: organization.clone(),
        terms: c.clone(),
    })
}

fn sign(w: &mut OrganizationMarketBridge, c: SupplyContract) {
    assert_eq!(w.sign_supply(c.clone(), &assent(&c)), Ok(true));
}

fn asset(w: &mut OrganizationMarketBridge, id: &str, owner: &str, kind: AssetKind) {
    assert_eq!(
        w.register_asset(LogisticsAsset {
            id: id.into(),
            owner: owner.into(),
            kind
        }),
        Ok(true)
    );
}

fn fee(
    day: Day,
    reference: &str,
    asset: &str,
    provider: &str,
    kind: LogisticsFeeKind,
    currency: &str,
    amount: Amount,
) -> ServiceFeeVoucher {
    ServiceFeeVoucher {
        id: reference.into(),
        service: format!("completed_{reference}"),
        asset: asset.into(),
        kind,
        payer: "works".into(),
        provider: provider.into(),
        currency: currency.into(),
        amount,
        incurred_on: day,
    }
}

fn total_cash(w: &OrganizationMarketBridge, currency: &str) -> u128 {
    w.books.values().map(|b| b.cash(currency) as u128).sum()
}

fn total_stock(w: &OrganizationMarketBridge, commodity: &str) -> u128 {
    w.books.values().map(|b| b.stock(commodity) as u128).sum()
}

#[test]
fn exact_standard_catalog_rejects_aliases_before_signing() {
    assert_eq!(standard_commodities().len(), 67);
    assert!(standard_commodities().contains("raw_cotton"));
    let mut c = terms();
    let mut w = world(10, 50, 50);
    c.commodity = "cotton".into();
    assert_eq!(
        w.sign_supply(c.clone(), &assent(&c)),
        Err(Error::UnknownCommodity)
    );
    assert!(w.contract(&c.id).is_none());
}

#[test]
fn bilateral_assents_lock_exact_terms_and_an_exact_replay_is_safe() {
    let mut w = world(10, 0, 50);
    let c = terms();
    let mut s = assent(&c);
    s[1].terms.units += 1;
    assert_eq!(w.sign_supply(c.clone(), &s), Err(Error::BadAssent));
    s = assent(&c);
    s[1].organization = c.buyer.clone();
    assert_eq!(w.sign_supply(c.clone(), &s), Err(Error::BadAssent));
    sign(&mut w, c.clone());
    assert_eq!(w.sign_supply(c.clone(), &assent(&c)), Ok(false));
    let mut different = c.clone();
    different.unit_price += 1;
    assert_eq!(
        w.sign_supply(different.clone(), &assent(&different)),
        Err(Error::Conflict)
    );
    assert_eq!(w.contract(&c.id), Some(&c));
    assert_eq!(total_cash(&w, "gbp"), 50);
    assert_eq!(total_stock(&w, "steel"), 10);
}

#[test]
fn dispatches_on_first_and_every_thirtieth_day_before_any_public_clear() {
    let mut w = world(15, 12, 180);
    sign(&mut w, terms());
    for day in 1..=61 {
        let now = w.open_day(day).unwrap();
        if [1, 31, 61].contains(&day) {
            assert_eq!(now.len(), 1);
            assert_eq!(
                now[0].outcome,
                SupplyOutcome::Delivered {
                    units: 5,
                    paid_by_buyer: 50
                }
            );
        } else {
            assert!(now.is_empty());
        }
        assert_eq!(total_cash(&w, "gbp"), 192);
        assert_eq!(total_stock(&w, "steel"), 15);
    }
    assert_eq!(w.books("works").unwrap().stock("steel"), 15);
    assert_eq!(w.books("smelter").unwrap().cash("gbp"), 162);
    assert_eq!(w.next_due("steel_dispatch"), Some(91));
}

#[test]
fn same_day_replay_and_skipped_or_old_days_cannot_double_post() {
    let mut w = world(10, 10, 100);
    sign(&mut w, terms());
    assert_eq!(w.open_day(2), Err(Error::BadDay));
    w.open_day(1).unwrap();
    let saved = w.save().unwrap();
    assert!(w.open_day(1).unwrap().is_empty());
    assert_eq!(w.open_day(0), Err(Error::BadDay));
    assert_eq!(w.save().unwrap(), saved);
    assert!(w.supply_receipt("steel_dispatch", 1).is_some());
}

#[test]
fn seller_short_pays_penalty_only_and_takes_credit_hit() {
    let mut w = world(4, 50, 100);
    sign(&mut w, terms());
    let r = w.open_day(1).unwrap();
    assert_eq!(
        r[0].outcome,
        SupplyOutcome::Default {
            seller_short: true,
            buyer_short: false,
            paid_by_seller: 12,
            paid_by_buyer: 0,
            seller_credit_debit: 7,
            buyer_credit_debit: 0,
        }
    );
    assert_eq!(w.books("works").unwrap().cash("gbp"), 112);
    assert_eq!(w.books("smelter").unwrap().credit(), 93);
    assert_eq!(total_stock(&w, "steel"), 4);
    assert_eq!(total_cash(&w, "gbp"), 150);
}

#[test]
fn short_buyer_cannot_use_other_currency_and_owes_only_available_penalty() {
    let mut w = world(9, 40, 3);
    sign(&mut w, terms());
    let r = w.open_day(1).unwrap();
    assert_eq!(
        r[0].outcome,
        SupplyOutcome::Default {
            seller_short: false,
            buyer_short: true,
            paid_by_seller: 0,
            paid_by_buyer: 3,
            seller_credit_debit: 0,
            buyer_credit_debit: 7,
        }
    );
    assert_eq!(w.books("works").unwrap().cash("gbp"), 0);
    assert_eq!(w.books("works").unwrap().cash("franc"), 200);
    assert_eq!(w.books("works").unwrap().stock("steel"), 0);
    assert_eq!(total_stock(&w, "steel"), 9);
    assert_eq!(total_cash(&w, "gbp"), 43);
}

#[test]
fn both_default_uses_only_pre_payment_balances_without_recycling_penalty() {
    let mut w = world(0, 5, 9);
    sign(&mut w, terms());
    assert_eq!(
        w.open_day(1).unwrap()[0].outcome,
        SupplyOutcome::Default {
            seller_short: true,
            buyer_short: true,
            paid_by_seller: 5,
            paid_by_buyer: 9,
            seller_credit_debit: 7,
            buyer_credit_debit: 7,
        }
    );
    assert_eq!(w.books("smelter").unwrap().cash("gbp"), 9);
    assert_eq!(w.books("works").unwrap().cash("gbp"), 5);
    assert_eq!(total_cash(&w, "gbp"), 14);
}

#[test]
fn starvation_hits_credit_without_negative_money_or_credit() {
    let mut w = world(0, 0, 0);
    let mut c = terms();
    c.period_days = 1;
    c.credit_penalty = 30;
    sign(&mut w, c);
    for day in 1..=6 {
        w.open_day(day).unwrap();
    }
    for name in ["smelter", "works"] {
        assert_eq!(w.books(name).unwrap().credit(), 0);
        assert_eq!(w.books(name).unwrap().cash("gbp"), 0);
    }
}

#[test]
fn due_order_is_independent_of_signature_insertion_order() {
    let mut a = world(5, 12, 150);
    let mut b = a.clone();
    let mut c0 = terms();
    c0.id = "first".into();
    let mut c1 = terms();
    c1.id = "second".into();
    sign(&mut a, c1.clone());
    sign(&mut a, c0.clone());
    sign(&mut b, c0);
    sign(&mut b, c1);
    let receipts = a.open_day(1).unwrap();
    assert_eq!(receipts, b.open_day(1).unwrap());
    assert_eq!(receipts[0].contract, "first");
    assert!(matches!(
        receipts[1].outcome,
        SupplyOutcome::Default {
            seller_short: true,
            ..
        }
    ));
    assert_eq!(a.save().unwrap(), b.save().unwrap());
}

#[test]
fn overflow_in_later_due_contract_rolls_back_entire_day() {
    let mut setup = world(10, 0, 50).books;
    setup.insert("overflow".into(), accounts(100, 0, u64::MAX));
    let mut w = OrganizationMarketBridge::new(0, setup).unwrap();
    let mut a = terms();
    a.id = "a_first".into();
    let mut z = terms();
    z.id = "z_overflow".into();
    z.buyer = "overflow".into();
    sign(&mut w, a);
    sign(&mut w, z);
    let before = w.save().unwrap();
    assert_eq!(w.open_day(1), Err(Error::Overflow));
    assert_eq!(w.save().unwrap(), before);
}

#[test]
fn priced_quantity_cannot_overflow_and_first_due_must_be_future() {
    let mut w = world(10, 10, 100);
    let mut c = terms();
    c.unit_price = u64::MAX;
    assert_eq!(w.sign_supply(c.clone(), &assent(&c)), Err(Error::Overflow));
    let mut c = terms();
    c.first_due = 0;
    assert_eq!(w.sign_supply(c.clone(), &assent(&c)), Err(Error::BadDay));
}

#[test]
fn freight_and_storage_reach_actual_owners_in_multiple_currencies() {
    let mut w = world(0, 0, 100);
    asset(&mut w, "tracks", "rail_co", AssetKind::Railway);
    asset(&mut w, "fleet", "ship_co", AssetKind::Fleet);
    asset(&mut w, "warehouse", "stores", AssetKind::Warehouse);
    let f = [
        fee(
            0,
            "rail",
            "tracks",
            "rail_co",
            LogisticsFeeKind::Freight,
            "gbp",
            25,
        ),
        fee(
            0,
            "sea",
            "fleet",
            "ship_co",
            LogisticsFeeKind::Freight,
            "franc",
            40,
        ),
        fee(
            0,
            "store",
            "warehouse",
            "stores",
            LogisticsFeeKind::Storage,
            "franc",
            12,
        ),
    ];
    for v in &f {
        assert_eq!(w.record_fee(v.clone()), Ok(true));
        let (r, fresh) = w.pay_fee(&v.id).unwrap();
        assert!(fresh);
        assert_eq!(&r.voucher, v);
    }
    assert_eq!(w.books("rail_co").unwrap().cash("gbp"), 25);
    assert_eq!(w.books("ship_co").unwrap().cash("franc"), 40);
    assert_eq!(w.books("stores").unwrap().cash("franc"), 12);
    assert_eq!(total_cash(&w, "gbp"), 100);
    assert_eq!(total_cash(&w, "franc"), 200);
}

#[test]
fn bad_receiver_and_fee_category_do_not_record_anything() {
    let mut w = world(0, 0, 100);
    asset(&mut w, "tracks", "rail_co", AssetKind::Railway);
    let mut v = fee(
        0,
        "rail",
        "tracks",
        "stores",
        LogisticsFeeKind::Freight,
        "gbp",
        25,
    );
    let before = w.save().unwrap();
    assert_eq!(w.record_fee(v.clone()), Err(Error::BadVoucher));
    v.provider = "rail_co".into();
    v.kind = LogisticsFeeKind::Storage;
    assert_eq!(w.record_fee(v), Err(Error::BadVoucher));
    assert_eq!(w.save().unwrap(), before);
}

#[test]
fn voucher_and_service_identity_block_changed_and_renamed_replays() {
    let mut w = world(0, 0, 100);
    asset(&mut w, "tracks", "rail_co", AssetKind::Railway);
    let v = fee(
        0,
        "rail",
        "tracks",
        "rail_co",
        LogisticsFeeKind::Freight,
        "gbp",
        25,
    );
    assert_eq!(w.record_fee(v.clone()), Ok(true));
    let one = w.pay_fee(&v.id).unwrap();
    let after = w.save().unwrap();
    assert_eq!(w.record_fee(v.clone()), Ok(false));
    assert_eq!(w.pay_fee(&v.id).unwrap(), (one.0, false));
    let mut changed = v.clone();
    changed.amount += 1;
    assert_eq!(w.record_fee(changed), Err(Error::Conflict));
    let mut renamed = v;
    renamed.id = "renamed".into();
    assert_eq!(w.record_fee(renamed), Err(Error::Conflict));
    assert_eq!(w.save().unwrap(), after);
}

#[test]
fn underfunded_fee_persists_and_can_settle_after_real_trade_receipt() {
    let mut opening = world(15, 70, 0).books;
    opening
        .get_mut("works")
        .unwrap()
        .stock
        .insert("paper".into(), 4);
    let mut w = OrganizationMarketBridge::new(0, opening).unwrap();
    asset(&mut w, "tracks", "rail_co", AssetKind::Railway);
    let v = fee(
        0,
        "rail",
        "tracks",
        "rail_co",
        LogisticsFeeKind::Freight,
        "gbp",
        25,
    );
    w.record_fee(v.clone()).unwrap();
    let before = w.save().unwrap();
    assert_eq!(w.pay_fee(&v.id), Err(Error::InsufficientCash));
    assert_eq!(w.save().unwrap(), before);
    let mut w = OrganizationMarketBridge::restore(&before).unwrap();
    // Sell previously held paper to fund the outstanding fee.
    let mut back = terms();
    back.id = "paper_delivery".into();
    back.commodity = "paper".into();
    back.units = 4;
    back.seller = "works".into();
    back.buyer = "smelter".into();
    sign(&mut w, back);
    w.open_day(1).unwrap();
    assert_eq!(w.pay_fee(&v.id).unwrap().0.settled_on, 1);
    assert_eq!(w.books("works").unwrap().cash("gbp"), 15);
    assert_eq!(total_cash(&w, "gbp"), 70);
    assert_eq!(total_stock(&w, "paper"), 4);
}

#[test]
fn ownership_changes_do_not_rewrite_earned_fee_and_stale_vouchers_fail() {
    let mut w = world(0, 0, 100);
    asset(&mut w, "tracks", "rail_co", AssetKind::Railway);
    let old = fee(
        0,
        "old",
        "tracks",
        "rail_co",
        LogisticsFeeKind::Freight,
        "gbp",
        25,
    );
    w.record_fee(old.clone()).unwrap();
    w.update_asset_owner("tracks", "rail_co", "ship_co")
        .unwrap();
    w.open_day(1).unwrap();
    assert_eq!(w.record_fee(old), Ok(false));
    let stale = fee(
        0,
        "stale",
        "tracks",
        "ship_co",
        LogisticsFeeKind::Freight,
        "gbp",
        9,
    );
    assert_eq!(w.record_fee(stale), Err(Error::BadDay));
    let new = fee(
        1,
        "new",
        "tracks",
        "ship_co",
        LogisticsFeeKind::Freight,
        "gbp",
        30,
    );
    w.record_fee(new).unwrap();
    w.pay_fee("old").unwrap();
    w.pay_fee("new").unwrap();
    assert_eq!(w.books("rail_co").unwrap().cash("gbp"), 25);
    assert_eq!(w.books("ship_co").unwrap().cash("gbp"), 30);
}

#[test]
fn ledger_overflow_preserves_fee_and_balances_without_receipt() {
    let mut accounts = world(0, 0, 100).books;
    accounts
        .get_mut("rail_co")
        .unwrap()
        .cash
        .insert("gbp".into(), u64::MAX);
    let mut w = OrganizationMarketBridge::new(0, accounts).unwrap();
    asset(&mut w, "tracks", "rail_co", AssetKind::Railway);
    let v = fee(
        0,
        "rail",
        "tracks",
        "rail_co",
        LogisticsFeeKind::Freight,
        "gbp",
        25,
    );
    w.record_fee(v).unwrap();
    let before = w.save().unwrap();
    assert_eq!(w.pay_fee("rail"), Err(Error::Overflow));
    assert_eq!(w.save().unwrap(), before);
    assert_eq!(w.logistics().receipt("rail"), None);
}

#[test]
fn mixed_save_is_byte_identical_and_reloaded_replays_remain_idempotent() {
    let mut w = world(10, 12, 180);
    sign(&mut w, terms());
    asset(&mut w, "tracks", "rail_co", AssetKind::Railway);
    asset(&mut w, "warehouse", "stores", AssetKind::Warehouse);
    w.record_fee(fee(
        0,
        "rail",
        "tracks",
        "rail_co",
        LogisticsFeeKind::Freight,
        "gbp",
        25,
    ))
    .unwrap();
    w.pay_fee("rail").unwrap();
    w.record_fee(fee(
        0,
        "store",
        "warehouse",
        "stores",
        LogisticsFeeKind::Storage,
        "franc",
        12,
    ))
    .unwrap();
    w.open_day(1).unwrap();
    let bytes = w.save().unwrap();
    let mut restored = OrganizationMarketBridge::restore(&bytes).unwrap();
    assert_eq!(bytes, restored.save().unwrap());
    assert!(!restored.pay_fee("rail").unwrap().1);
    assert!(restored.open_day(1).unwrap().is_empty());
    for day in 2..=31 {
        assert_eq!(w.open_day(day).unwrap(), restored.open_day(day).unwrap());
    }
    assert_eq!(w.pay_fee("store"), restored.pay_fee("store"));
    assert_eq!(w.save().unwrap(), restored.save().unwrap());
}

#[test]
fn duplicate_json_and_structurally_corrupt_canonical_state_fail_to_restore() {
    let mut w = world(5, 50, 100);
    sign(&mut w, terms());
    let s = String::from_utf8(w.save().unwrap())
        .unwrap()
        .replace("\"version\":1", "\"version\":1,\"version\":1");
    assert_eq!(
        OrganizationMarketBridge::restore(s.as_bytes()),
        Err(Error::BadSave)
    );
    w.day = 5; // Next due is already past, with no receipt.
    assert_eq!(
        OrganizationMarketBridge::restore(&w.save().unwrap()),
        Err(Error::BadSave)
    );
}
