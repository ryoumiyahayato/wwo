//! A sealed fitting never enters the commodity store. The furnace, haul,
//! unloading and fitting are separate paid operations on the same serial.
use super::*;
use crate::{formal_ledger::TRANSPORT_ACCOUNT,
    org_core::parliament::{Bill,is_veto},transport::{ModeSet,TransportMode,operations::{Plan,Traffic}}};
#[path="delivery.rs"]
mod delivery;
#[path="yard_records.rs"]
mod records;
#[path="engines.rs"]
mod engines;
#[path="experience.rs"]
mod experience;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Yard {
    buys:BTreeMap<String,Consent>,
    sales:BTreeMap<String,Consent>,
    lots:BTreeMap<String,Fitting>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    service:BTreeMap<String,Consent>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    gear:BTreeMap<String,Vec<engines::Service>>,
    #[serde(skip_serializing_if="experience::Experience::empty")]
    experience:experience::Experience,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Consent { owner:String, peer:String, signed:i64, limit:i64 }

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Fitting {
    melt:Bid, maker:String, account:String, port:String, sailed:i64, center:String,
    source:String, dest:String, origin:Option<Work>, runs:Vec<Run>, landing:Option<Work>, trial:Option<Work>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Work { day:i64, rate:i64, hours:i64, fee:i64, days:i64 }
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    ticket:u64, from:String, day:i64, fare:i64, carrier:Option<String>, landed:Option<(String,i64,i64)>,
}
impl Work {
    fn total(&self)->Option<i64>{
        if self.rate<=0 || self.hours<=0 || self.fee<0 {return None;}
        self.rate.checked_mul(self.hours)?.checked_add(self.fee).filter(|n|*n<=MAX_AMOUNT)
    }
}
impl Fitting {
    fn spent(&self,since:i64)->i64{
        let mut paid=if i64::from(self.melt.day)>since {self.melt.total().unwrap_or(MAX_AMOUNT)} else {0};
        for w in self.origin.iter().chain(&self.landing).chain(&self.trial).filter(|w|w.day>since){
            paid=paid.saturating_add(w.total().unwrap_or(MAX_AMOUNT));
        }
        for r in self.runs.iter().filter(|r|r.day>since){
            paid=paid.saturating_add(r.fare.saturating_sub(r.landed.as_ref().map_or(0,|x|x.2)));
        }
        paid
    }
    fn stage(&self)->&'static str {
        if self.trial.is_some() {"已实付试装，专件留港"}
        else if self.landing.is_some() {"到港短驳，待试装"}
        else if self.runs.last().is_some_and(|r|r.landed.is_none()) {"干线在运"}
        else if self.origin.is_some() {"出厂短驳或候车"}
        else {"合金件已封存待运"}
    }
}
impl Yard {
    pub(super) fn empty(&self)->bool{self.buys.is_empty() && self.sales.is_empty() && self.lots.is_empty()
        && self.service.is_empty() && self.gear.is_empty() && self.experience.empty()}
}
impl InitialWorld {
    fn fitting_cash(&self,gov:&str)->i64 {
        let a=format!("account:treasury:{gov}");
        if self.ledger.default_account(gov).is_none_or(|b|b.account_id!=a.as_str())
            || self.military_pay_overdue(gov) {return 0;}
        self.discretionary_cash(gov).saturating_sub(i64::try_from(self.wages.unpaid_for(&a)).unwrap_or(i64::MAX))
            .min(self.ledger.opening_cash_available(&a).unwrap_or(0)).max(0)
    }

    fn fitting_room(&self,key:&str,mill:&str,gov:&str,day:i64)->i64{
        let y=&self.technology_v2.alloy.yard;
        let manual=self.player_directs(gov);
        if !self.public_works_authorized(gov,manual.then_some(self.player.as_str()))
            || self.org_registry.allocation.stopped(gov,"navy") {return 0;}
        let free=self.fitting_cash(gov);
        if let Some(p)=y.buys.get(key) {
            if p.owner!=gov || p.peer!=mill || p.signed>=day || p.signed+TERM<day {return 0;}
            return free.min(p.limit.saturating_sub(y.lots.get(key).map_or(0,|l|l.spent(p.signed))));
        }
        if manual {0} else {free/TERM}
    }

    fn fitting_vote(&mut self,gov:&str)->io::Result<bool>{
        match self.review_budget_bill(gov,Bill::Navy(1)){
            Ok(())=>Ok(true),Err(e) if is_veto(&e)=>Ok(false),Err(e)=>Err(e),
        }
    }

    fn fitting_bid(&self,day:i64,key:&str,gov:&str,m:&IndustrialPlant,input:&mut LocalInputs)->Option<Bid>{
        let mill=m.firm();
        let method=m.method.as_deref()?.id.as_str();
        let owner=m.organization();
        if m.recipe!="steelworks" || !INSPECTED.contains(&method)
            || self.enterprises.lines.get(&mill)?.state.operating_id()!=Some(method)
            || self.maintenance_principal(m)?!=(owner.clone(),mill.clone())
            || self.org_registry.allocation.stopped(&owner,"production")
            || self.jurisdiction_controller(m.district_id)!=Some(gov)
            || !self.technology_known_by(&owner,"alloy_steel",day-1)
            || m.inputs.get("electricity_service").copied().unwrap_or(0)<=0
            || m.outputs.get("steel")?.checked_mul(*self.enterprises.industry_daily_batches.get(&mill)?)?<STEEL
            || !self.macro_economy.yard_trial_hours(&self.credit_center(m).ok()?,input,m.district_id,HOURS) {return None;}
        let sale=self.technology_v2.alloy.yard.sales.get(&mill);
        if self.player_directs(&owner) && sale.is_none() || sale.is_some_and(|p|p.owner!=owner || p.peer!=key
            || p.signed>=day || p.signed+TERM<day) {return None;}
        let minute=day*MINUTES_PER_DAY;
        let day=u32::try_from(day).ok()?;
        let output=m.production_payment_reference(minute);
        if !shift_present(&self.ledger,m,day,&output) || self.ledger.disputed(&output){return None;}
        let center=self.credit_center(m).ok()?;
        let market=&self.macro_economy;
        let node=market.local.get(&center)?;
        let rate=node.paid_sector_work(minute)[1].0?;
        let steel=market.steel_at_mill(&center,STEEL,HOURS as f64,input.hours)?;
        let mut costs=[0;5];
        for (price,(g,n)) in costs.iter_mut().zip(LOTS) {
            *price=market.construction_input_quote(&m.polity,&center,g,n).ok()?;
        }
        let worker=self.ledger.opening_class_account(&center,0).ok()?;
        let bid=Bid{day,center,mill,buyer:gov.into(),output,shift:key.into(),costs,steel,rate};
        let materials=bid.total()?-rate*(HOURS+1);
        let market_id=Ledger::market_account_id(&market.markets()[&m.polity].id);
        if MAX_AMOUNT-node.receipts_due<materials || self.ledger.room_for_receipt(&market_id).unwrap_or(MAX_AMOUNT)<materials
            || self.ledger.room_for_receipt(&m.account())?<rate || self.ledger.room_for_receipt(&worker)?<rate*HOURS
            || self.ledger.has_payment_batch(&bid.batch()) || self.ledger.retired_order(&bid.batch()) {return None;}
        Some(bid)
    }

    pub(super) fn yard_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut out=Vec::new();
        if !self.player_directs(owner){return out;}
        self.engine_choices(owner,&mut out);
        let y=&self.technology_v2.alloy.yard;
        let day=self.clock.current_day();
        let cap=self.fitting_cash(owner);
        for (k,p) in y.buys.iter().filter(|(_,p)|p.owner==owner){
            out.push((format!("yard:stop:{k}"),format!("暂停 {k} 船厂件 · 已订运段照结 · 至第{}日",p.signed+TERM)));
        }
        for (m,p) in y.sales.iter().filter(|(_,p)|p.owner==owner){
            out.push((format!("yard:cancel:{m}"),format!("撤回对 {} 的船厂件供应 · 至第{}日",p.peer,p.signed+TERM)));
        }
        for key in self.ocean_motors(){
            let Some((gov,port,unit,_,_))=self.ocean_motor_yard(key,false) else{continue};
            let lot=y.lots.get(key);
            if let Some(l)=lot {
                if gov==owner || l.maker==owner {
                    let paid=self.organization_currency(owner).amount(l.spent(-1));
                    out.push((String::new(),format!("{port} · {key} · {} · 累付 {paid}",l.stage())));
                }
                if l.trial.is_some() || gov!=owner {continue;}
            }
            for (m,line) in &self.enterprises.lines {
                let p=&line.plant;
                if p.recipe!="steelworks" || p.polity!=unit || self.jurisdiction_controller(p.district_id)!=Some(&gov)
                    || lot.is_some_and(|l|l.melt.mill!=*m){continue;}
                if lot.is_none() && (!line.state.operating_id().is_some_and(|id|INSPECTED.contains(&id))
                    || !self.technology_known_by(&p.organization(),"alloy_steel",day)
                    || self.maintenance_principal(p)!=Some((p.organization(),m.clone()))){continue;}
                if gov==owner && !y.buys.contains_key(key) && self.public_works_authorized(owner,Some(&self.player)){
                    for n in [cap/100,cap/10].into_iter().filter(|v|*v>0){
                        out.push((format!("yard:buy:{n}:{key}|{m}"),format!("{port} · {key} · {} 100公斤含铜件 · 28日分段付工料、短驳、干线及8小时试装 · 本期上限 {}",
                            p.name,self.organization_currency(owner).amount(n))));
                    }
                }else if p.organization()==owner && lot.is_none() && !y.sales.contains_key(m){
                    out.push((format!("yard:sell:{m}|{key}"),format!("供 {port} · {key} 一件100公斤含铜件 · 28日内铁路军工优先后取余班")));
                }
            }
        }
        out
    }
    pub(super) fn sign_yard(&mut self,owner:&str,key:&str)->io::Result<()>{
        let signed=self.clock.current_day();
        let y=&mut self.technology_v2.alloy.yard;
        if let Some(k)=key.strip_prefix("stop:"){y.buys.remove(k);}
        else if let Some(k)=key.strip_prefix("halt:"){y.service.remove(k);}
        else if let Some(s)=key.strip_prefix("work:"){
            let (cap,k)=s.split_once(':').ok_or_else(||invalid("缺增压机预算"))?;
            let limit=cap.parse().map_err(|_|invalid("增压机上限有误"))?;
            y.service.insert(k.into(),Consent{owner:owner.into(),peer:y.lots[k].port.clone(),signed,limit});
        }
        else if let Some(m)=key.strip_prefix("cancel:"){y.sales.remove(m);}
        else if let Some(s)=key.strip_prefix("sell:"){
            let (m,k)=s.split_once('|').ok_or_else(||invalid("缺船厂编号"))?;
            y.sales.insert(m.into(),Consent{owner:owner.into(),peer:k.into(),signed,limit:MAX_AMOUNT});
        }else{
            let (cap,s)=key.strip_prefix("buy:").and_then(|s|s.split_once(':')).ok_or_else(||invalid("缺船厂件上限"))?;
            let (k,m)=s.split_once('|').ok_or_else(||invalid("缺钢厂编号"))?;
            let limit=cap.parse().map_err(|_|invalid("船厂件上限有误"))?;
            y.buys.insert(k.into(),Consent{owner:owner.into(),peer:m.into(),signed,limit});
        }
        Ok(())
    }
}
