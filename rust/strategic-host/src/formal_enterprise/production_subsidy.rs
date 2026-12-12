//! Earmarked wholesale losses. Both receipts replay in order even for an empty firm.
use super::{invalid, io, Ledger, CURRENCY, MAX_AMOUNT, SOURCE};

impl Ledger {
    pub(crate) fn settle_production_subsidy(
        &mut self, government: &str, firm: &str, center: &str, reference: &str, loss: i64, minute: i64,
    ) -> io::Result<()> {
        let grant = format!("subsidy:{reference}");
        let cost = format!("shortfall:{reference}");
        // The ordinary batch API requires opening funds for every debit. Here
        // the first transfer funds the second. Preflight its entire destination
        // and ID before paying, and reject replay before touching physical stock.
        if center.is_empty() || reference.is_empty() || !(1..=MAX_AMOUNT).contains(&loss)
            || self.accounts.get(firm).is_none_or(|a| a.role != "r1_firm" || a.denomination != CURRENCY)
            || self.accounts.get(SOURCE).is_none_or(|a| a.denomination != CURRENCY || a.balance > MAX_AMOUNT - loss)
            || [&grant, &cost].iter().any(|id| self.transaction_indexes.contains_key(*id) || self.money.ids.contains(*id))
        {
            return Err(invalid("invalid or duplicate industrial subsidy"));
        }
        let treasury = self.treasury_account(government)?;
        self.transfer(&grant, &treasury, firm, loss, minute, "production_subsidy", reference)?;
        // SOURCE is the same producer clearing account used by redeem_producer_receipts.
        // The caller credits this catchment's till exactly once on success.
        self.transfer(&cost, firm, SOURCE, loss, minute, "goods", center)
    }
}
