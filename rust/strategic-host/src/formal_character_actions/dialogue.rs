//! A spoken insert for the original short, not for the news item.
//! Neither the silent booking nor an editor's consent supplies a voice.
use super::*;
use crate::transport::{operations::Traffic,TransportMode};
use std::collections::BTreeSet;
use wwo_character_core::Language;
const SOUND:&str="sound_film";
const BUDGET:&str="film_voice";
const LINE:&str="车票夹在失物里。我把票还了，今晚怎么回家？";

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Cast{
    speaker:String, language:Language, signed:i64,
}
impl Cast{
    fn key(&self,id:&str)->String{format!("dub:{id}:{}:{:?}:{}",self.speaker,self.language,self.signed)}
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Voice{
    actor:Cast,day:i64,trip:Option<Case>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Case{
    ticket:u64,film:u64,arrival:i64,fare:i64,closed:bool,heard:Option<BTreeSet<String>>,
}
impl Case{
    fn order(&self,id:&str,v:&Voice,d:&dispatch::Dispatch)->String{
        format!("dialogue:{}:{}:{}:{}:{}:{}:{}",v.actor.key(id),v.day,d.host,self.ticket,self.film,d.sent,self.arrival)
    }
    fn receipt(&self)->String{format!("transport:fare:{}",self.ticket)}
}
impl Reel{
    pub(super) fn original_voice_ready(&self,sent:i64)->bool{
        self.voice.as_ref().is_some_and(|v|v.day<sent/MINUTES_PER_DAY)
    }
}
impl InitialWorld{
    fn willing_cast(&self,id:&str,at:i64)->Vec<Cast>{
        let Some(x)=self.character_actions.reels.get(id) else{return vec![]};
        let Some(original)=self.character.system.language(&x.operator) else{return vec![]};
        let mut rows=Vec::new();
        let speakers=self.audience_for(id,&x.operator,&x.home).into_iter()
            .chain((x.operator!=self.player || self.require_coordinator(id,&self.player).is_ok()).then(||x.operator.clone()));
        for speaker in speakers{
            if speaker==self.player && x.operator!=self.player{continue;}
            // A member only volunteers after attending the local reading circle.
            if speaker!=x.operator && !self.reading_at(id,at).and_then(|(r,p)|self.seated_readers(id,r,p))
                .is_some_and(|group|group.contains(&speaker.as_str())){continue;}
            if self.current_place(&speaker)!=Some(x.home.as_str()) || !self.personal_signature_available(&speaker)
                || self.character_action_busy(&speaker) || self.on_union_strike(&speaker)
                || !self.person_age_years(&speaker).is_ok_and(|a|a>=18){continue;}
            let Ok(lit)=self.character.system.literacy(&speaker) else{continue};
            if !lit.can_read(original) || !lit.can_listen(original) || !lit.can_speak(original){continue;}
            for language in lit.readable_languages().filter(|&l|lit.can_speak(l) && lit.can_listen(l)){
                rows.push(Cast{speaker:speaker.clone(),language,signed:at});
            }
        }
        rows
    }
    fn voice_target(&self,id:&str,host:&str,language:Language,at:i64)->usize{
        let Some((who,place))=self.projection_partner(id,host,at) else{return 0};
        if !self.disc_ready(host,false,at/MINUTES_PER_DAY) || !self.potential_disc_route(id,host)
            || self.approved_member_target(host,BUDGET).is_none(){return 0;}
        self.audience_for(host,&who,&place).into_iter()
            .filter(|p|self.character.system.literacy(p).is_ok_and(|l|l.can_listen(language))).count()
    }
    fn voice_candidates(&self,id:&str,at:i64)->Vec<Cast>{
        let Some(x)=self.character_actions.reels.get(id) else{return vec![]};
        if !x.funded || x.shows.len()!=1 || x.trip.is_some() || x.dispatch.is_some() || x.voice.is_some() || !x.paid(id,self)
            || !self.technology_known_by(id,TOPIC,at/MINUTES_PER_DAY)
            || !self.technology_known_by(id,"electrical_recording",at/MINUTES_PER_DAY)
            || !self.disc_ready(id,true,at/MINUTES_PER_DAY) || self.exchange_cap(id).is_none_or(|v|v<=0)
            || self.approved_member_target(id,BUDGET).is_none()
            || !self.operator_here(id,&x.operator,&x.home) || self.active_coordinator(id)!=Some(&*x.operator){return vec![];}
        let mut choices=self.willing_cast(id,at).into_iter().filter_map(|c|{
            let n=self.character_actions.reels.keys().map(|h|self.voice_target(id,h,c.language,at)).max()?;
            (n>0).then_some((std::cmp::Reverse(n),c))
        }).collect::<Vec<_>>();
        choices.sort_by_key(|a|a.0);
        choices.into_iter().map(|a|a.1).collect()
    }
    pub(in crate::formal_bootstrap) fn sound_study_site(&self,id:&str)->bool{
        // The original and its paid workshop record survive subsequent releases.
        // Local rehearsal needs no distributor, freight slot or foreign audience.
        let at=self.clock.snapshot().total_minutes;
        let Some(x)=self.character_actions.reels.get(id) else{return false};
        self.clock.current_date().year>=1927 && self.disc_ready(id,true,at/MINUTES_PER_DAY) && x.funded && x.ready(at) && x.paid(id,self)
            && self.technology_known_by(id,TOPIC,at/MINUTES_PER_DAY)
            && self.technology_known_by(id,"electrical_recording",at/MINUTES_PER_DAY)
            && self.active_coordinator(id)==Some(x.operator.as_str())
            && self.operator_here(id,&x.operator,&x.home)
            && self.voice_bid(id).is_some_and(|(_,price)|price>0 && self.voice_allowance(id).is_some_and(|n|n>=price))
    }
    pub(super) fn dub_choices(&self,id:&str)->Vec<(String,String)>{
        let Some(x)=self.character_actions.reels.get(id) else{return vec![]};
        if self.require_coordinator(id,&self.player).is_err(){return vec![];}
        if let Some(v)=&x.voice{
            let at=self.clock.snapshot().total_minutes;
            if x.operator!=self.player || v.trip.is_some() || x.shows.len()!=1 || x.dispatch.is_some() || x.trip.is_some()
                || x.booked.is_some() || !x.catalogue.is_empty() || x.news.is_some() || !x.paid(id,self)
                || !self.operator_here(id,&x.operator,&x.home) || !self.dialogue_shift(id,v.day,true,true)
                || self.voice_allowance(id).is_none_or(|n|n<=0){return vec![];}
            let Some(cap)=self.exchange_cap(id) else{return vec![]};
            return self.character_actions.reels.keys().filter(|h|self.synchronizer(h,at/MINUTES_PER_DAY,true)
                && self.voice_target(id,h,v.actor.language,at)>0).map(|h|
                (format!("dub:send:{id}:{h}:{cap}:{at}"),format!("授权原卷寄往 {h}、到货后申请一场 · 片运与包场各限{cap}分，另按对白专款托盘，失配默映"))).collect();
        }
        if let Some(c)=&x.cast{return vec![(format!("withdraw:{}",c.key(id)),"撤回对白选角，既付工料不退".into())];}
        let at=self.clock.snapshot().total_minutes;
        if !self.technology_known_by(id,SOUND,at/MINUTES_PER_DAY){return vec![];}
        self.voice_candidates(id,at).into_iter().map(|c|(c.key(id),format!("选择 {:?} 版 · {} 自愿配音一小时 · 「{LINE}」· 七日内有空班才录，另付双坯、用电及一次实运，原默片不等盘",c.language,c.speaker))).collect()
    }
    pub(super) fn sign_dub(&mut self,id:&str,key:&str)->io::Result<String>{
        if !self.dub_choices(id).iter().any(|(k,_)|k==key){return Err(invalid("配音人或本期授权已变"));}
        if key.starts_with("dub:send:"){
            let at=self.clock.snapshot().total_minutes;
            let cap=self.exchange_cap(id).ok_or_else(||invalid("本期无发行额度"))?;
            let host=self.character_actions.reels.keys().find(|h|format!("dub:send:{id}:{h}:{cap}:{at}")==key)
                .cloned().ok_or_else(||invalid("原接映方已变"))?;
            self.send_print_to(id,at,cap,Some(&host));
            if self.character_actions.reels[id].dispatch.is_none(){return Err(invalid("运力或费用不足，未寄片"));}
            return Ok("已托运原片，配音盘以另付货票为准".into());
        }
        let c=if key.starts_with("withdraw:"){None}else{
            self.voice_candidates(id,self.clock.snapshot().total_minutes).into_iter().find(|c|c.key(id)==key)
        };
        self.character_actions.reels.get_mut(id).unwrap().cast=c;
        Ok("已更新对白委托，未改变原场次".into())
    }
    fn chosen_voice(&self,id:&str,at:i64)->Option<Cast>{
        let x=self.character_actions.reels.get(id)?;
        if !self.technology_known_by(id,SOUND,at/MINUTES_PER_DAY-1){return None;}
        let mut choices=self.voice_candidates(id,at).into_iter();
        if let Some(c)=&x.cast{
            return (x.operator==self.player && at>=c.signed && at-c.signed<ISSUE_INTERVAL && choices.any(|a|a.speaker==c.speaker && a.language==c.language)).then(||c.clone());
        }
        if self.player_directs(id) || x.operator==self.player{return None;}
        choices.find(|c|c.speaker!=self.player)
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn voice_interest(&self,id:&str,writer:bool)->bool{
        if self.clock.current_date().year<1927 || !self.disc_ready(id,writer,self.clock.current_day()){return false;}
        let Some(x)=self.character_actions.reels.get(id) else{return false};
        if !x.funded || !x.ready(self.clock.snapshot().total_minutes) || !x.paid(id,self)
            || self.exchange_cap(id).is_none_or(|n|n<=0){return false;}
        let at=self.clock.snapshot().total_minutes;
        if writer{
            return self.active_coordinator(id)==Some(x.operator.as_str())
                && self.operator_here(id,&x.operator,&x.home)
                && !self.willing_cast(id,at).is_empty();
        }
        self.character_actions.reels.keys().any(|peer|{
            let (producer,room)=if writer{(id,peer.as_str())}else{(peer.as_str(),id)};
            self.technology_known_by(producer,"electrical_recording",at/MINUTES_PER_DAY)
                && self.disc_ready(producer,true,at/MINUTES_PER_DAY) && self.disc_ready(room,false,at/MINUTES_PER_DAY)
                && self.projection_partner(producer,room,at).is_some() && self.potential_disc_route(producer,room)
                && !self.willing_cast(producer,at).is_empty()
        })
    }
    pub(in crate::formal_bootstrap) fn voice_due(&self,id:&str,day:i64)->bool{
        self.chosen_voice(id,day*MINUTES_PER_DAY).is_some()
    }
    pub(in crate::formal_bootstrap) fn dialogue_ticket_due(&self,host:&str,day:i64)->Option<u64>{
        self.character_actions.reels.values().find_map(|x|{
            let o=x.booked.as_ref()?;
            let t=x.voice.as_ref()?.trip.as_ref()?;
            (o.host==host && o.signed/MINUTES_PER_DAY==day && !t.closed && t.arrival<=day*MINUTES_PER_DAY
                && x.dispatch.as_ref().is_some_and(|d|d.ticket==t.film && !d.closed())
                && self.transport.completed(t.ticket)==Some(o.place.as_str()) && !self.ledger.disputed(&t.receipt()) && self.disc_watch_day(host,t.ticket).is_none()).then_some(t.ticket)
        })
    }
    pub(in crate::formal_bootstrap) fn dialogue_origin(&self,host:&str,ticket:u64,day:i64)->bool{
        self.character_actions.reels.values().any(|x|x.voice.as_ref().and_then(|v|v.trip.as_ref()).is_some_and(|t|
            t.ticket==ticket && t.arrival<=day*MINUTES_PER_DAY && x.editions().any(|ed|ed.dispatch.is_some_and(|d|
                d.ticket==t.film && d.host==host && day*MINUTES_PER_DAY>=d.arrival && day*MINUTES_PER_DAY<d.sent+ISSUE_INTERVAL))))
    }
    pub(super) fn finish_dialogue(&mut self,minute:i64,worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,
        plan:&mut Evening,lesson:bool){
        let day=minute/MINUTES_PER_DAY-1;
        for id in self.voice_benches(day){
            let Some(actor)=self.chosen_voice(&id,day*MINUTES_PER_DAY) else{continue};
            if !self.free_press_shift(&actor.speaker,minute,worked,actions,&plan.occupied,lesson)
                || actor.speaker==self.player && self.commute_base().is_some(){continue;}
            plan.occupied.insert(actor.speaker.clone(),HOUR);
            let x=self.character_actions.reels.get_mut(&id).unwrap();
            x.cast=None;
            x.voice=Some(Voice{actor,day,trip:None});
        }
        for x in self.character_actions.reels.values_mut(){
            if x.cast.as_ref().is_some_and(|c|minute-c.signed>=ISSUE_INTERVAL){x.cast=None;}
        }
        let closed=self.character_actions.reels.iter().filter_map(|(id,x)|{
            let t=x.voice.as_ref()?.trip.as_ref()?;
            (!t.closed && (x.shows.len()>1 || x.dispatch.as_ref().is_none_or(|d|d.closed() || minute-d.sent>=ISSUE_INTERVAL)))
                .then(||(id.clone(),t.ticket))
        }).collect::<Vec<_>>();
        for (id,ticket) in closed{
            self.transport.finish(ticket);
            self.character_actions.reels.get_mut(&id).unwrap().voice.as_mut().unwrap().trip.as_mut().unwrap().closed=true;
        }
    }
    // The print already owns its reservation. Never release it if the
    // separate sound case fails to book or exhausts its own allowance.
    pub(super) fn send_dialogue(&mut self,id:&str){
        let x=&self.character_actions.reels[id];
        let (Some(v),Some(d))=(&x.voice,&x.dispatch) else{return};
        if v.trip.is_some() || self.voice_target(id,&d.host,v.actor.language,d.sent)==0
            || !self.dialogue_shift(id,v.day,true,true) || !self.synchronizer(&d.host,d.sent/MINUTES_PER_DAY,true){return;}
        let Some(plan)=self.transport.quote_land_copy(&x.home,&d.place,d.sent,d.sent+ISSUE_INTERVAL) else{return};
        let arrival=plan.arrival_minute();
        let fare=plan.fare_centimes();
        let Some(cap)=self.voice_allowance(id) else{return};
        let Some(fund)=self.organization_fund(id).map(|f|f.account_id.to_owned()) else{return};
        if fare<=0 || fare>cap || arrival<=d.sent || arrival>d.arrival || plan.departure_minute()!=d.sent{return;}
        let Ok(ticket)=self.transport.reserve_freight(plan) else{return};
        let t=Case{ticket,film:d.ticket,arrival,fare,closed:false,heard:None};
        let order=t.order(id,v,d);
        let key=t.receipt();
        let reference=format!("transport:{ticket}");
        let leg=PaymentLeg{id:&key,from:&fund,to:TRANSPORT_ACCOUNT,amount:fare,kind:"transport_fare",reference:&reference};
        if self.ledger.has_payment_batch(&order) || self.ledger.batch_payment(&order,&[leg],d.sent,&BTreeMap::new()).is_err(){
            self.transport.finish(ticket);return;
        }
        self.character_actions.reels.get_mut(id).unwrap().voice.as_mut().unwrap().trip=Some(t);
    }
    pub(super) fn play_dialogue(&mut self,id:&str,o:&Order,audience:&[String]){
        let x=&self.character_actions.reels[id];
        let (Some(v),Some(d))=(&x.voice,&x.dispatch) else{return};
        let Some(t)=v.trip.as_ref() else{return};
        let day=o.signed/MINUTES_PER_DAY;
        if self.disc_watch_day(&o.host,t.ticket)!=Some(day) || t.film!=d.ticket || t.closed || t.arrival>o.signed || self.transport.completed(t.ticket)!=Some(o.place.as_str())
            || self.ledger.disputed(&t.receipt()) || !self.dialogue_shift(&o.host,day,false,true)
            || !self.dialogue_shift(id,v.day,true,true) || self.approved_member_target(id,BUDGET).is_none()
            || self.approved_member_target(&o.host,BUDGET).is_none(){return;}
        let heard=audience.iter().filter(|p|self.character.system.literacy(p).is_ok_and(|l|l.can_listen(v.actor.language)))
            .cloned().collect();
        self.character_actions.reels.get_mut(id).unwrap().voice.as_mut().unwrap().trip.as_mut().unwrap().heard=Some(heard);
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap::character_actions::reading) fn dialogue_floor(&self,host:&str)->Option<String>{
        let (r,p)=self.current_reading(host)?;
        if !r.room || !self.organization_operating(host) || p.closed || p.underground
            || self.civic_legality(host)!=Some(CivicLegality::Legal)
            || !self.reading_budgets().any(|(id,_)|id==host){return None;}
        let seats=self.seated_readers(host,r,p)?;
        if seats.len()<2{return None;}
        self.character_actions.reels.iter().find_map(|(id,x)|{
            let v=x.voice.as_ref()?;
            let t=v.trip.as_ref()?;
            let s=x.shows.get(1)?;
            let o=&s.order;
            if o.host!=host || o.issue.order()!=r.order() || o.close()/MINUTES_PER_DAY!=self.clock.current_day()
                || x.dispatch.as_ref()?.ticket!=t.film || self.ledger.disputed(&t.receipt())
                || self.ledger.disputed(&format!("{}:room",o.key(id,&x.operator)))
                || !t.heard.as_ref()?.iter().any(|a|a!=&self.player && seats.contains(&a.as_str()) && self.personal_signature_available(a)
                    && self.character.system.literacy(a).is_ok_and(|l|l.can_listen(v.actor.language))){return None;}
            Some(format!("今日读报议题 · 核对现场听到的对白「{LINE}」和默片画面。学徒为何错过末班车？本次不据刊物立场提案。"))
        })
    }
    pub(super) fn guest_voice_line(&self,x:&Reel,ed:series::Edition<'_>)->Option<String>{
        let v=x.voice.as_ref()?;
        let t=v.trip.as_ref()?;
        let heard=t.heard.as_ref()?;
        if ed.dispatch?.ticket!=t.film{return None;}
        let detail=if heard.contains(&self.player){LINE}else{"仅理解该语言的到场者听懂"};
        Some(format!("同步对白 · {:?} · {}人听懂 · {detail}",v.actor.language,heard.len()))
    }
    pub(super) fn dialogue_lines(&self,id:&str,x:&Reel)->Option<String>{
        let v=x.voice.as_ref()?;
        let state=match &v.trip{
            None=>"已刻两盘，A盘验收耗用，B盘未托运".into(),
            Some(t)=>match &t.heard{
                Some(a)=>format!("第{}号拷贝已配声，听懂{}人",t.film,a.len()),
                None if t.closed=>"未配上场次，原票照旧".to_owned(),
                None=>format!("随第{}号拷贝另付运费{}分，在途或待映",t.film,t.fare)
            }
        };
        Some(format!("{id} · {:?} 版 · {} 配音 · {state}",v.actor.language,v.actor.speaker))
    }
    pub(super) fn voice_tickets(&self,ids:&mut BTreeSet<u64>)->bool{
        self.character_actions.reels.values().filter_map(|x|x.voice.as_ref()?.trip.as_ref()).filter(|t|!t.closed)
            .all(|t|ids.insert(t.ticket) && self.transport.traffic(t.ticket)==Some(Traffic::PlayerFreight))
    }
    pub(super) fn voice_receipts(&self)->impl Iterator<Item=String>+'_{
        self.character_actions.reels.values().filter_map(|x|Some(x.voice.as_ref()?.trip.as_ref()?.receipt()))
    }
    pub(super) fn check_voice(&self,id:&str,x:&Reel,now:i64)->bool{
        if let Some(a)=&x.cast{
            if x.voice.is_some() || !x.funded || !(0..=now).contains(&a.signed)
                || self.person(&a.speaker).is_none() || !self.held_before_retirement(id,SOUND,a.signed/MINUTES_PER_DAY){return false;}
        }
        let Some(v)=&x.voice else{return true};
        if !x.funded || !(0..now/MINUTES_PER_DAY).contains(&v.day)
            || !(0..=v.day*MINUTES_PER_DAY).contains(&v.actor.signed) || v.day*MINUTES_PER_DAY-v.actor.signed>=ISSUE_INTERVAL
            || self.person(&v.actor.speaker).is_none() || !self.held_before_retirement(id,SOUND,v.day-1)
            || !self.dialogue_shift(id,v.day,true,false){return false;}
        let Some(t)=&v.trip else{return true};
        let Some(ed)=x.editions().find(|ed|ed.dispatch.is_some_and(|d|d.ticket==t.film)) else{return false};
        let Some(d)=ed.dispatch else{return false};
        let Some(fund)=self.organization_fund(id) else{return false};
        if t.ticket==d.ticket || t.fare<=0 || d.sent<(v.day+1)*MINUTES_PER_DAY || t.arrival<=d.sent || t.arrival>d.arrival
            || !self.synchronizer(&d.host,d.sent/MINUTES_PER_DAY,false) || t.closed!=d.closed()
            || self.ledger.payment_minute(&t.receipt())!=Some(d.sent) || !self.ledger.has_payment_batch(&t.order(id,v,d))
            || !self.ledger.has_payment(&t.receipt(),fund.account_id,TRANSPORT_ACCOUNT,t.fare,"transport_fare",&format!("transport:{}",t.ticket))
            || !t.closed && self.transport.plan(t.ticket).is_none_or(|p|p.load_units()!=1 || p.fare_centimes()!=t.fare
                || p.departure_minute()!=d.sent || p.arrival_minute()!=t.arrival || p.route().from!=x.home || p.route().to!=d.place
                || p.route().legs.iter().any(|l|l.prototype_only || !matches!(l.mode,TransportMode::Rail|TransportMode::Road))){return false;}
        t.heard.as_ref().is_none_or(|a|ed.show.is_some_and(|s|s.order.signed>=t.arrival
            && self.disc_watch_day(&d.host,t.ticket)==Some(s.order.signed/MINUTES_PER_DAY)
            && self.dialogue_shift(&d.host,s.order.signed/MINUTES_PER_DAY,false,false) && a.iter().all(|who|s.audience.contains(who))))
    }
    pub(super) fn voice_adoption(&self,id:&str,x:&Reel,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let Some(v)=x.voice.as_ref() else{return};
        out.installed(SOUND,v.day,x.home.as_str(),"对白双盘录制与验收");
        let Some(t)=&v.trip else{return};
        let Some(heard)=&t.heard else{return};
        if let Some(s)=x.editions().find(|ed|ed.dispatch.is_some_and(|d|d.ticket==t.film)).and_then(|ed|ed.show){
            if !heard.is_empty(){out.used(SOUND,s.order.signed/MINUTES_PER_DAY,s.order.place.as_str(),heard.len() as i64,"人听懂对白");}
        }
    }
}
