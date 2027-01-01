use super::*;

impl InitialWorld {
    pub fn proposal_schedule(&self, id: &OrgId, slot: usize, measure: &Measure) -> io::Result<i64> {
        self.draft_date(id, slot, measure).map(|(day, _)| day)
    }

    /// A completed action cannot be undone by retroactively filing a
    /// repeal. A live purchase or a delayed mandate can still be stopped
    /// under the terms of its own contract.
    fn check_repeal_date(&self, id: &OrgId, number: u64, decide: i64) -> io::Result<()> {
        let prior = self.motion(id, number)?;
        if prior.project.is_none() && decide > prior.deadline {
            return Err(invalid("撤销案表决时原决定已过执行期限"));
        }
        if decide <= prior.implementation_day() || prior.project.is_some()
            || matches!(prior.measure, Measure::LocalWorks{..} | Measure::LayoffAid{..} | Measure::PooledAid{..} | Measure::Pension{..} | Measure::InjuryAid{..} | Measure::StrikeAid{..} | Measure::Consult(_) | Measure::Bargain(_) | Measure::Conference(_) | Measure::Mandate{..} | Measure::Allocate(AllocationChange::Start(_))
                | Measure::Invest { .. } | Measure::Issue { .. }) {
            return Ok(());
        }
        // A failed implementation may be retried later. A currently
        // executable one-off action will already be final by this hearing.
        if self.clock.current_day() >= prior.implementation_day()
            && self.check_local_decision(id, &prior.measure).is_err() { return Ok(()); }
        Err(invalid("原决定将在撤销表决前落实，不能再申请追溯撤销"))
    }

    pub(super) fn draft_date(&self, id: &OrgId, slot: usize, measure: &Measure) -> io::Result<(i64, Power)> {
        let row = self.meeting_body(id)?;
        if slot >= row.factions().len() { return Err(invalid("无此提案派系")); }
        if matches!(measure,Measure::Bargain(b) if !self.fresh_wage_draft(id,slot,b)) {
            return Err(invalid("须由当班代表凭原件提出当前条件"));
        }
        if matches!(measure,Measure::HomePetition{..}) && self.home_petition(id).as_ref()!=Some(measure){
            return Err(invalid("须有本地选民当期读刊、原件和未获授权的地方议事需求"));
        }
        if matches!(measure,Measure::Conference(c) if !self.conference_contact(id,c)) {
            return Err(invalid("联席所据的本地公刊已失效"));
        }
        self.check_local_decision(id, measure)?;
        let basis = self.measure_basis(id, measure)?;
        if self.measure_voters(id, basis, measure).is_empty() { return Err(invalid("当前无此事项的有效权利主体")); }
        let day = self.clock.current_day();
        let mut decide = day + DRAFT_DAYS + REVIEW_DAYS;
        let mut pending = 0;
        for m in self.organization_motions(id).iter().filter(|m| !m.stage.finished()) {
            if m.stage.open() { pending += 1; }
            if m.measure.subject() != measure.subject() { continue; }
            if m.stage.binding() { return Err(invalid("同一事项已有生效决定，请先按制度申请撤销")); }
            if matches!(m.measure, Measure::FillDesignation { .. }) != matches!(measure, Measure::FillDesignation { .. }) {
                return Err(invalid("须待上一任职制度的议案结案"));
            }
            if m.sponsor == slot || m.measure == *measure {
                return Err(invalid("同派已提此事或已有相同议案，可在审议期表态"));
            }
            if m.basis != basis || m.decide < day + DRAFT_DAYS + 1 {
                return Err(invalid("本轮已封案，或两案的法定权源不同"));
            }
            decide = m.decide;
        }
        if matches!(measure, Measure::Appoint(_)) {
            if !self.appointment_before_election(row, decide) {
                return Err(invalid("表决日已到本届换届期，请待换届后再提名"));
            }
            // Reserve the next full day for a majority appointment or
            // automatic vacancy review. Alternatives share the first ballot.
            if self.organization_motions(id).iter().any(|m| matches!(m.measure, Measure::Appoint(_))
                && matches!(m.stage, Stage::Rejected | Stage::Failed | Stage::Revoked)
                && m.closed.is_some_and(|closed| day <= closed + 1)) {
                return Err(invalid("人事案未落实，须保留下一日供法定任免或补缺"));
            }
        }
        if let Measure::Revoke(number) = measure { self.check_repeal_date(id, *number, decide)?; }
        if pending >= row.factions().len() * 3 { return Err(invalid("本期议程已满")); }
        if self.council_totals().filed == u64::MAX { return Err(invalid("议案编号已用尽")); }
        Ok((decide, basis))
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn file_kit_motion(&mut self,id:&OrgId,change:AllocationChange) -> io::Result<u64> {
        assert!(matches!(change,AllocationChange::KitExecution{..}));
        let sponsor=self.meeting_body(id)?.ruling_faction();
        self.file_motion(id,sponsor,Measure::Allocate(change))
    }

    pub(super) fn file_motion(&mut self, id: &OrgId, slot: usize, measure: Measure) -> io::Result<u64> {
        let date = self.draft_date(id, slot, &measure)?;
        Ok(self.commit_motion(id, slot, measure, date))
    }

    pub(super) fn commit_motion(&mut self, id: &OrgId, slot: usize, measure: Measure, (decide, basis): (i64, Power)) -> u64 {
        let day = self.clock.current_day();
        self.org_registry.councils.totals.filed += 1;
        let number = self.council_totals().filed;
        let affiliation_revision = measure.affiliation_subject(id)
            .and_then(|subject| self.org_registry.reporting_row(subject))
            .map(Org::affiliation_revision);
        let secret=self.ballot_authority(id,basis,&measure,decide);
        self.chamber_mut(id).motions.push(Motion {
            number, sponsor: slot, measure, basis, secret, opened: day, decide, affiliation_revision,
            deadline: decide + COMMISSION_DAYS, stage: Stage::Draft, closed: None,
            tally: Tally::default(), faction_votes: [None; 4], stances: Vec::new(), project: None, seal:None, cover:None, income:None, store:None, appeal:None, signature:None, departed:false,
            note: "派系起草中，允许其他派系提交替案".into(),
        });
        number
    }

    pub fn propose_organization_measure(&mut self, id: &OrgId, slot: usize, measure: Measure) -> io::Result<u64> {
        self.ensure_no_incomplete_day()?;
        if !self.personal_signature_available(&self.player) || !self.represents_faction(id, slot, &self.player) {
            return Err(invalid("只能代表已授权的派系提案。个人主张可先向派系争取支持"));
        }
        self.file_motion(id, slot, measure)
    }

    pub fn player_voices(&self, id: &OrgId, basis: Power) -> Vec<(Principal, u64)> {
        self.constituency(id, basis).into_iter().filter(|(p, _)|
            self.authorized_voice(id, basis, p, &self.player) && !self.vote_suspended(p)).collect()
    }

    // A caretaker's operating signature cannot settle its own succession.
    // In a command charter the institutional command bloc retains that
    // specific vote, including on a repeal of the same commission.
    pub fn collective_designation_vote(&self, id: &OrgId, basis: Power, measure: &Measure) -> bool {
        basis == Power::Command && (matches!(measure, Measure::FillDesignation { .. })
            || matches!(measure, Measure::Revoke(n) if self.motion(id, *n).is_ok_and(|m|
                matches!(m.measure, Measure::FillDesignation { .. }))))
    }

    pub fn measure_voters(&self, id: &OrgId, basis: Power, measure: &Measure) -> Vec<(Principal, u64)> {
        if !self.collective_designation_vote(id, basis, measure) { return self.constituency(id, basis); }
        let Ok(row) = self.meeting_body(id) else { return Vec::new() };
        if self.org_registry.office_control(id) == 0 { return Vec::new(); }
        vec![(self.interim_officer(row), 1)]
    }

    pub(super) fn speaks_on_motion(&self, id: &OrgId, m: &Motion, voice: &Principal, actor: &str) -> bool {
        if !self.collective_designation_vote(id, m.basis, &m.measure) {
            return self.authorized_voice(id, m.basis, voice, actor);
        }
        matches!(voice, Principal::Faction(slot) if self.personal_signature_available(actor)
            && self.faction_chair(id, *slot) == Some(actor)
            && self.measure_voters(id, m.basis, &m.measure).iter().any(|(p, _)| p == voice))
    }

    pub fn motion_voices(&self, id: &OrgId, m: &Motion) -> Vec<(Principal, u64)> {
        self.measure_voters(id, m.basis, &m.measure).into_iter().filter(|(p, _)|
            self.speaks_on_motion(id, m, p, &self.player) && !self.vote_suspended(p)).collect()
    }

    // A previously registered officeholder's instruction is no longer a
    // ballot once the mandate lapses. A negotiated pledge belongs to its
    // signatory body and is independent of who currently speaks for it.
    pub(super) fn standing_instruction<'a>(&self, id: &OrgId, m: &'a Motion, voice: &Principal) -> Option<&'a Stance> {
        m.stances.iter().find(|s| &s.principal == voice &&
            s.author.as_ref().is_none_or(|p| self.speaks_on_motion(id, m, voice, p))
            && (s.ballot != Ballot::Veto || self.has_veto(id, m, voice)))
    }

    pub fn own_instruction(&self, id: &OrgId, n: u64, voice: &Principal) -> Option<(Ballot, bool)> {
        let m = self.motion(id, n).ok()?;
        if m.stage != Stage::Review || !self.motion_voices(id, m).iter().any(|(p, _)| p == voice) {
            return None;
        }
        self.standing_instruction(id, m, voice).filter(|s|m.secret.is_none() || s.author.as_ref()==Some(&self.player)).map(|s| (s.ballot, s.agreement))
    }

    pub fn may_cast_ballot(&self, id: &OrgId, n: u64, voice: &Principal, vote: Ballot) -> bool {
        self.motion(id, n).is_ok_and(|m| self.speaks_on_motion(id, m, voice, &self.player))
            && self.check_stance(id, n, voice, vote).is_ok()
    }

    pub fn current_instructions<'a>(&'a self, id: &OrgId, n: u64) -> Vec<&'a Stance> {
        let Ok(m) = self.motion(id, n) else { return vec![] };
        if m.secret.is_some() || !m.stage.open() || m.stances.is_empty() || !self.may_read_ballots(id, m.basis) { return vec![]; }
        self.measure_voters(id, m.basis, &m.measure).into_iter().filter(|(p, _)| !self.vote_suspended(p))
            .filter_map(|(p, _)| self.standing_instruction(id, m, &p)).collect()
    }

    /// Computed only when browsing a docket. Do not add a global scan to
    /// the daily simulation or assume that membership conveys a ballot.
    pub fn next_council_business(&self, id: &OrgId) -> Option<(u8, i64, &'static str)> {
        let internal = self.council_access(id) >= 75;
        if !internal && !self.has_capital_mandate(id) { return None; }
        let member = self.council_member(id, &self.player);
        self.organization_motions(id).iter().filter(|m| !m.stage.finished()
            && (internal || m.basis == Power::Capital)).map(|m| {
            if m.stage == Stage::Review && self.motion_voices(id, m).iter()
                .any(|(p, _)| self.standing_instruction(id, m, p).is_none()) {
                (0, m.decide, "可表决")
            } else if m.stage.open() {
                (if member { 1 } else { 3 }, m.decide, m.stage.label())
            } else {
                (if member { 2 } else { 4 }, m.deadline, m.stage.label())
            }
        }).min()
    }

    /// A repeal inherits the franchise, quorum and veto of the decision under
    /// review. It cannot amend the original text or authorize a replacement.
    pub fn requires_supermajority(&self, id: &OrgId, measure: &Measure) -> bool {
        measure.protected() || matches!(measure, Measure::Revoke(n)
            if self.motion(id, *n).is_ok_and(|prior| prior.measure.protected()))
    }

    pub fn has_veto(&self, id: &OrgId, proposal: &Motion, principal: &Principal) -> bool {
        if self.vote_suspended(principal) { return false; }
        let voters = self.measure_voters(id, proposal.basis, &proposal.measure);
        let Some((_, n)) = voters.iter().find(|(p, _)| p == principal) else { return false };
        match proposal.basis {
            Power::Command => true, // Only the current command voter is on this roll.
            Power::Capital => self.requires_supermajority(id, &proposal.measure)
                && u128::from(*n) * 3 > voters.iter().map(|(_, n)| u128::from(*n)).sum::<u128>(),
            Power::Members => false,
        }
    }

    pub(super) fn check_stance(&self, id: &OrgId, number: u64, principal: &Principal, vote: Ballot) -> io::Result<()> {
        self.meeting_body(id)?;
        let m = self.motion(id, number)?;
        if m.stage != Stage::Review || self.clock.current_day() >= m.decide {
            return Err(invalid("目前不在审议期"));
        }
        if !self.measure_voters(id, m.basis, &m.measure).iter().any(|(p, _)| p == principal) {
            return Err(invalid("本事项无对应表决权"));
        }
        if self.vote_suspended(principal) { return Err(invalid("出资组织暂时无法行使票权")); }
        if vote == Ballot::Veto && !self.has_veto(id, m, principal) {
            return Err(invalid("没有本事项的主动否决权"));
        }
        if m.secret.is_some() && self.organization_motions(id).iter().any(|other|
            other.stage.open() && other.decide==m.decide && other.measure.subject()==m.measure.subject()
            && self.standing_instruction(id,other,principal).is_some_and(|s|s.author.as_ref()!=Some(&self.player))) {
            return Err(invalid("本轮该派已由另一名有效代表行使票权"));
        }
        if m.stances.iter().any(|s| &s.principal == principal && s.agreement) {
            return Err(invalid("该权利主体已有有效承诺"));
        }
        if vote == Ballot::Support && self.organization_motions(id).iter().any(|other|
            other.number != number && other.stage.open() && other.measure.subject() == m.measure.subject()
                && other.stances.iter().any(|s| &s.principal == principal && s.ballot == Ballot::Support
                    && s.author.as_ref().is_none_or(|p| self.speaks_on_motion(id, other, &s.principal, p)))) {
            return Err(invalid("同一权利主体不能同时支持多份替案"));
        }
        Ok(())
    }

    pub(super) fn clear_delegate_instructions(&mut self, id: &OrgId, slot: usize) {
        self.clear_personal_instructions(id,slot,&self.player.clone());
    }

    pub(super) fn clear_personal_instructions(&mut self,id:&OrgId,slot:usize,actor:&str) {
        for m in &mut self.chamber_mut(id).motions {
            if !m.stage.open() || m.basis != Power::Members { continue; }
            m.stances.retain(|s| s.agreement || s.author.as_deref() != Some(actor)
                || s.principal != Principal::Faction(slot));
        }
    }

    pub(super) fn record_stance(&mut self, id: &OrgId, number: u64, stance: Stance) {
        let m = self.chamber_mut(id).motions.iter_mut().find(|m| m.number == number)
            .expect("checked pending motion");
        m.stances.retain(|e| e.principal != stance.principal);
        m.stances.push(stance);
    }

    pub fn cast_organization_vote(&mut self, id: &OrgId, number: u64, principal: Principal, ballot: Ballot) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.speaks_on_motion(id, self.motion(id, number)?, &principal, &self.player) {
            return Err(invalid("本人没有该事项的表决授权"));
        }
        self.check_stance(id, number, &principal, ballot)?;
        self.record_stance(id, number, Stance {
            principal, ballot, author: Some(self.player.clone()), agreement: false,
        });
        Ok(())
    }

    // Trust influences persuasion, never the source or number of votes.
    pub(super) fn preference(&self, row: &Org, principal: &Principal, motion: &Motion) -> i32 {
        let sponsor = motion.sponsor;
        let measure = &motion.measure;
        // Filing a proposal is a political act. The same index on the
        // subscriber register or at a command post is a separate mandate.
        if motion.basis != Power::Members {
            let interest = self.issue_preference(row, principal, measure);
            if motion.basis == Power::Capital {
                if let Measure::Appoint(Principal::Person(person))
                    | Measure::FillDesignation { nominee: Principal::Person(person), .. } = measure {
                    // Collective owners do not install a new employee over a
                    // serving officer solely because the employee filed.
                    if matches!(principal, Principal::Faction(_))
                        && self.org_registry.office_holder(row.id()).is_some()
                        && !self.org_registry.office_is_acting(row.id())
                        && self.organization_control_bps(row.id().as_str(), person) < 2_000 {
                        return -20;
                    }
                }
            }
            return interest;
        }
        if principal == &Principal::Faction(sponsor) { return 100; }
        let trust = match principal {
            Principal::Faction(i) => self.faction_trust(row.id(), *i, sponsor),
            _ => 0,
        };
        let issue = self.issue_preference(row, principal, measure);
        if issue <= -25 { issue } else { issue + i32::from(trust) / 2 }
    }

    pub(super) fn issue_preference(&self, row: &Org, principal: &Principal, measure: &Measure) -> i32 {
        let grassroots = matches!(principal, Principal::Faction(i) if
            if row.kind().is_government() { *i == 0 } else { *i != 0 });
        let unhappy = row.factions().iter().any(|f| f.discontent.get() >= 35);
        let opaque = row.charter().openness.get();
        let debt = row.account_balance(&self.ledger).is_ok_and(|a| a.available <= 0);
        match measure {
            Measure::OpenFund => 42,
            Measure::Invest { issuer, units } => self.investment_preference(row, issuer, *units),
            Measure::Issue { units, .. } => if debt { 35 } else if self.original_par(row.id().as_str())
                .is_some_and(|n| u128::from(n) >= (*units as u128) * 10) { 23 } else { -9 },
            Measure::Subscriptions(bp) => self.subscription_preference(row, *bp, grassroots),
            Measure::LayoffAid{..} | Measure::PooledAid{..} | Measure::Pension{..} | Measure::InjuryAid{..} | Measure::Consult(_) | Measure::StrikeAid{..} => if debt {-30} else if grassroots || unhappy {29} else {6},
            Measure::Bargain(_) => if grassroots || unhappy {32} else {12},
            Measure::Conference(c) => self.issue_preference(row,principal,&c.terms.text()) / 2,
            Measure::ConsumerStore(..)=>if grassroots || unhappy {29} else {14},
            Measure::ScreenLimit{..}=>if opaque<35 && !grassroots {26}else{-22},
            Measure::ScreenPetition{..}=>if grassroots || unhappy {28}else{14},
            Measure::ScreenRestore{..}=>if grassroots || unhappy || opaque>=35 {31}else{-11},
            Measure::Bilingual(on)=>if grassroots==*on {32}else if opaque>=50 {-21}else{9},
            Measure::LocalReception(on)=>if *on==(grassroots || unhappy || debt) {31}else{-14},
            Measure::PublicRadio(on)=>if *on {if grassroots || opaque<50 {32} else {15}}else if debt {-4} else {-18},
            Measure::BudgetSeats(pr)=>if *pr && unhappy {34} else if grassroots {24} else {14},
            Measure::HomeAct{..}=>if grassroots {32} else {13},
            Measure::HomePetition{..}=>if grassroots {26} else if unhappy {12} else {-8},
            Measure::LocalWorks{..}=>if debt {-14} else if grassroots {32} else {18},
            Measure::Secrecy(true) => if grassroots || unhappy {32} else {8},
            Measure::Secrecy(false) => if grassroots || unhappy {-18} else {18},
            Measure::Recall{slot,..} => {
                let pressure=row.factions().get(*slot).map_or(0,|f|f.discontent.get());
                if pressure>=40 && row.demand(*slot).is_some_and(|d|d.progress.get()>=40) {32}
                else if unhappy && grassroots {8} else {-24}
            }
            Measure::Mandate{slot,topic,..} => {
                let interest=self.issue_preference(row,principal,&topic.text());
                if interest<=-25 {interest} else if principal==&Principal::Faction(*slot) {interest.max(10)} else {interest/2}
            }
            Measure::PeacePetition{..} => self.petition_preference(row.id().as_str(),grassroots),
            Measure::Programme(axis) => self.programme_preference(row.id(), *axis, grassroots),
            Measure::Position(axis, value) => self.position_preference(row.id(), *axis, *value, grassroots),
            Measure::Levy { axis, before, after } => self.levy_preference(row.id(), *axis, *before, *after, grassroots),
            Measure::Disclosure(n) if *n > opaque => if grassroots || unhappy { 38 } else { 15 },
            Measure::Disclosure(n) if *n >= 75 && !unhappy => if grassroots { 5 } else { 14 },
            Measure::Disclosure(_) => if grassroots || unhappy { -35 } else { -8 },
            Measure::Franchise(Power::Members) => if grassroots || unhappy { 50 } else { -20 },
            Measure::Franchise(Power::Capital) => if grassroots { -35 } else { 28 },
            Measure::Franchise(Power::Command) => if grassroots { -30 } else if debt { 22 } else { 0 },
            Measure::Succession(Succession::Election | Succession::Rotation) =>
                if grassroots || unhappy { 28 } else { -8 },
            Measure::Succession(_) => if !grassroots && !unhappy { 20 } else { -20 },
            Measure::Distribution(Distribution::ProfitSharing) => if grassroots || unhappy { 50 } else { -15 },
            Measure::Distribution(Distribution::Dividends) => if grassroots { -30 } else { 36 },
            Measure::Distribution(Distribution::Budget { .. }) => if debt { 28 } else { 0 },
            Measure::Appoint(candidate) | Measure::FillDesignation { nominee: candidate, .. }
                if candidate == principal => 64,
            Measure::Appoint(Principal::Person(person))
                | Measure::FillDesignation { nominee: Principal::Person(person), .. }
                if self.organization_control_bps(row.id().as_str(), person) >= 5000 => 48,
            Measure::Appoint(_) | Measure::FillDesignation { .. } => if self.org_registry.office_is_acting(row.id())
                || self.org_registry.office_holder(row.id()).is_none() || unhappy { 38 } else { -10 },
            Measure::Allocate(AllocationChange::Start(_) | AllocationChange::Resume(_)) => if debt { -20 } else { 28 },
            Measure::Allocate(AllocationChange::Stop(_)) => if debt { 38 } else { -10 },
            Measure::Allocate(AllocationChange::Target(_, Some(Satisfaction::Low))) => if debt { 24 } else { -20 },
            Measure::Allocate(AllocationChange::Target(_, Some(Satisfaction::Full))) if debt => -15,
            Measure::Allocate(AllocationChange::Priority(_, Priority::First)) => 25,
            Measure::Allocate(AllocationChange::Priority(_, Priority::Secondary)) => if debt { 12 } else { -8 },
            Measure::Allocate(_) => 12,
            Measure::Affiliation { action: AffiliationAction::Secede | AffiliationAction::Withdraw, .. } =>
                if row.affiliation_pressure() >= 60 { 48 } else { -25 },
            Measure::Affiliation { action: AffiliationAction::Release, .. } => if debt { 30 } else { -12 },
            Measure::Affiliation { .. } => 35,
            Measure::Revoke(number) => if self.motion(row.id(), *number).is_ok_and(|m|
                self.clock.current_day() > m.decide + 10 || debt) { 36 } else { -20 },
        }
    }

    fn vote_for_batch(&self, row: &Org, voter: &Principal, choices: &[&Motion]) -> Vec<Ballot> {
        if self.vote_suspended(voter) { return vec![Ballot::Neutral; choices.len()]; }
        let mut votes = Vec::with_capacity(choices.len());
        let mut preferred: Option<(usize, i32)> = None;
        let mut committed = false;
        for (i, &m) in choices.iter().enumerate() {
            if let Some(s) = self.standing_instruction(row.id(), m, voter) {
                votes.push(s.ballot);
                committed |= s.ballot == Ballot::Support;
                continue;
            }
            // A mandate lets a member speak for a body. It does not suspend
            // that body's own vote when the member gives no instruction.
            // The player's personal title alone defaults to nonattendance.
            if matches!(voter, Principal::Person(p) if p == &self.player) {
                votes.push(Ballot::Neutral);
                continue;
            }
            let mut value = self.preference(row, voter, m);
            if let (Principal::Faction(i),Measure::Levy{axis:Levy::Domestic,..})=(voter,&m.measure){
                if let Some((pair,plan,changed))=self.joint_advice(row.id()){
                    if m.opened>changed && pair.contains(i){
                        // A joint programme guides an uncommitted faction only.
                        value=if m.measure==plan {value.max(45)}else{value.min(-8)};
                    }
                }
            }
            if (-25..=25).contains(&value) {
                value=(value+self.brief_advice(row.id(),m,voter)).max(-25);
            }
            let vote = if value < -25 && self.has_veto(row.id(), m, voter) {
                Ballot::Veto
            } else if value < -5 { Ballot::Oppose }
            else if value < 5 { Ballot::Neutral }
            else {
                if preferred.is_none_or(|(_, best)| value > best) { preferred = Some((i, value)); }
                Ballot::Abstain
            };
            votes.push(vote);
        }
        if !committed {
            if let Some((i, _)) = preferred { votes[i] = Ballot::Support; }
        }
        votes
    }

    /// Preview only an authorized voice. Use the whole competing docket so
    /// a faction never appears to endorse two exclusive alternatives.
    pub fn own_ballot_preview(&self, id: &OrgId, number: u64, voice: &Principal) -> Option<Ballot> {
        let row = self.meeting_body(id).ok()?;
        let motion = self.motion(id, number).ok()?;
        if motion.secret.is_some() || !motion.stage.open() || !self.speaks_on_motion(id, motion, voice, &self.player)
            || !self.measure_voters(id, motion.basis, &motion.measure).iter().any(|(v, n)| v == voice && *n > 0) {
            return None;
        }
        let subject = motion.measure.subject();
        let mut choices: Vec<_> = self.organization_motions(id).iter().filter(|m|
            m.stage.open() && m.decide == motion.decide && m.measure.subject() == subject).collect();
        choices.sort_by_key(|m| m.number);
        let index = choices.iter().position(|m| m.number == number)?;
        self.vote_for_batch(row, voice, &choices).get(index).copied()
    }

    pub(super) fn resolve_batch(&mut self, id: &OrgId, numbers: &[u64]) -> io::Result<()> {
        let choices = numbers.iter().map(|n| self.motion(id, *n)).collect::<io::Result<Vec<_>>>()?;
        let Some(first) = choices.first() else { return Ok(()) };
        let mut tallies = vec![Tally::default(); choices.len()];
        let mut voices = vec![[None; 4]; choices.len()];
        if let Ok(row) = self.meeting_body(id) {
            let voters = self.measure_voters(id, first.basis, &first.measure);
            for (voter, weight) in voters {
                for (i, vote) in self.vote_for_batch(row, &voter, &choices).into_iter().enumerate() {
                    tallies[i].count(vote, weight);
                    if first.basis != Power::Capital {
                        if let Principal::Faction(slot) = voter { voices[i][slot] = Some(vote); }
                    }
                }
            }
        }
        let valid: Vec<_> = choices.iter().map(|m| {
            // An old save can still contain an open docket spanning a
            // renewal. The old ballot cannot displace the newly seated term.
            let current = !matches!(m.measure, Measure::Appoint(_))
                || self.org_registry.live(id).is_ok_and(|row|
                    self.appointment_before_election(row, self.clock.current_day())
                    && self.org_registry.office(id).is_none_or(|o| o.since_day <= m.opened));
            if m.departed || !current || !self.same_mandate(id, m) || self.measure_basis(id, &m.measure)? != m.basis {
                return Err(invalid("事项或法定权源已变化"));
            }
            self.check_local_decision_at(id, &m.measure, true)
        }).collect();
        let required: Vec<_> = choices.iter()
            .map(|m| self.requires_supermajority(id, &m.measure)).collect();
        let best = tallies.iter().enumerate().filter(|(i, t)| valid[*i].is_ok() && t.carried(required[*i]))
            .map(|(_, t)| t.support).max();
        let ties = best.is_some_and(|w| tallies.iter().enumerate()
            .filter(|(i, t)| t.support == w && valid[*i].is_ok() && t.carried(required[*i])).count() > 1);
        let today = self.clock.current_day();
        for (i, &n) in numbers.iter().enumerate() {
            let tally = tallies[i];
            let prevailed = valid[i].is_ok() && !ties && Some(tally.support) == best && tally.carried(required[i]);
            let fiscal_rejection = if prevailed {
                if let Measure::Levy { axis, before, after } = self.motion(id, n)?.measure {
                    !self.hear_levy(id, axis, before, after)?
                } else { false }
            } else { false };
            let won = prevailed && !fiscal_rejection;
            let m = self.chamber_mut(id).motions.iter_mut().find(|m| m.number == n).unwrap();
            m.tally = tally;
            if m.secret.is_some(){m.stances.clear();}else{m.faction_votes = voices[i];}
            if won {
                m.stage = Stage::Approved;
                m.note = "已定案，按程序自动落实".into();
                self.org_registry.councils.totals.approved += 1;
            } else {
                m.stage = Stage::Rejected;
                m.closed = Some(today);
                m.note = if fiscal_rejection { "财政审议未获通过，维持原税率" }
                    else if valid[i].is_err() { "事项或法定权源已变化" }
                    else if tally.veto > 0 { "有权主体主动否决" }
                    else if ties { "替案同票，维持原状" }
                    else if tally.total() == 0 || !tally.quorum() { "未达法定出席数" }
                    else if required[i] && !tally.supermajority() { "未达全体三分之二" }
                    else if tally.support <= tally.oppose { "支持未超过反对" }
                    else { "其他方案获更多支持" }.into();
                if let (Measure::Allocate(_), Err(reason)) = (&m.measure, &valid[i]) {
                    m.note = reason.to_string();
                }
                self.org_registry.councils.totals.rejected += 1;
            }
        }
        Ok(())
    }
}
