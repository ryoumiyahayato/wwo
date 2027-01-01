//! A sampling mark on a paid lorry's share of the common arrival.
//! Marking never changes quantity, unloading order, pay or dock-hours.
use super::*;

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Share {
    due:i64, good:String, loaded:i64, remaining:f64, landed:f64,
}

impl Share {
    pub(super) fn reduce(&mut self,due:i64,good:&str,fraction:f64,unload:bool) {
        if self.due!=due || self.good!=good {return;}
        let left=self.remaining*fraction;
        if unload {self.landed+=self.remaining-left;}
        self.remaining=left;
    }
}

impl Book {
    pub(crate) fn mark_truck_lot(&mut self,id:String,due:i64,good:String,loaded:i64) {
        self.truck_lots.insert(id,Share{due,good,loaded,remaining:loaded as f64/1000.,landed:0.});
    }

    pub(crate) fn take_truck_landing(&mut self,id:&str)->Option<i64> {
        let lot=self.truck_lots.get(id)?;
        if lot.remaining>0. {return None;}
        let lot=self.truck_lots.remove(id)?;
        Some(((lot.landed*1000.).floor() as i64).min(lot.loaded))
    }

    pub(crate) fn truck_lot_matches(&self,id:&str,due:i64,good:&str,loaded:i64)->bool {
        self.truck_lots.get(id).is_some_and(|s|s.due==due && s.good==good && s.loaded==loaded)
    }

    pub(super) fn valid_truck_lots(&self,day:i64)->bool {
        if self.truck_lots.is_empty() {return true;}
        let mut grouped=BTreeMap::<(i64,&str),f64>::new();
        for lot in self.truck_lots.values() {
            if !(1..=day.saturating_add(1)).contains(&lot.due) || lot.loaded<=0
                || !lot.remaining.is_finite() || lot.remaining<0. || !lot.landed.is_finite() || lot.landed<0.
                || lot.landed+lot.remaining>lot.loaded as f64/1000.*(1.+1e-10)
                || lot.due>day && lot.landed!=0. {return false;}
            if lot.remaining>0. {*grouped.entry((lot.due,&lot.good)).or_default()+=lot.remaining;}
        }
        grouped.into_iter().all(|((due,good),amount)|self.arrivals.get(&due).and_then(|m|m.get(good))
            .is_some_and(|q|amount<=q*(1.+1e-10)))
    }
}
