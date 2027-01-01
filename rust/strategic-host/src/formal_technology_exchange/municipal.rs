//! Two distinct paid catchments per review. Only the matched pair survives
//! turnover of the current municipal and household checkout records.
use super::{InitialWorld, MINUTES_PER_DAY, invalid};
use crate::{formal_bootstrap::ai::REVIEW_DAYS, formal_ledger::Ledger,
    formal_macro::civic_upkeep::HOUSING_GOODS};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

const SUBJECTS: [&str;3] = ["census_tabulation","cost_of_living_surveys","housing_surveys"];
// Discovery and four subsequent municipal cycles cover 90 or 112 days.
const COUNT: usize = 5;

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    center: String,
    good: String,
    quantity: i64,
    residents: u64,
    urban: u64,
    burden: u64,
    crowding: Option<u64>,
}

impl Sample {
    fn band(&self) -> u128 {
        (4 * u128::from(self.urban) / u128::from(self.residents.max(1))).min(3)
    }

    fn batch(&self, owner:&str, day:i64) -> String {
        format!("civic-upkeep:{owner}:{day}:{}:housing",self.center)
    }

    fn receipt(&self, owner:&str, day:i64) -> String {
        format!("{}:{}",self.batch(owner,day),self.good)
    }

    fn paid(&self, world:&InitialWorld, owner:&str, unit:&str, day:i64) -> bool {
        let Some(market)=world.macro_economy.markets().get(unit) else {return false};
        let id=self.receipt(owner,day);
        self.residents>0 && self.urban<=self.residents && self.burden<10_000
            && self.crowding.is_none_or(|v|v<=10_000 && self.urban>=500)
            && self.quantity>0 && HOUSING_GOODS.contains(&self.good.as_str())
            && world.macro_economy.local.get(&self.center).is_some_and(|n|n.unit==unit)
            && world.ledger.has_payment_batch(&self.batch(owner,day))
            && world.ledger.payment_minute(&id)==Some(day*MINUTES_PER_DAY)
            && world.ledger.posted_amount(&id,&format!("account:treasury:{owner}"),
                &Ledger::market_account_id(&market.id),"goods",
                &format!("{}|{}|{}",self.center,self.good,self.quantity)).is_some_and(|n|n>0)
    }
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    day: i64,
    unit: String,
    pair: [Sample;2],
}

fn comparable(subject:&str, a:&Sample, b:&Sample) -> bool {
    a.center!=b.center && a.band()==b.band() && (subject!="housing_surveys"
        || matches!((a.crowding,b.crowding),(Some(x),Some(y)) if x.max(y)>0))
}

#[derive(Default,Serialize,Deserialize)]
#[serde(transparent)]
pub(super) struct Reviews(BTreeMap<String,BTreeMap<String,Vec<Review>>>);

impl Reviews {
    pub(super) fn empty(&self)->bool { self.0.is_empty() }

    pub(super) fn mastered(&self, owner:&str, subject:&str, day:i64)->bool {
        self.0.get(owner).and_then(|r|r.get(subject))
            .is_some_and(|v|v.len()==COUNT && v[COUNT-1].day<=day)
    }

    pub(super) fn receipts(&self)->impl Iterator<Item=String> + '_ {
        self.0.iter().flat_map(|(owner,r)| r.values().flatten().flat_map(move |v|
            v.pair.iter().map(move |s|s.receipt(owner,v.day))))
    }

    pub(super) fn observations(&self,owner:&str)->Vec<(&str,usize,u32)> {
        self.0.get(owner).into_iter().flat_map(|r|r.iter()).filter_map(|(id,v)|
            Some((id.as_str(),v.len(),v.last()?.day.try_into().ok()?))).collect()
    }
}

impl InitialWorld {
    pub(super) fn pending_municipal_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        self.technology_v2.municipal.0.get(owner).and_then(|r|r.get(id)).is_some_and(|v|
            v.len()+1==COUNT && (0..=REVIEW_DAYS).contains(&(day-v[COUNT-2].day))
                && v.iter().all(|r|r.pair.iter().all(|s|s.paid(self,owner,&r.unit,r.day)
                    && !self.ledger.disputed(&s.receipt(owner,r.day)))))
    }

    fn municipal_conditions(&self, owner:&str, subject:&str, day:i64)->bool {
        let row=&self.technologies()[subject];
        day>0 && self.political_organization(owner).is_some_and(|g|g.founded_minute<=day*MINUTES_PER_DAY)
            && i64::from(row.available_from)<=crate::calendar::date_at_day(day-1).0
            && self.retained_prerequisites(owner,row,day-1)
            && !self.technology_known_by(owner,subject,day-1)
    }

    pub(in crate::formal_bootstrap) fn observe_municipal_review(&mut self,owner:&str,unit:&str,centers:&[String]) {
        let day=self.clock.current_day();
        if centers.len()<2 || self.technology_v2.municipal.0.get(owner)
            .is_some_and(|r|r.values().any(|v|v.last().is_some_and(|e|day-e.day<REVIEW_DAYS))) {return;}
        let study=SUBJECTS.into_iter().find(|s|self.research_committed_from(owner,s).is_none()
            && self.municipal_conditions(owner,s,day) && !self.technology_known_by(owner,s,day));
        let Some(subject)=study.or_else(||(day>0 && self.technology_known_by(owner,"census_tabulation",day-1))
            .then_some("census_tabulation")) else {return};
        let Some(book)=self.administrative_market_book() else {return};
        let mut first=BTreeMap::new();
        for center in centers {
            let Some((payer,band,(_,burden,crowd)))=self.survey_sample(center,day) else {continue};
            if payer!=owner || subject=="housing_surveys" && crowd.is_empty() {continue;}
            let pop=&book.nodes[center].population;
            let review=&self.macro_economy.local[center].civic_upkeep[owner];
            if review.day!=day {continue;}
            let Some((_,good,quantity))=review.delivered_lots().find(|(kind,_,q)|*kind=="housing" && *q>0) else {continue};
            let sample=Sample {center:center.clone(),good:good.into(),quantity,residents:pop.residents,
                urban:pop.urban_residents,burden,crowding:crowd.iter().map(|&(_,n)|n).max()};
            if !sample.paid(self,owner,unit,day) || self.ledger.disputed(&sample.receipt(owner,day)) {continue;}
            if first.get(&band).is_some_and(|a|comparable(subject,a,&sample)) {
                let pair=[first.remove(&band).unwrap(),sample];
                if self.technology_known_by(owner,"census_tabulation",day-1) {
                    let register=pair.iter().find_map(|sample|{
                        if !self.technology_known_by(owner,"vital_registers",day-1) {return None;}
                        let center=&sample.center;
                        let pool=book.pool_markets.iter().find(|(p,c)|*c==center && book.portions(p,center,1).len()==1
                            && book.fixed_residence_district(p).is_some())?.0;
                        let deaths=self.population.registered_deaths(pool,day-1);
                        (deaths>0).then(||(pool.clone(),center.clone(),deaths))
                    });
                    self.technology_v2.reports.insert(owner.into(),Return{
                        report:Review{day,unit:unit.into(),pair:pair.clone()},register});
                }
                if let Some(id)=study {
                    self.technology_v2.municipal.0.entry(owner.into()).or_default().entry(id.into()).or_default()
                        .push(Review{day,unit:unit.into(),pair});
                }
                return;
            }
            first.entry(band).or_insert(sample);
        }
    }

    pub(in crate::formal_bootstrap) fn validate_municipal_practice(&self)->io::Result<()> {
        let bad=||invalid("invalid municipal comparison or treasury receipt");
        for (owner,r) in &self.technology_v2.reports {
            let e=&r.report;
            if e.day<=0 || !(0..=REVIEW_DAYS).contains(&(self.clock.current_day()-e.day))
                || !self.technology_known_by(owner,"census_tabulation",e.day-1)
                || !comparable("census_tabulation",&e.pair[0],&e.pair[1])
                || !e.pair.iter().all(|s|s.paid(self,owner,&e.unit,e.day))
                || r.register.as_ref().is_some_and(|(pool,center,n)|*n==0 || !self.technology_known_by(owner,"vital_registers",e.day-1)
                    || !e.pair.iter().any(|s|&s.center==center)
                    || self.population.registered_deaths(pool,e.day-1)!=*n)
            {return Err(bad());}
        }
        for (owner,rows) in &self.technology_v2.municipal.0 {
            if rows.is_empty() || rows.keys().any(|id|!SUBJECTS.contains(&id.as_str())) {return Err(bad());}
            let mut dates=Vec::new();
            for (id,v) in rows {
                let paid=self.research_committed_from(owner,id);
                if v.is_empty() || v.len()>COUNT || v.len()==COUNT && paid.is_some()
                    || v.windows(2).any(|p|p[0].day>=p[1].day) {return Err(bad());}
                for e in v {
                    if e.day<=0 || e.day>self.clock.current_day() || paid.is_some_and(|d|d<e.day)
                        || !self.municipal_conditions(owner,id,e.day)
                        || !comparable(id,&e.pair[0],&e.pair[1])
                        || !e.pair.iter().all(|s|s.paid(self,owner,&e.unit,e.day)) {return Err(bad());}
                    dates.push(e.day);
                }
            }
            dates.sort_unstable();
            if dates.windows(2).any(|w|w[1]-w[0]<REVIEW_DAYS) {return Err(bad());}
        }
        Ok(())
    }
}

// Latest comparative table, separate from observations made while studying.
// The registration column is a closed-day death count for one undivided pool.
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Return {
    report:Review,
    register:Option<(String,String,u64)>,
}
impl Return {
    pub(super) fn review_day(&self)->i64 {self.report.day}
}
impl InitialWorld {
    pub(super) fn report_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.technology_v2.reports.iter().flat_map(|(id,r)|r.report.pair.iter()
            .map(move |s|s.receipt(id,r.report.day)))
    }

    pub(in crate::formal_bootstrap) fn tabulated_centers(&self,owner:&str)->Option<[&str;2]>{
        self.active_tabulation(owner)?;
        let samples=&self.technology_v2.reports.get(owner)?.report.pair;
        Some([samples[0].center.as_str(),samples[1].center.as_str()])
    }

    pub(in crate::formal_bootstrap) fn active_tabulation(&self,owner:&str)->Option<(i64,i64)> {
        let r=self.technology_v2.reports.get(owner)?;
        let e=&r.report;
        if !(0..REVIEW_DAYS).contains(&(self.clock.current_day()-e.day))
            || e.pair.iter().any(|s|self.ledger.disputed(&s.receipt(owner,e.day))
                || self.ledger.disputed(&s.batch(owner,e.day))) {return None;}
        let book=self.administrative_market_book()?;
        if e.pair.iter().any(|s|book.nodes.get(&s.center).is_none_or(|node|node.population.district_residents.is_empty()
            || node.population.district_residents.keys().any(|&d|self.fiscal_district_owner(d)!=Some(owner)))) {return None;}
        let count=r.register.as_ref().and_then(|(pool,center,n)| {
            let b=self.administrative_market_book()?;
            let d=b.fixed_residence_district(pool)?;
            (b.pool_markets.get(pool)==Some(center) && self.fiscal_district_owner(d)==Some(owner)
                && self.technology_known_by(owner,"vital_registers",e.day-1)).then_some(*n as i64)
        }).unwrap_or(0);
        Some((e.day,count))
    }
}
