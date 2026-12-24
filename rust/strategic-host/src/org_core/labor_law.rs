//! Ratified factory acts and mutual-insurance accounts. Balances below are
//! claims on a named treasury hold, never another source of money.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FactoryAct {
    /// Zero leaves hours to the factory contract.
    pub daily_hours: u8,
    pub certified_adults_only: bool,
    pub accident_cover: bool,
    pub old_age_cover: bool,
}
impl FactoryAct {
    pub(crate) fn valid(self) -> bool { self.daily_hours == 0 || (6..=16).contains(&self.daily_hours) }
    pub(crate) fn supported() -> Self {
        Self { daily_hours: 10, certified_adults_only: true, accident_cover: true, old_age_cover: true }
    }
    /// A fixed recipe cannot be made with fewer hours. Long-running posts
    /// need relief crews; the payroll covers the SAME total person-hours.
    pub(crate) fn watches(self, hours: i64) -> i64 {
        if self.daily_hours == 0 { 1 } else { (hours + i64::from(self.daily_hours) - 1) / i64::from(self.daily_hours) }
    }
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Enactment { pub act: FactoryAct, pub minute: i64 }

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SiteRisk {
    pub exposure: u64, pub absent_next: i64, pub day: i64, pub long_watch: bool,
}
impl SiteRisk {
    pub fn record(&mut self, day: i64, crew: i64, hours: i64, act: FactoryAct) -> i64 {
        if self.day == day { return 0; }
        let per_watch = (hours + act.watches(hours)-1) / act.watches(hours);
        // Incidence is charged to actual worker-hours; long unrelieved watches
        // carry additional fatigue exposure. No worker or money is created.
        let exposure = self.exposure as u128 + crew as u128 * hours as u128
            + 3 * crew as u128 * (per_watch-8).max(0) as u128;
        self.exposure = (exposure % 100_000) as u64;
        self.absent_next = (exposure / 100_000).min(crew as u128) as i64;
        self.long_watch = per_watch > 10;
        self.day = day;
        self.absent_next
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Fund {
    pub accident: i64, pub pension: i64, pub injured: i64, pub last_close: Option<i64>,
    pub injury_claim_centimes: i64,
    pub liabilities:BTreeMap<String,Assessment>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Insurance {
    pub acts: BTreeMap<String, Enactment>,
    pub last_petition: BTreeMap<String,i64>,
    pub sites: BTreeMap<String, SiteRisk>,
    // Each center/jurisdiction keeps its own insurance balance in the existing treasury.
    pub funds: BTreeMap<String, BTreeMap<String, Fund>>,
    pub last_payroll: BTreeMap<String,i64>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Assessment {
    /// Employer and worker arrears remain liabilities, not cash in the fund.
    pub owed:[i64;2], pub hundredths:[u8;2],
}
