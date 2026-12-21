//! Payroll, garrison tax and the military command tree share the formal ledgers.
//! No separate soldiers, wages or inventory are created by this adapter.
use super::*;
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_work::Job,
    org_core::{military_fund, Alignment, DemandKind, Outcome, Owner, Payment, Showdown, Side},
};

const SOLDIERS: usize = 1;

impl ArmyBook {
    /// The tactical event is not replayed by native restore. Store its effect
    /// on the faction while the loss itself is committed, before offering it
    /// to the short-lived map notification buffer.
    pub(super) fn react_to_losses(&mut self, loss: &TacticalLoss) {
        let Some(faction) = self
            .military_organizations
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
        self.military_organizations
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
        self.armies
            .military_organizations
            .validate_military_rows()?;
        for army in self.armies.units.values() {
            let row = self
                .military_organization(&army.organization)
                .ok_or_else(|| invalid("unregistered army organization"))?;
            if row
                .parent()
                .is_some_and(|parent| parent.as_str() != army.government)
                || army.condition.last_payroll_day.is_some_and(|day| day > self.clock.current_day())
                || self
                    .ledger
                    .default_account(&military_fund(&army.organization))
                    .is_some_and(|fund| {
                        fund.account_id != format!("account:{}", military_fund(&army.organization))
                    })
            {
                return Err(invalid(
                    "military affiliation or fund differs from its registry",
                ));
            }
        }
        Ok(())
    }

    fn military_account(&mut self, unit: &OrgId) -> io::Result<String> {
        let owner = military_fund(unit);
        let account = format!("account:{owner}");
        match self.ledger.default_account(&owner) {
            None => self.ledger.open_firm(&owner, &account, 0)?,
            Some(balance) if balance.account_id != account => {
                return Err(invalid("military fund mismatch"))
            }
            Some(_) => (),
        }
        Ok(account)
    }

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
            let row = self
                .armies
                .military_organizations
                .live(&army.organization)?;
            if row
                .parent()
                .is_some_and(|parent| parent.as_str() == government)
                && row.charter().openness.get() >= 50
            {
                garrisons
                    .entry(district)
                    .or_default()
                    .push((army.organization.clone(), army.strength));
            }
        }
        let slice = amount / controlled.len().max(1) as i64;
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
                    self.armies.military_organizations.remit(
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

    /// Named volunteers keep their personal contract; anonymous household
    /// payroll is a bounded unit liability, not a second per-day claim history.
    pub(in crate::formal_bootstrap) fn record_volunteer_watch(
        &mut self,
        day: i64,
        voluntary: impl Fn(&StrategicArmy) -> bool,
        player_eligible: bool,
    ) -> io::Result<()> {
        let minute = day.checked_mul(MINUTES_PER_DAY)
            .filter(|&minute| (1..=MAX_AMOUNT).contains(&minute))
            .ok_or_else(|| invalid("invalid military payroll day"))?;
        let mut shifts = Vec::new();
        let mut rollups = Vec::new();
        let mut detached = Vec::new();
        let mut treasuries = BTreeSet::new();
        for (id, army) in self.armies() {
            let target = ServiceTarget::Strategic(id.clone());
            let player_assigned = self.service.named_target(&self.player) == Some(&target);
            let active = army
                .strength
                .checked_add(army.condition.wounded)
                .ok_or_else(|| invalid("volunteer count overflow"))?;
            if active == 0 && army.condition.unpaid_wages_centimes == 0 {
                continue;
            }
            let Some(row) = self.military_organization(&army.organization) else {
                return Err(invalid("payroll for unregistered military unit"));
            };
            let employer = if let Some(parent) = row.parent() {
                if parent.as_str() != army.government {
                    return Err(invalid("military payer differs from command"));
                }
                treasuries.insert(army.government.clone());
                army.government.clone()
            } else {
                detached.push(army.organization.clone());
                military_fund(&army.organization)
            };
            if active > 0 && player_assigned && player_eligible && self.player_alive() {
                if self.work.booking(&self.player).is_some() {
                    return Err(invalid("soldier has civilian shift"));
                }
                shifts.push((
                    self.player.clone(),
                    Job::volunteer(id, &employer, &army.recruiting_place, 1)?,
                ));
            }
            if army.condition.last_payroll_day.is_some_and(|last| last >= day) {
                continue;
            }
            let members = if active > 0 && voluntary(army) {
                self.service.assigned_cohorts(&army.pool, &target)
                    .map(|(_, n)| n).sum::<u64>()
                    .min(active.saturating_sub(u64::from(player_assigned && player_eligible)))
            } else {
                0
            };
            let today = if members > 0 {
                let job = Job::volunteer(id, &employer, &army.recruiting_place, members)?;
                job.hours * job.wage_per_hour
            } else {
                0
            };
            let due = army.condition.unpaid_wages_centimes.checked_add(today)
                .filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("military payroll balance overflow"))?;
            if due == 0 { continue; }
            let center = self.market_center_at(&army.recruiting_place)
                .ok_or_else(|| invalid("missing military home market"))?;
            let receiver = format!("cohort:producers:{center}:0");
            let account = self.ledger.default_account(&receiver)
                .ok_or_else(|| invalid("missing military household wallet"))?.account_id.to_owned();
            rollups.push((id.clone(), employer, row.parent().is_some(), account, due));
        }
        for parent in treasuries {
            self.ledger.treasury_account(&parent)?;
        }
        for id in detached {
            self.military_account(&id)?;
        }
        for (worker, job) in shifts {
            self.wages.record_shift(&worker, &job, day, &self.ledger)?;
        }
        for (id, employer, government, receiver, due) in rollups {
            let account = self.ledger.default_account(&employer)
                .ok_or_else(|| invalid("missing military wage payer"))?.account_id.to_owned();
            // Existing named and legacy claims retain first call on liquidity
            // at the original WageClaims close later in this same step.
            let legacy = self.wages.unpaid_for(&account).min(MAX_AMOUNT as u64) as i64;
            if government {
                self.finance_shortfall(&employer, due.saturating_add(legacy).min(MAX_AMOUNT),
                    minute, "military-pay", false)?;
            }
            let available = self.ledger.default_account(&employer)
                .ok_or_else(|| invalid("missing military wage payer"))?.available;
            let paid = due.min(available.saturating_sub(legacy).max(0));
            if paid > 0 {
                self.ledger.transfer(&format!("army-payroll:{day}:{id}"),
                    &account, &receiver, paid, minute, "wage", &id)?;
            }
            let condition = &mut self.armies.units.get_mut(&id).unwrap().condition;
            condition.last_payroll_day = Some(day);
            condition.unpaid_wages_centimes = due - paid;
            condition.arrears_days = if paid == due { 0 } else {
                condition.arrears_days.saturating_add(1)
            };
        }
        Ok(())
    }

    /// No raw debt amount becomes discontent: only actual maturity dates and
    /// the already-settled casualty fraction feed the soldiers' faction.
    pub(in crate::formal_bootstrap) fn post_military_mood(&mut self, day: i64) -> io::Result<()> {
        let mut petitioning = BTreeSet::new();
        let mut stop = Vec::new();
        for id in self.armies.units.keys().cloned().collect::<Vec<_>>() {
            let army = &self.armies.units[&id];
            if army.strength == 0 && army.condition.wounded == 0 {
                continue;
            }
            let org = army.organization.clone();
            let row = self.armies.military_organizations.live(&org)?;
            let parent = row.parent().cloned();
            let employer = parent
                .as_ref()
                .map(|p| p.as_str().to_owned())
                .unwrap_or_else(|| military_fund(&org));
            let home = self.market_center_at(&army.recruiting_place);
            let anonymous = home.and_then(|center| {
                self.wages.oldest_volunteer_arrears(
                    &format!("cohort:producers:{center}:0"),
                    &employer,
                    &id,
                )
            });
            let named = self
                .wages
                .oldest_volunteer_arrears(&self.player, &employer, &id);
            let arrears = anonymous
                .into_iter()
                .chain(named)
                .min()
                .map_or(0, |due| (day - due + 1).max(0))
                .max(i64::from(army.condition.arrears_days));
            let current = row.factions()[SOLDIERS].discontent.get();
            let mood = if arrears > 0 {
                current.saturating_add(arrears.min(10) as u8).min(100)
            } else {
                current.saturating_sub(1)
            };
            let request = row.demand(SOLDIERS);
            let book = &mut self.armies.military_organizations;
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
                row.parent().is_none()
                    || row.efficiency_bp() == 0
                    || (row.efficiency_bp() < 10_000
                        && row.demand(SOLDIERS).is_some_and(|d| {
                            d.kind == DemandKind::Treatment && d.progress.get() == 100
                        }))
            })
    }

    fn review_military_showdown(&mut self, government: &str) -> io::Result<()> {
        let gov = self.military_parent_id(government)?;
        let row = self.armies.military_organizations.live(&gov)?;
        if row.ruling_faction() == SOLDIERS
            || row
                .demand(SOLDIERS)
                .is_some_and(|d| d.kind != DemandKind::Power)
        {
            return Ok(());
        }
        if self
            .armies
            .military_organizations
            .advance(&gov, SOLDIERS, DemandKind::Power, Percent::new(10)?)?
            .progress
            .get()
            < 100
        {
            return Ok(());
        }
        let mut children = vec![];
        for (id, army) in self.armies() {
            let row = self
                .armies
                .military_organizations
                .live(&army.organization)?;
            let Owner::Parent { org, control } = row.owner() else {
                continue;
            };
            if org != &gov {
                continue;
            }
            if self.armies.engaged(id) || self.army_unavailable_for_land(id) {
                return Ok(());
            }
            children.push((
                army.organization.clone(),
                row.factions()[SOLDIERS].discontent.get(),
                control.get(),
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
                                && self
                                    .armies
                                    .military_organizations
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

    /// Settle the actual government depot. No aggregate stock is duplicated
    /// on the children; their carried stores and service identities move intact.
    pub(in crate::formal_bootstrap) fn resolve_military_showdown(
        &mut self,
        government: &str,
        slot: usize,
        alignments: &[Alignment<'_>],
        breakaway: Option<&str>,
    ) -> io::Result<Showdown> {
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
        let result = self.armies.military_organizations.showdown(
            &gov,
            slot,
            alignments,
            &mut remaining,
            shell,
            || {
                roll = roll.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                Percent::new(((roll >> 32) % 101) as u8).unwrap()
            },
        )?;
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
