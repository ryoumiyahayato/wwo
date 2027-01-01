//! The invoice changes hands at dispatch. A stranded lot belongs to the
//! buyer until returned or liquidated. Unused freight is refunded at detention.
use super::*;

// Physical exits can settle without a cash receipt. Observe them only while
// the existing multi-day world test is collecting the treasury ledger.
#[cfg(test)]
thread_local! {
    static RELIEF_EXITS: std::cell::RefCell<Option<Vec<(String, &'static str, f64)>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
impl MacroEconomy {
    pub(crate) fn take_relief_exits(&self) -> Vec<(String, &'static str, f64)> {
        RELIEF_EXITS.with(|slot| slot.replace(Some(Vec::new())).unwrap_or_default())
    }

    pub(crate) fn observe_relief_wait(row: &Shipment, now: i64, why: &str) {
        if now / MINUTES_PER_DAY % 28 == 0 && RELIEF_EXITS.with(|slot| slot.borrow().is_some()) {
            println!("day {} public relief custody {} net kg {:.6} {why}",
                now / MINUTES_PER_DAY, row.id, row.net_at(now)*1000.);
        }
    }

    pub(super) fn observe_relief_exit(row: &Shipment, reason: &'static str, net: f64) {
        if !matches!(row.settlement(), SettlementMode::Relief(_)) { return; }
        RELIEF_EXITS.with(|slot| {
            if let Some(rows) = slot.borrow_mut().as_mut() {
                rows.push((row.id.clone(), reason, net));
                println!("public relief exit {} {} {:?} {reason} gross/net kg {:.3}/{:.6}",
                    row.id, row.commodity, row.carriage.as_ref().and_then(|c| c.stock_markets.as_ref()),
                    row.units*1000., net*1000.);
            }
        });
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CargoLoss {
    pub units: f64,
    pub centimes: i128,
}

impl TradeCarriage {
    pub(super) fn cancel_duty_hold(&self, id: &str, market: &str, ledger: &mut Ledger) -> io::Result<()> {
        if self.import_duties.is_none() { return Ok(()); }
        let payer = self.settlement.payer(market).ok_or_else(|| invalid("no buyer for cargo hold"))?;
        ledger.cancel_import_duty(id, &payer)
    }
}

impl MacroEconomy {
    /// The enterprise shelf was debited at shipment; a merchant casualty is a
    /// write-off of the buyer's booked cargo, not a new debit to that shelf.
    pub(crate) fn record_arsenal_cargo_loss(&mut self, center:&str, good:&str, milli:i64, invoice:i64) {
        let loss=self.local.get_mut(center).expect("validated destination warehouse").cargo_losses
            .entry(good.into()).or_default();
        loss.units+=milli as f64/1000.;
        loss.centimes+=i128::from(invoice);
    }

    pub(super) fn close_detention(&mut self, position: u64, transport: &mut Operations) {
        let row = self.shipments.remove(&position).unwrap();
        #[cfg(test)]
        l1_split_ledger::transit(self, &row, "closed_gross", row.units);
        let id = row.carriage.unwrap().reservation;
        transport.finish(id);
        self.trade_positions.remove(&id);
        self.shipment_view.take();
        self.stock_revision += 1;
    }

    pub(super) fn write_off(&mut self, row: &Shipment, recovered: i64, damaged: bool) {
        if !damaged && recovered == row.value_centimes { return; }
        let buyer = self.receiving_market(row);
        let loss = self.local.get_mut(&buyer).unwrap().cargo_losses.entry(row.commodity.clone()).or_default();
        if damaged { loss.units += row.units; }
        loss.centimes += i128::from(row.value_centimes - recovered);
        #[cfg(test)]
        if damaged { l1_split_ledger::transit(self, row, "loss", row.units); }
    }

    // A cancelled wholesale load may wait at its origin or be sold at a
    // different station. The invoice shortfall is already in write_off.
    fn release_detained(&mut self, row: &Shipment, key: &str, unit: &str, now: i64) {
        let net = row.net_at(now);
        if net < row.units {
            let buyer = self.receiving_market(row);
            self.local.get_mut(&buyer).unwrap().cargo_losses
                .entry(row.commodity.clone()).or_default().units += row.units - net;
        }
        #[cfg(test)]
        {
            l1_split_ledger::transit(self, row, "arrival", net);
            l1_split_ledger::transit(self, row, "loss", row.units - net);
            if !row.settlement().public() {
                l1_split_ledger::transit(self, row, "explicit_org_arrival", net);
            }
        }
        self.unload_hold(key,row);
        if aden::bound(row) {
            // A return or distress sale is local to this station, including
            // when the station happens to be the financing merchant's home.
            self.receive_stock(key, &row.commodity, unit, net);
        } else {
            self.land_cargo(key, row, unit, net);
        }
    }

    pub(super) fn retain_relief(&mut self, position: u64, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        let row = self.shipments.get_mut(&position).unwrap();
        let c = row.carriage.as_mut().unwrap();
        c.cancel_duty_hold(&row.id, &self.markets[&row.destination].id, ledger)?;
        let SettlementMode::Relief(t) = &mut c.settlement else { unreachable!() };
        c.import_duties = None;
        c.returning = true;
        t.custody_since = Some(if c.held { now } else { c.arrival_minute });
        self.shipment_view.take();
        self.stock_revision += 1;
        #[cfg(test)]
        Self::observe_relief_exit(row, "custody", row.net_at(now));
        Ok(())
    }

    pub(crate) fn relief_resale_price(&self, row: &Shipment, ledger: &Ledger, now: i64)
        -> Result<i64, &'static str> {
        let SettlementMode::Relief(t) = row.settlement() else { return Err("非公粮合同") };
        let source = row.carriage.as_ref().and_then(|c| c.stock_markets.as_ref()).ok_or("缺原仓")?;
        let local = self.local.get(&source[0]).ok_or("缺原仓")?;
        let price = distress_price(row, local.goods[&row.commodity].unit_price(), row.net_at(now));
        if price <= 0 { return Err("折价不足一个记账单位"); }
        if local.producer_cash < price as f64 || self.trade_budget(&row.origin, ledger) < price {
            return Err("原仓可用买款不足");
        }
        if ledger.default_account(&t.owner).is_none_or(|a| a.account_id != t.payer)
            || ledger.room_for_receipt(&t.payer).is_none_or(|room| room < price) {
            return Err("原国库无法收款");
        }
        Ok(price)
    }

    pub(super) fn return_goods(&mut self, row: &Shipment, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        let source = row.carriage.as_ref().unwrap().stock_markets.as_ref()
            .map_or(&self.markets[&row.origin].id, |p| &p[0]).clone();
        let id = format!("return:{}", row.id);
        let value = row.value_centimes;
        let recovered = match row.settlement() {
            SettlementMode::DirectAllocation => 0,
            SettlementMode::Relief(_) => return Err(invalid("公粮须由原国库保管或有偿处置")),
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
        row.carriage.as_ref().unwrap().cancel_duty_hold(&row.id, &self.markets[&row.destination].id, ledger)?;
        let arrival = row.carriage.as_ref().filter(|c| !c.held).map_or(now, |c| c.arrival_minute);
        self.release_detained(row, &source, &row.origin, arrival);
        self.write_off(row, recovered, false);
        Ok(())
    }

    pub(super) fn salvage_goods(&mut self, row: &Shipment, station: &str, transport: &Operations,
        ledger: &mut Ledger, now: i64) -> io::Result<bool> {
        if !self.salvage_goods_to(row, station, transport, ledger, now, None)? {
            return Ok(false);
        }
        row.carriage.as_ref().unwrap().cancel_duty_hold(&row.id, &self.markets[&row.destination].id, ledger)?;
        Ok(true)
    }

    pub(crate) fn last_allocation_id(&self) -> &str {
        &self.shipments.last_key_value().expect("just dispatched").1.id
    }

    /// A command allocation is the only non-commercial shipment without
    /// a seller or a payable. Its immutable lot ID survives re-booking.
    pub(crate) fn army_lot(&self, lot: &str) -> Option<&Shipment> {
        let key = lot.strip_prefix("formal_shipment:")?.parse::<u64>().ok()?;
        self.shipments.get(&key).filter(|row| row.id == lot && row.value_centimes == 0
            && matches!(row.settlement(), SettlementMode::DirectAllocation))
    }

    pub(crate) fn collect_army_lot(&mut self, lot: &str, station: &str,
        transport: &mut Operations, ledger: &mut Ledger, now: i64, store: &mut i64) -> io::Result<()> {
        let row = self.army_lot(lot).ok_or_else(|| invalid("unknown allocation"))?.clone();
        let carriage = row.carriage.as_ref().filter(|c| !c.returning)
            .ok_or_else(|| invalid("no inbound allocation"))?;
        let id = carriage.reservation;
        if transport.held(id).or_else(|| transport.completed(id)) != Some(station)
            || self.trade_positions.get(&id).and_then(|key| self.shipments.get(key)) != Some(&row) {
            return Err(invalid("allocation is not at this station"));
        }
        self.salvage_goods_to(&row, station, transport, ledger, now, Some(store))?;
        self.close_detention(self.trade_positions[&id], transport);
        Ok(())
    }

    fn salvage_goods_to(&mut self, row: &Shipment, station: &str, transport: &Operations,
        ledger: &mut Ledger, now: i64, store: Option<&mut i64>) -> io::Result<bool> {
        if let Some(receiver) = store {
            let milli = (row.units * 1000.).round() as i64;
            if !matches!(row.settlement(), SettlementMode::DirectAllocation)
                || milli <= 0 || milli as f64 / 1000. != row.units {
                return Err(invalid("inexact non-cash allotment"));
            }
            *receiver = receiver.checked_add(milli).filter(|n| *n <= crate::formal_ledger::MAX_AMOUNT)
                .ok_or_else(|| invalid("allotment store overflow"))?;
            #[cfg(test)]
            l1_split_ledger::transit(self, row, "recipient_inventory", row.units);
            return Ok(true);
        }
        let remaining = row.net_at(now);
        let Some(unit) = transport.freight_unit(station).filter(|u| self.markets.contains_key(*u)) else {
            if remaining > 0. { return Ok(false); }
            self.write_off(row, 0, true);
            return Ok(true);
        };
        let mut key = format!("market:center:{station}");
        if aden::bound(row) && remaining > 0. && !self.local.get(&key).is_some_and(|m| m.unit == unit) {
            // No transfer from a stranded hull to a distant national shelf.
            return Ok(false);
        }
        if row.carriage.as_ref().is_some_and(|c| susu::dedicated(c.centers.as_ref())) {
            key = match station {
                susu::SHORE | "water:cshapes_gw_850:pangkalan_susu" => susu::CENTER,
                susu::SG | "water:cshapes_gw_827:singapore_city" => susu::SG_CENTER,
                _ => return Ok(false),
            }.into();
            if self.local.get(&key).is_none_or(|m| m.unit != unit) {return Ok(false);}
        }
        if !self.local.get(&key).is_some_and(|m| m.unit == unit) {
            key = self.markets[unit].id.clone();
        }
        if matches!(row.settlement(), SettlementMode::Relief(_)) {
            if !row.relief_in_custody() || unit != row.origin { return Ok(false); }
            key = row.carriage.as_ref().unwrap().stock_markets.as_ref().unwrap()[0].clone();
        }
        let buyer = self.receiving_market(row);
        let mut recovered = 0;
        if let Some(payee) = row.settlement().payer(&self.markets[&row.destination].id) {
            // Distress sale at half of the lower of invoice and local value.
            let local = &self.local[&key];
            let price = distress_price(row, local.goods[&row.commodity].unit_price(), remaining);
            let payer = Ledger::market_account_id(&self.markets[unit].id);
            let internal = payer == payee;
            if price <= 0 || local.producer_cash < price as f64 || (!internal && self.trade_budget(unit, ledger) < price) {
                // No funded sale is not a physical casualty. Keep the existing lot and lien.
                if remaining > 0. { return Ok(false); }
                self.write_off(row, 0, true);
                return Ok(true);
            }
            if !internal {
                let due = Self::producer_receipts_due(&self.producer_receipts, unit);
                let id = format!("salvage:{}", row.id);
                self.markets.get_mut(unit).unwrap().pay_order(ledger, price, due, &id, now, |ledger, _| {
                    let leg = crate::formal_ledger::PaymentLeg { id: &id, from: &payer, to: &payee,
                        amount: price, kind: "goods", reference: &row.id };
                    ledger.checkout_counter(&id, &[leg], now)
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
        self.release_detained(row, &key, unit, now);
        self.write_off(row, recovered, false);
        #[cfg(test)]
        Self::observe_relief_exit(row, "salvaged", remaining);
        Ok(true)
    }
}

fn distress_price(row: &Shipment, unit_price: f64, remaining: f64) -> i64 {
    ((unit_price * remaining).floor() as i64).min(row.value_centimes) / 2
}
