//! The naval book owns the paid shifts. Only dated references are needed
//! when restoring research before the naval book is installed.
use super::*;
use super::sections::SUBJECT;

const COUNT:usize=5;
type Return=(u32,usize,usize); // day, section, test shift or matching section

impl InitialWorld {
    fn yard_series(&self,owner:&str,id:&str)->&[Return] {
        self.technology_v2.yard_trials.get(owner).and_then(|m|m.get(id)).map_or(&[],Vec::as_slice)
    }
    fn yard_gap(&self,id:&str)->u32 {
        u32::from(self.technologies()[id].research_days.div_ceil((COUNT-1) as u16))
    }
    fn yard_return_valid(&self,owner:&str,id:&str,(day,i,j):Return,live:bool)->bool {
        let rows=&self.navy.welding.sections;
        let Some(a)=rows.get(i).filter(|s|s.owner==owner) else{return false};
        let day=i64::from(day);
        if id==TOPIC {
            return j>0 && a.work.get(j).is_some_and(|t|t.day==day && t.task==Task::BreakTest
                && a.work[j-1].task==Task::Practice && a.work[j-1].pool==t.pool
                && (!live || a.shift_clear(self,t) && a.shift_clear(self,&a.work[j-1])));
        }
        // Both stores make the same 900 kg DD section. No transport,
        // assembly, or second use of material is implied by comparison.
        id==SUBJECT && a.accepted() && a.work.last().unwrap().day==day
            && rows.get(j).is_some_and(|b|b.owner==owner && a.port!=b.port && a.center!=b.center
                && b.accepted() && (0..=28).contains(&(day-b.work.last().unwrap().day))
                && (!live || a.clear(self) && b.clear(self)))
    }
    fn yard_ready(&self,owner:&str,id:&str,day:i64)->bool {
        let v=self.yard_series(owner,id);
        v.len()<COUNT && v.last().is_none_or(|r|day-i64::from(r.0)>=i64::from(self.yard_gap(id)))
            && self.research_committed_from(owner,id).is_none()
            && !self.technology_known_by(owner,id,day)
            && self.service_observation_allowed(owner,id,day)
            && v.iter().all(|&r|self.yard_return_valid(owner,id,r,true))
    }
    pub(super) fn coupon_eligible(&self,owner:&str,day:i64)->bool {
        self.welding_record(owner,day-1) && self.service_observation_allowed(owner,TOPIC,day)
    }
    pub(super) fn coupon_due(&self,owner:&str,day:i64)->bool {
        self.welding_record(owner,day-1) && self.yard_ready(owner,TOPIC,day)
    }
    pub(super) fn yard_work_allowed(&self,owner:&str,port:&str,day:i64,q:&Offer)->bool {
        let permit=self.navy.welding.permits.get(port).filter(|_|self.player_directs(owner));
        let trial=permit.is_some_and(|(_,at,_)|!self.technology_known_by(owner,TOPIC,*at));
        if self.technology_known_by(owner,TOPIC,day-1) {return !trial;}
        if !matches!(q.task,Task::Practice|Task::BreakTest) || !self.coupon_due(owner,day) {return false;}
        let b=&self.navy.welding;
        // One coupon per signature. A lapse or change of workers needs
        // another signature, even with money left under the shift ceiling.
        q.task==Task::BreakTest || permit.is_none_or(|(_,at,_)|b.open(owner,port)
            .is_none_or(|i|b.sections[i].work.last().is_none_or(|t|t.day<=*at)))
    }
    pub(super) fn observe_yard(&mut self,i:usize,day:i64) {
        let rows=&self.navy.welding.sections;
        let a=&rows[i];
        let owner=&a.owner;
        let id=match a.work.last().unwrap().task {
            Task::BreakTest=>TOPIC,Task::Inspect=>SUBJECT,_=>return,
        };
        if !self.yard_ready(owner,id,day) {return;}
        let Ok(d)=u32::try_from(day) else{return};
        let v=self.yard_series(owner,id);
        let j=if id==TOPIC {a.work.len()-1} else {
            let Some(j)=(0..rows.len()).rev().find(|&j|!v.iter().any(|r|r.1==j || r.2==j)
                && self.yard_return_valid(owner,id,(d,i,j),true)
                && self.service_observation_allowed(owner,id,rows[j].work.last().unwrap().day)) else{return};
            j
        };
        if self.yard_return_valid(owner,id,(d,i,j),true) {
            self.technology_v2.yard_trials.entry(owner.clone()).or_default().entry(id.into()).or_default().push((d,i,j));
        }
    }
    pub(in crate::formal_bootstrap) fn yard_mastered(&self,owner:&str,id:&str,day:i64)->bool {
        matches!(id,TOPIC|SUBJECT) && self.yard_series(owner,id).get(COUNT-1).is_some_and(|r|i64::from(r.0)<=day)
    }
    pub(in crate::formal_bootstrap) fn pending_yard_work(&self,owner:&str,id:&str,day:i64)->bool {
        if !matches!(id,TOPIC|SUBJECT) {return false;}
        let v=self.yard_series(owner,id);
        v.len()+1==COUNT && (0..=i64::from(self.yard_gap(id))+28).contains(&(day-i64::from(v[COUNT-2].0)))
            && v.iter().all(|&r|self.yard_return_valid(owner,id,r,true))
            && if id==TOPIC {self.welding_site(owner)} else {self.section_site(owner)}
    }
    pub(in crate::formal_bootstrap) fn yard_evidence(&self,owner:&str)
        ->Vec<(&'static str,usize,u32,(&'static str,&'static str))> {
        [(TOPIC,"船坞试焊与断口考核"),(SUBJECT,"两厂同型船段验收比对")].into_iter()
            .filter_map(|(id,name)|{let v=self.yard_series(owner,id);Some((id,v.len(),v.last()?.0,(name,"轮")))}).collect()
    }
    pub(super) fn validate_yard_trials(&self)->io::Result<()> {
        for (owner,map) in &self.technology_v2.yard_trials {
            if map.is_empty() {return Err(invalid("船坞实绩缺少项目"));}
            for (id,v) in map {
                let start=self.research_committed_from(owner,id);
                let mut used=BTreeSet::new();
                if !matches!(id.as_str(),TOPIC|SUBJECT) || v.is_empty() || v.len()>COUNT || v.len()==COUNT && start.is_some()
                    || v.windows(2).any(|w|w[1].0.saturating_sub(w[0].0)<self.yard_gap(id))
                    || v.iter().any(|&r|!self.yard_return_valid(owner,id,r,false)
                        || !self.service_observation_allowed(owner,id,i64::from(r.0))
                        || start.is_some_and(|d|d<i64::from(r.0))
                        || id==SUBJECT && (!used.insert(r.1) || !used.insert(r.2)
                            || !self.service_observation_allowed(owner,id,self.navy.welding.sections[r.2].work.last().unwrap().day))) {
                    return Err(invalid("焊接考核、船段对照或研究日期不符"));
                }
            }
        }
        Ok(())
    }
}
