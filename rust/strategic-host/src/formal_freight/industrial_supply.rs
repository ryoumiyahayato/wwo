//! Dedicated output never enters the public shelf. A freight lot is its only
//! paid title; neither an offer nor a draw creates another stock balance.
use super::*;

#[path = "industrial_supply/checkout.rs"]
mod checkout;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IndustrialBatchKey {
    pub(crate) producer: String,
    pub(crate) good: String,
    pub(crate) minute: i64,
    pub(crate) seq: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndustrialRequest {
    pub(crate) order: String,
    pub(crate) buyer: String,
    pub(crate) account: String,
    pub(crate) destination: String,
    pub(crate) batch: IndustrialBatchKey,
    pub(crate) kg: i64,
    pub(crate) limit_centimes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndustrialOffer {
    pub(crate) batch: IndustrialBatchKey,
    pub(crate) seller: String,
    pub(crate) source: String,
    pub(crate) available_kg: i64,
    pub(crate) centimes_per_tonne: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndustrialQuote {
    pub(crate) offer: IndustrialOffer,
    pub(crate) request: IndustrialRequest,
    pub(crate) minute: i64,
    pub(crate) goods_centimes: i64,
    pub(crate) freight_centimes: i64,
    pub(crate) duty_centimes: i64,
    pub(crate) total_centimes: i64,
    pub(crate) arrival_minute: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndustrialReceipt {
    pub(crate) lot: u64,
    pub(crate) batch: IndustrialBatchKey,
    pub(crate) buyer: String,
    pub(crate) order: String,
    pub(crate) destination: String,
    pub(crate) paid_minute: i64,
    pub(crate) purchased_kg: i64,
    pub(crate) delivered_kg: i64,
    pub(crate) consumed_kg: i64,
    pub(crate) remaining_kg: i64,
    pub(crate) total_centimes: i64,
    pub(crate) draws_kg: BTreeMap<String, i64>,
}

// Read exclusively from a paid, segregated production record. Never infer a
// sequence, tonnage or price from aggregate shifts, public stock or the buyer.
struct IndustrialRelease {
    batch: IndustrialBatchKey,
    production_payment: String,
    seller: String,
    payee: String,
    source: String,
    kg: i64,
    centimes_per_tonne: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct IndustrialSale {
    batch: IndustrialBatchKey,
    production_payment: String,
    seller: String,
    payee: String,
    source: String,
    buyer: String,
    account: String,
    receiver: String,
    order: String,
    destination: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    duties: Vec<(String, i64)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    draws_kg: BTreeMap<String, i64>,
}

pub(super) fn slots(kg: i64) -> Option<u32> {
    if kg <= 0 { return None; }
    u32::try_from(kg.checked_add(999)? / 1000).ok()
}

fn price(kg: i64, unit: i64) -> Option<i64> {
    if kg <= 0 || unit <= 0 { return None; }
    i64::try_from((i128::from(kg) * i128::from(unit) + 999) / 1000).ok().filter(|&v| v <= MAX_AMOUNT)
}

impl IndustrialSale {
    pub(super) fn internal(&self) -> bool {
        self.buyer == self.seller && self.account == self.payee
    }

    pub(super) fn invoice_ids(&self, lot: u64) -> impl Iterator<Item = String> + '_ {
        std::iter::once(self.production_payment.clone())
            .chain((0..self.duties.len()).map(move |i| format!("industrial-duty:{lot}:{i}")))
    }

    // Keep the ordinary freight purchase id. Bind immutable identities, order
    // and routing terms in its ledger reference even after the plant is sold.
    fn reference(&self, lot: &FreightLot) -> String {
        format!("{}:industrial:{}", lot.purchase_reference(), serde_json::to_string(&(
            &self.batch, &self.production_payment, &self.seller, &self.payee, &self.source,
            &self.buyer, &self.account, &self.receiver, &self.order, &self.destination, &self.duties,
        )).expect("serializable industrial invoice"))
    }

    fn consumed(&self) -> Option<i64> {
        self.draws_kg.iter().try_fold(0_i64, |n, (order, &kg)| {
            if order.trim().is_empty() || kg <= 0 { return None; }
            n.checked_add(kg)
        })
    }

    fn checkout_id(&self, lot: &FreightLot) -> String {
        if self.internal() { format!("industrial-transfer:{}", self.reference(lot)) }
        else { format!("industrial-sale:{}", lot.id) }
    }

    fn paid(&self, ledger: &Ledger, lot: &FreightLot) -> Option<(i64, i64)> {
        let id = format!("purchase:{}", lot.purchase_reference());
        let reference = self.reference(lot);
        let made = ledger.payment_minute(&self.production_payment)?;
        if made != self.batch.minute || ledger.payment_party(&self.production_payment, true)?
            != ledger.registered_account_owner(&self.payee)? { return None; }
        let at = if self.internal() {
            if lot.purchase_centimes != 0 || ledger.payment(&id).is_some() { return None; }
            made
        } else {
            if self.account == self.payee || self.buyer == self.seller
                || price(lot.purchase_quantity(), lot.purchase_unit_price)? != lot.purchase_centimes
                || !ledger.has_payment(&id, &self.account, &self.payee, lot.purchase_centimes, "purchase", &reference)
            { return None; }
            ledger.payment_minute(&id)?
        };
        if at < made { return None; }
        if (!self.internal() || !lot.dispatches.is_empty()) && !ledger.has_payment_batch(&self.checkout_id(lot)) {
            return None;
        }
        let shipped = if let Some(leg) = lot.dispatches.first() {
            let sent = ledger.payment_minute(&format!("transport:fare:{}", leg.reservation_id))?;
            if sent < at || !self.internal() && sent != at || leg.posted_fare(ledger, &self.account).is_err() {
                return None;
            }
            sent
        } else { at };
        let mut total = lot.purchase_centimes.checked_add(lot.freight_centimes)?;
        for (i, (gov, amount)) in self.duties.iter().enumerate() {
            let key = format!("industrial-duty:{}:{i}", lot.id);
            if *amount <= 0 || ledger.payment_minute(&key) != Some(shipped)
                || !ledger.has_payment(&key, &self.account, &format!("account:treasury:{gov}"),
                    *amount, "import_duty", &reference) { return None; }
            total = total.checked_add(*amount)?;
        }
        (total <= MAX_AMOUNT).then_some((at, total))
    }
}

impl InitialWorld {
    fn industrial_releases(&self) -> impl Iterator<Item = IndustrialRelease> + '_ {
        // No current factory or mine register attests a separate priced output
        // batch. The industry adapter must read the original paid work order.
        std::iter::empty()
    }

    fn industrial_buyer(&self, buyer: &str, account: &str, destination: &str) -> Option<(String, String)> {
        if !self.organization_operating(buyer) || !self.macro_economy.local.contains_key(destination) {
            return None;
        }
        self.industrial_plants().find_map(|(plant, _)| {
            let (operator, owner, payer) = self.industrial_principal(plant)?;
            (operator == buyer && payer == account && self.credit_center(plant).ok()?.as_str() == destination)
                .then(|| (owner, plant.firm()))
        })
    }

    fn industrial_available(&self, row: &IndustrialRelease, minute: i64) -> Option<i64> {
        let plant = self.funded_site_base(&row.batch.producer)?;
        let (operator, _, account) = self.industrial_principal(plant)?;
        if operator != row.seller || account != row.payee || !self.organization_operating(&operator)
            || self.credit_center(plant).ok()? != row.source
            || row.batch.minute > minute || row.batch.minute < 0
            || self.ledger.payment_minute(&row.production_payment)? != row.batch.minute
            || self.ledger.payment_party(&row.production_payment, true)? != self.ledger.registered_account_owner(&account)?
            || !(1..=MAX_AMOUNT).contains(&row.centimes_per_tonne)
            || !(1..=MAX_AMOUNT).contains(&row.kg) { return None; }
        // Losses, interruptions and use never replenish the original supplier.
        self.freight.industrial.iter().filter(|(_, sale)| sale.batch == row.batch)
            .try_fold(row.kg, |left, (id, _)| left.checked_sub(self.freight.lots.get(id)?.purchase_quantity()))
            .filter(|&left| left > 0)
    }

    pub(crate) fn industrial_offers(&self, good: &str, minute: i64) -> Vec<IndustrialOffer> {
        if minute != self.clock.snapshot().total_minutes { return Vec::new(); }
        self.industrial_releases().filter(|r| r.batch.good == good).filter_map(|r| {
            let available_kg = self.industrial_available(&r, minute)?;
            Some(IndustrialOffer { batch: r.batch, seller: r.seller, source: r.source,
                available_kg, centimes_per_tonne: r.centimes_per_tonne })
        }).collect()
    }

    fn industrial_landed(&self, sale: &IndustrialSale, lot: &FreightLot) -> bool {
        let FreightState::Delivered { destination } = &lot.state else { return false };
        if sale.source == sale.destination {
            return lot.dispatches.is_empty() && destination == &lot.origin;
        }
        let Some(leg) = lot.dispatches.last() else { return false };
        let Some(to) = sale.destination.strip_prefix("market:center:") else { return false };
        let node = |place: &str| self.transport.network().routing_node(place);
        leg.landed.as_ref() == Some(destination) && node(destination) == Some(leg.to.as_str())
            && self.transport.freight_terminal(to) == Some(leg.to.as_str())
    }

    // At this restore phase finance has not been reinstalled. Check the signed
    // identities and original site bindings, never today's new operator.
    pub(super) fn validate_industrial_sales(&self) -> io::Result<()> {
        if self.freight.industrial.is_empty() { return Ok(()); }
        let bad = || invalid("专料实产、原票、税运实付或领耗不符。");
        let mut released = BTreeMap::new();
        for row in self.industrial_releases() {
            if released.insert(row.batch.clone(), row).is_some() { return Err(bad()); }
        }
        let mut orders = BTreeSet::new();
        let mut draws = BTreeMap::new();
        for (&id, sale) in &self.freight.industrial {
            let lot = self.freight.lots.get(&id).ok_or_else(bad)?;
            let row = released.get_mut(&sale.batch).ok_or_else(bad)?;
            let producer = self.funded_site_base(&sale.batch.producer).ok_or_else(bad)?;
            let receiver = self.funded_site_base(&sale.receiver).ok_or_else(bad)?;
            let buyer = self.organization(&sale.buyer).ok_or_else(bad)?;
            let seller = self.organization(&sale.seller).ok_or_else(bad)?;
            let from = sale.source.strip_prefix("market:center:").ok_or_else(bad)?;
            let to = sale.destination.strip_prefix("market:center:").ok_or_else(bad)?;
            if row.production_payment != sale.production_payment || row.source != sale.source
                || row.seller != sale.seller || row.payee != sale.payee || sale.batch.minute < 0
                || row.centimes_per_tonne != lot.purchase_unit_price || sale.batch.good != lot.good
                || self.credit_center(producer)? != sale.source || self.credit_center(receiver)? != sale.destination
                || self.transport.freight_terminal(from) != Some(lot.origin.as_str())
                || self.market_unit_at(&lot.origin) != Some(producer.polity.as_str())
                || buyer.firm.as_deref() != Some(lot.owner.as_str()) || buyer.account.as_ref() != Some(&sale.account)
                || self.ledger.registered_account_owner(&sale.account) != Some(lot.owner.as_str())
                || seller.account.as_ref() != Some(&sale.payee) || seller.firm.as_deref().is_none()
                || seller.firm.as_deref() != self.ledger.registered_account_owner(&sale.payee)
                || sale.order.trim().is_empty() || !orders.insert((&sale.buyer, &sale.order))
                || lot.equipment.is_some() || lot.arbitrage.is_some() || lot.retail_ticks.is_some()
                || lot.marine_contract(&self.ledger).is_some()
                || !matches!(lot.state, FreightState::InTransit { .. } | FreightState::Interrupted { .. }
                    | FreightState::Delivered { .. })
            { return Err(bad()); }
            let kg = lot.purchase_quantity();
            if kg <= 0 || kg > row.kg || row.kg > MAX_AMOUNT { return Err(bad()); }
            row.kg -= kg;
            let (paid, _) = sale.paid(&self.ledger, lot).ok_or_else(bad)?;
            let landed = self.industrial_landed(sale, lot);
            if paid > self.clock.snapshot().total_minutes || sale.consumed().ok_or_else(bad)? > lot.quantity_milli
                || !landed && (!sale.draws_kg.is_empty() || matches!(lot.state, FreightState::Delivered { .. }))
            { return Err(bad()); }
            if from == to {
                if !landed || !sale.duties.is_empty() { return Err(bad()); }
            } else {
                let [leg] = lot.dispatches.as_slice() else { return Err(bad()) };
                if leg.from != lot.origin || leg.to == leg.from || leg.mass_slots.is_none()
                    || self.transport.freight_terminal(to) != Some(leg.to.as_str())
                    || self.market_unit_at(&leg.to) != Some(receiver.polity.as_str()) { return Err(bad()); }
            }
            for order in sale.draws_kg.keys() {
                if draws.insert((&sale.buyer, order), &sale.destination).is_some_and(|d| d != &sale.destination) {
                    return Err(bad());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn industrial_receipt(&self, lot: u64, buyer: &str) -> Option<IndustrialReceipt> {
        let sale = self.freight.industrial.get(&lot)?;
        let cargo = self.freight.lots.get(&lot)?;
        if sale.buyer != buyer || !self.industrial_landed(sale, cargo) { return None; }
        let (paid_minute, total_centimes) = sale.paid(&self.ledger, cargo)?;
        let consumed_kg = sale.consumed()?;
        let remaining_kg = cargo.quantity_milli.checked_sub(consumed_kg).filter(|&n| n >= 0)?;
        Some(IndustrialReceipt { lot, batch: sale.batch.clone(), buyer: sale.buyer.clone(),
            order: sale.order.clone(), destination: sale.destination.clone(), paid_minute,
            purchased_kg: cargo.purchase_quantity(), delivered_kg: cargo.quantity_milli,
            consumed_kg, remaining_kg, total_centimes, draws_kg: sale.draws_kg.clone() })
    }

    pub(crate) fn consume_industrial_supply(&mut self, buyer: &str, order: &str,
        draws: &[(u64, i64)]) -> io::Result<()> {
        if draws.is_empty() || order.trim().is_empty() || self.freight.industrial.values()
            .any(|sale| sale.buyer == buyer && sale.draws_kg.contains_key(order)) {
            return Err(invalid("专料领用单为空或已核销。"));
        }
        let mut totals = BTreeMap::new();
        for &(lot, kg) in draws {
            let n = totals.entry(lot).or_insert(0_i64);
            *n = n.checked_add(kg).filter(|_| kg > 0).ok_or_else(|| invalid("专料领用量无效。"))?;
        }
        let mut center = None;
        for (&id, &kg) in &totals {
            let receipt = self.industrial_receipt(id, buyer).ok_or_else(|| invalid("专料尚未实卸或票主不符。"))?;
            let sale = &self.freight.industrial[&id];
            let authorized = self.funded_site_base(&sale.receiver).and_then(|plant| self.industrial_principal(plant));
            if receipt.remaining_kg < kg || center.is_some_and(|c| c != sale.destination.as_str())
                || !self.organization_operating(buyer) || authorized.is_none_or(|(operator, owner, account)|
                    operator != buyer || owner != self.freight.lots[&id].owner || account != sale.account) {
                return Err(invalid("领用超过余量，或厂址、经营权和付款户不符。"));
            }
            center = Some(sale.destination.as_str());
        }
        for (id, kg) in totals {
            self.freight.industrial.get_mut(&id).expect("checked industrial title")
                .draws_kg.insert(order.to_owned(), kg);
        }
        Ok(())
    }
}
