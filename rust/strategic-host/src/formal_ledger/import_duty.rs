//! Durable tariff reserves. No cash leaves the buyer until its own cargo arrives.
use super::{Ledger, PaymentLeg, CURRENCY, MARKET_ROLE, MAX_AMOUNT};
use crate::formal_save::invalid;
use std::{collections::BTreeMap, io};

const HOLD: &str = "import-hold:";
const ARRIVAL: &str = "arrival-duty:";

pub(super) fn restricted(id: &str) -> bool {
    id.starts_with(HOLD) || id.starts_with(ARRIVAL)
}

fn cargo_id(id: &str) -> io::Result<()> {
    let sequence = id.strip_prefix("formal_shipment:").or_else(|| id.strip_prefix("freight-lot:"));
    if sequence.is_none_or(|s| s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit())
        || s.parse::<u64>().ok().is_none_or(|n| n == 0)) {
        return Err(invalid("invalid cargo identity for import duty"));
    }
    Ok(())
}

impl Ledger {
    pub(crate) fn import_quote_total(dues: &[(String, i64)]) -> io::Result<i64> {
        if dues.len() > 512 || dues.windows(2).any(|pair| pair[0].0 >= pair[1].0) {
            return Err(invalid("import duties are not in canonical government order"));
        }
        dues.iter().try_fold(0i64, |sum, (government, amount)| {
            sum.checked_add(*amount).filter(|n| *amount > 0 && *n <= MAX_AMOUNT
                && !government.is_empty() && !government.chars().any(char::is_whitespace))
                .ok_or_else(|| invalid("invalid import duty assessment"))
        })
    }

    pub(crate) fn lock_import_duty(&mut self, id: &str, payer: &str, amount: i64) -> io::Result<()> {
        cargo_id(id)?;
        if amount == 0 {
            if self.held_import_duty(id, payer)? != 0 { return Err(invalid("import duty already locked")); }
            return Ok(());
        }
        if self.has_settled_import_duty(id) || self.retired_order(&format!("{ARRIVAL}{id}"))
            || !self.accounts.get(payer).is_some_and(|a| a.denomination == CURRENCY
                && (a.role == MARKET_ROLE || a.firm_role()
                    || id.starts_with("formal_shipment:") && a.role == "public_treasury")) {
            return Err(invalid("invalid importer or settled duty"));
        }
        self.reserve_checked(&format!("{HOLD}{id}"), payer, amount)
    }

    pub(crate) fn held_import_duty(&self, id: &str, payer: &str) -> io::Result<i64> {
        cargo_id(id)?;
        match self.regional.as_ref().and_then(|r| r.reservations.get(&format!("{HOLD}{id}"))) {
            Some(hold) if hold.account_id != payer => Err(invalid("import duty has another payer")),
            Some(hold) => Ok(hold.amount),
            None => Ok(0),
        }
    }

    pub(crate) fn all_import_duty_holds(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.regional.iter().flat_map(|r| &r.reservations)
            .filter_map(|(key, hold)| Some((key.strip_prefix(HOLD)?, hold.account_id.as_str(), hold.amount)))
    }

    pub(crate) fn has_settled_import_duty(&self, id: &str) -> bool {
        self.has_payment_batch(&format!("{ARRIVAL}{id}"))
    }

    pub(crate) fn cancel_import_duty(&mut self, id: &str, payer: &str) -> io::Result<()> {
        let amount = self.held_import_duty(id, payer)?;
        if amount > 0 { self.release_checked(&format!("{HOLD}{id}"), amount)?; }
        Ok(())
    }

    /// The contract is charged at the dispatch assessment, not today's rate.
    /// Validate every custody/payment leg before touching any of the balances.
    pub(crate) fn settle_import_duty(&mut self, id: &str, payer: &str, unit: &str,
        dues: &[(String, i64)], minute: i64) -> io::Result<Vec<(String, i64)>> {
        let amount = Self::import_quote_total(dues)?;
        if self.held_import_duty(id, payer)? != amount || self.has_settled_import_duty(id) || unit.is_empty() {
            return Err(invalid("import duty does not match its funded contract"));
        }
        if amount == 0 { return Ok(Vec::new()); }
        if !self.accounts.get(payer).is_some_and(|a| a.denomination == CURRENCY
            && (a.role == MARKET_ROLE || a.firm_role()
                || id.starts_with("formal_shipment:") && a.role == "public_treasury")) {
            return Err(invalid("invalid importer account"));
        }
        let mut created = Vec::new();
        let result = (|| {
            let treasuries = dues.iter().map(|(government, _)| {
                let key = format!("account:treasury:{government}");
                let exists = self.accounts.contains_key(&key);
                let treasury = self.treasury_account(government)?;
                if !exists { created.push(key); }
                Ok(treasury)
            }).collect::<io::Result<Vec<_>>>()?;
            let batch = format!("{ARRIVAL}{id}");
            let ids = (0..dues.len()).map(|i| format!("{batch}:{i}")).collect::<Vec<_>>();
            let legs = ids.iter().zip(treasuries.iter()).zip(dues).filter_map(|((id, to), (_, amount))|
                (to != payer).then_some(PaymentLeg { id, from: payer, to, amount: *amount, kind: "import_duty", reference: unit })
            ).collect::<Vec<_>>();
            // A treasury's own assessment is released, never posted as income.
            // The empty batch records finality even when there is no other payee.
            if legs.is_empty() {
                self.commit_batch(&batch, &[], minute, &BTreeMap::new())?;
                self.release_checked(&format!("{HOLD}{id}"), amount).expect("verified matching import hold");
                return Ok(());
            }
            self.commit_batch(&batch, &legs, minute, &BTreeMap::from([(format!("{HOLD}{id}").as_str(), amount)]))
        })();
        if result.is_err() {
            for key in created { self.remove_account(&key); }
        }
        result.map(|()| dues.iter().filter(|(g, _)| payer != format!("account:treasury:{g}")).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step4_duty_wallet_holds_are_isolated_and_invalid_commit_is_atomic() {
        let mut l = Ledger::initialize_people([("person:case", 0)]).unwrap();
        let a = "account:case:a";
        let b = "account:case:b";
        let first = "formal_shipment:1";
        let second = "formal_shipment:2";
        l.open_firm("firm:a", a, 100).unwrap();
        l.open_firm("firm:b", b, 100).unwrap();
        let cash = l.cash_conservation();
        l.lock_import_duty(first, a, 90).unwrap();
        l.lock_import_duty(second, a, 10).unwrap();
        assert!(l.lock_import_duty("formal_shipment:3", a, 1).is_err());
        assert!(l.cancel_import_duty(second, b).is_err());
        assert!(l.release("import-hold:formal_shipment:1", 90).is_err());

        let dues = [("organization:first".into(), 35), ("organization:second".into(), 55)];
        l.transfer("fixture:latter", b, "account:personal:case", 1, 10, "goods", "fixture").unwrap();
        let snapshot = l.snapshot();
        assert!(l.settle_import_duty(first, a, "target", &dues, 9).is_err());
        assert!(l.default_account("organization:first").is_none());
        assert!(l.default_account("organization:second").is_none());
        assert!(l.settle_import_duty(first, a, "target", &dues[..1], 10).is_err());
        assert!(l.settle_import_duty(first, b, "target", &dues, 10).is_err());
        assert_eq!(l.snapshot(), snapshot);
        let mut l = Ledger::restore(&snapshot, true).unwrap();
        assert_eq!(l.settle_import_duty(first, a, "target", &dues, 10).unwrap(), dues);
        assert_eq!(l.held_import_duty(second, a).unwrap(), 10);
        assert_eq!(l.default_account("firm:a").unwrap().available, 0);
        assert_eq!(l.default_account("firm:b").unwrap().available, 99);
        assert_eq!(l.default_account("organization:first").unwrap().cash, 35);
        assert_eq!(l.default_account("organization:second").unwrap().cash, 55);
        assert!(l.settle_import_duty(first, a, "target", &dues, 11).is_err());
        l.cancel_import_duty(second, a).unwrap();
        l.cancel_import_duty(second, a).unwrap();
        assert_eq!(l.default_account("firm:a").unwrap().available, 10);
        assert_eq!(l.cash_conservation(), cash);
    }
}
