use super::{invalid, FacilityPmState, GameClock, ProductionMethod, ProductionMethodCatalog};
use crate::formal_bootstrap::InitialWorld;
use std::io;

/// Use one source throughout a comparison. Snapshots respect delivery delays.
#[derive(Clone, Copy)]
pub enum MarketPrices<'a> {
    Local { unit: &'a str, center: &'a str },
    Snapshot { observer: &'a str, center: &'a str },
}

/// Wage per worker hour in thousandths of a centime. No default rate for missing skills.
pub type WageLookup<'a> = dyn Fn(&str, Option<&str>) -> Option<u32> + 'a;

pub struct LocalTerms<'a> {
    pub unit_centimes: &'a dyn Fn(&str) -> Option<i64>,
    pub hourly_wage_milli: &'a WageLookup<'a>,
    /// Available for a full day, in 1/1000 MWh. A published price alone proves no supply.
    pub available_electricity_milli: u64,
}

impl LocalTerms<'_> {
    fn price(&self, id: &str) -> io::Result<i128> {
        (self.unit_centimes)(id)
            .filter(|p| *p > 0)
            .map(i128::from)
            .ok_or_else(|| invalid(format!("missing or invalid local quote: {id}")))
    }
    fn value(&self, basket: &std::collections::BTreeMap<String, u32>) -> io::Result<i128> {
        basket.iter().try_fold(0, |sum, (id, &qty)| {
            Ok(sum + self.price(id)? * i128::from(qty))
        })
    }
}

/// All money is in 1/1000 centime. One standard line at full utilization.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DailyAccount {
    pub revenue_milli: i128,
    pub inputs_milli: i128,
    pub payroll_milli: i128,
}

impl DailyAccount {
    pub fn margin_milli(&self) -> i128 {
        self.revenue_milli - self.inputs_milli - self.payroll_milli
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Estimate<'a> {
    pub method_id: &'a str,
    pub daily: DailyAccount,
    /// Increment over keeping the old line or idling it if it loses money.
    pub daily_gain_milli: i128,
    pub investment_milli: i128,
    pub payback_days: Option<i128>,
    pub horizon_gain_milli: i128,
}

#[derive(Debug)]
pub struct Decision<'a> {
    site: String,
    current_id: &'a str,
    minute: i64,
    recommended_id: &'a str,
    pub estimates: Vec<Estimate<'a>>,
    pub unavailable: Vec<(&'a str, String)>,
}

impl Decision<'_> {
    pub fn recommended_id(&self) -> &str {
        self.recommended_id
    }

    pub(super) fn authorizes(&self, site: &str, current: &str, target: &str, now: i64) -> bool {
        self.site == site
            && self.current_id == current
            && self.minute == now
            && self.recommended_id == target
    }
}

impl ProductionMethod {
    fn powered(&self, terms: &LocalTerms<'_>) -> bool {
        let Some(&qty) = self.inputs_milli.get("electricity_service") else {
            return true;
        };
        u64::from(qty) * u64::from(self.batches_per_day) <= terms.available_electricity_milli
            && terms.price("electricity_service").is_ok()
    }

    pub fn daily_account(&self, terms: &LocalTerms<'_>) -> io::Result<DailyAccount> {
        if !self.powered(terms) {
            return Err(invalid("insufficient electricity or no local power quote"));
        }
        let batches = i128::from(self.batches_per_day);
        let mut payroll = 0;
        for post in &self.labor {
            let wage = (terms.hourly_wage_milli)(&post.occupation_id, post.skill_id.as_deref())
                .filter(|rate| *rate > 0)
                .ok_or_else(|| {
                    invalid(format!(
                        "missing wage: {} {:?}",
                        post.occupation_id, post.skill_id
                    ))
                })?;
            payroll +=
                i128::from(wage) * i128::from(post.workers) * i128::from(self.hours_per_worker);
        }
        Ok(DailyAccount {
            revenue_milli: terms.value(&self.outputs_milli)? * batches,
            inputs_milli: terms.value(&self.inputs_milli)? * batches,
            payroll_milli: payroll * batches,
        })
    }
}

impl ProductionMethodCatalog {
    pub fn evaluate_market<'a>(
        &'a self,
        facility: &FacilityPmState,
        world: &InitialWorld,
        owner: &str,
        market: MarketPrices<'_>,
        wages: &WageLookup<'_>,
        horizon_days: u32,
    ) -> io::Result<Decision<'a>> {
        if !world.player_controls_research(owner) {
            return Err(invalid("production method evaluation requires control of the organization"));
        }
        let quote = |good: &str| match market {
            MarketPrices::Local { unit, center } => world
                .local_market_quote(unit, center, good)
                .ok()
                .map(|q| (q.unit_centimes, q.allocated_stock_units)),
            MarketPrices::Snapshot { observer, center } => world
                .market_quote_snapshot(observer, center, good)
                .map(|q| (q.unit_centimes, q.inventory)),
        };
        let supply =
            quote("electricity_service").map_or(0, |(_, units)| (units * 1000.).floor() as u64);
        self.evaluate(
            facility,
            world.clock(),
            |id| world.technology_unlocked(owner, id) == Some(true),
            &LocalTerms {
                unit_centimes: &|id| quote(id).map(|q| q.0),
                hourly_wage_milli: wages,
                available_electricity_milli: supply,
            },
            horizon_days,
        )
    }

    /// Keeping the installed line wins ties. No automated order or payment is issued.
    pub fn evaluate<'a>(
        &'a self,
        facility: &FacilityPmState,
        clock: GameClock,
        knows: impl Fn(&str) -> bool,
        terms: &LocalTerms<'_>,
        horizon_days: u32,
    ) -> io::Result<Decision<'a>> {
        self.evaluate_supplied(
            facility,
            clock,
            knows,
            terms,
            horizon_days,
            |m| {
                if m.id == facility.current_id() {
                    Some(0)
                } else {
                    terms.value(&m.equipment_milli).ok()
                }
            },
            |m| m.daily_account(terms),
        )
    }

    pub(crate) fn evaluate_supplied<'a>(
        &'a self,
        facility: &FacilityPmState,
        clock: GameClock,
        knows: impl Fn(&str) -> bool,
        terms: &LocalTerms<'_>,
        horizon_days: u32,
        equipment_quote: impl Fn(&ProductionMethod) -> Option<i128>,
        account: impl Fn(&ProductionMethod) -> io::Result<DailyAccount>,
    ) -> io::Result<Decision<'a>> {
        let active = facility
            .operating_method(self)?
            .ok_or_else(|| invalid("plant under retrofit"))?;
        let mut decision = Decision {
            site: facility.key().to_owned(),
            current_id: &active.id,
            minute: clock.snapshot().total_minutes,
            recommended_id: &active.id,
            estimates: Vec::new(),
            unavailable: Vec::new(),
        };
        // An idle joint line must not prevent comparison of independent routes.
        // Never assign a zero price to a missing co-product.
        let mut current = 0;
        let unavailable = if !active.powered(terms) {
            Some("installed line without power".to_owned())
        } else if equipment_quote(active).is_none() {
            Some("installed line without fuel".to_owned())
        } else if active.outputs_milli.len() > 1 {
            terms
                .value(&active.outputs_milli)
                .err()
                .map(|e| e.to_string())
        } else {
            None
        };
        if let Some(reason) = unavailable {
            decision.unavailable.push((&active.id, reason));
        } else {
            let daily = account(active)?;
            current = daily.margin_milli().max(0);
            decision.estimates.push(Estimate {
                method_id: &active.id,
                daily,
                daily_gain_milli: 0,
                investment_milli: 0,
                payback_days: Some(0),
                horizon_gain_milli: 0,
            });
        }
        let horizon = i128::from(horizon_days);
        let mut best = 0;
        for m in self
            .methods()
            .filter(|m| m.recipe == active.recipe && m.id != active.id
                && super::industrial::compatible_predecessor(&active.id, &m.id) && m.unlocked(clock, &knows))
        {
            let Some(equipment) = equipment_quote(m) else {
                decision.unavailable.push((
                    &m.id,
                    "insufficient supply or missing equipment quote".into(),
                ));
                continue;
            };
            let investment = i128::from(m.retrofit_centimes) * 1000 + equipment;
            let daily = match account(m) {
                Ok(daily) => daily,
                Err(e) => {
                    decision.unavailable.push((&m.id, e.to_string()));
                    continue;
                }
            };
            let gain = daily.margin_milli() - current;
            let down = i128::from(m.retrofit_days);
            let burden = investment + down * current;
            let payback_days = (gain > 0).then(|| down + (burden + gain - 1) / gain);
            let horizon_gain_milli =
                (horizon - down).max(0) * gain - investment - horizon.min(down) * current;
            if horizon_gain_milli > best {
                best = horizon_gain_milli;
                decision.recommended_id = &m.id;
            }
            decision.estimates.push(Estimate {
                method_id: &m.id,
                daily,
                daily_gain_milli: gain,
                investment_milli: investment,
                payback_days,
                horizon_gain_milli,
            });
        }
        Ok(decision)
    }
}
