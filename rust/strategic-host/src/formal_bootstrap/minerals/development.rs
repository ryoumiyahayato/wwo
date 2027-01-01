//! A site has at most one active contract. Only bought material and paid local
//! shifts advance it; marketable goods are still produced by the normal shift.
use super::*;
use crate::formal_ledger::{Ledger, MAX_AMOUNT};
use serde::{Deserialize, Serialize};

const MAX_PROJECTS:usize=60;

#[derive(Default, Deserialize, Serialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Development {
    #[serde(default)] projects:BTreeMap<String,Work>,
    // Current planted capacity per genuine district, not a history of projects.
    #[serde(default)] stands:BTreeMap<u16,u64>,
}
impl Development {
    pub(in crate::formal_bootstrap) fn is_empty(&self)->bool {self.projects.is_empty() && self.stands.is_empty()}
}

#[derive(Clone,Default,Deserialize,Serialize)]
#[serde(default, deny_unknown_fields)]
struct Work {
    #[serde(default)] district:u16,
    #[serde(default)] good:String,
    #[serde(default)] sponsor:String,
    #[serde(default)] actor:String,
    #[serde(default)] controller:String,
    #[serde(default)] target:u64,
    #[serde(default)] base:u64,
    #[serde(default)] first_day:i64,
    #[serde(default)] last_day:i64,
    #[serde(default)] paid:u8,
    #[serde(default)] scale:u8,
}
impl Work {
    fn rubber(&self)->bool {self.good=="natural_rubber"}
    fn term(&self)->u8 {if self.rubber(){63}else{3}}
    fn hours(&self)->u64 {u64::from(self.scale)*if self.paid<3 {16}else{4}}
    fn bill(&self)->Vec<(&'static str,i64)> {
        let n=i64::from(self.scale);
        // Millitonnes: first three shifts build and fit the site. A rubber
        // estate subsequently tends immature trees; it cannot tap seedlings.
        if self.paid>=3 {vec![("lumber",30*n)]}
        else {vec![("lumber",320*n),("steel",220*n),("machinery",75*n)]}
    }
    fn key(&self)->String {format!("{}:{}",self.district,self.good)}
    fn period_elapsed(&self,day:i64)->bool {
        if self.paid==0 {return day>=self.first_day}
        let (y,m,_)=crate::calendar::date_at_day(day);
        let (old_y,old_m,_)=crate::calendar::date_at_day(self.last_day);
        day.saturating_sub(self.last_day)>=28 && (y,m)>(old_y,old_m)
    }
}

fn unavailable()->io::Error {io::Error::new(io::ErrorKind::WouldBlock,"当期工料、工钱或支付额度不足。")}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn mature_tract_capacity(&self,d:AdminId)->u64 {
        self.finance.resource_works.stands.get(&(d.index() as u16)).copied().unwrap_or(0).min(self.tract_ceiling(d))
    }
    fn tract_ceiling(&self,d:AdminId)->u64 {
        self.macro_economy.commodity_index("natural_rubber").and_then(|index|
            self.district_resources.districts.get(&d).map(|s|s.undeveloped_milli(index))).unwrap_or(0)
    }

    /// Plant on previously unworked, suitable land. Target is additional
    /// tapping capacity above the immutable opening stand, in millitonnes/day.
    pub fn invest_rubber_estate(&mut self,sponsor:&str,district:AdminId,target:Option<u64>)
        ->io::Result<MineralOperationReceipt>{
        self.start_resource_development(sponsor,&self.player.clone(),district,"natural_rubber",target)
    }

    pub(in crate::formal_bootstrap) fn start_resource_development(&mut self,sponsor:&str,actor:&str,
        d:AdminId,good:&str,requested:Option<u64>)->io::Result<MineralOperationReceipt> {
        let id=d.index() as u16;
        let (current,limit,reserves)=if good=="natural_rubber" {
            (self.finance.resource_works.stands.get(&id).copied().unwrap_or(0),self.tract_ceiling(d),0)
        } else {
            let m=self.minerals().get(id,good).filter(|m|m.discovered() && m.reserve_milli()>0)
                .ok_or_else(||invalid("矿层尚未探明或已采尽。"))?;
            let tech=self.survey_technology(d);
            if !tech.triangulation_mapping || !tech.machine_tools ||
                (m.shallow_remaining_milli()==0 && !tech.ac_distribution) {return Err(invalid("矿务工艺不备。"))}
            (m.working_capacity_milli(),m.capacity_milli(),m.reserve_milli())
        };
        let target=requested.unwrap_or(limit);
        if target<=current || target>limit {return Err(invalid("投产规模超出本地未开发容量。"))}
        let day=self.clock.current_day();
        let scale=((u128::from(target-current)*10).div_ceil(u128::from(limit))).clamp(1,10) as u8;
        let controller=self.fiscal_district_owner(d).ok_or_else(||invalid("工地辖权未定。"))?.to_owned();
        let row=Work {district:id,good:good.to_owned(),sponsor:sponsor.to_owned(),actor:actor.to_owned(),controller,
            target,base:current,first_day:day,last_day:day,paid:0,scale};
        let key=row.key();
        if self.finance.resource_works.projects.contains_key(&key) || self.finance.resource_works.projects.len()>=MAX_PROJECTS {
            return Err(invalid("工地已有承包或施工名额已满。"));
        }
        let (_,cash,_)=self.resolve_mineral_sponsor_account(sponsor,actor,d,true)?;
        if cash<=0 || self.administration().get(d).is_none_or(|a|a.contested) {return Err(unavailable())}
        // Booking does not claim a forecast of tomorrow's available labor.
        // All shifts, including the first, pay only against the live day budget.
        self.finance.resource_works.projects.insert(key,row);
        Ok(MineralOperationReceipt{admin_id:d,commodity_id:good.into(),sponsor:sponsor.into(),
            cost_centimes:0,labor_hours:0,working_capacity_milli:current,reserve_milli:reserves})
    }

    /// All three material purchases plus the local wage go through one atomic
    /// batch. Market withdrawal cannot occur until the ledger accepts every leg.
    fn pay_development_shift(&mut self,d:AdminId,w:&Work)->io::Result<i64> {
        if self.administration().get(d).is_none_or(|a|a.contested) ||
            self.fiscal_district_owner(d)!=Some(w.controller.as_str()){return Err(unavailable())}
        let (payer,available,_)=self.resolve_mineral_sponsor_account(&w.sponsor,&w.actor,d,true)
            .map_err(|_| unavailable())?;
        let center=self.administrative_market_book().and_then(|b|b.resource_centers.get(&d)).ok_or_else(unavailable)?.clone();
        let node=self.macro_economy.local.get(&center).ok_or_else(unavailable)?;
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let worker=self.ledger.default_account(&format!("cohort:producers:{center}:0")).ok_or_else(unavailable)?.account_id.to_owned();
        let seller=Ledger::market_account_id(&market);
        let wage=(w.hours() as i64)*MINE_CENTIMES_PER_HOUR;
        let lots=w.bill();
        let materials=lots.iter().try_fold(0i64,|total,&(g,q)|{
            total.checked_add(self.macro_economy.construction_input_quote(&unit,&center,g,q)?)
                .filter(|v|*v<=MAX_AMOUNT).ok_or_else(unavailable)
        })?;
        let total=materials.checked_add(wage).filter(|n|*n<=MAX_AMOUNT && *n<=available).ok_or_else(unavailable)?;
        if node.receipts_due>MAX_AMOUNT-materials || payer==worker || payer==seller ||
            self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage {return Err(unavailable())}
        if self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<materials {return Err(unavailable())}
        let order=format!("resource-works:{}:{}:{}:{}",w.key(),w.base,w.target,w.paid);
        let minute=self.clock.snapshot().total_minutes;
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&center,&lots,|amounts|{
            let ids:Vec<_>=lots.iter().map(|(g,_)|format!("{order}:{g}")).collect();
            let wage_id=format!("{order}:wage");
            let mut legs:Vec<_>=lots.iter().zip(amounts).zip(&ids).map(|((&(g,_),&amount),id)|
                PaymentLeg{id,from:&payer,to:&seller,kind:"goods",amount,reference:g}).collect();
            legs.push(PaymentLeg{id:&wage_id,from:&payer,to:&worker,kind:"wage",amount:wage,reference:&w.good});
            ledger.with_market_seller(&market,|l|l.batch_payment(&order,&legs,minute,&BTreeMap::new()))
        })?;
        Ok(total)
    }

    pub(super) fn advance_resource_development(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,
        already_spent:&mut BTreeMap<AdminId,f64>)->io::Result<()> {
        // Construction may be in a rubber-only district, outside the deposit
        // iterator. Debit the shared intraday labor once before either industry.
        let centers=&self.administrative_market_book.as_ref().unwrap().resource_centers;
        for (id,used) in std::mem::take(already_spent) {
            if let Some(input)=centers.get(&id).and_then(|c|local.get_mut(c)) {
                if let Some(budget)=input.resources.district_budget(id){
                    let debit=used.min(*budget);
                    *budget-=debit; input.hours=(input.hours-debit).max(0.);
                }
            }
        }
        let keys:Vec<_>=self.finance.resource_works.projects.iter().filter(|(_,w)|w.period_elapsed(day))
            .map(|(k,_)|k.clone()).collect();
        for key in keys {
            let w=self.finance.resource_works.projects[&key].clone();
            let d=AdminId::from_pixel(w.district).ok_or_else(||invalid("工区不存在。"))?;
            let Some(center)=self.administrative_market_book().and_then(|b|b.resource_centers.get(&d)).cloned() else{continue};
            let Some(input)=local.get_mut(&center) else{continue};
            let Some(budget)=input.resources.district_budget(d) else{continue};
            let hours=w.hours() as f64;
            if input.classes[0]<=0. || input.hours<hours || *budget<hours {continue}
            // Refuse or pause before charging if this site has ceased to be viable.
            if !w.rubber() && self.minerals().get(w.district,&w.good).is_none_or(|m|
                !m.discovered() || m.reserve_milli()==0 || m.working_capacity_milli()!=w.base){continue}
            match self.pay_development_shift(d,&w) {
                Ok(_)=>{},Err(e) if e.kind()==io::ErrorKind::WouldBlock=>continue,Err(e)=>return Err(e)
            }
            *budget-=hours; input.hours-=hours;
            if w.paid+1==w.term(){
                if w.rubber(){self.finance.resource_works.stands.insert(w.district,w.target);}
                else {self.macro_economy.minerals.found_or_expand_mine(w.district,&w.good,Some(w.target))?;}
                self.finance.resource_works.projects.remove(&key);
            } else {
                let next=self.finance.resource_works.projects.get_mut(&key).unwrap();
                next.paid+=1;next.last_day=day;
            }
        }
        if let Some(good)=self.macro_economy.commodity_index("natural_rubber"){
            let centers=&self.administrative_market_book.as_ref().unwrap().resource_centers;
            for (&id,&n) in &self.finance.resource_works.stands{
                if let Some(d)=AdminId::from_pixel(id){
                    if let Some(input)=centers.get(&d).and_then(|c|local.get_mut(c)){input.resources.open_rubber_tract(d,good,n);}
                }
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_resource_development(&self,book:&Development)->io::Result<()>{
        let day=self.clock.current_day();
        if book.projects.len()>MAX_PROJECTS || book.stands.iter().any(|(&id,&n)|
            n==0 || AdminId::from_pixel(id).is_none_or(|d|n>self.tract_ceiling(d))) {return Err(invalid("胶园或工地数目不符。"))}
        for (key,w) in &book.projects{
            let d=AdminId::from_pixel(w.district).ok_or_else(||invalid("工区不存在。"))?;
            let (base,max)=if w.rubber(){(book.stands.get(&w.district).copied().unwrap_or(0),self.tract_ceiling(d))}
                else {let m=self.minerals().get(w.district,&w.good).filter(|m|m.discovered()).ok_or_else(||invalid("无此矿区。"))?;
                    (m.working_capacity_milli(),m.capacity_milli())};
            if w.first_day<0 || w.last_day<w.first_day || w.last_day>day {return Err(invalid("工期无效。"))}
            let (y,m,_)=crate::calendar::date_at_day(w.last_day);
            let (fy,fm,_)=crate::calendar::date_at_day(w.first_day);
            let months=(y-fy)*12+i64::from(m)-i64::from(fm);
            if w.key()!=*key || w.sponsor.is_empty() || w.actor.is_empty() || w.controller.is_empty()
                || (w.paid==0 && w.first_day!=w.last_day) || w.paid>=w.term() || w.base!=base || w.target>max || w.target<=w.base
                || months<i64::from(w.paid)-1
                || w.scale!=((u128::from(w.target-w.base)*10).div_ceil(u128::from(max))).clamp(1,10) as u8 {
                return Err(invalid("资源工程进度不符。"))
            }
        }
        Ok(())
    }
}
