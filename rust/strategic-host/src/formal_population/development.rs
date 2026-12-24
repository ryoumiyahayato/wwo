//! Household social development is a per-residence snapshot, not a history.
use super::{Population, MAX_POPULATION, ethos::{Bp, SocialTraitAxis, integer_converge_u16}};
use super::skill_pipeline::{LESSON_HOURS_PER_DAY, TERM, TERM_HOURS};
use serde::{Deserialize, Serialize};

pub(crate) const COURSE_DAYS: i64 = 84;
const NEUTRAL: u16 = 5_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Course {
    pub(crate) government: String,
    pub(crate) graduates: u64,
    pub(crate) due: i64,
    pub(crate) paid_centimes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) term: Option<SchoolTerm>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SchoolTerm {
    #[serde(default)] pub(crate) vocational: [u64; 3],
    #[serde(default)] pub(crate) instructors: u64,
    #[serde(default)]
    attendance: Attendance,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Attendance {
    theory_hours: u64,
    practical_hours: [u64; 3],
    last_day: Option<i64>,
    // Close elementary separately from blocked industrial placements so one
    // closed mine cannot withhold a completed literacy course.
    #[serde(default)]
    awarded: [bool; 4],
    // Effective hours are reserved before production, but do not become
    // teaching evidence until that day's population/development close.
    #[serde(skip)]
    reservation: Option<(i64, u64)>,
}

impl SchoolTerm {
    pub(crate) fn booked(vocational: [u64; 3], instructors: u64) -> Self {
        Self { vocational, instructors, attendance: Attendance::default() }
    }

    fn valid(&self, graduates: u64, booked: i64, day: i64) -> bool {
        let attendance = &self.attendance;
        self.instructors > 0 && self.instructors <= MAX_POPULATION
            && u128::from(graduates) <= u128::from(self.instructors) * 24
            && self.vocational.iter().map(|&n| u128::from(n)).sum::<u128>() <= u128::from(graduates)
            && attendance.theory_hours <= self.instructors * TERM_HOURS
            && attendance.practical_hours.iter().zip(self.vocational)
                .all(|(&hours, seats)| hours <= seats * TERM_HOURS)
            && (!attendance.awarded.contains(&true)
                || attendance.last_day.is_some_and(|last| last >= booked + TERM)
                    && attendance.theory_hours == self.instructors * TERM_HOURS)
            && (0..3).all(|i| !attendance.awarded[i + 1]
                || attendance.practical_hours[i] == self.vocational[i] * TERM_HOURS)
            && match attendance.last_day {
                Some(last) => booked < last && last <= day
                    && u128::from(attendance.theory_hours) <= (last - booked) as u128
                        * u128::from(self.instructors) * u128::from(LESSON_HOURS_PER_DAY)
                    && attendance.practical_hours.iter().zip(self.vocational).all(|(&hours, seats)|
                        u128::from(hours) <= (last - booked) as u128
                            * u128::from(seats) * u128::from(LESSON_HOURS_PER_DAY)),
                None => attendance.theory_hours == 0 && attendance.practical_hours == [0; 3],
            }
    }

    fn theory_room(&self) -> u64 {
        (self.instructors * TERM_HOURS).saturating_sub(self.attendance.theory_hours)
    }

}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Development {
    /// A training share of the existing salaried accounting class. This is
    /// not a second population or a second account.
    technicians: [u64; 2],
    /// Last observed settled staple quote, centimes per market unit.
    staple_centimes: i64,
    staple_index: u8,
    /// Radicalization, civic mobilization and institutional trust per class.
    social: [[u16; 3]; 5],
    military_losses: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    course: Option<Course>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    school: Option<super::skill_pipeline::School>,
}

impl Default for Development {
    fn default() -> Self {
        Self { technicians: [0; 2], staple_centimes: 0, staple_index: 0, social: [[NEUTRAL; 3]; 5],
            military_losses: 0, course: None, school: None }
    }
}

impl Development {
    pub(super) fn valid(&self, day: i64, people: u64) -> bool {
        self.technicians[0] <= self.technicians[1] && self.technicians[1] <= MAX_POPULATION
            && self.staple_centimes >= 0 && self.staple_index <= 5
            && (self.staple_centimes > 0) == (self.staple_index > 0)
            && self.social.iter().flatten().all(|&n| n <= 10_000)
            && self.military_losses <= MAX_POPULATION
            && self.school.as_ref().is_none_or(|s| s.valid(people))
            && self.course.as_ref().is_none_or(|c| {
                if c.government.is_empty() || c.graduates == 0 || c.graduates > MAX_POPULATION || c.paid_centimes <= 0 {
                    return false;
                }
                match &c.term {
                    Some(term) => c.due >= TERM && c.due <= day.saturating_add(TERM)
                        && term.valid(c.graduates, c.due - TERM, day),
                    None => (day..=day.saturating_add(COURSE_DAYS)).contains(&c.due),
                }
            })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SocialSignal {
    pub(crate) staple: (u8, i64),
    pub(crate) shortage_bp: u16,
    pub(crate) tax_bp: u16,
    pub(crate) idle_bp: u16,
}

impl Population {
    pub(crate) fn record_military_social_loss(&mut self, pool: &str, losses: u64) {
        if losses == 0 || self.resident_pool(pool).is_none_or(|n| n == 0) { return; }
        let row = self.history.development.entry(pool.to_owned()).or_default();
        row.military_losses = row.military_losses.saturating_add(losses).min(MAX_POPULATION);
    }

    pub(crate) fn workforce_technicians(&self, pool: &str, salaried: u64) -> u64 {
        let [count, base] = self.history.development.get(pool).map_or([0; 2], |r| r.technicians);
        (u128::from(count) * u128::from(salaried) / u128::from(base.max(1))) as u64
    }

    pub(crate) fn set_workforce_technicians(&mut self, pool: &str, technicians: u64, salaried: u64) {
        self.history.development.entry(pool.to_owned()).or_default().technicians =
            [technicians.min(salaried), salaried];
    }

    pub(crate) fn school_qualifications(&self, pool: &str) -> [u64;3] {
        self.history.development.get(pool).and_then(|r|r.school.as_ref())
            .map_or([0;3],|s|s.completed(self.resident_pool(pool).unwrap_or(0)))
    }
    pub(crate) fn school_teaching_hours(&self, pool: &str) -> u64 {
        self.history.development.get(pool).and_then(|r| r.course.as_ref())
            .and_then(|c| c.term.as_ref()).map_or(0, |t|
                t.theory_room().min(t.instructors * LESSON_HOURS_PER_DAY))
    }

    pub(crate) fn reserve_school_teaching(
        &mut self, pool: &str, day: i64, available_hours: u64,
    ) -> u64 {
        let Some(course) = self.history.development.get_mut(pool).and_then(|r| r.course.as_mut()) else {
            return 0;
        };
        let Some(term) = course.term.as_mut() else { return 0; };
        if day <= course.due - TERM || term.attendance.last_day.is_some_and(|last| last >= day)
            || term.attendance.reservation.is_some_and(|(seen, _)| seen == day)
        {
            return 0;
        }
        let booked = available_hours.min(term.theory_room()).min(term.instructors * LESSON_HOURS_PER_DAY);
        term.attendance.reservation = Some((day, booked));
        booked
    }

    /// Staff whose time the existing school can still claim this shift. Theory
    /// uses the hours actually reserved; a partially completed practical seat
    /// still needs one paired mentor. No attendance or credentials are issued.
    pub(crate) fn industrial_school_claims(&self, pool: &str, day: i64) -> u64 {
        let Some(course) = self.history.development.get(pool).and_then(|r| r.course.as_ref()) else { return 0; };
        let Some(term) = &course.term else { return 0; };
        if day <= course.due - TERM || term.attendance.last_day.is_some_and(|d| d >= day) { return 0; }
        let teaching = term.attendance.reservation.filter(|&(d, _)| d == day)
            .map_or(0, |(_, hours)| hours.div_ceil(LESSON_HOURS_PER_DAY));
        (0..2).fold(teaching, |used, i| {
            let seats = term.vocational[i];
            let hours = (seats * TERM_HOURS).saturating_sub(term.attendance.practical_hours[i]);
            used.saturating_add(seats.min(hours.div_ceil(LESSON_HOURS_PER_DAY)))
        })
    }

    pub(crate) fn school_practice_sponsor(&self, pool: &str, day: i64) -> Option<&str> {
        let course = self.history.development.get(pool)?.course.as_ref()?;
        let term = course.term.as_ref()?;
        (day > course.due - TERM && term.attendance.last_day.is_none_or(|last| last < day)
            && term.attendance.practical_hours.iter().zip(term.vocational)
                .any(|(&hours, seats)| hours < seats * TERM_HOURS))
            .then_some(course.government.as_str())
    }

    pub(crate) fn instruction_busy(&self, pool: &str) -> bool {
        self.history.development.get(pool).is_some_and(|row| row.course.is_some())
    }

    pub(crate) fn enroll_instruction(&mut self, pool: &str, course: Course) {
        self.history.development.entry(pool.to_owned()).or_default().course = Some(course);
    }

    pub(super) fn move_school_credentials(&mut self,source:&str,dest:&str,leaving:u64){
        // During restore the final credential snapshots are loaded after
        // population journal replay, so replay must not generate new claims.
        if self.history.restoring_social { return; }
        let Some(s)=self.history.development.get(source).and_then(|r|r.school.as_ref()) else{return};
        let incoming=s.travelling(leaving,self.resident_pool(source).unwrap_or(0));
        if incoming!=[0;3] {
            let prior=self.resident_pool(dest).unwrap_or(0);
            self.history.development.entry(dest.into()).or_default().school.get_or_insert_with(Default::default).join(incoming,prior);
        }
        // change_total_inner removes exactly this share from the sending residence.
    }
    pub(super) fn reset_school_departures(&mut self, pool: &str) {
        if let Some(s) = self.history.development.get_mut(pool).and_then(|r| r.school.as_mut()) {
            s.population_added();
        }
    }

    pub(super) fn lose_instruction_attendance(&mut self, pool: &str, leaving: u64) {
        let number = self.resident_pool(pool).unwrap_or(0);
        if leaving == number {
            self.history.development.remove(pool);
        } else if let Some(row) = self.history.development.get_mut(pool) {
            if let Some(s) = &mut row.school { s.scale(number.saturating_sub(leaving),number); }
            let Some(course) = row.course.as_mut() else {return};
            if let Some(t) = &mut course.term {
                let mut prefix=0u64;
                let gone=|n:u64| (u128::from(n)*u128::from(leaving)/u128::from(number.max(1))) as u64;
                for (i, n) in t.vocational.iter_mut().enumerate() {
                    let before = *n;
                    let after = prefix + before;
                    *n -= gone(after) - gone(prefix);
                    prefix = after;
                    let logged = &mut t.attendance.practical_hours[i];
                    *logged = (u128::from(*logged) * u128::from(*n) / u128::from(before.max(1))) as u64;
                }
                course.graduates-=gone(course.graduates);
                if course.graduates==0 {row.course=None;}
                return;
            }
            let lost = (u128::from(course.graduates) * u128::from(leaving) / u128::from(number.max(1))) as u64;
            course.graduates -= lost;
            if course.graduates == 0 { row.course = None; }
        }
    }

    pub(crate) fn recent_instruction_spend(&self, government: &str, day: i64, since: i64) -> i64 {
        self.history.development.values().filter_map(|r| r.course.as_ref())
            .filter(|c| c.government == government && (since + 1..=day).contains(&(c.due - if c.term.is_some() {super::skill_pipeline::TERM} else {COURSE_DAYS})))
            .fold(0_i64, |sum, c| sum.saturating_add(c.paid_centimes))
    }

    pub(crate) fn settle_school_instruction(
        &mut self, pool: &str, day: i64, teachers: u64, placements: [u64; 3],
    ) {
        let people = self.resident_pool(pool).unwrap_or(0);
        let Some(row) = self.history.development.get_mut(pool) else { return; };
        let Some(course) = row.course.as_mut() else { return; };
        let Some(term) = course.term.as_mut() else {
            // Earliest save slots recorded a paid promise, but no instructors,
            // curriculum or delivered lessons. Keep the original expenditure;
            // do not manufacture teaching hours or a credential at maturity.
            if day >= course.due { row.course = None; }
            return;
        };
        if day <= course.due - TERM || term.attendance.last_day.is_some_and(|last| last >= day) {
            return;
        }
        let reserved = term.attendance.reservation.take().filter(|&(d, _)| d == day)
            .map_or(0, |(_, hours)| hours);
        let given = reserved.min(term.theory_room()).min(teachers.saturating_mul(LESSON_HOURS_PER_DAY));
        term.attendance.theory_hours += given;
        let mut record_practice = |i: usize, places: u64| {
            let cap = term.vocational[i] * TERM_HOURS;
            let hours = &mut term.attendance.practical_hours[i];
            let attendance = places.min(term.vocational[i]).saturating_mul(LESSON_HOURS_PER_DAY)
                .min(cap - *hours);
            *hours += attendance;
            // A fraction of a placement still occupies that place on the shift.
            attendance.div_ceil(LESSON_HOURS_PER_DAY)
        };
        // Engineering placements are a subset of the industrial capacity.
        let engineering = record_practice(1, placements[1].min(placements[0]));
        record_practice(0, placements[0].saturating_sub(engineering));
        record_practice(2, placements[2]);
        term.attendance.last_day = Some(day);
        if day < course.due || term.theory_room() != 0 { return; }
        let basic = if term.attendance.awarded[0] {
            0
        } else {
            term.attendance.awarded[0] = true;
            course.graduates - term.vocational.iter().sum::<u64>()
        };
        let seats = std::array::from_fn(|i| {
            if term.attendance.awarded[i + 1] || term.attendance.practical_hours[i] != term.vocational[i] * TERM_HOURS {
                0
            } else {
                term.attendance.awarded[i + 1] = true;
                term.vocational[i]
            }
        });
        let finished = term.attendance.awarded.into_iter().all(|awarded| awarded);
        let mut taught = 0;
        if basic > 0 || seats != [0; 3] {
            let school = row.school.get_or_insert_with(Default::default);
            if basic > 0 { taught = school.finish_basic(basic); }
            if seats != [0; 3] { school.finish_vocational(seats, people); }
        }
        if finished { row.course = None; }
        if taught > 0 { self.grant_completed_literacy(pool, taught); }
    }

    pub(crate) fn advance_social_pressure(&mut self, pool: &str, input: SocialSignal) {
        let Some(n) = self.resident_pool(pool).filter(|n| *n > 0) else {
            self.history.development.remove(pool);
            return;
        };
        let classes = self.market_classes(pool, n);
        let row = self.history.development.entry(pool.to_owned()).or_default();
        let (staple_index, staple_centimes) = input.staple;
        let price = if staple_centimes > 0 && row.staple_centimes > 0 && staple_index == row.staple_index {
            ((i128::from(staple_centimes) - i128::from(row.staple_centimes)) * 10_000
                / i128::from(row.staple_centimes)).clamp(-10_000, 10_000) as i32
        } else { 0 };
        if staple_centimes > 0 { row.staple_centimes = staple_centimes; row.staple_index = staple_index; }
        let lost = std::mem::take(&mut row.military_losses);
        // A fatal loss is a shock to home households, not a count of damaged units.
        let loss = Bp::share(lost.saturating_mul(30), n).map_or(0, |n| i32::from(n.get()));
        let shortage = i32::from(input.shortage_bp);
        let tax = i32::from(input.tax_bp);
        let idle = i32::from(input.idle_bp);
        let keep = Bp::try_from(90).unwrap();
        let mut weighted = [0_u128; 3];
        let previous = (0..5).map(|i|
            u128::from(classes[i]) * u128::from(row.social[i][1])).sum::<u128>() / u128::from(n);
        for (i, state) in row.social.iter_mut().enumerate() {
            let staple_exposure = [4, 3, 2, 1, 3][i];
            let idle_exposure = [4, 2, 3, 1, 2][i];
            let burden = shortage * staple_exposure / 10 + price * staple_exposure / 16
                + idle * idle_exposure / 20 + tax * if i == 3 { 4 } else { 2 } / 10;
            let shock = [loss / 2, -loss, -loss / 2];
            let target = [burden, burden / 2, -burden];
            for j in 0..3 {
                let normal = (i32::from(NEUTRAL) + target[j]).clamp(0, 10_000) as u16;
                state[j] = (i32::from(integer_converge_u16(state[j], normal, keep)) + shock[j])
                    .clamp(0, 10_000) as u16;
                weighted[j] += u128::from(classes[i]) * u128::from(state[j]);
            }
        }
        let [radical, mobilized, trust] = weighted.map(|sum| (sum / u128::from(n)) as u16);
        self.ethos.set_social_axis(pool, SocialTraitAxis::Radicalization, Bp::try_from(radical).unwrap());
        self.ethos.set_social_axis(pool, SocialTraitAxis::InstitutionalTrust, Bp::try_from(trust).unwrap());
        self.ethos.nudge_axis(pool, SocialTraitAxis::CivicMobilization, (i32::from(mobilized) - previous as i32) as i16);
    }
}
