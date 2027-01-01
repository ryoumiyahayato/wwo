//! Active search belongs to one fitted hull in an actual escort mission.
use super::*;
use super::submarines::{Offer,Purchase};
use crate::{formal_clock::MINUTES_PER_DAY as DAY,org_core::parliament::{Bill,is_veto}};

// Calibration for a hardened array and its shipboard generator.
const ARRAY:[(&str,i64);2]=[("copper",500),("machinery",1000)];

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Set {
    purchase:Purchase,
    port:String,
    tested:Option<i64>,
    contact:Option<(i64,u64,String)>,
}

impl Set{
    pub(super) fn air_contact(&self)->Option<(i64,u64,&str)>{
        self.contact.as_ref().map(|(d,t,e)|(*d,*t,e.as_str()))
    }
}
impl InitialWorld {
    pub(super) fn sonar_fit_at(&self,id:&str,o:&str,day:i64)->bool{
        self.navy.fleets.get(id).is_some_and(|f|f.government==o)
            && self.navy.sonar.get(id).is_some_and(|s|s.tested.is_some_and(|d|d<day)
                && self.paid_yard(o,&s.purchase,&format!("sonar:{id}"),&ARRAY))
    }
    pub(super) fn sonar_available(&self,id:&str,o:&str,day:i64)->bool{
        self.sonar_fit_at(id,o,day) && self.navy.sonar.get(id).is_some_and(|s|
            ARRAY.iter().all(|(g,_)|!self.ledger.disputed(&format!("{}:{g}",s.purchase.batch))))
            && self.navy.fleets.get(id).is_some_and(|f|f.fuel_milli>=f.daily_coal_milli()+f.daily_coal_milli().div_ceil(4))
    }
    pub(super) fn sound_air_report(&mut self,id:&str,ticket:u64,edge:&str,day:i64)->Option<u64>{
        let f=self.navy.fleets.get(id)?;
        let home=NavalStation::Port(f.home_port_id.clone());
        let back=self.fleet_voyage_from(id,&f.station,home).ok()?;
        let reserve=Self::voyage_coal(f,&back).ok()?;
        let s=self.navy.sonar.get_mut(id)?;
        if s.contact.as_ref().is_some_and(|c|c.0==day){return None;}
        let f=self.navy.fleets.get_mut(id)?;
        let coal=f.daily_coal_milli().div_ceil(4);
        if f.fuel_milli<reserve.checked_add(coal)?{return None;}
        f.fuel_milli-=coal;
        s.contact=Some((day,ticket,edge.into()));
        self.log_submarine_contact(id,ticket,edge);
        Some(coal)
    }
    pub(super) fn sonar_adoption(&self,owner:&str,id:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        let Some(s)=self.navy.sonar.get(id) else {return};
        if !self.paid_yard(owner,&s.purchase,&format!("sonar:{id}"),&ARRAY)
            || ARRAY.iter().any(|(g,_)|self.ledger.disputed(&format!("{}:{g}",s.purchase.batch))) {return;}
        let Some(port)=catalogue().ok().and_then(|c|c.ports.get(&s.port)) else {return};
        out.installed("active_sonar",s.purchase.minute/DAY,&port.name,
            if s.tested.is_some() {"已装舰并试机"} else {"已装舰待试机"});
        if let Some((day,ticket,_))=&s.contact {
            out.used("active_sonar",*day,format!("{} · 商票{ticket}",port.name),1,"次声呐接触");
        }
    }

    pub(super) fn sonar_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.navy.sonar.values().flat_map(|s|ARRAY.map(|(g,_)|format!("{}:{g}",s.purchase.batch)))
    }

    fn sonar_offer(&self,id:&str,auto:bool)->io::Result<Offer>{
        let f=self.navy.fleets.get(id).ok_or_else(||invalid("护航舰不存在"))?;
        let NavalStation::Port(port)=&f.station else{return Err(invalid("装机须驻港"))};
        if !self.commissioned_destroyer(id) || self.navy.sonar.contains_key(id)
            || self.navy.convoys.contains_key(id) || f.voyage.is_some() || f.repairing
            || f.embarked_army.is_some() || f.blockade_target.is_some()
            || !["active_sonar","naval_echo_survey","destroyers"].into_iter()
                .all(|t|self.technology_known_by(&f.government,t,self.clock.current_day()))
        {return Err(invalid("驱逐舰、回声测深或主动声呐条件不足"));}
        self.yard_offer(&f.government,port,&ARRAY,auto)
    }

    pub fn player_sonar_price(&self,id:&str)->io::Result<i64>{
        self.player_fleet_owner(id)?;
        Ok(self.sonar_offer(id,false)?.total)
    }
    pub fn fit_player_sonar(&mut self,id:&str,price:i64)->io::Result<()>{
        self.player_fleet_owner(id)?;
        let q=self.sonar_offer(id,false)?;
        if q.total!=price {return Err(invalid("声呐报价已变化"));}
        self.fit_sonar(id,q)
    }

    pub fn sonar_report(&self,id:&str)->Option<(bool,Option<(i64,u64)>)>{
        self.player_fleet_owner(id).ok()?;
        let s=self.navy.sonar.get(id)?;
        Some((s.tested.is_some(),s.contact.as_ref().map(|(d,t,_)|(*d,*t))))
    }

    fn fit_sonar(&mut self,id:&str,q:Offer)->io::Result<()> {
        let f=&self.navy.fleets[id];
        let owner=f.government.clone();
        let NavalStation::Port(port)=f.station.clone() else{return Err(invalid("已离港"))};
        self.review_budget_bill(&owner,Bill::Navy(f.ships.tonnage()))?;
        let purchase=self.pay_yard(&owner,&format!("sonar:{id}"),&ARRAY,q)?;
        self.navy.sonar.insert(id.into(),Set{purchase,port,tested:None,contact:None});
        Ok(())
    }

    pub(super) fn review_sonar(&mut self,day:i64,ids:&[String])->io::Result<()> {
        let mut reviewed=BTreeSet::new();
        for id in ids {
            if !self.commissioned_destroyer(id) {continue;}
            let f=&self.navy.fleets[id];
            let NavalStation::Port(port)=&f.station else {continue};
            let owner=&f.government;
            if let Some(s)=self.navy.sonar.get(id) {
                if s.tested.is_none() && day>s.purchase.minute/DAY && f.voyage.is_none() && !f.repairing
                    && !self.navy.convoys.contains_key(id) && f.fuel_milli>=f.daily_coal_milli()
                    && self.domestic_yard(owner,port) && f.readiness_bp>=2000 {
                    let f=self.navy.fleets.get_mut(id).unwrap();
                    f.fuel_milli-=f.daily_coal_milli();
                    self.navy.sonar.get_mut(id).unwrap().tested=Some(day);
                }
                continue;
            }
            if day.rem_euclid(7)!=5 || reviewed.contains(owner) || self.player_directs(owner)
                || self.declared_opponent(owner).is_none() || !self.technology_known_by(owner,"convoy_escort",day)
                || !self.naval_demand(owner,port) {continue;}
            let Ok(q)=self.sonar_offer(id,true) else {continue};
            reviewed.insert(owner.clone());
            if let Err(e)=self.fit_sonar(id,q) {if !is_veto(&e){return Err(e);}}
        }
        Ok(())
    }

    pub(super) fn screen_submarine(&mut self,enemy:&str,ticket:u64,edge:&str,zone:&str,day:i64)->bool {
        let Some(id)=self.escort_on_station(enemy,ticket,edge,zone) else {return false};
        let Some((start,end,_))=self.transport.convoy_leg(ticket,edge) else{return false};
        let now=self.transport.migration_clock();
        // The first and last four hours have a visual picket. With seasonal
        // restrictions or physical losses the sound channel is unreliable.
        self.mark_escort_search(&id,day);
        if self.commissioned_destroyer(&id) {self.log_submarine_contact(&id,ticket,edge);}
        if (now-start).min(end-now)<=240 {return true;}
        let net=self.transport.network();
        if !net.availability(edge).zip(net.segment(edge)).is_some_and(|(s,e)|
            s.open && s.capacity_units>=e.profile.capacity_units && s.capacity_units>0)
            || !self.navy.sonar.get(&id).is_some_and(|s|s.tested.is_some_and(|d|d<=day))
        {return false;}
        let f=self.navy.fleets.get_mut(&id).unwrap();
        let coal=f.daily_coal_milli().div_ceil(4);
        if f.fuel_milli<f.daily_coal_milli()+coal {return false;}
        f.fuel_milli-=coal;
        self.navy.sonar.get_mut(&id).unwrap().contact=Some((day,ticket,edge.into()));
        true
    }

    pub(super) fn validate_sonar(&self)->io::Result<()> {
        let c=catalogue()?;
        for (id,s) in &self.navy.sonar {
            let f=self.navy.fleets.get(id).ok_or_else(||invalid("声呐装机舰不存在"))?;
            let start=s.purchase.minute/DAY;
            if !self.commissioned_destroyer(id) || !c.ports.get(&s.port).is_some_and(|p|p.dockyard)
                || !self.paid_yard(&f.government,&s.purchase,&format!("sonar:{id}"),&ARRAY)
                || !["active_sonar","naval_echo_survey","destroyers"].into_iter()
                    .all(|t|self.technology_known_by(&f.government,t,start))
                || s.tested.is_some_and(|d|d<=start || d>self.clock.current_day())
                || s.contact.as_ref().is_some_and(|(d,t,e)|*t==0 || *d>self.clock.current_day()
                    || s.tested.is_none_or(|when|when>*d) || !c.routes.contains_key(e))
            {return Err(invalid("声呐订单、装机舰或接触记录无效"));}
        }
        Ok(())
    }
}
