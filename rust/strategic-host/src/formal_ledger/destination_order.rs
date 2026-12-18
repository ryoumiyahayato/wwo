use super::*;

const PREFIX: &str = "destination-order:";
const PAID: &str = "destination-order-paid:";

pub(super) fn restricted(id: &str) -> bool { id.starts_with(PREFIX) || id.starts_with(PAID) }

impl Ledger {
    pub(crate) fn destination_order_key(id: &str) -> String { format!("{PREFIX}{id}") }

    pub(crate) fn all_destination_orders(&self) -> impl Iterator<Item = (&str, &str, i64)> + '_ {
        self.regional.iter().flat_map(|r| {
            r.reservations.range(PREFIX.to_owned()..).map_while(|(key, row)| {
                key.strip_prefix(PREFIX).map(|id| (id, row.account_id.as_str(), row.amount))
            })
        })
    }

    pub(crate) fn held_destination_order(&self, id: &str, payer: &str) -> io::Result<i64> {
        let Some(hold) = self.regional.as_ref().and_then(|r| r.reservations.get(&Self::destination_order_key(id)))
            else { return Ok(0) };
        if hold.account_id != payer { return Err(invalid("destination order payer changed")); }
        Ok(hold.amount)
    }

    // Quotes may reserve only ordinary posted (not pending incoming) cash,
    // after protected staples and claims. The grant consists of two real
    // holds; neither a replay of the auction nor another buyer can release it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn lock_destination_order(&mut self, id: &str, hold: &str, payer: &str,
        bid: i64, duty: i64, daily_room: i64, minute: i64, center: &str, good: &str) -> io::Result<()> {
        #[cfg(test)] let _dt_31=crate::diag_timer::scope(31,(0) as usize);
        let bill = bid.checked_add(duty)
            .filter(|n| *n <= daily_room && *n <= MAX_AMOUNT)
            .ok_or_else(|| invalid("destination order exceeds posted daily budget"))?;
        let account = self.accounts.get(payer)
            .filter(|a| a.role == MARKET_ROLE && a.denomination == CURRENCY)
            .ok_or_else(|| invalid("destination order requires a market payer"))?;
        if hold != Self::destination_order_key(id)
            || !id.strip_prefix("freight-lot:").is_some_and(|n| !n.starts_with('0') && n.parse::<u64>().is_ok())
            || !(1..=MAX_AMOUNT).contains(&bid) || !(0..=bid).contains(&duty)
            || !(self.last_minute..=MAX_AMOUNT).contains(&minute)
            || center.is_empty() || good.is_empty() || bill > account.balance - account.reserved
            || self.held_destination_order(id, payer)? != 0 || self.held_import_duty(id, payer)? != 0 {
            return Err(invalid("invalid or duplicate destination budget voucher"));
        }
        self.reserve_checked(hold, payer, bid)?;
        if duty > 0 {
            if let Err(error) = self.lock_import_duty(id, payer, duty) {
                self.release_checked(hold, bid)?;
                return Err(error);
            }
        }
        Ok(())
    }

    pub(crate) fn cancel_destination_order(&mut self, id: &str, hold: &str, payer: &str,
        bid: i64, duty: i64) -> io::Result<()> {
        if hold != Self::destination_order_key(id) || bid <= 0
            || self.held_destination_order(id, payer)? != bid || self.held_import_duty(id, payer)? != duty {
            return Err(invalid("cannot cancel a different destination order"));
        }
        if duty > 0 { self.cancel_import_duty(id, payer)?; }
        self.release_checked(hold, bid)
    }

    pub(crate) fn matches_settled_destination_order(&self, id: &str, bid: i64, reference: &str) -> bool {
        self.regional.as_ref().and_then(|r| r.payment_batches.get(&format!("{PAID}{id}"))).is_some_and(|value| {
            let Ok(row) = map(value) else { return false };
            let Ok(legs) = field(row, "transactions").and_then(|v| tagged(v, "array")) else { return false };
            let Ok(releases) = field(row, "releases").and_then(map) else { return false };
            legs.len() == 1 && legs[0].as_str().is_some_and(|id| id == format!("sale:{reference}")) &&
                releases.len() == 1 && field(releases, &Self::destination_order_key(id)).and_then(amount).ok() == Some(bid)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn settle_destination_order(&mut self, id: &str, market: &str, bid: i64, seller: &str,
        reference: &str, amount: i64, minute: i64) -> io::Result<()> {
        #[cfg(test)] let _dt_32=crate::diag_timer::scope(32,(0) as usize);
        let payer = Self::market_account_id(market);
        if !(1..=bid).contains(&amount) || self.held_destination_order(id, &payer)? != bid
            || self.held_import_duty(id, &payer)? != 0
            || !reference.strip_prefix(id).is_some_and(|place| place.starts_with(':') && place.len() > 1) {
            return Err(invalid("freight sale exceeds or conflicts with destination order"));
        }
        let seller = self.default_account(seller).map(|balance| balance.account_id.to_owned())
            .filter(|id| matches!(self.accounts[id].role.as_str(), PERSONAL_ROLE | "r1_firm"))
            .ok_or_else(|| invalid("missing destination order payee"))?;
        let leg = PaymentLeg { id: &format!("sale:{reference}"), from: &payer, to: &seller,
            amount, kind: "freight_sale", reference };
        self.commit_batch(&format!("{PAID}{id}"), &[leg], minute,
            &BTreeMap::from([(Self::destination_order_key(id).as_str(), bid)]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p490_destination_order_cannot_spend_another_buyer_hold() {
        let payer = Ledger::market_account_id("p490");
        let mut ledger = Ledger::initialize_people([("person:buyer", 100), ("person:seller", 0)]).unwrap();
        ledger.open_firm("firm:fixture", "account:fixture", 0).unwrap();
        ledger.buy_from_market("person:buyer", "p490", "fund", 100, 0).unwrap();
        let a = "freight-lot:1";
        let b = "freight-lot:2";
        let a_key = Ledger::destination_order_key(a);
        let b_key = Ledger::destination_order_key(b);
        let room = ledger.market_cash("p490");
        let before = ledger.snapshot();
        assert!(ledger.lock_destination_order(a, &a_key, &payer, 70, 10, 79, 0, "center:a", "wheat").is_err());
        assert_eq!(ledger.snapshot(), before);
        ledger.lock_destination_order(a, &a_key, &payer, 75, 0, room, 0, "center:a", "wheat").unwrap();
        ledger.lock_destination_order(b, &b_key, &payer, 25, 0, 25, 0, "center:b", "wheat").unwrap();
        assert!(ledger.release(&a_key, 75).is_err());
        assert!(ledger.cancel_destination_order(a, &b_key, &payer, 75, 0).is_err());
        assert!(ledger.settle_destination_order(b, "p490", 25, "person:seller", "freight-lot:2:dest", 26, 0).is_err());
        assert_eq!(ledger.market_cash("p490"), 0);
        ledger.settle_destination_order(b, "p490", 25, "person:seller", "freight-lot:2:dest", 15, 0).unwrap();
        assert_eq!(ledger.held_destination_order(a, &payer).unwrap(), 75);
        assert_eq!(ledger.held_destination_order(b, &payer).unwrap(), 0);
        assert!(ledger.matches_settled_destination_order(b, 25, "freight-lot:2:dest"));
        assert!(!ledger.matches_settled_destination_order(b, 24, "freight-lot:2:dest"));
        assert_eq!(ledger.market_cash("p490"), 10);
        ledger.cancel_destination_order(a, &a_key, &payer, 75, 0).unwrap();
        assert_eq!(ledger.market_cash("p490"), 85);
        let cash = ledger.cash_conservation();
        assert_eq!(cash.0, cash.1);
    }
}
