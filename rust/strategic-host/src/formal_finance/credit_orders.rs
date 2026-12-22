//! Explicit simulation orders for native saves and headless scenarios.
use super::{private_credit::{BankPolicy, LoanOrder}, InitialWorld};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrivateFinanceOrder {
    DiscountCoveredBill { id: String, bank: String, acceptor: String, holder: String, face: i64, term_days: u16, annual_bp: u16 },
    RemitAcrossRegions { id: String, bank: String, payer: String, payee: String, principal: i64, fee_bp: u16 },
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
    /// Native player entry: recheck the current management mandate at submission.
    /// The administrative entry below remains available to AI and save tooling.
    pub fn apply_player_private_finance_order(&mut self, order: PrivateFinanceOrder) -> io::Result<()> {
        let organization = match &order {
            PrivateFinanceOrder::Loan { order } => order.borrower.as_str(),
            PrivateFinanceOrder::Invest { loan, .. } => self.private_credit().loans()
                .find(|row| row.order.id == *loan).map(|row| row.order.borrower.as_str())
                .ok_or_else(|| super::invalid("贷款已失效"))?,
            PrivateFinanceOrder::Acquire { acquirer, .. } => acquirer.as_str(),
            PrivateFinanceOrder::WindDown { bank } => bank.as_str(),
            _ => return Err(super::invalid("此项业务须由相应账户持有人办理")),
        };
        if !self.player_alive() || !self.org_can_act(organization, &self.character().id, crate::org_core::OrgAction::BorrowOrTransferAsset) {
            return Err(super::invalid("仅企业当前所有人或经理可以办理此项业务"));
        }
        self.apply_private_finance_order(order)
    }

    /// The same posted operating receipts used by insolvency review; no UI settlement.
    pub fn enterprise_operating_cash_flow(&self, organization: &str, since_day: i64) -> Option<i128> {
        let org = self.organization(organization)?;
        let account = self.private_credit().sites().find(|site| site.organization == organization)
            .map(|site| site.settlement_account.as_str()).or(org.account.as_deref())?;
        Some(self.ledger.operating_result(account, since_day))
    }

    /// Administrative/headless order entry. Player UI callers must independently
    /// establish management/treasury authority, as with the existing fiscal API.
    pub fn apply_private_finance_order(&mut self, order: PrivateFinanceOrder) -> io::Result<()> {
        match order {
            PrivateFinanceOrder::DiscountCoveredBill { id, bank, acceptor, holder, face, term_days, annual_bp } => self.discount_covered_bill(&id, &bank, &acceptor, &holder, face, term_days, annual_bp),
            PrivateFinanceOrder::RemitAcrossRegions { id, bank, payer, payee, principal, fee_bp } => self.remit_across_regions(&id, &bank, &payer, &payee, principal, fee_bp),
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
