//! Local catchment collection. A field or mine is not a saleable hub shelf.
use super::{invalid, Ledger, LocalInputs, MacroEconomy, MarketInputs, MAX_AMOUNT, TRANSPORT_ACCOUNT};
use crate::{administrative::AdminId, resource_geography::district_natural_traits};
use crate::formal_clock::MINUTES_PER_DAY;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};
mod kryvyi;
pub(super) use kryvyi::Cart as OreCart;

pub(super) const UNLOAD_HOURS_PER_TONNE: f64 = 0.25;
mod trucks;
mod truck_lots;
mod freezing;
mod diesel;

// The observation belongs to a single tentative shift, never to the book.
#[cfg(feature = "cycle-observer")]
mod cycle {
    use super::{AdminId, BTreeMap, Leg, Serialize, Stock};

    #[derive(Default, Serialize)]
    pub(super) struct Shift {
        pub after_unload_dock_tonnes: f64,
        pub after_unload_hours: f64,
        pub dispatch_dock_tonnes: f64,
        pub dispatch_hours: f64,
        pub goods: BTreeMap<String, Good>,
    }

    #[derive(Default, Serialize)]
    pub(super) struct Good {
        pub tonnes_per_unit: Option<f64>,
        pub due_units: f64,
        pub unloaded_units: f64,
        routed_units: f64,
        no_leg_units: f64,
        pub loaded_units: f64,
        pub fee_centimes: i64,
        pub origins: BTreeMap<AdminId, Origin>,
    }

    #[derive(Serialize)]
    pub(super) struct Origin {
        units: f64,
        since: i64,
        effort_km: Option<f64>,
        pub attempt: Option<Attempt>,
    }

    // No attempt for a missing leg or when the shift stopped before this lot.
    #[derive(Default, Serialize)]
    pub(super) struct Attempt {
        pub cash_centimes: i64,
        pub dock_share_tonnes: f64,
        pub hours: f64,
        pub site_hours: Option<f64>,
        pub hours_per_tonne: f64,
        pub centimes_per_tonne: f64,
        pub quote_centimes: Option<i64>,
        pub loaded_units: f64,
    }

    impl Shift {
        pub fn good(&mut self, good: &str) -> Option<&mut Good> {
            matches!(good, "milk" | "fish" | "coal" | "raw_cotton" | "timber" | "oilseeds" | "iron_ore"
                | "livestock" | "hides" | "wool" | "coffee" | "tea")
                .then(|| self.goods.entry(good.to_owned()).or_default())
        }

        pub fn origin(&mut self, id: AdminId, good: &str, stock: &Stock, leg: Option<Leg>) {
            let Some(row) = self.good(good) else { return };
            if leg.is_some() { row.routed_units += stock.units; }
            else { row.no_leg_units += stock.units; }
            row.origins.insert(id, Origin {
                units: stock.units, since: stock.since, effort_km: leg.map(|l| l.effort_km), attempt: None,
            });
        }
    }
}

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
    pub(super) fn cart_hours(self)->f64 { 0.25+self.effort_km/3. }
    pub(super) fn fee_per_tonne(self)->f64 { 2.+self.effort_km*0.12 }
    pub(super) fn days(self)->i64 { (self.effort_km/24.).ceil().max(1.) as i64 }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Stock { since:i64, units:f64 }

// One actual transfer per market and dispatch minute. Parts with the same
// due day and good share a shelf, even when their carriers differ.
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Bill {
    account:String,
    total:i64,
    closed:i64,
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Part {
    minute:i64,
    fee:i64,
    loaded:f64,
    left:f64,
    unloaded:f64,
}

impl Part {
    // Rounding follows cumulative physical unloading. Spoilage never earns
    // cents. Anonymous shifts consume their share exactly like named shifts.
    fn retired(&self, unloaded:f64)->i64 {
        ((unloaded/self.loaded)*self.fee as f64).floor().clamp(0.,self.fee as f64) as i64
    }
}

fn receipt(minute:i64, center:&str)->String {format!("local_carriage:{minute}:{center}")}

impl Bill {
    fn verified(&self, ledger:&Ledger, payer:&str, center:&str, minute:i64)->bool {
        let id=receipt(minute,center);
        ledger.payment_minute(&id)==Some(minute)
            && ledger.has_payment(&id,payer,&self.account,self.total,"service_fee",center)
    }
}

struct Shift<'a> {
    ledger:&'a Ledger,
    payer:String,
    center:&'a str,
    account:&'a str,
    checked:BTreeMap<i64,bool>,
    tonnes:f64,
    revenue:i64,
}

impl<'a> Shift<'a> {
    fn new(ledger:&'a Ledger, market:&str, center:&'a str, account:&'a str)->Self {
        Self {ledger,payer:Ledger::market_account_id(market),center,account,
            checked:BTreeMap::new(),tonnes:0.,revenue:0}
    }

    fn include(&mut self,bills:&BTreeMap<i64,Bill>,parts:&[Part],remaining:f64,mass:f64) {
        for part in parts {
            let valid=*self.checked.entry(part.minute).or_insert_with(|| bills.get(&part.minute)
                .is_some_and(|b|b.account==self.account && b.verified(self.ledger,&self.payer,self.center,part.minute)));
            if !valid {continue;}
            let left=part.left*remaining;
            self.tonnes+=(part.left-left)*mass;
            let earned=part.retired(part.unloaded+(part.left-left))-part.retired(part.unloaded);
            self.revenue=self.revenue.saturating_add(earned);
        }
    }
}

// Only named carriers need provenance. The original arrivals table remains
// the sole inventory. Aggregate shrinkage and unloading apply pro rata.
#[derive(Clone,Debug,Default,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    bills:BTreeMap<i64,Bill>,
    shares:BTreeMap<i64,BTreeMap<String,Vec<Part>>>,
}

impl Manifest {
    fn add(&mut self, due:i64, good:&str, minute:i64, qty:f64, charge:i64) {
        let parts=self.shares.entry(due).or_default().entry(good.to_owned()).or_default();
        if let Some(p)=parts.last_mut().filter(|p|p.minute==minute) {
            p.loaded+=qty;
            p.left+=qty;
            p.fee+=charge;
        } else {
            parts.push(Part {minute,fee:charge,loaded:qty,left:qty,unloaded:0.});
        }
    }

    fn take(&mut self,due:i64,good:&str,remaining:f64,mass:f64,shift:Option<&mut Shift<'_>>) {
        let Some(goods)=self.shares.get_mut(&due) else {return};
        let Some(parts)=goods.get_mut(good) else {return};
        if let Some(shift)=shift {shift.include(&self.bills,parts,remaining,mass);}
        parts.retain_mut(|p| {
            let left=p.left*remaining;
            if mass>0. {p.unloaded+=p.left-left;}
            p.left=left;
            if p.left>0. {return true;}
            let bill=self.bills.get_mut(&p.minute).expect("validated cart bill");
            bill.closed+=p.fee;
            if bill.closed==bill.total {self.bills.remove(&p.minute);}
            false
        });
        if parts.is_empty() {goods.remove(good);}
        if goods.is_empty() {self.shares.remove(&due);}
    }
}

#[derive(Clone,Debug,Default,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Book {
    // Motor loads booked before the cart shift draw from this same dock once.
    #[serde(skip)]
    early_load:f64,
    #[serde(skip)]
    pub(super) remaining_dock: f64,
    // Unused collection and handling capacity after this clearing's actual work.
    #[serde(skip)]
    pub(super) rubber_room: Option<(f64, i64, i64)>,
    last_day: Option<i64>,
    // Capacity for an unloading shift, observed before dock/crew hours are spent.
    #[serde(default)]
    unload_tonnes_per_shift: f64,
    origin: BTreeMap<AdminId,BTreeMap<String,Stock>>,
    arrivals: BTreeMap<i64,BTreeMap<String,f64>>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    truck_lots:BTreeMap<String,truck_lots::Share>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    manifest:Option<Box<Manifest>>,
    #[serde(default,skip_serializing_if="kryvyi::empty")]
    kryvyi: Option<Box<kryvyi::Origin>>,
    #[serde(default)]
    traced:bool,
    pub(crate) paid_centimes: i64,
}
impl Book {
    pub(crate) fn rubber_room_today(&self, day: i64) -> Option<(f64, i64, i64)> {
        self.rubber_room.filter(|_| self.last_day == Some(day))
    }
    pub(super) fn valid_receipts(&self, catalog:&MarketInputs, ledger:&Ledger, market:&str,
        center:&str, now:i64)->bool {
        if !self.valid_ore(catalog,ledger,market,center,now) { return false; }
        let Some(m)=&self.manifest else {return true};
        let Some(day)=self.last_day else {return false};
        if !self.traced || m.bills.is_empty() || day>now/MINUTES_PER_DAY {return false;}
        let payer=Ledger::market_account_id(market);
        let mut open=BTreeMap::<i64,i64>::new();
        let mut total=0_i128;
        for (&minute,bill) in &m.bills {
            if minute<0 || minute>now || minute/MINUTES_PER_DAY>day
                || !(1..=MAX_AMOUNT).contains(&bill.total) || !(0..bill.total).contains(&bill.closed)
                || bill.account==TRANSPORT_ACCOUNT || !ledger.is_carrier_account(&bill.account)
                || !bill.verified(ledger,&payer,center,minute) {return false;}
            total+=i128::from(bill.total);
            open.insert(minute,bill.total-bill.closed);
        }
        if total>i128::from(self.paid_centimes) {return false;}
        for (&due,goods) in &m.shares {
            let Some(arrivals)=self.arrivals.get(&due) else {return false};
            if goods.is_empty() {return false;}
            for (good,parts) in goods {
                let Some(&qty)=arrivals.get(good) else {return false};
                let Some(&i)=catalog.indexes.get(good) else {return false};
                let mass=f64::from(catalog.commodities[i].unit_mass_kg)/1000.;
                let mut units=0.;
                let mut previous=-1;
                if parts.is_empty() {return false;}
                for p in parts {
                    let Some(room)=open.get_mut(&p.minute) else {return false};
                    if p.minute<=previous || p.minute/MINUTES_PER_DAY>=due
                        || !p.loaded.is_finite() || !p.left.is_finite() || p.left<=0. || p.left>p.loaded
                        || !p.unloaded.is_finite() || p.unloaded<0. || p.unloaded+p.left>p.loaded*(1.+1e-10)
                        || due>day && p.unloaded!=0.
                        || p.fee<=0 || p.fee>*room {return false;}
                    let minimum=Leg {effort_km:24.*(due-p.minute/MINUTES_PER_DAY-1) as f64}.fee_per_tonne();
                    if p.loaded*mass*minimum>p.fee as f64*(1.+1e-12) {return false;}
                    previous=p.minute;
                    units+=p.left;
                    *room-=p.fee;
                }
                if units>qty*(1.+1e-10) {return false;}
            }
        }
        open.values().all(|&amount|amount==0)
    }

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
            for (good, s) in stock {
                if resources.collection_leg(*district, good).is_some() {
                    pending[catalog.indexes[good]] += s.units;
                }
            }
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
        day>=0 && self.valid_truck_lots(day) && self.paid_centimes>=0 && self.unload_tonnes_per_shift.is_finite() && self.unload_tonnes_per_shift>=0.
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
        for (&id,goods) in &mut self.origin {for (g,s) in goods {
            let before = s.units;
            spoil(g,&mut s.units);
            if g == "iron_ore" && s.units < before {
                if let Some(mark) = &mut self.kryvyi { mark.pit_draw(id,s.units,before-s.units); }
            }
        }}
        for (&due,goods) in &mut self.arrivals {for (g,q) in goods {
            let before=*q;
            spoil(g,q);
            if *q<before {
                for mark in self.truck_lots.values_mut() {mark.reduce(due,g,*q/before,false);}
                if g == "iron_ore" {
                    if let Some(mark) = &mut self.kryvyi { mark.take(due,*q,before-*q,false); }
                }
                if let Some(m)=&mut self.manifest {m.take(due,g,*q/before,0.,None);}
            }
        }}
        if self.manifest.as_ref().is_some_and(|m|m.bills.is_empty()) {self.manifest=None;}
        self.origin.retain(|_,m|{m.retain(|_,s|s.units>0.);!m.is_empty()});
        self.arrivals.retain(|_,m|{m.retain(|_,q|*q>0.);!m.is_empty()});
        lost
    }
    pub(crate) fn off_shelf(&self,good:&str)->f64 {
        self.origin.values().filter_map(|m|m.get(good)).map(|s|s.units).sum::<f64>()
            +self.arrivals.values().filter_map(|m|m.get(good)).sum::<f64>()
    }

    #[cfg(test)]
    pub(crate) fn rubber_lots(&self) -> (f64, f64) {
        self.origin_and_transit("natural_rubber")
    }

    #[cfg(test)]
    pub(crate) fn origin_and_transit(&self, good: &str) -> (f64, f64) {
        (self.origin.values().filter_map(|m| m.get(good)).map(|s| s.units).sum(),
            self.arrivals.values().filter_map(|m| m.get(good)).sum())
    }
    // One depot shift shares the same dock-hours for both new loads and unloads.
    // Each origin draws its drivers from the actual district or its shared uncensused pool.
    #[cfg(test)]
    pub(super) fn step(&mut self,day:i64,dock:f64,cash:i64,input:&mut LocalInputs,catalog:&MarketInputs)
        ->io::Result<(i64,BTreeMap<String,f64>)> {
        self.step_with_workers(day,dock,cash,input,catalog,None,None,None,
            #[cfg(feature = "cycle-observer")] &mut cycle::Shift::default(),
        ).map(|(fee,goods,_)|(fee,goods))
    }

    fn step_with_workers(&mut self,day:i64,mut dock:f64,mut cash:i64,input:&mut LocalInputs,
        catalog:&MarketInputs, carrier:Option<(i64,&str)>, mut shift:Option<(Shift<'_>,u32,i64)>,
        payment:Option<(i64,&str)>,
        #[cfg(feature = "cycle-observer")] observed: &mut cycle::Shift)
        ->io::Result<(i64,BTreeMap<String,f64>,u32)> {
        if self.last_day.is_some_and(|d|d>day) {return Err(invalid("short haul day reversed"))}
        if self.last_day==Some(day) {return Ok((0,BTreeMap::new(),0))}
        self.last_day=Some(day);
        self.rubber_room = None;
        if let Some(mark) = &mut self.kryvyi { mark.begin(); }
        let mut ore_load = None;
        self.traced=true;
        let available = input.hours;
        self.unload_tonnes_per_shift = dock.min(available / UNLOAD_HOURS_PER_TONNE).max(0.);
        let mut unloaded = 0.;
        let opening=cash;
        let mut received=BTreeMap::<String,f64>::new();
        for (&due,goods) in self.arrivals.range_mut(..=day) {
            for (id,q) in goods.iter_mut() {
                #[cfg(feature = "cycle-observer")]
                if let Some(row) = observed.good(id) { row.due_units += *q; }
                let mass=f64::from(catalog.commodities[catalog.indexes[id]].unit_mass_kg)/1000.;
                let qty=q.min(dock/mass).min(input.hours/(UNLOAD_HOURS_PER_TONNE*mass));
                if qty>0. {
                    for mark in self.truck_lots.values_mut() {mark.reduce(due,id,(*q-qty)/ *q,true);}
                    if id == "iron_ore" {
                        if let Some(mark) = &mut self.kryvyi { mark.take(due,*q-qty,qty,true); }
                    }
                    if let Some(m)=&mut self.manifest {
                        m.take(due,id,(*q-qty) / *q,mass,shift.as_mut().map(|s|&mut s.0));
                    }
                    *q-=qty; dock=(dock-qty*mass).max(0.);
                    unloaded += qty*mass;
                    input.hours=(input.hours-qty*mass*UNLOAD_HOURS_PER_TONNE).max(0.);
                    *received.entry(id.clone()).or_default()+=qty;
                }
            }
            goods.retain(|_,q|*q>0.);
        }
        self.arrivals.retain(|_,items|!items.is_empty());
        #[cfg(feature = "cycle-observer")]
        {
            observed.after_unload_dock_tonnes = dock;
            observed.after_unload_hours = input.hours;
        }
        // Replace only whole hours on the realised unloading shift. No extra
        // dock turns, district drivers, or service charges come with a hire.
        let worked = shift.map_or(0,|(s,offered,wage)| {
            let hours=(unloaded.min(self.unload_tonnes_per_shift).min(s.tonnes)*UNLOAD_HOURS_PER_TONNE) as u32;
            i64::from(offered.min(hours)).min(s.revenue/wage) as u32
        });
        if worked > 0 {
            input.hours = (input.hours + f64::from(worked)).min(available);
        }
        // Motor loads already reserved room behind all due unloads.
        dock=(dock-std::mem::take(&mut self.early_load)).max(0.);
        #[cfg(feature = "cycle-observer")]
        {
            observed.dispatch_dock_tonnes = dock;
            observed.dispatch_hours = input.hours;
        }
        // Keep FIFO across days. Within one vintage dispatch the short-lived
        // goods first, then short hauls: a graph/commodity ID isn't a priority.
        // Split a vintage's dock shift between eligible lots. Unused capacity
        // passes to the remaining lots; each cart still pays once for its load.
        let mut order = Vec::new();
        for (&origin, goods) in &self.origin {
            for (good, s) in goods {
                let Some(leg) = input.resources.collection_leg(origin, good) else {
                    #[cfg(feature = "cycle-observer")]
                    observed.origin(origin, good, s, None);
                    continue
                };
                #[cfg(feature = "cycle-observer")]
                observed.origin(origin, good, s, Some(leg));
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
            let Some(leg)=input.resources.collection_leg(origin, &good) else {continue};
            // No backlog can send more than the single installed well's
            // daily batch through the private crude connection.
            let dock_share = if input.resources.langkat_pipe(origin, &good) { dock_share.min(20.) } else { dock_share };
            #[cfg(feature = "cycle-observer")]
            let mut attempt = observed.goods.get_mut(&good).and_then(|row| row.origins.get_mut(&origin))
                .map(|lot| lot.attempt.insert(cycle::Attempt {
                    cash_centimes: cash, dock_share_tonnes: dock_share, hours: input.hours,
                    hours_per_tonne: leg.cart_hours(), centimes_per_tonne: leg.fee_per_tonne(),
                    ..Default::default()
                }));
            let Some(site_hours)=input.resources.district_budget(origin) else {continue};
            #[cfg(feature = "cycle-observer")]
            if let Some(a) = attempt.as_deref_mut() { a.site_hours = Some(*site_hours); }
            let stock=self.origin.get_mut(&origin).unwrap().get_mut(&good).unwrap();
            let mass=f64::from(catalog.commodities[catalog.indexes[&good]].unit_mass_kg)/1000.;
            let tonnes=dock_share.min(input.hours.min(*site_hours)/leg.cart_hours())
                .min(cash as f64/leg.fee_per_tonne());
            let qty=stock.units.min(tonnes/mass);
            if qty<=0. {continue}
            let tonnes=qty*mass;
            let charge=(tonnes*leg.fee_per_tonne()).ceil().max(1.) as i64;
            #[cfg(feature = "cycle-observer")]
            if let Some(a) = attempt.as_deref_mut() { a.quote_centimes = Some(charge); }
            if charge>cash {continue}
            let worked=tonnes*leg.cart_hours();
            *site_hours=(*site_hours-worked).max(0.); input.hours=(input.hours-worked).max(0.);
            cash-=charge; stock.units-=qty; dock=(dock-tonnes).max(0.);
            #[cfg(feature = "cycle-observer")]
            if let Some(a) = attempt {
                a.loaded_units = qty;
                if let Some(row) = observed.goods.get_mut(&good) {
                    row.loaded_units += qty;
                    row.fee_centimes += charge;
                }
            }
            // The residual lot rejoins the service queue behind origins that
            // have not had a cart yet. New output is folded into the same lot;
            // without rotation, a replenished first commodity can own every dock shift.
            stock.since=day;
            let due=day+leg.days();
            if good == "iron_ore" {
                if let Some(mark) = &mut self.kryvyi {
                    let kg = mark.pit_draw(origin,stock.units,qty);
                    if kg > 0 { ore_load = Some((due,kg)); }
                }
            }
            if let Some((minute,_))=carrier {
                self.manifest.get_or_insert_with(Default::default).add(due,&good,minute,qty,charge);
            }
            *self.arrivals.entry(due).or_default().entry(good).or_default()+=qty;
        }
        self.origin.retain(|_,stock|{stock.retain(|_,s|s.units>0.);!stock.is_empty()});
        let fee=opening-cash;
        if let (Some(mark), Some((due,kg)), Some((minute,account))) =
            (&mut self.kryvyi, ore_load, payment) {
            mark.paid(due,kg,minute,account,fee);
        }
        if let Some((minute,account))=carrier.filter(|_|fee>0) {
            let m=self.manifest.as_mut().expect("booked cart");
            if m.bills.insert(minute,Bill {account:account.into(),total:fee,closed:0}).is_some() {
                return Err(invalid("duplicate cart receipt"));
            }
        }
        if self.manifest.as_ref().is_some_and(|m|m.bills.is_empty()) {self.manifest=None;}
        self.remaining_dock=dock;
        self.paid_centimes=self.paid_centimes.checked_add(fee).ok_or_else(||invalid("short haul fee overflow"))?;
        Ok((fee,received,worked))
    }
}

impl MacroEconomy {
    pub(crate) fn retain_cart_receipts(&self, cutoff:i64, live:&mut crate::formal_ledger::Retention) {
        if self.inputs.industry_ore_origin {
            for row in self.shipments.values().chain(&self.last_arrivals).chain(&self.settled_cargo) {
                let Some(c) = &row.carriage else { continue };
                if let (Some(cart), Some([from,_])) = (&c.kryvyi, &c.stock_markets) {
                    cart.retain(cutoff, live, from);
                }
            }
        }
        for (center,node) in &self.local {
            if let Some(mark) = &node.short_legs.kryvyi { mark.retain(cutoff,live,center); }
            if let Some(port) = &node.susu { port.retain(cutoff, live); }
            if let Some(field) = &node.assam { field.retain(cutoff, live); }
            if let Some(pipe) = &node.balakhany { pipe.retain(cutoff, live); }
            if let Some(pipe) = &node.grozny_pipe { pipe.retain(super::grozny_pipe::GROZNY, cutoff, live); }
            if let Some(pipe) = &node.campina_pipe { pipe.retain(super::grozny_pipe::CAMPINA, cutoff, live); }
            if let Some(lot) = &node.yuzovka { lot.retain(cutoff, live); }
            if let Some(yard) = &node.yuzovka_coke { yard.retain(cutoff,live); }
            if let Some(m)=&node.short_legs.manifest {
                live.ids.extend(m.bills.range(..cutoff).map(|(&minute,_)|receipt(minute,center)));
            }
        }
    }

    pub(crate) fn legacy_unloading(&self, center:&str)->bool {
        self.local.get(center).is_some_and(|n|!n.short_legs.traced && n.short_legs.manifest.is_none())
    }

    // The physical order includes anonymous carts. They take their share of
    // the quay before later eligible consignments, but never fund a paid hour.
    pub(crate) fn funded_unloading(&self, center:&str, day:i64, account:&str, ledger:&Ledger)->(u32,i64) {
        let Some(node)=self.local.get(center) else {return (0,0)};
        let book=&node.short_legs;
        let Some(m)=&book.manifest else {return (0,0)};
        if book.last_day.is_none_or(|last|last>=day) {return (0,0);}
        let mut dock=node.warehouse.as_ref().map_or(0.,|w|w.transfer_tonnes());
        let mut shift=Shift::new(ledger,&self.markets[&node.unit].id,center,account);
        let mut total=0.;
        for (&due,goods) in book.arrivals.range(..=day) {
            for (good,&units) in goods {
                if dock<=0. {break;}
                let mass=f64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg)/1000.;
                let qty=units.min(dock/mass);
                total+=qty*mass;
                if let Some(parts)=m.shares.get(&due).and_then(|g|g.get(good)) {
                    shift.include(&m.bills,parts,(units-qty)/units,mass);
                }
                dock=(dock-qty*mass).max(0.);
            }
            if dock<=0. {break;}
        }
        ((shift.tonnes.min(total)*UNLOAD_HOURS_PER_TONNE) as u32,shift.revenue)
    }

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

    /// Daily surviving rubber and residual dock tonnes at one collection point.
    /// The first entry is tomorrow. Origin piles have no booked unloading date.
    pub(crate) fn rubber_cart_window(&self, center: &str, today: i64, days: usize)
        -> Option<Vec<(f64, f64)>> {
        let node = self.local.get(center)?;
        let book = &node.short_legs;
        if book.last_day != Some(today) || days == 0 || days > 120 { return None; }
        let capacity = book.unload_tonnes_per_shift.min(node.warehouse.as_ref()?.transfer_tonnes());
        if capacity <= 0. { return None; }
        let mut loads = book.arrivals.range(..=today.checked_add(days as i64)?)
            .flat_map(|(due, goods)| goods.iter().map(move |(good,q)| (*due, good, *q, 0_usize)));
        let mut next = loads.next();
        let mut window = Vec::with_capacity(days);
        for day in 1..=days {
            let mut room = capacity;
            let mut rubber = 0.;
            while let Some((due, good, units, aged)) = next {
                if due > today + day as i64 || room <= 0. { break; }
                let mass = f64::from(self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg) / 1000.;
                let rate = f64::from(super::warehouse::base_loss_bp(good)?) / 10_000.;
                let surviving = units * (1. - rate).powi((day - aged) as i32);
                let unload = surviving.min(room / mass);
                if good == "natural_rubber" { rubber += unload; }
                room = (room - unload * mass).max(0.);
                if unload < surviving {
                    next = Some((due, good, surviving - unload, day));
                    break;
                }
                next = loads.next();
            }
            window.push((rubber, room.min(book.remaining_dock)));
        }
        Some(window)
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
        ledger:&mut Ledger, carriers:&BTreeMap<String,String>, named:&BTreeMap<String,(String,u32,i64)>)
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
            let carrier = input.resources.short_leg_station().and_then(|s|carriers.get(s))
                .map(String::as_str).unwrap_or(TRANSPORT_ACCOUNT);
            let named_carrier=(carrier!=TRANSPORT_ACCOUNT && ledger.is_carrier_account(carrier))
                .then_some((minute,carrier));
            let shift=named.get(center).filter(|(account,hours,wage)|named_carrier.is_some()
                && account==carrier && *hours>0 && *wage>0)
                .map(|(_,hours,wage)|(Shift::new(ledger,&market.id,center,carrier),*hours,*wage));
            #[cfg(feature = "cycle-observer")]
            let mut observed = cycle::Shift::default();
            let (fee,received,worked)=plan.step_with_workers(day,dock,cash,&mut crews,&self.inputs,
                named_carrier,shift,Some((minute,carrier)),
                #[cfg(feature = "cycle-observer")] &mut observed,
            )?;
            if received.keys().any(|good|!node.goods.contains_key(good)||!market.commodities.contains_key(good)) {
                return Err(invalid("missing local delivery inventory"));
            }
            if fee>0 {
                if carrier==TRANSPORT_ACCOUNT {ledger.ensure_transport_account()?}
                ledger.transfer(&receipt(minute,center),
                    &Ledger::market_account_id(&market.id),carrier,fee,minute,"service_fee",center)?;
            }
            #[cfg(feature = "cycle-observer")]
            if !observed.goods.is_empty() {
                for (good, row) in &mut observed.goods {
                    row.tonnes_per_unit = self.inputs.indexes.get(good)
                        .and_then(|&i| self.inputs.commodities.get(i))
                        .map(|item| f64::from(item.unit_mass_kg) / 1000.);
                    row.unloaded_units = received.get(good).copied().unwrap_or_default();
                }
                eprintln!("{}", format!("CYCLE_HAUL {}", serde_json::json!({
                    "minute": minute, "day": day, "center": center, "market": market.id,
                    "unit": node.unit, "carrier": carrier, "available_centimes": cash,
                    "paid_centimes": fee, "remaining_centimes": cash - fee,
                    "dock_tonnes": dock, "hours": input.hours,
                    "early_load_tonnes": node.short_legs.early_load, "named_unload_hours": worked,
                    "remaining_dock_tonnes": plan.remaining_dock, "remaining_hours": crews.hours,
                    "shift": observed
                })));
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

mod seed;
mod yard;
