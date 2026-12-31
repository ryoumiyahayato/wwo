// A heavy vehicle requires a through siding. The 18 t car is not part of
// the vehicle and neither a road cargo slot nor a bridge rating substitutes
// for a train path. An empty car at another yard still has to arrive.
use super::*;

impl InitialWorld {
    fn heavy_kg(&self,petrol:bool)->Option<u32>{
        let model=TankModel::Heavy;
        u32::try_from(2*self.macro_economy.truck_payload_grams("machinery",1)?+STEEL
            +model.steel(false)+100*i64::from(petrol)+model.fill()).ok()
    }
    pub(in crate::formal_bootstrap::army::motor::chassis::tank) fn heavy_path(&self,v:&Vehicle,day:i64)->Option<String>{
        let o=v.jobs.last()?;
        let car=v.rail.position()?;
        let owner=&o.owner;
        if i64::from(v.rail.purchase.as_ref()?.day)>=day || !self.clear_rail(&v.rail) || !self.tank_paid(v)
            || !self.tank_crew(v.crew(),owner) || !self.technology_known_by(owner,SUPPLY,day-1)
            || !self.uncontested_chassis(self.armies.motors.chassis.deliveries.get(&o.slot())?)
            || !self.armies.motors.chassis.paid().any(|job|job.owner==*owner && job.plate.is_some()
                && i64::from(job.day)<day && self.uncontested_chassis(job)){return None;}
        self.rail_yard(car,owner)?;
        let kg=self.heavy_kg(o.refinery().is_some())?;
        let front=self.rail_front(o,day,kg)?;
        let delivery=self.route_cost(car,&o.center,day,0)?;
        let fare=delivery.checked_add(self.route_cost(&o.center,&front,day,kg)?)?
            .checked_add(self.route_cost(&front,&o.center,day,kg)?)?;
        self.rail_budget(o,fare).then_some(front)
    }
    pub(in crate::formal_bootstrap) fn heavy_tank_site(&self,owner:&str)->bool {
        self.armies.motors.chassis.tanks.values().any(|v|{
            let Some(o)=v.jobs.last() else{return false;};
            o.owner==owner && v.rail.purchase.is_some() && self.heavy_path(v,self.clock.current_day()+1).is_some()
        })
    }
    pub(in crate::formal_bootstrap) fn heavy_tank_record(&self,owner:&str,day:i64)->bool {
        self.armies.motors.chassis.tanks.values().any(|v|v.jobs.first().is_some_and(|o|o.owner==owner)
            && v.rail.purchase.as_ref().is_some_and(|b|i64::from(b.day)<=day))
    }
    pub(in crate::formal_bootstrap::army::motor::chassis::tank) fn valid_heavy_job(&self,v:&Vehicle,o:&Order)->bool {
        v.rail.purchase.as_ref().is_some_and(|b|b.day<o.day) && o.plate.is_some()
            && self.technology_known_by(&o.owner,SUPPLY,i64::from(o.day)-1)
    }
}
