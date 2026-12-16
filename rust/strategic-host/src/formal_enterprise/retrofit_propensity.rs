//! Scenario assumptions, in basis points. Compare the same installed bill at
//! today's executable prices and a week of prior local transaction prices.
use super::*;
use crate::{
    formal_macro::MarketScope,
    tech_pm::{DailyAccount, ProductionMethod},
};

pub(super) const HORIZON: u32 = 3 * 365;

fn margin_bp(account: &DailyAccount) -> i128 {
    (account.margin_milli() * 10_000 / account.revenue_milli.max(1)).clamp(-10_000, 10_000)
}

fn urgency(margin: i128, prior: i128, competitors: usize) -> i128 {
    let pressure = (competitors.min(3) as i128) * 15;
    let erosion = ((prior - margin).max(0) / 20).min(50);
    let distress = if margin <= 0 {
        75
    } else {
        (3000 - margin).max(0) / 50
    };
    (pressure + erosion + distress).min(100)
}

pub(super) fn motivated(
    world: &InitialWorld,
    center: &str,
    method: &ProductionMethod,
    today: &DailyAccount,
    competitors: usize,
) -> bool {
    let margin = margin_bp(today);
    if urgency(margin, margin, competitors) >= 40 {
        return true;
    }
    let previous = |basket: &BTreeMap<String, u32>, fallback: i128| {
        let mut change = 0.;
        for (good, qty) in basket {
            let bars = world
                .macro_economy
                .daily_trades(MarketScope::Local(center), good);
            let mut count = 0;
            let mut total = 0.;
            for (_, trade) in bars.iter().rev().take(7) {
                if let Some(bar) = trade {
                    count += 1;
                    total += bar.close;
                }
            }
            if count > 0 {
                let row = world.macro_economy.local[center].goods[good];
                change += (total / f64::from(count) - row.unit_price())
                    * f64::from(*qty)
                    * f64::from(method.batches_per_day);
            }
        }
        fallback + change.round() as i128
    };
    let prior = DailyAccount {
        revenue_milli: previous(&method.outputs_milli, today.revenue_milli),
        inputs_milli: previous(&method.inputs_milli, today.inputs_milli),
        payroll_milli: today.payroll_milli,
    };
    urgency(margin, margin_bp(&prior), competitors) >= 40
}

#[test]
fn pressure_and_falling_margins_overcome_inertia() {
    assert!(urgency(4500, 4500, 0) < 40);
    assert!(urgency(1500, 1500, 1) >= 40);
    assert!(urgency(3000, 4100, 0) >= 40);
    assert!(urgency(-100, 0, 1) > urgency(1500, 1500, 1));
}
