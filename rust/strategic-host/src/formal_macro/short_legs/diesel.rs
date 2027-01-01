//! The existing refinery's registered input and delivery center is also
//! the loading point. A sealed lot never reaches a kerosene shelf.
use super::*;
impl MacroEconomy{
    pub(crate) fn distillate_station(&self,center:&str,inputs:&LocalInputs)->Option<String>{
        self.local.get(center)?;
        inputs.resources.short_leg_station().map(str::to_owned)
    }
    pub(crate) fn distillate_room(&self,center:&str,day:i64,d:AdminId,hours:i64,inputs:&mut LocalInputs)->bool{
        let Some(node)=self.local.get(center) else{return false};
        let Some(budget)=inputs.resources.district_budget(d) else{return false};
        node.short_legs.last_day==Some(day) && node.short_legs.remaining_dock>=0.08
            && *budget>=hours as f64 && inputs.people*inputs.classes[0]*8.>=hours as f64
            && (inputs.hours-node.worked_hours)*inputs.classes[0].clamp(0.,1.)>=hours as f64
    }
    pub(crate) fn close_distillate_work(&mut self,center:&str,day:i64,d:AdminId,hours:i64,inputs:&mut LocalInputs){
        let node=self.local.get_mut(center).unwrap();
        node.short_legs.remaining_dock-=0.08;
        inputs.hours-=hours as f64;
        *inputs.resources.district_budget(d).unwrap()-=hours as f64;
        let free=((inputs.hours-node.worked_hours)*inputs.classes[0].clamp(0.,1.)/8.).floor().clamp(0.,8.) as u8;
        node.unplaced_shift=(free>0).then_some((day,8*free));
    }
}
