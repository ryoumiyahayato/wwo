use super::*;
use crate::formal_bootstrap::{InitialWorld, WorldBootstrap};
use crate::formal_clock::MINUTES_PER_DAY;
use crate::formal_save::{read_native_slot, write_native_slot};

#[test]
fn opposite_harvest_months_and_two_tropical_cycles_for_365_days() {
    let mut north = [false; 12];
    let mut south = [false; 12];
    let mut tropical = [false; 12];
    let mut months = [0; 12];
    let mut total = [0; 3];
    let mut seasonal = [0; 3];
    for day in 0..365 {
        let (year, month, date) = date_at_day(day);
        let i = (month - 1) as usize;
        months[i] += 1;
        assert_eq!(year, 1900);
        let rows = [[-98.321, 38.498], [-68.535, -36.624], [115.909, 22.883]]
            .map(|point| crop_day(day, point));
        let [n, s, t] = rows;
        north[i] |= n.output_bp > 0;
        south[i] |= s.output_bp > 0;
        tropical[i] |= t.output_bp > 0;
        let expected = |m| match m {
            3..=5 => CropPhase::Sowing,
            6..=8 => CropPhase::Growing,
            9..=11 => CropPhase::Harvest,
            _ => CropPhase::Dormant,
        };
        assert_eq!(n.phase, expected(month));
        assert_eq!(s.phase, expected((month + 5) % 12 + 1));
        assert_ne!(t.phase, CropPhase::Dormant);
        assert_eq!(t.phase, crop_day(day, [0., -22.883]).phase);
        for (k, crop) in rows.into_iter().enumerate() {
            assert_eq!(crop.output_bp != 0, crop.phase == CropPhase::Harvest);
            total[k] += crop.output_bp;
            if matches!(month, 3 | 6 | 9 | 12) && date == 1 {
                seasonal[k] += crop.season_output_bp;
            }
        }
    }
    assert_eq!(months, [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]);
    assert_eq!(total, seasonal.map(|bp| bp * 365));
    for i in 0..12 {
        assert_eq!(north[i], south[(i + 6) % 12]);
        assert_eq!(tropical[i], north[i] || south[i]);
    }
    assert_eq!(tropical.iter().filter(|&&active| active).count(), 6);
}

#[test]
fn weather_is_regional_persists_to_harvest_and_changes_by_year() {
    for (point, shock) in [
        ([-77.607, 40.996], Shock::Drought),
        ([142.792, 43.46], Shock::Flood),
        ([-69.015, 45.265], Shock::Frost),
    ] {
        let growing = crop_day(180, point);
        let crop = crop_day(260, point);
        assert_eq!(crop.shock, shock);
        assert_eq!(growing.shock, shock);
        assert_eq!(growing.yield_bp, crop.yield_bp);
        assert!(!growing.severe_loss && crop.severe_loss);
        assert_eq!(crop, crop_day(260, [point[0] + 0.001, point[1]]));
        assert_ne!(crop.yield_bp, crop_day(365 + 260, point).yield_bp);
    }
    let southern = [-68.535, -36.624];
    assert_eq!(
        crop_day(364, southern).yield_bp,
        crop_day(365 + 60, southern).yield_bp
    );
    let leap = crate::calendar::year_start_day(2000) - crate::calendar::year_start_day(1900);
    assert_eq!(date_at_day(leap + 59), (2000, 2, 29));
    assert_eq!(date_at_day(146_097), (2300, 1, 1));
    let sum: u32 = (0..366)
        .map(|d| crop_day(leap + d, southern).output_bp)
        .sum();
    assert_eq!(sum, 366 * crop_day(leap + 60, southern).season_output_bp);
}

#[test]
fn winter_navigation_reverses_and_recovers_in_spring() {
    for (lat, water) in [
        (64., Waterway::Port),
        (
            56.,
            Waterway::River {
                seasonality_bp: 3200,
            },
        ),
    ] {
        for day in 0..365 {
            let (_, month, _) = date_at_day(day);
            let n = navigation(day, lat, water);
            let s = navigation(day, -lat, water);
            for state in [n, s] {
                assert_eq!(state.navigable, state.capacity_bp > 0);
                assert!(state.capacity_bp <= FULL);
            }
            match month {
                12 | 1 | 2 => assert_eq!((n.capacity_bp, s.capacity_bp), (0, FULL)),
                3 => assert!((1..FULL).contains(&n.capacity_bp)),
                5 => assert_eq!(n.capacity_bp, FULL),
                6..=8 => assert_eq!((s.capacity_bp, n.capacity_bp), (0, FULL)),
                9 => assert!((1..FULL).contains(&s.capacity_bp)),
                11 => assert_eq!(s.capacity_bp, FULL),
                _ => {}
            }
        }
    }
    assert!(navigation(0, 53., Waterway::River { seasonality_bp: 0 }).navigable);
    assert!(
        !navigation(
            0,
            53.,
            Waterway::River {
                seasonality_bp: 10_000
            }
        )
        .navigable
    );
}

#[test]
fn native_slot_replays_the_next_formal_settlement_byte_for_byte() -> std::io::Result<()> {
    let bootstrap = WorldBootstrap::load()?;
    let mut original = bootstrap.create("empire_of_japan")?;
    let path = std::env::temp_dir().join(format!("wwo-seasons-{}.json", std::process::id()));
    let advance = |world: &mut InitialWorld| {
        world.advance_migrated_domains(MINUTES_PER_DAY, &Default::default())
    };
    advance(&mut original)?;
    write_native_slot(&path, &original)?;
    let restored = read_native_slot(&path, &bootstrap);
    std::fs::remove_file(&path)?;
    let restored = restored?;
    let next = |mut world| -> std::io::Result<Vec<u8>> {
        advance(&mut world)?;
        write_native_slot(&path, &world)?;
        let bytes = std::fs::read(&path);
        std::fs::remove_file(&path)?;
        bytes
    };
    assert!(next(original)? == next(restored)?);
    Ok(())
}
