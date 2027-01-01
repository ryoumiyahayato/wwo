//! Ludwigshafen's captive yard light. All readings belong to the current
//! physical shift. No electricity enters a market, a feeder or the PM.
use super::*;
use crate::formal_enterprise::{IndustrialPlant, IndustryReceipt};

pub(super) const SITE: &str = "site:basf";
// Separate work order on the same firm's account, even after a takeover.
pub(super) const WATCH: &str = "site:basf:yard_light";

#[derive(Clone, Default, Serialize)]
pub struct WorksLighting {
    pub status: &'static str,
    pub coal_handled_kg: i64,
    pub coal_received_kg: i64,
    pub nameplate_w: i64,
    pub watch_minutes: i64,
    pub dark_minutes: i64,
    pub yard_wh: i64,
    // No paid, timed quay receipt naming this works.
    pub quay_wh: i64,
    pub generator_wh: i64,
    pub fuel_kg: i64,
    pub fuel_centimes: i64,
    pub watch_wage_centimes: i64,
    // Local PM rate is in thousandths of a centime per hour. These
    // integer numerators have a fixed denominator of 60,000 per centime.
    pub watch_wage_ticks: i64,
    pub watch_rounding_ticks: i64,
    pub handler_start: Option<i64>,
    pub handler_end: Option<i64>,
    pub handler_due_centimes: i64,
    pub handler_paid_centimes: i64,
    pub handler_unpaid_centimes: i64,
    pub handler_fractional: bool,
    #[serde(skip)]
    handler: Option<String>,
}

// Model the end of civil twilight at Ludwigshafen (49.5 N, 8.4 E, CET).
// The formal clock starts in 1900. Round dusk later, never into daylight.
fn dusk(day: i64) -> i64 {
    use crate::calendar::{date_at_day, year_start_day};
    let year = date_at_day(day).0;
    let ordinal = day + year_start_day(1900) - year_start_day(year) + 1;
    let angle = (360. * (ordinal as f64 - 81.) / 365.).to_radians();
    let declination = (23.44 * angle.sin()).to_radians();
    let latitude = 49.5_f64.to_radians();
    let equation = 9.87 * (2. * angle).sin() - 7.53 * angle.cos() - 1.5 * angle.sin();
    let cosine = ((-6_f64).to_radians().sin() - latitude.sin() * declination.sin())
        / (latitude.cos() * declination.cos());
    day * MINUTES_PER_DAY + (720. + 4. * (15. - 8.4 + cosine.acos().to_degrees()) - equation).ceil() as i64
}

impl LocalMarket {
    pub(super) fn finish_basf_wages(&mut self, minute: i64) {
        let Some(row) = self.power.as_mut().and_then(|p| p.circuits.as_mut())
            .and_then(|c| c.basf_lighting.as_mut()) else { return };
        let Some(person) = row.handler.take() else { return };
        let Some(pay) = self.factory_worker_pay(&person, SITE, minute) else { return };
        let row = self.power.as_mut().and_then(|p| p.circuits.as_mut())
            .and_then(|c| c.basf_lighting.as_mut()).expect("registered yard handler");
        row.handler_due_centimes = pay.ordinary_due + pay.private_paid;
        row.handler_paid_centimes = pay.ordinary_paid + pay.private_paid;
        row.handler_unpaid_centimes = pay.ordinary_due - pay.ordinary_paid;
        row.handler_fractional = pay.fractional;
    }
}

impl MacroEconomy {
    pub(crate) fn settle_basf_lighting(&mut self, ledger: &mut Ledger, minute: i64,
        plant: &IndustrialPlant, center: &str, batches: i64, watches: i64, wage_bp: u16,
        work: Option<&IndustryReceipt>, loads: &[(i64, i64)], authorized: bool, hours: &mut f64, adults: &mut i64,
    ) -> io::Result<()> {
        let mut row = WorksLighting { nameplate_w: 3000, ..Default::default() };
        row.status = self.run_yard_light(ledger, minute, plant, center, batches, watches,
            wage_bp, work, loads, authorized, hours, adults, &mut row)?;
        if let Some(circuits) = self.local.get_mut(center).and_then(|n| n.power.as_mut())
            .and_then(|p| p.circuits.as_mut()) {
            circuits.basf_lighting = Some(Box::new(row));
        }
        Ok(())
    }

    fn run_yard_light(&mut self, ledger: &mut Ledger, minute: i64, plant: &IndustrialPlant,
        center: &str, batches: i64, watches: i64, wage_bp: u16, work: Option<&IndustryReceipt>,
        loads: &[(i64, i64)], authorized: bool, hours: &mut f64, adults: &mut i64, row: &mut WorksLighting,
    ) -> io::Result<&'static str> {
        let node = &self.local[center];
        let Some(work) = work.filter(|r| r.site == SITE && r.center == center && r.end_minute == minute
            && r.actual_minutes > 0 && r.end_minute - r.start_minute == r.actual_minutes)
            else { return Ok("no_timed_handler") };
        let source = WorkSource { kind: WorkKind::Factory, operation: SITE.into() };
        if node.factory_worker_pay(&work.person, SITE, minute).is_none()
            || !(node.background_shifts.get(&source).is_some_and(|s| s.payroll > 0.)
                || ledger.has_payment_batch(&format!("factory-own:{SITE}:{minute}"))) {
            return Ok("no_payroll");
        }
        row.handler = Some(work.person.clone());
        row.handler_start = Some(work.start_minute);
        row.handler_end = Some(work.end_minute);
        // One issue at watch start, using the existing cart unloading rate
        // of 4 t/h. No repeat trips inferred from the furnace burn.
        let kg = plant.inputs.get("coal").copied().unwrap_or_default() * batches / watches;
        if kg <= 0 { return Ok("no_coal_issue"); }
        row.coal_handled_kg = kg.min(work.actual_minutes * 4000 / 60);
        // In 1/200 minute units a kg takes exactly three ticks. Each
        // incoming lot starts at its own paid delivery time. Never move
        // a conflicting or overlong job into a later, darker interval.
        let night = (dusk(work.start_minute / MINUTES_PER_DAY) - work.start_minute) * 200;
        let mut free = row.coal_handled_kg * 3;
        let mut dark = (free - night.max(0)).max(0);
        for &(when, quantity) in loads {
            let start = (when - work.start_minute) * 200;
            let end = start + quantity * 3;
            if start < free || end > work.actual_minutes * 200 { continue; }
            row.coal_received_kg += quantity;
            dark += (end - start.max(night)).max(0);
            free = end;
        }
        row.coal_handled_kg += row.coal_received_kg;
        row.dark_minutes = dark / 200;
        if row.dark_minutes == 0 { return Ok("daylight"); }
        if !authorized { return Ok("consumables_stopped"); }
        // Guy's small arc and steam-set references, not a measured BASF
        // load. Two complete minutes at 330 W give exactly 11 Wh.
        let minutes = row.dark_minutes / 2 * 2;
        if minutes == 0 { return Ok("short_interval"); }
        let duty = minutes as f64 / 60.;
        if *adults < 1 || *hours < duty { return Ok("no_watch"); }
        let lamp_wh = minutes / 2 * 11;
        // No separate line losses evidenced for this on-site connection.
        let generated = lamp_wh;
        if generated * 60 > row.nameplate_w * minutes { return Ok("overload"); }
        let fuel = (generated * 3496 + 999_999) / 1_000_000;
        let tonnes = fuel as f64 / 1000.;
        let open = self.industrial_orders.get(center).and_then(|q| q.get("coal"))
            .map_or(0., |q| (q.ordered - q.taken).max(0.) + q.pending_assets);
        let reserve = node.funded_daily_orders("coal") + node.workshop_exports("coal") + open;
        let stock = node.goods["coal"];
        if stock.inventory < reserve + tonnes || self.markets[&plant.polity].commodities["coal"].inventory < tonnes {
            return Ok("no_surplus_coal");
        }
        let rate = self.pm_wages(center, &plant.recipe, wage_bp)("laborer", None).expect("manual rate");
        let exact = i64::from(rate) * minutes;
        let wage = (exact + 59_999) / 60_000;
        let materials = (tonnes * stock.input_price()).ceil() as i64;
        let account = plant.account();
        if materials <= 0 || ledger.operating_cash(&account, "firm:basf").saturating_sub(wage) < materials
            || ledger.room_for_receipt(crate::formal_ledger::SOURCE).unwrap_or(0) < materials
            || ledger.room_for_receipt(&format!("account:cohort:producers:{center}:0")).unwrap_or(0) < wage {
            return Ok("no_cash");
        }
        let node = self.local.get_mut(center).expect("BASF market");
        node.fund_owner_wages(ledger, center, minute, &account, "firm:basf", WATCH, materials, wage)?;
        node.history.fill(&mut self.trade_sequence, self.inputs.indexes["coal"], stock.input_price(), tonnes);
        #[cfg(test)]
        split::mutation(Some(center), "coal", Kind::Industry, tonnes, stock.inventory);
        node.goods.get_mut("coal").unwrap().inventory -= tonnes;
        self.markets.get_mut(&plant.polity).unwrap().commodities.get_mut("coal").unwrap().inventory -= tonnes;
        let order = self.industrial_orders.entry(center.into()).or_default().entry("coal".into()).or_default();
        order.ordered += tonnes;
        order.taken += tonnes;
        *hours -= duty;
        *adults -= 1;
        *self.industrial_hours.entry(center.into()).or_default() += duty;
        self.record_factory_shift(center, WATCH, BTreeMap::new(), duty, 0.);
        row.yard_wh = lamp_wh;
        row.watch_minutes = minutes;
        row.generator_wh = generated;
        row.fuel_kg = fuel;
        row.fuel_centimes = materials;
        row.watch_wage_centimes = wage;
        row.watch_wage_ticks = exact;
        row.watch_rounding_ticks = wage * 60_000 - exact;
        Ok("lit")
    }
}
