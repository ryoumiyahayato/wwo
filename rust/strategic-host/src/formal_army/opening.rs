// A roll is local to this march. It cannot restore supply, mint a ration or
// persist as a voucher. Only an existing shelter may survive until first fire.
use super::*;

#[derive(Default)]
pub(super) struct Roll {
    groups:Vec<(String,Vec<String>)>,
    rear:BTreeMap<String,[f64;2]>,
}
impl Roll {
    pub(super) fn last_leg(&mut self,id:&str,point:[f64;2]) {
        if let Some(rear)=self.rear.get_mut(id) {*rear=point;}
    }
}

#[derive(Default)]
pub(super) struct Issues {
    pub(super) assault:BTreeMap<String,String>,
    pub(super) posts:BTreeMap<String,field_defense::Post>,
}

impl StrategicArmy {
    // Rations have already been consumed. Inspect only the remainder of
    // today's real issue, before loss of the line and again at engagement.
    pub(super) fn has_opening_issue(&self,day:i64)->bool{
        let o=&self.ordnance;
        o.mobilized && !o.peacetime && o.last_day==Some(day) && o.valid(day)
            && o.equipment_bp==10_000 && o.maintenance_bp==10_000 && o.ammunition_bp==10_000
            && o.rations.as_ref().is_some_and(|r|r.linked && r.required_milli>0
                && r.personnel>=self.strength && r.shortfall_milli()==0)
            && self.strength>0 && self.morale>0 && self.condition.organization_bp>=5000
            && self.condition.last_field_day!=Some(day)
            // current_army_demand uses the marching scale until contact.
            // Require this scale in full and every actually invoiced unit.
            && self.daily_military_demand(false).into_iter().all(|(k,n)|
                !matches!(k.as_str(),"ammunition"|"coal"|"crude_petroleum")
                || o.field_stores_milli.get(&k).is_some_and(|&v|v>=n &&
                    o.last_demand_milli.get(&k).is_some_and(|&d|d>=n && v>=d)))
    }
}

impl InitialWorld {
    pub(super) fn opening_roll(&self,sites:&board::Sites)->Roll{
        let groups=self.assault_orders();
        let mut rear=BTreeMap::new();
        let day=self.clock.current_day();
        for (enemy,column) in &groups {
            for id in std::iter::once(enemy).chain(column) {
                let Some(a)=self.armies.units.get(id) else{continue;};
                if !self.armies.engaged(id) && !self.armies.pending.contains(id)
                    && self.home_commands_army(a) && self.army_supplied_by_home(a)
                    && !self.military_refuses_orders(id) && !self.army_unavailable_for_land(id)
                    && a.supplied_infantry(day) && a.has_opening_issue(day)
                    && self.army_enemy(id).is_none() && sites.army_supplied(self,a) {
                    rear.insert(id.clone(),a.point);
                }
            }
        }
        Roll{groups,rear}
    }

    pub(super) fn opening_issues(&self,sites:&board::Sites,roll:Roll)->Issues {
        let mut out=Issues::default();
        for (enemy,column) in roll.groups {
            let Some(&original)=roll.rear.get(&enemy) else{continue;};
            let e=&self.armies.units[&enemy];
            if e.point!=original || e.destination.is_some(){continue;}
            let Some(post)=e.condition.post.clone() else{continue;};
            let mut arrivals=BTreeSet::new();
            for id in column {
                let Some(&rear)=roll.rear.get(&id) else{continue;};
                let a=&self.armies.units[&id];
                if !self.at_war(&a.government,&e.government)
                    || ground_distance_metres(a.point,e.point)>1500.
                    || !a.has_opening_issue(self.clock.current_day()){continue;}
                if !sites.army_supplied(self,a) {
                    // Trace to the last physical halt. Crossing an entire
                    // unsupplied district cannot be charged to this contact.
                    if !same_space(a.cell,e.cell) || a.point==rear
                        || ground_distance_metres(rear,a.point)>MARCH_LEG_METRES as f64+1. {continue;}
                    let mut previous=a.clone();
                    previous.point=rear;
                    if !sites.army_supplied(self,&previous){continue;}
                }
                arrivals.insert(id);
            }
            if arrivals.len()<2 || !sites.trace_army_supply(self,e,|id|arrivals.contains(id)){continue;}
            for id in arrivals{out.assault.insert(id,enemy.clone());}
            out.posts.insert(enemy,post);
        }
        out
    }
}
