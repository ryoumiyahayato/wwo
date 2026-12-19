use super::*;

fn month(n: u8) -> Month { Month::from_calendar(1900, n).unwrap() }

fn ledger(cash: u64, stock: u64, price: u64) -> Ledger {
    Ledger {
        cash: [("owner".into(), cash), ("seller".into(), 0)].into(),
        supply: [("local".into(), INPUT_IDS.into_iter().map(|good| (
            good.into(), Listing { seller: "seller".into(), unit_price: price, available: stock }
        )).collect())].into(),
        consumed: BTreeMap::new(),
    }
}

fn setup(cash: u64, stock: u64, price: u64) -> State {
    let mut s = State::new(month(1), ledger(cash, stock, price)).unwrap();
    s.register("plant", Asset::new(AssetKind::Factory, "owner", "local", 100).unwrap()).unwrap();
    s
}

fn receipts(result: MonthlyResult) -> BTreeMap<String, AssetReceipt> {
    match result { MonthlyResult::Settled(m) => m, MonthlyResult::Replayed => panic!("unexpected replay") }
}

#[test]
fn funded_local_upkeep_stays_at_full_efficiency() {
    let mut s = setup(100, 20, 3);
    let receipts = receipts(s.settle_month(month(1)).unwrap());
    let r = &receipts["plant"];
    assert_eq!(r.efficiency_bp, 10_000);
    assert_eq!((r.purchases["machinery"].due, r.purchases["machinery"].units), (2, 2));
    assert_eq!(s.ledger().cash["owner"], 85);
}

#[test]
fn kinds_use_fixed_distinct_rates_and_appropriate_baskets() {
    let kinds = [AssetKind::Factory, AssetKind::RailSegment, AssetKind::Port, AssetKind::Fleet];
    let mut s = State::new(month(1), ledger(10_000, 100, 1)).unwrap();
    for (i, kind) in kinds.into_iter().enumerate() {
        s.register(&i.to_string(), Asset::new(kind, "owner", "local", 800).unwrap()).unwrap();
    }
    let quotes = s.quote().unwrap();
    assert_eq!(quotes["0"]["machinery"], 16);
    assert_eq!(quotes["1"]["steel"], 8);
    assert_eq!(quotes["1"]["lumber"], 12);
    assert!(!quotes["1"].contains_key("coal"));
    assert_eq!(quotes["2"]["cement"], 12);
    assert_eq!(quotes["3"]["coal"], 10);
    assert_eq!(quotes["3"]["machinery"], 20);
    assert!(receipts(s.settle_month(month(1)).unwrap()).values().all(|r| r.efficiency_bp == 10_000));
}

#[test]
fn material_shortfall_has_smooth_efficiency_effect() {
    let mut s = setup(100, 20, 1);
    s.ledger.supply.get_mut("local").unwrap().remove("machinery");
    let r = receipts(s.settle_month(month(1)).unwrap());
    assert_eq!(r["plant"].purchases["machinery"].units, 0);
    assert_eq!(r["plant"].efficiency_bp, 8_333);
    let r = receipts(s.settle_month(month(2)).unwrap());
    assert_eq!(r["plant"].efficiency_bp, 7_499);
}

#[test]
fn complete_funded_repair_restores_full_operation_after_shortfall() {
    let mut s = setup(100, 0, 1);
    assert_eq!(receipts(s.settle_month(month(1)).unwrap())["plant"].efficiency_bp, 5_000);
    let supplied = ledger(100, 20, 1);
    s.refresh_market(supplied.cash, supplied.supply).unwrap();
    assert_eq!(receipts(s.settle_month(month(2)).unwrap())["plant"].efficiency_bp, 10_000);
}

#[test]
fn cash_shortfall_clips_whole_units_without_overdraft() {
    let mut s = setup(7, 20, 3);
    let r = receipts(s.settle_month(month(1)).unwrap());
    let p: &BTreeMap<_, _> = &r["plant"].purchases;
    assert_eq!(p.values().map(|x| x.units).sum::<u64>(), 2);
    assert_eq!(p.values().map(|x| x.centimes).sum::<u64>(), 6);
    assert_eq!(s.ledger().cash["owner"], 1);
    assert_eq!(s.ledger().cash["seller"], 6);
    assert!(r["plant"].efficiency_bp < FULL_EFFICIENCY_BP);
}

#[test]
fn unavailable_or_unfunded_lots_move_neither_cash_nor_stock() {
    for (cash, stock) in [(0, 20), (100, 0)] {
        let mut s = setup(cash, stock, 3);
        let before = s.ledger().clone();
        let r = receipts(s.settle_month(month(1)).unwrap());
        assert!(r["plant"].purchases.values().all(|x| x.units == 0 && x.centimes == 0));
        assert_eq!(s.ledger(), &before);
        assert_eq!(r["plant"].efficiency_bp, 5_000);
    }
}

#[test]
fn no_implicit_remote_procurement() {
    let mut s = setup(100, 10, 2);
    let goods = s.ledger.supply.remove("local").unwrap();
    s.ledger.supply.insert("remote".into(), goods);
    let before = s.ledger().clone();
    assert_eq!(receipts(s.settle_month(month(1)).unwrap())["plant"].efficiency_bp, 5_000);
    assert_eq!(s.ledger(), &before);
}

#[test]
fn self_trade_cannot_fake_paid_maintenance() {
    let mut s = setup(100, 10, 1);
    for lot in s.ledger.supply.get_mut("local").unwrap().values_mut() { lot.seller = "owner".into(); }
    let before = s.ledger().clone();
    assert_eq!(receipts(s.settle_month(month(1)).unwrap())["plant"].efficiency_bp, 5_000);
    assert_eq!(s.ledger(), &before);
}

#[test]
fn aggregate_cash_and_per_commodity_inventory_reconcile_exactly() {
    let mut s = setup(100, 20, 3);
    let before = s.ledger().clone();
    s.settle_month(month(1)).unwrap();
    let after = s.ledger();
    assert_eq!(before.cash.values().sum::<u64>(), after.cash.values().sum::<u64>());
    for g in INPUT_IDS {
        assert_eq!(before.supply["local"][g].available,
            after.supply["local"][g].available + after.consumed.get(g).copied().unwrap_or(0));
    }
}

#[test]
fn multiple_assets_share_the_real_cash_and_lots_deterministically() {
    let a = setup(6, 2, 1);
    let mut a = a;
    a.register("rail", Asset::new(AssetKind::RailSegment, "owner", "local", 200).unwrap()).unwrap();
    let mut b = State::new(month(1), ledger(6, 2, 1)).unwrap();
    b.register("rail", a.assets()["rail"].clone()).unwrap();
    b.register("plant", a.assets()["plant"].clone()).unwrap();
    assert_eq!(a.settle_month(month(1)), b.settle_month(month(1)));
    assert_eq!(a.to_bytes().unwrap(), b.to_bytes().unwrap());
    assert!(a.ledger().consumed.values().all(|&n| n <= 2));
    assert!(a.ledger().cash["seller"] <= 6);
}

#[test]
fn same_month_replay_is_exact_noop_before_and_after_load() {
    let mut s = setup(100, 20, 2);
    s.settle_month(month(1)).unwrap();
    let bytes = s.to_bytes().unwrap();
    assert_eq!(s.settle_month(month(1)).unwrap(), MonthlyResult::Replayed);
    assert_eq!(s.to_bytes().unwrap(), bytes);
    let mut restored = State::from_bytes(&bytes).unwrap();
    assert_eq!(restored.settle_month(month(1)).unwrap(), MonthlyResult::Replayed);
    assert_eq!(restored.to_bytes().unwrap(), bytes);
}

#[test]
fn linear_calendar_rejects_backdating_skipping_and_invalid_months() {
    let mut s = setup(100, 20, 2);
    assert!(Month::from_calendar(1900, 0).is_err());
    assert!(Month::from_calendar(1900, 13).is_err());
    assert_eq!(s.settle_month(month(2)), Err(UpkeepError::OutOfSequence));
    s.settle_month(month(1)).unwrap();
    s.settle_month(month(2)).unwrap();
    let bytes = s.to_bytes().unwrap();
    assert_eq!(s.settle_month(month(1)), Err(UpkeepError::OutOfSequence));
    assert_eq!(s.to_bytes().unwrap(), bytes);
    let mut next_year = State::new(month(12), Ledger::default()).unwrap();
    next_year.settle_month(month(12)).unwrap();
    next_year.settle_month(Month::from_calendar(1901, 1).unwrap()).unwrap();
}

#[test]
fn fractional_wear_carries_through_months_and_snapshot() {
    let mut s = State::new(month(1), ledger(1000, 100, 1)).unwrap();
    s.register("tiny", Asset::new(AssetKind::Factory, "owner", "local", 20).unwrap()).unwrap();
    assert!(s.quote().unwrap()["tiny"].is_empty());
    assert!(receipts(s.settle_month(month(1)).unwrap())["tiny"].purchases.is_empty());
    assert!(receipts(s.settle_month(month(2)).unwrap())["tiny"].purchases.is_empty());
    let bytes = s.to_bytes().unwrap();
    let mut restored = State::from_bytes(&bytes).unwrap();
    assert_eq!(restored.to_bytes().unwrap(), bytes);
    let a = s.settle_month(month(3)).unwrap();
    let b = restored.settle_month(month(3)).unwrap();
    assert_eq!(a, b);
    let r = receipts(a);
    assert_eq!(r["tiny"].purchases["steel"].units, 1);
    assert_eq!(r["tiny"].purchases["machinery"].units, 1);
    assert_eq!(s.to_bytes().unwrap(), restored.to_bytes().unwrap());
}

#[test]
fn receipt_order_splits_cash_exactly_at_u64_boundary() {
    let mut s = setup(u64::MAX, 20, u64::MAX);
    let r = receipts(s.settle_month(month(1)).unwrap());
    assert_eq!(r["plant"].purchases["cement"].centimes, u64::MAX);
    assert_eq!(s.ledger().cash["owner"], 0);
    assert_eq!(s.ledger().cash["seller"], u64::MAX);
}

#[test]
fn overflow_rolls_back_the_entire_month() {
    let mut s = setup(100, 20, 2);
    s.ledger.consumed.insert("machinery".into(), u64::MAX);
    let before = s.to_bytes().unwrap();
    assert_eq!(s.settle_month(month(1)), Err(UpkeepError::Overflow));
    assert_eq!(s.to_bytes().unwrap(), before);
    s.ledger.consumed.clear();
    s.ledger.cash.insert("seller".into(), u64::MAX);
    let before = s.to_bytes().unwrap();
    assert_eq!(s.settle_month(month(1)), Err(UpkeepError::Overflow));
    assert_eq!(s.to_bytes().unwrap(), before);
}

#[test]
fn invalid_snapshot_cash_binding_price_or_efficiency_fails_closed() {
    let mut snapshot: serde_json::Value = serde_json::from_slice(&setup(100, 20, 2).to_bytes().unwrap()).unwrap();
    for (pointer, bad) in [
        ("/schema", serde_json::json!(2)),
        ("/assets/plant/efficiency_bp", serde_json::json!(10001)),
        ("/ledger/supply/local/steel/unit_price", serde_json::json!(0)),
        ("/ledger/supply/local/steel/seller", serde_json::json!("unregistered")),
    ] {
        let slot = snapshot.pointer_mut(pointer).unwrap();
        let original = std::mem::replace(slot, bad);
        assert!(State::from_bytes(&serde_json::to_vec(&snapshot).unwrap()).is_err(), "{pointer}");
        *snapshot.pointer_mut(pointer).unwrap() = original;
    }
}

#[test]
fn every_input_id_is_in_the_exact_67_good_catalog() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(4).unwrap();
    let path = "data/alpha/commodity_market_1900.json";
    let bytes = std::fs::read(root.join(path)).unwrap_or_else(|_| {
        // An isolated checkout can validate the committed catalogue without
        // materializing the large world-data tree into its working directory.
        let data = std::process::Command::new("git").current_dir(root)
            .args(["show", &format!("HEAD:{path}")]).output().unwrap();
        assert!(data.status.success(), "tracked commodity catalogue must be available");
        data.stdout
    });
    let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let goods: std::collections::BTreeSet<_> = data["commodities"].as_array().unwrap().iter()
        .map(|row| row["commodity_id"].as_str().unwrap()).collect();
    assert_eq!(goods.len(), 67);
    for asset in [AssetKind::Factory, AssetKind::RailSegment, AssetKind::Port, AssetKind::Fleet] {
        for (good, _) in asset.basket() {
            assert!(INPUT_IDS.contains(good) && goods.contains(good), "{good}");
        }
    }
    let mut l = ledger(100, 20, 2);
    l.supply.get_mut("local").unwrap().insert("fake_spare".into(), Listing {
        seller: "seller".into(), unit_price: 1, available: 1,
    });
    assert_eq!(State::new(month(1), l), Err(UpkeepError::InvalidState));
}
