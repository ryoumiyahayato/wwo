use super::*;

// Local collection follows the same land-only catchment as animal carts.
// Distance includes the existing slope, cover and wet-ground penalties.
// A lorry returns empty in the same 8 h shift. No second dispatch that day.
impl MacroEconomy {
    pub(crate) fn factory_load(&self,center:&str,day:i64,input:&mut LocalInputs,
        accepts:impl Fn(AdminId,&str)->bool)->Option<(AdminId,String,i64,i64)> {
        let book=&self.local.get(center)?.short_legs;
        if book.last_day!=Some(day) || book.free_dock<0.001 {return None;}
        input.resources.short_leg_station()?;
        let free=input.hours-self.industrial_hours.get(center).copied().unwrap_or_default();
        let mut best=None;
        for (&id,goods) in &book.origin {
            let Some(leg)=input.resources.short_leg(id) else {continue};
            let metres=(leg.effort_km*1000.).ceil() as i64;
            if !(1..=56_250).contains(&metres) {continue;}
            let Some(hours)=input.resources.district_budget(id) else {continue};
            // 15 effective km/h plus half an hour for loading and checks.
            let need=(2*metres+7500+14999)/15000;
            if free.min(*hours)<need as f64 {continue;}
            for (good,stock) in goods {
                if !accepts(id,good) {continue;}
                let mass=i64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg);
                if mass<=0 {continue;}
                let qty=(stock.units*1000.).floor() as i64;
                let limit=(book.free_dock.min(2.)*1_000_000./mass as f64).floor() as i64;
                let qty=qty.min(limit);
                if qty<=0 {continue;}
                let key=(stock.since,std::cmp::Reverse(qty*mass),metres,id,good.as_str(),qty);
                best=Some(best.map_or(key,|old|std::cmp::min(key,old)));
            }
        }
        best.map(|(_,_,metres,id,good,qty)|(id,good.to_owned(),qty,metres))
    }

    pub(crate) fn truck_payload_grams(&self,good:&str,milli:i64)->Option<i64> {
        let mass=i64::from(self.inputs.commodities[*self.inputs.indexes.get(good)?].unit_mass_kg);
        milli.checked_mul(mass).filter(|n|(1..=2_000_000).contains(n))
    }

    pub(crate) fn load_factory_truck(&mut self,center:&str,day:i64,input:&mut LocalInputs,
        id:AdminId,good:&str,milli:i64,hours:i64) {
        let tonnes=self.truck_payload_grams(good,milli).expect("quoted load") as f64/1_000_000.;
        let book=&mut self.local.get_mut(center).unwrap().short_legs;
        let goods=book.origin.get_mut(&id).unwrap();
        let stock=goods.get_mut(good).unwrap();
        let quantity=stock.units.min(milli as f64/1000.);
        stock.units-=quantity;
        stock.since=day;
        if stock.units<=0. {goods.remove(good);}
        if goods.is_empty() {book.origin.remove(&id);}
        book.free_dock=(book.free_dock-tonnes).max(0.);
        input.hours-=hours as f64;
        *input.resources.district_budget(id).unwrap()-=hours as f64;
        // Customer-operated lorries have no cart fee. Normal loss and actual
        // unloading capacity still apply to this lot on the next opening.
        *book.arrivals.entry(day+1).or_default().entry(good.into()).or_default()+=quantity;
    }
}
