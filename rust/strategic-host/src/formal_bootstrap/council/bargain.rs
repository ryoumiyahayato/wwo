//! One member mandate and one employer authorization. Only a later ordinary
//! factory watch can earn the supplement. Existing wage claims remain senior.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY,formal_ledger::PaymentLeg};
use crate::formal_bootstrap::organization_registration::{CivicLegality,OrganizationKind};

mod consult;
pub use consult::Consult;
pub(in crate::formal_bootstrap) use consult::WageTalk;
mod sector;
use sector::{Sector,SECTOR};
mod enforcement;
use enforcement::{Complaint,ENFORCEMENT};
mod arbitration;
use arbitration::{ARBITRATION,Mediation};
mod hours;
use hours::{HOURS,Relief};
mod works;
use works::{ShopFloor,WORKS};

const TOPIC:&str="collective_bargaining";

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bargain {
    pub(super) operator:String,
    site:String,
    agent:String,
    officer:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    scope:Option<Trade>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    shop:Option<ShopFloor>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    mediation:Option<Mediation>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    sector:Option<Sector>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    relief:Option<Relief>,
    hours:i64,
    limit:i64,
    seats:usize,
}

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Trade {
    charter:crate::org_core::Charter,
    occupation:String,
}

impl Bargain {
    pub(super) fn label(&self)->String {
        if self.relief.is_some(){return format!("{} · 矿厂普工每日最多8小时，签后隔日起首个超时生产日增配轮休，缺员限产。原计件额按实耗人时分配",self.site);}
        if let Some(s)=&self.sector{return format!("{} · {} 小时 · {} 人 · {}",self.site,self.hours,self.seats,s.title());}
        if let Some(a)=&self.mediation{return format!("{} · {} 小时新班 · {} 人 · {}",self.site,self.hours,self.seats,a.title(self.limit));}
        if let Some(s)=&self.shop{return format!("{} · {} · 最多 {} 人，每人新班补降薪上限 {} 分",self.site,s.label(self.hours),self.seats,self.limit);}
        format!("{} · {} 新班限 {} 小时 · 最多 {} 人 · 每人补足生活差额上限 {} 分",self.site,match self.scope.as_ref().map(|s|s.occupation.as_str()){Some("farmer")=>"农工",Some(_)=>"普工",None=>"原班"},self.hours,self.seats,self.limit)
    }
    pub(super) fn mediation_receipts(&self)->Option<&[String;2]>{self.mediation.as_ref().map(Mediation::receipts)}
    fn payable(&self)->i64{self.mediation.as_ref().map_or(self.limit,|a|a.ceiling(self.limit))}
    fn total(&self)->Option<i64>{self.payable().checked_mul(i64::try_from(self.seats).ok()?)}
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer {
    union:OrgId,
    proposed:i64,
    funded:Option<(i64,String,BTreeSet<String>)>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    complaint:Option<Complaint>,
}

fn hold(n:u64)->String{format!("union-shift:{n}")}
pub(super) fn payroll(n:u64)->String{format!("union-wage:{n}")}

impl InitialWorld {
    pub(super) fn bargaining_agent(&self,id:&OrgId)->Option<&str>{
        let raw=id.as_str();
        if self.organization(raw)?.kind!=OrganizationKind::LaborUnion
            || self.civic_legality(raw)==Some(CivicLegality::Underground)
            || !self.organization_operating(raw) || self.constituency(id,Power::Members).is_empty(){return None;}
        let agent=self.active_coordinator(raw)?;
        self.require_coordinator(raw,agent).ok()?;
        Some(agent)
    }

    // Named factory workers replace ordinary posts only. A mixed shift has
    // no individual occupation marker, so do not assign one by assumption.
    fn shift_occupation(&self,who:&str)->Option<String>{
        let b=self.work.factory_staff.get(who)?;
        let firm=self.organization(&b.operator)?.firm.as_ref()?;
        let line=self.enterprises.lines.get(firm)?;
        if line.plant.site()!=b.site{return None;}
        let method=line.method_on(b.end/MINUTES_PER_DAY)?;
        let mut jobs=method.labor.iter().filter(|j|j.workers>0 && j.skill_id.is_none()
            && matches!(j.occupation_id.as_str(),"farmer"|"laborer"));
        let job=&jobs.next()?.occupation_id;
        jobs.all(|j|&j.occupation_id==job).then(||job.clone())
    }

    fn wage_group(&self,id:&OrgId,b:&Bargain)->BTreeMap<String,i64>{
        self.work.factory_staff.keys().map(String::as_str).filter(|p|self.organization_has_member(id.as_str(),p)).filter_map(|person|{
            if person==b.agent || person==b.officer || b.scope.as_ref().is_some_and(|s|self.shift_occupation(person).as_deref()!=Some(s.occupation.as_str())) {return None;}
            let (site,op,_,hours,wage,cost)=self.paid_factory_terms(person)?;
            let cost=if let Some(s)=&b.sector{if !s.work_matches(self,b){return None;}s.floor}else if let Some(s)=&b.shop{if !s.applies(self,person){return None;}s.floor(hours)?}else{cost};
            (site==b.site && op==b.operator && hours==b.hours && cost>wage)
                .then(||(person.to_owned(),cost-wage))
        }).collect()
    }

    fn wage_proposal(&self,id:&OrgId)->Option<Bargain>{
        self.bargaining_agent(id)?;
        self.work.factory_staff.keys().map(String::as_str)
            .filter(|p|self.organization_has_member(id.as_str(),p))
            .find_map(|person|self.employee_bargain(id,person,None))
    }

    fn employee_bargain(&self,id:&OrgId,person:&str,shop:Option<ShopFloor>)->Option<Bargain>{
        let agent=self.bargaining_agent(id)?;
        let (site,operator,_,hours,wage,cost)=self.paid_factory_terms(person)?;
        let cost=if let Some(s)=&shop{s.floor(hours)?}else{cost};
        if wage>=cost || agent==person {return None;}
        let key=OrgId::new(&operator).ok()?;
        let officer=self.org_registry.office_person(&key)
            .or_else(||self.organization(&operator)?.principal()).unwrap_or(&operator).to_owned();
        if officer==agent || officer==person {return None;}
        let row=self.meeting_body(&key).ok()?;
        let charter=row.charter();
        let occupation=self.shift_occupation(person)?;
        if row.status()!=Status::Active{return None;}
        let mut b=Bargain{operator,site,agent:agent.into(),officer,scope:Some(Trade{charter,occupation}),shop,mediation:None,sector:None,relief:None,hours,limit:0,seats:0};
        let group=self.wage_group(id,&b);
        b.seats=group.len(); if b.seats>512{return None;}
        b.limit=(*group.values().max()?).min(self.workshop_license_budget(&b.operator)?/b.seats as i64);
        if b.shop.is_some(){b.limit=b.limit.min(cost/hours).min(cost-wage);}
        (b.limit>0).then_some(b)
    }

    pub(super) fn fresh_wage_draft(&self,id:&OrgId,slot:usize,b:&Bargain)->bool{
        b.relief.as_ref().is_none_or(|_|self.hours_agenda(id).as_ref()==Some(&Measure::Bargain(b.clone())))
            && b.sector.as_ref().is_none_or(|s|s.waiting() && self.sector_agenda(id).as_ref()==Some(&Measure::Bargain(b.clone())))
            && b.mediation.as_ref().is_none_or(|a|a.pending() && self.arbitration_agenda(id).as_ref()==Some(&Measure::Bargain(b.clone())))
            && b.shop.as_ref().is_none_or(|s|s.has_voice(slot,&self.player)
            && self.works_agenda(id).as_ref()==Some(&Measure::Bargain(b.clone())))
    }

    pub(in crate::formal_bootstrap) fn bargaining_site(&self,owner:&str)->bool{
        OrgId::new(owner).ok().and_then(|id|self.wage_proposal(&id)).is_some()
    }

    pub(super) fn wage_agenda(&self,id:&OrgId)->Option<Measure>{
        self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day())
            .then(||self.wage_proposal(id)).flatten().map(Measure::Bargain)
    }

    pub(super) fn check_wage_offer(&self,id:&OrgId,b:&Bargain)->io::Result<()>{
        if b.relief.is_some(){return self.check_hours_offer(id,b);}
        let key=OrgId::new(&b.operator)?;
        let officer=self.org_registry.office_person(&key)
            .or_else(||self.organization(&b.operator)?.principal()).unwrap_or(&b.operator);
        let row=self.meeting_body(&key)?;
        let group=self.wage_group(id,b);
        if b.sector.as_ref().is_some_and(|s|!self.sector_terms_live(id,b,s))
            || b.mediation.as_ref().is_some_and(|a|!a.available(self,id,b)
                || !self.technology_known_by(id.as_str(),ARBITRATION,self.clock.current_day())
                || self.org_registry.councils.offers.values().any(|o|o.funded.as_ref().is_some_and(|(_,_,people)|group.keys().any(|p|people.contains(p)))))
            || b.shop.as_ref().is_some_and(|s|!s.authorized(self,id) || !s.included(&group))
            || row.status()!=Status::Active || b.scope.as_ref().is_some_and(|s|row.charter()!=s.charter) || !self.enterprise_consent(&b.operator,officer)
            || !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day())
            || self.bargaining_agent(id)!=Some(b.agent.as_str()) || officer!=b.officer || officer==b.agent
            || b.limit<=0 || b.seats==0 || b.seats>512 || group.len()!=b.seats
            || b.total().is_none_or(|sum|self.workshop_license_budget(&b.operator).is_none_or(|free|free<sum)){
            return Err(invalid("工种名册、生活缺口、代表或企业周转余款不符"));
        }
        Ok(())
    }

    fn make_wage_offer(&mut self,id:&OrgId,n:u64)->io::Result<()>{
        let Measure::Bargain(b)=self.motion(id,n)?.measure.clone() else{return Err(invalid("缺议薪原案"))};
        self.join_sector_rolls(id,n,&b)?;
        self.org_registry.councils.offers.insert(n,Offer{union:id.clone(),proposed:self.clock.snapshot().total_minutes,funded:None,complaint:None});
        {
            let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
            if let Measure::Bargain(inner)=&m.measure{
                if inner.relief.is_some(){m.note="会员代表已签，待厂方接受普工八小时轮休与缺员限产".into();}
                else if inner.sector.as_ref().is_some_and(Sector::waiting){m.note="本会代表已签，待同业独立表决与签署，不占企业款".into();}
                else if inner.sector.is_none(){m.note="工会代表已签，待企业确认预留一班补薪".into();}
            }
        }
        Ok(())
    }

    fn fund_wage_offer(&mut self,id:&OrgId,n:u64,b:&Bargain)->io::Result<()>{
        if b.sector.as_ref().is_some_and(Sector::waiting){return Err(invalid("同业代表尚未共同签署"));}
        self.check_wage_offer(id,b)?;
        if b.relief.is_some(){return self.sign_mine_hours(id,n,b);}
        let now=self.clock.snapshot().total_minutes;
        let group:BTreeSet<_>=self.wage_group(id,b).into_keys().collect();
        let book=&self.org_registry.councils;
        if book.offers.get(&n).is_none_or(|o|o.union!=*id || o.funded.is_some())
            || book.offers.values().any(|o|o.funded.as_ref().is_some_and(|(_,_,people)|!people.is_disjoint(&group)))
            {return Err(invalid("工人已有补薪合同或原授权已结束"));}
        let account=self.organization(&b.operator).and_then(|r|r.account.clone()).ok_or_else(||invalid("无雇主账户"))?;
        // Earlier proposals did not contain a trade. Keep the authorized
        // amount and lock its actual workforce only on first countersignature.
        let scope=if b.scope.is_none(){
            let occupation=group.first().and_then(|p|self.shift_occupation(p)).ok_or_else(||invalid("缺实际工种"))?;
            if group.iter().any(|p|self.shift_occupation(p).as_deref()!=Some(occupation.as_str())){
                return Err(invalid("工种不一，须分案议薪"));
            }
            Some(Trade{occupation,charter:self.meeting_body(&OrgId::new(&b.operator)?)?.charter()})
        }else{None};
        self.ledger.reserve(&hold(n),&account,b.total().unwrap())?;
        if let Some(scope)=scope {
            if let Measure::Bargain(terms)=&mut self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().measure{
                terms.scope=Some(scope);
            }
        }
        self.org_registry.councils.offers.get_mut(&n).unwrap().funded=Some((now,account,group));
        self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().note=
            "双方已签。先保留已排班，次日起三日内首个合格新班按实补差，余款解冻。".into();
        Ok(())
    }

    pub(super) fn follow_bargain(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()>{
        let m=self.motion(id,n)?;
        let Measure::Bargain(b)=m.measure.clone() else{return Err(invalid("缺谈判原件"));};
        let o=self.org_registry.councils.offers.get(&n);
        if day>=m.deadline || o.and_then(|o|o.funded.as_ref()).is_some_and(|(at,_,_)|
            self.clock.snapshot().total_minutes>*at+4*MINUTES_PER_DAY) {
            return self.close_motion(id,n,Stage::Revoked,"谈判或新班期限届满，未领款解冻");
        }
        if day<m.implementation_day() || o.is_some_and(|o|o.funded.is_some()){return Ok(());}
        if b.relief.as_ref().is_some_and(|r|r.signed.is_some()){return Ok(());}
        let offered=o.is_some();
        let pending=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        pending.stage=Stage::Executing;
        if self.check_wage_offer(id,&b).is_err(){
            self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().note=if b.relief.is_some(){"待复核实付矿班、超时工位与双方签署人"}else{"待复核在岗名册、签署人及企业可付余款"}.into();
            return Ok(());
        }
        if let Some(a)=b.mediation.as_ref().filter(|a|a.pending()){
            if a.automatic(self){self.sign_arbitration(id,n,false)?;}
            else{self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().note="待受托协调人提出一班调解额，双方尚未签收".into();}
            return Ok(());
        }
        if !offered {
            if b.agent==self.player || self.player_directs(id.as_str()){
                self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().note="会员已授权，待工会代表提交".into();
                return Ok(());
            }
            if let Err(e)=self.make_wage_offer(id,n){
                self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().note=format!("待重新核对签约条件 · {e}");
                return Ok(());
            }
        }
        if b.sector.as_ref().is_some_and(Sector::waiting){return Ok(());}
        if b.officer!=self.player && !self.player_directs(&b.operator)
            && self.fund_wage_offer(id,n,&b).is_err(){
            self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap().note=if b.relief.is_some(){"轮班协议尚未生效，沿用原排班"}else{"未能预留班款，原工资照旧"}.into();
        }
        Ok(())
    }

    pub fn wage_signatures(&self,id:&OrgId)->Vec<(u64,String)>{
        let mut result:Vec<_>=self.arbitration_inbox(id).into_iter().map(|(_,n,text)|(n,text)).collect();
        let offers=&self.org_registry.councils.offers;
        for (&n,o) in offers{if o.union==*id && o.funded.is_some(){
            if let Some(label)=self.complaint_action(id,n,true){result.push((n,label));}
        }}
        let mut add=|host:&OrgId,m:&Motion,firm:bool|{
            let Measure::Bargain(b)=&m.measure else{return};
            if b.mediation.as_ref().is_some_and(Mediation::pending) || m.stage!=Stage::Executing || self.clock.current_day()>=m.deadline
                || if firm { b.sector.as_ref().is_some_and(Sector::waiting) || b.operator!=id.as_str() || b.officer!=self.player }
                   else {b.agent!=self.player || offers.contains_key(&m.number)} {return;}
            if self.check_wage_offer(host,b).is_ok(){
                if b.relief.is_some(){
                    let action=if firm {"厂方签署换班协议"}else{"工会提交换班协议"};
                    result.push((m.number,format!("{action} #{} · {} · {}",m.number,host.as_str(),b.label())));
                    return;
                }
                let action=if firm {"企业签约并冻结一班总额"}else{"向雇主提交会员条件"};
                result.push((m.number,format!("{action} #{} · {} · {} · 合计上限 {} 分",m.number,host.as_str(),b.label(),b.total().unwrap())));
            }
        };
        for m in self.organization_motions(id){add(id,m,false);}
        for (&n,o) in offers {if o.funded.is_none(){if let Ok(m)=self.motion(&o.union,n){add(&o.union,m,true);}}}
        result
    }

    pub fn sign_wage_terms(&mut self,id:&OrgId,n:u64)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        if !self.wage_signatures(id).iter().any(|q|q.0==n){return Err(invalid("授权或班款已变化"));}
        if self.complaint_action(id,n,true).is_some(){return self.file_complaint(id,n,true);}
        if let Some((union,_,_))=self.arbitration_inbox(id).into_iter().find(|(_,key,_)|*key==n){
            return self.sign_arbitration(&union,n,true);
        }
        if let Some(o)=self.org_registry.councils.offers.get(&n){
            let host=o.union.clone();
            let Measure::Bargain(b)=self.motion(&host,n)?.measure.clone() else{return Err(invalid("缺原授权"));};
            self.fund_wage_offer(&host,n,&b)
        }else{self.make_wage_offer(id,n)}
    }
}

impl InitialWorld {
    pub(super) fn clear_offer(&mut self,id:&OrgId,n:u64)->io::Result<()>{
        if let Some(o)=self.org_registry.councils.offers.get(&n){
            if o.funded.is_some(){
                let Measure::Bargain(b)=&self.motion(id,n)?.measure else{return Err(invalid("缺原授权"));};
                let amount=b.total().ok_or_else(||invalid("无预留额"))?;
                self.ledger.release(&hold(n),amount)?;
            }
            self.org_registry.councils.offers.remove(&n);
        }
        Ok(())
    }

    // At this point the factory attendance and the market's ordinary wages
    // have both closed. Settle before hearing any revocations for the next day.
    pub(super) fn settle_bargains(&mut self)->io::Result<()>{
        let now=self.clock.snapshot().total_minutes;
        let keys:Vec<_>=self.org_registry.councils.offers.keys().copied().collect();
        for n in keys{
            let o=&self.org_registry.councils.offers[&n];
            if o.funded.is_none(){
                let id=o.union.clone();
                if let Measure::Bargain(b)=&self.motion(&id,n)?.measure {
                    if let Some((day,extra))=b.relief.as_ref().and_then(|r|r.served){
                        if day==self.clock.current_day(){
                            self.close_motion(&id,n,Stage::Completed,&format!("矿厂按八小时上限增配普工 {extra} 人，原计件按实耗分摊"))?;
                        }
                    }
                }
                continue;
            }
            let Some((at,account,people))=&o.funded else{continue};
            let id=o.union.clone();
            let Measure::Bargain(b)=&self.motion(&id,n)?.measure else{return Err(invalid("缺原授权"));};
            if self.clock.current_day()>=self.motion(&id,n)?.deadline || now<=*at+MINUTES_PER_DAY || now>*at+4*MINUTES_PER_DAY
                || self.organization(&b.operator).and_then(|r|r.account.as_deref())!=Some(account.as_str()){continue;}
            let batch=payroll(n);
            let mut rows:Vec<_>=self.wage_group(&id,b).into_iter().filter_map(|(who,gap)|{
                let watch=self.work.factory_staff.get(&who)?;
                if !people.contains(&who) || watch.end!=now || watch.start<(*at/MINUTES_PER_DAY+1)*MINUTES_PER_DAY{return None;}
                let wallet=self.ledger.default_account(&who)?;
                let amount=gap.min(b.payable());
                if wallet.cash>crate::formal_ledger::MAX_AMOUNT-amount{return None;}
                Some((format!("{batch}:{who}"),wallet.account_id.to_owned(),amount))
            }).collect();
            let recovery=rows.is_empty();
            if recovery{
                if let Some(claim)=&o.complaint{
                    rows=claim.recovered(self,o,b,&batch);
                }
                if rows.is_empty(){
                    if self.complaint_action(&id,n,false).is_some(){self.file_complaint(&id,n,false)?;}
                    continue;
                }
                // A distinct first leg is kept with the original payment batch.
                rows[0].0=format!("{batch}:recovery");
            }
            let site=b.site.clone();
            let legs:Vec<_>=rows.iter().map(|(key,to,amount)|PaymentLeg{id:key,from:account,to,amount:*amount,
                kind:"wage",reference:&site}).collect();
            let key=hold(n);
            let released=BTreeMap::from([(key.as_str(),b.total().unwrap())]);
            self.ledger.batch_payment(&batch,&legs,now,&released)?;
            self.org_registry.councils.offers.remove(&n);
            let source=if recovery{"原班申诉追补"}else{"新班实领补差"};
            self.close_motion(&id,n,Stage::Completed,&format!("{source} {} 人，共 {} 分，余款已解冻",
                rows.len(),rows.iter().map(|r|r.2).sum::<i64>()))?;
        }
        Ok(())
    }

    pub(super) fn valid_bargains(&self)->bool{
        let mut taken=BTreeSet::new();
        let now=self.clock.snapshot().total_minutes;
        self.org_registry.councils.offers.iter().all(|(&n,o)|{
            let Ok(m)=self.motion(&o.union,n) else{return false};
            let Measure::Bargain(b)=&m.measure else{return false};
            if m.stage!=Stage::Executing || o.proposed/MINUTES_PER_DAY<m.implementation_day()
                || o.proposed>now || o.proposed/MINUTES_PER_DAY>=m.deadline{return false;}
            o.complaint.as_ref().is_none_or(|c|c.valid(self,o,b,m)) && o.funded.as_ref().is_none_or(|(at,account,people)|{
                *at>=o.proposed && *at<=now && *at/MINUTES_PER_DAY<m.deadline && people.len()==b.seats
                    && people.iter().all(|p|p.starts_with("person:") && p!=&b.agent && p!=&b.officer && taken.insert(p.clone()))
                    && self.organization(&b.operator).and_then(|r|r.account.as_ref())==Some(account)
                    && b.total().is_some_and(|sum|self.ledger.corridor_payroll_reserved(&hold(n),account,sum))
            })
        })
    }

    pub(super) fn valid_wage_terms(&self,id:&OrgId,m:&Motion)->bool{
        let Measure::Bargain(b)=&m.measure else{return true};
        b.sector.as_ref().is_none_or(|s|s.valid(self,id,m,b))
            && b.mediation.as_ref().is_none_or(|a|a.valid(self,id,b,m))
            && b.shop.as_ref().is_none_or(|s|s.valid(b,m) && self.held_before_retirement(id.as_str(),WORKS,m.opened))
            && m.basis==Power::Members && b.agent.starts_with("person:") && b.agent!=b.officer
            && b.scope.as_ref().is_none_or(|s|matches!(s.occupation.as_str(),"farmer"|"laborer")) && !b.site.is_empty() && OrgId::new(&b.operator).is_ok() && id.as_str()!=b.operator
            && (1..=24).contains(&b.hours) && (1..=512).contains(&b.seats) && b.total().is_some()
            && self.held_before_retirement(id.as_str(),TOPIC,m.opened)
            && (!(m.stage.binding() || m.stage==Stage::Completed) || m.tally.carried(false))
            && b.relief.as_ref().map_or_else(||b.limit>0 && (m.stage==Stage::Completed)==self.ledger.has_payment_batch(&payroll(m.number)),|r|self.valid_mine_hours(id,m,b,r))
    }

    pub(super) fn wage_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(HOURS) && !out.has(SECTOR) && !out.has(TOPIC) && !out.has(WORKS) && !out.has(ARBITRATION) && !out.has(ENFORCEMENT){return;}
        for m in self.organization_motions(id){
            let Measure::Bargain(b)=&m.measure else{continue};
            if let Some(r)=&b.relief {
                if let Some((day,extra))=r.served{out.used(HOURS,day,b.site.clone(),extra,"名普工换班");}
                else if let Some(at)=r.signed{out.signed(HOURS,at/MINUTES_PER_DAY,b.site.clone(),"双方已签八小时轮休");}
                continue;
            }
            if out.has(ENFORCEMENT){
                if let Some(c)=self.org_registry.councils.offers.get(&m.number).and_then(|o|o.complaint.as_ref()){
                    out.signed(ENFORCEMENT,c.filed/MINUTES_PER_DAY,b.site.clone(),"已申诉，等普通工资结清");
                }else if m.stage==Stage::Completed && self.ledger.payment(&format!("{}:recovery",payroll(m.number))).is_some(){
                    out.used(ENFORCEMENT,m.closed.unwrap_or(m.decide),b.site.clone(),1,"班原款追补");
                }
            }
            let topic=if b.sector.is_some() && out.has(SECTOR){SECTOR}else if b.shop.is_some(){WORKS}else if b.mediation.is_some(){ARBITRATION}else{TOPIC};
            if !out.has(topic){continue;}
            if m.stage==Stage::Completed && self.ledger.has_payment_batch(&payroll(m.number)){
                out.used(topic,m.closed.unwrap_or(m.decide),b.site.clone(),1,"次新班实付");
            }else if let Some(o)=self.org_registry.councils.offers.get(&m.number){
                out.signed(topic,o.proposed/MINUTES_PER_DAY,b.site.clone(),if o.funded.is_some(){"双方已签，预留班款"}else{"工会已提交"});
            }
        }
    }
}


// Short-lived opportunities use the ordinary research desk. They never
// reopen the general agenda outside its scheduled four-week review.
impl InitialWorld {
    fn live_labor_topic(&self,id:&OrgId,key:&str,day:i64)->bool{
        let Some(t)=self.technologies().get(key) else{return false};
        i64::from(t.available_from)<=self.clock.current_date().year
            && !self.technology_known_by(id.as_str(),key,day)
            && self.retained_prerequisites(id.as_str(),t,day)
    }

    pub(in crate::formal_bootstrap) fn labor_study_windows(&self,day:i64)->BTreeMap<String,BTreeSet<&'static str>>{
        let mut windows=BTreeMap::<String,BTreeSet<&'static str>>::new();
        let book=&self.org_registry.councils;
        for (&n,o) in &book.offers{
            if o.funded.is_some() && self.live_labor_topic(&o.union,ENFORCEMENT,day)
                && self.missed_payroll(&o.union,n).is_some(){
                windows.entry(o.union.as_str().into()).or_default().insert(ENFORCEMENT);
            }
        }
        // Filter the small active attendance index before touching chambers.
        if self.work.factory_staff.values().any(|b|b.end/MINUTES_PER_DAY==day) {
            for (id,c) in &book.sessions {
                if c.participation.keys().any(|p|self.work.factory_staff.contains_key(p)) && self.live_labor_topic(id,HOURS,day) && self.mine_hours_site(id.as_str()) {
                    windows.entry(id.as_str().into()).or_default().insert(HOURS);
                }
            }
        }
        if self.work.factory_staff.iter().any(|(p,b)|b.end/MINUTES_PER_DAY==day
            && self.work.factory_history.get(p).is_some_and(|v|v.len()>=2)){
            for (id,c) in &book.sessions{
                if c.participation.is_empty() || !self.live_labor_topic(id,WORKS,day){continue;}
                if c.participation.keys().any(|p|self.work.factory_staff.get(p)
                    .is_some_and(|b|b.end/MINUTES_PER_DAY==day) && self.shop_case(id,p).is_some()){
                    windows.entry(id.as_str().into()).or_default().insert(WORKS);
                }
            }
        }
        windows
    }

    pub(in crate::formal_bootstrap) fn labor_study_evidence(&self,owner:&str)
        ->Vec<(&'static str,usize,u32,(&'static str,&'static str))>{
        let Ok(id)=OrgId::new(owner) else{return Vec::new()};
        let day=self.clock.current_day();
        let mut result=Vec::new();
        if self.live_labor_topic(&id,ENFORCEMENT,day) && self.unpaid_union_watch(owner){
            result.push((ENFORCEMENT,1,day as u32,("双签合同欠薪","班")));
        }
        if self.live_labor_topic(&id,HOURS,day) && self.mine_hours_site(owner){
            result.push((HOURS,1,day as u32,("本矿已付末班及超额普工人时","班")));
        }
        if self.live_labor_topic(&id,WORKS,day){
            if let Some(b)=self.org_registry.councils.sessions.get(&id)
                .and_then(|c|c.participation.keys().find_map(|p|self.shop_case(&id,p))){
                if let Some(s)=b.shop{result.push((WORKS,1,s.observed_day(),("同岗时薪下降","次")));}
            }
        }
        result
    }
}
