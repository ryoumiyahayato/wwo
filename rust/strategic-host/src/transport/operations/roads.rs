// Accepted works only. The public works book independently verifies the
// corridor, title, settlement and technology against each receipt at load.
use super::*;
use crate::transport::{NodeKind,SegmentProfile,TransportSegment};

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Road {
    source:String,from:String,to:String,metres:u32,grade:u8,receipt:String,day:i64,
    first_booking:u64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    bridge:Option<(String,u32)>,
}

impl Road {
    fn id(&self)->String {format!("paid-road:{}",self.source)}
    fn profile(&self,wet:bool)->SegmentProfile {
        // Scenario scheduling limits. These are shared line slots, never
        // a bridge load rating. The truck still has its own payload limit.
        let (speed,capacity,risk)=match self.grade {
            1=>(if wet {6}else{8},16,3),
            2=>(if wet {9}else{12},24,2),
            _=>(15,32,1),
        };
        SegmentProfile {travel_minutes:(60*self.metres).div_ceil(speed*1000),
            capacity_units:capacity,cost_units:1+(3*self.metres).div_ceil(5000),risk_points:risk}
    }
    fn current(&self,net:&TransportNetwork,day:i64)->SegmentProfile {
        let wet=self.grade<3 && [&self.from,&self.to].into_iter().any(|id|
            net.node_coordinates(id).is_some_and(|p|crate::l0_seasons::wet_road_month(p,day)));
        self.profile(wet)
    }
    fn install(&self,net:&mut TransportNetwork,prior:&[Self],now:i64,next:u64)
        ->io::Result<Option<(usize,usize,usize)>> {
        let bad=||invalid("公路验收单与实际端点、路等或施工顺序不符");
        let endpoint=|id:&str|net.node_ids.get(id).copied()
            .filter(|&i|net.nodes[i].kind==NodeKind::City
                && net.node_coordinates(id).is_some()).ok_or_else(bad);
        let (a,b)=(endpoint(&self.from)?,endpoint(&self.to)?);
        if a==b || self.source.trim().is_empty() || self.receipt.trim().is_empty()
            || !(1..=1_000_000).contains(&self.metres) || !(1..=3).contains(&self.grade)
            || !(0..=now/MINUTES_PER_DAY).contains(&self.day) || !(1..=next).contains(&self.first_booking)
            || prior.last().is_some_and(|r|r.day>self.day || r.first_booking>self.first_booking)
            || prior.iter().any(|r|r.receipt==self.receipt) {return Err(bad());}
        let id=self.id();
        let profile=self.current(net,now/MINUTES_PER_DAY);
        if let Some(old)=prior.iter().rev().find(|r|r.source==self.source) {
            if self.bridge.is_some() || old.from!=self.from || old.to!=self.to || old.metres!=self.metres || old.grade+1!=self.grade
                || old.day>=self.day {return Err(bad());}
            let i=*net.segment_ids.get(&id).ok_or_else(bad)?;
            let access=&mut net.availability[i];
            let e=&mut net.segments[i];
            if access.capacity_units==e.profile.capacity_units {access.capacity_units=profile.capacity_units;}
            e.profile=profile;
            return Ok(None);
        }
        if self.grade>2 || net.segment_ids.contains_key(&id) || prior.iter().any(|r|
            r.from==self.from && r.to==self.to || r.from==self.to && r.to==self.from) {return Err(bad());}
        // Append in acceptance order, preserving every prior segment index.
        if let Some((bridge,kg))=&self.bridge {
            if self.grade!=1 || bridge!=&format!("road-bridge:{}:1",self.source)
                || !matches!(*kg,10_000|30_000) {return Err(bad());}
            net.bridge_limits.insert(id.clone(),*kg);
        }
        let i=net.segments.len();
        net.segment_ids.insert(id.clone(),i);
        net.segments.push(TransportSegment{id,from:self.from.clone(),to:self.to.clone(),
            mode:TransportMode::Road,bidirectional:true,profile,prototype_only:false});
        net.outgoing[a].push(crate::transport::Arc{segment:i,to:b});
        net.outgoing[b].push(crate::transport::Arc{segment:i,to:a});
        net.availability.push(SegmentAvailability{open:true,capacity_units:profile.capacity_units,cause:None});
        net.freight_slots.push(0);
        Ok(Some((a,b,i)))
    }
}

impl Operations {
    pub(crate) fn open_paid_road(&mut self,source:&str,from:&str,to:&str,metres:u32,grade:u8,receipt:&str,day:i64)
        ->io::Result<()> {
        self.install_road(source,from,to,metres,grade,receipt,day,None)
    }
    pub(crate) fn open_bridge_road(&mut self,source:&str,from:&str,to:&str,metres:u32,grade:u8,receipt:&str,day:i64,
        bridge:&str,limit_kg:u32)->io::Result<()> {
        self.install_road(source,from,to,metres,grade,receipt,day,Some((bridge.into(),limit_kg)))
    }
    pub(crate) fn paid_bridges(&self)->impl Iterator<Item=(&str,&str,u32)> {
        self.state.roads.iter().filter_map(|r|r.bridge.as_ref().map(|(id,kg)|(r.source.as_str(),id.as_str(),*kg)))
    }
    fn install_road(&mut self,source:&str,from:&str,to:&str,metres:u32,grade:u8,receipt:&str,day:i64,
        bridge:Option<(String,u32)>)->io::Result<()> {
        if self.now/MINUTES_PER_DAY!=day {return Err(invalid("公路须在工程验收当日投运"));}
        let road=Road{source:source.into(),from:from.into(),to:to.into(),metres,grade,receipt:receipt.into(),day,
            first_booking:self.state.next_id,bridge};
        if let Some((a,b,i))=road.install(&mut self.network,&self.state.roads,self.now,self.state.next_id)? {
            self.incoming[a].push((b,i));
            self.incoming[b].push((a,i));
            self.calendars.push(CapacityCalendar::default());
            self.aboard.push([0;4]);
        }else if let Some(access)=self.state.restrictions.get(&road.id()) {
            let i=self.network.segment_ids[&road.id()];
            self.network.availability[i]=*access;
        }
        let id=road.id();
        self.state.roads.push(road);
        if self.worn_slots(&id)>0 {self.sync_wear(&id);}
        self.road_changed();
        Ok(())
    }

    pub(crate) fn paid_roads(&self)->impl Iterator<Item=(&str,&str,&str,u32,u8,&str,i64)> {
        self.state.roads.iter().map(|r|(r.source.as_str(),r.from.as_str(),r.to.as_str(),r.metres,r.grade,r.receipt.as_str(),r.day))
    }

    pub(crate) fn road_metres(&self,edge:&str)->Option<i64> {
        let source=edge.strip_prefix("paid-road:")?;
        self.state.roads.iter().find(|r|r.source==source).map(|r|i64::from(r.metres))
    }

    // The dispatch and its two bookings are made at the daily opening.
    // Keep the paid timetable checkable even after completed tickets retire.
    pub(crate) fn road_shift_minutes(&self,edge:&str,ticket:u64,day:i64)->Option<i64> {
        let source=edge.strip_prefix("paid-road:")?;
        let r=self.state.roads.iter().rev().find(|r|r.source==source && r.first_booking<=ticket)?;
        (r.day<=day && ticket<self.state.next_id).then(||i64::from(r.current(&self.network,day).travel_minutes))
    }

    fn road_changed(&mut self) {
        self.network.availability_revision=self.network.availability_revision.wrapping_add(1);
        self.network.cache.clear();
        self.fleet_limits.clear();
        self.invalidate_freight_access();
        self.freight_rates.get_mut().unwrap().clear();
        self.freight_booking_revision=self.freight_booking_revision.wrapping_add(1);
    }

    pub(super) fn road_month(&mut self,day:i64) {
        if self.state.roads.is_empty() || crate::calendar::date_at_day(day).1==crate::calendar::date_at_day(self.now/MINUTES_PER_DAY).1 {return;}
        let mut changed=false;
        let mut seen=BTreeSet::new();
        for road in self.state.roads.iter().rev() {
            if !seen.insert(&road.source) || road.grade==3 {continue;}
            let p=road.current(&self.network,day);
            let i=self.network.segment_ids[&road.id()];
            if self.network.segments[i].profile!=p {
                self.network.segments[i].profile=p;
                changed=true;
            }
        }
        if changed {self.road_changed();}
    }

    pub(super) fn old_road_profile(&self,leg:&RouteLeg)->bool {
        let Some(source)=leg.segment_id.strip_prefix("paid-road:") else{return false};
        !leg.prototype_only && leg.mode==TransportMode::Road && self.state.roads.iter().any(|r|
            r.source==source && (r.profile(false)==leg.profile || r.profile(true)==leg.profile))
    }

    pub(super) fn valid_road_booking(&self,id:u64,r:&Reservation)->bool {
        let mut found=false;
        for leg in &r.plan.route.legs {
            let Some(source)=leg.segment_id.strip_prefix("paid-road:") else{continue};
            let Some(minute)=r.road_booked else{return false};
            let Some(work)=self.state.roads.iter().rev().find(|w|w.source==source && w.first_booking<=id) else{return false};
            if minute<work.day*MINUTES_PER_DAY || minute>self.now || minute>r.plan.departure
                || leg.profile!=work.current(&self.network,minute/MINUTES_PER_DAY) {return false;}
            found=true;
        }
        found==r.road_booked.is_some()
    }
}

pub(super) fn restore(net:&mut TransportNetwork,state:&OperationsState,now:i64)->io::Result<()> {
    for (i,road) in state.roads.iter().enumerate() {
        road.install(net,&state.roads[..i],now,state.next_id)?;
    }
    Ok(())
}
