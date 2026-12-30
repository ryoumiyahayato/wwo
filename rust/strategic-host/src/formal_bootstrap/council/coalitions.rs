//! Per-organization links between existing factions. Only resolutions with a
//! known result change these links. They never confer voting or office rights.
use super::*;

const LIMIT: i8 = 24;

pub(super) fn no_votes(votes: &[Option<Ballot>; 4]) -> bool {
    votes.iter().all(Option::is_none)
}

pub(super) fn no_history(trust: &[[i8; 4]; 4]) -> bool {
    *trust == [[0; 4]; 4]
}

impl Chamber {
    pub(super) fn valid_trust(&self, seats: usize) -> bool {
        self.trust.iter().enumerate().all(|(from, row)| row.iter().enumerate().all(|(to, &amount)| {
            amount == 0 || from != to && from < seats && to < seats && (-LIMIT..=LIMIT).contains(&amount)
        }))
    }

    pub(super) fn remember_outcome(&mut self, sponsor: usize, votes: &[Option<Ballot>; 4], delivered: bool) {
        for (other, vote) in votes.iter().enumerate() {
            if other == sponsor { continue; }
            let (to_author, to_voter) = match vote {
                Some(Ballot::Support) if delivered => (2, 1),
                Some(Ballot::Support) => (-4, 0),
                Some(Ballot::Oppose) if delivered => (1, -1),
                Some(Ballot::Oppose) => (-2, -1),
                _ => continue,
            };
            self.trust[other][sponsor] = (self.trust[other][sponsor] + to_author).clamp(-LIMIT, LIMIT);
            self.trust[sponsor][other] = (self.trust[sponsor][other] + to_voter).clamp(-LIMIT, LIMIT);
        }
    }
}

impl InitialWorld {
    pub fn faction_trust(&self, id: &OrgId, from: usize, to: usize) -> i8 {
        self.org_registry.councils.sessions.get(id)
            .and_then(|b| b.trust.get(from)?.get(to)).copied().unwrap_or(0)
    }

    fn counteroffer(&self, row: &Org, slot: usize, draft: &Motion) -> Option<Measure> {
        let id = row.id();
        if slot == draft.sponsor { return None; }
        let rival = match &draft.measure {
            Measure::Programme(axis) => Measure::Programme(self.platform_alternative(id, slot, *axis)?),
            Measure::Position(axis, value) => self.competing_position(id, slot, *axis, *value)?,
            Measure::Levy { axis, before, after } => self.competing_levy(row, slot, *axis, *before, *after)?,
            Measure::Subscriptions(100) if self.check_subscription_rule(id, 50).is_ok() =>
                Measure::Subscriptions(50),
            Measure::Subscriptions(50) if row.charter().openness.get() < 25
                && self.check_subscription_rule(id, 25).is_ok() => Measure::Subscriptions(25),
            Measure::Disclosure(n) if *n <= 50 && row.charter().openness.get() == 100
                && self.civic_legality(id.as_str()) != Some(super::super::organization_registration::CivicLegality::Underground)
                => Measure::Disclosure(75),
            Measure::Distribution(Distribution::ProfitSharing | Distribution::Dividends)
                if row.account_balance(&self.ledger).is_ok_and(|b| b.available <= 0)
                => Measure::Distribution(Distribution::Budget { law: None }),
            Measure::Allocate(AllocationChange::Target(key, Some(goal))) => {
                let view = self.allocation_summary(id.as_str()).ok()?;
                let item = view.items.iter().find(|i| &i.id == key)?;
                if item.manual || item.stopped { return None; }
                let alternative = match (goal, view.available > 0) {
                    (Satisfaction::Low, true) => Satisfaction::High,
                    (Satisfaction::Full, false) => Satisfaction::Medium,
                    _ => return None,
                };
                if item.target == alternative { return None; }
                Measure::Allocate(AllocationChange::Target(key.clone(), Some(alternative)))
            }
            _ => return None,
        };
        let voice = Principal::Faction(slot);
        (self.issue_preference(row, &voice, &rival) >= 5).then_some(rival)
    }

    /// One response window during drafting, never a new agenda on every tick.
    /// A filed alternative, including one filed by a delegate, has priority.
    pub(super) fn consider_alternatives(&mut self, id: &OrgId, day: i64) {
        let motions = self.organization_motions(id);
        if !motions.iter().any(|m| m.stage == Stage::Draft && m.opened + 1 == day) { return; }
        let Ok(row) = self.meeting_body(id) else { return };
        let mut proposals = Vec::new();
        for m in motions.iter().filter(|m| m.stage == Stage::Draft && m.opened + 1 == day) {
            if motions.iter().any(|other| other.number != m.number && other.stage.open()
                && other.measure.subject() == m.measure.subject()) { continue; }
            for slot in 0..row.factions().len() {
                if let Some(measure) = self.counteroffer(row, slot, m) {
                    proposals.push((slot, measure));
                    break;
                }
            }
        }
        for (slot, issue) in proposals {
            if let Ok(date) = self.draft_date(id, slot, &issue) {
                self.commit_motion(id, slot, issue, date);
            }
        }
    }
}

