use super::*;

struct ScheduledMotion {
    sponsor: usize,
    measure: Measure,
    date: (i64, Power),
    discussion: Option<&'static str>,
}

#[cfg(test)]
#[test]
fn pending_dues_business_does_not_silence_an_independent_platform_question() -> io::Result<()> {
    use crate::formal_bootstrap::WorldBootstrap;
    let mut w = WorldBootstrap::load()?.create("german_empire")?;
    let (id, first) = w.org_registry.iter().find_map(|row| {
        if !matches!(row.kind(), Kind::Party | Kind::Guild) { return None; }
        let first = w.business_need(row)?;
        if first.measure != Measure::OpenFund { return None; }
        let (slot, proposal) = w.local_platform_request(row)?;
        w.schedule_initiative(row.id(), slot, proposal)?;
        Some((row.id().clone(), first))
    }).expect("a registered association seeking dues and a local platform hearing");
    let n = w.commit_motion(&id, first.sponsor, first.measure, first.date);
    let second = w.business_need(w.org_registry.live(&id)?).expect("eligible second subject");
    assert!(matches!(second.measure, Measure::Programme(_)), "{:?}", second.measure);
    assert_eq!(w.motion(&id, n)?.stage, Stage::Draft);
    assert_eq!(w.organization_motions(&id).len(), 1);
    Ok(())
}

// The supplementary fare has its own authority. The underlying machine
// purchase, original waybill and equipment slot do not expire with it.
fn fare_term(motions: &[Motion], item: &str, serial: u64, started: i64) -> Option<(Option<u64>, i64)> {
    match motions.iter().find(|m| m.project == Some(serial)) {
        Some(m) if m.stage.binding() && matches!(&m.measure,
            Measure::Allocate(AllocationChange::Start(key)) if key == item) => Some((Some(m.number), m.deadline)),
        Some(_) => None,
        // An administrative order starts immediately. Use the same period
        // from issuance, never from a later quote, pause or reload.
        None => Some((None, started.saturating_add(COMMISSION_DAYS))),
    }
}

#[cfg(test)]
#[test]
fn equipment_fare_keeps_voted_deadline_and_repeal_target_after_reload() -> io::Result<()> {
    let item = "reship:3:1:4";
    let motion = Motion {
        number: 12, sponsor: 0, basis: Power::Capital,
        measure: Measure::Allocate(AllocationChange::Start(item.into())),
        opened: 0, decide: 6, deadline: 6 + COMMISSION_DAYS, stage: Stage::Executing, closed: None,
        project: Some(8), seal:None, cover:None, income:None, store:None, appeal:None, signature:None, secret:None, departed:false, affiliation_revision: None, tally: Tally { support: 100, ..Tally::default() },
        faction_votes: [None; 4], stances: Vec::new(), note: String::new(),
    };
    let mut restored: Vec<Motion> = serde_json::from_str(&serde_json::to_string(&[motion])?)?;
    // A late start leaves only the original commission's remaining days.
    assert_eq!(fare_term(&restored, item, 8, 34), Some((Some(12), 36)));
    assert_eq!(fare_term(&restored, "reship:3:1:5", 8, 34), None);
    restored[0].stage = Stage::Revoked;
    assert_eq!(fare_term(&restored, item, 8, 34), None);
    // An administrative authorization for the same quote has its own serial.
    assert_eq!(fare_term(&restored, item, 9, 37), Some((None, 37 + COMMISSION_DAYS)));
    Ok(())
}

impl InitialWorld {
    pub fn equipment_fare_authority(&self, id: &OrgId, item: &str, serial: u64) -> Option<(Option<u64>, i64)> {
        let started = self.org_registry.allocation.active_fare_since(id.as_str(), item, serial)?;
        fare_term(self.organization_motions(id), item, serial, started)
    }

    pub(in crate::formal_bootstrap) fn expire_fare_motion(&mut self, id: &OrgId, number: u64) -> io::Result<()> {
        self.close_motion(id, number, Stage::Failed, "追加运费授权届满，未支付追加款。设备与原运单保留")
    }

    pub(in crate::formal_bootstrap) fn initialize_councils(&mut self) -> io::Result<()> {
        if self.org_registry.councils.day.is_some() { return Ok(()); }
        let initial: Vec<_> = self.org_registry.iter().filter(|r| self.convened(r))
            .filter_map(|r| Some((r.id().clone(), self.org_behavior_modifiers(r.id())?))).collect();
        for (id, input) in initial {
            self.org_registry.load_faction_traits(&id, input)?;
        }
        self.org_registry.councils.day = Some(self.clock.current_day());
        Ok(())
    }

    pub(super) fn close_motion(&mut self, id: &OrgId, n: u64, stage: Stage, reason: &str) -> io::Result<()> {
        if !self.motion(id, n)?.stage.binding() { return Err(invalid("决定已结案")); }
        self.clear_store(id,n)?;
        self.release_income(id,n)?;
        self.release_injury(id,n,stage)?;
        self.clear_offer(id,n)?;
        let day = self.clock.current_day();
        let body = self.chamber_mut(id);
        if body.poll.as_ref().is_some_and(|p|p.motion==n){body.poll=None;}
        let m = body.motions.iter_mut().find(|m| m.number == n).unwrap();
        let slot = m.sponsor;
        let votes = m.faction_votes;
        m.closed = Some(day);
        m.stage = stage;
        m.note = reason.to_owned();
        if stage != Stage::Revoked {
            let success = stage == Stage::Completed;
            body.remember_outcome(slot, &votes, success);
            let reputation = &mut body.reputation[slot];
            *reputation = reputation.saturating_add(if success { 3 } else { -5 }).clamp(-40, 40);
            if success {
                body.successes[slot] = body.successes[slot].saturating_add(1);
                for p in body.participation.values_mut().filter(|p|
                    p.joined == Some(slot) && (p.representative_until > day || p.chair_until > day)) {
                    p.delivered = p.delivered.saturating_add(1);
                }
            } else {
                body.setbacks[slot] = body.setbacks[slot].saturating_add(1);
            }
            self.org_registry.record_faction_result(id, slot, success);
        }
        let counts = &mut self.org_registry.councils.totals;
        match stage {
            Stage::Failed => counts.failed += 1,
            Stage::Revoked => counts.revoked += 1,
            Stage::Completed => counts.completed += 1,
            _ => unreachable!("terminal execution stage"),
        }
        Ok(())
    }

    fn follow_decision(&mut self, id: &OrgId, n: u64, day: i64) -> io::Result<()> {
        let m = self.motion(id, n)?;
        if !m.stage.binding() || m.decide > day { return Ok(()); }
        let raw = id.as_str();
        // Paired payments run after every chamber has dealt with revocations.
        if matches!(m.measure, Measure::Invest { .. } | Measure::Issue { .. }) { return Ok(()); }
        if let (Some(serial), Measure::Allocate(AllocationChange::Start(item))) = (m.project, &m.measure) {
            // A live order can outlast the mandate to *start*. Never free its
            // slot, re-purchase the goods, or refund a shipment on a timer.
            match self.allocation_phase(raw, item, serial) {
                Some(AllocationPhase::Active | AllocationPhase::Waiting) => return Ok(()),
                Some(AllocationPhase::Completed) => return self.close_motion(id, n, Stage::Completed,
                    "项目已按原流水履行"),
                Some(AllocationPhase::Terminated) => return self.close_motion(id, n, Stage::Revoked,
                    "原项目已按合同终止"),
                Some(AllocationPhase::Failed) => return self.close_motion(id, n, Stage::Failed,
                    "项目失败，已发生支出计入原账"),
                _ => return Err(invalid("决定对应项目流水缺失")),
            }
        }
        if self.org_registry.live(id).is_err() || self.political_successor(raw).is_some() || self.civic_retired(raw) {
            return self.close_motion(id, n, Stage::Failed, "实施主体已撤销或合并");
        }
        if !self.same_mandate(id, m) {
            return self.close_motion(id, n, Stage::Failed, "原隶属关系已变更，决定不得用于后续关系");
        }
        if let Measure::ConsumerStore(g,q)=&m.measure{let (g,q)=(g.clone(),*q);return self.follow_store(id,n,day,&g,q);}
        if let Measure::BudgetSeats(pr)=m.measure{return self.follow_poll(id,n,day,pr);}
        if matches!(m.measure,Measure::LocalWorks{..}) {return self.await_local_works(id,n,day);}
        if matches!(m.measure,Measure::LayoffAid{..}|Measure::PooledAid{..}) {return self.follow_income(id,n,day);}
        if matches!(m.measure,Measure::Pension{..}) {return self.follow_pension(id,n,day);}
        if matches!(m.measure,Measure::InjuryAid{..}) {return self.follow_injury(id,n,day);}
        if matches!(m.measure,Measure::Consult(_)){return self.follow_consult(id,n,day);}
        if matches!(m.measure,Measure::StrikeAid{..}) {return self.follow_aid(id,n,day);}
        if matches!(m.measure,Measure::Bargain(_)) {return self.follow_bargain(id,n,day);}
        if matches!(m.measure,Measure::Conference(_)) {return self.follow_conference(id,n,day);}
        if matches!(m.measure,Measure::Mandate{..}) {return self.maintain_mandate(id,n,day);}
        if matches!(m.measure,Measure::Affiliation{action:AffiliationAction::RequireDisclosure,..})
            && self.appeal_ground(id,m,false).is_some(){return self.resolve_disclosure_appeal(id,n,false);}
        let due = m.implementation_day();
        let deadline = m.deadline;
        let measure = m.measure.clone();
        if day < due {
            let m = self.chamber_mut(id).motions.iter_mut().find(|a| a.number == n).unwrap();
            m.stage = Stage::Executing;
            m.note = format!("条款公布中，{} 生效", super::meeting_date(due));
            return Ok(());
        }
        match self.implement_measure(id, &measure) {
            Ok(Some(serial)) => {
                let m = self.chamber_mut(id).motions.iter_mut().find(|a| a.number == n).unwrap();
                m.project = Some(serial);
                m.stage = Stage::Executing;
                m.note = if matches!(&m.measure, Measure::Allocate(AllocationChange::Start(key)) if key.starts_with("reship:")) {
                    format!("续运授权 {serial} 沿用原设备名额，追加款须在 {} 当日结算结束前支付", meeting_date(m.deadline))
                } else {
                    format!("项目 {serial} 占用名额，等待实际履行")
                };
                Ok(())
            }
            Ok(None) => {
                self.close_motion(id, n, Stage::Completed, "决定已落实")?;
                if let Measure::Appoint(Principal::Person(person))
                    | Measure::FillDesignation { nominee: Principal::Person(person), .. } = &measure {
                    self.publish_election_result(id, n, person);
                }
                Ok(())
            }
            Err(e) if matches!(measure,Measure::Recall{..}) => self.close_motion(id,n,Stage::Failed,&e.to_string()),
            Err(e) if day >= deadline => self.close_motion(id, n, Stage::Failed, &format!("超过启动期限 · {e}")),
            Err(e) => {
                let m = self.chamber_mut(id).motions.iter_mut().find(|a| a.number == n).unwrap();
                m.stage = Stage::Executing;
                m.note = e.to_string();
                Ok(())
            }
        }
    }

    fn process_chamber(&mut self, id: &OrgId, day: i64) -> io::Result<()> {
        let mut due = Vec::new();
        let mut run = Vec::new();
        let withdrawn = self.org_registry.councils.sessions[id].participation.keys()
            .filter(|p| !self.council_member(id, p)).cloned().collect::<Vec<_>>();
        for person in withdrawn { self.leave_organization_factions(id.as_str(), &person); }
        self.consider_alternatives(id, day);
        for m in &mut self.chamber_mut(id).motions {
            if m.stage == Stage::Draft && m.review_day() <= day {
                m.stage = Stage::Review;
                m.note = "审议开放，表决日按届时有效资格计票".into();
            }
            if m.stage == Stage::Review && m.decide <= day { due.push(m.number); }
            if m.stage.binding() { run.push((!matches!(m.measure, Measure::Revoke(_)), m.number)); }
        }
        while let Some(number) = due.pop() {
            let first = self.motion(id, number)?;
            let mut batch = vec![number];
            due.retain(|&n| {
                if self.motion(id, n).is_ok_and(|m| m.measure.subject() == first.measure.subject()) {
                    batch.push(n);
                    false
                } else { true }
            });
            batch.sort_unstable();
            self.resolve_batch(id, &batch)?;
            // A lawful repeal takes effect at the vote, before publication of
            // the prior decision. Contract checks in implement_measure still
            // protect every paid or dispatched lot.
            for n in batch {
                let m = self.motion(id, n)?;
                if m.stage.binding() && matches!(m.measure, Measure::Revoke(_)) {
                    run.push((false, n));
                }
            }
        }
        // A duly passed repeal takes precedence over a still pending commission.
        run.sort_unstable();
        for (_, n) in run { self.follow_decision(id, n, day)?; }
        let chamber = self.chamber_mut(id);
        let term=chamber.term.as_ref().map(|t|t.motion);
        let receipt = chamber.subscriptions.as_ref().map(|r| r.adopted);
        let motions = &mut chamber.motions;
        let mut remove = motions.iter().filter(|m| m.stage.finished()).count().saturating_sub(HISTORY);
        if remove > 0 {
            let referenced = motions.iter().filter(|m| !m.stage.finished())
                .filter_map(|m| match m.measure { Measure::Revoke(n) => Some(n), _ => None }).collect::<Vec<_>>();
            let live: BTreeSet<_>=motions.iter().filter(|m|m.stage.open()).map(|m|m.number).collect();
            let mut rules:BTreeSet<_>=motions.iter().filter_map(|m|m.secret).collect();
            for d in (day.saturating_sub(9)..=day).chain(std::iter::once(i64::MAX)){if let Some(m)=broadcast_charter::room_rule(motions,d){rules.insert(m.number);}if let Some(m)=language_policy::rule(motions,d){rules.insert(m.number);}if let Some(m)=broadcast_charter::rule(motions,d){rules.insert(m.number);}}
            if let Some(m)=secrecy::rule(motions,i64::MAX){rules.insert(m.number);}
            if let Some(m)=secrecy::rule(motions,day){rules.insert(m.number);}
            motions.retain(|m| {
                let authority = m.stage == Stage::Completed &&
                    (term==Some(m.number) || matches!(m.measure,Measure::HomeAct{..}|Measure::Pension{..}|Measure::ScreenLimit{..}|Measure::ScreenPetition{..}|Measure::ScreenRestore{..})
                    || matches!(m.measure,Measure::Consult(_)) && m.closed.is_some_and(|d|day-d<=28) || m.seal.is_some_and(|s|live.contains(&s.target))
                    || matches!(m.measure, Measure::Subscriptions(_)) && m.closed == receipt
                    || matches!(m.measure, Measure::Allocate(AllocationChange::KitExecution { .. })));
                if remove > 0 && m.stage.finished() && !rules.contains(&m.number) && !authority && !referenced.contains(&m.number) {
                    remove -= 1;
                    false
                } else { true }
            });
        }
        Ok(())
    }

    pub(super) fn under_review_or_recent(&self, id: &OrgId, measure: &Measure) -> bool {
        let day = self.clock.current_day();
        self.organization_motions(id).iter().any(|m| m.measure.subject() == measure.subject()
            && (!m.stage.finished() || m.closed.is_some_and(|d| d + 56 > day)))
    }

    fn schedule_initiative(&self, id: &OrgId, sponsor: usize, measure: Measure) -> Option<ScheduledMotion> {
        if self.under_review_or_recent(id, &measure) { return None; }
        let date = self.draft_date(id, sponsor, &measure).ok()?;
        Some(ScheduledMotion { sponsor, measure, date, discussion: None })
    }

    fn discussion_draft(&self,row:&Org)->Option<ScheduledMotion> {
        if !matches!(row.kind(),Kind::Party|Kind::Guild) {return None;}
        let id=row.id();
        let raw=id.as_str();
        let (ideology,key,labour)=self.reading_circle(raw)?;
        if let Some(label)=labour {
            if let Some((slot,Measure::Position(axis,n)))=self.chapter_request_among(row,std::iter::once(PolicyAxis::Labour)) {
                if self.civic_chapter(raw)?.platform.program[axis as usize]<n && !self.survey_warns_position(raw,axis as usize,n) {
                    if let Some(mut draft)=self.schedule_initiative(id,slot,Measure::Position(axis,n)) {
                        draft.discussion=Some(label);
                        return Some(draft);
                    }
                }
            }
        }
        let (slot,measure)=self.platform_request_among(row,Some(ideology))?;
        let mut draft=self.schedule_initiative(id,slot,measure)?;
        draft.discussion=Some(key);
        Some(draft)
    }

    pub(in crate::formal_bootstrap) fn reading_agenda_subject(&self,raw:&str)->Option<&'static str> {
        let id=OrgId::new(raw).ok()?;
        self.business_need(self.meeting_body(&id).ok()?)?.discussion
    }

    // An ineligible or recently decided issue uses no place on this month's
    // agenda. Look for a different subject, without retrying it every day.
    fn business_need(&self, row: &Org) -> Option<ScheduledMotion> {
        let id = row.id();
        let raw = id.as_str();
        let lead = row.ruling_faction();
        let schedule = |slot, measure| self.schedule_initiative(id, slot, measure);
        if let Some(vacancy_day) = self.designation_vacancy(row) {
            if let Some(nominee) = self.org_registry.office(id)
                .and_then(|seat| self.automatic_designation(row, seat)) {
                let measure = Measure::FillDesignation { nominee, vacancy_day };
                if let Some(draft) = schedule(lead, measure) { return Some(draft); }
            }
        }
        for change in self.allocation_agenda(row) {
            let sponsor = if matches!(change.item(), "housing" | "activity" | "upkeep") {
                if row.kind().is_government() { 0 } else { (lead + 1) % row.factions().len() }
            } else { lead };
            if let Some(draft) = schedule(sponsor, Measure::Allocate(change)) { return Some(draft); }
        }
        if matches!(row.kind(), Kind::Guild | Kind::Party) && self.organization_fund(raw).is_none()
            && (self.volunteer_count(raw) > 0 || self.civic_organization(raw)
                .is_some_and(|c| c.initial_members_estimate > 0 && c.legality ==
                    super::super::organization_registration::CivicLegality::Legal)) {
            if let Some(draft) = schedule(lead, Measure::OpenFund) { return Some(draft); }
        }
        if !self.player_directs(raw) && (row.kind()==Kind::Department || row.kind().is_government()) {
            if let Some((pair,m,_))=self.joint_advice(id){
                if let Some(draft)=schedule(pair[0],m){return Some(draft);}
            }
            for m in self.home_agenda(row).into_iter().chain(self.budget_agenda(id)).chain(self.broadcast_agenda(id,true)).chain(self.bilingual_agenda(id,true)){
                if let Some(draft)=schedule(lead,m){return Some(draft);}
            }
        }
        if self.needs_subscription_rule(row) {
            if let Some(draft) = schedule(lead, Measure::Subscriptions(50)) { return Some(draft); }
        }
        for measure in self.investment_choices(row, true) {
            if let Some(draft) = schedule(lead, measure) { return Some(draft); }
        }
        let (slot, pressure) = row.factions().iter().enumerate()
            .map(|(i, f)| (i, f.discontent.get().max(row.demand(i).map_or(0, |d| d.progress.get()))))
            .max_by_key(|(_, v)| *v)?;
        if pressure >= 40 && row.charter().openness.get() < 100
            && self.civic_legality(raw) != Some(super::super::organization_registration::CivicLegality::Underground) {
            if let Some(draft) = schedule(slot, Measure::Disclosure(100)) { return Some(draft); }
        }
        if matches!(row.kind(),Kind::Party|Kind::Guild) && row.charter().openness.get()<100
            && self.reporting_opportunity(raw,true) {
            let next=(row.charter().openness.get()/25+1)*25;
            if let Some(draft)=schedule(slot,Measure::Disclosure(next)) {return Some(draft);}
        }
        if matches!(row.kind(),Kind::Party|Kind::Guild) {
            if pressure>=35 && !self.player_directs(raw) && self.secret_rule_change(row.id())==Some(Measure::Secrecy(true))
                && !self.organization_motions(row.id()).iter().any(|m|matches!(m.measure,Measure::Secrecy(_))) {
                if let Some(draft)=schedule(slot,Measure::Secrecy(true)){return Some(draft);}
            }
            if let Some((s,m))=self.disputed_seat(row) {
                if let Some(draft)=schedule(s,m) {return Some(draft);}
            }
        }
        if pressure >= 65 && row.kind() == Kind::Enterprise && !self.public_proprietor(row)
            && row.charter().distribution == Distribution::Dividends {
            if let Some(draft) = schedule(slot, Measure::Distribution(Distribution::ProfitSharing)) {
                return Some(draft);
            }
        }
        if let Some((_,Measure::Position(axis,new)))=self.chapter_request(row) {
            if self.survey_warns_position(raw,axis as usize,new) {
                if let Some((slot,measure))=self.chapter_request_except(row,Some(axis)) {
                    if let Some(draft)=schedule(slot,measure) {return Some(draft);}
                }
            }
        }
        if matches!(row.kind(),Kind::Party|Kind::Guild) && !self.player_directs(raw)
            && self.antiwar_reading_circle(raw) && self.petition_preference(raw,true)>0 {
            if let Some(mut draft)=self.peace_petition(raw).and_then(|m|schedule(1,m)) {
                draft.discussion=Some("pacifism");
                return Some(draft);
            }
        }
        if matches!(row.kind(),Kind::Party|Kind::Guild) && !self.player_directs(raw) {
            if let Some(draft)=self.pool_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.income_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.pension_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.injury_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.relief_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.arbitration_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.sector_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if self.bargaining_agent(id)!=Some(self.player.as_str()) {
                if let Some(draft)=self.consult_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            }
            if let Some(draft)=self.hours_agenda(id).filter(|_|!self.awaiting_sector_invite(id)).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.wage_agenda(id).filter(|_|!self.awaiting_sector_invite(id)).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.consumer_agenda(id).and_then(|m|schedule(lead,m)){return Some(draft);}
            if let Some(draft)=self.room_agenda(id,true).and_then(|m|schedule(slot,m)){return Some(draft);}
            if let Some(draft)=self.conference_start(id).and_then(|m|schedule(lead,m)) {return Some(draft);}
        }
        // A screened work can bring an already eligible local proposal
        // forward. Prior mandates, petitions and relief cases went first.
        if matches!(row.kind(),Kind::Party|Kind::Guild) && !self.player_directs(raw) {
            if let Some(housing)=self.film_policy_floor(raw){
                let axis=if housing{PolicyAxis::Spending}else{PolicyAxis::Labour};
                if let Some((slot,Measure::Position(_,new)))=self.chapter_request_among(row,std::iter::once(axis)){
                    if self.civic_chapter(raw).is_some_and(|c|new>c.platform.program[axis as usize])
                        && !self.survey_warns_position(raw,axis as usize,new) && !self.represents_faction(id,slot,&self.player){
                        if let Some(draft)=schedule(slot,Measure::Position(axis,new)){return Some(draft);}
                    }
                }
            }
        }
        if let Some(draft)=self.discussion_draft(row) {return Some(draft);}
        if let Some(draft)=self.chapter_request(row).and_then(|(slot, measure)| schedule(slot, measure))
            .or_else(|| self.local_platform_request(row).and_then(|(slot, measure)| schedule(slot, measure))) {
            return Some(draft);
        }
        if matches!(row.kind(),Kind::Party|Kind::Guild) && !self.player_directs(raw) {
            if let Some(m)=self.home_petition(id){
                if let Some(mut draft)=(1..row.factions().len())
                    .filter(|&s|!self.represents_faction(id,s,&self.player))
                    .find_map(|s|schedule(s,m.clone())) {
                    draft.discussion=Some("anti_colonialism");
                    return Some(draft);
                }
            }
        }
        for issue in self.screen_agenda(id,true){
            if !self.represents_faction(id,lead,&self.player){if let Some(draft)=schedule(lead,issue){return Some(draft);}}
        }
        None
    }

    pub(in crate::formal_bootstrap) fn advance_councils(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        if self.org_registry.councils.day.is_some_and(|last| last >= day) { return Ok(()); }
        self.mature_savings(day)?;
        self.settle_bargains()?;
        let active: Vec<_> = self.org_registry.councils.sessions.iter()
            .filter(|(_, body)| !body.participation.is_empty() || body.motions.iter().any(|m| !m.stage.finished()))
            .map(|(id, _)| id.clone()).collect();
        for id in &active { self.process_chamber(id, day)?; }
        let terms:Vec<_>=self.org_registry.councils.sessions.iter().filter(|(_,body)|body.term.is_some())
            .map(|(id,_)|id.clone()).collect();
        for id in terms{self.consider_ministry(&id)?;}
        self.hear_sector_invitations();
        for id in &active {
            if let Some(n)=self.organization_motions(id).iter().find(|m|m.stage==Stage::Executing
                && m.signature.is_some() && matches!(m.measure,Measure::Conference(_))).map(|m|m.number) {
                self.settle_conference(id,n)?;
            }
        }
        self.settle_placements(day)?;
        self.review_chapter_hearings(day)?;

        // Stagger ordinary review across the same four-week commercial period.
        // The daily pass only borrows row keys. No person lists are materialized.
        let polls=self.org_registry.iter().enumerate()
            .filter(|(i,row)|*i%28==(day-1).rem_euclid(28) as usize
                && row.status()==Status::Active && self.convened(row) && self.civic_chapter(row.id().as_str()).is_some())
            .filter_map(|(_,row)|{
                let (slot,Measure::Position(axis,value))=self.chapter_request(row)? else {return None};
                self.schedule_initiative(row.id(),slot,Measure::Position(axis,value))?;
                Some((row.id().as_str().to_owned(),axis as usize,value))
            }).collect::<Vec<_>>();
        for (id,axis,value) in polls {self.record_chapter_estimate(&id,axis,value);}
        // Index the current paid issues once. The firm sees only a reason to
        // deliberate. Neither the roster nor the individual wage claim is published.
        let shops=self.shop_reading_cases();
        let proposals = self.org_registry.iter().enumerate()
            .filter(|(i, row)| *i % 28 == (day - 1).rem_euclid(28) as usize
                && row.status() == Status::Active && self.convened(row))
            .filter_map(|(_, row)| {
                let id=row.id();
                let draft=self.business_need(row).or_else(||{
                    if shops.is_empty() || row.kind()!=Kind::Enterprise || self.public_proprietor(row)
                        || row.charter().power==Power::Members || self.player_directs(id.as_str()){return None;}
                    let groups=shops.get(self.organization(id.as_str())?.firm.as_ref()?)?;
                    if !groups.iter().any(|workers|workers.iter().all(|who|
                        self.effective_organization_role(id.as_str(),who)==Some(
                            super::super::organization_registration::OrganizationRole::Employee)
                            && self.council_member(id,who))){return None;}
                    // Ordinary grassroots initiative. No proxy, pledge or change
                    // in the franchise until the existing amendment passes.
                    let mut draft=(1..row.factions().len())
                        .filter(|&slot| !self.represents_faction(id,slot,&self.player))
                        .find_map(|slot|self.schedule_initiative(id,slot,Measure::Franchise(Power::Members)))?;
                    draft.discussion=Some("workers_self_management");
                    Some(draft)
                })?;
                Some((id.clone(),draft))
            })
            .collect::<Vec<_>>();
        for (id, draft) in proposals {
            self.commit_motion(&id, draft.sponsor, draft.measure, draft.date);
            if let Some(key)=draft.discussion {
                let name=&self.research_foundation().society.topics[key].name;
                let note=format!("本地读者讨论 · {name} · 派系起草中，允许其他派系提交替案");
                if let Some(m)=self.chamber_mut(&id).motions.last_mut() {
                    m.note=note;
                }
            }
        }
        if day.rem_euclid(7) == 1 {
            for (issuer, other, action) in self.affiliation_agenda() {
                let id = OrgId::new(issuer)?;
                let row = self.org_registry.live(&id)?;
                let lead = row.ruling_faction();
                let slot = if matches!(action, AffiliationAction::Withdraw | AffiliationAction::Secede) {
                    (lead + 1) % row.factions().len()
                } else { lead };
                let proposal = Measure::Affiliation { other, action };
                if let Some(draft) = self.schedule_initiative(&id, slot, proposal) {
                    self.commit_motion(&id, draft.sponsor, draft.measure, draft.date);

                }
            }
        }
        self.hear_home_petitions(day,&active);
        // Ordinary initiative runs every 28 days. A venue needs seven
        // days for a petition and the legislature thirteen days for relief.
        let venues=self.org_registry.councils.sessions.values().flat_map(|body|body.motions.iter())
            .filter_map(|m|match &m.measure{
                Measure::ScreenLimit{host,..} if m.stage==Stage::Completed
                    && m.closed.is_some_and(|d|d<day && day-d<=7)=>OrgId::new(host).ok(),
                _=>None,
            }).collect::<std::collections::BTreeSet<_>>();
        for id in venues{
            let Ok(row)=self.meeting_body(&id) else{continue};
            if !self.convened(row) || self.organization_motions(&id).iter().any(|m|!m.stage.finished()){continue;}
            let slot=row.ruling_faction();
            if self.represents_faction(&id,slot,&self.player){continue;}
            if let Some(draft)=self.screen_agenda(&id,true).into_iter().find_map(|p|self.schedule_initiative(&id,slot,p)){
                self.commit_motion(&id,draft.sponsor,draft.measure,draft.date);
            }
        }
        self.present_screen_petitions(day,&active);
        self.org_registry.councils.day = Some(day);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_councils(&self) -> io::Result<()> {
        let today = self.clock.current_day();
        let book = &self.org_registry.councils;
        let bad = || invalid("组织议案、任期或执行记录不一致");
        if !self.valid_stores() || !self.valid_guarantees() || !self.valid_savings() || !self.valid_bargains() || book.day.is_none_or(|d| d < 0 || d > today) { return Err(bad()); }
        let mut earnings_cover = BTreeSet::new();
        let mut insured = BTreeSet::new();
        let mut unique = BTreeSet::new();
        let mut contracts = BTreeSet::new();
        let (mut reviewing, mut executing) = (0u64, 0u64);
        for (id, chamber) in &book.sessions {
            let row = self.org_registry.get(id)?;
            let seats = row.factions().len();
            if !self.valid_budget_elections(id,chamber,seats,today) || !chamber.valid_trust(seats) { return Err(bad()); }
            if seats > chamber.reputation.len() || chamber.reputation.iter().any(|v| !(-40..=40).contains(v)) {
                return Err(bad());
            }
            if let Some(policy) = &chamber.programme { policy.validate(today)?; }
            if let Some(rule) = &chamber.subscriptions { self.validate_subscription_rule(id,rule,today)?; }
            self.validate_council_agreements(id, chamber, seats, &mut contracts)?;
            let mut chairs = BTreeSet::new();
            for (actor, p) in &chamber.participation {
                if !actor.starts_with("person:") || p.support.is_some_and(|s| s >= seats)
                    || p.joined.is_some() && p.joined != p.support
                    || p.joined.is_some() != p.joined_day.is_some()
                    || p.joined_day.is_some_and(|d| !(0..=today).contains(&d))
                    || p.pledged_until < 0 || p.representative_until < 0 || p.chair_until < 0
                    || p.pledged_until > today && p.support.is_none()
                    || (p.representative_until > today || p.chair_until > today) && p.joined.is_none()
                    || p.chair_until > today && !chairs.insert(p.joined) { return Err(bad()); }
            }
            for m in &chamber.motions {
                if let Measure::Allocate(AllocationChange::KitExecution {hold,operator,revision,resume,stops,..})=&m.measure {
                    if operator!=id.as_str() || stops.is_empty() || *resume!=(*revision%2==1)
                        || stops.windows(2).any(|p|p[0].0>=p[1].0)
                        || (m.stage==Stage::Completed)!=self.org_registry.allocation
                            .kit_execution_recorded(hold,*revision,operator,m.number) {return Err(bad());}
                }
                if m.number == 0 || m.number > book.totals.filed || !unique.insert(m.number)
                    || m.sponsor >= seats || m.opened < 0 || m.opened > today
                    || !m.decide.checked_sub(m.opened).is_some_and(|n| (DRAFT_DAYS + 1..=DRAFT_DAYS + REVIEW_DAYS).contains(&n))
                    || m.decide.checked_add(COMMISSION_DAYS) != Some(m.deadline)
                    || m.closed.is_some() != m.stage.finished()
                    || m.closed.is_some_and(|d| !(m.decide..=today).contains(&d))
                    || m.stage.open() && (m.decide <= today || m.tally != Tally::default())
                    || m.tally.checked_total().is_none()
                    || !self.valid_mandate_record(id,m,seats)
                    || !self.valid_home_record(id,m) || !self.valid_recall(id,m,seats) || !self.valid_secrecy(id,chamber,m) || !self.valid_broadcast_motion(id,m) || !self.valid_room_motion(id,m) || !self.valid_bilingual_motion(id,m) || !self.valid_screen_record(id,m)
                    || m.stage.binding() && m.cover.as_ref().is_some_and(|c|!insured.insert(c.person.as_str()))
                    || m.stage.binding() && m.income.as_ref().is_some_and(|c|!earnings_cover.insert(c.person.as_str()))
                    || matches!(m.measure,Measure::Pension{limit} if limit<=0
                        || (m.stage==Stage::Completed)!=book.savings.contains_key(&m.number))
                    || !self.valid_income(id,m) || !self.valid_injury(id,m) || !self.valid_aid(id,m) || !self.valid_consult(id,m)
                    || !self.valid_appeal(id,m) || !self.valid_wage_terms(id,m)
                    || !self.valid_conference(id,m,today)
                    || m.faction_votes.iter().enumerate().any(|(slot, vote)| vote.is_some()
                        && (slot >= seats || m.stage.open()))
                    || !m.stage.open() && m.decide > today
                    || matches!(m.measure, Measure::Revoke(n) if n == 0 || n >= m.number)
                    || m.affiliation_revision.is_some() && !matches!(m.measure, Measure::Affiliation { .. })
                    || matches!(&m.measure, Measure::Affiliation { other, .. }
                        if other == id.as_str() || OrgId::new(other).is_err())
                    || matches!(&m.measure,Measure::PeacePetition{government,opponent,declaration,declared}
                        if m.basis!=Power::Members || !self.valid_petition_record(government,opponent,declaration,*declared,m.opened))
                    || matches!(m.measure, Measure::Disclosure(n) if n > 100 || n % 25 != 0)
                    || matches!(m.measure, Measure::Position(_, n) if n > 10_000 || m.basis != Power::Members)
                    || matches!(m.measure, Measure::Levy { before, after, .. } if !row.kind().is_government()
                        || before > 10_000 || after > 10_000 || before == after || m.basis != Power::Members)
                    || matches!(m.measure, Measure::Subscriptions(n) if !subscriptions::RATES.contains(&n) || m.basis != Power::Members)
                    || matches!(&m.measure, Measure::Invest { issuer, units } if *units <= 0 || issuer == id.as_str()
                        || OrgId::new(issuer).is_err() || m.basis != Power::Members || row.kind() != Kind::Guild)
                    || matches!(&m.measure, Measure::Issue { subscriber, authorization, units }
                        if *units <= 0 || *authorization == 0 || *authorization >= m.number
                        || OrgId::new(subscriber).is_err() || m.basis != Power::Capital || row.kind() != Kind::Enterprise)
                    || matches!(m.measure, Measure::Appoint(Principal::Faction(i)) if i >= seats)
                    || matches!(&m.measure, Measure::FillDesignation { nominee, vacancy_day }
                        if !(0..=m.opened).contains(vacancy_day) || row.kind().is_government()
                            || row.kind() == Kind::MilitaryUnit
                            || matches!(nominee, Principal::Faction(i) if *i >= seats)
                            || matches!(nominee, Principal::Person(p) if !p.starts_with("person:")))
                    || matches!(m.measure, Measure::Allocate(ref change) if change.item().is_empty())
                    || m.stances.iter().any(|s| s.agreement == s.author.is_some()
                        || s.agreement && s.ballot != Ballot::Support
                        || s.author.as_ref().is_some_and(|p| !p.starts_with("person:"))
                        || matches!(s.principal, Principal::Faction(i) if i >= seats))
                    || m.stances.iter().map(|s| &s.principal).collect::<BTreeSet<_>>().len() != m.stances.len()
                { return Err(bad()); }
                if let Some(serial) = m.project {
                    let Measure::Allocate(AllocationChange::Start(item)) = &m.measure else { return Err(bad()) };
                    if self.allocation_phase(id.as_str(), item, serial).is_none() { return Err(bad()); }
                }
                reviewing += u64::from(m.stage.open());
                executing += u64::from(m.stage.binding());
            }
        }
        let t = book.totals;
        if t.approved.checked_add(t.rejected).and_then(|n| n.checked_add(reviewing)) != Some(t.filed)
            || t.completed.checked_add(t.failed).and_then(|n| n.checked_add(t.revoked))
                .and_then(|n| n.checked_add(executing)) != Some(t.approved) {
            return Err(bad());
        }
        Ok(())
    }
}
