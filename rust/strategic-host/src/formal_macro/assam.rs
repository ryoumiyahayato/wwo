//! The Digboi siding has no saleable market inventory. A tank wagon is
//! released to the Margherita receivers only against the paid railway bill.
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::{Ledger, PaymentLeg, TRANSPORT_ACCOUNT},
    formal_save::invalid,
    transport::{operations::{Operations, Plan, Traffic}, TransportMode},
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
}

impl FieldBook {
    pub(super) fn retain(&self, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        if let Some(t) = self.last_minute.filter(|&t| t < cutoff) {
            live.ids.insert(format!("private-wage:{SITE}:{t}"));
        }
    }

    pub(super) fn stock(&self, good: &str) -> f64 {
        if good == "crude_petroleum" { self.waiting_kg / 1000. } else { 0. }
    }

    pub(super) fn storage_loss(&mut self, rate: f64) -> f64 {
        let loss = self.waiting_kg * rate;
        self.waiting_kg -= loss;
        self.lost_kg += loss;
        loss / 1000.
    }

    pub(super) fn valid(&self, now: i64, ledger: &Ledger, extracted: u64) -> bool {
        if ![self.waiting_kg, self.lost_kg].iter().all(|&n| n.is_finite() && n >= 0.)
            || self.shifts.checked_mul(6666).is_none_or(|kg| kg > extracted)
            || (self.waiting_kg + self.lost_kg - self.shifts as f64 * 6666.).abs() > 1e-6 {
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
    pub(crate) fn settle_assam_well(&mut self, ledger: &mut Ledger, minute: i64,
        plant: &crate::formal_enterprise::IndustrialPlant, inputs: &mut super::LocalInputs,
        available: &mut f64, workers: &mut (i64,i64,i64), local: [i64;2],
        watches: i64, certified_only: bool, wage_bp: u16, incoming: f64,
    ) -> io::Result<i64> {
        const GOOD: &str = "crude_petroleum";
        if !self.inputs.industry_assam || !plant.assam_site() || !inputs.resources.named_oil_only()
            || minute <= 0 || minute % MINUTES_PER_DAY != 0 || watches < 1 { return Ok(0); }
        let node = &self.local[CENTER];
        let book = node.assam.as_deref().ok_or_else(|| invalid("missing Digboi book"))?;
        let open = self.industrial_orders.get(CENTER).and_then(|goods| goods.get(GOOD))
            .map_or(0., |o| (o.ordered - o.taken).max(0.));
        if book.last_minute.is_some_and(|t| t >= minute)
            || open <= node.bulk_inventory(GOOD) + incoming + book.stock(GOOD)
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
    pub(crate) fn split_assam_stock(&mut self, donors: &[(String,u64,u64)],
        class_shares: &std::collections::BTreeMap<String, [(u64,u64);5]>,
        cash: &mut std::collections::BTreeMap<String,[i64;5]>) -> io::Result<()> {
        let mut new = self.local.remove(CENTER).ok_or_else(|| invalid("missing Margherita warehouse"))?;
        if new.residents_served != 0. || new.goods.values().any(|g| g.inventory != 0.)
            || new.producer_cash != 0. || cash[CENTER] != [0;5] {
            return Err(invalid("pre-funded Margherita warehouse"));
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
                return Err(invalid("invalid Dibrugarh transfer"));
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
                *to = to.checked_add(value).ok_or_else(|| invalid("Assam opening cash overflow"))?;
            }
        }
        cash.insert(CENTER.into(), balances);
        self.local.insert(CENTER.into(), new);
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TankBill {
    reservation: u64,
    kg: u32,
    paid_at: i64,
    payer: String,
    carrier: String,
}

fn receipt(reservation: u64, kg: u32) -> String {
    format!("assam_crude:{reservation}:{kg}")
}

fn eligible(plan: &Plan, kg: u32, paid_at: i64, carrier: &str) -> bool {
    let route = plan.route();
    kg > 0 && plan.load_units() == kg.div_ceil(1000)
        && paid_at >= 0 && plan.departure_minute() >= paid_at
        && plan.arrival_minute() > plan.first_departure_minute() && plan.fare_centimes() > 0
        && route.carrier_account_id.as_deref() == Some(carrier)
        && route.from == FIELD && route.to == STILL
        && matches!(route.legs.as_slice(), [leg] if leg.segment_id == RAIL && !leg.prototype_only
            && leg.mode == TransportMode::Rail && leg.from == FIELD && leg.to == STILL)
}

impl TankBill {
    // Supply the verified operator of this line, never an arbitrary carrier
    // chosen by a goods owner. No access to the original rail quota means no
    // booking. Only actual, previously extracted stock can leave the siding.
    pub(crate) fn dispatch(
        operations: &mut Operations, ledger: &mut Ledger, plan: Plan,
        operator: &str, waiting_kg: &mut u64, paid_loading_kg: &mut u64, kg: u32, minute: i64,
    ) -> io::Result<Self> {
        let payer = ledger.default_account(OWNER)
            .ok_or_else(|| invalid("missing Assam Oil account"))?.account_id.to_owned();
        let remaining = waiting_kg.checked_sub(u64::from(kg))
            .ok_or_else(|| invalid("insufficient Digboi stock"))?;
        let loading_left = paid_loading_kg.checked_sub(u64::from(kg))
            .ok_or_else(|| invalid("unpaid Digboi loading work"))?;
        if payer == operator || !ledger.is_carrier_account(operator)
            || !eligible(&plan, kg, minute, operator) {
            return Err(invalid("invalid Assam oil freight offer"));
        }
        let booking = operations.prepare_trade(plan)?;
        let reservation = booking.id();
        let hold = format!("assam_wagon:{reservation}");
        if ledger.public_transport_operating_cash(&hold) != 0 {
            return Err(invalid("duplicate Assam tank fare"));
        }
        ledger.collect_transport_operating_cash(&receipt(reservation, kg), &payer,
            &hold, booking.plan().fare_centimes(), minute, RAIL)?;
        booking.commit();
        *waiting_kg = remaining;
        *paid_loading_kg = loading_left;
        Ok(Self { reservation, kg, paid_at: minute, payer, carrier: operator.to_owned() })
    }

    pub(crate) fn verified(&self, operations: &Operations, ledger: &Ledger, operator: &str, now: i64) -> bool {
        let Some(plan) = operations.plan(self.reservation) else { return false };
        let payment = receipt(self.reservation, self.kg);
        self.paid_at <= now && self.carrier == operator && self.payer != operator
            && ledger.default_account(OWNER).is_some_and(|a| a.account_id == self.payer)
            && operations.traffic(self.reservation) == Some(Traffic::Trade)
            && eligible(plan, self.kg, self.paid_at, operator)
            && ledger.payment_minute(&payment) == Some(self.paid_at)
            && ledger.public_transport_operating_cash(&format!("assam_wagon:{}", self.reservation)) == plan.fare_centimes()
            && ledger.has_payment(&payment, &self.payer, TRANSPORT_ACCOUNT, plan.fare_centimes(), "service_fee", RAIL)
    }

    // Arrival only grants permission to unload.
    pub(crate) fn unloadable(&self, operations: &Operations, ledger: &Ledger, operator: &str, now: i64) -> Option<u32> {
        let plan = operations.plan(self.reservation)?;
        (self.verified(operations, ledger, operator, now)
            && now / MINUTES_PER_DAY > plan.first_departure_minute() / MINUTES_PER_DAY
            && now >= plan.arrival_minute() && operations.completed(self.reservation) == Some(STILL))
            .then_some(self.kg)
    }

    // The destination must have real paid unloading work and tank space.
    // Settle the carrier from this one fare before retiring the reservation.
    pub(crate) fn receive(
        &self, operations: &mut Operations, ledger: &mut Ledger, operator: &str,
        now: i64, paid_unloading_kg: &mut u64, tank_kg: &mut u64, capacity_kg: u64,
    ) -> io::Result<bool> {
        let Some(kg) = self.unloadable(operations, ledger, operator, now) else { return Ok(false) };
        let Some(after) = tank_kg.checked_add(u64::from(kg)).filter(|&n| n <= capacity_kg)
            else { return Ok(false) };
        let Some(unloading_left) = paid_unloading_kg.checked_sub(u64::from(kg)) else { return Ok(false) };
        let hold = format!("assam_wagon:{}", self.reservation);
        let amount = ledger.public_transport_operating_cash(&hold);
        let id = format!("assam_carrier:{}", self.reservation);
        ledger.batch_payment(&format!("assam_delivery:{}", self.reservation), &[PaymentLeg {
            id: &id, from: TRANSPORT_ACCOUNT, to: operator, amount, kind: "freight", reference: RAIL,
        }], now, &std::collections::BTreeMap::from([(hold.as_str(), amount)]))?;
        operations.finish(self.reservation);
        *tank_kg = after;
        *paid_unloading_kg = unloading_left;
        Ok(true)
    }
}
