//! Municipal dispatch follows the residential auction at its unchanged price.
use super::*;
use crate::administrative::AdminId;
use crate::formal_macro::paris_lighting::{
    arcs::{ArcService, KWH},
    batignolles::PublicOrders,
    carbon::{Job, Posting, PARIS, square::PublicRoom},
    CENTER,
};

pub(super) fn ready(node: &LocalMarket, service: &ArcService, day: i64) -> bool {
    let Some(book) = node.avenue_carbons.as_deref() else { return false };
    if service.day != day || service.owner != book.owner || service.closed { return false; }
    let job = if service.square { book.square.as_ref().and_then(|s| s.next(book, day)) }
        else { book.next(day) };
    job == Some(Job::Light)
}

impl MeterContract {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn joint_tail(&mut self, street: &mut ArcService, square: &mut ArcService,
        eligible: [u64; 5], ledger: &Ledger, market: &str, capacity: i64, lot: u64,
        material: f64, payroll: impl Fn(i64) -> f64, spot: impl Fn(i64) -> f64,
        room: PublicRoom, commit: bool) {
        if self.batches <= 0 || lot == 0 || street.owner != square.owner || street.day != square.day
            || street.day != self.minute / 1440 || street.square || !square.square
            || ![&*street, &*square].iter().all(|s| matches!(s.status, "above_retail_ceiling" | "no_spare_capacity")) {
            return;
        }
        let home = eligible.iter().sum::<u64>();
        if dispatch::lighting::shift_peak(street.day, home, true, true, true).is_none() { return; }
        let total = home + 2 * KWH;
        let n = total.div_ceil(lot) as i64;
        let prior = (n - 1) as u64 * lot;
        if n > capacity || n != self.batches + 1 || home + KWH <= prior
            || (total - prior) * 40 < lot { return; }
        let rate = self.wholesale_centimes_per_mwh;
        let domestic = home as f64 * rate / 1000.;
        let marginal = material + payroll(n) - payroll(n - 1)
            - home.saturating_sub(prior) as f64 * rate / 1000.;
        let cost = (material * n as f64 + payroll(n) - domestic).max(marginal);
        if !cost.is_finite() || cost >= MAX_AMOUNT as f64 { return; }
        let min_bill = (spot(n).round() + payroll(n).round() - domestic.round()) as i64;
        let due = (cost.floor() as i64 + 1).max(min_bill)
            .max(2 * (rate * KWH as f64 / 1000.).ceil() as i64).max(2);
        let ceiling = demand::precise_expense(KWH, self.retail_ticks_per_mwh);
        let mut a = street.clone();
        let mut b = square.clone();
        let mut free = room;
        // The first invoice takes any odd centime. No second fixed wage.
        for (order, price) in [(&mut a, due - due / 2), (&mut b, due / 2)] {
            if !order.quote(ledger, market, 0., rate, ceiling, price, commit, free.sales)
                || order.quoted_centimes != price { return; }
            let Some(left) = free.after(price, order.maintenance_centimes) else { return };
            free = left;
            order.joint = true;
        }
        *street = a;
        *square = b;
        self.signed_kwh = eligible;
        self.batches = n;
        self.replacement_centimes = material * n as f64;
        self.payroll_centimes = payroll(n);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_avenue(&mut self, service: &mut ArcService, eligible: [u64; 5], ledger: &Ledger, market: &str,
        capacity: i64, lot: u64, material: f64, payroll: impl Fn(i64) -> f64,
        spot: impl Fn(i64) -> f64, available: i64, commit: bool, earlier: i64,
        room: Option<PublicRoom>) {
        service.status = "no_spare_capacity";
        service.quoted_centimes = 0;
        service.retail_ceiling_centimes = 0;
        if self.batches <= 0 || lot == 0 || self.minute / 1440 != service.day { return; }
        // Include even the previously unsigned, funded household tail before
        // each 11 kWh block. Each completed block follows household supply.
        let home = eligible.iter().sum::<u64>();
        let first = u64::from(earlier > 0) * KWH;
        let total = home.saturating_add(first).saturating_add(KWH);
        let n = total.div_ceil(lot) as i64;
        if n > capacity || n > self.batches + 1 { return; }
        let prior = (n - 1) as u64 * lot;
        if (total - prior) * 40 < lot { return; }
        let rate = self.wholesale_centimes_per_mwh;
        let domestic = home as f64 * rate / 1000. + earlier as f64;
        // A first block spanning the preceding lot boundary earns nothing
        // on that shorter run. Otherwise its invoice is already committed.
        let incremental = if home + first > prior { earlier } else { 0 };
        let marginal = material + payroll(n) - payroll(n - 1)
            - home.saturating_sub(prior) as f64 * rate / 1000. - incremental as f64;
        let cost = (material * n as f64 + payroll(n) - domestic).max(marginal);
        let minimum = (spot(n).round() + payroll(n).round() - domestic.round()) as i64;
        let ceiling = demand::precise_expense(KWH, self.retail_ticks_per_mwh);
        if !service.quote(ledger, market, cost, rate, ceiling, minimum, commit, available) { return; }
        if room.is_some_and(|r| r.after(service.quoted_centimes, service.maintenance_centimes).is_none()) {
            service.status = "insufficient_funds";
            return;
        }
        self.signed_kwh = eligible;
        self.batches = n;
        self.replacement_centimes = material * n as f64;
        self.payroll_centimes = payroll(n);
    }
}

impl PowerCircuits {
    pub(crate) fn municipal_kwh(&self) -> i64 {
        self.avenue.iter().chain(&self.square).map(|s| s.delivered_kwh as i64).sum()
    }
}

impl MacroEconomy {
    pub(crate) fn avenue_terms(&self, plant: &IndustrialPlant, center: &str) -> Option<PublicOrders> {
        if center != CENTER || !plant.clichy_meter() { return None; }
        let power = self.local.get(center)?.power.as_ref().filter(|p| !p.released)?;
        let circuits = power.circuits.as_ref()?;
        let amount = |order: Option<&ArcService>| order.filter(|s|
            s.day == power.day && matches!(s.status, "quoted" | "accepted"))
            .map_or(0, |s| s.quoted_centimes);
        let avenue = amount(circuits.avenue.as_deref());
        let square = amount(circuits.square.as_deref());
        let joint = circuits.avenue.as_ref().is_some_and(|s| s.joint);
        (avenue > 0 || square > 0).then_some(PublicOrders { home: circuits.contract.as_ref()?.units(), avenue, square, joint })
    }

    pub(crate) fn close_avenue(&mut self, ledger: &mut Ledger, minute: i64,
        local: &mut BTreeMap<String, LocalInputs>) -> io::Result<()> {
        // Freeze the original block boundaries before the first delivery
        // mutates its ticket. A failed avenue cannot finance the square.
        let first = if self.inputs.industry_clichy_settlement {
            self.local.get(CENTER).and_then(|n| n.power.as_ref())
                .and_then(|p| p.circuits.as_ref()).filter(|c| c.contract.as_ref()
                    .is_some_and(|line| line.direct_batches.is_some()))
                .map(|c| u64::from(c.avenue.as_ref().is_some_and(|s| s.status == "accepted")) * KWH)
        } else { None };
        if self.inputs.industry_batignolles {
            self.close_joint_tail(ledger, minute)?;
        }
        self.close_public_block(ledger, minute, local, false, None)?;
        if self.inputs.industry_batignolles { self.close_public_block(ledger, minute, local, true, first)?; }
        Ok(())
    }

    fn close_joint_tail(&mut self, ledger: &mut Ledger, minute: i64) -> io::Result<()> {
        let Some(node) = self.local.get_mut(CENTER) else { return Ok(()) };
        let Some(power) = node.power.as_mut().filter(|p| !p.released) else { return Ok(()) };
        let Some(c) = power.circuits.as_mut() else { return Ok(()) };
        let (Some(a), Some(b)) = (c.avenue.as_deref_mut(), c.square.as_deref_mut()) else { return Ok(()) };
        if !a.joint || !b.joint || a.closed || b.closed { return Ok(()); }
        let home = c.contract.as_ref().map_or(0, |line| line.units());
        let generated = power.generation_milli_mwh.get("firm:paris_clichy_1890")
            .copied().unwrap_or(0).max(0) as u64;
        let price = a.quoted_centimes + b.quoted_centimes;
        let cost = price + a.maintenance_centimes + b.maintenance_centimes;
        let Some(book) = node.avenue_carbons.as_mut().filter(|book| book.owner == a.owner
            && book.owner == b.owner && book.available(power.day) >= cost
            && book.next(power.day) == Some(Job::Light)
            && book.square.as_ref().and_then(|s| s.next(book, power.day)) == Some(Job::Light))
            else { return Ok(()) };
        if home == 0 || generated < home + 2 * KWH || node.receipts_due > MAX_AMOUNT - price
            || a.status != "accepted" || b.status != "accepted" { return Ok(()); }
        a.deliver_joint(b, ledger, &self.markets[&node.unit].id, minute)?;
        let row = |s: &ArcService| Posting { day: s.day, job: Job::Light,
            wage: s.maintenance_centimes, goods: vec![], power: s.paid_centimes };
        book.post(row(a));
        book.square.as_mut().unwrap().post(row(b));
        Self::update_producer_receipts(&mut self.producer_receipts, node, price);
        Ok(())
    }

    fn close_public_block(&mut self, ledger: &mut Ledger, minute: i64,
        local: &mut BTreeMap<String, LocalInputs>, square: bool, first: Option<u64>) -> io::Result<()> {
        let Some(node) = self.local.get_mut(CENTER) else { return Ok(()) };
        let Some(power) = node.power.as_mut().filter(|p| !p.released) else { return Ok(()) };
        let Some(circuits) = power.circuits.as_mut() else { return Ok(()) };
        let prior = first.unwrap_or_else(|| if square {
            circuits.avenue.as_ref().map_or(0, |s| s.delivered_kwh)
        } else { 0 });
        let target = if square { &mut circuits.square } else { &mut circuits.avenue };
        let Some(service) = target.as_mut() else { return Ok(()) };
        if service.closed { return Ok(()); }
        let generated = power.generation_milli_mwh.get("firm:paris_clichy_1890")
            .copied().unwrap_or(0).max(0) as u64;
        let market = &self.markets[&node.unit].id;
        if let Some(book) = node.avenue_carbons.as_mut().filter(|b| b.owner == service.owner
            && !service.joint && service.square == square
            && (if square { b.square.as_ref().and_then(|s| s.next(b, service.day)) } else { b.next(service.day) }) == Some(Job::Light)
            && (!self.inputs.industry_batignolles || b.available(service.day) >= service.quoted_centimes.saturating_add(service.maintenance_centimes))
            && node.receipts_due <= MAX_AMOUNT - service.quoted_centimes) {
            if let Some(home) = circuits.contract.as_ref() {
                let paid = service.deliver(ledger, market, minute, generated, home.units() + prior)?;
                if paid > 0 {
                    let row = Posting { day: service.day, job: Job::Light,
                        wage: service.maintenance_centimes, goods: vec![], power: paid };
                    if square { book.square.as_mut().unwrap().post(row); } else { book.post(row); }
                    Self::update_producer_receipts(&mut self.producer_receipts, node, paid);
                    return Ok(());
                }
            }
        }
        service.release(ledger)?;
        if service.status == "authorized" || service.status == "quoted" {
            service.status = "not_dispatched";
        }
        // The industrial roster has closed. Restore only unused maintenance
        // hours for other local work. No rod wear or pay for an idle circuit.
        let district = AdminId::from_pixel(PARIS).ok_or_else(|| invalid("missing Avenue district"))?;
        let input = local.get_mut(CENTER).ok_or_else(|| invalid("missing Avenue market"))?;
        let hours = input.resources.district_budget(district)
            .ok_or_else(|| invalid("missing Avenue shift"))?;
        *hours += f64::from(Job::Light.hours());
        input.hours += f64::from(Job::Light.hours());
        service.closed = true;
        Ok(())
    }
}
