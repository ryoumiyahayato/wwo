use super::*;

// One tonne, with a paid van and a single loading and unloading berth.
// Dispatch prep and cartage are booked against the factory district.
// The destination's general crew has to be free on the actual arrival day.
impl MacroEconomy {
    pub(crate) fn freezer_route(&self,center:&str,day:i64,origin:AdminId,input:&mut LocalInputs,install:bool)
        ->Option<(String,i64,i64,i64)> {
        let leg=input.resources.short_leg(origin)?;
        let station=input.resources.short_leg_station()?.to_owned();
        let book=&self.local.get(center)?.short_legs;
        let hours=leg.cart_hours().ceil() as i64+if install {24} else {8};
        let free=input.hours-self.industrial_hours.get(center).copied().unwrap_or_default();
        if !(leg.effort_km>0.) || leg.days()>7 || book.last_day!=Some(day) || book.remaining_dock<1.
            || self.inputs.commodities[*self.inputs.indexes.get("meat")?].unit_mass_kg!=1000
            || free.min(*input.resources.district_budget(origin)?)<hours as f64 {return None;}
        Some((station,leg.days(),leg.fee_per_tonne().ceil() as i64,hours))
    }

    pub(crate) fn load_freezer(&mut self,center:&str,origin:AdminId,input:&mut LocalInputs,hours:i64) {
        self.local.get_mut(center).unwrap().short_legs.remaining_dock-=1.;
        *input.resources.district_budget(origin).unwrap()-=hours as f64;
        input.hours-=hours as f64;
    }

    pub(crate) fn unload_freezer(&mut self,center:&str,station:&str,day:i64,input:&mut LocalInputs)->bool {
        let book=&mut self.local.get_mut(center).unwrap().short_legs;
        if book.last_day!=Some(day) || book.remaining_dock<1. || input.resources.short_leg_station()!=Some(station)
            || input.hours-self.industrial_hours.get(center).copied().unwrap_or_default()<UNLOAD_HOURS_PER_TONNE {
            return false;
        }
        book.remaining_dock-=1.;
        input.hours-=UNLOAD_HOURS_PER_TONNE;
        true
    }
}
