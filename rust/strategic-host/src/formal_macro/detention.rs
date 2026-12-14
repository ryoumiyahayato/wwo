//! The invoice changes hands at dispatch. A stranded lot belongs to the
//! buyer until returned or liquidated. Unused freight is refunded at detention.
use super::*;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CargoLoss {
    pub units: f64,
    pub centimes: i128,
}

impl MacroEconomy {
    pub(super) fn close_detention(&mut self, position: u64, transport: &mut Operations) {
        let row = self.shipments.remove(&position).unwrap();
        let id = row.carriage.unwrap().reservation;
        transport.finish(id);
        self.trade_positions.remove(&id);
        self.shipment_view.take();
        self.stock_revision += 1;
    }

    fn write_off(&mut self, row: &Shipment, recovered: i64, damaged: bool) {
        if !damaged && recovered == row.value_centimes { return; }
        let buyer = self.receiving_market(row);
        let loss = self.local.get_mut(&buyer).unwrap().cargo_losses.entry(row.commodity.clone()).or_default();
        if damaged { loss.units += row.units; }
        loss.centimes += i128::from(row.value_centimes - recovered);
    }

    pub(super) fn return_goods(&mut self, row: &Shipment, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        let source = row.carriage.as_ref().unwrap().stock_markets.as_ref()
            .map_or(&self.markets[&row.origin].id, |p| &p[0]).clone();
        let id = format!("return:{}", row.id);
        let value = row.value_centimes;
        let recovered = match row.settlement() {
            SettlementMode::DirectAllocation => 0,
            SettlementMode::InternalReference(t) => {
                let refund = ledger.default_account(&t.seller.firm)
                    .filter(|a| a.account_id == t.seller.account).map_or(0, |a| a.available.clamp(0, value));
                if refund > 0 {
                    ledger.transfer(&id, &t.seller.account, &t.buyer.account, refund, now, "cargo_refund", &row.id)?;
                }
                refund
            }
            SettlementMode::OpenMarket => {
                let buyer = self.receiving_market(row);
                let seller = self.local.get_mut(&source).unwrap();
                // Reverse unredeemed proceeds on the ledger. Already redeemed
                // proceeds and domestic transfers reside in producer capital.
                let unpaid = if row.internal_transfer() { 0 } else {
                    seller.receipts_due.min(value).min(ledger.market_cash(&self.markets[&row.origin].id))
                };
                if unpaid > 0 {
                    ledger.transfer(&id, &Ledger::market_account_id(&self.markets[&row.origin].id),
                        &Ledger::market_account_id(&self.markets[&row.destination].id),
                        unpaid, now, "cargo_refund", &row.id)?;
                    Self::update_producer_receipts(&mut self.producer_receipts, seller, -unpaid);
                }
                let cash = (seller.producer_cash.floor() as i64).clamp(0, value - unpaid);
                seller.producer_cash -= cash as f64;
                seller.sales = (seller.sales - cash as f64).max(0.);
                let receiver = self.local.get_mut(&buyer).unwrap();
                receiver.producer_cash += cash as f64;
                Self::update_producer_receipts(&mut self.producer_receipts, receiver, unpaid);
                unpaid + cash
            }
        };
        self.receive_stock(&source, &row.commodity, &row.origin, row.units);
        self.write_off(row, recovered, false);
        Ok(())
    }

    pub(super) fn salvage_goods(&mut self, row: &Shipment, station: &str, transport: &Operations,
        ledger: &mut Ledger, now: i64) -> io::Result<()> {
        let Some(unit) = transport.freight_unit(station).filter(|u| self.markets.contains_key(*u)) else {
            self.write_off(row, 0, true);
            return Ok(());
        };
        let mut key = format!("market:center:{station}");
        if !self.local.get(&key).is_some_and(|m| m.unit == unit) {
            key = self.markets[unit].id.clone();
        }
        let buyer = self.receiving_market(row);
        let mut recovered = 0;
        if let Some(payee) = row.settlement().payer(&self.markets[&row.destination].id) {
            // Distress sale at half of the lower of invoice and local value.
            let local = &self.local[&key];
            let value = (local.goods[&row.commodity].unit_price() * row.units).floor() as i64;
            let price = value.min(row.value_centimes) / 2;
            let payer = Ledger::market_account_id(&self.markets[unit].id);
            let internal = payer == payee;
            if price <= 0 || local.producer_cash < price as f64 || (!internal && self.trade_budget(unit, ledger) < price) {
                self.write_off(row, 0, true);
                return Ok(());
            }
            if !internal {
                let due = Self::producer_receipts_due(&self.producer_receipts, unit);
                let id = format!("salvage:{}", row.id);
                self.markets.get_mut(unit).unwrap().pay_order(ledger, price, due, &id, now, |ledger, _| {
                    ledger.transfer(&id, &payer, &payee, price, now, "goods", &row.id)
                })?;
            }
            self.local.get_mut(&key).unwrap().producer_cash -= price as f64;
            if row.settlement().public() {
                let node = self.local.get_mut(&buyer).unwrap();
                if internal { node.producer_cash += price as f64; }
                else { Self::update_producer_receipts(&mut self.producer_receipts, node, price); }
            }
            recovered = price;
        }
        // A direct allocation is reassigned in kind. No fictitious invoice,
        // public price print, customs claim or arrival at the original buyer.
        self.receive_stock(&key, &row.commodity, unit, row.units);
        self.write_off(row, recovered, false);
        Ok(())
    }
}
