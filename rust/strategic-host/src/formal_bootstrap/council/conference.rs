// Members authorize a ceiling. Two different representatives must sign.
// The meeting can only file ordinary local drafts. It has no votes, property
// rights or power to change the reporting structure.
use super::*;

const FEDERATION:&str="federated_associations";

#[derive(Clone,Copy,Debug,Eq,PartialEq,Serialize,Deserialize)]
pub enum Terms { Openness(u8) }

impl Terms {
    fn common(self,other:Self)->Self {
        match (self,other) {(Self::Openness(a),Self::Openness(b))=>Self::Openness(a.min(b))}
    }
    pub(super) fn text(self)->Measure {
        match self {Self::Openness(n)=>Measure::Disclosure(n)}
    }
    fn valid(self)->bool {matches!(self,Self::Openness(25|50|75|100))}
}

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conference {
    pub(super) partner:String,
    pub(super) agent:String,
    pub(super) peer:String,
    pub(super) terms:Terms,
    invitation:Option<u64>,
    pub(super) tickets:Option<[String;2]>,
}

#[derive(Clone,Copy,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Signature {
    day:i64,
    // counterpart mandate, own subsequent draft, common terms
    result:Option<(u64,u64,Terms)>,
}

impl InitialWorld {
    pub(super) fn local_delegate(&self,id:&OrgId)->Option<&str> {
        let raw=id.as_str();
        let row=self.meeting_body(id).ok()?;
        if !matches!(row.kind(),Kind::Party|Kind::Guild) || row.parent().is_some()
            || self.civic_legality(raw)!=Some(crate::formal_bootstrap::organization_registration::CivicLegality::Legal)
            || !self.organization_operating(raw) || self.constituency(id,Power::Members).is_empty() {return None;}
        let person=self.active_coordinator(raw)?;
        self.require_coordinator(raw,person).ok()?;
        Some(person)
    }

    fn conference_pair(&self,id:&OrgId,other:&OrgId,invitation:Option<u64>)->Option<Conference> {
        if id==other || self.organization(id.as_str())?.place!=self.organization(other.as_str())?.place {return None;}
        let agent=self.local_delegate(id)?;
        let peer=self.local_delegate(other)?;
        let language=self.character.system.language(agent)?;
        if agent==peer || ![agent,peer].into_iter().all(|p|self.character.system.literacy(p)
            .is_ok_and(|s|s.can_speak(language) && s.can_listen(language))) {return None;}
        // Only named members participate in this contact. No estimate of
        // historical membership can be counted as a second constituency.
        let left=self.organization_members(id.as_str());
        let right=self.organization_members(other.as_str());
        if left.len()<2 || right.len()<2 || left.iter().any(|a|right.iter().any(|b|a.person==b.person)) {return None;}
        let base=self.meeting_body(id).ok()?.charter().openness.get()
            .max(self.meeting_body(other).ok()?.charter().openness.get());
        if base>=100 {return None;}
        let terms=Terms::Openness((base/25+1)*25);
        Some(Conference{partner:other.as_str().into(),agent:agent.into(),peer:peer.into(),terms,invitation,tickets:None})
    }

    fn ratifiable(&self,id:&OrgId,terms:Terms)->bool {
        let text=terms.text();
        let Terms::Openness(level)=terms;
        self.meeting_body(id).is_ok_and(|row|row.charter().openness.get()<level)
            && !self.under_review_or_recent(id,&text) && self.check_local_decision(id,&text).is_ok()
    }

    fn conference_offer(&self,id:&OrgId)->Option<Conference> {
        let (partner,tickets)=self.local_conference_partner(id.as_str())?;
        let other=OrgId::new(partner).ok()?;
        let mut offer=self.conference_pair(id,&other,None)?;
        offer.tickets=Some(tickets);
        (self.ratifiable(id,offer.terms) && self.ratifiable(&other,offer.terms)).then_some(offer)
    }

    pub(in crate::formal_bootstrap) fn federation_site(&self,raw:&str)->bool {
        OrgId::new(raw).ok().and_then(|id|self.conference_offer(&id)).is_some()
    }

    pub(super) fn check_conference(&self,id:&OrgId,c:&Conference)->io::Result<()> {
        let bad=||invalid("联席代表、付费接触、期限或章程条件已变更");
        let other=OrgId::new(&c.partner)?;
        let day=self.clock.current_day();
        let pair=self.conference_pair(id,&other,c.invitation).ok_or_else(bad)?;
        if pair.agent!=c.agent || pair.peer!=c.peer || !c.terms.valid()
            || !self.ratifiable(id,c.terms) || !self.ratifiable(&other,c.terms) {return Err(bad());}
        if let Some(n)=c.invitation {
            let invite=self.motion(&other,n)?;
            let Measure::Conference(f)=&invite.measure else {return Err(bad())};
            if f.invitation.is_some() || f.agent!=c.peer || f.peer!=c.agent || f.partner!=id.as_str()
                || invite.stage!=Stage::Executing || invite.signature.is_none() || day>=invite.deadline
                || !self.technology_known_by(other.as_str(),FEDERATION,day)
                || c.tickets.is_some() || f.tickets.as_ref().is_none_or(|t|t.iter().any(|k|self.ledger.disputed(k))) {return Err(bad());}
        } else if !self.technology_known_by(id.as_str(),FEDERATION,day)
            || c.tickets.as_ref().is_none_or(|t|t.iter().any(|k|self.ledger.disputed(k))) {return Err(bad());}
        Ok(())
    }

    pub(super) fn conference_contact(&self,id:&OrgId,c:&Conference)->bool {
        c.invitation.is_some() || self.local_conference_partner(id.as_str()).is_some_and(|(peer,ts)|
            peer==c.partner && c.tickets.as_ref()==Some(&ts))
    }

    pub(super) fn conference_start(&self,id:&OrgId)->Option<Measure> {
        self.technology_known_by(id.as_str(),FEDERATION,self.clock.current_day())
            .then(||self.conference_offer(id)).flatten().map(Measure::Conference)
    }

    fn federation_counteroffer(&self,host:&OrgId,m:&Motion)->Option<(OrgId,Measure)> {
        let Measure::Conference(c)=&m.measure else {return None};
        if c.invitation.is_some() || m.signature.is_none() || m.stage!=Stage::Executing
            || self.clock.current_day()+DRAFT_DAYS+REVIEW_DAYS+1>=m.deadline {return None;}
        let id=OrgId::new(&c.partner).ok()?;
        let response=self.conference_pair(&id,host,Some(m.number))?;
        Some((id,Measure::Conference(response)))
    }

    pub(super) fn conference_agenda(&self,id:&OrgId)->Vec<Measure> {
        if !self.council_member(id,&self.player) || self.local_delegate(id).is_none() {return vec![];}
        let mut choices=Vec::new();
        if let Some(m)=self.conference_start(id) {choices.push(m);}
        for (host,body) in &self.org_registry.councils.sessions {
            for m in body.motions.iter().filter(|m|m.stage==Stage::Executing &&
                matches!(&m.measure,Measure::Conference(c) if c.partner==id.as_str())) {
                if let Some((_,response))=self.federation_counteroffer(host,m) {choices.push(response);}
            }
        }
        let variants=choices.iter().filter_map(|m|{
            let Measure::Conference(c)=m else {return None};
            if c.terms==Terms::Openness(100) {return None;}
            let mut wider=c.clone();
            wider.terms=Terms::Openness(100);
            Some(Measure::Conference(wider))
        }).collect::<Vec<_>>();
        choices.extend(variants);
        choices
    }

    pub(super) fn follow_conference(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()> {
        let m=self.motion(id,n)?;
        let Measure::Conference(c)=&m.measure else {return Err(invalid("无联席原件"))};
        if day>=m.deadline || self.check_conference(id,c).is_err() {
            return self.close_motion(id,n,Stage::Revoked,"联席授权届满、代表或会务条件变化");
        }
        if day<m.implementation_day() {return Ok(());}
        let automatic=c.agent!=self.player && !self.player_directs(id.as_str());
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        m.stage=Stage::Executing;
        if automatic && m.signature.is_none() {m.signature=Some(Signature{day,result:None});}
        m.note=if m.signature.is_some() {"本会代表已签，待双方授权和同地议事"}
            else {"会员已授权，待实名代表确认"}.into();
        Ok(())
    }

    pub fn conference_signature(&self,id:&OrgId,n:u64)->Option<String> {
        let m=self.motion(id,n).ok()?;
        let Measure::Conference(c)=&m.measure else {return None};
        if m.stage!=Stage::Executing || self.clock.current_day()>=m.deadline || m.signature.is_some()
            || c.agent!=self.player || self.check_conference(id,c).is_err() {return None;}
        Some(format!("签署联席授权 #{} · {}",n,self.measure_name(id,&m.measure)))
    }

    pub fn sign_conference(&mut self,id:&OrgId,n:u64)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.conference_signature(id,n).ok_or_else(||invalid("代表或联席授权已变化"))?;
        let day=self.clock.current_day();
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        m.signature=Some(Signature{day,result:None});
        m.note="本会代表已签，待双方授权和同地议事".into();
        Ok(())
    }

    // Called only for signed invitations, after both chambers processed
    // revocations. Reserve neither agenda if one cannot yet accept its draft.
    pub(super) fn settle_conference(&mut self,host:&OrgId,n:u64)->io::Result<()> {
        let first=self.motion(host,n)?;
        let Measure::Conference(a)=&first.measure else {return Ok(())};
        if first.stage!=Stage::Executing || first.signature.is_none() || a.invitation.is_some()
            || self.check_conference(host,a).is_err() {return Ok(());}
        let other=OrgId::new(&a.partner)?;
        let response=self.organization_motions(&other).iter().find(|m|
            matches!(&m.measure,Measure::Conference(b) if b.invitation==Some(n)));
        let Some(second)=response else {
            if a.peer==self.player || self.player_directs(other.as_str()) {return Ok(());}
            let Some((_,reply))=self.federation_counteroffer(host,first) else {return Ok(())};
            if self.under_review_or_recent(&other,&reply) {return Ok(());}
            let sponsor=self.meeting_body(&other)?.ruling_faction();
            if let Ok(date)=self.draft_date(&other,sponsor,&reply) {
                self.commit_motion(&other,sponsor,reply,date);
            }
            return Ok(());
        };
        if second.stage.finished() {return self.close_motion(host,n,Stage::Revoked,"对方未能维持本次授权");}
        let Measure::Conference(b)=&second.measure else {return Ok(())};
        if second.stage!=Stage::Executing || second.signature.is_none()
            || self.check_conference(&other,b).is_err() || self.council_totals().filed>u64::MAX-2 {return Ok(());}
        let common=a.terms.common(b.terms);
        let (l,r,k)=(first.sponsor,second.sponsor,second.number);
        let (Ok(one),Ok(two))=(self.draft_date(host,l,&common.text()),self.draft_date(&other,r,&common.text()))
            else {return Ok(())};
        let x=self.commit_motion(host,l,common.text(),one);
        let y=self.commit_motion(&other,r,common.text(),two);
        for (id,grant,opposite,target) in [(host,n,k,x),(&other,k,n,y)] {
            let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==grant).unwrap();
            m.signature.as_mut().unwrap().result=Some((opposite,target,common));
            let text=self.measure_name(id,&common.text());
            self.close_motion(id,grant,Stage::Completed,&format!("联席成案 · {text} · 本会另案 #{target} 追认"))?;
            self.chamber_mut(id).motions.last_mut().unwrap().note=format!("联席授权 #{grant} · 仅按本会章程表决");
        }
        Ok(())
    }

    pub(super) fn valid_conference(&self,id:&OrgId,m:&Motion,today:i64)->bool {
        let Measure::Conference(c)=&m.measure else {return m.signature.is_none()};
        let Ok(other)=OrgId::new(&c.partner) else {return false};
        if other==*id || m.basis!=Power::Members || !c.terms.valid() || c.agent==c.peer
            || !c.agent.starts_with("person:") || !c.peer.starts_with("person:")
            || c.invitation.is_some_and(|n|n==0 || n>=m.number)
            || c.invitation.is_some()==c.tickets.is_some()
            || c.tickets.as_ref().is_some_and(|t|!self.conference_receipts(id.as_str(),&c.partner,t,m.opened))
            || c.invitation.is_none() && !self.held_before_retirement(id.as_str(),FEDERATION,m.opened)
            || (m.stage.binding() || m.signature.is_some()) && !m.tally.carried(false) {return false;}
        let Some(s)=m.signature else {return m.stage!=Stage::Completed};
        if s.day<m.implementation_day() || s.day>=m.deadline || s.day>m.closed.unwrap_or(today)
            || !matches!(m.stage,Stage::Executing|Stage::Completed|Stage::Failed|Stage::Revoked) {return false;}
        let Some((peer,target,common))=s.result else {return m.stage!=Stage::Completed};
        m.stage==Stage::Completed && peer>0 && peer!=m.number && common.valid()
            && c.invitation.is_none_or(|invite|invite==peer)
            && common.common(c.terms)==common && target>m.number.max(peer) && target<=self.council_totals().filed
            && self.motion(id,target).map_or(true,|d|d.measure==common.text() && Some(d.opened)==m.closed)
            && self.motion(&other,peer).map_or(true,|p|p.stage==Stage::Completed && p.closed==m.closed
                && p.signature.and_then(|sig|sig.result).is_some_and(|(back,_,t)|back==m.number && t==common))
    }

    pub(super) fn conference_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(FEDERATION) {return;}
        for m in self.organization_motions(id) {
            if !matches!(&m.measure,Measure::Conference(c) if c.invitation.is_none()) {continue;}
            let Some(s)=m.signature else {continue};
            let site=format!("联席议案 #{}",m.number);
            if let Some((_,_,_))=s.result {out.used(FEDERATION,m.closed.unwrap_or(s.day),site,1,"次共同成案");}
            else if m.stage.binding() {out.signed(FEDERATION,s.day,site,"本会代表已签");}
        }
    }
}
