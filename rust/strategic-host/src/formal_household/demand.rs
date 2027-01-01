//! Household demand in catalogue milli-units, centimes and basis points.
//! Parameters are scenario assumptions, not measured 1900 elasticities.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

mod lighting;
pub(crate) use lighting::{LampBid, LampReceipt};

pub const BP: u64 = 10_000;
pub const SAVINGS_DAYS: u64 = 7;
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tier { Survival, Ordinary, Affluent }
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Profile {
    pub class: String,
    pub preference_bp: u64,
    pub reserve_days: u64,
    pub affluent_threshold_bp: u64,
}
#[derive(Deserialize)]
pub struct Parameters {
    pub profiles: Vec<Profile>,
    pub commodities: BTreeMap<String, Tier>,
    pub price_elasticity_bp: [u64; 3],
}
pub fn parameters() -> &'static Parameters {
    static DATA: OnceLock<Parameters> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!(
        "../../../../data/alpha/household_demand_1900.json"
    )).expect("embedded household demand parameters"))
}
pub fn tier(id: &str) -> Option<Tier> { parameters().commodities.get(id).copied() }
pub fn mul_div(a: u64, b: u64, divisor: u64) -> u64 {
    (u128::from(a) * u128::from(b) / u128::from(divisor.max(1))).min(u128::from(u64::MAX)) as u64
}
pub fn expense(quantity_milli: u64, price: u64) -> u64 {
    invoice(quantity_milli, price, 1000)
}
pub(crate) fn precise_expense(quantity_milli: u64, price: u64) -> u64 {
    invoice(quantity_milli, price, 1000 * crate::formal_macro::PRICE_SCALE as u64)
}
fn invoice(quantity_milli: u64, price: u64, denominator: u64) -> u64 {
    (u128::from(quantity_milli) * u128::from(price)).div_ceil(u128::from(denominator)).min(u128::from(u64::MAX)) as u64
}
/// Cover the entire survival basket first, including any shortfall in income.
/// Income is already in the wallet. Only the remaining savings are spread over a week.
fn discretionary_budget(cash: u64, income: u64, basic_cost: u64) -> u64 {
    let surplus = cash.saturating_sub(basic_cost);
    let earned = income.min(cash).saturating_sub(basic_cost);
    earned + (surplus - earned) / SAVINGS_DAYS
}

/// Basic needs do not grow with wealth; the other layers use real purchasing power.
pub fn scale_bp(profile: &Profile, tier: Tier, cash: u64, income: u64, basic_cost: u64,
                price: u64, reference_price: u64) -> u64 {
    if tier == Tier::Survival { return BP; }
    if basic_cost == 0 || cash == 0 || price == 0 || reference_price == 0 { return 0; }
    let means = mul_div(discretionary_budget(cash, income, basic_cost), BP, basic_cost);
    let scale = match tier {
        Tier::Survival => BP,
        Tier::Ordinary => mul_div(mul_div(means, 4 * BP, BP.saturating_add(means)), profile.preference_bp, BP),
        Tier::Affluent => {
            // Ramp up to full preference as the savings buffer fills.
            let reserve = basic_cost.saturating_mul(profile.reserve_days);
            let savings = cash.saturating_sub(income.max(basic_cost));
            let excess = means.saturating_sub(profile.affluent_threshold_bp);
            let desired = mul_div(excess, profile.preference_bp, BP).min(16 * BP);
            if reserve == 0 { desired } else { mul_div(desired, savings.min(reserve), reserve) }
        }
    };
    let ratio = mul_div(price, BP, reference_price).max(1);
    let elasticity = parameters().price_elasticity_bp[tier as usize];
    let denominator = if ratio >= BP {
        BP.saturating_add(mul_div(ratio - BP, elasticity, BP))
    } else {
        BP.saturating_sub(mul_div(BP - ratio, elasticity, BP)).max(BP / 2)
    };
    mul_div(scale, BP, denominator)
}

#[derive(Clone, Copy)]
pub struct Good {
    pub tier: Tier,
    pub staple: bool,
    pub price: u64,
    pub reference_price: u64,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
pub struct Account { pub cash: u64, pub income: u64, pub spending: u64 }
#[derive(Debug)]
pub struct Purchases {
    pub demand: Vec<u64>, pub bought: Vec<u64>, pub by_class: Vec<[u64; 5]>,
    /// Open orders payable from the wallets' actual remaining cash.
    pub unfilled_funded: Vec<u64>,
}
pub(crate) fn allocate_stock(stock: u64, requested: [u64; 5]) -> [u64; 5] {
    let total: u128 = requested.iter().map(|&q| u128::from(q)).sum();
    if total <= u128::from(stock) { return requested; }
    let weighted = requested.map(|q| u128::from(q) * u128::from(stock));
    let mut allocated = weighted.map(|q| (q / total) as u64);
    let mut remainders = std::array::from_fn::<_, 5, _>(|c| (weighted[c] % total, c));
    remainders.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let leftover = stock - allocated.iter().sum::<u64>();
    // There are five classes, so fewer than five transferable milli-units remain.
    for &(_, c) in remainders.iter().take(leftover as usize) { allocated[c] += 1; }
    allocated
}
pub(crate) const METER_TICKS_PER_CENTIME: u32 = 1000 * crate::formal_macro::PRICE_SCALE as u32;

/// Non-transferable fractions on a single residential meter per class.
/// The same meter survives a change of operator at the concession.
#[derive(Clone, Copy, Default, Serialize)]
pub struct MeterPrepayment {
    pub opening_ticks: [u32; 5],
    pub applied_ticks: [u32; 5],
    pub added_ticks: [u32; 5],
    pub closing_ticks: [u32; 5],
}

impl MeterPrepayment {
    fn charge(&mut self, c: usize, delivered: u64, price: u64) -> u64 {
        let scale = u128::from(METER_TICKS_PER_CENTIME);
        let value = u128::from(delivered) * u128::from(price);
        let applied = value.min(u128::from(self.opening_ticks[c]));
        let due = value - applied;
        self.applied_ticks[c] = applied as u32;
        self.added_ticks[c] = ((scale - due % scale) % scale) as u32;
        self.closing_ticks[c] = self.opening_ticks[c] - self.applied_ticks[c] + self.added_ticks[c];
        // The full signed quantity was funded at this price before offsets.
        due.div_ceil(scale).min(u128::from(u64::MAX)) as u64
    }
}

/// Connected homes are sampled in the same proportions as the five classes.
/// This ceiling is part of each existing discretionary purse, never extra cash.
#[derive(Default)]
pub(crate) struct ServiceBudget {
    pub index: usize,
    pub connected: f64,
    coverage: Option<[(f64, f64); 5]>,
    pub people: f64,
    pub available: [u64; 5],
    pub limits: [u64; 5],
    pub pending: [u64; 5],
    /// Already reserved in the ledger, excluded from Account.cash.
    pub signed: Option<[u64; 5]>,
    pub prepayment: Option<MeterPrepayment>,
    pub billed: [u64; 5],
}

impl ServiceBudget {
    pub(crate) fn power(index: usize, homes: u64, people: f64) -> Self {
        let served = homes as f64 * crate::formal_population::households::URBAN_HOUSEHOLD_SIZE;
        Self { index, connected: served.min(people), people, ..Default::default() }
    }

    pub(crate) fn restrict_to(&mut self, served: [f64; 5], shares: [f64; 5]) {
        self.coverage = Some(std::array::from_fn(|c| {
            // Keep the original micro-person rounding where the local cap
            // does not bind. A tighter share can only reduce that ceiling.
            if shares[c] > 0. && served[c] >= self.connected * shares[c] {
                (self.connected, self.people)
            } else { (served[c], self.people * shares[c]) }
        }));
        self.connected = served.into_iter().sum::<f64>().min(self.connected);
    }

    fn allocate(&mut self, available: [u64; 5]) {
        self.available = available;
        if let Some(coverage) = self.coverage {
            self.limits = std::array::from_fn(|i| {
                let (served, basket) = coverage[i];
                if served <= 0. || basket <= 0. { return 0; }
                if served >= basket { return available[i]; }
                mul_div(available[i], (served * 1_000_000.).floor() as u64,
                    (basket * 1_000_000.).ceil() as u64)
            });
            return;
        }
        if self.connected == self.people && self.people > 0. {
            self.limits = available;
            return;
        }
        // Basket population includes fractional participation. Round the
        // numerator down and denominator up before allocating whole centimes.
        let served = (self.connected * 1_000_000.).floor() as u64;
        let total = (self.people * 1_000_000.).ceil() as u64;
        self.limits = available.map(|cash| mul_div(cash, served, total));
    }
}

/// One stock, five purses. Every purchase is funded; scarce goods are allocated
/// proportionately, with whole milli-unit remainders assigned by largest remainder.
pub fn settle(goods: &[Good], baskets: &[Vec<u64>; 5], stock: &mut [u64], accounts: &mut [Account; 5]) -> Purchases {
    assert!(baskets.iter().all(|b| b.len() == goods.len()));
    clear(goods, stock, accounts, 1, &[], 0, None, |i, c, factor| mul_div(baskets[c][i], factor, BP)).0
}
pub(crate) fn settle_precise(goods: &[Good], stock: &mut [u64], accounts: &mut [Account; 5],
    service: Option<&mut ServiceBudget>,
    order: impl FnMut(usize, usize, u64) -> u64) -> (Purchases, [u64; 5]) {
    settle_with_retail(goods, stock, accounts, &[], 0, service, order)
}

/// Price a candidate against the same ordinary basket without publishing a
/// purchase, consuming stock, or advancing a household's fractional carry.
pub(crate) fn preview_service(goods: &[Good], mut accounts: [Account; 5], service: &mut ServiceBudget,
    order: impl FnMut(usize, usize, u64) -> u64) -> Purchases {
    let mut room = vec![crate::formal_ledger::MAX_AMOUNT as u64; goods.len()];
    clear(goods, &mut room, &mut accounts, crate::formal_macro::PRICE_SCALE as u64,
        &[], 0, Some(service), order).0
}

pub(crate) fn settle_with_retail(goods: &[Good], stock: &mut [u64], accounts: &mut [Account; 5],
    retail: &[u64], day: u64, service: Option<&mut ServiceBudget>,
    order: impl FnMut(usize, usize, u64) -> u64) -> (Purchases, [u64; 5]) {
    settle_with_lamps(goods, stock, accounts, retail, day, service, None, order)
}

pub(crate) fn settle_with_lamps(goods: &[Good], stock: &mut [u64], accounts: &mut [Account; 5],
    retail: &[u64], day: u64, service: Option<&mut ServiceBudget>, lamps: Option<&mut LampBid>,
    order: impl FnMut(usize, usize, u64) -> u64) -> (Purchases, [u64; 5]) {
    let mut service = service;
    let (mut purchases, basic) = clear_orders(goods, stock, accounts, crate::formal_macro::PRICE_SCALE as u64,
        retail, day, service.as_deref_mut(), lamps, order);
    if let Some(line) = service.filter(|s| s.signed.is_some()) {
        let i = line.index;
        let subscribed = line.signed.unwrap();
        let delivered = allocate_stock(stock[i], subscribed);
        for c in 0..5 {
            let bill = match &mut line.prepayment {
                Some(balance) => balance.charge(c, delivered[c], goods[i].price),
                None => precise_expense(delivered[c], goods[i].price),
            };
            line.billed[c] = bill;
            accounts[c].spending += bill;
            stock[i] -= delivered[c];
            line.pending[c] = subscribed[c] - delivered[c];
        }
        purchases.demand[i] = subscribed.iter().sum();
        purchases.bought[i] = delivered.iter().sum();
        purchases.by_class[i] = delivered;
        purchases.unfilled_funded[i] = line.pending.iter().sum();
    }
    #[cfg(test)]
    tests::record_paid(goods, &purchases);
    (purchases, basic)
}
fn clear(goods: &[Good], stock: &mut [u64], accounts: &mut [Account; 5], scale: u64, retail: &[u64], day: u64,
    service: Option<&mut ServiceBudget>,
    order: impl FnMut(usize, usize, u64) -> u64) -> (Purchases, [u64; 5]) {
    clear_orders(goods, stock, accounts, scale, retail, day, service, None, order)
}
fn clear_orders(goods: &[Good], stock: &mut [u64], accounts: &mut [Account; 5], scale: u64, retail: &[u64], day: u64,
    mut service: Option<&mut ServiceBudget>, mut lamps: Option<&mut LampBid>,
    mut order: impl FnMut(usize, usize, u64) -> u64) -> (Purchases, [u64; 5]) {
    let denominator = 1000 * scale;
    let expense = |q,p| invoice(q,p,denominator);
    assert_eq!(goods.len(), stock.len());
    let mut result = Purchases {
        demand: vec![0; goods.len()], bought: vec![0; goods.len()], by_class: vec![[0; 5]; goods.len()],
        unfilled_funded: vec![0; goods.len()],
    };
    let mut unfilled = vec![[0; 5]; goods.len()];
    let initial = *accounts;
    // Quote each good once, after applying its tier factor. Both survival
    // stages finish before discretionary spending draws on the shared budget.
    let mut basic = [0u64; 5];
    let mut spending_basis = [0; 5];
    let mut next_meal = [0; 5];
    let mut discretionary_cash = [0; 5];
    for stage in 0..4 {
        if stage == 2 {
            if let Some(bid) = lamps.as_deref_mut() {
                bid.quote(goods, stock, &unfilled);
                bid.receipt.kitchen_kg = result.by_class[bid.vegetable];
            }
            for c in 0..5 {
                // Reserve at most one daily replacement basket on empty shelves.
                // A scarcity quote on an item nobody can buy is not an
                // invoice; value that reserve at no more than its ordinary price.
                next_meal[c] = goods.iter().enumerate().filter(|(_,g)| g.tier == Tier::Survival)
                    .fold(0u64, |due,(i,g)| due.saturating_add(expense(unfilled[i][c],
                        if stock[i] == 0 { g.price.min(g.reference_price) } else { g.price })));
                spending_basis[c] = initial[c].cash.saturating_sub(accounts[c].cash)
                    .saturating_add(next_meal[c]);
                discretionary_cash[c] = discretionary_budget(initial[c].cash, initial[c].income, spending_basis[c]);
            }
        }
        let discretionary = stage >= 2;
        let mut orders = vec![[0u64; 5]; goods.len()];
        for (i, g) in goods.iter().enumerate() {
            let priority = match g.tier { Tier::Survival => usize::from(!g.staple), Tier::Ordinary => 2, Tier::Affluent => 3 };
            if priority != stage || g.price == 0 { continue; }
            for c in 0..5 {
                let factor = scale_bp(&parameters().profiles[c], g.tier, initial[c].cash, initial[c].income,
                                      if discretionary { spending_basis[c] } else { basic[c] }, g.price, g.reference_price);
                orders[i][c] = order(i, c, factor);
                if let Some(bid) = lamps.as_deref_mut().filter(|bid| bid.kerosene == i && stage == 2) {
                    if let Some(limit) = bid.daily_limit {
                        let later = bid.receipt.reserve_requested_kg.get_or_insert([0; 5]);
                        later[c] = orders[i][c].saturating_sub(limit[c]);
                        orders[i][c] -= later[c];
                    }
                }
                if !discretionary {
                    basic[c] = basic[c].saturating_add(expense(orders[i][c], g.price));
                }
            }
            // The initial budget split is provisional. A shortage on one line
            // can release cash for another line in the same basket.
            result.demand[i] = orders[i].iter().copied().fold(0, u64::saturating_add);
        }
        // Missing necessities must not reserve cash. Cap each buyer's offer at
        // physical stock, but do not allot that stock until the orders are funded.
        let mut offered = orders.clone();
        if !discretionary {
            for (i, row) in offered.iter_mut().enumerate() {
                for q in row { *q = (*q).min(stock[i]); }
            }
        }
        let mut remaining: [u64; 5] = std::array::from_fn(|c| {
            if !discretionary { return accounts[c].cash; }
            accounts[c].cash.saturating_sub(next_meal[c]).min(discretionary_cash[c])
        });
        if let Some(line) = service.as_deref_mut().filter(|s| stage == 2 && s.signed.is_none()) {
            line.allocate(remaining);
            let i = line.index;
            for (c, q) in offered[i].iter_mut().enumerate() {
                *q = (*q).min(mul_div(line.limits[c], denominator, goods[i].price));
            }
        }
        let costs: [u64; 5] = std::array::from_fn(|c| goods.iter().enumerate()
            .fold(0u64, |sum, (i, g)| sum.saturating_add(expense(offered[i][c], g.price))));
        let budgets: [u64; 5] = std::array::from_fn(|c| remaining[c].min(costs[c]));
        // One proportional pass, then one pass to spend money released by
        // scarcity/rounding. Both share a stage budget; neither loops over units.
        for refill in [false, true] {
            for (i, g) in goods.iter().enumerate() {
                let priority = match g.tier { Tier::Survival => usize::from(!g.staple), Tier::Ordinary => 2, Tier::Affluent => 3 };
                let lamp = lamps.as_deref_mut().filter(|bid| bid.kerosene == i && stage == 2);
                if priority != stage || g.price == 0 || refill && stock[i] == 0 && lamp.is_none() { continue; }
                let wanted: [u64; 5] = std::array::from_fn(|c| if refill {
                    let target = if service.as_ref().is_some_and(|line| line.index == i) {
                        offered[i][c]
                    } else { orders[i][c] };
                    target - result.by_class[i][c]
                } else {
                    mul_div(offered[i][c], budgets[c], costs[c].max(1))
                });
                if let Some(bid) = lamp {
                    bid.fill(wanted, &mut orders[i], stock, accounts, &mut result,
                        &mut remaining, &mut discretionary_cash);
                    continue;
                }
                let funded = std::array::from_fn(|c| {
                    let bought = result.by_class[i][c];
                    let paid = expense(bought, g.price);
                    let affordable = mul_div(paid.saturating_add(remaining[c].min(accounts[c].cash)), denominator, g.price);
                    wanted[c].min(affordable.saturating_sub(bought))
                });
                if let Some(&q) = retail.get(i).filter(|&&q| !refill && q > 0) {
                    // One share of the same shelf. Rotate indivisible remainders
                    // across days. Only the five wallets settle in this pass.
                    let total = funded.iter().map(|&v| u128::from(v)).sum::<u128>() + u128::from(q);
                    let part = u128::from(q) * u128::from(stock[i]);
                    let fraction = part % total;
                    let carry = (fraction * u128::from(day) % total) + fraction >= total;
                    let share = (part / total + u128::from(carry)).min(u128::from(q)) as u64;
                    stock[i] -= share;
                }
                let allocated = allocate_stock(stock[i], funded);
                for (c, q) in allocated.into_iter().enumerate() {
                    let bought = result.by_class[i][c];
                    // Refill the same invoice, rather than charging two rounded-up bills.
                    let paid = expense(bought + q, g.price) - expense(bought, g.price);
                    remaining[c] -= paid;
                    accounts[c].cash -= paid;
                    accounts[c].spending = accounts[c].spending.saturating_add(paid);
                    if discretionary { discretionary_cash[c] -= paid; }
                    result.bought[i] += q;
                    result.by_class[i][c] += q;
                    stock[i] -= q;
                }
            }
        }
        for (i, row) in orders.iter().enumerate() {
            for c in 0..5 {
                let missing = row[c].saturating_sub(result.by_class[i][c]);
                if missing != 0 {
                    unfilled[i][c] = missing;
                }
            }
        }
    }
    // Paid bills have first claim. Post only what the purse can still cover,
    // without touching cash until a purchase actually clears.
    let mut cash = accounts.map(|account| account.cash);
    for stage in 0..4 {
        for (i, g) in goods.iter().enumerate() {
            let priority = match g.tier { Tier::Survival => usize::from(!g.staple), Tier::Ordinary => 2, Tier::Affluent => 3 };
            if priority != stage || g.price == 0 { continue; }
            for (c, &missing) in unfilled[i].iter().enumerate() {
                let budget = if stage < 2 { cash[c] } else { cash[c].min(discretionary_cash[c]) };
                let mut funded = missing.min(mul_div(budget, denominator, g.price));
                if let Some(bid) = lamps.as_deref_mut().filter(|bid| bid.kerosene == i) {
                    funded = bid.pending(c, result.by_class[i][c], funded);
                }
                if let Some(line) = service.as_deref_mut().filter(|line| line.index == i) {
                    // A future bid must fund a fresh invoice out of what
                    // remains after both passes of today's single invoice.
                    let paid = expense(result.by_class[i][c], g.price);
                    let left = line.limits[c].saturating_sub(paid);
                    funded = funded.min(mul_div(left, denominator, g.price));
                    line.pending[c] = funded;
                }
                let cost = expense(funded, g.price);
                cash[c] -= cost;
                if stage >= 2 { discretionary_cash[c] -= cost; }
                result.unfilled_funded[i] = result.unfilled_funded[i].saturating_add(funded);
            }
        }
    }
    if let Some(bid) = lamps {
        bid.restock(stock, accounts, &mut result, cash, discretionary_cash, basic);
    }
    (result, basic)
}

/// Export the exact purchase engine for the acceptance figure. The standardized
/// basket isolates class preferences; these are sensitivity scenarios, not census observations.
#[derive(Serialize)]
pub struct CurvePoint {
    pub class: String, pub wealth_days: u64, pub income_centimes: u64,
    pub savings_centimes: u64, pub spending_centimes: [u64; 3], pub food_spending_centimes: u64,
}
pub fn audit_curves() -> Vec<CurvePoint> {
    let catalog: serde_json::Value = serde_json::from_str(include_str!("../../../../data/alpha/commodity_market_1900.json")).unwrap();
    // A standardized group basket in catalogue milli-units; it deliberately retains
    // separate grain, fuel, clothes, protein and manufactured goods.
    let basket = [("bread", 20000), ("coal", 5000), ("clothing", 2000),
        ("meat", 1000), ("fish", 1000), ("sugar", 2000), ("leather_goods",1000),
        ("soap", 1000), ("paper", 1000), ("fine_clothing",2000),
        ("jewelry_watches",1000), ("porcelain_fine_glass",1000)];
    let food_ids = ["bread", "meat", "fish", "sugar"];
    let goods: Vec<_> = basket.iter().map(|(id,_)| {
        let row = catalog["commodities"].as_array().unwrap().iter().find(|g| g["commodity_id"] == *id).unwrap();
        let price = row["base_price_centimes"].as_u64().unwrap();
        Good { tier: tier(id).unwrap(), staple: *id == "bread", price, reference_price: price }
    }).collect();
    let basic: u64 = goods.iter().zip(basket).filter(|(g,_)| g.tier == Tier::Survival)
        .map(|(g,(_,q))| expense(q,g.price)).sum();
    let mut points = Vec::new();
    for c in 0..4 {
        for wealth in 0..=180 {
            let income = basic + basic * wealth / 60;
            let savings = basic * wealth;
            let mut accounts = [Account::default();5];
            accounts[c] = Account {cash: savings + income, income, spending:0};
            let baskets = std::array::from_fn(|i| basket.iter().map(|(_,q)| if i == c {*q} else {0}).collect());
            let mut stock = vec![1_000_000_000;goods.len()];
            let purchased = settle(&goods,&baskets,&mut stock,&mut accounts);
            let mut spent = [0;3];
            let mut food = 0;
            for (i,g) in goods.iter().enumerate() {
                let cost = expense(purchased.bought[i],g.price);
                spent[g.tier as usize] += cost;
                if food_ids.contains(&basket[i].0) {food += cost;}
            }
            points.push(CurvePoint { class: parameters().profiles[c].class.clone(), wealth_days: wealth,
                income_centimes: income, savings_centimes:savings, spending_centimes:spent, food_spending_centimes:food });
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_oil_remains_affordable_with_only_a_survival_budget() {
        let oil = Good { tier: tier("vegetable_oil").unwrap(), staple: true, price: 1, reference_price: 1 };
        assert_eq!(oil.tier,Tier::Survival);
        // The staple-substitution path may replace grain calories with oil.
        // A household with exactly the oil cost must not need disposable income.
        let baskets = std::array::from_fn(|c| vec![if c == 0 {1000} else {0}]);
        let mut accounts = [Account::default();5];
        accounts[0].cash = 1;
        let mut stock = [1000];
        let result = settle(&[oil],&baskets,&mut stock,&mut accounts);
        assert_eq!(result.bought,[1000]);
        assert_eq!(accounts[0].cash,0);
        assert_eq!(accounts[0].spending,1);
    }
    #[test]
    fn scarce_coal_is_sold_to_the_class_that_can_pay() {
        let coal = Good { tier: Tier::Survival, staple: false, price: 100, reference_price: 100 };
        let baskets = [vec![1000], vec![1000], vec![0], vec![0], vec![0]];
        let mut accounts = [Account::default(); 5];
        accounts[1].cash = 100;
        let mut stock = [1000];

        let result = settle(&[coal], &baskets, &mut stock, &mut accounts);

        assert_eq!(result.demand, [2000]);
        assert_eq!(result.bought, [1000]);
        assert_eq!(result.by_class, [[0, 1000, 0, 0, 0]]);
        assert_eq!(stock, [0]);
        assert_eq!(accounts.map(|a| a.cash), [0, 0, 0, 0, 0]);
        assert_eq!(accounts.map(|a| a.spending), [0, 100, 0, 0, 0]);
    }
    #[test]
    fn goods_in_the_same_stage_share_one_cash_budget() {
        let goods = [Good { tier: Tier::Survival, staple: false, price: 100, reference_price: 100 }; 2];
        let baskets = [vec![1000, 1000], vec![1000, 1000], vec![0, 0], vec![0, 0], vec![0, 0]];
        let mut accounts = [Account::default(); 5];
        accounts[1].cash = 100;
        let mut stock = [1000, 1000];

        let result = settle(&goods, &baskets, &mut stock, &mut accounts);

        assert_eq!(result.demand, [2000, 2000]);
        assert_eq!(result.bought, [500, 500]);
        assert_eq!(result.by_class, [[0, 500, 0, 0, 0], [0, 500, 0, 0, 0]]);
        assert_eq!(stock, [500, 500]);
        assert_eq!(accounts[1], Account { cash: 0, income: 0, spending: 100 });
        assert_eq!(accounts[0], Account::default());
    }
    #[test]
    fn refill_spends_released_cash_without_rounding_the_invoice_twice() {
        let goods = [Good { tier: Tier::Survival, staple: false, price: 101, reference_price: 101 }; 2];
        let baskets = [vec![1000, 1000], vec![1000, 0], vec![0, 0], vec![0, 0], vec![0, 0]];
        let mut accounts = [Account::default(); 5];
        accounts[0].cash = 101;
        accounts[1].cash = 101;
        let mut stock = [1000, 1000];

        let result = settle(&goods, &baskets, &mut stock, &mut accounts);

        // The first class pays 34 for 333 milli-units of the scarce good.
        // Its remaining 67 buys 663 of the other good, in one cumulative invoice.
        assert_eq!(result.demand, [2000, 1000]);
        assert_eq!(result.bought, [1000, 663]);
        assert_eq!(result.by_class, [[333, 667, 0, 0, 0], [663, 0, 0, 0, 0]]);
        assert_eq!(stock, [0, 337]);
        assert_eq!(accounts[0], Account { cash: 0, income: 0, spending: 101 });
        assert_eq!(accounts[1], Account { cash: 33, income: 0, spending: 68 });
    }
    #[test]
    fn scarce_integer_lots_are_allocated_without_overflow_or_disappearing() {
        let good = Good { tier: Tier::Survival, staple: true, price: 1000, reference_price: 1000 };
        let baskets = std::array::from_fn(|_| vec![1]);
        let mut accounts = [Account { cash: 1, income: 0, spending: 0 }; 5];
        let mut stock = [3];

        let result = settle(&[good], &baskets, &mut stock, &mut accounts);

        assert_eq!(result.demand, [5]);
        assert_eq!(result.bought, [3]);
        assert_eq!(result.by_class, [[1, 1, 1, 0, 0]]);
        assert_eq!(stock, [0]);
        assert_eq!(accounts.map(|a| a.cash), [0, 0, 0, 1, 1]);
        assert_eq!(accounts.map(|a| a.spending), [1, 1, 1, 0, 0]);
        assert_eq!(allocate_stock(u64::MAX, [u64::MAX; 5]), [3_689_348_814_741_910_323; 5]);
        // One counter buyer and one household can each afford one kilogram.
        // Only a household sale touches this purse. The counter share remains
        // on the public shelf until a separate paid retail transaction.
        let mut sold = 0;
        for day in 1..=2 {
            let mut accounts = [Account::default(); 5];
            accounts[0].cash = 1;
            let (orders, _) = clear(&[good], &mut [1], &mut accounts, 1, &[1], day, None,
                |_, c, _| u64::from(c == 0));
            sold += orders.bought[0];
            assert_eq!(orders.bought[0], accounts[0].spending);
            assert_eq!(orders.bought[0] + orders.unfilled_funded[0], 1);
            assert_eq!(orders.demand[0], 1);
        }
        assert_eq!(sold, 1);
    }
    #[test]
    fn staple_priority_precedes_other_basics_and_discretionary_purchases() {
        let goods = [Good { tier: Tier::Survival, staple: false, price: 100, reference_price: 100 },
                     Good { tier: Tier::Survival, staple: true, price: 100, reference_price: 100 },
                     Good { tier: Tier::Affluent, staple: false, price: 100, reference_price: 100 }];
        let baskets = std::array::from_fn(|c| if c == 0 { vec![1000; 3] } else { vec![0; 3] });
        let mut accounts = [Account::default(); 5];
        accounts[0].cash = 100;
        let mut stock = [1000; 3];

        let result = settle(&goods, &baskets, &mut stock, &mut accounts);

        assert_eq!(result.demand, [1000, 1000, 0]);
        assert_eq!(result.bought, [0, 1000, 0]);
        assert_eq!(stock, [1000, 0, 1000]);
        assert_eq!(accounts[0], Account { cash: 0, income: 0, spending: 100 });
    }
    #[test]
    fn p69_funded_remainder_cannot_exceed_physical_shortage() {
        let goods = [Good { tier: Tier::Ordinary, staple: false, price: 100, reference_price: 100 }; 2];
        let mut accounts = [Account::default(); 5];
        accounts[0] = Account { cash: 100, income: 100, spending: 0 };
        let (p, _) = clear(&goods, &mut [250, 0], &mut accounts, 1, &[], 0, None,
            |_, c, _| if c == 0 { 1000 } else { 0 });
        assert_eq!(p.demand, [1000, 1000]);
        assert_eq!(p.bought, [250, 0]);
        assert_eq!(p.unfilled_funded, [750, 0]);
        assert_eq!(accounts[0].cash, 75);
        for i in 0..2 {
            assert!(p.unfilled_funded[i] <= p.demand[i] - p.bought[i]);
        }
    }

    #[test]
    fn a_physical_shortage_leaves_a_separately_funded_ordinary_order() {
        let goods = [
            Good { tier: Tier::Survival, staple: false, price: 100, reference_price: 100 },
            Good { tier: Tier::Ordinary, staple: false, price: 100, reference_price: 100 },
        ];
        let baskets = std::array::from_fn(|c| if c == 0 { vec![1000, 1000] } else { vec![0, 0] });
        let mut accounts = [Account::default(); 5];
        accounts[0] = Account { cash: 1_000, income: 500, spending: 0 };
        let bought = settle(&goods, &baskets, &mut [0, 1000], &mut accounts);
        assert_eq!(bought.unfilled_funded[0], 1000);
        assert!(bought.bought[1] > 0);
        assert!(accounts[0].cash >= 100);
    }

    #[test]
    fn income_savings_threshold_prices_and_overflow() {
        for p in &parameters().profiles {
            assert_eq!(scale_bp(p, Tier::Survival, 0, 0, 100, 100, 100), BP);
            assert_eq!(scale_bp(p, Tier::Affluent, 200, 200, 100, 100, 100), 0);
            assert_eq!(scale_bp(p, Tier::Ordinary, 0, 0, 100, 100, 100), 0);
            let rich = scale_bp(p, Tier::Affluent, 100_000, 500, 100, 100, 100);
            assert!(rich > 0);
            assert!(scale_bp(p, Tier::Affluent, 100_000, 500, 100, 200, 100) < rich);
            assert!(scale_bp(p, Tier::Ordinary, 100_000, 500, 100, 100, 100) > scale_bp(p, Tier::Ordinary, 500, 100, 100, 100, 100));
            scale_bp(p, Tier::Affluent, u64::MAX, u64::MAX, 1, u64::MAX, 1);
        }
    }
    #[test]
    fn scarce_basics_do_not_freeze_funded_higher_tiers_or_duplicate_cash() {
        let goods = [Good { tier: Tier::Survival, staple: true, price: 101, reference_price: 101 },
                     Good { tier: Tier::Ordinary, staple: false, price: 53, reference_price: 53 },
                     Good { tier: Tier::Affluent, staple: false, price: 17, reference_price: 17 }];
        let baskets = std::array::from_fn(|_| vec![1000,1000,1000]);
        for available in [0,1,3999,5000,100000] {
            let mut stock = [available, 100000, 100000];
            let before = stock;
            let mut accounts = [Account { cash: 10000, income: 1000, spending: 0 }; 5];
            let result = settle(&goods, &baskets, &mut stock, &mut accounts);
            for i in 0..3 {
                assert_eq!(before[i] - stock[i], result.bought[i]);
                assert_eq!(result.by_class[i].iter().sum::<u64>(), result.bought[i]);
            }
            // Later consumption tiers must not erase earlier demand or purchases.
            assert_eq!(result.demand[0], 5000);
            for a in accounts { assert_eq!(a.cash + a.spending, 10000); }
            assert!(result.bought[2] > 0, "solvent households may spend beyond their protected meal");
        }
    }
    #[test]
    fn demand_ids_are_registered_and_class_order_is_stable() {
        let catalog: serde_json::Value = serde_json::from_str(include_str!("../../../../data/alpha/commodity_market_1900.json")).unwrap();
        for id in parameters().commodities.keys() {
            assert!(catalog["commodities"].as_array().unwrap().iter().any(|g| g["commodity_id"] == *id), "{id}");
        }
        assert_eq!(parameters().profiles.iter().map(|p| p.class.as_str()).collect::<Vec<_>>(), ["manual", "smallholder", "salaried", "proprietor", "unclassified"]);
    }
    #[test]
    fn engel_curves_use_the_purchase_engine_and_export_on_request() {
        let points = audit_curves();
        for c in 0..4 {
            let rows = &points[c*181..(c+1)*181];
            assert_eq!(rows[0].spending_centimes[1..],[0,0]);
            assert!(rows[180].spending_centimes[2] > rows[30].spending_centimes[2]);
            for pair in rows.windows(2) {
                let a = &pair[0]; let b = &pair[1];
                let sum_a: u64 = a.spending_centimes.iter().sum();
                let sum_b: u64 = b.spending_centimes.iter().sum();
                // Integer lot rounding permits at most two basis points of local noise.
                let ea = mul_div(a.food_spending_centimes,BP,sum_a);
                let eb = mul_div(b.food_spending_centimes,BP,sum_b);
                assert!(eb <= ea + 2, "{} wealth {}: {ea} -> {eb}", b.class, b.wealth_days);
            }
        }
        if let Ok(path) = std::env::var("WWO_DEMAND_AUDIT_PATH") {
            std::fs::write(path, serde_json::to_vec_pretty(&points).unwrap()).unwrap();
        }
    }

    #[test]
    fn survival_only_cash_never_funds_higher_tiers_even_with_shortages() {
        let goods = ["bread", "coal", "clothing", "soap", "fine_clothing"].map(|id| Good {
            tier: tier(id).unwrap(), staple: id == "bread", price: 100, reference_price: 100,
        });
        let baskets = std::array::from_fn(|_| vec![1000; 5]);
        for income in [0, 300, 500] {
            for supply in [0, 5000] {
                let mut wallets = [Account { cash: 300, income, spending: 0 }; 5];
                let mut stock = [5000, supply, 5000, 5000, 5000];
                let orders = settle(&goods, &baskets, &mut stock, &mut wallets);
                assert_eq!(orders.bought, [5000, supply, 5000, 0, 0]);
                assert_eq!(orders.unfilled_funded, [0, 5000 - supply, 0, 0, 0]);
                assert_eq!(&orders.demand[3..], &[0, 0]);
                for wallet in wallets {
                    assert_eq!(wallet.cash + wallet.spending, 300);
                    assert_eq!(wallet.cash, if supply == 0 { 100 } else { 0 });
                }
            }
        }
    }

    #[test]
    fn savings_cover_the_basic_shortfall_before_the_daily_draw() {
        let goods = [Tier::Survival, Tier::Ordinary, Tier::Affluent].map(|tier| Good {
            tier, staple: tier == Tier::Survival, price: 100, reference_price: 100,
        });
        let baskets = std::array::from_fn(|_| vec![1000; 3]);
        let mut wallets = [Account { cash: 170, income: 80, spending: 0 }; 5];
        let orders = settle(&goods, &baskets, &mut [5000, 5000, 5000], &mut wallets);
        for (c, wallet) in wallets.iter().enumerate() {
            assert_eq!(orders.by_class[0][c], 1000);
            assert!(orders.by_class[1][c] > 0);
            assert_eq!(wallet.spending, 100 + 70 / SAVINGS_DAYS);
            assert_eq!(wallet.cash + wallet.spending, 170);
        }
    }

    #[test]
    fn a_day_of_savings_and_surplus_income_fund_both_discretionary_tiers() {
        let goods = [("bread", 100), ("soap", 10), ("fine_clothing", 50)].map(|(id, price)| Good {
            tier: tier(id).unwrap(), staple: id == "bread", price, reference_price: price,
        });
        let baskets = std::array::from_fn(|_| vec![1000; 3]);
        let mut wallets = [Account { cash: 250, income: 150, spending: 0 }; 5];
        let mut stock = [5000, 20000, 20000];
        let orders = settle(&goods, &baskets, &mut stock, &mut wallets);
        for (c, wallet) in wallets.iter().enumerate() {
            assert_eq!(orders.by_class[0][c], 1000);
            assert!(orders.by_class[1][c] > 0 && orders.by_class[2][c] > 0);
            let paid: u64 = goods.iter().zip(&orders.by_class)
                .map(|(g, q)| expense(q[c], g.price)).sum();
            assert_eq!(wallet.spending, paid);
            assert_eq!(wallet.cash + paid, 250);
            assert!(paid <= 150 + 100 / SAVINGS_DAYS);
        }
    }

    // Keep the class split before local markets aggregate the paid invoices by good.
    thread_local! {
        static PAID: std::cell::Cell<Option<[[u64; 3]; 5]>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn record_paid(goods: &[Good], purchases: &Purchases) {
        let Some(mut paid) = PAID.get() else { return };
        for (good, quantities) in goods.iter().zip(&purchases.by_class) {
            for (row, q) in paid.iter_mut().zip(quantities) {
                row[good.tier as usize] += q;
            }
        }
        PAID.set(Some(paid));
    }

    #[test]
    fn thirty_days_of_paid_household_orders() {
        use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY, formal_macro::StopReason};

        let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        let mut stops = 0;
        let mut no_demand = 0;
        let mut paid = [[0u64; 3]; 5];
        for day in 1..=30 {
            PAID.set(Some([[0; 3]; 5]));
            world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            assert_eq!(world.clock().current_day(), day);
            let (cash, authorized) = world.ledger().cash_conservation();
            assert_eq!(cash - authorized, 0, "day {day}");
            let daily = PAID.take().unwrap();
            assert_eq!(daily.iter().flatten().sum::<u64>(), world.macro_economy().settled_trade_milli().0 as u64);
            for c in 0..5 {
                for t in 0..3 { paid[c][t] += daily[c][t]; }
            }
            let stopped = world.stopped_plant_attributions();
            stops += stopped.len();
            no_demand += stopped.values().filter(|s| s.reason == StopReason::NoFundedDemand).count();
        }
        let totals = std::array::from_fn::<_, 3, _>(|t| paid.iter().map(|row| row[t]).sum::<u64>());
        let total = totals.iter().sum::<u64>();
        let (cash, authorized) = world.ledger().cash_conservation();
        let share_bp = totals.map(|q| mul_div(q, BP, total));
        println!("paid_milli={total} tiers={totals:?} share_bp={share_bp:?} by_class={paid:?} \
                  stopped={stops} no_funded_demand={no_demand} cash_delta={}", cash - authorized);
        for c in 1..=3 {
            let class = &parameters().profiles[c].class;
            assert!(paid[c][1] > 0 && paid[c][2] > 0, "{class}: {:?}", paid[c]);
        }
    }
}
