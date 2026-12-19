use super::*;
use serde_json::{json, Value};

const HOME: &str = "pt_lisbon";
const FAR: &str = "cl_valparaiso";

fn order(
    seller: &str,
    buyer: &str,
    good: &str,
    freight: (u64, u64, u64),
    prices: (u64, u64),
) -> Order {
    Order {
        seller: seller.into(),
        buyer: buyer.into(),
        good: good.into(),
        units: freight.0,
        slots_per_unit: freight.1,
        forecast_lost_units: freight.2,
        purchase_price: prices.0,
        delivered_price: prices.1,
    }
}

fn fixture() -> (State, Round) {
    let cash = [
        ("shipowner", 10_000),
        ("works", 0),
        ("purchaser", 60_000),
        ("mine", 0),
        ("importer", 60_000),
        ("harbor_home", 0),
        ("harbor_far", 0),
        ("operating", 0),
    ]
    .into_iter()
    .map(|(name, amount)| (name.into(), amount))
    .collect();
    let stock = BTreeMap::from([
        (
            HOME.into(),
            BTreeMap::from([("works".into(), BTreeMap::from([("steel".into(), 100)]))]),
        ),
        (
            FAR.into(),
            BTreeMap::from([("mine".into(), BTreeMap::from([("nitrates".into(), 100)]))]),
        ),
    ]);
    let ports = [(HOME, "harbor_home", 3, 30), (FAR, "harbor_far", 2, 60)]
        .into_iter()
        .map(|(name, payee, fee_per_slot, handling_minutes)| {
            (
                name.into(),
                Port {
                    operator: payee.into(),
                    fee_per_slot,
                    handling_minutes,
                },
            )
        })
        .collect();
    let vessels = BTreeMap::from([(
        "ship".into(),
        Vessel {
            owner: "shipowner".into(),
            home: HOME.into(),
            slots: 60,
            decikm_per_hour: 260,
            operating_payee: "operating".into(),
            cost_per_sailing_hour: 1,
            turnaround_minutes: 120,
        },
    )]);
    let state = State::new(10, cash, stock, ports, vessels).unwrap();
    let round = Round {
        id: "first-voyage".into(),
        vessel: "ship".into(),
        destination: FAR.into(),
        outbound: vec![order("works", "purchaser", "steel", (10, 3, 1), (100, 100))],
        backhaul: vec![order(
            "mine",
            "importer",
            "nitrates",
            (20, 2, 2),
            (100, 400),
        )],
    };
    (state, round)
}

#[test]
fn negative_outbound_still_sails_if_round_margin_positive() {
    let (mut s, r) = fixture();
    let q = s.quote(&r).unwrap();
    assert!(q.outbound.margin < 0 && q.backhaul.margin > 0 && q.margin > 0);
    assert_eq!(q.margin, q.outbound.margin + q.backhaul.margin);
    assert_eq!(s.book(r).unwrap(), q);
}

#[test]
fn two_losing_legs_are_rejected_atomically() {
    let (mut s, mut r) = fixture();
    r.backhaul[0].delivered_price = 100;
    let before = s.save().unwrap();
    let q = s.quote(&r).unwrap();
    assert!(q.outbound.margin < 0 && q.backhaul.margin < 0);
    assert_eq!(s.book(r), Err(Error::NonPositiveMargin));
    assert_eq!(s.save().unwrap(), before);
}

#[test]
fn no_panama_sea_transit_in_either_direction() {
    fn assert_mechanism_only(value: &serde_json::Value) {
        const FORBIDDEN_KEYS: &[&str] = &[
            "historical_basis", "source", "sources", "citation", "reference",
            "dev_note", "audit_note", "scope_note",
        ];
        const EDITORIAL: &[&str] = &[
            "仅供参考", "模型估计", "待人工复核", "史实原型", "按原始普查",
            "未强行细分", "按当年资料",
        ];
        match value {
            serde_json::Value::Object(fields) => {
                for (key, val) in fields {
                    assert!(!FORBIDDEN_KEYS.contains(&key.as_str()), "{key}");
                    assert_mechanism_only(val);
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(assert_mechanism_only),
            serde_json::Value::String(text) => {
                assert!(!EDITORIAL.iter().any(|word| text.contains(word)), "{text}");
            }
            _ => {}
        }
    }
    let data = serde_json::from_str(super::network::MARITIME).unwrap();
    assert_mechanism_only(&data);
    assert_eq!(
        historic_route("pa_colon", "pa_panama_city"),
        Err(Error::NoRoute)
    );
    assert_eq!(
        historic_route("pa_panama_city", "pa_colon"),
        Err(Error::NoRoute)
    );
}

#[test]
fn atlantic_to_chile_uses_the_shipped_magellan_corridor() {
    let route = historic_route(HOME, FAR).unwrap();
    assert_eq!(route.ports.first().unwrap(), HOME);
    assert_eq!(route.ports.last().unwrap(), FAR);
    assert!(route.ports.iter().any(|p| p == "cl_punta_arenas"));
    assert!(!route.ports.iter().any(|p| p.starts_with("pa_")));
    assert_eq!(historic_route(FAR, HOME).unwrap().decikm, route.decikm);
}

#[test]
fn genuine_suez_connection_exists_for_asian_and_european_ports() {
    let q = historic_route("fr_marseille", "sg_singapore").unwrap();
    assert!(q
        .ports
        .windows(2)
        .any(|p| p[0] == "eg_port_said" && p[1] == "eg_suez"));
    assert!(q.decikm > 100_000);
}

#[test]
fn cargo_for_each_leg_must_fit_independently() {
    let (mut s, mut r) = fixture();
    r.outbound[0].units = 20;
    r.backhaul[0].units = 30;
    assert_eq!(s.quote(&r).unwrap().outbound.slots, 60);
    assert_eq!(s.quote(&r).unwrap().backhaul.slots, 60);
    r.backhaul[0].units = 31;
    assert_eq!(s.book(r.clone()), Err(Error::Capacity));
    r.backhaul[0].units = 30;
    r.outbound[0].units = 21;
    assert_eq!(s.book(r), Err(Error::Capacity));
}

#[test]
fn empty_leg_or_noncanonical_cargo_never_books() {
    let (mut s, mut r) = fixture();
    r.backhaul.clear();
    assert_eq!(s.book(r.clone()), Err(Error::EmptyLeg));
    r.backhaul
        .push(order("mine", "importer", "cotton", (1, 1, 0), (100, 400)));
    assert_eq!(s.book(r.clone()), Err(Error::InvalidCargo));
    r.backhaul[0].good = "freight_service".into();
    assert_eq!(s.book(r.clone()), Err(Error::InvalidCargo));
    r.backhaul[0].good = "electricity_service".into();
    assert_eq!(s.book(r), Err(Error::InvalidCargo));
}

#[test]
fn standard_inputs_are_catalogue_members() {
    let o = Opening::load().unwrap();
    assert_eq!(o.goods.len(), 67);
    for good in [
        "natural_rubber",
        "nitrates",
        "raw_cotton",
        "cotton_cloth",
        "coal",
    ] {
        assert!(o.is_cargo(good));
    }
    assert!(!o.is_cargo("cotton"));
}

#[test]
fn vessel_and_both_buyers_must_independently_back_the_round() {
    for who in ["shipowner", "purchaser", "importer"] {
        let (mut s, r) = fixture();
        *s.cash.get_mut(who).unwrap() = 1;
        s.anchor = s.totals();
        let before = s.save().unwrap();
        assert_eq!(s.book(r), Err(Error::Funds));
        assert_eq!(s.save().unwrap(), before);
    }
}

#[test]
fn unloading_and_sailing_fees_are_paid_to_named_real_ledgers() {
    let (mut s, r) = fixture();
    let before = s.totals();
    let q = s.book(r).unwrap();
    assert_eq!(
        s.cash("harbor_home"),
        Some(q.outbound.load_fee + q.backhaul.unload_fee)
    );
    assert_eq!(
        s.cash("harbor_far"),
        Some(q.backhaul.load_fee + q.outbound.unload_fee)
    );
    assert_eq!(
        s.cash("operating"),
        Some(q.outbound.operating_fee + q.backhaul.operating_fee)
    );
    assert_eq!(s.cash("works"), Some(q.outbound.goods_cost));
    assert_eq!(s.cash("mine"), Some(q.backhaul.goods_cost));
    assert_eq!(s.totals(), before);
}

#[test]
fn joint_orders_cannot_overdraw_a_shared_buyer_or_stock_lot() {
    let (mut s, mut r) = fixture();
    r.backhaul.push(r.backhaul[0].clone());
    let shared = s.quote(&r);
    assert_eq!(shared, Err(Error::Capacity));
    r.backhaul[1].units = 10;
    r.backhaul[1].forecast_lost_units = 0;
    let planned = s.quote(&r).unwrap();
    s.cash
        .insert("importer".into(), planned.backhaul.proceeds - 1);
    s.anchor = s.totals();
    let before = s.save().unwrap();
    assert_eq!(s.book(r.clone()), Err(Error::Funds));
    assert_eq!(s.save().unwrap(), before);
    s.cash.insert("importer".into(), 60_000);
    s.stock
        .get_mut(FAR)
        .unwrap()
        .get_mut("mine")
        .unwrap()
        .insert("nitrates".into(), 29);
    s.anchor = s.totals();
    let before = s.save().unwrap();
    assert_eq!(s.book(r), Err(Error::Stock));
    assert_eq!(s.save().unwrap(), before);
}

#[test]
fn arrival_times_are_physical_and_return_has_turnaround() {
    let (mut s, r) = fixture();
    let q = s.book(r).unwrap();
    let sailing = (q.outbound.decikm * 60).div_ceil(260);
    assert_eq!(q.outbound.arrive_at, 10 + sailing + 30 + 60);
    assert_eq!(q.backhaul.depart_at, q.outbound.arrive_at + 120);
    assert!(s.advance_to(q.outbound.arrive_at - 1).unwrap().is_empty());
    assert_eq!(s.stock(FAR, "purchaser", "steel"), 0);
    let receipts = s.advance_to(q.outbound.arrive_at).unwrap();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].leg, Leg::Outbound);
    assert_eq!(s.stock(HOME, "importer", "nitrates"), 0);
    assert!(s.advance_to(q.backhaul.arrive_at - 1).unwrap().is_empty());
    assert_eq!(
        s.advance_to(q.backhaul.arrive_at).unwrap()[0].leg,
        Leg::Backhaul
    );
}

#[test]
fn lossy_delivery_preserves_units_and_reflects_real_proceeds() {
    let (mut s, r) = fixture();
    let expected = s.totals();
    let q = s.book(r).unwrap();
    assert_eq!(s.stock(HOME, "works", "steel"), 90);
    assert_eq!(s.stock(FAR, "mine", "nitrates"), 80);
    assert_eq!(
        s.cash("shipowner"),
        Some(10_000 - q.outbound.cost().unwrap() - q.backhaul.cost().unwrap())
    );
    assert_eq!(s.cash("purchaser"), Some(60_000 - 900));
    assert_eq!(s.cash("importer"), Some(60_000 - 7_200));
    assert_eq!(s.totals(), expected);
    assert_eq!(s.advance_to(q.backhaul.arrive_at).unwrap().len(), 2);
    assert_eq!(s.stock(FAR, "purchaser", "steel"), 9);
    assert_eq!(s.stock(HOME, "importer", "nitrates"), 18);
    assert_eq!((s.lost("steel"), s.lost("nitrates")), (1, 2));
    assert_eq!(s.cash("shipowner"), Some((10_000 + q.margin) as u64));
    assert_eq!(s.totals(), expected);
}

#[test]
fn id_replay_and_vessel_double_booking_are_impossible() {
    let (mut s, mut r) = fixture();
    let q = s.book(r.clone()).unwrap();
    let snapshot = s.save().unwrap();
    assert_eq!(s.book(r.clone()), Err(Error::DuplicateVoyage));
    r.id = "other".into();
    assert_eq!(s.book(r.clone()), Err(Error::VesselBusy));
    assert_eq!(s.save().unwrap(), snapshot);
    assert_eq!(s.advance_to(q.backhaul.arrive_at).unwrap().len(), 2);
    let settled = s.save().unwrap();
    assert!(s.advance_to(q.backhaul.arrive_at).unwrap().is_empty());
    assert_eq!(s.save().unwrap(), settled);
    assert_eq!(
        s.advance_to(q.outbound.arrive_at),
        Err(Error::ClockReversal)
    );
    assert!(s.book(r).is_ok());
}

#[test]
fn save_in_transit_resumes_without_duplicate_cash_or_goods() {
    let (mut direct, r) = fixture();
    let q = direct.book(r).unwrap();
    let queued = direct.save().unwrap();
    let mut split = State::restore(&queued).unwrap();
    assert_eq!(queued, split.save().unwrap());
    let original = direct.advance_to(q.backhaul.arrive_at).unwrap();
    let mut restored_receipts = split.advance_to(q.outbound.arrive_at).unwrap();
    let half = split.save().unwrap();
    let mut split = State::restore(&half).unwrap();
    assert_eq!(half, split.save().unwrap());
    restored_receipts.extend(split.advance_to(q.backhaul.arrive_at).unwrap());
    assert_eq!(restored_receipts, original);
    assert_eq!(direct.save().unwrap(), split.save().unwrap());
    assert!(split.advance_to(q.backhaul.arrive_at).unwrap().is_empty());
}

#[test]
fn malformed_save_never_partially_loads() {
    let (mut s, r) = fixture();
    let _ = s.book(r).unwrap();
    let saved = s.save().unwrap();
    let mut v: Value = serde_json::from_slice(&saved).unwrap();
    v["voyages"]["first-voyage"]["quote"]["backhaul"]["arrive_at"] = json!(0);
    assert!(State::restore(&serde_json::to_vec(&v).unwrap()).is_err());
    let mut v: Value = serde_json::from_slice(&saved).unwrap();
    v["unknown"] = json!(true);
    assert!(State::restore(&serde_json::to_vec(&v).unwrap()).is_err());
}

#[test]
fn arithmetic_overflow_fails_without_taking_funds_or_cargo() {
    let (mut s, mut r) = fixture();
    r.outbound[0].purchase_price = u64::MAX;
    let before = s.save().unwrap();
    assert_eq!(s.book(r), Err(Error::Overflow));
    assert_eq!(s.save().unwrap(), before);
}

#[test]
fn destination_and_loss_headroom_is_reserved_atomically() {
    let (mut s, r) = fixture();
    s.stock.entry(FAR.into()).or_default().insert(
        "purchaser".into(),
        BTreeMap::from([("steel".into(), u64::MAX)]),
    );
    s.anchor = s.totals();
    let before = s.save().unwrap();
    assert_eq!(s.book(r.clone()), Err(Error::Overflow));
    assert_eq!(s.save().unwrap(), before);
    let (mut s, _) = fixture();
    s.loss.insert("nitrates".into(), u64::MAX);
    s.anchor = s.totals();
    let before = s.save().unwrap();
    assert_eq!(s.book(r), Err(Error::Overflow));
    assert_eq!(s.save().unwrap(), before);
}
