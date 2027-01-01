use super::*;

const TOPIC:&str="secret_ballots";

// Terms attach to the whole slate when the first nomination is filed.
// A subsequent amendment never displaces an existing signed commitment.
pub(super) fn rule(motions:&[Motion],day:i64)->Option<&Motion>{
    motions.iter().filter(|m|m.stage==Stage::Completed && matches!(m.measure,Measure::Secrecy(_))
        && m.closed.is_some_and(|d|d<day)).max_by_key(|m|(m.closed,m.number))
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn secret_ballot_site(&self,owner:&str)->bool{
        let Ok(id)=OrgId::new(owner) else{return false};
        let Some(body)=self.delegation_body(&id) else{return false};
        let Ok(row)=self.meeting_body(&id) else{return false};
        if row.charter().succession!=Succession::Election || !self.can_propose_appointment(&id)
            || self.org_registry.reform_movement(&id).is_some()
            || row.affiliation().is_some_and(|a|a.terms.grants(SuperiorRight::Charter))
            || self.constituency(&id,Power::Members).iter().filter(|(_,n)|*n>0).count()<2
            || !(0..row.factions().len()).any(|i|self.faction_chair(&id,i).is_some_and(|p|self.personal_signature_available(p)))
                && !body.participation.iter().any(|(p,a)|a.joined.is_some_and(|s|self.represents_faction(&id,s,p)))
        {return false;}
        self.office_candidates(&id).into_iter().any(|p|{
            let vote=Measure::Appoint(p);
            self.measure_basis(&id,&vote).ok()==Some(Power::Members) && self.check_business(&id,&vote).is_ok()
        })
    }

    pub(super) fn secret_rule_change(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day())
            || !self.secret_ballot_site(id.as_str()){return None;}
        let current=rule(self.organization_motions(id),i64::MAX);
        Some(Measure::Secrecy(!current.is_some_and(|m|m.measure==Measure::Secrecy(true))))
    }

    pub(super) fn ballot_authority(&self,id:&OrgId,basis:Power,measure:&Measure,decide:i64)->Option<u64>{
        if basis!=Power::Members || !matches!(measure,Measure::Appoint(_)){return None;}
        let motions=self.organization_motions(id);
        if let Some(first)=motions.iter().find(|m|m.stage.open() && matches!(m.measure,Measure::Appoint(_)) && m.decide==decide){
            return first.secret;
        }
        if self.meeting_body(id).ok()?.charter().succession!=Succession::Election{return None;}
        rule(motions,self.clock.current_day()).filter(|m|m.measure==Measure::Secrecy(true)).map(|m|m.number)
    }

    pub(super) fn valid_secrecy(&self,id:&OrgId,body:&Chamber,m:&Motion)->bool{
        if matches!(m.measure,Measure::Secrecy(_)) && (m.basis!=Power::Members
            || !self.held_before_retirement(id.as_str(),TOPIC,m.opened)
            || m.stage==Stage::Completed && (!m.tally.carried(true) || m.closed.is_none_or(|day|day<m.implementation_day()))){return false;}
        let Some(n)=m.secret else{return true};
        m.basis==Power::Members && matches!(m.measure,Measure::Appoint(_))
            && m.stances.iter().all(|s|m.stage.open() && !s.agreement)
            && m.faction_votes==[None;4] && body.motions.iter().any(|a|a.number==n && n<m.number
                && a.measure==Measure::Secrecy(true) && a.stage==Stage::Completed && a.closed.is_some_and(|d|d<m.opened))
    }

    pub(super) fn secret_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        let motions=self.organization_motions(id);
        if let Some(r)=rule(motions,i64::MAX).filter(|r|r.measure==Measure::Secrecy(true)){
            out.installed(TOPIC,r.closed.unwrap(),format!("会员决议 #{}",r.number),"次日起新提名适用秘密投票");
        }
        for m in motions.iter().filter(|m|m.secret.is_some() && !m.stage.open() && m.tally.total()>0){
            out.used(TOPIC,m.decide,format!("负责人候选案 #{}",m.number),1,"次汇总计票");
        }
    }
}
