//! One local insert, supplied in person by the maker of the exhibited sheet.
//! It reports the completed session. It never republishes a vacancy or wage.
use super::*;
use crate::formal_bootstrap::tech::Adoption;

const TOPIC:&str="illustrated_weeklies";

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Insert {
    publication:u64,
    editor:String,
    signed:i64,
    market:String,
    center:String,
    cost:i64,
    proof:bool,
}

impl Insert {
    fn batch(&self,p:&Poster,s:&Show)->String {
        format!("illustrated:{}:{}:{}:{}:{}:{}",s.payment(p),self.publication,self.editor,self.signed,self.cost,self.proof)
    }
    pub(super) fn receipt(&self,p:&Poster,s:&Show)->String {format!("{}:paper",self.batch(p,s))}
    pub(super) fn shifts<'a>(&'a self,p:&'a Poster)->[(&'a str,i64);2] {
        [(&p.signer,self.signed),(&self.editor,self.signed)]
    }
}

impl Poster {
    pub(in crate::formal_bootstrap::character_actions::reading) fn proof_day(&self)->Option<i64> {
        let s=self.show.as_ref()?;
        let i=s.insert.as_ref()?;
        (s.opened && i.proof && i.signed>=0).then_some(i.signed/MINUTES_PER_DAY+1)
    }

    pub(in crate::formal_bootstrap::character_actions::reading) fn proof_tickets(&self)->Vec<String> {
        let mut keys=self.display_receipts();
        keys.push(self.receipt());
        keys
    }

    pub(in crate::formal_bootstrap::character_actions::reading) fn proof_origin(&self,buyer:&str,r:&Reading)->bool {
        self.owner==buyer && self.show.as_ref().is_some_and(|s|s.subscription==r.tickets()[0]
            && s.issue==r.minute && s.insert.as_ref().is_some_and(|i|i.publication==r.publication))
    }
}

impl InitialWorld {
    fn illustrated_year(&self,minute:i64)->bool {
        let year=self.research_foundation().research.additions[TOPIC].available_from;
        crate::calendar::date_at_day(minute/MINUTES_PER_DAY).0>=i64::from(year)
    }

    fn insert_quote(&self,id:&str)->Option<Insert> {
        let now=self.clock.snapshot().total_minutes;
        let close=(now/MINUTES_PER_DAY+1)*MINUTES_PER_DAY;
        let place=self.player_current_place()?;
        let p=self.character_actions.panels.get(place)?;
        let s=p.show.as_ref()?;
        if p.owner!=id || p.signer!=self.player || s.insert.is_some() || !s.opened
            || now<s.close() || now+WRITE>close-3*WRITE || !p.live(close)
            || !self.illustrated_year(now) || !self.gallery_attended(id,s.issue,s.close()/MINUTES_PER_DAY)
            || self.check_leisure().is_err() || self.commute_base().is_some() {return None;}
        let r=self.gallery_host(p,place,now)?;
        let press=self.character_actions.publications.get(&r.publication)?;
        let editor=&press.editor;
        let language=self.character.system.language(editor)?;
        let &(day,issue,_,_,actual)=self.character_actions.evening_sites.get(id)?;
        if day!=now/MINUTES_PER_DAY || actual[0]==0 || issue!=s.issue || r.minute!=issue || !r.live(close)
            || !r.cheap || r.tickets()[0]!=s.subscription || press.organization==id
            || !self.news_editor(press) || self.player_directs(&press.organization)
            || self.civic_leader(&press.organization)!=Some(editor.as_str())
            || self.license_research_stopped(&press.organization) || language!=p.language
            || !self.character.system.literacy(editor).is_ok_and(|l|l.can_write(language))
            || [&p.signer,editor].iter().any(|who|!self.personal_signature_available(who)
                || !self.eligible_for_civil_work(who) || self.character_action_busy(who)
                || self.work.booking(who).is_some() || self.work.industrial.contains_key(*who)
                || self.work.dock.contains_key(*who) || self.on_union_strike(who))
        {return None;}
        let unit=self.market_unit_at(place)?;
        let market=self.macro_economy.markets().get(unit)?.id.clone();
        let center=self.stock_center(unit,place);
        let cost=self.retail_quote_at(unit,&center,"paper",PAPER).ok()?.amount_centimes;
        if cost<=0 || self.ledger.default_account(&p.signer)?.available<cost {return None;}
        let proof=!self.technology_known_by(&press.organization,TOPIC,day-1);
        Some(Insert{publication:r.publication,editor:editor.clone(),signed:now,market,center,cost,proof})
    }

    pub(in crate::formal_bootstrap) fn insert_choice(&self,id:&str)->Option<(String,String)> {
        let i=self.insert_quote(id)?;
        let p=self.character_actions.panels.get(self.player_current_place()?)?;
        let s=p.show.as_ref()?;
        let purpose=if i.proof {"试印校样，供报社研究，不作课堂增页"}
            else {"当晚图文增页，限一对在岗师生各加练一小时，缺席不补印"};
        Some((i.batch(p,s),format!("亲交闭展图稿给本期报社 #{} · {purpose} · 作者与编辑各一小时，本人另付纸款 {} 分，独家一次，不登招聘条件",i.publication,i.cost)))
    }

    pub(in crate::formal_bootstrap) fn sign_insert(&mut self,id:&str,key:&str)->io::Result<()> {
        let bad=||invalid("展版、署名、编辑、订户或纸价已变");
        let i=self.insert_quote(id).ok_or_else(bad)?;
        let place=self.player_current_place().ok_or_else(bad)?.to_owned();
        let p=&self.character_actions.panels[&place];
        let s=p.show.as_ref().ok_or_else(bad)?;
        if i.batch(p,s)!=key {return Err(bad());}
        let ticket=i.receipt(p,s);
        let unit=self.market_unit_at(&place).ok_or_else(bad)?.to_owned();
        let q=self.retail_quote_at(&unit,&i.center,"paper",PAPER)?;
        let price=q.unit_centimes;
        let account=self.ledger.default_account(&p.signer).ok_or_else(bad)?.account_id.to_owned();
        let seller=Ledger::market_account_id(&i.market);
        let leg=PaymentLeg{id:&ticket,from:&account,to:&seller,amount:i.cost,kind:"goods",reference:&i.center};
        let ledger=&mut self.ledger;
        self.macro_economy.sell_existing_stock(&unit,&i.market,q,price,|_|ledger.with_market_seller(&i.market,
            |b|b.batch_payment(key,&[leg],i.signed,&BTreeMap::new())))?;
        self.character_actions.panels.get_mut(&place).unwrap().show.as_mut().unwrap().insert=Some(i);
        Ok(())
    }

    fn insert_at<'a>(&'a self,id:&str,r:&Reading,press:&Publication,now:i64)->Option<(&'a Poster,&'a Show,&'a Insert)> {
        let p=self.character_actions.panels.get(&press.place)?;
        let s=p.show.as_ref()?;
        let i=s.insert.as_ref()?;
        (p.owner==id && s.opened && s.issue==r.minute && i.publication==r.publication
            && r.tickets()[0]==s.subscription && i.signed+WRITE<=now && p.live(now) && r.live(now)
            && self.gallery_attended(id,s.issue,s.close()/MINUTES_PER_DAY)
            && self.organization_operating(&press.organization) && !press.closed
            && self.civic_legality(&press.organization)==Some(CivicLegality::Legal)).then_some((p,s,i))
    }

    pub(in crate::formal_bootstrap) fn illustrated_site(&self,owner:&str)->bool {
        let now=self.clock.snapshot().total_minutes;
        self.organization(owner).and_then(|o|self.character_actions.panels.get(&o.place)).is_some_and(|p|{
            self.current_reading(&p.owner).is_some_and(|(r,press)|press.organization==owner
                && self.insert_at(&p.owner,r,press,now).is_some_and(|(_,_,i)|i.proof)
                && self.teaching_copies(&p.owner,r.copies)>0 && self.dues_paid_room(&p.owner,r))
        })
    }

    pub(in crate::formal_bootstrap::character_actions::reading) fn picture_pair(&self,id:&str,r:&Reading,
        press:&Publication,close:i64,teacher:&str,pupil:&str)->bool {
        let Some((p,s,i))=self.insert_at(id,r,press,close-1) else{return false};
        !i.proof && i.signed/MINUTES_PER_DAY+1==close/MINUTES_PER_DAY && i.signed+WRITE<=close-3*WRITE
            && [teacher,pupil].iter().all(|&w|w!=s.visit.guide && w!=s.visit.guest && w!=p.signer && w!=i.editor)
            && self.character.system.can_read(teacher,p.language) && !self.character.system.can_read(pupil,p.language)
            && self.written_course_language(pupil)==Some(p.language)
    }

    pub(in crate::formal_bootstrap::character_actions::reading) fn illustrated_line(&self,id:&str,r:&Reading,press:&Publication)->Option<String> {
        let (p,s,i)=self.insert_at(id,r,press,self.clock.snapshot().total_minutes)?;
        let author=self.person_profile(&p.signer).ok()?.name;
        let mode=if i.proof {"报社校样"}else{"图片周刊增页"};
        Some(format!("{mode} · {author} 供图 · {}第{}日夜校临展，原作者海报一幅，讲解一小时，现场访客一人。图中岗位仅作当日展览记录。",
            self.place_name(&press.place),s.signed/MINUTES_PER_DAY))
    }

    pub(in crate::formal_bootstrap::character_actions::reading) fn illustrated_adoption(&self,id:&str,out:&mut Adoption<'_>) {
        let Some(o)=self.organization(id) else{return};
        let Some(p)=self.character_actions.panels.get(&o.place) else{return};
        let Some((r,press))=self.current_reading(&p.owner) else{return};
        if press.organization!=id{return;}
        let Some((_,_,i))=self.insert_at(&p.owner,r,press,self.clock.snapshot().total_minutes) else{return};
        if i.proof{return;}
        let place=self.place_name(&o.place).to_string();
        out.installed(TOPIC,i.signed/MINUTES_PER_DAY,place.clone(),"现场图版已签印并交本期订户");
        if self.character_actions.evening_sites.get(&p.owner).is_some_and(|(d,m,_,n,_)|
            *d==self.clock.current_day() && *m==r.minute && n[10]>0) {
            out.used(TOPIC,self.clock.current_day(),place,1,"对在岗师生图文加课");
        }
    }

    pub(super) fn validate_insert(&self,p:&Poster,s:&Show,now:i64)->io::Result<()> {
        let Some(i)=&s.insert else{return Ok(())};
        let bad=||invalid("临展校样或图文增页凭据不符");
        let press=self.character_actions.publications.get(&i.publication).ok_or_else(bad)?;
        let from=self.ledger.default_account(&p.signer).ok_or_else(bad)?.account_id;
        let ticket=i.receipt(p,s);
        if !s.opened || !(s.close()..=now).contains(&i.signed) || !self.illustrated_year(i.signed)
            || i.signed%MINUTES_PER_DAY+4*WRITE>MINUTES_PER_DAY || !p.live(i.signed+WRITE)
            || i.editor==p.signer || i.editor!=press.editor || p.owner==press.organization || press.underground
            || !s.subscription.starts_with(&format!("organization_fund:reading_{}_{}_",i.publication,s.issue))
            || i.cost<=0 || !self.ledger.has_payment_batch(&i.batch(p,s))
            || self.ledger.payment_minute(&ticket)!=Some(i.signed)
            || !self.ledger.has_payment(&ticket,from,&Ledger::market_account_id(&i.market),i.cost,"goods",&i.center)
            || self.character_action_records().any(|a|(a.actor==p.signer || a.actor==i.editor)
                && a.start_minute<i.signed+WRITE && a.completed_minute.unwrap_or(a.end_minute)>i.signed)
            || !i.proof && !self.held_before_retirement(&press.organization,TOPIC,i.signed/MINUTES_PER_DAY-1)
        {return Err(bad());}
        Ok(())
    }
}
