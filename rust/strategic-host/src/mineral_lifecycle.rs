//! A deposit is shared by every operator of the same district and mineral.
//! Quantities are thousandths of the traded unit (tonne, or gram for bullion).
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, sync::OnceLock};

#[path = "mineral_lifecycle/opening.rs"]
mod catalogue;
#[cfg(test)]
mod tests;

pub(crate) fn market_mineral(good: &str) -> bool {
    catalogue::MINERALS.iter().any(|(key, _)| *key == good)
}

pub fn opening() -> &'static MineralBook {
    static OPENING: OnceLock<MineralBook> = OnceLock::new();
    OPENING.get_or_init(catalogue::build)
}

#[derive(Clone, Default)]
pub struct MineralBook {
    rows: BTreeMap<u16, BTreeMap<&'static str, Deposit>>,
}

#[derive(Clone)]
pub struct Deposit {
    id: String,
    name: String,
    anchor: [f64; 2],
    capacity: u64,
    opening_capacity: u64,
    shallow: u64,
    deep: u64,
    state: Stock,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Stock {
    // Last winding-gear breakdown; bounded by the number of physical deposits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    winding_failure_day: Option<i64>,
    reserve_milli: u64,
    unproven_milli: u64,
    extracted_milli: u64,
    discovered_on: Option<i64>,
    deep_surveyed_on: Option<i64>,
    last_extraction: Option<i64>,
    #[serde(default, alias = "last_extracted_milli", skip_serializing_if = "Option::is_none")]
    last_quantity_milli: Option<u64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    developed_capacity_milli: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    explicit_deep_survey: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    explicit_survey_unbuilt: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedDeposit {
    admin_id: u16,
    good: String,
    stock: Stock,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SurveyTechnology {
    pub triangulation_mapping: bool,
    pub machine_tools: bool,
    pub ac_distribution: bool,
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

impl Deposit {
    fn new(id: String, name: String, anchor: [f64; 2], good: &str, capacity: u64, opening_capacity: u64) -> Self {
        // Full-capacity years. The opening working fraction limits flow only.
        let (shallow_years, deep_years) = match good {
            "coal" | "iron_ore" | "limestone" | "salt" => (30, 45),
            "copper_ore" | "sulfur" => (20, 30),
            "crude_petroleum" | "gold" | "silver" => (15, 25),
            "nitrates" | "phosphate_guano" => (10, 15),
            _ => unreachable!("unsupported mineral"),
        };
        let shallow = capacity * 365 * shallow_years;
        let deep = capacity * 365 * deep_years;
        let reserve_milli = if opening_capacity > 0 { shallow } else { 0 };
        Self {
            id, name, anchor, capacity, opening_capacity, shallow, deep,
            state: Stock {
                winding_failure_day: None, reserve_milli, unproven_milli: shallow + deep - reserve_milli,
                extracted_milli: 0, discovered_on: (opening_capacity > 0).then_some(0),
                deep_surveyed_on: None, last_extraction: None, last_quantity_milli: None,
                developed_capacity_milli: 0,
                explicit_deep_survey: false, explicit_survey_unbuilt: false,
            },
        }
    }

    pub fn id(&self) -> &str { &self.id }
    pub fn name(&self) -> &str { &self.name }
    pub fn anchor(&self) -> [f64; 2] { self.anchor }
    pub fn capacity_milli(&self) -> u64 { self.capacity }
    pub fn opening_capacity_milli(&self) -> u64 { self.opening_capacity }
    pub fn reserve_milli(&self) -> u64 { self.state.reserve_milli }
    pub fn unproven_milli(&self) -> u64 { self.state.unproven_milli }
    pub fn extracted_milli(&self) -> u64 { self.state.extracted_milli }
    pub fn discovered(&self) -> bool { self.state.discovered_on.is_some() }
    pub fn deep_surveyed(&self) -> bool { self.state.deep_surveyed_on.is_some() }
    pub fn shallow_total_milli(&self) -> u64 { self.shallow }
    pub fn deep_total_milli(&self) -> u64 { self.deep }
    pub fn shallow_remaining_milli(&self) -> u64 { self.shallow.saturating_sub(self.state.extracted_milli) }
    pub fn deep_remaining_milli(&self) -> u64 {
        self.deep.saturating_sub(self.state.extracted_milli.saturating_sub(self.shallow))
    }
    pub fn working_capacity_milli(&self) -> u64 { self.working_capacity() }
    pub(crate) fn winding_failure_day(&self) -> Option<i64> { self.state.winding_failure_day }
    pub(crate) fn shaft_closed(&self, day: i64) -> bool {
        self.winding_failure_day().is_some_and(|at| day > at && day.saturating_sub(at) <= 3)
    }
    pub fn last_extraction_day(&self) -> Option<i64> { self.state.last_extraction }
    pub fn last_extracted_milli(&self) -> u64 { self.state.last_quantity_milli.unwrap_or(0) }
    pub fn requires_mine_founding(&self) -> bool { self.discovered() && self.working_capacity() == 0 }

    pub(crate) fn shallow_limit_milli(&self) -> u64 {
        self.daily_limit_milli().min(self.shallow.saturating_sub(self.extracted_milli()))
    }

    /// Old saves know the last extraction day but not its size.
    pub fn extraction_at(&self, day: i64) -> Option<u64> {
        match self.state.last_extraction {
            None => Some(0),
            Some(last) if day > last => Some(0),
            Some(last) if day == last => self.state.last_quantity_milli,
            Some(_) => None,
        }
    }

    pub fn working_depth(&self) -> u8 {
        if self.extracted_milli() >= self.shallow { 2 }
        else if self.extracted_milli() >= self.shallow.div_ceil(2) { 1 }
        else { 0 }
    }

    /// Pump and winding load rises continuously through the shallow workings and
    /// the deeper reserve. Use original geological quantities, not survey dates.
    pub(crate) fn lift_scale(&self) -> f64 {
        let fraction = self.extracted_milli() as f64 / self.shallow.max(1) as f64;
        if fraction <= 0.25 { 0. } else if fraction <= 0.5 { (fraction - 0.25) * 4. }
        else if fraction < 1. { 1. + (fraction - 0.5) * 4. }
        else { 3. + self.extracted_milli().saturating_sub(self.shallow) as f64 / self.deep.max(1) as f64 }
    }

    /// Stop at physical layer boundaries; higher-cost material is quoted separately.
    pub(crate) fn seam_allowance(&self) -> u64 {
        let end = match self.working_depth() {
            0 => self.shallow.div_ceil(2), 1 => self.shallow, _ => self.shallow + self.deep,
        };
        self.daily_limit_milli().min(end.saturating_sub(self.extracted_milli()))
    }

    pub fn daily_limit_milli(&self) -> u64 {
        self.working_capacity().min(self.reserve_milli())
    }

    /// Use the full geological denominator so a discovery cannot rejuvenate the grade.
    pub fn hours_factor(&self) -> f64 {
        let share = self.extracted_milli() as f64 / (self.shallow + self.deep) as f64;
        1. + 3. * share * share
    }

    pub fn survey_hours(&self) -> Option<u64> {
        if !self.discovered() { Some(240) }
        else if !self.deep_surveyed() { Some(960) }
        else { None }
    }

    pub(crate) fn survey_due(&self) -> bool {
        !self.deep_surveyed() && self.reserve_milli() <= self.shallow / 10
    }

    pub(crate) fn can_survey(&self, tech: SurveyTechnology, hours: f64, working_pump: bool) -> bool {
        tech.triangulation_mapping && tech.machine_tools && (!self.discovered() || tech.ac_distribution || working_pump)
            && hours.is_finite() && self.survey_hours().is_some_and(|cost| hours >= cost as f64)
    }

    fn valid(&self, stock: &Stock, day: i64) -> bool {
        let Some(discovered) = stock.discovered_on else {
            return self.opening_capacity == 0 && stock == &self.state;
        };
        if stock.winding_failure_day.is_some_and(|at| at <= 0 || at > day
            || stock.deep_surveyed_on.is_none_or(|survey| survey > at)
            || stock.extracted_milli <= self.shallow
            || stock.last_extraction.is_none_or(|last| last < at || (last > at && last - at <= 3)))
            || stock.developed_capacity_milli > self.capacity
            || (stock.explicit_deep_survey && stock.deep_surveyed_on.is_none())
            || (stock.explicit_survey_unbuilt
                && (self.opening_capacity > 0 || stock.developed_capacity_milli > 0))
            || !(0..=day).contains(&discovered)
            || (discovered == 0
                && self.opening_capacity == 0
                && !stock.explicit_survey_unbuilt
                && stock.developed_capacity_milli == 0)
            || (discovered > 0 && self.opening_capacity > 0)
            || stock.deep_surveyed_on.is_some_and(|d| {
                let before_discovery = if stock.explicit_deep_survey { d < discovered } else { d <= discovered };
                before_discovery || d > day
            })
            || stock.last_extraction.is_some() != (stock.extracted_milli > 0)
            || stock.last_quantity_milli.is_some_and(|q| q == 0
                || q > stock.extracted_milli || stock.last_extraction.is_none())
        { return false; }
        let limit = if stock.developed_capacity_milli > 0 {
            stock.developed_capacity_milli.max(self.opening_capacity)
        } else if self.opening_capacity > 0 {
            self.opening_capacity
        } else if stock.explicit_survey_unbuilt {
            0
        } else {
            self.capacity
        };
        if stock.last_quantity_milli.is_some_and(|q| q > limit.min(stock.extracted_milli)) {
            return false;
        }
        if let Some(last) = stock.last_extraction {
            let first = discovered.max(1);
            if last < first || last > day
                || stock.extracted_milli > limit.saturating_mul((last - first + 1) as u64)
            { return false; }
            if let Some(deep) = stock.deep_surveyed_on {
                let days = (last - deep + 1).max(0) as u64;
                if stock.extracted_milli.saturating_sub(self.shallow) > limit.saturating_mul(days) {
                    return false;
                }
            }
        }
        let hidden = if stock.deep_surveyed_on.is_some() { 0 } else { self.deep };
        stock.unproven_milli == hidden && stock.reserve_milli.checked_add(stock.extracted_milli)
            == Some(self.shallow + self.deep - hidden)
    }

    fn valid_automatic_survey(&self) -> bool {
        if self.state.explicit_deep_survey {
            return self.state.deep_surveyed_on.is_some();
        }
        let Some(deep) = self.state.deep_surveyed_on else { return true };
        let first = self.state.discovered_on.unwrap().max(1);
        let threshold = self.shallow - self.shallow / 10;
        // If the last positive lot was worked on or after the survey, at
        // least one unit of cumulative extraction cannot predate the survey.
        let later = u64::from(self.state.last_extraction.is_some_and(|last| last >= deep));
        self.extracted_milli() >= threshold + later
            && self.working_capacity().saturating_mul((deep - first) as u64) >= threshold
    }

    fn working_capacity(&self) -> u64 {
        if self.state.developed_capacity_milli > 0 {
            self.state.developed_capacity_milli
        } else if self.opening_capacity > 0 {
            self.opening_capacity
        } else if self.state.explicit_survey_unbuilt {
            0
        } else {
            self.capacity
        }
    }
}

impl MineralBook {
    pub fn get(&self, admin_id: u16, good: &str) -> Option<&Deposit> {
        self.rows.get(&admin_id)?.get(good)
    }

    pub fn district(&self, id: u16) -> impl Iterator<Item = (&'static str, &Deposit)> {
        self.rows.get(&id).into_iter().flat_map(|m| m.iter().map(|(&k,v)| (k,v)))
    }

    pub fn iter(&self) -> impl Iterator<Item = (u16, &'static str, &Deposit)> {
        self.rows.iter().flat_map(|(&id, goods)| goods.iter().map(move |(&good, mine)| (id, good, mine)))
    }

    fn site(&mut self, id: u16, good: &str) -> io::Result<&mut Deposit> {
        self.rows.get_mut(&id).and_then(|goods| goods.get_mut(good))
            .ok_or_else(|| invalid("mineral outside district catalogue"))
    }

    /// One paid operation per layer. Reject before changing the labor balance or stock.
    pub fn survey(&mut self, id: u16, good: &str, day: i64, tech: SurveyTechnology, hours: &mut f64) -> io::Result<()> {
        self.survey_at_working_pit(id, good, day, tech, hours, false)
    }

    pub(crate) fn survey_at_working_pit(&mut self, id:u16, good:&str, day:i64, tech:SurveyTechnology, hours:&mut f64, pump:bool) -> io::Result<()> {
        let mine = self.site(id, good)?;
        let cost = mine.survey_hours().ok_or_else(|| invalid("no unexplored layer"))? as f64;
        let deep = mine.discovered();
        if !mine.can_survey(tech, *hours, pump && good == "coal") || day <= 0
            || mine.state.discovered_on.is_some_and(|d| d >= day)
            || mine.state.last_extraction.is_some_and(|d| d >= day)
        { return Err(invalid("survey needs technology, time and available district labor")); }
        let revealed = if deep {
            mine.state.deep_surveyed_on = Some(day);
            mine.deep
        } else {
            mine.state.discovered_on = Some(day);
            mine.shallow
        };
        *hours -= cost;
        mine.state.unproven_milli -= revealed;
        mine.state.reserve_milli += revealed;
        Ok(())
    }

    /// Explicit player/organization prospecting command. Initial surveys reveal
    /// shallow reserves without auto-opening a mine when opening_capacity is 0;
    /// deep surveys may run prior to 90% shallow depletion and are persisted as explicit.
    pub fn survey_explicit(
        &mut self,
        id: u16,
        good: &str,
        day: i64,
        deep: bool,
        tech: SurveyTechnology,
        hours: &mut f64,
    ) -> io::Result<u64> {
        let mine = self.site(id, good)?;
        if deep {
            if !mine.discovered() || mine.deep_surveyed() {
                return Err(invalid("deep survey requires a discovered site without deep survey"));
            }
        } else if mine.discovered() {
            return Err(invalid("initial survey requires an undiscovered deposit"));
        }
        let cost = mine.survey_hours().ok_or_else(|| invalid("no unexplored layer"))? as f64;
        if !mine.can_survey(tech, *hours, false)
            || day < 0
            || mine.state.discovered_on.is_some_and(|d| d > day)
            || mine.state.last_extraction.is_some_and(|d| d > day)
        {
            return Err(invalid("survey needs technology, time and available district labor"));
        }
        let revealed = if deep {
            mine.state.deep_surveyed_on = Some(day);
            mine.state.explicit_deep_survey = true;
            mine.deep
        } else {
            mine.state.discovered_on = Some(day);
            if mine.opening_capacity == 0 && mine.state.developed_capacity_milli == 0 {
                mine.state.explicit_survey_unbuilt = true;
            }
            mine.shallow
        };
        *hours -= cost;
        mine.state.unproven_milli -= revealed;
        mine.state.reserve_milli += revealed;
        Ok(revealed)
    }

    /// Commission or expand a discovered deposit up to its physical capacity ceiling.
    pub fn found_or_expand_mine(
        &mut self,
        id: u16,
        good: &str,
        target_capacity_milli: Option<u64>,
    ) -> io::Result<u64> {
        let mine = self.site(id, good)?;
        if !mine.discovered() || mine.reserve_milli() == 0 {
            return Err(invalid("mine founding requires discovered remaining reserves"));
        }
        let current = mine.working_capacity();
        let target = target_capacity_milli.unwrap_or(mine.capacity);
        if target <= current || target > mine.capacity {
            return Err(invalid("target mine capacity must exceed current capacity within geological limit"));
        }
        mine.state.developed_capacity_milli = target;
        mine.state.explicit_survey_unbuilt = false;
        Ok(target - current)
    }

    /// Commit the combined physical lot once, after operators have allocated their hours.
    pub fn extract(&mut self, id: u16, good: &str, day: i64, quantity_milli: u64) -> io::Result<()> {
        let mine = self.site(id, good)?;
        if day <= 0 || mine.shaft_closed(day) || quantity_milli == 0 || quantity_milli > mine.seam_allowance()
            || mine.state.last_extraction.is_some_and(|d| d >= day)
            || mine.state.discovered_on.is_none_or(|d| d > day)
            || mine.state.deep_surveyed_on.is_some_and(|d| d > day)
        { return Err(invalid("invalid or repeated mineral settlement")); }
        mine.state.last_extraction = Some(day);
        mine.state.last_quantity_milli = Some(quantity_milli);
        // Heavy cyclic loading on an underground winding plant. Use cumulative
        // ore actually lifted, not the calendar, exploration or a risk forecast.
        // Only a heavily loaded shift crossing a wear band can put the shaft out.
        let wear_band = mine.capacity_milli().saturating_mul(180).max(1);
        let lifted = mine.extracted_milli().saturating_sub(mine.shallow);
        if matches!(good, "coal" | "iron_ore" | "copper_ore" | "gold" | "silver")
            && mine.working_depth() == 2 && mine.deep_surveyed()
            && quantity_milli >= mine.working_capacity().div_ceil(2)
            && lifted / wear_band < lifted.saturating_add(quantity_milli) / wear_band
        {
            mine.state.winding_failure_day = Some(day);
        }
        mine.state.extracted_milli += quantity_milli;
        mine.state.reserve_milli -= quantity_milli;
        Ok(())
    }

    pub fn snapshot(&self) -> Vec<SavedDeposit> {
        self.iter().map(|(admin_id, good, mine)| SavedDeposit {
            admin_id, good: good.to_owned(), stock: mine.state.clone(),
        }).collect()
    }

    pub fn restore(saved: Vec<SavedDeposit>, day: i64) -> io::Result<Self> {
        let mut book = opening().clone();
        let mut rows = saved.into_iter();
        for (&admin, goods) in &mut book.rows {
            for (&good, mine) in goods {
                let row = rows.next().ok_or_else(|| invalid("missing deposit"))?;
                if row.admin_id != admin || row.good != good || !mine.valid(&row.stock, day) {
                    return Err(invalid("invalid deposit identity, date or mass balance"));
                }
                mine.state = row.stock;
            }
        }
        if rows.next().is_some() { return Err(invalid("unexpected deposit")); }
        Ok(book)
    }

    // The formal host orders deep surveys only after 90% of shallow ore is gone.
    // Independent callers may choose to pay earlier.
    pub(crate) fn restore_formal(saved: Vec<SavedDeposit>, day: i64) -> io::Result<Self> {
        let book = Self::restore(saved, day)?;
        if book.iter().any(|(_, _, mine)| !mine.valid_automatic_survey()) {
            return Err(invalid("deep survey predates shallow depletion threshold"));
        }
        Ok(book)
    }

    /// Cumulative dealer credits. Fractional value stays in the mine's physical total.
    pub fn specie(&self) -> [i64; 2] {
        let mut total = [0, 0];
        for goods in self.rows.values() {
            for (i, (good, mass)) in [("gold", 10_000), ("silver", 200_000)].into_iter().enumerate() {
                if let Some(mine) = goods.get(good) {
                    total[i] += (mine.extracted_milli() / mass) as i64;
                }
            }
        }
        total
    }
}
