//! A new decision applies to purchases from the following day.
use super::*;
const TOPIC:&str="mother_tongue_education";

pub(super) fn rule(motions:&[Motion],day:i64)->Option<&Motion>{
    motions.iter().filter(|m|matches!(m.measure,Measure::Bilingual(_)) && m.stage==Stage::Completed
        && m.closed.is_some_and(|d|d<day)).max_by_key(|m|(m.closed,m.number))
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn can_vote_bilingual(&self,owner:&str)->bool{
        let Ok(id)=OrgId::new(owner) else{return false};
        self.meeting_body(&id).is_ok_and(|r|r.kind().is_government())
            && self.constituency(&id,Power::Members).iter().filter(|(_,w)|*w>0).count()>=2
    }
    pub(super) fn bilingual_agenda(&self,id:&OrgId,automatic:bool)->Option<Measure>{
        let owner=id.as_str();
        if !self.technology_known_by(owner,TOPIC,self.clock.current_day())
            || !self.meeting_body(id).is_ok_and(|r|r.kind().is_government()){return None;}
        let enabled=rule(self.organization_motions(id),i64::MAX).is_some_and(|m|m.measure==Measure::Bilingual(true));
        if enabled{return (!automatic).then_some(Measure::Bilingual(false));}
        if automatic && rule(self.organization_motions(id),i64::MAX).is_some(){return None;}
        (self.can_vote_bilingual(owner) && (!automatic || self.population.taught_pools(owner,self.clock.current_day()).next().is_some())).then_some(Measure::Bilingual(true))
    }
    pub(in crate::formal_bootstrap) fn bilingual_since(&self,owner:&str,day:i64)->Option<i64>{
        let id=OrgId::new(owner).ok()?;
        let m=rule(self.organization_motions(&id),day)?;
        (m.measure==Measure::Bilingual(true)).then_some(m.closed?)
    }
    pub(super) fn valid_bilingual_motion(&self,id:&OrgId,m:&Motion)->bool{
        !matches!(m.measure,Measure::Bilingual(_)) || m.basis==Power::Members
            && self.political_organization(id.as_str()).is_some()
            && self.held_before_retirement(id.as_str(),TOPIC,m.opened)
            && (!(m.stage.binding() || m.stage==Stage::Completed) || m.tally.carried(true))
            && (m.stage!=Stage::Completed || m.closed.is_some_and(|d|d>=m.implementation_day()))
    }
}
