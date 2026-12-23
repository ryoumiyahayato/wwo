//! Sovereign grades feed the dealing haircut after the existing confirmation window.
use super::*;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) enum Regime { K, G, Q, P, L, M }

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SovereignRating { C, B, Bbb, A, APlus, Aa, AaPlus, Aaa, DomesticB, DomesticC, Nr, Unissued, Suspended }

impl SovereignRating {
    // Scenario haircuts, not interest payments. Keep an unrated domestic
    // claim distinct from a default and from an empty issue.
    pub(super) fn credit_bp(self) -> i64 {
        use SovereignRating::*;
        match self {
            Aaa => 10_000, AaPlus => 9_800, Aa => 9_600,
            APlus => 9_300, A => 9_000, Bbb => 8_500,
            B | DomesticB => 7_500, C | DomesticC => 5_000,
            Nr => 7_000, Unissued => 0, Suspended => 3_000,
        }
    }
}

const RANK: [SovereignRating; 8] = [
    SovereignRating::C, SovereignRating::B, SovereignRating::Bbb, SovereignRating::A,
    SovereignRating::APlus, SovereignRating::Aa, SovereignRating::AaPlus, SovereignRating::Aaa,
];

fn mandates() -> &'static BTreeMap<String, (Regime,bool)> {
    #[derive(Deserialize)]
    struct Row { issuer: String, regime: Regime, #[serde(default)] rediscount_window: bool }
    static REGIMES: OnceLock<BTreeMap<String, (Regime,bool)>> = OnceLock::new();
    REGIMES.get_or_init(|| {
        let rows: Vec<Row> = serde_json::from_str(include_str!(
            "../../../../../data/formal/build494/credit.json"
        )).expect("pinned Build 494 issuer annex");
        rows.into_iter().map(|row| (row.issuer, (row.regime,row.rediscount_window))).collect()
    })
}
pub(super) fn regime(id: &str) -> Option<Regime> {
    mandates().get(id.strip_prefix("organization:gov_").unwrap_or(id)).map(|r|r.0)
}
pub(super) fn has_rediscount(id:&str)->bool {
    mandates().get(id.strip_prefix("organization:gov_").unwrap_or(id)).is_some_and(|r|r.1)
}

pub(super) fn permits_subscription(id: &str) -> bool {
    matches!(regime(id), Some(Regime::K | Regime::G | Regime::Q))
}

pub(super) fn strength(unit: &str) -> Option<(u128, u64)> {
    #[derive(Deserialize)]
    struct Macro { field_order: Vec<String>, rows: Vec<Vec<serde_json::Value>> }
    static ECONOMIES: OnceLock<BTreeMap<String, (u128, u64)>> = OnceLock::new();
    ECONOMIES.get_or_init(|| {
        let data: Macro = serde_json::from_str(include_str!(
            "../../../../../data/alpha/historical_world_economy_1900/countries_compact.json"
        )).expect("pinned Build 494 macroeconomies");
        let idx = |name| data.field_order.iter().position(|col| col == name).expect("macro column");
        let [id, pop, income, industry] = ["entity_id","population_value","gdp_pc_value","industrial_capacity_index"].map(idx);
        data.rows.into_iter().map(|r| (
            r[id].as_str().expect("macro id").to_owned(),
            (u128::from(r[pop].as_u64().expect("population")) * u128::from(r[income].as_u64().expect("income")),
             r[industry].as_u64().expect("industry")),
        )).collect()
    }).get(unit).copied()
}

pub(super) fn candidate(regime: Option<Regime>, strength: Option<(u128,u64)>, cover: Option<i64>,
    credit: u16, suspension: bool, pressure: bool, buffered: bool) -> SovereignRating {
    use SovereignRating::*;
    let Some(cover) = cover else { return Unissued };
    if matches!(regime, Some(Regime::P)) {
        return if suspension || pressure || credit < 7500 { DomesticC } else { DomesticB };
    }
    if matches!(regime, None | Some(Regime::L | Regime::M)) { return Nr; }
    if suspension { return Suspended; }
    let (y,i) = strength.unwrap_or_default();
    const BN: u128 = 1_000_000_000;
    let mut rank: usize = if y >= 100*BN && i >= 40 {
        if matches!(regime, Some(Regime::K)) { 7 } else { 6 }
    } else if y >= 70*BN || (y >= 45*BN && i >= 25) { 5 }
    else if y >= 15*BN || i >= 30 { 3 } else { 2 };
    if y < 5*BN { rank = rank.min(2); }
    if matches!(regime, Some(Regime::Q)) { rank = rank.min(4); }
    let margin = i64::from(if buffered { 200u16 } else { 0u16 });
    rank = match cover - margin {
        6500.. => rank, 5000.. => rank.saturating_sub(1), 4000.. => rank.min(2),
        2500.. => rank.min(1), _ => 0,
    };
    rank = match i64::from(credit) - margin {
        9500.. => rank, 9000.. => rank.saturating_sub(1), 7500.. => rank.min(1), _ => 0,
    };
    if pressure { rank = rank.min(1); }
    RANK[rank]
}

fn rank(r: SovereignRating) -> i32 {
    RANK.iter().position(|&x| x == r).map_or(-1, |x| x as i32)
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(super) struct Standing {
    rating: SovereignRating,
    pending: Option<SovereignRating>,
    days: u8,
}

impl Standing {
    pub(super) fn new(rating: SovereignRating) -> Self { Self { rating, pending: None, days: 0 } }

    pub(super) fn current(self, candidate: SovereignRating) -> SovereignRating {
        use SovereignRating::*;
        if matches!(candidate, Suspended | DomesticC | Nr | Unissued) { candidate } else { self.rating }
    }

    pub(super) fn close(&mut self, proposal: SovereignRating, buffered: SovereignRating, pressure: bool) {
        use SovereignRating::*;
        if matches!(proposal, Suspended | DomesticC | Nr | Unissued) {
            *self = Self::new(proposal);
            return;
        }
        let up = rank(proposal) > rank(self.rating) ||
            matches!((self.rating, proposal), (DomesticC, DomesticB));
        let proposal = if up { buffered } else { proposal };
        if proposal == self.rating || (up && (pressure || rank(proposal) < rank(self.rating))) {
            self.days = 0; self.pending = None; return;
        }
        self.days = if self.pending == Some(proposal) { self.days.saturating_add(1) } else { 1 };
        self.pending = Some(proposal);
        if self.days >= if up { 30 } else { 7 } { *self = Self::new(proposal); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn build494_credit_thresholds() {
        let k = Some(Regime::K);
        let big = Some((180_000_000_000, 59));
        use SovereignRating::*;
        let sample = |h, f| candidate(k, big, Some(h), f, false, false, false);
        for (h, top, next) in [(6500,Aaa,AaPlus),(5000,AaPlus,Bbb),(4000,Bbb,B),(2500,B,C)] {
            assert_eq!((sample(h,10000),sample(h-1,10000)),(top,next));
        }
        assert_eq!((sample(9000,9500),sample(9000,9499)),(Aaa,AaPlus));
        assert_eq!(candidate(k,big,Some(9000),10000,true,false,false),Suspended);
        let mut s=Standing::new(Aaa);
        for _ in 0..6 { s.close(AaPlus,AaPlus,false); }
        assert_eq!(s.rating,Aaa);
        s.close(AaPlus,AaPlus,false);
        for _ in 0..29 { s.close(Aaa,Aaa,false); }
        assert_eq!(s.rating,AaPlus);
        s.close(Aaa,Aaa,false);
        assert_eq!(s.rating,Aaa);
    }
}
