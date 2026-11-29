//! Art-direction values in seconds, logical pixels, hertz and damping ratios.
//! These are animation choices, never bargaining scores or world simulation rules.

pub const DESIGN_SIZE: [f32; 2] = [1120., 700.];
pub const PANEL: [u8; 4] = [15, 25, 34, 245];
pub const GOLD: [u8; 4] = [183, 151, 95, 255];
pub const IVORY: [u8; 4] = [241, 230, 206, 255];
pub const RED: [u8; 4] = [135, 38, 48, 255];
pub const LIGHT: [u8; 4] = [122, 215, 216, 255];
pub const STEEL: [u8; 4] = [137, 154, 170, 255];
pub const MAX_CHIPS_PER_PAN: usize = 12;
pub const MAX_LABEL_CHARS: usize = 80;
pub const MAX_TILT_RADIANS: f32 = 0.19;
pub const WEIGHT_FOR_TILT: f64 = 100.;
pub const ARM: f32 = 173.;
pub const PIVOT: [f32; 2] = [560., 208.];
pub const CHAIN_LENGTH: f32 = 121.;
pub const RELEASE_SECONDS: f64 = 0.38;
pub const RELEASE_LIFT: f32 = 25.;

#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub fall_seconds: f64,
    pub height: f32,
    pub frequency_hz: f64,
    pub damping_ratio: f64,
    pub settle_seconds: f64,
}

pub const MATERIAL: Impact = Impact {
    fall_seconds: 0.35, height: 77., frequency_hz: 4.6,
    damping_ratio: 0.28, settle_seconds: 2.5,
};
pub const MATERIAL_RESTITUTION: f64 = 0.29;
pub const MATERIAL_BOUNCES: u32 = 3;

pub const POWER: Impact = Impact {
    fall_seconds: 0.69, height: 74., frequency_hz: 4.1,
    damping_ratio: 0.42, settle_seconds: 2.5,
};
pub const PAPER_WEIGHT_FRACTION: f64 = 0.018;
pub const PAPER_SWAY: f32 = 11.;
pub const PAPER_SWAY_HZ: f64 = 1.3;
pub const PAPER_ROTATION: f32 = 0.16;
pub const STAMP_DELAY_SECONDS: f64 = 0.44;
pub const STAMP_FALL_SECONDS: f64 = 0.19;
pub const STAMP_HEIGHT: f32 = 74.;
pub const STAMP_HOLD_SECONDS: f64 = 0.09;
pub const STAMP_RETRACT_SECONDS: f64 = 0.36;
pub const STAMP_RETRACT_HEIGHT: f32 = 60.;

pub const RESONANCE_DELAY_SECONDS: f64 = 0.18;
pub const RESONANCE_SINK_SECONDS: f64 = 1.85;
pub const RIPPLE_SECONDS: f64 = 2.7;
pub const RIPPLE_COUNT: usize = 3;
pub const RIPPLE_SPACING_SECONDS: f64 = 0.35;
pub const RIPPLE_RADIUS: f32 = 79.;
pub const RESONANCE_LIFT: f32 = 45.;
pub const TRAY_SECONDS: f64 = 0.38;
pub const CARD_STAGGER: f64 = 0.055;
pub const TRAY_RISE: f32 = 32.;
pub const DRAG_DISTANCE: f32 = 5.;

pub const LEVERAGE: Impact = Impact {
    fall_seconds: 0.17, height: 88., frequency_hz: 7.2,
    damping_ratio: 0.46, settle_seconds: 2.,
};
pub const LEVERAGE_THROW_X: f32 = 0.;
pub const LEVERAGE_ROTATION: f32 = 0.;
pub const TREMOR_HZ: f64 = 22.;
pub const TREMOR_DAMPING: f64 = 13.;
pub const TREMOR_PIXELS: f32 = 3.5;
pub const TREMOR_SECONDS: f64 = 0.24;
pub const IMPACT_FLASH_SECONDS: f64 = 0.22;
