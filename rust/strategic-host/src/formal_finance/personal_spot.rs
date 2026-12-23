//! Personal spot sales are purchases for existing market stock, not freight.
//! Never call Market::pay_order here: it can issue against a gold shortfall.
use super::{invalid, FreightBid, Ledger, MacroEconomy, PaymentLeg, MAX_AMOUNT};
use std::io;

impl MacroEconomy {
    pub(crate) fn receive_personal_stock(
        &mut self, unit: &str, bid: FreightBid, ledger: &mut Ledger,
        seller: &str, sale: &str, minute: i64,
    ) -> io::Result<()> {
        let FreightBid { stock_center: center, commodity_id: good, quantity_milli,
            amount_centimes: amount, .. } = bid;
        let local = self.local.get(&center).filter(|n| n.unit == unit)
            .ok_or_else(|| invalid("wrong personal sale market"))?;
        let market = &self.markets[unit];
        let quantity = quantity_milli as f64 / 1000.;
        let add_stock = |current: f64| {
            let next = current + quantity;
            if !next.is_finite() || current < 0. || next <= current || next > MAX_AMOUNT as f64 / 1000.
                || ((next - current) * 1000.).round() as i64 != quantity_milli {
                return Err(invalid("sale exceeds inventory precision"));
            }
            Ok(next)
        };
        let local_next = add_stock(local.goods[&good].inventory)?;
        let total_next = add_stock(market.commodities[&good].inventory)?;

        // Exclude producer receivables first. A center may additionally draw
        // its own past cleared income, capped by its physical till. One batch
        // commits both debits, so a failed sale cannot strand a float advance.
        let due = Self::producer_receipts_due(&self.producer_receipts, unit);
        let free = market.available_cash(ledger, due).min(amount);
        let clearing = amount - free;
        let to = ledger.default_account(seller).ok_or_else(|| invalid("missing seller account"))?.account_id.to_owned();
        let posted_id = format!("{sale}:market");
        let cleared_id = format!("{sale}:producer");
        let market_account = Ledger::market_account_id(&market.id);
        let mut legs = Vec::with_capacity(2);
        if free > 0 {
            legs.push(PaymentLeg { id: &posted_id, from: &market_account, to: &to, amount: free,
                kind: "goods", reference: &center });
        }
        if clearing > 0 {
            if !local.producer_cash.is_finite() || local.producer_cash < clearing as f64
                || ledger.producer_budgets(minute).get(&center).copied().unwrap_or(0) < clearing {
                return Err(invalid("local market lacks uncommitted cash"));
            }
            legs.push(PaymentLeg { id: &cleared_id, from: crate::formal_ledger::SOURCE, to: &to,
                amount: clearing, kind: "producer_receipts", reference: &center });
        }
        ledger.checkout_counter(sale, &legs, minute)?;
        let local = self.local.get_mut(&center).unwrap();
        local.producer_cash -= clearing as f64;
        #[cfg(test)]
        crate::formal_macro::l1_split_ledger::mutation(Some(&center), &good,
            crate::formal_macro::l1_split_ledger::Kind::TradeIn, quantity, local.goods[&good].inventory);
        let received = local.goods.get_mut(&good).unwrap();
        received.manufactured_here = false;
        received.inventory = local_next;
        self.markets.get_mut(unit).unwrap().commodities.get_mut(&good).unwrap().inventory = total_next;
        self.stock_revision += 1;
        Ok(())
    }
}
