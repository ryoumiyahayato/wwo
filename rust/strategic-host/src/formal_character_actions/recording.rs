//! Recorded job talks. A locally paid edition supplies the editor and
//! the subject. A subscriber at the destination supplies a separate hall.
use super::*;
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn live_disc_source(&self,id:&str,at:i64)->bool{
        self.character_actions.readings.keys().any(|room|{
            let Some((r,p))=self.reading_at(room,at) else{return false};
            p.organization==id && r.room && self.news_editor(p) && self.current_place(&p.editor)==Some(p.place.as_str())
                && self.paid_study_sample(room,r.minute,r.tickets())
                && self.work_opening.entry_jobs_at(&p.place).any(|j|self.work.vacancies(j)>0
                    && !self.enterprises.stopped.contains(&j.employer)
                    && self.work.knows_job(&self.work_opening,&p.editor,j,at/MINUTES_PER_DAY)
                    && (p.editor!=self.player || self.can_access_player_job(&j.id)))
        })
    }
    pub(in crate::formal_bootstrap) fn disc_candidates(&self,at:i64)->BTreeMap<(String,bool),String>{
        let mut sites=BTreeMap::new();
        for room in self.character_actions.readings.keys(){
            let Some((r,p))=self.reading_at(room,at) else{continue};
            if !r.room || r.pool.is_none() || r.tickets().iter().any(|k|self.ledger.disputed(k))
                || !self.news_editor(p) || !self.organization_operating(room)
                || self.civic_legality(room)!=Some(CivicLegality::Legal)
                || !self.reading_budgets().any(|(id,_)|id==room)
                || self.active_coordinator(room).is_none_or(|c|self.current_place(c)!=Some(p.place.as_str())
                    || self.require_coordinator(room,c).is_err()){continue;}
            let Some(unit)=self.market_unit_at(&p.place) else{continue};
            let center=self.stock_center(unit,&p.place);
            sites.insert((room.clone(),false),center.clone());
            if self.organization(&p.organization).is_some_and(|o|o.kind.is_civic() && o.place==p.place)
                && self.organization_operating(&p.organization)
                && self.character.system.language(&p.editor).is_some_and(|l|
                    self.character.system.literacy(&p.editor).is_ok_and(|a|a.can_speak(l)))
                && self.personal_signature_available(&p.editor)
                && self.current_place(&p.editor)==Some(p.place.as_str())
                && self.paid_study_sample(room,r.minute,r.tickets()){
                sites.insert((p.organization.clone(),true),center);
            }
        }
        sites
    }
}

use crate::formal_ledger::{PaymentLeg,TRANSPORT_ACCOUNT};
use crate::transport::{operations::Traffic,TransportMode};

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Records{
    consent:BTreeMap<String,Script>,
    masters:BTreeMap<String,Master>,
}
impl Records{
    pub(super) fn empty(&self)->bool{self.masters.is_empty() && self.consent.is_empty()}
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Master{
    speech:Script,source:Reading,day:i64,pair:i64,
    trip:Option<Delivery>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery{
    host:String,place:String,ticket:u64,fare:i64,sent:i64,arrival:i64,closed:bool,
    played:Option<(i64,Reading,BTreeSet<String>)>,
}
impl Delivery{
    fn bill(&self,id:&str,m:&Master)->String{
        format!("disc:{id}:{}:B:{}:{}:{}:{}:{}:{}:{}",m.pair,m.day,m.speech.key(),self.host,self.place,self.ticket,self.sent,self.arrival)
    }
    fn fare_id(&self)->String{format!("transport:fare:{}",self.ticket)}
}
const RECORD:&str="electrical_recording";

impl InitialWorld{
    fn recording_script(&self,id:&str,at:i64,signed:bool)->Option<Script>{
        let day=at/MINUTES_PER_DAY;
        let radio=&self.character_actions.radio;
        if radio.discs.masters.contains_key(id) || self.disc_pair_day(id)? >= day
            || !self.technology_known_by(id,RECORD,day-1) || self.disc_route_allowance(id)?<=0{return None;}
        for room in self.character_actions.readings.keys(){
            let Some((r,p))=self.reading_at(room,at) else{continue};
            if p.organization!=id || !r.room || !self.news_editor(p) || !self.personal_signature_available(&p.editor)
                || !r.live((day+2)*MINUTES_PER_DAY-1) || r.tickets().iter().any(|k|self.ledger.disputed(k))
                || self.current_place(&p.editor)!=Some(p.place.as_str()) || radio.permits.contains_key(&p.action_id)
                || self.character.system.language(&p.editor).is_none_or(|l|!self.character.system.literacy(&p.editor).is_ok_and(|a|a.can_speak(l))){continue;}
            for j in self.work_opening.entry_jobs_at(&p.place){
                if self.work.vacancies(j)==0 || self.enterprises.stopped.contains(&j.employer)
                    || !self.work.knows_job(&self.work_opening,&p.editor,j,day)
                    || p.editor==self.player && !self.can_access_player_job(&j.id){continue;}
                let s=Script{press:p.action_id,room:room.clone(),editor:p.editor.clone(),issue:r.minute,
                    job:j.id.clone(),center:self.stock_center(self.market_unit_at(&p.place)?,&p.place)};
                if signed && (radio.discs.consent.contains_key(id) || p.editor==self.player || self.player_directs(id))
                    && radio.discs.consent.get(id)!=Some(&s){continue;}
                if self.character_actions.readings.keys().any(|host|self.disc_route(id,&s,host,(day+1)*MINUTES_PER_DAY).is_some()){return Some(s);}
            }
        }
        None
    }
    fn disc_route(&self,id:&str,s:&Script,host:&str,at:i64)->Option<(String,crate::transport::operations::Plan)>{
        let (r,p)=self.reading_at(host,at-1)?;
        let original=self.character_actions.publications.get(&s.press)?;
        let day=at/MINUTES_PER_DAY;
        if self.approved_member_target(host,"disc_hall").is_none() || !self.organization_operating(host)
            || self.active_coordinator(host).is_none_or(|a|self.current_place(a)!=Some(p.place.as_str()) || self.require_coordinator(host,a).is_err())
            || host==id || !r.room || self.local_room_only(host,r.minute/MINUTES_PER_DAY) || r.tickets().iter().any(|k|self.ledger.disputed(k))
            || !self.disc_ready(host,false,day-1)
            || self.market_center_at(&p.place)?==s.center || self.hearing_group(s,host,&p.place,day-1).is_empty(){return None;}
        let plan=self.transport.quote_land_copy(&original.place,&p.place,at,s.issue+ISSUE_INTERVAL)?;
        let end=(plan.arrival_minute()/MINUTES_PER_DAY+2)*MINUTES_PER_DAY-1;
        (plan.departure_minute()==at && plan.arrival_minute()>at && plan.fare_centimes()>0
            && plan.fare_centimes()<=self.disc_route_allowance(id)? && r.live(end) && end<s.issue+ISSUE_INTERVAL
            && plan.route().from==original.place && plan.route().to==p.place && plan.route().legs.iter().all(|l|!l.prototype_only))
            .then(||(p.place.clone(),plan))
    }
    pub(super) fn recording_menu(&self,id:&str)->Option<(String,String)>{
        if let Some(s)=self.character_actions.radio.discs.consent.get(id).filter(|s|s.editor==self.player){
            return Some((format!("air:uncut:{}",s.key()),"撤回本期录制授权，不退已付班费".into()));
        }
        let s=self.recording_script(id,self.clock.snapshot().total_minutes,false)?;
        (s.editor==self.player).then(||(format!("air:disc:{}",s.key()),format!("自愿主讲岗位 {} 一小时 · 本期第{}分钟失效，双盘验收耗A盘，B盘限异地一次，余款内另付运费",s.job,s.issue+ISSUE_INTERVAL)))
    }
    pub(super) fn sign_recording(&mut self,id:&str,key:&str)->io::Result<()>{
        if key.starts_with("air:uncut:"){self.character_actions.radio.discs.consent.remove(id);}
        else{
            let s=self.recording_script(id,self.clock.snapshot().total_minutes,false).ok_or_else(||invalid("本期演讲已失效"))?;
            self.character_actions.radio.discs.consent.insert(id.into(),s);
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn disc_speech_due(&self,id:&str,day:i64)->bool{
        self.recording_script(id,day*MINUTES_PER_DAY,true).is_some()
    }
    fn arrived_disc(&self,m:&Master,t:&Delivery,at:i64)->bool{
        !t.closed && t.arrival<=at && self.transport.completed(t.ticket)==Some(t.place.as_str())
            && !self.ledger.disputed(&t.fare_id()) && m.source.live(at)
            && m.source.tickets().iter().all(|k|!self.ledger.disputed(k))
            && self.reading_at(&t.host,at).is_some_and(|(r,p)|p.place==t.place && r.room && r.tickets().iter().all(|k|!self.ledger.disputed(k)))
    }
    pub(in crate::formal_bootstrap) fn disc_delivery_due(&self,host:&str,day:i64)->Option<u64>{
        let (r,_)=self.reading_at(host,day*MINUTES_PER_DAY)?;
        if self.local_room_only(host,r.minute/MINUTES_PER_DAY) || !r.live((day+1)*MINUTES_PER_DAY-1){return None;}
        self.character_actions.radio.discs.masters.values().filter_map(|m|{
            let t=m.trip.as_ref()?;
            (t.host==host && self.disc_watch_day(host,t.ticket).is_none()
                && self.arrived_disc(m,t,day*MINUTES_PER_DAY) && m.source.live((day+1)*MINUTES_PER_DAY-1)
                && !self.hearing_group(&m.speech,host,&t.place,day).is_empty()).then_some((t.arrival,t.ticket))
        }).min().map(|(_,ticket)|ticket)
    }
    pub(in crate::formal_bootstrap) fn disc_bill_origin(&self,host:&str,ticket:u64,day:i64)->bool{
        self.character_actions.radio.discs.masters.values().any(|m|m.trip.as_ref().is_some_and(|t|
            t.ticket==ticket && t.host==host && t.arrival<=day*MINUTES_PER_DAY && m.source.live((day+1)*MINUTES_PER_DAY-1)))
    }
}

impl InitialWorld{
    fn send_master(&mut self,id:&str,at:i64){
        let m=&self.character_actions.radio.discs.masters[id];
        if m.trip.is_some() || !m.source.live(at) || self.disc_watch(id,true,m.day,true).is_none()
            || m.source.tickets().iter().any(|k|self.ledger.disputed(k)){return;}
        let Some(payer)=self.organization_fund(id).map(|a|a.account_id.to_owned()) else{return};
        for host in self.character_actions.readings.keys(){
            let Some((place,plan))=self.disc_route(id,&m.speech,host,at) else{continue};
            let arrival=plan.arrival_minute();
            let fare=plan.fare_centimes();
            let Ok(ticket)=self.transport.reserve_freight(plan) else{continue};
            let t=Delivery{host:host.clone(),place,ticket,fare,sent:at,arrival,closed:false,played:None};
            let key=t.fare_id();
            let bill=t.bill(id,m);
            let reference=format!("transport:{ticket}");
            let leg=PaymentLeg{id:&key,from:&payer,to:TRANSPORT_ACCOUNT,amount:fare,kind:"transport_fare",reference:&reference};
            if self.ledger.has_payment_batch(&bill) || self.ledger.batch_payment(&bill,&[leg],at,&BTreeMap::new()).is_err(){
                self.transport.finish(ticket);continue;
            }
            self.character_actions.radio.discs.masters.get_mut(id).unwrap().trip=Some(t);
            break;
        }
    }
    pub(in crate::formal_bootstrap) fn close_recordings(&mut self,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,plan:&mut super::super::evening::Evening,lesson:bool){
        let day=minute/MINUTES_PER_DAY-1;
        self.character_actions.radio.discs.consent.retain(|_,s|minute<s.issue+ISSUE_INTERVAL);
        for id in self.disc_writers(day){
            let Some(s)=self.recording_script(&id,minute-1,true) else{continue};
            if self.disc_watch(&id,true,day,true)!=Some(s.center.as_str())
                || s.editor==self.player && self.commute_base().is_some()
                || !self.free_press_shift(&s.editor,minute,worked,actions,&plan.occupied,lesson){continue;}
            let Some(pair)=self.disc_pair_day(&id) else{continue};
            let source=self.character_actions.readings[&s.room].clone();
            plan.occupied.insert(s.editor.clone(),60);
            let discs=&mut self.character_actions.radio.discs;
            discs.consent.remove(&id);
            discs.masters.insert(id,Master{source,speech:s,day,pair,trip:None});
        }
        let ids=self.character_actions.radio.discs.masters.iter().filter_map(|(id,m)|
            (m.trip.as_ref().is_some_and(|t|!t.closed) || m.trip.is_none() && m.source.live(minute)).then(||id.clone())).collect::<Vec<_>>();
        for id in ids{
            let m=&self.character_actions.radio.discs.masters[&id];
            let Some(t)=&m.trip else{self.send_master(&id,minute);continue};
            let mut played=None;
            if self.disc_watch_day(&t.host,t.ticket)==Some(day) && self.arrived_disc(m,t,minute-1) && self.disc_watch(&id,true,m.day,true).is_some()
                && self.disc_watch(&t.host,false,day,true).is_some_and(|c|self.market_center_at(&t.place).as_deref()==Some(c))
                && self.room_listening(&t.host,day)==0 && !plan.local_classes.contains_key(&t.host)
                && !plan.sites.get(&t.host).is_some_and(|(_,_,_,c,n)|*n!=[0;2] || c.iter().any(|v|*v>0)){
                let r=&self.character_actions.readings[&t.host];
                if !self.gallery_attended(&t.host,r.minute,day+1) && !self.local_room_only(&t.host,r.minute/MINUTES_PER_DAY)
                    && !plan.oral.iter().any(|g|g.4==r.publication){
                    let people=self.hearing_group(&m.speech,&t.host,&t.place,day).into_iter()
                        .filter(|p|self.free_press_shift(p,minute,worked,actions,&plan.occupied,lesson))
                        .take(r.copies as usize).collect::<BTreeSet<_>>();
                    if let Some(j)=self.work_opening.entry_job(&m.speech.job).filter(|_|!people.is_empty()){
                        for who in &people{self.work.receive_job_notice(who,j);plan.occupied.insert(who.clone(),60);}
                        played=Some((day,r.clone(),people));
                    }
                }
            }
            if played.is_some() || !m.source.live(minute){
                self.transport.finish(t.ticket);
                let d=self.character_actions.radio.discs.masters.get_mut(&id).unwrap().trip.as_mut().unwrap();
                d.played=played;
                d.closed=true;
            }
        }
    }
    pub(super) fn heard_disc(&self,id:&str,day:i64)->usize{
        self.character_actions.radio.discs.masters.values().filter_map(|m|m.trip.as_ref()
            .filter(|t|t.host==id)?.played.as_ref().filter(|a|a.0==day).map(|a|a.2.len())).sum()
    }
    pub(in crate::formal_bootstrap::character_actions::reading) fn disc_tickets(&self,ids:&mut BTreeSet<u64>)->bool{
        self.character_actions.radio.discs.masters.values().filter_map(|m|m.trip.as_ref()).filter(|t|!t.closed)
            .all(|t|ids.insert(t.ticket) && self.transport.traffic(t.ticket)==Some(Traffic::PlayerFreight))
    }
    pub(super) fn recording_receipts(&self)->impl Iterator<Item=String>+'_{
        self.character_actions.radio.discs.masters.values().flat_map(|m|m.source.tickets().into_iter()
            .chain(m.trip.iter().map(Delivery::fare_id)).chain(m.trip.iter().filter_map(|t|t.played.as_ref()).flat_map(|a|a.1.tickets())))
    }
}

impl InitialWorld{
    pub(super) fn validate_recordings(&self)->io::Result<()>{
        let radio=&self.character_actions.radio;
        let bad=||invalid("录音原刊、双坯、运单或放盘实到记录不符");
        let now=self.clock.snapshot().total_minutes;
        let mut occupied=BTreeSet::new();
        let mut tickets=BTreeSet::new();
        for (id,s) in &radio.discs.consent{
            if radio.discs.masters.contains_key(id) || !(0..=now).contains(&s.issue) || now-s.issue>=ISSUE_INTERVAL
                || self.character_actions.publications.get(&s.press).is_none_or(|p|p.organization!=*id || p.editor!=s.editor)
                || self.work_opening.entry_job(&s.job).is_none(){return Err(bad());}
        }
        for (id,m) in &radio.discs.masters{
            let s=&m.speech;
            let p=self.historical_sale(&s.room,&m.source).ok_or_else(bad)?;
            if !(0..self.clock.current_day()).contains(&m.day) || m.pair>=m.day || self.disc_pair_day(id)!=Some(m.pair)
                || self.disc_watch(id,true,m.day,false)!=Some(s.center.as_str())
                || !self.held_before_retirement(id,RECORD,m.day-1) || p.organization!=*id || p.editor!=s.editor
                || p.action_id!=s.press || m.source.minute!=s.issue || !m.source.room || !m.source.live((m.day+1)*MINUTES_PER_DAY-1)
                || !occupied.insert((m.day,&s.editor)) || self.work_opening.entry_job(&s.job).is_none_or(|j|j.place!=p.place){return Err(bad());}
            let Some(t)=&m.trip else{continue};
            let payer=self.organization_fund(id).ok_or_else(bad)?.account_id;
            let key=t.fare_id();
            if t.host==*id || t.place==p.place || !tickets.insert(t.ticket) || t.fare<=0
                || t.sent<(m.day+1)*MINUTES_PER_DAY || t.sent>now || t.arrival<=t.sent || !m.source.live(t.arrival)
                || !self.ledger.has_payment_batch(&t.bill(id,m)) || self.ledger.payment_minute(&key)!=Some(t.sent)
                || !self.ledger.has_payment(&key,payer,TRANSPORT_ACCOUNT,t.fare,"transport_fare",&format!("transport:{}",t.ticket))
                || !self.disc_ready_on(&t.host,t.sent/MINUTES_PER_DAY)
                || t.closed!=(t.played.is_some() || !m.source.live(now/MINUTES_PER_DAY*MINUTES_PER_DAY))
                || !t.closed && self.transport.plan(t.ticket).is_none_or(|a|a.load_units()!=1 || a.fare_centimes()!=t.fare
                    || a.departure_minute()!=t.sent || a.arrival_minute()!=t.arrival || a.route().from!=p.place || a.route().to!=t.place
                    || a.route().legs.iter().any(|l|l.prototype_only || !matches!(l.mode,TransportMode::Rail|TransportMode::Road))){return Err(bad());}
            if let Some((day,r,seats))=&t.played{
                if !(0..self.clock.current_day()).contains(day) || day*MINUTES_PER_DAY<t.arrival
                    || !r.room || !r.live((day+1)*MINUTES_PER_DAY-1) || !m.source.live((day+1)*MINUTES_PER_DAY-1)
                    || self.historical_sale(&t.host,r).is_none_or(|h|h.place!=t.place)
                    || self.disc_watch_day(&t.host,t.ticket)!=Some(*day)
                    || self.disc_watch(&t.host,false,*day,false).is_none_or(|c|c==s.center)
                    || seats.is_empty() || seats.len() as i64>r.copies
                    || seats.iter().any(|w|w==&s.editor || self.person(w).is_none() || !occupied.insert((*day,w))){return Err(bad());}
            }
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap::character_actions::reading) fn recording_lines(&self,id:&str)->Vec<String>{
        let mut rows=self.disc_room_line(id).into_iter().collect::<Vec<_>>();
        for (owner,m) in &self.character_actions.radio.discs.masters{
            if id!=owner && !m.trip.as_ref().is_some_and(|t|t.host==id && (t.played.is_some() || self.transport.completed(t.ticket).is_some())){continue;}
            let result=match &m.trip{
                None=>"未托运".into(),
                Some(t)=>match &t.played{
                    Some((d,_,members))=>format!("第{d}日 {} 实听{}人",t.place,members.len()),
                    None if t.closed=>"已过期，未播放".into(),
                    None=>format!("运往 {} · 运费{}分 · 预计第{}分钟到",t.place,t.fare,t.arrival)
                }
            };
            rows.push(format!("{owner} · 第{}日双坯 A盘质检耗用，B盘 · {} 主讲岗位 {} · 第{}分钟失效 · {result}",m.pair,m.speech.editor,m.speech.job,m.speech.issue+ISSUE_INTERVAL));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn disc_adoption(&self,id:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(RECORD){return;}
        if let Some(m)=self.character_actions.radio.discs.masters.get(id){
            out.installed(RECORD,m.day,m.speech.center.as_str(),"双盘已刻，A盘验收耗用");
            if let Some(t)=&m.trip{
                if let Some((d,_,people))=&t.played{out.used(RECORD,*d,t.place.as_str(),people.len() as i64,"人异地听讲");}
            }
        }
    }
}

impl InitialWorld{
    // A prospective subscriber must be reachable with a complete local
    // reading day left. This quotation does not reserve the vehicle.
    pub(in crate::formal_bootstrap) fn potential_disc_route(&self,press:&str,hall:&str)->bool{
        let now=self.clock.snapshot().total_minutes.max(self.transport.migration_clock());
        let Some((r,p))=self.reading_at(hall,now) else{return false};
        let Some(origin)=self.organization(press).map(|a|a.place.as_str()) else{return false};
        if self.local_room_only(hall,r.minute/MINUTES_PER_DAY){return false;}
        self.transport.quote_land_copy(origin,&p.place,now,now+ISSUE_INTERVAL).is_some_and(|plan|
            plan.fare_centimes()>0 && plan.arrival_minute()>now && plan.arrival_minute()+2*MINUTES_PER_DAY<=now+ISSUE_INTERVAL)
    }
}
