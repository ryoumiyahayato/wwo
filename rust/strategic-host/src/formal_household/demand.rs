//! Household demand in catalogue milli-units, centimes and basis points.
//! Parameters are scenario assumptions, not measured 1900 elasticities.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

pub const BP: u64 = 10_000;
pub const SAVINGS_DAYS: u64 = 30;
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
    (u128::from(quantity_milli) * u128::from(price)).div_ceil(1000).min(u128::from(u64::MAX)) as u64
}
/// Income is already included in cash. Savings are drawn gradually, never twice.
/// Basic needs do not grow with wealth; the other layers use real purchasing power.
pub fn scale_bp(profile: &Profile, tier: Tier, cash: u64, income: u64, basic_cost: u64,
                price: u64, reference_price: u64) -> u64 {
    if tier == Tier::Survival { return BP; }
    if basic_cost == 0 || cash == 0 || price == 0 || reference_price == 0 { return 0; }
    let savings = cash.saturating_sub(income);
    let daily = income.saturating_add(savings / SAVINGS_DAYS).min(cash);
    let means = mul_div(daily.saturating_sub(basic_cost), BP, basic_cost);
    let scale = match tier {
        Tier::Survival => BP,
        Tier::Ordinary => mul_div(mul_div(means, 4 * BP, BP.saturating_add(means)), profile.preference_bp, BP),
        Tier::Affluent => {
            if savings < basic_cost.saturating_mul(profile.reserve_days) { return 0; }
            mul_div(means.saturating_sub(profile.affluent_threshold_bp), profile.preference_bp, BP).min(16 * BP)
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
}
fn allocate_stock(stock: u64, requested: [u64; 5]) -> [u64; 5] {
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
/// One stock, five purses. Every purchase is funded; scarce goods are allocated
/// proportionately, with whole milli-unit remainders assigned by largest remainder.
pub fn settle(goods: &[Good], baskets: &[Vec<u64>; 5], stock: &mut [u64], accounts: &mut [Account; 5]) -> Purchases {
    assert_eq!(goods.len(), stock.len());
    assert!(baskets.iter().all(|b| b.len() == goods.len()));
    let mut result = Purchases { demand: vec![0; goods.len()], bought: vec![0; goods.len()], by_class: vec![[0; 5]; goods.len()] };
    let initial = *accounts;
    let basic: [u64; 5] = std::array::from_fn(|c| goods.iter().zip(&baskets[c])
        .filter(|(g, _)| g.tier == Tier::Survival)
        .fold(0u64, |sum, (g, &q)| sum.saturating_add(expense(q, g.price))));
    let mut discretionary_spent = [0u64; 5];
    for stage in 0..4 {
        let discretionary = stage >= 2;
        let mut orders = vec![[0u64; 5]; goods.len()];
        for (i, g) in goods.iter().enumerate() {
            let priority = match g.tier { Tier::Survival => usize::from(!g.staple), Tier::Ordinary => 2, Tier::Affluent => 3 };
            if priority != stage || g.price == 0 { continue; }
            for c in 0..5 {
                let factor = scale_bp(&parameters().profiles[c], g.tier, initial[c].cash, initial[c].income,
                                      basic[c], g.price, g.reference_price);
                orders[i][c] = mul_div(baskets[c][i], factor, BP);
            }
            if !discretionary { result.demand[i] = orders[i].iter().copied().fold(0, u64::saturating_add); }
        }
        // Missing necessities must not reserve cash. Cap each buyer's offer at
        // physical stock, but do not allot that stock until the orders are funded.
        let mut offered = orders.clone();
        if !discretionary {
            for (i, row) in offered.iter_mut().enumerate() {
                for q in row { *q = (*q).min(stock[i]); }
            }
        }
        let costs: [u64; 5] = std::array::from_fn(|c| goods.iter().enumerate()
            .fold(0u64, |sum, (i, g)| sum.saturating_add(expense(offered[i][c], g.price))));
        // Wave 7-B: reserve the full survival basket before discretionary
        // spending, even when some necessities are physically unavailable.
        // A blanket "every basic good bought" gate stranded solvent households'
        // cash when coal/clothing were out of stock, suppressing ordinary orders
        // and their wages. Scarcity stays in demand minus bought; four-tier
        // priority, savings draw and the full basic-cost deduction are unchanged.
        let mut remaining: [u64; 5] = std::array::from_fn(|c| {
            // Migration reservations can leave available cash below today's
            // recorded income. Use the same cash cap as scale_bp before reserving basics.
            let daily = initial[c].income.saturating_add(initial[c].cash.saturating_sub(initial[c].income) / SAVINGS_DAYS)
                .min(initial[c].cash);
            if discretionary { accounts[c].cash.min(daily.saturating_sub(basic[c]).saturating_sub(discretionary_spent[c])) }
            else { accounts[c].cash }
        });
        let budgets: [u64; 5] = std::array::from_fn(|c| remaining[c].min(costs[c]));
        // One proportional pass, then one pass to spend money released by
        // scarcity/rounding. Both share a stage budget; neither loops over units.
        for refill in [false, true] {
            for (i, g) in goods.iter().enumerate() {
                let priority = match g.tier { Tier::Survival => usize::from(!g.staple), Tier::Ordinary => 2, Tier::Affluent => 3 };
                if priority != stage || g.price == 0 || refill && stock[i] == 0 { continue; }
                let wanted: [u64; 5] = std::array::from_fn(|c| if refill {
                    orders[i][c] - result.by_class[i][c]
                } else {
                    mul_div(offered[i][c], budgets[c], costs[c].max(1))
                });
                if discretionary && !refill { result.demand[i] = wanted.iter().copied().fold(0, u64::saturating_add); }
                let funded = std::array::from_fn(|c| {
                    let bought = result.by_class[i][c];
                    let paid = expense(bought, g.price);
                    let affordable = mul_div(paid.saturating_add(remaining[c].min(accounts[c].cash)), 1000, g.price);
                    wanted[c].min(affordable.saturating_sub(bought))
                });
                let allocated = allocate_stock(stock[i], funded);
                for (c, q) in allocated.into_iter().enumerate() {
                    let bought = result.by_class[i][c];
                    // Refill the same invoice, rather than charging two rounded-up bills.
                    let paid = expense(bought + q, g.price) - expense(bought, g.price);
                    remaining[c] -= paid;
                    accounts[c].cash -= paid;
                    accounts[c].spending = accounts[c].spending.saturating_add(paid);
                    if discretionary { discretionary_spent[c] = discretionary_spent[c].saturating_add(paid); }
                    result.bought[i] += q;
                    result.by_class[i][c] += q;
                    stock[i] -= q;
                }
                // Unfunded basic needs remain visible; discretionary demand
                // still counts funded orders, including any additional purchases.
                if discretionary { result.demand[i] = result.demand[i].max(result.bought[i]); }
            }
        }
    }
    result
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
    fn unavailable_coal_keeps_its_budget_without_blocking_affordable_soap() {
        let goods = [
            Good { tier: tier("bread").unwrap(), staple: true, price: 100, reference_price: 100 },
            Good { tier: tier("coal").unwrap(), staple: false, price: 100, reference_price: 100 },
            Good { tier: tier("soap").unwrap(), staple: false, price: 100, reference_price: 100 },
        ];
        let baskets = std::array::from_fn(|c| if c == 0 { vec![1000; 3] } else { vec![0; 3] });
        // Income is already part of cash. Bread and coal each cost 100;
        // the daily discretionary budget is therefore at most 500 - 200.
        let mut accounts = [Account::default(); 5];
        accounts[0] = Account { cash: 500, income: 500, spending: 0 };
        let mut stock = [1000, 0, 10000];
        let before = stock;

        let result = settle(&goods, &baskets, &mut stock, &mut accounts);

        assert_eq!(result.demand[..2], [1000, 1000]);
        assert_eq!(result.bought[..2], [1000, 0]);
        assert_eq!(result.demand[1] - result.bought[1], 1000,
                   "unavailable heating remains a recorded unmet necessity");
        assert!(result.bought[2] > 0, "the funded remainder may buy ordinary soap");
        assert!(expense(result.bought[2], goods[2].price) <= 300);
        assert!(accounts[0].cash >= 100, "retain the full missing-coal budget");
        assert_eq!(accounts[0].spending, 100 + expense(result.bought[2], goods[2].price));
        assert_eq!(accounts[0].cash + accounts[0].spending, 500);
        for i in 0..3 {
            assert_eq!(before[i] - stock[i], result.bought[i]);
            assert_eq!(result.by_class[i].iter().sum::<u64>(), result.bought[i]);
        }
    }
    #[test]
    fn cash_below_the_full_basic_budget_still_buys_food_before_ordinary_goods() {
        let goods = [
            Good { tier: tier("bread").unwrap(), staple: true, price: 100, reference_price: 100 },
            Good { tier: tier("coal").unwrap(), staple: false, price: 100, reference_price: 100 },
            Good { tier: tier("soap").unwrap(), staple: false, price: 100, reference_price: 100 },
        ];
        let baskets = std::array::from_fn(|c| if c == 0 { vec![1000; 3] } else { vec![0; 3] });
        let mut accounts = [Account::default(); 5];
        accounts[0] = Account { cash: 150, income: 150, spending: 0 };
        let mut stock = [1000, 0, 10000];

        let result = settle(&goods, &baskets, &mut stock, &mut accounts);

        assert_eq!(result.demand, [1000, 1000, 0]);
        assert_eq!(result.bought, [1000, 0, 0]);
        assert_eq!(stock, [0, 0, 10000]);
        assert_eq!(accounts[0], Account { cash: 50, income: 150, spending: 100 });
        assert!(accounts[1..].iter().all(|a| *a == Account::default()));
    }
    #[test]
    fn reserved_cash_below_recorded_income_keeps_the_missing_basic_budget() {
        let goods = [
            Good { tier: tier("bread").unwrap(), staple: true, price: 100, reference_price: 100 },
            Good { tier: tier("coal").unwrap(), staple: false, price: 100, reference_price: 100 },
            Good { tier: tier("soap").unwrap(), staple: false, price: 100, reference_price: 100 },
        ];
        let baskets = std::array::from_fn(|c| if c == 0 { vec![1000, 1000, 10000] } else { vec![0; 3] });
        // The caller has already withheld migration cash; recorded income is
        // unchanged. Only the 500 available centimes may fund today's basket.
        let mut accounts = [Account::default(); 5];
        accounts[0] = Account { cash: 500, income: 1000, spending: 0 };
        let mut stock = [1000, 0, 100000];
        let before = stock;

        let result = settle(&goods, &baskets, &mut stock, &mut accounts);

        assert_eq!(result.demand[..2], [1000, 1000]);
        assert_eq!(result.bought[..2], [1000, 0]);
        assert_eq!(expense(result.bought[2], goods[2].price), 300);
        assert_eq!(accounts[0], Account { cash: 100, income: 1000, spending: 400 });
        assert_eq!(accounts[0].cash + accounts[0].spending, 500);
        assert!(accounts[1..].iter().all(|a| *a == Account::default()));
        for i in 0..3 {
            assert_eq!(before[i] - stock[i], result.bought[i]);
            assert_eq!(result.by_class[i].iter().sum::<u64>(), result.bought[i]);
        }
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
    fn scarce_goods_and_cash_are_conserved_with_basic_budgets_reserved() {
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
            for (c, a) in accounts.into_iter().enumerate() {
                assert_eq!(a.cash + a.spending, 10000);
                let paid_basic = expense(result.by_class[0][c], goods[0].price);
                let paid_discretionary: u64 = (1..3)
                    .map(|i| expense(result.by_class[i][c], goods[i].price)).sum();
                assert_eq!(a.spending, paid_basic + paid_discretionary);
                let basic_cost = expense(baskets[c][0], goods[0].price);
                let daily = 1000 + (10000 - 1000) / SAVINGS_DAYS;
                assert!(paid_discretionary <= daily - basic_cost);
                let unbought_basic = baskets[c][0] - result.by_class[0][c];
                assert!(a.cash >= expense(unbought_basic, goods[0].price),
                        "the missing basic goods must retain their purchase budget");
            }
            if available == 0 {
                assert_eq!(result.bought[0], 0);
                assert!(result.bought[1] > 0 && result.bought[2] > 0,
                        "physical scarcity does not erase solvent households' discretionary orders");
            }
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

}
