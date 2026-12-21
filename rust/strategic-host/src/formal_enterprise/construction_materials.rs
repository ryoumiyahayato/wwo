//! Construction consumes the complete bill at the job site before work begins.
//! Completed contracts carry their delivery time and itemized payments.
use super::*;
use crate::formal_ledger::PaymentLeg;

#[cfg(test)]
#[path = "construction_materials_tests.rs"]
mod tests;

// Simulation parameters for a light workshop. Per m² of parcel footprint,
// charge 4 kg of cement, 1 kg of steel and 1 kg of sawn timber. All three
// catalogue units are tonnes, so a kilogram is one inventory milli-unit.
fn materials(area: u32) -> [(&'static str, i64); 3] {
    let area = i64::from(area);
    [("cement", 4 * area), ("steel", area), ("lumber", area)]
}

fn bill(project: &ConstructionStart, method: Option<WorkMethod>) -> Vec<(&'static str, i64)> {
    let area = project.footprint_m2;
    let mut lots = materials(area).to_vec();
    let mut machines = if project.capital_recipe().is_some() {
        10 * i64::from((area / 36).max(1))
    } else { 0 };
    if method == Some(WorkMethod::PoweredHoist) {
        let bays = i64::from(area.div_ceil(72));
        // In addition to the ordinary structural bill: masonry pads and steel
        // anchors, and a separate hoist charge (not the plant's process equipment).
        if let Some((_, anchors)) = lots.iter_mut().find(|(id, _)| *id == "steel") {
            *anchors += 12 * bays;
        }
        lots.push(("limestone", 120 * bays));
        machines += 25 * bays;
    }
    if machines > 0 { lots.push(("machinery", machines)); }
    lots
}

fn batch(project: &ConstructionStart) -> String {
    format!("construction-materials:{}", project.id)
}

fn receipt(project: &ConstructionStart, good: &str) -> String {
    format!("{}:{good}", batch(project))
}

fn reference(center: &str, good: &str, milli: i64) -> String {
    format!("{center}:{good}:{milli}")
}

impl InitialWorld {
    pub(super) fn construction_work_method(&self, project: &ConstructionStart, place: &str) -> Option<WorkMethod> {
        if project.footprint_m2 < 144
            || !self.technology_known_by(&project.organization, "machine_tools", self.clock.current_day()) {
            return None;
        }
        let unit = self.market_unit_at(place)?;
        let center = self.stock_center(unit, place);
        let method = Some(WorkMethod::PoweredHoist);
        bill(project, method).iter().all(|(good, qty)| self.macro_economy
            .construction_input_quote(unit, &center, good, *qty).is_ok()).then_some(WorkMethod::PoweredHoist)
    }

    pub(in crate::formal_bootstrap) fn close_construction(&mut self, cutoff: i64,
        live: &mut crate::formal_ledger::Retention) -> io::Result<()> {
        let mut settled = Vec::new();
        for record in self.construction_records() {
            let p = &record.project;
            let Some(e) = &record.economy else {
                live.ids.insert(p.id.clone());
                continue;
            };
            if e.settled.is_some() { continue; }
            let ids = bill(p, e.work_method).into_iter().map(|(good, _)| receipt(p, good)).collect::<Vec<_>>();
            let delivery = self.delivery_minute(p);
            if matches!(record.phase(), ConstructionPhase::Building | ConstructionPhase::Suspended)
                || e.contract_minute >= cutoff || delivery.is_some_and(|m| m >= cutoff)
                || self.ledger.disputed(&e.payment_id) || ids.iter().any(|id| self.ledger.disputed(id)) {
                live.ids.extend([e.payment_id.clone(), batch(p)]);
                continue;
            }
            self.validate_construction_delivery(record)?;
            if !self.construction_paid(record) { return Err(invalid("unpaid construction at close")); }
            let materials_paid = ids.iter().map(|id| self.ledger.payment(id).map_or(0, |r| r.amount)).collect();
            settled.push((p.id.clone(), SettledConstruction { delivery, materials_paid }));
        }
        for (id, state) in settled {
            self.enterprises.construction.0.get_mut(&id).unwrap().economy.as_mut().unwrap().settled = Some(state);
        }
        Ok(())
    }

    /// Size an AI proposal before reserving its parcel. Once proposed, the
    /// footprint is fixed and the whole bill must still clear at execution.
    pub(in crate::formal_bootstrap) fn construction_footprint(
        &self, place: &str, capacity: u32, budget: i64,
    ) -> Option<u32> {
        if budget < 36 || capacity < 36 { return None; }
        let unit = self.market_unit_at(place)?;
        let center = self.stock_center(unit, place);
        let feasible = |area| {
            materials(area).into_iter().try_fold(i64::from(area), |cost, (good, milli)| {
                self.macro_economy.construction_input_quote(unit, &center, good, milli).map(|p| cost + p)
            }).is_ok_and(|cost| cost <= budget)
        };
        if !feasible(36) { return None; }
        let (mut low, mut high) = (36, capacity);
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            if feasible(mid) { low = mid; } else { high = mid - 1; }
        }
        Some(low)
    }

    pub(in crate::formal_bootstrap) fn private_build_cost(&self, project: &ConstructionStart, place: &str) -> Option<i64> {
        let unit = self.market_unit_at(place)?;
        let center = self.stock_center(unit, place);
        bill(project, self.construction_work_method(project, place)).into_iter().try_fold(i64::from(project.footprint_m2), |cost, (good, qty)| {
            cost.checked_add(self.macro_economy.construction_input_quote(unit, &center, good, qty).ok()?)
        })
    }

    pub(in crate::formal_bootstrap::enterprise_construction) fn pay_construction(
        &mut self, project: &ConstructionStart, e: &ConstructionEconomy, charge_work: bool,
    ) -> io::Result<()> {
        let unit = &e.plant.polity;
        let center = self.stock_center(unit, &e.place);
        let market = self.macro_economy.markets()[unit].id.clone();
        let minute = self.clock.snapshot().total_minutes;
        let available = if let Some(owner) = e.payer.strip_prefix("account:treasury:") {
            self.discretionary_cash(owner)
        } else {
            let (firm, _) = self.construction_enterprise(&project.organization)
                .ok_or_else(|| invalid("missing construction sponsor"))?;
            self.ledger.default_account(firm).filter(|a| a.account_id == e.payer)
                .ok_or_else(|| invalid("invalid construction spending account"))?.available
        };
        let lots = bill(project, e.work_method);
        let ledger = &mut self.ledger;
        self.macro_economy.purchase_construction_inputs(unit, &center, &lots, |amounts| {
            let due = amounts.iter().sum::<i64>() + if charge_work { e.cost } else { 0 };
            if due > available {
                return Err(io::Error::new(io::ErrorKind::WouldBlock,
                    format!("insufficient construction funds: need {due}, available {available}")));
            }
            let ids = lots.iter().map(|(good, _)| receipt(project, good)).collect::<Vec<_>>();
            let references = lots.iter().map(|(good, milli)| reference(&center, good, *milli)).collect::<Vec<_>>();
            // Capitalize the materials with the building. Only their sale value
            // enters the catchment's producer receivables and paid goods orders.
            let mut legs = Vec::with_capacity(lots.len() + 1);
            if charge_work {
                legs.push(PaymentLeg { id: &e.payment_id, from: &e.payer, to: &e.contractor,
                    amount: e.cost, kind: &e.kind, reference: &project.id });
            }
            for (i, amount) in amounts.iter().copied().enumerate() {
                legs.push(PaymentLeg { id: &ids[i], from: &e.payer, to: &e.contractor,
                    amount, kind: &e.kind, reference: &references[i] });
            }
            ledger.ensure_market_seller(&market)?;
            ledger.batch_payment(&batch(project), &legs, minute, &BTreeMap::new())
        })
    }

    pub(super) fn has_construction_batch(&self, project: &ConstructionStart) -> bool {
        self.ledger.has_payment_batch(&batch(project))
    }

    // One immutable batch commits all receipts at the same minute.
    pub(super) fn delivery_minute(&self, project: &ConstructionStart) -> Option<i64> {
        if let Some(s) = self.enterprises.construction.0.get(&project.id)
            .and_then(|r| r.economy.as_ref()).and_then(|e| e.settled.as_ref()) {
            return s.delivery;
        }
        if !self.has_construction_batch(project) { return None; }
        let method = self.enterprises.construction.0.get(&project.id)?.economy.as_ref()?.work_method;
        let mut times = bill(project, method).into_iter()
            .map(|(good, _)| self.ledger.payment_minute(&receipt(project, good)));
        let minute = times.next()??;
        times.all(|time| time == Some(minute)).then_some(minute)
    }

    pub(super) fn validate_construction_delivery(&self, record: &ConstructionRecord) -> io::Result<()> {
        let project = &record.project;
        let lots = bill(project, record.economy.as_ref().and_then(|e| e.work_method));
        if let Some(e) = record.economy.as_ref().filter(|e| e.settled.is_some()) {
            let state = e.settled.as_ref().unwrap();
            let valid_delivery = match state.delivery {
                Some(m) => m >= e.contract_minute && self.ledger.before_window(m)
                    && state.materials_paid.iter().all(|v| (1..=crate::formal_ledger::MAX_AMOUNT).contains(v)),
                None => state.materials_paid.iter().all(|v| *v == 0),
            };
            if state.materials_paid.len() != lots.len() || !valid_delivery || matches!(record.phase(), ConstructionPhase::Building | ConstructionPhase::Suspended)
                || self.has_construction_batch(project) || self.ledger.payment(&e.payment_id).is_some()
                || !(e.payment_id == project.id || e.payment_id == format!("construction-capital:{}", project.id))
                || self.market_unit_at(&e.place) != Some(&e.plant.polity)
                || self.ledger.carried_forward(&e.payer).is_none() {
                return Err(invalid("invalid settled construction"));
            }
            return Ok(());
        }
        if !self.has_construction_batch(project) {
            if lots.iter().any(|(good, _)| self.ledger.payment(&receipt(project, good)).is_some()) {
                return Err(invalid("unbatched construction delivery"));
            }
            return Ok(()); // Legacy project. Unfinished contracts must still procure their materials.
        }
        let e = record.economy.as_ref().filter(|e| self.market_unit_at(&e.place) == Some(&e.plant.polity))
            .ok_or_else(|| invalid("construction delivery lacks a valid destination contract"))?;
        let minute = self.delivery_minute(project).ok_or_else(|| invalid("missing construction delivery"))?;
        let center = self.stock_center(&e.plant.polity, &e.place);
        let matches = lots.into_iter().all(|(good, milli)| {
            self.ledger.posted_amount(&receipt(project, good), &e.payer, &e.contractor, &e.kind,
                &reference(&center, good, milli)).is_some()
        });
        if !matches || !(e.contract_minute..=self.clock.snapshot().total_minutes).contains(&minute) {
            return Err(invalid("construction delivery does not match its contract, site or material quantities"));
        }
        Ok(())
    }
}
