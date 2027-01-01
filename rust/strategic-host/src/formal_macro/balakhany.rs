//! Branobel's captive pipeline. Public mine output, carriers and market shelves
//! have no claim on oil already debited to this working.
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::Ledger};
use serde::{Deserialize, Serialize};

pub(crate) const CENTER: &str = "market:center:place:baku";
pub(crate) const FIELD: u16 = 956;
const OIL: &str = "crude_petroleum";
const OWNER: &str = "firm:branobel";
const SITE: &str = "site:branobel_balakhany";
const LOT: u64 = 10_000;
const CART: &str = "site:branobel_starting_oil";
// 1902 Caspian lease discussion, 90 poods per well-day including pumping.
// One eight-hour share rounded up, a costing proxy, not measured consumption.
const FIRE_PER_WATCH: u64 = 492;
const FIELD_HANDS: i64 = 8;
const WATCHES: i64 = 2;

// The pipe counts daily consignments, not the crews handing over one well.
// A single kg of reserve covers rounding and storage loss on the day's fuel.
fn daily_fire(paired: bool) -> u64 {
    FIRE_PER_WATCH * if paired { WATCHES as u64 } else { 1 }
}

pub(crate) struct Working {
    net: u64,
    reserve: u64,
    pub(crate) cost: i64,
    posts: i64,
    hours: f64,
    wages: i64,
    gross: u64,
    cart_wage: i64,
    cart_hours: f64,
    pub(crate) cart_kg: u64,
    draw: super::resources::ResourceDay,
}

fn source(d: &crate::mineral_lifecycle::Deposit) -> bool {
    d.id() == "history:balakhany-oilfield" && d.anchor() == [49.92,40.46] && d.discovered()
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pipe {
    cart_minute: i64,
    cart_pay: i64,
    cart_pending: bool,
    cart_kg: u64,
    cart_from_tank: u64,
    cart_from_opening: u64,
    fuel_kg: f64,
    lifted_kg: u64,
    shifts: u64,
    last_minute: i64,
    last_wage: i64,
    wages: i64,
    moving_kg: u64,
    tank_kg: f64,
    loss_kg: f64,
    fuel_loss_kg: f64,
    consumed_kg: u64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    deliveries: Option<Deliveries>,
}

#[derive(Clone,Debug,Default,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Deliveries {
    total: u64,
    last: u64,
    installation_shifts: u64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    restart_shifts: Option<std::num::NonZeroU64>,
    last_contract: Option<i64>,
}

impl Pipe {
    pub(crate) fn matches_still(&self, batches: i64, opening: i64, line:Option<&crate::formal_enterprise::Line>,
        restart_orders: bool) -> bool {
        if let Some(d) = self.deliveries.as_ref().filter(|d|d.installation_shifts > 0) {
            let Some(line) = line else { return false };
            let mut count = 0;
            let mut matched = false;
            for job in line.state.contracts().filter(|j|j.remaining_days == 0 && j.payer_is("account:branobel")) {
                let Ok(method) = crate::tech_pm::catalog().method(&job.target_id) else { return false };
                let due = job.started_minute + i64::from(method.retrofit_days)*MINUTES_PER_DAY;
                if due > self.last_minute || Some(job.started_minute) > d.last_contract { continue; }
                count += 1;
                matched |= Some(job.started_minute) == d.last_contract;
            }
            if !matched || count < d.installation_shifts { return false; }
        }
        let restarts = self.deliveries.as_ref().and_then(|d|d.restart_shifts).map_or(0, |n|n.get());
        if restarts > 0 && !restart_orders { return false; }
        let installed = self.deliveries.as_ref().map_or(0,|d|d.installation_shifts);
        let Some(running) = self.shifts.checked_sub(installed).and_then(|n|n.checked_sub(restarts)) else { return false };
        batches > 0 && running < batches as u64 && opening >= 0
            && self.cart_from_opening + opening as u64 <= 140_000
    }

    pub(super) fn retain(&self, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        if self.cart_minute < cutoff {
            live.ids.insert(format!("private-wage:{CART}:{}",self.cart_minute));
        }
        if self.last_minute > 0 && self.last_minute < cutoff {
            live.ids.insert(format!("private-wage:{SITE}:{}",self.last_minute));
        }
    }

    pub(super) fn valid(&self, now: i64, ledger: &Ledger, mine: Option<&crate::mineral_lifecycle::Deposit>,
        revised: bool, paired: bool) -> bool {
        let fire = daily_fire(paired);
        let start = fire + 1;
        let at = self.last_minute;
        if revised != self.deliveries.is_some() { return false; }
        let mut total = self.shifts.saturating_mul(LOT);
        let mut last = LOT;
        if let Some(d) = &self.deliveries {
            if d.total > total || d.total < self.shifts || d.last > LOT || d.last > d.total
                || (d.last == 0) != (self.shifts == 0)
                || d.total - d.last > self.shifts.saturating_sub(1).saturating_mul(LOT)
                || d.total - d.last < self.shifts.saturating_sub(1)
                || d.installation_shifts > self.shifts
                || d.restart_shifts.is_some_and(|n|n.get() > self.shifts - d.installation_shifts)
                || (d.installation_shifts > 0) != d.last_contract.is_some()
                || d.last_contract.is_some_and(|t| t <= 0 || t >= at) { return false; }
            total = d.total;
            last = d.last;
        }
        let paid = |site: &str, t: i64, cents: i64| {
            let id = format!("private-wage:{site}:{t}");
            t > 0 && t <= now && t % MINUTES_PER_DAY == 0 && cents > 0
                && ledger.payment_minute(&id) == Some(t)
                && ledger.default_account(OWNER).is_some_and(|account| ledger.has_payment(&id,
                    account.account_id, &format!("account:cohort:producers:{CENTER}:0"),cents,"wage",site))
        };
        if !paid(CART,self.cart_minute,self.cart_pay)
            || !(1..=start).contains(&self.cart_kg) || !(start..=140_000).contains(&self.cart_from_opening)
            || self.cart_from_tank > self.shifts.saturating_mul(LOT)
            || u128::from(self.cart_from_tank) + u128::from(self.cart_from_opening)
                > u128::from(start) * (self.cart_minute / MINUTES_PER_DAY) as u128
            || self.cart_pending && (self.moving_kg > 0 || self.fuel_kg + self.cart_kg as f64 >= start as f64 + 1.)
            || !mine.is_some_and(|d| source(d) && self.lifted_kg <= d.extracted_milli()
                && (self.shifts == 0 || d.extraction_at(at / MINUTES_PER_DAY).is_none_or(|kg|kg >= last + fire)))
            || ![self.tank_kg, self.loss_kg,self.fuel_kg,self.fuel_loss_kg].iter().all(|n| n.is_finite() && *n >= 0.)
            || self.fuel_kg >= start as f64 + 1.
            || (self.tank_kg + self.loss_kg + self.moving_kg as f64 + self.consumed_kg as f64
                + self.cart_from_tank as f64 - total as f64).abs() > 1e-6
            || (self.fuel_kg + self.fuel_loss_kg + if self.cart_pending { self.cart_kg as f64 } else { 0. }
                + total as f64 + self.shifts as f64 * fire as f64 - self.lifted_kg as f64
                - self.cart_from_opening as f64 - self.cart_from_tank as f64).abs() > 1e-6 {
            return false;
        }
        if self.shifts == 0 {
            return at == 0 && self.lifted_kg == 0 && self.last_wage == 0 && self.wages == 0
                && self.tank_kg == 0. && self.moving_kg == 0 && self.consumed_kg == 0;
        }
        at != self.cart_minute && (!self.cart_pending || at < self.cart_minute) && paid(SITE,at,self.last_wage)
            && self.shifts < (at / MINUTES_PER_DAY) as u64
            && self.wages >= self.last_wage && (self.moving_kg == 0 || self.moving_kg == last)
            && (total.saturating_add(self.shifts.saturating_mul(fire))..=total.saturating_add(self.shifts.saturating_mul(start))).contains(&self.lifted_kg)
    }

    pub(crate) fn arriving(&self) -> i64 { self.moving_kg as i64 }
    pub(crate) fn last_quote(&self, minute:i64) -> Option<crate::formal_enterprise::branobel::feed::FeedQuote> {
        let d = self.deliveries.as_ref()?;
        if self.last_minute != minute || self.cart_pending { return None; }
        crate::formal_enterprise::branobel::feed::FeedQuote::new(d.last as i64,self.last_wage,0)
    }

    pub(super) fn stock(&self, good: &str) -> f64 {
        if good == OIL { (self.tank_kg + self.fuel_kg) / 1000. } else { 0. }
    }

    pub(super) fn moving(&self) -> f64 {
        (if self.cart_pending { self.cart_kg } else { self.moving_kg }) as f64 / 1000.
    }
    pub(crate) fn received(&self) -> i64 { self.tank_kg.floor() as i64 }

    pub(super) fn storage_loss(&mut self, rate: f64) -> f64 {
        let loss = self.tank_kg * rate;
        self.tank_kg -= loss;
        let evaporation = self.fuel_kg * rate;
        self.fuel_kg -= evaporation;
        self.loss_kg += loss;
        self.fuel_loss_kg += evaporation;
        (loss + evaporation) / 1000.
    }

    pub(crate) fn consume(&mut self, kg: i64) {
        assert!((0..=self.received()).contains(&kg));
        #[cfg(test)]
        super::l1_split_ledger::mutation(Some(CENTER),OIL,super::l1_split_ledger::Kind::Industry,
            kg as f64 / 1000.,self.stock(OIL));
        self.tank_kg -= kg as f64;
        self.consumed_kg += kg as u64;
    }
}

pub(crate) struct OrderStart {
    ordered: f64,
    next_batch: f64,
    bids: usize,
}

impl super::MacroEconomy {
    pub(crate) fn field_order_start(&self) -> OrderStart {
        let prior = self.industrial_orders.get(CENTER).and_then(|m|m.get(OIL)).copied().unwrap_or_default();
        OrderStart {
            ordered: prior.ordered,
            next_batch: prior.next_batch,
            bids: self.industrial_bids.get(CENTER).and_then(|m|m.get(OIL)).map_or(0,Vec::len),
        }
    }

    // A final, funded order failed on crude alone. The next firing cannot
    // use today's residue. Reprice the first batch with its installed inputs
    // and the entire field payroll even when only a partial lot is needed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn restart_field(&mut self, start: OrderStart, a: &super::PlantAssessment,
        plant: &crate::formal_enterprise::IndustrialPlant, installed: &crate::formal_enterprise::IndustrialPlant,
        wage_bp: u16, incoming: f64, minute: i64, ledger: &mut Ledger, input: &mut super::LocalInputs,
        other: bool, bp: u16, watches: i64, hours: f64, adults: i64) -> std::io::Result<(i64,f64)> {
        use crate::formal_enterprise::branobel::feed::{order_kg, FeedQuote};
        let quote = || -> Option<(Working, std::num::NonZeroU64)> {
            let [m] = a.missing_materials.as_slice() else { return None };
            let batch = *installed.inputs.get(OIL)?;
            if m.good != OIL || m.required_milli != batch || plant.inputs.get(OIL) != Some(&batch)
                || a.center != CENTER || a.labor_batches <= 0 || a.replacement_margin <= 0.
                || !a.commissioned_batches.is_some_and(|n|n > 0) || a.rounded_surplus < 0
                || !a.available_cash.is_some_and(|cash|cash >= a.required_cash)
                || !incoming.is_finite() || incoming < 0. { return None; }
            let node = self.local.get(CENTER)?;
            let pipe = node.balakhany.as_ref()?;
            let count = pipe.deliveries.as_ref()?.restart_shifts.map_or(0, |n|n.get());
            let prior = m.reserve_milli.checked_add(m.local_milli)?
                .checked_add((incoming * 1000.).ceil() as i64)?;
            let net = order_kg(batch, prior, 0, pipe.arriving())?;
            let units = net as f64 / 1000.;
            let current = self.field_order_start();
            if current.ordered - start.ordered + 1e-9 < units
                || current.next_batch - start.next_batch + 1e-9 < units
                || self.free_indoor_tonnes(CENTER)? < units { return None; }
            // Zero cart allowance requires two already fuelled watches.
            let q = self.balakhany_quote(input,other,minute,bp,watches,ledger,0,hours,adults,
                net as u64,batch as u64)?;
            let saved = FeedQuote::new(net,q.cost,0)?.saving_milli(net,node.goods[OIL].input_price()) / 1000.;
            if q.cart_kg != 0 || saved <= 0. { return None; }
            let payroll = self.industrial_wage_bill(plant,CENTER,a.crew,wage_bp);
            let mut cost = payroll;
            let mut spot = 0.;
            for (id,&kg) in &installed.inputs {
                let row = node.goods.get(id)?;
                let need = (kg - plant.remaining_material_milli(id) - if id == OIL {net} else {0}).max(0);
                if id != OIL && need > (row.inventory * 1000.).floor() as i64 { return None; }
                cost += row.input_price() * kg as f64 / 1000.;
                spot += row.input_price() * need as f64 / 1000.;
            }
            let sale = plant.outputs.iter().map(|(id,&kg)|
                node.goods[id].unit_price() * plant.output_lots(id,kg).total(1) as f64 / 1000.).sum::<f64>();
            if sale <= cost - saved || sale.round() < spot.ceil() + payroll.round() + q.cost as f64
                || ((ledger.operating_cash("account:branobel",OWNER) - q.cost) as f64) < spot.ceil() + payroll.round() {
                return None;
            }
            Some((q, std::num::NonZeroU64::new(count.checked_add(1)?)?))
        };
        let Some((q,count)) = quote() else { return Ok((0,0.)) };
        let units = q.net as f64 / 1000.;
        let result = self.work_balakhany(minute,ledger,q,input,&mut 0,None)?;
        if result.0 > 0 {
            let pipe = self.local.get_mut(CENTER).unwrap().balakhany.as_mut().unwrap();
            pipe.deliveries.as_mut().unwrap().restart_shifts = Some(count);
            // Keep other firms' bids and the remaining days of this firm's
            // weekly order. Today's cargo is still in the private pipe.
            let order = self.industrial_orders.get_mut(CENTER).unwrap().get_mut(OIL).unwrap();
            order.ordered = (order.ordered - units).max(start.ordered);
            order.next_batch = (order.next_batch - units).max(start.next_batch);
            if let Some(bid) = self.industrial_bids.get_mut(CENTER).and_then(|m|m.get_mut(OIL))
                .and_then(|v|v.get_mut(start.bids)) {
                let days = self.inputs.commodities[self.inputs.indexes[OIL]].target_stock_days.clamp(1.,7.);
                bid.units_per_day = (bid.units_per_day - units / days).max(0.);
            }
        }
        Ok(result)
    }

    // The province's actual workforce is in Baku. Its mineral slot can still
    // be assigned to a different market. Use that slot's quota, never a second
    // copy of the same hours in both markets.
    pub(crate) fn balakhany_quote(&self, resource: &super::LocalInputs, other_center: bool,
        minute: i64, bp: u16, watches: i64, ledger: &Ledger, opening: i64,
        hours: f64, adults: i64, net:u64, reserve:u64) -> Option<Working> {
        if !(1..=LOT).contains(&net) || reserve == 0 || reserve > u32::MAX as u64 { return None; }
        let node = self.local.get(CENTER)?;
        let pipe = node.balakhany.as_deref();
        if !self.inputs.industry_balakhany || minute <= 0 || minute % MINUTES_PER_DAY != 0
            || !source(self.minerals.get(FIELD,OIL)?) || watches < 1
            || pipe.is_some_and(|p| p.last_minute >= minute || p.cart_minute >= minute
                || p.cart_pending || p.moving_kg > 0) { return None; }
        let held = pipe.map_or(0.,|p| p.fuel_kg);
        let paired = self.inputs.industry_balakhany_watches;
        let fire = daily_fire(paired);
        let start = fire + 1;
        let cart_kg = if held < fire as f64 { (start as f64 - held).ceil() as u64 } else { 0 };
        let cart = cart_kg as f64 / 1000.;
        let dock = if node.short_legs.started() { node.short_legs.remaining_dock }
            else { node.warehouse.as_ref()?.transfer_tonnes() };
        if cart_kg > 0 && (opening < (reserve * 2 + cart_kg) as i64 || dock < cart) { return None; }
        let field = crate::administrative::AdminId::from_pixel(FIELD)?;
        // Two disjoint crews on the same installed bailer. The 1899 district
        // average and a Balakhany density sample bound the draw for grade
        // accounting only. Neither a deposit nor a full delivery is guaranteed.
        let well_hours = (FIELD_HANDS * WATCHES * 8) as f64;
        let (i,rate) = if paired {
            let reference_tonnes = 174. * 158.987 * 0.871 * 16. / 24. / 1000.;
            (self.inputs.commodity_index(OIL)?, well_hours / reference_tonnes)
        } else {
            self.inputs.primary_labor(&self.inputs.countries[&node.unit],OIL)?
        };
        let fuel = held + cart_kg as f64;
        let gross = net + (start as f64 - (fuel - fire as f64)).ceil() as u64;
        let units = gross as f64 / 1000.;
        if !(net+fire..=net+start).contains(&gross) || !resource.resources.is_mineral(i)
            || resource.resources.named_lift_cost(field,i,units) != [0;2] { return None; }
        let mut draw = resource.resources.clone();
        let before = |r: &super::resources::ResourceDay| r.mine_lots().into_iter()
            .find(|&(id,index,_)| id == field && index == i).map_or(0,|(_,_,kg)|kg);
        // A dispatched crew occupies the existing field slot for this draw.
        // Restore the host's exact budget. Only the paying Baku shift loses
        // hours; its hours never stack with the host's.
        let posted = self.inputs.industry_field_supply && other_center;
        let saved = if posted { Some(std::mem::replace(draw.district_budget(field)?, hours)) } else { None };
        let (taken,worked) = draw.extract_staffed_shift(i,units,rate,field,hours,false,
            if other_center && !posted { hours } else { 0. });
        if let Some(prior) = saved { *draw.district_budget(field)? = prior; }
        if (taken-units).abs() > 1e-9 || before(&draw).checked_sub(before(&resource.resources)) != Some(gross)
            || !worked.is_finite() || worked <= 0. { return None; }
        // Hoist and bailer hands, driver and stoker, plus a separate pump
        // attendant. The common mine's actual hours set the higher floor.
        let (posts, skilled_posts) = if paired {
            if worked > well_hours { return None; }
            ((FIELD_HANDS + 1) * WATCHES, 2 * WATCHES)
        } else {
            (((worked / 8.).ceil() as i64).max(4) + 1, 2)
        };
        let need = posts as f64 * 8.;
        if paired && !posted {
            // The draw charged only productive hoisting. The pump and the
            // balance of both full watches cannot work a second local mine.
            let left = draw.district_budget(field)?;
            if *left < need - worked { return None; }
            *left -= need - worked;
        }
        let pay = self.pm_wages(CENTER,"oil_well",bp);
        let basic = i64::from(pay("laborer",None)?);
        let skilled = i64::from(pay("skilled_worker",None)?);
        let wages = ((posts - skilled_posts) * basic + skilled_posts * skilled)
            .checked_mul(8)?.checked_add(999)? / 1000;
        let road = super::short_legs::Leg { effort_km: 9. };
        let cart_hours = cart * (road.cart_hours() + 0.25);
        let cart_wage = (cart_hours * basic as f64 / 1000.).ceil() as i64;
        let cost = wages.checked_add(cart_wage)?;
        if posts * watches > adults || need + cart_hours > hours || wages <= 0
            || ledger.operating_cash("account:branobel",OWNER) < cost
            || ledger.room_for_receipt(&format!("account:cohort:producers:{CENTER}:0")).unwrap_or(0) < cost {
            return None;
        }
        Some(Working {net,reserve,cost,posts:posts*watches,hours:need,wages,gross,cart_wage,cart_hours,cart_kg,draw})
    }

    pub(crate) fn work_balakhany(&mut self, minute: i64, ledger: &mut Ledger, q: Working,
        source: &mut super::LocalInputs, opening: &mut i64, contract: Option<i64>) -> std::io::Result<(i64,f64)> {
        let node = self.local.get_mut(CENTER).unwrap();
        let start = q.cart_kg > 0;
        let (site,wages,hours,posts) = if start { (CART,q.cart_wage,q.cart_hours,1) }
            else { (SITE,q.wages,q.hours,q.posts) };
        if let Some(t) = contract {
            if start || t <= 0 || t >= minute || node.balakhany.as_ref().and_then(|p|p.deliveries.as_ref())
                .is_none_or(|d|d.last_contract.is_some_and(|previous| previous >= t)) { return Ok((0,0.)); }
        }
        if start && *opening + node.balakhany.as_ref().map_or(0,|p|p.received()) < (q.reserve + q.cart_kg) as i64 {
            return Ok((0,0.));
        }
        node.fund_owner_wages(ledger,CENTER,minute,"account:branobel",OWNER,site,0,wages)?;
        if start {
            let cart = q.cart_kg as f64 / 1000.;
            let initial = (*opening as u64).min(q.cart_kg);
            let tank = q.cart_kg - initial;
            *opening -= initial as i64;
            if node.short_legs.started() { node.short_legs.remaining_dock -= cart; }
            let pipe = node.balakhany.get_or_insert_with(Box::default);
            if self.inputs.industry_field_supply { pipe.deliveries.get_or_insert_with(Default::default); }
            pipe.cart_minute = minute;
            pipe.cart_pay = wages;
            pipe.cart_pending = true;
            pipe.cart_kg = q.cart_kg;
            pipe.cart_from_opening += initial;
            pipe.cart_from_tank += tank;
            #[cfg(test)] {
                use super::l1_split_ledger::{mutation,Kind,private_oil_leg};
                mutation(Some(CENTER),OIL,Kind::TransferIn,initial as f64/1000.,pipe.stock(OIL));
                private_oil_leg(CENTER,true,cart,pipe.stock(OIL)+initial as f64/1000.);
            }
            pipe.tank_kg -= tank as f64;
        } else {
            let pipe = node.balakhany.as_mut().unwrap();
            let fire = daily_fire(self.inputs.industry_balakhany_watches) as f64;
            #[cfg(test)] {
                use super::l1_split_ledger::{mutation,Kind,private_oil_leg};
                mutation(Some(CENTER),OIL,Kind::Industry,fire/1000.,pipe.stock(OIL));
                let left = pipe.stock(OIL) - fire/1000.;
                mutation(Some(CENTER),OIL,Kind::Primary,q.gross as f64/1000.,left);
                private_oil_leg(CENTER,true,q.net as f64/1000.,left+q.gross as f64/1000.);
            }
            pipe.fuel_kg -= fire;
            pipe.fuel_kg += (q.gross - q.net) as f64;
            pipe.lifted_kg += q.gross;
            pipe.shifts += 1;
            pipe.last_minute = minute;
            pipe.last_wage = wages;
            pipe.wages += wages;
            pipe.moving_kg = q.net;
            if let Some(d) = &mut pipe.deliveries {
                d.last = q.net;
                d.total += q.net;
                if let Some(t) = contract {
                    d.installation_shifts += 1;
                    d.last_contract = Some(t);
                }
            }
            source.resources = q.draw;
        }
        *self.industrial_hours.entry(CENTER.into()).or_default() += hours;
        self.record_factory_shift(CENTER,site,Default::default(),hours,0.);
        Ok((posts,hours))
    }

    pub(crate) fn receive_balakhany(&mut self, minute: i64) {
        let Some(pipe) = self.local.get(CENTER).and_then(|n| n.balakhany.as_ref()) else { return };
        if pipe.cart_pending {
            if minute - pipe.cart_minute < MINUTES_PER_DAY { return; }
            let pipe = self.local.get_mut(CENTER).unwrap().balakhany.as_mut().unwrap();
            #[cfg(test)]
            super::l1_split_ledger::private_oil_leg(CENTER,false,pipe.moving(),pipe.stock(OIL));
            pipe.cart_pending = false;
            pipe.fuel_kg += pipe.cart_kg as f64;
            return;
        }
        if pipe.moving_kg == 0 || minute - pipe.last_minute < MINUTES_PER_DAY
            || self.free_indoor_tonnes(CENTER).unwrap_or(0.) < pipe.moving() { return; }
        let pipe = self.local.get_mut(CENTER).unwrap().balakhany.as_mut().unwrap();
        #[cfg(test)]
        super::l1_split_ledger::private_oil_leg(CENTER,false,pipe.moving(),pipe.stock(OIL));
        pipe.tank_kg += pipe.moving_kg as f64;
        pipe.moving_kg = 0;
    }
}
