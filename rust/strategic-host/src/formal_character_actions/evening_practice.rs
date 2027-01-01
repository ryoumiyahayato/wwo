// One paid teaching allocation, one verified worker shift and one actual
// meeting. The pupil's work ticket stays with the wage ledger. Later job
// changes, literacy gains and changes of coordinator do not rewrite it.
use super::*;

pub(super) const SCHOOL:&str="workers_evening_schools";
pub(super) const ADULT:&str="adult_literacy";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Meeting {
    pub(super) day:i64,
    pub(super) tutor:String,
    pub(super) worker:String,
    job:String,
}

pub(in crate::formal_bootstrap) struct Planned {
    owner:String,
    subject:&'static str,
    issue:Reading,
    meeting:Meeting,
}

fn gap(topic:&str)->i64 {if topic==SCHOOL {7} else {14}}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn retain_evening_work(&self,live:&mut crate::formal_ledger::Retention){
        for rows in self.character_actions.print_studies.values(){
            for m in rows.values().flatten().filter_map(|s|s.class.as_ref()){
                live.references.insert(format!("work:{}:{}:{}",m.day,m.worker,m.job));
            }
        }
    }

    pub(in super::super) fn plan_evening_study(&self,owner:&str,r:&Reading,day:i64,
        tutor:&str,worker:&str,job:&str,trained:bool)->Option<Planned>{
        let subject=if trained {ADULT} else {SCHOOL};
        let prior=self.sales(owner,subject);
        if prior.len()>=COUNT || prior.last().is_some_and(|p|day-p.day()<gap(subject) || p.issue.minute>=r.minute)
            || r.pool.is_none() || r.teaching.unwrap_or(0)<=0 || r.tickets().iter().any(|t|self.ledger.disputed(t))
            || !self.print_conditions(owner,subject,r.minute/MINUTES_PER_DAY)
            || self.technology_known_by(owner,subject,day-1) || self.research_committed_from(owner,subject).is_some()
            || self.wages.dock_pay(worker,job,day).is_none()
            || self.work_opening.job(job).is_none() || prior.iter().flat_map(Sale::tickets).any(|t|self.ledger.disputed(&t))
        {return None;}
        Some(Planned{owner:owner.into(),subject,issue:r.clone(),meeting:Meeting{
            day,tutor:tutor.into(),worker:worker.into(),job:job.into()}})
    }

    pub(in crate::formal_bootstrap) fn close_evening_study(&mut self,plans:Vec<Planned>){
        self.close_illustrated_proofs();
        for Planned{owner,subject,issue,meeting} in plans {
            if self.character.system.death(&meeting.tutor).is_some() || self.character.system.death(&meeting.worker).is_some()
                || self.civic_retired(&owner) || self.research_committed_from(&owner,subject).is_some()
                || self.technology_known_by(&owner,subject,meeting.day){continue;}
            let sale=Sale{buyer:owner.clone(),issue,example:None,class:Some(meeting),proof:None};
            let Some(p)=self.historical_sale(&owner,&sale.issue) else{continue};
            if !self.valid_evening_close(&owner,subject,&sale,p,self.sales(&owner,subject).last()){continue;}
            self.character_actions.print_studies.entry(owner).or_default().entry(subject.into()).or_default().push(sale);
        }
    }

    pub(super) fn valid_evening_close(&self,owner:&str,topic:&str,sale:&Sale,p:&Publication,prior:Option<&Sale>)->bool {
        let Some(m)=sale.class.as_ref() else{return false};
        let Some(close)=m.day.checked_mul(MINUTES_PER_DAY).filter(|&n|n>0 && n<=self.clock.snapshot().total_minutes) else{return false};
        let r=&sale.issue;
        owner==sale.buyer && sale.example.is_none() && r.teaching.unwrap_or(0)>0
            && r.live(close-1) && r.minute<=close-120 && m.worker!=m.tutor && m.tutor!=p.editor && m.worker!=p.editor
            && self.identities.contains_key(&m.tutor) && self.identities.contains_key(&m.worker)
            && self.work_opening.job(&m.job).is_some_and(|j|j.place==p.place)
            && self.wages.dock_pay(&m.worker,&m.job,m.day).is_some()
            && self.civic_retirement(owner).map_or_else(||self.organization(owner)
                .is_some_and(|o|o.kind==crate::formal_bootstrap::organization_registration::OrganizationKind::LaborUnion),
                |x|x.day>=m.day)
            && self.print_conditions(owner,topic,r.minute/MINUTES_PER_DAY)
            && prior.is_none_or(|last|r.minute>last.issue.minute && m.day-last.day()>=gap(topic))
    }
}
