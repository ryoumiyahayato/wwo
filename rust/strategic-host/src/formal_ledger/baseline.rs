//! Incremental, read-only reconciliation used only by the explicit baseline command.
use super::*;

#[derive(Default)]
pub(crate) struct LedgerCursor {
    transactions: usize,
    balances: BTreeMap<String, i128>,
    budgets: BTreeMap<String, i128>,
    difference: i128,
    initialized: bool,
}

#[derive(Serialize)]
pub(crate) struct LedgerAudit {
    pub accounts_cash: i128,
    pub authorized_budget: i128,
    pub cumulative_difference: i128,
    pub daily_difference: i128,
    pub authorized_budget_change: i128,
    pub transactions_checked: usize,
    pub accounts_checked: usize,
    pub maximum_account_difference: i128,
    pub absolute_account_difference: i128,
    pub invalid_accounts: Vec<String>,
    pub account_differences: BTreeMap<String, i128>,
    pub currencies: BTreeMap<String, [i128; 3]>,
}

#[derive(Default, Serialize)]
pub(crate) struct LedgerScopeAudit {
    pub accounts_checked: usize,
    pub daily_account_difference: Option<i128>,
    pub maximum_account_difference: Option<i128>,
    pub absolute_account_difference: Option<i128>,
    pub invalid_accounts: usize,
}

impl LedgerScopeAudit {
    fn add(&mut self, difference: i128, invalid: bool) {
        self.accounts_checked += 1;
        self.daily_account_difference = Some(self.daily_account_difference.unwrap_or(0) + difference);
        self.maximum_account_difference = Some(self.maximum_account_difference.unwrap_or(0).max(difference.abs()));
        self.absolute_account_difference = Some(self.absolute_account_difference.unwrap_or(0) + difference.abs());
        self.invalid_accounts += usize::from(invalid);
    }
}

impl Ledger {
    pub(crate) fn baseline_account_owners(&self) -> impl Iterator<Item = &str> {
        self.accounts.values().map(|account| account.owner.as_str())
    }

    /// Attribute already-computed account residuals without cloning the journal.
    /// Missing country coverage is null; a checked zero residual remains zero.
    pub(crate) fn baseline_scope_audit(
        &self, audit: &LedgerAudit, countries: &[&str], owner_units: &BTreeMap<String, String>,
    ) -> BTreeMap<String, LedgerScopeAudit> {
        let mut groups: BTreeMap<_, _> = ["global", "other_countries", "unattributed"].into_iter()
            .chain(countries.iter().copied()).map(|id| (id.to_owned(), LedgerScopeAudit::default())).collect();
        for (id, account) in &self.accounts {
            let group = match owner_units.get(&account.owner) {
                Some(unit) if countries.contains(&unit.as_str()) => unit.as_str(),
                Some(_) => "other_countries", None => "unattributed",
            };
            let difference = audit.account_differences.get(id).copied().unwrap_or(0);
            let invalid = audit.invalid_accounts.contains(id);
            for name in ["global", group] { groups.get_mut(name).unwrap().add(difference, invalid); }
        }
        // Deleted nonzero accounts cannot be assigned using a current owner.
        for (id, &difference) in &audit.account_differences {
            if self.accounts.contains_key(id) { continue; }
            for name in ["global", "unattributed"] { groups.get_mut(name).unwrap().add(difference, true); }
        }
        groups
    }
}

impl LedgerCursor {
    pub(crate) fn observe(&mut self, ledger: &Ledger) -> io::Result<LedgerAudit> {
        let mut budgets = BTreeMap::from([(CURRENCY.to_owned(), i128::from(ledger.budget))]);
        if let Some(regional) = &ledger.regional {
            for pair in optional_map(regional.currency_budgets.as_ref())? {
                let currency = pair[0].as_str().ok_or_else(|| invalid("invalid audit currency"))?;
                budgets.insert(currency.to_owned(), i128::from(integer(&pair[1])?));
            }
        }
        let mut net = BTreeMap::<String, i128>::new();
        let first = if self.initialized { self.transactions } else { ledger.transactions.len() };
        let rows = ledger.transactions.get(first..).ok_or_else(|| invalid("ledger journal shrank"))?;
        for row in rows {
            let receipt = Receipt::read(row, ledger.regional.is_some())?;
            *net.entry(receipt.from.to_owned()).or_default() -= i128::from(receipt.amount);
            *net.entry(receipt.to.to_owned()).or_default() += i128::from(receipt.amount);
        }
        let mut currencies = BTreeMap::<String, [i128; 3]>::new();
        for (currency, budget) in &budgets {
            currencies.insert(currency.clone(), [0, *budget, 0]);
            if self.initialized {
                let source = if currency == CURRENCY { SOURCE.to_owned() }
                    else { format!("account:scenario_currency:{currency}") };
                *net.entry(source).or_default() += budget - self.budgets.get(currency).copied().unwrap_or(0);
            }
        }
        let mut account_differences = BTreeMap::new();
        let mut invalid_accounts = Vec::new();
        let mut balances = BTreeMap::new();
        for (id, account) in &ledger.accounts {
            let balance = i128::from(account.balance);
            let currency = currencies.entry(account.denomination.clone()).or_default();
            currency[0] += balance;
            if !(0..=MAX_AMOUNT).contains(&account.balance)
                || account.reserved < 0 || account.reserved > account.balance {
                invalid_accounts.push(id.clone());
            }
            if self.initialized {
                let expected = self.balances.get(id).copied().unwrap_or(0)
                    + net.get(id).copied().unwrap_or(0);
                if balance != expected { account_differences.insert(id.clone(), balance - expected); }
            }
            balances.insert(id.clone(), balance);
        }
        for (id, previous) in &self.balances {
            if !balances.contains_key(id) {
                let expected = previous + net.get(id).copied().unwrap_or(0);
                if expected != 0 { account_differences.insert(id.clone(), -expected); }
            }
        }
        for row in currencies.values_mut() { row[2] = row[0] - row[1]; }
        let totals = currencies.get(CURRENCY).copied().unwrap_or_default();
        let daily_difference = if self.initialized { totals[2] - self.difference } else { 0 };
        let authorized_budget_change = if self.initialized {
            totals[1] - self.budgets.get(CURRENCY).copied().unwrap_or(0)
        } else { 0 };
        self.transactions = ledger.transactions.len();
        self.balances = balances;
        self.budgets = budgets;
        self.difference = totals[2];
        self.initialized = true;
        Ok(LedgerAudit {
            accounts_cash: totals[0], authorized_budget: totals[1], cumulative_difference: totals[2],
            daily_difference, authorized_budget_change, transactions_checked: rows.len(),
            accounts_checked: ledger.accounts.len(),
            maximum_account_difference: account_differences.values().map(|n| n.abs()).max().unwrap_or(0),
            absolute_account_difference: account_differences.values().map(|n| n.abs()).sum(),
            invalid_accounts, account_differences, currencies,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_reconciliation_distinguishes_transfers_and_unposted_cash() {
        let mut ledger = Ledger::initialize_people([("person:a", 30), ("person:b", 20)].into_iter()).unwrap();
        let mut cursor = LedgerCursor::default();
        cursor.observe(&ledger).unwrap();
        let from = ledger.default_account("person:a").unwrap().account_id.to_owned();
        let to = ledger.default_account("person:b").unwrap().account_id.to_owned();
        ledger.transfer("baseline_transfer", &from, &to, 7, 1, "purchase", "baseline").unwrap();
        assert_eq!(cursor.observe(&ledger).unwrap().maximum_account_difference, 0);
        ledger.accounts.get_mut(&from).unwrap().balance -= 3;
        ledger.accounts.get_mut(&to).unwrap().balance += 3;
        let observed = cursor.observe(&ledger).unwrap();
        assert_eq!(observed.cumulative_difference, 0);
        assert_eq!(observed.maximum_account_difference, 3);
        assert_eq!(observed.absolute_account_difference, 6);
    }

    #[test]
    fn baseline_reconciliation_allows_authorized_source_budget_growth() {
        let mut ledger = Ledger::initialize_people([("person:a", 30)].into_iter()).unwrap();
        let mut cursor = LedgerCursor::default();
        cursor.observe(&ledger).unwrap();
        ledger.budget += 10;
        ledger.accounts.get_mut(SOURCE).unwrap().balance += 10;
        let observed = cursor.observe(&ledger).unwrap();
        assert_eq!(observed.maximum_account_difference, 0);
        assert_eq!(observed.authorized_budget_change, 10);
        assert_eq!(observed.cumulative_difference, 0);
    }

    #[test]
    fn baseline_scopes_reconcile_receipts_and_leave_missing_coverage_null() {
        let mut ledger = Ledger::initialize_people([("person:a", 30), ("person:b", 20)].into_iter()).unwrap();
        let owners = BTreeMap::from([("person:a".into(), "country_a".into()), ("person:b".into(), "country_b".into())]);
        let mut cursor = LedgerCursor::default(); cursor.observe(&ledger).unwrap();
        let from = ledger.default_account("person:a").unwrap().account_id.to_owned();
        let to = ledger.default_account("person:b").unwrap().account_id.to_owned();
        ledger.transfer("scope_transfer", &from, &to, 7, 1, "purchase", "baseline").unwrap();
        let audit = cursor.observe(&ledger).unwrap();
        let groups = ledger.baseline_scope_audit(&audit, &["country_a", "country_b", "country_missing"], &owners);
        assert_eq!(groups["country_a"].daily_account_difference, Some(0));
        assert_eq!(groups["country_b"].daily_account_difference, Some(0));
        assert_eq!(groups["country_missing"].daily_account_difference, None);
        assert_eq!(groups["unattributed"].accounts_checked, 1);
        ledger.accounts.get_mut(&from).unwrap().balance -= 2;
        ledger.accounts.get_mut(&to).unwrap().balance += 2;
        let audit = cursor.observe(&ledger).unwrap();
        let groups = ledger.baseline_scope_audit(&audit, &["country_a", "country_b"], &owners);
        assert_eq!(groups["global"].daily_account_difference, Some(0));
        assert_eq!(groups["global"].absolute_account_difference, Some(4));
        assert_eq!(groups["country_a"].daily_account_difference, Some(-2));
        assert_eq!(groups["country_b"].daily_account_difference, Some(2));
    }
}
