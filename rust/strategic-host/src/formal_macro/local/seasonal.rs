//! Grain set aside still belongs to its owner. Targets never materialize stock.
use super::*;
use crate::l0_seasons::reserve::{cereal, Horizon};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReserveBook {
    pub(super) windows: BTreeMap<String, (Horizon, f64)>,
    pub(crate) pantry: BTreeMap<String, [f64; 5]>,
    /// Subset of this shift's output never offered for sale; already inside pantry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) retained: BTreeMap<String, f64>,
    // Subset, not an additional inventory: the seasonal part of relief_food.
    pub(crate) granary: BTreeMap<String, f64>,
}
/// Stock needed today to serve one unit each day after the normal indoor
/// carrying loss. A target is not output; outdoor/damaged storage can still fall short.
pub(super) fn grain_days(g: &str, horizon: Horizon) -> f64 {
    let n = f64::from(horizon.days);
    let loss = f64::from(warehouse::base_loss_bp(g).unwrap_or(0)) / 10_000.;
    if loss > 0. { (-n * (-loss).ln_1p()).exp_m1() / loss } else { n }
}

impl ReserveBook {
    pub(super) fn is_empty(&self) -> bool {
        self.windows.is_empty() && self.retained.is_empty() && self.pantry.is_empty() && self.granary.is_empty()
    }
    pub(super) fn valid(&self, relief: &BTreeMap<String,f64>) -> bool {
        let valid = |x: f64| x.is_finite() && (0. ..=MAX_AMOUNT as f64 / 1000.).contains(&x);
        self.windows.iter().all(|(g,(h,q))| cereal(g) && (1..=366).contains(&h.days) && valid(*q))
            && self.retained.iter().all(|(g,q)| cereal(g) && valid(*q))
            && self.pantry.iter().all(|(g,c)| cereal(g) && c.iter().all(|&x| valid(x)))
            && self.granary.iter().all(|(g,q)| cereal(g) && valid(*q)
                && *q <= relief.get(g).copied().unwrap_or_default() + QUANTITY_EPSILON)
    }
    pub(crate) fn private(&self, good: &str) -> f64 {
        self.pantry.get(good).map_or(0., |a| a.iter().sum())
    }
    pub(super) fn holding(&self, good: &str,c: usize) -> f64 {
        self.pantry.get(good).map_or(0., |a| a[c])
    }
    pub(super) fn draw(&mut self, g: &str, c: usize, demand: f64, shelf: f64, cash: f64, price: f64) -> f64 {
        let Some(remaining) = self.pantry.get_mut(g).map(|a| &mut a[c]) else { return 0.; };
        let shortage = if self.windows.get(g).is_some_and(|(h,_)| h.stocking) {
            (demand - shelf.min(cash / price.max(1.))).max(0.)
        } else { demand };
        let meal = remaining.min(shortage);
        #[cfg(test)]
        split::mutation(None,g,Kind::Household,meal,*remaining);
        *remaining -= meal;
        meal
    }
    pub(super) fn keep_harvest(&mut self, g: &str, output_after_meals: f64, shelf: f64,
        keep_on_sale: f64, farm_share: f64, farm_ration: f64) -> f64 {
        let Some(&(h,_)) = self.windows.get(g) else { return 0.; };
        if !h.stocking { return 0.; }
        let deficit = (farm_ration * grain_days(g,h) - self.holding(g,SMALLHOLDER)).max(0.);
        let kept = deficit.min((shelf + output_after_meals - keep_on_sale).max(0.))
            .min(output_after_meals * farm_share.clamp(0.,1.));
        if kept > 0. {
            let held = &mut self.pantry.entry(g.into()).or_default()[SMALLHOLDER];
            #[cfg(test)]
            {
                split::rounding(None,g,*held,kept,0.);
                split::rounding(None,g,output_after_meals,-kept,0.);
            }
            *held += kept;
            *self.retained.entry(g.into()).or_default() += kept;
        }
        kept
    }
    pub(super) fn release_public(&mut self, good: &str, need: f64, store: f64, emergency: bool) -> f64 {
        let Some(saved) = self.granary.get_mut(good) else { return need.min(store); };
        let earmarked = (*saved).min(store);
        let relief = (store - earmarked).max(0.).min(need);
        let winter = if !emergency && self.windows.get(good).is_some_and(|(h,_)| h.stocking) { 0. }
            else { (need-relief).min(earmarked) };
        *saved = earmarked - winter;
        relief + winter
    }
}
impl LocalMarket {
    pub(crate) fn reserve_shelf(&self, g: &str) -> f64 {
        self.seasonal.windows.get(g).map_or(0., |(h,d)|
            (grain_days(g,*h) * d - self.seasonal.private(g) - self.relief_food.get(g).copied().unwrap_or_default()).max(0.))
    }
    pub(crate) fn reserve_bid(&self, g: &str, funded_daily: f64) -> f64 {
        self.seasonal.windows.get(g).filter(|(h,_)| h.stocking)
            .map_or(0., |(h,_)| self.reserve_shelf(g).min(grain_days(g,*h)*funded_daily))
    }
}
