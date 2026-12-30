use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn validate_governance(&self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        for org in self.government_roster().filter(|org| org.opening_polity_id.is_some()) {
            if !self.regime.governance.0.contains_key(&org.identity.id) { return Err(invalid("missing opening government articles")); }
        }
        let mut serving = BTreeSet::new();
        for (id, gov) in &self.regime.governance.0 {
            let org = self.political_organization(id).ok_or_else(|| invalid("articles refer to an unregistered government"))?;
            let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
            let sponsors = gov.motion.iter().flat_map(GovernmentMotion::alternatives).chain(gov.records.iter().filter_map(|record| {
                if let GovernmentAction::Ratified { motion, .. } = &record.action { Some(motion) } else { None }
            })).filter_map(|motion| motion.sponsor);
            for slot in sponsors {
                if !self.org_registry.get(&key).is_ok_and(|row| slot < row.factions().len()) {
                    return Err(invalid("constitutional proposal has no registered sponsor"));
                }
            }
            if gov.founded_minute != org.founded_minute || !gov.founding_cabinet.valid()
                || gov.founding_cabinet.members().any(|p| !self.identities.contains_key(p)) {
                return Err(invalid("invalid founding government"));
            }
            if let Some(polity) = org.opening_polity_id.as_deref().and_then(|p| p.strip_prefix("state:")) {
                if gov.founding_clauses != GovernanceClauses::opening(polity) || gov.founding_cabinet != self.founding_cabinet(polity)? {
                    return Err(invalid("government founding facts differ from opening"));
                }
            } else {
                let parent = org.predecessor.as_ref().and_then(|parent| self.regime.governance.0.get(parent))
                    .ok_or_else(|| invalid("competing government lacks a predecessor"))?;
                let mut articles = parent.founding_clauses;
                let mut found = false;
                for record in &parent.records {
                    match &record.action {
                        GovernmentAction::Ratified { resulting_clauses, .. } => articles = *resulting_clauses,
                        GovernmentAction::Defection { to, .. } if to == id && record.minute == gov.founded_minute => {
                            found = true;
                            break;
                        }
                        _ => (),
                    }
                }
                if !found || articles != gov.founding_clauses { return Err(invalid("invalid inherited government articles")); }
            }
            let mut prior = gov.founded_minute;
            let mut clauses = gov.founding_clauses;
            let mut cabinet = &gov.founding_cabinet;
            for (index, record) in gov.records.iter().enumerate() {
                if !(prior..=now).contains(&record.minute) { return Err(invalid("government chronology exceeds the world clock")); }
                match &record.action {
                    GovernmentAction::Ratified { motion, enacted_by, resulting_clauses, name_before, name_after } => {
                        self.validate_recorded_motion(id, gov, motion, index, record.minute)?;
                        let alive = |person: &str| self.population.death_minute(person).is_none_or(|death| death >= record.minute);
                        let vacancy_successor = matches!(&motion.proposal, GovernmentProposal::Transfer { incoming, .. }
                            if incoming.leader.as_deref() == Some(enacted_by)
                                && (!cabinet.members().any(alive) && motion.electorate.contains(enacted_by)
                                    || cabinet.leader.as_ref().is_none_or(|person| !alive(person))
                                        && self.population.known_dead(&motion.proposer)
                                        && self.population.death_minute(&motion.proposer).is_none_or(|death| death <= record.minute)));
                        let publication = enacted_by == id && record.minute >= motion.automatic_minute()
                            && (motion.session.is_some() || cabinet.members().next().is_none());
                        if motion.session.is_some() && (!(motion.automatic_minute()..=motion.deadline()).contains(&record.minute)
                            || motion.alternatives().count() != 1) {
                            return Err(invalid("constitutional execution outside publication period"));
                        }
                        if !cabinet.contains(enacted_by) && !vacancy_successor && !publication || !motion.carried()
                            || self.population.death_minute(enacted_by).is_some_and(|death| death < record.minute) {
                            return Err(invalid("ratification has no valid mandate"));
                        }
                        let before = clauses;
                        match &motion.proposal {
                            GovernmentProposal::Amend(article) => clauses = clauses.amended(*article),
                            GovernmentProposal::Transfer { incoming, .. } => {
                                if incoming.members().any(|person| !alive(person)) {
                                    return Err(invalid("incoming cabinet contains a deceased nominee"));
                                }
                                cabinet = incoming;
                            }
                        }
                        if before.regime_name() != *name_before || clauses != *resulting_clauses || clauses.regime_name() != *name_after {
                            return Err(invalid("regime name or articles disagree with ratification"));
                        }
                    }
                    GovernmentAction::Defection { to, remaining } => {
                        let rival = self.regime.governance.0.get(to).ok_or_else(|| invalid("missing opposing cabinet"))?;
                        if self.political_organization(to).and_then(|o| o.predecessor.as_deref()) != Some(id)
                            || rival.founded_minute != record.minute || !remaining.valid()
                            || remaining.leader.as_ref() != cabinet.leader.as_ref().filter(|p| !rival.founding_cabinet.contains(p))
                            || remaining.ministers != cabinet.ministers.iter().filter(|p| !rival.founding_cabinet.contains(p)).cloned().collect() {
                            return Err(invalid("defection and cabinet appointments disagree"));
                        }
                        cabinet = remaining;
                    }
                    GovernmentAction::HeadSuccession { remaining, relinquished } => {
                        if let Some(former) = relinquished {
                            let delegation = gov.records[..index].iter().enumerate().rev()
                                .find_map(|(i, record)| match &record.action {
                                    GovernmentAction::HeadSuccession { remaining: held, relinquished } => {
                                        Some(relinquished.is_none() && held.leader == cabinet.leader
                                            && gov.cabinet_after(i).leader.as_ref() == Some(former))
                                    }
                                    GovernmentAction::Ratified { motion, .. }
                                        if matches!(motion.proposal, GovernmentProposal::Transfer { .. }) => Some(false),
                                    _ => None,
                                });
                            if cabinet != remaining || cabinet.leader.is_none() || !cabinet.ministers.contains(former)
                                || delegation != Some(true) {
                                return Err(invalid("辞职记录缺少仍然有效的原委托"));
                            }
                        }
                        let mut members = cabinet.members().map(str::to_owned).collect::<BTreeSet<_>>();
                        if let Some(incoming) = &remaining.leader {
                            let known = self.identities.contains_key(incoming)
                                && self.population.death_minute(incoming).is_none_or(|death| death >= record.minute);
                            if !known || !members.remove(incoming) && !(clauses.hereditary_executive()
                                && self.inherits_vacant_crown(id, gov, index, incoming)) {
                                return Err(invalid("unregistered successor or non-cabinet nominee"));
                            }
                        }
                        if !remaining.valid() || remaining.ministers != members
                            || remaining == cabinet && relinquished.is_none() {
                            return Err(invalid("head succession changed unrelated offices"));
                        }
                        cabinet = remaining;
                    }
                    GovernmentAction::Vacated { deceased, remaining } => {
                        if !cabinet.contains(deceased) || !remaining.valid()
                            || !self.population.known_dead(deceased)
                            || self.population.death_minute(deceased).is_some_and(|death| death > record.minute)
                            || remaining.leader.as_ref() != cabinet.leader.as_ref().filter(|person| *person != deceased)
                            || remaining.ministers != cabinet.ministers.iter().filter(|person| *person != deceased).cloned().collect() {
                            return Err(invalid("government vacancy does not match a recorded death"));
                        }
                        cabinet = remaining;
                    }
                }
                prior = record.minute;
            }
            if let Some(head) = &gov.motion {
                let mut parties = BTreeSet::new();
                let mut votes = BTreeSet::new();
                let mut variants = Vec::new();
                for m in head.alternatives() {
                    self.validate_recorded_motion(id, gov, m, gov.records.len(), now)?;
                    if !parties.insert(m.sponsor) || !m.proposal.same_subject(&head.proposal)
                        || m.introduced_minute != head.introduced_minute || m.electorate != head.electorate
                        || m.collective() != head.collective() || m.carried() != head.carried()
                        || m.approvals.iter().any(|p| !votes.insert(p))
                        || m.proposal.vacancy_electorate(clauses, cabinet.leader.is_some(), cabinet.members().next().is_some())
                            != head.proposal.vacancy_electorate(clauses, cabinet.leader.is_some(), cabinet.members().next().is_some())
                        || !variants.is_empty() && (m.session.is_none() || m.alternatives().count() != 1
                            || m.carried() || variants.contains(&&m.proposal)
                                && !(m.collective() && matches!(m.proposal,GovernmentProposal::Transfer { .. }))) {
                        return Err(invalid("conflicting constitutional alternatives"));
                    }
                    variants.push(&m.proposal);
                }
            }
            if self.political_successor(id).is_none() && cabinet.members().any(|p| !serving.insert(p)) {
                return Err(invalid("person serves in conflicting cabinets"));
            }
        }
        Ok(())
    }

    fn validate_recorded_motion(&self, id: &str, gov: &Government, motion: &GovernmentMotion, before: usize, end: i64) -> io::Result<()> {
        let cursor = motion.introduced_record_count.unwrap_or(before);
        if cursor > before || cursor < before && (!motion.carried()
            || motion.introduced_minute > gov.records[cursor].minute
            || gov.records[cursor..before].iter().any(|record| !matches!(record.action,
                GovernmentAction::Vacated { .. } | GovernmentAction::Defection { .. } | GovernmentAction::HeadSuccession { .. }))) {
            return Err(invalid("government motion refers to an invalid authorization history"));
        }
        let start = if cursor == 0 { gov.founded_minute } else { gov.records[cursor - 1].minute };
        self.validate_motion(id, motion, gov, cursor, start, end)
    }

    fn validate_motion(&self, id: &str, motion: &GovernmentMotion, gov: &Government, cursor: usize, start: i64, end: i64) -> io::Result<()> {
        let cabinet = gov.cabinet_after(cursor);
        let clauses = gov.clauses_after(cursor);
        let minute = motion.introduced_minute;
        let existed = |person: &str| self.identities.contains_key(person)
            && self.population.death_minute(person).is_none_or(|death| death >= minute)
            && self.runtime_people.get(person).and_then(|row| row.born_day).is_none_or(|birth| i64::from(birth) <= minute / crate::formal_clock::MINUTES_PER_DAY);
        let has_cabinet = cabinet.members().any(existed);
        let has_leader = cabinet.leader.as_ref().is_some_and(|person| existed(person));
        let vacancy_proposer = !has_cabinet
            && matches!(&motion.proposal, GovernmentProposal::Transfer { incoming, .. }
                if incoming.leader.as_deref() == Some(motion.proposer.as_str()))
            && motion.electorate.contains(&motion.proposer);
        let institutional = motion.proposer == id && motion.session.is_some() && motion.sponsor.is_some();
        if let Some(s) = &motion.session {
            let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
            let row = self.org_registry.get(&key)?;
            if motion.sponsor.is_none() || motion.introduced_record_count.is_none()
                || s.locked && (!motion.majority() || end < motion.decision_minute() || !s.alternatives.is_empty())
                || !s.locked && !s.votes.is_empty()
                || s.seats.keys().any(|&slot| slot >= row.factions().len()) || s.seats.values().any(|&n| n == 0)
                || s.votes.iter().any(|(slot,vote)| !s.seats.contains_key(slot) || *vote == crate::formal_bootstrap::council::Ballot::Veto)
                || !s.vetoes.is_subset(&motion.electorate) || s.vetoes.iter().any(|p|
                    Some(p) != cabinet.leader.as_ref() || motion.proposal.electorate_under(clauses) != motions::Electorate::Ruler
                    || [&motion.approvals,&motion.rejections,&motion.abstentions,&motion.neutral].iter().any(|v| v.contains(p)))
                || end < motion.review_minute() && motion.electorate.iter().any(|p| motion.voted(p))
                || motion.collective() && (has_cabinet || !motion.electorate.is_empty() || !institutional
                    || s.seats.len() != row.factions().len()
                    || motion.proposal.vacancy_electorate(clauses,false,false) == motions::Electorate::Ruler) {
                return Err(invalid("invalid caucus mandate, vote or decision time"));
            }
        }
        if !(start..=end).contains(&minute) || !institutional && (!existed(&motion.proposer) || !cabinet.contains(&motion.proposer) && !vacancy_proposer)
            || motion.electorate.is_empty() && !motion.collective() || motion.electorate.iter().any(|p| !existed(p))
            || !motion.approvals.is_subset(&motion.electorate)
            || !motion.rejections.is_subset(&motion.electorate)
            || !motion.rejections.is_disjoint(&motion.approvals)
            || !motion.abstentions.is_subset(&motion.electorate)
            || !motion.neutral.is_subset(&motion.electorate)
            || !motion.neutral.is_disjoint(&motion.abstentions)
            || [&motion.approvals, &motion.rejections].iter().any(|votes|
                !votes.is_disjoint(&motion.abstentions) || !votes.is_disjoint(&motion.neutral))
            || motion.suggested_by.as_ref().is_some_and(|person| !existed(person) || motion.sponsor.is_none())
            || motion.session.is_none() && motion.rejections.len() > motion.electorate.len() / 2
            || motion.crisis_reference.as_ref().is_some_and(|reference| {
                !reference.strip_prefix("dynamic_crisis:")
                    .and_then(|id| id.parse::<u64>().ok()).is_some_and(|id| id > 0)
                    || !matches!(motion.proposal,
                        GovernmentProposal::Amend(Amendment::Central(CentralDecision::ParliamentaryMajority)
                            | Amendment::Local(LocalGovernance::ElectedCouncils)))
            }) {
            return Err(invalid("invalid politicians, electorate or dates on government proposal"));
        }
        let electorate = motion.proposal.vacancy_electorate(clauses, has_leader, has_cabinet);
        if electorate == motions::Electorate::Ruler && (motion.electorate.len() != 1 || cabinet.leader.as_ref().is_none_or(|p| !motion.electorate.contains(p)))
            || electorate == motions::Electorate::Cabinet && motion.electorate.iter().any(|p| !cabinet.contains(p)) {
            return Err(invalid("electorate contradicts the government articles"));
        }
        match &motion.proposal {
            GovernmentProposal::Amend(article) if clauses.amended(*article) != clauses => Ok(()),
            GovernmentProposal::Transfer { path, incoming } if motion.collective() && clauses.permits_transfer(*path)
                && !clauses.hereditary_executive() && incoming == &Cabinet::default() => Ok(()),
            GovernmentProposal::Transfer { path, incoming } if !motion.collective() && clauses.permits_transfer(*path) && incoming.valid()
                && incoming.leader.is_some() && (incoming != cabinet || *path == PowerTransfer::Election
                    || *path == PowerTransfer::CommitteeSelection && motion.session.is_some()
                        && gov.deputy_vacancy_at(cursor))
                && incoming.members().all(existed) => Ok(()),
            _ => Err(invalid("government proposal contradicts articles or incumbents")),
        }
    }
}
