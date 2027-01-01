//! Household social development is a per-residence snapshot, not a history.
#[path="engineering_section.rs"]
mod engineering_section;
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
    #[serde(default)] pub(crate) higher:bool,
    #[serde(default)] pub(crate) supplement:bool,
    #[serde(default)]
    attendance: Attendance,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) invoice: Option<SchoolInvoice>,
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
    #[serde(skip)]
    paired: Option<(i64, u64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SchoolInvoice {
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub(crate) factory:Option<String>,
    #[serde(default)]
    pub(crate) reassigned:bool,
    pub(crate) payer:String,
    pub(crate) center:String,
    pub(crate) minute:i64,
}

impl Course {
    fn valid_site(&self,t:&SchoolTerm)->bool {
        if t.supplement && !t.higher {return false;}
        if t.higher {
            return t.invoice.as_ref().is_some_and(|i|!i.reassigned && i.factory.is_none())
                && t.instructors==1 && t.vocational==[0,self.graduates,0];
        }
        t.invoice.as_ref().and_then(|i|i.factory.as_ref()).is_none_or(|site|
            t.instructors==1 && t.vocational[1..]==[0,0] && site.starts_with("site:")
                && site.strip_prefix("site:")==self.government.strip_prefix("organization:"))
    }

    pub(crate) fn completed_instruction(&self,day:i64)->Option<[bool;2]> {
        let t=self.term.as_ref()?;
        if t.invoice.as_ref().is_some_and(|i|i.reassigned) || !self.valid_site(t) || self.due<TERM || self.due>day || !t.valid(self.graduates,self.due-TERM,day)
            || t.attendance.last_day!=Some(day) || t.attendance.awarded!=[true;4]
            || t.theory_room()!=0 || t.attendance.theory_hours==0 {return None;}
        Some([self.graduates>t.vocational.iter().sum::<u64>(),
            t.attendance.practical_hours[..2].iter().any(|&n|n>=TERM_HOURS)])
    }
}

impl SchoolTerm {
    pub(crate) fn adoption_hours(&self)->(u64,u64) {
        (self.attendance.theory_hours,self.attendance.practical_hours[..2].iter().sum())
    }

    pub(crate) fn booked(vocational: [u64; 3], instructors: u64) -> Self {
        Self { vocational, instructors, higher:false, supplement:false, attendance: Attendance::default(), invoice:None }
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
    supplement:Option<Course>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    school: Option<super::skill_pipeline::School>,
}

impl Default for Development {
    fn default() -> Self {
        Self { technicians: [0; 2], staple_centimes: 0, staple_index: 0, social: [[NEUTRAL; 3]; 5],
            military_losses: 0, course: None, supplement:None, school: None }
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
            && self.course.as_ref().and_then(|c|c.term.as_ref()).is_none_or(|t|!t.supplement)
            && self.supplement.as_ref().is_none_or(|c|c.term.as_ref().is_some_and(|t|t.higher && t.supplement)
                && self.course.as_ref().is_none_or(|r|r.term.as_ref().is_none_or(|t|!t.higher)))
            && self.course.iter().chain(&self.supplement).all(|c| {
                if c.government.is_empty() || c.graduates == 0 || c.graduates > MAX_POPULATION || c.paid_centimes <= 0 {
                    return false;
                }
                match &c.term {
                    Some(term) => c.valid_site(term) && c.due >= TERM && c.due <= day.saturating_add(TERM)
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
    pub(crate) fn school_continuing(&self, pool: &str) -> u64 {
        self.history.development.get(pool).and_then(|r| r.school.as_ref()).map_or(0, |s| s.continuing())
    }

    pub(crate) fn assigned_training_site(&self,pool:&str)->Option<&str> {
        let term=self.history.development.get(pool)?.course.as_ref()?.term.as_ref()?;
        term.invoice.as_ref().filter(|i|!i.reassigned)?.factory.as_deref()
    }

    pub(crate) fn release_training_site(&mut self,pool:&str) {
        if let Some(i)=self.history.development.get_mut(pool).and_then(|r|r.course.as_mut())
            .and_then(|c|c.term.as_mut()).and_then(|t|t.invoice.as_mut()).filter(|i|i.factory.is_some()) {
            i.reassigned=true;
        }
    }

    pub(crate) fn school_booking(&self, pool: &str) -> Option<(&str, i64)> {
        let c = self.history.development.get(pool)?.course.as_ref()?;
        c.term.as_ref()?;
        Some((&c.government, c.due - TERM))
    }

    pub(crate) fn invoiced_classes(&self)->impl Iterator<Item=(&str,&Course)> {
        self.school_index().values().flatten().flat_map(move |pool|{
            self.history.development.get(pool).into_iter().flat_map(|r|r.course.iter().chain(&r.supplement))
                .filter(|c|c.term.as_ref().is_some_and(|t|t.invoice.is_some())).map(move|c|(pool.as_str(),c))
        })
    }

    fn school_index(&self)->&std::collections::BTreeMap<String,Vec<String>> {
        self.history.school_sponsors.get_or_init(|| {
            let mut index = std::collections::BTreeMap::<String, Vec<String>>::new();
            for (pool, row) in &self.history.development {
                if let Some(c) = row.course.as_ref().or(row.supplement.as_ref()) {
                    index.entry(c.government.clone()).or_default().push(pool.clone());
                }
            }
            index
        })
    }

    pub(crate) fn taught_pools<'a>(&'a self, owner: &'a str, day: i64) -> impl Iterator<Item = (&'a str, bool)> {
        let by_sponsor=self.school_index();
        let (closed_day, closed) = &self.history.closed_schools;
        by_sponsor.get(owner).into_iter().flatten().filter_map(move |pool| {
            let c = self.history.development.get(pool)?.course.as_ref()?;
            let term=c.term.as_ref()?;
            if term.invoice.as_ref().is_some_and(|i|i.reassigned) {return None;}
            let a = &term.attendance;
            (c.government == owner && c.paid_centimes > 0 && a.theory_hours > 0
                && day > c.due - TERM && day <= c.due
                && a.last_day.is_some_and(|last| last > c.due - TERM && last <= day))
                .then_some((pool.as_str(), a.practical_hours[..2].iter().any(|&h| h > 0)))
        }).chain(closed.get(owner).filter(|_| *closed_day == day).into_iter().flatten()
            .map(|(pool, practical)| (pool.as_str(), *practical)))
    }

    pub(crate) fn reserve_school_pairs(&mut self, pool: &str, day: i64, hours: u64) -> u64 {
        let Some(c) = self.history.development.get_mut(pool).and_then(|r| r.course.as_mut())
            else { return 0 };
        let Some(t) = c.term.as_mut() else { return 0 };
        if day <= c.due - TERM || t.attendance.last_day.is_some_and(|d| d >= day)
            || t.attendance.paired.is_some_and(|(d, _)| d == day) { return 0; }
        let requested = (0..2).map(|i| {
            let left = (t.vocational[i] * TERM_HOURS).saturating_sub(t.attendance.practical_hours[i]);
            t.vocational[i].min(left.div_ceil(LESSON_HOURS_PER_DAY))
        }).sum::<u64>();
        let per_pair = 2 * LESSON_HOURS_PER_DAY;
        let pairs = requested.min(hours / per_pair);
        t.attendance.paired = Some((day, pairs));
        pairs * per_pair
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
        let (seen, claims) = &self.history.school_claims;
        if *seen == day {
            if let Some(&used) = claims.get(pool) { return used; }
        }
        let extra=self.supplement_claims(pool,day);
        let Some(course) = self.history.development.get(pool).and_then(|r| r.course.as_ref()) else { return extra; };
        let Some(term) = &course.term else { return extra; };
        if day <= course.due - TERM || term.attendance.last_day.is_some_and(|d| d >= day) { return extra; }
        let teaching = term.attendance.reservation.filter(|&(d, _)| d == day)
            .map_or(0, |(_, hours)| hours.div_ceil(LESSON_HOURS_PER_DAY));
        teaching+extra+term.attendance.paired.filter(|(d,_)|*d==day).map_or(0,|(_,n)|n)
    }

    pub(crate) fn paired_pools(&self,day:i64)->Vec<String>{
        self.school_index().values().flatten().filter(|p|self.reserved_learners(p,day)>0).cloned().collect()
    }

    pub(crate) fn limit_practice_pairs(&mut self,pool:&str,day:i64,ordinary:u64,paid:[u64;2])->u64{
        let [_,trades,engineers]=self.ordinary_school_load(pool);
        let extra=paid[0].saturating_sub(trades+engineers).min(paid[1].saturating_sub(engineers));
        let Some(row)=self.history.development.get_mut(pool) else{return 0};
        let mut released=0;
        for (c,limit) in [(&mut row.course,ordinary),(&mut row.supplement,extra)] {
            let Some((at,n))=c.as_mut().and_then(|c|c.term.as_mut())
                .and_then(|t|t.attendance.paired.as_mut()) else{continue};
            if *at==day && *n>limit {released+=*n-limit;*n=limit;}
        }
        released
    }

    pub(crate) fn reserved_learners(&self,pool:&str,day:i64)->u64{
        let Some(d)=self.history.development.get(pool) else{return 0};
        [d.course.as_ref(),d.supplement.as_ref()].into_iter().flatten()
            .filter_map(|c|c.term.as_ref()?.attendance.paired)
            .filter_map(|(at,n)|(at==day).then_some(n)).sum()
    }

    pub(crate) fn school_practice_sponsor(&self, pool: &str, day: i64) -> Option<&str> {
        let course = self.history.development.get(pool)?.course.as_ref()?;
        let term = course.term.as_ref()?;
        (day > course.due - TERM && term.attendance.last_day.is_none_or(|last| last < day)
            && term.attendance.practical_hours.iter().zip(term.vocational)
                .any(|(&hours, seats)| hours < seats * TERM_HOURS))
            .then_some(course.government.as_str())
    }

    pub(crate) fn engineering_section(&self,pool:&str)->bool {
        self.history.development.get(pool).and_then(|r|r.course.as_ref())
            .and_then(|c|c.term.as_ref()).is_some_and(|t|t.higher)
    }

    pub(crate) fn instruction_busy(&self, pool: &str) -> bool {
        self.history.development.get(pool).is_some_and(|row| row.course.is_some())
    }

    pub(crate) fn enroll_instruction(&mut self, pool: &str, course: Course) {
        self.history.school_sponsors.take();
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
            if let Some(s)=row.supplement.as_mut() {
                let before=s.graduates;
                s.graduates-=(u128::from(before)*u128::from(leaving)/u128::from(number.max(1))) as u64;
                if let Some(t)=&mut s.term {
                    t.vocational[1]=s.graduates;
                    let h=&mut t.attendance.practical_hours[1];
                    *h=(u128::from(*h)*u128::from(s.graduates)/u128::from(before.max(1))) as u64;
                }
                if s.graduates==0 {row.supplement=None;}
            }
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
        self.history.development.values().flat_map(|r|r.course.iter().chain(&r.supplement))
            .filter(|c| c.government == government && (since + 1..=day).contains(&(c.due - if c.term.is_some() {super::skill_pipeline::TERM} else {COURSE_DAYS})))
            .fold(0_i64, |sum, c| sum.saturating_add(c.paid_centimes))
    }

    #[cfg(test)]
    pub(crate) fn settle_school_instruction(
        &mut self,pool:&str,day:i64,teachers:u64,placements:[u64;3],organized:bool,apprenticeship:bool
    )->Option<Course>{
        self.settle_sections(pool,day,teachers,placements,organized,apprenticeship,[0;2]).0
    }

    pub(crate) fn settle_sections(&mut self,pool:&str,day:i64,teachers:u64,placements:[u64;3],
        organized:bool,apprenticeship:bool,paid_posts:[u64;2])->(Option<Course>,Option<Course>){
        let [staff,trades,engineers]=self.ordinary_school_load(pool);
        let mut seats=[0;3];
        let normal=self.close_ordinary_course(pool,day,teachers,placements,organized,apprenticeship,&mut seats);
        let spare=paid_posts[0].saturating_sub(trades+engineers).min(paid_posts[1].saturating_sub(engineers));
        let extra=self.close_supplement(pool,day,teachers.saturating_sub(staff),spare);
        // Two classes closing together advance a single credential ladder.
        seats[1]+=extra.as_ref().map_or(0,|c|c.graduates);
        if seats!=[0;3] {
            let people=self.resident_pool(pool).unwrap_or(0);
            if let Some(row)=self.history.development.get_mut(pool){
                row.school.get_or_insert_with(Default::default).finish_vocational(seats,people);
            }
        }
        (normal,extra)
    }

    fn close_ordinary_course(
        &mut self, pool: &str, day: i64, teachers: u64, mut placements: [u64; 3], organized: bool, apprenticeship: bool,
        credits:&mut [u64;3],
    ) -> Option<Course> {
        let Some(row) = self.history.development.get_mut(pool) else { return None; };
        let Some(course) = row.course.as_mut() else { return None; };
        let Some(term) = course.term.as_mut() else {
            // Earliest save slots recorded a paid promise, but no instructors,
            // curriculum or delivered lessons. Keep the original expenditure;
            // do not manufacture teaching hours or a credential at maturity.
            if day >= course.due { row.course = None; }
            return None;
        };
        if day <= course.due - TERM || term.attendance.last_day.is_some_and(|last| last >= day) {
            return None;
        }
        let reserved = term.attendance.reservation.take().filter(|&(d, _)| d == day)
            .map_or(0, |(_, hours)| hours);
        let given = reserved.min(term.theory_room()).min(teachers.saturating_mul(LESSON_HOURS_PER_DAY));
        term.attendance.theory_hours += given;
        if apprenticeship || term.higher {
            let paid_pairs = term.attendance.paired.take().filter(|&(d, _)| d == day).map_or(0, |(_, n)| n);
            placements[0] = placements[0].min(paid_pairs);
        }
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
        let trade = record_practice(0, placements[0].saturating_sub(engineering));
        record_practice(2, placements[2]);
        // A later workshop comparison must see today's actual instructors
        // and mentors even after graduation or renewal removed the course.
        let (seen, claims) = &mut self.history.school_claims;
        if *seen != day { *seen = day; claims.clear(); }
        claims.insert(pool.to_owned(), given.div_ceil(LESSON_HOURS_PER_DAY) + trade + engineering);
        term.attendance.last_day = Some(day);
        if day < course.due || term.theory_room() != 0 { return None; }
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
            if basic > 0 { taught = school.finish_basic(basic, organized); }
            *credits=seats;
        }
        let completed=if finished {
            // Renewal can precede the sponsor’s research decision this day.
            // Do not use the new booking as proof of an attended lesson.
            if course.paid_centimes > 0 && term.attendance.theory_hours > 0 && !term.invoice.as_ref().is_some_and(|i|i.reassigned) {
                let (closed_day, closed) = &mut self.history.closed_schools;
                if *closed_day != day { *closed_day = day; closed.clear(); }
                closed.entry(course.government.clone()).or_default().push((
                    pool.to_owned(), term.attendance.practical_hours[..2].iter().any(|&h| h > 0),
                ));
            }
            row.course.take()
        } else {None};
        if taught > 0 { self.grant_completed_literacy(pool, taught); }
        completed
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

#[cfg(test)]
mod school_tests {
    use super::*;

    #[test]
    fn tech_school_preexisting_booking_keeps_original_practical_seat() {
        let mut p = Population::initialize(std::collections::BTreeMap::from([("a".into(), 100)]));
        p.enroll_instruction("a", Course { government: "sponsor".into(), graduates: 1, due: TERM,
            paid_centimes: 100, term: Some(SchoolTerm::booked([1, 0, 0], 1)) });
        for day in 1..=TERM {
            assert_eq!(p.reserve_school_teaching("a", day, 2), 2);
            p.settle_school_instruction("a", day, 1, [1, 0, 0], false, false);
        }
        assert!(!p.instruction_busy("a"));
        p.enroll_instruction("a", Course { government: "new".into(), graduates: 1, due: TERM * 2,
            paid_centimes: 100, term: Some(SchoolTerm::booked([0; 3], 1)) });
        assert_eq!(p.taught_pools("sponsor", TERM).next(), Some(("a", true)));
        assert!(p.taught_pools("new", TERM).next().is_none());
        assert!(p.taught_pools("sponsor", TERM + 1).next().is_none());
    }

    #[test]
    fn tech_school_pair_hours_stops_and_last_day_claims() {
        let mut p = Population::initialize(std::collections::BTreeMap::from([("a".into(), 100)]));
        p.enroll_instruction("a", Course { government: "sponsor".into(), graduates: 1, due: TERM,
            paid_centimes: 100, term: Some(SchoolTerm::booked([1, 0, 0], 1)) });
        assert!(p.taught_pools("sponsor", TERM).next().is_none());
        for day in 1..=TERM {
            assert_eq!(p.reserve_school_teaching("a", day, 2), 2);
            let hours = if day == 1 { 3 } else { 4 };
            assert_eq!(p.reserve_school_pairs("a", day, hours), if day == 1 { 0 } else { 4 });
            assert_eq!(p.reserve_school_pairs("a", day, 4), 0);
            let slots = if day == 2 { [0; 3] } else { [1, 1, 0] };
            p.settle_school_instruction("a", day, 1, slots, true, true);
            assert_eq!(p.industrial_school_claims("a", day), if day <= 2 { 1 } else { 2 });
        }
        assert_eq!(p.taught_pools("sponsor", TERM).next(), Some(("a", true)));
        assert!(p.taught_pools("other", TERM).next().is_none());
        assert!(p.taught_pools("sponsor", TERM + 1).next().is_none());
        assert_eq!(p.school_teaching_hours("a"), 0);
        for day in [TERM + 1, TERM + 2] {
            assert!(p.instruction_busy("a"));
            assert_eq!(p.reserve_school_pairs("a", day, 4), 4);
            p.settle_school_instruction("a", day, 0, [1, 0, 0], true, true);
        }
        assert!(!p.instruction_busy("a"));
        assert_eq!(p.taught_pools("sponsor", TERM + 2).next(), Some(("a", true)));
        assert!(p.taught_pools("sponsor", TERM + 3).next().is_none());
        assert_eq!(p.industrial_school_claims("a", TERM + 2), 1);
        assert_eq!(p.industrial_school_claims("a", TERM + 3), 0);
        assert_eq!(p.school_qualifications("a"), [0; 3]);
    }
}
