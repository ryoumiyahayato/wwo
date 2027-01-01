//! Brandan owns the stock throughout the private line and at Pangkalan Susu.
//! Only a paid marine dispatch can remove oil from the terminal.
use super::{invalid, Ledger, LocalInputs, Market, PaymentLeg, MINUTES_PER_DAY, TRANSPORT_ACCOUNT};
use crate::administrative::AdminId;
use serde::{Deserialize, Serialize};
use std::io;
use std::collections::BTreeMap;
mod cart;
pub(crate) use cart::Haul;
use cart::Road;
pub(super) fn uses_quay(plan: &super::Plan) -> bool {
    plan.naval_origin() == SHORE || plan.route().legs.iter().any(|l|
        l.from == SHORE || l.to == SHORE || l.segment_id == crate::transport::SUSU_SEA)
}

pub(crate) const CENTER: &str = "market:center:hub:cshapes_gw_850:pangkalan_brandan";
pub(crate) const SHORE: &str = "hub:cshapes_gw_850:pangkalan_susu";
// Modern port reference, not an inferred 1900 jetty. Cogoport /pangkalan-susu.
pub(crate) const POINT: [f64; 2] = [98.2, 4.116666666666666];
pub(crate) const SG: &str = "hub:cshapes_gw_827:singapore_city";
pub(crate) const SG_CENTER: &str = "market:center:hub:cshapes_gw_827:singapore_city";
pub(crate) const SHIFT_KG: u64 = 5_200; // Brandan's registered single refinery batch.
pub(super) fn dedicated(centers: Option<&[String; 2]>) -> bool {
    centers.is_some_and(|p| p.iter().any(|s| s == SHORE))
}
pub(super) fn endpoints(good: &str, centers: Option<&[String; 2]>, stores: Option<&[String; 2]>) -> bool {
    let (Some(p), Some(s)) = (centers, stores) else { return false };
    let i = match good { "kerosene" => 0, "coal" => 1, _ => return false };
    p[i] == SHORE && s[i] == CENTER && p[1-i] == SG && s[1-i] == SG_CENTER
}
const HANDLING_HOURS: f64 = 0.25;
const HOLD: &str = "susu_pipe:earned_and_pending";
// One gram at 0.25 hours/tonne, times milli-centimes per hour.
const PER_CENTIME: u64 = 4_000_000_000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PipeLot {
    minute: i64,
    kg: u64,
    hourly_milli: u32,
    received: f64,
    lost: f64,
    left: f64,
}

fn receipt(minute: i64) -> String { format!("susu_pipe:{minute}") }
fn reference(kg: u64, rate: u32) -> String { format!("{CENTER}:kerosene:{kg}:{rate}") }
fn fee(kg: u64) -> i64 { kg.div_ceil(500) as i64 }
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 + 64. * f64::EPSILON * a.abs().max(b.abs())
}

// Tonnes. No independent working capital, households or warehouse capacity.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Susu {
    last_load: Option<i64>,
    pipe: Option<PipeLot>,
    pumped_kg: u64,
    paid_centimes: i64,
    wages_centimes: i64,
    wage_fraction: u64,
    carrier_centimes: i64,
    unloaded: f64,
    pipe_loss: f64,
    oil: f64,
    exported: f64,
    returned: f64,
    tank_loss: f64,
    coal: f64,
    landed_coal: f64,
    burned: f64,
    #[serde(default,skip_serializing_if="is_zero")]
    bunker_cost:f64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    road: Option<Road>,
    #[serde(default,skip_serializing_if="is_zero")]
    to_mill: f64,
}
fn is_zero(x: &f64) -> bool { *x == 0. }

// A current, funded Singapore bid after route, customs, fuel and margin checks.
// All limits are for this single quotation, never sums over competing routes.
pub(crate) struct PipeOrder {
    pub(crate) target_tonnes: f64,
    pub(crate) free_shelf_tonnes: f64,
    pub(crate) shift_kg: u64,
    pub(crate) hourly_milli: u32,
    pub(crate) free_centimes: i64,
    pub(crate) margin_centimes: i64,
}

fn handling_room(input: &mut LocalInputs, dock: f64) -> f64 {
    let district = AdminId::from_pixel(4381).expect("Langkat district");
    if !input.resources.langkat_pipe(district, "crude_petroleum") { return 0.; }
    let Some(hours) = input.resources.district_budget(district) else { return 0. };
    dock.min(input.hours.min(*hours) / HANDLING_HOURS).max(0.)
}

fn handle(input: &mut LocalInputs, dock: &mut f64, tonnes: f64) {
    let district = AdminId::from_pixel(4381).expect("Langkat district");
    let hours = input.resources.district_budget(district).expect("checked district budget");
    *hours -= tonnes * HANDLING_HOURS;
    input.hours -= tonnes * HANDLING_HOURS;
    *dock -= tonnes;
}

impl Susu {
    pub(super) fn issue(&mut self, qty: f64) -> f64 {
        self.oil -= qty;
        self.exported += qty;
        qty
    }

    pub(super) fn land(&mut self, good: &str, qty: f64, id: &str) {
        if good == "kerosene" {
            self.returned += qty;
            self.oil += qty;
        } else {
            self.landed_coal += qty;
            if let Some(r) = self.road.as_mut().filter(|r| r.id == id) {
                r.landed = qty;
            } else {
                self.coal += qty;
            }
        }
    }
    fn held(&self) -> i64 { self.paid_centimes - self.wages_centimes - self.carrier_centimes }

    // Price both ends before admitting the lot. A low tariff cannot reduce
    // the local hourly rate after the crew starts work.
    fn covered(kg: u64, rate: u32) -> bool {
        rate > 0 && u128::from(kg) * 2000 * u128::from(rate)
            <= fee(kg) as u128 * u128::from(PER_CENTIME)
    }

    fn payroll(&mut self, ledger: &mut Ledger, minute: i64, loading: bool,
        grams: u64, rate: u32, worker: &str) -> io::Result<()> {
        let ticks = self.wage_fraction + grams * u64::from(rate);
        let pay = (ticks / PER_CENTIME) as i64;
        let fraction = ticks % PER_CENTIME;
        let held = self.held();
        if pay > held || !ledger.corridor_payroll_reserved(HOLD, TRANSPORT_ACCOUNT, held) {
            return Err(invalid("Susu wage hold does not cover completed work"));
        }
        if pay > 0 {
            let stage = if loading { "load" } else { "unload" };
            let batch = format!("susu_wages:{stage}:{minute}");
            let id = format!("{batch}:manual");
            ledger.batch_payment(&batch, &[PaymentLeg { id: &id, from: TRANSPORT_ACCOUNT,
                to: worker, amount: pay, kind: "wage", reference: CENTER }],
                minute, &BTreeMap::from([(HOLD, pay)]))?;
        }
        self.wages_centimes += pay;
        self.wage_fraction = fraction;
        Ok(())
    }

    pub(crate) fn pending(&self) -> f64 { self.pipe.as_ref().map_or(0., |p| p.left) }
    pub(crate) fn stock(&self, good: &str) -> f64 {
        match good { "kerosene" => self.oil, "coal" => self.coal + self.queued(), _ => 0. }
    }

    pub(super) fn retain(&self, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        if let Some(r)=&self.road {live.ids.insert(format!("goods:{}",r.id));}
        if let Some(p) = self.pipe.as_ref().filter(|p| p.minute < cutoff) {
            live.ids.insert(receipt(p.minute));
        }
    }

    pub(super) fn valid(&self, active: bool, now: i64, shift_kg: u64, market: &str, ledger: &Ledger) -> bool {
        if !active { return self == &Self::default()
            && ledger.corridor_payroll_reserved(HOLD, TRANSPORT_ACCOUNT, 0); }
        if ![self.unloaded, self.pipe_loss, self.oil, self.exported, self.returned,
            self.tank_loss, self.coal, self.landed_coal, self.burned].into_iter()
            .all(|q| q.is_finite() && q >= 0.) { return false; }
        let daily_bound = self.last_load.map_or(0, |t| (t / MINUTES_PER_DAY + 1).max(0) as u64);
        self.last_load.is_none_or(|t| (0..=now).contains(&t))
            && self.last_load.is_some() == (self.pumped_kg > 0)
            && self.pumped_kg <= daily_bound.saturating_mul(shift_kg)
            && self.paid_centimes >= fee(self.pumped_kg)
            && self.paid_centimes <= fee(self.pumped_kg).saturating_add(daily_bound.saturating_sub(1) as i64)
            && self.wage_fraction < PER_CENTIME
            && (0..=self.paid_centimes).contains(&self.wages_centimes)
            && (0..=self.paid_centimes-self.wages_centimes).contains(&self.carrier_centimes)
            && ledger.corridor_payroll_reserved(HOLD, TRANSPORT_ACCOUNT, self.held())
            && (self.pipe.is_some() || self.held() == i64::from(self.wage_fraction > 0))
            && self.returned <= self.exported
            && close(self.pumped_kg as f64 / 1000., self.unloaded + self.pipe_loss + self.pending())
            && close(self.unloaded + self.returned, self.oil + self.exported + self.tank_loss)
            && self.to_mill >= 0. && self.to_mill.is_finite()
            && self.bunker_cost>=0. && self.bunker_cost.is_finite()
            && close(self.landed_coal, self.coal + self.burned + self.to_mill + self.on_road())
            && self.valid_road(now, market, ledger)
            && self.pipe.as_ref().is_none_or(|p| {
                let id = receipt(p.minute);
                self.last_load == Some(p.minute) && (1..=shift_kg).contains(&p.kg)
                    && p.kg <= self.pumped_kg && p.left.is_finite() && p.left > 0.
                    && Self::covered(p.kg, p.hourly_milli)
                    && (0.0..=self.unloaded).contains(&p.received)
                    && (0.0..=self.pipe_loss).contains(&p.lost)
                    && self.held() <= fee(p.kg) + 1
                    && self.held() as u128 * u128::from(PER_CENTIME) >= u128::from(self.wage_fraction)
                        + u128::from((p.left * 1e6).floor() as u64) * u128::from(p.hourly_milli)
                    && (p.received == 0. || now - p.minute >= MINUTES_PER_DAY)
                    && close(p.kg as f64 / 1000., p.left + p.received + p.lost)
                    && ledger.payment_minute(&id) == Some(p.minute)
                    && ledger.has_payment(&id, &Ledger::market_account_id(market), TRANSPORT_ACCOUNT,
                        fee(p.kg), "service_fee", &reference(p.kg, p.hourly_milli))
            })
    }

    // Only residual loading capacity is available after other local consignments.
    // A blocked discharge keeps the line occupied, including across a reload.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn load(&mut self, minute: i64, order: &PipeOrder, input: &mut LocalInputs,
        dock: &mut f64, shelf: &mut f64, producer_cash: &mut f64, market: &mut Market,
        claims: i64, ledger: &mut Ledger) -> io::Result<()> {
        if self.pipe.is_some() || minute < 0 || self.last_load.is_some_and(|t|
            minute / MINUTES_PER_DAY <= t / MINUTES_PER_DAY) { return Ok(()); }
        let free = market.available_cash(ledger, claims).min(order.free_centimes)
            .min(order.margin_centimes).min(producer_cash.floor() as i64);
        if free <= 0 { return Ok(()); }
        let aggregate = market.commodities["kerosene"].inventory;
        let tonnes = (order.target_tonnes - self.oil).min(order.free_shelf_tonnes)
            .min(*shelf).min(aggregate).min(handling_room(input, *dock));
        let kg = ((tonnes * 1000.).floor() as u64).min(order.shift_kg).min((free as u64).saturating_mul(500));
        if kg == 0 || !Self::covered(kg, order.hourly_milli) || input.classes[0] <= 0. { return Ok(()); }
        let Ok(worker) = ledger.opening_class_account(CENTER, 0) else { return Ok(()) };
        if ledger.room_for_receipt(&worker).unwrap_or(0) < fee(kg) { return Ok(()); }
        let qty = kg as f64 / 1000.;
        if qty > tonnes || fee(kg) > free { return Ok(()); }
        let pumped = self.pumped_kg.checked_add(kg).ok_or_else(|| invalid("Susu pump overflow"))?;
        let paid = self.paid_centimes.checked_add(fee(kg)).ok_or_else(|| invalid("Susu fee overflow"))?;
        ledger.ensure_transport_account()?;
        if ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0) < fee(kg) { return Ok(()); }
        ledger.collect_transport_operating_cash(&receipt(minute), &Ledger::market_account_id(&market.id),
            HOLD, fee(kg), minute, &reference(kg, order.hourly_milli))?;
        *producer_cash -= fee(kg) as f64;
        *shelf -= qty;
        market.commodities.get_mut("kerosene").unwrap().inventory -= qty;
        handle(input, dock, qty);
        self.pumped_kg = pumped;
        self.paid_centimes = paid;
        self.last_load = Some(minute);
        self.pipe = Some(PipeLot { minute, kg, hourly_milli: order.hourly_milli,
            received: 0., lost: 0., left: qty });
        self.payroll(ledger, minute, true, kg * 1000, order.hourly_milli, &worker)
    }

    pub(super) fn unload(&mut self, minute: i64, input: &mut LocalInputs, dock: &mut f64,
        ledger: &mut Ledger) -> io::Result<()> {
        let Some(p) = &self.pipe else { return Ok(()) };
        if minute - p.minute < MINUTES_PER_DAY || input.classes[0] <= 0. { return Ok(()); }
        let qty = p.left.min(handling_room(input, *dock));
        if qty <= 0. { return Ok(()); }
        let Ok(worker) = ledger.opening_class_account(CENTER, 0) else { return Ok(()) };
        let grams = |q: f64| ((q * 1e6).floor() as u64).min(p.kg * 1000);
        let work = grams(p.received + qty) - grams(p.received);
        let due = (self.wage_fraction + work * u64::from(p.hourly_milli)) / PER_CENTIME;
        if ledger.room_for_receipt(&worker).unwrap_or(0) < due as i64 { return Ok(()); }
        self.payroll(ledger, minute, false, work, p.hourly_milli, &worker)?;
        let p = self.pipe.as_mut().unwrap();
        handle(input, dock, qty);
        p.left -= qty;
        p.received += qty;
        self.unloaded += qty;
        self.oil += qty;
        if p.left == 0. {
            self.pipe = None;
            // Preserve the fractional wage claim across lots. No work was
            // performed on lost oil, so its discharge fee remains with the line.
            let residual = self.held() - i64::from(self.wage_fraction > 0);
            if residual > 0 {
                ledger.release(HOLD, residual)?;
                self.carrier_centimes += residual;
            }
        }
        Ok(())
    }

    // A consignment still inside the line uses the ordinary in-transit rate.
    // Only delivered tanks share the warehouse's outdoor exposure.
    pub(super) fn storage_loss(&mut self, tank_rate: f64) -> f64 {
        let mut lost = self.oil * tank_rate;
        self.oil -= lost;
        self.tank_loss += lost;
        if let Some(p) = &mut self.pipe {
            let rate = f64::from(super::warehouse::base_loss_bp("kerosene").unwrap()) / 10_000.;
            let spoiled = p.left * rate;
            p.left -= spoiled;
            p.lost += spoiled;
            self.pipe_loss += spoiled;
            lost += spoiled;
        }
        lost
    }
}

impl super::MacroEconomy {
    // Only the outward oil inquiry may price a missing bunker. No inventory
    // or title passes here. Existing landed coal retains its full unit cost.
    pub(crate) fn susu_probe_cost(&self, kg: i64) -> io::Result<i64> {
        let blocked = || io::Error::from(io::ErrorKind::WouldBlock);
        let node = self.local.get(CENTER).ok_or_else(blocked)?;
        let port = node.susu.as_ref().ok_or_else(blocked)?;
        let stock = node.goods.get("coal").ok_or_else(blocked)?;
        let ticks = stock.ask_ticks();
        if !(1..=1_000_000_000).contains(&kg) || stock.price_centimes <= 0 || ticks <= 0 { return Err(blocked()); }
        let quoted = crate::formal_household::demand::precise_expense(kg as u64, ticks as u64);
        let local = i64::try_from(quoted).map_err(|_| blocked())?;
        let landed = if port.coal > 0. {
            (port.bunker_cost * (kg as f64 / 1000.) / port.coal).ceil() as i64
        } else { 0 };
        let cost = local.max(landed);
        if !(1..=super::MAX_AMOUNT - node.receipts_due).contains(&cost) { return Err(blocked()); }
        Ok(cost)
    }

    pub(super) fn susu_quote(&self, kg: i64) -> io::Result<i64> {
        let node = &self.local[CENTER];
        let mut stock = node.goods["coal"];
        let port=node.susu.as_ref().unwrap();
        stock.inventory = port.coal;
        if kg <= 0 || kg as f64 / 1000. > stock.inventory {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "Susu bunker empty"));
        }
        let cost = stock.quote(kg)?.max((port.bunker_cost*(kg as f64/1000.)/port.coal).ceil() as i64);
        if !(1..=super::MAX_AMOUNT - node.receipts_due).contains(&cost) {
            return Err(invalid("Susu bunker payment out of range"));
        }
        Ok(cost)
    }

    pub(crate) fn buy_susu_bunker(&mut self, kg: i64, pay: impl FnOnce(&[i64]) -> io::Result<()>) -> io::Result<()> {
        let cost = self.susu_quote(kg)?;
        pay(&[cost])?;
        let node = self.local.get_mut(CENTER).unwrap();
        let port = node.susu.as_mut().unwrap();
        let qty = kg as f64 / 1000.;
        #[cfg(test)]
        super::l1_split_ledger::mutation(Some(CENTER),"coal",super::l1_split_ledger::Kind::SpotOut,qty,port.coal);
        port.bunker_cost *= (port.coal-qty)/port.coal;
        port.coal -= qty;
        port.burned += qty;
        let ticks = node.goods["coal"].ask_ticks();
        node.history.fill(&mut self.trade_sequence, self.inputs.indexes["coal"],
            ticks as f64 / super::PRICE_SCALE as f64, qty);
        #[cfg(test)]
        super::soak::spot("coal", qty, ticks, cost);
        Self::update_producer_receipts(&mut self.producer_receipts, node, cost);
        self.stock_revision += 1;
        Ok(())
    }
}
