//! Residents keep their occupation while studying. These are overlapping
//! qualifications, not additional people or new funded posts.
use super::MAX_POPULATION;
use serde::{Deserialize, Serialize};

pub(crate) const TERM: i64 = 28;
pub(crate) const LESSON_HOURS_PER_DAY: u64 = 2;
pub(super) const TERM_HOURS: u64 = TERM as u64 * LESSON_HOURS_PER_DAY;
// Separately funded, completed terms per qualification. An engineer must
// already hold a trade certificate. No officer is commissioned by this book.
const LENGTH: [u8; 3] = [12, 24, 12];

/// A monotonic prefix within a stable population and qualifications pool.
/// Deaths draw from the same prefix. Births, arrivals and new graduates
/// rebase it without losing the fractional draw already earned. One
/// aggregate cursor, not a per-person or per-destination log.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Departures {
    people: u64,
    qualified: [u64; 3],
    left: u64,
    #[serde(default, skip_serializing_if = "zero_phase")]
    phase: [u64; 3],
}

fn zero_phase(phase: &[u64; 3]) -> bool { *phase == [0; 3] }

impl Departures {
    fn draw(&self, count: u64) -> ([u64; 3], [u64; 3]) {
        let [trade, engineering, officer] = self.qualified;
        let share = |n: u64, drawn: u64, total: u64, phase: u64| {
            let total = u128::from(total.max(1));
            let product = u128::from(n) * u128::from(drawn);
            // Q0.64 across rebases; never multiply the full product by
            // 2^64. The remainder fits under the actual population bound.
            let fractional = ((product % total) << 64) / total + u128::from(phase);
            ((product / total + (fractional >> 64)) as u64, fractional as u64)
        };
        // First partition trade/nontrade, then distinguish engineering and
        // officer credentials within their respective bands. Each prefix is
        // monotone and adds at most one disjoint holder per person.
        let (traded, t) = share(trade, count, self.people, self.phase[0]);
        let (engineers, e) = share(engineering, traded, trade, self.phase[1]);
        let (officers, o) = share(officer, count - traded, self.people - trade, self.phase[2]);
        ([traded, engineers, officers], [t, e, o])
    }

    fn prefix(&self, count: u64) -> [u64; 3] { self.draw(count).0 }

    fn remainder(&self) -> [u64; 3] {
        let left = self.prefix(self.left);
        std::array::from_fn(|i| self.qualified[i] - left[i])
    }

    fn valid_at(&self, people: u64, current: [u64; 3]) -> bool {
        let [trade, engineering, officer] = self.qualified;
        self.people <= MAX_POPULATION && self.left > 0 && self.people.checked_sub(self.left) == Some(people)
            && trade <= self.people && engineering <= trade && officer <= self.people - trade
            && self.remainder() == current
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct School {
    qualified: [u64; 3],
    /// Elementary cohorts with one and two completed terms.
    elementary: [u64; 2],
    // Only legacy slots populate these single-cohort fields. Keep their
    // original wire keys so a saved partially trained cohort is not lost.
    seats: [u64; 3],
    terms: [u8; 3],
    last_due: i64,
    // Positive entries only: at most LENGTH[i]-1 buckets. Teaching a smaller
    // group does not discard the completed terms of students who must wait.
    #[serde(default, skip_serializing_if = "empty_vocational")]
    vocational: [std::collections::BTreeMap<u8, u64>; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    departures: Option<Departures>,
    #[serde(default, skip_serializing_if = "zero_phase")]
    departure_phase: [u64; 3],
}

fn empty_vocational(bands: &[std::collections::BTreeMap<u8, u64>; 3]) -> bool {
    bands.iter().all(std::collections::BTreeMap::is_empty)
}

impl School {
    pub(super) fn valid(&self, people: u64) -> bool {
        self.last_due >= 0 && self.elementary.iter().all(|n| *n <= MAX_POPULATION)
            && self.qualified.iter().chain(&self.seats).all(|n| *n <= MAX_POPULATION)
            && self.qualified[1] <= self.qualified[0]
            && (0..3).all(|i| self.terms[i] < LENGTH[i] && (self.terms[i] == 0) == (self.seats[i] == 0)
                && (self.seats[i] == 0 || self.vocational[i].is_empty())
                && self.vocational[i].iter().all(|(&t, &n)| t > 0 && t < LENGTH[i] && n > 0)
                && self.vocational[i].values().map(|&n| u128::from(n)).sum::<u128>() <= u128::from(MAX_POPULATION))
            && self.departures.as_ref().is_none_or(|r|
                r.phase == self.departure_phase && r.valid_at(people, self.qualified))
    }

    fn matching_departures(&self, total: u64) -> Option<&Departures> {
        self.departures.as_ref().filter(|r| r.people - r.left == total)
    }

    fn departure_window(&self, total: u64) -> Departures {
        self.matching_departures(total).cloned().unwrap_or_else(|| Departures {
            people: total, qualified: self.completed(total), left: 0, phase: self.departure_phase,
        })
    }

    pub(super) fn travelling(&self, leaving: u64, total: u64) -> [u64; 3] {
        let prefix = self.departure_window(total);
        let before = prefix.prefix(prefix.left);
        let after = prefix.prefix(prefix.left + leaving);
        std::array::from_fn(|i| after[i] - before[i])
    }

    pub(super) fn join(&mut self, incoming: [u64; 3], prior: u64) {
        let old = self.completed(prior);
        self.qualified = std::array::from_fn(|i| old[i] + incoming[i]);
        self.population_added();
    }

    pub(super) fn population_added(&mut self) {
        if let Some(r) = self.departures.take() {
            self.departure_phase = r.draw(r.left).1;
        }
    }

    pub(super) fn scale(&mut self, left: u64, total: u64) {
        let leaving = total - left;
        let old = self.completed(total);
        let departing = self.travelling(leaving, total);
        let mut next = self.departure_window(total);
        next.left += leaving;
        self.qualified = std::array::from_fn(|i| old[i] - departing[i]);
        self.departures = if self.qualified == [0; 3] {
            self.departure_phase = [0; 3];
            None
        } else {
            Some(next)
        };
        let keep = |n: u64| n - (u128::from(n) * u128::from(leaving) / u128::from(total.max(1))) as u64;
        for n in &mut self.elementary { *n = keep(*n).min(left); }
        for i in 0..3 {
            self.seats[i] = keep(self.seats[i]).min(left);
            if self.seats[i] == 0 { self.terms[i] = 0; }
            self.vocational[i].retain(|_, n| {
                *n = keep(*n).min(left);
                *n > 0
            });
        }
    }

    pub(super) fn completed(&self, n: u64) -> [u64; 3] {
        let tech = self.qualified[0].min(n);
        [tech, self.qualified[1].min(tech), self.qualified[2].min(n - tech)]
    }

    pub(super) fn continuing(&self) -> u64 {
        self.elementary[0].saturating_add(self.elementary[1])
    }

    pub(super) fn finish_basic(&mut self, basic: u64, organized: bool) -> u64 {
        // Reuse only the desks evidenced by a prior completed local term.
        // Advanced pupils always go first. New pupils get one term, not three.
        let reuse = if organized { self.continuing() } else { 0 };
        let intake = basic.div_ceil(3).saturating_add(reuse);
        let completed_basic = self.elementary[1].min(basic);
        let advancing = self.elementary[0].min(basic - completed_basic);
        let new = (basic - completed_basic - advancing).min(intake);
        self.elementary[0] += new;
        self.elementary[0] -= advancing;
        self.elementary[1] += advancing;
        self.elementary[1] -= completed_basic;
        completed_basic
    }

    pub(super) fn finish_vocational(&mut self, seats: [u64; 3], n: u64) {
        let q = self.completed(n);
        if q != self.qualified {
            self.qualified = q;
            self.population_added();
        }
        let mut remaining = n - q[0] - q[2];
        for i in 0..3 {
            if seats[i] == 0 { continue; }
            let eligible = if i == 1 { q[0] - q[1] } else { remaining };
            let mut present = seats[i].min(eligible);
            if i != 1 { remaining -= present; }
            if self.seats[i] > 0 {
                self.vocational[i].insert(self.terms[i], self.seats[i]);
                self.seats[i] = 0;
                self.terms[i] = 0;
            }
            // Credit the most advanced existing students first. A cohort
            // placed in a higher band cannot be counted again this term.
            let prev = std::mem::take(&mut self.vocational[i]);
            let mut live = self.qualified[i];
            let mut room = eligible;
            for (term, count) in prev.into_iter().rev() {
                let count = count.min(room);
                room -= count;
                let attend = count.min(present);
                present -= attend;
                if count > attend { *self.vocational[i].entry(term).or_default() += count - attend; }
                if attend == 0 { continue; }
                if term + 1 == LENGTH[i] {
                    live += attend;
                } else {
                    *self.vocational[i].entry(term + 1).or_default() += attend;
                }
            }
            let admitted = room.min(present);
            if admitted > 0 { *self.vocational[i].entry(1).or_default() += admitted; }
            if live != self.qualified[i] { self.population_added(); }
            self.qualified[i] = live;
        }
    }
}

#[cfg(test)]
#[test]
fn tech_school_no_literacy_before_three_completed_terms() {
    let mut s = School::default();
    assert_eq!(s.finish_basic(24, true), 0);
    assert_eq!(s.continuing(), 8);
    let mut ordinary = s.clone();
    let mut organized = s.clone();
    assert_eq!(ordinary.finish_basic(24, false), 0);
    assert_eq!(organized.finish_basic(24, true), 0);
    assert_eq!((ordinary.continuing(), organized.continuing()), (16, 24));
    s.scale(50, 100);
    assert_eq!(s.continuing(), 4);
    assert_eq!(s.finish_basic(4, true), 0);
    assert_eq!(s.finish_basic(4, true), 4);
}
