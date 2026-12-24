//! One commission per traveller. The reservation, rather than the clock,
//! identifies its arrival. Neither an invitation nor a visit grants a patent.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag="purpose", rename_all="snake_case", deny_unknown_fields)]
pub enum CareerVisit {
    TradeEnvoy { issuer: String, host: String },
    PatentIntroduction { buyer: String, grantor: String, process: String },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Commission {
    pub person: String,
    pub ticket: u64,
    pub destination: String,
    pub visit: CareerVisit,
    #[serde(default)] pub arrived: bool,
}

/// A posting summarises actual resolved engagements of this commander only.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldCareer {
    #[serde(default)] pub person: String,
    #[serde(default)] pub through_battle: u64,
    #[serde(default)] pub seniority: u16,
    #[serde(default)] pub wounded_retired: bool,
}
