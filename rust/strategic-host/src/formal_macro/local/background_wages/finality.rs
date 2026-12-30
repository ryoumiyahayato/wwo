//! A market's payroll opening. The receipt side is carried independently of
//! the class/source side so a malformed or missing allocation still fails restore.
use super::*;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Opening {
    pub(super) through: Option<i64>,
    retired_receipts: [i128; GROUPS],
    // JSON object keys cannot be composite Source values. Store sorted rows.
    closed: Vec<(Source, [i128; GROUPS], f64)>,
}

impl Opening {
    pub(super) fn is_empty(&self) -> bool {
        self.through.is_none() && self.closed.is_empty() && self.retired_receipts == [0; GROUPS]
    }
}

pub(super) fn position(rows: &[Accrual], slot: usize) -> Option<usize> {
    if rows.get(slot).is_some_and(|r| r.slot.unwrap_or(slot) == slot) { return Some(slot); }
    // All sparse siblings have a slot. Dense legacy vectors use the fast path.
    rows.binary_search_by_key(&slot, |r| r.slot.unwrap_or(usize::MAX)).ok()
}

impl BackgroundWages {
    pub(super) fn claim(&self, when: i64, slot: usize) -> Option<&Accrual> {
        let rows = self.accruals.get(&when)?;
        Some(&rows[position(rows, slot)?])
    }
    pub(super) fn claim_mut(&mut self, when: i64, slot: usize) -> Option<&mut Accrual> {
        let rows = self.accruals.get_mut(&when)?;
        let index = position(rows, slot)?;
        rows.get_mut(index)
    }
    pub(super) fn validate_opening(&self) -> io::Result<()> {
        let fail = || invalid("background wage opening does not reconcile");
        let mut sum = [0i128; GROUPS];
        if self.opening.through.is_some_and(|cut| cut < 0)
            || self.opening.closed.windows(2).any(|p| p[0].0 >= p[1].0)
            || self.opening.through.is_none() && !self.opening.is_empty()
        { return Err(fail()); }
        for (source, amount, hours) in &self.opening.closed {
            if source.operation.is_empty() || !hours.is_finite() || *hours < 0. { return Err(fail()); }
            for (total, &n) in sum.iter_mut().zip(amount) {
                if n < 0 { return Err(fail()); }
                *total = total.checked_add(n).ok_or_else(fail)?;
            }
        }
        for (&when, rows) in &self.accruals {
            if rows.iter().any(|r| r.slot.is_some()) && rows.iter().any(|r| r.slot.is_none()) { return Err(fail()); }
            for row in rows {
                if row.carried_paid != [0; GROUPS] && self.opening.through.is_none_or(|cut| when > cut) {
                    return Err(fail());
                }
                for (total, n) in sum.iter_mut().zip(row.carried_paid) {
                    *total = total.checked_add(i128::from(n)).ok_or_else(fail)?;
                }
            }
        }
        if sum != self.opening.retired_receipts { return Err(fail()); }
        Ok(())
    }

    pub(in super::super) fn compact(&mut self, now: i64) -> io::Result<()> {
        let cutoff = now - crate::formal_ledger::WINDOW;
        if cutoff < 0 || self.opening.through.is_some_and(|prior| cutoff <= prior) { return Ok(()); }
        let end = self.remittances.partition_point(|r| r.minute <= cutoff);
        for receipt in self.remittances.drain(..end) {
            for (total, n) in self.opening.retired_receipts.iter_mut().zip(receipt.amount) {
                *total = total.checked_add(i128::from(n)).ok_or_else(|| invalid("payroll opening overflow"))?;
            }
            for a in receipt.allocations {
                let rows=self.accruals.get_mut(&a.work_minute).ok_or_else(|| invalid("missing retired work"))?;
                let idx=position(rows,a.row).ok_or_else(|| invalid("missing retired work slot"))?;
                for (prior,n) in rows[idx].carried_paid.iter_mut().zip(a.amount) {
                    *prior=prior.checked_add(n).ok_or_else(|| invalid("retired wage overflow"))?;
                }
            }
        }
        // Old paid work still referenced by a current receipt cannot disappear.
        // The unretired part of the payment exactly identifies those rows.
        let mut emptied = Vec::new();
        for (&when, rows) in self.accruals.range_mut(..=cutoff) {
            let mut index = 0;
            let mut error = None;
            rows.retain_mut(|work| {
                work.slot.get_or_insert(index);
                index += 1;
                if work.unpaid != [0; GROUPS] || work.carried_paid != work.payable { return true; }
                let pos = self.opening.closed.binary_search_by(|r| r.0.cmp(&work.source)).unwrap_or_else(|i|{
                    self.opening.closed.insert(i,(work.source.clone(),[0; GROUPS],0.)); i
                });
                let (_, totals,hours)=&mut self.opening.closed[pos];
                for (n,paid) in totals.iter_mut().zip(work.payable) {
                    let Some(v)=n.checked_add(i128::from(paid)) else { error=Some(invalid("payroll opening overflow"));return true; };
                    *n=v;
                }
                *hours += work.worked_hours;
                if !hours.is_finite() { error=Some(invalid("payroll hours overflow")); }
                false
            });
            if let Some(e)=error { return Err(e); }
            if rows.is_empty() { emptied.push(when); }
        }
        for when in emptied { self.accruals.remove(&when); }
        self.compact_named(cutoff);
        self.private_payments.retain(|_,p| p.minute > cutoff);
        self.opening.through=Some(cutoff);
        Ok(())
    }
}
