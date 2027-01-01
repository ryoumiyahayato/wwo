// Freight only. The counters advance on the transition out of Moving, once
// per completed leg. Physical wear affects new quotes. Existing contracts
// retain their booked capacity unless a separate access restriction applies.
use super::*;

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wear {
    // One crew shift per 1,000 loaded slot-km on earth, 1,500 on
    // connected trunk roads and 3,000 on pavement (game rates).
    units:u64,
    serviced:u64,
    since:Option<i64>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    heavy:Option<(i64,u64)>,
}
const SHIFT:u64=3_000_000;
impl Wear {
    fn due(&self)->u64 {(self.units/SHIFT).saturating_sub(self.serviced)}
}
impl Operations {
    pub(crate) fn road_work(&self)->impl Iterator<Item=(&str,u64,i64)> {
        self.state.wear.iter().filter_map(|(id,w)|Some((id.as_str(),w.due(),w.since?)))
    }
    pub(crate) fn road_service_record(&self,edge:&str)->u64 {
        self.state.wear.get(edge).map_or(0,|w|w.serviced)
    }
    pub(crate) fn road_work_open(&self,edge:&str)->bool {
        !self.state.closed.contains(edge) && self.state.restrictions.get(edge)
            .is_none_or(|a|a.open && a.cause.is_none() && a.capacity_units>0)
            && self.state.wear.get(edge).is_some_and(|w|w.due()>0)
    }
    pub(crate) fn heavy_road_at(&self,station:&str,day:i64)->bool {
        self.paid_roads().any(|(source,a,b,_,_,_,_)|(a==station || b==station)
            && self.state.wear.get(&format!("paid-road:{source}")).and_then(|w|w.heavy)
                .is_some_and(|(d,_)|(0..=28).contains(&(day-d))))
    }
    pub(super) fn road_load(&mut self,edge:&str,slots:u32,day:i64,kg:Option<u64>) {
        let Some(source)=edge.strip_prefix("paid-road:") else{return};
        let Some((_,_,_,metres,grade,_,_))=self.paid_roads().filter(|r|r.0==source).last() else{return};
        let cost=u64::from(metres)*u64::from(slots)*u64::from(4-grade);
        let w=self.state.wear.entry(edge.into()).or_default();
        let before=w.due();
        if let Some(gross)=kg.filter(|n|(10_001..=30_000).contains(n)) {w.heavy=Some((day,gross));}
        w.units=w.units.saturating_add(cost);
        if w.due()>before {
            w.since.get_or_insert(day);
            self.sync_wear(edge);
        }
    }
    pub(crate) fn repair_surface(&mut self,edge:&str) {
        let w=self.state.wear.get_mut(edge).expect("scheduled road crew");
        assert!(w.due()>0);
        w.serviced+=1;
        if w.due()==0 {w.since=None;}
        self.sync_wear(edge);
    }
    pub(super) fn worn_slots(&self,edge:&str)->u32 {
        self.state.wear.get(edge).map_or(0,|w|w.due().min(u64::from(u32::MAX)) as u32)
    }
    pub(super) fn sync_wear(&mut self,edge:&str) {
        let nominal=self.network.segment(edge).unwrap().profile.capacity_units;
        let base=self.state.restrictions.get(edge).copied().unwrap_or(SegmentAvailability{
            open:!self.state.closed.contains(edge),capacity_units:nominal,cause:None});
        let actual=Self::rail_overlay(base,nominal,self.worn_slots(edge));
        self.network.apply_availability(edge,actual).expect("road repair within installed slots");
        self.invalidate_freight_access();
        self.freight_rates.get_mut().unwrap().clear();
    }
    pub(super) fn restore_wear(&mut self)->io::Result<()> {
        for edge in self.state.wear.keys().cloned().collect::<Vec<_>>() {
            let w=&self.state.wear[&edge];
            let first=self.paid_roads().find(|r|edge.strip_prefix("paid-road:")==Some(r.0)).map(|r|r.6);
            if first.is_none() || w.units==0 || w.serviced>w.units/SHIFT || (w.due()>0)!=w.since.is_some()
                || w.heavy.is_some_and(|(d,n)|d<first.unwrap() || d>self.now/MINUTES_PER_DAY
                    || !(10_001..=30_000).contains(&n) || !self.vehicle_fits(&edge,n as u32))
                || w.since.is_some_and(|d|d<first.unwrap() || d>self.now/MINUTES_PER_DAY) {
                return Err(invalid("道路养护与已通车工程不符"));
            }
            self.sync_wear(&edge);
        }
        Ok(())
    }
}
