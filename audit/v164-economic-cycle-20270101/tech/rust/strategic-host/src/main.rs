#![allow(dead_code,unused_imports,private_interfaces)]
mod market_party; mod formal_save;mod formal_clock;mod formal_ledger;mod formal_macro;
mod formal_population {pub mod households{pub(crate) const URBAN_HOUSEHOLD_SIZE:f64=4.7;}}
mod plant {
    #[derive(Clone)] pub struct Job { pub workers:u16, pub occupation_id:String, pub skill_id:Option<String> }
    #[derive(Clone)] pub struct Method {pub id:String,pub recipe:String,pub labor:Vec<Job>}
    impl Method {pub fn crew(&self)->i64{self.labor.iter().map(|j|i64::from(j.workers)).sum()}}
    #[derive(Clone)] pub struct IndustrialPlant {
        pub key:String,pub settlement_account:Option<String>,pub daily_capacity:i64,pub workers_per_batch:i64,
        pub recipe:String,pub method:Option<Box<Method>>,pub salin_transfer:Option<(i64,i64)>,
    }
    // Isolated ordinary mill fixture, not historical shared-crew/Salin special cases.
    impl IndustrialPlant {
        pub fn shifts_per_line(&self)->i64{1}
        pub fn salin_original_staff(&self)->bool{false}
        pub fn salin_expansion(&self)->Option<&Method>{None}
        pub fn salin_first_batches(&self)->i64{1}
        pub fn shared_crew(&self)->bool{false}
        pub fn crew_runs(&self,batches:i64)->i64{batches}
    }
    include!("plant_methods.rs");
}
mod formal_enterprise {pub use crate::plant::IndustrialPlant;}
mod formal_bootstrap {
 use std::{collections::{BTreeMap,BTreeSet},io};
 use crate::{plant::{IndustrialPlant,Method,Job},formal_ledger::{Ledger,Exception,producer_clearing::PlantInvoice},formal_clock::MINUTES_PER_DAY};
 pub mod market_party {pub use crate::market_party::*;}
 pub mod ai{pub(crate) const REVIEW_DAYS:i64=28;}
 #[derive(PartialEq,Clone,Copy)] enum EnterpriseStatus{Operating,Acquired,Administration}
 struct Site{status:EnterpriseStatus,operator:String,settlement_account:String,peak_capacity:i64}
 struct Case{acquirer:Option<String>,resolved_day:Option<i64>}
 #[derive(Default)] struct Credit{sites:BTreeMap<String,Site>,cases:BTreeMap<String,Case>}
 impl Credit{
pub(crate) fn active_operator<'a>(&'a self, mut operator: &'a str) -> Option<&'a str> {
        let mut seen = BTreeSet::new();
        while let Some(site) = self.sites.get(operator) {
            if !seen.insert(operator) { return None; }
            match site.status {
                EnterpriseStatus::Operating if site.operator == operator => return Some(operator),
                EnterpriseStatus::Acquired => operator = &site.operator,
                _ => return None,
            }
        }
        Some(operator)
    }
 }
 #[derive(Default)] struct Finance{private_credit:Credit}
 struct Org {firm:Option<String>,account:Option<String>}
 #[derive(Default)] struct Construction{removed:BTreeSet<String>}
 impl Construction{fn removed(&self,id:&str)->bool{self.removed.contains(id)}}
 struct Line{plant:IndustrialPlant,state:State}
 struct State{method:Option<String>}
 impl State{fn operating_id(&self)->Option<&str>{self.method.as_deref()}}
 #[derive(Default)] struct Enterprise{construction:Construction,lines:BTreeMap<String,Line>,industry_daily_batches:BTreeMap<String,i64>,industry_staffed_positions:BTreeMap<String,i64>}
 struct Clock(i64);impl Clock{fn current_day(&self)->i64{self.0}}
 struct Technology{last_closed_day:Option<u32>}
 struct InitialWorld{ledger:Ledger,clock:Clock,enterprises:Enterprise,finance:Finance,orgs:BTreeMap<String,Org>,technology_v2:Technology}
 impl InitialWorld{
  fn private_credit(&self)->&Credit{&self.finance.private_credit}
  fn organization(&self,id:&str)->Option<&Org>{self.orgs.get(id)}
  fn credit_center(&self,_p:&IndustrialPlant)->io::Result<String>{Ok("town".into())}
 }
 include!("principal_methods.rs");
 mod exchange{
  use super::*;
  #[cfg(baseline)] include!("before.rs");
  #[cfg(not(baseline))] include!("after.rs");
 }
 fn fixture(which:&str,dispute:bool)->io::Result<InitialWorld>{
    let key="mill";
    let p=IndustrialPlant{key:key.into(),settlement_account:None,daily_capacity:2,workers_per_batch:2,recipe:"flour_mill".into(),
        method:Some(Box::new(Method{id:"flour_mill".into(),recipe:"flour_mill".into(),labor:vec![Job{workers:1,occupation_id:"ordinary_worker".into(),skill_id:None},Job{workers:1,occupation_id:"skilled_worker".into(),skill_id:Some("engineering".into())}]})),salin_transfer:None};
    let mut ledger=Ledger::initialize_people([])?;
    ledger.open_firm("firm:mill","account:mill",100)?;
    ledger.open_firm("firm:sponsor","account:sponsor",100)?;
    ledger.ensure_market_seller("town")?;
    ledger.open_household_accounts("town",[0;5])?;
    ledger.transfer("fixture_float","account:sponsor",&Ledger::market_account_id("town"),100,0,"service_fee","site:mill")?;
    let minute=MINUTES_PER_DAY;
    for mode in which.split('+'){
      if mode=="wage" { ledger.fund_factory_shift("account:mill","firm:mill","site:mill","town",minute,0,5)?; continue }
      if mode=="none"{continue;}
      let mut settled=p.clone(); if mode!="short" {settled.set_settlement_account(p.account());}
      let reference=settled.production_payment_reference(minute);
      let site=if mode=="wrongsite" {"site:other".into()}else{p.site()};
      PlantInvoice{account:p.account(),site,reference:reference.clone(),surplus:10,premium:0}.pay(&mut ledger,"town",minute,10)?;
      if dispute{ledger.mark_exception(&reference,Exception::Dispute)?;}
    }
    let mut w=InitialWorld{ledger,clock:Clock(1),enterprises:Enterprise::default(),finance:Finance::default(),orgs:BTreeMap::new(),technology_v2:Technology{last_closed_day:Some(1)}};
    w.orgs.insert(p.organization(),Org{firm:Some(p.firm()),account:Some(p.account())});
    w.enterprises.lines.insert(p.firm(),Line{plant:p,state:State{method:Some("flour_mill".into())}});Ok(w)
 }
 pub fn run()->io::Result<()>{
    const O:&str="organization:mill"; const F:&str="firm:mill";
    let mut results=Vec::new();
    for (which,dispute,expect) in [("none",false,false),("short",false,true),("wage",false,true),("wrongsite",false,false),("short",true,false),("long",true,false),("short+long",false,true),("long",false,true)]{
        let mut w=fixture(which,dispute)?; let p=w.enterprises.lines[F].plant.clone();
        let cash=w.ledger.cash_conservation();
        assert!(w.last_production_close(O).is_none(),"no batch");
        w.enterprises.industry_daily_batches.insert(F.into(),1);
        assert!(w.last_production_close(O).is_none(),"no posts");
        w.enterprises.industry_staffed_positions.insert(F.into(),1);
        assert!(w.last_production_close(O).is_none(),"wrong completed posts");
        w.enterprises.industry_staffed_positions.insert(F.into(),2);
        let result=w.last_production_close(O);
        let paid=w.paid_commercial_shift_on(&p,1);
        assert_eq!(paid,which=="wage");
        assert_eq!(w.paid_trade_posts(&p,1),if which=="wage"{Some(([1,1],1))}else{None});
        // The retained batch count is authoritative even when both valid aliases exist.
        if result.is_some(){assert_eq!(result,Some((1,1)));}
        println!("mode={which} disputed={dispute} settled_posts={:?} close={result:?} paid_commercial={paid} cash_conservation={cash:?}",w.settled_industry_posts(F,1));
        w.clock=Clock(2);assert!(w.last_production_close(O).is_none(),"old day");
        assert_eq!(cash,w.ledger.cash_conservation());
        results.push((which,dispute,result.is_some(),expect));
    }
    for (which,dispute,actual,wanted) in results{assert_eq!(actual,wanted,"{which} disputed={dispute}: actual same-day shift evidence");}
    Ok(())
 }
}
fn main(){formal_bootstrap::run().unwrap();}
