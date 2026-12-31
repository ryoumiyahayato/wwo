//! A production receipt is a dated observation at one physical line. Only
//! separated observations of the same subject can establish independent use.
use super::{exchange::{shift_present, ShiftSeal}, invalid, InitialWorld, MINUTES_PER_DAY};
use crate::tech_pm::ProductionMethod;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

// Simulation rule: one discovery and four acceptance shifts, spread over
// at least the catalogued study duration. No mastery flag or daily journal.
const OBSERVATIONS: usize = 5;

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Practice(BTreeMap<String, BTreeMap<String, Vec<ShiftSeal>>>);

impl Practice {
    pub(super) fn empty(&self) -> bool { self.0.is_empty() }

    pub(super) fn mastered(&self, owner: &str, subject: &str, day: i64) -> bool {
        self.0.get(owner).and_then(|topics| topics.get(subject))
            .is_some_and(|samples| samples.len() == OBSERVATIONS
                && i64::from(samples[OBSERVATIONS - 1].day) <= day)
    }

    pub(super) fn observations(&self, owner: &str) -> impl Iterator<Item = (&str, &[ShiftSeal])> {
        self.0.get(owner).into_iter().flat_map(|rows| rows.iter())
            .map(|(id, seals)| (id.as_str(), seals.as_slice()))
    }

    pub(super) fn receipts(&self) -> impl Iterator<Item = String> + '_ {
        self.0.values().flat_map(|topics| topics.values().flatten().map(|s| s.receipt.clone()))
    }
}

fn rolling_dependency(recipe:&str,id:&str)->bool {
    recipe=="steelworks" && matches!(id,"individual_electric_drives"|"automatic_regulators")
}

fn requires_payroll(recipe:&str,id:&str)->bool {
    matches!(id,"continuous_rolling"|"synthetic_fibres") || rolling_dependency(recipe,id)
}

// These links describe what the *working* process can teach. The downstream
// method need not be installed. A parts purchase is never an observation.
pub(super) fn subjects(method: &ProductionMethod) -> &'static [&'static str] {
    let consumes = |id: &str| method.inputs_milli.get(id).is_some_and(|&n| n > 0);
    let makes = |id: &str| method.outputs_milli.get(id).is_some_and(|&n| n > 0);
    let draws = |id: &str| method.source_kg.get(id).is_some_and(|&kg| kg > 0);
    if method.crew() == 0 || method.hours_per_worker == 0 { return &[]; }
    match method.recipe.as_str() {
        "oil_refinery" if consumes("crude_petroleum") && makes("kerosene") && makes("industrial_chemicals") =>
            &["petroleum_distillation", "refinery_cracking", "chemical_processing"],
        "machine_works" if consumes("steel") && consumes("copper") && makes("machinery") =>
            if consumes("electricity_service") {
                &["metric_standards", "abrasive_wheels", "gauge_blocks", "individual_electric_drives",
                  "self_aligning_bearings", "moving_assembly"]
            } else {
                &["metric_standards", "abrasive_wheels", "gauge_blocks", "self_aligning_bearings"]
            },
        "steelworks" if method.id=="steelworks.continuous" && consumes("electricity_service")
            && consumes("pig_iron") && consumes("coal") && makes("steel")
            && method.losses_milli.get("steel").is_some_and(|&n|n>0) =>
            &["ironworks","foundry_reference_samples","metric_standards","individual_electric_drives","automatic_regulators"],
        "steelworks" if method.id=="steelworks.inspected" && consumes("electricity_service")
            && consumes("pig_iron") && consumes("coal") && makes("steel")
            && method.losses_milli.get("steel").is_some_and(|&n|n>0) =>
            &["ironworks","foundry_reference_samples","metric_standards","continuous_rolling"],
        "steelworks" if consumes("pig_iron") && makes("steel") =>
            &["ironworks", "foundry_reference_samples", "metric_standards"],
        "railway_works" if consumes("steel") && makes("railway_equipment") =>
            &["machine_tools", "metric_standards", "rail_air_brakes"],
        // Inspection and tooling at a manufacturer do not qualify a government for weapons trials.
        "arms_factory" if consumes("steel") && consumes("machinery") && makes("small_arms") =>
            &["metric_standards", "gauge_blocks", "machine_tools", "abrasive_wheels"],
        "farm_wheat" if draws("field") && makes("wheat") =>
            &["field_trials", "seed_testing", "grain_grading", "mechanical_reaping", "early_wheat", "soil_survey"],
        "farm_maize" if draws("field") && makes("maize") =>
            &["field_trials", "seed_testing", "mendelian_breeding", "double_cross_maize"],
        "cotton_plantation" if draws("field") && makes("raw_cotton") =>
            &["field_trials", "seed_testing", "soil_survey"],
        "farm_livestock" if draws("pasture") && makes("milk") =>
            &["butterfat_testing", "milk_hygiene", "cream_separator"],
        "farm_livestock" if draws("pasture") && consumes("maize") && makes("meat") =>
            &["meat_inspection"],
        "preserving" if consumes("meat") && consumes("fish") && consumes("salt") && consumes("coal")
            && makes("preserved_food") => &["meat_inspection", "food_canning", "chemical_processing"],
        "meat_processing" if consumes("livestock") && consumes("salt") && makes("meat") =>
            &["meat_inspection", "metric_standards"],
        "flour_mill" if consumes("wheat") && makes("flour") => &["grain_grading", "metric_standards"],
        "thermal_power" if (consumes("coal") || consumes("crude_petroleum")) && makes("electricity_service") =>
            &["electric_generators", "ac_distribution", "turbine_generation"],
        "chemical_works" if consumes("phosphate_guano") && consumes("sulfur") && makes("industrial_chemicals") =>
            &["chemical_processing", "superphosphate", "process_air_control"],
        "chemical_works" if consumes("coal") && (consumes("salt") || draws("air_water")) && makes("industrial_chemicals") =>
            &["chemical_processing", "process_air_control"],
        "paper_mill" if consumes("paper_pulp") && consumes("industrial_chemicals") && makes("paper") =>
            &["process_air_control", "chemical_processing", "metric_standards"],
        "cotton_mill" if method.id=="cotton_mill.electric" && consumes("electricity_service")
            && consumes("raw_cotton") && makes("cotton_cloth") =>
            &["process_air_control","metric_standards","self_aligning_bearings","synthetic_fibres"],
        "cotton_mill" if consumes("raw_cotton") && makes("cotton_cloth") =>
            &["process_air_control", "metric_standards", "self_aligning_bearings"],
        "wool_mill" if consumes("wool") && makes("wool_cloth") =>
            &["self_aligning_bearings", "metric_standards", "process_air_control"],
        "copper_mine" if draws("deposit") && makes("copper_ore") =>
            &["froth_flotation", "metric_standards"],
        "coal_mine" if draws("deposit") && makes("coal") => &["metric_standards", "process_air_control"],
        "iron_mine" if draws("deposit") && makes("iron_ore") => &["metric_standards", "froth_flotation"],
        "blast_furnace" if consumes("iron_ore") && consumes("coke") && makes("pig_iron") =>
            &["ironworks", "foundry_reference_samples", "process_air_control"],
        "copper_smelter" if consumes("copper_ore") && consumes("coal") && makes("copper") =>
            &["foundry_reference_samples", "metric_standards"],
        "cement_works" if consumes("limestone") && consumes("coal") && makes("cement") =>
            &["electrostatic_collection", "process_air_control"],
        _ => &[],
    }
}

fn spacing(days: u16) -> u32 {
    u32::from(days).div_ceil(OBSERVATIONS as u32 - 1)
}

fn due(samples: &[ShiftSeal], day: u32, days: u16, staff: i64, comparison: bool) -> bool {
    if samples.len() >= OBSERVATIONS || staff < 2 { return false; }
    // A small shift needs additional repetition before sampling. The fixed
    // minimum distance is independent of any transient headcount on restore.
    let gap = spacing(days);
    let extra = if comparison { 0 } else if staff < 10 { gap } else if staff < 100 { gap.div_ceil(2) } else { 0 };
    samples.last().is_none_or(|s| day.saturating_sub(s.day) >= gap + extra)
}

impl InitialWorld {
    pub(super) fn rolling_practice_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.technology_v2.practice.0.iter().flat_map(move |(owner,topics)|{
            topics.iter().filter_map(move |(id,seals)|{
                if !matches!(id.as_str(),"individual_electric_drives"|"automatic_regulators") {return None;}
                let firm=self.organization(owner)?.firm.as_deref()?;
                let plant=&self.enterprises.lines.get(firm)?.plant;
                rolling_dependency(&plant.recipe,id).then(||seals.iter().map(move |s|
                    format!("private-wage:{}:{}",plant.site(),(i64::from(s.day)-1)*MINUTES_PER_DAY)))
            }).flatten()
        })
    }

    fn rolling_practice_pair(&self,p:&crate::formal_enterprise::IndustrialPlant,day:i64,live:bool)->bool {
        // Both shifts must already have had access to the continuous mill.
        // The cross-recipe motor trial exists only for the regulated line.
        day>=2 && crate::calendar::date_at_day(day-1).0>=1936
            && self.technology_known_by(&p.organization(),"continuous_rolling",day-2)
            && self.paid_rolling_pair(p,day,live)
    }

    pub(super) fn pending_industrial_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        let Some(samples)=self.technology_v2.practice.0.get(owner).and_then(|r|r.get(id))
            .filter(|v|v.len()+1==OBSERVATIONS) else {return false};
        let Some(firm)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        let Some(line)=self.enterprises.lines.get(firm) else {return false};
        let Some(method)=line.plant.method.as_deref() else {return false};
        let Some(staff)=self.staffed_technology_shift(firm) else {return false};
        if staff<2 || line.state.operating_id()!=Some(method.id.as_str()) || !subjects(method).contains(&id)
            || rolling_dependency(&line.plant.recipe,id) && (!self.extension_practice_site(owner,"automatic_regulators")
                || !samples.iter().all(|s|self.rolling_practice_pair(&line.plant,i64::from(s.day),true)))
            || !samples.iter().all(|s|shift_present(&self.ledger,&line.plant,s.day,&s.receipt)
                && !self.ledger.disputed(&s.receipt)) {return false;}
        u32::try_from(day).is_ok_and(|now|!due(samples,now,self.technologies()[id].research_days,staff,false))
    }

    fn practice_prerequisites(&self, owner: &str, subject: &str, day: u32) -> bool {
        // The preceding shift cannot use knowledge acquired at its close.
        let start = i64::from(day) - 1;
        start >= 0 && self.technologies().get(subject).is_some_and(|row|
            i64::from(row.available_from) <= crate::calendar::date_at_day(start).0
            && row.prerequisites.iter().all(|id| self.technology_known_by(owner, id, start)))
    }

    pub(super) fn observe_industrial_practice(&mut self, day: u32, contacts: &super::contacts::Contacts) {
        if day == 0 || self.technology_v2.last_closed_day.is_some_and(|d| d >= day) { return; }
        let minute = i64::from(day) * MINUTES_PER_DAY;
        for (firm, &batches) in &self.enterprises.industry_daily_batches {
            let Some(line) = self.enterprises.lines.get(firm) else { continue };
            let plant = &line.plant;
            let Some(method) = plant.method.as_deref() else { continue };
            let topics = subjects(method);
            if topics.is_empty() || batches <= 0 || line.state.operating_id() != Some(method.id.as_str()) {
                continue;
            }
            let Some(staff) = self.staffed_technology_shift(firm) else { continue };

            let owner = plant.organization();
            let existing = self.technology_v2.practice.0.get(&owner);
            if existing.is_some_and(|rows| rows.values().any(|s| s.last().is_some_and(|v| v.day >= day))) {
                continue;
            }
            let wage=format!("private-wage:{}:{minute}",plant.site());
            let Some(&subject) = topics.iter().filter(|&&id| {
                let samples = existing.and_then(|rows| rows.get(id)).map_or(&[][..], Vec::as_slice);
                !(id=="metric_standards" && self.technology_v2.comparisons.observations(&owner).is_some())
                    && due(samples, day, self.technologies()[id].research_days, staff, contacts.supports(&owner, id))
                    && !self.technology_known_by(&owner, id, i64::from(day))
                    && self.research_committed_from(&owner, id).is_none()
                    && self.practice_prerequisites(&owner, id, day)
                    && (!requires_payroll(&plant.recipe,id) || !self.ledger.disputed(&wage)
                        && shift_present(&self.ledger,plant,day,&wage)
                        && if rolling_dependency(&plant.recipe,id) {
                            self.rolling_practice_pair(plant,i64::from(day),true)
                                && self.extension_practice_site(&owner,"automatic_regulators")
                        } else {self.extension_practice_site(&owner,id)})
            }).min_by_key(|&&id| !contacts.supports(&owner, id)) else { continue };
            if !self.organization_operating(&owner)
                || !self.industrial_shift_principal(plant).is_some_and(|(operator, payer)|
                    operator == owner && payer == *firm) { continue; }
            let candidates = [plant.production_payment_reference(minute),wage.clone()];
            let Some(receipt) = candidates.into_iter().find(|r| (!requires_payroll(&plant.recipe,subject) || r==&wage)
                && !self.ledger.disputed(r) && shift_present(&self.ledger, plant, day, r))
                else { continue };
            self.technology_v2.practice.0.entry(owner).or_default().entry(subject.to_owned())
                .or_default().push(ShiftSeal { day, receipt });
        }
    }

    // Called after restoring paid research: a study may require a prior
    // practice result and practice may in turn depend on an earlier study.
    pub(in crate::formal_bootstrap) fn validate_industrial_practice(&self) -> io::Result<()> {
        for (owner, topics) in &self.technology_v2.practice.0 {
            let firm = self.organization(owner).and_then(|o| o.firm.as_deref())
                .ok_or_else(|| invalid("missing practice owner"))?;
            let line = self.enterprises.lines.get(firm).ok_or_else(|| invalid("missing practice line"))?;
            let plant = &line.plant;
            if topics.is_empty() || plant.organization() != *owner || line.state.key() != plant.site() {
                return Err(invalid("invalid practice owner or facility"));
            }
            let mut used = BTreeSet::new();
            for (id, samples) in topics {
                let row = self.technologies().get(id).ok_or_else(|| invalid("unknown practice subject"))?;
                let committed = self.research_committed_from(owner, id);
                if samples.is_empty() || samples.len() > OBSERVATIONS
                    || samples.len() == OBSERVATIONS && committed.is_some()
                    || samples.windows(2).any(|s| s[1].day.saturating_sub(s[0].day) < spacing(row.research_days))
                {
                    return Err(invalid("invalid practice sampling interval"));
                }
                for s in samples {
                    let day = i64::from(s.day);
                    if self.technology_known_by(owner, id, day - 1)
                        || committed.is_some_and(|start| start < day)
                        || !used.insert(s.day) || self.technology_v2.last_closed_day.is_none_or(|d| s.day > d)
                        || !self.practice_prerequisites(owner, id, s.day)
                        || line.method_on(day).is_none_or(|m| !subjects(m).contains(&id.as_str()))
                        || rolling_dependency(&plant.recipe,id) && !self.rolling_practice_pair(plant,day,false)
                        || requires_payroll(&plant.recipe,id) && s.receipt!=format!("private-wage:{}:{}",plant.site(),day*MINUTES_PER_DAY)
                        || !shift_present(&self.ledger, plant, s.day, &s.receipt)
                    {
                        return Err(invalid("unbacked industrial practice shift"));
                    }
                }
            }
            if self.enterprises.industry_batches.as_ref().and_then(|r| r.get(firm))
                .is_none_or(|&n| n < used.len() as i64)
            {
                return Err(invalid("practice exceeds settled production"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn tech_practice_method_inputs_spacing_and_dated_mastery() -> io::Result<()> {
        let catalog = crate::tech_pm::catalog();
        let mut refinery = catalog.method("oil_refinery")?.clone();
        assert!(subjects(&refinery).contains(&"refinery_cracking"));
        refinery.inputs_milli.remove("crude_petroleum");
        assert!(subjects(&refinery).is_empty());
        assert!(subjects(catalog.method("steelworks")?).contains(&"foundry_reference_samples"));
        assert!(subjects(catalog.method("machine_works")?).contains(&"abrasive_wheels"));
        let mut mine = catalog.method("coal_mine")?.clone();
        assert!(subjects(&mine).contains(&"metric_standards"));
        mine.source_kg.remove("deposit");
        assert!(subjects(&mine).is_empty());
        let mut cannery = catalog.method("preserving")?.clone();
        assert!(subjects(&cannery).contains(&"food_canning"));
        cannery.outputs_milli.clear();
        assert!(subjects(&cannery).is_empty());
        assert!(!subjects(catalog.method("machine_works")?).contains(&"individual_electric_drives"));
        assert!(!subjects(catalog.method("machine_works")?).contains(&"machine_tools"));
        assert!(subjects(catalog.method("machine_works.ground")?).contains(&"individual_electric_drives"));
        assert!(!subjects(catalog.method("arms_factory")?).contains(&"service_rifles"));

        // Unit-test the sampling schedule alone. These labels cannot pass
        // native restoration without matching paid shifts.
        let mut practice = Practice::default();
        let series = practice.0.entry("shop".into()).or_default().entry("topic".into()).or_default();
        for day in [1, 51, 101, 151, 201] {
            assert!(due(series, day, 200, 100, false));
            if day > 1 {
                assert!(!due(series, day - 1, 200, 100, false));
                assert!(!due(series, day, 200, 9, false));
            }
            series.push(ShiftSeal { day, receipt: format!("fixture:{day}") });
        }
        assert!(!due(series, 301, 200, 100, false));
        assert!(!practice.mastered("shop", "topic", 200));
        assert!(practice.mastered("shop", "topic", 201));
        assert!(!practice.mastered("other", "topic", 201));
        Ok(())
    }

    #[test]
    fn tech_contact_small_shift_schedule_respects_minimum_duration() {
        let mut contacts = super::super::contacts::Contacts::default();
        contacts.measured("host_shop");
        let supported = |org| contacts.supports(org, "metric_standards");
        let mut samples = vec![ShiftSeal { day: 1, receipt: "first".into() }];
        for day in [51, 101, 151, 201] {
            assert!(!due(&samples, day, 200, 9, supported("other")));
            assert!(!due(&samples, day - 1, 200, 9, supported("host_shop")));
            assert!(!due(&samples, day, 200, 1, supported("host_shop")));
            assert!(due(&samples, day, 200, 9, supported("host_shop")));
            samples.push(ShiftSeal { day, receipt: format!("shift:{day}") });
        }
        assert!(!due(&samples, 251, 200, 9, supported("host_shop")));
    }

    #[test]
    fn tech_practice_paid_shift_retention_and_replay() -> io::Result<()> {
        let mut w = WorldBootstrap::load()?.create("german_empire")?;
        assert!(!w.practice_prerequisites("organization:standard_oil_nj", "refinery_cracking", 1));
        assert!(!w.practice_prerequisites("organization:foochoo_arsenal", "abrasive_wheels", 1));
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        let mut local = w.local_economic_inputs(&BTreeMap::new());
        w.settle_industrial_plants(w.clock, &mut local)?;
        let before = w.ledger.cash_conservation();
        w.observe_industrial_practice(1, &Default::default());
        let samples: Vec<_> = w.technology_v2.practice.receipts().collect();
        assert!(!samples.is_empty(), "at least one paid opening shift should qualify");
        assert!(samples.iter().all(|id| w.workshop_license_receipts().any(|key| key == *id)));
        w.observe_industrial_practice(1, &Default::default());
        assert_eq!(samples, w.technology_v2.practice.receipts().collect::<Vec<_>>());
        assert_eq!(before, w.ledger.cash_conservation());
        w.technology_v2.last_closed_day = Some(1);
        w.validate_industrial_practice()?;
        let rows = w.technology_v2.practice.0.values_mut().next().unwrap();
        let first = rows.values_mut().next().unwrap();
        first[0].receipt.push_str(":wrong-site");
        assert!(w.validate_industrial_practice().is_err());
        Ok(())
    }
}
