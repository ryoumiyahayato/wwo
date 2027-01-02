use super::*;
use crate::{formal_bootstrap::bulk_trade::tests::three_continent_markets, formal_ledger::Exception};

const GOV: &str = "organization:gov_british_isles_1900";
const UNIT: &str = "british_isles_1900";
const EDGE: &str = "test:telephone";
const SHOPS: [&str; 2] = ["organization:opening_london_merchant", "organization:opening_berlin_merchant"];

// Controlled infrastructure and caller fixture. Exercise actual duty and
// service receipts, the turnover of the desk and the joint milestone close.
fn exchanges() -> io::Result<(InitialWorld, [Party; 2])> {
    let mut bootstrap = three_continent_markets(&[
        (531, "place:london", "administrative_region:gb_historic_surrey", UNIT, 2),
        (534, "place:birmingham", "administrative_region:gb_historic_warwickshire", UNIT, 2),
    ]);
    let mut catalog: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../data/world_map/historical/tech_tree_1900.json"
    ))?;
    catalog["opening"][GOV]["unlocked"] = serde_json::json!([LONG]);
    catalog["opening"][GOV]["agenda"] = serde_json::json!([]);
    bootstrap.technology_catalog = std::sync::Arc::new(serde_json::from_value(catalog)?);
    let mut w = bootstrap.create(UNIT)?;
    let treasury = w.ledger.treasury_account(GOV)?;
    w.ledger.issue_currency("test:phone:budget", &treasury, 1_000, 0)?;
    let mut party = |org: &str| -> io::Result<Party> {
        let account = w.market_firm(&w.market_org_id(org)?)?.account;
        w.ledger.issue_currency(&format!("test:phone:{org}"), &account, 1_000, 0)?;
        let actor = w.merchant_operator(w.organization(org).unwrap()).unwrap_or(org).to_owned();
        Ok(Party { org: org.into(), account, actor })
    };
    let who = [party(SHOPS[0])?, party(SHOPS[1])?];
    let nodes = ["place:london".to_owned(), "place:birmingham".to_owned()];
    let centers = nodes.each_ref().map(|node| format!("market:center:{node}"));
    for (i, center) in centers.iter().enumerate() {
        if w.ledger.opening_class_account(center, 0).is_err() {
            w.ledger.open_household_accounts(center, [0; 5])?;
        }
        let site = Site {
            owner: GOV.into(), district: AdminId::from_pixel([531, 534][i]).unwrap(),
            center: center.clone(), market: w.macro_economy.markets()[UNIT].id.clone(),
            pool: format!("test:pool:{i}"),
        };
        let work = ORDER.into_iter().map(|step| Shift {
            day: 0, step, rate: 1, prices: vec![1; step.lots().len()], permit: None,
        }).collect();
        w.telegraph.phones.stations.insert(center.clone(), Station { site, work });
    }
    let route = Route { edge: EDGE.into(), nodes, centers, km: 2, gov: GOV.into() };
    let paid = (0..2).map(|end| Span {
        day: 1, end, km: 1, rate: 1, prices: [1; 3], order: None,
    }).collect();
    w.telegraph.phones.trunks.lines.insert(EDGE.into(), Circuit { route, paid });
    Ok((w, who))
}

fn paid_shift(w: &mut InitialWorld, who: [Party; 2], day: i64) -> io::Result<()> {
    let m = Meeting {
        edge: EDGE.into(), day, who, from: 0, fee: [17, 17], good: "sugar".into(),
        lot: day as u64, destination: "place:birmingham".into(), qty: 1, consult: None, print: false,
    };
    let treasury = w.ledger.treasury_account(GOV)?;
    let mut paid = BTreeMap::new();
    for station in w.telegraph.phones.stations.values() {
        let site = &station.site;
        let worker = w.ledger.opening_class_account(&site.center, 0)?;
        let seller = Ledger::market_account_id(&site.market);
        let batch = site.batch(day);
        let reference = format!("{}|{}", site.reference(Stage::Duty), m.reference());
        let legs = [
            PaymentLeg { id: &format!("{batch}:pay"), from: &treasury, to: &worker, amount: 16,
                kind: "wage", reference: &reference },
            PaymentLeg { id: &format!("{batch}:{POWER}"), from: &treasury, to: &seller, amount: 1,
                kind: "goods", reference: POWER },
        ];
        w.ledger.with_market_seller(&site.market, |ledger|
            ledger.batch_payment(&batch, &legs, day * DAY, &BTreeMap::new()))?;
        paid.insert(site.center.clone(), Shift {
            day, step: Stage::Duty, rate: 1, prices: vec![1], permit: None,
        });
    }
    let desk = &mut w.telegraph.phones.trunks.desk;
    desk.attempted.insert(m.lot, day);
    desk.current.insert(EDGE.into(), Session { meeting: m, paid, result: None });
    w.clock.advance_minutes(CONNECT)?;
    let m = w.telegraph.phones.trunks.desk.current[EDGE].meeting.clone();
    let reference = format!("{}|{}|11|9", m.reference(), day * DAY);
    assert!(w.collect_connection(&m, &treasury, day * DAY + CONNECT, &reference)?);
    // A completed quotation need not generate a standing order.
    w.telegraph.phones.trunks.desk.current.get_mut(EDGE).unwrap().result = Some((11, 9, false));
    Ok(())
}

fn restore(w: &mut InitialWorld) -> io::Result<()> {
    w.telegraph.phones = serde_json::from_slice(&serde_json::to_vec(&w.telegraph.phones)?)?;
    w.technology_v2 = serde_json::from_slice(&serde_json::to_vec(&w.technology_v2)?)?;
    w.technology_v2.validate_clock(w.clock, &w.sources)?;
    w.validate_duties()
}

#[test]
fn tech_phone_fifth_call_midday_and_sealed_restore() -> io::Result<()> {
    let (mut w, who) = exchanges()?;
    w.clock.advance_minutes(2 * DAY)?;
    let rail = w.settle_technology_v2_contacts(w.clock)?;
    w.close_technology_v2_evidence(w.clock, rail)?;
    for day in 2..=7 {
        paid_shift(&mut w, who.clone(), day)?;
        if day == 6 {
            restore(&mut w)?;
            assert_eq!(w.telegraph.phones.trunks.desk.voice[EDGE].len(), 4);
            assert!(w.public_telephone_network_first().is_none());
        }
        w.reserve_calls(day + 1, &mut BTreeMap::new());
        w.clock.advance_minutes(DAY - CONNECT)?;
        let rail = w.settle_technology_v2_contacts(w.clock)?;
        w.close_technology_v2_evidence(w.clock, rail)?;
        let entries = w.live_technology_v2().chronicle().entries().iter()
            .filter(|e| e.milestone_id == EVENT).count();
        assert_eq!(entries, usize::from(day >= 6));
        assert_eq!(w.live_technology_v2().pending_comets().iter()
            .filter(|e| e.milestone_id == EVENT).count(), entries);
        if day >= 6 {
            restore(&mut w)?;
            let first = w.public_telephone_network_first().unwrap();
            assert_eq!((first.connected_minute, first.confirmed_day), (6 * DAY + CONNECT, 7));
            assert_eq!(first.operator, GOV);
            assert_eq!(first.subscribers, SHOPS);
            assert_eq!(first.exchanges, ["market:center:place:london", "market:center:place:birmingham"]);
            assert_eq!(w.telegraph.phones.trunks.desk.voice[EDGE].len(), CALLS);
            assert!(w.close_technology_v2_milestones(w.clock, Vec::new()).is_err());
        }
    }
    Ok(())
}

#[test]
fn tech_phone_no_booking_print_unanswered_or_disputed_receipt() -> io::Result<()> {
    let (mut w, who) = exchanges()?;
    w.clock.advance_minutes(2 * DAY)?;
    paid_shift(&mut w, who, 2)?;
    let s = w.telegraph.phones.trunks.desk.current[EDGE].clone();
    let mut booking = s.clone();
    booking.paid.clear();
    booking.result = None;
    let mut duty = s.clone();
    duty.result = None;
    let mut print = s.clone();
    print.meeting.print = true;
    let mut missing = s.clone();
    missing.paid.pop_last();
    for rejected in [booking, duty, print, missing] {
        w.telegraph.phones.trunks.desk.current.insert(EDGE.into(), rejected);
        w.close_subscriber_calls(3);
        assert!(w.telegraph.phones.trunks.desk.voice.is_empty());
    }
    let pay = s.meeting.ids()[1].clone();
    w.telegraph.phones.trunks.desk.current.insert(EDGE.into(), s);
    w.ledger.mark_exception(&pay, Exception::Dispute)?;
    w.close_subscriber_calls(3);
    assert!(w.telegraph.phones.trunks.desk.voice.is_empty());
    w.ledger.resolve_exception(&pay, Exception::Dispute)?;
    w.close_subscriber_calls(3);
    w.close_subscriber_calls(3);
    assert_eq!(w.telegraph.phones.trunks.desk.voice[EDGE].len(), 1);
    Ok(())
}
