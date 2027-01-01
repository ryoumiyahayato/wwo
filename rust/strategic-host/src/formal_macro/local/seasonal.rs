//! Household stores remain with the class that bought or retained them.
use super::*;
use crate::l0_seasons::reserve::{cereal, Horizon};
use crate::administrative::AdminId;

// A designation inside the farm pantry. These tonnes are already included
// in household holdings and cannot appear in saleable supply a second time.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DryLot {
    day: i64,
    grain: String,
    tonnes: f64,
}

// The named basket is in whole kilograms. A fractional share advances
// the next draw, but is never spendable and never creates a physical lot.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PublicMeals {
    pub(crate) day: u32,
    pub(crate) pending: BTreeMap<String, String>,
    pub(crate) issued: BTreeMap<String, String>,
    pub(crate) cursor: String,
    pub(crate) fraction: f64,
    pub(crate) emergency: bool,
    pub(crate) reviewed: bool,
}

impl PublicMeals {
    pub(super) fn held(&self, good: &str) -> f64 {
        self.pending.values().filter(|g| g.as_str() == good).count() as f64 / 1000.
    }
}

impl MacroEconomy {
    pub(crate) fn share_public_meals(&mut self, center: &str, day: u32, inputs: &LocalInputs, people: Vec<String>) {
        let Some(node) = self.local.get_mut(center) else { return };
        if people.is_empty() || node.relief_food.is_empty() { return; }
        let mut lots = Vec::new();
        let mut background = 0.;
        let mut shared = 0.;
        let mut surplus = 0usize;
        for good in crate::formal_livelihood::MEAL_GOODS {
            if energy(good) == 0. { continue; }
            let need = inputs.basket.get(good).copied().unwrap_or_default();
            background += need;
            let Some(&store) = node.relief_food.get(good) else { continue };
            let winter = node.seasonal.granary.get(good).copied().unwrap_or_default();
            let locked = winter > 0. && node.nutrition >= 0.8
                && inputs.resources.reserve_window(self.inputs.indexes[good]).stocking;
            let available = if locked { (store - winter).max(0.) } else { store };
            shared += available.min(need);
            surplus = surplus.saturating_add(((available - need).max(0.) * 1000.).floor() as usize);
            let kg = (available * 1000.).floor() as usize;
            if kg > 0 { lots.push((good, kg, available - need)); }
        }
        if shared <= 0. && surplus == 0 { return; }
        let book = node.public_meals.get_or_insert_with(|| Box::new(PublicMeals { day, ..Default::default() }));
        if book.day != day || book.reviewed { return; }
        book.reviewed = true;
        book.emergency = node.nutrition < 0.8;
        book.queue(people, lots, background, shared, surplus);
    }
}

impl PublicMeals {
    pub(super) fn queue(&mut self, mut people: Vec<String>, mut lots: Vec<(&str, usize, f64)>,
        background: f64, shared: f64, surplus: usize) {
        // Whole kilograms beyond the ordinary menu displace no household.
        // Split the rest in proportion to outstanding needs, once across
        // compatible substitutes, never once per commodity.
        let surplus = surplus.min(people.len());
        let demand = (people.len() - surplus) as f64;
        let quota = self.fraction + if demand > 0. { demand * shared / (background + demand / 1000.) } else { 0. };
        self.fraction = quota.fract();
        let seats = (surplus + quota.floor() as usize).min(people.len());
        // Prefer surplus commodities. Use a stable rotating queue even if
        // only one whole portion can be handed out every several days.
        lots.sort_by(|a,b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(b.0)));
        people.sort_unstable();
        let offset = people.partition_point(|person| person <= &self.cursor);
        people.rotate_left(offset);
        let extra = lots.iter().flat_map(|&(good, _, diff)| std::iter::repeat_n(good, (diff.max(0.) * 1000.).floor() as usize));
        let shared = lots.iter().flat_map(|&(good, kg, diff)| {
            std::iter::repeat_n(good, kg.saturating_sub((diff.max(0.) * 1000.).floor() as usize))
        });
        let portions = extra.chain(shared);
        for (person, good) in people.into_iter().take(seats).zip(portions) {
            self.cursor.clone_from(&person);
            self.pending.insert(person, good.to_owned());
        }
    }
}

/// Disjoint parts of relief_food. An emergency award from yesterday can
/// still be outstanding even if today's nutrition locks the granary again.
pub(crate) struct PublicRationSupply {
    pub(crate) free:f64,
    pub(crate) locked:f64,
    #[cfg(test)]
    pub(crate) awarded:f64,
    pub(crate) reserve_gap:f64,
    pub(crate) ceiling:f64,
}

impl LocalMarket {
    pub(crate) fn split_assam_reserves(&mut self, parent: &mut Self, share: f64, classes: [(u64,u64);5]) {
        let split = |from: &mut f64, to: &mut f64, ratio: f64| {
            let amount = ((*from * ratio * 1000.).floor() / 1000.).min(*from);
            *from -= amount;
            *to += amount;
        };
        for (id, stock) in &mut parent.seasonal.pantry {
            let target = self.seasonal.pantry.entry(id.clone()).or_default();
            for ((from,to), (moved,total)) in stock.iter_mut().zip(target).zip(classes) {
                split(from, to, moved as f64 / total as f64);
            }
        }
        for (id, grain) in &mut parent.seasonal.granary {
            let before = *grain;
            split(grain, self.seasonal.granary.entry(id.clone()).or_default(), share);
            let moved = before - *grain;
            if moved > 0. {
                *parent.relief_food.get_mut(id).unwrap() -= moved;
                *self.relief_food.entry(id.clone()).or_default() += moved;
            }
        }
        for (id, (window, daily)) in &mut parent.seasonal.windows {
            let amount = *daily * share;
            *daily -= amount;
            self.seasonal.windows.entry(id.clone()).or_insert((*window,0.)).1 += amount;
        }
    }

    // Each of the last n observations contributes at most 1/30 of a
    // missing day. Discount the largest possible pre-window residue.
    pub(crate) fn public_shortfall_days(&self, n:i64) -> i64 {
        let Some(coverage)=self.core_meal_coverage else {return 0};
        let deficit=1.-coverage-(29_f64/30.).powi(n as i32);
        (30.*deficit).floor().max(0.) as i64
    }

    pub(crate) fn public_kcal_per_kg(&self,good:&str)->f64 { energy(good) }

    pub(crate) fn public_ration_supply(&self, good:&str, daily:f64) -> PublicRationSupply {
        let stock=self.relief_food.get(good).copied().unwrap_or_default().max(0.);
        let awarded=self.public_meals.as_deref().map_or(0.,|book|book.held(good)).min(stock);
        let release=self.seasonal.releasable(good,stock,self.nutrition<0.8);
        let free=(release-awarded).max(0.);
        let locked=(stock-awarded-free).max(0.);
        // The seasonal target includes ordinary supplies but not portions
        // already committed. Do not add two bids for the same incoming lot.
        let reserve_gap=self.reserve_bid_against(good,daily,stock-awarded);
        PublicRationSupply {
            free,locked,reserve_gap,ceiling:(daily-free).max(reserve_gap),
            #[cfg(test)]
            awarded,
        }
    }

    pub(crate) fn covers_public_meals(&self, good: &str, kg: usize, emergency: bool) -> bool {
        let stock = self.relief_food.get(good).copied().unwrap_or_default();
        let free = self.seasonal.releasable(good, stock, emergency);
        free + f64::EPSILON * stock.max(1.) >= kg as f64 / 1000.
    }

    pub(crate) fn take_public_meal(&mut self, center: &str, person: &str, day: u32) -> Option<String> {
        let book = self.public_meals.as_mut()?;
        if book.day.checked_add(1) != Some(day) { return None; }
        let good = book.pending.remove(person)?;
        let stock = self.relief_food.get_mut(&good)?;
        if *stock < 0.001 || self.seasonal.releasable(&good, *stock, book.emergency)
            + f64::EPSILON * stock.max(1.) < 0.001 { return None; }
        // The prior close authorized this kilogram, including any emergency
        // winter release. Only actual collection reduces the public balances.
        #[cfg(test)]
        split::mutation(Some(center), &good, Kind::Household, 0.001, *stock);
        #[cfg(not(test))]
        let _ = center;
        *stock = (*stock - 0.001).max(0.);
        if let Some(saved) = self.seasonal.granary.get_mut(&good) { *saved = saved.min(*stock); }
        book.issued.insert(person.to_owned(), good.clone());
        Some(good)
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReserveBook {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dried: BTreeMap<AdminId,DryLot>,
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
    pub(crate) fn has_dried_lot(&self,d:AdminId,grain:&str,at:i64) -> bool {
        self.dried.get(&d).is_some_and(|lot| lot.day == at && lot.grain == grain && lot.tonnes > 0.)
    }

    pub(crate) fn drying_needed(&self, d:AdminId, g:&str) -> bool {
        !self.dried.contains_key(&d) && self.retained.get(g).is_some_and(|&q| q > 0.)
    }

    pub(crate) fn validate_drying(&self, fields:&BTreeMap<AdminId,crate::formal_macro::ag_modernization::Field>,
        day:i64) -> bool {
        let grains = crate::formal_macro::ag_modernization::CEREALS;
        self.dried.iter().all(|(d,lot)| lot.day > 0 && lot.day <= day && day-lot.day < 112
            && lot.tonnes > 0. && lot.tonnes <= 0.98 && fields.get(d).is_some_and(|field|
                field.projects.drying == lot.day && grains[usize::from(field.crop)] == lot.grain))
            && grains.iter().all(|&g| self.dried.values().filter(|lot| lot.grain == g)
                .map(|lot|lot.tonnes).sum::<f64>() <= self.holding(g,SMALLHOLDER) + QUANTITY_EPSILON)
    }

    pub(super) fn dry_retained(&mut self, g:&str, d:AdminId, day:i64, wet:f64) -> f64 {
        if wet <= 0. {return 0.;}
        let Some(held) = self.pantry.get_mut(g).map(|a|&mut a[SMALLHOLDER]).filter(|v| **v > 0.) else {return 0.};
        let lot = self.dried.entry(d).or_insert_with(|| DryLot {day,grain:g.into(),tonnes:0.});
        if lot.day != day || lot.grain != g {return 0.;}
        // Simulation assumptions: remove 2% water, up to one gross tonne
        // per shift including the retry. Keep the gross lot off the shelf.
        let treated = wet.min(*held).min((1. - lot.tonnes / 0.98).max(0.));
        let water = treated * 0.02;
        #[cfg(test)]
        split::mutation(None,g,Kind::Loss,water,*held);
        *held -= water;
        lot.tonnes = (lot.tonnes + treated - water).min(0.98);
        treated
    }

    pub(crate) fn pantry_loss(&mut self, g:&str, day:i64, rate:f64) -> Option<(usize,f64)> {
        if self.dried.is_empty() { return None; }
        // Half the ordinary spoilage for 112 days. A dry lot remains exposed
        // to warehouse conditions. Release the designation after the last day.
        let mut spared = 0.;
        self.dried.retain(|_,lot| {
            if lot.grain != g {return true;}
            if day > lot.day && day-lot.day <= 112 {
                let loss = lot.tonnes * rate / 2.;
                lot.tonnes -= loss;
                spared += loss;
            }
            day-lot.day < 112
        });
        Some((SMALLHOLDER,spared))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.dried.is_empty() && self.windows.is_empty() && self.retained.is_empty() && self.pantry.is_empty() && self.granary.is_empty()
    }
    pub(super) fn valid(&self, relief: &BTreeMap<String,f64>) -> bool {
        let valid = |x: f64| x.is_finite() && (0. ..=MAX_AMOUNT as f64 / 1000.).contains(&x);
        self.windows.iter().all(|(g,(h,q))| cereal(g) && (1..=366).contains(&h.days) && valid(*q))
            && self.retained.iter().all(|(g,q)| cereal(g) && valid(*q))
            && self.pantry.iter().all(|(g,c)| (cereal(g) || g == "kerosene") && c.iter().all(|&x| valid(x)))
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
        if c == SMALLHOLDER && meal > 0. && !self.dried.is_empty() {
            let fraction = ((*remaining - meal) / *remaining).clamp(0.,1.);
            self.dried.retain(|_,lot| {
                if lot.grain == g {lot.tonnes *= fraction;}
                lot.tonnes > 0.
            });
        }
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
    pub(super) fn releasable(&self, good: &str, store: f64, emergency: bool) -> f64 {
        if !emergency && self.windows.get(good).is_some_and(|(h,_)| h.stocking) {
            (store - self.granary.get(good).copied().unwrap_or_default()).max(0.)
        } else { store }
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
        self.reserve_bid_against(g,funded_daily,self.relief_food.get(g).copied().unwrap_or_default())
    }
    fn reserve_bid_against(&self, g:&str, funded_daily:f64, stored:f64) -> f64 {
        self.seasonal.windows.get(g).filter(|(h,_)| h.stocking)
            .map_or(0., |(h,d)| {
                let days=grain_days(g,*h);
                (days*d-self.seasonal.private(g)-stored).max(0.).min(days*funded_daily)
            })
    }
}


impl MacroEconomy {
    /// A new-world balance sheet, not a January harvest or an unbacked
    /// purchase. The reconstructed 1899 stock replaces (never adds to) the
    /// generic opening estimate. Existing saleable grain is a first claim.
    pub(crate) fn open_previous_harvest(&mut self, populations: &BTreeMap<String, LocalInputs>,
        committed: &BTreeMap<String, BTreeMap<String, f64>>) {
        self.open_harvest_region(populations, committed, false);
    }

    pub(crate) fn open_assam_parent_harvest(&mut self, populations: &BTreeMap<String, LocalInputs>,
        committed: &BTreeMap<String, BTreeMap<String, f64>>) {
        self.open_harvest_region(populations, committed, true);
    }

    fn open_harvest_region(&mut self, populations: &BTreeMap<String, LocalInputs>,
        committed: &BTreeMap<String, BTreeMap<String, f64>>, old_raj: bool) {
        let mut assigned = Vec::new();
        let cereals = ["wheat", "rye", "rice", "maize"];
        let cash_crops = ["pulses", "oilseeds", "tobacco", "raw_cotton", "jute", "potatoes", "sugar"];
        let specification = |id: &str| {
            let i = self.inputs.indexes[id];
            let hours = self.inputs.processes.iter().find_map(|p| p.primary_hours(i)).unwrap_or(f64::INFINITY);
            (i, hours)
        };
        let specs = cereals.map(specification);
        let (coal, pit_hours) = specification("coal");
        let sugar = self.inputs.indexes["sugar"];
        let mill = self.inputs.processes.iter().find(|p| p.recipe == Some(SUGAR_REFINERY))
            .expect("opening uses the validated crop-gated refinery");
        let fuel_per_unit = mill.inputs.iter().find(|(i, _)| *i == coal)
            .expect("refinery fuel").1 / mill.outputs[0].1;
        let market_specs = cash_crops.map(|id| if id == "sugar" {
            // Mill shifts already include harvesting the fresh cane/beet;
            // the previous-season pit crew must also fit this labor budget.
            (sugar, mill.hours / mill.outputs[0].1 + fuel_per_unit * pit_hours)
        } else { specification(id) });
        for (center, node) in &mut self.local {
            if (self.inputs.industry_assam && node.unit == "cshapes_gw_750"
                || self.inputs.industry_amazon && node.unit == "brazil_1900") != old_raj { continue; }
            let pop = &populations[center];
            if pop.people <= 0. { continue; }
            let mut needs: Vec<_> = self.inputs.commodities.iter().map(|g|
                pop.basket.get(g.commodity_id.as_str()).copied().unwrap_or(0.)).collect();
            // Bread and flour remain mill orders, not edible raw household
            // grain. Make their physical input available on the market shelf.
            for process in self.inputs.processes.iter().rev() {
                let (out, units) = process.outputs[0];
                let batches = needs[out] / units;
                for &(i, q) in &process.inputs { needs[i] += batches * q; }
            }
            let pending = node.short_legs.pending_replenishment(&self.inputs, &pop.resources);
            let claimed = |id: &str| node.goods[id].inventory + pending[self.inputs.indexes[id]]
                + node.seasonal.private(id) + node.relief_food.get(id).copied().unwrap_or_default()
                + committed.get(center).and_then(|m| m.get(id)).copied().unwrap_or_default();
            let existing = cash_crops.map(claimed);
            let refinery = super::super::resources::PreviousRefinery { sugar, coal, fuel_per_unit,
                other_daily_coal: (needs[coal] - needs[sugar] * fuel_per_unit).max(0.),
                claimed_coal: claimed("coal") };
            let (crop, lots) = pop.resources.previous_crop(&specs, &market_specs, pop.classes[SMALLHOLDER], &refinery);
            // Never back a second store with goods already sold, eaten, lost,
            // earmarked, or installed as a named plant's paid opening kit.
            for (n, id) in cash_crops.iter().copied().enumerate() {
                let idx = market_specs[n].0;
                let daily = needs[idx];
                if daily <= 0. { continue; }
                let loss = f64::from(warehouse::base_loss_bp(id).expect("stored crop")) / 10_000.;
                let gross: f64 = lots.iter().map(|lot| lot.quantity[n]).sum();
                if gross <= 0. { continue; }
                let closed_season = matches!(id, "potatoes" | "sugar" | "pulses" | "tobacco");
                let ordinary_days = self.inputs.commodities[idx].target_stock_days.min(30.);
                let mut available = Vec::new();
                let mut gross_surplus = 0.;
                for lot in &lots {
                    if lot.quantity[n] <= 0. { continue; }
                    let use_per_day = daily * (lot.quantity[n] / gross);
                    let log_retention = (-loss).ln_1p();
                    let survival = (lot.age * log_retention).exp();
                    // Age past withdrawals too: goods eaten in October can
                    // neither be sold today nor continue spoiling in store.
                    let past_days = if loss > 0. { -(lot.age * log_retention).exp_m1() / loss }
                        else { lot.age };
                    let net = (lot.quantity[n] * survival - use_per_day * past_days).max(0.);
                    let days = if closed_season { grain_days(id, Horizon { days: lot.to_harvest, stocking: false }) }
                        else { ordinary_days };
                    let q = net.min(use_per_day * days);
                    gross_surplus += q;
                    available.push((lot.district, q));
                }
                // Paid factory kits, private/public stores, sale shelves and
                // both cart custody stages are already physical claims. Only
                // the residual can enter origin bins; no sale, cash or D1 flow.
                if gross_surplus <= existing[n] { continue; }
                let fraction = (gross_surplus - existing[n]) / gross_surplus;
                for (district, qty) in available {
                    let destination = if old_raj && district.index() == 4429 {
                        Some(crate::formal_macro::assam::CENTER)
                    } else if old_raj && self.inputs.industry_amazon && node.unit == "brazil_1900" {
                        crate::formal_macro::AMAZON_MARKETS.into_iter()
                            .find_map(|(d, _, key)| (usize::from(d) == district.index()).then_some(key))
                    } else { None };
                    if let Some(key) = destination {
                        assigned.push((key, district, id, qty * fraction));
                    } else {
                        node.short_legs.open_producer_stock(district, id, qty * fraction);
                    }
                }
            }
            for ((id, (idx, _)), (gross, age_sum)) in cereals.into_iter().zip(specs).zip(crop) {
                let window = pop.resources.reserve_window(idx);
                if window.days == 0 || needs[idx] <= 0. { continue; }
                let daily = needs[idx];
                let household = pop.basket.get(id).copied().unwrap_or(0.).min(daily);
                let age = if gross > 0. { age_sum / gross } else { 0. };
                let loss = f64::from(warehouse::base_loss_bp(id).unwrap_or(0)) / 10_000.;
                // The previous crop also fed people while it was harvested.
                // Do not assign days of stock that were already eaten.
                let net = (gross * (1. - loss).powf(age) - daily * age).max(0.);
                let days = grain_days(id, window);
                let shelf = &mut node.goods.get_mut(id).unwrap().inventory;
                let old = *shelf;
                let total = old.max(net.min(days * daily));
                let marketed = total.min((daily - household) * days + household * 7.);
                let reserved = (total - marketed).min(household * days).max(0.);
                let public = reserved.min(household * 7.);
                let private = reserved - public;
                if private > 0. {
                    let sum: f64 = pop.classes.iter().sum();
                    if sum > 0. {
                        let shares = pop.classes.map(|c| private * c / sum);
                        node.seasonal.pantry.insert(id.to_owned(), shares);
                    }
                }
                if public > 0. {
                    *node.relief_food.entry(id.into()).or_default() += public;
                    // Designation only: already counted inside relief_food.
                    node.seasonal.granary.insert(id.into(), public);
                }
                *shelf = total - node.seasonal.private(id) - public;
                node.seasonal.windows.insert(id.into(), (window, daily));
            }
        }
        for (key, district, id, qty) in assigned {
            self.local.get_mut(key).unwrap()
                .short_legs.open_producer_stock(district, id, qty);
        }
        // Aggregate rows index goods on sale only. Household and civic property
        // is already independently counted in the physical inventory ledger.
        for id in cereals {
            for market in self.markets.values_mut() { market.commodities.get_mut(id).unwrap().inventory = 0.; }
            for node in self.local.values() {
                self.markets.get_mut(&node.unit).unwrap().commodities.get_mut(id).unwrap().inventory += node.goods[id].inventory;
            }
        }
        self.stock_revision += 1;
    }
}
