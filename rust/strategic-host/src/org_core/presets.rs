//! Dated institutional forms, separate from ownership records and the ledger.
use super::*;
use crate::formal_bootstrap::regime::{CentralDecision, GovernanceClauses, HeadOfState};

pub(crate) fn government_charter(clauses: GovernanceClauses, openness: Percent) -> Charter {
    Charter {
        power: match clauses.central {
            CentralDecision::ParliamentaryMajority => Power::Members,
            CentralDecision::Monarch | CentralDecision::VanguardParty => Power::Command,
        },
        succession: match clauses.head {
            HeadOfState::Hereditary if clauses.hereditary_executive() => Succession::Inheritance,
            HeadOfState::Hereditary if clauses.central == CentralDecision::ParliamentaryMajority =>
                Succession::Election,
            HeadOfState::Hereditary => Succession::Appointment,
            HeadOfState::PeriodicallyElected => Succession::Election,
            HeadOfState::CommitteeNominee if clauses.central == CentralDecision::ParliamentaryMajority =>
                Succession::Election,
            HeadOfState::CommitteeNominee => Succession::Appointment,
        },
        distribution: Distribution::Budget { law: None },
        openness,
    }
}

const fn equity(succession: Succession) -> Charter {
    Charter { power: Power::Capital, succession, distribution: Distribution::Dividends, openness: Percent(100) }
}

pub(crate) const OPENING_BANKS: [(&str, Charter); 4] = [
    ("organization:bank_of_england", equity(Succession::Election)),
    ("organization:banque_de_france", equity(Succession::Appointment)),
    ("organization:deutsche_bank", equity(Succession::Election)),
    ("organization:hongkong_shanghai_bank", equity(Succession::Election)),
];

pub(crate) fn opening_organization_charter(id: &str, kind: Kind) -> Option<Charter> {
    match (kind, id) {
        (Kind::Enterprise, "organization:canadian_pacific" | "organization:suez_canal_company"
            | "organization:nippon_yusen" | "organization:union_steamship_nz") =>
            Some(equity(Succession::Election)),
        (Kind::Enterprise, "organization:chilean_state_railways") => Some(Charter {
            power: Power::Command, succession: Succession::Appointment,
            distribution: Distribution::Budget { law: None }, openness: Percent(100),
        }),
        (Kind::Guild, "organization:civic_uk_tuc" | "organization:civic_us_afl"
            | "organization:civic_fr_cgt" | "organization:civic_jp_kiseikai"
            | "organization:civic_cl_sofofa" | "organization:civic_co_chamber"
            | "organization:civic_ar_rural" | "organization:civic_cn_native_bankers") => Some(Charter {
            power: Power::Members, succession: Succession::Election,
            distribution: Distribution::Budget { law: None }, openness: Percent(100),
        }),
        _ => None,
    }
}

pub(crate) fn opening_factions() -> Vec<Faction> {
    vec![Faction { control: Percent(50), discontent: Percent(0), traits: Traits::default() }; 2]
}
