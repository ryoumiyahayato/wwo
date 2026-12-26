use super::traits::add_tag_with_physical_exclusivity;
use serde::{Deserialize, Serialize};

const MAX_NOTICES: usize = 8;

/// Fixed integer counters only; never accumulates daily rolling logs.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct BehaviorCounters {
    #[serde(default)]
    pub wounds: u16,
    #[serde(default)]
    pub consecutive_profit_days: u16,
    #[serde(default)]
    pub consecutive_loss_days: u16,
    #[serde(default)]
    pub defaults: u16,
    #[serde(default)]
    pub high_exposure_ticks: u16,
    #[serde(default)]
    pub fulcrum_inspections: u16,
    #[serde(default)]
    pub amplify_uses: u16,
    #[serde(default)]
    pub reduce_uses: u16,
    #[serde(default)]
    pub lever_uses: u16,
}

impl BehaviorCounters {
    pub fn is_zero(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TraitNotice {
    pub day: u32,
    pub message: String,
}

pub fn push_short_notice(notices: &mut Vec<TraitNotice>, day: u32, message: impl Into<String>) {
    if notices.len() >= MAX_NOTICES {
        let drop_count = notices.len() + 1 - MAX_NOTICES;
        notices.drain(0..drop_count);
    }
    notices.push(TraitNotice {
        day,
        message: message.into(),
    });
}

pub fn record_wound(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
) {
    counters.wounds = counters.wounds.saturating_add(1);
    if counters.wounds >= 2 && add_tag_with_physical_exclusivity(tags, "scarred_veteran") {
        push_short_notice(notices, day, "多次负伤：获得「百战留疤」");
    }
    if counters.wounds >= 4 && add_tag_with_physical_exclusivity(tags, "old_injury") {
        push_short_notice(notices, day, "重伤积累：体格转为「陈年旧伤」");
    }
}

pub fn record_cash_delta(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
    delta: i64,
) {
    if delta > 0 {
        counters.consecutive_profit_days = counters.consecutive_profit_days.saturating_add(1);
        counters.consecutive_loss_days = 0;
        if counters.consecutive_profit_days >= 14
            && add_tag_with_physical_exclusivity(tags, "solvent_magnate")
        {
            push_short_notice(notices, day, "连续盈利：获得「信誉殷实」");
        }
    } else if delta < 0 {
        counters.consecutive_loss_days = counters.consecutive_loss_days.saturating_add(1);
        counters.consecutive_profit_days = 0;
        if counters.consecutive_loss_days >= 14
            && add_tag_with_physical_exclusivity(tags, "bankrupt_hardened")
        {
            push_short_notice(notices, day, "连续亏损：获得「破产淬炼」");
        }
    }
}

pub fn record_default(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
) {
    counters.defaults = counters.defaults.saturating_add(1);
    if counters.defaults >= 2 && add_tag_with_physical_exclusivity(tags, "serial_defaulter") {
        push_short_notice(notices, day, "多次违约：获得「失信前科」");
    }
}

pub fn record_high_exposure(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
) {
    counters.high_exposure_ticks = counters.high_exposure_ticks.saturating_add(1);
    if counters.high_exposure_ticks >= 5
        && add_tag_with_physical_exclusivity(tags, "hunted_fugitive")
    {
        push_short_notice(notices, day, "长期高暴露：获得「密档盯防」");
    }
}

pub fn record_fulcrum_inspection(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
) {
    counters.fulcrum_inspections = counters.fulcrum_inspections.saturating_add(1);
    if counters.fulcrum_inspections >= 4 && add_tag_with_physical_exclusivity(tags, "keen_judge") {
        push_short_notice(notices, day, "反复研判头目：获得「识人敏锐」");
    }
}

pub fn record_amplify_use(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
) {
    counters.amplify_uses = counters.amplify_uses.saturating_add(1);
    counters.lever_uses = counters.lever_uses.saturating_add(1);
    if counters.amplify_uses >= 3 && add_tag_with_physical_exclusivity(tags, "crowd_igniter") {
        push_short_notice(notices, day, "多次加强组织动员：获得「煽动干才」");
    }
    if counters.lever_uses >= 5 && add_tag_with_physical_exclusivity(tags, "pragmatic_broker") {
        push_short_notice(notices, day, "反复撬动组织：获得「纵横撮合者」");
    }
}

pub fn record_reduce_use(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
) {
    counters.reduce_uses = counters.reduce_uses.saturating_add(1);
    counters.lever_uses = counters.lever_uses.saturating_add(1);
    if counters.reduce_uses >= 3 && add_tag_with_physical_exclusivity(tags, "crisis_firefighter") {
        push_short_notice(notices, day, "多次稳局减压：获得「稳局能臣」");
    }
    if counters.lever_uses >= 5 && add_tag_with_physical_exclusivity(tags, "pragmatic_broker") {
        push_short_notice(notices, day, "反复撬动组织：获得「纵横撮合者」");
    }
}

pub fn record_lever_use(
    tags: &mut Vec<String>,
    counters: &mut BehaviorCounters,
    notices: &mut Vec<TraitNotice>,
    day: u32,
) {
    counters.lever_uses = counters.lever_uses.saturating_add(1);
    if counters.lever_uses >= 5 && add_tag_with_physical_exclusivity(tags, "pragmatic_broker") {
        push_short_notice(notices, day, "反复撬动组织：获得「纵横撮合者」");
    }
}
