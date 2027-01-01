use super::*;

impl InitialWorld {
    /// Determine the relevant right before collecting weights. For instance a
    /// public employer's budget is not a portfolio of the head of government's
    /// private property, and a strike does not create equity.
    pub fn measure_basis(&self, id: &OrgId, measure: &Measure) -> io::Result<Power> {
        let row = self.meeting_body(id)?;
        let ordinary = row.charter().power;
        let basis = match measure {
            Measure::Allocate(change) if change.item()=="research_dues" => Power::Members,
            Measure::ScreenLimit{..} | Measure::ScreenPetition{..} | Measure::ScreenRestore{..} | Measure::LocalReception(_) | Measure::Bilingual(_) | Measure::PublicRadio(_) | Measure::ConsumerStore(..) | Measure::BudgetSeats(_) | Measure::HomeAct{..} | Measure::LocalWorks{..} | Measure::Secrecy(_) | Measure::LayoffAid{..} | Measure::PooledAid{..} | Measure::Pension{..} | Measure::InjuryAid{..} | Measure::StrikeAid{..} | Measure::Consult(_) | Measure::Bargain(_) | Measure::Conference(_) | Measure::Recall{..} | Measure::Mandate{..} | Measure::PeacePetition{..} | Measure::HomePetition{..} | Measure::Programme(_) | Measure::Position(..) | Measure::OpenFund | Measure::Subscriptions(_) => Power::Members,
            Measure::Invest { .. } => Power::Members,
            Measure::Issue { .. } => Power::Capital,
            Measure::Levy { .. } => if self.elected_revenue(id) == Some(true) { Power::Members } else { Power::Command },
            Measure::Revoke(number) => self.motion(id, *number)?.basis,
            Measure::Affiliation { action: AffiliationAction::Secede, .. } => Power::Members,
            Measure::Affiliation { action, .. } if action.is_intervention() => Power::Command,
            Measure::Affiliation { action: AffiliationAction::Establish | AffiliationAction::Release, .. }
                if matches!(row.kind(), Kind::Enterprise | Kind::Bank)
                    && !self.constituency(id, Power::Capital).is_empty() => Power::Capital,
            Measure::Allocate(AllocationChange::Priority(..) | AllocationChange::Start(..)
                | AllocationChange::Stop(..) | AllocationChange::Resume(..)) if row.kind() == Kind::MilitaryUnit => Power::Command,
            Measure::Appoint(_) if matches!(row.charter().succession, Succession::Election) => {
                if ordinary == Power::Capital && !self.constituency(id, Power::Capital).is_empty() {
                    Power::Capital
                } else { Power::Members }
            }
            Measure::Disclosure(_) if matches!(row.kind(), Kind::Party | Kind::Guild) => Power::Members,
            _ => ordinary,
        };
        Ok(basis)
    }

    fn admissible_article(&self, row: &Org, measure: &Measure) -> io::Result<()> {
        let charter = row.charter();
        if self.org_registry.reform_movement(row.id()).is_some() {
            return Err(invalid("现有章程争议尚未处理完毕"));
        }
        let private = matches!(row.kind(), Kind::Enterprise | Kind::Bank) && !self.public_proprietor(row);
        match measure {
            Measure::Disclosure(value) if matches!(*value, 0 | 25 | 50 | 75 | 100)
                && *value != charter.openness.get() => Ok(()),
            _ if row.kind().is_government() =>
                Err(invalid("宪制条款须依本政府现行修宪程序办理")),
            _ if row.kind() == Kind::MilitaryUnit =>
                Err(invalid("部队编制须依军政制度办理")),
            Measure::Franchise(power) if *power != charter.power
                && (*power != Power::Capital || private && !self.constituency(row.id(), Power::Capital).is_empty()) => Ok(()),
            Measure::Succession(rule) if *rule != charter.succession
                && (*rule != Succession::Inheritance || private) => Ok(()),
            Measure::Distribution(rule) if *rule != charter.distribution
                && match rule {
                    Distribution::Budget { law: None } => true,
                    Distribution::Budget { law: Some(_) } => false,
                    Distribution::Dividends => private,
                    Distribution::ProfitSharing => private || matches!(row.kind(), Kind::Guild | Kind::Party),
                } => Ok(()),
            _ => Err(invalid("拟议条款与现行相同或不适用于本组织")),
        }
    }

    // A loss of effective supervision does not repeal a written reservation
    // of power. Test it at filing and decision, not again on publication.
    pub(super) fn check_local_decision(&self, id: &OrgId, measure: &Measure) -> io::Result<()> {
        self.check_local_decision_at(id, measure, false)
    }

    pub(super) fn check_local_decision_at(&self, id: &OrgId, measure: &Measure, ballot: bool) -> io::Result<()> {
        if matches!(measure, Measure::Levy { .. }) && self.elected_revenue(id) != Some(true) {
            return Err(invalid("本辖区税令须由法定签署人办理"));
        }
        if self.requires_supermajority(id, measure) && self.meeting_body(id)?.affiliation()
            .is_some_and(|link| link.terms.grants(SuperiorRight::Charter)) {
            return Err(invalid("本项章程权保留于直接上级"));
        }
        // The vote authorizes a future restart, not immediate dispatch.
        if let Measure::Allocate(change @ AllocationChange::KitExecution { resume: true, .. }) = measure {
            if ballot {
                self.meeting_body(id)?;
                return self.check_allocation_at(id.as_str(), change, true);
            }
        }
        self.check_business(id, measure)
    }

    pub(super) fn check_business(&self, id: &OrgId, measure: &Measure) -> io::Result<()> {
        let row = self.meeting_body(id)?;
        let raw = id.as_str();
        match measure {
            Measure::PooledAid{..} => self.pool_agenda(id).filter(|a|a==measure).map(|_|()).ok_or_else(||invalid("原保额、异业实薪或自愿担保额度已改变")),
            Measure::LayoffAid{limit} => self.check_income_aid(id,*limit),
            Measure::Pension{limit} => self.check_pension(id,*limit),
            Measure::InjuryAid{limit} => self.check_injury_aid(id,*limit),
            Measure::Consult(_) => self.consult_agenda(id).filter(|c|c==measure).map(|_|()).ok_or_else(||invalid("同业异地代表、在岗工种或话费余额变化")),
            Measure::StrikeAid{agent,limit} => self.check_aid(id,agent,*limit),
            Measure::Bargain(b) => self.check_wage_offer(id,b),
            Measure::Conference(c) => self.check_conference(id,c),
            Measure::HomePetition{child,parent,link,tickets,..} => {
                if tickets.iter().any(|t|self.ledger.disputed(t)) ||
                    !self.petition_jurisdiction(id).is_some_and(|(c,p,l)|c==child && p==parent && l==*link){
                    return Err(invalid("原订阅、地方议事资格、拨款或隶属关系已变化"));
                }
                Ok(())
            }
            Measure::ScreenLimit{..} | Measure::ScreenPetition{..} | Measure::ScreenRestore{..} =>
                self.screen_agenda(id,false).contains(measure).then_some(()).ok_or_else(||invalid("原首映、接映会所、异议或本级议事权已变化")),
            Measure::LocalReception(_) => self.room_agenda(id,false).filter(|m|m==measure)
                .map(|_|()).ok_or_else(||invalid("本会实付接收记录或会员授权已变")),
            Measure::Bilingual(_) => self.bilingual_agenda(id,false).filter(|m|m==measure)
                .map(|_|()).ok_or_else(||invalid("双文教学授权或本级议事权已变")),
            Measure::PublicRadio(_) => self.broadcast_agenda(id,false).filter(|m|m==measure)
                .map(|_|()).ok_or_else(||invalid("广播台、议事权或生效章程已变")),
            Measure::ConsumerStore(..)=>self.consumer_agenda(id).as_ref().filter(|v|*v==measure).map(|_|()).ok_or_else(||invalid("消费社缺在地需求、受托人或实价余货")),
            Measure::BudgetSeats(_)=>self.budget_agenda(id).contains(measure).then_some(()).ok_or_else(||invalid("预算代表届期或选民资格不符")),
            Measure::HomeAct{..} | Measure::LocalWorks{..} => self.check_home_decision(id,measure),
            Measure::Secrecy(_) => self.secret_rule_change(id).filter(|m|m==measure)
                .map(|_|()).ok_or_else(||invalid("须有会员选举权、在任代表、可提名人选及可变更的投票规则")),
            Measure::Recall{..} => self.check_recall(id,measure),
            Measure::Mandate{..} => self.check_mandate(id,measure),
            Measure::PeacePetition{..} => self.peace_petition(raw).filter(|m|m==measure)
                .map(|_|()).ok_or_else(||invalid("本地征兵争议、交战或防卫条件已变化")),
            Measure::Programme(axis) => self.next_programme(id, *axis).map(|_| ()),
            Measure::Position(axis, value) => self.check_position(raw, *axis, *value),
            Measure::Levy { axis, before, after } => self.verify_levy(id, *axis, *before, *after),
            Measure::Subscriptions(bp) => self.check_subscription_rule(id, *bp),
            Measure::Invest { .. } | Measure::Issue { .. } => self.check_placement(id, measure),
            Measure::OpenFund => {
                if !self.organization(raw).is_some_and(|org| org.kind.accepts_members())
                    || self.organization_fund(raw).is_some() {
                    return Err(invalid("本组织不适用会费账户或已开户"));
                }
                Ok(())
            }
            Measure::Appoint(nominee) => {
                if !self.can_propose_appointment(id)
                    || row.can_direct(SuperiorRight::Personnel)
                    || self.org_registry.office(id).is_some_and(|o| o.incumbent.as_ref() == Some(nominee))
                    || !self.valid_office_candidate(id, nominee) {
                    return Err(invalid("任命权、任职制度或候选资格不符"));
                }
                Ok(())
            }
            Measure::FillDesignation { nominee, vacancy_day } =>
                self.check_designation_replacement(row, nominee, *vacancy_day),
            Measure::Allocate(change) => {
                self.check_allocation_request(raw, change)?;
                if let AllocationChange::Target(..) = change {
                    if self.allocation_summary(raw)?.items.iter().any(|p| p.id == change.item() && p.manual) {
                        return Err(invalid("本项有人工作出的投入限制，须由玩家明确解除"));
                    }
                }
                Ok(())
            }
            Measure::Affiliation { other, action } => self.check_affiliation_decision(raw, other, *action),
            Measure::Revoke(n) => {
                let prior = self.motion(id, *n)?;
                if !prior.stage.binding() || matches!(prior.measure, Measure::Revoke(_)) {
                    return Err(invalid("该决定已结案或不能再撤销"));
                }
                if let (Some(serial), Measure::Allocate(AllocationChange::Start(item))) = (prior.project, &prior.measure) {
                    if self.allocation_serial(raw, item) != Some(serial) ||
                        !matches!(self.allocation_phase(raw, item, serial), Some(AllocationPhase::Active | AllocationPhase::Waiting)) {
                        return Err(invalid("原项目已结束，不能影响后续批次"));
                    }
                    self.check_allocation(raw, &AllocationChange::Stop(item.clone()))?;
                }
                Ok(())
            }
            _ => self.admissible_article(row, measure),
        }
    }

    /// No second success roll. This resolves only facts that must still be
    /// true for the transaction itself. A change of sponsor never voids it.
    pub(super) fn implement_measure(&mut self, id: &OrgId, measure: &Measure) -> io::Result<Option<u64>> {
        let raw = id.as_str();
        if matches!(measure, Measure::Affiliation { .. } | Measure::Appoint(_)) {
            self.meeting_body(id)?;
        } else {
            self.check_business(id, measure)?;
        }
        match measure {
            Measure::OpenFund => self.create_organization_fund(raw)?,
            Measure::Invest { .. } | Measure::Issue { .. } => return Err(invalid("须核对认购与增发两项决定")),
            Measure::Subscriptions(bp) => self.adopt_subscription_rule(id, *bp),
            Measure::Levy { axis, before, after } => self.enact_rate(raw, *axis, *before, *after)?,
            Measure::ConsumerStore(..)=>return Err(invalid("消费社须另签个人份额与集购单")),
            Measure::BudgetSeats(_)=>return Err(invalid("预算改选须经正式投票")),
            Measure::ScreenLimit{..} | Measure::ScreenPetition{..} | Measure::ScreenRestore{..} | Measure::LocalReception(_) | Measure::Bilingual(_) | Measure::PublicRadio(_) | Measure::HomeAct{..} | Measure::HomePetition{..} | Measure::Secrecy(_) => (), // The completed resolution is the rule.
            Measure::Recall{..} => self.recall_delegate(id,measure)?,
            Measure::PeacePetition{government,opponent,..} =>
                self.report_peace_petition(raw,government,opponent),
            Measure::Programme(axis) => self.adopt_programme(id, *axis)?,
            Measure::Position(axis, value) => {
                self.civic_chapter_mut(raw).ok_or_else(|| invalid("分会登记已结束"))?
                    .platform.program[*axis as usize] = *value;
            }
            Measure::Appoint(person) => self.execute_appointment(id, person.clone())?,
            Measure::Affiliation { other, action } => self.enact_approved_affiliation(raw, other, *action)?,
            Measure::FillDesignation { nominee, vacancy_day } =>
                self.fill_designation(id, nominee.clone(), *vacancy_day)?,
            Measure::Allocate(change) => {
                self.apply_allocation(raw, change.clone())?;
                if let AllocationChange::Start(item) = change {
                    return self.allocation_serial(raw, item).map(Some)
                        .ok_or_else(|| invalid("启动后缺少项目流水"));
                }
            }
            Measure::Revoke(number) => {
                let prior = self.motion(id, *number)?;
                if let (Some(_), Measure::Allocate(AllocationChange::Start(item))) = (prior.project, &prior.measure) {
                    self.apply_allocation(raw, AllocationChange::Stop(item.clone()))?;
                }
                self.close_motion(id, *number, Stage::Revoked, "另案通过撤销，既有支付与交货保留")?;
            }
            _ => {
                let day = self.clock.current_day();
                if self.org_registry.enact_article(id, measure.article()?, day)? {
                    if matches!(measure, Measure::Franchise(_) | Measure::Succession(_)) {
                        self.release_departed_officers(raw);
                    }
                    self.report_charter_reform(raw, &format!("charter_reform:{raw}:{day}"));
                }
            }
        }
        Ok(None)
    }

    pub(super) fn executive_mandate(&self, id: &OrgId) -> bool {
        self.personal_signature_available(&self.player)
            && self.org_registry.office_held_by(id, &self.player) && self.org_registry.office_control(id) > 0
            && self.meeting_body(id).is_ok()
    }

    pub fn may_order(&self, id: &OrgId, measure: &Measure) -> bool {
        if !self.personal_signature_available(&self.player) || self.organization_motions(id).iter().any(|m|
            m.stage.binding() && m.measure.subject() == measure.subject()) { return false; }
        let Ok(row) = self.meeting_body(id) else { return false };
        let direct = self.executive_mandate(id);
        let parent = row.parent().is_some_and(|p| self.executive_mandate(p));
        match measure {
            // A superior's power over statutes cannot pledge the savings
            // of the affiliate's resident membership.
            Measure::ScreenLimit{..} | Measure::ScreenPetition{..} | Measure::ScreenRestore{..} | Measure::LocalReception(_) | Measure::Bilingual(_) | Measure::PublicRadio(_) | Measure::ConsumerStore(..) | Measure::BudgetSeats(_) | Measure::Subscriptions(_) | Measure::HomeAct{..} | Measure::Secrecy(_) => false,
            Measure::Levy { .. } => direct && self.elected_revenue(id) == Some(false)
                && self.government_signatory(id.as_str(), &self.player) && self.check_business(id, measure).is_ok(),
            article if article.protected() => parent && row.can_direct(SuperiorRight::Charter)
                && self.check_business(id, article).is_ok(),
            Measure::Allocate(change) => {
                if change.item()=="research_dues" && !matches!(change,AllocationChange::Stop(_)) {return false;}
                // Financial supervision alone is not an operating mandate.
                if matches!(change, AllocationChange::KitExecution { .. }) { return false; }
                // Emergency payroll, supply and disclosure have their own
                // predicates and never convey general control of the budget.
                let delegated = parent && row.operating_budget_superior().is_some()
                    && (!matches!(change, AllocationChange::Stop(key) if key.starts_with("construction:"))
                        || row.can_direct(SuperiorRight::Property));
                if matches!(change, AllocationChange::Kit(..)) && !(direct && self.player_directs(id.as_str())) {
                    return false;
                }
                (direct || delegated) && self.organization_operating(id.as_str())
                    && self.check_allocation(id.as_str(), change).is_ok()
            }
            Measure::Affiliation { .. } => direct
                && self.measure_basis(id, measure).is_ok_and(|basis| basis == Power::Command)
                && self.check_business(id, measure).is_ok(),
            _ => false,
        }
    }

    pub fn issue_organization_order(&mut self, id: &OrgId, measure: Measure) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.may_order(id, &measure) {
            return Err(invalid("没有有效指挥权，或此事项须经集体决定"));
        }
        match measure {
            Measure::Allocate(change) => self.apply_player_allocation(id.as_str(), change)?,
            Measure::Levy { axis, before, after } => self.order_levy(id, axis, before, after)?,
            Measure::Affiliation { other, action } => self.apply_affiliation_decision(id.as_str(), &other, action)?,
            _ => { self.implement_measure(id, &measure)?; }
        }
        self.org_registry.councils.totals.orders += 1;
        Ok(())
    }

    pub fn allocation_terms(&self, id: &OrgId, change: &AllocationChange) -> io::Result<()> {
        self.meeting_body(id)?;
        self.check_allocation_request(id.as_str(), change)
    }

    pub fn council_agenda(&self, id: &OrgId) -> Vec<Measure> {
        let Ok(row) = self.meeting_body(id) else { return Vec::new() };
        let mut choices: Vec<_> = [100, 75, 50, 25, 0].into_iter().map(Measure::Disclosure).collect();
        if self.check_business(id, &Measure::OpenFund).is_ok() { choices.insert(0, Measure::OpenFund); }
        choices.extend(self.investment_choices(row, false));
        choices.extend(self.mandate_agenda(id));
        choices.extend(self.recall_agenda(id));
        choices.extend(self.secret_rule_change(id));
        choices.extend(self.home_agenda(row));
        choices.extend(self.budget_agenda(id));
        choices.extend(self.broadcast_agenda(id,false));
        choices.extend(self.room_agenda(id,false));
        choices.extend(self.bilingual_agenda(id,false));
        choices.extend(self.screen_agenda(id,false));
        choices.extend(self.consumer_agenda(id));
        choices.extend(self.home_petition(id));
        choices.extend(self.pool_agenda(id));
        choices.extend(self.income_agenda(id));
        choices.extend(self.pension_agenda(id));
        choices.extend(self.injury_agenda(id));
        choices.extend(self.relief_agenda(id));
        choices.extend(self.works_agenda(id));
        choices.extend(self.arbitration_agenda(id));
        choices.extend(self.sector_agenda(id));
        choices.extend(self.consult_agenda(id));
        choices.extend(self.hours_agenda(id));
        choices.extend(self.wage_agenda(id));
        choices.extend(self.conference_agenda(id));
        if row.kind().is_government() { choices.extend(self.levy_agenda(id)); }
        for rate in subscriptions::RATES {
            if self.check_subscription_rule(id, rate).is_ok() {
                choices.push(Measure::Subscriptions(rate));
            }
        }
        if self.civic_organization(id.as_str()).is_some() {
            choices.extend(self.peace_petition(id.as_str()));
            choices.extend(IDEOLOGIES.map(Measure::Programme));
        }
        if let Some(chapter) = self.civic_chapter(id.as_str()) {
            for axis in PolicyAxis::ALL {
                let old = chapter.platform.program[axis as usize];
                for new in [old.saturating_sub(250), old.saturating_add(250).min(10_000)] {
                    if old != new { choices.push(Measure::Position(axis, new)); }
                }
            }
        }
        if !row.kind().is_government() {
            choices.extend([Power::Capital, Power::Members, Power::Command].map(Measure::Franchise));
            choices.extend([Succession::Inheritance, Succession::Designation, Succession::Election,
                Succession::Appointment, Succession::Rotation].map(Measure::Succession));
            choices.extend([Distribution::Dividends, Distribution::ProfitSharing, Distribution::Budget { law: None }]
                .map(Measure::Distribution));
            if self.can_propose_appointment(id) {
                choices.extend(self.office_candidates(id).into_iter().map(Measure::Appoint));
            } else if let Some(vacancy_day) = self.designation_vacancy(row) {
                choices.extend(self.office_candidates(id).into_iter()
                    .map(|nominee| Measure::FillDesignation { nominee, vacancy_day }));
            }
        }
        choices.extend(self.organization_motions(id).iter().filter(|m| m.stage.binding())
            .map(|m| Measure::Revoke(m.number)));
        choices.retain(|m| match m {
            Measure::Revoke(_) => self.proposal_schedule(id, 0, m).is_ok() || self.may_order(id, m),
            _ => self.check_local_decision(id, m).is_ok() || self.may_order(id, m)
        });
        choices
    }
}

#[cfg(test)]
#[test]
fn election_ends_superior_appointment_but_preserves_railway_title() -> io::Result<()> {
    let bootstrap = crate::formal_bootstrap::WorldBootstrap::load()?;
    let mut world = bootstrap.create("empire_of_japan")?;
    let line = OrgId::new("organization:chilean_state_railways")?;
    let state = OrgId::new("organization:gov_chile_1900")?;
    // Start with the government's institutional appointment in force.
    world.org_registry.vacate_acquired_office(&line, world.clock.current_day());
    assert_eq!(world.org_registry.office_holder(&line), Some(Principal::Organization(state.clone())));
    world.implement_measure(&line, &Measure::Succession(Succession::Election))?;
    assert_eq!(world.org_registry.office_holder(&line), None);
    world.validate_offices()?;
    let saved = serde_json::from_value(world.snapshot())?;
    drop(world);
    let restored = bootstrap.restore_native(saved)?;
    let row = restored.org_registry.live(&line)?;
    assert_eq!(row.parent(), Some(&state));
    assert_eq!(restored.proprietor(row).as_deref(), Some(state.as_str()));
    assert!(!row.can_direct(SuperiorRight::Personnel));
    assert_eq!(restored.org_registry.office_holder(&line), None);
    Ok(())
}
