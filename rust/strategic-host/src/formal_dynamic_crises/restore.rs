use super::*;
use crate::formal_save::{field, map, tagged};
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn restore_dynamic_crises(
        &mut self,
        saved: Option<CrisisBook>,
    ) -> io::Result<()> {
        let Some(book) = saved else {
            // Re-seed from restored research, not the opening-only baseline.
            self.dynamic_crises = CrisisBook::default();
            self.initialize_crisis_technology();
            self.dynamic_crises.last_day = Some(self.clock.current_day());
            return Ok(());
        };
        let day = self.clock.current_day();
        let bad = || invalid("invalid dynamic crisis timeline, scope, cooldown or receipt");
        if book.last_day.is_some_and(|d| !(0..=day).contains(&d))
            || !book.technology_initialized
                && (!book.log.is_empty() || !book.technology_seen.is_empty())
        {
            return Err(bad());
        }
        let completed = self.global_technology_completions();
        if book
            .technology_seen
            .iter()
            .any(|t| !completed.contains_key(t))
        {
            return Err(bad());
        }
        let mut latest = BTreeMap::<String, usize>::new();
        let mut technologies = BTreeSet::new();
        let mut expected_payments = BTreeSet::new();
        let mut expected_reforms = BTreeSet::new();
        let issued = book.retired.checked_add(book.log.len() as u64).filter(|n| *n < u64::MAX).ok_or_else(bad)?;
        if book.log.last().map_or(0, |r| r.id) != issued { return Err(bad()); }
        for (i, row) in book.log.iter().enumerate() {
            if row.id == 0 || i > 0 && row.id <= book.log[i - 1].id
                || !(1..=day).contains(&row.opened_day)
                || row
                    .resolved_day
                    .is_some_and(|d| d < row.opened_day || d > day)
                || i > 0 && row.opened_day < book.log[i - 1].opened_day
                || self
                    .political_organization(&row.signal.government)
                    .is_none()
                    && self.organization(&row.signal.government).is_none()
                || !row.signal.indicators.stock_days.is_finite()
                || row.signal.indicators.stock_days < 0.
                || row.signal.indicators.unrest_bp > 10_000
                || row.signal.indicators.nutrition_bp > 10_000
                || row.signal.indicators.npl_bp > 10_000
                || row.signal.indicators.radical_bp > 10_000
                || row.signal.indicators.concentration_bp > 10_000
                || row.signal.indicators.labor_ration_centimes.is_some_and(|amount| {
                    row.signal.kind != CrisisKind::GeneralStrike
                        || row.signal.leader.is_none()
                        || !(1..=crate::formal_ledger::MAX_AMOUNT).contains(&amount)
                })
                || !row.signal.stressed
            {
                return Err(bad());
            }
            let scope_valid = match (&row.signal.scope, row.signal.kind) {
                (Scope::District(d), CrisisKind::Famine | CrisisKind::GeneralStrike) => {
                    self.administration().get(*d).is_some()
                        && row
                            .signal
                            .center
                            .as_ref()
                            .is_some_and(|c| self.macro_economy.local.contains_key(c))
                }
                (Scope::Bank(b), CrisisKind::BankingPanic) => {
                    self.finance.private_credit.banks.contains_key(b)
                }
                (Scope::Commodity { unit, good }, CrisisKind::IndustrialMonopoly) => {
                    self.macro_economy
                        .markets()
                        .get(unit)
                        .is_some_and(|m| m.commodities.contains_key(good))
                        && row
                            .signal
                            .leader
                            .as_ref()
                            .is_some_and(|o| self.organization(o).is_some())
                }
                (Scope::Government(g), CrisisKind::RevolutionaryUpheaval) => {
                    g == &row.signal.government
                }
                (Scope::Technology(t), CrisisKind::TechFirstBreakthrough) => {
                    technologies.insert(t.clone())
                        && book.technology_seen.contains(t)
                        && completed.get(t).is_some_and(|(d, owners)| {
                            *d == row.opened_day
                                && *d > 0
                                && row.signal.leader.as_deref() == Some(owners.join("|").as_str())
                        })
                        && row.resolved_day.is_none_or(|d| d == row.opened_day + 30)
                }
                _ => false,
            };
            if !scope_valid {
                return Err(bad());
            }
            if let Some(previous) = latest.insert(row.signal.key(), i) {
                let last = &book.log[previous];
                if last.resolved_day.is_none_or(|d| {
                    row.opened_day
                        < d + i64::from(row.signal.kind.timing().2)
                            + i64::from(row.signal.kind.timing().0)
                            - 1
                }) {
                    return Err(bad());
                }
            }
            if let Some(choice) = &row.choice {
                if !(row.opened_day..=row.resolved_day.unwrap_or(day)).contains(&choice.day)
                    || !row.signal.kind.accepts(&choice.decision)
                    || choice.paid_centimes < 0
                {
                    return Err(bad());
                }
                let government = choice.government.as_deref().unwrap_or(&row.signal.government);
                if self.political_organization(government).is_none() {
                    return Err(bad());
                }
                let reference = row.reference();
                if choice.decision == Decision::ParliamentaryReform {
                    if let Some(motion_reference) = &choice.reform_motion {
                        if motion_reference != &reference || !expected_reforms.insert((government.to_owned(), reference.clone())) {
                            return Err(bad());
                        }
                        let gov = self.regime_government(government).ok_or_else(bad)?;
                        let records: Vec<_> = gov.records.iter().filter_map(|record| match &record.action {
                            super::super::regime::GovernmentAction::Ratified { motion, .. }
                                if motion.crisis_reference.as_ref() == Some(motion_reference) => Some((motion, record.minute)),
                            _ => None,
                        }).collect();
                        let pending = gov.motion.as_ref().filter(|motion| motion.crisis_reference.as_ref() == Some(motion_reference));
                        if records.len() + usize::from(pending.is_some()) != 1 {
                            return Err(bad());
                        }
                        let motion = pending.or_else(|| records.first().map(|(motion, _)| *motion)).unwrap();
                        let enacted = records.first().map(|(_, minute)| minute / crate::formal_clock::MINUTES_PER_DAY);
                        if motion.introduced_minute / crate::formal_clock::MINUTES_PER_DAY != choice.day
                            || choice.reform_enacted_day.is_some_and(|saved| Some(saved) != enacted)
                            || choice.paid_centimes != 0
                        {
                            return Err(bad());
                        }
                    } else if choice.reform_enacted_day.is_some() {
                        return Err(bad());
                    }
                } else if choice.reform_motion.is_some() || choice.reform_enacted_day.is_some() {
                    return Err(bad());
                }
                let (id, kind, from, to) = match &choice.decision {
                    Decision::Relief {
                        good,
                        quantity_milli,
                    } => {
                        if !(1..=1_000_000_000).contains(quantity_milli)
                            || self.macro_economy.crisis_base_price(good).is_none()
                        {
                            return Err(bad());
                        }
                        let center = row.signal.center.as_ref().ok_or_else(bad)?;
                        let unit = &self.macro_economy.local[center].unit;
                        (
                            reference.clone(),
                            "crisis_relief",
                            self.ledger
                                .default_account(government)
                                .ok_or_else(bad)?
                                .account_id
                                .to_owned(),
                            format!(
                                "account:market_receipts:{}",
                                self.macro_economy.markets()[unit].id
                            ),
                        )
                    }
                    Decision::Rescue { centimes } => {
                        if *centimes != choice.paid_centimes || *centimes <= 0 {
                            return Err(bad());
                        }
                        let Scope::Bank(bank) = &row.signal.scope else {
                            return Err(bad());
                        };
                        let credit = &self.finance.private_credit;
                        let legacy_id = format!("private_credit:{reference}");
                        let id = credit.external_orders.get(&reference).unwrap_or(&legacy_id);
                        let b = &credit.banks[bank];
                        if !expected_payments.insert(id.clone()) || !self.ledger.has_payment(
                            id,
                            self.ledger
                                .default_account(government)
                                .ok_or_else(bad)?
                                .account_id,
                            &b.account,
                            *centimes,
                            "bank_rescue",
                            bank,
                        ) || self
                            .ledger
                            .payment_minute(id)
                            .is_none_or(|m| m / 1440 != choice.day)
                        {
                            return Err(bad());
                        }
                        continue;
                    }
                    Decision::Charter { centimes } => {
                        if *centimes != choice.paid_centimes || *centimes <= 0 {
                            return Err(bad());
                        }
                        (
                            reference.clone(),
                            "crisis_charter",
                            self.organization(row.signal.leader.as_deref().ok_or_else(bad)?)
                                .and_then(|o| o.account.clone())
                                .ok_or_else(bad)?,
                            self.ledger
                                .default_account(government)
                                .ok_or_else(bad)?
                                .account_id
                                .into(),
                        )
                    }
                    Decision::Suppress | Decision::MartialLaw => {
                        if choice.paid_centimes != 500 {
                            return Err(bad());
                        }
                        let unit = self
                            .political_organization(government)
                            .and_then(|o| o.opening_polity_id.as_deref())
                            .and_then(|p| p.strip_prefix("state:"))
                            .ok_or_else(bad)?;
                        (
                            reference.clone(),
                            "crisis_enforcement",
                            self.ledger
                                .default_account(government)
                                .ok_or_else(bad)?
                                .account_id
                                .into(),
                            format!(
                                "account:market_receipts:{}",
                                self.macro_economy.markets().get(unit).ok_or_else(bad)?.id
                            ),
                        )
                    }
                    Decision::Requisition {
                        good,
                        quantity_milli,
                    } => {
                        if choice.paid_centimes != 0
                            || !(1..=1_000_000_000).contains(quantity_milli)
                            || self.macro_economy.crisis_base_price(good).is_none()
                        {
                            return Err(bad());
                        }
                        continue;
                    }
                    _ => {
                        if choice.paid_centimes != 0 {
                            return Err(bad());
                        }
                        continue;
                    }
                };
                if !self
                    .ledger
                    .has_payment(&id, &from, &to, choice.paid_centimes, kind, &reference)
                    || self
                        .ledger
                        .payment_minute(&id)
                        .is_none_or(|m| m / 1440 != choice.day)
                {
                    return Err(bad());
                }
                expected_payments.insert(id);
            }
        }
        for (key, w) in &book.watches {
            if w.last_day.is_none_or(|d| !(0..=day).contains(&d))
                || w.next_allowed_day < 0
                || w.active.is_some_and(|i| {
                    i >= book.log.len() || !book.log[i].active() || book.log[i].signal.key() != *key
                })
                || w.bad_days > 120
                || w.good_days > 10
            {
                return Err(bad());
            }
            if let Some(&i) = latest.get(key) {
                let row = &book.log[i];
                if row.active() != (w.active == Some(i))
                    || row.resolved_day.is_some_and(|d| {
                        w.next_allowed_day != d + i64::from(row.signal.kind.timing().2)
                    })
                {
                    return Err(bad());
                }
            } else if w.active.is_some() || w.next_allowed_day != 0 {
                return Err(bad());
            }
        }
        if latest.keys().any(|key| !book.watches.contains_key(key)) {
            return Err(bad());
        }
        for owner in self.government_roster() {
            let Some(government) = self.regime_government(&owner.identity.id) else { continue };
            for motion in government.motion.iter().chain(government.records.iter().filter_map(|record| match &record.action {
                super::super::regime::GovernmentAction::Ratified { motion, .. } => Some(motion),
                _ => None,
            })) {
                if let Some(reference) = &motion.crisis_reference {
                    if !expected_reforms.contains(&(owner.identity.id.clone(), reference.clone())) {
                        return Err(bad());
                    }
                }
            }
        }
        // Deleting a paid crisis must not permit a second charge after load.
        let ledger = self.ledger.snapshot();
        for tx in tagged(field(map(&ledger)?, "transactions")?, "array")? {
            let id = field(map(tx)?, "transaction_id")?
                .as_str()
                .unwrap_or_default();
            if (id.starts_with("dynamic_crisis:")
                || id.starts_with("private_credit:dynamic_crisis:")
                || id.starts_with("private_credit:external:dynamic_crisis:"))
                && !expected_payments.contains(id)
            {
                return Err(bad());
            }
        }
        self.dynamic_crises = book;
        self.refresh_crisis_response_governments();
        self.refresh_crisis_reform_choices();
        // Restore builds the market view before loading crises. Its stock stamp
        // has not changed, but the crisis contribution to unrest has.
        self.administrative_markets = None;
        Ok(())
    }
}
