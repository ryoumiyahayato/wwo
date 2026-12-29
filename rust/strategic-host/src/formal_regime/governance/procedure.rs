//! The same statutory roll and clock apply to all alternatives for one article
//! or office. Sponsorship never creates a personal ballot.
use super::*;
use crate::formal_bootstrap::{council::Ballot, market_party::OrgId};
use crate::formal_clock::MINUTES_PER_DAY;

const DRAFT: i64 = 2 * MINUTES_PER_DAY;
const DECISION: i64 = 6 * MINUTES_PER_DAY;

impl GovernmentProposal {
    pub(super) fn same_subject(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Amend(a), Self::Amend(b)) => std::mem::discriminant(a) == std::mem::discriminant(b),
            (Self::Transfer { .. }, Self::Transfer { .. }) => true,
            _ => false,
        }
    }
}

impl Government {
    pub(super) fn end_session(&mut self, reason: &str) {
        if self.motion.take().is_some() { self.last_decision = vec![reason.into()]; }
    }
}

impl GovernmentMotion {
    pub(super) fn alternatives(&self) -> impl Iterator<Item=&Self> {
        std::iter::once(self).chain(self.session.iter().flat_map(|s| s.alternatives.iter()))
    }

    pub(super) fn collective(&self) -> bool {
        self.session.as_ref().is_some_and(|session| !session.seats.is_empty())
    }

    pub(super) fn review_minute(&self) -> i64 { self.introduced_minute.saturating_add(DRAFT) }
    pub(super) fn decision_minute(&self) -> i64 { self.introduced_minute.saturating_add(DECISION) }
    pub(super) fn automatic_minute(&self) -> i64 {
        let lag = if matches!(self.proposal, GovernmentProposal::Amend(_)) { 7 } else { 1 };
        self.decision_minute().saturating_add(lag * MINUTES_PER_DAY)
    }
    pub(super) fn deadline(&self) -> i64 { self.decision_minute().saturating_add(30 * MINUTES_PER_DAY) }

    pub(super) fn drafting(&self, now: i64) -> bool {
        self.session.is_some() && !self.carried() && now < self.review_minute()
    }

    pub(in crate::formal_bootstrap) fn reviewing(&self, now: i64) -> bool {
        self.sponsor.is_some() && !self.carried() && (self.review_minute()..self.decision_minute()).contains(&now)
    }

    pub(super) fn carried(&self) -> bool {
        self.session.as_ref().map_or_else(|| self.majority(), |s| s.locked)
    }

    pub(super) fn tally(&self) -> [u64; 6] {
        let mut out = [self.approvals.len() as u64, self.rejections.len() as u64,
            self.abstentions.len() as u64, self.neutral.len() as u64, 0, self.electorate.len() as u64];
        if let Some(s) = &self.session {
            out[4] = s.vetoes.len() as u64;
            for (slot, weight) in &s.seats {
                out[5] += u64::from(*weight);
                let Some(vote) = s.votes.get(slot) else { continue };
                let index = match vote {
                    Ballot::Support => 0, Ballot::Oppose => 1, Ballot::Abstain => 2,
                    Ballot::Neutral => 3, Ballot::Veto => 4,
                };
                out[index] += u64::from(*weight);
            }
        }
        out
    }

    pub(super) fn majority(&self) -> bool {
        let [yes, _, _, _, veto, total] = self.tally();
        veto == 0 && 2 * yes > total
    }

    pub(super) fn voted(&self, voter: &str) -> bool {
        self.approvals.contains(voter) || self.rejections.contains(voter)
            || self.abstentions.contains(voter) || self.neutral.contains(voter)
            || self.session.as_ref().is_some_and(|s| s.vetoes.contains(voter))
    }

    pub(super) fn register(&mut self, voter: &str, vote: Ballot) {
        self.approvals.remove(voter);
        self.rejections.remove(voter);
        self.abstentions.remove(voter);
        self.neutral.remove(voter);
        if let Some(s) = &mut self.session { s.vetoes.remove(voter); }
        match vote {
            Ballot::Support => { self.approvals.insert(voter.into()); }
            Ballot::Oppose => { self.rejections.insert(voter.into()); }
            Ballot::Abstain => { self.abstentions.insert(voter.into()); }
            Ballot::Neutral => { self.neutral.insert(voter.into()); }
            Ballot::Veto => if let Some(s) = &mut self.session { s.vetoes.insert(voter.into()); }
        }
    }
}

impl InitialWorld {
    fn assembly_seats(&self, id: &OrgId) -> BTreeMap<usize,u32> {
        self.support_weights(id).into_iter().enumerate().filter(|(_, n)| *n > 0).collect()
    }

    // The surviving cabinet can fill a vacant executive. Its members
    // vote as a cabinet, without the sovereign's personal veto.
    pub(super) fn exclusive_signature(&self, gov: &Government) -> bool {
        let Some(m) = &gov.motion else { return false };
        m.proposal.vacancy_electorate(gov.clauses(), gov.cabinet().leader.is_some(),
            gov.cabinet().members().next().is_some()) == motions::Electorate::Ruler
    }

    pub(super) fn can_veto_constitution(&self, id: &OrgId, m: &GovernmentMotion, voter: &str) -> bool {
        m.session.is_some() && m.electorate.contains(voter)
            && self.government_signatory(id.as_str(), voter)
            && self.regime_government(id.as_str()).is_some_and(|g| self.exclusive_signature(g))
    }

    pub(super) fn cast_constitution(&mut self, id: &OrgId, index: usize, voter: &str, vote: Ballot) -> io::Result<()> {
        let raw = id.as_str();
        let gov = self.regime.governance.0.get(raw).ok_or_else(|| invalid("无此政府"))?;
        let head = gov.motion.as_ref().ok_or_else(|| invalid("没有待决提案"))?;
        let m = head.alternatives().nth(index).ok_or_else(|| invalid("替案已撤回"))?;
        if !head.reviewing(self.clock.snapshot().total_minutes)
            || self.political_successor(raw).is_some() || self.population.unit_for_person(voter).is_none()
            || !self.cabinet_age_qualified(raw, voter)
            || self.exclusive_signature(gov) && !self.government_signatory(raw, voter)
            || !m.electorate.contains(voter) || vote == Ballot::Veto && !self.can_veto_constitution(id, m, voter) {
            return Err(invalid("不在审议期，或无本案表决权、否决权"));
        }
        if vote == Ballot::Support && head.alternatives().enumerate()
            .any(|(i, other)| i != index && other.approvals.contains(voter)) {
            return Err(invalid("同一事项只能支持一个方案，请先改投原方案"));
        }
        let g = self.regime.governance.0.get_mut(raw).unwrap();
        let head = g.motion.as_mut().unwrap();
        if head.session.is_none() {
            head.session = Some(Box::default());
            head.introduced_record_count.get_or_insert(g.records.len());
        }
        let motion = if index == 0 { head } else { &mut head.session.as_mut().unwrap().alternatives[index - 1] };
        motion.register(voter, vote);
        Ok(())
    }

    // Policy affinities decide which caucuses will put a personal suggestion
    // on their own agenda. An authorized representative may initiate directly.
    pub(super) fn caucus_accepts(&self, id: &OrgId, slot: usize, p: &GovernmentProposal) -> bool {
        let Ok(row) = self.org_registry.live(id) else { return false };
        let Some(faction) = row.factions().get(slot) else { return false };
        let incumbent = row.ruling_faction() == slot;
        let reform = !incumbent || faction.discontent.get() >= 50;
        match p {
            GovernmentProposal::Transfer { incoming, .. } => {
                let nominee = incoming.leader.as_deref();
                incumbent || nominee.is_none() || nominee == self.faction_chair(id, slot)
                    || nominee.is_some_and(|p| self.participation(id, p).support == Some(slot))
                    || reform && self.government_cabinet(id.as_str()).is_some_and(|cab| cab.leader != incoming.leader)
            }
            GovernmentProposal::Amend(Amendment::Central(CentralDecision::Monarch)
                | Amendment::Head(HeadOfState::Hereditary) | Amendment::Local(LocalGovernance::Gentry)
                | Amendment::Property(PropertySystem::PrivateMarket)) => incumbent || faction.traits.greed.get() > 60,
            GovernmentProposal::Amend(Amendment::Property(PropertySystem::StateControl)
                | Amendment::Central(CentralDecision::VanguardParty)
                | Amendment::Head(HeadOfState::CommitteeNominee)) => incumbent || faction.traits.zeal.get() > 60,
            GovernmentProposal::Amend(_) => reform || faction.traits.gratitude.get() > 60,
        }
    }

    pub(super) fn sponsoring_caucus(&self, id: &OrgId, actor: &str, p: &GovernmentProposal) -> Option<usize> {
        let row = self.org_registry.live(id).ok()?;
        let weights = self.support_weights(id);
        let head = self.regime_government(id.as_str())?.motion.as_ref();
        (0..row.factions().len()).filter(|&slot|
            !head.is_some_and(|m| m.alternatives().any(|a| a.sponsor == Some(slot)))
            && (self.represents_faction(id, slot, actor) || self.caucus_accepts(id, slot, p))).max_by_key(|&slot| (
                self.represents_faction(id, slot, actor), self.participation(id, actor).support == Some(slot),
                weights.get(slot).copied().unwrap_or_default()))
    }

    pub(super) fn file_constitution(&mut self, id: &OrgId, slot: usize, by: &str,
        suggestion: Option<String>, proposal: GovernmentProposal) -> io::Result<()> {
        let raw = id.as_str();
        let gov = self.regime.governance.0.get(raw).ok_or_else(|| invalid("无此政府"))?;
        if self.political_successor(raw).is_some() || slot >= self.org_registry.live(id)?.factions().len()
            || !self.caucus_accepts(id, slot, &proposal)
                && !suggestion.as_deref().is_some_and(|person| self.represents_faction(id,slot,person))
            || by != raw && !self.may_manage_government_motion(raw, gov, by, &proposal) {
            return Err(invalid("不具备宪制议案发起资格"));
        }
        let now = self.clock.snapshot().total_minutes;
        let empty = gov.cabinet().members().next().is_none();
        let collective_transfer = matches!(&proposal, GovernmentProposal::Transfer { path, incoming }
            if empty && !gov.clauses().hereditary_executive() && gov.clauses().permits_transfer(*path)
                && incoming == &Cabinet::default());
        if !collective_transfer { self.check_government_proposal(raw, gov, &proposal)?; }
        let electorate = self.government_electorate(raw, gov.cabinet(), gov.clauses(), &proposal);
        let seats = if electorate.is_empty() && empty && proposal.vacancy_electorate(gov.clauses(), false, false)
            != motions::Electorate::Ruler { self.assembly_seats(id) } else { BTreeMap::new() };
        if electorate.is_empty() && seats.is_empty() || collective_transfer && seats.is_empty()
            || !collective_transfer && !seats.is_empty() && matches!(proposal, GovernmentProposal::Transfer { .. }) {
            return Err(invalid("缺少法定选民，不能用其他权源补票"));
        }
        let mut introduced_minute = now;
        if let Some(first) = &gov.motion {
            if !first.drafting(now) || !proposal.same_subject(&first.proposal) || first.electorate != electorate
                || proposal.vacancy_electorate(gov.clauses(), gov.cabinet().leader.is_some(), !empty)
                    != first.proposal.vacancy_electorate(gov.clauses(), gov.cabinet().leader.is_some(), !empty)
                || first.alternatives().any(|m| m.sponsor == Some(slot) || !collective_transfer && m.proposal == proposal) {
                return Err(invalid("议程已封案，或不属于同一事项的独立替案"));
            }
            introduced_minute = first.introduced_minute;
        }
        let motion = GovernmentMotion {
            proposer: by.into(), sponsor: Some(slot), suggested_by: suggestion,
            proposal, electorate, introduced_minute, approvals: BTreeSet::new(), rejections: BTreeSet::new(),
            neutral: BTreeSet::new(), abstentions: BTreeSet::new(), crisis_reference: None,
            introduced_record_count: Some(gov.records.len()),
            session: Some(Box::new(ConstitutionSession { locked: false, seats, votes: BTreeMap::new(),
                vetoes: BTreeSet::new(), alternatives: Vec::new() })),
        };
        let gov = self.regime.governance.0.get_mut(raw).unwrap();
        if let Some(head) = &mut gov.motion {
            head.session.as_mut().unwrap().alternatives.push(motion);
        } else {
            gov.motion = Some(motion);
        }
        Ok(())
    }
}
