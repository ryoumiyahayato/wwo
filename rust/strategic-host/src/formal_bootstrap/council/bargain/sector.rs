// The two ballots remain in their own chambers. Only the agreed wage for
// one future watch is shared. The firms never guarantee one another's payroll.
use super::*;
pub(super) const SECTOR:&str="sectoral_agreements";

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sector {
    peer:OrgId,
    representative:String,
    recipe:String,
    pub(super) floor:i64,
    invitation:Option<u64>,
    // Other roll's authorization number and the minute of the second seal.
    joined:Option<(u64,i64)>,
}

impl Sector {
    pub(super) fn title(&self)->String{
        format!("与 {} 联提 · 同业 {} · 每班底线 {} 分 · 各厂另签，仅补实差",self.peer.as_str(),self.recipe,self.floor)
    }

    pub(super) fn valid(&self,w:&InitialWorld,id:&OrgId,m:&Motion,b:&Bargain)->bool{
        let offer=w.org_registry.councils.offers.get(&m.number);
        self.peer!=*id && self.representative.starts_with("person:") && self.representative!=b.agent
            && !self.recipe.is_empty() && b.shop.is_none() && b.mediation.is_none() && b.scope.is_some()
            && self.floor==b.limit && self.floor>0
            && match self.invitation{
                Some(n)=>n>0 && n<m.number && w.held_before_retirement(self.peer.as_str(),SECTOR,m.opened),
                None=>w.held_before_retirement(id.as_str(),SECTOR,m.opened),
            } && match self.joined{
                Some((n,at))=>n>0 && n!=m.number && n<=w.council_totals().filed
                    && self.invitation.map_or(n>m.number,|inv|inv==n) && m.tally.carried(false)
                    && at/MINUTES_PER_DAY>=m.implementation_day() && at/MINUTES_PER_DAY<m.deadline
                    && at<=w.clock.snapshot().total_minutes && at/MINUTES_PER_DAY<=m.closed.unwrap_or(m.deadline)
                    && offer.is_none_or(|o|o.proposed<=at && o.funded.as_ref().is_none_or(|(start,_,_)|*start>=at)),
                None=>m.stage!=Stage::Completed && offer.is_none_or(|o|o.funded.is_none()),
            }
    }

    pub(super) fn work_matches(&self,w:&InitialWorld,b:&Bargain)->bool{
        w.sector_recipe(b)==Some(self.recipe.as_str())
    }

    pub(super) fn waiting(&self)->bool{self.joined.is_none()}
}

impl InitialWorld {
    pub(super) fn sector_recipe(&self,b:&Bargain)->Option<&str>{
        let firm=self.organization(&b.operator)?.firm.as_ref()?;
        let line=self.enterprises.lines.get(firm)?;
        (line.plant.site()==b.site).then_some(line.plant.recipe.as_str())
    }

    fn sector_contact(&self,id:&OrgId,peer:&OrgId)->Option<(&str,&str)>{
        if peer==id{return None;}
        let a=self.bargaining_agent(id)?;
        let b=self.bargaining_agent(peer)?;
        let place=&self.organization(id.as_str())?.place;
        if self.organization(peer.as_str())?.place!=*place {
            return self.remote_comparison(id,peer,None).map(|_|(a,b));
        }
        let lang=self.character.system.language(a)?;
        (a!=b && self.organization(peer.as_str())?.place==*place
            && [a,b].into_iter().all(|p|self.current_place(p)==Some(place.as_str())
                && self.character.system.literacy(p).is_ok_and(|l|l.can_listen(lang)&&l.can_speak(lang)))
            && self.civic_legality(id.as_str())==Some(CivicLegality::Legal)
            && self.civic_legality(peer.as_str())==Some(CivicLegality::Legal)).then_some((a,b))
    }

    fn sector_pair(&self,id:&OrgId,peer:&OrgId,first:&Bargain,invitation:Option<u64>)->Option<Bargain>{
        let (a,b)=self.sector_contact(id,peer)?;
        if first.agent!=a || first.shop.is_some() || first.mediation.is_some(){return None;}
        let recipe=self.sector_recipe(first)?;
        let trade=&first.scope.as_ref()?.occupation;
        let mut second=self.work.factory_staff.keys().filter(|p|self.organization_has_member(peer.as_str(),p))
            .filter_map(|p|self.employee_bargain(peer,p,None)).find(|other|other.operator!=first.operator
                && other.site!=first.site && other.hours==first.hours && self.sector_recipe(other)==Some(recipe)
                && other.scope.as_ref().is_some_and(|s|s.occupation==*trade))?;
        if first.officer==b || second.officer==a{return None;}
        let elsewhere=self.organization(peer.as_str())?.place!=self.organization(id.as_str())?.place;
        let floor=if let Some(s)=&first.sector{
            if s.peer!=*peer || s.representative!=b || s.recipe!=recipe || s.invitation.is_some() || s.joined.is_some(){return None;}
            if elsewhere && self.remote_comparison(id,peer,Some((first,&second)))?!=s.floor{return None;}
            s.floor
        }else if elsewhere {
            self.remote_comparison(id,peer,Some((first,&second)))?
        }else{
            let cost=|org:&OrgId,terms:&Bargain|self.wage_group(org,terms).keys()
                .filter_map(|p|self.paid_factory_terms(p).map(|t|t.5)).min();
            cost(id,first)?.min(cost(peer,&second)?)
        };
        let mut own=first.clone();
        own.sector=Some(Sector{peer:peer.clone(),representative:b.into(),recipe:recipe.into(),floor,invitation:None,joined:None});
        second.sector=Some(Sector{peer:id.clone(),representative:a.into(),recipe:recipe.into(),floor,invitation,joined:None});
        for (org,terms) in [(id,&mut own),(peer,&mut second)]{
            terms.limit=floor;
            let group=self.wage_group(org,terms);
            terms.seats=group.len();
            if terms.seats==0 || terms.seats>512 || !self.enterprise_consent(&terms.operator,&terms.officer) || terms.total()? > self.workshop_license_budget(&terms.operator)?
                || group.keys().any(|p|self.org_registry.councils.offers.values().any(|o|
                    o.funded.as_ref().is_some_and(|(_,_,members)|members.contains(p)))){return None;}
        }
        Some(if invitation.is_some(){second}else{own})
    }

    fn consulted_peer(&self,id:&OrgId,other:&str)->bool {
        OrgId::new(other).ok().is_some_and(|peer|self.remote_comparison(id,&peer,None).is_some())
    }

    fn sector_start(&self,id:&OrgId)->Option<Bargain>{
        let first=self.wage_proposal(id)?;
        let place=&self.organization(id.as_str())?.place;
        self.organizations().filter(|o|o.kind==OrganizationKind::LaborUnion && o.id!=id.as_str() && (o.place==*place || self.consulted_peer(id,&o.id)))
            .filter_map(|o|OrgId::new(&o.id).ok())
            .filter(|peer|self.technology_known_by(peer.as_str(),TOPIC,self.clock.current_day())
                && !self.under_review_or_recent(peer,&Measure::Bargain(first.clone())))
            .find_map(|peer|self.sector_pair(id,&peer,&first,None))
    }

    pub(in crate::formal_bootstrap::council) fn awaiting_sector_invite(&self,id:&OrgId)->bool{
        let Some(union)=self.organization(id.as_str()).filter(|u|u.kind==OrganizationKind::LaborUnion) else{return false};
        self.organizations().filter(|o|o.kind==OrganizationKind::LaborUnion && o.id!=id.as_str() && (o.place==union.place || self.consulted_peer(id,&o.id)))
            .filter_map(|o|OrgId::new(&o.id).ok()).any(|peer|self.organization_motions(&peer).iter().any(|m|
                (m.stage.open() || m.stage.binding()) && self.clock.current_day()+DRAFT_DAYS+REVIEW_DAYS+1<m.deadline
                && matches!(&m.measure,Measure::Bargain(b) if b.sector.as_ref().is_some_and(|s|s.peer==*id && s.invitation.is_none() && s.waiting()))))
    }

    pub(in crate::formal_bootstrap) fn sector_study_site(&self,owner:&str)->bool{
        self.clock.current_date().year>=1912 && OrgId::new(owner).ok().and_then(|id|self.sector_start(&id)).is_some()
    }

    pub(in crate::formal_bootstrap::council) fn sector_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day()){return None;}
        for (&n,o) in &self.org_registry.councils.offers{
            let Ok(m)=self.motion(&o.union,n) else{continue};
            let Measure::Bargain(b)=&m.measure else{continue};
            if b.sector.as_ref().is_none_or(|s|s.peer!=*id || s.invitation.is_some() || !s.waiting())
                || self.clock.current_day()+DRAFT_DAYS+REVIEW_DAYS+1>=m.deadline{continue;}
            if let Some(reply)=self.sector_pair(&o.union,id,b,Some(n)){return Some(Measure::Bargain(reply));}
        }
        self.technology_known_by(id.as_str(),SECTOR,self.clock.current_day())
            .then(||self.sector_start(id)).flatten().map(Measure::Bargain)
    }
}

impl InitialWorld {
    pub(super) fn sector_terms_live(&self,id:&OrgId,b:&Bargain,s:&Sector)->bool{
        if !s.work_matches(self,b) || b.limit!=s.floor || b.shop.is_some() || b.mediation.is_some(){return false;}
        if s.joined.is_some(){return true;}
        let Some((a,peer))=self.sector_contact(id,&s.peer) else{return false};
        if a!=b.agent || peer!=s.representative{return false;}
        let Some(n)=s.invitation else{
            return self.technology_known_by(id.as_str(),SECTOR,self.clock.current_day());
        };
        let Ok(m)=self.motion(&s.peer,n) else{return false};
        let Measure::Bargain(first)=&m.measure else{return false};
        m.stage==Stage::Executing && self.clock.current_day()<m.deadline
            && self.org_registry.councils.offers.get(&n).is_some_and(|o|o.union==s.peer && o.funded.is_none())
            && self.sector_pair(&s.peer,id,first,Some(n)).as_ref()==Some(b)
    }

    // No funds are requested until both authorized agents have actually sealed
    // the same terms. From this point a firm's refusal affects only its own site.
    pub(super) fn join_sector_rolls(&mut self,id:&OrgId,n:u64,b:&Bargain)->io::Result<()>{
        let Some(s)=&b.sector else{return Ok(())};
        let Some(inv)=s.invitation else{return Ok(())};
        let m=self.motion(&s.peer,inv)?;
        let Measure::Bargain(first)=&m.measure else{return Err(invalid("缺联约原案"))};
        self.check_wage_offer(&s.peer,first)?;
        self.check_wage_offer(id,b)?;
        let now=self.clock.snapshot().total_minutes;
        for (body,number,other) in [(id,n,inv),(&s.peer,inv,n)]{
            let m=self.chamber_mut(body).motions.iter_mut().find(|m|m.number==number).unwrap();
            if let Measure::Bargain(terms)=&mut m.measure{
                terms.sector.as_mut().unwrap().joined=Some((other,now));
                m.note=format!("同业双方已签，联约对案 #{other} · 待本厂独立签约冻结班款");
            }
        }
        Ok(())
    }

    // Only an outstanding invitation gets an early hearing. No automatic vote.
    pub(in crate::formal_bootstrap::council) fn hear_sector_invitations(&mut self){
        let mut peers=BTreeSet::new();
        for (&n,o) in &self.org_registry.councils.offers{
            let Ok(m)=self.motion(&o.union,n) else{continue};
            let Measure::Bargain(b)=&m.measure else{continue};
            if let Some(s)=b.sector.as_ref().filter(|s|s.invitation.is_none() && s.waiting()){
                peers.insert(s.peer.clone());
            }
        }
        for peer in peers{
            if self.player_directs(peer.as_str()) || self.bargaining_agent(&peer)==Some(self.player.as_str()){continue;}
            let Ok(row)=self.meeting_body(&peer) else{continue};
            let slot=row.ruling_faction();
            let Some(text)=self.sector_agenda(&peer) else{continue};
            if !matches!(&text,Measure::Bargain(b) if b.sector.as_ref().is_some_and(|s|s.invitation.is_some()))
                || self.under_review_or_recent(&peer,&text){continue;}
            if let Ok(date)=self.draft_date(&peer,slot,&text){self.commit_motion(&peer,slot,text,date);}
        }
    }
}
