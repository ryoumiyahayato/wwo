//! Construction consumes the complete bill at the job site before work begins.
//! Ledger batches are the durable delivery record, including the market and quantity.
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

fn delivery(project: &ConstructionStart) -> impl Iterator<Item = (&'static str, i64)> {
    materials(project.footprint_m2).into_iter().chain(project.works_recipe().map(|_| {
        ("machinery", i64::from(project.footprint_m2 / 36) * 10)
    }))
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

    pub(in crate::formal_bootstrap::enterprise_construction) fn pay_construction(
        &mut self, project: &ConstructionStart, e: &ConstructionEconomy, charge_work: bool,
    ) -> io::Result<()> {
        if project.works_recipe().is_some() {
            return self.pay_build_lots(project, e, charge_work, Self::works_inputs(project.footprint_m2));
        }
        self.pay_build_lots(project, e, charge_work, materials(project.footprint_m2))
    }

    // One workshop bay runs 1/100 of a catalogue batch (ventures.rs).
    // A complete batch needs one standard machine set; 10 milli-sets = 35 kg.
    pub(in crate::formal_bootstrap) fn works_inputs(area: u32) -> [(&'static str, i64); 4] {
        let [cement, steel, lumber] = materials(area);
        [cement, steel, lumber, ("machinery", i64::from(area / 36) * 10)]
    }

    fn pay_build_lots<const N: usize>(&mut self, project: &ConstructionStart, e: &ConstructionEconomy,
        charge_work: bool, lots: [(&str, i64); N]) -> io::Result<()> {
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
        let ledger = &mut self.ledger;
        self.macro_economy.purchase_construction_inputs(unit, &center, lots, |amounts| {
            let due = amounts.iter().sum::<i64>() + if charge_work { e.cost } else { 0 };
            if due > available {
                return Err(io::Error::new(io::ErrorKind::WouldBlock,
                    format!("insufficient construction funds: need {due}, available {available}")));
            }
            let ids = lots.map(|(good, _)| receipt(project, good));
            let references = lots.map(|(good, milli)| reference(&center, good, milli));
            // Capitalize the materials with the building. Only their sale value
            // enters the catchment's producer receivables and paid goods orders.
            let mut legs = Vec::with_capacity(N + 1);
            if charge_work {
                legs.push(PaymentLeg { id: &e.payment_id, from: &e.payer, to: &e.contractor,
                    amount: e.cost, kind: &e.kind, reference: &project.id });
            }
            for (i, amount) in amounts.into_iter().enumerate() {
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

    // All input receipts must belong to the same delivery minute.
    pub(super) fn delivery_minute(&self, project: &ConstructionStart) -> Option<i64> {
        if !self.has_construction_batch(project) { return None; }
        let mut times = delivery(project)
            .map(|(good, _)| self.ledger.payment_minute(&receipt(project, good)));
        let minute = times.next()??;
        times.all(|time| time == Some(minute)).then_some(minute)
    }

    pub(super) fn validate_construction_delivery(&self, record: &ConstructionRecord) -> io::Result<()> {
        let project = &record.project;
        let lots = delivery(project);
        if !self.has_construction_batch(project) {
            if lots.into_iter().any(|(good, _)| self.ledger.payment(&receipt(project, good)).is_some()) {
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
