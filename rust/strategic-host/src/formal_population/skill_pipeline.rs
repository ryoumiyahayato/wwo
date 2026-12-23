//! Residents keep their occupation while studying. These are overlapping
//! qualifications, not additional people or new funded posts.
use serde::{Deserialize, Serialize};
use super::MAX_POPULATION;
pub(crate) const TERM: i64 = 28;
// Separately funded, completed terms per qualification. An engineer must
// already hold a trade certificate. No officer is commissioned by this book.
const LENGTH: [u8; 3] = [12, 24, 12];
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct School {
    qualified: [u64; 3],
    /// Elementary cohorts with one and two fully purchased terms.
    elementary:[u64;2],
    seats: [u64; 3],
    terms: [u8; 3],
    last_due: i64,
}
impl School {
    pub(super) fn valid(&self) -> bool {
        self.last_due >= 0 && self.elementary.iter().all(|n|*n<=MAX_POPULATION) && self.qualified.iter().chain(&self.seats).all(|n| *n <= MAX_POPULATION)
            && self.qualified[1] <= self.qualified[0]
            && (0..3).all(|i| self.terms[i] < LENGTH[i] && (self.terms[i] == 0) == (self.seats[i] == 0))
    }
    /// Disjoint officer/trade bands share one rounding boundary; engineers are a subset of trade.
    pub(super) fn travelling(&self, leaving:u64,total:u64)->[u64;3] {
        let [tech,engineer,officer]=self.completed(total);
        let take=|n:u64| (u128::from(n)*u128::from(leaving)/u128::from(total.max(1))) as u64;
        [take(tech),take(engineer),take(tech+officer)-take(tech)]
    }
    pub(super) fn join(&mut self, incoming:[u64;3], prior:u64){
        let old=self.completed(prior);
        self.qualified=std::array::from_fn(|i|old[i]+incoming[i]);
    }
    pub(super) fn scale(&mut self, left: u64, total: u64) {
        let departing=self.travelling(total.saturating_sub(left),total);
        let old=self.completed(total);
        self.qualified=std::array::from_fn(|i|old[i]-departing[i]);
        let keep=|n:u64| n-(u128::from(n)*u128::from(total.saturating_sub(left))/u128::from(total.max(1))) as u64;
        for n in &mut self.elementary {*n=keep(*n).min(left);}
        for i in 0..3 {
            self.seats[i]=keep(self.seats[i]).min(left);
            if self.seats[i] == 0 { self.terms[i] = 0; }
        }
    }
    pub(super) fn completed(&self, n: u64) -> [u64; 3] {
        let tech = self.qualified[0].min(n);
        [tech,self.qualified[1].min(tech),self.qualified[2].min(n - tech)]
    }
    pub(super) fn finish(&mut self, basic:u64,seats: [u64; 3], due: i64, n: u64)->u64 {
        if due<=self.last_due {return 0;}
        self.last_due = due;
        // Admit a new elementary intake every funded review. Existing classes have
        // first claim on desks. A new school needs three actual terms for its first
        // graduates; a mature one can graduate a cohort each subsequent review.
        let completed_basic=self.elementary[1].min(basic);
        if basic>0 {
            let advancing=self.elementary[0].min(basic-completed_basic);
            let new=(basic-completed_basic-advancing).min(basic.div_ceil(3));
            self.elementary=[new,advancing];
        }
        let q = self.completed(n);
        let mut remaining = n - q[0] - q[2];
        for i in 0..3 {
            let eligible = if i == 1 {q[0]-q[1]} else {remaining};
            let s = seats[i].min(eligible);
            if s == 0 { continue; }
            self.seats[i] = if self.terms[i] == 0 {s} else {self.seats[i].min(s)};
            self.terms[i] += 1;
            if i!=1 { remaining-=self.seats[i]; }
            if self.terms[i] == LENGTH[i] {
                self.qualified[i]=q[i]+self.seats[i]; self.seats[i]=0; self.terms[i]=0;
            }
        }
        completed_basic
    }
}
