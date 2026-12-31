//! A new booking can move its approach into a free later slot. The
//! opposing train and all downstream times retain their booked windows.
use super::*;

#[derive(Clone,Copy,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Meeting {
    pub lead:usize,
    pub opposing:u64,
    pub other_load:u32,
    pub capacity:u32,
    pub conflict_start:i64,
    pub at_junction:i64,
    pub clear:i64,
    pub shifted:bool,
}

impl Operations {
    pub(crate) fn meet_on_rail(&self,plan:&Plan,lead:usize)->Option<Meeting> {
        let a=plan.route.legs.get(lead)?;
        let b=plan.route.legs.get(lead+1)?;
        let at_junction=plan.windows[lead].ends;
        let clear=plan.windows[lead+1].starts;
        if a.mode!=TransportMode::Rail || b.mode!=TransportMode::Rail || a.segment_id==b.segment_id
            || a.to!=b.from || at_junction>=clear {return None;}
        let capacity=b.profile.capacity_units;
        let entering=at_junction.checked_add(i64::from(b.profile.travel_minutes))?;
        self.occupied.get(&b.segment_id)?.iter().find_map(|&(opposing,k)| {
            let r=&self.state.reservations[&opposing];
            let leg=&r.plan.route.legs[k];
            let cross=r.occupied_window(k);
            (r.traffic==Traffic::Trade && r.leg==k && r.status==Status::Moving
                && leg.from==b.to && leg.to==b.from && cross.ends==clear && cross.starts<entering
                && u64::from(plan.load)+u64::from(r.plan.load)>u64::from(capacity))
                .then_some(Meeting{lead,opposing,other_load:r.plan.load,capacity,conflict_start:cross.starts,
                    at_junction,clear,shifted:false})
        })
    }

    pub(crate) fn delay_approach(&self,plan:&mut Plan,m:&mut Meeting)->bool {
        let leg=&plan.route.legs[m.lead];
        let original=plan.windows[m.lead];
        let later=Window{starts:m.clear-(original.ends-original.starts),ends:m.clear};
        if later.starts<=original.starts || plan.windows[m.lead+1].starts!=later.ends
            || !self.fits_current(leg,later,plan.load,Traffic::Trade,plan.heavy.contains_key(&m.lead)) {return false;}
        let fare=plan.fare_centimes();
        plan.windows[m.lead]=later;
        if plan.fare_centimes()>fare || self.validate_plan_profiles(plan,false,None).is_err() {
            plan.windows[m.lead]=original;
            return false;
        }
        m.shifted=true;
        true
    }
}
