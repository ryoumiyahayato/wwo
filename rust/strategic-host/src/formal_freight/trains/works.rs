//! A line repair can be compared with a subsequent loaded steam
//! movement. The ordinary freight and train books retain both tickets.
use super::*;

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn works_steam_delivery(&self,t:u64,edge:&str,repair:i64,day:i64,live:bool)->bool{
        let Some(r)=self.freight.trains.runs.get(&t) else{return false};
        let Some(e)=self.freight.trains.engines.get(&r.owner) else{return false};
        let Some(back)=&r.back else{return false};
        let Some(lot)=self.freight.lots.get(&r.lot) else{return false};
        let [leg]=lot.dispatches.as_slice() else{return false};
        if r.edge!=edge || r.day<=repair || !(1..=28).contains(&(day-repair)) || r.day>day
            || r.done.is_none_or(|m|m/DAY!=day) || !e.steam || r.diesel.is_some()
            || r.water_before<r.water() || r.coal<=0 || leg.reservation_id!=t
            || leg.refund_centimes!=0 || leg.lost_milli>=lot.purchase_quantity()
            || leg.landed.as_deref()!=Some(leg.to.as_str()) || !lot.spot_contract(&self.ledger)
            || !self.technology_known_by(&r.owner,"steam_railway",r.day-1){return false;}
        !live || !r.ids(t).iter().any(|k|self.ledger.disputed(k))
            && !BUILD.iter().any(|(g,_)|self.ledger.disputed(&format!("{}:{g}",e.id())))
            && !self.ledger.disputed(&format!("purchase:{}",lot.purchase_reference()))
            && !self.ledger.disputed(&format!("transport:fare:{t}"))
            && !self.ledger.disputed(&format!("transport:fare:{}",back.ticket))
            && !self.ledger.disputed(&format!("transport:carrier:{t}"))
    }
    pub(super) fn compare_steam_repair(&mut self,t:u64,now:i64){
        let Some(r)=self.freight.trains.runs.get(&t) else{return};
        if r.diesel.is_some(){return;}
        let edge=r.edge.clone();
        self.observe_repaired_service(&edge,t,now/DAY);
    }
}
