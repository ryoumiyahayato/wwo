//! Explicit migration of the economic catalogue released by #362.
//!
//! The original roster is frozen at a85d2404bfb230eaf0b373f956e884f7ca4fcf3a.
//! Unversioned slots are recognized by their complete identities, never a count
//! tolerance. New slots record version 3 so a damaged current roster cannot
//! silently re-enter this one-time migration.
use super::*;
use crate::formal_enterprise::EnterpriseOpening;
use std::collections::BTreeSet;

pub(super) const CURRENT_VERSION: i64 = 3;

const ORIGINAL_UNITS: [&str; 50] = [
    "argentina_1900", "australia_colonies_1900", "austria_hungary", "bolivia_1900",
    "brazil_1900", "british_isles_1900", "chile_1900", "congo_free_state", "country_fra",
    "cshapes_gw_750", "cshapes_gw_920", "cuba_occupation_1900", "dominion_of_canada",
    "emirate_of_afghanistan", "empire_of_japan", "ethiopian_empire", "german_empire",
    "khedivate_of_egypt", "kingdom_of_belgium", "kingdom_of_denmark", "kingdom_of_greece",
    "kingdom_of_italy", "kingdom_of_luxembourg", "kingdom_of_nepal", "kingdom_of_netherlands",
    "kingdom_of_portugal", "kingdom_of_romania", "kingdom_of_serbia", "kingdom_of_siam",
    "kingdom_of_spain", "korean_empire", "mexican_republic", "moroccan_sultanate",
    "orange_free_state", "ottoman_empire", "paraguay_1900", "persia_qajar", "peru_1900",
    "principality_of_bulgaria", "qing_empire", "republic_of_colombia_1900", "republic_of_liberia",
    "russian_empire", "south_african_republic", "sultanate_of_zanzibar", "sweden_norway_union",
    "swiss_confederation", "united_states_1900", "uruguay_1900", "venezuela_1900",
];

const ADDED_UNITS: [&str; 11] = [
    "costa_rica_1900", "dominican_republic_1900", "ecuador_1900", "el_salvador_1900",
    "guatemala_1900", "haiti_1900", "honduras_1900", "kingdom_of_bhutan", "nicaragua_1900",
    "principality_of_montenegro", "sultanate_of_muscat_oman",
];

// Only the firms introduced by the same catalogue revision may receive a new
// account. Missing pre-existing processor accounts remain invalid save data.
const ADDED_FIRMS: [&str; 58] = [
    "amoskeag", "armstrong_whitworth", "baldwin_locomotive", "bangu", "basf", "bayer",
    "bethlehem_steel", "bofors", "bombay_dyeing", "borsig", "branobel",
    "buenos_aires_great_southern", "canadian_pacific", "central_argentine",
    "chilean_state_railways", "china_merchants", "colt", "congo_railway_company", "cunard",
    "dillinger_hutte", "egyptian_state_railways", "fives_lille", "foochoo_arsenal",
    "great_western_railway", "henschel", "hoesch", "horrockses", "hotchkiss", "ishikawajima",
    "jiangnan_arsenal", "kaiapoi_woollen", "kawasaki_dockyard", "lever_brothers", "mauser",
    "midland_railway", "mosgiel_woollen", "nippon_yusen", "northern_steamship_nz",
    "nz_refrigerating", "ogilvie", "p_and_o", "peruvian_corporation", "pullman", "putilov",
    "remington_arms", "rheinmetall", "saint_gobain", "salts", "siemens_halske", "skoda",
    "steyr_arms", "sulzer", "sumitomo_besshi", "tata_empress_mills", "thyssen_deutscher_kaiser",
    "tula_arms", "union_steamship_nz", "winchester",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CatalogMigration {
    None,
    Expand50To61,
}

impl CatalogMigration {
    pub(crate) fn for_snapshot(value: &Value) -> io::Result<Self> {
        let state = map(value)?;
        let mut fields = BTreeSet::new();
        for pair in state {
            let key = pair.as_array().filter(|pair| pair.len() == 2)
                .and_then(|pair| pair[0].as_str())
                .ok_or_else(|| invalid("invalid saved market catalogue field"))?;
            if !fields.insert(key) { return Err(invalid("duplicate saved market catalogue field")); }
        }
        let markets = map(field(state, "market_states")?)?;
        let mut units = BTreeSet::new();
        for pair in markets {
            let unit = pair.as_array().filter(|pair| pair.len() == 2)
                .and_then(|pair| pair[0].as_str())
                .and_then(|id| id.strip_prefix("market:legacy_aggregate:"))
                .ok_or_else(|| invalid("invalid saved market identity"))?;
            if !units.insert(unit) { return Err(invalid("duplicate saved market identity")); }
        }
        let original: BTreeSet<_> = ORIGINAL_UNITS.into_iter().collect();
        #[derive(serde::Deserialize)]
        struct Roster { units: Vec<PolityId> }
        #[derive(serde::Deserialize)]
        struct PolityId { id: String }
        let roster: Roster = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/political_units_1900.json"
        ))?;
        let current: BTreeSet<_> = roster.units.iter().map(|row| row.id.as_str()).collect();
        let version = lookup(state, "catalog_version").map(integer).transpose()?;
        if units == original && version.is_none_or(|version| version == 1) {
            Ok(Self::Expand50To61)
        } else if units == current && version == Some(CURRENT_VERSION) {
            Ok(Self::None)
        } else {
            Err(invalid("saved market catalogue version or roster differs from the formal world"))
        }
    }

    pub(super) fn added_units(self) -> &'static [&'static str] {
        match self { Self::None => &[], Self::Expand50To61 => &ADDED_UNITS }
    }

    pub(crate) fn open_accounts(self, opening: &EnterpriseOpening, ledger: &mut Ledger) -> io::Result<()> {
        if self == Self::None { return Ok(()); }
        for unit in ADDED_UNITS {
            ledger.ensure_market_seller(&format!("market:legacy_aggregate:{unit}"))?;
        }
        for key in ADDED_FIRMS {
            let plant = opening.industry.get(&format!("firm:{key}"))
                .ok_or_else(|| invalid("missing catalogue expansion firm"))?;
            if let Some(account) = ledger.default_account(&plant.firm()) {
                if account.account_id != plant.account() {
                    return Err(invalid("catalogue expansion firm account differs"));
                }
            } else {
                ledger.open_firm(&plant.firm(), &plant.account(), 0)?;
            }
        }
        Ok(())
    }
}
