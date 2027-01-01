// The hospital owns the vehicle. Collection and delivery each include an
// empty leg. A held return keeps its original passengers, crew and fuel.
use super::*;
use crate::transport::{TransportMode,operations::{Plan,Traffic}};
use crate::formal_ledger::TRANSPORT_ACCOUNT;

pub(super) const TRAIN:&str="ambulance_trains";
pub(super) const MOTOR:&str="motor_ambulance";
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
pub(super) enum Vehicle { Train,Car }
#[derive(Clone,Copy,Debug,PartialEq,Serialize,Deserialize)]
pub(super) enum Task { Collect,Retry,Send,Empty }
use Task::*;
impl Task{
    fn outbound(self)->bool{matches!(self,Collect|Send)}
    fn releasing(self)->bool{matches!(self,Send|Empty)}
    pub(super) fn label(self)->&'static str{
        match self{Collect=>"空车出站接员",Retry=>"留置车载员续返",Send=>"送回原队并空返",Empty=>"留置空车续返"}
    }
}
impl Vehicle{
    pub(super) fn id(self)->&'static str{match self{Self::Train=>TRAIN,Self::Car=>MOTOR}}
    pub(super) fn label(self)->&'static str{match self{Self::Train=>"伤员车厢",Self::Car=>"汽车救护车"}}
    pub(super) fn mode(self)->TransportMode{match self{Self::Train=>TransportMode::Rail,Self::Car=>TransportMode::Road}}
    pub(super) fn levels(self)->u8{match self{Self::Train=>4,Self::Car=>2}}
    pub(super) fn shifts(self)->u8{match self{Self::Train=>15,Self::Car=>8}}
    pub(super) fn capacity(self)->u8{match self{Self::Train=>12,Self::Car=>2}}
    pub(super) fn slot(self)->usize{match self{Self::Train=>0,Self::Car=>1}}
    pub(super) fn built(self)->u8{1+self.levels()+self.shifts()}
    pub(super) fn next(self,n:u8)->Option<Work>{
        if n==0{Some(Bay(self))}else if n<=self.levels(){Some(Course(self,n))}
        else if n<self.built(){Some(Assemble(self,n-self.levels()))}else{None}
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Route{
    pub(super) edge:String,pub(super) station:String,
    first:i64,last:i64,first_due:i64,last_due:i64,
}
#[derive(Copy,Clone,PartialEq,Serialize,Deserialize)]
enum State{Moving,Held,Home}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Journey{
    pub(super) out:Option<u64>,pub(super) back:u64,state:State,joined:Option<i64>,
}
impl Journey{
    pub(super) fn new(out:Option<u64>,back:u64)->Self{Self{out,back,state:State::Moving,joined:None}}
    pub(super) fn refund(&self)->Option<String>{
        (self.state==State::Held).then(||format!("ambulance-refund:{}",self.back))
    }
}
impl Route{
    pub(super) fn fares(&self)->Option<i64>{
        if self.first<0 || self.last<=0{return None;}
        self.first.checked_add(self.last)
    }
    pub(super) fn paid_legs(&self)->[i64;2]{[self.first,self.last]}
}
impl Duty{
    fn active_trip(&self)->bool{
        match self.ticket.job{
            Inpatient(..)=>true,
            Ride(_,task,..)=>self.journey.as_ref().is_some_and(|j|!task.releasing() || j.state!=State::Home || j.joined.is_none()),
            _=>false,
        }
    }
    fn frozen(&self)->u64{
        match self.ticket.job{
            Inpatient(_,n)=>u64::from(n),
            Ride(_,_,n,_) if self.journey.as_ref().is_some_and(|j|j.joined.is_none())=>u64::from(n),
            _=>0,
        }
    }
    pub(super) fn transport_note(&self)->Option<String>{
        let Ride(v,t,n,_)=self.ticket.job else{return None;};
        let j=self.journey.as_ref()?;
        let status=match j.state{State::Held=>"受阻候返",State::Moving=>"在途",State::Home=>"车已回站"};
        Some(format!("{} {} · {} {} · {} · {} · {}人{} · 返票{}",self.ticket.site.station,self.ticket.army,
            v.label(),t.label(),self.ticket.route.as_ref()?.station,status,n,
            if j.joined.is_some(){"已归队"}else if t.releasing(){"待会合"}else{"未归队"},j.back))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap::army) fn away_wounded(&self,id:&str)->u64{
        self.armies.care.posts.log.values().filter_map(|v|v.last())
            .find(|r|r.ticket.army==id && r.frozen()>0).map_or(0,Duty::frozen)
    }
    pub(in crate::formal_bootstrap) fn carriage_ids(&self)->impl Iterator<Item=u64>+'_{
        self.armies.care.posts.log.values().filter_map(|v|v.last()?.journey.as_ref())
            .filter(|j|j.state==State::Moving).flat_map(|j|j.out.into_iter().chain([j.back]))
    }
    fn pickup_post(&self,id:&str)->Option<&str>{
        let a=self.armies.units.get(id)?;
        let o=&a.government;
        if !self.home_commands_army(a) || a.destination.is_some() || !self.army_supplied_by_home(a)
            || !matches!(a.supply,ArmySupply::Connected) || self.army_unavailable_for_land(id)
            || self.military_refuses_orders(id) || self.armies.engaged(id) || self.army_enemy(id).is_some()
            || self.armies.pending.contains(id) || self.army_detained(id) || !self.military_counter_public(a){return None;}
        let d=self.deployed_district(a)?;
        let station=self.controlled_logistics_station(o,d,a.point)?;
        self.medical_terminal(o,station)?;
        let p=self.place_coordinates(station)?;
        (ground_distance_metres(p,a.point)<=500. && self.administrative_opening.land_segment(p,a.point).ok()?).then_some(station)
    }
    fn medical_terminal(&self,o:&str,station:&str)->Option<()>{
        let d=self.administrative_opening.station_district(self.transport.network(),station)?;
        let area=self.administration().get(d)?;
        self.validate_concession_entry(o,self.place_coordinates(station)?).ok()?;
        (!area.contested && area.occupation==crate::administrative::Occupation::Unoccupied
            && self.fiscal_district_owner(d)==Some(o) && self.supply_controller(d)==Some(o)).then_some(())
    }
    fn carriage_mass(&self,v:Vehicle,n:u8,oil:i64)->Option<u32>{
        // The railway bill fits 1.2 standard sets and lumber. The car uses
        // the existing road chassis tare. Crew and patients count separately.
        let kg=match v{
            Vehicle::Train=>self.macro_economy.truck_payload_grams("railway_equipment",1)?*12/10+1600+5*80,
            Vehicle::Car=>3500+3*80,
        };
        u32::try_from(kg+80*i64::from(n)+oil).ok()
    }
    fn ambulance_leg(&self,v:Vehicle,edge:&str,from:&str,to:&str,at:i64,n:u8,oil:i64)->Option<Plan>{
        let kg=self.carriage_mass(v,n,oil)?;
        match v{
            Vehicle::Train=>self.transport.flatcar_route(edge,from,to,at,kg),
            Vehicle::Car=>self.transport.recovery_road(edge,from,to,kg.div_ceil(1000),at,kg),
        }
    }
    fn run_oil(&self,v:Vehicle,edge:&str)->Option<i64>{
        if v==Vehicle::Train{return Some(0);}
        Some((3*self.transport.road_metres(edge)?+9999)/10000)
    }
    fn medical_pair(&self,s:&Site,station:&str,edge:&str,day:i64,v:Vehicle,t:Task,n:u8)->Option<(Route,Option<Plan>,Plan)>{
        self.medical_terminal(&s.owner,&s.station)?;
        self.medical_terminal(&s.owner,station)?;
        let at=day.checked_mul(DAY)?;
        let oil=self.run_oil(v,edge)?;
        let out=if t.outbound(){
            Some(self.ambulance_leg(v,edge,&s.station,station,at,if t==Send{n}else{0},2*oil)?)
        }else{None};
        let ready=out.as_ref().map_or(at,|p|p.arrival_minute()+30);
        let back=self.ambulance_leg(v,edge,station,&s.station,ready,if t.releasing(){0}else{n},oil)?;
        if back.arrival_minute()+30>at+480{return None;}
        let route=Route{edge:edge.into(),station:station.into(),first:out.as_ref().map_or(0,Plan::fare_centimes),
            last:back.fare_centimes(),first_due:out.as_ref().map_or(0,Plan::arrival_minute),last_due:back.arrival_minute()};
        Some((route,out,back))
    }
    pub(super) fn ward_plans(&self,q:&Ticket)->Option<(Option<Plan>,Plan)>{
        let Ride(v,t,n,_)=q.job else{return None;};
        let r=q.route.as_ref()?;
        let (route,a,b)=self.medical_pair(&q.site,&r.station,&r.edge,q.day,v,t,n)?;
        (route==*r).then_some((a,b))
    }
}
