use super::traits::add_tag_with_physical_exclusivity;
use serde::{Deserialize, Serialize};

const MAX_NOTICES: usize = 8;

/// Fixed integer counters only; never accumulates daily rolling logs.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct BehaviorCounters {
    pub wounds: u16,
    pub consecutive_profit_days: u16,
    pub consecutive_loss_days: u16,
    pub defaults: u16,
    pub high_exposure_ticks: u16,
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

fn push_notice(notices: &mut Vec<TraitNotice>, day: u32, message: impl Into<String>) {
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
        push_notice(notices, day, "多次负伤：获得特质「百战留疤」");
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
            push_notice(notices, day, "连续盈利：获得特质「信誉殷实」");
        }
    } else if delta < 0 {
        counters.consecutive_loss_days = counters.consecutive_loss_days.saturating_add(1);
        counters.consecutive_profit_days = 0;
        if counters.consecutive_loss_days >= 14
            && add_tag_with_physical_exclusivity(tags, "bankrupt_hardened")
        {
            push_notice(notices, day, "连续亏损：获得特质「破产淬炼」");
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
        push_notice(notices, day, "多次违约：获得特质「失信前科」");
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
        push_notice(notices, day, "长期高暴露：获得特质「密档盯防」");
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
        push_notice(notices, day, "反复撬动组织：获得特质「纵横撮合者」");
    }
}
