//! Absolute-time sampling makes 30/60/144 Hz animation agree without substeps.
use super::{tuning::*, ChipKind};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub load: f64,
    pub offset: [f32; 2],
    pub rotation: f32,
    pub stamp_height: f32,
    pub stamp_opacity: f32,
    pub sealed: bool,
    pub flash: f32,
    pub ripple_age: f64,
}

pub fn smooth(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * t * (t * (t * 6. - 15.) + 10.)
}

fn response(t: f64, p: Impact) -> f64 {
    if t <= 0. { return 0.; }
    if t >= p.settle_seconds { return 1.; }
    let omega = TAU * p.frequency_hz;
    let d = (1. - p.damping_ratio.powi(2)).sqrt();
    let phase = omega * d * t;
    1. - (-p.damping_ratio * omega * t).exp()
        * (phase.cos() + p.damping_ratio / d * phase.sin())
}

fn fall(t: f64, p: Impact) -> f32 {
    -p.height * (1. - (t / p.fall_seconds).clamp(0., 1.).powi(2)) as f32
}

pub fn material(t: f64) -> Sample {
    let after = t - MATERIAL.fall_seconds;
    let mut y = fall(t, MATERIAL);
    if after > 0. {
        let mut remaining = after;
        let gravity = 2. * f64::from(MATERIAL.height) / MATERIAL.fall_seconds.powi(2);
        let mut velocity = gravity * MATERIAL.fall_seconds * MATERIAL_RESTITUTION;
        for _ in 0..MATERIAL_BOUNCES {
            let duration = 2. * velocity / gravity;
            if remaining < duration {
                y = (-velocity * remaining + gravity * remaining.powi(2) / 2.) as f32;
                break;
            }
            remaining -= duration;
            velocity *= MATERIAL_RESTITUTION;
        }
    }
    Sample { load: response(after, MATERIAL), offset: [0., y],
        flash: flash(after), ..Sample::default() }
}

pub fn power_promissory(t: f64) -> Sample {
    let landing = (t / POWER.fall_seconds).clamp(0., 1.);
    let floating = (1. - landing) as f32;
    let impact = POWER.fall_seconds + STAMP_DELAY_SECONDS + STAMP_FALL_SECONDS;
    let after = t - impact;
    let stamp_start = impact - STAMP_FALL_SECONDS;
    let (stamp_height, stamp_opacity) = if t < stamp_start { (STAMP_HEIGHT, 0.) }
        else if after < 0. {
            (STAMP_HEIGHT * (1. - ((t - stamp_start) / STAMP_FALL_SECONDS).powi(2)) as f32, 1.)
        } else if after < STAMP_HOLD_SECONDS { (0., 1.) }
        else {
            let lift = smooth((after - STAMP_HOLD_SECONDS) / STAMP_RETRACT_SECONDS) as f32;
            (lift * STAMP_RETRACT_HEIGHT, 1. - lift)
        };
    Sample {
        load: PAPER_WEIGHT_FRACTION * smooth(landing)
            + (1. - PAPER_WEIGHT_FRACTION) * response(after, POWER),
        offset: [PAPER_SWAY * (t * TAU * PAPER_SWAY_HZ).sin() as f32 * floating,
            -POWER.height * (1. - smooth(landing)) as f32],
        rotation: PAPER_ROTATION * (t * TAU * PAPER_SWAY_HZ).cos() as f32 * floating,
        stamp_height, stamp_opacity, sealed: after >= 0., flash: flash(after),
        ..Sample::default()
    }
}

pub fn ideology_resonance(t: f64) -> Sample {
    Sample {
        load: smooth((t - RESONANCE_DELAY_SECONDS) / RESONANCE_SINK_SECONDS),
        offset: [0., -RESONANCE_LIFT * (1. - smooth(t / RESONANCE_SINK_SECONDS)) as f32], ripple_age: t - RESONANCE_DELAY_SECONDS,
        ..Sample::default()
    }
}

pub fn leverage_threat(t: f64) -> Sample {
    let before = (1. - t / LEVERAGE.fall_seconds).clamp(0., 1.) as f32;
    let after = t - LEVERAGE.fall_seconds;
    let tremor = if after > 0. && after < TREMOR_SECONDS {
        ((after * TAU * TREMOR_HZ).sin() * (-after * TREMOR_DAMPING).exp()) as f32
            * TREMOR_PIXELS
    } else { 0. };
    // A short compression only; the iron never unloads or rebounds after contact.
    Sample { load: smooth(after / (LEVERAGE.fall_seconds * LEVERAGE.damping_ratio)),
        offset: [LEVERAGE_THROW_X * before + tremor, fall(t, LEVERAGE)],
        rotation: LEVERAGE_ROTATION * before,
        flash: flash(after), ..Sample::default() }
}

fn flash(t: f64) -> f32 {
    if t < 0. { 0. } else { (1. - t / IMPACT_FLASH_SECONDS).clamp(0., 1.) as f32 }
}

pub fn sample(kind: ChipKind, seconds: f64) -> Sample {
    let t = if seconds.is_finite() { seconds.max(0.) } else { 0. };
    match kind {
        ChipKind::Material => material(t),
        ChipKind::PowerPromissory => power_promissory(t),
        ChipKind::IdeologyResonance => ideology_resonance(t),
        ChipKind::LeverageThreat => leverage_threat(t),
    }
}

pub fn duration(kind: ChipKind) -> f64 {
    match kind {
        ChipKind::Material => MATERIAL.fall_seconds + MATERIAL.settle_seconds,
        ChipKind::PowerPromissory => POWER.fall_seconds + STAMP_DELAY_SECONDS
            + STAMP_FALL_SECONDS + POWER.settle_seconds,
        ChipKind::IdeologyResonance => RESONANCE_DELAY_SECONDS + RESONANCE_SINK_SECONDS.max(
            RIPPLE_SECONDS + RIPPLE_SPACING_SECONDS * (RIPPLE_COUNT - 1) as f64),
        ChipKind::LeverageThreat => LEVERAGE.fall_seconds + TREMOR_SECONDS.max(IMPACT_FLASH_SECONDS),
    }
}
