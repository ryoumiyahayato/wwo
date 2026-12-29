//! Ownership and estate custody. Historical acquisitions remain immutable facts.
use super::{private_credit::*, invalid, InitialWorld, MINUTES_PER_DAY};
use super::super::character_actions::{ActionOutcome, CharacterAction};
use crate::formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT};
use std::{collections::{BTreeMap, BTreeSet}, io};

/// The anonymous founding pool competes for its own part of the surplus.
/// It has neither an officer's account nor a vote held by that officer.
fn residual_weights(shares: &BTreeMap<String, u16>, case: &BankruptcyCase) -> io::Result<BTreeMap<String, u64>> {
    let pool;
    let original = if shares.is_empty() {
        pool = BTreeMap::from([(String::new(), 10_000u16)]);
        &pool
    } else {
        if shares.contains_key("") || shares.values().any(|n| *n == 0)
            || shares.values().map(|n| u64::from(*n)).sum::<u64>() != 10_000 {
            return Err(invalid("estate equity does not sum to full ownership"));
        }
        shares
    };
    match &case.par_subscriptions {
        Some((base, units)) if !units.is_empty() && !units.contains_key("") =>
            InitialWorld::merge_share_classes(original, *base, units)
                .ok_or_else(|| invalid("invalid liquidation subscription balances")),
        Some(_) => Err(invalid("missing liquidation subscriber")),
        None => Ok(original.iter().map(|(k, n)| (k.clone(), u64::from(*n))).collect()),
    }
}

impl InitialWorld {
    fn historical_estate_equity(&self, borrower: &str) -> io::Result<BTreeMap<String, u16>> {
        if let Some(equity) = self.enterprises.equity.get(borrower) {
            return Ok(equity.shares.clone());
        }
        // Old liquidation slots removed the live register. Recover rights from
        // completed, paid share transfers; a manager alone is never an owner.
        let mut records: Vec<_> = self.character_actions.records.values()
            .filter(|r| r.outcome == ActionOutcome::Succeeded)
            .collect();
        records.sort_by_key(|r| (r.completed_minute, r.id));
        let mut shares = BTreeMap::new();
        for record in records {
            let CharacterAction::Invest { offer } = record.order else { continue; };
            let offer = self.character_actions.offers.get(&offer)
                .ok_or_else(|| invalid("estate equity references an unknown offer"))?;
            if offer.organization != borrower { continue; }
            if shares.is_empty() { shares.insert(offer.seller.clone(), 10_000u16); }
            let at = record.completed_minute.ok_or_else(|| invalid("undated completed share transfer"))?;
            self.estates.vest_holders(&mut shares, at - 1)?;
            if !shares.contains_key(&offer.seller) { self.estates.vest_holders(&mut shares, at)?; }
            let seller = shares.get_mut(&offer.seller)
                .ok_or_else(|| invalid("estate equity seller has no shares"))?;
            *seller = seller.checked_sub(offer.shares_bps)
                .ok_or_else(|| invalid("estate equity transfer exceeds ownership"))?;
            let investor = shares.entry(offer.investor.clone()).or_default();
            *investor = investor.checked_add(offer.shares_bps)
                .ok_or_else(|| invalid("estate equity exceeds ownership bounds"))?;
            shares.retain(|_, n| *n > 0);
        }
        self.estates.vest_holders(&mut shares, self.clock.snapshot().total_minutes)?;
        // An unissued branch can have a registered corporate title. Neither
        // construction payments nor an administrative mandate confer shares.
        // Never reopen a legacy escrow or replace a recorded sale.
        if shares.is_empty() && self.private_credit().liquidation_revision == 1 {
            let branch_owner = || -> Option<String> {
                let case = self.private_credit().cases.get(borrower)?;
                let site = self.private_credit().sites.get(borrower)?;
                if case.legacy_resolved_day.is_some() || case.unclaimed_equity != 0
                    || case.equity_snapshot.as_ref().is_some_and(BTreeMap::is_empty)
                    || case.equity_snapshot.is_none() && (case.opened_day != self.clock.current_day()
                        || site.status != EnterpriseStatus::Administration || case.equity_returned != 0)
                    || self.auctions().last_sale(&site.firm).is_some()
                    || self.organization(borrower)?.firm.as_deref()? != site.firm
                { return None; }
                let owner = self.enterprises.construction.sponsor(borrower)?;
                if case.resolved_day.is_some() {
                    // A completed liquidation or site purchase extinguishes live
                    // title. Only verify a beneficiary already named at filing.
                    if !site.original_equity_extinguished || case.equity_snapshot.is_none() { return None; }
                } else {
                    let row = self.org_registry.reporting_row(borrower)?;
                    if case.acquirer.is_some() || site.original_equity_extinguished
                        || self.proprietor(row).as_deref() != Some(owner)
                        || row.parent().is_some_and(|p| p.as_str() != owner)
                    { return None; }
                }
                let company = self.organization(owner)?;
                let firm = company.firm.as_deref()?;
                (firm != site.firm && self.ledger.equity_account(firm)?.account_id == company.account.as_deref()?)
                    .then(|| firm.to_owned())
            };
            if let Some(owner) = branch_owner() { shares.insert(owner, 10_000); }
        }
        Ok(shares)
    }

    pub(super) fn capture_estate_equity(&mut self) -> io::Result<()> {
        let pending: Vec<_> = self.finance.private_credit.cases.iter()
            .filter(|(_, c)| c.equity_snapshot.is_none()).map(|(id, _)| id.clone()).collect();
        for id in pending {
            let shares = self.historical_estate_equity(&id)?;
            let par = self.recorded_par_register(&id);
            let case = self.finance.private_credit.cases.get_mut(&id).unwrap();
            case.equity_snapshot = Some(shares);
            case.par_subscriptions = par;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn begin_enterprise_liquidation(&mut self, borrower: &str) -> io::Result<()> {
        self.capture_estate_equity()?;
        let credit = &mut self.finance.private_credit;
        let site = credit.sites.get_mut(borrower).ok_or_else(|| invalid("unknown liquidation site"))?;
        if site.status == EnterpriseStatus::Liquidating { return Ok(()); }
        if site.status != EnterpriseStatus::Administration || !credit.cases.contains_key(borrower) {
            return Err(invalid("liquidation requires an administered estate"));
        }
        site.status = EnterpriseStatus::Liquidating;
        site.daily_capacity = 0;
        site.retained_workers_bp = 0;
        site.employed = 0;
        site.staffed_positions = 0;
        // The live register is frozen by status, and removed only after the waterfall.
        self.enterprises.stopped.insert(site.firm.clone());
        let case = credit.cases.get_mut(borrower).unwrap();
        case.workers_released = case.workers_at_filing;
        Ok(())
    }

    pub(super) fn cascade_insolvent_assets(&mut self) -> io::Result<()> {
        self.finance.private_credit.rebuild_operator_assets();
        let estates: Vec<_> = self.finance.private_credit.cases.iter()
            .filter(|(id, c)| c.acquirer.is_none() && self.finance.private_credit.sites.get(*id)
                .is_some_and(|s| matches!(s.status, EnterpriseStatus::Administration | EnterpriseStatus::Liquidating | EnterpriseStatus::Closed)))
            .map(|(id, _)| id.clone()).collect();
        for estate in estates {
            let mut pending = vec![estate.clone()];
            let mut seen = BTreeSet::from([estate.clone()]);
            let mut assets = Vec::new();
            while let Some(operator) = pending.pop() {
                for asset in self.finance.private_credit.operator_assets.get(&operator).into_iter().flatten() {
                    if asset == &operator || !seen.insert(asset.clone()) { continue; }
                    let site = &self.finance.private_credit.sites[asset];
                    if site.status == EnterpriseStatus::Acquired {
                        assets.push((asset.clone(), site.staffed_positions));
                        pending.push(asset.clone());
                    }
                }
            }
            if assets.is_empty() { continue; }
            let released: i128 = assets.iter().map(|(_, n)| i128::from(*n)).sum();
            let case = &self.finance.private_credit.cases[&estate];
            if released < 0 || [case.workers_at_filing, case.workers_released, case.controlled_workers_released]
                .iter().any(|n| *n < 0 || !(0..=1_000_000_000).contains(&(i128::from(*n) + released))) {
                return Err(invalid("controlled estate workforce exceeds bounds"));
            }
            let released = released as i64;
            let credit = &mut self.finance.private_credit;
            let case = credit.cases.get_mut(&estate).unwrap();
            case.workers_at_filing += released;
            case.workers_released += released;
            case.controlled_workers_released += released;
            if credit.sites[&estate].status == EnterpriseStatus::Closed {
                case.legacy_resolved_day = case.resolved_day.take();
                credit.sites.get_mut(&estate).unwrap().status = EnterpriseStatus::Liquidating;
            }
            for (asset, _) in assets {
                case.controlled_sites.insert(asset.clone());
                let site = credit.sites.get_mut(&asset).unwrap();
                site.liquidation_estate = Some(estate.clone());
                site.status = EnterpriseStatus::Liquidating;
                site.daily_capacity = 0;
                site.retained_workers_bp = 0;
                site.employed = 0;
                site.staffed_positions = 0;
                self.enterprises.stopped.insert(site.firm.clone());
            }
        }
        Ok(())
    }

    pub(super) fn restore_private_credit_resolution(&mut self) -> io::Result<()> {
        let revision = self.finance.private_credit.liquidation_revision;
        if revision > 1 { return Err(invalid("unsupported private liquidation revision")); }
        self.finance.private_credit.rebuild_operator_assets();
        if revision == 0 {
            self.capture_estate_equity()?;
            // Old code closed input-free plants without disposing their equipment.
            // Reopen the real asset recovery, retaining the old closure date; do
            // not invent an auction receipt or silently mark equipment as sold.
            let recover: Vec<_> = self.finance.private_credit.sites.iter()
                .filter(|(id, s)| s.status == EnterpriseStatus::Closed
                    && self.finance.private_credit.cases.get(*id).is_some_and(|c| c.acquirer.is_none())
                    && s.equipment_disposals.values().map(|r| i128::from(r.quantity_milli)).sum::<i128>() < i128::from(s.peak_capacity) * 1000)
                .map(|(id, _)| id.clone()).collect();
            for id in recover {
                let credit = &mut self.finance.private_credit;
                let case = credit.cases.get_mut(&id).unwrap();
                case.legacy_resolved_day = case.resolved_day.take();
                credit.sites.get_mut(&id).unwrap().status = EnterpriseStatus::Liquidating;
            }
            self.cascade_insolvent_assets()?;
            self.finance.private_credit.liquidation_revision = 1;
        }
        Ok(())
    }

    pub(super) fn validate_credit_resolution(&self) -> io::Result<()> {
        let credit = &self.finance.private_credit;
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        let mut index = BTreeMap::<String, BTreeSet<String>>::new();
        for (id, site) in &credit.sites {
            index.entry(site.operator.clone()).or_default().insert(id.clone());
            if site.status == EnterpriseStatus::Acquired && credit.active_operator(&site.operator).is_none() {
                return Err(invalid("acquired asset has an insolvent or cyclic operator"));
            }
            if let Some(estate) = &site.liquidation_estate {
                let case = credit.cases.get(estate).ok_or_else(|| invalid("controlled asset has no estate"))?;
                if estate == id || !case.controlled_sites.contains(id)
                    || !matches!(site.status, EnterpriseStatus::Liquidating | EnterpriseStatus::Closed)
                    || !site.original_equity_extinguished
                    || credit.cases.get(id).and_then(|c| c.acquirer.as_ref()) != Some(&site.operator)
                    || case.resolved_day.is_some() && site.status != EnterpriseStatus::Closed {
                    return Err(invalid("controlled asset custody differs from its estate"));
                }
                let mut owner = site.operator.as_str();
                let mut seen = BTreeSet::from([id.as_str()]);
                while owner != estate {
                    if !seen.insert(owner) { return Err(invalid("cyclic estate ownership")); }
                    owner = &credit.sites.get(owner).ok_or_else(|| invalid("unknown intermediate asset owner"))?.operator;
                }
            }
            let quantity = i128::from(site.peak_capacity) * 1000;
            let mut disposed = 0i128;
            let mut book = 0i128;
            let plant = self.funded_site_base(&site.firm).ok_or_else(|| invalid("unknown financed facility"))?;
            let market = &self.macro_economy.markets()[&plant.polity].id;
            for (&sold_day, record) in &site.equipment_disposals {
                let estate = site.liquidation_estate.as_deref().unwrap_or(id);
                let case = credit.cases.get(estate).ok_or_else(|| invalid("equipment disposal has no estate"))?;
                if !matches!(site.status, EnterpriseStatus::Liquidating | EnterpriseStatus::Closed)
                    || !(case.opened_day..=day).contains(&sold_day) || record.minute / MINUTES_PER_DAY != sold_day
                    || !(0..=minute).contains(&record.minute) || record.estate != estate
                    || !(1..=MAX_AMOUNT).contains(&record.quantity_milli)
                    || !(1..=MAX_AMOUNT).contains(&record.unit_price)
                    || !(0..=MAX_AMOUNT).contains(&record.book_value)
                    || !(0..=MAX_AMOUNT).contains(&record.proceeds) || quantity <= 0 {
                    return Err(invalid("invalid installed equipment disposal"));
                }
                disposed += i128::from(record.quantity_milli);
                book += i128::from(record.book_value);
                if disposed > quantity || book != i128::from(site.equipment_value) * disposed / quantity
                    || i128::from(record.proceeds) != i128::from(record.quantity_milli) * i128::from(record.unit_price) * 7 / 10_000 {
                    return Err(invalid("equipment quantity, carrying value or proceeds do not reconcile"));
                }
                let payment = credit.flows.get(&format!("private_credit:equipment:{id}:{sold_day}"));
                if record.proceeds == 0 {
                    if payment.is_some() { return Err(invalid("zero-value equipment disposal has a cash receipt")); }
                } else {
                    let recipient = self.ledger.default_account(&credit.sites[estate].firm)
                        .ok_or_else(|| invalid("equipment estate account missing"))?;
                    if payment.is_none_or(|f| f.reference != estate || f.kind != "asset_trade"
                        || f.from != format!("account:market_receipts:{market}") || f.to != recipient.account_id
                        || f.amount != record.proceeds || f.minute != record.minute) {
                        return Err(invalid("equipment disposal lacks its funded sale"));
                    }
                }
            }
            if site.status == EnterpriseStatus::Closed {
                if disposed != quantity || book != i128::from(site.equipment_value)
                    || plant.inputs.keys().any(|g| self.enterprises.opening_balance(&plant, g)
                        + site.prepaid_materials_milli.get(g).copied().unwrap_or(0)
                        != site.disposed_materials_milli.get(g).copied().unwrap_or(0)) {
                    return Err(invalid("closed estate still holds undisposed plant assets"));
                }
            }
        }
        if credit.liquidation_revision != 1 || index != credit.operator_assets {
            return Err(invalid("private liquidation revision or ownership index differs"));
        }
        for (id, case) in &credit.cases {
            // An acquired site can later be liquidated by its new operator.
            // Its original case remains settled throughout that second sale.
            let site = &credit.sites[id];
            let resolved = matches!(site.status, EnterpriseStatus::Closed | EnterpriseStatus::Acquired)
                || site.liquidation_estate.is_some();
            let finalized = resolved || case.legacy_resolved_day.is_some() || self.auctions().active.contains_key(id);
            if case.resolved_day.is_some() != resolved
                || case.acquirer.is_some() != (site.status == EnterpriseStatus::Acquired || site.liquidation_estate.is_some())
                || credit.loans.values().filter(|loan| loan.order.borrower == *id && !self.auctions().archived_loan(&loan.order.id)).any(|loan|
                    finalized && !loan.closed
                    || loan.written_off > 0 && (!finalized || !loan.closed)
                    || (case.equity_returned > 0 || case.unclaimed_equity > 0)
                        && (loan.remaining_principal > 0 || loan.written_off > 0 || loan.accrued_interest > loan.paid_interest)) {
                return Err(invalid("estate closure, creditor claims or equity priority disagree"));
            }
            let shares = case.equity_snapshot.as_ref().ok_or_else(|| invalid("missing liquidation equity snapshot"))?;
            // Keep the filing's payees immutable. Compare only after bringing
            // their economic rights forward through subsequent successions.
            let mut current = shares.clone();
            self.estates.vest_holders(&mut current, self.clock.snapshot().total_minutes)?;
            if current != self.historical_estate_equity(id)? || case.par_subscriptions != self.recorded_par_register(id)
                || case.par_subscriptions.as_ref().is_some_and(|(base, units)|
                    *base == 0 || residual_weights(shares, case).is_err()
                    || units.keys().any(|owner| self.ledger.equity_account(owner).is_none()))
                || !shares.is_empty() && (shares.values().map(|n| u32::from(*n)).sum::<u32>() != 10_000
                    || shares.values().any(|n| *n == 0) || shares.keys().any(|p| self.ledger.equity_account(p).is_none()))
                || [case.equity_returned, case.unclaimed_equity].iter().any(|n| !(0..=MAX_AMOUNT).contains(n))
                || !(0..=case.workers_at_filing).contains(&case.controlled_workers_released)
                || case.legacy_resolved_day.is_some_and(|d| d < case.opened_day || d > day || case.acquirer.is_some())
                || case.controlled_sites.iter().any(|asset| credit.sites.get(asset)
                    .is_none_or(|s| s.liquidation_estate.as_deref() != Some(id))) {
                return Err(invalid("invalid estate beneficiaries or controlled property"));
            }
            let from = self.ledger.default_account(&credit.sites[id].firm).unwrap().account_id;
            let escrow_owner = format!("firm:estate_equity:{id}");
            let escrow = format!("account:estate_equity:{id}");
            let recipients: BTreeSet<_> = shares.keys()
                .chain(case.par_subscriptions.iter().flat_map(|(_, entries)| entries.keys()))
                .map(|p| self.ledger.equity_account(p).unwrap().account_id).collect();
            let mut named = 0i128;
            let mut unclaimed = 0i128;
            for flow in credit.flows.values().filter(|f| f.kind == "estate_equity_return" && f.reference == *id && f.minute / MINUTES_PER_DAY >= case.opened_day) {
                if case.acquirer.is_some() || flow.from != from {
                    return Err(invalid("equity return is not funded by its liquidation estate"));
                }
                if shares.is_empty() && flow.to == escrow { unclaimed += i128::from(flow.amount); }
                else if recipients.contains(flow.to.as_str()) { named += i128::from(flow.amount); }
                else { return Err(invalid("estate payment does not belong to an original shareholder")); }
            }
            if named != i128::from(case.equity_returned) || unclaimed != i128::from(case.unclaimed_equity)
                || case.unclaimed_equity > 0 && self.ledger.default_account(&escrow_owner)
                    .is_none_or(|a| a.account_id != escrow || a.cash != case.unclaimed_equity) {
                return Err(invalid("estate equity differs from shareholder receipts"));
            }
        }
        Ok(())
    }
}

impl PrivateCredit {
    /// Ownership weights allocate the entire residual, unlike capped debt claims.
    pub(crate) fn return_estate_equity(&mut self, ledger: &mut Ledger, borrower: &str, day: i64) -> io::Result<()> {
        let case = &self.cases[borrower];
        if case.acquirer.is_some() { return Ok(()); }
        let balance = ledger.default_account(&self.sites[borrower].firm).ok_or_else(|| invalid("estate account missing"))?;
        let amount = balance.available;
        if amount == 0 { return Ok(()); }
        if self.loans.values().any(|l| l.order.borrower == borrower && (!l.closed || l.last_accrual_day >= case.opened_day)
            && (l.remaining_principal > 0 || l.written_off > 0 || l.accrued_interest > l.paid_interest)) {
            return Ok(());
        }
        if self.retrofit_loans().any(|kit| kit.borrower == borrower && kit.estate_day == Some(case.opened_day)
            && (kit.written_off() > 0 || kit.due(day).1 > 0)) { return Ok(()); }
        let from = balance.account_id.to_owned();
        let shares = case.equity_snapshot.as_ref().ok_or_else(|| invalid("estate has no ownership snapshot"))?;
        let sequence = case.equity_returned.checked_add(case.unclaimed_equity)
            .ok_or_else(|| invalid("estate equity distribution exceeds bounds"))?;
        if amount > MAX_AMOUNT - sequence { return Err(invalid("estate equity distribution exceeds bounds")); }
        let weights = residual_weights(shares, case)?;
        let total = weights.values().map(|n| i128::from(*n)).sum::<i128>();
        let mut allocations = Vec::with_capacity(weights.len());
        let mut assigned = 0;
        let escrow = format!("account:estate_equity:{borrower}");
        for (owner, weight) in &weights {
            let account = if owner.is_empty() {
                escrow.clone()
            } else {
                ledger.equity_account(owner).ok_or_else(|| invalid("estate shareholder has no account"))?.account_id.to_owned()
            };
            let value = i128::from(amount) * i128::from(*weight);
            let base = (value / total) as i64;
            assigned += base;
            allocations.push((owner, account, base, value % total));
        }
        allocations.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(b.0)));
        for row in allocations.iter_mut().take((amount - assigned) as usize) { row.2 += 1; }
        let unclaimed = allocations.iter().find(|r| r.0.is_empty()).map_or(0, |r| r.2);
        if unclaimed > 0 {
            let owner = format!("firm:estate_equity:{borrower}");
            if ledger.default_account(&owner).is_none() { ledger.open_firm(&owner, &escrow, 0)?; }
        }
        let payments = allocations.into_iter().filter(|r| r.2 > 0).map(|r| (r.1, r.2));
        let minute = ledger.last_minute().max(day * MINUTES_PER_DAY);
        let opened=case.opened_day;
        let flows: Vec<_> = payments.into_iter().map(|(to, amount)| Cashflow {
            id: format!("private_credit:estate_equity:{borrower}:{opened}:{sequence}:{to}"),
            from: from.clone(), to, amount, minute, kind: "estate_equity_return".into(), reference: borrower.into(),
            external_order: false,
        }).collect();
        let legs: Vec<_> = flows.iter().map(|f| PaymentLeg { id: &f.id, from: &f.from, to: &f.to,
            amount: f.amount, kind: &f.kind, reference: &f.reference }).collect();
        ledger.batch_payment(&format!("estate_equity:{borrower}:{opened}:{sequence}"), &legs, minute, &BTreeMap::new())?;
        for flow in flows { self.flows.insert(flow.id.clone(), flow); }
        let case = self.cases.get_mut(borrower).unwrap();
        case.unclaimed_equity += unclaimed;
        case.equity_returned += amount - unclaimed;
        Ok(())
    }
}
