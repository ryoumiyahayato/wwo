//! A carried resolution binds future allocations, never yesterday's
//! editorial choices or an order signed under the previous rules.
use super::*;
const TOPIC:&str="public_broadcasting_charters";

pub(super) fn rule(motions:&[Motion],day:i64)->Option<&Motion>{
    motions.iter().filter(|m|matches!(m.measure,Measure::PublicRadio(_)) && m.stage==Stage::Completed
        && m.closed.is_some_and(|d|d<day)).max_by_key(|m|(m.closed,m.number))
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn public_radio_site(&self,owner:&str)->bool{
        if self.clock.current_date().year<1948 || !self.technology_known_by(owner,"national_broadcast_network",self.clock.current_day())
            || !self.recent_simulcast(owner){return false;}
        let Ok(id)=OrgId::new(owner) else{return false};
        self.meeting_body(&id).is_ok_and(|r|r.kind().is_government())
            && self.constituency(&id,Power::Members).iter().filter(|(_,w)|*w>0).count()>=2
    }
    pub(super) fn broadcast_agenda(&self,id:&OrgId,automatic:bool)->Option<Measure>{
        let owner=id.as_str();
        if !self.technology_known_by(owner,TOPIC,self.clock.current_day())
            || !self.meeting_body(id).is_ok_and(|r|r.kind().is_government()){return None;}
        let enabled=rule(self.organization_motions(id),i64::MAX).is_some_and(|m|m.measure==Measure::PublicRadio(true));
        if enabled{return (!automatic).then_some(Measure::PublicRadio(false));}
        if automatic && rule(self.organization_motions(id),i64::MAX).is_some(){return None;}
        self.charter_equipment(owner).then_some(Measure::PublicRadio(true))
    }
    pub(in crate::formal_bootstrap) fn public_air_since(&self,owner:&str,day:i64)->Option<i64>{
        let id=OrgId::new(owner).ok()?;
        let m=rule(self.organization_motions(&id),day)?;
        (m.measure==Measure::PublicRadio(true)).then_some(m.closed?)
    }
    pub(super) fn valid_broadcast_motion(&self,id:&OrgId,m:&Motion)->bool{
        !matches!(m.measure,Measure::PublicRadio(_)) || m.basis==Power::Members
            && self.political_organization(id.as_str()).is_some()
            && self.held_before_retirement(id.as_str(),TOPIC,m.opened)
            && (!(m.stage.binding() || m.stage==Stage::Completed) || m.tally.carried(true))
            && (m.stage!=Stage::Completed || m.closed.is_some_and(|d|d>=m.implementation_day()))
    }
}

pub(super) fn room_rule(motions:&[Motion],day:i64)->Option<&Motion>{
    motions.iter().filter(|m|matches!(m.measure,Measure::LocalReception(_)) && m.stage==Stage::Completed
        && m.closed.is_some_and(|d|d<day)).max_by_key(|m|(m.closed,m.number))
}
impl InitialWorld{
    pub(super) fn room_agenda(&self,id:&OrgId,automatic:bool)->Option<Measure>{
        if !self.meeting_body(id).is_ok_and(|r|matches!(r.kind(),Kind::Party|Kind::Guild)){return None;}
        let active=room_rule(self.organization_motions(id),i64::MAX);
        if active.is_some_and(|m|m.measure==Measure::LocalReception(true)){
            return (!automatic).then_some(Measure::LocalReception(false));
        }
        if automatic && active.is_some(){return None;}
        let crowded=self.paid_relay_objection(id.as_str())?;
        (!automatic || crowded).then_some(Measure::LocalReception(true))
    }
    pub(in crate::formal_bootstrap) fn local_room_only(&self,owner:&str,day:i64)->bool{
        OrgId::new(owner).ok().and_then(|id|room_rule(self.organization_motions(&id),day))
            .is_some_and(|m|m.measure==Measure::LocalReception(true))
    }
    pub(super) fn valid_room_motion(&self,id:&OrgId,m:&Motion)->bool{
        !matches!(m.measure,Measure::LocalReception(_)) || m.basis==Power::Members
            && self.organization_fund(id.as_str()).is_some()
            && (!(m.stage.binding() || m.stage==Stage::Completed) || m.tally.carried(true))
            && (m.stage!=Stage::Completed || m.closed.is_some_and(|d|d>=m.implementation_day()))
    }
}
