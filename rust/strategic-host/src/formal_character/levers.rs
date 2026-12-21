use super::{
    growth::{BehaviorCounters, TraitNotice},
    pool::{ActiveLeader, LeaderPool},
    traits::{
        add_tag_with_physical_exclusivity, aggregate_action_coeffs, aggregate_preferences,
        compute_resonance, polity_default_tags, ActionCoeff4, PreferenceVec4, ResonanceReport,
    },
};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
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

impl StarterItem {
    pub const ALL: [Self; 4] = [Self::Cash, Self::Referral, Self::Equity, Self::Leverage];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Cash => "现金",
            Self::Referral => "介绍信",
            Self::Equity => "股权",
            Self::Leverage => "把柄",
        }
    }

    pub fn summary_zh(self) -> &'static str {
        match self {
            Self::Cash => "开局入账额外现金 180 生丁",
            Self::Referral => "附带初始人脉 +250",
            Self::Equity => "开局现金 +100 并登记本地商号意向",
            Self::Leverage => "锁定本地政府关键线索",
        }
    }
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

impl GoldenFinger {
    pub const ALL: [Self; 4] = [
        Self::InsightFulcrum,
        Self::AmplifyMobilization,
        Self::DampenCrisis,
        Self::CrossOrgBroker,
    ];

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::InsightFulcrum => "透视底牌",
            Self::AmplifyMobilization => "放大动员",
            Self::DampenCrisis => "压制危机",
            Self::CrossOrgBroker => "跨组织撮合",
        }
    }

    pub fn summary_zh(self) -> &'static str {
        match self {
            Self::InsightFulcrum => "直接查看头目 4 维偏好数值",
            Self::AmplifyMobilization => "放大组织动员推进效果",
            Self::DampenCrisis => "强力压低摩擦与自身暴露",
            Self::CrossOrgBroker => "兼顾共振折让与跨组织推进",
        }
    }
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
        let education = if language.is_some() && (has("literate") || has("press_writer") || has("gentry_heir")) {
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

    /// Initial cash endowment applied strictly inside `Ledger::initialize_people`.
    pub fn opening_cash_bonus(&self) -> i64 {
        match self.starter {
            StarterItem::Cash => 180,
            StarterItem::Equity => 100,
            StarterItem::Referral | StarterItem::Leverage => 0,
        }
    }

    pub fn build_player_tags(&self) -> Vec<String> {
        let mut tags = polity_default_tags(&self.polity);
        for id in &self.origin_tags {
            add_tag_with_physical_exclusivity(&mut tags, id);
        }
        if !tags.iter().any(|t| t == "literate" || t == "illiterate") {
            let literate = tags.iter().any(|t| t == "press_writer" || t == "gentry_heir");
            add_tag_with_physical_exclusivity(&mut tags, if literate { "literate" } else { "illiterate" });
        }
        tags
    }

    fn remembered_path() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(base).join("WWO").join("character_quick_opening_v2.json"))
    }

    pub fn load_remembered() -> Option<Self> {
        let path = Self::remembered_path()?;
        let bytes = fs::read(path).ok()?;
        let parsed: Self = serde_json::from_slice(&bytes).ok()?;
        parsed.remember_last.then_some(parsed)
    }

    pub fn save_remembered(&self) {
        if !self.remember_last {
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
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CharacterEngineState {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter: Option<StarterItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_equity_org: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_leverage_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub golden_finger: Option<GoldenFinger>,
    #[serde(default, skip_serializing_if = "BehaviorCounters::is_zero")]
    pub counters: BehaviorCounters,
    #[serde(default, skip_serializing_if = "LeaderPool::is_empty")]
    pub pool: LeaderPool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<TraitNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_cash: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FulcrumReport {
    pub leader_name: String,
    pub leader_title: String,
    pub leader_tags: Vec<String>,
    pub exact_revealed: bool,
    pub preference: Option<PreferenceVec4>,
    pub dominant_channel: &'static str,
    pub resonance: ResonanceReport,
    pub friction_bp: u16,
    pub mobilization_bp: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AmplifierPlan {
    pub influence_gain: u16,
    pub mobilization_delta_bp: u16,
    pub friction_delta_bp: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReducerPlan {
    pub exposure_reduction: u16,
    pub friction_reduction_bp: u16,
}

impl CharacterEngineState {
    pub fn is_empty(&self) -> bool {
        self.player_tags.is_empty()
            && self.starter.is_none()
            && self.starter_equity_org.is_none()
            && self.starter_leverage_target.is_none()
            && self.golden_finger.is_none()
            && self.counters.is_zero()
            && self.pool.is_empty()
            && self.notices.is_empty()
            && self.last_cash.is_none()
    }

    pub fn initialize_from_opening(
        &mut self,
        config: &QuickOpeningConfig,
        equity_org: Option<String>,
        leverage_target: Option<String>,
    ) {
        self.player_tags = config.build_player_tags();
        self.starter = Some(config.starter);
        self.starter_equity_org = equity_org;
        self.starter_leverage_target = leverage_target;
        self.golden_finger = Some(config.golden_finger);
        self.counters = BehaviorCounters::default();
        self.notices.clear();
    }

    pub fn player_action_coeffs(&self) -> ActionCoeff4 {
        aggregate_action_coeffs(&self.player_tags)
    }

    pub fn player_preferences(&self) -> PreferenceVec4 {
        aggregate_preferences(&self.player_tags)
    }

    /// Core lever 1: inspect leader fulcrum (4-dim preferences and tag resonance).
    pub fn evaluate_fulcrum(&self, org_id: &str) -> Option<FulcrumReport> {
        let leader = self.pool.active.get(org_id)?;
        let mut resonance = compute_resonance(&self.player_tags, &leader.tags);
        if self.golden_finger == Some(GoldenFinger::CrossOrgBroker) {
            resonance.threshold_discount_pct = (resonance.threshold_discount_pct + 8).clamp(0, 45);
        }
        let pref = aggregate_preferences(&leader.tags);
        let exact_revealed = self.golden_finger == Some(GoldenFinger::InsightFulcrum)
            || resonance.shared_tags.len() >= 3;
        Some(FulcrumReport {
            leader_name: leader.name.clone(),
            leader_title: leader.title.clone(),
            leader_tags: leader.tags.clone(),
            exact_revealed,
            preference: exact_revealed.then_some(pref),
            dominant_channel: pref.dominant_label_zh(),
            resonance,
            friction_bp: leader.friction_bp,
            mobilization_bp: leader.mobilization_bp,
        })
    }

    /// Core lever 2: compute bounded mobilization amplification (never buffs factory/farm/mine output).
    pub fn compute_amplifier(&self, org_id: &str) -> Option<AmplifierPlan> {
        let leader = self.pool.active.get(org_id)?;
        let coeffs = self.player_action_coeffs();
        let res = compute_resonance(&self.player_tags, &leader.tags);
        let gf_bonus = match self.golden_finger {
            Some(GoldenFinger::AmplifyMobilization) => 45,
            Some(GoldenFinger::CrossOrgBroker) => 20,
            _ => 0,
        };
        let scale = (i32::from(coeffs.mobilization) + res.mobilization_bonus_pct + gf_bonus).clamp(60, 260);
        let influence_gain = (180 * scale / 100).clamp(80, 600) as u16;
        let mobilization_delta_bp = (450 * scale / 100).clamp(200, 1500) as u16;
        let friction_delta_bp = if coeffs.stability >= 115 { 100 } else { 220 };
        Some(AmplifierPlan {
            influence_gain,
            mobilization_delta_bp,
            friction_delta_bp,
        })
    }

    /// Core lever 3: compute bounded crisis/friction/exposure dampening.
    pub fn compute_reducer(&self, org_id: &str) -> Option<ReducerPlan> {
        let leader = self.pool.active.get(org_id)?;
        let coeffs = self.player_action_coeffs();
        let res = compute_resonance(&self.player_tags, &leader.tags);
        let gf_bonus = match self.golden_finger {
            Some(GoldenFinger::DampenCrisis) => 55,
            Some(GoldenFinger::CrossOrgBroker) => 20,
            _ => 0,
        };
        let scale = (i32::from(coeffs.stability) / 2 + i32::from(coeffs.stealth_risk) / 2
            + res.threshold_discount_pct + gf_bonus)
            .clamp(60, 260);
        let exposure_reduction = (160 * scale / 100).clamp(80, 500) as u16;
        let friction_reduction_bp = (500 * scale / 100).clamp(250, 1800) as u16;
        Some(ReducerPlan {
            exposure_reduction,
            friction_reduction_bp,
        })
    }
}

pub fn active_leader_summary(leader: &ActiveLeader) -> String {
    format!("{}（{}）", leader.name, leader.title)
}
