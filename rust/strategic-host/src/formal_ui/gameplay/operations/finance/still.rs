use super::InitialWorld;

pub(super) fn shift(w: &InitialWorld, firm: &str) -> Vec<String> {
    if !w.still_fuel_applies(firm) || w.player_factory_operator(firm).is_none() {
        return Vec::new();
    }
    let Some(s) = w.still_fuel_shift(firm).filter(|s| s.day == w.clock().current_day()) else {
        return vec!["当班燃料未知".into()];
    };
    let origin = s.source_day.map_or_else(String::new, |d| format!("（第 {d} 日留存）"));
    vec![
        format!("第 {} 日 · 原油实投 {} 千克 · 残油实烧 {} 千克{origin}",
            s.day, s.crude_kg, s.residue_used_kg),
        format!("煤实烧 {} 千克 · 预购 {} · 现购 {}",
            s.coal_used_kg, s.coal_prepaid_kg, s.coal_spot_kg),
        format!("本班残油上限 {} 千克 · 留给次日 {} 千克", s.residue_limit_kg, s.retained_kg),
    ]
}
