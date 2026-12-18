//! One payer, one business, one pre-funded basket. No caller-supplied
//! releases or incoming legs. Only actual cash is frozen, after any separately
//! cleared seller proceeds or finite conversion. Tariff remains a separate
//! live hold after the buyer coupon expires.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY;
use producer_clearing::PlantInvoice;

const CART: &str = "buyer-cart:";
pub(super) fn restricted(id: &str) -> bool { id.starts_with(CART) }

impl Ledger {
    /// Commission bills already have a single awarded day/site and a single
    /// funding book. Keep the original receipt and idempotence on replay.
    pub(super) fn checkout_invoice(&mut self, bill: &PlantInvoice, market: &str, now: i64, funded: i64) -> io::Result<()> {
        #[cfg(test)] let _dt_30=crate::diag_timer::scope(30,(0) as usize);
        let payer = Self::market_account_id(market);
        if funded != bill.surplus || !bill.site.starts_with("site:")
            || !self.accounts.get(&bill.account).is_some_and(|a| a.role == "r1_firm") {
            return Err(invalid("invalid daily net invoice"));
        }
        let leg = PaymentLeg { id: &bill.reference, from: &payer, to: &bill.account, amount: funded, kind: "goods", reference: &bill.site };
        if self.has_payment(leg.id, leg.from, leg.to, funded, leg.kind, leg.reference)
            && self.payment_minute(leg.id) == Some(now) { return Ok(()); }
        let key = format!("{CART}{}:{}:{}", now / MINUTES_PER_DAY, bill.site, bill.reference);
        self.checkout_frozen(&key, &key, &payer, funded, &[leg], now)
    }

    /// A closed checkout derives the individual goods/freight legs rather
    /// than accepting arbitrary mixed-purpose payment instructions.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn checkout_cargo(&mut self, id: &str, center: &str, good: &str, payer: &str, seller: &str,
        carriage: u64, value: i64, fare: i64, duty: i64, limit: i64, now: i64) -> io::Result<()> {
        #[cfg(test)] let _dt_27=crate::diag_timer::scope(27,(usize::from(duty>0)) as usize);
        if !id.starts_with("formal_shipment:") || center.is_empty() || good.is_empty() || (value > 0 && payer == seller)
            || !(0..=MAX_AMOUNT).contains(&value) || !(1..=MAX_AMOUNT-value).contains(&fare)
            || !(0..=MAX_AMOUNT-value-fare).contains(&duty) || value + fare + duty > limit
            || self.has_payment_batch(id) || self.held_import_duty(id, payer)? != 0 {
            return Err(invalid("invalid market purchase authorization"));
        }
        let goods_id = format!("goods:{id}");
        let fare_id = format!("carriage:{carriage}");
        let legs = [
            PaymentLeg { id: &goods_id, from: payer, to: seller, amount: value, kind: "goods", reference: id },
            PaymentLeg { id: &fare_id, from: payer, to: TRANSPORT_ACCOUNT, amount: fare, kind: "freight", reference: id },
        ];
        let day = now / MINUTES_PER_DAY;
        let key = format!("{CART}{day}:{}:{center}:{good}:{id}", center.len());
        self.lock_import_duty(id, payer, duty)?;
        let payable = if value > 0 { &legs[..] } else { &legs[1..] };
        if let Err(err) = self.checkout_frozen(&key, id, payer, value + fare, payable, now) {
            self.cancel_import_duty(id, payer)?;
            return Err(err);
        }
        Ok(())
    }

    /// Independent over-the-counter orders have no pending auction. Their
    /// daily voucher is the net posted quotation at this instant. Two
    /// sources (local cash + that center's cleared proceeds) are frozen
    /// together; both legs must credit the same seller. Never treat one
    /// leg as working capital for another, even if the batch would net out.
    pub(crate) fn checkout_counter(&mut self, batch: &str, legs: &[PaymentLeg<'_>], now: i64) -> io::Result<()> {
        #[cfg(test)] let _dt_28=crate::diag_timer::scope(28,(0) as usize);
        if !(1..=2).contains(&legs.len()) || protected_payment(batch)
            || self.has_payment_batch(batch) || self.regional.is_none() {
            return Err(invalid("invalid counter purchase"));
        }
        let mut sources = BTreeSet::new();
        for leg in legs {
            let legitimate = if leg.from == SOURCE {
                leg.kind == "producer_receipts"
            } else {
                matches!(leg.kind, "goods" | "asset_trade" | "freight_sale")
                    && self.accounts.get(leg.from).is_some_and(|a| a.role == MARKET_ROLE)
            };
            if !legitimate || !sources.insert(leg.from) || leg.to != legs[0].to
                || leg.reference != legs[0].reference || protected_payment(leg.id)
                || !(1..=MAX_AMOUNT).contains(&leg.amount) {
                return Err(invalid("counter purchase must be one funded sale"));
            }
        }
        if sources.contains(legs[0].to) || (legs.len() == 2 && !sources.contains(SOURCE)) {
            return Err(invalid("counter purchase cannot mix buyers or net an incoming payment"));
        }
        let holds: Vec<_> = legs.iter().enumerate().map(|(i, leg)| {
            (format!("{CART}counter:{}:{i}:{batch}", now / MINUTES_PER_DAY), leg.from, leg.amount)
        }).collect();
        let mut releases = BTreeMap::new();
        let result = (|| {
            for (key, from, amount) in &holds {
                if self.regional.as_ref().unwrap().reservations.contains_key(key) {
                    return Err(invalid("counter hold already present"));
                }
                self.reserve_checked(key, from, *amount)?;
                releases.insert(key.as_str(), *amount);
            }
            self.commit_batch(batch, legs, now, &releases)
        })();
        if result.is_err() {
            for (id, n) in releases { self.release_checked(id, n)?; }
        }
        result
    }

    fn checkout_frozen(&mut self, key: &str, batch: &str, payer: &str, amount: i64,
        legs: &[PaymentLeg<'_>], now: i64) -> io::Result<()> {
        #[cfg(test)] let _dt_29=crate::diag_timer::scope(29,(0) as usize);
        if self.regional.as_ref().is_none_or(|r| r.reservations.contains_key(key))
            || legs.iter().any(|leg| leg.from != payer || protected_payment(leg.id))
            || legs.iter().map(|leg| i128::from(leg.amount)).sum::<i128>() != i128::from(amount) {
            return Err(invalid("invalid purchase voucher"));
        }
        self.reserve_checked(key, payer, amount)?;
        if let Err(err) = self.commit_batch(batch, legs, now, &BTreeMap::from([(key, amount)])) {
            self.release_checked(key, amount)?;
            return Err(err);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Ledger {
        let mut l = Ledger::initialize_people([("person:buyer", 200)]).unwrap();
        l.open_firm("firm:seller", "account:seller", 0).unwrap();
        l.ensure_transport_account().unwrap();
        l.buy_from_market("person:buyer", "market:p", "cash", 100, 0).unwrap();
        l
    }

    #[test]
    fn p490_market_batch_rejects_pending_credit_and_foreign_legs() {
        let mut l = fixture();
        let p = "account:market_receipts:market:p";
        let key = "buyer-cart:4:port:coal:1";
        let minute = 4 * MINUTES_PER_DAY;
        let cash = l.cash_conservation();
        let snapshot = l.snapshot();
        let debit = |n| PaymentLeg { id:"deb", from:p, to:"account:seller", amount:n, kind:"goods", reference:"shipment" };
        let incoming = || PaymentLeg { id:"in", from:"account:personal:buyer", to:p, amount:50, kind:"goods", reference:"other" };
        for legs in [[debit(101), incoming()], [incoming(), debit(101)]] {
            assert!(l.batch_payment("bad", &legs, minute, &BTreeMap::new()).is_err());
            assert!(l.checkout_frozen(key, "bad", p, 100, &legs, minute).is_err());
            assert_eq!(l.snapshot(), snapshot);
        }
        assert!(l.reserve(key, p, 1).is_err());
        assert!(l.checkout_cargo("formal_shipment:1", "port", "coal", p, "account:seller",
            1, 70, 10, 20, 99, minute).is_err());
        // A retry must not roll back a pre-existing hold on the same ID.
        l.lock_import_duty("formal_shipment:1", p, 20).unwrap();
        let pending = l.snapshot();
        assert!(l.checkout_cargo("formal_shipment:1", "port", "coal", p, "account:missing",
            1, 70, 10, 20, 100, minute).is_err());
        assert_eq!(pending, l.snapshot());
        l.cancel_import_duty("formal_shipment:1", p).unwrap();
        // A bad seller fails *after* freezing. Neither the duty nor bill survives.
        assert!(l.checkout_cargo("formal_shipment:1", "port", "coal", p, "account:missing",
            1, 70, 10, 20, 100, minute).is_err());
        assert_eq!(l.snapshot(), snapshot);
        l.checkout_cargo("formal_shipment:1", "port", "coal", p, "account:seller",
            1, 70, 10, 20, 100, minute).unwrap();
        assert_eq!(l.market_cash("market:p"), 0);
        assert_eq!(l.default_account("market:p").unwrap().reserved, 20);
        assert!(l.checkout_cargo("formal_shipment:2", "inland", "wheat", p, "account:seller",
            2, 5, 1, 0, 10, minute).is_err());
        assert_eq!(l.cash_conservation(), cash);
        let saved = l.snapshot();
        let l = Ledger::restore(&saved, true).unwrap();
        assert_eq!(l.snapshot(), saved);
        assert_eq!(l.held_import_duty("formal_shipment:1", p).unwrap(), 20);
    }
}
