//! Two private field-to-refinery lines, each drawing on its own district's
//! shared deposit. Neither pipeline throughput nor regional output is stock.
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::{Ledger, PaymentLeg},
    formal_enterprise::IndustrialPlant, mineral_lifecycle::Deposit};
use serde::{Deserialize, Serialize};

const OIL: &str = "crude_petroleum";
pub(crate) const OWNER: &str = "firm:akhverdov_grozny";
pub(crate) const STEAUA: &str = "firm:steaua_campina";
#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub(crate) owner: &'static str,
    site: &'static str,
    cart: &'static str,
    prefix: &'static str,
    district: u16,
    anchor: [f64; 2],
    fire: u64,
    hands: i64,
}
// One eight-hour watch including pumping. Caspian rental allowance proxy,
// not measured Grozny fuel or a grant of startup oil.
pub(crate) const GROZNY: Field = Field {
    owner: OWNER, site: "site:akhverdov_field", cart: "site:akhverdov_ignition",
    prefix: "grozny", district: 982, anchor: [45.68,43.33], fire: 492, hands: 4,
};
// Steaua's Câmpina field (Gafiţa, 1899). Local direct pumping is documented
// in USGS 19-6C p.142. Romanian survey (1907), pp.29–30: one steam boiler
// estimated at 800 kg crude/24h in 1906. Eight hours rounded up, not a
// measured well rate. At least one mechanic plus the surface pump hand.
pub(crate) const CAMPINA: Field = Field {
    owner: STEAUA, site: "site:steaua_field", cart: "site:steaua_ignition",
    prefix: "campina", district: 7282, anchor: [25.74,45.13], fire: 267, hands: 1,
};
const LOT: u64 = 10_000;

impl Field {
    fn source(self, d: &Deposit) -> bool {
        d.discovered() && d.anchor() == self.anchor && d.opening_capacity_milli() > 0
    }
    pub(crate) fn pipe(self, node: &super::LocalMarket) -> Option<&Pipe> {
        if self.owner == STEAUA { node.campina_pipe.as_deref() } else { node.grozny_pipe.as_deref() }
    }
    pub(crate) fn slot(self, node: &mut super::LocalMarket) -> &mut Option<Box<Pipe>> {
        if self.owner == STEAUA { &mut node.campina_pipe } else { &mut node.grozny_pipe }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pipe {
    cart: i64, due: i64, cart_kg: u64, cart_wage: i64, purchase: i64, purchased: u64,
    last: i64, wage: i64, wages: i64, posts: i64, shifts: u64, gross: u64, sent: u64, transit: u64,
    fuel: f64, tank: f64, lost_fuel: f64, lost_tank: f64, issued: u64,
}

impl Pipe {
    pub(super) fn stock(&self, good: &str) -> f64 {
        if good == OIL { (self.tank + self.fuel) / 1000. } else { 0. }
    }
    pub(super) fn moving(&self) -> f64 {
        (if self.due > 0 {self.cart_kg} else {self.transit}) as f64 / 1000.
    }
    pub(crate) fn received(&self) -> i64 { self.tank.floor() as i64 }
    pub(crate) fn consume(&mut self, center: &str, kg:i64) {
        assert!((0..=self.received()).contains(&kg));
        #[cfg(test)]
        super::l1_split_ledger::mutation(Some(center),OIL,super::l1_split_ledger::Kind::Industry,
            kg as f64 / 1000.,self.stock(OIL));
        let _ = center;
        self.tank -= kg as f64;
        self.issued += kg as u64;
    }
    pub(super) fn storage_loss(&mut self, rate:f64) -> f64 {
        let (a,b) = (self.fuel * rate,self.tank * rate);
        self.fuel -= a;
        self.tank -= b;
        self.lost_fuel += a;
        self.lost_tank += b;
        (a+b)/1000.
    }
    pub(super) fn retain(&self, line:Field, cutoff:i64, live:&mut crate::formal_ledger::Retention) {
        if self.cart < cutoff {
            live.ids.insert(format!("private-wage:{}:{}",line.cart,self.cart));
            live.ids.insert(format!("{}-oil:{}",line.prefix,self.cart));
        }
        if self.last > 0 && self.last < cutoff {
            live.ids.insert(format!("private-wage:{}:{}",line.site,self.last));
        }
    }
    pub(crate) fn issued(&self) -> u64 { self.issued }
    // Only an actual eight-hour service position wears fittings. Relief
    // workers share that position. The startup cart has no well machinery.
    pub(crate) fn paid_posts(&self, minute:i64) -> i64 {
        if self.last == minute && self.shifts > 0 {self.posts} else {0}
    }
    pub(super) fn valid(&self, line:Field, center:&str, now:i64, ledger:&Ledger, mine:Option<&Deposit>, market:&str) -> bool {
        let Some(owner) = ledger.default_account(line.owner) else { return false };
        let fire = line.fire;
        let paid = |site:&str, t:i64, amount:i64| {
            let id = format!("private-wage:{site}:{t}");
            t > 0 && t <= now && t % MINUTES_PER_DAY == 0 && amount > 0
                && ledger.payment_minute(&id) == Some(t)
                && ledger.has_payment(&id,owner.account_id,&format!("account:cohort:producers:{center}:0"),amount,"wage",site)
        };
        let goods = format!("{}-oil:{}",line.prefix,self.cart);
        let pending = if self.due > 0 { self.cart_kg } else { 0 };
        paid(line.cart,self.cart,self.cart_wage) && self.purchase > 0
            && ledger.payment_minute(&goods) == Some(self.cart)
            && ledger.has_payment(&goods,owner.account_id,&Ledger::market_account_id(market),self.purchase,"goods",center)
            && (1..=fire+1).contains(&self.cart_kg)
            && self.purchased >= fire+1 && self.purchased <= ((self.cart/MINUTES_PER_DAY) as u64).saturating_mul(fire+1)
            && (self.due == 0 || self.due > self.cart && self.due % MINUTES_PER_DAY == 0
                && self.last < self.cart && self.transit == 0)
            && self.shifts < (now/MINUTES_PER_DAY) as u64
            && self.sent >= self.shifts && self.sent <= self.shifts.saturating_mul(LOT)
            && self.transit <= self.sent.min(LOT)
            && self.gross >= self.sent && (self.shifts.saturating_mul(fire)..=self.shifts.saturating_mul(fire+1))
                .contains(&(self.gross-self.sent))
            && self.wages >= self.wage.saturating_add(self.cart_wage)
            && (if self.shifts == 0 { self.last == 0 && self.wage == 0 && self.posts == 0 }
                else { self.last != self.cart && self.posts > line.hands
                    && i128::from(self.posts)*8 <= i128::from(self.wage)*1000
                    && paid(line.site,self.last,self.wage)
                    && self.shifts < (self.last/MINUTES_PER_DAY) as u64 })
            && mine.is_some_and(|d| line.source(d) && self.gross <= d.extracted_milli())
            && [self.fuel,self.tank,self.lost_fuel,self.lost_tank].iter().all(|n| n.is_finite() && *n>=0.)
            && self.fuel + (pending as f64) < (fire+2) as f64
            && (self.tank+self.lost_tank+self.issued as f64+self.transit as f64-self.sent as f64).abs() < 1e-6
            && (self.fuel+self.lost_fuel+pending as f64+self.shifts as f64*fire as f64
                -self.purchased as f64-(self.gross-self.sent) as f64).abs() < 1e-6
    }
}

pub(crate) struct Before { ordered:f64, next:f64, bids:usize }

impl super::MacroEconomy {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn work_field_pipe(&mut self, line:Field, before:Before, a:&super::PlantAssessment,
        plant:&IndustrialPlant, incoming:f64, minute:i64, ledger:&mut Ledger, input:&mut super::LocalInputs,
        bp:u16, watches:i64, hours:f64, adults:i64) -> std::io::Result<(i64,i64,f64)> {
        let enabled = if line.owner == STEAUA {
            self.inputs.industry_campina_pipe && plant.campina_site()
        } else { self.inputs.industry_grozny_pipe && plant.grozny_site() };
        let fire = line.fire;
        let center = a.center.as_str();
        let field = plant.district_id;
        let account = plant.account();
        let market = self.markets[&plant.polity].id.clone();
        let seller = Ledger::market_account_id(&market);
        let quote = || -> Option<_> {
            let [m] = a.missing_materials.as_slice() else { return None };
            if !enabled || plant.firm() != line.owner || plant.unclassified_still_batches != 1
                || m.good != OIL || m.required_milli != LOT as i64 || plant.inputs.get(OIL) != Some(&m.required_milli)
                || !a.commissioned_batches.is_some_and(|n|n > 0) || a.labor_batches <= 0 || watches <= 0
                || a.replacement_margin <= 0. || a.rounded_surplus < 0
                || !a.available_cash.is_some_and(|cash|cash >= a.required_cash)
                || !incoming.is_finite() || incoming < 0. || !line.source(self.minerals.get(line.district,OIL)?) { return None; }
            let node = self.local.get(center)?;
            let pipe = line.pipe(node);
            if pipe.is_some_and(|p|p.last >= minute || p.cart >= minute || p.moving() > 0.) { return None; }
            let held = pipe.map_or(0.,|p|p.fuel);
            let cart = if held < fire as f64 { ((fire+1) as f64-held).ceil() as u64 } else {0};
            let row = node.goods.get(OIL)?;
            let current = self.pipe_before(center);
            let available = (row.inventory * 1000.).floor() as i64;
            let supplied = m.reserve_milli.checked_add(available.max(m.local_milli))?
                .checked_add((incoming*1000.).ceil() as i64)?;
            if supplied >= m.required_milli { return None; }
            let net = (m.required_milli-supplied) as u64;
            let tonnes = net as f64 / 1000.;
            if net > LOT || current.ordered-before.ordered + 1e-9 < tonnes
                || current.next-before.next + 1e-9 < tonnes || self.free_indoor_tonnes(center)? < tonnes { return None; }
            // Rehearse the same shared slot even before paying a cart. No
            // resources or labor on this copy survive a startup delivery.
            let gross = net + ((fire+1) as f64 - (held + cart as f64 - fire as f64)).ceil() as u64;
            let units = gross as f64 / 1000.;
            let (i,rate) = self.inputs.primary_labor(&self.inputs.countries[&node.unit],OIL)?;
            if !input.resources.is_mineral(i) || input.resources.named_lift_cost(field,i,units) != [0;2] {return None;}
            let prior = |r:&super::resources::ResourceDay|r.mine_lots().into_iter()
                .find(|&(id,index,_)| id == field && index == i).map_or(0,|(_,_,kg)|kg);
            let mut draw = input.resources.clone();
            let field_hours = *draw.district_budget(field)?;
            let (taken,worked) = draw.extract_staffed_shift(i,units,rate,field,hours,false,0.);
            if (taken-units).abs() > 1e-9 || prior(&draw).checked_sub(prior(&input.resources)) != Some(gross)
                || !worked.is_finite() || worked <= 0. {return None;}
            // Mine productivity plus a separate surface pump attendant.
            let posts = ((worked/8.).ceil() as i64).max(line.hands)+1;
            let need = posts as f64 * 8.;
            let left = draw.district_budget(field)?;
            if *left < need-worked || hours < need || adults < posts*watches {return None;}
            *left -= need-worked;
            let pay = self.pm_wages(center,"oil_well",bp);
            let basic = i64::from(pay("laborer",None)?);
            let skilled = i64::from(pay("skilled_worker",None)?);
            let wage = ((posts-2)*basic + 2*skilled).checked_mul(8)?.checked_add(999)? / 1000;
            let mut cart_time = 0.;
            let mut cart_pay = 0;
            let mut due = 0;
            let fuel = if cart == 0 { None } else {
                let q = cart as f64/1000.;
                let prior_commit = self.industrial_orders.get(center)?.get(OIL)?;
                if !node.short_legs.started() || node.short_legs.remaining_dock < q
                    || row.inventory < q + (before.ordered-prior_commit.taken).max(0.) {return None;}
                let leg = input.resources.short_leg(field)?;
                cart_time = q*(leg.cart_hours()+0.25);
                cart_pay = (cart_time*basic as f64/1000.).ceil() as i64;
                due = minute.checked_add(leg.days().checked_mul(MINUTES_PER_DAY)?)?;
                let ticket = self.retail_quote(&plant.polity,center,OIL,cart as i64,row.price_centimes).ok()?;
                if cart_time > 8. || cart_time > hours || cart_time > field_hours
                    || cart_pay <= 0 || ticket.amount_centimes <= 0
                    || ledger.room_for_receipt(&seller).unwrap_or(0) < ticket.amount_centimes {return None;}
                Some((ticket,row.price_centimes))
            };
            let cost = wage.checked_add(cart_pay)?.checked_add(fuel.as_ref().map_or(0,|(t,_)|t.amount_centimes))?;
            if wage <= 0 || ((ledger.operating_cash(&account,line.owner)-cost) as f64) < a.required_cash
                || ledger.room_for_receipt(&format!("account:cohort:producers:{center}:0")).unwrap_or(0) < cost
                || cost as f64 >= row.input_price()*tonnes {return None;}
            Some((net,gross,posts,need,wage,draw,fuel,cart,cart_time,cart_pay,due))
        };
        let Some((net,gross,posts,need,wage,draw,fuel,cart,cart_time,cart_pay,due)) = quote()
            else {return Ok((0,0,0.))};
        let (site,pay,people,positions,time) = if cart > 0 {
            (line.cart,cart_pay,1,0,cart_time)
        } else { (line.site,wage,posts*watches,posts,need) };
        let wages = line.pipe(&self.local[center]).map_or(0,|p|p.wages)
            .checked_add(pay).ok_or_else(||crate::formal_save::invalid("oilfield wage overflow"))?;
        let purchase = if let Some((ticket,price)) = fuel {
            self.sell_existing_stock(&plant.polity,&market,ticket,price,|amount|ledger.batch_payment(
                &format!("{}-start:{minute}",line.prefix), &[PaymentLeg {id:&format!("{}-oil:{minute}",line.prefix),
                    from:&account,to:&seller,amount,kind:"goods",reference:center}],minute,&Default::default()))?.0
        } else {0};
        let node = self.local.get_mut(center).unwrap();
        node.fund_owner_wages(ledger,center,minute,&account,line.owner,site,0,pay)?;
        let slot = if line.owner == STEAUA { &mut node.campina_pipe } else { &mut node.grozny_pipe };
        let p = slot.get_or_insert_with(Box::default);
        p.wages = wages;
        if cart > 0 {
            let units = cart as f64/1000.;
            node.short_legs.remaining_dock -= units;
            *input.resources.district_budget(field).unwrap() -= cart_time;
            #[cfg(test)] {
                super::l1_split_ledger::reclassify_spot(center,OIL,units);
                super::l1_split_ledger::private_oil_leg(center,true,units,node.goods[OIL].inventory+units);
            }
            p.cart = minute;
            p.cart_kg = cart;
            p.purchased += cart;
            p.purchase = purchase;
            p.due = due;
            p.cart_wage = pay;
        } else {
            let units = net as f64 / 1000.;
            #[cfg(test)] {
                use super::l1_split_ledger::{mutation,Kind,private_oil_leg};
                mutation(Some(center),OIL,Kind::Industry,fire as f64/1000.,p.stock(OIL));
                let left = p.stock(OIL)-fire as f64/1000.;
                mutation(Some(center),OIL,Kind::Primary,gross as f64/1000.,left);
                private_oil_leg(center,true,units,left+gross as f64/1000.);
            }
            p.fuel -= fire as f64;
            p.fuel += (gross-net) as f64;
            p.transit = net;
            p.sent += net;
            p.gross += gross;
            p.last = minute;
            p.shifts += 1;
            p.wage = pay;
            p.posts = posts;
            input.resources = draw;
            let order = self.industrial_orders.get_mut(center).unwrap().get_mut(OIL).unwrap();
            order.ordered = (order.ordered-units).max(before.ordered);
            order.next_batch = (order.next_batch-units).max(before.next);
            if let Some(b) = self.industrial_bids.get_mut(center).and_then(|m|m.get_mut(OIL))
                .and_then(|v|v.get_mut(before.bids)) {
                let days = self.inputs.commodities[self.inputs.indexes[OIL]].target_stock_days.clamp(1.,7.);
                b.units_per_day = (b.units_per_day-units/days).max(0.);
            }
        }
        *self.industrial_hours.entry(center.into()).or_default() += time;
        self.record_factory_shift(center,site,Default::default(),time,0.);
        Ok((people,positions,time))
    }

    pub(crate) fn pipe_before(&self, center:&str) -> Before {
        let prior = self.industrial_orders.get(center).and_then(|m|m.get(OIL)).copied().unwrap_or_default();
        Before { ordered:prior.ordered, next:prior.next_batch,
            bids:self.industrial_bids.get(center).and_then(|m|m.get(OIL)).map_or(0,Vec::len) }
    }

    pub(crate) fn receive_field_pipe(&mut self, line:Field, minute:i64) {
        let Some((center,p)) = self.local.iter().find_map(|(k,n)|Some((k,line.pipe(n)?))) else {return};
        if p.moving() <= 0. || (if p.due > 0 {p.due} else {p.last + MINUTES_PER_DAY}) > minute
            || self.free_indoor_tonnes(center).unwrap_or(0.) < p.moving() { return; }
        let center = center.clone();
        let p = line.slot(self.local.get_mut(&center).unwrap()).as_mut().unwrap();
        #[cfg(test)]
        super::l1_split_ledger::private_oil_leg(&center,false,p.moving(),p.stock(OIL));
        if p.due > 0 { p.fuel += p.cart_kg as f64; p.due = 0; }
        else { p.tank += p.transit as f64; p.transit = 0; }
    }
}
