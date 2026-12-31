#![allow(dead_code,unused_imports)]
mod calendar; mod formal_clock; mod formal_save; mod formal_bootstrap; mod formal_macro; mod formal_population; mod formal_ledger; mod tech_v2; mod tech_pm;
use formal_clock::{GameClock,MINUTES_PER_DAY};
use formal_ledger::Ledger;
use tech_pm::{catalog,FacilityPmState,LocalTerms,DailyAccount,OldMethodClose,RetrofitResources};
use std::io;
use serde_json::{json,Value};
fn ledger(cash:i64)->Ledger { let mut l=Ledger::initialize_people([]).unwrap();l.open_firm("firm:mill","account:mill",cash).unwrap();l.open_firm("firm:builder","account:builder",10).unwrap();l }
fn main()->io::Result<()> {
 let c=catalog(); let mut result=vec![];
 for target in ["oil_refinery.cracking","chemical_works.haber"] {
  let m=c.method(target)?;
  let mut date=GameClock::default(); while date.current_date().year<i64::from(m.available_from){date.advance_minutes(MINUTES_PER_DAY)?;}
  let terms=LocalTerms{unit_centimes:&|_|Some(1),hourly_wage_milli:&|_,_|Some(1),available_electricity_milli:u64::MAX};
  let mut site=FacilityPmState::from_legacy(c,"fixture-site",&m.recipe)?;
  let decision=|s:&FacilityPmState,d:GameClock,k:&dyn Fn(&str)->bool|c.evaluate_supplied(s,d,k,&terms,1000,|row|(row.id==target||row.id==m.recipe).then_some(1),|row|Ok(DailyAccount{revenue_milli:if row.id==target {10_000_000_000} else {0},..Default::default()}));
  let opening=GameClock::default();let old=decision(&site,opening,&|_|true)?; assert_eq!(old.recommended_id(),m.recipe);
  let locked=decision(&site,date,&|_|false)?; assert_eq!(locked.recommended_id(),m.recipe);
  let p=decision(&site,date,&|_|true)?;assert_eq!(p.recommended_id(),target);
  let close=|d:GameClock|OldMethodClose{site_key:"fixture-site",method_id:&m.recipe,through_minute:d.snapshot().total_minutes,open_batches:0,reserved_input_milli:0,undelivered_output_milli:0,unpaid_centimes:0};
  let fee=i64::from(m.retrofit_centimes);let needed=i64::from(m.equipment_milli["machinery"]);
  let mut checks=vec![];
  for (label,d,plan,known,cash,mut stock) in [("future_even_all_knowledge",opening,&old,true,fee,needed),("date_but_no_knowledge",date,&p,false,fee,needed),("missing_equipment",date,&p,true,fee,needed-1),("missing_cash",date,&p,true,fee-1,needed)] {
   let mut money=ledger(cash);let prev=money.snapshot();let stock_before=stock;
   let err=site.begin_retrofit(c,target,plan,d,|_|known,close(d),RetrofitResources{ledger:&mut money,payer:"account:mill",contractor:"account:builder",free_machinery_milli:&mut stock}).unwrap_err();
   assert_eq!(money.snapshot(),prev);assert_eq!(stock,stock_before);assert_eq!(site.operating_id(),Some(m.recipe.as_str()));
   checks.push(json!({"case":label,"error":err.to_string(),"cash_unchanged":true,"equipment_unchanged":true,"operating":site.operating_id()}));
  }
  let mut money=ledger(fee);let mut eq=needed;
  site.begin_retrofit(c,target,&p,date,|_|true,close(date),RetrofitResources{ledger:&mut money,payer:"account:mill",contractor:"account:builder",free_machinery_milli:&mut eq})?;
  assert_eq!(eq,0);assert_eq!(money.default_account("firm:mill").unwrap().cash,0);assert_eq!(money.cash_difference_centimes(),0);assert!(site.operating_id().is_none());
  let active=serde_json::to_value(&site)?;let active2=FacilityPmState::restore(c,serde_json::from_value(active.clone())?,&money,date)?;assert_eq!(active2,site);
  let unpaid=ledger(fee);let err=FacilityPmState::restore(c,serde_json::from_value(active.clone())?,&unpaid,date).unwrap_err();
  checks.push(json!({"case":"active_save_missing_payment","error":err.to_string()}));
  let mut end=date;end.advance_minutes(i64::from(m.retrofit_days)*MINUTES_PER_DAY-1)?;site.advance(c,end,|_|true)?;assert!(site.operating_id().is_none());end.advance_minutes(1)?;
  assert!(site.advance(c,end,|_|false).is_err());assert!(site.operating_id().is_none());
  site.advance(c,end,|_|true)?;assert_eq!(site.operating_id(),Some(target));
  let complete=serde_json::to_value(&site)?;let loaded=FacilityPmState::restore(c,serde_json::from_value(complete.clone())?,&money,end)?;assert_eq!(site,loaded);
  let mut forged=complete.clone();forged.as_object_mut().unwrap().remove("completed");
  let err=FacilityPmState::restore(c,serde_json::from_value(forged)?,&money,end).unwrap_err();checks.push(json!({"case":"completed_save_missing_contract","error":err.to_string()}));
  let forged=json!({"key":"fixture-site","current_id":target,"as_of_minute":0});let err=FacilityPmState::restore(c,serde_json::from_value(forged)?,&money,opening).unwrap_err();checks.push(json!({"case":"opening_illegal_future_installed","error":err.to_string()}));
  result.push(json!({"target":target,"date":date.current_date(),"date_before_recommendation":old.recommended_id(),"date_no_knowledge_recommendation":locked.recommended_id(),"date_knowledge_recommendation":p.recommended_id(),"conversion_fee_centimes":fee,"equipment_milli":needed,"commission_days":m.retrofit_days,"cash_conservation_difference":money.cash_difference_centimes().to_string(),"valid_active_restore":true,"missing_completion_knowledge_blocks":true,"valid_completed_restore":true,"checks":checks}));
 }
 for base in ["cotton_mill","oil_refinery"]{let s=FacilityPmState::from_legacy(c,"legacy-site",base)?; let restored=FacilityPmState::restore(c,serde_json::from_value(serde_json::to_value(&s)?)?,&ledger(0),GameClock::default())?;assert_eq!(restored.operating_id(),Some(base)); result.push(json!({"case":"legal_legacy_registration_restore","base":base,"operating":restored.operating_id(),"opening_knowledge_not_added":true}));}
 println!("{}",serde_json::to_string_pretty(&result)?);Ok(())
}
