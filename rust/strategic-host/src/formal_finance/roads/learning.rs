//! Dated references to actual construction or maintenance payroll. Restoring
//! a study can read the dates before finance installs the corresponding bills.
use super::*;
const INVENTORY:&str="road_inventory";
const SUBJECTS:[&str;3]=[INVENTORY,LINK,PAVE];
const COUNT:usize=5;
type Sample=(u32,String,bool); // day, P77 alignment, maintenance

impl InitialWorld {
    fn road_samples(&self,gov:&str,id:&str)->&[Sample] {
        self.technology_v2.road_samples.get(gov).and_then(|m|m.get(id)).map_or(&[],Vec::as_slice)
    }
    fn road_gap(&self,id:&str)->u32 {
        u32::from(self.technologies()[id].research_days.div_ceil((COUNT-1) as u16))
    }
    fn road_sample_district(&self,gov:&str,id:&str,r:&Sample,live:bool)->Option<AdminId> {
        let (d,key,service)=r;
        let day=i64::from(*d);
        let site=self.road_sites().get(key)?;
        let b=&self.finance.roads;
        let grade=if id==PAVE {2} else {1};
        let w=b.contracts.get(key)?.get(usize::from(grade-1))?;
        if w.owner!=gov || live && (self.road_owner(site)!=Some(gov) || !w.clean(&self.ledger,key)) {return None;}
        let accepted=w.finished(site) && w.shifts.last()?.day<=day;
        if *service {
            if !accepted {return None;}
            let at=b.maintenance.observed_at(gov,key,grade,day,live.then_some(&self.ledger))?;
            return site.districts.get(at).copied();
        }
        if id==PAVE || id==LINK && !accepted || w.shifts.binary_search_by_key(&day,|s|s.day).is_err(){return None;}
        Some(site.districts[w.at])
    }
    fn wet_at(&self,r:&Sample)->bool {
        self.road_sites()[&r.1].ends.iter().any(|p|self.transport.network().node_coordinates(p)
            .is_some_and(|point|crate::l0_seasons::wet_road_month(point,i64::from(r.0))))
    }
    fn road_comparison(&self,gov:&str,id:&str,prior:&[Sample],next:&Sample,live:bool)->bool {
        let Some(d)=self.road_sample_district(gov,id,next,live) else{return false};
        let day=i64::from(next.0);
        if prior.last().is_some_and(|r|next.0.saturating_sub(r.0)<self.road_gap(id))
            || !self.service_observation_allowed(gov,id,day) {return false;}
        let current=&self.road_sites()[&next.1];
        if id==LINK {
            // Compare paid junctions. A return journey on the same road
            // cannot be its own second survey.
            if !self.finance.roads.contracts.iter().any(|(k,rows)|self.road_sites().get(k).is_some_and(|other|
                current.linkable(other) && rows.first().is_some_and(|w|w.owner==gov && w.finished(other)
                    && w.shifts.last().is_some_and(|s|s.day<=day) && (!live || self.road_owner(other)==Some(gov)
                        && self.road_operating(other) && w.clean(&self.ledger,k))))) {return false;}
        }
        let Some(first)=prior.first() else{
            if id!=PAVE {return true;}
            // Only choose a baseline on a road where the operations
            // climate has a contrasting month. This is not a second bill.
            let wet=self.wet_at(next);
            let (y,m,dom)=crate::calendar::date_at_day(day);
            let mut month_start=day+1-i64::from(dom);
            for delta in 0..11 {
                let month=m-1+delta;
                month_start+=i64::from(crate::calendar::month_length(y as i32+(month/12) as i32,1+month%12));
                if current.ends.iter().any(|p|self.transport.network().node_coordinates(p)
                    .is_some_and(|point|crate::l0_seasons::wet_road_month(point,month_start)))!=wet {return true;}
            }
            return false;
        };
        // The two seasonal observations use exactly the same unpaved
        // trunk road, month of service and the operations climate model.
        if id==PAVE && prior.len()==1 {
            return first.1==next.1 && self.wet_at(first)!=self.wet_at(next);
        }
        if prior.len()==(if id==PAVE {2} else {1}) {
            if first.1==next.1 || self.road_sample_district(gov,id,first,live).is_none_or(|a|a==d) {return false;}
            if id==LINK && !current.linkable(&self.road_sites()[&first.1]) {return false;}
        }
        if id==INVENTORY && prior.len()==COUNT-1 {
            return prior.iter().chain([next]).any(|r|{
                let w=&self.finance.roads.contracts[&r.1][0];
                r.2 || w.finished(&self.road_sites()[&r.1]) && w.shifts.last().is_some_and(|s|s.day==i64::from(r.0))
            });
        }
        true
    }
    pub(super) fn observe_road(&mut self,gov:&str,key:&str,day:i64,service:bool) {
        let Ok(d)=u32::try_from(day) else{return};
        let r=(d,key.to_owned(),service);
        for id in SUBJECTS {
            let v=self.road_samples(gov,id);
            if v.len()>=COUNT || self.research_committed_from(gov,id).is_some()
                || self.technology_known_by(gov,id,day) || !self.road_comparison(gov,id,v,&r,true)
                || v.iter().any(|old|self.road_sample_district(gov,id,old,true).is_none()) {continue;}
            self.technology_v2.road_samples.entry(gov.into()).or_default().entry(id.into()).or_default().push(r);
            break;
        }
    }
    pub(in crate::formal_bootstrap) fn road_mastered(&self,gov:&str,id:&str,day:i64)->bool {
        SUBJECTS.contains(&id) && self.road_samples(gov,id).get(COUNT-1).is_some_and(|r|i64::from(r.0)<=day)
    }
    pub(in crate::formal_bootstrap) fn pending_road_learning(&self,gov:&str,id:&str,day:i64)->bool {
        if !SUBJECTS.contains(&id){return false;}
        let v=self.road_samples(gov,id);
        v.len()==COUNT-1 && (0..=i64::from(self.road_gap(id))+28).contains(&(day-i64::from(v[COUNT-2].0)))
            && v.iter().all(|r|self.road_sample_district(gov,id,r,true).is_some())
    }
    pub(in crate::formal_bootstrap) fn road_evidence(&self,gov:&str)->Vec<(&'static str,usize,u32,(&'static str,&'static str))> {
        [(INVENTORY,"异区道路工班和验收"),(LINK,"共站跨区道路比对"),(PAVE,"同线干湿月与异区养护")].into_iter()
            .filter_map(|(id,n)|{let v=self.road_samples(gov,id);Some((id,v.len(),v.last()?.0,(n,"班")))}).collect()
    }
    pub(in crate::formal_bootstrap::finance) fn validate_road_learning(&self)->io::Result<()> {
        let bad=||invalid("道路实绩、不同工区、月份或实付研究时间不符");
        for (gov,topics) in &self.technology_v2.road_samples {
            if topics.is_empty(){return Err(bad());}
            let mut used=BTreeSet::new();
            for (id,v) in topics {
                if !SUBJECTS.contains(&id.as_str()) || v.is_empty() || v.len()>COUNT {return Err(bad());}
                let start=self.research_committed_from(gov,id);
                if v.len()==COUNT && start.is_some() {return Err(bad());}
                for (i,r) in v.iter().enumerate() {
                    if !used.insert(r) || start.is_some_and(|d|d<i64::from(r.0))
                        || !self.road_comparison(gov,id,&v[..i],r,false) {return Err(bad());}
                }
            }
        }
        Ok(())
    }
}
