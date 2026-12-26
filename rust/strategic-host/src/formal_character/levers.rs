use super::{
    growth::{BehaviorCounters, TraitNotice},
    pool::{ActiveLeader, LeaderPool},
    traits::{
        add_tag_with_physical_exclusivity, aggregate_action_coeffs, aggregate_preferences,
        compute_resonance, polity_default_tags, ActionCoeff4, PreferenceVec4, ResonanceReport,
    },
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, path::PathBuf};
use wwo_character_core::{Education, Family, Language, OpeningHealth, Prologue, Temperament, Youth};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StarterItem {
    #[default]
    Cash,
    Referral,
    Equity,
    Leverage,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoldenFinger {
    #[default]
    InsightFulcrum,
    AmplifyMobilization,
    DampenCrisis,
    CrossOrgBroker,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct QuickOpeningConfig {
    pub polity: String,
    pub place: String,
    pub origin_tags: Vec<String>,
    pub starter: StarterItem,
    pub golden_finger: GoldenFinger,
    #[serde(default = "default_true")]
    pub remember_last: bool,
}

fn default_true() -> bool {
    true
}

impl QuickOpeningConfig {
    pub fn to_prologue_and_health(
        &self,
        language: Option<Language>,
    ) -> (Prologue, Option<OpeningHealth>) {
        let has = |id: &str| self.origin_tags.iter().any(|tag| tag == id);
        let family = if has("gentry_heir") {
            Family::Wealthy
        } else if has("poor_laborer") {
            Family::Poor
        } else {
            Family::Ordinary
        };
        let education = if language.is_some()
            && (has("literate") || has("press_writer") || has("gentry_heir"))
        {
            Education::ReadingLessons
        } else {
            Education::HomeWork
        };
        let youth = if education == Education::ReadingLessons && has("press_writer") {
            Youth::AdvancedStudy
        } else if education == Education::ReadingLessons && has("merchant_clerk") {
            Youth::CommercialAssistant
        } else if has("guild_apprentice") {
            Youth::Apprentice
        } else {
            Youth::Labor
        };
        let temperament = if has("army_veteran") || has("local_networks") {
            Temperament::Persist
        } else if has("old_injury") {
            Temperament::Rescue
        } else {
            Temperament::Practice
        };
        let health = if has("old_injury") {
            Some(OpeningHealth::OldInjury)
        } else if has("robust_body") {
            Some(OpeningHealth::Strong)
        } else {
            None
        };
        (
            Prologue {
                age: 20,
                family,
                education,
                youth,
                temperament,
            },
            health,
        )
    }

    pub fn build_player_tags(&self) -> Vec<String> {
        let mut tags = polity_default_tags(&self.polity);
        for id in &self.origin_tags {
            add_tag_with_physical_exclusivity(&mut tags, id);
        }
        if !tags.iter().any(|t| t == "literate" || t == "illiterate") {
            let literate = tags.iter().any(|t| t == "press_writer" || t == "gentry_heir");
            add_tag_with_physical_exclusivity(
                &mut tags,
                if literate { "literate" } else { "illiterate" },
            );
        }
        tags
    }

    fn remembered_path() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .or_else(|| std::env::var_os("USERPROFILE"))?;
        Some(PathBuf::from(base).join("WWO").join("character_quick_opening_v2.json"))
    }

    pub fn load_preferences() -> Option<Self> {
        let path = Self::remembered_path()?;
        let bytes = fs::read(path).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn load_remembered() -> Option<Self> {
        Self::load_preferences().filter(|saved| saved.remember_last)
    }

    pub fn save_remembered(&self) {
        if !self.remember_last {
            self.persist_remember_flag();
            return;
        }
        if let Some(path) = Self::remembered_path() {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(bytes) = serde_json::to_vec_pretty(self) {
                let _ = fs::write(path, bytes);
            }
        }
    }

    pub fn persist_remember_flag(&self) {
        if let Some(path) = Self::remembered_path() {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(bytes) = serde_json::to_vec_pretty(self) {
                let _ = fs::write(path, bytes);
            }
        }
    }
}

pub fn rough_tier_zh(value: i16) -> &'static str {
    if value >= 125 {
        "极高"
    } else if value >= 108 {
        "偏高"
    } else if value >= 92 {
        "常规"
    } else if value >= 75 {
        "偏低"
    } else {
        "极低"
    }
}

pub fn rough_bar_fraction(value: i16, exact: bool) -> f32 {
    if exact {
        (f32::from(value) / 200.).clamp(0.05, 1.0)
    } else if value >= 125 {
        0.92
    } else if value >= 108 {
        0.74
    } else if value >= 92 {
        0.52
    } else if value >= 75 {
        0.34
    } else {
        0.16
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CharacterEngineState {
    #[serde(default, skip_serializing_if = "super::career::PlayerCareer::is_empty")]
    pub career: super::career::PlayerCareer,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commission: Option<super::career_events::Commission>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field_career: Option<super::career_events::FieldCareer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter: Option<StarterItem>,
    #[serde(default)]
    pub starter_referral_uses: u8,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub referral_orgs: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_equity_org: Option<String>,
    #[serde(default)]
    pub starter_equity_share_bps: u16,
    #[serde(default)]
    pub last_dividend_day: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_leverage_target: Option<String>,
    #[serde(default)]
    pub starter_leverage_used: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub leveraged_orgs: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub cash_bribed_orgs: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub golden_finger: Option<GoldenFinger>,
    #[serde(default)]
    pub golden_cooldown_until_day: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge_source_org: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brokered_pairs: Vec<(String, String, u32)>,
    #[serde(default, skip_serializing_if = "BehaviorCounters::is_zero")]
    pub counters: BehaviorCounters,
    #[serde(default, skip_serializing_if = "LeaderPool::is_empty")]
    pub pool: LeaderPool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<TraitNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_cash: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_negotiation_credit: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FulcrumReport {
    pub leader_name: String,
    pub leader_title: String,
    pub visible_tags: Vec<String>,
    pub hidden_tags_revealed: Vec<String>,
    pub hidden_count: usize,
    pub exact_revealed: bool,
    pub preference: PreferenceVec4,
    pub dominant_channel: &'static str,
    pub resonance: ResonanceReport,
    pub effective_threshold_pct: i32,
    pub friction_bp: u16,
    pub mobilization_bp: u16,
    pub cash_bribed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AmplifierPlan {
    pub mobilization_delta_bp: u16,
    pub friction_delta_bp: u16,
    pub ethos_mobilization_bp: u16,
    pub ethos_organization_bp: u16,
    pub unrest_delta_bp: u16,
    pub exposure_delta: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReducerPlan {
    pub exposure_reduction: u16,
    pub friction_reduction_bp: u16,
    pub ethos_relax_mobilization_bp: u16,
    pub ethos_saving_bp: u16,
    pub unrest_reduce_bp: u16,
}

pub const EXACT_PREFERENCE_SHARED_TAGS: usize = 3;

impl CharacterEngineState {
    pub fn is_empty(&self) -> bool {
        self.commission.is_none() && self.field_career.is_none() && self.career.is_empty() && self.player_tags.is_empty()
            && self.starter.is_none()
            && self.starter_referral_uses == 0
            && self.referral_orgs.is_empty()
            && self.starter_equity_org.is_none()
            && self.starter_equity_share_bps == 0
            && self.last_dividend_day == 0
            && self.starter_leverage_target.is_none()
            && !self.starter_leverage_used
            && self.leveraged_orgs.is_empty()
            && self.cash_bribed_orgs.is_empty()
            && self.golden_finger.is_none()
            && self.golden_cooldown_until_day == 0
            && self.bridge_source_org.is_none()
            && self.brokered_pairs.is_empty()
            && self.counters.is_zero()
            && self.pool.is_empty()
            && self.notices.is_empty()
            && self.last_cash.is_none()
            && self.last_negotiation_credit.is_none()
    }

    pub fn initialize_from_opening(
        &mut self,
        config: &QuickOpeningConfig,
    ) {
        self.career = Default::default();
        self.player_tags = config.build_player_tags();
        self.cash_bribed_orgs.clear();
        self.counters = BehaviorCounters::default();
        self.notices.clear();
    }

    pub fn player_action_coeffs(&self) -> ActionCoeff4 {
        aggregate_action_coeffs(&self.player_tags)
    }

    pub fn player_preferences(&self) -> PreferenceVec4 {
        aggregate_preferences(&self.player_tags)
    }

    // Old saves store rendered notices. Keep their history intact on disk.
    pub fn visible_notices(&self) -> impl DoubleEndedIterator<Item = &TraitNotice> {
        self.notices.iter().filter(|notice| {
            let text = notice.message.as_str();
            !(text.starts_with("向 ") && text.ends_with(" 递交介绍信（门槛 -20%）")
                || text.starts_with("亮出把柄强撬 ") && text.ends_with("（门槛 -25%，风险上升）")
                || text.starts_with("撮合 ") && text.contains(" ↔ ") && text.ends_with(" 合作（30 日）")
                || text.starts_with("股权实账分红 +") && text.ends_with(" 生丁"))
        })
    }

    /// Core lever 1: inspect leader fulcrum (4-dim preferences and tag resonance).
    pub fn evaluate_fulcrum(&self, org_id: &str, _day: u32) -> Option<FulcrumReport> {
        let leader = self.pool.active.get(org_id)?;
        let all_tags = leader.all_tags();
        let mut resonance = compute_resonance(&self.player_tags, &all_tags);
        let pref = aggregate_preferences(&all_tags);
        let exact_revealed = resonance.shared_tags.len() >= EXACT_PREFERENCE_SHARED_TAGS;
        let cash_bribed = self.cash_bribed_orgs.contains(org_id);
        let mut discount = resonance.threshold_discount_pct;
        if cash_bribed {
            discount += 12;
        }
        resonance.threshold_discount_pct = discount.clamp(0, 65);
        let effective_threshold_pct = (100 - resonance.threshold_discount_pct).clamp(35, 115);

        Some(FulcrumReport {
            leader_name: leader.name.clone(),
            leader_title: leader.title.clone(),
            visible_tags: leader.tags.clone(),
            hidden_tags_revealed: if exact_revealed {
                leader.hidden_tags.clone()
            } else {
                Vec::new()
            },
            hidden_count: leader.hidden_tags.len(),
            exact_revealed,
            preference: pref,
            dominant_channel: pref.dominant_label_zh(),
            resonance,
            effective_threshold_pct,
            friction_bp: leader.friction_bp,
            mobilization_bp: leader.mobilization_bp,
            cash_bribed,
        })
    }

    /// Core lever 2: compute bounded mobilization amplification (never buffs factory/farm/mine output).
    pub fn compute_amplifier(&self, org_id: &str, _day: u32) -> Option<AmplifierPlan> {
        let leader = self.pool.active.get(org_id)?;
        let coeffs = self.player_action_coeffs();
        let all_tags = leader.all_tags();
        let res = compute_resonance(&self.player_tags, &all_tags);
        let scale = (i32::from(coeffs.mobilization) + res.mobilization_bonus_pct)
            .clamp(60, 280);
        let mobilization_delta_bp = (450 * scale / 100).clamp(200, 1600) as u16;
        let friction_delta_bp = if coeffs.stability >= 115 { 100 } else { 220 };
        let ethos_mobilization_bp = (90 * scale / 100).clamp(30, 250) as u16;
        let ethos_organization_bp = if !res.shared_tags.is_empty() || coeffs.efficiency >= 110 {
            (40 * scale / 100).clamp(15, 120) as u16
        } else {
            0
        };
        let unrest_delta_bp = (140 * scale / 100 - (i32::from(coeffs.stability) - 100)).clamp(50, 450) as u16;
        let exposure_delta = (150 * scale / 100 - (i32::from(coeffs.stealth_risk) - 100)).clamp(60, 400) as u16;
        Some(AmplifierPlan {
            mobilization_delta_bp,
            friction_delta_bp,
            ethos_mobilization_bp,
            ethos_organization_bp,
            unrest_delta_bp,
            exposure_delta,
        })
    }

    /// Core lever 3: compute bounded crisis/friction/exposure dampening.
    pub fn compute_reducer(&self, org_id: &str, _day: u32) -> Option<ReducerPlan> {
        let leader = self.pool.active.get(org_id)?;
        let coeffs = self.player_action_coeffs();
        let all_tags = leader.all_tags();
        let res = compute_resonance(&self.player_tags, &all_tags);
        let scale = (i32::from(coeffs.stability) / 2
            + i32::from(coeffs.stealth_risk) / 2
            + res.threshold_discount_pct)
            .clamp(60, 280);
        let exposure_reduction = (160 * scale / 100).clamp(80, 520) as u16;
        let friction_reduction_bp = (500 * scale / 100).clamp(250, 1900) as u16;
        let ethos_relax_mobilization_bp = (70 * scale / 100).clamp(25, 200) as u16;
        let ethos_saving_bp = (42 * scale / 100).clamp(15, 120) as u16;
        let unrest_reduce_bp = (180 * scale / 100).clamp(60, 500) as u16;
        Some(ReducerPlan {
            exposure_reduction,
            friction_reduction_bp,
            ethos_relax_mobilization_bp,
            ethos_saving_bp,
            unrest_reduce_bp,
        })
    }
}

pub fn active_leader_summary(leader: &ActiveLeader) -> String {
    format!("{}（{}）", leader.name, leader.title)
}
