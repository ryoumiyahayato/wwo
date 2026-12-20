use super::*;
use std::collections::BTreeSet;

const FULL: SurveyTechnology = SurveyTechnology {
    triangulation_mapping: true,
    machine_tools: true,
    ac_distribution: true,
};

#[test]
fn small_layers_cost_depletion_and_paid_discovery_over_90_days() {
    // Synthetic district and short layers only. Never restore these as opening rows.
    let mut book = MineralBook::default();
    let sites = [("gold", 5_000_u64), ("silver", 300_000)];
    for (good, cap) in sites {
        let mut mine = Deposit::new(good.into(), good.into(), [0., 0.], good, cap, 0);
        mine.shallow = 30 * cap;
        mine.deep = 35 * cap;
        mine.state.unproven_milli = mine.shallow + mine.deep;
        book.rows.entry(1).or_default().insert(good, mine);
    }
    let basic = SurveyTechnology { ac_distribution: false, ..FULL };
    let mut hours = 2_400.;
    for day in 1..=90 {
        for (good, cap) in sites {
            if day == 1 || day == 31 {
                let before = book.get(1, good).unwrap();
                assert_eq!(before.daily_limit_milli(), 0);
                assert!(before.survey_due());
                let stock = before.state.clone();
                let factor = before.hours_factor();
                let (weak, sufficient, cost) = if day == 1 {
                    (SurveyTechnology::default(), basic, 240.)
                } else {
                    (basic, FULL, 960.)
                };
                let start = hours;
                let mut short = cost - 1.;
                assert!(book.survey(1, good, day, weak, &mut hours).is_err());
                assert!(book.survey(1, good, day, sufficient, &mut short).is_err());
                assert!(book.extract(1, good, day, 1).is_err());
                assert_eq!((hours, short), (start, cost - 1.));
                assert_eq!(book.get(1, good).unwrap().state, stock);
                book.survey(1, good, day, sufficient, &mut hours).unwrap();
                assert!(book.survey(1, good, day, FULL, &mut hours).is_err());
                assert_eq!(hours, start - cost);
                assert_eq!(book.get(1, good).unwrap().hours_factor(), factor);
            }
            let mine = book.get(1, good).unwrap();
            let factor = mine.hours_factor();
            if day <= 65 {
                if day == 1 { assert_eq!(factor, 1.); }
                if day == 60 { assert!(factor > 3.); }
                assert!(book.extract(1, good, day, cap + 1).is_err());
                book.extract(1, good, day, cap).unwrap();
                assert!(book.extract(1, good, day, 1).is_err());
                assert!(book.get(1, good).unwrap().hours_factor() > factor);
            } else {
                assert_eq!((mine.reserve_milli(), mine.unproven_milli()), (0, 0));
                assert_eq!(factor, 4.);
                assert!(book.extract(1, good, day, 1).is_err());
                let mut surplus = 2_400.;
                assert!(book.survey(1, good, day, FULL, &mut surplus).is_err());
                assert_eq!(surplus, 2_400.);
            }
            let mine = book.get(1, good).unwrap();
            assert_eq!(mine.extracted_milli(), day.min(65) as u64 * cap);
            assert_eq!(mine.reserve_milli() + mine.extracted_milli() + mine.unproven_milli(), 65 * cap);
        }
        // Gold and silver lots are worth 0.5 and 1.5 units. Fractions carry forward.
        let worked = day.min(65);
        assert_eq!(book.specie(), [worked / 2, 3 * worked / 2]);
    }
    assert_eq!(hours, 0.);
}

fn operate(book: &mut MineralBook, days: std::ops::RangeInclusive<i64>) {
    let keys: Vec<_> = book.iter().map(|(id, good, _)| (id, good)).collect();
    for day in days {
        for &(id, good) in &keys {
            if !book.get(id, good).unwrap().discovered() || day == 46 {
                let mut hours = 960.;
                book.survey(id, good, day, FULL, &mut hours).unwrap();
            }
            let lot = book.get(id, good).unwrap().daily_limit_milli();
            book.extract(id, good, day, lot).unwrap();
        }
    }
}

#[test]
fn formal_deep_survey_requires_depletion_before_the_day_of_the_survey() {
    let mut book = opening().clone();
    let (id, good, mine) = opening().iter().find(|(_, code, m)| {
        *code == "nitrates" && m.opening_capacity == m.capacity
    }).unwrap();
    let threshold = mine.shallow - mine.shallow / 10;
    let days = (threshold / mine.capacity) as i64;
    for day in 1..=days {
        book.extract(id, good, day, mine.capacity).unwrap();
    }
    let mut hours = 960.;
    book.survey(id, good, days + 1, FULL, &mut hours).unwrap();
    assert!(MineralBook::restore_formal(book.snapshot(), days + 1).is_ok());
    let mut impossible = book.snapshot();
    let row = impossible.iter_mut().find(|row| row.admin_id == id && row.good == good).unwrap();
    row.stock.last_extraction = Some(days + 1);
    assert!(MineralBook::restore_formal(impossible, days + 1).is_err());
    book.extract(id, good, days + 1, 1).unwrap();
    assert!(MineralBook::restore_formal(book.snapshot(), days + 1).is_ok());
}

#[test]
fn catalogue_roundtrip_at_45_matches_uninterrupted_day_90() {
    let mut book = opening().clone();
    let ordinary: Vec<_> = book.iter().filter(|(_, good, _)| !matches!(*good, "gold" | "silver")).collect();
    assert_eq!(ordinary.len(), 244);
    assert_eq!(ordinary.iter().map(|r| r.0).collect::<BTreeSet<_>>().len(), 194);
    assert_eq!(ordinary.iter().map(|r| r.1).collect::<BTreeSet<_>>().len(), 9);
    for good in ["gold", "silver"] {
        assert_eq!(book.iter().filter(|r| r.1 == good).count(), 4);
    }
    operate(&mut book, 1..=45);
    let bytes = serde_json::to_vec(&book.snapshot()).unwrap();
    let saved = || serde_json::from_slice::<Vec<SavedDeposit>>(&bytes).unwrap();
    let mut resumed = MineralBook::restore(saved(), 45).unwrap();
    assert!(MineralBook::restore(saved(), 44).is_err());
    let mut missing = saved();
    missing.pop();
    assert!(MineralBook::restore(missing, 45).is_err());
    let mut wrong = saved();
    wrong[0].admin_id = 0;
    assert!(MineralBook::restore(wrong, 45).is_err());
    let mut inflated = saved();
    inflated[0].stock.reserve_milli += 1;
    assert!(MineralBook::restore(inflated, 45).is_err());
    operate(&mut book, 46..=90);
    operate(&mut resumed, 46..=90);
    assert!(MineralBook::restore_formal(resumed.snapshot(), 90).is_err());
    assert_eq!(serde_json::to_vec(&book.snapshot()).unwrap(), serde_json::to_vec(&resumed.snapshot()).unwrap());
    assert_eq!(book.specie(), resumed.specie());
    // North America, Africa, Oceania and Asia. Sado shares a district across metals.
    for (id, good, site) in [
        (9636, "gold", "history:cape-nome-placer-district"),
        (9290, "gold", "history:witwatersrand-central-rand"),
        (9579, "silver", "history:broken-hill-silver-district"),
        (9546, "gold", "history:sado-aikawa-gold-working"),
        (9546, "silver", "history:sado-aikawa-silver-occurrence"),
    ] {
        let mine = resumed.get(id, good).unwrap();
        assert_eq!(mine.id(), site);
        assert_eq!(mine.extracted_milli(), 90 * mine.capacity_milli());
        assert!(mine.deep_surveyed());
    }
}
