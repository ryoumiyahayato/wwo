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
            Self::Cash => "可实账撬动物质型头目",
            Self::Referral => "消耗 1 次介绍信，直降目标门槛 20%",
            Self::Equity => "绑定本地企业 5% 分红权（每 7 日按实账派发）",
            Self::Leverage => "可强撬目标把柄轴，降门槛 25% 但伴随暴露风险",
        }
    }

    pub fn opening_cash_bonus(self) -> i64 {
        match self {
            Self::Cash => 180,
            Self::Equity => 100,
            Self::Referral | Self::Leverage => 0,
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
            Self::InsightFulcrum => "直接显露隐藏特质与精确 4 维偏好",
            Self::AmplifyMobilization => "放大器获 5 日冷却强推加成",
            Self::DampenCrisis => "缩小器获 5 日冷却强压震荡加成",
            Self::CrossOrgBroker => "以自身共享标签撮合两个低共振组织（7 日冷却）",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct QuickOpeningConfig {
    pub polity: String,
    pub place: String,
    pub origin_tags: Vec<String>,
    pub starter: StarterItem,
    // Old preference strings deserialize as Some; missing means no debug ability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub golden_finger: Option<GoldenFinger>,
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

    /// Initial cash endowment applied strictly inside `Ledger::initialize_people`.
    pub fn opening_cash_bonus(&self) -> i64 {
        self.starter.opening_cash_bonus()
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
        #[cfg(windows)]
        if let Some(paths) = crate::bundled_paths::PATHS.get() {
            return Some(paths.profile.join("character_quick_opening_v2.json"));
        }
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

// Only actual encounters carry a personal benefit or cooldown. The office
// contact cache can disappear on delegation and come back on resumption.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Encounter {
    actor: String,
    organization: String,
    officer: String,
}

impl Encounter {
    fn new(actor: &str, organization: &str, officer: &str) -> Self {
        Self { actor: actor.into(), organization: organization.into(), officer: officer.into() }
    }

    fn matches(&self, actor: &str, organization: &str, officer: &str) -> bool {
        self.actor == actor && self.organization == organization && self.officer == officer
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    starter_encounter: Option<Encounter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lever_cooldowns: Vec<(Encounter, u32)>,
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
    pub cooldown_remaining_days: u32,
    pub is_bridge_source: bool,
    pub brokered_with: Vec<String>,
    pub referral_applied: bool,
    pub leverage_applied: bool,
    pub cash_bribed: bool,
    pub equity_bound: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AmplifierPlan {
    pub mobilization_delta_bp: u16,
    pub friction_delta_bp: u16,
    pub ethos_mobilization_bp: u16,
    pub ethos_organization_bp: u16,
    pub unrest_delta_bp: u16,
    pub exposure_delta: u16,
    pub used_golden_surge: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReducerPlan {
    pub exposure_reduction: u16,
    pub friction_reduction_bp: u16,
    pub ethos_relax_mobilization_bp: u16,
    pub ethos_saving_bp: u16,
    pub unrest_reduce_bp: u16,
    pub used_golden_surge: bool,
}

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
            && self.starter_encounter.is_none()
            && self.lever_cooldowns.is_empty()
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
        equity_org: Option<String>,
        leverage_target: Option<String>,
    ) {
        self.career = Default::default();
        self.player_tags = config.build_player_tags();
        self.starter = Some(config.starter);
        self.starter_referral_uses = u8::from(config.starter == StarterItem::Referral);
        self.referral_orgs.clear();
        self.starter_equity_share_bps = if equity_org.is_some() { 500 } else { 0 };
        self.starter_equity_org = equity_org;
        self.last_dividend_day = 0;
        self.starter_leverage_target = leverage_target;
        self.starter_leverage_used = false;
        self.leveraged_orgs.clear();
        self.starter_encounter = None;
        self.lever_cooldowns.clear();
        self.cash_bribed_orgs.clear();
        self.golden_finger = config.golden_finger;
        self.golden_cooldown_until_day = 0;
        self.bridge_source_org = None;
        self.brokered_pairs.clear();
        self.counters = BehaviorCounters::default();
        self.notices.clear();
    }

    pub fn player_action_coeffs(&self) -> ActionCoeff4 {
        aggregate_action_coeffs(&self.player_tags)
    }

    pub fn player_preferences(&self) -> PreferenceVec4 {
        aggregate_preferences(&self.player_tags)
    }

    pub fn cooldown_remaining(&self, day: u32) -> u32 {
        self.golden_cooldown_until_day.saturating_sub(day)
    }

    pub(crate) fn record_starter_encounter(&mut self, actor: &str, org: &str, officer: &str) {
        self.starter_encounter = Some(Encounter::new(actor, org, officer));
    }

    fn personal_benefits(&self, actor: &str, org: &str, leader: &ActiveLeader) -> (bool, bool) {
        // An old organization-only entry cannot identify either participant.
        let Some(officer) = leader.bound_person_id.as_deref() else { return (false, false) };
        if !self.starter_encounter.as_ref().is_some_and(|e| e.matches(actor, org, officer)) {
            return (false, false);
        }
        (self.starter == Some(StarterItem::Referral) && self.referral_orgs.contains(org),
            self.starter == Some(StarterItem::Leverage) && self.leveraged_orgs.contains(org))
    }

    pub(crate) fn relinquish_starter_contacts(&mut self) {
        self.starter_referral_uses = 0;
        if self.starter == Some(StarterItem::Leverage) {
            if !self.starter_leverage_used { self.starter = None; }
            self.starter_leverage_target = None;
        }
        self.starter_encounter = None;
    }

    pub(crate) fn prune_lever_cooldowns(&mut self, actor: &str, day: u32) {
        self.lever_cooldowns.retain(|(e, until)| e.actor == actor && *until > day);
    }

    pub(crate) fn begin_lever_cooldown(&mut self, actor: &str, org: &str, officer: &str, day: u32)
        -> Result<(), u32> {
        self.prune_lever_cooldowns(actor, day);
        if let Some((_, until)) = self.lever_cooldowns.iter().find(|(e, _)| e.matches(actor, org, officer)) {
            return Err(*until - day);
        }
        self.lever_cooldowns.push((Encounter::new(actor, org, officer), day.saturating_add(15)));
        Ok(())
    }

    /// Core lever 1: inspect leader fulcrum (4-dim preferences and tag resonance).
    pub fn evaluate_fulcrum(&self, actor: &str, org_id: &str, day: u32) -> Option<FulcrumReport> {
        let leader = self.pool.active.get(org_id)?;
        let all_tags = leader.all_tags();
        let mut resonance = compute_resonance(&self.player_tags, &all_tags);
        let pref = aggregate_preferences(&all_tags);
        let exact_revealed = self.golden_finger == Some(GoldenFinger::InsightFulcrum)
            || resonance.shared_tags.len() >= 3;

        let (referral_applied, leverage_applied) = self.personal_benefits(actor, org_id, leader);
        let cash_bribed = self.cash_bribed_orgs.contains(org_id);
        let equity_bound = self.starter_equity_org.as_deref() == Some(org_id);

        let mut discount = resonance.threshold_discount_pct;
        if self.golden_finger == Some(GoldenFinger::CrossOrgBroker) {
            discount += 8;
        }
        if referral_applied {
            discount += 20;
        }
        if leverage_applied {
            discount += 25;
        }
        if cash_bribed {
            discount += 12;
        }
        if equity_bound {
            discount += 10;
        }
        resonance.threshold_discount_pct = discount.clamp(0, 65);
        let effective_threshold_pct = (100 - resonance.threshold_discount_pct).clamp(35, 115);

        let brokered_with = self
            .brokered_pairs
            .iter()
            .filter(|(_, _, until)| *until > day)
            .filter_map(|(a, b, _)| {
                if a == org_id {
                    Some(b.clone())
                } else if b == org_id {
                    Some(a.clone())
                } else {
                    None
                }
            })
            .collect();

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
            cooldown_remaining_days: self.cooldown_remaining(day),
            is_bridge_source: self.bridge_source_org.as_deref() == Some(org_id),
            brokered_with,
            referral_applied,
            leverage_applied,
            cash_bribed,
            equity_bound,
        })
    }

    /// Core lever 2: compute bounded mobilization amplification (never buffs factory/farm/mine output).
    pub fn compute_amplifier(&self, actor: &str, org_id: &str, day: u32) -> Option<AmplifierPlan> {
        let leader = self.pool.active.get(org_id)?;
        let coeffs = self.player_action_coeffs();
        let all_tags = leader.all_tags();
        let res = compute_resonance(&self.player_tags, &all_tags);
        let surge_ready = self.golden_finger == Some(GoldenFinger::AmplifyMobilization)
            && day >= self.golden_cooldown_until_day;
        let gf_bonus = if surge_ready {
            65
        } else if self.golden_finger == Some(GoldenFinger::CrossOrgBroker) {
            20
        } else {
            0
        };
        let (referral, leverage) = self.personal_benefits(actor, org_id, leader);
        let starter_bonus = i32::from(referral) * 15 + i32::from(leverage) * 20;
        let scale = (i32::from(coeffs.mobilization) + res.mobilization_bonus_pct + gf_bonus + starter_bonus)
            .clamp(60, 280);
        let mobilization_delta_bp = (450 * scale / 100).clamp(200, 1600) as u16;
        let friction_delta_bp = if coeffs.stability >= 115 { 100 } else { 220 };
        let ethos_mobilization_bp = (90 * scale / 100).clamp(30, 250) as u16;
        let ethos_organization_bp = if !res.shared_tags.is_empty() || surge_ready || coeffs.efficiency >= 110 {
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
            used_golden_surge: surge_ready,
        })
    }

    /// Core lever 3: compute bounded crisis/friction/exposure dampening.
    pub fn compute_reducer(&self, org_id: &str, day: u32) -> Option<ReducerPlan> {
        let leader = self.pool.active.get(org_id)?;
        let coeffs = self.player_action_coeffs();
        let all_tags = leader.all_tags();
        let res = compute_resonance(&self.player_tags, &all_tags);
        let surge_ready = self.golden_finger == Some(GoldenFinger::DampenCrisis)
            && day >= self.golden_cooldown_until_day;
        let gf_bonus = if surge_ready {
            70
        } else if self.golden_finger == Some(GoldenFinger::CrossOrgBroker) {
            20
        } else {
            0
        };
        let scale = (i32::from(coeffs.stability) / 2
            + i32::from(coeffs.stealth_risk) / 2
            + res.threshold_discount_pct
            + gf_bonus)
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
            used_golden_surge: surge_ready,
        })
    }
}

pub fn active_leader_summary(leader: &ActiveLeader) -> String {
    format!("{}（{}）", leader.name, leader.title)
}
