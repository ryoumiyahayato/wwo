//! A government-owned portable receiver serves one paid reading room.
//! The editor contributes one voluntary hour. A tuning session does not
//! imply attendance, and knowledge of a vacancy confers no hiring right.
use super::*;
#[path="relay_room.rs"]
mod relay_room;
#[path="recording.rs"]mod recording;
#[path="tuning.rs"]
mod tuning;
use std::collections::BTreeSet;

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Script{
    room:String, press:u64, issue:i64, editor:String, job:String, center:String,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Audience{
    script:Script, day:i64, issue:Reading, listeners:BTreeSet<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    remote:Option<relay_room::Remote>,
}
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Radio{
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    seats:BTreeMap<String,tuning::Ticket>,
    #[serde(skip_serializing_if="BTreeSet::is_empty")]
    simulcast:BTreeSet<u64>,
    #[serde(skip_serializing_if="recording::Records::empty")]
    discs:recording::Records,
    permits:BTreeMap<u64,Script>,
    recent:BTreeMap<String,Audience>,
}
impl Radio{
    pub(in crate::formal_bootstrap) fn empty(&self)->bool{self.discs.empty() && self.seats.is_empty() && self.permits.is_empty() && self.recent.is_empty()}
}
impl Script{
    fn key(&self)->String{format!("air:{}:{}:{}:{}:{}:{}",self.press,self.issue,self.room,self.job,self.editor,self.center)}
}

impl InitialWorld{
    fn hearing_group(&self,s:&Script,room:&str,place:&str,day:i64)->Vec<String>{
        let Some(j)=self.work_opening.entry_job(&s.job) else{return vec![]};
        let Some(language)=self.character.system.language(&s.editor) else{return vec![]};
        if self.work.vacancies(j)==0 || self.enterprises.stopped.contains(&j.employer)
            || !self.work.knows_job(&self.work_opening,&s.editor,j,day)
            || s.editor==self.player && !self.can_access_player_job(&j.id){return vec![];}
        // The portable receiver is open to local visitors within the paid seat limit.
        let mut people=self.work_opening.automatic().chain(self.referral_members())
            .chain(std::iter::once(self.player.as_str())).chain(self.organization_members(room).into_iter().filter(|m|m.role==OrganizationRole::Member).map(|m|m.person))
            .filter_map(|p|{
            if p==self.player && !self.opted_to_listen(room,day,p) || p==s.editor || self.current_place(p)!=Some(place)
                || self.work.has_contract(p) || self.work.booking(p).is_some() || self.character_action_busy(p)
                || !self.personal_signature_available(p) || !self.person_age_years(p).is_ok_and(|a|a>=18)
                || !self.eligible_for_civil_work(p) || !self.can_take_organization_job(p,j)
                || self.work.knows_job(&self.work_opening,p,j,day){return None;}
            let l=self.character.system.literacy(p).ok()?;
            l.can_listen(language).then(||(!self.opted_to_listen(room,day,p),l.can_read(language),p.to_owned()))
        }).collect::<Vec<_>>();
        people.sort();people.dedup();
        people.into_iter().map(|(_,_,p)|p).collect()
    }
    fn air_scripts(&self,room:&str,at:i64,authorized:bool)->Option<Vec<Script>>{
        let (r,p)=self.reading_at(room,at)?;
        if !r.room || r.pool.is_none() || !self.news_editor(p) || !self.organization_operating(room)
            || self.civic_legality(room)!=Some(CivicLegality::Legal)
            || !self.reading_budgets().any(|(id,_)|id==room)
            || r.tickets().iter().any(|k|self.ledger.disputed(k))
            || !self.personal_signature_available(&p.editor)
            || !self.character.system.literacy(&p.editor).ok()?.can_speak(self.character.system.language(&p.editor)?)
            || self.character_actions.radio.recent.values().any(|a|a.script.press==p.action_id && a.script.issue==r.minute)
            {return None;}
        let host=self.active_coordinator(room)?;
        if self.current_place(host)!=Some(p.place.as_str()) || self.require_coordinator(room,host).is_err(){return None;}
        let center=self.stock_center(self.market_unit_at(&p.place)?,&p.place);
        let day=at/MINUTES_PER_DAY;
        let signed=self.character_actions.radio.permits.get(&p.action_id);
        let protected=self.local_transmitter(&center).is_some_and(|gov|
            self.public_air_since(gov,r.minute/MINUTES_PER_DAY).is_some());
        let mut scripts=Vec::new();
        for job in self.work_opening.entry_jobs_at(&p.place){
            let s=Script{room:room.into(),press:p.action_id,editor:p.editor.clone(),issue:r.minute,
                job:job.id.clone(),center:center.clone()};
            if authorized {
                if let Some(order)=signed{if order!=&s{continue;}}
                else if p.editor==self.player || self.player_directs(&p.organization){continue;}
                else if protected && (job.employer==p.organization ||
                    self.work.contract(&self.work_opening,&p.editor).is_some_and(|j|j.employer==job.employer)){continue;}
            }
            let count=self.hearing_group(&s,room,&p.place,day).len();
            if count==0{continue;}
            scripts.push((count,s));
            if !protected || authorized && signed.is_some(){break;}
        }
        if protected && authorized {scripts.sort_by_key(|(n,_)|std::cmp::Reverse(*n));}
        Some(scripts.into_iter().map(|(_,s)|s).collect())
    }
    fn air_copy(&self,room:&str,at:i64,authorized:bool)->Option<Script>{
        self.air_scripts(room,at,authorized)?.into_iter().next()
    }
    // An editor can rehearse with an actual paid local issue before a
    // vacancy or a listening group exists. This does not release any script.
    pub(in crate::formal_bootstrap) fn broadcast_pilot(&self,center:&str)->bool{
        self.character_actions.readings.keys().any(|room|{
            let Some((r,p))=self.current_reading(room) else{return false};
            let Some(unit)=self.market_unit_at(&p.place) else{return false};
            if !r.room || r.pool.is_none() || self.stock_center(unit,&p.place)!=center
                || !self.news_editor(p) || self.civic_legality(room)!=Some(CivicLegality::Legal)
                || !self.personal_signature_available(&p.editor)
                || !self.reading_budgets().any(|(id,_)|id==room){return false;}
            self.active_coordinator(room).is_some_and(|host|self.current_place(host)==Some(p.place.as_str())
                && self.require_coordinator(room,host).is_ok())
                && self.character.system.language(&p.editor).is_some_and(|lang|
                    self.character.system.literacy(&p.editor).is_ok_and(|l|l.can_speak(lang)))
                && self.paid_study_sample(room,r.minute,r.tickets())
        })
    }
    pub(in crate::formal_bootstrap) fn local_air_copy(&self,center:&str,day:i64,authorized:bool)->bool{
        let now=self.clock.snapshot().total_minutes;
        self.character_actions.readings.iter().any(|(room,r)|r.room && r.live(now)
            && r.live((day+1)*MINUTES_PER_DAY-1)
            && self.air_copy(room,now,authorized).is_some_and(|s|s.center==center))
    }
    pub(super) fn microphone_choices(&self,id:&str)->Vec<(String,String)>{
        let mut rows=Vec::new();
        let now=self.clock.snapshot().total_minutes;
        rows.extend(self.recording_menu(id));
        for p in self.publications().filter(|p|p.organization==id && p.editor==self.player){
            if let Some(s)=self.character_actions.radio.permits.get(&p.action_id){
                rows.push((format!("air:cancel:{}",s.key()),format!("撤回本期岗位播报 · {}",s.job)));
                continue;
            }
            for room in self.character_actions.readings.keys(){
                for s in self.air_scripts(room,now,false).into_iter().flatten().filter(|s|s.press==p.action_id){
                let Some(gov)=self.local_transmitter(&s.center) else{continue};
                let independent=self.public_air_since(gov,s.issue/MINUTES_PER_DAY).is_some();
                rows.push((format!("air:network:{}",s.key()),format!("另允同一播稿沿本国已付专线同步转播 · {} · {} · 只播一次，未接通可照常本地播出",s.room,s.job)));
                rows.push((s.key(),format!("{}签本期一小时自愿播报 · {} · {} · 有在场听众及已付班才播，不代签聘约",if independent{"按公共章程独立选稿 · "}else{""},s.room,s.job)));
                }
            }
        }
        rows
    }
    pub(super) fn sign_microphone(&mut self,id:&str,key:&str)->io::Result<()>{
        if !self.microphone_choices(id).iter().any(|(k,_)|k==key){return Err(invalid("播报许可、稿件或接收地已变"));}
        if key.starts_with("air:disc:") || key.starts_with("air:uncut:"){return self.sign_recording(id,key);}
        if key.starts_with("air:cancel:"){
            let radio=&mut self.character_actions.radio;
            radio.permits.retain(|_,s|format!("air:cancel:{}",s.key())!=key);
            radio.simulcast.retain(|k|radio.permits.contains_key(k));
        }else{
            let now=self.clock.snapshot().total_minutes;
            let s=self.character_actions.readings.keys().flat_map(|r|self.air_scripts(r,now,false).into_iter().flatten())
                .find(|s|s.key()==key.strip_prefix("air:network:").unwrap_or(key)).ok_or_else(||invalid("本期无可用岗位稿"))?;
            if key.starts_with("air:network:"){self.character_actions.radio.simulcast.insert(s.press);}
            self.character_actions.radio.permits.insert(s.press,s);
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn close_local_air(&mut self,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,occupied:&mut BTreeMap<String,i64>,lesson:bool){
        let day=minute/MINUTES_PER_DAY-1;
        let radio=&mut self.character_actions.radio;
        radio.permits.retain(|_,s|minute<=s.issue+ISSUE_INTERVAL);
        radio.simulcast.retain(|k|radio.permits.contains_key(k));
        self.character_actions.radio.recent.retain(|_,a|day-a.day<7);
        self.character_actions.radio.seats.retain(|_,t|t.day>=day);
        if !self.has_air_shift(day){self.character_actions.radio.seats.retain(|_,t|t.day>day);return;}
        let mut centers=BTreeSet::new();
        let rooms=self.character_actions.readings.keys().cloned().collect::<Vec<_>>();
        for room in rooms{
            let Some(s)=self.air_copy(&room,minute-1,true) else{continue};
            if centers.contains(&s.center) || !self.air_shift_ready(&s.center,day)
                || s.editor==self.player && self.commute_base().is_some()
                || !self.free_press_shift(&s.editor,minute,worked,actions,occupied,lesson){continue;}
            let issue=self.character_actions.readings[&room].clone();
            let place=&self.character_actions.publications[&s.press].place;
            let listeners=self.hearing_group(&s,&room,place,day).into_iter()
                .filter(|p|self.free_press_shift(p,minute,worked,actions,occupied,lesson))
                .take(issue.copies as usize).collect::<BTreeSet<_>>();
            if listeners.is_empty(){continue;}
            let Some(job)=self.work_opening.entry_job(&s.job) else{continue};
            let remote=self.relay_listeners(&s,minute,worked,actions,occupied,lesson);
            for who in listeners.iter().chain(remote.iter().flat_map(|r|r.listeners.iter())){self.work.receive_job_notice(who,job);occupied.insert(who.clone(),60);}
            occupied.insert(s.editor.clone(),60);
            centers.insert(s.center.clone());
            self.character_actions.radio.permits.remove(&s.press);
            self.character_actions.radio.simulcast.remove(&s.press);
            self.character_actions.radio.recent.insert(format!("{}:{day}",s.center),Audience{day,script:s,issue,listeners,remote});
        }
        self.character_actions.radio.seats.retain(|_,t|t.day>day);
    }
    pub(super) fn air_receipts(&self)->impl Iterator<Item=String>+'_{
        self.recording_receipts().chain(self.character_actions.radio.recent.values().flat_map(|a|a.issue.tickets().into_iter().chain(a.remote.iter().flat_map(|r|r.issue.tickets()))))
    }
    pub(super) fn air_line(&self,id:&str)->Option<String>{
        let a=self.character_actions.radio.recent.values().filter(|a|a.script.room==id || a.remote.as_ref().is_some_and(|r|r.room==id)
            || self.character_actions.publications.get(&a.script.press).is_some_and(|p|p.organization==id)).max_by_key(|a|a.day)?;
        let remote=a.remote.as_ref().map(|r|format!(" · 同步转播至 {}，实到 {} 人",r.center,r.listeners.len())).unwrap_or_default();
        Some(format!("第{}日晚 · {} 本地广播 · {} 播报岗位 {} · 实到 {} 人{remote}",a.day,a.script.center,a.script.editor,a.script.job,a.listeners.len()))
    }
    pub(in crate::formal_bootstrap) fn validate_air_copy(&self)->io::Result<()>{
        let bad=||invalid("本地播报原稿、署名或实付接收记录不符");
        self.validate_recordings()?;
        if self.character_actions.radio.simulcast.iter().any(|k|!self.character_actions.radio.permits.contains_key(k)) || !self.valid_listening_seats(){return Err(bad());}
        for (&id,s) in &self.character_actions.radio.permits{
            if id!=s.press || self.character_actions.publications.get(&id).is_none_or(|p|p.editor!=s.editor)
                || self.work_opening.entry_job(&s.job).is_none() || s.issue<0 || s.issue>self.clock.snapshot().total_minutes{return Err(bad());}
        }
        let mut present=BTreeSet::new();
        let mut shifts=BTreeSet::new();
        let mut editions=BTreeSet::new();
        for (key,a) in &self.character_actions.radio.recent{
            let center=&a.script.center;
            let s=&a.script;
            let p=self.historical_sale(&s.room,&a.issue).ok_or_else(bad)?;
            if (key!=center && key!=&format!("{center}:{}",a.day)) || !shifts.insert((center,a.day))
                || !editions.insert((s.press,s.issue)) || p.editor!=s.editor || p.action_id!=s.press || a.issue.minute!=s.issue || !a.issue.room
                || !(0..self.clock.current_day()).contains(&a.day) || !a.issue.live((a.day+1)*MINUTES_PER_DAY-1)
                || !self.recorded_air_shift(center,a.day) || self.work_opening.entry_job(&s.job).is_none_or(|j|j.place!=p.place)
                || a.listeners.is_empty() || a.listeners.len() as i64>a.issue.copies || !present.insert((a.day,&s.editor))
                || !self.valid_remote(a,&mut present)
                || a.listeners.iter().any(|who|self.person(who).is_none() || !present.insert((a.day,who)))
            {return Err(bad());}
        }
        Ok(())
    }
    pub(super) fn room_listening(&self,id:&str,day:i64)->usize{
        self.heard_disc(id,day)+self.character_actions.radio.recent.values().filter(|a|a.day==day).map(|a|{
            if a.script.room==id {a.listeners.len()+1}
            else {a.remote.as_ref().filter(|r|r.room==id).map_or(0,|r|r.listeners.len())}
        }).sum::<usize>()
    }
    pub(in crate::formal_bootstrap) fn heard_local_air(&self,center:&str)->Option<(i64,i64)>{
        let a=self.character_actions.radio.recent.values().filter(|a|a.script.center==center).max_by_key(|a|a.day)?;
        Some((a.day,a.listeners.len() as i64))
    }
}
