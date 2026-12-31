//! A strengthened ore train can use idle service allowance up to the
//! installed service ceiling. It still consumes every physical tonne slot.
use super::*;

impl Operations {
    pub(crate) fn ore_route(&self,path:&BulkRoute,permit:impl Fn(&str)->Option<(u64,u32)>)->Option<BulkRoute> {
        let mut ceiling=u32::MAX;
        let mut upgraded=BTreeMap::new();
        for (i,leg) in path.route.legs.iter().enumerate() {
            let access=self.network.availability[path.lines[i]];
            if !access.open {return None;}
            let limits=self.directional_limits(&leg.segment_id,&leg.from,leg.profile.capacity_units);
            let mut cap=limits.cargo_limit.min(access.capacity_units);
            if leg.mode==TransportMode::Rail && !leg.prototype_only && access.cause.is_none()
                && access.capacity_units==leg.profile.capacity_units && limits.service_limit>cap {
                if let Some((serial,slots))=permit(&leg.segment_id) {
                    upgraded.insert(i,(serial,cap));
                    cap=cap.saturating_add(slots).min(limits.service_limit).min(access.capacity_units);
                }
            }
            ceiling=ceiling.min(cap);
            if ceiling<=path.ceiling {return None;}
        }
        if upgraded.is_empty() {return None;}
        let mut result=path.clone();
        result.heavy=upgraded;
        result.ceiling=ceiling;
        Some(result)
    }

    pub(super) fn valid_heavy_plan(&self,plan:&Plan)->bool {
        plan.heavy.iter().all(|(&i,&(serial,ordinary))|serial>0 && ordinary>0 && ordinary<plan.load && plan.service_limits
            && plan.route.legs.get(i).is_some_and(|leg|leg.mode==TransportMode::Rail && !leg.prototype_only
                && self.network.segment(&leg.segment_id).is_some()
                && plan.load<=ServiceCapacity::nominal(leg.profile.capacity_units).service_limit))
    }
}

impl ServiceCapacity {
    // Disallow overlapping same-direction cargo when exceeding the normal
    // load. Otherwise a new train could prevent an old booking from starting.
    pub(super) fn admit_ore(&mut self,load:u32) {
        self.cargo_limit=self.cargo_limit.max(load.min(self.service_limit));
    }
}
