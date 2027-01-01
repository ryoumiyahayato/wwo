use super::*;
use crate::formal_ledger::PaymentLeg;

struct Checkout {
    quote: IndustrialQuote,
    sale: IndustrialSale,
    owner: String,
    origin: String,
    plan: Option<Plan>,
}

impl InitialWorld {
    fn industrial_checkout(&mut self, req: &IndustrialRequest) -> io::Result<Option<Checkout>> {
        let minute = self.clock.snapshot().total_minutes;
        if req.order.trim().is_empty() || !(0..=MAX_AMOUNT).contains(&req.limit_centimes)
            || !(1..=MAX_AMOUNT).contains(&req.kg) || self.freight.industrial.values()
                .any(|s| s.buyer == req.buyer && s.order == req.order) { return Ok(None); }
        let Some(row) = self.industrial_releases().find(|r| r.batch == req.batch) else { return Ok(None) };
        let Some(available_kg) = self.industrial_available(&row, minute) else { return Ok(None) };
        let internal = row.seller == req.buyer;
        if available_kg < req.kg || internal != (row.payee == req.account) { return Ok(None); }
        let Some((owner, receiver)) = self.industrial_buyer(&req.buyer, &req.account, &req.destination)
            else { return Ok(None) };
        let Some(balance) = self.ledger.default_account(&owner) else { return Ok(None) };
        let limit = req.limit_centimes.min(balance.available.saturating_sub(self.ledger.dividend_guard(&req.account, &owner)).max(0));
        let Some(value) = price(req.kg, row.centimes_per_tonne) else { return Ok(None) };
        let goods_centimes = if internal { 0 } else { value };
        if goods_centimes > limit || self.ledger.room_for_receipt(&row.payee).is_none_or(|v| v < goods_centimes) {
            return Ok(None);
        }
        let Some((from, to)) = row.source.strip_prefix("market:center:")
            .zip(req.destination.strip_prefix("market:center:")) else { return Ok(None) };
        let Some((a, b)) = self.macro_economy.local.get(&row.source)
            .zip(self.macro_economy.local.get(&req.destination)) else { return Ok(None) };
        let Some((origin, target)) = self.transport.freight_terminal(from)
            .zip(self.transport.freight_terminal(to)) else { return Ok(None) };
        if self.market_unit_at(origin) != Some(a.unit.as_str()) || self.market_unit_at(target) != Some(b.unit.as_str())
            || (from != to && origin == target) { return Ok(None); }
        let duties = if from == to { Vec::new() } else {
            self.import_duties_at(&a.unit, &b.unit, Some((from, to)), Some(&row.batch.good), value)
        };
        let duty_centimes = duties.iter().try_fold(0_i64, |n, (_, d)| n.checked_add(*d).filter(|_| *d > 0))
            .ok_or_else(|| invalid("专料关税金额无效。"))?;
        let Some(subtotal) = goods_centimes.checked_add(duty_centimes).filter(|&v| v <= limit)
            else { return Ok(None) };
        let (origin, target) = (origin.to_owned(), target.to_owned());
        let plan = if from == to { None } else {
            let Some(load) = slots(req.kg) else { return Ok(None) };
            let Some(modes) = self.equipment_trade_modes(from, to, &row.batch.good, &self.trade_policy())
                else { return Ok(None) };
            let Ok(plan) = self.transport.quote_service_from_origin(&origin, &target, &origin, modes,
                load, minute, Traffic::PlayerFreight) else { return Ok(None) };
            let Ok(plan) = self.macro_economy.quote_pooled_sea(&self.transport, plan, Traffic::PlayerFreight, i64::MAX)
                else { return Ok(None) };
            if plan.fare_centimes() <= 0 || !plan.canal_dues_allowed(&self.ledger, true)
                || plan.route().carrier_account_id.as_deref().is_some_and(|c| !self.ledger.is_carrier_account(c))
                || plan.pooled_steam() && equipment::KitFuel::active(self).verify(self, &plan).is_err()
            { return Ok(None); }
            Some(plan.with_merchant_cover(false))
        };
        let freight_centimes = plan.as_ref().map_or(0, |p| p.fare_centimes());
        let Some(total_centimes) = subtotal.checked_add(freight_centimes).filter(|&v| v <= limit)
            else { return Ok(None) };
        let arrival_minute = plan.as_ref().map_or(minute, |p| p.arrival_minute());
        let offer = IndustrialOffer { batch: row.batch.clone(), seller: row.seller.clone(),
            source: row.source.clone(), available_kg, centimes_per_tonne: row.centimes_per_tonne };
        let quote = IndustrialQuote { offer, request: req.clone(), minute, goods_centimes,
            freight_centimes, duty_centimes, total_centimes, arrival_minute };
        let sale = IndustrialSale { batch: row.batch, production_payment: row.production_payment,
            seller: row.seller, payee: row.payee, source: row.source, buyer: req.buyer.clone(),
            account: req.account.clone(), receiver, order: req.order.clone(), destination: req.destination.clone(),
            duties, draws_kg: BTreeMap::new() };
        Ok(Some(Checkout { quote, sale, owner, origin, plan }))
    }

    pub(crate) fn quote_industrial_supply(&mut self, req: &IndustrialRequest)
        -> io::Result<Option<IndustrialQuote>> {
        Ok(self.industrial_checkout(req)?.map(|c| c.quote))
    }

    pub(crate) fn buy_industrial_supply(&mut self, req: &IndustrialRequest) -> io::Result<u64> {
        let Checkout { quote, sale, owner, origin, plan } = self.industrial_checkout(req)?
            .ok_or_else(|| invalid("专料批次、货权、余量、线路或可付款额不符。"))?;
        let id = self.freight.next_id()?;
        let lot = FreightLot { id, good: req.batch.good.clone(), quantity_milli: req.kg,
            state: FreightState::Delivered { destination: origin.clone() }, origin, owner,
            purchase_centimes: quote.goods_centimes, purchase_unit_price: quote.offer.centimes_per_tonne,
            freight_centimes: 0, carrier_account_id: None, consignee_army: None, retail_ticks: None,
            arbitrage: None, equipment: None, dispatches: Vec::new() };
        let reference = sale.reference(&lot);
        let mut invoices = Vec::new();
        if !sale.internal() {
            invoices.push((format!("purchase:{}", lot.purchase_reference()), sale.payee.clone(),
                quote.goods_centimes, "purchase", reference.clone()));
        }
        for (i, (gov, amount)) in sale.duties.iter().enumerate() {
            invoices.push((format!("industrial-duty:{id}:{i}"), self.ledger.treasury_account(gov)?,
                *amount, "import_duty", reference.clone()));
        }
        let ledger = self.finance.trade_ledger(&mut self.ledger)?;
        let booked = if let Some(plan) = plan {
            let ticket = self.transport.reserve_freight(plan)?;
            invoices.push((format!("transport:fare:{ticket}"), TRANSPORT_ACCOUNT.to_owned(),
                quote.freight_centimes, "transport_fare", format!("transport:{ticket}")));
            Some(ticket)
        } else { None };
        let legs: Vec<_> = invoices.iter().map(|(key, to, amount, kind, reference)| PaymentLeg {
            id: key, from: &sale.account, to, amount: *amount, kind, reference,
        }).collect();
        if !legs.is_empty() {
            if let Err(err) = ledger.batch_payment(&sale.checkout_id(&lot), &legs,
                quote.minute, &BTreeMap::new()) {
                if let Some(ticket) = booked { self.transport.finish(ticket); }
                return Err(err);
            }
        }
        self.freight.industrial.insert(id, sale);
        self.freight.lots.insert(id, lot);
        if let Some(ticket) = booked { self.record_dispatch(id, ticket); }
        Ok(id)
    }
}
