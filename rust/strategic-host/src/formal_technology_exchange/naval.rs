//! Each real bunker ticket can support one returned sortie only. Neither
//! an order nor a watch at the quay is a completed observation.
use super::*;
use crate::{formal_bootstrap::navy::{catalogue,NavalStation},formal_ledger::Ledger};

const COUNT:usize=5;
const TOPICS:[&str;6]=["active_sonar","convoy_escort","ocean_cruisers","coastal_submarines","destroyers","ocean_submarines"];

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Watch {
    subject:String,
    edge:String,
    ticket:Option<u64>,
    day:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    offshore:Option<Passage>,
}

// Merchant reservations expire. Keep the two ticket terminals, the civil
// authority observed then and the actual window, independent of later borders.
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Passage {
    ticket:u64, origin:String, destination:String, district:crate::administrative::AdminId,
    controller:String, start:i64, at:i64, end:i64,
}
impl Passage {
    fn observe(w:&InitialWorld,owner:&str,ticket:u64,edge:&str)->Option<Self> {
        let p=w.transport.plan(ticket)?;
        let origin=p.naval_origin();
        let destination=p.route().to.as_str();
        let district=[origin,destination].into_iter().filter_map(|n|
            w.administrative_opening.station_district(w.transport.network(),n))
            .find(|&d|w.jurisdiction_controller(d)==Some(owner))?;
        let (start,end,_)=w.transport.convoy_leg(ticket,edge)?;
        Some(Self{ticket,origin:origin.into(),destination:destination.into(),district,
            controller:w.jurisdiction_controller(district)?.into(),start,end,at:w.transport.migration_clock()})
    }
    fn valid(&self,w:&InitialWorld,owner:&str,watch:&Watch)->bool {
        watch.ticket==Some(self.ticket) && self.controller==owner && self.start>=0 && self.start<self.at
            && self.at<self.end && self.at-self.start>MINUTES_PER_DAY && self.end-self.at>MINUTES_PER_DAY
            && self.at/MINUTES_PER_DAY==watch.day && self.at<=w.transport.migration_clock()
            && [&self.origin,&self.destination].into_iter().any(|n|
                w.administrative_opening.station_district(w.transport.network(),n)==Some(self.district))
            && w.transport.plan(self.ticket).is_none_or(|p|
                p.naval_origin()==self.origin && p.route().to==self.destination)
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Sortie {
    owner:String,
    vessel:String,
    market:String,
    reference:String,
    oil:bool,
    minute:i64,
    departed:Option<i64>,
    watch:Option<Watch>,
    returned:Option<i64>,
}
impl Sortie {
    fn receipt(&self)->String {
        if self.oil {format!("{}:crude_petroleum",self.reference)}else{format!("navy:{}:coal",self.reference)}
    }

    fn paid(&self,w:&InitialWorld)->bool {
        let Some(payer)=w.ledger.default_account(&self.owner) else{return false};
        let id=self.receipt();
        let seller=Ledger::market_account_id(&self.market);
        let (kind,reference)=if self.oil {
            let Some(o)=w.naval_shipyard_orders().get(&self.vessel) else{return false};
            if !o.completed || w.ocean_boat(&self.vessel) || !w.is_coastal_contract(&self.vessel)
                || w.naval_fleets().get(&o.fleet).is_none_or(|f|f.government!=self.owner)
                || !self.reference.strip_prefix(&format!("bunker:{}:{}:",self.vessel,self.minute))
                    .is_some_and(|n|n.parse::<u64>().is_ok())
                || !w.ledger.has_payment_batch(&self.reference) || self.minute/MINUTES_PER_DAY<o.completes_day {return false;}
            ("goods","crude_petroleum")
        }else{
            if w.naval_fleets().get(&self.vessel).is_none_or(|f|f.government!=self.owner)
                || !self.reference.strip_prefix(&format!("coal:{}:{}:",self.vessel,self.minute))
                    .is_some_and(|n|n.parse::<u64>().is_ok()) {return false;}
            ("purchase",self.reference.as_str())
        };
        (0..=w.clock.snapshot().total_minutes).contains(&self.minute)
            && w.ledger.payment_minute(&id)==Some(self.minute)
            && w.ledger.posted_amount(&id,payer.account_id,&seller,kind,reference).is_some_and(|n|n>0)
    }

    fn valid(&self,w:&InitialWorld)->bool {
        if !self.paid(w){return false;}
        let Some(dep)=self.departed else{return self.watch.is_none() && self.returned.is_none()};
        if dep<self.minute/MINUTES_PER_DAY || dep>w.clock.current_day(){return false;}
        let Some(watch)=&self.watch else{return self.returned.is_none()};
        let Some(r)=catalogue().ok().and_then(|c|c.routes.get(&watch.edge)) else{return false};
        if r.sea_zones.is_empty() || watch.day<=dep || watch.day>w.clock.current_day()
            || watch.ticket==Some(0) || self.returned.is_some_and(|d|d<=watch.day || d>w.clock.current_day())
            || !TOPICS.contains(&watch.subject.as_str()) || (watch.subject=="ocean_cruisers")!=watch.offshore.is_some()
            || !w.service_observation_allowed(&self.owner,&watch.subject,watch.day)
        {return false;}
        match watch.subject.as_str() {
            "ocean_cruisers"=>!self.oil && watch.ticket.is_some() && w.cruiser_lane(&watch.edge)
                && watch.offshore.as_ref().is_some_and(|p|p.valid(w,&self.owner,watch))
                && (w.naval_fleets()[&self.vessel].ships.cruisers>0 || w.commissioned_destroyer(&self.vessel)),
            "ocean_submarines"=>self.oil && watch.ticket.is_some() && w.naval_shipyard_orders().get(&self.vessel)
                .is_some_and(|o|o.port_id==r.from_port_id || o.port_id==r.to_port_id),
            "active_sonar"|"convoy_escort"=>!self.oil && watch.ticket.is_some() && w.commissioned_destroyer(&self.vessel)
                && (watch.subject!="active_sonar" || w.technology_known_by(&self.owner,"convoy_escort",watch.day)),
            "destroyers"=>!self.oil && watch.ticket.is_none() && w.naval_fleets()[&self.vessel].ships.escorts>0,
            "coastal_submarines"=>!self.oil && watch.ticket.is_some(),
            _=>false,
        }
    }
}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Log {
    current:BTreeMap<String,Sortie>,
    rows:BTreeMap<String,BTreeMap<String,Vec<Sortie>>>,
}
impl Log {
    pub(super) fn empty(&self)->bool {self.current.is_empty() && self.rows.is_empty()}
    pub(super) fn mastered(&self,owner:&str,id:&str,day:i64)->bool {
        self.rows.get(owner).and_then(|r|r.get(id)).is_some_and(|v|v.len()==COUNT && v[COUNT-1].returned.is_some_and(|d|d<=day))
    }
    pub(super) fn observations(&self,owner:&str)->impl Iterator<Item=(&str,usize,u32)> {
        self.rows.get(owner).into_iter().flat_map(|r|r.iter()).filter_map(|(id,v)|
            Some((id.as_str(),v.len(),v.last()?.returned?.try_into().ok()?)))
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.current.values().chain(self.rows.values().flat_map(|r|r.values().flatten())).map(Sortie::receipt)
    }
}

impl InitialWorld {
    pub(super) fn pending_naval_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        self.technology_v2.sea_trials.rows.get(owner).and_then(|r|r.get(id)).is_some_and(|v|
            v.len()+1==COUNT && v.last().and_then(|s|s.returned).is_some_and(|d|
                (0..=crate::formal_bootstrap::ai::REVIEW_DAYS).contains(&(day-d)))
            && v.iter().all(|s|!self.ledger.disputed(&s.receipt())))
    }

    pub(in crate::formal_bootstrap) fn log_naval_bunker(&mut self,id:&str,port:&str,reference:&str,qty:u64) {
        let Some(p)=catalogue().ok().and_then(|c|c.ports.get(port)) else{return};
        let Some(f)=self.naval_fleets().get(id) else{return};
        if qty<f.daily_coal_milli() || f.ships.combat_power()==0 {return;}
        let unit=self.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit);
        let Some(m)=self.macro_economy.markets().get(unit) else{return};
        let entry=Sortie{owner:f.government.clone(),vessel:id.into(),market:m.id.clone(),reference:reference.into(),
            oil:false,minute:self.clock.snapshot().total_minutes,departed:None,watch:None,returned:None};
        if entry.paid(self){self.technology_v2.sea_trials.current.insert(id.into(),entry);}
    }

    pub(in crate::formal_bootstrap) fn log_boat_bunker(&mut self,key:&str,owner:&str,market:&str,reference:&str,minute:i64) {
        if !self.is_coastal_contract(key){return;}
        let entry=Sortie{owner:owner.into(),vessel:key.into(),market:market.into(),reference:reference.into(),
            oil:true,minute,departed:None,watch:None,returned:None};
        if entry.paid(self){self.technology_v2.sea_trials.current.insert(key.into(),entry);}
    }

    pub(in crate::formal_bootstrap) fn log_naval_departure(&mut self,id:&str){
        if !self.technology_v2.sea_trials.current.contains_key(id){return;}
        let f=&self.naval_fleets()[id];
        let Some(v)=f.voyage.as_ref() else{return};
        if matches!(f.station,NavalStation::Port(_)) && matches!(v.destination,NavalStation::Sea{..})
            && f.embarked_army.is_none() && f.fuel_milli>=f.daily_coal_milli() {
            let departure=v.departure_day;
            self.technology_v2.sea_trials.current.get_mut(id).unwrap().departed.get_or_insert(departure);
        }
    }

    fn note_naval_watch(&mut self,id:&str,topic:&str,edge:&str,ticket:Option<u64>){
        let Some(s)=self.technology_v2.sea_trials.current.get(id) else{return};
        let day=self.clock.current_day();
        let owner=&s.owner;
        if !s.departed.is_some_and(|dep|dep<day) || self.research_committed_from(owner,topic).is_some()
            || !self.service_observation_allowed(owner,topic,day) || self.technology_known_by(owner,topic,day)
            || self.ledger.disputed(&s.receipt()) || s.watch.as_ref().is_some_and(|w|
                TOPICS.iter().position(|&t|t==w.subject)<=TOPICS.iter().position(|&t|t==topic)) {return;}
        let offshore=if topic=="ocean_cruisers" {
            let Some(p)=ticket.and_then(|t|Passage::observe(self,owner,t,edge)) else{return};
            if p.at/MINUTES_PER_DAY!=day {return;}
            Some(p)
        }else{None};
        self.technology_v2.sea_trials.current.get_mut(id).unwrap().watch=Some(Watch{subject:topic.into(),edge:edge.into(),ticket,day,offshore});
    }

    pub(in crate::formal_bootstrap) fn log_coastal_search(&mut self,key:&str,edge:&str,dep:i64,ticket:Option<u64>){
        let Some(s)=self.technology_v2.sea_trials.current.get_mut(key) else{return};
        s.departed=Some(dep);
        if ticket.is_some(){self.note_naval_watch(key,"ocean_submarines",edge,ticket);}
    }

    pub(in crate::formal_bootstrap) fn log_submarine_contact(&mut self,id:&str,ticket:u64,edge:&str){
        if self.convoy_ticket(id)==Some(ticket){self.note_naval_watch(id,"active_sonar",edge,Some(ticket));}
    }

    pub(in crate::formal_bootstrap) fn log_naval_station(&mut self,id:&str){
        if !self.technology_v2.sea_trials.current.get(id).is_some_and(|s|s.departed.is_some()){return;}
        let f=&self.naval_fleets()[id];
        if f.voyage.is_some(){return;}
        let NavalStation::Sea{route_id,zone}=&f.station else{self.accept_naval_return(id);return};
        if f.effective_power()==0 || f.embarked_army.is_some(){return;}
        let edge=route_id.clone();
        let owner=&f.government;
        let at=self.transport.migration_clock();
        let Some(home)=catalogue().ok().and_then(|c|c.ports.get(&f.home_port_id)) else{return};
        let mut domestic=None;
        let mut offshore=None;
        let cruiser_trial=(f.ships.cruisers>0 || self.commissioned_destroyer(id)) && self.cruiser_lane(&edge);
        let mut coastal=None;
        for leg in self.transport.reserved_legs(&edge).filter(|l|l.moving){
            if self.merchant_zone(leg.id,&edge,at)!=Some(zone.as_str()) {continue;}
            if self.hostile_sailing(owner,leg.id){
                if self.transport.coastal_contact_at(leg.id,&edge,&home.transport_node_id,at){coastal=Some(leg.id);}
            }else if self.domestic_merchant(owner,leg.id){
                domestic=Some(leg.id);
                // Same sea zone and more than a day's steaming from either terminus.
                if cruiser_trial && self.transport.convoy_leg(leg.id,&edge).is_some_and(|(start,end,_)|
                    at-start>MINUTES_PER_DAY && end-at>MINUTES_PER_DAY) {offshore=Some(leg.id);}
            }
        }
        let escort=f.ships.escorts>0;
        if domestic.is_some() && self.commissioned_destroyer(id){self.note_naval_watch(id,"convoy_escort",&edge,domestic);}
        if offshore.is_some(){self.note_naval_watch(id,"ocean_cruisers",&edge,offshore);}
        if coastal.is_some(){self.note_naval_watch(id,"coastal_submarines",&edge,coastal);}
        if escort {self.note_naval_watch(id,"destroyers",&edge,None);}
    }

    pub(in crate::formal_bootstrap) fn accept_naval_return(&mut self,id:&str){
        let Some(mut s)=self.technology_v2.sea_trials.current.remove(id) else{return};
        let Some(watch)=s.watch.as_ref() else{return};
        let topic=watch.subject.clone();
        let owner=s.owner.clone();
        let day=self.clock.current_day();
        s.returned=Some(day);
        if !s.valid(self) || self.ledger.disputed(&s.receipt())
            || self.research_committed_from(&owner,&topic).is_some() || self.technology_known_by(&owner,&topic,day)
            || !self.service_observation_allowed(&owner,&topic,day){return;}
        let gap=i64::from(self.technologies()[&topic].research_days.div_ceil((COUNT-1) as u16));
        let rows=self.technology_v2.sea_trials.rows.entry(owner).or_default();
        if rows.values().any(|v|v.last().is_some_and(|e|e.returned==Some(day))){return;}
        if let Some(ticket)=s.watch.as_ref().and_then(|w|w.ticket) {
            if rows.values().flatten().any(|e|e.watch.as_ref().is_some_and(|w|w.ticket==Some(ticket))){return;}
        }
        let v=rows.entry(topic.clone()).or_default();
        if v.len()>=COUNT || v.last().is_some_and(|e|day-e.returned.unwrap()<gap || s.departed<e.returned)
            || v.iter().any(|e|self.ledger.disputed(&e.receipt())) {return;}
        v.push(s);
    }

    pub(super) fn validate_naval_practice(&self)->io::Result<()> {
        let bad=||invalid("海军实付航次或分期观察无效");
        let log=&self.technology_v2.sea_trials;
        let mut receipts=BTreeSet::new();
        for (key,s) in &log.current {
            if &s.vessel!=key || s.returned.is_some() || !receipts.insert(s.receipt()) || !s.valid(self){return Err(bad());}
        }
        for (owner,rows) in &log.rows {
            if rows.is_empty(){return Err(bad());}
            let mut dates=BTreeSet::new();
            let mut tickets=BTreeSet::new();
            for (topic,v) in rows {
                if !TOPICS.contains(&topic.as_str()) || v.is_empty() || v.len()>COUNT{return Err(bad());}
                let paid=self.research_committed_from(owner,topic);
                if paid.is_some() && v.len()==COUNT{return Err(bad());}
                let gap=i64::from(self.technologies()[topic].research_days.div_ceil((COUNT-1) as u16));
                let mut previous=None;
                for s in v {
                    let Some(day)=s.returned else{return Err(bad())};
                    if &s.owner!=owner || !receipts.insert(s.receipt()) || !dates.insert(day) || !s.valid(self)
                        || s.watch.as_ref().is_none_or(|w|&w.subject!=topic || w.ticket.is_some_and(|t|!tickets.insert(t)))
                        || paid.is_some_and(|d|d<day) || !self.service_observation_allowed(owner,topic,day)
                        || previous.is_some_and(|d|day-d<gap || s.departed<Some(d)){return Err(bad());}
                    previous=Some(day);
                }
            }
        }
        Ok(())
    }
}
