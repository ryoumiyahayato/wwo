// Scout sets stay on the paid chassis. A relief trip cannot send a new report.
use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap::army::motor) fn scout_spares_operator(&self,serial:&str,pool:&str)->bool{
        self.armies.motors.chassis.cars.values().find(|o|o.batch()==serial).is_some_and(|o|
            self.funded_site_base(&o.maker).is_some_and(|p|self.scout_staff_after(o,p.district_id,Some(pool))))
    }
    pub(in crate::formal_bootstrap::army::motor) fn scout_set_candidate(&self,id:&str,day:i64)->Option<(String,Option<String>)> {
        let w=&self.armies.motors.chassis;
        let a=self.armies.units.get(id)?;
        let (slot,o)=w.cars.iter().find(|(_,o)|o.army==id && o.owner==a.government
            && self.scout_station(o)==Some(a.recruiting_place.as_str()))?;
        if i64::from(o.day)>=day || !self.uncontested_chassis(o)
            || !self.scout_post(o,self.funded_site_base(&o.maker)?.district_id){return None;}
        let latest=w.patrols.latest.get(slot);
        let back=if let Some(r)=latest.filter(|r|r.task.day==day && r.underway() && r.out.is_some()){
            let p=self.transport.plan(r.back)?;
            if !self.ledger.has_payment_batch(&r.task.batch()){return None;}
            Some((p.arrival_minute()-p.first_departure_minute(),&r.task))
        }else{
            if latest.is_some_and(|r|r.held || r.underway() || r.task.day>=day){return None;}
            if let Some(t)=w.patrols.orders.get(slot){
                let (quote,out,p)=self.next_scout(o,day)?;
                if out.is_none() || *t!=quote{return None;}
                Some((p.arrival_minute()-p.first_departure_minute(),t))
            }else{None}
        };
        if let Some((minutes,t))=back {
            if minutes<60 || ground_distance_metres(self.place_coordinates(&a.recruiting_place)?,self.place_coordinates(&t.to)?)>60_000.
                || !self.technology_known_by(&o.owner,"field_telegraph",day-1){return None;}
        }
        Some((o.batch(),back.map(|(_,t)|t.key())))
    }

    pub(in crate::formal_bootstrap::army::motor) fn scout_set_record(&self,id:&str,owner:&str,serial:&str,station:&str,
        day:i64,duty:Option<&str>,received:Option<([f64;2],i64)>)->bool {
        let w=&self.armies.motors.chassis;
        let Some(o)=w.cars.values().find(|o|o.army==id && o.owner==owner && o.batch()==serial
            && i64::from(o.day)<day && self.scout_station(o)==Some(station)) else{return false;};
        let Some(key)=duty else{return received.is_none();};
        w.patrols.runs().any(|r|r.task.day==day && r.task.slot==o.slot() && r.out.is_some()
            && key==r.task.key()
            && self.transport.road_shift_minutes(&r.task.edge,r.back,day).is_some_and(|n|n>=60
                && received.is_none_or(|(p,at)|self.place_coordinates(&r.task.to)==Some(p)
                    && (0..60).contains(&(at.saturating_sub(day*MINUTES_PER_DAY+n)))
                    && at<=self.clock.snapshot().total_minutes
                    && r.observed.as_ref().is_none_or(|s|s.minute==at))))
    }

    pub(super) fn scout_signal(&mut self,slot:&str){
        let w=&self.armies.motors.chassis;
        let o=&w.cars[slot];
        let r=&w.patrols.latest[slot];
        let t=&r.task;
        if r.observed.is_none() || !self.uncontested_chassis(o) || self.ledger.disputed(&t.batch())
            || !self.funded_site_base(&o.maker).is_some_and(|p|self.scout_post(o,p.district_id)){return;}
        let Some(pos)=self.place_coordinates(&t.to) else{return;};
        let id=o.army.clone();
        let serial=o.batch();
        self.receive_scout_watch(&id,&serial,t.day,pos);
    }

    pub(super) fn scout_extra(&self,o:&Order,r:&Run,s:&Sighting)->Option<u64>{
        let t=&r.task;
        let leg=self.transport.road_shift_minutes(&t.edge,r.back,t.day)?;
        let cutoff=r.returned?.min(t.day*MINUTES_PER_DAY+2*leg+60);
        if !self.scout_watch_received(&o.army,&o.batch(),t.day,s.minute){return None;}
        Some(6*((cutoff-s.minute)/60).clamp(0,4) as u64)
    }
}
