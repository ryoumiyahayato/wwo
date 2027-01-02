//! One equipment manifest, paid in separate cash batches. No reservation or
//! promise attaches to the unpaid balance.
use super::*;

pub(super) const SUFFIX: &str = "|staged";

pub(super) fn batch_key(hold: &str, minute: i64) -> String {
    if hold.ends_with(SUFFIX) && parse_key(hold).is_some_and(|(start, ..)| start != minute) {
        format!("{hold}|{minute}")
    } else {
        hold.to_owned()
    }
}

pub(super) fn standard(active: &ProductionMethod, target: &ProductionMethod) -> Option<i64> {
    if target.equipment_milli.len() != 1 || !target.starting_fuel(active).is_empty() { return None; }
    Some(i64::from(*target.equipment_milli.get("machinery")?)).filter(|&n| n > 0)
}

pub(in crate::formal_bootstrap) struct Installments {
    preview: Option<i64>,
    pub(super) hold: String,
    pub(in crate::formal_bootstrap) paid: i64,
    pub(in crate::formal_bootstrap) cost: i64,
    pub(in crate::formal_bootstrap) arrival: i64,
}

impl Order {
    pub(in crate::formal_bootstrap) fn staged(&self) -> bool { self.key.ends_with(SUFFIX) }

    pub(in crate::formal_bootstrap) fn part_paid(&self, active: &ProductionMethod, target: &ProductionMethod) -> bool {
        self.staged() && self.quantities.len() == 1 && self.target == target.id
            && standard(active, target).is_some_and(|n| (1..n).contains(&self.machinery))
    }
}

impl Kit {
    pub(in crate::formal_bootstrap) fn staged(&self) -> bool { self.key().ends_with(SUFFIX) }

    pub(in crate::formal_bootstrap) fn purchase_batch(&self, now: i64) -> String {
        batch_key(self.key(), now)
    }

    pub(in crate::formal_bootstrap) fn quantity(&self) -> i64 {
        self.cargo.iter().map(|(lot, _, _)| lot.quantity_milli).sum()
    }
}

impl Installments {
    // Charge every paid lot and its net freight. The open balance has no
    // guaranteed supply. Price it at this batch's landed rate, rounding up,
    // and include another transit interval for each unfilled wave.
    pub(in crate::formal_bootstrap) fn projected_gain(&self, kit: &Kit, now: i64,
        need: i64, gain: i128, daily: i128) -> Option<i128> {
        self.projected_delivery(kit.quantity(), kit.total, kit.arrival, now, need, gain, daily)
    }

    // A conditional freight estimate must not construct a signable Kit.
    pub(super) fn projected_delivery(&self, q:i64, total:i64, arrival:i64, now:i64,
        need:i64, gain:i128, daily:i128) -> Option<i128> {
        let left = need.checked_sub(self.paid)?;
        if daily <= 0 || q <= 0 || q > left || total <= 0 { return None; }
        let waves = 1 + (left - 1) / q;
        let elapsed_days = |at: i64| {
            let m = at.checked_sub(now)?;
            (m >= 0).then_some(m / MINUTES_PER_DAY + i64::from(m % MINUTES_PER_DAY != 0))
        };
        let days = elapsed_days(arrival)?;
        let transit = elapsed_days(self.arrival)?;
        let elapsed = transit.max(days.checked_add((waves - 1).checked_mul(days.max(1))?)?);
        let cost = i128::from(self.cost)
            + (i128::from(total) * i128::from(left) + i128::from(q - 1)) / i128::from(q);
        gain.checked_sub(cost.checked_mul(1000)?)?.checked_sub(daily.checked_mul(i128::from(elapsed))?)
    }
}

impl InitialWorld {
    pub(super) fn lot_signing_minute(&self, lot: &FreightLot) -> Option<i64> {
        let e = lot.equipment.as_ref()?;
        let (start, ..) = parse_key(&e.hold)?;
        let minute = self.ledger.payment_minute(&format!("purchase:{}", lot.purchase_reference()))?;
        (minute == start || e.hold.ends_with(SUFFIX) && minute > start
            && minute % MINUTES_PER_DAY == 0 && minute <= self.clock.snapshot().total_minutes)
            .then_some(minute)
    }

    pub(in crate::formal_bootstrap) fn last_kit_day(&self, order: &Order) -> Option<i64> {
        if !order.staged() { return self.kit_purchase_day(&order.key); }
        self.freight.lots.values().filter(|l| l.equipment_order() == Some(order.key.as_str()))
            .filter_map(|l| self.lot_signing_minute(l)).max().map(|m| m / MINUTES_PER_DAY)
    }

    pub(super) fn staged_checkout_valid(&self, kit: &Kit, payer: &str) -> bool {
        let now = self.clock.snapshot().total_minutes;
        let Some((opened, firm, target, lines)) = parse_key(kit.key()) else { return false };
        let Some(base) = self.enterprise_opening.industry.get(firm) else { return false };
        let org = base.organization();
        if !self.original_workshop(base) || base.account() != payer || opened > now || kit.issued_minute != now
            || self.equipment_buyer(&org, firm) != Some(org.as_str())
            || self.ledger.has_payment_batch(&kit.purchase_batch(now))
            || self.ledger.machine_holds().any(|(_, a, _)| a == payer)
            || self.org_registry.allocation.kit_terminated(kit.key())
            || self.org_registry.allocation.kit_stored(kit.key())
            || kit.cargo.iter().any(|(lot, _, _)| lot.good != "machinery" || lot.owner != firm
                || lot.quantity_milli <= 0 || lot.equipment.as_ref().is_none_or(|e|
                    e.hold != kit.key() || e.organization != org || e.installed_minute.is_some()))
        { return false; }
        let options = catalog().site_options(&base.recipe, lines, base.batch_scale());
        let Ok(method) = options.method(target) else { return false };
        let Some(&expected) = method.equipment_milli.get("machinery") else { return false };
        let prior = self.pending_kit(&org);
        let signed = match prior {
            None if opened == now && !self.has_owned_equipment(&org) => 0,
            Some(ref order) if opened < now && order.key == kit.key()
                && self.verify_kit_payment(order, payer, base).is_ok() => order.machinery,
            _ => return false,
        };
        method.equipment_milli.len() == 1 && signed.checked_add(kit.quantity())
            .is_some_and(|sum| sum <= i64::from(expected) && (signed != 0 || sum < i64::from(expected)))
    }
    pub(super) fn original_workshop(&self, plant: &IndustrialPlant) -> bool {
        self.economic_opening.industry_installments() && !plant.is_market_opening()
            && self.enterprise_opening.industry.get(&plant.firm()).is_some_and(|base|
                !base.registered_key().is_empty() && base.registered_key() == plant.registered_key()
                    && base.recipe == plant.recipe && base.organization() == plant.organization()
                    && base.account() == plant.account())
    }

    pub(in crate::formal_bootstrap) fn staged_balance(&self, plant: &IndustrialPlant,
        target: &ProductionMethod, lines: u32, prior: Option<&Order>) -> Option<Installments> {
        self.staged_balance_for_shift(plant, target, lines, prior, None)
    }

    // Preview only a prior paid order. Its receipts, custody, operator and
    // technology all come from the live clock. The close merely dates the
    // next possible checkout and the available departure windows.
    pub(in crate::formal_bootstrap) fn staged_balance_for_shift(&self, plant: &IndustrialPlant,
        target: &ProductionMethod, lines: u32, prior: Option<&Order>, preview: Option<i64>) -> Option<Installments> {
        let need = standard(plant.method.as_ref()?, target)?;
        if !self.original_workshop(plant) { return None; }
        let (operator, owner, payer) = self.industrial_principal(plant)?;
        let org = plant.organization();
        let observed = self.clock.snapshot().total_minutes;
        let now = preview.unwrap_or(observed);
        if preview.is_some() && (!self.economic_opening.industry_shift_orders()
            || now != (self.clock.current_day() + 1) * MINUTES_PER_DAY
            || self.last_kit_day(prior?)? > self.clock.current_day()) { return None; }
        if operator != org || owner != plant.firm() || payer != plant.account()
            || !crate::tech_pm::industrial::compatible_predecessor(&plant.method.as_ref()?.id, &target.id)
            || !self.can_commission_method(&operator, plant, &target.id)
            || self.equipment_buyer(&org, &owner) != Some(org.as_str())
            || self.ledger.machine_holds().any(|(_, a, _)| a == payer)
            || now % MINUTES_PER_DAY != 0
        { return None; }
        let first = format!("{PREFIX}{now}|{owner}|{}|{lines}", target.id);
        let mut state = Installments {
            preview,
            hold: format!("{first}{SUFFIX}"), paid: 0, cost: 0, arrival: now,
        };
        if self.ledger.has_payment_batch(&first) || self.ledger.has_payment_batch(&state.hold) {
            return None;
        }
        if let Some(order) = prior {
            let (opened, firm, id, count) = parse_key(&order.key)?;
            if firm != owner || id != target.id || count != lines || opened >= now || opened > observed
                || self.economic_opening.industry_kit_followup() && !self.kit_tenure_intact(firm, &org, opened)
                || !order.part_paid(plant.method.as_ref()?, target)
                || self.org_registry.allocation.kit_terminated(&order.key)
                || self.org_registry.allocation.kit_stored(&order.key)
                || self.ledger.has_payment_batch(&batch_key(&order.key, now))
            { return None; }
            self.verify_kit_payment(order, &payer, plant).ok()?;
            state.hold.clone_from(&order.key);
        }
        for lot in self.freight.lots.values() {
            let Some(e) = lot.equipment.as_ref().filter(|e| e.installed_minute.is_none()
                && (e.organization == org || lot.owner == owner)) else { continue };
            if prior.is_none() || e.organization != org || e.hold != state.hold || lot.owner != owner
                || lot.good != "machinery" || e.supplement.is_some() || self.unpaid_cargo_bill(lot.id)
                || self.equipment_operator(lot) != Some(org.as_str())
            { return None; }
            match &lot.state {
                FreightState::Delivered { .. } => {}
                FreightState::InTransit { reservation_id, .. } => {
                    // Inspect the live ticket, even in a pre-shift forecast.
                    // A valid ETA inside the next shift is not overdue. An
                    // arrived train still waiting for release has no usable ETA.
                    let arrival = if self.economic_opening.industry_shift_fuel() {
                        self.kit_arrival_plan(lot)?
                    } else { self.transport.plan(*reservation_id)?.arrival_minute() };
                    state.arrival = state.arrival.max(arrival);
                }
                _ => return None,
            }
            state.paid = state.paid.checked_add(lot.quantity_milli)?;
            state.cost = state.cost.checked_add(lot.purchase_centimes)?.checked_add(lot.freight_centimes)?;
            for (_, duty) in &e.duties { state.cost = state.cost.checked_add(*duty)?; }
        }
        (state.paid < need && state.paid == prior.map_or(0, |o| o.machinery)).then_some(state)
    }

    // A mixed basket may be unaffordable over the project lifetime even
    // when it fits today's purse. Retry the local counter once, without
    // reserving the rejected ships or reusing their invoices.
    pub(in crate::formal_bootstrap) fn viable_installment(&mut self, plant: &IndustrialPlant,
        center: &str, target: &ProductionMethod, lines: u32, balance: &Installments,
        budget: i64, now: i64, gain: i128, daily: i128, complete_only: bool)
        -> io::Result<Option<Kit>> {
        let Some(need) = plant.method.as_ref().and_then(|a| standard(a, target)) else { return Ok(None) };
        let profitable = |kit: &Kit| balance.projected_gain(kit, now, need, gain, daily)
            .is_some_and(|net| net > 0);
        let first = self.quote_installment_phase(plant, center, target, lines, balance,
            budget, complete_only, None)?;
        if first.as_ref().is_some_and(profitable)
            || (complete_only && !self.economic_opening.industry_local_tranches()) { return Ok(first); }
        if complete_only && self.economic_opening.industry_timely_kit() && balance.paid > 0
            && balance.preview.is_none() && now == self.clock.snapshot().total_minutes {
            if let Some(whole) = first.as_ref() {
                return self.timely_cash_kit(plant, center, target, lines, whole, Some(balance),
                    budget, gain, daily);
            }
        }
        if !self.economic_opening.industry_local_tranches() || complete_only || budget <= 0 {
            return Ok(None);
        }
        let Some(node) = self.macro_economy.local.get(center) else { return Ok(None) };
        let Some(stock) = node.goods.get("machinery") else { return Ok(None) };
        let left = need - balance.paid;
        let q = wave_limit(left, stock.inventory, 0);
        if q <= 0 || q >= left || first.as_ref().is_some_and(|k|
            k.quantity() == q && k.cargo.iter().all(|(_, plan, _)| plan.is_none())) {
            return Ok(None);
        }
        let room = MAX_AMOUNT - node.receipts_due - i64::from(target.retrofit_centimes);
        let mut trial = target.clone();
        trial.equipment_milli.insert("machinery".into(), q as u32);
        let mut report = KitInquiry { brief: true, counter_only: true, preview: balance.preview,
            ..Default::default() };
        let Some(mut kit) = self.quote_kit_inner::<false>(plant, center, &trial, lines, &plant.firm(),
            budget.min(room), None, &mut [], &mut [], Some(&mut report), None)? else { return Ok(None) };
        if kit.quantity() != q || kit.arrival != now || kit.cargo.len() != 1
            || kit.cargo[0].1.is_some() || !self.local_kit_delivery(&kit.cargo[0].0)
            || i128::from(kit.total) * i128::from(left) > i128::from(budget) * i128::from(q)
            || !profitable(&kit) { return Ok(None); }
        kit.cargo[0].0.equipment.as_mut().unwrap().hold.clone_from(&balance.hold);
        Ok(Some(kit))
    }

    // First try the entire remaining bill. On failure the amounts seen on
    // separate routes are ceilings only. Requote each smaller basket jointly.
    pub(in crate::formal_bootstrap) fn quote_installment(&mut self, plant: &IndustrialPlant,
        center: &str, target: &ProductionMethod, lines: u32, balance: &Installments,
        budget: i64, details: Option<&mut KitInquiry>) -> io::Result<Option<Kit>> {
        self.quote_installment_phase(plant, center, target, lines, balance, budget, false, details)
    }

    // The first automatic pass may complete an already paid project only.
    // Rejected baskets reserve nothing. Any later visit reads live supplies.
    pub(in crate::formal_bootstrap) fn quote_installment_phase(&mut self, plant: &IndustrialPlant,
        center: &str, target: &ProductionMethod, lines: u32, balance: &Installments,
        budget: i64, complete_only: bool, mut details: Option<&mut KitInquiry>) -> io::Result<Option<Kit>> {
        if complete_only && balance.paid <= 0 { return Ok(None); }
        let Some(need) = plant.method.as_ref().and_then(|a| standard(a, target)) else { return Ok(None) };
        let left = need - balance.paid;
        if budget <= 0 || left <= 0 {
            if budget <= 0 && balance.paid > 0 {
                if let Some(info) = details { info.quote.outcome = "budget"; }
            }
            return Ok(None);
        }
        let mut trial = target.clone();
        let smaller = |info: &KitInquiry, quantity: i64| {
            let Some(row) = info.items.get("machinery") else { return 0 };
            let limit = row.local_quoted_milli.saturating_add(row.remote_first_wave_quoted_milli)
                .max(row.matched_milli);
            if limit < quantity { limit } else { quantity / 2 }
        };
        let mut quantity = details.as_deref().filter(|_| balance.paid == 0)
            .map_or(left, |info| smaller(info, left));
        let live = OnceCell::new();
        while quantity > 0 {
            let mut report = KitInquiry { brief: details.is_none(), preview: balance.preview, ..Default::default() };
            trial.equipment_milli.insert("machinery".into(), quantity as u32);
            let result = self.quote_kit_attempt::<false>(plant, center, &trial, lines, &plant.firm(),
                budget, None, &mut [], &mut [], Some(&mut report), None, &live,
                #[cfg(feature = "cycle-observer")] None)?;
            let next = smaller(&report, quantity);
            if let Some(info) = details.as_deref_mut() {
                if balance.paid > 0 && quantity == left && result.is_none() {
                    info.quote.outcome = report.quote.outcome;
                }
                info.merge_sources(report);
            }
            if let Some(mut kit) = result {
                if complete_only && kit.quantity() != left { return Ok(None); }
                if kit.cargo.is_empty() || kit.total > budget { return Ok(None); }
                let onsite = kit.cargo.iter().filter(|(_, plan, _)| plan.is_none())
                    .map(|(lot, _, _)| lot.purchase_centimes).sum::<i64>();
                if onsite + i64::from(target.retrofit_centimes) >
                    MAX_AMOUNT - self.macro_economy.local[center].receipts_due { return Ok(None); }
                for (lot, _, _) in &mut kit.cargo {
                    lot.equipment.as_mut().unwrap().hold.clone_from(&balance.hold);
                }
                return Ok(Some(kit));
            }
            if complete_only { break; }
            quantity = next;
        }
        Ok(None)
    }
}
