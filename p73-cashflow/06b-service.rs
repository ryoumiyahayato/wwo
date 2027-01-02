//! Routine consumables, separate from the scheduled 28-shift overhaul.
//! No stock or no posted free cash => no sale and no synthetic order.
use super::*;

impl MacroEconomy {
    pub(crate) fn service_consumables(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, budget: i64,
        reference: &str, minute: i64, lots: &[(&str, i64)],
    ) -> io::Result<i64> {
        let Some(balance) = ledger.default_account(owner) else { return Ok(0) };
        let Some(local) = self.local.get(center) else { return Ok(0) };
        let from = balance.account_id.to_owned();
        let unit = local.unit.clone();
        let market = self.markets[&unit].id.clone();
        let to = Ledger::market_account_id(&market);
        let limit = budget.min(balance.available).min(MAX_AMOUNT - local.receipts_due);
        if limit <= 0 || from == to || ledger.has_payment_batch(reference) { return Ok(0); }
        let mut room = limit;
        let mut cart = Vec::new();
        for (i, &(good, requested)) in lots.iter().enumerate() {
            if lots[..i].iter().any(|(other, _)| *other == good) {
                return Err(invalid("duplicate service item"));
            }
            if requested <= 0 || room <= 0 { continue; }
            let Some(stock) = local.goods.get(good) else { continue };
            let Some(total) = self.markets[&unit].commodities.get(good) else { continue };
            let physical = (stock.inventory.min(total.inventory) * 1000.).floor() as i64;
            let (mut low, mut high) = (0, requested.min(physical).min(1_000_000_000));
            while low < high {
                let milli = low + (high - low + 1) / 2;
                if self.construction_input_quote(&unit, center, good, milli)
                    .is_ok_and(|cost| cost <= room) {
                    low = milli;
                } else {
                    high = milli - 1;
                }
            }
            if low == 0 { continue; }
            let amount = self.construction_input_quote(&unit, center, good, low)?;
            if amount <= 0 { continue; }
            room -= amount;
            cart.push((format!("{reference}:{good}"), good, low, amount));
        }
        if cart.is_empty() { return Ok(0); }
        ledger.ensure_market_seller(&market)?;
        let legs: Vec<_> = cart.iter().map(|(id, good, _, amount)| PaymentLeg {
            id, from: &from, to: &to, kind: "goods", amount: *amount, reference: good,
        }).collect();
        ledger.batch_payment(reference, &legs, minute, &BTreeMap::new())?;
        // All lots are distinct; local and aggregate stock have both been
        // preflighted. Post tape and paid-order signal exactly once per lot.
        for (id, good, milli, cost) in cart {
            self.credit_purchase(&unit, center, good, milli, |amount| {
                if amount != cost || !ledger.has_payment(&id, &from, &to, cost, "goods", good) {
                    return Err(invalid("consumables invoice mismatch"));
                }
                Ok(())
            })?;
        }
        Ok(limit - room)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn p73b_service_requires_real_budget_and_depletes_stock_once() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let unit = world.player_market_unit().unwrap();
        let mut e = MacroEconomy::initialize(Arc::clone(&world.macro_economy().inputs), world.population_units());
        let center = e.markets[unit].id.clone();
        e.open_local(std::iter::once((center.as_str(),unit,world.population_units()[unit])));
        let mut book = Ledger::initialize_people([]).unwrap();
        book.open_firm("firm:line", "account:line", 2000).unwrap();
        for id in ["steel","machinery","railway_equipment"] {
            e.set_test_local_inventory(&center,id,1.);
        }
        let kit = [("steel",100),("machinery",10),("railway_equipment",5)];
        let funds = book.cash_conservation();
        book.reserve("hold","account:line",2000).unwrap();
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"kit",10,&kit).unwrap(),0);
        book.release("hold",2000).unwrap();
        let paid = e.service_consumables(&mut book,&center,"firm:line",2000,"kit",10,&kit).unwrap();
        assert!(paid > 0);
        assert_eq!(book.default_account("firm:line").unwrap().cash,2000-paid);
        assert_eq!(book.market_cash(&center),paid);
        assert_eq!(e.local[&center].receipts_due,paid);
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"kit",10,&kit).unwrap(),0);
        for (id,milli) in kit {
            assert!((e.local[&center].goods[id].inventory - (1. - milli as f64/1000.)).abs()<1e-8);
        }
        e.set_test_local_inventory(&center,"steel",0.);
        assert_eq!(e.service_consumables(&mut book,&center,"firm:line",2000,"empty",10,&[("steel",10)]).unwrap(),0);
        assert_eq!(book.cash_conservation(),funds);
    }
}
