//! A paid shop can commission a comparison before it finds an end user.
//! The shop run is a reference, not an extra output or a second labour pool.
//! The sample is bought from uncommitted local stocks and consumed immediately.
use super::*;
use crate::formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT};
use crate::formal_bootstrap::technology_v2::tariff_shift_present;

pub(super) const TOPICS:[&str;6]=["acceptance_sampling","precision_grinders","alloy_steel",
    "catalytic_refining","quick_freezing","synthetic_rubber"];

#[derive(Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trial{
    firm:String,center:String,method:String,day:u32,prices:Vec<i64>,
}

fn eligible(id:&str,recipe:&str,method:&str)->bool{
    match id{
        "acceptance_sampling"=>matches!(recipe,"railway_works"|"arms_factory"|"machine_works"),
        "precision_grinders"=>recipe=="machine_works" && matches!(method,"machine_works.inspected"|"machine_works.ground"),
        "alloy_steel"=>recipe=="steelworks" && matches!(method,"steelworks.inspected"|"steelworks.continuous"|"steelworks.regulated"),
        "quick_freezing"=>recipe=="meat_processing",
        "catalytic_refining"=>recipe=="oil_refinery" && method=="oil_refinery.cracking",
        "synthetic_rubber"=>recipe=="chemical_works" && method=="chemical_works.haber",
        _=>false,
    }
}
// Game comparison lots, not industrial recipes. Four equal aliquots for
// the sampling exercise. One milli of machinery weighs 3.5 kg.
fn materials(id:&str)->&'static [(&'static str,i64)]{
    match id{
        "acceptance_sampling"=>&[("machinery",4)],
        "precision_grinders"=>&[("machinery",1),("steel",3)],
        "alloy_steel"=>&[("steel",10),("copper",1)],
        "quick_freezing"=>&[("meat",5),("industrial_chemicals",1)],
        "catalytic_refining"=>&[("kerosene",10),("industrial_chemicals",1)],
        "synthetic_rubber"=>&[("natural_rubber",1),("industrial_chemicals",2)],
        _=>&[],
    }
}
impl Trial{
    pub(super) fn total(&self)->i64{self.prices.iter().sum()}
    pub(super) fn detail(&self,id:&str)->String{
        let goods=match id{
            "acceptance_sampling"=>"四组机件共14公斤",
            "precision_grinders"=>"机件3.5公斤、钢3公斤",
            "alloy_steel"=>"钢10公斤、铜1公斤",
            "quick_freezing"=>"肉5公斤、化工料1公斤",
            "catalytic_refining"=>"动力油10公斤、化工料1公斤",
            _=>"天然胶1公斤、化工料2公斤",
        };
        format!("另购并耗试料{goods}，已计{}分。改签或取消不退试料。",self.total())
    }
    fn reference(&self,id:&str,g:&str,n:i64)->String{
        format!("trial:{id}:{}:{}:{}:{}:{g}:{n}",self.firm,self.center,self.method,self.day)
    }
    fn wage(&self)->String{
        format!("private-wage:{}:{}",self.firm.replacen("firm:","site:",1),i64::from(self.day)*MINUTES_PER_DAY)
    }
}
impl InitialWorld{
    pub(super) fn trial_receipts(&self)->impl Iterator<Item=String>+'_{
        self.technology.research.values().flat_map(|s|s.appropriations.values().filter_map(|r|
            r.trial.as_ref().map(|t|[format!("{}:group",r.payment),t.wage()])).flatten())
    }
    pub(super) fn validate_trial(&self,o:&str,id:&str,r:&Appropriation,minute:i64)->bool{
        let Some(t)=&r.trial else{return false};
        let Some(p)=self.funded_site_base(&t.firm) else{return false};
        let day=i64::from(t.day);
        let goods=materials(id);
        let seller=Ledger::market_account_id(&r.market);
        day>0 && day==minute/MINUTES_PER_DAY && t.firm==p.firm() && p.organization()==o
            && r.payer==p.account() && !t.center.is_empty() && eligible(id,&p.recipe,&t.method)
            && self.enterprises.lines.get(&t.firm).and_then(|l|l.method_on(day)).is_some_and(|m|m.id==t.method)
            && tariff_shift_present(&self.ledger,p,t.day,&t.wage())
            && self.ledger.has_payment_batch(&format!("{}:group",r.payment))
            && t.prices.len()==goods.len() && goods.iter().zip(&t.prices).all(|(&(g,n),&price)|{
                let line=format!("{}:{g}",r.payment);
                price>0 && self.ledger.payment_minute(&line)==Some(minute)
                    && self.ledger.has_payment(&line,&r.payer,&seller,price,"goods",&t.reference(id,g,n))
            })
    }
    // A signed ordinary study retains its agreed price. No automatic
    // substitution of the new trial for the original evidence.
    pub(super) fn prior_route(&self,o:&str,id:&str,d:i64)->bool{
        match id{
            "acceptance_sampling"=>self.spare_site(o) && self.spare_record(o,d),
            "precision_grinders"=>self.grinder_site(o) && self.grinder_record(o,d),
            "alloy_steel"=>self.alloy_study_site(o) || self.armory_alloy_site(o) || self.yard_alloy_site(o),
            "quick_freezing"=>self.freezing_site(o) && self.freezing_record(o,d),
            "catalytic_refining"=>self.refining_site(o) && self.refining_record(o,d),
            "synthetic_rubber"=>self.rubber_study_site(o,d),
            _=>false,
        }
    }
    pub(super) fn production_trial_quote(&self,o:&str,id:&str)->Option<Trial>{
        if !TOPICS.contains(&id){return None;}
        let d=self.clock.current_day();
        let firm=self.organization(o)?.firm.as_deref()?;
        let line=self.enterprises.lines.get(firm)?;
        let p=&line.plant;
        let method=&line.method_on(d)?.id;
        if !eligible(id,&p.recipe,method) || p.organization()!=o || p.firm()!=firm
            || self.prior_route(o,id,d) || !self.paid_commercial_shift(p)
            || self.enterprises.stopped.contains(firm) || !self.organization_operating(o)
            || ["production","consumables"].iter().any(|g|self.org_registry.allocation.stopped(o,g)){return None;}
        let center=self.credit_center(p).ok()?;
        let fee=i64::from(self.technologies().get(id)?.research_days);
        let (account,market,budget)=self.research_funding(o).ok()?;
        let economy=&self.macro_economy;
        let row=economy.local.get(&center)?;
        if account!=p.account() || economy.markets().get(&row.unit)?.id!=market{return None;}
        let mut prices=Vec::new();
        let mut total=fee;
        for &(g,n) in materials(id){
            if self.org_registry.allocation.stopped(o,g){return None;}
            let price=economy.construction_input_quote(&row.unit,&center,g,n).ok()?;
            total=total.checked_add(price).filter(|&t|price>0 && t<=MAX_AMOUNT)?;
            prices.push(price);
        }
        if row.receipts_due>MAX_AMOUNT-(total-fee) || self.ledger.room_for_receipt(&Ledger::market_account_id(&market)).unwrap_or(MAX_AMOUNT)<total
            || total>budget.saturating_sub(self.ledger.dividend_guard(&account,firm))
                .saturating_sub(i64::try_from(self.wages.unpaid_for(&account)).ok()?){return None;}
        Some(Trial{firm:firm.into(),center,method:method.clone(),day:u32::try_from(d).ok()?,prices})
    }
    pub(in crate::formal_bootstrap) fn study_cost(&self,o:&str,id:&str,days:u16)->i64{
        i64::from(days)+self.production_trial_quote(o,id).map_or(0,|t|t.total())
    }
    pub(super) fn pay_trial(&mut self,t:&Trial,id:&str,payment:&str,account:&str,market:&str,minute:i64,fee:i64)->io::Result<()>{
        let group=format!("{payment}:group");
        let seller=Ledger::market_account_id(market);
        let goods=materials(id);
        let bills=goods.iter().map(|&(g,n)|(format!("{payment}:{g}"),t.reference(id,g,n))).collect::<Vec<_>>();
        let mut legs=vec![PaymentLeg{id:payment,from:account,to:&seller,amount:fee,kind:"research",reference:id}];
        for ((line,reference),&amount) in bills.iter().zip(&t.prices){
            legs.push(PaymentLeg{id:line,from:account,to:&seller,amount,kind:"goods",reference});
        }
        let unit=self.macro_economy.local[&t.center].unit.clone();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&t.center,goods,|prices|{
            if prices!=t.prices.as_slice(){return Err(invalid("预研试料已重新报价"));}
            ledger.with_market_seller(market,|l|l.batch_payment(&group,&legs,minute,&BTreeMap::new()))
        })
    }
}
