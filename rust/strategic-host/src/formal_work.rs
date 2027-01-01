use crate::{
    diagnostics::Diagnostic,
    formal_clock::{GameClock, MINUTES_PER_DAY, MINUTES_PER_HOUR},
    formal_ledger::{Ledger, MAX_AMOUNT},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

#[derive(Clone, Default, Deserialize)]
pub(crate) struct WorkOpening {
    jobs: Vec<Job>,
    #[serde(skip)]
    jobs_by_place: BTreeMap<String, Vec<usize>>,
    #[serde(skip)]
    job_index: BTreeMap<String, usize>,
    // Appointed posts share the shop's terms, never its public counter vacancy.
    #[serde(skip)]
    managers: BTreeMap<String, Job>,
    firms: Vec<Firm>,
    #[serde(default)]
    market_employers: BTreeMap<String, String>,
    actors: Vec<Actor>,
    information: Vec<Notice>,
    #[serde(default)]
    labor_response_policies: Vec<LaborResponse>,
}

#[derive(Clone, Deserialize)]
pub struct Job {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    pub employer: String,
    pub place: String,
    pub positions: usize,
    pub hours: i64,
    pub wage_per_hour: i64,
    pub wage_delay: i64,
    skill: u64,
    #[serde(default)]
    notice_delay: i64,
}

#[derive(Clone, Deserialize)]
struct Firm {
    id: String,
    account_id: String,
    cash: i64,
    host_organization_id: String,
    #[serde(skip)]
    regional: bool,
}

#[derive(Clone, Deserialize)]
struct Actor { id: String, skill: u64, control: String }

#[derive(Clone, Deserialize)]
struct Notice { actor: String, kind: String, candidate: String, delivery_day: i64 }

#[derive(Clone, Deserialize)]
struct LaborResponse { actor: String, arrears_days: i64 }

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FactoryBooking {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<String>,
    pub site: String,
    pub operator: String,
    pub start: i64,
    pub end: i64,
    pub rank: u32,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkState {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) industrial: BTreeMap<String, FactoryBooking>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) factory_staff: BTreeMap<String, FactoryBooking>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) factory_history: BTreeMap<String, Vec<FactoryBooking>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) dock: BTreeMap<String, DockBooking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_dock: Option<(String, DockBooking, bool)>,
    contracts: BTreeMap<String, String>,
    bookings: BTreeMap<String, i64>,
    #[serde(default)]
    local_notices: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    referrals: BTreeMap<String, BTreeMap<String, i64>>,
}

#[derive(Clone, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DockBooking {
    // Zero is a revocable application. Positive ranks are assigned at 23:00.
    pub(crate) rank: u32,
    pub(crate) day: i64,
    pub(crate) shop: String,
    pub(crate) center: String,
}

impl WorkOpening {
    pub(crate) fn dock_job(&self, id: &str) -> Option<Job> {
        let mut job = self.entry_job(id.strip_prefix("dock:")?)?.clone();
        if !self.managers.contains_key(&format!("manager:{}", job.employer)) || job.wage_delay != 1 { return None; }
        job.id = id.to_owned();
        job.hours = 1;
        job.label = Some("短驳卸货".into());
        Some(job)
    }
    pub(crate) fn load(resolve: impl Fn(&str, &str) -> Option<String>) -> io::Result<Self> {
        let regions: &[(&str, &str, &[u8])] = &[
            ("country_fra", "place:paris", include_bytes!("../../../data/formal/paris_employment_opening_r1.json")),
            ("empire_of_japan", "place:yokohama", include_bytes!("../../../data/formal/yokohama_employment_1900.json")),
        ];
        let mut opening = Self::default();
        for &(unit, anchor, bytes) in regions {
            if resolve(unit, anchor).is_none() { continue; }
            let mut region: Self = serde_json::from_slice(bytes)?;
            for job in &mut region.jobs {
                job.place = resolve(unit, &job.place).ok_or_else(|| invalid("unknown regional workplace"))?;
            }
            for (owner, organization) in region.market_employers {
                if owner != format!("market:legacy_aggregate:{unit}") || organization.is_empty()
                    || opening.market_employers.insert(owner, organization).is_some() {
                    return Err(invalid("invalid regional market employer"));
                }
            }
            opening.jobs.extend(region.jobs);
            opening.firms.extend(region.firms);
            opening.actors.extend(region.actors);
            opening.information.extend(region.information);
            opening.labor_response_policies.extend(region.labor_response_policies);
        }
        for (index, job) in opening.jobs.iter().enumerate() {
            if opening.job_index.insert(job.id.clone(), index).is_some() || !(1..=24).contains(&job.hours) || job.positions == 0
                || !(0..=MAX_AMOUNT / job.hours.max(1)).contains(&job.wage_per_hour)
                || !(0..=365).contains(&job.wage_delay)
                || !(0..=365).contains(&job.notice_delay)
                || opening.organization(&job.employer).is_none()
            {
                return Err(invalid("invalid formal opening employment terms"));
            }
            opening.jobs_by_place.entry(job.place.clone()).or_default().push(index);
        }
        Ok(opening)
    }

    pub(crate) fn open_accounts(&self, ledger: &mut Ledger) -> io::Result<()> {
        for firm in &self.firms {
            ledger.open_firm(&firm.id, &firm.account_id, firm.cash)?;
        }
        self.ensure_market_accounts(ledger)
    }

    pub(crate) fn ensure_market_accounts(&self, ledger: &mut Ledger) -> io::Result<()> {
        for market in self.market_employers.keys() {
            ledger.ensure_market_seller(market)?;
        }
        Ok(())
    }

    pub(crate) fn register_regional<'a>(&mut self, organizations: impl Iterator<Item = &'a crate::formal_bootstrap::organization_registration::Organization>) -> io::Result<()> {
        for organization in organizations {
            let Some(terms) = organization.terms else { continue };
            let firm = organization.firm.as_ref().ok_or_else(|| invalid("营业岗位缺少雇主"))?;
            let id = organization.jobs.first().ok_or_else(|| invalid("营业组织缺少岗位"))?;
            let account = organization.account.as_ref().ok_or_else(|| invalid("营业组织缺少账户"))?;
            if terms.positions == 0 || !(1..=24).contains(&terms.hours) || !(0..=365).contains(&terms.wage_delay)
                || !(1..=MAX_AMOUNT / terms.hours).contains(&terms.wage_per_hour)
                || self.firms.iter().any(|row| row.id == *firm || row.account_id == *account)
                || self.job_index.contains_key(id) {
                return Err(invalid("营业岗位条款无效或登记重复"));
            }
            // Positive opening cash issues currency. A regional shop can instead
            // draw once from settled working capital when it has a real order.
            self.firms.push(Firm { id: firm.clone(), account_id: account.clone(), cash: 0,
                host_organization_id: organization.id.clone(), regional: true });
            let counter = Job { id: id.clone(), label: None, employer: firm.clone(), place: organization.place.clone(),
                positions: terms.positions, hours: terms.hours, wage_per_hour: terms.wage_per_hour,
                wage_delay: terms.wage_delay, skill: terms.skill, notice_delay: 0 };
            let manager = Job { id: format!("manager:{firm}"), label: Some("商号经理".into()),
                positions: 1, ..counter.clone() };
            self.managers.insert(manager.id.clone(), manager);
            self.job_index.insert(counter.id.clone(), self.jobs.len());
            self.jobs_by_place.entry(counter.place.clone()).or_default().push(self.jobs.len());
            self.jobs.push(counter);
        }
        Ok(())
    }

    pub(crate) fn unfunded_regional_shop(&self, firm: &str, ledger: &Ledger) -> bool {
        // Counter fees can be entirely paid out as wages. They are not
        // capital. A held balance, partner subscription or previous cargo
        // disqualifies the firm, including after native save/restore.
        self.regional_employer(firm)
            && ledger.default_account(firm).is_some_and(|balance|
                balance.cash == 0 && ledger.counter_only(balance.account_id))
    }

    pub(crate) fn ensure_regional_accounts(&self, ledger: &mut Ledger) -> io::Result<()> {
        for firm in self.firms.iter().filter(|firm| firm.regional) {
            if let Some(existing) = ledger.default_account(&firm.id) {
                if existing.account_id != firm.account_id { return Err(invalid("企业账户与登记不符")); }
            } else {
                ledger.open_firm(&firm.id, &firm.account_id, 0)?;
            }
        }
        Ok(())
    }

    fn jobs_at(&self, place: &str) -> impl Iterator<Item = &Job> {
        self.jobs_by_place.get(place).into_iter().flatten().map(move |&i| &self.jobs[i])
    }

    pub(crate) fn entry_jobs_at(&self, place: &str) -> impl Iterator<Item = &Job> {
        self.jobs_at(place).filter(|job| job.skill <= 1)
    }

    pub(crate) fn refuses_arrears(&self, actor: &str, oldest_due: impl FnOnce() -> Option<i64>, day: i64) -> bool {
        self.labor_response_policies.iter().find(|policy| policy.actor == actor)
            .is_some_and(|policy| oldest_due().is_some_and(|due| day - due >= policy.arrears_days))
    }

    fn delivered(&self, actor_id: &str, job: &Job, day: i64) -> bool {
        self.actors.iter().any(|actor| actor.id == actor_id && actor.skill >= job.skill)
            && self.information.iter().any(|notice| notice.actor == actor_id && notice.kind == "job"
                && notice.candidate == job.id && notice.delivery_day <= day)
    }

    pub(crate) fn jobs<'a>(&'a self, actor: &'a str, current_place: Option<&'a str>, day: i64) -> impl Iterator<Item = &'a Job> {
        current_place.into_iter().flat_map(move |p| self.jobs_at(p))
            .filter(move |job| self.delivered(actor, job, day))
    }

    pub(crate) fn find<'a>(&'a self, actor: &str, job: &str) -> Option<&'a Job> {
        self.job(job).filter(|row| self.delivered(actor, row, i64::MAX))
    }

    pub(crate) fn entry_job(&self, id: &str) -> Option<&Job> {
        self.job(id).filter(|job| job.skill <= 1)
    }

    pub(crate) fn manager_job(&self, id: &str) -> Option<&Job> {
        self.managers.get(id)
    }

    pub(crate) fn job(&self, id: &str) -> Option<&Job> {
        self.job_index.get(id).map(|&i| &self.jobs[i])
    }

    pub(crate) fn opening_subscription(&self, employer: &str) -> Option<i64> {
        self.firms.iter().find(|f| f.id == employer && f.cash > 0).map(|f| f.cash)
    }

    pub(crate) fn organization(&self, employer: &str) -> Option<&str> {
        self.firms.iter().find(|firm| firm.id == employer).map(|firm| firm.host_organization_id.as_str())
            .or_else(|| self.market_employers.get(employer).map(String::as_str))
    }

    pub(crate) fn market_employer(&self, employer: &str) -> bool {
        self.market_employers.contains_key(employer)
    }

    pub(crate) fn regional_employer(&self, employer: &str) -> bool {
        self.firms.iter().any(|firm| firm.regional && firm.id == employer)
    }

    pub(crate) fn automatic(&self) -> impl Iterator<Item = &str> {
        self.actors.iter().filter(|actor| actor.control == "automatic").map(|actor| actor.id.as_str())
    }
}

impl WorkState {
    pub(crate) fn has_unseen_entry_jobs(&self, opening: &WorkOpening, actor: &str, place: &str, day: i64) -> bool {
        opening.entry_jobs_at(place).any(|job| self.vacancies(job) > 0 && !self.knows_job(opening, actor, job, day))
    }

    pub(crate) fn learn_referral(&mut self, actor: &str, job: &str, day: i64) {
        self.referrals.entry(actor.to_owned()).or_default().entry(job.to_owned()).or_insert(day);
    }

    pub(crate) fn has_referral(&self, actor: &str, job: &str) -> bool {
        self.referrals.get(actor).is_some_and(|jobs| jobs.contains_key(job))
    }

    pub(crate) fn referrals(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.referrals.iter().flat_map(|(person, jobs)| jobs.iter().map(move |(job, &day)| (person.as_str(), job.as_str(), day)))
    }

    pub(crate) fn ready_to_apply(&self, opening: &WorkOpening, actor: &str, job: &Job, day: i64) -> bool {
        opening.delivered(actor, job, day)
            || self.local_notices.get(actor).is_some_and(|known| known.contains(&job.id))
            || self.referrals.get(actor).and_then(|known| known.get(&job.id))
                .is_some_and(|learned| day - learned >= job.notice_delay)
    }

    pub(crate) fn consult_local_notices(&mut self, opening: &WorkOpening, actor: &str, place: &str) {
        let seen = opening.entry_jobs_at(place)
            .map(|job| job.id.clone()).collect::<BTreeSet<_>>();
        if !seen.is_empty() {
            self.local_notices.entry(actor.to_owned()).or_default().extend(seen);
        }
    }

    pub(crate) fn local_jobs<'a>(&'a self, opening: &'a WorkOpening, actor: &'a str, place: Option<&'a str>, day: i64) -> impl Iterator<Item = &'a Job> {
        place.into_iter().flat_map(move |p| opening.jobs_at(p))
            .filter(move |job| self.knows_job(opening, actor, job, day))
    }

    // Delivery of a single written vacancy is not an oral referral or a
    // visit to the destination. Do not reveal other postings in that town.
    pub(crate) fn receive_job_notice(&mut self,actor:&str,job:&Job) {
        self.local_notices.entry(actor.into()).or_default().insert(job.id.clone());
    }

    pub(crate) fn knows_job(&self, opening: &WorkOpening, actor: &str, job: &Job, day: i64) -> bool {
        opening.delivered(actor, job, day)
            || self.has_referral(actor, &job.id)
            || self.local_notices.get(actor).is_some_and(|seen| seen.contains(&job.id))
    }

    pub(crate) fn contract<'a>(&self, opening: &'a WorkOpening, actor: &str) -> Option<&'a Job> {
        let id = self.contracts.get(actor)?;
        opening.manager_job(id).or_else(|| opening.job(id))
    }

    pub(crate) fn merchant_manager(&self, firm: &str) -> Option<&str> {
        let post = format!("manager:{firm}");
        self.contracts.iter().find_map(|(person, job)| (*job == post).then_some(person.as_str()))
    }

    pub(crate) fn appoint_manager(&mut self, opening: &WorkOpening, firm: &str, person: &str) -> io::Result<()> {
        let id = format!("manager:{firm}");
        if opening.manager_job(&id).is_none() || self.has_contract(person) || self.industrial.contains_key(person) || self.merchant_manager(firm).is_some() {
            return Err(invalid("经理岗位未登记或已有合同。"));
        }
        self.contracts.insert(person.into(), id);
        Ok(())
    }

    pub(crate) fn booking(&self, actor: &str) -> Option<i64> {
        self.contract_booking(actor).or_else(|| self.industrial.get(actor).map(|b| b.start)).or_else(|| self.dock.get(actor)
            .map(|b| b.day.saturating_mul(MINUTES_PER_DAY).saturating_sub(MINUTES_PER_HOUR)))
    }

    pub(crate) fn contract_booking(&self, actor: &str) -> Option<i64> { self.bookings.get(actor).copied() }

    pub(crate) fn vacancies(&self, job: &Job) -> usize {
        job.positions.saturating_sub(self.contracts.values().filter(|id| **id == job.id).count())
    }

    pub(crate) fn apply(&mut self, opening: &WorkOpening, actor: &str, job_id: &str, current_place: Option<&str>, day: i64) -> io::Result<()> {
        let job = self.local_jobs(opening, actor, current_place, day).find(|job| job.id == job_id)
            .ok_or_else(|| invalid("该地点没有可以申请的这份工作。"))?;
        if self.industrial.contains_key(actor) || self.contracts.contains_key(actor) || self.vacancies(job) == 0 {
            return Err(invalid("已有劳动合同，或该岗位已满。"));
        }
        self.contracts.insert(actor.into(), job.id.clone());
        Ok(())
    }

    // The employer and the applicant have already been checked by the daily
    // dispatch. Commit the new contract only together with a full local shift.
    pub(crate) fn switch_and_book_entry(&mut self, opening: &WorkOpening, actor: &str,
        place: &str, next: &str, clock: GameClock) -> bool {
        let Some(job) = opening.entry_job(next) else { return false };
        let minute = clock.snapshot().total_minutes;
        if self.contract(opening, actor).is_none_or(|old| old.id == next || opening.manager_job(&old.id).is_some())
            || self.booking(actor).is_some() || self.vacancies(job) == 0 || job.place != place
            || !shift_fits(job, minute) || !self.ready_to_apply(opening, actor, job, clock.current_day()) {
            return false;
        }
        self.contracts.insert(actor.into(), next.into());
        self.bookings.insert(actor.into(), minute);
        true
    }

    pub(crate) fn promote_to_vacancy(&mut self, actor: &str, next: &Job) -> io::Result<()> {
        if self.booking(actor).is_some() || self.vacancies(next) == 0 {
            return Err(invalid("岗位已满或当前班次尚未结清"));
        }
        let post = self.contracts.get_mut(actor).ok_or_else(|| invalid("没有原岗位"))?;
        post.clone_from(&next.id);
        Ok(())
    }

    pub(crate) fn release(&mut self, actor: &str) -> io::Result<()> {
        if self.booking(actor).is_some() {
            return Err(invalid("工作已登记，须等班次结算后离职。"));
        }
        self.contracts.remove(actor).ok_or_else(|| invalid("人物没有劳动合同。"))?;
        Ok(())
    }

    pub(crate) fn can_book(&self, opening: &WorkOpening, actor: &str, current_place: Option<&str>, clock: GameClock) -> bool {
        self.contract(opening, actor).is_some_and(|job| current_place == Some(job.place.as_str())
            && self.booking(actor).is_none() && shift_fits(job, clock.snapshot().total_minutes))
    }

    pub(crate) fn book(&mut self, opening: &WorkOpening, actor: &str, current_place: Option<&str>, clock: GameClock) -> io::Result<()> {
        let job = self.contract(opening, actor).ok_or_else(|| invalid("人物没有劳动合同。"))?;
        if current_place != Some(job.place.as_str()) {
            return Err(invalid("人物目前不在工作地点。"));
        }
        if !self.can_book(opening, actor, current_place, clock) {
            return Err(invalid("今日已登记工作，或剩余时间不足。"));
        }
        self.bookings.insert(actor.into(), clock.snapshot().total_minutes);
        Ok(())
    }

    pub(crate) fn book_automatic<'a>(&mut self, opening: &WorkOpening, clock: GameClock, present_place: impl Fn(&str) -> Option<&'a str>) {
        for (actor, place) in opening.automatic().filter_map(|actor| Some((actor, present_place(actor)?))) {
            let current_place = Some(place);
            if !self.contracts.contains_key(actor) {
                let jobs = opening.jobs(actor, current_place, clock.current_day()).filter(|job| self.vacancies(job) > 0);
                if let Some(job) = jobs.max_by_key(|job| (job.wage_per_hour, std::cmp::Reverse(&job.id))) {
                    let _ = self.apply(opening, actor, &job.id, current_place, clock.current_day());
                }
            }
            let _ = self.book(opening, actor, current_place, clock);
        }
    }

    /// End contracts at insolvent employers, without erasing already booked
    /// shifts or the worker's existing claims against the estate.
    pub(crate) fn release_insolvent_jobs(&mut self, opening: &WorkOpening,
        closed: &BTreeSet<&str>, player: &str) -> bool {
        if closed.is_empty() { return false; }
        let mut released_player = false;
        self.contracts.retain(|person, id| {
            let ended = !self.bookings.contains_key(person)
                && opening.manager_job(id).or_else(|| opening.job(id))
                    .is_some_and(|job| closed.contains(job.employer.as_str()));
            if ended && person == player { released_player = true; }
            !ended
        });
        released_player
    }

    pub(crate) fn booked_workers(&self) -> impl Iterator<Item = &String> { self.bookings.keys() }

    pub(crate) fn dispatched_employees<'a>(&'a self, opening: &'a WorkOpening) -> impl Iterator<Item = &'a str> {
        self.contracts.iter().filter_map(move |(person, id)| {
            let job = opening.job(id)?;
            // Counter contracts also cover applicants who read the public notice.
            (self.has_referral(person, id) || opening.regional_employer(&job.employer))
                .then_some(person.as_str())
        })
    }

    pub(crate) fn remove_actor(&mut self, actor: &str) {
        self.industrial.remove(actor);
        self.factory_staff.remove(actor);
        self.dock.remove(actor);
        self.bookings.remove(actor);
        self.contracts.remove(actor);
    }

    pub(crate) fn has_contract(&self, actor: &str) -> bool { self.contracts.contains_key(actor) }

    pub(crate) fn forget_actor(&mut self, actor: &str) {
        self.factory_history.remove(actor);
        self.remove_actor(actor);
        self.local_notices.remove(actor);
        self.referrals.remove(actor);
    }

    pub(crate) fn complete(&mut self) { self.bookings.clear(); self.dock.clear(); }

    pub(crate) fn diagnostics<'a>(&self, opening: &WorkOpening, clock: GameClock,
        present_place: impl Fn(&str) -> Option<&'a str>, alive: impl Fn(&str) -> bool) -> Vec<Diagnostic> {
        let mut errors = Vec::new();
        let error = |person: &str, field: &str, cause: &str| Diagnostic::error(
            "SAVE_WORK_INVALID", "formal_work", "save.restore.integrity", "雇佣、岗位消息或工作预约无法恢复", cause)
            .with_record(person).with_field(field);
        for (person, jobs) in &self.referrals {
            if !alive(person) {
                errors.push(error(person, "referrals.person", "人物不在存活人口登记中").with_dependency(person));
            }
            if jobs.is_empty() { errors.push(error(person, "referrals", "岗位转介记录为空")); }
            for (job, learned) in jobs {
                if opening.entry_job(job).is_none() {
                    errors.push(error(person, "referrals.job", "转介岗位未登记").with_dependency(job));
                }
                if !(0..=clock.current_day()).contains(learned) {
                    errors.push(error(person, "referrals.learned", "转介日期超出存档时间").with_dependency(job)
                        .with_actual(learned.to_string()));
                }
            }
        }
        for (actor, seen) in &self.local_notices {
            if !alive(actor) {
                errors.push(error(actor, "local_notices.actor", "人物不在存活人口登记中").with_dependency(actor));
            }
            if seen.is_empty() { errors.push(error(actor, "local_notices", "岗位公告记录为空")); }
            for id in seen {
                if opening.entry_job(id).is_none() {
                    errors.push(error(actor, "local_notices.job", "岗位未登记或不符合普通公告技能限制").with_dependency(id));
                }
            }
        }
        for (actor, id) in &self.contracts {
            if !alive(actor) {
                errors.push(error(actor, "contracts.actor", "受雇人物不在存活人口登记中").with_dependency(actor));
            }
            match opening.manager_job(id).or_else(|| opening.job(id)) {
                None => errors.push(error(actor, "contracts.job", "合同岗位未登记").with_dependency(id)),
                Some(job) => {
                    if opening.manager_job(id).is_none() && !self.knows_job(opening, actor, job, clock.current_day()) {
                        errors.push(error(actor, "contracts.job", "合同缺少有效岗位知情记录").with_dependency(id));
                    }
                    if self.contracts.values().filter(|other| *other == id).count() > job.positions {
                        errors.push(error(actor, "contracts.job", "该岗位合同数超过核定名额").with_dependency(id));
                    }
                }
            }
        }
        for (actor, &minute) in &self.bookings {
            let Some(job) = self.contract(opening, actor) else {
                errors.push(error(actor, "bookings.contract", "预约缺少已登记的合同岗位")
                    .with_dependency(self.contracts.get(actor).map_or(actor.as_str(), String::as_str)));
                continue;
            };
            let completed = minute.checked_add(job.hours * MINUTES_PER_HOUR)
                .is_some_and(|end| clock.snapshot().total_minutes >= end);
            if present_place(actor) != Some(job.place.as_str()) && !completed {
                errors.push(error(actor, "bookings.place", "未完成班次的人物不在工作地点").with_dependency(&job.place));
            }
            if !(clock.current_day() * MINUTES_PER_DAY..=clock.snapshot().total_minutes).contains(&minute)
                || !shift_fits(job, minute) {
                errors.push(error(actor, "bookings.minute", "预约时间不在当前日内或班次跨越结算边界")
                    .with_dependency(&job.id).with_actual(minute.to_string()));
            }
        }
        errors
    }

    #[cfg(test)]
    pub(crate) fn validate<'a>(&self, opening: &WorkOpening, clock: GameClock,
        present_place: impl Fn(&str) -> Option<&'a str>, alive: impl Fn(&str) -> bool) -> bool {
        self.diagnostics(opening, clock, present_place, alive).is_empty()
    }
}

pub(crate) fn shift_fits(job: &Job, minute: i64) -> bool {
    MINUTES_PER_DAY - minute % MINUTES_PER_DAY >= job.hours * MINUTES_PER_HOUR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_transfer_keeps_contract_until_an_informed_vacant_shift_can_be_booked() {
        let opening = WorkOpening::load(|unit, place| (unit == "country_fra").then(|| place.to_owned())).unwrap();
        let mut work = WorkState::default();
        let mut clock = GameClock::default();
        let place = "place:paris";
        let person = "person:opening_paris_association_jobseeker";
        let first = "job:opening_paris_workshop";
        let next = "job:opening_paris_bakery";
        work.learn_referral(person, first, 0);
        clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        work.apply(&opening, person, first, Some(place), 1).unwrap();
        work.learn_referral(person, next, 1);
        assert!(!work.switch_and_book_entry(&opening, person, place, next, clock));
        clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        let applicant = "person:formal_generated_country_fra_0002";
        work.apply(&opening, applicant, next, Some(place), 2).unwrap();
        assert!(!work.switch_and_book_entry(&opening, person, place, next, clock));
        work.release(applicant).unwrap();
        assert!(!work.switch_and_book_entry(&opening, person, "place:rouen", next, clock));
        clock.advance_minutes(MINUTES_PER_DAY - MINUTES_PER_HOUR).unwrap();
        assert!(!work.switch_and_book_entry(&opening, person, place, next, clock));
        assert_eq!(work.contract(&opening, person).unwrap().id, first);
        assert_eq!(work.booking(person), None);
        clock.advance_minutes(MINUTES_PER_HOUR).unwrap();
        assert!(work.switch_and_book_entry(&opening, person, place, next, clock));
        assert_eq!(work.vacancies(opening.job(first).unwrap()), 1);
        assert!(!work.switch_and_book_entry(&opening, person, place, first, clock));
        assert_eq!(work.contract(&opening, person).unwrap().id, next);
        assert_eq!(work.booking(person), Some(3 * MINUTES_PER_DAY));
        assert!(work.validate(&opening, clock, |_| Some(place), |_| true));
    }

    #[test]
    fn industrial_booking_excludes_contract_and_keeps_earned_history_on_departure() {
        let opening = WorkOpening::load(|unit, place| (unit == "country_fra").then(|| place.to_owned())).unwrap();
        let person = "person:formal_generated_country_fra_0001";
        let place = Some("place:paris");
        let old = serde_json::to_value(WorkState::default()).unwrap();
        for key in ["industrial", "factory_staff", "factory_history"] { assert!(old.get(key).is_none()); }
        let mut work: WorkState = serde_json::from_value(old).unwrap();
        work.apply(&opening, person, "job:opening_paris_workshop", place, 0).unwrap();
        let mut b = FactoryBooking { site: "site:paris".into(), operator: "organization:paris".into(),
            center: None, rank: 1, start: 16 * MINUTES_PER_HOUR, end: MINUTES_PER_DAY };
        work.industrial.insert(person.into(), b.clone());
        assert_eq!(work.booking(person), Some(b.start));
        assert_eq!(work.contract_booking(person), None);
        assert!(work.book(&opening, person, place, GameClock::default()).is_err());
        assert_eq!(work.booked_workers().count(), 0);
        work.industrial.remove(person);
        b.center = Some("paris".into());
        work.factory_staff.insert(person.into(), b.clone());
        work.factory_history.insert(person.into(), vec![b]);
        work.remove_actor(person);
        assert!(!work.factory_staff.contains_key(person));
        assert_eq!(work.factory_history[person].len(), 1);
    }

    #[test]
    fn employment_persists_during_absence_but_work_requires_presence_and_time() {
        let opening = WorkOpening::load(|unit, place| (unit == "country_fra").then(|| place.to_owned())).unwrap();
        let person = "person:formal_generated_country_fra_0001";
        let workplace = Some("place:paris");
        let away = Some("place:rouen");
        let work_id = "job:opening_paris_workshop";
        let mut work = WorkState::default();
        let mut clock = GameClock::default();

        assert!(opening.jobs(person, None, 0).next().is_none());
        assert!(work.apply(&opening, person, work_id, away, 0).is_err());
        work.apply(&opening, person, work_id, workplace, 0).unwrap();
        let job = work.contract(&opening, person).unwrap();
        assert_eq!(job.id, work_id);
        assert_eq!(work.vacancies(job), 0);
        assert!(work.validate(&opening, clock, |_| away, |_| true));
        assert!(work.book(&opening, person, None, clock).is_err());
        assert!(work.book(&opening, person, away, clock).is_err());

        clock.advance_minutes(MINUTES_PER_DAY - job.hours * MINUTES_PER_HOUR + 1).unwrap();
        assert!(!work.can_book(&opening, person, workplace, clock));
        clock.advance_minutes(MINUTES_PER_DAY - clock.snapshot().total_minutes).unwrap();
        work.book(&opening, person, workplace, clock).unwrap();
        assert!(work.release(person).is_err());
        assert!(!work.validate(&opening, clock, |_| away, |_| true));
        work.complete();
        work.release(person).unwrap();
        assert_eq!(work.vacancies(job), 1);
    }
}

/// One existing payroll claim per named volunteer or per real anonymous
/// formation at its recruiting catchment. The hourly rate for a cohort is the
/// sum for its roster, not an increase in a single soldier's hours.
impl Job {
    pub(crate) fn volunteer(unit: &str, employer: &str, place: &str, members: u64) -> io::Result<Self> {
        let daily = Self::watch_centimes(members)?;
        let hours = 4;
        if !unit.starts_with("army:") || employer.is_empty() || place.is_empty() {
            return Err(invalid("invalid volunteer payroll assignment"));
        }
        Ok(Self { id: format!("job:volunteer:{members}:{unit}"), label: None,
            employer: employer.to_owned(), place: place.to_owned(), positions: 1,
            hours, wage_per_hour: daily / hours, wage_delay: 0, skill: 0, notice_delay: 0 })
    }

    pub(crate) fn watch_centimes(members: u64) -> io::Result<i64> {
        // Scenario contract: one four-hour watch, one centime/hour above
        // the 6-centime opening port shift. Paid only by the employer.
        const HOURS: i64 = 4;
        const RATE: i64 = 7;
        let rate = i64::try_from(members).ok().and_then(|n| n.checked_mul(RATE))
            .filter(|n| (1..=MAX_AMOUNT / HOURS).contains(n))
            .ok_or_else(|| invalid("invalid volunteer payroll headcount"))?;
        Ok(rate * HOURS)
    }

    pub(crate) fn volunteer_terms(job: &str) -> Option<(&str, u64)> {
        let (members, unit) = job.strip_prefix("job:volunteer:")?.split_once(':')?;
        Some((unit, members.parse().ok()?))
    }
}
