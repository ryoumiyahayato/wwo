//! Household and labour scenarios for areas with incomplete opening evidence.
//! Shares are conditional model parameters. Historical observations stay in their source classifications.
use super::Population;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize)]
pub(super) enum Region {
    Atlantic, Continental, Mediterranean, NorthAmerica, EastAsia,
    NorthChina, SouthChina, SouthAsia, TropicalAsia, LatinAmerica, NorthAfrica, SouthernAfrica, Other,
}

impl Region {
    /// Non-food context only. A locally unknown age/fuel analogue does not
    /// imply an unknown diet: household demand uses Population::basket_profile.
    pub(super) fn at(root: &str, pool: &str) -> Self {
        household_rules(root, pool).0
    }

    pub(super) fn age_analogue(self, urban: bool) -> Option<&'static str> {
        use Region::*;
        Some(match (self, urban) {
            (NorthAmerica, _) => "us_state_new_york",
            (Atlantic, _) => "administrative_region:france_ain",
            (Continental, _) => "administrative_region:germany_preussen",
            (Mediterranean, _) => "administrative_region:france_ain",
            (EastAsia, true) => "jp_otsu_pref_tokyo",
            (EastAsia, false) => "jp_otsu_pref_tottori",
            (NorthChina | SouthChina, _) => "qing_hist_anhui",
            (SouthAsia, _) => "raj_agra_agra",
            (TropicalAsia, _) => "java_madoera_bantam",
            (LatinAmerica, _) => "mx_mexico",
            (NorthAfrica, true) => "egy_madina_cairo",
            (NorthAfrica, false) => "egy_markaz_abu_hummus",
            (SouthernAfrica, _) => "cshapes_gw_561",
            (Other, _) => return None,
        })
    }

    /// Share of the staple energy budget, in bread, flour, rice, maize, potatoes and rye.
    pub(super) fn staples(self) -> [f64; 6] {
        use Region::*;
        match self {
            Atlantic       => [0.68, 0.06, 0.02, 0.02, 0.19, 0.03],
            Continental    => [0.54, 0.09, 0.01, 0.02, 0.24, 0.10],
            Mediterranean  => [0.59, 0.19, 0.03, 0.10, 0.08, 0.01],
            NorthAmerica   => [0.45, 0.13, 0.02, 0.23, 0.14, 0.03],
            EastAsia       => [0.04, 0.10, 0.70, 0.07, 0.07, 0.02],
            NorthChina     => [0.02, 0.49, 0.15, 0.25, 0.07, 0.02],
            SouthChina     => [0.01, 0.14, 0.65, 0.13, 0.07, 0.00],
            SouthAsia      => [0.01, 0.28, 0.50, 0.17, 0.04, 0.00],
            TropicalAsia   => [0.01, 0.04, 0.75, 0.14, 0.06, 0.00],
            LatinAmerica   => [0.13, 0.14, 0.13, 0.45, 0.14, 0.01],
            NorthAfrica    => [0.40, 0.27, 0.09, 0.21, 0.03, 0.00],
            SouthernAfrica => [0.15, 0.16, 0.03, 0.57, 0.08, 0.01],
            Other          => [0.18, 0.19, 0.26, 0.25, 0.11, 0.01],
        }
    }

    /// Heating degree and marketed fuel proxies. None of these values are census observations.
    pub(super) fn fuel(self) -> (f64, f64) {
        use Region::*;
        match self {
            Continental | NorthChina => (1.75, 0.48),
            Atlantic | NorthAmerica => (1.28, 0.62),
            EastAsia => (0.92, 0.26),
            Mediterranean | SouthernAfrica => (0.65, 0.27),
            NorthAfrica | SouthChina => (0.43, 0.13),
            SouthAsia | TropicalAsia => (0.20, 0.11),
            LatinAmerica | Other => (0.48, 0.16),
        }
    }

    /// Agriculture, extractive trades, manufacturing, transport and other services.
    pub(super) fn sectors(self, urban: bool) -> [u64; 5] {
        use Region::*;
        if urban { return [5, 2, 35, 13, 45]; }
        match self {
            Atlantic | Continental | NorthAmerica => [49, 5, 24, 7, 15],
            EastAsia | Mediterranean => [63, 3, 17, 4, 13],
            LatinAmerica | SouthernAfrica => [67, 6, 12, 4, 11],
            _ => [77, 2, 10, 3, 8],
        }
    }
}

// Crosswalk from the 20f0950b audit. Only the food basket was audited: age
// analogues, fuel, occupation and labour must keep the opening Region.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Diet<'a> {
    Existing(Region),
    Regional {
        name: &'a str,
        energy_pct: [u8; 6],
        fish_pct: u16,
        dairy_pct: u16,
        pulses_pct: u16,
        tea_pct: u16,
    },
}

// Opening profiles apply to the whole household. The supplementary rows
// select food only; inferring a census analogue from crops would alter jobs
// and demographics. Preserve the existing within-root pool subdivisions.
#[derive(serde::Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Rule<'a> {
    Opening {
        #[serde(borrow)]
        roots: Vec<&'a str>,
        profile: Region,
        #[serde(default, borrow)]
        subregions: BTreeMap<Region, Vec<&'a str>>,
    },
    FoodOnly {
        #[serde(borrow)]
        roots: Vec<&'a str>,
        #[serde(borrow)]
        diet: Diet<'a>,
    },
}

static GROUPS: LazyLock<Vec<Rule<'static>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("regional_diets_1900.json")).expect("1900 diet data")
});

// Use the economic root, not the ID of its sovereign or a district name.
// Parse and index the embedded scenario once, not per household per tick.
static RULES: LazyLock<BTreeMap<&str, &Rule<'static>>> = LazyLock::new(|| {
    let mut index = BTreeMap::new();
    for rule in GROUPS.iter() {
        let roots = match rule {
            Rule::Opening { roots, profile, subregions } => {
                assert!(*profile != Region::Other && !subregions.contains_key(&Region::Other));
                roots
            }
            Rule::FoodOnly { roots, diet } => {
                assert_ne!(*diet, Diet::Existing(Region::Other));
                if let Diet::Regional { energy_pct, name, .. } = diet {
                    assert_eq!(energy_pct.map(u16::from).iter().sum::<u16>(), 100, "{name}");
                }
                roots
            }
        };
        assert!(!roots.is_empty());
        for &root in roots {
            assert!(index.insert(root, rule).is_none(), "duplicate diet: {root}");
        }
    }
    index
});

fn household_rules(root: &str, pool: &str) -> (Region, Diet<'static>) {
    match RULES.get(root) {
        Some(Rule::Opening { profile, subregions, .. }) => {
            let region = subregions.iter().find_map(|(&region, markers)| {
                markers.iter().any(|&marker| pool.contains(marker)).then_some(region)
            }).unwrap_or(*profile);
            (region, Diet::Existing(region))
        }
        Some(Rule::FoodOnly { diet, .. }) => (Region::Other, *diet),
        None => (Region::Other, Diet::Existing(Region::Other)),
    }
}

impl Diet<'_> {
    // Modelled calorie equivalents, NOT observed commodity shares. In the
    // six-good catalogue basket maize/flour stand in for millet, sorghum
    // and other coarse grains; root/plantain regions use a mix of tuber,
    // grain and meal equivalents, not a one-for-one potato mass conversion.
    pub(super) fn staples(self, urban: bool) -> [f64; 6] {
        let mut shares = match self {
            Self::Existing(region) => region.staples(),
            Self::Regional { energy_pct, .. } => energy_pct.map(|p| f64::from(p) / 100.),
        };
        if !urban {
            // Transfer home baking from bread to flour within one energy budget.
            let home_baking = shares[0] * 0.15;
            shares[0] -= home_baking;
            shares[1] += home_baking;
        }
        shares
    }

    // Fish, dairy, pulses and tea are companion goods, not extra staple shares.
    pub(super) fn companions(self) -> (f64, f64, f64, f64) {
        let region = match self {
            Self::Existing(region) => region,
            Self::Regional { fish_pct, dairy_pct, pulses_pct, tea_pct, .. } => {
                let [fish, dairy, pulses, tea] =
                    [fish_pct, dairy_pct, pulses_pct, tea_pct].map(|p| f64::from(p) / 100.);
                return (fish, dairy, pulses, tea);
            }
        };
        let seafood = match region {
            Region::EastAsia | Region::TropicalAsia => 2.1,
            Region::NorthChina | Region::Continental | Region::SouthAsia => 0.55,
            _ => 1.0,
        };
        let dairy = match region {
            Region::EastAsia | Region::TropicalAsia | Region::SouthChina => 0.24,
            Region::Atlantic | Region::Continental | Region::NorthAmerica => 1.35,
            _ => 0.8,
        };
        let tea = match region {
            Region::EastAsia | Region::NorthChina | Region::SouthChina | Region::SouthAsia => 1.9,
            Region::LatinAmerica | Region::Mediterranean => 0.40,
            _ => 0.85,
        };
        (seafood, dairy, 1., tea)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct BasketProfile {
    pub region: Region,
    pub diet: Diet<'static>,
    pub urban: bool,
}

impl Population {
    pub(super) fn household_profile(&self, pool: &str) -> (Region, bool) {
        let (root, urban) = self.household_root(pool);
        (Region::at(root, pool), urban)
    }

    pub(super) fn basket_profile(&self, pool: &str) -> BasketProfile {
        let (root, urban) = self.household_root(pool);
        let (region, diet) = household_rules(root, pool);
        BasketProfile { region, diet, urban }
    }

    fn household_root<'a>(&'a self, pool: &'a str) -> (&'a str, bool) {
        let opening = self.opening.as_ref();
        let part = opening.and_then(|opening| opening.partitions.get(pool));
        let aggregate = opening.and_then(|opening| opening.statistical_aggregates.get(pool));
        let root = part.map(|part| part.parent.as_str())
            .or_else(|| aggregate.map(|area| area.parent.as_str())).unwrap_or(pool);
        (root, part.is_some_and(|part| part.urban_municipality))
    }
}

/// Scenario input, independent of population snapshots. Each table maps an
/// exact social label to commodity IDs and weights in basis points. Missing
/// entries are neutral (10_000), zero excludes the good for that group.
#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConsumptionPreferences {
    pub culture: PreferenceTable,
    pub religion: PreferenceTable,
    pub class: PreferenceTable,
}

type PreferenceTable = std::collections::BTreeMap<String, std::collections::BTreeMap<String, u32>>;

const NEUTRAL_BP: u32 = 10_000;

fn weight(table: &PreferenceTable, label: &str, good: &str) -> u32 {
    table.get(label).and_then(|row| row.get(good)).copied().unwrap_or(NEUTRAL_BP)
}

impl ConsumptionPreferences {
    /// Culture and religion are separate marginals, not joint observations.
    /// Assume the same mix within each class. Unreported people retain weight 1.
    pub(super) fn community_factor(&self, social: &super::SocialDistribution<'_>, good: &str) -> f64 {
        if social.population_total == 0 { return 1.0; }
        let baseline = u128::from(social.population_total) * u128::from(NEUTRAL_BP);
        let mut factor = 1.0;
        for (dimension, table) in [("culture", &self.culture), ("religion", &self.religion)] {
            if table.is_empty() { continue; }
            let Some(groups) = social.dimensions.get(dimension) else { continue; };
            // Replace only known groups' neutral contributions. Even a single
            // person at MAX_POPULATION must survive the integer accumulation.
            let mut weighted = baseline;
            for rows in groups.by_classification.values() {
                for (&label, &count) in rows {
                    let bp = weight(table, label, good);
                    weighted -= u128::from(count) * u128::from(NEUTRAL_BP);
                    weighted += u128::from(count) * u128::from(bp);
                }
            }
            factor *= weighted as f64 / baseline as f64;
        }
        factor
    }

    pub(super) fn class_factor(&self, class: &str, good: &str) -> f64 {
        f64::from(weight(&self.class, class, good)) / f64::from(NEUTRAL_BP)
    }
}

#[cfg(test)]
#[path = "regional_diet_tests.rs"]
mod regional_diet_tests;
