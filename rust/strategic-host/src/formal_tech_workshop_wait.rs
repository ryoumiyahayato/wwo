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
    // A final accepted shift is also a discovery. Give that shift to the
    // original contract only if it had priority before the queue ran.
    fn record_shop_return(&mut self,day:i64,eligible:bool,last:Option<i64>,learned:bool)->bool {
        let Some(c)=self.automatic_shop.as_mut().filter(|c|c.waiting() && c.learned.is_none()) else {return false};
        if !eligible || last!=Some(day) {
            if learned {c.learned=Some(day);}
            return false;
        }
        c.gaps.last_mut().unwrap().accepted=Some(day);
        self.active=Some(Project{technology:c.subject.clone(),start_day:self.appropriations[&c.subject].start_day,
            workshop_required:true});
        true
    }

    fn finish_accepted_shop(&mut self,day:i64) {
        let p=self.active.as_ref().expect("accepted workshop");
        self.workshop_starts.insert(p.technology.clone(),p.start_day);
        self.finish_project(day);
    }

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
            // A returning shift occupies (day - 1, day]. The ordinary close
            // may just have freed this slot at the end of that interval.
            || s.completed.values().any(|&end|end>=day) || self.dated_holder_learning(owner,id,day)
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

    // Decide eligibility before the last acceptance can itself confer mastery.
    pub(in crate::formal_bootstrap) fn pending_workshop_returns(&self,day:i64)->BTreeSet<String> {
        self.technology.research.iter().filter_map(|(owner,s)| {
            let c=s.automatic_shop.as_ref()?;
            self.returning_workshop(owner,&c.subject,day).map(|_|owner.clone())
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn close_workshop_research(&mut self,day:i64,returns:&BTreeSet<String>) {
        let mut changes=Vec::new();
        for (owner,s) in &self.technology.research {
            let Some(c)=s.automatic_shop.as_ref().filter(|c|c.waiting() && c.learned.is_none()) else {continue;};
            let last=self.workshop_days(owner,&c.subject).last().copied();
            let learned=self.dated_holder_learning(owner,&c.subject,day);
            if last==Some(day) || learned {changes.push((owner.clone(),last,learned));}
        }
        for (owner,last,learned) in changes {
            let s=self.technology.research.get_mut(&owner).unwrap();
            if s.record_shop_return(day,returns.contains(&owner),last,learned) {
                self.withdraw_proposals(&owner);
            }
        }
        for (owner,s) in &mut self.technology.research {
            let Some(p)=s.active.as_ref().filter(|p|p.workshop_required && day>p.start_day) else {continue};
            let verified=if s.legacy_unreceipted.contains(&p.technology) {
                self.technology_v2.workshop_verified(owner,&p.technology,day)
            } else {
                self.technology_v2.earned_workshop_on(owner,&p.technology,day)
            };
            if verified {s.finish_accepted_shop(day);}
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn v164_paid_shop_keeps_its_shift_requirement_across_restore() -> io::Result<()> {
        let mut w=WorldBootstrap::load()?.create("german_empire")?;
        let id="machine_tools";
        let fee=i64::from(w.technologies()[id].research_days);
        let (owner,firm)=w.industrial_plants().find_map(|(p,_)| {
            let owner=p.organization();
            let eligible=w.shop_process_matches(&owner,id) && w.research_slot_available(&owner,false)
                && w.research_funding(&owner).is_ok_and(|(_,_,cash)|cash>=fee)
                && w.eligible_research(&owner).any(|(key,_,_)|key==id);
            eligible.then(||(owner,p.firm()))
        }).expect("operating machine works with a funded research slot");
        let cash=|w:&InitialWorld| w.ledger.default_account(&firm).unwrap().available;
        let before=cash(&w);
        w.start_research(&owner,id)?;
        let start=w.research_progress(&owner).unwrap().start_day;
        let saved=serde_json::to_value(&w.technology.research)?;
        let mut stripped=saved.clone();
        stripped[&owner]["active"].as_object_mut().unwrap().remove("workshop_required");
        assert!(w.restore_research(serde_json::from_value(stripped)?).is_err());
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.restore_research(serde_json::from_value(saved.clone())?)?;
        let due=start+fee;
        w.clock.advance_minutes((due-w.clock.current_day())*MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        w.close_workshop_research(due,&BTreeSet::new());
        assert!(w.paid_workshop_priority(&owner,id,None).is_some());
        assert!(!w.technology_known_by(&owner,id,due));
        let mut forged:ResearchBook=serde_json::from_value(saved)?;
        forged.get_mut(&owner).unwrap().finish_project(due);
        assert!(w.restore_research(forged).is_err());
        w.mark_automatic_workshop(&owner,id);
        w.review_workshop_wait(&owner,due);
        assert!(w.technology.research[&owner].shop_waiting_for(id));
        let waiting=serde_json::to_value(&w.technology.research)?;
        w.restore_research(serde_json::from_value(waiting)?)?;
        assert_eq!(cash(&w),before-fee);
        Ok(())
    }

    #[test]
    fn v164_shop_returns_only_on_its_own_new_acceptance() {
        // Contract transitions alone. No workshop evidence is written to a world.
        let id="machine_tools";
        let waiting=|| {
            let mut s=OwnerResearch::default();
            s.appropriations.insert(id.into(),Appropriation{payment:"original".into(),payer:"payer".into(),
                market:"market".into(),start_day:1,joint:None,trial:None});
            s.automatic_shop=Some(Contract{subject:id.into(),payment:"original".into(),
                gaps:vec![Gap{released:60,accepted:None}],learned:None});
            s
        };
        let mut s=waiting();
        assert!(!s.record_shop_return(65,true,Some(59),false));
        assert!(s.record_shop_return(65,true,Some(65),false));
        assert_eq!(s.active.as_ref().unwrap().start_day,1);
        assert_eq!(s.shop_idle_days(id),4);
        assert!(!s.record_shop_return(65,true,Some(65),false));

        let mut last=waiting();
        assert!(last.record_shop_return(65,true,Some(65),true));
        last.finish_accepted_shop(65);
        assert_eq!((last.workshop_starts[id],last.completed[id]),(1,65));
        assert_eq!(last.appropriations[id].payment,"original");
        assert!(last.active.is_none() && last.automatic_shop.as_ref().unwrap().learned.is_none());

        let mut independent=waiting();
        assert!(!independent.record_shop_return(65,false,Some(65),true));
        assert_eq!(independent.automatic_shop.unwrap().learned,Some(65));
        assert!(independent.active.is_none() && independent.completed.is_empty());
    }
}
