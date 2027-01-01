//! A vote only permits the local representative to compare a single
//! occupation and watch. It grants neither a wage mandate nor a proxy vote.
use super::*;
use crate::formal_ledger::MAX_AMOUNT;
const VALID:i64=28;

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consult {
    edge:String, local:usize, parties:[OrgId;2], agents:[String;2], sites:[String;2],
    recipe:String, occupation:String, hours:i64, limit:i64,
    settled:Option<CallBill>,
}

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct CallBill { day:i64, office:String, order:[u64;2], fees:[i64;2], accounts:[String;2],floor:i64 }

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct WageTalk {
    pub orgs:[String;2],pub agents:[String;2],pub accounts:[String;2],
    pub orders:[u64;2],pub floor:i64,pub topic:String,
}
impl Consult {
    pub(in crate::formal_bootstrap::council) fn description(&self)->String {
        format!("与 {} 通话一次 · {} / {} 小时 · 仅互核同工种班薪底线 · 本会会费上限 {} 分 · 工资须另议",self.parties[1-self.local].as_str(),self.recipe,self.hours,self.limit)
    }
    fn text(&self)->String{
        format!("{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",self.edge,self.parties[0].as_str(),self.parties[1].as_str(),
            self.agents[0],self.agents[1],self.sites[0],self.sites[1],self.recipe,self.occupation,self.hours)
    }
    pub(in crate::formal_bootstrap::council) fn ticket(&self)->Option<String> {
        Some(format!("trunk-call:{}:{}:{}",self.edge,self.settled.as_ref()?.day,self.local))
    }
    fn settled_reference(&self,b:&CallBill)->String {
        format!("{}|{}|{}|{}|{}|{}",self.text(),b.order[0],b.order[1],b.fees[0],b.fees[1],b.floor)
    }
    fn paid(&self,w:&InitialWorld,b:&CallBill)->bool {
        let batch=format!("trunk-call:{}:{}",self.edge,b.day);
        let reference=self.settled_reference(b);
        w.ledger.has_payment_batch(&batch) && (0..2).all(|i|{
            let id=format!("{batch}:{i}");
            w.ledger.payment_minute(&id)==Some(b.day*MINUTES_PER_DAY+15)
                && w.ledger.has_payment(&id,&b.accounts[i],&b.office,b.fees[i],"service_fee",&reference)
        })
    }
}
impl InitialWorld {
    fn union_call_delegate(&self,id:&OrgId)->Option<(&str,&str)> {
        let who=self.bargaining_agent(id)?;
        let place=self.organization(id.as_str())?.place.as_str();
        (self.current_place(who)==Some(place) && self.personal_signature_available(who)
            && self.civic_legality(id.as_str())==Some(CivicLegality::Legal)
            && self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day())).then_some((who,place))
    }
    fn consult_comparison(&self,parties:[OrgId;2],edge:&str,local:usize,limit:i64)->Option<(Consult,i64)> {
        let [a,b]=parties.each_ref().map(|id|self.union_call_delegate(id));
        let (x,p)=a?;
        let (y,q)=b?;
        let lang=self.character.system.language(x)?;
        if x==y || p==q || !parties.iter().any(|u|self.technology_known_by(u.as_str(),SECTOR,self.clock.current_day()))
            || ![x,y].into_iter().all(|who|self.character.system.literacy(who).is_ok_and(|l|l.can_listen(lang)&&l.can_speak(lang))){return None;}
        let a=self.wage_proposal(&parties[0])?;
        let b=self.wage_proposal(&parties[1])?;
        let recipe=self.sector_recipe(&a)?;
        let job=a.scope.as_ref()?.occupation.as_str();
        if a.operator==b.operator || a.site==b.site || a.hours!=b.hours || self.sector_recipe(&b)?!=recipe
            || b.scope.as_ref()?.occupation!=job || a.officer==y || b.officer==x {return None;}
        let cost=|i:usize,terms:&Bargain|self.wage_group(&parties[i],terms).keys()
            .filter_map(|p|self.paid_factory_terms(p).map(|t|t.5)).min();
        let floor=cost(0,&a)?.min(cost(1,&b)?);
        for (i,w) in [&a,&b].into_iter().enumerate(){
            if !self.wage_group(&parties[i],w).keys().any(|p|self.paid_factory_terms(p).is_some_and(|t|t.4<floor))
                || !self.enterprise_consent(&w.operator,&w.officer) || floor.checked_mul(w.seats as i64)?>self.workshop_license_budget(&w.operator)? {return None;}
        }
        Some((Consult{edge:edge.into(),local,parties,agents:[x.into(),y.into()],sites:[a.site,b.site],
            recipe:recipe.into(),occupation:job.into(),hours:a.hours,limit,settled:None},floor))
    }

    pub(in crate::formal_bootstrap::council) fn consult_agenda(&self,id:&OrgId)->Option<Measure>{
        if self.clock.current_date().year<1927 {return None;}
        let (_,place)=self.union_call_delegate(id)?;
        let center=self.market_center_at(place)?;
        let (edge,ends,i,limit)=self.union_switchboard(&center)?;
        if self.free_subscriptions(id)?.1<limit {return None;}
        self.org_registry.councils.sessions.keys().filter(|peer|*peer!=id).find_map(|other|{
            if self.market_center_at(self.union_call_delegate(other)?.1)?!=ends[1-i]{return None;}
            let mut parties=[id.clone(),other.clone()];
            if i==1{parties.swap(0,1);}
            let (c,_)=self.consult_comparison(parties,&edge,i,limit)?;
            Some(Measure::Consult(c))
        })
    }

    pub(in crate::formal_bootstrap::council) fn follow_consult(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()> {
        let m=self.motion(id,n)?;
        let Measure::Consult(c)=&m.measure else{return Err(invalid("缺工会通话议案"))};
        if self.labor_call_missed(n){return self.close_motion(id,n,Stage::Failed,"当班未能接通，未付话费，原授权不重用");}
        if day>=m.deadline || self.bargaining_agent(id)!=Some(c.agents[c.local].as_str()) {
            return self.close_motion(id,n,Stage::Revoked,"代表更换或授权到期，未付话费");
        }
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        m.stage=Stage::Executing;
        m.note="待双方各自议决、代表到岗、会费与线路复核；未通不付".into();
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn authorized_talk(&self,edge:&str,ends:&[String;2],fees:[i64;2],day:i64,live:bool)->Option<WageTalk>{
        self.org_registry.councils.sessions.iter().find_map(|(id,body)|{
            let (a,c)=body.motions.iter().find_map(|m|match &m.measure{
                Measure::Consult(c) if c.local==0 && c.edge==edge && m.stage.binding()=>Some((m,c)),_=>None})?;
            let b=self.organization_motions(&c.parties[1]).iter().find(|m|matches!(&m.measure,
                Measure::Consult(q) if m.stage.binding() && q.local==1 && q.text()==c.text() && q.limit>=fees[1]))?;
            if id!=&c.parties[0] || fees[0]>c.limit {return None;}
            let (now,floor)=self.consult_comparison(c.parties.clone(),edge,0,c.limit)?;
            if &now!=c {return None;}
            let mut accounts=[String::new(),String::new()];
            for (i,m) in [a,b].into_iter().enumerate(){
                let key=&c.parties[i];
                let p=&c.agents[i];
                if !self.same_mandate(key,m) || m.implementation_day()>=day || day>=m.deadline
                    || self.market_center_at(self.organization(key.as_str())?.place.as_str())?!=ends[i]
                    || self.player_directs(key.as_str()) && p!=&self.player
                    || live && (self.work.booking(p).is_some() || self.character_action_busy(p) || self.on_regime_strike(p) || !self.eligible_for_civil_work(p)) {return None;}
                let (account,free)=self.free_subscriptions(key)?;
                if free<fees[i]{return None;}
                accounts[i]=account;
            }
            Some(WageTalk{orgs:c.parties.each_ref().map(|i|i.as_str().to_owned()),agents:c.agents.clone(),
                accounts,orders:[a.number,b.number],floor,topic:c.text()})
        })
    }
    pub(in crate::formal_bootstrap) fn finish_talk(&mut self,t:&WageTalk,fees:[i64;2],day:i64,office:&str)->io::Result<()> {
        for (i,n) in t.orders.iter().enumerate() {
            let id=OrgId::new(&t.orgs[i])?;
            let m=self.chamber_mut(&id).motions.iter_mut().find(|m|m.number==*n).ok_or_else(||invalid("缺工会通话授权"))?;
            let Measure::Consult(c)=&mut m.measure else{return Err(invalid("通话授权已变"))};
            c.settled=Some(CallBill{day,office:office.into(),order:t.orders,fees,accounts:t.accounts.clone(),floor:t.floor});
            self.close_motion(&id,*n,Stage::Completed,&format!("已互核同岗班薪底线 {} 分，28日内可另提联合议薪，未签工资合同",t.floor))?;
        }
        Ok(())
    }


    pub(in crate::formal_bootstrap::council) fn valid_consult(&self,id:&OrgId,m:&Motion)->bool{
        let Measure::Consult(c)=&m.measure else{return true};
        if c.local>1 || c.parties[c.local]!=*id || c.parties[0]==c.parties[1] || c.agents[0]==c.agents[1]
            || c.agents.iter().any(|a|!a.starts_with("person:")) || c.sites[0]==c.sites[1]
            || !(1..=24).contains(&c.hours) || c.recipe.is_empty() || c.occupation.is_empty() || c.edge.is_empty()
            || !(1..=MAX_AMOUNT).contains(&c.limit) || m.basis!=Power::Members
            || (m.stage.binding() || m.stage==Stage::Completed) && !m.tally.carried(false){return false;}
        let Some(b)=&c.settled else{return m.stage!=Stage::Completed};
        m.stage==Stage::Completed && m.closed==Some(b.day) && b.day>m.implementation_day() && b.day<m.deadline
            && b.order[c.local]==m.number && b.order[0]!=b.order[1] && b.fees[c.local]<=c.limit
            && b.floor>0 && b.accounts[0]!=b.accounts[1] && b.fees.iter().all(|v|*v>0)
            && b.day<=self.clock.current_day() && c.paid(self,b)
    }

    pub(super) fn remote_comparison(&self,id:&OrgId,peer:&OrgId,terms:Option<(&Bargain,&Bargain)>)->Option<i64>{
        let (a,_)=self.union_call_delegate(id)?;
        let (b,_)=self.union_call_delegate(peer)?;
        self.organization_motions(id).iter().rev().find_map(|m|{
            let Measure::Consult(c)=&m.measure else{return None};
            let bill=c.settled.as_ref()?;
            let i=c.local;
            if c.parties[1-i]!=*peer || c.agents[i]!=a || c.agents[1-i]!=b
                || m.stage!=Stage::Completed || self.clock.current_day()-bill.day>=VALID || !c.paid(self,bill)
                || self.ledger.disputed(&format!("trunk-call:{}:{}",c.edge,bill.day))
                || (0..2).any(|j|self.ledger.disputed(&format!("trunk-call:{}:{}:{j}",c.edge,bill.day))) {return None;}
            let other=self.motion(peer,bill.order[1-i]).ok()?;
            if !matches!(&other.measure,Measure::Consult(q) if other.stage==Stage::Completed
                && q.text()==c.text() && q.settled.as_ref()==Some(bill)){return None;}
            if let Some((left,right))=terms {
                if c.sites[i]!=left.site || c.sites[1-i]!=right.site || left.hours!=c.hours
                    || self.sector_recipe(left)?!=c.recipe || left.scope.as_ref()?.occupation!=c.occupation{return None;}
            }
            Some(bill.floor)
        })
    }
}
