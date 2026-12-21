use super::*;
use crate::{formal_macro::{IndustrialRun,ShiftCapacity},tech_pm::DailyAccount};

#[test]
fn batch2_actual_shifts_withhold_each_missing_input_and_book_accurate_bills() -> io::Result<()> {
    for (target,key) in [
        ("coal_mine.steam_drainage","machinery"),
        ("chemical_works.phosphate_acidulation","phosphate_guano"),
        ("chemical_works.solvay","salt"),
        ("freight_network.marine_triple","coal"),
    ] {
        let (_,mut w)=funded()?;
        let target_method=catalog().method(target)?;
        let base=w.industrial_plants().map(|(p,_)|p)
            .find(|p|p.recipe==target_method.recipe && p.batch_scale()==1 &&
                crate::tech_pm::industrial::site_allows(p.site().trim_start_matches("site:"),target))
            .expect("representative registered plant").clone();
        let center=w.credit_center(&base).unwrap_or_else(|_|w.macro_economy.markets()[&base.polity].id.clone());
        let market=w.macro_economy.markets()[&base.polity].id.clone();
        let c=catalog();
        let mut now=crate::formal_clock::GameClock::default();
        let mut state=FacilityPmState::from_legacy(c,&base.site(),&base.recipe)?;
        let terms=LocalTerms{unit_centimes:&|_|Some(1),hourly_wage_milli:&|_,_|Some(1),available_electricity_milli:0};
        let quote=|m:&ProductionMethod| (m.id==base.recipe || m.id==target).then_some(1);
        let account=|m:&ProductionMethod|Ok(DailyAccount{revenue_milli:if m.id==target{10_000_000}else{0},..Default::default()});
        let decision=c.evaluate_supplied(&state,now,|_|true,&terms,365,quote,account)?;
        assert_eq!(decision.recommended_id(),target);
        let wallet=w.ledger.default_account(INVESTOR).unwrap().account_id.to_owned();
        w.ledger.transfer("test:industrial:working",&wallet,&base.account(),100_000,0,"capital_equipment",&base.firm())?;
        w.ledger.buy_from_market(INVESTOR,&market,"test:industrial:funded",250_000,0)?;
        let paid=w.ledger.cash_conservation();
        let mut eq=i64::from(target_method.equipment_milli["machinery"]);
        let site=base.site();
        let close=OldMethodClose{site_key:&site, method_id:&base.recipe, through_minute:0, open_batches:0,reserved_input_milli:0,undelivered_output_milli:0,unpaid_centimes:0};
        state.begin_funded(c,target,&decision,now,|_|true,close,RetrofitResources{
            ledger:&mut w.ledger,payer:&base.account(),contractor:&Ledger::market_account_id(&market),
            free_machinery_milli:&mut eq},1,1,500)?;
        assert_eq!(eq,0); assert!(state.operating_id().is_none());
        now.advance_minutes(i64::from(target_method.retrofit_days)*MINUTES_PER_DAY)?;
        state.advance(c,now,|_|true)?;
        let plant=Line::project(&base,&state)?;
        assert_eq!(plant.method.as_ref().unwrap().id,target);
        for (good,qty) in &plant.inputs {
            w.macro_economy.set_test_local_inventory(&center,good,*qty as f64/1000.+1.);
            w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
        }
        let output=&target_method.primary_output;
        if !plant.inputs.contains_key(output){w.macro_economy.set_test_local_inventory(&center,output,0.);}
        w.macro_economy.set_test_local_inventory(&center,key,0.);
        let shelf=w.macro_economy.local.get_mut(&center).unwrap();
        shelf.goods.get_mut(output).unwrap().set_price(500.);
        shelf.producer_cash=1_000_000.; shelf.set_test_factory_order(output,500.);
        let shift=||ShiftCapacity{batches:1,crew:plant.workers_per_batch,labor_batches:1,blocked_by:None};
        let minute=now.snapshot().total_minutes+1;
        let run=|w:&mut InitialWorld|w.macro_economy.process_industrial_materials_with_wages(
            &plant,&center,shift(),10_000,true,None,None,&mut w.ledger,minute,None);
        match run(&mut w)? {
           IndustrialRun::Stopped(StopReason::MissingMaterials,Some(q))=>assert!(q.missing_materials.iter().any(|x|x.good==key)),
           IndustrialRun::Stopped(r,q)=>panic!("{target}: {r:?} {q:?}"),
           _=>panic!("{target}: missing material ran"),
        }
        let needed=plant.inputs[key] as f64/1000.;
        w.macro_economy.set_test_local_inventory(&center,key,needed+1.);
        match run(&mut w)? {
           IndustrialRun::Produced(1)=>{},
           IndustrialRun::Stopped(r,q)=>panic!("{target}: {r:?} {q:?}"),
           _=>panic!("unexpected batch count"),
        }
        assert!((w.macro_economy.local[&center].goods[key].inventory-1.).abs()<=1e-12);
        assert_eq!(w.ledger.cash_conservation(),paid);
    } Ok(())
}
