// A district shop and a receiver belong to one army, not to a technology.
// One service visit buys fuel for four watches. Each transmission separately
// pays for the control station and occupies an eight-hour skilled shift.
use super::*;
#[path="group.rs"]
mod group;
#[path="liaison.rs"]
mod liaison;

const FIELD:&str="field_radio";
const VEHICLE:&str="vehicle_radio";

const GOODS:[&str;5]=["glass","copper","machinery","electricity_service","kerosene"];

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Radio {
    permits:BTreeMap<String,(Job,i64,String)>,
    log:BTreeMap<String,Vec<Shift>>,
    #[serde(skip)]
    held:BTreeMap<String,Quote>,
    #[serde(skip)]
    sending:BTreeMap<String,usize>,
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
enum Task { Bench, Gain, Pack, Service, Send, Mount, Patrol, Rally, Liaison }
impl Task {
    // Game quantities in thousandths of the market units, including
    // milli-sets for machinery. The receiver carries its own generator.
    fn lots(self)->[i64;5] {
        match self {
            Self::Bench=>[4,8,60,50,0], Self::Gain=>[2,2,3,20,0],
            Self::Pack=>[3,8,10,30,4], Self::Mount=>[4,12,16,40,4],
            Self::Service=>[1,1,1,10,4], Self::Send|Self::Patrol|Self::Rally|Self::Liaison=>[0,0,0,15,0],
        }
    }
    fn label(self)->&'static str {match self {
        Self::Bench=>"设真空台，封装整流管并检验单向导通",
        Self::Gain=>"装栅极，复核供电与信号放大",
        Self::Pack=>"装野战收发机，配煤油发电机及4班油料",
        Self::Mount=>"另装车台、减震架和4班油料",
        Self::Service=>"驻站换管、检修并补4班油料",
        Self::Send=>"供电发令，接收机耗1班油料",
        Self::Patrol=>"侦察监听，随车发报机耗1班油料，未见敌照付",
        Self::Liaison=>"地方联络，野战台耗1班油料",
        Self::Rally=>"集群联络，指挥车耗1班油料",
    }}
}
#[derive(Clone,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    day:i64,owner:String,army:String,station:String,center:String,task:Task,
    message:Option<Request>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    vehicle:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    patrol:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    group:Option<group::Group>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    contact:Option<liaison::Contact>,
}
// Existing station invoices predate the optional vehicle serial.
impl std::fmt::Debug for Job {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        let mut d=f.debug_struct("Job");
        d.field("day",&self.day).field("owner",&self.owner).field("army",&self.army)
            .field("station",&self.station).field("center",&self.center).field("task",&self.task).field("message",&self.message);
        if let Some(s)=&self.vehicle {d.field("vehicle",s);}
        if let Some(s)=&self.patrol {d.field("patrol",s);}
        if let Some(c)=&self.contact {d.field("contact",c);}
        if let Some(g)=&self.group {d.field("group",g);}
        d.finish()
    }
}
impl Job {
    fn scout(&self)->bool {self.vehicle.as_deref().is_some_and(|s|s.starts_with("scout:"))}
    fn range(&self)->f64 {if self.vehicle.is_some(){60_000.}else{40_000.}}
    fn batch(&self)->String{format!("army-set:{}:{}",self.owner,self.day)}
    fn key(&self,total:i64)->String{format!("motor:radio:{total}:{self:?}")}
    fn topic(&self)->&'static str{if self.contact.is_some(){"guerrilla_organization"}else if self.vehicle.is_some(){VEHICLE}else{FIELD}}
    fn lots(&self)->Vec<(&'static str,i64)> {
        GOODS.into_iter().zip(self.task.lots()).filter(|(_,n)|*n>0).collect()
    }
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shift {
    job:Job,market:String,pool:String,rate:i64,prices:Vec<i64>,received:Option<[f64;2]>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    scout_minute:Option<i64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    breach:Option<group::Breach>,
}
struct Quote {s:Shift,unit:String,d:AdminId,total:i64}
impl Shift {
    fn totals(&self)->Option<i64>{
        if !(1..=1_000_000).contains(&self.rate) || self.job.lots().len()!=self.prices.len(){return None;}
        self.prices.iter().try_fold(self.rate*8,|n,&p|n.checked_add(p).filter(|&sum|p>0 && sum<=MAX_AMOUNT))
    }
    fn ids(&self)->impl Iterator<Item=String>+'_{
        let b=self.job.batch();
        std::iter::once(b.clone()).chain(self.job.lots().into_iter().map(|(g,_)|g).chain(["pay"]).map(move |g|format!("{b}:{g}")))
    }
    fn clear(&self,w:&InitialWorld)->bool {self.ids().all(|s|!w.ledger.disputed(&s))}
    fn paid(&self,w:&InitialWorld,b:&str)->io::Result<bool>{
        let j=&self.job;
        let payer=format!("account:treasury:{}",j.owner);
        let worker=w.ledger.opening_class_account(&j.center,0)?;
        let seller=Ledger::market_account_id(&self.market);
        let pay=format!("{b}:pay");
        Ok(w.ledger.has_payment(&pay,&payer,&worker,self.rate*8,"wage",&format!("{:?}:{}",j,self.pool))
            && w.ledger.payment_minute(&pay)==Some(j.day*MINUTES_PER_DAY)
            && j.lots().into_iter().zip(&self.prices).all(|((g,_),&n)|{
                let k=format!("{b}:{g}");
                w.ledger.has_payment(&k,&payer,&seller,n,"goods",g)
                    && w.ledger.payment_minute(&k)==Some(j.day*MINUTES_PER_DAY)
            }))
    }
}
#[derive(Default)]
struct Kit{bench:bool,gain:bool,pack:bool,fuel:u8,cars:BTreeMap<String,u8>}
impl Kit{
    fn air_duty(&mut self)->bool{
        if !self.pack || self.fuel==0{return false;}
        self.fuel-=1;
        true
    }
    fn next(&self)->Option<Task>{
        if !self.bench {Some(Task::Bench)}
        else if !self.gain {Some(Task::Gain)}
        else if !self.pack {Some(Task::Pack)}
        else if self.fuel==0 {Some(Task::Service)}
        else {None}
    }
    fn add(&mut self,j:&Job)->bool {
        if let Some(s)=&j.vehicle{
            if !self.pack{return false;}
            return match (j.task,self.cars.get(s).copied()){
                (Task::Mount,None)|(Task::Service,Some(0))=>{self.cars.insert(s.clone(),4);true}
                (Task::Send|Task::Patrol|Task::Rally,Some(n)) if n>0 && (j.task==Task::Patrol)==j.scout()=>{self.cars.insert(s.clone(),n-1);true}
                _=>false,
            };
        }
        match j.task {
            Task::Send|Task::Liaison if self.pack && self.fuel>0=>self.fuel-=1,
            Task::Mount|Task::Send|Task::Patrol|Task::Rally|Task::Liaison=>return false,
            _ if self.next()!=Some(j.task)=>return false,
            Task::Bench=>self.bench=true,
            Task::Gain=>self.gain=true,
            Task::Pack|Task::Service=>{
                self.pack=true;
                self.fuel=4;
            }
        }
        true
    }
}
impl Radio {
    pub(super) fn recall(&mut self,id:&str){
        self.permits.retain(|_,(j,_,_)|!(j.army==id && (j.message.is_some() || j.contact.is_some())
            || j.group.as_ref().is_some_and(|g|j.army==id || g.names(id))));
        self.sending.remove(id);
    }
    pub(super) fn transmitting(&self,owner:&str)->bool{
        self.permits.get(owner).is_some_and(|(j,_,_)|j.message.is_some() || j.group.is_some())
            || self.held.get(owner).is_some_and(|q|q.s.job.message.is_some() || q.s.job.group.is_some())
    }
    pub(super) fn empty(&self)->bool {self.permits.is_empty() && self.log.is_empty()}
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {self.log.values().flatten().flat_map(Shift::ids)}
    fn kit(&self,w:&InitialWorld,owner:&str,id:&str)->Option<Kit>{
        if !self.log.contains_key(id){return Some(Kit::default());}
        self.replay_kit(w,owner,id,true)
    }
    // Replay duties in date order. Aircraft support is paid by the air
    // invoice, but consumes one real charge before the next shop visit.
    fn replay_kit(&self,w:&InitialWorld,owner:&str,id:&str,live:bool)->Option<Kit>{
        let mut kit=Kit::default();
        let mut days=w.air_set_days(id,owner).into_iter().peekable();
        for s in self.log.get(id).into_iter().flatten().filter(|s|s.job.owner==owner){
            while days.peek().is_some_and(|&day|day<s.job.day){
                days.next();
                if !kit.air_duty(){return None;}
            }
            if days.peek()==Some(&s.job.day) || live && !s.clear(w) || !kit.add(&s.job){return None;}
        }
        for _ in days{if !kit.air_duty(){return None;}}
        Some(kit)
    }
}

impl InitialWorld {
    fn radios(&self)->&Radio {&self.armies.motors.orders.radio}
    pub(in crate::formal_bootstrap::army) fn support_set_ready(&self,id:&str,o:&str,day:i64)->bool{
        self.receiver_crew(id,o) && self.technology_known_by(o,FIELD,day-1)
            && self.radios().kit(self,o,id).is_some_and(|k|k.fuel>0)
            && !self.radios().permits.contains_key(o) && !self.radios().held.contains_key(o)
            && !self.radios().log.values().any(|v|v.last().is_some_and(|s|s.job.day==day && s.job.owner==o))
    }
    pub(in crate::formal_bootstrap::army) fn support_set_paid(&self,id:&str,o:&str,day:i64)->bool{
        self.receiver_crew(id,o) && self.air_set_days(id,o).contains(&day) && self.radios().kit(self,o,id).is_some()
    }
    // The forward operator and the portable set went out with the column
    // before contact. No new radio may be acquired during the engagement.
    pub(in crate::formal_bootstrap::army) fn close_set_paid(&self,id:&str,o:&str,day:i64)->bool{
        let Some(a)=self.armies.units.get(id) else{return false;};
        let c=a.effective_composition();
        a.government==o && self.home_commands_army(a) && self.army_supplied_by_home(a)
            && !self.army_unavailable_for_land(id) && !self.military_refuses_orders(id)
            && a.condition.organization_bp>=7500 && c.infantry>0
            && self.army_specialist_limit(id).is_some_and(|n|n>c.artillery.saturating_add(c.armor))
            && self.support_set_record(id,o,day) && self.air_set_days(id,o).contains(&day)
            && self.radios().kit(self,o,id).is_some()
    }
    pub(in crate::formal_bootstrap::army) fn support_set_record(&self,id:&str,o:&str,day:i64)->bool{
        self.radios().log.get(id).is_some_and(|v|v.iter().any(|s|s.job.owner==o && s.job.day<day && s.job.task==Task::Pack))
            && !self.radios().log.values().flatten().any(|s|s.job.owner==o && s.job.day==day)
    }
    pub(in crate::formal_bootstrap::army::motor) fn scout_watches(&self)->BTreeSet<(i64,String)>{
        self.radios().log.values().flatten().filter(|s|s.job.task==Task::Patrol)
            .filter_map(|s|Some((s.job.day,s.job.vehicle.clone()?))).collect()
    }
    // Book both legs before departure. Do not release weight mid-trip if
    // the set subsequently runs down, or remove the kit during a dispute.
    pub(in crate::formal_bootstrap::army::motor) fn scout_set_kg(&self,id:&str,serial:&str,day:i64)->Option<u32>{
        let mut fuel=None;
        for s in self.radios().log.get(id).into_iter().flatten().take_while(|s|s.job.day<day)
            .filter(|s|s.job.vehicle.as_deref()==Some(serial)){
            match s.job.task{
                Task::Mount|Task::Service=>fuel=Some(4i64),
                Task::Patrol=>fuel=Some(fuel?.checked_sub(1)?),
                _=>return None,
            }
        }
        let Some(n)=fuel else{return Some(0);};
        let mut grams=0;
        for (g,k) in GOODS.into_iter().zip(Task::Mount.lots()){
            if g=="electricity_service"{continue;}
            let units=if g=="kerosene"{n}else{k};
            if units>0{grams+=self.macro_economy.truck_payload_grams(g,units)?;}
        }
        u32::try_from((grams+999)/1000).ok()
    }
    pub(in crate::formal_bootstrap::army::motor) fn receive_scout_watch(&mut self,id:&str,serial:&str,day:i64,pos:[f64;2]){
        let Some(s)=self.radios().log.get(id).and_then(|v|v.last()) else{return;};
        let j=&s.job;
        if j.day!=day || day!=self.clock.current_day() || j.task!=Task::Patrol || s.received.is_some()
            || j.vehicle.as_deref()!=Some(serial) || !self.authorized_set(j) || !self.receiver_crew(id,&j.owner)
            || self.radios().kit(self,&j.owner,id).is_none()
            || self.place_coordinates(&j.station).is_none_or(|p|ground_distance_metres(p,pos)>j.range()
                || ground_distance_metres(p,self.armies.units[id].point)>1500.){return;}
        let at=self.clock.snapshot().total_minutes;
        let active=self.armies.motors.orders.radio.log.get_mut(id).unwrap().last_mut().unwrap();
        active.received=Some(pos);
        active.scout_minute=Some(at);
    }
    pub(in crate::formal_bootstrap::army::motor) fn scout_watch_received(&self,id:&str,serial:&str,day:i64,minute:i64)->bool{
        self.radios().log.get(id).is_some_and(|v|v.iter().rev().find(|s|s.job.day==day).is_some_and(|s|
            s.job.task==Task::Patrol && s.job.vehicle.as_deref()==Some(serial) && s.received.is_some()
                && s.scout_minute==Some(minute) && self.radios().kit(self,&s.job.owner,id).is_some()))
    }
    fn receiver_crew(&self,id:&str,owner:&str)->bool{
        let Some(a)=self.armies.units.get(id) else{return false;};
        let c=a.effective_composition();
        a.government==owner && self.home_commands_army(a) && self.army_supplied_by_home(a)
            && !self.army_unavailable_for_land(id) && !self.military_refuses_orders(id)
            && !self.armies.engaged(id) && !self.armies.pending.iter().any(|k|k==id)
            && a.condition.organization_bp>=7500 && c.infantry>0
            && self.army_specialist_limit(id).is_some_and(|n|n>c.artillery.saturating_add(c.armor))
    }

    fn radio_job(&self,id:&str,day:i64,message:Option<Request>)->Option<Job>{
        self.set_job(id,day,message,None)
    }
    fn car_job(&self,id:&str,day:i64,message:Option<Request>)->Option<Job>{
        let vehicle=self.radio_hull(id,day)?;
        self.set_job(id,day,message,Some(vehicle))
    }
    fn scout_job(&self,id:&str,day:i64)->Option<Job>{
        let (serial,_)=self.scout_set_candidate(id,day)?;
        self.set_job(id,day,None,Some(serial))
    }
    fn set_job(&self,id:&str,day:i64,message:Option<Request>,vehicle:Option<String>)->Option<Job>{
        self.station_job(id,day,message,vehicle,false)
    }
    fn station_job(&self,id:&str,day:i64,message:Option<Request>,vehicle:Option<String>,reserves:bool)->Option<Job>{
        let a=self.armies.units.get(id)?;
        let o=&a.government;
        if !self.receiver_crew(id,o) || !(self.runner_supplied(a,day-1)
            || self.clock.current_day()==day-1 && self.runner_supplied(a,day-2)){return None;}
        let station=&a.recruiting_place;
        let origin=self.place_coordinates(station)?;
        let direct=format!("market:center:{station}");
        let center=if self.macro_economy.local.contains_key(&direct){direct}
            else{self.stock_center(self.market_unit_at(station)?,station)};
        if self.supply_controller(a.district)!=Some(o.as_str()) || self.fiscal_district_owner(a.district)!=Some(o.as_str())
            || self.administration().get(a.district)?.contested || self.validate_concession_entry(o,origin).is_err()
            || self.administrative_opening.station_district(self.transport.network(),station)!=Some(a.district){return None;}
        let kit=self.radios().kit(self,o,id)?;
        if vehicle.is_some() && !kit.pack{return None;}
        let known=|t:&str|self.technology_known_by(o,t,day-1);
        let distance=ground_distance_metres(origin,a.point);
        let mut patrol=None;
        let mut group=None;
        let task=if let Some(q)=&message{
            if q.army!=id || q.owner!=*o || q.day!=day || q.station!=*station || q.center()!=center
                || !self.dispatch_permitted(q,day-1) || !known(FIELD) {return None;}
            if let Some(serial)=&vehicle{
                if kit.cars.get(serial).copied().unwrap_or(0)==0 || distance>60_000. || !known(VEHICLE){return None;}
                let end=self.land_march_point(q.old).ok()??;
                let (p,arrived)=march_leg(a.point,end,MARCH_LEG_METRES as f64);
                if arrived || ground_distance_metres(origin,p)>60_000.
                    || !self.administrative_opening.land_segment(a.point,p).ok()?{return None;}
            }else if kit.fuel==0 || distance>40_000.{return None;}
            Task::Send
        } else if a.destination.is_some(){
            let serial=vehicle.as_ref()?;
            if serial.starts_with("scout:") || distance>60_000. || kit.cars.get(serial).copied().unwrap_or(0)==0{return None;}
            group=Some(self.plan_group(id,day,origin,reserves)?);
            Task::Rally
        } else {
            if a.destination.is_some() || distance>1500. || self.deployed_district(a)!=Some(a.district)
                || self.tow_path(o,origin,a.point).is_none(){return None;}
            if let Some(serial)=&vehicle{
                if serial.starts_with("scout:"){patrol=self.scout_set_candidate(id,day)?.1;}
                if patrol.is_some() {
                    if kit.cars.get(serial).copied().unwrap_or(0)==0{return None;}
                    Task::Patrol
                }else{
                    match kit.cars.get(serial){None=>Task::Mount,Some(0)=>Task::Service,_=>return None}
                }
            }else{kit.next()?}
        };
        Some(Job{day,owner:o.clone(),army:id.into(),station:station.clone(),center,task,message,vehicle,patrol,group,contact:None})
    }

    fn radio_quote(&self,j:Job,live:bool)->Option<Quote>{
        let a=self.armies.units.get(&j.army)?;
        let day=j.day;
        if !self.local_utility_shift(&j.center,if live{day}else{day-1}){return None;}
        let node=self.macro_economy.local.get(&j.center)?;
        let pool=self.field_driver(&j.center,a.district,day)?;
        if j.task==Task::Patrol && !self.scout_spares_operator(j.vehicle.as_deref()?,&pool){return None;}
        let rate=node.paid_sector_work(day*MINUTES_PER_DAY)[1].0?;
        let mut prices=Vec::new();
        for (g,n) in j.lots(){
            if self.org_registry.allocation.stopped(&j.owner,g) || self.org_registry.allocation.stopped(&j.army,g){return None;}
            if g=="electricity_service" && live && self.macro_economy.public_kwh(&j.center)<n{return None;}
            prices.push(if !live && g=="electricity_service" {
                node.goods.get(g)?.price_centimes.checked_mul(n)?.checked_add(999)?/1000
            }else{self.macro_economy.construction_input_quote(&node.unit,&j.center,g,n).ok()?});
        }
        let market=self.macro_economy.markets().get(&node.unit)?.id.clone();
        let s=Shift{job:j,market,pool,rate,prices,received:None,scout_minute:None,breach:None};
        Some(Quote{total:s.totals()?,s,unit:node.unit.clone(),d:a.district})
    }

    pub(in crate::formal_bootstrap) fn radio_topic(&self,owner:&str)->Option<&'static str>{
        let day=self.clock.current_day()+1;
        if crate::calendar::date_at_day(day-1).0<1917{return None;}
        self.armies.units.iter().filter(|(_,a)|a.government==owner && a.destination.is_none())
            .find_map(|(id,_)|{
                if !self.technology_known_by(owner,VEHICLE,day-1) && crate::calendar::date_at_day(day-1).0>=1933
                    && self.scout_job(id,day).or_else(||self.car_job(id,day,None))
                        .and_then(|j|self.radio_quote(j,false)).is_some(){return Some(VEHICLE);}
                let j=self.radio_job(id,day,None)?;
                let t=match j.task {
                    Task::Bench=>"thermionic_diode",
                    Task::Gain=>"thermionic_triode",
                    Task::Pack=>FIELD,
                    _=>return None,
                };
                if self.technology_known_by(owner,t,day-1){return None;}
                self.radio_quote(j,false).map(|_|t)
            })
    }

    pub(in crate::formal_bootstrap) fn radio_record(&self,o:&str,id:&str,day:i64)->bool{
        self.radios().log.values().flatten().any(|s|s.job.owner==o && s.job.day<=day
            && (id==FIELD && s.job.task==Task::Gain || matches!(id,VEHICLE|"guerrilla_organization"|"air_ground_radio"|"air_warning_radar") && s.job.task==Task::Pack))
    }

    pub(in crate::formal_bootstrap::army) fn radar_operator(&self,o:&str,d:AdminId,day:i64)->bool {
        self.radios().log.iter().any(|(id,log)|log.iter().any(|s|s.job.owner==o && s.job.day<day
            && s.job.task==Task::Pack && s.clear(self)
            && self.administrative_opening.station_district(self.transport.network(),&s.job.station)==Some(d))
            && self.radios().kit(self,o,id).is_some_and(|k|k.pack))
    }

    fn authorized_set(&self,j:&Job)->bool {
        let manual=self.player_directs(&j.owner);
        let tech=match j.task {Task::Bench=>"thermionic_diode",Task::Gain=>"thermionic_triode",_=>j.topic()};
        self.technology_known_by(&j.owner,tech,j.day-1)
            && (j.task!=Task::Gain || self.technology_known_by(&j.owner,"thermionic_diode",j.day-1))
            && self.public_works_authorized(&j.owner,manual.then_some(self.player.as_str()))
            && !self.military_pay_overdue(&j.owner)
            && (manual && self.player_commands_army(&j.army) || !manual && !self.player_commands_army(&j.army)
                && !self.government_cabinet(&j.owner).is_some_and(|g|g.leader.as_ref()==Some(&self.player))
                && !self.fiscal_standing(&j.owner).is_some_and(|s|s.under_pressure)
                && !self.armies.directives.contains_key(&j.army)
                && (matches!(j.task,Task::Bench|Task::Gain|Task::Pack|Task::Mount)
                    || self.declared_opponent(&j.owner).is_some()))
    }
    fn radio_options(&self,o:&str,day:i64)->Vec<Quote>{
        let mut out=Vec::new();
        if crate::calendar::date_at_day(day-1).0<1917 || !self.technology_known_by(o,"thermionic_diode",day-1){return out;}
        if self.radios().log.values().flatten().any(|s|s.job.owner==o && s.job.task==Task::Pack)
            && !self.armies.motors.orders.permits.contains_key(o) && !self.armies.motors.orders.active.contains_key(o){
            for q in self.runner_options(o,day,self.player_directs(o),true) {
                let id=q.army.clone();
                if let Some(x)=self.radio_job(&id,day,Some(q)).filter(|j|self.authorized_set(j))
                    .and_then(|j|self.radio_quote(j,false)){out.push(x);}
            }
            if self.technology_known_by(o,VEHICLE,day-1){
                for q in self.runner_options(o,day,self.player_directs(o),true) {
                    let id=q.army.clone();
                    if let Some(x)=self.car_job(&id,day,Some(q)).filter(|j|self.authorized_set(j))
                        .and_then(|j|self.radio_quote(j,false)){out.push(x);}
                }
            }
        }
        for (id,a) in &self.armies.units{
            if a.government!=o{continue;}
            if a.destination.is_some(){
                if self.technology_known_by(o,"armoured_formations",day-1){
                    if let Some(x)=self.car_job(id,day,None).filter(|j|self.authorized_set(j))
                        .and_then(|j|self.radio_quote(j,false)){out.push(x);}
                }
                continue;
            }
            if let Some(x)=self.scout_job(id,day).filter(|j|self.authorized_set(j))
                .and_then(|j|self.radio_quote(j,false)){out.push(x);}
            if let Some(x)=self.radio_job(id,day,None).filter(|j|self.authorized_set(j))
                .and_then(|j|self.radio_quote(j,false)){out.push(x);}
            if let Some(x)=self.car_job(id,day,None).filter(|j|self.authorized_set(j))
                .and_then(|j|self.radio_quote(j,false)){out.push(x);}
        }
        if self.technology_known_by(o,"guerrilla_organization",day-1){
            out.extend(self.contact_bids(o,day).into_iter().filter(|q|self.authorized_set(&q.s.job)));
        }
        out.sort_by_key(|q|if q.s.job.message.is_some(){0}else if q.s.job.task==Task::Rally{1}else{2});
        out
    }
    pub(in crate::formal_bootstrap) fn radio_shifts(&self)->impl Iterator<Item=&String>{
        self.radios().held.values().map(|q|&q.s.pool)
    }
    pub(in crate::formal_bootstrap) fn reserve_radio(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        let permits=std::mem::take(&mut self.armies.motors.orders.radio.permits);
        if crate::calendar::date_at_day(day-1).0<1917{return;}
        let mut states=permits.keys().cloned().collect::<BTreeSet<_>>();
        for a in self.armies.units.values(){
            if !self.player_directs(&a.government){
                states.insert(a.government.clone());
            }
        }
        for o in states{
            let p=permits.get(&o);
            if self.player_directs(&o)!=p.is_some(){continue;}
            let choices=self.radio_options(&o,day);
            for q in choices{
                if q.s.job.contact.is_some() && !self.valid_contact(&q.s.job,true) {continue;}
                if p.is_some_and(|(j,cap,signer)|*j!=q.s.job || *cap<q.total || signer!=&self.player)
                    || self.yard_shifts().any(|pool|pool==&q.s.pool) {continue;}
                let Some(input)=local.get_mut(&q.s.job.center) else{continue;};
                let required=if q.s.job.task==Task::Patrol{4.}else{1.};
                if input.resources.combine_drivers.contains(&q.s.pool) || input.people*input.classes[0]<required
                    || !self.macro_economy.reserve_motor_hours(&q.s.job.center,day,input,q.d,8){continue;}
                self.armies.motors.orders.radio.held.insert(o,q);
                break;
            }
        }
    }

    pub(in crate::formal_bootstrap) fn settle_radio(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        for (o,hold) in std::mem::take(&mut self.armies.motors.orders.radio.held){
            let j=&hold.s.job;
            let input=local.get_mut(&j.center).ok_or_else(||invalid("radio shift market"))?;
            let hours=input.resources.district_budget(hold.d).ok_or_else(||invalid("radio shift district"))?;
            *hours+=8.;
            input.hours+=8.;
            let current=if j.contact.is_some(){self.renew_contact(j)}
                else if j.scout(){self.scout_job(&j.army,day)}
                else if j.vehicle.is_some(){self.car_job(&j.army,day,j.message.clone())}
                else{self.radio_job(&j.army,day,j.message.clone())};
            if input.resources.combine_drivers.contains(&hold.s.pool) || !self.authorized_set(j)
                || current.as_ref()!=Some(j){continue;}
            let Some(q)=self.radio_quote(j.clone(),true) else{continue;};
            if q.total>hold.total || q.s.pool!=hold.s.pool || q.d!=hold.d || q.s.market!=hold.s.market{continue;}
            let batch=j.batch();
            let Some(a)=self.ledger.default_account(&o) else{continue;};
            let Ok(worker)=self.ledger.opening_class_account(&j.center,0) else{continue;};
            let seller=Ledger::market_account_id(&q.s.market);
            let wage=q.s.rate*8;
            let cost=q.total-wage;
            let free=i128::from(self.discretionary_cash(&o))-i128::from(self.wages.unpaid_for(a.account_id));
            if q.total>a.available || i128::from(q.total)>free/if self.player_directs(&o){1}else{28}
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<cost
                || self.macro_economy.local[&j.center].receipts_due>MAX_AMOUNT-cost
                || q.s.ids().any(|k|self.ledger.retired_order(&k) || self.ledger.has_payment_batch(&k) || self.ledger.payment(&k).is_some()){continue;}
            if let Err(e)=self.review_budget_bill(&o,Bill::Army(1)){
                if is_veto(&e){continue;}return Err(e);
            }
            let payer=self.ledger.treasury_account(&o)?;
            let lots=j.lots();
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&q.unit,&j.center,&lots,|prices|{
                if prices!=q.s.prices.as_slice(){return Err(invalid("radio inputs changed"));}
                let ids=lots.iter().map(|(g,_)|format!("{batch}:{g}")).collect::<Vec<_>>();
                let pay=format!("{batch}:pay");
                let reference=format!("{:?}:{}",j,q.s.pool);
                let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&reference}];
                for (((g,_),id),&amount) in lots.iter().zip(&ids).zip(prices){
                    legs.push(PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g});
                }
                ledger.with_market_seller(&q.s.market,|l|l.batch_payment(&batch,&legs,day*MINUTES_PER_DAY,&BTreeMap::new()))
            })?;
            *input.resources.district_budget(q.d).unwrap()-=8.;
            input.hours-=8.;
            let b=&mut self.armies.motors.orders.radio;
            let log=b.log.entry(j.army.clone()).or_default();
            if j.message.is_some(){b.sending.insert(j.army.clone(),log.len());}
            log.push(q.s);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap::army) fn expecting_signal(&self,id:&str)->bool{self.radios().sending.contains_key(id)}
    pub(in crate::formal_bootstrap::army) fn receive_radio(&mut self,id:&str,moving:bool)->Option<MilitaryCell>{
        let &index=self.radios().sending.get(id)?;
        let shift=&self.radios().log[id][index];
        if shift.job.vehicle.is_some()!=moving{return None;}
        let m=shift.job.message.clone()?;
        let j=shift.job.clone();
        let a=self.armies.units.get(id)?;
        let p=a.point;
        let origin=self.place_coordinates(&m.station)?;
        if j.day!=self.clock.current_day() || !self.dispatch_permitted(&m,j.day)
            || !self.authorized_set(&j) || !self.receiver_crew(id,&m.owner)
            || self.radios().kit(self,&m.owner,id).is_none() || self.runner_site(&m).is_none()
            || ground_distance_metres(origin,p)>j.range()
            || moving && (self.tank_sorties(id)==0 || self.radio_hull(id,j.day)!=j.vehicle) {return None;}
        self.order_army_march(&m.owner,id,m.target).ok()?;
        if moving{self.record_tank_use(id,1);}
        if m.signer.is_none(){self.govt_march(id);}
        self.armies.motors.orders.radio.log.get_mut(id)?[index].received=Some(p);
        Some(m.target)
    }
    pub(in crate::formal_bootstrap::army) fn end_radio_watch(&mut self) {
        let b=&mut self.armies.motors.orders;
        for (id,_) in std::mem::take(&mut b.radio.sending){b.origins.remove(&id);}
    }

    pub(in crate::formal_bootstrap::army::motor) fn radio_choices(&self,o:&str)->Vec<(String,String)>{
        let mut rows=Vec::new();
        for (id,v) in &self.radios().log{
            if let Some(s)=v.iter().rev().find(|s|s.job.owner==o){
                let state=if let Some(k)=self.radios().kit(self,o,id){
                    if let Some(r)=&s.breach{r.detail()}
                    else if s.job.task==Task::Rally{"值班结束，未形成突破".to_owned()}
                    else if s.job.task==Task::Send && s.received.is_none(){"已发未收".to_owned()}
                    else{format!("{} · 余油{}班",if s.received.is_some() && s.job.task==Task::Patrol{"已收侦察快报"}
                        else if s.received.is_some(){"已收令"}else{s.job.task.label()},
                        s.job.vehicle.as_ref().and_then(|v|k.cars.get(v).copied()).unwrap_or(k.fuel))}
                }else{"工票存疑，暂停".into()};
                rows.push((String::new(),format!("{} · {} · 第{}日 · {}",s.job.station,id,s.job.day,state)));
            }
        }
        if let Some((j,_,_))=self.radios().permits.get(o){
            rows.push((format!("motor:radio:cancel:{}",j.batch()),format!("撤回{} · {}",j.task.label(),j.army)));
        }else{
            for q in self.radio_options(o,self.clock.current_day()+1){
                let j=&q.s.job;
                let detail=j.contact.as_ref().map(|c|c.detail()).or_else(||j.group.as_ref().map(|g|g.detail())).or_else(||j.message.as_ref().map(|r|format!(" · 改赴 {:?}，失联照付",r.target))).unwrap_or_default();
                let mode=if j.contact.is_some(){"另在该组织概况签纸单。限本区40公里，当日足额补给，散兵与侦察展开取高"}
                    else if j.group.is_some(){"60公里内，近阵1.5公里。先前有供且当天足额点验，首接敌实扣随军弹药，断供照结"}
                    else if j.scout(){"装甲侦察车60公里，先签巡察再签监听。每提前1小时多展开6名散兵，最多24名"}
                    else if j.vehicle.is_some(){"车载首段后60公里，收令占战车1次出勤"}else{"野战出发前40公里"};
                rows.push((j.key(q.total),format!("{} · {} · {}{} · {} · 电工8小时，次晨限付{}",
                    j.station,j.army,j.task.label(),detail,mode,self.organization_currency(o).amount(q.total))));
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap::army::motor) fn sign_radio(&mut self,o:&str,key:&str)->io::Result<()>{
        if key.starts_with("motor:radio:cancel:"){self.armies.motors.orders.radio.permits.remove(o);return Ok(());}
        let q=self.radio_options(o,self.clock.current_day()+1).into_iter().find(|q|q.s.job.key(q.total)==key)
            .ok_or_else(||invalid("电台工票已变"))?;
        if q.s.job.message.is_some(){self.armies.motors.orders.origins.remove(&q.s.job.army);}
        self.armies.motors.orders.radio.permits.insert(o.into(),(q.s.job,q.total,self.player.clone()));
        Ok(())
    }
    pub(in crate::formal_bootstrap::army::motor) fn radio_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if let Some((j,_,_))=self.radios().permits.get(o){
            if j.group.is_some() && out.has("armoured_formations"){out.signed("armoured_formations",j.day-1,&j.army,j.task.label());}
            if out.has(j.topic()) && !matches!(j.task,Task::Bench|Task::Gain){out.signed(j.topic(),j.day-1,&j.station,j.task.label());}
        }
        for s in self.radios().log.values().flatten().filter(|s|s.job.owner==o){
            let j=&s.job;
            if !s.clear(self){continue;}
            if let Some(r)=&s.breach{
                if out.has("armoured_formations"){out.used("armoured_formations",j.day,&j.army,1,"次集群突击");}
                if r.combined() && out.has("mechanized_combined_arms"){out.used("mechanized_combined_arms",j.day,&j.army,1,"次步炮协同");}
            }
            if !out.has(j.topic()){continue;}
            if j.contact.is_some() && self.valid_contact(j,true){out.used(j.topic(),j.day,&j.army,1,"班实付联络值勤");}
            if matches!(j.task,Task::Pack|Task::Mount){out.installed(j.topic(),j.day,&j.station,&j.army);}
            if s.received.is_some(){out.used(j.topic(),j.day,&j.army,1,if j.task==Task::Patrol{"次侦察快报"}else{"次收令"});}
        }
    }

    pub(super) fn validate_radios(&self)->io::Result<()> {
        let bad=||invalid("invalid paid field set, duty or message");
        let now=self.clock.current_day();
        let valid=|j:&Job|{
            self.armies.units.contains_key(&j.army) && self.place_coordinates(&j.station).is_some()
                && !j.owner.is_empty() && !j.center.is_empty() && (j.task==Task::Send)==j.message.is_some()
                && (j.task==Task::Patrol)==j.patrol.is_some()
                && (j.task!=Task::Patrol || j.scout()) && !(j.scout() && j.task==Task::Send)
                && j.vehicle.as_ref().is_none_or(|s|if j.scout(){
                    self.scout_set_record(&j.army,&j.owner,s,&j.station,j.day,None,None)
                }else{self.radio_hull_record(&j.army,&j.owner,s,j.day)})
                && j.message.as_ref().is_none_or(|m|m.army==j.army && m.station==j.station && m.center()==j.center
                    && m.day==j.day && m.owner==j.owner && strategic(m.old) && strategic(m.target)
                    && !same_space(m.old,m.target) && self.armies.units.contains_key(&m.enemy))
        };
        for (o,(j,cap,p)) in &self.radios().permits{
            if j.owner!=*o || j.day!=now+1 || !valid(j) || !self.valid_contact(j,false) || !self.valid_group(j,None,None) || p.is_empty() || !(1..=MAX_AMOUNT).contains(cap)
                || j.message.is_some() && self.armies.motors.orders.permits.contains_key(o){return Err(bad());}
        }
        let mut pools=BTreeSet::new();
        let mut bills=BTreeSet::new();
        for (id,log) in &self.radios().log{
            let mut previous=0;
            let owners=log.iter().map(|s|s.job.owner.as_str()).collect::<BTreeSet<_>>();
            if owners.into_iter().any(|o|self.radios().replay_kit(self,o,id,false).is_none()){return Err(bad());}
            for s in log{
                let j=&s.job;
                let b=j.batch();
                let tech=match j.task{Task::Bench=>"thermionic_diode",Task::Gain=>"thermionic_triode",_=>j.topic()};
                if j.army!=*id || j.day<=previous || j.day>now || !valid(j) || !self.valid_contact(j,true) || s.totals().is_none()
                    || !self.valid_group(j,s.breach.as_ref(),s.received)
                    || s.pool.is_empty() || !pools.insert((j.day,&s.pool)) || !bills.insert(b.clone())
                    || (j.task==Task::Patrol && s.received.is_some())!=s.scout_minute.is_some()
                    || j.task==Task::Patrol && !self.scout_set_record(id,&j.owner,j.vehicle.as_deref().unwrap_or(""),
                        &j.station,j.day,j.patrol.as_deref(),s.received.zip(s.scout_minute))
                    || !self.technology_known_by(&j.owner,tech,j.day-1)
                    || !self.ledger.has_payment_batch(&b){return Err(bad());}
                if let Some(p)=s.received{
                    let origin=self.place_coordinates(&j.station).ok_or_else(bad)?;
                    if !matches!(j.task,Task::Send|Task::Patrol|Task::Rally) || !(-180.0..=180.0).contains(&p[0]) || !(-90.0..=90.0).contains(&p[1])
                        || ground_distance_metres(origin,p)>j.range(){return Err(bad());}
                }
                previous=j.day;
                if !s.paid(self,&b)? {return Err(bad());}
            }
        }
        Ok(())
    }
}
