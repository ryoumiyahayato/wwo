use super::*;

fn snap(id: &str, year: u16, tick: u64, metrics: &[(Metric, u32)]) -> Snapshot {
    Snapshot { year, tick, regions: [(id.to_owned(), metrics.iter().copied().collect())].into() }
}
fn ledger() -> Books {
    Books { buyer: "town".into(), seller: "seller".into(),
        buyer_cash: [("silver".into(), 2000), ("gold".into(), 2000)].into(),
        seller_stock: [("rice".into(), 20)].into(), ..Books::default() }
}
fn run() -> (Catalog, State, Books) { (Catalog::opening().unwrap(), State::default(), ledger()) }
const BANK: &str = "new_york_trust";
const GRAIN: &str = "bengal_grain";

#[test] fn counts_are_exact() {
    let c = Catalog::opening().unwrap();
    assert_eq!(c.chains.len(),12);
    assert_eq!(c.chains.iter().map(|r|r.nodes.len()).sum::<usize>(),36);
    assert_eq!(c.chains.iter().flat_map(|r|&r.nodes).map(|n|n.options.len()).sum::<usize>(),72);
}
#[test] fn years_do_not_trigger_without_metrics() {
    let (c,s,_)=run();
    assert!(c.offer(&s,&snap(BANK,1907,1,&[]),BANK).is_err());
}
#[test] fn no_cross_region_trigger() {
    let (c,s,_)=run();
    assert!(c.offer(&s,&snap(GRAIN,1907,1,&[(Metric::ReserveBp,1000)]),BANK).is_err());
}
#[test] fn healthy_reserves_do_not_trigger() {
    let (c,s,_)=run();
    assert!(c.offer(&s,&snap(BANK,1907,1,&[(Metric::ReserveBp,2501)]),BANK).is_err());
}
#[test] fn stress_at_threshold_does_trigger() {
    let (c,s,_)=run();
    assert_eq!(c.offer(&s,&snap(BANK,1907,1,&[(Metric::ReserveBp,2500)]),BANK).unwrap().stage,0);
}
#[test] fn no_early_historical_window() {
    let (c,s,_)=run();
    assert!(c.offer(&s,&snap(BANK,1906,1,&[(Metric::ReserveBp,1000)]),BANK).is_err());
}
#[test] fn no_late_historical_window() {
    let (c,s,_)=run();
    assert!(c.offer(&s,&snap(BANK,1915,1,&[(Metric::ReserveBp,1000)]),BANK).is_err());
}
#[test] fn payment_conserves_each_currency() {
    let (c,mut s,mut b)=run();
    c.settle(&mut s,&snap(BANK,1907,1,&[(Metric::ReserveBp,1000)]),BANK,0,0,&mut b).unwrap();
    assert_eq!(b.buyer_cash["gold"],1700);
    assert_eq!(b.seller_cash["gold"],300);
    assert_eq!(b.buyer_cash["silver"],2000);
    assert!(!b.seller_cash.contains_key("silver"));
}
#[test] fn no_overdraft_no_progress() {
    let (c,mut s,mut b)=run();
    b.buyer_cash.clear();
    let before=b.clone();
    assert_eq!(c.settle(&mut s,&snap(BANK,1907,1,&[(Metric::ReserveBp,1000)]),BANK,0,0,&mut b),Err(Error::Unfunded));
    assert_eq!(b,before);
    assert_eq!(s,State::default());
}
#[test] fn same_tick_replay_inert() {
    let (c,mut s,mut b)=run();
    let x=snap(BANK,1907,1,&[(Metric::ReserveBp,1000)]);
    c.settle(&mut s,&x,BANK,0,0,&mut b).unwrap();
    assert_eq!(c.settle(&mut s,&x,BANK,0,0,&mut b),Err(Error::Replay));
    assert_eq!(b.seller_cash["gold"],300);
}
#[test] fn old_token_next_tick_cannot_spend() {
    let (c,mut s,mut b)=run();
    c.settle(&mut s,&snap(BANK,1907,1,&[(Metric::ReserveBp,1000)]),BANK,0,1,&mut b).unwrap();
    assert_eq!(c.settle(&mut s,&snap(BANK,1907,2,&[(Metric::WithdrawalPressureBp,1900)]),BANK,0,0,&mut b),Err(Error::Replay));
    assert!(b.seller_cash.is_empty());
}
fn start_grain(c:&Catalog,s:&mut State,b:&mut Books) {
    c.settle(s,&snap(GRAIN,1902,1,&[(Metric::CommodityPriceIndexBp,18000)]),GRAIN,0,1,b).unwrap();
}
#[test] fn goods_and_payment_settle_together() {
    let (c,mut s,mut b)=run(); start_grain(&c,&mut s,&mut b);
    c.settle(&mut s,&snap(GRAIN,1902,2,&[(Metric::StockCoverDays,8)]),GRAIN,1,0,&mut b).unwrap();
    assert_eq!((b.buyer_stock["rice"], b.seller_stock["rice"], b.buyer_cash["silver"], b.seller_cash["silver"]),(10,10,1300,700));
}
#[test] fn missing_goods_roll_back_payment() {
    let (c,mut s,mut b)=run(); start_grain(&c,&mut s,&mut b); b.seller_stock.clear();
    let before=(s.clone(),b.clone());
    assert_eq!(c.settle(&mut s,&snap(GRAIN,1902,2,&[(Metric::StockCoverDays,8)]),GRAIN,1,0,&mut b),Err(Error::OutOfStock));
    assert_eq!((s,b),before);
}
#[test] fn credit_overflow_is_atomic() {
    let (c,mut s,mut b)=run(); b.seller_cash.insert("gold".into(),u64::MAX);
    let before=b.clone();
    assert_eq!(c.settle(&mut s,&snap(BANK,1907,1,&[(Metric::ReserveBp,1000)]),BANK,0,0,&mut b),Err(Error::Overflow));
    assert_eq!(b,before); assert_eq!(s,State::default());
}
#[test] fn goods_match_repository_catalog() {
    let d: serde_json::Value=serde_json::from_str(include_str!("../../../../data/alpha/commodity_market_1900.json")).unwrap();
    let ids:BTreeSet<_>=d["commodities"].as_array().unwrap().iter().map(|v|v["commodity_id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(),67);
    assert!(GOODS.iter().all(|id|ids.contains(id)));
}
#[test] fn runtime_metadata_is_rejected() {
    let bad=DATA.replacen("\"version\": 1","\"version\": 1, \"citation\": \"archive\"",1);
    assert!(Catalog::load(&bad).is_err());
    for text in ["仅供参考", "待人工复核", "出处", "考据", "资料来源", "文献来源"] {
        assert!(Catalog::load(&DATA.replace("纽约", &format!("纽约（{text}）"))).is_err());
    }
}
#[test] fn readback_preserves_receipt() {
    let (c,mut s,mut b)=run(); start_grain(&c,&mut s,&mut b);
    let bytes=serde_json::to_vec(&s).unwrap();
    let s2:State=serde_json::from_slice(&bytes).unwrap();
    assert_eq!(serde_json::to_vec(&s2).unwrap(),bytes);
    let x=snap(GRAIN,1902,1,&[(Metric::CommodityPriceIndexBp,18000)]);
    assert!(matches!(c.offer(&s2,&x,GRAIN),Err(Error::Replay)));
}
