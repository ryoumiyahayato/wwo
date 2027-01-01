//! The Digboi siding has no saleable market inventory. A tank wagon is
//! released to the Margherita receivers only against the paid railway bill.
mod makum;
pub(crate) mod lease;

use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::{Ledger, PaymentLeg, TRANSPORT_ACCOUNT},
    formal_save::invalid,
    transport::operations::{Operations, Traffic},
};
use serde::{Deserialize, Serialize};
use std::io;

pub(crate) const FIELD: &str = "hub:cshapes_gw_750:digboi";
pub(crate) const STILL: &str = "hub:cshapes_gw_750:margherita";
pub(crate) const RAIL: &str = "rail:in_digboi__in_margherita";
// Indian Oil, https://iocl.com/mediadetails/11387. Approximate separation
// only. Neither this distance nor the historic wagons allocate train slots.
pub(crate) const MILES: u32 = 10;
const OWNER: &str = "firm:assam_margherita";
pub(crate) const CENTER: &str = "market:center:hub:cshapes_gw_750:margherita";
const SITE: &str = "site:assam_digboi";
const LOAD: f64 = 6.666;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldBook {
    shifts: u64,
    last_minute: Option<i64>,
    last_wage: i64,
    wages: i64,
    waiting_kg: f64,
    lost_kg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rail: Option<Box<Rail>>,
}

impl FieldBook {
    pub(super) fn retain(&self, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        if let Some(rail) = &self.rail { rail.retain(live); }
        if let Some(t) = self.last_minute.filter(|&t| t < cutoff) {
            live.ids.insert(format!("private-wage:{SITE}:{t}"));
        }
    }

    pub(super) fn stock(&self, good: &str) -> f64 {
        if good == OIL { (self.waiting_kg + self.rail.as_ref().map_or(0., |r| r.tank_kg)) / 1000. } else { 0. }
    }

    pub(super) fn storage_loss(&mut self, rate: f64) -> f64 {
        let mut loss = self.waiting_kg * rate;
        self.waiting_kg -= loss;
        if let Some(r) = self.rail.as_mut() {
            let spoiled = r.tank_kg * rate;
            r.tank_kg -= spoiled;
            r.tank_loss += spoiled;
            loss += spoiled;
        }
        self.lost_kg += loss;
        loss / 1000.
    }

    pub(super) fn valid(&self, now: i64, ledger: &Ledger, enabled: bool, extracted: u64) -> bool {
        let moved = self.rail.as_ref().map_or(0., |r| r.tank_kg + r.consumed as f64 + r.loaded() as f64);
        if self.rail.is_some() && (!enabled || self.shifts == 0 || !moved.is_finite()) { return false; }
        if ![self.waiting_kg, self.lost_kg].iter().all(|&n| n.is_finite() && n >= 0.)
            || self.shifts.checked_mul(6666).is_none_or(|kg| kg > extracted)
            || (self.waiting_kg + self.lost_kg + moved - self.shifts as f64 * 6666.).abs() > 1e-6 {
            return false;
        }
        let Some(minute) = self.last_minute else {
            return self.shifts == 0 && self.last_wage == 0 && self.wages == 0
                && self.waiting_kg == 0. && self.lost_kg == 0.;
        };
        let id = format!("private-wage:{SITE}:{minute}");
        minute > 0 && minute <= now && minute % MINUTES_PER_DAY == 0
            && (1..=(minute / MINUTES_PER_DAY) as u64).contains(&self.shifts)
            && self.last_wage > 0 && self.wages >= self.last_wage
            && ledger.payment_minute(&id) == Some(minute)
            && ledger.default_account(OWNER).is_some_and(|account| ledger.has_payment(&id,
                account.account_id, &format!("account:cohort:producers:{CENTER}:0"), self.last_wage, "wage", SITE))
    }
}

impl super::MacroEconomy {
    pub(crate) fn validate_assam_train(&self, operations:&Operations, ledger:&Ledger, now:i64) -> io::Result<()> {
        if !self.inputs.industry_assam_rail { return Ok(()); }
        let fail = || invalid("invalid Digboi tank working or missing original receipt");
        let book = self.local.get(CENTER).and_then(|n| n.assam.as_deref()).ok_or_else(fail)?;
        let mut live = operations.reservation_ids().filter(|&id| operations.plan(id)
            .is_some_and(|p| p.route().legs.iter().any(|l| l.segment_id == RAIL)));
        if live.next() != book.reservation() || live.next().is_some() { return Err(fail()); }
        let Some(r) = book.rail.as_deref() else { return Ok(()) };
        if r.active.is_none() && r.last.is_none()
            || ![r.tank_kg,r.tank_loss].iter().all(|n| n.is_finite() && *n >= 0.)
            || r.tank_loss > book.lost_kg + 1e-6
            || (r.tank_kg + r.tank_loss + r.consumed as f64 - r.received as f64).abs() > 1e-6
            || r.last.is_some() != (r.received > 0) || r.last.as_ref().is_some_and(|w| u64::from(w.kg) > r.received)
        { return Err(fail()); }
        let payer = ledger.default_account(OWNER).ok_or_else(fail)?.account_id;
        let seller = Ledger::market_account_id(&self.markets["cshapes_gw_750"].id);
        let worker = format!("account:cohort:producers:{CENTER}:0");
        let paid = |id:String, at:i64, to:&str, amount:i64, kind:&str, reference:&str| {
            at > 0 && at <= now && at % MINUTES_PER_DAY == 0 && amount > 0
                && ledger.payment_minute(&id) == Some(at)
                && ledger.has_payment(&id,payer,to,amount,kind,reference)
        };
        let ticket = |t:&Ticket, active:bool, from:&str, to:&str, kg:u32| {
            operations.issued_reservation(t.id)
                && paid(format!("carriage:{}",t.id), t.minute, TRANSPORT_ACCOUNT,t.fare,"freight",&bill(kg))
                && if active {
                    operations.traffic(t.id) == Some(Traffic::Trade) && operations.plan(t.id).is_some_and(|p|
                        p.route().from == from && p.route().to == to && p.first_departure_minute() == t.minute
                        && p.fare_centimes() == t.fare && p.load_units() == 7)
                } else { operations.plan(t.id).is_none() }
        };
        let mut prior = (0,0);
        for (w,closed) in r.last.iter().map(|w| (w,true)).chain(r.active.iter().map(|w| (w,false))) {
            if w.empty.minute <= prior.0 || w.empty.id <= prior.1 || closed != w.unloaded.is_some()
                || !ticket(&w.empty,w.loaded.is_none(),STILL,FIELD,0)
                || !paid(format!("assam-coal:{}",w.empty.id),w.empty.minute,&seller,w.coal_cost,"goods",CENTER)
            { return Err(fail()); }
            if let Some(t) = &w.loaded {
                if t.id <= w.empty.id || t.minute <= w.empty.minute || w.return_coal_kg != 0
                    || !(1..=6666).contains(&w.kg) || !ticket(t,!closed,FIELD,STILL,w.kg)
                    || !paid(format!("private-wage:{LOADING}:{}",t.minute),t.minute,&worker,w.load_pay,"wage",LOADING)
                { return Err(fail()); }
                if let Some((at,pay)) = w.unloaded {
                    if at <= t.minute || !paid(format!("private-wage:{RECEIVING}:{at}"),at,&worker,pay,"wage",RECEIVING) {
                        return Err(fail());
                    }
                    prior = (at,t.id);
                }
            } else if closed || w.kg != 0 || w.load_pay != 0 || w.return_coal_kg != ONE_WAY { return Err(fail()); }
        }
        Ok(())
    }

    pub(crate) fn settle_assam_well(&mut self, ledger: &mut Ledger, minute: i64,
        plant: &crate::formal_enterprise::IndustrialPlant, inputs: &mut super::LocalInputs,
        available: &mut f64, workers: &mut (i64,i64,i64), local: [i64;2],
        watches: i64, certified_only: bool, wage_bp: u16, incoming: f64, own_order_kg: Option<i64>,
    ) -> io::Result<i64> {
        const GOOD: &str = "crude_petroleum";
        if !self.inputs.industry_assam || !plant.assam_site() || !inputs.resources.named_oil_only()
            || minute <= 0 || minute % MINUTES_PER_DAY != 0 || watches < 1 { return Ok(0); }
        let node = &self.local[CENTER];
        let book = node.assam.as_deref().ok_or_else(|| invalid("missing Digboi book"))?;
        // The contracted train is private and absent from the public inbound
        // book. A paid loading moves oil out of waiting, unloading out of rolling.
        let open = own_order_kg.map_or_else(|| self.industrial_orders.get(CENTER)
            .and_then(|goods| goods.get(GOOD)).map_or(0., |o| (o.ordered - o.taken).max(0.)),
            |kg| kg as f64 / 1000.);
        let covered = node.bulk_inventory(GOOD) + incoming + book.stock(GOOD) + book.rolling();
        if book.last_minute.is_some_and(|t| t >= minute)
            || open <= covered || own_order_kg.is_some() && (!covered.is_finite() || open - covered < 0.001 - 1e-9)
            || self.free_indoor_tonnes(CENTER).unwrap_or(0.) < LOAD { return Ok(0); }
        let method = plant.assam_field()?;
        let posts = method.crew() * watches;
        let adults = workers.0.min(local[0]).min(posts);
        let undocumented = posts - adults;
        let eligible = if certified_only { 0 } else { workers.1.min(local[1]) };
        if undocumented > eligible { return Ok(0); }
        let i = self.inputs.indexes[GOOD];
        if !inputs.resources.is_mineral(i)
            || inputs.resources.named_lift_cost(plant.district_id, i, LOAD) != [0;2] { return Ok(0); }
        let nominal = method.crew() as f64 * f64::from(method.hours_per_worker);
        let mut resources = inputs.resources.clone();
        let (taken, hours) = resources.extract_staffed_shift(i, LOAD, nominal / LOAD,
            plant.district_id, *available, false, 0.);
        if (taken - LOAD).abs() > 1e-9 || hours <= 0. || hours > *available { return Ok(0); }
        let mined = |r: &super::resources::ResourceDay| r.mine_lots().into_iter()
            .find(|&(district, good, _)| district == plant.district_id && good == i)
            .map_or(0, |(_,_,kg)| kg);
        if mined(&resources).checked_sub(mined(&inputs.resources)) != Some(6666) { return Ok(0); }
        let wage = {
            let rates = self.pm_wages(CENTER, "oil_well", wage_bp);
            let mut ticks = 0i64;
            for post in &method.labor {
                let rate = rates(&post.occupation_id, post.skill_id.as_deref())
                    .ok_or_else(|| invalid("missing Digboi wage rate"))?;
                ticks += i64::from(rate) * i64::from(post.workers) * i64::from(method.hours_per_worker);
            }
            ((ticks as f64 * (hours / nominal).max(1.)) / 1000.).ceil() as i64
        };
        let payer = plant.account();
        if wage <= 0 || ledger.operating_cash(&payer, OWNER) < wage
            || ledger.room_for_receipt(&format!("account:cohort:producers:{CENTER}:0")).unwrap_or(0) < wage {
            return Ok(0);
        }
        let wages = book.wages.checked_add(wage).ok_or_else(|| invalid("Digboi wage overflow"))?;
        let node = self.local.get_mut(CENTER).unwrap();
        node.fund_owner_wages(ledger, CENTER, minute, &payer, OWNER, SITE, 0, wage)?;
        let book = node.assam.as_mut().unwrap();
        #[cfg(test)]
        super::l1_split_ledger::mutation(Some(CENTER), GOOD, super::l1_split_ledger::Kind::Primary,
            LOAD, book.stock(GOOD));
        book.shifts += 1;
        book.last_minute = Some(minute);
        book.last_wage = wage;
        book.wages = wages;
        book.waiting_kg += 6666.;
        inputs.resources = resources;
        workers.0 -= adults;
        workers.1 -= undocumented;
        *available -= hours;
        *self.industrial_hours.entry(CENTER.into()).or_default() += hours;
        self.record_factory_shift(CENTER, SITE, Default::default(), hours, 0.);
        Ok(posts)
    }
}

impl super::MacroEconomy {
    // The source shelves were already priced after opening subscriptions.
    // Leave incompatible lots in place. Move only whole milli-units.
    pub(crate) fn split_regional_stock(&mut self, center: &str, donors: &[(String,u64,u64)],
        class_shares: &std::collections::BTreeMap<String, [(u64,u64);5]>,
        cash: &mut std::collections::BTreeMap<String,[i64;5]>) -> io::Result<()> {
        let mut new = self.local.remove(center).ok_or_else(|| invalid("missing regional warehouse"))?;
        if new.residents_served != 0. || new.goods.values().any(|g| g.inventory != 0.)
            || new.producer_cash != 0. || cash.get(center) != Some(&[0;5]) || donors.is_empty() {
            return Err(invalid("invalid regional warehouse opening"));
        }
        let mut balances = [0i64;5];
        for (good, dest) in &mut new.goods {
            let reference = self.local[&donors[0].0].goods[good];
            if !donors.iter().all(|(key,_,_)| {
                let row = self.local[key].goods[good];
                row.price_ticks() == reference.price_ticks() && row.input_price() == reference.input_price()
                    && row.manufactured_here == reference.manufactured_here
            }) { continue; }
            dest.price_centimes = reference.price_centimes;
            dest.precise_price = reference.precise_price;
            dest.ask_cap_centimes = reference.ask_cap_centimes;
            dest.landed_unit_cost = reference.landed_unit_cost;
            dest.manufactured_here = reference.manufactured_here;
            for (key, moved, total) in donors {
                let row = self.local.get_mut(key).unwrap().goods.get_mut(good).unwrap();
                let share = *moved as f64 / *total as f64;
                let units = ((row.inventory * share * 1000.).floor() / 1000.).min(row.inventory);
                row.inventory -= units;
                dest.inventory += units;
                for (from, to) in [(&mut row.produced, &mut dest.produced), (&mut row.demanded, &mut dest.demanded),
                    (&mut row.consumed, &mut dest.consumed), (&mut row.unmet, &mut dest.unmet),
                    (&mut row.imports, &mut dest.imports), (&mut row.exports, &mut dest.exports)] {
                    let amount = *from * share;
                    *from -= amount;
                    *to += amount;
                }
            }
        }
        for (key, moved, total) in donors {
            let source = self.local.get_mut(key).unwrap();
            if *moved > *total || source.unit != new.unit || source.residents_served != *total as f64 {
                return Err(invalid("invalid regional warehouse transfer"));
            }
            let industry = self.inputs.countries[&source.unit].industry;
            let slots = super::warehouse::Warehouse::open(*moved, industry).capacity_slots - 25.;
            source.warehouse.as_mut().unwrap().capacity_slots -= slots;
            new.warehouse.as_mut().unwrap().capacity_slots += slots;
            source.residents_served -= *moved as f64;
            new.residents_served += *moved as f64;
            let float = (source.producer_cash * (*moved as f64 / *total as f64)).floor();
            source.producer_cash -= float;
            new.producer_cash += float;
            new.split_assam_reserves(source, *moved as f64 / *total as f64, class_shares[key]);
            for ((from, to), (people, all)) in cash.get_mut(key).unwrap().iter_mut().zip(&mut balances).zip(class_shares[key]) {
                let value = (i128::from(*from) * i128::from(people) / i128::from(all)) as i64;
                *from -= value;
                *to = to.checked_add(value).ok_or_else(|| invalid("regional opening cash overflow"))?;
            }
        }
        cash.insert(center.into(), balances);
        self.local.insert(center.into(), new);
        Ok(())
    }
}

const OIL: &str = "crude_petroleum";
const LOADING: &str = "site:assam_digboi_loading";
const RECEIVING: &str = "site:assam_margherita_receiving";
// D.S. 1899, Appendix 25 p.275 col.14. 55.25 lb/train-mile × 10 miles,
// rounded up. Both legs use the same steam-coal equivalent, including empty.
const ONE_WAY: i64 = 251;

fn bill(kg: u32) -> String {
    if kg == 0 { format!("{RAIL}:empty:coal:{}",2*ONE_WAY) }
    else { format!("{RAIL}:{OIL}:{kg}") }
}

// Existing dock assumption, 0.25 hours per tonne at each end. Each crew
// receives one whole-centime invoice at the current local hourly rate.
fn handling_pay(rate: u32, kg: u32) -> i64 {
    (i64::from(rate)*i64::from(kg)+3_999_999)/4_000_000
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ticket { id: u64, minute: i64, fare: i64 }

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Working {
    empty: Ticket,
    coal_cost: i64,
    return_coal_kg: i64,
    loaded: Option<Ticket>,
    kg: u32,
    load_pay: i64,
    unloaded: Option<(i64,i64)>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rail {
    active: Option<Working>,
    last: Option<Working>,
    received: u64,
    tank_kg: f64,
    tank_loss: f64,
    consumed: u64,
}

impl Rail {
    fn loaded(&self) -> u32 { self.active.as_ref().map_or(0, |w| w.kg) }
    fn retain(&self, live: &mut crate::formal_ledger::Retention) {
        for w in self.active.iter().chain(&self.last) {
            live.ids.insert(format!("assam-coal:{}", w.empty.id));
            live.ids.insert(format!("carriage:{}", w.empty.id));
            if let Some(t) = &w.loaded {
                live.ids.insert(format!("carriage:{}", t.id));
                live.ids.insert(format!("private-wage:{LOADING}:{}", t.minute));
            }
            if let Some((minute,_)) = w.unloaded {
                live.ids.insert(format!("private-wage:{RECEIVING}:{minute}"));
            }
        }
    }
}

impl FieldBook {
    pub(super) fn reservation(&self) -> Option<u64> {
        let w = self.rail.as_ref()?.active.as_ref()?;
        Some(w.loaded.as_ref().unwrap_or(&w.empty).id)
    }
    pub(super) fn rolling(&self) -> f64 { self.rail.as_ref().map_or(0., |r| f64::from(r.loaded()) / 1000.) }
    pub(crate) fn received_stock(&self) -> i64 { self.rail.as_ref().map_or(0, |r| r.tank_kg.floor() as i64) }
    pub(crate) fn charge_still(&mut self, kg: i64) {
        if kg <= 0 { return; }
        assert!(kg <= self.received_stock());
        let rail = self.rail.as_mut().unwrap();
        #[cfg(test)]
        super::l1_split_ledger::mutation(Some(CENTER),OIL,super::l1_split_ledger::Kind::Industry,kg as f64/1000.,rail.tank_kg/1000.);
        rail.tank_kg -= kg as f64;
        rail.consumed += kg as u64;
    }
}

impl super::MacroEconomy {
    pub(crate) fn assam_working(&mut self, rail: &mut Operations, ledger: &mut Ledger, minute: i64,
        plant: &crate::formal_enterprise::IndustrialPlant, inputs: &mut super::LocalInputs,
        available: &mut f64, workers: &mut (i64,i64,i64), local: &mut [i64;2],
        certified_only: bool, wage_bp: u16,
    ) -> io::Result<i64> {
        if !self.inputs.industry_assam_rail || !plant.assam_site() || minute <= 0
            || minute % MINUTES_PER_DAY != 0 { return Ok(0); }
        let account = plant.account();
        let cash = ledger.operating_cash(&account,OWNER);
        let node = &self.local[CENTER];
        let book = node.assam.as_deref().unwrap();
        let wagons = book.rail.as_deref();
        let waiting = book.waiting_kg.floor().min(6666.) as u32;
        let Some(w) = wagons.and_then(|r| r.active.as_ref()) else {
            if waiting == 0 || wagons.and_then(|r| r.last.as_ref()?.unloaded).is_some_and(|(t,_)| t >= minute) {
                return Ok(0);
            }
            let Some(plan) = rail.assam_train(false,minute) else { return Ok(0) };
            let Some(back) = rail.assam_train(true,minute) else { return Ok(0) };
            let reserve = self.industrial_orders.get(CENTER).and_then(|m| m.get("coal"))
                .map_or(0., |o| (o.ordered-o.taken).max(0.));
            let row = &node.goods["coal"];
            if node.bulk_inventory("coal") < reserve + (2*ONE_WAY) as f64/1000. { return Ok(0); }
            let price = row.price_centimes;
            let quote = self.retail_quote(&plant.polity,CENTER,"coal",2*ONE_WAY,price)?;
            let coal_cost = quote.amount_centimes;
            let fare = plan.fare_centimes();
            let market = self.markets[&plant.polity].id.clone();
            let seller = Ledger::market_account_id(&market);
            let rate = self.pm_wages(CENTER,"oil_refinery",wage_bp)("laborer",None).unwrap_or(0);
            let pay = handling_pay(rate,waiting);
            if coal_cost <= 0 || pay <= 0 || fare <= 0 || back.fare_centimes() <= 0
                || cash < coal_cost.saturating_add(fare).saturating_add(back.fare_centimes()).saturating_add(2*pay)
                || ledger.room_for_receipt(&seller).unwrap_or(0) < coal_cost { return Ok(0); }
            ledger.ensure_transport_account()?;
            if ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0) < fare { return Ok(0); }
            let booking = rail.prepare_trade(plan)?;
            let id = booking.id();
            self.sell_existing_stock(&plant.polity,&market,quote,price,|cost| {
                ledger.batch_payment(&format!("assam-empty:{id}"), &[
                    PaymentLeg {id:&format!("assam-coal:{id}"),from:&account,to:&seller,amount:cost,kind:"goods",reference:CENTER},
                    PaymentLeg {id:&format!("carriage:{id}"),from:&account,to:TRANSPORT_ACCOUNT,amount:fare,kind:"freight",reference:&bill(0)},
                ],minute,&Default::default())
            })?;
            booking.commit();
            let b = self.local.get_mut(CENTER).unwrap().assam.as_mut().unwrap();
            b.rail.get_or_insert_with(Box::default).active = Some(Working {
                empty:Ticket {id,minute,fare},coal_cost,return_coal_kg:ONE_WAY,loaded:None,
                kg:0,load_pay:0,unloaded:None,
            });
            return Ok(0);
        };
        let loaded = w.loaded.is_some();
        let ticket = w.loaded.as_ref().unwrap_or(&w.empty);
        let prior = ticket.id;
        if ticket.minute >= minute || rail.completed(prior) != Some(if loaded { STILL } else { FIELD }) {
            return Ok(0);
        }
        let kg = if loaded { w.kg } else { waiting };
        let tonnes = f64::from(kg)/1000.;
        let hours = tonnes*0.25;
        let adult = workers.0.min(local[0]) > 0;
        if kg == 0 || !adult && (certified_only || workers.1.min(local[1]) <= 0)
            || *available < hours || inputs.resources.district_budget(plant.district_id).is_none_or(|h| *h < hours)
            || loaded && self.free_indoor_tonnes(CENTER).unwrap_or(0.) < tonnes { return Ok(0); }
        let site = if loaded { RECEIVING } else { LOADING };
        let rate = self.pm_wages(CENTER,"oil_refinery",wage_bp)("laborer",None).unwrap_or(0);
        let pay = handling_pay(rate,kg);
        let worker = format!("account:cohort:producers:{CENTER}:0");
        if pay <= 0 || cash < pay || ledger.room_for_receipt(&worker).unwrap_or(0) < pay { return Ok(0); }
        let node = self.local.get_mut(CENTER).unwrap();
        let back = if loaded {
            node.fund_owner_wages(ledger,CENTER,minute,&account,OWNER,site,0,pay)?;
            None
        } else {
            let Some(plan) = rail.assam_train(true,minute) else { return Ok(0) };
            let fare = plan.fare_centimes();
            if fare <= 0 || cash-pay < fare || ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0) < fare {
                return Ok(0);
            }
            let booking = rail.prepare_trade(plan)?;
            let id = booking.id();
            ledger.batch_payment(&format!("assam-load:{id}"), &[
                PaymentLeg {id:&format!("private-wage:{site}:{minute}"),from:&account,to:&worker,amount:pay,kind:"wage",reference:site},
                PaymentLeg {id:&format!("carriage:{id}"),from:&account,to:TRANSPORT_ACCOUNT,amount:fare,kind:"freight",reference:&bill(kg)},
            ],minute,&Default::default())?;
            booking.commit();
            node.note_owner_wages(ledger,CENTER,minute,&account,site,pay)?;
            Some(Ticket {id,minute,fare})
        };
        rail.earn_settled_line_fare(prior,CENTER,ledger);
        rail.finish(prior);
        let book = node.assam.as_mut().unwrap();
        let r = book.rail.as_mut().unwrap();
        let mut work = r.active.take().unwrap();
        if let Some(t) = back {
            #[cfg(test)]
            super::l1_split_ledger::assam_leg(true,tonnes,book.waiting_kg/1000.);
            book.waiting_kg -= f64::from(kg);
            work.kg = kg;
            work.loaded = Some(t);
            work.load_pay = pay;
            work.return_coal_kg = 0;
            r.active = Some(work);
        } else {
            #[cfg(test)]
            super::l1_split_ledger::assam_leg(false,tonnes,r.tank_kg/1000.);
            r.received += u64::from(kg);
            r.tank_kg += f64::from(kg);
            work.unloaded = Some((minute,pay));
            r.last = Some(work);
        }
        if adult { workers.0 -= 1; local[0] -= 1; } else { workers.1 -= 1; local[1] -= 1; }
        *inputs.resources.district_budget(plant.district_id).unwrap() -= hours;
        *available -= hours;
        *self.industrial_hours.entry(CENTER.into()).or_default() += hours;
        self.record_factory_shift(CENTER,site,Default::default(),hours,0.);
        Ok(1)
    }
}
