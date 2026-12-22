//! Read-only projection from population ethos profiles into organization faction traits.
//! Does not mutate `crate::formal_population::ethos` or its population statistics.
use super::*;
use crate::formal_population::ethos::{Bp, EthosProfile, SocialBehaviorModifiers, SocialTraitAxis};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FactionRole {
    Grassroots,
    Management,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EthosBridgeInput {
    pub modifiers: SocialBehaviorModifiers,
    pub market_consumption: Bp,
    pub fulfillment_relief_score: Percent,
}

impl Default for EthosBridgeInput {
    fn default() -> Self {
        Self {
            modifiers: SocialBehaviorModifiers {
                civic_organization: Bp::NEUTRAL,
                civic_mobilization: Bp::NEUTRAL,
                precautionary_saving: Bp::NEUTRAL,
                mobility: Bp::NEUTRAL,
            },
            market_consumption: Bp::NEUTRAL,
            fulfillment_relief_score: Percent(0),
        }
    }
}

impl EthosBridgeInput {
    pub fn from_profile(profile: &EthosProfile, fulfillment_relief_score: Percent) -> Self {
        Self {
            modifiers: profile.social_behavior_modifiers(),
            market_consumption: profile.axis(SocialTraitAxis::MarketConsumption),
            fulfillment_relief_score,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FactionMovementView {
    pub category: &'static str,
    pub label: &'static str,
    pub brewing_percent: u8,
}

fn deviation_points(value: Bp) -> i32 {
    (i32::from(value.get()) - i32::from(Bp::NEUTRAL.get())) / 100
}

fn clamp_percent(value: i32) -> Percent {
    Percent::new(value.clamp(0, 100) as u8).expect("clamped percent")
}

/// Pure, read-only mapping from regional social modifiers and historical fulfillment
/// into baseline faction `greed` / `zeal` / `gratitude`.
pub fn derive_faction_base_traits(role: FactionRole, input: EthosBridgeInput) -> Traits {
    let mobilization = deviation_points(input.modifiers.civic_mobilization).max(0);
    let civic_org = deviation_points(input.modifiers.civic_organization).max(0);
    let consumption = deviation_points(input.market_consumption).max(0);
    let low_saving = (-deviation_points(input.modifiers.precautionary_saving)).max(0);
    let relief = i32::from(input.fulfillment_relief_score.get());

    match role {
        FactionRole::Grassroots => Traits {
            greed: clamp_percent(consumption / 2),
            zeal: clamp_percent(mobilization + civic_org / 2),
            gratitude: clamp_percent(relief),
        },
        FactionRole::Management => Traits {
            greed: clamp_percent(consumption + low_saving),
            zeal: clamp_percent(mobilization / 2),
            gratitude: clamp_percent(relief / 2),
        },
    }
}

/// Adds the seated leader's personal traits onto baseline traits. When a temporary
/// leader is vacated or replaced, passing `None` clears the personal modifier immediately.
pub fn effective_faction_traits(base: Traits, leader: Option<&Leader>) -> Traits {
    let personal = match leader {
        Some(Leader::Historical { traits, .. } | Leader::Temporary { traits, .. }) => *traits,
        None | Some(Leader::Player) => return base,
    };
    Traits {
        greed: clamp_percent(i32::from(base.greed.get()) + i32::from(personal.greed.get())),
        zeal: clamp_percent(i32::from(base.zeal.get()) + i32::from(personal.zeal.get())),
        gratitude: clamp_percent(
            i32::from(base.gratitude.get()) + i32::from(personal.gratitude.get()),
        ),
    }
}

pub fn org_faction_effective_traits(
    org: &Org,
    slot: usize,
    role: FactionRole,
    input: EthosBridgeInput,
) -> io::Result<Traits> {
    if slot >= org.factions().len() {
        return Err(invalid("unknown faction"));
    }
    let base = derive_faction_base_traits(role, input);
    Ok(effective_faction_traits(base, org.leader(slot)))
}

/// Formal display label for faction movements and internal crises (brewing 0..=100%).
pub fn faction_movement_view(kind: Kind, demand: Demand) -> FactionMovementView {
    let (category, label) = match demand.kind {
        DemandKind::Treatment => (
            "派系运动",
            match kind {
                Kind::Enterprise | Kind::Bank => "劳资罢工",
                Kind::MilitaryUnit => "索饷兵变",
                Kind::CentralGovernment | Kind::ProvincialGovernment => "财政抗争",
                Kind::TaxOffice => "怠工抗税",
                Kind::Party | Kind::Department | Kind::Guild | Kind::Exchange => "停摆抗争",
            },
        ),
        DemandKind::Power => (
            "内部危机",
            match kind {
                Kind::CentralGovernment | Kind::ProvincialGovernment => "倒阁与割据危机",
                Kind::MilitaryUnit => "哗变危机",
                Kind::Enterprise | Kind::Bank => "控制权危机",
                Kind::Party | Kind::Department | Kind::TaxOffice | Kind::Guild | Kind::Exchange => "改组危机",
            },
        ),
    };
    FactionMovementView {
        category,
        label,
        brewing_percent: demand.progress.get(),
    }
}


#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OrganizationSocialSignals {
    civic_organization: Bp,
    civic_mobilization: Bp,
    precautionary_saving: Bp,
    mobility: Bp,
}

impl OrganizationSocialSignals {
    pub(crate) const fn new(
        civic_organization: Bp, civic_mobilization: Bp, precautionary_saving: Bp, mobility: Bp,
    ) -> Self {
        Self { civic_organization, civic_mobilization, precautionary_saving, mobility }
    }

    pub const fn civic_organization(self) -> Bp { self.civic_organization }
    pub const fn civic_mobilization(self) -> Bp { self.civic_mobilization }
    pub const fn precautionary_saving(self) -> Bp { self.precautionary_saving }
    pub const fn mobility(self) -> Bp { self.mobility }
}
