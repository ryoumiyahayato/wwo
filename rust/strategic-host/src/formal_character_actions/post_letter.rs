//! A signed vacancy notice or chapter resolution. A notice is neither a referral
//! nor an offer of employment. The recipient must still travel and apply.
use super::*;
#[path="branch.rs"]
mod branch;
#[path="poster.rs"]
pub(in crate::formal_bootstrap) mod poster;
use crate::formal_ledger::Ledger;
use wwo_character_core::Language;

const WRITE:i64=60;
// Minimum indivisible market lot for forms and their envelope. There is
// no fractional inventory credit or second letter from the same lot.
const PAPER:i64=1;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Letter {
    #[serde(default,skip_serializing_if="Option::is_none")]
    resolution:Option<branch::Resolution>,
    sender:String, reader:String, language:Language, job:String, signed:i64,
    address:String, market:String, center:String, paper:i64, booking:u64,
}

impl Letter {
    fn batch(&self,id:&str)->String {
        if let Some(r)=&self.resolution {
            return format!("branch:{id}:{}:{}:{}:{}:{}:{}:{:?}:{}:{}",self.sender,self.reader,self.signed,
                r.key(),self.address,self.center,self.language,self.paper,self.booking);
        }
        format!("notice:{id}:{}:{}:{}:{}:{}:{}:{:?}:{}:{}",self.sender,self.reader,self.signed,
            self.job,self.address,self.center,self.language,self.paper,self.booking)
    }
    fn tickets(&self,id:&str)->[String;2] {
        [format!("{}:paper",self.batch(id)),format!("transport:fare:{}",self.booking)]
    }
    fn working(&self,actor:&str,now:i64)->bool {
        self.sender==actor && (self.signed..self.signed.saturating_add(WRITE)).contains(&now)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn writing_letter(&self,actor:&str)->bool {
        let now=self.clock.snapshot().total_minutes;
        self.character_actions.panels.values().flat_map(|p|std::iter::once(p.shift()).chain(p.display_shift()))
            .chain(self.character_actions.visits.values().filter_map(|v|v.writing())).chain(self.film_work())
            .any(|(who,s)|who==actor && (s..s+WRITE).contains(&now))
            || !self.character_actions.letters.is_empty() && self.character_actions.letters.values()
            .any(|l|l.working(actor,self.clock.snapshot().total_minutes))
    }

    pub(in crate::formal_bootstrap) fn writing_minutes(&self,minute:i64,minutes:&mut BTreeMap<String,i64>) {
        for (who,s) in self.character_actions.panels.values().flat_map(|p|std::iter::once(p.shift()).chain(p.display_shift()))
            .chain(self.character_actions.visits.values().filter_map(|v|v.writing())).chain(self.film_work()){
            let n=(s+WRITE).min(minute)-s.max(minute-MINUTES_PER_DAY);
            if n>0{*minutes.entry(who.into()).or_default()+=n;}
        }
        for l in self.character_actions.letters.values() {
            let n=(l.signed+WRITE).min(minute)-l.signed.max(minute-MINUTES_PER_DAY);
            if n>0 {*minutes.entry(l.sender.clone()).or_default()+=n;}
        }
    }

    fn can_receive_notice(&self,id:&str,reader:&str,address:&str,lang:Language)->bool {
        self.rural_address(id)==Some(address) && self.current_place(reader)==Some(address)
            && self.person_home(reader)==Some(address)
            && self.population.unit_for_person(reader)==self.population.partition_at(address)
            && self.effective_organization_role(id,reader)==Some(OrganizationRole::Member)
            && self.person_age_years(reader).is_ok_and(|age|age>=18)
            && self.eligible_for_civil_work(reader) && !self.work.has_contract(reader)
            && self.character.system.can_read(reader,lang)
    }

    fn notice_quote(&self,id:&str)->Option<(Letter,Plan)> {
        let now=self.clock.snapshot().total_minutes;
        let day=now/MINUTES_PER_DAY;
        if self.character_actions.letters.contains_key(id) || !self.technology_known_by(id,POST,day-1)
            || self.active_coordinator(id)?!=self.player || self.commute_base().is_some()
            || self.work.booking(&self.player).is_some() || self.check_leisure().is_err()
            || self.person_age_years(&self.player).ok()?<18 || !self.eligible_for_civil_work(&self.player)
            || now%MINUTES_PER_DAY+WRITE>MINUTES_PER_DAY {return None;}
        let origin=self.player_current_place()?;
        let address=self.rural_address(id)?;
        if origin==address {return None;}
        let language=self.character.system.language(&self.player)?;
        let literacy=self.character.system.literacy(&self.player).ok()?;
        if !literacy.can_read(language) || !literacy.can_write(language) {return None;}
        let members=self.organization_members(id);
        let (job,reader)=self.work_opening.entry_jobs_at(origin)
            .filter(|j|self.work.vacancies(j)>0 && self.can_access_player_job(&j.id)
                && self.work.knows_job(&self.work_opening,&self.player,j,day))
            .filter_map(|j|{
                let m=members.iter().find(|m|m.person!=self.player
                    && self.can_receive_notice(id,m.person,address,language)
                    && !self.work.knows_job(&self.work_opening,m.person,j,day)
                    && self.can_take_organization_job(m.person,j))?;
                Some((j,m.person))
            }).max_by_key(|(j,_)|j.wage_per_hour)?;
        let (sender,address,plan)=self.institutional_dispatch(id,origin,now+WRITE,now+ISSUE_INTERVAL)?;
        let unit=self.market_unit_at(origin)?;
        let market=self.macro_economy.markets().get(unit)?.id.clone();
        let center=self.stock_center(unit,origin);
        let paper=self.retail_quote_at(unit,&center,"paper",PAPER).ok()?.amount_centimes;
        if paper<=0 || self.ledger.default_account(&sender)?.available<paper.checked_add(plan.fare_centimes())? {return None;}
        Some((Letter{resolution:None,sender,reader:reader.into(),job:job.id.clone(),signed:now,address,market,center,paper,language,booking:0},plan))
    }

    pub(in crate::formal_bootstrap) fn letter_choices(&self,id:&str)->Vec<(String,String)> {
        let Some((l,plan))=self.notice_quote(id) else {return vec![]};
        let name=self.person_profile(&l.reader).map(|p|p.name).unwrap_or_else(|_|l.reader.clone());
        let job=self.work_opening.entry_job(&l.job).unwrap();
        vec![(format!("letter:{}:{}:{}",l.batch(id),plan.fare_centimes(),plan.arrival_minute()),
            format!("个人寄岗位函至{} · {} · {} · 占用60分钟 · 纸款{} 运费{} · 预计第{}日到 · 七日失效，不退款",
                self.place_name(&l.address),name,job.label.as_deref().unwrap_or(&l.job),
                self.local_currency().amount(l.paper),self.local_currency().amount(plan.fare_centimes()),
                plan.arrival_minute()/MINUTES_PER_DAY))]
    }

    pub(in crate::formal_bootstrap) fn sign_letter(&mut self,id:&str,key:&str)->io::Result<()> {
        let bad=||invalid("岗位、收信人、签署权或邮资已变化");
        let (mut l,plan)=if key.starts_with("branch:") {self.sign_branch(id,key)} else {self.notice_quote(id)}.ok_or_else(bad)?;
        let fare=plan.fare_centimes();
        if l.resolution.is_none() && key!=format!("letter:{}:{fare}:{}",l.batch(id),plan.arrival_minute()) {return Err(bad());}
        let unit=self.market_unit_at(self.player_current_place().ok_or_else(bad)?).ok_or_else(bad)?.to_owned();
        let quote=self.retail_quote_at(&unit,&l.center,"paper",PAPER)?;
        if quote.amount_centimes!=l.paper {return Err(bad());}
        let account=self.ledger.default_account(&l.sender).ok_or_else(bad)?.account_id.to_owned();
        let seller=Ledger::market_account_id(&l.market);
        l.booking=self.transport.reserve_freight(plan)?;
        let batch=l.batch(id);
        let [paper,ticket]=l.tickets(id);
        let reference=format!("transport:{}",l.booking);
        let legs=[
            PaymentLeg{id:&paper,from:&account,to:&seller,amount:l.paper,kind:"goods",reference:&l.center},
            PaymentLeg{id:&ticket,from:&account,to:TRANSPORT_ACCOUNT,amount:fare,kind:"transport_fare",reference:&reference}
        ];
        let ledger=&mut self.ledger;
        let price=quote.unit_centimes;
        if let Err(e)=self.macro_economy.sell_existing_stock(&unit,&l.market,quote,price,|_|
            ledger.with_market_seller(&l.market,|b|b.batch_payment(&batch,&legs,l.signed,&BTreeMap::new()))) {
            self.transport.finish(l.booking);
            return Err(e);
        }
        self.character_actions.letters.insert(id.into(),l);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn deliver_letters(&mut self,now:i64) {
        for (id,l) in &self.character_actions.letters {
            if l.resolution.is_some() || now-l.signed>=ISSUE_INTERVAL || self.transport.completed(l.booking)!=Some(l.address.as_str())
                || l.tickets(id).iter().any(|k|self.ledger.disputed(k)) {continue;}
            let Some(job)=self.work_opening.entry_job(&l.job) else {continue};
            if self.work.knows_job(&self.work_opening,&l.reader,job,now/MINUTES_PER_DAY)
                || !self.can_receive_notice(id,&l.reader,&l.address,l.language)
                || !self.can_take_organization_job(&l.reader,job) || self.work.vacancies(job)==0 {continue;}
            self.work.receive_job_notice(&l.reader,job);
        }
    }

    pub(in crate::formal_bootstrap) fn letter_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        let Some(l)=self.character_actions.letters.get(owner) else {return};
        if l.tickets(owner).iter().any(|k|self.ledger.disputed(k)) {return;}
        let site=self.place_name(&l.address);
        if let Some(r)=&l.resolution {
            if !out.has(branch::BRANCH) {return;}
            let day=l.signed/MINUTES_PER_DAY;
            let status=self.branch_status(owner,l,r);
            if !self.valid_branch_mail(owner,l,r) {return;}
            if self.transport.completed(l.booking)==Some(l.address.as_str()) {
                out.used(branch::BRANCH,day,site,1,"封已送达的本届决议函");
            } else {out.signed(branch::BRANCH,day,site,status);}
            return;
        }
        if !out.has(POST) {return;}
        let day=l.signed/MINUTES_PER_DAY;
        if self.transport.completed(l.booking)==Some(l.address.as_str()) {
            out.used(POST,day,site,1,"封岗位函签发，已到站");
        } else if self.transport.held(l.booking).is_none() && self.transport.plan(l.booking).is_some() {
            out.signed(POST,day,site,"岗位函已签 · 待到站");
        }
    }

    pub(in crate::formal_bootstrap) fn letter_lines(&self,id:&str)->Vec<String> {
        let Some(l)=self.character_actions.letters.get(id) else {return vec![]};
        if let Some(r)=&l.resolution {
            return if self.player==l.sender || self.player==l.reader && self.transport.completed(l.booking)==Some(l.address.as_str()) {
                vec![self.branch_status(id,l,r)]
            } else {vec![]};
        }
        let Some(job)=self.work_opening.entry_job(&l.job) else {return vec![]};
        let now=self.clock.snapshot().total_minutes;
        let arrived=self.transport.completed(l.booking)==Some(l.address.as_str());
        if now-l.signed>=ISSUE_INTERVAL {return vec![];}
        if self.player==l.sender {
            let status=if l.working(&self.player,now) {"正在誊写"} else if arrived {"已到站"}
                else if self.transport.held(l.booking).is_some() {"中止"} else {"在途"};
            return vec![format!("岗位告知函 #{} · {status} · {}",l.booking,self.place_name(&l.address))];
        }
        if self.player!=l.reader || !arrived || !self.can_receive_notice(id,&l.reader,&l.address,l.language)
            || l.tickets(id).iter().any(|k|self.ledger.disputed(k)) {return vec![];}
        vec![format!("岗位告知函 · {} · {} · 时薪{} · 须本人到场申请，不保留空缺",
            self.place_name(&job.place),job.label.as_deref().unwrap_or(&l.job),self.local_currency().amount(job.wage_per_hour))]
    }

    pub(super) fn letter_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.character_actions.letters.iter().flat_map(|(id,l)|l.tickets(id))
            .chain(self.character_actions.panels.values().map(|p|p.receipt()))
            .chain(self.character_actions.panels.values().flat_map(|p|p.display_receipts()))
    }

    pub(super) fn letter_bookings(&self,ids:&mut BTreeSet<u64>)->bool {
        self.character_actions.letters.values().all(|l|ids.insert(l.booking)
            && self.transport.traffic(l.booking)==Some(Traffic::PlayerFreight))
    }

    pub(super) fn expire_letters(&mut self,now:i64) {
        self.character_actions.panels.retain(|_,p|p.live(now));
        let transport=&mut self.transport;
        self.character_actions.letters.retain(|_,l|{
            if now-l.signed<ISSUE_INTERVAL {return true;}
            transport.finish(l.booking);
            false
        });
    }
}

impl InitialWorld {
    pub(super) fn validate_letters(&self)->io::Result<()> {
        let bad=||invalid("invalid vacancy letter, writing time or paid booking");
        let now=self.clock.snapshot().total_minutes;
        self.validate_panels()?;
        let mut writing=self.character_actions.panels.values().flat_map(|p|std::iter::once(p.shift()).chain(p.display_shift())).collect::<Vec<_>>();
        for (id,l) in &self.character_actions.letters {
            let (origin,subject)=if let Some(r)=&l.resolution {
                if !l.job.is_empty() || !r.valid(l.signed) || !r.original_office(self,l) {return Err(bad());}
                (r.origin(),branch::BRANCH)
            } else {(self.work_opening.entry_job(&l.job).ok_or_else(bad)?.place.as_str(),POST)};
            let plan=self.transport.plan(l.booking).ok_or_else(bad)?;
            let account=self.ledger.default_account(&l.sender).ok_or_else(bad)?.account_id;
            let [paper,fare]=l.tickets(id);
            let start=l.signed.checked_add(WRITE).ok_or_else(bad)?;
            let day=l.signed/MINUTES_PER_DAY;
            if !(0..=now).contains(&l.signed) || l.signed%MINUTES_PER_DAY+WRITE>MINUTES_PER_DAY
                || l.reader==l.sender || !self.identities.contains_key(&l.reader) || !self.identities.contains_key(&l.sender)
                || self.civic_retirement(id).is_some_and(|v|v.day<day)
                || !self.held_before_retirement(id,subject,day-1)
                || self.character_action_records().any(|a|a.actor==l.sender && a.start_minute<start
                    && a.completed_minute.unwrap_or(a.end_minute)>l.signed)
                || plan.load_units()!=1 || plan.departure_minute()!=start || plan.arrival_minute()<=start
                || plan.arrival_minute()-l.signed>=ISSUE_INTERVAL || plan.fare_centimes()<=0
                || self.transport.network().routing_node(origin)!=Some(plan.route().from.as_str())
                || plan.route().to!=l.address || plan.route().legs.last().is_none_or(|leg|leg.mode!=TransportMode::Road)
                || plan.route().legs.iter().any(|leg|leg.prototype_only || !matches!(leg.mode,TransportMode::Rail|TransportMode::Road))
                || l.paper<=0 || !self.ledger.has_payment_batch(&l.batch(id))
                || l.tickets(id).iter().any(|key|self.ledger.payment_minute(key)!=Some(l.signed))
                || !self.ledger.has_payment(&paper,account,&Ledger::market_account_id(&l.market),l.paper,"goods",&l.center)
                || !self.ledger.has_payment(&fare,account,TRANSPORT_ACCOUNT,plan.fare_centimes(),"transport_fare",&format!("transport:{}",l.booking))
            {return Err(bad());}
            writing.push((l.sender.as_str(),l.signed));
        }
        writing.sort_unstable();
        if writing.windows(2).any(|w|w[0].0==w[1].0 && w[1].1-w[0].1<WRITE) {return Err(bad());}
        Ok(())
    }
}
