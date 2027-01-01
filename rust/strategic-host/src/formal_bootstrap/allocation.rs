//! One allocator per spending batch. Amounts here are requirements and past
//! observations only. The ledger, stock, cargo and facility books own assets.
use super::{invalid, market_party::OrgId, ConstructionPhase, InitialWorld, MAX_AMOUNT};
use crate::org_core::{Kind, Org, Status};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

mod batch;
mod demand;
mod equipment;
mod interrupted;
mod execution;
mod history;
mod municipal;
mod paper;
mod projects;
mod rations;
pub(super) use rations::RationWait;
pub(super) use batch::Claim;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, Default)]
pub enum Priority { First, #[default] Normal, Secondary }

impl Priority {
    pub fn label(self) -> &'static str {
        match self { Self::First => "优先", Self::Normal => "普通", Self::Secondary => "次要" }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
pub enum Satisfaction { #[default] Full, High, Medium, Low }

impl Satisfaction {
    pub fn percent(self) -> u8 {
        match self { Self::Full => 100, Self::High => 75, Self::Medium => 50, Self::Low => 25 }
    }
    pub fn label(self) -> &'static str {
        match self { Self::Full => "完全 100%", Self::High => "高 75%", Self::Medium => "中 50%", Self::Low => "低 25%" }
    }
    // Never round an indivisible package above the approved ceiling.
    pub fn limit(self, upper: i64) -> i64 {
        (i128::from(upper.max(0)) * i128::from(self.percent()) / 100) as i64
    }

    /// Recurring indivisible work: a one-line shop at 25% gets one
    /// scheduled shift per four days, with no credit for a missed shift.
    pub(in crate::formal_bootstrap) fn scheduled(self, upper:i64, day:i64) -> i64 {
        let numerator = i128::from(upper.max(0)) * i128::from(self.percent());
        let n = i128::from((day-1).rem_euclid(4));
        ((n+1)*numerator/100 - n*numerator/100) as i64
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AllocationChange {
    Priority(String, Priority),
    Share(String, Option<u16>),
    Target(String, Option<Satisfaction>),
    Start(String),
    Stop(String),
    Resume(String),
    // Project, paid order, prior custody changes, automatic review.
    Kit(String, String, u64, bool),
    KitExecution {
        item: String, hold: String, revision: u64, resume: bool,
        operator: String, owner: String, stops: Vec<(u64, u64)>, automatic: bool,
    },
}

impl AllocationChange {
    pub fn item(&self) -> &str {
        match self {
            Self::KitExecution { item, .. } => item,
            Self::Priority(id, _) | Self::Share(id, _) | Self::Target(id, _)
            | Self::Start(id) | Self::Stop(id) | Self::Resume(id) | Self::Kit(id, ..) => id,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
pub enum AllocationPhase { #[default] Idle, Active, Waiting, Completed, Failed, Terminated }

impl AllocationPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "未启动", Self::Active => "执行中", Self::Waiting => "等待",
            Self::Completed => "完成", Self::Failed => "失败", Self::Terminated => "已终止",
        }
    }
    fn active(self) -> bool { matches!(self, Self::Active | Self::Waiting) }
}

#[derive(Clone, Debug)]
pub struct AllocationItem {
    pub id: String,
    pub name: String,
    pub priority: Priority,
    pub share: Option<u16>,
    pub target: Satisfaction,
    pub manual: bool,
    pub active: bool,
    pub stopped: bool,
    pub phase: AllocationPhase,
    pub serial: u64,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct AllocationView {
    pub capacity: usize,
    pub active: usize,
    pub factors: String,
    pub available: i64,
    pub items: Vec<AllocationItem>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AllocationBook {
    serial: u64,
    policies: BTreeMap<String, BTreeMap<String, Policy>>,
    // Explicit starts carry durable serials. Routine reviews overwrite only
    // the latest observation for that recurring expense, never this result.
    results: BTreeMap<u64, ResultRow>,
    // Serial numbers are never reused, including after the journal is trimmed.
    #[serde(default,skip_serializing_if = "history::none_removed")]
    removed: u64,
    #[serde(skip)]
    index: std::sync::OnceLock<history::ExecutionIndex>,
    #[serde(default,skip_serializing_if = "Vec::is_empty")]
    cancelled_works: Vec<municipal::CancelledWorks>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    kit_custody: BTreeMap<String, equipment::Custody>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    interruptions: BTreeMap<String, interrupted::Interruption>,
    #[serde(skip)]
    pub(super) ration_sources: Option<super::ai::RationSources>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResultRow {
    org: String,
    item: String,
    day: i64,
    phase: AllocationPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lot: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remaining: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unanswered: Option<(i64,i64)>,
}

impl ResultRow {
    fn unsuccessful_reviews(&self,day:i64)->bool {
        self.lot.is_none() && self.unanswered.is_some_and(|(first,last)|
            last==day && last-first>=2*super::ai::REVIEW_DAYS)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    priority: Option<Priority>,
    share: Option<u16>,
    charter_target: Option<Satisfaction>,
    player_target: Option<Satisfaction>,
    stopped: bool,
    serial: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last: Option<Observation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    served_on: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    printed: Option<paper::Printed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ration: Option<Box<rations::RationReceipt>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ration_wait: Option<(i64,RationWait)>,
    /// Unfunded applications, by actual operator, at the last weekly
    /// review. While an explicit project is active only its applicants
    /// remain here. The loan ledger alone records money and repayments.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    credit_due: BTreeMap<String, i64>,
    /// Unbilled fractional limits for steel and machine parts, in hundredths
    /// of an indivisible lot. These are neither stock nor a cash claim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shift_fraction: Option<[u8; 2]>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    day: i64,
    gap: i64,
    spent: i64,
    unit: String,
}

impl AllocationBook {
    pub(in crate::formal_bootstrap) fn fare_quote(&mut self,org:&str,key:&str,previous:Option<&str>) {
        // Repricing never lifts a refusal. It also cannot transfer a vote:
        // a pending serial belongs to its original ceiling and ticket.
        let previous=previous.and_then(|old|self.policy(org,old)).map(|p|(p.stopped,p.priority));
        let row=self.entry(org,key);
        if let Some((stopped,priority))=previous {
            row.stopped=stopped;
            row.priority=priority;
        }
    }

    pub(in crate::formal_bootstrap) fn finish_fare(&mut self,org:&str,key:&str,day:i64,extra:i64) {
        let Some(serial)=self.policy(org,key).map(|p|p.serial) else {return};
        if !self.pending(org,key) {return;}
        self.observe(org,key,day,extra,extra,"分");
        let result=self.results.get_mut(&serial).unwrap();
        result.phase=AllocationPhase::Completed;
        result.note=Some(format!("原设备货批已续运，实付追加运费 {extra} 分"));
    }

    fn policy(&self, org: &str, item: &str) -> Option<&Policy> {
        self.policies.get(org)?.get(item)
    }

    fn entry(&mut self, org: &str, item: &str) -> &mut Policy {
        self.policies.entry(org.into()).or_default().entry(item.into()).or_default()
    }

    pub(in crate::formal_bootstrap) fn signed_rearmament(&self,army:&str,good:&str)->bool {
        self.policy(army,good).is_some_and(|p| !p.stopped
            && p.player_target.or(p.charter_target)==Some(Satisfaction::Full))
    }

    pub(in crate::formal_bootstrap) fn target(&self, org: &str, item: &str) -> Satisfaction {
        self.policy(org, item).and_then(|p| p.player_target.or(p.charter_target)).unwrap_or_default()
    }

    /// Scale only work actually performed. A one-line plant running on
    /// every fourth day must not always hit the fourth day of a second cycle.
    pub(in crate::formal_bootstrap) fn shop_lots(&mut self, org: &str, assigned: i64) -> [i64; 2] {
        let mut lots = [assigned.max(0) / 40, assigned.max(0) / 350];
        if self.stopped(org, "consumables") { return [0, 0]; }
        let rate = self.target(org, "consumables").percent();
        if rate == 100 || lots == [0, 0] { return lots; }
        let p = self.entry(org, "consumables");
        let mut carry = p.shift_fraction.unwrap_or_default();
        for (amount, part) in lots.iter_mut().zip(&mut carry) {
            let billed = i128::from(*amount) * i128::from(rate) + i128::from(*part);
            *amount = (billed / 100) as i64;
            *part = (billed % 100) as u8;
        }
        p.shift_fraction = (carry != [0, 0]).then_some(carry);
        lots
    }

    // Quantize physical work before applying the operator's spending target.
    // Only base lots independently due today may repeat in the week's forecast.
    pub(in crate::formal_bootstrap) fn site_shop_lots(&self, org: &str, worked: i64,
        prior: u16, fractions: &mut [u8; 2]) -> ([i64; 2], [i64; 2]) {
        let rate = i128::from(self.target(org, "consumables").percent());
        let mut due = [0; 2];
        let mut base = [0; 2];
        for (i, step) in [40i128, 350].into_iter().enumerate() {
            let count = (i128::from(worked) + i128::from(prior) % step) / step;
            let amount = count * rate + i128::from(fractions[i]);
            due[i] = (amount / 100) as i64;
            base[i] = (i128::from(worked) / step * rate / 100) as i64;
            fractions[i] = (amount % 100) as u8;
        }
        (due, base)
    }

    pub(in crate::formal_bootstrap) fn priority(&self, org: &str, item: &str) -> Priority {
        self.policy(org, item).and_then(|p| p.priority).unwrap_or_default()
    }

    pub(in crate::formal_bootstrap) fn stopped(&self, org: &str, item: &str) -> bool {
        self.policy(org, item).is_some_and(|p| p.stopped)
    }

    pub(in crate::formal_bootstrap) fn last_served(&self, org:&str, item:&str)->Option<i64> {
        self.policy(org,item).and_then(|p|p.served_on)
    }

    fn current(&self, org: &str, item: &str) -> Option<&ResultRow> {
        self.results.get(&self.policy(org, item)?.serial)
    }

    pub(in crate::formal_bootstrap) fn pending(&self, org: &str, item: &str) -> bool {
        self.current(org, item).is_some_and(|r| r.phase.active() && r.lot.is_none())
    }

    // Only a real review can establish that an attempt received no award.
    // A day skipped by the review calendar does not count as a refusal.
    pub(in crate::formal_bootstrap) fn reviewed(&mut self,org:&str,item:&str,day:i64) {
        let Some(p)=self.policy(org,item) else {return};
        if p.serial==0 || p.served_on==Some(day) {return;}
        let serial=p.serial;
        if let Some(r)=self.results.get_mut(&serial).filter(|r|r.phase.active() && r.lot.is_none()) {
            r.unanswered.get_or_insert((day,day)).1=day;
        }
    }

    pub(in crate::formal_bootstrap) fn reviewed_shop(&mut self,org:&str,day:i64) {
        let Some(rows)=self.policies.get(org) else {return};
        for (item,p) in rows {
            if p.serial==0 || p.served_on==Some(day) || !item.starts_with("trade:") {continue;}
            if let Some(r)=self.results.get_mut(&p.serial).filter(|r|r.phase.active() && r.lot.is_none()) {
                r.unanswered.get_or_insert((day,day)).1=day;
            }
        }
    }

    pub(in crate::formal_bootstrap) fn arms_lost(&mut self,org:&str,item:&str,n:i64,cost:i64) {
        let Some(serial)=self.policy(org,item).map(|p|p.serial) else {return};
        if let Some(r)=self.results.get_mut(&serial).filter(|r|r.phase.active()) {
            r.note=Some(format!("运损 {n} 千分单位，扣除退运费后损失 {cost} 分"));
            r.phase=AllocationPhase::Failed;
        }
    }

    pub(in crate::formal_bootstrap) fn review_credit(&mut self, org: &str, item: &str,
        day: i64, batch: BTreeMap<String, (i64, i64)>,
    ) {
        let (mut gap, mut spent) = (0i64, 0i64);
        let mut unpaid = BTreeMap::new();
        for (borrower, &(asked, paid)) in &batch {
            gap = gap.saturating_add(asked);
            spent = spent.saturating_add(paid);
            if paid < asked { unpaid.insert(borrower.clone(), asked - paid); }
        }
        let policy = self.entry(org, item);
        if spent > 0 { policy.served_on = Some(day); }
        let serial = policy.serial;
        policy.last = Some(Observation { day, gap, spent, unit: "分".into() });
        let prior = std::mem::replace(&mut policy.credit_due, unpaid);
        let Some(r) = self.results.get_mut(&serial).filter(|r| r.phase.active()) else { return; };
        // A branch may not report another customer's disbursement as
        // fulfilment. Repricing can reduce an existing need, never add a
        // new borrower to a signed mandate. Older saves without names use
        // the next complete review, never a single unrelated transaction.
        let mut missing = 0usize;
        let mut progress = false;
        let mut continuing = BTreeMap::new();
        if prior.is_empty() {
            continuing = self.policies[org][item].credit_due.clone();
            progress = spent > 0;
        } else {
            for (borrower, old) in prior {
                let Some(&(asked, paid)) = batch.get(&borrower) else { missing += 1; continue; };
                progress |= paid > 0;
                let left = old.min(asked).saturating_sub(paid);
                if left > 0 { continuing.insert(borrower, left); }
            }
        }
        let left = continuing.values().copied().fold(0i64, i64::saturating_add);
        r.remaining = Some(left);
        if missing > 0 {
            r.phase = AllocationPhase::Failed;
            r.note = Some(format!("原批次有 {missing} 户不再具备有效申请，未发部分结案。已放贷款按原合同收回"));
        } else if left == 0 {
            r.phase = AllocationPhase::Completed;
        } else {
            r.phase = AllocationPhase::Waiting;
            if progress { r.unanswered = None; }
            else { r.unanswered.get_or_insert((day, day)).1 = day; }
            self.entry(org, item).credit_due = continuing;
        }
    }

    pub(in crate::formal_bootstrap) fn observe(&mut self, org: &str, item: &str,
        day: i64, gap: i64, spent: i64, unit: &str,
    ) {
        let row = self.entry(org, item);
        if spent > 0 { row.served_on = Some(day); }
        row.last = Some(Observation { day, gap, spent, unit: unit.into() });
        let serial = row.serial;
        if let Some(r) = self.results.get_mut(&serial).filter(|r| r.phase.active() && r.lot.is_none()) {
            if spent>0 {r.unanswered=None;}
            // A recurring commitment covers its first requested batch.
            // Later demand does not move the finish line on paid work.
            let recurring=matches!(item,"production"|"upkeep"|"consumables"|"housing"|"services");
            let fully_paid=if recurring && gap>0 {
                let left=r.remaining.get_or_insert(gap);
                *left=(*left).min(gap).saturating_sub(spent).max(0);
                *left==0
            } else {gap>0 && spent>=gap};
            r.phase = if fully_paid { AllocationPhase::Completed }
                else { AllocationPhase::Waiting };
        }
        if spent==0 && serial!=0 {self.reviewed(org,item,day);}
    }

    pub(in crate::formal_bootstrap) fn bind_cargo(&mut self, org: &str, good: &str, lot: u64) {
        let key = format!("trade:{good}");
        if let Some(serial) = self.policy(org, &key).map(|p| p.serial) {
            if let Some(r) = self.results.get_mut(&serial).filter(|r| r.phase.active() && r.lot.is_none()) {
                r.lot = Some(lot);
                r.phase = AllocationPhase::Waiting;
            }
        }
    }

    pub(in crate::formal_bootstrap) fn record_payment(&mut self,org:&str,item:&str,day:i64,paid:i64) {
        let policy=self.entry(org,item);
        if let Some(row)=policy.last.as_mut().filter(|r|r.day==day) {
            if paid>0 { policy.served_on=Some(day); }
            row.spent=paid;
        }
    }
}
