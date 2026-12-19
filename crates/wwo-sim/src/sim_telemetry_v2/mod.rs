use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactoryDay<'a> {
    pub industry: &'a str,
    pub factory: &'a str,
    pub missing_goods: &'a [&'a str],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoodsFlow<'a> {
    pub good: &'a str,
    pub produced: u64,
    pub shipped: u64,
    pub consumed: u64,
    pub unfilled_units: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BankDay {
    pub suspended: bool,
    /// Ratio, not percentage; e.g. 0.8 is 80%.
    pub reserve_ratio: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rejection {
    CashDownPayment,
    Collateral,
    BankReserves,
    TransportLeadTime,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DailySnapshot<'a> {
    /// Simulation day in the inclusive interval 1..=365.
    pub day: u16,
    pub factories: &'a [FactoryDay<'a>],
    pub goods: &'a [GoodsFlow<'a>],
    /// One terminal rejection reason per observed rejected proposal.
    pub retrofit_rejections: &'a [Rejection],
    /// One record per observed issuer per day.
    pub banks: &'a [BankDay],
    /// Daily increments, not cumulative counts.
    pub famine_deaths: &'a [(&'a str, u64)],
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YearEndSnapshot<'a> {
    /// One balance per market and good; identical goods are summed.
    pub inventories: &'a [(&'a str, u64)],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditError {
    DayOutOfRange(u16),
    DuplicateDay(u16),
    DuplicateFactory(u16),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoodsTotals {
    pub produced: u128,
    pub shipped: u128,
    pub consumed: u128,
    pub unfilled_units: u128,
    pub closing_stock: Option<u128>,
}

impl GoodsTotals {
    pub fn stock_to_output_percent(&self) -> Option<f64> {
        if self.produced == 0 {
            return None;
        }
        Some(self.closing_stock? as f64 * 100.0 / self.produced as f64)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shortage {
    pub factory_days: u128,
    pub single_input_days: u128,
}

/// Reserve bands: [0,25%), [25%,50%), [50%,75%), [75%,100%),
/// [100%,∞), and missing/invalid.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HealthReport<'a> {
    pub days_observed: usize,
    pub shortage_top: Vec<((&'a str, &'a str, &'a str), Shortage)>,
    pub stock_top: Vec<(&'a str, GoodsTotals)>,
    pub unfilled_top: Vec<(&'a str, GoodsTotals)>,
    pub rejections: BTreeMap<Rejection, u128>,
    pub suspension_issuer_days: u128,
    pub reserve_bands: [u128; 6],
    pub famine_top: Vec<(&'a str, u128)>,
}

pub struct SimHealthAuditor;

impl SimHealthAuditor {
    pub fn audit<'a>(
        days: &[DailySnapshot<'a>],
        closing: Option<&YearEndSnapshot<'a>>,
    ) -> Result<HealthReport<'a>, AuditError> {
        let mut out = HealthReport { days_observed: days.len(), ..HealthReport::default() };
        let mut seen = BTreeSet::new();
        let mut shortages = BTreeMap::<_, Shortage>::new();
        let mut totals = BTreeMap::<_, GoodsTotals>::new();
        let mut famine = BTreeMap::<_, u128>::new();
        for reason in [Rejection::CashDownPayment, Rejection::Collateral, Rejection::BankReserves, Rejection::TransportLeadTime] {
            out.rejections.insert(reason, 0);
        }
        for day in days {
            if !(1..=365).contains(&day.day) {
                return Err(AuditError::DayOutOfRange(day.day));
            }
            if !seen.insert(day.day) {
                return Err(AuditError::DuplicateDay(day.day));
            }
            let mut factory_ids = BTreeSet::new();
            for f in day.factories {
                if !factory_ids.insert(f.factory) {
                    return Err(AuditError::DuplicateFactory(day.day));
                }
                let goods: BTreeSet<_> = f.missing_goods.iter().copied().collect();
                for g in &goods {
                    let stat = shortages.entry((f.industry, f.factory, *g)).or_default();
                    stat.factory_days += 1;
                    stat.single_input_days += u128::from(goods.len() == 1);
                }
            }
            for g in day.goods {
                let stat = totals.entry(g.good).or_default();
                stat.produced += u128::from(g.produced);
                stat.shipped += u128::from(g.shipped);
                stat.consumed += u128::from(g.consumed);
                stat.unfilled_units += u128::from(g.unfilled_units);
            }
            for reason in day.retrofit_rejections {
                *out.rejections.entry(*reason).or_default() += 1;
            }
            for bank in day.banks {
                out.suspension_issuer_days += u128::from(bank.suspended);
                let band = match bank.reserve_ratio {
                    Some(x) if x.is_finite() && x >= 0.0 => {
                        if x < 0.25 { 0 } else if x < 0.50 { 1 } else if x < 0.75 { 2 } else if x < 1.0 { 3 } else { 4 }
                    }
                    _ => 5,
                };
                out.reserve_bands[band] += 1;
            }
            for &(region, deaths) in day.famine_deaths {
                *famine.entry(region).or_default() += u128::from(deaths);
            }
        }
        if let Some(closing) = closing {
            for &(good, balance) in closing.inventories {
                *totals.entry(good).or_default().closing_stock.get_or_insert(0) += u128::from(balance);
            }
        }
        out.shortage_top = top(shortages, 15, |x| x.factory_days);
        out.stock_top = top(totals.iter().filter(|(_, x)| x.closing_stock.unwrap_or(0) != 0).map(|(&g, x)| (g, x.clone())), 15, |x| x.closing_stock.unwrap_or(0));
        out.unfilled_top = top(totals.into_iter().filter(|(_, x)| x.unfilled_units != 0), 15, |x| x.unfilled_units);
        out.famine_top = top(famine.into_iter().filter(|(_, x)| *x != 0), 10, |x| *x);
        Ok(out)
    }
}

fn top<K: Ord, V>(
    entries: impl IntoIterator<Item = (K, V)>,
    n: usize,
    metric: impl Fn(&V) -> u128,
) -> Vec<(K, V)> {
    let mut rows: Vec<_> = entries.into_iter().collect();
    rows.sort_unstable_by(|a, b| metric(&b.1).cmp(&metric(&a.1)).then_with(|| a.0.cmp(&b.0)));
    rows.truncate(n);
    rows
}

mod export;

#[cfg(test)]
mod tests;
