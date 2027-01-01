//! Player and caucus agenda access to the constitutional procedure. A
//! sponsor can introduce a motion but cannot enlarge its legal electorate.
use super::*;
use crate::formal_bootstrap::{council::Ballot, market_party::OrgId};
use crate::formal_clock::MINUTES_PER_DAY;
use crate::org_core::Principal;
#[path="coalition.rs"]
pub(super) mod coalition;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConstitutionCommand {
    action: Action,
    caption: String,
}

impl ConstitutionCommand {
    pub fn label(&self) -> String { self.caption.clone() }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Action {
    Introduce { sponsor: usize, proposal: GovernmentProposal },
    Vote { index: usize, proposal: GovernmentProposal, introduced: i64, vote: Ballot },
    Withdraw { index: usize, slot: usize, introduced: i64 },
    Joint(usize,coalition::Step,coalition::Compact),
}

const ARTICLES: [Amendment; 12] = [
    Amendment::Local(LocalGovernance::Gentry), Amendment::Local(LocalGovernance::ElectedCouncils),
    Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers),
    Amendment::Property(PropertySystem::PrivateMarket), Amendment::Property(PropertySystem::StateControl),
    Amendment::Property(PropertySystem::PublicRationing),
    Amendment::Central(CentralDecision::Monarch), Amendment::Central(CentralDecision::ParliamentaryMajority),
    Amendment::Central(CentralDecision::VanguardParty),
    Amendment::Head(HeadOfState::Hereditary), Amendment::Head(HeadOfState::PeriodicallyElected),
    Amendment::Head(HeadOfState::CommitteeNominee),
];

fn article_name(article: Amendment) -> &'static str {
    match article {
        Amendment::Local(LocalGovernance::Gentry) => "地方士绅治理",
        Amendment::Local(LocalGovernance::ElectedCouncils) => "地方议会选举",
        Amendment::Local(LocalGovernance::WorkersPeasantsSoldiers) => "工农兵地方治理",
        Amendment::Property(PropertySystem::PrivateMarket) => "私有市场",
        Amendment::Property(PropertySystem::StateControl) => "国家统制",
        Amendment::Property(PropertySystem::PublicRationing) => "公共配给",
        Amendment::Central(CentralDecision::Monarch) => "君主决断",
        Amendment::Central(CentralDecision::ParliamentaryMajority) => "议会多数决",
        Amendment::Central(CentralDecision::VanguardParty) => "先锋党领导",
        Amendment::Head(HeadOfState::Hereditary) => "世袭元首",
        Amendment::Head(HeadOfState::PeriodicallyElected) => "定期选举元首",
        Amendment::Head(HeadOfState::CommitteeNominee) => "委员会提名元首",
    }
}

const PATHS: [PowerTransfer; 4] = [
    PowerTransfer::RoyalAppointment, PowerTransfer::Election, PowerTransfer::CommitteeSelection,
    PowerTransfer::NoConfidence,
];

fn transfer(path: PowerTransfer, cabinet: &Cabinet, nominee: &str) -> GovernmentProposal {
    let mut incoming = cabinet.clone();
    if let Some(previous) = incoming.leader.replace(nominee.to_owned()) {
        incoming.ministers.insert(previous);
    }
    incoming.ministers.remove(nominee);
    GovernmentProposal::Transfer { path, incoming }
}

impl InitialWorld {
    fn constitution_subject(&self, proposal: &GovernmentProposal) -> String {
        match proposal {
            GovernmentProposal::Amend(article) => format!("修订 · {}", article_name(*article)),
            GovernmentProposal::Transfer { path, incoming } => {
                let route = match path {
                    PowerTransfer::RoyalAppointment => "王室任命",
                    PowerTransfer::NoConfidence => "不信任案",
                    PowerTransfer::Election => "元首选举",
                    PowerTransfer::CommitteeSelection => "委员会选任",
                };
                let name = incoming.leader.as_deref().and_then(|p| self.person_profile(p).ok())
                    .map_or_else(|| "派系集体履职".into(), |p| p.name);
                format!("{route} · {name}")
            }
        }
    }


    fn motion_line(&self, m: &GovernmentMotion) -> String {
        let author = m.sponsor.map_or_else(|| "旧议案".into(), |s| format!("第{}派", s + 1));
        let [yes,no,abstain,neutral,veto,total] = m.tally();
        format!("{author} · {} · 支持 {yes} · 反对 {no} · 弃权 {abstain} · 中立 {neutral} · 否决 {veto} · 法定 {total}",
            self.constitution_subject(&m.proposal))
    }

    pub fn constitution_summary(&self, id: &OrgId) -> Vec<String> {
        let Some(gov) = self.regime_government(id.as_str()) else { return vec![] };
        let law = gov.clauses();
        let mut lines = vec![
            format!("{} · {} · {}", law.regime_name().label(),
                article_name(Amendment::Central(law.central)), article_name(Amendment::Head(law.head))),
            format!("{} · {}", article_name(Amendment::Local(law.local)), article_name(Amendment::Property(law.property))),
        ];
        if let Some(summary)=self.describe_joint(id,gov){lines.push(summary);}
        if let Some(term) = &gov.regency {
            let (year, month, day) = term.majority;
            let name = self.person_profile(&term.holder).map_or_else(|_| term.holder.clone(), |p| p.name);
            let signer = match self.government_mandate(id.as_str()) {
                Some(m) if m.control > 0 && m.signatory.is_none() => "大臣会议临时代理".to_owned(),
                Some(m) => m.signatory.and_then(|p| self.person_profile(p).ok())
                    .map_or_else(|| "暂不能签署".to_owned(), |p| p.name),
                None => "职权已终止".to_owned(),
            };
            lines.push(format!("在位君主 {name} · 摄政 {signer} · 法定成年日 {year}年{month}月{day}日"));
        }
        if gov.deferred_succession {
            lines.push("换届待办 · 本轮议程结束后优先核对任期和空缺".into());
        }
        if let Some(m) = &gov.motion {
            let franchise = if m.collective() { "无具名选民，按派系支持份额" } else {
                match m.proposal.vacancy_electorate(law, gov.cabinet().leader.is_some(), gov.cabinet().members().next().is_some()) {
                    motions::Electorate::Cabinet => "在任内阁",
                    motions::Electorate::Ruler => "君主",
                    motions::Electorate::Residents => "成年居民",
                    motions::Electorate::WorkerDelegates => "工农兵代表",
                }
            };
            let now = self.clock.snapshot().total_minutes;
            let stage = if m.carried() { "已通过，待执行" } else if m.drafting(now) { "起草中，允许替案" }
                else if m.reviewing(now) { "审议中，可改票" } else { "已封案，待计票" };
            lines.push(format!("{stage} · {franchise} · 须过半且无有效否决"));
            let date = |t: i64| format!("第{}日 {:02}时{:02}分", t / MINUTES_PER_DAY, t % MINUTES_PER_DAY / 60, t % 60);
            lines.push(format!("{}开始审议 · {}锁案", date(m.review_minute()), date(m.decision_minute())));
            lines.push(format!("{}执行 · {}届满", date(m.automatic_minute()), date(m.deadline())));
            for item in m.alternatives() { lines.push(self.motion_line(item)); }
            if m.carried() && now >= m.automatic_minute() {
                lines.push("待执行 · 任职资格、法定交接条件或受任主体暂不具备".into());
            }
        } else if gov.cabinet().leader.as_deref().is_some_and(|p| self.in_custody(p)) {
            lines.push("签署人被俘，组织临时代办。原任期及既有委托仍按登记处理".into());
        } else if law.head == HeadOfState::PeriodicallyElected && self.executive_vacant(id.as_str(), gov)
            && gov.cabinet().leader.is_some() {
            lines.push("正任空缺，代理继续签署。补选无需等待原任期届满".into());
        } else if gov.cabinet().leader.is_none() && gov.regency.is_none() {
            match self.org_registry.office(id).and_then(|o| o.incumbent.as_ref()) {
                Some(Principal::Faction(slot)) => lines.push(format!("第{}派经多数推举，集体行使首长职权", slot + 1)),
                _ => lines.push("首长空缺期间由组织维持行政，个人任职仍须满足现行条款".into()),
            }
        }
        lines.extend(gov.last_decision.iter().cloned());
        lines
    }

    pub fn constitution_options(&self, id: &OrgId) -> Vec<ConstitutionCommand> {
        let raw = id.as_str();
        let Some(gov) = self.regime.governance.0.get(raw) else { return Vec::new() };
        if !self.personal_signature_available(&self.player) || self.political_successor(raw).is_some() { return Vec::new(); }
        let player = &self.player;
        let cabinet = gov.cabinet();
        let now = self.clock.snapshot().total_minutes;
        let mut cmds = self.joint_options(id);
        let mut push = |action, caption| cmds.push(ConstitutionCommand { action, caption });
        if let Some(head) = &gov.motion {
            for (index, m) in head.alternatives().enumerate() {
                let introduced = head.introduced_minute;
                let subject = self.constitution_subject(&m.proposal);
                if head.reviewing(now) && self.may_cast_constitution(raw, gov, m, player) {
                    for vote in Ballot::ALL {
                        if vote == Ballot::Veto && !self.can_veto_constitution(id, m, player) { continue; }
                        if vote == Ballot::Support && head.alternatives().enumerate()
                            .any(|(i, other)| i != index && other.approvals.contains(player)) { continue; }
                        push(Action::Vote { index, proposal: m.proposal.clone(), introduced, vote },
                            format!("{} · {subject}", vote.label()));
                    }
                }
                if head.drafting(now) {
                    if let Some(slot) = m.sponsor.filter(|&s| self.represents_faction(id, s, player)) {
                        push(Action::Withdraw { index, slot, introduced }, format!("撤回第{}派 · {subject}",slot+1));
                    }
                }
            }
            if !head.drafting(now) { return cmds; }
        }
        let slots = self.org_registry.live(id).map_or(0, |r| r.factions().len());
        let local = self.eligible_resident(raw, cabinet, player)
            || cabinet.contains(player) && self.cabinet_age_qualified(raw, player);
        if !local && !(0..slots).any(|s| self.represents_faction(id,s,player)) { return cmds; }
        let law = gov.clauses();
        let mut proposals: Vec<_> = ARTICLES.into_iter().filter(|a| law.amended(*a) != law
                && !(gov.deferred_succession && gov.motion.is_none()))
            .map(GovernmentProposal::Amend).collect();
        let mut candidates: BTreeSet<_> = cabinet.members().collect();
        candidates.insert(player.as_str());
        candidates.extend((0..slots).filter_map(|s| self.faction_chair(id, s)));
        for path in PATHS.into_iter().filter(|&p| law.permits_transfer(p)) {
            proposals.extend(candidates.iter().map(|person| transfer(path, cabinet, person)));
        }
        for proposal in proposals {
            if self.check_government_proposal(raw, gov, &proposal).is_err() { continue; }
            if let Some(first) = &gov.motion {
                if !proposal.same_subject(&first.proposal) || first.alternatives().any(|m| m.proposal == proposal)
                    || first.proposal.electorate_under(law) != proposal.electorate_under(law) { continue; }
            }
            if self.government_electorate(raw, cabinet, law, &proposal).is_empty()
                && (cabinet.members().next().is_some() || proposal.electorate_under(law) == motions::Electorate::Ruler
                    || matches!(proposal, GovernmentProposal::Transfer { .. })) { continue; }
            for slot in 0..slots {
                if gov.motion.as_ref().is_some_and(|m| m.alternatives().any(|a| a.sponsor == Some(slot))) { continue; }
                let representative = self.represents_faction(id, slot, player);
                if !representative && (!local || !self.caucus_accepts(id, slot, &proposal)) { continue; }
                let mode = if representative { "代表" } else { "争取背书 · " };
                push(Action::Introduce { sponsor: slot, proposal: proposal.clone() },
                    format!("{mode}第{}派 · {}", slot + 1, self.constitution_subject(&proposal)));
            }
        }
        cmds
    }

    pub fn issue_constitution_command(&mut self, id: &OrgId, command: ConstitutionCommand) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.constitution_options(id).contains(&command) { return Err(invalid("宪制提案或表决资格已变更")); }
        let actor = self.player.clone();
        match command.action {
            Action::Joint(i,step,c)=>self.sign_joint(id,i,step,c,Some(actor)),
            Action::Introduce { sponsor, proposal } => {
                let raw = id.as_str();
                let gov = self.regime_government(raw).ok_or_else(|| invalid("无此政府"))?;
                // Only the actual officer can fulfil a personal nomination
                // commitment. A resident's endorsed referral is filed by the body.
                let by = if self.may_manage_government_motion(raw,gov,&actor,&proposal) { &actor } else { raw };
                self.file_constitution(id, sponsor, by, Some(actor.clone()), proposal)
            }
            Action::Vote { index, vote, .. } => self.cast_constitution(id, index, &actor, vote),
            Action::Withdraw { index, .. } => self.withdraw_constitution(id.as_str(), index, &actor),
        }
    }
}

impl InitialWorld {
    fn constitution_preference(&self, id: &OrgId, gov: &Government, voter: &str,
        proposal: &GovernmentProposal, sponsor: Option<usize>) -> Ballot {
        let stance = self.participation(id, voter);
        let caucus = sponsor.zip(stance.support).map(|(bloc,affinity)| bloc == affinity);
        let cabinet = gov.cabinet();
        let serving = cabinet.contains(voter);
        let worker = self.work.contract(&self.work_opening, voter).is_some()
            || self.service.named_target(voter).is_some();
        let favors = match proposal {
            GovernmentProposal::Transfer { incoming, .. } => {
                let Some(nominee) = incoming.leader.as_deref() else { return Ballot::Oppose };
                if nominee == voter { return Ballot::Support; }
                if cabinet.leader.as_deref() == Some(voter) || serving && !incoming.contains(voter) {
                    return Ballot::Oppose;
                }
                if let (Some(own), Some(theirs)) = (stance.support, self.participation(id, nominee).support) {
                    return if own == theirs { Ballot::Support } else { Ballot::Oppose };
                }
                cabinet.leader.is_none() || serving && incoming.contains(voter)
                    || cabinet.contains(nominee) && self.character_resources(nominee)
                        .is_some_and(|r| r.reputation > r.exposure)
            }
            GovernmentProposal::Amend(Amendment::Local(local)) => match local {
                LocalGovernance::ElectedCouncils => !serving || gov.clauses().central == CentralDecision::ParliamentaryMajority,
                LocalGovernance::WorkersPeasantsSoldiers => worker,
                LocalGovernance::Gentry => serving && !worker,
            },
            GovernmentProposal::Amend(Amendment::Central(central)) => match central {
                CentralDecision::Monarch => cabinet.leader.as_deref() == Some(voter),
                CentralDecision::ParliamentaryMajority => !serving || cabinet.ministers.contains(voter),
                CentralDecision::VanguardParty => stance.joined.is_some(),
            },
            GovernmentProposal::Amend(Amendment::Head(head)) => match head {
                HeadOfState::PeriodicallyElected => !serving,
                HeadOfState::Hereditary => cabinet.leader.as_deref() == Some(voter),
                HeadOfState::CommitteeNominee => cabinet.ministers.contains(voter),
            },
            GovernmentProposal::Amend(Amendment::Property(property)) => match property {
                PropertySystem::PrivateMarket => !worker && !serving,
                PropertySystem::StateControl => serving,
                PropertySystem::PublicRationing => worker,
            },
        };
        // A partisan who would personally lose from the caucus position
        // attends but abstains. An uncommitted observer stays neutral.
        if caucus.is_some_and(|agrees| agrees != favors) { Ballot::Abstain }
        else if favors { Ballot::Support }
        else if serving || worker || caucus.is_some() || stance.joined.is_some() { Ballot::Oppose }
        else { Ballot::Neutral }
    }


    fn decide_constitution(&self, id: &OrgId, gov: &Government, first: &GovernmentMotion)
        -> (Option<GovernmentMotion>, Vec<String>) {
        if self.exclusive_signature(gov) && !first.electorate.iter().any(|p| self.government_signatory(id.as_str(), p)) {
            return (None, vec!["法定签署人已失去实控，本案未能形成决定".into()]);
        }
        let mut ballot: Vec<_> = first.alternatives().cloned().collect();
        for m in &mut ballot {
            if let Some(session) = m.session.as_mut() {
                session.alternatives.clear();
                session.vetoes.retain(|p| self.government_signatory(id.as_str(), p));
            }
        }
        // Membership is one franchise, never an extra vote on top of a
        // cabinet, worker or resident ballot. Only one alternative per voter.
        if first.collective() {
            let seats = self.support_weights(id);
            for m in &mut ballot {
                let s = m.session.as_mut().unwrap();
                s.seats = seats.iter().copied().enumerate().collect();
            }
            for slot in 0..seats.len() {
                let preferred = ballot.iter().enumerate().filter(|(_,m)|
                    m.sponsor == Some(slot) || self.caucus_accepts(id, slot, &m.proposal))
                    .max_by_key(|(_,m)| (m.sponsor == Some(slot), m.sponsor.and_then(|n| seats.get(n)).copied()))
                    .map(|(i,_)|i);
                for (i,m) in ballot.iter_mut().enumerate() {
                    let vote = if Some(i) == preferred { Ballot::Support }
                        else if !self.caucus_accepts(id, slot, &m.proposal) { Ballot::Oppose }
                        else { Ballot::Neutral };
                    m.session.as_mut().unwrap().votes.insert(slot, vote);
                }
            }
        } else {
            for voter in &first.electorate {
                if self.population.unit_for_person(voter).is_none()
                    || gov.cabinet().contains(voter) && !self.cabinet_age_qualified(id.as_str(), voter) {
                    for m in &mut ballot {
                        m.register(voter, Ballot::Neutral);
                        m.neutral.remove(voter);
                        m.electorate.remove(voter);
                    }
                    continue;
                }
                // A move, loss of employment or capture bars a new ballot.
                // Keep the original roll and any instruction lawfully cast.
                if *voter == self.player || !self.may_cast_constitution(id.as_str(), gov, first, voter) { continue; }
                let mut backed = ballot.iter().any(|m| m.approvals.contains(voter));
                for m in &mut ballot {
                    if m.voted(voter) { continue; }
                    let mut vote = self.constitution_preference(id, gov, voter, &m.proposal, m.sponsor);
                    if vote == Ballot::Support {
                        if backed { vote = Ballot::Neutral; }
                        backed = true;
                    }
                    if vote == Ballot::Oppose && self.can_veto_constitution(id, m, voter)
                        && matches!(m.proposal, GovernmentProposal::Amend(Amendment::Head(_))) {
                        vote = Ballot::Veto;
                    }
                    m.register(voter, vote);
                }
            }
        }
        let mut report = Vec::new();
        let mut winner = None;
        for mut m in ballot {
            let disposition = if m.majority() && winner.is_none() {
                if let Some(s) = &mut m.session { s.locked = true; }
                winner = Some(m.clone());
                "通过"
            } else if m.tally()[4] > 0 { "遭否决" } else { "未获多数" };
            report.push(format!("{disposition} · {}", self.motion_line(&m)));
        }
        (winner, report)
    }

    fn review_constitution(&mut self, id: &OrgId) -> io::Result<()> {
        let raw = id.as_str();
        let gov = &self.regime.governance.0[raw];
        let Some(m) = gov.motion.as_ref() else { return Ok(()) };
        let now = self.clock.snapshot().total_minutes;
        if now < m.decision_minute() { return Ok(()); }
        if !m.carried() {
            if m.sponsor.is_none() {
                self.regime.governance.0.get_mut(raw).unwrap().end_session("原议案未获派系背书，无法列案");
                self.refresh_crisis_reform_choices();
                return Ok(());
            }
            let (winner, lines) = self.decide_constitution(id, gov, m);
            let gov = self.regime.governance.0.get_mut(raw).unwrap();
            gov.motion = winner;
            gov.last_decision = lines;
            self.refresh_crisis_reform_choices();
        }
        let gov = &self.regime.governance.0[raw];
        let Some(m) = gov.motion.as_ref() else { return Ok(()) };
        if !m.carried() || now < m.automatic_minute() { return Ok(()); }
        let successor = match &m.proposal {
            GovernmentProposal::Transfer { incoming, .. } => incoming.leader.as_deref(),
            _ => None,
        };
        let executor = std::iter::once(m.proposer.as_str()).chain(gov.cabinet().members()).chain(successor)
            .find(|&actor| self.may_manage_government_motion(raw, gov, actor, &m.proposal)
                || self.may_complete_vacancy_transfer(raw, gov, actor, m)).map(str::to_owned);
        // The office implements a binding decision even if every cabinet member
        // has departed. There is no second vote or test of political control.
        if (now <= m.deadline() || m.session.is_none()) && (m.collective() || self.check_government_proposal(raw, gov, &m.proposal).is_ok()) {
            let agent = executor.as_deref().unwrap_or(raw);
            self.apply_carried_change(raw, agent)?;
            self.regime.governance.0.get_mut(raw).unwrap().last_decision.push("已按期执行".into());
        } else if now >= m.deadline() {
            let g = self.regime.governance.0.get_mut(raw).unwrap();
            g.motion = None;
            g.last_decision.push("执行期限届满 · 受任者或法定交接条件缺失，保留现任及原条款".into());
            self.refresh_crisis_reform_choices();
        }
        Ok(())
    }

    fn convene_succession(&mut self, id: &OrgId) -> io::Result<()> {
        let raw = id.as_str();
        let gov = &self.regime.governance.0[raw];
        let law = gov.clauses();
        if gov.regency.is_some() || law.hereditary_executive() && !self.vacant_royal_ministry(raw, gov) {
            return Ok(());
        }
        let Some(path) = PATHS.into_iter().find(|&p| law.permits_transfer(p)
            && (p != PowerTransfer::Election || self.elected_term_elapsed(gov).is_some())) else { return Ok(()) };
        let cabinet = gov.cabinet();
        let eligible = |p: &str| self.personal_signature_available(p) && self.eligible_resident(raw, cabinet, p);
        let mut candidates: BTreeSet<_> = cabinet.members().filter(|p| eligible(p)).collect();
        if path == PowerTransfer::RoyalAppointment {
            if let Some(Principal::Person(previous)) = self.org_registry.office(id).and_then(|o| o.predecessor.as_ref()) {
                candidates.remove(previous.as_str());
            }
            if candidates.is_empty() { return Ok(()); }
        }
        // All nominees on this path face the same franchise. An unavailable
        // cabinet cannot exhaust a resident roll or convert it to bloc votes.
        let roll = self.government_electorate(raw, cabinet, law,
            &GovernmentProposal::Transfer { path, incoming: Cabinet::default() });
        let collective = roll.is_empty() && cabinet.members().next().is_none();
        if roll.is_empty() && !collective { return Ok(()); }
        if candidates.is_empty() {
            candidates.extend(roll.iter().map(String::as_str).filter(|p| *p != self.player.as_str() && eligible(p)));
        }
        let support = self.support_weights(id);
        if !collective && path != PowerTransfer::RoyalAppointment {
            candidates.extend((0..support.len()).filter_map(|s| self.faction_chair(id, s))
                .filter(|p| *p != self.player.as_str() && eligible(p)));
        }
        let mut slots: Vec<_> = (0..support.len()).collect();
        slots.sort_by_key(|&slot| std::cmp::Reverse(support[slot]));
        let mut alternatives = Vec::new();
        for slot in slots {
            if self.represents_faction(id, slot, &self.player) { continue; }
            let proposal = if collective {
                // Equal unopposed blocs can coalesce behind a single
                // caretaker succession. A dissatisfied bloc can challenge.
                if !alternatives.is_empty() && self.org_registry.live(id)?.factions()[slot].discontent.get() == 0 {
                    continue;
                }
                GovernmentProposal::Transfer { path, incoming: Cabinet::default() }
            } else {
                // A refusal by one caucus leaves that nominee available to
                // the others. Only an endorsed alternative reserves a name.
                let chair = self.faction_chair(id, slot);
                let candidate = candidates.iter().copied().filter_map(|person| {
                    let proposal = transfer(path, cabinet, person);
                    if !self.caucus_accepts(id, slot, &proposal)
                        || self.check_government_proposal(raw, gov, &proposal).is_err() { return None; }
                    let rank = (chair == Some(person), self.participation(id,person).support == Some(slot),
                        self.character_resources(person).map_or(0, |r| r.reputation.saturating_sub(r.exposure)),
                        cabinet.leader.as_deref() == Some(person));
                    Some((rank, person, proposal))
                }).max_by_key(|(rank, _, _)| *rank);
                let Some((_, nominee, proposal)) = candidate else { continue };
                candidates.remove(nominee);
                proposal
            };
            alternatives.push((slot, proposal));
            // Leave room for independent endorsements and avoid a mandatory
            // all-bloc split on an empty personal roll.
            if alternatives.len() == 2 { break; }
        }
        for (slot, proposal) in alternatives {
            self.file_constitution(id, slot, raw, None, proposal)?;
        }
        Ok(())
    }

    fn elected_term_elapsed(&self, gov: &Government) -> Option<i64> {
        if gov.clauses().head != HeadOfState::PeriodicallyElected { return None; }
        // A new franchise has no completed election to date a full term
        // from. Unfilled mandates retry on the normal monthly vacancy cycle.
        let Some(since) = gov.elected_since() else { return Some(self.clock.current_day()); };
        let elapsed = self.clock.snapshot().total_minutes.saturating_sub(since);
        (elapsed >= motions::ELECTED_TERM).then_some((elapsed - motions::ELECTED_TERM) / MINUTES_PER_DAY)
    }

    pub(in crate::formal_bootstrap) fn advance_constitutions(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let governments: Vec<_> = self.regime.governance.0.iter().filter_map(|(raw, gov)| {
            if self.political_successor(raw).is_some() { return None; }
            // A named deputy can still sign after the incumbent dies. This
            // does not turn the deputy's appointment into a permanent term.
            let vacancy = (day == 1 || day % 30 == 0) && self.executive_vacant(raw, gov);
            let election = self.elected_term_elapsed(gov).is_some_and(|days| days % 30 == 0);
            // A change of ministry cannot discharge a due presidential election.
            let covered = gov.motion.as_ref().is_some_and(|m| matches!(m.proposal,
                GovernmentProposal::Transfer { path, .. } if path == PowerTransfer::Election
                    || !election && !gov.deferred_succession));
            let waiting = (vacancy || election || gov.deferred_succession) && !covered;
            (gov.motion.is_some() || waiting).then(|| (raw.clone(), gov.motion.is_some(), waiting))
        }).collect();
        for (raw, pending, waiting) in governments {
            let id = OrgId::new(&raw)?;
            if pending { self.review_constitution(&id)?; }
            // Finish the existing debate and any binding publication first.
            // Consume the reservation once, even if no lawful candidate exists.
            let gov = self.regime.governance.0.get_mut(&raw).unwrap();
            let waiting = waiting || gov.deferred_succession && gov.motion.is_none();
            gov.deferred_succession = waiting && gov.motion.is_some();
            if waiting && gov.motion.is_none() {
                let gov = &self.regime.governance.0[&raw];
                if self.executive_vacant(&raw, gov) || self.elected_term_elapsed(gov).is_some() {
                    self.convene_succession(&id)?;
                }
            }
        }
        Ok(())
    }
}
