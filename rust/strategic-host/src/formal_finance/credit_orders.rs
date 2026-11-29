//! Explicit simulation orders for native saves and headless scenarios.
use super::{private_credit::{BankPolicy, LoanOrder}, InitialWorld};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrivateFinanceOrder {
    RegisterBank { organization: String, policy: BankPolicy },
    Capital { id: String, bank: String, investor: String, amount: i64 },
    Deposit { id: String, bank: String, depositor: String, amount: i64 },
    Withdraw { bank: String, depositor: String, amount: i64 },
    Loan { order: LoanOrder },
    Invest { id: String, loan: String, commodity: String, quantity_milli: i64 },
    Acquire { borrower: String, acquirer: String },
    Rescue { id: String, bank: String, government: String, amount: i64 },
    WindDown { bank: String },
}
impl InitialWorld {
    /// Administrative/headless order entry. Player UI callers must independently
    /// establish management/treasury authority, as with the existing fiscal API.
    pub fn apply_private_finance_order(&mut self, order: PrivateFinanceOrder) -> io::Result<()> {
        match order {
            PrivateFinanceOrder::RegisterBank { organization, policy } => self.register_commercial_bank(&organization, policy),
            PrivateFinanceOrder::Capital { id, bank, investor, amount } => self.subscribe_bank_capital(&id, &bank, &investor, amount),
            PrivateFinanceOrder::Deposit { id, bank, depositor, amount } => self.deposit_in_bank(&id, &bank, &depositor, amount),
            PrivateFinanceOrder::Withdraw { bank, depositor, amount } => self.request_bank_withdrawal(&bank, &depositor, amount),
            PrivateFinanceOrder::Loan { order } => self.request_enterprise_loan(order),
            PrivateFinanceOrder::Invest { id, loan, commodity, quantity_milli } => self.invest_enterprise_loan(&id, &loan, &commodity, quantity_milli),
            PrivateFinanceOrder::Acquire { borrower, acquirer } => self.acquire_insolvent_enterprise(&borrower, &acquirer),
            PrivateFinanceOrder::Rescue { id, bank, government, amount } => self.rescue_commercial_bank(&id, &bank, &government, amount),
            PrivateFinanceOrder::WindDown { bank } => self.wind_down_commercial_bank(&bank),
        }
    }
}
