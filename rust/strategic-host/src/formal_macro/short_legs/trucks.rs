use super::*;

// Local collection follows the same land-only catchment as animal carts.
// Distance includes the existing slope, cover and wet-ground penalties.
// A lorry returns empty in the same 8 h shift. No second dispatch that day.
impl MacroEconomy {
    pub(crate) fn reserve_motor_hours(&self,center:&str,day:i64,input:&mut LocalInputs,
        id:AdminId,hours:i64)->bool {
        self.hold_local_hours(center,day,input,id,hours,false)
    }
    pub(crate) fn reserve_station_hours(&self,center:&str,day:i64,input:&mut LocalInputs,
        id:AdminId,hours:i64)->bool {
        self.hold_local_hours(center,day,input,id,hours,true)
    }
    fn hold_local_hours(&self,center:&str,day:i64,input:&mut LocalInputs,id:AdminId,hours:i64,civil:bool)->bool{
        let Some(node)=self.local.get(center) else {return false};
        let due=node.short_legs.arrivals.range(..=day).flat_map(|(_,goods)|goods).map(|(good,qty)|
            qty*f64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg)/1000.
        ).sum::<f64>();
        let balance=if civil {input.resources.civil_budget(id)}else{input.resources.district_budget(id)};
        let Some(free)=balance else {return false};
        if (*free).min(input.hours-due*UNLOAD_HOURS_PER_TONNE)<hours as f64 {return false;}
        *free-=hours as f64;
        input.hours-=hours as f64;
        true
    }

    pub(crate) fn factory_load(&self,center:&str,day:i64,input:&mut LocalInputs,
        accepts:impl Fn(AdminId,&str)->bool)->Option<(AdminId,String,i64,i64)> {
        self.axle_load(center,day,input,false,accepts)
    }

    pub(crate) fn axle_load(&self,center:&str,day:i64,input:&mut LocalInputs,heavy:bool,
        accepts:impl Fn(AdminId,&str)->bool)->Option<(AdminId,String,i64,i64)> {
        let node=self.local.get(center)?;
        let book=&node.short_legs;
        if book.last_day? > day {return None;}
        input.resources.short_leg_station()?;
        let (dock,free)=if book.last_day==Some(day) {
            (book.remaining_dock,input.hours-self.industrial_hours.get(center).copied().unwrap_or_default())
        } else {
            // Protect the entire manifest, including anonymous unloading
            // hours. Named workers can replace hours only at settlement.
            let due=book.arrivals.range(..=day).flat_map(|(_,goods)|goods).map(|(good,qty)|
                qty*f64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg)/1000.
            ).sum::<f64>();
            (node.warehouse.as_ref()?.transfer_tonnes()-due-book.early_load,input.hours-due*UNLOAD_HOURS_PER_TONNE)
        };
        if dock<0.001 || free<1. {return None;}
        let mut best=None;
        for (&id,goods) in &book.origin {
            let Some(leg)=input.resources.short_leg(id) else {continue};
            let metres=(leg.effort_km*1000.).ceil() as i64;
            if !(1..=56_250).contains(&metres) {continue;}
            let Some(hours)=input.resources.district_budget(id) else {continue};
            // 15 effective km/h plus half an hour for loading and checks.
            let need=(2*metres+7500+14999)/15000+i64::from(heavy);
            if need>8 || free.min(*hours)<need as f64 {continue;}
            for (good,stock) in goods {
                if !accepts(id,good) {continue;}
                let mass=i64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg);
                if mass<=0 {continue;}
                let qty=(stock.units*1000.).floor() as i64;
                let limit=(dock.min(if heavy {2.5}else{2.})*1_000_000./mass as f64).floor() as i64;
                let qty=qty.min(limit);
                if qty<=0 || heavy && qty*mass<=2_000_000 {continue;}
                let key=(stock.since,std::cmp::Reverse(qty*mass),metres,id,good.as_str(),qty);
                best=Some(best.map_or(key,|old|std::cmp::min(key,old)));
            }
        }
        best.map(|(_,_,metres,id,good,qty)|(id,good.to_owned(),qty,metres))
    }

    pub(crate) fn truck_payload_grams(&self,good:&str,milli:i64)->Option<i64> {
        self.axle_grams(good,milli,false)
    }
    pub(crate) fn axle_grams(&self,good:&str,milli:i64,heavy:bool)->Option<i64> {
        let mass=i64::from(self.inputs.commodities[*self.inputs.indexes.get(good)?].unit_mass_kg);
        milli.checked_mul(mass).filter(|n|if heavy{(2_000_001..=2_500_000).contains(n)}else{(1..=2_000_000).contains(n)})
    }

    pub(crate) fn load_factory_truck(&mut self,center:&str,day:i64,input:&mut LocalInputs,
        id:AdminId,good:&str,milli:i64,hours:i64) {
        self.load_axle_truck(center,day,input,id,good,milli,hours,false)
    }
    pub(crate) fn load_axle_truck(&mut self,center:&str,day:i64,input:&mut LocalInputs,
        id:AdminId,good:&str,milli:i64,hours:i64,heavy:bool) {
        let tonnes=self.axle_grams(good,milli,heavy).expect("quoted load") as f64/1_000_000.;
        let book=&mut self.local.get_mut(center).unwrap().short_legs;
        let goods=book.origin.get_mut(&id).unwrap();
        let stock=goods.get_mut(good).unwrap();
        let quantity=stock.units.min(milli as f64/1000.);
        stock.units-=quantity;
        if good == "iron_ore" {
            // A factory truck consumes pit stock without earning a paid cart receipt.
            if let Some(mark) = &mut book.kryvyi { mark.pit_draw(id, stock.units, quantity); }
        }
        stock.since=day;
        if stock.units<=0. {goods.remove(good);}
        if goods.is_empty() {book.origin.remove(&id);}
        if book.last_day==Some(day) {book.remaining_dock=(book.remaining_dock-tonnes).max(0.);}
        else {book.early_load+=tonnes;}
        input.hours-=hours as f64;
        *input.resources.district_budget(id).unwrap()-=hours as f64;
        // Customer-operated lorries have no cart fee. Normal loss and actual
        // unloading capacity still apply to this lot on the next opening.
        *book.arrivals.entry(day+1).or_default().entry(good.into()).or_default()+=quantity;
    }
}
