//! Reconstruct the site's operator at the start of a retrofit. An acquisition
//! price can be paid before its creditor waterfall has actually closed.
use super::{InitialWorld, MINUTES_PER_DAY};
use crate::{formal_bootstrap::finance::private_credit::PrivateCredit,
    formal_enterprise::IndustrialPlant, tech_pm::Retrofit};

impl InitialWorld {
    // Older ordinary sites used the registered firm's technology. Preserve that
    // rule on replay. The supplied credit book can precede finance restoration.
    pub(in crate::formal_bootstrap) fn retrofit_operator_required(&self, plant: &IndustrialPlant,
        credit: &PrivateCredit, org: &str) -> bool {
        plant.historical_operator_site() || (self.economic_opening.rangoon_opening()
            && (credit.cases.contains_key(org)
                || credit.sites.get(org).is_some_and(|site| site.operator != org)))
    }

    pub(in crate::formal_bootstrap) fn verified_retrofit_operator(&self, plant: &IndustrialPlant,
        credit: &PrivateCredit, contract: Option<&Retrofit>) -> Option<String> {
        let org = plant.organization();
        let minute = contract.map_or_else(|| self.clock.snapshot().total_minutes, |j| j.started_minute);
        let day = minute / MINUTES_PER_DAY;
        let mut operator = org.as_str();
        let mut payer = plant.account();
        if let Some(case) = credit.cases.get(&org) {
            if day > case.opened_day || contract.is_none() {
                let buyer = case.acquirer.as_deref()?;
                let resolved = case.resolved_day?;
                // Only a day is recorded for the transfer of control. No new
                // order may assume which party held control within that day.
                if day <= resolved || resolved < case.opened_day || case.organization != org { return None; }
                let site = credit.sites.get(&org)?;
                let flow = credit.flows.get(&format!("private_credit:acquire:{org}"))?;
                let buyer_account = self.organization(buyer)?.account.as_deref()?;
                if site.operator != buyer || site.settlement_account != buyer_account
                    || flow.from != buyer_account || flow.to != payer || flow.kind != "asset_trade"
                    || flow.reference != org || flow.amount <= 0
                    || !(case.opened_day..=resolved).contains(&(flow.minute / MINUTES_PER_DAY)) {
                    return None;
                }
                operator = buyer;
                payer = buyer_account.to_owned();
            }
        }
        if let Some(job) = contract {
            if !job.payer_is(&payer) { return None; }
        } else {
            let (actual, _, account) = self.industrial_principal(plant)?;
            if actual != operator || account != payer { return None; }
        }
        Some(operator.to_owned())
    }
}
