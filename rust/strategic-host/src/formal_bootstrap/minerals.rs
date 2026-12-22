use super::{AdminId, BTreeMap, InitialWorld};
use crate::formal_macro::LocalInputs;
use crate::mineral_lifecycle::{opening, MineralBook, SurveyTechnology};
use std::io;

impl InitialWorld {
    pub fn minerals(&self) -> &MineralBook {
        &self.macro_economy.minerals
    }

    pub(super) fn supports_extraction(&self, district: AdminId, good: &str, required: u64) -> bool {
        if let Some(mine) = self.minerals().get(district.index() as u16, good) {
            let sea = if good == "salt" { self.district_resources.districts[&district].sea_salt_milli } else { 0 };
            return mine.daily_limit_milli() + sea >= required;
        }
        self.macro_economy.commodity_index(good).is_some_and(|index| {
            self.district_resources.districts.get(&district)
                .is_some_and(|slot| slot.supports_working_capacity(index, required))
        })
    }

    fn survey_technology(&self, district: AdminId) -> SurveyTechnology {
        let owner = if let Some(state) = self.administration().get(district) {
            let Some(owner) = state.controlling_government_org_id.as_deref() else {
                return SurveyTechnology::default();
            };
            owner
        } else {
            // Source-only openings may have a district register without the map atlas.
            let id = &self.district_resources.districts[&district].polity;
            let governments = &self.organization_directory.governments;
            let Some(mut owner) = self.sources.polities().get(id)
                .and_then(|p| governments.for_polity(&p.runtime_id()))
                .or_else(|| self.sources.authority(id)
                    .and_then(|(p, _)| governments.for_polity(&p.runtime_id())))
            else { return SurveyTechnology::default() };
            while let Some(successor) = self.political_successor(owner) {
                owner = successor;
            }
            owner
        };
        let known = |id| self.technology_known_by(owner, id, self.clock.current_day());
        SurveyTechnology {
            triangulation_mapping: known("triangulation_mapping"),
            machine_tools: known("machine_tools"),
            ac_distribution: known("ac_distribution"),
        }
    }

    /// Called once at the real day boundary, never for market previews or bid simulations.
    pub(super) fn prepare_mineral_shifts(
        &mut self, day: i64, local: &mut BTreeMap<String, LocalInputs>,
    ) -> io::Result<()> {
        let centers = &self.administrative_market_book.as_ref().unwrap().resource_centers;
        let before = self.minerals().specie();
        for (id, good, _) in opening().iter() {
            let district = AdminId::from_pixel(id).unwrap();
            let Some(input) = centers.get(&district).and_then(|c| local.get_mut(c)) else { continue };
            let Some(hours) = input.resources.district_budget(district) else { continue };
            let start = *hours;
            let mine = self.minerals().get(id, good).unwrap();
            if mine.survey_due() {
                let tech = self.survey_technology(district);
                // A completed and fuelled steam shift can drain the survey face.
                // A blueprint, idle pump, or machinery at another pit cannot.
                let pumped = good == "coal" && self.enterprises.lines.iter().any(|(firm, line)|
                    line.plant.district_id == district && line.state.operating_id() == Some("coal_mine.steam_drainage")
                    && self.enterprises.industry_daily_batches.get(firm).is_some_and(|&n| n > 0));
                if mine.can_survey(tech, *hours, pumped) {
                    self.macro_economy.minerals.survey_at_working_pit(id, good, day, tech, hours, pumped)?;
                }
            }
            let mine = self.minerals().get(id, good).unwrap();
            if matches!(good, "gold" | "silver") {
                // Eight district hours yield 1 g gold or 20 g silver at opening grade.
                let per_hour = if good == "gold" { 125. } else { 2500. };
                let rate = per_hour / mine.hours_factor();
                let limit = mine.seam_allowance().min((*hours * rate).floor() as u64);
                let depth = mine.working_depth();
                let lot = self.finance.fund_bullion_lift(&mut self.macro_economy, &mut self.ledger,
                    &centers[&district], &format!("bullion-lift:{id}:{good}:{day}"), self.clock.snapshot().total_minutes,
                    depth, rate, limit)?;
                if lot > 0 {
                    self.macro_economy.minerals.extract(id, good, day, lot)?;
                    *hours = (*hours - lot as f64 / rate).max(0.);
                }
            }
            input.hours = (input.hours - (start - *hours)).max(0.);
            if let Some(index) = self.macro_economy.commodity_index(good) {
                input.resources.bind_mine(district, index, good, self.minerals().get(id, good).unwrap());
            }
        }
        let after = self.minerals().specie();
        self.credit_mined_specie(after[0] - before[0], after[1] - before[1])
    }
}
