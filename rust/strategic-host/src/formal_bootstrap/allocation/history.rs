use super::*;
use std::collections::BTreeSet;

// Per organization and expense. A burst of repeat orders at one shop must
// never displace the evidence for another shop or a less frequent expense.
const RECENT: usize = 4;

#[test]
fn weekly_credit_tracks_the_original_cohort_after_a_partial_fill() -> io::Result<()> {
    let mut book = AllocationBook::default();
    let (bank, key) = ("organization:bank", "investment_credit");
    let (a, b) = ("organization:mill", "organization:other");
    book.review_credit(bank, key, 7, BTreeMap::from([(a.into(), (900, 100))]));
    book.start(bank, key.into(), 8);
    book.review_credit(bank, key, 14, BTreeMap::from([(a.into(), (800, 200)), (b.into(), (600, 600))]));
    let mut book: AllocationBook = serde_json::from_str(&serde_json::to_string(&book)?)?;
    assert_eq!(book.current(bank,key).unwrap().remaining, Some(600));
    assert!(book.pending(bank,key));
    book.review_credit(bank, key, 21, BTreeMap::from([(a.into(), (500, 500)), (b.into(), (900, 100))]));
    assert_eq!(book.current(bank,key).unwrap().phase, AllocationPhase::Completed);
    book.start(bank, key.into(), 22);
    assert_eq!(book.current(bank,key).unwrap().remaining, Some(800));
    book.review_credit(bank, key, 28, BTreeMap::from([(a.into(), (900, 900))]));
    assert_eq!(book.current(bank,key).unwrap().phase, AllocationPhase::Failed);
    assert!(!book.pending(bank,key));
    Ok(())
}

pub(super) fn none_removed(n: &u64) -> bool { *n == 0 }

#[derive(Default)]
pub(super) struct ExecutionIndex {
    live: BTreeSet<u64>,
    // Current serial -> preceding closeouts, in reverse issue order.
    recent: BTreeMap<u64, Vec<u64>>,
}

impl AllocationBook {
    fn execution_index(&self) -> &ExecutionIndex {
        self.index.get_or_init(|| {
            let mut index = ExecutionIndex::default();
            for (&serial, r) in self.results.iter().rev() {
                if r.phase.active() {
                    index.live.insert(serial);
                } else if let Some(p) = self.policy(&r.org, &r.item).filter(|p| p.serial > serial) {
                    let recent = index.recent.entry(p.serial).or_default();
                    if recent.len() < RECENT { recent.push(serial); }
                }
            }
            index
        })
    }

    pub(super) fn start(&mut self, org: &str, item: String, day: i64) {
        self.serial += 1;
        let serial = self.serial;
        let policy = self.entry(org, &item);
        let previous = policy.serial;
        policy.serial = serial;
        policy.stopped = false;
        let remaining = (!policy.credit_due.is_empty()).then(|| policy.credit_due.values()
            .copied().fold(0i64, i64::saturating_add));
        self.results.insert(serial, ResultRow {
            org: org.into(), item, day, phase: AllocationPhase::Active,
            lot: None, note: None, remaining, unanswered: None,
        });
        if let Some(index) = self.index.get_mut() {
            if previous != 0 {
                index.live.remove(&previous);
                let mut recent = index.recent.remove(&previous).unwrap_or_default();
                recent.insert(0, previous);
                recent.truncate(RECENT);
                index.recent.insert(serial, recent);
            }
            index.live.insert(serial);
        }
    }

    pub(super) fn live_serials(&self) -> &BTreeSet<u64> {
        &self.execution_index().live
    }

    pub(super) fn forget_closed_serials(&mut self) {
        if let Some(index) = self.index.get_mut() {
            index.live.retain(|serial| self.results[serial].phase.active());
        }
    }

    pub(super) fn recent_results(&self, serial: u64) -> &[u64] {
        self.execution_index().recent.get(&serial).map_or(&[], Vec::as_slice)
    }

    fn removable(&self, mut referenced: impl FnMut(&str, u64) -> io::Result<bool>) -> io::Result<Vec<u64>> {
        let mut remove = Vec::new();
        for (&serial, r) in &self.results {
            let Some(current) = self.policy(&r.org, &r.item).map(|p| p.serial) else {continue;};
            // Equipment receipts also serve as proof of the authorization
            // attached to each individual carrier reservation on restore.
            if serial < current && !r.phase.active() && !self.recent_results(current).contains(&serial)
                && !(r.phase == AllocationPhase::Completed && r.item.starts_with("reship:"))
                && !referenced(&r.org, serial)? {
                remove.push(serial);
            }
        }
        Ok(remove)
    }

    fn discard(&mut self, remove: Vec<u64>) {
        for serial in remove {
            if self.results.remove(&serial).is_some() { self.removed += 1; }
        }
    }
}

impl InitialWorld {
    pub(super) fn trim_allocation_history(&mut self) -> io::Result<()> {
        let remove = self.org_registry.allocation.removable(|org, serial| {
            let id = OrgId::new(org)?;
            // Completed motions still point to their original issue number.
            Ok(self.organization_motions(&id).iter().any(|m| m.project == Some(serial)))
        })?;
        self.org_registry.allocation.discard(remove);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocation_history_retains_current_recent_council_and_waiting_orders() -> io::Result<()> {
        let mut b = AllocationBook::default();
        b.start("a", "trade:coal".into(), 1);
        b.bind_cargo("a", "coal", 82);
        b.start("b", "services".into(), 1);
        b.observe("b", "services", 1, 2, 2, "分");
        let initial = serde_json::to_string(&b)?;
        assert!(!initial.contains("removed"));
        let mut b: AllocationBook = serde_json::from_str(&initial)?;
        assert_eq!(b.live_serials(), &BTreeSet::from([1]));
        b.entry("a", "office").player_target = Some(Satisfaction::Low);
        for d in 3..=12 {
            b.start("a", "office".into(), d);
            if d == 4 {
                b.results.get_mut(&4).unwrap().phase = AllocationPhase::Terminated;
            } else {
                b.observe("a", "office", d, 1, 1, "批");
            }
        }
        b.forget_closed_serials();
        assert_eq!(b.live_serials(), &BTreeSet::from([1]));
        let remove = b.removable(|org, serial| Ok(org == "a" && serial == 4))?;
        assert_eq!(remove, [3, 5, 6, 7]);
        b.discard(remove);
        let mut b: AllocationBook = serde_json::from_str(&serde_json::to_string(&b)?)?;
        assert_eq!(b.removed + b.results.len() as u64, b.serial);
        assert_eq!(b.results[&1].lot, Some(82));
        assert_eq!(b.results[&2].phase, AllocationPhase::Completed);
        assert_eq!(b.results[&4].phase, AllocationPhase::Terminated);
        assert_eq!(b.recent_results(12), &[11, 10, 9, 8]);
        b.start("a", "office".into(), 13);
        b.entry("a", "office").charter_target = Some(Satisfaction::Full);
        assert_eq!(b.target("a", "office"), Satisfaction::Low);
        assert_eq!(b.recent_results(13), &[12, 11, 10, 9]);
        assert_eq!(b.live_serials(), &BTreeSet::from([1, 13]));
        assert_eq!(b.results[&12].phase, AllocationPhase::Completed);
        Ok(())
    }
}
