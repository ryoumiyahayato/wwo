use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum LocalGovernance { Gentry, ElectedCouncils, WorkersPeasantsSoldiers }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PropertySystem { PrivateMarket, StateControl, PublicRationing }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum CentralDecision { Monarch, ParliamentaryMajority, VanguardParty }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum HeadOfState { Hereditary, PeriodicallyElected, CommitteeNominee }

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GovernanceClauses {
    pub local: LocalGovernance,
    pub property: PropertySystem,
    pub central: CentralDecision,
    pub head: HeadOfState,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Amendment {
    Local(LocalGovernance),
    Property(PropertySystem),
    Central(CentralDecision),
    Head(HeadOfState),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RegimeName {
    AbsoluteMonarchy, ConstitutionalMonarchy, ParliamentaryRepublic, ElectedRepublic,
    SovietSystem, MilitaryStateControl, TransitionalGovernment,
}

impl RegimeName {
    pub fn label(self) -> &'static str {
        match self {
            Self::AbsoluteMonarchy => "君主专制", Self::ConstitutionalMonarchy => "君主立宪",
            Self::ParliamentaryRepublic => "议会共和", Self::ElectedRepublic => "民选共和",
            Self::SovietSystem => "苏维埃制", Self::MilitaryStateControl => "军政统制",
            Self::TransitionalGovernment => "过渡政府",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PowerTransfer { RoyalAppointment, NoConfidence, Election, CommitteeSelection }

impl GovernanceClauses {
    // Opening approximations within the four institutional axes of the simulation.
    // Elected councils can coexist with a cabinet appointed by the crown.
    pub(crate) fn opening(polity: &str) -> Self {
        use CentralDecision::*;
        use HeadOfState::*;
        use LocalGovernance::*;
        let (local, central, head) = match polity {
            "british_isles_1900" | "kingdom_of_belgium" | "kingdom_of_netherlands" |
            "kingdom_of_italy" | "kingdom_of_portugal" | "kingdom_of_spain" |
            "kingdom_of_greece" | "grand_duchy_of_luxembourg" | "kingdom_of_romania" =>
                (ElectedCouncils, ParliamentaryMajority, Hereditary),
            "empire_of_japan" | "german_empire" | "austria_hungary" | "kingdom_of_denmark" |
            "sweden_norway_union" | "principality_of_bulgaria" | "kingdom_of_serbia" =>
                (ElectedCouncils, Monarch, Hereditary),
            "russian_empire" | "qing_empire" | "korean_empire" | "kingdom_of_siam" |
            "ottoman_empire" | "persia_qajar" | "moroccan_sultanate" | "ethiopian_empire" |
            "congo_free_state" | "emirate_of_afghanistan" | "sultanate_of_muscat_oman" |
            "sultanate_of_zanzibar" | "kingdom_of_bhutan" | "kingdom_of_nepal" |
            "principality_of_montenegro" => (Gentry, Monarch, Hereditary),
            "country_fra" | "swiss_confederation" => (ElectedCouncils, ParliamentaryMajority, CommitteeNominee),
            // Republics with an elected president. The parliamentary axis represents their legislature.
            _ => (ElectedCouncils, ParliamentaryMajority, PeriodicallyElected),
        };
        Self { local, property: PropertySystem::PrivateMarket, central, head }
    }

    pub fn regime_name(self) -> RegimeName {
        use CentralDecision::*;
        use HeadOfState::*;
        use LocalGovernance::*;
        use PropertySystem::*;
        use RegimeName::*;
        match (self.local, self.property, self.central, self.head) {
            (Gentry, PrivateMarket | StateControl, Monarch, Hereditary) => AbsoluteMonarchy,
            (ElectedCouncils, PrivateMarket | StateControl, Monarch | ParliamentaryMajority, Hereditary)
                | (Gentry, PrivateMarket, ParliamentaryMajority, Hereditary) => ConstitutionalMonarchy,
            (ElectedCouncils, PrivateMarket | StateControl, ParliamentaryMajority, CommitteeNominee) => ParliamentaryRepublic,
            (ElectedCouncils, PrivateMarket | StateControl, ParliamentaryMajority, PeriodicallyElected) => ElectedRepublic,
            (WorkersPeasantsSoldiers, PublicRationing, VanguardParty, CommitteeNominee) => SovietSystem,
            (WorkersPeasantsSoldiers, StateControl, VanguardParty, CommitteeNominee) => MilitaryStateControl,
            _ => TransitionalGovernment,
        }
    }

    // The organization seat records the executive. Under parliamentary
    // confidence or a committee the sovereign's family has no claim on it.
    pub(crate) fn hereditary_executive(self) -> bool {
        self.head == HeadOfState::Hereditary && self.central == CentralDecision::Monarch
    }

    pub fn permits_transfer(self, path: PowerTransfer) -> bool {
        match path {
            PowerTransfer::RoyalAppointment => self.hereditary_executive(),
            PowerTransfer::NoConfidence => self.central == CentralDecision::ParliamentaryMajority && self.head != HeadOfState::PeriodicallyElected,
            PowerTransfer::Election => self.head == HeadOfState::PeriodicallyElected,
            PowerTransfer::CommitteeSelection => self.head == HeadOfState::CommitteeNominee || self.central == CentralDecision::VanguardParty,
        }
    }

    pub(super) fn amended(mut self, amendment: Amendment) -> Self {
        match amendment {
            Amendment::Local(value) => self.local = value,
            Amendment::Property(value) => self.property = value,
            Amendment::Central(value) => self.central = value,
            Amendment::Head(value) => self.head = value,
        }
        self
    }
}
