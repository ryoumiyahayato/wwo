use super::*;

fn chip(kind: ChipKind, weight: f64) -> Chip {
    Chip { kind, weight, label: "筹码".into() }
}

#[test]
fn material_load_starts_at_contact_and_rebounds_above_the_pan() {
    let before = dynamics::sample(ChipKind::Material, MATERIAL.fall_seconds-0.001);
    assert_eq!(before.load,0.);
    assert!(before.offset[1]<0.);
    let bounce = dynamics::sample(ChipKind::Material,MATERIAL.fall_seconds+0.06);
    assert!(bounce.offset[1]<0. && bounce.load>0.);
    assert!(!(0..100).any(|i| dynamics::material(i as f64/60.).offset[1]>0.));
}

#[test]
fn paper_lands_lightly_then_the_seal_applies_the_weight() {
    let before = POWER.fall_seconds+STAMP_DELAY_SECONDS;
    let s = dynamics::power_promissory(before);
    assert!(!s.sealed);
    assert!((s.load-PAPER_WEIGHT_FRACTION).abs()<1e-9);
    assert_eq!(s.offset[1],0.);
    let impact = before+STAMP_FALL_SECONDS;
    let s = dynamics::power_promissory(impact+0.04);
    assert!(s.sealed && s.load>PAPER_WEIGHT_FRACTION && s.stamp_height==0.);
    let end = dynamics::power_promissory(dynamics::duration(ChipKind::PowerPromissory));
    assert_eq!(end.load,1.);
    assert_eq!(end.stamp_opacity,0.);
    assert!(end.sealed);
}

#[test]
fn resonance_lowers_the_pan_monotonically_without_overshoot() {
    let mut balance = Balance::new();
    balance.add(Pan::Left,chip(ChipKind::IdeologyResonance,70.)).unwrap();
    let mut last = 0.;
    for _ in 0..300 {
        balance.advance(1./60.);
        let frame = balance.frame();
        assert!(frame.angle <= last+1e-7);
        assert!((0. ..=70.).contains(&frame.animated_loads[0]));
        last = frame.angle;
    }
    assert!(!balance.is_animating());
}

#[test]
fn frame_rate_does_not_change_the_timeline() {
    for kind in [ChipKind::Material,ChipKind::PowerPromissory,ChipKind::IdeologyResonance,ChipKind::LeverageThreat] {
        let mut slow = Balance::new();
        let mut fast = Balance::new();
        slow.add(Pan::Left,chip(kind,50.)).unwrap();
        fast.add(Pan::Left,chip(kind,50.)).unwrap();
        for _ in 0..60 { slow.advance(1./30.); }
        for _ in 0..288 { fast.advance(1./144.); }
        assert!((slow.frame().angle-fast.frame().angle).abs()<1e-6);
    }
}

#[test]
fn interrupted_transfer_is_continuous_and_conserves_the_payload() {
    let mut b = Balance::new();
    let id = b.add(Pan::Left,chip(ChipKind::Material,80.)).unwrap();
    b.advance(0.51);
    let before = b.frame().angle;
    b.transfer(id,Pan::Right).unwrap();
    assert_eq!(b.frame().angle,before);
    assert_eq!(b.frame().totals,[0.,80.]);
    b.advance(10.);
    assert_eq!(b.chips().count(),1);
    assert_eq!(b.frame().animated_loads,[0.,80.]);
    assert!(b.frame().angle>0.);
    b.remove(id).unwrap();
    b.advance(10.);
    assert_eq!(b.chips().count(),0);
    assert_eq!(b.frame().angle,0.);
}

#[test]
fn equal_weights_balance_and_bad_inputs_do_not_corrupt_state() {
    let mut b = Balance::new();
    assert_eq!(b.add(Pan::Left,chip(ChipKind::Material,f64::NAN)),Err(BalanceError::InvalidWeight));
    assert_eq!(b.add(Pan::Left,chip(ChipKind::Material,-1.)),Err(BalanceError::InvalidWeight));
    assert_eq!(b.add(Pan::Left,chip(ChipKind::Material,f64::MAX)),Err(BalanceError::InvalidWeight));
    for pan in [Pan::Left,Pan::Right] { b.add(pan,chip(ChipKind::Material,80.)).unwrap(); }
    b.advance(f64::NAN); b.advance(-1.);
    b.advance(1e100);
    assert_eq!(b.frame().angle,0.);
    assert_eq!(b.frame().animated_loads,[80.,80.]);
    assert!(!b.is_animating());
}

#[test]
fn destination_capacity_is_reserved_and_reduced_motion_settles() {
    let mut b = Balance::new();
    for _ in 0..MAX_CHIPS_PER_PAN-1 { b.add(Pan::Right,chip(ChipKind::Material,1.)).unwrap(); }
    let id = b.add(Pan::Left,chip(ChipKind::PowerPromissory,1.)).unwrap();
    b.transfer(id,Pan::Right).unwrap();
    assert_eq!(b.add(Pan::Right,chip(ChipKind::Material,1.)),Err(BalanceError::PanFull));
    b.set_reduced_motion(true);
    assert_eq!(b.frame().animated_loads,[0.,MAX_CHIPS_PER_PAN as f64]);
    assert!(!b.is_animating());
    b.clear();
    assert_eq!(b.remove(id),Err(BalanceError::MissingChip));
    b.add(Pan::Left,chip(ChipKind::Material,10.)).unwrap();
    b.set_reduced_motion(false);
    assert!(!b.is_animating());
    assert_eq!(b.frame().animated_loads,[10.,0.]);
}

#[test]
fn dragging_and_clicking_commit_the_same_terms_and_cancel_cleanly() {
    use meeting::{pan_floor, Meeting, Participant};
    let mut m = Meeting::new(
        ChipKind::ALL.map(|kind| chip(kind, 30.)),
        25.,
        [Participant::default(), Participant::default()],
        String::new(),
        false,
    );
    let size = [1120, 700];
    let initial = m.card_rect(size, Pan::Left, ChipKind::Material)[1];
    m.advance(2.);
    let [x, y, w, _] = m.card_rect(size, Pan::Left, ChipKind::Material);
    assert!(y < initial);
    let start = [x + 60., y + 25.];
    let right = pan_floor(Pan::Right, m.frame().angle);
    m.press(size, start);
    m.motion(right);
    assert_eq!(m.dragging(), Some(ChipKind::Material));
    assert_eq!(m.choices(), [None; 4]);
    m.release(size, right).unwrap();
    assert_eq!(m.frame().totals, [0., 30.]);
    m.press(size, start);
    m.motion([15., 30.]);
    m.release(size, [15., 30.]).unwrap();
    assert_eq!(m.choices()[0], Some(Pan::Right));
    let edge = [x + w - 18., y + 25.];
    m.press(size, edge);
    m.release(size, edge).unwrap();
    assert_eq!(m.choices(), [None; 4]);
    m.press(size, right);
    m.release(size, right).unwrap();
    m.press(size, start);
    m.release(size, start).unwrap();
    assert_eq!(m.frame().totals, [0., 30.]);
    m.press(size, edge);
    m.release(size, edge).unwrap();
    let left = pan_floor(Pan::Left, m.frame().angle);
    m.press(size, left);
    m.release(size, left).unwrap();
    m.press(size, edge);
    m.release(size, edge).unwrap();
    assert_eq!(m.balance.chips().count(), 1);
    m.advance(5.);
    assert!(m.frame().angle < 0.);
    m.press(size, start);
    m.release(size, start).unwrap();
    assert_eq!(m.choices(), [None; 4]);
    m.press(size, start);
    m.cancel();
    m.release(size, right).unwrap();
    assert_eq!(m.choices(), [None; 4]);
}

#[test]
fn threat_impacts_without_bounce_and_resonance_descends() {
    for n in 0..60 {
        let t = LEVERAGE.fall_seconds + n as f64 / 144.;
        let s = dynamics::leverage_threat(t);
        assert_eq!(s.offset[1], 0.);
        assert!((0. ..=1.).contains(&s.load));
    }
    assert!(
        dynamics::ideology_resonance(0.).offset[1] < dynamics::ideology_resonance(1.).offset[1]
    );
    assert_eq!(dynamics::ideology_resonance(3.).offset[1], 0.);
}
