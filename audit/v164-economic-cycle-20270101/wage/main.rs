#![allow(dead_code,unused_imports,private_interfaces)]
mod market_party; mod formal_save;mod formal_clock;mod formal_ledger;mod formal_macro;
mod formal_bootstrap {pub mod market_party {pub use crate::market_party::*;}pub mod ai{pub(crate) const REVIEW_DAYS:i64=28;}}
mod formal_population {pub mod households{pub(crate) const URBAN_HOUSEHOLD_SIZE:f64=4.7;}}
mod formal_household {pub mod demand;}
use formal_macro::{ClassAccount,LocalMarket,MacroEconomy};
use formal_ledger::Ledger;
use formal_household::demand::{self,Account,Good};
const C:&str="town";
fn checkout(cash:u64,earned:u64)->(u64,u64,u64,u64) {
 let goods=[("bread",100),("soap",100)].map(|(id,price)|Good{tier:demand::tier(id).unwrap(),staple:id=="bread",price,reference_price:price});
 let baskets=std::array::from_fn(|i|if i==0{vec![1000,20000]}else{vec![0,0]});
 let mut budgets=[Account::default();5];budgets[0]=Account{cash,income:earned,spending:0};
 let mut stock=[1000,20000];let bought=demand::settle(&goods,&baskets,&mut stock,&mut budgets);
 assert_eq!(bought.by_class[0][0]+stock[0],1000);assert_eq!(bought.by_class[1][0]+stock[1],20000);assert_eq!(budgets[0].cash+budgets[0].spending,cash);
 (bought.by_class[0][0],bought.by_class[1][0],budgets[0].spending,budgets[0].cash)
}
fn run(fixed:bool)->(u64,u64,u64,u64){
 let mut book=Ledger::initialize_people([]).unwrap();
 book.open_firm("firm:mill","account:mill",500).unwrap();book.open_household_accounts(C,[25,0,0,0,0]).unwrap();
 let account=|n|format!("account:cohort:producers:{C}:{n}");
 book.transfer("early","account:mill",&account(0),25,1440,"wage","buy").unwrap();
 let cursor=book.household_income_cursor();let mut econ=MacroEconomy{local:[(C.to_string(),LocalMarket{class_accounts:Some([Default::default();5]),income:0.,household_cash:50.})].into()};
 econ.local.get_mut(C).unwrap().class_accounts.as_mut().unwrap()[0].cash=50.;
 for (id,k,amt,cl) in [("oil-unload:7:wage","wage",160,0),("school","wage",50,2),("distribution","dividend",30,3),("nonpay","goods",10,0)]{
 book.transfer(id,"account:mill",&account(cl),amt,1440,k,"station:1").unwrap();}
 let node=econ.local.get_mut(C).unwrap();
 if fixed{node.mirror_after_retail(2,50).unwrap();econ.finish_late_payroll(&book,cursor,1440).unwrap();}
 else{let a=&mut node.class_accounts.as_mut().unwrap()[2];a.cash+=50.;a.closing_income=Some(50);node.household_cash+=50.;}
 let node=econ.local.get(C).unwrap();
 let classes=node.class_accounts.unwrap();let carried:Vec<_>=classes.iter().map(|a|a.closing_income.unwrap_or(0)).collect();
 assert_eq!(carried,if fixed{vec![160,0,50,30,0]}else{vec![0,0,50,0,0]});
 assert_eq!(classes[2].cash,50.);
 let snapshot=book.snapshot();let mut restored=Ledger::restore(&snapshot,true).unwrap();assert_eq!(snapshot,restored.snapshot());
 let mut node:LocalMarket=serde_json::from_slice(&serde_json::to_vec(node).unwrap()).unwrap();
 let wallets=restored.household_wallets(C,2880).unwrap();let ac=node.class_accounts.as_mut().unwrap();
 for c in 0..5{formal_macro::next(&mut ac[c],&restored,C,2880,c,[0.;5],0.);}
 assert_eq!(ac[2].income,50.);assert_eq!(ac[0].cash,220.);let earned=ac[0].income as u64;
 let basket=checkout(wallets[0].available as u64,earned);
 let before=restored.cash_conservation();
 restored.pay_household_orders(market_party::LocalPopulation{center:C},"market:town",2880,[basket.2 as i64,0,0,0,0]).unwrap();
 assert_eq!(restored.household_wallets(C,2880).unwrap()[0].cash as u64,basket.3);
 assert!(restored.pay_household_orders(market_party::LocalPopulation{center:C},"market:town",2880,[basket.2 as i64,0,0,0,0]).is_err());
 for c in 0..5{formal_macro::next(&mut ac[c],&restored,C,4320,c,[0.;5],0.);assert_eq!(ac[c].income,0.);}
 let end=restored.cash_conservation();assert_eq!(before,end);assert_eq!(end.0,end.1);
 println!("mode={} real_account_cash=220 late_payroll_carry={:?} next_manual_income={} actual_scenario_cash={} ledger_retail_paid={} ledger_cash_remaining={} bread_milli={} soap_milli={} following_income=0 education_cash_once={} ledger_snapshot_restored=identical",if fixed{"candidate"}else{"baseline"},carried,earned,end.0,basket.2,basket.3,basket.0,basket.1,ac[2].cash);
 basket
}
fn main(){let before=run(false);let after=run(true);assert_eq!((before.0,after.0),(1000,1000));assert!(after.1>before.1&&after.2>before.2);}
