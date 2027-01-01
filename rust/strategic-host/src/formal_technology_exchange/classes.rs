//! Only the sponsor of a completed, invoiced class can study its teaching.
//! No new enrollment, credentials, wages or individual progress are created.
use super::{invalid,InitialWorld,MINUTES_PER_DAY};
use crate::{formal_ledger::Ledger,formal_population::{development::Course,skill_pipeline::{TERM,LESSON_HOURS_PER_DAY}}};
use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},io};

const SUBJECTS:[&str;2]=["public_primary_schools","vocational_education"];

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Completion {
    pool:String,
    day:i64,
    course:Course,
}

#[derive(Default,Serialize,Deserialize)]
#[serde(transparent)]
pub(super) struct Classes(BTreeMap<String,BTreeMap<String,Vec<Completion>>>);

fn tickets(pool:&str,c:&Course)->Option<[String;3]> {
    let i=c.term.as_ref()?.invoice.as_ref()?;
    let prefix=if c.term.as_ref()?.supplement {"engineering-school"} else {"school"};
    Some(["pay","paper","coal"].map(|k|format!("{prefix}:{}:{pool}:{}:{k}",i.payer,i.minute)))
}

impl Classes {
    pub(super) fn empty(&self)->bool {self.0.is_empty()}
    fn history(&self,owner:&str,id:&str)->&[Completion] {
        self.0.get(owner).and_then(|r|r.get(id)).map_or(&[],Vec::as_slice)
    }

    pub(super) fn observations(&self,owner:&str)->Vec<(&str,usize,u32)> {
        self.0.get(owner).into_iter().flat_map(|r|r.iter()).filter_map(|(id,v)|
            Some((id.as_str(),v.len(),v.last()?.day.try_into().ok()?))).collect()
    }
}

impl InitialWorld {
    fn required_classes(&self,id:&str)->usize {
        (i64::from(self.technologies()[id].research_days)+TERM-1) as usize / TERM as usize
    }

    pub(super) fn classes_mastered(&self,owner:&str,id:&str,day:i64)->bool {
        let terms=self.technology_v2.classes.history(owner,id);
        !terms.is_empty() && SUBJECTS.contains(&id) && terms.len()==self.required_classes(id)
            && terms.last().is_some_and(|s|s.day<=day)
    }

    pub(super) fn pending_class_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        let terms=self.technology_v2.classes.history(owner,id);
        SUBJECTS.contains(&id) && terms.len()+1==self.required_classes(id)
            && terms.last().is_some_and(|s|day-s.day<=TERM && self.population.taught_pools(owner,day)
                .any(|(pool,practical)|pool==s.pool && (id==SUBJECTS[0] || practical)))
    }

    pub(super) fn class_receipts(&self)->impl Iterator<Item=String>+'_ {
        let old=self.technology_v2.classes.0.values().flat_map(|m|m.values().flatten())
            .map(|s|(s.pool.as_str(),&s.course));
        self.population.invoiced_classes().chain(old).filter_map(|(pool,c)|tickets(pool,c)).flatten()
    }

    pub(in crate::formal_bootstrap) fn verified_school_wage(
        pool: &str, instructors: u64, posted: impl Fn(&str) -> Option<i64>,
    ) -> Option<i64> {
        if !(1..=1_000_000).contains(&instructors) { return None; }
        let count = instructors as i64;
        if let Some(pay) = posted(&format!("school-term:{instructors}:{pool}")) {
            return (pay > 0 && pay % count == 0).then_some(pay);
        }
        // Only an exact pool-only reference qualifies for the old hourly rule.
        let pay = posted(pool)?;
        let hours = TERM.checked_mul(LESSON_HOURS_PER_DAY as i64)?.checked_mul(count)?;
        (pay > 0 && pay % hours == 0).then_some(pay)
    }

    pub(in crate::formal_bootstrap) fn verified_invoice(&self,pool:&str,c:&Course,live:bool)->Option<String> {
        let t=c.term.as_ref()?;
        let i=t.invoice.as_ref()?;
        let booked=i.minute/MINUTES_PER_DAY;
        if i.minute<0 || booked+TERM!=c.due || t.instructors==0 || t.instructors>1_000_000
            || c.graduates==0 {return None;}
        let owner=&c.government;
        if t.higher && (booked<=0 || self.political_organization(owner).is_none()
            || !self.held_before_retirement(owner,"public_higher_education",booked-1)){return None;}
        if i.reassigned && !i.factory.as_deref().is_some_and(|site|self.training_site_gone(owner,site)) {return None;}
        if let Some(g)=self.political_organization(owner) {
            if g.founded_minute>i.minute || i.payer!=format!("account:treasury:{owner}") {return None;}
        } else {
            let o=self.organization(owner)?;
            if o.account.as_deref()!=Some(i.payer.as_str()) ||
                self.ledger.registered_account_owner(&i.payer)!=Some(o.firm.as_deref()?) {return None;}
        }
        // The receiving teacher account fixes the purchase center. The paper
        // and coal legs must share the original market, including after a
        // boundary change. Never reassign the old bill via today's catchment.
        let keys=tickets(pool,c)?;
        let market=self.ledger.payment_party(&keys[1],false)?;
        let seller=Ledger::market_account_id(market);
        let teacher=self.ledger.opening_class_account(&i.center,2).ok()?;
        let prefix=if t.supplement {"engineering-school"} else {"school"};
        let batch=format!("{prefix}:{}:{pool}:{}",i.payer,i.minute);
        let ids=self.ledger.payment_batch_ids(&batch)?;
        if ids.len()!=keys.len() || ids.iter().zip(&keys).any(|(id,key)|id.as_str()!=Some(key.as_str())) {return None;}
        let mut total=0_i64;
        for (j,key) in keys.iter().enumerate() {
            let (to,kind)=if j==0 {(&teacher,"wage")} else {(&seller,"goods")};
            let posted=|reference:&str|self.ledger.posted_amount(key,&i.payer,to,kind,reference);
            let amount=if j==0 {Self::verified_school_wage(pool,t.instructors,posted)?} else {posted(pool)?};
            if amount<=0 || self.ledger.payment_minute(key)!=Some(i.minute)
                || live && self.ledger.disputed(key) {return None;}
            total=total.checked_add(amount)?;
        }
        (total==c.paid_centimes).then_some(batch)
    }

    fn class_conditions(&self,s:&Completion,id:&str,owner:&str)->bool {
        let Some(index)=SUBJECTS.iter().position(|&k|k==id) else {return false};
        if s.course.government!=owner || !s.course.completed_instruction(s.day).is_some_and(|a|a[index]) {return false;}
        let start=s.course.due-TERM;
        let row=&self.technologies()[id];
        i64::from(row.available_from)<=crate::calendar::date_at_day(start).0
            && row.prerequisites.iter().all(|k|self.technology_known_by(owner,k,start-1))
            && !self.technology_known_by(owner,id,s.day-1)
    }

    pub(in crate::formal_bootstrap) fn observe_closed_class(&mut self,pool:&str,day:i64,course:Course) {
        if self.verified_invoice(pool,&course,true).is_none() {return;}
        self.record_industrial_placement(pool,day,&course);
        let owner=course.government.clone();
        let sample=Completion{pool:pool.into(),day,course};
        for id in SUBJECTS {
            if self.research_committed_from(&owner,id).is_some() || self.technology_known_by(&owner,id,day)
                || !self.class_conditions(&sample,id,&owner) {continue;}
            let rows=self.technology_v2.classes.history(&owner,id);
            if rows.len()>=self.required_classes(id) || rows.last().is_some_and(|r|
                sample.course.due-TERM<r.day || r.pool!=pool) {continue;}
            self.technology_v2.classes.0.entry(owner).or_default().entry(id.into()).or_default().push(sample);
            break;
        }
    }

    pub(in crate::formal_bootstrap) fn validate_class_studies(&self)->io::Result<()> {
        let bad=||invalid("invalid school term, teaching evidence or sponsor payment");
        let mut batches=BTreeSet::new();
        for (pool,c) in self.population.invoiced_classes() {
            if !batches.insert(self.verified_invoice(pool,c,false).ok_or_else(bad)?) {return Err(bad());}
        }
        for (owner,rows) in &self.technology_v2.classes.0 {
            if rows.is_empty() {return Err(bad());}
            for (id,v) in rows {
                if !SUBJECTS.contains(&id.as_str()) || v.is_empty() {return Err(bad());}
                let n=self.required_classes(id);
                let paid=self.research_committed_from(owner,id);
                if v.len()>n || v.len()==n && paid.is_some()
                    || v.windows(2).any(|w|w[0].pool!=w[1].pool || w[1].course.due.saturating_sub(TERM)<w[0].day)
                    {return Err(bad());}
                for s in v {
                    if s.day< TERM || s.day>self.clock.current_day() || paid.is_some_and(|d|d<s.day)
                        || !batches.insert(self.verified_invoice(&s.pool,&s.course,false).ok_or_else(bad)?)
                        || !self.class_conditions(s,id,owner) {return Err(bad());}
                }
            }
        }
        Ok(())
    }
}
