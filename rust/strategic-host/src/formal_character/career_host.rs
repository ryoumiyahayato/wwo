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
    fn career_distribution_room(&self, org: &str, minute: i64) -> Option<(String, i64)> {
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
        // A named shareholder participates according to the live cap table.
        // No treasury interest or percentage bonus is issued to the player.
        let player = self.player.clone();
        let declared: Vec<_> = self.enterprises.equity.iter().filter_map(|(id, e)| {
            if e.shares.get(&player).copied().unwrap_or_default() == 0
                || !self.org_can_operate(id, &e.manager)
                || e.shares.keys().any(|person| self.ledger.default_account(person).is_none()) { return None; }
            let (_, available) = self.career_distribution_room(id, minute)?;
            let firm = self.organization(id)?.firm.as_deref()?;
            let earned = self.ledger.operating_result(self.ledger.default_account(firm)?.account_id,
                i64::from(day).saturating_sub(6));
            let amount = i128::from(available).min(earned.max(0)/2);
            (amount > 0).then(|| (id.clone(), e.manager.clone(), amount as i64))
        }).collect();
        for (id, manager, amount) in declared {
            self.distribute_character_dividend(&manager, &id, amount)?;
        }

        // The original opening certificate is used only until an authoritative
        // share register exists. A sale or receivership extinguishes this claim.
        if let Some(org) = self.character_engine.starter_equity_org.clone().filter(|id|
            self.character_engine.starter == Some(StarterItem::Equity)
            && !self.enterprises.equity.contains_key(id)) {
            if let Some((from, available)) = self.career_distribution_room(&org, minute) {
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
        self.work.promote_to_vacancy(player, &next)?;
        self.character_engine.career.employer = Some(next.employer.clone());
        self.character_engine.career.completed_shifts = 0;
        self.character_engine.career.standing = CareerStanding::Employee;
        Ok(())
    }
}

