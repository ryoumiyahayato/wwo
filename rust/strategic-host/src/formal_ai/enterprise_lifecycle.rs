//! Daily supply mandates and the four-week review of a private operator's liquidity.
use super::{InitialWorld, REVIEW_DAYS};
use crate::formal_bootstrap::{
    character_actions::{ActionOutcome, CharacterAction},
    finance::private_credit::{BankStatus, BankruptcyCase, EnterpriseStatus, LoanOrder, LoanPurpose},
};
use crate::{formal_clock::MINUTES_PER_DAY, formal_enterprise::IndustrialPlant};
use std::io;

pub(crate) struct SupplyMandate {
    pub(crate) government: String,
    pub(crate) budget: i64,
    pub(crate) good: String,
    pub(crate) price: f64,
    pub(crate) batches: i64,
}

impl InitialWorld {
    // Operating results exclude treasury transfers. An already compensated loss
    // cannot be carried into a later, private review as an unfunded deficit.
    pub(super) fn uncovered_losses(&self, firm: &str, mut previous: i128, mut current: i128) -> Option<i64> {
        let day = self.clock.current_day();
        let start = day + 1 - 2 * REVIEW_DAYS;
        for receipt in self.ledger.personal_receipts(firm)
            .take_while(|r| r.minute / MINUTES_PER_DAY >= start)
            .filter(|r| r.incoming && r.kind == "production_subsidy")
        {
            if receipt.minute / MINUTES_PER_DAY < start + REVIEW_DAYS {
                previous += i128::from(receipt.amount);
            } else {
                current += i128::from(receipt.amount);
            }
        }
        (previous < 0 && current < 0).then(|| (-current).min(i128::from(i64::MAX)) as i64)
    }

    fn capital_pending(&self, id: &str) -> bool {
        self.character_actions.records.values().any(|record| {
            record.outcome == ActionOutcome::Pending && record.quote.capital > 0
                && matches!(record.order, CharacterAction::Invest { offer }
                    if self.character_actions.offers.get(&offer).is_some_and(|o| o.organization == id))
        })
    }

    pub(super) fn resolve_private_distress(
        &mut self, plant: &IndustrialPlant, shortfall: i64, recovery: bool,
    ) -> io::Result<()> {
        let id = plant.organization();
        let firm = plant.firm();
        let day = self.clock.current_day();
        if self.private_credit().banks.contains_key(&id) || self.capital_pending(&id) {
            return Ok(());
        }
        // A funded withdrawal clears in today's ordinary credit service.
        let deposit = self.private_credit().banks().find_map(|bank| {
            let claim = *bank.deposits.get(&firm)?;
            let amount = self.private_credit().withdrawal_capacity(&self.ledger, &bank.organization, &firm).min(claim);
            (amount > 0).then(|| (bank.organization.clone(), amount))
        });
        if let Some((bank, amount)) = deposit {
            self.request_bank_withdrawal(&bank, &firm, amount)?;
            return Ok(());
        }

        // Enroll even a previously idle, debt-free plant with its actual assets
        // and last staffed shift. This does not reopen it or book any cash.
        self.register_financed_plant(&id, plant);
        let lenders: Vec<_> = self.private_credit().banks()
            .filter(|b| b.status == BankStatus::Operating && !self.player_directs(&b.organization)
                && self.organization(&b.organization).is_some_and(|o| o.unit == plant.polity))
            .map(|b| b.organization.clone()).collect();
        // Cover one realized window. Use the same terms and credit checks as
        // industrial investment, with no automatic rollover of arrears.
        if !self.private_credit().loans().any(|l| l.order.borrower == id && l.overdue(day)) {
            for lender in lenders {
                let order = LoanOrder {
                    id: format!("working_{}_{day}", id.trim_start_matches("organization:")),
                    lender, borrower: id.clone(), principal: shortfall, annual_rate_bp: 800,
                    period_days: REVIEW_DAYS as u32, periods: 4, purpose: LoanPurpose::WorkingCapital,
                };
                if self.request_enterprise_loan(order).is_ok()
                    && self.ledger.default_account(&firm).is_some_and(|a| a.available >= shortfall) {
                    if recovery && self.enterprises.stopped.remove(&firm) {
                        self.enterprises.industry_restart_limits.insert(firm, 1);
                    }
                    return Ok(());
                }
            }
        }
        let credit = &mut self.finance.private_credit;
        let site = credit.sites.get_mut(&id).unwrap();
        site.status = EnterpriseStatus::Administration;
        site.employed = 0;
        credit.cases.insert(id.clone(), BankruptcyCase {
            organization: id.clone(), opened_day: day, workers_at_filing: site.staffed_positions,
            ..Default::default()
        });
        self.begin_enterprise_liquidation(&id)?;
        self.enterprises.industry_staffed_positions.remove(&firm);
        self.enterprises.industry_restart_limits.remove(&firm);
        // The daily estate dispatcher sells real lots, services principal
        // and interest, then distributes or escrows the remaining equity.
        self.report_firm(format!("bankruptcy:{id}"), &id, None, "停产清算",
            "连续两期经营亏损，现款或资产不足且无法取得周转资金，已遣散工人并移交清算。".into());
        Ok(())
    }
}

#[cfg(test)]
#[path = "enterprise_lifecycle_tests.rs"]
mod tests;
