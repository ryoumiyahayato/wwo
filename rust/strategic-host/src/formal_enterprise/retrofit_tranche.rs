//! An already paid workshop project may justify a single shift of new output.
//! This pass cannot issue an invoice, reserve a vehicle or transfer ownership.
use super::*;

impl InitialWorld {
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
