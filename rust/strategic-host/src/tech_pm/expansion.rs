//! New bills share the original production catalogue checks. Each extension
//! is bound to one project, one facility group and one dated archive entry.
use super::{invalid, ProductionMethod};
use std::io;

pub(crate) struct Trial {
    pub subject: &'static str,
    pub analogue: &'static str,
    pub method: &'static str,
    pub base: &'static str,
    pub year: u16,
}

// Simulation durations follow the installed electrical equipment project and
// the chemical processing project behind the original water-bath food line.
pub(crate) const TRIALS: &[Trial] = &[
    Trial { subject: "individual_electric_drives", analogue: "electric_generators",
        method: "machine_works.individual_drives", base: "machine_works.ground", year: 1910 },
    Trial { subject: "food_canning", analogue: "chemical_processing",
        method: "preserving.metal_cans", base: "preserving.retort", year: 1900 },
    // Steel sample inspection and high-pressure chemical plant trials set
    // the simulation periods for the respective new lines.
    Trial { subject: "continuous_rolling", analogue: "crystal_analysis",
        method: "steelworks.continuous", base: "steelworks.inspected", year: 1928 },
    // Control signal pilot uses the original 140-day triode study.
    Trial { subject: "automatic_regulators", analogue: "thermionic_triode",
        method: "steelworks.regulated", base: "steelworks.continuous", year: 1936 },
    Trial { subject: "synthetic_fibres", analogue: "high_pressure_catalysis",
        method: "cotton_mill.blended", base: "cotton_mill.electric", year: 1939 },
];


pub(crate) fn trial(subject: &str) -> Option<&'static Trial> {
    TRIALS.iter().find(|t| t.subject == subject)
}

pub(super) fn append(rows: &mut Vec<ProductionMethod>) -> io::Result<()> {
    for t in TRIALS {
        let mut m = rows.iter().find(|m| m.id == t.base).cloned()
            .ok_or_else(|| invalid("missing production trial basis"))?;
        m.id = t.method.into();
        m.requires.push(t.subject.into());
        // Scenario estimates. Keep the complete reference equipment, price,
        // downtime, skill mix and saleable batch; no extra output multiplier.
        match t.subject {
            "individual_electric_drives" => {
                m.name_zh = "独立电动机精加工".into();
                m.equipment_zh = "独立电机磨床与公制量规".into();
                // Independent stops remove one of eight powered shift hours.
                // Electricity is a zero-mass service, 840 * 7/8 = 735.
                m.hours_per_worker = 7;
                m.inputs_milli.insert("electricity_service".into(), 735);
            }
            "food_canning" => {
                m.name_zh = "金属罐卷封杀菌".into();
                m.equipment_zh = "卷封机与蒸汽杀菌釜".into();
                // One 100 kg sheet lot per 5 t raw feed. The 4600 kg output
                // is net food. As for on-site cement sacks, packaging mass
                // is non-saleable residue and never enters ration inventory.
                m.inputs_milli.insert("steel".into(), 100);
                m.residue_kg += 100;
                // Mechanical seaming replaces one 100-person packing team
                // (one post in a hundredth-batch bay), retaining skilled jobs.
                m.labor.iter_mut().find(|j| j.occupation_id == "laborer")
                    .ok_or_else(|| invalid("missing packing crew"))?.workers = 340;
            }
            "continuous_rolling" => {
                m.name_zh = "连续轧板".into();
                m.equipment_zh = "钢样检验台与连轧机组".into();
                // Recover one 100 kg lot from 210 kg rejected per heat.
                // An extra powered stand uses one more inspection-line
                // electricity allowance and a quarter of its equipment.
                m.losses_milli.insert("steel".into(), 110);
                m.outputs_milli.insert("steel".into(), 7750);
                m.inputs_milli.insert("electricity_service".into(), 600);
                m.equipment_milli.insert("machinery".into(), 6000);
            }
            "automatic_regulators" => {
                m.name_zh="连续轧板炉温自动调节".into();
                m.equipment_zh="连轧机组、测温与电动调节装置".into();
                // Within a single uninterrupted heat, recover half of the
                // preceding 100 kg improvement, capped by its 110 kg reject.
                // Controller and drives use a tenth of roll equipment/power.
                m.losses_milli.insert("steel".into(),60);
                m.outputs_milli.insert("steel".into(),7800);
                m.inputs_milli.insert("electricity_service".into(),660);
                m.equipment_milli.insert("machinery".into(),6600);
            }
            "synthetic_fibres" => {
                m.name_zh = "化纤棉混纺".into();
                m.equipment_zh = "纺丝机、调湿机与混纺织机".into();
                // Equal mass substitution for one fifth of the 5 t feed.
                // The extra spinning bank uses one fifth more equipment
                // and power. Cloth and non-saleable waste stay unchanged.
                m.inputs_milli.insert("raw_cotton".into(), 4000);
                m.inputs_milli.insert("industrial_chemicals".into(), 1000);
                m.inputs_milli.insert("electricity_service".into(), 2520);
                m.equipment_milli.insert("machinery".into(), 5100);
            }
            _ => return Err(invalid("missing production trial bill")),
        }
        rows.push(m);
    }
    Ok(())
}
