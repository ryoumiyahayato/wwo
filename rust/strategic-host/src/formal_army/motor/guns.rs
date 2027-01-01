// A short tow brings the gun and its existing crew from the formation's
// assembly point to a forward position inside its own strategic cell.
use super::*;

pub(super) const GUNS:&str="anti_tank_guns";

impl StrategicArmy {
    pub(in crate::formal_bootstrap::army) fn gun_capacity(&self)->u64 {
        let (rifles,guns)=self.issued_personnel();
        let c=self.effective_composition();
        let armed=rifles.saturating_sub(c.cavalry).min(c.infantry)
            .saturating_sub(if self.condition.engineers.is_some() {6} else {0});
        // Two seven-person crews, personal kit and two field sets still
        // leave room for the full tank on a two-tonne truck.
        guns.min(armed/6).min(2)
    }

    pub(in crate::formal_bootstrap::army) fn deployed_guns(&self)->u64 {
        self.condition.anti_tank.filter(|&(day,_)|self.ordnance.last_day==Some(day)
            && self.destination.is_none()).map_or(0,|(_,n)|n.min(self.gun_capacity()))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn gun_study_site(&self,owner:&str)->bool {
        self.armies.units.iter().any(|(id,a)|a.government==owner && a.gun_capacity()>0
            && self.field_trial_site(id,a).0 && a.condition.organization_bp>=7500
            && self.armies.motors.fleet.values().any(|v|{
                let l=&v.purchase.load;
                l.owner==owner && self.supply_controller(l.site)==Some(owner)
                    && self.place_coordinates(&l.station).is_some_and(|p|self.tow_path(owner,p,a.point).is_some())
            }))
    }

    fn forward_position(&self,a:&StrategicArmy,rocket:bool)->Option<([f64;2],i64)> {
        let owner=&a.government;
        let threat=self.armies.units.iter().filter(|(id,b)|b.government!=*owner
            && (if rocket {b.effective_composition().infantry>0}else{b.deployed_armor_bp()>0}) && self.military_counter_public(b)
            && !self.army_unavailable_for_land(id) && self.at_war(owner,&b.government))
            .map(|(_,b)|(ground_distance_metres(a.point,b.point),b.point))
            .filter(|(d,_)|*d>500. && *d<=DAILY_MARCH_METRES as f64)
            .min_by(|l,r|l.0.total_cmp(&r.0))?.1;
        let district=self.deployed_district(a)?;
        for metres in [250.,125.,60.,30.] {
            let (point,_)=march_leg(a.point,threat,metres);
            if self.world_military_cell_at(point,a.cell.size_km)!=Some(a.cell)
                || self.administrative_opening.district_at(point)!=Some(district) {continue;}
            if let Some(distance)=self.tow_path(owner,a.point,point) {return Some((point,distance));}
        }
        None
    }

    pub(super) fn gun_quote(&self,slot:&str,l:&Load,id:&str,day:i64)->Option<Ticket> {
        self.support_quote(slot,l,id,day,false,false).or_else(||self.support_quote(slot,l,id,day,true,false))
    }

    pub(super) fn support_quote(&self,slot:&str,l:&Load,id:&str,day:i64,rocket:bool,study:bool)->Option<Ticket> {
        let a=self.armies.units.get(id)?;
        let owner=&l.owner;
        let manual=self.player_directs(owner);
        if a.government!=*owner || a.destination.is_some() || !self.home_commands_army(a)
            || !self.army_supplied_by_home(a) || self.army_unavailable_for_land(id)
            || self.armies.engaged(id) || self.armies.pending.iter().any(|p|p==id)
            || self.military_refuses_orders(id) || !self.military_counter_public(a)
            || self.army_directive(id).posture==ArmyPosture::Guerrilla
            || self.army_directive(id).posture!=ArmyPosture::Defend && self.place_coordinates(&a.recruiting_place)!=Some(a.point)
            || self.armies.formations.contains_key(id) || self.political_successor(owner).is_some()
            || self.supply_controller(l.site)!=Some(owner) || self.local_arsenal_district(id).is_none()
            || (!rocket && (a.condition.launcher.is_some() || !self.technology_known_by(owner,GUNS,day-1)))
            || rocket && (!self.technology_known_by(owner,TOW,day-1)
                || !study && !self.technology_known_by(owner,ROCKETS,day-1))
            || !self.technology_known_by(owner,"quick_firing_field_guns",day-1)
            || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || self.org_registry.allocation.stopped(owner,"consumables")
            || ["steel","machinery","ammunition"].iter().any(|g|self.org_registry.allocation.stopped(id,g))
            || self.military_pay_overdue(owner) || a.condition.arrears_centimes!=0
            || a.condition.organization_bp<7500 || !a.ordnance.last_day.is_some_and(|d|
                (day-1..=day).contains(&d) && a.supplied_infantry(d))
            || a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0)<2 {return None;}
        let sets=a.gun_capacity().min(if rocket {1}else{2});
        if sets==0 {return None;}
        // A quotation can use a short dry run in the garrison's own cell.
        // Deployment still needs a real observed target.
        let (mut to,mut distance)=if study {
            let district=self.deployed_district(a)?;
            [0.001,-0.001].into_iter().find_map(|offset|{
                let end=[a.point[0],a.point[1]+offset];
                if self.world_military_cell_at(end,a.cell.size_km)!=Some(a.cell)
                    || self.administrative_opening.district_at(end)!=Some(district){return None;}
                self.tow_path(owner,a.point,end).filter(|&d|d>0).map(|d|(end,d))
            })?
        } else {self.forward_position(a,rocket)?};
        if let Some(key)=&a.condition.launcher {
            let prior=self.armies.motors.towing.trips.get(key)?;
            to=prior.to;
            distance=self.tow_path(owner,a.point,to)?;
        }
        let approach=self.tow_path(owner,self.place_coordinates(&l.station)?,a.point)?;
        let rate=if let Some(t)=self.armies.motors.towing.drivers.get(slot).filter(|t|t.day==day && t.id==id) {
            t.rate
        } else {self.macro_economy.local.get(&l.center)?.paid_sector_work(day*MINUTES_PER_DAY)[1].0?};
        let mut t=Ticket{manual,day,slot:slot.into(),id:id.into(),goal:a.cell,from:a.point,to,
            sets,approach,distance,gain:0,rate,oil:0,riders:0,defense:true,rockets:None,relay:None};
        if rocket {t.rockets=Some(self.kit_quote(&t,l)?);}
        self.tow_cost(&mut t)?;
        Some(t)
    }

    pub(in crate::formal_bootstrap::army) fn deploy_guns(&mut self)->io::Result<()> {
        for a in self.armies.units.values_mut() {
            if a.condition.anti_tank.is_some_and(|(d,_)|d!=self.clock.current_day()) {a.condition.anti_tank=None;}
        }
        let orders=self.armies.motors.towing.drivers.values().filter(|t|t.defense).cloned().collect::<Vec<_>>();
        for order in orders {
            if order.day!=self.clock.current_day() {continue;}
            let Some(l)=self.towing_site(&order) else {continue};
            let Some(t)=self.support_quote(&order.slot,l,&order.id,order.day,order.rockets.is_some(),false) else {continue};
            if self.armies.units[&order.id].ordnance.last_day!=Some(order.day)
                || t.from!=order.from || t.to!=order.to || t.goal!=order.goal || t.sets!=order.sets
                || t.manual!=order.manual || t.rate!=order.rate || t.oil>order.oil
                || t.rockets.is_some() && t.key()!=order.key() {continue;}
            if !self.pay_tow(&t)? {continue;}
            let condition=&mut self.armies.units.get_mut(&t.id).unwrap().condition;
            if t.rockets.is_some(){condition.launcher=Some(t.batch());}
            else {condition.anti_tank=Some((t.day,t.sets));}
            self.armies.motors.towing.drivers.remove(&t.slot);
            self.armies.motors.towing.trips.insert(t.batch(),t);
        }
        Ok(())
    }

    pub(super) fn valid_gun_posts(&self)->bool {
        let mut issued=BTreeSet::new();
        let day=self.clock.current_day();
        let book=&self.armies.motors.towing;
        for t in book.trips.values().chain(book.signed.values()).filter(|t|t.defense) {
            if !issued.insert((&t.id,t.day)) || self.world_military_cell_at(t.to,t.goal.size_km)!=Some(t.goal)
                || self.world_military_cell_at(t.from,t.goal.size_km)!=Some(t.goal) {return false;}
        }
        self.armies.units.iter().all(|(id,a)|a.condition.anti_tank.is_none_or(|(d,n)|d==day
            && book.trips.values().any(|t|t.defense && t.rockets.is_none() && t.day==d && t.id==*id && t.sets==n
                && t.from==a.point && t.goal==a.cell && self.towing_site(t).is_some_and(|l|l.owner==a.government))))
    }
}
