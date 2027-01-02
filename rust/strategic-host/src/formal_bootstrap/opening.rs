use super::{
    column, columns, counter::CounterBook, freight,
    historical_places::{historical_place_polity, load_map, load_polities, load_population_bindings, load_regimental_opening_stations},
    local_id, migration, organization_activity::OrganizationActivity,
    organization_registration::{OrganizationDirectory, OrganizationMembers}, read_list, travel_live,
    EconomicOpening, InitialWorld, MarketLayout, OpeningActivities, OpeningArea, OpeningPerson, OpeningSite, PlayerDay,
    GridTopology, WorldBootstrap, WorldSources, OPENINGS,
};
use crate::{
    administrative::{AdministrativeOpening, REGIONAL_MAP_RELEASE},
    diagnostics::{Diagnostic, DiagnosticReport},
    formal_character, formal_clock::GameClock, formal_enterprise::{EnterpriseOpening, Enterprises},
    formal_household::Households, formal_ledger::{Ledger, CURRENCY, MAX_AMOUNT}, formal_livelihood::Livelihood,
    formal_macro::{CountryInputs, MacroEconomy, MarketInputs},
    formal_population::{HistoricalOpening, OpeningAssets, Population, MAX_POPULATION},
    formal_save::invalid, formal_service::ServiceRoster, formal_wages::WageClaims,
    formal_work::{WorkOpening, WorkState}, transport::operations::{Operations, OperationsState},
};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::{BTreeMap, BTreeSet}, io, sync::Arc};
use wwo_character_core::{Language, Prologue, ASSUMPTION};

impl WorldSources {
    // Dated map settlements can carry a census market without being a
    // standalone station or a place in the smaller playable-city register.
    pub(crate) fn freight_market_places(&self) -> impl Iterator<Item = (&str, &str)> {
        self.dated_place_jurisdictions.iter().filter_map(|(place, polity)| {
            let unit = self.polity_population_bindings().get(polity)?;
            Some((place.as_str(), unit.as_str()))
        })
    }
}

impl WorldBootstrap {
    pub fn load() -> io::Result<Self> {
        Self::load_from(&crate::formal_population::default_data_directory()?)
    }

    pub fn load_from(data: &std::path::Path) -> io::Result<Self> {
        let water = data.join("worldcrs84quad-15s-v2-hydrology").join("water-geometry.qwg");
        Self::load_from_with_water_geometry(data, &water)
    }

    /// Desktop games and slot restores share the QWG selected for rendering and preflight.
    pub fn load_current_game(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_joint_industry_v164_candidate(data, water)
    }

    /// Header-only check for the slot list. Full restore still validates the world and grid.
    pub fn matches_slot_economy(&self, summary: &crate::formal_save::NativeSlotSummary) -> bool {
        summary.economic_opening.matches_revision(self.industrial_revision)
    }

    /// BatchX baseline for historical comparisons and fixtures.
    pub fn load_from_with_water_geometry(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_scenario(data, water, false, false)
    }

    /// Historical Paris overlay with its own opening and save basis.
    pub fn load_paris_clichy_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_scenario(data, water, true, false)
    }

    /// Disable only anonymous manufacture of machinery/railway equipment. No Clichy plant.
    pub fn load_registered_equipment_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_scenario(data, water, false, true)
    }

    /// Explicit combined scenario. A-only and the Batch 2 pressure-control B are not dependencies.
    pub fn load_joint_industry_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_scenario(data, water, true, true)
    }

    /// Explicit V3 overlay. Prior candidates retain their own roster and save anchor.
    pub fn load_joint_industry_v3_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::ParisClichyEquipmentNobel1900V3)
    }

    /// The Salin installation enters the explicit roster at V4.
    pub fn load_joint_industry_v4_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::ParisClichyEquipmentNobelSalin1900V4)
    }

    pub fn load_joint_industry_v17_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryService1900V17)
    }

    pub fn load_joint_industry_v18_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySusu1900V18)
    }

    pub fn load_joint_industry_v19_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillFuel1900V19)
    }

    pub fn load_joint_industry_v20_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryInstallments1900V20)
    }

    pub fn load_joint_industry_v21_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryIndiesLighting1900V21)
    }

    pub fn load_joint_industry_v23_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySteel1900V23)
    }

    pub fn load_joint_industry_v24_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBranobel1900V24)
    }

    pub fn load_joint_industry_v25_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBakuRailFuel1900V25)
    }

    pub fn load_joint_industry_v26_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRegisteredStills1900V26)
    }

    pub fn load_joint_industry_v27_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRetrofitQueue1900V27)
    }

    pub fn load_joint_industry_v28_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyDispatch1900V28)
    }

    pub fn load_joint_industry_v29_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRajLighting1900V29)
    }

    pub fn load_joint_industry_v30_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMachineTranches1900V30)
    }

    pub fn load_joint_industry_v31_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRajDistribution1900V31)
    }

    pub fn load_joint_industry_v32_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyLighting1900V32)
    }

    pub fn load_joint_industry_v33_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryYuzovkaHearth1900V33)
    }

    pub fn load_joint_industry_v34_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryAssam1900V34)
    }

    pub fn load_joint_industry_v35_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryUpkeep1900V35)
    }

    pub fn load_joint_industry_v36_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBatignolles1900V36)
    }

    pub fn load_joint_industry_v37_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBakuWorks1900V37)
    }

    pub fn load_joint_industry_v38_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryAdenCoal1900V38)
    }

    pub fn load_joint_industry_v55_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryOreOrigin1900V55)
    }

    pub fn load_joint_industry_v56_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySusuDelivery1900V56)
    }

    pub fn load_joint_industry_v68_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyAccess1900V68)
    }

    pub fn load_joint_industry_v69_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryAmazon1900V69)
    }

    pub fn load_joint_industry_v71_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryOilRoute1900V71)
    }

    pub fn load_joint_industry_v74_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBakuJoint1900V74)
    }

    pub fn load_joint_industry_v164_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRetailLamps1900V164)
    }

    pub fn load_joint_industry_v163_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillArrivals1900V163)
    }

    pub fn load_joint_industry_v162_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryProcessEquipment1900V162)
    }

    pub fn load_joint_industry_v161_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryPowerEquipment1900V161)
    }

    pub fn load_joint_industry_v160_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryCampinaPipe1900V160)
    }

    pub fn load_joint_industry_v159_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryInstalledFuel1900V159)
    }

    pub fn load_joint_industry_v158_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRomanianLighting1900V158)
    }

    pub fn load_joint_industry_v157_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryCampina1900V157)
    }

    pub fn load_joint_industry_v156_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryHallesWatch1900V156)
    }

    pub fn load_joint_industry_v155_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryTrancheCoal1900V155)
    }

    pub fn load_joint_industry_v154_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyRestock1900V154)
    }

    pub fn load_joint_industry_v153_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryShopWear1900V153)
    }

    pub fn load_joint_industry_v152_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMetalLots1900V152)
    }

    pub fn load_joint_industry_v151_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillCredit1900V151)
    }

    pub fn load_joint_industry_v150_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryGroznyPipe1900V150)
    }

    pub fn load_joint_industry_v149_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRailUpkeep1900V149)
    }

    pub fn load_joint_industry_v148_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampTransit1900V148)
    }

    pub fn load_joint_industry_v147_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRussianDelivery1900V147)
    }

    pub fn load_joint_industry_v146_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberTransit1900V146)
    }

    pub fn load_joint_industry_v145_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryGrozny1900V145)
    }

    pub fn load_joint_industry_v144_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyCoalCover1900V144)
    }

    pub fn load_joint_industry_v143_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMachineCarry1900V143)
    }

    pub fn load_joint_industry_v142_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKitBunkers1900V142)
    }

    pub fn load_joint_industry_v141_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyBasket1900V141)
    }

    pub fn load_joint_industry_v140_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillRefill1900V140)
    }

    pub fn load_joint_industry_v139_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySusuProbe1900V139)
    }

    pub fn load_joint_industry_v138_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberWindows1900V138)
    }

    pub fn load_joint_industry_v137_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampWallet1900V137)
    }

    pub fn load_joint_industry_v136_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryNanterreWatch1900V136)
    }

    pub fn load_joint_industry_v135_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySusuCoal1900V135)
    }

    pub fn load_joint_industry_v134_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillCash1900V134)
    }

    pub fn load_joint_industry_v133_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKumazawa1900V133)
    }

    pub fn load_joint_industry_v132_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKashiwazaki1900V132)
    }

    pub fn load_joint_industry_v131_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMachineSales1900V131)
    }

    pub fn load_joint_industry_v130_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryOreRail1900V130)
    }

    pub fn load_joint_industry_v129_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampPorts1900V129)
    }

    pub fn load_joint_industry_v128_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMachineInquiry1900V128)
    }

    pub fn load_joint_industry_v127_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampImports1900V127)
    }

    pub fn load_joint_industry_v126_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryYuzovkaHeat1900V126)
    }

    pub fn load_joint_industry_v125_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryGermanLighting1900V125)
    }

    pub fn load_joint_industry_v124_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyRefit1900V124)
    }

    pub fn load_joint_industry_v123_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMachineOrigin1900V123)
    }

    pub fn load_joint_industry_v122_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampRoom1900V122)
    }

    pub fn load_joint_industry_v121_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySteelLot1900V121)
    }

    pub fn load_joint_industry_v120_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBakuHiring1900V120)
    }

    pub fn load_joint_industry_v119_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryYuzovkaCoke1900V119)
    }

    pub fn load_joint_industry_v118_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberBalance1900V118)
    }

    pub fn load_joint_industry_v117_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBayonneCrew1900V117)
    }

    pub fn load_joint_industry_v116_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryColdDraw1900V116)
    }

    pub fn load_joint_industry_v115_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBakuTurnover1900V115)
    }

    pub fn load_joint_industry_v114_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberCharge1900V114)
    }

    pub fn load_joint_industry_v113_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryYuzovkaCoal1900V113)
    }

    pub fn load_joint_industry_v112_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillStores1900V112)
    }

    pub fn load_joint_industry_v111_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillInputs1900V111)
    }

    pub fn load_joint_industry_v110_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyReserve1900V110)
    }

    pub fn load_joint_industry_v109_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMachineSupply1900V109)
    }

    pub fn load_joint_industry_v108_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryOilInquiry1900V108)
    }

    pub fn load_joint_industry_v107_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampWatches1900V107)
    }

    pub fn load_joint_industry_v106_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRepairParts1900V106)
    }

    pub fn load_joint_industry_v105_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillOutlets1900V105)
    }

    pub fn load_joint_industry_v104_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKitBalance1900V104)
    }

    pub fn load_joint_industry_v103_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryAmericanOilTrade1900V103)
    }

    pub fn load_joint_industry_v102_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryHallesGrant1900V102)
    }

    pub fn load_joint_industry_v101_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberLanding1900V101)
    }

    pub fn load_joint_industry_v100_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryAmericanLighting1900V100)
    }

    pub fn load_joint_industry_v99_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryHallesLoad1900V99)
    }

    pub fn load_joint_industry_v98_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKitLanding1900V98)
    }

    pub fn load_joint_industry_v97_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryEasternStills1900V97)
    }

    pub fn load_joint_industry_v96_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryNewarkTools1900V96)
    }

    pub fn load_joint_industry_v95_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryHalles1900V95)
    }

    pub fn load_joint_industry_v94_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBayonne1900V94)
    }

    pub fn load_joint_industry_v93_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyReview1900V93)
    }

    pub fn load_joint_industry_v92_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKitFollowup1900V92)
    }

    pub fn load_joint_industry_v91_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySusuTank1900V91)
    }

    pub fn load_joint_industry_v90_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyPair1900V90)
    }

    pub fn load_joint_industry_v89_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampOrders1900V89)
    }

    pub fn load_joint_industry_v88_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBlackTownCrew1900V88)
    }

    pub fn load_joint_industry_v87_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyAbsence1900V87)
    }

    pub fn load_joint_industry_v86_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryDigboiOrder1900V86)
    }

    pub fn load_joint_industry_v85_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyRelief1900V85)
    }

    pub fn load_joint_industry_v84_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberCarts1900V84)
    }

    pub fn load_joint_industry_v83_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBalakhanyOrder1900V83)
    }

    pub fn load_joint_industry_v82_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyStatement1900V82)
    }

    pub fn load_joint_industry_v81_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRailParts1900V81)
    }

    pub fn load_joint_industry_v80_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRussianLighting1900V80)
    }

    pub fn load_joint_industry_v79_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKitWindows1900V79)
    }

    pub fn load_joint_industry_v78_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySalinRail1900V78)
    }

    pub fn load_joint_industry_v77_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBalakhanyWatches1900V77)
    }

    pub fn load_joint_industry_v76_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryChemicalLots1900V76)
    }

    pub fn load_joint_industry_v75_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberLots1900V75)
    }

    pub fn load_joint_industry_v73_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLampPriority1900V73)
    }

    pub fn load_joint_industry_v72_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichySpill1900V72)
    }

    pub fn load_joint_industry_v70_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyMinutes1900V70)
    }

    pub fn load_joint_industry_v67_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryNamdang1900V67)
    }

    pub fn load_joint_industry_v66_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryTimelyKit1900V66)
    }

    pub fn load_joint_industry_v65_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKitCoal1900V65)
    }

    pub fn load_joint_industry_v64_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyEntry1900V64)
    }

    pub fn load_joint_industry_v63_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMakumSurvey1900V63)
    }

    pub fn load_joint_industry_v62_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryKitRoute1900V62)
    }

    pub fn load_joint_industry_v61_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberReserve1900V61)
    }

    pub fn load_joint_industry_v60_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyCrew1900V60)
    }

    pub fn load_joint_industry_v59_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBakuSales1900V59)
    }

    pub fn load_joint_industry_v58_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryQuayRail1900V58)
    }

    pub fn load_joint_industry_v57_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRajLampUse1900V57)
    }

    pub fn load_joint_industry_v54_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBlackTown1900V54)
    }

    pub fn load_joint_industry_v53_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryNanterre1900V53)
    }

    pub fn load_joint_industry_v52_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryCokeLoad1900V52)
    }

    pub fn load_joint_industry_v51_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyTail1900V51)
    }

    pub fn load_joint_industry_v50_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryFieldSupply1900V50)
    }

    pub fn load_joint_industry_v49_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRubberHaul1900V49)
    }

    pub fn load_joint_industry_v48_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLocalTranches1900V48)
    }

    pub fn load_joint_industry_v47_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRajOilTrade1900V47)
    }

    pub fn load_joint_industry_v46_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryShiftFuel1900V46)
    }

    pub fn load_joint_industry_v45_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichySettlement1900V45)
    }

    pub fn load_joint_industry_v44_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBalakhany1900V44)
    }

    pub fn load_joint_industry_v43_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryStillCost1900V43)
    }

    pub fn load_joint_industry_v42_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRajLampBudget1900V42)
    }

    pub fn load_joint_industry_v41_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryMachineCooperation1900V41)
    }

    pub fn load_joint_industry_v40_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryAssamRail1900V40)
    }

    pub fn load_joint_industry_v39_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryShiftOrders1900V39)
    }

    pub fn load_joint_industry_v22_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyArcs1900V22)
    }

    pub fn load_joint_industry_v16_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryLighting1900V16)
    }

    pub fn load_joint_industry_v15_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryWorks1900V15)
    }

    pub fn load_joint_industry_v14_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustrySupply1900V14)
    }

    pub fn load_joint_industry_v13_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryFeeders1900V13)
    }

    pub fn load_joint_industry_v12_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRangoon1900V12)
    }

    pub fn load_joint_industry_v11_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryClichyMeter1900V11)
    }

    pub fn load_joint_industry_v10_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryDonbasRail1900V10)
    }

    pub fn load_joint_industry_v9_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryChemnitz1900V9)
    }

    pub fn load_joint_industry_v8_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryRailwayWorks1900V8)
    }

    pub fn load_joint_industry_v7_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryBlackSea1900V7)
    }

    pub fn load_joint_industry_v6_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::JointIndustryDonbas1900V6)
    }

    pub fn load_joint_industry_v5_candidate(data: &std::path::Path, water: &std::path::Path) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::ParisClichyEquipmentNobelSalinBaku1900V5)
    }

    fn load_industrial_scenario(data: &std::path::Path, water: &std::path::Path,
        paris: bool, equipment: bool) -> io::Result<Self> {
        Self::load_industrial_revision(data, water, EconomicOpening::from_industrial_options(paris, equipment))
    }

    fn load_industrial_revision(data: &std::path::Path, water: &std::path::Path,
        industrial_revision: EconomicOpening) -> io::Result<Self> {
        let salin = industrial_revision.salin_opening();
        let nobel = industrial_revision.joint_industry_rules();
        let paris_clichy_opening = nobel || matches!(industrial_revision,
            EconomicOpening::ParisClichy1900V1 | EconomicOpening::ParisClichyEquipment1900V2);
        let equipment_opening = nobel || matches!(industrial_revision,
            EconomicOpening::EquipmentWorks1900V2 | EconomicOpening::ParisClichyEquipment1900V2);
        let population_assets = OpeningAssets::open(data)?;
        let map = data.join("maps").join(REGIONAL_MAP_RELEASE).join("world.json");
        let mut administrative_opening = match AdministrativeOpening::open(&map) {
            Ok(opening) => opening,
            Err(error) if error.kind() == io::ErrorKind::NotFound => AdministrativeOpening::default(),
            Err(error) => return Err(error),
        };
        administrative_opening.bind_water_geometry(water)?;
        let (polities, roster) = load_polities()?;
        let (populations, countries) = load_countries()?;
        // The binary save delta hydrates omitted values from the exact economic
        // opening it began with. Pre-X values of only these resource rows were zero.
        let rollback = pre_batch_x_zeros()?;
        let mut legacy_countries = countries.clone();
        for id in &rollback.economies {
            legacy_countries.get_mut(id).ok_or_else(||
                invalid("unknown legacy resource index unit"))?.minerals = [0; 5];
        }
        let legacy_markets = Arc::new(MarketInputs::load(legacy_countries)?);
        let (polity_units, population_name_aliases) = load_population_bindings(&roster, &populations)?;
        let population_income = countries.iter().map(|(unit, inputs)| (unit.clone(), inputs.income)).collect();
        let mut markets = MarketInputs::load(countries)?;
        // Shared by new openings and restores of this same industrial revision.
        markets.separate_power_circuits = industrial_revision.donbas_rail();
        markets.metered_power = industrial_revision.metered_power();
        markets.industrial_feeders = industrial_revision.industrial_feeders();
        markets.industry_supply = industrial_revision.industry_supply();
        markets.industry_service = industrial_revision.industry_service();
        markets.industry_susu = industrial_revision.industry_susu();
        markets.industry_rubber_haul = industrial_revision.industry_rubber_haul();
        markets.industry_rubber_balance = industrial_revision.industry_rubber_balance();
        markets.industry_rubber_transit = industrial_revision.industry_rubber_transit();
        markets.industry_ore_origin = industrial_revision.industry_ore_origin();
        markets.industry_assam = industrial_revision.industry_assam();
        markets.industry_amazon = industrial_revision.industry_amazon();
        markets.industry_assam_rail = industrial_revision.industry_assam_rail();
        markets.industry_namdang = industrial_revision.industry_namdang();
        markets.industry_balakhany = industrial_revision.industry_balakhany();
        markets.industry_grozny_pipe = industrial_revision.industry_grozny_pipe();
        markets.industry_campina_pipe = industrial_revision.industry_campina_pipe();
        markets.industry_field_supply = industrial_revision.industry_field_supply();
        markets.industry_balakhany_watches = industrial_revision.industry_balakhany_watches();
        markets.industry_indies_lighting = industrial_revision.industry_indies_lighting();
        markets.industry_raj_lighting = industrial_revision.industry_raj_lighting();
        markets.industry_raj_lamp_budget = industrial_revision.industry_raj_lamp_budget();
        markets.industry_raj_lamp_use = industrial_revision.industry_raj_lamp_use();
        markets.industry_lamp_priority = industrial_revision.industry_lamp_priority();
        markets.industry_lamp_room = industrial_revision.industry_lamp_room();
        markets.industry_lamp_wallet = industrial_revision.industry_lamp_wallet();
        markets.industry_machine_carry = industrial_revision.industry_machine_carry();
        markets.industry_russian_lighting = industrial_revision.industry_russian_lighting();
        markets.industry_american_lighting = industrial_revision.industry_american_lighting();
        markets.industry_german_lighting = industrial_revision.industry_german_lighting();
        markets.industry_lamp_imports = industrial_revision.industry_lamp_imports();
        markets.industry_romanian_lighting = industrial_revision.industry_romanian_lighting();
        markets.industry_retail_lamps = industrial_revision.industry_retail_lamps();
        markets.industry_clichy_crew = industrial_revision.industry_clichy_crew();
        markets.industry_clichy_reserve = industrial_revision.industry_clichy_reserve();
        markets.industry_clichy_coal_cover = industrial_revision.industry_clichy_coal_cover();
        markets.industry_clichy_restock = industrial_revision.industry_clichy_restock();
        markets.industry_clichy_entry = industrial_revision.industry_clichy_entry();
        markets.industry_clichy_spill = industrial_revision.industry_clichy_spill();
        markets.industry_clichy_settlement = industrial_revision.industry_clichy_settlement();
        markets.industry_clichy_basket = industrial_revision.industry_clichy_basket();
        markets.industry_clichy_tail = industrial_revision.industry_clichy_tail();
        markets.industry_clichy_pair = industrial_revision.industry_clichy_pair();
        markets.industry_registered_stills = industrial_revision.industry_registered_stills();
        markets.industry_clichy_dispatch = industrial_revision.industry_clichy_dispatch();
        markets.industry_clichy_lighting = industrial_revision.industry_clichy_lighting();
        markets.industry_batignolles = industrial_revision.industry_batignolles();
        markets.industry_aden_coal = industrial_revision.industry_aden_coal();
        // Load one catalog for the selected alternate plus the unchanged legacy
        // anchor, not an extra full catalog in every ordinary single-player world.
        let markets = if equipment_opening { markets.with_registered_equipment_only(industrial_revision) } else { markets };
        let opening_cash = load_opening_cash()?;
        let map = load_map()?;
        let regimental_opening_stations = load_regimental_opening_stations(&map.places, &polities)?;
        let place_population_units = map.places.iter().filter_map(|(id, place)| {
            let source = historical_place_polity(place);
            polity_units.get(source).map(|unit| (id.clone(), unit.clone()))
        }).collect();
        let mut world = WorldSources {
            baku_rail: industrial_revision.baku_rail(),
            black_sea: industrial_revision.black_sea_opening(),
            donbas_rail: industrial_revision.donbas_rail(),
            rangoon: industrial_revision.rangoon_opening(),
            susu: industrial_revision.industry_susu(),
            assam_rail: industrial_revision.industry_assam_rail(),
            polities, places: Arc::clone(&map.places), routes: Arc::clone(&map.routes),
            place_population_units, polity_population_bindings: polity_units,
            population_name_aliases, district_census: BTreeMap::new(),
            dated_place_jurisdictions: crate::transport::opening_place_jurisdictions()?,
            population_income, historical_population: None, people: BTreeMap::new(), regimental_opening_stations,
        };
        let load_opening = |version| {
            HistoricalOpening::load(&population_assets, version, &populations, |id| world.polities.contains_key(id), |place| {
                world.opening_parent_at(place).or_else(|| world.dated_place_jurisdiction(place))
            })
        };
        // Freeze the existing market asset calibration when the census ledger changes.
        let calibration_version = population_assets.market_calibration_version();
        let historical_population = Arc::new(load_opening(population_assets.current_version())?);
        let market_opening_population = if calibration_version == historical_population.version() {
            historical_population.totals(&populations)
        } else {
            load_opening(calibration_version)?.totals(&populations)
        };
        world.historical_population = Some(Arc::clone(&historical_population));
        let mut residents = BTreeMap::new();
        let mut opening_people = BTreeMap::new();
        for &(source, place) in OPENINGS {
            let place = format!("place:{place}");
            if world.population_unit_at(&place).is_none() { continue; }
            let id = format!("person:formal_generated_{source}_0001");
            let claim = format!("formal_population_claim:{source}:0001");
            world.add_opening_person(source, place, id.clone(), claim)?;
            opening_people.insert(source.to_owned(), Arc::new(world.people[&id].clone()));
            residents.insert(id, opening_cash);
        }
        let has_paris = world.population_unit_at("place:paris") == Some("country_fra");
        let mut enterprise_opening = if has_paris {
            for resident in load_regional_residents()? {
                world.add_opening_person("country_fra", resident.place_id, resident.person_id.clone(), resident.claim_id)?;
                residents.insert(resident.person_id, resident.opening_cash);
            }
            EnterpriseOpening::load()?
        } else {
            EnterpriseOpening::default()
        };
        enterprise_opening.city_models = data.join("city-models");
        let network = crate::transport::map_data::load_world_network(&world, 0)?;
        let mut work = WorkOpening::load(|unit, place| {
            let node = network.routing_node(place)?;
            (network.unit_at(node) == Some(unit)).then(|| node.to_owned())
        })?;
        for (polity_id, unit) in &world.polity_population_bindings {
            if !world.polities.contains_key(polity_id) || opening_people.contains_key(polity_id) || populations[unit] == 0 { continue; }
            let Some(place) = network.capital_node(polity_id) else { continue; };
            if network.node_coordinates(place).is_none() || network.unit_at(place) != Some(unit) { continue; }
            opening_people.insert(polity_id.clone(), Arc::new(OpeningPerson {
                id: format!("person:formal_generated_{polity_id}_0001"),
                claim_id: format!("formal_population_claim:{polity_id}:0001"),
                opening_source_id: polity_id.clone(),
                polity_id: world.polities[polity_id].runtime_id(),
                place_id: place.to_owned(),
                birth_year: 1870,
            }));
        }
        let opening_sites = opening_sites(&world, &network, &populations, &historical_population, &opening_people)?;
        for (polity, sites) in &opening_sites {
            let Some(site) = sites.iter().find(|site| site.unavailable.is_none()) else { continue; };
            opening_people.entry(polity.clone()).or_insert_with(|| Arc::new(OpeningPerson {
                id: format!("person:formal_generated_{polity}_0001"),
                claim_id: format!("formal_population_claim:{polity}:0001"),
                opening_source_id: polity.clone(),
                polity_id: world.polities[polity].runtime_id(),
                place_id: site.id.clone(),
                birth_year: 1870,
            }));
        }
        let opening_place_names = opening_people.values().map(|person| {
            let id = &person.place_id;
            let original = world.places.get(id).map(|place| place.name.as_str())
                .or_else(|| network.node_label(id)).unwrap_or("");
            let label = crate::display_names::entity_or("places", id, original, false);
            (person.opening_source_id.clone(), label)
        }).collect();
        let districts = serde_json::from_slice(include_bytes!("../../../../data/world_map/historical/admin_id_registry.json"))?;
        let district_resources = Arc::new(crate::formal_macro::resources::ResourceOpening::load(&markets, &districts)?);
        if rollback.districts.iter().any(|id| !district_resources.districts.contains_key(id)) {
            return Err(invalid("unknown legacy resource district"));
        }
        let legacy_district_resources = Arc::new(crate::formal_macro::resources::ResourceOpening::load_with_area_rollback(
            &legacy_markets, &districts, &rollback.districts)?);
        // by_region joins the atlas registry and the explicit census_districts crosswalk.
        // Keep the reverse link only for unambiguous census accounts.
        let mut ambiguous = BTreeSet::new();
        for (pool, &district) in &district_resources.by_region {
            if !districts.contains_key(pool) && world.district_census.insert(district, pool.clone()).is_some() {
                ambiguous.insert(district);
            }
        }
        world.district_census.retain(|id, _| !ambiguous.contains(id));
        enterprise_opening.load_industry(&districts, &administrative_opening, &markets, paris_clichy_opening, nobel, salin, industrial_revision.donbas_opening(),
            industrial_revision.railway_works_opening(), industrial_revision.chemnitz_opening(),
            industrial_revision.rangoon_opening(), industrial_revision.industry_works(),
            industrial_revision.industry_assam(), industrial_revision.industry_baku_works(),
            industrial_revision.industry_newark_tools(), industrial_revision.industry_kashiwazaki(),
            industrial_revision.industry_grozny(), industrial_revision.industry_campina(), |polity, pool| {
            world.polities.contains_key(polity) && (pool == polity || historical_population.partition_identities()
                .any(|(id, parent, _)| id == pool && parent == polity))
        })?;
        if industrial_revision.industry_branobel() { enterprise_opening.bind_branobel()?; }
        if industrial_revision.industry_bayonne() { enterprise_opening.bind_bayonne()?; }
        if industrial_revision.industry_eastern_stills() { enterprise_opening.bind_eastern_stills()?; }
        if industrial_revision.industry_black_town_crew() { enterprise_opening.bind_black_town_crew()?; }
        if industrial_revision.industry_bayonne_crew() { enterprise_opening.bind_bayonne_crew()?; }
        if industrial_revision.industry_rubber_charge() { enterprise_opening.bind_rubber_charges()?; }
        if industrial_revision.industry_black_town() { enterprise_opening.bind_black_town()?; }
        let organization_directory = OrganizationDirectory::load(&world, &map.cities, &populations, &markets, &network, &districts, &administrative_opening, &enterprise_opening)?;
        let technology_catalog = super::tech::TechnologyCatalog::load(&organization_directory)?;
        let mut report = DiagnosticReport::new("world.assembly");
        report.extend(administrative_opening.opening_polity_diagnostics(
            |id| world.polities.get(id.strip_prefix("state:").unwrap_or(id))
                .map(|polity| polity.relationship == "independent_state"),
            |polity| organization_directory.governments.for_polity(polity),
        )?);
        if let Err(error) = administrative_opening.bind_opening_governments(
            |polity| organization_directory.governments.for_polity(polity),
            |id| organization_directory.governments.contains(id),
        ) {
            report.extend(DiagnosticReport::from_error("world.assembly", &error).diagnostics);
        }
        work.register_regional(organization_directory.opening())?;
        let activities = load_opening_activities(&world.polities)?;
        for (source, job) in &activities.written_job_notices {
            let person = opening_people.get(source);
            // Opening people also register actors materialized only when that opening is selected.
            // Validate every declaration; filtering this map would hide missing dependencies.
            let notice_error = |code, field, dependency: &str, cause| Diagnostic::error(
                code, "opening_activities", "world.assembly", "开局书面招聘公告无法指向可用人物与岗位", cause,
            ).embedded("data/character/opening_activities.json")
                .with_record(source.clone()).with_field(field).with_dependency(dependency);
            if person.is_none() {
                report.push(notice_error("OPENING_NOTICE_PERSON_MISSING", "written_job_notices.person_id",
                    &format!("person:formal_generated_{source}_0001"), "公告声明的开局人物没有登记"));
            }
            if work.job(job).is_none() {
                report.push(notice_error("OPENING_NOTICE_JOB_MISSING", "written_job_notices.job_id",
                    job, "公告声明的岗位没有登记"));
            } else if work.entry_job(job).is_none() {
                report.push(notice_error("OPENING_NOTICE_JOB_INELIGIBLE", "written_job_notices.job_id",
                    job, "公告声明的岗位不是可用于开局公告的入门岗位"));
            } else if let Some(person) = person {
                if !work.jobs(&person.id, Some(&person.place_id), 0).any(|row| row.id == *job) {
                    report.push(notice_error("OPENING_NOTICE_JOB_INACCESSIBLE", "written_job_notices.job_id",
                        job, "人物的开局地点、技能或已获知岗位与公告不一致")
                        .with_expected(format!("{} 在 {} 可接取的岗位", person.id, person.place_id)));
                }
            }
        }
        if report.has_errors() { return Err(report.into_io()); }
        let archived_population_worlds = population_assets.versions()
            .filter(|&version| version != historical_population.version())
            .map(|version| (version, std::sync::OnceLock::new()))
            .collect();
        let ai_calendar = Arc::new(super::ai::Calendar::open(&organization_directory, &world, &administrative_opening, &enterprise_opening.city_models)?);
        Ok(Self {
            industrial_revision,
            district_resources,
            legacy_district_resources,
            ai_calendar,
            technology_catalog: Arc::new(technology_catalog),
            administrative_opening: Arc::new(administrative_opening),
            world: Arc::new(world),
            population_assets,
            archived_population_worlds,
            organization_directory: Arc::new(organization_directory),
            populations,
            market_opening_population,
            historical_population,
            markets: Arc::new(markets),
            legacy_markets,
            residents,
            opening_people,
            opening_place_names,
            opening_sites,
            opening_cash,
            work: Arc::new(work),
            enterprise_opening: Arc::new(enterprise_opening),
            activities: Arc::new(activities),
        })
    }

    pub fn sovereign_opening(&self, source: &str) -> bool {
        self.world.polities.get(source).is_some_and(|p| self.organization_directory.governments.for_polity(&p.runtime_id()).is_some())
    }

    pub fn create_sovereign(&self, source: &str) -> io::Result<InitialWorld> {
        if !self.sovereign_opening(source) { return Err(invalid("请选择开局日已登记的主权政府")); }
        let world = self.opening_with_controller(source, None, None, None, Some(self.historical_population.version()), true, None, MarketLayout::Wave1)?;
        Self::finish_opening(world)
    }

    pub fn opening_language(&self, source: &str) -> Option<Language> {
        self.activities.openings.get(source).copied()
    }

    pub fn opening_language_options<'a>(&'a self, source: &str) -> impl Iterator<Item = Language> + 'a {
        self.activities.openings.get(source).into_iter().copied()
            .chain(self.activities.alternate.get(source).into_iter().flatten().copied())
    }

    pub fn opening_cash(&self, source: &str, family: wwo_character_core::Family) -> Option<i64> {
        self.opening_people.contains_key(source).then(|| family.opening_cash(self.opening_cash))
    }

    pub fn openings(&self) -> impl Iterator<Item = (&str, &str)> {
        self.opening_place_names.iter().map(|(source, place)| (source.as_str(), place.as_str()))
    }

    pub fn opening_sites(&self, source: &str) -> &[OpeningSite] {
        self.opening_sites.get(source).map_or(&[], Vec::as_slice)
    }

    pub fn create_at_with_prologue(&self, source: &str, place: &str, prologue: Prologue, health: Option<wwo_character_core::OpeningHealth>) -> io::Result<InitialWorld> {
        if prologue.age != 20 || !self.opening_sites(source).iter().any(|site| site.id == place && site.unavailable.is_none()) {
            return Err(invalid("出生地当前不可开局，或人物年龄无效。"));
        }
        let world = self.base_opening_version_at(source, Some(place), Some(prologue), health, Some(self.historical_population.version()))?;
        Self::finish_opening(world)
    }

    pub fn create_at_with_quick_opening(&self, config: &formal_character::QuickOpeningConfig) -> io::Result<InitialWorld> {
        let source = config.polity.strip_prefix("state:").unwrap_or(&config.polity);
        let place = config.place.as_str();
        if !self.opening_sites(source).iter().any(|site| site.id == place && site.unavailable.is_none()) {
            return Err(invalid("出生地当前不可开局。"));
        }
        let (prologue, health) = config.to_prologue_and_health(self.opening_language(source));
        let bonus = config.opening_cash_bonus();
        let world = self.opening_with_controller_and_bonus(
            source,
            Some(place),
            Some(prologue),
            health,
            Some(self.historical_population.version()),
            false,
            None,
            MarketLayout::Wave1,
            bonus,
        )?;
        let mut world = Self::finish_opening(world)?;
        let equity_org = (config.starter == formal_character::StarterItem::Equity)
            .then(|| {
                let has_ledger = |org: &super::organization_registration::Organization| {
                    org.firm.as_deref().is_some_and(|f| world.ledger.default_account(f).is_some())
                        || world.ledger.default_account(&org.id).is_some()
                };
                world.organizations()
                    .find(|org| {
                        org.kind == super::organization_registration::OrganizationKind::Enterprise
                            && org.place == place
                            && has_ledger(org)
                    })
                    .or_else(|| {
                        world.organizations().find(|org| {
                            org.kind == super::organization_registration::OrganizationKind::Enterprise
                                && has_ledger(org)
                        })
                    })
                    .or_else(|| {
                        world.organizations().find(|org| {
                            org.kind == super::organization_registration::OrganizationKind::Enterprise
                        })
                    })
                    .map(|org| org.id.clone())
            })
            .flatten();
        let leverage_target = (config.starter == formal_character::StarterItem::Leverage)
            .then(|| {
                world.organization_directory.governments
                    .for_polity(&format!("state:{source}"))
                    .map(str::to_owned)
            })
            .flatten();
        world.character_engine.initialize_from_opening(config, equity_org, leverage_target);
        world.character_engine.last_cash = world.balance().map(|b| b.cash);
        world.character_engine.last_negotiation_credit = Some(world.negotiation_credit(&world.player));
        Ok(world)
    }

    pub fn create(&self, source_id: &str) -> io::Result<InitialWorld> {
        self.create_opening(source_id, None, true)
    }

    pub fn create_with_prologue(&self, source_id: &str, prologue: Prologue) -> io::Result<InitialWorld> {
        self.create_opening(source_id, Some(prologue), true)
    }

    pub(super) fn create_opening(&self, source_id: &str, prologue: Option<Prologue>, historical: bool) -> io::Result<InitialWorld> {
        let version = historical.then(|| self.historical_population.version());
        let world = self.base_opening_version_at(source_id, None, prologue, None, version)?;
        Self::finish_opening(world)
    }

    pub(super) fn finish_opening(mut world: InitialWorld) -> io::Result<InitialWorld> {
        world.initialize_organization_members()?;
        world.register_regional_organizations()?;
        world.initialize_historical_offices()?;
        if world.bind_historical_officer()? {
            world.character.refresh_player(&world.player).map_err(io::Error::other)?;
        }
        world.initialize_governance()?;
        world.seed_affiliations()?;
        world.initialize_councils()?;
        world.initialize_offices()?;
        world.initialize_opening_regencies()?;
        // Place new-world allocations after the fixed WWOB delta baseline;
        // load reconstructs the original opening and applies saved balances.
        world.initialize_official_support()?;
        world.settle_opening_carry_and_capital()?;
        world.open_banknotes()?;
        world.settle_will_succession()?;
        let mut report = DiagnosticReport::new("world.assembly");
        report.extend(world.opening_market_reference_diagnostics());
        report.extend(world.historical_event_reference_diagnostics());
        report.extend(world.opening_technology_diagnostics());
        if let Err(error) = world.validate_navy() {
            report.extend(DiagnosticReport::from_error("world.assembly", &error).diagnostics);
        }
        if report.has_errors() { return Err(report.into_io()); }
        world.plan_household_orders()?;
        world.settle_organization_employment()?;
        world.open_historical_events();
        world.initialize_crisis_technology();
        world.sync_market_quotes();
        Ok(world)
    }

    #[cfg(test)]
    pub(super) fn set_test_administration(&mut self, mut opening: AdministrativeOpening) {
        if let Some(path) = self.administrative_opening.water_geometry_path() {
            opening.bind_water_geometry(path).unwrap();
        }
        self.administrative_opening = Arc::new(opening);
    }

    #[cfg(test)]
    pub(super) fn base_opening(&self, source_id: &str, prologue: Option<Prologue>, historical: bool) -> io::Result<InitialWorld> {
        let version = historical.then(|| self.historical_population.version());
        self.base_opening_version(source_id, prologue, version)
    }

    #[cfg(test)]
    pub(super) fn base_opening_version(&self, source_id: &str, prologue: Option<Prologue>, version: Option<u32>) -> io::Result<InitialWorld> {
        let mut world = self.base_opening_version_at(source_id, None, prologue, None, version)?;
        world.initialize_governance()?;
        world.settle_will_succession()?;
        Ok(world)
    }

    pub(super) fn base_opening_version_at(&self, source_id: &str, place: Option<&str>, prologue: Option<Prologue>,
        health: Option<wwo_character_core::OpeningHealth>, version: Option<u32>) -> io::Result<InitialWorld> {
        self.opening_with_controller(source_id, place, prologue, health, version, false, None, MarketLayout::Wave1)
    }

    pub(super) fn opening_with_controller(&self, source_id: &str, place: Option<&str>, prologue: Option<Prologue>,
        health: Option<wwo_character_core::OpeningHealth>, version: Option<u32>, office: bool,
        saved_ledger: Option<&Ledger>, market_layout: MarketLayout) -> io::Result<InitialWorld> {
        self.opening_with_controller_and_bonus(source_id, place, prologue, health, version, office, saved_ledger, market_layout, 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn opening_with_controller_and_bonus(&self, source_id: &str, place: Option<&str>, prologue: Option<Prologue>,
        health: Option<wwo_character_core::OpeningHealth>, version: Option<u32>, office: bool,
        saved_ledger: Option<&Ledger>, market_layout: MarketLayout, player_cash_bonus: i64) -> io::Result<InitialWorld> {
        self.opening_with_economic_revision(source_id, place, prologue, health, version, office,
            saved_ledger, market_layout, player_cash_bonus, self.industrial_revision, GridTopology::EdgeV2)
    }

    pub(super) fn markets_for_economic_revision(&self, revision: EconomicOpening) -> &Arc<MarketInputs> {
        match revision {
            EconomicOpening::Legacy => &self.legacy_markets,
            EconomicOpening::EquipmentWorks1900V1 | EconomicOpening::ParisClichyEquipment1900V1 => unreachable!("retired V1 must be rejected before choosing market anchor"),
            _ => &self.markets,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn opening_with_economic_revision(&self, source_id: &str, place: Option<&str>, prologue: Option<Prologue>,
        health: Option<wwo_character_core::OpeningHealth>, version: Option<u32>, office: bool,
        saved_ledger: Option<&Ledger>, market_layout: MarketLayout, player_cash_bonus: i64,
        economic_opening: EconomicOpening, military_grid_topology: GridTopology) -> io::Result<InitialWorld> {
        if matches!(economic_opening, EconomicOpening::EquipmentWorks1900V1 | EconomicOpening::ParisClichyEquipment1900V1) {
            return Err(invalid("retired industrial V1 opening: restore with the preserved V1 candidate, not V2"));
        }
        if !economic_opening.matches_revision(self.industrial_revision) {
            return Err(invalid("historical industry scenario differs from saved economic opening"));
        }
        let requested = version.unwrap_or(1);
        let sources = if requested == self.historical_population.version() {
            &self.world
        } else {
            let archived = self.archived_population_worlds.get(&requested).ok_or_else(|| io::Error::new(
                io::ErrorKind::NotFound, format!("historical population version {requested} is absent from the runtime catalogue"),
            ))?;
            if let Some(sources) = archived.get() {
                sources
            } else {
                let opening = HistoricalOpening::load(&self.population_assets, requested, &self.populations,
                    |id| self.world.polities.contains_key(id), |place| {
                        self.world.opening_parent_at(place).or_else(|| self.world.dated_place_jurisdiction(place))
                    })?;
                archived.get_or_init(|| Arc::new(WorldSources {
                    historical_population: Some(Arc::new(opening)),
                    ..self.world.as_ref().clone()
                }))
            }
        };
        let transport = Operations::restore(sources, 0, OperationsState::default())?;
        let political = sources.polities.get(source_id).ok_or_else(|| invalid("unknown opening polity"))?;
        let appointment = office.then(|| self.organization_directory.governments.for_polity(&political.runtime_id())
            .map(str::to_owned).ok_or_else(|| invalid("unknown opening government"))).transpose()?;
        let historical = office && super::organization_registration::historical_offices()?.iter().any(|o| o.polity == source_id);
        let mut player_origin = if historical {
            // Materializing the historical roster uses a resident from the shared opening.
            // The selected incumbent takes control before this world is exposed to the host.
            Arc::new(sources.people.values().next().cloned().ok_or_else(|| invalid("opening resident register is empty"))?)
        } else if office {
            let seat = self.opening_sites(source_id).iter().find(|site| site.unavailable.is_none()).map(|s| s.id.as_str())
                .or_else(|| transport.network().capital_node(source_id))
                .or_else(|| sources.places.keys().find(|id| sources.place_polity(id).is_some_and(|p| p.id==source_id)).map(String::as_str))
                .map(str::to_owned).unwrap_or_else(|| format!("place:government_seat_{source_id}"));
            let id=format!("person:opening_envoy_{source_id}");
            Arc::new(OpeningPerson {claim_id:format!("formal_population_claim:{id}"),id,
                opening_source_id:source_id.into(),polity_id:political.runtime_id(),place_id:seat,birth_year:1870})
        } else {
            let default = self.opening_people.get(source_id).ok_or_else(|| invalid("unknown formal opening"))?;
            match place.filter(|&place| place != default.place_id) {
                Some(place) if self.opening_sites(source_id).iter().any(|site| site.id == place) =>
                    Arc::new(OpeningPerson { place_id: place.to_owned(), ..default.as_ref().clone() }),
                Some(_) => return Err(invalid("开局地点不属于所选政治实体。")),
                None => Arc::clone(default),
            }
        };
        let player = player_origin.id.clone();
        let development = prologue.map(|opening| {
            opening.build_with_health(self.opening_language(source_id), health).map_err(io::Error::other)
        }).transpose()?;
        if let Some(development) = &development {
            Arc::make_mut(&mut player_origin).birth_year = development.birth_year();
        }
        let extra = (!self.world.people.contains_key(&player)).then_some(player_origin.as_ref());
        let mut ledger = Ledger::initialize_people(self.residents.iter().map(|(person, &cash)| (person.as_str(), cash))
            .chain(extra.into_iter().map(|person| (person.id.as_str(), self.opening_cash))).map(|(person, cash)| {
            let cash = prologue.filter(|_| person == player)
                .map_or(cash, |opening| opening.family.opening_cash(cash).saturating_add(player_cash_bonus));
            (person, cash)
        }))?;
        self.work.open_accounts(&mut ledger)?;
        self.enterprise_opening.open_industry_accounts(&mut ledger)?;
        ledger.ensure_transport_account()?;
        let mut population = if version.is_some() {
            Population::initialize_historical(&self.populations, Arc::clone(
                sources.historical_population.as_ref().expect("loaded historical opening"),
            ))
        } else {
            Population::initialize(self.populations.clone())
        };
        population.qing_lighting_basket = economic_opening.joint_industry_rules();
        let mut identities = BTreeMap::new();
        let residents = self.world.people.values().filter(|person| person.id != player);
        for person in residents.chain(std::iter::once(player_origin.as_ref())) {
            let parent = sources.polity_population_bindings.get(&person.opening_source_id).map(String::as_str).unwrap_or(person.opening_source_id.as_str());
            let unit = if person.id == player && office && !historical {
                let residence = opening_residence(sources,transport.network(),&population,&person.place_id)
                    .filter(|pool| population.parent_unit(pool)==Some(parent) && population.unclassified(pool).unwrap_or(0)>0)
                    .map(str::to_owned).or_else(|| (population.unclassified(parent).unwrap_or(0)>0).then(||parent.to_owned()))
                    .or_else(||population.partitions(parent).find(|(id,_,_)|population.unclassified(id).unwrap_or(0)>0).map(|(id,_,_)|id.to_owned()));
                residence.unwrap_or_else(||population.add_opening_avatar_pool(source_id))
            } else if person.id == player && !historical && self.opening_people.get(source_id).is_some_and(|p| p.place_id != person.place_id) {
                opening_residence(sources, transport.network(), &population, &person.place_id)
                    .filter(|unit| population.parent_unit(unit) == Some(parent))
                    .ok_or_else(|| invalid("出生地没有有效的正式人口归属。"))?.to_owned()
            } else {
                population.partition_at(&person.place_id).unwrap_or(parent).to_owned()
            };
            population.claim(&person.id, &unit)?;
            let year = development.as_ref().filter(|_| person.id == player).map_or(person.birth_year, |player| player.birth_year());
            let identity = if person.id == player && office && !historical {
                formal_character::Identity::new(i64::from(year), avatar_name(source_id).into(),
                    "generated_simulation_assumption".into(), true)
            } else { formal_character::opening_identity(year) }.map_err(io::Error::other)?;
            identities.insert(person.id.clone(), identity);
        }
        let opening_avatar_pool = if office && !historical {
            population.unit_for_person(&player).map(str::to_owned)
        } else { None };
        let avatar_office = appointment.as_deref().filter(|id| !historical && !self.organization_directory.rows.contains_key(*id))
            .map(|id| super::organization_registration::Organization::avatar_office(id, &political.name_zh,
                &player_origin.place_id, opening_avatar_pool.as_deref().unwrap_or(source_id)));
        population.seed_opening_demography()?;
        let mut character = match development {
            Some(development) => formal_character::opening_with_prologue(&player, &identities, development),
            None => formal_character::opening_profile(&player, &identities, 0, ""),
        }.map_err(io::Error::other)?;
        if office && !historical {
            self.activities.register_office_languages(&mut character.system, &player, source_id)?;
            character.refresh_player(&player).map_err(io::Error::other)?;
        }
        let mut work = WorkState::default();
        work.book_automatic(&self.work, GameClock::default(), |person| {
            if person == player { Some(player_origin.place_id.as_str()) }
            else { self.world.people.get(person).map(|row| row.place_id.as_str()) }
        });
        let written_job_notice = prologue.is_some() && self.activities.written_job_notices.get(source_id).is_some_and(|job| {
            self.work.jobs(&player, Some(player_origin.place_id.as_str()), 0).any(|row| row.id == *job)
        });
        let fixed_market_supply = version.is_some_and(|version| version >= 5);
        let market_seed = if fixed_market_supply { &self.market_opening_population } else { population.totals() };
        let macro_economy = MacroEconomy::initialize(Arc::clone(self.markets_for_economic_revision(economic_opening)), market_seed);
        let mut world = InitialWorld {
            market_layout,
            native_opening: Arc::new(Value::Null),
            economic_opening,
            district_resources: Arc::clone(match economic_opening {
                EconomicOpening::Legacy => &self.legacy_district_resources,
                EconomicOpening::EquipmentWorks1900V1 | EconomicOpening::ParisClichyEquipment1900V1 => unreachable!("retired V1 must be rejected before choosing resource anchor"),
                _ => &self.district_resources,
            }),
            ai_calendar: Arc::clone(&self.ai_calendar),
            technology: super::tech::TechnologySystem::opening(Arc::clone(&self.technology_catalog)),
            technology_v2: super::technology_v2::HostTechnology::opening(sources)?,
            administrative_opening: Arc::clone(&self.administrative_opening),
            administrative_state: Arc::clone(&self.administrative_opening.initial),
            administrative_markets: None,
            administrative_market_book: None,
            market_quotes: Default::default(),
            organization_directory: Arc::clone(&self.organization_directory),
            organization_members: OrganizationMembers::default(),
            regime: Default::default(),
            finance: Default::default(),
            diplomacy: super::organization_diplomacy::Diplomacy::opening(&self.organization_directory)?,
            historical_events: super::events::EventBook::open()?,
            dynamic_crises: Default::default(),
            telegraph: Default::default(),
            character_actions: Default::default(),
            negotiations: Default::default(),
            runtime_organizations: BTreeMap::new(),
            activity: OrganizationActivity::default(),
            counters: CounterBook::default(),
            sources: Arc::clone(sources),
            clock: GameClock::default(),
            #[cfg(test)]
            crop_day_offset: 0,
            pending_day_start: None,
            p114_committed_day: 0,
            intraday: Default::default(),
            player,
            player_origin,
            opening_source: source_id.to_owned(),
            opening_appointment: appointment,
            opening_avatar_pool,
            avatar_office,
            identities,
            runtime_people: BTreeMap::new(),
            population,
            macro_economy,
            character,
            character_engine: Default::default(),
            ledger,
            estates: Default::default(),
            holdings: BTreeMap::new(),
            next_living_record: 1,
            settled_purchase_requests: BTreeMap::new(),
            work_opening: Arc::clone(&self.work),
            work,
            wages: WageClaims::initialize(),
            enterprise_opening: Arc::clone(&self.enterprise_opening),
            enterprises: Enterprises::initialize(&self.enterprise_opening, 0),
            livelihood: Livelihood::default(),
            households: Households::default(),
            travel: travel_live::TravelState::default(),
            migration: migration::MigrationState::default(),
            transport,
            freight: freight::FreightBook::default(),
            homes: BTreeMap::new(),
            service: ServiceRoster::default(),
            activities: Arc::clone(&self.activities),
            player_day: PlayerDay {
                written_job_notice,
                ..PlayerDay::default()
            },
            military_grid_topology,
            land_battle: None,
            org_registry: Default::default(),
            armies: Default::default(),
            resource_hoards: Default::default(),
            resource_clues: Default::default(),
            navy: super::navy::NavyBook::opening()?,
            land_battle_history: Vec::new(),
            retired_land_battles: Default::default(),
            parcel_revision: super::next_parcel_revision(),
        };
        world.refresh_transport_technology();
        if world.economic_opening.industry_assam() {
            world.prepare_assam_opening();
        }
        world.refresh_administrative_markets();
        world.validate_baku_binding()?;
        self.open_market_industry(&mut world, saved_ledger)?;
        if world.economic_opening.industry_assam() && saved_ledger.is_some() {
            // Recover the identical subscription roster before using the
            // final catchments. The saved shelves and wallets arrive later.
            world.administrative_market_book = None;
            world.refresh_administrative_markets();
        }
        // Market subscriptions replace the directory. Seed governance from
        // the same set of firms used by the ledger and the AI calendar.
        world.seed_opening_org_registry()?;
        world.seed_enterprise_technology();
        world.restore_production_methods(None)?;
        if saved_ledger.is_none() {
            // Keep the historical opening basket even if retail habits change.
            // Named residents already received their personal endowments above.
            let named = world.population.named_counts().clone();
            let local = world.opening_economic_inputs(&named);
            let book = world.administrative_market_book.as_ref().expect("opening catchments");
            let mut subscriptions = BTreeMap::<String, BTreeSet<String>>::new();
            for (plant, _) in world.industrial_plants().filter(|(plant, _)| plant.is_market_opening()) {
                let domestic = &world.macro_economy.markets()[&plant.polity].id;
                let center = book.plant_market(plant, domestic).unwrap_or(domestic);
                subscriptions.entry(center.to_owned()).or_default().extend(plant.inputs.keys().cloned());
            }
            world.macro_economy.open_workshop_stocks(&local, &subscriptions);
            let balances = if world.economic_opening.industry_assam() {
                let mut cash = local.iter().map(|(center, inputs)| {
                    Ok((center.clone(), world.macro_economy.local[center].opening_cash(inputs)?))
                }).collect::<io::Result<BTreeMap<_,_>>>()?;
                let committed = world.opening_material_claims()?;
                world.macro_economy.open_assam_parent_harvest(&local, &committed);
                world.split_assam_opening(&mut cash)?;
                Some(cash)
            } else { None };
            world.refresh_administrative_markets();
            for (center, inputs) in local {
                let market = world.macro_economy.local.get_mut(&center)
                    .ok_or_else(|| invalid("missing opening household market"))?;
                if let Some(cash) = &balances {
                    market.post_opening_cash(&mut world.ledger, &center, cash[&center])?;
                } else {
                    market.open_household_cash(&mut world.ledger, &center, &inputs)?;
                }
            }
        }
        if world.economic_opening.industry_assam() && !world.assam_markets_bound() {
            return Err(invalid("missing Assam Oil catchment"));
        }
        if world.economic_opening.industry_amazon() && !world.amazon_markets_bound() {
            return Err(invalid("missing Amazon regional warehouse"));
        }
        if saved_ledger.is_none() {
            // Prologue choices are dynamic. Compare them to the same neutral
            // versioned opening that will be available on another machine.
            world.native_opening = if prologue.is_some() {
                self.opening_with_economic_revision(source_id, place, None, None, version, office,
                    None, market_layout, 0, economic_opening, military_grid_topology)?.native_opening
            } else {
                // Write explicit IDs for every site. A pre-P76 delta must
                // leave the component absent, including for runtime workshops.
                let mut neutral = world.snapshot();
                neutral.as_object_mut().unwrap().remove("production_methods");
                // Preserve the absence of this field when overlaying a pre-registry
                // slot; its ArmyBook column is migrated on the restore candidate.
                neutral.as_object_mut().unwrap().remove("org_registry");
                // Persist district and commodity IDs even when stock is unchanged.
                neutral.as_object_mut().unwrap().remove("minerals");
                neutral.as_object_mut().unwrap().remove("mineral_version");
                Arc::new(crate::formal_save::delta::prepare(neutral, market_layout)?)
            };
        }
        Ok(world)
    }

    fn open_market_industry(&self, world: &mut InitialWorld, saved: Option<&Ledger>) -> io::Result<()> {
        // Reconstruct the opening roster before restoring later population and stocks.
        // Older slots without subscriptions retain their original firms and balances.
        if saved.is_some_and(|ledger| !EnterpriseOpening::has_market_subscriptions(ledger)) {
            return Ok(());
        }
        let inputs = world.opening_economic_inputs(&BTreeMap::new());
        let book = world.administrative_market_book.as_ref().expect("opening market book");
        if self.industrial_revision.joint_industry_rules() || matches!(self.industrial_revision,
            EconomicOpening::ParisClichy1900V1 | EconomicOpening::ParisClichyEquipment1900V2) {
            let plant = self.enterprise_opening.industry.get("firm:paris_clichy_1890")
                .ok_or_else(|| invalid("missing Paris electricity site"))?;
            let national = &world.macro_economy.markets()[&plant.polity].id;
            if !plant.is_historical_operation_only() ||
                book.plant_market(plant, national) != Some("market:center:place:paris") {
                return Err(invalid("Paris electricity site is outside its represented local catchment"));
            }
        }
        // An overlay does not displace previously paid opening subscriptions at its center.
        let occupied: BTreeSet<_> = self.enterprise_opening.industry.values()
            .filter(|p| !p.is_historical_operation_only()).map(|plant| {
            let domestic = &world.macro_economy.markets()[&plant.polity].id;
            book.plant_market(plant, domestic).unwrap_or(domestic)
        }).collect();
        let mut pools = BTreeMap::new();
        for (pool, residents) in world.population.resident_pools() {
            if let Some(center) = book.pool_markets.get(pool).filter(|_| residents > 0) {
                let best = pools.entry(center).or_insert((residents, pool));
                if residents > best.0 { *best = (residents, pool); }
            }
        }
        let districts: BTreeMap<String, crate::administrative::AdminId> = serde_json::from_slice(
            include_bytes!("../../../../data/world_map/historical/admin_id_registry.json"))?;
        let names: BTreeMap<_, _> = districts.iter().map(|(name, &id)| (id, name.as_str())).collect();
        let mut plants = Vec::new();
        for (center, node) in &book.nodes {
            if node.population.residents == 0 || occupied.contains(center.as_str()) { continue; }
            let Some(&(_, pool)) = pools.get(center) else { continue };
            let domestic = &world.macro_economy.markets()[&node.unit].id;
            let district = node.resources.districts.iter().map(|slot| slot.id)
                .chain(book.districts.iter().filter(|(_, (id, _))| id == center).map(|(&id, _)| id))
                // Unlocated households can have a domestic market while all
                // physical deposits belong to nearby cities. Use the registered
                // polity district for processing only, never for extraction.
                .next().or_else(|| districts.get(&format!("political_unit_fallback:{}", node.unit)).copied());
            let Some(district) = district else { continue };
            // The economic roster includes units outside their political validity dates.
            let label = world.sources.polities.get(&node.unit).map_or("地方", |p| p.name_zh.as_str());
            for plant in EnterpriseOpening::market_plants(&world.macro_economy, center, &inputs[center],
                &node.resources, pool, district, &names, label)? {
                let resolved = book.plant_market(&plant, domestic);
                if resolved != Some(center.as_str()) {
                    return Err(invalid(format!(
                        "industrial catchment differs for {}: expected={center} actual={resolved:?} district={}({}) admin={:?} resource={:?} pool={pool} workforce={:?}",
                        plant.firm(), plant.district, plant.district_id.index(),
                        book.districts.get(&plant.district_id).map(|d| &d.0),
                        book.resource_centers.get(&plant.district_id), book.pool_markets.get(pool))));
                }
                plants.push((center.as_str(), plant));
            }
        }
        if plants.is_empty() { return Ok(()); }
        let opening = self.enterprise_opening.with_market_plants(
            plants, &mut world.macro_economy, &mut world.ledger, saved)?;
        // The AI calendar enumerates registered industrial firms and their investors.
        let directory = OrganizationDirectory::load(&world.sources, &load_map()?.cities, &self.populations,
            self.markets_for_economic_revision(world.economic_opening),
            world.transport.network(), &districts, &world.administrative_opening, &opening)?;
        world.ai_calendar = Arc::new(super::ai::Calendar::open(&directory, &world.sources,
            &world.administrative_opening, &opening.city_models)?);
        world.organization_directory = Arc::new(directory);
        world.enterprise_opening = Arc::new(opening);
        if saved.is_none() { world.refresh_administrative_markets(); }
        Ok(())
    }
}

impl InitialWorld {
    pub(crate) fn validate_baku_binding(&self) -> io::Result<()> {
        if self.economic_opening.donbas_rail() && !self.donbas_markets_bound() {
            return Err(invalid("missing Kharkov or Yuzovka workforce, stock or freight binding"));
        }
        if self.economic_opening.industry_works() && !self.langkat_markets_bound() {
            return Err(invalid("missing Langkat oil markets or transport"));
        }
        if self.economic_opening.rangoon_opening() && !self.rangoon_markets_bound() {
            return Err(invalid("missing Burma oil markets or transport"));
        }
        if self.economic_opening.chemnitz_opening() && !self.chemnitz_market_bound() {
            return Err(invalid("Hartmann requires the Saxon census share and Chemnitz rail market"));
        }
        if self.economic_opening.black_sea_opening() && !self.batum_market_bound() {
            return Err(invalid("Batum requires the Kutais census share and co-located freight market"));
        }
        if !self.economic_opening.baku_rail() { return Ok(()); }
        let fail = || invalid("Branobel requires the Baku workforce, market and freight station");
        let plant = self.enterprise_opening.industry.get("firm:branobel").ok_or_else(fail)?;
        let place = "place:baku";
        let center = "market:center:place:baku";
        if self.economic_opening.industry_baku_works() {
            let works = self.enterprise_opening.industry.get("firm:baku_eisenschmidt")
                .ok_or_else(|| invalid("missing Eisenschmidt works"))?;
            if !works.eisenschmidt_site() || works.district_id != plant.district_id
                || works.labor_pool != plant.labor_pool || self.credit_center(works)? != center
                || works.account() == plant.account() || works.organization() == plant.organization() {
                return Err(invalid("invalid Baku machine works district, warehouse or proprietor"));
            }
        }
        if self.market_layout != MarketLayout::Wave1 || plant.firm() != "firm:branobel"
            || self.market_unit_for_population(&plant.labor_pool) != Some("russian_empire")
            || self.credit_center(plant)? != center
            || self.macro_economy.local.get(center).is_none_or(|m| m.unit != "russian_empire")
            || self.transport.freight_terminal(place) != Some(place)
            || self.transport.freight_unit(place) != Some("russian_empire")
            || self.transport.freight_station(place).is_none()
            || self.transport.network().node_coordinates(place) != Some([49.89201, 40.37767])
        { return Err(fail()); }
        Ok(())
    }

    fn opening_material_claims(&self) -> io::Result<BTreeMap<String, BTreeMap<String, f64>>> {
        let mut committed = BTreeMap::<String, BTreeMap<String, f64>>::new();
        let markets = self.administrative_market_book.as_ref().ok_or_else(|| invalid("missing harvest market book"))?;
        for (plant, _) in self.industrial_plants() {
            let domestic = &self.macro_economy.markets()[&plant.polity].id;
            let center = markets.plant_market(plant, domestic).unwrap_or(domestic);
            let stock = committed.entry(center.to_owned()).or_default();
            for (good, &milli) in plant.initial_materials() {
                *stock.entry(good.clone()).or_default() += milli as f64 / 1000.;
            }
        }
        Ok(committed)
    }

    fn settle_opening_carry_and_capital(&mut self) -> io::Result<()> {
        let managed = self.population.named_counts().clone();
        let mut inputs = self.opening_economic_inputs(&managed);
        let committed = self.opening_material_claims()?;
        self.macro_economy.open_previous_harvest(&inputs, &committed);
        self.allocate_opening_levies()?;
        let book = self.administrative_market_book.as_ref().ok_or_else(|| invalid("missing opening market book"))?;
        let public: BTreeSet<_> = self.organizations()
            .filter(|o| o.kind == super::organization_registration::OrganizationKind::Government)
            .filter_map(|o| o.account.as_deref()).collect();
        let mut plans = BTreeMap::<String, Vec<(String, i64)>>::new();
        for (plant, _) in self.industrial_plants() {
            let national = &self.macro_economy.markets()[&plant.polity].id;
            if plant.requires_still_market() && book.plant_market(plant, national).is_none() { continue; }
            let center = book.plant_market(plant, national).unwrap_or(national);
            let balance = self.ledger.default_account(&plant.firm())
                .ok_or_else(|| invalid("opening plant lacks its working account"))?;
            // Local proprietors receive these firms' actual dividends; they
            // cannot subscribe on behalf of governments or a different owner.
            if public.contains(balance.account_id) || self.enterprises.equity.contains_key(&plant.organization()) { continue; }
            let target = plant.opening_working_target(&self.macro_economy, center)?;
            plans.entry(center.into()).or_default().push((balance.account_id.into(),
                (target - balance.available).max(0)));
        }
        self.macro_economy.allocate_opening_savings(plans, &mut self.ledger)?;
        self.allocate_opening_currency_stock(&inputs)?;
        self.capitalize_opening_banks()?;
        self.macro_economy.refresh_opening_wallets(&self.ledger)?;
        self.check_opening_institution_cash()?;
        let residential_power = self.administrative_market_book.as_ref()
            .filter(|_| self.economic_opening.railway_works_opening())
            .map_or(0, |book| self.clichy_connections(book));
        // Reprice only the first retail requisitions, after physical
        // endowments, capital subscriptions and cash have been established.
        self.apply_indies_lighting(&mut inputs);
        self.apply_raj_lighting(&mut inputs);
        self.apply_clichy_minutes(&mut inputs);
        self.macro_economy.open_carried_retail_orders(&inputs, &mut self.ledger, residential_power)?;
        self.refresh_administrative_markets();
        Ok(())
    }

    fn allocate_opening_currency_stock(&mut self, people: &BTreeMap<String, crate::formal_macro::LocalInputs>) -> io::Result<()> {
        // Build legal accounts' individual operating targets before allocating a finite national pool.
        let mut goals = BTreeMap::<String,BTreeMap<String,(i64,i64)>>::new();
        let mut record = |unit: &str, account: &str, target: i64, cash: i64| -> io::Result<()> {
            let entry = goals.entry(unit.to_owned()).or_default().entry(account.to_owned()).or_insert((0,cash));
            entry.0 = entry.0.checked_add(target).filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("opening capital target exceeds account limit"))?;
            Ok(())
        };
        let turnover = self.macro_economy.opening_turnover();
        let circulation = self.macro_economy.opening_cash_by_unit(&self.ledger)?;
        let mut public_outgoings = BTreeMap::<String,i128>::new();
        for (id, army) in self.armies() {
            if army.strength == 0 || self.military_organization(&army.organization)
                .and_then(|row| row.parent()).is_none() { continue; }
            let job=crate::formal_work::Job::volunteer(id,&army.government,&army.recruiting_place,army.strength)?;
            *public_outgoings.entry(army.government.clone()).or_default() += i128::from(job.hours) * i128::from(job.wage_per_hour);
        }
        for person in self.named_people() {
            if let (Some(government),Some(ration))=(self.regime_office_for(person),self.official_food_allowance(person)) {
                *public_outgoings.entry(government.to_owned()).or_default() += i128::from(ration);
            }
        }
        let mut sales = BTreeMap::<String,i128>::new();
        for (id, n) in &self.macro_economy.local {
            *sales.entry(n.unit.clone()).or_default() += i128::from(turnover[id]);
        }
        let mut fiscal = BTreeMap::<(String,String),i128>::new();
        for (unit, daily) in sales {
            let shares = self.jurisdiction_shares(&unit,None,true);
            let total = shares.values().copied().map(i128::from).sum::<i128>();
            if total == 0 { continue; }
            for (owner,weight) in shares {
                let Some(owner) = owner else {continue};
                let Some(rates) = self.tax_rates(&owner) else {continue};
                // The treasury's initial funds are a balance, not a new tax on households.
                let tax_float = daily * 90 * i128::from(rates.domestic_bp) / 10_000;
                let jurisdiction = tax_float.max(i128::from(circulation[&unit]) / 20) * i128::from(weight) / total;
                fiscal.insert((unit.clone(),owner),jurisdiction);
            }
        }
        // Charge the establishment's home, not the first foreign jurisdiction
        // that happens to remit a share to the same treasury.
        for (owner, per_day) in public_outgoings {
            let Some(unit) = self.political_organization(&owner)
                .and_then(|org| org.opening_polity_id.as_deref())
                .and_then(|polity| polity.strip_prefix("state:"))
                .and_then(|polity| self.sources.polity_population_bindings().get(polity))
                .filter(|unit| circulation.contains_key(*unit)) else { continue };
            let goal = fiscal.entry((unit.clone(),owner)).or_default();
            *goal = (*goal).max(90 * per_day);
        }
        for ((unit,owner),goal) in fiscal {
            let amount = i64::try_from(goal).map_err(|_| invalid("opening treasury target overflow"))?;
            let account = self.ledger.treasury_account(&owner)?;
            let cash = self.ledger.opening_cash_available(&account)?;
            record(&unit,&account,amount,cash)?;
        }
        let book = self.administrative_market_book.as_ref().ok_or_else(||invalid("missing opening market book"))?;
        for (plant,_) in self.industrial_plants() {
            let national = &self.macro_economy.markets()[&plant.polity].id;
            if plant.requires_still_market() && book.plant_market(plant, national).is_none() { continue; }
            let center = book.plant_market(plant,national).unwrap_or(national);
            let account = self.ledger.default_account(&plant.firm()).ok_or_else(|| invalid("missing opening plant owner"))?;
            let working = plant.opening_working_target(&self.macro_economy,center)?;
            record(&plant.polity,account.account_id,working,account.available)?;
        }
        // A shared owner's existing cash can cover a claim only once across all jurisdictions.
        let mut prior = BTreeMap::new();
        let claims = goals.into_iter().map(|(u,rows)| (u,rows.into_iter().map(|(a,(target,cash))| {
            let unused = prior.entry(a.clone()).or_insert(cash);
            let funded = target.min(*unused);
            *unused -= funded;
            (a,target-funded)
        }).collect())).collect();
        self.macro_economy.open_currency_stock(&mut self.ledger, &turnover, &claims, people)
    }

    pub(super) fn bind_historical_officer(&mut self) -> io::Result<bool> {
        if self.opening_appointment.is_none() { return Ok(false); }
        let Some(office) = super::organization_registration::historical_offices()?.iter().find(|o| o.polity==self.opening_source()) else { return Ok(false); };
        let row=self.runtime_people.get(office.person).ok_or_else(||invalid("opening officeholder is missing from the resident register"))?;
        let mut origin=row.origin.clone();
        origin.opening_source_id=self.opening_source.clone();
        origin.polity_id=self.sources.polities[&self.opening_source].runtime_id();
        self.player=origin.id.clone();
        self.player_origin=Arc::new(origin);
        Ok(true)
    }
}
#[test]
fn batch3_industrial_versions_are_not_interchangeable() {
    let variants = [(false,false), (true,false), (false,true), (true,true)];
    for (paris,equipment) in variants {
        let version = EconomicOpening::from_industrial_options(paris,equipment);
        let bytes = serde_json::to_vec(&version).unwrap();
        let same: EconomicOpening = serde_json::from_slice(&bytes).unwrap();
        for (p,e) in variants { assert_eq!(same.matches_industrial_options(p,e), (p,e)==(paris,equipment)); }
    }
    assert!(EconomicOpening::Legacy.matches_industrial_options(false,false));
    assert!(!EconomicOpening::Legacy.matches_industrial_options(false,true));
    // Preserve both pre-fix discriminants, but never select their opening
    // basis via the V2 constructor (including an otherwise matching option).
    for retired in [EconomicOpening::EquipmentWorks1900V1, EconomicOpening::ParisClichyEquipment1900V1] {
        let bytes = serde_json::to_vec(&retired).unwrap();
        let saved: EconomicOpening = serde_json::from_slice(&bytes).unwrap();
        assert!(saved == retired);
        for (p,e) in variants { assert!(!saved.matches_industrial_options(p,e)); }
    }
    assert!(EconomicOpening::from_industrial_options(false,true) == EconomicOpening::EquipmentWorks1900V2);
    assert!(EconomicOpening::from_industrial_options(true,true) == EconomicOpening::ParisClichyEquipment1900V2);
    assert!(EconomicOpening::from_industrial_options(true,false) == EconomicOpening::ParisClichy1900V1);
}

#[test]
#[ignore = "requires the regional atlas; full normal/equipment V2 opening-stock and save control"]
fn batch3_equipment_v2_conserves_normal_opening_stocks() -> io::Result<()> {
    use std::collections::BTreeMap;
    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let shelves = |w: &InitialWorld| w.macro_economy.local.iter().flat_map(|(id, node)|
        node.goods.iter().map(move |(good, stock)| ((id.clone(),good.clone()),stock.inventory.to_bits())))
        .collect::<BTreeMap<_,_>>();
    let domestic = |w: &InitialWorld| w.macro_economy.markets().iter().flat_map(|(id, m)|
        m.commodities.iter().map(move |(good, stock)| ((id.clone(),good.clone()),stock.inventory.to_bits())))
        .collect::<BTreeMap<_,_>>();
    let prepaid = |w: &InitialWorld| w.industrial_plants().map(|(plant, made)|
        (plant.site(), (made, plant.inputs.keys().map(|good|
            (good.clone(), w.enterprises.opening_balance(plant,good))).collect::<BTreeMap<_,_>>())))
        .collect::<BTreeMap<_,_>>();
    let totals = |w:&InitialWorld| ["machinery","natural_rubber","railway_equipment"].map(|good|
        w.macro_economy.markets().values().map(|m| m.commodities[good].inventory).sum::<f64>());
    // Release each heavy independent opening before constructing the next.
    let (old_shelves,old_domestic,old_prepaid,old_totals) = {
        let bootstrap = WorldBootstrap::load_from_with_water_geometry(&data,&water)?;
        let w = bootstrap.create("country_fra")?;
        assert!(w.economic_opening == EconomicOpening::BatchX);
        (shelves(&w),domestic(&w),prepaid(&w),totals(&w))
    };
    let revised = WorldBootstrap::load_registered_equipment_candidate(&data,&water)?;
    let w = revised.create("country_fra")?;
    assert!(w.economic_opening == EconomicOpening::EquipmentWorks1900V2);
    let new_totals = totals(&w);
    eprintln!("B3 V2 original/new stock units (machine, rubber, rail): {old_totals:?} / {new_totals:?}");
    assert_eq!(old_shelves,shelves(&w),"all physical opening shelves must retain the original estimate");
    assert_eq!(old_domestic,domestic(&w),"national opening stocks must equal the same physical basis");
    assert_eq!(old_prepaid,prepaid(&w),"paid plant materials and facility identity cannot be silently reallocated");
    assert_eq!(w.ledger.cash_difference_centimes(),0);
    // V1 must fail before hydration of omitted stock fields. A legitimate
    // V2 save instead hydrates the very same corrected neutral anchor.
    let snap = w.snapshot();
    drop(w);
    assert!(revised.restore_using_opening(serde_json::from_value(snap.clone())?,None,None,
        EconomicOpening::EquipmentWorks1900V1).is_err());
    let restored = revised.restore_using_opening(serde_json::from_value(snap)?,None,None,
        EconomicOpening::EquipmentWorks1900V2)?;
    assert_eq!(old_shelves,shelves(&restored));
    assert_eq!(old_domestic,domestic(&restored));
    assert_eq!(old_prepaid,prepaid(&restored));
    assert_eq!(restored.ledger.cash_difference_centimes(),0);
    eprintln!("B3 V2 exact opening and restore: {} local rows, {} national rows, {} paid sites",
        old_shelves.len(), old_domestic.len(), old_prepaid.len());
    Ok(())
}

#[test]
fn batch3_clichy_nameplate_is_not_inventory() {
    let sample: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../data/world_map/historical/industrial_paris_clichy_v1.json"
    )).unwrap();
    let site = &sample["sites"][0];
    let pm = crate::tech_pm::catalog().method("thermal_power").unwrap().batch(100);
    let lots = site["daily_capacity"].as_u64().unwrap();
    let delivered_upper = lots * u64::from(pm.outputs_milli["electricity_service"]);
    assert_eq!(delivered_upper, 600); // milli-MWh, also kWh.
    assert!(delivered_upper <= 80 * u64::from(pm.hours_per_worker));
    assert_eq!(u64::from(pm.inputs_milli["coal"]) * lots, 500);
    assert_eq!(u64::from(pm.inputs_milli["cement"]) * lots, 10);
    assert_eq!(site["opening_stock_milli"], serde_json::json!({}));
    assert!(site.get("crew_from_unclassified").is_none());
}

#[test]
#[ignore = "requires WWO_DATA_DIR with atlas and water geometry; intended for bounded batch 3"]
fn batch3_paris_clichy_isolated_installation_and_save() {
    let data = crate::formal_population::default_data_directory().unwrap();
    let water = data.join("worldcrs84quad-15s-v2-hydrology").join("water-geometry.qwg");
    let base = WorldBootstrap::load_from_with_water_geometry(&data, &water).unwrap();
    let candidate = WorldBootstrap::load_paris_clichy_candidate(&data, &water).unwrap();
    let normal = base.create("country_fra").unwrap();
    let sample = candidate.create("country_fra").unwrap();
    assert!(normal.economic_opening == EconomicOpening::BatchX);
    assert!(sample.economic_opening == EconomicOpening::ParisClichy1900V1);
    let sites = |w: &InitialWorld| w.industrial_plants().map(|(p, _)| p.site()).collect::<BTreeSet<_>>();
    let normal_sites = sites(&normal);
    let mut added = sites(&sample);
    assert!(added.remove("site:paris_clichy_1890"));
    assert_eq!(added, normal_sites, "overlay must not displace paid subscriptions");
    let (plant, produced) = sample.industrial_plants().find(|(p, _)| p.is_historical_operation_only()).unwrap();
    let national = &sample.macro_economy.markets()[&plant.polity].id;
    assert_eq!(sample.administrative_market_book().unwrap().plant_market(plant, national), Some("market:center:place:paris"));
    assert_eq!(produced, 0);
    assert!(sample.installed_industrial_operation(&plant.firm(), &plant.site(), "thermal_power"));
    assert!(!sample.installed_industrial_operation(&plant.firm(), &plant.site(), "thermal_power.turbine"));
    assert!(!sample.installed_industrial_operation(&plant.firm(), "site:standard_oil_nj", "thermal_power"));
    assert!(!sample.technology_known_by(&plant.organization(), "electric_generators", 0));
    for firm in ["standard_oil_nj", "branobel"] {
        assert!(sample.installed_industrial_operation(&format!("firm:{firm}"), &format!("site:{firm}"), "oil_refinery"));
        assert!(!sample.installed_industrial_operation(&format!("firm:{firm}"), &format!("site:{firm}"), "oil_refinery.cracking"));
    }
    let (cash, authorized) = sample.ledger.cash_conservation();
    assert_eq!(cash, authorized);
    let snap = sample.snapshot();
    assert!(base.restore_using_opening(serde_json::from_value(snap.clone()).unwrap(), None, None,
        EconomicOpening::ParisClichy1900V1).is_err());
    assert!(candidate.restore_using_opening(serde_json::from_value(normal.snapshot()).unwrap(), None, None,
        EconomicOpening::BatchX).is_err());
    let restored = candidate.restore_using_opening(serde_json::from_value(snap).unwrap(), None, None,
        EconomicOpening::ParisClichy1900V1).unwrap();
    assert_eq!(restored.ledger.cash_conservation(), (cash, authorized));
    assert!(restored.installed_industrial_operation("firm:paris_clichy_1890", "site:paris_clichy_1890", "thermal_power"));
}

#[test]
#[ignore = "requires WWO_DATA_DIR with the installed regional atlas and water geometry"]
fn gui_enter_world_resolves_global_industrial_catchments() {
    use wwo_character_core::{Education, Family, Temperament, Youth};

    let data = crate::formal_population::default_data_directory().unwrap();
    let water = data.join("worldcrs84quad-15s-v2-hydrology").join("water-geometry.qwg");
    assert!(water.is_file(), "expected GUI hydrology: {}", water.display());
    let bootstrap = WorldBootstrap::load_from_with_water_geometry(&data, &water).unwrap();
    let districts = bootstrap.administrative_opening.market_regions.len();
    assert!(districts >= 8700, "expected the full GUI atlas, got {districts} districts");
    for (source, place) in [("qing_empire", "place:shanghai"), ("country_fra", "place:paris")] {
        let prologue = Prologue {
            age: 20, family: Family::Ordinary, education: Education::ReadingLessons,
            youth: Youth::Labor, temperament: Temperament::Practice,
        };
        // The same creation and final validation used by NativeSession's NewPlayer request.
        let world = bootstrap.create_at_with_prologue(source, place, prologue, None)
            .unwrap_or_else(|e| panic!("{source}/{place}: {e}"));
        assert_eq!(world.player_origin.place_id, place);
        let book = world.administrative_market_book().unwrap();
        assert_eq!(world.macro_economy.markets().len(), 151);
        let mut seeded = BTreeSet::new();
        let mut fallback_conflicts = 0;
        for (plant, _) in world.industrial_plants().filter(|(plant, _)| plant.is_market_opening()) {
            let domestic = &world.macro_economy.markets()[&plant.polity].id;
            let center = &book.pool_markets[&plant.labor_pool];
            assert_eq!(book.plant_market(plant, domestic), Some(center.as_str()), "{}", plant.firm());
            assert_eq!(book.nodes[center].unit, plant.polity);
            if plant.inputs.is_empty() {
                assert_eq!(book.resource_centers.get(&plant.district_id), Some(center));
            } else if plant.district.starts_with("political_unit_fallback:")
                && book.districts.get(&plant.district_id).is_some_and(|(admin, _)| admin != center)
            {
                fallback_conflicts += 1;
            }
            seeded.insert(center.as_str());
        }
        assert!(fallback_conflicts > 0, "atlas did not exercise a displaced fallback processor");
        assert!(seeded.contains("market:center:hub:united_states_1900:baltimore"));
        let (actual, authorized) = world.ledger.cash_conservation();
        assert_eq!(actual, authorized);
        println!("GUI {source}/{place}: districts={districts} units={} markets={} seeded={} fallback_conflicts={fallback_conflicts} cash_delta={}",
            world.macro_economy.markets().len(), book.nodes.len(), seeded.len(), actual - authorized);
    }
}

#[test]
fn household_opening_cash_funds_local_checkout_and_survives_native_restore() {
    use crate::formal_clock::MINUTES_PER_DAY;
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    let book = world.administrative_market_book().unwrap();
    let mut funded = BTreeSet::new();
    let mut opening = 0i128;
    for (id, local) in &world.macro_economy.local {
        let pop = &book.nodes[id].population;
        let wallets = world.ledger.household_wallets(id, 0).unwrap();
        let accounts = local.class_accounts.unwrap();
        let cash = wallets.map(|w| w.cash).iter().sum::<i64>();
        for (c, w) in wallets.iter().enumerate() {
            assert_eq!((w.available, w.income, w.producer_income), (w.cash, 0, 0));
            assert_eq!(w.cash > 0, pop.classes[c] > 0 && pop.background > 0, "{id} class {c}");
            assert_eq!(accounts[c].cash, w.cash as f64);
            assert_eq!(accounts[c].unpaid_income, Some(0.));
        }
        assert_eq!(local.household_cash, cash as f64);
        if cash > 0 { funded.insert(local.unit.clone()); }
        opening += i128::from(cash);
    }
    assert_eq!(funded.len(), 151);
    let (actual, authorized) = world.ledger.cash_conservation();
    assert_eq!(actual, authorized);
    println!("funded_polities={} catchments={} household_opening={opening} authorized={authorized}",
        funded.len(), book.nodes.len());
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let mut buyers = BTreeSet::new();
    for (id, local) in &world.macro_economy.local {
        let spent = local.class_accounts.unwrap().iter().map(|a| a.spending as i64).sum::<i64>();
        if spent == 0 { continue; }
        let receipt = world.ledger.payment(&format!("producer-receipts:retail:{id}:{MINUTES_PER_DAY}")).unwrap();
        assert_eq!(receipt.amount, spent);
        assert!(local.goods.keys().any(|g| local.funded_household_orders(g)[0] > 0.));
        buyers.insert(local.unit.clone());
    }
    println!("day=1 buying_polities={}", buyers.len());
    for unit in ["united_states_1900", "german_empire", "empire_of_japan"] {
        assert!(buyers.contains(unit));
    }
    let (actual, authorized) = world.ledger.cash_conservation();
    assert_eq!(actual, authorized);
    let saved = serde_json::to_vec(&world.snapshot()).unwrap();
    drop(world);
    let restored = bootstrap.restore_native(serde_json::from_slice(&saved).unwrap()).unwrap();
    assert_eq!(restored.ledger.cash_conservation(), (actual, authorized));
    assert!(serde_json::to_vec(&restored.snapshot()).unwrap() == saved);
}

#[test]
fn market_industry_opening_and_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    let book = world.administrative_market_book().unwrap();
    let mut historical = BTreeSet::new();
    let mut seeded = BTreeSet::new();
    let mut capital = BTreeMap::<&str, i64>::new();
    let mut original = MacroEconomy::initialize(Arc::clone(&bootstrap.markets), &bootstrap.market_opening_population);
    original.open_local(book.nodes.iter().map(|(id,n)| (id.as_str(), n.unit.as_str(), n.population.residents)));
    let mut recipes = BTreeMap::new();
    let mut polities = BTreeSet::new();
    for (plant, batches) in world.industrial_plants() {
        assert_eq!(batches, 0);
        let domestic = &world.macro_economy.markets()[&plant.polity].id;
        let center = book.plant_market(plant, domestic).unwrap_or(domestic);
        polities.insert(&plant.polity);
        if !plant.is_market_opening() {
            assert_eq!(Some(plant), bootstrap.enterprise_opening.industry.get(&plant.firm()));
            historical.insert(center);
            continue;
        }
        assert_eq!(world.organization(&plant.organization()).unwrap().firm, Some(plant.firm()));
        let balance = world.ledger.default_account(&plant.firm()).unwrap();
        assert!(balance.cash > 0);
        let mut amount = balance.cash;
        for good in plant.inputs.keys() {
            let milli = plant.remaining_material_milli(good);
            let stock = original.local[center].goods[good];
            let withdrawn = stock.inventory - world.macro_economy.local[center].goods[good].inventory;
            assert!((withdrawn * 1000. - milli as f64).abs() < 1e-6);
            if milli > 0 {
                // Opening publication sets local asks after the initial stock split.
                let ask = world.macro_economy.local[center].goods[good].price_centimes;
                let quote = original.retail_quote(&plant.polity, center, good, milli, ask).unwrap();
                assert!(world.ledger.has_payment(&format!("market_material:{}:{good}", plant.firm()),
                    &plant.account(), &format!("account:market_receipts:{domestic}"), quote.amount_centimes, "goods", center));
                amount += quote.amount_centimes;
            }
        }
        assert!(world.ledger.has_payment(&format!("market_subscription:{}", plant.firm()),
            &format!("account:market_receipts:{domestic}"), &plant.account(), amount, "equity_issue", center));
        *capital.entry(center).or_default() += amount;
        *recipes.entry(&plant.recipe).or_insert(0) += 1;
        seeded.insert(center);
    }
    let active: BTreeSet<_> = book.nodes.iter().filter(|(_, n)| n.population.residents > 0)
        .map(|(id, _)| id.as_str()).collect();
    let covered: BTreeSet<_> = historical.union(&seeded).copied().collect();
    println!("markets={} active={} historical={} seeded={} polities={} plants={} capital={} recipes={recipes:?}",
        book.nodes.len(), active.len(), historical.len(), seeded.len(), polities.len(),
        world.industrial_plants().count(), capital.values().sum::<i64>());
    assert!(seeded.is_disjoint(&historical) && seeded.is_subset(&active));
    assert!(active.is_subset(&covered), "uncovered: {:?}", active.difference(&covered).collect::<Vec<_>>());
    for (center, amount) in capital {
        let debit = original.local[center].producer_cash - world.macro_economy.local[center].producer_cash;
        assert!((debit - amount as f64).abs() < 1e-6, "{center}: {debit} != {amount}");
    }
    let (actual, authorized) = world.ledger.cash_conservation();
    assert_eq!(actual - authorized, 0);
    world.advance_migrated_domains(crate::formal_clock::MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let producing: BTreeSet<_> = world.industrial_plants()
        .filter(|(plant, batches)| plant.is_market_opening() && *batches > 0)
        .map(|(plant, _)| plant.polity.as_str()).collect();
    let continents: BTreeSet<_> = world.organizations().filter_map(|o| world.civic_organization(&o.id))
        .filter(|o| producing.contains(o.polity.as_str())).map(|o| o.continent.as_str()).collect();
    println!("day=1 producing_polities={} continents={continents:?}", producing.len());
    assert!(continents.len() >= 4);
    let saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(restored.enterprise_opening.industry, world.enterprise_opening.industry);
    assert!(restored.snapshot() == saved);
}

// The standard 30-day report prints only the largest price movers.
#[test]
#[ignore = "explicit 30-day cotton market comparison"]
fn opening_industry_cotton_30_days() {
    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    for _ in 0..30 {
        world.advance_migrated_domains(crate::formal_clock::MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    }
    let sample = world.market_debug_snapshot(None).unwrap();
    let cloth = &sample.global["cotton_cloth"];
    assert_eq!(sample.cash.conservation_difference, 0);
    assert!(cloth.funded_demand > 0.);
    println!("day={} industry={:?} cotton_cloth={cloth:?} unfilled_pct={:.4}",
        sample.day, sample.industry, 100. * cloth.unfilled_funded / cloth.funded_demand);
}

// Fictional names for generated residents. Historical officeholders use their registered identity.
fn avatar_name(polity: &str) -> &'static str {
    match polity {
        "haiti_1900" => "玛丽·约瑟夫",
        "kingdom_of_netherlands" => "扬·德弗里斯",
        "grand_duchy_of_luxembourg" => "保罗·韦伯",
        "kingdom_of_serbia" | "principality_of_montenegro" => "米兰·彼得罗维奇",
        "kingdom_of_greece" => "尼科斯·安德烈乌",
        "principality_of_bulgaria" => "伊万·彼得罗夫",
        "sweden_norway_union" => "卡尔·安德森",
        "republic_of_liberia" => "詹姆斯·科尔",
        "congo_free_state" => "卡隆吉",
        "ethiopian_empire" => "特斯法耶",
        "moroccan_sultanate" | "sultanate_of_muscat_oman" | "sultanate_of_zanzibar" => "赛义德·阿里",
        "ottoman_empire" => "哈桑",
        "emirate_of_afghanistan" | "persia_qajar" => "法里德",
        "korean_empire" => "金正洙",
        "kingdom_of_bhutan" => "多吉",
        "kingdom_of_nepal" => "拉姆·夏尔马",
        _ => "托马斯·里奥斯",
    }
}

fn opening_residence<'a>(
    sources: &'a WorldSources, network: &crate::transport::TransportNetwork, population: &'a Population, place: &str,
) -> Option<&'a str> {
    population.partition_at(place).or_else(|| {
        let parent = sources.population_unit_at(place).or_else(|| network.unit_at(place))
            .or_else(|| sources.opening_parent_at(place))?;
        population.residence_parent(parent)
    })
}

fn opening_sites(
    sources: &WorldSources, network: &crate::transport::TransportNetwork, totals: &BTreeMap<String, u64>,
    historical: &Arc<HistoricalOpening>, defaults: &BTreeMap<String, Arc<OpeningPerson>>,
) -> io::Result<BTreeMap<String, Vec<OpeningSite>>> {
    use crate::transport::NodeKind;
    let mut population = Population::initialize_historical(totals, Arc::clone(historical));
    for person in sources.people.values() {
        let root = &sources.polity_population_bindings[&person.opening_source_id];
        let unit = population.partition_at(&person.place_id).unwrap_or(root).to_owned();
        population.claim(&person.id, &unit)?;
    }
    let mut sites = BTreeMap::<String, Vec<OpeningSite>>::new();
    let capitals: BTreeMap<_, _> = sources.polities.keys().filter_map(|polity| Some((network.capital_node(polity)?, polity.as_str()))).collect();
    let ids: BTreeSet<_> = network.nodes().filter(|node| node.kind == NodeKind::City).map(|node| node.id.as_str())
        .chain(sources.places.keys().map(String::as_str).filter(|place| {
            !place.starts_with("place:port_") && network.node(place).is_none_or(|node| node.kind == NodeKind::City)
        }))
        .chain(sources.dated_place_jurisdictions.keys().map(String::as_str))
        .chain(defaults.values().map(|person| person.place_id.as_str())).collect();
    let default_owners: BTreeMap<_, _> = defaults.iter()
        .map(|(owner, person)| (person.place_id.as_str(), owner.as_str())).collect();
    let aliases: BTreeSet<_> = ids.iter().copied()
        .filter(|id| id.starts_with("place:"))
        .filter_map(|id| network.routing_node(id).filter(|node| *node != id))
        .filter(|node| !default_owners.contains_key(node)).collect();
    for id in ids.into_iter().filter(|id| !aliases.contains(id) && sources.is_residential_place(network, id)) {
        let Some(owner) = default_owners.get(id).copied()
            .or_else(|| sources.dated_place_jurisdiction(id))
            .filter(|owner| sources.polities.contains_key(*owner))
            .or_else(|| sources.place_polity(id).map(|polity| polity.id.as_str()))
            .or_else(|| capitals.get(id).copied())
        else { continue; };
        let Some(coordinates) = sources.places.get(id).and_then(|place| place.lon_lat)
            .or_else(|| network.node_coordinates(id)) else { continue; };
        let root = sources.polity_population_bindings.get(owner);
        let pool = opening_residence(sources, network, &population, id);
        let default = defaults.get(owner);
        let unavailable = if default.is_some_and(|person| population.unit_for_person(&person.id).is_some() && person.place_id == id) {
            None
        } else if root.is_none() {
            Some("无正式人口账户")
        } else if !pool.is_some_and(|unit| population.parent_unit(unit) == root.map(String::as_str)) {
            Some("缺少居住归属")
        } else if !pool.is_some_and(|unit| population.unclassified(unit).unwrap_or(0) > 0
            || default.is_some_and(|person| population.unit_for_person(&person.id) == Some(unit)))
        {
            Some("无可登记居民")
        } else {
            None
        }.map(str::to_owned);
        let original = network.node_label(id).or_else(|| sources.places.get(id).map(|place| place.name.as_str())).unwrap_or("");
        let label = crate::display_names::entity_or("places", id, original, false);
        let path = pool.into_iter().flat_map(|unit| population.opening_geography(unit))
            .map(|(id, original)| OpeningArea { id: id.into(), label: crate::display_names::entity_or("places", id, original, false) })
            .filter(|area| area.label != label).collect();
        sites.entry(owner.into()).or_default().push(OpeningSite { id: id.into(), label, coordinates, path, unavailable });
    }
    for rows in sites.values_mut() {
        rows.sort_by(|a, b| a.unavailable.is_some().cmp(&b.unavailable.is_some()).then(a.label.cmp(&b.label)));
    }
    Ok(sites)
}

impl WorldSources {
    fn add_opening_person(&mut self, source: &str, place_id: String, id: String, claim_id: String) -> io::Result<()> {
        let polity = self.polities.get(source).ok_or_else(|| invalid("opening polity is inactive"))?;
        if self.population_unit_at(&place_id) != Some(source) {
            return Err(invalid("opening place has no residents in its formal polity"));
        }
        if self.people.contains_key(&id) || self.people.values().any(|person| person.claim_id == claim_id) {
            return Err(invalid("duplicate opening person or population claim"));
        }
        self.people.insert(id.clone(), OpeningPerson {
            id, claim_id, opening_source_id: source.to_owned(), polity_id: polity.runtime_id(), place_id,
            birth_year: 1870, // Generated assumption from the original opening.
        });
        Ok(())
    }
}

#[derive(Deserialize)]
struct RegionalResident {
    person_id: String,
    claim_id: String,
    place_id: String,
    opening_cash: i64,
}

fn load_regional_residents() -> io::Result<Vec<RegionalResident>> {
    read_list(include_bytes!("../../../../data/formal/paris_employment_opening_r1.json"), "opening_residents")
}

fn load_opening_activities(polities: &BTreeMap<String, super::Polity>) -> io::Result<OpeningActivities> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LocalRegister {
        primary: Language,
        spoken: Option<Language>,
        #[serde(default)]
        other_local_registers: Vec<Language>,
        source: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Catalog {
        date: String,
        basis: String,
        references: BTreeMap<String,String>,
        polities: BTreeMap<String, LocalRegister>,
        office_registers: BTreeMap<String, super::OfficeRegister>,
    }
    let catalog: Catalog = serde_json::from_str(include_str!("../../../../data/character/opening_languages_1900.json"))?;
    if catalog.date != super::START_DATE || catalog.basis != ASSUMPTION || !catalog.polities.keys().eq(polities.keys()) {
        return Err(invalid("opening languages do not cover the dated polity registry"));
    }
    let mut rules: OpeningActivities = serde_json::from_str(include_str!("../../../../data/character/opening_activities.json"))?;
    for (id, local) in catalog.polities {
        let mut seen = BTreeSet::from([local.primary]);
        if local.other_local_registers.iter().any(|&l| !seen.insert(l))
            || local.source.is_some_and(|key| !catalog.references.contains_key(&key)) {
            return Err(invalid(format!("invalid opening language metadata for {id}")));
        }
        if let Some(spoken) = local.spoken { rules.spoken.insert(id.clone(), spoken); }
        if !local.other_local_registers.is_empty() { rules.alternate.insert(id.clone(),local.other_local_registers); }
        rules.openings.insert(id, local.primary);
    }
    rules.office_registers = catalog.office_registers;
    let incumbents = super::organization_registration::historical_offices()?;
    if rules.office_registers.iter().any(|(id, role)| {
        let Some(office) = incumbents.iter().find(|o| o.person == id) else { return true; };
        role.domestic.is_some_and(|lang| rules.openings.get(office.polity) != Some(&lang)
            && !rules.alternate.get(office.polity).is_some_and(|set| set.contains(&lang)))
    }) {
        return Err(invalid("opening language rule refers to an unknown officeholder"));
    }
    if rules.basis != ASSUMPTION || !(1..=1000).contains(&rules.lesson_effort)
        || !(0..24).contains(&rules.lesson_start_hour) || !(1..=24 - rules.lesson_start_hour).contains(&rules.lesson_hours)
        || rules.work_injury_interval < 2 || rules.work_injury_damage > 1000 || rules.work_injury_permanent_loss > 1000
        || !(1..=MAX_AMOUNT).contains(&rules.meal_milli_for_recovery)
    { return Err(invalid("invalid opening personal activity configuration")); }
    Ok(rules)
}

fn load_opening_cash() -> io::Result<i64> {
    #[derive(Deserialize)]
    struct Policy {
        policy_id: String,
        basis: String,
        denomination: String,
        opening_cash: i64,
    }
    let policy: Policy = serde_json::from_slice(include_bytes!("../../../../data/formal/player_livelihood_r1.json"))?;
    if policy.policy_id != "player_livelihood_r1" || policy.basis != "GENERATED_SIMULATION_ASSUMPTION"
        || policy.denomination != CURRENCY || !(1..=MAX_AMOUNT).contains(&policy.opening_cash)
    {
        return Err(invalid("invalid formal opening livelihood policy"));
    }
    Ok(policy.opening_cash)
}

type PopulationTotals = BTreeMap<String, u64>;
type CountryCatalog = BTreeMap<String, CountryInputs>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreBatchXZeros {
    pub(crate) districts: BTreeSet<crate::administrative::AdminId>,
    economies: BTreeSet<String>,
}

pub(crate) fn pre_batch_x_zeros() -> io::Result<&'static PreBatchXZeros> {
    static FROZEN: std::sync::OnceLock<Result<PreBatchXZeros, String>> = std::sync::OnceLock::new();
    FROZEN.get_or_init(|| serde_json::from_slice(include_bytes!(
        "../../../../data/alpha/historical_world_economy_1900/pre_batch_x_zeros.json"
    )).map_err(|error| error.to_string())).as_ref()
        .map_err(|error| invalid(format!("invalid legacy resource baseline: {error}")))
}

fn load_countries() -> io::Result<(PopulationTotals, CountryCatalog)> {
    #[derive(Deserialize)]
    struct CountryTable {
        schema_id: String,
        field_order: Vec<String>,
        rows: Vec<Vec<Value>>,
    }
    let table: CountryTable = serde_json::from_slice(include_bytes!(
        "../../../../data/alpha/historical_world_economy_1900/countries_compact.json"
    ))?;
    if table.schema_id != "historical_world_economy_1900_compact_country_table_v1" {
        return Err(invalid("invalid historical economic country table"));
    }
    let unit = column(&table.field_order, "entity_id")?;
    let population = columns(&table.field_order, ["population_lower", "population_value", "population_upper"])?;
    let production = columns(&table.field_order, [
        "gdp_pc_value", "overall_confidence_bp", "agriculture_capacity_index",
        "industrial_capacity_index", "coal_index", "iron_ore_index", "copper_index",
        "petroleum_index", "timber_index",
    ])?;
    let mut totals = BTreeMap::new();
    let mut countries = BTreeMap::new();
    let mut total = 0;
    for row in table.rows {
        if row.len() != table.field_order.len() {
            return Err(invalid("invalid country table row length"));
        }
        let id = row[unit].as_str().filter(|id| local_id(id))
            .ok_or_else(|| invalid("invalid population unit"))?;
        let [min, count, max] = unsigned_columns(&row, population)?;
        if min > count || count > max || max > MAX_POPULATION
            || count > MAX_POPULATION - total || totals.insert(id.to_owned(), count).is_some()
        {
            return Err(invalid(format!("invalid population record for {id}")));
        }
        total += count;
        let [income, confidence, agriculture, industry, coal, iron, copper, petroleum, timber] =
            unsigned_columns(&row, production)?;
        countries.insert(id.to_owned(), CountryInputs {
            income, confidence, agriculture, industry, minerals: [coal, iron, copper, petroleum, timber],
        });
    }
    if totals.is_empty() {
        return Err(invalid("no formal population units"));
    }
    Ok((totals, countries))
}

fn unsigned_columns<const N: usize>(row: &[Value], fields: [usize; N]) -> io::Result<[u64; N]> {
    let mut values = [0; N];
    for (value, index) in values.iter_mut().zip(fields) {
        *value = row[index].as_u64().ok_or_else(|| invalid("invalid unsigned country source number"))?;
    }
    Ok(values)
}
