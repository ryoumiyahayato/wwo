//! Draw from the existing loading floor and pay the supplying market.
//! No general-purpose commodity enters a shelf, mine or production recipe.
use super::*;
impl MacroEconomy{
    pub(crate) fn special_cargo_room(&self,center:&str,d:AdminId,day:i64,
        hours:i64,kg:i64,inputs:&mut LocalInputs)->bool{
        let Some(n)=self.local.get(center) else{return false};
        let Some(h)=inputs.resources.district_budget(d) else{return false};
        n.short_legs.last_day==Some(day) && n.short_legs.free_dock>=kg as f64/1000.
            && *h>=hours as f64 && inputs.people*inputs.classes[0]*8.>=hours as f64
            && (inputs.hours-n.worked_hours)*inputs.classes[0].clamp(0.,1.)>=hours as f64
    }
    pub(crate) fn close_special_cargo(&mut self,center:&str,d:AdminId,day:i64,
        hours:i64,kg:i64,inputs:&mut LocalInputs,sale:i64){
        let n=self.local.get_mut(center).unwrap();
        if sale>0{Self::update_producer_receipts(&mut self.producer_receipts,n,sale);}
        n.short_legs.free_dock-=kg as f64/1000.;
        inputs.hours-=hours as f64;
        *inputs.resources.district_budget(d).unwrap()-=hours as f64;
        let free=((inputs.hours-n.worked_hours)*inputs.classes[0].clamp(0.,1.)/8.).floor().clamp(0.,8.) as u8;
        n.unplaced_shift=(free>0).then_some((day,8*free));
    }
}
