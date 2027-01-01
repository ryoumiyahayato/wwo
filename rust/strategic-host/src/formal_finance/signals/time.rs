//! Clock comparison uses only opposing paid arrivals at the same junction.
//! It installs no clocks and does not change a booked arrival or signal.
use super::*;
const SUBJECT:&str="rail_standard_time";
const SAMPLES:usize=5;

impl InitialWorld{
    fn clock_gap(&self)->i64{
        i64::from(self.technologies()[SUBJECT].research_days.div_ceil((SAMPLES-1) as u16))
    }

    fn clock_prerequisites(&self,owner:&str,day:i64)->bool{
        let row=&self.technologies()[SUBJECT];
        day>0 && crate::calendar::date_at_day(day-1).0>=i64::from(row.available_from)
            && self.retained_prerequisites(owner,row,day-1)
    }

    pub(super) fn compare_arrivals(&mut self,x:Crossing){
        let Some(day)=x.day() else{return};
        let owner=x.owner();
        if !self.clock_prerequisites(owner,day) || self.technology_known_by(owner,SUBJECT,day)
            || self.research_committed_from(owner,SUBJECT).is_some() || !self.valid_crossing(&x)
            || !x.clear(&self.ledger) || x.traffic.shifted || x.wait()<=0{return;}
        let records=&self.technology_v2.rail.signals.times;
        if records.get(owner).and_then(|m|m.get(&x.station)).is_some_and(|v|
            v.len()>=SAMPLES || v.last().is_some_and(|s|day-s.day().unwrap()<self.clock_gap())
            || v.iter().any(|s|!s.clear(&self.ledger))){return;}
        let pair=[x.approach.reservation,x.opposing.reservation];
        if records.values().flat_map(|m|m.values().flatten()).any(|s|
            pair.contains(&s.approach.reservation) || pair.contains(&s.opposing.reservation)){return;}
        self.technology_v2.rail.signals.times.entry(owner.into()).or_default()
            .entry(x.station.clone()).or_default().push(x);
    }

    pub(in crate::formal_bootstrap) fn learned_station_time(&self,owner:&str,id:&str,day:i64)->bool{
        id==SUBJECT && self.technology_v2.rail.signals.times.get(owner).is_some_and(|m|
            m.values().any(|v|v.len()==SAMPLES && v[SAMPLES-1].day().is_some_and(|d|d<=day)))
    }

    pub(in crate::formal_bootstrap) fn pending_station_time(&self,owner:&str,id:&str,day:i64)->bool{
        id==SUBJECT && self.technology_v2.rail.signals.times.get(owner).is_some_and(|m|
            m.values().any(|v|v.len()==SAMPLES-1 && v[SAMPLES-2].day().is_some_and(|d|
                (0..=self.clock_gap()+28).contains(&(day-d))) && v.iter().all(|s|s.clear(&self.ledger))))
    }

    pub(in crate::formal_bootstrap) fn station_time_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let v=self.technology_v2.rail.signals.times.get(owner)?.values()
            .max_by_key(|v|(v.len(),v.last().and_then(Crossing::day)))?;
        Some((SUBJECT,v.len(),v.last()?.day()? as u32,("同站双向实到与避让时刻对照","次")))
    }

    pub(super) fn valid_station_times(&self)->bool{
        let mut tickets=std::collections::BTreeSet::new();
        for (owner,sites) in &self.technology_v2.rail.signals.times{
            if sites.is_empty() || sites.values().filter(|v|v.len()==SAMPLES).count()>1{return false;}
            let paid=self.research_committed_from(owner,SUBJECT);
            for (key,v) in sites{
                if v.is_empty() || v.len()>SAMPLES || v.len()==SAMPLES && paid.is_some(){return false;}
                for (i,x) in v.iter().enumerate(){
                    let Some(day)=x.day() else{return false};
                    if x.owner()!=owner || &x.station!=key || x.traffic.shifted || x.wait()<=0
                        || !tickets.insert(x.approach.reservation) || !tickets.insert(x.opposing.reservation)
                        || paid.is_some_and(|d|d<day) || !self.clock_prerequisites(owner,day)
                        || self.technology_known_by(owner,SUBJECT,day-1)
                        || i>0 && day-v[i-1].day().unwrap()<self.clock_gap(){return false;}
                }
            }
        }
        true
    }
}
