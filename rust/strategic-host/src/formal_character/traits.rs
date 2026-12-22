use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraitLayer {
    Ethnicity,
    Culture,
    Class,
    Faction,
    Person,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct PreferenceVec4 {
    pub material: i16,
    pub power: i16,
    pub ideology: i16,
    pub leverage: i16,
}

impl Default for PreferenceVec4 {
    fn default() -> Self {
        Self {
            material: 100,
            power: 100,
            ideology: 100,
            leverage: 100,
        }
    }
}

impl PreferenceVec4 {
    pub fn dominant_label_zh(self) -> &'static str {
        let items = [
            (self.material, "物质"),
            (self.power, "权力"),
            (self.ideology, "理念"),
            (self.leverage, "把柄"),
        ];
        items
            .into_iter()
            .max_by_key(|(value, _)| *value)
            .map_or("物质", |(_, label)| label)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct ActionCoeff4 {
    pub efficiency: i16,
    pub stealth_risk: i16,
    pub mobilization: i16,
    pub stability: i16,
}

impl Default for ActionCoeff4 {
    fn default() -> Self {
        Self {
            efficiency: 100,
            stealth_risk: 100,
            mobilization: 100,
            stability: 100,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MinimalTraitDef {
    pub id: String,
    pub label_zh: String,
    pub label_en: String,
    pub layers: Vec<TraitLayer>,
    /// Deltas for `[material, power, ideology, leverage]`, summed on base 100.
    pub preference: [i16; 4],
    /// Deltas for `[efficiency, stealth_risk, mobilization, stability]`, summed on base 100.
    pub action_coeff: [i16; 4],
    pub resonance_weight: i16,
    /// Only physical opposites (e.g. `physique`, `literacy`) set this; styles coexist.
    #[serde(default)]
    pub physical_exclusivity: Option<String>,
    #[serde(default)]
    pub opening_pickable: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PolityTraitDefault {
    #[serde(default)]
    pub ethnicity: Vec<String>,
    #[serde(default)]
    pub culture: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MinimalTraitCatalog {
    pub schema: String,
    pub version: u32,
    pub traits: Vec<MinimalTraitDef>,
    pub polity_defaults: BTreeMap<String, PolityTraitDefault>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResonanceReport {
    pub shared_tags: Vec<String>,
    pub resonance_score: i32,
    pub threshold_discount_pct: i32,
    pub mobilization_bonus_pct: i32,
}

struct LoadedCatalog {
    raw: MinimalTraitCatalog,
    by_id: BTreeMap<String, usize>,
}

fn loaded() -> &'static LoadedCatalog {
    static CATALOG: OnceLock<LoadedCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let raw: MinimalTraitCatalog =
            serde_json::from_str(include_str!("../../../../data/character/minimal_traits_v2.json"))
                .expect("valid minimal_traits_v2.json");
        assert_eq!(raw.schema, "wwo_minimal_traits_v2");
        let mut by_id = BTreeMap::new();
        for (idx, def) in raw.traits.iter().enumerate() {
            assert!(
                by_id.insert(def.id.clone(), idx).is_none(),
                "duplicate trait id {}",
                def.id
            );
        }
        LoadedCatalog { raw, by_id }
    })
}

pub fn catalog() -> &'static MinimalTraitCatalog {
    &loaded().raw
}

pub fn trait_def(id: &str) -> Option<&'static MinimalTraitDef> {
    let table = loaded();
    table.by_id.get(id).map(|&idx| &table.raw.traits[idx])
}

pub fn trait_label_zh(id: &str) -> &str {
    trait_def(id).map_or(id, |def| def.label_zh.as_str())
}

pub fn opening_pickable_traits() -> Vec<&'static MinimalTraitDef> {
    catalog()
        .traits
        .iter()
        .filter(|def| def.opening_pickable)
        .collect()
}

pub fn polity_default_tags(polity_id: &str) -> Vec<String> {
    let key = polity_id.strip_prefix("state:").unwrap_or(polity_id);
    let defaults = catalog()
        .polity_defaults
        .get(key)
        .or_else(|| catalog().polity_defaults.get("default"));
    let mut tags = Vec::new();
    if let Some(row) = defaults {
        for id in row.ethnicity.iter().chain(row.culture.iter()) {
            add_tag_with_physical_exclusivity(&mut tags, id);
        }
    }
    tags
}

pub fn aggregate_preferences(tags: &[String]) -> PreferenceVec4 {
    let mut acc = [100_i32; 4];
    for id in tags {
        if let Some(def) = trait_def(id) {
            for (slot, delta) in acc.iter_mut().zip(def.preference) {
                *slot += i32::from(delta);
            }
        }
    }
    PreferenceVec4 {
        material: acc[0].clamp(20, 250) as i16,
        power: acc[1].clamp(20, 250) as i16,
        ideology: acc[2].clamp(20, 250) as i16,
        leverage: acc[3].clamp(20, 250) as i16,
    }
}

pub fn aggregate_action_coeffs(tags: &[String]) -> ActionCoeff4 {
    let mut acc = [100_i32; 4];
    for id in tags {
        if let Some(def) = trait_def(id) {
            for (slot, delta) in acc.iter_mut().zip(def.action_coeff) {
                *slot += i32::from(delta);
            }
        }
    }
    ActionCoeff4 {
        efficiency: acc[0].clamp(40, 220) as i16,
        stealth_risk: acc[1].clamp(40, 220) as i16,
        mobilization: acc[2].clamp(40, 220) as i16,
        stability: acc[3].clamp(40, 220) as i16,
    }
}

pub fn compute_resonance(player_tags: &[String], target_tags: &[String]) -> ResonanceReport {
    let mut shared_tags = Vec::new();
    let mut score = 0_i32;
    for tag in player_tags {
        if target_tags.iter().any(|other| other == tag) && !shared_tags.iter().any(|s| s == tag) {
            if let Some(def) = trait_def(tag) {
                score += i32::from(def.resonance_weight);
            }
            shared_tags.push(tag.clone());
        }
    }
    let threshold_discount_pct = (score / 2).clamp(0, 40);
    let mobilization_bonus_pct = score.clamp(0, 60);
    ResonanceReport {
        shared_tags,
        resonance_score: score,
        threshold_discount_pct,
        mobilization_bonus_pct,
    }
}

/// Adds `id` to `tags`. Only replaces an existing tag when both share the same
/// physical exclusivity group (e.g. `physique` or `literacy`).
pub fn add_tag_with_physical_exclusivity(tags: &mut Vec<String>, id: &str) -> bool {
    let Some(incoming) = trait_def(id) else {
        return false;
    };
    if tags.iter().any(|existing| existing == id) {
        return false;
    }
    if let Some(group) = incoming.physical_exclusivity.as_deref() {
        tags.retain(|existing| {
            trait_def(existing)
                .and_then(|def| def.physical_exclusivity.as_deref())
                != Some(group)
        });
    }
    tags.push(id.to_owned());
    true
}
