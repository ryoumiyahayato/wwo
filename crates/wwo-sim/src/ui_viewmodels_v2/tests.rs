use super::*;

fn goods() -> [( &'static str, &'static str); 67] {
    CANONICAL_GOODS.map(|id| (id, if id == "coal" { "煤" } else { "货物" }))
}
const YUAN: Money<'static> = Money {currency_label: "银元", minor_units: 11};
fn quote(good: &str, demand: u64, available: u64) -> MarketRow<'_> {
    MarketRow { good, unit_price: Some(YUAN), demand, available, oldest_lot_days: Some(7) }
}
#[test] fn rejects_internal_snake_case_inside_chinese() { assert_eq!(ChineseText::new("持有 raw_cotton"), Err(Error::InternalText)); }
#[test] fn rejects_provenance_case_insensitively() { for key in ["Historical_Basis","SOURce","CITATION","Dev Note"] { assert_eq!(ChineseText::new(&format!("档案 {key}")), Err(Error::InternalText)); } }
#[test] fn rejects_editorial_in_multiline_or_masked_text() {
    for value in ["仅供参考", "模型\u{200b}估计", "待人工复核", "货物\n来源", "资料出处", "史料考据", "资料来源", "文献来源"] {
        assert_eq!(ChineseText::new(value), Err(Error::InternalText));
    }
}
#[test] fn only_renderable_localizations() { assert_eq!(ChineseText::new("UNKNOWN"), Err(Error::MissingLabel)); assert_eq!(ChineseText::new("  伦敦  ").unwrap().as_str(),"伦敦"); }
#[test] fn catalog_fails_on_unknown_or_duplicate_ids() {
    let mut rows = goods(); rows[0].0 = "invented";
    assert!(matches!(GoodCatalogue::new(&rows),Err(Error::UnknownGood)));
    rows[0] = rows[1];
    assert!(matches!(GoodCatalogue::new(&rows),Err(Error::UnknownGood)));
}
#[test] fn market_shortages_ranked_without_underflow() {
    let rows=goods(); let g=GoodCatalogue::new(&rows).unwrap();
    let v=market(&[quote("coal",5,8),quote("coal",9,1),quote("coal",8,3)],&g,false).unwrap();
    assert_eq!(v.iter().map(|x| x.unmet).collect::<Vec<_>>(),vec![8,5,0]);
    assert_eq!(v[0].good.as_str(),"煤");
    assert_eq!(v[0].oldest_lot_days,Some(7));
    assert_eq!(v[0].unit_price.as_ref().unwrap().minor_units,11);
}
#[test] fn market_filter_and_unknown_good() {
    let rows=goods(); let g=GoodCatalogue::new(&rows).unwrap();
    assert!(market(&[quote("coal",1,2)],&g,true).unwrap().is_empty());
    assert_eq!(market(&[quote("raw_rubber",1,0)],&g,true),Err(Error::UnknownGood));
}
#[test] fn population_filters_chinese_and_validates_totals() {
    let a=PopulationRow {region:"宁波",livelihood:"工匠",people:7,needs_unmet:6};
    let b=PopulationRow {region:"伦敦",livelihood:"工匠",people:8,needs_unmet:0};
    assert_eq!(population(&[a,b],None).unwrap()[0].region.as_str(),"伦敦");
    assert_eq!(population(&[a,b],Some("宁波")).unwrap().len(),1);
    assert_eq!(population(&[PopulationRow {needs_unmet:8,..a}],None),Err(Error::InvalidSnapshot));
}
#[test] fn bank_no_issuance_is_not_zero_coverage() {
    assert_eq!(bank("发行局","镑",10,0).unwrap().gold_coverage_bp,None);
    assert_eq!(bank("发行局","镑",0,10).unwrap().gold_coverage_bp,Some(0));
}
#[test] fn bank_coverage_exact_integer_without_overflow() {
    assert_eq!(bank("发行局","镑",2,3).unwrap().gold_coverage_bp,Some(6_666));
    assert_eq!(bank("发行局","镑",u64::MAX,1).unwrap().gold_coverage_bp,Some(u128::from(u64::MAX)*10_000));
}
#[test] fn flow_preserves_route_units_without_exposing_ids() {
    let rows=goods(); let g=GoodCatalogue::new(&rows).unwrap();
    let v=flow("煤商","宁波","上海","coal",u64::MAX,&g).unwrap();
    assert_eq!((v.good.as_str(),v.units),("煤",u64::MAX));
    assert_eq!(flow("煤商","港口 market_id","上海","coal",1,&g),Err(Error::InternalText));
}
#[test] fn contracts_rank_due_date_and_assets_separate_currencies() {
    let rows=goods(); let g=GoodCatalogue::new(&rows).unwrap();
    let a=contract("煤商","工场","coal",3,YUAN,4,&g).unwrap();
    let b=contract("煤商","工场","coal",2,YUAN,2,&g).unwrap();
    let v=organization("工场",&[YUAN,Money{currency_label:"英镑",minor_units:12}],vec![a,b]).unwrap();
    assert_eq!(v.assets.len(),2);
    assert_eq!(v.contracts[0].units,2);
    assert_eq!(v.contracts[1].unit_price.minor_units,11);
}
#[test] fn tech_private_rows_do_not_change_output() {
    let observed=TechFact::Observed{label:"目见新机"};
    assert_eq!(technology(&[observed]),technology(&[TechFact::Private,observed]));
}
#[test] fn invalid_trials_fail_closed_and_blueprints_localize() {
    let b=TechFact::Blueprint {label:"织机",holder:"工场"};
    assert!(matches!(&technology(&[b]).unwrap()[0],TechView::Blueprint{title,..} if title.as_str()=="织机"));
    let t=TechFact::Trial {label:"织机",workshop:"工场",complete_units:2,required_units:1};
    assert_eq!(technology(&[t]),Err(Error::InvalidSnapshot));
}
#[test] fn chronicle_order_filter_and_fail_closed() {
    let a=ChronicleRow {day:1,category:"工业",place:"上海",title:"新机问世",account:"车间开机"};
    let b=ChronicleRow {day:2,category:"政制",..a};
    assert_eq!(chronicle(&[a,b],None).unwrap()[0].day,2);
    assert_eq!(chronicle(&[a,b],Some("工业")).unwrap().len(),1);
    assert_eq!(chronicle(&[ChronicleRow{account:"仅供参考",..a}],Some("政制")),Err(Error::InternalText));
}
#[test] fn equal_rows_sort_deterministically_not_by_input_order() {
    let a=PopulationRow {region:"宁波",livelihood:"工匠",people:7,needs_unmet:0};
    let b=PopulationRow {region:"上海",..a};
    assert_eq!(population(&[a,b],None),population(&[b,a],None));
}
