//! A mandate covers one actual stoppage. No assessment is made here.
//! Only unrestricted, identifiable subscriptions are available for relief.
use super::*;
use crate::formal_bootstrap::{organization_registration::OrganizationKind,regime::{ChallengeKind,ChallengeOutcome,PoliticalChallenge}};
use crate::formal_clock::MINUTES_PER_DAY;
use crate::formal_ledger::{PaymentLeg,WINDOW,MAX_AMOUNT};

const STUDY:&str="strike_funds";
pub(super) fn receipt(n:u64)->String{format!("strike-assistance:{n}")}

impl InitialWorld {
    // A local organizer can invite colleagues, never cast their votes. Use
    // the same arrears refusal as ordinary automatic employment.
    pub(in crate::formal_bootstrap) fn labor_supporters(&self,order:&PoliticalChallenge)->BTreeSet<String>{
        let mut volunteers=BTreeSet::new();
        if order.kind!=ChallengeKind::Strike{return volunteers;}
        let Some(job)=self.work.contract(&self.work_opening,&order.leader) else{return volunteers};
        let day=self.clock.current_day();
        for union in self.organizations().filter(|r|r.kind==OrganizationKind::LaborUnion && r.place==job.place
            && self.organization_has_member(&r.id,&order.leader) && self.organization_operating(&r.id)){
            for member in self.organization_members(&union.id){
                let who=member.person;
                if who==self.player || who==order.leader || !self.personal_signature_available(who)
                    || self.character_action_busy(who) || !self.eligible_for_civil_work(who)
                    || self.on_regime_strike(who) || !self.work.can_book(&self.work_opening,who,self.current_place(who),self.clock){continue;}
                let Some(own)=self.work.contract(&self.work_opening,who) else{continue};
                if own.employer!=job.employer || own.place!=job.place || self.work_opening.manager_job(&own.id).is_some(){continue;}
                let Some(due)=self.wages.oldest_unpaid_day(who,&own.employer) else{continue};
                if self.work_opening.refuses_arrears(who,||Some(due),day)
                    || self.work_opening.regional_employer(&own.employer) && due<=day{
                    volunteers.insert(who.to_owned());
                }
            }
        }
        volunteers
    }

    pub(super) fn free_subscriptions(&self,id:&OrgId)->Option<(String,i64)>{
        let raw=id.as_str();
        let (account,_,net)=self.civic_research_surplus(raw)?;
        let fund=self.organization_fund(raw)?;
        if net<=0 || self.wages.unpaid_for(&account)>0{return None;}
        let from=self.clock.snapshot().total_minutes-WINDOW;
        let mut room=0i128;
        let purpose=format!("organization_dues:{raw}");
        // Earlier receipts can be pinned while the debits have expired.
        // Exclude them. Deduct every intervening debit and current holds.
        for r in self.ledger.org_fund_receipts(id).filter(|r|r.minute>=from){
            if self.ledger.disputed(r.id){return None;}
            if !r.incoming {room-=i128::from(r.amount);}
            else if r.kind=="service_fee" && (r.reference=="civic_entry" || r.reference==purpose){
                room+=i128::from(r.amount);
            }
        }
        let amount=(room-i128::from(fund.reserved)).min(i128::from(net));
        (amount>0).then_some((account,amount as i64))
    }

    fn employee_loss(&self,person:&str,place:&str,day:i64)->Option<i64>{
        let job=self.work.contract(&self.work_opening,person)?;
        if job.place!=place || self.current_place(person)!=Some(place)
            || self.work_opening.manager_job(&job.id).is_some() || self.enterprises.stopped.contains(&job.employer)
            || !(0..7).any(|i|day>=i && self.wages.dock_pay(person,&job.id,day-i)
                .is_some_and(|(_,paid,owed)|paid>0 || owed>0)){return None;}
        job.hours.checked_mul(job.wage_per_hour).filter(|&n|n>0)
    }

    fn aid_authority(&self,id:&OrgId,study:bool)->Option<Measure>{
        let raw=id.as_str();
        let agent=self.bargaining_agent(id)?;
        let place=&self.organization(raw)?.place;
        let day=self.clock.current_day();
        let mut jobs=BTreeMap::new();
        let mut exposure=0i64;
        for m in self.organization_members(raw){
            let Some(loss)=self.employee_loss(m.person,place,day) else{continue};
            let job=self.work.contract(&self.work_opening,m.person)?;
            let group=jobs.entry(&job.employer).or_insert((0usize,false));
            if !study || (0..7).any(|i|day>=i && self.wages.dock_pay(m.person,&job.id,day-i)
                .is_some_and(|(_,paid,owed)|paid>0 && owed==0)){group.0+=1;}
            group.1|=self.wages.oldest_unpaid_day(m.person,&job.employer).is_some_and(|d|d<=day);
            if m.person!=agent{exposure=exposure.saturating_add(loss);}
        }
        if exposure==0 || !jobs.values().any(|&(n,late)|n>=2 && (late || study && self.audit_research_site(raw))){return None;}
        let (_,_,room)=self.civic_research_surplus(raw)?;
        // A past receipt can establish the union's ability to collect dues,
        // but may never by itself make cash available.
        let dues=format!("organization_dues:{raw}");
        if room<=0 || !self.ledger.org_fund_receipts(id).any(|r|r.incoming && r.kind=="service_fee"
            && (r.reference=="civic_entry" || r.reference==dues) && !self.ledger.disputed(r.id)){return None;}
        Some(Measure::StrikeAid{agent:agent.into(),limit:room.min(exposure)})
    }

    pub(in crate::formal_bootstrap) fn strike_fund_site(&self,owner:&str)->bool{
        OrgId::new(owner).ok().and_then(|id|self.aid_authority(&id,false).or_else(||self.aid_authority(&id,true))).is_some()
    }

    pub(super) fn relief_agenda(&self,id:&OrgId)->Option<Measure>{
        self.technology_known_by(id.as_str(),STUDY,self.clock.current_day())
            .then(||self.aid_authority(id,false)).flatten()
    }

    pub(super) fn check_aid(&self,id:&OrgId,agent:&str,limit:i64)->io::Result<()>{
        if !matches!(self.relief_agenda(id),Some(Measure::StrikeAid{agent:a,limit:n}) if a==agent && limit>0 && limit<=n){
            return Err(invalid("雇员、欠薪争议、代表或会费余量发生变化"));
        }
        Ok(())
    }

    pub(super) fn follow_aid(&mut self,id:&OrgId,n:u64,day:i64)->io::Result<()>{
        let m=self.motion(id,n)?;
        let Measure::StrikeAid{agent,limit}=&m.measure else{return Err(invalid("缺救济议案"))};
        if day>=m.deadline || self.bargaining_agent(id)!=Some(agent.as_str()){
            return self.close_motion(id,n,Stage::Revoked,"原代表离任或救济授权到期");
        }
        if day<m.implementation_day(){return Ok(());}
        let raw=id.as_str();
        let site=&self.organization(raw).ok_or_else(||invalid("工会不存在"))?.place;
        let mut claims=BTreeMap::new();
        for event in self.regime_challenges(){
            let Some(r)=event.settlement.as_ref().filter(|r|r.outcome==ChallengeOutcome::Strike
                && r.minute/MINUTES_PER_DAY==day-1 && day-1>=m.implementation_day()) else{continue};
            if !self.organization_has_member(raw,&event.order.leader){continue;}
            for person in &r.participants{
                if person==agent || !self.organization_has_member(raw,person)
                    || self.ledger.payment(&format!("strike-worker:{day}:{person}")).is_some()
                    || self.work.factory_staff.get(person).is_some_and(|b|b.end==day*MINUTES_PER_DAY){continue;}
                let Some(job)=self.work.contract(&self.work_opening,person) else{continue};
                if !crate::formal_work::shift_fits(job,r.minute) || self.wages.worked_at_close(person,day){continue;}
                let Some(loss)=self.employee_loss(person,site,day-1) else{continue};
                let Some(food)=self.official_food_allowance(person) else{continue};
                let Some(wallet)=self.ledger.default_account(person) else{continue};
                let gap=food.saturating_sub(wallet.cash).min(loss).min(MAX_AMOUNT-wallet.cash);
                if gap>0{claims.insert(person.clone(),(wallet.account_id.to_owned(),gap));}
            }
        }
        if !claims.is_empty() && claims.len()<=512{
            if let Some((account,free))=self.free_subscriptions(id){
                let share=free.min(*limit)/claims.len() as i64;
                if share>0 {
                    let rows:Vec<_>=claims.into_iter().map(|(p,(to,amount))|
                        (format!("strike-worker:{day}:{p}"),to,amount.min(share))).collect();
                    let purpose=format!("organization_relief:{raw}");
                    let legs:Vec<_>=rows.iter().map(|(key,to,amount)|PaymentLeg{id:key,from:&account,to,
                        amount:*amount,kind:"crisis_relief",reference:&purpose}).collect();
                    self.ledger.batch_payment(&receipt(n),&legs,self.clock.snapshot().total_minutes,&BTreeMap::new())?;
                    return self.close_motion(id,n,Stage::Completed,&format!("停工实付 {} 人，计 {} 分",rows.len(),rows.iter().map(|r|r.2).sum::<i64>()));
                }
            }
        }
        let m=self.chamber_mut(id).motions.iter_mut().find(|m|m.number==n).unwrap();
        m.stage=Stage::Executing;
        m.note="限授权期内一次实停。只用近七日可核实的未用入会费和个人会费，不动专项款。".into();
        Ok(())
    }

    pub(super) fn valid_aid(&self,id:&OrgId,m:&Motion)->bool{
        let Measure::StrikeAid{agent,limit}=&m.measure else{return true};
        m.basis==Power::Members && agent.starts_with("person:") && (1..=MAX_AMOUNT).contains(limit)
            && self.held_before_retirement(id.as_str(),STUDY,m.opened)
            && (!(m.stage.binding() || m.stage==Stage::Completed) || m.tally.carried(false))
            && (m.stage==Stage::Completed)==self.ledger.has_payment_batch(&receipt(m.number))
    }

    pub(super) fn relief_adoption(&self,id:&OrgId,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(STUDY){return;}
        for m in self.organization_motions(id){
            if !matches!(m.measure,Measure::StrikeAid{..}){continue;}
            let site=format!("会员救济决议 #{}",m.number);
            if m.stage==Stage::Completed && self.ledger.has_payment_batch(&receipt(m.number)){
                out.used(STUDY,m.closed.unwrap_or(m.decide),site,1,"次停工救济");
            }else if m.stage.binding(){out.signed(STUDY,m.decide,site,"限一次，须有实收会费");}
        }
    }
}
