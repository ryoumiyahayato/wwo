//! Two ships keep their own fleet IDs, bunkers and recorded voyages.
//! High-speed steaming is a separate, paid midpoint deployment. The return
//! continues to use the original navigator, including any circuitous approach.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY as DAY,formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},
    formal_macro::LocalInputs,org_core::parliament::{Bill,is_veto}};
#[path="fast_orders.rs"]
mod orders;
#[path="fast_records.rs"]
mod records;

const TECH:&str="fast_battleships";
const GOODS:[&str;3]=["steel","machinery","crude_petroleum"];

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Fast{
    pub(super) trials:BTreeMap<String,i64>,
    permits:BTreeMap<String,Permit>,
    runs:BTreeMap<String,Vec<Run>>,
    underway:BTreeSet<String>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit{owner:String,partner:String,port:String,edge:String,day:i64,cap:i64}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    #[serde(default)]
    directional:bool,
    owner:String,port:String,partner:String,edge:String,zone:String,day:i64,station:String,
    minutes:u32,days:i64,normal:i64,return_days:i64,opening:[u64;2],coal:[u64;2],speed:u64,
    goods:[i64;3],paid:[i64;3],rate:i64,hours:i64,market:String,
    sailed:i64,first:Option<i64>,last:Option<i64>,end:Option<i64>,opponent:Option<String>,
}
struct Job {run:Run,unit:String,total:i64}

impl Fast {
    pub(super) fn empty(&self)->bool{self.trials.is_empty() && self.permits.is_empty() && self.runs.is_empty() && self.underway.is_empty()}
}
impl Run {
    fn batch(&self,lead:&str)->String{format!("fast-wing:{lead}:{}",self.day)}
    fn target(&self)->NavalStation{NavalStation::Sea{route_id:self.edge.clone(),zone:self.zone.clone()}}
    fn supply(&self)->[u64;2]{
        let mut need=self.coal.map(|n|n.saturating_mul(self.days as u64).saturating_add(
            (n/7*4).saturating_mul(self.return_days.saturating_add(2) as u64)));
        if self.directional && self.partner.starts_with("fleet:ocean-cruiser:"){need[1]=need[1].saturating_add(1000);}
        need
    }
}
// Relative speed versus the unmodified steamship profile. A 150% capital
// ship keeps station with a 135% cruiser or a 160% destroyer. Both burn
// 175% coal plus 20% oil equivalent per sailing day in this game model.
fn steaming(minutes:u32,cruiser:bool)->(u64,i64,i64){
    let speed=150u64.min(if cruiser{135}else{160});
    let half=u64::from(minutes)/2;
    (speed,half.div_ceil(DAY as u64) as i64,(half*100).div_ceil(speed*DAY as u64) as i64)
}
fn maintenance(new:bool,oil:i64)->([i64;3],i64){
    // 1,000 kg per steel unit, 3,500 kg per machinery set, 1,000 kg per oil unit.
    if new {([120_000,2_000,oil],320)}else{([4_000,100,oil],48)}
}

impl InitialWorld {
    fn fast_support(&self,id:&str)->Option<bool>{
        let f=self.navy.fleets.get(id)?;
        if f.ships.transports>0 || f.ships.battleships>0{return None;}
        if self.commissioned_cruiser(id) && f.ships.cruisers==1 && f.ships.escorts==0 {Some(true)}
        else if self.commissioned_destroyer(id) && f.ships.escorts==1 && f.ships.cruisers==0 {Some(false)}
        else{None}
    }
    fn fast_enemy(&self,owner:&str,zone:&str)->Option<String>{
        self.navy.fleets.values().find(|f|f.voyage.is_none() && f.effective_power()>0
            && matches!(&f.station,NavalStation::Sea{zone:z,..} if z==zone)
            && self.naval_war(owner,&f.government)).map(|f|f.government.clone())
    }
    fn fast_available(&self,f:&NavalFleet,gov:&str,port:&str)->bool{
        f.government==gov && matches!(&f.station,NavalStation::Port(p) if p==port)
            && f.voyage.is_none() && !f.repairing && f.integrity_bp>=8500 && f.readiness_bp>=7500
            && f.embarked_army.is_none() && f.blockade_target.is_none() && !self.section_aboard(&f.id)
            && !self.navy.convoys.contains_key(&f.id) && !self.navy.ai_patrols.contains_key(&f.id)
    }
    fn fast_plan(&self,lead:&str,escort:&str,edge:&str,day:i64,auto:bool)->Option<Run>{
        let c=catalogue().ok()?;
        let f=self.navy.fleets.get(lead)?;
        let NavalStation::Port(port)=&f.station else{return None};
        let gov=&f.government;
        let wing=self.navy.fleets.get(escort)?;
        let cruiser=self.fast_support(escort)?;
        if !self.commissioned_dreadnought(lead) || !self.navy.fast.trials.contains_key(lead)
            || f.ships.count()!=1 || f.ships.battleships!=1
            || !self.fast_available(f,gov,port) || !self.fast_available(wing,gov,port)
            || !self.capital_port(port) || !self.capital_lane(edge) || !self.passage_open(gov,edge) || !self.domestic_yard(gov,port)
            || self.yard_occupied(port) || self.navy.shipyards.values().any(|o|!o.completed && &o.port_id==port)
            || !self.diplomatic_actor(gov) || !self.technology_known_by(gov,TECH,day)
            || !self.public_works_authorized(gov,(!auto).then_some(self.player.as_str())) {return None;}
        let r=c.routes.get(edge)?;
        let e=self.transport.network().segment(edge)?;
        let home=&c.ports.get(port)?.transport_node_id;
        let remote=if &r.from_port_id==port{&r.to_port_id}else if &r.to_port_id==port{&r.from_port_id}else{return None};
        let other=&c.ports.get(remote)?.transport_node_id;
        if e.prototype_only || !e.bidirectional || e.mode!=crate::transport::TransportMode::Shipping
            || !((&e.from==home && &e.to==other) || (&e.from==other && &e.to==home))
            || self.transport.network().availability(edge)?.capacity_units<2 {return None;}
        let zone=midpoint(r,port)?.to_owned();
        let opponent=if auto {Some(self.fast_enemy(gov,&zone)?)}else{None};
        let target=NavalStation::Sea{route_id:edge.into(),zone:zone.clone()};
        let (speed,normal,days)=steaming(e.profile.travel_minutes,cruiser);
        if days<1 || days>=normal{return None;}
        let mut return_days=0;
        for id in [lead,escort] {
            let out=self.fleet_voyage(id,target.clone()).ok()?;
            if out.route_ids.as_slice()!=[edge] || out.arrival_day-out.departure_day!=normal{return None;}
            let back=self.fleet_voyage_from(id,&target,f.station.clone()).ok()?;
            if !back.route_ids.iter().all(|s|self.passage_open(gov,s)){return None;}
            return_days=return_days.max(back.arrival_day-back.departure_day);
        }
        let base=[f.daily_coal_milli(),wing.daily_coal_milli()];
        let coal=base.map(|v|v*7/4);
        let oil=i64::try_from(base[0]+base[1]).ok()?*days/5;
        let (goods,hours)=maintenance(!self.navy.fast.runs.contains_key(lead),oil);
        let run=Run{directional:true,owner:gov.clone(),port:port.clone(),partner:escort.into(),edge:edge.into(),zone,
            day,station:String::new(),minutes:e.profile.travel_minutes,days,normal,return_days,
            opening:[f.fuel_milli,wing.fuel_milli],coal,speed,goods,paid:[0;3],rate:0,hours,
            market:String::new(),sailed:0,first:None,last:None,end:None,opponent};
        if run.supply().into_iter().zip(base).any(|(n,daily)|n>60*daily){return None;}
        (auto || run.opening.iter().zip(run.supply()).all(|(v,n)|*v>=n)).then_some(run)
    }
    pub(in crate::formal_bootstrap) fn fast_study_record(&self,owner:&str,day:i64,live:bool)->bool{
        self.navy.fast.trials.iter().any(|(id,&d)|d<=day && self.navy.fleets.get(id)
            .is_some_and(|f|f.government==owner && (!live || f.integrity_bp>0)
                && self.commissioned_dreadnought(id))) || self.capital_training_record(owner,day,live)
    }
    pub fn fast_at_sea(&self,id:&str)->Option<(&str,&str,&str,i64,i64,i64)>{
        self.player_fleet_owner(id).ok()?;
        self.navy.fast.underway.iter().find_map(|k|{
            let r=self.navy.fast.runs.get(k)?.last()?;
            let peer=if id==k{&r.partner}else if id==r.partner{k}else{return None};
            Some((peer.as_str(),r.port.as_str(),r.zone.as_str(),r.sailed,r.days,
                r.goods[2]/r.days*(r.days-r.sailed)))
        })
    }
    // The regular sailing loop still burns the base coal and resolves
    // station changes, access and battle. Closed passages postpone both ships.
    pub(super) fn advance_fast(&mut self,day:i64)->io::Result<BTreeSet<String>>{
        let mut hold=BTreeSet::new();
        let active=std::mem::take(&mut self.navy.fast.underway);
        for id in active{
            let r=self.navy.fast.runs.get(&id).and_then(|v|v.last()).ok_or_else(||invalid("联航缺订单"))?;
            let wait=day==r.day || !self.passage_open(&r.owner,&r.edge)
                || self.transport.network().availability(&r.edge).is_none_or(|a|a.capacity_units<2);
            let enemy=if !wait && r.sailed+1==r.days{r.opponent.clone()}else{None};
            let r=self.navy.fast.runs.get_mut(&id).unwrap().last_mut().unwrap();
            for (i,k) in [&id,&r.partner].into_iter().enumerate(){
                let f=self.navy.fleets.get_mut(k).ok_or_else(||invalid("联航缺同行舰"))?;
                let base=f.daily_coal_milli();
                let v=f.voyage.as_mut().ok_or_else(||invalid("联航缺原航次"))?;
                if wait{
                    v.arrival_day=day+r.days-r.sailed;
                    hold.insert(k.clone());
                }else{
                    if f.fuel_milli<r.coal[i] {return Err(invalid("联航存煤不足"));}
                    f.fuel_milli-=r.coal[i]-base;
                    if let Some(opponent)=&enemy{
                        self.navy.ai_patrols.insert(k.clone(),AiNavalPatrol{opponent:opponent.clone(),return_day:day+1});
                    }
                }
            }
            if !wait{
                r.sailed+=1;
                r.first.get_or_insert(day);
                r.last=Some(day);
            }
            if r.sailed==r.days{r.end=Some(day);}else{self.navy.fast.underway.insert(id);}
        }
        Ok(hold)
    }
}

fn midpoint<'a>(r:&'a SeaRouteRecord,port:&str)->Option<&'a str>{
    let n=r.sea_zones.len();
    let i=if port==r.from_port_id{n/2}else if port==r.to_port_id{n.checked_sub(1+n/2)?}else{return None};
    r.sea_zones.get(i).map(String::as_str)
}
