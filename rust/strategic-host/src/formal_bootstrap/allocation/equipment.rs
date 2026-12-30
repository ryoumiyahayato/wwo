//! The freight book remains the sole inventory. Each custody change is bound
//! to a paid order and a revision so a later vote cannot replay an old order.
use super::*;
use super::super::ai::REVIEW_DAYS;
use std::collections::BTreeSet;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Custody {
    // Alternating storage and reuse. Manual decisions require manual reversal.
    changes: Vec<(i64, bool)>,
    loss: Option<(i64, i64)>,
}

impl Custody {
    fn stored(&self) -> bool { self.changes.len() % 2 == 1 }
    fn ordinary(&self) -> bool { self.changes.last().is_none_or(|&(_, auto)| auto) }
    fn prolonged(&self, day: i64) -> bool {
        self.loss.is_some_and(|(first, last)| last >= day - 1 && last - first >= 2 * REVIEW_DAYS)
    }
}

impl AllocationBook {
    pub(in crate::formal_bootstrap) fn kit_history(&self, hold: &str) -> &[(i64, bool)] {
        self.kit_custody.get(hold).map_or(&[], |c| c.changes.as_slice())
    }

    pub(in crate::formal_bootstrap) fn kit_stored(&self, hold: &str) -> bool {
        self.kit_custody.get(hold).is_some_and(Custody::stored)
    }

    pub(in crate::formal_bootstrap) fn review_kit_returns(&mut self, day: i64, losses: BTreeSet<String>) {
        self.kit_custody.retain(|hold, c| {
            if !losses.contains(hold) { c.loss = None; }
            c.loss.is_some() || !c.changes.is_empty()
        });
        for hold in losses {
            let c = self.kit_custody.entry(hold).or_default();
            let first = c.loss.filter(|&(_, last)| last >= day - 1).map_or(day, |v| v.0);
            c.loss = Some((first, day));
        }
    }

    pub(super) fn record_custody(&mut self, hold: String, day: i64, automatic: bool) {
        let c = self.kit_custody.entry(hold).or_default();
        c.loss = None;
        c.changes.push((day, automatic));
    }
}

pub(super) fn project_site<'a>(org: &'a str, item: &'a str) -> Option<&'a str> {
    if item == "equipment" { Some(org) } else { item.strip_prefix("equipment:") }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn ordinary_kit_review(&self, org: &str, site: &str, hold: &str) -> bool {
        let book = &self.org_registry.allocation;
        let locked = |id| book.policy(id, "production").is_some_and(|p|
            p.stopped || p.player_target.is_some() || p.charter_target.is_some());
        !self.player_directs(org) && !locked(org) && !locked(site)
            && book.kit_custody.get(hold).is_none_or(Custody::ordinary)
    }

    pub fn equipment_custody_change(&self, org: &str, item: &str) -> io::Result<AllocationChange> {
        let order = project_site(org, item).and_then(|site| self.pending_kit(site))
            .ok_or_else(|| invalid("仅未安装的改装套件可整套封存或复用"))?;
        let revision = self.org_registry.allocation.kit_custody.get(&order.key)
            .map_or(0, |c| c.changes.len() as u64);
        let change = AllocationChange::Kit(item.into(), order.key, revision, false);
        self.check_allocation(org, &change)?;
        Ok(change)
    }

    pub(super) fn check_kit_change(&self, org: &str, item: &str, hold: &str, revision: u64,
        automatic: bool) -> io::Result<()> {
        let site = project_site(org, item).ok_or_else(|| invalid("无此设备项目"))?;
        let book = &self.org_registry.allocation;
        let c = book.kit_custody.get(hold);
        let order = self.pending_kit(site).ok_or_else(|| invalid("原改装订单已结案"))?;
        if order.key != hold || revision != c.map_or(0, |v| v.changes.len() as u64) {
            return Err(invalid("原订单或保管状态已变更，请重新审议"));
        }
        if !order.ready || !self.kit_matches_site(site, &order) {
            return Err(invalid("须整套到厂、清结运费票据并核对原合同与现有产线"));
        }
        for lot in self.allocation_lots().filter(|l| l.pending_equipment_order() == Some(hold)) {
            let prefix = format!("reship:{}:", lot.id);
            if self.equipment_operator(lot) != Some(org) || book.policies.get(org).is_some_and(|items|
                items.keys().any(|k| k.starts_with(&prefix) && book.pending(org, k))) {
                return Err(invalid("须由原付款货主经营，且无未结续运授权"));
            }
        }
        let stored = book.kit_stored(hold);
        if stored && self.allocation_room(org) == 0 { return Err(invalid("复用须有空余执行名额")); }
        if automatic && (!self.ordinary_kit_review(org, site, hold)
            || !stored && !c.is_some_and(|v| v.prolonged(self.clock.current_day()))
            || self.kit_return(site, org) != Some(stored)) {
            return Err(invalid("连续评审、经营限制或当前安装收益不再符合自动提案条件"));
        }
        Ok(())
    }

    pub(super) fn kit_agenda(&self, row: &Org) -> Vec<AllocationChange> {
        let book = &self.org_registry.allocation;
        let org = row.id().as_str();
        if book.kit_custody.is_empty() || row.kind() != Kind::Enterprise || self.player_directs(org) {
            return Vec::new();
        }
        book.kit_custody.iter().filter_map(|(hold, c)| {
            if !c.ordinary() || !c.stored() && !c.prolonged(self.clock.current_day()) { return None; }
            let site = self.kit_site(hold)?;
            if self.private_credit().active_operator(&site)? != org { return None; }
            let item = if site == org { "equipment".into() } else { format!("equipment:{site}") };
            let change = AllocationChange::Kit(item, hold.clone(), c.changes.len() as u64, true);
            self.check_allocation(org, &change).ok().map(|_| change)
        }).collect()
    }

    pub(super) fn validate_kit_custody(&self) -> io::Result<()> {
        let day = self.clock.current_day();
        for (hold, c) in &self.org_registry.allocation.kit_custody {
            let bad = || invalid("设备保管记录与实物或改装时间不符");
            let (purchase, installed) = self.kit_custody_dates(hold).ok_or_else(bad)?;
            let mut previous = purchase;
            let mut manual = false;
            for (i, &(date, auto)) in c.changes.iter().enumerate() {
                if date < previous || date > day || manual && auto
                    || auto && i % 2 == 0 && date - previous < 2 * REVIEW_DAYS { return Err(bad()); }
                previous = date;
                manual = !auto;
            }
            if installed.is_some_and(|d| c.stored() || previous > d || c.loss.is_some())
                || c.changes.is_empty() && c.loss.is_none()
                || c.loss.is_some_and(|(first, last)| manual || c.stored()
                    || first < previous || first > last || last > day) { return Err(bad()); }
        }
        Ok(())
    }
}
