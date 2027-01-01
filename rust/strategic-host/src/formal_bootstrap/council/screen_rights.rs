//! A time-limited rule for one announced premiere and a single hall.
//! The producer retains the reel. Old bookings keep their signed terms.
use super::*;
const TOPIC:&str="cultural_censorship";
const TERM:i64=28;

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn screen_rule(&self,gov:&str,producer:&str,stamp:i64,venue:&str,day:i64)->Option<u64>{
        let id=OrgId::new(gov).ok()?;
        let motions=self.organization_motions(&id);
        let limit=motions.iter().find(|m|matches!(&m.measure,Measure::ScreenLimit{owner,premiere,host}
            if owner==producer && *premiere==stamp && host==venue)
            && m.stage==Stage::Completed && m.closed.is_some_and(|d|d<day && day.saturating_sub(d)<=TERM))?;
        (!motions.iter().any(|r|matches!(r.measure,Measure::ScreenRestore{rule,..} if rule==limit.number)
            && r.stage==Stage::Completed && r.closed.is_some_and(|d|d<day))).then_some(limit.number)
    }
    fn screen_legislature(&self,id:&OrgId)->bool{
        self.elected_revenue(id)==Some(true) && self.meeting_body(id).is_ok_and(|r|!r.affiliation().is_some_and(|link|link.terms.grants(SuperiorRight::Charter)))
            && self.constituency(id,Power::Members).iter().filter(|(_,w)|*w>0).count()>=2
    }
    pub(in crate::formal_bootstrap) fn distribution_docket(&self,gov:&str)->bool{
        self.political_organization(gov).is_some() && (self.public_screen_practice(gov) || !self.screen_cases(gov).is_empty())
            && OrgId::new(gov).is_ok_and(|id|self.screen_legislature(&id))
    }
    fn venue_petition(&self,local:&OrgId,gov:&OrgId,rule:u64)->Option<Measure>{
        let raw=local.as_str();
        let Measure::ScreenLimit{owner,premiere,host}=&self.motion(gov,rule).ok()?.measure else{return None};
        if host!=raw || self.screen_rule(gov.as_str(),owner,*premiere,host,self.clock.current_day())?!=rule
            || !self.screen_jurisdiction(gov.as_str(),&self.organization(host)?.place)
            || !self.meeting_body(local).is_ok_and(|r|matches!(r.kind(),Kind::Party|Kind::Guild))
            || !self.reading_budgets().any(|(buyer,_)|buyer==raw){return None;}
        Some(Measure::ScreenPetition{government:gov.as_str().into(),rule})
    }
    pub(super) fn screen_agenda(&self,id:&OrgId,automatic:bool)->Vec<Measure>{
        let mut rows=Vec::new();
        let Ok(row)=self.meeting_body(id) else{return rows};
        let raw=id.as_str();
        if automatic && self.player_directs(raw){return rows;}
        if matches!(row.kind(),Kind::Party|Kind::Guild){
            let Some(d)=self.organization(raw).and_then(|o|self.character_location_at(&o.place).admin_id) else{return rows};
            let Some(gov)=self.fiscal_district_owner(d).and_then(|g|OrgId::new(g).ok()) else{return rows};
            for m in self.organization_motions(&gov){
                if !matches!(&m.measure,Measure::ScreenLimit{host,..} if host==raw){continue;}
                if let Some(p)=self.venue_petition(id,&gov,m.number){rows.push(p);}
            }
            return rows;
        }
        if !row.kind().is_government() || !self.technology_known_by(raw,TOPIC,self.clock.current_day())
            || !self.screen_legislature(id){return rows;}
        for m in self.organization_motions(id){
            let Measure::ScreenLimit{host,..}=&m.measure else{continue};
            let Ok(local)=OrgId::new(host) else{continue};
            let Some(appeal)=self.venue_petition(&local,id,m.number) else{continue};
            if let Some(a)=self.organization_motions(&local).iter().find(|a|a.measure==appeal && a.stage==Stage::Completed){
                rows.push(Measure::ScreenRestore{rule:m.number,petition:a.number});
            }
        }
        if !automatic || row.charter().openness.get()<35{
            rows.extend(self.screen_cases(raw).into_iter().filter(|case|!self.organization_motions(id).iter()
                .any(|m|m.measure==*case && m.stage==Stage::Completed)));
        }
        rows
    }
    pub(super) fn valid_screen_record(&self,id:&OrgId,m:&Motion)->bool{
        let gov=id.as_str();
        let ok=match &m.measure{
            Measure::ScreenLimit{owner,premiere,host}=>self.held_before_retirement(gov,TOPIC,m.opened)
                && self.announced_premiere(owner,*premiere) && self.public_hall(host,m.opened) && self.organization_fund(host).is_some()
                && *premiere/crate::formal_bootstrap::MINUTES_PER_DAY<m.opened,
            Measure::ScreenPetition{government,rule}=>OrgId::new(government).ok().is_some_and(|authority|
                self.motion(&authority,*rule).is_ok_and(|a|matches!(&a.measure,Measure::ScreenLimit{host,..} if host==gov)
                    && a.stage==Stage::Completed && a.closed.is_some_and(|d|d<m.opened && m.opened.saturating_sub(d)<=TERM))),
            Measure::ScreenRestore{rule,petition}=>self.motion(id,*rule).is_ok_and(|a|{
                let Measure::ScreenLimit{host,..}=&a.measure else{return false};
                let Ok(local)=OrgId::new(host) else{return false};
                self.motion(&local,*petition).is_ok_and(|p|p.stage==Stage::Completed && p.closed.is_some_and(|d|d<=m.opened)
                    && matches!(&p.measure,Measure::ScreenPetition{government,rule:n} if government==gov && n==rule))
            }),
            _=>return true,
        };
        ok && m.basis==Power::Members && (!(m.stage.binding() || m.stage==Stage::Completed) || m.tally.carried(m.measure.protected()))
            && (m.stage!=Stage::Completed || m.closed.is_some_and(|d|d>=m.implementation_day()))
    }
}

impl InitialWorld{
    // An appeal is a proposal, not an extra vote in the government. Only
    // the assembly can lift its own rule before the automatic sunset.
    pub(super) fn present_screen_petitions(&mut self,day:i64,active:&[OrgId]){
        let filed=active.iter().flat_map(|id|self.organization_motions(id).iter().filter_map(move |m|{
            let Measure::ScreenPetition{government,rule}=&m.measure else{return None};
            (m.stage==Stage::Completed && m.closed==Some(day)).then(||(government.clone(),*rule,m.number))
        })).collect::<Vec<_>>();
        for (gov,rule,petition) in filed{
            let Ok(id)=OrgId::new(&gov) else{continue};
            if self.player_directs(&gov) || self.organization_motions(&id).iter().any(|m|!m.stage.finished()){continue;}
            let Ok(row)=self.meeting_body(&id) else{continue};
            let slot=row.ruling_faction();
            let request=Measure::ScreenRestore{rule,petition};
            if self.represents_faction(&id,slot,&self.player) || self.under_review_or_recent(&id,&request){continue;}
            let _=self.file_motion(&id,slot,request);
        }
    }
    pub(in crate::formal_bootstrap) fn screen_adoption(&self,gov:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        let Ok(id)=OrgId::new(gov) else{return};
        for m in self.organization_motions(&id).iter().filter(|m|m.stage==Stage::Completed){
            if let (Measure::ScreenLimit{host,premiere,..},Some(day))=(&m.measure,m.closed){
                out.signed(TOPIC,day,host.as_str(),format!("原片号 {premiere} · 第{}日至第{}日内映，复议通过可提前解除",day+1,day+TERM));
            }
        }
        self.restricted_shows(gov,out);
    }
}
