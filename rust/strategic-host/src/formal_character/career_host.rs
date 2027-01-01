use super::{invalid, InitialWorld, MINUTES_PER_DAY};
use crate::formal_character::{career::{CareerStanding, PlayerCareer}, StarterItem};
use std::io;

impl InitialWorld {
    pub fn player_career(&self) -> &PlayerCareer { &self.character_engine.career }

    fn employer_in_wind_down(&self, firm: &str) -> bool {
        let org = self.work_opening.organization(firm).map(str::to_owned).or_else(||
            self.enterprise_opening.industry.get(firm).or_else(||
                self.enterprises.workshops.get(firm).map(|w| &w.plant)).map(|p| p.organization()));
        org.as_deref().is_some_and(|id| self.auctions().active.contains_key(id)
            || self.finance.private_credit.active_operator(id) != Some(id))
    }

    pub(super) fn player_work_interrupted(&self) -> bool {
        self.player_current_place().and_then(|p|
            self.administrative_opening.district_for_place(p, self.place_coordinates(p)))
            .and_then(|id| self.administration().get(id)).is_some_and(|d| d.contested)
    }

    // A dividend can only be paid by the company itself, never by a director's
    // personal account, out of retained operating profit after senior claims.
    pub(in crate::formal_bootstrap) fn distribution_room(&self, org: &str, minute: i64) -> Option<(String, i64)> {
        if self.org_registry.reporting_row(org)?.charter().distribution != crate::org_core::Distribution::Dividends {
            return None;
        }
        self.earned_surplus(org, minute)
    }

    pub(in crate::formal_bootstrap) fn earned_surplus(&self, org: &str, minute: i64) -> Option<(String, i64)> {
        if !self.organization_operating(org) { return None; }
        let registration = self.organization(org)?;
        let firm = registration.firm.as_deref()?;
        if self.employer_in_wind_down(firm) || self.enterprises.stopped.contains(firm)
            || self.finance.private_credit.sites.get(org).is_some_and(|s| s.original_equity_extinguished)
        { return None; }
        let a = self.ledger.default_account(firm)?;
        if registration.account.as_deref() != Some(a.account_id) { return None; }
        let unpaid = self.wages.unpaid_for(a.account_id);
        let free = i128::from(a.available) - i128::from(unpaid)
            - i128::from(self.ledger.dividend_guard(a.account_id, firm).max(0));
        let retained = self.ledger.retained_for_dividend(a.account_id, minute);
        let room = i64::try_from(free.min(retained)).ok().filter(|n| *n > 0)?;
        Some((a.account_id.to_owned(), room))
    }

    fn close_player_distributions(&mut self, day: u32, minute: i64) -> io::Result<()> {
        if day == 0 || day % 7 != 0 || day <= self.character_engine.last_dividend_day { return Ok(()); }
        let player = self.player.clone();

        // The original opening certificate is used only until an authoritative
        // share register exists. A sale or receivership extinguishes this claim.
        if let Some(org) = self.character_engine.starter_equity_org.clone().filter(|id|
            self.character_engine.starter == Some(StarterItem::Equity)
            && !self.enterprises.equity.contains_key(id)) {
            if let Some((from, available)) = self.distribution_room(&org, minute) {
                let firm = self.organization(&org).and_then(|row| row.firm.as_deref());
                if firm.is_some_and(|f| self.auctions().last_sale(f).is_none()) {
                    let earned = self.ledger.operating_result(&from, i64::from(day).saturating_sub(6)).max(0);
                    let pool = i128::from(available).min(earned);
                    let payout = (pool * i128::from(self.character_engine.starter_equity_share_bps.min(10_000)) / 10_000) as i64;
                    if payout > 0 {
                        let to = self.ledger.default_account(&player).ok_or_else(|| invalid("missing shareholder account"))?.account_id.to_owned();
                        self.ledger.transfer(&format!("char_equity_div:{org}:{day}"), &from, &to, payout, minute, "dividend", &org)?;
                    }
                }
            }
        }
        self.character_engine.last_dividend_day = day;
        Ok(())
    }

    pub(super) fn settle_player_career_day(&mut self, day: u32, player_worked: bool) -> io::Result<()> {
        if !self.player_alive() { return Ok(()); }
        let player = self.player.clone();
        let previous = if self.character_engine.career.person == player {
            self.character_engine.career.clone()
        } else { PlayerCareer::default() };
        if previous.through_day >= day { return Ok(()); }
        let minute = self.clock.snapshot().total_minutes;
        self.close_player_distributions(day, minute)?;
        self.close_successor_certificate(day,minute)?;

        let home = self.player_home().to_owned();
        let moved = !previous.home.is_empty() && previous.home != home;
        let conflict = self.player_work_interrupted();
        let contract = self.work.contract(&self.work_opening, &player);
        let mut employer = contract.map(|j| j.employer.clone());
        let away_from_job = contract.is_some_and(|j| j.place != home);
        let closed = employer.as_ref().or(previous.employer.as_ref())
            .is_some_and(|firm| self.employer_in_wind_down(firm));
        // A temporary journey is not a resignation. Wind-down or a registered
        // relocation away from the job ends future shifts, never earned wages.
        if employer.is_some() && (closed || (moved && away_from_job)) {
            self.work.release(&player)?;
            self.release_ended_employment_offices(&player);
            self.travel.disable_commute();
            employer = None;
        }
        let start = minute - MINUTES_PER_DAY;
        let has_previous = previous.through_day.checked_add(1) == Some(day) && !previous.person.is_empty();
        let mut totals = [0i128; 2];
        let mut boundary = [0i128; 2];
        for r in self.ledger.personal_receipts(&player)
            .take_while(|r| r.minute >= start).filter(|r| r.incoming) {
            if r.minute == start && !has_previous { continue; }
            let i = match r.kind { "wage" => 0, "dividend" => 1, _ => continue };
            totals[i] += i128::from(r.amount);
            if r.minute == minute { boundary[i] += i128::from(r.amount); }
        }
        if has_previous {
            totals[0] -= i128::from(previous.boundary_salary);
            totals[1] -= i128::from(previous.boundary_dividend);
        }
        let checked = |n: i128| i64::try_from(n).ok().filter(|v| *v >= 0)
            .ok_or_else(|| invalid("personal receipts out of range"));
        let (salary, dividend) = (checked(totals[0])?, checked(totals[1])?);
        let shifts = if previous.employer == employer { previous.completed_shifts } else { 0 };
        let completed = player_worked && employer.is_some();
        let shifts = shifts.saturating_add(u16::from(completed));
        // Completed shifts build local contacts and professional standing. Neither
        // number credits the wallet, changes a recipe, nor replaces a vacancy.
        let reputation = previous.professional_reputation.saturating_add(u16::from(completed)*4).min(10_000);
        let contacts = previous.professional_contacts.saturating_add(u16::from(completed)).min(10_000);
        let managing = self.work.contract(&self.work_opening, &player)
            .is_some_and(|j| self.work_opening.manager_job(&j.id).is_some());
        let standing = if conflict { CareerStanding::WorkInterruptedByConflict }
            else if closed { CareerStanding::EmployerLiquidated }
            else if moved { CareerStanding::Resettling }
            else if managing { CareerStanding::Manager }
            else if employer.is_some() && shifts >= 14 { CareerStanding::EstablishedWorker }
            else if employer.is_some() { CareerStanding::Employee }
            else if dividend > 0 || self.enterprises.equity.values()
                .any(|e| e.shares.get(&player).is_some_and(|&n| n > 0)) { CareerStanding::CapitalOwner }
            else { CareerStanding::SeekingWork };
        self.character_engine.career = PlayerCareer { person: player, through_day: day, standing, home,
            employer, completed_shifts: shifts, salary_centimes: salary, dividend_centimes: dividend,
            professional_reputation: reputation, professional_contacts: contacts,
            boundary_salary: checked(boundary[0])?, boundary_dividend: checked(boundary[1])? };
        Ok(())
    }

    /// Accept a better registered post without discarding the old contract
    /// first, including advancement to a better-paying local employer. Ordinary
    /// notice, eligibility, vacancy, and payroll-funding gates still apply.
    pub fn accept_player_career_promotion(&mut self, next_job: &str) -> io::Result<()> {
        let player = &self.player;
        let current = self.work.contract(&self.work_opening, player).ok_or_else(|| invalid("没有原岗位"))?;
        let career = &self.character_engine.career;
        if career.person != *player || career.employer.as_deref() != Some(current.employer.as_str())
            || career.standing != CareerStanding::EstablishedWorker || career.professional_reputation < 56 || career.professional_contacts < 14
            || self.player_work_interrupted() || self.work.booking(player).is_some() || !self.eligible_for_civil_work(player) {
            return Err(invalid("目前不能转任新职"));
        }
        let place = self.player_current_place();
        let next = self.work.local_jobs(&self.work_opening, player, place, self.clock.current_day())
            .find(|j| j.id == next_job && j.wage_per_hour > current.wage_per_hour
                && !self.employer_in_wind_down(&j.employer) && self.ledger.default_account(&j.employer).is_some_and(|a|
                    j.wage_per_hour.checked_mul(j.hours).is_some_and(|cost| i128::from(a.available)
                        >= i128::from(cost) + i128::from(self.wages.unpaid_for(a.account_id))))
                && self.work.vacancies(j) > 0 && self.can_take_organization_job(player, j)
                && self.can_access_player_job(&j.id)).cloned().ok_or_else(|| invalid("当地没有可升任的空缺"))?;
        let changed_employer = current.employer != next.employer;
        self.work.promote_to_vacancy(player, &next)?;
        if changed_employer {
            self.release_ended_employment_offices(&self.player.clone());
            self.travel.disable_commute();
        }
        self.character_engine.career.employer = Some(next.employer.clone());
        self.character_engine.career.completed_shifts = 0;
        self.character_engine.career.standing = CareerStanding::Employee;
        Ok(())
    }
}

use crate::formal_character::career_events::{CareerVisit, Commission, FieldCareer};
use crate::formal_bootstrap::organization_diplomacy::{DiplomaticAction,DiplomaticOrder,TreatyKind};
use crate::land_battle::{LandBattleOutcome,LandTeam};

impl InitialWorld {
    fn career_host_location(&self, visit:&CareerVisit) -> Option<String> {
        let host=match visit {
            CareerVisit::TradeEnvoy{issuer,host} => {
                if issuer==host || !self.player_directs(issuer) || !self.diplomatic_actor(host) {return None;}
                host
            }
            CareerVisit::PatentIntroduction{buyer,grantor,process} => {
                if buyer==grantor || !self.player_controls_research(buyer)
                    || !matches!(process.as_str(),"steam_railway"|"machine_tools")
                    || !self.public_drawings(buyer).iter().any(|&(s,t)|s==grantor && t==process) {return None;}
                grantor
            }
        };
        Some(self.organization(host)?.place.clone())
    }

    /// Booking uses exactly the ordinary passenger gates, seats, fare payment,
    /// disruption and refund. No ambassador can negotiate while still at sea.
    pub fn depart_career_visit(&mut self, visit:CareerVisit) -> io::Result<u64> {
        self.ensure_no_incomplete_day()?;
        if self.character_engine.commission.is_some(){return Err(invalid("尚有未结行程"));}
        let destination=self.career_host_location(&visit).ok_or_else(||invalid("无有效委任或接洽对象"))?;
        let person=self.player.clone();
        if self.current_place(&person)==Some(destination.as_str()){return Err(invalid("接洽双方已在同地"));}
        self.travel_person_to(&person,&destination,crate::transport::ModeSet::ALL)?;
        let ticket=self.career_ticket().ok_or_else(||invalid("未取得旅票"))?;
        self.character_engine.commission=Some(Commission{person,ticket,destination,visit,arrived:false});
        Ok(ticket)
    }

    pub(in crate::formal_bootstrap) fn arrive_career_visit(&mut self, ticket:u64, delivered:bool) {
        let Some(row)=self.character_engine.commission.as_ref().filter(|r|r.ticket==ticket) else{return};
        if !delivered || row.person!=self.player || self.last_station()!=row.destination {
            self.character_engine.commission=None;
            return;
        }
        self.character_engine.commission.as_mut().unwrap().arrived=true;
    }

    pub fn patent_visit_status(&self)->Option<(u64,bool)> {
        let r=self.character_engine.commission.as_ref()?;
        (r.person==self.player && matches!(&r.visit,CareerVisit::PatentIntroduction{..})).then_some((r.ticket,r.arrived))
    }

    pub fn withdraw_career_visit(&mut self) {
        // An abandoned commission does not cancel or refund a paid journey.
        self.character_engine.commission=None;
    }

    // Ordinary travel also permits an in-person signature. A matching
    // commission, if present, additionally requires its own delivered ticket.
    pub(in crate::formal_bootstrap) fn present_drawings(&mut self,buyer:&str,seller:&str,tech:&str)
        ->io::Result<crate::formal_bootstrap::tech::DrawingDecision> {
        use crate::formal_bootstrap::tech::DrawingDecision;
        let ticket=self.character_engine.commission.as_ref().filter(|r|matches!(&r.visit,
            CareerVisit::PatentIntroduction{buyer:b,grantor:g,process:p} if b==buyer && g==seller && p==tech));
        if ticket.is_some_and(|r|!r.arrived || r.person!=self.player
            || self.player_current_place()!=Some(r.destination.as_str())) {
            return Err(invalid("本次访厂尚未到站"));
        }
        let ticket=ticket.map(|r|r.ticket);
        let decision=self.sign_drawings(buyer,seller,tech,true)?;
        if let Some(serial)=ticket.filter(|_|decision!=DrawingDecision::Rejected) {
            self.character_engine.commission=None;
            if decision==DrawingDecision::Paid {
                self.report_career_change(&self.player.clone(),serial,"visit","工艺许可成交","来访企业已支付工艺许可费。");
            }
        }
        Ok(decision)
    }
    /// The visitor may present the proposal, not presume the host's assent.
    /// Commercial introductions close only on an actual funded licence.
    pub fn conclude_career_visit(&mut self) -> io::Result<bool> {
        self.ensure_no_incomplete_day()?;
        let row=self.character_engine.commission.clone().ok_or_else(||invalid("没有待办委任"))?;
        if !row.arrived || row.person!=self.player || self.current_place(&row.person)!=Some(row.destination.as_str())
            || self.career_host_location(&row.visit).as_ref()!=Some(&row.destination){return Err(invalid("未到任所或委任已失效"));}
        let accepted=match row.visit {
            CareerVisit::TradeEnvoy{issuer,host} => {
                let order=DiplomaticOrder{id:self.next_diplomatic_order_id(),issuer,counterparty:host,
                    decision:DiplomaticAction::Conclude{treaty:TreatyKind::TradeAgreement,until_day:None}};
                self.submit_proposal(order)?
            }
            CareerVisit::PatentIntroduction{buyer,grantor,process} => self.purchase_workshop_license(&buyer,&grantor,&process)?
        };
        self.character_engine.commission=None;
        if accepted {self.report_career_change(&row.person,row.ticket,"visit","使团办结公事","来使抵达任所，双方议定所请事项。");}
        Ok(accepted)
    }

    pub(in crate::formal_bootstrap) fn record_command_service(&mut self, outcome:LandBattleOutcome){
        let Some(duty)=self.player_field_duty().filter(|d| d.commanding) else{return};
        let Some(b)=self.land_battle_record().filter(|b| b.started_minute.is_some_and(|m|duty.joined_minute<=m)
            && b.battle.outcome==Some(outcome)) else{return};
        let Some(crate::formal_service::ServiceTarget::Strategic(unit))=self.player_service() else{return};
        let winner=match outcome {LandBattleOutcome::FriendlyVictory=>LandTeam::Friendly,
            LandBattleOutcome::OpposingVictory=>LandTeam::Opposing,_=>return};
        if self.battle_army_id(winner)!=Some(unit.as_str()) || duty.condition!=crate::formal_service::DutyCondition::Active{return;}
        let id=b.id;
        let person=self.player.clone();
        let row=self.character_engine.field_career.get_or_insert_with(||FieldCareer{person:person.clone(),..Default::default()});
        if row.person!=person || row.through_battle>=id{return;}
        row.through_battle=id;
        row.seniority=row.seniority.saturating_add(1);
        row.wounded_retired=false;
        self.report_career_change(&person,id,"field","军官战功叙任","军部据本役名册与结报，核叙在任军官资次。");
    }

    pub fn retire_wounded_officer(&mut self)->io::Result<()>{
        self.ensure_no_incomplete_day()?;
        let person=self.player.clone();
        let Some(crate::formal_service::ServiceTarget::Strategic(id))=self.player_service().cloned() else{return Err(invalid("不在军籍"));};
        if self.player_field_duty().is_none_or(|d| !d.commanding || d.condition!=crate::formal_service::DutyCondition::Wounded)
            || self.armies.engaged(&id) || self.army_unavailable_for_land(&id){return Err(invalid("不合伤退条件"));}
        self.release_wounded_commander(&id)?;
        self.service.release_named(&person);
        let row=self.character_engine.field_career.get_or_insert_with(||FieldCareer{person:person.clone(),..Default::default()});
        row.wounded_retired=true;
        self.report_career_change(&person,self.clock.snapshot().total_minutes as u64,"retirement","军官因伤退役","据军医与服役名册，本员退出现役。");
        Ok(())
    }
}

impl InitialWorld {
    fn close_successor_certificate(&mut self,day:u32,minute:i64)->io::Result<()>{
        let Some((original,org,stake))=self.estates.certificate.as_ref() else{return Ok(())};
        let slot=org.bytes().fold(0u32,|a,b| a.wrapping_mul(31).wrapping_add(u32::from(b)))%7;
        if day%7!=slot || self.estates.certificate_day.is_some_and(|d|d>=day){return Ok(());}
        let firm=self.organization(org).and_then(|o|o.firm.as_deref());
        if self.enterprises.equity.contains_key(org) || firm.is_none_or(|f|self.auctions().last_sale(f).is_some()){
            self.estates.certificate=None; self.estates.certificate_day=None; return Ok(());
        }
        if let Some((from,available))=self.distribution_room(org,minute){
            // Do not count the period before the preceding distribution/handover.
            let since=i64::from(self.estates.certificate_day.unwrap_or(day.saturating_sub(7))).saturating_add(1);
            let earnings=self.ledger.operating_result(&from,since).max(0);
            let n=(i128::from(available).min(earnings)*i128::from(*stake)/10_000) as i64;
            if n>0{
                let to=self.ledger.default_account(self.estate_owner(original)).ok_or_else(||invalid("权益受领账户缺失"))?.account_id.to_owned();
                self.ledger.transfer(&format!("estate-cert:{org}:{day}"),&from,&to,n,minute,"dividend",org)?;
            }
        }
        self.estates.certificate_day=Some(day); Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_career_visits(&self)->io::Result<()>{
        if let Some(r)=&self.character_engine.commission{
            let host=match &r.visit{
                CareerVisit::TradeEnvoy{issuer,host} if issuer!=host && self.organization(issuer).is_some()=>host,
                CareerVisit::PatentIntroduction{buyer,grantor,process} if buyer!=grantor && self.organization(buyer).is_some()
                    && matches!(process.as_str(),"machine_tools"|"steam_railway")=>grantor,
                _=>return Err(invalid("invalid career appointment"))
            };
            if r.person!=self.player || r.ticket==0 || self.organization(host).is_none_or(|o|o.place!=r.destination)
                || !r.arrived && self.career_ticket()!=Some(r.ticket){
                return Err(invalid("invalid career journey or addressee"));
            }
        }
        if self.character_engine.field_career.as_ref().is_some_and(|r|r.person!=self.player
            || u64::from(r.seniority)>r.through_battle){return Err(invalid("invalid field career"));}
        Ok(())
    }
}
