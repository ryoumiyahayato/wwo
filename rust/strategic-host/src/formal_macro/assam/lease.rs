//! Namdang, not an oil-company asset. Assam Administration 1901–02
//! §328 reports 22,871 tons in 1900–01 and no tonnage royalty here.
//! That figure checks the scale only. Assam Administration 1899–1900
//! §251 and p.118 report Rs 366 surface rent company-wide. Namdang's
//! share is unknown. The tonnage exemption does not waive surface rent.
//! The 1901 Engineering & Mining Journal (Jan 26, p.116) reports about
//! 400 miners. No census worker, cash or saleable coal is created.
use crate::formal_save::invalid;
use serde::{Deserialize, Serialize};
use std::io;

pub(crate) const FIRM: &str = "firm:art_namdang";
pub(crate) const CREW: i64 = 257 + 39 + 5;
pub(crate) const LOT_KG: i64 = 8_333;
const LOTS: u16 = 365;

impl crate::formal_macro::MacroEconomy {
    pub(crate) fn namdang_order(&self, cover: f64) -> bool {
        let Some(node) = self.local.get(super::CENTER) else { return false };
        self.inputs.industry_namdang && self.last_settlement_hour() > 0
            && node.funded_daily_orders("coal") >= cover + node.bulk_inventory("coal")
                + self.committed_output(super::CENTER, "coal") + LOT_KG as f64 / 1000.
    }
}

// Published colliery location, not a surveyed 1900 portal. Use the existing
// town point and land check. This allocates no traffic on the railway.
// https://www.jetir.org/papers/JETIRA006133.pdf#page=1
// Namdang 27°15′9.2″ N, 95°41′41.9″ E. Actual haul length is unknown.
pub(crate) const COLLIERY: [f64; 2] = [95.694972, 27.252556];

// Only a finite set of shifts is evidenced. The balance is a ceiling on
// future working, not recoverable mass, warehouse stock or an annual grant.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MakumLease {
    worked: u16,
    last_day: Option<i64>,
}

impl MakumLease {
    pub(crate) fn available(&self, day: i64) -> bool {
        day > 0 && self.worked < LOTS && self.last_day.is_none_or(|last| last < day)
    }

    pub(crate) fn settle(&mut self, day: i64, mined_kg: u64) -> io::Result<()> {
        if !self.available(day) || mined_kg != LOT_KG as u64 {
            return Err(invalid("invalid or repeated Namdang lift"));
        }
        self.worked += 1;
        self.last_day = Some(day);
        Ok(())
    }

    pub(crate) fn valid(&self, day: i64, off_shelf_tonnes: f64) -> bool {
        let lifted = i64::from(self.worked) * LOT_KG;
        self.worked <= LOTS && day >= 0 && off_shelf_tonnes.is_finite() && off_shelf_tonnes >= 0.
            && off_shelf_tonnes * 1000. <= lifted as f64 + 1e-6
            && match self.last_day {
                None => self.worked == 0,
                Some(last) => self.worked > 0 && i64::from(self.worked) <= last && last <= day,
            }
    }

    pub(crate) fn reconciles(&self, closed_day: i64, cumulative: i64, today: i64) -> bool {
        cumulative == i64::from(self.worked)
            && today == i64::from(self.last_day == Some(closed_day))
    }

    pub(crate) fn note(&self) -> String {
        format!("南当矿累计开工 {} 班，采煤 {} 千克，现工作面还可开 {} 班。每班须实雇 {CREW} 人，原煤另付车运到站。南当免按吨征费，地租未见单矿分额。",
            self.worked, i64::from(self.worked) * LOT_KG, LOTS.saturating_sub(self.worked))
    }
}
