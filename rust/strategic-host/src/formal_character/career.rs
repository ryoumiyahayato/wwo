//! A single named player's last settled career. Money in this record is a receipt,
//! never another spendable balance. The wage book and the equity register pay once.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CareerStanding {
    #[default]
    SeekingWork,
    Employee,
    EstablishedWorker,
    Manager,
    CapitalOwner,
    Resettling,
    WorkInterruptedByConflict,
    EmployerLiquidated,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerCareer {
    #[serde(default)] pub person: String,
    #[serde(default)] pub through_day: u32,
    #[serde(default)] pub standing: CareerStanding,
    #[serde(default)] pub home: String,
    #[serde(default)] pub employer: Option<String>,
    #[serde(default)] pub completed_shifts: u16,
    #[serde(default)] pub professional_reputation: u16,
    #[serde(default)] pub professional_contacts: u16,
    #[serde(default)] pub salary_centimes: i64,
    #[serde(default)] pub dividend_centimes: i64,
    // Postings at a day boundary can continue after career settlement.
    #[serde(default)] pub(crate) boundary_salary: i64,
    #[serde(default)] pub(crate) boundary_dividend: i64,
}

impl PlayerCareer {
    pub(crate) fn is_empty(&self) -> bool { self == &Self::default() }
    pub(crate) fn valid_at(&self, day: u32, known: impl Fn(&str) -> bool) -> bool {
        self.is_empty() || (self.through_day <= day && known(&self.person) && !self.home.is_empty()
            && self.employer.as_ref().is_none_or(|id| !id.is_empty())
            && self.professional_reputation <= 10_000 && self.professional_contacts <= 10_000
            && (0..=self.salary_centimes).contains(&self.boundary_salary)
            && (0..=self.dividend_centimes).contains(&self.boundary_dividend))
    }
}

