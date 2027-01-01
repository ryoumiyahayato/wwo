//! Background producer payroll. This book attributes cleared receipts without
//! withdrawing from the collector twice or making a claim household cash.
use crate::{formal_ledger::Ledger, formal_save::invalid};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

pub(super) const GROUPS: usize = 5;
pub(super) type Shares = [i64; GROUPS];

mod snapshot_wire;
mod finality;
mod industry;
pub(crate) use industry::{IndustryAttendance, IndustryWorker};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WorkKind {
    Farm, Mine, Workshop, Factory, OperatingIncome, LegacyIncome,
}

#[cfg(feature = "cycle-observer")]
impl super::LocalMarket {
    pub(crate) fn cycle_payroll(&self, minute: i64) -> serde_json::Value {
        // A payment can settle an older shift. Keep that component separate.
        // Firm advances never enter the market remittance queue.
        #[derive(Default, Serialize)]
        struct Totals {
            hours: f64,
            due: i64,
            paid: i64,
            paid_arrears: i64,
            unpaid_today: i64,
        }
        let b = &self.background_wages;
        let since = minute - 1440;
        let mut totals = BTreeMap::<WorkKind, Totals>::new();
        let mut factories = BTreeMap::<&str, Totals>::new();
        for (_, rows) in b.accruals.range((since + 1)..=minute) {
            for row in rows {
                let accrue = |t: &mut Totals| {
                    t.hours += row.worked_hours;
                    t.due += row.payable.iter().sum::<i64>();
                    t.unpaid_today += row.unpaid.iter().sum::<i64>();
                };
                accrue(totals.entry(row.source.kind).or_default());
                if row.source.kind == WorkKind::Factory {
                    accrue(factories.entry(&row.source.operation).or_default());
                }
            }
        }
        let mut unattributed = 0;
        for p in b.remittances.iter().filter(|p| since < p.minute && p.minute <= minute) {
            for a in &p.allocations {
                let amount = a.amount.iter().sum::<i64>();
                let Some(row) = b.claim(a.work_minute, a.row) else {
                    unattributed += amount;
                    continue;
                };
                let remit = |t: &mut Totals| {
                    t.paid += amount;
                    if a.work_minute <= since { t.paid_arrears += amount; }
                };
                remit(totals.entry(row.source.kind).or_default());
                if row.source.kind == WorkKind::Factory {
                    remit(factories.entry(&row.source.operation).or_default());
                }
            }
        }
        let private: Vec<_> = b.private_payments.values()
            .filter(|p| since < p.minute && p.minute <= minute).collect();
        serde_json::json!({"by_kind": totals, "factories": factories,
            "private": private, "unattributed_payments": unattributed})
    }
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Source {
    pub(super) kind: WorkKind,
    pub(super) operation: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Shift {
    pub(super) hours: f64,
    pub(super) payroll: f64,
    pub(super) crop_payroll: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Accrual {
    // Old dense rows use their vector position. Compacted siblings retain their
    // original slot, shared by both the payment receipt and the arrears queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slot: Option<usize>,
    #[serde(default, with = "snapshot_wire::shares", skip_serializing_if = "snapshot_wire::is_zero")]
    carried_paid: Shares,
    source: Source,
    worked_hours: f64,
    #[serde(with = "snapshot_wire::shares")]
    payable: Shares,
    #[serde(default, with = "snapshot_wire::shares", skip_serializing_if = "snapshot_wire::is_zero")]
    unpaid: Shares,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Window { Producer, Retail }

impl Window {
    fn prefix(self) -> &'static str {
        match self { Self::Producer => "producer-payout", Self::Retail => "retail-income" }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PrivatePayment {
    minute: i64,
    firm_account: String,
    site: String,
    paid: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Allocation {
    work_minute: i64,
    row: usize,
    #[serde(with = "snapshot_wire::shares")]
    amount: Shares,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Remittance {
    minute: i64,
    window: Window,
    #[serde(with = "snapshot_wire::shares")]
    amount: Shares,
    allocations: Vec<Allocation>,
}

/// Scope is one local market. The unique recipient is the actual class
/// wallet (market center + class); the actual payer is the sales collector.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BackgroundWages {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    named: BTreeMap<i64,BTreeMap<String,industry::Record>>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    portion_opening:industry::Remainders,
    #[serde(skip)]
    portions:industry::Remainders,
    accruals: BTreeMap<i64, Vec<Accrual>>,
    remittances: Vec<Remittance>,
    #[serde(default, with = "snapshot_wire::payments", skip_serializing_if = "BTreeMap::is_empty")]
    private_payments: BTreeMap<String, PrivatePayment>,
    /// Integer accounting must not manufacture a cent from sub-cent accruals.
    fractional: Vec<(Source, [f64; GROUPS])>,
    #[serde(default, skip_serializing_if = "finality::Opening::is_empty")]
    opening: finality::Opening,
    #[serde(skip)]
    outstanding: [BTreeSet<(bool, i64, usize)>; GROUPS],
}

fn row(source: Source, hours: f64, amounts: Shares) -> Accrual {
    Accrual { slot: None, carried_paid: [0; GROUPS], source, worked_hours: hours, payable: amounts, unpaid: amounts }
}

impl super::LocalMarket {
    /// Read the closed books. Remittances can settle earlier work, and the
    /// named portions are already included in the market payments.
    pub(crate) fn factory_payroll_at(&self, minute: i64, site: &str) -> serde_json::Value {
        let book = &self.background_wages;
        let (paid, named, arrears) = book.factory_remittance(minute, site);
        let claims: Vec<_> = book.accruals.get(&minute).into_iter().flatten()
            .filter(|r| r.source.kind == WorkKind::Factory && r.source.operation == site)
            .map(|r| serde_json::json!({
                "hours": r.worked_hours, "payable": r.payable, "unpaid": r.unpaid,
            })).collect();
        let direct: Vec<_> = book.private_payments.values()
            .filter(|p| p.minute == minute && p.site == site).collect();
        serde_json::json!({
            "claims": claims, "market_paid": paid, "named_in_market_paid": named,
            "unpaid_all_dates": arrears, "direct_payments": direct,
            "closing_fraction": book.factory_fraction(site),
        })
    }
}

impl BackgroundWages {
    // Two views of the same settled household entries. Industrial pay is
    // included in income, not added to it. Do not count claims or transfers.
    pub(super) fn settled_household_earnings(&self,now:i64)->Option<(i128,i128)>{
        let since=now-crate::formal_ledger::WINDOW;
        if since<0 || self.opening.through.is_some_and(|cut|cut>since){return None;}
        let (mut industrial,mut total)=(0_i128,0_i128);
        let mut later=BTreeMap::new();
        for p in self.remittances.iter().rev().take_while(|p|p.minute>since){
            if p.minute>now{return None;}
            for a in &p.allocations {
                let kind=self.claim(a.work_minute,a.row)?.source.kind;
                if kind==WorkKind::LegacyIncome {return None;}
                let amount=self.anonymous_allocation(a,&mut later,None).map(i128::from).into_iter().sum::<i128>();
                total+=amount;
                if matches!(kind,WorkKind::Mine|WorkKind::Workshop|WorkKind::Factory){industrial+=amount;}
            }
        }
        let mut named=BTreeMap::new();
        for p in self.private_payments.values().filter(|p|p.minute>since){
            if p.minute>now{return None;}
            let amount=i128::from(self.private_cohort(p,&mut named));
            total+=amount;
            industrial+=amount;
        }
        (industrial>0 && industrial<=total).then_some((industrial,total))
    }

    pub(super) fn factory_fraction(&self, site: &str) -> [f64; GROUPS] {
        self.fractional.iter().find(|(s, _)| s.kind == WorkKind::Factory && s.operation == site)
            .map_or([0.; GROUPS], |(_, amounts)| *amounts)
    }

    /// Only market remittances posted at this boundary. A direct firm
    /// advance or a mixed-source cent is never attributed to this site.
    pub(super) fn factory_remittance(&self, minute: i64, site: &str) -> (Shares, Shares, Shares) {
        let mut paid = [0; GROUPS];
        let mut named = [0; GROUPS];
        let mut later = BTreeMap::new();
        for payment in self.remittances.iter().rev().take_while(|p| p.minute == minute) {
            for a in &payment.allocations {
                let Some(row) = self.claim(a.work_minute, a.row) else { continue };
                if row.source.kind != WorkKind::Factory || row.source.operation != site { continue; }
                let cohort = self.anonymous_allocation(a, &mut later, None);
                for c in 0..GROUPS {
                    paid[c] += a.amount[c];
                    named[c] += a.amount[c] - cohort[c];
                }
            }
        }
        let unpaid = std::array::from_fn(|c| self.outstanding[c].iter()
            .filter_map(|&(_, when, index)| self.claim(when, index))
            .filter(|row| row.source.kind == WorkKind::Factory && row.source.operation == site)
            .map(|row| row.unpaid[c]).sum());
        (paid, named, unpaid)
    }

    /// Settled cents per worked hour in the recent observed farm/industry
    /// books. Income draws, proposed job offers and unpaid claims are not wages.
    pub(super) fn paid_class_work_since(&self, since: i64) -> [i128; GROUPS] {
        let mut cents = [0; GROUPS];
        let mut later=BTreeMap::new();
        for p in self.remittances.iter().rev().take_while(|p| p.minute > since) {
            for a in &p.allocations {
                if self.claim(a.work_minute, a.row)
                    .is_some_and(|w| matches!(w.source.kind, WorkKind::Farm | WorkKind::Mine | WorkKind::Workshop | WorkKind::Factory)) {
                    for (sum, n) in cents.iter_mut().zip(self.anonymous_allocation(a,&mut later,None)) { *sum += i128::from(n); }
                }
            }
        }
        cents
    }

    pub(super) fn factory_payroll_since(&self, since: i64, starts: &BTreeMap<String,i64>) -> super::FactoryPayroll {
        let mut sites=super::FactoryPayroll::new();
        let mut later=BTreeMap::new();
        for p in self.remittances.iter().rev().take_while(|p| p.minute > since) {
            for a in &p.allocations {
                let Some(row) = self.claim(a.work_minute, a.row) else {continue};
                if row.source.kind != WorkKind::Factory || starts.get(&row.source.operation).is_none_or(|t| a.work_minute <= *t) {continue;}
                let (sums,people)=sites.entry(row.source.operation.clone()).or_default();
                for (sum, paid) in sums.iter_mut().zip(self.anonymous_allocation(a,&mut later,Some(people))) { *sum+=i128::from(paid); }
            }
        }
        for p in self.private_payments.values().filter(|p|p.minute>since && starts.get(&p.site).is_some_and(|t|p.minute>*t)) {
            let (sums,people)=sites.entry(p.site.clone()).or_default();
            sums[0]+=i128::from(self.private_cohort(p,people));
        }
        sites
    }

    pub(super) fn sector_sample(&self, minute: i64) -> [(i128, f64); 2] {
        let since = minute - 7 * crate::formal_clock::MINUTES_PER_DAY;
        let sector = |kind| match kind {
            WorkKind::Farm => Some(0),
            WorkKind::Mine | WorkKind::Workshop | WorkKind::Factory => Some(1),
            _ => None,
        };
        let mut hours = [0_f64; 2];
        let mut cents = [0_i128; 2];
        for (_, row) in self.accruals.range((since + 1)..=minute) {
            for work in row {
                if let Some(i) = sector(work.source.kind) { hours[i] += work.worked_hours; }
            }
        }
        for p in self.remittances.iter().rev().take_while(|p| p.minute > since) {
            for a in p.allocations.iter().filter(|a| a.work_minute > since) {
                if let Some(i) = self.claim(a.work_minute, a.row)
                    .and_then(|work| sector(work.source.kind))
                {
                    cents[i] += a.amount.iter().map(|&n| i128::from(n)).sum::<i128>();
                }
            }
        }
        if !self.named.is_empty() {
            let (worked,paid)=self.named_sector(since,minute);
            hours[1]=(hours[1]-worked).max(0.);
            cents[1]-=paid;
        }
        std::array::from_fn(|i| (cents[i], hours[i]))
    }

    pub(super) fn paid_sector_work(&self, minute: i64) -> [(Option<i64>, u64); 2] {
        self.sector_sample(minute).map(|(paid,hours)| {
            let worked = hours.ceil() as u64;
            if worked == 0 || paid <= 0 { return (None, 0); }
            let rate = (paid / i128::from(worked)).min(i128::from(i64::MAX)) as i64;
            ((rate > 0).then_some(rate), worked)
        })
    }

    /// An eight-hour industrial shift valued only at cleared receipts for these
    /// worksites. Unpaid hours count in the denominator. A market mining wage
    /// can be located only when the catchment has one source of that mineral.
    pub(super) fn paid_industrial_shift(&self, minute: i64, sites: &BTreeSet<String>,
        minerals: &BTreeSet<String>) -> Option<i64> {
        let since = minute - 7 * crate::formal_clock::MINUTES_PER_DAY;
        let matches = |s: &Source| match s.kind {
            WorkKind::Factory => sites.contains(&s.operation),
            WorkKind::Mine => minerals.contains(s.operation.strip_prefix("direct:").unwrap_or(&s.operation)),
            _ => false,
        };
        let mut hours = 0_f64;
        let mut cents = 0_i128;
        let mut counted = BTreeSet::new();
        for (&when, rows) in self.accruals.range((since + 1)..=minute) {
            for row in rows.iter().filter(|r| matches(&r.source)) {
                hours += row.worked_hours;
                // A private hiring premium is a distinct cleared wage transfer.
                if row.source.kind == WorkKind::Factory && counted.insert((when, row.source.operation.as_str())) {
                    let key = format!("private-wage:{}:{when}", row.source.operation);
                    if let Some(receipt) = self.private_payments.get(&key) {
                        cents += i128::from(receipt.paid);
                    }
                }
            }
        }
        if hours <= 0. { return None; }
        for r in self.remittances.iter().rev().take_while(|r| r.minute > since) {
            for a in r.allocations.iter().filter(|a| a.work_minute > since) {
                if self.claim(a.work_minute, a.row)
                    .is_some_and(|work| matches(&work.source)) {
                    cents += a.amount.into_iter().map(i128::from).sum::<i128>();
                }
            }
        }
        // Hours are physical fractional hours; costs and comparisons remain cents.
        Some((cents * 8 / (hours.ceil() as i128).max(1)).min(i128::from(i64::MAX)) as i64)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.portions.is_empty() && self.portion_opening.is_empty() && self.named.is_empty()
            && self.accruals.is_empty() && self.remittances.is_empty() && self.private_payments.is_empty()
            && self.fractional.is_empty() && self.opening.is_empty()
    }

    pub(super) fn accrue(&mut self, minute: i64, source: Source, hours: f64,
                         amounts: [f64; GROUPS]) -> io::Result<()> {
        if minute < 0 || self.opening.through.is_some_and(|cut| minute <= cut) || !hours.is_finite() || hours < 0.
            || amounts.iter().any(|x| !x.is_finite() || *x < 0. || *x >= i64::MAX as f64)
        {
            return Err(invalid("invalid background producer accrual"));
        }
        if hours == 0. && amounts.iter().all(|x| *x == 0.) { return Ok(()); }
        let position = self.fractional.binary_search_by(|(key, _)| key.cmp(&source));
        let mut carry = position.map(|i| self.fractional[i].1).unwrap_or_default();
        let mut payable = [0; GROUPS];
        for i in 0..GROUPS {
            let total = amounts[i] + carry[i];
            payable[i] = total.floor() as i64;
            carry[i] = total - payable[i] as f64;
        }
        match position {
            Ok(i) if carry == [0.; GROUPS] => { self.fractional.remove(i); }
            Ok(i) => self.fractional[i].1 = carry,
            Err(i) if carry != [0.; GROUPS] => self.fractional.insert(i, (source.clone(), carry)),
            Err(_) => {}
        }
        if hours > 0. || payable.iter().any(|x| *x > 0) {
            if !self.named.is_empty() {
                self.bind_shift(minute,&source,self.accruals.get(&minute).map_or(0,Vec::len),hours,amounts,payable)?;
            }
            let rows = self.accruals.entry(minute).or_default();
            let index = rows.len();
            let income = non_wage(source.kind);
            rows.push(row(source, hours, payable));
            for (i, &amount) in payable.iter().enumerate() {
                if amount > 0 { self.outstanding[i].insert((income, minute, index)); }
            }
        }
        Ok(())
    }

    // The occupational review moves a proportional share of unpaid income.
    // Leave every cleared cent and its receipt in the original wallet.
    pub(super) fn move_claims(&mut self, minute: i64, from: usize, to: usize,
        moved: u64, population: u64) -> io::Result<()> {
        let ratio = moved as f64 / population as f64;
        let mut carries = Vec::new();
        for (source, carry) in &mut self.fractional {
            let transfer = carry[from] * ratio;
            if transfer > 0. {
                carry[from] -= transfer;
                let mut amounts = [0.; GROUPS];
                amounts[to] = transfer;
                carries.push((source.clone(), amounts));
            }
        }
        self.fractional.retain(|(_, carry)| *carry != [0.; GROUPS]);
        // Sum the numerators for each source before splitting a cent. Ten
        // transfers of 50/500 cent must credit one whole cent, not 0.999...
        let denominator = i128::from(population);
        let mut splits = BTreeMap::<Source, (i128, Option<(bool, i64, usize)>)>::new();
        for key @ (_, work, index) in std::mem::take(&mut self.outstanding[from]) {
            let claim = self.claim_mut(work, index).expect("indexed outstanding wage");
            let (remainder, last) = splits.entry(claim.source.clone()).or_default();
            let numerator = i128::from(claim.unpaid[from]) * i128::from(moved) + *remainder;
            let whole = (numerator / denominator) as i64;
            *remainder = numerator % denominator;
            claim.payable[from] -= whole;
            claim.unpaid[from] -= whole;
            claim.payable[to] += whole;
            claim.unpaid[to] += whole;
            if claim.unpaid[from] > 0 {
                self.outstanding[from].insert(key);
                *last = Some(key);
            }
            if whole > 0 { self.outstanding[to].insert(key); }
        }
        for (source, amounts) in carries {
            self.accrue(minute, source, 0., amounts)?;
        }
        for (source, (remainder, last)) in splits {
            if remainder == 0 { continue; }
            let key @ (_, work, index) = last.ok_or_else(|| invalid("missing partial wage claim"))?;
            // A named shift's last cent cannot be turned back into a new
            // shift's fractional carry. Only whole cents change classes.
            if !self.named.is_empty() && self.claim(work,index).is_some_and(|r|self.record(work,index,r).is_some()) {continue;}
            let claim = self.claim_mut(work, index).expect("indexed outstanding wage");
            claim.payable[from] -= 1;
            claim.unpaid[from] -= 1;
            if claim.unpaid[from] == 0 { self.outstanding[from].remove(&key); }
            let mut amounts = [0.; GROUPS];
            amounts[from] = (denominator - remainder) as f64 / population as f64;
            amounts[to] = remainder as f64 / population as f64;
            self.accrue(minute, source, 0., amounts)?;
        }
        Ok(())
    }

    /// Record only cents already posted in a producer-incomes ledger batch.
    /// Wages receive priority over residual draws. Legacy WWOB slots do not
    /// carry a work source; their preexisting balances remain unclassified.
    pub(super) fn settle(&mut self, minute: i64, window: Window, actual: Shares) -> io::Result<()> {
        if self.opening.through.is_some_and(|cut| minute <= cut) || actual.iter().any(|x| *x < 0) || self.remittances.last().is_some_and(|r|
            (minute, window) <= (r.minute, r.window))
        { return Err(invalid("invalid or repeated background remittance")); }
        if actual == [0; GROUPS] { return Ok(()); }
        let mut left = actual;
        let mut allocations = BTreeMap::<(i64, usize), Shares>::new();
        for (i, remaining) in left.iter_mut().enumerate() {
            while *remaining > 0 {
                let Some(&(income, work, index)) = self.outstanding[i].first() else { break; };
                if work > minute { return Err(invalid("background wage paid before work")); }
                let claim = self.claim_mut(work, index).expect("indexed outstanding wage");
                let paid = claim.unpaid[i].min(*remaining);
                claim.unpaid[i] -= paid;
                *remaining -= paid;
                allocations.entry((work, index)).or_default()[i] = paid;
                if claim.unpaid[i] == 0 { self.outstanding[i].remove(&(income, work, index)); }
            }
        }
        if left != [0; GROUPS] {
            // Cross-source rounding does not become any source's wage.
            // Retire the fractions funded by this mixed credit so they
            // cannot become newly payable cents on the next shift.
            for (i, cents) in left.iter().enumerate() {
                let mut remainder = *cents as f64;
                for (_, fraction) in &mut self.fractional {
                    if remainder == 0. { break; }
                    let retired = remainder.min(fraction[i]);
                    fraction[i] -= retired;
                    remainder -= retired;
                }
            }
            self.fractional.retain(|(_, fraction)| *fraction != [0.; GROUPS]);
            // Pre-upgrade and mixed cents cannot be attributed to a source.
            let rows = self.accruals.entry(minute).or_default();
            let index = rows.len();
            let mut earned = row(Source { kind: WorkKind::LegacyIncome, operation: "legacy_or_rounding".into() }, 0., left);
            earned.unpaid = [0; GROUPS];
            rows.push(earned);
            allocations.insert((minute, index), left);
        }
        let allocations = allocations.into_iter().map(|((work_minute, row), amount)| {
            Allocation { work_minute, row, amount }
        }).collect();
        self.remittances.push(Remittance { minute, window, amount: actual, allocations });
        Ok(())
    }

    pub(super) fn accept_posted(&mut self, ledger: &Ledger, center: &str, minute: i64,
        window: Window, posted: Shares,
    ) -> io::Result<Shares> {
        let split=self.preview_split(posted)?;
        industry::check_split(ledger,center,minute,window,posted,&split)?;
        self.settle(minute, window, posted)?;
        if !split.recipients.is_empty() {self.note_last_payment(minute);}
        Ok(split.deducted)
    }

    pub(super) fn accept_private_payment(&mut self, ledger: &Ledger, center: &str,
        minute: i64, firm_account: &str, site: &str, paid: i64,
    ) -> io::Result<()> {
        let id = format!("private-wage:{site}:{minute}");
        if self.opening.through.is_some_and(|cut| minute <= cut) || paid <= 0
            || !self.check_private(ledger,center,minute,firm_account,site,paid)
            || self.private_payments.contains_key(&id)
        { return Err(invalid("invalid or repeated private factory wage")); }
        self.record_private(minute,site,paid)?;
        // These receipts only feed the rolling seven-day factory wage quote.
        self.private_payments.retain(|_, r| r.minute > minute - crate::formal_ledger::WINDOW);
        self.private_payments.insert(id, PrivatePayment {
            minute, firm_account: firm_account.into(), site: site.into(), paid,
        });
        Ok(())
    }

    pub(super) fn restore(&mut self, ledger: &Ledger, center: &str, now: i64) -> io::Result<()> {
        self.validate()?;
        let cutoff = now - crate::formal_ledger::WINDOW;
        self.restore_named(ledger,center,now,cutoff)?;
        for payment in &self.remittances {
            if payment.minute > now { return Err(invalid("future background wage payment")); }
            if self.named.is_empty() && payment.minute > cutoff {
                check_remittance(ledger, center, payment.minute, payment.window, payment.amount)?;
            }
        }
        for row in self.private_payments.values() {
            if row.minute > now || (row.minute > cutoff && !self.check_private(
                ledger,center,row.minute,&row.firm_account,&row.site,row.paid))
            { return Err(invalid("private factory wage lacks native ledger receipt")); }
        }
        if self.accruals.last_key_value().is_some_and(|(&minute, _)| minute > now) {
            return Err(invalid("future background wage claim"));
        }
        if self.opening.through.is_some_and(|cut| cut > cutoff) { return Err(invalid("future payroll opening")); }
        // Preserve an already-finalized snapshot exactly on an intraday reload.
        // Only pre-opening (legacy) payroll needs migration during restore.
        if self.opening.through.is_none() { self.compact(now)?; }
        self.rebuild_outstanding();
        Ok(())
    }

    fn rebuild_outstanding(&mut self) {
        self.outstanding = Default::default();
        for (&minute, rows) in &self.accruals {
            for (index, claim) in rows.iter().enumerate() {
                for (i, &amount) in claim.unpaid.iter().enumerate() {
                    if amount > 0 { self.outstanding[i].insert((non_wage(claim.source.kind), minute, claim.slot.unwrap_or(index))); }
                }
            }
        }
    }

    pub(super) fn validate(&self) -> io::Result<()> {
        for (id, row) in &self.private_payments {
            if row.minute < 0 || row.paid <= 0 || row.site.is_empty() || row.firm_account.is_empty()
                || *id != format!("private-wage:{}:{}", row.site, row.minute)
            { return Err(invalid("invalid private factory wage record")); }
        }
        let mut balances = BTreeMap::new();
        self.validate_opening()?;
        for (&minute, accruals) in &self.accruals {
            for (index, earned) in accruals.iter().enumerate() {
                if minute < 0 || earned.source.operation.is_empty()
                    || !earned.worked_hours.is_finite() || earned.worked_hours < 0.
                    || (0..GROUPS).any(|i| !(0..=earned.payable[i]).contains(&earned.unpaid[i]))
                { return Err(invalid("invalid background wage claim")); }
                let id = earned.slot.unwrap_or(index);
                if earned.slot.is_some_and(|_| self.opening.through.is_none_or(|cut| minute > cut))
                    || index > 0 && id <= accruals[index-1].slot.unwrap_or(index-1)
                    || (0..GROUPS).any(|i| !(0..=earned.payable[i] - earned.unpaid[i]).contains(&earned.carried_paid[i]))
                { return Err(invalid("invalid payroll carry or slot")); }
                balances.insert((minute, id), std::array::from_fn::<_, GROUPS, _>(|i| earned.payable[i]-earned.carried_paid[i]));
            }
        }
        if self.fractional.windows(2).any(|x| x[0].0 >= x[1].0)
            || self.fractional.iter().any(|(key, carry)| key.operation.is_empty()
                || carry.iter().any(|x| !(0. ..1.).contains(x)))
        { return Err(invalid("invalid background wage fractional balance")); }
        let mut last = None;
        for payment in &self.remittances {
            let id = (payment.minute, payment.window);
            if payment.minute < 0 || self.opening.through.is_some_and(|cut| payment.minute <= cut) || last.is_some_and(|prior| id <= prior)
                || payment.amount == [0; GROUPS] || payment.amount.iter().any(|n| *n < 0)
            { return Err(invalid("invalid or repeated background wage payment")); }
            last = Some(id);
            let mut left = payment.amount;
            let mut prior_allocation = None;
            for allocation in &payment.allocations {
                let id = (allocation.work_minute, allocation.row);
                if allocation.work_minute > payment.minute || prior_allocation.is_some_and(|prior| id <= prior) {
                    return Err(invalid("invalid background wage allocation order"));
                }
                prior_allocation = Some(id);
                let due = balances.get_mut(&id).ok_or_else(|| invalid("background wage payment lacks accrual"))?;
                for i in 0..GROUPS {
                    let n = allocation.amount[i];
                    if n < 0 || n > left[i] || n > due[i] {
                        return Err(invalid("background wage payment exceeds funded amount or accrual"));
                    }
                    left[i] -= n;
                    due[i] -= n;
                }
            }
            if left != [0; GROUPS] { return Err(invalid("background wage debit/credit mismatch")); }
        }
        for (&minute, accruals) in &self.accruals {
            for (index, earned) in accruals.iter().enumerate() {
                if balances[&(minute, earned.slot.unwrap_or(index))] != earned.unpaid {
                    return Err(invalid("background wage arrears do not reconcile"));
                }
            }
        }
        Ok(())
    }
}

fn non_wage(kind: WorkKind) -> bool {
    matches!(kind, WorkKind::OperatingIncome | WorkKind::LegacyIncome)
}

fn check_remittance(ledger: &Ledger, center: &str, minute: i64, window: Window, actual: Shares) -> io::Result<()> {
    for (class, &credit) in actual.iter().enumerate().filter(|(_, credit)| **credit > 0) {
        let id = format!("{}:{center}:{minute}:income:{class}", window.prefix());
        if !ledger.has_payment(&id, crate::formal_ledger::SOURCE, &cohort(center, class),
            credit, "producer_receipts", center)
        { return Err(invalid("background wage debit and household receipt differ")); }
    }
    Ok(())
}

fn cohort(center: &str, class: usize) -> String {
    format!("account:cohort:producers:{center}:{class}")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn worker(kind: WorkKind, name: &str) -> Source { Source { kind, operation: name.into() } }

    #[test]
    fn l1_wages_partial_retry_and_replay() {
        let mut book = BackgroundWages::default();
        book.accrue(1, worker(WorkKind::Mine, "iron"), 11., [5., 0., 4., 0., 0.]).unwrap();
        book.settle(1, Window::Retail, [2, 0, 0, 0, 0]).unwrap();
        assert_eq!(book.accruals[&1][0].unpaid, [3, 0, 4, 0, 0]);
        assert!(book.settle(1, Window::Retail, [2, 0, 0, 0, 0]).is_err());
        let bytes = serde_json::to_vec(&book).unwrap();
        let mut restored: BackgroundWages = serde_json::from_slice(&bytes).unwrap();
        restored.validate().unwrap();
        restored.rebuild_outstanding();
        for branch in [&mut restored, &mut book] {
            branch.settle(2, Window::Producer, [3, 0, 4, 0, 0]).unwrap();
            branch.validate().unwrap();
            assert_eq!(branch.accruals[&1][0].unpaid, [0; GROUPS]);
        }
        assert_eq!(serde_json::to_vec(&restored).unwrap(), serde_json::to_vec(&book).unwrap());
    }

    #[test]
    fn l1_wages_mobility_moves_only_unpaid_claims_and_fractional_carry() {
        let mut book = BackgroundWages::default();
        let mine = worker(WorkKind::Mine, "iron");
        book.accrue(1, mine.clone(), 8., [1380.5, 0., 0., 0., 0.]).unwrap();
        book.settle(1, Window::Retail, [1000, 0, 0, 0, 0]).unwrap();
        book.move_claims(2, 0, 2, 380, 3800).unwrap();
        assert_eq!(book.accruals[&1][0].unpaid, [342, 0, 38, 0, 0]);
        assert_eq!(book.remittances[0].amount, [1000, 0, 0, 0, 0]);
        assert_eq!(book.fractional[0].1, [0.45, 0., 0.05, 0., 0.]);
        book.move_claims(3, 2, 0, 1, 4).unwrap();
        assert_eq!(book.accruals[&1][0].unpaid, [351, 0, 28, 0, 0]);
        book.validate().unwrap();
        let mut resumed: BackgroundWages = serde_json::from_slice(&serde_json::to_vec(&book).unwrap()).unwrap();
        resumed.rebuild_outstanding();
        for branch in [&mut book, &mut resumed] {
            branch.accrue(4, mine.clone(), 1., [0.0375, 0., 0.4625, 0., 0.]).unwrap();
            branch.settle(4, Window::Producer, [352, 0, 29, 0, 0]).unwrap();
            branch.validate().unwrap();
            assert!(branch.accruals.values().flatten().all(|r| r.source == mine && r.unpaid == [0; GROUPS]));
        }
        assert_eq!(serde_json::to_vec(&book).unwrap(), serde_json::to_vec(&resumed).unwrap());
    }

    #[test]
    fn l1_wages_same_mine_ten_tenths_transfer_as_an_exact_cent() {
        let mut book = BackgroundWages::default();
        let mine = worker(WorkKind::Mine, "iron");
        for day in 1..=10 {
            book.accrue(day, mine.clone(), 8., [50, 0, 0, 0, 0].map(f64::from)).unwrap();
        }
        book.move_claims(30, 0, 2, 1, 500).unwrap();
        assert!(book.fractional.is_empty());
        book.settle(31, Window::Producer, [499, 0, 1, 0, 0]).unwrap();
        book.validate().unwrap();
        assert_eq!(book.accruals.len(), 10);
        assert!(book.accruals.values().flatten().all(|r| r.source == mine && r.unpaid == [0; GROUPS]));
    }

    #[test]
    fn l1_wages_proprietor_draw_cannot_take_a_payroll_cent() {
        let mut book = BackgroundWages::default();
        book.accrue(1, worker(WorkKind::OperatingIncome, "sale"), 0., [10., 0., 0., 0., 0.]).unwrap();
        book.accrue(2, worker(WorkKind::Farm, "grain"), 2., [3., 0., 0., 0., 0.]).unwrap();
        book.settle(2, Window::Retail, [5, 0, 0, 0, 0]).unwrap();
        assert_eq!(book.accruals[&1][0].unpaid[0], 8);
        assert_eq!(book.accruals[&2][0].unpaid[0], 0);
        book.validate().unwrap();
        book.remittances[0].amount[0] += 1;
        assert!(book.validate().is_err());
    }

    #[test]
    fn l1_wages_private_premium_matches_firm_debit_and_cohort_credit() {
        let mut ledger = Ledger::initialize_people([]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 30).unwrap();
        let mut book = BackgroundWages::default();
        assert!(book.accept_private_payment(&ledger, "town", 1, "account:mill", "mill", 20).is_err());
        ledger.pay_private_income("account:mill", "town", "mill", 1, 20, "wage").unwrap();
        assert!(book.accept_private_payment(&ledger, "town", 1, "account:mill", "mill", 19).is_err());
        book.accept_private_payment(&ledger, "town", 1, "account:mill", "mill", 20).unwrap();
        assert!(book.accept_private_payment(&ledger, "town", 1, "account:mill", "mill", 20).is_err());
        assert_eq!(ledger.default_account("firm:mill").unwrap().cash, 10);
        assert_eq!(ledger.default_account("cohort:producers:town:0").unwrap().cash, 20);
        assert_eq!(ledger.cash_conservation().0, ledger.cash_conservation().1);
        book.validate().unwrap();
    }

    #[test]
    fn l1_wages_draw_fraction_cannot_round_into_a_wage_cent() {
        let mut book = BackgroundWages::default();
        book.accrue(1, worker(WorkKind::OperatingIncome, "draw"), 0., [0.75, 0., 0., 0., 0.]).unwrap();
        book.accrue(1, worker(WorkKind::Workshop, "flour"), 1., [0.5, 0., 0., 0., 0.]).unwrap();
        book.settle(1, Window::Retail, [1, 0, 0, 0, 0]).unwrap();
        assert_eq!(book.accruals[&1][0].payable[0], 0);
        assert_eq!(book.accruals[&1][1].source.kind, WorkKind::LegacyIncome);
        assert_eq!(book.accruals[&1][1].payable[0], 1);
        assert_eq!(book.fractional.iter().map(|(_, carry)| carry[0]).sum::<f64>(), 0.25);
        book.accrue(2, worker(WorkKind::Workshop, "flour"), 1., [0.5, 0., 0., 0., 0.]).unwrap();
        assert_eq!(book.accruals[&2][0].payable[0], 0, "already funded cents cannot reappear");
        book.validate().unwrap();
    }

    #[test]
    fn l1_wages_carry_cannot_credit_another_group() {
        let mut book = BackgroundWages::default();
        let key = worker(WorkKind::Workshop, "flour");
        book.accrue(1, key.clone(), 1., [0.5, 0., 0.75, 0., 0.]).unwrap();
        book.accrue(2, key, 1., [0.5, 0., 0.5, 0., 0.]).unwrap();
        book.settle(2, Window::Retail, [1, 0, 0, 0, 0]).unwrap();
        assert_eq!(book.accruals[&2][0].unpaid, [0, 0, 1, 0, 0]);
        book.validate().unwrap();
    }
}
