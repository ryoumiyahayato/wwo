//! Simulated cruise setting. On each complete sailing day a serviced
//! compressor covers 1.25 ordinary days and burns 2 t of oil equivalent.
//! The final partial day is charged once, as on the original boat.
use super::*;
impl Expedition {
    pub(super) fn progress_minutes(&self)->i64 {if self.boost {DAY*5/4}else{DAY}}
    pub(super) fn burn(&self)->i64 {if self.boost {2*DAILY}else{DAILY}}
    pub(super) fn leg_days(&self,legs:&[Sailing])->i64{
        let span=self.progress_minutes();
        legs.iter().fold(0i64,|s,l|s.saturating_add(l.minutes)).saturating_add(span-1)/span
    }
    pub(super) fn required(&self)->i64{
        self.total().saturating_mul(self.burn()).saturating_add(DAILY)
    }
    pub(super) fn faster(&self)->Option<Self>{
        let e=Self{outward:self.outward.clone(),homeward:self.homeward.clone(),departed:self.departed,
            searched:None,days_sailed:0,departure_fuel:self.departure_fuel,automatic:self.automatic,boost:true};
        if e.total()>=self.total() || e.required()>DEEP_TANK{return None;}
        Some(e)
    }
}
