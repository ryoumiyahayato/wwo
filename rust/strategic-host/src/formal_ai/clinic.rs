//! Local non-hospital care. A request is neither a purchase nor a bed.
//! Only an attended, paid session reaches the next character health close.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY,formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},formal_macro::LocalInputs};
use serde::{Deserialize,Serialize};

#[path="hospital.rs"]
mod hospital;

const STUDY:&str="community_clinics";
const TERM:i64=REVIEW_DAYS;

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    day:i64, owner:String, center:String, pool:String,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Visit {
    request:Request, day:i64, market:String, fees:[i64;3],
}
impl Visit {
    pub(super) fn center(&self)->&str{&self.request.center}
    pub(super) fn total(&self)->i64 {self.fees.iter().copied().fold(0i64,i64::saturating_add)}
    fn batch(&self,person:&str)->String {
        format!("community-care:{}:{}:{}:{}:{}:{}",self.request.owner,self.request.center,self.request.pool,self.request.day,person,self.day)
    }
    fn tickets(&self,person:&str)->[String;3] {
        ["pay","soap","cotton_cloth"].map(|k|format!("{}:{k}",self.batch(person)))
    }
}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Care {
    #[serde(default,skip_serializing_if="hospital::Hospitals::empty")]
    hospitals:hospital::Hospitals,
    waiting:BTreeMap<String,Request>,
    served:BTreeMap<String,Visit>,
    #[serde(skip)] pub(in crate::formal_bootstrap) attending:BTreeSet<String>,
    #[serde(skip)] available:BTreeSet<String>,
}

impl Care {
    pub(in crate::formal_bootstrap) fn clinical_claim(&self,center:&str,day:i64)->bool{
        self.served.values().any(|r|r.day==day && r.center()==center)
            || self.hospitals.admissions.ward_claim(self,center,day)
    }
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {self.waiting.is_empty()&&self.served.is_empty()&&self.hospitals.empty()}
    pub(in crate::formal_bootstrap) fn retain(&self,live:&mut crate::formal_ledger::Retention) {
        self.hospitals.retain(live);
        self.hospitals.admissions.retain(self,live);
        for (person,v) in &self.served {live.ids.extend(v.tickets(person));}
    }
    pub(super) fn spent(&self,owner:&str,since:i64)->i64 {
        self.served.values().filter(|v|v.request.owner==owner && v.day*MINUTES_PER_DAY>since)
            .fold(self.hospitals.spent(owner,since).saturating_add(self.hospitals.admissions.spent(self,owner,since)),|sum,v|sum.saturating_add(v.total()))
    }
}

impl InitialWorld {
    fn care_location(&self,who:&str)->Option<Request> {
        self.population.unit_for_person(who)?;
        let place=self.current_place(who)?;
        if self.person_home(who)!=Some(place) || self.service.named_target(who).is_some()
            || self.in_custody(who) {return None;}
        let book=self.administrative_market_book()?;
        let center=self.market_center_at(place)?;
        let d=*self.administrative_opening.places.get(place)?;
        if self.administration().get(d)?.contested
            || book.nodes.get(&center)?.population.district_urban_residents.get(&d).copied().unwrap_or(0)==0
            {return None;}
        let owner=self.fiscal_district_owner(d)?;
        // The applicant may be on a separate named-resident roll. The
        // service post must still come from this district and market.
        let pool=book.pool_markets.iter().filter(|(pool,c)|**c==center
            && book.fixed_residence_district(pool)==Some(d) && book.portions(pool,c,1).len()==1)
            .max_by_key(|(p,_)|self.population.resident_pool(p).unwrap_or(0))?.0.clone();
        Some(Request{owner:owner.into(),pool,center,day:self.clock.current_day()})
    }

    fn care_present(&self,who:&str,r:&Request)->bool {
        let Some(place)=self.current_place(who) else{return false};
        let Some(&d)=self.administrative_opening.places.get(place) else{return false};
        self.person_home(who)==Some(place) && !self.in_custody(who)
            && self.service.named_target(who).is_none()
            && self.fiscal_district_owner(d)==Some(r.owner.as_str())
            && self.administration().get(d).is_some_and(|state|!state.contested)
            && self.market_center_at(place).as_deref()==Some(r.center.as_str())
            && self.administrative_market_book().is_some_and(|book|
                book.pool_markets.get(&r.pool)==Some(&r.center) && book.fixed_residence_district(&r.pool)==Some(d)
                && book.portions(&r.pool,&r.center,1).len()==1
                && book.nodes.get(&r.center).and_then(|n|n.population.district_urban_residents.get(&d))
                    .is_some_and(|&n|n>0))
    }

    // The sector is a capacity ceiling for basic social care only. It
    // certifies no physician. Require an uncommitted local salaried post.
    fn care_staff(&self,r:&Request)->bool {
        let pool=r.pool.as_str();
        let Some(pop)=self.population.structure(Some(pool),self.clock) else{return false};
        let Some(social)=self.population.social_distribution(Some(pool)) else{return false};
        let supply=self.population.labor_supply(Some(pool),&pop,Some(&social));
        let salaried=self.population.market_classes(pool,self.population.resident_pool(pool).unwrap_or(0))[2];
        let day=self.clock.current_day();
        let unavailable=self.population.industrial_school_claims(pool,day)
            .saturating_add(self.research_post(pool,day)).saturating_add(self.migration_reserved_at(pool));
        salaried>unavailable && supply.sectors.iter().any(|s|s.id=="healthcare" && s.workers>0 && s.annual_hours>=365)
    }

    fn care_quote(&self,r:&Request)->Option<Visit> {
        let node=self.macro_economy.local.get(&r.center)?;
        let day=self.clock.current_day();
        let rate=node.paid_sector_work(day*MINUTES_PER_DAY).into_iter().filter_map(|(r,_)|r).max()?;
        if rate<=0 || node.class_accounts?[2].closing_income.unwrap_or(0)>MAX_AMOUNT-rate
            || self.ledger.household_wallets(&r.center,day*MINUTES_PER_DAY).ok()?[2].cash>MAX_AMOUNT-rate
            || self.ledger.opening_class_account(&r.center,2).is_err() {return None;}
        // Same complementary milli-unit pair as a civic care slot, but
        // purchased separately. One hour at the higher local paid sector rate.
        let cost=|good|self.macro_economy.construction_input_quote(&node.unit,&r.center,good,1).ok();
        let fees=[rate,cost("soap")?,cost("cotton_cloth")?];
        let materials=fees[1].checked_add(fees[2])?;
        let market=self.macro_economy.markets().get(&node.unit)?.id.clone();
        if fees.iter().any(|&n|n<=0) || rate.checked_add(materials)?>MAX_AMOUNT
            || node.receipts_due>MAX_AMOUNT-materials
            || self.ledger.default_account(&market).is_some_and(|a|a.cash>MAX_AMOUNT-materials){return None;}
        Some(Visit{request:r.clone(),day,market,fees})
    }

    // Price one hour against the last posted sanitary purchases. Nothing is
    // reserved here and this local estimate never enters the patient queue.
    fn care_pilot(&self,owner:&str)->bool{
        let Some(centers)=self.tabulated_centers(owner) else{return false};
        let Some(book)=self.administrative_market_book() else{return false};
        let (budget,shared)=self.civic_authority(owner);
        let day=self.clock.current_day();
        centers.into_iter().any(|center|{
            let Some(review)=self.macro_economy.local.get(center).and_then(|n|n.civic_upkeep.get(owner)) else{return false};
            let batch=format!("civic-upkeep:{owner}:{}:{center}:health",review.day);
            if self.ledger.disputed(&batch) || !self.paid_study_sample(owner,review.day*MINUTES_PER_DAY,
                [format!("{batch}:soap"),format!("{batch}:cotton_cloth")]){return false;}
            book.pool_markets.iter().any(|(pool,c)|{
                if c!=center || book.portions(pool,c,1).len()!=1{return false;}
                let Some(d)=book.fixed_residence_district(pool) else{return false};
                if self.fiscal_district_owner(d)!=Some(owner) || self.administration().get(d).is_none_or(|a|a.contested)
                    || !book.nodes.get(c).and_then(|n|n.population.district_urban_residents.get(&d)).is_some_and(|&n|n>0){return false;}
                let local=Request{day,owner:owner.into(),center:center.into(),pool:pool.clone()};
                self.care_staff(&local) && self.care_quote(&local).is_some_and(|v|v.total()<=budget.min(shared))
            })
        })
    }

    pub(in crate::formal_bootstrap) fn clinic_site(&self,owner:&str)->bool {
        let day=self.clock.current_day();
        self.political_organization(owner).is_some() && !self.org_registry.allocation.stopped(owner,"housing")
            && (self.character_actions.care.waiting.iter().any(|(who,r)|r.owner==owner
                && (0..=2*TERM).contains(&(day-r.day)) && self.needs_care(who)
                && self.care_present(who,r) && self.care_staff(r)
                && self.care_quote(r).is_some_and(|q|{
                    let (budget,shared)=self.civic_authority(owner);
                    q.total()<=budget.min(shared)
                })) || self.care_pilot(owner))
    }

    pub fn community_care_status(&self)->(String,Option<bool>) {
        let c=&self.character_actions.care;
        if let Some(v)=c.served.get(&self.player) {
            return (format!("{} · 第{}日基层照护一小时，公费{}分。基层站不含住院。",v.request.center,v.day,v.total()),None);
        }
        if let Some(r)=c.waiting.get(&self.player) {
            let n=c.waiting.iter().filter(|(p,a)|a.center==r.center && (a.day,*p)<(r.day,&self.player)).count();
            return (format!("第{}日登记 · 同地前有{}人，四周复审，候满八周失效。可撤回",r.day,n),Some(true));
        }
        let available=self.needs_care(&self.player) && self.care_location(&self.player).is_some();
        (if available {"申请基层照护 · 有在地照护班时须在家，候诊占一小时并留八小时休息。四周复审，公费不足继续候位。"}
            else {"基层照护须为在地、有照护缺口的常住居民。"} .into(),available.then_some(false))
    }

    fn needs_care(&self,who:&str)->bool {
        self.character.care_needs.contains(who)
    }

    pub fn request_community_care(&mut self,withdraw:bool)->io::Result<()> {
        if withdraw {
            return self.character_actions.care.waiting.remove(&self.player).map(|_|()).ok_or_else(||invalid("已无候位"));
        }
        let r=self.care_location(&self.player).ok_or_else(||invalid("现不在原居辖区"))?;
        if !self.needs_care(&self.player) || self.character_actions.care.waiting.contains_key(&self.player)
            || self.character_actions.care.served.contains_key(&self.player) {return Err(invalid("没有新的待办照护申请"));}
        self.character_actions.care.waiting.insert(self.player.clone(),r);
        Ok(())
    }


    // Visits are voluntary. A queue entry reserves no stock, priority or
    // wages. Count the hour spent waiting at the office even if stock runs out.
    pub(in crate::formal_bootstrap) fn review_care_queue(&mut self,day:i64)->BTreeSet<String> {
        let c=&mut self.character_actions.care;
        c.served.retain(|p,v|day-v.day<=TERM || c.hospitals.admissions.keep(p));
        c.waiting.retain(|p,r|day-r.day<=2*TERM && self.character.care_needs.contains(p));
        c.available.clear();
        c.attending.clear();
        // Voluntary civilian applications only. Residents with a current
        // health shortfall may seek a free slot on their own review day.
        for who in &self.character.care_needs {
            if who==&self.player || self.work.dock.contains_key(who) || self.work.industrial.contains_key(who)
                || self.character_actions.care.waiting.contains_key(who)
                || self.character_actions.care.served.contains_key(who)
                || !self.person_age_years(who).is_ok_and(|age|age>=18) {continue;}
            let Some(place)=self.current_place(who) else {continue};
            if self.market_unit_at(place).is_none_or(|u|!self.ai_calendar.days[((day-1)%TERM) as usize]
                .taxes.iter().any(|s|s==u)){continue;}
            if let Some(mut r)=self.care_location(who) {
                r.day=day;
                self.character_actions.care.waiting.insert(who.clone(),r);
            }
        }
        let units=&self.ai_calendar.days[((day-1)%TERM) as usize].taxes;
        self.character_actions.care.waiting.iter().filter_map(|(who,r)|{
            let n=self.macro_economy.local.get(&r.center)?;
            (units.contains(&n.unit) && self.technology_known_by(&r.owner,STUDY,day-1)
                && self.care_present(who,r) && self.needs_care(who)
                && !self.org_registry.allocation.stopped(&r.owner,"housing")).then(||who.clone())
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn clinic_hours(&mut self,local:&mut BTreeMap<String,LocalInputs>,day:i64) {
        self.prepare_ward_sites(local,day);
        self.accept_public_rooms(day);
        let people=std::mem::take(&mut self.character_actions.care.attending);
        self.ward_hours(local,&people,day);
        let mut centers=BTreeSet::new();
        let mut seen=BTreeSet::new();
        for person in people {
            let Some(r)=self.character_actions.care.waiting.get(&person) else{continue};
            if !self.care_present(&person,r) || !self.needs_care(&person)
                || !self.care_staff(r)
                || self.work.factory_staff.get(&person).is_some_and(|b|b.end==day*MINUTES_PER_DAY)
                || self.work.dock.contains_key(&person) {continue;}
            let Some(d)=self.administrative_market_book().and_then(|b|b.fixed_residence_district(&r.pool)) else{continue};
            let Some(input)=local.get_mut(&r.center) else{continue};
            let Some(node)=self.macro_economy.local.get(&r.center) else{continue};
            let Some(hours)=input.resources.civil_budget(d) else{continue};
            // Resident production already accounted for all plant hours.
            // Never schedule more than one staff hour per center per review.
            if !input.hours.is_finite() || !node.worked_hours.is_finite() || !hours.is_finite()
                || !input.classes[2].is_finite() || (input.hours-node.worked_hours)*input.classes[2].clamp(0.,1.)<1. || *hours<1. {continue;}
            centers.insert(r.center.clone());
            seen.insert(person);
        }
        self.character_actions.care.available=centers;
        self.character_actions.care.attending=seen;
    }

    pub(super) fn clinic_tender(&self,owner:&str,center:&str)->Option<(String,Visit)> {
        let c=&self.character_actions.care;
        if !c.available.contains(center) || self.org_registry.allocation.stopped(owner,"housing")
            || (self.player_directs(owner) && self.approved_member_target(owner,"housing").is_none())
            || !self.technology_known_by(owner,STUDY,self.clock.current_day()-1) {return None;}
        let (person,r)=c.waiting.iter().filter(|(p,r)|r.owner==owner && r.center==center && c.attending.contains(*p)
            && self.care_present(p,r) && self.needs_care(p) && self.care_staff(r))
            .min_by_key(|(_,r)|r.day)?;
        Some((person.clone(),self.care_quote(r)?))
    }

    // The queue is screened before freight closes. At actual checkout
    // use the remaining district and class hours, never the morning quote.
    fn care_labor<'a>(&self,local:&'a mut BTreeMap<String,LocalInputs>,center:&str,pool:&str,class:usize,hours:i64)->Option<&'a mut f64>{
        let d=self.administrative_market_book()?.fixed_residence_district(pool)?;
        let i=local.get_mut(center)?;
        let free=i.hours-self.macro_economy.local.get(center)?.worked_hours;
        if !free.is_finite() || !i.classes[class].is_finite() || free*i.classes[class].clamp(0.,1.)<hours as f64{return None;}
        i.resources.civil_budget(d).filter(|v|v.is_finite() && **v>=hours as f64)
    }

    pub(super) fn settle_clinic(&mut self,who:String,v:Visit,limit:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<i64> {
        let r=&v.request;
        if v.total()>limit || v.total()>self.discretionary_cash(&r.owner)
            || !self.character_actions.care.available.contains(&r.center)
            || !self.character_actions.care.attending.contains(&who)
            || !self.care_present(&who,r) || !self.needs_care(&who) || !self.care_staff(r)
            || self.care_quote(r).is_none_or(|q|q.fees!=v.fees || q.market!=v.market || q.day!=v.day)
            {return Ok(0);}
        let Some(district)=self.care_labor(local,&r.center,&r.pool,2,1) else{return Ok(0)};
        let payer=self.ledger.default_account(&r.owner).ok_or_else(||invalid("missing civic payer"))?.account_id.to_owned();
        if payer!=format!("account:treasury:{}",r.owner){return Ok(0);}
        let dest=self.ledger.opening_class_account(&r.center,2)?;
        let market=Ledger::market_account_id(&v.market);
        let unit=self.macro_economy.local[&r.center].unit.clone();
        let batch=v.batch(&who);
        let ids=v.tickets(&who);
        if self.ledger.has_payment_batch(&batch) {return Ok(0);}
        let legs=[0,1,2].map(|i|PaymentLeg{id:&ids[i],from:&payer,to:if i==0{&dest}else{&market},
            amount:v.fees[i],kind:if i==0{"wage"}else{"goods"},reference:&r.pool});
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&r.center,&[("soap",1),("cotton_cloth",1)],|costs|{
            if costs!=&v.fees[1..] {return Err(invalid("care reprice"));}
            ledger.with_market_seller(&v.market,|l|l.batch_payment(&batch,&legs,v.day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        let node=self.macro_economy.local.get_mut(&r.center).unwrap();
        node.post_public_instruction(v.fees[0])?;
        *district-=1.;
        node.worked_hours+=1.;
        let c=&mut self.character_actions.care;
        c.available.remove(&r.center);
        c.waiting.remove(&who);
        let paid=v.total();
        c.served.insert(who,v);
        Ok(paid)
    }

    pub(in crate::formal_bootstrap) fn care_delivered(&self,day:i64)->BTreeSet<String> {
        self.character_actions.care.served.iter().filter(|(p,v)|v.day==day-1
            && !self.ledger.disputed(&v.batch(p)) && v.tickets(p).iter().all(|id|!self.ledger.disputed(id))).map(|(p,_)|p.clone()).collect()
    }


    pub(in crate::formal_bootstrap) fn validate_community_care(&self)->io::Result<()> {
        let c=&self.character_actions.care;
        let day=self.clock.current_day();
        self.validate_public_rooms()?;
        self.validate_stays()?;
        let bad=||invalid("invalid local care appointment or invoice");
        let registered=|person:&str,r:&Request| self.identities.contains_key(person)
            && !r.pool.is_empty() && !r.owner.is_empty() && !r.center.is_empty()
            && (0..=day).contains(&r.day);
        let mut booked=BTreeSet::new();
        for (person,r) in &c.waiting {
            if !registered(person,r) || day-r.day>2*TERM || c.served.contains_key(person){return Err(bad());}
        }
        for (person,v) in &c.served {
            let r=&v.request;
            if !registered(person,r) || !(r.day..=day).contains(&v.day)
                || v.day-r.day>2*TERM || (day-v.day>TERM && !c.hospitals.admissions.keep(person)) || !booked.insert((&r.center,v.day))
                || v.fees.iter().any(|&n|n<=0 || n>MAX_AMOUNT) || v.total()>MAX_AMOUNT
                || !self.technology_known_by(&r.owner,STUDY,v.day-1) {return Err(bad());}
            let payer=format!("account:treasury:{}",r.owner);
            let worker=self.ledger.opening_class_account(&r.center,2)?;
            let seller=Ledger::market_account_id(&v.market);
            if !self.ledger.has_payment_batch(&v.batch(person)) {return Err(bad());}
            for (i,id) in v.tickets(person).iter().enumerate() {
                if self.ledger.payment_minute(id)!=Some(v.day*MINUTES_PER_DAY)
                    || !self.ledger.has_payment(id,&payer,if i==0{&worker}else{&seller},v.fees[i],
                        if i==0{"wage"}else{"goods"},&r.pool) {return Err(bad());}
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn clinic_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        self.network_adoption(owner,out);
        if out.has(STUDY){
            for (who,v) in &self.character_actions.care.served {
                if v.request.owner==owner && !self.ledger.disputed(&v.batch(who)) && v.tickets(who).iter().all(|id|!self.ledger.disputed(id)) {
                    out.used(STUDY,v.day,&v.request.center,1,"人次基层照护");
                }
            }
        }
    }
}
