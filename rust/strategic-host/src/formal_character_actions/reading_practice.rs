//! A discovery and four later local closes. Keep the actual sale and paper
//! payments even after the detailed weekly issue log rolls out of history.
use super::*;

#[path="evening_practice.rs"]
pub(super) mod classroom;
use classroom::{ADULT,SCHOOL};
const PRESS:&str="cheap_press";
const LIBRARY:&str="public_libraries";
const COUNT:usize=5;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Sale {
    buyer:String,
    issue:Reading,
    #[serde(default,skip_serializing_if="Option::is_none")]
    example:Option<Reading>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    class:Option<classroom::Meeting>,
}

impl Reading {
    pub(super) fn tickets(&self)->[String;2] {
        [format!("organization_fund:{}",self.order()),
            format!("purchase:character-press:{}:{}",self.publication,self.minute)]
    }
}

impl Sale {
    fn tickets(&self)->impl Iterator<Item=String> + '_ {
        self.issue.tickets().into_iter().chain(self.example.iter().flat_map(Reading::tickets))
    }
    fn day(&self)->i64 {self.class.as_ref().map_or(self.issue.minute/MINUTES_PER_DAY,|m|m.day)}

    // Small circulations take another issue to compare. A current local
    // example can remove that delay only, never the four/eight week floor.
    fn interval(&self,id:&str)->i64 {
        let weeks=if id==PRESS {1} else {2};
        ISSUE_INTERVAL*(weeks+i64::from(self.issue.readers<4 && self.example.is_none()))
    }
}

impl InitialWorld {
    fn sales(&self,owner:&str,id:&str)->&[Sale] {
        self.character_actions.print_studies.get(owner).and_then(|rows|rows.get(id))
            .map_or(&[],Vec::as_slice)
    }

    pub(in crate::formal_bootstrap) fn reading_mastered(&self,owner:&str,id:&str,day:i64)->bool {
        if !matches!(id,PRESS|LIBRARY|SCHOOL|ADULT) {return false;}
        let v=self.sales(owner,id);
        v.len()==COUNT && v[COUNT-1].day()<=day
    }

    pub(in crate::formal_bootstrap) fn print_receipts(&self)->impl Iterator<Item=String> + '_ {
        self.character_actions.print_studies.values().flat_map(|rows|rows.values().flatten().flat_map(Sale::tickets)).chain(self.guest_receipts()).chain(self.wire_receipts()).chain(self.daily_receipts()).chain(self.postal_receipts()).chain(self.arts_receipts())
    }

    pub(in crate::formal_bootstrap) fn print_evidence(&self,owner:&str)
        -> Vec<(&'static str,usize,u32,(&'static str,&'static str))> {
        [PRESS,LIBRARY,SCHOOL,ADULT].into_iter().filter_map(|id|{
            let v=self.sales(owner,id);
            Some((id,v.len(),v.last()?.day().try_into().ok()?,
                (match id {SCHOOL=>"在岗会员教材试排",ADULT=>"实到成年工人授课",PRESS=>"本地公刊实售",_=>"本地付费轮阅"},"期")))
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn pending_print_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        let v=self.sales(owner,id);
        v.len()==COUNT-1 && (0..=if matches!(id,PRESS|SCHOOL) {14} else {21}).contains(&(day-v[COUNT-2].day()))
            && v.iter().flat_map(Sale::tickets).all(|t|!self.ledger.disputed(&t))
    }

    // Rotate the first seat among the local literate members each week.
    // A reference requires a seat in this paid allocation, not just membership.
    fn editor_copy(&self,p:&Publication,now:i64)->Option<Reading> {
        let (r,source)=self.reading_at(&p.organization,now)?;
        if r.minute>=now || !r.cheap && r.report.is_none() || source.place!=p.place || source.closed {return None;}
        self.seated_readers(&p.organization,r,source)?.contains(&p.editor.as_str()).then(||r.clone())
    }
    fn print_conditions(&self,owner:&str,id:&str,day:i64)->bool {
        let row=&self.technologies()[id];
        day>0 && i64::from(row.available_from)<=crate::calendar::date_at_day(day-1).0
            && self.retained_prerequisites(owner,row,day-1)
    }

    pub(super) fn observe_print_sale(&mut self,buyer:&str,p:&Publication,r:&Reading) {
        let day=r.minute/MINUTES_PER_DAY;
        if self.character_actions.publications.get(&r.publication).is_none_or(|live|!self.printed_public_issue(live,r.minute))
            || r.tickets().iter().any(|t|self.ledger.disputed(t) || self.ledger.payment_minute(t)!=Some(r.minute)) {return;}
        for (owner,id) in [(p.organization.as_str(),PRESS),(buyer,LIBRARY)] {
            if self.organization(owner).is_none_or(|o|!o.kind.accepts_members())
                || self.technology_known_by(owner,id,day) || self.research_committed_from(owner,id).is_some()
                || !self.print_conditions(owner,id,day)
                || id==PRESS && self.current_place(&p.editor)!=Some(p.place.as_str())
                || id==LIBRARY && r.readers<2 {continue;}
            let past=self.sales(owner,id);
            if past.len()>=COUNT || past.iter().flat_map(Sale::tickets).any(|t|self.ledger.disputed(&t)) {continue;}
            let mut sale=Sale {buyer:buyer.into(),issue:r.clone(),class:None,example:None};
            if let Some(last)=past.last() {
                let gap=r.minute-last.issue.minute;
                if gap<sale.interval(id) && id==PRESS && gap>=ISSUE_INTERVAL {
                    sale.example=self.editor_copy(p,r.minute);
                }
                if gap<sale.interval(id) {continue;}
            }
            self.character_actions.print_studies.entry(owner.into()).or_default().entry(id.into()).or_default().push(sale);
        }
    }

    pub(super) fn historical_sale(&self,buyer:&str,r:&Reading)->Option<&Publication> {
        let p=self.character_actions.publications.get(&r.publication)?;
        let day=r.minute/MINUTES_PER_DAY;
        let [transfer,paper]=r.tickets();
        let paid=self.ledger.payment(&paper)?;
        let (run,price)=paid_edition(p.paper_milli,paid.amount,r.cheap)?;
        let from=self.organization_fund(buyer)?;
        let to=self.organization_fund(&p.organization)?;
        if p.founded_minute<0 || r.minute<=p.founded_minute || r.minute>=p.next_issue_minute || r.minute>self.clock.snapshot().total_minutes
            || (r.minute-p.founded_minute)%ISSUE_INTERVAL!=0 || p.underground || buyer==p.organization
            || paid.minute!=r.minute || !self.ledger.has_purchase(&p.editor,paper.strip_prefix("purchase:")?)
            || self.ledger.payment_minute(&transfer)!=Some(r.minute)
            || r.offset<0 || r.copies<=0 || r.copies>run || r.offset>run-r.copies || price!=r.price
            || r.readers<r.copies || r.readers!=r.pool?.min(r.copies*if r.room {2} else {1})
            || r.teaching.is_some_and(|n|n<=0 || n>r.copies)
            || !self.ledger.has_payment(&transfer,from.account_id,to.account_id,price.checked_mul(r.copies)?,
                "asset_trade",&format!("organization_transfer:{buyer}"))
            || r.cheap!=self.held_before_retirement(&p.organization,PRESS,day-1)
            || r.room!=self.held_before_retirement(buyer,LIBRARY,day-1)
            || r.memoir.is_some_and(|m|m.edition!=r.minute || !self.memoir_valid(p,m))
            || r.report.is_some() && !self.held_before_retirement(&p.organization,"investigative_reporting",day-1)
        {return None;}
        for id in [buyer,p.organization.as_str()] {
            if self.civic_retirement(id).map_or_else(||self.organization(id).is_none_or(|o|o.place!=p.place),|x|x.day<day)
                {return None;}
        }
        Some(p)
    }

    pub(super) fn validate_print_studies(&self)->io::Result<()> {
        let bad=||invalid("invalid paid press or local circulation evidence");
        let mut observed=std::collections::BTreeSet::new();
        for (owner,rows) in &self.character_actions.print_studies {
            if rows.is_empty() || !self.civic_retired(owner) && self.organization(owner).is_none_or(|o|!o.kind.accepts_members())
                {return Err(bad());}
            for (key,v) in rows {
                let id=key.as_str();
                if !matches!(id,PRESS|LIBRARY|SCHOOL|ADULT) || v.is_empty() || v.len()>COUNT {return Err(bad());}
                let paid=self.research_committed_from(owner,id);
                let mut previous=None;
                let mut prior=None;
                for sale in v {
                    let r=&sale.issue;
                    let p=self.historical_sale(&sale.buyer,r).ok_or_else(bad)?;
                    if matches!(id,SCHOOL|ADULT) {
                        if !self.valid_evening_close(owner,id,sale,p,previous)
                            || paid.is_some_and(|start|start<sale.day() || v.len()==COUNT) {return Err(bad());}
                        let m=sale.class.as_ref().ok_or_else(bad)?;
                        if !observed.insert((m.day,&m.worker)) || !observed.insert((m.day,&m.tutor)){return Err(bad());}
                        previous=Some(sale);
                        continue;
                    }
                    if sale.class.is_some(){return Err(bad());}
                    if id==PRESS && p.organization!=*owner || id==LIBRARY && (sale.buyer!=*owner || r.readers<2)
                        || prior.is_some_and(|last:i64|r.minute-last<sale.interval(id))
                        || !self.print_conditions(owner,id,sale.day())
                        || paid.is_some_and(|start|start<sale.day() || v.len()==COUNT) {return Err(bad());}
                    if let Some(ex)=&sale.example {
                        if id!=PRESS || prior.is_none() || ex.minute>=r.minute || !ex.live(r.minute)
                            || !ex.cheap && ex.report.is_none() || self.historical_sale(owner,ex).is_none_or(|s|s.place!=p.place)
                            {return Err(bad());}
                    }
                    prior=Some(r.minute);
                }
            }
        }
        Ok(())
    }
}
