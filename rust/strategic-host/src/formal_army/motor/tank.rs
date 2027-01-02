// One vehicle follows the existing armored section. Six assaults empty its
// separate 120 kg tank and require a workshop overhaul (simulation quantities).
use super::*;

#[path="variants.rs"]
mod variants;
#[path="medium.rs"]
mod medium;
#[path="universal.rs"]
mod universal;
#[path="carrier.rs"]
mod carrier;
#[path="flatcar.rs"]
mod flatcar;
pub(super) use flatcar::{Fitting,Parts};
pub(super) use variants::TankModel;
const LIMIT:u64=6;
const SUBJECT:&str="early_tanks";

#[derive(Serialize,Deserialize,Clone,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) fitting:Option<Fitting>,
    #[serde(default)]
    pub(super) model:TankModel,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) exit:Option<String>,
    #[serde(default)]
    convert:bool,
    pub(super) army:String,
    pub(super) fuel:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) refinery:Option<String>,
    repair:bool,
    rebuild:bool,
}

#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Kit {
    pub(super) target:Target,
    pub(super) oil:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) reference:Option<String>,
}

impl Kit {
    pub(super) fn hours(&self)->i64 {
        self.target.model.hours(self.target.service())+self.target.fitting.as_ref().map_or(0,Fitting::hours)
            +if !self.target.service() && self.target.refinery.is_some() {16}else{0}
    }
    pub(super) fn steel(&self)->i64 {
        self.target.model.steel(self.target.service())+self.target.fitting.as_ref().map_or(0,Fitting::steel)
            +if !self.target.service() && self.target.refinery.is_some() {100}else{0}
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Loss {day:i64,point:[f64;2],unused:u64}

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Vehicle {
    #[serde(default,skip_serializing_if="flatcar::Rail::empty")]
    rail:flatcar::Rail,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    lifts:Vec<carrier::Lift>,
    #[serde(default,skip_serializing_if="medium::Trials::empty")]
    trials:medium::Trials,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    operations:BTreeMap<u32,i64>,
    pub(super) jobs:Vec<Order>,
    sorties:u64,
    last:Option<i64>,
    losses:BTreeMap<u32,Loss>,
}

impl Vehicle {
    fn available(&self)->u64 {
        let used=self.losses.values().fold(self.sorties,|n,l|n.saturating_add(l.unused));
        (self.jobs.len() as u64*LIMIT).saturating_sub(used)
    }
    fn wreck(&self)->Option<&Loss> {self.losses.get(&self.jobs.last()?.day)}
    fn crew(&self)->&str {self.jobs.first().map_or("",|o|o.army.as_str())}
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::army::motor) fn wreck_at(&self,owner:&str,center:&str,serial:Option<u32>)
        ->Option<(u32,i64,[f64;2],i64)> {
        let w=&self.armies.motors.chassis;
        let slot=depot(owner,center);
        let v=w.tanks.get(&slot)?;
        let job=serial.unwrap_or(v.jobs.last()?.day);
        let loss=v.losses.get(&job)?;
        if serial.is_none() && (!self.uncontested_chassis(w.deliveries.get(&slot)?) || !self.tank_paid(v)) {return None;}
        let kit=v.jobs.iter().rev().filter(|o|o.day<=job).filter_map(|o|o.kit.as_ref()).find(|k|!k.target.service())?;
        // Grams per milli-set equal kilograms per full set. The whole
        // vehicle exceeds the payload query's single-truck ceiling.
        let kg=self.macro_economy.truck_payload_grams("machinery",1)?*2+STEEL+kit.steel();
        Some((job,loss.day,loss.point,kg))
    }

    pub(super) fn tank_crew(&self,id:&str,owner:&str)->bool {
        let Some(a)=self.armies.units.get(id) else {return false};
        let roster=a.effective_composition();
        a.government==owner && self.home_commands_army(a) && !self.military_refuses_orders(id)
            && roster.armor>=6 && roster.infantry>0 && self.army_specialist_limit(id).unwrap_or(0)>=roster.artillery.saturating_add(6)
            && a.condition.organization_bp>=7500 && a.morale>0 && a.equipment_coverage()==10_000
    }

    fn tank_candidate(&self,o:&Order,site:AdminId)->Option<String> {
        self.model_candidate(o,site,TankModel::Early)
    }

    fn mount_ready(&self,id:&str,model:TankModel)->bool {
        if !model.mounted() {return true;}
        let Some(a)=self.armies.units.get(id) else{return false;};
        // One field post and an actual pattern set. Already allocated sets
        // remain with the heavy crews, launchers and deployed batteries.
        a.issued_field_sets()>a.ordnance.pattern_issue.sections.reserved() as u64
            +a.deployed_guns()+u64::from(a.condition.launcher.is_some())
            && !self.org_registry.allocation.stopped(id,"steel")
    }

    fn model_candidate(&self,o:&Order,site:AdminId,model:TankModel)->Option<String> {
        self.model_course(o,site,model,false)
    }
    fn model_course(&self,o:&Order,site:AdminId,model:TankModel,study:bool)->Option<String> {
        let w=&self.armies.motors.chassis;
        if !self.uncontested_chassis(o) || self.supply_controller(site)!=Some(o.owner.as_str()) {return None;}
        let present=|id:&str|self.chassis_unit(id,site,&o.owner) && self.tank_crew(id,&o.owner) && self.mount_ready(id,model)
            && (model!=TankModel::Carrier || self.carrier_ready(id))
            && (!model.mounted() || !self.tow_assigned_today(id,self.clock.current_day()));
        if let Some(v)=w.tanks.get(&o.slot()) {
            if v.last.is_some_and(|d|d>=self.clock.current_day()) || v.wreck().is_none() && !self.vehicle_at_rail(v,true){return None;}
            if let Some(loss)=v.wreck() {
                let node=self.macro_economy.local.get(&o.center)?;
                let station=o.center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&node.unit))?;
                let yard=self.place_coordinates(station)?;
                if ground_distance_metres(yard,loss.point)>250. || !self.administrative_opening.land_segment(yard,loss.point).ok()? {
                    let (serial,_,_,kg)=self.wreck_at(&o.owner,&o.center,None)?;
                    if !self.recovery_delivered(&o.owner,station,serial,kg) && !self.rail_delivered(v,serial) {return None;}
                }
            }
            return ((v.available()==0 || study && self.medium_released(v))
                && present(v.crew()) && self.tank_paid(v)).then(||v.crew().into());
        }
        self.armies.units.keys().find(|id|present(id) && !w.tanks.values().any(|v|v.crew()==id.as_str())).cloned()
    }

    pub(in crate::formal_bootstrap) fn tank_study_site(&self,owner:&str)->bool {
        self.armies.motors.chassis.deliveries.values().any(|o|o.owner==owner &&
            self.funded_site_base(&o.maker).is_some_and(|p|self.tank_candidate(o,p.district_id).is_some()))
    }

    pub(super) fn tank_kit(&self,day:u32,o:&Order,maker:&str,site:AdminId,petrol:bool,model:TankModel)->Option<Kit> {
        if maker!=o.maker || day<=o.day || !self.technology_known_by(&o.owner,model.subject(),i64::from(day)-1) {return None;}
        let army=self.model_candidate(o,site,model)?;
        if model==TankModel::Heavy {
            let v=self.armies.motors.chassis.tanks.get(&o.slot())?;
            if !self.rail_near(v.jobs.last()?,&o.center) || v.rail.position()!=Some(o.center.as_str()){return None;}
            self.heavy_path(v,i64::from(day))?;
        }
        let repair=self.armies.motors.chassis.tanks.contains_key(&o.slot());
        let convert=self.armies.motors.chassis.tanks.get(&o.slot()).is_some_and(|v|v.model()!=model);
        let rebuild=self.armies.motors.chassis.tanks.get(&o.slot()).and_then(Vehicle::wreck).is_some();
        let node=self.macro_economy.local.get(&o.center)?;
        let fuel=if petrol {"gasoline"} else {"kerosene"};
        if let Some(v)=self.armies.motors.chassis.tanks.get(&o.slot()) {
            if v.jobs.first()?.kit.as_ref()?.target.fuel!=fuel {return None;}
        }
        let (refinery,oil)=if petrol {
            let (supplier,price)=self.petrol_quote(&o.center,model.fill())?;
            (Some(supplier),price)
        } else {(None,self.macro_economy.construction_input_quote(&node.unit,&o.center,fuel,model.fill()).ok()?)};
        let reference=if let Some(a)=&refinery {Some(self.petrol_reference(a,model.fill())?)} else {None};
        let exit=if model.medium_family() {Some(self.medium_order(o,&army,petrol,model)?)} else {None};
        Some(Kit{target:Target{fitting:None,army,fuel:fuel.into(),refinery,repair,rebuild,model,convert,exit},oil,reference})
    }

    pub(super) fn tank_live(&self,o:&Order)->bool {
        let Some(k)=&o.kit else {return false};
        let w=&self.armies.motors.chassis;
        let Some(base)=w.deliveries.get(&o.slot()) else {return false};
        let Some(p)=self.funded_site_base(&o.maker) else {return false};
        base.maker==o.maker && self.model_candidate(base,p.district_id,k.target.model).as_deref()==Some(o.army.as_str())
            && k.target.fitting.as_ref().is_none_or(|f|self.fitting_quote(base,k,o.day).as_ref()==Some(f))
            && k.target.refinery.as_ref().is_none_or(|account|self.petrol_quote(&o.center,k.target.model.fill())
                .is_some_and(|(seller,price)|seller==*account && price==k.oil && self.petrol_reference(account,k.target.model.fill())==k.reference))
            && !self.org_registry.allocation.stopped(&o.owner,&k.target.fuel)
            && !self.org_registry.allocation.stopped(&o.army,&k.target.fuel)
            && self.technology_known_by(&o.owner,k.target.model.subject(),i64::from(o.day)-1)
    }

    fn tank_paid(&self,v:&Vehicle)->bool {
        v.jobs.iter().all(|o|self.uncontested_chassis(o) && !self.ledger.disputed(&format!("{}:oil",o.batch())))
    }

    pub(in crate::formal_bootstrap) fn assigned_tank(&self,id:&str)->bool {
        self.armies.motors.chassis.tanks.values().any(|v|v.crew()==id)
    }

    // A committed car can have no remaining sorties or be damaged in the
    // ensuing battle. Read its posted use, never tomorrow's readiness.
    pub(in crate::formal_bootstrap::army::motor) fn group_sorties_posted(&self,id:&str,owner:&str,day:i64,n:u64)->bool{
        self.armies.motors.chassis.tanks.values().any(|v|v.crew()==id
            && v.last==Some(day) && v.sorties>=n
            && v.jobs.last().is_some_and(|o|o.owner==owner && v.operations.get(&o.day)==Some(&day)))
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap::army::motor) fn fixture_group_tank(&mut self,id:&str,center:&str){
        let target=Target{fitting:None,model:TankModel::Early,exit:None,convert:false,army:id.into(),
            fuel:"crude_petroleum".into(),refinery:None,repair:false,rebuild:false};
        let job=Order{plate:None,car:false,owner:self.armies.units[id].government.clone(),
            maker:"fixture".into(),center:center.into(),army:id.into(),day:1,output:id.into(),base:1,steel:1,rate:1,
            kit:Some(Kit{target,oil:1,reference:None})};
        self.armies.motors.chassis.tanks.insert(job.slot(),Vehicle{jobs:vec![job],..Default::default()});
    }

    // The mount remains on its original hull through routine service only.
    // A reconstruction or conversion has a separate paid serial.
    pub(in crate::formal_bootstrap::army::motor) fn radio_hull(&self,id:&str,day:i64)->Option<String>{
        let w=&self.armies.motors.chassis;
        let (slot,v)=w.tanks.iter().find(|(_,v)|v.crew()==id)?;
        let base=w.deliveries.get(slot)?;
        if !matches!(v.model(),TankModel::Early|TankModel::Light|TankModel::Infantry|TankModel::Universal)
            || !self.medium_released(v) || self.medium_assigned_today(id,day)
            || v.rail_bound() || v.wreck().is_some() || v.last.is_some_and(|d|d>=day)
            || v.jobs.last().is_none_or(|o|i64::from(o.day)>=day)
            || self.tow_assigned_today(id,day) || self.patrol_assigned_today(id,day)
            || !self.tank_crew(id,&base.owner) || v.available()==0 || !self.tank_paid(v)
            || !self.uncontested_chassis(base) || !self.technology_known_by(&base.owner,v.model().subject(),day-1){return None;}
        v.jobs.iter().rev().find(|o|o.kit.as_ref().is_some_and(|k|!k.target.repair || k.target.rebuild || k.target.convert)).map(Order::batch)
    }
    pub(in crate::formal_bootstrap::army::motor) fn radio_hull_record(&self,id:&str,owner:&str,serial:&str,day:i64)->bool{
        self.armies.motors.chassis.tanks.values().any(|v|v.crew()==id && v.jobs.iter().rev()
            .find(|o|i64::from(o.day)<day && o.kit.as_ref().is_some_and(|k|!k.target.repair || k.target.rebuild || k.target.convert))
            .is_some_and(|o|o.owner==owner && o.batch()==serial && o.kit.as_ref().is_some_and(|k|
                matches!(k.target.model,TankModel::Early|TankModel::Light|TankModel::Infantry|TankModel::Universal))))
    }

    pub(in crate::formal_bootstrap::army::motor) fn group_chassis_record(&self,owner:&str,day:i64,combined:bool)->bool{
        let mut tanks=BTreeSet::new();
        let mut carriers=BTreeSet::new();
        for v in self.armies.motors.chassis.tanks.values(){
            for job in v.jobs.iter().filter(|j|j.owner==owner && i64::from(j.day)<=day){
                let Some(k)=&job.kit else{continue;};
                match k.target.model{
                    TankModel::Early|TankModel::Light|TankModel::Infantry|TankModel::Universal|TankModel::Medium=>{tanks.insert(v.crew());}
                    TankModel::Carrier=>{carriers.insert(v.crew());}
                    _=>{}
                }
            }
        }
        tanks.len()>=2 && (!combined || carriers.iter().any(|id|tanks.len()-usize::from(tanks.contains(*id))>=2))
    }
    pub(in crate::formal_bootstrap::army::motor) fn group_hull(&self,id:&str,day:i64)->Option<String>{
        let v=self.armies.motors.chassis.tanks.values().find(|v|v.crew()==id)?;
        let o=v.jobs.iter().rev().find(|o|i64::from(o.day)<day && o.kit.as_ref()
            .is_some_and(|k|!k.target.repair || k.target.rebuild || k.target.convert))?;
        matches!(o.kit.as_ref()?.target.model,TankModel::Early|TankModel::Light|TankModel::Infantry|TankModel::Universal|TankModel::Medium)
            .then(||o.batch())
    }
    pub(in crate::formal_bootstrap) fn tank_sorties(&self,id:&str)->u64 {
        self.checked_sorties(id,false)
    }
    pub(in crate::formal_bootstrap::army::motor) fn checked_sorties(&self,id:&str,opening:bool)->u64 {
        let w=&self.armies.motors.chassis;
        let Some((slot,v))=w.tanks.iter().find(|(_,v)|v.crew()==id) else {return 0};
        let Some(base)=w.deliveries.get(slot) else {return 0};
        if self.group_spent(id).0{return 0;}
        if !self.medium_released(v) || !self.vehicle_at_rail(v,false) || !self.mount_ready(id,v.model()) {return 0;}
        if v.available()==0 || !self.uncontested_chassis(base) || !self.tank_paid(v)
            || !self.tank_crew(id,&base.owner) || !opening && !self.armies.units[id].supplied_infantry(self.clock.current_day())
            || !self.technology_known_by(&base.owner,v.model().subject(),self.clock.current_day()) {return 0;}
        v.available()
    }

    pub(in crate::formal_bootstrap) fn record_tank_use(&mut self,id:&str,amount:u64) {
        if amount==0 {return;}
        let Some(v)=self.armies.motors.chassis.tanks.values_mut().find(|v|v.crew()==id) else {return};
        v.sorties+=amount;
        v.last=Some(self.clock.current_day());
        if let Some(job)=v.jobs.last() {v.operations.insert(job.day,self.clock.current_day());}
    }

    pub(in crate::formal_bootstrap) fn record_tactical_wreck(&mut self,id:&str,cell:Option<[f64;2]>) {
        self.record_tank_loss(id,cell.unwrap_or(self.armies.units[id].point));
    }

    pub(in crate::formal_bootstrap) fn record_tank_loss(&mut self,id:&str,point:[f64;2]) {
        let Some(v)=self.armies.motors.chassis.tanks.values_mut().find(|v|v.crew()==id) else {return};
        if v.wreck().is_some() {return;}
        let unused=v.available();
        if let Some(job)=v.jobs.last() {
            v.losses.entry(job.day).or_insert(Loss{day:self.clock.current_day(),point,unused});
            if v.model().mounted() {
                // The wreck retains the hull. Strike the destroyed issue once,
                // without drawing replacements or recreating personnel here.
                let unit=self.armies.units.get_mut(id).unwrap();
                if unit.condition.mounted_job.take().is_some() {
                    let stores=&mut unit.ordnance;
                    for (good,amount) in [("machinery",2),("steel",30)] {
                        if let Some(n)=stores.equipment_milli.get_mut(good) {*n=(*n-amount).max(0);}
                    }
                    stores.pattern_issue.field_sets=(stores.pattern_issue.field_sets-2).max(0);
                    stores.pattern_issue.retain(&stores.equipment_milli);
                }
            }
        }
    }

    pub(super) fn validate_tanks(&self)->io::Result<()> {
        self.validate_armoured_carrier_lifts()?;
        let w=&self.armies.motors.chassis;
        let mut assigned=BTreeSet::new();
        let today=self.clock.current_day();
        for (id,a) in &self.armies.units {
            let mounted=w.tanks.values().find(|v|v.crew()==id && v.model().mounted() && v.wreck().is_none())
                .and_then(|v|v.jobs.last()).map(|o|o.day);
            if a.condition.mounted_job!=mounted {return Err(invalid("车载炮位与整合批次不符"));}
        }
        for (slot,v) in &w.tanks {
            self.validate_medium(v)?;
            self.validate_flatcar(v)?;
            if v.losses.values().any(|l|l.unused>LIMIT) {return Err(invalid("坦克战损余油超限"));}
            let used=v.sorties.saturating_add(v.losses.values().map(|l|l.unused).sum::<u64>());
            if v.jobs.is_empty() || !assigned.insert(v.crew()) || used>LIMIT*v.jobs.len() as u64
                || v.available()>LIMIT || (v.sorties==0)!=v.last.is_none()
                || v.wreck().is_some() && v.available()>0
                || v.last.is_some_and(|d|d>today || d<i64::from(v.jobs[(v.sorties.saturating_sub(1)/LIMIT) as usize].day)) {
                return Err(invalid("坦克出勤、乘员或余油记录不符"));
            }
            let mut prev=0;
            let mut losses=0;
            for (i,o) in v.jobs.iter().enumerate() {
                if *slot!=o.slot() || o.army!=v.crew() || o.day<=prev || o.kit.as_ref().is_none_or(|k|
                    k.target.repair!=(i>0) || k.target.rebuild!=v.losses.contains_key(&prev)
                        || k.target.convert!=(i>0 && v.jobs[i-1].kit.as_ref().is_some_and(|x|x.target.model!=k.target.model))
                        || v.jobs[0].kit.as_ref().is_none_or(|first|first.target.fuel!=k.target.fuel)) {
                    return Err(invalid("坦克修造单的底盘、部队或日期不符"));
                }
                if let Some(l)=v.losses.get(&o.day) {
                    losses+=1;
                    if l.day<i64::from(o.day) || l.day>today || v.jobs.get(i+1).is_some_and(|n|i64::from(n.day)<l.day)
                        || !(-180.0..=180.0).contains(&l.point[0]) || !(-90.0..=90.0).contains(&l.point[1]) {
                        return Err(invalid("坦克战损日期或地点无效"));
                    }
                }
                prev=o.day;
            }
            if losses!=v.losses.len() || v.operations.iter().any(|(serial,d)|
                *d<i64::from(*serial) || *d>today || !v.jobs.iter().any(|j|j.day==*serial)
                || v.jobs.iter().any(|j|j.day>*serial && i64::from(j.day)<=*d)
                || v.losses.get(serial).is_some_and(|l|l.day<*d || l.unused==LIMIT))
            {return Err(invalid("坦克战损与装车记录不符"));}
        }
        if w.deliveries.values().any(|o|o.kit.is_some()) {return Err(invalid("底盘重复装甲"));}
        for o in w.quotes.values().chain(w.paid()) {
            let Some(k)=&o.kit else {continue};
            if !k.target.valid_fuel() || k.target.army!=o.army || k.reference.is_some()!=k.target.refinery.is_some()
                || !self.valid_exit(&k.target,&o.center) || k.target.model.needs_plate() && o.plate.is_none()
                || k.target.model==TankModel::Heavy && w.tanks.get(&o.slot()).is_none_or(|v|!self.valid_heavy_job(v,o))
                || w.deliveries.get(&o.slot()).is_none_or(|b|b.maker!=o.maker || b.day>=o.day)
                || !self.technology_known_by(&o.owner,k.target.model.subject(),i64::from(o.day)-1) {
                return Err(invalid("坦克整合资格、燃料或厂方不符"));
            }
        }
        for p in w.permits.values() {
            if let Some(t)=&p.kit {
                if t.army.is_empty() || !t.valid_fuel() || !self.technology_known_by(&p.owner,t.model.subject(),p.day)
                    || !self.valid_exit(t,&p.center) || t.model.needs_plate() && p.mill.is_none()
                    || w.deliveries.get(&depot(&p.owner,&p.center)).is_none_or(|o|o.maker!=p.maker || i64::from(o.day)>=p.day) {
                    return Err(invalid("坦克委托与供货厂不符"));
                }
            }
        }
        Ok(())
    }

    pub(super) fn tank_report(&self,o:&Order)->String {
        let Some(v)=self.armies.motors.chassis.tanks.get(&o.slot()) else {return "尚未装甲".into()};
        let status=if !self.medium_released(v) {"待实车验收或返站"} else if v.wreck().is_some() {"战损停机，需回收重装"} else if v.available()==0 {"需回厂检修补油"} else if self.tank_sorties(v.crew())>0 {"可突击"} else {"待整备"};
        let status=if v.model()==TankModel::Carrier && status=="可突击" {"可接驳"}else{status};
        format!("已装{} · {} · {status} · {}余{}千克 · 底盘累计出勤{}次{}",v.model().label(),v.crew(),
            v.jobs[0].kit.as_ref().unwrap().target.fuel_name(),v.available() as i64*v.model().burn(),v.sorties,v.lift_report())
    }

    pub(super) fn tank_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if ![SUBJECT,"light_tanks","infantry_tanks","medium_tanks","tank_destroyers","self_propelled_artillery","armoured_personnel_carriers","heavy_tanks","universal_tanks"].into_iter().any(|id|out.has(id)) {return;}
        let w=&self.armies.motors.chassis;
        if let Some(p)=w.permits.get(owner).filter(|p|p.kit.is_some()) {
            let id=p.kit.as_ref().unwrap().model.subject();
            if out.has(id) {out.signed(id,p.day,&p.center,"装甲整合或返厂检修委托");}
        }
        for (slot,v) in &w.tanks {
            let o=&v.jobs[0];
            if o.owner!=owner || !self.tank_paid(v) || !self.uncontested_chassis(&w.deliveries[slot]) {continue;}
            for (index,job) in v.jobs.iter().enumerate() {
                let target=&job.kit.as_ref().unwrap().target;
                let id=target.model.subject();
                if !out.has(id) {continue;}
                out.installed(id,i64::from(job.day),&job.center,format!("{} · {} · {}",target.task(),v.crew(),job.batch()));
                if target.model==TankModel::Carrier {v.lift_adoption(job.day,out);continue;}
                if let Some(&day)=v.operations.get(&job.day) {
                    let left=v.losses.get(&job.day).map_or_else(||if index+1==v.jobs.len(){v.available()}else{0},|l|l.unused);
                    if left<LIMIT {out.used(id,day,v.crew(),(LIMIT-left) as i64,"次当批出勤");}
                }
            }
            if v.operations.is_empty() && out.has(SUBJECT) {
                if let Some(day)=v.last {out.used(SUBJECT,day,v.crew(),v.sorties as i64,"次壕前突击");}
            }
        }
    }
}

impl Target {
    fn service(&self)->bool {self.repair && !self.rebuild && !self.convert}
    fn valid_fuel(&self)->bool {
        self.refinery.as_ref().map_or(self.fuel=="kerosene",|a|self.fuel=="gasoline" && !a.is_empty())
    }
    pub(super) fn fuel_name(&self)->&'static str {if self.refinery.is_some() {"汽油"} else {"煤油"}}
    pub(super) fn task(&self)->&'static str {if self.convert {"全套换型"} else if self.rebuild {"战损重装"} else if self.repair {"检修补油"} else {"装甲整合"}}
}
