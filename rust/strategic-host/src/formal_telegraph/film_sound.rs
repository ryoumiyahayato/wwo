//! Dedicated synchronous playback shares the existing room and labour pool.
use super::*;
const VOICE:&str="film_voice";
impl Task{
    pub(super) fn voice(self)->bool{matches!(self,Self::DialoguePair|Self::SyncFit|Self::SyncWatch)}
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn voice_allowance(&self,id:&str)->Option<i64>{
        let r=self.telegraph.phones.discs.tenants.get(id)?;
        let base=self.disc_cap(id,r.writer,&r.station)?.min(self.exchange_cap(id)?);
        Some(self.approved_member_target(id,VOICE)?.limit(base))
    }
    pub(in crate::formal_bootstrap) fn voice_bid(&self,id:&str)->Option<(i64,i64)>{
        let r=self.telegraph.phones.discs.tenants.get(id)?;
        if !self.voice_interest(id,r.writer){return None;}
        let amount=self.disc_cap(id,r.writer,&r.station)?.min(self.exchange_cap(id)?);
        let t=if r.writer{Task::DialoguePair}else{Task::SyncFit};
        Some((amount,self.disc_price(&r.station,t,self.clock.current_day()+1,false)?.2))
    }
    pub(super) fn sound_task(&self,id:&str,r:&Room,day:i64)->Option<Task>{
        if self.voice_allowance(id)?<=0 || !self.disc_ready(id,r.writer,day-1){return None;}
        if r.writer{
            if r.bills.len()<4 || r.bills.iter().rev().take_while(|b|day-b.day<28).any(|b|b.task==Task::DialoguePair){return None;}
            return self.voice_due(id,day).then_some(Task::DialoguePair);
        }
        if r.bills.iter().any(|b|b.task==Task::SyncFit){
            return self.dialogue_ticket_due(id,day).map(|_|Task::SyncWatch);
        }
        self.voice_interest(id,false).then_some(Task::SyncFit)
    }
    pub(in crate::formal_bootstrap) fn synchronizer(&self,id:&str,day:i64,live:bool)->bool{
        self.telegraph.phones.discs.tenants.get(id).is_some_and(|r|!r.writer && r.bills.iter().any(|b|
            b.task==Task::SyncFit && b.day<day && (!live || clean(self,id,&r.station,b))))
    }
    pub(in crate::formal_bootstrap) fn dialogue_shift(&self,id:&str,day:i64,writer:bool,live:bool)->bool{
        let Some(r)=self.telegraph.phones.discs.tenants.get(id) else{return false};
        r.writer==writer && (writer || self.synchronizer(id,day,live)) && r.bills.iter().any(|b|
            b.day==day && b.task==(if writer{Task::DialoguePair}else{Task::SyncWatch})
            && (!live || clean(self,id,&r.station,b) && self.disc_ready(id,writer,day)))
    }
    pub(in crate::formal_bootstrap) fn voice_benches(&self,day:i64)->Vec<String>{
        self.telegraph.phones.discs.tenants.iter().filter(|(id,r)|r.writer && r.bills.last().is_some_and(|b|
            b.day==day && b.task==Task::DialoguePair && clean(self,id,&r.station,b))).map(|(id,_)|id.clone()).collect()
    }
    pub(super) fn voice_bill_ok(&self,id:&str,r:&Room,i:usize,b:&Bill)->bool{
        if crate::calendar::date_at_day(b.day).0<1927{return false;}
        match b.task{
            Task::DialoguePair=>r.writer && i>=4 && self.held_before_retirement(id,"sound_film",b.day-1)
                && !r.bills[..i].iter().rev().take_while(|p|b.day-p.day<28).any(|p|p.task==b.task),
            Task::SyncFit=>!r.writer && i>=3 && !r.bills[..i].iter().any(|p|p.task==b.task),
            Task::SyncWatch=>!r.writer && i>=4 && self.synchronizer(id,b.day,false),
            _=>false,
        }
    }
}

