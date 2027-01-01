//! Voluntary conciliation. The local reading contact identifies an independent
//! coordinator, never a proxy for either party. Only a later countersignature
//! reserves cash. A rejected proposal changes no original pay claim.
use super::*;

pub(super) const ARBITRATION:&str="labour_arbitration";

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mediation {
    host:String,
    coordinator:String,
    tickets:[String;2],
    // Minute and per-person ceiling. Neither party may change it after seal.
    award:Option<(i64,i64)>,
}

impl Mediation {
    pub(super) fn receipts(&self)->&[String;2]{&self.tickets}
    pub(super) fn automatic(&self,w:&InitialWorld)->bool{self.coordinator!=w.player && !w.player_directs(&self.host)}
    pub(super) fn pending(&self)->bool{self.award.is_none()}
    pub(super) fn ceiling(&self,limit:i64)->i64{
        self.award.map_or(limit/2+limit%2,|(_,v)|v)
    }
    pub(super) fn title(&self,limit:i64)->String{
        if let Some((_,value))=self.award{format!("{} 已调解，每人限 {} 分，须双方签收",self.host,value)}
        else{format!("委托 {} 调解，每人上限可定在 {} 至 {} 分，须双方签收",self.host,self.ceiling(limit),limit)}
    }

    pub(super) fn available(&self,w:&InitialWorld,id:&OrgId,b:&Bargain)->bool{
        let Ok(other)=OrgId::new(&self.host) else{return false};
        let who=&self.coordinator;
        self.host!=id.as_str() && self.host!=b.operator && *who!=b.agent && *who!=b.officer
            && w.local_delegate(&other)==Some(who.as_str())
            && !w.organization_has_member(id.as_str(),who) && !w.factory_employee(&b.operator,who)
            && !w.organization_has_member(&self.host,&b.agent) && !w.organization_has_member(&self.host,&b.officer)
            && w.organization(id.as_str()).is_some_and(|u|w.organization(&self.host)
                .is_some_and(|r|r.place==u.place && w.current_place(who)==Some(r.place.as_str())
                    && w.current_place(&b.agent)==Some(r.place.as_str())))
            && w.character.system.language(&b.agent).is_some_and(|language|w.character.system.literacy(who)
                .is_ok_and(|s|s.can_speak(language) && s.can_listen(language)))
    }

    pub(super) fn valid(&self,w:&InitialWorld,id:&OrgId,b:&Bargain,m:&Motion)->bool{
        b.shop.is_none() && b.scope.is_some() && b.limit>=2 && self.host!=id.as_str()
            && self.host!=b.operator && self.coordinator.starts_with("person:")
            && self.coordinator!=b.agent && self.coordinator!=b.officer
            && w.held_before_retirement(id.as_str(),ARBITRATION,m.opened)
            && w.conference_receipts(id.as_str(),&self.host,&self.tickets,m.opened)
            && match self.award{
                None=>m.stage!=Stage::Completed && !w.org_registry.councils.offers.contains_key(&m.number),
                Some((at,value))=>at/MINUTES_PER_DAY>=m.implementation_day() && at/MINUTES_PER_DAY<m.deadline
                    && at<=w.clock.snapshot().total_minutes && at/MINUTES_PER_DAY<=m.closed.unwrap_or(m.deadline)
                    && (b.limit/2+b.limit%2..=b.limit).contains(&value) && m.tally.carried(false)
                    && matches!(m.stage,Stage::Executing|Stage::Completed|Stage::Failed|Stage::Revoked)
                    && w.org_registry.councils.offers.get(&m.number).is_none_or(|o|o.proposed>=at),
            }
    }
}

impl InitialWorld {
    fn arbitration_case(&self,id:&OrgId)->Option<Bargain>{
        let (host,tickets)=self.local_conference_partner(id.as_str())?;
        let coordinator=self.local_delegate(&OrgId::new(host).ok()?)?;
        let mut b=self.wage_proposal(id)?;
        if b.limit<2 || self.wage_group(id,&b).keys().any(|p|self.org_registry.councils.offers.values()
            .any(|o|o.funded.as_ref().is_some_and(|(_,_,people)|people.contains(p)))){return None;}
        let a=Mediation{host:host.into(),coordinator:coordinator.into(),tickets,award:None};
        if !a.available(self,id,&b){return None;}
        b.mediation=Some(a);
        Some(b)
    }

    pub(in crate::formal_bootstrap) fn arbitration_site(&self,owner:&str)->bool{
        OrgId::new(owner).ok().and_then(|id|self.arbitration_case(&id)).is_some()
            || self.settled_bargain_drill(owner,true)
    }

    pub(in crate::formal_bootstrap::council) fn arbitration_agenda(&self,id:&OrgId)->Option<Measure>{
        self.technology_known_by(id.as_str(),ARBITRATION,self.clock.current_day())
            .then(||self.arbitration_case(id)).flatten().map(Measure::Bargain)
    }

    pub(super) fn arbitration_quote(&self,id:&OrgId,m:&Motion)->Option<i64>{
        let Measure::Bargain(b)=&m.measure else{return None};
        let a=b.mediation.as_ref()?;
        if !a.pending() || m.stage!=Stage::Executing || self.clock.current_day()<m.implementation_day()
            || self.clock.current_day()>=m.deadline || !m.tally.carried(false){return None;}
        self.check_wage_offer(id,b).ok()?;
        let free=self.workshop_license_budget(&b.operator)? / b.seats as i64;
        Some(free.min(b.limit))
    }

    pub(super) fn sign_arbitration(&mut self,id:&OrgId,n:u64,manual:bool)->io::Result<()>{
        let m=self.motion(id,n)?;
        let value=self.arbitration_quote(id,m).ok_or_else(||invalid("调解条件已变化"))?;
        let Measure::Bargain(b)=&m.measure else{return Err(invalid("缺议薪原案"));};
        let a=b.mediation.as_ref().unwrap();
        if manual && a.coordinator!=self.player || !manual && (a.coordinator==self.player || self.player_directs(&a.host)){
            return Err(invalid("须调解人本人签署"));
        }
        let now=self.clock.snapshot().total_minutes;
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        if let Measure::Bargain(b)=&mut m.measure{
            b.mediation.as_mut().unwrap().award=Some((now,value));
            m.note=format!("调解人已签，每人上限 {value} 分，待工会与企业分别签收。原薪照旧");
        }
        Ok(())
    }

    pub(super) fn arbitration_inbox(&self,id:&OrgId)->Vec<(OrgId,u64,String)>{
        if self.local_delegate(id)!=Some(self.player.as_str()){return Vec::new();}
        self.org_registry.councils.sessions.iter().flat_map(|(union,c)|c.motions.iter().filter_map(move|m|{
            let Measure::Bargain(b)=&m.measure else{return None};
            let a=b.mediation.as_ref()?;
            if a.host!=id.as_str() || a.coordinator!=self.player{return None;}
            let value=self.arbitration_quote(union,m)?;
            Some((union.clone(),m.number,format!("签发调解建议 #{} · {} 与 {} · {} 人，每人至多 {} 分，双方可不签",
                m.number,union.as_str(),b.operator,b.seats,value)))
        })).collect()
    }
}

impl InitialWorld {
    // Use an ordinary, successfully settled agreement to rehearse a review.
    // A live default or a jointly accepted award is still required to collect.
    pub(super) fn settled_bargain_drill(&self,owner:&str,mediate:bool)->bool{
        let Ok(id)=OrgId::new(owner) else{return false};
        let Some(agent)=self.bargaining_agent(&id) else{return false};
        let contact=if mediate{
            let Some((host,tickets))=self.local_conference_partner(owner) else{return false};
            let Ok(other)=OrgId::new(host) else{return false};
            let Some(coordinator)=self.local_delegate(&other) else{return false};
            Some(Mediation{host:host.into(),coordinator:coordinator.into(),tickets,award:None})
        }else{None};
        self.organization_motions(&id).iter().any(|m|{
            let Measure::Bargain(b)=&m.measure else{return false};
            if m.stage!=Stage::Completed || b.agent!=agent || b.scope.is_none() || b.relief.is_some()
                || b.mediation.is_some() || !self.organization_operating(&b.operator)
                || contact.as_ref().is_some_and(|a|b.limit<2 || !a.available(self,&id,b)){return false;}
            let batch=payroll(m.number);
            self.ledger.has_payment_batch(&batch) && !self.ledger.disputed(&batch)
                && self.organization_members(owner).into_iter().any(|member|{
                    let who=member.person;
                    let key=format!("{batch}:{who}");
                    self.ledger.payment_minute(&key).is_some_and(|at|self.paid_study_sample(owner,at,[key]))
                        && self.paid_factory_terms(who).is_some_and(|(site,op,..)|site==b.site && op==b.operator)
                })
        })
    }
}
