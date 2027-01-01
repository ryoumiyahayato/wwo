//! Only the incremental, non-binding inquiry requires a connected draw.
//! The ordinary harvest keeps its existing district order and priority.
use super::*;

impl ResourceDay {
    pub(in crate::formal_macro) fn extract_rubber_order(&mut self, good: usize,
        requested: f64, hours_per_unit: f64, ordinary_remaining: f64) -> f64 {
        self.last_draw.clear();
        if !requested.is_finite() || requested <= 0. || !ordinary_remaining.is_finite()
            || !hours_per_unit.is_finite() || hours_per_unit <= 0. { return 0.; }
        let key = ResourceKey::Commodity(good);
        let original = ordinary_remaining.max(0.).min(requested);
        let collected = self.extract_for(key, original, hours_per_unit, None);
        // A short ordinary draw never increases the amount that can be
        // collected for the industrial inquiry. Both draws share the actual
        // district hours, yield limits and list of physical origins.
        let extra = requested - original;
        if extra <= 0. || self.slots.collection.is_none() { return collected; }
        let slots = Arc::clone(&self.slots);
        collected + self.extract_matching(key, extra, hours_per_unit, |id|
            slots.collection.as_ref().is_some_and(|connected| connected.contains_key(&id)))
    }
}
