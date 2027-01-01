use super::*;

// A sealed 100 kg consignment. The mill charges the buyer for its own
// loading shift. The two local carriers still compete with ordinary carts.
impl MacroEconomy {
    pub(crate) fn yard_cart(&self,center:&str,day:i64,input:&mut LocalInputs,d:AdminId,extra:i64)
        ->Option<(String,i64,i64,i64)>{
        self.sealed_cart(center,day,input,d,extra,0.1)
    }
    pub(crate) fn cutter_cart(&self,center:&str,day:i64,input:&mut LocalInputs,d:AdminId,extra:i64)
        ->Option<(String,i64,i64,i64)>{
        self.sealed_cart(center,day,input,d,extra,0.0035)
    }
    fn sealed_cart(&self,center:&str,day:i64,input:&mut LocalInputs,d:AdminId,extra:i64,tonnes:f64)
        ->Option<(String,i64,i64,i64)>{
        let station=input.resources.short_leg_station()?.to_owned();
        let leg=input.resources.short_leg(d)?;
        let book=&self.local.get(center)?.short_legs;
        let hours=(tonnes*(leg.cart_hours()+UNLOAD_HOURS_PER_TONNE)).ceil() as i64;
        let free=input.hours-self.industrial_hours.get(center).copied().unwrap_or_default();
        let budget=*input.resources.district_budget(d)?;
        if !(1..=28).contains(&leg.days()) || hours<1 || book.last_day!=Some(day) || book.remaining_dock<tonnes
            || !free.is_finite() || !budget.is_finite() || free.min(budget)<(extra+hours) as f64 {return None;}
        Some((station,leg.days(),(tonnes*leg.fee_per_tonne()).ceil().max(1.) as i64,hours))
    }
    pub(crate) fn use_cutter_cart(&mut self,center:&str,input:&mut LocalInputs,d:AdminId,hours:i64) {
        self.local.get_mut(center).unwrap().short_legs.remaining_dock-=0.0035;
        *input.resources.district_budget(d).unwrap()-=hours as f64;
        input.hours-=hours as f64;
    }
    pub(crate) fn use_yard_cart(&mut self,center:&str,input:&mut LocalInputs,d:AdminId,hours:i64) {
        self.local.get_mut(center).unwrap().short_legs.remaining_dock-=0.1;
        *input.resources.district_budget(d).unwrap()-=hours as f64;
        input.hours-=hours as f64;
    }
    pub(crate) fn yard_trial_hours(&self,center:&str,input:&mut LocalInputs,d:AdminId,n:i64)->bool {
        let free=input.hours-self.industrial_hours.get(center).copied().unwrap_or_default();
        free.is_finite() && free>=n as f64 && (input.classes[0]*input.people).floor()*8.>=n as f64
            && input.resources.district_budget(d).is_some_and(|x|x.is_finite() && *x>=n as f64)
    }
}
