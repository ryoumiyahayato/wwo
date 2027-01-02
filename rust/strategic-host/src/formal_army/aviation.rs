// The paid school trainer is converted once, after the final flying lesson.
// The strip and local crews are shared with civilian services.
use super::*;
use crate::{formal_bootstrap::technology_v2::AirBase,formal_clock::MINUTES_PER_DAY as DAY,
    formal_ledger::{Ledger,MAX_AMOUNT,PaymentLeg},formal_macro::LocalInputs,
    org_core::parliament::{Bill,is_veto}};
#[path="aviation/sortie.rs"]
mod sortie;
#[path="aviation/ledger.rs"]
mod ledger;
#[path="aviation/survey.rs"]
mod survey;
#[path="aviation/support.rs"]
mod support;
#[path="aviation/battery.rs"]
mod battery;
#[path="aviation/frame.rs"]
mod frame;
#[path="aviation/fighter.rs"]
mod fighter;
#[path="aviation/bomber.rs"]
mod bomber;
#[path="aviation/close.rs"]
mod close;
#[path="aviation/escort.rs"]
mod escort;
#[path="aviation/radar.rs"]
mod radar;
#[path="aviation/circuit.rs"]
mod circuit;
#[path="aviation/network.rs"]
mod network;
#[path="aviation/guidance.rs"]
mod guidance;
#[path="aviation/maritime.rs"]
mod maritime;
#[path="aviation/float.rs"]
mod float;
#[path="aviation/deck.rs"]
mod deck;
#[path="trials.rs"]
mod trials;

const RECON:&str="aerial_reconnaissance";

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct AirSection{
    orders:BTreeMap<String,Permit>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    cancelled:BTreeMap<String,i64>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    offers:BTreeMap<String,frame::Offer>,
    logs:BTreeMap<String,Vec<Entry>>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    marches:BTreeMap<String,[f64;2]>,
    #[serde(skip)]
    held:Vec<Entry>,
}
#[derive(Clone,PartialEq,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit{job:Job,limit:i64,signer:String}

#[derive(Clone,PartialEq,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Job{
    day:i64,owner:String,base:AirBase,mission:Mission,
}
#[derive(Clone,PartialEq,Debug,Serialize,Deserialize)]
enum Mission{
    Convert,Overhaul,Watch{army:String,station:String,point:[f64;2],km:i64},
    Survey(survey::Phase,survey::Control),
    Receiver,Support(support::Call),
    Battery(battery::Battery),
    Fighter(fighter::Task),RepairTrainer,
    Radar(radar::Stage),
    Board(circuit::Work),
    Bomber(bomber::Task),
    Maritime(maritime::Patrol),
    Float(float::Patrol),
    Deck(deck::Deck),
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry{
    job:Job,rate:i64,prices:Vec<i64>,oil:Option<(String,String,i64)>,order:Option<Permit>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    sight:Option<sortie::Sight>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    plates:Option<survey::Plates>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    brief:Option<survey::Brief>,
    #[serde(default)]
    sent:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    request:Option<support::Receipt>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    fire:Option<battery::Fire>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    recalled:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    engine:Option<frame::Engine>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    challenge:Option<fighter::Challenge>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    intercepted:Option<fighter::Deflected>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    release:Option<bomber::Release>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    stand_down:Option<close::StandDown>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    screened:Option<fighter::Deflected>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    signal:Option<(String,u64)>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    sea_report:Option<crate::formal_bootstrap::navy::WaterReport>,
    #[serde(default)]
    loaded:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    alert:Option<radar::Alert>,
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")]
    patches:BTreeSet<String>,
    #[serde(default)]
    patched:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    leg:Option<sortie::Leg>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    cruise:Option<deck::Cruise>,
}
impl Job{
    fn batch(&self)->String{format!("air-watch:{}:{}",self.base.trainer,self.day)}
    fn key(&self,cap:i64)->String{format!("watch:{self:?}:{cap}")}
    fn crew(&self)->[i64;4]{
        match self.mission{Mission::Convert=>[2,3,1,8],Mission::Overhaul=>[1,2,1,6],
            Mission::Receiver=>[1,2,1,8],
            Mission::Battery(ref t)=>t.crew(),
            Mission::Radar(t)=>t.crew(),
            Mission::Board(ref t)=>t.crew(),
            Mission::Bomber(ref t)=>t.crew(),
            Mission::Float(ref p)=>p.crew(),
            Mission::Deck(ref p)=>p.crew(),
            Mission::Fighter(ref t)=>t.crew(),Mission::RepairTrainer=>[2,3,1,8],
            Mission::Support(ref q)=>if q.radio{[2,3,2,4]}else{[3,2,2,4]},
            Mission::Watch{..}|Mission::Maritime(_)=>[2,2,2,4],Mission::Survey(p,_)=>p.crew()}
    }
    // Ground runner stays for eight hours including the return leg.
    fn hours(&self)->i64{let [a,b,c,h]=self.crew();(a+b+c)*h+match self.mission{
        Mission::Watch{..}=>4,Mission::Support(_)=>8,_=>0
    }}
    // Training flights consume 12 kg per half-hour. Include a 15 minute
    // search at the destination and a 15 minute reserve for the circuit.
    fn fuel(&self)->i64{
        if let Mission::Float(p)=&self.mission{return p.fuel(self.day);}
        if let Mission::Deck(p)=&self.mission{return p.fuel(self.day);}
        if let Mission::Maritime(p)=&self.mission{return ((2*p.km+30)*12+29)/30;}
        if let Mission::Board(t)=&self.mission{return t.target().map_or(0,|q|((2*q.3+30)*12+29)/30);}
        if let Mission::Fighter(t)=&self.mission{return t.fuel();}
        if let Mission::Bomber(t)=&self.mission{return t.fuel();}
        if let Mission::Support(q)=&self.mission{return ((2*q.target().3+30)*12+29)/30;}
        match self.mission{Mission::Watch{km,..}=>((2*km+30)*12+29)/30,Mission::Survey(survey::Phase::Expose,_)=>12,_=>0}
    }
    fn lots(&self)->Vec<(&'static str,i64)>{
        let mut v=match self.mission{
            Mission::Convert=>vec![("steel",12),("lumber",10),("glass",3),("copper",2)],
            Mission::Overhaul=>vec![("steel",4),("lumber",3),("copper",1)],
            Mission::Watch{..}=>vec![("paper",2)],
            Mission::Maritime(_)=>vec![("paper",2),("cotton_cloth",1)],
            Mission::Receiver=>vec![("steel",2),("copper",8),("glass",3),("machinery",10)],
            Mission::Battery(ref t)=>t.lots(),
            Mission::Radar(t)=>t.lots(),
            Mission::Board(ref t)=>t.lots(),
            Mission::Bomber(ref t)=>t.lots(),
            Mission::Float(ref p)=>p.lots(),
            Mission::Deck(ref p)=>p.lots(),
            Mission::Fighter(ref t)=>t.lots(),Mission::RepairTrainer=>fighter::repair_lots(),
            Mission::Support(ref q)=>{
                let mut lots=vec![("paper",3)];
                if q.radio && self.base.petrol{lots.push(("kerosene",1));}
                lots
            }
            Mission::Survey(p,_)=>p.lots(),
        };
        if !self.base.petrol && self.fuel()>0{
            v.push(("kerosene",self.fuel()+i64::from(self.front_call().is_some() || self.group().is_some() || matches!(&self.mission,Mission::Support(q) if q.radio))));
        }else if self.front_call().is_some() || self.group().is_some(){
            v.push(("kerosene",1));
        }
        v
    }
    fn label(&self)->String{
        match &self.mission{
            Mission::Convert=>format!("军校试飞机 {} 专改观察席与加固件",self.base.trainer),
            Mission::Overhaul=>"已飞3架次，停场检修".into(),
            Mission::Receiver=>"为试飞机值班室另装地面接收台与发电机".into(),
            Mission::Maritime(p)=>format!("{} · {}{}公斤",p.label(),if self.base.petrol{"汽油"}else{"煤油"},self.fuel()),
            Mission::Float(p)=>p.label(self),
            Mission::Deck(p)=>p.label(self),
            Mission::Battery(t)=>t.label(),
            Mission::Radar(t)=>t.label().into(),
            Mission::Board(t)=>if self.fuel()==0{t.label()}else{
                format!("{} · {}{}公斤",t.label(),if self.base.petrol{"汽油"}else{"煤油"},self.fuel())
            },
            Mission::Fighter(t)=>format!("{} · fighter:{}{}",t.label(),self.base.works,if t.fuel()>0{
                format!(" · {}{}公斤",if self.base.petrol{"汽油"}else{"煤油"},t.fuel())
            }else{String::new()}),
            Mission::RepairTrainer=>"侦察机战损另修".into(),
            Mission::Bomber(t)=>format!("{} · bomber:{}{}",t.label(),self.base.works,if t.fuel()>0{
                format!(" · {}{}公斤",if self.base.petrol{"汽油"}else{"煤油"},t.fuel())
            }else{String::new()}),
            Mission::Support(q)=>format!("{} · {}{}公斤{}",q.label(),if self.base.petrol{"汽油"}else{"煤油"},
                self.fuel(),if q.radio{"，另用接收台煤油1公斤"}else{""}),
            Mission::Survey(p,_)=>format!("航测 · {}{}",p.label(),if self.fuel()>0{
                if self.base.petrol{"，汽油12公斤"}else{"，煤油12公斤"}
            }else{""}),
            Mission::Watch{army,station,km,..}=>format!("为{}巡察{}，单程{}公里，{}{}公斤，空返照付",
                army,station,km,if self.base.petrol{"汽油"}else{"煤油"},self.fuel())
        }
    }
}
impl Entry{
    fn cost(&self)->Option<i64>{
        if !(1..=1_000_000).contains(&self.rate) || self.prices.len()!=self.job.lots().len()
            || self.oil.is_some()!=(self.job.base.petrol && self.job.fuel()>0){return None;}
        self.prices.iter().copied().chain(self.oil.as_ref().map(|o|o.2))
            .try_fold(self.rate*self.job.paid_hours(),|v,n|v.checked_add(n).filter(|k|n>0 && *k<=MAX_AMOUNT))
    }
    fn ids(&self)->impl Iterator<Item=String>+'_{
        let b=self.job.batch();
        let oil=self.oil.as_ref().map(|_|format!("{b}:oil"));
        [b.clone(),format!("{b}:pay")].into_iter().chain(oil).chain(self.extension_ids())
            .chain((0..self.prices.len()).map(move|i|format!("{b}:{i}")))
    }
    fn clear(&self,w:&InitialWorld)->bool{self.ids().all(|k|!w.ledger.disputed(&k))
        && self.engine.as_ref().is_none_or(|e|!w.ledger.disputed(&e.source))}
}
impl AirSection{
    pub(super) fn empty(&self)->bool{self.orders.is_empty() && self.cancelled.is_empty() && self.logs.is_empty() && self.offers.is_empty()}
    pub(in crate::formal_bootstrap) fn receipts(&self)->impl Iterator<Item=String>+'_{
        self.logs.values().flatten().flat_map(|e|e.ids().chain(e.engine.as_ref().map(|v|v.source.clone())))
    }
}

impl InitialWorld{
    fn patrol_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        let mobilised=self.declared_opponent(o).is_some();
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if log.iter().any(|r|!r.clear(self)){continue;}
            let flown=survey::wear(log);
            // The school may convert one trainer in peace. Dispatch and
            // replacement patrols still require an operational order.
            if !study && !mobilised && battery::converted(log){continue;}
            for (id,a) in &self.armies.units{
                if a.government!=o || !self.patrol_recipient(id,o) || self.armies.engaged(id){continue;}
                let station=&a.recruiting_place;
                let Some(point)=self.place_coordinates(station) else{continue;};
                let Some(km)=sortie::range(&b,point) else{continue;};
                let start=b.strip[0].map(|v|f64::from(v)/1_000_000.);
                if ground_distance_metres(point,a.point)>1500. || self.supply_controller(a.district)!=Some(o)
                    || !self.administrative_opening.land_segment(start,point).unwrap_or(false)
                    || self.validate_concession_entry(o,point).is_err(){continue;}
                let flight=Job{day,base:b.clone(),owner:o.into(),
                    mission:Mission::Watch{army:id.clone(),station:station.clone(),point,km}};
                if !self.air_headcount(&b.pool,day,flight.crew()){continue;}
                let mission=if !battery::converted(log) || flown>=3{
                    // The overhaul or conversion consumes no sortie fuel.
                    // Require a viable future flight before committing it.
                    if self.air_watch_quote(flight).is_none(){continue;}
                    if !battery::converted(log){Mission::Convert}else{Mission::Overhaul}
                }else{
                    if !self.air_dry(&b,day) || !sortie::dry(point,day){continue;}
                    flight.mission
                };
                let shop=!matches!(mission,Mission::Watch{..});
                let job=Job{day,base:b.clone(),owner:o.into(),mission};
                if self.air_headcount(&b.pool,day,job.crew()){out.push(job);}
                if shop{break;}
            }
        }
        if !self.player_directs(o) && out.len()>1{self.prioritize_air_briefs(o,day,&mut out);}
        out
    }
    pub(in crate::formal_bootstrap) fn air_watch_site(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1911 && self.technology_known_by(o,"military_aviation",day-1)
            && self.patrol_jobs(o,day,true).into_iter().any(|j|self.air_watch_quote(j).is_some())
    }
    fn operational_air_jobs(&self,o:&str,day:i64)->Vec<Job>{
        let mut jobs=self.support_jobs(o,day,false);
        jobs.extend(self.battery_jobs(o,day,false));
        jobs.extend(self.fighter_jobs(o,day,false));
        jobs.extend(self.close_jobs(o,day,false));
        jobs.extend(self.bomber_jobs(o,day,false));
        jobs.extend(self.radar_jobs(o,day,false));
        jobs.extend(self.board_jobs(o,day));
        jobs.extend(self.network_jobs(o,day,false));
        jobs.extend(self.vector_jobs(o,day,false));
        jobs.extend(self.maritime_jobs(o,day,false));
        jobs.extend(self.float_jobs(o,day,false));
        jobs.extend(self.deck_jobs(o,day));
        if self.technology_known_by(o,RECON,day-1){
            for j in self.patrol_jobs(o,day,false){if !jobs.contains(&j){jobs.push(j);}}
        }
        jobs
    }
    fn air_jobs(&self,o:&str,day:i64,manual:bool)->Vec<Job>{
        // A directed government can continue the survey school's work.
        // Never select a tactical mission on its behalf.
        let mut jobs=if manual || !self.player_directs(o){self.operational_air_jobs(o,day)}else{Vec::new()};
        for j in self.photo_jobs(o,day,!manual){if !jobs.contains(&j){jobs.push(j);}}
        self.sequence_air_jobs(o,&mut jobs);
        jobs.retain(|j|!self.armies.air.logs.get(&j.base.trainer).and_then(|v|v.last()).is_some_and(|e|e.open_duty(day-1)));
        jobs
    }
    pub(in crate::formal_bootstrap) fn air_watch_choices(&self,o:&str)->Vec<(String,String)>{
        let mut rows=Vec::new();
        let day=self.clock.current_day();
        if !self.player_directs(o) || !self.public_works_authorized(o,Some(&self.player))
            || !self.technology_known_by(o,"military_aviation",day){return rows;}
        for r in self.armies.air.logs.values().filter_map(|l|l.last()).filter(|r|r.job.owner==o){
            if let Some(note)=r.radar_display(self){rows.push((String::new(),note));}
            if let Some(note)=r.float_display(self){rows.push((String::new(),note));}
        }
        rows.extend(self.photo_rows(o));
        for log in self.armies.air.logs.values(){
            if let Some(r)=log.last().filter(|r|r.job.owner==o){
                if let Some(key)=r.can_stop(self,o){rows.push((key,"停飞或召回，班费与燃油不退，保留未投弹".into()));}
                let status=match r.leg{
                    Some(sortie::Leg::Grounded)=>" · 未起飞",
                    Some(sortie::Leg::Interrupted)=>" · 返场交接受阻，未交付",
                    Some(sortie::Leg::Booked)=>" · 待飞",
                    Some(sortie::Leg::Flying)=>" · 在空",
                    Some(sortie::Leg::Returned) if r.loaded=>" · 到舰水面交接",
                    Some(sortie::Leg::Returned)=>" · 已返场",
                    None=>"",
                };
                rows.push((String::new(),format!("{} · 第{}日 · {}{}{}{}{}{}{}{}",r.job.workplace().center,r.job.day,r.job.label(),status,r.request_status(),r.flak_note(),r.fighter_note(),r.strike_note(),r.sea_note(),r.cover_note(day))));
            }
            if let Some(note)=log.iter().rev().find_map(|r|r.report(self,o)){rows.push((String::new(),note));}
        }
        self.extra_rows(o,&mut rows);
        if let Some(p)=self.armies.air.orders.get(o){
            rows.push((format!("watch:cancel:{}",p.job.batch()),format!("撤回{}",p.job.label())));
        }else{
            for job in self.air_jobs(o,day+1,true){
                let Some(q)=self.air_watch_quote(job) else{continue;};
                let Some(cost)=q.cost() else{continue;};
                rows.push((q.job.key(cost),format!("{} · {} · {}人时，次日限付{}，民航先排",q.job.workplace().center,q.job.label(),
                    q.job.paid_hours(),self.organization_currency(o).amount(cost))));
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn sign_air_watch(&mut self,o:&str,key:&str)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        if key.starts_with("watch:engine:") || key.starts_with("watch:withdraw:"){return self.sign_engine(o,key);}
        if key.is_empty() || !self.air_watch_choices(o).iter().any(|(k,_)|k==key){return Err(invalid("军机班次或报价已变"));}
        if key.starts_with("watch:cancel:"){
            if let Some(p)=self.armies.air.orders.remove(o){
                self.armies.air.cancelled.insert(o.into(),p.job.day);
            }
            return Ok(());
        }
        if key.starts_with("watch:stop:"){return self.stop_air_watch(o,key);}
        if key.starts_with("watch:delay:"){return self.pay_delay(o,key,true);}
        for j in self.air_jobs(o,self.clock.current_day()+1,true){
            let Some(q)=self.air_watch_quote(j) else{continue;};
            let Some(limit)=q.cost().filter(|n|q.job.key(*n)==key) else{continue;};
            self.armies.air.cancelled.remove(o);
            self.armies.air.orders.insert(o.into(),Permit{job:q.job,limit,signer:self.player.clone()});
            return Ok(());
        }
        Err(invalid("军机班次已失效"))
    }
}
