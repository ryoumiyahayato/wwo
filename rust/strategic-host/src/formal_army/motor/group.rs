// One station watch, two independently supplied vehicles and one original
// objective. The teams remain on their own payrolls and march orders.
use super::*;
use crate::land_battle::TankModel;

#[cfg(test)]
#[path="group_tests.rs"]
mod tests;

const COLUMN:&str="armoured_formations";
const TEAM:&str="mechanized_combined_arms";

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Group {
    wing:String, serial:String, enemy:String, goal:MilitaryCell,
    start:[f64;2], other:[f64;2], target:[f64;2],
    lift:Option<String>, signer:Option<String>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Breach {
    second:[f64;2], places:u64, combined:bool,
}

fn near(a:[f64;2],b:[f64;2])->bool {ground_distance_metres(a,b)<=1500.}
fn good(p:[f64;2])->bool {(-180.0..=180.).contains(&p[0]) && (-90.0..=90.).contains(&p[1])}
fn ammo(a:&StrategicArmy)->i64{a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0)}
fn spend(a:&mut StrategicArmy,n:i64){
    let stores=&mut a.ordnance.field_stores_milli;
    *stores.get_mut("ammunition").unwrap()-=n;
    if stores["ammunition"]==0{stores.remove("ammunition");}
}
impl Group {
    pub(super) fn names(&self,id:&str)->bool{self.wing==id || self.lift.as_deref()==Some(id)}
    pub(super) fn detail(&self)->String {
        let convoy=self.lift.as_ref().map_or(String::new(),|c|format!("，输送车{c}实抵时配炮增援"));
        format!(" · 会合{}，突击{}原阵地{convoy}，两车各耗一次出勤及弹药，失联仍付值班费",self.wing,self.enemy)
    }
}
impl Breach {
    pub(super) fn detail(&self)->String{format!("已突破{}人掩体",self.places)}
    pub(super) fn combined(&self)->bool{self.combined}
}

impl InitialWorld {
    fn group_authority(&self,id:&str,o:&str,manual:bool)->bool{
        self.armies.units.get(id).is_some_and(|a|a.government==o && self.home_commands_army(a)
            && !self.army_unavailable_for_land(id) && !self.military_refuses_orders(id)
            && !self.org_registry.allocation.stopped(id,"machinery")
            && !self.org_registry.allocation.stopped(id,"ammunition")
            && !self.org_registry.allocation.stopped(o,"ammunition")
            && !self.org_registry.allocation.stopped(o,"consumables")
            && self.army_supplied_by_home(a) && self.player_directs(o)==manual
            && if manual {self.player_commands_government(o) && self.player_commands_army(id)}
                else{!self.player_commands_army(id) && !self.armies.directives.contains_key(id)})
    }

    fn ordered_group_car(&self,id:&str,o:&str,goal:MilitaryCell,day:i64)->bool {
        let manual=self.player_directs(o);
        self.group_authority(id,o,manual) && self.can_order_army_march(o,id)
            && self.armies.units[id].destination==Some(goal) && !self.armies.pending.iter().any(|k|k==id)
            && (manual || self.armies.motors.orders.origins.get(id).is_some_and(|(owner,target)|owner==o && *target==goal))
            && !self.tow_assigned_today(id,day) && !self.medium_assigned_today(id,day)
            && !self.patrol_assigned_today(id,day) && self.tank_sorties(id)>0
    }

    // Research uses an equipped, drillable pair. A third paid hull and
    // an unallocated service gun are required to trial combined action.
    pub(in crate::formal_bootstrap) fn group_record(&self,o:&str,day:i64,combined:bool)->bool{
        self.group_chassis_record(o,day,combined) && self.radios().log.values().flatten()
            .any(|s|s.job.owner==o && s.job.day<=day && s.job.task==Task::Mount && !s.job.scout())
    }
    pub(in crate::formal_bootstrap) fn group_site(&self,o:&str,combined:bool)->bool{
        let day=self.clock.current_day();
        if !self.technology_known_by(o,VEHICLE,day) || combined && !self.technology_known_by(o,COLUMN,day)
            || !self.group_record(o,day,combined){return false;}
        let ready=|id:&str|self.armies.units.get(id).is_some_and(|a|a.government==o && self.home_commands_army(a)
            && !self.army_unavailable_for_land(id) && !self.armies.engaged(id)
            && !self.military_refuses_orders(id) && self.tank_sorties(id)>0);
        self.radios().log.keys().any(|id|{
            let Some(serial)=self.radio_hull(id,day+1) else{return false;};
            if !ready(id) || !self.radios().kit(self,o,id).is_some_and(|k|k.cars.get(&serial).is_some_and(|&n|n>0)){return false;}
            let p=self.armies.units[id].point;
            self.armies.units.iter().any(|(wing,b)|wing!=id && b.government==o
                && ground_distance_metres(p,b.point)<=60_000. && ready(wing)
                && self.group_hull(wing,day+1).is_some()
                && (!combined || b.equipped_personnel().1>0 && self.armies.units.iter().any(|(c,a)|
                    a.government==o && self.tank_model(c)==TankModel::Carrier && ready(c)
                    && a.equipped_personnel().0>=6 && ground_distance_metres(a.point,b.point)<=5000.)))
        })
    }

    fn idle_armour(&self,id:&str,o:&str,goal:MilitaryCell,day:i64)->bool{
        let a=&self.armies.units[id];
        let Some(d)=self.deployed_district(a) else{return false;};
        self.group_authority(id,o,false) && self.army_relief_authority(d)==Some(o)
            && !self.armies.occupation_duties.contains_key(&d)
            && a.condition.post.is_none() && a.condition.engineers.is_none()
            && self.available_for_garrison(id,a,day-1) && self.army_enemy(id).is_none()
            && !self.tow_assigned_today(id,day) && !self.medium_assigned_today(id,day)
            && !self.patrol_assigned_today(id,day) && self.tank_sorties(id)>0
            && self.validate_army_march(o,id,goal).is_ok()
    }

    pub(in crate::formal_bootstrap::army) fn call_armour_reserve(&mut self,id:&str,day:i64){
        let o=self.armies.units[id].government.clone();
        if self.player_directs(&o) || !self.technology_known_by(&o,COLUMN,day)
            || self.military_pay_overdue(&o) || self.radios().permits.contains_key(&o){return;}
        let Some(serial)=self.radio_hull(id,day+1) else{return;};
        let Some(j)=self.station_job(id,day+1,None,Some(serial),true).filter(|j|self.authorized_set(j)) else{return;};
        let Some(q)=self.radio_quote(j,false) else{return;};
        let Some(g)=q.s.job.group else{return;};
        let Some(a)=self.ledger.default_account(&o) else{return;};
        if q.total>a.available || i128::from(q.total)*28>i128::from(self.discretionary_cash(&o))
            -i128::from(self.wages.unpaid_for(a.account_id)){return;}
        for k in std::iter::once(g.wing).chain(g.lift){
            if self.order_army_march(&o,&k,g.goal).is_err(){break;}
            self.govt_march(&k);
        }
    }

    pub(super) fn plan_group(&self,id:&str,day:i64,station:[f64;2],reserves:bool)->Option<Group>{
        let a=self.armies.units.get(id)?;
        let o=&a.government;
        let goal=a.destination?;
        if !self.technology_known_by(o,COLUMN,day-1) || !self.ordered_group_car(id,o,goal,day)
            || self.armies.motors.orders.active.contains_key(o) || self.armies.motors.orders.permits.contains_key(o){return None;}
        let (enemy,e)=self.armies.units.iter().find(|(k,b)|same_space(goal,b.cell)
            && self.at_war(o,&b.government) && b.prepared_teams(day-1)>0 && self.military_counter_public(b)
            && !self.army_unavailable_for_land(k) && !self.armies.engaged(k)
            && ground_distance_metres(station,b.point)<=60_000. && ground_distance_metres(a.point,b.point)<=30_000.)?;
        let second=|k:&str,u:&StrategicArmy|if reserves{
            near(a.point,u.point) && self.deployed_district(a)==self.deployed_district(u)
                && self.idle_armour(k,o,goal,day)
        }else{self.ordered_group_car(k,o,goal,day)};
        self.armies.units.iter().find_map(|(wing,b)|{
            if wing==id || b.government!=*o || ground_distance_metres(e.point,b.point)>30_000.
                || !second(wing,b){return None;}
            let serial=self.group_hull(wing,day)?;
            let lift=if self.technology_known_by(o,TEAM,day-1) && b.equipped_personnel().1>0 && ammo(b)>1 {
                self.armies.units.iter().find(|(c,u)|u.government==*o && self.tank_model(c)==TankModel::Carrier
                    && u.equipped_personnel().0>=6 && ground_distance_metres(b.point,u.point)<=5000.
                    && second(c,u)).map(|(c,_)|c.clone())
            }else{None};
            if reserves && !self.armies.units.iter().any(|(k,u)|k!=id && k!=wing && Some(k)!=lift.as_ref()
                && u.government==*o && u.destination.is_none() && self.home_commands_army(u)
                && !self.army_unavailable_for_land(k) && !self.armies.engaged(k)
                && self.deployed_district(u)==self.deployed_district(b) && u.supplied_infantry(day-1)){return None;}
            Some(Group{wing:wing.clone(),serial,goal,enemy:enemy.clone(),start:a.point,other:b.point,
                target:e.point,lift,signer:self.player_directs(o).then(||self.player.clone())})
        })
    }

    pub(in crate::formal_bootstrap::army) fn assault_orders(&self)->Vec<(String,Vec<String>)>{
        self.radios().log.values().filter_map(|v|{
            let s=v.last()?;
            let j=&s.job;
            let g=j.group.as_ref()?;
            if j.day!=self.clock.current_day() || j.task!=Task::Rally || s.breach.is_some() || !s.clear(self){return None;}
            let mut ids=vec![j.army.clone(),g.wing.clone()];
            ids.extend(g.lift.iter().cloned());
            Some((g.enemy.clone(),ids))
        }).collect()
    }

    fn opening_breach(&self,s:&Shift,marches:&BTreeMap<String,MilitaryCell>,issues:&opening::Issues)->Option<Breach>{
        let j=&s.job;
        let g=j.group.as_ref()?;
        let id=&j.army;
        let o=&j.owner;
        let day=self.clock.current_day();
        if day!=j.day || j.task!=Task::Rally || s.received.is_some()
            || !self.authorized_set(j) || self.radios().kit(self,o,id).is_none()
            || g.signer.as_ref().is_some_and(|p|p!=&self.player)
            || !self.technology_known_by(o,COLUMN,day-1){return None;}
        let a=self.armies.units.get(id)?;
        let b=self.armies.units.get(&g.wing)?;
        let e=self.armies.units.get(&g.enemy)?;
        let site=self.place_coordinates(&j.station)?;
        if a.recruiting_place!=j.station || ground_distance_metres(site,a.point)>j.range()
            || self.supply_controller(a.district)!=Some(o.as_str()) || self.fiscal_district_owner(a.district)!=Some(o.as_str())
            || self.administration().get(a.district)?.contested || !self.local_utility_shift(&j.center,day)
            || !self.at_war(o,&e.government) || g.target!=e.point || !self.military_counter_public(e)
            || !same_space(g.goal,e.cell) || !near(a.point,b.point)
            || self.group_hull(id,day).as_ref()!=j.vehicle.as_ref() || self.group_hull(&g.wing,day)?!=g.serial
            || self.army_specialist_limit(id)?<=a.effective_composition().artillery+a.effective_composition().armor
            || !self.administrative_opening.land_segment(a.point,b.point).ok()?{return None;}
        let c=self.armies.contact.values().find(|c|c.defender.as_ref().is_some_and(|d|
            c.attacker.id==g.enemy || d.id==g.enemy))?;
        let defender=&c.defender.as_ref()?.id;
        let contact=if *defender==g.enemy {&c.attacker.id}else{defender};
        if contact!=id && contact!=&g.wing {return None;}
        let issued=|k:&str,u:&StrategicArmy|issues.assault.get(k)==Some(&g.enemy)
            && u.has_opening_issue(day) && (u.supplied_infantry(day)
                || u.supply==ArmySupply::CutOff && u.condition.shortage_days==1);
        for (k,u,start) in [(id,a,g.start),(&g.wing,b,g.other)]{
            let travel=ground_distance_metres(start,u.point);
            if !self.group_authority(k,o,g.signer.is_some()) || marches.get(k)!=Some(&g.goal)
                || !issued(k,u) || self.army_delivery_delayed(k)
                || u.condition.last_field_day==Some(day) || k!=contact && self.armies.engaged(k)
                || !(1.0..=28_000.).contains(&travel) || !near(u.point,e.point)
                || self.checked_sorties(k,true)==0 || self.tow_assigned_today(k,day) || self.patrol_assigned_today(k,day)
                || !self.administrative_opening.land_segment(u.point,e.point).ok()?{return None;}
        }
        let prepared=e.prepared_teams(day)*6;
        if prepared==0 || !e.has_opening_issue(day) || self.field_defense(&g.enemy,e).sheltered==0{return None;}
        let combined=prepared>12 && b.equipped_personnel().1>0 && ammo(b)>=2
            && self.technology_known_by(o,TEAM,day-1) && g.lift.as_ref().is_some_and(|k|{
                self.group_authority(k,o,g.signer.is_some()) && !self.armies.engaged(k)
                    && self.armies.units.get(k).is_some_and(|u|issued(k,u) && !self.army_delivery_delayed(k)
                        && u.equipped_personnel().0>=6 && near(u.point,b.point) && near(u.point,e.point)
                        && self.administrative_opening.land_segment(u.point,e.point).unwrap_or(false))
                    && self.group_passengers(k,&g.wing,g.goal,day)
            });
        Some(Breach{second:b.point,places:prepared.min(if combined{18}else{12}),combined})
    }

    // Called only once at the day boundary after contact assignment. Both
    // combat engines subsequently read the same remaining field works.
    pub(in crate::formal_bootstrap::army) fn close_groups(&mut self,marches:&BTreeMap<String,MilitaryCell>,issues:&opening::Issues){
        if marches.is_empty(){return;}
        let jobs=self.radios().log.iter().filter_map(|(id,v)|{
            let s=v.last()?;
            (s.job.day==self.clock.current_day() && s.job.task==Task::Rally).then(||id.clone())
        }).collect::<Vec<_>>();
        for id in jobs{
            let s=self.radios().log[&id].last().unwrap();
            let Some(result)=self.opening_breach(s,marches,issues) else{continue;};
            let g=s.job.group.clone().unwrap();
            self.record_breach(&id,g,result);
        }
    }

    fn record_breach(&mut self,id:&str,g:Group,result:Breach){
        let pos=self.armies.units[id].point;
        self.armies.units.get_mut(&g.enemy).unwrap().breach_post(result.places);
        for (k,n) in [(id,1),(g.wing.as_str(),1+i64::from(result.combined))] {
            spend(self.armies.units.get_mut(k).unwrap(),n);
            self.record_tank_use(k,1);
        }
        if result.combined{
            let c=g.lift.as_ref().unwrap();
            spend(self.armies.units.get_mut(c).unwrap(),1);
            self.unload_carrier(c);
        }
        let log=self.armies.motors.orders.radio.log.get_mut(id).unwrap().last_mut().unwrap();
        log.received=Some(pos);
        log.breach=Some(result);
    }

    pub(in crate::formal_bootstrap::army) fn group_spent(&self,id:&str)->(bool,bool){
        let day=self.clock.current_day();
        self.radios().log.values().filter_map(|v|v.last()).find_map(|s|{
            if s.job.day!=day{return None;}
            let r=s.breach.as_ref()?;
            let g=s.job.group.as_ref()?;
            let wing=g.wing==id;
            (s.job.army==id || wing).then_some((true,wing && r.combined))
        }).unwrap_or_default()
    }

    // Only record_breach writes both fields, after charging ammunition and
    // posting a sortie to each car. A paid watch can finish without either.
    fn completed_rally(&self,s:&Shift)->bool{
        let j=&s.job;
        let (Some(p),Some(serial),Some(shot))=(s.received,&j.vehicle,&s.breach) else{return false;};
        let batch=j.batch();
        j.day>0 && j.task==Task::Rally && good(p)
            && self.place_coordinates(&j.station).is_some_and(|site|ground_distance_metres(site,p)<=j.range())
            && self.valid_group(j,Some(shot),Some(p))
            && self.radio_hull_record(&j.army,&j.owner,serial,j.day)
            && s.totals().is_some() && s.clear(self) && self.ledger.has_payment_batch(&batch)
            && s.paid(self,&batch).unwrap_or(false)
    }

    pub(in crate::formal_bootstrap) fn completed_armoured_formations(&self,day:i64)
        ->impl Iterator<Item=(&str,&str,&str,[f64;2],u32)> {
        self.radios().log.iter().filter_map(move |(id,log)|{
            let (today,prior)=log.split_last()?;
            let j=&today.job;
            let wing=&j.group.as_ref()?.wing;
            if j.day!=day || j.army!=*id || !self.completed_rally(today){return None;}
            // One paid radio batch per treasury per day. Never merge
            // different commands, substitute wings, or count a replay twice.
            let mut batches=BTreeSet::from([j.batch()]);
            for s in prior {
                let old=&s.job;
                if old.day<day && old.owner==j.owner && old.army==*id
                    && old.group.as_ref().is_some_and(|g|g.wing==*wing)
                    && self.completed_rally(s){batches.insert(old.batch());}
            }
            let n=u32::try_from(batches.len()).ok()?;
            for army in [id,wing] {
                if self.armies.units.get(army)?.government!=j.owner
                    || !self.group_sorties_posted(army,&j.owner,day,u64::from(n)){return None;}
            }
            Some((j.owner.as_str(),id.as_str(),wing.as_str(),today.received?,n))
        })
    }

    pub(super) fn valid_group(&self,j:&Job,shot:Option<&Breach>,received:Option<[f64;2]>)->bool{
        let Some(g)=&j.group else{return j.task!=Task::Rally && shot.is_none();};
        if j.task!=Task::Rally || j.vehicle.is_none() || j.scout() || g.wing==j.army || g.wing==g.enemy || g.enemy==j.army
            || !strategic(g.goal) || !good(g.start) || !good(g.other) || !good(g.target)
            || !self.armies.units.contains_key(&g.enemy) || !self.armies.units.contains_key(&g.wing)
            || g.lift.as_ref().is_some_and(|c|c==&g.wing || c==&j.army || c==&g.enemy || !self.armies.units.contains_key(c))
            || self.group_hull(&g.wing,j.day).as_ref()!=Some(&g.serial)
            || !self.technology_known_by(&j.owner,COLUMN,j.day-1) || shot.is_some()!=received.is_some(){return false;}
        let Some(r)=shot else{return true;};
        let p=received.unwrap();
        good(r.second) && near(p,r.second) && near(p,g.target) && near(r.second,g.target)
            && (1.0..=28_000.).contains(&ground_distance_metres(p,g.start))
            && (1.0..=28_000.).contains(&ground_distance_metres(r.second,g.other))
            && if r.combined{r.places==18 && self.technology_known_by(&j.owner,TEAM,j.day-1)
                && g.lift.as_ref().is_some_and(|c|self.group_lift_record(c,&g.wing,g.goal,j.day))}
                else{matches!(r.places,6|12)}
    }
}
