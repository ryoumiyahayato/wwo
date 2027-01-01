//! The Shanghai public market owns both the counter and this opening lot.
//! Receipts after opening enter the ordinary counter, never these three bins.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ShanghaiOil {
    // US, Batum, Langkat. Issues, shipments and losses are cumulative.
    pub(crate) opening_kg: [f64; 3],
    pub(crate) counter_kg: [f64; 3],
    pub(crate) dispatch_kg: [f64; 3],
    pub(crate) loss_kg: [f64; 3],
    pub(crate) remaining_kg: [f64; 3],
}

impl ShanghaiOil {
    pub(super) fn split(shelf: &mut f64, daily: f64) -> Option<Box<Self>> {
        // 28 Dec 1899 case counts determine shares only. Move whole kg
        // above local two-day cover, never more than the recorded stock.
        let ceiling_kg = 980_000_f64 * 10. * 3.785_411_784 * 0.8;
        let kg = ((*shelf - SPOT_DAYS * daily).max(0.) * 1000.).min(ceiling_kg).floor();
        if kg < 1. { return None; }
        let us = (kg * 661. / 980.).round();
        let batum = (kg * 150. / 980.).round();
        let opening_kg = [us, batum, kg - us - batum];
        *shelf -= kg / 1000.;
        Some(Box::new(Self {
            opening_kg, remaining_kg: opening_kg, counter_kg: [0.; 3],
            dispatch_kg: [0.; 3], loss_kg: [0.; 3],
        }))
    }

    pub(crate) fn valid(&self, opening: [f64; 3]) -> bool {
        self.opening_kg == opening && (0..3).all(|i| {
            let parts = [self.counter_kg[i], self.dispatch_kg[i], self.loss_kg[i], self.remaining_kg[i]];
            parts.iter().all(|v| v.is_finite() && *v >= 0. && *v <= opening[i])
                && (parts.iter().sum::<f64>() - opening[i]).abs() <= 1e-6
        })
    }

    pub(crate) fn kg(&self) -> f64 { self.remaining_kg.iter().sum() }

    // Blend each issue in proportion to the stock still physically present.
    fn issue(&mut self, kg: f64) -> [f64; 3] {
        let total = self.kg();
        if total <= 0. || kg <= 0. { return [0.; 3]; }
        let share = (kg / total).min(1.);
        let batch = self.remaining_kg.map(|v| v * share);
        for (v, part) in self.remaining_kg.iter_mut().zip(batch) { *v -= part; }
        batch
    }

    pub(super) fn counter(&mut self, kg: u64) {
        let batch = self.issue(kg as f64);
        for (v, part) in self.counter_kg.iter_mut().zip(batch) { *v += part; }
    }

    pub(crate) fn dispatch(&mut self, tonnes: f64) -> f64 {
        let amount = tonnes.min(self.kg() / 1000.);
        let batch = self.issue(amount * 1000.);
        for (v, part) in self.dispatch_kg.iter_mut().zip(batch) { *v += part; }
        amount
    }

    pub(crate) fn storage_loss(&mut self, rate: f64) -> f64 {
        let batch = self.issue(self.kg() * rate);
        for (v, part) in self.loss_kg.iter_mut().zip(batch) { *v += part; }
        batch.iter().sum::<f64>() / 1000.
    }
}

impl LocalMarket {
    pub(crate) fn opening_oil_tonnes(&self, good: &str) -> f64 {
        if good != "kerosene" { return 0.; }
        self.shanghai_oil.as_ref().map_or(0., |lot| lot.kg() / 1000.)
    }

    pub(crate) fn bulk_inventory(&self, good: &str) -> f64 {
        self.goods[good].inventory + self.opening_oil_tonnes(good)
    }
}
