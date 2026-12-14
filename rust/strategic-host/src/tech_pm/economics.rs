use super::{invalid, FacilityPmState, GameClock, ProductionMethod, ProductionMethodCatalog};
use crate::formal_bootstrap::InitialWorld;
use std::io;

/// Use one source throughout a comparison. Snapshots respect delivery delays.
#[derive(Clone, Copy)]
pub enum MarketPrices<'a> {
    Local { unit: &'a str, center: &'a str },
    Snapshot { observer: &'a str, center: &'a str },
}

/// All money here is in 1/1000 centime. One standard line at full utilization.
#[derive(Debug, PartialEq, Eq)]
pub struct Estimate<'a> {
    pub method_id: &'a str,
    pub daily_margin_milli: i128,
    /// Increment over keeping the old line or idling it if it loses money.
    pub daily_gain_milli: i128,
    pub investment_milli: i128,
    /// Calendar days from shutdown, including the missed contribution of the old line.
    pub payback_days: Option<i128>,
    pub horizon_gain_milli: i128,
}

#[derive(Debug)]
pub struct Decision<'a> {
    pub recommended_id: &'a str,
    pub estimates: Vec<Estimate<'a>>,
}

fn price(quote: &impl Fn(&str) -> Option<i64>, id: &str) -> io::Result<i128> {
    quote(id)
        .filter(|p| *p > 0)
        .map(i128::from)
        .ok_or_else(|| invalid(format!("missing or invalid local quote: {id}")))
}

impl ProductionMethod {
    pub(super) fn daily_margin(
        &self,
        quote: &impl Fn(&str) -> Option<i64>,
        hourly_wage_milli: u32,
    ) -> io::Result<i128> {
        let mut margin = 0;
        for id in self.outputs_milli.keys() {
            margin += price(quote, id)? * i128::from(self.saleable_milli(id));
        }
        for (id, &qty) in &self.inputs_milli {
            margin -= price(quote, id)? * i128::from(qty);
        }
        Ok(margin * i128::from(self.batches_per_day)
            - i128::from(hourly_wage_milli) * i128::from(self.daily_hours()))
    }
}

impl ProductionMethodCatalog {
    pub fn evaluate_market<'a>(
        &'a self,
        facility: &FacilityPmState,
        world: &InitialWorld,
        owner: &str,
        market: MarketPrices<'_>,
        hourly_wage_milli: u32,
        horizon_days: u32,
    ) -> io::Result<Decision<'a>> {
        self.evaluate(
            facility,
            world.clock(),
            |id| world.technology_unlocked(owner, id) == Some(true),
            |good| match market {
                MarketPrices::Local { unit, center } => world
                    .local_market_quote(unit, center, good)
                    .ok()
                    .map(|q| q.unit_centimes),
                MarketPrices::Snapshot { observer, center } => world
                    .market_quote_snapshot(observer, center, good)
                    .map(|q| q.unit_centimes),
            },
            hourly_wage_milli,
            horizon_days,
        )
    }

    /// Pass the local spot price or snapshot's unit_centimes. No base-price fallback.
    /// Keeping the installed line wins ties. No automated order or payment is issued.
    pub fn evaluate<'a>(
        &'a self,
        facility: &FacilityPmState,
        clock: GameClock,
        knows: impl Fn(&str) -> bool,
        quote: impl Fn(&str) -> Option<i64>,
        hourly_wage_milli: u32,
        horizon_days: u32,
    ) -> io::Result<Decision<'a>> {
        let active = self.method(
            facility
                .operating_id()
                .ok_or_else(|| invalid("plant under retrofit"))?,
        )?;
        let current = active.daily_margin(&quote, hourly_wage_milli)?;
        let mut best = 0;
        let mut recommended_id = active.id.as_str();
        let mut estimates = vec![Estimate {
            method_id: recommended_id,
            daily_margin_milli: current,
            daily_gain_milli: 0,
            investment_milli: 0,
            payback_days: Some(0),
            horizon_gain_milli: 0,
        }];
        for m in self
            .methods()
            .filter(|m| m.recipe == active.recipe && m.id != active.id && m.unlocked(clock, &knows))
        {
            let margin = m.daily_margin(&quote, hourly_wage_milli)?;
            let gain = margin - current.max(0);
            let investment = i128::from(m.retrofit_centimes) * 1000
                + i128::from(m.machinery_milli) * price(&quote, "machinery")?;
            let down = i128::from(m.retrofit_days);
            // A loss-making plant could idle. Stopping its losses is not retrofit revenue.
            let burden = investment + down * current.max(0);
            let payback_days = (margin > 0 && gain > 0).then(|| down + (burden + gain - 1) / gain);
            let horizon = i128::from(horizon_days);
            let horizon_gain_milli =
                (horizon - down).max(0) * gain - investment - horizon.min(down) * current.max(0);
            if payback_days.is_some() && horizon_gain_milli > best {
                best = horizon_gain_milli;
                recommended_id = &m.id;
            }
            estimates.push(Estimate {
                method_id: &m.id,
                daily_margin_milli: margin,
                daily_gain_milli: gain,
                investment_milli: investment,
                payback_days,
                horizon_gain_milli,
            });
        }
        Ok(Decision {
            recommended_id,
            estimates,
        })
    }
}
