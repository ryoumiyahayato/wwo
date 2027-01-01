//! A single copy in one real land freight slot, with a named receiver.
//! There is no inferred passenger trip or transfer of the workshop.
use super::*;
use crate::transport::{operations::Traffic,ModeSet,TransportMode};
const WINDOW:i64=7*MINUTES_PER_DAY;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dispatch{
    pub(super) ticket:u64,pub(super) sent:i64,pub(super) arrival:i64,fare:i64,
    pub(super) host:String,pub(super) place:String,pub(super) operator:String,expired:bool,
    #[serde(default,skip_serializing_if="private")] pub(super) signed_original:bool,
}
impl Dispatch{
    pub(super) fn closed(&self)->bool{self.expired}
    fn batch(&self,id:&str)->String{
        let name=if self.signed_original{"original"}else{"dispatch"};
        format!("cinema:{name}:{id}:{}:{}:{}:{}:{}:{}",self.ticket,self.host,self.place,self.operator,self.sent,self.arrival)
    }
    pub(super) fn receipt(&self)->String{format!("transport:fare:{}",self.ticket)}
}
impl InitialWorld{
    pub(super) fn projection_partner(&self,id:&str,host:&str,at:i64)->Option<(String,String)>{
        let x=self.character_actions.reels.get(id)?;
        let y=self.character_actions.reels.get(host)?;
        let who=&y.operator;
        if id==host || !y.funded || !y.ready(at) || !y.paid(host,self) || y.booked.is_some()
            || y.home==x.home || who==&self.player || who==&x.operator || !self.operator_here(host,who,&y.home)
            || self.character_location_at(&x.home).polity_id?!=self.character_location_at(&y.home).polity_id?
            || self.character_location_at(&x.home).admin_id?==self.character_location_at(&y.home).admin_id?
            || !self.technology_known_by(host,TOPIC,at/MINUTES_PER_DAY) || self.exchange_cap(host).is_none_or(|n|n<=0)
            || self.organization_fund(id)?.denomination!=self.organization_fund(host)?.denomination{return None;}
        let (_,place,officer)=self.cinema_room(host,who,at)?;
        if place!=y.home || officer!=who || self.audience_for(host,who,place).is_empty(){return None;}
        Some((who.clone(),y.home.clone()))
    }
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn dispatch_print(&mut self,id:&str,at:i64,cap:i64){
        self.send_print_to(id,at,cap,None);
    }
    pub(super) fn send_print_to(&mut self,id:&str,at:i64,cap:i64,chosen:Option<&str>){
        let Some(payer)=self.organization_fund(id).map(|a|a.account_id.to_owned()) else{return};
        let x=&self.character_actions.reels[id];
        let origin=x.home.clone();
        let mut partners=self.character_actions.reels.keys().filter_map(|h|{
            if chosen.is_some_and(|host|host!=h){return None;}
            let (actor,destination)=self.projection_partner(id,h,at)?;
            let min=self.work_opening.entry_jobs_at(&destination).map(|j|j.wage_per_hour).filter(|v|*v>0).min()?
                .checked_add(self.film_cost(&destination,at,"kerosene",1)?.price)?.checked_add(self.reading_at(h,at)?.0.price)?;
            Some((h.clone(),actor,destination,min))
        }).collect::<Vec<_>>();
        partners.sort_by_key(|(host,_,place,_)|self.public_limit(id,x,host,place,at).is_some());
        for (host,operator,place,minimum) in partners{
            let modes=ModeSet::only(TransportMode::Rail).with(TransportMode::Road);
            let Ok(plan)=self.transport.quote_service(&origin,&place,modes,1,at,Traffic::PlayerFreight) else{continue};
            let fare=plan.fare_centimes();
            let arrival=plan.arrival_minute();
            if fare<=0 || fare.checked_add(minimum).is_none_or(|total|total>cap)
                || arrival<=at || arrival>=at+WINDOW-MINUTES_PER_DAY || plan.route().from!=origin || plan.route().to!=place
                || plan.route().legs.iter().any(|l|l.prototype_only){continue;}
            let Ok(ticket)=self.transport.reserve_freight(plan) else{continue};
            let d=Dispatch{signed_original:chosen.is_some(),ticket,sent:at,arrival,fare,host,operator,place,expired:false};
            let key=d.receipt();
            let reference=format!("transport:{ticket}");
            let leg=PaymentLeg{id:&key,from:&payer,to:TRANSPORT_ACCOUNT,amount:fare,kind:"transport_fare",reference:&reference};
            if self.ledger.has_payment_batch(&d.batch(id)) || self.ledger.batch_payment(&d.batch(id),&[leg],at,&BTreeMap::new()).is_err(){
                self.transport.finish(ticket);continue;
            }
            self.character_actions.reels.get_mut(id).unwrap().dispatch=Some(d);
            self.send_dialogue(id);
            break;
        }
    }
    pub(super) fn dispatch_allowed(&self,id:&str,x:&Reel,at:i64)->bool{
        let Some(d)=&x.dispatch else{return false};
        !d.expired && self.scene_permitted(id,x) && d.arrival<=at && self.transport.completed(d.ticket)==Some(d.place.as_str())
            && !self.ledger.disputed(&d.receipt()) && (d.signed_original || self.travelling_story(id,x).is_some())
            && self.projection_partner(id,&d.host,at).is_some_and(|(a,p)|a==d.operator && p==d.place)
    }
    fn guest_order(&self,id:&str,x:&Reel,d:&Dispatch,at:i64)->Option<Order>{
        if !self.dispatch_allowed(id,x,at) || self.active_coordinator(id)?!=x.operator || x.operator==self.player && !d.signed_original
            || !self.operator_here(id,&x.operator,&x.home) || self.character_actions.reels.values()
            .any(|y|y.booked.as_ref().is_some_and(|o|o.host==d.host || y.operator==d.operator)){return None;}
        let (r,place,officer)=self.cinema_room(&d.host,&d.operator,at)?;
        if !r.live(at+MINUTES_PER_DAY-1){return None;}
        let rent=self.work_opening.entry_jobs_at(place).map(|j|j.wage_per_hour).filter(|n|*n>0).min()?;
        let oil=self.film_cost(place,at+MINUTES_PER_DAY,"kerosene",1)?;
        let limit=r.copies.min(self.exchange_cap(id)?.checked_sub(rent)?.checked_sub(oil.price)?/r.price.max(1));
        if limit<1{return None;}
        let restriction=self.public_limit(id,x,&d.host,place,at);
        let limit=if restriction.is_some(){1}else{limit};
        Some(Order{restriction,signed:at,host:d.host.clone(),officer:officer.into(),place:d.place.clone(),issue:r.clone(),
            oil,rent,limit,seats:vec![],open:false})
    }
    pub(super) fn schedule_guest_shows(&mut self,at:i64){
        let ids=self.character_actions.reels.iter().filter(|(_,x)|x.dispatch.as_ref().is_some_and(|d|!d.expired))
            .map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for id in ids{
            let x=&self.character_actions.reels[&id];
            let d=x.dispatch.as_ref().unwrap();
            if at>=d.sent+WINDOW || x.shows.len()==2{
                self.transport.finish(d.ticket);
                self.character_actions.reels.get_mut(&id).unwrap().dispatch.as_mut().unwrap().expired=true;
            }else if let Some(o)=self.guest_order(&id,x,d,at){
                self.character_actions.reels.get_mut(&id).unwrap().booked=Some(o);
            }
        }
    }
    pub(in crate::formal_bootstrap::character_actions::reading) fn film_shipments(&self,ids:&mut std::collections::BTreeSet<u64>)->bool{
        self.voice_tickets(ids) && self.character_actions.reels.values().filter_map(|x|x.dispatch.as_ref()).filter(|d|!d.expired)
            .all(|d|ids.insert(d.ticket) && self.transport.traffic(d.ticket)==Some(Traffic::PlayerFreight))
    }
}
impl Reel{
    pub(super) fn projectionist(&self)->&String{self.dispatch.as_ref().map_or(&self.operator,|d|&d.operator)}
    pub(super) fn fare_minute(&self,w:&InitialWorld)->Option<i64>{
        if let Some(d)=&self.dispatch{return (!w.ledger.disputed(&d.receipt())).then_some(d.sent);}
        let t=self.trip.as_ref()?;
        let key=format!("transport:fare:{}",t.id);
        (!w.ledger.disputed(&key)).then(||w.ledger.payment_minute(&key))?
    }
}
impl Dispatch{
    pub(super) fn matches(&self,o:&Order)->bool{
        o.host==self.host && o.officer==self.operator && o.place==self.place && o.signed>=self.arrival && o.signed<self.sent+WINDOW
    }
    pub(super) fn label(&self)->String{
        format!("异地送片至 {} · 运费实付{}分 · {}",self.place,self.fare,if self.expired{"运单关闭"}else{"等待收件或排映"})
    }
}
impl InitialWorld{
    pub(super) fn check_dispatch(&self,id:&str,x:&Reel,d:&Dispatch,ed:series::Edition<'_>,now:i64)->bool{
        let Some(y)=self.character_actions.reels.get(&d.host) else{return false};
        let Some(fund)=self.organization_fund(id) else{return false};
        if !x.funded || !y.funded || ed.trip.is_some() || d.host==id || d.operator==x.operator
            || d.place==x.home || d.place!=y.home || d.operator!=y.operator || !y.ready(d.sent)
            || (if d.signed_original{ed.news.is_some() || !x.original_voice_ready(d.sent)}else{ed.news.is_none_or(|n|!n.studio_copy(d.sent))}) || d.fare<=0 || !(0..=now).contains(&d.sent)
            || d.sent>=d.arrival || d.arrival-d.sent>=WINDOW || !self.ledger.has_payment_batch(&d.batch(id))
            || self.ledger.payment_minute(&d.receipt())!=Some(d.sent)
            || !self.ledger.has_payment(&d.receipt(),fund.account_id,TRANSPORT_ACCOUNT,d.fare,"transport_fare",&format!("transport:{}",d.ticket))
            || !self.held_before_retirement(&d.host,TOPIC,d.sent/MINUTES_PER_DAY){return false;}
        if d.expired{return ed.booked.is_none() && (now-d.sent>=WINDOW || ed.show.is_some());}
        self.transport.plan(d.ticket).is_some_and(|p|p.load_units()==1 && p.fare_centimes()==d.fare
            && p.departure_minute()==d.sent && p.arrival_minute()==d.arrival && p.route().from==x.home && p.route().to==d.place
            && p.route().legs.iter().all(|l|!l.prototype_only && matches!(l.mode,TransportMode::Road|TransportMode::Rail)))
    }
}
