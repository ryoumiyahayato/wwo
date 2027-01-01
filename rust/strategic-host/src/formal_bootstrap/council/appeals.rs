use super::*;

const TOPIC:&str="administrative_appeals";

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Appeal {
    signer:String,
    officer:bool,
    control:u8,
}

impl InitialWorld {
    // An actual docket provides both the subordinate and the written power.
    // The study need not wait for a first unlawful attempt.
    pub(in crate::formal_bootstrap) fn appeals_site(&self,owner:&str)->bool {
        let Some(row)=self.org_registry.reporting_row(owner) else{return false};
        if !row.kind().is_government() || self.political_organization(owner).is_none(){return false;}
        self.organization_motions(row.id()).iter().any(|m|{
            let Measure::Affiliation{other,action}=&m.measure else{return false};
            if m.stage==Stage::Completed && self.active_tabulation(owner).is_some()
                && self.org_registry.reporting_row(other).is_some_and(|child|child.parent()==Some(row.id())
                    && self.meeting_body(child.id()).is_ok())
                && self.check_affiliation_decision(owner,other,AffiliationAction::RequireDisclosure).is_ok(){
                return true;
            }
            if !matches!(action,AffiliationAction::RequireDisclosure){return false;}
            let Some(child)=self.org_registry.reporting_row(other) else{return false};
            child.parent()==Some(row.id()) && self.same_mandate(row.id(),m)
                && self.meeting_body(child.id()).is_ok()
                && (m.stage.binding() || m.stage.open() && self.check_affiliation_decision(owner,other,AffiliationAction::RequireDisclosure).is_ok())
        })
    }

    pub(super) fn appeal_ground(&self,id:&OrgId,m:&Motion,manual:bool)->Option<Appeal>{
        let Measure::Affiliation{other,action:AffiliationAction::RequireDisclosure}=&m.measure else{return None};
        let day=self.clock.current_day();
        if !m.stage.binding() || m.basis!=Power::Command || m.project.is_some() || day<m.decide || day>m.deadline
            || !self.meeting_body(id).ok()?.kind().is_government() || !self.same_mandate(id,m)
            || !self.technology_known_by(id.as_str(),TOPIC,day){return None;}
        let child=self.org_registry.reporting_row(other)?;
        let local=child.id();
        self.meeting_body(local).ok()?;
        let a=child.affiliation()?;
        if child.parent()!=Some(id) || child.charter().openness.get()==100
            || !a.terms.grants(SuperiorRight::Charter) || a.can_direct(SuperiorRight::Charter){return None;}
        let signer=if manual {
            if !self.council_member(local,&self.player) || self.council_access(local)<75 {return None;}
            self.player.as_str()
        }else{
            let head=self.org_registry.office_person(local)?;
            if head==self.player || self.player_directs(other) || self.player_directs(id.as_str())
                || self.org_registry.office_control(local)==0 || !self.org_registry.office_held_by(local,head){return None;}
            // Local dissent must be expressed on disclosure itself. General
            // discontent can equally well mean demand for more transparency.
            let last=self.organization_motions(local).iter().filter(|q|matches!(q.measure,Measure::Disclosure(_)))
                .max_by_key(|q|q.number)?;
            if last.stage!=Stage::Rejected || !last.closed.is_some_and(|d|day-d<=28)
                || last.tally.oppose<=last.tally.support
                || !matches!(last.measure,Measure::Disclosure(level) if level>child.charter().openness.get()){return None;}
            head
        };
        self.population.unit_for_person(signer)?;
        self.personal_signature_available(signer).then(||Appeal{signer:signer.to_owned(),officer:!manual,control:a.control.get()})
    }

    pub fn disclosure_appeals(&self,local:&OrgId)->Vec<(u64,String)>{
        let Some(id)=self.meeting_body(local).ok().and_then(|r|r.parent()) else{return vec![]};
        self.organization_motions(id).iter().filter_map(|m|{
            if !matches!(&m.measure,Measure::Affiliation{other,..} if other==local.as_str()){return None;}
            let a=self.appeal_ground(id,m,true)?;
            Some((m.number,format!("本人申诉上级强制公开案 #{} · 现控制度 {}，未达修章权限",m.number,a.control)))
        }).collect()
    }

    pub fn sign_disclosure_appeal(&mut self,local:&OrgId,n:u64)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        let id=self.meeting_body(local)?.parent().cloned().ok_or_else(||invalid("隶属已变更"))?;
        if !self.disclosure_appeals(local).iter().any(|q|q.0==n){return Err(invalid("本人资格、权限或原案已变化"));}
        self.resolve_disclosure_appeal(&id,n,true)
    }

    pub(super) fn resolve_disclosure_appeal(&mut self,id:&OrgId,n:u64,manual:bool)->io::Result<()>{
        let Some(a)=self.appeal_ground(id,self.motion(id,n)?,manual) else{
            return if manual {Err(invalid("无可复核的未执行决定"))} else {Ok(())};
        };
        let who=if a.officer{"下级负责人依本地异议"}else{"下级成员本人"};
        self.close_motion(id,n,Stage::Revoked,&format!("{who}申诉成立 · 控制度 {} 不足以强制公开，停止原案重试。恢复权限后须重新提案",a.control))?;
        self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().appeal=Some(a);
        Ok(())
    }

    pub(super) fn valid_appeal(&self,id:&OrgId,m:&Motion)->bool{
        m.appeal.as_ref().is_none_or(|a|m.stage==Stage::Revoked && m.basis==Power::Command
            && matches!(m.measure,Measure::Affiliation{action:AffiliationAction::RequireDisclosure,..})
            && m.project.is_none() && a.control<70 && (self.population.unit_for_person(&a.signer).is_some() || self.population.known_dead(&a.signer))
            && m.closed.is_some_and(|d|d>=m.decide && d<=m.deadline && self.held_before_retirement(id.as_str(),TOPIC,d)))
    }

    pub(super) fn appeals_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        for m in self.organization_motions(id){
            if let (Some(_),Some(d))=(&m.appeal,m.closed){out.used(TOPIC,d,format!("公开案 #{}",m.number),1,"项复核终止");}
        }
    }
}
