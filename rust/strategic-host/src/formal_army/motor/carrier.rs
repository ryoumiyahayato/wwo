// A lift is the last part of two existing march orders. Both vehicles draw
// from their paid workshop fills. No additional strategic unit is created.
use super::*;

const SEATS:u64=10;
const FINAL:u64=250;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lift {
    day:i64, job:u32, lead:String, lead_job:u32, riders:u64, infantry:u64,
    goal:MilitaryCell, from:[f64;2], to:[f64;2], advance:u64,
    start:[f64;2],leader_start:[f64;2],leader_end:[f64;2],arrived:bool,
    #[serde(default)]
    unloaded:bool,
}

impl Lift {
    fn batches(&self)->u64 {self.riders.div_ceil(SEATS)}
    fn aboard(&self)->u64 {self.infantry.min(1+(self.riders-1)%SEATS)}
    // Return empty for every load except the last. Earlier loads walk
    // the final approach after the carrier returns with the last party.
    fn metres(&self)->u64 {self.advance+2*(self.batches()-1)*(self.advance-FINAL)}
    fn issues(&self)->u64 {self.metres().div_ceil(10_000)}
    fn minutes(&self)->u64 {
        // Scenario shift. The column walks at 4 km/h, the carrier shuttles
        // at 15 km/h. Wait for the slower approach, count every loading.
        let approach=ground_distance_metres(self.start,self.from)
            .max(ground_distance_metres(self.leader_start,self.leader_end));
        ((approach*0.015).ceil() as u64).saturating_add(self.metres().div_ceil(250)+5*self.batches()+5)
    }
    fn fits(&self)->bool {
        (1..=600).contains(&self.riders) && (1..=self.riders).contains(&self.infantry)
            && (FINAL+1..=MARCH_LEG_METRES).contains(&self.advance)
            && self.issues()<=LIMIT && self.minutes()<=480
    }
}

fn lead_model(model:TankModel)->bool {
    matches!(model,TankModel::Early|TankModel::Light|TankModel::Infantry|TankModel::Medium|TankModel::Universal)
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::army) fn nearby_lead(&self,id:&str)->bool {
        let Some(a)=self.armies.units.get(id) else{return false;};
        self.armies.motors.chassis.tanks.values().any(|v|v.crew()!=id && lead_model(v.model())
            && self.armies.units.get(v.crew()).is_some_and(|b|b.government==a.government
                && ground_distance_metres(a.point,b.point)<=5000. && self.tank_sorties(v.crew())>0))
    }

    pub(in crate::formal_bootstrap::army) fn unload_carrier(&mut self,id:&str) {
        if let Some(l)=self.armies.motors.chassis.tanks.values_mut().find(|v|v.crew()==id)
            .and_then(|v|v.lifts.last_mut()) {l.unloaded=true;}
    }

    pub(super) fn carrier_ready(&self,id:&str)->bool {
        let Some(a)=self.armies.units.get(id) else{return false;};
        let c=a.effective_composition();
        c.armor>=6 && c.artillery==0 && c.cavalry==0 && c.infantry>0 && a.strength<=606
            && self.armies.motors.chassis.tanks.values().any(|v|v.crew()!=id && lead_model(v.model())
                && v.jobs.last().is_some_and(|o|o.owner==a.government) && self.tank_sorties(v.crew())>0)
    }

    pub(in crate::formal_bootstrap) fn carrier_site(&self,owner:&str)->bool {
        self.armies.motors.chassis.deliveries.values().any(|o|o.owner==owner
            && self.funded_site_base(&o.maker).is_some_and(|p|self.model_course(o,p.district_id,TankModel::Carrier,true).is_some()))
    }

    fn lift_ready(&self,id:&str,day:i64)->bool {
        let Some(a)=self.armies.units.get(id) else{return false;};
        let own=&a.government;
        self.can_order_army_march(own,id) && self.army_supplied_by_home(a) && !a.ordnance.rail_supported
            && !self.military_pay_overdue(own) && !self.tow_assigned_today(id,day)
            && !self.medium_assigned_today(id,day) && !self.patrol_assigned_today(id,day)
            && !self.org_registry.allocation.stopped(own,"consumables")
            && !self.org_registry.allocation.stopped(id,"machinery")
            && self.public_works_authorized(own,self.player_directs(own).then_some(self.player.as_str()))
            && self.tank_sorties(id)>0
    }

    fn lift_for(&self,id:&str,goal:MilitaryCell,start:[f64;2],leader:&str,origin:[f64;2],sites:&board::Sites)->Option<Lift> {
        let a=self.armies.units.get(id)?;
        let lead=self.armies.units.get(leader)?;
        let c=a.effective_composition();
        let day=self.clock.current_day();
        if a.destination!=Some(goal) || lead.government!=a.government || !self.lift_ready(id,day)
            || !self.lift_ready(leader,day) || !self.carrier_ready(id) || self.army_enemy(id).is_some()
            || self.army_enemy(leader).is_some() || self.enemy_objective(sites,a,a.cell,None).is_some()
            || self.enemy_objective(sites,lead,lead.cell,None).is_some()
            || ground_distance_metres(start,origin)>5000. || ground_distance_metres(origin,lead.point)<1.
            || !self.armies.units.values().any(|b|b.strength>0 && self.at_war(&a.government,&b.government)
                && self.military_counter_public(b) && ground_distance_metres(lead.point,b.point)<=25_000.) {return None;}
        let end=self.land_march_point(goal).ok()??;
        let gap=ground_distance_metres(a.point,end)-ground_distance_metres(lead.point,end);
        if !(251.0..=5000.0).contains(&gap) {return None;}
        let advance=if lead.point==end {gap.ceil()} else {gap.floor()} as u64;
        let (to,arrived)=march_leg(a.point,end,advance as f64);
        if ground_distance_metres(to,lead.point)>1500. {return None;}
        let hulls=&self.armies.motors.chassis.tanks;
        let car=hulls.values().find(|v|v.crew()==id && v.model()==TankModel::Carrier)?;
        let tank=hulls.values().find(|v|v.crew()==leader && lead_model(v.model()))?;
        let l=Lift{day,job:car.jobs.last()?.day,lead:leader.into(),lead_job:tank.jobs.last()?.day,start,arrived,unloaded:false,
            riders:a.strength-6,infantry:c.infantry,goal,from:a.point,to,advance,leader_start:origin,leader_end:lead.point};
        if !l.fits() || car.available()<l.issues() {return None;}
        // Each intermediate crossing must be uncontested and reversible.
        let (stage,_)=march_leg(a.point,end,(advance-FINAL) as f64);
        let safe=self.world_military_cell_at(stage,goal.size_km)?;
        if self.enemy_objective(sites,a,safe,None).is_some() || self.armies.units.values().any(|b|
            b.strength>0 && same_space(b.cell,safe) && self.at_war(&a.government,&b.government)) {return None;}
        for (from,target) in [(a.point,stage),(stage,a.point)] {
            self.tow_path(&a.government,from,target)?;
        }
        self.validate_concession_entry(&a.government,to).ok()?;
        if !self.administrative_opening.land_segment(stage,to).ok()? {return None;}
        Some(l)
    }

    pub(in crate::formal_bootstrap::army) fn close_lifts(&mut self,marches:&[(String,MilitaryCell,[f64;2])],sites:&board::Sites) {
        let mut used=BTreeSet::new();
        for (id,goal,start) in marches {
            if self.tank_model(id)!=TankModel::Carrier {continue;}
            let Some(l)=marches.iter().filter(|(lead,g,_)|g==goal && lead!=id && !used.contains(lead))
                .find_map(|(lead,_,origin)|self.lift_for(id,*goal,*start,lead,*origin,sites)) else{continue;};
            let Some(cell)=self.world_military_cell_at(l.to,goal.size_km) else{continue;};
            let a=self.armies.units.get_mut(id).unwrap();
            a.leave_post();
            a.point=l.to;
            a.cell=cell;
            if l.arrived {a.destination=None;}
            used.insert(l.lead.clone());
            self.record_tank_use(&l.lead,1);
            self.record_tank_use(id,l.issues());
            self.armies.motors.chassis.tanks.values_mut().find(|v|v.crew()==id).unwrap().lifts.push(l);
        }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::army) fn carried_now(&self,id:&str)->u64 {
        let Some(v)=self.armies.motors.chassis.tanks.values().find(|v|v.crew()==id) else{return 0;};
        let Some(l)=v.lifts.last() else{return 0;};
        let Some(a)=self.armies.units.get(id) else{return 0;};
        if l.unloaded || l.day!=self.clock.current_day() || v.wreck().is_some() || a.point!=l.to || !self.tank_paid(v)
            || a.condition.last_field_day==Some(l.day) || v.jobs.last().is_none_or(|j|j.day!=l.job)
            || !self.armies.motors.chassis.tanks.values().any(|t|t.crew()==l.lead && self.tank_paid(t)
                && t.jobs.last().is_some_and(|j|j.day==l.lead_job)) {return 0;}
        l.aboard().min(a.effective_composition().infantry)
    }

    pub(in crate::formal_bootstrap::army::motor) fn group_passengers(&self,id:&str,wing:&str,goal:MilitaryCell,day:i64)->bool {
        self.carried_now(id)>=6 && self.group_lift_record(id,wing,goal,day)
    }
    pub(in crate::formal_bootstrap::army::motor) fn group_lift_record(&self,id:&str,wing:&str,goal:MilitaryCell,day:i64)->bool {
        self.armies.motors.chassis.tanks.values().find(|v|v.crew()==id).is_some_and(|v|
            v.lifts.iter().any(|l|l.day==day && l.lead==wing && l.goal==goal && l.aboard()>=6 && l.minutes()<=420))
    }

    pub(super) fn validate_armoured_carrier_lifts(&self)->io::Result<()> {
        let hulls=&self.armies.motors.chassis.tanks;
        let bad=||invalid("装甲输送车装载、行程、实耗或先行车不符");
        let mut leaders=BTreeSet::new();
        for v in hulls.values() {
            let mut day=0;
            let mut fills=BTreeMap::<u32,u64>::new();
            for l in &v.lifts {
                let tank=hulls.values().find(|t|t.crew()==l.lead).ok_or_else(bad)?;
                let current=|t:&Vehicle,serial:u32,carrier:bool| {
                    t.jobs.iter().rev().find(|j|i64::from(j.day)<=l.day).is_some_and(|j|j.day==serial
                        && j.kit.as_ref().is_some_and(|k|if carrier {k.target.model==TankModel::Carrier}
                            else {lead_model(k.target.model)}))
                        && t.operations.get(&serial).is_some_and(|&used|used>=l.day)
                        && t.losses.get(&serial).is_none_or(|r|r.day>=l.day)
                };
                if !l.fits() || l.day<=day || l.day>self.clock.current_day() || !strategic(l.goal)
                    || !current(v,l.job,true) || !current(tank,l.lead_job,false)
                    || v.jobs[0].owner!=tank.jobs[0].owner || !leaders.insert((&l.lead,l.day))
                    || [l.start,l.from,l.to,l.leader_start,l.leader_end].iter().any(|p|
                        !(-180.0..=180.0).contains(&p[0]) || !(-90.0..=90.0).contains(&p[1]))
                    || (ground_distance_metres(l.from,l.to)-l.advance as f64).abs()>1.1
                    || ground_distance_metres(l.leader_start,l.start)>5000.
                    || ground_distance_metres(l.leader_start,l.leader_end)<1.
                    || ground_distance_metres(l.to,l.leader_end)>1500. {return Err(bad());}
                *fills.entry(l.job).or_default()+=l.issues();
                day=l.day;
            }
            for (i,o) in v.jobs.iter().enumerate() {
                if o.kit.as_ref().is_none_or(|k|k.target.model!=TankModel::Carrier) {continue;}
                let left=v.losses.get(&o.day).map_or_else(||if i+1==v.jobs.len(){v.available()}else{0},|l|l.unused);
                if Some(fills.get(&o.day).copied().unwrap_or(0))!=LIMIT.checked_sub(left) {return Err(bad());}
            }
        }
        Ok(())
    }
}

impl Vehicle {
    pub(super) fn lift_report(&self)->String {
        self.lifts.last().map_or_else(String::new,|l|format!(" · 第{}日追赶{} · {}人{}批 · 行驶{}米含空返 · 末批步兵{}人",
            l.day,l.lead,l.riders,l.batches(),l.metres(),l.aboard()))
    }
    pub(super) fn lift_adoption(&self,serial:u32,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        for l in self.lifts.iter().filter(|l|l.job==serial) {
            out.used("armoured_personnel_carriers",l.day,self.crew(),l.riders as i64,"人次实载");
        }
    }
}
