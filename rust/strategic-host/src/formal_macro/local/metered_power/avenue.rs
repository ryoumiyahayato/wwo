//! Municipal dispatch follows the residential auction at its unchanged price.
use super::*;
use crate::administrative::AdminId;
use crate::formal_macro::paris_lighting::{
    arcs::{ArcService, KWH},
    carbon::{Job, Posting, PARIS},
    CENTER,
};

impl MeterContract {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_avenue(&mut self, service: &mut ArcService, ledger: &Ledger, market: &str,
        capacity: i64, lot: u64, material: f64, payroll: impl Fn(i64) -> f64,
        spot: impl Fn(i64) -> f64, available: i64, commit: bool) {
        service.status = "no_spare_capacity";
        service.quoted_centimes = 0;
        service.retail_ceiling_centimes = 0;
        if self.batches <= 0 || lot == 0 || self.minute / 1440 != service.day { return; }
        // Include even the previously unsigned, funded household tail before
        // the 11 kWh block. A partial shift can therefore supply only homes.
        let home = self.affordable_kwh.iter().sum::<u64>();
        let total = home.saturating_add(KWH);
        let n = total.div_ceil(lot) as i64;
        if n > capacity || n > self.batches + 1 { return; }
        let prior = (n - 1) as u64 * lot;
        if (total - prior) * 40 < lot { return; }
        let rate = self.wholesale_centimes_per_mwh;
        let domestic = home as f64 * rate / 1000.;
        let marginal = material + payroll(n) - payroll(n - 1)
            - home.saturating_sub(prior) as f64 * rate / 1000.;
        let cost = (material * n as f64 + payroll(n) - domestic).max(marginal);
        let minimum = (spot(n).round() + payroll(n).round() - domestic.round()) as i64;
        let ceiling = demand::precise_expense(KWH, self.retail_ticks_per_mwh);
        if !service.quote(ledger, market, cost, rate, ceiling, minimum, commit, available) { return; }
        self.signed_kwh = self.affordable_kwh;
        self.batches = n;
        self.replacement_centimes = material * n as f64;
        self.payroll_centimes = payroll(n);
    }
}

impl MacroEconomy {
    pub(crate) fn avenue_terms(&self, plant: &IndustrialPlant, center: &str) -> Option<(u64, i64)> {
        if center != CENTER || !plant.clichy_meter() { return None; }
        let power = self.local.get(center)?.power.as_ref().filter(|p| !p.released)?;
        let circuits = power.circuits.as_ref()?;
        let service = circuits.avenue.as_ref()?;
        if service.day != power.day || !matches!(service.status, "quoted" | "accepted") { return None; }
        Some((circuits.contract.as_ref()?.units(), service.quoted_centimes))
    }

    pub(crate) fn close_avenue(&mut self, ledger: &mut Ledger, minute: i64,
        local: &mut BTreeMap<String, LocalInputs>) -> io::Result<()> {
        let Some(node) = self.local.get_mut(CENTER) else { return Ok(()) };
        let Some(power) = node.power.as_mut().filter(|p| !p.released) else { return Ok(()) };
        let Some(circuits) = power.circuits.as_mut() else { return Ok(()) };
        let Some(service) = circuits.avenue.as_mut() else { return Ok(()) };
        if service.closed { return Ok(()); }
        let generated = power.generation_milli_mwh.get("firm:paris_clichy_1890")
            .copied().unwrap_or(0).max(0) as u64;
        let market = &self.markets[&node.unit].id;
        if let Some(book) = node.avenue_carbons.as_mut().filter(|b| b.owner == service.owner
            && b.next(service.day) == Some(Job::Light)
            && node.receipts_due <= MAX_AMOUNT - service.quoted_centimes) {
            if let Some(home) = circuits.contract.as_ref() {
                let paid = service.deliver(ledger, market, minute, generated, home.units())?;
                if paid > 0 {
                    book.post(Posting { day: service.day, job: Job::Light,
                        wage: service.maintenance_centimes, goods: vec![], power: paid });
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
