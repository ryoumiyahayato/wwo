//! A cheap complete cash basket may arrive too late to repay its cost.
//! Reprice the entire outstanding manifest once. No line of an old quote
//! can supply equipment, a deadline or a price for a future purchase.
use super::*;

// Estimates are in thousandths of a centime. The horizon already includes
// installation and downtime. Each started day in transit costs one daily gain.
fn latest_profitable(now: i64, gain: i128, daily: i128, paid: i64, invoice: i64) -> Option<i64> {
    if now < 0 || daily <= 0 || gain <= 0 || paid < 0 || invoice <= 0 { return None; }
    let cost = (i128::from(paid) + i128::from(invoice)) * 1000;
    let room = gain.checked_sub(cost)?.checked_sub(1)?;
    if room < 0 { return None; }
    let days = i64::try_from(room / daily).ok()?;
    now.checked_add(days.checked_mul(MINUTES_PER_DAY)?)
}

impl InitialWorld {
    // Called in the original cash pass, or in the completion pass for an
    // already paid project. Never retry a partial shipment as a complete one.
    pub(in crate::formal_bootstrap) fn timely_cash_kit(
        &mut self, plant: &IndustrialPlant, center: &str, target: &ProductionMethod,
        lines: u32, first: &Kit, prior: Option<&installments::Installments>,
        budget: i64, gain: i128, daily: i128,
    ) -> io::Result<Option<Kit>> {
        let now = self.clock.snapshot().total_minutes;
        let org = plant.organization();
        if first.issued_minute != now || now % MINUTES_PER_DAY != 0 || first.total > budget
            || first.arrival <= now || first.cargo.is_empty() || !self.original_workshop(plant)
            || self.player_directs(&org) { return Ok(None); }
        let Some(need) = plant.method.as_ref().and_then(|m| installments::standard(m, target))
            else { return Ok(None) };
        let (paid, old_cost, old_arrival) = match prior {
            Some(b) if b.paid > 0 && b.paid < need && first.staged() && first.key() == b.hold =>
                (b.paid, b.cost, b.arrival),
            None if !first.staged() => (0, 0, now),
            _ => return Ok(None),
        };
        let left = need - paid;
        let owner = plant.firm();
        if first.quantity() != left || first.cargo.iter().any(|(lot, _, _)|
            lot.owner != owner || lot.good != "machinery" || lot.quantity_milli <= 0)
            || self.equipment_buyer(&org, &owner) != Some(org.as_str())
        { return Ok(None); }
        let Some(deadline) = latest_profitable(now, gain, daily, old_cost, first.total)
            else { return Ok(None) };
        if first.arrival <= deadline || old_arrival < now || old_arrival > deadline { return Ok(None); }

        let mut trial = target.clone();
        trial.equipment_milli.insert("machinery".into(), left as u32);
        // An ordinary order resolves the collecting treasury in the quote.
        // Staged orders retain the original deferred setup at checkout.
        let mut report = prior.map(|_| KitInquiry { brief: true, ..Default::default() });
        let Some(mut fresh) = self.quote_kit_inner::<false>(plant, center, &trial, lines, &owner,
            budget, Some(deadline), &mut [], &mut [], report.as_mut(), None)?
            else { return Ok(None) };
        if fresh.issued_minute != now || fresh.total > budget || fresh.quantity() != left
            || fresh.arrival < now || fresh.arrival > deadline
            || latest_profitable(now, gain, daily, old_cost, fresh.total)
                .is_none_or(|limit| fresh.arrival.max(old_arrival) > limit) { return Ok(None); }
        let onsite = fresh.cargo.iter().filter(|(_, plan, _)| plan.is_none())
            .try_fold(0_i64, |n, (lot, _, _)| n.checked_add(lot.purchase_centimes));
        if onsite.and_then(|n| n.checked_add(i64::from(target.retrofit_centimes)))
            .is_none_or(|amount| amount > MAX_AMOUNT - self.macro_economy.local[center].receipts_due) {
            return Ok(None);
        }
        if let Some(b) = prior {
            for (lot, _, _) in &mut fresh.cargo {
                let Some(e) = lot.equipment.as_mut() else { return Ok(None) };
                e.hold.clone_from(&b.hold);
            }
            if !self.staged_checkout_valid(&fresh, &plant.account()) { return Ok(None); }
        } else if fresh.key() != first.key() || self.ledger.has_payment_batch(first.key()) {
            return Ok(None);
        }
        Ok(Some(fresh))
    }
}
