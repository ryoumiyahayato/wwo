// A recall names the grant, not just the seat or expiry. A returned and
// re-issued seat can have the same actor and dates on two distinct receipts.
use super::*;

impl InitialWorld {
    fn recall_choices(&self,id:&OrgId,study:bool)->Vec<Measure> {
        let Some(body)=self.org_registry.councils.sessions.get(id).filter(|c|!c.participation.is_empty()) else {return vec![]};
        let day=self.clock.current_day();
        if !study && !self.technology_known_by(id.as_str(),"delegate_recall",day) {return vec![];}
        if self.delegation_body(id).is_none() {return vec![];}
        let lead=if !study {0} else {i64::from(RECALL_DAYS)
            + if self.technology_known_by(id.as_str(),"delegate_mandates",day) {0} else {COMMISSION_DAYS}};
        body.participation.iter().filter_map(|(person,p)| {
            let slot=p.joined?;
            let until=p.representative_until;
            if until<=day+lead+DRAFT_DAYS+REVIEW_DAYS+1 || p.chair_until>day
                || self.faction_chair(id,slot)==Some(person.as_str())
                || !self.council_member(id,person) {return None;}
            let receipt=self.delegate_receipt_for(id,person,slot,until)?;
            Some(Measure::Recall{person:person.clone(),slot,until,receipt})
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn recall_site(&self,owner:&str)->bool {
        OrgId::new(owner).is_ok_and(|id|!self.recall_choices(&id,true).is_empty())
    }

    pub(super) fn recall_agenda(&self,id:&OrgId)->Vec<Measure> {
        if !self.council_member(id,&self.player) {return vec![];}
        self.recall_choices(id,false)
    }

    pub(super) fn disputed_seat(&self,row:&Org)->Option<(usize,Measure)> {
        if self.player_directs(row.id().as_str()) {return None;}
        self.recall_choices(row.id(),false).into_iter().find_map(|m| {
            let Measure::Recall{slot,..}=m else {return None};
            let bloc=row.factions().get(slot)?;
            (bloc.discontent.get()>=40 && row.demand(slot).is_some_and(|d|d.progress.get()>=40))
                .then_some((slot,m))
        })
    }

    pub(super) fn check_recall(&self,id:&OrgId,m:&Measure)->io::Result<()> {
        let Measure::Recall{person,slot,until,receipt}=m else {return Err(invalid("无撤换原件"))};
        let day=self.clock.current_day();
        let p=self.participation(id,person);
        if !self.technology_known_by(id.as_str(),"delegate_recall",day)
            || self.delegation_body(id).is_none() || !self.council_member(id,person)
            || p.joined!=Some(*slot) || p.representative_until!=*until || *until<=day
            || p.chair_until>day || self.faction_chair(id,*slot)==Some(person.as_str())
            || self.delegate_receipt_for(id,person,*slot,*until)!=Some(*receipt) {
            return Err(invalid("原代表授权已失效、换任或另有领袖职权"));
        }
        Ok(())
    }

    pub(super) fn recall_delegate(&mut self,id:&OrgId,m:&Measure)->io::Result<()> {
        self.check_recall(id,m)?;
        let Measure::Recall{person,slot,..}=m else {return Err(invalid("无撤换原件"))};
        self.chamber_mut(id).participation.get_mut(person)
            .ok_or_else(||invalid("派籍已失效"))?.representative_until=0;
        self.clear_personal_instructions(id,*slot,person);
        Ok(())
    }

    pub(super) fn valid_recall(&self,id:&OrgId,m:&Motion,seats:usize)->bool {
        let Measure::Recall{person,slot,until,receipt}=&m.measure else {return true};
        m.basis==Power::Members && *slot<seats && !person.is_empty() && *receipt>0
            && *receipt<=self.org_registry.councils.totals.agreements
            && until.checked_sub(m.opened).is_some_and(|d|(1..=REPRESENTATION_DAYS).contains(&d))
            && (m.stage!=Stage::Completed || m.closed.is_some_and(|d|d<*until))
            && self.held_before_retirement(id.as_str(),"delegate_recall",m.opened)
            && self.original_delegate_receipt(id,person,*slot,*until,*receipt)
    }

    pub(in crate::formal_bootstrap) fn delegation_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {

        let Ok(id)=OrgId::new(owner) else {return};
        self.home_adoption(&id,out);
        self.appeals_adoption(&id,out);
        self.secret_adoption(&id,out);
        self.income_adoption(&id,out);
        self.pension_adoption(&id,out);
        self.injury_adoption(&id,out);
        self.relief_adoption(&id,out);
        self.wage_adoption(&id,out);
        self.conference_adoption(&id,out);
        if !out.has("delegate_mandates") && !out.has("delegate_recall"){return;}
        let Some(body)=self.org_registry.councils.sessions.get(&id) else {return};
        for m in &body.motions {
            let subject=match m.measure {
                Measure::Mandate{..}=>"delegate_mandates",
                Measure::Recall{..}=>"delegate_recall",
                _=>continue,
            };
            if !out.has(subject) {continue;}
            let site=format!("会员议案 #{}",m.number);
            if m.stage==Stage::Completed {
                if let Some(day)=m.closed {out.used(subject,day,site,1,if m.seal.is_some() {"次用印"} else {"次撤换"});}
            } else if !m.stage.finished() {
                out.signed(subject,m.opened,site,"会员议程已登记");
            }
        }
    }
}
