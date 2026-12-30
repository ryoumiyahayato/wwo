//! Local catchment collection. A field or mine is not a saleable hub shelf.
use super::{invalid, Ledger, LocalInputs, MacroEconomy, MarketInputs, MAX_AMOUNT, TRANSPORT_ACCOUNT};
use crate::{administrative::AdminId, resource_geography::district_natural_traits};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

const UNLOAD_HOURS_PER_TONNE: f64 = 0.25;

#[derive(Clone,Copy)]
pub(crate) struct Leg { pub effort_km: f64 }
impl Leg {
    pub(super) fn from_site(id: AdminId, site: [f64;2], hub: [f64;2]) -> Self {
        let lat = site[1].to_radians();
        let dest = hub[1].to_radians();
        let h = ((dest-lat)/2.).sin().powi(2)
            + lat.cos()*dest.cos()*((hub[0]-site[0]).to_radians()/2.).sin().powi(2);
        let km = 12_742. * h.clamp(0.,1.).sqrt().asin();
        let t = district_natural_traits(id);
        Self::overland(km,t.and_then(|r|r.mean_slope_deg).unwrap_or(0.),
            t.and_then(|r|r.forest_fraction).unwrap_or(0.),
            t.and_then(|r|r.water_availability_index).unwrap_or(0.))
    }
    pub(super) fn overland(km:f64,slope:f64,forest:f64,moisture:f64)->Self {
        // Distance is a lower bound; wet ground is road friction, not a navigable river.
        Self {effort_km:km*(1.+slope.max(0.)/12.+0.35*forest.clamp(0.,1.)
            +0.25*(moisture-0.5).clamp(0.,1.))}
    }
    fn cart_hours(self)->f64 { 0.25+self.effort_km/3. }
    fn fee_per_tonne(self)->f64 { 2.+self.effort_km*0.12 }
    fn days(self)->i64 { (self.effort_km/24.).ceil().max(1.) as i64 }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stock { since:i64, units:f64 }
#[derive(Clone,Debug,Default,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Book {
    last_day: Option<i64>,
    // Capacity for an unloading shift, observed before dock/crew hours are spent.
    #[serde(default)]
    unload_tonnes_per_shift: f64,
    origin: BTreeMap<AdminId,BTreeMap<String,Stock>>,
    arrivals: BTreeMap<i64,BTreeMap<String,f64>>,
    pub(crate) paid_centimes: i64,
}
impl Book {
    pub(crate) fn started(&self)->bool{self.last_day.is_some()}
    pub(super) fn open_producer_stock(&mut self, district: AdminId, good: &str, qty: f64) {
        // Opening only; physical origin lots take the normal paid cart and
        // unloading path. They are not saleable at the hub on day zero.
        self.last_day.get_or_insert(0);
        self.add(district, good, qty);
    }

    pub(super) fn pending_replenishment(&self, catalog: &MarketInputs,
        resources: &super::resources::ResourceDay) -> Vec<f64> {
        let mut pending = vec![0.; catalog.commodities.len()];
        for (district, stock) in &self.origin {
            if resources.short_leg(*district).is_none() { continue; }
            for (good, s) in stock { pending[catalog.indexes[good]] += s.units; }
        }
        for stock in self.arrivals.values() {
            for (good, &q) in stock { pending[catalog.indexes[good]] += q; }
        }
        pending
    }

    pub(super) fn add(&mut self, id:AdminId, good:&str, qty:f64) {
        if qty<=0. {return}
        let lot=self.origin.entry(id).or_default().entry(good.to_owned())
            .or_insert(Stock{since:self.last_day.unwrap_or(0),units:0.});
        lot.units+=qty;
    }
    pub(super) fn valid(&self, catalog:&MarketInputs)->bool {
        let ok=|id:&str,q:f64|q.is_finite() && q>0. && catalog.indexes.get(id)
            .is_some_and(|&i|catalog.commodities[i].unit_mass_kg>0);
        let day=self.last_day.unwrap_or(0);
        day>=0 && self.paid_centimes>=0 && self.unload_tonnes_per_shift.is_finite() && self.unload_tonnes_per_shift>=0.
            && (self.last_day.is_some() || (self.paid_centimes==0 && self.origin.is_empty()&&self.arrivals.is_empty()))
            && self.origin.values().all(|v|!v.is_empty() && v.iter().all(|(g,s)|s.since>=0&&s.since<=day&&ok(g,s.units)))
            && self.arrivals.iter().all(|(due,v)|*due>0&&!v.is_empty()&&v.iter().all(|(g,q)|ok(g,*q)))
    }
    pub(super) fn apply_storage_loss(&mut self)->BTreeMap<String,f64> {
        let mut lost=BTreeMap::new();
        let mut spoil=|g:&str,qty:&mut f64| {
            let bp=super::warehouse::base_loss_bp(g).expect("catalogued physical cargo");
            if bp==0 {return}
            let before=*qty; *qty-=before*(f64::from(bp)/10_000.);
            let removed=before-*qty;
            if removed>0. {*lost.entry(g.to_owned()).or_default()+=removed;}
        };
        for goods in self.origin.values_mut() {for (g,s) in goods {spoil(g,&mut s.units)}}
        for goods in self.arrivals.values_mut() {for (g,q) in goods {spoil(g,q)}}
        self.origin.retain(|_,m|{m.retain(|_,s|s.units>0.);!m.is_empty()});
        self.arrivals.retain(|_,m|{m.retain(|_,q|*q>0.);!m.is_empty()});
        lost
    }
    #[cfg(test)]
    pub(crate) fn off_shelf(&self,good:&str)->f64 {
        self.origin.values().filter_map(|m|m.get(good)).map(|s|s.units).sum::<f64>()
            +self.arrivals.values().filter_map(|m|m.get(good)).sum::<f64>()
    }
    // One depot shift shares the same dock-hours for both new loads and unloads.
    // Each origin draws its drivers from the actual district or its shared uncensused pool.
    #[cfg(test)]
    pub(super) fn step(&mut self,day:i64,dock:f64,cash:i64,input:&mut LocalInputs,catalog:&MarketInputs)
        ->io::Result<(i64,BTreeMap<String,f64>)> {
        self.step_with_workers(day,dock,cash,input,catalog,0).map(|(fee,goods,_)|(fee,goods))
    }

    fn step_with_workers(&mut self,day:i64,mut dock:f64,mut cash:i64,input:&mut LocalInputs,
        catalog:&MarketInputs, offered:u32)->io::Result<(i64,BTreeMap<String,f64>,u32)> {
        if self.last_day.is_some_and(|d|d>day) {return Err(invalid("short haul day reversed"))}
        if self.last_day==Some(day) {return Ok((0,BTreeMap::new(),0))}
        self.last_day=Some(day);
        let available = input.hours;
        self.unload_tonnes_per_shift = dock.min(available / UNLOAD_HOURS_PER_TONNE).max(0.);
        let mut unloaded = 0.;
        let opening=cash;
        let mut received=BTreeMap::<String,f64>::new();
        for (_,goods) in self.arrivals.range_mut(..=day) {
            for (id,q) in goods.iter_mut() {
                let mass=f64::from(catalog.commodities[catalog.indexes[id]].unit_mass_kg)/1000.;
                let qty=q.min(dock/mass).min(input.hours/(UNLOAD_HOURS_PER_TONNE*mass));
                if qty>0. {
                    *q-=qty; dock=(dock-qty*mass).max(0.);
                    unloaded += qty*mass;
                    input.hours=(input.hours-qty*mass*UNLOAD_HOURS_PER_TONNE).max(0.);
                    *received.entry(id.clone()).or_default()+=qty;
                }
            }
            goods.retain(|_,q|*q>0.);
        }
        self.arrivals.retain(|_,items|!items.is_empty());
        // Replace only whole hours on the realised unloading shift. No extra
        // dock turns, district drivers, or service charges come with a hire.
        let worked = offered.min((unloaded.min(self.unload_tonnes_per_shift) * UNLOAD_HOURS_PER_TONNE) as u32);
        if worked > 0 {
            input.hours = (input.hours + f64::from(worked)).min(available);
        }
        // Keep FIFO across days. Within one vintage dispatch the short-lived
        // goods first, then short hauls: a graph/commodity ID isn't a priority.
        // Split a vintage's dock shift between eligible lots. Unused capacity
        // passes to the remaining lots; each cart still pays once for its load.
        let mut order = Vec::new();
        for (&origin, goods) in &self.origin {
            let Some(leg) = input.resources.short_leg(origin) else { continue };
            for (good, s) in goods {
                order.push((s.since, std::cmp::Reverse(super::warehouse::base_loss_bp(good)
                    .unwrap_or(0)), leg.days(), origin, good.clone()));
            }
        }
        order.sort_unstable();
        let mut waiting = BTreeMap::<i64, usize>::new();
        for (since, _, _, _, _) in &order { *waiting.entry(*since).or_default() += 1; }
        for (since, _, _, origin, good) in order {
            if dock<=0.||cash<=0||input.hours<=0. {break}
            let peers = waiting.get_mut(&since).expect("listed haulage vintage");
            let dock_share = dock / (*peers as f64);
            *peers -= 1;
            let Some(leg)=input.resources.short_leg(origin) else {continue};
            let Some(site_hours)=input.resources.district_budget(origin) else {continue};
            let stock=self.origin.get_mut(&origin).unwrap().get_mut(&good).unwrap();
            let mass=f64::from(catalog.commodities[catalog.indexes[&good]].unit_mass_kg)/1000.;
            let tonnes=dock_share.min(input.hours.min(*site_hours)/leg.cart_hours())
                .min(cash as f64/leg.fee_per_tonne());
            let qty=stock.units.min(tonnes/mass);
            if qty<=0. {continue}
            let tonnes=qty*mass;
            let charge=(tonnes*leg.fee_per_tonne()).ceil().max(1.) as i64;
            if charge>cash {continue}
            let worked=tonnes*leg.cart_hours();
            *site_hours=(*site_hours-worked).max(0.); input.hours=(input.hours-worked).max(0.);
            cash-=charge; stock.units-=qty; dock=(dock-tonnes).max(0.);
            // The residual lot rejoins the service queue behind origins that
            // have not had a cart yet. New output is folded into the same lot;
            // without rotation, a replenished first commodity can own every dock shift.
            stock.since=day;
            *self.arrivals.entry(day+leg.days()).or_default().entry(good).or_default()+=qty;
        }
        self.origin.retain(|_,stock|{stock.retain(|_,s|s.units>0.);!stock.is_empty()});
        let fee=opening-cash;
        self.paid_centimes=self.paid_centimes.checked_add(fee).ok_or_else(||invalid("short haul fee overflow"))?;
        Ok((fee,received,worked))
    }
}

impl MacroEconomy {
    /// Already booked physical carts only. At settlement the actual crew,
    /// surviving cargo and the carrier's current station can reduce this offer.
    pub(crate) fn unloading_hours(&self, center:&str, day:i64)->u32 {
        let Some(node) = self.local.get(center) else { return 0 };
        let book = &node.short_legs;
        if book.last_day.is_none_or(|last| last >= day) { return 0; }
        let dock = node.warehouse.as_ref().map_or(0., |w| w.transfer_tonnes());
        let mut tonnes = 0.;
        for goods in book.arrivals.range(..=day).map(|(_, goods)| goods) {
            for (good, units) in goods {
                let mass = f64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg)/1000.;
                tonnes += units * mass;
                if tonnes >= dock { return (dock * UNLOAD_HOURS_PER_TONNE) as u32; }
            }
        }
        (tonnes * UNLOAD_HOURS_PER_TONNE) as u32
    }

    /// Only paid cart loads likely to be unloaded within the spot window are
    /// incoming cover. FIFO and shared dock/crew capacity match Book::step;
    /// an origin pile with a route but no booked cart is not an arrival.
    pub(crate) fn expected_cart_arrivals(&self, today: i64, through: i64,
        mut add: impl FnMut(&str, &str, f64)) {
        let through = through.min(today.saturating_add(super::SPOT_DAYS as i64));
        for (center,node) in &self.local {
            let book = &node.short_legs;
            if book.arrivals.is_empty() { continue; }
            let capacity = book.unload_tonnes_per_shift
                .min(node.warehouse.as_ref().map_or(0., |w| w.transfer_tonnes()));
            if capacity <= 0. { continue; }
            let mut loads = book.arrivals.range(..=through)
                .flat_map(|(due, goods)| goods.iter().map(move |(good,q)| (*due, good, *q)));
            let mut next = loads.next();
            // A processed shift cannot be used again, even if overdue carts wait.
            let first = today.max(book.last_day.unwrap_or(today).saturating_add(1));
            for day in first..=through {
                let mut room = capacity;
                while let Some((due, good, units)) = next {
                    if due > day || room <= 0. { break; }
                    let mass = f64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg)/1000.;
                    let unload = units.min(room / mass);
                    add(center, good, unload);
                    if unload < units { next = Some((due,good,units-unload)); break; }
                    room = (room-unload*mass).max(0.);
                    next = loads.next();
                }
            }
        }
    }

    pub(crate) fn collect_short_legs(&mut self,minute:i64,inputs:&mut BTreeMap<String,LocalInputs>,
        ledger:&mut Ledger, carriers:&BTreeMap<String,String>)->io::Result<()> {
        self.collect_short_legs_with_workers(minute,inputs,ledger,carriers,&BTreeMap::new()).map(|_|())
    }

    pub(crate) fn collect_short_legs_with_workers(&mut self,minute:i64,inputs:&mut BTreeMap<String,LocalInputs>,
        ledger:&mut Ledger, carriers:&BTreeMap<String,String>, named:&BTreeMap<String,u32>)
        ->io::Result<BTreeMap<String,u32>> {
        let day=minute/crate::formal_clock::MINUTES_PER_DAY;
        let mut completed = BTreeMap::new();
        for (center,input) in inputs {
            if !input.resources.short_legs_active(){continue}
            let node=self.local.get_mut(center).ok_or_else(||invalid("unknown collection hub"))?;
            let market=self.markets.get_mut(&node.unit).ok_or_else(||invalid("missing collection payer"))?;
            let claims=Self::producer_receipts_due(&self.producer_receipts,&node.unit);
            let cash=market.available_cash(ledger,claims).clamp(0,MAX_AMOUNT);
            let dock=node.warehouse.as_ref().map_or(0.,|s|s.transfer_tonnes());
            // Test the whole movement on copies. A rejected ledger posting cannot
            // consume crews or spend a second day of dock capacity.
            let mut plan=node.short_legs.clone();
            let mut crews=input.clone();
            let carrier = || input.resources.short_leg_station().and_then(|s|carriers.get(s))
                .map(String::as_str).unwrap_or(TRANSPORT_ACCOUNT);
            let offered = named.get(center).copied().filter(|_| {
                let account = carrier();
                account != TRANSPORT_ACCOUNT && ledger.is_carrier_account(account)
            }).unwrap_or(0);
            let (fee,received,worked)=plan.step_with_workers(day,dock,cash,&mut crews,&self.inputs,offered)?;
            if received.keys().any(|good|!node.goods.contains_key(good)||!market.commodities.contains_key(good)) {
                return Err(invalid("missing local delivery inventory"));
            }
            if fee>0 {
                let carrier=carrier();
                if carrier==TRANSPORT_ACCOUNT {ledger.ensure_transport_account()?}
                ledger.transfer(&format!("local_carriage:{minute}:{center}"),
                    &Ledger::market_account_id(&market.id),carrier,fee,minute,"service_fee",center)?;
            }
            node.short_legs=plan;
            input.resources=crews.resources;
            input.hours=crews.hours;
            if worked > 0 { completed.insert(center.clone(), worked); }
            for (good,qty) in received {
                #[cfg(test)]
                super::l1_split_ledger::mutation(Some(center),&good,super::l1_split_ledger::Kind::TransferIn,qty,node.goods[&good].inventory);
                node.goods.get_mut(&good).expect("verified hub stock").receive_local_haul(qty);
                market.commodities.get_mut(&good).expect("verified domestic stock").receive_local_haul(qty);
            }
        }
        Ok(completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_legs_near_plain_and_inland_mountain_are_not_equivalent() {
        let port=Leg::overland(4.,1.,0.,0.5);
        let upland=Leg::overland(56.,19.,0.6,0.9);
        assert!(upland.cart_hours()>port.cart_hours());
        assert!(upland.fee_per_tonne()>port.fee_per_tonne());
        assert_eq!(port.days(),1);
        assert!(upland.days()>port.days());
        assert!(Leg::overland(4.,10.,0.,0.8).cart_hours()>port.cart_hours());
    }
}
