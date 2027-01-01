use super::*;
use crate::formal_household::demand::{mul_div, Tier, BP};

/// Scenario parameters. One observation per checkout. A lost accustomed
/// basket affects unrest, never the physiological nutrition or death rates.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Living {
    expectation: f64,
    pub(super) disappointment: f64,
    pub(crate) surplus: i64,
}

impl Living {
    pub(super) fn valid(self) -> bool {
        (0.0..=1.).contains(&self.expectation) && (0.0..=1.).contains(&self.disappointment)
    }

    pub(super) fn scale(self, tier: Tier, base: u64) -> u64 {
        let premium = match tier {
            Tier::Survival => 0.,
            Tier::Ordinary => 2500.,
            Tier::Affluent => 5000.,
        };
        mul_div(base, BP + (premium * self.expectation).round() as u64, BP)
    }

    fn observe(&mut self, realized: f64) {
        self.disappointment = (self.expectation - realized).max(0.);
        let days = if realized > self.expectation {
            90.
        } else {
            360.
        };
        self.expectation += (realized - self.expectation) / days;
    }

    pub(super) fn checkout(
        &mut self,
        goods: &[crate::formal_household::demand::Good],
        basket: &[f64],
        bought: &[[u64; 5]],
        class: usize,
        lighting: Option<(usize, f64, f64)>,
    ) {
        // Use fixed basket prices. A collapsed bid cannot make an empty
        // pantry count as prosperity. Own meals already reduced the basket.
        let mut need = [0.; 3];
        let mut met = [0.; 3];
        for (index, ((good, units), paid)) in goods.iter().zip(basket).zip(bought).enumerate() {
            let i = good.tier as usize;
            let value = good.reference_price as f64;
            // Lamp demand is in tonnes and realized use in kg, including
            // fractional pantry draws. Kitchen oil stays on its food line.
            let (units, used) = lighting.filter(|(k, _, _)| *k == index)
                .map_or((*units, paid[class] as f64), |(_, tonnes, kg)| (tonnes, kg));
            need[i] += units * 1000. * value;
            met[i] += used.min(units * 1000.) * value;
        }
        let fill = |i: usize| if need[i] > 0. { met[i] / need[i] } else { 0. };
        self.observe(fill(0) * (0.65 * fill(1) + 0.35 * fill(2)));
    }
}

#[test]
fn p495c_living_ratchet() {
    let mut level = Living::default();
    for _ in 0..90 {
        level.observe(1.);
    }
    let high = level.expectation;
    assert!((0.62..0.65).contains(&high));
    assert_eq!(level.scale(Tier::Survival, BP), BP);
    assert!(level.scale(Tier::Affluent, BP) > level.scale(Tier::Ordinary, BP));
    assert!(level.scale(Tier::Ordinary, BP) > BP);
    level.observe(0.);
    assert_eq!(level.disappointment, high);
    for _ in 1..90 {
        level.observe(0.);
    }
    assert!(level.expectation < high && level.expectation > high * 0.75);
}
