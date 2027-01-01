//! One personal reservation, not an employment or travel order.
use super::*;
#[derive(Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Ticket{
    pub(super) day:i64,
    who:String,
    room:String,
    issue:i64,
    press:u64,
}
impl Ticket{
    fn key(&self)->String{format!("{}:{}:{}:{}:{}",self.who,self.day,self.room,self.press,self.issue)}
}
impl InitialWorld{
    fn radio_seats(&self)->Vec<Ticket>{
        let now=self.clock.snapshot().total_minutes;
        let day=now/MINUTES_PER_DAY;
        let Some(place)=self.player_current_place() else{return vec![]};
        if now%MINUTES_PER_DAY>=20*60 || self.work.has_contract(&self.player)
            || self.commute_base().is_some() || self.player_day.booking.is_some()
            || !self.personal_signature_available(&self.player) || self.character_action_busy(&self.player)
            || !self.eligible_for_civil_work(&self.player) || !self.person_age_years(&self.player).is_ok_and(|n|n>=18){return vec![];}
        let Some(center)=self.market_center_at(place) else{return vec![]};
        if self.local_transmitter(&center).is_none() || !self.recorded_air_shift(&center,day){return vec![];}
        self.character_actions.readings.keys().filter_map(|id|{
            let (r,p)=self.reading_at(id,now)?;
            if p.place!=place || !r.room || r.pool.is_none() || !r.live((day+1)*MINUTES_PER_DAY-1)
                || !self.organization_operating(id) || self.civic_legality(id)!=Some(CivicLegality::Legal)
                || r.tickets().iter().any(|k|self.ledger.disputed(k)){return None;}
            Some(Ticket{who:self.player.clone(),day,room:id.clone(),issue:r.minute,press:r.publication})
        }).collect()
    }
    pub fn listening_choices(&self)->Vec<(String,String)>{
        if let Some(t)=self.character_actions.radio.seats.get(&self.player){
            return vec![(format!("撤回今晚 {} 候听",t.room),format!("cancel:{}",t.key()))];
        }
        self.radio_seats().into_iter().map(|t|(format!("{} 今晚候听一小时 · 限在场、听懂且尚未知晓的实播岗位，工作与已签行动优先",t.room),t.key())).collect()
    }
    pub fn reserve_listening(&mut self,key:&str)->io::Result<String>{
        self.ensure_no_incomplete_day()?;
        if let Some(t)=self.character_actions.radio.seats.get(&self.player){
            if key!=format!("cancel:{}",t.key()){return Err(invalid("候听单已变"));}
            self.character_actions.radio.seats.remove(&self.player);
            return Ok("已撤回候听".into());
        }
        self.check_leisure()?;
        let t=self.radio_seats().into_iter().find(|t|t.key()==key).ok_or_else(||invalid("本地席位、接收班或行动已变"))?;
        self.character_actions.radio.seats.insert(self.player.clone(),t);
        Ok("已登记候听，缺席或停播不记时间".into())
    }
    pub(super) fn opted_to_listen(&self,room:&str,day:i64,who:&str)->bool{
        self.character_actions.radio.seats.get(who).is_some_and(|t|t.room==room && t.day==day
            && self.character_actions.readings.get(room).is_some_and(|r|r.minute==t.issue && r.publication==t.press)
            && (who!=self.player || self.commute_base().is_none()))
    }
    pub(super) fn valid_listening_seats(&self)->bool{
        self.character_actions.radio.seats.iter().all(|(p,t)|p==&t.who && self.person(p).is_some()
            && t.day==self.clock.current_day() && self.character_actions.publications.contains_key(&t.press)
            && t.issue>=0 && t.issue<=self.clock.snapshot().total_minutes && !t.room.is_empty())
    }
}
