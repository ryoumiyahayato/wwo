//! Reconstruct the site's operator at the start of a retrofit. An acquisition
//! price can be paid before its creditor waterfall has actually closed.
use super::{InitialWorld, MINUTES_PER_DAY};
use crate::{formal_bootstrap::finance::private_credit::PrivateCredit,
    formal_enterprise::IndustrialPlant, tech_pm::Retrofit};

impl InitialWorld {
    // Only a verified, paid contract may use the pre-Rangoon rule. Native
    // restore has verified the complete receipt in FacilityPmState::restore
    // but may not yet have installed the supplied finance book.
    pub(super) fn signed_method(&self, plant: &IndustrialPlant, credit: &PrivateCredit,
        previous: &str, job: &Retrofit) -> std::io::Result<&'static crate::tech_pm::ProductionMethod> {
        let bad = || super::invalid("unverified retrofit contract or signing authority");
        let receipt = job.receipt(&plant.site());
        let seller = super::Ledger::market_account_id(
            &self.macro_economy.markets().get(&plant.polity).ok_or_else(bad)?.id);
        if !job.contractor_is(&seller) || job.started_minute % MINUTES_PER_DAY != 0
            || self.ledger.payment_minute(&receipt) != Some(job.started_minute)
            || !crate::tech_pm::industrial::installation_valid(plant.registered_key(), &job.target_id) {
            return Err(bad());
        }
        let operator = self.verified_retrofit_operator(plant, credit, Some(job)).ok_or_else(bad)?;
        let org = plant.organization();
        let payer = if operator == org {
            self.ledger.default_account(&plant.firm()).ok_or_else(bad)?.account_id
        } else {
            self.organization(&operator).and_then(|o| o.account.as_deref()).ok_or_else(bad)?
        };
        if !job.payer_is(payer) || !self.ledger.has_payment(&receipt, payer, &seller,
            i64::from(job.paid_centimes), "capital_equipment", &format!("{previous}:{}", job.target_id)) {
            return Err(bad());
        }
        let mut start = crate::formal_clock::GameClock::default();
        start.advance_minutes(job.started_minute)?;
        let target = super::catalog().method(&job.target_id)?;
        // A paid conversion may be older than the rule requiring the buyer's
        // own qualifications. Resolve one authority for the entire original bill.
        let authority = self.retrofit_authority(plant, job).ok_or_else(bad)?;
        if target.recipe != plant.recipe
            || !crate::tech_pm::industrial::compatible_predecessor(previous, &job.target_id)
            || !target.unlocked(start, |id| self.contracted_pm_known_by(&authority, plant, job, id)) {
            return Err(bad());
        }
        Ok(target)
    }

    pub(in crate::formal_bootstrap) fn verified_retrofit_operator(&self, plant: &IndustrialPlant,
        credit: &PrivateCredit, contract: Option<&Retrofit>) -> Option<String> {
        let org = plant.organization();
        let minute = contract.map_or_else(|| self.clock.snapshot().total_minutes, |j| j.started_minute);
        let day = minute / MINUTES_PER_DAY;
        let account = plant.account();
        if self.ledger.default_account(&plant.firm())?.account_id != account
            || credit.sites.get(&org).is_some_and(|site| site.organization != org
                || site.firm != plant.firm() || site.site != plant.site()) { return None; }
        let (operator, payer) = if let Some(case) = credit.cases.get(&org) {
            if case.organization != org { return None; }
            if contract.is_some_and(|job| job.payer_is(&account)) {
                // A later transfer does not revoke a paid job at the original site.
                if day > case.opened_day || credit.flows.get(&format!("private_credit:acquire:{org}"))
                    .is_some_and(|flow| flow.minute < minute) { return None; }
                (org, account)
            } else {
                let old = contract.is_some_and(|job| !plant.historical_operator_site()
                    && !self.economic_opening.rangoon_opening()
                    && self.retrofit_authority(plant, job).as_deref() == Some(org.as_str()));
                let (buyer, account, ..) = self.acquisition_at(credit, plant, minute, old)?;
                (buyer, account)
            }
        } else {
            (org, account)
        };
        if let Some(job) = contract {
            if !job.payer_is(&payer) { return None; }
        } else {
            let (actual, _, account) = self.industrial_principal(plant)?;
            if actual != operator || account != payer || !self.organization_operating(&operator) {
                return None;
            }
        }
        Some(operator)
    }
}
