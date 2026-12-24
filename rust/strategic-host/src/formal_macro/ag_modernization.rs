//! Physical field dressings and reservoir service allocated to one surveyed cereal plot.
//! Quantities expire in the field. They cannot be sold, carried as food or harvested off-season.
use serde::{Deserialize, Serialize};

pub(crate) const CEREALS: [&str; 4] = ["wheat", "rye", "rice", "maize"];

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
            && self.stored_m3 <= 2_000 && (self.stage == 3 || self.stored_m3 == 0 && self.water.quantity == 0)
            && self.soil.valid(self.reviewed,112) && self.water.valid(self.reviewed,56)
    }
}
