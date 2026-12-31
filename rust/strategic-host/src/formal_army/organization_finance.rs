//! Payroll, garrison tax and the military command tree share the formal ledgers.
//! No separate soldiers, wages or inventory are created by this adapter.
use super::*;
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_work::Job,
    org_core::{ Alignment, DemandKind, Outcome, Showdown, Side},
};

#[cfg(test)]
use crate::org_core::{Owner, Payment};

const SOLDIERS: usize = 1;

impl ArmyBook {
    /// The tactical event is not replayed by native restore. Store its effect
    /// on the faction while the loss itself is committed, before offering it
    /// to the short-lived map notification buffer.
    pub(super) fn react_to_losses(organizations: &mut Organizations, loss: &TacticalLoss) {
        let Some(faction) = organizations
            .get(&loss.unit)
            .ok()
            .and_then(|row| row.factions().get(SOLDIERS))
        else {
            return;
        };
        let disabled =
            u128::from(loss.killed) + u128::from(loss.wounded) + u128::from(loss.captured);
        let rate = (disabled * 100)
            .div_ceil(u128::from(loss.initial_strength.max(1)))
            .min(100) as u8;
        let value = faction.discontent.get().saturating_add(rate).min(100);
        organizations
            .set_discontent(&loss.unit, SOLDIERS, Percent::new(value).unwrap())
            .expect("validated military faction");
    }
}

impl InitialWorld {
    /// A political actor may have been established by a territorial order
    /// after the opening commercial registry was built.
    pub(in crate::formal_bootstrap) fn military_parent_id(&self, owner: &str) -> io::Result<OrgId> {
        self.political_organization(owner)
            .map(|g| OrgId::military_unit(&g.identity.id))
            .ok_or_else(|| invalid("unregistered military government"))
    }

    pub(in crate::formal_bootstrap) fn validate_military_finance(&self) -> io::Result<()> {
        self.org_registry
            .validate_registered_rows()?;
        for army in self.armies.units.values() {
            let row = self
                .military_organization(&army.organization)
                .ok_or_else(|| invalid("unregistered army organization"))?;
            for (payer, shares) in &army.condition.payees {
                if payer != army.organization.as_str() && self.political_organization(payer).is_none()
                    || shares.keys().any(|person| {
                        self.ledger.default_account(person).is_none() ||
                            !(person.starts_with("cohort:producers:") && person.ends_with(":0")
                                || self.identities.contains_key(person))
                    }) {
                    return Err(invalid("invalid military payroll counterparties"));
                }
            }
            if row
                .parent()
                .is_some_and(|parent| parent.as_str() != army.government)
                || army.condition.last_payroll_day.is_some_and(|day| day > self.clock.current_day())
                || self.ledger.default_account(army.organization.as_str()).is_some()
                    && self.ledger.org_account(&army.organization).is_none()
            {
                return Err(invalid(
                    "military affiliation or fund differs from its registry",
                ));
            }
        }
        Ok(())
    }

    fn military_account(&mut self, unit: &OrgId) -> io::Result<String> {
        self.ledger.open_org_account(unit, false)
    }

    /// Locate the participating garrisons once, preserving the existing
    /// municipal share and force-strength split. No army is created here.
    fn levy_garrisons(&self, districts: &[AdminId], government: &str)
        -> io::Result<(usize, BTreeMap<AdminId, Vec<(OrgId, u64)>>)> {
        let controlled: BTreeSet<_> = districts
            .iter()
            .copied()
            .filter(|&district| {
                self.administration()
                    .get(district)
                    .and_then(|d| d.controlling_government_org_id.as_deref())
                    == Some(government)
            })
            .collect();
        let mut garrisons: BTreeMap<AdminId, Vec<(OrgId, u64)>> = BTreeMap::new();
        if controlled.is_empty() { return Ok((1, garrisons)); }
        for (id, army) in self.armies() {
            if army.government != government
                || army.strength == 0
                || army.destination.is_some()
                || self.army_unavailable_for_land(id)
            {
                continue;
            }
            let Some(district) = self
                .deployed_district(army)
                .filter(|d| controlled.contains(d))
            else {
                continue;
            };
            let row = self.org_registry
                .live(&army.organization)?;
            if row
                .parent()
                .is_some_and(|parent| parent.as_str() == government)
                && self.military_counter_public(army)
            {
                garrisons
                    .entry(district)
                    .or_default()
                    .push((army.organization.clone(), army.strength));
            }
        }
        Ok((controlled.len().max(1), garrisons))
    }

    /// Preflight the existing division of a funded levy without crediting an
    /// intermediate account. The market close atomically posts the retained
    /// military shares and the treasury's remainder from the same cash hold.
    pub(in crate::formal_bootstrap) fn split_funded_garrison_levy(
        &mut self,
        districts: &[AdminId],
        government: &str,
        amount: i64,
        recipients: &mut BTreeMap<String, i64>,
    ) -> io::Result<()> {
        let treasury = self.ledger.treasury_account(government)?;
        let (controlled, garrisons) = self.levy_garrisons(districts, government)?;
        let slice = amount / controlled as i64;
        let mut central = amount;
        for units in garrisons.values() {
            let total = units.iter().map(|(_, n)| i128::from(*n)).sum::<i128>();
            for (unit, strength) in units {
                let due = (i128::from(slice) * i128::from(*strength) / total) as i64;
                if due == 0 { continue; }
                // Remit under the current registry, but only from garrisons of
                // the government already owed this tax. An inactive superior
                // cannot redirect the claimant's money to a different one.
                let row = self.org_registry.live(unit)?;
                let Some(link) = row.affiliation() else { continue; };
                if row.parent().is_none_or(|org| org.as_str() != government) { continue; }
                let retain = due - link.remittable(due);
                if retain == 0 { continue; }
                let account = self.military_account(unit)?;
                let planned = recipients.get(&account).copied().unwrap_or(0);
                let room = self.ledger.room_for_receipt(&account).unwrap_or(0);
                let paid = retain.min((room - planned).max(0));
                if paid > 0 {
                    *recipients.entry(account).or_default() += paid;
                    central -= paid;
                }
            }
        }
        if central > 0 { *recipients.entry(treasury).or_default() += central; }
        Ok(())
    }

    #[cfg(test)]
    /// Route an existing assessment, never levy a second tax. Each eligible
    /// district receives one slice at most; multiple commands in a district
    /// split its slice by enrolled strength. All rounding remains central.
    pub(in crate::formal_bootstrap) fn remit_garrison_levy(
        &mut self,
        market: &str,
        districts: &[AdminId],
        government: &str,
        day: i64,
        amount: i64,
    ) -> io::Result<()> {
        let treasury = self.ledger.treasury_account(government)?;
        if amount == 0 {
            return Ok(());
        }
        let (controlled, garrisons) = self.levy_garrisons(districts, government)?;
        let slice = amount / controlled as i64;
        let mut central = amount;
        for units in garrisons.values() {
            let total = units.iter().map(|(_, n)| i128::from(*n)).sum::<i128>();
            for (unit, strength) in units {
                let due = (i128::from(slice) * i128::from(*strength) / total) as i64;
                if due == 0 {
                    continue;
                }
                let account = self.military_account(unit)?;
                let id = format!("garrison:remit:{market}:{}:{day}", unit.as_str());
                // Both the market debit and onward transfer have stable IDs.
                self.macro_economy
                    .remit_levy(market, &mut self.ledger, &account, day, due)?;
                if self.ledger.payment_minute(&id).is_none() {
                    self.org_registry.remit(
                        unit,
                        due,
                        Payment {
                            ledger: &mut self.ledger,
                            id: &id,
                            minute: day * MINUTES_PER_DAY,
                        },
                    )?;
                }
                central -= due;
            }
        }
        self.macro_economy
            .remit_levy(market, &mut self.ledger, &treasury, day, central)
    }

    pub(in crate::formal_bootstrap) fn military_pay_overdue(&self, payer: &str) -> bool {
        // During the paycheck phase the world clock is still at the prior
        // boundary. A newly maturing, still financeable bill is not yet a
        // default. After closing, the clock makes any unpaid remainder visible.
        let closed_day = self.clock.current_day();
        self.armies.units.values().any(|u| u.condition.arrears_centimes > 0 && u.condition.payees
            .get(payer).is_some_and(|p| p.values().any(|s|
                s.overdue_since.is_some_and(|day| day <= closed_day))))
    }

    /// Salary earned before a transfer or separation remains on the original
    /// debtor's books. Neither the current command nor the payees are disclosed.
    pub(in crate::formal_bootstrap) fn military_pay_totals(&self, payer: &str) -> (i128, i128) {
        self.armies.units.values().filter_map(|u| u.condition.payees.get(payer))
            .flat_map(|shares| shares.values())
            .fold((0i128, 0i128), |(earned, overdue), s|
                (earned.saturating_add(s.earned), overdue.saturating_add(s.overdue)))
    }

    // Stable between processes and architectures; the 29th–31st never carry payroll.
    fn payday(payer: &str) -> u32 {
        (payer.bytes().fold(2_166_136_261u32, |h,b| (h ^ u32::from(b)).wrapping_mul(16_777_619)) % 28) + 1
    }

    pub(in crate::formal_bootstrap) fn migrate_military_payroll(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let mut missing = self.wages.collect_old_military_watches()?;
        for (id,u) in &self.armies.units {
            let old = u.condition.legacy_unpaid;
            if !(0..=MAX_AMOUNT).contains(&old) { return Err(invalid("invalid legacy military wage balance")); }
            if old == 0 { continue; }
            if !u.condition.payees.is_empty() || u.condition.arrears_centimes != 0
                || u.condition.arrears_days == 0 || u.condition.last_payroll_day.is_none() {
                return Err(invalid("duplicate or undated military wage balance"));
            }
            let org = self.military_organization(&u.organization).ok_or_else(|| invalid("missing legacy unit"))?;
            let payer = org.parent().unwrap_or(&u.organization).as_str().to_owned();
            let home = self.market_center_at(&u.recruiting_place).ok_or_else(|| invalid("missing military home market"))?;
            let oldest = day - i64::from(u.condition.arrears_days) + 1;
            let row = missing.entry((id.clone(),payer,format!("cohort:producers:{home}:0"))).or_insert((0,oldest));
            row.0 = row.0.checked_add(i128::from(old)).ok_or_else(||invalid("military arrears overflow"))?;
            row.1 = row.1.min(oldest);
        }
        for ((id,payer,worker),(amount,oldest)) in missing {
            let c = &mut self.armies.units.get_mut(&id).ok_or_else(||invalid("missing military payroll unit"))?.condition;
            let row = c.payees.entry(payer).or_default().entry(worker).or_default();
            row.overdue_since = Some(row.overdue_since.map_or(oldest.max(1),|d| d.min(oldest.max(1))));
            row.overdue = row.overdue.checked_add(amount).ok_or_else(||invalid("military arrears overflow"))?;
            c.arrears_centimes = c.arrears_centimes.checked_add(amount).ok_or_else(||invalid("military arrears overflow"))?;
            c.arrears_days = c.arrears_days.max((day - oldest + 1).clamp(1,i64::from(u16::MAX)) as u16);
            c.last_payroll_day = Some(day);
            c.legacy_unpaid = 0;
        }
        Ok(())
    }

    /// Accrue actual roster-days (never extrapolate month-end strength backward).
    /// Only pay on the debtor's civil calendar date. Each unpaid counterparty
    /// has one balance, including a named volunteer; no row is keyed by date.
    pub(in crate::formal_bootstrap) fn record_volunteer_watch(
        &mut self, day: i64, voluntary: impl Fn(&StrategicArmy) -> bool,
    ) -> io::Result<()> {
        let minute = day.checked_mul(MINUTES_PER_DAY).filter(|&m| (1..=MAX_AMOUNT).contains(&m))
            .ok_or_else(||invalid("invalid military payroll day"))?;
        let (_,_,dom) = crate::calendar::date_at_day(day - 1); // the day that just closed
        let mut strength = BTreeMap::<&str,u64>::new();
        for (pool,target,n) in self.service.strategic_assignments() {
            if let ServiceTarget::Strategic(id) = target {
                if self.armies.units.get(id).is_some_and(|u| u.pool == pool) {
                    let count = strength.entry(id).or_default();
                    *count = count.checked_add(n).ok_or_else(||invalid("volunteer count overflow"))?;
                }
            }
        }
        // One named volunteer per formation. Losing a cabinet post does
        // not discharge a soldier or transfer their wages to the new player.
        let mut named = BTreeMap::new();
        for person in self.service.duties.keys() {
            if !self.personal_signature_available(person) { continue; }
            let Some(ServiceTarget::Strategic(id)) = self.service.named_target(person) else { continue };
            if named.insert(id, person).is_some() { return Err(invalid("duplicate named army assignment")); }
        }
        let mut earned = Vec::new();
        let mut homes = BTreeMap::<&str,String>::new();
        for (id,u) in &self.armies.units {
            if u.condition.last_payroll_day.is_some_and(|last| last >= day) { continue; }
            let active = u.strength.checked_add(u.condition.wounded).ok_or_else(||invalid("volunteer count overflow"))?;
            if active == 0 { continue; }
            let personal = named.get(id).copied();
            let members = if voluntary(u) {
                strength.get(id.as_str()).copied().unwrap_or(0).min(active - u64::from(personal.is_some()))
            } else { 0 };
            if members == 0 && personal.is_none() { continue; }
            let org = self.military_organization(&u.organization).ok_or_else(||invalid("missing military employer"))?;
            // A loss of field command does not cancel a lawful pay obligation.
            // Prior watches stay with their original debtor in condition.payees.
            let employer = org.parent().filter(|p| self.political_successor(p.as_str()).is_none()
                && org.affiliation().is_some_and(|a|
                a.obligations.appropriation)).unwrap_or(&u.organization).as_str();
            if let Some(parent) = org.parent() {
                if parent.as_str() != u.government { return Err(invalid("military payer differs from command")); }
            }
            if members > 0 {
                if !homes.contains_key(u.recruiting_place.as_str()) {
                    let center = self.market_center_at(&u.recruiting_place).ok_or_else(||invalid("missing military home market"))?;
                    homes.insert(&u.recruiting_place, format!("cohort:producers:{center}:0"));
                }
                earned.push((id.clone(),employer.to_owned(),homes[u.recruiting_place.as_str()].clone(),Job::watch_centimes(members)?));
            }
            if let Some(person) = personal {
                if self.work.booking(person).is_some() { return Err(invalid("soldier has civilian shift")); }
                earned.push((id.clone(),employer.to_owned(),person.clone(),Job::watch_centimes(1)?));
            }
        }
        for (id,payer,worker,amount) in earned {
            let s = self.armies.units.get_mut(&id).unwrap().condition.payees.entry(payer)
                .or_default().entry(worker).or_default();
            s.earned = s.earned.checked_add(i128::from(amount)).ok_or_else(||invalid("military wage accrual overflow"))?;
        }
        let mut due = Vec::new();
        let mut totals = BTreeMap::<String,i128>::new();
        for (id,u) in &mut self.armies.units {
            let c = &mut u.condition;
            if c.payees.is_empty() || c.last_payroll_day.is_some_and(|last|last >= day) { continue; }
            c.last_payroll_day = Some(day);
            for (payer,shares) in &mut c.payees {
                if Self::payday(payer) != dom { continue; }
                for (worker,s) in shares {
                    if s.overdue == 0 { s.overdue_since = Some(day); }
                    s.overdue = s.overdue.checked_add(s.earned).ok_or_else(||invalid("military wage accrual overflow"))?;
                    c.arrears_centimes = c.arrears_centimes.checked_add(s.earned).ok_or_else(||invalid("military arrears overflow"))?;
                    s.earned = 0;
                    let amt = totals.entry(payer.clone()).or_default();
                    *amt = amt.checked_add(s.overdue).ok_or_else(||invalid("military wage bill overflow"))?;
                    due.push((id.clone(),payer.clone(),worker.clone(),s.overdue));
                }
            }
            if c.arrears_centimes > 0 { c.arrears_days = c.arrears_days.saturating_add(1); }
        }
        if due.is_empty() { return Ok(()); }
        let senior: BTreeMap<String,u64> = self.wages.unpaid_by_account().into_iter()
            .map(|(account,n)|(account.to_owned(),n)).collect();
        for (payer,amount) in totals {
            if self.armies.units.contains_key(&payer) {
                self.military_account(&OrgId::military_unit(&payer))?;
            } else {
                let account = self.ledger.treasury_account(&payer)?;
                let other = senior.get(&account).copied().unwrap_or(0);
                let bill = amount.saturating_add(i128::from(other)).min(i128::from(MAX_AMOUNT)) as i64;
                self.finance_shortfall(&payer,bill,minute,"military-pay",false)?;
            }
        }
        for (id,payer,worker,due) in due {
            let from = self.ledger.default_account(&payer).ok_or_else(||invalid("missing military wage payer"))?;
            let to = self.ledger.default_account(&worker).ok_or_else(||invalid("missing military wage recipient"))?;
            let reserved = i128::from(senior.get(from.account_id).copied().unwrap_or(0));
            let paid = due.min((i128::from(from.available)-reserved).max(0)).min(i128::from(MAX_AMOUNT-to.cash)) as i64;
            if paid == 0 { continue; }
            let (from,to) = (from.account_id.to_owned(),to.account_id.to_owned());
            self.ledger.transfer(&format!("army-payroll:{day}:{}:{id}:{}:{payer}:{worker}",id.len(),payer.len()),
                &from,&to,paid,minute,"wage",&id)?;
            let c = &mut self.armies.units.get_mut(&id).unwrap().condition;
            c.arrears_centimes -= i128::from(paid);
            let shares = c.payees.get_mut(&payer).unwrap();
            let s = shares.get_mut(&worker).unwrap();
            s.overdue -= i128::from(paid);
            if s.overdue == 0 { shares.remove(&worker); }
            if shares.is_empty() { c.payees.remove(&payer); }
            if c.arrears_centimes == 0 { c.arrears_days = 0; }
        }
        Ok(())
    }

    /// No raw debt amount becomes discontent: only actual maturity dates and
    /// the already-settled casualty fraction feed the soldiers' faction.
    pub(in crate::formal_bootstrap) fn post_military_mood(&mut self, _day: i64) -> io::Result<()> {
        let mut petitioning = BTreeSet::new();
        let mut stop = Vec::new();
        for id in self.armies.units.keys().cloned().collect::<Vec<_>>() {
            let army = &self.armies.units[&id];
            if army.strength == 0 && army.condition.wounded == 0 {
                continue;
            }
            let org = army.organization.clone();
            let row = self.org_registry.live(&org)?;
            let parent = row.parent().cloned();
            let arrears = i64::from(army.condition.arrears_days);
            let current = row.factions()[SOLDIERS].discontent.get();
            if current == 0 && arrears == 0 && row.demand(SOLDIERS).is_none() { continue; }
            let mood = if arrears > 0 {
                current.saturating_add(arrears.min(10) as u8).min(100)
            } else {
                current.saturating_sub(1)
            };
            let request = row.demand(SOLDIERS);
            let book = &mut self.org_registry;
            book.set_discontent(&org, SOLDIERS, Percent::new(mood)?)?;
            if request.is_none_or(|d| d.kind == DemandKind::Treatment) && mood > 50 {
                let progress = book.advance(
                    &org,
                    SOLDIERS,
                    DemandKind::Treatment,
                    Percent::new(mood - 50)?,
                )?;
                if progress.progress.get() == 100 {
                    stop.push(id.clone());
                    if mood == 100 {
                        if let Some(parent) = parent {
                            petitioning.insert(parent.as_str().to_owned());
                        }
                    }
                }
            } else if arrears == 0 && request.is_some_and(|d| d.kind == DemandKind::Treatment) {
                book.resolve(&org, SOLDIERS)?;
            }
        }
        for id in stop {
            if self.military_refuses_orders(&id) {
                self.armies.units.get_mut(&id).unwrap().destination = None;
                self.armies.pending.retain(|a| a != &id);
            }
        }
        for government in petitioning {
            self.review_military_showdown(&government)?;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn military_refuses_orders(&self, unit: &str) -> bool {
        let Some(army) = self.armies.units.get(unit) else {
            return true;
        };
        self.military_organization(&army.organization)
            .is_none_or(|row| {
                row.commanded_by().is_none()
                    || !row.affiliation().is_some_and(|a| a.obligations.military_service)
                    || row.efficiency_bp() == 0
                    || (row.efficiency_bp() < 10_000
                        && row.demand(SOLDIERS).is_some_and(|d| {
                            d.kind == DemandKind::Treatment && d.progress.get() == 100
                        }))
            })
    }

    fn review_military_showdown(&mut self, government: &str) -> io::Result<()> {
        if self.political_successor(government).is_some() { return Ok(()); }
        let gov = self.military_parent_id(government)?;
        let row = self.org_registry.live(&gov)?;
        if row.efficiency_bp() == 0 || row.ruling_faction() == SOLDIERS
            || row
                .demand(SOLDIERS)
                .is_some_and(|d| d.kind != DemandKind::Power)
        {
            return Ok(());
        }
        if self.org_registry
            .advance(&gov, SOLDIERS, DemandKind::Power, Percent::new(10)?)?
            .progress
            .get()
            < 100
        {
            return Ok(());
        }
        let mut children = vec![];
        for (id, army) in self.armies() {
            let row = self.org_registry
                .live(&army.organization)?;
            let Some(link) = row.affiliation() else { continue; };
            if row.parent() != Some(&gov) {
                continue;
            }
            if self.armies.engaged(id) || self.army_unavailable_for_land(id) {
                return Ok(());
            }
            children.push((
                army.organization.clone(),
                row.factions()[SOLDIERS].discontent.get(),
                link.control.get(),
            ));
        }
        let sides: Vec<_> = children
            .iter()
            .map(|(child, mood, control)| Alignment {
                child,
                legitimacy: 50 - *control as i8,
                ideology: *mood as i8 - 50,
                economic_leverage: if *mood == 100 { 1 } else { 0 },
            })
            .collect();
        let divided = sides.iter().any(|a| a.side() == Side::Incumbent)
            && sides.iter().any(|a| a.side() == Side::Challenger);
        let successor = if divided {
            use crate::formal_bootstrap::organization_registration::TerritorialChange;
            // A political branch must have an actual registered predecessor.
            // Do not conjure a rebel country, or flip a province just to get an ID.
            let registered =
                self.territorial_events().iter().rev().find_map(|record| {
                    match &record.order.change {
                        TerritorialChange::Secede { from, founded, .. }
                            if !record.rejected
                                && from == government
                                && self.political_successor(&founded.id).is_none()
                                && self.org_registry
                                    .get(&OrgId::military_unit(&founded.id))
                                    .is_err() =>
                        {
                            Some(founded.id.clone())
                        }
                        _ => None,
                    }
                });
            if registered.is_none() {
                return Ok(());
            }
            registered
        } else {
            None
        };
        self.resolve_military_showdown(government, SOLDIERS, &sides, successor.as_deref())?;
        Ok(())
    }

    /// A military split can activate a previously registered political branch.
    /// Its founding date orders the lineage, not the unit's change of command.
    pub(in crate::formal_bootstrap) fn military_lineage_matches(&self, id: &str, recipient: &str) -> bool {
        use crate::formal_bootstrap::organization_registration::TerritorialChange;
        let Some(army) = self.armies().get(id) else { return false; };
        if army.government == recipient { return true; }
        let Some(org) = self.military_organization(&army.organization) else { return false; };
        let Some(parent) = org.parent().or_else(|| org.former_military_parent()) else { return false; };
        if parent.as_str() != army.government { return false; }
        let mut branch = parent.as_str();
        for event in self.territorial_events().iter().rev() {
            let TerritorialChange::Secede { from, founded, .. } = &event.order.change else { continue; };
            if event.rejected || founded.id != branch { continue; }
            if !self.political_organization(branch).is_some_and(|row|
                row.predecessor.as_deref() == Some(from.as_str()) && row.founded_minute == event.minute)
            {
                return false;
            }
            if from == recipient { return true; }
            branch = from;
        }
        false
    }

    /// A foreign concession names both the unit and its sponsor. An involuntary
    /// change of allegiance ends that grant, leaving the host's reserve intact.
    pub(in crate::formal_bootstrap) fn release_departed_garrison_leases(&mut self, former: &str) {
        if self.military_reserve_uses().next().is_none() { return; }
        let expired: Vec<_> = self.administration().concessions()
            .filter(|(_, lease)| lease.foreign == former && self.military_organization(&lease.branch)
                .and_then(|unit| unit.parent()).is_none_or(|parent| parent.as_str() != former))
            .map(|(_, lease)| lease.reserve.clone()).collect();
        for reserve in expired {
            crate::administrative::AdminStateTable::release_concession(&mut self.administrative_state, &reserve);
        }
    }

    /// Settle the actual government depot. No aggregate stock is duplicated
    /// on the children; their carried stores and service identities move intact.
    pub(in crate::formal_bootstrap) fn resolve_military_showdown(
        &mut self,
        government: &str,
        slot: usize,
        alignments: &[Alignment<'_>],
        breakaway: Option<&str>,
    ) -> io::Result<Showdown> {
        if self.political_successor(government).is_some() {
            return Err(invalid("retired military government"));
        }
        let gov = self.military_parent_id(government)?;
        for side in alignments {
            let child = side.child.as_str();
            if !self.armies.units.contains_key(child)
                || self.armies.engaged(child)
                || self.army_unavailable_for_land(child)
            {
                return Err(invalid("unavailable military command"));
            }
        }
        let available = self
            .armies
            .depots
            .get(government)
            .cloned()
            .unwrap_or_default();
        let shell = if let Some(id) = breakaway {
            let branch = self
                .political_organization(id)
                .filter(|row| row.predecessor.as_deref() == Some(government))
                .ok_or_else(|| invalid("missing registered breakaway"))?;
            if self.political_successor(id).is_some()
                || available.iter().any(|(good, amount)| {
                    *amount
                        > MAX_AMOUNT
                            - self
                                .armies
                                .depots
                                .get(id)
                                .and_then(|depot| depot.get(good))
                                .copied()
                                .unwrap_or(0)
                })
            {
                return Err(invalid(
                    "breakaway capacity exceeded or command already merged",
                ));
            }
            Some(command_organization(
                OrgId::military_unit(&branch.identity.id),
                Kind::CentralGovernment,
            )?)
        } else {
            None
        };
        let mut remaining = available;
        let mut roll = self.clock.snapshot().total_minutes as u64;
        for b in government.bytes() {
            roll = roll.wrapping_mul(31).wrapping_add(u64::from(b));
        }
        // Military alignments decide the field command. A civil office or
        // company has no military vote and retains its existing civil mandate.
        let mut complete: Vec<_> = alignments.iter().map(|a| Alignment {
            child: a.child, legitimacy: a.legitimacy, ideology: a.ideology,
            economic_leverage: a.economic_leverage,
        }).collect();
        let civil: Vec<_> = self.org_registry.iter().filter(|o|
            o.kind() != Kind::MilitaryUnit && o.parent() == Some(&gov))
            .map(|o| o.id().clone()).collect();
        complete.extend(civil.iter().map(|child| Alignment {
            child, legitimacy: -1, ideology: 0, economic_leverage: 0,
        }));
        let mut result = self.org_registry.showdown(
            &gov,
            slot,
            &complete,
            &mut remaining,
            shell,
            || {
                roll = roll.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                Percent::new(((roll >> 32) % 101) as u8).unwrap()
            },
        )?;
        for id in civil { result.allegiance.remove(id.as_str()); }
        for side in alignments {
            self.org_registry.withdraw_superior_office(side.child, self.clock.current_day());
        }
        if let Outcome::CivilWar { breakaway } = &result.outcome {
            if !remaining.is_empty() {
                self.armies.depots.insert(government.to_owned(), remaining);
            }
            for (good, quantity) in &result.seceded {
                *self
                    .armies
                    .depots
                    .entry(breakaway.as_str().to_owned())
                    .or_default()
                    .entry(good.clone())
                    .or_default() += *quantity;
            }
            for (id, side) in &result.allegiance {
                if *side == Side::Challenger {
                    let unit = self.armies.units.get_mut(id).unwrap();
                    unit.leave_post();
                    unit.ordnance.pattern_issue.sections=Default::default();
                    unit.government = breakaway.as_str().to_owned();
                    unit.destination = None;
                }
            }
        }
        for (id, side) in &result.allegiance {
            if *side == Side::Detached {
                self.armies.units.get_mut(id).unwrap().destination = None;
            }
        }
        self.release_departed_garrison_leases(government);
        self.armies.pending.retain(|id| {
            !result
                .allegiance
                .get(id)
                .is_some_and(|side| *side != Side::Incumbent)
        });
        Ok(result)
    }
}

#[cfg(test)]
#[path = "organization_finance_tests.rs"]
mod tests;

#[test]
fn affiliation_secession_ends_orders_without_moving_soldiers_or_stores() {
    use crate::org_core::AffiliationAction;
    let bootstrap = crate::formal_bootstrap::army::tests::opening();
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    let owner = "organization:gov_british_isles_1900";
    let id = "army:seceding_guards";
    world.recruit_army(id, owner, "place:london", 100, 25).unwrap();
    world.refresh_administrative_markets();
    let unit = world.armies()[id].organization.clone();
    let cash = world.ledger.cash_conservation();
    let equipment = world.armies()[id].ordnance.equipment_milli.clone();
    assert!(world.check_affiliation_decision(id, owner, AffiliationAction::Secede).is_err());
    world.org_registry.set_parent_control(&unit, Percent::new(25).unwrap()).unwrap();
    assert_eq!(world.org_registry.live(&unit).unwrap().parent().unwrap().as_str(), owner);
    assert!(world.army_supplied_by_home(&world.armies()[id]));
    assert!(!world.can_order_army_march(owner, id));
    assert!(world.mobilize_army(owner, id).is_err());
    assert!(world.disband_army(owner, id).is_err());
    world.apply_affiliation_decision(id, owner, AffiliationAction::Secede).unwrap();
    assert!(!world.army_supplied_by_home(&world.armies()[id]));
    assert!(world.check_affiliation_decision(owner, id, AffiliationAction::Establish).is_err());
    let saved = serde_json::from_value(world.snapshot()).unwrap();
    let restored = bootstrap.restore_native(saved).unwrap();
    assert!(restored.org_registry.live(&unit).unwrap().parent().is_none());
    assert_eq!(restored.armies()[id].strength, 100);
    assert_eq!(restored.armies()[id].ordnance.equipment_milli, equipment);
    assert_eq!(restored.ledger.cash_conservation(), cash);
}
