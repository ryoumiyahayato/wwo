//! An already paid workshop project may justify a single shift of new output.
//! This pass cannot issue an invoice, reserve a vehicle or transfer ownership.
use super::*;

impl InitialWorld {
    // The first quote exhausted this seller's counter. Only a repeat of
    // the staffed increment can support a later lot. No later ticket is held.
    pub(super) fn machine_balance_estimate(&mut self, plant: &crate::formal_enterprise::IndustrialPlant,
        center: &str, method: &ProductionMethod, lines: u32, source: &str,
        increment: i64, mut tail: i64, budget: i64, first: i64, ready: i64,
        mut arrival: i64, prior: i64, gain: i128, daily: i128) -> io::Result<Option<i128>> {
        if increment <= 0 || tail <= 0 || first <= 0 || first >= budget || arrival < ready {
            return Ok(None);
        }
        let day = |at: i64| {
            let minutes = at.saturating_sub(ready).max(0);
            minutes / MINUTES_PER_DAY + i64::from(minutes % MINUTES_PER_DAY != 0)
        };
        let mut remaining = budget - first;
        let mut signed = 0_i64;
        let horizon = i64::from(HORIZON);
        let stock = &self.macro_economy.local[source].goods["machinery"];
        let ticks = stock.ask_ticks_at(stock.price_centimes);
        if ticks <= 0 { return Ok(None); }
        // Each forecast uses the same spot ask. Splitting a shipment can
        // only raise a rounded-up invoice. Each remote quote also needs
        // at least one positive fare. Never extrapolate the first tariff.
        let invoice = |qty: i64| i128::from(crate::formal_household::demand::precise_expense(
            qty as u64, ticks as u64));
        let full = invoice(increment);
        let last = invoice(tail % increment);
        while tail > 0 {
            // Separate shifts. Even a counter pickup waits until the next
            // checkout. A remote wave also waits for its predecessor's ETA.
            let start = (signed + 1).max(day(arrival));
            let waves = 1 + (tail - 1) / increment;
            let earliest = start.saturating_add(waves - 1).max(day(prior));
            let floor = full * i128::from(tail / increment) + last
                + if source == center { 0 } else { i128::from(waves) };
            if earliest >= horizon || floor > i128::from(remaining)
                || gain <= ((i128::from(budget - remaining) + floor) * 1000)
                    .saturating_add(daily.saturating_mul(i128::from(earliest + 1))) {
                return Ok(None);
            }
            let Some(at) = ready.checked_add(start * MINUTES_PER_DAY) else { return Ok(None) };
            let qty = tail.min(increment);
            let shares = BTreeMap::from([(source.to_owned(), qty)]);
            let Some((price, eta, _)) = self.machine_joint_forecast(plant, center, method, lines,
                remaining, at, &shares)? else { return Ok(None) };
            if price <= 0 || price > remaining || eta < at { return Ok(None); }
            // Identical on-site pickups have no timetable or carrier. Count
            // each rounded invoice; reprice any fractional last batch below.
            let count = if source == center && eta == at { tail / qty } else { 1 };
            if count > remaining / price { return Ok(None); }
            remaining -= price * count;
            tail -= qty * count;
            signed = start + count - 1;
            arrival = eta;
        }
        let elapsed = 1 + signed.max(day(arrival)).max(day(prior));
        if elapsed > horizon { return Ok(None); }
        let net = gain.saturating_sub(i128::from(budget - remaining) * 1000)
            .saturating_sub(daily.saturating_mul(i128::from(elapsed)));
        Ok((net > 0).then_some(net))
    }

    pub(super) fn tranche_interest(&mut self, book: &mut MachineInterest,
        plant: &crate::formal_enterprise::IndustrialPlant, center: &str,
        method: &ProductionMethod, lines: u32, owner: &str, operator: &str, payer: &str,
        left: i64, gap: i64, budget: i64, installation: i64, gain: i128, daily: i128,
        prior_arrival: i64) -> io::Result<()> {
        if book.chosen.contains_key(payer) || left <= 1 || budget <= 0 || gain <= 0 || daily <= 0 {
            return Ok(());
        }
        let now = book.close.unwrap_or_else(|| self.clock.snapshot().total_minutes);
        let Some(ready) = book.close.or_else(|| now.checked_add(MINUTES_PER_DAY)) else { return Ok(()) };
        for (source, seller) in &book.sources {
            if !seller.tranche_ready || seller.operator == operator || seller.firm == owner
                || seller.free_batches <= 0 || seller.lot <= 0 { continue; }
            let Some(&stock) = book.shelves.get(source) else { continue };
            // Never claim local stock or an existing exportable lot as new work.
            let stock = if source == center {
                self.macro_economy.local[source].goods["machinery"].inventory
            } else { stock };
            let old = self.machine_shelf_milli(stock);
            if old >= left { continue; }
            let protected = (-stock.min(0.) * 1000.).ceil() as i64;
            // Do not promise ordinary production. Exclude any quantity it
            // could already cover, and charge the full reserve to the new shift.
            let room = gap.min(left - old).saturating_sub(seller.scheduled);
            let extra = seller.free_batches.saturating_mul(seller.lot).saturating_sub(protected);
            let mut amount = room.min(extra);
            if amount <= 0 { continue; }
            if amount + old == left { amount /= 2; } // the complete offer has already failed
            while amount > 0 {
                let Some(needed) = self.machine_output_needed(&book.shelves, center, source, amount)
                    else { amount /= 2; continue };
                let batches = 1 + (needed - 1) / seller.lot;
                if batches > seller.free_batches { break; }
                let mut tranche = method.clone();
                let quantity = amount + old;
                tranche.equipment_milli.insert("machinery".into(), quantity as u32);
                // The full tranche must come from this warehouse. Only the
                // additional units beyond its existing stock require production.
                let Some((cost, arrival, traffic)) = self.machine_kit_forecast(plant, center, &tranche,
                    lines, owner, budget, installation, &book.shelves, source, amount, ready, quantity)?
                    else { amount /= 2; continue };
                if self.economic_opening.industry_kit_balance() {
                    if let Some(surplus) = self.machine_balance_estimate(plant, center, method, lines,
                        source, amount, left - quantity, budget, cost, ready, arrival,
                        prior_arrival, gain, daily)? {
                        book.chosen.insert(payer.to_owned(), MachineRequest {
                            source: source.clone(), surplus, batches, traffic,
                        });
                        return Ok(());
                    }
                    break;
                }
                // The caller already deducted the paid lots from horizon gain.
                // As in the cash sale, round the rest up at this delivered rate
                // and charge one transit interval for each subsequent shipment.
                let days = |at: i64| at.saturating_sub(now).max(0)
                    .saturating_add(MINUTES_PER_DAY - 1) / MINUTES_PER_DAY;
                let step = (days(arrival) + i64::from(book.close.is_some())).max(1);
                let elapsed = (days(prior_arrival) + i64::from(book.close.is_some()))
                    .max(step.saturating_mul(1 + (left - 1) / quantity));
                let total = (i128::from(cost) * i128::from(left) + i128::from(quantity - 1)) / i128::from(quantity);
                let surplus = gain.saturating_sub(total * 1000)
                    .saturating_sub(i128::from(elapsed).saturating_mul(daily));
                if cost > 0 && cost <= budget && surplus > 0 {
                    book.chosen.insert(payer.to_owned(), MachineRequest { source: source.clone(), surplus, batches, traffic });
                    return Ok(());
                }
                break;
            }
        }
        Ok(())
    }
}
