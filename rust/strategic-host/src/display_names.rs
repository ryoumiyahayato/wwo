//! Names used by the Chinese presentation layer. Keys remain untouched in the simulation.
use std::{collections::HashMap, sync::LazyLock};

static PLACES: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../data/character/prologue/place-names-zh.json"))
        .expect("invalid opening place translations")
});

pub fn place(id: &str) -> Option<&'static str> {
    PLACES.get(id).map(String::as_str)
}

pub fn chinese_name(value: &str) -> bool {
    value.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
        && !value.contains(['_', ':'])
}

pub fn translated<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if chinese_name(value) { value } else { fallback }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{
        army::ArmyComposition, dynamic_crises::CrisisKind, ideology::IDEOLOGIES,
        organization_diplomacy::TreatyKind, organization_registration::OrganizationKind,
    };
    use serde_json::Value;

    #[test]
    fn formal_catalogues_have_chinese_display_names() {
        let goods: Value = serde_json::from_str(include_str!("../../../data/alpha/commodity_market_1900.json")).unwrap();
        let technology: Value = serde_json::from_str(include_str!("../../../data/world_map/historical/tech_tree_1900.json")).unwrap();
        for collection in ["commodities", "recipes"] {
            let rows = goods[collection].as_array().unwrap();
            assert!(!rows.is_empty());
            for row in rows {
                assert!(chinese_name(row["name_zh"].as_str().unwrap()), "{row}");
            }
        }
        let entries = technology["technologies"].as_object().unwrap();
        assert!(!entries.is_empty());
        for (key, row) in entries {
            assert!(chinese_name(row["name"].as_str().unwrap()), "{key}");
        }
    }

    #[test]
    fn formal_types_and_unknown_keys_have_chinese_labels() {
        use OrganizationKind::*;
        use TreatyKind::*;
        for tag in [Enterprise, MutualAid, Government, PoliticalParty, LaborUnion, Conglomerate,
                    Syndicate, ParliamentaryFaction, SecretSociety, Underground] {
            assert!(chinese_name(tag.label()));
        }
        for treaty in [Alliance, NonAggression, TradeAgreement, Embargo, Blockade] {
            assert!(chinese_name(treaty.label()));
        }
        for ideology in IDEOLOGIES { assert!(chinese_name(ideology.label())); }
        for crisis in CrisisKind::ALL { assert!(chinese_name(crisis.label())); }
        for (label, _) in ArmyComposition::default().labeled_strengths() { assert!(chinese_name(label)); }
        for name in ["", "pig_iron", "中国 organization:gov_unknown", "district", "政区 district_one"] {
            assert!(!chinese_name(name));
            assert_eq!(translated(name, "未登记政区"), "未登记政区");
        }
    }
}
