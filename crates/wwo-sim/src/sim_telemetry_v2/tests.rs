use super::*;

#[test]
fn empty() {
    let r = SimHealthAuditor::audit(&[], None).unwrap();
    assert_eq!(r.days_observed, 0);
    assert!(r.shortage_top.is_empty() && r.stock_top.is_empty() && r.unfilled_top.is_empty());
    assert_eq!(r.rejections.values().sum::<u128>(), 0);
    assert_eq!(r.reserve_bands, [0; 6]);
    assert!(!r.to_csv().contains("NaN"));
}

#[test]
fn full_year() {
    let banks = [BankDay { suspended: true, reserve_ratio: Some(1.05) }];
    let days: Vec<_> = (1..=365).map(|day| DailySnapshot { day, banks: &banks, ..Default::default() }).collect();
    let r = SimHealthAuditor::audit(&days, None).unwrap();
    assert_eq!(r.days_observed, 365);
    assert_eq!(r.suspension_issuer_days, 365);
    assert_eq!(r.reserve_bands[4], 365);
}

#[test]
fn duplicate_day_rejected() {
    let d = DailySnapshot { day: 1, ..Default::default() };
    assert_eq!(SimHealthAuditor::audit(&[d.clone(), d], None), Err(AuditError::DuplicateDay(1)));
}

#[test]
fn invalid_days_rejected() {
    for day in [0, 366] {
        let d = DailySnapshot { day, ..Default::default() };
        assert_eq!(SimHealthAuditor::audit(&[d], None), Err(AuditError::DayOutOfRange(day)));
    }
}

#[test]
fn duplicate_factory_rejected() {
    let f = FactoryDay { factory: "a", ..Default::default() };
    let factories = [f.clone(), f];
    let d = DailySnapshot { day: 1, factories: &factories, ..Default::default() };
    assert_eq!(SimHealthAuditor::audit(&[d], None), Err(AuditError::DuplicateFactory(1)));
}

#[test]
fn exact_single_input_factory_days() {
    let one = [FactoryDay { industry: "steel", factory: "a", missing_goods: &["coke", "coke"] }];
    let two = [FactoryDay { industry: "steel", factory: "a", missing_goods: &["ore", "coke"] }];
    let r = SimHealthAuditor::audit(&[
        DailySnapshot { day: 1, factories: &one, ..Default::default() },
        DailySnapshot { day: 2, factories: &two, ..Default::default() },
    ], None).unwrap();
    assert_eq!(r.shortage_top, vec![
        (("steel", "a", "coke"), Shortage { factory_days: 2, single_input_days: 1 }),
        (("steel", "a", "ore"), Shortage { factory_days: 1, single_input_days: 0 }),
    ]);
}

#[test]
fn flows_and_year_end_stock_tallied() {
    let g = [GoodsFlow { good: "steel", produced: 20, shipped: 5, consumed: 8, unfilled_units: 2 }];
    let y = YearEndSnapshot { inventories: &[("steel", 7), ("steel", 3)] };
    let r = SimHealthAuditor::audit(&[DailySnapshot { day: 1, goods: &g, ..Default::default() }], Some(&y)).unwrap();
    assert_eq!(r.stock_top[0].1, GoodsTotals { produced: 20, shipped: 5, consumed: 8, unfilled_units: 2, closing_stock: Some(10) });
    assert_eq!(r.unfilled_top, r.stock_top);
    assert_eq!(r.stock_top[0].1.stock_to_output_percent(), Some(50.0));
}

#[test]
fn absence_and_zero_output_do_not_divide() {
    let r = SimHealthAuditor::audit(&[], Some(&YearEndSnapshot { inventories: &[("coal", 10)] })).unwrap();
    assert_eq!(r.stock_top[0].1.stock_to_output_percent(), None);
    assert_eq!(GoodsTotals { produced: 10, ..Default::default() }.stock_to_output_percent(), None);
    assert!(r.to_csv().contains("stockpile,,,coal,produced,0,0,0,\r\n"));
}

#[test]
fn high_values_not_lost() {
    let flow = std::array::from_fn::<_, 2, _>(|_| GoodsFlow { good: "coal", produced: u64::MAX, unfilled_units: 1, ..Default::default() });
    let r = SimHealthAuditor::audit(&[DailySnapshot { day: 1, goods: &flow, ..Default::default() }], None).unwrap();
    assert_eq!(r.unfilled_top[0].1.produced, u128::from(u64::MAX) * 2);
}

#[test]
fn ranks_use_metric_then_key_and_cap() {
    let keys: Vec<_> = (0..20).map(|n| format!("g{n:02}")).collect();
    let flow: Vec<_> = keys.iter().rev().map(|good| GoodsFlow { good, unfilled_units: 1, ..Default::default() }).collect();
    let r = SimHealthAuditor::audit(&[DailySnapshot { day: 1, goods: &flow, ..Default::default() }], None).unwrap();
    assert_eq!(r.unfilled_top.len(), 15);
    assert_eq!(r.unfilled_top[0].0, "g00");
    assert_eq!(r.unfilled_top[14].0, "g14");
}

#[test]
fn rejection_buckets_include_zero() {
    let r = SimHealthAuditor::audit(&[DailySnapshot { day: 1, retrofit_rejections: &[Rejection::BankReserves, Rejection::BankReserves, Rejection::TransportLeadTime], ..Default::default() }], None).unwrap();
    assert_eq!(r.rejections[&Rejection::CashDownPayment], 0);
    assert_eq!(r.rejections[&Rejection::Collateral], 0);
    assert_eq!(r.rejections[&Rejection::BankReserves], 2);
    assert_eq!(r.rejections[&Rejection::TransportLeadTime], 1);
}

#[test]
fn invalid_bank_inputs_and_bands() {
    let banks: Vec<_> = [None, Some(f64::NAN), Some(f64::INFINITY), Some(-0.1), Some(0.0), Some(0.25), Some(0.50), Some(0.75), Some(1.0)]
        .into_iter().map(|reserve_ratio| BankDay { reserve_ratio, suspended: false }).collect();
    let r = SimHealthAuditor::audit(&[DailySnapshot { day: 1, banks: &banks, ..Default::default() }], None).unwrap();
    assert_eq!(r.reserve_bands, [1,1,1,1,1,4]);
    assert_eq!(r.suspension_issuer_days, 0);
}

#[test]
fn famine_sums_and_ranks() {
    let r = SimHealthAuditor::audit(&[
        DailySnapshot { day: 1, famine_deaths: &[("z", 9), ("a", 4)], ..Default::default() },
        DailySnapshot { day: 2, famine_deaths: &[("a", 6), ("b", 1)], ..Default::default() },
    ], None).unwrap();
    assert_eq!(r.famine_top, [("a",10), ("z",9), ("b",1)]);
}

#[test]
fn escaping_is_safe_for_delimiters() {
    let r = SimHealthAuditor::audit(&[DailySnapshot { day: 1, famine_deaths: &[("a,|\"<b>&\n", 1)], ..Default::default() }], None).unwrap();
    assert!(r.to_csv().contains("\"a,|\"\"<b>&\n\""));
    assert!(r.to_markdown().contains("a,\\|\"&lt;b&gt;&amp;"));
}

#[test]
fn deterministic_and_read_only() {
    let d = [DailySnapshot { day: 1, famine_deaths: &[("a",1)], ..Default::default() }, DailySnapshot { day: 2, famine_deaths: &[("b",1)], ..Default::default() }];
    let before = d.clone();
    let mut reversed = d.clone();
    reversed.reverse();
    let a = SimHealthAuditor::audit(&d, None).unwrap();
    let b = SimHealthAuditor::audit(&reversed, None).unwrap();
    assert_eq!(d, before);
    assert_eq!(a.to_csv(), b.to_csv());
    assert_eq!(a.to_markdown(), b.to_markdown());
}
