use super::*;
use crate::{administrative::AdminId,org_core::AffiliationBasis};
use crate::formal_bootstrap::organization_registration::GovernmentStatus;
const TOPIC:&str="local_self_government";

impl InitialWorld {
    fn home_authority(&self,local:&OrgId)->Option<(&Org,u64)>{
        let row=self.meeting_body(local).ok()?;
        if row.kind()!=Kind::Department || row.charter().power!=Power::Members
            || row.charter().succession!=Succession::Election{return None;}
        let (child,parent)=self.fiscal_subject(local.as_str())?;
        if child.status!=GovernmentStatus::Dominion || child.organization!=local.as_str()
            || self.fiscal_affiliation(child,parent)?.terms.basis!=AffiliationBasis::HomeRule{return None;}
        let issuer=self.meeting_body(row.parent()?).ok()?;
        (self.elected_revenue(issuer.id())==Some(true)).then_some((issuer,row.affiliation_revision()))
    }

    // A petition can request agenda rights only for an actual local project.
    // Members do not legislate on behalf of the superior assembly.
    pub(super) fn petition_jurisdiction(&self,id:&OrgId)->Option<(&str,&str,u64)> {
        let raw=id.as_str();
        self.local_delegate(id)?;
        let org=self.organization(raw)?;
        let district=self.civic_organization(raw).and_then(|c|c.district_id)
            .or_else(||self.character_location_at(&org.place).admin_id)?;
        let (local,parent)=self.imperial_district(district)?;
        let child=OrgId::new(&local.organization).ok()?;
        let (issuer,link)=self.home_authority(&child)?;
        if issuer.id().as_str()!=parent.organization || self.home_act(&child).is_some()
            || !self.technology_known_by(&parent.organization,TOPIC,self.clock.current_day())
            || self.municipal_options(&local.organization,Some(district)).is_empty(){return None;}
        Some((&local.organization,&parent.organization,link))
    }

    pub(super) fn home_petition(&self,id:&OrgId)->Option<Measure>{
        let (publisher,tickets)=self.local_conference_partner(id.as_str())?;
        let (child,parent,link)=self.petition_jurisdiction(id)?;
        let local=OrgId::new(child).ok()?;
        if !self.local_elector_discussion(id.as_str(),&local)
            || tickets.iter().any(|t|self.ledger.disputed(t))
            || self.under_review_or_recent(&OrgId::new(parent).ok()?,&Measure::HomeAct{child:child.into(),link}){
            return None;
        }
        Some(Measure::HomePetition{child:child.into(),parent:parent.into(),link,publisher:publisher.into(),tickets})
    }

    // Enter only the unused docket after the ordinary review. The civic vote
    // is not included in the assembly's subsequent tally.
    pub(super) fn hear_home_petitions(&mut self,day:i64,active:&[OrgId]) {
        let requests=active.iter().flat_map(|id|self.organization_motions(id).iter().filter_map(move |m|{
            let Measure::HomePetition{parent,child,link,tickets,..}=&m.measure else{return None};
            (m.stage==Stage::Completed && m.closed==Some(day)).then(||
                (id.clone(),m.number,parent.clone(),child.clone(),*link,tickets.clone()))
        })).collect::<Vec<_>>();
        for (id,n,parent,child,link,tickets) in requests {
            let Ok(issuer)=OrgId::new(&parent) else{continue};
            if self.player_directs(&parent) || self.player_directs(&child)
                || self.organization_motions(&issuer).iter().any(|m|!m.stage.finished())
                || tickets.iter().any(|t|self.ledger.disputed(t))
                || !self.petition_jurisdiction(&id).is_some_and(|(c,p,l)|c==child && p==parent && l==link){continue;}
            let Ok(row)=self.meeting_body(&issuer) else{continue};
            let slot=row.ruling_faction();
            let act=Measure::HomeAct{child,link};
            if self.represents_faction(&issuer,slot,&self.player) || self.under_review_or_recent(&issuer,&act){continue;}
            if let Ok(number)=self.file_motion(&issuer,slot,act) {
                if let Some(m)=self.chamber_mut(&id).motions.iter_mut().find(|m|m.number==n) {
                    m.note=format!("已提交地方议事权请愿 · 宗主议会另案 #{}，须独立表决",number);
                }
            }
        }
    }

    fn home_act(&self,local:&OrgId)->Option<u64>{
        let (issuer,revision)=self.home_authority(local)?;
        self.organization_motions(issuer.id()).iter().find(|m|m.stage==Stage::Completed
            && matches!(&m.measure,Measure::HomeAct{child,link} if child==local.as_str() && *link==revision))
            .map(|m|m.number)
    }

    fn home_acts(&self,owner:&str,study:bool)->Vec<Measure>{
        if self.political_organization(owner).is_none()
            || !study && !self.technology_known_by(owner,TOPIC,self.clock.current_day()){return vec![];}
        self.government_scaffolds().filter(|c|c.status==GovernmentStatus::Dominion).filter_map(|c|{
            let local=OrgId::new(&c.organization).ok()?;
            let (issuer,link)=self.home_authority(&local)?;
            if issuer.id().as_str()!=owner || self.home_act(&local).is_some()
                || self.municipal_options(local.as_str(),None).is_empty(){return None;}
            Some(Measure::HomeAct{child:c.organization.clone(),link})
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn local_government_site(&self,owner:&str)->bool{
        !self.home_acts(owner,true).is_empty()
    }

    pub(super) fn home_agenda(&self,row:&Org)->Vec<Measure>{
        if row.kind().is_government(){return self.home_acts(row.id().as_str(),false);}
        if row.kind()!=Kind::Department{return vec![];}
        let Some(act)=self.home_act(row.id()) else{return vec![]};
        self.municipal_options(row.id().as_str(),None).into_iter()
            .map(|(district,service)|Measure::LocalWorks{district,service,act}).collect()
    }

    pub(super) fn check_home_decision(&self,id:&OrgId,m:&Measure)->io::Result<()>{
        let eligible=match m {
            Measure::HomeAct{..}=>self.home_acts(id.as_str(),false).contains(m),
            Measure::LocalWorks{district,service,act}=>self.home_act(id)==Some(*act)
                && self.municipal_options(id.as_str(),Some(*district)).contains(&(*district,*service)),
            _=>false,
        };
        if eligible {Ok(())} else {Err(invalid("自治授权、财政辖区、工程或本级拨款不符"))}
    }

    pub(super) fn await_local_works(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()>{
        let m=self.motion(id,n)?;
        let Measure::LocalWorks{act,district,..}=m.measure else{return Err(invalid("非地方建设案"))};
        if day<m.implementation_day(){return Ok(());}
        if day>m.deadline || self.home_act(id)!=Some(act) || self.fiscal_district_owner(district)!=Some(id.as_str()){
            return self.close_motion(id,n,Stage::Failed,"本期未按自治授权开工，未追加拨款");
        }
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        m.stage=Stage::Executing;
        m.note=format!("待本地市政班结算，限至{}。先维护和履行既有合同。",meeting_date(m.deadline));
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn local_construction_order(&self,owner:&str,d:AdminId,day:i64)->Option<(u64,usize)>{
        let row=self.org_registry.reporting_row(owner)?;
        if row.kind()!=Kind::Department{return None;}
        self.organization_motions(row.id()).iter().find_map(|m|{
            let Measure::LocalWorks{district,service,act}=m.measure else{return None};
            (district==d && service<4 && m.stage==Stage::Executing && day<=m.deadline && day>=m.implementation_day()
                && self.home_act(row.id())==Some(act) && self.fiscal_district_owner(d)==Some(owner))
                .then_some((m.number,usize::from(service)))
        })
    }

    pub(in crate::formal_bootstrap) fn record_local_start(&mut self,owner:&str,n:u64)->io::Result<()>{
        self.close_motion(&OrgId::new(owner)?,n,Stage::Completed,"本级市政拨款已实付首段材料与工钱")
    }

    pub(super) fn home_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        for m in self.organization_motions(id){
            let Measure::HomeAct{child,..}=&m.measure else{continue};
            let site=self.organization_display_name(child,false);
            if !m.stage.finished(){out.signed(TOPIC,m.opened,site,"地方议事权法案审议中");continue;}
            let Ok(local)=OrgId::new(child) else{continue};
            if m.stage!=Stage::Completed || self.home_act(&local)!=Some(m.number){continue;}
            if let Some(day)=m.closed {out.installed(TOPIC,day,site.clone(),"本级预算内市政提案权");}
            for local_m in self.organization_motions(&local){
                if local_m.stage==Stage::Completed && matches!(local_m.measure,Measure::LocalWorks{act,..} if act==m.number){
                    if let Some(day)=local_m.closed {out.used(TOPIC,day,site.clone(),1,"项地方议决开工");}
                }
            }
        }
    }

    pub(super) fn valid_home_record(&self,id:&OrgId,m:&Motion)->bool{
        match &m.measure {
            Measure::HomePetition{child,parent,publisher,tickets,..}=>m.basis==Power::Members
                && self.fiscal_subject(child).is_some_and(|(c,p)|c.status==GovernmentStatus::Dominion && p.organization==*parent)
                && self.conference_receipts(id.as_str(),publisher,tickets,m.opened)
                && self.ledger.payment_minute(&tickets[0]).is_some_and(|minute|
                    crate::calendar::date_at_day(minute/crate::formal_clock::MINUTES_PER_DAY).0>=
                    i64::from(self.research_foundation().society.topics["anti_colonialism"].reference_year))
                && (m.stage!=Stage::Completed || m.tally.carried(false)),
            Measure::HomeAct{child,..}=>m.basis==Power::Members && self.held_before_retirement(id.as_str(),TOPIC,m.opened)
                && self.fiscal_subject(child).is_some_and(|(c,p)|c.status==GovernmentStatus::Dominion && p.organization==id.as_str())
                && (m.stage!=Stage::Completed || m.tally.carried(true)),
            Measure::LocalWorks{district,service,act}=>m.basis==Power::Members && *service<4 && *act>0 && *act<m.number
                && self.fiscal_subject(id.as_str()).and_then(|(_,p)|OrgId::new(&p.organization).ok())
                    .is_some_and(|parent|self.organization_motions(&parent).iter().any(|a|a.number==*act
                        && a.stage==Stage::Completed && a.closed.is_some_and(|day|day<=m.opened)
                        && matches!(&a.measure,Measure::HomeAct{child,..} if child==id.as_str())))
                && self.district_government_scaffold(*district).is_some_and(|c|c.status==GovernmentStatus::Dominion && c.organization==id.as_str())
                && (m.stage!=Stage::Completed || m.tally.carried(false)),
            _=>true,
        }
    }
}
