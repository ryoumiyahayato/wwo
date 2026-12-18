//! Commercial terms are decided before booking. Only OpenMarket touches
//! background producer capital, reserves and the public price history.
use super::*;
use crate::formal_bootstrap::market_party::MarketFirm;
use std::borrow::Cow;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettlementMode {
    #[default]
    OpenMarket,
    InternalReference(Box<Agreement>),
    DirectAllocation,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Agreement {
    pub seller: MarketFirm,
    pub buyer: MarketFirm,
    pub unit_centimes: i64,
}

impl Agreement {
    pub(crate) fn invoice(&self, milli: i64) -> io::Result<i64> {
        if !(1..=MAX_AMOUNT).contains(&self.unit_centimes) || !(1..=MAX_AMOUNT).contains(&milli)
            || self.buyer.org == self.seller.org || self.buyer.account == self.seller.account {
            return Err(invalid("invalid internal reference terms"));
        }
        let value = (i128::from(self.unit_centimes) * i128::from(milli) + 999) / 1000;
        if value > i128::from(MAX_AMOUNT) { return Err(invalid("reference invoice overflow")); }
        Ok(value as i64)
    }
}

impl SettlementMode {
    pub(super) fn public(&self) -> bool { matches!(self, Self::OpenMarket) }

    pub(super) fn fare(&self, plan: &Plan) -> i64 {
        if matches!(self, Self::DirectAllocation) { 0 } else { plan.fare_centimes() }
    }

    pub(super) fn payer(&self, market: &str) -> Option<Cow<'_, str>> {
        match self {
            Self::OpenMarket => Some(Cow::Owned(Ledger::market_account_id(market))),
            Self::InternalReference(terms) => Some(Cow::Borrowed(&terms.buyer.account)),
            Self::DirectAllocation => None,
        }
    }
}

impl TradeCarriage {
    pub(super) fn refund_unused(&self, market: &str, shipment: &str, transport: &Operations,
        ledger: &mut Ledger, now: i64) -> io::Result<()> {
        let Some(payer) = self.settlement.payer(market) else { return Ok(()) };
        let unused = transport.unused_fare(self.reservation).unwrap_or(0);
        if unused > 0 {
            ledger.transfer(&format!("held-refund:{}", self.reservation), TRANSPORT_ACCOUNT,
                &payer, unused, now, "cargo_refund", shipment)?;
        }
        Ok(())
    }
}

impl Shipment {
    pub fn settlement(&self) -> &SettlementMode {
        self.carriage.as_ref().map_or(&SettlementMode::OpenMarket, |c| &c.settlement)
    }

    pub(super) fn valid_invoice(&self) -> bool {
        match self.settlement() {
            SettlementMode::OpenMarket => self.value_centimes > 0,
            SettlementMode::DirectAllocation => self.value_centimes == 0,
            SettlementMode::InternalReference(terms) => {
                let milli = (self.units * 1000.).round() as i64;
                milli as f64 / 1000. == self.units && terms.invoice(milli).ok() == Some(self.value_centimes)
            }
        }
    }

    pub(super) fn check_payments(&self, c: &TradeCarriage, ledger: &Ledger, origin: &str, destination: &str) -> bool {
        let goods = format!("goods:{}", self.id);
        let freight = format!("carriage:{}", c.reservation);
        let Some(payer) = c.settlement.payer(destination) else {
            return c.fare_centimes == 0 && self.value_centimes == 0 && !ledger.has_payment_batch(&self.id)
                && ledger.payment(&goods).is_none() && ledger.payment(&freight).is_none()
                && ledger.payment(&format!("held-refund:{}", c.reservation)).is_none()
                && ledger.payment(&format!("carriage-earned:{}", c.reservation)).is_none();
        };
        if !ledger.has_payment(&freight, &payer, TRANSPORT_ACCOUNT, c.fare_centimes, "freight", &self.id) {
            return false;
        }
        let seller = match &c.settlement {
            SettlementMode::InternalReference(terms) => Cow::Borrowed(terms.seller.account.as_str()),
            _ if self.internal_transfer() => return true,
            _ => Cow::Owned(Ledger::market_account_id(origin)),
        };
        ledger.has_payment(&goods, &payer, &seller, self.value_centimes, "goods", &self.id)
    }
}

impl MacroEconomy {
    pub(super) fn settle_dispatch(&mut self, row: &Shipment, source: &str, destination: &str, ledger: &mut Ledger, now: i64) -> io::Result<()> {
        let c = row.carriage.as_ref().unwrap();
        let (origin, receiver) = (row.origin.as_str(), row.destination.as_str());
        let (id, value, fare) = (row.id.as_str(), row.value_centimes, c.fare_centimes);
        let Some(payer) = c.settlement.payer(&self.markets[receiver].id) else { return Ok(()) };
        let seller = match &c.settlement {
            SettlementMode::InternalReference(terms) => Cow::Borrowed(terms.seller.account.as_str()),
            _ => {
                if self.local[destination].producer_cash < value as f64 {
                    return Err(invalid("importer working capital exhausted"));
                }
                Cow::Owned(Ledger::market_account_id(&self.markets[origin].id))
            }
        };
        let goods_id = format!("goods:{id}");
        let fare_id = format!("carriage:{}", c.reservation);
        let legs = [
            PaymentLeg { id: &goods_id, from: &payer, to: &seller, amount: value, kind: "goods", reference: id },
            PaymentLeg { id: &fare_id, from: &payer, to: TRANSPORT_ACCOUNT, amount: fare, kind: "freight", reference: id },
        ];
        if matches!(c.settlement, SettlementMode::InternalReference(_)) {
            #[cfg(test)] crate::shadow489::emit("private_dispatch", "unit\tcenter\tid\torigin\tsource_center\tgood\tvalue\tfreight\tpayer\tpayee", format_args!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", receiver, destination, id, origin, source, row.commodity, value, fare, payer, seller));
            return ledger.batch_payment(id, &legs, now, &BTreeMap::new());
        }
        let internal = origin == receiver;
        let receipts_due = Self::producer_receipts_due(&self.producer_receipts, receiver);
        let seller_market = self.markets[origin].id.clone();
        let market = self.markets.get_mut(receiver).unwrap();
        let pay = |ledger: &mut Ledger, _: &str| {
            ledger.with_market_seller(&seller_market, |l| {
                l.batch_payment(id, if internal { &legs[1..] } else { &legs }, now, &BTreeMap::new())
            })
        };
        // First the market's own free cash, then this shop's posted receipts,
        // finally finite specie. The goods leg alone may use import specie.
        let bill = if internal { fare } else {
            value.checked_add(fare).filter(|n| (0..=MAX_AMOUNT).contains(n))
                .ok_or_else(|| invalid("invalid landed cost"))?
        };
        let staple = market.staple_deficit && super::local::staple(&row.commodity);
        let free = market.available_cash(ledger, receipts_due);
        let reserved_cash = if staple { market.staple_cash.min(market.total_free_cash(ledger, receipts_due)).min(bill) } else { 0 };
        let special = if staple { market.import_budget().min(bill - reserved_cash) } else { 0 };
        let shortfall = (bill - reserved_cash - special - free).max(0);
        let draw = self.reorders.get_mut(destination);
        let used = draw.as_ref().map_or(0, |r| r.left().min(shortfall));
        #[cfg(test)] let snapshot_489=(market.staple_cash.min(market.total_free_cash(ledger, receipts_due)),market.import_budget(),draw.as_ref().map_or(0, |r| r.left()),market.convertible());
        let market_id = market.id.clone();
        // shortfall already excludes all prior seller claims and reservations.
        // Repricing the market's free cash after the transfer would pledge
        // this order's earmarked proceeds against those same claims again.
        // The callback is reached only after the exact draw has been posted.
        let mut dispatch = |ledger: &mut Ledger| -> io::Result<()> {
            let deficit = shortfall - used;
            let imports = if staple { special } else if internal || market.staple_deficit { 0 }
                else { deficit.min(value).min(market.import_budget()) };
            let regular = if staple { deficit } else { deficit - imports };
            if regular > market.convertible() {
                return Err(invalid(if internal { "market cannot fund the purchase" } else { "import not funded" }));
            }
            let ordinary = &mut market.convertible;
            ledger.pay_with_market_reserve(&market_id, &mut market.import_specie, imports, &goods_id, now, |ledger, _| {
                ledger.pay_with_market_reserve(&market_id, ordinary, regular, id, now, pay)
            })?;
            market.withdraw_float(regular as f64);
            Ok(())
        };
        if used > 0 {
            ledger.pay_reorder(draw.unwrap(), destination, &market_id, now, id, used, dispatch)?;
            // Unused proceeds stay in the original account and remain in
            // sales for tomorrow. Never distribute today's consumed draw.
            self.local.get_mut(destination).unwrap().sales -= used as f64;
        } else {
            dispatch(ledger)?;
        }
        market.staple_cash -= reserved_cash;
        #[cfg(test)] {
            let imports=snapshot_489.1-market.import_budget();
            crate::shadow489::emit("dispatch", "unit\tcenter\tid\torigin\tsource_center\tgood\tvalue\tfreight\tstaple\tprotected_cash\timport_reserve\tordinary_cash\treorder\tordinary_reserve\tinternal\tstaple_deficit\tpre_protected\tpre_import\tpre_regular_cash\tpre_reorder\tpre_regular_reserve\tmarket_account", format_args!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", receiver, destination, id, origin, source, row.commodity, if internal{0}else{value}, fare, staple, reserved_cash, imports, bill-reserved_cash-special-shortfall, used, shortfall-used-(imports-special), internal, market.staple_deficit, snapshot_489.0, snapshot_489.1, free, snapshot_489.2, snapshot_489.3, payer));
        }
        self.local.get_mut(destination).unwrap().producer_cash -= value as f64;
        let producer = self.local.get_mut(source).unwrap();
        producer.history.fill(&mut self.trade_sequence, self.inputs.indexes[&row.commodity],
            value as f64 / row.units, row.units);
        if internal {
            producer.producer_cash += value as f64;
            producer.sales += value as f64;
        } else {
            Self::update_producer_receipts(&mut self.producer_receipts, producer, value);
        }
        #[cfg(test)]
        soak::dispatch(&row.commodity, row.units, value);
        Ok(())
    }
}

impl SettlementMode {
    pub(super) fn can_rebook(&self, market: &Market, ledger: &Ledger, fare: i64, due: i64) -> bool {
        match self {
            Self::OpenMarket => market.available_trade_budget(ledger, due) >= fare,
            Self::InternalReference(terms) => ledger.default_account(&terms.buyer.firm)
                .is_some_and(|a| a.account_id == terms.buyer.account && a.available >= fare),
            Self::DirectAllocation => true,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn pay_rebooking(&self, market: &mut Market, ledger: &mut Ledger, fare: i64, due: i64,
        now: i64, reservation: u64, shipment: &str) -> io::Result<()> {
        let Some(payer) = self.payer(&market.id) else { return Ok(()) };
        let reference = format!("carriage:{reservation}");
        let pay = |ledger: &mut Ledger, _: &str| {
            ledger.transfer(&reference, &payer, TRANSPORT_ACCOUNT, fare, now, "freight", shipment)
        };
        if self.public() { market.pay_order(ledger, fare, due, &reference, now, pay) }
        else { pay(ledger, &market.id) }
    }
}

impl MacroEconomy {
    pub(super) fn settle_carrier(&self, row: &Shipment, c: &TradeCarriage, transport: &mut Operations,
        ledger: &mut Ledger, now: i64) -> io::Result<()> {
        let Some(buyer) = c.settlement.payer(&self.markets[&row.destination].id) else { return Ok(()) };
        let plan = transport.plan(c.reservation).expect("completed trade");
        if !ledger.has_payment(&format!("carriage:{}", c.reservation), &buyer, TRANSPORT_ACCOUNT,
            c.fare_centimes, "freight", &row.id) {
            return Err(invalid("unfunded macro carrier settlement"));
        }
        if let Some(carrier) = plan.route().carrier_account_id.as_deref() {
            if !ledger.is_carrier_account(carrier) { return Err(invalid("invalid carrier")); }
            ledger.transfer(&format!("carriage-earned:{}", c.reservation),
                TRANSPORT_ACCOUNT, carrier, c.fare_centimes, now, "freight", &row.id)?;
        } else {
            let supplier = c.stock_markets.as_ref().map_or(&self.markets[&row.origin].id, |pair| &pair[0]);
            transport.earn_line_fare(c.reservation, supplier);
        }
        Ok(())
    }

    // All lots in this arrival group are on the shelf. Add only the new
    // assessment to their pooled book value, never the outstanding balance.
    pub(crate) fn capitalize_duty(&mut self, index: usize, duty: i64) {
        let row = &self.last_arrivals[index];
        let key = self.receiving_market(row);
        let stock = self.local.get_mut(&key).unwrap().goods.get_mut(&row.commodity).unwrap();
        if stock.inventory > 0. {
            *stock.landed_unit_cost.as_mut().expect("costed import") += duty as f64 / stock.inventory;
        }
    }

    pub(super) fn record_arrival_cost(&mut self, shipment: &Shipment, key: &str) {
        if matches!(shipment.settlement(), SettlementMode::DirectAllocation) { return; }
        let stock = self.local.get_mut(key).unwrap().goods.get_mut(&shipment.commodity).unwrap();
        let fare = shipment.carriage.as_ref().map_or(0, |carriage| carriage.fare_centimes);
        let value = shipment.value_centimes as f64 + fare as f64;
        stock.landed_unit_cost = Some(
            (stock.inventory * stock.landed_unit_cost.unwrap_or_else(|| stock.unit_price()) + value)
                / (stock.inventory + shipment.units),
        );
        self.markets.get_mut(&shipment.destination).unwrap().trade_balance_centimes -= shipment.value_centimes;
        self.markets.get_mut(&shipment.origin).unwrap().trade_balance_centimes += shipment.value_centimes;
    }
}
