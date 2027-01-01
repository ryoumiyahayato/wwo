//! Earnings paid after the ordinary household basket. Never post money here:
//! the ledger has already credited the true owner. No extra goods or demand.
use super::*;

impl LocalMarket {
    /// Some providers mirror their posted receipt immediately (e.g. schools
    /// and hospitals). Remember that part only until the final daily close.
    pub(crate) fn mirror_after_retail(&mut self, class: usize, amount: i64) -> io::Result<()> {
        let a = self.class_accounts.as_mut().and_then(|v| v.get_mut(class))
            .ok_or_else(|| invalid("missing paid household class"))?;
        let carry = a.closing_income.unwrap_or(0).checked_add(amount)
            .filter(|n| amount > 0 && *n <= MAX_AMOUNT)
            .ok_or_else(|| invalid("late household income exceeds limit"))?;
        a.mirrored_after_retail = a.mirrored_after_retail.checked_add(amount)
            .ok_or_else(|| invalid("late household mirror overflow"))?;
        a.closing_income = Some(carry);
        a.cash += amount as f64;
        self.household_cash += amount as f64;
        Ok(())
    }

    pub(super) fn accept_late_earnings(&mut self, amounts: [i64; 5]) -> io::Result<()> {
        let accounts = self.class_accounts.as_mut().ok_or_else(|| invalid("missing late household purses"))?;
        for (class, (a, amount)) in accounts.iter_mut().zip(amounts).enumerate() {
            if amount == 0 { continue; }
            let seen = a.mirrored_after_retail;
            if !(0..=amount).contains(&seen) { return Err(invalid("late wage exceeds posted earnings")); }
            let extra = amount - seen;
            let total = a.closing_income.unwrap_or(0).checked_add(extra)
                .filter(|&n| n <= MAX_AMOUNT).ok_or_else(|| invalid("closing household income overflow"))?;
            // Mirror only the previously unseen part. The full receipt is
            // income of this day and is used in the next basket exactly once.
            a.closing_income = (total > 0).then_some(total);
            a.cash += extra as f64;
            self.household_cash += extra as f64;
            a.income += amount as f64;
            self.income += amount as f64;
            // Normal retail already closed its income-less-spending roll.
            // Preserve that roll for the same four classified groups.
            if class < 4 { a.living.surplus = a.living.surplus.saturating_add(amount); }
            a.mirrored_after_retail = 0;
        }
        Ok(())
    }
}

impl MacroEconomy {
    pub(crate) fn finish_late_payroll(&mut self, ledger: &Ledger, start: crate::formal_ledger::producer_clearing::HouseholdIncomeCursor, minute: i64) -> io::Result<()> {
        for (center, amounts) in ledger.later_household_earnings(start, minute)? {
            self.local.get_mut(center).ok_or_else(|| invalid("missing late wage market"))?
                .accept_late_earnings(amounts)?;
        }
        Ok(())
    }
}
