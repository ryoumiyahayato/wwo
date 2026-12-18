//! Read and quote real equipment surplus without using the public market's bid
//! or moving inventory. The caller must settle the returned quote separately.
use super::*;

pub(in crate::formal_bootstrap) struct EquipmentFreightQuote {
    pub source: String,
    pub destination: String,
    pub value: i64,
    pub duty: i64,
    pub total: i64,
    pub plan: Plan,
}

impl InitialWorld {
    // Stock stays at the contracting market. Its assigned physical departure
    // must also identify the seller's market when the invoice is restored.
    pub(in crate::formal_bootstrap) fn equipment_route_matches(
        &self, origin: &str, from: &str, to: &str, plan: &Plan,
    ) -> io::Result<bool> {
        Ok(self.transport.freight_terminal(from) == Some(plan.route().from.as_str())
            && self.transport.freight_terminal(to) == Some(plan.route().to.as_str())
            && self.market_unit_at(&plan.route().from) == Some(origin)
            && self.macro_economy.freight_mass("machinery")?.slots_milli(1000)? == plan.load_units())
    }

    pub(in crate::formal_bootstrap) fn equipment_duties(
        &self, origin: &str, receiver: &str, source: &str, destination: &str, value: i64,
    ) -> Vec<(String, i64)> {
        let places = source.strip_prefix("market:center:")
            .zip(destination.strip_prefix("market:center:"));
        self.import_duties(origin, receiver, places, value)
    }

    pub(in crate::formal_bootstrap) fn quote_equipment_import(
        &mut self, destination: &str, cash_limit: i64,
    ) -> io::Result<Option<EquipmentFreightQuote>> {
        const GOOD: &str = "machinery";
        if !(1..=MAX_AMOUNT).contains(&cash_limit) { return Ok(None); }
        let Some(node) = self.macro_economy.local.get(destination) else { return Ok(None); };
        let target_unit = node.unit.clone();
        let Some(to) = destination.strip_prefix("market:center:")
            .or_else(|| self.transport.network().area_node(&target_unit))
            .filter(|place| self.transport.freight_station(place).is_some()).map(str::to_owned)
        else { return Ok(None); };
        let is_aggregate = |key: &str| !key.starts_with("market:center:");
        let policy = self.trade_policy();
        let mass = self.macro_economy.freight_mass(GOOD)?;
        let slots = mass.slots_milli(1000)?;
        let (_, days, _) = self.macro_economy.freight_terms(GOOD).expect("machinery catalogue");
        let now = self.clock.snapshot().total_minutes;
        let choices: Vec<_> = self.macro_economy.local.iter().filter_map(|(key, node)| {
            let stock = node.goods.get(GOOD)?;
            let surplus = if !is_aggregate(key) {
                (stock.inventory - export_reserve(node.funded_daily_orders(GOOD), stock.produced, days)).max(0.)
            } else {
                self.macro_economy.aggregate_surplus(&node.unit, GOOD)
            };
            if key == destination || stock.inventory < 1. || surplus < 1. { return None; }
            let from = key.strip_prefix("market:center:")
                .or_else(|| self.transport.network().area_node(&node.unit))?;
            let invoice = self.macro_economy.construction_input_quote(&node.unit, key, GOOD, 1000).ok()?;
            let ask = invoice as f64;
            (ask.is_finite() && ask > 0. && ask <= cash_limit as f64)
                .then(|| (key.clone(), node.unit.clone(), from.to_owned(), ask))
        }).collect();
        let mut best: Option<EquipmentFreightQuote> = None;
        for (source, origin, from, ask) in choices {
            let places = [from.clone(), to.clone()];
            let Some(modes) = policy.modes(&origin, &target_unit, Some(&places)) else { continue; };
            let Some(path) = self.transport.bulk_route_for_load(&from, &to, modes, slots) else { continue; };
            let duty = |value| self.equipment_duties(&origin, &target_unit, &source, destination, value)
                .into_iter().map(|(_, amount)| amount).sum::<i64>();
            let limit = LotLimit { mass, ask, budget: cash_limit, capital: cash_limit as f64,
                separate: 0, amount: 1., whole_units: true };
            let Some(lot) = limit.quote_at(self, &path, now, duty)? else { continue; };
            if best.as_ref().is_none_or(|prior| lot.landed < prior.total) {
                if !self.equipment_route_matches(&origin, &from, &to, &lot.plan)? {
                    #[cfg(test)]
                    eprintln!("equipment quote rejected day={} source={source} unit={origin} departure={} market={:?} destination={destination}",
                        self.clock.current_day(), lot.plan.route().from, self.market_unit_at(&lot.plan.route().from));
                    continue;
                }
                let duty = duty(lot.value);
                best = Some(EquipmentFreightQuote { source, destination: destination.to_owned(),
                    value: lot.value, duty, total: lot.landed, plan: lot.plan });
            }
        }
        Ok(best)
    }
}

// Consume a specific firm's existing hold in the same commit that pays the
// seller, carrier escrow and customs. It is not a wholesale reserve draw.
impl EquipmentFreightQuote {
    pub(in crate::formal_bootstrap) fn debit_reserved_invoice(
        &self, ledger: &mut crate::formal_ledger::Ledger, hold: &str, buyer: &str,
        seller: &str, duties: &[(String, i64)], purchase_ref: &str, carriage: u64, minute: i64,
    ) -> io::Result<()> {
        use crate::formal_ledger::{PaymentLeg, TRANSPORT_ACCOUNT};
        use crate::formal_save::invalid;
        let Some((_, _, held)) = ledger.machine_holds().find(|&(k, from, _)| k == hold && from == buyer)
        else { return Err(invalid("equipment freight reservation belongs to another account")); };
        let sum: i128 = duties.iter().map(|(_, amount)| i128::from(*amount)).sum();
        let fare = self.plan.fare_centimes();
        let total = i128::from(self.value) + i128::from(fare) + sum;
        if total != i128::from(self.total) || sum != i128::from(self.duty)
            || !(1..=MAX_AMOUNT).contains(&self.value) || !(1..=MAX_AMOUNT).contains(&fare)
            || total > i128::from(held) || duties.iter().any(|(_, amount)| *amount <= 0)
            || purchase_ref.is_empty() || carriage == 0
        { return Err(invalid("equipment freight invoice exceeds the signed hold or disagrees with the quote")); }
        let goods = format!("purchase:{purchase_ref}");
        let freight = format!("transport:fare:{carriage}");
        let freight_ref = format!("transport:{carriage}");
        let duty_ids: Vec<_> = (0..duties.len()).map(|i| format!("equipment-duty:{carriage}:{i}")).collect();
        let mut legs = vec![
            PaymentLeg { id: &goods, from: buyer, to: seller, amount: self.value,
                kind: "purchase", reference: purchase_ref },
            PaymentLeg { id: &freight, from: buyer, to: TRANSPORT_ACCOUNT, amount: fare,
                kind: "transport_fare", reference: &freight_ref },
        ];
        legs.extend(duty_ids.iter().zip(duties).map(|(id, (account, amount))| PaymentLeg {
            id, from: buyer, to: account, amount: *amount, kind: "import_duty", reference: purchase_ref,
        }));
        ledger.batch_payment(hold, &legs, minute, &BTreeMap::from([(hold, held)]))
    }
}
