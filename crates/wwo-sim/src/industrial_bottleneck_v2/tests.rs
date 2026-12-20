use super::*;
use serde_json::{json, Value};
use Process::*;

const MINE: Owner = 1;
const OVEN: Owner = 2;
const FURNACE: Owner = 3;
const MILL: Owner = 4;
const SHOP: Owner = 5;
const OTHER: Owner = 6;
const MERCHANT: Owner = 7;
fn start() -> State {
    let mut a: BTreeMap<Owner, Account> = (1..=7)
        .map(|id| {
            (
                id,
                Account {
                    cash: BTreeMap::from([(1, 20_000_000), (2, 12_000_000)]),
                    ..Default::default()
                },
            )
        })
        .collect();
    let mine = a.get_mut(&MINE).unwrap();
    mine.coal_in_ground = 2_250_000;
    mine.coking_seam = true;
    a.get_mut(&MERCHANT).unwrap().stock = BTreeMap::from([
        (IronOre, 1_080_000),
        (Limestone, 270_000),
        (Copper, 27_000),
        (NaturalRubber, 4_500),
        (Coal, 45_000),
    ]);
    State::new(a)
}
fn work(id: Owner, p: Process, max: u64, min: u64) -> Action {
    Action::Work(Run {
        plant: id,
        process: p,
        capacity_lots: max,
        minimum_lots: min,
    })
}
fn bid(buyer: Owner, target: u64, price: u64) -> Demand {
    Demand {
        buyer,
        target,
        bid: price,
        safety: 0,
        safety_bid: price,
        requires_coking_grade: false,
    }
}
fn offer(
    seller: Owner,
    good: Good,
    available: u64,
    lot: u64,
    ask: u64,
    cc: Currency,
    grade: bool,
    demand: Vec<Demand>,
) -> Action {
    Action::Clear(Offer {
        seller,
        good,
        available,
        lot,
        ask,
        currency: cc,
        coking_grade: grade,
        demand,
    })
}
fn scenario(day: u32, tight: bool, volatile: bool, priority: bool, smooth: bool) -> Vec<Action> {
    let mut v = vec![];
    if !tight || day % 2 == 1 {
        v.push(work(MINE, CoalMine, 1, 1));
    }
    let coke = Run::shift(OVEN, CokeOven, 1, false).unwrap();
    let furnace = Run::shift(FURNACE, BlastFurnace, 1, false).unwrap();
    let steel = Run::shift(MILL, Steelworks, 1, false).unwrap();
    let machine = Run::shift(SHOP, MachineWorks, 1, smooth).unwrap();
    let fuel = coke
        .input_bid(
            Coal,
            if priority { 2 } else { 1 },
            if priority { 2 } else { 0 },
            8,
            if priority { 12 } else { 8 },
        )
        .unwrap();
    // Non-metallurgical customer takes delivery into its finite balance sheet.
    let outside = bid(OTHER, u64::from(day) * 9_000, 10);
    v.extend([
        offer(MINE, Coal, u64::MAX, 100, 8, 1, true, vec![outside, fuel]),
        Action::Work(coke),
        offer(
            OVEN,
            Coke,
            u64::MAX,
            100,
            14,
            1,
            false,
            vec![
                furnace.input_bid(Coke, 1, 1, 17, 17).unwrap(),
                steel.input_bid(Coke, 1, 0, 16, 16).unwrap(),
            ],
        ),
        offer(
            MERCHANT,
            IronOre,
            12000,
            100,
            11,
            1,
            false,
            vec![bid(FURNACE, 12000, 11)],
        ),
        offer(
            MERCHANT,
            Limestone,
            3000,
            100,
            3,
            1,
            false,
            vec![bid(FURNACE, 2000, 3), bid(MILL, 1000, 3)],
        ),
        work(FURNACE, BlastFurnace, 1, 1),
        offer(
            FURNACE,
            PigIron,
            8000,
            100,
            27,
            1,
            false,
            vec![bid(MILL, 8000, 27)],
        ),
        work(MILL, Steelworks, 1, 1),
        offer(
            MILL,
            Steel,
            if volatile {
                [1600, 2300, 4600][(day as usize - 1) % 3]
            } else {
                3000
            },
            100,
            57,
            2,
            false,
            vec![machine
                .input_bid(Steel, if smooth { 2 } else { 1 }, 0, 57, 57)
                .unwrap()],
        ),
        offer(
            MERCHANT,
            Copper,
            300,
            5,
            5,
            2,
            false,
            vec![bid(SHOP, 300, 5)],
        ),
        offer(
            MERCHANT,
            NaturalRubber,
            50,
            5,
            8,
            2,
            false,
            vec![bid(SHOP, 50, 8)],
        ),
        offer(
            MERCHANT,
            Coal,
            500,
            50,
            4,
            1,
            false,
            vec![bid(SHOP, 500, 4)],
        ),
        Action::Work(machine),
    ]);
    v
}
const GOODS: [Good; 9] = [
    Coal,
    Coke,
    IronOre,
    Limestone,
    PigIron,
    Steel,
    Copper,
    NaturalRubber,
    Machinery,
];
fn inventory(s: &State, g: Good) -> u128 {
    s.accounts
        .values()
        .map(|a| u128::from(get(&a.stock, &g)))
        .sum()
}
fn conserved(open: &State, s: &State) {
    for c in [1, 2] {
        let cash = |s: &State| {
            s.accounts
                .values()
                .map(|a| u128::from(get(&a.cash, &c)))
                .sum::<u128>()
        };
        assert_eq!(cash(s), cash(open));
    }
    for g in GOODS {
        assert_eq!(
            inventory(s, g) + u128::from(get(&s.flows.used, &g)),
            inventory(open, g) + u128::from(get(&s.flows.made, &g)),
            "{g:?}"
        );
    }
    // One milli-tonne is 1 kg; one milli machine unit is 3.5 kg. Use grams.
    let mass = |s: &State| {
        GOODS
            .into_iter()
            .map(|g| inventory(s, g) * if g == Machinery { 3500 } else { 1000 })
            .sum::<u128>()
            + s.accounts
                .values()
                .map(|a| u128::from(a.coal_in_ground) * 1000)
                .sum::<u128>()
            + u128::from(s.flows.residue_kg) * 1000
    };
    assert_eq!(mass(s), mass(open));
    for a in s.accounts.values() {
        assert!(a.coking_coal <= get(&a.stock, &Coal));
    }
}
#[derive(Debug, Default, PartialEq, Eq)]
struct Metrics {
    coke_short: u32,
    machine_days: u32,
    machine_milli: u64,
    other_coal: u64,
}
fn ninety(tight: bool, volatile: bool, priority: bool, smooth: bool) -> (Metrics, State) {
    let open = start();
    let mut s = open.clone();
    let mut m = Metrics::default();
    let mut resumed: Option<State> = None;
    for d in 1..=90 {
        let a = scenario(d, tight, volatile, priority, smooth);
        let r = s.step(d, &a).unwrap();
        let accounts = &s.accounts;
        let furnace = &accounts[&FURNACE];
        for e in &r {
            match e {
                Receipt::Production {
                    process: BlastFurnace,
                    lots: 0,
                    ..
                } if get(&furnace.stock, &IronOre) >= 12000
                    && get(&furnace.stock, &Limestone) >= 2000
                    && get(&furnace.stock, &Coke) < 6000 =>
                {
                    m.coke_short += 1
                }
                Receipt::Production {
                    process: MachineWorks,
                    lots: 1..,
                    ..
                } => m.machine_days += 1,
                _ => (),
            }
        }
        conserved(&open, &s);
        if d == 45 {
            resumed = Some(serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap());
        } else if let Some(rc) = &mut resumed {
            assert_eq!(r, rc.step(d, &a).unwrap());
            assert_eq!(
                serde_json::to_vec(&s).unwrap(),
                serde_json::to_vec(rc).unwrap()
            );
        }
    }
    m.machine_milli = get(&s.flows.made, &Machinery);
    m.other_coal = get(&s.accounts[&OTHER].stock, &Coal);
    (m, s)
}
#[test]
fn tight_coal_identical_schedule() {
    let (old, _) = ninety(true, false, false, false);
    let (new, _) = ninety(true, false, true, false);
    eprintln!("tight coal control={old:?} priority={new:?}");
    assert!(new.coke_short + 15 <= old.coke_short);
    assert!(new.other_coal < old.other_coal);
}
#[test]
fn steel_arrival_shocks_identical_schedule() {
    let (old, _) = ninety(false, true, false, false);
    let (new, _) = ninety(false, true, false, true);
    eprintln!("steel shocks control={old:?} buffered={new:?}");
    assert!(new.machine_days >= old.machine_days + 15);
    assert!(new.machine_milli >= old.machine_milli);
}
#[test]
fn combined_shocks_90_days() {
    let (old, _) = ninety(true, true, false, false);
    let (new, _) = ninety(true, true, true, true);
    eprintln!("combined control={old:?} both={new:?}");
    assert!(new.coke_short < old.coke_short);
    assert!(new.machine_days > old.machine_days);
    assert!(new.machine_milli > old.machine_milli);
}
#[test]
fn catalogue_coefficients_and_units() {
    let defs: Value = serde_json::from_str(include_str!(
        "../../../../data/alpha/tech_pm_1900_1925.json"
    ))
    .unwrap();
    let market: Value = serde_json::from_str(include_str!(
        "../../../../data/alpha/commodity_market_1900.json"
    ))
    .unwrap();
    for g in GOODS {
        let id = serde_json::to_value(g).unwrap();
        assert!(super::super::standard_goods::IDS.contains(&id.as_str().unwrap()));
        let row = market["commodities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["commodity_id"] == id)
            .unwrap();
        assert_eq!(
            row["unit_mass_kg"],
            if g == Machinery { 3500 } else { 1000 }
        );
    }
    for (p, id, n) in [
        (CoalMine, "coal_mine", 1),
        (CokeOven, "coke_works", 1),
        (BlastFurnace, "blast_furnace", 1),
        (Steelworks, "steelworks", 1),
        (MachineWorks, "machine_works", 10),
    ] {
        let x = defs["methods"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == id)
            .unwrap();
        let (ins, g, q, res) = p.formula();
        assert_eq!(
            x["inputs_milli"],
            json!(ins
                .iter()
                .map(|&(g, v)| (g, n * v))
                .collect::<BTreeMap<_, _>>())
        );
        assert_eq!(x["outputs_milli"], json!(BTreeMap::from([(g, n * q)])));
        assert_eq!(x["residue_kg"], n * res);
    }
}
#[test]
fn ordinary_coal_cannot_fire_coke_oven() {
    let mut s = start();
    s.accounts.get_mut(&OVEN).unwrap().stock.insert(Coal, 20000);
    assert!(matches!(
        s.step(1, &[work(OVEN, CokeOven, 1, 1)]).unwrap()[0],
        Receipt::Production { lots: 0, .. }
    ));
    let orders = offer(
        MERCHANT,
        Coal,
        10000,
        100,
        5,
        1,
        true,
        vec![bid(OVEN, 20000, 5)],
    );
    assert!(s.step(2, &[orders]).unwrap().is_empty());
}
#[test]
fn smallest_affordable_batch_only() {
    let mut s = start();
    let a = s.accounts.get_mut(&SHOP).unwrap();
    a.stock = BTreeMap::from([
        (Steel, 599),
        (Copper, 200),
        (Coal, 500),
        (NaturalRubber, 50),
    ]);
    s.step(1, &[work(SHOP, MachineWorks, 10, 1)]).unwrap();
    assert_eq!(get(&s.accounts[&SHOP].stock, &Steel), 299);
    assert_eq!(get(&s.accounts[&SHOP].stock, &Machinery), 100);
    s.step(2, &[work(SHOP, MachineWorks, 10, 1)]).unwrap();
    assert_eq!(get(&s.accounts[&SHOP].stock, &Machinery), 100);
}
#[test]
fn mine_can_never_emit_without_deposit() {
    let mut s = start();
    s.accounts.get_mut(&MINE).unwrap().coal_in_ground = 24999;
    s.step(1, &[work(MINE, CoalMine, 1, 1)]).unwrap();
    assert_eq!(inventory(&s, Coal), 45_000);
    assert_eq!(s.accounts[&MINE].coal_in_ground, 24999);
}
#[test]
fn priority_does_not_override_price_grade_or_cash() {
    let mut s = start();
    s.accounts.get_mut(&OVEN).unwrap().cash.insert(1, 17);
    let low = Demand {
        buyer: OVEN,
        target: 20_000,
        safety: 20_000,
        bid: 7,
        safety_bid: 12,
        requires_coking_grade: true,
    };
    let r = s
        .step(
            1,
            &[
                work(MINE, CoalMine, 1, 1),
                offer(
                    MINE,
                    Coal,
                    12000,
                    100,
                    8,
                    1,
                    true,
                    vec![low, bid(OTHER, 11900, 13)],
                ),
            ],
        )
        .unwrap();
    assert_eq!(get(&s.accounts[&OVEN].stock, &Coal), 100);
    assert_eq!(get(&s.accounts[&OTHER].stock, &Coal), 11900);
    assert_eq!(r.len(), 3);
    s.step(2, &[offer(MINE, Coal, 10000, 100, 8, 1, true, vec![low])])
        .unwrap();
    assert_eq!(get(&s.accounts[&OVEN].stock, &Coal), 200);
}
#[test]
fn urgent_ceiling_only_covers_the_shortfall() {
    let mut s = start();
    let low = Demand {
        buyer: OVEN,
        target: 20_000,
        safety: 5_000,
        bid: 7,
        safety_bid: 12,
        requires_coking_grade: true,
    };
    s.step(
        1,
        &[
            work(MINE, CoalMine, 1, 1),
            offer(
                MINE,
                Coal,
                18000,
                100,
                8,
                1,
                true,
                vec![low, bid(OTHER, 20000, 10)],
            ),
        ],
    )
    .unwrap();
    assert_eq!(s.accounts[&OVEN].coking_coal, 5000);
    assert_eq!(s.accounts[&OTHER].coking_coal, 13000);
}
#[test]
fn price_ties_and_input_order_are_deterministic() {
    let mut a = start();
    let mut b = start();
    let offers = |d| offer(MERCHANT, Copper, 300, 100, 10, 2, false, d);
    let (p, q) = (bid(FURNACE, 300, 10), bid(SHOP, 300, 10));
    assert_eq!(
        a.step(1, &[offers(vec![p, q])]),
        b.step(1, &[offers(vec![q, p])])
    );
    assert_eq!(a, b);
}
#[test]
fn missing_requisites_dont_spend_remaining_inputs() {
    let mut s = start();
    s.accounts.get_mut(&SHOP).unwrap().stock =
        BTreeMap::from([(Steel, 3000), (Copper, 300), (Coal, 500)]);
    let before = s.accounts.clone();
    s.step(1, &[work(SHOP, MachineWorks, 10, 1)]).unwrap();
    assert_eq!(s.accounts, before);
}
#[test]
fn duplicate_day_after_reload_is_rejected() {
    let mut s = start();
    s.step(1, &scenario(1, true, true, true, true)).unwrap();
    let bytes = serde_json::to_vec(&s).unwrap();
    let mut r: State = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        r.step(1, &scenario(1, true, true, true, true)),
        Err(Error::Day)
    );
    assert_eq!(serde_json::to_vec(&r).unwrap(), bytes);
}
#[test]
fn duplicate_buyer_or_overflow_leaves_whole_day_unposted() {
    let mut s = start();
    let p = bid(SHOP, 300, 10);
    let old = s.clone();
    assert_eq!(
        s.step(
            1,
            &[
                work(MINE, CoalMine, 1, 1),
                offer(MERCHANT, Copper, 300, 100, 10, 2, false, vec![p, p])
            ]
        ),
        Err(Error::DuplicateBid)
    );
    assert_eq!(s, old);
    s.accounts
        .get_mut(&MERCHANT)
        .unwrap()
        .cash
        .insert(2, u64::MAX);
    let old = s.clone();
    assert_eq!(
        s.step(
            1,
            &[
                work(MINE, CoalMine, 1, 1),
                offer(MERCHANT, Copper, 300, 100, 10, 2, false, vec![p])
            ]
        ),
        Err(Error::Overflow)
    );
    assert_eq!(s, old);
}
