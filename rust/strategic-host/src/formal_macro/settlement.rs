//! Commercial terms are decided before booking. Only OpenMarket draws
//! on the receiving warehouse's capital and reserves.
use super::*;
use crate::formal_bootstrap::market_party::MarketFirm;
use std::borrow::Cow;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SettlementMode {
    #[default]
    OpenMarket,
    Relief(Box<ReliefContract>),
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
    pub(super) fn insured(&self) -> bool { matches!(self, Self::OpenMarket | Self::Relief(_)) }
    pub(super) fn public(&self) -> bool { matches!(self, Self::OpenMarket) }

    pub(super) fn fare(&self, plan: &Plan) -> i64 {
        if matches!(self, Self::DirectAllocation) { 0 } else { plan.fare_centimes() }
    }

    pub(crate) fn payer(&self, market: &str) -> Option<Cow<'_, str>> {
        match self {
            Self::OpenMarket => Some(Cow::Owned(Ledger::market_account_id(market))),
            Self::Relief(t) => Some(Cow::Borrowed(&t.payer)),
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
            let receipt = format!("held-refund:{}", self.reservation);
            if !ledger.has_payment(&receipt, TRANSPORT_ACCOUNT, &payer, unused, "cargo_refund", shipment) {
                ledger.transfer(&receipt, TRANSPORT_ACCOUNT, &payer, unused, now, "cargo_refund", shipment)?;
            }
        }
        Ok(())
    }
}

impl Shipment {
    pub fn settlement(&self) -> &SettlementMode {
        self.carriage.as_ref().map_or(&SettlementMode::OpenMarket, |c| &c.settlement)
    }

    pub(super) fn valid_invoice(&self) -> bool {
        if self.carriage.as_ref().is_some_and(|c|c.refrigerated_hold && (!cold_chain::refrigerated(&self.commodity)
            || !c.mass_slots.is_some_and(|s|(1..=cold_chain::HOLD_TONNES).contains(&s)))) {return false}
        if self.carriage.as_ref().is_some_and(|c|c.locally_made_equipment)
            && !matches!(self.commodity.as_str(),"machinery"|"railway_equipment") {return false;}
        if let Some(premium) = self.carriage.as_ref().and_then(|c| c.marine_premium_centimes) {
            if !self.settlement().insured() || self.origin == self.destination || !(1..=self.value_centimes).contains(&premium) {
                return false;
            }
        }
        match self.settlement() {
            SettlementMode::OpenMarket => self.value_centimes > 0,
            SettlementMode::Relief(t) => t.valid(self),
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
        let premium_id = format!("marine-premium:{}", self.id);
        if ledger.posted_amount(&premium_id, &payer, crate::formal_ledger::MARINE_MUTUAL,
            "marine_premium", &self.id) != c.marine_premium_centimes { return false; }
        let seller = match &c.settlement {
            SettlementMode::Relief(t) => return t.check(self, c, ledger, origin),
            SettlementMode::InternalReference(terms) => Cow::Borrowed(terms.seller.account.as_str()),
            _ if self.internal_transfer() => return true,
            _ => Cow::Owned(Ledger::market_account_id(origin)),
        };
        ledger.has_payment(&goods, &payer, &seller, self.value_centimes, "goods", &self.id)
    }
}

impl MacroEconomy {
    /// These are limits on the same posted producer receipts, never an
    /// independent source of money. Recheck both centers before checkout.
    pub(crate) fn settle_consignment(
        &mut self, unit: &str, market: &str, quote: RetailQuote, price: i64,
        advances: &[crate::formal_ledger::PaymentLeg<'_>],
        pay: impl FnOnce(i64) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut draws = BTreeMap::new();
        for leg in advances {
            let total = draws.entry(leg.reference).or_insert(0_i64);
            *total = total.checked_add(leg.amount).ok_or_else(|| invalid("advance overflow"))?;
            if leg.amount <= 0 || !self.local.get(leg.reference)
                .is_some_and(|m| m.producer_cash >= *total as f64) {
                return Err(invalid("unfunded local merchant advance"));
            }
        }
        self.sell_existing_stock(unit, market, quote, price, pay)?;
        for (center, amount) in draws {
            self.local.get_mut(center).unwrap().producer_cash -= amount as f64;
        }
        Ok(())
    }

    pub(super) fn settle_dispatch(&mut self, row: &Shipment, source: &str, destination: &str,
        ledger: &mut Ledger, now: i64, buyer: Option<&mut DailyBuyer>) -> io::Result<()> {
        let c = row.carriage.as_ref().unwrap();
        let (origin, receiver) = (row.origin.as_str(), row.destination.as_str());
        let (id, value, fare) = (row.id.as_str(), row.value_centimes, c.fare_centimes);
        let Some(payer) = c.settlement.payer(&self.markets[receiver].id) else { return Ok(()) };
        let seller = match &c.settlement {
            SettlementMode::Relief(_) => Cow::Owned(Ledger::market_account_id(&self.markets[origin].id)),
            SettlementMode::InternalReference(terms) => Cow::Borrowed(terms.seller.account.as_str()),
            _ => {
                if self.local[destination].producer_cash < value as f64 {
                    return Err(invalid("importer working capital exhausted"));
                }
                Cow::Owned(Ledger::market_account_id(&self.markets[origin].id))
            }
        };
        let goods_id = format!("goods:{id}");
        let duty = Ledger::import_quote_total(c.import_duties.as_deref().unwrap_or_default())?;
        if let SettlementMode::Relief(t) = &c.settlement {
            let producer = self.local.get_mut(source).unwrap();
            if producer.receipts_due > MAX_AMOUNT - value { return Err(invalid("救济货款超过产地应收上限")); }
            ledger.with_market_seller(&self.markets[origin].id, |l| {
                l.checkout_documented_cargo(id, destination, &row.commodity, &payer, &seller, c.reservation,
                    value, fare, duty, c.marine_premium_centimes.unwrap_or(0), t.cap, now, &t.receipt(row, c))
            })?;
            Self::update_producer_receipts(&mut self.producer_receipts, producer, value);
            producer.history.fill(&mut self.trade_sequence, self.inputs.indexes[&row.commodity],
                value as f64 / row.units, row.units);
            return Ok(());
        }
        if matches!(c.settlement, SettlementMode::InternalReference(_)) {
            // Signed firm-to-firm terms. The supplied market must not pay
            // for this buyer's fare, merchandise or tariff.
            let limit = value.checked_add(fare).and_then(|x| x.checked_add(duty))
                .ok_or_else(|| invalid("invalid reference total"))?;
            return ledger.checkout_cargo(id, destination, &row.commodity, &payer, &seller,
                c.reservation, value, fare, duty, limit, now);
        }

        let buyer = buyer.ok_or_else(|| invalid("market purchase requires a budget"))?;
        let room = buyer.check(now, receiver, destination, &row.commodity)?;
        let internal = origin == receiver;
        let principal = if internal { 0 } else { value };
        let premium = c.marine_premium_centimes.unwrap_or(0);
        let bill = principal.checked_add(fare).and_then(|n| n.checked_add(duty)).and_then(|n| n.checked_add(premium))
            .filter(|n| (1..=MAX_AMOUNT).contains(n)).ok_or_else(|| invalid("invalid landed cost"))?;
        let receipts_due = Self::producer_receipts_due(&self.producer_receipts, receiver);
        let seller_market = self.markets[origin].id.clone();
        let market = self.markets.get_mut(receiver).unwrap();
        // Retain the original protected-cash -> staple import -> cash ->
        // cleared local retail -> goods-only import -> convertible priority.
        // The corresponding buyer's remaining grant also caps every draw.
        let staple = market.staple_deficit && super::local::staple(&row.commodity);
        let earmark = if staple { room.staple.min(bill) } else { 0 };
        let reserved_cash = market.staple_cash.min(market.total_free_cash(ledger, receipts_due)).min(earmark);
        let special = market.import_budget().min(earmark - reserved_cash);
        let free = market.available_cash(ledger, receipts_due).min(room.ordinary).min(bill - reserved_cash - special);
        let shortfall = bill - reserved_cash - special - free;
        let draw = self.reorders.get_mut(destination);
        let used = draw.as_ref().map_or(0, |r| r.left().min(shortfall).min(room.reorder));
        let deficit = shortfall - used;
        let import = if market.staple_deficit { 0 }
            else { deficit.min(principal).min(market.import_budget()).min(room.import) };
        let regular = deficit - import;
        if regular > market.convertible() { return Err(invalid("unfunded wholesale purchase")); }
        let closing = buyer.debit(bill, value, purchase_budget::Room {
            ordinary: free + regular, staple: reserved_cash + special, import, reorder: used,
        })?;
        let market_id = market.id.clone();
        let pay = |ledger: &mut Ledger, _: &str| {
            ledger.with_market_seller(&seller_market, |l| {
                l.checkout_covered_cargo(id, destination, &row.commodity, &payer, &seller,
                    c.reservation, principal, fare, duty, premium, buyer.amount(), now)
            })
        };
        // Shortfall already excludes all prior seller claims and live holds.
        // Do not re-price the free cash after posting this buyer's proceeds.
        let mut dispatch = |ledger: &mut Ledger| -> io::Result<()> {
            let ordinary = &mut market.convertible;
            ledger.pay_with_market_reserve(&market_id, &mut market.import_specie, special + import, &goods_id, now, |ledger, _| {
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
        buyer.commit(bill, closing);
        market.staple_cash -= reserved_cash;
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
            Self::Relief(t) => ledger.default_account(&t.owner)
                .is_some_and(|a| a.account_id == t.payer && a.available >= fare),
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
    /// A missing spare can signal demand against the same remaining cash
    /// only once. A fully fulfilled repair contributes no trade bid.
    pub(crate) fn cap_public_repair_bid(&mut self, reference: &str, limit: i64) -> i64 {
        if !self.service_requests.contains_key(reference) { return 0; }
        self.cap_service_request(reference, limit);
        limit
    }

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
            let earned=format!("carriage-earned:{}",c.reservation);
            if !ledger.has_payment(&earned,TRANSPORT_ACCOUNT,carrier,c.fare_centimes,"freight",&row.id){
                ledger.transfer(&earned,TRANSPORT_ACCOUNT,carrier,c.fare_centimes,now,"freight",&row.id)?;
            }
        } else {
            plan.pay_canal_dues(ledger,c.reservation,TRANSPORT_ACCOUNT,now)?;
            let supplier = c.stock_markets.as_ref().map_or(&self.markets[&row.origin].id, |pair| &pair[0]);
            transport.earn_settled_line_fare(c.reservation, supplier, ledger);
            return Ok(());
        }
        let plan=transport.plan(c.reservation).expect("completed trade");
        plan.pay_canal_dues(ledger,c.reservation,plan.route().carrier_account_id.as_deref().unwrap_or(TRANSPORT_ACCOUNT),now)?;
        Ok(())
    }

    pub(crate) fn credit_import_duty_revenue(&mut self, unit: &str, amount: i64) {
        self.markets.get_mut(unit).expect("validated fiscal market").tariff_revenue_centimes += amount;
    }

    // All lots in this arrival group are on the shelf. Add only the new
    // assessment to their pooled book value, never the outstanding balance.
    pub(crate) fn capitalize_duty(&mut self, index: usize, duty: i64) {
        let row = &self.last_arrivals[index];
        if matches!(row.settlement(), SettlementMode::Relief(_)) { return; }
        let key = self.receiving_market(row);
        if aden::bound(row) {
            if row.received_units() > 0. {
                self.local.get_mut(&key).unwrap().aden.as_mut().unwrap().capitalize(duty as f64);
            }
            return;
        }
        if key == susu::CENTER && row.carriage.as_ref().is_some_and(|c|susu::dedicated(c.centers.as_ref())) {
            self.local.get_mut(&key).unwrap().susu.as_mut().unwrap().landed_cost(&row.id,duty as f64);
            return;
        }
        let stock = self.local.get_mut(&key).unwrap().goods.get_mut(&row.commodity).unwrap();
        if row.received_units()>0. && stock.inventory > 0. {
            *stock.landed_unit_cost.as_mut().expect("costed import") += duty as f64 / stock.inventory;
        }
    }

    pub(super) fn record_arrival_cost(&mut self, shipment: &Shipment, key: &str) {
        if matches!(shipment.settlement(), SettlementMode::DirectAllocation) { return; }
        if matches!(shipment.settlement(), SettlementMode::Relief(_)) {
            self.markets.get_mut(&shipment.destination).unwrap().trade_balance_centimes -= shipment.value_centimes;
            self.markets.get_mut(&shipment.origin).unwrap().trade_balance_centimes += shipment.value_centimes;
            return;
        }
        let fare = shipment.carriage.as_ref().map_or(0, |carriage| carriage.fare_centimes);
        let premium = shipment.carriage.as_ref().and_then(|c| c.marine_premium_centimes).unwrap_or(0);
        let value = shipment.value_centimes as f64 + fare as f64 + premium as f64;
        let net=shipment.received_units();
        if key == aden::CENTER && aden::bound(shipment) {
            if net > 0. { self.local.get_mut(key).unwrap().aden.as_mut().unwrap().capitalize(value); }
        } else if key==susu::CENTER && shipment.carriage.as_ref().is_some_and(|c|susu::dedicated(c.centers.as_ref())) {
            self.local.get_mut(key).unwrap().susu.as_mut().unwrap().landed_cost(&shipment.id,value);
        } else if net>0. {
            let stock = self.local.get_mut(key).unwrap().goods.get_mut(&shipment.commodity).unwrap();
            stock.landed_unit_cost=Some((stock.inventory*stock.landed_unit_cost.unwrap_or_else(||stock.unit_price())+value)
                /(stock.inventory+net));
        }
        self.markets.get_mut(&shipment.destination).unwrap().trade_balance_centimes -= shipment.value_centimes;
        self.markets.get_mut(&shipment.origin).unwrap().trade_balance_centimes += shipment.value_centimes;
    }
}
