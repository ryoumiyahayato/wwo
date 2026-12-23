//! Household social development is a per-residence snapshot, not a history.
use super::{Population, MAX_POPULATION, ethos::{Bp, SocialTraitAxis, integer_converge_u16}};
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
    #[serde(default)] pub(crate) vocational: [u64;3],
    #[serde(default)] pub(crate) instructors: u64,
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
    pub(super) fn valid(&self, day: i64) -> bool {
        self.technicians[0] <= self.technicians[1] && self.technicians[1] <= MAX_POPULATION
            && self.staple_centimes >= 0 && self.staple_index <= 5
            && (self.staple_centimes > 0) == (self.staple_index > 0)
            && self.social.iter().flatten().all(|&n| n <= 10_000)
            && self.military_losses <= MAX_POPULATION
            && self.school.as_ref().is_none_or(|s| s.valid())
            && self.course.as_ref().is_none_or(|c| !c.government.is_empty() && c.graduates > 0 && c.graduates <= MAX_POPULATION
                && c.term.as_ref().is_none_or(|t| t.instructors > 0 && t.instructors <= MAX_POPULATION
                    && t.vocational.iter().map(|n| u128::from(*n)).sum::<u128>() <= u128::from(c.graduates)
                    && c.graduates <= t.instructors.saturating_mul(24))
                && c.paid_centimes > 0 && (day..=day.saturating_add(if c.term.is_some() {super::skill_pipeline::TERM} else {COURSE_DAYS})).contains(&c.due))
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
    pub(crate) fn school_teaching_hours(&self,pool:&str)->u64 {
        self.history.development.get(pool).and_then(|r|r.course.as_ref())
            .and_then(|c|c.term.as_ref()).map_or(0,|t|t.instructors.saturating_mul(2))
    }

    pub(crate) fn instruction_busy(&self, pool: &str) -> bool {
        self.history.development.get(pool).is_some_and(|row| row.course.is_some())
    }

    pub(crate) fn enroll_instruction(&mut self, pool: &str, course: Course) {
        self.history.development.entry(pool.to_owned()).or_default().course = Some(course);
    }

    pub(super) fn move_school_credentials(&mut self,source:&str,dest:&str,leaving:u64){
        let Some(s)=self.history.development.get(source).and_then(|r|r.school.as_ref()) else{return};
        let incoming=s.travelling(leaving,self.resident_pool(source).unwrap_or(0));
        if incoming!=[0;3] {
            let prior=self.resident_pool(dest).unwrap_or(0);
            self.history.development.entry(dest.into()).or_default().school.get_or_insert_with(Default::default).join(incoming,prior);
        }
        // change_total_inner removes exactly this share from the sending residence.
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
                for n in &mut t.vocational {
                    let after=prefix+*n;
                    *n-=gone(after)-gone(prefix);prefix=after;
                }
                course.graduates-=gone(course.graduates);
                if course.graduates==0 {row.course=None;}
                return;
            }
            let lost = (u128::from(course.graduates) * u128::from(leaving) / u128::from(number.max(1))) as u64;
            course.graduates -= lost;
        }
    }

    pub(crate) fn recent_instruction_spend(&self, government: &str, day: i64, since: i64) -> i64 {
        self.history.development.values().filter_map(|r| r.course.as_ref())
            .filter(|c| c.government == government && (since + 1..=day).contains(&(c.due - if c.term.is_some() {super::skill_pipeline::TERM} else {COURSE_DAYS})))
            .fold(0_i64, |sum, c| sum.saturating_add(c.paid_centimes))
    }

    pub(crate) fn mature_instruction(&mut self, pool: &str, day: i64) {
        if !self.history.development.get(pool).and_then(|r| r.course.as_ref()).is_some_and(|c| c.due <= day) {
            return;
        }
        let people=self.resident_pool(pool).unwrap_or(0);
        if let Some(row) = self.history.development.get_mut(pool) {
            let course = row.course.take().unwrap();
            let mut basic=course.graduates;
            if let Some(t)=course.term {
                basic=basic.saturating_sub(t.vocational.iter().sum::<u64>());
                basic=row.school.get_or_insert_with(Default::default).finish(basic,t.vocational,course.due,people);
            }
            if basic>0 { self.grant_completed_literacy(pool, basic); }
        }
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
