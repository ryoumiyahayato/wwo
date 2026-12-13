//! Demand composition only. Stock, pending bids, class holds and actual payments
//! still clear together through the existing local household checkout.
//! Quantities, preference weights and price sensitivity are scenario assumptions.
use super::{carryover, energy, essential, Commodity, CommodityState, PRICE_SCALE};
use crate::formal_household::demand::{self, Account, Tier, BP};

// Native account order is fixed. Do not create overlapping occupational wallets.
// Self-employed includes small farms and urban shops. The urban fraction weights
// their mixed basket; unidentified residents keep a conservative separate purse.
// The upper stratum is the existing owner/rentier cohort. A title (including
// government office) or salary alone does not confer an ownership payment.
const MANUAL: usize = 0;
const SELF_EMPLOYED: usize = 1;
const SALARIED: usize = 2;
pub(super) const OWNERS: usize = 3;

fn luxury(id: &str) -> bool {
    matches!(
        id,
        "fine_clothing"
            | "silk_goods"
            | "perfume_cosmetics"
            | "jewelry_watches"
            | "porcelain_fine_glass"
            | "fine_wine_spirits"
            | "cigars"
    )
}

fn preference(id: &str, class: usize, urban: f64) -> f64 {
    if luxury(id) {
        return if class == OWNERS { 1. } else { 0. };
    }
    match id {
        "tea" | "coffee" | "sugar" | "soap" | "paper" | "leather_goods" | "glass" => match class {
            MANUAL => 0.25,
            SELF_EMPLOYED => 0.45 + urban * 0.8,
            SALARIED => 1.40,
            OWNERS => 1.,
            _ => 0.50,
        },
        _ => 1.,
    }
}

pub(super) fn tier(id: &str, ordinary_units: f64) -> Tier {
    match id {
        // Butter can replace cooking oil even on a survival-only budget.
        "butter" => Tier::Survival,
        "glass" | "lumber" | "cement" | "steel" => Tier::Ordinary,
        // A fuel shortage can have already assigned wood to heating.
        "timber" if ordinary_units == 0. => Tier::Ordinary,
        _ => demand::tier(id).unwrap_or(Tier::Affluent),
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct Housing {
    pub people: f64,
    pub urban_share: f64,
}

impl Housing {
    fn daily(self, good: &Commodity) -> f64 {
        // Annual replacement kg per resident (rural, urban), not new dwellings.
        // City blocks use proportionally more masonry, sawn boards and glazing.
        let (rural, urban) = match good.commodity_id.as_str() {
            "timber" => (5., 3.),
            "lumber" => (2., 4.),
            "cement" => (0.5, 5.),
            "glass" => (0.08, 0.40),
            "steel" => (0.05, 0.90),
            _ => return 0.,
        };
        if good.unit_mass_kg == 0 {
            return 0.;
        }
        let kg = rural + (urban - rural) * self.urban_share;
        self.people * kg / (365. * f64::from(good.unit_mass_kg))
    }
}

struct Offer {
    index: usize,
    fat: bool,
    kcal: f64,
    price: f64,
}

pub(super) struct Substitutes(Vec<Offer>);

impl Substitutes {
    pub(super) fn new(goods: &[Commodity], rows: &[CommodityState]) -> Self {
        let mut offers: Vec<_> = goods
            .iter()
            .enumerate()
            .filter_map(|(i, g)| {
                let id = g.commodity_id.as_str();
                let fat = match id {
                    "butter" | "vegetable_oil" => true,
                    "wheat" | "potatoes" | "maize" | "rice" | "rye" | "bread" | "flour" => false,
                    _ => return None,
                };
                let kcal = energy(id) * f64::from(g.unit_mass_kg);
                let quote = rows[i].unit_price();
                if kcal <= 0. || quote <= 0. {
                    return None;
                }
                Some(Offer {
                    index: i,
                    fat,
                    kcal,
                    price: quote / kcal,
                })
            })
            .collect();
        offers.sort_by(|a, b| a.price.total_cmp(&b.price));
        Self(offers)
    }

    // Keep the original demand when all substitutes are missing. Missing food
    // cannot be converted into fictitious stock or traded across food groups.
    pub(super) fn shortages(&self, needs: &mut [f64], stock: &[f64]) {
        for from in self.0.iter().rev() {
            let mut gap = (needs[from.index] - stock[from.index]).max(0.) * from.kcal;
            for to in &self.0 {
                if gap <= 0. {
                    break;
                }
                if from.fat != to.fat || from.index == to.index {
                    continue;
                }
                let moved = gap.min((stock[to.index] - needs[to.index]).max(0.) * to.kcal);
                needs[from.index] = (needs[from.index] - moved / from.kcal).max(0.);
                needs[to.index] += moved / to.kcal;
                gap -= moved;
            }
        }
    }

    // Shift a fraction even before the purse is exhausted. If essentials exceed
    // cash, use the cheaper shelf up to the shortfall. Compare exact local
    // quotes per calorie, not prices per tonne; preserve one energy budget.
    fn reprice(
        &self,
        needs: &mut [f64],
        rows: &[CommodityState],
        share: f64,
        sensitivity: f64,
        mut shortfall: f64,
    ) {
        for from in self.0.iter().rev() {
            let preferred = needs[from.index] * from.kcal;
            let mut moved = 0.;
            for to in &self.0 {
                if to.price >= from.price || preferred <= moved {
                    break;
                }
                if from.fat != to.fat {
                    continue;
                }
                let saving = from.price - to.price;
                let response = preferred * (sensitivity * saving / from.price).min(1.);
                let spare = (rows[to.index].inventory * share - needs[to.index]).max(0.);
                let kcal = (response - moved)
                    .max(shortfall / saving)
                    .max(0.)
                    .min(preferred - moved)
                    .min(spare * to.kcal);
                needs[from.index] = (needs[from.index] - kcal / from.kcal).max(0.);
                needs[to.index] += kcal / to.kcal;
                moved += kcal;
                shortfall -= kcal * saving;
            }
        }
    }
}

pub(super) struct Basket {
    quantities: [Vec<f64>; 5],
    repairs: Vec<f64>,
    shares: [f64; 5],
    luxury_bp: u64,
    property_remaining: u64,
}

impl Basket {
    pub(super) fn quote(
        goods: &[Commodity],
        rows: &[CommodityState],
        needs: &[f64],
        shares: [f64; 5],
        wallets: &[Account; 5],
        housing: Housing,
        property_paid: u64,
    ) -> Self {
        let prices = Substitutes::new(goods, rows);
        let quantities = std::array::from_fn(|c| {
            let mut q: Vec<_> = goods
                .iter()
                .zip(needs)
                .map(|(g, units)| {
                    units * shares[c] * preference(&g.commodity_id, c, housing.urban_share)
                })
                .collect();
            let essentials: f64 = goods
                .iter()
                .zip(rows)
                .zip(&q)
                .filter(|((g, _), _)| essential(&g.commodity_id))
                .map(|((_, r), units)| r.unit_price() * units)
                .sum();
            let sensitivity = [1.0, 0.9, 0.55, 0.25, 0.85][c];
            prices.reprice(
                &mut q,
                rows,
                shares[c],
                sensitivity,
                essentials - wallets[c].cash as f64,
            );
            q
        });
        // Received dividends, lease rent and interest are a ceiling inside the
        // owner's available balance, not extra cash. Never use accrued profits,
        // loan principal, opening endowments or a generic producer transfer.
        let property_remaining = property_paid.min(wallets[OWNERS].cash);
        let cost: f64 = goods
            .iter()
            .zip(rows)
            .zip(&quantities[OWNERS])
            .filter(|((g, _), _)| luxury(&g.commodity_id))
            .map(|((_, r), q)| r.unit_price() * q)
            .sum();
        let luxury_bp = if cost > 0. {
            ((property_remaining as f64 * BP as f64 / cost) as u64).min(16 * BP)
        } else {
            0
        };
        Self {
            quantities,
            repairs: goods.iter().map(|g| housing.daily(g)).collect(),
            shares,
            luxury_bp,
            property_remaining,
        }
    }

    pub(super) fn order(
        &mut self,
        i: usize,
        c: usize,
        good: &Commodity,
        price_ticks: u64,
        carry: &mut u32,
        factor: u64,
    ) -> u64 {
        let units = self.quantities[c][i];
        if luxury(&good.commodity_id) {
            if c != OWNERS || self.property_remaining == 0 {
                return 0;
            }
            let requested = carryover::order(carry, units, self.luxury_bp);
            // Quantisation and old fractions can round several invoices up.
            // Cap even unfilled orders across ALL luxury lines by the same pot.
            let denominator = 1000 * PRICE_SCALE as u64;
            let affordable = |cash| demand::mul_div(cash, denominator, price_ticks);
            let mut quoted = requested.min(affordable(self.property_remaining));
            // A partial delivery and a later fill are separately rounded. At most
            // one extra centime is needed unless the price is integral per milli.
            let splits = |q| q > 1 && price_ticks % denominator != 0;
            if splits(quoted) {
                quoted = quoted.min(affordable(self.property_remaining - 1).max(1));
            }
            self.property_remaining -=
                demand::precise_expense(quoted, price_ticks) + u64::from(splits(quoted));
            return quoted;
        }
        let repair = self.repairs[i] * self.shares[c];
        if repair > 0. {
            // One stock row, one residue and one rounded invoice even for goods
            // also bought for heating or domestic use. Wear itself is not scaled
            // by a luxury preference; actual fill is still constrained by cash.
            return carryover::order(carry, units * factor as f64 / BP as f64 + repair, BP);
        }
        carryover::order(carry, units, factor)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{migration_cash_tests::household_fixture, Checkout, LocalMarket};
    use super::*;
    use crate::{
        formal_bootstrap::{InitialWorld, WorldBootstrap},
        formal_clock::MINUTES_PER_DAY as DAY,
        formal_ledger::Ledger,
    };
    use std::collections::BTreeMap;

    const MATERIALS: [&str; 5] = ["timber", "lumber", "cement", "glass", "steel"];
    const LUXURIES: [&str; 7] = [
        "silk_goods",
        "porcelain_fine_glass",
        "cigars",
        "fine_clothing",
        "perfume_cosmetics",
        "fine_wine_spirits",
        "jewelry_watches",
    ];

    fn catalog(ids: &[&str]) -> (Vec<Commodity>, Vec<CommodityState>) {
        #[derive(serde::Deserialize)]
        struct Catalog {
            commodities: Vec<Commodity>,
        }
        let mut all: Catalog = serde_json::from_slice(include_bytes!(
            "../../../../../data/alpha/commodity_market_1900.json"
        ))
        .unwrap();
        let goods: Vec<_> = ids
            .iter()
            .map(|&id| {
                let i = all
                    .commodities
                    .iter()
                    .position(|g| g.commodity_id == id)
                    .unwrap();
                all.commodities.swap_remove(i)
            })
            .collect();
        let shelf = goods
            .iter()
            .map(|g| CommodityState {
                inventory: 50.,
                price_centimes: g.base_price_centimes,
                ..Default::default()
            })
            .collect();
        (goods, shelf)
    }

    fn ledger(cash: [i64; 5], firm: i64) -> Ledger {
        let mut ledger = Ledger::initialize_people([]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", firm).unwrap();
        ledger.open_household_accounts("town", cash).unwrap();
        ledger
    }

    fn checkout(
        market: &mut LocalMarket,
        ledger: &mut Ledger,
        goods: &[Commodity],
        stock: &mut [CommodityState],
        needs: &[f64],
        class: usize,
        housing: Housing,
        day: i64,
    ) -> std::io::Result<(Vec<f64>, Vec<f64>, f64)> {
        let mut shares = [0.; 5];
        shares[class] = 1.;
        market.settle_class_purchases(
            goods,
            stock,
            needs,
            shares,
            [0.; 5],
            0.,
            0.,
            Some(Checkout {
                ledger,
                center: "town",
                market: "market",
                minute: day * DAY,
                housing,
            }),
        )
    }

    #[test]
    fn classes_keep_one_basic_basket_and_differentiate_improvements_and_luxuries() {
        let mut ids = vec![
            "clothing",
            "tea",
            "coffee",
            "sugar",
            "soap",
            "paper",
            "leather_goods",
            "glass",
        ];
        ids.extend(LUXURIES);
        let (goods, rows) = catalog(&ids);
        let wallets = [Account {
            cash: 10000,
            income: 5000,
            spending: 0,
        }; 5];
        let basket = Basket::quote(
            &goods,
            &rows,
            &vec![1.; ids.len()],
            [0.2; 5],
            &wallets,
            Housing {
                people: 0.,
                urban_share: 1.,
            },
            1000,
        );
        let q = &basket.quantities;
        assert_eq!(q.iter().map(|b| b[0]).sum::<f64>(), 1.);
        for i in 1..8 {
            assert!(q[SALARIED][i] > q[MANUAL][i] && q[SELF_EMPLOYED][i] > q[MANUAL][i]);
            assert_eq!(tier(ids[i], 1.), Tier::Ordinary);
        }
        for i in 8..ids.len() {
            assert!(q[OWNERS][i] > 0.);
            assert!([MANUAL, SELF_EMPLOYED, SALARIED, 4]
                .iter()
                .all(|&c| q[c][i] == 0.));
        }
    }

    #[test]
    fn staple_and_fat_switch_on_live_prices_without_adding_calories() {
        let (goods, mut rows) = catalog(&[
            "wheat",
            "potatoes",
            "maize",
            "rice",
            "butter",
            "vegetable_oil",
        ]);
        let wallets = [Account {
            cash: 50000,
            ..Default::default()
        }; 5];
        let needs = [0.25; 6];
        let kcal = |q: &[f64], group: std::ops::Range<usize>| {
            group
                .map(|i| q[i] * energy(&goods[i].commodity_id) * f64::from(goods[i].unit_mass_kg))
                .sum::<f64>()
        };
        for cheap in 0..6 {
            for (i, row) in rows.iter_mut().enumerate() {
                row.set_price(if i == cheap { 10.25 } else { 999.75 });
            }
            let basket = Basket::quote(
                &goods,
                &rows,
                &needs,
                [1., 0., 0., 0., 0.],
                &wallets,
                Housing::default(),
                0,
            );
            let q = &basket.quantities[MANUAL];
            assert!(q[cheap] > needs[cheap], "{}", goods[cheap].commodity_id);
            for group in [0..4, 4..6] {
                assert!((kcal(q, group.clone()) - kcal(&needs, group)).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn shortage_only_replaces_available_same_group_energy() {
        let (goods, rows) = catalog(&["rice", "maize", "vegetable_oil", "butter"]);
        let mut q = [1., 0., 1., 0.];
        Substitutes::new(&goods, &rows).shortages(&mut q, &[0., 0.25, 0., 0.]);
        assert!((q[0] + 0.25 * 3640. / 3560. - 1.).abs() < 1e-12);
        assert_eq!(&q[1..], &[0.25, 1., 0.]);
    }

    #[test]
    fn luxury_bills_and_pending_bids_cannot_exceed_real_property_receipts() {
        let (goods, mut stock) = catalog(&LUXURIES);
        let (mut node, _) = household_fixture();
        let mut ledger = ledger([0, 0, 0, 100000, 0], 5000);
        let who = "account:cohort:producers:town:3";
        let buy =
            |node: &mut LocalMarket, ledger: &mut Ledger, stock: &mut [CommodityState], day| {
                checkout(
                    node,
                    ledger,
                    &goods,
                    stock,
                    &[0.01; 7],
                    OWNERS,
                    Housing::default(),
                    day,
                )
                .unwrap()
            };
        ledger
            .transfer("salary", "account:mill", who, 400, DAY, "wage", "mill")
            .unwrap();
        ledger
            .transfer(
                "principal",
                "account:mill",
                who,
                300,
                DAY,
                "bond_principal",
                "bond",
            )
            .unwrap();
        assert_eq!(buy(&mut node, &mut ledger, &mut stock, 1).2, 0.);
        assert!(node.funded_household.is_empty());
        for (kind, amount) in [
            ("lease_rent", 250),
            ("bond_interest", 150),
            ("private_loan_interest", 100),
        ] {
            ledger
                .transfer(
                    kind,
                    "account:mill",
                    who,
                    amount,
                    DAY + 60,
                    kind,
                    "contract",
                )
                .unwrap();
        }
        ledger
            .pay_private_income("account:mill", "town", "mill", 2 * DAY, 500, "dividend")
            .unwrap();
        assert_eq!(
            ledger.household_wallets("town", 2 * DAY).unwrap()[OWNERS].property_income,
            1000
        );
        stock[0].inventory = 0.001;
        let before = ledger
            .default_account("cohort:producers:town:3")
            .unwrap()
            .cash;
        let (_, filled, cost) = buy(&mut node, &mut ledger, &mut stock, 2);
        assert_eq!(filled[0], 0.001);
        assert!(filled[1..].iter().all(|&q| q > 0.));
        let [paid, pending] = node.funded_household_orders(LUXURIES[0]);
        assert_eq!(paid, 0.001);
        let pending_bill = demand::precise_expense(
            (pending * 1000.).round() as u64,
            stock[0].price_ticks() as u64,
        );
        assert!(pending_bill > 0 && cost as u64 + pending_bill <= 1000);
        assert_eq!(
            before
                - ledger
                    .default_account("cohort:producers:town:3")
                    .unwrap()
                    .cash,
            cost as i64
        );
        assert_eq!(buy(&mut node, &mut ledger, &mut stock, 3).2, 0.);
        assert!(node.funded_household.is_empty());
        assert_eq!(ledger.cash_conservation(), (105000, 105000));
    }

    #[test]
    fn housing_is_a_single_exact_stock_and_cash_transfer_not_an_endowment() {
        let (goods, mut stock) = catalog(&MATERIALS);
        stock[0].set_price(95.25);
        let (mut node, _) = household_fixture();
        let mut ledger = ledger([30000, 0, 0, 0, 0], 0);
        let vouchers = ledger.monetary_vouchers().len();
        let housing = Housing {
            people: 365000.,
            urban_share: 1.,
        };
        let rural = Housing {
            urban_share: 0.,
            ..housing
        };
        assert!(rural.daily(&goods[0]) > housing.daily(&goods[0]));
        assert!(rural.daily(&goods[2]) < housing.daily(&goods[2]));
        let buy = |node: &mut LocalMarket, ledger: &mut Ledger, stock: &mut [CommodityState]| {
            checkout(node, ledger, &goods, stock, &[0.; 5], MANUAL, housing, 1)
        };
        let (_, fills, cost) = buy(&mut node, &mut ledger, &mut stock).unwrap();
        assert_eq!(fills, [3., 4., 5., 0.4, 0.9]);
        for (i, q) in fills.iter().enumerate() {
            assert_eq!(stock[i].inventory, 50. - q);
            assert_eq!(node.funded_household_orders(MATERIALS[i]), [*q, 0.]);
        }
        assert_eq!(cost, 2234.);
        assert_eq!(
            ledger
                .default_account("cohort:producers:town:0")
                .unwrap()
                .cash,
            30000 - 2234
        );
        let seller = "account:market_receipts:market";
        assert!(ledger.has_payment(
            &format!("household-retail:town:{DAY}:0"),
            "account:cohort:producers:town:0",
            seller,
            2234,
            "purchase",
            "town"
        ));
        assert!(ledger.has_payment(
            &format!("producer-receipts:retail:town:{DAY}"),
            seller,
            "account:scenario_livelihood_r1",
            2234,
            "producer_receipts",
            "town"
        ));
        assert_eq!(ledger.market_cash("market"), 0);
        assert_eq!(
            ledger
                .default_account("scenario:livelihood_r1")
                .unwrap()
                .cash,
            2234
        );
        assert_eq!(ledger.monetary_vouchers().len(), vouchers);
        assert_eq!(ledger.cash_conservation(), (30000, 30000));
        let saved = ledger.snapshot();
        let before = stock.clone();
        assert!(buy(&mut node, &mut ledger, &mut stock).is_err());
        assert_eq!(ledger.snapshot(), saved);
        assert_eq!(stock, before);
    }

    #[test]
    fn held_housing_cash_cannot_bid_or_consume() {
        let (goods, mut stock) = catalog(&MATERIALS);
        let before = stock.clone();
        let (mut node, _) = household_fixture();
        let mut ledger = ledger([0, 0, 5000, 0, 0], 0);
        ledger
            .reserve("travel", "account:cohort:producers:town:2", 5000)
            .unwrap();
        let housing = Housing {
            people: 365000.,
            urban_share: 0.5,
        };
        let (_, q, cost) = checkout(
            &mut node,
            &mut ledger,
            &goods,
            &mut stock,
            &[0.; 5],
            SALARIED,
            housing,
            1,
        )
        .unwrap();
        assert_eq!((q, cost), (vec![0.; 5], 0.));
        assert_eq!(stock, before);
        assert!(node.funded_household.is_empty());
        assert_eq!(ledger.cash_conservation(), (5000, 5000));
    }

    #[test]
    fn native_world_restores_remainders_and_replays_the_next_daily_checkout() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let advance = |w: &mut InitialWorld| {
            w.advance_migrated_domains(DAY, &BTreeMap::new()).unwrap();
            let (cash, authorized) = w.ledger().cash_conservation();
            assert_eq!(cash - authorized, 0);
        };
        advance(&mut world);
        for unit in ["united_states_1900", "german_empire", "empire_of_japan"] {
            let markets = &world.macro_economy().local;
            assert!(
                markets
                    .values()
                    .filter(|n| n.unit == unit)
                    .any(|n| ["cement", "lumber", "steel"]
                        .iter()
                        .any(|id| n.funded_household_orders(id)[0] > 0.)),
                "{unit} missing paid maintenance"
            );
            assert!(
                markets
                    .values()
                    .filter(|n| n.unit == unit)
                    .any(|n| n.household_remainders.contains_key("cement")),
                "{unit} missing fractional wear"
            );
        }
        let saved = serde_json::to_vec(&world.snapshot()).unwrap();
        advance(&mut world);
        let expected = serde_json::to_vec(&world.snapshot()).unwrap();
        drop(world);
        let mut restored = bootstrap
            .restore_native(serde_json::from_slice(&saved).unwrap())
            .unwrap();
        assert!(serde_json::to_vec(&restored.snapshot()).unwrap() == saved);
        advance(&mut restored);
        assert!(serde_json::to_vec(&restored.snapshot()).unwrap() == expected);
    }
}
