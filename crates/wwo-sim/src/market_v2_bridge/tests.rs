use super::*;
use std::collections::BTreeSet;
const HOME:&str="lk_colombo";
const FAR:&str="sg_singapore";
fn month(m:u8)->upkeep::Month{upkeep::Month::from_calendar(1900,m).unwrap()}
fn coke()->Lot{Lot::Contract{buyer:"furnace".into(),good:"coke".into()}}
fn rubber()->Lot{Lot::Maritime{port:HOME.into(),buyer:"mechanics".into(),good:"natural_rubber".into()}}
fn voyage()->sea::Round{
    let order=|seller:&str,buyer:&str,good:&str,units,purchase_price,delivered_price|sea::Order{
        seller:seller.into(),buyer:buyer.into(),good:good.into(),units,slots_per_unit:1,
        forecast_lost_units:0,purchase_price,delivered_price};
    sea::Round{id:"round".into(),vessel:"vessel".into(),destination:FAR.into(),
        outbound:vec![order("works","customer","steel",10,100,100)],
        backhaul:vec![order("growers","mechanics","natural_rubber",20,100,400)]}
}
fn fixture(stock:u64)->MarketV2Bridge{
    let mut u=upkeep::State::new(month(1),upkeep::Ledger{
        cash:BTreeMap::from([("plant".into(),2000),("shop".into(),0)]),
        supply:BTreeMap::from([("town".into(),upkeep::INPUT_IDS.into_iter().map(|g|
            (g.into(),upkeep::Listing{seller:"shop".into(),unit_price:2,available:500})).collect())]),
        consumed:BTreeMap::new()}).unwrap();
    u.register("plant",upkeep::Asset::new(upkeep::AssetKind::Factory,"plant","town",1000).unwrap()).unwrap();
    let book=|cash,items|org::OrganizationBooks::from_balances(
        BTreeMap::from([("silver".into(),cash),("gold".into(),10)]),items,100).unwrap();
    let mut o=org::OrganizationMarketBridge::new(0,BTreeMap::from([
        ("coker".into(),book(0,BTreeMap::from([("coke".into(),stock)]))),
        ("furnace".into(),book(999,BTreeMap::new())),
        ("carrier".into(),book(0,BTreeMap::new())),
    ])).unwrap();
    o.register_asset(org::LogisticsAsset{id:"rail".into(),owner:"carrier".into(),kind:org::AssetKind::Railway}).unwrap();
    let terms=org::SupplyContract{id:"supply".into(),seller:"coker".into(),buyer:"furnace".into(),commodity:"coke".into(),currency:"silver".into(),
        units:30,unit_price:1,period_days:30,first_due:1,late_penalty:2,credit_penalty:3};
    o.sign_supply(terms.clone(), &[org::ContractAssent{organization:"coker".into(),terms:terms.clone()},org::ContractAssent{organization:"furnace".into(),terms}]).unwrap();
    let s=sea::State::new(0,
        [("shipowner",10000),("works",0),("customer",60000),("growers",0),("mechanics",60000),("port",0)].into_iter().map(|(k,v)|(k.into(),v)).collect(),
        BTreeMap::from([
            (HOME.into(), BTreeMap::from([("works".into(), BTreeMap::from([("steel".into(),100)]))])),
            (FAR.into(), BTreeMap::from([("growers".into(), BTreeMap::from([("natural_rubber".into(),100)]))])),
        ]),
        [HOME,FAR].into_iter().map(|p|(p.into(),sea::Port{operator:"port".into(),fee_per_slot:2,handling_minutes:30})).collect(),
        BTreeMap::from([("vessel".into(),sea::Vessel{owner:"shipowner".into(),home:HOME.into(),slots:60,
            decikm_per_hour:260,operating_payee:"port".into(),cost_per_sailing_hour:1,turnaround_minutes:120})])).unwrap();
    let p=policy::Bridge::new(policy::Opening{
        accounts:BTreeMap::from([("budget".into(),policy::Account{cash:30,stock:BTreeMap::new()}),
            ("vendor".into(),policy::Account{cash:0,stock:BTreeMap::from([("bread".into(),20)])})]),
        budget_holders:BTreeSet::from(["budget".into()]), requisition_authorities:BTreeSet::from(["budget".into()])}).unwrap();
    MarketV2Bridge::new(u,o,s,p,["silver".into(),"gold".into(),"silver".into()]).unwrap()
}
fn terms()->policy::Terms{policy::Terms{buyer:"budget".into(),seller:"vendor".into(),good:"bread".into(),requested:2,unit_price:3}}
fn fee(id:&str,amount:u64,day:u32)->org::ServiceFeeVoucher{org::ServiceFeeVoucher{id:id.into(),service:id.into(),asset:"rail".into(),kind:org::LogisticsFeeKind::Freight,
    payer:"furnace".into(),provider:"carrier".into(),currency:"silver".into(),amount,incurred_on:day}}
fn plan(day:u32)->DayOrder{
    let maintenance=match day{1=>Some(month(1)),32=>Some(month(2)),60=>Some(month(3)),_=>None};
    let voyages=if day==1{vec![voyage()]}else{vec![]};
    let services=if [1,31,61].contains(&day){vec![fee(&format!("fee-{day}"),4,day)]}else{vec![]};
    let mut industry=vec![IndustryOrder{id:"furnace".into(),inputs:vec![(coke(),1)]}];
    if day<=30 {industry.push(IndustryOrder{id:"mechanics".into(),inputs:vec![(rubber(),1)]});}
    DayOrder{maintenance,voyages,services,industry,..Default::default()}
}
#[derive(Default,Debug,PartialEq,Eq)]
struct Metrics{steel:u64,coke:u64,rubber:u64,heat:u64,mechanics:u64,fees:u64,mechanics_first:u32}
fn run(s:&mut MarketV2Bridge,lo:u32,hi:u32,m:&mut Metrics){
    let total=s.totals().unwrap();
    for day in lo..=hi{
        let r=s.step(day,plan(day)).unwrap();
        assert_eq!(s.totals().unwrap(),total,"day {day}");
        if let Some(upkeep::MonthlyResult::Settled(assets))=r.maintenance{m.steel+=assets["plant"].purchases["steel"].units;}
        for v in r.supply{if let org::SupplyOutcome::Delivered{units,..}=v.outcome{m.coke+=units;}}
        for v in r.arrivals{m.rubber+=v.delivered.get("natural_rubber").copied().unwrap_or(0);}
        m.fees+=r.fees.iter().map(|x|x.voucher.amount).sum::<u64>();
        for id in r.industrial_runs{if id=="furnace"{m.heat+=1}else{
            m.mechanics+=1;if m.mechanics_first==0{m.mechanics_first=day;}
        }}
    }
}
#[test]
fn ninety_days_closed_loop_and_metrics(){
    let mut s=fixture(90); let mut m=Metrics::default(); run(&mut s,1,90,&mut m);
    eprintln!("{m:?}");
    assert_eq!((m.steel,m.coke,m.rubber,m.heat,m.fees),(60,90,20,90,12));
    assert!(m.mechanics>0 && m.mechanics_first>1);
    assert_eq!(s.available(&coke()).unwrap(),0);
    assert_eq!(s.available(&rubber()).unwrap(),20-m.mechanics);
}
#[test]
fn forty_five_plus_forty_five_matches_every_day(){
    let mut a=fixture(90);let mut m=Metrics::default();run(&mut a,1,45,&mut m);
    let mid=a.save().unwrap();let mut b=MarketV2Bridge::restore(&mid).unwrap();
    assert_eq!(b.save().unwrap(),mid);
    for day in 46..=90{
        a.step(day,plan(day)).unwrap();b.step(day,plan(day)).unwrap();
        assert_eq!(a.save().unwrap(),b.save().unwrap(),"day {day}");
    }
}
#[test]
fn closure_blocks_booking_not_cash(){
    let mut a=fixture(90);let mut x=plan(1);x.policy.push(("closed".into(),policy::Command::SetEdge{edge:edge_id(HOME,FAR),status:policy::EdgeStatus::Closed}));
    let before=a.totals().unwrap();let r=a.step(1,x).unwrap();
    assert_eq!(r.blocked_voyages,["round"]);assert!(r.booked.is_empty());
    assert_eq!(a.totals().unwrap(),before);
    let r=a.step(2,DayOrder{voyages:vec![voyage()],policy:vec![("reopened".into(),policy::Command::SetEdge{edge:edge_id(HOME,FAR),status:policy::EdgeStatus::Open})],..Default::default()}).unwrap();
    assert_eq!(r.booked.len(),1);
}
#[test]
fn supply_default_is_visible_and_halts_heat(){
    let r=fixture(0).step(1,plan(1)).unwrap();
    assert!(matches!(r.supply[0].outcome,org::SupplyOutcome::Default{seller_short:true,..}));
    assert!(r.short_industry.contains(&"furnace".into()));
}
#[test]
fn fee_credits_actual_provider(){
    let mut a=fixture(90);
    let r=a.step(1,plan(1)).unwrap();
    assert_eq!(r.fees[0].voucher.provider,"carrier");
    let o=org::OrganizationMarketBridge::restore(&a.snapshot.org).unwrap();
    assert_eq!(o.books("carrier").unwrap().cash("silver"),4);
}
#[test]
fn fee_cannot_overdraw_or_partially_close_day(){
    let mut a=fixture(90);let before=a.save().unwrap();let mut x=plan(1);
    x.services.push(fee("too-much",9999,1));
    assert!(matches!(a.step(1,x),Err(Error::Contract(_))));
    assert_eq!(a.save().unwrap(),before);
}
#[test]
fn purchases_and_wartime_claim_are_distinct_from_cash(){
    let mut a=fixture(90);let before=a.totals().unwrap();
    let p=vec![("buy".into(),policy::Command::Purchase{terms:terms(),budget:4}),
        ("war".into(),policy::Command::Wartime{active:true,caps:BTreeMap::from([("bread".into(),3)])}),
        ("claim".into(),policy::Command::Requisition{terms:terms()})];
    let r=a.step(1,DayOrder{policy:p,..Default::default()}).unwrap();
    assert!(matches!(r.policy[0],policy::Receipt::Transfer{units:1,paid:3,debt:0,..}));
    assert!(matches!(r.policy[2],policy::Receipt::Transfer{units:2,paid:0,debt:6,..}));
    assert_eq!(a.totals().unwrap(),before);
}
#[test]
fn rejected_day_does_not_replay(){
    let mut s=fixture(90);assert!(matches!(s.step(2,plan(2)),Err(Error::Day)));
    s.step(1,plan(1)).unwrap();let before=s.save().unwrap();
    assert!(matches!(s.step(1,plan(1)),Err(Error::Day)));assert_eq!(s.save().unwrap(),before);
}
#[test]
fn duplicate_input_lines_cannot_overdraw(){
    let mut a=fixture(90);
    let r=a.step(1,DayOrder{industry:vec![IndustryOrder{id:"heat".into(),inputs:vec![(coke(),20),(coke(),20)]}],..Default::default()}).unwrap();
    assert_eq!(r.short_industry,["heat"]);assert_eq!(a.available(&coke()).unwrap(),30);
}
#[test]
fn edited_anchor_is_rejected(){
    let a=fixture(90);let mut b=a.snapshot.clone();b.anchor.cash.insert("silver".into(),0);
    assert!(matches!(MarketV2Bridge::restore(&serde_json::to_vec(&b).unwrap()),Err(Error::Archive)));
}
