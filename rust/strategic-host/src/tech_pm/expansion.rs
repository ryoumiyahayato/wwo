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
            _ => return Err(invalid("missing production trial bill")),
        }
        rows.push(m);
    }
    Ok(())
}
