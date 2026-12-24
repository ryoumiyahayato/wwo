//! Net calorific values (MJ per metric tonne; equivalently kJ/kg).
//! IPCC 2006 Guidelines, Volume 2, Chapter 1, Table 1.2. Catalogue coal
//! represents bituminous steam coal; timber burned as fuel is as-fired wood.
//! An assay alone never makes an engine, furnace or cookstove compatible.
pub(crate) fn mj_per_tonne(good: &str) -> Option<u32> {
    Some(match good {
        "coal" => 25_800,
        "coke" => 28_200,
        "crude_petroleum" => 42_300,
        "kerosene" => 43_800,
        "timber" => 15_600,
        _ => return None,
    })
}

/// Minimum whole units of the replacement needed for the same useful heat
/// (equal appliance efficiency within one compatible burner).
pub(crate) fn rounded_replacement(amount: u64, old: u64, new: u64) -> Option<u64> {
    if new == 0 { return None; }
    u64::try_from((u128::from(amount) * u128::from(old)).div_ceil(u128::from(new))).ok()
}
