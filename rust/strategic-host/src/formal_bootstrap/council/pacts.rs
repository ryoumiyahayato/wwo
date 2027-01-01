//! Keep a compact, actor-specific record of consideration paid for political
//! agreements. The voting mandate continues to live in the original motion.
//! Reading a receipt never grants a seat, a vote or a new term of support.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::{Ledger, Retention}};

#[derive(Serialize, Deserialize)]
enum Purpose { Delegate, Filing(u64), Support(u64) }

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    serial: u64,
    minute: i64,
    actor: String,
    counterpart: Principal,
    faction: usize,
    purpose: Purpose,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    return_vote: Option<(u64, Principal)>,
    days: u16,
    until: i64,
    dues: i64,
}

impl Entry {
    fn receipt(&self) -> String { format!("organization_fund:council_{}", self.serial) }

    fn day(&self) -> i64 { self.minute / MINUTES_PER_DAY }

    fn motion(&self) -> Option<u64> {
        match self.purpose { Purpose::Delegate => None, Purpose::Filing(n) | Purpose::Support(n) => Some(n) }
    }

    fn relevant(&self, day: i64, motions: &[Motion]) -> bool {
        self.days > 0 && self.until > day
            || matches!(self.purpose, Purpose::Delegate) && self.day() + REPRESENTATION_DAYS > day
            || self.motion().is_some_and(|n| motions.iter().any(|m| m.number == n && !m.stage.finished()))
            || self.return_vote.as_ref().is_some_and(|(n, _)| motions.iter().any(|m| m.number == *n && !m.stage.finished()))
    }
}

impl InitialWorld {
    // Returning and renewing a seat on the same day gives both receipts
    // the same expiry. Only the last grant can describe the live mandate.
    pub(super) fn delegate_receipt(&self, id: &OrgId, slot: usize, until: i64) -> Option<u64> {
        self.delegate_receipt_for(id,&self.player,slot,until)
    }

    pub(super) fn original_delegate_receipt(&self,id:&OrgId,person:&str,slot:usize,until:i64,serial:u64)->bool {
        self.org_registry.councils.sessions.get(id).is_some_and(|c|
            c.agreements.iter().find(|a|a.serial==serial).map_or(until<=self.clock.current_day(),|a|
                a.actor==person && a.faction==slot && matches!(a.purpose,Purpose::Delegate)
                    && a.day()+REPRESENTATION_DAYS==until))
    }

    pub(super) fn delegate_receipt_for(&self,id:&OrgId,actor:&str,slot:usize,until:i64)->Option<u64> {
        self.org_registry.councils.sessions.get(id)?.agreements.iter().rev()
            .find(|a| a.actor == actor && a.faction == slot && matches!(a.purpose, Purpose::Delegate)
                && a.day() + REPRESENTATION_DAYS == until)
            .map(|a| a.serial)
    }

    pub(super) fn active_pledge(&self, id: &OrgId, actor: &str) -> Option<(usize, i64)> {
        self.org_registry.councils.sessions.get(id).and_then(|body|
            body.agreements.iter().rev().find(|a| a.actor == actor && a.days != 0
                && a.until > self.clock.current_day()))
            .map(|a| (a.faction, a.until))
    }

    // Departure removes participation. A later return can restore only the
    // unexpired support, once per actor even after several extensions.
    pub(super) fn returning_supporters<'a>(&self, body: &'a Chamber) -> BTreeSet<&'a str> {
        body.agreements.iter().filter(|a| a.days > 0 && a.until > self.clock.current_day()
            && !body.participation.contains_key(&a.actor)).map(|a| a.actor.as_str()).collect()
    }

    pub(super) fn record_council_agreement(&mut self, id: &OrgId, serial: u64, terms: Negotiation, until: i64) {
        let minute = self.clock.snapshot().total_minutes;
        let actor = self.player.clone();
        let purpose = match terms.request {
            Request::Representation => Purpose::Delegate,
            Request::Sponsorship(_) => Purpose::Filing(self.council_totals().filed),
            Request::Endorsement(n) => Purpose::Support(n),
        };
        let session = self.chamber_mut(id);
        session.agreements.push(Entry {
            serial, minute, actor, purpose, counterpart: terms.counterpart, faction: terms.faction,
            return_vote: terms.return_vote,
            days: terms.days, until: if terms.days == 0 { minute / MINUTES_PER_DAY } else { until }, dues: terms.dues,
        });
        let day = minute / MINUTES_PER_DAY;
        let mut old = session.agreements.iter().filter(|a| !a.relevant(day, &session.motions))
            .count().saturating_sub(HISTORY);
        session.agreements.retain(|a| {
            if old > 0 && !a.relevant(day, &session.motions) { old -= 1; false } else { true }
        });
    }

    pub(in crate::formal_bootstrap) fn retain_council_agreements(&self, live: &mut Retention) {
        self.retain_savings(live);
        for body in self.org_registry.councils.sessions.values() {
            for m in &body.motions {
                if let Some(s)=&m.store{s.retain(live);}
                if let Some(c)=&m.income{c.retain(self,m.number,live);}
                if let (Some(c),Some(day),Stage::Completed)=(&m.cover,m.closed,m.stage){
                    live.ids.insert(injury::receipt(m.number));
                    live.references.insert(c.work_claim(day));
                }
                if let Measure::Consult(c)=&m.measure {live.ids.extend(c.ticket());}
                if matches!(m.measure,Measure::StrikeAid{..}) && m.stage==Stage::Completed {live.ids.insert(strike_aid::receipt(m.number));}
                if matches!(m.measure,Measure::Bargain(_)) && m.stage==Stage::Completed {live.ids.insert(bargain::payroll(m.number));}
                if let Measure::Bargain(b)=&m.measure {
                    if let Some(t)=b.mediation_receipts(){live.ids.extend(t.iter().cloned());}
                }
                if let Measure::HomePetition{tickets,..}=&m.measure {live.ids.extend(tickets.iter().cloned());}
                if let Measure::Conference(c)=&m.measure {
                    if let Some(tickets)=&c.tickets {live.ids.extend(tickets.iter().cloned());}
                }
            }
            for a in body.agreements.iter().filter(|a| a.dues > 0) { live.ids.insert(a.receipt()); }
        }
    }

    pub(super) fn validate_council_agreements(&self, id: &OrgId, body: &Chamber, seats: usize,
        seen: &mut BTreeSet<u64>) -> io::Result<()> {
        let bad = || invalid("协商对象、协议期限或原付款凭据不一致");
        let counts = self.council_totals();
        let mut previous = 0;
        let mut promises = BTreeMap::<&str, (usize, i64)>::new();
        for entry in &body.agreements {
            let day = entry.day();
            if entry.serial <= previous || entry.serial > counts.agreements || !seen.insert(entry.serial)
                || !(0..=self.clock.snapshot().total_minutes).contains(&entry.minute)
                || !entry.actor.starts_with("person:") || entry.faction >= seats
                || matches!(&entry.counterpart, Principal::Person(p) if p == &entry.actor || !p.starts_with("person:"))
                || matches!(entry.counterpart, Principal::Faction(i) if i != entry.faction)
                || !matches!(entry.days, 0 | 14 | 28 | 56 | 90) || !matches!(entry.dues, 0 | 5 | 15 | 30 | 60)
                || entry.days == 0 && (entry.dues == 0 && entry.return_vote.is_none() || entry.until != day)
                || entry.days > 0 && !(day + i64::from(entry.days)..=day + 365).contains(&entry.until)
                || matches!(entry.purpose, Purpose::Delegate) && !matches!(entry.counterpart, Principal::Faction(_))
                || entry.motion().is_some_and(|n| !(1..=counts.filed).contains(&n)) { return Err(bad()); }
            if let Some((other, voice)) = &entry.return_vote {
                let Purpose::Support(first) = entry.purpose else { return Err(bad()); };
                if *other == first || *other == 0 || *other > counts.filed || *voice == entry.counterpart
                    || matches!(voice, Principal::Person(p) if p != &entry.actor)
                    || matches!(voice, Principal::Faction(i) if *i >= seats) { return Err(bad()); }
                let a = body.motions.iter().find(|m| m.number == first);
                let b = body.motions.iter().find(|m| m.number == *other);
                if a.zip(b).is_some_and(|(a, b)| a.measure.subject() == b.measure.subject()) { return Err(bad()); }
                // Completed dockets may leave the retention window separately.
                // Any retained side must still carry the original promise.
                for (m, party) in [(a, &entry.counterpart), (b, voice)] {
                    if m.is_some_and(|m| day < m.review_day() || day >= m.decide
                        || !m.stances.iter().any(|s| s.agreement && s.ballot == Ballot::Support && &s.principal == party)) {
                        return Err(bad());
                    }
                }
            }
            if entry.days > 0 {
                if promises.insert(&entry.actor, (entry.faction, entry.until))
                    .is_some_and(|(slot,last)| entry.until - i64::from(entry.days) < last
                        || slot != entry.faction && day < last) { return Err(bad()); }
            }
            if let Some(m) = entry.motion().and_then(|n| body.motions.iter().find(|m| m.number == n)) {
                match entry.purpose {
                    Purpose::Filing(_) if m.sponsor != entry.faction || m.opened != day => return Err(bad()),
                    Purpose::Support(_) if day < m.review_day() || day >= m.decide => return Err(bad()),
                    _ => {}
                }
            }
            if entry.dues > 0 {
                let payment = entry.receipt();
                let from = self.ledger.default_account(&entry.actor).ok_or_else(bad)?;
                if !self.ledger.has_payment_batch(&payment) || self.ledger.payment_minute(&payment) != Some(entry.minute)
                    || !self.ledger.has_payment(&payment, from.account_id, &Ledger::org_fund_account_id(id),
                        entry.dues, "service_fee", &format!("organization_dues:{}", id.as_str())) { return Err(bad()); }
            }
            previous = entry.serial;
        }
        Ok(())
    }

    pub fn my_council_agreements(&self, id: &OrgId) -> Vec<(String, String, Option<u64>)> {
        let Some(body) = self.org_registry.councils.sessions.get(id) else { return Vec::new(); };
        let today = self.clock.current_day();
        let active = self.participation(id, &self.player);
        let grant = active.joined.and_then(|slot| self.delegate_receipt(id, slot, active.representative_until));
        let currency = self.organization_currency(id.as_str());
        body.agreements.iter().rev().filter(|a| a.actor == self.player).map(|a| {
            let name = self.principal_name(id, &a.counterpart);
            let date = meeting_date(a.day());
            let kind = match a.counterpart {
                Principal::Person(_) => "人物", Principal::Faction(_) => "派系", Principal::Organization(_) => "组织",
            };
            let title = format!("{date}    {kind} · {name}");
            let faction = self.faction_name(id, a.faction);
            let purpose = match a.purpose {
                Purpose::Delegate => {
                    let until = a.day() + REPRESENTATION_DAYS;
                    if until > today && grant == Some(a.serial) {
                        format!("代表{faction}至 {}", meeting_date(until))
                    } else { format!("{faction}代表授权已结束") }
                }
                Purpose::Filing(n) => format!("{faction}代提第 {n} 号议案"),
                Purpose::Support(n) => format!("承诺支持第 {n} 号议案"),
            };
            let mut terms = vec![purpose];
            if let Some((n, voice)) = &a.return_vote {
                terms.push(format!("{}承诺支持第 {n} 号议案", self.principal_name(id, voice)));
            }
            if a.days > 0 {
                let end = if a.until <= today { "已到期".into() }
                    else if active.support != Some(a.faction) || active.pledged_until < a.until {
                        format!("离籍期间不计支持，{} 前复籍仍受约束", meeting_date(a.until))
                    }
                    else { format!("至 {}", meeting_date(a.until)) };
                terms.push(format!("支持{faction} {} 日，{end}", a.days));
            }
            if a.dues > 0 { terms.push(format!("已缴 {}", currency.amount(a.dues))); }
            let link = a.motion().filter(|n| body.motions.iter().any(|m| m.number == *n));
            (title, terms.join("    ·    "), link)
        }).collect()
    }
}
