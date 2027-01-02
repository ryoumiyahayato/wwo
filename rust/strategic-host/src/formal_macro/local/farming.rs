//! Quarterly smallholder choice. Prices are centimes per catalogue unit.
//! Risk buffers, review interval and switching speed are scenario assumptions.
use super::*;

const CASH: [&str; 6] = [
    "raw_cotton",
    "sugar",
    "oilseeds",
    "tobacco",
    "tea",
    "coffee",
];
const FOOD: [&str; 6] = ["wheat", "rice", "maize", "rye", "potatoes", "pulses"];

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    days: u8,
    stable: u8,
    grain_mean: f64,
    crop: Option<u8>,
    share: u8,
    // Scratch for this shift only. Payroll settles into class accounts before save.
    #[serde(skip)]
    planned: f64,
    #[serde(skip)]
    pub(super) earnings: f64,
    #[serde(skip)]
    pub(super) shifted_hours: f64,
}

impl Plan {
    pub(super) fn valid(self) -> bool {
        self.days < 90
            && self.stable <= 90
            && self.share <= 40
            && self.crop.is_none_or(|i| usize::from(i) < CASH.len())
            && self.crop.is_some() == (self.share > 0)
            && self.grain_mean.is_finite()
            && self.grain_mean >= 0.
    }

    fn review(&mut self, price: f64, shortage: bool, choice: Option<(u8, f64)>, replacement: f64) {
        self.days = (self.days + 1) % 90;
        self.shifted_hours = 0.;
        self.planned = 0.;
        self.earnings = 0.;
        if self.grain_mean == 0. {
            self.grain_mean = price;
        }
        let stable = (price - self.grain_mean).abs() <= self.grain_mean * 0.1;
        let spike = price > self.grain_mean * 1.25;
        self.grain_mean += (price - self.grain_mean) / 30.;
        self.stable = if stable && !shortage {
            (self.stable + 1).min(90)
        } else {
            0
        };
        if shortage || spike {
            self.share = 0;
        } else if self.days == 0 {
            // Revenue after marketing losses must buy the surrendered grain
            // with 20% headroom. Changing cash crops also starts at 10%.
            if let Some((crop, _)) = choice.filter(|(_, net)| {
                self.stable >= 30 && replacement > 0. && *net > replacement * 1.2
            }) {
                self.share = if self.crop == Some(crop) {
                    (self.share + 10).min(40)
                } else {
                    10
                };
                self.crop = Some(crop);
            } else {
                self.share = self.share.saturating_sub(10);
            }
        }
        if self.share == 0 {
            self.crop = None;
        }
    }

    pub(super) fn harvest_pay(&mut self, id: &str, hours: f64, worked: f64, payroll: f64) {
        if self.planned > 0. && self.crop.is_some_and(|c| CASH[c as usize] == id) && hours > 0. {
            let share = (self.planned / hours).min(1.);
            self.shifted_hours += worked * share;
            self.earnings += payroll * share;
        }
    }

    // Reassign only the time already budgeted for home grain. Both new
    // lots and the remaining meals go through normal extraction and payroll.
    pub(super) fn allocate(
        &mut self,
        catalog: &MarketInputs,
        unit: &str,
        pop: &LocalInputs,
        rows: &[CommodityState],
        processes: &[Process],
        plans: &mut [(f64, f64)],
        requirements: &[f64],
        nutrition: f64,
        rations: &mut Rations,
    ) -> f64 {
        let goods = &catalog.commodities;
        let mut index = 0.;
        let mut weight = 0.;
        let mut food = Vec::new();
        let mut alternatives = [None; 6];
        let mut replacement = 0.;
        let mut hours = 0.;
        let mut need = 0.;
        let mut missing = 0.;
        for (k, p) in processes.iter().enumerate() {
            let [(i, units)] = p.outputs.as_slice() else {
                continue;
            };
            if !p.inputs.is_empty() {
                continue;
            }
            let i = *i;
            let g = &goods[i];
            let id = g.commodity_id.as_str();
            let row = rows[i];
            let productivity = catalog.countries[unit].production_factor(g);
            if FOOD.contains(&id) {
                let price = row.unit_price();
                let base = g.base_price_centimes as f64;
                index += price / base.max(1.);
                weight += 1.;
                need += row.demanded * base;
                missing += row.unmet * base;
                let (batches, labor) = plans[k];
                if labor <= 0. || rations.needs[i] <= 0. {
                    continue;
                }
                let own = rations.needs[i].min(batches * units);
                let time = labor * own / (batches * units);
                hours += time;
                replacement += own * price;
                food.push((k, i, own, time));
            } else if let Some(j) = CASH.iter().position(|&s| s == id) {
                if productivity <= 0. || requirements[i] <= 0. {
                    continue;
                }
                let rate = productivity * units / p.hours;
                // Check collection before giving up grain hours and retained meals.
                let product = p.collection_product(goods, &pop.resources);
                let capacity = pop.resources.local_primary_capacity(i, 1. / rate, product);
                let limit = (requirements[i] * g.target_stock_days.max(1.) - row.inventory)
                    .min(capacity)
                    - plans[k].0 * units;
                if limit > 0. {
                    alternatives[j] = Some((k, rate, limit / rate, row.unit_price()));
                }
            }
        }
        let choice = alternatives
            .iter()
            .enumerate()
            .filter_map(|(j, alt)| {
                let (_, rate, _, price) = (*alt)?;
                // Only the producer share can fund grain purchases. Discount
                // by another 10% for marketing risk after local withholding.
                Some((
                    j as u8,
                    0.9 * 0.72 * (1. - pop.technology.tax) * rate * price,
                ))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        self.review(
            index / f64::max(weight, 1.),
            nutrition < 0.90 || missing > need * 0.15,
            choice,
            if hours > 0. { replacement / hours } else { 0. },
        );
        let Some((k, rate, room, price)) = self.crop.and_then(|j| alternatives[j as usize]) else {
            return 0.;
        };
        if hours <= 0. {
            return 0.;
        }
        let moved = (hours * f64::from(self.share) / 100.).min(room);
        let fraction = moved / hours;
        for (source, i, own, time) in food {
            let q = own * fraction;
            plans[source].0 -= q / processes[source].outputs[0].1;
            plans[source].1 -= time * fraction;
            rations.needs[i] -= q;
            rations.buy[i] += q;
        }
        plans[k].0 += moved * rate / processes[k].outputs[0].1;
        plans[k].1 += moved;
        self.planned = moved;
        0.72 * (moved * rate * price - replacement * fraction)
    }
}

#[test]
fn p495c_grain_safety() {
    let mut p = Plan::default();
    let quarter = |p: &mut Plan, net| {
        for _ in 0..90 {
            p.review(1., false, Some((2, net)), 100.);
        }
    };
    quarter(&mut p, 119.);
    assert_eq!(p.share, 0);
    quarter(&mut p, 130.);
    assert_eq!((p.crop, p.share), (Some(2), 10));
    quarter(&mut p, 130.);
    assert_eq!(p.share, 20);
    p.review(1., true, Some((2, 500.)), 100.);
    assert_eq!((p.crop, p.share), (None, 0));
    for n in 0..89 {
        p.review(
            if n % 2 == 0 { 1.5 } else { 1. },
            false,
            Some((2, 500.)),
            100.,
        );
    }
    assert_eq!(p.share, 0);
}
