//! Local political attention, not a production modifier or a change of anyone's faith.
//! Keep one stock of recent printed circulation per district rather than one record per issue.
use super::parliament::Bill;
use crate::formal_bootstrap::ideology::Ideology;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct DistrictPress {
    #[serde(default)] paper_kg: [u64; 4],
    #[serde(default)] attention: [u16; 4],
    #[serde(default)] pub(crate) last_day: Option<i64>,
    #[serde(default)] pub(crate) recent_lost: Option<u64>,
    #[serde(default)] pub(crate) government: Option<String>,
}

// These are game circulation assumptions, not census statistics.
pub(crate) const HEADLINES: [&str; 4] = ["改良", "民族", "劳工", "守成"];

impl DistrictPress {
    pub(crate) fn record_issue(&mut self, stance: Ideology, kg: u64) {
        let i = match stance {
            Ideology::Liberal => 0, Ideology::Nationalist | Ideology::Militarist => 1,
            Ideology::Socialist => 2, Ideology::Conservative => 3,
        };
        self.paper_kg[i] = self.paper_kg[i].saturating_add(kg);
    }

    pub(crate) fn has_press(&self) -> bool { self.paper_kg.iter().any(|&x| x > 0) }
    pub(crate) fn live(&self) -> bool { self.has_press() || self.attention.iter().any(|&x| x > 0) }
    pub(crate) fn valid(&self, today: i64) -> bool {
        self.last_day.is_none_or(|d| (0..=today).contains(&d))
            && self.attention.iter().all(|&a| a <= 10_000)
    }

    /// Different titles compete for the same literate population. A kilogram of
    /// paper allows at most forty 25g copies. One reader cannot vote forty times.
    pub(crate) fn close(&mut self, residents: u64, readers: u64, subjects: [bool;4]) -> Option<usize> {
        let stock = std::mem::take(&mut self.paper_kg);
        let total: u128 = stock.iter().map(|&k| u128::from(k)).sum();
        let circulation = (total * 40).min(u128::from(readers.min(residents)));
        let mut leading = None;
        let mut highest = 0;
        for i in 0..4 {
            let heard = if subjects[i] && total > 0 && residents > 0 {
                // Divide before scaling to keep even corrupted large counters safe.
                let voices = circulation * u128::from(stock[i]) / total;
                (voices * 10_000 / u128::from(residents)) as u16
            } else { 0 };
            self.attention[i] = ((u32::from(self.attention[i]) + u32::from(heard)) / 2) as u16;
            if heard > highest { highest = heard; leading = Some(i); }
        }
        leading
    }

    /// The circulating papers change the weight of constituent arguments on a
    /// specific bill. A tax cut and a tax rise do not get the same response.
    pub(crate) fn ballot(&self, bill: Bill, class: usize) -> i32 {
        let [reform, national, labor, conservative] = self.attention.map(i32::from);
        match bill {
            Bill::Rates { domestic_delta, customs_delta } => {
                -domestic_delta.signum() * (reform + labor * if class <= 1 { 2 } else { 1 } + conservative) / 24
                    + customs_delta.signum() * (national - labor) / 24
            }
            Bill::Labor(_) => (labor + reform - conservative) / 16,
            Bill::Settlement(_) | Bill::Demand(_) => 0, // no editorial mandate inferred from wartime opinion
            Bill::WarDebt(_) => (national - conservative - labor) / 16,
            Bill::Army(_) | Bill::Navy(_) => (national - reform - labor) / 16,
        }
    }
}
