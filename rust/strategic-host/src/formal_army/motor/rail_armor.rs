// Whole vehicles travel without their crew. Assembly, orders and vehicle
// position are independent. Only the unit at the actual siding may deploy.
use super::*;
#[path="heavy.rs"]
mod heavy;

#[derive(Debug,Clone,Copy,Default,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum Mission {
    #[default]
    Recovery,
    Delivery,
    Outward(u64),
    Return(u64),
}
impl Mission {
    pub(super) fn intact(self)->bool{matches!(self,Self::Outward(_)|Self::Return(_))}
    pub(super) fn rescue(self)->bool{self==Self::Recovery}
}
impl InitialWorld {
    fn rail_order_points(&self,o:&Order,center:&str)->bool {
        let Some(a)=self.armies.units.get(&o.army) else{return false;};
        let Some(goal)=a.destination else{return false;};
        let Some(point)=center.strip_prefix("market:center:").and_then(|s|self.place_coordinates(s)) else{return false;};
        self.validate_army_march(&o.owner,&o.army,goal).is_ok() &&
            self.land_march_point(goal).ok().flatten().is_some_and(|p|ground_distance_metres(p,point)<=1500.
                && self.administrative_opening.land_segment(p,point).unwrap_or(false))
    }
    fn rail_garrison(&self,owner:&str,point:[f64;2])->bool {
        self.armies.units.iter().any(|(id,a)|a.government==owner && a.strength>0 && a.destination.is_none()
            && a.prepared_teams(self.clock.current_day())>0 && self.home_commands_army(a)
            && !self.military_refuses_orders(id) && !self.army_unavailable_for_land(id)
            && ground_distance_metres(a.point,point)<=1500.
            && self.administrative_opening.land_segment(a.point,point).unwrap_or(false))
            && self.armies.units.values().any(|a|a.strength>0 && self.military_counter_public(a)
                && self.at_war(owner,&a.government) && ground_distance_metres(point,a.point)<=50_000.)
    }
    pub(in crate::formal_bootstrap::army::motor::chassis::tank) fn rail_near(&self,o:&Order,center:&str)->bool {
        let Some(a)=self.armies.units.get(&o.army) else{return false;};
        let Some(p)=center.strip_prefix("market:center:").and_then(|s|self.place_coordinates(s)) else{return false;};
        ground_distance_metres(a.point,p)<=1500. && self.administrative_opening.land_segment(a.point,p).unwrap_or(false)
    }
    pub(super) fn intact_kg(&self,v:&Vehicle,job:u32,fuel:u64)->Option<u32>{
        if fuel>LIMIT {return None;}
        let kit=v.jobs.iter().rev().filter(|o|o.day<=job).filter_map(|o|o.kit.as_ref()).find(|k|!k.target.service())?;
        if kit.target.model.mounted() || kit.target.model==TankModel::Carrier{return None;}
        let kg=self.macro_economy.truck_payload_grams("machinery",1)?*2+STEEL+kit.steel()+fuel as i64*kit.target.model.burn();
        u32::try_from(kg).ok()
    }
    pub(super) fn rail_front(&self,o:&Order,day:i64,kg:u32)->Option<String>{
        let home=o.center.strip_prefix("market:center:")?;
        self.rail_yard(&o.center,&o.owner)?;
        let gross=kg.checked_add(self.macro_economy.truck_payload_grams(STOCK,1)? as u32)?;
        let at=day*MINUTES_PER_DAY;
        self.transport.network().segments().filter(|e|e.mode==TransportMode::Rail && (e.from==home || e.to==home))
            .filter_map(|e|{
                let end=if e.from==home {&e.to}else{&e.from};
                let center=format!("market:center:{end}");
                self.rail_yard(&center,&o.owner)?;
                let ordered=self.rail_order_points(o,&center);
                if !ordered && !self.rail_garrison(&o.owner,self.place_coordinates(end)?) {return None;}
                let plan=self.transport.flatcar_route(&e.id,home,end,at,gross)?;
                self.transport.flatcar_route(&e.id,end,home,plan.arrival_minute()+MINUTES_PER_DAY,gross)?;
                Some((!ordered,plan.fare_centimes(),center))
            }).min().map(|(_,_,center)|center)
    }
}

impl Vehicle {
    fn active_transport(&self)->Option<&Run>{
        let job=self.jobs.last()?.day;
        self.rail.runs.iter().rev().find(|r|r.trip.job==job && r.trip.mission.intact())
    }
    pub(in crate::formal_bootstrap::army::motor::chassis::tank) fn rail_bound(&self)->bool{
        let Some(o)=self.jobs.last() else{return false};
        self.model()==TankModel::Heavy || self.rail.purchase.as_ref().is_some_and(|b|b.job==o.day && b.front.is_some())
            || self.active_transport().is_some()
    }
}
impl InitialWorld {
    pub(in crate::formal_bootstrap::army::motor::chassis::tank) fn vehicle_at_rail(&self,v:&Vehicle,shop:bool)->bool{
        if shop && (v.rail.order.is_some() || v.rail.runs.last().is_some_and(|r|
            r.unloaded.is_none_or(|(day,_)|day>=self.clock.current_day()))){return false;}
        if !v.rail_bound(){return true;}
        let Some(o)=v.jobs.last() else{return false;};
        let site=if let Some(run)=v.active_transport() {
            if !run.unloaded.is_some_and(|(d,_)|d<self.clock.current_day()){return false;}
            &run.trip.to
        }else{&o.center};
        self.clear_rail(&v.rail) && (!shop || *site==o.center) && self.rail_yard(site,&o.owner).is_some() && self.rail_near(o,site)
    }
    fn can_ship_armor(&self,v:&Vehicle,day:i64)->bool{
        let Some(o)=v.jobs.last() else{return false;};
        v.wreck().is_none() && !v.model().mounted() && v.model()!=TankModel::Carrier
            && day>i64::from(o.day) && v.last.is_none_or(|d|d<day)
            && self.rail_yard(&o.center,&o.owner).is_some()
            && self.uncontested_chassis(&self.armies.motors.chassis.deliveries[&o.slot()]) && self.tank_paid(v)
            && self.medium_released(v) && !self.armies.engaged(v.crew()) && !self.army_unavailable_for_land(v.crew())
            && self.tank_crew(v.crew(),&o.owner) && !self.patrol_assigned_today(v.crew(),day) && !self.tow_assigned_today(v.crew(),day)
    }
    pub(super) fn rail_demand(&self,v:&Vehicle,day:i64)->Option<(String,u32,Option<String>)>{
        let o=v.jobs.last()?;
        if v.wreck().is_some(){
            let (center,kg)=self.rail_wreck(v,day)?;
            return Some((center,kg,None));
        }
        if !self.can_ship_armor(v,day) || v.available()==0 || !self.rail_near(o,&o.center) {return None;}
        let kg=self.intact_kg(v,o.day,v.available())?;
        let front=self.rail_front(o,day,kg)?;
        Some((o.center.clone(),kg,Some(front)))
    }
    pub(super) fn rail_operation(&self,v:&Vehicle,day:i64)->Option<(Dispatch,Plan)>{
        let o=v.jobs.last()?;
        let from=v.rail.position()?;
        if !self.can_ship_armor(v,day){return None;}
        self.rail_yard(from,&o.owner)?;
        let kg=self.intact_kg(v,o.day,v.available())?;
        let (to,mission)=if let Some(r)=v.active_transport().filter(|r|r.trip.to!=o.center){
            let still_needed=self.rail_order_points(o,from)
                || self.rail_garrison(&o.owner,self.place_coordinates(from.strip_prefix("market:center:")?)?);
            if r.trip.to!=from || !self.player_directs(&o.owner) && v.available()>0
                && !self.rail_order_points(o,&o.center)
                && (still_needed || self.rail_near(o,from)){return None;}
            (o.center.clone(),Mission::Return(v.available()))
        }else{
            if v.available()==0 || !v.rail_bound() && !self.rail_near(o,&o.center){return None;}
            let front=self.rail_front(o,day,kg)?;
            // A return order retains priority over another garrison's request.
            if self.rail_order_points(o,&o.center){return None;}
            if from!=o.center {(o.center.clone(),Mission::Delivery)}
            else {(front,Mission::Outward(v.available()))}
        };
        let load=if mission.intact(){kg}else{0};
        let tare=self.macro_economy.truck_payload_grams(STOCK,1)? as u32;
        let at=day*MINUTES_PER_DAY;
        let plan=self.rail_link(from,&to,at,tare+load)?;
        let rate=self.macro_economy.local.get(from)?.paid_sector_work(at)[1].0?;
        let t=Dispatch{slot:o.slot(),job:o.day,day,edge:plan.route().legs[0].segment_id.clone(),from:from.into(),to,
            load,tare,rate,freight:plan.fare_centimes(),mission};
        self.rail_budget(o,self.route_cost(from,&t.to,day,load)?).then_some((t,plan))
    }
}
