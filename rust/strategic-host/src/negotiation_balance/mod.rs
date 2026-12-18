//! Negotiation scale and recipient-side valuation of committed terms.
//! Chip payloads contain only kind, weight and label; the caller selects a pan.
pub mod dynamics;
pub mod drawing;
pub mod tuning;
pub mod meeting;
#[cfg(test)]
mod tests;

use std::{error::Error, fmt, str::FromStr};
use tuning::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipKind { Material, PowerPromissory, IdeologyResonance, LeverageThreat }

/// Percent of nominal value to a particular recipient. The diplomatic AI supplies the coefficients.
#[derive(Clone, Copy, Debug)]
pub struct ChipSensitivity {
    pub material: u16,
    pub power_promissory: u16,
    pub ideology_resonance: u16,
    pub leverage_threat: u16,
}

impl ChipSensitivity {
    pub const NEUTRAL: Self = Self {
        material: 100,
        power_promissory: 100,
        ideology_resonance: 100,
        leverage_threat: 100,
    };

    pub fn percent(self, kind: ChipKind) -> u16 {
        match kind {
            ChipKind::Material => self.material,
            ChipKind::PowerPromissory => self.power_promissory,
            ChipKind::IdeologyResonance => self.ideology_resonance,
            ChipKind::LeverageThreat => self.leverage_threat,
        }
    }

    pub fn multiplier(self, kind: ChipKind) -> f64 {
        f64::from(self.percent(kind)) / 100.
    }

    /// Positive terms are offered value. Negative terms are concessions requested of the recipient.
    pub(crate) fn accepts(self, terms: impl IntoIterator<Item = (ChipKind, f64)>, threshold: f64) -> bool {
        let value: f64 = terms.into_iter().map(|(kind, weight)| self.multiplier(kind) * weight).sum();
        threshold.is_finite() && threshold > 0. && value.is_finite() && value >= threshold
    }
}

impl ChipKind {
    pub const ALL: [Self; 4] = [Self::Material, Self::PowerPromissory, Self::IdeologyResonance, Self::LeverageThreat];

    pub fn index(self) -> usize {
        match self {
            Self::Material => 0, Self::PowerPromissory => 1,
            Self::IdeologyResonance => 2, Self::LeverageThreat => 3,
        }
    }
}

impl FromStr for ChipKind {
    type Err = BalanceError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "material" | "Material" => Ok(Self::Material),
            "power_promissory" | "PowerPromissory" => Ok(Self::PowerPromissory),
            "ideology_resonance" | "IdeologyResonance" | "idolatry_resources" => Ok(Self::IdeologyResonance),
            "leverage_threat" | "LeverageThreat" | "leverage_suite" => Ok(Self::LeverageThreat),
            _ => Err(BalanceError::UnknownKind),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Chip { pub kind: ChipKind, pub weight: f64, pub label: String }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pan { Left, Right }
impl Pan {
    pub fn index(self) -> usize { match self { Self::Left => 0, Self::Right => 1 } }
    pub fn sign(self) -> f32 { match self { Self::Left => -1., Self::Right => 1. } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChipId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BalanceError { InvalidWeight, InvalidLabel, PanFull, MissingChip, Busy, UnknownKind }
impl fmt::Display for BalanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidWeight => "weight must be finite and non-negative; pan total must remain finite",
            Self::InvalidLabel => "label must contain 1–80 printable characters",
            Self::PanFull => "pan has reached its visual chip capacity",
            Self::MissingChip => "chip does not belong to this scale",
            Self::Busy => "chip is already leaving its pan",
            Self::UnknownKind => "unknown chip kind",
        })
    }
}
impl Error for BalanceError {}

struct Departure { age: f64, initial: dynamics::Sample, destination: Option<Pan> }
struct Entry { id: ChipId, chip: Chip, pan: Pan, slot: usize, age: f64, departure: Option<Departure> }
impl Entry {
    fn committed_pan(&self) -> Option<Pan> {
        self.departure.as_ref().map_or(Some(self.pan), |exit| exit.destination)
    }

    fn pose(&self, reduced: bool) -> (dynamics::Sample, f32) {
        let mut sample = if reduced { dynamics::sample(self.chip.kind, dynamics::duration(self.chip.kind)) }
            else { dynamics::sample(self.chip.kind, self.age) };
        let mut opacity = 1.;
        if let Some(exit) = &self.departure {
            let progress = dynamics::smooth(exit.age / RELEASE_SECONDS) as f32;
            sample = exit.initial;
            sample.load *= f64::from(1. - progress);
            sample.offset[1] -= RELEASE_LIFT * progress;
            sample.stamp_opacity *= 1. - progress;
            opacity = 1. - progress;
        }
        (sample, opacity)
    }
}

#[derive(Default)]
pub struct Balance { entries: Vec<Entry>, serial: u64, reduced_motion: bool }

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// Final offered weights. Never use the animated loads to authorize a deal.
    pub totals: [f64; 2],
    pub animated_loads: [f64; 2],
    /// Positive rotation lowers the right pan; both pan anchors share this beam.
    pub angle: f32,
}

impl Balance {
    pub fn new() -> Self { Self::default() }

    fn reserved(&self, pan: Pan) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.pan == pan
            || e.departure.as_ref().is_some_and(|d| d.destination == Some(pan)))
    }

    fn room(&self, pan: Pan, weight: f64) -> Result<(), BalanceError> {
        if self.reserved(pan).count() >= MAX_CHIPS_PER_PAN { return Err(BalanceError::PanFull); }
        let total = self.reserved(pan).map(|e| e.chip.weight).sum::<f64>() + weight;
        // Leave headroom for the bounded spring overshoot and bilateral sum.
        if !total.is_finite() || total > f64::MAX / 8. { return Err(BalanceError::InvalidWeight); }
        Ok(())
    }

    fn free_slot(&self, pan: Pan) -> usize {
        (0..MAX_CHIPS_PER_PAN).find(|slot| !self.entries.iter()
            .any(|e| e.pan == pan && e.slot == *slot)).unwrap_or(0)
    }

    pub fn add(&mut self, pan: Pan, chip: Chip) -> Result<ChipId, BalanceError> {
        if !chip.weight.is_finite() || chip.weight < 0. { return Err(BalanceError::InvalidWeight); }
        if chip.label.trim().is_empty() || chip.label.chars().count() > MAX_LABEL_CHARS
            || chip.label.chars().any(char::is_control) { return Err(BalanceError::InvalidLabel); }
        self.room(pan, chip.weight)?;
        self.serial = self.serial.checked_add(1).expect("chip ID space exhausted");
        let id = ChipId(self.serial);
        let slot = self.free_slot(pan);
        let age = if self.reduced_motion { dynamics::duration(chip.kind) } else { 0. };
        self.entries.push(Entry { id, chip, pan, slot, age, departure: None });
        Ok(id)
    }

    pub fn remove(&mut self, id: ChipId) -> Result<(), BalanceError> { self.depart(id, None) }

    /// Releases the original pan smoothly, then replays the kind on the other pan.
    pub fn transfer(&mut self, id: ChipId, destination: Pan) -> Result<(), BalanceError> {
        let e = self.entries.iter().find(|e| e.id == id).ok_or(BalanceError::MissingChip)?;
        if e.departure.is_some() { return Err(BalanceError::Busy); }
        if e.pan == destination { return Ok(()); }
        self.room(destination, e.chip.weight)?;
        self.depart(id, Some(destination))
    }

    /// Re-target the release already in flight when the player changes the same condition again.
    /// Keeps the visible chip, its release progress and the pan reservation together.
    fn edit_placement(&mut self,id:ChipId,to:Option<Pan>) -> Result<(),BalanceError> {
        let index=self.entries.iter().position(|e|e.id==id).ok_or(BalanceError::MissingChip)?;
        let e=&self.entries[index];
        if let Some(exit)=&e.departure {
            if let Some(pan)=to {
                if pan!=e.pan && Some(pan)!=exit.destination { self.room(pan,e.chip.weight)?; }
            }
            self.entries[index].departure.as_mut().unwrap().destination=to;
            return Ok(());
        }
        match to { Some(pan)=>self.transfer(id,pan), None=>self.remove(id) }
    }

    fn depart(&mut self, id: ChipId, destination: Option<Pan>) -> Result<(), BalanceError> {
        let e = self.entries.iter_mut().find(|e| e.id == id).ok_or(BalanceError::MissingChip)?;
        if e.departure.is_some() { return Err(BalanceError::Busy); }
        let initial = e.pose(self.reduced_motion).0;
        e.departure = Some(Departure { age: 0., initial, destination });
        if self.reduced_motion { self.advance(RELEASE_SECONDS); }
        Ok(())
    }

    /// UI elapsed time only. Invalid/negative dt is ignored; long pauses settle safely.
    pub fn advance(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds <= 0. { return; }
        for e in &mut self.entries {
            let duration = dynamics::duration(e.chip.kind);
            e.age = (e.age + seconds).min(duration);
            if let Some(exit) = &mut e.departure {
                exit.age = (exit.age + seconds).min(RELEASE_SECONDS + duration);
            }
        }
        let mut i = 0;
        while i < self.entries.len() {
            if let Some(exit) = &self.entries[i].departure {
                if exit.age >= RELEASE_SECONDS {
                    if let Some(pan) = exit.destination {
                        let remaining = exit.age - RELEASE_SECONDS;
                        let slot = if self.entries[i].pan == pan { self.entries[i].slot } else { self.free_slot(pan) };
                        let e = &mut self.entries[i];
                        e.pan = pan; e.slot = slot; e.age = remaining; e.departure = None;
                    } else { self.entries.remove(i); continue; }
                }
            }
            i += 1;
        }
    }

    pub fn frame(&self) -> Frame { self.frame_with_threshold(0.) }

    /// The recipient's reservation value is a counterweight, never a fifth term.
    pub fn frame_with_threshold(&self, threshold: f64) -> Frame {
        let mut totals = [0.; 2];
        let mut animated_loads = [0.; 2];
        for e in &self.entries {
            let p = e.pan.index();
            animated_loads[p] += e.chip.weight * e.pose(self.reduced_motion).0.load;
            if let Some(pan) = e.committed_pan() { totals[pan.index()] += e.chip.weight; }
        }
        let difference = (animated_loads[1] - animated_loads[0] + threshold) / WEIGHT_FOR_TILT;
        Frame { totals, animated_loads, angle: MAX_TILT_RADIANS * difference.tanh() as f32 }
    }

    pub fn is_animating(&self) -> bool {
        !self.reduced_motion && self.entries.iter()
            .any(|e| e.departure.is_some() || e.age < dynamics::duration(e.chip.kind))
    }

    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        if reduced {
            let duration = self.entries.iter().map(|e| dynamics::duration(e.chip.kind))
                .fold(0., f64::max);
            self.advance(RELEASE_SECONDS + duration);
        }
    }

    pub fn clear(&mut self) { self.entries.clear(); }

    pub fn accepts_offer(&self, offered: Pan, recipient: ChipSensitivity, threshold: f64) -> bool {
        recipient.accepts(self.entries.iter().filter_map(|e| {
            let pan = e.committed_pan()?;
            Some((e.chip.kind, if pan == offered { e.chip.weight } else { -e.chip.weight }))
        }), threshold)
    }

    pub fn chips(&self) -> impl Iterator<Item = (ChipId, Pan, &Chip)> {
        self.entries.iter().map(|e| (e.id, e.pan, &e.chip))
    }
}
