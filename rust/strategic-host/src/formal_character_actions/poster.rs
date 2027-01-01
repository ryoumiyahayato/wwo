//! One sponsored panel at a town's existing entry-job counter. A panel
//! advertises one vacancy. The ordinary book of notices remains open.
use super::*;
use crate::formal_bootstrap::organization_registration::OrganizationKind;
use crate::formal_work::Job;
#[path="gallery.rs"]
mod gallery;

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Poster {
    owner:String, signer:String, job:String, language:Language, signed:i64,
    market:String, center:String, cost:i64, labor:Option<u16>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    show:Option<gallery::Show>,
}

impl Poster {
    fn batch(&self)->String {
        format!("poster:{}:{}:{}:{:?}:{}:{:?}:{}",self.owner,self.signer,self.job,self.language,self.signed,self.labor,self.cost)
    }
    pub(super) fn receipt(&self)->String {format!("{}:paper",self.batch())}
    pub(super) fn display_shift(&self)->impl Iterator<Item=(&str,i64)>+'_ {
        self.show.iter().flat_map(move |s|s.shifts(self))
    }
    pub(super) fn display_receipts(&self)->Vec<String> {
        self.show.as_ref().map(|s|s.receipts(self)).unwrap_or_default()
    }
    pub(super) fn shift(&self)->(&str,i64){(&self.signer,self.signed)}
    pub(super) fn live(&self,now:i64)->bool {now-self.signed<ISSUE_INTERVAL}
}

impl InitialWorld {
    fn poster_year(&self,minute:i64)->bool {
        self.research_foundation().society.practices.get("poster_design").is_some_and(|r|
            crate::calendar::date_at_day(minute/MINUTES_PER_DAY).0>=i64::from(r.reference_year))
    }

    fn poster_role(&self,id:&str,signer:&str,job:&Job)->Option<Option<u16>> {
        let o=self.organization(id)?;
        if job.place!=o.place || !self.organization_operating(id) || self.enterprises.stopped.contains(&job.employer)
            || self.work.vacancies(job)==0 || job.wage_per_hour<=0 || job.hours<=0 {return None;}
        if o.kind==OrganizationKind::Enterprise {
            return (self.org_can_operate(id,signer) && self.work_opening.organization(&job.employer)==Some(id)).then_some(None);
        }
        if self.active_coordinator(id)!=Some(signer) || self.civic_legality(id)!=Some(CivicLegality::Legal)
            || self.require_coordinator(id,signer).is_err() {return None;}
        match o.kind {
            OrganizationKind::LaborUnion=>{
                let unit=self.market_unit_at(&o.place)?;
                let basket=self.worker_daily_basket(&self.stock_center(unit,&o.place))?;
                (basket>0 && job.wage_per_hour.checked_mul(job.hours)? >= basket && job.wage_delay<=1).then_some(None)
            }
            OrganizationKind::PoliticalParty=>{
                let labor=self.civic_chapter(id)?.platform.program[2];
                (labor>0).then_some(Some(labor))
            }
            _=>None,
        }
    }

    fn poster_choices_at(&self,id:&str)->Vec<Poster> {
        let mut out=Vec::new();
        let now=self.clock.snapshot().total_minutes;
        let Some(place)=self.player_current_place() else {return out};
        if self.organization(id).is_none_or(|o|o.place!=place)
            || self.character_actions.panels.get(place).is_some_and(|p|p.live(now))
            || now%MINUTES_PER_DAY+WRITE>MINUTES_PER_DAY || !self.poster_year(now)
            || self.commute_base().is_some() || self.work.booking(&self.player).is_some()
            || self.character_action_busy(&self.player) || self.check_leisure().is_err()
            || !self.person_age_years(&self.player).is_ok_and(|a|a>=18)
            || !self.eligible_for_civil_work(&self.player) {return out;}
        if !self.personal_signature_available(&self.player) {return out;}
        let Some(lang)=self.sources.dated_place_jurisdiction(place)
            .and_then(|unit|self.activities.openings.get(unit).copied())
            .or_else(||self.sources.place_polity(place).and_then(|unit|self.activities.openings.get(&unit.id).copied()))
            else {return out};
        if !self.character.system.literacy(&self.player).is_ok_and(|l|l.can_read(lang) && l.can_write(lang)){return out;}
        let Some(unit)=self.market_unit_at(place) else {return out};
        let Some(market)=self.macro_economy.markets().get(unit) else {return out};
        let center=self.stock_center(unit,place);
        let Ok(q)=self.retail_quote_at(unit,&center,"paper",PAPER) else {return out};
        let cost=q.amount_centimes;
        if cost<=0 || self.ledger.default_account(&self.player).is_none_or(|a|a.available<cost){return out;}
        for job in self.work_opening.entry_jobs_at(place) {
            let Some(labor)=self.poster_role(id,&self.player,job) else {continue};
            if self.work_opening.organization(&job.employer)!=Some(id)
                && (!self.work.knows_job(&self.work_opening,&self.player,job,self.clock.current_day())
                    || !self.can_access_player_job(&job.id)) {continue;}
            out.push(Poster{owner:id.into(),signer:self.player.clone(),job:job.id.clone(),language:lang,
                signed:now,market:market.id.clone(),center:center.clone(),cost,labor,show:None});
        }
        out
    }

    pub(in crate::formal_bootstrap) fn poster_choices(&self,id:&str)->Vec<(String,String)> {
        let Some(o)=self.organization(id) else {return vec![]};
        if !matches!(o.kind,OrganizationKind::Enterprise|OrganizationKind::LaborUnion|OrganizationKind::PoliticalParty)
            || self.player_current_place()!=Some(o.place.as_str()){return vec![];}
        if let Some(p)=self.character_actions.panels.get(&o.place).filter(|p|p.live(self.clock.snapshot().total_minutes)) {
            return vec![(String::new(),format!("当地岗位宣传位已占用 · 第{}日{}分到期",
                (p.signed+ISSUE_INTERVAL)/MINUTES_PER_DAY,(p.signed+ISSUE_INTERVAL)%MINUTES_PER_DAY))];
        }
        self.poster_choices_at(id).into_iter().filter_map(|p|{
            let j=self.work_opening.entry_job(&p.job)?;
            let cause=if let Some(n)=p.labor {format!("本党劳工保护主张 {n} 基点")}
                else if o.kind==OrganizationKind::LaborUnion {"工会推介 · 班薪覆盖本地基本日用，发薪延迟至多一天".into()}
                else {"本单位招聘".into()};
            Some((p.batch(),format!("海报设计 · {cause} · {} · 时薪 {} · 本人署名自付纸款 {}，印贴60分钟，七日内独占宣传位",
                j.label.as_deref().unwrap_or(&j.id),self.local_currency().amount(j.wage_per_hour),self.local_currency().amount(p.cost))))
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn sign_poster(&mut self,id:&str,key:&str)->io::Result<()> {
        let bad=||invalid("岗位、张贴位置、签字权或印纸价格已变化");
        let p=self.poster_choices_at(id).into_iter().find(|p|p.batch()==key).ok_or_else(bad)?;
        let place=self.player_current_place().ok_or_else(bad)?.to_owned();
        let unit=self.market_unit_at(&place).ok_or_else(bad)?.to_owned();
        let q=self.retail_quote_at(&unit,&p.center,"paper",PAPER)?;
        let price=q.unit_centimes;
        let account=self.ledger.default_account(&p.signer).ok_or_else(bad)?.account_id.to_owned();
        let seller=Ledger::market_account_id(&p.market);
        let ticket=p.receipt();
        let leg=PaymentLeg{id:&ticket,from:&account,to:&seller,amount:p.cost,kind:"goods",reference:&p.center};
        let ledger=&mut self.ledger;
        self.macro_economy.sell_existing_stock(&unit,&p.market,q,price,|_|ledger.with_market_seller(&p.market,
            |b|b.batch_payment(&p.batch(),&[leg],p.signed,&BTreeMap::new())))?;
        self.character_actions.panels.insert(place,p);
        Ok(())
    }
}

impl InitialWorld {
    fn visible_panel(&self,place:&str)->Option<(&Poster,&Job)> {
        let p=self.character_actions.panels.get(place)?;
        let now=self.clock.snapshot().total_minutes;
        if now<p.signed+WRITE || !p.live(now) || self.ledger.disputed(&p.receipt())
            || !self.organization_operating(&p.owner) {return None;}
        let job=self.work_opening.entry_job(&p.job)?;
        (job.place==place && self.work.vacancies(job)>0 && !self.enterprises.stopped.contains(&job.employer))
            .then_some((p,job))
    }

    // Only a reader of the actual language learns the written terms.
    // Pictorial recognition alone never inserts an exact offer into jobs().
    pub(in crate::formal_bootstrap) fn read_job_panel(&mut self,person:&str,place:&str) {
        let Some((p,job))=self.visible_panel(place) else {return};
        if self.current_place(person)!=Some(place) || person==p.signer || self.work.has_contract(person)
            || !self.person_age_years(person).is_ok_and(|a|a>=18) || !self.eligible_for_civil_work(person)
            || !self.character.system.can_read(person,p.language) || !self.can_take_organization_job(person,job)
            || person==self.player && !self.can_access_player_job(&job.id)
            || self.work.knows_job(&self.work_opening,person,job,self.clock.current_day()) {return;}
        let job=job.clone();
        self.work.receive_job_notice(person,&job);
    }

    pub fn local_vacancy_panel(&self)->Option<String> {
        let (p,j)=self.visible_panel(self.player_current_place()?)?;
        let l=self.character.system.literacy(&self.player).ok()?;
        if !l.can_read(p.language) || !self.can_access_player_job(&j.id) {
            let picture=(0..7).any(|i|self.wages.dock_pay(&self.player,&j.id,self.clock.current_day()-i)
                .is_some_and(|(_,paid,_)|paid>0));
            return Some(if picture {"认出曾做过的工种图示 · 招工条件须另询".into()}
                else if l.readable_languages().next().is_some() {"岗位海报 · 不识当地文字".into()}
                else {"岗位海报 · 未能辨读".into()});
        }
        let signer=self.person_profile(&p.signer).map(|r|r.name).unwrap_or_else(|_|p.signer.clone());
        let cause=p.labor.map(|n|format!(" · 劳工保护主张 {n} 基点")).unwrap_or_default();
        Some(format!("{} · {signer} 署名{cause} · {} · 时薪 {} · 空缺不保留",
            self.organization_display_name(&p.owner,false),j.label.as_deref().unwrap_or(&j.id),
            self.local_currency().amount(j.wage_per_hour)))
    }

    pub(super) fn validate_panels(&self)->io::Result<()> {
        let bad=||invalid("岗位宣传位、印纸票或署名工时不符");
        let now=self.clock.snapshot().total_minutes;
        for (place,p) in self.character_actions.panels.iter().map(|(place,p)|(place.as_str(),p))
            .chain(self.archived_plates()) {
            let account=self.ledger.default_account(&p.signer).ok_or_else(bad)?.account_id;
            if !(0..=now).contains(&p.signed) || p.signed%MINUTES_PER_DAY+WRITE>MINUTES_PER_DAY
                || !self.poster_year(p.signed) || p.labor.is_some_and(|n|n==0 || n>10_000)
                || !self.identities.contains_key(&p.signer) || p.cost<=0
                || self.work_opening.entry_job(&p.job).is_none_or(|j|j.place!=place)
                || self.civic_retirement(&p.owner).is_some_and(|v|v.day<p.signed/MINUTES_PER_DAY)
                || self.character_action_records().any(|a|a.actor==p.signer && a.start_minute<p.signed+WRITE
                    && a.completed_minute.unwrap_or(a.end_minute)>p.signed)
                || !self.ledger.has_payment_batch(&p.batch()) || self.ledger.payment_minute(&p.receipt())!=Some(p.signed)
                || !self.ledger.has_payment(&p.receipt(),account,&Ledger::market_account_id(&p.market),p.cost,"goods",&p.center)
            {return Err(bad());}
        }
        Ok(())
    }
}
