//! A paid local reading room receives a live program in place of its
//! local one. Nobody obtains a remote contract or a free journey.
use super::*;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Remote{
    pub(super) center:String,
    pub(super) room:String,
    pub(super) issue:Reading,
    pub(super) listeners:BTreeSet<String>,
}
impl InitialWorld{
    // A discussion can be opened on an actual association-funded
    // reception. A proposal does not itself interrupt a paid reservation.
    pub(in crate::formal_bootstrap) fn paid_relay_objection(&self,id:&str)->Option<bool>{
        let a=self.character_actions.radio.recent.values()
            .filter(|a|a.remote.as_ref().is_some_and(|r|r.room==id)).max_by_key(|a|a.day)?;
        let r=a.remote.as_ref()?;
        let owner=self.local_transmitter(&r.center)?;
        self.public_air_since(owner,a.day)?;
        if !self.recorded_air_shift(&r.center,a.day) || !self.dues_paid_room(id,&r.issue){return None;}
        Some(r.issue.teaching.unwrap_or(0)+r.listeners.len() as i64>r.issue.copies)
    }
    fn permits_relay(&self,s:&Script)->bool{
        self.character_actions.radio.simulcast.contains(&s.press) || self.character_actions.publications.get(&s.press)
            .is_some_and(|p|p.editor!=self.player && !self.player_directs(&p.organization) && !self.character_actions.radio.permits.contains_key(&s.press))
    }
    fn tuned_room(&self,center:&str,script:&Script,at:i64,day:i64)->Option<Remote>{
        self.character_actions.readings.keys().find_map(|id|{
            let (r,p)=self.reading_at(id,at)?;
            if self.local_room_only(id,r.minute/MINUTES_PER_DAY) || !r.room || !r.live((day+1)*MINUTES_PER_DAY-1) || r.pool.is_none()
                || id==&script.room || self.market_center_at(&p.place)?.as_str()!=center
                || !self.organization_operating(id) || self.civic_legality(id)!=Some(CivicLegality::Legal)
                || !self.reading_budgets().any(|(o,_)|o==id) || r.tickets().iter().any(|k|self.ledger.disputed(k)){return None;}
            let host=self.active_coordinator(id)?;
            if self.current_place(host)!=Some(p.place.as_str()) || self.require_coordinator(id,host).is_err(){return None;}
            let listeners=self.hearing_group(script,id,&p.place,day).into_iter().collect::<BTreeSet<_>>();
            (!listeners.is_empty()).then(||Remote{center:center.into(),room:id.clone(),issue:r.clone(),listeners})
        })
    }
    pub(in crate::formal_bootstrap) fn network_copy(&self,a:&str,b:&str,day:i64,authorized:bool)->bool{
        let now=self.clock.snapshot().total_minutes;
        self.character_actions.readings.iter().any(|(room,r)|r.room && r.live(now)
            && r.live((day+1)*MINUTES_PER_DAY-1)
            && self.air_copy(room,now,authorized).is_some_and(|s|s.center==a
                && (!authorized || self.permits_relay(&s)) && self.tuned_room(b,&s,now,day).is_some()))
    }
    pub(super) fn relay_listeners(&self,script:&Script,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,occupied:&BTreeMap<String,i64>,lesson:bool)->Option<Remote>{
        let day=minute/MINUTES_PER_DAY-1;
        if !self.permits_relay(script){return None;}
        let center=self.relay_destination(&script.center,day,true)?;
        let mut remote=self.tuned_room(center,script,minute-1,day)?;
        let mut present=remote.listeners.into_iter().collect::<Vec<_>>();
        present.sort_by_key(|p|!self.opted_to_listen(&remote.room,day,p));
        remote.listeners=present.into_iter()
            .filter(|p|self.free_press_shift(p,minute,worked,actions,occupied,lesson))
            .take(remote.issue.copies as usize).collect();
        (!remote.listeners.is_empty()).then_some(remote)
    }
    pub(super) fn valid_remote<'a>(&self,a:&'a Audience,present:&mut BTreeSet<(i64,&'a String)>)->bool{
        let Some(r)=&a.remote else{return true};
        self.relay_destination(&a.script.center,a.day,false)==Some(r.center.as_str())
            && self.historical_sale(&r.room,&r.issue).is_some()
            && r.issue.live((a.day+1)*MINUTES_PER_DAY-1) && r.issue.room && r.room!=a.script.room
            && !r.listeners.is_empty() && r.listeners.len() as i64<=r.issue.copies
            && r.listeners.iter().all(|who|self.person(who).is_some() && present.insert((a.day,who)))
    }
    pub(in crate::formal_bootstrap) fn heard_relay(&self,a:&str)->Option<(i64,&str,i64)>{
        let entry=self.character_actions.radio.recent.values().filter(|entry|entry.script.center==a && entry.remote.is_some()).max_by_key(|entry|entry.day)?;
        let r=entry.remote.as_ref()?;
        Some((entry.day,&r.center,r.listeners.len() as i64))
    }
}
