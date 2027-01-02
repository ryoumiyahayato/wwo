use crate::{
    administrative::{AdminId, AdminStateTable, AdministrativeOpening, MarketStatus},
    formal_character::{self, CharacterOutput},
    formal_clock::{GameClock, MINUTES_PER_DAY, MINUTES_PER_HOUR},
    formal_enterprise::{BreadOffer, EnterpriseOpening, Enterprises},
    formal_household::{Household, HouseholdInvitation, Households},
    formal_ledger::{Balance, Ledger, MAX_AMOUNT},
    formal_livelihood::{self, Livelihood},
    formal_macro::{MacroEconomy, MarketInputs},
    formal_population::{AgeRangeCoverage, CohortId, HistoricalOpening, OpeningAssets, Population},
    formal_save::invalid,
    formal_service::{ServiceRoster, ServiceTarget},
    formal_stock::PersonalHolding,
    formal_wages::WageClaims,
    formal_work::{Job, WorkOpening, WorkState},
    military_grid::GridTopology,
    transport::{operations::{Operations, OperationsState}, SegmentAvailability, TransportNetwork},
};
#[path = "formal_finance.rs"]
pub mod finance;
#[path = "formal_character/career_host.rs"]
mod player_career;
mod estate;
#[path = "formal_technology_v2.rs"]
mod technology_v2;
#[path = "formal_ai.rs"]
pub mod ai;
#[path = "baseline_metrics.rs"]
pub mod baseline_metrics;
#[path = "baseline_runner.rs"]
pub mod baseline_runner;
#[path = "formal_character_actions.rs"]
pub mod character_actions;
#[path = "formal_negotiation/world.rs"]
pub mod negotiation;
#[path = "formal_step.rs"]
mod step;
pub use step::DaySettlement;
#[path = "formal_tech.rs"]
pub mod tech;
#[path = "formal_events.rs"]
pub mod events;
#[path = "formal_telegraph.rs"]
pub mod telegraph;
#[path = "formal_dynamic_crises.rs"]
pub mod dynamic_crises;
#[path = "formal_save_native.rs"]
mod save;
#[cfg(test)]
pub(crate) mod market_stability_soak;
mod historical_places;
pub mod ideology;
mod opening;
pub(crate) use opening::pre_batch_x_zeros;
#[cfg(feature = "visual-audit")]
pub mod visual_audit;
mod administration;
pub use administration::CommercialMarketSite;
mod economic_population;
mod minerals;
mod resource_intel;
pub mod resource_query;
mod population_lookup;
pub mod atlas;
pub use population_lookup::{DistrictPopulationCoverage, DistrictPopulationReadout, DistrictPopulationSummary};
pub(crate) mod bulk_trade;
#[path = "formal_trade/bilateral_rules.rs"]
pub mod bilateral_rules;
pub mod market_party;
pub(crate) use save::WorldSnapshot;
#[cfg(test)]
use step::day_measurement;
#[path = "formal_travel_live.rs"]
mod travel_live;
#[path = "formal_freight.rs"]
pub mod freight;
#[path = "formal_economy_read.rs"]
pub mod economy_read;
pub mod market_quotes;
#[path = "thematic_overlays.rs"]
pub mod thematic_overlays;
#[path = "formal_migration.rs"]
mod migration;
#[path = "formal_battle.rs"]
mod battle;
#[path = "formal_army.rs"]
pub mod army;
#[path = "formal_navy.rs"]
pub mod navy;
pub use battle::{tactical_2d, WorldLandBattle};
#[path = "formal_organization_registration.rs"]
pub mod organization_registration;
mod organization_registry;
mod distributions;
pub mod affiliation;
pub mod allocation;
pub mod succession;
pub mod council;
#[path = "formal_regime.rs"]
pub mod regime;
#[path = "formal_organization_activity.rs"]
pub mod organization_activity;
#[path = "formal_organization_diplomacy.rs"]
pub mod organization_diplomacy;
#[path = "formal_diplomacy_bridge.rs"]
pub mod diplomacy_bridge;
#[path = "formal_counter.rs"]
pub mod counter;
use organization_registration::{OrganizationDirectory, OrganizationMembers};
use organization_activity::OrganizationActivity;
use counter::CounterBook;
pub use travel_live::{mode_name, mode_set};
pub use travel_live::CharacterLocation;
pub use crate::formal_stock::ConsumptionAllocation;
#[path = "formal_enterprise/construction.rs"]
mod enterprise_construction;
pub(crate) use enterprise_construction::ConstructionBook;
pub use enterprise_construction::{
    CityParcel, ConstructionKind, ConstructionPhase, ConstructionRecord, ConstructionStart,
    ConstructionTransition,
};
pub use crate::formal_wages::CompletedFirmWork;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use wwo_character_core::{Language, ASSUMPTION};
#[cfg(test)]
use wwo_character_core::Prologue;

#[derive(Deserialize)]
struct OpeningActivities {
    basis: String,
    lesson_effort: u16,
    lesson_start_hour: i64,
    lesson_hours: i64,
    meal_milli_for_recovery: i64,
    work_injury_interval: u32,
    work_injury_damage: u16,
    work_injury_permanent_loss: u16,
    #[serde(skip)]
    openings: BTreeMap<String, Language>,
    #[serde(skip)]
    spoken: BTreeMap<String, Language>,
    #[serde(skip)]
    alternate: BTreeMap<String,Vec<Language>>,
    #[serde(skip)]
    office_registers: BTreeMap<String, OfficeRegister>,
    written_job_notices: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct OfficeRegister {
    domestic: Option<Language>,
    diplomatic: Option<Language>,
}

impl OpeningActivities {
    fn register_office_languages(&self, system: &mut wwo_character_core::CharacterSystem,
        person: &str, polity: &str) -> io::Result<()> {
        let default = self.openings.get(polity).copied().ok_or_else(|| invalid("opening office lacks domestic language"))?;
        let role = self.office_registers.get(person).copied().unwrap_or_default();
        let domestic = role.domestic.unwrap_or(default);
        let spoken = role.domestic.or_else(|| self.spoken.get(polity).copied()).unwrap_or(domestic);
        let source = format!("opening-office-register:1900:{polity}");
        system.record_opening_office_languages(person, domestic, spoken, role.diplomatic, &source)
            .map_err(io::Error::other)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PersonalActivity { Lesson, Rest, ReadNotice }

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ActivityBooking { kind: PersonalActivity, minute: i64 }

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct PlayerDay {
    booking: Option<ActivityBooking>,
    food_milli: i64,
    last_read_notice: Option<i64>,
    written_job_notice: bool,
}
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

#[path = "formal_enterprise/settlement.rs"]
mod industrial_settlement;
#[path = "formal_enterprise/production_methods.rs"]
mod production_methods;



pub(crate) const START_DATE: &str = "1900-01-01";

// Player selection only chooses a place and identity. Every opening uses the
// same dated world sources, statistical bindings, and population totals.
pub const OPENINGS: &[(&str, &str)] = &[
    ("country_fra", "paris"),
    ("british_isles_1900", "london"),
    ("german_empire", "berlin"),
    ("russian_empire", "st_petersburg"),
    ("qing_empire", "beijing"),
    ("empire_of_japan", "tokyo"),
];

#[derive(Clone, Debug, Deserialize)]
pub struct Polity {
    pub id: String,
    pub name_zh: String,
    pub flag_id: String,
    pub valid_from: String,
    pub valid_to: String,
    pub controller_id: String,
    pub relationship: String,
    #[serde(default)]
    pub capital: Option<PolityCapital>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PolityCapital {
    pub name: String,
    pub lon: f64,
    pub lat: f64,
}

impl Polity {
    pub fn runtime_id(&self) -> String {
        format!("state:{}", self.id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthorityKind {
    Administration,
    Occupation,
    Protection,
    LegacyController,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub parent_country_id: String,
    #[serde(default)]
    pub parent_region_id: String,
    pub lon_lat: Option<[f64; 2]>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteMode {
    Road,
    Rail,
    Shipping,
}

#[derive(Clone, Debug)]
pub struct Route {
    pub id: String,
    pub mode: RouteMode,
    pub from_place_id: String,
    pub to_place_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningPerson {
    pub id: String,
    pub claim_id: String,
    pub opening_source_id: String,
    pub polity_id: String,
    pub place_id: String,
    birth_year: u16,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RuntimePerson {
    origin: OpeningPerson,
    name: String,
    born_day: Option<u32>,
}

impl RuntimePerson {
    fn at(id: &str, name: String, place: &str, unit: &str, birth_year: u16, born_day: Option<u32>) -> Self {
        Self {
            origin: OpeningPerson {
                id: id.into(), claim_id: format!("formal_population_claim:{id}"),
                opening_source_id: unit.into(), polity_id: String::new(), place_id: place.into(), birth_year,
            },
            name, born_day,
        }
    }

    fn identity(&self) -> io::Result<formal_character::Identity> {
        if let Some(office) = organization_registration::opening_office_for(&self.origin.id) {
            if self.name != office.name || self.origin.place_id != office.seat
                || self.origin.birth_year != office.birth_year || self.born_day.is_some()
            {
                return Err(invalid("runtime identity differs from the historical officeholder"));
            }
            return formal_character::Identity::new(
                i64::from(office.birth_year), self.name.clone(), office.source.into(), true,
            ).map_err(io::Error::other);
        }
        match self.born_day {
            Some(day) => Ok(formal_character::Identity::native_birth(day, self.name.clone())),
            None => formal_character::Identity::new(
                i64::from(self.origin.birth_year), self.name.clone(), ASSUMPTION.into(), true,
            ).map_err(io::Error::other),
        }
    }
}

pub(crate) fn historical_person_birth(id: &str) -> Option<(crate::formal_population::CohortSex, u16)> {
    organization_registration::opening_office_for(id).map(|office| (office.sex, office.birth_year))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct OpeningArea {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct OpeningSite {
    pub id: String,
    pub label: String,
    pub coordinates: [f64; 2],
    pub path: Vec<OpeningArea>,
    pub unavailable: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum EconomicOpening {
    #[default]
    Legacy,
    BatchX,
    /// Standalone evidence-bound historical industry scenario; never a default for old slots.
    ParisClichy1900V1,
    // Retired experimental anchors kept decodable. V1's filtered operation
    // graph also changed which opening stocks were recalibrated. Do not hydrate
    // its omitted values from the V2 neutral opening.
    EquipmentWorks1900V1,
    ParisClichyEquipment1900V1,
    EquipmentWorks1900V2,
    ParisClichyEquipment1900V2,
    ParisClichyEquipmentNobel1900V3,
    ParisClichyEquipmentNobelSalin1900V4,
    ParisClichyEquipmentNobelSalinBaku1900V5,
    JointIndustryDonbas1900V6,
    JointIndustryBlackSea1900V7,
    JointIndustryRailwayWorks1900V8,
    JointIndustryChemnitz1900V9,
    JointIndustryDonbasRail1900V10,
    JointIndustryClichyMeter1900V11,
    JointIndustryRangoon1900V12,
    JointIndustryFeeders1900V13,
    JointIndustrySupply1900V14,
    JointIndustryWorks1900V15,
    JointIndustryLighting1900V16,
    JointIndustryService1900V17,
    JointIndustrySusu1900V18,
    JointIndustryStillFuel1900V19,
    JointIndustryInstallments1900V20,
    JointIndustryIndiesLighting1900V21,
    JointIndustryClichyArcs1900V22,
    JointIndustrySteel1900V23,
    JointIndustryBranobel1900V24,
    JointIndustryBakuRailFuel1900V25,
    JointIndustryRegisteredStills1900V26,
    JointIndustryRetrofitQueue1900V27,
    JointIndustryClichyDispatch1900V28,
    JointIndustryRajLighting1900V29,
    JointIndustryMachineTranches1900V30,
    JointIndustryRajDistribution1900V31,
    JointIndustryClichyLighting1900V32,
    JointIndustryYuzovkaHearth1900V33,
    JointIndustryAssam1900V34,
    JointIndustryUpkeep1900V35,
    JointIndustryBatignolles1900V36,
    JointIndustryBakuWorks1900V37,
    JointIndustryAdenCoal1900V38,
    JointIndustryShiftOrders1900V39,
    JointIndustryAssamRail1900V40,
    JointIndustryMachineCooperation1900V41,
    JointIndustryRajLampBudget1900V42,
    JointIndustryStillCost1900V43,
    JointIndustryBalakhany1900V44,
    JointIndustryClichySettlement1900V45,
    JointIndustryShiftFuel1900V46,
    JointIndustryRajOilTrade1900V47,
    JointIndustryLocalTranches1900V48,
    JointIndustryRubberHaul1900V49,
    JointIndustryFieldSupply1900V50,
    JointIndustryClichyTail1900V51,
    JointIndustryCokeLoad1900V52,
    JointIndustryNanterre1900V53,
    JointIndustryBlackTown1900V54,
    JointIndustryOreOrigin1900V55,
    JointIndustrySusuDelivery1900V56,
    JointIndustryRajLampUse1900V57,
    JointIndustryQuayRail1900V58,
    JointIndustryBakuSales1900V59,
    JointIndustryClichyCrew1900V60,
    JointIndustryRubberReserve1900V61,
    JointIndustryKitRoute1900V62,
    JointIndustryMakumSurvey1900V63,
    JointIndustryClichyEntry1900V64,
    JointIndustryKitCoal1900V65,
    JointIndustryTimelyKit1900V66,
    JointIndustryNamdang1900V67,
    JointIndustryClichyAccess1900V68,
    JointIndustryAmazon1900V69,
    JointIndustryClichyMinutes1900V70,
    JointIndustryOilRoute1900V71,
    JointIndustryClichySpill1900V72,
    JointIndustryLampPriority1900V73,
    JointIndustryBakuJoint1900V74,
    JointIndustryRubberLots1900V75,
    JointIndustryChemicalLots1900V76,
    JointIndustryBalakhanyWatches1900V77,
    JointIndustrySalinRail1900V78,
    JointIndustryKitWindows1900V79,
    JointIndustryRussianLighting1900V80,
    JointIndustryRailParts1900V81,
    JointIndustryClichyStatement1900V82,
    JointIndustryBalakhanyOrder1900V83,
    JointIndustryRubberCarts1900V84,
    JointIndustryClichyRelief1900V85,
    JointIndustryDigboiOrder1900V86,
    JointIndustryClichyAbsence1900V87,
    JointIndustryBlackTownCrew1900V88,
    JointIndustryLampOrders1900V89,
    JointIndustryClichyPair1900V90,
    JointIndustrySusuTank1900V91,
    JointIndustryKitFollowup1900V92,
    JointIndustryClichyReview1900V93,
    JointIndustryBayonne1900V94,
    JointIndustryHalles1900V95,
    JointIndustryNewarkTools1900V96,
    JointIndustryEasternStills1900V97,
    JointIndustryKitLanding1900V98,
    JointIndustryHallesLoad1900V99,
    JointIndustryAmericanLighting1900V100,
    JointIndustryRubberLanding1900V101,
    JointIndustryHallesGrant1900V102,
    JointIndustryAmericanOilTrade1900V103,
    JointIndustryKitBalance1900V104,
    JointIndustryStillOutlets1900V105,
    JointIndustryRepairParts1900V106,
    JointIndustryLampWatches1900V107,
    JointIndustryOilInquiry1900V108,
    JointIndustryMachineSupply1900V109,
    JointIndustryClichyReserve1900V110,
    JointIndustryStillInputs1900V111,
    JointIndustryStillStores1900V112,
    JointIndustryYuzovkaCoal1900V113,
    JointIndustryRubberCharge1900V114,
    JointIndustryBakuTurnover1900V115,
    JointIndustryColdDraw1900V116,
    JointIndustryBayonneCrew1900V117,
    JointIndustryRubberBalance1900V118,
    JointIndustryYuzovkaCoke1900V119,
    JointIndustryBakuHiring1900V120,
    JointIndustrySteelLot1900V121,
    JointIndustryLampRoom1900V122,
    JointIndustryMachineOrigin1900V123,
    JointIndustryClichyRefit1900V124,
    JointIndustryGermanLighting1900V125,
    JointIndustryYuzovkaHeat1900V126,
    JointIndustryLampImports1900V127,
    JointIndustryMachineInquiry1900V128,
    JointIndustryLampPorts1900V129,
    JointIndustryOreRail1900V130,
    JointIndustryMachineSales1900V131,
    JointIndustryKashiwazaki1900V132,
    JointIndustryKumazawa1900V133,
    JointIndustryStillCash1900V134,
    JointIndustrySusuCoal1900V135,
    JointIndustryNanterreWatch1900V136,
    JointIndustryLampWallet1900V137,
    JointIndustryRubberWindows1900V138,
    JointIndustrySusuProbe1900V139,
    JointIndustryStillRefill1900V140,
    JointIndustryClichyBasket1900V141,
    JointIndustryKitBunkers1900V142,
    JointIndustryMachineCarry1900V143,
    JointIndustryClichyCoalCover1900V144,
    JointIndustryGrozny1900V145,
    JointIndustryRubberTransit1900V146,
    JointIndustryRussianDelivery1900V147,
    JointIndustryLampTransit1900V148,
    JointIndustryRailUpkeep1900V149,
    JointIndustryGroznyPipe1900V150,
    JointIndustryStillCredit1900V151,
    JointIndustryMetalLots1900V152,
    JointIndustryShopWear1900V153,
    JointIndustryClichyRestock1900V154,
    JointIndustryTrancheCoal1900V155,
    JointIndustryHallesWatch1900V156,
    JointIndustryCampina1900V157,
    JointIndustryRomanianLighting1900V158,
    JointIndustryInstalledFuel1900V159,
    JointIndustryCampinaPipe1900V160,
    JointIndustryPowerEquipment1900V161,
    JointIndustryProcessEquipment1900V162,
    JointIndustryStillArrivals1900V163,
    JointIndustryRetailLamps1900V164,
}

impl EconomicOpening {
    pub(crate) fn joint_industry_rules(self) -> bool {
        self == Self::ParisClichyEquipmentNobel1900V3 || self.salin_opening()
    }

    pub(crate) fn salin_opening(self) -> bool {
        self == Self::ParisClichyEquipmentNobelSalin1900V4 || self.baku_rail()
    }

    pub(crate) fn baku_rail(self) -> bool {
        self == Self::ParisClichyEquipmentNobelSalinBaku1900V5 || self.donbas_opening()
    }

    pub(crate) fn donbas_opening(self) -> bool {
        self == Self::JointIndustryDonbas1900V6 || self.black_sea_opening()
    }

    pub(crate) fn black_sea_opening(self) -> bool {
        self == Self::JointIndustryBlackSea1900V7 || self.railway_works_opening()
    }

    pub(crate) fn railway_works_opening(self) -> bool {
        self == Self::JointIndustryRailwayWorks1900V8 || self.chemnitz_opening()
    }

    pub(crate) fn chemnitz_opening(self) -> bool {
        self == Self::JointIndustryChemnitz1900V9 || self.donbas_rail()
    }

    pub(crate) fn donbas_rail(self) -> bool {
        self == Self::JointIndustryDonbasRail1900V10 || self.metered_power()
    }

    pub(crate) fn metered_power(self) -> bool {
        self == Self::JointIndustryClichyMeter1900V11 || self.rangoon_opening()
    }

    pub(crate) fn rangoon_opening(self) -> bool {
        self == Self::JointIndustryRangoon1900V12 || self.industrial_feeders()
    }

    pub(crate) fn industrial_feeders(self) -> bool {
        self == Self::JointIndustryFeeders1900V13 || self.industry_supply()
    }

    pub(crate) fn industry_supply(self) -> bool {
        self == Self::JointIndustrySupply1900V14 || self.industry_works()
    }

    pub(crate) fn industry_works(self) -> bool {
        self == Self::JointIndustryWorks1900V15 || self.industry_lighting()
    }

    pub(crate) fn industry_lighting(self) -> bool {
        self == Self::JointIndustryLighting1900V16 || self.industry_service()
    }

    pub(crate) fn industry_service(self) -> bool {
        self == Self::JointIndustryService1900V17 || self.industry_susu()
    }

    pub(crate) fn industry_susu(self) -> bool {
        self == Self::JointIndustrySusu1900V18 || self.industry_still_fuel()
    }

    pub(crate) fn industry_still_fuel(self) -> bool {
        self == Self::JointIndustryStillFuel1900V19 || self.industry_installments()
    }

    pub(crate) fn industry_installments(self) -> bool {
        self == Self::JointIndustryInstallments1900V20 || self.industry_indies_lighting()
    }

    pub(crate) fn industry_indies_lighting(self) -> bool {
        self == Self::JointIndustryIndiesLighting1900V21 || self.industry_clichy_arcs()
    }

    pub(crate) fn industry_clichy_arcs(self) -> bool {
        self == Self::JointIndustryClichyArcs1900V22 || self.industry_steel()
    }

    pub(crate) fn industry_steel(self) -> bool {
        self == Self::JointIndustrySteel1900V23 || self.industry_branobel()
    }

    pub(crate) fn industry_branobel(self) -> bool {
        self == Self::JointIndustryBranobel1900V24 || self.industry_baku_rail_fuel()
    }

    pub(crate) fn industry_baku_rail_fuel(self) -> bool {
        self == Self::JointIndustryBakuRailFuel1900V25 || self.industry_registered_stills()
    }

    pub(crate) fn industry_registered_stills(self) -> bool {
        self == Self::JointIndustryRegisteredStills1900V26 || self.industry_retrofit_queue()
    }

    pub(crate) fn industry_retrofit_queue(self) -> bool {
        self == Self::JointIndustryRetrofitQueue1900V27 || self.industry_clichy_dispatch()
    }

    pub(crate) fn industry_clichy_dispatch(self) -> bool {
        self == Self::JointIndustryClichyDispatch1900V28 || self.industry_raj_lighting()
    }

    pub(crate) fn industry_raj_lighting(self) -> bool {
        self == Self::JointIndustryRajLighting1900V29 || self.industry_machine_tranches()
    }

    pub(crate) fn industry_machine_tranches(self) -> bool {
        self == Self::JointIndustryMachineTranches1900V30 || self.industry_raj_distribution()
    }

    pub(crate) fn industry_raj_distribution(self) -> bool {
        self == Self::JointIndustryRajDistribution1900V31 || self.industry_clichy_lighting()
    }

    pub(crate) fn industry_clichy_lighting(self) -> bool {
        self == Self::JointIndustryClichyLighting1900V32 || self.industry_yuzovka_hearth()
    }

    pub(crate) fn industry_yuzovka_hearth(self) -> bool {
        self == Self::JointIndustryYuzovkaHearth1900V33 || self.industry_assam()
    }

    pub(crate) fn industry_assam(self) -> bool {
        self == Self::JointIndustryAssam1900V34 || self.industry_upkeep()
    }

    pub(crate) fn industry_upkeep(self) -> bool {
        self == Self::JointIndustryUpkeep1900V35 || self.industry_batignolles()
    }

    pub(crate) fn industry_batignolles(self) -> bool {
        self == Self::JointIndustryBatignolles1900V36 || self.industry_baku_works()
    }

    pub(crate) fn industry_baku_works(self) -> bool {
        self == Self::JointIndustryBakuWorks1900V37 || self.industry_aden_coal()
    }

    pub(crate) fn industry_aden_coal(self) -> bool {
        self == Self::JointIndustryAdenCoal1900V38 || self.industry_shift_orders()
    }

    pub(crate) fn industry_shift_orders(self) -> bool {
        self == Self::JointIndustryShiftOrders1900V39 || self.industry_assam_rail()
    }

    pub(crate) fn industry_assam_rail(self) -> bool {
        self == Self::JointIndustryAssamRail1900V40 || self.industry_machine_cooperation()
    }

    pub(crate) fn industry_machine_cooperation(self) -> bool {
        self == Self::JointIndustryMachineCooperation1900V41 || self.industry_raj_lamp_budget()
    }

    pub(crate) fn industry_raj_lamp_budget(self) -> bool {
        self == Self::JointIndustryRajLampBudget1900V42 || self.industry_still_cost()
    }

    pub(crate) fn industry_still_cost(self) -> bool {
        self == Self::JointIndustryStillCost1900V43 || self.industry_balakhany()
    }

    pub(crate) fn industry_balakhany(self) -> bool {
        self == Self::JointIndustryBalakhany1900V44 || self.industry_clichy_settlement()
    }

    pub(crate) fn industry_clichy_settlement(self) -> bool {
        self == Self::JointIndustryClichySettlement1900V45 || self.industry_shift_fuel()
    }

    pub(crate) fn industry_shift_fuel(self) -> bool {
        self == Self::JointIndustryShiftFuel1900V46 || self.industry_raj_oil_trade()
    }

    pub(crate) fn industry_raj_oil_trade(self) -> bool {
        self == Self::JointIndustryRajOilTrade1900V47 || self.industry_local_tranches()
    }

    pub(crate) fn industry_local_tranches(self) -> bool {
        self == Self::JointIndustryLocalTranches1900V48 || self.industry_rubber_haul()
    }

    pub(crate) fn industry_rubber_haul(self) -> bool {
        self == Self::JointIndustryRubberHaul1900V49 || self.industry_field_supply()
    }

    pub(crate) fn industry_field_supply(self) -> bool {
        self == Self::JointIndustryFieldSupply1900V50 || self.industry_clichy_tail()
    }

    pub(crate) fn industry_clichy_tail(self) -> bool {
        self == Self::JointIndustryClichyTail1900V51 || self.industry_coke_load()
    }

    pub(crate) fn industry_coke_load(self) -> bool {
        self == Self::JointIndustryCokeLoad1900V52 || self.industry_nanterre()
    }

    pub(crate) fn industry_nanterre(self) -> bool {
        self == Self::JointIndustryNanterre1900V53 || self.industry_black_town()
    }

    pub(crate) fn industry_black_town(self) -> bool {
        self == Self::JointIndustryBlackTown1900V54 || self.industry_ore_origin()
    }

    pub(crate) fn industry_ore_origin(self) -> bool {
        self == Self::JointIndustryOreOrigin1900V55 || self.industry_susu_delivery()
    }

    pub(crate) fn industry_susu_delivery(self) -> bool {
        self == Self::JointIndustrySusuDelivery1900V56 || self.industry_raj_lamp_use()
    }

    pub(crate) fn industry_raj_lamp_use(self) -> bool {
        self == Self::JointIndustryRajLampUse1900V57 || self.industry_quay_rail()
    }

    pub(crate) fn industry_quay_rail(self) -> bool {
        self == Self::JointIndustryQuayRail1900V58 || self.industry_baku_sales()
    }

    pub(crate) fn industry_baku_sales(self) -> bool {
        self == Self::JointIndustryBakuSales1900V59 || self.industry_clichy_crew()
    }

    pub(crate) fn industry_clichy_crew(self) -> bool {
        self == Self::JointIndustryClichyCrew1900V60 || self.industry_rubber_reserve()
    }

    pub(crate) fn industry_rubber_reserve(self) -> bool {
        self == Self::JointIndustryRubberReserve1900V61 || self.industry_kit_route()
    }

    pub(crate) fn industry_kit_route(self) -> bool {
        self == Self::JointIndustryKitRoute1900V62 || self.industry_makum_survey()
    }

    pub(crate) fn industry_makum_survey(self) -> bool {
        self == Self::JointIndustryMakumSurvey1900V63 || self.industry_clichy_entry()
    }

    pub(crate) fn industry_clichy_entry(self) -> bool {
        self == Self::JointIndustryClichyEntry1900V64 || self.industry_kit_coal()
    }

    pub(crate) fn industry_kit_coal(self) -> bool {
        self == Self::JointIndustryKitCoal1900V65 || self.industry_timely_kit()
    }

    pub(crate) fn industry_timely_kit(self) -> bool {
        self == Self::JointIndustryTimelyKit1900V66 || self.industry_namdang()
    }

    pub(crate) fn industry_namdang(self) -> bool {
        self == Self::JointIndustryNamdang1900V67 || self.industry_clichy_access()
    }

    pub(crate) fn industry_clichy_access(self) -> bool {
        self == Self::JointIndustryClichyAccess1900V68 || self.industry_amazon()
    }

    pub(crate) fn industry_amazon(self) -> bool {
        self == Self::JointIndustryAmazon1900V69 || self.industry_clichy_minutes()
    }

    pub(crate) fn industry_clichy_minutes(self) -> bool {
        self == Self::JointIndustryClichyMinutes1900V70 || self.industry_oil_route()
    }

    pub(crate) fn industry_oil_route(self) -> bool {
        self == Self::JointIndustryOilRoute1900V71 || self.industry_clichy_spill()
    }

    pub(crate) fn industry_clichy_spill(self) -> bool {
        self == Self::JointIndustryClichySpill1900V72 || self.industry_lamp_priority()
    }

    pub(crate) fn industry_lamp_priority(self) -> bool {
        self == Self::JointIndustryLampPriority1900V73 || self.industry_baku_joint()
    }

    pub(crate) fn industry_baku_joint(self) -> bool {
        self == Self::JointIndustryBakuJoint1900V74 || self.industry_rubber_lots()
    }

    pub(crate) fn industry_rubber_lots(self) -> bool {
        self == Self::JointIndustryRubberLots1900V75 || self.industry_chemical_lots()
    }

    pub(crate) fn industry_chemical_lots(self) -> bool {
        self == Self::JointIndustryChemicalLots1900V76 || self.industry_balakhany_watches()
    }

    pub(crate) fn industry_balakhany_watches(self) -> bool {
        self == Self::JointIndustryBalakhanyWatches1900V77 || self.industry_salin_rail()
    }

    pub(crate) fn industry_salin_rail(self) -> bool {
        self == Self::JointIndustrySalinRail1900V78 || self.industry_kit_windows()
    }

    pub(crate) fn industry_kit_windows(self) -> bool {
        self == Self::JointIndustryKitWindows1900V79 || self.industry_russian_lighting()
    }

    pub(crate) fn industry_russian_lighting(self) -> bool {
        self == Self::JointIndustryRussianLighting1900V80 || self.industry_rail_parts()
    }

    pub(crate) fn industry_rail_parts(self) -> bool {
        self == Self::JointIndustryRailParts1900V81 || self.industry_clichy_statement()
    }

    pub(crate) fn industry_clichy_statement(self) -> bool {
        self == Self::JointIndustryClichyStatement1900V82 || self.industry_balakhany_order()
    }

    pub(crate) fn industry_balakhany_order(self) -> bool {
        self == Self::JointIndustryBalakhanyOrder1900V83 || self.industry_rubber_carts()
    }

    pub(crate) fn industry_rubber_carts(self) -> bool {
        self == Self::JointIndustryRubberCarts1900V84 || self.industry_clichy_relief()
    }

    pub(crate) fn industry_clichy_relief(self) -> bool {
        self == Self::JointIndustryClichyRelief1900V85 || self.industry_digboi_order()
    }

    pub(crate) fn industry_digboi_order(self) -> bool {
        self == Self::JointIndustryDigboiOrder1900V86 || self.industry_clichy_absence()
    }

    pub(crate) fn industry_clichy_absence(self) -> bool {
        self == Self::JointIndustryClichyAbsence1900V87 || self.industry_black_town_crew()
    }

    pub(crate) fn industry_black_town_crew(self) -> bool {
        self == Self::JointIndustryBlackTownCrew1900V88 || self.industry_lamp_orders()
    }

    pub(crate) fn industry_lamp_orders(self) -> bool {
        self == Self::JointIndustryLampOrders1900V89 || self.industry_clichy_pair()
    }

    pub(crate) fn industry_clichy_pair(self) -> bool {
        self == Self::JointIndustryClichyPair1900V90 || self.industry_susu_tank()
    }

    pub(crate) fn industry_susu_tank(self) -> bool {
        self == Self::JointIndustrySusuTank1900V91 || self.industry_kit_followup()
    }

    pub(crate) fn industry_kit_followup(self) -> bool {
        self == Self::JointIndustryKitFollowup1900V92 || self.industry_clichy_review()
    }

    pub(crate) fn industry_clichy_review(self) -> bool {
        self == Self::JointIndustryClichyReview1900V93 || self.industry_bayonne()
    }

    pub(crate) fn industry_bayonne(self) -> bool {
        self == Self::JointIndustryBayonne1900V94 || self.industry_halles()
    }

    pub(crate) fn industry_halles(self) -> bool {
        self == Self::JointIndustryHalles1900V95 || self.industry_newark_tools()
    }

    pub(crate) fn industry_newark_tools(self) -> bool {
        self == Self::JointIndustryNewarkTools1900V96 || self.industry_eastern_stills()
    }

    pub(crate) fn industry_eastern_stills(self) -> bool {
        self == Self::JointIndustryEasternStills1900V97 || self.industry_kit_landing()
    }

    pub(crate) fn industry_kit_landing(self) -> bool {
        self == Self::JointIndustryKitLanding1900V98 || self.industry_halles_load()
    }

    pub(crate) fn industry_halles_load(self) -> bool {
        self == Self::JointIndustryHallesLoad1900V99 || self.industry_american_lighting()
    }

    pub(crate) fn industry_american_lighting(self) -> bool {
        self == Self::JointIndustryAmericanLighting1900V100 || self.industry_rubber_landing()
    }

    pub(crate) fn industry_rubber_landing(self) -> bool {
        self == Self::JointIndustryRubberLanding1900V101 || self.industry_halles_grant()
    }

    pub(crate) fn industry_halles_grant(self) -> bool {
        self == Self::JointIndustryHallesGrant1900V102 || self.industry_american_oil_trade()
    }

    pub(crate) fn industry_american_oil_trade(self) -> bool {
        self == Self::JointIndustryAmericanOilTrade1900V103 || self.industry_kit_balance()
    }

    pub(crate) fn industry_kit_balance(self) -> bool {
        self == Self::JointIndustryKitBalance1900V104 || self.industry_still_outlets()
    }

    pub(crate) fn industry_still_outlets(self) -> bool {
        self == Self::JointIndustryStillOutlets1900V105 || self.industry_repair_parts()
    }

    pub(crate) fn industry_repair_parts(self) -> bool {
        self == Self::JointIndustryRepairParts1900V106 || self.industry_lamp_watches()
    }

    pub(crate) fn industry_lamp_watches(self) -> bool {
        self == Self::JointIndustryLampWatches1900V107 || self.industry_oil_inquiry()
    }

    pub(crate) fn industry_oil_inquiry(self) -> bool {
        self == Self::JointIndustryOilInquiry1900V108 || self.industry_machine_supply()
    }

    pub(crate) fn industry_machine_supply(self) -> bool {
        self == Self::JointIndustryMachineSupply1900V109 || self.industry_clichy_reserve()
    }

    pub(crate) fn industry_clichy_reserve(self) -> bool {
        self == Self::JointIndustryClichyReserve1900V110 || self.industry_still_inputs()
    }

    pub(crate) fn industry_still_inputs(self) -> bool {
        self == Self::JointIndustryStillInputs1900V111 || self.industry_still_stores()
    }

    pub(crate) fn industry_still_stores(self) -> bool {
        self == Self::JointIndustryStillStores1900V112 || self.industry_yuzovka_coal()
    }

    pub(crate) fn industry_yuzovka_coal(self) -> bool {
        self == Self::JointIndustryYuzovkaCoal1900V113 || self.industry_rubber_charge()
    }

    pub(crate) fn industry_rubber_charge(self) -> bool {
        self == Self::JointIndustryRubberCharge1900V114 || self.industry_baku_turnover()
    }

    pub(crate) fn industry_baku_turnover(self) -> bool {
        self == Self::JointIndustryBakuTurnover1900V115 || self.industry_cold_draw()
    }

    pub(crate) fn industry_cold_draw(self) -> bool {
        self == Self::JointIndustryColdDraw1900V116 || self.industry_bayonne_crew()
    }

    pub(crate) fn industry_bayonne_crew(self) -> bool {
        self == Self::JointIndustryBayonneCrew1900V117 || self.industry_rubber_balance()
    }

    pub(crate) fn industry_rubber_balance(self) -> bool {
        self == Self::JointIndustryRubberBalance1900V118 || self.industry_yuzovka_coke()
    }

    pub(crate) fn industry_yuzovka_coke(self) -> bool {
        self == Self::JointIndustryYuzovkaCoke1900V119 || self.industry_baku_hiring()
    }

    pub(crate) fn industry_baku_hiring(self) -> bool {
        self == Self::JointIndustryBakuHiring1900V120 || self.industry_steel_lot()
    }

    pub(crate) fn industry_steel_lot(self) -> bool {
        self == Self::JointIndustrySteelLot1900V121 || self.industry_lamp_room()
    }

    pub(crate) fn industry_lamp_room(self) -> bool {
        self == Self::JointIndustryLampRoom1900V122 || self.industry_machine_origin()
    }

    pub(crate) fn industry_machine_origin(self) -> bool {
        self == Self::JointIndustryMachineOrigin1900V123 || self.industry_clichy_refit()
    }

    pub(crate) fn industry_clichy_refit(self) -> bool {
        self == Self::JointIndustryClichyRefit1900V124 || self.industry_german_lighting()
    }

    pub(crate) fn industry_german_lighting(self) -> bool {
        self == Self::JointIndustryGermanLighting1900V125 || self.industry_yuzovka_heat()
    }

    pub(crate) fn industry_yuzovka_heat(self) -> bool {
        self == Self::JointIndustryYuzovkaHeat1900V126 || self.industry_lamp_imports()
    }

    pub(crate) fn industry_lamp_imports(self) -> bool {
        self == Self::JointIndustryLampImports1900V127 || self.industry_machine_inquiry()
    }

    pub(crate) fn industry_machine_inquiry(self) -> bool {
        self == Self::JointIndustryMachineInquiry1900V128 || self.industry_lamp_ports()
    }

    pub(crate) fn industry_lamp_ports(self) -> bool {
        self == Self::JointIndustryLampPorts1900V129 || self.industry_ore_rail()
    }

    pub(crate) fn industry_ore_rail(self) -> bool {
        self == Self::JointIndustryOreRail1900V130 || self.industry_machine_sales()
    }

    pub(crate) fn industry_machine_sales(self) -> bool {
        self == Self::JointIndustryMachineSales1900V131 || self.industry_kashiwazaki()
    }

    pub(crate) fn industry_kashiwazaki(self) -> bool {
        self == Self::JointIndustryKashiwazaki1900V132 || self.industry_kumazawa()
    }

    pub(crate) fn industry_kumazawa(self) -> bool {
        self == Self::JointIndustryKumazawa1900V133 || self.industry_still_cash()
    }

    pub(crate) fn industry_still_cash(self) -> bool {
        self == Self::JointIndustryStillCash1900V134 || self.industry_susu_coal()
    }

    pub(crate) fn industry_susu_coal(self) -> bool {
        self == Self::JointIndustrySusuCoal1900V135 || self.industry_nanterre_watch()
    }

    pub(crate) fn industry_nanterre_watch(self) -> bool {
        self == Self::JointIndustryNanterreWatch1900V136 || self.industry_lamp_wallet()
    }

    pub(crate) fn industry_lamp_wallet(self) -> bool {
        self == Self::JointIndustryLampWallet1900V137 || self.industry_rubber_windows()
    }

    pub(crate) fn industry_rubber_windows(self) -> bool {
        self == Self::JointIndustryRubberWindows1900V138 || self.industry_susu_probe()
    }

    pub(crate) fn industry_susu_probe(self) -> bool {
        self == Self::JointIndustrySusuProbe1900V139 || self.industry_still_refill()
    }

    pub(crate) fn industry_still_refill(self) -> bool {
        self == Self::JointIndustryStillRefill1900V140 || self.industry_clichy_basket()
    }

    pub(crate) fn industry_clichy_basket(self) -> bool {
        self == Self::JointIndustryClichyBasket1900V141 || self.industry_kit_bunkers()
    }

    pub(crate) fn industry_kit_bunkers(self) -> bool {
        self == Self::JointIndustryKitBunkers1900V142 || self.industry_machine_carry()
    }

    pub(crate) fn industry_machine_carry(self) -> bool {
        self == Self::JointIndustryMachineCarry1900V143 || self.industry_clichy_coal_cover()
    }

    pub(crate) fn industry_clichy_coal_cover(self) -> bool {
        self == Self::JointIndustryClichyCoalCover1900V144 || self.industry_grozny()
    }

    pub(crate) fn industry_grozny(self) -> bool {
        self == Self::JointIndustryGrozny1900V145 || self.industry_rubber_transit()
    }

    pub(crate) fn industry_rubber_transit(self) -> bool {
        self == Self::JointIndustryRubberTransit1900V146 || self.industry_russian_delivery()
    }

    pub(crate) fn industry_russian_delivery(self) -> bool {
        self == Self::JointIndustryRussianDelivery1900V147 || self.industry_lamp_transit()
    }

    pub(crate) fn industry_lamp_transit(self) -> bool {
        self == Self::JointIndustryLampTransit1900V148 || self.industry_rail_upkeep()
    }

    pub(crate) fn industry_rail_upkeep(self) -> bool {
        self == Self::JointIndustryRailUpkeep1900V149 || self.industry_grozny_pipe()
    }

    pub(crate) fn industry_grozny_pipe(self) -> bool {
        self == Self::JointIndustryGroznyPipe1900V150 || self.industry_still_credit()
    }

    pub(crate) fn industry_still_credit(self) -> bool {
        self == Self::JointIndustryStillCredit1900V151 || self.industry_metal_lots()
    }

    pub(crate) fn industry_metal_lots(self) -> bool {
        self == Self::JointIndustryMetalLots1900V152 || self.industry_shop_wear()
    }

    pub(crate) fn industry_shop_wear(self) -> bool {
        self == Self::JointIndustryShopWear1900V153 || self.industry_clichy_restock()
    }

    pub(crate) fn industry_clichy_restock(self) -> bool {
        self == Self::JointIndustryClichyRestock1900V154 || self.industry_tranche_coal()
    }

    pub(crate) fn industry_tranche_coal(self) -> bool {
        self == Self::JointIndustryTrancheCoal1900V155 || self.industry_halles_watch()
    }

    pub(crate) fn industry_halles_watch(self) -> bool {
        self == Self::JointIndustryHallesWatch1900V156 || self.industry_campina()
    }

    pub(crate) fn industry_campina(self) -> bool {
        self == Self::JointIndustryCampina1900V157 || self.industry_romanian_lighting()
    }

    pub(crate) fn industry_romanian_lighting(self) -> bool {
        self == Self::JointIndustryRomanianLighting1900V158 || self.industry_installed_fuel()
    }

    pub(crate) fn industry_installed_fuel(self) -> bool {
        self == Self::JointIndustryInstalledFuel1900V159 || self.industry_campina_pipe()
    }

    pub(crate) fn industry_campina_pipe(self) -> bool {
        self == Self::JointIndustryCampinaPipe1900V160 || self.industry_power_equipment()
    }

    pub(crate) fn industry_power_equipment(self) -> bool {
        self == Self::JointIndustryPowerEquipment1900V161 || self.industry_process_equipment()
    }

    pub(crate) fn industry_process_equipment(self) -> bool {
        self == Self::JointIndustryProcessEquipment1900V162 || self.industry_still_arrivals()
    }

    pub(crate) fn industry_still_arrivals(self) -> bool {
        self == Self::JointIndustryStillArrivals1900V163 || self.industry_retail_lamps()
    }

    pub(crate) fn industry_retail_lamps(self) -> bool {
        self == Self::JointIndustryRetailLamps1900V164
    }

    pub(crate) fn requires_process_equipment(self, recipe: &str) -> bool {
        self.industry_process_equipment() && matches!(recipe,
            "machine_works" | "railway_works" | "steelworks" | "blast_furnace" | "chemical_works" | "coke_works")
    }

    pub(crate) fn kerosene_only_checkout(self, unit: &str) -> bool {
        match unit {
            "russian_empire" => self.industry_russian_lighting(),
            "united_states_1900" => self.industry_american_lighting(),
            "german_empire" => self.industry_german_lighting(),
            "kingdom_of_romania" => self.industry_romanian_lighting(),
            "british_isles_1900" | "country_fra" | "empire_of_japan" => self.industry_lamp_imports(),
            _ => false,
        }
    }

    fn from_industrial_options(paris: bool, equipment: bool) -> Self {
        match (paris, equipment) {
            (false, false) => Self::BatchX,
            (true, false) => Self::ParisClichy1900V1,
            (false, true) => Self::EquipmentWorks1900V2,
            (true, true) => Self::ParisClichyEquipment1900V2,
        }
    }
    #[cfg(test)]
    fn matches_industrial_options(self, paris: bool, equipment: bool) -> bool {
        self.matches_revision(Self::from_industrial_options(paris, equipment))
    }
    fn matches_revision(self, selected: Self) -> bool {
        self == selected || (self == Self::Legacy && selected == Self::BatchX)
    }
    pub(crate) fn is_legacy(&self) -> bool { *self == Self::Legacy }
}

pub struct WorldBootstrap {
    industrial_revision: EconomicOpening,
    district_resources: Arc<crate::formal_macro::resources::ResourceOpening>,
    legacy_district_resources: Arc<crate::formal_macro::resources::ResourceOpening>,
    ai_calendar: Arc<ai::Calendar>,
    technology_catalog: Arc<tech::TechnologyCatalog>,
    administrative_opening: Arc<AdministrativeOpening>,
    organization_directory: Arc<OrganizationDirectory>,
    world: Arc<WorldSources>,
    population_assets: OpeningAssets,
    archived_population_worlds: BTreeMap<u32, std::sync::OnceLock<Arc<WorldSources>>>,
    populations: BTreeMap<String, u64>,
    market_opening_population: BTreeMap<String, u64>,
    historical_population: Arc<HistoricalOpening>,
    markets: Arc<MarketInputs>,
    legacy_markets: Arc<MarketInputs>,
    residents: BTreeMap<String, i64>,
    opening_people: BTreeMap<String, Arc<OpeningPerson>>,
    opening_place_names: BTreeMap<String, String>,
    opening_sites: BTreeMap<String, Vec<OpeningSite>>,
    opening_cash: i64,
    work: Arc<WorkOpening>,
    enterprise_opening: Arc<EnterpriseOpening>,
    activities: Arc<OpeningActivities>,
}

#[derive(Clone)]
pub struct WorldSources {
    pub(crate) baku_rail: bool,
    pub(crate) black_sea: bool,
    pub(crate) donbas_rail: bool,
    pub(crate) rangoon: bool,
    pub(crate) susu: bool,
    pub(crate) assam_rail: bool,
    pub(crate) historical_population: Option<Arc<HistoricalOpening>>,
    polities: BTreeMap<String, Polity>,
    places: Arc<BTreeMap<String, Place>>,
    routes: Arc<BTreeMap<String, Route>>,
    place_population_units: BTreeMap<String, String>,
    dated_place_jurisdictions: BTreeMap<String, String>,
    polity_population_bindings: BTreeMap<String, String>,
    population_name_aliases: BTreeMap<String, String>,
    district_census: BTreeMap<AdminId, String>,
    population_income: BTreeMap<String, u64>,
    people: BTreeMap<String, OpeningPerson>,
    regimental_opening_stations: BTreeMap<String, Vec<RegimentalOpeningStation>>,
}

/// The regiment's central station at the 1900 opening. Detached units can be elsewhere.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegimentalOpeningStation {
    pub regiment_id: String,
    pub name: String,
    pub name_zh: String,
    pub polity_id: String,
    pub place_id: String,
    pub source: String,
    pub source_url: String,
}

/// The opening determines stock addresses and the subscribers of industrial firms.
/// A loaded game must keep the same layout on every later market rebuild.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MarketLayout {
    Legacy,
    Commercial,
    Wave1,
}

impl MarketLayout {
    // These are persisted addresses. Future catalogue additions must not change
    // the identity of the first commercial opening.
    pub(crate) const COMMERCIAL_CENTERS: [&'static str; 3] = [
        "market:center:place:hong_kong",
        "market:center:hub:cshapes_gw_827:singapore_city",
        "market:center:hub:cshapes_gw_780:colombo",
    ];
}

pub struct InitialWorld {
    pub(crate) native_opening: Arc<Value>,
    pub(crate) economic_opening: EconomicOpening,
    market_layout: MarketLayout,
    district_resources: Arc<crate::formal_macro::resources::ResourceOpening>,
    ai_calendar: Arc<ai::Calendar>,
    technology: tech::TechnologySystem,
    technology_v2: technology_v2::HostTechnology,
    administrative_opening: Arc<AdministrativeOpening>,
    administrative_state: Arc<AdminStateTable>,
    administrative_markets: Option<BTreeMap<AdminId, Arc<MarketStatus>>>,
    administrative_market_book: Option<administration::MarketBook>,
    market_quotes: market_quotes::Archive,
    organization_directory: Arc<OrganizationDirectory>,
    organization_members: OrganizationMembers,
    regime: regime::RegimeState,
    estates: estate::EstateBook,
    diplomacy: organization_diplomacy::Diplomacy,
    finance: finance::Finance,
    historical_events: events::EventBook,
    dynamic_crises: dynamic_crises::CrisisBook,
    telegraph: telegraph::WorldTelegraph,
    character_actions: character_actions::CharacterActions,
    negotiations: negotiation::NegotiationBook,
    runtime_organizations: BTreeMap<String, organization_registration::Organization>,
    activity: OrganizationActivity,
    counters: CounterBook,
    sources: Arc<WorldSources>,
    pub(crate) player: String,
    player_origin: Arc<OpeningPerson>,
    opening_source: String,
    opening_appointment: Option<String>,
    opening_avatar_pool: Option<String>,
    avatar_office: Option<organization_registration::Organization>,
    identities: BTreeMap<String, formal_character::Identity>,
    runtime_people: BTreeMap<String, RuntimePerson>,
    clock: GameClock,
    #[cfg(test)]
    crop_day_offset: i64,
    // Runtime-only: any partial transport or daily boundary poisons time advancement and saving.
    pending_day_start: Option<GameClock>,
    // Last *fully published* daily boundary. Never inferred from tentative economic writes.
    p114_committed_day: i64,
    intraday: step::Intraday,
    pub(crate) population: Population,
    macro_economy: MacroEconomy,
    character: CharacterOutput,
    character_engine: formal_character::CharacterEngineState,
    ledger: Ledger,
    pub(crate) holdings: BTreeMap<String, BTreeMap<String, PersonalHolding>>,
    next_living_record: u64,
    settled_purchase_requests: BTreeMap<String, BTreeSet<String>>,
    work_opening: Arc<WorkOpening>,
    work: WorkState,
    wages: WageClaims,
    enterprise_opening: Arc<EnterpriseOpening>,
    enterprises: Enterprises,
    pub(crate) livelihood: Livelihood,
    pub(crate) households: Households,
    homes: BTreeMap<String, String>,
    service: ServiceRoster,
    activities: Arc<OpeningActivities>,
    player_day: PlayerDay,
    transport: Operations,
    travel: travel_live::TravelState,
    migration: migration::MigrationState,
    freight: freight::FreightBook,
    // Immutable for the life of this world; save restoration supplies it before
    // the opening and any derived spatial indices are assembled.
    military_grid_topology: GridTopology,
    land_battle: Option<WorldLandBattle>,
    pub(crate) org_registry: crate::org_core::Organizations,
    armies: army::ArmyBook,
    resource_hoards: crate::resource_layers::hoards_treasures::HoardBook,
    resource_clues: resource_intel::ResourceClues,
    navy: navy::NavyBook,
    land_battle_history: Vec<WorldLandBattle>,
    retired_land_battles: battle::LandBattleArchive,
    parcel_revision: u64,
}

#[derive(Serialize)]
pub struct ResidentAgeAvailability {
    pub population_total: u64,
    pub youngest: u16,
    pub oldest: u16,
    pub anonymous: AgeRangeCoverage,
    pub anonymous_outside_active_service: AgeRangeCoverage,
    pub named_in_age_range: u64,
    pub named_in_age_range_eligible_for_civilian_work: u64,
    pub named_in_age_range_in_active_service: u64,
    pub named_in_active_service_all_ages: u64,
    pub anonymous_in_active_service_all_ages: u64,
}

pub struct Consumption {
    pub record_id: String,
    pub effective_minute: i64,
    pub allocations: Vec<ConsumptionAllocation>,
}

impl InitialWorld {
    pub fn military_grid_topology(&self) -> GridTopology {
        self.military_grid_topology
    }

    pub fn goods_held(&self) -> impl Iterator<Item = (&str, i64, bool)> {
        self.holdings.get(&self.player).into_iter().flatten().filter_map(|(good, holding)| {
            let available = holding.available();
            (available > 0).then_some((good.as_str(), available, self.macro_economy.is_consumable(good)))
        })
    }

    pub fn player_market_unit(&self) -> Option<&str> {
        self.market_unit_for_person(&self.player).or_else(|| self.population_unit_at(&self.player().place_id))
            .or_else(||self.domestic_market()).filter(|id|self.macro_economy.markets().contains_key(*id))
    }

    pub(crate) fn named_people(&self) -> impl Iterator<Item = &str> {
        self.identities.keys().map(String::as_str).filter(|person| self.population.unit_for_person(person).is_some())
    }

    pub fn current_place(&self, person: &str) -> Option<&str> {
        self.population.unit_for_person(person)?;
        self.present_at(person, &self.person(person)?.place_id)
    }

    pub fn player_current_place(&self) -> Option<&str> { self.current_place(&self.player) }

    pub fn player_home(&self) -> &str {
        self.person_home(&self.player).unwrap_or(&self.player().place_id)
    }

    pub fn person_home(&self, person: &str) -> Option<&str> {
        self.population.unit_for_person(person)?;
        self.homes.get(person).map(String::as_str).or_else(|| self.person(person).map(|row| row.place_id.as_str()))
    }

    pub fn transport(&self) -> &TransportNetwork { self.transport.network() }

    pub fn district_plant_counts(&self) -> BTreeMap<AdminId, u32> {
        let mut districts = BTreeMap::new();
        for (plant, _) in self.industrial_plants() {
            let entry = districts.entry(plant.district_id).or_insert(0u32);
            *entry = entry.saturating_add(1);
        }
        districts
    }

    /// Same public district resolution as the registration count. A day without
    /// a settlement ledger (including a legacy save) has no observed activity.
    pub fn district_operating_plant_counts(&self) -> Option<BTreeMap<AdminId, u32>> {
        let day = self.clock.current_day();
        let batches = &self.enterprises.industry_daily_batches;
        let stops = self.stopped_plant_attributions();
        if day <= 0 || self.macro_economy.last_settlement_hour() != day * 24
            || (batches.is_empty() && !stops.values().any(|s| s.day == day)) {
            return None;
        }
        let mut districts = BTreeMap::new();
        for (plant, _) in self.industrial_plants() {
            let firm = plant.firm();
            if batches.get(&firm).is_some_and(|&count| count > 0)
                && !stops.get(&firm).is_some_and(|s| s.day == day)
                && !self.enterprises.construction.removed(&firm) {
                let count = districts.entry(plant.district_id).or_insert(0u32);
                *count = count.saturating_add(1);
            }
        }
        Some(districts)
    }

    /// Fraction of a settled shift for a mapped steelworks. Player access
    /// follows the same permission as the production-method inspection.
    pub fn visible_mill_workload(&self, firm: &str, observer: bool) -> Option<f32> {
        let day = self.clock.current_day();
        if day <= 0 || self.macro_economy.last_settlement_hour() != day * 24
            || self.enterprises.construction.removed(firm)
            || self.stopped_plant_attributions().get(firm).is_some_and(|s| s.day == day) {
            return None;
        }
        let line = self.enterprises.lines.get(firm)?;
        if line.plant.recipe != "steelworks" || line.plant.daily_capacity <= 0 { return None; }
        let done = if observer {
            *self.enterprises.industry_daily_batches.get(firm)?
        } else {
            self.production_shift(firm)?.batches
        };
        (done > 0).then(|| (done as f32 / line.plant.daily_capacity as f32).min(1.))
    }

    pub fn transport_stop_for_reservation(&self, reservation: u64) -> Option<&str> { self.transport.held(reservation) }
    pub fn occupied_transport_units(&self, segment: &str) -> u32 { self.transport.occupied_units(segment) }

    pub fn transport_service_capacity(&self, segment: &str, from: &str) -> Option<crate::transport::operations::ServiceCapacity> {
        self.transport.service_capacity(segment, from)
    }

    /// Apply a route-availability event from the world. In-progress trips retain their committed arrival.
    pub fn set_segment_access(&mut self, route: &str, open: bool, capacity: u32) -> io::Result<()> {
        self.transport.set_access(route, open, capacity)?;
        self.refresh_administrative_markets();
        Ok(())
    }

    pub fn apply_segment_availability(&mut self, route: &str, access: crate::transport::SegmentAvailability) -> io::Result<()> {
        self.transport.apply_access(route, access)?;
        self.refresh_administrative_markets();
        Ok(())
    }

    pub fn market_unit_for_person(&self, person: &str) -> Option<&str> {
        self.population_unit_at(self.current_place(person)?)
    }

    pub fn market_unit_for_population(&self, unit: &str) -> Option<&str> {
        let parent = self.population.parent_unit(unit)?;
        self.macro_economy.markets().contains_key(parent).then_some(parent)
    }

    pub fn market_unit_at(&self, place: &str) -> Option<&str> {
        self.population_unit_at(place)
    }

    pub fn population_unit_at(&self, place: &str) -> Option<&str> {
        let market = self.declared_market_unit_at(place)?;
        self.macro_economy.markets().get_key_value(market).map(|(id, _)| id.as_str())
    }

    fn declared_market_unit_at(&self, place: &str) -> Option<&str> {
        self.sources.population_unit_at(place)
            .or_else(|| self.transport.network().unit_at(place))
            .or_else(|| self.population.parent_unit(self.population.partition_at(place)?))
    }

    /// An administrative parent can record a residence when its opening has an exclusive pool.
    pub fn residence_unit_at(&self, place: &str) -> Option<&str> {
        if let Some(pool) = self.opening_avatar_pool.as_deref().filter(|_| self.will_opening_place() == place) {
            return Some(pool);
        }
        if let Some(partition) = self.population.partition_at(place) {
            return Some(partition);
        }
        if let Some(&(_, polity, pool)) = self.organization_directory.office_seats.get(place) {
            if let Some(pool) = pool.or_else(|| self.transport.network().population_at(place)) {
                if self.population.parent_unit(pool) == Some(polity) { return Some(pool); }
            }
            if let Some(parent) = self.sources.polity_population_bindings().get(polity) {
                if let Some(pool) = self.population.residence_parent(parent) { return Some(pool); }
            }
        }
        let parent = self.sources.population_unit_at(place)
            .or_else(|| self.transport.network().unit_at(place))
            .or_else(|| self.sources.opening_parent_at(place))?;
        self.population.residence_parent(parent)
    }

    fn has_committed_player_day(&self) -> bool {
        self.player_day.booking.is_some() || self.work.booking(&self.player).is_some() || self.character_action_busy(&self.player)
    }

    pub fn travel_player(&mut self, route: &str, destination: &str) -> io::Result<()> {
        self.travel_person(&self.player.clone(), route, destination)
    }

    pub fn can_move_player_home(&self) -> bool {
        self.player_current_place().is_some_and(|place| {
            place != self.player_home() && self.can_reside_at(place)
        })
    }

    pub fn move_player_home(&mut self) -> io::Result<()> {
        self.move_person_home(&self.player.clone())
    }

    pub fn move_person_home(&mut self, person: &str) -> io::Result<()> {
        let place = self.current_place(person).filter(|&place| self.person_home(person) != Some(place) && self.can_reside_at(place))
            .ok_or_else(|| invalid("当前位置无法登记迁居。"))?.to_owned();
        let unit = self.residence_unit_at(&place).ok_or_else(|| invalid("地点没有正式人口归属。"))?.to_owned();
        let previous = self.home_dominion(person).cloned();
        if self.population.unit_for_person(person) != Some(unit.as_str()) {
            self.population.move_person(person, &unit, self.clock.snapshot().total_minutes)?;
        }
        self.households.leave(person);
        self.homes.insert(person.to_owned(), place);
        if let Some(id) = previous.filter(|id| !self.domiciled_elector(id, person)) {
            self.release_departed_officers(id.as_str());
            self.leave_organization_factions(id.as_str(), person);
        }
        if person == self.player { self.travel.disable_commute(); }
        Ok(())
    }

    fn can_reside_at(&self, place: &str) -> bool {
        self.residence_unit_at(place).is_some() && !place.starts_with("area:")
            && (self.opening_avatar_pool.is_some() && self.will_opening_place() == place
                || self.organization_directory.office_seats.contains_key(place)
                || self.sources.is_residential_place(self.transport.network(), place))
    }

    pub fn household_of(&self, person: &str) -> Option<(&str, &Household)> {
        self.households.household_of(person)
    }

    pub fn household_invitation_for(&self, person: &str) -> Option<&HouseholdInvitation> {
        self.households.invitation_for(person)
    }

    /// Execute the named resident's choice to offer a shared household.
    pub fn invite_to_household(&mut self, inviter: &str, invitee: &str) -> io::Result<()> {
        let home = self.household_meeting_place(inviter, invitee)?;
        self.households.invite(inviter, invitee, &home, self.clock.snapshot().total_minutes)
    }

    /// The invited resident must accept independently of the offer.
    pub fn accept_household(&mut self, invitee: &str, inviter: &str) -> io::Result<String> {
        let home = self.household_meeting_place(inviter, invitee)?;
        self.households.accept(invitee, inviter, &home, self.clock.snapshot().total_minutes)
    }

    pub fn decline_household(&mut self, invitee: &str, inviter: &str) -> bool {
        self.households.decline(invitee, inviter)
    }

    pub fn leave_household(&mut self, person: &str) -> bool {
        self.households.leave(person)
    }

    fn household_meeting_place(&self, host: &str, guest: &str) -> io::Result<String> {
        let host_home = self.person_home(host);
        let place = self.current_place(host)
            .filter(|&place| Some(place) == host_home && self.current_place(guest) == Some(place))
            .ok_or_else(|| invalid("共同生活的申请需要双方到场。"))?;
        if self.person_age_years(host)? < 18 || self.person_age_years(guest)? < 18 {
            return Err(invalid("共同生活协议需要成年当事人。"));
        }
        Ok(place.to_owned())
    }

    pub fn jobs(&self) -> impl Iterator<Item = (&Job, usize)> {
        self.work.local_jobs(&self.work_opening, &self.player, self.player_current_place(), self.clock.current_day())
            .filter(|job| self.can_access_player_job(&job.id))
            .map(|job| (job, if self.can_take_organization_job(&self.player, job) { self.work.vacancies(job) } else { 0 }))
    }

    fn player_written_job(&self) -> Option<&str> {
        if !self.player_day.written_job_notice { return None; }
        let job = self.activities.written_job_notices.get(&self.player().opening_source_id)?;
        self.work_opening.jobs(&self.player, Some(&self.player().place_id), 0)
            .any(|row| row.id == *job).then_some(job.as_str())
    }

    fn can_access_player_job(&self, job: &str) -> bool {
        self.player_written_job() != Some(job) || self.can_read_opening_language()
            || self.work.has_referral(&self.player, job)
            || self.player_day.last_read_notice.is_some()
    }

    pub fn player_knows_job_by_referral(&self, job: &str) -> bool { self.work.has_referral(&self.player, job) }

    fn player_knows_job_orally(&self, job: &str) -> bool {
        self.player_knows_job_by_referral(job)
            || (self.player_day.last_read_notice.is_some() && self.player_written_job() == Some(job))
    }

    pub fn oral_work_offer(&self) -> Option<(&Job, usize)> {
        if self.work.has_contract(&self.player) || !self.eligible_for_civil_work(&self.player) { return None; }
        self.jobs().filter(|(job, _)| self.player_knows_job_orally(&job.id))
            .max_by_key(|(job, openings)| (*openings > 0, self.player_knows_job_by_referral(&job.id), job.wage_per_hour))
    }

    pub fn oral_work_employment(&self) -> Option<(&Job, bool)> {
        let (job, booked, _) = self.employment()?;
        self.player_knows_job_orally(&job.id).then_some((job, booked))
    }

    pub fn employment(&self) -> Option<(&Job, bool, &str)> {
        let job = self.work.contract(&self.work_opening, &self.player)?;
        Some((job, self.work.contract_booking(&self.player).is_some(), self.work_opening.organization(&job.employer)?))
    }

    pub fn player_service(&self) -> Option<&ServiceTarget> { self.service.named_target(&self.player) }

    /// Fixture enlistment; live orders are resolved by the military service module.
    #[cfg(test)]
    pub(crate) fn enlist_named_service(
        &mut self, person: &str, target: ServiceTarget, volunteered: bool,
    ) -> io::Result<()> {
        if !known_service_target(&target) || !self.eligible_for_civil_work(person)
            || self.person_age_years(person)? < 18 || self.current_place(person).is_none()
            || (person == self.player && self.has_committed_player_day())
        {
            return Err(invalid("person or target is unavailable for formal service"));
        }
        self.service.enlist_named(&self.population, person, target, volunteered, true)?;
        self.work.remove_actor(person);
        self.release_ended_employment_offices(person);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn discharge_named_service(&mut self, person: &str) -> io::Result<()> {
        self.service.release_named(person).map(|_| ()).ok_or_else(|| invalid("person has no formal service assignment"))
    }

    fn eligible_for_civil_work(&self, person: &str) -> bool {
        self.service.named_target(person).is_none() && self.character.work_eligible.contains(person)
    }

    pub fn completed_firm_work(&self, firm: &str, day: i64) -> io::Result<Vec<CompletedFirmWork<'_>>> {
        if self.work_opening.organization(firm).is_none() || !(1..=self.clock.current_day()).contains(&day) {
            return Err(invalid("completed company work requires a known firm and completed day"));
        }
        Ok(self.wages.completed_firm_work(firm, day))
    }

    pub fn apply_for_work(&mut self, job: &str) -> io::Result<()> {
        self.apply_for_work_as(&self.player.clone(), job)
    }

    // WorkState counts delivery as knowledge even when the player cannot read the terms.
    // Only a local coordinator offering this very vacancy can explain it in person.
    fn unread_notice_referrer(&self, place: &str) -> Option<&str> {
        let job = self.player_written_job()?;
        if self.player().place_id != place || self.can_access_player_job(job) { return None; }
        self.organizations().find(|org| org.place == place
            && self.available_job_referral(&org.id).as_deref() == Some(job))
            .map(|org| org.id.as_str())
    }

    pub fn can_consult_player_work(&self) -> bool {
        self.eligible_for_civil_work(&self.player) && self.person_age_years(&self.player).is_ok_and(|age| age >= 18)
            && !self.work.has_contract(&self.player) && self.player_current_place().is_some_and(|place| {
                self.work.has_unseen_entry_jobs(&self.work_opening, &self.player, place, self.clock.current_day())
                    || self.unread_notice_referrer(place).is_some()
            })
    }

    /// An adult can discover existing entry-level jobs by visiting the employer's town.
    pub fn consult_local_work(&mut self, person: &str) -> io::Result<()> {
        if !self.eligible_for_civil_work(person) || self.person_age_years(person)? < 18 {
            return Err(invalid("当前人物无法咨询当地入门岗位。"));
        }
        let place = self.current_place(person).ok_or_else(|| invalid("人物不在当地。"))?.to_owned();
        if person == self.player {
            if let Some(office) = self.unread_notice_referrer(&place).map(str::to_owned) {
                self.request_job_referral(&office)?;
            }
        }
        self.work.consult_local_notices(&self.work_opening, person, &place);
        Ok(())
    }

    pub fn apply_for_work_as(&mut self, person: &str, job: &str) -> io::Result<()> {
        if !self.eligible_for_civil_work(person) { return Err(invalid("当前健康或服役状态不允许民间就业。")); }
        if !self.work_opening.job(job).is_some_and(|job| self.can_take_organization_job(person, job)) {
            return Err(invalid("这份工作当前没有可承办的业务。"));
        }
        if person == self.player && !self.can_access_player_job(job) {
            return Err(invalid("人物还未能读懂或听取这份招聘公告。"));
        }
        let place = self.current_place(person).map(str::to_owned);
        self.work.apply(&self.work_opening, person, job, place.as_deref(), self.clock.current_day())
    }

    pub fn can_book_work(&self) -> bool {
        !self.player_work_interrupted() && !self.character_action_busy(&self.player) && self.eligible_for_civil_work(&self.player) && !self.on_regime_strike(&self.player) && self.player_day.booking.is_none()
            && self.work.contract(&self.work_opening, &self.player).is_some_and(|job| self.can_take_organization_job(&self.player, job))
            && self.work.can_book(&self.work_opening, &self.player, self.player_current_place(), self.clock)
    }

    pub fn book_work(&mut self) -> io::Result<()> {
        self.book_work_as(&self.player.clone())
    }

    pub fn book_work_as(&mut self, person: &str) -> io::Result<()> {
        if person == self.player && self.player_work_interrupted() { return Err(invalid("当地战事阻断开工。")); }
        if self.character_action_busy(person) { return Err(invalid("人物正在进行主动行动。")); }
        if self.on_regime_strike(person) { return Err(invalid("人物正在罢工，不能登记新班次。")); }
        if !self.work.contract(&self.work_opening, person).is_some_and(|job| self.can_take_organization_job(person, job)) {
            return Err(invalid("当前没有可登记的经营班次。"));
        }
        if !self.eligible_for_civil_work(person) { return Err(invalid("当前健康或服役状态不允许民间就业。")); }
        if person == self.player && self.player_day.booking.is_some() { return Err(invalid("今日已有个人安排。")); }
        let place = self.current_place(person).map(str::to_owned);
        self.work.book(&self.work_opening, person, place.as_deref(), self.clock)
    }

    pub fn leave_employment(&mut self) -> io::Result<()> {
        self.work.release(&self.player)?;
        self.release_ended_employment_offices(&self.player.clone());
        self.travel.disable_commute();
        Ok(())
    }

    pub fn player_birth_year(&self) -> u16 {
        self.character.development.as_ref().map_or(self.player().birth_year, |player| player.birth_year())
    }

    pub fn player_alive(&self) -> bool { self.population.unit_for_person(&self.player).is_some() }

    pub fn can_read_opening_language(&self) -> bool {
        self.opening_language().is_some_and(|language| self.can_read_language(language))
    }

    pub fn can_read_language(&self, language: Language) -> bool {
        self.character.system.can_read(&self.player, language)
    }

    /// Actual literacy stays with the character, independent of the interface locale.
    pub fn can_read_translated_records(&self) -> bool {
        self.player_literacy().is_some_and(|l| l.readable_languages().next().is_some())
    }

    pub fn player_literacy(&self) -> Option<&wwo_character_core::Literacy> {
        self.character.system.literacy(&self.player).ok()
    }

    pub fn can_read_polity_record(&self, id: &str) -> bool {
        self.sources.polities().contains_key(id) || self.activities.openings.contains_key(id)
            || self.macro_economy.markets().contains_key(id)
    }

    pub fn can_read_place_record(&self, id: &str) -> bool {
        self.sources.places.contains_key(id)
            || self.transport.network().node(id).is_some() || self.population_unit_at(id).is_some()
    }

    pub fn regimental_opening_stations(&self, place_id: &str) -> &[RegimentalOpeningStation] {
        if !self.can_read_place_record(place_id) {
            return &[];
        }
        self.sources.regimental_opening_stations.get(place_id).map_or(&[], Vec::as_slice)
    }

    pub fn opening_language(&self) -> Option<Language> {
        self.character.system.language(&self.player)
    }

    /// Study language is independent of current proficiency. In particular, an
    /// older valid slot can have a null language while its home has a course.
    pub(crate) fn lesson_language(&self) -> Option<Language> {
        self.written_course_language(&self.player)
    }

    fn written_course_language(&self, person:&str)->Option<Language> {
        self.character.system.language(person).or_else(|| {
            let origin = self.person(person)?;
            self.activities.openings.get(&origin.opening_source_id).copied()
                .or_else(|| self.sources.dated_place_jurisdiction(&origin.place_id)
                    .and_then(|id| self.activities.openings.get(id).copied()))
                .or_else(|| self.sources.place_polity(&origin.place_id)
                    .and_then(|p| self.activities.openings.get(&p.id).copied()))
        })
    }

    pub fn scheduled_activity(&self) -> Option<PersonalActivity> {
        self.player_day.booking.map(|booking| booking.kind)
    }

    pub fn last_read_notice(&self) -> Option<i64> { self.player_day.last_read_notice }

    pub fn schedule_personal_activity(&mut self, kind: PersonalActivity) -> io::Result<()> {
        self.check_leisure()?;
        let minute = self.clock.snapshot().total_minutes;
        if !self.can_schedule_personal_activity(kind) {
            return Err(invalid("当前无法安排这项活动。"));
        }
        self.player_day.booking = Some(ActivityBooking { kind, minute });
        Ok(())
    }

    pub fn can_schedule_personal_activity(&self, kind: PersonalActivity) -> bool {
        if self.passenger_in_transit() || self.character_action_busy(&self.player) { return false; }
        self.player_alive() && self.player_day.booking.is_none()
            && self.work.booking(&self.player).is_none()
            && self.service.named_target(&self.player).is_none()
            && self.activity_available(kind, self.clock.snapshot().total_minutes)
    }

    pub fn lesson_notice(&self) -> String {
        let start = self.activities.lesson_start_hour;
        let end = start + self.activities.lesson_hours;
        format!("本地识字课堂每日 {start:02}:00 至 {end:02}:00。")
    }

    fn activity_available(&self, kind: PersonalActivity, minute: i64) -> bool {
        let today = minute.rem_euclid(MINUTES_PER_DAY);
        match kind {
            PersonalActivity::Lesson | PersonalActivity::ReadNotice => {
                let Some(language) = self.lesson_language() else { return false; };
                let reachable = self.player_current_place() == Some(self.player().place_id.as_str())
                    && today <= self.activities.lesson_start_hour * MINUTES_PER_HOUR;
                reachable && !self.can_read_language(language)
                    && (kind != PersonalActivity::ReadNotice || self.player_day.last_read_notice.is_none())
            }
            PersonalActivity::Rest => self.player_current_place().is_some() && today <= 16 * MINUTES_PER_HOUR,
        }
    }

    pub fn sources(&self) -> &WorldSources {
        &self.sources
    }

    pub fn opening_source(&self) -> &str { &self.opening_source }

    pub fn appointed_government(&self) -> Option<&str> {
        self.regime_office_for(&self.player)
    }

    pub fn domestic_market(&self) -> Option<&str> {
        self.sources.polity_population_bindings.get(self.opening_source()).map(String::as_str)
    }

    pub fn player(&self) -> &OpeningPerson {
        &self.player_origin
    }

    pub fn clock(&self) -> GameClock {
        self.clock
    }

    pub(crate) fn ensure_no_incomplete_day(&self) -> io::Result<()> {
        if self.pending_day_start.is_some() {
            if let Some(report) = &self.intraday.failure {
                return Err(io::Error::other(report.clone()));
            }
            return Err(invalid("本次结算未完成，当前状态不可继续推进或保存；请重新载入上一次有效存档。"));
        }
        Ok(())
    }

    pub(super) fn verify_p114_day(&self) -> io::Result<()> {
        let day = self.clock.current_day();
        if self.p114_committed_day != day
            || day.checked_mul(MINUTES_PER_DAY / MINUTES_PER_HOUR) != Some(self.macro_economy.last_settlement_hour())
        {
            return Err(invalid("人口日结完成标记、市场结算日和游戏日期不一致；请载入上一次完整存档。"));
        }
        Ok(())
    }

    pub(crate) fn ensure_native_save_ready(&self) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.verify_p114_day()?;
        self.macro_economy.validate_opening_retail_state(&self.ledger, self.clock.snapshot().total_minutes)?;
        // Explicit save only; never scan wallets/banks or the reservation union on every tick.
        self.check_opening_institution_cash()?;
        self.preflight_p114_migrations(true)?;
        self.validate_travel()?;
        if self.military_grid_topology() == GridTopology::EdgeV2 {
            // Do not replace a working slot with mixed-topology military state.
            self.validate_military_grid_topology()?;
        }
        let credit = &self.finance.private_credit;
        // Legacy worlds without private banking have no credit settlement day.
        if credit.settled_day != self.clock.current_day()
            && !(credit.settled_day == 0 && credit.banks.is_empty() && credit.loans.is_empty() && credit.flows.is_empty()) {
            return Err(invalid("当日信贷尚未结算完成，不能覆盖存档；请重新载入上一次有效存档。"));
        }
        Ok(())
    }

    pub fn macro_economy(&self) -> &MacroEconomy {
        &self.macro_economy
    }

    pub fn character(&self) -> &wwo_character_core::PersonView {
        &self.character.profile
    }

    pub fn character_engine(&self) -> &formal_character::CharacterEngineState {
        &self.character_engine
    }

    /// Native notices retain their original text. Only the reader converts
    /// the amount, including notices that predate local currency display.
    pub fn character_notice_text(&self, notice: &formal_character::TraitNotice) -> String {
        let message = notice.message.as_str();
        if let Some((amount, tail)) = message.strip_prefix("实账 ").and_then(|s| s.split_once(" 生丁撬动 ")) {
            if let Ok(value) = amount.parse::<i64>() {
                return format!("实账 {} 撬动 {tail}", self.local_currency().amount(value));
            }
        }
        if let Some(value) = message.strip_prefix("股权实账分红 +").and_then(|s| s.strip_suffix(" 生丁"))
            .and_then(|s| s.parse::<i64>().ok())
        {
            return format!("股权实账分红 {}", self.local_currency().signed(value));
        }
        message.to_owned()
    }

    fn org_leader_meta(&self, org_id: &str) -> Option<(String, &'static str, usize, Option<String>)> {
        let org = self.organization(org_id)?;
        let polity = self
            .place_polity_id(&org.place)
            .unwrap_or_else(|| self.opening_source.as_str())
            .to_owned();
        let kind_key = match org.kind {
            organization_registration::OrganizationKind::Enterprise => "enterprise",
            organization_registration::OrganizationKind::Conglomerate
            | organization_registration::OrganizationKind::Syndicate => "chamber",
            organization_registration::OrganizationKind::LaborUnion => "union",
            organization_registration::OrganizationKind::Government => "government",
            organization_registration::OrganizationKind::PoliticalParty
            | organization_registration::OrganizationKind::ParliamentaryFaction => "party",
            _ => "civic",
        };
        let ideology_idx = self
            .organization_policy_bps(org_id)
            .and_then(|bps| bps.into_iter().enumerate().max_by_key(|(_, v)| *v).map(|(i, _)| i))
            .unwrap_or(0);
        let key = market_party::OrgId::new(org_id).ok()?;
        let bound = match self.org_registry.office_holder(&key) {
            Some(crate::org_core::Principal::Person(person)) => Some(person),
            Some(_) => None,
            None if self.org_registry.office_override(&key) => None,
            None => self.civic_leader(org_id)
                .or_else(|| self.government_cabinet(org_id).and_then(|c| c.leader.as_deref()))
                .or_else(|| org.principal()).map(str::to_owned),
        }.filter(|p| self.population.unit_for_person(p).is_some());
        Some((polity, kind_key, ideology_idx, bound))
    }

    fn org_ledger_account(&self, org_id: &str) -> Option<(String, i64)> {
        let key = market_party::OrgId::new(org_id).ok()?;
        let account = self.org_registry.live(&key).ok()?.account_balance(&self.ledger).ok()?;
        Some((account.account_id.to_owned(), account.available))
    }

    fn org_district_and_pool(&self, org_id: &str) -> (Option<AdminId>, Option<String>) {
        let Some(org) = self.organization(org_id) else {
            return (None, None);
        };
        let admin_id = self
            .character_location_at(&org.place)
            .admin_id
            .or_else(|| self.administrative_opening.station_district(self.transport(), &org.place));
        let live_pool = |unit: &str| self.population.resident_pool(unit).is_some_and(|n| n > 0);
        let pool = admin_id
            .and_then(|id| self.sources.district_census.get(&id).map(String::as_str))
            .filter(|u| live_pool(u))
            .or_else(|| self.residence_unit_at(&org.place).filter(|u| live_pool(u)))
            .or_else(|| {
                let id = admin_id?;
                let book = self.administrative_market_book.as_ref()?;
                book.pool_markets.iter().find_map(|(pool, center)| {
                    let residents = self.population.resident_pool(pool).filter(|&n| n > 0)?;
                    let portions = book.district_resident_portions(
                        pool, center, residents, self.population.named_in_pool(pool),
                    );
                    portions.contains_key(&id).then_some(pool.as_str())
                })
            })
            .or_else(|| live_pool(&org.unit).then_some(org.unit.as_str()))
            .map(str::to_owned);
        (admin_id, pool)
    }

    fn adjust_district_unrest(&mut self, district: AdminId, delta_bp: i32) {
        if delta_bp == 0 {
            return;
        }
        let Some(region_id) = self.administrative_opening.region_id(district).map(str::to_owned) else {
            return;
        };
        let Some(mut state) = self.administrative_state.get(district).cloned() else {
            return;
        };
        let next = (i32::from(state.unrest_bp) + delta_bp).clamp(0, 10_000) as u16;
        if next == state.unrest_bp {
            return;
        }
        state.unrest_bp = next;
        let record = crate::administrative::AdminStateRecord {
            admin_id: district,
            region_id,
            state,
        };
        if let Ok(merged) = self.administrative_opening.merge(&self.administrative_state, vec![record]) {
            self.administrative_state = Arc::new(merged);
            self.administrative_markets = None;
        }
    }

    pub fn contact_organization_leader(&mut self, org_id: &str) -> io::Result<formal_character::ActiveLeader> {
        self.ensure_no_incomplete_day()?;
        if self.organization_directory_access(org_id) < 50 {
            return Err(invalid("当前无权查阅本组织负责人"));
        }
        let (polity, kind, ideology, bound) = self.org_leader_meta(org_id)
            .ok_or_else(|| invalid("组织尚未登记"))?;
        let person = bound.ok_or_else(|| invalid("该机构没有在任具名负责人，可直接与组织或派系交涉"))?;
        if !self.player_alive() || person == self.player {
            return Err(invalid("不能与本人或已故人物交涉"));
        }
        if let Some(existing) = self.character_engine.pool.active.get(org_id)
            .filter(|leader| leader.alive && leader.bound_person_id.as_deref() == Some(&person))
        {
            return Ok(existing.clone());
        }
        let name = self.person_profile(&person).map_err(io::Error::other)?.name;
        let profile = formal_character::OrgTagProfile::for_org(&polity, kind, ideology);
        let id = market_party::OrgId::new(org_id)?;
        let control = self.org_registry.office_control(&id);
        let row = self.org_registry.live(&id)?;
        let discontent = row.factions()[row.ruling_faction()].discontent.get();
        let pool = &mut self.character_engine.pool;
        let generation = pool.generations.entry(org_id.to_owned()).or_default();
        *generation = generation.saturating_add(1);
        // A contact is a view of a living officeholder. No independent term,
        // hidden persona or alternate identity is drawn on inspection.
        let contact = formal_character::ActiveLeader {
            id: person.clone(), name, title: "在任负责人".into(), org_id: org_id.into(),
            generation: *generation, tags: profile.merged(), hidden_tags: Vec::new(),
            bound_person_id: Some(person), alive: true, friction_bp: u16::from(discontent) * 100,
            mobilization_bp: u16::from(control) * 100, tenure_days: 0, max_tenure_days: u16::MAX,
            last_lever_day: 0,
        };
        pool.active.insert(org_id.to_owned(), contact.clone());
        Ok(contact)
    }

    pub fn apply_player_lever_inspect(&mut self, org_id: &str) -> io::Result<String> {
        let leader = self.contact_organization_leader(org_id)?;
        let day = self.clock.current_day().max(0) as u32;
        formal_character::growth::record_fulcrum_inspection(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        let report = self
            .character_engine
            .evaluate_fulcrum(&self.player, org_id, day)
            .ok_or_else(|| invalid("尚未接触该组织头目"))?;
        if report.exact_revealed {
            Ok(format!(
                "已看穿 {} 底牌：物质{} 权力{} 理念{} 把柄{}，门槛 {}%",
                leader.name,
                report.preference.material,
                report.preference.power,
                report.preference.ideology,
                report.preference.leverage,
                report.effective_threshold_pct
            ))
        } else {
            Ok(format!(
                "已评估 {}：主导倾向「{}」，门槛 {}%",
                leader.name, report.dominant_channel, report.effective_threshold_pct
            ))
        }
    }

    pub fn evaluate_organization_fulcrum(&self, org_id: &str) -> Option<formal_character::FulcrumReport> {
        let contact = self.character_engine.pool.active.get(org_id)?;
        if self.organization_directory_access(org_id) < 50 { return None; }
        let officer = contact.bound_person_id.as_deref()?;
        if !contact.alive || officer == self.player
            || self.org_leader_meta(org_id)?.3.as_deref() != Some(officer) { return None; }
        let day = self.clock.current_day().max(0) as u32;
        self.character_engine.evaluate_fulcrum(&self.player, org_id, day)
    }

    fn begin_personal_lever(&mut self, org_id: &str) -> io::Result<u32> {
        let contact = self.contact_organization_leader(org_id)?;
        let officer = contact.bound_person_id.as_deref().ok_or_else(|| invalid("缺少真实交涉对象"))?;
        let day = self.clock.current_day().max(0) as u32;
        self.character_engine.begin_lever_cooldown(&self.player, org_id, officer, day)
            .map_err(|left| invalid(format!("与该负责人交涉冷却中，剩余 {left} 天")))?;
        Ok(day)
    }

    pub fn apply_player_lever_amplify(&mut self, org_id: &str) -> io::Result<String> {
        let day = self.begin_personal_lever(org_id)?;
        let plan = self
            .character_engine
            .compute_amplifier(&self.player, org_id, day)
            .ok_or_else(|| invalid("尚未接触该组织头目"))?;
        let (district, pool) = self.org_district_and_pool(org_id);
        let leader = self
            .character_engine
            .pool
            .active
            .get_mut(org_id)
            .ok_or_else(|| invalid("尚未接触该组织头目"))?;
        leader.mobilization_bp = leader
            .mobilization_bp
            .saturating_add(plan.mobilization_delta_bp)
            .min(10_000);
        leader.friction_bp = leader
            .friction_bp
            .saturating_add(plan.friction_delta_bp)
            .min(10_000);
        let leader_name = leader.name.clone();
        if let Some(pool) = pool.as_deref() {
            self.population.nudge_ethos_axis(
                pool,
                crate::formal_population::ethos::SocialTraitAxis::CivicMobilization,
                plan.ethos_mobilization_bp as i16,
            );
            if plan.ethos_organization_bp > 0 {
                self.population.nudge_ethos_axis(
                    pool,
                    crate::formal_population::ethos::SocialTraitAxis::CivicOrganization,
                    plan.ethos_organization_bp as i16,
                );
            }
        }
        if let Some(district) = district {
            self.adjust_district_unrest(district, i32::from(plan.unrest_delta_bp));
        }
        if plan.exposure_delta >= 260 {
            formal_character::growth::record_high_exposure(
                &mut self.character_engine.player_tags,
                &mut self.character_engine.counters,
                &mut self.character_engine.notices,
                day,
            );
        }
        if plan.used_golden_surge {
            self.character_engine.golden_cooldown_until_day = day.saturating_add(5);
        }
        formal_character::growth::record_amplify_use(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        let surge = if plan.used_golden_surge { "（金手指强推）" } else { "" };
        Ok(format!(
            "已放大 {} 的动员推进{surge}（动员 +{:.1}%，摩擦 +{:.1}%，动荡 +{:.1}%，暴露 +{}）",
            leader_name,
            f32::from(plan.mobilization_delta_bp) / 100.,
            f32::from(plan.friction_delta_bp) / 100.,
            f32::from(plan.unrest_delta_bp) / 100.,
            plan.exposure_delta
        ))
    }

    pub fn apply_player_lever_reduce(&mut self, org_id: &str) -> io::Result<String> {
        let day = self.begin_personal_lever(org_id)?;
        let plan = self
            .character_engine
            .compute_reducer(org_id, day)
            .ok_or_else(|| invalid("尚未接触该组织头目"))?;
        let (district, pool) = self.org_district_and_pool(org_id);
        let leader = self
            .character_engine
            .pool
            .active
            .get_mut(org_id)
            .ok_or_else(|| invalid("尚未接触该组织头目"))?;
        leader.friction_bp = leader.friction_bp.saturating_sub(plan.friction_reduction_bp);
        let leader_name = leader.name.clone();
        if let Some(pool) = pool.as_deref() {
            self.population.relax_ethos_axis(
                pool,
                crate::formal_population::ethos::SocialTraitAxis::CivicMobilization,
                plan.ethos_relax_mobilization_bp,
            );
            self.population.nudge_ethos_axis(
                pool,
                crate::formal_population::ethos::SocialTraitAxis::PrecautionarySaving,
                plan.ethos_saving_bp as i16,
            );
        }
        if let Some(district) = district {
            self.adjust_district_unrest(district, -i32::from(plan.unrest_reduce_bp));
        }
        if plan.used_golden_surge {
            self.character_engine.golden_cooldown_until_day = day.saturating_add(5);
        }
        formal_character::growth::record_reduce_use(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        let surge = if plan.used_golden_surge { "（金手指强压）" } else { "" };
        Ok(format!(
            "已压制 {} 的内部震荡{surge}（摩擦 -{:.1}%，动荡 -{:.1}%，压险 {}）",
            leader_name,
            f32::from(plan.friction_reduction_bp) / 100.,
            f32::from(plan.unrest_reduce_bp) / 100.,
            plan.exposure_reduction
        ))
    }

    pub fn apply_player_lever_cash_bribe(&mut self, org_id: &str) -> io::Result<String> {
        const BRIBE_AMOUNT: i64 = 40;
        self.contact_organization_leader(org_id)?;
        let (from, player_avail) = {
            let bal = self
                .ledger
                .default_account(&self.player)
                .ok_or_else(|| invalid("缺少个人账户"))?;
            (bal.account_id.to_owned(), bal.available)
        };
        if player_avail < BRIBE_AMOUNT {
            return Err(invalid(format!("现金不足 {}，无法实账撬动", self.local_currency().amount(BRIBE_AMOUNT))));
        }
        let (to, _) = self
            .org_ledger_account(org_id)
            .ok_or_else(|| invalid("该组织暂无可接收转账的登记账户"))?;
        if from == to {
            return Err(invalid("不能向本人账户执行物质撬动"));
        }
        let minute = self.clock.snapshot().total_minutes;
        let day = self.clock.current_day().max(0) as u32;
        let tx_id = format!("char_lever_cash:{org_id}:{minute}:{}", self.character_engine.counters.lever_uses);
        self.ledger.transfer(&tx_id, &from, &to, BRIBE_AMOUNT, minute, "service_fee", org_id)?;

        let all_tags = self.character_engine.pool.active[org_id].all_tags();
        let pref = formal_character::traits::aggregate_preferences(&all_tags);
        let mob_gain = (400_i32 * i32::from(pref.material) / 100).clamp(180, 950) as u16;
        let fric_cut = (350_i32 * i32::from(pref.material) / 100).clamp(150, 750) as u16;
        let leader = self.character_engine.pool.active.get_mut(org_id).unwrap();
        leader.mobilization_bp = leader.mobilization_bp.saturating_add(mob_gain).min(10_000);
        leader.friction_bp = leader.friction_bp.saturating_sub(fric_cut);
        let leader_name = leader.name.clone();
        self.character_engine.cash_bribed_orgs.insert(org_id.to_owned());
        formal_character::growth::record_lever_use(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        formal_character::growth::push_short_notice(
            &mut self.character_engine.notices,
            day,
            format!("实账 {BRIBE_AMOUNT} 生丁撬动 {leader_name}（门槛 -12%）"),
        );
        Ok(format!(
            "已向 {} 关联账户实账划转 {}（动员 +{:.1}%，摩擦 -{:.1}%）",
            leader_name,
            self.local_currency().amount(BRIBE_AMOUNT),
            f32::from(mob_gain) / 100.,
            f32::from(fric_cut) / 100.
        ))
    }

    pub fn apply_player_starter_referral(&mut self, org_id: &str) -> io::Result<String> {
        if self.character_engine.starter_referral_uses == 0 {
            return Err(invalid("当前没有可用的介绍信"));
        }
        let contact = self.contact_organization_leader(org_id)?;
        let officer = contact.bound_person_id.as_deref().ok_or_else(|| invalid("缺少真实交涉对象"))?;
        self.character_engine.record_starter_encounter(&self.player, org_id, officer);
        let day = self.clock.current_day().max(0) as u32;
        self.character_engine.starter_referral_uses -= 1;
        self.character_engine.referral_orgs.insert(org_id.to_owned());
        let leader = self.character_engine.pool.active.get_mut(org_id).unwrap();
        leader.friction_bp = leader.friction_bp.saturating_sub(400);
        let leader_name = leader.name.clone();
        formal_character::growth::record_lever_use(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        formal_character::growth::push_short_notice(
            &mut self.character_engine.notices,
            day,
            format!("向 {leader_name} 递交介绍信（门槛 -20%）"),
        );
        Ok(format!("已向 {leader_name} 递交介绍信，当前门槛降低 20%"))
    }

    pub fn apply_player_starter_leverage(&mut self, org_id: &str) -> io::Result<String> {
        if self.character_engine.starter != Some(formal_character::StarterItem::Leverage)
            || self.character_engine.starter_leverage_used
        {
            return Err(invalid("当前没有可用的起手把柄"));
        }
        let contact = self.contact_organization_leader(org_id)?;
        let officer = contact.bound_person_id.as_deref().ok_or_else(|| invalid("缺少真实交涉对象"))?;
        self.character_engine.record_starter_encounter(&self.player, org_id, officer);
        let day = self.clock.current_day().max(0) as u32;
        self.character_engine.starter_leverage_used = true;
        self.character_engine.leveraged_orgs.insert(org_id.to_owned());
        let all_tags = self.character_engine.pool.active[org_id].all_tags();
        let pref = formal_character::traits::aggregate_preferences(&all_tags);
        let mob_gain = (800_i32 * i32::from(pref.leverage) / 100).clamp(400, 1500) as u16;
        let leader = self.character_engine.pool.active.get_mut(org_id).unwrap();
        leader.mobilization_bp = leader.mobilization_bp.saturating_add(mob_gain).min(10_000);
        leader.friction_bp = leader.friction_bp.saturating_add(650).min(10_000);
        let leader_name = leader.name.clone();
        formal_character::growth::record_high_exposure(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        formal_character::growth::record_lever_use(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        formal_character::growth::push_short_notice(
            &mut self.character_engine.notices,
            day,
            format!("亮出把柄强撬 {leader_name}（门槛 -25%，风险上升）"),
        );
        Ok(format!(
            "已强撬 {leader_name}（把柄轴动员 +{:.1}%，摩擦 +6.5%，暴露计数 +1）",
            f32::from(mob_gain) / 100.
        ))
    }

    pub fn apply_player_cross_org_broker(&mut self, org_id: &str) -> io::Result<String> {
        if self.character_engine.golden_finger != Some(formal_character::GoldenFinger::CrossOrgBroker) {
            return Err(invalid("需要「跨组织撮合」金手指"));
        }
        let day = self.clock.current_day().max(0) as u32;
        if day < self.character_engine.golden_cooldown_until_day {
            let left = self.character_engine.golden_cooldown_until_day - day;
            return Err(invalid(format!("跨组织撮合冷却中，剩余 {left} 天")));
        }
        self.contact_organization_leader(org_id)?;
        let Some(first) = self.character_engine.bridge_source_org.clone() else {
            self.character_engine.bridge_source_org = Some(org_id.to_owned());
            let name = self.character_engine.pool.active[org_id].name.clone();
            return Ok(format!("已选定撮合起点：{name}，请接触另一组织后再点一次撮合"));
        };
        if first == org_id {
            self.character_engine.bridge_source_org = None;
            return Ok("已取消撮合起点".into());
        }
        if self.evaluate_organization_fulcrum(&first).is_none() {
            self.character_engine.bridge_source_org = Some(org_id.to_owned());
            let name = self.character_engine.pool.active[org_id].name.clone();
            return Ok(format!("原起点已失效，已改选 {name} 为撮合起点"));
        }
        let shared_a = formal_character::traits::compute_resonance(
            &self.character_engine.player_tags,
            &self.character_engine.pool.active[&first].all_tags(),
        )
        .shared_tags
        .len();
        let shared_b = formal_character::traits::compute_resonance(
            &self.character_engine.player_tags,
            &self.character_engine.pool.active[org_id].all_tags(),
        )
        .shared_tags
        .len();
        if shared_a == 0 && shared_b == 0 {
            return Err(invalid("至少须与其中一个目标存在共享标签方可作为桥梁"));
        }
        let (name_a, name_b) = {
            let a = self.character_engine.pool.active.get_mut(&first).unwrap();
            a.friction_bp = a.friction_bp.saturating_sub(500);
            a.mobilization_bp = a.mobilization_bp.saturating_add(300).min(10_000);
            let na = a.name.clone();
            let b = self.character_engine.pool.active.get_mut(org_id).unwrap();
            b.friction_bp = b.friction_bp.saturating_sub(500);
            b.mobilization_bp = b.mobilization_bp.saturating_add(300).min(10_000);
            let nb = b.name.clone();
            (na, nb)
        };
        self.character_engine.bridge_source_org = None;
        self.character_engine.golden_cooldown_until_day = day.saturating_add(7);
        self.character_engine
            .brokered_pairs
            .retain(|(a, b, until)| *until > day && !((a == &first && b == org_id) || (a == org_id && b == &first)));
        if self.character_engine.brokered_pairs.len() >= 6 {
            self.character_engine.brokered_pairs.remove(0);
        }
        self.character_engine
            .brokered_pairs
            .push((first, org_id.to_owned(), day.saturating_add(30)));
        formal_character::growth::record_lever_use(
            &mut self.character_engine.player_tags,
            &mut self.character_engine.counters,
            &mut self.character_engine.notices,
            day,
        );
        formal_character::growth::push_short_notice(
            &mut self.character_engine.notices,
            day,
            format!("撮合 {name_a} ↔ {name_b} 合作（30 日）"),
        );
        Ok(format!("已撮合 {name_a} 与 {name_b} 达成 30 日合作，双方摩擦 -5.0%"))
    }

    pub(in crate::formal_bootstrap) fn on_person_death_update_leaders(&mut self, person: &str) {
        self.character_engine.pool.active.retain(|_, leader| leader.bound_person_id.as_deref() != Some(person));
    }

    pub(super) fn refresh_organization_contacts(&mut self) {
        let original = self.will_succession_history().is_empty();
        if !original { self.character_engine.relinquish_starter_contacts(); }
        let day = self.clock.current_day().max(0) as u32;
        self.character_engine.prune_lever_cooldowns(&self.player, day);
        let expired: Vec<_> = self.character_engine.pool.active.iter().filter_map(|(org, contact)| {
            let serving = self.org_leader_meta(org).and_then(|(_, _, _, person)| person);
            (!contact.alive || serving.is_none() || serving != contact.bound_person_id)
                .then(|| org.clone())
        }).collect();
        for org in expired { self.character_engine.pool.active.remove(&org); }
        // Legacy cooldowns were kept on the cached contact. Import only
        // where its bound officer and the sole player are still identifiable.
        let legacy: Vec<_> = self.character_engine.pool.active.iter_mut().filter_map(|(org, contact)| {
            let used = std::mem::take(&mut contact.last_lever_day);
            if !original || used == 0 || used.saturating_add(15) <= day { return None; }
            Some((org.clone(), contact.bound_person_id.clone()?, used.min(day)))
        }).collect();
        for (org, person, used) in legacy {
            let _ = self.character_engine.begin_lever_cooldown(&self.player, &org, &person, used);
        }
    }

    pub(crate) fn settle_character_engine_day(&mut self) {
        if self.character_engine.player_tags.is_empty() {
            return;
        }
        let day = self.clock.current_day().max(0) as u32;
        if let Some(cash) = self.balance().map(|b| b.cash) {
            if let Some(prev) = self.character_engine.last_cash.replace(cash) {
                formal_character::growth::record_cash_delta(
                    &mut self.character_engine.player_tags,
                    &mut self.character_engine.counters,
                    &mut self.character_engine.notices,
                    day,
                    cash - prev,
                );
            }
        }
        let credit = self.negotiation_credit(&self.player);
        if let Some(prev_credit) = self.character_engine.last_negotiation_credit.replace(credit) {
            if credit < prev_credit {
                formal_character::growth::record_default(
                    &mut self.character_engine.player_tags,
                    &mut self.character_engine.counters,
                    &mut self.character_engine.notices,
                    day,
                );
            }
        }
        if let Some(resources) = self.character_resources(&self.player) {
            if resources.exposure >= 6000 {
                formal_character::growth::record_high_exposure(
                    &mut self.character_engine.player_tags,
                    &mut self.character_engine.counters,
                    &mut self.character_engine.notices,
                    day,
                );
            }
        }
        if self.character().health_status.contains("伤") {
            formal_character::growth::record_wound(
                &mut self.character_engine.player_tags,
                &mut self.character_engine.counters,
                &mut self.character_engine.notices,
                day,
            );
        }

        // Only a real change of office ends a contact. Succession belongs to the registry.
        for contact in self.character_engine.pool.active.values_mut() {
            contact.tenure_days = contact.tenure_days.saturating_add(1);
        }

        // Prune expired brokered pairs.
        self.character_engine
            .brokered_pairs
            .retain(|(_, _, until)| *until > day);


    }

    fn place_polity_id(&self, place: &str) -> Option<&str> {
        self.sources.places.get(place).map(|row| row.parent_country_id.as_str())
    }

    pub fn character_for_player(&self) -> wwo_character_core::PersonView {
        let mut profile = self.character().clone();
        profile.social.nationality = self.sources.polities.get(&self.player().opening_source_id).map(|row| row.name_zh.clone());
        self.apply_organization_profile(&mut profile);
        if let (Some(ServiceTarget::Strategic(unit)), Some(duty)) = (self.player_service(), self.player_field_duty()) {
            use crate::formal_service::DutyCondition;
            if let Some(row) = self.org_registry.reporting_row(unit) {
                let role = match duty.condition {
                    DutyCondition::Wounded => "负伤在籍",
                    DutyCondition::Captured => "被俘在籍",
                    DutyCondition::Active if self.player_commands_army(unit) => "主将",
                    DutyCondition::Active => "服役",
                };
                let mut label = format!("{} · {role}", self.council_name(row.id()));
                if let Some(rank) = self.my_faction_standing(row.id()) { label.push_str(&format!(" · {rank}")); }
                profile.social.occupation = Some(label.clone());
                profile.social.positions.get_or_insert_with(Vec::new).push(label.clone());
                profile.social.relationships.get_or_insert_with(Vec::new).push(label);
            }
        }
        profile.history.splice(..0, self.player_referral_contacts());
        profile.social.economic_situation = self.balance().map(|account| format!("现金 {}", self.local_currency().amount(account.cash)));
        profile
    }

    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    pub fn mark_payment_exception(&mut self, id: &str, reason: crate::formal_ledger::Exception) -> io::Result<()> {
        self.ledger.mark_exception(id, reason)
    }

    pub fn resolve_payment_exception(&mut self, id: &str, reason: crate::formal_ledger::Exception) -> io::Result<()> {
        self.ledger.resolve_exception(id, reason)
    }

    pub fn balance(&self) -> Option<Balance<'_>> {
        self.ledger().default_account(&self.player)
    }

    pub fn holding_milli(&self, good: &str) -> i64 {
        self.person_holding_milli(&self.player, good)
    }

    pub fn person_holding_milli(&self, person: &str, good: &str) -> i64 {
        self.holdings.get(person).and_then(|stock| stock.get(good)).map_or(0, PersonalHolding::available)
    }

    pub fn quote_stock(&self, good: &str, quantity_milli: i64) -> io::Result<crate::formal_macro::RetailQuote> {
        self.quote_person_stock(&self.player, good, quantity_milli)
    }

    pub(crate) fn quote_person_stock(&self, person: &str, good: &str, quantity_milli: i64) -> io::Result<crate::formal_macro::RetailQuote> {
        let unit = self.market_unit_for_person(person)
            .ok_or_else(|| invalid("person is not present at an accessible market"))?;
        let place = self.current_place(person).ok_or_else(|| invalid("person is not at a local stock center"))?;
        self.retail_quote_at(unit, &self.stock_center(unit, place), good, quantity_milli)
    }

    /// Existing local stock for residents outside the detailed business system.
    pub fn buy_local_stock(
        &mut self, market: &str, good: &str, quantity_milli: i64, quoted_unit_price: i64, request: &str,
    ) -> io::Result<i64> {
        self.buy_statistical_stock(&self.player.clone(), market, good, quantity_milli, quoted_unit_price, request)
    }

    pub fn buy_quoted_stock(&mut self, market: &str, good: &str, quantity_milli: i64, price: i64) -> io::Result<i64> {
        self.buy_local_stock(market, good, quantity_milli, price, &format!("desktop:{}", self.next_living_record))
    }

    pub fn buy_statistical_stock(
        &mut self, person: &str, market: &str, good: &str, quantity_milli: i64, quoted_unit_price: i64, request: &str,
    ) -> io::Result<i64> {
        if request.is_empty() || request.len() > 128 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid personal purchase request"));
        }
        if self.settled_purchase_requests.get(person).is_some_and(|requests| requests.contains(request)) {
            return Err(invalid("purchase request was already settled"));
        }
        let amount = self.buy_livelihood_stock(person, market, good, quantity_milli, quoted_unit_price, self.clock.snapshot().total_minutes, true, None)?;
        self.settled_purchase_requests.entry(person.to_owned()).or_default().insert(request.to_owned());
        Ok(amount)
    }

    pub(crate) fn buy_livelihood_stock(
        &mut self, person: &str, market: &str, good: &str, quantity_milli: i64, quoted_unit_price: i64, minute: i64,
        explicit_action: bool, location: Option<(&str, &str)>,
    ) -> io::Result<i64> {
        if let Some(holding) = self.holdings.get(person).and_then(|goods| goods.get(good)) {
            holding.check_purchase(quantity_milli)?;
        }
        let available = self.ledger.default_account(person).ok_or_else(|| invalid("person lacks a cash account"))?.available;
        // Automatic meals reuse their location within one settlement. Each
        // purchase still quotes current stock and verifies the offered price.
        let resolved;
        let (local_unit, center) = if let Some(location) = location {
            location
        } else {
            let place = self.current_place(person)
                .ok_or_else(|| invalid("person is not present at an accessible market"))?;
            let unit = self.population_unit_at(place)
                .ok_or_else(|| invalid("person is not present at an accessible market"))?;
            resolved = (unit.to_owned(), self.stock_center(unit, place));
            (resolved.0.as_str(), resolved.1.as_str())
        };
        let day = self.character.day;
        let record_id = format!("personal_life:{}", self.next_living_record);
        let quote = self.retail_quote_at(local_unit, center, good, quantity_milli)?;
        let (amount, viewed_character) = self.macro_economy.sell_existing_stock(
            local_unit, market, quote, quoted_unit_price, |amount| {
                let player_view = if explicit_action {
                    let mut character = formal_character::assess_purchase(
                        person, &self.identities, day, &self.character, market, amount as u64, available as u64,
                    ).map_err(io::Error::other)?;
                    if person != self.player {
                        character.refresh_player(&self.player).map_err(io::Error::other)?;
                    }
                    Some(character)
                } else { None };
                self.ledger.buy_from_market(person, market, &record_id, amount, minute)?;
                Ok(player_view)
            },
        )?;
        if let Some(view) = viewed_character { self.character = view; }
        self.holdings.entry(person.to_owned()).or_default().entry(good.to_owned()).or_default()
            .record_purchase(record_id, quantity_milli);
        self.next_living_record += 1;
        Ok(amount)
    }

    pub fn local_bread_offer(&self) -> Option<BreadOffer<'_>> {
        self.local_bread_offer_for(&self.player, 1)
    }

    pub(crate) fn local_bread_offer_for(&self, person: &str, qty: i64) -> Option<BreadOffer<'_>> {
        self.enterprises.bread_offer(&self.enterprise_opening, self.current_place(person)?, qty,
            |firm| self.market_firm_by_alias(firm).ok())
    }

    pub fn buy_local_bread(&mut self, qty: i64) -> io::Result<i64> {
        self.buy_local_firm_meal(&self.player.clone(), qty, self.clock.snapshot().total_minutes, |_| {})?
            .ok_or_else(|| invalid("本地商铺当前无法交付所需面包。"))
    }

    pub(crate) fn buy_local_firm_meal(
        &mut self, person: &str, qty: i64, minute: i64, observe_offer: impl FnOnce(&BreadOffer<'_>),
    ) -> io::Result<Option<i64>> {
        if qty <= 0 { return Err(invalid("bread quantity must be positive")); }
        let Some(place) = self.current_place(person) else { return Ok(None); };
        let Some(offer) = self.enterprises.bread_offer(&self.enterprise_opening, place, qty,
            |firm| self.market_firm_by_alias(firm).ok()) else { return Ok(None); };
        observe_offer(&offer);
        let record = format!("personal_life:{}", self.next_living_record);
        if let Some(holding) = self.holdings.get(person).and_then(|goods| goods.get("bread")) {
            holding.check_purchase(qty)?;
        }
        let available = self.ledger.default_account(person).ok_or_else(|| invalid("missing personal account"))?.available;
        let price = offer.price * qty;
        if available < price { return Ok(None); }
        let day = self.character.day;
        let viewed = if person == self.player {
            Some(formal_character::assess_purchase(
                person, &self.identities, day, &self.character, offer.site, price as u64, available as u64,
            ).map_err(io::Error::other)?)
        } else { None };
        let paid = self.enterprises.sell_bread(offer, &mut self.ledger, person, qty, &record, minute)?;
        if let Some(view) = viewed { self.character = view; }
        self.holdings.entry(person.to_owned()).or_default().entry("bread".into()).or_default().record_purchase(record, qty);
        self.next_living_record += 1;
        Ok(Some(paid))
    }

    /// Consume purchased statistical stock in purchase order and return the
    /// exact allocations needed by the personal living record.
    pub fn consume_purchased_stock(&mut self, good: &str, quantity_milli: i64) -> io::Result<Consumption> {
        self.consume_statistical_stock(&self.player.clone(), good, quantity_milli)
    }

    pub(crate) fn staple_weight_target(&self) -> i64 { self.activities.meal_milli_for_recovery }

    pub fn consume_statistical_stock(&mut self, person: &str, good: &str, quantity_milli: i64) -> io::Result<Consumption> {
        let food = formal_livelihood::counts_as_food(good);
        if food && !self.livelihood.can_record_today(person, quantity_milli) {
            return Err(invalid("daily food deductions exceed supported quantity"));
        }
        let result = self.consume_livelihood_stock(person, good, quantity_milli, self.clock.snapshot().total_minutes)?;
        if food {
            self.livelihood.record_food(person, good, &result);
        }
        Ok(result)
    }

    pub(crate) fn consume_livelihood_stock(&mut self, person: &str, good: &str, quantity_milli: i64, minute: i64) -> io::Result<Consumption> {
        if !self.macro_economy.is_consumable(good) || self.population.unit_for_person(person).is_none() {
            return Err(invalid("person or commodity is not eligible for consumption"));
        }
        let allocations = self.holdings.get_mut(person).and_then(|goods| goods.get_mut(good))
            .ok_or_else(|| invalid("person has no stock of this commodity"))?
            .consume(quantity_milli)?;
        let record_id = format!("personal_life:{}", self.next_living_record);
        self.next_living_record += 1;
        Ok(Consumption { record_id, effective_minute: minute, allocations })
    }

    /// Advance the migrated day settlements. The caller supplies the
    /// populations whose consumption belongs to the regional domain.
    pub fn population_units(&self) -> &BTreeMap<String, u64> {
        self.population.totals()
    }

    pub fn population(&self) -> &Population { &self.population }

    pub fn inspect_population<'a>(&'a self, query: &'a str) -> io::Result<crate::formal_population::PopulationInspection<'a>> {
        self.inspect_population_view(query, true)
    }

    pub fn inspect_population_brief<'a>(&'a self, query: &'a str) -> io::Result<crate::formal_population::PopulationInspection<'a>> {
        self.inspect_population_view(query, false)
    }

    fn inspect_population_view<'a>(
        &'a self, query: &'a str, detailed: bool,
    ) -> io::Result<crate::formal_population::PopulationInspection<'a>> {
        let map_id = query.strip_prefix("state:").unwrap_or(query);
        let district = self.district_population_scope(map_id)?;
        let alias = district.map(|(unit, _)| unit)
            .or_else(|| self.sources.population_name_aliases.get(map_id).map(String::as_str));
        // A containing account locates the site. Only an exact alias can
        // expose an account's total as the population of a map point.
        let containing_account = if map_id.starts_with("place:") {
            [
                self.population.partition_at(map_id),
                self.sources.opening_parent_at(map_id),
                self.sources.dated_place_jurisdiction(map_id),
                self.transport.network().unit_at(map_id),
            ].into_iter().flatten().find(|account| self.population.population_total(account).is_some())
        } else {
            None
        };
        let mut report = self.population.inspect_with_mapping(query, self.clock, alias, containing_account, detailed)?;
        if let Some((_, relation)) = district {
            report.scope_relation = relation;
        }
        Ok(report)
    }

    pub fn person(&self, person: &str) -> Option<&OpeningPerson> {
        if person == self.player { return Some(self.player()); }
        if let Some(origin) = self.will_original_person(person) { return Some(origin); }
        self.sources.people.get(person).or_else(|| self.runtime_people.get(person).map(|row| &row.origin))
    }

    /// Register an important resident against an existing anonymous share.
    /// The caller owns the narrative decision to assign the generated identity.
    pub fn materialize_resident(
        &mut self, id: &str, name: String, place: &str, birth_year: u16, cohort: Option<&CohortId>,
    ) -> io::Result<()> {
        self.register_resident(id, name, place, birth_year, None, cohort)
    }

    /// Publish a completed birth in a fixture.
    #[cfg(test)]
    pub(crate) fn register_birth(&mut self, id: &str, name: String, place: &str) -> io::Result<()> {
        let year = u16::try_from(self.clock.current_date().year).map_err(io::Error::other)?;
        self.register_resident(id, name, place, year, Some(self.character.day), None)
    }

    fn materialization_cohort(
        &self, population: &Population, unit: &str, birth_year: u16, sex: Option<crate::formal_population::CohortSex>,
    ) -> Option<Option<CohortId>> {
        if population.unclassified(unit)? > self.migration_reserved_at(unit) {
            return Some(None);
        }
        population.cohorts_in(unit)
            .filter(|(id, definition, members)| (definition.sex.is_none() || sex.is_none() || definition.sex == sex)
                && *members > self.migration_reserved_cohort(unit, Some(id))
                && self.service.cohort_serving(unit, id) == 0
                && population.cohort_can_materialize(id, i64::from(birth_year)))
            .max_by_key(|(_, definition, members)| (definition.birth_years.is_some(), *members))
            .map(|(id, _, _)| Some(id.clone()))
    }

    fn register_resident(
        &mut self, id: &str, name: String, place: &str, birth_year: u16, born_day: Option<u32>, cohort: Option<&CohortId>,
    ) -> io::Result<()> {
        let unit = self.residence_unit_at(place).filter(|_| self.can_reside_at(place))
            .ok_or_else(|| invalid("unknown residence population binding"))?.to_owned();
        if !id.strip_prefix("person:").is_some_and(local_id) || name.trim().is_empty()
            || name.len() > 240 || self.identities.contains_key(id) || self.ledger.default_account(id).is_some()
            || i64::from(birth_year) > self.clock.current_date().year
        {
            return Err(invalid("invalid new formal resident"));
        }
        let selected = if born_day.is_none() && cohort.is_none() {
            let sex = organization_registration::opening_office_for(id).map(|office| office.sex);
            self.materialization_cohort(&self.population, &unit, birth_year, sex)
                .ok_or_else(|| invalid("没有可具名的未预约背景居民。"))?
        } else {
            None
        };
        let cohort = cohort.or(selected.as_ref());
        if let Some(cohort) = cohort {
            if self.population.cohort_members(&unit, cohort)
                .is_none_or(|members| members <= self.migration_reserved_cohort(&unit, Some(cohort)))
            {
                return Err(invalid("no demographic cohort at the resident's origin"));
            }
            if !self.population.cohort_can_materialize(cohort, i64::from(birth_year)) {
                return Err(invalid("birth year is outside the resident's cohort"));
            }
            if self.service.cohort_serving(&unit, cohort) != 0 {
                return Err(invalid("materialization requires identifying the resident's service status"));
            }
        }
        let row = RuntimePerson::at(id, name, place, &unit, birth_year, born_day);
        let mut people = self.identities.clone();
        people.insert(id.to_owned(), row.identity()?);
        let character = formal_character::register_native_person(&self.player, &people, id, self.character.day, &self.character)
            .map_err(io::Error::other)?;
        let minute = self.clock.snapshot().total_minutes;
        if born_day.is_some() {
            self.population.record_named_birth(id, &unit, minute)?;
        } else {
            self.population.materialize_person(id, &unit, cohort, minute)?;
        }
        self.ledger.open_person_cash(id)?;
        self.runtime_people.insert(id.to_owned(), row);
        self.identities = people;
        self.character = character;
        Ok(())
    }

    pub fn person_profile(&self, person: &str) -> io::Result<wwo_character_core::PersonView> {
        if person == self.player {
            return Ok(self.character_for_player());
        }
        let mut profile = self.character.person_profile(person, wwo_character_core::SocialFacts::default())
            .map_err(io::Error::other)?;
        self.apply_organization_profile(&mut profile);
        if let Some(office) = organization_registration::opening_office_for(person) {
            profile.social.nationality = self.sources.polities.get(office.polity).map(|row| row.name_zh.clone());
        }
        Ok(profile)
    }

    /// The same host-calendar age is used by runtime permissions and save validation.
    pub fn person_age_years(&self, person: &str) -> io::Result<u32> {
        self.character.age_years(person).map_err(io::Error::other)
    }

    /// Age-range bounds and actual service assignments for statistical residents.
    /// Eligibility for named civilian work is taken from the existing character state.
    pub fn resident_age_availability(
        &self, unit: Option<&str>, youngest: u16, oldest: u16,
    ) -> io::Result<ResidentAgeAvailability> {
        let structure = self.population.structure_for_inspection(unit, self.clock, false)
            .ok_or_else(|| invalid("unknown statistical population unit"))?;
        let anonymous = structure.count_ages(youngest, oldest)
            .ok_or_else(|| invalid("age range endpoints are inverted"))?;
        let anonymous_outside_active_service = structure.count_cohort_ages(youngest, oldest, |cohort| {
            cohort.members - self.service.cohort_serving(cohort.unit_id, cohort.id)
        }).expect("age range was validated");
        let mut result = ResidentAgeAvailability {
            population_total: structure.population_total, youngest, oldest,
            anonymous_in_active_service_all_ages: anonymous.population_total - anonymous_outside_active_service.population_total,
            anonymous, anonymous_outside_active_service, named_in_age_range: 0,
            named_in_age_range_eligible_for_civilian_work: 0, named_in_age_range_in_active_service: 0,
            named_in_active_service_all_ages: 0,
        };
        let range = u32::from(youngest)..=u32::from(oldest);
        for person in self.identities.keys() {
            let Some(pool) = self.population.unit_for_person(person) else { continue; };
            if unit.is_some_and(|unit| !self.population.pool_in_scope(pool, unit)) {
                continue;
            }
            let serving = self.service.named_target(person).is_some();
            result.named_in_active_service_all_ages += u64::from(serving);
            if range.contains(&self.person_age_years(person)?) {
                result.named_in_age_range += 1;
                result.named_in_age_range_in_active_service += u64::from(serving);
                result.named_in_age_range_eligible_for_civilian_work +=
                    u64::from(self.eligible_for_civil_work(person));
            }
        }
        Ok(result)
    }

    pub fn background_population(&self, unit: &str) -> Option<u64> {
        self.population.background(unit)
    }

    pub fn transfer_unmanaged_population(
        &mut self, source: &str, destination: &str, amount: u64, source_managed_background: u64,
    ) -> io::Result<()> {
        let protected = source_managed_background.checked_add(self.migration_reserved_at(source))
            .ok_or_else(|| invalid("invalid managed population"))?;
        self.population.transfer_unmanaged(source, destination, amount, protected, self.clock.snapshot().total_minutes)
    }
}

impl WorldBootstrap {
    pub fn sources(&self) -> &WorldSources {
        &self.world
    }

    pub fn opening_cold_inputs(&self) -> io::Result<(TransportNetwork, BTreeMap<AdminId, u32>)> {
        let network = crate::transport::map_data::load_world_network(&self.world, 0)?;
        let mut districts = BTreeMap::new();
        for plant in self.enterprise_opening.industry.values() {
            let entry = districts.entry(plant.district_id).or_insert(0u32);
            *entry = entry.saturating_add(1);
        }
        Ok((network, districts))
    }

    pub(crate) fn restore_markets(
        &self,
        state: &Value,
        clock: GameClock,
        population: &BTreeMap<String, u64>,
    ) -> io::Result<MacroEconomy> {
        if population.keys().ne(self.populations.keys())
            || population.values().sum::<u64>() != self.populations.values().sum::<u64>()
        {
            return Err(invalid("saved population roster or total differs from the formal world"));
        }
        MacroEconomy::restore(Arc::clone(&self.markets), population, state, clock)
    }

}

fn known_service_target(target: &ServiceTarget) -> bool {
    cfg!(test) && matches!(target, ServiceTarget::Strategic(id) if id == "fixture:paris_service")
}

pub(crate) fn column(fields: &[String], name: &str) -> io::Result<usize> {
    fields.iter().position(|key| key == name)
        .ok_or_else(|| invalid(format!("missing table column {name}")))
}

pub(crate) fn columns<const N: usize>(fields: &[String], names: [&str; N]) -> io::Result<[usize; N]> {
    let mut indexes = [0; N];
    for (index, name) in indexes.iter_mut().zip(names) {
        *index = column(fields, name)?;
    }
    Ok(indexes)
}

fn read_list<T: DeserializeOwned>(bytes: &[u8], field: &str) -> io::Result<Vec<T>> {
    let mut document: Value = serde_json::from_slice(bytes)?;
    Ok(serde_json::from_value(document[field].take())?)
}

fn next_parcel_revision() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static REVISION: AtomicU64 = AtomicU64::new(0);
    REVISION.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn local_id(value: &str) -> bool {
    !value.is_empty() && value.bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod character_lifecycle_tests;

#[cfg(test)]
#[path = "player_prologue_tests.rs"]
mod player_prologue_tests;
