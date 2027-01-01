// Voluntary cover under one members' resolution. Keep the insured identity
// off the public ballot. Only a recorded contract shift can trigger a claim.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY;
use crate::formal_ledger::{PaymentLeg,MAX_AMOUNT};

const TOPIC:&str="industrial_injury_aid";
fn hold(n:u64)->String{format!("injury-reserve:{n}")}
pub(super) fn receipt(n:u64)->String{format!("injury-aid:{n}")}
fn reference(job:&str,day:i64)->String{format!("work-injury:{day}:{job}")}

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cover {
    pub(super) person:String, job:String, employer:String, signed:i64, amount:i64,
}

impl Cover {
    pub(super) fn work_claim(&self,day:i64)->String{format!("work:{day}:{}:{}",self.person,self.job)}
}

impl InitialWorld {
    fn covered_job(&self,id:&OrgId,person:&str)->Option<&crate::formal_work::Job>{
        let job=self.work.contract(&self.work_opening,person)?;
        (self.work_opening.manager_job(&job.id).is_none()
            && self.organization(id.as_str())?.place==job.place
            && self.organization_has_member(id.as_str(),person)
            && self.current_place(person)==Some(job.place.as_str())
            && !self.enterprises.stopped.contains(&job.employer)
            && self.character.system.death(person).is_none()
            && job.hours.checked_mul(job.wage_per_hour)? > 0).then_some(job)
    }

    fn injury_ceiling(&self,id:&OrgId)->Option<i64>{
        self.bargaining_agent(id)?;
        // Injury is currently applied only to the active protagonist's Job.
        // A factory roster or an aggregate insurance assessment is not evidence.
        let job=self.covered_job(id,&self.player)?;
        let today=self.clock.current_day();
        if self.opening_language().is_none() || !self.player_alive()
            || !(0..7).any(|n|today>=n && self.wages.dock_pay(&self.player,&job.id,today-n)
                .is_some_and(|(_,paid,_)|paid>0)){return None;}
        let (_,_,free)=self.civic_research_surplus(id.as_str())?;
        let purpose=format!("organization_dues:{}",id.as_str());
        if free<=0 || !self.ledger.org_fund_receipts(id).any(|r|r.incoming && r.kind=="service_fee"
            && (r.reference=="civic_entry" || r.reference==purpose) && !self.ledger.disputed(r.id)){return None;}
        Some(free.min(job.hours*job.wage_per_hour))
    }

    pub(in crate::formal_bootstrap) fn injury_study_site(&self,owner:&str)->bool{
        OrgId::new(owner).ok().and_then(|id|self.injury_ceiling(&id)).is_some()
    }

    pub(super) fn injury_agenda(&self,id:&OrgId)->Option<Measure>{
        if !self.technology_known_by(id.as_str(),TOPIC,self.clock.current_day()){return None;}
        Some(Measure::InjuryAid{limit:self.injury_ceiling(id)?})
    }

    pub(super) fn check_injury_aid(&self,id:&OrgId,limit:i64)->io::Result<()>{
        if !matches!(self.injury_agenda(id),Some(Measure::InjuryAid{limit:max}) if limit>0 && limit<=max){
            return Err(invalid("在册合同班、工资或会费余额不符"));
        }
        Ok(())
    }

    pub fn injury_application(&self,id:&OrgId)->Option<(u64,String,String,i64,i64)>{
        let m=self.organization_motions(id).iter().find(|m|m.stage==Stage::Executing && m.cover.is_none()
            && matches!(m.measure,Measure::InjuryAid{..}))?;
        let Measure::InjuryAid{limit}=m.measure else{return None};
        let job=self.covered_job(id,&self.player)?;
        if self.clock.current_day()+1>=m.deadline || !self.personal_signature_available(&self.player)
            || self.work.contract_booking(&self.player).is_some() || !self.same_mandate(id,m)
            || self.org_registry.councils.sessions.values().any(|s|s.motions.iter().any(|v|v.stage.binding()
                && v.cover.as_ref().is_some_and(|c|c.person==self.player))){return None;}
        let (_,free)=self.free_subscriptions(id)?;
        let amount=limit.min(free).min(self.injury_ceiling(id)?);
        Some((m.number,job.id.clone(),job.employer.clone(),amount,m.deadline))
    }

    pub fn take_injury_cover(&mut self,id:&OrgId,q:&(u64,String,String,i64,i64))->io::Result<()>{
        if self.injury_application(id).as_ref()!=Some(q){return Err(invalid("参保授权、工作或可冻结金额已变更"));}
        let from=self.organization_fund(id.as_str()).ok_or_else(||invalid("缺工会账户"))?.account_id.to_owned();
        let cover=Cover{person:self.player.clone(),job:q.1.clone(),employer:q.2.clone(),signed:self.clock.snapshot().total_minutes,amount:q.3};
        self.ledger.reserve(&hold(q.0),&from,q.3)?;
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==q.0).unwrap();
        m.cover=Some(cover);
        m.note=format!("一名会员已投保，预留 {} 分，限原岗一次实际工伤",q.3);
        Ok(())
    }

    pub(super) fn release_injury(&mut self,id:&OrgId,n:u64,stage:Stage)->io::Result<()>{
        if stage!=Stage::Completed{
            if let Some(amount)=self.motion(id,n)?.cover.as_ref().map(|c|c.amount){
                self.ledger.release(&hold(n),amount)?;
            }
        }
        Ok(())
    }

    pub(super) fn follow_injury(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()>{
        let m=self.motion(id,n)?;
        if day>=m.deadline || m.cover.as_ref().is_some_and(|c|
            self.covered_job(id,&c.person).is_none_or(|j|j.id!=c.job || j.employer!=c.employer)){
            return self.close_motion(id,n,Stage::Revoked,"授权到期或原合同与在册资格失效，释放未用准备金");
        }
        if day>=m.implementation_day() && m.cover.is_none(){
            let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
            m.stage=Stage::Executing;
            m.note="限一席，会员须在报班前亲签，仅动用未支出会费。".into();
        }
        Ok(())
    }

    // Called after the event has actually been applied, before any new
    // resolutions for the next day. The wage claim dates the closing midnight.
    pub(in crate::formal_bootstrap) fn settle_injury_cover(&mut self,start:i64)->io::Result<()>{
        if !self.player_alive() || self.character.system.death(&self.player).is_some(){return Ok(());}
        let day=self.clock.current_day();
        let Some((id,n,c))=self.org_registry.councils.sessions.iter().find_map(|(id,s)|s.motions.iter().find_map(|m|{
            let c=m.cover.as_ref()?;
            (m.stage==Stage::Executing && c.person==self.player && c.signed<=start && day<m.deadline
                && self.same_mandate(id,m)).then(||(id.clone(),m.number,c.clone()))
        })) else{return Ok(())};
        let Some(job)=self.covered_job(&id,&c.person) else{return Ok(())};
        if job.id!=c.job || job.employer!=c.employer || self.civic_retired(id.as_str())
            || !self.organization_operating(id.as_str()) || self.wages.dock_pay(&c.person,&c.job,day)
                .is_none_or(|(_,paid,due)|paid.checked_add(due)!=Some(job.hours*job.wage_per_hour)){return Ok(());}
        let Some(wallet)=self.ledger.default_account(&c.person) else{return Ok(())};
        let Some(fund)=self.organization_fund(id.as_str()) else{return Ok(())};
        let to=wallet.account_id.to_owned();
        let from=fund.account_id.to_owned();
        if self.ledger.room_for_receipt(&to).is_none_or(|room|room<c.amount){return Ok(());}
        let key=hold(n);
        let claim=format!("work-accident:{day}:{}",c.person);
        let purpose=reference(&c.job,day);
        let leg=PaymentLeg{id:&claim,from:&from,to:&to,amount:c.amount,kind:"crisis_relief",reference:&purpose};
        self.ledger.batch_payment(&receipt(n),&[leg],self.clock.snapshot().total_minutes,&BTreeMap::from([(key.as_str(),c.amount)]))?;
        self.close_motion(&id,n,Stage::Completed,&format!("实班工伤互助一次，已付 {} 分",c.amount))
    }
}

impl InitialWorld {
    pub(super) fn valid_injury(&self,id:&OrgId,m:&Motion)->bool{
        let Measure::InjuryAid{limit}=m.measure else{return m.cover.is_none()};
        if m.basis!=Power::Members || !(1..=MAX_AMOUNT).contains(&limit)
            || !self.held_before_retirement(id.as_str(),TOPIC,m.opened)
            || (m.stage.binding() || m.stage==Stage::Completed) && !m.tally.carried(false)
            || (m.stage==Stage::Completed)!=self.ledger.has_payment_batch(&receipt(m.number)){return false;}
        let Some(c)=&m.cover else{return m.stage!=Stage::Completed};
        let Some(job)=self.work_opening.job(&c.job) else{return false};
        let Some(fund)=self.organization_fund(id.as_str()) else{return false};
        let signed=c.signed/MINUTES_PER_DAY;
        if !c.person.starts_with("person:") || c.employer!=job.employer || !m.tally.carried(false)
            || signed<m.implementation_day() || signed+1>=m.deadline || c.signed>self.clock.snapshot().total_minutes
            || m.closed.is_some_and(|d|d<signed) || !(1..=limit).contains(&c.amount)
            || job.hours.checked_mul(job.wage_per_hour).is_none_or(|w|w<c.amount){return false;}
        if m.stage==Stage::Executing{
            return self.clock.current_day()<m.deadline && self.ledger.corridor_payroll_reserved(&hold(m.number),fund.account_id,c.amount);
        }
        if !self.ledger.corridor_payroll_reserved(&hold(m.number),fund.account_id,0){return false;}
        if m.stage!=Stage::Completed{return matches!(m.stage,Stage::Revoked|Stage::Failed);}
        let Some(day)=m.closed.filter(|&d|d>signed && d<m.deadline) else{return false};
        let Some(wallet)=self.ledger.default_account(&c.person) else{return false};
        let claim=format!("work-accident:{day}:{}",c.person);
        (day as u32).wrapping_mul(17).wrapping_add(9)%self.activities.work_injury_interval==0
            && self.wages.dock_pay(&c.person,&c.job,day).is_some()
            && self.ledger.payment_minute(&claim)==day.checked_mul(MINUTES_PER_DAY)
            && self.ledger.has_payment(&claim,fund.account_id,wallet.account_id,c.amount,"crisis_relief",&reference(&c.job,day))
    }

    pub(super) fn injury_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        for m in self.organization_motions(id){
            let Some(c)=&m.cover else{continue};
            let site=format!("工伤互助决议 #{}",m.number);
            if m.stage==Stage::Completed && self.ledger.has_payment_batch(&receipt(m.number)){
                out.used(TOPIC,m.closed.unwrap_or(m.decide),site,c.amount,"分工伤互助");
            }else if m.stage==Stage::Executing{
                out.signed(TOPIC,c.signed/MINUTES_PER_DAY,site,format!("在保一席，已冻结 {} 分",c.amount));
            }
        }
    }
}
