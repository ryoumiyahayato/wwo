//! Paid freight equipment changes the cargo allowance, never the track,
//! quay, passenger allocation or a signed route profile.
use super::*;
#[path="recovery.rs"]
mod recovery;
use crate::formal_enterprise::baku_rail_fuel::{Lot, Prices, PREFIX, SEGMENT, SELLER};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::{Ledger, CURRENCY, MAX_AMOUNT, TRANSPORT_ACCOUNT},
    formal_macro::MacroEconomy,
};

// Existing operator ID for the named service procurement and receipt APIs.
const PUBLIC_TRANSPORT_SERVICE: &str = "service:formal_transport";

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Fleet {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    baku: Option<Lot>,
    #[serde(skip)]
    baku_departures: [u64; 3],
    through: i64,
    lines: BTreeMap<String, Line>,
}

#[derive(Default, Serialize, Deserialize)]
struct Line {
    // Actual carriage since the last review, including short trips between ticks.
    slot_minutes: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    seat_minutes: BTreeMap<String, u64>,
    busy: u8,
    // Old saves record only the greatest load, not which end was busy.
    // Keep their aggregate readable, but start a new directional run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    busy_directions: Option<[u8; 2]>,
    idle: u8,
    retained: i64,
    supplier: String,
    retired: u32,
    // Physical vessel capacity lost in service. One total per catalogue corridor.
    #[serde(default, skip_serializing_if = "zero_count")]
    casualty_slots: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_loss_minute: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_major_loss: Option<(i64, u32)>,
    purchases: Vec<Purchase>,
}

#[derive(Serialize, Deserialize)]
struct Purchase {
    day: i64,
    slots: u32,
    market: String,
    good: String,
    cost: i64,
}

fn zero_count(x: &u64) -> bool { *x == 0 }

fn eligible(mode: TransportMode) -> bool {
    matches!(
        mode,
        TransportMode::Shipping | TransportMode::Rail | TransportMode::InlandWaterway
    )
}

// Working assumptions, per occupied tonne-slot day, not nominal route
// capacity. Fittings weigh 1 kg, machine spares 3.5 kg, rail sections
// 18 kg per milli-unit. Ships do not consume track.
fn running_parts(mode: TransportMode, slot_days: f64) -> [(&'static str, i64); 3] {
    let load = slot_days.max(0.).floor() as i64;
    let rails = matches!(mode, TransportMode::Rail);
    [("steel", if rails { load / 2 } else { load }),
     ("machinery", load / 10),
     ("railway_equipment", if rails { load / 25 } else { 0 })]
}

#[cfg(test)]
#[test]
fn p73b_maintenance_depends_on_carriage_not_nameplate_capacity() {
    assert_eq!(running_parts(TransportMode::Rail,0.).map(|x| x.1), [0,0,0]);
    assert_eq!(running_parts(TransportMode::Rail,100.).map(|x| x.1), [50,10,4]);
    assert_eq!(running_parts(TransportMode::Shipping,100.).map(|x| x.1), [100,10,0]);
}

impl Fleet {
    pub(super) fn empty(&self) -> bool {
        self.lines.is_empty() && self.through == 0 && self.baku.is_none()
    }

    fn record(&mut self, plan: &Plan, i: usize, until: i64, freight: bool) {
        let leg = &plan.route.legs[i];
        if !eligible(leg.mode) {
            return;
        }
        let start = plan.windows[i].starts.max(self.through);
        if until <= start {
            return;
        }
        let line = self.lines.entry(leg.segment_id.clone()).or_default();
        let book = if freight { &mut line.slot_minutes } else { &mut line.seat_minutes };
        let work = book.entry(leg.from.clone()).or_default();
        *work = work.saturating_add((until - start) as u64 * u64::from(plan.load));
    }

    pub(super) fn completed_leg(&mut self, plan: &Plan, i: usize, freight: bool) {
        self.record(plan, i, plan.windows[i].ends, freight);
    }
}

impl TransportNetwork {
    pub(in crate::transport) fn freight_limits(
        &self,
        index: usize,
        nominal: u32,
        bonus: u64,
    ) -> ServiceCapacity {
        let assam = self.segments[index].id == crate::formal_macro::assam::RAIL;
        let mut limits = ServiceCapacity::with_freight_technology(nominal, if assam { 0 } else { bonus });
        if assam { limits.seat_limit = 0; }
        limits.cargo_limit = limits
            .cargo_limit
            .saturating_add_signed(self.freight_slots[index])
            .clamp(1, nominal);
        limits.service_limit = limits.service_limit.max(limits.cargo_limit);
        limits
    }
}

impl Operations {
    // Bullion and other separately settled trade use the same completed-fare
    // operating book. A scheduled, returned or named-carrier fare is not ours.
    pub(crate) fn earn_line_fare(&mut self, id: u64, supplier: &str) {
        self.earn_net_line_fare(id, supplier, None);
    }

    pub(crate) fn earn_settled_line_fare(&mut self, id: u64, supplier: &str, ledger: &Ledger) {
        self.earn_net_line_fare(id, supplier, Some(ledger));
    }

    fn earn_net_line_fare(&mut self, id: u64, supplier: &str, ledger: Option<&Ledger>) {
        let Some(trip) = self.state.reservations.get(&id).filter(|trip| {
            trip.status == Status::Arrived && trip.traffic == Traffic::Trade
                && trip.plan.route.carrier_account_id.is_none() && !trip.public_fare_earned
        }) else { return };
        let net: Vec<_> = trip.plan.route.legs.iter().enumerate().filter_map(|(i, leg)| {
            if !eligible(leg.mode) { return None; }
            let fuel = ledger.map_or(0, |book| self.pooled_fuel_paid_on(id, i, book));
            let net = (trip.plan.leg_fare(i) - trip.plan.gate_due(i) - fuel).max(0);
            (net > 0).then(|| (leg.segment_id.clone(), net))
        }).collect();
        self.state.reservations.get_mut(&id).unwrap().public_fare_earned = true;
        for (segment, amount) in net {
            let line = self.state.fleet.lines.entry(segment).or_default();
            // This ceiling permits actual repair and renewal inputs. It is
            // not a cash credit, transfer, or a mechanical profit distribution.
            line.retained = line.retained.saturating_add(amount).min(MAX_AMOUNT);
            line.supplier = supplier.to_owned();
        }
    }

    pub(crate) fn migration_rail_book(&self,id:u64)->Option<&MigrationRailBook> {
        self.state.reservations.get(&id)?.migration_rail_book.as_ref()
    }

    pub(crate) fn bind_migration_rail_book(&mut self,id:u64,book:MigrationRailBook) -> io::Result<()> {
        let r=self.state.reservations.get_mut(&id).filter(|r|r.traffic==Traffic::Migration)
            .ok_or_else(||invalid("铁路分账缺少活跃迁移运输。"))?;
        r.migration_rail_book=Some(book);
        Ok(())
    }

    pub(crate) fn retain_population_fare_books(&self,ids:impl Iterator<Item=u64>,
        live:&mut crate::formal_ledger::Retention) {
        for id in ids {
            let Some(r)=self.state.reservations.get(&id) else {continue;};
            let Some(j)=r.journey.filter(|j|j.paid) else {continue;};
            live.ids.insert(format!("population-ticket:{}",j.anchor));
            if let Some(book)=&r.migration_rail_book {
                live.ids.extend(book.posted.keys().map(|i|format!("rail-rent:{}:{i}",j.anchor)));
            }
        }
    }

    fn public_fare_commitment(&self, id: u64, trip: &Reservation, ledger: &Ledger) -> io::Result<i128> {
        if trip.traffic==Traffic::Migration {
            let j=trip.journey.ok_or_else(||invalid("客票缺少原预约号。"))?;
            if !j.paid {return Ok(0);} // genuine pre-fare slot
            let (carrier,_,gross)=ledger.original_population_fare(j.anchor)
                .ok_or_else(||invalid("公共车队不能动用未经核实的客票款。"))?;
            if carrier!=TRANSPORT_ACCOUNT {return Ok(0);}
            let book=trip.migration_rail_book.as_ref().ok_or_else(||invalid("客票分账未经核实。"))?;
            let sent=book.posted.values().flatten().copied().map(i128::from).sum::<i128>();
            let net=i128::from(gross)-sent;
            return if net>=0 {Ok(net)}else{Err(invalid("铁路分账超过原票实收。"))};
        }
        let paid = |key: String, debited: bool| {
            ledger.payment(&key).filter(|row| row.denomination == CURRENCY
                && ledger.payment_party(&key, debited) == Some(PUBLIC_TRANSPORT_SERVICE))
                .map_or(0, |row| i128::from(row.amount))
        };
        let gross = ["carriage", "transport:fare", "bullion-fare", "arms-carriage"]
            .into_iter().map(|key| paid(format!("{key}:{id}"), false)).sum::<i128>();
        if gross == 0 { return Ok(0); }
        let remitted = ["held-refund", "transport:refund", "bullion-refund", "arms-refund",
            "carriage-earned", "transport:carrier", "depot-freight:carrier"]
            .into_iter().map(|key| paid(format!("{key}:{id}"), true)).sum::<i128>();
        let via_gates = (0..trip.plan.route.legs.len()).map(|i| {
            let canal = if trip.plan.gate_due(i) != 0 { paid(format!("canal:{id}:{i}"), true) } else { 0 };
            canal + i128::from(self.pooled_fuel_paid_on(id, i, ledger))
        }).sum::<i128>();
        // Arrived but unclosed bookings still count. A held booking keeps its
        // unverified remainder until finality; the exact refund is not held twice.
        Ok((gross - remitted - via_gates).max(0))
    }

    pub(super) fn restore_fleet(&mut self, now: i64) -> io::Result<()> {
        let fleet = &self.state.fleet;
        if !(0..=now).contains(&fleet.through) || fleet.through % MINUTES_PER_DAY != 0 {
            return Err(invalid("invalid freight review time"));
        }
        for (id, line) in &fleet.lines {
            let Some(&i) = self.network.segment_ids.get(id) else {
                return Err(invalid("unknown freight line"));
            };
            let edge = &self.network.segments[i];
            let n = edge.profile.capacity_units;
            let base = ServiceCapacity::nominal(n).cargo_limit;
            let mut delta = -i128::from(line.retired) - i128::from(line.casualty_slots);
            let mut last = 0;
            for p in &line.purchases {
                if p.day < last + 7
                    || p.day > fleet.through / MINUTES_PER_DAY
                    || p.slots == 0
                    || p.slots > n.div_ceil(20)
                    || !(1..=MAX_AMOUNT).contains(&p.cost)
                {
                    return Err(invalid("invalid freight investment"));
                }
                last = p.day;
                delta += i128::from(p.slots);
            }
            if !eligible(edge.mode)
                || i64::from(line.retired) > fleet.through / MINUTES_PER_DAY / 14
                || (line.busy > 0 && line.idle > 0)
                || line.casualty_slots != 0 && edge.mode != TransportMode::Shipping
                || delta < -i128::from(base / 2)
                || delta > i128::from(n - base)
                || id == crate::formal_macro::assam::RAIL && delta > 0
                || !(0..=MAX_AMOUNT).contains(&line.retained)
                || line.busy > 7
                || line.busy_directions.is_some_and(|[a, b]| {
                    a.max(b) != line.busy || (!edge.bidirectional && b != 0)
                })
                || line.idle > 14
                || line
                    .slot_minutes
                    .keys()
                    .chain(line.seat_minutes.keys())
                    .any(|key| key != &edge.from && key != &edge.to)
            {
                return Err(invalid("invalid freight fleet"));
            }
            self.network.freight_slots[i] = delta as i32;
        }
        Ok(())
    }

    // Only an explicit physical bridge closure permits a temporary deck.
    // The closed network is never mutated. The sole booked batch occupies
    // the real passenger calendar through arrival, including after restore.
    pub(crate) fn military_bridge(&self,from:&str,to:&str,seats:u32)->Option<&str> {
        use crate::transport::InterruptionCause::BrokenBridge;
        if seats==0 || self.state.restrictions.is_empty() {return None;}
        let blocked=self.network.blocked_for_trip(from,to);
        self.state.restrictions.iter().find_map(|(id,access)| {
            if access.open || access.cause!=Some(BrokenBridge)
                || id.starts_with("paid-road:") && (!self.paid_bridge_out(id) || !(6..=12).contains(&seats))
                || self.network.catalogue.retired_access.contains(id) || blocked.contains(id)
                || self.state.rail_out_of_service.contains_key(id) {return None;}
            let edge=self.network.segment(id)?;
            if edge.prototype_only || !matches!(edge.mode,TransportMode::Rail|TransportMode::Road)
                || !(edge.from==from && edge.to==to || edge.bidirectional && edge.to==from && edge.from==to)
                || self.network.availability(id)!=Some(*access) {return None;}
            let limits=self.directional_limits(id,from,edge.profile.capacity_units);
            (seats<=limits.seat_limit && seats<=limits.line_limit).then_some(id.as_str())
        })
    }

    pub(crate) fn prepare_military_bridge(&mut self,from:&str,to:&str,seats:u32,now:i64)
        ->io::Result<PendingBooking<'_>> {
        let edge=self.military_bridge(from,to,seats).ok_or_else(||invalid("无停用断桥"))?;
        let route=self.direct_route(edge,from,to)?;
        let leg=&route.legs[0];
        let ends=now.checked_add(i64::from(leg.profile.travel_minutes)).ok_or_else(||invalid("过桥时间超限"))?;
        let window=Window{starts:now,ends};
        if now!=self.now || ends<=now || self.occupied.get(edge).is_some_and(|occupied|occupied.iter()
            .any(|&(id,k)| {let w=self.state.reservations[&id].occupied_window(k);w.starts<ends && now<w.ends}))
            || !self.fits_reserved(leg,window,seats,Traffic::Passenger,true,0,true,false) {
            return Err(invalid("临时桥面已占用或超载"));
        }
        let crossing=self.paid_bridge_out(edge).then(||decks::Crossing::FootParty(seats*100));
        let plan=Plan{crossing,heavy:BTreeMap::new(),route:Arc::new(route),naval_origin:None,steam_vessel:None,liner_fuel_fare:None,
            bunker_calls:BTreeMap::new(),pooled_steam:false,tier_berths:true,insured_merchant:false,
            freight_gates:false,load:seats,departure:now,windows:vec![window],congestion_tariff:true,service_limits:true};
        self.validate_plan(&plan)?;
        if !self.deck_ok(&plan,Traffic::Passenger){return Err(invalid("临时步桥核载不足"));}
        self.pending(plan,Traffic::Passenger,Status::Moving)
    }

    // At most a day's passage from the endpoint, in the actual direction
    // of this sailing. A submarine never blocks other slots on the route.
    pub(crate) fn coastal_contact_at(&self,id:u64,edge:&str,node:&str,at:i64)->bool {
        let Some((start,end,_))=self.convoy_leg(id,edge) else {return false};
        let r=&self.state.reservations[&id];
        let leg=&r.plan.route.legs[r.leg];
        start<at && at<end && leg.mode==TransportMode::Shipping &&
            (leg.from==node && at-start<=MINUTES_PER_DAY && at-start<=end-at
                || leg.to==node && end-at<=MINUTES_PER_DAY && end-at<at-start)
    }

    pub(crate) fn merchant_endpoints(&self,id:u64,edge:&str)->Option<(&str,&str)> {
        self.convoy_leg(id,edge)?;
        let r=&self.state.reservations[&id];
        let leg=&r.plan.route.legs[r.leg];
        Some((&leg.from,&leg.to))
    }

    pub(crate) fn intercept_coastal_merchant(&mut self,id:u64,edge:&str,node:&str)->bool {
        if !self.coastal_contact_at(id,edge,node,self.now) {return false;}
        self.turn_merchant_back(id)
    }

    pub(crate) fn ocean_contact_at(&self,id:u64,edge:&str,at:i64)->bool {
        self.convoy_leg(id,edge).is_some_and(|(a,b,_)|at>a && at<b
            && (at-a).min(b-at)>MINUTES_PER_DAY && (at-a).abs_diff(b-at)<=MINUTES_PER_DAY as u64)
    }

    pub(crate) fn intercept_ocean_merchant(&mut self,id:u64,edge:&str)->bool {
        if !self.ocean_contact_at(id,edge,self.now){return false;}
        self.turn_merchant_back(id)
    }

    fn turn_merchant_back(&mut self,id:u64)->bool {
        let r=self.state.reservations.get_mut(&id).unwrap();
        if self.now.checked_add(self.now-r.plan.windows[r.leg].starts).is_none(){return false;}
        if let Some(event)=r.next_event(){self.events.remove(&(event,id));}
        if r.freight {self.freight_movement_revision=self.freight_movement_revision.wrapping_add(1);}
        r.status=Status::Returning;
        r.intercepted_at=Some(self.now);
        r.merchant_casualty=true;
        r.stop_at_next=false;
        if let Some(event)=r.next_event(){self.events.insert((event,id));}
        self.release_unused(id);
        self.reserve_return_extension(id);
        true
    }

    // A naval order refers to the current signed leg only. A ship already
    // turning back cannot acquire an escort, even within the same minute.
    pub(crate) fn convoy_leg(&self,id:u64,edge:&str)->Option<(i64,i64,u32)> {
        let r=self.state.reservations.get(&id)?;
        let w=r.plan.windows.get(r.leg)?;
        (r.claimable_merchant() && r.status==Status::Moving && r.intercepted_at.is_none()
            && r.plan.route.legs.get(r.leg)?.segment_id==edge && w.starts<=self.now && self.now<w.ends)
            .then_some((w.starts,w.ends,r.plan.load_units()))
    }

    pub(crate) fn cover_new_interception(&mut self,id:u64,edge:&str,start:i64,end:i64,minute:i64) {
        let Some(r)=self.state.reservations.get_mut(&id) else {return};
        if self.now==minute && r.status==Status::Returning && r.intercepted_at==Some(minute)
            && r.merchant_casualty && r.claimable_merchant()
            && r.plan.windows.get(r.leg).is_some_and(|w|w.starts==start && w.ends==end && start<minute && minute<end)
            && r.plan.route.legs.get(r.leg).is_some_and(|leg|leg.segment_id==edge) {
            r.merchant_casualty=false;
        }
    }

    // A damaged merchant booking settles only after regaining the terminal,
    // never merely because a future departure was denied. Do not impair
    // already signed capacity windows on the passage, including older profiles.
    pub(crate) fn merchant_casualty_debit(&self, id: u64) -> Option<(usize, u32)> {
        let r = self.state.reservations.get(&id)?;
        if !r.merchant_casualty || r.status != Status::Held || r.intercepted_at.is_none()
            || !r.claimable_merchant() { return None; }
        let leg = r.plan.route.legs.get(r.leg)?;
        let i = *self.network.segment_ids.get(&leg.segment_id)?;
        let edge = &self.network.segments[i];
        if edge.mode != TransportMode::Shipping { return None; }
        let delta = self.network.freight_slots[i];
        let base = ServiceCapacity::nominal(edge.profile.capacity_units).cargo_limit;
        let mut available = u32::try_from(i64::from(base / 2) + i64::from(delta)).ok()?;
        if let Some(bookings) = self.occupied.get(&leg.segment_id) {
            let smallest = bookings.iter().map(|&(trip, k)| {
                self.state.reservations[&trip].plan.route.legs[k].profile.capacity_units
            }).min()?.min(edge.profile.capacity_units);
            let floor = self.network.freight_limits(i, smallest, 0).cargo_limit;
            let occupied = self.calendars[i].changes.iter()
                .map(|(_, used)| used[0].max(used[2])).max().unwrap_or(0);
            available = available.min(floor.saturating_sub(u32::try_from(occupied).ok()?));
        }
        let debit = available.min(r.plan.load);
        if debit == 0 || self.state.fleet.lines.get(&edge.id)
            .is_some_and(|line| line.casualty_slots.checked_add(u64::from(debit)).is_none()) { return None; }
        Some((i, debit))
    }

    /// Mutual freight cover prices the actual sea legs, not the flags of the
    /// origin and destination. Other traffic may still legally traverse a
    /// passage on which another owner is denied service.
    pub(crate) fn marine_cover_bp(&self, route: &Route) -> i64 {
        route.legs.iter().filter(|leg| leg.mode == TransportMode::Shipping).map(|leg| {
            let war = self.network.sea_blockades.values().any(|lines| lines.contains(&leg.segment_id));
            let recent_loss = self.state.fleet.lines.get(&leg.segment_id)
                .and_then(|line| line.last_loss_minute)
                .is_some_and(|at| (0..30 * MINUTES_PER_DAY).contains(&self.now.saturating_sub(at)));
            25 + if war { 600 } else { 0 } + if recent_loss { 400 } else { 0 }
        }).max().unwrap_or(0)
    }

    pub(crate) fn apply_merchant_casualty(&mut self, i: usize, slots: u32) {
        self.prepare_fleet_limits();
        let previous = self.fleet_limits[i];
        let line = self.state.fleet.lines.entry(self.network.segments[i].id.clone()).or_default();
        line.casualty_slots += u64::from(slots);
        line.last_loss_minute = Some(self.now);
        let nominal = self.network.segments[i].profile.capacity_units;
        if slots >= nominal.div_ceil(10).max(2) {
            line.last_major_loss = Some((self.now, slots));
        }
        self.network.freight_slots[i] -= i32::try_from(slots).expect("validated merchant capacity");
        self.refresh_cargo_limits(vec![(i, previous)]);
    }

    pub(crate) fn major_sea_losses(&self, after: i64, through: i64)
        -> impl Iterator<Item = (&crate::transport::TransportSegment, i64, u32)> {
        self.state.fleet.lines.iter().filter_map(move |(id, line)| {
            let (at, slots) = line.last_major_loss?;
            if at <= after || at > through { return None; }
            Some((self.network.segment(id)?, at, slots))
        })
    }

    pub(crate) fn fleet_receipts(&self) -> impl Iterator<Item = String> + '_ {
        self.state.fleet.lines.iter().flat_map(|(id, line)| {
            line.purchases.iter().map(move |p| format!("fleet:{}:{id}", p.day))
        }).chain(self.state.fleet.baku.iter().flat_map(|lot|
            lot.issues.keys().flat_map(|id| [format!("{PREFIX}{id}"), format!("carriage:{id}")])))
    }

    pub(crate) fn close_baku_lot(&mut self, lot: Option<Lot>) {
        if let (Some(old), Some(next)) = (&self.state.fleet.baku, &lot) {
            if old.day >= next.day { return; }
        }
        self.state.fleet.baku = lot;
        self.state.fleet.baku_departures = [0; 3];
    }

    pub(crate) fn withdraw_baku_lot(&mut self) {
        if let Some(lot) = &mut self.state.fleet.baku { lot.withdrawn = true; }
    }

    pub(crate) fn validate_baku_supply(&self, ledger: &Ledger, economy: &MacroEconomy, enabled: bool,
        entitled: bool, produced: bool, now: i64) -> io::Result<()> {
        let lot = self.state.fleet.baku.as_ref();
        if !enabled && lot.is_none() { return Ok(()); }
        let fail = || invalid("invalid Baku rail fuel source, boarding or receipt");
        let day = now / MINUTES_PER_DAY;
        let seller = ledger.default_account("firm:branobel").ok_or_else(fail)?;
        let receipts = ledger.account_receipts(&seller).filter(|p|
            p.id.starts_with(PREFIX) && p.minute / MINUTES_PER_DAY == day).count();
        let Some(lot) = lot else {
            return if !entitled && receipts == 0 { Ok(()) } else { Err(fail()) };
        };
        if !enabled || !produced || (!lot.withdrawn && !entitled) || seller.account_id != SELLER
            || receipts != lot.issues.len() || !lot.valid_at(now, |id, issue| {
                let key = format!("{PREFIX}{id}");
                let carriage = format!("carriage:{id}");
                if id >= self.state.next_id || ledger.payment_minute(&key) != Some(issue.minute)
                    || ledger.payment_party(&carriage, false) != Some(PUBLIC_TRANSPORT_SERVICE)
                    || !ledger.payment(&carriage).is_some_and(|p| p.minute <= issue.minute
                        && p.denomination == CURRENCY && p.amount >= issue.fare)
                    || !ledger.has_payment(&key, TRANSPORT_ACCOUNT, SELLER, issue.paid, "goods", &issue.reference()) {
                    return false;
                }
                // Finished and rebooked tickets have left the active map.
                // Their dated payment still binds the exact original issue.
                let Some(r) = self.state.reservations.get(&id) else { return true };
                let i = issue.leg;
                r.traffic == Traffic::Trade && r.plan.route.carrier_account_id.is_none()
                    && (r.leg > i || r.leg == i && r.status == Status::Moving)
                    && r.plan.route.legs.get(i).is_some_and(|l| l.segment_id == SEGMENT
                        && l.from == "place:baku" && l.to == "hub:russian_empire:tiflis")
                    && r.plan.windows[i].starts == issue.minute && r.plan.leg_fare(i) - r.plan.gate_due(i) == issue.fare
                    && economy.baku_train_cargo(id, issue.minute, ledger).is_some_and(|(grams, _)| grams == issue.net_grams)
            }) { return Err(fail()); }
        Ok(())
    }

    // Counters are transient: public departures, price-compatible, actually paid.
    pub(crate) fn baku_supply(&self) -> (Option<&Lot>, i64, [u64; 3]) {
        let book = &self.state.fleet;
        (book.baku.as_ref(), book.lines.get(SEGMENT).map_or(0, |l| l.retained), book.baku_departures)
    }

    pub(crate) fn burn_baku_lot(&mut self, id: u64, at: i64, economy: &MacroEconomy, ledger: &mut Ledger) {
        let Some(lot) = self.state.fleet.baku.as_ref() else { return };
        if lot.withdrawn || lot.day != at / MINUTES_PER_DAY || lot.issues.contains_key(&id) { return; }
        let Some(trip) = self.state.reservations.get(&id) else { return };
        let i = trip.leg;
        if trip.traffic != Traffic::Trade || trip.status != Status::Moving || trip.public_fare_earned
            || trip.plan.route.carrier_account_id.is_some() || trip.plan.windows[i].starts != at { return; }
        let leg = &trip.plan.route.legs[i];
        if leg.segment_id != SEGMENT || leg.from != "place:baku" || leg.to != "hub:russian_empire:tiflis" { return; }
        let Some((grams, gross)) = economy.baku_train_cargo(id, at, ledger) else { return };
        let receipt = format!("carriage:{id}");
        if gross <= 0 || gross != trip.plan.fare_centimes()
            || !ledger.payment(&receipt).is_some_and(|p| p.amount == gross && p.minute <= at && p.denomination == CURRENCY)
            || ledger.payment_party(&receipt, false) != Some(PUBLIC_TRANSPORT_SERVICE)
            || ledger.payment(&format!("held-refund:{id}")).is_some() { return; }
        let fare = trip.plan.leg_fare(i) - trip.plan.gate_due(i);
        let Some(node) = economy.local.get("market:center:place:baku") else { return };
        let (Some(oil), Some(coal)) = (node.goods.get("kerosene"), node.goods.get("coal")) else { return };
        let prices = Prices { kerosene_ticks: oil.ask_ticks_at(oil.price_centimes),
            coal_ticks: coal.ask_ticks_at(coal.price_centimes) };
        self.state.fleet.baku_departures[0] += 1;
        if prices.invoice(1).is_none() { return; }
        self.state.fleet.baku_departures[1] += 1;
        if fare <= 0 || !self.state.fleet.lines.get(SEGMENT).is_some_and(|l| l.retained > 0) { return; }
        // The current ticket is still outstanding. Reserve it in full, along
        // with every other unearned payment and every existing ledger hold.
        let Ok(commitments) = self.state.reservations.iter().map(|(&key, trip)|
            self.public_fare_commitment(key, trip, ledger)).sum::<io::Result<i128>>() else { return };
        let free = (i128::from(ledger.opening_cash_available(TRANSPORT_ACCOUNT).unwrap_or(0)) - commitments).max(0) as i64;
        let fleet = &mut self.state.fleet;
        let line = fleet.lines.get_mut(SEGMENT).unwrap();
        let key = format!("{PREFIX}{id}");
        if let Some(cost) = fleet.baku.as_mut().unwrap().board(id, i, at, grams, prices, fare, line.retained, free, |issue| {
            ledger.payment(&key).is_none() && ledger.transfer(&key, TRANSPORT_ACCOUNT, SELLER, issue.paid,
                at, "goods", &issue.reference()).is_ok()
        }) {
            line.retained -= cost;
            fleet.baku_departures[2] += 1;
        }
    }

    pub(crate) fn validate_fleet(&self, ledger: &Ledger) -> io::Result<()> {
        let mut retained = 0i128;
        for (id, line) in &self.state.fleet.lines {
            if line.last_major_loss.is_some_and(|(at, slots)| slots < 2 || u64::from(slots) > line.casualty_slots
                || at < 0 || line.last_loss_minute.is_none_or(|last| last < at)) {
                return Err(invalid("invalid major marine loss receipt"));
            }
            if line.last_loss_minute.is_some_and(|at| !(0..=self.now).contains(&at) || line.casualty_slots == 0) {
                return Err(invalid("invalid marine loss date"));
            }
            retained += i128::from(line.retained);
            for p in &line.purchases {
                let receipt = format!("fleet:{}:{id}", p.day);
                if !ledger.has_payment(
                    &receipt,
                    TRANSPORT_ACCOUNT,
                    &format!("account:market_receipts:{}", p.market),
                    p.cost,
                    "capital_equipment",
                    &p.good,
                ) || ledger.payment_minute(&receipt) != Some(p.day * MINUTES_PER_DAY)
                {
                    return Err(invalid("missing freight equipment payment"));
                }
            }
        }
        if retained
            > i128::from(
                ledger
                    .default_account(PUBLIC_TRANSPORT_SERVICE)
                    .map_or(0, |a| a.cash),
            )
        {
            return Err(invalid("unfunded freight earnings"));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn fleet_totals(&self) -> (usize, u64, i64) {
        self.state
            .fleet
            .lines
            .values()
            .fold((0, 0, 0), |(up, down, paid), l| {
                (
                    up + l.purchases.len(),
                    down + u64::from(l.retired),
                    paid + l.purchases.iter().map(|p| p.cost).sum::<i64>(),
                )
            })
    }

    // Equipment and directional technology determine supply. Reservations
    // keep accruing until midnight and are read only during the live review.
    pub(crate) fn prepare_fleet_limits(&mut self) {
        use rayon::prelude::*;
        if !self.fleet_limits.is_empty() { return; }
        self.fleet_limits = self.network.segments.par_iter().enumerate().map(|(i, edge)| {
            if !eligible(edge.mode) { return [0; 2]; }
            [&edge.from, &edge.to].map(|from| {
                let node = self.network.node_ids[from];
                let bonus = self.freight_technology.get(node).copied().unwrap_or_default();
                self.network.freight_limits(i, edge.profile.capacity_units, bonus).cargo_limit
            })
        }).collect();
    }

    pub(crate) fn review_fleet(
        &mut self,
        now: i64,
        economy: &mut MacroEconomy,
        ledger: &mut Ledger,
    ) -> io::Result<()> {
        self.prepare_fleet_limits();
        if now <= self.state.fleet.through || now % MINUTES_PER_DAY != 0 {
            return Ok(());
        }
        let commitments = self.state.reservations.iter().map(|(&id, trip)|
            self.public_fare_commitment(id, trip, ledger)).sum::<io::Result<i128>>()?;
        let cash = ledger.opening_cash_available(TRANSPORT_ACCOUNT).unwrap_or(0);
        // Ledger holds (for example, warehouse operations) have already
        // been subtracted from available. Do not spend still-unperformed fare.
        let mut free = (i128::from(cash) - commitments).max(0) as i64;
        let mut repair_requests = Vec::new();
        let fleet = &mut self.state.fleet;
        // Count idle days from opening, including lines with no previous booking.
        if fleet.through == 0 {
            for edge in self.network.segments.iter().filter(|e| eligible(e.mode)) {
                fleet.lines.entry(edge.id.clone()).or_default();
            }
        }
        for r in self
            .state
            .reservations
            .values()
            .filter(|r| r.status == Status::Moving)
        {
            fleet.record(&r.plan, r.leg, now, r.freight);
        }
        let single_day = now - fleet.through == MINUTES_PER_DAY;
        fleet.through = now;
        let day = now / MINUTES_PER_DAY;
        let mut changed = Vec::new();
        for (id, line) in &mut fleet.lines {
            let i = self.network.segment_ids[id];
            let edge = &self.network.segments[i];
            let n = edge.profile.capacity_units;
            let base = ServiceCapacity::nominal(n).cargo_limit;
            let delta = self.network.freight_slots[i];
            let work = std::mem::take(&mut line.slot_minutes);
            let seats = std::mem::take(&mut line.seat_minutes);
            if !self.network.availability[i].supports(n) {
                line.busy = 0;
                line.busy_directions = None;
                continue;
            }
            let carried = [&edge.from, &edge.to].map(|from| work.get(from).copied().unwrap_or(0));
            let passengers = [&edge.from, &edge.to].map(|from| seats.get(from).copied().unwrap_or(0));
            let minutes = MINUTES_PER_DAY as u64;
            let used = (carried[0] as f64 + carried[1] as f64) / minutes as f64;
            let mut streak = line.busy_directions.unwrap_or_default();
            let mut room = 0;
            for (dir, cargo) in self.fleet_limits[i].into_iter().enumerate() {
                // Both directions share the physical passage. Do not use high
                // load at one end to justify unused cargo allowance at the other.
                let headroom = (u64::from(n - cargo) * minutes)
                    .saturating_sub(carried[1 - dir]).saturating_sub(passengers[0])
                    .saturating_sub(passengers[1]) / minutes;
                // A small equipment purchase must actually relax the class
                // or directional service limit, even if the till permits only
                // one slot. It cannot displace occupied passenger places.
                let service = u64::from(n - n / 4) * minutes;
                let class = u64::from(cargo) * minutes;
                let effective = |c: u64| c.min(service.max(c).saturating_sub(passengers[dir]));
                if single_day && (dir == 0 || edge.bidirectional) && headroom > 0
                    && effective(class + minutes) > effective(class)
                    && u128::from(carried[dir]) * 100 >= u128::from(cargo) * u128::from(minutes) * 85 {
                    streak[dir] = (streak[dir] + 1).min(7);
                    if streak[dir] == 7 {
                        room = room.max(headroom as u32);
                    }
                } else {
                    streak[dir] = 0;
                }
            }
            // Development assumptions: a week above 85% justifies a 5% tranche.
            // Fourteen empty days cannot cover depreciation. Never invalidate
            // existing reservations or retire the last half of the opening fleet.
            line.busy = streak[0].max(streak[1]);
            line.busy_directions = (line.busy > 0).then_some(streak);
            line.idle = if used == 0. {
                (line.idle + 1).min(14)
            } else {
                0
            };
            if line.idle == 14 && delta > -((base / 2) as i32) && !self.occupied.contains_key(id) {
                self.network.freight_slots[i] -= 1;
                line.retired += 1;
                // Resting equipment does not perform work. The previously
                // paid balance is still available for a real restart, not a write-off.
                line.idle = 0;
                changed.push(i);
            }
            // Routine running repairs, never an expansion or a capacity
            // bonus. Only active, fare-earning lines buy at the recorded
            // supplier, out of their own remaining share of completed fares.
            if used > 0. && line.retained > 0 && free > 0 && !line.supplier.is_empty() {
                let reference = format!("line-service:{day}:{id}");
                let parts = running_parts(edge.mode, used);
                let cost = economy.line_consumables(ledger, &line.supplier,
                    PUBLIC_TRANSPORT_SERVICE, line.retained.min(free), &reference, now, &parts, id)?;
                line.retained -= cost;
                free -= cost;
                repair_requests.push((id.clone(), reference));
            }
            if (id == crate::formal_macro::assam::RAIL && delta >= 0)
                || line.busy < 7 || room == 0 || line.retained == 0 || free == 0 {
                continue;
            }
            let slots = room.min(n.div_ceil(20));
            let Some((slots, market, good, cost)) = economy.buy_freight_equipment(
                &line.supplier,
                slots,
                line.retained.min(free),
                ledger,
                now,
                &format!("fleet:{day}:{id}"),
            )?
            else {
                continue;
            };
            line.retained -= cost;
            free -= cost;
            line.purchases.push(Purchase {
                day,
                slots,
                market,
                good,
                cost,
            });
            self.network.freight_slots[i] += slots as i32;
            line.busy = 0;
            line.busy_directions = None;
            changed.push(i);
        }
        for (line, reference) in repair_requests {
            let limit = fleet.lines[&line].retained.min(free);
            free -= economy.cap_public_repair_bid(&reference, limit);
        }
        if !changed.is_empty() {
            let previous = changed.into_iter().map(|i| (i, self.fleet_limits[i])).collect();
            self.refresh_cargo_limits(previous);
        }
        Ok(())
    }

    // Fleet purchases/retirements and transport research both change cargo
    // limits, never fares, travel time or the one-slot graph.
    pub(super) fn refresh_cargo_limits(&mut self, changed: Vec<(usize, [u32; 2])>) {
        use rayon::prelude::*;
        self.network.cache.clear();
        self.fleet_limits.clear();
        self.network.availability_revision = self.network.availability_revision.wrapping_add(1);
        if changed.is_empty() { return; }
        let network = &self.network;
        let technology = &self.freight_technology;
        let mut dirty = vec![false; network.segments.len()];
        let mut changes = Vec::new();
        for (i, limits) in changed {
            dirty[i] = true;
            let edge = &network.segments[i];
            let a = network.node_ids[&edge.from];
            let b = network.node_ids[&edge.to];
            for ((from, to), old) in [(a, b), (b, a)].into_iter().zip(limits) {
                if from == b && !edge.bidirectional { continue; }
                let bonus = technology.get(from).copied().unwrap_or_default();
                let new = network.freight_limits(i, edge.profile.capacity_units, bonus).cargo_limit;
                let access = network.availability[i];
                if access.open && old != new {
                    changes.push((i, from, to, old.min(access.capacity_units), new.min(access.capacity_units)));
                }
            }
        }
        // Removing a non-parent arc preserves the chosen tree. An added arc
        // must be checked even for cached misses. Invalidate ties as well.
        self.bulk_trees.retain(|&(_, load), tree| load == 1 || !changes.iter().any(|&(i, from, to, old, new)| {
            if old >= load && new < load {
                tree.0[to].parent == from && tree.0[to].edge == i
            } else if old < load && new >= load {
                let minutes = tree.0[from].minutes;
                minutes != u64::MAX && minutes + u64::from(network.segments[i].profile.travel_minutes) <= tree.0[to].minutes
            } else { false }
        }));
        let trees = &self.bulk_trees;
        let restricted = network.has_naval_restrictions();
        self.bulk_routes.retain(|&(start, _, modes, load), path| {
            if restricted || modes != ModeSet::ALL.0 || load == 0 { return false; }
            if load != 1 && !trees.contains_key(&(start, load)) { return false; }
            if let Some(route) = path {
                if route.lines.iter().any(|&i| dirty[i]) {
                    let ceiling = Self::bulk_ceiling(network, technology, &route.lines, &route.departures);
                    if ceiling != route.ceiling { Arc::make_mut(route).ceiling = ceiling; }
                }
            }
            true
        });
        self.freight_rates.get_mut().unwrap().par_iter_mut().for_each(|(key, tree)| {
            let rates = Arc::make_mut(&mut tree.rates);
            for &(from, next, edge) in &tree.edges {
                let n = network.segments[edge].profile.capacity_units;
                let line = if key.2 { n } else { network.availability[edge].capacity_units };
                let bonus = technology.get(from).copied().unwrap_or_default();
                let cargo = network.freight_limits(edge, n, bonus).cargo_limit;
                let downstream = rates[next].as_ref().map_or(u32::MAX, |r| r.slots);
                rates[from].as_mut().unwrap().slots = downstream.min(line).min(cargo);
            }
        });
    }
}
