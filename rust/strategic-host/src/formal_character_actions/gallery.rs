//! Temporary loan of a signed poster design, not a permanent gallery.
//! The panel stays in town. The host buys and prints a separate display sheet.
use super::*;
#[path="illustrated.rs"]
mod illustrated;
use crate::formal_bootstrap::character_actions::reading::evening::Evening;

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Show {
    pub(super) signed:i64,
    issue:i64, subscription:String, market:String, center:String, paper:i64, fee:i64,
    visit:Visit, opened:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    insert:Option<illustrated::Insert>,
    #[serde(default)]
    closed:bool,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Visit { guide:String, guest:String }

impl Show {
    pub(super) fn shifts<'a>(&'a self,p:&'a Poster)->impl Iterator<Item=(&'a str,i64)>+'a {
        std::iter::once((p.signer.as_str(),self.signed))
            .chain(self.insert.iter().flat_map(move |i|i.shifts(p)))
    }
    fn close(&self)->i64 {(self.signed/MINUTES_PER_DAY+1)*MINUTES_PER_DAY}
    fn batch(&self,p:&Poster)->String {
        format!("gallery:{}:{}:{}:{}:{}:{}:{}",p.batch(),self.signed,self.subscription,self.paper,self.fee,self.visit.guide,self.visit.guest)
    }
    fn hold(&self,p:&Poster)->String {format!("character-action-capital:{}",self.batch(p))}
    fn payment(&self,p:&Poster)->String {format!("{}:session",self.batch(p))}
    pub(in crate::formal_bootstrap) fn receipts(&self,p:&Poster)->Vec<String>{
        let mut keys=vec![format!("{}:paper",self.batch(p)),self.subscription.clone()];
        if let Some(i)=&self.insert {keys.push(i.receipt(p,self));}
        if self.opened {keys.push(format!("{}:guide",self.payment(p)));}
        keys
    }
}

impl InitialWorld {
    fn gallery_year(&self,minute:i64)->bool {
        self.research_foundation().society.practices.get("public_art_museums")
            .is_some_and(|s|i64::from(s.reference_year)<=crate::calendar::date_at_day(minute/MINUTES_PER_DAY).0)
    }

    fn gallery_host(&self,p:&Poster,place:&str,at:i64)->Option<&Reading> {
        let id=&p.owner;
        let (r,press)=self.reading_at(id,at)?;
        (r.room && press.place==place && !press.closed && r.teaching.is_some_and(|n|n>0)
            && self.teaching_copies(id,r.copies)>0 && self.dues_paid_room(id,r)
            && self.organization(id)?.kind==OrganizationKind::LaborUnion
            && self.active_coordinator(id)==Some(p.signer.as_str())
            && self.require_coordinator(id,&p.signer).is_ok() && self.civic_legality(id)==Some(CivicLegality::Legal)
            && self.technology_known_by(id,"workers_evening_schools",at/MINUTES_PER_DAY)
            && !self.ledger.disputed(&p.receipt())).then_some(r)
    }

    fn gallery_offer(&self,id:&str)->Option<Show> {
        let now=self.clock.snapshot().total_minutes;
        let close=(now/MINUTES_PER_DAY+1)*MINUTES_PER_DAY;
        let place=self.player_current_place()?;
        let (p,j)=self.visible_panel(place)?;
        if p.owner!=id || p.signer!=self.player || p.show.is_some() || !p.live(close)
            || now+WRITE>close-4*WRITE || !self.gallery_year(now) || self.check_leisure().is_err()
            || self.character_action_busy(&self.player) || self.commute_base().is_some() || self.work.booking(&self.player).is_some()
            || !self.personal_signature_available(&self.player) {return None;}
        let r=self.gallery_host(p,place,now)?;
        if !r.live(close) {return None;}
        let unit=self.market_unit_at(place)?;
        let market=self.macro_economy.markets().get(unit)?.id.clone();
        let center=self.stock_center(unit,place);
        let paper=self.retail_quote_at(unit,&center,"paper",PAPER).ok()?.amount_centimes;
        // One guided hour at the advertised local hourly rate.
        let fee=j.wage_per_hour;
        if paper<=0 || fee<=0 || self.ledger.default_account(&p.signer)?.available<paper.checked_add(fee)? {return None;}
        let (_,press)=self.reading_at(id,now)?;
        let lang=self.character.system.language(&press.editor)?;
        // Only local volunteer tutors. A working tutor declines a call
        // below their own hourly wage. Closing still requires real teaching.
        let guide=self.organization_members(id).into_iter().filter(|m|m.role==OrganizationRole::Member)
            .map(|m|m.person).find(|&who|
            who!=press.editor && who!=p.signer && self.gallery_local(who,place,p,now)
            && self.character.system.literacy(who).is_ok_and(|l|l.can_read(p.language)
                && l.can_write(p.language) && l.can_read(lang) && l.can_write(lang))
            && self.work.contract(&self.work_opening,who).is_none_or(|job|job.wage_per_hour<=fee)
            && self.ledger.default_account(who).is_some_and(|a|self.ledger.default_account(&p.signer)
                .is_some_and(|b|a.denomination==b.denomination)))?;
        let guest=self.work_opening.automatic().chain(self.referral_members()).filter(|&who|who!=guide
            && self.gallery_seeker(who,guide,place,p,j,now))
            .min_by_key(|&who|self.character_is_member(id,who))?;
        let visit=Visit{guide:guide.into(),guest:guest.into()};
        Some(Show{signed:now,issue:r.minute,subscription:r.tickets()[0].clone(),market,center,paper,fee,visit,insert:None,opened:false,closed:false})
    }

    pub(in crate::formal_bootstrap) fn gallery_choice(&self,id:&str)->Option<(String,String)> {
        let place=self.player_current_place()?;
        let p=self.character_actions.panels.get(place)?;
        if p.owner!=id || p.signer!=self.player{return None;}
        if let Some(row)=self.gallery_result(id) {return Some((String::new(),row));}
        let s=self.gallery_offer(id)?;
        Some((s.batch(p),format!("作者另签一次展版许可并以本会协调人身份自付纸款 {} · 印制一小时，预留同文释图或口述讲解费 {} · 今晚20至21时借用夜校一对席，未开馆只退讲解预留",
            self.local_currency().amount(s.paper),self.local_currency().amount(s.fee))))
    }

    pub(in crate::formal_bootstrap) fn sign_gallery(&mut self,id:&str,key:&str)->io::Result<()> {
        let bad=||invalid("展品、教学场地、签字权或报价已变");
        let s=self.gallery_offer(id).ok_or_else(bad)?;
        let place=self.player_current_place().ok_or_else(bad)?.to_owned();
        let p=&self.character_actions.panels[&place];
        if key!=s.batch(p) {return Err(bad());}
        let unit=self.market_unit_at(&place).ok_or_else(bad)?.to_owned();
        let q=self.retail_quote_at(&unit,&s.center,"paper",PAPER)?;
        let price=q.unit_centimes;
        let account=self.ledger.default_account(&p.signer).ok_or_else(bad)?.account_id.to_owned();
        let seller=Ledger::market_account_id(&s.market);
        let ticket=format!("{key}:paper");
        let hold=s.hold(p);
        let leg=PaymentLeg{id:&ticket,from:&account,to:&seller,amount:s.paper,kind:"goods",reference:&s.center};
        let ledger=&mut self.ledger;
        ledger.reserve(&hold,&account,s.fee)?;
        if let Err(e)=self.macro_economy.sell_existing_stock(&unit,&s.market,q,price,|_|ledger.with_market_seller(&s.market,
            |b|b.batch_payment(key,&[leg],s.signed,&BTreeMap::new()))) {
            ledger.release(&hold,s.fee)?;
            return Err(e);
        }
        self.character_actions.panels.get_mut(&place).unwrap().show=Some(s);
        Ok(())
    }
}

impl InitialWorld {
    fn gallery_local(&self,who:&str,place:&str,p:&Poster,signed:i64)->bool {
        who!=self.player && who!=p.signer && self.current_place(who)==Some(place)
            && self.personal_signature_available(who) && self.eligible_for_civil_work(who)
            && self.person_age_years(who).is_ok_and(|n|n>=18)
            && !self.on_union_strike(who) && !self.on_regime_strike(who) && !self.work.industrial.contains_key(who)
            && !self.work.dock.contains_key(who)
            && !self.ledger.personal_receipts(who).take_while(|r|r.minute>=signed)
                .any(|r|!r.incoming && r.kind=="transport_fare")
    }

    // A spoken explanation can reach a listener unable to read the placard.
    // No automatic travel, language training, job reservation or hiring.
    fn gallery_seeker(&self,who:&str,guide:&str,place:&str,p:&Poster,j:&Job,signed:i64)->bool {
        self.gallery_local(who,place,p,signed) && !self.work.has_contract(who)
            && self.work.booking(who).is_none() && self.can_take_organization_job(who,j)
            && !self.work.knows_job(&self.work_opening,who,j,self.clock.current_day())
            && self.character.system.literacy(who).is_ok_and(|l|l.can_read(p.language)
                || l.can_listen(p.language) && self.character.system.literacy(guide)
                    .is_ok_and(|t|t.can_speak(p.language)))
    }

    fn gallery_ready(&self,place:&str,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,plan:&Evening)->Option<()> {
        let (p,j)=self.visible_panel(place)?;
        let s=p.show.as_ref()?;
        let v=&s.visit;
        let r=self.gallery_host(p,place,minute-1)?;
        let &(day,issue,_,_,n)=plan.sites.get(&p.owner)?;
        if day!=minute/MINUTES_PER_DAY || s.close()!=minute || issue!=s.issue || n==[0;2]
            || r.minute!=issue || r.tickets()[0]!=s.subscription
            || self.ledger.disputed(&format!("{}:paper",s.batch(p)))
            || plan.gallery_guides.get(&v.guide)!=Some(&p.owner)
            || self.work.contract(&self.work_opening,&v.guide).is_some_and(|j|j.wage_per_hour>s.fee)
            || !self.gallery_local(&v.guide,place,p,s.signed)
            || !self.character.system.literacy(&v.guide).is_ok_and(|l|l.can_read(p.language) && l.can_write(p.language))
            || !self.gallery_seeker(&v.guest,&v.guide,place,p,j,s.signed)
            || worked.contains_key(&v.guest) || plan.occupied.contains_key(&v.guest)
            || [&v.guide,&v.guest].iter().any(|who|actions.get(*who).copied().unwrap_or(0)>0)
        {return None;}
        // Ordinary instruction uses 22–24, extended sessions 21–24.
        let teaching=*plan.occupied.get(&v.guide)?;
        if teaching>3*WRITE {return None;}
        if worked.contains_key(&v.guide) {
            let duration=self.work.contract(&self.work_opening,&v.guide)?.hours*WRITE;
            if self.work.contract_booking(&v.guide)?+duration>minute-4*WRITE
                || duration+teaching+WRITE>16*WRITE {return None;}
        }
        Some(())
    }

    pub(in crate::formal_bootstrap) fn close_temporary_galleries(&mut self,minute:i64,
        worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,plan:&mut Evening)->io::Result<()> {
        let due=self.character_actions.panels.iter().filter(|(_,p)|p.show.as_ref()
            .is_some_and(|s|!s.closed && s.close()<=minute)).map(|(place,_)|place.clone()).collect::<Vec<_>>();
        for place in due {
            let p=&self.character_actions.panels[&place];
            let s=p.show.as_ref().unwrap();
            let v=&s.visit;
            let hold=s.hold(p);
            let mut opened=false;
            if self.gallery_ready(&place,minute,worked,actions,plan).is_some() {
                if let (Some(from),Some(to))=(self.ledger.default_account(&p.signer),self.ledger.default_account(&v.guide)) {
                    let (from,to)=(from.account_id.to_owned(),to.account_id.to_owned());
                    let batch=s.payment(p);
                    let ticket=format!("{batch}:guide");
                    let leg=PaymentLeg{id:&ticket,from:&from,to:&to,amount:s.fee,kind:"service_fee",reference:&p.job};
                    opened=self.ledger.batch_payment(&batch,&[leg],minute,&BTreeMap::from([(hold.as_str(),s.fee)])).is_ok();
                }
            }
            if opened {
                self.work.receive_job_notice(&v.guest,self.work_opening.entry_job(&p.job).unwrap());
                for who in [&v.guide,&v.guest] {*plan.occupied.entry(who.clone()).or_default()+=WRITE;}
            } else {self.ledger.release(&hold,s.fee)?;}
            let show=self.character_actions.panels.get_mut(&place).unwrap().show.as_mut().unwrap();
            show.closed=true;
            show.opened=opened;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn gallery_attended(&self,id:&str,issue:i64,day:i64)->bool {
        self.organization(id).and_then(|o|self.character_actions.panels.get(&o.place))
            .filter(|p|p.owner==id).is_some_and(|p|p.show.as_ref().is_some_and(|s|
                s.opened && s.issue==issue && s.close()/MINUTES_PER_DAY==day
                && !self.ledger.disputed(&p.receipt()) && s.receipts(p).iter().all(|k|!self.ledger.disputed(k))))
    }

    pub(in crate::formal_bootstrap) fn gallery_result(&self,id:&str)->Option<String> {
        let place=&self.organization(id)?.place;
        let p=self.character_actions.panels.get(place).filter(|p|p.owner==id)?;
        let s=p.show.as_ref()?;
        let status=if s.opened {"已开馆，讲解一小时已付，访客一人获悉岗位"}
            else if s.closed {"未开馆，已释放讲解预留"} else {"预约一对席，须当晚实授、双方出席且岗位仍空缺"};
        Some(format!("岗位海报临展 · {place} · 第{}日20至21时 · 自付印纸 {} 分，讲解费 {} 分 · {status}",
            s.signed/MINUTES_PER_DAY,s.paper,s.fee))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn gallery_holds(&self,holds:&mut BTreeMap<String,(String,i64)>)->io::Result<()> {
        let bad=||invalid("临展签名、场次、订刊票、展版或讲解账不符");
        let now=self.clock.snapshot().total_minutes;
        for p in self.character_actions.panels.values().chain(self.archived_plates().map(|(_,p)|p)) {
            let Some(s)=&p.show else {continue};
            let v=&s.visit;
            self.validate_insert(p,s,now)?;
            let payer=self.ledger.default_account(&p.signer).ok_or_else(bad)?.account_id;
            let batch=s.batch(p);
            let ticket=format!("{batch}:paper");
            if !(0..=now).contains(&s.signed) || !(0..=s.signed).contains(&s.issue)
                || s.signed<p.signed+WRITE || s.signed+WRITE>s.close()-4*WRITE
                || s.close()-s.issue>=ISSUE_INTERVAL || !p.live(s.close()) || !self.gallery_year(s.signed)
                || s.closed!=(s.close()<=now) || s.opened && !s.closed || s.paper<=0 || s.fee<=0
                || p.signer==v.guide || p.signer==v.guest || v.guest==v.guide
                || !self.identities.contains_key(&v.guide) || !self.identities.contains_key(&v.guest)
                || self.work_opening.entry_job(&p.job).is_none_or(|j|j.wage_per_hour!=s.fee)
                || !s.subscription.starts_with("organization_fund:reading_")
                || self.ledger.payment_party(&s.subscription,true)!=Some(p.owner.as_str())
                || self.ledger.payment_minute(&s.subscription)!=Some(s.issue)
                || self.character_action_records().any(|a|a.actor==p.signer && a.start_minute<s.signed+WRITE
                    && a.completed_minute.unwrap_or(a.end_minute)>s.signed)
                || !self.ledger.has_payment_batch(&batch) || self.ledger.payment_minute(&ticket)!=Some(s.signed)
                || !self.ledger.has_payment(&ticket,payer,&Ledger::market_account_id(&s.market),s.paper,"goods",&s.center)
                || self.ledger.has_payment_batch(&s.payment(p))!=s.opened
            {return Err(bad());}
            if s.opened {
                let ticket=format!("{}:guide",s.payment(p));
                let account=self.ledger.default_account(&v.guide).ok_or_else(bad)?.account_id;
                if self.ledger.payment_minute(&ticket)!=Some(s.close())
                    || !self.ledger.has_payment(&ticket,payer,account,s.fee,"service_fee",&p.job) {return Err(bad());}
            } else if !s.closed && holds.insert(s.hold(p),(payer.into(),s.fee)).is_some() {return Err(bad());}
        }
        Ok(())
    }
}
