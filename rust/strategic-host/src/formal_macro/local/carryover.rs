//! One entry per local good, in the same class order as ClassAccount.
//! A tick is 10^-12 catalogue units. A failed fill can retain one whole
//! milli-unit in addition to the fraction, never the regular daily basket.
use crate::{formal_household::demand::BP, formal_ledger::MAX_AMOUNT};

const MILLI: u32 = 1_000_000_000;

pub(super) fn valid(amounts: &[u32; 5]) -> bool {
    amounts.iter().all(|&n| n < 2 * MILLI)
}

pub(super) fn order(carry: &mut u32, units: f64, factor: u64) -> u64 {
    if units <= 0. || factor == 0 {
        return 0;
    }
    // Scale today's need only. Yesterday's residue already reflects its
    // prices and income. Do not round the base basket to whole milli-units.
    let milli = u128::from(MILLI);
    let ticks = (units * 1000. * f64::from(MILLI)).round() as u128;
    let scaled = ticks.saturating_mul(u128::from(factor)) / u128::from(BP);
    *carry += (scaled % milli) as u32;
    (scaled / milli + u128::from(*carry / MILLI)).min(MAX_AMOUNT as u128) as u64
}

pub(super) fn settle(mut pending: [u32; 5], bought: [u64; 5]) -> [u32; 5] {
    for (n, paid) in pending.iter_mut().zip(bought) {
        // Oldest whole unit first. A shortage or cash hold cannot turn
        // an unfilled order into consumption or an unlimited backlog.
        let due = u64::from(*n / MILLI);
        *n = *n % MILLI + MILLI * due.saturating_sub(paid).min(1) as u32;
    }
    pending
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
    use std::collections::BTreeMap;

    #[test]
    fn small_cohort_retains_one_unfilled_unit_without_rescaling_it() {
        let mut pending = [0; 5];
        for _ in 0..10 {
            order(&mut pending[2], 0.0015, BP / 2);
            pending = settle(pending, [0; 5]);
            assert!(valid(&pending));
        }
        assert_eq!(pending[2], MILLI + MILLI / 2);
        assert_eq!(order(&mut pending[2], 0.001, 0), 0);
        assert_eq!(order(&mut pending[2], 0.00025, 2 * BP), 2);
        assert!(!valid(&pending));
        assert_eq!(settle(pending, [0, 0, 1, 0, 0]), [0, 0, MILLI, 0, 0]);
        assert_eq!(settle(pending, [0, 0, 2, 0, 0]), [0; 5]);
    }

    #[test]
    fn small_cohort_native_restore_replays_fractional_checkout() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let advance = |w: &mut crate::formal_bootstrap::InitialWorld| {
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            let (cash, authorized) = w.ledger().cash_conservation();
            assert_eq!(cash, authorized);
        };
        advance(&mut world);
        let markets = &world.macro_economy().local;
        let carrying = markets.values().filter(|m| !m.household_remainders.is_empty()).count();
        assert!(carrying > 0);
        println!("catchments={} carrying={carrying}", markets.len());
        let saved = serde_json::to_vec(&world.snapshot()).unwrap();
        advance(&mut world);
        let expected = serde_json::to_vec(&world.snapshot()).unwrap();
        drop(world);
        let mut restored = bootstrap.restore_native(serde_json::from_slice(&saved).unwrap()).unwrap();
        assert!(serde_json::to_vec(&restored.snapshot()).unwrap() == saved);
        advance(&mut restored);
        assert!(serde_json::to_vec(&restored.snapshot()).unwrap() == expected);
    }
}
