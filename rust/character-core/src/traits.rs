use crate::{require, valid_text, Result, SCALE};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraitCategory {
    InnateMind,
    BodyHealth,
    Personality,
    OriginBackground,
    CommerceIndustry,
    OrganizationGovernance,
    IdeologyPress,
    IntrigueClandestine,
    MilitaryWarfare,
    DiplomacyInternational,
    ScienceInvention,
    GoldenFingerLegacy,
}

impl TraitCategory {
    pub const ALL: [Self; 12] = [
        Self::InnateMind,
        Self::BodyHealth,
        Self::Personality,
        Self::OriginBackground,
        Self::CommerceIndustry,
        Self::OrganizationGovernance,
        Self::IdeologyPress,
        Self::IntrigueClandestine,
        Self::MilitaryWarfare,
        Self::DiplomacyInternational,
        Self::ScienceInvention,
        Self::GoldenFingerLegacy,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::InnateMind => "先天禀赋与心智",
            Self::BodyHealth => "体格、伤病与生死",
            Self::Personality => "性格与行事风格",
            Self::OriginBackground => "出身、阶层与早期履历",
            Self::CommerceIndustry => "商业、工业与金融",
            Self::OrganizationGovernance => "组织经营与官僚治理",
            Self::IdeologyPress => "舆论、演说与思想传播",
            Self::IntrigueClandestine => "秘密斗争与地下网络",
            Self::MilitaryWarfare => "军事服役、统帅与战地",
            Self::DiplomacyInternational => "外交与跨国秩序",
            Self::ScienceInvention => "科技试制与知识扩散",
            Self::GoldenFingerLegacy => "破局金手指与意志遗产",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraitTier {
    Minor,
    Standard,
    Notable,
    GoldenFinger,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraitPolarity {
    Positive,
    Negative,
    Mixed,
    Neutral,
}

impl TraitPolarity {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Positive => "正面",
            Self::Negative => "负面",
            Self::Mixed => "双刃",
            Self::Neutral => "中性",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraitScope {
    Universal,
    PlayerOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TraitAcquisition {
    Innate,
    Background,
    Trainable,
    Experience,
    Condition,
    GoldenFinger,
    Legacy,
}

impl TraitAcquisition {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Innate => "天生",
            Self::Background => "出身",
            Self::Trainable => "可培养",
            Self::Experience => "履历",
            Self::Condition => "境遇",
            Self::GoldenFinger => "破局金手指",
            Self::Legacy => "意志继承",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct AttributeModifier {
    pub trigger: String,
    pub operation: String,
    pub value: i32,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct AttributeRule {
    pub id: String,
    pub label_zh: String,
    pub domain_zh: String,
    pub baseline: u16,
    pub modifier: AttributeModifier,
    pub description_zh: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct TraitCategoryMeta {
    pub id: TraitCategory,
    pub label_zh: String,
    pub label_en: String,
    pub summary_zh: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct TraitEffect {
    pub trigger: String,
    pub operation: String,
    pub value: i32,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct TraitDef {
    pub id: String,
    pub label_zh: String,
    pub label_en: String,
    pub category: TraitCategory,
    pub tier: TraitTier,
    pub polarity: TraitPolarity,
    pub scope: TraitScope,
    pub acquisition: TraitAcquisition,
    pub min_age: u8,
    pub exclusive_group: Option<String>,
    pub description_zh: String,
    pub description_en: String,
    pub lore_tags: Vec<String>,
    pub effects: Vec<TraitEffect>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TraitCatalog {
    pub schema: String,
    pub version: u32,
    pub attributes: Vec<AttributeRule>,
    pub categories: Vec<TraitCategoryMeta>,
    pub traits: Vec<TraitDef>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TraitInstance {
    pub id: String,
    pub source: String,
    pub granted_day: u32,
}

impl TraitInstance {
    pub(crate) fn validate(&self, day: u32) -> Result<()> {
        require(
            valid_text(&self.id)
                && valid_text(&self.source)
                && self.granted_day <= day
                && trait_def(&self.id).is_some(),
            "invalid trait instance",
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct TraitView {
    pub id: String,
    pub label_zh: String,
    pub label_en: String,
    pub category: TraitCategory,
    pub category_zh: String,
    pub polarity: TraitPolarity,
    pub tier: TraitTier,
    pub description_zh: String,
    pub is_golden_finger: bool,
}

impl From<&TraitDef> for TraitView {
    fn from(def: &TraitDef) -> Self {
        Self {
            id: def.id.clone(),
            label_zh: def.label_zh.clone(),
            label_en: def.label_en.clone(),
            category: def.category,
            category_zh: def.category.label_zh().to_owned(),
            polarity: def.polarity,
            tier: def.tier,
            description_zh: def.description_zh.clone(),
            is_golden_finger: def.scope == TraitScope::PlayerOnly,
        }
    }
}

fn supported_trigger(trigger: &str, operation: &str) -> bool {
    let expected = match trigger {
        "negotiation.appetite.material"
        | "negotiation.appetite.power"
        | "negotiation.appetite.ideology"
        | "negotiation.appetite.leverage" => "add_pct",
        "negotiation.threshold"
        | "negotiation.counteroffer_margin"
        | "military.bargain_threshold"
        | "succession.martyr_prestige" => "add_points",
        "negotiation.breach_grudge"
        | "negotiation.offer_weight.material"
        | "negotiation.offer_weight.power"
        | "negotiation.offer_weight.ideology"
        | "negotiation.offer_weight.leverage"
        | "org.demand_pace"
        | "org.influence_gain"
        | "action.press_ideology_shift"
        | "action.contacts_gain"
        | "action.reputation_gain"
        | "health.daily_recovery"
        | "injury.permanent_loss"
        | "disease.damage"
        | "mortality.risk"
        | "learning.any"
        | "learning.study"
        | "learning.work"
        | "learning.language"
        | "relation.gain"
        | "relation.new_contact_trust_gain"
        | "military.merit_gain"
        | "commerce.workshop_cost" => "mul_bps",
        "negotiation.reveal_npc_appetite"
        | "information.reading"
        | "tech.prototype_insight"
        | "succession.heir_imprint" => "grant_flag",
        "org.leader.greed"
        | "org.leader.zeal"
        | "org.leader.gratitude"
        | "org.discontent_delta"
        | "commerce.credit_trust" => "add_pp",
        "org.efficiency"
        | "org.tax_leakage"
        | "action.exposure_daily_decay"
        | "military.battle_survival"
        | "military.morale_retention"
        | "military.guerrilla_intercept"
        | "military.desertion_stealth"
        | "tech.research_speed" => "add_bps",
        t if t.starts_with("action.")
            && (t.ends_with(".success")
                || t.ends_with(".time_reduction")
                || t.ends_with(".cost_reduction")
                || t.ends_with(".exposure_reduction")) =>
        {
            "add_bps"
        }
        "health.constitution" | "health.creation_ceiling" => "add_scale",
        "information.fraud_detect"
        | "decision.risk_detect"
        | "decision.deadline"
        | "decision.skipped_review_error_risk"
        | "social.persuasion"
        | "commerce.negotiation"
        | "organization.coordination"
        | "plan.resolution"
        | "plan.military_relevant"
        | "stress.interruption" => "add_pp_tenths",
        "decision.review_time" => "mul_bps_ceil",
        _ => return false,
    };
    operation == expected
}

static TRAIT_CATALOG: LazyLock<TraitCatalog> = LazyLock::new(|| {
    let catalog: TraitCatalog =
        serde_json::from_str(include_str!("../../../data/character/traits_catalog_v1.json"))
            .expect("valid traits_catalog_v1.json");
    assert_eq!(catalog.schema, "wwo_character_traits_catalog_v1");
    assert_eq!(catalog.attributes.len(), 8);
    assert_eq!(catalog.categories.len(), 12);
    assert!(
        catalog.traits.len() >= 170,
        "expected >= 170 traits in catalog, found {}",
        catalog.traits.len()
    );
    let mut ids = BTreeSet::new();
    let mut groups: BTreeMap<&str, usize> = BTreeMap::new();
    for def in &catalog.traits {
        assert!(valid_text(&def.id), "invalid trait id");
        assert!(ids.insert(def.id.as_str()), "duplicate trait id: {}", def.id);
        assert!(valid_text(&def.label_zh), "empty label_zh: {}", def.id);
        assert!(valid_text(&def.label_en), "empty label_en: {}", def.id);
        assert!(valid_text(&def.description_zh), "empty desc_zh: {}", def.id);
        assert!(valid_text(&def.description_en), "empty desc_en: {}", def.id);
        assert!(!def.effects.is_empty(), "trait has no effects: {}", def.id);
        for eff in &def.effects {
            assert!(
                supported_trigger(&eff.trigger, &eff.operation),
                "unsupported trigger/op on {}: {} / {}",
                def.id,
                eff.trigger,
                eff.operation
            );
        }
        if let Some(group) = def.exclusive_group.as_deref() {
            *groups.entry(group).or_default() += 1;
        }
    }
    for (group, count) in groups {
        assert!(count >= 2, "exclusive group {group} has fewer than 2 traits");
    }
    catalog
});

static TRAIT_INDEX: LazyLock<BTreeMap<&'static str, usize>> = LazyLock::new(|| {
    TRAIT_CATALOG
        .traits
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect()
});

pub fn trait_catalog() -> &'static TraitCatalog {
    &TRAIT_CATALOG
}

pub fn trait_def(id: &str) -> Option<&'static TraitDef> {
    TRAIT_INDEX
        .get(id)
        .map(|&idx| &TRAIT_CATALOG.traits[idx])
}

pub fn all_traits() -> &'static [TraitDef] {
    &TRAIT_CATALOG.traits
}

pub fn trait_categories() -> &'static [TraitCategoryMeta] {
    &TRAIT_CATALOG.categories
}

pub fn traits_in_category(category: TraitCategory) -> impl Iterator<Item = &'static TraitDef> {
    TRAIT_CATALOG
        .traits
        .iter()
        .filter(move |t| t.category == category)
}

pub fn golden_finger_starters() -> impl Iterator<Item = &'static TraitDef> {
    TRAIT_CATALOG
        .traits
        .iter()
        .filter(|t| t.scope == TraitScope::PlayerOnly && t.acquisition == TraitAcquisition::GoldenFinger)
}

pub fn exclusive_conflict<'a, S: AsRef<str>>(existing: impl IntoIterator<Item = S>, candidate_id: &str) -> Option<&'a str> {
    let candidate = trait_def(candidate_id)?;
    let group = candidate.exclusive_group.as_deref()?;
    for other_id in existing {
        let other = other_id.as_ref();
        if other == candidate_id {
            continue;
        }
        if let Some(other_def) = trait_def(other) {
            if other_def.exclusive_group.as_deref() == Some(group) {
                return Some(other_def.id.as_str());
            }
        }
    }
    None
}

fn effects_for_ids<'a>(ids: &'a BTreeSet<&'a str>) -> impl Iterator<Item = &'a TraitEffect> + 'a {
    ids.iter()
        .filter_map(|id| trait_def(id))
        .flat_map(|def| def.effects.iter())
}

fn sum_trigger<'a>(ids: &'a BTreeSet<&'a str>, trigger: &str) -> i32 {
    effects_for_ids(ids)
        .filter(|e| e.trigger == trigger)
        .map(|e| e.value)
        .sum()
}

fn mul_bps_trigger<'a>(ids: &'a BTreeSet<&'a str>, trigger: &str) -> u16 {
    let factor = effects_for_ids(ids)
        .filter(|e| e.trigger == trigger && e.operation == "mul_bps")
        .fold(1.0_f64, |acc, e| acc * f64::from(e.value) / 10_000.0);
    (factor * 10_000.0).round().clamp(1000.0, 50_000.0) as u16
}

fn has_flag<'a>(ids: &'a BTreeSet<&'a str>, trigger: &str) -> bool {
    effects_for_ids(ids).any(|e| e.trigger == trigger && e.value > 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NegotiationAppetite {
    pub material_pct: u16,
    pub power_pct: u16,
    pub ideology_pct: u16,
    pub leverage_pct: u16,
    pub threshold_delta: i64,
    pub counteroffer_margin_delta: i64,
    pub breach_grudge_bps: u16,
}

impl Default for NegotiationAppetite {
    fn default() -> Self {
        Self {
            material_pct: 100,
            power_pct: 100,
            ideology_pct: 100,
            leverage_pct: 100,
            threshold_delta: 0,
            counteroffer_margin_delta: 0,
            breach_grudge_bps: 10_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposerModifiers {
    pub material_mul_bps: u16,
    pub power_mul_bps: u16,
    pub ideology_mul_bps: u16,
    pub leverage_mul_bps: u16,
    pub reveals_npc_appetite: bool,
}

impl Default for ProposerModifiers {
    fn default() -> Self {
        Self {
            material_mul_bps: 10_000,
            power_mul_bps: 10_000,
            ideology_mul_bps: 10_000,
            leverage_mul_bps: 10_000,
            reveals_npc_appetite: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OrgLeaderProfile {
    pub greed: u8,
    pub zeal: u8,
    pub gratitude: u8,
    pub efficiency_delta_bps: i32,
    pub discontent_delta: i16,
    pub demand_pace_mul_bps: u16,
    pub influence_gain_mul_bps: u16,
    pub tax_leakage_bps: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionTraitModifiers {
    pub success_bonus_bps: i32,
    pub time_reduction_bps: i32,
    pub cost_reduction_bps: i32,
    pub exposure_reduction_bps: i32,
    pub exposure_daily_decay_bonus: u16,
    pub press_shift_mul_bps: u16,
    pub contacts_gain_mul_bps: u16,
    pub reputation_gain_mul_bps: u16,
}

impl Default for ActionTraitModifiers {
    fn default() -> Self {
        Self {
            success_bonus_bps: 0,
            time_reduction_bps: 0,
            cost_reduction_bps: 0,
            exposure_reduction_bps: 0,
            exposure_daily_decay_bonus: 0,
            press_shift_mul_bps: 10_000,
            contacts_gain_mul_bps: 10_000,
            reputation_gain_mul_bps: 10_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MilitaryTraitProfile {
    pub battle_survival_bps: i32,
    pub merit_gain_mul_bps: u16,
    pub bargain_threshold_delta: i64,
    pub morale_retention_bps: i32,
    pub guerrilla_intercept_bps: i32,
    pub desertion_stealth_bps: i32,
}

impl Default for MilitaryTraitProfile {
    fn default() -> Self {
        Self {
            battle_survival_bps: 0,
            merit_gain_mul_bps: 10_000,
            bargain_threshold_delta: 0,
            morale_retention_bps: 0,
            guerrilla_intercept_bps: 0,
            desertion_stealth_bps: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealthTraitModifiers {
    pub constitution_delta: i32,
    pub creation_ceiling_delta: i32,
    pub daily_recovery_mul_bps: u16,
    pub injury_permanent_loss_mul_bps: u16,
    pub disease_damage_mul_bps: u16,
    pub mortality_risk_mul_bps: u16,
}

impl Default for HealthTraitModifiers {
    fn default() -> Self {
        Self {
            constitution_delta: 0,
            creation_ceiling_delta: 0,
            daily_recovery_mul_bps: 10_000,
            injury_permanent_loss_mul_bps: 10_000,
            disease_damage_mul_bps: 10_000,
            mortality_risk_mul_bps: 10_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchSuccessionProfile {
    pub research_speed_bps: i32,
    pub prototype_insight: bool,
    pub martyr_prestige_bonus: u16,
    pub workshop_cost_mul_bps: u16,
    pub credit_trust_delta: i16,
}

impl Default for ResearchSuccessionProfile {
    fn default() -> Self {
        Self {
            research_speed_bps: 0,
            prototype_insight: false,
            martyr_prestige_bonus: 0,
            workshop_cost_mul_bps: 10_000,
            credit_trust_delta: 0,
        }
    }
}

pub fn negotiation_appetite_for_ids<'a>(ids: &BTreeSet<&'a str>) -> NegotiationAppetite {
    if ids.is_empty() {
        return NegotiationAppetite::default();
    }
    NegotiationAppetite {
        material_pct: (100 + sum_trigger(ids, "negotiation.appetite.material")).clamp(20, 250) as u16,
        power_pct: (100 + sum_trigger(ids, "negotiation.appetite.power")).clamp(20, 250) as u16,
        ideology_pct: (100 + sum_trigger(ids, "negotiation.appetite.ideology")).clamp(20, 250) as u16,
        leverage_pct: (100 + sum_trigger(ids, "negotiation.appetite.leverage")).clamp(20, 250) as u16,
        threshold_delta: i64::from(sum_trigger(ids, "negotiation.threshold")).clamp(-15, 25),
        counteroffer_margin_delta: i64::from(sum_trigger(ids, "negotiation.counteroffer_margin")).clamp(-5, 15),
        breach_grudge_bps: mul_bps_trigger(ids, "negotiation.breach_grudge").clamp(3000, 30_000),
    }
}

pub fn proposer_modifiers_for_ids<'a>(ids: &BTreeSet<&'a str>) -> ProposerModifiers {
    if ids.is_empty() {
        return ProposerModifiers::default();
    }
    ProposerModifiers {
        material_mul_bps: mul_bps_trigger(ids, "negotiation.offer_weight.material").clamp(5000, 30_000),
        power_mul_bps: mul_bps_trigger(ids, "negotiation.offer_weight.power").clamp(5000, 30_000),
        ideology_mul_bps: mul_bps_trigger(ids, "negotiation.offer_weight.ideology").clamp(5000, 30_000),
        leverage_mul_bps: mul_bps_trigger(ids, "negotiation.offer_weight.leverage").clamp(5000, 30_000),
        reveals_npc_appetite: has_flag(ids, "negotiation.reveal_npc_appetite"),
    }
}

pub fn org_leader_profile_for_ids<'a>(ids: &BTreeSet<&'a str>) -> OrgLeaderProfile {
    if ids.is_empty() {
        return OrgLeaderProfile {
            demand_pace_mul_bps: 10_000,
            influence_gain_mul_bps: 10_000,
            ..OrgLeaderProfile::default()
        };
    }
    OrgLeaderProfile {
        greed: sum_trigger(ids, "org.leader.greed").clamp(0, 100) as u8,
        zeal: sum_trigger(ids, "org.leader.zeal").clamp(0, 100) as u8,
        gratitude: sum_trigger(ids, "org.leader.gratitude").clamp(0, 100) as u8,
        efficiency_delta_bps: sum_trigger(ids, "org.efficiency").clamp(-4000, 4000),
        discontent_delta: sum_trigger(ids, "org.discontent_delta").clamp(-40, 40) as i16,
        demand_pace_mul_bps: mul_bps_trigger(ids, "org.demand_pace").clamp(5000, 25_000),
        influence_gain_mul_bps: mul_bps_trigger(ids, "org.influence_gain").clamp(5000, 30_000),
        tax_leakage_bps: sum_trigger(ids, "org.tax_leakage").clamp(-2500, 4000),
    }
}

pub fn action_modifiers_for_ids<'a>(ids: &BTreeSet<&'a str>, kind: &str) -> ActionTraitModifiers {
    if ids.is_empty() {
        return ActionTraitModifiers::default();
    }
    let success_key = format!("action.{kind}.success");
    let time_key = format!("action.{kind}.time_reduction");
    let cost_key = format!("action.{kind}.cost_reduction");
    let exposure_key = format!("action.{kind}.exposure_reduction");
    ActionTraitModifiers {
        success_bonus_bps: sum_trigger(ids, "action.any.success") + sum_trigger(ids, &success_key),
        time_reduction_bps: sum_trigger(ids, "action.any.time_reduction") + sum_trigger(ids, &time_key),
        cost_reduction_bps: sum_trigger(ids, "action.any.cost_reduction") + sum_trigger(ids, &cost_key),
        exposure_reduction_bps: sum_trigger(ids, "action.any.exposure_reduction") + sum_trigger(ids, &exposure_key),
        exposure_daily_decay_bonus: sum_trigger(ids, "action.exposure_daily_decay").clamp(0, 200) as u16,
        press_shift_mul_bps: mul_bps_trigger(ids, "action.press_ideology_shift").clamp(5000, 30_000),
        contacts_gain_mul_bps: mul_bps_trigger(ids, "action.contacts_gain").clamp(5000, 25_000),
        reputation_gain_mul_bps: mul_bps_trigger(ids, "action.reputation_gain").clamp(5000, 25_000),
    }
}

pub fn action_modifiers_from_owned<S: AsRef<str>>(owned: &BTreeSet<S>, kind: &str) -> ActionTraitModifiers {
    let refs: BTreeSet<&str> = owned.iter().map(AsRef::as_ref).collect();
    action_modifiers_for_ids(&refs, kind)
}

pub fn military_profile_for_ids<'a>(ids: &BTreeSet<&'a str>) -> MilitaryTraitProfile {
    if ids.is_empty() {
        return MilitaryTraitProfile::default();
    }
    MilitaryTraitProfile {
        battle_survival_bps: sum_trigger(ids, "military.battle_survival").clamp(-3000, 6000),
        merit_gain_mul_bps: mul_bps_trigger(ids, "military.merit_gain").clamp(5000, 30_000),
        bargain_threshold_delta: i64::from(sum_trigger(ids, "military.bargain_threshold")).clamp(-10, 15),
        morale_retention_bps: sum_trigger(ids, "military.morale_retention").clamp(-3000, 5000),
        guerrilla_intercept_bps: sum_trigger(ids, "military.guerrilla_intercept").clamp(0, 6000),
        desertion_stealth_bps: sum_trigger(ids, "military.desertion_stealth").clamp(0, 6000),
    }
}

pub fn health_modifiers_for_ids<'a>(ids: &BTreeSet<&'a str>) -> HealthTraitModifiers {
    if ids.is_empty() {
        return HealthTraitModifiers::default();
    }
    HealthTraitModifiers {
        constitution_delta: sum_trigger(ids, "health.constitution").clamp(-400, 400),
        creation_ceiling_delta: sum_trigger(ids, "health.creation_ceiling").clamp(-i32::from(SCALE), 200),
        daily_recovery_mul_bps: mul_bps_trigger(ids, "health.daily_recovery"),
        injury_permanent_loss_mul_bps: mul_bps_trigger(ids, "injury.permanent_loss"),
        disease_damage_mul_bps: mul_bps_trigger(ids, "disease.damage"),
        mortality_risk_mul_bps: mul_bps_trigger(ids, "mortality.risk"),
    }
}

pub fn research_and_succession_for_ids<'a>(ids: &BTreeSet<&'a str>) -> ResearchSuccessionProfile {
    if ids.is_empty() {
        return ResearchSuccessionProfile::default();
    }
    ResearchSuccessionProfile {
        research_speed_bps: sum_trigger(ids, "tech.research_speed").clamp(-3000, 6000),
        prototype_insight: has_flag(ids, "tech.prototype_insight"),
        martyr_prestige_bonus: sum_trigger(ids, "succession.martyr_prestige").clamp(0, 20) as u16,
        workshop_cost_mul_bps: mul_bps_trigger(ids, "commerce.workshop_cost").clamp(5000, 15_000),
        credit_trust_delta: sum_trigger(ids, "commerce.credit_trust").clamp(-50, 50) as i16,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NpcRoleHint {
    GovernmentMinister,
    MilitaryCommander,
    EnterprisePrincipal,
    CivicLeader,
    DeputyHeir,
    CommonResident,
}

fn fnv1a(seed: u64, person_id: &str, salt: u64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64 ^ seed ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for b in person_id.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h ^ (h >> 33)
}

/// Deterministic, non-conflicting traits for any named NPC.
/// Never grants `PlayerOnly` traits and avoids random health/mortality penalties.
pub fn deterministic_npc_trait_ids(
    seed: u64,
    person_id: &str,
    role: NpcRoleHint,
    age_years: u32,
) -> Vec<&'static str> {
    let curated: Option<&[&str]> = match person_id {
        "person:historical_salisbury" => Some(&[
            "aristocratic_lineage",
            "prudent",
            "career_diplomat",
            "stubborn_reactionary",
        ]),
        "person:historical_yamagata_aritomo" => Some(&[
            "officer_family",
            "iron_fisted",
            "general_staff_graduate",
            "iron_bureaucrat",
        ]),
        "person:historical_william_mckinley" => Some(&[
            "eloquent",
            "pragmatic_realist",
            "organizer",
            "treaty_calculator",
        ]),
        "person:historical_delcasse" => Some(&[
            "career_diplomat",
            "secret_treaty_architect",
            "prudent",
            "analytical_mind",
        ]),
        "person:historical_waldeck_rousseau" => Some(&[
            "faction_mediator",
            "charter_drafter",
            "eloquent",
            "clean_administrator",
        ]),
        "person:historical_von_bulow" => Some(&[
            "career_diplomat",
            "opportunist_fence_sitter",
            "salon_celebrity",
            "eloquent",
        ]),
        "person:historical_witte" => Some(&[
            "railway_baron_eye",
            "sovereign_debt_broker",
            "industrial_magnate_mind",
            "iron_bureaucrat",
        ]),
        "person:historical_li_hongzhang" => Some(&[
            "provincial_strongman",
            "scheming_fox",
            "sovereign_debt_broker",
            "comprador_background",
        ]),
        _ => None,
    };

    let mut chosen = Vec::new();
    let mut try_push = |id: &str| {
        let Some(def) = trait_def(id) else {
            return;
        };
        if def.scope != TraitScope::Universal
            || age_years < u32::from(def.min_age)
            || chosen.iter().any(|&c| c == def.id.as_str())
            || exclusive_conflict(chosen.iter().copied(), &def.id).is_some()
        {
            return;
        }
        chosen.push(def.id.as_str());
    };

    if let Some(list) = curated {
        for &id in list {
            try_push(id);
        }
        return chosen;
    }

    const PERSONALITY_POOL: [&str; 14] = [
        "greedy",
        "incorruptible",
        "zealous_fanatic",
        "opportunist_fence_sitter",
        "prudent",
        "decisive",
        "affable",
        "suspicious",
        "iron_fisted",
        "merciful_lenient",
        "vindictive",
        "forgiving_nature",
        "scheming_fox",
        "vain_glory_seeker",
    ];
    const MIND_ORIGIN_POOL: [&str; 12] = [
        "pragmatic_realist",
        "analytical_mind",
        "sharp_intuition",
        "impoverished_scholar",
        "merchant_house_scion",
        "officer_family",
        "guild_artisan",
        "rural_gentry",
        "petty_clerk_roots",
        "focused",
        "hardworking",
        "eloquent",
    ];
    const ROLE_GOV_POOL: [&str; 8] = [
        "organizer",
        "iron_bureaucrat",
        "clean_administrator",
        "embezzling_rat",
        "faction_mediator",
        "provincial_strongman",
        "career_diplomat",
        "customs_veteran",
    ];
    const ROLE_MIL_POOL: [&str; 8] = [
        "veteran",
        "military_contacts",
        "quartermaster_mind",
        "blocking_commissar",
        "general_staff_graduate",
        "soldiers_beloved_officer",
        "warlord_retainer_chief",
        "shellproof_nerves",
    ];
    const ROLE_ENT_POOL: [&str; 8] = [
        "merchant",
        "financial_broker",
        "master_accountant",
        "hoarder_speculator",
        "industrial_magnate_mind",
        "paternal_employer",
        "union_buster",
        "maritime_shipping_hand",
    ];
    const ROLE_CIVIC_POOL: [&str; 8] = [
        "orator",
        "united_front_master",
        "labor_organizer",
        "secret_society_mentor",
        "brotherhood_loyalty",
        "clandestine_editor",
        "cadre_kingmaker",
        "street_demagogue",
    ];
    const ROLE_DEPUTY_POOL: [&str; 6] = [
        "brotherhood_loyalty",
        "affable",
        "hardworking",
        "underground_courier",
        "counter_surveillance_pro",
        "focused",
    ];
    const ROLE_COMMON_POOL: [&str; 6] = [
        "hardworking",
        "apprentice",
        "curious",
        "affable",
        "dockyard_coolie",
        "vernacular_writer",
    ];

    let pick = |pool: &[&'static str], salt: u64| -> &'static str {
        let idx = (fnv1a(seed, person_id, salt) as usize) % pool.len();
        pool[idx]
    };

    try_push(pick(&PERSONALITY_POOL, 1));
    try_push(pick(&PERSONALITY_POOL, 2));
    try_push(pick(&MIND_ORIGIN_POOL, 3));
    let role_pool: &[&'static str] = match role {
        NpcRoleHint::GovernmentMinister => &ROLE_GOV_POOL,
        NpcRoleHint::MilitaryCommander => &ROLE_MIL_POOL,
        NpcRoleHint::EnterprisePrincipal => &ROLE_ENT_POOL,
        NpcRoleHint::CivicLeader => &ROLE_CIVIC_POOL,
        NpcRoleHint::DeputyHeir => &ROLE_DEPUTY_POOL,
        NpcRoleHint::CommonResident => &ROLE_COMMON_POOL,
    };
    try_push(pick(role_pool, 4));
    try_push(pick(role_pool, 5));
    chosen
}
