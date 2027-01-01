//! A visiting author signs one comparison sheet. Fare and publication are
//! already settled. The host gets neither a publication licence nor a vote.
use super::*;
use crate::formal_ledger::{Ledger,PaymentLeg,TRANSPORT_ACCOUNT};
use wwo_character_core::Language;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::character_actions) struct Visit{
    author:String, source:u64, edition:i64, ticket:u64, arrival:i64,
    host_issue:i64, host_publication:u64,
    sheet:Option<Sheet>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet{minute:i64,market:String,center:String,price:i64}

impl Visit{
    fn fare(&self)->String{format!("transport:fare:{}",self.ticket)}
    fn original(&self)->String{format!("purchase:character-press:{}:{}",self.source,self.edition)}
    fn key(&self,id:&str,s:&Sheet)->String{
        format!("guest:{id}:{}:{}:{}:{}:{}:{}:{}:{}:{}",self.ticket,self.source,self.edition,self.arrival,
            self.host_publication,self.host_issue,s.minute,s.market,s.center)
    }
    pub(super) fn writing(&self)->Option<(&str,i64)>{
        Some((&self.author,self.sheet.as_ref()?.minute))
    }
    fn signed_until(&self)->i64{
        self.sheet.as_ref().map_or(self.host_issue,|s|s.minute+60)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn register_guest_author(&mut self,ticket:u64){
        if self.character_actions.readings.is_empty(){return;}
        let Some(plan)=self.transport.plan(ticket) else{return};
        let route=plan.route();
        let dest=route.to.as_str();
        let arrival=plan.arrival_minute();
        if self.transport.completed(ticket)!=Some(dest) || plan.fare_centimes()<=0
            || self.character_location_at(dest).admin_id.is_none()
            || self.character_location_at(&route.from).admin_id.is_none()
            || self.character_location_at(dest).admin_id==self.character_location_at(&route.from).admin_id{return;}
        let author=&self.player;
        let Some(account)=self.ledger.default_account(author) else{return};
        if !self.ledger.has_payment(&format!("transport:fare:{ticket}"),account.account_id,TRANSPORT_ACCOUNT,
            plan.fare_centimes(),"transport_fare",&format!("transport:{ticket}")) {return;}
        let Some(from)=self.character.system.language(author) else{return};
        let Some((source,edition))=self.publications().filter(|p|p.editor==*author && p.place==route.from && !p.closed)
            .filter_map(|p|{let t=p.issues.last()?.minute;
                (t<=plan.departure_minute() && arrival-t<ISSUE_INTERVAL && self.printed_public_issue(p,t)
                    && self.original_issue(p.action_id,t)).then_some((p.action_id,t))
            }).max_by_key(|v|v.1) else{return};
        let Some((id,r))=self.character_actions.readings.iter().find(|(id,r)|{
            r.live(arrival) && r.room && r.teaching.is_some() && self.teaching_copies(id,r.copies)>0
                && self.organization_has_member(id,author) && !self.character_actions.visits.contains_key(*id)
                && self.character_actions.publications.get(&r.publication).is_some_and(|p|p.place==dest && !p.closed
                    && self.character.system.language(&p.editor).is_some_and(|to|to!=from)
                    && self.printed_public_issue(p,r.minute))
        }) else{return};
        self.character_actions.visits.insert(id.clone(),Visit{author:author.clone(),source,edition,ticket,arrival,
            host_issue:r.minute,host_publication:r.publication,sheet:None});
    }

    fn visitor_languages(&self,id:&str,now:i64)->Option<(Language,Language)>{
        let v=self.character_actions.visits.get(id)?;
        let (r,p)=self.reading_at(id,now)?;
        let source=self.character_actions.publications.get(&v.source)?;
        let from=self.character.system.language(&v.author)?;
        let to=self.character.system.language(&p.editor)?;
        let l=self.character.system.literacy(&v.author).ok()?;
        (now>=v.arrival && now-v.edition<ISSUE_INTERVAL && v.host_issue==r.minute && r.publication==v.host_publication
            && r.room && r.teaching.is_some() && self.teaching_copies(id,r.copies)>0
            && !p.closed && self.organization_operating(id) && self.civic_legality(id)==Some(CivicLegality::Legal)
            && self.reading_budgets().any(|(owner,_)|owner==id)
            && self.organization_has_member(id,&v.author) && self.current_place(&v.author)==Some(p.place.as_str())
            && self.printed_public_issue(source,v.edition) && !self.ledger.disputed(&v.fare())
            && from!=to && l.can_read(from) && l.can_write(to)).then_some((from,to))
    }

    fn guest_quote(&self,id:&str)->Option<Sheet>{
        let now=self.clock.snapshot().total_minutes;
        let v=self.character_actions.visits.get(id)?;
        if v.author!=self.player || v.sheet.is_some() || self.check_leisure().is_err() || self.commute_base().is_some()
            || self.work.booking(&v.author).is_some() || !self.eligible_for_civil_work(&v.author)
            || self.person_age_years(&v.author).ok()?<18 || now%MINUTES_PER_DAY+4*60>MINUTES_PER_DAY
            || !self.guest_host_ready(id,now) {return None;}
        self.visitor_languages(id,now)?;
        let place=self.player_current_place()?;
        let unit=self.market_unit_at(place)?;
        let market=self.macro_economy.markets().get(unit)?.id.clone();
        let center=self.stock_center(unit,place);
        let price=self.retail_quote_at(unit,&center,"paper",1).ok()?.amount_centimes;
        (price>0 && self.ledger.default_account(&v.author)?.available>=price).then_some(Sheet{minute:now,price,market,center})
    }

    fn guest_host_ready(&self,id:&str,minute:i64)->bool{
        let Some(v)=self.character_actions.visits.get(id) else{return false};
        let close=(minute/MINUTES_PER_DAY+1)*MINUTES_PER_DAY;
        let Some((r,_))=self.reading_at(id,minute) else{return false};
        self.active_coordinator(id).is_some_and(|a|a!=v.author && self.require_coordinator(id,a).is_ok())
            && r.live(close) && close-v.edition<ISSUE_INTERVAL
            && self.technology_known_by(id,"workers_evening_schools",minute/MINUTES_PER_DAY)
            && self.character_actions.evening_sites.get(id).is_some_and(|(d,i,_,_,n)|
                *d==minute/MINUTES_PER_DAY && *i==r.minute && n.iter().sum::<usize>()>0)
    }

    pub fn guest_author_choice(&self,id:&str)->Option<(String,String)>{
        let s=self.guest_quote(id)?;
        let v=self.character_actions.visits.get(id)?;
        let (from,to)=self.visitor_languages(id,s.minute)?;
        Some((format!("{}:{}",v.key(id,&s),s.price),format!("到访作者亲签 · 原刊 #{} 第 {} 日 · {} 译为 {} · 占用一小时，个人付纸款 {}",
            v.source,v.edition/MINUTES_PER_DAY,from.label(),to.label(),self.local_currency().amount(s.price))))
    }

    pub fn sign_guest_author(&mut self,id:&str,key:&str)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        let bad=||invalid("签署人、到访、接待班或稿纸价格已变化");
        let s=self.guest_quote(id).ok_or_else(bad)?;
        let v=&self.character_actions.visits[id];
        let batch=v.key(id,&s);
        if key!=format!("{batch}:{}",s.price){return Err(bad());}
        let unit=self.market_unit_at(self.player_current_place().ok_or_else(bad)?).ok_or_else(bad)?.to_owned();
        let quote=self.retail_quote_at(&unit,&s.center,"paper",1)?;
        if quote.amount_centimes!=s.price{return Err(bad());}
        let payer=self.ledger.default_account(&v.author).ok_or_else(bad)?.account_id.to_owned();
        let seller=Ledger::market_account_id(&s.market);
        let legs=[PaymentLeg{id:&batch,from:&payer,to:&seller,amount:s.price,kind:"goods",reference:&s.center}];
        let ledger=&mut self.ledger;
        let price=quote.unit_centimes;
        self.macro_economy.sell_existing_stock(&unit,&s.market,quote,price,|_|
            ledger.with_market_seller(&s.market,|l|l.batch_payment(&batch,&legs,s.minute,&BTreeMap::new())))?;
        self.character_actions.visits.get_mut(id).unwrap().sheet=Some(s);
        Ok(())
    }

    pub(super) fn guest_text(&self,id:&str,close:i64)->Option<(&str,Language)>{
        let v=self.character_actions.visits.get(id)?;
        let s=v.sheet.as_ref()?;
        let (from,_)=self.visitor_languages(id,close-1)?;
        (s.minute/MINUTES_PER_DAY==close/MINUTES_PER_DAY-1 && v.signed_until()<=close-3*60
            && !self.ledger.disputed(&v.key(id,s))).then_some((&v.author,from))
    }

    pub(super) fn close_guest_terms(&mut self,now:i64){
        self.character_actions.visits.retain(|_,v|now-v.host_issue<ISSUE_INTERVAL && now-v.edition<ISSUE_INTERVAL);
    }

    pub(super) fn guest_receipts(&self)->impl Iterator<Item=String>+'_{
        self.character_actions.visits.iter().flat_map(|(id,v)|[v.fare(),v.original()].into_iter()
            .chain(v.sheet.iter().map(move|s|v.key(id,s))))
    }

    pub(super) fn validate_visits(&self)->io::Result<()>{
        let bad=||invalid("无效作者到访、原刊或译页");
        let now=self.clock.snapshot().total_minutes;
        let mut seen=std::collections::BTreeSet::new();
        for (id,v) in &self.character_actions.visits{
            let r=self.character_actions.readings.get(id).ok_or_else(bad)?;
            let src=self.character_actions.publications.get(&v.source).ok_or_else(bad)?;
            let dest=self.character_actions.publications.get(&v.host_publication).ok_or_else(bad)?;
            let a=self.ledger.default_account(&v.author).ok_or_else(bad)?;
            let fare=self.ledger.payment(&v.fare()).ok_or_else(bad)?;
            if !seen.insert(v.ticket) || src.editor!=v.author || src.place==dest.place
                || v.host_issue!=r.minute || v.host_publication!=r.publication || !r.room || r.teaching.is_none()
                || v.edition<0 || v.edition>fare.minute || fare.minute>=v.arrival || v.arrival>now || !r.live(v.arrival)
                || v.arrival-v.edition>=ISSUE_INTERVAL || fare.amount<=0 || self.ledger.payment(&format!("transport:refund:{}",v.ticket)).is_some()
                || !self.ledger.has_payment(&v.fare(),a.account_id,TRANSPORT_ACCOUNT,fare.amount,"transport_fare",&format!("transport:{}",v.ticket))
                || !self.ledger.has_purchase(&v.author,&format!("character-press:{}:{}",v.source,v.edition))
                || self.ledger.payment_minute(&v.original())!=Some(v.edition){return Err(bad());}
            if let Some(s)=&v.sheet{
                let key=v.key(id,s);
                if s.minute<v.arrival || s.minute>now || s.minute%MINUTES_PER_DAY+240>MINUTES_PER_DAY || s.price<=0
                    || self.ledger.payment_minute(&key)!=Some(s.minute)
                    || !self.ledger.has_payment(&key,a.account_id,&Ledger::market_account_id(&s.market),s.price,"goods",&s.center)
                    || self.character_action_records().any(|a|a.actor==v.author && a.start_minute<s.minute+60
                        && a.completed_minute.unwrap_or(a.end_minute)>s.minute){return Err(bad());}
            }
        }
        Ok(())
    }
}
