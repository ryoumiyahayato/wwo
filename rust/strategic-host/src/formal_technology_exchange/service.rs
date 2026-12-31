//! Dated service observations retain an ammunition receipt and the equipment
//! actually present at issue. Later transfers do not change the original payer.
use super::*;
use crate::formal_ledger::Ledger;

const TOPICS:[&str;5]=["service_rifles","quick_firing_field_guns","open_order_tactics","tracked_chassis","early_tanks"];
// Discovery plus four separated acceptances span at least the paid study.
const COUNT:usize=5;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    army:String,
    district:AdminId,
    center:String,
    unit:String,
    day:i64,
    personnel:u64,
    training:u16,
    #[serde(default,skip_serializing_if="Option::is_none")]
    chassis:Option<u32>,
}

impl Issue {
    fn ticket(&self)->String {format!("ordnance:{}:{}:{}:ammunition",self.army,self.day,self.center)}
    fn tickets(&self)->impl Iterator<Item=String>+'_ {
        std::iter::once(self.ticket()).chain(self.chassis.map(|_|format!("ordnance:{}:{}:{}:steel",self.army,self.day,self.center)))
    }

    fn clear(&self,w:&InitialWorld,owner:&str)->bool {
        self.tickets().all(|k|!w.ledger.disputed(&k)) && self.chassis.is_none_or(|n|
            w.chassis_at_drill(owner,&self.center,self.district,self.day,true)==Some(n))
    }

    fn paid(&self,w:&InitialWorld,owner:&str)->bool {
        let Some(market)=w.macro_economy.markets().get(&self.unit) else{return false};
        self.army.strip_prefix("army:").is_some_and(crate::formal_bootstrap::local_id)
            && w.administration().get(self.district).is_some() && w.macro_economy.local.contains_key(&self.center)
            && self.chassis.is_none_or(|n|w.macro_economy.local[&self.center].unit==self.unit
                && w.chassis_at_drill(owner,&self.center,self.district,self.day,false)==Some(n))
            && self.tickets().all(|key|w.ledger.payment_minute(&key)==Some(self.day*MINUTES_PER_DAY)
            && w.ledger.posted_amount(&key,&format!("account:treasury:{owner}"),
                &Ledger::market_account_id(&market.id),"purchase",&self.army).is_some_and(|n|n>0))
    }

    fn interval(&self,days:u16)->i64 {
        // A single issued specialist cannot run parallel comparisons.
        i64::from(days.div_ceil((COUNT-1) as u16))*if self.personnel==1 {2} else {1}
    }
}

#[derive(Default,Serialize,Deserialize)]
#[serde(transparent)]
pub(super) struct Drills(BTreeMap<String,BTreeMap<String,Vec<Issue>>>);

impl Drills {
    pub(super) fn empty(&self)->bool {self.0.is_empty()}

    pub(super) fn mastered(&self,owner:&str,id:&str,day:i64)->bool {
        self.0.get(owner).and_then(|r|r.get(id)).is_some_and(|v|v.len()==COUNT && v[COUNT-1].day<=day)
    }

    pub(super) fn observations(&self,owner:&str)->impl Iterator<Item=(&str,usize,u32)> {
        self.0.get(owner).into_iter().flat_map(|r|r.iter()).filter_map(|(id,v)|
            Some((id.as_str(),v.len(),v.last()?.day.try_into().ok()?)))
    }

    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.0.values().flat_map(|r|r.values().flatten().flat_map(Issue::tickets))
    }
}

impl InitialWorld {
    pub(super) fn pending_service_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        self.technology_v2.drills.0.get(owner).and_then(|r|r.get(id)).is_some_and(|v|
            v.len()+1==COUNT && (0..=crate::formal_bootstrap::ai::REVIEW_DAYS).contains(&(day-v[COUNT-2].day))
                && v.iter().all(|e|e.clear(self,owner)))
    }

    pub(in crate::formal_bootstrap) fn service_observation_allowed(&self,owner:&str,id:&str,day:i64)->bool {
        let row=&self.technologies()[id];
        day>0 && self.political_organization(owner).is_some_and(|g|g.founded_minute<=day*MINUTES_PER_DAY)
            && i64::from(row.available_from)<=crate::calendar::date_at_day(day-1).0
            && self.retained_prerequisites(owner,row,day-1)
            && (id!="open_order_tactics" || self.technology_known_by(owner,"field_telegraph",day-1))
            && !self.technology_known_by(owner,id,day-1)
    }

    pub(in crate::formal_bootstrap) fn observe_service_issue(&mut self,army:&str,sources:&[(String,String,bool)]) {
        let day=self.clock.current_day();
        let a=&self.armies.units[army];
        let owner=a.government.as_str();
        let rows=self.technology_v2.drills.0.get(owner);
        if a.ordnance.last_day!=Some(day) || !a.ordnance.last_bought_milli.get("ammunition").is_some_and(|&n|n>0)
            || rows.is_some_and(|r|r.values().any(|v|v.last().is_some_and(|e|e.day>=day))) {return;}
        let Some(observers)=self.service_observers(army) else{return};
        let Some(district)=self.deployed_district(a) else{return};
        for (i,id) in TOPICS.into_iter().enumerate() {
            if observers.get(i)==Some(&0) || self.research_committed_from(owner,id).is_some()
                || !self.service_observation_allowed(owner,id,day) || self.technology_known_by(owner,id,day) {continue;}
            if let Some(v)=rows.and_then(|r|r.get(id)) {
                if v.len()>=COUNT || v.last().is_some_and(|e|day-e.day<e.interval(self.technologies()[id].research_days))
                    || v.iter().any(|e|!e.clear(self,owner)) {continue;}
            }
            for (unit,center,_) in sources {
                let (chassis,personnel)=if let Some(&n)=observers.get(i) {(None,n)} else {
                    let Some((serial,n))=self.chassis_drill_crew(army,center,district,id=="early_tanks") else {continue};
                    (Some(serial),n)
                };
                let issue=Issue{army:army.into(),district,unit:unit.clone(),center:center.clone(),day,
                    training:a.condition.organization_bp,personnel,chassis};
                if !issue.paid(self,owner) || !issue.clear(self,owner) {continue;}
                self.technology_v2.drills.0.entry(owner.into()).or_default().entry(id.into()).or_default().push(issue);
                return;
            }
        }
    }

    pub(in crate::formal_bootstrap) fn validate_service_issues(&self)->io::Result<()> {
        self.validate_naval_practice()?;
        let bad=||invalid("invalid service practice or ammunition payment");
        for (owner,rows) in &self.technology_v2.drills.0 {
            let mut days=BTreeSet::new();
            if rows.is_empty() {return Err(bad());}
            for (id,v) in rows {
                if !TOPICS.contains(&id.as_str()) || v.is_empty() || v.len()>COUNT {return Err(bad());}
                let paid=self.research_committed_from(owner,id);
                if paid.is_some() && v.len()==COUNT {return Err(bad());}
                for (i,e) in v.iter().enumerate() {
                    if e.day<=0 || e.day>self.clock.current_day() || !days.insert(e.day)
                        || paid.is_some_and(|d|d<e.day) || !self.service_observation_allowed(owner,id,e.day)
                        || !e.paid(self,owner) || e.personnel==0 || e.training>10_000
                        || e.chassis.is_some()!=matches!(id.as_str(),"tracked_chassis"|"early_tanks")
                        || id=="early_tanks" && e.personnel!=6
                        || e.training<(if id=="open_order_tactics" || id=="early_tanks" {7500} else {5000})
                        || i>0 && e.day-v[i-1].day<v[i-1].interval(self.technologies()[id].research_days)
                    {return Err(bad());}
                }
            }
        }
        Ok(())
    }
}
