//! Evidence stays with the fund. A purchase alone does not establish an issue.
use super::{InitialWorld, MINUTES_PER_DAY, invalid};
use crate::formal_bootstrap::{ai::REVIEW_DAYS, market_party::OrgId, organization_registration::OrganizationRole};
use crate::formal_ledger::PersonalReceipt;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

const MEMBERS:&str="member_audits";
const SUBJECTS: [&str; 3] = ["professional_civil_service", "budget_audit", MEMBERS];
// Discovery plus five four-week intervals covers both 120 and 130 study days.
const COUNT: usize = 6;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    day: i64,
    purpose: String,
    issued: i128,
    order: String,
    dues: String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    review:Option<Review>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Review{
    publisher:String,
    tickets:[String;2],
    coordinator:String,
    cash:i64,
    reserved:i64,
    available:i64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Records(BTreeMap<String, BTreeMap<String, Vec<Entry>>>);

impl Records {
    pub(super) fn empty(&self) -> bool { self.0.is_empty() }

    pub(super) fn mastered(&self, owner: &str, subject: &str, day: i64) -> bool {
        self.0.get(owner).and_then(|r| r.get(subject))
            .is_some_and(|v| v.len() == COUNT && v[COUNT-1].day <= day)
    }

    pub(super) fn receipts(&self) -> impl Iterator<Item=String> + '_ {
        // Procurement keeps its own corrected historical invoice after finality.
        self.0.values().flat_map(|r| r.values().flatten().flat_map(|e|std::iter::once(e.dues.clone())
            .chain(e.review.iter().flat_map(|a|a.tickets.iter().cloned()))))
    }

    pub(super) fn observations(&self, owner:&str) -> Vec<(&str, usize, u32)> {
        self.0.get(owner).into_iter().flat_map(|r| r.iter()).filter_map(|(id, entries)|
            Some((id.as_str(), entries.len(), entries.last()?.day.try_into().ok()?))).collect()
    }
}

fn dues(owner:&str, r:&PersonalReceipt<'_>) -> bool {
    r.incoming && r.amount > 0 && r.kind == "service_fee" &&
        ((r.id.starts_with("member-dues:") && r.reference == owner)
            || r.reference.strip_prefix("organization_dues:") == Some(owner))
}

fn recent(day:i64, minute:i64) -> bool {
    minute >= 0 && (day-REVIEW_DAYS+1..=day).contains(&(minute / MINUTES_PER_DAY))
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn civic_record_mastered(&self,owner:&str,id:&str,day:i64)->bool{
        self.technology_v2.records.mastered(owner,id,day)
    }

    // A coordinator reconciles the posted issue, dues and local journal
    // against the fund. No pre-existing member access to private entries.
    fn close_member_review(&self,owner:&str,day:i64)->Option<Review>{
        let coordinator=self.active_coordinator(owner)?;
        self.require_coordinator(owner,coordinator).ok()?;
        let (publisher,tickets)=self.local_conference_partner(owner)?;
        if publisher==owner || tickets.iter().any(|t|self.ledger.disputed(t))
            || !self.conference_receipts(owner,publisher,&tickets,day)
            || self.disputed_civic_budget(owner)>0 {return None;}
        let fund=self.organization_fund(owner)?;
        if fund.reserved<0 || fund.available<0 || fund.available.checked_add(fund.reserved)!=Some(fund.cash){return None;}
        Some(Review{coordinator:coordinator.into(),publisher:publisher.into(),tickets,cash:fund.cash,
            reserved:fund.reserved,available:fund.available})
    }

    pub(in crate::formal_bootstrap) fn audit_research_site(&self, owner:&str) -> bool {
        if self.organization(owner).is_none_or(|o| !o.kind.accepts_members())
            || !self.recent_civic_dues(owner)
            || !["office","activity"].iter().any(|k| self.paper_issued_total(owner,k)>0) { return false; }
        true
    }

    pub(in crate::formal_bootstrap) fn recent_civic_dues(&self, owner:&str)->bool {
        let Ok(id)=OrgId::new(owner) else { return false };
        let day=self.clock.current_day();
        self.ledger.org_fund_receipts(&id).any(|r| dues(owner,&r) && (recent(day,r.minute) || r.id.starts_with("member-dues:") && day-r.minute/MINUTES_PER_DAY==REVIEW_DAYS)
            && !self.ledger.disputed(r.id))
    }

    pub(super) fn pending_civic_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        self.technology_v2.records.0.get(owner).and_then(|r|r.get(id)).is_some_and(|v|
            v.len()+1==COUNT && (0..=REVIEW_DAYS).contains(&(day-v[COUNT-2].day))
                && v.iter().all(|e|!self.ledger.disputed(&e.dues)
                    && e.review.as_ref().is_none_or(|a|a.tickets.iter().all(|t|!self.ledger.disputed(t)))
                    && self.printed_invoice(owner,&e.purpose,&e.order).is_some_and(|(_,p)|!self.ledger.disputed(&p))))
    }

    fn civic_conditions(&self, owner:&str, subject:&str, day:i64) -> bool {
        let row=&self.technologies()[subject];
        day>0 && i64::from(row.available_from)<=crate::calendar::date_at_day(day-1).0
            && self.retained_prerequisites(owner,row,day-1)
    }

    pub(in crate::formal_bootstrap) fn observe_civic_issue(&mut self, owner:&str, key:&str, day:i64, issued:i128) {
        if day!=self.clock.current_day() || self.organization(owner).is_none_or(|o| !o.kind.accepts_members())
            || !self.organization_operating(owner) {return;}
        let Some(subject)=SUBJECTS.into_iter().find(|s| !self.technology_known_by(owner,s,day)) else {return};
        if self.research_committed_from(owner,subject).is_some() || !self.civic_conditions(owner,subject,day) {return;}
        let past=self.technology_v2.records.0.get(owner);
        if past.is_some_and(|r| r.values().any(|v| v.last().is_some_and(|e| day-e.day<REVIEW_DAYS))) {return;}
        let Ok(id)=OrgId::new(owner) else {return};
        let mut fee=None;
        let mut invoice=None;
        for r in self.ledger.org_fund_receipts(&id) {
            if !recent(day,r.minute) || self.ledger.disputed(r.id) {continue;}
            if dues(owner,&r) {fee=Some(r.id.to_owned());}
            if !r.incoming && r.kind=="purchase" && r.minute/MINUTES_PER_DAY==day {
                if let Some((order,_))=r.reference.strip_prefix("organization_goods:").and_then(|s|s.split_once(':')) {
                    if self.printed_invoice(owner,key,order).is_some_and(|(m,p)|m==r.minute && p==r.id) {
                        invoice=Some(order.to_owned());
                    }
                }
            }
            if fee.is_some() && invoice.is_some() {break;}
        }
        // A carry-over issue may use the previous paid batch. Only the new
        // disbursement of paper and a distinct dues period count, never a second purchase.
        if fee.is_some() && invoice.is_none() {
            invoice = past.into_iter().flat_map(|r|r.values().flatten())
                .filter(|e|e.purpose==key && e.issued<issued).max_by_key(|e|e.day)
                .filter(|e|self.printed_invoice(owner,key,&e.order).is_some_and(|(_,p)|!self.ledger.disputed(&p)))
                .map(|e|e.order.clone());
        }
        let (Some(dues),Some(order))=(fee,invoice) else {return};
        let review=if subject==MEMBERS{
            let Some(a)=self.close_member_review(owner,day) else{return};
            if past.and_then(|r|r.get(MEMBERS)).is_some_and(|v|v.iter().any(|e|
                self.ledger.disputed(&e.dues) || e.review.as_ref().is_none_or(|r|r.tickets.iter().any(|t|self.ledger.disputed(t)))
                || self.printed_invoice(owner,&e.purpose,&e.order).is_none_or(|(_,p)|self.ledger.disputed(&p)))){return;}
            Some(a)
        }else{None};
        self.technology_v2.records.0.entry(owner.into()).or_default().entry(subject.into()).or_default()
            .push(Entry {day,purpose:key.into(),issued,order,dues,review});
    }

    pub(in crate::formal_bootstrap) fn validate_civic_practice(&self) -> io::Result<()> {
        let bad=|| invalid("invalid association issue or dues evidence");
        for (owner,rows) in &self.technology_v2.records.0 {
            let id=OrgId::new(owner)?;
            let last=self.civic_retirement(owner).map_or(self.clock.current_day(), |r|r.day);
            if self.organization_fund(owner).is_none() || rows.is_empty() || rows.keys().any(|k| !SUBJECTS.contains(&k.as_str()))
                || !self.civic_retired(owner) && self.organization(owner).is_none_or(|o| !o.kind.accepts_members()) {return Err(bad());}
            let mut prior=None;
            let mut totals=BTreeMap::new();
            let mut batches=BTreeMap::new();
            for subject in SUBJECTS {
                let Some(v)=rows.get(subject) else {continue};
                let paid=self.research_committed_from(owner,subject);
                if v.is_empty() || v.len()>COUNT || v.len()==COUNT && paid.is_some() {return Err(bad());}
                for e in v {
                    if (subject==MEMBERS)!=e.review.is_some() {return Err(bad());}
                    if let Some(a)=&e.review{
                        if !a.coordinator.starts_with("person:") || a.publisher==*owner
                            || a.reserved<0 || a.available<0 || a.available.checked_add(a.reserved)!=Some(a.cash)
                            || !self.conference_receipts(owner,&a.publisher,&a.tickets,e.day){return Err(bad());}
                    }
                    let (minute,_)=self.printed_invoice(owner,&e.purpose,&e.order).ok_or_else(bad)?;
                    let issued=totals.entry(e.purpose.as_str()).or_insert(0);
                    if e.day<=0 || e.day>last || (minute/MINUTES_PER_DAY!=e.day
                            && batches.get(e.purpose.as_str())!=Some(&e.order.as_str()))
                        || prior.is_some_and(|last:i64| e.day-last<REVIEW_DAYS)
                        || paid.is_some_and(|start|start<e.day) || !self.civic_conditions(owner,subject,e.day)
                        || e.issued<=*issued || e.issued>self.paper_issued_total(owner,&e.purpose)
                        || !self.ledger.org_fund_receipts(&id).any(|r| r.id==e.dues && dues(owner,&r) && recent(e.day,r.minute))
                    {return Err(bad());}
                    batches.insert(e.purpose.as_str(),e.order.as_str());
                    *issued=e.issued;
                    prior=Some(e.day);
                }
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn disputed_civic_budget(&self,owner:&str)->i64 {
        if !self.technology_known_by(owner,"budget_audit",self.clock.current_day()) {return 0;}
        let Ok(id)=OrgId::new(owner) else {return 0};
        self.ledger.org_fund_receipts(&id).filter(|r| self.ledger.disputed(r.id))
            .fold(0i64,|n,r| n.saturating_add(r.amount))
    }

    pub fn member_audit_lines(&self,id:&OrgId)->Vec<String> {
        let owner=id.as_str();
        let day=self.clock.current_day();
        if !self.player_alive() || !self.organization_operating(owner) {return Vec::new();}
        match self.player_organization_role(owner) {
            Some(OrganizationRole::Coordinator) if self.technology_known_by(owner,SUBJECTS[0],day)=>(),
            Some(OrganizationRole::Member) if self.technology_known_by(owner,"member_audits",day)=>(),
            _=>return Vec::new(),
        }
        let Some(fund)=self.organization_fund(owner) else {return Vec::new()};
        let currency=self.organization_currency(owner);
        let mut totals=[0i128;6];
        for r in self.ledger.org_fund_receipts(id).filter(|r|recent(day,r.minute)) {
            let bucket=if dues(owner,&r) {0} else if r.incoming {1}
                else if r.kind=="research" {2}
                else if r.reference.starts_with("organization_goods:") && r.reference.ends_with(":office") {3}
                else if r.reference.starts_with("organization_goods:") && r.reference.ends_with(":activity") {4}
                else {5};
            totals[bucket]+=i128::from(r.amount);
        }
        let [fees,other,study,office,events,out]=totals.map(|v|currency.ledger_amount(v));
        let mut lines=vec![format!("近四周会费 {fees} · 其他收入 {other}"),
            format!("办公 {office} · 活动 {events} · 研究 {study} · 其他支出 {out}"),
            format!("会库留存 {} · 其中预留 {} · 可用 {}",currency.ledger_amount(fund.cash.into()),
                currency.ledger_amount(fund.reserved.into()),currency.ledger_amount(fund.available.into()))];
        lines.extend(self.printed_issue_lines(owner,day));
        let hold=self.disputed_civic_budget(owner);
        if hold>0 {
            lines.push(format!("未决争议 {} · 新研究预算扣留相应额度",currency.ledger_amount(hold.into())));
            if self.technology_known_by(owner,"member_audits",day) {lines.push("活动印件暂缓新购，既有合同照常执行".into());}
        }
        lines
    }
}
