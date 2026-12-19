use super::*;

fn setup(buyer: u64, acceptor: u64, reserve: u64, floor: u64, seller: u64) -> Ledger {
    let entry = |bank, cash, floor, stock| Account {
        bank, credit: 90, cash: BTreeMap::from([("silver".into(), cash), ("gold".into(), 7)]),
        reserve_floor: if bank { BTreeMap::from([("silver".into(), floor)]) } else { BTreeMap::new() },
        goods: BTreeMap::from([("coke".into(), stock)]),
    };
    Ledger::new(BTreeMap::from([
        ("buyer".into(), entry(false,buyer,0,0)), ("seller".into(),entry(false,seller,0,20)),
        ("acceptor".into(),entry(false,acceptor,0,0)), ("bank".into(),entry(true,reserve,floor,0)),
    ])).unwrap()
}
fn order(day: u32, receipt: &str, instruction: Instruction) -> Order {
    Order { day, receipt: receipt.into(), instruction }
}
fn terms(term_days: u32) -> Issue {
    Issue { id:"bill".into(), buyer:"buyer".into(), acceptor:"acceptor".into(), seller:"seller".into(),
        currency:"silver".into(), good:"coke".into(), units:10, face:1_200, term_days }
}
fn basic() -> Ledger { setup(500,1_200,3_000,500,0) }
fn issue(l: &mut Ledger) { l.apply(order(1,"i",Instruction::Issue(terms(30)))).unwrap(); }
fn discount(l: &mut Ledger) -> Result<Outcome,Error> {
    l.apply(order(1,"d",Instruction::Discount {bill:"bill".into(),holder:"seller".into(),bank:"bank".into(),annual_bp:1_000}))
}
fn mature(l: &mut Ledger, day:u32, id:&str) -> Result<Outcome,Error> {
    l.apply(order(day,id,Instruction::Settle {bill:"bill".into()}))
}
fn silver(l:&Ledger,id:&str)->u64 { cash(l.account(id).unwrap(),"silver") }
#[test] fn each_supported_term() {
    for n in [30,60,90] { let mut l=basic(); assert_eq!(l.apply(order(1,"1",Instruction::Issue(terms(n)))),Ok(Outcome::Issued {due:1+n})); }
}
#[test] fn invalid_term_atomic() { let mut l=basic();let b=l.clone();assert_eq!(l.apply(order(1,"1",Instruction::Issue(terms(31)))),Err(Error::BadTerm));assert_eq!(l,b); }
#[test] fn accepts_zero_cash_buyer_and_moves_goods_not_cash() {
    let mut l=setup(0,1_200,3_000,500,0);issue(&mut l);
    assert_eq!(l.account("buyer").unwrap().goods["coke"],10);assert_eq!(l.account("seller").unwrap().goods["coke"],10);assert_eq!(silver(&l,"buyer"),0);
}
#[test] fn unknown_good_rejected() {let mut l=basic();let mut t=terms(30);t.good="fake_good".into();assert_eq!(l.apply(order(1,"i",Instruction::Issue(t))),Err(Error::BadInput));}
#[test] fn low_credit_rejected() {let mut l=basic();l.accounts.get_mut("buyer").unwrap().credit=59;assert_eq!(l.apply(order(1,"i",Instruction::Issue(terms(30)))),Err(Error::LowCredit));}
#[test] fn missing_stock_atomic(){let mut l=basic();let mut t=terms(30);t.units=21;let b=l.clone();assert_eq!(l.apply(order(1,"i",Instruction::Issue(t))),Err(Error::InsufficientStock));assert_eq!(l,b);}
#[test] fn funded_discount_transfers_exact_minor_units(){let mut l=basic();issue(&mut l);assert_eq!(discount(&mut l),Ok(Outcome::Discounted {proceeds:1190,discount:10}));assert_eq!(silver(&l,"bank"),1810);assert_eq!(silver(&l,"seller"),1190);}
#[test] fn reserve_floor_blocks_discount_atomically(){let mut l=setup(0,1200,1689,500,0);issue(&mut l);let b=l.clone();assert_eq!(discount(&mut l),Err(Error::InsufficientReserves));assert_eq!(l,b);}
#[test] fn wrong_currency_cannot_fund_discount(){let mut l=setup(0,0,0,0,0);l.accounts.get_mut("bank").unwrap().cash.insert("gold".into(),u64::MAX);issue(&mut l);assert_eq!(discount(&mut l),Err(Error::InsufficientReserves));}
#[test] fn no_early_or_retroactive_settlement(){let mut l=basic();issue(&mut l);assert_eq!(mature(&mut l,30,"s"),Err(Error::NotDue));assert_eq!(mature(&mut l,0,"s"),Err(Error::BadDay));}
#[test] fn bank_receives_face_at_maturity(){let mut l=basic();issue(&mut l);discount(&mut l).unwrap();assert_eq!(mature(&mut l,31,"s"),Ok(Outcome::Settled {payments:vec![("acceptor".into(),1200)],dishonored:false,claim:None}));assert_eq!(silver(&l,"bank"),3010);}
#[test] fn recourse_in_order_and_no_double_collection(){
    let mut l=setup(500,9,3000,500,0);issue(&mut l);discount(&mut l).unwrap();
    assert_eq!(mature(&mut l,31,"s"),Ok(Outcome::Settled {payments:vec![("acceptor".into(),9),("seller".into(),1190),("buyer".into(),1)],dishonored:true,claim:None}));
    assert_eq!(l.account("acceptor").unwrap().credit,70);assert_eq!(mature(&mut l,31,"s"),Err(Error::Replay));assert_eq!(mature(&mut l,31,"new"),Err(Error::BadState));
}
#[test] fn unpaid_remainder_and_credit_record(){
    let mut l=setup(20,50,3000,500,0);issue(&mut l);
    assert_eq!(mature(&mut l,31,"s"),Ok(Outcome::Settled { payments:vec![("acceptor".into(),50),("buyer".into(),20)],dishonored:true,claim:Some(Claim{obligor:"acceptor".into(),amount:1130,currency:"silver".into()})}));
    assert_eq!(silver(&l,"seller"),70);assert_eq!(l.account("buyer").unwrap().credit,70);
}
#[test] fn deterministic_reload_and_future_cash_conservation(){
    let mut l=basic();issue(&mut l);discount(&mut l).unwrap();let bytes=l.save().unwrap();let mut r=Ledger::restore(&bytes).unwrap();assert_eq!(r,l);assert_eq!(r.save().unwrap(),bytes);
    assert_eq!(mature(&mut r,31,"s"),mature(&mut l,31,"s"));assert_eq!(r.save().unwrap(),l.save().unwrap());
    assert_eq!(l.accounts.values().map(|a| cash(a,"silver")).sum::<u64>(),4700);
    assert_eq!(l.accounts.values().map(|a| cash(a,"gold")).sum::<u64>(),28);
    assert_eq!(l.accounts.values().map(|a| a.goods["coke"]).sum::<u64>(),20);
}
#[test] fn rejects_tampered_version_and_noncanonical_bytes(){
    let mut l=basic();issue(&mut l);let mut bytes=l.save().unwrap();bytes.push(b' ');assert_eq!(Ledger::restore(&bytes),Err(Error::BadSave));
    let mut value:serde_json::Value=serde_json::from_slice(&bytes).unwrap();value["version"]=2.into();
    assert_eq!(Ledger::restore(&serde_json::to_vec(&value).unwrap()),Err(Error::BadSave));
}
#[test] fn cash_overflow_rolls_back_discount(){
    let mut l=setup(0,1200,3000,500,u64::MAX);issue(&mut l);let b=l.clone();assert_eq!(discount(&mut l),Err(Error::Overflow));assert_eq!(l,b);
}
