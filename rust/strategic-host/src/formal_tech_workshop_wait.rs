//! A paid shop keeps its original invoice while its mentor slot is idle.
//! Only a real acceptance creates another occupied interval.
use super::*;
use crate::formal_bootstrap::market_party::OrgId;

const DELAY:i64=2*crate::formal_bootstrap::ai::REVIEW_DAYS;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Gap {
    released:i64,
    // The accepted shift covers (day - 1, day].
    accepted:Option<i64>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contract {
    subject:String,
    payment:String,
    gaps:Vec<Gap>,
    learned:Option<i64>,
}

impl Contract {
    fn waiting(&self)->bool {self.gaps.last().is_some_and(|g|g.accepted.is_none())}
}

impl OwnerResearch {
    pub(super) fn scheduled_shop(&self,id:&str)->bool {
        self.automatic_shop.as_ref().is_some_and(|c|c.subject==id)
    }
    pub(super) fn shop_waiting_for(&self,id:&str)->bool {
        self.automatic_shop.as_ref().is_some_and(|c|c.subject==id && c.waiting())
    }
    pub(super) fn clear_automatic_shop(&mut self,id:&str) {
        if self.scheduled_shop(id) {self.automatic_shop=None;}
    }
    pub(super) fn shop_idle_days(&self,id:&str)->i64 {
        self.automatic_shop.as_ref().filter(|c|c.subject==id)
            .map_or(0,|c|c.gaps.iter().filter_map(|g|g.accepted.map(|d|d-1-g.released)).sum())
    }
    pub(super) fn append_shop_intervals<'a>(&self,out:&mut Vec<(i64,i64,&'a Technology)>,
        catalog:&'a TechnologyCatalog,day:i64) {
        let Some(c)=&self.automatic_shop else {return;};
        let row=&catalog.technologies[&c.subject];
        let mut start=self.appropriations[&c.subject].start_day;
        for gap in &c.gaps {
            out.push((start,gap.released,row));
            let Some(first)=gap.accepted else {return;};
            start=first-1;
        }
        out.push((start,self.completed.get(&c.subject).copied().unwrap_or(day+1),row));
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn mark_automatic_workshop(&mut self,owner:&str,id:&str) {
        let Some(s)=self.technology.research.get_mut(owner) else {return;};
        if s.automatic_shop.is_some() || s.active.as_ref().is_none_or(|p|p.technology!=id || !p.workshop_required)
            || s.joint().is_some() {return;}
        s.automatic_shop=Some(Contract{subject:id.into(),payment:s.appropriations[id].payment.clone(),
            gaps:Vec::new(),learned:None});
    }

    // Queue priority only. It does not authorize a patent purchase, create
    // another job or consume a seat if the shift fails to clear.
    pub(in crate::formal_bootstrap) fn returning_workshop(&self,owner:&str,id:&str,day:i64)->Option<i64> {
        let s=self.technology.research.get(owner)?;
        let c=s.automatic_shop.as_ref()?;
        if c.subject!=id || !c.waiting() || c.learned.is_some() || c.gaps.last()?.released>=day
            || s.autonomous_research_paused || s.pause_after_project || s.active.is_some()
            || self.patent_request(owner).is_some() || !self.research_slot_available(owner,false)
            || !self.organization_operating(owner) || self.org_registry.allocation.stopped(owner,"production")
            || self.ledger.disputed(&c.payment) {return None;}
        let org=self.organization(owner)?;
        let f=org.firm.as_deref()?;
        let p=self.funded_site_base(f)?;
        let actor=self.org_registry.office_person(&OrgId::new(owner).ok()?).or_else(||org.principal()).unwrap_or(owner);
        let r=s.appropriations.get(id)?;
        if self.maintenance_principal(p)?!=(owner.to_owned(),f.to_owned())
            || self.enterprises.stopped.contains(f) || self.enterprises.industry_restart_limits.contains_key(f)
            || !self.enterprise_consent(owner,actor) || actor!=owner && !self.personal_signature_available(actor)
            || self.wages.unpaid_for(&r.payer)>0 || r.payment!=c.payment
            || !self.verify_appropriation(owner,id,r,r.start_day) {return None;}
        self.ledger.payment_minute(&r.payment)
    }

    // Called before an institution can spend on another subject.
    pub(in crate::formal_bootstrap) fn review_workshop_wait(&mut self,owner:&str,day:i64)->bool {
        let Some(s)=self.technology.research.get(owner) else {return false;};
        let Some(c)=&s.automatic_shop else {return false;};
        if s.pause_after_project || c.learned.is_some() || s.completed.contains_key(&c.subject) {return false;}
        if c.waiting() {
            return self.returning_workshop(owner,&c.subject,day).is_some() && self.workshop_block(owner).is_none();
        }
        let Some(p)=s.active.as_ref().filter(|p|p.technology==c.subject && p.workshop_required) else {return false;};
        let last=self.workshop_days(owner,&c.subject).last().copied().unwrap_or(0).max(p.start_day);
        if day-last<DELAY || self.workshop_block(owner).is_none()
            || self.paid_workshop_priority(owner,&c.subject,None).is_none() {return false;}
        let s=self.technology.research.get_mut(owner).unwrap();
        s.automatic_shop.as_mut().unwrap().gaps.push(Gap{released:day,accepted:None});
        s.active=None;
        false
    }

    pub(super) fn accept_returning_workshops(&mut self,day:i64) {
        let mut changes=Vec::new();
        for (owner,s) in &self.technology.research {
            let Some(c)=s.automatic_shop.as_ref().filter(|c|c.waiting() && c.learned.is_none()) else {continue;};
            if self.dated_holder_learning(owner,&c.subject,day) {
                changes.push((owner.clone(),true));
            } else if self.workshop_days(owner,&c.subject).last()==Some(&day)
                && self.returning_workshop(owner,&c.subject,day).is_some() {
                changes.push((owner.clone(),false));
            }
        }
        for (owner,learned) in changes {
            if !learned {self.withdraw_proposals(&owner);}
            let s=self.technology.research.get_mut(&owner).unwrap();
            let c=s.automatic_shop.as_mut().unwrap();
            if learned {c.learned=Some(day);continue;}
            c.gaps.last_mut().unwrap().accepted=Some(day);
            s.active=Some(Project{technology:c.subject.clone(),start_day:s.appropriations[&c.subject].start_day,
                workshop_required:true});
        }
    }

    pub(super) fn validate_shop_wait(&self,owner:&str,s:&OwnerResearch,day:i64)->io::Result<()> {
        let Some(c)=&s.automatic_shop else {return Ok(());};
        let id=c.subject.as_str();
        let bad=||invalid("自主工场研究的原单、停排区间或验收班不符");
        let r=s.appropriations.get(id).ok_or_else(bad)?;
        let active=s.active.as_ref().filter(|p|p.technology==id);
        let finished=s.completed.get(id).copied();
        if !self.shop_process_matches(owner,id) || r.joint.is_some() || r.payment!=c.payment
            || !self.verify_appropriation(owner,id,r,r.start_day)
            || self.technology.catalog.opening.get(owner).is_some_and(|o|o.unlocked.contains(id))
            || c.gaps.len()>4 || c.waiting() && (active.is_some() || finished.is_some())
            || !c.waiting() && (active.is_some()==finished.is_some())
            || active.is_some_and(|p|!p.workshop_required || p.start_day!=r.start_day)
            || finished.is_some() && s.workshop_starts.get(id)!=Some(&r.start_day)
            || c.learned.is_some() && !c.waiting() {return Err(bad());}
        let seals=self.workshop_days(owner,id);
        let mut start=r.start_day;
        for (i,gap) in c.gaps.iter().enumerate() {
            let latest=seals.iter().copied().filter(|&d|d<=gap.released).max().unwrap_or(0).max(start);
            if !(0..=day).contains(&gap.released) || gap.released-latest<DELAY
                || self.technology_v2.earned_workshop_on(owner,id,gap.released) {return Err(bad());}
            if let Some(d)=gap.accepted {
                if d<=gap.released || d>day || !seals.contains(&d)
                    || finished.is_some_and(|end|end<d) {return Err(bad());}
                start=d;
            } else if i+1!=c.gaps.len() {return Err(bad());}
        }
        if let Some(d)=c.learned {
            if d>day || d<=c.gaps.last().ok_or_else(bad)?.released
                || !self.dated_holder_learning(owner,id,d) {return Err(bad());}
        }
        Ok(())
    }

    pub(super) fn shop_wait_note(&self,owner:&str,category:Category)->Option<String> {
        let s=self.technology.research.get(owner)?;
        let c=s.automatic_shop.as_ref().filter(|c|c.waiting())?;
        let row=self.technologies().get(&c.subject)?;
        if row.category!=category {return None;}
        if let Some(d)=c.learned {
            return Some(format!("{} · 第{d}日已独立掌握，原工场研究款归档。",row.name));
        }
        let reason=if s.autonomous_research_paused {"已停止自主研究"}
            else if s.active.is_some() || !self.research_slot_available(owner,false) {"执行名额已用"}
            else if let Some(block)=self.workshop_block(owner) {block}
            else if self.returning_workshop(owner,&c.subject,self.clock.current_day()).is_none() {"待复核原授权与付款"}
            else {"等待下一班实际验收"};
        Some(format!("{} · 第{}日起暂缓 · {} · 已验收{}班。原厂授权、名额和导师齐备后，按原款优先续班。",
            row.name,c.gaps.last()?.released,reason,self.workshop_acceptances(owner,&c.subject).0))
    }
}
