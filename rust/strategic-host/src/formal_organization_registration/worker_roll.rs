//! A signed application uses the same local roll, subscription and receipt
//! retention as a close. A pending network close always has priority.
use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn paid_factory_terms(&self, who:&str)
        -> Option<(String,String,i64,i64,i64,i64)> {
        let b=self.work.factory_staff.get(who)?;
        let center=b.center.as_ref()?;
        let market=self.macro_economy.local.get(center)?;
        let pay=market.factory_worker_pay(who,&b.site,b.end)?;
        let hours=i64::from(pay.hours);
        let wage=pay.private_paid.checked_add(pay.ordinary_paid)?;
        if !self.factory_employee(&b.operator,who) || b.end>self.clock.snapshot().total_minutes
            || market.factory_operator(&b.site,b.end)!=Some(b.operator.as_str())
            || hours==0 || hours*60!=b.end-b.start || wage<=0
            || pay.ordinary_paid!=pay.ordinary_due {return None;}
        let basket=self.worker_daily_basket(center)?;
        Some((b.site.clone(),b.operator.clone(),b.end,hours,wage,basket))
    }

    pub(in crate::formal_bootstrap) fn worker_daily_basket(&self,center:&str)->Option<i64>{
        let market=self.macro_economy.local.get(center)?;
        let node=self.administrative_market_book()?.nodes.get(center)?;
        if node.unit!=market.unit {return None;}
        // Resident-weighted cost of one day's basic basket at this checkout.
        let mut total=0u128;
        let mut residents=0u128;
        for (a,&n) in market.class_accounts?.iter().zip(&node.population.classes) {
            if let Some(cost)=a.basic_cost_centimes.filter(|&c| c>0 && n>0) {
                total+=u128::from(cost);
                residents+=u128::from(n);
            }
        }
        if residents==0 {return None;}
        let basket=i64::try_from(total.div_ceil(residents)).ok()?;
        Some(basket)
    }

    pub fn labor_entry(&self,id:&str)->Option<(String,i64,i64,i64)> {
        let net=self.civic_network(network_key(id)?).ok()?;
        let r=&net.registration;
        let c=net.live.get(id)?;
        let day=self.clock.current_day();
        let who=self.player.as_str();
        if r.kind!=OrganizationKind::LaborUnion || r.legality==CivicLegality::Underground
            || c.state!=CivicState::Active || net.pending.is_some() || net.live.len()!=1
            || net.last_day>=day || net.dissent_days!=0 || net.size()>=MAX_ROLL
            || r.charter.daily_capacity==0 || c.members.contains(who)
            || self.current_place(who)!=Some(r.place.as_str()) || !self.civic_signer(who,r)
            || !self.personal_signature_available(who) || self.organization_fund(id)?.reserved!=0 {return None;}
        if let Some(job)=self.work.contract(&self.work_opening,who){
            let officer=self.active_coordinator(id)?;
            let language=self.character.system.language(officer)?;
            let reader=self.character.system.literacy(who).ok()?;
            if job.place!=r.place || self.work_opening.manager_job(&job.id).is_some()
                || self.current_place(officer)!=Some(job.place.as_str())
                || !reader.can_speak(language) || !reader.can_listen(language)
                || !self.eligible_for_civil_work(who) || self.work.booking(who).is_some()
                || self.enterprises.stopped.contains(&job.employer){return None;}
            let close=(0..7).map(|i|day-i).find(|&d|d>0 &&
                self.wages.dock_pay(who,&job.id,d).is_some_and(|(_,paid,_)|paid>0))?;
            return Some((job.employer.clone(),close*crate::formal_clock::MINUTES_PER_DAY,r.charter.entry_fee,day));
        }
        let (_,employer,end,_,wage,basket)=self.paid_factory_terms(who)?;
        (basket>wage).then_some((employer,end,r.charter.entry_fee,day))
    }

    pub fn sign_labor_entry(&mut self,id:&str,quote:&(String,i64,i64,i64))->io::Result<()> {
        if self.labor_entry(id).as_ref()!=Some(quote) {return Err(invalid("劳工身份、入会窗口或会费已变更"));}
        let key=network_key(id).ok_or_else(||invalid("unknown chapter"))?;
        let mut net=self.civic_network(key)?.clone();
        let day=quote.3;
        let mut plan=Settlement{batch:format!("civic_day:{key}:{day}"),..Default::default()};
        plan.pay(&self.player,self.personal_fund(&self.player)?,fund_account(id),quote.2,"civic_entry");
        net.live.get_mut(id).unwrap().members.insert(self.player.clone());
        net.last_day=day;
        plan.commit(self,key,net)
    }
}

impl InitialWorld {
    fn worker_application_value(&self,person:&str,fee:i64)->Option<i64>{
        let day=self.clock.current_day();
        if person==self.player || !self.personal_signature_available(person)
            || !self.eligible_for_civil_work(person) || self.character_action_busy(person)
            || self.work.booking(person).is_some() || self.on_regime_strike(person)
            || self.regime_office_for(person).is_some() {return None;}
        let food=self.official_food_allowance(person)?.max(1);
        let cash=self.ledger.default_account(person)?.available;
        // Preserve the existing four-week food reserve and one-percent
        // discretionary limit used for voluntary mutual contributions.
        if (cash-food.saturating_mul(28)).max(0)/100<fee{return None;}
        if let Some((site,op,end,_,pay,cost))=self.paid_factory_terms(person){
            if pay<cost && self.work.factory_history.get(person)?.iter().any(|b|{
                b.site==site && b.operator==op && b.end<end
                    && end-b.end<=3*crate::formal_clock::MINUTES_PER_DAY
                    && b.center.as_ref().and_then(|c|self.macro_economy.local.get(c))
                        .and_then(|m|m.factory_worker_pay(person,&b.site,b.end))
                        .is_some_and(|p|p.hours>0 && p.ordinary_due==p.ordinary_paid
                            && (1..cost).contains(&(p.private_paid+p.ordinary_paid)))
            }){
                return (cost-pay>fee).then_some(cost-pay-fee);
            }
        }
        let job=self.work.contract(&self.work_opening,person)?;
        if self.current_place(person)!=Some(job.place.as_str()) || self.work_opening.manager_job(&job.id).is_some(){return None;}
        let due=self.wages.oldest_unpaid_day(person,&job.employer)?;
        if !self.work_opening.refuses_arrears(person,||Some(due),day)
            && !(self.work_opening.regional_employer(&job.employer) && due<=day){return None;}
        let unpaid=job.hours.checked_mul(job.wage_per_hour)?;
        (unpaid>fee).then_some(unpaid-fee)
    }

    pub(super) fn review_local_workers(&mut self)->io::Result<()>{
        let day=self.clock.current_day();
        let mut nearby=BTreeMap::<String,Vec<(i64,String,String)>>::new();
        let mut joined=BTreeSet::new();
        for (key,net) in &self.organization_members.civic_registry.networks{
            let r=&net.registration;
            if r.kind!=OrganizationKind::LaborUnion{continue;}
            joined.extend(net.live.values().flat_map(|c|c.members.iter().cloned()));
            if net.live.len()!=1 || net.pending.is_some() || net.last_day>=day || net.dissent_days!=0
                || net.size()>=MAX_ROLL || r.legality==CivicLegality::Underground {continue;}
            let (id,c)=net.live.first_key_value().unwrap();
            if c.state!=CivicState::Active || self.active_coordinator(id).is_none()
                || self.organization_fund(id).is_none_or(|a|a.reserved!=0){continue;}
            nearby.entry(r.place.clone()).or_default().push((r.charter.entry_fee,key.clone(),id.clone()));
        }
        if nearby.is_empty(){return Ok(());}
        for choices in nearby.values_mut(){choices.sort();}
        let candidates=self.work.factory_staff.keys().map(String::as_str)
            .chain(self.work_opening.automatic()).chain(self.work.dispatched_employees(&self.work_opening))
            .chain(self.referral_members()).collect::<BTreeSet<_>>();
        let mut applications=BTreeMap::<(String,String),Vec<(std::cmp::Reverse<i64>,String)>>::new();
        for who in candidates{
            if joined.contains(who) || who==self.player {continue;}
            let Some((fee,key,id))=self.current_place(who).and_then(|p|nearby.get(p)) .and_then(|v|v.first()) else{continue};
            let net=self.civic_network(key)?;
            if !self.civic_signer(who,&net.registration){continue;}
            if let Some(gain)=self.worker_application_value(who,*fee){
                applications.entry((key.clone(),id.clone())).or_default().push((std::cmp::Reverse(gain),who.into()));
            }
        }
        for ((key,id),mut volunteers) in applications{
            let mut net=self.civic_network(&key)?.clone();
            let rules=net.registration.charter;
            let mut plan=Settlement{batch:format!("civic_day:{key}:{day}"),..Default::default()};
            volunteers.sort();
            for (_,who) in volunteers.into_iter().take(rules.daily_capacity.min(MAX_ROLL-net.size()).min(512)){
                plan.pay(&who,self.personal_fund(&who)?,fund_account(&id),rules.entry_fee,"civic_entry");
                net.live.get_mut(&id).unwrap().members.insert(who);
            }
            net.last_day=day;
            plan.commit(self,&key,net)?;
        }
        Ok(())
    }
}
