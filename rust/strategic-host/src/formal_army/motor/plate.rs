// Only a new paid collection at the mill can identify rolled plate. Quote a
// 50 kg fitting inside the required steel mass; the shelf sells the balance.
use super::*;
#[path="plate_quality.rs"]
mod quality;
const KG:i64=50;
const ID_ROLL:&str="continuous_rolling";

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Plate {
    pub(super) mill:String,
    pub(super) shift:String,
    pub(super) price:i64,
}

impl Plate {
    pub(super) fn reference(&self,o:&Order)->String {
        format!("plate:{}:{}:{}:{}:{KG}",self.mill,self.shift,o.day,o.army)
    }
}
impl Order {
    pub(super) fn mill(&self)->Option<&str> {self.plate.as_ref().map(|p|p.mill.as_str())}
    pub(super) fn shelf(&self)->i64 {self.steel_kg()-if self.plate.is_some() {KG}else{0}}
}

impl InitialWorld {
    fn live_plate(&self,o:&Order,hours:f64)->Option<Plate> {
        if crate::calendar::date_at_day(i64::from(o.day)).0<1928 {return None;}
        let d=self.funded_site_base(&o.maker)?.district_id;
        let node=self.macro_economy.local.get(&o.center)?;
        let station=o.center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&node.unit))?;
        let a=self.armies.units.get(&o.army)?;
        if a.condition.organization_bp<7500 || a.ordnance.maintenance_bp!=10_000
            || self.controlled_logistics_station(&o.owner,d,a.point)!=Some(station) {return None;}
        let w=&self.armies.motors.chassis;
        if w.paid().any(|s|s.day==o.day && s.center==o.center && s.plate.is_some()) {return None;}
        let mut sources=Vec::new();
        let mut total=0i64;
        for (key,&batches) in &self.enterprises.industry_daily_batches {
            if batches<=0 {continue;}
            let line=self.enterprises.lines.get(key);
            let p=line.map(|l|&l.plant).or_else(||self.funded_site_base(key))?;
            let Some(&per)=p.outputs.get("steel") else {continue};
            if per<=0 || self.credit_center(p).ok()?!=o.center {continue;}
            let n=per.checked_mul(batches)?;
            total=total.checked_add(n)?;
            if n<KG || p.district_id!=d || p.recipe!="steelworks" || p.polity!=node.unit
                || !line.and_then(|l|l.state.operating_id()).is_some_and(|m|matches!(m,"steelworks.continuous"|"steelworks.regulated"))
                || !line.and_then(|l|l.method_on(i64::from(o.day))).is_some_and(|m|matches!(m.id.as_str(),"steelworks.continuous"|"steelworks.regulated"))
                || !self.technology_known_by(&p.organization(),ID_ROLL,i64::from(o.day)-1)
                || self.org_registry.allocation.stopped(&p.organization(),"steel")
                || w.permits.get(&o.owner).is_some_and(|s|s.mill.as_ref()!=Some(key)) {continue;}
            if let Some(shift)=self.truck_shift(p,o.day).filter(|r|!self.ledger.disputed(r)) {
                sources.push((key,n,shift));
            }
        }
        for (key,n,shift) in sources {
            // Assume every prior withdrawal consumed this particular mill's
            // output first. Only the provable remainder can be named.
            if self.macro_economy.steel_at_mill(&o.center,total-n+KG,0.,hours).is_none() {continue;}
            let price=self.macro_economy.steel_at_mill(&o.center,KG,0.,hours)?;
            return Some(Plate{mill:key.clone(),shift,price});
        }
        None
    }

    pub(super) fn specify_plate(&self,o:&mut Order,hours:f64) {
        let Some(maker)=self.funded_site_base(&o.maker) else {return};
        let permits=&self.armies.motors.chassis.permits;
        if permits.get(&maker.organization()).is_some_and(|s|s.mill.is_none()) {return;}
        let Some(p)=self.live_plate(o,hours) else {return};
        let Ok(price)=self.macro_economy.construction_input_quote(&maker.polity,&o.center,"steel",o.steel_kg()-KG) else {return};
        let prior=o.steel;
        o.steel=price;
        o.plate=Some(p);
        if o.total().is_none() {o.plate=None;o.steel=prior;}
    }

    pub(super) fn plate_permitted(&self,o:&Order,hours:f64)->bool {
        let Some(s)=&o.plate else {return true};
        let Some(p)=self.funded_site_base(&s.mill) else {return false};
        self.chassis_permitted(o,&p.organization()) && self.live_plate(o,hours).as_ref()==Some(s)
    }
    pub(super) fn valid_plate(&self,o:&Order)->bool {
        let Some(s)=&o.plate else {return true};
        let Some(line)=self.enterprises.lines.get(&s.mill) else {return false};
        let p=&line.plant;
        let day=i64::from(o.day);
        p.recipe=="steelworks" && self.credit_center(p).ok().as_ref()==Some(&o.center)
            && self.funded_site_base(&o.maker).is_some_and(|q|q.district_id==p.district_id && q.polity==p.polity)
            && line.method_on(day).is_some_and(|m|matches!(m.id.as_str(),"steelworks.continuous"|"steelworks.regulated"))
            && self.technology_known_by(&p.organization(),ID_ROLL,day-1) && shift_present(&self.ledger,p,o.day,&s.shift)
    }

    pub(in crate::formal_bootstrap) fn army_plate_record(&self,owner:&str,day:i64)->bool {
        self.armies.motors.chassis.paid().any(|o|o.owner==owner && i64::from(o.day)<=day && o.plate.is_some())
    }
    pub(in crate::formal_bootstrap) fn army_plate_site(&self,owner:&str)->bool {
        self.armies.motors.chassis.paid().any(|o|o.owner==owner && o.plate.is_some() && self.uncontested_chassis(o)
            && self.funded_site_base(&o.maker).is_some_and(|p|self.chassis_unit(&o.army,p.district_id,owner))
            && self.armies.units.get(&o.army).is_some_and(|a|a.condition.organization_bp>=7500 && a.ordnance.maintenance_bp==10_000))
    }
    pub(super) fn plate_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(ID_ROLL) {return;}
        for o in self.armies.motors.chassis.paid().filter(|o|o.owner==owner && self.uncontested_chassis(o)
            && self.technology_known_by(owner,ID_ROLL,i64::from(o.day)-1)) {
            if let Some(p)=&o.plate {
                out.used(ID_ROLL,i64::from(o.day),format!("{} → {} · {}",p.mill,o.army,o.center),KG,"千克装配验收轧板");
            }
        }
    }
}
