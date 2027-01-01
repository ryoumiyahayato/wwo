// The proving route remains tied to the works. A stationary strategic
// position fixes the role for the entire contact, including a change of
// tactical engine. Losing capacity can disable mobile fire, never switch kits.
use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap::army) fn universal_role(&self,id:&str)->TankModel {
        let point=self.armies.units[id].point;
        let near=self.armies.motors.chassis.tanks.values().find(|v|v.crew()==id)
            .and_then(|v|v.jobs.last()).and_then(|o|{
                let edge=o.kit.as_ref()?.target.exit.as_deref()?;
                self.transport.network().segment(edge)
            }).is_some_and(|e|[&e.from,&e.to].into_iter().any(|station|
                self.place_coordinates(station).is_some_and(|p|ground_distance_metres(p,point)<=1500.)));
        if near {TankModel::Medium} else {TankModel::Infantry}
    }

    pub(in crate::formal_bootstrap) fn universal_record(&self,owner:&str,day:i64)->bool {
        self.armies.motors.chassis.tanks.values().any(|v|v.proven_model(owner,TankModel::Medium,day))
    }

    // Trial work starts with a real used vehicle at its home works. No
    // operating hull is withdrawn by the study or reclassified on completion.
    pub(in crate::formal_bootstrap) fn universal_site(&self,owner:&str)->bool {
        let day=self.clock.current_day();
        if !self.technology_known_by(owner,"precision_grinders",day)
            || !self.technology_known_by(owner,"medium_tanks",day){return false;}
        let w=&self.armies.motors.chassis;
        w.tanks.iter().any(|(slot,v)|{
            let Some(o)=w.deliveries.get(slot) else{return false;};
            if o.owner!=owner || v.model()!=TankModel::Medium || v.available()==LIMIT
                || self.armies.units.get(v.crew()).is_none_or(|a|a.ordnance.maintenance_bp!=10_000)
                || !v.proven_model(owner,TankModel::Medium,day)
                || !self.uncontested_chassis(o) || !self.tank_paid(v)
                || !self.medium_released(v) || !self.vehicle_at_rail(v,true)
                || !self.tank_crew(v.crew(),owner){return false;}
            let Some(p)=self.funded_site_base(&o.maker) else{return false;};
            self.chassis_unit(v.crew(),p.district_id,owner)
                && (v.wreck().is_none() || self.model_candidate(o,p.district_id,TankModel::Universal).is_some())
                && self.medium_order(o,v.crew(),v.jobs.last().is_some_and(|j|j.refinery().is_some()),TankModel::Universal).is_some()
        })
    }
}
