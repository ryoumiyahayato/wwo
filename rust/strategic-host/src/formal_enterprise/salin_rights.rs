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
        let unlocked = |by: &str| target.unlocked(start, |id| self.site_pm_known_on(
            by, &plant.polity, &plant.recipe, id, start.current_day()));
        let legacy = operator != org && !plant.historical_operator_site()
            && !self.economic_opening.rangoon_opening();
        // A same-day invoice can only predate the new-signature restriction.
        // Never combine individual requirements from two organizations.
        let same_day = credit.cases.get(&org).is_some_and(|case|
            operator != org && case.resolved_day == Some(start.current_day()));
        if target.recipe != plant.recipe || !((!same_day && unlocked(&operator))
            || (legacy && unlocked(&org))) {
            return Err(bad());
        }
        Ok(target)
    }

    pub(in crate::formal_bootstrap) fn verified_retrofit_operator(&self, plant: &IndustrialPlant,
        credit: &PrivateCredit, contract: Option<&Retrofit>) -> Option<String> {
        let org = plant.organization();
        let minute = contract.map_or_else(|| self.clock.snapshot().total_minutes, |j| j.started_minute);
        let day = minute / MINUTES_PER_DAY;
        let mut operator = org.as_str();
        let mut payer = self.ledger.default_account(&plant.firm())?.account_id.to_owned();
        if credit.sites.get(&org).is_some_and(|site| site.organization != org
            || site.firm != plant.firm() || site.site != plant.site()) { return None; }
        if let Some(case) = credit.cases.get(&org) {
            if case.organization != org { return None; }
            if day > case.opened_day || contract.is_none_or(|job| !job.payer_is(&payer)) {
                let buyer = case.acquirer.as_deref()?;
                let resolved = case.resolved_day?;
                // Only a day is recorded for the transfer of control. No new
                // order may assume which party held control within that day.
                if day < resolved || resolved < case.opened_day || day == resolved
                    && (contract.is_none() || plant.historical_operator_site()
                        || self.economic_opening.rangoon_opening()) { return None; }
                let site = credit.sites.get(&org)?;
                let receipt = format!("private_credit:acquire:{org}");
                let flow = credit.flows.get(&receipt)?;
                let entity = self.organization(buyer)?;
                let buyer_account = entity.account.as_deref()?;
                if buyer == org || buyer_account == payer || site.operator != buyer
                    || self.ledger.default_account(entity.firm.as_deref()?)?.account_id != buyer_account
                    || site.settlement_account != buyer_account || flow.minute > minute
                    || flow.from != buyer_account || flow.to != payer || flow.kind != "asset_trade"
                    || flow.reference != org || flow.amount <= 0
                    || flow.id != receipt || self.ledger.payment_minute(&receipt) != Some(flow.minute)
                    || !self.ledger.has_payment(&receipt, buyer_account, &payer, flow.amount, "asset_trade", &org)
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
            if actual != operator || account != payer || !self.organization_operating(operator)
                || operator == org && plant.account() != payer { return None; }
        }
        Some(operator.to_owned())
    }
}
