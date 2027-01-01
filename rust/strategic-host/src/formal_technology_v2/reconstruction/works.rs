use super::*;
use super::super::work_orders::Proof;

impl Job{
    pub(in crate::formal_bootstrap::technology_v2) fn observation_site(&self)->(&str,i64,AdminId){
        (&self.owner,self.day,self.hit.d)
    }
    pub(in crate::formal_bootstrap::technology_v2) fn section(&self)->&str{&self.hit.asset}
    pub(in crate::formal_bootstrap::technology_v2) fn different_event(&self,old:&Self)->bool{
        self.hit.battle!=old.hit.battle && self.different_section(old)
    }
    pub(in crate::formal_bootstrap::technology_v2) fn different_section(&self,old:&Self)->bool{
        self.hit.asset!=old.hit.asset
    }
    pub(in crate::formal_bootstrap::technology_v2) fn competing_uses(&self)->bool{
        !self.prioritized && self.candidates.count_ones()>=2 && matches!(self.kind,RAIL|WORKS)
    }
    pub(in crate::formal_bootstrap::technology_v2) fn restored_slot(&self)->bool{
        self.kind==RAIL && self.n>0
    }
    pub(in crate::formal_bootstrap::technology_v2) fn repair_clear(&self,l:&Ledger)->bool{
        let id=self.key();
        !l.disputed(&id) && !l.disputed(&format!("{id}:wage"))
            && self.materials().iter().all(|(g,_)|!l.disputed(&format!("{id}:{g}")))
    }
}

impl InitialWorld{
    pub(super) fn observe_repair_order(&mut self,j:&Job){
        if j.restored_slot(){self.technology_v2.rebuilding.waiting.remove(&j.hit.asset);}
        if j.competing_uses() && self.observe_paid_work(Proof::Recovery(j.clone())) {return;}
        if j.restored_slot() && self.service_observation_allowed(&j.owner,"steam_railway",j.day)
            && self.research_committed_from(&j.owner,"steam_railway").is_none() && j.repair_clear(&self.ledger){
            self.technology_v2.rebuilding.waiting.insert(j.hit.asset.clone(),j.clone());
        }
    }
    pub(in crate::formal_bootstrap) fn observe_repaired_service(&mut self,edge:&str,t:u64,day:i64){
        let Some(j)=self.technology_v2.rebuilding.waiting.get(edge) else{return};
        if !self.recovering_track(&j.hit,&j.owner) || !self.closed_battle(&j.hit)
            || !self.works_steam_delivery(t,edge,j.day,day,true){return;}
        if self.observe_paid_work(Proof::Rail(j.clone(),t,day)){
            self.technology_v2.rebuilding.waiting.remove(edge);
        }
    }
}
