// One government's first documented issue of a field set after the named
// arms works paid for its alloy repair. The repair and the new lot have
// distinct shifts. They establish a study site, never a blueprint transfer.
use super::*;
use crate::administrative::AdminId;

#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    repair:Bid,
    shift:String,
    day:i64,
    amount:i64,
    army:String,
}

impl Sample {
    fn receipt(&self)->String {format!("arsenal:{}:{}:machinery",self.day,self.repair.buyer)}
    pub(super) fn retained(&self)->[String;5] {
        [self.receipt(),self.shift.clone(),self.repair.shift.clone(),self.repair.output.clone(),self.repair.batch()]
    }
}

// Intraday provenance only. Unissued mechanisms remain ordinary arsenal
// stock after close. The next day's order cannot claim this observation.
pub(super) struct Lot {
    ahead:i64, remaining:i64, sample:Sample,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn tag_armory_melt(&mut self,owner:&str,d:AdminId,firm:&str,
        day:i64,ahead:i64,n:i64,amount:i64) {
        self.tag_cut_issue(owner,d,firm,day,ahead,n,amount);
        if n<2 || self.alloy_study_paid(owner) || self.technology_known_by(owner,"alloy_steel",day) {return;}
        let b=&self.technology_v2.alloy;
        let Some(repair)=b.delivered.get(firm) else {return};
        let Some(p)=self.funded_site_base(firm) else {return};
        if p.district_id!=d || p.recipe!="arms_factory" || !(1..=TERM).contains(&(day-i64::from(repair.day)))
            || !self.valid_alloy_bid(repair,true) {return;}
        let minute=day*MINUTES_PER_DAY;
        let Some(shift)=[p.production_payment_reference(minute),format!("private-wage:{}:{minute}",p.site())]
            .into_iter().find(|s|shift_present(&self.ledger,p,day as u32,s)) else {return};
        let sample=Sample{repair:repair.clone(),day,shift,amount,army:String::new()};
        self.technology_v2.alloy.field.entry((owner.to_owned(),d)).or_insert(Lot{ahead,remaining:n,sample});
    }

    pub(in crate::formal_bootstrap) fn draw_armory_melt(&mut self,owner:&str,d:AdminId,id:&str,n:i64) {
        self.draw_cut_issue(owner,d,id,n);
        let Some(lot)=self.technology_v2.alloy.field.get_mut(&(owner.to_owned(),d)) else {return};
        let old=lot.ahead.min(n);
        lot.ahead-=old;
        let issued=(n-old).min(lot.remaining);
        lot.remaining-=issued;
        if issued>=2 && lot.sample.army.is_empty() {lot.sample.army=id.into();}
    }

    pub(in crate::formal_bootstrap) fn close_armory_melts(&mut self) {
        self.close_cut_issues();
        for ((owner,d),lot) in std::mem::take(&mut self.technology_v2.alloy.field) {
            let s=lot.sample;
            if s.day!=self.clock.current_day() || self.alloy_study_paid(&owner)
                || !self.clear_armory_sample(&owner,&s) {continue;}
            let Some(a)=self.armies().get(&s.army) else {continue};
            if a.government!=owner || a.ordnance.last_day!=Some(s.day)
                || self.deployed_district(a)!=Some(d) || !self.home_commands_army(a)
                || self.army_pattern_equipment(&s.army).is_none_or(|(_,n)|n<2)
                || a.effective_composition().artillery==0
                || a.ordnance.equipment_milli.get("steel").copied().unwrap_or(0)<30 {continue;}
            self.technology_v2.alloy.samples.insert(owner,s);
        }
    }

    fn valid_armory_sample(&self,owner:&str,s:&Sample)->bool {
        let Some(p)=self.funded_site_base(&s.repair.buyer) else {return false};
        let Some(market)=self.macro_economy.markets().get(&p.polity) else{return false};
        let Some(payer)=self.ledger.default_account(owner) else {return false};
        let day=s.day;
        (1..=self.clock.current_day()).contains(&day) && (1..=TERM).contains(&(day-i64::from(s.repair.day)))
            && !s.army.is_empty() && s.amount>0 && p.recipe=="arms_factory"
            && self.valid_alloy_bid(&s.repair,true)
            && self.enterprises.lines.get(&s.repair.buyer).and_then(|l|l.method_on(day))
                .is_some_and(|m|m.id=="arms_factory.field_sets")
            && shift_present(&self.ledger,p,day as u32,&s.shift)
            && self.ledger.payment_minute(&s.receipt())==Some(day*MINUTES_PER_DAY)
            && self.ledger.has_payment(&s.receipt(),payer.account_id,&Ledger::market_account_id(&market.id),
                s.amount,"purchase",&s.repair.buyer)
    }

    fn clear_armory_sample(&self,owner:&str,s:&Sample)->bool {
        self.valid_armory_sample(owner,s) && s.retained().iter().all(|k|!self.ledger.disputed(k))
            && ["coal","pig_iron","lumber","copper","electricity_service","steel","melt","cart","fee"]
                .iter().all(|k|!self.ledger.disputed(&format!("{}:{k}",s.repair.batch())))
    }

    pub(super) fn valid_armory_samples(&self)->bool {
        self.technology_v2.alloy.samples.iter().all(|(owner,s)|self.valid_armory_sample(owner,s))
    }

    pub(in crate::formal_bootstrap) fn armory_alloy_site(&self,owner:&str)->bool {
        self.technology_v2.alloy.samples.get(owner).is_some_and(|s|
            (0..=TERM).contains(&(self.clock.current_day()-s.day)) && self.clear_armory_sample(owner,s))
    }

    pub(in crate::formal_bootstrap) fn armory_alloy_record(&self,owner:&str,day:i64)->bool {
        self.technology_v2.alloy.samples.get(owner).is_some_and(|s|(0..=TERM).contains(&(day-s.day)))
    }
}
