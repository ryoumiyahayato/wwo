//! Physical field dressings and reservoir service allocated to one surveyed cereal plot.
//! Quantities expire in the field. They cannot be sold, carried as food or harvested off-season.
use serde::{Deserialize, Serialize};
pub(crate) mod seed;

pub(crate) const CEREALS: [&str; 4] = ["wheat", "rye", "rice", "maize"];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldOrder {
    #[serde(default)]
    pub(crate) local_trials:bool,
    pub(crate) owner: String,
    pub(crate) signer: String,
    pub(crate) center: String,
    pub(crate) crop: u8,
    pub(crate) signed_day: i64,
    pub(crate) cap: i64,
}

// A single experimental plot per sponsor and subject. Keep its original
// catchment, even if political control of the district subsequently changes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldStudy {
    pub(crate) center: String,
    pub(crate) plot: crate::administrative::AdminId,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(crate) contact: Option<FieldContact>,
    pub(crate) samples: Vec<FieldSample>,
}

// A former operator's actual shift on this plot. The wage leg identifies
// the original public payer even after another shift replaces the live bill.
#[derive(Clone,Copy,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldContact {
    pub(crate) day: i64,
    pub(crate) kg: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldSample {
    pub(crate) day: i64,
    pub(crate) harvested_kg: u32,
    #[serde(default)]
    pub(crate) retained_kg: u32,
    #[serde(default)]
    pub(crate) drive: i64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Term {
    start: i64,
    quantity: u32,
    days: u16,
}

impl Term {
    fn valid(self, day: i64, span: u16) -> bool {
        (0..=day).contains(&self.start) && self.quantity <= 10_000
            && (self.days == span || self.days == 0 && self.quantity == 0)
    }
    fn remaining(self, day: i64) -> u32 {
        let n = i64::from(self.days);
        let left = (n - day.saturating_sub(self.start)).clamp(0, n);
        if n == 0 { 0 } else { (i64::from(self.quantity) * left * (left+1) / (n*(n+1))) as u32 }
    }
    pub(crate) fn daily(self, day: i64) -> f64 {
        f64::from(self.remaining(day).saturating_sub(self.remaining(day+1)))
    }
    pub(crate) fn add(&mut self, day: i64, units: u32, days: u16, limit: u32) {
        if units > 0 {
            *self = Self { start: day, quantity: self.remaining(day).saturating_add(units).min(limit), days };
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Field {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(crate) sow_review:Option<i64>,
    #[serde(skip)]
    pub(crate) before_grams:u32,
    #[serde(skip)]
    pub(crate) control_grams:u32,
    // Transient between preparation and settlement of the same shift.
    #[serde(skip)]
    pub(crate) harvested_kg: u32,
    #[serde(skip)]
    pub(crate) trial_grams: u32,
    #[serde(skip)]
    pub(crate) retained_kg: u32,
    #[serde(skip_serializing_if = "FieldProjects::empty")]
    pub(crate) projects: FieldProjects,
    pub(crate) crop: u8,
    pub(crate) reviewed: i64,
    pub(crate) stage: u8,
    pub(crate) private_works: bool,
    pub(crate) stored_m3: u32,
    pub(crate) soil: Term,  // incremental grain kg supported over the nutrient residence time
    pub(crate) water: Term, // cubic metres released from a metered reservoir
}

impl Field {
    pub(crate) fn valid(self, day: i64) -> bool {
        self.reviewed > 0 && self.reviewed <= day && self.crop < 4 && self.stage <= 3
            && self.sow_review.is_none_or(|s|(1..=self.reviewed).contains(&s)
                && self.stage==3 && !self.private_works && matches!(self.crop,0|3))
            && (self.projects.empty() || self.stage == 3 && !self.private_works && self.projects.valid(self.reviewed))
            && self.stored_m3 <= 2_000 && (self.stage == 3 || self.stored_m3 == 0 && self.water.quantity == 0)
            && self.soil.valid(self.reviewed,112) && self.water.valid(self.reviewed,56)
    }
}

// One retained invoice date per active operation, on the existing plot.
// A zero date never authorizes any use, including on older saves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct FieldProjects {
    pub tractor: i64,
    pub hitch: i64,
    pub tractor_shift: i64,
    pub drying: i64,
    pub combine: i64,
    pub dried_kg: u32,
    pub combined_kg: u32,
    pub ditch: i64,
    pub maintained: i64,
    pub rest: i64,
    pub returned: i64,
    pub analysis: i64,
}

impl FieldProjects {
    fn empty(&self) -> bool { *self == Self::default() }
    fn valid(self, day: i64) -> bool {
        self.bills().iter().all(|(_, d)| (0..=day).contains(d))
            && self.dried_kg <= 1000 && (self.dried_kg == 0 || self.drying > 0)
            && self.combined_kg <= 1000 && (self.combined_kg == 0 || self.combine > 0)
            && (self.tractor == 0 && self.hitch == 0 && self.tractor_shift == 0
                || self.tractor > 0 && self.ditch > 0 && self.tractor - self.ditch >= 28
                    && self.tractor_shift >= self.tractor && self.tractor_shift <= self.maintained
                    && self.tractor_shift <= self.analysis
                    && (self.hitch == 0 || self.hitch - self.tractor >= 28 && self.hitch <= self.tractor_shift))
            && (self.maintained == 0 || self.ditch > 0 && self.maintained - self.ditch >= 28)
            && (self.returned == 0 || self.rest > 0 && (112..=420).contains(&(self.returned - self.rest)))
            && (self.analysis == 0 || self.analysis != self.returned)
    }

    pub(crate) fn bills(self) -> [(&'static str, i64); 10] {
        // A combined invoice proves both passes. Keep installation and
        // coupling invoices even after later shifts replace their dates.
        let single = |day| if day == self.tractor_shift {0} else {day};
        let later = if [self.tractor,self.hitch].contains(&self.tractor_shift) {0} else {self.tractor_shift};
        [("tractor",self.tractor), ("hitch",self.hitch), ("passes",later),
            ("drying", self.drying), ("combine", self.combine), ("ditch", self.ditch),
            ("clear", single(self.maintained)), ("rest", self.rest),
            ("return", self.returned), ("analysis", single(self.analysis))]
    }

    pub(crate) fn effect(self, day: i64, plot: f64, flood_loss: f64) -> f64 {
        // Simulation bounds: a maintained ditch saves at most one third of
        // the measured flood deficit. A cover strip displaces one tenth of
        // this plot's cereal for exactly one review, never the whole district.
        let active = |start| start > 0 && (0..28).contains(&(day - start));
        let drained = if active(self.maintained) { flood_loss / 3. } else { 0. };
        drained - if active(self.rest) { (plot + drained) / 10. } else { 0. }
    }
}
#[cfg(test)]
#[test]
fn tech_field_drainage_and_cover_strip_are_bounded() {
    let mut p = FieldProjects { ditch: 1, ..Default::default() };
    assert_eq!(p.effect(29, 30., 12.), 0.);
    p.maintained = 29;
    assert_eq!(p.effect(29, 30., 12.), 4.);
    assert_eq!(p.effect(57, 30., 12.), 0.);
    p.rest = 57;
    assert_eq!(p.effect(57, 30., 0.), -3.);
    p.returned = 85;
    assert!(!p.valid(85));
    p.returned = 225;
    assert!(p.valid(225));
    assert!(!Field { reviewed: 225, stage: 3, private_works: true, projects: p, ..Default::default() }.valid(225));
}
