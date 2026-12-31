// A voted, personal commission can be spent once, on its exact wording.
// It never enters the voter register, nomination rules, or the list of
// negotiable votes. The source motion itself remains live until used.
use super::*;

#[derive(Clone,Copy,Debug,Eq,PartialEq,Serialize,Deserialize)]
pub enum Brief { Programme(Ideology), Disclosure(u8) }

impl Brief {
    pub(super) fn text(self)->Measure {
        match self {
            Self::Programme(axis)=>Measure::Programme(axis),
            Self::Disclosure(value)=>Measure::Disclosure(value),
        }
    }
}

#[derive(Clone,Copy,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Seal {
    pub(super) target:u64,
    advice:Option<bool>,
}

impl InitialWorld {
    pub(super) fn delegation_body(&self,id:&OrgId)->Option<&Chamber> {
        let raw=id.as_str();
        if !self.organization(raw)?.kind.accepts_members() || !self.organization_operating(raw)
            || self.civic_legality(raw)!=Some(crate::formal_bootstrap::organization_registration::CivicLegality::Legal)
            || self.meeting_body(id).is_err() || self.constituency(id,Power::Members).is_empty() {return None;}
        self.org_registry.councils.sessions.get(id)
    }

    fn limited_member(&self,id:&OrgId,person:&str,slot:usize,joined:i64)->bool {
        let member=self.participation(id,person);
        member.joined==Some(slot) && member.joined_day==Some(joined)
            && self.character_is_member(id.as_str(),person) && self.personal_signature_available(person)
            && !self.represents_faction(id,slot,person)
    }

    fn commissionable(&self,id:&OrgId,topic:Brief)->bool {
        let text=topic.text();
        self.measure_basis(id,&text).is_ok_and(|b|b==Power::Members)
            && self.check_local_decision(id,&text).is_ok()
    }

    fn commissions(&self,id:&OrgId)->Vec<Measure> {
        let Some(body)=self.delegation_body(id) else {return Vec::new()};
        let mut options=Vec::new();
        for (person,p) in &body.participation {
            let (Some(slot),Some(joined))=(p.joined,p.joined_day) else {continue};
            if person!=&self.player || !self.limited_member(id,person,slot,joined) {continue;}
            for topic in IDEOLOGIES.map(Brief::Programme).into_iter()
                .chain([0,25,50,75,100].map(Brief::Disclosure)) {
                if self.commissionable(id,topic) {
                    options.push(Measure::Mandate{person:person.clone(),slot,joined,topic});
                }
            }
        }
        options
    }

    pub(in crate::formal_bootstrap) fn delegation_site(&self,owner:&str)->bool {
        let Ok(id)=OrgId::new(owner) else {return false};
        self.org_registry.councils.sessions.get(&id).is_some_and(|c|!c.participation.is_empty())
            && !self.commissions(&id).is_empty()
    }

    pub(super) fn mandate_agenda(&self,id:&OrgId)->Vec<Measure> {
        if !self.council_member(id,&self.player) || !self.technology_known_by(id.as_str(),"delegate_mandates",self.clock.current_day()) {
            return Vec::new();
        }
        self.commissions(id)
    }

    pub(super) fn check_mandate(&self,id:&OrgId,m:&Measure)->io::Result<()> {
        let Measure::Mandate{person,slot,joined,topic}=m else {return Err(invalid("无单项委任"))};
        if !self.technology_known_by(id.as_str(),"delegate_mandates",self.clock.current_day())
            || *slot>=self.meeting_body(id)?.factions().len() || self.delegation_body(id).is_none() || !self.limited_member(id,person,*slot,*joined)
            || !self.commissionable(id,*topic) {return Err(invalid("本会、会员派籍或受托事项已变化"));}
        Ok(())
    }

    pub(super) fn maintain_mandate(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()> {
        let m=self.motion(id,n)?;
        let Measure::Mandate{slot,..}=m.measure else {return Err(invalid("无单项委任"))};
        if m.faction_votes.get(slot)!=Some(&Some(Ballot::Support)) {
            return self.close_motion(id,n,Stage::Failed,"受托派系未授权，不能代为出面");
        }
        if day>=m.deadline || m.departed || self.check_mandate(id,&m.measure).is_err() {
            return self.close_motion(id,n,Stage::Revoked,"届满或资格变化，未使用委任已失效");
        }
        if day>=m.implementation_day() && m.stage!=Stage::Executing {
            let text=format!("单项授权生效 · {} 到期 · 仅可代提或代议一次",meeting_date(m.deadline));
            let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
            m.stage=Stage::Executing;
            m.note=text;
        }
        Ok(())
    }

    pub fn mandate_actions(&self,id:&OrgId,n:u64)->Vec<(Option<(u64,bool)>,String)> {
        let Ok(m)=self.motion(id,n) else {return Vec::new()};
        let Measure::Mandate{person,slot,topic,..}=&m.measure else {return Vec::new()};
        let day=self.clock.current_day();
        if m.stage!=Stage::Executing || m.departed || m.seal.is_some() || person!=&self.player
            || day<m.implementation_day() || day>=m.deadline || self.check_mandate(id,&m.measure).is_err()
            || m.faction_votes.get(*slot)!=Some(&Some(Ballot::Support)) || !m.tally.carried(false) {return Vec::new();}
        let text=topic.text();
        let mut actions=Vec::new();
        if let Ok(decide)=self.proposal_schedule(id,*slot,&text) {
            actions.push((None,format!("依授权代提原文 · {} 表决",meeting_date(decide))));
        }
        let voice=Principal::Faction(*slot);
        for target in self.organization_motions(id).iter().filter(|a|a.measure==text && a.stage==Stage::Review
            && a.basis==Power::Members && a.sponsor!=*slot && day<a.decide) {
            if self.standing_instruction(id,target,&voice).is_some() || self.vote_suspended(&voice)
                || !self.measure_voters(id,target.basis,&text).iter().any(|(v,_)|v==&voice)
                || self.brief_advice(id,target,&voice)!=0 {continue;}
            for (yes,word) in [(true,"赞成"),(false,"反对")] {
                actions.push((Some((target.number,yes)),format!("代议第 {} 号 · 提出{word}意见",target.number)));
            }
        }
        actions
    }

    pub fn use_mandate(&mut self,id:&OrgId,n:u64,action:Option<(u64,bool)>)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.mandate_actions(id,n).iter().any(|(a,_)|*a==action) {return Err(invalid("授权、议程或表决指示已变更"));}
        let (target,advice,verb)=if let Some((target,yes))=action {
            (target,Some(yes),if yes {"代议赞成"} else {"代议反对"})
        } else {
            let Measure::Mandate{slot,topic,..}=self.motion(id,n)?.measure else {return Err(invalid("委任原件已失效"))};
            (self.file_motion(id,slot,topic.text())?,None,"代提")
        };
        self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().seal=Some(Seal{target,advice});
        self.close_motion(id,n,Stage::Completed,&format!("已用印 · {verb}第 {target} 号 · 无额外表决权"))
    }

    pub(super) fn brief_advice(&self,id:&OrgId,m:&Motion,voice:&Principal)->i32 {
        let Principal::Faction(slot)=voice else {return 0};
        if m.basis!=Power::Members || !matches!(m.measure,Measure::Programme(_)|Measure::Disclosure(_)) {return 0;}
        self.organization_motions(id).iter().find_map(|a|{
            let Measure::Mandate{slot:delegate,topic,..}=a.measure else {return None};
            let seal=a.seal?;
            if a.stage!=Stage::Completed || seal.target!=m.number || delegate!=*slot || topic.text()!=m.measure {return None;}
            // One step across the existing +/- five-point undecided band.
            Some(if seal.advice? {6} else {-6})
        }).unwrap_or(0)
    }

    pub(super) fn valid_mandate_record(&self,id:&OrgId,m:&Motion,seats:usize)->bool {
        let Measure::Mandate{person,slot,joined,topic}=&m.measure else {return m.seal.is_none() && !m.departed};
        if *slot>=seats || m.basis!=Power::Members || !(0..=m.opened).contains(joined)
            || !person.starts_with("person:") || matches!(topic,Brief::Disclosure(n) if *n>100 || n%25!=0)
            || !self.held_before_retirement(id.as_str(),"delegate_mandates",m.opened)
            || (m.stage==Stage::Executing || m.seal.is_some()) && m.faction_votes.get(*slot)!=Some(&Some(Ballot::Support))
            || m.seal.is_some()!=(m.stage==Stage::Completed)
            || (m.stage.binding() || m.seal.is_some()) && !m.tally.carried(false)
            {return false;}
        let Some(seal)=m.seal else {return true};
        let Some(day)=m.closed else {return false};
        if m.departed || seal.target==0 || seal.target==m.number || !(m.implementation_day()..m.deadline).contains(&day)
            || seal.target>self.council_totals().filed {return false;}
        self.organization_motions(id).iter().find(|a|a.number==seal.target).is_none_or(|a|
            a.measure==topic.text() && a.basis==Power::Members && if seal.advice.is_some() {
                a.sponsor!=*slot && (a.review_day()..a.decide).contains(&day)
            } else {a.sponsor==*slot && a.opened==day && a.number>m.number})
    }
}

impl Chamber {
    pub(super) fn drop_commissions(&mut self,actor:&str) {
        for m in &mut self.motions {
            if !m.stage.finished() && matches!(&m.measure,Measure::Mandate{person,..} if person==actor) {
                m.departed=true;
            }
        }
    }
}
