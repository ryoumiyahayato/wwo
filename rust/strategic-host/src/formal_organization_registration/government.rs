//! The dated geography includes territories which have no independent diplomatic
//! or fiscal authority. Neither a change of cabinet nor occupation changes this key.
use super::{InitialWorld, WorldSources};
use crate::{administrative::AdminId, formal_save::invalid};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct GovernmentAnchor(pub u32);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum GovernmentStatus {
    Sovereign, Dependency, Colony, Dominion, Occupied, Protectorate, Contested, Condominium,
}

#[derive(Debug)]
pub struct GovernmentScaffold {
    pub anchor: GovernmentAnchor,
    pub polity: String,
    pub organization: String,
    pub name: String,
    pub status: GovernmentStatus,
    /// Source relationship only. Live control comes from admin_state.
    pub controller: Option<GovernmentAnchor>,
    pub valid_from: String,
    pub valid_to: String,
}

impl GovernmentScaffold {
    pub fn valid_on(&self, date: &str) -> bool {
        self.valid_from.as_str() <= date && date <= self.valid_to.as_str()
    }
}

#[derive(Deserialize)]
struct Source {
    schema_version: u32,
    snapshot_date: String,
    unit_count: usize,
    units: Vec<Unit>,
}

#[derive(Deserialize)]
struct Unit {
    id: String,
    name_zh: String,
    geometry_feature_id: String,
    gwcode: GovernmentAnchor,
    status: GovernmentStatus,
    controller_id: String,
    valid_from: String,
    valid_to: String,
}

const SOURCE: &[u8] = include_bytes!("../../../../data/world_map/historical/political_units_1900.json");

pub(super) struct GovernmentGeography {
    pub(super) rows: BTreeMap<GovernmentAnchor, GovernmentScaffold>,
    by_polity: BTreeMap<String, GovernmentAnchor>,
}

impl GovernmentGeography {
    pub(super) fn load(world: &WorldSources) -> io::Result<Self> {
        let geography = Self::build(serde_json::from_slice(SOURCE)?)?;
        if !geography.by_polity.keys().eq(world.polity_population_bindings().keys()) {
            return Err(invalid("government geography differs from the formal polity register"));
        }
        Ok(geography)
    }

    fn build(source: Source) -> io::Result<Self> {
        if source.schema_version != 1 || source.units.is_empty() || source.unit_count != source.units.len() {
            return Err(invalid("invalid government geography header"));
        }
        let mut by_polity = BTreeMap::new();
        for unit in &source.units {
            if unit.gwcode.0 == 0 || unit.geometry_feature_id != format!("gw_{}", unit.gwcode.0)
                || unit.valid_from > source.snapshot_date || unit.valid_to < source.snapshot_date
                || by_polity.insert(unit.id.clone(), unit.gwcode).is_some()
            {
                return Err(invalid(format!("invalid government geography for {}", unit.id)));
            }
        }

        let mut rows = BTreeMap::new();
        for unit in source.units {
            let controller = if unit.controller_id.is_empty() {
                None
            } else {
                Some(*by_polity.get(&unit.controller_id).ok_or_else(|| invalid("unknown geographic controller"))?)
            };
            let row = GovernmentScaffold {
                anchor: unit.gwcode,
                organization: format!("organization:gov_{}", unit.id),
                polity: unit.id,
                name: unit.name_zh,
                status: unit.status,
                controller,
                valid_from: unit.valid_from,
                valid_to: unit.valid_to,
            };
            if rows.insert(row.anchor, row).is_some() {
                return Err(invalid("duplicate government geography"));
            }
        }
        for row in rows.values() {
            let mut next = row.controller;
            let mut depth = 0;
            while let Some(parent) = next {
                depth += 1;
                if depth >= rows.len() { return Err(invalid("geographic control cycle")); }
                next = rows[&parent].controller;
            }
        }
        Ok(Self { rows, by_polity })
    }
}

impl InitialWorld {
    pub fn government_scaffolds(&self) -> impl ExactSizeIterator<Item = &GovernmentScaffold> {
        self.organization_directory.governments.geography.rows.values()
    }

    pub fn government_scaffold(&self, anchor: GovernmentAnchor) -> Option<&GovernmentScaffold> {
        self.organization_directory.governments.geography.rows.get(&anchor)
    }

    pub fn government_scaffold_for_polity(&self, polity: &str) -> Option<&GovernmentScaffold> {
        let polity = polity.strip_prefix("state:").unwrap_or(polity);
        let geography = &self.organization_directory.governments.geography;
        geography.rows.get(geography.by_polity.get(polity)?)
    }

    /// Preserve the full dated crosswalk, including dependent territories.
    /// Districts without a resource slot can still have an opening legal or
    /// administrative binding. Never use the mutable occupation controller.
    pub fn district_government_scaffold(&self, district: AdminId) -> Option<&GovernmentScaffold> {
        let opening = &self.administrative_opening;
        let polity = self.district_resources.districts.get(&district).map(|slot| slot.polity.as_str())
            .or_else(|| opening.initial.get(district)?.legal_polity_id.as_deref())
            .or_else(|| opening.market_regions.get(&district)?.polity())?;
        self.government_scaffold_for_polity(polity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{WorldBootstrap, START_DATE};
    use std::collections::BTreeSet;

    #[test]
    fn all_151_governments_resolve_from_formal_districts_without_changing_opening_authority() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("empire_of_japan").unwrap();
        let source: Source = serde_json::from_slice(SOURCE).unwrap();
        let controllers_by_id: BTreeMap<_, _> = source.units.iter()
            .map(|unit| (&unit.id, &unit.controller_id)).collect();
        let rows = world.government_scaffolds();
        assert_eq!(rows.len(), 151);
        let mut anchors = BTreeSet::new();
        let mut statuses = BTreeSet::new();
        let mut controllers = 0;
        let mut active = 0;
        let traded_units: BTreeSet<_> = world.macro_economy.local.values().map(|n| n.unit.as_str()).collect();
        let mut recipients = BTreeSet::new();
        for unit in traded_units {
            let shares = world.jurisdiction_shares(unit, None, true);
            if shares.values().copied().sum::<i64>() > 0 {
                recipients.extend(shares.into_keys().flatten().filter(|owner| world.tax_rates(owner).is_some()));
            }
        }
        for row in rows {
            assert!(anchors.insert(row.anchor));
            statuses.insert(row.status);
            assert_eq!(world.government_scaffold_for_polity(&row.polity).unwrap().anchor, row.anchor);
            assert_eq!(row.valid_on(START_DATE), world.sources.polities().contains_key(&row.polity));
            active += usize::from(row.valid_on(START_DATE));
            if let Some(parent) = row.controller {
                controllers += 1;
                assert_ne!(parent, row.anchor);
                assert_eq!(&world.government_scaffold(parent).unwrap().polity, controllers_by_id[&row.polity]);
            } else {
                assert!(controllers_by_id[&row.polity].is_empty());
            }
            let recognized = world.sources.polities().get(&row.polity)
                .is_some_and(|p| matches!(p.relationship.as_str(), "independent_state" | "belligerent_state"));
            assert_eq!(world.political_organization(&row.organization).is_some(), recognized);
            if !recognized {
                let account = world.ledger.default_account(&row.organization);
                assert_eq!(account.is_some(), recipients.contains(&row.organization), "{}", row.organization);
                assert!(!world.diplomatic_actor(&row.organization));
                if let Some(treasury) = account {
                    assert!(world.fiscal_subject(&row.organization).is_some());
                    assert_eq!(treasury.account_id, format!("account:treasury:{}", row.organization));
                }
            }
        }
        let indicated = source.units.iter().filter(|u| !u.controller_id.is_empty()).count();
        assert_eq!((active, controllers, statuses.len()), (148, indicated, 8));
        let districts: BTreeSet<_> = world.district_resources.districts.values().map(|district| {
            let row = world.district_government_scaffold(district.id).unwrap();
            assert_eq!(row.polity, district.polity);
            row.anchor
        }).collect();
        assert_eq!(districts, anchors);
        assert_eq!(world.controlling_polities().len(), 53);
        assert_eq!(world.government_roster().count(), 55);
        super::super::opening_plant_accounts(&world);
    }

    #[test]
    fn invalid_geography_unknown_controllers_and_control_cycles_are_rejected() {
        let load = || serde_json::from_slice::<Source>(SOURCE).unwrap();
        let mut source = load();
        source.units[1].gwcode = source.units[0].gwcode;
        source.units[1].geometry_feature_id = source.units[0].geometry_feature_id.clone();
        assert!(GovernmentGeography::build(source).is_err());
        let mut source = load();
        source.units[0].geometry_feature_id = "gw_invalid".into();
        assert!(GovernmentGeography::build(source).is_err());
        let mut source = load();
        source.units[0].controller_id = "absent".into();
        assert!(GovernmentGeography::build(source).is_err());
        let mut source = load();
        source.units[0].controller_id = source.units[1].id.clone();
        source.units[1].controller_id = source.units[0].id.clone();
        assert!(GovernmentGeography::build(source).is_err());
    }
}
